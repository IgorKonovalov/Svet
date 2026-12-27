//! Catalog presets and specimen growth entry points (`CATALOG`, `grow_specimen`,
//! `grow_specimen_stage`; ADR-0141, Plan 0199, Plan 0200).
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
use crate::driftwood::{
    DriftwoodKind, DriftwoodOverrides, DriftwoodRows, grow_driftwood, grow_driftwood_near,
};
use crate::fungi::{FungusForm, FungusOverrides, FungusRows, grow_fungus, grow_fungus_near};
use crate::habit::Habit;
use crate::palm::{
    PalmOverrides, PalmRows, grow_coconut_palm, grow_coconut_palm_near, grow_littoral_scrub,
};
use crate::rocks::{RockKind, RockOverrides, RockRows, grow_rock, grow_rock_near};
use crate::undergrowth::{
    UndergrowthKind, UndergrowthOverrides, UndergrowthRows, grow_undergrowth, grow_undergrowth_near,
};

/// Complete catalog of inspectable flora, undergrowth, rock, driftwood and fungal specimens.
pub const CATALOG: [SpecimenPreset; 35] = [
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
    // Plan 0200: 4-tier `10 cm` undergrowth.
    SpecimenPreset {
        id: "woody-bush",
        label: "Woody Bush",
        kind: SpecimenKind::Undergrowth,
        plinth_tag: "BUSH",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 15,
            radius: 12,
            crown_start: 32,
            leaders_or_whorls: 5,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "woodland-fern",
        label: "Woodland Fern",
        kind: SpecimenKind::Undergrowth,
        plinth_tag: "FERN",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 8,
            radius: 12,
            crown_start: 16,
            leaders_or_whorls: 10,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "sedge-tussock",
        label: "Sedge Tussock",
        kind: SpecimenKind::Undergrowth,
        plinth_tag: "TUSSOCK",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 10,
            radius: 9,
            crown_start: 16,
            leaders_or_whorls: 36,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "alpine-cushion",
        label: "Alpine Cushion",
        kind: SpecimenKind::Undergrowth,
        plinth_tag: "CUSHION",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 6,
            radius: 10,
            crown_start: 16,
            leaders_or_whorls: 4,
            lean: 2,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    // Plan 0200: Boulders, outcrops and damped-bedding scree.
    SpecimenPreset {
        id: "erratic-boulder",
        label: "Erratic Boulder",
        kind: SpecimenKind::Rock,
        plinth_tag: "ERRATIC",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 16,
            radius: 11,
            crown_start: 16,
            leaders_or_whorls: 6,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "mossy-boulder",
        label: "Mossy Boulder",
        kind: SpecimenKind::Rock,
        plinth_tag: "MOSS ROCK",
        defaults: SpecimenParams {
            seed: 2,
            habit: Habit::Natural,
            height: 16,
            radius: 11,
            crown_start: 16,
            leaders_or_whorls: 6,
            lean: 0,
            droop: 0,
            flare: 1,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "stratified-outcrop",
        label: "Stratified Outcrop",
        kind: SpecimenKind::Rock,
        plinth_tag: "OUTCROP",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 18,
            radius: 14,
            crown_start: 16,
            leaders_or_whorls: 3,
            lean: 0,
            droop: 0,
            flare: 1,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "talus-scree",
        label: "Talus Scree",
        kind: SpecimenKind::Rock,
        plinth_tag: "SCREE",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 10,
            radius: 12,
            crown_start: 16,
            leaders_or_whorls: 4,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "shore-boulder",
        label: "Shore Boulder",
        kind: SpecimenKind::Rock,
        plinth_tag: "COBBLE",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 10,
            radius: 10,
            crown_start: 16,
            leaders_or_whorls: 1,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    // Plan 0200: Shoreline driftwood.
    SpecimenPreset {
        id: "driftwood-log",
        label: "Driftwood Log",
        kind: SpecimenKind::Driftwood,
        plinth_tag: "DRIFT LOG",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 36,
            radius: 3,
            crown_start: 16,
            leaders_or_whorls: 2,
            lean: 5,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "driftwood-root",
        label: "Driftwood Root",
        kind: SpecimenKind::Driftwood,
        plinth_tag: "ROOT BUTT",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 24,
            radius: 4,
            crown_start: 16,
            leaders_or_whorls: 4,
            lean: 3,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    // Plan 0200: Woodland & landmark giant fungi.
    SpecimenPreset {
        id: "toadstool",
        label: "Woodland Toadstool",
        kind: SpecimenKind::Fungus,
        plinth_tag: "TOADSTOOL",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 14,
            radius: 7,
            crown_start: 16,
            leaders_or_whorls: 3,
            lean: 2,
            droop: 0,
            flare: 1,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "shelf-bracket",
        label: "Shelf Bracket",
        kind: SpecimenKind::Fungus,
        plinth_tag: "BRACKET",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 14,
            radius: 8,
            crown_start: 16,
            leaders_or_whorls: 5,
            lean: 0,
            droop: 0,
            flare: 0,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "coral-club",
        label: "Coral Club",
        kind: SpecimenKind::Fungus,
        plinth_tag: "CORAL CL",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 14,
            radius: 9,
            crown_start: 16,
            leaders_or_whorls: 4,
            lean: 0,
            droop: 0,
            flare: 1,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "goblet-cup",
        label: "Goblet Cup",
        kind: SpecimenKind::Fungus,
        plinth_tag: "ELF CUP",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 11,
            radius: 7,
            crown_start: 16,
            leaders_or_whorls: 1,
            lean: 0,
            droop: 0,
            flare: 1,
            collar_flare: 0,
            scar_density: 0,
        },
    },
    SpecimenPreset {
        id: "giant-mushroom",
        label: "Giant Mushroom",
        kind: SpecimenKind::Fungus,
        plinth_tag: "GIANT MSH",
        defaults: SpecimenParams {
            seed: 1,
            habit: Habit::Natural,
            height: 268,
            radius: 68,
            crown_start: 16,
            leaders_or_whorls: 1,
            lean: 14,
            droop: 0,
            flare: 1,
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
        SpecimenKind::Undergrowth => grow_undergrowth_preset(preset.id, params, palette, with_far),
        SpecimenKind::Rock => grow_rock_preset(preset.id, params, palette, with_far),
        SpecimenKind::Driftwood => grow_driftwood_preset(preset.id, params, palette, with_far),
        SpecimenKind::Fungus => grow_fungus_preset(preset.id, params, palette, with_far),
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

fn grow_undergrowth_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let kind = match id {
        "woody-bush" => UndergrowthKind::WoodyBush,
        "woodland-fern" => UndergrowthKind::WoodlandFern,
        "sedge-tussock" => UndergrowthKind::SedgeTussock,
        _ => UndergrowthKind::AlpineCushion,
    };
    let rows = UndergrowthRows {
        bark: palette.bark,
        bush_leaves: palette.oak_leaves,
        fern_stem: palette.fern_stem,
        fern_frond: palette.fern_frond,
        tussock_blade: palette.tussock_blade,
        tussock_plume: palette.tussock_plume,
        cushion_foliage: palette.cushion_foliage,
        cushion_bloom: palette.cushion_bloom,
    };
    let ov = UndergrowthOverrides {
        height: Some(params.height.clamp(4, 28) as u32),
        radius: Some(params.radius.clamp(4, 24) as u32),
        count: Some(params.leaders_or_whorls.clamp(2, 64) as u32),
        lean_vox: Some(params.lean.clamp(0, 12)),
        droop_q8: Some(params.droop.clamp(-180, 180)),
    };
    let g = if with_far {
        grow_undergrowth(kind, params.seed, 0, rows, ov)
    } else {
        grow_undergrowth_near(kind, params.seed, 0, rows, ov)
    };
    (g.item, g.prefab, g.anchor, g.spec_hash)
}

fn grow_rock_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let kind = match id {
        "stratified-outcrop" => RockKind::StratifiedOutcrop,
        "talus-scree" => RockKind::TalusScree,
        "shore-boulder" => RockKind::ShoreBoulder,
        _ => RockKind::ErraticBoulder,
    };
    let rows = RockRows {
        primary: palette.stone_primary,
        band: palette.stone_band,
        moss: palette.moss,
    };
    let ov = RockOverrides {
        height: Some(params.height.clamp(4, 36) as u32),
        radius: Some(params.radius.clamp(4, 26) as u32),
        cuts: Some(params.leaders_or_whorls.clamp(0, 12) as u8),
        moss_cap: params.flare > 0,
    };
    let g = if with_far {
        grow_rock(kind, params.seed, 0, rows, ov)
    } else {
        grow_rock_near(kind, params.seed, 0, rows, ov)
    };
    (g.item, g.prefab, g.anchor, g.spec_hash)
}

fn grow_driftwood_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let kind = if id == "driftwood-root" {
        DriftwoodKind::RootButt
    } else {
        DriftwoodKind::BleachedLog
    };
    let rows = DriftwoodRows {
        outer: palette.driftwood_outer,
        inner: palette.driftwood_inner,
    };
    let ov = DriftwoodOverrides {
        length: Some(params.height.clamp(12, 72) as u32),
        radius: Some(params.radius.clamp(2, 6) as u32),
        bend: Some(params.lean.clamp(0, 16)),
        stubs: Some(params.leaders_or_whorls.clamp(0, 6) as u8),
    };
    let g = if with_far {
        grow_driftwood(kind, params.seed, 0, rows, ov)
    } else {
        grow_driftwood_near(kind, params.seed, 0, rows, ov)
    };
    (g.item, g.prefab, g.anchor, g.spec_hash)
}

fn grow_fungus_preset(
    id: &str,
    params: SpecimenParams,
    palette: &FloraPalette,
    with_far: bool,
) -> (Item, Prefab, [i32; 3], u64) {
    let (form, cap) = match id {
        "shelf-bracket" => (FungusForm::ShelfCluster, palette.fungus_cap_red),
        "coral-club" => (FungusForm::CoralClub, palette.fungus_cap_red),
        "goblet-cup" => (FungusForm::GobletCup, palette.fungus_cap_red),
        "giant-mushroom" => (FungusForm::GiantMushroom, palette.fungus_cap_violet),
        _ => (FungusForm::GilledCap, palette.fungus_cap_red),
    };
    let rows = FungusRows {
        cap,
        gill: palette.fungus_gill,
        stalk: palette.fungus_stalk,
        bracket: palette.fungus_bracket,
        coral: palette.fungus_coral,
        cup: palette.fungus_cup,
        glow: palette.fungus_glow,
    };
    let ov = FungusOverrides {
        height: Some(params.height.clamp(6, 400) as u32),
        radius: Some(params.radius.clamp(3, 112) as u32),
        count: Some(params.leaders_or_whorls.clamp(1, 12) as u32),
        lean_vox: Some(params.lean.clamp(0, 48)),
        emissive_spots: params.flare > 0,
    };
    let g = if with_far {
        grow_fungus(form, params.seed, 0, rows, ov)
    } else {
        grow_fungus_near(form, params.seed, 0, rows, ov)
    };
    (g.item, g.prefab, g.anchor, g.spec_hash)
}
