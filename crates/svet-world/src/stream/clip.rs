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
//! Clip jobs run after every near job (the worker takes them last). Among themselves a *ring*
//! job (a clip chunk reaching past its finer level's switch distance, where it is drawn) runs
//! before a *fallback* job (a clip chunk wholly inside it, drawn only where a finer chunk is
//! absent), then nearer first by the squared distance in voxels from the centre of the
//! nearest focus full chunk to the clip chunk's centre, then by coordinate. Level `k` takes
//! over at `s_k = (r_(k-1) - 2) x 64 x 2^(k-1)` voxels, with `r_0 = r_full` and `r_k =
//! r_clip`. Keys are recomputed whenever the focus full chunks change.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::residency::{ShellKey, shell_offsets};
use super::unit_step;
use crate::clip::{CLIP_LEVELS, ClipCoord, ClipResidency};
use crate::coords::{CHUNK_EDGE, ChunkCoord};

/// A clip job's queue key: smaller runs first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ClipKey {
    /// Wholly inside its finer level's switch distance.
    pub(super) fallback: bool,
    /// Squared voxels from the nearest focus full chunk's centre to the clip chunk's centre.
    pub(super) d2: i64,
    pub(super) at: ClipCoord,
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
            #[cfg(any(test, feature = "stream-oracle"))]
            oracle_checks: (0, 0),
        }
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
        for k in jobs.iter_mut() {
            *k = self.key(k.at, focus, r_full);
        }
        jobs.sort_unstable_by(|a, b| b.cmp(a));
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
        let finer = if at.level == 1 {
            r_full
        } else {
            self.cfg.r_clip
        };
        let switch = ((i64::from(finer) - 2).max(0) * i64::from(CHUNK_EDGE)) << (k - 1);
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
        ClipKey {
            fallback: switch > 0 && far2 <= switch * switch,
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
