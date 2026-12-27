//! The streamer's residency decisions, apart from its threads and locks: which chunks the focus
//! wants and at which tier, the job queue rebuilt or shifted by a one-chunk focus step, and the
//! sweep's evictions and demotions. The queue's methods write a plain job vector, which the
//! facade passes in under the queue's lock, so every decision here runs without a thread.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::clip::StreamView;
use super::types::EVICT_MAX_PER_POLL;
use super::{EVICT_PER_POLL, FullResidencyCursor, FullResidencyDelta, Residency, Tier, unit_step};
use crate::coords::{ChunkCoord, VoxelCoord};

/// Monotonic per-instance id for [`ResidencyPlan`]'s full-residency change log.
static NEXT_FULL_ID: AtomicU64 = AtomicU64::new(1);

/// Maximum retained entries in [`ResidencyPlan::full_log`] before older deltas roll over to
/// [`FullResidencyDelta::Whole`].
const FULL_LOG_CAP: usize = 65_536;

/// A job's queue key: smaller runs first. Full loads sort before LOD loads; among full loads,
/// those inside the priority footprint before those outside it (ADR-0104), then by view cone
/// band (exact frustum, turn margin, out of view), then chunks adjacent to known non-uniform
/// surface chunks ahead of pure air/deep rock, then view-weighted distance score, then `d2`,
/// then coordinate (Plan 0161 Phase 1). With no view and no known surface chunks, the order
/// reduces to `(tier, outside, d2, coordinate)`, ADR-0003's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    pub(super) tier: Tier,
    pub(super) outside: bool,
    pub(super) view_band: u8,
    pub(super) not_surface_adj: bool,
    pub(super) score: i64,
    pub(super) d2: i64,
    pub(super) coord: ChunkCoord,
}

/// Visits every 26-connected neighbor of chunk `c`.
pub(super) fn for_neighbors_26(c: ChunkCoord, mut f: impl FnMut(ChunkCoord)) {
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                f(ChunkCoord([c.0[0] + dx, c.0[1] + dy, c.0[2] + dz]));
            }
        }
    }
}

/// A priority footprint around each focus chunk (ADR-0104): the box of chunks within Chebyshev
/// distance `half` of the focus chunk, dilated by a light reach of `reach` chunks, the chunks
/// whose box lies under `reach` chunks from some chunk of that box. Per axis the gap from an
/// offset `o` to the box's chunks is `max(|o| - half - 1, 0)` chunks, and `o` lies inside when
/// the squared gaps sum under `reach^2`. `{ half: 2, reach: 4 }` holds 2 033 chunks, the
/// farthest at squared distance 77; `{ half: 1, reach: 4 }` holds 1 191, the farthest at 50.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Footprint {
    /// The near box's Chebyshev radius, in chunks.
    pub half: i32,
    /// The light reach the box is dilated by, in chunks.
    pub reach: i32,
}

impl Footprint {
    /// Whether the chunk at offset `o` (chunks) from a focus chunk lies inside.
    pub fn contains(&self, o: [i32; 3]) -> bool {
        let gap2: i64 = o
            .iter()
            .map(|&d| i64::from((d.abs() - self.half - 1).max(0)).pow(2))
            .sum();
        gap2 < i64::from(self.reach).pow(2)
    }
}

impl Key {
    /// The job's class in the workers' order (`Queue::take`): a full load inside the
    /// footprint (every full load when none is set), a full load outside it, a LOD load.
    pub(super) fn class(&self) -> u8 {
        match (self.tier, self.outside) {
            (Tier::Full, false) => 0,
            (Tier::Full, true) => 2,
            (Tier::LodOnly, _) => 4,
        }
    }
}

#[derive(Clone)]
pub(super) struct Job {
    pub(super) key: Key,
}

/// A cached shell: a ball's squared radius, the focus step and whether the shell enters it.
pub(super) type ShellKey = (i64, [i32; 3], bool);

/// How an update's focus chunks differ from the last update's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refocus {
    /// The same chunks: nothing to do.
    Same,
    /// The single focus moved one chunk step (each axis by at most one): the queue shifts.
    Step([i32; 3]),
    /// Any other change: the queue is rebuilt and the next sweep scans all of residency.
    Jump,
}

/// The offsets from the new focus chunk of the chunks entering (`entering`) or leaving the
/// ball of squared radius `r2` when the focus steps by `d`: entering, `|o|^2 <= r2 < |o +
/// d|^2`; leaving, `|o + d|^2 <= r2 < |o|^2`. Ascending by x, then y, then z.
pub(super) fn shell_offsets(r2: i64, d: [i32; 3], entering: bool) -> Vec<[i32; 3]> {
    let r = (r2.max(0) as f64).sqrt() as i32 + 2;
    let len2 = |o: [i32; 3]| o.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>();
    let mut out = Vec::new();
    for x in -r..=r {
        for y in -r..=r {
            for z in -r..=r {
                let o = [x, y, z];
                let (now, was) = (len2(o), len2([x + d[0], y + d[1], z + d[2]]));
                let hit = if entering {
                    now <= r2 && was > r2
                } else {
                    was <= r2 && now > r2
                };
                if hit {
                    out.push(o);
                }
            }
        }
    }
    out
}

/// What the queue and the sweep read and write; see the module docs.
#[derive(Clone)]
pub(super) struct ResidencyPlan {
    pub(super) residency: Residency,
    pub(super) focus: Vec<ChunkCoord>,
    /// Set when the focus chunks change or a chunk arrives outside its band; the next `poll`
    /// sweeps residency for demotions and evictions.
    pub(super) sweep: bool,
    /// Every change goes through [`ResidencyPlan::set_resident`] and
    /// [`ResidencyPlan::unset_resident`], which keep `resident_full`.
    pub(super) resident: HashMap<ChunkCoord, Tier>,
    /// The `Tier::Full` entries of `resident`, kept by count so `stats` walks nothing.
    pub(super) resident_full: usize,
    /// The `Tier::Full` entries of `resident` as a set shared copy-on-write: a reader's snapshot
    /// ([`super::Streamer::full_chunks`]) is a reference count, and a change copies the set
    /// only while a snapshot is still held.
    pub(super) full: Arc<HashSet<ChunkCoord>>,
    /// Per-instance id and monotonic change log for [`super::Streamer::full_residency_delta`],
    /// allowing consumers (such as the bake thread) to maintain their own full set from deltas
    /// without cloning `full`'s `Arc`.
    full_id: u64,
    full_seq: u64,
    full_log_base: u64,
    full_log: VecDeque<(u64, ChunkCoord, bool)>,
    #[cfg(test)]
    pub(super) on_residency_mutate: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    pub(super) on_pending_blit: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Chunks with a load or demotion job queued or running, and the tier it produces.
    pub(super) in_flight: HashMap<ChunkCoord, Tier>,
    pub(super) load_failed: HashSet<ChunkCoord>,
    /// The tick at which each chunk with a full load was first wanted full.
    pub(super) wanted_since: HashMap<ChunkCoord, u64>,
    /// The next sweep scans all of residency: set by a jump, several focus points, the first
    /// update and `set_radii`. Otherwise a sweep visits the shells the single focus moved
    /// across since `swept_focus`, plus `recheck`.
    sweep_full: bool,
    swept_focus: Option<ChunkCoord>,
    /// Chunks inserted outside their band since the last sweep, which the next one checks.
    recheck: HashSet<ChunkCoord>,
    /// The evictions and demotions the last sweep found past its cap, each sorted: still
    /// resident, for the next sweep, which the flag `sweep` asks for. At the focus they were
    /// found at they stay due (nothing loads or demotes a chunk outside its band), so a sweep
    /// there takes them as they are; a moved focus classifies them anew.
    deferred: (Vec<(ChunkCoord, Tier)>, Vec<ChunkCoord>),
    /// Whether the last sweep evicted or demoted chunks; a focus move arriving while removals
    /// are active or deferred engages [`EVICT_MAX_PER_POLL`] scaling (ADR-0143).
    removed_last_sweep: bool,
    /// Active pace-matched eviction boost for sustained focus sweeps, cleared once `deferred`
    /// drains to zero.
    evict_pace_boost: bool,
    /// The offsets, from the new focus chunk, of a ball's entering or leaving shell for one
    /// focus step: by squared radius, step and `entering`.
    shells: HashMap<ShellKey, Arc<Vec<[i32; 3]>>>,
    /// Checks every incremental queue update and sweep against the full rebuild and scan.
    #[cfg(any(test, feature = "stream-oracle"))]
    pub(super) oracle: bool,
    #[cfg(any(test, feature = "stream-oracle"))]
    pub(super) oracle_checks: (u64, u64),
    /// `update` calls so far.
    pub(super) tick: u64,
    /// The priority footprint around each focus chunk, or none ([`Key`]).
    pub(super) priority: Option<Footprint>,
    /// The view the `Tier::Full` queue's keys are computed for (`Streamer::set_view`).
    pub(super) view: Option<StreamView>,
    /// Resident `Tier::Full` chunks known to be non-uniform (contain a material boundary).
    surface: HashSet<ChunkCoord>,
    /// Reference count of resident non-uniform `Tier::Full` chunks in each chunk's
    /// 26-neighborhood.
    surface_adj: HashMap<ChunkCoord, u8>,
}

impl ResidencyPlan {
    pub(super) fn new(residency: Residency) -> Self {
        Self {
            residency,
            focus: Vec::new(),
            sweep: false,
            resident: HashMap::new(),
            resident_full: 0,
            full: Arc::default(),
            full_id: NEXT_FULL_ID.fetch_add(1, Ordering::Relaxed),
            full_seq: 0,
            full_log_base: 0,
            full_log: VecDeque::new(),
            #[cfg(test)]
            on_residency_mutate: None,
            #[cfg(test)]
            on_pending_blit: None,
            in_flight: HashMap::new(),
            load_failed: HashSet::new(),
            wanted_since: HashMap::new(),
            sweep_full: true,
            swept_focus: None,
            recheck: HashSet::new(),
            deferred: (Vec::new(), Vec::new()),
            removed_last_sweep: false,
            evict_pace_boost: false,
            shells: HashMap::new(),
            #[cfg(any(test, feature = "stream-oracle"))]
            oracle: false,
            #[cfg(any(test, feature = "stream-oracle"))]
            oracle_checks: (0, 0),
            tick: 0,
            priority: None,
            view: None,
            surface: HashSet::new(),
            surface_adj: HashMap::new(),
        }
    }

    /// Updates `coord`'s non-uniform surface membership and its 26 neighbors' adjacency counts.
    pub(super) fn set_surface(&mut self, coord: ChunkCoord, non_uniform: bool) {
        if non_uniform {
            if self.surface.insert(coord) {
                for_neighbors_26(coord, |n| {
                    *self.surface_adj.entry(n).or_insert(0) += 1;
                });
            }
        } else if self.surface.remove(&coord) {
            for_neighbors_26(coord, |n| {
                if let std::collections::hash_map::Entry::Occupied(mut e) =
                    self.surface_adj.entry(n)
                {
                    if *e.get() <= 1 {
                        e.remove();
                    } else {
                        *e.get_mut() -= 1;
                    }
                }
            });
        }
    }

    /// Re-keys every queued job in `jobs` for the current focus, view and surface adjacency,
    /// sorting descending so `pop` takes the highest-priority job.
    pub(super) fn rekey_jobs(&self, jobs: &mut [Job]) {
        for job in jobs.iter_mut() {
            let c = job.key.coord;
            job.key = self.key(c, job.key.tier, job.key.d2);
        }
        jobs.sort_unstable_by_key(|j| std::cmp::Reverse(j.key));
    }

    /// Nearest focus chunk to `c`, or none with no focus.
    fn nearest_focus(&self, c: ChunkCoord) -> Option<ChunkCoord> {
        self.focus.iter().copied().min_by_key(|&f| c.distance2(f))
    }

    /// Whether a full load of `c` sorts after the footprint's: a footprint is set and `c`
    /// lies inside no focus chunk's.
    fn outside(&self, c: ChunkCoord) -> bool {
        self.priority.is_some_and(|f| {
            !self
                .focus
                .iter()
                .any(|a| f.contains([0, 1, 2].map(|k| c.0[k] - a.0[k])))
        })
    }

    /// The queue key of a load of `c` at `tier`, `d2` from the focus.
    fn key(&self, c: ChunkCoord, tier: Tier, d2: i64) -> Key {
        if tier != Tier::Full {
            return Key {
                tier,
                outside: false,
                view_band: 0,
                not_surface_adj: false,
                score: d2,
                d2,
                coord: c,
            };
        }
        let outside = self.outside(c);
        let (view_band, score) = match self.view {
            None => (0, d2),
            Some(v) => {
                let band = if self.focus.iter().any(|&f| v.frustum_holds_chunk(f, c)) {
                    0
                } else if self.focus.iter().any(|&f| v.holds_chunk(f, c)) {
                    1
                } else {
                    2
                };
                let score = match self.nearest_focus(c) {
                    Some(f) => v.chunk_score(f, c, d2),
                    None => d2,
                };
                (band, score)
            }
        };
        Key {
            tier,
            outside,
            view_band,
            not_surface_adj: !self.surface_adj.contains_key(&c),
            score,
            d2,
            coord: c,
        }
    }

    /// Takes new radii: the next sweep scans all of residency. The caller rebuilds the queue.
    pub(super) fn set_residency(&mut self, residency: Residency) {
        self.residency = residency;
        self.sweep = true;
        self.sweep_full = true;
    }

    /// Counts an update and takes its focus points. When the focus chunks changed, the next
    /// `poll` sweeps; a jump also makes that sweep a full scan.
    pub(super) fn refocus(&mut self, focus: &[VoxelCoord]) -> Refocus {
        self.tick += 1;
        let mut chunks: Vec<ChunkCoord> = focus.iter().map(|v| v.chunk()).collect();
        chunks.sort_unstable();
        chunks.dedup();
        if chunks == self.focus {
            return Refocus::Same;
        }
        if self.deferred() > 0 || self.removed_last_sweep {
            self.evict_pace_boost = true;
        }
        let step = match (self.focus.as_slice(), chunks.as_slice()) {
            ([a], [b]) => Some([0, 1, 2].map(|k| b.0[k] - a.0[k])).filter(|d| unit_step(*d)),
            _ => None,
        };
        self.focus = chunks;
        self.sweep = true;
        match step {
            Some(d) => Refocus::Step(d),
            None => {
                self.sweep_full = true;
                Refocus::Jump
            }
        }
    }

    /// The offsets from the new focus chunk of the chunks entering (`entering`) or leaving
    /// the ball of squared radius `r2` when the focus steps by `d`: entering, `|o|^2 <= r2 <
    /// |o + d|^2`; leaving, `|o + d|^2 <= r2 < |o|^2`.
    fn shell(&mut self, r2: i64, d: [i32; 3], entering: bool) -> Arc<Vec<[i32; 3]>> {
        self.shells
            .entry((r2, d, entering))
            .or_insert_with(|| Arc::new(shell_offsets(r2, d, entering)))
            .clone()
    }

    /// The queue after a one-step move of the single focus by `d`: [`ResidencyPlan::rebuild_jobs`]'s
    /// result, from the chunks whose want could change. With the oracle on, the rebuild is
    /// computed from the same state as well and a difference panics. The shift's counts
    /// ([`ResidencyPlan::shift_jobs`]).
    pub(super) fn shift_queue(&mut self, jobs: &mut Vec<Job>, d: [i32; 3]) -> (u64, u64) {
        #[cfg(any(test, feature = "stream-oracle"))]
        if self.oracle {
            let before = (
                jobs.clone(),
                self.in_flight.clone(),
                self.wanted_since.clone(),
            );
            let counts = self.shift_jobs(jobs, d);
            let shifted = (
                jobs.clone(),
                self.in_flight.clone(),
                self.wanted_since.clone(),
            );
            (*jobs, self.in_flight, self.wanted_since) = before;
            self.rebuild_jobs(jobs);
            let keys = |jobs: &[Job]| jobs.iter().map(|j| j.key).collect::<Vec<_>>();
            assert_eq!(keys(&shifted.0), keys(jobs), "incremental queue");
            assert_eq!(shifted.1, self.in_flight, "incremental in-flight set");
            assert_eq!(shifted.2, self.wanted_since, "incremental wanted_since");
            self.oracle_checks.0 += 1;
            return counts;
        }
        self.shift_jobs(jobs, d)
    }

    /// [`ResidencyPlan::shift_queue`]'s update itself. The chunks whose want could change are
    /// the queued jobs (re-keyed or dropped), the chunks entering the LOD ball, and those
    /// entering or leaving the full ball; every other wanted chunk keeps its tier and has a
    /// job, or needs none. The jobs drained and the chunks evaluated (the union of the drained
    /// jobs' chunks and the three shells'). Runs [`Shift`]'s stages in order.
    pub(super) fn shift_jobs(&mut self, jobs: &mut Vec<Job>, d: [i32; 3]) -> (u64, u64) {
        let mut s = Shift::new(std::mem::take(jobs), d);
        for k in 0..Shift::STAGES.len() {
            s.stage(self, k);
        }
        s.finish(jobs)
    }

    /// Smallest squared chunk distance from `c` to a focus chunk; `i64::MAX` with no focus.
    pub(super) fn d2(&self, c: ChunkCoord) -> i64 {
        self.focus
            .iter()
            .map(|f| c.distance2(*f))
            .min()
            .unwrap_or(i64::MAX)
    }

    /// The tier `c` is wanted in at the current focus, if any.
    pub(super) fn wanted_tier(&self, c: ChunkCoord) -> Option<Tier> {
        self.tier_at(self.d2(c))
    }

    /// The tier a chunk at squared chunk distance `d` from the focus is wanted in, if any.
    fn tier_at(&self, d: i64) -> Option<Tier> {
        if d <= self.residency.full2() {
            Some(Tier::Full)
        } else if d <= self.residency.lod2() {
            Some(Tier::LodOnly)
        } else {
            None
        }
    }

    /// Every chunk wanted at the current focus with its queue key, ascending.
    fn wanted(&self) -> Vec<Key> {
        let r = self.residency.r_lod.max(self.residency.r_full);
        let r2 = self.residency.lod2();
        let full2 = self.residency.full2();
        let mut keys = Vec::new();
        let mut seen = HashSet::new();
        for f in &self.focus {
            for dx in -r..=r {
                for dy in -r..=r {
                    for dz in -r..=r {
                        let o = [dx, dy, dz].map(i64::from);
                        if o.iter().map(|v| v * v).sum::<i64>() > r2 {
                            continue;
                        }
                        let coord = ChunkCoord([f.0[0] + dx, f.0[1] + dy, f.0[2] + dz]);
                        if self.focus.len() > 1 && !seen.insert(coord) {
                            continue;
                        }
                        let d2 = self.d2(coord);
                        let tier = if d2 <= full2 {
                            Tier::Full
                        } else {
                            Tier::LodOnly
                        };
                        keys.push(self.key(coord, tier, d2));
                    }
                }
            }
        }
        keys.sort_unstable();
        keys
    }

    /// Whether `key` needs a job: its chunk is not resident at the wanted tier (a full chunk
    /// also serves a LOD-only want), has no job, and has not failed to load.
    fn needs_job(&self, key: &Key) -> bool {
        let resident = self.resident.get(&key.coord);
        let satisfied = match key.tier {
            Tier::Full => resident == Some(&Tier::Full),
            Tier::LodOnly => resident.is_some(),
        };
        !satisfied
            && !self.in_flight.contains_key(&key.coord)
            && !self.load_failed.contains(&key.coord)
    }

    /// The queue for the current focus, replacing `jobs`: every wanted chunk that needs a job,
    /// sorted descending by key so a worker's `pop` takes the nearest. The jobs drained.
    pub(super) fn rebuild_jobs(&mut self, jobs: &mut Vec<Job>) -> u64 {
        let wanted = self.wanted();
        let drained = jobs.len() as u64;
        // Jobs still queued are not running: forget them, then queue what is wanted now.
        for job in jobs.drain(..) {
            self.in_flight.remove(&job.key.coord);
        }
        let mut rebuilt = Vec::new();
        let mut still_wanted = HashSet::new();
        for key in wanted {
            if key.tier == Tier::Full {
                still_wanted.insert(key.coord);
            }
            if !self.needs_job(&key) {
                continue;
            }
            if key.tier == Tier::Full {
                self.wanted_since.entry(key.coord).or_insert(self.tick);
            }
            self.in_flight.insert(key.coord, key.tier);
            rebuilt.push(Job { key });
        }
        self.wanted_since.retain(|c, _| still_wanted.contains(c));
        rebuilt.reverse();
        *jobs = rebuilt;
        drained
    }

    /// The key of a load for `c` if the current focus wants it at a tier it lacks, with the
    /// load marked in flight; for chunks whose job finished without leaving them at their
    /// wanted tier. The caller queues it.
    pub(super) fn requeue_key(&mut self, c: ChunkCoord) -> Option<Key> {
        let tier = self.wanted_tier(c)?;
        let key = self.key(c, tier, self.d2(c));
        if !self.needs_job(&key) {
            return None;
        }
        if tier == Tier::Full {
            self.wanted_since.entry(c).or_insert(self.tick);
        }
        self.in_flight.insert(c, tier);
        Some(key)
    }

    /// Chunks inserted outside their band, for the next sweep. The flag is set after this
    /// poll's sweep ran, so the next poll sweeps them even when nothing else moves.
    pub(super) fn recheck_later(&mut self, outside: Vec<ChunkCoord>) {
        self.sweep |= !outside.is_empty();
        self.recheck.extend(outside);
    }

    /// The sweep's evictions and demotions, each sorted, up to the pace-matched cap
    /// (`EVICT_PER_POLL..=EVICT_MAX_PER_POLL`, ADR-0143): the evictions first, then the
    /// demotions, each list in its order. The rest stay resident, are deferred and set `sweep`,
    /// so the next poll sweeps again; the order of a chunk's removal is the full lists' order,
    /// only its poll moves. A sweep after one-step moves of a single focus visits the chunks
    /// that crossed out of the keep balls since the last sweep, those inserted outside their
    /// band since and the deferred ones: every other resident chunk is inside its band, as the
    /// last sweep left it.
    pub(super) fn sweep_lists(&mut self) -> (Vec<(ChunkCoord, Tier)>, Vec<ChunkCoord>) {
        let (mut evict, mut demote) = self.sweep_all();
        let cap = self.evict_cap();
        let rest_evict = evict.split_off(evict.len().min(cap));
        let rest_demote = demote.split_off(demote.len().min(cap - evict.len()));
        self.deferred = (rest_evict, rest_demote);
        self.removed_last_sweep = !evict.is_empty() || !demote.is_empty();
        if self.deferred() == 0 {
            self.evict_pace_boost = false;
        }
        self.sweep |= self.deferred() > 0;
        (evict, demote)
    }

    /// Pace-matched per-poll removal slice (ADR-0143): at least [`EVICT_PER_POLL`], scaling
    /// with the one-step shell cross-section (`3 * (r_lod + h)^2`) and rising to
    /// [`EVICT_MAX_PER_POLL`] during sustained focus sweeps so departing chunks never backlog.
    fn evict_cap(&self) -> usize {
        if self.evict_pace_boost {
            return EVICT_MAX_PER_POLL;
        }
        let r_keep = (self.residency.r_lod.max(self.residency.r_full) + self.residency.hysteresis)
            .max(0) as usize;
        let shell_est = 3usize.saturating_mul(r_keep).saturating_mul(r_keep);
        EVICT_PER_POLL.max(shell_est).min(EVICT_MAX_PER_POLL)
    }

    /// The chunks the last sweep deferred past its cap.
    pub(super) fn deferred(&self) -> usize {
        self.deferred.0.len() + self.deferred.1.len()
    }

    /// Every eviction and demotion due at the current focus, each sorted: the uncapped lists
    /// [`ResidencyPlan::sweep_lists`] cuts.
    fn sweep_all(&mut self) -> (Vec<(ChunkCoord, Tier)>, Vec<ChunkCoord>) {
        let keep_full2 = self.residency.keep_full2();
        let keep_lod2 = self.residency.keep_lod2();
        let step = match (self.focus.as_slice(), self.swept_focus) {
            ([f], Some(g)) if !self.sweep_full => {
                Some((*f, [0, 1, 2].map(|k| f.0[k] - g.0[k]))).filter(|(_, d)| unit_step(*d))
            }
            _ => None,
        };
        let classify =
            |s: &Self, c: ChunkCoord, tier: Tier, evict: &mut Vec<_>, demote: &mut Vec<_>| {
                let d = s.d2(c);
                if d > keep_lod2 {
                    evict.push((c, tier));
                } else if tier == Tier::Full && d > keep_full2 {
                    demote.push(c);
                }
            };
        let full_scan = |s: &Self| {
            let (mut evict, mut demote) = (Vec::new(), Vec::new());
            #[expect(
                clippy::iter_over_hash_type,
                reason = "classify pushes per coord; both lists are sorted on the unique coord below"
            )]
            for (&c, &tier) in &s.resident {
                classify(s, c, tier, &mut evict, &mut demote);
            }
            evict.sort_unstable();
            demote.sort_unstable();
            (evict, demote)
        };
        let lists = match step {
            Some((f, d)) => {
                let mut visit: HashSet<ChunkCoord> = std::mem::take(&mut self.recheck);
                let (mut evict, mut demote) = std::mem::take(&mut self.deferred);
                if d != [0; 3] {
                    visit.extend(evict.drain(..).map(|(c, _)| c));
                    visit.extend(demote.drain(..));
                    for r2 in [keep_lod2, keep_full2] {
                        for o in self.shell(r2, d, false).iter() {
                            visit.insert(ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k])));
                        }
                    }
                }
                // At the same focus the deferred lists are kept whole and sorted; only the
                // chunks visited now are classified and merged in.
                let (kept_evict, kept_demote) = (evict.len(), demote.len());
                #[expect(
                    clippy::iter_over_hash_type,
                    reason = "classify pushes per coord; the lists are sorted and deduped below"
                )]
                for c in visit {
                    if let Some(&tier) = self.resident.get(&c) {
                        classify(self, c, tier, &mut evict, &mut demote);
                    }
                }
                if evict.len() > kept_evict {
                    evict.sort_unstable();
                    evict.dedup();
                }
                if demote.len() > kept_demote {
                    demote.sort_unstable();
                    demote.dedup();
                }
                #[cfg(any(test, feature = "stream-oracle"))]
                if self.oracle {
                    let full = full_scan(self);
                    assert_eq!((&evict, &demote), (&full.0, &full.1), "incremental sweep");
                    self.oracle_checks.1 += 1;
                }
                (evict, demote)
            }
            None => full_scan(self),
        };
        self.recheck.clear();
        self.deferred = (Vec::new(), Vec::new());
        self.sweep_full = false;
        self.swept_focus = match self.focus.as_slice() {
            [f] => Some(*f),
            _ => None,
        };
        lists
    }

    /// Records one transition into (`entered = true`) or out of (`entered = false`) `Tier::Full`.
    fn record_full_change(&mut self, coord: ChunkCoord, entered: bool) {
        self.full_seq += 1;
        self.full_log.push_back((self.full_seq, coord, entered));
        if self.full_log.len() > FULL_LOG_CAP
            && let Some((evicted_seq, _, _)) = self.full_log.pop_front()
        {
            self.full_log_base = evicted_seq;
        }
    }

    /// Pulls the `Tier::Full` changes since `cursor` and advances it, reading `self.full`
    /// without cloning its `Arc`.
    pub(super) fn full_residency_delta(
        &self,
        cursor: &mut FullResidencyCursor,
    ) -> FullResidencyDelta {
        if cursor.id == self.full_id && cursor.seq == self.full_seq {
            return FullResidencyDelta::Empty;
        }
        if cursor.id == self.full_id && cursor.seq >= self.full_log_base {
            let start = (cursor.seq - self.full_log_base) as usize;
            let mut net: BTreeMap<ChunkCoord, bool> = BTreeMap::new();
            for &(_, coord, entered) in self.full_log.range(start..) {
                net.insert(coord, entered);
            }
            cursor.seq = self.full_seq;
            if net.is_empty() {
                return FullResidencyDelta::Empty;
            }
            let mut loaded_full = Vec::new();
            let mut left_full = Vec::new();
            for (coord, entered) in net {
                if entered {
                    loaded_full.push(coord);
                } else {
                    left_full.push(coord);
                }
            }
            return FullResidencyDelta::Delta {
                loaded_full,
                left_full,
            };
        }
        cursor.id = self.full_id;
        cursor.seq = self.full_seq;
        let mut coords: Vec<ChunkCoord> = self.full.iter().copied().collect();
        coords.sort_unstable();
        FullResidencyDelta::Whole(coords)
    }

    /// Makes `coord` resident in `tier`, keeping the full count and full-residency delta log.
    pub(super) fn set_resident(&mut self, coord: ChunkCoord, tier: Tier) {
        #[cfg(test)]
        if let Some(cb) = &self.on_residency_mutate {
            cb();
        }
        let old = self.resident.insert(coord, tier);
        self.resident_full += usize::from(tier == Tier::Full);
        self.resident_full -= usize::from(old == Some(Tier::Full));
        match (old == Some(Tier::Full), tier == Tier::Full) {
            (false, true) => {
                Arc::make_mut(&mut self.full).insert(coord);
                self.record_full_change(coord, true);
            }
            (true, false) => {
                Arc::make_mut(&mut self.full).remove(&coord);
                self.record_full_change(coord, false);
                self.set_surface(coord, false);
            }
            _ => {}
        }
    }

    /// Makes `coord` not resident, keeping the full count and full-residency delta log.
    pub(super) fn unset_resident(&mut self, coord: ChunkCoord) {
        #[cfg(test)]
        if let Some(cb) = &self.on_residency_mutate {
            cb();
        }
        let old = self.resident.remove(&coord);
        self.resident_full -= usize::from(old == Some(Tier::Full));
        if old == Some(Tier::Full) {
            Arc::make_mut(&mut self.full).remove(&coord);
            self.record_full_change(coord, false);
            self.set_surface(coord, false);
        }
    }
}

/// A one-step shift's work, in the stages [`ResidencyPlan::shift_jobs`] runs in order, apart so
/// a bench can time each (`bench-internals`):
/// - `drain`: each queued job whose tier holds at the new focus is re-keyed in place (its new
///   `d2` and side of the priority footprint): it is still not resident at its tier, still in flight and not failed, so a rebuild
///   would queue it again with that key. A job whose tier changed or left is dropped from the
///   in-flight set and evaluated as a rebuild would ([`ResidencyPlan::requeue_key`]).
/// - `shells`: the chunks entering the LOD ball and entering or leaving the full ball, each
///   evaluated unless it is in flight (a queued job, already taken by `drain`, or a running
///   one, which needs no job); a chunk leaving the full ball also leaves `wanted_since`.
/// - `sort`: the new queue, descending by key.
///
/// The chunks evaluated keep their count, the union of the drained jobs' chunks and the
/// shells', found without a set: a job's chunk lies in a shell by its old `d2` (its key, at
/// the old focus) and its new one, and the shells overlap only where a chunk enters both balls.
pub(super) struct Shift {
    d: [i32; 3],
    drained: Vec<Job>,
    shifted: Vec<Job>,
    /// The drained jobs whose chunk lies in a shell.
    in_shells: u64,
    counts: (u64, u64),
}

impl Shift {
    /// The stages' names, in order.
    pub(super) const STAGES: [&'static str; 3] = ["drain", "shells", "sort"];

    fn new(drained: Vec<Job>, d: [i32; 3]) -> Self {
        Self {
            d,
            counts: (drained.len() as u64, 0),
            shifted: Vec::with_capacity(drained.len()),
            drained,
            in_shells: 0,
        }
    }

    /// Runs stage `k` of [`Shift::STAGES`] on `p`.
    fn stage(&mut self, p: &mut ResidencyPlan, k: usize) {
        let f = p.focus[0];
        let at = |o: &[i32; 3]| ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k]));
        let (full2, lod2) = (p.residency.full2(), p.residency.lod2());
        // Whether a chunk at squared distance `was` from the old focus and `now` from the new
        // one leaves the full ball, enters the LOD ball or enters the full ball.
        let leaves_full = |was: i64, now: i64| was <= full2 && now > full2;
        let enters = |r2: i64, was: i64, now: i64| now <= r2 && was > r2;
        match k {
            0 => {
                for job in self.drained.drain(..) {
                    let c = job.key.coord;
                    let (was, now) = (job.key.d2, p.d2(c));
                    self.in_shells += u64::from(
                        leaves_full(was, now) || enters(lod2, was, now) || enters(full2, was, now),
                    );
                    if p.tier_at(now) == Some(job.key.tier) {
                        self.shifted.push(Job {
                            key: p.key(c, job.key.tier, now),
                        });
                        continue;
                    }
                    p.in_flight.remove(&c);
                    if let Some(key) = p.requeue_key(c) {
                        self.shifted.push(Job { key });
                    }
                }
            }
            1 => {
                let len2 = |o: &[i32; 3]| o.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>();
                let was = |o: &[i32; 3]| len2(&[0, 1, 2].map(|k| o[k] + self.d[k]));
                let (leaving_full, entering_lod, entering_full) = (
                    p.shell(full2, self.d, false),
                    p.shell(lod2, self.d, true),
                    p.shell(full2, self.d, true),
                );
                for o in leaving_full.iter() {
                    p.wanted_since.remove(&at(o));
                }
                let both = entering_lod
                    .iter()
                    .filter(|o| enters(full2, was(o), len2(o)))
                    .count();
                for o in leaving_full
                    .iter()
                    .chain(entering_lod.iter())
                    .chain(entering_full.iter())
                {
                    let c = at(o);
                    if p.in_flight.contains_key(&c) {
                        continue;
                    }
                    if let Some(key) = p.requeue_key(c) {
                        self.shifted.push(Job { key });
                    }
                }
                let shells = leaving_full.len() + entering_lod.len() + entering_full.len() - both;
                self.counts.1 = self.counts.0 + shells as u64 - self.in_shells;
            }
            _ => self
                .shifted
                .sort_unstable_by_key(|j| std::cmp::Reverse(j.key)),
        }
    }

    /// The new queue into `jobs`; the jobs drained and the chunks evaluated.
    fn finish(self, jobs: &mut Vec<Job>) -> (u64, u64) {
        *jobs = self.shifted;
        self.counts
    }
}

/// A seeded plan with a long queue and a one-chunk focus step, for timing [`Shift`]'s stages
/// apart (the `stream_shift` bench). `ResidencyPlan` reads no clock; the bench times each stage call.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub struct ShiftBench {
    plan: ResidencyPlan,
    jobs: Vec<Job>,
    d: [i32; 3],
}

#[cfg(feature = "bench-internals")]
impl ShiftBench {
    /// Radii `r_full` and `r_lod` at the origin's chunk, the queue rebuilt and its nearest
    /// jobs loaded until `queued` are left, then the focus stepped one chunk along +x.
    pub fn new(r_full: i32, r_lod: i32, queued: usize) -> Self {
        let mut plan = ResidencyPlan::new(Residency {
            r_full,
            r_lod,
            hysteresis: 1,
            clip: None,
        });
        plan.refocus(&[VoxelCoord([0, 0, 0])]);
        let mut jobs = Vec::new();
        plan.rebuild_jobs(&mut jobs);
        while jobs.len() > queued {
            let key = jobs.pop().expect("a queued job").key;
            plan.in_flight.remove(&key.coord);
            plan.wanted_since.remove(&key.coord);
            plan.set_resident(key.coord, key.tier);
        }
        let d = [1, 0, 0];
        let edge = crate::coords::CHUNK_EDGE;
        assert_eq!(plan.refocus(&[VoxelCoord([edge, 0, 0])]), Refocus::Step(d));
        let (full2, lod2) = (plan.residency.full2(), plan.residency.lod2());
        for (r2, entering) in [(full2, false), (lod2, true), (full2, true)] {
            plan.shell(r2, d, entering);
        }
        Self { plan, jobs, d }
    }

    /// The jobs queued before the step.
    pub fn queued(&self) -> usize {
        self.jobs.len()
    }

    /// The stages' names, in the order [`ShiftRun::stage`] takes them.
    pub fn stages() -> &'static [&'static str] {
        &Shift::STAGES
    }

    /// A fresh copy of the `ResidencyPlan` and the queue, the step not yet applied.
    pub fn start(&self) -> ShiftRun {
        ShiftRun {
            plan: self.plan.clone(),
            shift: Shift::new(self.jobs.clone(), self.d),
        }
    }
}

/// One shift of a [`ShiftBench`], run a stage at a time.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub struct ShiftRun {
    plan: ResidencyPlan,
    shift: Shift,
}

#[cfg(feature = "bench-internals")]
impl ShiftRun {
    /// Runs stage `k` of [`ShiftBench::stages`].
    pub fn stage(&mut self, k: usize) {
        self.shift.stage(&mut self.plan, k);
    }

    /// The jobs drained, the chunks evaluated and the jobs queued after the step.
    pub fn finish(self) -> (u64, u64, usize) {
        let mut jobs = Vec::new();
        let (drained, eval) = self.shift.finish(&mut jobs);
        (drained, eval, jobs.len())
    }
}

/// Test support: the streamer's queue decisions without its workers, so a test reads the order
/// the workers would pop. Every one-step shift is checked against the full rebuild (the
/// oracle). Feature `stream-oracle`.
#[cfg(any(test, feature = "stream-oracle"))]
#[doc(hidden)]
pub struct QueuePlan {
    plan: ResidencyPlan,
    jobs: Vec<Job>,
}

#[cfg(any(test, feature = "stream-oracle"))]
impl QueuePlan {
    /// A plan with no focus and an empty queue.
    pub fn new(residency: Residency) -> Self {
        let mut plan = ResidencyPlan::new(residency);
        plan.oracle = true;
        Self {
            plan,
            jobs: Vec::new(),
        }
    }

    /// Sets the priority footprint and rebuilds the queue, as [`super::Streamer::set_priority`].
    pub fn set_priority(&mut self, f: Option<Footprint>) {
        self.plan.priority = f;
        self.plan.rebuild_jobs(&mut self.jobs);
    }

    /// Takes the focus points, shifting or rebuilding the queue, as [`super::Streamer::update`].
    pub fn update(&mut self, focus: &[VoxelCoord]) {
        match self.plan.refocus(focus) {
            Refocus::Same => {}
            Refocus::Step(d) => {
                self.plan.shift_queue(&mut self.jobs, d);
            }
            Refocus::Jump => {
                self.plan.rebuild_jobs(&mut self.jobs);
            }
        }
    }

    /// The queued loads in the order the workers pop them.
    pub fn order(&self) -> Vec<(ChunkCoord, Tier)> {
        self.jobs
            .iter()
            .rev()
            .map(|j| (j.key.coord, j.key.tier))
            .collect()
    }

    /// The next `n` loads popped and made resident at their tier, as a worker's load and the
    /// next poll's insert; returns them.
    pub fn load(&mut self, n: usize) -> Vec<(ChunkCoord, Tier)> {
        let mut out = Vec::new();
        while out.len() < n {
            let Some(job) = self.jobs.pop() else { break };
            let (c, tier) = (job.key.coord, job.key.tier);
            self.plan.in_flight.remove(&c);
            self.plan.wanted_since.remove(&c);
            self.plan.set_resident(c, tier);
            out.push((c, tier));
        }
        out
    }

    /// The incremental updates the oracle checked so far.
    pub fn oracle_checks(&self) -> u64 {
        self.plan.oracle_checks.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(r_full: i32, r_lod: i32) -> ResidencyPlan {
        ResidencyPlan::new(Residency {
            r_full,
            r_lod,
            hysteresis: 1,
            clip: None,
        })
    }

    /// The full set follows every tier change, and a snapshot taken before a change keeps its
    /// answers.
    #[test]
    fn the_full_set_is_the_full_tier_and_a_snapshot_keeps_its_answers() {
        let mut p = plan(2, 2);
        let (a, b) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
        p.set_resident(a, Tier::Full);
        p.set_resident(b, Tier::LodOnly);
        let snap = p.full.clone();
        p.set_resident(b, Tier::Full);
        p.set_resident(a, Tier::LodOnly);
        assert!(
            snap.contains(&a) && !snap.contains(&b),
            "the snapshot is unchanged"
        );
        assert!(!p.full.contains(&a) && p.full.contains(&b));
        p.unset_resident(b);
        assert!(p.full.is_empty());
        assert_eq!(p.resident_full, 0);
    }

    #[test]
    fn queue_runs_nearest_first_with_ties_by_coordinate() {
        let mut p = plan(2, 2);
        p.focus = vec![ChunkCoord([0, 0, 0])];
        let order: Vec<[i32; 3]> = p.wanted().iter().map(|k| k.coord.0).collect();
        assert_eq!(order.len(), 33);
        assert_eq!(order[0], [0, 0, 0]);
        assert_eq!(
            order[1..7],
            [
                [-1, 0, 0],
                [0, -1, 0],
                [0, 0, -1],
                [0, 0, 1],
                [0, 1, 0],
                [1, 0, 0]
            ]
        );
        let ring2: Vec<[i32; 3]> = order[7..19].to_vec();
        let mut expect: Vec<[i32; 3]> = Vec::new();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1i32 {
                    if x * x + y * y + z * z == 2 {
                        expect.push([x, y, z]);
                    }
                }
            }
        }
        expect.sort_unstable();
        assert_eq!(ring2, expect);

        // The queue the workers pop from holds the same order.
        let mut jobs = Vec::new();
        p.rebuild_jobs(&mut jobs);
        let popped: Vec<[i32; 3]> = jobs.iter().rev().map(|j| j.key.coord.0).collect();
        assert_eq!(popped, order);
    }

    #[test]
    fn full_loads_come_before_every_lod_load() {
        let mut p = plan(1, 2);
        p.focus = vec![ChunkCoord([0, 0, 0])];
        let mut jobs = Vec::new();
        p.rebuild_jobs(&mut jobs);
        let tiers: Vec<Tier> = jobs.iter().rev().map(|j| j.key.tier).collect();
        assert_eq!(tiers.len(), 33);
        assert!(tiers[..7].iter().all(|&t| t == Tier::Full));
        assert!(tiers[7..].iter().all(|&t| t == Tier::LodOnly));
    }

    /// One focus stepped by one chunk along each kind of step (an axis, a face diagonal, a
    /// corner diagonal), with chunks resident, running and queued: the shifted queue, the
    /// in-flight set and `wanted_since` equal a rebuild's from the same state.
    #[test]
    fn a_one_step_shift_gives_the_rebuilds_queue() {
        let mut p = plan(2, 4);
        assert_eq!(p.refocus(&[VoxelCoord([0, 0, 0])]), Refocus::Jump);
        let mut jobs = Vec::new();
        p.rebuild_jobs(&mut jobs);
        // The nearest twelve jobs taken by workers: nine loaded, three still running.
        for i in 0..12 {
            let key = jobs.pop().expect("a queued job").key;
            if i < 9 {
                p.in_flight.remove(&key.coord);
                p.wanted_since.remove(&key.coord);
                p.set_resident(key.coord, key.tier);
            }
        }
        let mut at = [0, 0, 0];
        for d in [[1, 0, 0], [0, -1, 1], [1, 1, 1]] {
            at = [0, 1, 2].map(|k| at[k] + d[k]);
            assert_eq!(
                p.refocus(&[VoxelCoord(at.map(|c| c * 64))]),
                Refocus::Step(d)
            );
            let (mut fresh, mut fresh_jobs) = (p.clone(), jobs.clone());
            p.shift_jobs(&mut jobs, d);
            fresh.rebuild_jobs(&mut fresh_jobs);
            let keys = |jobs: &[Job]| jobs.iter().map(|j| j.key).collect::<Vec<_>>();
            assert!(!jobs.is_empty(), "step {d:?}");
            assert_eq!(keys(&jobs), keys(&fresh_jobs), "step {d:?}");
            assert_eq!(p.in_flight, fresh.in_flight, "step {d:?}");
            assert_eq!(p.wanted_since, fresh.wanted_since, "step {d:?}");
        }
    }

    /// A one-step move evaluates the union of the drained jobs' chunks and the three shells
    /// (the full ball's leaving and entering, the LOD ball's entering), and counts the jobs
    /// drained; a rebuild counts its drained jobs.
    #[test]
    fn a_step_counts_the_chunks_it_evaluates() {
        let mut p = plan(2, 4);
        assert_eq!(p.refocus(&[VoxelCoord([0, 0, 0])]), Refocus::Jump);
        let mut jobs = Vec::new();
        assert_eq!(p.rebuild_jobs(&mut jobs), 0);
        // The nearest five taken by workers and loaded.
        for _ in 0..5 {
            let key = jobs.pop().expect("a queued job").key;
            p.in_flight.remove(&key.coord);
            p.wanted_since.remove(&key.coord);
            p.set_resident(key.coord, key.tier);
        }
        let d = [1, 0, 0];
        assert_eq!(p.refocus(&[VoxelCoord([64, 0, 0])]), Refocus::Step(d));
        let f = p.focus[0];
        let (full2, lod2) = (p.residency.full2(), p.residency.lod2());
        let mut union: HashSet<ChunkCoord> = jobs.iter().map(|j| j.key.coord).collect();
        for (r2, entering) in [(full2, false), (lod2, true), (full2, true)] {
            for o in p.shell(r2, d, entering).iter() {
                union.insert(ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k])));
            }
        }
        let drained = jobs.len() as u64;
        assert!(drained > 0 && union.len() as u64 > drained);
        assert_eq!(p.shift_jobs(&mut jobs, d), (drained, union.len() as u64));
        let queued = jobs.len() as u64;
        assert_eq!(p.refocus(&[VoxelCoord([640, 0, 0])]), Refocus::Jump);
        assert_eq!(p.rebuild_jobs(&mut jobs), queued);
    }
}
