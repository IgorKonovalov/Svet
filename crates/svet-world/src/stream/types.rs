//! Public configuration, event, counter and error types of [`super::Streamer`].

use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use super::clip::StreamView;
use super::workers::Prepared;
use crate::clip::{CLIP_LEVELS, ClipCoord, ClipResidency};
use crate::coords::ChunkCoord;
use crate::hash::ChunkBuildHasher;
use crate::persist::{PersistConfig, SpillError};

pub(super) type ChunkMap<V> = std::collections::HashMap<ChunkCoord, V, ChunkBuildHasher>;
pub(super) type ChunkSet = std::collections::HashSet<ChunkCoord, ChunkBuildHasher>;
pub(super) type ClipSet = std::collections::HashSet<ClipCoord, ChunkBuildHasher>;

/// The base evictions and demotions one [`super::Streamer::poll`] performs under the store's
/// write lock (ADR-0143). Under large residency radii or sustained focus motion, `poll` scales
/// the eviction slice up to `8192` (`EVICT_MAX_PER_POLL`) to keep pace with focus-step
/// departures within a sub-millisecond slice; remaining removals stay deferred in sweep order.
pub const EVICT_PER_POLL: usize = 256;

/// Upper bound on evictions and demotions one [`super::Streamer::poll`] performs when scaling
/// its eviction slice to match focus-step departures (ADR-0143, ADR-0152): matches
/// `FeedCaps::DEFAULT.gone` (`8192`) and half of `GpuWorldConfig::DEFAULT_PULL_MAX` (`16384`) so
/// `r_full = 32` `96 m/s` departures drain without deferring backlogs or overflowing `FeedCaps::gone`.
pub(super) const EVICT_MAX_PER_POLL: usize = 8192;

/// The keep's cap a streamer starts with ([`super::Streamer::set_keep_cap_bytes`]): 512 MiB.
pub const DEFAULT_KEEP_CAP_BYTES: u64 = 512 << 20;

/// Residency radii in chunks, and the hysteresis applied past each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Residency {
    /// The full-resolution ball's radius, in chunks.
    pub r_full: i32,
    /// The LOD-only ball's radius (at least `r_full`), in chunks.
    pub r_lod: i32,
    /// Chunks past each radius a resident chunk is kept to.
    pub hysteresis: i32,
    /// The far field's clip levels, or none.
    pub clip: Option<ClipResidency>,
}

impl Residency {
    pub(super) fn full2(&self) -> i64 {
        i64::from(self.r_full).pow(2)
    }

    pub(super) fn lod2(&self) -> i64 {
        i64::from(self.r_lod.max(self.r_full)).pow(2)
    }

    pub(super) fn keep_full2(&self) -> i64 {
        i64::from(self.r_full + self.hysteresis).pow(2)
    }

    pub(super) fn keep_lod2(&self) -> i64 {
        i64::from(self.r_lod.max(self.r_full) + self.hysteresis).pow(2)
    }
}

/// A streamer's residency, workers and persistence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    /// The residency radii.
    pub residency: Residency,
    /// Worker threads; at least one is started.
    pub workers: usize,
    /// Where edited chunks go when they leave residency.
    pub persist: PersistConfig,
}

/// The tier a chunk is resident in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tier {
    /// Every voxel, in the world's store: edits, queries and raycasts see it.
    Full,
    /// Only its mips, in [`crate::World::lod`]: drawn by the mirror, invisible to edits and queries.
    LodOnly,
}

/// A failure the streamer reports instead of acting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StreamError {
    /// Writing or reading `coord`'s spill file failed. On a failed write the chunk stays in
    /// RAM; on a failed read it stays non-resident and the file is left in place.
    Spill {
        /// The chunk whose spill file failed.
        coord: ChunkCoord,
        /// What failed.
        kind: SpillError,
    },
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spill { coord, kind } => write!(f, "chunk {:?}: {kind}", coord.0),
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spill { kind, .. } => Some(kind),
        }
    }
}

/// What one `poll` (or `wait_idle`) changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamEvents {
    /// Chunks inserted, with their tier, in insertion order. A promotion is a `Full` load of
    /// a LOD-only chunk.
    pub loaded: Vec<(ChunkCoord, Tier)>,
    /// Full chunks that became LOD-only.
    pub demoted: Vec<ChunkCoord>,
    /// Chunks removed from residency.
    pub evicted: Vec<ChunkCoord>,
    /// Failures met, such as a spill that did not write.
    pub errors: Vec<StreamError>,
    /// For each chunk in `loaded` as `Full`, the `update` calls between the one that first
    /// wanted it full and its insertion.
    pub latency_ticks: Vec<u32>,
    /// For each chunk in `loaded` as `Full`, in the same order, its take ordinal: the n-th
    /// full job a worker took since the streamer started carries n (the first is 1). The
    /// workers take jobs in the queue's order and may finish them in another, so `loaded`'s
    /// order is the completion order and this is the take order.
    pub taken: Vec<u64>,
    /// The hook's results ([`super::Streamer::set_prep`]) for chunks in `loaded` as `Full`, in the
    /// same order; a chunk loaded before the hook was set has none.
    pub prepared: Vec<(ChunkCoord, Prepared)>,
    /// Clip chunks inserted into the world, in insertion order.
    pub clip_loaded: Vec<ClipCoord>,
    /// For each clip chunk in `clip_loaded`, the `update` calls between the one that first
    /// wanted it and its insertion; its level is the coordinate's.
    pub clip_latency_ticks: Vec<u32>,
    /// The hook's results ([`super::ChunkPrep::prepare_clip`]) for clip chunks in `clip_loaded`, in
    /// the same order; one the overlay rewrote before insertion has none.
    pub clip_prepared: Vec<(ClipCoord, Prepared)>,
    /// Clip chunks removed from the world.
    pub clip_evicted: Vec<ClipCoord>,
    /// Resident clip chunks the edit overlay rewrote, ascending; a clip chunk in `clip_loaded`
    /// of the same poll took the overlay before insertion and is not named here.
    pub clip_patched: Vec<ClipCoord>,
    /// The view the clip jobs' order is keyed for ([`super::Streamer::set_view`]): a mirror's order.
    pub view: Option<StreamView>,
    /// The coarsest clip level's ball radius in clip chunks ([`ClipResidency::r_clip`]), `None`
    /// with no clip level streamed: a mirror's set of clip chunks the coarsest level holds at
    /// rest, the ball about the level's focus chunk.
    pub clip_ball: Option<i32>,
    /// Inner clip levels' (`L1..L(levels - 1)`) ball radius in clip chunks
    /// ([`ClipResidency::inner_r_clip`]), `None` when uniform with [`Self::clip_ball`] or when
    /// no clip level is streamed (ADR-0142).
    pub clip_ball_inner: Option<i32>,
}

impl StreamEvents {
    pub(super) fn append(&mut self, mut other: StreamEvents) {
        self.loaded.append(&mut other.loaded);
        self.demoted.append(&mut other.demoted);
        self.evicted.append(&mut other.evicted);
        self.errors.append(&mut other.errors);
        self.latency_ticks.append(&mut other.latency_ticks);
        self.taken.append(&mut other.taken);
        self.prepared.append(&mut other.prepared);
        self.clip_loaded.append(&mut other.clip_loaded);
        self.clip_latency_ticks
            .append(&mut other.clip_latency_ticks);
        self.clip_prepared.append(&mut other.clip_prepared);
        self.clip_evicted.append(&mut other.clip_evicted);
        self.clip_patched.append(&mut other.clip_patched);
        self.view = other.view;
        self.clip_ball = other.clip_ball;
        self.clip_ball_inner = other.clip_ball_inner;
    }

    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty()
            && self.demoted.is_empty()
            && self.evicted.is_empty()
            && self.errors.is_empty()
            && self.clip_loaded.is_empty()
            && self.clip_evicted.is_empty()
            && self.clip_patched.is_empty()
    }
}

/// Counters for callers that measure the streamer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    /// `update` calls so far.
    pub ticks: u64,
    /// Chunks resident at full resolution.
    pub resident_full: usize,
    /// Chunks resident LOD-only.
    pub resident_lod: usize,
    /// Jobs queued and not yet taken by a worker.
    pub queued: usize,
    /// Load and demotion jobs queued or running.
    pub in_flight: usize,
    /// Chunks generated from the source over the streamer's life, for either tier.
    pub generated_chunks: u64,
    /// Chunks taken back from persistence over the streamer's life.
    pub restored_chunks: u64,
    /// Persisted chunks held in RAM, and their bytes.
    pub persisted_ram_chunks: usize,
    /// The bytes of the persisted chunks held in RAM.
    pub persisted_ram_bytes: u64,
    /// Persisted chunks held in spill files.
    pub spilled_chunks: usize,
    /// Persisted RAM exceeds `PersistConfig::ram_cap_bytes`.
    pub persist_over_cap: bool,
    /// Resident clip chunks per level, level 1 first.
    pub resident_clip: [usize; CLIP_LEVELS as usize],
    /// Clip jobs queued and not yet taken by a worker.
    pub queued_clip: usize,
    /// Clip jobs queued or running.
    pub clip_in_flight: usize,
    /// Clip chunks generated by the source's coarse path over the streamer's life.
    pub generated_clip: u64,
    /// The source's coarse path answered `Unsupported`: the clip levels stay empty.
    pub far_field_unsupported: bool,
    /// Edit overlay entries (edited chunks' mips under the far field's rule), and their bytes.
    pub overlay_entries: usize,
    /// The bytes of the edit overlay entries.
    pub overlay_bytes: u64,
    /// Chunks in the keep, and their bytes by the persistence accounting.
    pub kept_chunks: usize,
    /// The bytes of the chunks in the keep.
    pub kept_bytes: u64,
    /// Full loads taken from the keep over the streamer's life, counted in neither
    /// `generated_chunks` nor `restored_chunks`.
    pub promoted_from_keep: u64,
}

/// What one [`super::Streamer::update`] did, counted: no clock is read. A caller that times the call
/// reads these beside its time ([`super::Streamer::last_update`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdateCounts {
    /// Whether the focus stayed, stepped or jumped.
    pub kind: UpdateKind,
    /// The queued jobs taken off the queue, to be re-keyed or dropped.
    pub drained: u64,
    /// A step's chunks evaluated: the drained jobs' and the full and LOD balls' entering and
    /// leaving shells', their union; 0 for a jump, which evaluates every wanted chunk.
    pub eval: u64,
    /// The jobs queued after the update.
    pub jobs_after: u64,
    /// The far field's jobs its clip levels' refocus queued.
    pub clip_queued: u64,
}

/// Whether an update kept the focus chunks, stepped the single focus one chunk, or jumped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateKind {
    /// The focus chunks did not change.
    #[default]
    Same,
    /// The single focus moved one chunk.
    Step,
    /// The focus moved any other way.
    Jump,
}

/// A reader's position in a [`super::Streamer`]'s full-residency change log
/// ([`super::Streamer::full_residency_delta`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FullResidencyCursor {
    pub(super) id: u64,
    pub(super) seq: u64,
}

/// What changed in a [`super::Streamer`]'s [`Tier::Full`] residency set since a
/// [`FullResidencyCursor`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FullResidencyDelta {
    /// Nothing changed since the cursor.
    #[default]
    Empty,
    /// Incremental changes since the cursor: chunks that entered `Tier::Full` (`loaded_full`) and
    /// chunks that left `Tier::Full` (`left_full`, via eviction or demotion), disjoint and sorted.
    Delta {
        /// Chunks now resident in `Tier::Full`.
        loaded_full: Vec<ChunkCoord>,
        /// Chunks that left `Tier::Full`.
        left_full: Vec<ChunkCoord>,
    },
    /// Initial sync or log overflow: replace the tracked full set with these sorted coordinates.
    Whole(Vec<ChunkCoord>),
}

/// Bit mask for a signed 21-bit chunk coordinate component (`[-1_048_576, 1_048_575]`).
const FOCUS_COORD_MASK: u64 = (1u64 << 21) - 1;
/// Minimum signed 21-bit chunk coordinate.
const FOCUS_COORD_MIN: i32 = -(1 << 20);
/// Maximum signed 21-bit chunk coordinate.
const FOCUS_COORD_MAX: i32 = (1 << 20) - 1;
/// High bit marking a valid single-focus snapshot in [`SharedFocus::packed_focus`].
const FOCUS_VALID_BIT: u64 = 1u64 << 63;

fn pack_focus_coord(c: ChunkCoord) -> Option<u64> {
    let [x, y, z] = c.0;
    if !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&x)
        || !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&y)
        || !(FOCUS_COORD_MIN..=FOCUS_COORD_MAX).contains(&z)
    {
        return None;
    }
    let ux = (i64::from(x) as u64) & FOCUS_COORD_MASK;
    let uy = (i64::from(y) as u64) & FOCUS_COORD_MASK;
    let uz = (i64::from(z) as u64) & FOCUS_COORD_MASK;
    Some(FOCUS_VALID_BIT | ux | (uy << 21) | (uz << 42))
}

fn unpack_focus_coord(raw: u64) -> Option<ChunkCoord> {
    if raw & FOCUS_VALID_BIT == 0 {
        return None;
    }
    let sign_extend = |bits: u64| ((bits as i32) << 11) >> 11;
    let x = sign_extend(raw & FOCUS_COORD_MASK);
    let y = sign_extend((raw >> 21) & FOCUS_COORD_MASK);
    let z = sign_extend((raw >> 42) & FOCUS_COORD_MASK);
    Some(ChunkCoord([x, y, z]))
}

/// Atomic focus and view-epoch snapshot shared between [`super::Streamer`] and its worker
/// threads (ADR-0143): workers read `(packed_focus, keep_lod_r2)` to skip already-passed
/// unedited load jobs before generation or `ChunkPrep::prepare`, and watch `view_epoch` to
/// lazily re-bucket queues off the render thread.
pub(super) struct SharedFocus {
    packed_focus: AtomicU64,
    keep_lod_r2: AtomicI32,
    clip_levels: AtomicI32,
    keep_clip_inner_r2: AtomicI32,
    keep_clip_outer_r2: AtomicI32,
    view_epoch: AtomicU64,
}

impl SharedFocus {
    pub(super) fn new() -> Self {
        Self {
            packed_focus: AtomicU64::new(0),
            keep_lod_r2: AtomicI32::new(-1),
            clip_levels: AtomicI32::new(0),
            keep_clip_inner_r2: AtomicI32::new(-1),
            keep_clip_outer_r2: AtomicI32::new(-1),
            view_epoch: AtomicU64::new(0),
        }
    }

    /// Publishes the live focus and retention radii (`keep_clip` holds `(levels, inner_r2,
    /// outer_r2)` per ADR-0142). Multi-focus or out-of-range coordinates clear the valid bit so
    /// workers never falsely cancel a chunk wanted by another focus.
    pub(super) fn publish(
        &self,
        focus: &[ChunkCoord],
        keep_lod2: i64,
        keep_clip: Option<(u8, i64, i64)>,
    ) {
        if let [single] = focus
            && let Some(packed) = pack_focus_coord(*single)
            && let Ok(lod_r2) = i32::try_from(keep_lod2)
        {
            let (levels, inner_r2, outer_r2) = match keep_clip {
                Some((l, i, o)) => (
                    i32::from(l),
                    i32::try_from(i).unwrap_or(-1),
                    i32::try_from(o).unwrap_or(-1),
                ),
                None => (0, -1, -1),
            };
            self.keep_lod_r2.store(lod_r2, Ordering::Relaxed);
            self.clip_levels.store(levels, Ordering::Relaxed);
            self.keep_clip_inner_r2.store(inner_r2, Ordering::Relaxed);
            self.keep_clip_outer_r2.store(outer_r2, Ordering::Relaxed);
            self.packed_focus.store(packed, Ordering::Release);
        } else {
            self.packed_focus.store(0, Ordering::Release);
        }
    }

    /// Whether near chunk `coord` is outside the live single-focus retention ball `keep_lod_r2`.
    pub(super) fn is_stale_near(&self, coord: ChunkCoord) -> bool {
        let Some(focus) = unpack_focus_coord(self.packed_focus.load(Ordering::Acquire)) else {
            return false;
        };
        let keep = self.keep_lod_r2.load(Ordering::Relaxed);
        keep >= 0 && coord.distance2(focus) > i64::from(keep)
    }

    /// Whether clip chunk `at` is outside its level's live single-focus retention ball
    /// (`keep_clip_inner_r2` for inner levels `at.level < clip_levels`, `keep_clip_outer_r2`
    /// for the coarsest level).
    pub(super) fn is_stale_clip(&self, at: ClipCoord) -> bool {
        let Some(focus) = unpack_focus_coord(self.packed_focus.load(Ordering::Acquire)) else {
            return false;
        };
        let levels = self.clip_levels.load(Ordering::Relaxed);
        let keep = if i32::from(at.level) < levels {
            self.keep_clip_inner_r2.load(Ordering::Relaxed)
        } else {
            self.keep_clip_outer_r2.load(Ordering::Relaxed)
        };
        if keep < 0 {
            return false;
        }
        let level_focus = ChunkCoord(focus.0.map(|c| c >> at.level));
        at.chunk.distance2(level_focus) > i64::from(keep)
    }

    /// Bumps the view epoch in `O(1)` so workers re-bucket queued jobs lazily off the render
    /// thread (ADR-0143).
    pub(super) fn bump_view_epoch(&self) -> u64 {
        self.view_epoch.fetch_add(1, Ordering::Release) + 1
    }

    /// Current view epoch published by [`super::Streamer::turn_view`].
    pub(super) fn view_epoch(&self) -> u64 {
        self.view_epoch.load(Ordering::Acquire)
    }
}

/// Maximum per-axis chunk delta (Chebyshev distance) handled incrementally by sequential unit
/// steps before falling back to a full queue rebuild / full residency scan (ADR-0143).
pub(super) const MAX_INCREMENTAL_STEP: i32 = 8;

/// Whether `d` moves each axis by at most one chunk.
pub(super) fn unit_step(d: [i32; 3]) -> bool {
    d.iter().all(|v| v.abs() <= 1)
}

/// Whether `d` is a non-zero multi-chunk move within [`MAX_INCREMENTAL_STEP`] per axis.
pub(super) fn incremental_step(d: [i32; 3]) -> bool {
    let m = d[0].abs().max(d[1].abs()).max(d[2].abs());
    (1..=MAX_INCREMENTAL_STEP).contains(&m)
}

/// Decomposes a chunk delta `d` into `max(|dx|, |dy|, |dz|)` unit steps (`|s[k]| <= 1`) whose
/// sum equals `d`, reusing the cached 26 unit-step shells (ADR-0143).
pub(super) fn unit_steps(mut d: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    std::iter::from_fn(move || {
        if d == [0; 3] {
            return None;
        }
        let s = d.map(i32::signum);
        for k in 0..3 {
            d[k] -= s[k];
        }
        Some(s)
    })
}
