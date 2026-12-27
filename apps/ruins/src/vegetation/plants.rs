//! Deterministic prefab builders for the canyon's flora (`TREES`, `RIPARIAN`, `SCRUB`):
//! canyon-rim Colorado pinyon pines and twisted junipers migrated onto `apps/flora` with
//! `Natural`/`Windswept`/`Ancient`/`DeadSnag`/`StormBroken` habits (ADR-0141, Plan 0199),
//! plus lakeside reed/rush clumps, multi-stemmed willow/tamarisk shrubs, spiky agave/yucca
//! rosettes and desert sagebrush cushions. Pure integer and fixed-point math throughout.

use std::sync::Arc;

use flora::broadleaf::{BroadleafOverrides, BroadleafRecipe, grow_broadleaf};
use flora::conifer::{ConiferKind, ConiferOverrides, ConiferRecipe, PineSpec, grow_conifer_recipe};
use flora::{BarkDetail, Habit, dir16};
use svet_world::fixed::{FIXED_HALF, FIXED_ONE};
use svet_world::grow::{
    Ellipsoid, Envelope, GrowSettings, Pipe, TipBlobs, Union, colonize, rasterize,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use super::{FAR_RULE, TREE_FOOTING};
use crate::Rows;

const PINYON_SALT: u64 = 0x5E6E_0100_0000_0001;
const JUNIPER_SALT: u64 = 0x5E6E_0200_0000_0001;
const REED_SALT: u64 = 0x5E6E_0300_0000_0001;
const WILLOW_SALT: u64 = 0x5E6E_0400_0000_0001;
const AGAVE_SALT: u64 = 0x5E6E_0500_0000_0001;
const SAGE_SALT: u64 = 0x5E6E_0600_0000_0001;

const PINYON_HABITS: [Habit; 4] = [
    Habit::Natural,
    Habit::Windswept,
    Habit::Ancient,
    Habit::DeadSnag,
];

const JUNIPER_HABITS: [Habit; 4] = [
    Habit::Natural,
    Habit::Windswept,
    Habit::Ancient,
    Habit::StormBroken,
];

/// The lowest local z a voxel of `p` lies at.
pub(super) fn lowest(p: &Prefab) -> i32 {
    flora::lowest_z(p)
}

/// Wraps a low riparian/scrub prefab into a footing [`Item`] anchored one voxel below its
/// lowest voxel on `[ax, ay]`, pre-warming footing and far-copy caches.
fn low_footing_item(prefab: Prefab, ax: i32, ay: i32, weight: u16, footing: u8) -> Item {
    let z = lowest(&prefab) - 1;
    let item = Item::new(Arc::new(prefab), [ax, ay, z], weight)
        .with_footing(footing)
        .with_far(FAR_RULE);
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

fn prewarm_tree(mut item: Item, weight: u16) -> Item {
    item.weight = weight;
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

/// Grows one canyon-rim Colorado pinyon pine variant (`30–65` voxels tall) via `apps/flora`
/// across `Natural`, `Windswept`, `Ancient` and `DeadSnag` habits (with open snapped wood ends
/// exposing `rows.sapwood`/`rows.heartwood`).
pub(super) fn grow_pinyon(seed: u64, variant: usize, rows: &Rows) -> Item {
    let habit = PINYON_HABITS[variant % PINYON_HABITS.len()];
    let s = mix64(seed ^ PINYON_SALT ^ variant as u64);
    let recipe = ConiferRecipe {
        name: "canyon pinyon",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 1,
            trunk_crook: 6,
            wind_bias_q8: 168,
            base_pitch_q8: 44,
            top_pitch_q8: 136,
            profile_exp_q8: 120,
            forks: 1,
            fork_leader: true,
            pipe_tip: FIXED_HALF,
            tuft_radius_xy: 3,
            tuft_thickness_z: 3,
            tuft_roughness: 92,
        }),
        height: (44, 54),
        radius: (15, 19),
        parts: (5, 7),
        crown_from_q8: 92,
        lean_deg: 16,
        trunk_cap: (2, 3),
        footing: TREE_FOOTING,
        weight: 3,
        leaves: [rows.pine, rows.pine, rows.pine],
        bark: rows.bark,
        detail: BarkDetail {
            collar_flare_q8: 96,
            collar_span: 3,
            scar_material: None,
            scar_density_q8: 0,
            sapwood: Some(rows.sapwood),
            heartwood: Some(rows.heartwood),
            heart_q8: 132,
            bleached_bark: Some(rows.bark),
        },
    };
    let (h, r, l) = match habit {
        Habit::Natural => (46, 17, 10),
        Habit::Windswept => (48, 17, 12),
        Habit::Ancient => (50, 16, 10),
        Habit::DeadSnag => (58, 16, 10),
        _ => (46, 17, 10),
    };
    let ov = ConiferOverrides {
        height: Some(h),
        radius: Some(r),
        crown_start_q8: Some(96),
        whorls: Some(5 + (variant as u32 % 3)),
        lean_vox: Some(l),
        ..ConiferOverrides::default()
    };
    let grown = grow_conifer_recipe(&recipe, s, habit, ov);
    prewarm_tree(grown.item, if habit == Habit::DeadSnag { 2 } else { 3 })
}

/// Grows one twisted canyon juniper variant (`30–56` voxels tall) via `apps/flora`'s
/// multi-leader broadleaf scaffold (`grow::scaffold` + `Tips::Plates`) across `Natural`,
/// `Windswept`, `Ancient` and `StormBroken` habits.
pub(super) fn grow_juniper(seed: u64, variant: usize, rows: &Rows) -> Item {
    let habit = JUNIPER_HABITS[variant % JUNIPER_HABITS.len()];
    let s = mix64(seed ^ JUNIPER_SALT ^ variant as u64);
    let recipe = BroadleafRecipe {
        name: "canyon juniper",
        height: (36, 46),
        radius: (13, 17),
        split_from_q8: 108,
        leaders: (3, 4),
        boughs_per_leader: 2,
        fork_depth: 2,
        lift_q8: 36,
        plate_flat_q8: 172,
        lean_deg: 14,
        trunk_cap: (2, 3),
        plate_radius_xy: 3,
        plate_thickness_z: 2,
        plate_roughness: 76,
        roots: None,
        root_spokes: 4,
        root_crest: 2,
        root_shoulder: 1,
        footing: TREE_FOOTING,
        weight: 2,
        leaves: [rows.foliage, rows.foliage, rows.foliage],
        bark: rows.bark,
        detail: BarkDetail {
            collar_flare_q8: 92,
            collar_span: 3,
            scar_material: None,
            scar_density_q8: 0,
            sapwood: Some(rows.sapwood),
            heartwood: Some(rows.heartwood),
            heart_q8: 132,
            bleached_bark: Some(rows.bark),
        },
    };
    let (h, r, l) = match habit {
        Habit::Natural => (38, 14, 6),
        Habit::Windswept => (40, 14, 8),
        Habit::Ancient => (42, 13, 7),
        Habit::StormBroken => (44, 14, 7),
        _ => (38, 14, 6),
    };
    let ov = BroadleafOverrides {
        height: Some(h),
        radius: Some(r),
        crown_start_q8: Some(112),
        leaders: Some(3 + (variant as u8 % 2)),
        lean_vox: Some(l),
        ..BroadleafOverrides::default()
    };
    let grown = grow_broadleaf(&recipe, s, habit, ov);
    prewarm_tree(grown.item, 2)
}

/// Builds a multi-stalk lakeside reed / cattail rush clump (`12-22` voxels tall) in pure integer
/// math: arching `reed` stalks, short `foliage` basal blades and `flower` seed plumes on tall tips.
pub(super) fn build_reed_clump(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ REED_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let max_h = (14 + (variant as i32 * 2) + pick(0, 0, 2)).clamp(12, 22);
    let stalks = pick(1, 14, 18);
    let half_w = 5i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = max_h as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            let i = x as usize + dim_xy * (y as usize + dim_xy * z as usize);
            cells[i] = Some(m);
        }
    };

    let blades = pick(2, 9, 13);
    for b in 0..blades {
        let a = dir16(h(10 + b));
        let r0 = pick(20 + b, 1, 2);
        let bh = pick(30 + b, 4, 7);
        let bx0 = half_w + a[0] * r0 / 1000;
        let by0 = half_w + a[1] * r0 / 1000;
        for z in 0..bh {
            let bend = z * 2 / bh.max(1);
            put(
                bx0 + a[0] * bend / 1000,
                by0 + a[1] * bend / 1000,
                z,
                rows.foliage,
            );
        }
    }

    for i in 0..stalks {
        let a = dir16((i as u64) * 16 / (stalks as u64) + (h(40 + i) & 3));
        let base_r = if i < 4 {
            pick(50 + i, 0, 1)
        } else {
            pick(50 + i, 1, 2)
        };
        let sh = if i == 0 {
            max_h
        } else {
            pick(60 + i, (max_h - 6).max(8), max_h)
        };
        let lean = pick(70 + i, 1, 3);
        let sx0 = half_w + a[0] * base_r / 1000;
        let sy0 = half_w + a[1] * base_r / 1000;
        let has_plume = i < 6 && sh >= max_h - 3;
        for z in 0..sh {
            let shift = lean * z * z / (sh * sh).max(1);
            let x = sx0 + a[0] * shift / 1000;
            let y = sy0 + a[1] * shift / 1000;
            let m = if has_plume && z >= sh - 2 {
                rows.flower
            } else {
                rows.reed
            };
            put(x, y, z, m);
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    low_footing_item(prefab, half_w, half_w, 3, 2)
}

/// Grows one bushy multi-stemmed lakeside desert-willow / tamarisk shrub (`16-28` voxels tall).
pub(super) fn grow_riparian_shrub(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ WILLOW_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let target_top = 15 + (variant as i32 * 3) + pick(0, 0, 2);
    let from = 6;
    let radius = pick(2, 10, 14);
    let lobe_count = 4 + (variant % 2);
    let mut lobes: Vec<Box<dyn Envelope>> = Vec::with_capacity(lobe_count + 1);
    for i in 0..lobe_count {
        let a = dir16((i as u64) * 16 / (lobe_count as u64) + (h(10 + i as i32) & 3));
        let ring = radius * pick(20 + i as i32, 35, 65) / 100;
        let rz = pick(50 + i as i32, 4, 6);
        let cz = pick(
            30 + i as i32,
            from + rz - 1,
            (target_top - 3).max(from + rz),
        );
        let rxy = (radius * pick(40 + i as i32, 46, 62) / 100).clamp(5, 8) as u32;
        lobes.push(Box::new(Ellipsoid {
            center: [a[0] * ring / 1000, a[1] * ring / 1000, cz],
            radii: [rxy, rxy, rz as u32],
        }));
    }
    lobes.push(Box::new(Ellipsoid {
        center: [0, 0, (from + target_top) / 2],
        radii: [
            (radius * 58 / 100).clamp(5, 8) as u32,
            (radius * 58 / 100).clamp(5, 8) as u32,
            5,
        ],
    }));
    let env = Union(lobes);
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 240,
            influence: 8,
            kill: 2,
            step: 3 * FIXED_HALF,
            rounds: 110,
            tropism: [0, 0, i64::from(pick(5, -80, 20)) * FIXED_ONE / 1024],
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(FIXED_ONE);
    let tips = TipBlobs {
        seed: s,
        radii: [3, 3, 2],
        roughness: 54,
        material: rows.foliage,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    low_footing_item(g.prefab, g.root[0], g.root[1], 3, 3)
}

/// Builds a spiky integer-line desert agave / yucca rosette (`7-16` voxels tall).
pub(super) fn build_agave(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ AGAVE_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let has_stalk = variant != 1;
    let stalk_h = if has_stalk {
        13 + (variant as i32) + pick(0, 0, 1)
    } else {
        8 + pick(0, 0, 2)
    };
    let half_w = 7i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = stalk_h.clamp(7, 16) as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            let i = x as usize + dim_xy * (y as usize + dim_xy * z as usize);
            cells[i] = Some(m);
        }
    };

    let blade_mat = if variant == 0 {
        rows.reed
    } else {
        rows.foliage
    };
    let tip_mat = if variant == 0 {
        rows.foliage
    } else {
        rows.reed
    };

    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx * dx + dy * dy <= 1 {
                put(half_w + dx, half_w + dy, 0, blade_mat);
                put(half_w + dx, half_w + dy, 1, blade_mat);
            }
        }
    }

    for (ring, (count, len_lo, len_hi, lift_lo, lift_hi)) in
        [(8, 5, 7, 3, 5), (6, 4, 6, 5, 7)].into_iter().enumerate()
    {
        for i in 0..count {
            let ang = ((i as u64) * 16 / (count as u64) + (ring as u64) * 2 + (h(10 + i) & 1)) % 16;
            let a = dir16(ang);
            let len = pick(20 + ring as i32 * 16 + i, len_lo, len_hi);
            let lift = pick(40 + ring as i32 * 16 + i, lift_lo, lift_hi);
            for step in 1..=len {
                let x = half_w + (a[0] * step + 500 * a[0].signum()) / 1000;
                let y = half_w + (a[1] * step + 500 * a[1].signum()) / 1000;
                let z = (2 + (lift - 1) * step / len).min(dim_z as i32 - 1);
                let m = if step == len { tip_mat } else { blade_mat };
                put(x, y, z, m);
            }
        }
    }

    if has_stalk {
        let top = dim_z as i32;
        for z in 0..top {
            let m = if z >= top - 3 { rows.flower } else { rows.reed };
            put(half_w, half_w, z, m);
        }
        for &[dx, dy, dz] in &[[1, 0, -2], [-1, 0, -2], [0, 1, -3], [0, -1, -3]] {
            put(half_w + dx, half_w + dy, top + dz, rows.flower);
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    low_footing_item(prefab, half_w, half_w, 2, 2)
}

/// Grows one compact desert sagebrush cushion (`7-12` voxels tall).
pub(super) fn grow_sagebrush(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ SAGE_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let rx = pick(0, 5, 7) as u32;
    let ry = pick(1, 5, 7) as u32;
    let rz = pick(2, 2, 3) as u32;
    let cz = pick(3, 5, 6);
    let env = Ellipsoid {
        center: [pick(4, -1, 1), pick(5, -1, 1), cz],
        radii: [rx, ry, rz],
    };
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 130,
            influence: 6,
            kill: 2,
            step: FIXED_ONE,
            rounds: 70,
            tropism: [0, 0, -FIXED_ONE / 12],
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(FIXED_ONE);
    let leaf = if variant == 1 { rows.pine } else { rows.moss };
    let tips = TipBlobs {
        seed: s,
        radii: [2, 2, 2],
        roughness: 50,
        material: leaf,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    low_footing_item(g.prefab, g.root[0], g.root[1], 2, 2)
}

/// Builds a canyon shoreline or mossy erratic boulder (`.resting()`, Plan 0200 Phase 2).
pub(super) fn build_canyon_boulder(seed: u64, variant: usize, moss_cap: bool, rows: &Rows) -> Item {
    use flora::rocks::{RockKind, RockOverrides, RockRows, grow_rock};
    let kind = if moss_cap {
        RockKind::ErraticBoulder
    } else {
        RockKind::ShoreBoulder
    };
    let grown = grow_rock(
        kind,
        seed ^ 0x5E6E_0800_0000_0001,
        variant,
        RockRows {
            primary: rows.stain,
            band: rows.stain,
            moss: rows.moss,
        },
        RockOverrides {
            radius: Some(7 + (variant as u32 % 3) * 2),
            moss_cap,
            ..Default::default()
        },
    );
    let anchor = [grown.anchor[0], grown.anchor[1], lowest(&grown.prefab) - 1];
    let item = Item::new(Arc::new(grown.prefab), anchor, 2)
        .resting()
        .with_far(FAR_RULE)
        .with_footing(4);
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

/// Builds a resting bleached canyon-lake / wash driftwood log (Plan 0200 Phase 2).
pub(super) fn build_wash_driftwood(seed: u64, variant: usize, rows: &Rows) -> Item {
    use flora::driftwood::{DriftwoodKind, DriftwoodOverrides, DriftwoodRows, grow_driftwood};
    let kind = if variant.is_multiple_of(2) {
        DriftwoodKind::BleachedLog
    } else {
        DriftwoodKind::RootButt
    };
    let grown = grow_driftwood(
        kind,
        seed ^ 0x5E6E_0900_0000_0001,
        variant,
        DriftwoodRows {
            outer: rows.sapwood,
            inner: rows.heartwood,
        },
        DriftwoodOverrides {
            length: Some(20 + (variant as u32 % 2) * 8),
            ..Default::default()
        },
    );
    let anchor = [grown.anchor[0], grown.anchor[1], lowest(&grown.prefab) - 1];
    let item = Item::new(Arc::new(grown.prefab), anchor, 2)
        .resting()
        .with_far(FAR_RULE)
        .with_footing(4);
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

/// Builds a shaded canyon damp-pocket woodland fern rosette via `apps/flora` (Plan 0200 Phase 2).
pub(super) fn build_fern_pocket(seed: u64, variant: usize, rows: &Rows) -> Item {
    use flora::undergrowth::{
        UndergrowthKind, UndergrowthOverrides, UndergrowthRows, grow_undergrowth,
    };
    let grown = grow_undergrowth(
        UndergrowthKind::WoodlandFern,
        seed ^ 0x5E6E_0A00_0000_0001,
        variant,
        UndergrowthRows {
            bark: rows.bark,
            bush_leaves: [rows.foliage; 3],
            fern_stem: rows.bark,
            fern_frond: rows.foliage,
            tussock_blade: rows.reed,
            tussock_plume: rows.flower,
            cushion_foliage: rows.moss,
            cushion_bloom: rows.flower,
        },
        UndergrowthOverrides::default(),
    );
    low_footing_item(grown.prefab, grown.anchor[0], grown.anchor[1], 3, 2)
}

/// Builds the 6th scatter layer (`SHORE_ROCKS`): lake/wash shore boulders & bleached driftwood
/// (mix 0) and shaded damp canyon mossy boulders & pinnate fern pockets (mix 1).
pub(super) fn build_shore_rocks_layer(seed: u64, rows: &Rows) -> svet_world::plant::Layer {
    let mut shore_rocks = Vec::with_capacity(super::SHORE_ROCK_VARIANTS);
    for v in 0..2 {
        shore_rocks.push(build_canyon_boulder(seed, v, false, rows));
    }
    for v in 0..2 {
        shore_rocks.push(build_wash_driftwood(seed, v, rows));
    }
    for v in 0..2 {
        shore_rocks.push(build_canyon_boulder(seed, v + 2, true, rows));
    }
    for v in 0..2 {
        shore_rocks.push(build_fern_pocket(seed, v, rows));
    }
    svet_world::plant::Layer {
        cell_log2: 5,
        radius: 34,
        cross: vec![
            (super::TREES, 26),
            (super::RIPARIAN, 16),
            (super::SCRUB, 16),
        ],
        items: shore_rocks,
        mixes: vec![vec![3, 3, 2, 2, 0, 0, 0, 0], vec![0, 0, 0, 0, 2, 2, 4, 4]],
    }
}
