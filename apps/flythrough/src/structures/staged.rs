//! Staged structure runtime helpers: `foundation on|off` (`IntoAir` terrain fill), per-stage
//! `next stage` / `reveal` / `demolish` slab planning, and `find_unsupported` collapse/detach
//! after `Erase` stamps (ADR-0067, Plan 0084 Phase 3).

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_assets::VoxScene;
use svet_world::grow::SparseBricks;
use svet_world::stamp::Axis;
use svet_world::{
    AIR, Anchors, CoarseGrid, MaterialId, Op, Prefab, Rot, StampPolicy, SupportSettings,
    VoxelCoord, World, demolish, find_unsupported, reveal,
};

/// Maximum coarse (`8^3`) cell count detached as a single dynamic rigid body (`48` cells =
/// up to `24,576` voxels). Oversized unsupported regions fall back to `Op::Remove` rubble.
pub use crate::logic::MAX_DETACH_CELLS;

/// Maximum downward air-column depth filled beneath a structure overhang (`6.4 m` at 10 cm/voxel).
pub const MAX_FOUNDATION_DEPTH: i32 = 64;

/// Default slab thickness (in voxels along world +Z) per server tick for `reveal` and `demolish`.
pub const REVEAL_SLAB: u32 = 1;

/// Builds a single `StampPolicy::IntoAir` foundation stamp filling air beneath the base-plane
/// footprint columns (`col_z == min_base_z`) of `scene` (placed at `offset`, turned `quarters`
/// quarter turns) down to the first non-air terrain voxel in `world` (capped at
/// [`MAX_FOUNDATION_DEPTH`]).
///
/// Only columns whose lowest solid voxel sits at `min_base_z` are extended downward, so upper
/// stages, roof eaves, and open arches (`col_z > min_base_z`) never receive stone curtains
/// beneath them and all foundation voxels stay strictly below `min_base_z` (and `clear_box`).
///
/// Returns `None` when every base-footprint column already rests directly on non-air terrain or
/// when the scene has no solid voxels. Existing rock and terrain voxels are never overwritten.
pub fn foundation_op(
    world: &World,
    scene: &VoxScene,
    offset: [i32; 3],
    quarters: u8,
    fallback_mat: MaterialId,
) -> Option<(Arc<Prefab>, Op)> {
    let placements = scene.placed_at(offset, quarters);
    if placements.is_empty() {
        return None;
    }
    // Lowest solid voxel `(z, material)` per `(x, y)` world column across the whole structure.
    let mut footprint: BTreeMap<(i32, i32), (i32, MaterialId)> = BTreeMap::new();
    let mut min_base_z = i32::MAX;
    for (prefab, origin, rot) in &placements {
        let turned = svet_world::prefab::Turned::new(Arc::clone(prefab), *rot);
        turned.for_each_written(|local, m| {
            if m == AIR {
                return;
            }
            let wx = origin.0[0] + local[0] as i32;
            let wy = origin.0[1] + local[1] as i32;
            let wz = origin.0[2] + local[2] as i32;
            min_base_z = min_base_z.min(wz);
            footprint
                .entry((wx, wy))
                .and_modify(|entry| {
                    if wz < entry.0 {
                        *entry = (wz, m);
                    }
                })
                .or_insert((wz, m));
        });
    }
    if footprint.is_empty() {
        return None;
    }

    // Pick the most common solid material at `min_base_z` (tie-break: lowest MaterialId) so the
    // foundation matches the structure's base masonry.
    let mut mat_counts: BTreeMap<MaterialId, u32> = BTreeMap::new();
    for &(z, m) in footprint.values() {
        if z == min_base_z {
            *mat_counts.entry(m).or_default() += 1;
        }
    }
    let foundation_mat = mat_counts
        .into_iter()
        .max_by(|(m_a, c_a), (m_b, c_b)| c_a.cmp(c_b).then_with(|| m_b.cmp(m_a)))
        .map_or(fallback_mat, |(m, _)| m);

    let mut columns: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut min_xyz = [i32::MAX; 3];
    let mut max_xyz = [i32::MIN; 3];
    for ((x, y), (col_z, _)) in footprint {
        if col_z != min_base_z {
            continue;
        }
        let mut depth = 0i32;
        while depth < MAX_FOUNDATION_DEPTH {
            let z = col_z - 1 - depth;
            if world.material_at(VoxelCoord([x, y, z])) == Some(AIR) {
                depth += 1;
            } else {
                break;
            }
        }
        if depth > 0 {
            let z_lo = col_z - depth;
            let z_hi = col_z - 1;
            columns.push((x, y, z_lo, z_hi));
            min_xyz[0] = min_xyz[0].min(x);
            min_xyz[1] = min_xyz[1].min(y);
            min_xyz[2] = min_xyz[2].min(z_lo);
            max_xyz[0] = max_xyz[0].max(x);
            max_xyz[1] = max_xyz[1].max(y);
            max_xyz[2] = max_xyz[2].max(z_hi);
        }
    }
    if columns.is_empty() {
        return None;
    }

    let size = [0, 1, 2].map(|k| (max_xyz[k] - min_xyz[k] + 1) as u32);
    let mut sparse = SparseBricks::new([0; 3], size);
    for (x, y, z_lo, z_hi) in columns {
        let lx = x - min_xyz[0];
        let ly = y - min_xyz[1];
        for z in z_lo..=z_hi {
            sparse.set([lx, ly, z - min_xyz[2]], foundation_mat);
        }
    }
    let prefab = Arc::new(sparse.prefab([0; 3], size));
    let op = Op::Stamp {
        prefab: prefab.id(),
        origin: VoxelCoord(min_xyz),
        rot: Rot::IDENTITY,
        policy: StampPolicy::IntoAir,
        region: None,
    };
    Some((prefab, op))
}

/// Groups consecutive `Op::Stamp` ops belonging to the same slab bucket
/// `(origin.z + rlo.z - stage_lo) / slab` into per-tick batches so multi-placement stages and
/// multi-stage demolitions advance strictly one Z slab per tick even when `slab > 1`.
fn group_by_slab(ops: Vec<Op>, stage_lo: i64, slab: u32) -> Vec<Vec<Op>> {
    let step = i64::from(slab.max(1));
    let mut batches: Vec<Vec<Op>> = Vec::new();
    let mut cur_bucket: Option<i64> = None;
    for op in ops {
        let key = match &op {
            Op::Stamp {
                origin,
                region: Some((rlo, _)),
                ..
            } => {
                let wz = i64::from(origin.0[2]) + i64::from(rlo[2]);
                Some((wz - stage_lo).div_euclid(step))
            }
            _ => None,
        };
        if key.is_some() && key == cur_bucket {
            if let Some(last) = batches.last_mut() {
                last.push(op);
            }
        } else {
            cur_bucket = key;
            batches.push(vec![op]);
        }
    }
    batches
}

/// World-Z inclusive bounds `(z_lo, z_hi)` across non-empty rotated `placements`.
fn placements_z_bounds(placements: &[(Arc<Prefab>, VoxelCoord, Rot)]) -> Option<(i64, i64)> {
    let mut z_lo = i64::MAX;
    let mut z_hi = i64::MIN;
    for (prefab, origin, rot) in placements {
        let ts = rot.apply_size(prefab.size());
        if ts.contains(&0) {
            continue;
        }
        let p_lo = i64::from(origin.0[2]);
        let p_hi = p_lo + i64::from(ts[2]) - 1;
        z_lo = z_lo.min(p_lo);
        z_hi = z_hi.max(p_hi);
    }
    (z_lo <= z_hi).then_some((z_lo, z_hi))
}

/// Groups consecutive `Op::Stamp` ops sharing the same world-Z slab (`origin.z + rlo.z`) into
/// per-tick batches so multi-placement stages advance uniformly across all parts.
pub fn group_by_z_slab(ops: Vec<Op>) -> Vec<Vec<Op>> {
    group_by_slab(ops, 0, 1)
}

/// Runtime state of a placed structure whose stages can be advanced (`next stage`, `reveal`)
/// or torn down (`demolish`).
#[derive(Clone)]
pub struct StagedStructure {
    pub name: String,
    pub scene: Arc<VoxScene>,
    pub offset: [i32; 3],
    pub quarters: u8,
    /// Number of stages already started/built (`0..=scene.stages.len()`).
    pub built_stages: usize,
    /// Optional foundation prefab stamped beneath overhangs.
    pub foundation: Option<(Arc<Prefab>, VoxelCoord)>,
}

impl StagedStructure {
    /// Total number of stages in the structure's scene.
    pub fn total_stages(&self) -> usize {
        self.scene.stages.len()
    }

    /// Short menu status string (`chapel 1/3`, `chapel done`, etc.).
    pub fn status_words(&self) -> String {
        let total = self.total_stages();
        if self.built_stages >= total {
            format!("{} {total}/{total}", self.name)
        } else {
            format!("{} {}/{total}", self.name, self.built_stages)
        }
    }

    /// Emits whole-stage `StampPolicy::IntoAir` ops for the next unbuilt stage and advances
    /// `built_stages`. Returns `None` once all stages are built.
    pub fn next_stage_ops(&mut self) -> Option<(usize, String, Vec<Op>)> {
        let idx = self.built_stages;
        let stage = self.scene.stages.get(idx)?;
        let stage_name = stage.name.clone();
        let ops = self
            .scene
            .stage_placed_at(idx, self.offset, self.quarters)
            .into_iter()
            .map(|(p, origin, rot)| Op::Stamp {
                prefab: p.id(),
                origin,
                rot,
                policy: StampPolicy::IntoAir,
                region: None,
            })
            .collect();
        self.built_stages += 1;
        Some((idx, stage_name, ops))
    }

    /// Emits slab-by-slab `reveal(..., slab, Axis::Z, StampPolicy::IntoAir)` op batches for the
    /// next unbuilt stage and advances `built_stages`. Returns `None` once all stages are built.
    pub fn reveal_next_stage_ops(&mut self, slab: u32) -> Option<(usize, String, Vec<Vec<Op>>)> {
        let idx = self.built_stages;
        let stage = self.scene.stages.get(idx)?;
        let stage_name = stage.name.clone();
        let placements = self.scene.stage_placed_at(idx, self.offset, self.quarters);
        let ops = reveal(&placements, slab, Axis::Z, StampPolicy::IntoAir);
        self.built_stages += 1;
        let batches = match placements_z_bounds(&placements) {
            Some((z_lo, _)) => group_by_slab(ops, z_lo, slab),
            None => Vec::new(),
        };
        Some((idx, stage_name, batches))
    }

    /// Emits unified top-down (`z_max -> z_min`) `demolish(..., eff_slab, Axis::Z)` op batches
    /// across all built stages and any foundation (foundation last), scaling `eff_slab` up to
    /// `8` voxels on tall structures so multi-hundred-voxel buildings dismantle smoothly in
    /// `<= 90` ticks without undercutting upper stages, and resets `built_stages` to `0`.
    pub fn demolish_ops(&mut self, slab: u32) -> Vec<Vec<Op>> {
        let mut all_placements = Vec::new();
        if let Some((prefab, origin)) = self.foundation.take() {
            all_placements.push((prefab, origin, Rot::IDENTITY));
        }
        let count = self.built_stages.min(self.scene.stages.len());
        for idx in 0..count {
            all_placements.extend(self.scene.stage_placed_at(idx, self.offset, self.quarters));
        }
        self.built_stages = 0;
        let Some((z_lo, z_hi)) = placements_z_bounds(&all_placements) else {
            return Vec::new();
        };
        let z_span = z_hi - z_lo + 1;
        let eff_slab = slab.max(((z_span + 89) / 90).clamp(1, 8) as u32);
        let ops = demolish(&all_placements, eff_slab, Axis::Z);
        group_by_slab(ops, z_lo, eff_slab)
    }
}

/// After one or more `StampPolicy::Erase` ops change voxels in `aabbs`, unions their coarse
/// cells into one deduplicated slice, queries [`find_unsupported`] once on `coarse`, and emits
/// `Op::Detach` (`kind: 1` Debris, when `use_detach` and `cells.len() <= MAX_DETACH_CELLS`) or
/// `Op::Remove` (rubble collapse) for each newly unsupported region (ADR-0008, ADR-0067).
pub fn collapse_after_erases(
    world: &World,
    coarse: &CoarseGrid,
    aabbs: &[(VoxelCoord, VoxelCoord)],
    use_detach: bool,
    rubble: MaterialId,
) -> Vec<Op> {
    let mut changed: Vec<svet_world::CellCoord> = aabbs
        .iter()
        .flat_map(|&aabb| svet_net::cells_in(Some(aabb)))
        .collect();
    changed.sort_unstable();
    changed.dedup();
    if changed.is_empty() {
        return Vec::new();
    }
    let regions = find_unsupported(
        world,
        coarse,
        &SupportSettings::default(),
        &Anchors::default(),
        &changed,
    );
    regions
        .into_iter()
        .map(|region| {
            if use_detach && region.cells.len() <= MAX_DETACH_CELLS {
                Op::Detach {
                    cells: region.cells,
                    kind: 1,
                }
            } else {
                Op::Remove {
                    cells: region.cells,
                    rubble,
                    fraction: (1, 4),
                    max_depth: 64,
                }
            }
        })
        .collect()
}

/// Single-AABB convenience wrapper around [`collapse_after_erases`].
pub fn collapse_after_erase(
    world: &World,
    coarse: &CoarseGrid,
    aabb: Option<(VoxelCoord, VoxelCoord)>,
    use_detach: bool,
    rubble: MaterialId,
) -> Vec<Op> {
    match aabb {
        Some(b) => collapse_after_erases(world, coarse, &[b], use_detach, rubble),
        None => Vec::new(),
    }
}
