//! Whorled conifer and gnarled pine-scaffold recipes with ecological [`Habit`] transforms
//! (ADR-0141, Plan 0188, Plan 0194, Plan 0199).

use std::sync::Arc;

use svet_world::fixed::{FIXED_HALF, FIXED_ONE};
use svet_world::grow::{
    ConiferSettings, NeedlePads, PineScaffoldSettings, PineTufts, Tips, conifer, rasterize_with,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use crate::habit::{Habit, build_uprooted_item, lop_skeleton, transform_conifer, transform_pine};
use crate::{BarkDetail, CANOPY_RULE, FloraPalette, crown_remaps, dir16, pick_range};

const CONIFER_RECIPE_SALT: u64 = 0xC041_FE20_0000_0007;

/// Whorled monopodial conifer parameters (`grow_conifer` + `Tips::Pads`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhorledSpec {
    /// Inclusive branch count range per whorl.
    pub branches_per_whorl: (u8, u8),
    /// Mid-bough downward droop in `1/256`ths of bough length.
    pub droop_q8: i32,
    /// Outer-tip upward curl in `1/256`ths of bough length.
    pub upturn_q8: i32,
    /// Crown taper exponent in `1/256`ths (`256` = cone).
    pub profile_exp_q8: u16,
    /// Lateral herringbone sub-bough pairs per primary bough.
    pub twig_pairs: u8,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
    /// Horizontal needle-pad reach, in voxels.
    pub pad_radius_xy: u32,
    /// Flat needle-pad shelf thickness, in voxels.
    pub pad_thickness_z: u32,
    /// Outer rim feather drop, in voxels.
    pub pad_droop_outer: i8,
    /// Needle silhouette roughness (`0..=255`).
    pub pad_roughness: u8,
}

/// Gnarled crooked pine-scaffold parameters (`grow_pine_scaffold` + `Tips::Tufts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PineSpec {
    /// Lower dead bare bark stubs.
    pub dead_stubs: u8,
    /// Trunk S-bend crook amplitude, in voxels.
    pub trunk_crook: u8,
    /// Windward crown bias in `1/256`ths.
    pub wind_bias_q8: u16,
    /// Lower limb pitch in `1/256`ths.
    pub base_pitch_q8: i32,
    /// Upper limb pitch in `1/256`ths.
    pub top_pitch_q8: i32,
    /// Crown profile exponent in `1/256`ths.
    pub profile_exp_q8: u16,
    /// Sub-bough fork depth.
    pub forks: u8,
    /// Whether the upper leader forks co-dominantly.
    pub fork_leader: bool,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
    /// Billowing needle tuft horizontal radius, in voxels.
    pub tuft_radius_xy: u32,
    /// Billowing needle tuft vertical thickness, in voxels.
    pub tuft_thickness_z: u32,
    /// Tuft silhouette roughness (`0..=255`).
    pub tuft_roughness: u8,
}

/// Conifer crown grammar family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConiferKind {
    /// Monopodial whorled spruce / fir / lodgepole pine.
    Whorled(WhorledSpec),
    /// Gnarled pine scaffold (Scots, giant, scrub, pinyon).
    Pine(PineSpec),
}

/// Complete integer parameter set for one conifer species.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConiferRecipe {
    /// Human-readable species name.
    pub name: &'static str,
    /// Grammar family and parameters.
    pub kind: ConiferKind,
    /// Leader height range `(min, max)` in voxels.
    pub height: (u32, u32),
    /// Widest outer bough radius range `(min, max)` in voxels.
    pub radius: (u32, u32),
    /// Whorl count (or limb count for pine) range `(min, max)`.
    pub parts: (u32, u32),
    /// Crown start height in `1/256`ths of total height.
    pub crown_from_q8: u32,
    /// Maximum leader lean in degrees.
    pub lean_deg: u32,
    /// Trunk cap radius range `(min, max)` in voxels.
    pub trunk_cap: (u32, u32),
    /// Footing depth in voxels.
    pub footing: u8,
    /// Scatter pick weight.
    pub weight: u16,
    /// Three-shade needle palette (`[mid, sunlit_tip, shaded_underside]`).
    pub leaves: [MaterialId; 3],
    /// Outer bark material.
    pub bark: MaterialId,
    /// Bark collar, scar and concentric interior wood anatomy.
    pub detail: BarkDetail,
}

/// Optional live-inspector knob overrides for a single conifer build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConiferOverrides {
    /// Override total height in voxels.
    pub height: Option<u32>,
    /// Override base crown radius in voxels.
    pub radius: Option<u32>,
    /// Override crown start fraction in `1/256`ths.
    pub crown_start_q8: Option<u8>,
    /// Override whorl / limb count.
    pub whorls: Option<u32>,
    /// Override horizontal lean magnitude in voxels.
    pub lean_vox: Option<i32>,
    /// Override bough droop / pitch bias (`droop_q8`).
    pub droop_q8: Option<i32>,
    /// Override branch-collar flare (`collar_flare_q8`).
    pub collar_flare_q8: Option<u16>,
    /// Override outer trunk scar density (`scar_density_q8`).
    pub scar_density_q8: Option<u8>,
}

/// Result of growing one conifer specimen.
#[derive(Clone, Debug)]
pub struct GrownConifer {
    /// Plantable [`Item`] with far copies, footing and leaf remaps.
    pub item: Item,
    /// Rasterised prefab.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Deterministic skeleton hash.
    pub skeleton_hash: u64,
}

/// Grows one conifer specimen from `recipe`, `seed`, `habit` and optional overrides.
pub fn grow_conifer_recipe(
    recipe: &ConiferRecipe,
    seed: u64,
    habit: Habit,
    overrides: ConiferOverrides,
) -> GrownConifer {
    grow_conifer_inner(recipe, seed, habit, overrides, true)
}

/// Like [`grow_conifer_recipe`] but skips L1..L3 [`svet_world::plant::FarCopy`] generation for
/// sub-30 ms live stage restamping (identical near [`Prefab::id`]).
pub fn grow_conifer_recipe_near(
    recipe: &ConiferRecipe,
    seed: u64,
    habit: Habit,
    overrides: ConiferOverrides,
) -> GrownConifer {
    grow_conifer_inner(recipe, seed, habit, overrides, false)
}

fn grow_conifer_inner(
    recipe: &ConiferRecipe,
    seed: u64,
    habit: Habit,
    overrides: ConiferOverrides,
    with_far: bool,
) -> GrownConifer {
    let s = mix64(seed ^ CONIFER_RECIPE_SALT ^ habit.salt());
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, (lo, hi): (u32, u32)| pick_range(h(k), i64::from(lo), i64::from(hi)) as u32;

    let height = overrides
        .height
        .unwrap_or_else(|| pick(0, recipe.height))
        .max(24);
    let radius = overrides
        .radius
        .unwrap_or_else(|| pick(1, recipe.radius))
        .max(8);
    let parts = overrides
        .whorls
        .unwrap_or_else(|| pick(2, recipe.parts))
        .max(3);
    let crown_from_q8 = overrides
        .crown_start_q8
        .map_or(recipe.crown_from_q8, u32::from);
    let deg = pick(3, (0, recipe.lean_deg));
    let off = overrides.lean_vox.unwrap_or_else(|| {
        let crown_h = height * (256 - crown_from_q8.min(240)) / 256;
        ((height - crown_h / 2) * deg * 1745 / 100_000) as i32
    });
    let d16 = dir16(h(4));
    let lean = [d16[0] * off / 1000, d16[1] * off / 1000];
    let trunk_cap = i64::from(pick(5, recipe.trunk_cap).max(2)) * FIXED_ONE;

    let mut detail_spec = recipe.detail;
    if let Some(cf) = overrides.collar_flare_q8 {
        detail_spec.collar_flare_q8 = cf;
    }
    if let Some(sd) = overrides.scar_density_q8 {
        detail_spec.scar_density_q8 = sd;
    }

    let draw = ConiferDraw {
        seed: s,
        height,
        radius,
        parts,
        crown_from_q8,
        lean,
        trunk_cap,
        droop_override: overrides.droop_q8,
        detail_spec,
    };
    let (skel, tips, bark, detail) = match recipe.kind {
        ConiferKind::Whorled(spec) => build_whorled(recipe, spec, habit, draw),
        ConiferKind::Pine(spec) => build_pine(recipe, spec, habit, draw),
    };

    if habit == Habit::Uprooted {
        let plate_r = (trunk_cap / FIXED_ONE).clamp(4, 14) as u32 * 2;
        let (prefab, anchor, item, skeleton_hash) = build_uprooted_item(
            &skel,
            s,
            plate_r,
            bark,
            &tips,
            detail,
            recipe.weight,
            with_far,
        );
        let item = if !matches!(tips, Tips::None) {
            item.with_remaps(crown_remaps(recipe.leaves))
        } else {
            item
        };
        return GrownConifer {
            item,
            prefab,
            anchor,
            skeleton_hash,
        };
    }

    let skeleton_hash = skel.hash();
    let g = rasterize_with(&skel, bark, &tips, detail);
    let mut item = Item::new(Arc::new(g.prefab.clone()), g.root, recipe.weight)
        .with_footing(recipe.footing)
        .with_fill_materials(crate::wood_fill_materials(bark, &detail));
    if with_far {
        item = item.with_far(CANOPY_RULE);
    }
    if !matches!(tips, Tips::None) {
        item = item.with_remaps(crown_remaps(recipe.leaves));
    }
    GrownConifer {
        item,
        prefab: g.prefab,
        anchor: g.root,
        skeleton_hash,
    }
}

struct ConiferDraw {
    seed: u64,
    height: u32,
    radius: u32,
    parts: u32,
    crown_from_q8: u32,
    lean: [i32; 2],
    trunk_cap: i64,
    droop_override: Option<i32>,
    detail_spec: BarkDetail,
}

fn build_whorled(
    recipe: &ConiferRecipe,
    mut spec: WhorledSpec,
    habit: Habit,
    d: ConiferDraw,
) -> (
    svet_world::grow::Skeleton,
    Tips,
    MaterialId,
    svet_world::grow::WoodDetail,
) {
    if let Some(dr) = d.droop_override {
        spec.droop_q8 = dr;
    }
    let max_len = ((i64::from(d.radius) * 108 + 99) / 100).max(2);
    let max_droop = if spec.droop_q8 > 0 {
        (i64::from(spec.droop_q8) * max_len * 144 + 65_535) / 65_536
    } else {
        0
    };
    let bough_r = (spec.pipe_tip.max(FIXED_ONE) / FIXED_ONE + 1).max(2);
    let pad_drop = i64::from(spec.pad_droop_outer.max(0));
    let floor = (i64::from(recipe.footing) + max_droop + pad_drop + bough_r + 2) as u32;
    let crown_start = (d.height * d.crown_from_q8 / 256)
        .max(floor)
        .min(d.height - 6);
    let spire_h = (spec.pad_thickness_z.max(1) + 1).clamp(3, 5);
    let base_cfg = ConiferSettings {
        root: [0, 0, 0],
        height: d.height.saturating_sub(spire_h).max(16),
        crown_start,
        base_radius: d.radius,
        whorls: d.parts,
        branches_per_whorl: spec.branches_per_whorl,
        droop_q8: spec.droop_q8,
        upturn_q8: spec.upturn_q8,
        profile_exp_q8: spec.profile_exp_q8,
        leader_lean: d.lean,
        twig_pairs: spec.twig_pairs,
        trunk_cap: d.trunk_cap,
        pipe_tip: spec.pipe_tip,
    };
    let base_pads = Some(NeedlePads {
        seed: d.seed,
        radius_xy: spec.pad_radius_xy,
        thickness_z: spec.pad_thickness_z,
        droop_outer: spec.pad_droop_outer,
        roughness: spec.pad_roughness,
        palette: recipe.leaves,
    });
    let bleached = d.detail_spec.bleached_bark.unwrap_or(recipe.bark);
    let (cfg, pads, bark, detail) = transform_conifer(
        habit,
        d.seed,
        base_cfg,
        base_pads,
        recipe.bark,
        bleached,
        d.detail_spec.wood_detail(d.seed, false),
    );
    let raw = conifer::grow_conifer(d.seed, cfg);
    let skel = lop_skeleton(&raw, d.seed, habit);
    let tips = pads.map_or(Tips::None, Tips::Pads);
    (skel, tips, bark, detail)
}

fn build_pine(
    recipe: &ConiferRecipe,
    mut spec: PineSpec,
    habit: Habit,
    d: ConiferDraw,
) -> (
    svet_world::grow::Skeleton,
    Tips,
    MaterialId,
    svet_world::grow::WoodDetail,
) {
    if let Some(dr) = d.droop_override {
        spec.base_pitch_q8 = -dr;
    }
    let base_straight = u32::from(recipe.footing) + 3;
    let min_crown = base_straight + u32::from(spec.dead_stubs > 0) * 6 + 6;
    let crown_start = (d.height * d.crown_from_q8 / 256)
        .max(min_crown)
        .min(d.height.saturating_sub(8));
    let top_pad = spec.tuft_thickness_z + (d.radius / 12).max(2);
    let base_cfg = PineScaffoldSettings {
        root: [0, 0, 0],
        height: d.height.saturating_sub(top_pad).max(18),
        crown_start,
        base_radius: d.radius,
        limbs: d.parts.max(4),
        dead_stubs: spec.dead_stubs,
        trunk_crook: spec.trunk_crook,
        lean: d.lean,
        wind_bias_q8: spec.wind_bias_q8,
        base_pitch_q8: spec.base_pitch_q8,
        top_pitch_q8: spec.top_pitch_q8,
        profile_exp_q8: spec.profile_exp_q8,
        forks: spec.forks,
        fork_leader: spec.fork_leader,
        base_straight,
        trunk_cap: d.trunk_cap,
        pipe_tip: spec.pipe_tip,
    };
    let base_tufts = Some(PineTufts {
        seed: d.seed,
        radius_xy: spec.tuft_radius_xy,
        thickness_z: spec.tuft_thickness_z,
        roughness: spec.tuft_roughness,
        min_z: crown_start.saturating_sub(1) as i32,
        palette: recipe.leaves,
    });
    let bleached = d.detail_spec.bleached_bark.unwrap_or(recipe.bark);
    let (cfg, tufts, bark, detail) = transform_pine(
        habit,
        d.seed,
        base_cfg,
        base_tufts,
        recipe.bark,
        bleached,
        d.detail_spec.wood_detail(d.seed, false),
    );
    let raw = conifer::grow_pine_scaffold(d.seed, cfg);
    let skel = lop_skeleton(&raw, d.seed, habit);
    let tips = tufts.map_or(Tips::None, Tips::Tufts);
    (skel, tips, bark, detail)
}

fn conifer_detail(p: &FloraPalette, flare: u16, span: u8, scar: u8) -> BarkDetail {
    BarkDetail {
        collar_flare_q8: flare,
        collar_span: span,
        scar_material: (scar > 0).then_some(p.bark_dark),
        scar_density_q8: scar,
        sapwood: Some(p.conifer_sapwood),
        heartwood: Some(p.conifer_heartwood),
        heart_q8: 132,
        bleached_bark: Some(p.bark_pale),
    }
}

/// Norway / mountain spruce (`15–23.5 m`, whorled feathery chevron sprays).
pub fn spruce_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "spruce",
        kind: ConiferKind::Whorled(WhorledSpec {
            branches_per_whorl: (5, 7),
            droop_q8: 92,
            upturn_q8: 98,
            profile_exp_q8: 218,
            twig_pairs: 3,
            pipe_tip: FIXED_HALF,
            pad_radius_xy: 4,
            pad_thickness_z: 3,
            pad_droop_outer: 1,
            pad_roughness: 72,
        }),
        height: (150, 235),
        radius: (34, 52),
        parts: (22, 30),
        crown_from_q8: 38,
        lean_deg: 2,
        trunk_cap: (4, 6),
        footing: 6,
        weight: 4,
        leaves: p.spruce_leaves,
        bark: p.bark_dark,
        detail: conifer_detail(p, 88, 3, 0),
    }
}

/// Silvery-blue mountain spruce (`14–22 m`, fuller sweeping lower boughs).
pub fn blue_spruce_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "blue spruce",
        kind: ConiferKind::Whorled(WhorledSpec {
            branches_per_whorl: (5, 7),
            droop_q8: 84,
            upturn_q8: 108,
            profile_exp_q8: 232,
            twig_pairs: 3,
            pipe_tip: FIXED_HALF,
            pad_radius_xy: 4,
            pad_thickness_z: 3,
            pad_droop_outer: 1,
            pad_roughness: 68,
        }),
        height: (140, 220),
        radius: (32, 48),
        parts: (20, 28),
        crown_from_q8: 34,
        lean_deg: 2,
        trunk_cap: (4, 6),
        footing: 6,
        weight: 2,
        leaves: p.blue_spruce_leaves,
        bark: p.bark_gray,
        detail: conifer_detail(p, 88, 3, 0),
    }
}

/// Mature Scots / Ponderosa pine (`13–19.5 m`, sinuous red-bark trunk, 3D billowing tufts).
pub fn scots_pine_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "scots pine",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 3,
            trunk_crook: 14,
            wind_bias_q8: 0,
            base_pitch_q8: 38,
            top_pitch_q8: 134,
            profile_exp_q8: 164,
            forks: 2,
            fork_leader: true,
            pipe_tip: FIXED_HALF,
            tuft_radius_xy: 5,
            tuft_thickness_z: 6,
            tuft_roughness: 104,
        }),
        height: (130, 195),
        radius: (36, 52),
        parts: (9, 13),
        crown_from_q8: 88,
        lean_deg: 9,
        trunk_cap: (4, 6),
        footing: 12,
        weight: 3,
        leaves: p.pine_leaves,
        bark: p.bark_red,
        detail: conifer_detail(p, 112, 4, 20),
    }
}

/// Slender high-elevation lodgepole pine (`14–21 m`, tight spire crown).
pub fn lodgepole_pine_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "lodgepole pine",
        kind: ConiferKind::Whorled(WhorledSpec {
            branches_per_whorl: (4, 6),
            droop_q8: 44,
            upturn_q8: 92,
            profile_exp_q8: 268,
            twig_pairs: 2,
            pipe_tip: FIXED_HALF,
            pad_radius_xy: 3,
            pad_thickness_z: 2,
            pad_droop_outer: 1,
            pad_roughness: 64,
        }),
        height: (140, 210),
        radius: (20, 30),
        parts: (18, 24),
        crown_from_q8: 72,
        lean_deg: 4,
        trunk_cap: (3, 5),
        footing: 8,
        weight: 2,
        leaves: p.slim_pine_leaves,
        bark: p.bark,
        detail: conifer_detail(p, 84, 3, 12),
    }
}

/// Gnarled scrub / timberline pine (`7–12 m`, strong crook and wind-sculpted tufts).
pub fn scrub_pine_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "scrub pine",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 3,
            trunk_crook: 12,
            wind_bias_q8: 164,
            base_pitch_q8: 24,
            top_pitch_q8: 112,
            profile_exp_q8: 152,
            forks: 2,
            fork_leader: true,
            pipe_tip: FIXED_HALF,
            tuft_radius_xy: 4,
            tuft_thickness_z: 4,
            tuft_roughness: 96,
        }),
        height: (72, 120),
        radius: (26, 40),
        parts: (7, 11),
        crown_from_q8: 68,
        lean_deg: 16,
        trunk_cap: (3, 5),
        footing: 8,
        weight: 2,
        leaves: p.scrub_pine_leaves,
        bark: p.bark_gray,
        detail: conifer_detail(p, 96, 3, 16),
    }
}

/// Old-growth giant Ponderosa / redwood conifer (`42–57 m`, heavy crooked leaders).
pub fn giant_conifer_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "giant conifer",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 3,
            trunk_crook: 30,
            wind_bias_q8: 0,
            base_pitch_q8: 34,
            top_pitch_q8: 136,
            profile_exp_q8: 172,
            forks: 3,
            fork_leader: true,
            pipe_tip: FIXED_ONE,
            tuft_radius_xy: 10,
            tuft_thickness_z: 11,
            tuft_roughness: 112,
        }),
        height: (420, 575),
        radius: (92, 118),
        parts: (18, 22),
        crown_from_q8: 80,
        lean_deg: 7,
        trunk_cap: (11, 15),
        footing: 24,
        weight: 1,
        leaves: p.giant_conifer_leaves,
        bark: p.bark_red,
        detail: conifer_detail(p, 104, 6, 0),
    }
}

/// Canyon-rim gnarled pinyon / juniper (`5.5–9.5 m`, wide irregular low crown).
pub fn pinyon_recipe(p: &FloraPalette) -> ConiferRecipe {
    ConiferRecipe {
        name: "pinyon",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 2,
            trunk_crook: 10,
            wind_bias_q8: 96,
            base_pitch_q8: 18,
            top_pitch_q8: 96,
            profile_exp_q8: 148,
            forks: 2,
            fork_leader: true,
            pipe_tip: FIXED_HALF,
            tuft_radius_xy: 4,
            tuft_thickness_z: 4,
            tuft_roughness: 92,
        }),
        height: (56, 94),
        radius: (22, 34),
        parts: (6, 10),
        crown_from_q8: 60,
        lean_deg: 12,
        trunk_cap: (3, 4),
        footing: 6,
        weight: 3,
        leaves: p.scrub_pine_leaves,
        bark: p.bark,
        detail: conifer_detail(p, 88, 3, 12),
    }
}
