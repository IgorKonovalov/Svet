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
//! [`GpuWorldConfig::clip_quads`]), handed out in bins' ranges best fit from free ranges
//! that merge at a release ([`QuadRanges`]), and never grown. Beside them one index buffer,
//! `0 1 2 0 2 3` past each quad's first corner, holds the largest mesh written ([`pool::QuadIndices`]),
//! grown here as a larger mesh arrives, never in the frame; a draw takes a run of it from the
//! base vertex four times the run's first quad, so the pool is held under `i32::MAX / 4` quads
//! ([`pool::pool_capacity`]). A clip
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
//! at least one of each a sync. A uniform clip chunk that draws nothing as it arrives (air, a
//! translucent material, or solid with no neighbour to show a side to) never enters the
//! queue: its entry is written by the sync that finds it, outside both budgets (ADR-0116).

use super::columns::{self, ClipSheet, LevelColumnCache};
use super::*;
use crate::far_mesh::{directions, mesh_chunk};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::stream::StreamView;

/// The table entry bit of a uniform solid clip chunk; its material is under `MATERIAL_MASK`.
pub const CLIP_UNIFORM_BIT: u32 = 1 << 31;

/// Number of clip levels (`1..=CLIP_LEVELS`).
pub(super) const N_LEVELS: usize = svet_world::lod::CLIP_LEVELS as usize;
/// Switch array length: one start per clip level plus the outer `far_limit` at index `5`.
pub(super) const SWITCH_LEN: usize = N_LEVELS + 1;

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

/// A meshed chunk as the raster pass draws it: its quads by direction, its draw (the instance,
/// its level table entry's index), its level, its clip chunk coordinate and its box in voxels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawChunk {
    pub(crate) first: u32,
    /// The end of each direction's quads past `first`, in sign-major run order
    /// (`slot = 3 * dir + axis`, `[-X, -Y, -Z, +X, +Y, +Z]`); `ends[5]` is the count.
    pub(crate) ends: [u32; 6],
    /// Per sign-major slot (`slot = 3 * dir + axis`), the plane (voxels on its axis) its faces
    /// must be seen past: a `+` direction's lowest face plane, a `-` direction's highest.
    pub(crate) plane: [f32; 6],
    pub(crate) slot: u32,
    pub(crate) level: u8,
    pub(crate) chunk: [i32; 3],
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
}

/// What refused a clip chunk's upload: [`FarStats::refused`]'s index.
#[derive(Clone, Copy, Debug)]
enum Refusal {
    Records = 0,
    Quads = 1,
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

/// A queued clip chunk's place in the upload order, the streamer's order of its clip jobs
/// (ADR-0116, Plan 0161): in view first, then the coarser level first, then exact camera
/// frustum before turn margin (or casters after the coarsest level in view, ADR-0119), then
/// in a finer level the ring before the fallback, then nearest the focus first.
#[cfg(test)]
type OrderKey = (bool, std::cmp::Reverse<u8>, u8, bool, u64);

/// What the upload order was keyed against: the focus chunk, the switch's bits, the view and
/// the levels drawn.
type OrderAt = ([i32; 3], [u32; SWITCH_LEN], Option<StreamView>, u8);

/// Clip chunk `at`'s [`OrderKey`]: outside the view by the streamer's own test (in view
/// with no view set), unless it is a caster (the coarsest level inside the view's sweep, the
/// streamer's own test again); inside each in-view level, exact-frustum chunks (`band = 0`)
/// ahead of turn-margin chunks (`band = 1`) ahead of coarsest casters (`band = 2`); fallback
/// when it is finer than the coarsest level and its farthest corner lies inside its level's
/// start; by its centre's squared distance from the focus chunk's centre.
#[cfg(test)]
fn order_key(at: ClipCoord, (focus, switch, view, levels): OrderAt) -> OrderKey {
    let f = focus.map(|c| f64::from(c) * 64.0 + 32.0);
    let span = at.span() as f64;
    let lo = at.min_voxel();
    let d2: f64 = (0..3)
        .map(|a| (lo[a] as f64 + span / 2.0 - f[a]).powi(2))
        .sum();
    let far_corner = d2.sqrt() + span * 0.5 * 3f64.sqrt();
    let start = f64::from(f32::from_bits(switch[usize::from(at.level) - 1]));
    let focus = svet_world::ChunkCoord(focus);
    let in_frustum = view.is_none_or(|v| v.frustum_holds_clip(focus, at));
    let in_cone = in_frustum || view.is_none_or(|v| v.holds_clip(focus, at));
    let unseen = !in_cone;
    let caster = unseen && at.level >= levels && view.is_some_and(|v| v.sweeps_clip(focus, at));
    let band = if caster {
        2
    } else if !unseen && !in_frustum {
        1
    } else {
        0
    };
    let fallback = at.level < levels && far_corner < start;
    (
        unseen && !caster,
        std::cmp::Reverse(at.level),
        band,
        fallback,
        d2 as u64,
    )
}

/// One level's clip chunk columns: each its clip chunks' sheets by chunk height.
type ColumnSheets = HashMap<[i32; 2], BTreeMap<i32, ClipSheet>>;

/// The far field the mirror holds.
pub(crate) struct FarState {
    pub(crate) levels: u8,
    /// Each level's window minimum, in that level's clip chunks.
    pub(crate) min: [[i32; 3]; N_LEVELS],
    /// Whether each level's window has been placed.
    placed: [bool; N_LEVELS],
    pub(crate) mesh: Option<MeshPool>,
    /// Where levels 1 to 5 start along a ray and the far limit (index 5), voxels: the queue's order.
    switch: [f32; SWITCH_LEN],
    /// The view the queue's order is keyed for: the streamer's own, as its last events gave
    /// it ([`StreamEvents::view`]), so both sides fill in one order (ADR-0116).
    view: Option<StreamView>,
    held: HashMap<ClipCoord, Held>,
    /// Pending clip chunks partitioned per clip level (`[L1..=L5]`).
    pending: [HashSet<ClipCoord>; N_LEVELS],
    /// Per level, count of pending clip chunks in each `[x, y]` column for `O(1)` empty-column
    /// skips in `column_marked` / `restale_marks`.
    pending_cols: [HashMap<[i32; 2], u32>; N_LEVELS],
    /// Coarse level/distance ring-bucketed upload order replacing `BTreeSet` rebuilds (ADR-0143).
    order: order::FarOrder,
    /// The clip chunks queued since the last sync, in `pending` and not yet in `order`: the
    /// next sync writes the entries that cost no upload and pushes the rest into `order`.
    arrived: Vec<ClipCoord>,
    /// Clip chunks a test holds out of the mirror (`debug::hold_clip`): pending, never uploaded.
    held_back: HashSet<ClipCoord>,
    /// Worker-precomputed `Cells` clip meshes partitioned per clip level (`[L1..=L5]`).
    prepared: [ClipMeshes; N_LEVELS],
    /// Per level, per clip chunk column: the sheets of its clip chunks by chunk height.
    sheets: [ColumnSheets; N_LEVELS],
    /// Per wrapped tile slot across all five levels: last uploaded `level_columns` version
    /// and column identity so unchanged arrivals skip GPU tile writes (Plan 0161 Phase 3).
    column_cache: LevelColumnCache,
    dirty_columns: BTreeSet<(u8, [i32; 2])>,
    /// Columns whose drawn clip chunk uploaded in this sync (Plan 0145 Phase 5): flushed in the
    /// same sync ahead of the time-budgeted backlog.
    uploaded_columns: HashSet<(u8, [i32; 2])>,
    /// Columns whose drawn clip chunk was freed in-window: flushed ahead of `dirty_columns`
    /// inside `sync_budget_time` (ADR-0143).
    urgent_columns: BTreeSet<(u8, [i32; 2])>,
    /// The levels' table entries as the GPU holds them after the next flush.
    table: Vec<u32>,
    table_dirty: Vec<u32>,
    /// Whether an entry of the coarsest level inside the far limit's ball is absent
    /// ([`GpuWorld::far_absent`]), a cached witness cell for `O(1)` re-checks, the focus chunk
    /// it was evaluated at, and whether the table, focus or limit changed since it was read.
    absent: bool,
    absent_witness: Option<ClipCoord>,
    absent_focus: [i32; 3],
    absent_stale: bool,
    /// Set when `scroll` deferred a finer level's window move to the next sync on `sync_budget_time`.
    scroll_deferred: bool,
    /// The level windows' radius in clip chunks (`GpuWorldConfig::clip_window`).
    radius: i32,
    /// The streamer's coarsest clip ball radius ([`StreamEvents::clip_ball`]): the clip chunks
    /// the coarsest level holds at rest about the window's centre.
    ball: Option<i32>,
    /// The streamer's inner clip ball radius ([`StreamEvents::clip_ball_inner`]): the clip
    /// chunks levels `1..levels` hold at rest (`None` falls back to `ball`, ADR-0142).
    ball_inner: Option<i32>,
    /// Held clip chunks that carry drawable geometry (`Cells` or exposed uniform solid) whose
    /// `MeshPool` draw was evicted because they lie past `far_limit` or wholly inside a finer
    /// level's mirrored ring (ADR-0142).
    pub(super) suppressed: HashSet<ClipCoord>,
    /// Parent clip chunks whose finer child just became mirrored (`ABSENT -> PRESENT`) and may
    /// now release their `MeshPool` draw.
    pub(in crate::gpu_world) evict_check: HashSet<ClipCoord>,
    /// Parent clip chunks whose finer child just became `ABSENT` and may need their suppressed
    /// `MeshPool` draw restored before `flush_far`.
    pub(in crate::gpu_world) restore_check: HashSet<ClipCoord>,
    /// Focus chunk, switch bits and near-window minimum at the last full `MeshPool` eviction
    /// reconciliation pass.
    last_draw_focus: [i32; 3],
    last_draw_switch: [u32; SWITCH_LEN],
    last_near_min: [i32; 3],
    /// Per level tile (level `k`'s at `(k - 1) W^2` plus its wrapped column), its absent mark
    /// as the GPU holds it after the next flush: 1 while a clip chunk of its column that the
    /// level holds at rest is absent ([`GpuWorld::column_marked`]).
    marks: Vec<u32>,
    /// Marks changed since the last flush, by index; `marks_all` writes every one.
    marks_dirty: Vec<u32>,
    marks_all: bool,
    /// Per level, whether every column's mark is read again at the next flush: the window
    /// moved or the ball changed.
    marks_stale: [bool; N_LEVELS],
    /// Per-level resumable column cursor inside `restale_marks` when sliced by `sync_budget_time`.
    marks_cursor: [usize; N_LEVELS],
    /// Whether `upload_queue` already flushed a drawn clip chunk's column in this sync.
    flushed_uploaded_this_sync: bool,
    /// Resident far clip chunks holding at least one `LIQUID` material (Plan 0190 Phase 2).
    pub(crate) liquid_chunks: HashSet<ClipCoord>,
    /// Uploaded clean `ClipChunk::Cells` generations awaiting column-cache flush before
    /// compacting to `ClipChunk::Uploaded` in `World::clips` (`ADR-0152`).
    pub(super) awaiting_release: HashMap<ClipCoord, u64>,
    stats: FarStats,
}

impl FarState {
    /// CPU evaluation of `mirror.wgsl::level_column_top(x)` over levels `1..=levels`.
    pub(crate) fn level_cell_top(&self, x: [i32; 2], levels: u32, w: i32) -> i32 {
        if levels == 0 || w <= 0 {
            return columns::COLUMN_NONE;
        }
        for k in 1..=levels {
            let l = (k - 1) as usize;
            let s = 6 + k;
            let chunk = [x[0] >> s, x[1] >> s];
            let rel = [chunk[0] - self.min[l][0], chunk[1] - self.min[l][1]];
            if rel[0] < 0 || rel[1] < 0 || rel[0] >= w || rel[1] >= w {
                continue;
            }
            let base = [chunk[0] << s, chunk[1] << s];
            let cs = k + 1;
            let local = [(x[0] - base[0]) >> cs, (x[1] - base[1]) >> cs];
            let idx = (local[0] + columns::COLUMN_CELLS * local[1]) as usize;
            if let Some(col_sheets) = self.sheets[l].get(&chunk) {
                for sheet in col_sheets.values().rev() {
                    match sheet {
                        columns::ClipSheet::Uniform(top, _) => return *top,
                        columns::ClipSheet::Cells(tops, _) => {
                            if tops[idx] != columns::COLUMN_NONE {
                                return tops[idx];
                            }
                        }
                    }
                }
            }
            return columns::COLUMN_NONE;
        }
        columns::COLUMN_NONE
    }

    /// Total pending clip chunks across all clip levels.
    pub(super) fn pending_len(&self) -> usize {
        self.pending.iter().map(HashSet::len).sum()
    }

    /// Pending count for every work queue counted in `GpuWorld::far_pending` and `FarStats::pending`.
    pub(super) fn total_pending(&self) -> u64 {
        let restale_unfinished = (0..usize::from(self.levels))
            .filter(|&l| self.marks_stale[l] && self.placed[l])
            .count();
        (self.pending_len()
            + self.dirty_columns.len()
            + self.urgent_columns.len()
            + self.uploaded_columns.len()
            + restale_unfinished
            + usize::from(self.scroll_deferred)) as u64
    }

    /// Whether clip chunk `at` is currently pending an upload.
    pub(super) fn pending_contains(&self, at: ClipCoord) -> bool {
        let l = usize::from(at.level).saturating_sub(1);
        l < N_LEVELS && self.pending[l].contains(&at)
    }

    /// Iterates every pending clip chunk across all levels.
    pub(super) fn iter_pending(&self) -> impl Iterator<Item = ClipCoord> + '_ {
        self.pending.iter().flat_map(|s| s.iter().copied())
    }

    /// Queues clip chunk `at` for an upload; the next sync places it (`far/free.rs`).
    pub(super) fn pend(&mut self, at: ClipCoord) {
        let l = usize::from(at.level).saturating_sub(1);
        if l >= N_LEVELS {
            return;
        }
        if self.pending[l].insert(at) {
            let col = [at.chunk.0[0], at.chunk.0[1]];
            *self.pending_cols[l].entry(col).or_default() += 1;
            self.arrived.push(at);
            if !self.held.contains_key(&at) && !self.in_ball(at) {
                self.dirty_columns.insert((at.level, col));
            }
        }
    }

    /// Effective ball radius for clip level `k`: inner levels (`k < levels`) use `ball_inner`
    /// when set, coarsest level uses `ball` (ADR-0142).
    pub(super) fn ball_for(&self, k: u8) -> Option<i32> {
        if k < self.levels {
            self.ball_inner.or(self.ball)
        } else {
            self.ball
        }
    }

    /// Whether clip chunk `at` lies in its level's ball at rest ([`FarState::ball_for`]) about
    /// the level window's centre; false with no ball.
    fn in_ball(&self, at: ClipCoord) -> bool {
        let Some(r) = self.ball_for(at.level) else {
            return false;
        };
        let min = self.min[usize::from(at.level) - 1];
        let d2: i64 = (0..3)
            .map(|a| i64::from(at.chunk.0[a] - (min[a] + self.radius)).pow(2))
            .sum();
        d2 <= i64::from(r).pow(2)
    }

    /// Takes clip chunk `at` off the upload queue; stale bucket entries skip lazily on pop.
    fn unpend(&mut self, at: ClipCoord) {
        let l = usize::from(at.level).saturating_sub(1);
        if l < N_LEVELS && self.pending[l].remove(&at) {
            let col = [at.chunk.0[0], at.chunk.0[1]];
            if let std::collections::hash_map::Entry::Occupied(mut e) =
                self.pending_cols[l].entry(col)
            {
                if *e.get() <= 1 {
                    e.remove();
                } else {
                    *e.get_mut() -= 1;
                }
            }
        }
    }

    /// Marks level `l`'s absent-mark scan stale and resets its resumable column cursor.
    pub(super) fn mark_level_stale(&mut self, l: usize) {
        self.marks_stale[l] = true;
        self.marks_cursor[l] = 0;
    }
}

/// The far field's counts as the mirror holds it (`debug::far_stats`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FarStats {
    /// Clip levels drawn.
    pub levels: u8,
    /// Per level: `Cells` clip chunks held (a record each).
    pub cells: [u32; N_LEVELS],
    /// Per level: uniform solid clip chunks held.
    pub solid: [u32; N_LEVELS],
    /// Per level: uniform air clip chunks held.
    pub air: [u32; N_LEVELS],
    /// Clip chunks waiting for an upload and column tiles waiting for a write.
    pub pending: u64,
    /// Clip chunks uploaded from the queue since the mirror started.
    pub uploaded: u64,
    /// Uniform clip chunks whose entries were written outside the sync's budgets since the
    /// start: they drew nothing as they arrived.
    pub free: u64,
    /// Of the uploaded clip chunks, those whose mesh came from a stream worker.
    pub worker_meshes: u64,
    /// Clip chunks meshed on the render thread since the start: `Cells` ones uploaded with
    /// no worker's mesh. A uniform chunk is never meshed.
    pub meshed: u64,
    /// Column tiles written since the start.
    pub columns_written: u64,
    /// Syncs whose clip uploads stopped at a full record list or quad pool.
    pub deferred_syncs: u64,
    /// Refusals since the start: an upload by the records, an upload by the quad pool, and a
    /// uniform solid chunk's draw beside a changed neighbour by the quad pool.
    pub refused: [u64; 3],
    /// The pool's free quads by bin: each bin's range in quads and the free quads in ranges
    /// of that bin (a free range under the largest bin it holds), bins with none left out;
    /// the room past the cursor is the capacity less `pool_quads[1]`.
    pub pool_free: Vec<[u64; 2]>,
    /// Syncs whose clip uploads stopped with chunks still queued because the far field's
    /// part had spent the sync's time budget, and because the sync's byte budget was spent.
    pub stopped: [u64; 2],
    /// Window moves, levels 1 to 5.
    pub moves: [u64; N_LEVELS],
    /// Quads drawn per level.
    pub quads: [u64; N_LEVELS],
    /// Quads the pool holds live, the quads its ranges took (live, the bins' rounding and the
    /// free ranges), and its reserved capacity.
    pub pool_quads: [u64; 3],
    /// Bytes of the levels' column tiles with their mips, and of their prefiltered store.
    pub column_bytes: u64,
    /// Bytes of the level tables and of their tiles' absent marks.
    pub table_bytes: u64,
    /// Bytes of the quad pool and the chunk entries, reserved, and of the shared index buffer.
    pub mesh_bytes: u64,
}

/// The workers' meshes of the clip chunks the world holds, by clip chunk, until uploaded.
pub(crate) type ClipMeshes = HashMap<ClipCoord, std::sync::Arc<ClipMesh>>;

/// A `Cells` clip chunk's quads, opaque brick masks and column sheet precomputed on a stream
/// worker ([`ClipMeshPrep`]) so `sync_far` avoids per-brick scans on the render thread.
pub(crate) struct ClipMesh {
    pub(crate) quads: Vec<[u32; 2]>,
    pub(crate) flags_key: u64,
    pub(crate) has_liquid: bool,
    pub(crate) non_empty_bricks: [u64; CHUNK_BRICKS / 64],
    pub(crate) mixed_bricks: [u64; CHUNK_BRICKS / 64],
    pub(crate) mixed_masks: Vec<[u32; UNIT_WORDS]>,
    pub(super) sheet: Option<ClipSheet>,
}

/// The stream workers' clip hook: each `Cells` clip chunk a worker generates is meshed alone
/// there ([`svet_world::stream::ChunkPrep::prepare_clip`]); the mirror takes the mesh from
/// [`svet_world::StreamEvents::clip_prepared`] in [`GpuWorld::apply_events`].
#[derive(Clone)]
pub(crate) struct ClipMeshPrep {
    flags: std::sync::Arc<MaterialFlags>,
}

impl ClipMeshPrep {
    pub(crate) fn new(materials: &svet_world::MaterialTable) -> Self {
        let mut flags = MaterialFlags::new();
        flags.read(materials);
        Self {
            flags: std::sync::Arc::new(flags),
        }
    }

    pub(crate) fn mesh(
        &self,
        at: ClipCoord,
        chunk: &ClipChunk,
    ) -> Option<svet_world::stream::Prepared> {
        let ClipChunk::Cells(ch) = chunk else {
            return None;
        };
        let mut quads = Vec::new();
        let o = &self.flags.opaque;
        let l = &self.flags.liquid;
        mesh_chunk(
            chunk,
            |_, _| None,
            |m| o.get(usize::from(m)).copied().unwrap_or(false),
            |m| l.get(usize::from(m)).copied().unwrap_or(false),
            &mut quads,
        );
        let mut non_empty_bricks = [0u64; CHUNK_BRICKS / 64];
        let mut mixed_bricks = [0u64; CHUNK_BRICKS / 64];
        let mut mixed_masks = Vec::new();
        let mut has_liquid = false;
        for i in 0..CHUNK_BRICKS {
            let brick = ch.brick(i);
            if !has_liquid && self.flags.has_liquid && self.flags.brick_has_liquid(brick) {
                has_liquid = true;
            }
            match self.flags.clip_brick_mask(brick) {
                ClipBrickMask::AllEmpty => {}
                ClipBrickMask::AllOpaque => {
                    non_empty_bricks[i / 64] |= 1u64 << (i % 64);
                }
                ClipBrickMask::Mask(words) => {
                    non_empty_bricks[i / 64] |= 1u64 << (i % 64);
                    mixed_bricks[i / 64] |= 1u64 << (i % 64);
                    mixed_masks.push(words);
                }
            }
        }
        let sheet = columns::clip_sheet(at.level, at.chunk.0[2], chunk, &self.flags);
        Some(svet_world::stream::Prepared(std::sync::Arc::new(
            ClipMesh {
                quads,
                flags_key: self.flags.key,
                has_liquid,
                non_empty_bricks,
                mixed_bricks,
                mixed_masks,
                sheet,
            },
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

/// A `Cells` clip chunk's quads meshed alone, as a stream worker meshes it.
fn mesh_alone(world: &World, chunk: &ClipChunk) -> Vec<[u32; 2]> {
    let table = world.materials();
    let mut quads = Vec::new();
    mesh_chunk(
        chunk,
        |_, _| None,
        |id| id != AIR && !table.is_translucent(id),
        |id| table.is_liquid(id),
        &mut quads,
    );
    quads
}

/// A uniform solid clip chunk's draw: one quad a side over the whole side, of material `m`
/// (`far_raster.wgsl`'s layout), in sign-major run order `[-X, -Y, -Z, +X, +Y, +Z]`. Each is a
/// side quad, so the vertex stage draws it only toward a neighbour that is `Cells` or uniform air.
fn uniform_quads(m: MaterialId) -> [[u32; 2]; 6] {
    std::array::from_fn(|slot| {
        let (axis, dir) = (slot % 3, slot / 3);
        let face = (2 * axis + dir) as u32;
        let along = if dir == 1 { 63 } else { 0 };
        [
            along << (6 * axis as u32) | face << 18 | 63 << 21,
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

mod draws;
mod flush;
mod free;
mod order;
mod pool;
mod ranges;
mod readings;
pub(crate) mod skirt;
mod sync;
pub(crate) use pool::MeshPool;
#[cfg(test)]
use pool::{QuadIndices, pool_capacity};
use ranges::{QuadRanges, bin_quads};
pub(crate) use readings::{clip_quad_words, clip_quads};
#[cfg(test)]
mod tests;
