//! Deterministic inverse-pose local voxel carving, 6-connected component splitting and
//! `<= 4`-voxel crumb routing for off-grid rigid bodies (ADR-0137, Plan 0195 Phase 1).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use svet_world::fixed::FIXED_HALF;
use svet_world::grow::SparseBricks;
use svet_world::hash::mix64;
use svet_world::{
    AIR, CarveBodyResult, EditError, FIXED_ONE, Field, Fixed3, MaterialId, Prefab, Shape, World,
};

use crate::BodyId;
use crate::shape::{
    ANG_SHIFT, BodyShape, Mat3Q30, Q30_SHIFT, cross64, div_round, normalize_vec_q30, rotate_q30,
    shr_round, shr_round_i64,
};
use crate::world::BodyWorld;

/// Minimum solid voxel count for a body or split piece to remain an authoritative `RigidBody`;
/// pieces with `1..=4` voxels route to [`RubbleBurst`] (ADR-0137).
pub(crate) const MIN_BODY_VOXELS: usize = 5;

/// Dense-grid BFS threshold: bodies with bounding volume `<= 262_144` (`<= 64^3` or `24x24x300`)
/// use a flat cache-friendly array instead of a `BTreeMap`.
const DENSE_BFS_LIMIT: usize = 262_144;

const RAGGED_SALT: u64 = 0x5241_4747_4544_0001;
const HASH_X: u64 = 0x9e37_79b9_7f4a_7c15;
const HASH_Y: u64 = 0xbf58_476d_1ce4_e5b9;
const HASH_Z: u64 = 0x94d0_49bb_1331_11eb;

const FACE_DIRS: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

/// Non-authoritative Tier 3 micro-rubble burst emitted by off-grid carving (`<= 4`-voxel
/// crumbs) or impact fracture (`10 cm` fracture bricks and crumbs). Excluded from wire bytes
/// and [`BodyWorld::state_hash`] (ADR-0137, ADR-0138).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RubbleBurst {
    /// World-space spawn center in `1/256` voxel.
    pub pos: Fixed3,
    /// Inherited `v + w x r` plus outward ejecta impulse (`1/256` voxel per tick).
    pub base_vel: Fixed3,
    /// Spawn spread radius in `1/256` voxel.
    pub radius_fixed: i32,
    /// `false` = `5 cm` tool-carve chips, `true` = `10 cm` fracture bricks.
    pub full_voxel: bool,
    /// Deterministic scatter seed for client-side micro-rubble.
    pub seed: u32,
    /// Exact conserved voxel/chip counts per material, ascending by [`MaterialId`].
    pub counts: Vec<(MaterialId, u32)>,
}

struct CarveScan {
    removed: Vec<(MaterialId, u32)>,
    kept: Vec<([u32; 3], MaterialId)>,
    rlo: [i32; 3],
    rhi: [i32; 3],
    carve_center: Fixed3,
}

#[allow(
    clippy::too_many_arguments,
    reason = "voxel scan borrows posed transform, prefab, materials and carve parameters"
)]
fn scan_carved_voxels(
    prefab: &Prefab,
    materials: &svet_world::MaterialTable,
    old_pos: Fixed3,
    old_rot_mat: &Mat3Q30,
    old_com: [i64; 3],
    shape: Shape,
    ragged_seed: u32,
) -> CarveScan {
    let max_inset = ragged_max_inset(shape, ragged_seed);
    let mut removed: Vec<(MaterialId, u32)> = Vec::with_capacity(8);
    let mut kept: Vec<([u32; 3], MaterialId)> = Vec::with_capacity(prefab.written_count());
    let mut rlo = [i32::MAX; 3];
    let mut rhi = [i32::MIN; 3];
    let mut removed_sum = [0i128; 3];
    let mut removed_total = 0u64;
    let mut last_mat = AIR;
    let mut last_indest = false;
    let psize = prefab.size();
    let fast_rot = psize[0] <= 4096
        && psize[1] <= 4096
        && psize[2] <= 4096
        && old_com.iter().all(|&c| c.abs() <= 4096 * FIXED_ONE);
    let rot_dx = [0, 1, 2].map(|r| old_rot_mat[r][0] * FIXED_ONE);
    let rot_dy = [0, 1, 2].map(|r| old_rot_mat[r][1] * FIXED_ONE);
    let rot_dz = [0, 1, 2].map(|r| old_rot_mat[r][2] * FIXED_ONE);
    let rot_base = if fast_rot {
        let c0 = FIXED_HALF - old_com[0];
        let c1 = FIXED_HALF - old_com[1];
        let c2 = FIXED_HALF - old_com[2];
        [0, 1, 2].map(|r| old_rot_mat[r][0] * c0 + old_rot_mat[r][1] * c1 + old_rot_mat[r][2] * c2)
    } else {
        [0; 3]
    };
    let mut cached_yz = (u32::MAX, u32::MAX);
    let mut row_base = [0i64; 3];

    prefab.for_each_written(|l, mat| {
        if mat == AIR {
            return;
        }
        if mat != last_mat {
            last_mat = mat;
            last_indest = materials.is_indestructible(mat);
        }
        let rot_v = if fast_rot {
            if cached_yz != (l[1], l[2]) {
                cached_yz = (l[1], l[2]);
                let y = i64::from(l[1]);
                let z = i64::from(l[2]);
                row_base = [0, 1, 2].map(|r| rot_base[r] + y * rot_dy[r] + z * rot_dz[r]);
            }
            let x = i64::from(l[0]);
            [0, 1, 2].map(|r| shr_round_i64(row_base[r] + x * rot_dx[r], Q30_SHIFT))
        } else {
            let local_rel = [
                i64::from(l[0]) * FIXED_ONE + FIXED_HALF - old_com[0],
                i64::from(l[1]) * FIXED_ONE + FIXED_HALF - old_com[1],
                i64::from(l[2]) * FIXED_ONE + FIXED_HALF - old_com[2],
            ];
            rotate_q30(old_rot_mat, local_rel)
        };
        let world_p = add_fixed(old_pos.0, rot_v);
        let carve = !last_indest
            && shape.contains(world_p)
            && (max_inset == 0 || ragged_carves_voxel(shape, ragged_seed, max_inset, l, world_p));
        if carve {
            if let Some(entry) = removed.iter_mut().find(|(m, _)| *m == mat) {
                entry.1 += 1;
            } else {
                removed.push((mat, 1));
            }
            removed_total += 1;
            for k in 0..3 {
                let v = (world_p[k] >> 8) as i32;
                rlo[k] = rlo[k].min(v);
                rhi[k] = rhi[k].max(v);
                removed_sum[k] += i128::from(world_p[k]);
            }
        } else {
            kept.push((l, mat));
        }
    });
    removed.sort_unstable_by_key(|&(m, _)| m);

    let carve_center = if removed_total > 0 {
        Fixed3(removed_sum.map(|s| div_round(s, i128::from(removed_total)) as i64))
    } else {
        old_pos
    };
    CarveScan {
        removed,
        kept,
        rlo,
        rhi,
        carve_center,
    }
}

/// Applies `Op::CarveBody` to `bw`, removing posed voxels inside `shape` (with optional
/// staggered boundary teeth when `ragged_seed != 0`), preserving `INDESTRUCTIBLE` voxels,
/// splitting `> 4`-voxel 6-connected components into waking bodies, routing `1..=4`-voxel
/// crumbs to `RubbleBurst`, and waking resting riders.
pub(crate) fn carve_body_in_world(
    bw: &mut BodyWorld,
    world: &World,
    body_id: u32,
    shape: Shape,
    ragged_seed: u32,
) -> Result<CarveBodyResult, EditError> {
    shape.check(&world.limits())?;
    let bid = BodyId(body_id);
    let (old_pos, old_rot_q30, old_rot_mat, old_com, old_lin, old_ang, old_kind, old_aabb, prefab) = {
        let b = bw.get(bid).ok_or(EditError::UnknownBody(body_id))?;
        let p = bw
            .prefab_of(bid)
            .ok_or(EditError::UnknownBody(body_id))
            .map(Arc::clone)?;
        (
            b.pos,
            b.rot_q30,
            b.rotation_matrix(),
            b.com_local,
            b.lin_vel,
            b.ang_vel,
            b.kind,
            b.world_aabb(),
            p,
        )
    };

    let Some((slo, shi)) = shape.voxel_bounds() else {
        return Ok(CarveBodyResult {
            body_id,
            removed: Vec::new(),
            spawned: Vec::new(),
            survived: true,
            world_aabb: ([0; 3], [0; 3]),
        });
    };
    let s_lo_f = slo.map(|v| v * FIXED_ONE);
    let s_hi_f = shi.map(|v| (v + 1) * FIXED_ONE);
    if (0..3).any(|k| old_aabb.1[k] < s_lo_f[k] || old_aabb.0[k] > s_hi_f[k]) {
        return Ok(CarveBodyResult {
            body_id,
            removed: Vec::new(),
            spawned: Vec::new(),
            survived: true,
            world_aabb: ([0; 3], [0; 3]),
        });
    }

    let materials = world.materials();
    let scan = scan_carved_voxels(
        &prefab,
        &materials,
        old_pos,
        &old_rot_mat,
        old_com,
        shape,
        ragged_seed,
    );
    if scan.removed.is_empty() {
        return Ok(CarveBodyResult {
            body_id,
            removed: Vec::new(),
            spawned: Vec::new(),
            survived: true,
            world_aabb: ([0; 3], [0; 3]),
        });
    }

    let mut components = split_connected_components(prefab.size(), &scan.kept);
    components.sort_by_key(|c| (Reverse(c.len()), min_local_coord(c)));
    let (large, crumbs): (Vec<_>, Vec<_>) = components
        .into_iter()
        .filter(|c| !c.is_empty())
        .partition(|c| c.len() >= MIN_BODY_VOXELS);

    let max_lin = bw.settings.max_linear_speed;
    let mut spawned = Vec::new();
    let survived = !large.is_empty();
    if !survived {
        let _ = bw.remove(bid);
    } else {
        let (main_min, main_prefab) = build_component_prefab(&large[0]);
        let main_shape =
            BodyShape::from_shifted_voxels(main_prefab.size(), main_min, &large[0], &materials)
                .ok_or(EditError::OutOfRange {
                    what: Field::EditExtent,
                })?;
        let (main_pos, main_r) = component_world_com(
            old_pos,
            &old_rot_mat,
            old_com,
            main_min,
            main_shape.com_local,
        );
        let main_vel = inherited_vel(old_lin, old_ang, main_r, max_lin);
        bw.replace_body_in_place(bid, main_prefab, &main_shape, main_pos, main_vel);

        for child_comp in &large[1..] {
            let (cmin, cprefab) = build_component_prefab(child_comp);
            let Some(cshape) =
                BodyShape::from_shifted_voxels(cprefab.size(), cmin, child_comp, &materials)
            else {
                continue;
            };
            let (cpos, cr) =
                component_world_com(old_pos, &old_rot_mat, old_com, cmin, cshape.com_local);
            let cvel = inherited_vel(old_lin, old_ang, cr, max_lin);
            let cid = BodyId(bw.next_id);
            bw.next_id = bw
                .next_id
                .checked_add(1)
                .ok_or(EditError::OutOfRange { what: Field::Coord })?;
            if bw.spawn_with_shape(
                cid,
                old_kind,
                cprefab,
                &cshape,
                (cpos, old_rot_q30),
                (cvel, old_ang),
            ) {
                spawned.push(cid.0);
            }
        }
    }

    for (ci, crumb) in crumbs.iter().enumerate() {
        let seed = mix64(
            u64::from(body_id)
                ^ (u64::from(ragged_seed) << 32)
                ^ (ci as u64).wrapping_mul(HASH_X)
                ^ RAGGED_SALT,
        ) as u32;
        bw.push_rubble_burst(build_crumb_burst(
            old_pos,
            &old_rot_mat,
            old_com,
            old_lin,
            old_ang,
            max_lin,
            crumb,
            false,
            scan.carve_center,
            seed,
        ));
    }

    bw.wake_aabb_fixed(
        old_aabb.0.map(|v| v.saturating_sub(FIXED_ONE)),
        old_aabb.1.map(|v| v.saturating_add(FIXED_ONE)),
    );
    bw.mark_sleep_dirty();

    Ok(CarveBodyResult {
        body_id,
        removed: scan.removed,
        spawned,
        survived,
        world_aabb: (scan.rlo, scan.rhi),
    })
}

/// Splits `voxels` inside a `[0..size[k])` local box into 6-connected components.
pub(crate) fn split_connected_components(
    size: [u32; 3],
    voxels: &[([u32; 3], MaterialId)],
) -> Vec<Vec<([u32; 3], MaterialId)>> {
    if voxels.is_empty() {
        return Vec::new();
    }
    let vol = (size[0] as usize)
        .saturating_mul(size[1] as usize)
        .saturating_mul(size[2] as usize);
    if vol > 0 && vol <= DENSE_BFS_LIMIT {
        split_components_dense(size, voxels)
    } else {
        split_components_sparse(voxels)
    }
}

fn split_components_dense(
    size: [u32; 3],
    voxels: &[([u32; 3], MaterialId)],
) -> Vec<Vec<([u32; 3], MaterialId)>> {
    // 1-voxel AIR apron on all 6 sides eliminates all boundary checks from the 6-neighbor loop.
    let psx = size[0] as usize + 2;
    let psy = size[1] as usize + 2;
    let psz = size[2] as usize + 2;
    let stride_y = psx;
    let stride_z = psx * psy;
    let vol = stride_z * psz;
    let mut stack_grid = [AIR; 5832]; // (16 + 2)^3 = 5,832 covers up to 16^3 on stack
    let mut heap_grid = Vec::new();
    let grid: &mut [MaterialId] = if vol <= stack_grid.len() {
        &mut stack_grid[..vol]
    } else {
        heap_grid.resize(vol, AIR);
        &mut heap_grid
    };
    for &([x, y, z], m) in voxels {
        grid[(z as usize + 1) * stride_z + (y as usize + 1) * stride_y + (x as usize + 1)] = m;
    }

    let mut queue: Vec<(u16, u16, u16, u32)> = Vec::with_capacity(voxels.len());
    let mut components = Vec::new();
    let mut remaining = voxels.len();

    for &([x0, y0, z0], _) in voxels {
        let start = (z0 as usize + 1) * stride_z + (y0 as usize + 1) * stride_y + (x0 as usize + 1);
        let m0 = grid[start];
        if m0 == AIR {
            continue;
        }
        grid[start] = AIR;
        queue.clear();
        queue.push((x0 as u16, y0 as u16, z0 as u16, start as u32));
        let mut head = 0usize;
        let mut comp = Vec::with_capacity(remaining.min(4096));
        comp.push(([x0, y0, z0], m0));
        while head < queue.len() {
            let (xu, yu, zu, idx_u32) = queue[head];
            head += 1;
            let idx = idx_u32 as usize;

            let n = idx - 1;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu - 1), u32::from(yu), u32::from(zu)], m));
                queue.push((xu - 1, yu, zu, n as u32));
            }
            let n = idx + 1;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu + 1), u32::from(yu), u32::from(zu)], m));
                queue.push((xu + 1, yu, zu, n as u32));
            }
            let n = idx - stride_y;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu), u32::from(yu - 1), u32::from(zu)], m));
                queue.push((xu, yu - 1, zu, n as u32));
            }
            let n = idx + stride_y;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu), u32::from(yu + 1), u32::from(zu)], m));
                queue.push((xu, yu + 1, zu, n as u32));
            }
            let n = idx - stride_z;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu), u32::from(yu), u32::from(zu - 1)], m));
                queue.push((xu, yu, zu - 1, n as u32));
            }
            let n = idx + stride_z;
            let m = grid[n];
            if m != AIR {
                grid[n] = AIR;
                comp.push(([u32::from(xu), u32::from(yu), u32::from(zu + 1)], m));
                queue.push((xu, yu, zu + 1, n as u32));
            }
        }
        remaining = remaining.saturating_sub(comp.len());
        components.push(comp);
    }
    components
}

fn split_components_sparse(voxels: &[([u32; 3], MaterialId)]) -> Vec<Vec<([u32; 3], MaterialId)>> {
    let map: BTreeMap<[i32; 3], MaterialId> = voxels
        .iter()
        .map(|&(p, m)| ([p[0] as i32, p[1] as i32, p[2] as i32], m))
        .collect();
    let mut visited: BTreeSet<[i32; 3]> = BTreeSet::new();
    let mut bfs: VecDeque<[i32; 3]> = VecDeque::new();
    let mut components = Vec::new();
    for &start in map.keys() {
        if !visited.insert(start) {
            continue;
        }
        bfs.push_back(start);
        let mut comp = Vec::new();
        while let Some(p) = bfs.pop_front() {
            comp.push(([p[0] as u32, p[1] as u32, p[2] as u32], map[&p]));
            for &[dx, dy, dz] in &FACE_DIRS {
                let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                if map.contains_key(&q) && visited.insert(q) {
                    bfs.push_back(q);
                }
            }
        }
        components.push(comp);
    }
    components
}

/// Minimum local coordinate across a non-empty component (for deterministic tie-breaking).
pub(crate) fn min_local_coord(comp: &[([u32; 3], MaterialId)]) -> [u32; 3] {
    comp.iter().map(|&(p, _)| p).min().unwrap_or([u32::MAX; 3])
}

/// Packs `comp` into a tight-cropped [`Prefab`], returning `(min_local_voxel, prefab)`.
pub(crate) fn build_component_prefab(comp: &[([u32; 3], MaterialId)]) -> ([i32; 3], Arc<Prefab>) {
    let mut lo = [u32::MAX; 3];
    let mut hi = [0u32; 3];
    for &(p, _) in comp {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
    let vol = (size[0] as usize)
        .saturating_mul(size[1] as usize)
        .saturating_mul(size[2] as usize);
    let prefab = if vol <= DENSE_BFS_LIMIT {
        let sx = size[0] as usize;
        let stride_z = sx * size[1] as usize;
        let mut stack_dense = [AIR; 4096];
        let mut heap_dense = Vec::new();
        let dense: &mut [MaterialId] = if vol <= stack_dense.len() {
            &mut stack_dense[..vol]
        } else {
            heap_dense.resize(vol, AIR);
            &mut heap_dense
        };
        for &(p, m) in comp {
            let lx = (p[0] - lo[0]) as usize;
            let ly = (p[1] - lo[1]) as usize;
            let lz = (p[2] - lo[2]) as usize;
            dense[lz * stride_z + ly * sx + lx] = m;
        }
        Prefab::from_fn(size, |[x, y, z]| {
            let m = dense[z as usize * stride_z + y as usize * sx + x as usize];
            (m != AIR).then_some(m)
        })
    } else {
        let base = [lo[0] as i32, lo[1] as i32, lo[2] as i32];
        let mut sparse = SparseBricks::new(base, size);
        for &(p, m) in comp {
            sparse.set([p[0] as i32, p[1] as i32, p[2] as i32], m);
        }
        sparse.prefab(base, size)
    };
    ([lo[0] as i32, lo[1] as i32, lo[2] as i32], Arc::new(prefab))
}

/// Computes `(world_com, r_world)` of a cropped component whose min corner in the parent's local
/// voxel frame is `comp_min` and whose new center of mass inside its cropped prefab is
/// `new_com_local`.
pub(crate) fn component_world_com(
    old_pos: Fixed3,
    old_rot_mat: &Mat3Q30,
    old_com: [i64; 3],
    comp_min: [i32; 3],
    new_com_local: [i64; 3],
) -> (Fixed3, [i64; 3]) {
    let delta_local =
        [0, 1, 2].map(|k| i64::from(comp_min[k]) * FIXED_ONE + new_com_local[k] - old_com[k]);
    let r_world = rotate_q30(old_rot_mat, delta_local);
    (Fixed3(add_fixed(old_pos.0, r_world)), r_world)
}

/// Rigid-body velocity `v + w x r` at world lever arm `r_world`, clamped to `±max_lin`.
pub(crate) fn inherited_vel(
    lin_vel: Fixed3,
    ang_vel: [i32; 3],
    r_world: [i64; 3],
    max_lin: i64,
) -> Fixed3 {
    let wxr = cross64(ang_vel.map(i64::from), r_world);
    Fixed3([0, 1, 2].map(|k| {
        let v = lin_vel.0[k].saturating_add(shr_round(wxr[k], ANG_SHIFT) as i64);
        v.clamp(-max_lin, max_lin)
    }))
}

/// Builds a [`RubbleBurst`] conserving all voxels in `voxels` with inherited rigid-body velocity
/// plus a deterministic outward ejecta nudge away from `ejecta_origin`.
#[allow(
    clippy::too_many_arguments,
    reason = "burst builder takes parent kinematics, component voxels and deterministic ejecta seed"
)]
pub(crate) fn build_crumb_burst(
    old_pos: Fixed3,
    old_rot_mat: &Mat3Q30,
    old_com: [i64; 3],
    old_lin: Fixed3,
    old_ang: [i32; 3],
    max_lin: i64,
    voxels: &[([u32; 3], MaterialId)],
    full_voxel: bool,
    ejecta_origin: Fixed3,
    seed: u32,
) -> RubbleBurst {
    let mut counts: BTreeMap<MaterialId, u32> = BTreeMap::new();
    let mut sum_local = [0i128; 3];
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for &(l, m) in voxels {
        *counts.entry(m).or_insert(0) += 1;
        for k in 0..3 {
            let c = i64::from(l[k]) * FIXED_ONE + FIXED_HALF;
            sum_local[k] += i128::from(c);
            lo[k] = lo[k].min(c);
            hi[k] = hi[k].max(c);
        }
    }
    let n = voxels.len().max(1) as i128;
    let avg_local = sum_local.map(|s| div_round(s, n) as i64);
    let delta_local = [0, 1, 2].map(|k| avg_local[k] - old_com[k]);
    let r_world = rotate_q30(old_rot_mat, delta_local);
    let pos = Fixed3(add_fixed(old_pos.0, r_world));
    let mut base_vel = inherited_vel(old_lin, old_ang, r_world, max_lin);

    // Add a modest deterministic outward ejecta nudge (~0.125 voxels/tick) away from the cut.
    let diff = [0, 1, 2].map(|k| i128::from(pos.0[k] - ejecta_origin.0[k]));
    if let Some(dir) = normalize_vec_q30(diff) {
        let ejecta_speed = FIXED_ONE / 8;
        for (k, &dk) in dir.iter().enumerate() {
            let dv = shr_round(i128::from(dk) * i128::from(ejecta_speed), 30) as i64;
            base_vel.0[k] = base_vel.0[k].saturating_add(dv).clamp(-max_lin, max_lin);
        }
    }

    let span = (0..3).map(|k| hi[k] - lo[k]).max().unwrap_or(0);
    let radius_fixed = ((span / 2) + FIXED_HALF).clamp(FIXED_HALF, 32 * FIXED_ONE) as i32;

    RubbleBurst {
        pos,
        base_vel,
        radius_fixed,
        full_voxel,
        seed,
        counts: counts.into_iter().collect(),
    }
}

#[inline]
fn add_fixed(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [
        a[0].saturating_add(b[0]),
        a[1].saturating_add(b[1]),
        a[2].saturating_add(b[2]),
    ]
}

fn ragged_max_inset(shape: Shape, seed: u32) -> u8 {
    if seed == 0 {
        return 0;
    }
    match shape {
        Shape::Sphere { r, .. } | Shape::Capsule { r, .. } => {
            if r >= 3 * FIXED_ONE {
                2
            } else if r >= 2 * FIXED_ONE {
                1
            } else {
                0
            }
        }
        Shape::Box_ { min, max } => {
            let min_span = (0..3).map(|k| max.0[k] - min.0[k]).min().unwrap_or(0);
            if min_span >= 6 * FIXED_ONE {
                2
            } else if min_span >= 4 * FIXED_ONE {
                1
            } else {
                0
            }
        }
    }
}

/// Staggered 2-voxel running-bond tooth inset matching `svet-world`'s `RaggedMask` (Plan 0194).
#[inline]
pub(crate) fn ragged_block_inset(seed: u32, max_inset: u8, x: i64, y: i64, z: i64) -> u8 {
    let cz = z >> 1;
    let stagger = cz & 1;
    let cx = (x + stagger) >> 1;
    let cy = (y + stagger) >> 1;
    let mut h = u64::from(seed) ^ RAGGED_SALT;
    h ^= (cx as u64).wrapping_mul(HASH_X);
    h ^= (cy as u64).wrapping_mul(HASH_Y);
    h ^= (cz as u64).wrapping_mul(HASH_Z);
    let b = (mix64(h) & 15) as u8;
    if max_inset <= 1 {
        u8::from(b >= 8)
    } else if b < 6 {
        0
    } else if b < 11 {
        1
    } else {
        2
    }
}

fn ragged_carves_voxel(
    shape: Shape,
    seed: u32,
    max_inset: u8,
    local: [u32; 3],
    world_p: [i64; 3],
) -> bool {
    let inset = ragged_block_inset(
        seed,
        max_inset,
        i64::from(local[0]),
        i64::from(local[1]),
        i64::from(local[2]),
    );
    if inset == 0 {
        return true;
    }
    let band = i64::from(inset) * FIXED_ONE;
    match shape {
        Shape::Sphere { c, r } => {
            let r_eff = i128::from((r - band).max(0));
            let d2: i128 = (0..3)
                .map(|k| {
                    let d = i128::from(world_p[k]) - i128::from(c.0[k]);
                    d * d
                })
                .sum();
            d2 <= r_eff * r_eff
        }
        Shape::Box_ { min, max } => {
            let dist_face = (0..3)
                .map(|k| (world_p[k] - min.0[k]).min(max.0[k] - 1 - world_p[k]))
                .min()
                .unwrap_or(0);
            dist_face >= band
        }
        Shape::Capsule { a, b, r } => {
            let r_eff = i128::from((r - band).max(0));
            let (num, den) = segment_dist2(world_p, a.0, b.0);
            num <= r_eff * r_eff * den
        }
    }
}

fn segment_dist2(p: [i64; 3], a: [i64; 3], b: [i64; 3]) -> (i128, i128) {
    let d = [0, 1, 2].map(|k| i128::from(b[k] - a[k]));
    let w = [0, 1, 2].map(|k| i128::from(p[k] - a[k]));
    let len2: i128 = (0..3).map(|k| d[k] * d[k]).sum();
    let t: i128 = (0..3).map(|k| w[k] * d[k]).sum();
    let ww: i128 = (0..3).map(|k| w[k] * w[k]).sum();
    if len2 == 0 || t <= 0 {
        return (ww, 1);
    }
    if t >= len2 {
        let e = [0, 1, 2].map(|k| i128::from(p[k] - b[k]));
        return ((0..3).map(|k| e[k] * e[k]).sum(), 1);
    }
    (ww * len2 - t * t, len2)
}

/// Ensures `BodyKind` stays linked in `carve` unit tests and helpers.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::BodyKind;
    use svet_world::{ChunkExtent, Material, MaterialTable, UniformSource};

    #[test]
    fn carve_sets_sleep_dirty_flag() {
        let mut table = MaterialTable::new();
        let wood = table.push(Material::named("wood"));
        let world = World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &UniformSource(AIR),
            &table,
        );
        let mut bw = BodyWorld::default();
        let prefab = Arc::new(Prefab::from_fn([8, 4, 4], |_| Some(wood)));
        let id = bw
            .spawn(
                BodyKind::Prop,
                prefab,
                &table,
                Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]),
                crate::QUAT_Q30_IDENTITY,
            )
            .unwrap();
        // Force sleep and clear sleep_dirty via step/cache rebuild.
        bw.force_sleep_for_test(id);
        assert!(!bw.is_sleep_dirty());
        let shape = Shape::Sphere {
            c: Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]),
            r: 2 * FIXED_ONE,
        };
        let res = carve_body_in_world(&mut bw, &world, id.0, shape, 0).unwrap();
        assert!(!res.removed.is_empty());
        assert!(bw.is_sleep_dirty());
        assert!(!bw.get(id).unwrap().sleeping);
    }
}
