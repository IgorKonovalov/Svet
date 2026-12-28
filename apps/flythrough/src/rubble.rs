//! Tier 3 GPU micro-rubble spawn generation and proportional per-frame capping (`ADR-0138`,
//! `Plan 0196 Phase 3`).
//!
//! Converts world carve [`EditResult`]s, off-grid [`CarveBodyResult`]s, and `svet-physics`
//! [`RubbleBurst`]s into [`GpuRubbleSpawn`] entries:
//! - Maps each removed/fractured material through [`svet_world::Material::debris`] when non-`AIR`
//!   (and valid non-liquid), falling back to the material itself.
//! - Conserves exact per-material voxel counts up to [`RUBBLE_FRAME_CAP`] (`4,096` spawns/frame),
//!   and scales proportionally with a `>= 1` floor per distinct non-zero material above the cap so
//!   mega-carves never drop minority core or trim materials.

use std::collections::BTreeMap;

use svet_physics::RubbleBurst;
use svet_render::GpuRubbleSpawn;
use svet_world::hash::mix64;
use svet_world::{
    AIR, CarveBodyResult, EditResult, FIXED_ONE, MaterialId, MaterialTable, Prefab, VoxelCoord,
    World,
};

/// Maximum micro-rubble chips submitted to [`svet_render::Frame::push_rubble`] in a single frame.
pub const RUBBLE_FRAME_CAP: usize = 4_096;

/// Tool-carve chip spawn divisor (`Plan 0196` Phase 5): dials down loose `5 cm` GPU chip clutter
/// by `~4x` while keeping proportional per-material representation and a `>= 1` minority floor.
pub const CARVE_CHIP_DIVISOR: usize = 4;

/// Minimum removed solid voxels in a world carve before settling surface talus voxels below it.
pub const CARVE_TALUS_MIN_VOXELS: usize = 96;

/// Maximum world surface talus voxels settled from a single tool carve.
pub const CARVE_TALUS_MAX_VOXELS: usize = 96;

/// Maximum world surface talus voxels settled from a single fracture `RubbleBurst`.
pub const BURST_TALUS_MAX_VOXELS: usize = 2_048;

/// Default fracture `RubbleBurst` share (`60 %`) settled directly onto solid terrain below so
/// collapsed spires/towers build real lit 3D stone rubble mounds alongside surviving `Debris`
/// boulders (`70–80 %+` physical 3D mass), accented by `40 %` `10 cm` GPU bricks.
pub const BURST_TALUS_FRAC: (u32, u32) = (3, 5);

/// Maximum downward search distance (voxels) when landing settled talus onto solid terrain.
const MAX_TALUS_DROP_SEARCH: i32 = 160;

/// Half-extent in voxels for `5 cm` tool-carve chips and sawdust at `0.10 m` voxel scale.
pub const RUBBLE_CHIP_HALF_VOXELS: f32 = 0.25;

/// Half-extent in voxels for `10 cm` fracture bricks at `0.10 m` voxel scale.
pub const RUBBLE_BRICK_HALF_VOXELS: f32 = 0.50;

/// Active animation frames kept after a rubble spawn or wake carve so `svet-editor` does not
/// throttle to `IDLE_HEARTBEAT` before newly spawned/woken chips settle on the floor.
pub const RUBBLE_ACTIVE_FRAMES: u16 = 150;

/// Maximum initial chip speed in voxels per second (`12 m/s` at `0.10 m` voxel scale).
const MAX_SPAWN_SPEED_VOX_S: f32 = 120.0;

/// Resolves a removed or fractured voxel material into its micro-rubble chip material:
/// uses [`svet_world::Material::debris`] when non-`AIR` and valid non-liquid, else `mat` itself.
/// Returns `None` for `AIR` and liquid rows.
pub fn resolve_rubble_material(table: &MaterialTable, mat: MaterialId) -> Option<MaterialId> {
    if mat == AIR || table.is_liquid(mat) {
        return None;
    }
    let Some(row) = table.get(mat) else {
        return Some(mat);
    };
    if row.debris != AIR && table.get(row.debris).is_some() && !table.is_liquid(row.debris) {
        Some(row.debris)
    } else {
        Some(mat)
    }
}

/// Maps raw `(material, count)` pairs through [`resolve_rubble_material`] and merges duplicates
/// in deterministic ascending [`MaterialId`] order.
pub fn aggregate_rubble_counts(
    table: &MaterialTable,
    raw: &[(MaterialId, u32)],
) -> Vec<(MaterialId, u32)> {
    let mut merged: BTreeMap<MaterialId, u64> = BTreeMap::new();
    for &(mat, count) in raw {
        if count == 0 {
            continue;
        }
        if let Some(resolved) = resolve_rubble_material(table, mat) {
            *merged.entry(resolved).or_insert(0) += u64::from(count);
        }
    }
    merged
        .into_iter()
        .map(|(m, n)| (m, n.min(u64::from(u32::MAX)) as u32))
        .collect()
}

/// Scales `(material, count)` pairs to fit within `cap`:
/// - Returns exact counts unchanged when `sum <= cap`.
/// - When `sum > cap`, guarantees `>= 1` chip for every distinct non-zero material (up to `cap`
///   distinct materials) and distributes the remaining budget proportionally to `count - 1` using
///   largest-remainder rounding, so `1 <= alloc <= count` and `sum(alloc) == cap`.
pub fn scale_rubble_counts(counts: &[(MaterialId, u32)], cap: usize) -> Vec<(MaterialId, u32)> {
    if cap == 0 {
        return Vec::new();
    }
    let mut active: Vec<(MaterialId, u32)> =
        counts.iter().copied().filter(|&(_, n)| n > 0).collect();
    if active.is_empty() {
        return Vec::new();
    }
    let total: u64 = active.iter().map(|&(_, n)| u64::from(n)).sum();
    if total <= cap as u64 {
        return active;
    }
    // More distinct materials than `cap`: keep the largest `cap` materials with 1 chip each.
    if active.len() >= cap {
        active.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        active.truncate(cap);
        active.sort_by_key(|&(m, _)| m);
        return active.into_iter().map(|(m, _)| (m, 1)).collect();
    }

    let k = active.len();
    let rem = (cap - k) as u128;
    let total_excess: u128 = active.iter().map(|&(_, n)| u128::from(n - 1)).sum();
    let mut alloc: Vec<u32> = Vec::with_capacity(k);
    let mut remainders: Vec<(u128, u32, MaterialId, usize)> = Vec::with_capacity(k);
    let mut used = k;
    for (idx, &(mat, count)) in active.iter().enumerate() {
        let excess = u128::from(count - 1);
        let num = rem * excess;
        let extra = (num / total_excess) as u32;
        let frac = num % total_excess;
        let a = 1 + extra;
        alloc.push(a);
        used += extra as usize;
        if a < count {
            remainders.push((frac, count, mat, idx));
        }
    }
    let mut leftover = cap.saturating_sub(used);
    remainders.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    for &(_, _, _, idx) in &remainders {
        if leftover == 0 {
            break;
        }
        alloc[idx] += 1;
        leftover -= 1;
    }
    active
        .into_iter()
        .zip(alloc)
        .map(|((m, _), n)| (m, n))
        .collect()
}

/// Proportionally caps an already-built slice of frame spawns to `cap` by material, keeping at
/// least one spawn for every distinct material present and evenly striding across each material's
/// occurrences so spatial spread across multiple carves/bursts in one frame is preserved.
pub fn cap_rubble_spawns(spawns: &mut Vec<GpuRubbleSpawn>, cap: usize) {
    if spawns.len() <= cap {
        return;
    }
    if cap == 0 {
        spawns.clear();
        return;
    }
    let mut by_mat: BTreeMap<MaterialId, Vec<usize>> = BTreeMap::new();
    for (idx, s) in spawns.iter().enumerate() {
        by_mat
            .entry((s.material_id & 0xFFFF) as MaterialId)
            .or_default()
            .push(idx);
    }
    let counts: Vec<(MaterialId, u32)> = by_mat
        .iter()
        .map(|(&m, idxs)| (m, idxs.len() as u32))
        .collect();
    let scaled = scale_rubble_counts(&counts, cap);
    let mut keep_indices = Vec::with_capacity(cap);
    for (mat, want) in scaled {
        let idxs = &by_mat[&mat];
        let have = idxs.len();
        let want = want as usize;
        if want >= have {
            keep_indices.extend_from_slice(idxs);
        } else {
            for i in 0..want {
                let pick = (i * have) / want;
                keep_indices.push(idxs[pick]);
            }
        }
    }
    keep_indices.sort_unstable();
    let kept: Vec<GpuRubbleSpawn> = keep_indices.into_iter().map(|i| spawns[i]).collect();
    *spawns = kept;
}

/// Uniform float in `[0.0, 1.0)` from 24 bits of `h`.
#[inline]
fn unit01(h: u64) -> f32 {
    ((h & 0x00FF_FFFF) as f32) * (1.0 / 16_777_216.0)
}

/// Deterministic point inside the unit sphere `|p| <= 1` and its normalized outward direction.
fn sample_unit_ball(seed: u64) -> ([f32; 3], [f32; 3]) {
    let h0 = mix64(seed);
    let h1 = mix64(h0 ^ 0x9E37_79B9_7F4A_7C15);
    let h2 = mix64(h1 ^ 0xBF58_476D_1CE4_E5B9);
    let z = unit01(h0) * 2.0 - 1.0;
    let phi = unit01(h1) * std::f32::consts::TAU;
    let xy = (1.0 - z * z).max(0.0).sqrt();
    let dir = [xy * phi.cos(), xy * phi.sin(), z];
    let r = unit01(h2).cbrt();
    ([dir[0] * r, dir[1] * r, dir[2] * r], dir)
}

/// Packs `material_id` (low 16 bits) and deterministic spin seed (high 16 bits).
#[inline]
fn pack_material_and_spin(mat: MaterialId, h: u64) -> u32 {
    u32::from(mat) | (((h >> 48) as u32) << 16)
}

fn clamp_speed(v: [f32; 3]) -> [f32; 3] {
    let sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if sq > MAX_SPAWN_SPEED_VOX_S * MAX_SPAWN_SPEED_VOX_S {
        let s = MAX_SPAWN_SPEED_VOX_S / sq.sqrt();
        [v[0] * s, v[1] * s, v[2] * s]
    } else {
        v
    }
}

/// Emits dialed-down `5 cm` carve chips (`~1 / CARVE_CHIP_DIVISOR`, `>= 1` per distinct material)
/// scattered inside the inscribed ellipsoid of `aabb` from resolved removed counts.
fn spawns_in_aabb(
    aabb: ([i32; 3], [i32; 3]),
    counts: &[(MaterialId, u32)],
    table: &MaterialTable,
    seed: u32,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    let resolved = aggregate_rubble_counts(table, counts);
    if resolved.is_empty() || cap == 0 {
        return Vec::new();
    }
    let total_removed: usize = resolved.iter().map(|&(_, n)| n as usize).sum();
    let target = total_removed
        .div_ceil(CARVE_CHIP_DIVISOR)
        .max(resolved.len())
        .min(cap);
    let scaled = scale_rubble_counts(&resolved, target);
    if scaled.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = aabb;
    let center = [0, 1, 2].map(|k| 0.5 * (lo[k] as f32 + hi[k] as f32 + 1.0));
    // Inscribed ellipsoid (`0.78` of half-span) keeps chips inside a spherical carve cavity
    // rather than inside solid corners of the axis-aligned bounding box.
    let half_span = [0, 1, 2].map(|k| {
        let extent = (hi[k] - lo[k] + 1).max(1) as f32;
        (0.39 * extent - RUBBLE_CHIP_HALF_VOXELS).max(0.10)
    });
    let total: usize = scaled.iter().map(|&(_, n)| n as usize).sum();
    let mut out = Vec::with_capacity(total);
    let base_seed = u64::from(seed)
        ^ ((lo[0] as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ ((lo[1] as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        ^ ((lo[2] as u64).wrapping_mul(0x94D0_49BB_1331_11EB));

    for (mat, count) in scaled {
        for i in 0..count {
            let key = base_seed
                ^ (u64::from(mat) << 32)
                ^ u64::from(i).wrapping_mul(0x517C_C1B7_2722_0A95);
            let (ball, dir) = sample_unit_ball(key);
            let h = mix64(key ^ 0xD1B5_4A32_D192_ED03);
            let speed = 3.0 + unit01(h) * 8.0;
            let pop_z = 2.0 + unit01(h >> 24) * 5.0;
            let pos_voxels = [
                center[0] + ball[0] * half_span[0],
                center[1] + ball[1] * half_span[1],
                center[2] + ball[2] * half_span[2],
            ];
            let vel_voxels_s =
                clamp_speed([dir[0] * speed, dir[1] * speed, dir[2] * speed + pop_z]);
            out.push(GpuRubbleSpawn {
                pos_voxels,
                half_voxels: RUBBLE_CHIP_HALF_VOXELS,
                vel_voxels_s,
                material_id: pack_material_and_spin(mat, h),
            });
        }
    }
    out
}

/// Generates `5 cm` micro-rubble chips from a world carve or erase [`EditResult`].
pub fn spawns_from_edit(
    r: &EditResult,
    table: &MaterialTable,
    seed: u32,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    let Some((VoxelCoord(lo), VoxelCoord(hi))) = r.aabb else {
        return Vec::new();
    };
    spawns_in_aabb((lo, hi), &r.changed_from, table, seed, cap)
}

/// Generates `5 cm` micro-rubble chips from an off-grid rigid-body carve [`CarveBodyResult`].
/// Detached `<= 4`-voxel crumbs are emitted separately via `BodyWorld::drain_rubble_bursts`.
pub fn spawns_from_carve_body(
    cb: &CarveBodyResult,
    table: &MaterialTable,
    seed: u32,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    if cb.removed.is_empty() {
        return Vec::new();
    }
    spawns_in_aabb(
        cb.world_aabb,
        &cb.removed,
        table,
        seed ^ cb.body_id.wrapping_mul(0x9E37_79B9),
        cap,
    )
}

/// Generates `5 cm` crumbs (`full_voxel == false`) or `10 cm` tumbled fracture bricks
/// (`full_voxel == true`) from one `svet-physics` [`RubbleBurst`].
pub fn spawns_from_rubble_burst(
    burst: &RubbleBurst,
    table: &MaterialTable,
    tick_hz: f32,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    let resolved = aggregate_rubble_counts(table, &burst.counts);
    spawns_from_resolved_burst(burst, &resolved, tick_hz, cap)
}

/// Emits GPU chips for an already-resolved `(MaterialId, u32)` slice of a [`RubbleBurst`].
fn spawns_from_resolved_burst(
    burst: &RubbleBurst,
    resolved: &[(MaterialId, u32)],
    tick_hz: f32,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    let scaled = scale_rubble_counts(resolved, cap);
    if scaled.is_empty() {
        return Vec::new();
    }
    let half_voxels = if burst.full_voxel {
        RUBBLE_BRICK_HALF_VOXELS
    } else {
        RUBBLE_CHIP_HALF_VOXELS
    };
    let inv_fixed = 1.0 / (FIXED_ONE as f32);
    let center = burst.pos.0.map(|c| c as f32 * inv_fixed);
    let base_vel = burst.base_vel.0.map(|c| c as f32 * inv_fixed * tick_hz);
    let radius = (burst.radius_fixed as f32 * inv_fixed).max(half_voxels);
    let total: usize = scaled.iter().map(|&(_, n)| n as usize).sum();
    let mut out = Vec::with_capacity(total);
    let base_seed = u64::from(burst.seed) ^ 0xA076_1D64_78BD_642F;

    for (mat, count) in scaled {
        for i in 0..count {
            let key = base_seed
                ^ (u64::from(mat) << 32)
                ^ u64::from(i).wrapping_mul(0xE703_7ED1_A0B4_28DB);
            let (ball, dir) = sample_unit_ball(key);
            let h = mix64(key ^ 0x8EBC_6AF0_9C88_C6E3);
            let scatter = 2.0 + unit01(h) * 7.0;
            let pop_z = 1.5 + unit01(h >> 24) * 4.0;
            let pos_voxels = [
                center[0] + ball[0] * radius,
                center[1] + ball[1] * radius,
                center[2] + ball[2] * radius,
            ];
            let vel_voxels_s = clamp_speed([
                base_vel[0] + dir[0] * scatter,
                base_vel[1] + dir[1] * scatter,
                base_vel[2] + dir[2] * scatter + pop_z,
            ]);
            out.push(GpuRubbleSpawn {
                pos_voxels,
                half_voxels,
                vel_voxels_s,
                material_id: pack_material_and_spin(mat, h),
            });
        }
    }
    out
}

/// Finds the lowest open air voxel directly above solid (non-liquid) ground at `(x, y)` scanning
/// downward from `start_z`. Returns `None` if `(x, y, start_z)` is already solid/unloaded (so
/// cave/tunnel carves never teleport rubble onto roofs) or no solid floor lies within
/// [`MAX_TALUS_DROP_SEARCH`].
fn find_surface_air_z(world: &World, x: i32, y: i32, start_z: i32) -> Option<i32> {
    let mats = world.materials();
    let mut z_top = start_z;
    if world.material_at(VoxelCoord([x, y, z_top])) != Some(AIR) {
        // Allow a small 2-voxel step up if the burst center slightly grazes the floor.
        let mut found = false;
        for dz in 1..=2 {
            if world.material_at(VoxelCoord([x, y, start_z + dz])) == Some(AIR) {
                z_top = start_z + dz;
                found = true;
                break;
            }
        }
        if !found {
            return None;
        }
    }
    for dz in 1..=MAX_TALUS_DROP_SEARCH {
        let z = z_top - dz;
        let m = world.material_at(VoxelCoord([x, y, z]))?;
        if m == AIR {
            continue;
        }
        if mats.is_liquid(m) {
            return None;
        }
        return Some(z + 1);
    }
    None
}

/// Parameters controlling deterministic surface talus mound deposition onto solid terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalusSpec {
    pub center_xy: [i32; 2],
    pub start_z: i32,
    pub spread_radius: i32,
    pub seed: u32,
    pub max_voxels: usize,
}

/// Settled surface talus mound ready for `StampPolicy::IntoAir` plus exact per-material counts.
#[derive(Clone, Debug)]
pub struct SurfaceTalus {
    pub origin: VoxelCoord,
    pub prefab: Prefab,
    pub placed_counts: Vec<(MaterialId, u32)>,
}

/// Share and per-burst voxel cap for settling fracture `RubbleBurst`s onto solid terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalusBudget {
    pub frac: (u32, u32),
    pub max_voxels: usize,
}

/// Deposits up to `spec.max_voxels` settled rubble voxels from `counts` onto solid terrain directly
/// beneath `(spec.center_xy, spec.start_z)` using deterministic angle-of-repose sandpile
/// relaxation.
pub fn build_surface_talus_prefab(
    world: &World,
    spec: TalusSpec,
    counts: &[(MaterialId, u32)],
    table: &MaterialTable,
) -> Option<SurfaceTalus> {
    if spec.max_voxels == 0 {
        return None;
    }
    let resolved = aggregate_rubble_counts(table, counts);
    let scaled = scale_rubble_counts(&resolved, spec.max_voxels);
    if scaled.is_empty() {
        return None;
    }

    // Build deterministic per-grain material queue distributed evenly across all materials.
    let total: usize = scaled.iter().map(|&(_, n)| n as usize).sum();
    let mut grain_mats = Vec::with_capacity(total);
    for &(mat, n) in &scaled {
        grain_mats.extend(std::iter::repeat_n(mat, n as usize));
    }
    let base_seed = u64::from(spec.seed) ^ 0xD6E8_FEB8_6659_FD93;
    for i in (1..grain_mats.len()).rev() {
        let j = (mix64(base_seed ^ (i as u64)) as usize) % (i + 1);
        grain_mats.swap(i, j);
    }

    let center_xy = spec.center_xy;
    let start_z = spec.start_z;
    let r = spec.spread_radius.clamp(2, 28);
    let max_pile_h = (r / 2 + 2).clamp(3, 20);
    let mut base_surface: BTreeMap<(i32, i32), Option<i32>> = BTreeMap::new();
    let mut top_z: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    let mut placed: BTreeMap<[i32; 3], MaterialId> = BTreeMap::new();
    let mut placed_counts: BTreeMap<MaterialId, u32> = BTreeMap::new();

    let lookup_col = |base_surface: &mut BTreeMap<(i32, i32), Option<i32>>,
                      top_z: &mut BTreeMap<(i32, i32), i32>,
                      x: i32,
                      y: i32|
     -> Option<(i32, i32)> {
        let base = *base_surface
            .entry((x, y))
            .or_insert_with(|| find_surface_air_z(world, x, y, start_z));
        let base = base?;
        let cur = *top_z.entry((x, y)).or_insert(base);
        Some((base, cur))
    };

    for (i, mat) in grain_mats.into_iter().enumerate() {
        let mut chosen = None;
        for attempt in 0u64..4 {
            let h0 = mix64(base_seed ^ ((i as u64) << 4) ^ attempt.wrapping_mul(0x9E37_79B9));
            let h1 = mix64(h0 ^ 0xBF58_476D_1CE4_E5B9);
            // Triangular (tent) distribution peaks near center and tapers naturally to `r`.
            let shrink = if attempt == 0 { 1.0 } else { 0.55 };
            let rf = (r as f32) * shrink;
            let dx = ((unit01(h0) + unit01(h0 >> 24) - 1.0) * rf).round() as i32;
            let dy = ((unit01(h1) + unit01(h1 >> 24) - 1.0) * rf).round() as i32;
            let (cx, cy) = (center_xy[0] + dx, center_xy[1] + dy);
            if lookup_col(&mut base_surface, &mut top_z, cx, cy).is_some() {
                chosen = Some((cx, cy));
                break;
            }
        }
        let Some((mut x, mut y)) = chosen else {
            continue;
        };

        // Angle-of-repose relaxation: slide onto a lower neighbor if steepness >= 2 voxels.
        for _ in 0..6 {
            let Some((_, cur_z)) = lookup_col(&mut base_surface, &mut top_z, x, y) else {
                break;
            };
            let mut best = (x, y, cur_z);
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if (nx - center_xy[0]).abs() > r + 2 || (ny - center_xy[1]).abs() > r + 2 {
                    continue;
                }
                if let Some((_, nz)) = lookup_col(&mut base_surface, &mut top_z, nx, ny)
                    && nz + 2 <= cur_z
                    && nz < best.2
                {
                    best = (nx, ny, nz);
                }
            }
            if (best.0, best.1) == (x, y) {
                break;
            }
            x = best.0;
            y = best.1;
        }

        let Some((base_z, cur_z)) = lookup_col(&mut base_surface, &mut top_z, x, y) else {
            continue;
        };
        if cur_z - base_z >= max_pile_h {
            continue;
        }
        if world.material_at(VoxelCoord([x, y, cur_z])) != Some(AIR) {
            continue;
        }
        placed.insert([x, y, cur_z], mat);
        top_z.insert((x, y), cur_z + 1);
        *placed_counts.entry(mat).or_insert(0) += 1;
    }

    if placed.is_empty() {
        return None;
    }
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for &p in placed.keys() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
    let prefab = Prefab::from_fn(size, |[lx, ly, lz]| {
        placed
            .get(&[lo[0] + lx as i32, lo[1] + ly as i32, lo[2] + lz as i32])
            .copied()
    });
    Some(SurfaceTalus {
        origin: VoxelCoord(lo),
        prefab,
        placed_counts: placed_counts.into_iter().collect(),
    })
}

/// Builds a modest settled surface talus prefab (`~12.5 %` of carved volume, `6..=96` voxels when
/// `>= CARVE_TALUS_MIN_VOXELS` removed) directly beneath a world carve so rubble integrates into
/// the world surface with immediate `bake::Store` light recalculation.
pub fn talus_from_edit(
    world: &World,
    r: &EditResult,
    table: &MaterialTable,
    seed: u32,
) -> Option<(VoxelCoord, Prefab)> {
    let (VoxelCoord(lo), VoxelCoord(hi)) = r.aabb?;
    let resolved = aggregate_rubble_counts(table, &r.changed_from);
    let total: usize = resolved.iter().map(|&(_, n)| n as usize).sum();
    if total < CARVE_TALUS_MIN_VOXELS {
        return None;
    }
    let spec = TalusSpec {
        center_xy: [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2],
        start_z: (lo[2] + hi[2]) / 2,
        spread_radius: ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 2 + 2).clamp(3, 12),
        seed,
        max_voxels: (total / 8).clamp(6, CARVE_TALUS_MAX_VOXELS),
    };
    build_surface_talus_prefab(world, spec, &resolved, table).map(|t| (t.origin, t.prefab))
}

/// Splits a `svet-physics` [`RubbleBurst`] conservatively into:
/// - an optional settled world surface talus mound (`budget.frac.0 / budget.frac.1` of full-voxel
///   bursts with `>= 8` voxels, capped at `budget.max_voxels`) stamped via `StampPolicy::IntoAir`
///   so `bake::Store` recalculates lighting immediately, and
/// - exact remaining `GpuRubbleSpawn` chips so `(settled_talus + gpu_chips)` conserves `100 %`
///   of per-material burst voxels (up to `cap`).
pub fn split_rubble_burst_with_talus(
    world: &World,
    burst: &RubbleBurst,
    table: &MaterialTable,
    tick_hz: f32,
    cap: usize,
    budget: TalusBudget,
) -> (Option<(VoxelCoord, Prefab)>, Vec<GpuRubbleSpawn>) {
    let resolved = aggregate_rubble_counts(table, &burst.counts);
    if resolved.is_empty() {
        return (None, Vec::new());
    }
    let total: usize = resolved.iter().map(|&(_, n)| n as usize).sum();
    let mut talus_out = None;
    let mut remaining: BTreeMap<MaterialId, u32> = resolved.iter().copied().collect();

    if burst.full_voxel
        && total >= 8
        && budget.frac.0 > 0
        && budget.frac.1 > 0
        && budget.max_voxels > 0
    {
        let want = ((total as u64 * u64::from(budget.frac.0)) / u64::from(budget.frac.1))
            .clamp(1, budget.max_voxels as u64) as usize;
        let inv_fixed = 1.0 / (FIXED_ONE as f32);
        let spec = TalusSpec {
            center_xy: [
                (burst.pos.0[0] as f32 * inv_fixed).floor() as i32,
                (burst.pos.0[1] as f32 * inv_fixed).floor() as i32,
            ],
            start_z: (burst.pos.0[2] as f32 * inv_fixed).floor() as i32,
            spread_radius: ((burst.radius_fixed as f32 * inv_fixed).ceil() as i32 + 3).clamp(4, 20),
            seed: burst.seed,
            max_voxels: want,
        };
        if let Some(talus) = build_surface_talus_prefab(world, spec, &resolved, table) {
            for (m, n) in talus.placed_counts {
                if let Some(rem) = remaining.get_mut(&m) {
                    *rem = rem.saturating_sub(n);
                }
            }
            talus_out = Some((talus.origin, talus.prefab));
        }
    }

    let rem_vec: Vec<(MaterialId, u32)> = remaining.into_iter().filter(|&(_, n)| n > 0).collect();
    let spawns = spawns_from_resolved_burst(burst, &rem_vec, tick_hz, cap);
    (talus_out, spawns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_world::{Fixed3, Material};

    fn test_table() -> (
        MaterialTable,
        MaterialId,
        MaterialId,
        MaterialId,
        MaterialId,
        MaterialId,
    ) {
        let mut t = MaterialTable::new();
        let rubble_core = t.push(Material {
            debris: 1,
            ..Material::named("castle rubble")
        });
        let ashlar = t.push(Material {
            debris: rubble_core,
            ..Material::named("castle stone")
        });
        let bark = t.push(Material {
            debris: 3,
            ..Material::named("bark")
        });
        let sapwood = t.push(Material {
            debris: 4,
            ..Material::named("wood sapwood")
        });
        let heartwood = t.push(Material {
            debris: 5,
            ..Material::named("wood heartwood")
        });
        assert_eq!((rubble_core, bark, sapwood, heartwood), (1, 3, 4, 5));
        (t, ashlar, rubble_core, bark, sapwood, heartwood)
    }

    #[test]
    fn resolve_maps_debris_and_skips_air_and_liquid() {
        let (mut t, ashlar, rubble_core, bark, _, _) = test_table();
        let plain = t.push(Material::named("plain"));
        let water = t.push(Material {
            flags: svet_world::MaterialFlags::LIQUID,
            ..Material::named("water")
        });
        assert_eq!(resolve_rubble_material(&t, AIR), None);
        assert_eq!(resolve_rubble_material(&t, water), None);
        assert_eq!(resolve_rubble_material(&t, ashlar), Some(rubble_core));
        assert_eq!(resolve_rubble_material(&t, rubble_core), Some(rubble_core));
        assert_eq!(resolve_rubble_material(&t, bark), Some(bark));
        assert_eq!(resolve_rubble_material(&t, plain), Some(plain));
    }

    #[test]
    fn edit_spawns_conserve_multi_layer_trunk_and_castle_wall_debris() {
        let (t, ashlar, rubble_core, bark, sapwood, heartwood) = test_table();
        let trunk_edit = EditResult {
            changed_from: vec![(bark, 42), (sapwood, 31), (heartwood, 19)],
            touched: Vec::new(),
            aabb: Some((VoxelCoord([10, 10, 10]), VoxelCoord([15, 15, 18]))),
            skipped: 0,
        };
        let chips = spawns_from_edit(&trunk_edit, &t, 7, RUBBLE_FRAME_CAP);
        assert_eq!(
            chips.len(),
            (42 + 31 + 19usize).div_ceil(CARVE_CHIP_DIVISOR)
        );
        assert!(
            chips
                .iter()
                .all(|c| (c.half_voxels - RUBBLE_CHIP_HALF_VOXELS).abs() < 1e-6)
        );
        let mut counts = BTreeMap::new();
        for c in &chips {
            *counts
                .entry((c.material_id & 0xFFFF) as MaterialId)
                .or_insert(0u32) += 1;
        }
        assert!(*counts.get(&bark).unwrap_or(&0) > *counts.get(&sapwood).unwrap_or(&0));
        assert!(*counts.get(&sapwood).unwrap_or(&0) > *counts.get(&heartwood).unwrap_or(&0));
        assert!(*counts.get(&heartwood).unwrap_or(&0) >= 1);

        let wall_edit = EditResult {
            changed_from: vec![(ashlar, 60), (rubble_core, 25)],
            touched: Vec::new(),
            aabb: Some((VoxelCoord([0, 0, 0]), VoxelCoord([8, 8, 8]))),
            skipped: 0,
        };
        let wall_chips = spawns_from_edit(&wall_edit, &t, 11, RUBBLE_FRAME_CAP);
        assert_eq!(wall_chips.len(), 85usize.div_ceil(CARVE_CHIP_DIVISOR));
        assert!(
            wall_chips
                .iter()
                .all(|c| (c.material_id & 0xFFFF) as MaterialId == rubble_core)
        );
    }

    #[test]
    fn mega_carve_scales_proportionally_without_dropping_minority_materials() {
        let (t, _, rubble_core, bark, sapwood, heartwood) = test_table();
        let mega = EditResult {
            changed_from: vec![
                (rubble_core, 20_000),
                (bark, 20),
                (sapwood, 5),
                (heartwood, 1),
            ],
            touched: Vec::new(),
            aabb: Some((VoxelCoord([0, 0, 0]), VoxelCoord([30, 30, 30]))),
            skipped: 0,
        };
        let chips = spawns_from_edit(&mega, &t, 99, RUBBLE_FRAME_CAP);
        assert_eq!(chips.len(), RUBBLE_FRAME_CAP);
        let mut counts = BTreeMap::new();
        for c in &chips {
            *counts
                .entry((c.material_id & 0xFFFF) as MaterialId)
                .or_insert(0u32) += 1;
        }
        let n_rubble = *counts.get(&rubble_core).unwrap_or(&0);
        let n_bark = *counts.get(&bark).unwrap_or(&0);
        let n_sap = *counts.get(&sapwood).unwrap_or(&0);
        let n_heart = *counts.get(&heartwood).unwrap_or(&0);
        assert!(
            n_rubble > 4_000,
            "majority keeps proportional share: {n_rubble}"
        );
        assert!((1..=20).contains(&n_bark), "bark={n_bark}");
        assert!((1..=5).contains(&n_sap), "sap={n_sap}");
        assert_eq!(
            n_heart, 1,
            "1-voxel minority must never be dropped or over-allocated"
        );
        assert_eq!(n_rubble + n_bark + n_sap + n_heart, RUBBLE_FRAME_CAP as u32);
    }

    #[test]
    fn surface_talus_settles_on_floor_and_conserves_burst_voxels() {
        let (t, ashlar, rubble_core, bark, _, _) = test_table();
        let src = svet_world::FnSource(move |v: [i32; 3]| if v[2] <= 8 { ashlar } else { AIR });
        let world = World::generate(svet_world::ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &t);
        let burst = RubbleBurst {
            pos: Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 16 * FIXED_ONE]),
            base_vel: Fixed3([0; 3]),
            radius_fixed: (3 * FIXED_ONE) as i32,
            full_voxel: true,
            seed: 19,
            counts: vec![(ashlar, 80), (bark, 20)],
        };
        let (talus, spawns) = split_rubble_burst_with_talus(
            &world,
            &burst,
            &t,
            60.0,
            RUBBLE_FRAME_CAP,
            TalusBudget {
                frac: BURST_TALUS_FRAC,
                max_voxels: BURST_TALUS_MAX_VOXELS,
            },
        );
        let (origin, prefab) = talus.expect("full-voxel burst deposits surface talus on floor");
        assert_eq!(origin.0[2], 9, "talus lands directly on solid floor z = 8");
        let settled = prefab.written_count();
        assert_eq!(settled, 60, "60% of 100 burst voxels settle as world talus");
        assert_eq!(
            settled + spawns.len(),
            100,
            "settled talus + GPU chips conserve 100% of burst voxels"
        );
        assert!(spawns.iter().all(|s| {
            let m = (s.material_id & 0xFFFF) as MaterialId;
            m == rubble_core || m == bark
        }));
    }

    #[test]
    fn rubble_burst_distinguishes_5cm_crumbs_from_10cm_fracture_bricks() {
        let (t, ashlar, rubble_core, bark, _, _) = test_table();
        let bricks = RubbleBurst {
            pos: Fixed3([10 * FIXED_ONE, 20 * FIXED_ONE, 30 * FIXED_ONE]),
            base_vel: Fixed3([FIXED_ONE / 4, 0, -FIXED_ONE / 2]),
            radius_fixed: (2 * FIXED_ONE) as i32,
            full_voxel: true,
            seed: 42,
            counts: vec![(ashlar, 18), (bark, 6)],
        };
        let spawned = spawns_from_rubble_burst(&bricks, &t, 60.0, RUBBLE_FRAME_CAP);
        assert_eq!(spawned.len(), 24);
        assert!(
            spawned
                .iter()
                .all(|s| (s.half_voxels - RUBBLE_BRICK_HALF_VOXELS).abs() < 1e-6)
        );
        let rubble_n = spawned
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) as MaterialId == rubble_core)
            .count();
        let bark_n = spawned
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) as MaterialId == bark)
            .count();
        assert_eq!((rubble_n, bark_n), (18, 6));

        let crumbs = RubbleBurst {
            full_voxel: false,
            ..bricks
        };
        let spawned_crumbs = spawns_from_rubble_burst(&crumbs, &t, 60.0, RUBBLE_FRAME_CAP);
        assert!(
            spawned_crumbs
                .iter()
                .all(|s| (s.half_voxels - RUBBLE_CHIP_HALF_VOXELS).abs() < 1e-6)
        );
    }

    #[test]
    fn cap_rubble_spawns_preserves_minority_materials_across_multiple_bursts() {
        let mut spawns = Vec::new();
        for i in 0..5_000u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [i as f32, 0.0, 0.0],
                half_voxels: RUBBLE_CHIP_HALF_VOXELS,
                vel_voxels_s: [0.0; 3],
                material_id: 1,
            });
        }
        for i in 0..3u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [i as f32, 1.0, 0.0],
                half_voxels: RUBBLE_BRICK_HALF_VOXELS,
                vel_voxels_s: [0.0; 3],
                material_id: 7,
            });
        }
        cap_rubble_spawns(&mut spawns, RUBBLE_FRAME_CAP);
        assert_eq!(spawns.len(), RUBBLE_FRAME_CAP);
        let n7 = spawns
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 7)
            .count();
        assert!((1..=3).contains(&n7), "minority material retained: {n7}");
    }
}
