//! Specimen catalog, parameter schema, camera shots and plinth-studio [`SpecimensSource`]
//! (`--source specimens`, `--shot stage|trees|conifers|palms|undergrowth|rocks|fungi|all`;
//! ADR-0141, Plan 0199, Plan 0200).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`).

pub mod catalog;
pub mod studio;

pub use catalog::{CATALOG, grow_specimen, grow_specimen_stage, preset_by_id};
pub use studio::{LIFECYCLE_STAGES, SpecimensSource, build_plinth_prefab, specimen_plinth_half};

use svet_world::Prefab;
use svet_world::plant::Item;

use crate::habit::Habit;

/// `--shot` names accepted by `--source specimens` (`stage` is the default isolated single-specimen
/// plinth view with zero distant gallery shadows).
pub const SHOT_NAMES: [&str; 8] = [
    "stage",
    "trees",
    "conifers",
    "palms",
    "undergrowth",
    "rocks",
    "fungi",
    "all",
];

/// World anchor `[x, y, z]` of the isolated single-specimen `stage` plinth top.
pub const STAGE_ORIGIN: [i32; 3] = [0, -180, 3];

/// Minimum half-width of the stage plinth top (`z = STAGE_ORIGIN[2]`) in voxels.
pub const STAGE_PLINTH_HALF: i32 = 44;

/// Active viewing layout inside `--source specimens` (`single | lifecycle | gallery`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StudioView {
    /// Clean isolated single-specimen plinth centered in `Tier::Full`.
    #[default]
    Single,
    /// Side-by-side 7-stage lifecycle comparison row for the active specimen.
    Lifecycle,
    /// Full multi-species showcase gallery (`--shot trees|conifers|palms|undergrowth|rocks|fungi|all`).
    Gallery,
}

impl StudioView {
    /// All studio view modes in UI order.
    pub const ALL: [Self; 3] = [Self::Single, Self::Lifecycle, Self::Gallery];

    /// Wire name of this studio view mode.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Lifecycle => "lifecycle",
            Self::Gallery => "gallery",
        }
    }

    /// Parses a wire view name (`single`, `lifecycle`, `gallery`).
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "single" | "stage" => Some(Self::Single),
            "lifecycle" | "stages" | "habits" => Some(Self::Lifecycle),
            "gallery" | "all" | "showcase" => Some(Self::Gallery),
            _ => None,
        }
    }
}

/// Camera shot pose on [`SpecimensSource`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecimenShot {
    /// Shot name (`stage`, `trees`, `conifers`, `palms`, `undergrowth`, `rocks`, `fungi`, or `all`).
    pub name: &'static str,
    /// Camera eye voxel.
    pub eye: [i32; 3],
    /// Camera look target voxel.
    pub target: [i32; 3],
}

/// Camera pose for `--source specimens --shot <name>`.
pub fn shot(name: &str) -> Option<SpecimenShot> {
    match name {
        "stage" => Some(SpecimenShot {
            name: "stage",
            eye: [0, STAGE_ORIGIN[1] - 190, STAGE_ORIGIN[2] + 92],
            target: [STAGE_ORIGIN[0], STAGE_ORIGIN[1], STAGE_ORIGIN[2] + 68],
        }),
        "trees" => Some(SpecimenShot {
            name: "trees",
            eye: [0, -110, 96],
            target: [0, 60, 56],
        }),
        "conifers" => Some(SpecimenShot {
            name: "conifers",
            eye: [0, 410, 96],
            target: [0, 580, 60],
        }),
        "palms" => Some(SpecimenShot {
            name: "palms",
            eye: [0, 930, 96],
            target: [0, 1100, 58],
        }),
        "undergrowth" => Some(SpecimenShot {
            name: "undergrowth",
            eye: [0, 880, 36],
            target: [0, 960, 14],
        }),
        "rocks" => Some(SpecimenShot {
            name: "rocks",
            eye: [0, 960, 48],
            target: [0, 1080, 18],
        }),
        "fungi" => Some(SpecimenShot {
            name: "fungi",
            eye: [0, 1140, 120],
            target: [0, 1340, 88],
        }),
        "all" => Some(SpecimenShot {
            name: "all",
            eye: [0, -160, 260],
            target: [0, 460, 40],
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

/// Canonical habit labels emitted by the `habit` knob.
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
