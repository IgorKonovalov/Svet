//! Specimen catalog, parameter schema and plinth-grid [`SpecimensSource`] (`--source specimens`,
//! `--shot trees|conifers|palms|stage`; ADR-0141, Plan 0199).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`).

use std::sync::Arc;

use svet_world::decorate::Halo;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Plant, PlantedSource, Planting};
use svet_world::prefab::Rot;
use svet_world::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, VoxelCoord, WorldSource};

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

/// `--shot` names accepted by `--source specimens`.
pub const SHOT_NAMES: [&str; 4] = ["trees", "conifers", "palms", "stage"];

/// World anchor `[x, y, z]` of the isolated single-specimen `stage` plinth top.
pub const STAGE_ORIGIN: [i32; 3] = [0, -180, 3];

/// Camera shot pose on [`SpecimensSource`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenShot {
    /// Shot name (`trees`, `conifers`, `palms` or `stage`).
    pub name: &'static str,
    /// Camera eye voxel.
    pub eye: [i32; 3],
    /// Camera look target voxel.
    pub target: [i32; 3],
}

/// Camera pose for `--source specimens --shot <name>`.
pub fn shot(name: &str) -> Option<SpecimenShot> {
    match name {
        "trees" => Some(SpecimenShot {
            name: "trees",
            eye: [0, -105, 82],
            target: [0, 30, 56],
        }),
        "conifers" => Some(SpecimenShot {
            name: "conifers",
            eye: [0, 295, 86],
            target: [0, 420, 60],
        }),
        "palms" => Some(SpecimenShot {
            name: "palms",
            eye: [0, 695, 84],
            target: [0, 820, 58],
        }),
        "stage" => Some(SpecimenShot {
            name: "stage",
            eye: [0, STAGE_ORIGIN[1] - 190, STAGE_ORIGIN[2] + 92],
            target: [STAGE_ORIGIN[0], STAGE_ORIGIN[1], STAGE_ORIGIN[2] + 68],
        }),
        _ => None,
    }
}

/// High-level specimen category in [`CATALOG`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecimenKind {
    /// Multi-leader broadleaf tree.
    Broadleaf,
    /// Whorled conifer or gnarled pine scaffold.
    Conifer,
    /// Coastal palm or littoral scrub.
    Palm,
    /// Submerged reef coral or sponge.
    Coral,
}

impl SpecimenKind {
    /// Wire / UI category label.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Broadleaf => "broadleaf",
            Self::Conifer => "conifer",
            Self::Palm => "palm",
            Self::Coral => "coral",
        }
    }
}

/// Typed knob kind emitted over the `specimen` inspect protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobKind {
    /// Integer slider in `[min, max]`.
    Int {
        /// Minimum allowed value.
        min: i32,
        /// Maximum allowed value.
        max: i32,
    },
    /// Enumerated choices (e.g. `Habit::ALL`).
    Enum(&'static [&'static str]),
}

/// Schema entry for one live-tunable specimen knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnobDef {
    /// Wire key name (`seed`, `habit`, `height`, ...).
    pub key: &'static str,
    /// Control kind and bounds.
    pub kind: KnobKind,
}

/// Canonical knob definitions shared by every specimen preset.
pub const HABIT_LABELS: [&str; 7] = [
    "natural",
    "sapling",
    "ancient",
    "windswept",
    "dead-snag",
    "storm-broken",
    "uprooted",
];

/// Metadata and default live-tuning knobs for one catalog specimen preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenPreset {
    /// Unique stable wire id (e.g. `"oak"`, `"spruce"`, `"table-coral"`).
    pub id: &'static str,
    /// Human-readable display label.
    pub label: &'static str,
    /// Specimen family.
    pub kind: SpecimenKind,
    /// Short uppercase plinth label (`<= 10` chars for 3x5 voxel inlay).
    pub plinth_tag: &'static str,
    /// Default parameters.
    pub defaults: SpecimenParams,
}

/// Live-tunable parameters for any specimen preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenParams {
    /// Growth seed.
    pub seed: u64,
    /// Ecological habit.
    pub habit: Habit,
    /// Height in voxels.
    pub height: i32,
    /// Crown / plate radius in voxels.
    pub radius: i32,
    /// Crown start height fraction (`0..=220`, in 1/256ths).
    pub crown_start: i32,
    /// Secondary leaders (broadleaf) or whorls/limbs (conifer).
    pub leaders_or_whorls: i32,
    /// Horizontal lean magnitude in voxels.
    pub lean: i32,
    /// Vertical droop / pitch bias (`-180..=180`).
    pub droop: i32,
    /// Basal dorsal root crest / palm bulb flare (`0..=8`).
    pub flare: i32,
    /// Branch-collar junction flare (`0..=192`, Q8).
    pub collar_flare: i32,
    /// Exposed trunk scar density (`0..=64`, Q8).
    pub scar_density: i32,
}

impl SpecimenParams {
    /// Emits all typed `(key, current_value_str, KnobKind)` rows for the inspect protocol.
    pub fn knobs(&self) -> Vec<(&'static str, String, KnobKind)> {
        vec![
            (
                "seed",
                self.seed.to_string(),
                KnobKind::Int { min: 1, max: 9999 },
            ),
            (
                "habit",
                self.habit.name().to_owned(),
                KnobKind::Enum(&HABIT_LABELS),
            ),
            (
                "height",
                self.height.to_string(),
                KnobKind::Int { min: 10, max: 560 },
            ),
            (
                "radius",
                self.radius.to_string(),
                KnobKind::Int { min: 4, max: 150 },
            ),
            (
                "crown_start",
                self.crown_start.to_string(),
                KnobKind::Int { min: 16, max: 200 },
            ),
            (
                "leaders_or_whorls",
                self.leaders_or_whorls.to_string(),
                KnobKind::Int { min: 1, max: 32 },
            ),
            (
                "lean",
                self.lean.to_string(),
                KnobKind::Int { min: 0, max: 120 },
            ),
            (
                "droop",
                self.droop.to_string(),
                KnobKind::Int {
                    min: -180,
                    max: 180,
                },
            ),
            (
                "flare",
                self.flare.to_string(),
                KnobKind::Int { min: 0, max: 8 },
            ),
            (
                "collar_flare",
                self.collar_flare.to_string(),
                KnobKind::Int { min: 0, max: 192 },
            ),
            (
                "scar_density",
                self.scar_density.to_string(),
                KnobKind::Int { min: 0, max: 64 },
            ),
        ]
    }

    /// Applies one `specimen set <key> <val>` edit; returns `Err` on unknown key or bad value.
    pub fn set_knob(&mut self, key: &str, val: &str) -> Result<(), String> {
        let parse_i32 = |lo: i32, hi: i32| -> Result<i32, String> {
            let n: i32 = val
                .trim()
                .parse()
                .map_err(|_| format!("invalid integer `{val}` for `{key}`"))?;
            Ok(n.clamp(lo, hi))
        };
        match key {
            "seed" => {
                let s: u64 = val
                    .trim()
                    .parse()
                    .map_err(|_| format!("invalid seed `{val}`"))?;
                self.seed = s.max(1);
            }
            "habit" => {
                self.habit =
                    Habit::from_name(val).ok_or_else(|| format!("unknown habit `{val}`"))?;
            }
            "height" => self.height = parse_i32(10, 560)?,
            "radius" => self.radius = parse_i32(4, 150)?,
            "crown_start" => self.crown_start = parse_i32(16, 200)?,
            "leaders_or_whorls" => self.leaders_or_whorls = parse_i32(1, 32)?,
            "lean" => self.lean = parse_i32(0, 120)?,
            "droop" => self.droop = parse_i32(-180, 180)?,
            "flare" => self.flare = parse_i32(0, 8)?,
            "collar_flare" => self.collar_flare = parse_i32(0, 192)?,
            "scar_density" => self.scar_density = parse_i32(0, 64)?,
            _ => return Err(format!("unknown specimen knob `{key}`")),
        }
        Ok(())
    }
}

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

/// Measured resource statistics for a grown specimen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenStats {
    /// Non-empty written voxels in the prefab.
    pub voxels: u64,
    /// Full (non-uniform) 8³ bricks in the prefab.
    pub bricks: usize,
    /// Bit-plane `Prefab` + `FarCopy` RAM footprint in bytes.
    pub bytes: usize,
    /// Deterministic skeleton / recipe hash.
    pub skeleton_hash: u64,
}

/// Output of [`grow_specimen`].
#[derive(Clone, Debug)]
pub struct SpecimenResult {
    /// Built plantable [`Item`] (with far copies, footing and optional dorsal root drape).
    pub item: Item,
    /// Rasterised prefab.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Measured stats.
    pub stats: SpecimenStats,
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

/// 3x5 bitmap font rows (MSB = left pixel, 3 bits per row) for plinth front-apron labels.
fn glyph_3x5(ch: u8) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        b'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        b'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        b'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        b'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        b'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        b'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        b'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        b'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        b'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        b'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        b'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        b'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        b'M' => [0b101, 0b111, 0b101, 0b101, 0b101],
        b'N' => [0b111, 0b101, 0b101, 0b101, 0b101],
        b'O' => [0b111, 0b101, 0b101, 0b101, 0b111],
        b'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        b'Q' => [0b010, 0b101, 0b101, 0b111, 0b001],
        b'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        b'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        b'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        b'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        b'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        b'W' => [0b101, 0b101, 0b101, 0b111, 0b101],
        b'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        b'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        b'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        b'-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

/// One labeled stone plinth in the studio floor.
#[derive(Clone, Debug)]
struct Plinth {
    center: [i32; 2],
    half_w: i32,
    tag: &'static str,
}

/// Base studio floor + raised stone plinths with inlaid 3x5 voxel tags on each plinth's front apron.
#[derive(Clone, Debug)]
struct StudioFloor {
    ground: MaterialId,
    plinth: MaterialId,
    ink: MaterialId,
    plinths: Arc<[Plinth]>,
}

impl StudioFloor {
    fn sample(&self, x: i32, y: i32, z: i32) -> MaterialId {
        if z < 0 {
            return self.plinth;
        }
        if z == 0 {
            return self.ground;
        }
        if z > 3 {
            return svet_world::AIR;
        }
        for p in self.plinths.iter() {
            let dx = x - p.center[0];
            let dy = y - p.center[1];
            if dx.abs() <= p.half_w && dy.abs() <= p.half_w {
                if z == 3 && dy > -p.half_w && dy <= -p.half_w + 5 {
                    let row = (p.half_w + dy - 1) as usize; // 0 = bottom of glyph, 4 = top
                    let bytes = p.tag.as_bytes();
                    let total_w = (bytes.len() as i32) * 4 - 1;
                    let lx = dx + total_w / 2;
                    if lx >= 0 && lx < total_w && (lx % 4) < 3 {
                        let ch = bytes[(lx / 4) as usize];
                        let col = (lx % 4) as u8;
                        let bits = glyph_3x5(ch)[4 - row];
                        if (bits >> (2 - col)) & 1 == 1 {
                            return self.ink;
                        }
                    }
                }
                return self.plinth;
            }
        }
        svet_world::AIR
    }
}

impl WorldSource for StudioFloor {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.0.map(|c| c * CHUNK_EDGE);
        if base[2] >= CHUNK_EDGE {
            *out = Chunk::uniform(svet_world::AIR);
            return;
        }
        if base[2] + CHUNK_EDGE <= 0 {
            *out = Chunk::uniform(self.plinth);
            return;
        }
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            let brick = Brick::from_fn(|l| {
                self.sample(
                    base[0] + b[0] + l[0],
                    base[1] + b[1] + l[1],
                    base[2] + b[2] + l[2],
                )
            });
            out.set_brick(slot, brick);
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let lo = at.min_voxel();
        let e = at.cell_edge();
        if lo[2] >= i64::from(4 * e) {
            return ClipFill::Uniform(svet_world::AIR);
        }
        if lo[2] + i64::from(64 * e) <= 0 {
            return ClipFill::Uniform(self.plinth);
        }
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            let brick = Brick::from_fn(|l| {
                let wz = (lo[2] + i64::from((b[2] + l[2]) * e)) as i32;
                if wz < 0 {
                    self.plinth
                } else if wz == 0 {
                    self.ground
                } else {
                    svet_world::AIR
                }
            });
            out.set_brick(slot, brick);
        }
        ClipFill::Cells
    }
}

#[derive(Clone, Debug)]
struct FixedPlanting {
    items: Vec<Item>,
    plants: Vec<Plant>,
}

impl Planting for FixedPlanting {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>) {
        for &p in &self.plants {
            let r = self.items[p.item as usize].reach() + 4;
            if p.at.0[0] + r >= xy_min[0]
                && p.at.0[0] - r < xy_max[0]
                && p.at.0[1] + r >= xy_min[1]
                && p.at.0[1] - r < xy_max[1]
            {
                out.push(p);
            }
        }
    }
}

/// Plinth-grid studio [`WorldSource`] displaying labeled broadleaves, conifers, palms, corals,
/// ecological habits and the live-editable `stage` plinth (`--source specimens`, ADR-0141).
#[derive(Clone, Debug)]
pub struct SpecimensSource {
    planted: PlantedSource<StudioFloor, FixedPlanting>,
    /// Material palette for growing specimens on this source.
    pub palette: FloraPalette,
}

impl SpecimensSource {
    /// Builds the full labeled plinth studio for `seed` and `palette`.
    pub fn new(seed: u64, palette: FloraPalette) -> Self {
        let mut items = Vec::new();
        let mut plants = Vec::new();
        let mut plinths = Vec::new();

        let mut place =
            |id: &str, habit: Habit, cx: i32, cy: i32, half_w: i32, tag: &'static str| {
                let Some(preset) = preset_by_id(id) else {
                    return;
                };
                let mut params = preset.defaults;
                params.seed = seed;
                params.habit = habit;
                if let Some(res) = grow_specimen(id, params, &palette) {
                    let idx = items.len() as u32;
                    items.push(res.item);
                    plants.push(Plant {
                        item: idx,
                        at: VoxelCoord([cx, cy, 3]),
                        rot: Rot::IDENTITY,
                        remap: 0,
                    });
                    plinths.push(Plinth {
                        center: [cx, cy],
                        half_w,
                        tag,
                    });
                }
            };

        // Gallery 1 (`trees`, y = 20..160): broadleaf species row + oak 7-habit row.
        for (i, id) in ["oak", "beech", "birch", "willow", "poplar"]
            .into_iter()
            .enumerate()
        {
            let tag = preset_by_id(id).map_or("TREE", |p| p.plinth_tag);
            place(id, Habit::Natural, (i as i32 - 2) * 140, 30, 38, tag);
        }
        let habit_tags = [
            (Habit::Natural, "NATURAL"),
            (Habit::Sapling, "SAPLING"),
            (Habit::Ancient, "ANCIENT"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::StormBroken, "BROKEN"),
            (Habit::Uprooted, "UPROOT"),
        ];
        for (i, (h, tag)) in habit_tags.into_iter().enumerate() {
            place("oak", h, (i as i32 - 3) * 140, 170, 38, tag);
        }

        // Gallery 2 (`conifers`, y = 420..560): conifer species + spruce habit showcase.
        for (i, id) in [
            "spruce",
            "blue-spruce",
            "scots-pine",
            "lodgepole-pine",
            "scrub-pine",
            "pinyon",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("CONIFER", |p| p.plinth_tag);
            place(id, Habit::Natural, (i as i32 - 2) * 120, 420, 34, tag);
        }
        for (i, (h, tag)) in [
            (Habit::Sapling, "SAPLING"),
            (Habit::Ancient, "ANCIENT"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::StormBroken, "BROKEN"),
            (Habit::Uprooted, "UPROOT"),
        ]
        .into_iter()
        .enumerate()
        {
            place("spruce", h, (i as i32 - 2) * 120, 560, 34, tag);
        }

        // Gallery 3 (`palms`, y = 820..940): coconut palms + scrub + multi-plate corals.
        for (i, (h, tag)) in [
            (Habit::Natural, "PALM"),
            (Habit::Sapling, "YOUNG"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::Uprooted, "FALLEN"),
        ]
        .into_iter()
        .enumerate()
        {
            place("coconut-palm", h, (i as i32 - 2) * 130, 820, 36, tag);
        }
        for (i, id) in [
            "littoral-scrub",
            "table-coral",
            "staghorn-coral",
            "brain-coral",
            "barrel-sponge",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("CORAL", |p| p.plinth_tag);
            place(id, Habit::Natural, (i as i32 - 2) * 90, 940, 26, tag);
        }

        // Isolated live stage plinth (`--shot stage`, `Tab::Specimens`).
        place(
            "oak",
            Habit::Natural,
            STAGE_ORIGIN[0],
            STAGE_ORIGIN[1],
            44,
            "STAGE",
        );

        let floor = StudioFloor {
            ground: palette.studio_ground,
            plinth: palette.plinth_stone,
            ink: palette.label_ink,
            plinths: plinths.into(),
        };
        let planted = PlantedSource::new(floor, FixedPlanting { items, plants });
        Self { planted, palette }
    }

    /// Number of plinth specimens placed across all galleries (including the stage plinth).
    pub fn specimen_count(&self) -> usize {
        self.planted.planting().items().len()
    }
}

impl WorldSource for SpecimensSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.planted.chunk(coord, out);
    }

    fn halo(&self, out: &mut Halo) {
        self.planted.halo(out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.planted.coarse_chunk(at, rule, out)
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.planted.coarse_halo(at, rule, out)
    }
}
