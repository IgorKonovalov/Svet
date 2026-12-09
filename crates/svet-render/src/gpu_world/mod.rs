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
//!                 voxel); the band prefix and the band slot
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
//! A mirror with the field surface on ([`GpuWorld::with_field_surface`],
//! [`GpuWorld::set_field_surface`], ADR-0041) gives every band brick of a full chunk (a brick
//! holding a voxel whose 27-count is neither 0 nor 27, [`crate::field::band_mask`]) a *band
//! slot*: one unit of its band mask (the opaque mask's layout), then `ceil(n / 64)` units of
//! its `n` band voxels' `u8` counts in band-index order (the band voxels before it in voxel
//! order), in a bin of exactly its size ([`SLOT_BINS`], [`band_bin_of`]). The brick's header
//! names it ([`HEADER_BAND_WORD`]) and holds its band prefix ([`HEADER_BAND_PREFIX_WORD`],
//! [`pack_prefix`] of its band mask); a uniform band brick gets a slot of class
//! [`CLASS_UNIFORM`] for that header, laid out as class 1. The CPU writes the mask and zeroed
//! counts and lists the slot for the field pass, which fills the counts on the GPU
//! ([`GpuWorld::update_field`], `field.wgsl`). A brick's band depends on the bricks around it,
//! across chunk faces: its upload takes it from the world, and each sync then places again the
//! band slots of the bricks of other chunks its writes reach (`fix_band`), the one way an
//! upload couples chunks. Band slots count in the live units, the pressure and `mirror_bytes`.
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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::PoisonError;

use svet_world::packed::{Packed, PackedClass};
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, MaterialId, MaterialTable, StreamEvents, VoxelCoord,
    World, layout::Brick, layout::CHUNK_BRICKS, layout::CHUNK_EDGE_BRICKS, layout::brick_of_slot,
    layout::brick_slot, lod::ChunkMips, lod::MIP_LEVELS,
};

use crate::field::FieldBindings;

mod alloc;
mod budget;
mod columns;
mod emitters;
pub(crate) mod far;
mod feed;
mod fit;
mod format;
mod image;
mod lights;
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
pub use self::far::{FarMeshing, FarUpload};
pub(crate) use self::far::{FarState, MeshPool};
pub use self::format::*;
pub(crate) use self::image::DEFAULT_IMAGE_CAP_BYTES;
pub(crate) use self::image::HeldImage;
use self::image::*;
pub use self::image::{ImageHook, ImageHookStats, Packing, slot_image_maker};
pub use self::lights::*;
use self::slot::*;
pub use self::stage::*;
pub(crate) use self::window::*;

/// Where a sync reads its clock ([`SyncClock`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncPoint {
    /// Once, at the sync's start.
    Start,
    /// After selection sized a pending chunk (one without a kept size).
    Sized,
    /// After a chunk's record was written.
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
/// is in exactly one of `select_us`, `size_us`, `pack_us`, `light_us`, `copy_us` and
/// `alloc_us`, so they sum to the sync's wall. `select_us`: the window's moves, the feed's pull
/// and the walk of the pending set; `size_us`: `need`, a chunk's solid masks, bands and slot
/// sizes, at selection and again as the upload's backstop; `pack_us`: the band repair's pass
/// over the bricks around this sync's writes (no time without the field's band slots);
/// `light_us`: `light_place_us` plus `light_note_us`; `copy_us`: the records' and table's runs
/// and the staging-belt copies; `alloc_us`: the upload's brick loop (each brick's slot words
/// packed, its slot and band slot allocated and staged, the emitter rescan set filled), the
/// chunk locks, the allocator's fit and frees, and each record's entries and table entry.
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
    /// Sizing chunks' solid masks, bands and slots, in microseconds.
    pub size_us: u64,
    /// The band repair's pass, in microseconds.
    pub pack_us: u64,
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
    /// slot, a uniform band brick's, and a `Full` brick's slot re-packed for a moved band.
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
    /// and the images dropped at their upload instead: the chunk edited since, the image
    /// packed under other material flags, the field surface on.
    pub images_used: u64,
    /// Images dropped at their upload because the chunk was edited since.
    pub images_edited: u64,
    /// Images dropped at their upload because they were packed under other material flags.
    pub images_other_flags: u64,
    /// Images dropped at their upload because the field surface is on.
    pub images_field: u64,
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
    /// Change feed entries one sync pulls at most, by default (ADR-0106).
    pub const DEFAULT_PULL_MAX: usize = 2048;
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
        }
    }
}

/// The mirror: a composition of its parts, each owning its own state.
pub struct GpuWorld {
    pub(crate) device: wgpu::Device,
    cfg: GpuWorldConfig,
    /// The queue the mirror was built with (ADR-0105): the field pass's uniform and work
    /// list, the material rewrite and the column flush write through it.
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
    field: FieldState,
    columns: ColumnMap,
    images: Images,
    feed: feed::FeedReader,
    /// The far field placed by [`GpuWorld::upload_far`].
    far: Option<FarState>,
    /// The clip levels' column tiles ([`GpuWorld::level_columns`]).
    level_columns: wgpu::Texture,
    /// The clip levels' sun term ([`GpuWorld::level_terms`]).
    level_terms: wgpu::Texture,
    /// The clip levels' prefiltered store and its two mips over level 3
    /// ([`GpuWorld::level_store`]).
    level_store: [wgpu::Texture; 2],
    /// The sun term's stale set (ADR-0112): the column flush and the far field's placement
    /// record their writes, the frame's sun term pass takes its due tiles.
    sun: std::sync::Mutex<sun_term::SunTerms>,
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
        let clip_entries = if cfg.clip_window > 0 {
            3 * (far::clip_edge(&cfg) as usize).pow(3)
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
            field: FieldState::default(),
            columns: ColumnMap::new(device, window_size),
            images: Images::default(),
            feed: Default::default(),
            far: None,
            level_columns: columns::level_texture(device, 0),
            level_terms: columns::level_term_texture(device, 0),
            level_store: columns::level_store_textures(device, 0),
            sun: std::sync::Mutex::new(sun_term::SunTerms::new(
                [window_size[0].max(1), window_size[1].max(1)],
                if cfg_clip_window > 0 {
                    cfg_clip_edge
                } else {
                    0
                },
            )),
        }
    }

    /// Turns the field surface's band slots on or off (ADR-0041): on, every band brick of a
    /// full chunk carries a band slot, which the field pass ([`GpuWorld::update_field`])
    /// fills. Every chunk mirrored full is dropped and queued again, so
    /// the next syncs write it whole in the new layout.
    pub fn set_field_surface(&mut self, on: bool) {
        if on == self.field.band.is_some() {
            return;
        }
        let full: Vec<ChunkCoord> = self
            .recs
            .mirrored
            .iter()
            .filter(|(_, m)| !m.lod)
            .map(|(&c, _)| c)
            .collect();
        for &c in &full {
            self.drop_record(c);
        }
        self.field.chunks.clear();
        self.field.bricks.clear();
        self.field.shells.clear();
        // The band's slots are part of a chunk's size.
        self.window.sizes.clear();
        self.field.band = on.then(|| Band {
            pass: crate::field::FieldPass::new(&self.device),
            slots: HashMap::new(),
            items: HashMap::new(),
            fresh: HashMap::new(),
            retry: HashSet::new(),
        });
        for c in full {
            self.enqueue(c);
        }
    }

    /// Whether band bricks carry band slots.
    pub fn field_surface(&self) -> bool {
        self.field.band.is_some()
    }

    /// Whether the table the mirror holds has a crisp row that is not translucent
    /// ([`svet_world::MaterialTable::is_crisp`]): one the field surface draws as cubes. False
    /// before the first sync writes the rows.
    pub(crate) fn crisp_rows(&self) -> bool {
        self.mats.crisp
    }

    /// Band slots held, one per band brick of the chunks mirrored full; 0 without the field.
    pub fn band_bricks(&self) -> u64 {
        self.field.band.as_ref().map_or(0, |b| {
            b.slots
                .values()
                .map(|s| s.iter().filter(|&&u| u != ABSENT).count() as u64)
                .sum()
        })
    }

    /// Bytes of the band slots held (each slot's whole bin) and of the slots of uniform band
    /// bricks ([`CLASS_UNIFORM`]); 0 without the field.
    pub fn band_bytes(&self) -> u64 {
        let Some(b) = &self.field.band else {
            return 0;
        };
        let mut n = 0u64;
        for (c, slots) in &b.slots {
            let rec = self.recs.mirrored.get(c).map(|m| m.record);
            for (i, &u) in slots.iter().enumerate() {
                if u == ABSENT {
                    continue;
                }
                n += u64::from(
                    SLOT_BINS[crate::debug::bin_of_unit(self, u).expect("a live band slot")],
                );
                let e = rec.map_or(0, |r| {
                    self.recs.entries[r as usize * RECORD_WORDS + ENTRY_WORD + i]
                });
                if e & FULL_BIT != 0 && e >> CLASS_SHIFT & CLASS_MASK == CLASS_UNIFORM {
                    n += u64::from(
                        SLOT_BINS[crate::debug::bin_of_unit(self, e & UNIT_MASK).expect("live")],
                    );
                }
            }
        }
        n * UNIT_BYTES
    }

    /// Band slots waiting for the field pass at the next `update_field`.
    pub(crate) fn field_items(&self) -> usize {
        self.field.band.as_ref().map_or(0, |b| b.items.len())
    }

    /// A mirror under `cfg` with the field surface's band slots on
    /// ([`GpuWorld::set_field_surface`]).
    pub fn with_field_surface(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cfg: GpuWorldConfig,
    ) -> Self {
        let mut m = Self::with_config(device, queue, cfg);
        m.set_field_surface(true);
        m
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
        self.window.focus = v.chunk();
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
    /// maxima. One texel a layer until [`GpuWorld::upload_far`] places the far field.
    pub(crate) fn level_columns(&self) -> &wgpu::Texture {
        &self.level_columns
    }

    /// The near sun term (ADR-0112): an `r32uint` texture of the column map's mip 0's size and
    /// addressing, a texel a map cell (`far_sun.wgsl` documents the bits; 0 not computed).
    pub(crate) fn near_term(&self) -> &wgpu::Texture {
        self.columns.term()
    }

    /// The clip levels' sun term (ADR-0112): an `r32uint` array texture of three layers, level
    /// `k`'s in layer `k - 1`, of [`GpuWorld::level_columns`]' mip 0's size and addressing. One
    /// texel a layer until [`GpuWorld::upload_far`] places the far field.
    pub(crate) fn level_terms(&self) -> &wgpu::Texture {
        &self.level_terms
    }

    /// The prefiltered store (ADR-0112; `sun_term.wgsl` documents the bits, 0 not computed):
    /// the near map's (`rgba32uint`, the near term's size and addressing), the clip levels'
    /// (three layers as [`GpuWorld::level_terms`]) and the two mips over level 3 (a texture of
    /// two mips, half the levels' size).
    pub(crate) fn sun_store(&self) -> [&wgpu::Texture; 3] {
        [
            self.columns.store(),
            &self.level_store[0],
            &self.level_store[1],
        ]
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

    /// Slots currently holding a `Full` brick or a band, over every bin.
    pub fn live_bricks(&self) -> u32 {
        self.pool.bins.iter().map(|b| b.live).sum()
    }

    /// Units of the slots currently holding a `Full` brick or a band: each slot's whole bin.
    pub fn live_units(&self) -> u64 {
        self.pool
            .bins
            .iter()
            .zip(SLOT_BINS)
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
            .map(|(k, b)| b.available(k) * u64::from(SLOT_BINS[k]))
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
            units: SLOT_BINS[k],
            live: self.pool.bins[k].live,
            spare: self.pool.bins[k].available(k),
            pages: self
                .pool
                .page_bin
                .iter()
                .filter(|b| **b == Some(k as u8))
                .count() as u32,
        })
    }

    /// Pages ever handed out from the reservation, free ones included: the pool's high-water
    /// mark in pages.
    pub fn pages_issued(&self) -> u32 {
        self.pool.next_page
    }

    /// Pages handed out whose live slots fell to zero, ascending: free for any bin.
    pub fn free_pages(&self) -> Vec<u32> {
        self.pool.free_pages.iter().copied().collect()
    }

    /// The staging belt's chunks, active, closed, in flight and free, each
    /// [`BELT_CHUNK_BYTES`] (or one run's size, past it): host memory held mapped for the
    /// mirror's uploads.
    pub fn belt_chunks(&self) -> usize {
        self.up.belt.chunks.len()
    }

    /// Times a sync left the belt holding more than [`BELT_KEEP_CHUNKS`] chunks and replaced
    /// it.
    pub fn belt_trims(&self) -> u64 {
        self.up.belt.trims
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

    /// Records into `encoder` the field pass over the band slots `sync` placed since the last
    /// call (`GpuWorld::field_items`), and empties that list. Returns the slots filled; 0
    /// records nothing, and so does a mirror without the field. The pass reads the pool,
    /// records, table and material rows as earlier submissions and the `sync` copies recorded
    /// ahead of it in `encoder` leave them.
    pub fn update_field(&mut self, encoder: &mut wgpu::CommandEncoder) -> usize {
        self.update_field_timed(encoder, None)
    }

    /// [`GpuWorld::update_field`], writing the pass's start and end timestamps when
    /// `timestamps` is given and the work list is not empty.
    pub fn update_field_timed(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) -> usize {
        let n = self.field_items();
        let e = ChunkExtent::new(
            self.window.min,
            [0, 1, 2].map(|k| self.window.min[k] + self.window.size[k]),
        );
        let b = FieldBindings {
            shards: [0, 1, 2, 3].map(|k| &self.up.shards[k]),
            records: &self.up.records,
            table: &self.up.table,
            materials: &self.up.materials,
            window: (e.min.0, e.size()),
            units_per_shard: self.pool.layout.units_per_shard,
        };
        if let Some(band) = &mut self.field.band {
            let mut items: Vec<crate::field::FieldItem> = band
                .items
                .drain()
                .map(|(unit, origin)| crate::field::FieldItem { unit, origin })
                .collect();
            items.sort_unstable_by_key(|it| it.unit);
            band.pass
                .encode(&self.device, &self.queue, encoder, &b, &items, timestamps);
        }
        n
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
    /// field pass and the march, or one of its own outside a frame. A sync whose encoder is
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
            self.reconcile_window();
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

        if !self.mats.written {
            // The flags are read while staging slots; the rows are written below, once a sync
            // writes anything.
            profiling::scope!("mirror sync: select chunks");
            self.mats.read(world.materials());
        }
        let mut short = short;
        self.lap(Stage::Alloc);
        let mut result = {
            profiling::scope!("mirror sync: allocate slots");
            self.upload(world, &mut short, enc, &mut st)
        };
        if result.is_ok() {
            self.lap(Stage::Pack);
            profiling::scope!("mirror sync: pack bands");
            result = self.fix_band(world, enc, &mut st);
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
        if !self.mats.written {
            profiling::scope!("mirror sync: belt copies");
            let table = self.mats.rows_from.take();
            self.write_materials(table.as_ref().unwrap_or(world.materials()), enc, &mut st);
            self.mats.written = true;
        }
        self.lap(Stage::LightPlace);
        {
            profiling::scope!("mirror sync: place lights");
            self.place_lights(enc, &mut st);
        }
        self.lap(Stage::Copy);
        profiling::scope!("mirror sync: belt copies");
        // Staged runs are written even after a failed allocation: their records name them.
        for k in 0..BIN_COUNT {
            self.flush_stage(k, enc, &mut st);
        }
        self.flush_records(enc, &mut st);
        self.flush_table(enc, &mut st);
        let sun = self
            .sun
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.column_tiles =
            self.columns
                .flush(&self.queue, self.window.min, self.window.size, sun) as u64;

        st.pending_chunks = self.window.pending.len() as u64;
        st.light_free_ranges = self.lights.ranges.free_count() as u64;
        let l = &mut self.lights;
        l.churn.end_sync(l.syncs, &l.ranges, &mut st);
        self.up.bytes_written += st.bytes;
        result.map(|()| st)
    }
}
