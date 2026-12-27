//! Catalog presets and specimen growth entry points (`CATALOG`, `grow_specimen`,
//! `grow_specimen_stage`; ADR-0141, Plan 0199).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`).

use svet_world::Prefab;
use svet_world::plant::Item;
use svet_world::prefab::Rot;

use super::{SpecimenKind, SpecimenParams, SpecimenPreset, SpecimenResult, SpecimenStats};
use crate::FloraPalette;
use crate::broadleaf::{
    BroadleafOverrides, beech_recipe, birch_recipe, giant_oak_recipe, grow_broadleaf,
    grow_broadleaf_near, oak_recipe, poplar_recipe, willow_recipe,
};
use crate::conifer::{
    ConiferOverrides, blue_spruce_recipe, giant_conifer_recipe, grow_conifer_recipe,
    grow_conifer_recipe_near, lodgepole_pine_recipe, pinyon_recipe, scots_pine_recipe,
    scrub_pine_recipe, spruce_recipe,
};
use crate::coral::{CoralKind, CoralRows, grow_coral};
use crate::habit::Habit;
use crate::palm::{
    PalmOverrides, PalmRows, grow_coconut_palm, grow_coconut_palm_near, grow_littoral_scrub,
};

/// Complete catalog of inspectable flora and reef specimens.
pub const CATALOG: [SpecimenPreset; 19] = [
    SpecimenPreset {
        id: "oak",
        label: "Oak",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "OAK",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 170,
            radius: 58,
            crown_start: 72,
            leaders_or_whorls: 4,
            lean: 8,
            droop: 56,
            flare: 4,
            collar_flare: 112,
            scar_density: 16,
        },
    },
    SpecimenPreset {
        id: "beech",
        label: "Beech",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "BEECH",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 180,
            radius: 48,
            crown_start: 88,
            leaders_or_whorls: 4,
            lean: 6,
            droop: 68,
            flare: 3,
            collar_flare: 104,
            scar_density: 14,
        },
    },
    SpecimenPreset {
        id: "birch",
        label: "Birch",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "BIRCH",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 165,
            radius: 34,
            crown_start: 96,
            leaders_or_whorls: 3,
            lean: 8,
            droop: 108,
            flare: 2,
            collar_flare: 88,
            scar_density: 34,
        },
    },
    SpecimenPreset {
        id: "willow",
        label: "Willow",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "WILLOW",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 150,
            radius: 50,
            crown_start: 68,
            leaders_or_whorls: 4,
            lean: 8,
            droop: -116,
            flare: 3,
            collar_flare: 96,
            scar_density: 16,
        },
    },
    SpecimenPreset {
        id: "poplar",
        label: "Poplar",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "POPLAR",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 180,
            radius: 18,
            crown_start: 60,
            leaders_or_whorls: 3,
            lean: 4,
            droop: 168,
            flare: 2,
            collar_flare: 84,
            scar_density: 20,
        },
    },
    SpecimenPreset {
        id: "giant-oak",
        label: "Giant Oak",
        kind: SpecimenKind::Broadleaf,
        plinth_tag: "GIANT OAK",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 410,
            radius: 112,
            crown_start: 80,
            leaders_or_whorls: 5,
            lean: 10,
            droop: 64,
            flare: 5,
            collar_flare: 112,
            scar_density: 12,
        },
    },
    SpecimenPreset {
        id: "spruce",
        label: "Spruce",
        kind: SpecimenKind::Conifer,
        plinth_tag: "SPRUCE",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 190,
            radius: 42,
            crown_start: 38,
            leaders_or_whorls: 24,
            lean: 3,
            droop: 92,
            flare: 2,
            collar_flare: 88,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "blue-spruce",
        label: "Blue Spruce",
        kind: SpecimenKind::Conifer,
        plinth_tag: "BLUE SPR",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 180,
            radius: 40,
            crown_start: 34,
            leaders_or_whorls: 22,
            lean: 3,
            droop: 84,
            flare: 2,
            collar_flare: 88,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "scots-pine",
        label: "Scots Pine",
        kind: SpecimenKind::Conifer,
        plinth_tag: "SCOTS PN",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 165,
            radius: 44,
            crown_start: 88,
            leaders_or_whorls: 11,
            lean: 10,
            droop: -38,
            flare: 2,
            collar_flare: 112,
            scar_density: 20,
        },
    },
    SpecimenPreset {
        id: "lodgepole-pine",
        label: "Lodgepole Pine",
        kind: SpecimenKind::Conifer,
        plinth_tag: "LODGEPOLE",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 175,
            radius: 24,
            crown_start: 72,
            leaders_or_whorls: 20,
            lean: 4,
            droop: 44,
            flare: 1,
            collar_flare: 84,
            scar_density: 12,
        },
    },
    SpecimenPreset {
        id: "scrub-pine",
        label: "Scrub Pine",
        kind: SpecimenKind::Conifer,
        plinth_tag: "SCRUB PN",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 96,
            radius: 34,
            crown_start: 68,
            leaders_or_whorls: 9,
            lean: 16,
            droop: -24,
            flare: 2,
            collar_flare: 96,
            scar_density: 16,
        },
    },
    SpecimenPreset {
        id: "giant-conifer",
        label: "Giant Conifer",
        kind: SpecimenKind::Conifer,
        plinth_tag: "GIANT CON",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 460,
            radius: 102,
            crown_start: 80,
            leaders_or_whorls: 18,
            lean: 14,
            droop: -34,
            flare: 3,
            collar_flare: 104,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "pinyon",
        label: "Pinyon",
        kind: SpecimenKind::Conifer,
        plinth_tag: "PINYON",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 76,
            radius: 28,
            crown_start: 60,
            leaders_or_whorls: 8,
            lean: 10,
            droop: -18,
            flare: 2,
            collar_flare: 88,
            scar_density: 12,
        },
    },
    SpecimenPreset {
        id: "coconut-palm",
        label: "Coconut Palm",
        kind: SpecimenKind::Palm,
        plinth_tag: "PALM",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 220,
            radius: 48,
            crown_start: 200,
            leaders_or_whorls: 18,
            lean: 56,
            droop: 0,
            flare: 2,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "littoral-scrub",
        label: "Littoral Scrub",
        kind: SpecimenKind::Palm,
        plinth_tag: "SCRUB",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 24,
            radius: 22,
            crown_start: 16,
            leaders_or_whorls: 7,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "table-coral",
        label: "Table Coral",
        kind: SpecimenKind::Coral,
        plinth_tag: "TABLE COR",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 12,
            radius: 10,
            crown_start: 32,
            leaders_or_whorls: 3,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "staghorn-coral",
        label: "Staghorn Coral",
        kind: SpecimenKind::Coral,
        plinth_tag: "STAGHORN",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 20,
            radius: 9,
            crown_start: 24,
            leaders_or_whorls: 8,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "brain-coral",
        label: "Brain Coral",
        kind: SpecimenKind::Coral,
        plinth_tag: "BRAIN COR",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 12,
            radius: 7,
            crown_start: 16,
            leaders_or_whorls: 1,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "barrel-sponge",
        label: "Barrel Sponge",
        kind: SpecimenKind::Coral,
        plinth_tag: "SPONGE",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 12,
            radius: 6,
            crown_start: 16,
            leaders_or_whorls: 1,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
];

/// Finds a catalog preset by wire `id`.
pub fn preset_by_id(id: &str) -> Option<&'static SpecimenPreset> {
    CATALOG.iter().find(|p| p.id == id)
}

fn measure_item(item: &Item, prefab: &Prefab, skeleton_hash: u64) -> SpecimenStats {
    let mut bytes = prefab.bytes();
    for lvl in 1..=3 {
        if let Some(c) = item.far_copy(lvl, Rot::IDENTITY) {
            bytes += c.cells.bytes();
        }
    }
    SpecimenStats {
        voxels: prefab.written_count() as u64,
        bricks: prefab.brick_counts().1,
        bytes,
        skeleton_hash,
    }
}

/// Grows catalog specimen `preset_id` under `params` and `palette`, including L1..L3 far copies.
pub fn grow_specimen(
    preset_id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
) -> Option<SpecimenResult> {
    grow_specimen_opts(preset_id, params, palette, true)
}

/// Like [`grow_specimen`] but skips L1..L3 far-copy mips for sub-30 ms live `stage` plinth
/// restamping in `Tab::Specimens` (produces identical near [`Prefab::id`]).
pub fn grow_specimen_stage(
    preset_id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
) -> Option<SpecimenResult> {
    grow_specimen_opts(preset_id, params, palette, false)
}

fn grow_specimen_opts(
    preset_id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> Option<SpecimenResult> {
    let preset = preset_by_id(preset_id)?;
    let (item, prefab, anchor, skel_hash) = match preset.kind {
        SpecimenKind::Broadleaf => grow_broadleaf_preset(preset.id, params, palette, with_far),
        SpecimenKind::Conifer => grow_conifer_preset(preset.id, params, palette, with_far),
        SpecimenKind::Palm => grow_palm_preset(preset.id, params, palette, with_far),
        SpecimenKind::Coral => grow_coral_preset(preset.id, params, palette),
    };
    let stats = measure_item(&item, &prefab, skel_hash);
    Some(SpecimenResult {
        item,
        prefab,
        anchor,
        stats,
    })
}

fn grow_broadleaf_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let recipe = match id {
        "oak" => oak_recipe(palette),
        "beech" => beech_recipe(palette),
        "birch" => birch_recipe(palette),
        "willow" => willow_recipe(palette),
        "poplar" => poplar_recipe(palette),
        _ => giant_oak_recipe(palette),
    };
    let ov = BroadleafOverrides {
        height: Some(params.height.max(20) as u32),
        radius: Some(params.radius.max(6) as u32),
        crown_start_q8: Some(params.crown_start.clamp(16, 200) as u8),
        leaders: Some(params.leaders_or_whorls.clamp(1, 6) as u8),
        lean_vox: Some(params.lean.clamp(0, 120)),
        lift_q8: Some(params.droop.clamp(-180, 180) as i16),
        flare: Some(params.flare.clamp(0, 8) as u8),
        collar_flare_q8: Some(params.collar_flare.clamp(0, 192) as u16),
        scar_density_q8: Some(params.scar_density.clamp(0, 64) as u8),
    };
    let g = if with_far {
        grow_broadleaf(&recipe, params.seed, params.habit, ov)
    } else {
        grow_broadleaf_near(&recipe, params.seed, params.habit, ov)
    };
    (g.item, g.prefab, g.anchor, g.skeleton_hash)
}

fn grow_conifer_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let recipe = match id {
        "spruce" => spruce_recipe(palette),
        "blue-spruce" => blue_spruce_recipe(palette),
        "scots-pine" => scots_pine_recipe(palette),
        "lodgepole-pine" => lodgepole_pine_recipe(palette),
        "scrub-pine" => scrub_pine_recipe(palette),
        "giant-conifer" => giant_conifer_recipe(palette),
        _ => pinyon_recipe(palette),
    };
    let ov = ConiferOverrides {
        height: Some(params.height.max(24) as u32),
        radius: Some(params.radius.max(8) as u32),
        crown_start_q8: Some(params.crown_start.clamp(16, 200) as u8),
        whorls: Some(params.leaders_or_whorls.clamp(3, 32) as u32),
        lean_vox: Some(params.lean.clamp(0, 120)),
        droop_q8: Some(params.droop.clamp(-180, 180)),
        collar_flare_q8: Some(params.collar_flare.clamp(0, 192) as u16),
        scar_density_q8: Some(params.scar_density.clamp(0, 64) as u8),
    };
    let g = if with_far {
        grow_conifer_recipe(&recipe, params.seed, params.habit, ov)
    } else {
        grow_conifer_recipe_near(&recipe, params.seed, params.habit, ov)
    };
    (g.item, g.prefab, g.anchor, g.skeleton_hash)
}

fn grow_palm_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let rows = PalmRows {
        palm_bark: palette.palm_bark,
        bleached_bark: palette.bark_pale,
        frond_sun: palette.frond_sun,
        frond_shade: palette.frond_shade,
        dry_frond: palette.dry_frond,
        scrub: palette.coastal_scrub,
    };
    let g = if id == "littoral-scrub" {
        grow_littoral_scrub(params.seed, (params.seed as usize) % 6, rows)
    } else {
        let ov = PalmOverrides {
            height: Some(params.height.clamp(48, 300) as u32),
            radius: Some(params.radius.clamp(16, 72) as u32),
            lean_vox: Some(params.lean.clamp(0, 140)),
            droop_q8: Some(params.droop.clamp(-120, 160)),
            flare: Some(params.flare.clamp(0, 6) as u8),
        };
        if with_far {
            grow_coconut_palm(params.seed, 0, params.habit, rows, ov)
        } else {
            grow_coconut_palm_near(params.seed, 0, params.habit, rows, ov)
        }
    };
    (g.item, g.prefab, g.anchor, g.spec_hash)
}

fn grow_coral_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
) -> (Item, Prefab, [i32; 3], u64) {
    let rows = CoralRows {
        limestone: palette.limestone,
        coral: palette.coral,
    };
    let (kind, rad) = match id {
        "table-coral" => (CoralKind::Table, Some(params.radius.clamp(6, 12) as u32)),
        "staghorn-coral" => (CoralKind::Staghorn, Some(params.radius.clamp(5, 11) as u32)),
        "brain-coral" => (CoralKind::Brain, None),
        _ => (CoralKind::BarrelSponge, None),
    };
    let g = grow_coral(kind, params.seed, 0, rows, rad);
    (g.item, g.prefab, g.anchor, g.spec_hash)
}
