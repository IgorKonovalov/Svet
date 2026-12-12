//! The far field in the mirror (ADR-0028, ADR-0095): three level windows that scroll with the
//! focus, the pool of quads the raster pass draws, and the levels' column tiles with the sun
//! term beside them (ADR-0112).
//!
//! The chunk table holds, past the near window's entries, one window of `W^3` entries a level,
//! `W = 2 clip_window + 1` clip chunks on an edge around the focus's clip chunk of that level,
//! indexed by the coordinate modulo `W` per axis (`far_field.wgsl`). An entry is `ABSENT`,
//! `EMPTY_BIT` alone for uniform air, `CLIP_UNIFORM_BIT` with the material for a uniform
//! clip chunk of one material (no record; with `EMPTY_BIT` when the material is translucent,
//! air to the far field's faces), or the record of a `Cells` clip chunk, written as a full chunk's from
//! the clip chunk's bricks, with `EMPTY_BIT` when no brick holds a solid cell. Clip records come
//! from the records the mirror reserves, [`GpuWorldConfig::clip_records`] of them past the near
//! window's, and their slots from the shared bins.
//!
//! A window moves when the focus's clip chunk of its level changes: the entries leaving are
//! freed (record, slots, quads) and the entries entering are written absent, then queued from
//! the clip chunks the world holds there. A clip chunk the stream loads or the overlay patches
//! is queued; one it evicts is freed. The syncs upload the queue after the near window's
//! chunks, the coarsest level first, so a finer clip chunk not yet arrived always has a coarser
//! one to show in its place (`far_raster.wgsl`); inside a level the ring first (clip chunks its
//! level draws: some point past the level's start) and then the fallback (wholly inside the
//! finer level's start), each nearest first, under the sync's byte budget; one that does not
//! fit the records or the quad pool waits.
//!
//! The quads live in one buffer reserved at the mirror's creation (ADR-0013,
//! [`GpuWorldConfig::clip_quads`]), handed out in power-of-two bins and never grown. A clip
//! chunk's draw is its table entry's index, so the chunk entries need no allocator. A `Cells`
//! clip chunk is meshed alone (its neighbours as air: the faces at its sides are drawn, hidden
//! by the neighbour where it is solid) on the stream worker that generated it
//! ([`ClipMeshPrep`], `StreamEvents::clip_prepared`), or here when no mesh came with it (a
//! world generated in place, an overlay patch). The mirror holds the workers' meshes from its
//! start, so the clip chunks streamed before [`GpuWorld::set_far`] keep theirs. A uniform solid
//! clip chunk is never meshed: its draw is six fixed quads ([`uniform_quads`]), held while a
//! neighbour's table entry is `Cells` or uniform air and dropped while none is. The raster's
//! vertex stage collapses a side quad beside an absent or uniform solid neighbour
//! (`far_raster.wgsl`), so no neighbour's arrival changes a mesh. The uploads and the column
//! tiles' writes stop once the far field's part of the sync has spent the sync's time budget,
//! at least one of each a sync.

use super::columns::{self, SHEET_CELLS};
use super::*;
use crate::far_mesh::mesh_chunk;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use svet_world::lod::{ClipChunk, ClipCoord};

/// The table entry bit of a uniform solid clip chunk; its material is under [`MATERIAL_MASK`].
pub const CLIP_UNIFORM_BIT: u32 = 1 << 31;

/// The smallest quad bin's range, quads.
const QUAD_BIN_MIN: u32 = 8;
/// Quad bins a doubling of the range: bin `4 o + s` holds ranges of `(QUAD_BIN_MIN << o) (4 +
/// s) / 4` quads, so a range is at most a quarter over the quads it holds, where power-of-two
/// bins left up to half of it unused (Plan 0033 brief 4a's High flight filled the pool so).
const QUAD_BIN_STEPS: usize = 4;
/// Quad bins: the largest range is `(QUAD_BIN_MIN << 19) 7 / 4` quads.
const QUAD_BINS: usize = 20 * QUAD_BIN_STEPS;
/// Bytes of one quad.
const QUAD_BYTES: u64 = 8;
/// Bytes of one chunk entry.
const CHUNK_ENTRY_BYTES: u64 = 16;

/// A meshed chunk as the raster pass draws it: its quads, its draw (the instance, its level
/// table entry's index), its level, its clip chunk coordinate and its box in voxels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawChunk {
    pub(crate) first: u32,
    pub(crate) quads: u32,
    pub(crate) slot: u32,
    pub(crate) level: u8,
    pub(crate) chunk: [i32; 3],
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
}

/// The quads on the GPU: the pool reserved once, its ranges, and the draws.
pub(crate) struct MeshPool {
    pub(crate) quads: wgpu::Buffer,
    pub(crate) chunks: wgpu::Buffer,
    /// The draws by slot.
    pub(crate) draws: BTreeMap<u32, DrawChunk>,
    ranges: QuadRanges,
}

impl MeshPool {
    /// A pool of `capacity` quads, held to what one storage binding of `device` holds, and
    /// `slots` chunk entries.
    fn new(device: &wgpu::Device, capacity: u32, slots: u32) -> Self {
        let bind = device.limits().max_storage_buffer_binding_size;
        let capacity = capacity.min((bind / QUAD_BYTES).min(u64::from(u32::MAX)) as u32);
        let buffer = |label, bytes: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.max(16),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            quads: buffer("far quads", u64::from(capacity) * QUAD_BYTES),
            chunks: buffer("far chunks", u64::from(slots) * CHUNK_ENTRY_BYTES),
            draws: BTreeMap::new(),
            ranges: QuadRanges::new(capacity),
        }
    }

    fn alloc(&mut self, n: u32) -> Option<u32> {
        self.ranges.alloc(n)
    }

    fn release(&mut self, d: &DrawChunk) {
        self.ranges.release(d.first, d.quads);
    }
}

/// The quads range bin `b` holds.
const fn bin_quads(b: usize) -> u32 {
    let steps = QUAD_BIN_STEPS as u32;
    (QUAD_BIN_MIN << (b / QUAD_BIN_STEPS)) / steps * (steps + (b % QUAD_BIN_STEPS) as u32)
}

/// The pool's ranges, apart from its buffers: bins of [`bin_quads`] each, a free list a bin,
/// and a cursor below which every range was handed out once; never grown.
#[derive(Debug)]
struct QuadRanges {
    capacity: u32,
    top: u32,
    free: Vec<Vec<u32>>,
    live: u64,
}

impl QuadRanges {
    fn new(capacity: u32) -> Self {
        Self {
            capacity,
            top: 0,
            free: vec![Vec::new(); QUAD_BINS],
            live: 0,
        }
    }

    /// The smallest bin whose range holds `n` quads, none past the largest.
    fn bin(n: u32) -> Option<usize> {
        // The doubling `o` whose first range `base` is at most `n` (or the first): `n` under
        // `2 base` needs `s` quarters of `base` past it, 4 of them being the next doubling's.
        let o = (n.max(QUAD_BIN_MIN) / QUAD_BIN_MIN).ilog2() as usize;
        let base = QUAD_BIN_MIN << o;
        let s = (u64::from(n) * QUAD_BIN_STEPS as u64).div_ceil(u64::from(base));
        let b = QUAD_BIN_STEPS * o + s.saturating_sub(QUAD_BIN_STEPS as u64) as usize;
        (b < QUAD_BINS).then_some(b)
    }

    /// A range of `n` quads, or none when the pool has no room.
    fn alloc(&mut self, n: u32) -> Option<u32> {
        let b = Self::bin(n)?;
        let size = bin_quads(b);
        let first = if let Some(f) = self.free[b].pop() {
            f
        } else if self.capacity - self.top >= size {
            self.top += size;
            self.top - size
        } else {
            return None;
        };
        self.live += u64::from(n);
        Some(first)
    }

    /// Frees the range at `first` that [`QuadRanges::alloc`] gave for `n` quads.
    fn release(&mut self, first: u32, n: u32) {
        let b = Self::bin(n).expect("an allocated range has a bin");
        self.free[b].push(first);
        self.live -= u64::from(n);
    }
}

/// The box of `quads` (`far_raster.wgsl`'s layout) in cells of their clip chunk, max
/// exclusive: a clip chunk's draw is culled by the box of its faces, not of its chunk.
fn quad_bounds(quads: &[[u32; 2]]) -> [[u32; 3]; 2] {
    let mut b = [[64u32; 3], [0u32; 3]];
    for q in quads {
        let c = [q[0] & 63, (q[0] >> 6) & 63, (q[0] >> 12) & 63];
        let face = (q[0] >> 18) & 7;
        let axis = (face / 2) as usize;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut hi = c;
        hi[axis] += face & 1;
        hi[u] += ((q[0] >> 21) & 63) + 1;
        hi[v] += ((q[1] >> 16) & 63) + 1;
        let mut lo = c;
        lo[axis] += face & 1;
        for a in 0..3 {
            b[0][a] = b[0][a].min(lo[a]);
            b[1][a] = b[1][a].max(hi[a]);
        }
    }
    b
}

/// What a clip chunk mirrored holds: its table entry and whether it draws.
#[derive(Clone, Copy, Debug)]
struct Held {
    entry: u32,
    draws: bool,
}

/// A queued clip chunk's place in the upload order: the coarsest level first, then in each
/// level the ring before the fallback, then nearest the focus first.
type OrderKey = (std::cmp::Reverse<u8>, bool, u64);

/// What the upload order was keyed against: the focus chunk and the switch's bits.
type OrderAt = ([i32; 3], [u32; 4]);

/// Clip chunk `at`'s [`OrderKey`] against the focus chunk and the level starts: fallback when
/// its farthest corner lies inside its level's start, by its centre's squared distance from
/// the focus chunk's centre.
fn order_key(at: ClipCoord, (focus, switch): OrderAt) -> OrderKey {
    let f = focus.map(|c| f64::from(c) * 64.0 + 32.0);
    let span = at.span() as f64;
    let lo = at.min_voxel();
    let d2: f64 = (0..3)
        .map(|a| (lo[a] as f64 + span / 2.0 - f[a]).powi(2))
        .sum();
    let far_corner = d2.sqrt() + span * 0.5 * 3f64.sqrt();
    let start = f64::from(f32::from_bits(switch[usize::from(at.level) - 1]));
    (std::cmp::Reverse(at.level), far_corner < start, d2 as u64)
}

/// One level's clip chunk columns: each its clip chunks' sheets by chunk height.
type ColumnSheets = HashMap<[i32; 2], BTreeMap<i32, Box<[i32; SHEET_CELLS]>>>;

/// The far field the mirror holds.
pub(crate) struct FarState {
    pub(crate) levels: u8,
    /// Each level's window minimum, in that level's clip chunks.
    pub(crate) min: [[i32; 3]; 3],
    /// Whether each level's window has been placed.
    placed: [bool; 3],
    pub(crate) mesh: Option<MeshPool>,
    /// Where levels 1 to 3 start along a ray and the far limit, voxels: the queue's order.
    switch: [f32; 4],
    held: HashMap<ClipCoord, Held>,
    pending: HashSet<ClipCoord>,
    /// The pending clip chunks in upload order, kept across syncs: keyed once against
    /// `order_at`, rebuilt when the focus chunk or the switch moves (or a window's move drops
    /// a slab of them), so a sync takes the next ones without sorting the whole set.
    order: BTreeSet<(OrderKey, ClipCoord)>,
    order_at: Option<OrderAt>,
    /// Clip chunks a test holds out of the mirror (`debug::hold_clip`): pending, never uploaded.
    held_back: HashSet<ClipCoord>,
    prepared: ClipMeshes,
    /// Per level, per clip chunk column: the sheets of its clip chunks by chunk height.
    sheets: [ColumnSheets; 3],
    dirty_columns: HashSet<(u8, [i32; 2])>,
    /// The levels' table entries as the GPU holds them after the next flush.
    table: Vec<u32>,
    table_dirty: Vec<u32>,
    stats: FarStats,
}

impl FarState {
    /// Queues clip chunk `at` for an upload.
    fn pend(&mut self, at: ClipCoord) {
        if self.pending.insert(at)
            && let Some(o) = self.order_at
        {
            self.order.insert((order_key(at, o), at));
        }
    }

    /// Takes clip chunk `at` off the upload queue.
    fn unpend(&mut self, at: ClipCoord) {
        if self.pending.remove(&at)
            && let Some(o) = self.order_at
        {
            self.order.remove(&(order_key(at, o), at));
        }
    }
}

/// The far field's counts as the mirror holds it (`debug::far_stats`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FarStats {
    /// Clip levels drawn.
    pub levels: u8,
    /// Per level: `Cells` clip chunks held (a record each).
    pub cells: [u32; 3],
    /// Per level: uniform solid clip chunks held.
    pub solid: [u32; 3],
    /// Per level: uniform air clip chunks held.
    pub air: [u32; 3],
    /// Clip chunks waiting for an upload and column tiles waiting for a write.
    pub pending: u64,
    /// Clip chunks uploaded since the mirror started, and of them meshed on a stream worker.
    pub uploaded: u64,
    /// Of the uploaded clip chunks, those whose mesh came from a stream worker.
    pub worker_meshes: u64,
    /// Clip chunks meshed on the render thread since the start: `Cells` ones uploaded with
    /// no worker's mesh. A uniform chunk is never meshed.
    pub meshed: u64,
    /// Column tiles written since the start.
    pub columns_written: u64,
    /// Syncs whose clip uploads stopped at a full record list or quad pool.
    pub deferred_syncs: u64,
    /// Syncs whose clip uploads stopped with chunks still queued because the far field's
    /// part had spent the sync's time budget, and because the sync's byte budget was spent.
    pub stopped: [u64; 2],
    /// Window moves, levels 1 to 3.
    pub moves: [u64; 3],
    /// Quads drawn per level.
    pub quads: [u64; 3],
    /// Quads the pool holds live, the quads its ranges took (live, the bins' rounding and the
    /// free ranges), and its reserved capacity.
    pub pool_quads: [u64; 3],
    /// Bytes of the levels' column tiles with their mips, and of their prefiltered store.
    pub column_bytes: u64,
    /// Bytes of the level tables.
    pub table_bytes: u64,
    /// Bytes of the quad pool and the chunk entries, reserved.
    pub mesh_bytes: u64,
}

/// The workers' meshes of the clip chunks the world holds, by clip chunk, until uploaded.
pub(crate) type ClipMeshes = HashMap<ClipCoord, std::sync::Arc<ClipMesh>>;

/// A `Cells` clip chunk's quads meshed alone ([`ClipMeshPrep`]).
pub(crate) struct ClipMesh {
    pub(crate) quads: Vec<[u32; 2]>,
}

/// The stream workers' clip hook: each `Cells` clip chunk a worker generates is meshed alone
/// there ([`svet_world::stream::ChunkPrep::prepare_clip`]); the mirror takes the mesh from
/// [`svet_world::StreamEvents::clip_prepared`] in [`GpuWorld::apply_events`].
#[derive(Clone)]
pub(crate) struct ClipMeshPrep {
    opaque: std::sync::Arc<Vec<bool>>,
}

impl ClipMeshPrep {
    pub(crate) fn new(materials: &svet_world::MaterialTable) -> Self {
        let opaque = (0..materials.len())
            .map(|i| {
                let id = i as MaterialId;
                id != AIR && !materials.is_translucent(id)
            })
            .collect();
        Self {
            opaque: std::sync::Arc::new(opaque),
        }
    }

    pub(crate) fn mesh(&self, chunk: &ClipChunk) -> Option<svet_world::stream::Prepared> {
        let ClipChunk::Cells(_) = chunk else {
            return None;
        };
        let mut quads = Vec::new();
        let o = &self.opaque;
        mesh_chunk(
            chunk,
            |_, _| None,
            |m| o.get(usize::from(m)).copied().unwrap_or(false),
            &mut quads,
        );
        Some(svet_world::stream::Prepared(std::sync::Arc::new(
            ClipMesh { quads },
        )))
    }
}

/// The level windows' edge.
pub(crate) fn clip_edge(cfg: &GpuWorldConfig) -> i32 {
    2 * cfg.clip_window + 1
}

/// Whether clip chunk `c` lies in the level window starting at `min` of edge `w`.
fn in_window(c: [i32; 3], min: [i32; 3], w: i32) -> bool {
    (0..3).all(|a| (0..w).contains(&(c[a] - min[a])))
}

impl GpuWorld {
    /// The table's first level entry: the near window's entries come first.
    pub(crate) fn clip_table_base(&self) -> u32 {
        self.window.table.len() as u32
    }

    /// The level windows' edge `W` in clip chunks.
    pub(crate) fn clip_window_edge(&self) -> i32 {
        clip_edge(&self.cfg)
    }

    /// The far field, if levels are set: its levels and windows, for the far uniform.
    pub(crate) fn far(&self) -> Option<&FarState> {
        self.far.as_ref()
    }

    /// Whether every level-`k - 1` clip chunk under level-`k` clip chunk `chunk` (k 2 or 3) has
    /// its table entry written (present or uniform air): where one has not, the raster draws
    /// level `k` inside its start in its place (`far_raster.wgsl`).
    pub(crate) fn finer_mirrored(&self, k: u8, chunk: [i32; 3]) -> bool {
        let Some(f) = self.far.as_ref() else {
            return true;
        };
        let w = clip_edge(&self.cfg);
        let finer = k - 1;
        let min = f.min[usize::from(finer) - 1];
        (0..8).all(|i| {
            let c = [0, 1, 2].map(|a| 2 * chunk[a] + (i >> a & 1));
            in_window(c, min, w) && f.table[slot_of(ClipCoord::new(finer, c), w) as usize] != ABSENT
        })
    }

    /// Calls `f` with each clip chunk waiting for an upload.
    pub(crate) fn for_each_pending_clip(&self, mut f: impl FnMut(ClipCoord)) {
        if let Some(far) = self.far.as_ref() {
            far.pending.iter().copied().for_each(&mut f);
        }
    }

    /// Holds clip chunk `at` out of the mirror (`on`): freed and kept pending, never uploaded
    /// while held; released (`!on`), the next sync uploads it (`debug::hold_clip`).
    pub(crate) fn hold_clip(&mut self, at: ClipCoord, on: bool) {
        let Some(mut far) = self.far.take() else {
            return;
        };
        if on {
            far.held_back.insert(at);
            if far.held.contains_key(&at) {
                self.free_clip(&mut far, at);
            }
            far.pend(at);
        } else {
            far.held_back.remove(&at);
        }
        self.far = Some(far);
    }

    /// Whether clip chunk `at` is mirrored: held, with no upload of it pending
    /// (`debug::clip_mirrored`).
    pub(crate) fn clip_mirrored(&self, at: ClipCoord) -> bool {
        self.far
            .as_ref()
            .is_some_and(|f| f.held.contains_key(&at) && !f.pending.contains(&at))
    }

    /// The far field's counts: what it holds, waits on, and has moved
    /// (`debug::far_stats`).
    pub(crate) fn far_stats(&self) -> Option<FarStats> {
        let f = self.far.as_ref()?;
        let mut s = f.stats.clone();
        s.levels = f.levels;
        s.pending = (f.pending.len() + f.dirty_columns.len()) as u64;
        s.cells = [0; 3];
        s.solid = [0; 3];
        s.air = [0; 3];
        for (at, h) in &f.held {
            let l = usize::from(at.level) - 1;
            if h.entry == EMPTY_BIT {
                s.air[l] += 1;
            } else if h.entry & CLIP_UNIFORM_BIT != 0 {
                s.solid[l] += 1;
            } else {
                s.cells[l] += 1;
            }
        }
        s.quads = [0; 3];
        if let Some(p) = &f.mesh {
            for d in p.draws.values() {
                s.quads[usize::from(d.level) - 1] += u64::from(d.quads);
            }
            let r = &p.ranges;
            s.pool_quads = [r.live, u64::from(r.top), u64::from(r.capacity)];
            s.mesh_bytes = p.quads.size() + p.chunks.size();
        }
        s.table_bytes = f.table.len() as u64 * 4;
        s.column_bytes =
            columns::mip_bytes(self.level_columns.width(), self.level_columns.height()) * 3
                + self
                    .level_store
                    .iter()
                    .map(columns::texture_bytes)
                    .sum::<u64>();
        Some(s)
    }

    /// Per level, the `Cells` clip chunks held, their quads meshed alone (as drawn) and meshed
    /// against their neighbours as `world` holds them: what meshing alone costs.
    pub(crate) fn far_mesh_alone_cost(&self, world: &World) -> [[u64; 3]; 3] {
        let mut out = [[0; 3]; 3];
        let Some(f) = self.far.as_ref() else {
            return out;
        };
        for (at, h) in &f.held {
            if h.entry == EMPTY_BIT || h.entry & CLIP_UNIFORM_BIT != 0 {
                continue;
            }
            let Some(chunk) = world.clip(*at) else {
                continue;
            };
            let l = usize::from(at.level) - 1;
            out[l][0] += 1;
            out[l][1] += mesh_alone(world, &chunk).len() as u64;
            let table = world.materials();
            let mut beside = Vec::new();
            mesh_chunk(
                &chunk,
                |axis, dir| {
                    let mut c = at.chunk.0;
                    c[axis] += if dir == 0 { -1 } else { 1 };
                    world.clip(ClipCoord::new(at.level, c))
                },
                |id| id != AIR && !table.is_translucent(id),
                &mut beside,
            );
            out[l][2] += beside.len() as u64;
        }
        out
    }

    /// Draws levels 1 to `levels` of the far field from the next sync on, their windows around
    /// the focus ([`GpuWorld::set_focus`]); 0 drops the far field. `switch` is where levels 1 to
    /// 3 start along a ray and the far limit, voxels (the frame's `clip_switch`): the queue
    /// uploads the clip chunks each level draws before those the finer level covers. A change
    /// of the levels drops what the far field held and places it again.
    pub fn set_far(&mut self, levels: u8, switch: [f32; 4]) {
        let levels = levels.min(svet_world::lod::CLIP_LEVELS);
        if self.cfg.clip_window == 0 {
            return;
        }
        if let Some(f) = self.far.as_mut()
            && f.levels == levels
        {
            f.switch = switch;
            return;
        }
        if let Some(old) = self.far.take() {
            self.drop_far(old);
        }
        if levels == 0 {
            return;
        }
        let w = clip_edge(&self.cfg);
        let cube = (w * w * w) as usize;
        self.level_columns = columns::level_texture(&self.device, w as u32);
        self.level_store = columns::level_store_textures(&self.device, w as u32);
        let mut table = vec![ABSENT; 3 * cube];
        table.truncate(usize::from(levels) * cube);
        let table_dirty = (0..table.len() as u32).collect();
        self.far = Some(FarState {
            levels,
            min: [[0; 3]; 3],
            placed: [false; 3],
            mesh: Some(MeshPool::new(
                &self.device,
                self.cfg.clip_quads,
                (3 * cube) as u32,
            )),
            switch,
            held: HashMap::new(),
            pending: HashSet::new(),
            order: BTreeSet::new(),
            order_at: None,
            held_back: HashSet::new(),
            prepared: std::mem::take(&mut self.clip_meshes),
            sheets: Default::default(),
            dirty_columns: HashSet::new(),
            table,
            table_dirty,
            stats: FarStats::default(),
        });
    }

    /// Frees every record and slot `far` held; its meshes not yet uploaded stay for the next
    /// far state.
    fn drop_far(&mut self, far: FarState) {
        for h in far.held.values() {
            self.free_clip_record(h.entry);
        }
        self.clip_meshes = far.prepared;
    }

    /// Frees the record a clip chunk's table entry names, if any.
    fn free_clip_record(&mut self, entry: u32) {
        if entry == ABSENT || entry == EMPTY_BIT || entry & CLIP_UNIFORM_BIT != 0 {
            return;
        }
        self.free_record(entry & RECORD_MASK);
    }

    /// Takes the clip chunks a stream poll changed: its workers' meshes held until the upload,
    /// the loaded and patched clip chunks queued, the evicted ones freed.
    pub(super) fn take_clip_events(&mut self, events: &StreamEvents) {
        let Some(mut far) = self.far.take() else {
            self.hold_clip_meshes(events);
            return;
        };
        for (at, p) in &events.clip_prepared {
            if let Ok(m) = p.0.clone().downcast::<ClipMesh>() {
                far.prepared.insert(*at, m);
            }
        }
        for &at in events.clip_loaded.iter().chain(&events.clip_patched) {
            if events.clip_patched.contains(&at) {
                far.prepared.remove(&at);
            }
            if at.level <= far.levels {
                far.pend(at);
            }
        }
        for &at in &events.clip_evicted {
            far.prepared.remove(&at);
            far.unpend(at);
            self.free_clip(&mut far, at);
        }
        self.far = Some(far);
    }

    /// Holds the workers' meshes while no far state exists: the clip chunks the stream loads
    /// before [`GpuWorld::set_far`] (the start-up's residency) are uploaded with them, not
    /// meshed on the render thread. Nothing is held when the mirror reserves no far field.
    fn hold_clip_meshes(&mut self, events: &StreamEvents) {
        if self.cfg.clip_window == 0 {
            return;
        }
        for (at, p) in &events.clip_prepared {
            if let Ok(m) = p.0.clone().downcast::<ClipMesh>() {
                self.clip_meshes.insert(*at, m);
            }
        }
        for at in events.clip_patched.iter().chain(&events.clip_evicted) {
            self.clip_meshes.remove(at);
        }
    }

    /// Frees clip chunk `at`'s record, quads and sheet and writes its entry absent.
    fn free_clip(&mut self, far: &mut FarState, at: ClipCoord) {
        let Some(h) = far.held.remove(&at) else {
            return;
        };
        self.free_clip_record(h.entry);
        let w = clip_edge(&self.cfg);
        let slot = slot_of(at, w);
        if h.draws
            && let Some(pool) = far.mesh.as_mut()
            && let Some(d) = pool.draws.remove(&slot)
        {
            pool.release(&d);
        }
        if far.table[slot as usize] != ABSENT {
            far.table[slot as usize] = ABSENT;
            far.table_dirty.push(slot);
        }
        let l = usize::from(at.level) - 1;
        let col = [at.chunk.0[0], at.chunk.0[1]];
        if let Some(s) = far.sheets[l].get_mut(&col)
            && s.remove(&at.chunk.0[2]).is_some()
        {
            far.dirty_columns.insert((at.level, col));
        }
        self.draw_uniform_beside(far, at);
    }

    /// The far field's part of a sync, after the near window's: the windows moved to the
    /// focus, the queue uploaded ring first, then fallback, under the byte budget, and the
    /// table entries and column tiles written.
    pub(super) fn sync_far(
        &mut self,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let Some(mut far) = self.far.take() else {
            return;
        };
        profiling::scope!("mirror sync: far field");
        let from = (self.clock.read)(SyncPoint::Start);
        self.scroll(&mut far, world);
        self.upload_queue(&mut far, world, enc, st, from);
        self.flush_far(&mut far, from);
        self.far = Some(far);
    }

    /// Moves each level's window to the focus's clip chunk of that level.
    fn scroll(&mut self, far: &mut FarState, world: &World) {
        profiling::scope!("mirror sync: far scroll");
        let w = clip_edge(&self.cfg);
        let focus = self.window.focus.0;
        let mut coords: Option<Vec<ClipCoord>> = None;
        for k in 1..=far.levels {
            let l = usize::from(k) - 1;
            let n = 1i32 << k;
            let min = focus.map(|c| c.div_euclid(n) - self.cfg.clip_window);
            if far.placed[l] && far.min[l] == min {
                continue;
            }
            let (old, was) = (far.min[l], far.placed[l]);
            far.min[l] = min;
            far.placed[l] = true;
            far.stats.moves[l] += u64::from(was);
            let leaving: Vec<ClipCoord> = far
                .held
                .keys()
                .filter(|at| at.level == k && !in_window(at.chunk.0, min, w))
                .copied()
                .collect();
            for at in leaving {
                self.free_clip(far, at);
            }
            far.pending
                .retain(|at| at.level != k || in_window(at.chunk.0, min, w));
            far.order_at = None;
            far.prepared
                .retain(|at, _| at.level != k || in_window(at.chunk.0, min, w));
            self.sun_terms().place(k, [min[0], min[1]]);
            for y in min[1]..min[1] + w {
                for x in min[0]..min[0] + w {
                    if !(was && in_window([x, y, old[2]], old, w)) {
                        far.dirty_columns.insert((k, [x, y]));
                    }
                }
            }
            let all = coords.get_or_insert_with(|| world.clip_coords());
            for &at in all.iter() {
                if at.level == k
                    && in_window(at.chunk.0, min, w)
                    && !(was && in_window(at.chunk.0, old, w))
                {
                    far.pend(at);
                }
            }
        }
    }

    /// Uploads the queued clip chunks, the coarsest level first and in each level the ring
    /// first, then fallback, each nearest the focus first, until the sync's byte budget is
    /// spent or the records or the quad pool are full.
    fn upload_queue(
        &mut self,
        far: &mut FarState,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
        from: std::time::Duration,
    ) {
        if far.pending.is_empty() {
            return;
        }
        profiling::scope!("mirror sync: far upload");
        let at_now: OrderAt = (self.window.focus.0, far.switch.map(f32::to_bits));
        if far.order_at != Some(at_now) {
            profiling::scope!("mirror sync: far upload: order");
            far.order_at = Some(at_now);
            far.order = far
                .pending
                .iter()
                .map(|&at| (order_key(at, at_now), at))
                .collect();
        }
        let budget = self.cfg.sync_budget_bytes;
        loop {
            if st.bytes >= budget {
                far.stats.stopped[1] += 1;
                break;
            }
            let Some(&(_, at)) = far.order.iter().find(|(_, at)| !far.held_back.contains(at))
            else {
                break;
            };
            let up = {
                profiling::scope!("mirror sync: far upload: writes");
                self.upload_clip(far, world, at, enc, st)
            };
            match up {
                Ok(()) => far.unpend(at),
                Err(()) => {
                    far.stats.deferred_syncs += 1;
                    break;
                }
            }
            if self.far_time_spent(from) {
                far.stats.stopped[0] += u64::from(!far.pending.is_empty());
                break;
            }
        }
    }

    /// Uploads clip chunk `at` (again, when held): its entry, its record and slots for
    /// `Cells`, its quads; `Err` when the records or the quad pool have no room, with nothing
    /// of it held.
    fn upload_clip(
        &mut self,
        far: &mut FarState,
        world: &World,
        at: ClipCoord,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), ()> {
        let w = clip_edge(&self.cfg);
        let l = usize::from(at.level) - 1;
        if at.level > far.levels || !in_window(at.chunk.0, far.min[l], w) {
            return Ok(());
        }
        self.free_clip(far, at);
        let Some(chunk) = world.clip(at) else {
            return Ok(());
        };
        if !self.mats.written {
            self.mats.read(world.materials());
        }
        let entry = match &*chunk {
            ClipChunk::Uniform(m) if *m == AIR => EMPTY_BIT,
            ClipChunk::Uniform(m) if world.materials().is_translucent(*m) => {
                CLIP_UNIFORM_BIT | EMPTY_BIT | u32::from(*m)
            }
            ClipChunk::Uniform(m) => CLIP_UNIFORM_BIT | u32::from(*m),
            ClipChunk::Cells(ch) => match self.upload_clip_record(ch, enc, st) {
                Ok(e) => e,
                Err(_) => return Err(()),
            },
        };
        let quads = match &*chunk {
            ClipChunk::Cells(_) => match far.prepared.remove(&at) {
                Some(m) => {
                    far.stats.worker_meshes += 1;
                    m.quads.clone()
                }
                None => {
                    far.stats.meshed += 1;
                    mesh_alone(world, &chunk)
                }
            },
            ClipChunk::Uniform(m) if !shows_a_side(entry) && uniform_drawn(far, at, w) => {
                uniform_quads(*m).to_vec()
            }
            ClipChunk::Uniform(_) => Vec::new(),
        };
        let slot = slot_of(at, w);
        let draws = !quads.is_empty();
        if draws && !self.write_draw(far, at, slot, &quads) {
            self.free_clip_record(entry);
            return Err(());
        }
        far.held.insert(at, Held { entry, draws });
        far.table[slot as usize] = entry;
        far.table_dirty.push(slot);
        let col = [at.chunk.0[0], at.chunk.0[1]];
        if let Some(s) = columns::clip_sheet(at.level, at.chunk.0[2], &chunk, &self.mats) {
            far.sheets[l]
                .entry(col)
                .or_default()
                .insert(at.chunk.0[2], s);
            far.dirty_columns.insert((at.level, col));
        }
        self.draw_uniform_beside(far, at);
        far.stats.uploaded += 1;
        st.bytes += quads.len() as u64 * QUAD_BYTES + CHUNK_ENTRY_BYTES + 4;
        Ok(())
    }

    /// Writes `quads` into a range of the pool and clip chunk `at`'s draw at `slot`; false
    /// when the pool has no room.
    fn write_draw(&self, far: &mut FarState, at: ClipCoord, slot: u32, quads: &[[u32; 2]]) -> bool {
        let pool = far.mesh.as_mut().expect("set_far makes the pool");
        let Some(first) = pool.alloc(quads.len() as u32) else {
            return false;
        };
        self.queue.write_buffer(
            &pool.quads,
            u64::from(first) * QUAD_BYTES,
            bytemuck::cast_slice(quads),
        );
        let lo = at.min_voxel();
        let span = at.span();
        let entry = [
            lo[0] as i32,
            lo[1] as i32,
            lo[2] as i32,
            i32::from(at.level),
        ];
        self.queue.write_buffer(
            &pool.chunks,
            u64::from(slot) * CHUNK_ENTRY_BYTES,
            bytemuck::cast_slice(&entry),
        );
        let [qlo, qhi] = quad_bounds(quads);
        let cell = span / 64;
        pool.draws.insert(
            slot,
            DrawChunk {
                first,
                quads: quads.len() as u32,
                slot,
                level: at.level,
                chunk: at.chunk.0,
                min: [0, 1, 2].map(|a| (lo[a] + i64::from(qlo[a]) * cell) as f32),
                max: [0, 1, 2].map(|a| (lo[a] + i64::from(qhi[a]) * cell) as f32),
            },
        );
        true
    }

    /// Whether the far field's part of the sync, begun at `from` on the sync clock, has spent
    /// the sync's time budget: its own, after the near window's, so a near window that spent
    /// its budget leaves the far field one upload, not none.
    fn far_time_spent(&mut self, from: std::time::Duration) -> bool {
        self.cfg.sync_budget_time.is_some_and(|budget| {
            (self.clock.read)(SyncPoint::Uploaded).saturating_sub(from) >= budget
        })
    }

    /// Gives or takes the draw of each uniform solid clip chunk beside `at`, whose table
    /// entry just changed: six fixed quads while one of its neighbours is `Cells` or uniform
    /// air ([`uniform_drawn`]), none otherwise. No mesh call; a full pool leaves it undrawn
    /// until a neighbour changes again.
    fn draw_uniform_beside(&self, far: &mut FarState, at: ClipCoord) {
        let w = clip_edge(&self.cfg);
        for n in beside(at) {
            let Some(h) = far.held.get(&n).copied() else {
                continue;
            };
            if shows_a_side(h.entry) {
                continue;
            }
            let want = uniform_drawn(far, n, w);
            if want == h.draws {
                continue;
            }
            let slot = slot_of(n, w);
            let draws = if want {
                let m = (h.entry & MATERIAL_MASK) as MaterialId;
                self.write_draw(far, n, slot, &uniform_quads(m))
            } else {
                let pool = far.mesh.as_mut().expect("set_far makes the pool");
                if let Some(d) = pool.draws.remove(&slot) {
                    pool.release(&d);
                }
                false
            };
            far.held.insert(n, Held { draws, ..h });
        }
    }

    /// Writes the changed level table entries, in runs, and the changed column tiles with their
    /// sun terms, in order, until the far field's part of the sync has spent the time budget
    /// ([`GpuWorld::far_time_spent`]): at least one tile a sync, the rest left for the next. A
    /// window's move dirties a row of columns at once, each merged from its clip chunks' sheets.
    fn flush_far(&mut self, far: &mut FarState, from: std::time::Duration) {
        profiling::scope!("mirror sync: far flush");
        if !far.table_dirty.is_empty() {
            profiling::scope!("mirror sync: far table");
            let mut d = std::mem::take(&mut far.table_dirty);
            d.sort_unstable();
            d.dedup();
            let base = u64::from(self.clip_table_base());
            let mut i = 0;
            while i < d.len() {
                let mut j = i + 1;
                while j < d.len() && d[j] == d[j - 1] + 1 {
                    j += 1;
                }
                let (a, b) = (d[i] as usize, d[j - 1] as usize + 1);
                self.queue.write_buffer(
                    &self.up.table,
                    (base + a as u64) * 4,
                    bytemuck::cast_slice(&far.table[a..b]),
                );
                i = j;
            }
        }
        profiling::scope!("mirror sync: far columns");
        let w = clip_edge(&self.cfg);
        let none = [COLUMN_NONE; SHEET_CELLS];
        let mut cols: Vec<(u8, [i32; 2])> = far.dirty_columns.drain().collect();
        cols.sort_unstable();
        let mut cols = cols.into_iter();
        while let Some((k, col)) = cols.next() {
            let l = usize::from(k) - 1;
            let min = far.min[l];
            if k > far.levels || !in_window([col[0], col[1], min[2]], min, w) {
                continue;
            }
            let mut tile = none;
            if let Some(s) = far.sheets[l].get(&col) {
                for sheet in s.values() {
                    for (t, v) in tile.iter_mut().zip(sheet.iter()) {
                        *t = (*t).max(*v);
                    }
                }
                if s.is_empty() {
                    far.sheets[l].remove(&col);
                }
            }
            columns::write_level_tile(&self.queue, &self.level_columns, w, l as u32, col, &tile);
            self.sun_terms()
                .written(super::sun_term::SunTile { layer: k, col }, &tile);
            far.stats.columns_written += 1;
            if self.far_time_spent(from) {
                far.dirty_columns.extend(cols);
                return;
            }
        }
    }

    /// One `Cells` clip chunk's record and slots, as a full chunk's with no band; returns its
    /// table entry. On a failure what it took is freed.
    fn upload_clip_record(
        &mut self,
        ch: &svet_world::layout::Chunk,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<u32, GpuWorldError> {
        let rec = self.recs.alloc(self.pool.layout.reserved_records)?;
        let base = rec as usize * RECORD_WORDS;
        self.recs.entries[base..base + RECORD_WORDS].fill(0);
        for i in 0..CHUNK_BRICKS {
            if let Err(e) = self.upload_brick(
                ChunkCoord([0; 3]),
                i,
                base + ENTRY_WORD + i,
                ch.brick(i),
                None,
                enc,
                st,
            ) {
                self.free_record(rec);
                return Err(e);
            }
        }
        let empty = self.recs.write_bits(base);
        self.stage_record(rec, enc, st);
        st.bytes += RECORD_BYTES;
        Ok(rec | if empty { EMPTY_BIT } else { 0 })
    }
}

/// A `Cells` clip chunk's quads meshed alone, as a stream worker meshes it.
fn mesh_alone(world: &World, chunk: &ClipChunk) -> Vec<[u32; 2]> {
    let table = world.materials();
    let mut quads = Vec::new();
    mesh_chunk(
        chunk,
        |_, _| None,
        |id| id != AIR && !table.is_translucent(id),
        &mut quads,
    );
    quads
}

/// A uniform solid clip chunk's draw: one quad a side over the whole side, of material `m`
/// (`far_raster.wgsl`'s layout). Each is a side quad, so the vertex stage draws it only toward
/// a neighbour that is `Cells` or uniform air.
fn uniform_quads(m: MaterialId) -> [[u32; 2]; 6] {
    std::array::from_fn(|face| {
        let along = if face % 2 == 1 { 63 } else { 0 };
        [
            along << (6 * (face as u32 / 2)) | (face as u32) << 18 | 63 << 21,
            u32::from(m) | 63 << 16,
        ]
    })
}

/// The six clip chunks beside `at` on its level.
fn beside(at: ClipCoord) -> [ClipCoord; 6] {
    std::array::from_fn(|i| {
        let mut c = at.chunk.0;
        c[i / 2] += if i % 2 == 0 { -1 } else { 1 };
        ClipCoord::new(at.level, c)
    })
}

/// Whether table entry `e` is a clip chunk its neighbour shows a side to: `Cells`, uniform
/// air or uniform translucent; not absent and not uniform solid (`far_raster.wgsl`'s vertex
/// stage reads the same).
fn shows_a_side(e: u32) -> bool {
    e != ABSENT && (e & CLIP_UNIFORM_BIT == 0 || e & EMPTY_BIT != 0)
}

/// Whether uniform solid clip chunk `at` draws: some neighbour inside its level's window of
/// edge `w` has a table entry that [`shows_a_side`].
fn uniform_drawn(far: &FarState, at: ClipCoord, w: i32) -> bool {
    let min = far.min[usize::from(at.level) - 1];
    beside(at)
        .iter()
        .any(|n| in_window(n.chunk.0, min, w) && shows_a_side(far.table[slot_of(*n, w) as usize]))
}

/// The quads the far field draws for clip chunk `at` as `world` holds it: a `Cells` one meshed
/// alone, a uniform solid one its six fixed quads when a neighbour `world` holds is `Cells` or
/// uniform air; none when `world` holds no `at`.
pub(crate) fn clip_quads(world: &World, at: ClipCoord) -> Option<usize> {
    let chunk = world.clip(at)?;
    let table = world.materials();
    let air = |m: MaterialId| m == AIR || table.is_translucent(m);
    Some(match &*chunk {
        ClipChunk::Cells(_) => mesh_alone(world, &chunk).len(),
        ClipChunk::Uniform(m) if air(*m) => 0,
        ClipChunk::Uniform(_) => {
            let shown = beside(at).iter().any(|n| {
                world
                    .clip(*n)
                    .is_some_and(|c| !matches!(&*c, ClipChunk::Uniform(m) if !air(*m)))
            });
            if shown { 6 } else { 0 }
        }
    })
}

/// The quads the pool's range for a mesh of `n` quads takes; none past its largest bin.
pub(crate) fn range_quads(n: u32) -> Option<u32> {
    QuadRanges::bin(n).map(bin_quads)
}

/// Clip chunk `at`'s draw and level table index: its level's window of `w^3` entries, its
/// coordinate wrapped per axis.
fn slot_of(at: ClipCoord, w: i32) -> u32 {
    let wr = at.chunk.0.map(|c| c.rem_euclid(w));
    let cube = (w * w * w) as u32;
    (u32::from(at.level) - 1) * cube + (wr[0] + w * (wr[1] + w * wr[2])) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every quad count up to the largest bin takes the smallest bin whose range holds it, and
    /// that range is at most a quarter over it (8 quads at the smallest bins); past the largest
    /// bin there is none.
    #[test]
    fn a_quad_range_is_the_smallest_bin_that_holds_it() {
        assert_eq!(
            (0..9).map(bin_quads).collect::<Vec<_>>(),
            [8, 10, 12, 14, 16, 20, 24, 28, 32]
        );
        let last = bin_quads(QUAD_BINS - 1);
        assert_eq!(last, 7_340_032);
        let mut ns: Vec<u32> = (1..=1 << 16).collect();
        ns.extend((0..QUAD_BINS).flat_map(|b| {
            let q = bin_quads(b);
            [q - 1, q, q + 1]
        }));
        for n in ns.into_iter().filter(|&n| n <= last) {
            let b = QuadRanges::bin(n).unwrap_or_else(|| panic!("{n} has a bin"));
            let size = bin_quads(b);
            assert!(size >= n, "{n}: bin {b} holds {size}");
            assert!(
                b == 0 || bin_quads(b - 1) < n,
                "{n}: bin {b} is not the smallest"
            );
            assert!(4 * u64::from(size) <= 5 * u64::from(n) + 32, "{n}: {size}");
        }
        assert_eq!(QuadRanges::bin(last + 1), None);
        assert_eq!(QuadRanges::bin(u32::MAX), None);
    }

    /// A uniform solid chunk's fixed quads: one a face, each over its whole side of the chunk
    /// (cell 0 toward minus, 63 toward plus, 64 by 64 cells) and of the chunk's material, so
    /// together they bound the chunk.
    #[test]
    fn a_uniform_chunks_quads_are_its_six_sides() {
        let quads = uniform_quads(7);
        for (face, q) in quads.iter().enumerate() {
            assert_eq!((q[0] >> 18) & 7, face as u32);
            let c = [q[0] & 63, (q[0] >> 6) & 63, (q[0] >> 12) & 63];
            let mut want = [0; 3];
            want[face / 2] = if face % 2 == 1 { 63 } else { 0 };
            assert_eq!(c, want, "face {face}");
            assert_eq!(((q[0] >> 21) & 63, (q[1] >> 16) & 63), (63, 63));
            assert_eq!(q[1] & 0xFFFF, 7);
            assert_eq!(
                quad_bounds(&[*q])[1][face / 2] - quad_bounds(&[*q])[0][face / 2],
                0
            );
        }
        assert_eq!(quad_bounds(&quads), [[0; 3], [64; 3]]);
    }

    /// A side shows toward `Cells`, uniform air and a uniform translucent chunk; not toward an
    /// absent or a uniform solid one.
    #[test]
    fn a_side_shows_toward_cells_and_air_only() {
        assert!(shows_a_side(5));
        assert!(shows_a_side(5 | EMPTY_BIT));
        assert!(shows_a_side(EMPTY_BIT));
        assert!(shows_a_side(CLIP_UNIFORM_BIT | EMPTY_BIT | 9));
        assert!(!shows_a_side(CLIP_UNIFORM_BIT | 9));
        assert!(!shows_a_side(ABSENT));
    }

    /// A pool filled with a seeded spread of meshes (8 to 40 000 quads, log-uniform) refuses
    /// only a range past its capacity, and by then holds live at least four fifths of what its
    /// ranges took. Released ranges serve the same counts again without moving the cursor, and
    /// the live count goes back to zero.
    #[test]
    fn the_quad_pool_fills_to_its_capacity_within_a_quarter() {
        const CAPACITY: u32 = 4_000_000;
        let mut r = QuadRanges::new(CAPACITY);
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut held = Vec::new();
        let refused = loop {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let t = (seed >> 11) as f64 / (1u64 << 53) as f64;
            let n = (8.0 * 5000f64.powf(t)) as u32;
            match r.alloc(n) {
                Some(first) => held.push((first, n)),
                None => break n,
            }
        };
        let size = bin_quads(QuadRanges::bin(refused).expect("a bin"));
        assert!(r.top + size > CAPACITY, "refused {refused} with room");
        let live: u64 = held.iter().map(|&(_, n)| u64::from(n)).sum();
        assert_eq!(r.live, live);
        assert!(5 * live >= 4 * u64::from(r.top), "live {live} of {}", r.top);
        let top = r.top;
        for &(first, n) in &held {
            r.release(first, n);
        }
        assert_eq!(r.live, 0);
        for &(_, n) in held.iter().rev() {
            assert!(r.alloc(n).is_some(), "{n}");
        }
        assert_eq!(r.top, top);
    }
}
