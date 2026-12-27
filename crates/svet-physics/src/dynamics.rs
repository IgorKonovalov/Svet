//! `svet_world::Dynamics` implementation for [`BodyWorld`]: `spawn_body`, `detach`, `body_step`
//! and `settle` (ADR-0127).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, RwLock};

use svet_world::grow::SparseBricks;
use svet_world::hash::mix64;
use svet_world::layout::{Brick, Chunk};
use svet_world::{
    AIR, BRICK_EDGE, BodyStepResult, CHUNK_EDGE, CarveBodyResult, CellCoord, ChunkCoord,
    DetachResult, Dynamics, EditError, EditOp, FIXED_ONE, Field, Fixed3, MaterialId, MaterialTable,
    Mode, Prefab, PrefabRegistry, Rot, SettleResult, Shape, SpawnBodyResult, VoxelCoord, World,
    WorldWriter, center_of_voxel,
};

use crate::shape::{
    ANG_SHIFT, BodyShape, LocalBox, Q30_ONE, Q30_SHIFT, QUAT_Q30_IDENTITY, cross64,
    normalize_quat_q30, normalize_vec_q30, rotate_q30, shr_round,
};
use crate::solver::{SolverSettings, SolverStats};
use crate::world::{
    BodyWorld, MAX_BODY_AXIS, MAX_BODY_BRICKS, MAX_BODY_SOLID_VOXELS, MAX_BODY_STEP_TICKS,
};
use crate::{BodyId, BodyKind};

/// Decodes wire `kind` (`0 = Prop`, `1 = Debris`) into [`BodyKind`].
fn decode_body_kind(kind: u8) -> Result<BodyKind, EditError> {
    match kind {
        0 => Ok(BodyKind::Prop),
        1 => Ok(BodyKind::Debris),
        _ => Err(EditError::OutOfRange { what: Field::Coord }),
    }
}

/// Counts non-air written voxels in `prefab`, sorted ascending by material, visiting only
/// written bricks/voxels.
pub(crate) fn prefab_voxel_counts(prefab: &Prefab) -> Vec<(MaterialId, u32)> {
    let mut map: BTreeMap<MaterialId, u32> = BTreeMap::new();
    prefab.for_each_written(|_, m| {
        if m != AIR {
            *map.entry(m).or_insert(0) += 1;
        }
    });
    map.into_iter().collect()
}

/// Rotated inclusive world voxel bounds of `prefab` placed at `(pos, rot, com_local)`.
fn settled_voxel_bounds(
    prefab: &Prefab,
    pos: Fixed3,
    rot: &crate::shape::Mat3Q30,
    com_local: [i64; 3],
) -> ([i32; 3], [i32; 3]) {
    let sz = prefab.size().map(|s| i64::from(s) * FIXED_ONE);
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for mask in 0..8usize {
        let local = [
            if mask & 1 == 0 { 0 } else { sz[0] } - com_local[0],
            if mask & 2 == 0 { 0 } else { sz[1] } - com_local[1],
            if mask & 4 == 0 { 0 } else { sz[2] } - com_local[2],
        ];
        let r = rotate_q30(rot, local);
        for k in 0..3 {
            let w = pos.0[k] + r[k];
            lo[k] = lo[k].min(w);
            hi[k] = hi[k].max(w);
        }
    }
    let vlo = lo.map(|v| v.div_euclid(FIXED_ONE) as i32);
    let vhi = hi.map(|v| (v - 1).div_euclid(FIXED_ONE).max(v.div_euclid(FIXED_ONE)) as i32);
    (vlo, vhi)
}

/// Rotated inclusive world voxel bounds of a local box `[bmin..bmax]` relative to `com_local`
/// placed at `(pos, rot)`, optionally expanded by `pad` voxels on each side.
fn rotated_box_voxel_bounds(
    bmin: [i64; 3],
    bmax: [i64; 3],
    pos: Fixed3,
    rot: &crate::shape::Mat3Q30,
    pad: i32,
) -> ([i32; 3], [i32; 3]) {
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for mask in 0..8usize {
        let local = [
            if mask & 1 == 0 { bmin[0] } else { bmax[0] },
            if mask & 2 == 0 { bmin[1] } else { bmax[1] },
            if mask & 4 == 0 { bmin[2] } else { bmax[2] },
        ];
        let r = rotate_q30(rot, local);
        for k in 0..3 {
            let w = pos.0[k] + r[k];
            lo[k] = lo[k].min(w);
            hi[k] = hi[k].max(w);
        }
    }
    let vlo = lo.map(|v| (v.div_euclid(FIXED_ONE) as i32).saturating_sub(pad));
    let vhi = hi.map(|v| {
        ((v - 1).div_euclid(FIXED_ONE).max(v.div_euclid(FIXED_ONE)) as i32).saturating_add(pad)
    });
    (vlo, vhi)
}

/// Resamples `prefab` at posed `(pos, rot, com_local)` onto resident air voxels in `[vlo..=vhi]`.
/// For compact bodies (`<= 65,536` bbox voxels) scans the bbox directly; for large sparse bodies
/// (e.g. `720`-axis trees or spires) scans only the rotated AABBs of `boxes` so empty air inside
/// the outer bounding box is never iterated.
#[allow(
    clippy::too_many_arguments,
    reason = "resampler needs world, posed prefab transform, compound boxes and clamped world bounds"
)]
fn bake_air_clipped(
    world: &World,
    prefab: &Prefab,
    boxes: &[LocalBox],
    pos: Fixed3,
    rot: &crate::shape::Mat3Q30,
    com_local: [i64; 3],
    vlo: [i32; 3],
    vhi: [i32; 3],
) -> (Option<Prefab>, BTreeMap<MaterialId, u32>) {
    let size = [0, 1, 2].map(|k| (vhi[k] - vlo[k] + 1) as u32);
    let mut placed: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut cells = SparseBricks::new(vlo, size);
    let bbox_vol = (size[0] as u64)
        .saturating_mul(size[1] as u64)
        .saturating_mul(size[2] as u64);

    if bbox_vol <= 65_536 || boxes.is_empty() {
        let clo = vlo.map(|v| v.div_euclid(CHUNK_EDGE));
        let chi = vhi.map(|v| v.div_euclid(CHUNK_EDGE));
        for cz in clo[2]..=chi[2] {
            for cy in clo[1]..=chi[1] {
                for cx in clo[0]..=chi[0] {
                    let cc = ChunkCoord([cx, cy, cz]);
                    let Some(chunk_arc) = world.store().get(cc) else {
                        continue;
                    };
                    let chunk = chunk_arc.read().unwrap_or_else(|e| e.into_inner());
                    let cmin = [cx * CHUNK_EDGE, cy * CHUNK_EDGE, cz * CHUNK_EDGE];
                    let x0 = vlo[0].max(cmin[0]);
                    let x1 = vhi[0].min(cmin[0] + CHUNK_EDGE - 1);
                    let y0 = vlo[1].max(cmin[1]);
                    let y1 = vhi[1].min(cmin[1] + CHUNK_EDGE - 1);
                    let z0 = vlo[2].max(cmin[2]);
                    let z1 = vhi[2].min(cmin[2] + CHUNK_EDGE - 1);
                    for vz in z0..=z1 {
                        for vy in y0..=y1 {
                            for vx in x0..=x1 {
                                let v = VoxelCoord([vx, vy, vz]);
                                if chunk.brick(v.brick_slot()).get(v.index_in_brick()) != AIR {
                                    continue;
                                }
                                let p = center_of_voxel(v);
                                let rel = [p.0[0] - pos.0[0], p.0[1] - pos.0[1], p.0[2] - pos.0[2]];
                                // Transform world offset into prefab local coordinates via R^T.
                                let loc = [0, 1, 2].map(|c| {
                                    let dot = i128::from(rot[0][c]) * i128::from(rel[0])
                                        + i128::from(rot[1][c]) * i128::from(rel[1])
                                        + i128::from(rot[2][c]) * i128::from(rel[2]);
                                    com_local[c] + shr_round(dot, Q30_SHIFT) as i64
                                });
                                let l = loc.map(|x| x.div_euclid(FIXED_ONE) as i32);
                                if let Some(m) = prefab.get(l).filter(|&m| m != AIR) {
                                    *placed.entry(m).or_insert(0) += 1;
                                    cells.set([vx, vy, vz], m);
                                }
                            }
                        }
                    }
                }
            }
        }
    } else {
        let mut cache = ChunkHandleCache::new(world);
        for &lb in boxes {
            let (blo, bhi) = rotated_box_voxel_bounds(lb.min(), lb.max(), pos, rot, 1);
            let rlo = [0, 1, 2].map(|k| blo[k].max(vlo[k]));
            let rhi = [0, 1, 2].map(|k| bhi[k].min(vhi[k]));
            if (0..3).any(|k| rlo[k] > rhi[k]) {
                continue;
            }
            for vz in rlo[2]..=rhi[2] {
                for vy in rlo[1]..=rhi[1] {
                    for vx in rlo[0]..=rhi[0] {
                        if cells.get([vx, vy, vz]).is_some() {
                            continue;
                        }
                        let v = VoxelCoord([vx, vy, vz]);
                        if cache.material_at(v) != Some(AIR) {
                            continue;
                        }
                        let p = center_of_voxel(v);
                        let rel = [p.0[0] - pos.0[0], p.0[1] - pos.0[1], p.0[2] - pos.0[2]];
                        let loc = [0, 1, 2].map(|c| {
                            let dot = i128::from(rot[0][c]) * i128::from(rel[0])
                                + i128::from(rot[1][c]) * i128::from(rel[1])
                                + i128::from(rot[2][c]) * i128::from(rel[2]);
                            com_local[c] + shr_round(dot, Q30_SHIFT) as i64
                        });
                        let l = loc.map(|x| x.div_euclid(FIXED_ONE) as i32);
                        if let Some(m) = prefab.get(l).filter(|&m| m != AIR) {
                            *placed.entry(m).or_insert(0) += 1;
                            cells.set([vx, vy, vz], m);
                        }
                    }
                }
            }
        }
    }
    if placed.is_empty() {
        (None, placed)
    } else {
        (Some(cells.prefab(vlo, size)), placed)
    }
}

/// Small chunk handle cache avoiding repeated `ChunkStore::get` lock acquisitions inside
/// [`retain_isolated_component_if_split`].
struct ChunkHandleCache<'a> {
    world: &'a World,
    chunks: BTreeMap<ChunkCoord, Option<Arc<RwLock<Chunk>>>>,
}

impl<'a> ChunkHandleCache<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            chunks: BTreeMap::new(),
        }
    }

    fn material_at(&mut self, v: VoxelCoord) -> Option<MaterialId> {
        let cc = v.chunk();
        let entry = self
            .chunks
            .entry(cc)
            .or_insert_with(|| self.world.store().get(cc));
        let arc = entry.as_ref()?;
        let guard = arc.read().unwrap_or_else(|e| e.into_inner());
        Some(guard.brick(v.brick_slot()).get(v.index_in_brick()))
    }
}

const FACE_DIRS: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

/// When `cells` straddles a voxel-level cut inside a brick, strips every voxel 6-connected to an
/// external solid/unknown/indestructible/extent anchor so anchored rock or tree stumps sharing a
/// split boundary brick are never ripped out, while retaining ALL unanchored voxels across every
/// disconnected bough, leaf cluster or hollow spire pier (`0` floating remnants left in `World`).
/// When all voxels are isolated or all are externally connected, leaves `voxels` unchanged.
fn retain_isolated_component_if_split(
    world: &World,
    materials: &MaterialTable,
    cell_set: &BTreeSet<CellCoord>,
    voxels: &mut BTreeMap<[i32; 3], MaterialId>,
) {
    let extent = world.extent();
    let extent_faces = (!extent.is_empty()).then(|| {
        (
            extent.min.0.map(|v| v * CHUNK_EDGE),
            extent.max.0.map(|v| v * CHUNK_EDGE - 1),
        )
    });
    let mut cache = ChunkHandleCache::new(world);
    let mut anchored: BTreeSet<[i32; 3]> = BTreeSet::new();
    let mut bfs: VecDeque<[i32; 3]> = VecDeque::new();
    for &p in voxels.keys() {
        let on_extent =
            extent_faces.is_some_and(|(elo, ehi)| (0..3).any(|k| p[k] == elo[k] || p[k] == ehi[k]));
        let is_anchor = on_extent
            || FACE_DIRS.iter().any(|&[dx, dy, dz]| {
                let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                if voxels.contains_key(&q) {
                    return false;
                }
                let qc = CellCoord(q.map(|v| v.div_euclid(BRICK_EDGE)));
                if cell_set.contains(&qc) {
                    cache
                        .material_at(VoxelCoord(q))
                        .is_some_and(|m| materials.is_indestructible(m))
                } else {
                    match cache.material_at(VoxelCoord(q)) {
                        Some(m) => m != AIR && !materials.is_liquid(m),
                        None => extent.is_empty() || extent.contains(VoxelCoord(q).chunk()),
                    }
                }
            });
        if is_anchor && anchored.insert(p) {
            bfs.push_back(p);
        }
    }
    while let Some(p) = bfs.pop_front() {
        for &[dx, dy, dz] in &FACE_DIRS {
            let q = [p[0] + dx, p[1] + dy, p[2] + dz];
            if voxels.contains_key(&q) && anchored.insert(q) {
                bfs.push_back(q);
            }
        }
    }
    if anchored.is_empty() || anchored.len() == voxels.len() {
        return;
    }
    voxels.retain(|p, _| !anchored.contains(p));
}

/// Greedily decomposes a subset of voxels inside one `8^3` brick (`base..base+8`) into disjoint
/// half-open axis-aligned boxes so split-brick detachment leaves anchored voxels untouched.
fn greedy_cell_boxes(base: [i32; 3], pts: &[[i32; 3]]) -> Vec<([i32; 3], [i32; 3])> {
    let mut grid = [[[false; 8]; 8]; 8];
    for &p in pts {
        grid[(p[2] - base[2]) as usize][(p[1] - base[1]) as usize][(p[0] - base[0]) as usize] =
            true;
    }
    let mut out = Vec::new();
    for z in 0..8usize {
        for y in 0..8usize {
            for x in 0..8usize {
                if !grid[z][y][x] {
                    continue;
                }
                let mut x1 = x + 1;
                while x1 < 8 && grid[z][y][x1] {
                    x1 += 1;
                }
                let mut y1 = y + 1;
                while y1 < 8 && (x..x1).all(|gx| grid[z][y1][gx]) {
                    y1 += 1;
                }
                let mut z1 = z + 1;
                while z1 < 8 && (y..y1).all(|gy| (x..x1).all(|gx| grid[z1][gy][gx])) {
                    z1 += 1;
                }
                for plane in &mut grid[z..z1] {
                    for row in &mut plane[y..y1] {
                        row[x..x1].fill(false);
                    }
                }
                out.push((
                    [base[0] + x as i32, base[1] + y as i32, base[2] + z as i32],
                    [
                        base[0] + x1 as i32,
                        base[1] + y1 as i32,
                        base[2] + z1 as i32,
                    ],
                ));
            }
        }
    }
    out
}

type CarvedCells = (
    Vec<(MaterialId, u32)>,
    Vec<ChunkCoord>,
    Option<(VoxelCoord, VoxelCoord)>,
);

/// Carves the selected solid voxels out of `writer` using `Mode::Replace` (preserving `LIQUID`
/// voxels and any anchored voxels sharing a split boundary brick), returning
/// `(detached_counts, touched_chunks, aabb)`.
fn carve_detached_cells(
    writer: &mut WorldWriter,
    per_cell: BTreeMap<CellCoord, BTreeMap<MaterialId, Vec<[i32; 3]>>>,
    orig_cell_counts: &BTreeMap<CellCoord, usize>,
) -> Result<CarvedCells, EditError> {
    let mut detached_map: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut touched_set: BTreeSet<ChunkCoord> = BTreeSet::new();
    let mut aabb: Option<(VoxelCoord, VoxelCoord)> = None;
    let mut apply_replace = |writer: &mut WorldWriter,
                             lo: [i32; 3],
                             hi: [i32; 3],
                             m: MaterialId|
     -> Result<(), EditError> {
        let lo_f = Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE));
        let hi_f = Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE));
        let res = writer.apply(&EditOp::box_(
            lo_f,
            hi_f,
            Mode::Replace { from: m, to: AIR },
        ))?;
        for (old_m, n) in res.changed_from {
            *detached_map.entry(old_m).or_insert(0) += n;
        }
        touched_set.extend(res.touched);
        if let Some((rlo, rhi)) = res.aabb {
            aabb = Some(match aabb {
                None => (rlo, rhi),
                Some((alo, ahi)) => (
                    VoxelCoord([0, 1, 2].map(|k| alo.0[k].min(rlo.0[k]))),
                    VoxelCoord([0, 1, 2].map(|k| ahi.0[k].max(rhi.0[k]))),
                ),
            });
        }
        Ok(())
    };

    for (cell, mat_map) in per_cell {
        let base = cell.min_voxel().0;
        let kept_in_cell: usize = mat_map.values().map(Vec::len).sum();
        let whole = kept_in_cell == orig_cell_counts.get(&cell).copied().unwrap_or(0);
        if whole {
            let hi = base.map(|v| v + BRICK_EDGE);
            for m in mat_map.into_keys() {
                apply_replace(writer, base, hi, m)?;
            }
        } else {
            for (m, pts) in mat_map {
                for (lo, hi) in greedy_cell_boxes(base, &pts) {
                    apply_replace(writer, lo, hi, m)?;
                }
            }
        }
    }
    Ok((
        detached_map.into_iter().collect(),
        touched_set.into_iter().collect(),
        aabb,
    ))
}

type DetachVoxels = (BTreeMap<[i32; 3], MaterialId>, BTreeMap<CellCoord, usize>);

/// Collects all detachable solid voxels across `uniq` by locking each resident chunk once.
fn collect_detach_voxels(
    world: &World,
    materials: &MaterialTable,
    uniq: &[CellCoord],
) -> Result<DetachVoxels, EditError> {
    let mut by_chunk: BTreeMap<ChunkCoord, Vec<(CellCoord, usize)>> = BTreeMap::new();
    for &cell in uniq {
        let (chunk, slot) = cell.split();
        by_chunk.entry(chunk).or_default().push((cell, slot));
    }
    let mut chunk_handles = Vec::with_capacity(by_chunk.len());
    for (cc, list) in by_chunk {
        let Some(handle) = world.store().get(cc) else {
            return Err(EditError::NotResident(cc));
        };
        chunk_handles.push((handle, list));
    }
    let mut voxels: BTreeMap<[i32; 3], MaterialId> = BTreeMap::new();
    let mut orig_cell_counts: BTreeMap<CellCoord, usize> = BTreeMap::new();
    for (handle, list) in chunk_handles {
        let chunk = handle.read().unwrap_or_else(|e| e.into_inner());
        for (cell, slot) in list {
            let base = cell.min_voxel().0;
            let mut count = 0usize;
            match chunk.brick(slot) {
                Brick::Uniform(m)
                    if *m == AIR || materials.is_indestructible(*m) || materials.is_liquid(*m) => {}
                Brick::Uniform(m) => {
                    let m = *m;
                    for dz in 0..8 {
                        for dy in 0..8 {
                            for dx in 0..8 {
                                voxels.insert([base[0] + dx, base[1] + dy, base[2] + dz], m);
                            }
                        }
                    }
                    count = 512;
                }
                full @ Brick::Full(_) => {
                    full.for_each_solid_in([0, 0, 0], [7, 7, 7], |i, m| {
                        if materials.is_indestructible(m) || materials.is_liquid(m) {
                            return;
                        }
                        let dx = (i & 7) as i32;
                        let dy = ((i >> 3) & 7) as i32;
                        let dz = (i >> 6) as i32;
                        voxels.insert([base[0] + dx, base[1] + dy, base[2] + dz], m);
                        count += 1;
                    });
                }
            }
            if count > 0 {
                orig_cell_counts.insert(cell, count);
            }
        }
    }
    Ok((voxels, orig_cell_counts))
}

/// Initial lateral toppling angular speed (`Q16` rad/tick, ~`0.23 rad/s` at 60 Hz) imparted
/// when a tall tree, Gothic spire or cantilevered span detaches off a felling/shear hinge so
/// the base pivots on the stump fulcrum and gravity accelerates the fall smoothly over ~1.8–2.5 s
/// (ADR-0139).
const TOPPLE_OMEGA_Q16: i64 = 256;

/// 16-entry unit horizontal directions in `Q30` for symmetric trunks/spires whose COM lies
/// directly over their felling cut.
const TOPPLE_DIRS_Q30: [(i64, i64); 16] = [
    (1_073_741_824, 0),
    (992_008_094, 410_903_207),
    (759_250_125, 759_250_125),
    (410_903_207, 992_008_094),
    (0, 1_073_741_824),
    (-410_903_207, 992_008_094),
    (-759_250_125, 759_250_125),
    (-992_008_094, 410_903_207),
    (-1_073_741_824, 0),
    (-992_008_094, -410_903_207),
    (-759_250_125, -759_250_125),
    (-410_903_207, -992_008_094),
    (0, -1_073_741_824),
    (410_903_207, -992_008_094),
    (759_250_125, -759_250_125),
    (992_008_094, -410_903_207),
];

/// Computes deterministic rigid-body lateral toppling `(lin_vel, ang_vel)` for a detached body
/// pivoting away from the preceding edit/seam hinge `hinge_aabb` (ADR-0139).
///
/// Every partitioned sub-body of an oversized felled tree or spire receives the same `ang_vel`
/// and rigid-body `lin_vel = ang_vel x (com - hinge)` so upper crown and lower trunk start
/// toppling sideways together as one coherent falling form. Small flat slabs centered over the
/// edit (`size[2] < 16`, horizontal offset `< 8` voxels) and detaches without a preceding edit
/// keep zero initial velocity so existing vertical-drop tests and replay pins stay unchanged.
fn compute_detach_topple_vel(
    pos: Fixed3,
    size: [u32; 3],
    hinge_aabb: Option<(VoxelCoord, VoxelCoord)>,
    settings: &SolverSettings,
) -> (Fixed3, [i32; 3]) {
    let Some((hlo, hhi)) = hinge_aabb else {
        return (Fixed3([0; 3]), [0; 3]);
    };
    let hinge =
        [0, 1, 2].map(|k| ((i64::from(hlo.0[k]) + i64::from(hhi.0[k]) + 1) * FIXED_ONE) / 2);
    let r = [0, 1, 2].map(|k| pos.0[k] - hinge[k]);
    let max_reach = i64::from(MAX_BODY_AXIS) * FIXED_ONE;
    if r.iter().any(|&v| v.abs() > max_reach) {
        return (Fixed3([0; 3]), [0; 3]);
    }
    let horiz_max = r[0].abs().max(r[1].abs());
    let is_tall_above = r[2] >= 10 * FIXED_ONE && (size[2] >= 16 || r[2] >= 24 * FIXED_ONE);
    let is_cantilever = horiz_max >= 8 * FIXED_ONE && horiz_max >= r[2].abs();
    if !is_cantilever && !is_tall_above {
        return (Fixed3([0; 3]), [0; 3]);
    }

    // Direction of tip:
    // - Cantilevered horizontal spans (`horiz_max >= r[2].abs()`) pitch down away from their
    //   cliff/pier abutment along `(com - hinge)_xy`.
    // - Whole notched trunks whose COM overhangs the narrow felling hinge by `1..8` voxels tip
    //   naturally into the felling notch along `(com - hinge)_xy`.
    // - Symmetric trunks/spires (`horiz_max < 1` voxel) and wide partitioned sub-bodies
    //   (`horiz_max >= 8` voxels) share one deterministic hinge-hashed horizontal direction so
    //   every sub-body of a partitioned mega-form topples sideways together (`lin_vel = omega x
    //   (com - hinge)`).
    let is_notched_trunk = is_tall_above && (FIXED_ONE..8 * FIXED_ONE).contains(&horiz_max);
    let (dx, dy) = if is_cantilever || is_notched_trunk {
        let dir =
            normalize_vec_q30([i128::from(r[0]), i128::from(r[1]), 0]).unwrap_or([Q30_ONE, 0, 0]);
        (dir[0], dir[1])
    } else {
        let mut h = mix64(0x7099_1E00_0197_0003);
        for v in hlo.0.into_iter().chain(hhi.0) {
            h = mix64(h ^ u64::from(v as u32));
        }
        TOPPLE_DIRS_Q30[(h & 15) as usize]
    };

    // Right-hand rotation axis `(0, 0, 1) x (dx, dy, 0) = (-dy, dx, 0)`:
    // `ang_vel x (0, 0, +h)` tips `+Z` along `(+dx, +dy)` and `ang_vel x (+L*dx, +L*dy, 0)`
    // pitches a cantilevered span downward (`-Z`).
    let max_ang = settings.max_angular_speed;
    let max_lin = settings.max_linear_speed / 2;
    let wx = shr_round(i128::from(-dy) * i128::from(TOPPLE_OMEGA_Q16), Q30_SHIFT)
        .clamp(i128::from(-max_ang), i128::from(max_ang)) as i32;
    let wy = shr_round(i128::from(dx) * i128::from(TOPPLE_OMEGA_Q16), Q30_SHIFT)
        .clamp(i128::from(-max_ang), i128::from(max_ang)) as i32;
    let ang_vel = [wx, wy, 0];

    let wr = cross64(ang_vel.map(i64::from), r);
    let lin_vel =
        Fixed3(wr.map(|c| {
            shr_round(c, ANG_SHIFT).clamp(i128::from(-max_lin), i128::from(max_lin)) as i64
        }));
    (lin_vel, ang_vel)
}

impl Dynamics for BodyWorld {
    fn on_world_edit(&mut self, aabb: (VoxelCoord, VoxelCoord)) {
        self.last_world_edit_aabb = Some(aabb);
        self.wake_region(aabb.0, aabb.1);
    }

    fn spawn_body(
        &mut self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        let body_kind = decode_body_kind(kind)?;
        let limits = writer.world().limits();
        if pose
            .0
            .0
            .iter()
            .any(|v| v.unsigned_abs() > limits.coord_max.unsigned_abs())
        {
            return Err(EditError::OutOfRange { what: Field::Coord });
        }
        let p = prefabs
            .get(prefab)
            .ok_or(EditError::UnknownPrefab(prefab))?;
        let axis_cap = limits.edit_axis_max.min(MAX_BODY_AXIS);
        let size = p.size();
        if size.iter().any(|&s| s == 0 || s > axis_cap) {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let written = p.written_count();
        if written == 0 || written > MAX_BODY_SOLID_VOXELS {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let voxels = prefab_voxel_counts(p);
        if voxels.is_empty() {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let rot_q30 = normalize_quat_q30(pose.1.map(i128::from));
        let max_lin = self.settings.max_linear_speed;
        let max_ang = self.settings.max_angular_speed;
        let lin_vel = Fixed3(vel.0.0.map(|v| v.clamp(-max_lin, max_lin)));
        let ang_vel = vel.1.map(|w| w.clamp(-max_ang, max_ang));
        let id = BodyId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(EditError::OutOfRange { what: Field::Coord })?;
        let ok = {
            let materials = writer.world().materials();
            self.spawn_with_id(
                id,
                body_kind,
                Arc::clone(p),
                &materials,
                (pose.0, rot_q30),
                (lin_vel, ang_vel),
            )
        };
        if !ok {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        Ok(SpawnBodyResult {
            body_id: id.0,
            voxels,
        })
    }

    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        kind: u8,
    ) -> Result<DetachResult, EditError> {
        let body_kind = decode_body_kind(kind)?;
        let limits = writer.world().limits();
        limits.check_region(cells.len())?;
        let coord_cap = limits.coord_max.unsigned_abs();
        let i32_cell_cap = (i32::MAX / BRICK_EDGE - 1) as u32;
        for &cell in cells {
            for c in cell.0 {
                if c.unsigned_abs() > i32_cell_cap {
                    return Err(EditError::OutOfRange { what: Field::Coord });
                }
                let lo_f = i64::from(c) * i64::from(BRICK_EDGE) * FIXED_ONE;
                let hi_f = (i64::from(c) + 1) * i64::from(BRICK_EDGE) * FIXED_ONE;
                if lo_f.unsigned_abs() > coord_cap || hi_f.unsigned_abs() > coord_cap {
                    return Err(EditError::OutOfRange { what: Field::Coord });
                }
            }
        }
        if cells.is_empty() {
            return Ok(DetachResult::default());
        }
        let mut uniq: Vec<CellCoord> = cells.to_vec();
        uniq.sort_unstable();
        uniq.dedup();
        let materials = writer.world().materials();
        let (mut voxels, orig_cell_counts) =
            collect_detach_voxels(writer.world(), &materials, &uniq)?;
        if voxels.is_empty() {
            return Ok(DetachResult::default());
        }
        let cell_set: BTreeSet<CellCoord> = uniq.iter().copied().collect();
        retain_isolated_component_if_split(writer.world(), &materials, &cell_set, &mut voxels);
        drop(materials);

        let mut vlo = [i32::MAX; 3];
        let mut vhi = [i32::MIN; 3];
        let mut per_cell: BTreeMap<CellCoord, BTreeMap<MaterialId, Vec<[i32; 3]>>> =
            BTreeMap::new();
        for (&p, &m) in &voxels {
            for k in 0..3 {
                vlo[k] = vlo[k].min(p[k]);
                vhi[k] = vhi[k].max(p[k]);
            }
            let cell = CellCoord(p.map(|v| v.div_euclid(BRICK_EDGE)));
            per_cell
                .entry(cell)
                .or_default()
                .entry(m)
                .or_default()
                .push(p);
        }
        if per_cell.len() > MAX_BODY_BRICKS || voxels.len() > MAX_BODY_SOLID_VOXELS {
            return Err(EditError::OutOfRange {
                what: Field::EditExtent,
            });
        }
        let axis_cap = i64::from(limits.edit_axis_max.min(MAX_BODY_AXIS));
        let mut size = [0u32; 3];
        for k in 0..3 {
            let span = i64::from(vhi[k]) - i64::from(vlo[k]) + 1;
            if span <= 0 || span > axis_cap {
                return Err(EditError::OutOfRange {
                    what: Field::EditExtent,
                });
            }
            size[k] = span as u32;
        }
        let mut sparse = SparseBricks::new(vlo, size);
        for (&p, &m) in &voxels {
            sparse.set(p, m);
        }
        let prefab = Arc::new(sparse.prefab(vlo, size));

        let (detached, touched, aabb) = carve_detached_cells(writer, per_cell, &orig_cell_counts)?;

        let id = {
            let materials = writer.world().materials();
            let shape =
                BodyShape::from_prefab(&prefab, &materials).ok_or(EditError::OutOfRange {
                    what: Field::EditExtent,
                })?;
            let pos = Fixed3([0, 1, 2].map(|k| i64::from(vlo[k]) * FIXED_ONE + shape.com_local[k]));
            let id = BodyId(self.next_id);
            self.next_id = self
                .next_id
                .checked_add(1)
                .ok_or(EditError::OutOfRange { what: Field::Coord })?;
            let (lin_vel, ang_vel) =
                compute_detach_topple_vel(pos, size, self.last_world_edit_aabb, &self.settings);
            let ok = self.spawn_with_shape(
                id,
                body_kind,
                prefab,
                &shape,
                (pos, QUAT_Q30_IDENTITY),
                (lin_vel, ang_vel),
            );
            if !ok {
                return Err(EditError::OutOfRange {
                    what: Field::EditExtent,
                });
            }
            id
        };
        if let Some((alo, ahi)) = aabb {
            self.wake_region(alo, ahi);
        }
        Ok(DetachResult {
            body_id: id.0,
            detached,
            touched,
            aabb,
        })
    }

    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        if ticks > MAX_BODY_STEP_TICKS {
            return Err(EditError::OutOfRange { what: Field::Coord });
        }
        let mut last = SolverStats::default();
        let mut total_crush = crate::crush::WorldCrushOutcome::default();
        for _ in 0..ticks.max(1) {
            let (stats, crush) = self.step_with_writer(writer);
            last = stats;
            total_crush.merge_other(crush);
        }
        let (crushed, touched, aabb) = total_crush.into_parts();
        Ok(BodyStepResult {
            active_bodies: last.active_bodies as u32,
            active_islands: last.active_islands as u32,
            contacts_solved: last.contacts_solved as u32,
            state_hash: self.state_hash(),
            pending_settle: self.pending_settle.iter().map(|id| id.0).collect(),
            crushed,
            touched,
            aabb,
        })
    }

    fn settle(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        let bid = BodyId(body_id);
        let (pos, rot, com_local, boxes, prefab) = {
            let b = self.get(bid).ok_or(EditError::UnknownBody(body_id))?;
            let p = self
                .prefabs
                .get(&bid)
                .ok_or(EditError::UnknownBody(body_id))?;
            (
                b.pos,
                b.rotation_matrix(),
                b.com_local,
                b.boxes.clone(),
                Arc::clone(p),
            )
        };
        let orig_counts: BTreeMap<MaterialId, u32> =
            prefab_voxel_counts(&prefab).into_iter().collect();
        let (vlo, vhi) = settled_voxel_bounds(&prefab, pos, &rot, com_local);
        let (baked, placed_map) = bake_air_clipped(
            writer.world(),
            &prefab,
            &boxes,
            pos,
            &rot,
            com_local,
            vlo,
            vhi,
        );
        let (touched, aabb) = if let Some(baked) = baked {
            let res = writer.stamp(&baked, VoxelCoord(vlo), Rot::IDENTITY)?;
            (res.touched, res.aabb)
        } else {
            (Vec::new(), None)
        };

        let _ = self.remove(bid);
        if let Some((alo, ahi)) = aabb {
            self.wake_region(alo, ahi);
        }

        let mut all_mats: BTreeSet<MaterialId> = orig_counts.keys().copied().collect();
        all_mats.extend(placed_map.keys().copied());
        let mut gained = Vec::new();
        let mut lost = Vec::new();
        for m in all_mats {
            let orig = orig_counts.get(&m).copied().unwrap_or(0);
            let placed = placed_map.get(&m).copied().unwrap_or(0);
            if placed > orig {
                gained.push((m, placed - orig));
            } else if orig > placed {
                lost.push((m, orig - placed));
            }
        }

        Ok(SettleResult {
            body_id,
            placed: placed_map.into_iter().collect(),
            gained,
            lost,
            touched,
            aabb,
        })
    }

    fn carve_body(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
        shape: Shape,
        ragged_seed: u32,
    ) -> Result<CarveBodyResult, EditError> {
        crate::carve::carve_body_in_world(self, writer.world(), body_id, shape, ragged_seed)
    }

    fn raycast_body(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<svet_world::log::BodyHit>, u64) {
        self.raycast_with_steps(origin, dir, max)
    }
}
