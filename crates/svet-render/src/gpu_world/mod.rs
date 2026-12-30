//! The GPU mirror of a world's bricks (ADR-0002, ADR-0004, ADR-0012): brick pool, chunk
//! records, chunk table and material rows.
//!
//! The mirror holds the resident chunks inside a box-shaped *window* of chunks. A fixed
//! window is a bounded world's extent; a following window is a cube of side `W` centred on
//! the focus chunk, and moves with it. The chunk table is indexed by the chunk coordinate
//! wrapped into the window, so a window that moves by one chunk reuses the table entries of
//! the chunks it leaves; those are cleared in the same sync that moves the window.
//!
//! `sync` visits only chunks that need an upload: chunks its pull of the world's change feed
//! names (ADR-0106, `feed.rs`), and resident chunks the window has just reached. They wait in a pending set ordered
//! by squared chunk distance to the focus chunk, and each sync uploads them nearest first
//! until its byte budget is spent; the chunk that crosses the budget is still uploaded whole,
//! so a sync writes at most the budget plus one chunk.
//!
//! The CPU keeps a copy of every record entry, so `sync` knows which slot a brick held before
//! an edit. A `Full` brick's slot is its packed CPU bytes (ADR-0012), a run of 64-byte *units*
//! in the pool, nothing narrowed:
//!
//! ```text
//! unit 0          the opaque mask: bit i % 32 of word i / 32 set when voxel i (x + 8 y + 64 z)
//!                 is neither air nor TRANSLUCENT; layer z is words 2 z (low) and 2 z + 1
//! unit 1          the header (HEADER_* words): the brick's palette of up to 16 u16 ids,
//!                 ascending, entry j in half j % 2 of word j / 2; the two translucent words
//!                 (bit bx + 4 by + 16 bz set when 2^3 block (bx, by, bz) holds a TRANSLUCENT
//!                 voxel); words 10 to 15 held at 0
//! units 2..       the payload: 0, 1, 2 or 4 bit planes in the mask's bit layout, plane k's
//!                 bits forming bit k of a voxel's palette index; or, for a brick of more than
//!                 16 materials (class Wide), 16 units of u16 ids, voxel i in half i % 2 of
//!                 word i / 2 (0 is air), and no palette
//! then            for a planar brick holding a TRANSLUCENT voxel, one unit of its translucent
//!                 voxels in the mask's layout (a translucent voxel at palette index 0 is
//!                 otherwise indistinguishable from air)
//! ```
//!
//! The record entry of a `Full` brick names its first unit and its class (`CLASS_SHIFT`), so
//! the slot's layout follows from the entry alone. Ahead of its 512 entries a record holds 512
//! brick bits, one per entry that is not uniform air, and the chunk table entry of a record
//! whose bits are all clear carries `EMPTY_BIT`, so the marcher skips an empty chunk on the
//! table read alone. Records carry no palette.
//!
//! Slots are handed out in *bins* of [`BINS`] units (ADR-0013's page kinds, one per bin): a
//! 4096-unit page takes a bin when it is first issued and holds `4096 / bin` slots of it; a
//! page whose last live slot leaves joins the free pages and is issued to whichever bin next
//! needs one, lowest first, before a page never handed out. A brick whose slot size changes
//! (a class or its translucent unit) moves to a slot of its new bin in the
//! same sync, and its entry is rewritten with it. No live brick moves otherwise. The pool is
//! sharded over `MAX_SHARDS` storage buffers (ADR-0004): unit `u` lives in shard
//! `u / units_per_shard`, a multiple of a page, so a slot never straddles two shards.
//!
//! The mirror reserves its VRAM once, at creation (ADR-0013): [`GpuWorldConfig::budget_bytes`]
//! is split into records for every chunk the window can hold (at most the binding allows),
//! then whole pages of units, filling shard 0 to its limit, then shard 1, and so on
//! ([`ShardLayout::with_budget`]). A shard holding no reserved unit is a one-unit placeholder,
//! so the marcher can always bind all of them. No pool or record buffer is created or copied
//! after `new`: a sync that would need more pages or records than are reserved fails before
//! writing anything. Pages are handed out from the bottom, so the pages handed out so far
//! ([`GpuWorld::pool_units`]) are the pool's high-water mark.
//!
//! A LOD-only chunk (ADR-0003) is mirrored from its mips as a LOD record: entries 0..64 hold
//! level 1's mip-bricks, 64..72 level 2's and 72 level 3's, encoded like brick entries. Its
//! table entry carries `LOD_BIT`. A chunk that changes tier gets a new record: its old one and
//! its slots are freed in the same sync.
//!
//! Every `Full` brick of a full chunk that `sync` writes, and each of its neighbours in the
//! chunk, is scanned (when its voxels hold a material with non-zero emission) for its
//! *exposed* emissive voxels: an opaque voxel of such a material with at least one of its six
//! neighbours not opaque, read across brick faces inside the chunk; a face on the chunk's face
//! counts as exposed. Each becomes a [`LightSample`] (its world voxel and the faces it shows) in a
//! light-sample buffer reserved once at creation ([`GpuWorldConfig::light_samples`], ADR-0013's
//! rule). The lists stay on the CPU; a chunk's samples are one contiguous range of that buffer
//! only while it lies within [`GpuWorldConfig::light_radius`] (squared chunk distance) of the
//! focus chunk, released beyond the radius plus one (ADR-0025). Ranges are written nearest
//! first, at most [`GpuWorldConfig::light_sync_samples`] per sync (the rest wait), each from its
//! lists after they change; a chunk the buffer cannot fit evicts the farthest range beyond
//! it, and is refused only when none is farther. A chunk above
//! [`GpuWorldConfig::light_chunk_cap`] keeps every `k`-th sample by index, `k` the least that
//! fits. Freed ranges are zeroed, so a sample of material 0 is a hole the light pass skips.

#[cfg(test)]
use std::collections::BTreeSet;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::PoisonError;

use svet_world::packed::{Packed, PackedClass};
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, MaterialId, MaterialTable, StreamEvents, VoxelCoord,
    World, layout::Brick, layout::CHUNK_BRICKS, layout::CHUNK_EDGE_BRICKS, layout::brick_of_slot,
    layout::brick_slot, lod::ChunkMips, lod::MIP_LEVELS,
};

mod alloc;
mod budget;
mod columns;
mod emitters;
pub(crate) mod far;
mod feed;
mod format;
mod image;
mod lights;
mod pending;
pub(crate) mod readings;
mod slot;
mod stage;
pub(crate) mod sun_term;
mod window;

pub use self::alloc::*;
pub use self::budget::MirrorBudget;
#[cfg(test)]
pub(crate) use self::columns::COLUMN_MIPS;
use self::columns::ColumnMap;
pub use self::columns::{COLUMN_CELL, COLUMN_CELLS, COLUMN_NONE};
pub(crate) use self::columns::{column_is_final, column_unfinal_at};
pub use self::far::CLIP_UNIFORM_BIT;
pub(crate) use self::far::ClipMeshPrep;
pub use self::far::FarStats;
pub(crate) use self::far::{DrawChunk, FarState, MeshPool};
pub use self::format::*;
#[cfg(test)]
pub(crate) use self::image::ClipBrickMask;
pub(crate) use self::image::DEFAULT_IMAGE_CAP_BYTES;
pub(crate) use self::image::HeldImage;
use self::image::*;
pub use self::image::{ImageHook, ImageHookStats, Packing, slot_image_maker};
pub use self::lights::*;
pub(crate) use self::pending::*;
#[cfg(test)]
pub(crate) use self::slot::MaterialFlags;
use self::slot::*;
pub use self::stage::*;
pub(crate) use self::window::*;

/// Where a sync reads its clock ([`SyncClock`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncPoint {
    /// At the sync's start, and where its far field part starts.
    Start,
    /// After selection sized a pending chunk (one without a kept size).
    Sized,
    /// After a chunk's record was written, or a far field clip chunk's mesh.
    Uploaded,
}

/// A sync clock: the time since some fixed start, read at each [`SyncPoint`]. The point lets
/// a test advance its clock for one kind of work only.
pub type SyncClock = Box<dyn FnMut(SyncPoint) -> std::time::Duration + Send + Sync>;

/// The default sync clock: wall time since its creation.
#[allow(
    clippy::disallowed_methods,
    reason = "the render thread bounds its upload time per frame; no simulation reads it"
)]
fn wall_clock() -> SyncClock {
    let start = std::time::Instant::now();
    Box::new(move |_| start.elapsed())
}

/// The render thread's stage clock's reading ([`SyncStats`]'s `*_us`); no simulation reads it.
#[allow(
    clippy::disallowed_methods,
    reason = "the render thread times the sync's stages for the streaming line's readings"
)]
fn stopwatch() -> std::time::Instant {
    std::time::Instant::now()
}

/// Why a sync could not complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GpuWorldError {
    /// The pool would need `needed` bytes of slots; the reservation holds `limit`.
    PoolTooLarge {
        /// The bytes of slots the pool would need.
        needed: u64,
        /// The bytes the reservation holds.
        limit: u64,
    },
    /// The chunk records would need `needed` bytes; the reservation holds `limit`, a whole
    /// number of records.
    RecordsTooLarge {
        /// The bytes the chunk records would need.
        needed: u64,
        /// The bytes the reservation holds, a whole number of records.
        limit: u64,
    },
}

impl std::fmt::Display for GpuWorldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PoolTooLarge { needed, limit } => write!(
                f,
                "brick pool needs {needed} bytes; the reservation holds {limit}"
            ),
            Self::RecordsTooLarge { needed, limit } => write!(
                f,
                "chunk records need {needed} bytes; the reservation holds {limit}"
            ),
        }
    }
}

impl std::error::Error for GpuWorldError {}

/// What one `sync` did.
///
/// The `*_us` fields split the sync's wall time on the render thread by stage, in
/// microseconds, read on the wall clock: every moment between the sync's start and its return
/// is in exactly one of `select_us`, `size_us`, `light_us`, `copy_us`, `alloc_us`
/// and `far_us`, so they sum to the sync's wall. `select_us`: the window's moves, the feed's pull
/// and the walk of the pending set; `size_us`: `need`, a chunk's solid masks and slot sizes,
/// at selection and again as the upload's backstop;
/// `light_us`: `light_place_us` plus `light_note_us`; `copy_us`: the records' and table's runs
/// and the staging-belt copies; `alloc_us`: the upload's brick loop (each brick's slot words
/// packed, its slot allocated and staged, the emitter rescan set filled), the
/// chunk locks, the allocator's fit and frees, and each record's entries and table entry;
/// `far_us`: the far field's scroll, free entries, clip uploads, meshing and column flushes.
/// The clock is read per pass, chunk or record, never per brick (`clock_reads`).
/// `lock_us` is the part of `select_us` and `alloc_us` spent acquiring chunk locks, the one
/// wait on other threads (a worker or the bake reading the chunk).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncStats {
    /// The window's moves, the feed's pull and the pending set's walk, in microseconds.
    pub select_us: u64,
    /// Change feed entries this sync pulled.
    pub pulled_changes: u64,
    /// Change feed entries left past the mirror's cursor after the sync's pull.
    pub unread_changes: u64,
    /// Pulls that reported `removals_lost`: each starts the held-set check.
    pub removals_lost: u64,
    /// Chunks of the window's entering slabs looked up in the world.
    pub entering_looked_up: u64,
    /// Sizing chunks' solid masks and slots, in microseconds.
    pub size_us: u64,
    /// The light-sample work, `light_place_us` plus `light_note_us`, in microseconds.
    pub light_us: u64,
    /// The per-sync part of `light_us`: the light-sample ranges' release, rebuild and writes,
    /// the dropped ranges' flush, and each record's emissive check.
    pub light_place_us: u64,
    /// The per-chunk part of `light_us`: the exposed emitters of the bricks in each written
    /// record's rescan set.
    pub light_note_us: u64,
    /// The records', table's and staging belt's copies, in microseconds.
    pub copy_us: u64,
    /// The upload's brick loop, chunk locks, allocator and record entries, in microseconds.
    pub alloc_us: u64,
    /// The far field's scroll, free entries, clip uploads, meshing and column flushes, in microseconds.
    pub far_us: u64,
    /// The part of `select_us` and `alloc_us` spent acquiring chunk locks, in microseconds.
    pub lock_us: u64,
    /// The stage clock's span, from its first read to its last: the time the stages split.
    /// Each stage is truncated to whole microseconds on its own, so the seven stages
    /// (`light_us` holds two) sum to at most this and less than 7 us under it.
    pub span_us: u64,
    /// Bricks inserted into the written records' emitter rescan sets, repeats counted: a
    /// written brick and each of its face neighbours inside the chunk, in a record that emits.
    pub rescan_inserts: u64,
    /// Reads of the stage clock in this sync.
    pub clock_reads: u64,
    /// Slots whose words this sync packed from a brick on the render thread: a `Full` brick's
    /// slot.
    pub packed_bricks: u64,
    /// `Full` bricks scanned for exposed emissive voxels, and light samples written.
    pub light_bricks: u64,
    /// Light samples written.
    pub light_samples: u64,
    /// Ranges evicted to fit a nearer chunk, chunks left without a range because nothing
    /// farther could be evicted, and the syncs the oldest chunk inside the light radius has
    /// waited for its range.
    pub light_evicted: u64,
    /// Chunks left without a range because nothing farther could be evicted.
    pub light_refused: u64,
    /// The syncs the oldest chunk inside the light radius has waited for its range.
    pub light_oldest_wait: u64,
    /// Of `light_bricks`, those whose palette holds an emissive material: the bricks decoded
    /// and scanned voxel by voxel.
    pub light_emitter_bricks: u64,
    /// Records that emit written with every brick (a chunk new to the mirror): each of their
    /// emitter bricks is scanned.
    pub light_fresh_records: u64,
    /// Chunks whose samples were written into a range of the light-sample buffer.
    pub light_chunks_written: u64,
    /// The placement's search steps: the first fit's (index nodes and free ranges visited),
    /// and the victims' (index reads, plus the placed chunks re-indexed when the focus moved
    /// since the index was built).
    pub light_fit_steps: u64,
    /// The victims' search steps (index reads and re-indexed placed chunks).
    pub light_victim_steps: u64,
    /// Free ranges of the light-sample buffer below its high-water mark after the sync.
    pub light_free_ranges: u64,
    /// Of `light_chunks_written`: chunks evicted in the last 8 syncs, dirty placed chunks, the rest.
    pub light_replaced: u64,
    /// Of `light_chunks_written`: dirty placed chunks.
    pub light_rewritten: u64,
    /// Of `light_chunks_written`: chunks placed for the first time.
    pub light_first: u64,
    /// Free samples below the high-water mark after the sync, and the longest free range.
    pub light_free_samples: u64,
    /// The longest free range below the high-water mark after the sync, in samples.
    pub light_longest_free: u64,
    /// Refusals while the free samples below the high-water mark held the refused count.
    pub light_refused_free: u64,
    /// The live light samples plus the thinned counts of the walk's wanted chunks left unplaced.
    pub light_demand: u64,
    /// Bytes copied into the mirror's buffers.
    pub bytes: u64,
    /// `Full` bricks written.
    pub bricks: u64,
    /// Chunks whose record was written.
    pub chunks: u64,
    /// Chunks examined: the pending chunks looked at, uploaded or not.
    pub chunks_visited: u64,
    /// Staged runs written: one belt copy command each.
    pub writes: u64,
    /// Slices the staging belt allocated in this sync: one `allocate` call each.
    pub belt_copies: u64,
    /// Chunks still waiting for an upload after this sync.
    pub pending_chunks: u64,
    /// Chunks selected this sync but deferred for space; they stay pending. 0 when everything
    /// fit.
    pub deferred_chunks: u64,
    /// Chunks selected this sync but left for the next because the sync's time budget
    /// ([`GpuWorldConfig::sync_budget_time`]) was spent; they stay pending, nearest first.
    /// Pending chunks selection did not reach once the budget was spent are not counted.
    pub time_deferred_chunks: u64,
    /// Pending chunks selection sized this sync, and those it took a kept size for instead:
    /// a chunk sized and not uploaded keeps its size until it uploads or changes.
    pub sized_chunks: u64,
    /// Pending chunks that took a kept size instead of being sized.
    pub kept_sizes: u64,
    /// Column-map tiles written ([`GpuWorld::column_map`]).
    pub column_tiles: u64,
    /// New full records written from a stream worker's slot image ([`Packing::Workers`]),
    /// and the images dropped at their upload instead: the chunk edited since, or the image
    /// packed under other material flags.
    pub images_used: u64,
    /// Images dropped at their upload because the chunk was edited since.
    pub images_edited: u64,
    /// Images dropped at their upload because they were packed under other material flags.
    pub images_other_flags: u64,
}

/// Which chunks the mirror holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorWindow {
    /// A fixed box of chunks, such as a bounded world's extent.
    Fixed(ChunkExtent),
    /// A cube of `side` chunks around the focus chunk, its minimum corner at
    /// `focus - side / 2`.
    Follow {
        /// The cube's side, in chunks.
        side: i32,
    },
}

/// The mirror's configuration: the chunks it holds, its reservations and its sync budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuWorldConfig {
    /// Which chunks the mirror holds.
    pub window: MirrorWindow,
    /// Bytes a sync writes before it stops taking chunks; `u64::MAX` for no budget.
    pub sync_budget_bytes: u64,
    /// Time a sync spends, selection and upload together, read on the mirror's sync clock
    /// ([`GpuWorld::set_sync_clock`]) after each chunk sized and each chunk uploaded; `None`
    /// for no budget. Selection stops sizing once it is spent, and the upload stops after the
    /// chunk that crosses it, uploaded whole; a sync uploads at least one chunk that fits.
    /// What is left stays pending, first in the next sync.
    pub sync_budget_time: Option<std::time::Duration>,
    /// Caps the units per pool shard below what the device allows; for tests.
    pub max_shard_units: Option<u32>,
    /// VRAM reserved for the pool shards and records at creation, split by the
    /// device's limits ([`ShardLayout::with_budget`]). The chunk table and material rows are
    /// not part of it.
    pub budget_bytes: u64,
    /// Chunk records to reserve; `None` reserves one for every chunk of the window. A
    /// following window's residency is a ball, so a caller that knows it passes fewer.
    pub record_chunks: Option<u64>,
    /// Light samples the light-sample buffer holds, reserved at creation.
    pub light_samples: u32,
    /// Most light samples one chunk keeps.
    pub light_chunk_cap: u32,
    /// Chunks within this many (squared chunk distance `r^2`) of the focus chunk hold a range
    /// of the light-sample buffer; beyond `r + 1` they release it (ADR-0025).
    pub light_radius: i32,
    /// Light samples one sync writes before carrying the rest over (at least one chunk).
    pub light_sync_samples: u32,
    /// Change feed entries one sync pulls at most, and the chunks each sliced pass visits
    /// (`feed.rs`); a sync with neither budget reads the feed to its end.
    pub pull_max: usize,
    /// The far field's level windows' radius in clip chunks (ADR-0028): each level's window
    /// is `2 clip_window + 1` clip chunks on an edge, its table entries past the near
    /// window's; 0 for no far field.
    pub clip_window: i32,
    /// Chunk records reserved for the far field's `Cells` clip chunks, past the near ones.
    pub clip_records: u32,
    /// Quads reserved for the far field's meshes (8 bytes each, ADR-0013): the pool the raster
    /// pass draws from, created once at this size.
    pub clip_quads: u32,
}

/// The defaults [`GpuWorldConfig::new`] gives, by name.
impl GpuWorldConfig {
    /// The default budget of the pool and records: the world line of `nfr.md` §3, 3 GiB.
    pub const DEFAULT_BUDGET_BYTES: u64 = crate::gpu_world::DEFAULT_BUDGET_BYTES;
    /// The light samples one chunk keeps at most, by default.
    pub const DEFAULT_LIGHT_CHUNK_CAP: u32 = crate::gpu_world::DEFAULT_LIGHT_CHUNK_CAP;
    /// The light radius in chunks and the light samples one sync writes, by default.
    pub const DEFAULT_LIGHT_RADIUS: i32 = crate::gpu_world::DEFAULT_LIGHT_RADIUS;
    /// Light samples [`GpuWorldConfig::new`] reserves, and the samples one chunk keeps at most.
    pub const DEFAULT_LIGHT_SAMPLES: u32 = crate::gpu_world::DEFAULT_LIGHT_SAMPLES;
    /// Change feed entries one sync pulls at most, by default (ADR-0106, ADR-0152): twice
    /// `FeedCaps::DEFAULT.gone` (`8192`) so one sync absorbs a full `r_full = 32` eviction slice
    /// alongside concurrent worker arrivals without overflowing `FeedCaps::gone`.
    pub const DEFAULT_PULL_MAX: usize = 16_384;
}

impl GpuWorldConfig {
    /// A window with no sync budget, no shard cap, the default budget,
    /// `DEFAULT_BUDGET_BYTES`, clamped to what the device can bind. The workers' slot images
    /// are used wherever the stream's [`crate::bake::ChunkWork`] makes them (its hook's
    /// [`Packing`]); with none, every record is packed inline. The time budget is the caller's
    /// share of its frame, so none here.
    pub fn new(window: MirrorWindow) -> Self {
        Self {
            window,
            sync_budget_bytes: u64::MAX,
            sync_budget_time: None,
            max_shard_units: None,
            budget_bytes: DEFAULT_BUDGET_BYTES,
            record_chunks: None,
            light_samples: DEFAULT_LIGHT_SAMPLES,
            light_chunk_cap: DEFAULT_LIGHT_CHUNK_CAP,
            light_radius: DEFAULT_LIGHT_RADIUS,
            light_sync_samples: DEFAULT_LIGHT_SYNC_SAMPLES,
            pull_max: Self::DEFAULT_PULL_MAX,
            clip_window: 0,
            clip_records: 0,
            clip_quads: 0,
        }
    }
}

/// Monotonic mirror identifier so [`crate::Frame`] resets temporal history automatically when
/// switched to a different [`GpuWorld`] (Plan 0149 Phase 5).
static NEXT_WORLD_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The mirror: a composition of its parts, each owning its own state.
pub struct GpuWorld {
    /// Unique identifier for this mirror instance.
    id: u64,
    pub(crate) device: wgpu::Device,
    cfg: GpuWorldConfig,
    /// The queue the mirror was built with (ADR-0105): the material rewrite and the column
    /// flush write through it.
    pub(crate) queue: wgpu::Queue,
    /// The voxel edge in metres of the world the last `sync` read ([`GpuWorld::voxel_size`]).
    voxel_size: f32,
    clock: SyncTimer,
    stages: StageClock,
    window: WindowQueue,
    pool: PoolAlloc,
    recs: Records,
    up: Uploader,
    mats: MaterialFlags,
    lights: LightMirror,
    columns: ColumnMap,
    images: Images,
    feed: feed::FeedReader,
    /// The far field set by [`GpuWorld::set_far`].
    far: Option<FarState>,
    /// Lazy 4-ring toroidal heightfield far skirt (`ADR-0142`, `Plan 0202`): `None` (`0 B`)
    /// until `WorldSource::macro_surface` answers `Some`.
    far_skirt: Option<far::skirt::FarSkirt>,
    /// `World::macro_surface_epoch` last observed when probing `far_skirt`.
    far_skirt_epoch: u64,
    /// Cached `true` when the attached source answered `None` at `far_skirt_epoch`.
    far_skirt_none: bool,
    /// The stream workers' clip chunk meshes taken while no far state exists (before
    /// [`GpuWorld::set_far`], or after it dropped the far field), handed to the next one.
    clip_meshes: far::ClipMeshes,
    /// The clip levels' column tiles ([`GpuWorld::level_columns`]).
    level_columns: wgpu::Texture,
    /// The clip levels' top opaque material tiles (`R16Uint`, `(W*32)x(W*32)x3`, Plan 0034),
    /// allocated lazily only on liquid worlds with a far field (`+0 B` on dry worlds).
    level_materials: Option<wgpu::Texture>,
    /// The clip levels' prefiltered store and its two mips over level 3
    /// ([`GpuWorld::level_store`]).
    level_store: [wgpu::Texture; 2],
    /// The sun term's stale set (ADR-0112): the column flush and the far field's placement
    /// record their writes, the frame's sun term pass takes its due tiles.
    sun: std::sync::Mutex<sun_term::SunTerms>,
    /// Wrapped `16 B`/column near-window 4-corner water tints (`Rgba32Uint`, ADR-0029),
    /// allocated lazily on the first sync over a liquid world (`+0 B` on dry worlds).
    water_tints: Option<WaterTints>,
    /// Mirrored near-window chunks holding at least one `LIQUID` voxel (Plan 0190 Phase 2).
    liquid_near: HashSet<ChunkCoord>,
    /// Render-thread brick liquid scans performed in `upload_record` (0 on `SlotImage` uploads,
    /// ADR-0143).
    liquid_brick_scans: u64,
}

impl Default for GpuWorldConfig {
    /// [`GpuWorldConfig::new`] of a one-chunk following window: the defaults with a window the
    /// caller replaces. [`crate::headless_device`] sizes its limits for it.
    fn default() -> Self {
        Self::new(MirrorWindow::Follow { side: 1 })
    }
}

impl GpuWorld {
    /// A mirror of a bounded world: the window is `extent`, fixed, with no sync budget. It
    /// keeps clones of `device` and `queue`, which every later call uses (ADR-0105).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, extent: ChunkExtent) -> Self {
        let cfg = GpuWorldConfig::new(MirrorWindow::Fixed(extent));
        Self::with_config(device, queue, cfg)
    }

    /// A mirror with an explicit window, sync budget and VRAM budget. Creates every pool and
    /// record buffer at its reserved size; the pool starts empty.
    pub fn with_config(device: &wgpu::Device, queue: &wgpu::Queue, cfg: GpuWorldConfig) -> Self {
        let (window_min, window_size, focus) = match cfg.window {
            MirrorWindow::Fixed(e) => {
                let s = e.size();
                let center = [0, 1, 2].map(|k| e.min.0[k] + s[k] / 2);
                (e.min.0, s, ChunkCoord(center))
            }
            MirrorWindow::Follow { side } => {
                let side = side.max(1);
                ([-(side / 2); 3], [side; 3], ChunkCoord([0; 3]))
            }
        };
        let n = window_size
            .iter()
            .map(|&v| v.max(1) as usize)
            .product::<usize>();
        let layout = ShardLayout::from_limits(&device.limits(), cfg.max_shard_units).with_budget(
            cfg.budget_bytes,
            cfg.record_chunks.unwrap_or(n as u64) + u64::from(cfg.clip_records),
        );
        let (cfg_clip_window, cfg_clip_edge) = (cfg.clip_window, far::clip_edge(&cfg));
        // The levels' entries, then a level tile's absent mark per clip chunk column.
        let clip_entries = if cfg.clip_window > 0 {
            let w = far::clip_edge(&cfg) as usize;
            let levels = usize::from(svet_world::lod::CLIP_LEVELS);
            levels * w.pow(3) + levels * w.pow(2)
        } else {
            0
        };
        let storage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC;
        // Every entry starts ABSENT, as `table_cpu` does: `flush_table` writes only entries
        // that change, so an entry no chunk ever took must not read as record 0.
        let table = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("chunk_table"),
                contents: &vec![0xFF; (n + clip_entries) * 4],
                usage: storage,
            },
        );
        Self {
            id: NEXT_WORLD_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            device: device.clone(),
            lights: LightMirror::new(device, cfg.light_samples),
            cfg,
            queue: queue.clone(),
            voxel_size: World::DEFAULT_VOXEL_SIZE,
            clock: SyncTimer::new(),
            stages: StageClock::new(),
            window: WindowQueue::new(window_min, window_size, focus, n),
            pool: PoolAlloc::new(layout),
            recs: Records::new(layout.reserved_records),
            up: Uploader::new(device, layout, table),
            mats: MaterialFlags::new(),
            columns: ColumnMap::new(device, queue, window_size),
            images: Images::default(),
            feed: Default::default(),
            far: None,
            far_skirt: None,
            far_skirt_epoch: 0,
            far_skirt_none: false,
            clip_meshes: Default::default(),
            level_columns: columns::level_texture(device, queue, 0),
            level_materials: None,
            level_store: columns::level_store_textures(device, 0),
            sun: std::sync::Mutex::new(sun_term::SunTerms::new(if cfg_clip_window > 0 {
                cfg_clip_edge
            } else {
                0
            })),
            water_tints: None,
            liquid_near: HashSet::new(),
            liquid_brick_scans: 0,
        }
    }

    /// Unique monotonic identifier for this mirror instance.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// Rewrites the material rows from `table`, a table of the same rows as the world's at the
    /// first sync with other renderer fields (albedo, roughness, opacity): the
    /// translucent, emissive and opaque flags the upload reads stay the first sync's. Before
    /// the first sync the rows wait for it.
    ///
    /// # Panics
    ///
    /// If the rows are written and `table` has a different number of rows.
    pub fn rewrite_materials(&mut self, table: &MaterialTable) {
        if !self.mats.written {
            self.mats.rows_from = Some(table.clone());
            return;
        }
        assert_eq!(
            table.len() as u64,
            self.mats.rows,
            "a rewrite keeps the table's rows"
        );
        self.queue.write_buffer(
            &self.up.materials,
            0,
            bytemuck::cast_slice(&material_rows(table)),
        );
        self.mats.has_liquid = table.rows().iter().any(svet_world::Material::is_liquid);
        for (id, m) in table.rows().iter().enumerate() {
            self.mats.restitution[id] = m.restitution;
            self.mats.friction[id] = m.friction;
        }
    }

    /// Returns `(restitution, friction)` in `1/256` units for `id` from the mirrored material
    /// table (`ADR-0138`).
    pub(crate) fn material_physics(&self, id: u16) -> (u8, u8) {
        let i = usize::from(id);
        (self.mats.restitution[i], self.mats.friction[i])
    }

    /// Whether the mirrored world's material table holds any [`svet_world::MaterialFlags::LIQUID`]
    /// row. Dry worlds return `false` so the frame skips liquid target allocation and shading.
    pub fn has_liquid(&self) -> bool {
        self.mats.has_liquid
    }

    /// Wrapped `16 B`/column 4-corner water-tint texture (`Rgba32Uint`, ADR-0029),
    /// `None` on dry worlds.
    pub(crate) fn water_tints(&self) -> Option<&wgpu::Texture> {
        self.water_tints.as_ref().map(WaterTints::texture)
    }

    /// Clip levels' top opaque material tiles (`R16Uint`, `(W*32)x(W*32)x3`, Plan 0034),
    /// `None` on dry worlds or without a far field.
    pub(crate) fn level_materials(&self) -> Option<&wgpu::Texture> {
        self.level_materials.as_ref()
    }

    /// Bytes occupied by the wrapped near-window water-tint texture (`0` on dry worlds,
    /// `16 * W_x * W_y` once allocated on liquid worlds).
    pub fn water_tint_bytes(&self) -> u64 {
        self.water_tints.as_ref().map_or(0, WaterTints::bytes)
    }

    /// Bytes occupied by the lazy 4-ring toroidal heightfield far-skirt texture (`0` when
    /// `WorldSource::macro_surface` is `None`, `3,276,800` B = `3.125 MiB` when active).
    pub fn far_skirt_bytes(&self) -> u64 {
        self.far_skirt
            .as_ref()
            .map_or(0, far::skirt::FarSkirt::bytes)
    }

    pub(crate) fn far_skirt(&self) -> Option<&far::skirt::FarSkirt> {
        self.far_skirt.as_ref()
    }

    /// Streams entering toroidal heightfield skirt strips for `focus_xy` from `world`'s attached
    /// [`svet_world::WorldSource::macro_surface`] provider (`ADR-0142`, `Plan 0202`). Allocates
    /// `0 B` and returns `0` when no provider is attached or it answers `None`.
    pub fn sync_far_skirt(&mut self, world: &World, focus_xy: [i32; 2]) -> u64 {
        let epoch = world.macro_surface_epoch();
        if epoch == 0 {
            return 0;
        }
        if epoch != self.far_skirt_epoch {
            self.far_skirt_epoch = epoch;
            self.far_skirt_none = false;
            self.far_skirt = None;
        }
        if self.far_skirt_none {
            return 0;
        }
        let Some(sample) = world.macro_surface_sampler() else {
            return 0;
        };
        let voxel_size = world.voxel_size();
        let want_base = far::skirt::base_cell_voxels(voxel_size);
        if self
            .far_skirt
            .as_ref()
            .is_some_and(|s| s.base_cell() != want_base)
        {
            self.far_skirt = None;
        }
        if self.far_skirt.is_none() {
            if sample(focus_xy, want_base).is_none() {
                self.far_skirt_none = true;
                return 0;
            }
            self.far_skirt = Some(far::skirt::FarSkirt::new(&self.device, voxel_size));
        }
        let skirt = self.far_skirt.as_mut().expect("allocated above");
        skirt.update(&self.queue, focus_xy, sample)
    }

    /// The chunks the mirror can hold now: the window's minimum corner and size.
    pub fn window(&self) -> ChunkExtent {
        ChunkExtent::new(
            self.window.min,
            [0, 1, 2].map(|k| self.window.min[k] + self.window.size[k]),
        )
    }

    /// The focus chunk: uploads run nearest it first, and a following window centres on it.
    pub(crate) fn focus(&self) -> ChunkCoord {
        self.window.focus
    }

    /// Moves the focus to the chunk holding `v`. Takes effect on the next `sync`.
    pub fn set_focus(&mut self, v: VoxelCoord) {
        let next = v.chunk();
        if next != self.window.focus {
            self.window.focus = next;
            self.window.rings.invalidate();
            self.images.set_focus(next);
        }
    }

    /// Pool shard `k`, for `k < MAX_SHARDS`; a shard holding no reserved unit is a one-unit
    /// placeholder.
    pub fn pool_shard(&self, k: usize) -> &wgpu::Buffer {
        &self.up.shards[k]
    }

    /// The voxel edge in metres of the world the last [`GpuWorld::sync`] read
    /// ([`World::voxel_size`]), [`World::DEFAULT_VOXEL_SIZE`] before the first: the scale a
    /// frame encoded over this mirror reads (FSR 2's view-to-metres factor, the sky's metres
    /// per voxel, the colour drift's cells).
    pub fn voxel_size(&self) -> f32 {
        self.voxel_size
    }

    /// How the pool is split on this device, and what the budget reserved.
    pub fn shard_layout(&self) -> ShardLayout {
        self.pool.layout
    }

    /// Shards holding a page handed out so far.
    pub fn shards_in_use(&self) -> usize {
        self.pool_units()
            .div_ceil(self.pool.layout.units_per_shard)
            .try_into()
            .unwrap_or(usize::MAX)
    }

    /// Pool units reserved, a whole number of pages.
    pub fn reserved_units(&self) -> u32 {
        self.pool.layout.reserved_units
    }

    /// Chunk records reserved.
    pub fn reserved_records(&self) -> u32 {
        self.pool.layout.reserved_records
    }

    /// The chunk records buffer.
    pub fn records(&self) -> &wgpu::Buffer {
        &self.up.records
    }

    /// The chunk table buffer, addressed by chunk coordinate wrapped by the window size.
    pub fn table(&self) -> &wgpu::Buffer {
        &self.up.table
    }

    /// The column map (ADR-0070's amendment): an `r32sint` texture of the highest opaque
    /// voxel's `z` per [`COLUMN_CELL`]-voxel column of the window's footprint among the
    /// resident chunks, [`COLUMN_NONE`] where none; a column's [`COLUMN_CELLS`]^2 tile at its
    /// chunk coordinate wrapped by the window size, as the chunk table is addressed.
    pub fn column_map(&self) -> &wgpu::Texture {
        self.columns.texture()
    }

    /// The clip levels' column tiles (Plan 0033 Phase 6): an `r32sint` array texture, level
    /// `k`'s tiles in layer `k - 1` addressed as the level's table is, each texel the highest
    /// opaque level cell's top over two level cells an edge, with [`COLUMN_MIPS`] mips of
    /// maxima. One texel a layer until [`GpuWorld::set_far`] sets the far field.
    pub(crate) fn level_columns(&self) -> &wgpu::Texture {
        &self.level_columns
    }

    /// The static prefiltered far-normal store (ADR-0122; `sun_term.wgsl` documents the 64-bit
    /// `rg32uint` packing, 0 not computed): the clip levels' (three layers, level `k`'s in layer
    /// `k - 1`, of [`GpuWorld::level_columns`]' mip 0's size and addressing) and the two mips
    /// over level 3.
    pub(crate) fn sun_store(&self) -> [&wgpu::Texture; 2] {
        [&self.level_store[0], &self.level_store[1]]
    }

    /// The sun term's stale set, locked.
    pub(crate) fn sun_terms(&self) -> std::sync::MutexGuard<'_, sun_term::SunTerms> {
        self.sun
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The lowest top the column map holds, once synced, over chunk column `(cx, cy)`'s
    /// footprint: [`COLUMN_NONE`] where a cell of it holds no opaque voxel among the resident
    /// chunks of the window.
    pub fn column_lowest(&self, cx: i32, cy: i32) -> i32 {
        let (min, size) = (self.window.min[2], self.window.size[2].max(1));
        self.columns.lowest_top([cx, cy], min..min + size)
    }

    /// Whether chunk column `(cx, cy)` is final: no chunk of it within the window waits to
    /// upload, and each one `wanted` names (the streamer holds or will hold it) is mirrored.
    pub(crate) fn column_final(
        &self,
        cx: i32,
        cy: i32,
        wanted: Option<&dyn Fn(ChunkCoord) -> bool>,
    ) -> bool {
        let (min, size) = (self.window.min[2], self.window.size[2].max(1));
        columns::column_is_final(
            cx,
            cy,
            min..min + size,
            |c| self.is_pending(c),
            |c| self.is_mirrored(c),
            wanted,
        )
    }

    /// The material table buffer, one row a material.
    pub fn materials(&self) -> &wgpu::Buffer {
        &self.up.materials
    }

    /// Units of the pages handed out so far, from unit 0: the pool's high-water mark, at most
    /// `reserved_units`.
    pub fn pool_units(&self) -> u32 {
        self.pool.next_page * PAGE_UNITS
    }

    /// Slots currently holding a `Full` brick, over every bin.
    pub fn live_bricks(&self) -> u32 {
        self.pool.bins.iter().map(|b| b.live).sum()
    }

    /// Units of the slots currently holding a `Full` brick: each slot's whole bin.
    pub fn live_units(&self) -> u64 {
        self.pool
            .bins
            .iter()
            .zip(BINS)
            .map(|(b, n)| u64::from(b.live) * u64::from(n))
            .sum()
    }

    /// Units of the slots handed out to no brick: every bin's free slots and the rest of its
    /// cursor's page. The units of free pages, and the tail of each page past its last whole
    /// slot, are not counted.
    pub fn spare_units(&self) -> u64 {
        self.pool
            .bins
            .iter()
            .enumerate()
            .map(|(k, b)| b.available(k) * u64::from(BINS[k]))
            .sum()
    }

    /// Slots handed out to no brick, over every bin: free slots and the rest of each cursor's
    /// page.
    pub fn spare_slots(&self) -> u64 {
        self.pool
            .bins
            .iter()
            .enumerate()
            .map(|(k, b)| b.available(k))
            .sum()
    }

    /// Each bin's slot size, live and spare slots, and pages.
    pub fn bin_stats(&self) -> [BinStats; BIN_COUNT] {
        std::array::from_fn(|k| BinStats {
            units: BINS[k],
            live: self.pool.bins[k].live,
            spare: self.pool.bins[k].available(k),
            pages: self.pool.bins[k].pages,
        })
    }

    /// Whether `coord` is mirrored from its mips.
    pub fn is_lod(&self, coord: ChunkCoord) -> bool {
        self.recs.mirrored.get(&coord).is_some_and(|m| m.lod)
    }

    /// Chunks holding a record.
    pub fn mirrored_chunks(&self) -> usize {
        self.recs.mirrored.len()
    }

    /// Whether chunk `coord` holds a record.
    pub fn is_mirrored(&self, coord: ChunkCoord) -> bool {
        self.recs.mirrored.contains_key(&coord)
    }

    /// Chunks waiting for an upload.
    pub fn pending_chunks(&self) -> usize {
        self.window.pending.len()
    }

    /// Whether `coord` waits for an upload: its mirrored record, if any, is not its content.
    pub fn is_pending(&self, coord: ChunkCoord) -> bool {
        self.window.pending.contains(coord)
    }

    /// Every chunk holding a record or waiting to upload, in no order: the bake half's shadow
    /// notes read each one's state (ADR-0083).
    pub(crate) fn noted_chunks(&self) -> Vec<ChunkCoord> {
        let mut v: Vec<ChunkCoord> = self.recs.mirrored.keys().copied().collect();
        v.extend(
            self.window
                .pending
                .iter()
                .filter(|c| !self.recs.mirrored.contains_key(c)),
        );
        v
    }

    /// The chunks holding a full record (not LOD-only), in no order.
    pub fn full_chunks(&self) -> impl Iterator<Item = ChunkCoord> + '_ {
        self.recs
            .mirrored
            .iter()
            .filter(|(_, m)| !m.lod)
            .map(|(c, _)| *c)
    }

    /// The record entry the mirror holds for brick `slot` of chunk `coord`.
    pub fn entry(&self, coord: ChunkCoord, slot: usize) -> Option<u32> {
        let r = self.recs.mirrored.get(&coord)?.record;
        Some(self.recs.entries[r as usize * RECORD_WORDS + ENTRY_WORD + slot])
    }

    fn in_window(&self, c: ChunkCoord) -> bool {
        (0..3).all(|k| {
            c.0[k] >= self.window.min[k] && c.0[k] < self.window.min[k] + self.window.size[k]
        })
    }

    /// Bytes the mirror occupies on the GPU by the uploader's live accounting: the units of
    /// live slots (each slot's whole bin), the records of mirrored chunks, chunk table and
    /// material rows. Spare slots, free pages and free records are not counted;
    /// `allocated_bytes` is what the reserved buffers hold.
    pub fn mirror_bytes(&self) -> u64 {
        self.live_units() * UNIT_BYTES
            + self.recs.mirrored.len() as u64 * RECORD_BYTES
            + self.window.table.len() as u64 * 4
            + self.mats.rows * MATERIAL_FLOATS as u64 * 4
    }

    /// Bytes of the reserved buffers: every pool shard (placeholders included) and the
    /// records, which is the budget rounded down to whole pages and records
    /// ([`ShardLayout::reserved_bytes`]). Fixed from creation: no sync, eviction or window
    /// move changes it. The chunk table and material rows are outside the reservation.
    pub fn allocated_bytes(&self) -> u64 {
        self.up.shards.iter().map(wgpu::Buffer::size).sum::<u64>() + self.up.records.size()
    }

    /// The mirror's pressure, the larger of its two occupancies (ADR-0013): pool units in
    /// use, `live_units() / reserved_units()`, and records in use, `mirrored_chunks() /
    /// reserved_records()`. The application decides what to do as it nears 1; a sync that
    /// would pass the reservation fails instead of growing it. The pool can fail a little
    /// below 1, at each bin's partly filled page and each page's tail.
    pub fn pressure(&self) -> f32 {
        let unit_term =
            self.live_units() as f64 / f64::from(self.pool.layout.reserved_units.max(1));
        let record_term =
            self.recs.mirrored.len() as f64 / f64::from(self.pool.layout.reserved_records.max(1));
        unit_term.max(record_term) as f32
    }

    /// Replaces the sync's time budget ([`GpuWorldConfig::sync_budget_time`]), from the next
    /// sync on; `None` for none. A caller that steps a large first upload over several syncs
    /// sets one, and restores its own after.
    pub fn set_sync_budget_time(&mut self, budget: Option<std::time::Duration>) {
        self.cfg.sync_budget_time = budget;
    }

    /// The sync's time budget ([`GpuWorldConfig::sync_budget_time`]).
    pub fn sync_budget_time(&self) -> Option<std::time::Duration> {
        self.cfg.sync_budget_time
    }

    /// Replaces the clock the sync's time budget reads (wall time by default), for a test
    /// that advances it by a fixed step per read.
    pub fn set_sync_clock(&mut self, clock: SyncClock) {
        self.clock.read = clock;
    }

    /// Pulls the world's changes into the pending set, then uploads what the pending chunks
    /// need, nearest the focus first, until the byte budget or the time budget
    /// ([`GpuWorldConfig::sync_budget_time`]) is spent. Takes one chunk read lock at a time.
    ///
    /// Writes what fits the reservation, nearest first, and never part of a chunk (ADR-0013):
    /// the first chunk whose slots or record do not fit is deferred, and so is every later
    /// chunk except a demotion (a full chunk now LOD-only) that still fits. Deferred chunks
    /// stay pending with their changed bricks and their mirrored record, and are counted in
    /// `SyncStats::deferred_chunks`. A sync that defers chunks and uploads none fails with
    /// `PoolTooLarge` or `RecordsTooLarge`, writing nothing.
    ///
    /// Every write is a staging-belt copy recorded into `encoder` (ADR-0022), which the
    /// caller submits before anything reads the mirror: the frame's own encoder ahead of the
    /// march, or one of its own outside a frame. A sync whose encoder is
    /// never submitted keeps its belt chunks.
    pub fn sync(
        &mut self,
        world: &World,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<SyncStats, GpuWorldError> {
        profiling::scope!("mirror sync");
        self.stages.start();
        self.clock.start = (self.clock.read)(SyncPoint::Start);
        let allocs = self.up.belt.allocs;
        self.voxel_size = world.voxel_size();
        let result = self.sync_into(world, encoder);
        self.lap(Stage::Copy);
        {
            profiling::scope!("mirror sync: belt copies");
            self.up.belt.finish(encoder);
        }
        result.map(|mut st| {
            self.stages.stop(&mut st);
            st.belt_copies = self.up.belt.allocs - allocs;
            st
        })
    }

    /// Switches the sync's stage clock to `s`, returning the stage left ([`StageClock::lap`]).
    fn lap(&mut self, s: Stage) -> Stage {
        self.stages.lap(s)
    }

    fn sync_into(
        &mut self,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
    ) -> Result<SyncStats, GpuWorldError> {
        // Each stage's code runs inside a profiler scope named for the stage, so a profile's
        // scopes split the sync as the stage clock's laps do; a lap nested in another stage
        // (`size` inside `select`, `copy` and the lights inside `alloc`) is a scope nested in
        // the other's.
        let mut st = SyncStats::default();
        {
            profiling::scope!("mirror sync: select chunks");
            self.reconcile_window(world);
            {
                profiling::scope!("mirror sync: pull changes");
                self.pull_changes(world, &mut st);
            }
            self.prune_images();
        }
        self.lap(Stage::LightPlace);
        {
            profiling::scope!("mirror sync: place lights");
            self.flush_dropped_lights(enc);
        }
        self.lap(Stage::Select);
        let short = {
            profiling::scope!("mirror sync: select chunks");
            self.select(world, &mut st)
        };
        if self.window.selected.is_empty()
            && let Some(e) = short
        {
            // An empty sync: the nearest chunk does not fit and no demotion behind it does.
            return Err(e);
        }

        let mut short = short;
        self.lap(Stage::Alloc);
        let result = {
            profiling::scope!("mirror sync: allocate slots");
            self.upload(&mut short, enc, &mut st)
        };
        if result.is_ok() {
            // The far field after the near window's chunks (Plan 0033 brief 4a), timed in its
            // own stage (Plan 0151 Phase 3).
            self.lap(Stage::Far);
            self.sync_far(world, enc, &mut st);
        }
        if result.is_ok()
            && st.chunks == 0
            && let Some(e) = short
        {
            // The upload's check deferred every chosen chunk before writing any of it: an
            // empty sync. Queued table changes and the material rows wait for the next sync
            // that writes.
            return Err(e);
        }
        self.lap(Stage::Copy);
        {
            let mats = world.materials();
            if !self.mats.written || mats.len() as u64 > self.mats.rows {
                profiling::scope!("mirror sync: belt copies");
                let table = if !self.mats.written {
                    self.mats.rows_from.take()
                } else {
                    None
                };
                self.write_materials(table.as_ref().unwrap_or(&mats), enc, &mut st);
            }
        }
        self.lap(Stage::LightPlace);
        {
            profiling::scope!("mirror sync: place lights");
            self.place_lights(enc, &mut st);
        }
        self.lap(Stage::Copy);
        profiling::scope!("mirror sync: belt copies");
        // Staged runs are written even after a failed allocation: their records name them.
        self.flush_all_stages(enc, &mut st);
        self.flush_records(enc, &mut st);
        self.flush_table(enc, &mut st);
        st.column_tiles = self
            .columns
            .flush(&self.queue, self.window.min, self.window.size) as u64;
        if self.mats.has_liquid {
            let tint_tiles = match self.cfg.window {
                MirrorWindow::Fixed(_) if self.cfg.clip_window == 0 => {
                    [self.window.size[0].max(1), self.window.size[1].max(1)]
                }
                _ => {
                    // Cover the far-field clipmap (`256 x 256` chunks = 1.64 km at 10 cm voxels,
                    // 1.0 MiB `Rgba32Uint`) on streaming worlds while keeping small clip unit
                    // tests tight.
                    let side = if self.cfg.clip_window >= 4 {
                        256
                    } else {
                        let far_span = (far::clip_edge(&self.cfg) * 8).min(256);
                        self.window.size[0]
                            .max(self.window.size[1])
                            .max(far_span)
                            .min(256)
                    };
                    [side.max(1), side.max(1)]
                }
            };
            let tints = self
                .water_tints
                .get_or_insert_with(|| WaterTints::new(&self.device, tint_tiles));
            let tmin = [
                self.window.min[0] + self.window.size[0] / 2 - tints.tiles()[0] / 2,
                self.window.min[1] + self.window.size[1] / 2 - tints.tiles()[1] / 2,
            ];
            tints.sync(&self.queue, world, tmin);
        }

        st.pending_chunks = self.window.pending.len() as u64;
        st.light_free_ranges = self.lights.ranges.free_count() as u64;
        let l = &mut self.lights;
        l.churn.end_sync(l.syncs, &l.ranges, &mut st);
        self.up.bytes_written += st.bytes;
        result.map(|()| st)
    }

    /// Chunk XY columns uploaded since `since_seq` (or `None` on ring overflow), for incremental
    /// shallow-water bathymetry refresh without scanning the entire 512 x 512 ring on far uploads.
    pub(crate) fn chunk_xy_uploads_since(&self, since_seq: u64) -> (u64, Option<Vec<[i32; 2]>>) {
        self.up.chunk_xy_since(since_seq)
    }
}
