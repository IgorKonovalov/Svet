//! The far field's residency on the streamer (ADR-0028): each clip level keeps a ball of
//! `r_clip` clip chunks of its own level around the focus's clip chunk, with ADR-0003's
//! integer rule and hysteresis, as the near tier keeps its ball of full chunks.
//!
//! A level-`k` focus chunk is a focus full chunk shifted right by `k` per axis. A level's
//! queue changes only when its own focus chunks change: on a one-chunk step of a single focus
//! the entering shell is queued and the jobs leaving the ball are dropped, otherwise the
//! level's jobs are rebuilt from its ball. The sweep of a level after a one-chunk step visits
//! the shell that left its keep ball; after anything else it scans the level's residents.
//!
//! Among themselves the clip jobs run in view first ([`StreamView`]; with none set every job
//! is in view), the coarsest level's *casters* (out of view, inside the view's sweep toward
//! the key light, ADR-0119) after the coarsest level in view and before every finer level,
//! then the coarser level first, then in a finer level a *ring* job (a clip
//! chunk reaching past its finer level's switch distance, where it is drawn) before a
//! *fallback* job (a clip chunk wholly inside it, drawn only where a finer chunk is absent),
//! then nearer first by the squared distance in voxels from the centre of the nearest focus
//! full chunk to the clip chunk's centre, then by coordinate. The coarsest level has no
//! fallback term: there a chunk inside the switch distance is the ground under the full
//! chunks that have not landed (ADR-0116). Level `k` takes over at `s_k = (r_(k-1) - 2) x 64
//! x 2^(k-1)` voxels, with `r_0 = r_full` and `r_k = r_clip`. Keys are recomputed whenever
//! the focus full chunks change, and when the view turns past a fixed step of 8 degrees.
//! Where the workers take them among the near jobs is `workers.rs`'s `Queue::take`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::residency::{ShellKey, shell_offsets};
use super::workers::lock;
use super::{Streamer, unit_step};
use crate::clip::{CLIP_LEVELS, ClipCoord, ClipResidency};
use crate::coords::{CHUNK_EDGE, ChunkCoord};

/// What the far field's fill order looks toward (ADR-0116): a cone from the focus, and
/// optionally a sweep of it toward the key light (ADR-0119). It moves only the order the clip
/// chunks arrive in, never what the world holds once they have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamView {
    /// The cone's axis, a unit vector in Q14.
    forward: [i32; 3],
    /// The cosine of the cone's half angle in Q14.
    cos_half: i32,
    /// One over the half angle's sine in Q14, a function of `cos_half`; at most 64.
    back: i64,
    /// The sweep: a unit direction in Q14 and a reach in voxels ([`StreamView::with_sweep`]).
    sweep: Option<([i32; 3], u32)>,
}

/// One in Q14.
const Q14: i64 = 1 << 14;

impl StreamView {
    /// The cosine in Q14 of the turn (8 degrees) past which the order is keyed again.
    pub(crate) const STEP_COS: i32 = 16_225;

    /// The cone along `forward` (a unit vector in Q14) whose half angle has the cosine
    /// `cos_half` in Q14. The caller widens the angle past what it sees by 8 degrees or
    /// more, since the order follows a turn only past a step of 8 degrees.
    /// A half angle under one degree is tested as one degree.
    pub fn new(forward: [i32; 3], cos_half: i32) -> Self {
        let cos = i64::from(cos_half).clamp(-Q14, Q14);
        let sin = ((Q14 * Q14 - cos * cos) as u64).isqrt() as i64;
        Self {
            forward,
            cos_half,
            back: Q14 * Q14 / sin.max(Q14 / 64),
            sweep: None,
        }
    }

    /// Also wants, for the coarsest level only, the clip chunks the cone holds once it is
    /// moved up to `reach` voxels along `toward` (a unit vector in Q14): what can cast a
    /// shadow into the view when `toward` points at the key light (ADR-0119). They are taken
    /// after the coarsest level in view and before every finer level. An order hint: it
    /// changes no chunk. The reach is held to 2^16 voxels: the test tries the cone every half
    /// span of a chunk along it.
    pub fn with_sweep(self, toward: [i32; 3], reach: u32) -> Self {
        Self {
            sweep: Some((toward, reach.min(1 << 16))),
            ..self
        }
    }

    /// Whether the order keyed for `self` is keyed again for `to`: another half angle, an
    /// axis turned past [`StreamView::STEP_COS`], or another sweep (set or unset, its
    /// direction turned past the same step, or its reach moved by over an eighth of the
    /// longer one).
    pub(crate) fn turned(&self, to: &StreamView) -> bool {
        let dot = |a: [i32; 3], b: [i32; 3]| -> i64 {
            (0..3).map(|k| i64::from(a[k]) * i64::from(b[k])).sum()
        };
        let step = i64::from(Self::STEP_COS) * Q14;
        let swept = match (self.sweep, to.sweep) {
            (None, None) => false,
            (Some((a, ra)), Some((b, rb))) => {
                dot(a, b) < step || u64::from(ra.abs_diff(rb)) * 8 > u64::from(ra.max(rb))
            }
            _ => true,
        };
        self.cos_half != to.cos_half || dot(self.forward, to.forward) < step || swept
    }

    /// Whether clip chunk `at` is in view from the centre of focus full chunk `focus`: its
    /// bounding sphere, grown by the focus chunk's own (the eye is anywhere in it), meets the
    /// cone. Conservative: the sphere's centre is tested against the cone moved back along
    /// its axis by the radius over the half angle's sine, which holds every sphere that
    /// meets the cone. Positions are Q7 voxels, held to 2^22 voxels from the focus.
    pub fn holds_clip(&self, focus: ChunkCoord, at: ClipCoord) -> bool {
        self.holds_moved(focus, at, [0; 3], 0)
    }

    /// Whether clip chunk `at` lies in the sweep from the centre of focus full chunk `focus`:
    /// the cone moved along the sweep's direction by some distance from 0 to its reach holds
    /// it ([`StreamView::holds_clip`]'s test). False with no sweep set. Conservative: the
    /// cone is tried every half span of the chunk along the sweep, the chunk's sphere grown
    /// by a quarter span, so no move between two tries is missed.
    pub fn sweeps_clip(&self, focus: ChunkCoord, at: ClipCoord) -> bool {
        let Some((toward, reach)) = self.sweep else {
            return false;
        };
        let (reach, step) = (i64::from(reach), (at.span() / 2).max(1));
        let mut t = 0;
        loop {
            let moved = toward.map(|c| (i64::from(c) * t) >> 14);
            if self.holds_moved(focus, at, moved, step / 2 + 1) {
                return true;
            }
            if t >= reach {
                return false;
            }
            t = (t + step).min(reach);
        }
    }

    /// [`StreamView::holds_clip`] with the cone's apex moved by `moved` voxels from the focus
    /// chunk's centre and the chunk's sphere grown by `grow` voxels.
    fn holds_moved(&self, focus: ChunkCoord, at: ClipCoord, moved: [i64; 3], grow: i64) -> bool {
        let cos = i64::from(self.cos_half);
        if cos <= -Q14 {
            return true;
        }
        let edge = i64::from(CHUNK_EDGE);
        let (lo, span) = (at.min_voxel(), at.span());
        // Half a cube's diagonal is under 887/1024 of its edge.
        let radius = (span + edge) * 887 / 1024 + 2 + grow;
        let (mut dot, mut len2, mut f2) = (0i64, 0i64, 0i64);
        for (a, f) in self.forward.map(i64::from).into_iter().enumerate() {
            let c = lo[a] + span / 2 - (i64::from(focus.0[a]) * edge + edge / 2) - moved[a];
            let v = (c.clamp(-(1 << 22), 1 << 22) << 7) + ((f * radius * self.back) >> 21);
            dot += v * f;
            len2 += v * v;
            f2 += f * f;
        }
        // dot / (|v| |f|) >= cos, squared, with both sides over 2^28.
        let lhs = i128::from(dot) * i128::from(dot);
        let rhs = ((i128::from(cos * cos) * i128::from(len2)) >> 14) * i128::from(f2 >> 14);
        if cos >= 0 {
            dot >= 0 && lhs >= rhs
        } else {
            dot >= 0 || lhs <= rhs
        }
    }
}

/// A clip job's queue key: smaller runs first. Its fields in order are the workers' order
/// among the clip jobs; [`ClipKey::class`] places them among the near jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ClipKey {
    /// Where the job stands by the view: [`PLACE_COARSEST`], [`PLACE_CASTER`],
    /// [`PLACE_FINER`] or [`PLACE_OUTSIDE`]. With no view set every job is in view.
    pub(super) place: u8,
    /// Levels under the coarsest one streamed: 0 at the coarsest.
    pub(super) finer: u8,
    /// Wholly inside its finer level's switch distance; false at the coarsest level.
    pub(super) fallback: bool,
    /// Squared voxels from the nearest focus full chunk's centre to the clip chunk's centre.
    pub(super) d2: i64,
    pub(super) at: ClipCoord,
}

/// A [`ClipKey::place`]: the coarsest level in view.
const PLACE_COARSEST: u8 = 0;
/// The coarsest level out of view and inside the view's sweep (ADR-0119).
const PLACE_CASTER: u8 = 1;
/// A finer level in view.
const PLACE_FINER: u8 = 2;
/// Out of view, and no caster.
const PLACE_OUTSIDE: u8 = 3;

impl ClipKey {
    /// The job's class in the workers' order (`Queue::take`): the coarsest level in view; a
    /// caster or a finer level in view (the casters first, by the key's own order); out of
    /// view.
    pub(super) fn class(&self) -> u8 {
        match self.place {
            PLACE_COARSEST => 1,
            PLACE_CASTER | PLACE_FINER => 3,
            _ => 5,
        }
    }
}

/// One level's residency state, in that level's chunk grid.
#[derive(Clone, Debug, Default)]
struct Level {
    /// The focus chunks of this level, sorted and deduplicated.
    focus: Vec<ChunkCoord>,
    resident: HashSet<ChunkCoord>,
    /// Queued or running.
    in_flight: HashSet<ChunkCoord>,
    /// The tick at which each clip chunk with a job was first wanted.
    wanted_since: HashMap<ChunkCoord, u64>,
    /// The next poll sweeps this level.
    sweep: bool,
    /// The next sweep scans every resident of the level.
    sweep_full: bool,
    swept_focus: Option<ChunkCoord>,
}

impl Level {
    fn d2(&self, c: ChunkCoord) -> i64 {
        self.focus
            .iter()
            .map(|f| c.distance2(*f))
            .min()
            .unwrap_or(i64::MAX)
    }
}

/// The clip levels' residency decisions; see the module docs.
#[derive(Clone, Debug)]
pub(super) struct ClipPlan {
    pub(super) cfg: ClipResidency,
    /// Level `k` at index `k - 1`.
    levels: Vec<Level>,
    shells: HashMap<ShellKey, Arc<Vec<[i32; 3]>>>,
    /// A coarse call answered [`crate::lod::ClipFill::Unsupported`]: no clip job is queued again.
    pub(super) unsupported: bool,
    /// The view the caller set last ([`Streamer::set_view`]), and the one the queue's keys
    /// were computed for: it follows `wanted` at a refocus and at a turn past the step.
    wanted: Option<StreamView>,
    view: Option<StreamView>,
    #[cfg(any(test, feature = "stream-oracle"))]
    pub(super) oracle_checks: (u64, u64),
}

impl ClipPlan {
    pub(super) fn new(cfg: ClipResidency) -> Self {
        let n = usize::from(cfg.levels.min(CLIP_LEVELS));
        Self {
            cfg,
            levels: vec![
                Level {
                    sweep_full: true,
                    ..Level::default()
                };
                n
            ],
            shells: HashMap::new(),
            unsupported: false,
            wanted: None,
            view: None,
            #[cfg(any(test, feature = "stream-oracle"))]
            oracle_checks: (0, 0),
        }
    }

    /// Whether the keyed view is behind the wanted one by more than the step (or by being
    /// set or unset); it then takes the wanted one, and the caller keys the queue again.
    fn turn(&mut self) -> bool {
        let turned = match (self.view, self.wanted) {
            (Some(a), Some(b)) => a.turned(&b),
            (a, b) => a.is_some() != b.is_some(),
        };
        if turned {
            self.view = self.wanted;
        }
        turned && !self.unsupported
    }

    /// Keys every job of `jobs` again for `focus`, `r_full` and the keyed view, and sorts
    /// them descending.
    fn rekey(&self, focus: &[ChunkCoord], r_full: i32, jobs: &mut [ClipKey]) {
        for k in jobs.iter_mut() {
            *k = self.key(k.at, focus, r_full);
        }
        jobs.sort_unstable_by(|a, b| b.cmp(a));
    }

    fn want2(&self) -> i64 {
        i64::from(self.cfg.r_clip).pow(2)
    }

    fn keep2(&self) -> i64 {
        i64::from(self.cfg.r_clip + self.cfg.hysteresis).pow(2)
    }

    fn shell(&mut self, r2: i64, d: [i32; 3], entering: bool) -> Arc<Vec<[i32; 3]>> {
        self.shells
            .entry((r2, d, entering))
            .or_insert_with(|| Arc::new(shell_offsets(r2, d, entering)))
            .clone()
    }

    /// Takes the focus full chunks of an update that changed them, and `jobs` (the clip
    /// queue, sorted descending): each level whose focus chunks changed shifts or rebuilds its
    /// jobs, then every job is keyed again for `focus` and `r_full` and the queue re-sorted.
    /// With `oracle`, a shift is checked against a rebuild from the same state. The jobs the
    /// levels queued.
    pub(super) fn refocus(
        &mut self,
        focus: &[ChunkCoord],
        r_full: i32,
        tick: u64,
        oracle: bool,
        jobs: &mut Vec<ClipKey>,
    ) -> u64 {
        if self.unsupported {
            return 0;
        }
        let _ = oracle;
        self.view = self.wanted;
        let mut queued = 0;
        for i in 0..self.levels.len() {
            let level = i as u8 + 1;
            let mut chunks: Vec<ChunkCoord> = focus
                .iter()
                .map(|f| ChunkCoord(f.0.map(|c| c >> level)))
                .collect();
            chunks.sort_unstable();
            chunks.dedup();
            let l = &mut self.levels[i];
            if chunks == l.focus {
                continue;
            }
            let step = match (l.focus.as_slice(), chunks.as_slice()) {
                ([a], [b]) => Some([0, 1, 2].map(|k| b.0[k] - a.0[k])).filter(|d| unit_step(*d)),
                _ => None,
            };
            l.focus = chunks;
            l.sweep = true;
            match step {
                Some(d) => {
                    #[cfg(any(test, feature = "stream-oracle"))]
                    if oracle {
                        let mut fresh = (self.clone(), jobs.clone());
                        fresh.0.rebuild_level(level, tick, &mut fresh.1);
                        queued += self.shift_level(level, d, tick, jobs);
                        let sorted = |v: &[ClipKey]| {
                            let mut v: Vec<ClipCoord> = v.iter().map(|k| k.at).collect();
                            v.sort_unstable();
                            v
                        };
                        let (a, b) = (&self.levels[i], &fresh.0.levels[i]);
                        assert_eq!(sorted(jobs), sorted(&fresh.1), "incremental clip queue");
                        assert_eq!(a.in_flight, b.in_flight, "incremental clip in-flight set");
                        assert_eq!(
                            a.wanted_since, b.wanted_since,
                            "incremental clip wanted_since"
                        );
                        self.oracle_checks.0 += 1;
                        continue;
                    }
                    queued += self.shift_level(level, d, tick, jobs);
                }
                None => {
                    self.levels[i].sweep_full = true;
                    queued += self.rebuild_level(level, tick, jobs);
                }
            }
        }
        self.rekey(focus, r_full, jobs);
        queued
    }

    /// Level `level`'s jobs after its single focus stepped by `d`: the queued jobs whose clip
    /// chunk left the ball dropped, the entering shell queued where it needs a job. The jobs
    /// queued.
    fn shift_level(&mut self, level: u8, d: [i32; 3], tick: u64, jobs: &mut Vec<ClipKey>) -> u64 {
        let want2 = self.want2();
        let entering = self.shell(want2, d, true);
        let leaving = self.shell(want2, d, false);
        let l = &mut self.levels[usize::from(level) - 1];
        let f = l.focus[0];
        let at = |o: &[i32; 3]| ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k]));
        jobs.retain(|k| {
            if k.at.level != level || l.d2(k.at.chunk) <= want2 {
                return true;
            }
            l.in_flight.remove(&k.at.chunk);
            false
        });
        for o in leaving.iter() {
            l.wanted_since.remove(&at(o));
        }
        let kept = jobs.len();
        for o in entering.iter() {
            let c = at(o);
            if l.resident.contains(&c) || l.in_flight.contains(&c) {
                continue;
            }
            l.in_flight.insert(c);
            l.wanted_since.entry(c).or_insert(tick);
            jobs.push(ClipKey {
                place: PLACE_COARSEST,
                finer: 0,
                fallback: false,
                d2: 0,
                at: ClipCoord { level, chunk: c },
            });
        }
        (jobs.len() - kept) as u64
    }

    /// Level `level`'s jobs rebuilt: its queued jobs forgotten, then every clip chunk of its
    /// ball that is neither resident nor running queued. The jobs queued.
    fn rebuild_level(&mut self, level: u8, tick: u64, jobs: &mut Vec<ClipKey>) -> u64 {
        let (r, want2) = (self.cfg.r_clip, self.want2());
        let l = &mut self.levels[usize::from(level) - 1];
        jobs.retain(|k| {
            if k.at.level != level {
                return true;
            }
            l.in_flight.remove(&k.at.chunk);
            false
        });
        let mut wanted = HashSet::new();
        let kept = jobs.len();
        for f in l.focus.clone() {
            for dx in -r..=r {
                for dy in -r..=r {
                    for dz in -r..=r {
                        let o = [dx, dy, dz].map(i64::from);
                        if o.iter().map(|v| v * v).sum::<i64>() > want2 {
                            continue;
                        }
                        let c = ChunkCoord([f.0[0] + dx, f.0[1] + dy, f.0[2] + dz]);
                        if !wanted.insert(c) || l.resident.contains(&c) || l.in_flight.contains(&c)
                        {
                            continue;
                        }
                        l.in_flight.insert(c);
                        l.wanted_since.entry(c).or_insert(tick);
                        jobs.push(ClipKey {
                            place: PLACE_COARSEST,
                            finer: 0,
                            fallback: false,
                            d2: 0,
                            at: ClipCoord { level, chunk: c },
                        });
                    }
                }
            }
        }
        l.wanted_since.retain(|c, _| wanted.contains(c));
        (jobs.len() - kept) as u64
    }

    /// The queue key of `at` for the focus full chunks `focus` and the live `r_full`.
    fn key(&self, at: ClipCoord, focus: &[ChunkCoord], r_full: i32) -> ClipKey {
        let k = i64::from(at.level);
        let under = if at.level == 1 {
            r_full
        } else {
            self.cfg.r_clip
        };
        let switch = ((i64::from(under) - 2).max(0) * i64::from(CHUNK_EDGE)) << (k - 1);
        let lo = at.min_voxel();
        let span = at.span();
        let mut best: Option<(i64, i64)> = None;
        for f in focus {
            let p =
                f.0.map(|c| i64::from(c) * i64::from(CHUNK_EDGE) + i64::from(CHUNK_EDGE) / 2);
            let (mut d2, mut far2) = (0, 0);
            for a in 0..3 {
                let c = lo[a] + span / 2 - p[a];
                d2 += c * c;
                let (n, x) = (lo[a] - p[a], lo[a] + span - p[a]);
                far2 += (n * n).max(x * x);
            }
            if best.is_none_or(|b| d2 < b.0) {
                best = Some((d2, far2));
            }
        }
        let (d2, far2) = best.unwrap_or((i64::MAX, i64::MAX));
        let finer = self.levels.len() as u8 - at.level;
        let place = match self.view {
            Some(v) if !focus.iter().any(|f| v.holds_clip(*f, at)) => {
                if finer == 0 && focus.iter().any(|f| v.sweeps_clip(*f, at)) {
                    PLACE_CASTER
                } else {
                    PLACE_OUTSIDE
                }
            }
            _ if finer == 0 => PLACE_COARSEST,
            _ => PLACE_FINER,
        };
        ClipKey {
            place,
            finer,
            fallback: finer > 0 && switch > 0 && far2 <= switch * switch,
            d2,
            at,
        }
    }

    /// A finished coarse call for `at`: whether to insert it, with its latency in ticks. A clip
    /// chunk that left the keep ball while it ran, or is already resident, is dropped.
    pub(super) fn arrived(&mut self, at: ClipCoord, tick: u64) -> Option<u32> {
        let keep2 = self.keep2();
        let l = self.levels.get_mut(usize::from(at.level) - 1)?;
        l.in_flight.remove(&at.chunk);
        let since = l.wanted_since.remove(&at.chunk);
        if l.d2(at.chunk) > keep2 || l.resident.contains(&at.chunk) {
            return None;
        }
        l.resident.insert(at.chunk);
        let since = since.unwrap_or(tick);
        Some(u32::try_from(tick - since).unwrap_or(u32::MAX))
    }

    /// The clip chunks the sweep evicts, ascending, removed from residency here: of each level
    /// whose focus changed since its last sweep, those past `r_clip + h`.
    pub(super) fn sweep(&mut self, oracle: bool) -> Vec<ClipCoord> {
        let _ = oracle;
        let keep2 = self.keep2();
        let mut evict = Vec::new();
        for i in 0..self.levels.len() {
            if !self.levels[i].sweep {
                continue;
            }
            let level = i as u8 + 1;
            let l = &self.levels[i];
            let step = match (l.focus.as_slice(), l.swept_focus) {
                ([f], Some(g)) if !l.sweep_full => {
                    Some((*f, [0, 1, 2].map(|k| f.0[k] - g.0[k]))).filter(|(_, d)| unit_step(*d))
                }
                _ => None,
            };
            let full_scan = |l: &Level| {
                let mut v: Vec<ChunkCoord> = l
                    .resident
                    .iter()
                    .copied()
                    .filter(|&c| l.d2(c) > keep2)
                    .collect();
                v.sort_unstable();
                v
            };
            let gone = match step {
                Some((f, d)) => {
                    let shell = if d == [0; 3] {
                        Arc::new(Vec::new())
                    } else {
                        self.shell(keep2, d, false)
                    };
                    let l = &self.levels[i];
                    let mut v: Vec<ChunkCoord> = shell
                        .iter()
                        .map(|o| ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k])))
                        .filter(|c| l.resident.contains(c))
                        .collect();
                    v.sort_unstable();
                    #[cfg(any(test, feature = "stream-oracle"))]
                    if oracle {
                        assert_eq!(v, full_scan(l), "incremental clip sweep");
                        self.oracle_checks.1 += 1;
                    }
                    v
                }
                None => full_scan(&self.levels[i]),
            };
            let l = &mut self.levels[i];
            for c in gone {
                l.resident.remove(&c);
                evict.push(ClipCoord { level, chunk: c });
            }
            l.sweep = false;
            l.sweep_full = false;
            l.swept_focus = match l.focus.as_slice() {
                [f] => Some(*f),
                _ => None,
            };
        }
        evict
    }

    /// Marks the source as having no far field and forgets every level's state. Returns the
    /// resident clip chunks, which the caller drops from the world.
    pub(super) fn disable(&mut self) -> Vec<ClipCoord> {
        self.unsupported = true;
        let mut gone = Vec::new();
        for (i, l) in self.levels.iter_mut().enumerate() {
            let level = i as u8 + 1;
            gone.extend(l.resident.drain().map(|chunk| ClipCoord { level, chunk }));
            l.in_flight.clear();
            l.wanted_since.clear();
            l.sweep = false;
        }
        gone.sort_unstable();
        gone
    }

    /// Whether a clip job is queued or running.
    pub(super) fn busy(&self) -> bool {
        self.levels.iter().any(|l| !l.in_flight.is_empty())
    }

    /// Clip jobs queued or running.
    pub(super) fn in_flight(&self) -> usize {
        self.levels.iter().map(|l| l.in_flight.len()).sum()
    }

    /// Resident clip chunks per level, level 1 first.
    pub(super) fn resident(&self) -> [usize; CLIP_LEVELS as usize] {
        let mut out = [0; CLIP_LEVELS as usize];
        for (o, l) in out.iter_mut().zip(&self.levels) {
            *o = l.resident.len();
        }
        out
    }

    /// Whether the sweep of some level is due.
    pub(super) fn sweep_due(&self) -> bool {
        self.levels.iter().any(|l| l.sweep)
    }
}

impl Streamer {
    /// Sets what the far field's fill order looks toward, or nothing (ADR-0116): the clip
    /// jobs in view are taken first, and those out of view after the LOD-only tier; a view
    /// with a sweep ([`StreamView::with_sweep`]) takes the coarsest level's jobs in the sweep
    /// before the finer levels' in view (ADR-0119). With none every clip job counts as in view. The next [`Streamer::update`] takes it: at once when
    /// the focus chunks changed, else only once the view has turned more than 8 degrees
    /// from the one the order was keyed for. [`crate::StreamEvents::view`] is the keyed one.
    pub fn set_view(&mut self, view: Option<StreamView>) {
        if let Some(clip) = &mut self.clip {
            clip.wanted = view;
        }
    }

    /// The view the clip jobs' order is keyed for now.
    pub(crate) fn view(&self) -> Option<StreamView> {
        self.clip.as_ref().and_then(|c| c.view)
    }

    /// An update whose focus chunks did not change: keys the clip queue again when the view
    /// turned past the step.
    pub(super) fn turn_view(&mut self) {
        let Some(clip) = self.clip.as_mut() else {
            return;
        };
        if !clip.turn() {
            return;
        }
        let mut q = lock(&self.shared.queue);
        clip.rekey(&self.plan.focus, self.plan.residency.r_full, &mut q.clip);
        drop(q);
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view of `yaw` and `half` degrees, level.
    fn view(yaw: f64, half: f64) -> StreamView {
        let q = |v: f64| (v * 16384.0).round() as i32;
        let y = yaw.to_radians();
        StreamView::new([q(y.cos()), q(y.sin()), 0], q(half.to_radians().cos()))
    }

    /// The order is keyed again for a view turned past the step (8 degrees) or of another
    /// half angle, and kept through a turn under it.
    #[test]
    fn a_view_turns_past_the_step_or_at_another_half_angle() {
        let (a, b, c) = (view(40.0, 50.0), view(45.0, 50.0), view(60.0, 50.0));
        assert!(!a.turned(&b) && a.turned(&c) && b.turned(&c));
        assert!(!a.turned(&view(47.9, 50.0)) && a.turned(&view(48.1, 50.0)));
        assert!(a.turned(&view(40.0, 51.0)), "another half angle");
    }

    /// The order is keyed again for a sweep set or unset, turned past the step, or whose reach
    /// moved by over an eighth, and kept through less.
    #[test]
    fn a_sweep_turns_past_the_step_or_an_eighth_of_its_reach() {
        let a = view(40.0, 50.0);
        let to = |deg: f64, reach: u32| {
            let r = deg.to_radians();
            let q = |v: f64| (v * 16384.0).round() as i32;
            a.with_sweep([q(r.cos()), 0, q(r.sin())], reach)
        };
        let s = to(30.0, 800);
        assert!(a.turned(&s) && s.turned(&a), "set and unset");
        assert!(!s.turned(&to(30.0, 800)) && !s.turned(&to(35.0, 880)));
        assert!(s.turned(&to(40.0, 800)), "10 degrees");
        assert!(s.turned(&to(30.0, 1000)) && s.turned(&to(30.0, 690)));
        assert!(!to(30.0, 0).turned(&to(30.0, 0)));
    }
}
