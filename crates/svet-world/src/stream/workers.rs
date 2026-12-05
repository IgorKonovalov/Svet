//! The stream's worker pool: the shared queue the workers take jobs from, the loads from
//! persistence or the source, the spill writes and the demotions' mips.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};

use super::clip::ClipKey;
use super::{Job, Key, Tier};
use crate::chunk::Chunk;
use crate::clip::{ClipChunk, ClipCoord, ClipFill};
use crate::coords::ChunkCoord;
use crate::mips::{ChunkMips, MipRule};
use crate::persist::{self, Persisted, SpillError, SpillIo};
use crate::source::WorldSource;
use crate::store::read;

#[cfg(doc)]
use super::StreamEvents;
use super::Streamer;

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

pub(super) enum Done {
    /// A full chunk, generated from the source (`restored` false) or taken back from
    /// persistence.
    Full {
        coord: ChunkCoord,
        chunk: Arc<RwLock<Chunk>>,
        restored: bool,
        /// The caller's hook's result on it ([`Streamer::set_prep`]), if one is set.
        prepared: Option<Prepared>,
        /// Its take ordinal ([`Queue::full_taken`] as the worker took the job).
        taken: u64,
    },
    /// Mips for a LOD-only load; `generated` when the full chunk came from the source.
    Lod {
        coord: ChunkCoord,
        mips: Arc<ChunkMips>,
        generated: bool,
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
    /// Clip chunks to generate, sorted descending by key, taken after every load.
    pub(super) clip: Vec<ClipKey>,
    pub(super) shutdown: bool,
    /// The full jobs taken since the streamer started: a worker counts each one as it pops
    /// it, under this lock, so the n-th full job taken carries ordinal n (the first is 1).
    pub(super) full_taken: u64,
    /// Lockstep ([`Streamer::set_lockstep`]): the workers take a job only while `released`.
    pub(super) lockstep: bool,
    pub(super) released: bool,
    /// Jobs a worker has taken and not yet sent the result of.
    pub(super) running: usize,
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
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Work {
    /// A load, with its take ordinal when it is a full one (0 for a LOD load).
    Load(Key, u64),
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

/// `done` with the hook's result where it is a full chunk and a hook is set.
fn prepare(shared: &Shared, mut done: Done) -> Done {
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
                if let Some(job) = q.jobs.pop() {
                    let taken = if job.key.tier == Tier::Full {
                        q.full_taken += 1;
                        q.full_taken
                    } else {
                        0
                    };
                    break Work::Load(job.key, taken);
                }
                if let Some(key) = q.clip.pop() {
                    break Work::Clip(key.at);
                }
                q.running -= 1;
                shared.finished.notify_all();
                q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| match work {
            Work::Load(key, taken) if key.tier == Tier::Full => {
                prepare(shared, load_full(shared, source, key.coord, taken))
            }
            Work::Load(key, _) => load_lod(shared, source, key.coord),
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
            Work::Clip(at) => load_clip(shared, source, at),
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
    Done::Clip { at, chunk }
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
                prepared: None,
                taken,
            }
        }
    }
}

/// Builds `coord`'s mips from its persisted copy if there is one, else from a freshly
/// generated chunk that is then dropped.
fn load_lod<S: WorldSource + ?Sized>(shared: &Shared, source: &S, coord: ChunkCoord) -> Done {
    let (mips, generated) = match find_persisted(shared, coord, true) {
        Some(Found::Ram(chunk)) => (ChunkMips::build(&read(&chunk)), false),
        Some(Found::File(path)) => match read_spill(shared, coord, &path) {
            Ok(chunk) => (ChunkMips::build(&chunk), false),
            Err(kind) => return Done::LoadFailed { coord, kind },
        },
        None => {
            let mut chunk = Chunk::default();
            source.chunk(coord, &mut chunk);
            (ChunkMips::build(&chunk), true)
        }
    };
    Done::Lod {
        coord,
        mips: Arc::new(mips),
        generated,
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
