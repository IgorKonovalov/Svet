//! The chunk store and the world built on it.
//!
//! Access model (ADR-0002, ADR-0003): a map from `ChunkCoord` to `Arc<RwLock<Chunk>>`, itself
//! behind a `RwLock` written only on insert and remove. An edit holds the map's read lock for
//! its whole run and takes one chunk write lock at a time in ascending coordinate order, so
//! no chunk can be inserted or removed between its residency check and its last write.
//! Readers take short per-chunk read locks; a walk that reads many voxels (a raycast, a
//! collapse scan, a grid update) holds the map's read lock for its run and keeps the read lock
//! of the chunk it is in until it steps into another ([`ChunkReader`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipChunk, ClipCoord};
use crate::coarse::CellCoord;
use crate::coords::{ChunkCoord, ChunkExtent, VoxelCoord};
use crate::hash::ChunkBuildHasher;
use crate::limits::WorldLimits;
use crate::material::{MAX_MATERIALS, Material, MaterialId, MaterialTable, WorldScale};
use crate::mips::ChunkMips;
use crate::packed::PackedStats;
use crate::source::WorldSource;

mod feed;

pub(crate) use feed::ChangeFeed;
pub use feed::{Bricks, Change, ChangeCursor, Changes, ChunkState, FeedCaps, FeedStats};

/// Emits one item `pub` under the feature `test-support` and `pub(crate)` without it: the
/// store's writers, which only the streamer and the edit ops call, and which tests that build a
/// world by hand reach through the feature.
macro_rules! test_support_pub {
    ($(#[$m:meta])* $kw:ident $($rest:tt)*) => {
        #[cfg(feature = "test-support")]
        $(#[$m])*
        pub $kw $($rest)*
        #[cfg(not(feature = "test-support"))]
        $(#[$m])*
        pub(crate) $kw $($rest)*
    };
}

/// Read guard that survives a poisoned lock. A chunk is structurally valid at every point an
/// edit can panic (bricks are replaced whole), so a panic elsewhere does not make it unsafe
/// to read.
pub(crate) fn read<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(PoisonError::into_inner)
}

/// Write guard that survives a poisoned lock; see [`read`].
pub(crate) fn write<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(PoisonError::into_inner)
}

/// Read-only handle to a resident [`Chunk`] returned by [`ChunkStore::get`] (ADR-0152).
///
/// Clones share the underlying chunk allocation without exposing `.write()` outside
/// `svet-world`, so `&World` callers can cache handles across frames without bypassing
/// [`WorldWriter`](crate::WorldWriter).
///
/// ```compile_fail
/// use svet_world::*;
///
/// fn bypass(world: &World) {
///     let chunk = world.store().get(ChunkCoord([0, 0, 0])).unwrap();
///     let _guard = chunk.write();
/// }
/// ```
#[derive(Clone, Debug)]
pub struct ChunkHandle(pub(crate) Arc<RwLock<Chunk>>);

impl ChunkHandle {
    /// Shared read guard over the chunk, recovering if another thread panicked.
    pub fn read(&self) -> RwLockReadGuard<'_, Chunk> {
        read(&self.0)
    }

    /// Whether `self` and `other` point to the same underlying chunk allocation.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Strong reference count of the underlying `Arc` (`1` once evicted and held nowhere else).
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "in-crate write path paired with ChunkHandle::read (ADR-0152); exercised in store::tests"
        )
    )]
    pub(crate) fn write(&self) -> RwLockWriteGuard<'_, Chunk> {
        write(&self.0)
    }

    /// Acquires an untracked write guard bypassing [`WorldWriter`](crate::WorldWriter) and
    /// [`ChangeFeed`], strictly for fault-injection tests (`feature = "test-support"`).
    ///
    #[cfg_attr(not(feature = "test-support"), doc = "```compile_fail")]
    #[cfg_attr(feature = "test-support", doc = "```")]
    /// use svet_world::{ChunkCoord, World};
    ///
    /// fn plant(world: &World) {
    ///     if let Some(chunk) = world.store().get(ChunkCoord([0, 0, 0])) {
    ///         let _guard = chunk.write_untracked();
    ///     }
    /// }
    /// ```
    #[cfg(feature = "test-support")]
    pub fn write_untracked(&self) -> RwLockWriteGuard<'_, Chunk> {
        write(&self.0)
    }
}

/// Resident chunks, keyed by coordinate, and the change feed ([`World::changes`], ADR-0106):
/// every insert, removal and edit moves the chunk's entry, and each reader follows the entries
/// by a cursor of its own.
///
/// The store's writers are the crate's own: only the edit ops and the streamer write a world.
/// Without the feature `test-support`, a caller cannot insert a chunk. The block below is a
/// `compile_fail` test in a build without the feature (`cargo test --doc -p svet-world`), and
/// a test that the same lines compile in one where another package's dev-dependency turns the
/// feature on (a workspace-wide doctest run).
///
#[cfg_attr(not(feature = "test-support"), doc = "```compile_fail")]
#[cfg_attr(feature = "test-support", doc = "```")]
/// use svet_world::{AIR, ChunkCoord, World, layout::Chunk};
///
/// fn write(world: &World) {
///     world.store().insert(ChunkCoord([0, 0, 0]), Chunk::uniform(AIR));
/// }
/// ```
#[derive(Default, Debug)]
pub struct ChunkStore {
    pub(crate) chunks: RwLock<ChunkMap>,
    /// The stamps' parts not yet written (ADR-0066): taken after the map's lock, by a stamp
    /// under its read lock and by an insert under its write lock, so no chunk can be inserted
    /// between a stamp finding it missing and the stamp keeping its placement.
    pub(crate) pending: Mutex<crate::stamp::Pending>,
    /// [`World::scans`]: calls of [`ChunkStore::coords`] and [`World::lod_coords`].
    scans: AtomicU64,
    /// The change index and the edit ring ([`World::changes`]).
    pub(crate) feed: ChangeFeed,
}

impl ChunkStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    test_support_pub! {
        /// Inserts or replaces the chunk at `coord`, read whole by the change feed's readers.
        fn insert(&self, coord: ChunkCoord, chunk: Chunk) {
            self.write_lock()
                .insert(coord, Arc::new(RwLock::new(chunk)));
        }
    }

    test_support_pub! {
        /// Removes the chunk at `coord` and hands it back.
        #[cfg_attr(
            not(any(test, feature = "test-support")),
            expect(dead_code, reason = "the streamer removes through `write_lock`; tests call it")
        )]
        fn remove(&self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
            self.write_lock().remove(coord)
        }
    }

    test_support_pub! {
        /// The map's write lock, for a batch of inserts and removals under one acquisition. While
        /// the guard lives, edits wait (they hold the read lock for their whole run).
        fn write_lock(&self) -> StoreWriteGuard<'_> {
            StoreWriteGuard {
                map: write(&self.chunks),
                feed: &self.feed,
            }
        }
    }

    /// An op changed `bricks` of resident chunk `coord`: the change index and the edit ring.
    pub(crate) fn note_edit(&self, coord: ChunkCoord, bricks: [u64; 8]) {
        self.feed.edited(coord, bricks);
    }

    /// Notes a pending-placement mutation in the lock-free change generation counter.
    pub(crate) fn note_pending_write(&self) {
        self.feed.bump_external();
    }

    /// Lock-free monotonic counter incremented on every residency change, chunk edit, and
    /// pending-placement write.
    pub fn change_generation(&self) -> u64 {
        self.feed.generation()
    }

    /// Read-only handle to the chunk at `coord`, if resident (ADR-0152).
    pub fn get(&self, coord: ChunkCoord) -> Option<ChunkHandle> {
        read(&self.chunks).get(&coord).cloned().map(ChunkHandle)
    }

    /// Whether chunk `coord` is resident.
    pub fn contains(&self, coord: ChunkCoord) -> bool {
        read(&self.chunks).contains_key(&coord)
    }

    /// Resident chunks.
    pub fn len(&self) -> usize {
        read(&self.chunks).len()
    }

    /// Whether no chunk is resident.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Resident coordinates in ascending order. A walk of the whole store: each call counts
    /// one in [`World::scans`].
    pub fn coords(&self) -> Vec<ChunkCoord> {
        self.scans.fetch_add(1, Ordering::Relaxed);
        let mut v: Vec<_> = read(&self.chunks).keys().copied().collect();
        v.sort_unstable();
        v
    }

    /// Stamps whose box meets a chunk not yet written (ADR-0066): each is applied to such a
    /// chunk when the streamer inserts it, and dropped once every chunk it meets has been
    /// written.
    pub fn pending_placements(&self) -> usize {
        lock(&self.pending).list.len()
    }

    /// Chunks a pending placement has been written into as the streamer inserted them, over the
    /// store's life: one per placement and chunk.
    pub fn placement_writes(&self) -> u64 {
        lock(&self.pending).writes
    }
}

/// The store's map from coordinate to chunk. The world's maps and sets take
/// [`ChunkHasher`](crate::hash::ChunkHasher), whose iteration order is the same on every run.
pub(crate) type ChunkMap = HashMap<ChunkCoord, Arc<RwLock<Chunk>>, ChunkBuildHasher>;

#[cfg(test)]
thread_local! {
    /// Map lookups [`ChunkReader`] has made on this thread.
    pub(crate) static READER_LOOKUPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Chunk reads over a held store map, with the current chunk's read lock kept between reads:
/// a run of reads in one chunk costs one map lookup and one lock.
pub(crate) struct ChunkReader<'m> {
    map: &'m ChunkMap,
    cur: Option<(ChunkCoord, RwLockReadGuard<'m, Chunk>)>,
}

impl<'m> ChunkReader<'m> {
    pub(crate) fn new(map: &'m ChunkMap) -> Self {
        Self { map, cur: None }
    }

    /// The chunk at `coord`, or `None` when it is not resident.
    ///
    /// The hit (the current chunk again) is one compare and stays inline in a caller's scan
    /// loop; the miss (a map lookup and a lock) is the out-of-line [`ChunkReader::load`].
    /// Inlined whole into the collapse ops' gap scan, the miss path cost that loop about 2 ms
    /// of 8 on the 4096-cell cube drop bench.
    #[inline]
    pub(crate) fn chunk(&mut self, coord: ChunkCoord) -> Option<&Chunk> {
        if self.cur.as_ref().is_none_or(|(k, _)| *k != coord) {
            self.load(coord);
        }
        self.cur.as_ref().map(|(_, guard)| &**guard)
    }

    /// Replaces the held chunk with the one at `coord`, or with none when it is not resident.
    #[cold]
    #[inline(never)]
    fn load(&mut self, coord: ChunkCoord) {
        self.cur = None;
        #[cfg(test)]
        READER_LOOKUPS.with(|n| n.set(n.get() + 1));
        if let Some(lock) = self.map.get(&coord) {
            self.cur = Some((coord, read(lock)));
        }
    }

    /// The brick of cell `c`, or its chunk's coordinate when that is not resident.
    pub(crate) fn brick(&mut self, c: CellCoord) -> Result<&Brick, ChunkCoord> {
        let (chunk, slot) = c.split();
        Ok(self.chunk(chunk).ok_or(chunk)?.brick(slot))
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

test_support_pub! {
    /// The store map under its write lock; see [`ChunkStore::write_lock`].
    struct StoreWriteGuard<'a> {
        map: RwLockWriteGuard<'a, ChunkMap>,
        feed: &'a ChangeFeed,
    }
}

impl StoreWriteGuard<'_> {
    /// Inserts or replaces the chunk at `coord` and moves its change index entry to `Full`,
    /// read whole.
    pub fn insert(&mut self, coord: ChunkCoord, chunk: Arc<RwLock<Chunk>>) {
        self.map.insert(coord, chunk);
        self.feed.resident(coord, ChunkState::Full);
    }

    /// Removes the chunk at `coord` and moves its change index entry to `Gone`.
    pub fn remove(&mut self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        let chunk = self.take(coord);
        if chunk.is_some() {
            self.feed.gone(coord);
        }
        chunk
    }

    /// Takes the chunk at `coord` out of the map for a demotion: its change index entry stays
    /// `Full` until its mips arrive (`Lod`) or the streamer drops it (`Gone`), so a reader keeps
    /// the full chunk it holds meanwhile.
    pub(crate) fn take(&mut self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        let removed = self.map.remove(&coord);
        if removed.is_some() {
            self.feed.bump_external();
        }
        removed
    }

    /// Whether the map holds chunk `coord`.
    #[cfg_attr(
        not(feature = "test-support"),
        expect(
            dead_code,
            reason = "no writer in this crate reads through the guard; tests do"
        )
    )]
    pub fn contains(&self, coord: ChunkCoord) -> bool {
        self.map.contains_key(&coord)
    }

    /// The chunk at `coord`, if the map holds it.
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        expect(
            dead_code,
            reason = "no writer in this crate reads through the guard; tests do"
        )
    )]
    pub fn get(&self, coord: ChunkCoord) -> Option<Arc<RwLock<Chunk>>> {
        self.map.get(&coord).cloned()
    }
}

/// Brick counts over the resident world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WorldStats {
    /// Resident chunks.
    pub chunks: usize,
    /// Bricks of one material.
    pub uniform_bricks: usize,
    /// Bricks of more than one material.
    pub full_bricks: usize,
}

/// Default neutral four-corner water tint (`[[255; 4]; 4]`, ADR-0029).
const NEUTRAL_WATER_TINT: [[u8; 4]; 4] = [[255; 4]; 4];

/// Pure water-tint provider held by [`World`]: non-default entries collected at
/// [`World::generate`] (zero entries on default/dry sources), or a live evaluator attached by
/// [`crate::Streamer`] for unbounded streaming worlds.
pub(crate) type WaterTintFn = Arc<dyn Fn([i32; 2]) -> [[u8; 4]; 4] + Send + Sync>;

/// Pure integer single-column macro surface provider attached by [`crate::Streamer`] (ADR-0142).
pub(crate) type MacroSurfaceFn =
    Arc<dyn Fn([i32; 2], i32) -> Option<crate::MacroSurface> + Send + Sync>;

struct MacroSurfaceStore(Option<MacroSurfaceFn>);

impl std::fmt::Debug for MacroSurfaceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Live(..)" } else { "None" })
    }
}

enum WaterTintStore {
    Table(HashMap<[i32; 2], [[u8; 4]; 4]>),
    Live(WaterTintFn),
}

impl std::fmt::Debug for WaterTintStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Table(map) => f.debug_tuple("Table").field(&map.len()).finish(),
            Self::Live(_) => f.write_str("Live(..)"),
        }
    }
}

/// A world of resident chunks. [`World::generate`] makes a bounded one, every chunk of an
/// extent generated up front and resident for good; [`World::new`] makes an empty, unbounded
/// one that a [`crate::Streamer`] fills and empties around focus points.
///
/// Besides the full chunks of the store, a world holds the mips of its LOD-only chunks
/// (ADR-0003). Edits, queries and raycasts see only the store, so to them a LOD-only chunk is
/// not resident; the GPU mirror draws it from its mips. It also holds the far field's resident
/// clip chunks (ADR-0028), which edits, queries and raycasts do not see either.
#[derive(Debug)]
pub struct World {
    pub(crate) store: ChunkStore,
    lods: RwLock<HashMap<ChunkCoord, Arc<ChunkMips>, ChunkBuildHasher>>,
    clips: RwLock<HashMap<ClipCoord, Arc<ClipChunk>, ChunkBuildHasher>>,
    extent: ChunkExtent,
    pub(crate) materials: RwLock<MaterialTable>,
    /// Rows the world started with, so [`World::appended_materials`] returns runtime rows only.
    initial_materials: usize,
    /// [`World::packed_stats`]: class changes, entry removals and renames, in that order.
    packed: [AtomicU64; 3],
    limits: WorldLimits,
    /// [`World::voxel_size`].
    pub(crate) scale: WorldScale,
    /// Pure 4-corner water tint provider (`WorldSource::water_tint`, ADR-0029).
    water_tints: RwLock<WaterTintStore>,
    /// Bumped whenever [`World::set_water_tint_source`] attaches a live source.
    water_tint_epoch: AtomicU64,
    /// Pure integer single-column macro surface provider (`WorldSource::macro_surface`, ADR-0142).
    macro_surface: RwLock<MacroSurfaceStore>,
    /// Bumped whenever a live [`WorldSource::macro_surface`] provider is attached.
    macro_surface_epoch: AtomicU64,
}

impl World {
    /// What the planar edit kernel has done to this world's bricks since it was made: summed
    /// over every edit, read with relaxed ordering. A count of work, not a result.
    pub fn packed_stats(&self) -> PackedStats {
        let [c, e, r] = &self.packed;
        PackedStats {
            class_changes: c.load(Ordering::Relaxed),
            entries_removed: e.load(Ordering::Relaxed),
            renames: r.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn add_packed_stats(&self, st: &PackedStats) {
        let [c, e, r] = &self.packed;
        c.fetch_add(st.class_changes, Ordering::Relaxed);
        e.fetch_add(st.entries_removed, Ordering::Relaxed);
        r.fetch_add(st.renames, Ordering::Relaxed);
    }

    /// An empty, unbounded world. Its [`World::extent`] is empty.
    pub fn new(table: &MaterialTable) -> Self {
        Self {
            store: ChunkStore::new(),
            lods: RwLock::default(),
            clips: RwLock::default(),
            extent: ChunkExtent::new([0, 0, 0], [0, 0, 0]),
            initial_materials: table.len(),
            materials: RwLock::new(table.clone()),
            packed: Default::default(),
            limits: WorldLimits::DEFAULT,
            scale: WorldScale::DEFAULT,
            water_tints: RwLock::new(WaterTintStore::Table(HashMap::new())),
            water_tint_epoch: AtomicU64::new(0),
            macro_surface: RwLock::new(MacroSurfaceStore(None)),
            macro_surface_epoch: AtomicU64::new(0),
        }
    }

    /// Generates every chunk of `extent` from `source`, in parallel over chunks with one
    /// thread per available core. The result does not depend on the thread count.
    pub fn generate<S: WorldSource + Sync>(
        extent: ChunkExtent,
        source: &S,
        table: &MaterialTable,
    ) -> Self {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        Self::generate_with_threads(extent, source, table, threads)
    }

    /// [`World::generate`] on exactly `threads` threads (at least one).
    pub fn generate_with_threads<S: WorldSource + Sync>(
        extent: ChunkExtent,
        source: &S,
        table: &MaterialTable,
        threads: usize,
    ) -> Self {
        let coords = extent.coords();
        let threads = threads.clamp(1, coords.len().max(1));
        let store = ChunkStore::new();
        // Each thread generates disjoint chunks into the store; no chunk's voxels read another's.
        // determinism: results independent of thread order, asserted by
        // tests/cpu/edits.rs::results_do_not_depend_on_generation_thread_count
        std::thread::scope(|s| {
            let workers: Vec<_> = (0..threads)
                .map(|t| {
                    let coords = &coords;
                    // Named so a profiler or a debugger reads it (the OS copies the spawner's
                    // name to an unnamed thread).
                    // determinism: results independent of thread order, asserted by
                    // tests/cpu/edits.rs::results_do_not_depend_on_generation_thread_count
                    std::thread::Builder::new()
                        .name(format!("world gen {t}"))
                        .spawn_scoped(s, move || {
                            coords
                                .iter()
                                .skip(t)
                                .step_by(threads)
                                .map(|&c| {
                                    let mut chunk = Chunk::default();
                                    source.chunk(c, &mut chunk);
                                    (c, chunk)
                                })
                                .collect::<Vec<_>>()
                        })
                        .expect("the OS starts a thread")
                })
                .collect();
            for w in workers {
                // A panicking source is a bug in the source; re-raise it on the caller.
                let chunks = w.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
                for (c, chunk) in chunks {
                    store.insert(c, chunk);
                }
            }
        });
        let mut tints = HashMap::new();
        for cy in extent.min.0[1]..extent.max.0[1] {
            for cx in extent.min.0[0]..extent.max.0[0] {
                let t = source.water_tint([cx, cy]);
                if t != NEUTRAL_WATER_TINT {
                    tints.insert([cx, cy], t);
                }
            }
        }
        Self {
            store,
            lods: RwLock::default(),
            clips: RwLock::default(),
            extent,
            initial_materials: table.len(),
            materials: RwLock::new(table.clone()),
            packed: Default::default(),
            limits: WorldLimits::DEFAULT,
            scale: WorldScale::DEFAULT,
            water_tints: RwLock::new(WaterTintStore::Table(tints)),
            water_tint_epoch: AtomicU64::new(0),
            macro_surface: RwLock::new(MacroSurfaceStore(None)),
            macro_surface_epoch: AtomicU64::new(0),
        }
    }

    /// Four-corner water tint (`[c00, c10, c01, c11]`, each `[r, g, b, clarity]` in `0..=255`)
    /// for chunk column `chunk_xy` (ADR-0029); defaults to neutral `[[255; 4]; 4]`.
    pub fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        match &*read(&self.water_tints) {
            WaterTintStore::Table(map) => map.get(&chunk_xy).copied().unwrap_or(NEUTRAL_WATER_TINT),
            WaterTintStore::Live(f) => f(chunk_xy),
        }
    }

    /// Monotonic epoch incremented when a live [`WorldSource::water_tint`] provider is attached
    /// by [`crate::Streamer`], so the GPU mirror refreshes cached columns.
    pub fn water_tint_epoch(&self) -> u64 {
        self.water_tint_epoch.load(Ordering::Acquire)
    }

    /// Attaches a live [`WorldSource::water_tint`] evaluator once when streaming into an
    /// unbounded world.
    pub(crate) fn ensure_water_tint_source(&self, f: &WaterTintFn) {
        if matches!(&*read(&self.water_tints), WaterTintStore::Live(_)) {
            return;
        }
        let mut guard = write(&self.water_tints);
        if !matches!(&*guard, WaterTintStore::Live(_)) {
            *guard = WaterTintStore::Live(Arc::clone(f));
            self.water_tint_epoch.fetch_add(1, Ordering::Release);
        }
    }

    /// Evaluates the attached [`WorldSource::macro_surface`] provider at column `xy` for ring
    /// cell width `cell_voxels`, returning `None` when none is attached or the source returns
    /// `None` (`ADR-0142`, `Plan 0202`).
    pub fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<crate::MacroSurface> {
        let f = self.macro_surface_fn()?;
        f(xy, cell_voxels)
    }

    /// Snapshots the attached [`WorldSource::macro_surface`] provider as an owned closure,
    /// releasing the internal lock before any column evaluation (`ADR-0142`, `Plan 0202`).
    pub fn macro_surface_sampler(
        &self,
    ) -> Option<impl Fn([i32; 2], i32) -> Option<crate::MacroSurface> + Send + Sync + 'static> {
        let f = self.macro_surface_fn()?;
        Some(move |xy, cell| f(xy, cell))
    }

    fn macro_surface_fn(&self) -> Option<MacroSurfaceFn> {
        read(&self.macro_surface).0.as_ref().map(Arc::clone)
    }

    /// Monotonic epoch incremented when a live [`WorldSource::macro_surface`] provider is
    /// attached by [`crate::Streamer`].
    pub fn macro_surface_epoch(&self) -> u64 {
        self.macro_surface_epoch.load(Ordering::Acquire)
    }

    /// Attaches a live [`WorldSource::macro_surface`] evaluator once when streaming into an
    /// unbounded world.
    pub(crate) fn ensure_macro_surface_source(&self, f: &MacroSurfaceFn) {
        if read(&self.macro_surface).0.is_some() {
            return;
        }
        let mut guard = write(&self.macro_surface);
        if guard.0.is_none() {
            guard.0 = Some(Arc::clone(f));
            self.macro_surface_epoch.fetch_add(1, Ordering::Release);
        }
    }

    /// Attaches `source`'s [`crate::WorldSource::macro_surface`] evaluator directly to this
    /// world (for callers and tests that do not drive the world through [`crate::Streamer`]).
    pub fn with_macro_surface_source<S: crate::WorldSource + Send + Sync + 'static>(
        self,
        source: Arc<S>,
    ) -> Self {
        let f: MacroSurfaceFn = Arc::new(move |xy, cell| source.macro_surface(xy, cell));
        self.ensure_macro_surface_source(&f);
        self
    }

    /// The range of parameters this world's edits, rays, box queries and region ops accept;
    /// [`WorldLimits::DEFAULT`] unless set by [`World::with_limits`].
    pub fn limits(&self) -> WorldLimits {
        self.limits
    }

    /// This world with `limits` in place of its own. Two worlds kept in step (a server's and
    /// an owned client's) must hold the same limits, or they refuse different ops.
    pub fn with_limits(mut self, limits: WorldLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The extent generated up front; empty for a world made by [`World::new`].
    pub fn extent(&self) -> ChunkExtent {
        self.extent
    }

    /// The world's material table, append-only after creation (ADR-0125): existing rows
    /// `0..len` never change, and only [`WorldWriter::append_materials`](crate::WorldWriter::append_materials)
    /// can append new rows up to [`MAX_MATERIALS`](crate::MAX_MATERIALS).
    ///
    /// ```compile_fail
    /// use svet_world::*;
    /// let world = World::generate(
    ///     ChunkExtent::new([0, 0, 0], [1, 1, 1]),
    ///     &UniformSource(AIR),
    ///     &MaterialTable::new(),
    /// );
    /// world.materials().push(Material::named("glass"));
    /// ```
    pub fn materials(&self) -> RwLockReadGuard<'_, MaterialTable> {
        read(&self.materials)
    }

    /// Runtime material rows appended via
    /// [`WorldWriter::append_materials`](crate::WorldWriter::append_materials) after the world
    /// was created, in their assigned `MaterialId` order.
    pub fn appended_materials(&self) -> Vec<Material> {
        let mats = read(&self.materials);
        mats.rows()[self.initial_materials..].to_vec()
    }

    /// Appends `rows` atomically up to [`MAX_MATERIALS`], returning their assigned sequential
    /// [`MaterialId`]s. Refuses the whole batch without mutating the table if it would exceed
    /// `MAX_MATERIALS` (ADR-0125).
    pub(crate) fn append_materials(
        &self,
        rows: &[Material],
    ) -> Result<Vec<MaterialId>, crate::edit::EditError> {
        let mut table = write(&self.materials);
        let current = table.len();
        if current.saturating_add(rows.len()) > MAX_MATERIALS {
            return Err(crate::edit::EditError::MaterialCapacity {
                current: u32::try_from(current).unwrap_or(u32::MAX),
                requested: u32::try_from(rows.len()).unwrap_or(u32::MAX),
                limit: MAX_MATERIALS as u32,
            });
        }
        let mut ids = Vec::with_capacity(rows.len());
        for m in rows {
            ids.push(table.push(m.clone()));
        }
        Ok(ids)
    }

    /// The resident chunks.
    pub fn store(&self) -> &ChunkStore {
        &self.store
    }

    /// The mips of LOD-only chunk `c`, if it is one.
    pub fn lod(&self, c: ChunkCoord) -> Option<Arc<ChunkMips>> {
        read(&self.lods).get(&c).cloned()
    }

    test_support_pub! {
        /// Makes `c` LOD-only with `mips` and moves its change index entry to `Lod`, so the
        /// feed's readers (the mirror) take it. The streamer calls it; tests
        /// call it to build LOD scenes. A full chunk at `c` should be removed from the store
        /// first: the mirror prefers the full chunk.
        fn insert_lod(&self, c: ChunkCoord, mips: Arc<ChunkMips>) {
            write(&self.lods).insert(c, mips);
            self.store.feed.resident(c, ChunkState::Lod);
        }
    }

    test_support_pub! {
        /// Drops `c`'s mips and moves its change index entry to `Gone`.
        fn remove_lod(&self, c: ChunkCoord) -> Option<Arc<ChunkMips>> {
            let mips = self.drop_lod(c);
            if mips.is_some() {
                self.store.feed.gone(c);
            }
            mips
        }
    }

    /// Drops `c`'s mips, leaving the change index alone: the streamer's promotion, whose
    /// insert moved the entry to `Full`.
    pub(crate) fn drop_lod(&self, c: ChunkCoord) -> Option<Arc<ChunkMips>> {
        write(&self.lods).remove(&c)
    }

    /// The changes past `cursor`, at most `max` entries in generation order, one per chunk at
    /// its latest state, and moves the cursor past them (ADR-0106). Each pull costs at most
    /// `max` index steps under the index's lock and one pass over the edit ring past the
    /// cursor; no pull walks the world. A `Full` chunk reads as the union of the bricks its
    /// edits changed when every change since the cursor is an edit still in the ring, and
    /// whole otherwise. Readers keep their own cursors; the world keeps nothing per reader.
    pub fn changes(&self, cursor: &mut ChangeCursor, max: usize) -> Changes {
        self.store.feed.pull(cursor, max)
    }

    /// Entries past `cursor`: a reading, which counts them under the index's lock (`O(unread)`).
    pub fn unread(&self, cursor: &ChangeCursor) -> usize {
        self.store.feed.unread(cursor)
    }

    /// The change index's and the edit ring's size.
    pub fn feed_stats(&self) -> FeedStats {
        self.store.feed.stats()
    }

    /// Lock-free monotonic counter incremented on every store residency change, chunk edit,
    /// and pending-placement write. Takes no mutex and never saturates at the feed ring cap.
    pub fn change_generation(&self) -> u64 {
        self.store.change_generation()
    }

    /// This world with `caps` in place of [`FeedCaps::DEFAULT`]; entries past the new caps are
    /// trimmed at once.
    pub fn with_feed_caps(self, caps: FeedCaps) -> Self {
        self.store.feed.set_caps(caps);
        self
    }

    /// A planted bug, for the simulation tests' mutant (feature `test-support`): while `on`, a
    /// chunk that leaves residency (an eviction at either tier, a dropped demotion) leaves its
    /// change index entry where it was, so no reader learns of the removal.
    #[cfg(feature = "test-support")]
    pub fn plant_skip_gone(&self, on: bool) {
        self.store
            .feed
            .skip_gone
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// LOD-only chunks, ascending. A walk of every LOD-only chunk: each call counts one in
    /// [`World::scans`].
    pub fn lod_coords(&self) -> Vec<ChunkCoord> {
        self.store.scans.fetch_add(1, Ordering::Relaxed);
        let mut v: Vec<_> = read(&self.lods).keys().copied().collect();
        v.sort_unstable();
        v
    }

    /// Calls of [`ChunkStore::coords`] and [`World::lod_coords`] over the world's life, each a
    /// walk of every resident chunk of its tier (and of [`World::stats`], which calls the
    /// first). A reading of who rescans the world, read with relaxed ordering; the lookups
    /// [`ChunkStore::get`] and [`ChunkStore::contains`] count nothing.
    pub fn scans(&self) -> u64 {
        self.store.scans.load(Ordering::Relaxed)
    }

    /// The resident clip chunk at `at`, if any.
    pub fn clip(&self, at: ClipCoord) -> Option<Arc<ClipChunk>> {
        read(&self.clips).get(&at).cloned()
    }

    test_support_pub! {
        /// Makes `chunk` the resident clip chunk at `at`, replacing any there.
        fn insert_clip(&self, at: ClipCoord, chunk: Arc<ClipChunk>) {
            write(&self.clips).insert(at, chunk);
        }
    }

    test_support_pub! {
        /// Drops the clip chunk at `at`.
        fn remove_clip(&self, at: ClipCoord) -> Option<Arc<ClipChunk>> {
            write(&self.clips).remove(&at)
        }
    }

    /// Resident clip chunks, ascending (level first, then chunk).
    pub fn clip_coords(&self) -> Vec<ClipCoord> {
        let mut v: Vec<_> = read(&self.clips).keys().copied().collect();
        v.sort_unstable();
        v
    }

    /// Resident clip coordinates of `level` inside `[min, min + edge)^3` and outside `exclude`
    /// (`[old, old + edge)^3` when `Some(old)`), ascending, under one read lock. Probes only
    /// the entering slab when its cell count is smaller than the resident clip map.
    pub fn clips_in_window(
        &self,
        level: u8,
        min: [i32; 3],
        edge: i32,
        exclude: Option<[i32; 3]>,
    ) -> Vec<ClipCoord> {
        if edge <= 0 {
            return Vec::new();
        }
        let clips = read(&self.clips);
        if clips.is_empty() {
            return Vec::new();
        }
        let in_box =
            |c: [i32; 3], lo: [i32; 3]| (0..3).all(|a| c[a] >= lo[a] && c[a] - lo[a] < edge);
        let vol = i64::from(edge).pow(3);
        let overlap = exclude.map_or(0, |old| {
            (0..3)
                .map(|a| {
                    let lo = i64::from(min[a]).max(i64::from(old[a]));
                    let hi = (i64::from(min[a]) + i64::from(edge))
                        .min(i64::from(old[a]) + i64::from(edge));
                    (hi - lo).max(0)
                })
                .product::<i64>()
        });
        let entering = vol - overlap;
        let mut out = Vec::new();
        if entering <= clips.len() as i64 {
            let mut probe = |x: i32, y: i32, z: i32| {
                let at = ClipCoord::new(level, [x, y, z]);
                if clips.contains_key(&at) {
                    out.push(at);
                }
            };
            let (z_lo, z_hi) = (min[2], min[2] + edge);
            for x in min[0]..min[0] + edge {
                let x_old = exclude.is_some_and(|old| x >= old[0] && x - old[0] < edge);
                for y in min[1]..min[1] + edge {
                    let xy_old =
                        x_old && exclude.is_some_and(|old| y >= old[1] && y - old[1] < edge);
                    if let (true, Some(old)) = (xy_old, exclude) {
                        let o_lo = old[2].clamp(z_lo, z_hi);
                        let o_hi = (old[2] + edge).clamp(z_lo, z_hi);
                        for z in z_lo..o_lo {
                            probe(x, y, z);
                        }
                        for z in o_hi..z_hi {
                            probe(x, y, z);
                        }
                    } else {
                        for z in z_lo..z_hi {
                            probe(x, y, z);
                        }
                    }
                }
            }
        } else {
            out.extend(clips.keys().copied().filter(|at| {
                at.level == level
                    && in_box(at.chunk.0, min)
                    && !exclude.is_some_and(|old| in_box(at.chunk.0, old))
            }));
            out.sort_unstable();
        }
        out
    }

    /// Chunk and brick counts, read one chunk lock at a time.
    pub fn stats(&self) -> WorldStats {
        let mut s = WorldStats::default();
        for c in self.store.coords() {
            let Some(chunk) = self.store.get(c) else {
                continue;
            };
            let chunk = chunk.read();
            s.chunks += 1;
            for b in chunk.bricks() {
                if b.is_full() {
                    s.full_bricks += 1;
                } else {
                    s.uniform_bricks += 1;
                }
            }
        }
        s
    }

    /// The material of voxel `v`, or `None` when its chunk is not resident.
    pub fn material_at(&self, v: impl Into<VoxelCoord>) -> Option<MaterialId> {
        let v = v.into();
        let chunk = self.store.get(v.chunk())?;
        let chunk = chunk.read();
        Some(chunk.brick(v.brick_slot()).get(v.index_in_brick()))
    }
}

#[cfg(test)]
mod tests;
