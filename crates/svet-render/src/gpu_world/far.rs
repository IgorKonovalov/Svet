//! The far field in the mirror (ADR-0028, ADR-0095): three level windows that scroll with the
//! focus, the pool of quads the raster pass draws, and the levels' column tiles with the sun
//! term beside them (ADR-0112).
//!
//! The chunk table holds, past the near window's entries, one window of `W^3` entries a level,
//! `W = 2 clip_window + 1` clip chunks on an edge around the focus's clip chunk of that level,
//! indexed by the coordinate modulo `W` per axis (`far_field.wgsl`). An entry is `ABSENT`,
//! `EMPTY_BIT` alone for uniform air, `CLIP_UNIFORM_BIT` with the material for a uniform solid
//! clip chunk (no record), or the record of a `Cells` clip chunk, written as a full chunk's from
//! the clip chunk's bricks, with `EMPTY_BIT` when no brick holds a solid cell. Clip records come
//! from the records the mirror reserves, [`GpuWorldConfig::clip_records`] of them past the near
//! window's, and their slots from the shared bins.
//!
//! A window moves when the focus's clip chunk of its level changes: the entries leaving are
//! freed (record, slots, quads) and the entries entering are written absent, then queued from
//! the clip chunks the world holds there. A clip chunk the stream loads or the overlay patches
//! is queued; one it evicts is freed. The syncs upload the queue after the near window's
//! chunks, the ring first (clip chunks its level draws: some point past the level's start)
//! and then the fallback (wholly inside the finer level's start), each nearest first, under
//! the sync's byte budget; one that does not fit the records or the quad pool waits.
//!
//! The quads live in one buffer reserved at the mirror's creation (ADR-0013,
//! [`GpuWorldConfig::clip_quads`]), handed out in power-of-two bins and never grown. A clip
//! chunk's draw is its table entry's index, so the chunk entries need no allocator. A `Cells`
//! clip chunk is meshed alone (its neighbours as air: the faces at its sides are drawn, hidden
//! by the neighbour where it is solid) on the stream worker that generated it
//! ([`ClipMeshPrep`], `StreamEvents::clip_prepared`), or here when no mesh came with it (a
//! world generated in place, an overlay patch). A uniform solid clip chunk is meshed here
//! against its neighbours as resident, and again when one of them comes or goes.

use super::columns::{self, SHEET_CELLS};
use super::*;
use crate::far_mesh::mesh_chunk;
use std::collections::{BTreeMap, HashMap, HashSet};
use svet_world::lod::{ClipChunk, ClipCoord};

/// The table entry bit of a uniform solid clip chunk; its material is under [`MATERIAL_MASK`].
pub const CLIP_UNIFORM_BIT: u32 = 1 << 31;

/// The smallest quad bin: bin `b` holds ranges of `QUAD_BIN_MIN << b` quads.
const QUAD_BIN_MIN: u32 = 8;
/// Quad bins: the largest range is `QUAD_BIN_MIN << (QUAD_BINS - 1)` quads.
const QUAD_BINS: usize = 20;
/// Bytes of one quad.
const QUAD_BYTES: u64 = 8;
/// Bytes of one chunk entry.
const CHUNK_ENTRY_BYTES: u64 = 16;

/// A meshed chunk as the raster pass draws it: its quads, its draw (the instance, its level
/// table entry's index), its level and its box in voxels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawChunk {
    pub(crate) first: u32,
    pub(crate) quads: u32,
    pub(crate) slot: u32,
    pub(crate) level: u8,
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
}

/// The quads on the GPU: the pool reserved once, its bins, and the draws.
pub(crate) struct MeshPool {
    pub(crate) quads: wgpu::Buffer,
    pub(crate) chunks: wgpu::Buffer,
    /// The draws by slot.
    pub(crate) draws: BTreeMap<u32, DrawChunk>,
    capacity: u32,
    top: u32,
    free: [Vec<u32>; QUAD_BINS],
    live: u64,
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
            capacity,
            top: 0,
            free: Default::default(),
            live: 0,
        }
    }

    /// The bin of a range of `n` quads.
    fn bin(n: u32) -> Option<usize> {
        let b = n
            .div_ceil(QUAD_BIN_MIN)
            .next_power_of_two()
            .trailing_zeros() as usize;
        (b < QUAD_BINS).then_some(b)
    }

    /// A range of `n` quads, or none when the pool has no room.
    fn alloc(&mut self, n: u32) -> Option<u32> {
        let b = Self::bin(n)?;
        let size = QUAD_BIN_MIN << b;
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

    fn release(&mut self, d: &DrawChunk) {
        let b = Self::bin(d.quads).expect("an allocated range has a bin");
        self.free[b].push(d.first);
        self.live -= u64::from(d.quads);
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
    remesh: HashSet<ClipCoord>,
    prepared: HashMap<ClipCoord, std::sync::Arc<ClipMesh>>,
    /// Per level, per clip chunk column: the sheets of its clip chunks by chunk height.
    sheets: [ColumnSheets; 3],
    dirty_columns: HashSet<(u8, [i32; 2])>,
    /// The levels' table entries as the GPU holds them after the next flush.
    table: Vec<u32>,
    table_dirty: Vec<u32>,
    stats: FarStats,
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
    /// Clip chunks waiting for an upload.
    pub pending: u64,
    /// Clip chunks uploaded since the mirror started, and of them meshed on a stream worker.
    pub uploaded: u64,
    /// Of the uploaded clip chunks, those whose mesh came from a stream worker.
    pub worker_meshes: u64,
    /// Uniform solid clip chunks meshed again since the start (a neighbour came or went).
    pub remeshed: u64,
    /// Syncs whose clip uploads stopped at a full record list or quad pool.
    pub deferred_syncs: u64,
    /// Window moves, levels 1 to 3.
    pub moves: [u64; 3],
    /// Quads drawn per level.
    pub quads: [u64; 3],
    /// Quads the pool holds live, and its reserved capacity.
    pub pool_quads: [u64; 2],
    /// Bytes of the levels' column tiles with their mips, and of their prefiltered store.
    pub column_bytes: u64,
    /// Bytes of the level tables.
    pub table_bytes: u64,
    /// Bytes of the quad pool and the chunk entries, reserved.
    pub mesh_bytes: u64,
}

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

    /// The far field's counts: what it holds, waits on, and has moved
    /// (`debug::far_stats`).
    pub(crate) fn far_stats(&self) -> Option<FarStats> {
        let f = self.far.as_ref()?;
        let mut s = f.stats.clone();
        s.levels = f.levels;
        s.pending = f.pending.len() as u64;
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
            s.pool_quads = [p.live, u64::from(p.capacity)];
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
            out[l][1] += self.mesh_alone(world, &chunk).len() as u64;
            out[l][2] += self.mesh_beside(world, *at, &chunk).len() as u64;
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
            remesh: HashSet::new(),
            prepared: HashMap::new(),
            sheets: Default::default(),
            dirty_columns: HashSet::new(),
            table,
            table_dirty,
            stats: FarStats::default(),
        });
    }

    /// Frees every record and slot `far` held.
    fn drop_far(&mut self, far: FarState) {
        for h in far.held.values() {
            self.free_clip_record(h.entry);
        }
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
                far.pending.insert(at);
            }
        }
        for &at in &events.clip_evicted {
            far.prepared.remove(&at);
            far.pending.remove(&at);
            self.free_clip(&mut far, at);
        }
        self.far = Some(far);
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
        note_neighbors(far, at);
    }

    /// The far field's part of a sync, after the near window's: the windows moved to the
    /// focus, the queue uploaded ring first, then fallback, under the byte budget, the uniform
    /// chunks whose neighbours changed meshed again, and the table entries and column tiles
    /// written.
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
        self.scroll(&mut far, world);
        self.upload_queue(&mut far, world, enc, st);
        self.remesh_uniform(&mut far, world);
        self.flush_far(&mut far);
        self.far = Some(far);
    }

    /// Moves each level's window to the focus's clip chunk of that level.
    fn scroll(&mut self, far: &mut FarState, world: &World) {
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
                    far.pending.insert(at);
                }
            }
        }
    }

    /// Uploads the queued clip chunks, ring first, then fallback, each nearest the focus
    /// first, until the sync's byte budget is spent or the records or the quad pool are full.
    fn upload_queue(
        &mut self,
        far: &mut FarState,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        if far.pending.is_empty() {
            return;
        }
        let f = self.window.focus.0.map(|c| f64::from(c) * 64.0 + 32.0);
        let key = |at: &ClipCoord| {
            let span = at.span() as f64;
            let lo = at.min_voxel();
            let d2: f64 = (0..3)
                .map(|a| (lo[a] as f64 + span / 2.0 - f[a]).powi(2))
                .sum();
            let far_corner = d2.sqrt() + span * 0.5 * 3f64.sqrt();
            let start = f64::from(far.switch[usize::from(at.level) - 1]);
            (far_corner < start, d2 as u64, at.level, at.chunk.0)
        };
        let mut order: Vec<ClipCoord> = far.pending.iter().copied().collect();
        order.sort_unstable_by_key(key);
        let budget = self.cfg.sync_budget_bytes;
        for at in order {
            if st.bytes >= budget {
                break;
            }
            match self.upload_clip(far, world, at, enc, st) {
                Ok(()) => {
                    far.pending.remove(&at);
                }
                Err(()) => {
                    far.stats.deferred_syncs += 1;
                    break;
                }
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
                None => self.mesh_alone(world, &chunk),
            },
            ClipChunk::Uniform(_) => self.mesh_beside(world, at, &chunk),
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
        note_neighbors(far, at);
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
                min: [0, 1, 2].map(|a| (lo[a] + i64::from(qlo[a]) * cell) as f32),
                max: [0, 1, 2].map(|a| (lo[a] + i64::from(qhi[a]) * cell) as f32),
            },
        );
        true
    }

    /// Meshes again the uniform solid clip chunks whose neighbours came or went.
    fn remesh_uniform(&mut self, far: &mut FarState, world: &World) {
        if far.remesh.is_empty() {
            return;
        }
        let w = clip_edge(&self.cfg);
        let mut list: Vec<ClipCoord> = far.remesh.drain().collect();
        list.sort_unstable();
        for at in list {
            let Some(h) = far.held.get(&at).copied() else {
                continue;
            };
            if h.entry & CLIP_UNIFORM_BIT == 0 {
                continue;
            }
            let Some(chunk) = world.clip(at) else {
                continue;
            };
            let quads = self.mesh_beside(world, at, &chunk);
            let slot = slot_of(at, w);
            let pool = far.mesh.as_mut().expect("set_far makes the pool");
            if let Some(d) = pool.draws.remove(&slot) {
                pool.release(&d);
            }
            let draws = !quads.is_empty() && self.write_draw(far, at, slot, &quads);
            far.held.insert(at, Held { draws, ..h });
            far.stats.remeshed += 1;
        }
    }

    /// Writes the changed level table entries, in runs, and the changed column tiles.
    fn flush_far(&mut self, far: &mut FarState) {
        if !far.table_dirty.is_empty() {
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
        let w = clip_edge(&self.cfg);
        let none = [COLUMN_NONE; SHEET_CELLS];
        let mut cols: Vec<(u8, [i32; 2])> = far.dirty_columns.drain().collect();
        cols.sort_unstable();
        for (k, col) in cols {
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
        }
    }

    /// A `Cells` clip chunk's quads meshed alone, as a stream worker meshes it.
    fn mesh_alone(&self, world: &World, chunk: &ClipChunk) -> Vec<[u32; 2]> {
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

    /// A uniform clip chunk's quads against its neighbours as the world holds them (absent is
    /// air).
    fn mesh_beside(&self, world: &World, at: ClipCoord, chunk: &ClipChunk) -> Vec<[u32; 2]> {
        let table = world.materials();
        let mut quads = Vec::new();
        mesh_chunk(
            chunk,
            |axis, dir| {
                let mut c = at.chunk.0;
                c[axis] += if dir == 0 { -1 } else { 1 };
                world.clip(ClipCoord::new(at.level, c))
            },
            |id| id != AIR && !table.is_translucent(id),
            &mut quads,
        );
        quads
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

/// Clip chunk `at`'s draw and level table index: its level's window of `w^3` entries, its
/// coordinate wrapped per axis.
fn slot_of(at: ClipCoord, w: i32) -> u32 {
    let wr = at.chunk.0.map(|c| c.rem_euclid(w));
    let cube = (w * w * w) as u32;
    (u32::from(at.level) - 1) * cube + (wr[0] + w * (wr[1] + w * wr[2])) as u32
}

/// Queues the held uniform neighbours of `at` for a new mesh.
fn note_neighbors(far: &mut FarState, at: ClipCoord) {
    for axis in 0..3 {
        for d in [-1, 1] {
            let mut c = at.chunk.0;
            c[axis] += d;
            let n = ClipCoord::new(at.level, c);
            if far
                .held
                .get(&n)
                .is_some_and(|h| h.entry & CLIP_UNIFORM_BIT != 0)
            {
                far.remesh.insert(n);
            }
        }
    }
}
