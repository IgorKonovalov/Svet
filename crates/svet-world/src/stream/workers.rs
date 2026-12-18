//! The stream's worker pool: the shared queue the workers take jobs from, the loads from
//! persistence or the source, the spill writes and the demotions' mips.

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};

use super::clip::ClipKey;
use super::{Job, Key, Streamer, Tier};
use crate::chunk::Chunk;
use crate::clip::{ClipChunk, ClipCoord, ClipFill};
use crate::coords::ChunkCoord;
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
    Panicked(Box<dyn std::any::Any + Send>),
}

#[derive(Default)]
pub(super) struct Queue {
    /// Sorted descending by key, so `pop` takes the nearest.
    pub(super) jobs: Vec<Job>,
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
    /// Lockstep ([`Streamer::set_lockstep`]): the workers take a job only while `released`.
    pub(super) lockstep: bool,
    pub(super) released: bool,
    /// Jobs a worker has taken and not yet sent the result of.
    pub(super) running: usize,
}

/// The chunks LOD-only loads generated, kept for their promotion (ADR-0111). The streamer
/// holds every entry's chunk LOD-only resident with no persisted copy: it inserts an entry
/// when the LOD load lands, and removes it when the chunk is evicted, when a full job takes
/// it, and when the cap trims it. An entry is the chunk the source gives for its coordinate,
/// so a promotion from it equals a generation.
#[derive(Default)]
pub(super) struct Keep {
    chunks: HashMap<ChunkCoord, (Box<Chunk>, u64)>,
    pub(super) bytes: u64,
}

impl Keep {
    pub(super) fn insert(&mut self, coord: ChunkCoord, chunk: Box<Chunk>) {
        let bytes = chunk_bytes(&chunk);
        self.bytes += bytes;
        if let Some((_, old)) = self.chunks.insert(coord, (chunk, bytes)) {
            self.bytes -= old;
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

    /// Over `cap`, drops entries farthest first by `d2` (ties to the larger coordinate) until
    /// the bytes are at most `cap`. Each round selects about the overshoot's worth of the
    /// farthest entries and sorts only those, so a keep at its cap trims in linear time.
    pub(super) fn trim(&mut self, cap: u64, d2: impl Fn(ChunkCoord) -> i64) {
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
                self.take(c);
            }
        }
    }
}

impl Streamer {
    /// Sets the keep's cap in bytes ([`DEFAULT_KEEP_CAP_BYTES`] until set): the keep trims to
    /// it now, and at 0 it empties and the LOD-only loads keep nothing.
    pub fn set_keep_cap_bytes(&mut self, bytes: u64) {
        self.shared.keep_cap.store(bytes, Ordering::Relaxed);
        lock(&self.shared.queue)
            .keep
            .trim(bytes, |c| self.plan.d2(c));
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

    /// Puts the LOD-only loads' generated chunks in the keep, takes the evicted chunks out of
    /// it, then trims it to its cap.
    pub(super) fn commit_keep(
        &mut self,
        kept: Vec<(ChunkCoord, Box<Chunk>)>,
        evict: &[(ChunkCoord, Tier)],
    ) {
        let mut q = lock(&self.shared.queue);
        if kept.is_empty() && (evict.is_empty() || q.keep.len() == 0) {
            return;
        }
        for (coord, chunk) in kept {
            q.keep.insert(coord, chunk);
        }
        for &(coord, _) in evict {
            q.keep.take(coord);
        }
        q.keep.trim(self.keep_cap_bytes(), |c| self.plan.d2(c));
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
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Work {
    /// A load, with its take ordinal when it is a full one (0 for a LOD load), and the
    /// chunk a full one took from the keep.
    Load(Key, u64, Option<Box<Chunk>>),
    Spill(SpillJob),
    Demote(DemoteJob),
    Overlay(OverlayJob),
    Clip(ClipCoord),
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
                if let Some(job) = q.io.pop_front() {
                    break Work::Spill(job);
                }
                if let Some(job) = q.demote.pop_front() {
                    break Work::Demote(job);
                }
                if let Some(job) = q.overlay.pop_front() {
                    break Work::Overlay(job);
                }
                if let Some(work) = q.take() {
                    break work;
                }
                q.running -= 1;
                shared.finished.notify_all();
                q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| match work {
            Work::Load(key, taken, Some(chunk)) => prepare(
                shared,
                Done::Full {
                    coord: key.coord,
                    chunk: Arc::new(RwLock::new(*chunk)),
                    restored: false,
                    kept: true,
                    prepared: None,
                    taken,
                },
            ),
            Work::Load(key, taken, None) if key.tier == Tier::Full => {
                prepare(shared, load_full(shared, source, key.coord, taken))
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
            Work::Clip(at) => prepare(shared, load_clip(shared, source, at)),
        }));
        let done = r.unwrap_or_else(Done::Panicked);
        let sent = tx.send(done).is_ok();
        // The result is in the channel before the job stops counting as running.
        lock(&shared.queue).running -= 1;
        shared.finished.notify_all();
        if !sent {
            return;
        }
    }
}

impl Queue {
    /// The next load or clip job in the workers' order (ADR-0116), each queue nearest first
    /// inside a class: the full loads inside the priority footprint (ADR-0104), the coarsest
    /// level's clip jobs in view, the other full loads, the coarsest level's casters under a
    /// swept view (ADR-0119), the finer levels' clip jobs in view (coarser first), the
    /// LOD-only loads, the clip jobs out of view (coarser first). The
    /// coarsest level alone goes ahead of full loads: it is drawn under a full chunk that
    /// has not landed, and a finer level is not.
    fn take(&mut self) -> Option<Work> {
        let near = self.jobs.last().map(|j| j.key.class());
        let clip = self.clip.last().map(ClipKey::class);
        if clip.is_some_and(|c| near.is_none_or(|n| c < n)) {
            return self.clip.pop().map(|key| Work::Clip(key.at));
        }
        let job = self.jobs.pop()?;
        if job.key.tier != Tier::Full {
            return Some(Work::Load(job.key, 0, None));
        }
        self.full_taken += 1;
        let kept = self.keep.take(job.key.coord);
        Some(Work::Load(job.key, self.full_taken, kept))
    }

    fn is_empty(&self) -> bool {
        self.jobs.is_empty()
            && self.io.is_empty()
            && self.demote.is_empty()
            && self.overlay.is_empty()
            && self.clip.is_empty()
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
        Some(Found::Ram(chunk)) => Done::Full {
            coord,
            chunk,
            restored: true,
            kept: false,
            prepared: None,
            taken,
        },
        Some(Found::File(path)) => match read_spill(shared, coord, &path) {
            Ok(chunk) => {
                lock(&shared.persisted).spilled.remove(&coord);
                // The chunk is restored either way; a file left behind is only disk.
                io(shared).remove(&path);
                Done::Full {
                    coord,
                    chunk: Arc::new(RwLock::new(chunk)),
                    restored: true,
                    kept: false,
                    prepared: None,
                    taken,
                }
            }
            Err(kind) => Done::LoadFailed { coord, kind },
        },
        None => {
            let mut chunk = Chunk::default();
            source.chunk(coord, &mut chunk);
            Done::Full {
                coord,
                chunk: Arc::new(RwLock::new(chunk)),
                restored: false,
                kept: false,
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
