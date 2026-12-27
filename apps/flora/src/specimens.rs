//! Specimen catalog, parameter schema and plinth-grid [`SpecimensSource`] (`--source specimens`,
//! `--shot trees|conifers|palms|undergrowth|rocks|fungi|stage`; ADR-0141, Plan 0199, Plan 0200).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`).

mod catalog;
mod studio;

pub use catalog::CATALOG;
pub use studio::SpecimensSource;

use svet_world::Prefab;
use svet_world::plant::Item;
use svet_world::prefab::Rot;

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

/// `--shot` names accepted by `--source specimens`.
pub const SHOT_NAMES: [&str; 7] = [
    "trees",
    "conifers",
    "palms",
    "undergrowth",
    "rocks",
    "fungi",
    "stage",
];

/// World anchor `[x, y, z]` of the isolated single-specimen `stage` plinth top.
pub const STAGE_ORIGIN: [i32; 3] = [0, -180, 3];

/// Camera shot pose on [`SpecimensSource`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenShot {
    /// Shot name (`trees`, `conifers`, `palms`, `undergrowth`, `rocks`, `fungi` or `stage`).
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
        "undergrowth" => Some(SpecimenShot {
            name: "undergrowth",
            eye: [0, 1140, 34],
            target: [0, 1220, 14],
        }),
        "rocks" => Some(SpecimenShot {
            name: "rocks",
            eye: [0, 1410, 48],
            target: [0, 1545, 18],
        }),
        "fungi" => Some(SpecimenShot {
            name: "fungi",
            eye: [0, 1780, 116],
            target: [0, 1995, 88],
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
    /// Four-tier `10 cm` undergrowth archetype.
    Undergrowth,
    /// Erratic boulder, stratified outcrop, scree cluster or shore cobble.
    Rock,
    /// Sun-bleached shoreline driftwood log or root butt.
    Driftwood,
    /// Woodland or landmark giant fungus.
    Fungus,
}

impl SpecimenKind {
    /// Wire / UI category label.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Broadleaf => "broadleaf",
            Self::Conifer => "conifer",
            Self::Palm => "palm",
            Self::Coral => "coral",
            Self::Undergrowth => "undergrowth",
            Self::Rock => "rock",
            Self::Driftwood => "driftwood",
            Self::Fungus => "fungus",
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

/// Canonical habit labels shared by every specimen preset.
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
    /// Unique stable wire id (e.g. `"oak"`, `"woodland-fern"`, `"giant-mushroom"`).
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
    /// Height (or driftwood length) in voxels.
    pub height: i32,
    /// Crown / plate / boulder / cap radius in voxels.
    pub radius: i32,
    /// Crown start height fraction (`0..=220`, in 1/256ths).
    pub crown_start: i32,
    /// Secondary leaders, whorls, fronds, blades, fracture cuts or stubs.
    pub leaders_or_whorls: i32,
    /// Horizontal lean / bend magnitude in voxels.
    pub lean: i32,
    /// Vertical droop / pitch bias (`-180..=180`).
    pub droop: i32,
    /// Basal flare (`0..=8`; also toggles moss cap on rocks and emissive spots on fungi).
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
                KnobKind::Int { min: 4, max: 560 },
            ),
            (
                "radius",
                self.radius.to_string(),
                KnobKind::Int { min: 2, max: 150 },
            ),
            (
                "crown_start",
                self.crown_start.to_string(),
                KnobKind::Int { min: 16, max: 200 },
            ),
            (
                "leaders_or_whorls",
                self.leaders_or_whorls.to_string(),
                KnobKind::Int { min: 0, max: 64 },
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
            "height" => self.height = parse_i32(4, 560)?,
            "radius" => self.radius = parse_i32(2, 150)?,
            "crown_start" => self.crown_start = parse_i32(16, 200)?,
            "leaders_or_whorls" => self.leaders_or_whorls = parse_i32(0, 64)?,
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
