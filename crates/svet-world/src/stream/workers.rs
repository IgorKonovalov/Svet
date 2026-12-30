//! The stream's worker pool: the shared queue the workers take jobs from, the loads from
//! persistence or the source, the spill writes and the demotions' mips.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};

use super::clip::{ClipKey, StreamView, key_of as clip_key_of};
use super::residency::for_neighbors_26;
use super::types::{ChunkMap, ChunkSet, SharedFocus};
use super::{Job, Key, Streamer, Tier};
use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipChunk, ClipCoord, ClipFill};
use crate::coords::{CHUNK_BRICKS, ChunkCoord, brick_of_slot};
use crate::mips::{ChunkMips, MipRule};
use crate::persist::{self, Persisted, SpillError, SpillIo, chunk_bytes};
use crate::source::WorldSource;
use crate::store::read;

#[cfg(doc)]
use super::{DEFAULT_KEEP_CAP_BYTES, StreamEvents};

/// Write `coord`'s RAM entry of sequence number `seq` to a spill file.
pub(super) struct SpillJob {
    pub(super) coord: ChunkCoord,
    pub(super) seq: u64,
}

/// Build an edited full chunk's mips under the far field's rule, for the edit overlay. `seq`
/// orders the overlay builds of one chunk: a later one read a later state of it.
pub(super) struct OverlayJob {
    pub(super) coord: ChunkCoord,
    pub(super) chunk: Arc<RwLock<Chunk>>,
    pub(super) seq: u64,
}

/// Build the mips of a chunk that just left the store.
pub(super) struct DemoteJob {
    pub(super) coord: ChunkCoord,
    pub(super) chunk: Arc<RwLock<Chunk>>,
}

/// The un-stamped base chunk a LOD-only load built its mips from, so the poll thread can
/// peek any pending stamp into a copy without touching persisted or kept chunks.
pub(super) enum LodChunk {
    Generated(Box<Chunk>),
    Spilled(Box<Chunk>),
    Ram(Arc<RwLock<Chunk>>),
}

pub(super) enum Done {
    /// A full chunk, generated from the source (`restored` and `kept` false), taken back from
    /// persistence or taken from the keep.
    Full {
        coord: ChunkCoord,
        chunk: Arc<RwLock<Chunk>>,
        restored: bool,
        kept: bool,
        /// Whether `chunk` contains more than one material (non-uniform surface chunk).
        non_uniform: bool,
        /// The caller's hook's result on it ([`Streamer::set_prep`]), if one is set.
        prepared: Option<Prepared>,
        /// Its take ordinal ([`Queue::full_taken`] as the worker took the job).
        taken: u64,
    },
    /// Mips for a LOD-only load; `generated` when the full chunk came from the source, and
    /// `chunk` the base chunk it came from (also placed in the keep when generated and the
    /// keep is on).
    Lod {
        coord: ChunkCoord,
        mips: Arc<ChunkMips>,
        generated: bool,
        chunk: LodChunk,
    },
    Demoted {
        coord: ChunkCoord,
        mips: Arc<ChunkMips>,
    },
    LoadFailed {
        coord: ChunkCoord,
        kind: SpillError,
    },
    Spilled {
        coord: ChunkCoord,
        result: Result<(), SpillError>,
    },
    /// A coarse call's answer: `None` when the source answered [`ClipFill::Unsupported`].
    Clip {
        at: ClipCoord,
        chunk: Option<ClipChunk>,
        /// The caller's hook's result on it ([`ChunkPrep::prepare_clip`]), if any.
        prepared: Option<Prepared>,
    },
    /// An overlay build's mips under the far field's rule.
    Overlay {
        coord: ChunkCoord,
        seq: u64,
        mips: Arc<ChunkMips>,
    },
    /// A popped out-of-ball unedited load job skipped via [`SharedFocus`] (ADR-0143).
    Skipped {
        coord: ChunkCoord,
    },
    /// A popped out-of-ball clip job skipped via [`SharedFocus`] (ADR-0143).
    ClipSkipped {
        at: ClipCoord,
    },
    Panicked(Box<dyn std::any::Any + Send>),
}

/// Snapshot published in `O(1)` by [`Streamer::turn_view`] so stream workers re-bucket queued
/// near and clip jobs lazily off the render thread (ADR-0143).
#[derive(Clone)]
pub(super) struct ViewSnapshot {
    pub(super) focus: Vec<ChunkCoord>,
    pub(super) r_full: i32,
    pub(super) view: Option<StreamView>,
    pub(super) clip_levels: u8,
    pub(super) clip_r_clip: i32,
}

#[derive(Default)]
pub(super) struct Queue {
    /// Sorted descending by key, so `pop` takes the nearest.
    pub(super) jobs: Vec<Job>,
    /// `Tier::Full` jobs dynamically promoted to `not_surface_adj = false` since the last
    /// rebuild/shift, sorted descending by key; disjoint from `jobs \ promoted`.
    pub(super) boosted: Vec<Job>,
    /// Coords whose stale `not_surface_adj = true` entry still sits in `jobs` because a
    /// promoted copy lives in `boosted`.
    pub(super) promoted: ChunkSet,
    /// Currently queued `Tier::Full` jobs in `jobs` with `not_surface_adj == true`, indexed
    /// for O(1) neighbor promotion when a surface chunk finishes.
    pub(super) unboosted: ChunkMap<Key>,
    /// Bounding box of `unboosted` coords (inclusive) for O(1) rejection of distant level-3
    /// clip chunks.
    unboosted_bounds: Option<([i32; 3], [i32; 3])>,
    /// Spill writes and demotions, taken before any load.
    pub(super) io: VecDeque<SpillJob>,
    pub(super) demote: VecDeque<DemoteJob>,
    /// Overlay builds, taken after the demotions and before any load.
    pub(super) overlay: VecDeque<OverlayJob>,
    /// Clip chunks to generate, sorted descending by key, taken among the loads
    /// ([`Queue::take`]).
    pub(super) clip: Vec<ClipKey>,
    pub(super) shutdown: bool,
    /// The full jobs taken since the streamer started: a worker counts each one as it pops
    /// it, under this lock, so the n-th full job taken carries ordinal n (the first is 1).
    pub(super) full_taken: u64,
    /// The chunks LOD-only loads generated, which a full job takes as it is popped.
    pub(super) keep: Keep,
    /// Sole-owner unedited chunks evicted on the poll thread, freed in batches on worker threads.
    pub(super) trash: Vec<Box<Chunk>>,
    /// Lockstep ([`Streamer::set_lockstep`]): the workers take a job only while `released`.
    pub(super) lockstep: bool,
    pub(super) released: bool,
    /// Jobs a worker has taken and not yet sent the result of.
    pub(super) running: usize,
    /// Last [`SharedFocus::view_epoch`] applied to `jobs` and `clip`.
    pub(super) view_epoch: u64,
}

/// The chunks LOD-only loads generated, kept for their promotion (ADR-0111). The streamer
/// holds every entry's chunk LOD-only resident with no persisted copy: it inserts an entry
/// when the LOD load lands, and removes it when the chunk is evicted, when a full job takes
/// it, and when the cap trims it. An entry is the chunk the source gives for its coordinate,
/// so a promotion from it equals a generation.
#[derive(Default)]
pub(super) struct Keep {
    chunks: ChunkMap<(Box<Chunk>, u64)>,
    pub(super) bytes: u64,
}

impl Keep {
    pub(super) fn insert(&mut self, coord: ChunkCoord, chunk: Box<Chunk>) -> Option<Box<Chunk>> {
        let bytes = chunk_bytes(&chunk);
        self.bytes += bytes;
        if let Some((old_chunk, old)) = self.chunks.insert(coord, (chunk, bytes)) {
            self.bytes -= old;
            Some(old_chunk)
        } else {
            None
        }
    }

    pub(super) fn take(&mut self, coord: ChunkCoord) -> Option<Box<Chunk>> {
        let (chunk, bytes) = self.chunks.remove(&coord)?;
        self.bytes -= bytes;
        Some(chunk)
    }

    pub(super) fn len(&self) -> usize {
        self.chunks.len()
    }

    pub(super) fn coords(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.chunks.keys().copied()
    }

    /// Over `cap`, removes entries farthest first by `d2` (ties to the larger coordinate) into
    /// `dropped` until `self.bytes <= cap` so the caller can deallocate outside `Mutex<Queue>`.
    pub(super) fn trim_into(
        &mut self,
        cap: u64,
        d2: impl Fn(ChunkCoord) -> i64,
        dropped: &mut Vec<Box<Chunk>>,
    ) {
        while self.bytes > cap {
            let mut order: Vec<(i64, ChunkCoord)> = self.coords().map(|c| (d2(c), c)).collect();
            let mean = (self.bytes / order.len() as u64).max(1);
            let over = usize::try_from((self.bytes - cap).div_ceil(mean)).unwrap_or(usize::MAX);
            let at = order.len() - over.clamp(1, order.len());
            order.select_nth_unstable(at);
            let mut far = order.split_off(at);
            far.sort_unstable();
            while self.bytes > cap {
                let Some((_, c)) = far.pop() else { break };
                if let Some(ch) = self.take(c) {
                    dropped.push(ch);
                }
            }
        }
    }
}

impl Streamer {
    /// Sets the keep's cap in bytes ([`DEFAULT_KEEP_CAP_BYTES`] until set): the keep trims to
    /// it now, and at 0 it empties and the LOD-only loads keep nothing.
    pub fn set_keep_cap_bytes(&mut self, bytes: u64) {
        self.shared.keep_cap.store(bytes, Ordering::Relaxed);
        let mut dropped = Vec::new();
        lock(&self.shared.queue)
            .keep
            .trim_into(bytes, |c| self.plan.d2(c), &mut dropped);
    }

    /// The keep's cap in bytes ([`Streamer::set_keep_cap_bytes`]).
    pub fn keep_cap_bytes(&self) -> u64 {
        self.shared.keep_cap.load(Ordering::Relaxed)
    }

    /// The chunks in the keep, ascending.
    pub fn kept(&self) -> Vec<ChunkCoord> {
        let mut v: Vec<ChunkCoord> = lock(&self.shared.queue).keep.coords().collect();
        v.sort_unstable();
        v
    }

    /// Puts the LOD-only loads' generated chunks in the keep, takes the evicted LOD chunks out
    /// of it, trims to its cap, and queues `trash` for worker-thread deallocation (capping
    /// retained trash at `16_384` chunks so memory stays strictly bounded).
    pub(super) fn commit_keep(
        &mut self,
        kept: Vec<(ChunkCoord, Box<Chunk>)>,
        evict: &[(ChunkCoord, Tier)],
        mut trash: Vec<Box<Chunk>>,
    ) {
        const TRASH_CAP: usize = 16_384;
        let has_lod_evict = evict.iter().any(|&(_, t)| t == Tier::LodOnly);
        if kept.is_empty() && !has_lod_evict && trash.is_empty() {
            return;
        }
        let mut overflow = Vec::new();
        let mut wake = false;
        {
            let mut q = lock(&self.shared.queue);
            for (coord, chunk) in kept {
                if let Some(old) = q.keep.insert(coord, chunk) {
                    trash.push(old);
                }
            }
            if q.keep.len() > 0 && has_lod_evict {
                for &(coord, tier) in evict {
                    if tier == Tier::LodOnly
                        && let Some(ch) = q.keep.take(coord)
                    {
                        trash.push(ch);
                    }
                }
            }
            if !q.keep.chunks.is_empty() {
                q.keep
                    .trim_into(self.keep_cap_bytes(), |c| self.plan.d2(c), &mut trash);
            }
            if !trash.is_empty() {
                q.trash.append(&mut trash);
                if q.trash.len() > TRASH_CAP {
                    overflow = q.trash.split_off(TRASH_CAP);
                }
                wake = !q.lockstep;
            }
        }
        if wake {
            self.shared.wake.notify_all();
        }
        drop(overflow);
    }
}

pub(super) struct Shared {
    pub(super) queue: Mutex<Queue>,
    pub(super) wake: Condvar,
    /// Notified when a worker finishes a job, for a lockstep poll.
    pub(super) finished: Condvar,
    pub(super) persisted: Mutex<Persisted>,
    pub(super) spill_dir: Option<PathBuf>,
    pub(super) world_key: u64,
    /// The file operations the spill goes through ([`Streamer::set_spill_io`]).
    pub(super) io: RwLock<Arc<dyn SpillIo>>,
    /// The caller's hook, run on each full chunk a worker loads ([`Streamer::set_prep`]).
    pub(super) prep: RwLock<Option<Arc<dyn ChunkPrep>>>,
    /// The rule the coarse calls pass ([`crate::lod::ClipResidency::rule`]).
    pub(super) clip_rule: MipRule,
    /// The keep's cap in bytes ([`Streamer::set_keep_cap_bytes`]): at 0 a LOD-only load drops
    /// the chunk it generated, as the keep is off.
    pub(super) keep_cap: AtomicU64,
    /// Atomic focus and view-epoch snapshot (ADR-0143).
    pub(super) focus: SharedFocus,
    /// Latest view snapshot for off-thread worker re-bucketing on [`SharedFocus::view_epoch`].
    pub(super) pending_view: Mutex<Option<ViewSnapshot>>,
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Work {
    /// A load, with its take ordinal when it is a full one (0 for a LOD load), and the
    /// chunk a full one took from the keep.
    Load(Key, u64, Option<Box<Chunk>>),
    /// A popped load skipped as stale via [`SharedFocus`].
    SkipLoad(ChunkCoord),
    Spill(SpillJob),
    Demote(DemoteJob),
    Overlay(OverlayJob),
    Clip(ClipCoord),
    /// A popped clip job skipped as stale via [`SharedFocus`].
    SkipClip(ClipCoord),
    /// Evicted sole-owner chunks to deallocate on a worker thread.
    Trash(Vec<Box<Chunk>>),
}

/// Work the caller has the stream workers do on each full chunk they load (ADR-0017): a pure
/// function of the chunk's content, whose result the world carries to [`Streamer::poll`]'s
/// events and never reads. A caller keeps an inline path for a chunk with no result, and
/// throws a result away once the chunk is edited ([`Chunk::is_edited`]).
pub trait ChunkPrep: Send + Sync {
    /// The result for chunk `coord`, a pure function of its content `chunk`.
    fn prepare(&self, coord: ChunkCoord, chunk: &Chunk) -> Prepared;

    /// The result for clip chunk `at` the worker generated, a pure function of its content
    /// `chunk`, or none (the default). It arrives in [`super::StreamEvents::clip_prepared`]
    /// unless the edit overlay rewrote the chunk before its insertion.
    fn prepare_clip(&self, at: ClipCoord, chunk: &ClipChunk) -> Option<Prepared> {
        let _ = (at, chunk);
        None
    }
}

/// A [`ChunkPrep`] result, opaque to the world. Two are equal when they are the same value.
#[derive(Clone)]
pub struct Prepared(pub Arc<dyn std::any::Any + Send + Sync>);

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Prepared(..)")
    }
}

impl PartialEq for Prepared {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Prepared {}

/// `done` with the hook's result where it is a full chunk or a clip chunk and a hook is set.
fn prepare(shared: &Shared, mut done: Done) -> Done {
    if let Done::Clip {
        at,
        chunk: Some(chunk),
        prepared,
    } = &mut done
    {
        let hook = shared
            .prep
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(h) = hook {
            *prepared = h.prepare_clip(*at, chunk);
        }
        return done;
    }
    if let Done::Full {
        coord,
        chunk,
        prepared,
        ..
    } = &mut done
    {
        let hook = shared
            .prep
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(h) = hook {
            *prepared = Some(h.prepare(*coord, &read(chunk)));
        }
    }
    done
}

/// Whether `chunk` contains more than one material (non-uniform surface chunk vs pure air or
/// deep uniform rock).
pub(super) fn chunk_is_non_uniform(chunk: &Chunk) -> bool {
    let first = match chunk.brick(0) {
        Brick::Uniform(m) => *m,
        Brick::Full(_) => return true,
    };
    chunk.bricks()[1..].iter().any(|b| match b {
        Brick::Uniform(m) => *m != first,
        Brick::Full(_) => true,
    })
}

/// Full-chunk coordinates inside a level-3 `ClipChunk::Cells` whose brick (one `64^3` full
/// chunk at level 3) holds a material transition or borders a different brick.
fn level3_surface_chunks(at: ClipCoord, chunk: &ClipChunk) -> Vec<ChunkCoord> {
    if at.level != 3 {
        return Vec::new();
    }
    let ClipChunk::Cells(c) = chunk else {
        return Vec::new();
    };
    let base = at.chunk.0.map(|v| v << 3);
    let bricks = c.bricks();
    let mut out = Vec::new();
    const DIRS: [[i32; 3]; 6] = [
        [-1, 0, 0],
        [1, 0, 0],
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
    ];
    for slot in 0..CHUNK_BRICKS {
        let b = brick_of_slot(slot);
        let surface = match &bricks[slot] {
            Brick::Full(_) => true,
            Brick::Uniform(m) => DIRS.iter().any(|d| {
                let nb = [b[0] + d[0], b[1] + d[1], b[2] + d[2]];
                if nb.iter().any(|&v| !(0..8).contains(&v)) {
                    return false;
                }
                let nslot = (nb[0] + 8 * nb[1] + 64 * nb[2]) as usize;
                !matches!(&bricks[nslot], Brick::Uniform(nm) if nm == m)
            }),
        };
        if surface {
            out.push(ChunkCoord([base[0] + b[0], base[1] + b[1], base[2] + b[2]]));
        }
    }
    out
}

pub(super) fn worker<S: WorldSource + ?Sized>(shared: &Shared, source: &S, tx: &Sender<Done>) {
    loop {
        let work = {
            let mut q = lock(&shared.queue);
            loop {
                if q.shutdown {
                    return;
                }
                if q.lockstep && !q.released {
                    q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
                    continue;
                }
                q.running += 1;
                if !q.trash.is_empty() {
                    let split = q.trash.len().saturating_sub(256);
                    break Work::Trash(q.trash.split_off(split));
                }
                if let Some(job) = q.io.pop_front() {
                    break Work::Spill(job);
                }
                if let Some(job) = q.demote.pop_front() {
                    break Work::Demote(job);
                }
                if let Some(job) = q.overlay.pop_front() {
                    break Work::Overlay(job);
                }
                let epoch = shared.focus.view_epoch();
                if q.view_epoch != epoch {
                    let snap = lock(&shared.pending_view).clone();
                    q.apply_view_rekey(epoch, snap);
                }
                if let Some(work) = q.take(&shared.focus) {
                    break work;
                }
                q.running -= 1;
                shared.finished.notify_all();
                q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        if let Work::Trash(batch) = work {
            drop(batch);
            lock(&shared.queue).running -= 1;
            shared.finished.notify_all();
            continue;
        }
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| match work {
            Work::Trash(_) => unreachable!("handled above"),
            Work::SkipLoad(coord) => Done::Skipped { coord },
            Work::SkipClip(at) => Done::ClipSkipped { at },
            Work::Load(key, _, _) if shared.focus.is_stale_near(key.coord) => {
                Done::Skipped { coord: key.coord }
            }
            Work::Load(key, taken, Some(chunk)) => {
                let non_uniform = chunk_is_non_uniform(&chunk);
                prepare(
                    shared,
                    Done::Full {
                        coord: key.coord,
                        chunk: Arc::new(RwLock::new(*chunk)),
                        restored: false,
                        kept: true,
                        non_uniform,
                        prepared: None,
                        taken,
                    },
                )
            }
            Work::Load(key, taken, None) if key.tier == Tier::Full => {
                let loaded = load_full(shared, source, key.coord, taken);
                // Re-check SharedFocus after generation so a freshly generated unedited chunk
                // that moved out of ball during `source.chunk` skips `ChunkPrep::prepare` too.
                if matches!(
                    loaded,
                    Done::Full {
                        restored: false,
                        ..
                    }
                ) && shared.focus.is_stale_near(key.coord)
                {
                    Done::Skipped { coord: key.coord }
                } else {
                    prepare(shared, loaded)
                }
            }
            Work::Load(key, ..) => load_lod(shared, source, key.coord),
            Work::Spill(job) => spill(shared, job),
            Work::Demote(DemoteJob { coord, chunk }) => Done::Demoted {
                coord,
                mips: Arc::new(ChunkMips::build(&read(&chunk))),
            },
            Work::Overlay(OverlayJob { coord, chunk, seq }) => Done::Overlay {
                coord,
                seq,
                mips: Arc::new(ChunkMips::build_with(&read(&chunk), shared.clip_rule)),
            },
            Work::Clip(at) if shared.focus.is_stale_clip(at) => Done::ClipSkipped { at },
            Work::Clip(at) => {
                let loaded = load_clip(shared, source, at);
                if shared.focus.is_stale_clip(at) {
                    Done::ClipSkipped { at }
                } else {
                    prepare(shared, loaded)
                }
            }
        }));
        let done = r.unwrap_or_else(Done::Panicked);
        let promote_full = match &done {
            Done::Full {
                coord,
                non_uniform: true,
                ..
            } => Some(*coord),
            _ => None,
        };
        let promote_clip = match &done {
            Done::Clip {
                at, chunk: Some(c), ..
            } if at.level == 3 => Some((*at, level3_surface_chunks(*at, c))),
            _ => None,
        };
        let sent = tx.send(done).is_ok();
        // The result is in the channel before the job stops counting as running.
        {
            let mut q = lock(&shared.queue);
            if let Some(coord) = promote_full {
                q.promote_neighbors(coord);
            }
            if let Some((at, coords)) = promote_clip
                && !coords.is_empty()
                && q.level3_overlaps_unboosted(at)
            {
                for coord in coords {
                    q.promote_coord(coord);
                }
            }
            q.running -= 1;
        }
        shared.finished.notify_all();
        if !sent {
            return;
        }
    }
}

impl Queue {
    /// Merges live `boosted` jobs back into `jobs`, strips stale `promoted` entries, and
    /// clears the promotion index before a rebuild, shift or rekey.
    pub(super) fn coalesce_jobs(&mut self) {
        if !self.promoted.is_empty() {
            self.jobs.retain(|j| !self.promoted.contains(&j.key.coord));
            self.promoted.clear();
        }
        if !self.boosted.is_empty() {
            self.jobs.append(&mut self.boosted);
        }
        self.unboosted.clear();
        self.unboosted_bounds = None;
    }

    /// Builds the `unboosted` lookup index and bounding box from `self.jobs` after a rebuild,
    /// shift or rekey.
    pub(super) fn index_unboosted(&mut self) {
        self.unboosted.clear();
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for j in &self.jobs {
            if j.key.tier == Tier::Full && j.key.not_surface_adj {
                self.unboosted.insert(j.key.coord, j.key);
                for a in 0..3 {
                    lo[a] = lo[a].min(j.key.coord.0[a]);
                    hi[a] = hi[a].max(j.key.coord.0[a]);
                }
            }
        }
        self.unboosted_bounds = (!self.unboosted.is_empty()).then_some((lo, hi));
    }

    /// Inserts a single requeued job in descending key order, updating the unboosted index.
    pub(super) fn insert_job(&mut self, key: Key) {
        if self.promoted.remove(&key.coord) {
            self.jobs.retain(|j| j.key.coord != key.coord);
        }
        if key.tier == Tier::Full && key.not_surface_adj {
            self.unboosted.insert(key.coord, key);
            self.unboosted_bounds = Some(match self.unboosted_bounds {
                Some((mut lo, mut hi)) => {
                    for a in 0..3 {
                        lo[a] = lo[a].min(key.coord.0[a]);
                        hi[a] = hi[a].max(key.coord.0[a]);
                    }
                    (lo, hi)
                }
                None => (key.coord.0, key.coord.0),
            });
        }
        let at = self.jobs.partition_point(|j| j.key > key);
        self.jobs.insert(at, Job { key });
    }

    /// Whether a level-3 clip chunk's `8^3` full-chunk box overlaps `self.unboosted`.
    fn level3_overlaps_unboosted(&self, at: ClipCoord) -> bool {
        let Some((lo, hi)) = self.unboosted_bounds else {
            return false;
        };
        let base = at.chunk.0.map(|v| v << 3);
        (0..3).all(|a| base[a] + 7 >= lo[a] && base[a] <= hi[a])
    }

    /// Promotes queued `Tier::Full` job `coord` to `not_surface_adj = false` if it is still
    /// queued unboosted.
    fn promote_coord(&mut self, coord: ChunkCoord) {
        if let Some(mut key) = self.unboosted.remove(&coord) {
            key.not_surface_adj = false;
            self.promoted.insert(coord);
            let at = self.boosted.partition_point(|j| j.key > key);
            self.boosted.insert(at, Job { key });
        }
    }

    /// Promotes all 26-connected neighbors of a newly-completed non-uniform surface chunk.
    fn promote_neighbors(&mut self, coord: ChunkCoord) {
        if self.unboosted.is_empty() {
            return;
        }
        for_neighbors_26(coord, |n| self.promote_coord(n));
    }

    fn pop_stale_jobs(&mut self) {
        while self
            .jobs
            .last()
            .is_some_and(|j| self.promoted.contains(&j.key.coord))
        {
            let j = self.jobs.pop().expect("checked last");
            self.promoted.remove(&j.key.coord);
        }
    }

    fn peek_near(&mut self) -> Option<Key> {
        self.pop_stale_jobs();
        match (self.jobs.last(), self.boosted.last()) {
            (Some(a), Some(b)) => Some(a.key.min(b.key)),
            (Some(a), None) => Some(a.key),
            (None, Some(b)) => Some(b.key),
            (None, None) => None,
        }
    }

    fn pop_near(&mut self) -> Option<Job> {
        self.pop_stale_jobs();
        let take_boosted = match (self.jobs.last(), self.boosted.last()) {
            (Some(a), Some(b)) => b.key < a.key,
            (None, Some(_)) => true,
            _ => false,
        };
        if take_boosted {
            self.boosted.pop()
        } else {
            let job = self.jobs.pop()?;
            if job.key.tier == Tier::Full && job.key.not_surface_adj {
                self.unboosted.remove(&job.key.coord);
            }
            Some(job)
        }
    }

    /// Exact number of live queued near jobs (`jobs \ promoted + boosted`).
    pub(super) fn queued_len(&self) -> usize {
        self.jobs.len() - self.promoted.len() + self.boosted.len()
    }

    /// Lazily re-keys queued near and clip jobs on a worker thread when [`SharedFocus::view_epoch`]
    /// advances after [`Streamer::turn_view`] (ADR-0143). Preserves each job's `outside` and
    /// `not_surface_adj` flags while updating view-dependent band and score.
    fn apply_view_rekey(&mut self, epoch: u64, snap: Option<ViewSnapshot>) {
        self.view_epoch = epoch;
        let Some(snap) = snap else {
            return;
        };
        if !self.jobs.is_empty() || !self.boosted.is_empty() {
            self.coalesce_jobs();
            for job in &mut self.jobs {
                if job.key.tier != Tier::Full {
                    continue;
                }
                let c = job.key.coord;
                let d2 = job.key.d2;
                let (view_band, score) = match snap.view {
                    None => (0, d2),
                    Some(v) => {
                        let band = if snap.focus.iter().any(|&f| v.frustum_holds_chunk(f, c)) {
                            0
                        } else if snap.focus.iter().any(|&f| v.holds_chunk(f, c)) {
                            1
                        } else {
                            2
                        };
                        let score = match snap.focus.iter().copied().min_by_key(|&f| c.distance2(f))
                        {
                            Some(f) => v.chunk_score(f, c, d2),
                            None => d2,
                        };
                        (band, score)
                    }
                };
                job.key.view_band = view_band;
                job.key.score = score;
            }
            self.jobs.sort_unstable_by_key(|j| std::cmp::Reverse(j.key));
            self.index_unboosted();
        }
        if !self.clip.is_empty() && snap.clip_levels > 0 {
            for k in &mut self.clip {
                *k = clip_key_of(
                    k.at,
                    &snap.focus,
                    snap.r_full,
                    snap.clip_levels,
                    snap.clip_r_clip,
                    snap.view,
                );
            }
            self.clip.sort_unstable_by(|a, b| b.cmp(a));
        }
    }

    /// The next load or clip job in the workers' order (ADR-0116, ADR-0150), each queue
    /// nearest first inside a class:
    /// `0` full loads inside the priority footprint (ADR-0104),
    /// `1` exact-frustum coarsest clip jobs,
    /// `2` remaining full loads (in-frustum surface-adjacent first),
    /// `3` coarsest sun-sweep casters (ADR-0119) then exact-frustum finer clip jobs (coarser first),
    /// `4` turn-margin clip jobs (coarsest then finer),
    /// `5` LOD-only loads,
    /// `6` outside clip jobs (coarser first).
    fn take(&mut self, focus: &SharedFocus) -> Option<Work> {
        let near = self.peek_near().map(|k| k.class());
        let clip = self.clip.last().map(ClipKey::class);
        if clip.is_some_and(|c| near.is_none_or(|n| c < n)) {
            let key = self.clip.pop()?;
            if focus.is_stale_clip(key.at) {
                return Some(Work::SkipClip(key.at));
            }
            return Some(Work::Clip(key.at));
        }
        let job = self.pop_near()?;
        if focus.is_stale_near(job.key.coord) {
            return Some(Work::SkipLoad(job.key.coord));
        }
        if job.key.tier != Tier::Full {
            return Some(Work::Load(job.key, 0, None));
        }
        self.full_taken += 1;
        let kept = self.keep.take(job.key.coord);
        Some(Work::Load(job.key, self.full_taken, kept))
    }

    fn is_empty(&self) -> bool {
        self.queued_len() == 0
            && self.io.is_empty()
            && self.demote.is_empty()
            && self.overlay.is_empty()
            && self.clip.is_empty()
            && self.trash.is_empty()
    }
}

impl Streamer {
    /// Lockstep for deterministic tests: while on, the workers take no job except inside a
    /// poll, which first runs every queued job to its end and then applies them all, so what
    /// a poll applies, and with one worker its order, does not follow the threads' timing.
    /// [`Streamer::wait_idle`] polls in rounds.
    pub fn set_lockstep(&mut self, on: bool) {
        lock(&self.shared.queue).lockstep = on;
        self.shared.wake.notify_all();
    }

    /// Under lockstep, releases the workers and blocks until no job is queued or running, so
    /// every result is in the channel; otherwise returns at once.
    pub(super) fn run_lockstep(&self) {
        let mut q = lock(&self.shared.queue);
        if !q.lockstep {
            return;
        }
        q.released = true;
        self.shared.wake.notify_all();
        while !(q.is_empty() && q.running == 0) {
            q = self
                .shared
                .finished
                .wait(q)
                .unwrap_or_else(PoisonError::into_inner);
        }
        q.released = false;
    }
}

/// Generates clip chunk `at` from the source's coarse path.
fn load_clip<S: WorldSource + ?Sized>(shared: &Shared, source: &S, at: ClipCoord) -> Done {
    let mut out = Chunk::default();
    let chunk = match source.coarse_chunk(at, shared.clip_rule, &mut out) {
        ClipFill::Unsupported => None,
        ClipFill::Uniform(m) => Some(ClipChunk::Uniform(m)),
        ClipFill::Cells => Some(ClipChunk::Cells(Box::new(out))),
    };
    Done::Clip {
        at,
        chunk,
        prepared: None,
    }
}

/// Where a persisted chunk was found: in RAM (taken out, or shared when kept), or a file.
enum Found {
    Ram(Arc<RwLock<Chunk>>),
    File(PathBuf),
}

/// Looks `coord` up in persistence. A full load takes a RAM entry out; a LOD load (`keep`)
/// leaves it, since a LOD-only chunk does not hold the voxels.
fn find_persisted(shared: &Shared, coord: ChunkCoord, keep: bool) -> Option<Found> {
    let mut p = lock(&shared.persisted);
    if keep {
        if let Some(e) = p.ram.get(&coord) {
            return Some(Found::Ram(e.chunk.clone()));
        }
    } else if let Some(e) = p.take(coord) {
        return Some(Found::Ram(e.chunk));
    }
    p.spilled.get(&coord).cloned().map(Found::File)
}

/// The spill's file operations as they are now.
fn io(shared: &Shared) -> Arc<dyn SpillIo> {
    shared
        .io
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn read_spill(
    shared: &Shared,
    coord: ChunkCoord,
    path: &std::path::Path,
) -> Result<Chunk, SpillError> {
    let bytes = io(shared).read(path)?;
    match persist::decode_spill(&bytes, shared.world_key)? {
        (c, chunk) if c == coord => Ok(chunk),
        _ => Err(SpillError::Corrupt),
    }
}

/// Loads `coord` full from persistence if it is there, else from the source; `taken` is the
/// job's take ordinal.
fn load_full<S: WorldSource + ?Sized>(
    shared: &Shared,
    source: &S,
    coord: ChunkCoord,
    taken: u64,
) -> Done {
    match find_persisted(shared, coord, false) {
        Some(Found::Ram(chunk)) => {
            let non_uniform = chunk_is_non_uniform(&read(&chunk));
            Done::Full {
                coord,
                chunk,
                restored: true,
                kept: false,
                non_uniform,
                prepared: None,
                taken,
            }
        }
        Some(Found::File(path)) => match read_spill(shared, coord, &path) {
            Ok(chunk) => {
                lock(&shared.persisted).spilled.remove(&coord);
                // The chunk is restored either way; a file left behind is only disk.
                io(shared).remove(&path);
                let non_uniform = chunk_is_non_uniform(&chunk);
                Done::Full {
                    coord,
                    chunk: Arc::new(RwLock::new(chunk)),
                    restored: true,
                    kept: false,
                    non_uniform,
                    prepared: None,
                    taken,
                }
            }
            Err(kind) => Done::LoadFailed { coord, kind },
        },
        None => {
            let mut chunk = Chunk::default();
            source.chunk(coord, &mut chunk);
            let non_uniform = chunk_is_non_uniform(&chunk);
            Done::Full {
                coord,
                chunk: Arc::new(RwLock::new(chunk)),
                restored: false,
                kept: false,
                non_uniform,
                prepared: None,
                taken,
            }
        }
    }
}

/// Builds `coord`'s mips from its persisted copy if there is one, else from a freshly
/// generated chunk, which goes back with the mips for the keep when it is on and is dropped
/// otherwise.
fn load_lod<S: WorldSource + ?Sized>(shared: &Shared, source: &S, coord: ChunkCoord) -> Done {
    let (mips, generated, chunk) = match find_persisted(shared, coord, true) {
        Some(Found::Ram(chunk)) => {
            let mips = ChunkMips::build(&read(&chunk));
            (mips, false, LodChunk::Ram(chunk))
        }
        Some(Found::File(path)) => match read_spill(shared, coord, &path) {
            Ok(chunk) => (
                ChunkMips::build(&chunk),
                false,
                LodChunk::Spilled(Box::new(chunk)),
            ),
            Err(kind) => return Done::LoadFailed { coord, kind },
        },
        None => {
            let mut chunk = Chunk::default();
            source.chunk(coord, &mut chunk);
            let mips = ChunkMips::build(&chunk);
            (mips, true, LodChunk::Generated(Box::new(chunk)))
        }
    };
    Done::Lod {
        coord,
        mips: Arc::new(mips),
        generated,
        chunk,
    }
}

/// Writes a RAM entry to its spill file, then drops it from RAM if it is still the same
/// entry. An entry a load took back meanwhile keeps no file.
fn spill(shared: &Shared, job: SpillJob) -> Done {
    let SpillJob { coord, seq } = job;
    let Some(dir) = &shared.spill_dir else {
        return Done::Spilled {
            coord,
            result: Ok(()),
        };
    };
    let chunk = {
        let p = lock(&shared.persisted);
        match p.ram.get(&coord) {
            Some(e) if e.seq == seq => e.chunk.clone(),
            _ => {
                return Done::Spilled {
                    coord,
                    result: Ok(()),
                };
            }
        }
    };
    let bytes = persist::encode_spill(coord, &read(&chunk), shared.world_key);
    let path = persist::spill_path(dir, coord, seq);
    let io = io(shared);
    if let Err(kind) = io.write(&path, &bytes) {
        return Done::Spilled {
            coord,
            result: Err(kind),
        };
    }
    let mut p = lock(&shared.persisted);
    if p.ram.get(&coord).is_some_and(|e| e.seq == seq) {
        p.take(coord);
        p.spilled.insert(coord, path);
    } else {
        drop(p);
        io.remove(&path);
    }
    Done::Spilled {
        coord,
        result: Ok(()),
    }
}
