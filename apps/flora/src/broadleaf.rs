//! Broadleaf tree recipes on `svet_world::grow::scaffold`, flat [`Tips::Plates`] foliage
//! shelves and buttress-aligned dorsal [`Drape::dorsal_roots`] (ADR-0141, Plan 0199).

use std::sync::Arc;

use svet_world::fixed::{FIXED_HALF, FIXED_ONE};
use svet_world::grow::scaffold::grow_scaffold;
use svet_world::grow::{PlateClusters, ScaffoldSettings, Tips, rasterize_with};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::{Drape, Item};
use svet_world::{MaterialId, Prefab};

use crate::habit::{Habit, build_uprooted_item, transform_broadleaf};
use crate::{BarkDetail, CANOPY_RULE, FloraPalette, crown_remaps, dir16, pick_range};

const BROADLEAF_SALT: u64 = 0xB20A_D1EA_F000_0001;
const ROOT_SALT: u64 = 0xB20A_D1EA_F000_0002;

/// Complete integer parameter set for one broadleaf tree species.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadleafRecipe {
    /// Human-readable species name.
    pub name: &'static str,
    /// Height range `(min, max)` in voxels.
    pub height: (u32, u32),
    /// Crown radius range `(min, max)` in voxels.
    pub radius: (u32, u32),
    /// Bole split fraction in `1/256`ths of height.
    pub split_from_q8: u8,
    /// Secondary ascending leader count range `(min, max)`.
    pub leaders: (u8, u8),
    /// Alternating lateral boughs per leader.
    pub boughs_per_leader: u8,
    /// Recursive sub-fork depth (`1..=3`).
    pub fork_depth: u8,
    /// Upward branch pitch bias in `1/256`ths (negative droops like willow).
    pub lift_q8: i16,
    /// Horizontal shelving flatness (`0` = billowing dome, `255` = flat plates).
    pub plate_flat_q8: u8,
    /// Maximum lean angle in degrees.
    pub lean_deg: u32,
    /// Trunk cap radius range `(min, max)` in voxels.
    pub trunk_cap: (u32, u32),
    /// Plate horizontal semi-radius, in voxels.
    pub plate_radius_xy: u32,
    /// Plate vertical thickness, in voxels.
    pub plate_thickness_z: u32,
    /// Plate rim roughness (`0..=255`).
    pub plate_roughness: u8,
    /// Optional dorsal root radius range `(min, max)`, in voxels.
    pub roots: Option<(u32, u32)>,
    /// Dorsal root spoke count (`4..=7`).
    pub root_spokes: u8,
    /// Dorsal root collar crest height boost, in voxels.
    pub root_crest: u8,
    /// Dorsal root horizontal flank shoulder width, in voxels.
    pub root_shoulder: u8,
    /// Footing depth in voxels.
    pub footing: u8,
    /// Scatter pick weight.
    pub weight: u16,
    /// Three-shade leaf palette (`[mid, sunlit_top, shaded_underside]`).
    pub leaves: [MaterialId; 3],
    /// Outer bark material.
    pub bark: MaterialId,
    /// Bark collar, scar and concentric interior wood anatomy.
    pub detail: BarkDetail,
}

/// Optional live-inspector knob overrides for a single broadleaf build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BroadleafOverrides {
    /// Override height in voxels.
    pub height: Option<u32>,
    /// Override crown radius in voxels.
    pub radius: Option<u32>,
    /// Override bole split fraction (`1/256`ths).
    pub crown_start_q8: Option<u8>,
    /// Override secondary leader count.
    pub leaders: Option<u8>,
    /// Override horizontal lean magnitude in voxels.
    pub lean_vox: Option<i32>,
    /// Override vertical pitch/droop bias (`lift_q8`).
    pub lift_q8: Option<i16>,
    /// Override dorsal root flare crest boost.
    pub flare: Option<u8>,
    /// Override branch-collar flare (`collar_flare_q8`).
    pub collar_flare_q8: Option<u16>,
    /// Override outer trunk scar density (`scar_density_q8`).
    pub scar_density_q8: Option<u8>,
}

/// Result of growing one broadleaf specimen.
#[derive(Clone, Debug)]
pub struct GrownBroadleaf {
    /// Plantable [`Item`] with far copies, footing, remaps and optional dorsal root drape.
    pub item: Item,
    /// Rasterised prefab.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Deterministic skeleton hash (isolated from foliage/detail settings).
    pub skeleton_hash: u64,
}

/// Grows one broadleaf specimen from `recipe`, `seed`, `habit` and optional inspector overrides.
pub fn grow_broadleaf(
    recipe: &BroadleafRecipe,
    seed: u64,
    habit: Habit,
    overrides: BroadleafOverrides,
) -> GrownBroadleaf {
    grow_broadleaf_inner(recipe, seed, habit, overrides, true)
}

/// Like [`grow_broadleaf`] but skips L1..L3 [`svet_world::plant::FarCopy`] mip generation for
/// sub-30 ms single-specimen live stage restamping (identical near [`Prefab::id`]).
pub fn grow_broadleaf_near(
    recipe: &BroadleafRecipe,
    seed: u64,
    habit: Habit,
    overrides: BroadleafOverrides,
) -> GrownBroadleaf {
    grow_broadleaf_inner(recipe, seed, habit, overrides, false)
}

/// Builds the deterministic broadleaf [`svet_world::grow::Skeleton`] and [`Tips`] for `recipe`,
/// `seed`, `habit` and `overrides` without rasterising (identical to the skeleton used by
/// [`grow_broadleaf`]).
pub fn scaffold_and_tips(
    recipe: &BroadleafRecipe,
    seed: u64,
    habit: Habit,
    overrides: BroadleafOverrides,
) -> (svet_world::grow::Skeleton, Tips) {
    let (s, tr) = prepare_broadleaf(recipe, seed, habit, overrides);
    let skel = grow_scaffold(s, tr.scaffold);
    let tips = tr.plates.map_or(Tips::None, Tips::Plates);
    (skel, tips)
}

fn prepare_broadleaf(
    recipe: &BroadleafRecipe,
    seed: u64,
    habit: Habit,
    overrides: BroadleafOverrides,
) -> (u64, crate::habit::BroadleafHabit) {
    let s = mix64(seed ^ BROADLEAF_SALT ^ habit.salt());
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick_u32 =
        |k: i32, (lo, hi): (u32, u32)| pick_range(h(k), i64::from(lo), i64::from(hi)) as u32;

    let height = overrides
        .height
        .unwrap_or_else(|| pick_u32(0, recipe.height))
        .max(20);
    let radius = overrides
        .radius
        .unwrap_or_else(|| pick_u32(1, recipe.radius))
        .max(6);
    let leaders = overrides
        .leaders
        .unwrap_or_else(|| {
            pick_range(
                h(2),
                i64::from(recipe.leaders.0),
                i64::from(recipe.leaders.1),
            ) as u8
        })
        .clamp(1, 6);
    let split_from_q8 = overrides.crown_start_q8.unwrap_or(recipe.split_from_q8);
    let deg = pick_u32(3, (0, recipe.lean_deg));
    let off = overrides.lean_vox.unwrap_or_else(|| {
        let crown_h = height * (256 - u32::from(split_from_q8)) / 256;
        ((height - crown_h / 2) * deg * 1745 / 100_000) as i32
    });
    let d16 = dir16(h(4));
    let lean = [d16[0] * off / 1000, d16[1] * off / 1000];
    let trunk_cap = i64::from(pick_u32(5, recipe.trunk_cap).max(2)) * FIXED_ONE;
    let roots = recipe.roots.map(|r| pick_u32(6, r));

    let mut detail_spec = recipe.detail;
    if let Some(cf) = overrides.collar_flare_q8 {
        detail_spec.collar_flare_q8 = cf;
    }
    if let Some(sd) = overrides.scar_density_q8 {
        detail_spec.scar_density_q8 = sd;
    }

    let base_cfg = ScaffoldSettings {
        root: [0, 0, 0],
        height,
        radius,
        split_from_q8,
        leaders,
        boughs_per_leader: recipe.boughs_per_leader,
        fork_depth: recipe.fork_depth,
        lift_q8: overrides.lift_q8.unwrap_or(recipe.lift_q8),
        plate_flat_q8: recipe.plate_flat_q8,
        lean,
        lop_mask_q8: 0,
        storm_dir_q8: None,
        trunk_cap,
        pipe_tip: FIXED_HALF,
    };
    let footing_floor = (u32::from(recipe.footing) + recipe.plate_thickness_z + 3) as i32;
    let min_plate_z =
        ((height * u32::from(split_from_q8) / 256).saturating_sub(2) as i32).max(footing_floor);
    let base_plates = Some(PlateClusters {
        seed: s,
        radius_xy: recipe.plate_radius_xy,
        thickness_z: recipe.plate_thickness_z,
        flatness_q8: recipe.plate_flat_q8,
        roughness: recipe.plate_roughness,
        min_z: min_plate_z,
        palette: recipe.leaves,
    });
    let bleached = detail_spec.bleached_bark.unwrap_or(recipe.bark);
    let crest = overrides.flare.unwrap_or(recipe.root_crest);
    let mut tr = transform_broadleaf(
        habit,
        s,
        base_cfg,
        base_plates,
        recipe.bark,
        bleached,
        detail_spec.wood_detail(s, false),
        roots,
        crest,
        recipe.root_shoulder,
    );
    if let Some(p) = &mut tr.plates {
        p.min_z = p.min_z.max(footing_floor);
    }
    (s, tr)
}

fn grow_broadleaf_inner(
    recipe: &BroadleafRecipe,
    seed: u64,
    habit: Habit,
    overrides: BroadleafOverrides,
    with_far: bool,
) -> GrownBroadleaf {
    let (s, tr) = prepare_broadleaf(recipe, seed, habit, overrides);

    let skel = grow_scaffold(s, tr.scaffold);
    let tips = tr.plates.map_or(Tips::None, Tips::Plates);
    if habit == Habit::Uprooted {
        let plate_r = (tr.scaffold.trunk_cap / FIXED_ONE).clamp(5, 16) as u32 * 2;
        let (prefab, anchor, item, skeleton_hash) = build_uprooted_item(
            &skel,
            s,
            plate_r,
            tr.bark,
            &tips,
            tr.detail,
            recipe.weight,
            with_far,
        );
        let item = if tr.plates.is_some() {
            item.with_remaps(crown_remaps(recipe.leaves))
        } else {
            item
        };
        return GrownBroadleaf {
            item,
            prefab,
            anchor,
            skeleton_hash,
        };
    }

    let skeleton_hash = skel.hash();
    let g = rasterize_with(&skel, tr.bark, &tips, tr.detail);
    let mut item = Item::new(Arc::new(g.prefab.clone()), g.root, recipe.weight)
        .with_footing(recipe.footing)
        .with_fill_materials(crate::wood_fill_materials(tr.bark, &tr.detail));
    if with_far {
        item = item.with_far(CANOPY_RULE);
    }
    if tr.plates.is_some() {
        item = item.with_remaps(crown_remaps(recipe.leaves));
    }
    if let Some(rr) = tr.root_radius {
        item = item.with_drape(Drape::dorsal_roots(
            s ^ ROOT_SALT,
            rr,
            recipe.root_spokes,
            tr.bark,
            tr.root_crest,
            tr.root_shoulder,
            2,
        ));
    }
    GrownBroadleaf {
        item,
        prefab: g.prefab,
        anchor: g.root,
        skeleton_hash,
    }
}

/// Spreading English / woodland oak (`14–21 m`, wide multi-leader crown, dorsal buttress roots).
pub fn oak_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "oak",
        height: (140, 210),
        radius: (48, 72),
        split_from_q8: 72,
        leaders: (4, 5),
        boughs_per_leader: 3,
        fork_depth: 2,
        lift_q8: 56,
        plate_flat_q8: 196,
        lean_deg: 7,
        trunk_cap: (6, 9),
        plate_radius_xy: 9,
        plate_thickness_z: 4,
        plate_roughness: 84,
        roots: Some((32, 48)),
        root_spokes: 6,
        root_crest: 4,
        root_shoulder: 2,
        footing: 12,
        weight: 3,
        leaves: p.oak_leaves,
        bark: p.bark_gray,
        detail: BarkDetail {
            collar_flare_q8: 112,
            collar_span: 5,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 16,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 140,
            bleached_bark: Some(p.bark_pale),
        },
    }
}

/// Tall woodland beech / broadleaf (`14–22 m`, level layered foliage plates, dorsal roots).
pub fn beech_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "beech",
        height: (140, 220),
        radius: (38, 58),
        split_from_q8: 88,
        leaders: (3, 5),
        boughs_per_leader: 4,
        fork_depth: 2,
        lift_q8: 68,
        plate_flat_q8: 236,
        lean_deg: 6,
        trunk_cap: (5, 8),
        plate_radius_xy: 8,
        plate_thickness_z: 3,
        plate_roughness: 72,
        roots: Some((28, 44)),
        root_spokes: 5,
        root_crest: 3,
        root_shoulder: 2,
        footing: 12,
        weight: 3,
        leaves: p.beech_leaves,
        bark: p.bark,
        detail: BarkDetail {
            collar_flare_q8: 104,
            collar_span: 4,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 14,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 136,
            bleached_bark: Some(p.bark_pale),
        },
    }
}

/// Silver birch (`13–20 m`, airy ascending crown, white bark with dark lenticel eyes).
pub fn birch_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "birch",
        height: (130, 200),
        radius: (26, 40),
        split_from_q8: 96,
        leaders: (3, 4),
        boughs_per_leader: 3,
        fork_depth: 2,
        lift_q8: 108,
        plate_flat_q8: 144,
        lean_deg: 8,
        trunk_cap: (3, 5),
        plate_radius_xy: 7,
        plate_thickness_z: 3,
        plate_roughness: 92,
        roots: Some((16, 26)),
        root_spokes: 4,
        root_crest: 2,
        root_shoulder: 1,
        footing: 10,
        weight: 2,
        leaves: p.birch_leaves,
        bark: p.bark_pale,
        detail: BarkDetail {
            collar_flare_q8: 88,
            collar_span: 3,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 34,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 124,
            bleached_bark: Some(p.bark_gray),
        },
    }
}

/// Weeping willow (`12–18 m`, arching leaders with drooping hanging foliage skirts).
pub fn willow_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "willow",
        height: (120, 180),
        radius: (42, 60),
        split_from_q8: 68,
        leaders: (4, 5),
        boughs_per_leader: 4,
        fork_depth: 2,
        lift_q8: -116,
        plate_flat_q8: 96,
        lean_deg: 9,
        trunk_cap: (5, 8),
        plate_radius_xy: 7,
        plate_thickness_z: 6,
        plate_roughness: 96,
        roots: Some((26, 40)),
        root_spokes: 5,
        root_crest: 3,
        root_shoulder: 2,
        footing: 12,
        weight: 2,
        leaves: p.willow_leaves,
        bark: p.bark,
        detail: BarkDetail {
            collar_flare_q8: 96,
            collar_span: 4,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 16,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 132,
            bleached_bark: Some(p.bark_pale),
        },
    }
}

/// Columnar poplar / aspen (`14–22 m`, fastigiate steep ascending leaders).
pub fn poplar_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "poplar",
        height: (140, 220),
        radius: (15, 22),
        split_from_q8: 60,
        leaders: (3, 4),
        boughs_per_leader: 4,
        fork_depth: 1,
        lift_q8: 168,
        plate_flat_q8: 128,
        lean_deg: 3,
        trunk_cap: (4, 6),
        plate_radius_xy: 5,
        plate_thickness_z: 4,
        plate_roughness: 72,
        roots: None,
        root_spokes: 4,
        root_crest: 2,
        root_shoulder: 1,
        footing: 10,
        weight: 1,
        leaves: p.columnar_leaves,
        bark: p.bark_pale,
        detail: BarkDetail {
            collar_flare_q8: 84,
            collar_span: 3,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 20,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 130,
            bleached_bark: Some(p.bark_gray),
        },
    }
}

/// Monumental ancient giant oak (`36–48 m`, massive multi-leader dome and heavy buttress roots).
pub fn giant_oak_recipe(p: &FloraPalette) -> BroadleafRecipe {
    BroadleafRecipe {
        name: "giant oak",
        height: (360, 480),
        radius: (100, 136),
        split_from_q8: 80,
        leaders: (4, 5),
        boughs_per_leader: 4,
        fork_depth: 2,
        lift_q8: 64,
        plate_flat_q8: 212,
        lean_deg: 5,
        trunk_cap: (14, 20),
        plate_radius_xy: 11,
        plate_thickness_z: 4,
        plate_roughness: 84,
        roots: Some((68, 96)),
        root_spokes: 7,
        root_crest: 5,
        root_shoulder: 3,
        footing: 20,
        weight: 1,
        leaves: p.giant_broad_leaves,
        bark: p.bark_gray,
        detail: BarkDetail {
            collar_flare_q8: 112,
            collar_span: 6,
            scar_material: Some(p.bark_dark),
            scar_density_q8: 12,
            sapwood: Some(p.sapwood),
            heartwood: Some(p.heartwood),
            heart_q8: 144,
            bleached_bark: Some(p.bark_pale),
        },
    }
}
