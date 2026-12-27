//! The grown trees and undergrowth (ADR-0091, ADR-0141, Plan 0199, Plan 0200): small-class
//! species rows built via `apps/flora` (`grow::scaffold` + `Tips::Plates` + dorsal roots for
//! broadleaves, whorled `grow_conifer` + `Tips::Pads` for conifers, and `Habit::DeadSnag` snags
//! with exposed Plan 0194 heartwood/sapwood ends), 4-tier `10 cm` undergrowth, moss-capped
//! erratic boulders, woodland fungi, sawn logs and resting `Habit::Uprooted` windthrow trees.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use flora::Habit;
use flora::broadleaf::{BroadleafOverrides, grow_broadleaf, oak_recipe};
use flora::conifer::{ConiferOverrides, grow_conifer_recipe, spruce_recipe};
use flora::fungi::{FungusForm, FungusOverrides, FungusRows, grow_fungus, grow_fungus_near};
use flora::rocks::{RockKind, RockOverrides, RockRows, grow_rock};
use flora::undergrowth::{
    UndergrowthKind, UndergrowthOverrides, UndergrowthRows, grow_undergrowth,
};
use svet_world::grow::scaffold::grow_scaffold;
use svet_world::grow::{
    Capsule, ConiferSettings, GrowSettings, NeedlePads, Pipe, PlateClusters, ScaffoldSettings,
    Skeleton, Tips, WoodDetail, colonize, conifer, rasterize_with,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::{Drape, Item, Layer};
use svet_world::{FIXED_ONE, MaterialId, Prefab, fixed::FIXED_HALF};

use super::CANOPY_RULE;
use super::species::{self, Class};
use crate::outdoor::{
    BARK, BARK_DARK, BARK_PALE, BIRCH_LEAVES, BLUE_SPRUCE_LEAVES, COLUMNAR_LEAVES,
    CONIFER_HEARTWOOD, CONIFER_SAPWOOD, GIANT_CONIFER_LEAVES, HEARTWOOD, LEAF_ROWS, OAK_LEAVES,
    PINE_LEAVES, SAPWOOD, SCRUB_PINE_LEAVES, SLIM_PINE_LEAVES, TALL_BROAD_LEAVES,
    TALL_CONIFER_LEAVES, WILLOW_LEAVES, flora_palette,
};

/// A species' crown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crown {
    /// Multi-leader broadleaf scaffold (`grow::scaffold` + `Tips::Plates`).
    Scaffold {
        height: u32,
        radius: u32,
        split_from_q8: u8,
        leaders: u8,
        dead_snag: bool,
    },
    /// A whorled conifer (`crown_start`, `base_radius`, `height`, `whorls`) with flat needle pads.
    Conifer {
        crown_start: u32,
        radius: u32,
        height: u32,
        whorls: u32,
    },
}

/// A species row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Species {
    pub name: &'static str,
    pub crown: Crown,
    /// Attraction points tried, influence and kill radii (voxels), the step (fixed point).
    pub points: u32,
    pub influence: u32,
    pub kill: u32,
    pub step: i64,
    /// Tip blob / plate / pad radii and roughness, or no foliage.
    pub tips: Option<([u32; 3], u8)>,
    /// A dorsal root drape's radius, or none.
    pub roots: Option<u32>,
    /// Variants built per seed, and each one's weight in its layer.
    pub variants: usize,
    pub weight: u16,
    /// Fixed-point size scale (`FIXED_ONE` = 1.0).
    pub scale: i64,
    /// The pipe model's tip radius (fixed point).
    pub pipe: i64,
    /// The footing's depth ([`svet_world::plant::Item::with_footing`]), or none.
    pub footing: Option<u8>,
}

/// The small tree layer's species: multi-leader broadleaves (with dorsal buttress roots),
/// whorled conifers and standing `DeadSnag` bare trees.
pub const TREES: [Species; 3] = [
    Species {
        name: "broadleaf",
        crown: Crown::Scaffold {
            height: 66,
            radius: 22,
            split_from_q8: 76,
            leaders: 4,
            dead_snag: false,
        },
        points: 0,
        influence: 1,
        kill: 1,
        step: FIXED_ONE,
        tips: Some(([6, 6, 3], 76)),
        roots: Some(20),
        variants: 8,
        weight: 3,
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
    },
    Species {
        name: "conifer",
        crown: Crown::Conifer {
            crown_start: 10,
            radius: 22,
            height: 78,
            whorls: 15,
        },
        points: 0,
        influence: 1,
        kill: 1,
        step: FIXED_ONE,
        tips: Some(([3, 3, 2], 60)),
        roots: None,
        variants: 4,
        weight: 4,
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
    },
    Species {
        name: "bare",
        crown: Crown::Scaffold {
            height: 68,
            radius: 22,
            split_from_q8: 80,
            leaders: 3,
            dead_snag: true,
        },
        points: 0,
        influence: 1,
        kill: 1,
        step: FIXED_ONE,
        tips: None,
        roots: Some(18),
        variants: 4,
        weight: 1,
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
    },
];

/// Variant counts per undergrowth/boulder/fungi group in layer 3 (Plan 0200):
/// `[woody_bush, tussock, fern, cushion, mossy_boulder, bare_boulder, woodland_fungi, fungal_grove_glow]`.
pub const UNDERGROWTH_GROUPS: [usize; 8] = [3, 3, 3, 2, 2, 2, 3, 5];

/// Total undergrowth, boulder and woodland/glowing-fungus variants built per seed (`23` items).
pub const UNDERGROWTH_COUNT: usize = 23;

/// Landmark `20–40 m` (`200..=400`-voxel) gilled giant mushroom variants appended to `Built.giants`.
pub const GIANT_MUSHROOM_VARIANTS: usize = 3;

/// Sub-canopy `14–20 m` glowing gilled mushroom variants appended to `Built.tall`.
pub const TALL_MUSHROOM_VARIANTS: usize = 2;

/// Bracket-dressed dead snag variants appended to `Built.trees` (small tree layer, `FungalGrove`).
pub const BRACKET_SNAG_VARIANTS: usize = 2;

/// Log variants per seed: grown in a capsule [`LOG_LENGTH`] voxels along x of radius 2.
pub const LOG_VARIANTS: usize = 4;

/// Resting `Habit::Uprooted` windthrow variants appended to the log layer in full-class builds
/// (1 uprooted broadleaf + 1 uprooted conifer with 17-spoke root-plate discs).
pub const UPROOTED_VARIANTS: usize = 2;

/// Bracket-dressed resting log variants appended to the log layer in full-class builds (`FungalGrove`).
pub const BRACKET_LOG_VARIANTS: usize = 2;

/// A log's length along its axis (local `+x` from its root), in voxels.
pub const LOG_LENGTH: i32 = 32;

const SPECIES_SALT: u64 = 0x6705_0000_0000_0001;
const ROOT_SALT: u64 = 0x6705_0000_0000_0002;
const LOG_SALT: u64 = 0x6705_0000_0000_0003;
const UPROOTED_SALT: u64 = 0x6705_0000_0000_0004;
const UNDERGROWTH_SALT: u64 = 0x6705_0000_0000_0005;
const FUNGAL_GIANT_SALT: u64 = 0x6705_0000_0000_0006;
const FUNGAL_TALL_SALT: u64 = 0x6705_0000_0000_0007;
const BRACKET_SNAG_SALT: u64 = 0x6705_0000_0000_0008;
const BRACKET_LOG_SALT: u64 = 0x6705_0000_0000_0009;

const SMALL_BROAD_HABITS: [Habit; 8] = [
    Habit::Natural,
    Habit::Sapling,
    Habit::Natural,
    Habit::Sapling,
    Habit::Ancient,
    Habit::StormBroken,
    Habit::Natural,
    Habit::Sapling,
];

const SMALL_CONIFER_HABITS: [Habit; 4] = [
    Habit::Natural,
    Habit::Natural,
    Habit::Sapling,
    Habit::Ancient,
];

/// Buttress-aligned dorsal surface roots (`Drape::dorsal_roots`, Plan 0199) for a tree of
/// `radius` in `material`.
pub fn roots(seed: u64, radius: u32, _scale: i64, material: MaterialId) -> Drape {
    let spokes = if radius >= 48 {
        6
    } else if radius >= 24 {
        5
    } else {
        4
    };
    let crest = if radius >= 48 {
        4
    } else if radius >= 24 {
        3
    } else {
        2
    };
    let shoulder = if radius >= 36 { 2 } else { 1 };
    Drape::dorsal_roots(seed, radius, spokes, material, crest, shoulder, 2)
}

/// The skeleton (radii set) and the tips of variant `v` of species row `index` in [`TREES`]
/// for `seed`.
pub fn species_skeleton(seed: u64, sp: &Species, index: usize, v: usize) -> (Skeleton, Tips) {
    let s = variant_seed(seed, index, v);
    match sp.crown {
        Crown::Scaffold {
            height,
            radius,
            split_from_q8,
            leaders,
            dead_snag,
        } => {
            let habit = if dead_snag {
                Habit::DeadSnag
            } else {
                SMALL_BROAD_HABITS[v % SMALL_BROAD_HABITS.len()]
            };
            let h_var = (hash3(s, [0, 0, 0]) % 13) as u32;
            let r_var = (hash3(s, [1, 0, 0]) % 7) as u32;
            let base_cfg = ScaffoldSettings {
                root: [0, 0, 0],
                height: height + h_var,
                radius: radius + r_var,
                split_from_q8,
                leaders,
                boughs_per_leader: 3,
                fork_depth: if dead_snag { 1 } else { 2 },
                lift_q8: 64,
                plate_flat_q8: 196,
                lean: [
                    ((hash3(s, [2, 0, 0]) % 9) as i32) - 4,
                    ((hash3(s, [3, 0, 0]) % 9) as i32) - 4,
                ],
                lop_mask_q8: 0,
                storm_dir_q8: None,
                trunk_cap: 3 * FIXED_ONE,
                pipe_tip: sp.pipe,
            };
            let base_plates = sp.tips.map(|(radii, roughness)| PlateClusters {
                seed: s,
                radius_xy: radii[0],
                thickness_z: radii[2],
                flatness_q8: 196,
                roughness,
                min_z: ((height + h_var) * u32::from(split_from_q8) / 256) as i32,
                palette: LEAF_ROWS,
            });
            let tr = flora::habit::transform_broadleaf(
                habit,
                s,
                base_cfg,
                base_plates,
                BARK,
                BARK_PALE,
                WoodDetail::default(),
                sp.roots,
                3,
                1,
            );
            let skel = grow_scaffold(s, tr.scaffold);
            let tips = tr.plates.map_or(Tips::None, Tips::Plates);
            (skel, tips)
        }
        Crown::Conifer {
            crown_start,
            radius,
            height,
            whorls,
        } => {
            let habit = SMALL_CONIFER_HABITS[v % SMALL_CONIFER_HABITS.len()];
            let h_var = (hash3(s, [0, 0, 0]) % 9) as u32;
            let r_var = (hash3(s, [1, 0, 0]) % 5) as u32;
            let w_var = (hash3(s, [2, 0, 0]) % 3) as u32;
            let base_cfg = ConiferSettings {
                root: [0, 0, 0],
                height: height + h_var,
                crown_start,
                base_radius: radius + r_var,
                whorls: whorls + w_var,
                branches_per_whorl: (5, 7),
                droop_q8: 72,
                upturn_q8: 88,
                profile_exp_q8: 244,
                leader_lean: [0, 0],
                twig_pairs: 2,
                trunk_cap: 2 * FIXED_ONE,
                pipe_tip: sp.pipe,
            };
            let base_pads = sp.tips.map(|(radii, roughness)| NeedlePads {
                seed: s,
                radius_xy: radii[0],
                thickness_z: radii[2],
                droop_outer: 1,
                roughness,
                palette: LEAF_ROWS,
            });
            let (cfg, pads, _, _) = flora::habit::transform_conifer(
                habit,
                s,
                base_cfg,
                base_pads,
                BARK,
                BARK_PALE,
                WoodDetail::default(),
            );
            let raw = conifer::grow_conifer(s, cfg);
            let skel = flora::habit::lop_skeleton(&raw, s, habit);
            let tips = pads.map_or(Tips::None, Tips::Pads);
            (skel, tips)
        }
    }
}

fn variant_seed(seed: u64, index: usize, v: usize) -> u64 {
    mix64(seed ^ SPECIES_SALT ^ ((index as u64) << 32) ^ v as u64)
}

/// Variant `v` of species row `index` ([`species_skeleton`]) for `seed`, as an item.
pub fn grow_species(seed: u64, sp: &Species, index: usize, v: usize) -> Item {
    let s = variant_seed(seed, index, v);
    let (skel, tips) = species_skeleton(seed, sp, index, v);
    let is_snag = matches!(
        sp.crown,
        Crown::Scaffold {
            dead_snag: true,
            ..
        }
    );
    let is_storm = matches!(
        sp.crown,
        Crown::Scaffold {
            dead_snag: false,
            ..
        }
    ) && SMALL_BROAD_HABITS[v % SMALL_BROAD_HABITS.len()] == Habit::StormBroken;
    let detail = if index < TREES.len() {
        let conifer = matches!(sp.crown, Crown::Conifer { .. });
        WoodDetail {
            collar_flare_q8: 96,
            collar_span: 3,
            scar_material: (index == 0).then_some(BARK_DARK),
            scar_density_q8: if index == 0 { 14 } else { 0 },
            sapwood: Some(if conifer { CONIFER_SAPWOOD } else { SAPWOOD }),
            heartwood: Some(if conifer {
                CONIFER_HEARTWOOD
            } else {
                HEARTWOOD
            }),
            heart_q8: if conifer { 132 } else { 136 },
            open_ends: false,
            open_tip_ends: is_snag || is_storm,
            seed: s,
        }
    } else {
        WoodDetail::default()
    };
    let bark = if is_snag { BARK_PALE } else { BARK };
    let g = rasterize_with(&skel, bark, &tips, detail);
    let mut item = Item::new(Arc::new(g.prefab), g.root, sp.weight).with_far(CANOPY_RULE);
    if let Some(d) = sp.footing {
        item = item.with_footing(d);
    }
    match sp.roots {
        Some(r) => item.with_drape(roots(s ^ ROOT_SALT, r, sp.scale, bark)),
        None => item,
    }
}

/// Log variant `v` for `seed`: anchored one voxel under its lowest voxel over the root's
/// column, so it lies on the ground there; it rests, with open concentric cut rings at both
/// ends (Plan 0194).
pub fn grow_log(seed: u64, v: usize) -> Item {
    let s = mix64(seed ^ LOG_SALT ^ v as u64);
    let skel = log_skeleton(seed, v);
    let detail = WoodDetail {
        sapwood: Some(SAPWOOD),
        heartwood: Some(HEARTWOOD),
        heart_q8: 132,
        open_ends: true,
        seed: s,
        ..WoodDetail::default()
    };
    let g = rasterize_with(&skel, BARK, &Tips::None, detail);
    let lowest = lowest_z(&g.prefab);
    Item::new(Arc::new(g.prefab), [g.root[0], g.root[1], lowest - 1], 1)
        .resting()
        .with_far(CANOPY_RULE)
}

/// Resting `Habit::Uprooted` windthrow item (`v = 0` broadleaf oak, `v = 1` spruce conifer)
/// with 17-spoke root-plate disc, ground-clamped limbs and family leaf remaps (Plan 0199).
pub fn grow_uprooted(seed: u64, v: usize) -> Item {
    let s = mix64(seed ^ UPROOTED_SALT ^ v as u64);
    let pal = flora_palette();
    if v.is_multiple_of(2) {
        let recipe = oak_recipe(&pal);
        grow_broadleaf(
            &recipe,
            s,
            Habit::Uprooted,
            BroadleafOverrides {
                height: Some(72),
                radius: Some(22),
                ..BroadleafOverrides::default()
            },
        )
        .item
    } else {
        let recipe = spruce_recipe(&pal);
        grow_conifer_recipe(
            &recipe,
            s,
            Habit::Uprooted,
            ConiferOverrides {
                height: Some(76),
                radius: Some(18),
                whorls: Some(12),
                ..ConiferOverrides::default()
            },
        )
        .item
    }
}

/// Log variant `v`'s skeleton (radii set) for `seed`.
pub fn log_skeleton(seed: u64, v: usize) -> Skeleton {
    let s = mix64(seed ^ LOG_SALT ^ v as u64);
    let env = Capsule {
        a: [3, 0, 0],
        b: [LOG_LENGTH, 0, 0],
        radius: 2,
    };
    let params = GrowSettings {
        root: [0, 0, 0],
        points: 120,
        influence: 6,
        kill: 2,
        step: 2 * FIXED_ONE,
        rounds: 100,
        tropism: [0, 0, 0],
    };
    let mut skel = colonize(s, &env, params);
    skel.radii(Pipe { tip: 3 * FIXED_ONE });
    skel.cap_root(5 * FIXED_ONE);
    skel
}

/// The lowest written z of `p`.
fn lowest_z(p: &Prefab) -> i32 {
    flora::lowest_z(p)
}

#[derive(Clone, Copy)]
enum Job {
    Tree(usize, usize),
    BracketSnag(usize),
    Shrub(usize),
    Log(usize),
    Uprooted(usize),
    BracketLog(usize),
    Class(usize, usize),
    GiantMushroom(usize),
    TallMushroom(usize),
}

/// The grown items of a build, by class.
#[derive(Clone, Debug, Default)]
pub struct Built {
    /// Small tree rows, by row then variant.
    pub trees: Vec<Item>,
    pub shrubs: Vec<Item>,
    /// Resting logs and (in full-class builds) resting `Habit::Uprooted` windthrow trees.
    pub logs: Vec<Item>,
    /// Tall and giant classes' variants, by row of [`species::ROWS`] then variant.
    pub tall: Vec<Item>,
    pub giants: Vec<Item>,
}

/// Builds one moisture-/region-zonable undergrowth, mossy boulder or woodland-fungus item
/// for `slot` (`0..UNDERGROWTH_COUNT`, Plan 0200).
pub fn grow_undergrowth_slot(seed: u64, slot: usize) -> Item {
    let s = mix64(seed ^ UNDERGROWTH_SALT ^ (slot as u64));
    let pal = flora_palette();
    let urows = UndergrowthRows {
        bark: pal.bark,
        bush_leaves: pal.oak_leaves,
        fern_stem: pal.fern_stem,
        fern_frond: pal.fern_frond,
        tussock_blade: pal.tussock_blade,
        tussock_plume: pal.tussock_plume,
        cushion_foliage: pal.cushion_foliage,
        cushion_bloom: pal.cushion_bloom,
    };
    let rrows = RockRows {
        primary: pal.stone_primary,
        band: pal.stone_band,
        moss: pal.moss,
    };
    let frows = FungusRows {
        cap: pal.fungus_cap_red,
        gill: pal.fungus_gill,
        stalk: pal.fungus_stalk,
        bracket: pal.fungus_bracket,
        coral: pal.fungus_coral,
        cup: pal.fungus_cup,
        glow: pal.fungus_glow,
    };
    let (mut item, weight) = match slot {
        0..3 => (
            grow_undergrowth(
                UndergrowthKind::WoodyBush,
                s,
                slot,
                urows,
                UndergrowthOverrides::default(),
            )
            .item,
            3,
        ),
        3..6 => (
            grow_undergrowth(
                UndergrowthKind::SedgeTussock,
                s,
                slot - 3,
                urows,
                UndergrowthOverrides::default(),
            )
            .item,
            3,
        ),
        6..9 => (
            grow_undergrowth(
                UndergrowthKind::WoodlandFern,
                s,
                slot - 6,
                urows,
                UndergrowthOverrides::default(),
            )
            .item,
            3,
        ),
        9..11 => (
            grow_undergrowth(
                UndergrowthKind::AlpineCushion,
                s,
                slot - 9,
                urows,
                UndergrowthOverrides::default(),
            )
            .item,
            2,
        ),
        11..13 => (
            grow_rock(
                RockKind::ErraticBoulder,
                s,
                slot - 11,
                rrows,
                RockOverrides {
                    moss_cap: true,
                    ..Default::default()
                },
            )
            .item,
            2,
        ),
        13..15 => (
            grow_rock(
                RockKind::ErraticBoulder,
                s,
                slot - 13,
                rrows,
                RockOverrides {
                    moss_cap: false,
                    ..Default::default()
                },
            )
            .item,
            2,
        ),
        // Slots 15..23: woodland & `FungalGrove` understory fungi.
        _ => grow_fungal_understory_slot(slot, s, frows, pal.fungus_cap_violet),
    };
    item.weight = weight;
    item
}

/// Builds woodland (`15..18`) and `FungalGrove`-only glowing (`18..23`, `weight = 0` outside
/// biome mixes) understory fungi slots for [`grow_undergrowth_slot`].
fn grow_fungal_understory_slot(
    slot: usize,
    s: u64,
    frows: FungusRows,
    cap_violet: MaterialId,
) -> (Item, u16) {
    match slot {
        15 => (
            grow_fungus(
                FungusForm::GilledCap,
                s,
                0,
                frows,
                FungusOverrides::default(),
            )
            .item,
            2,
        ),
        16 => (
            grow_fungus(
                FungusForm::CoralClub,
                s,
                0,
                frows,
                FungusOverrides::default(),
            )
            .item,
            2,
        ),
        17 => (
            grow_fungus(
                FungusForm::GobletCup,
                s,
                0,
                frows,
                FungusOverrides::default(),
            )
            .item,
            2,
        ),
        18..20 => {
            let glow_rows = FungusRows {
                cap: cap_violet,
                ..frows
            };
            (
                grow_fungus(
                    FungusForm::GilledCap,
                    s,
                    slot - 18,
                    glow_rows,
                    FungusOverrides {
                        height: Some(16 + (slot as u32 - 18) * 5),
                        radius: Some(8 + (slot as u32 - 18) * 3),
                        emissive_spots: true,
                        ..Default::default()
                    },
                )
                .item,
                0,
            )
        }
        20 => (
            grow_fungus(
                FungusForm::CoralClub,
                s,
                1,
                frows,
                FungusOverrides {
                    height: Some(16),
                    emissive_spots: true,
                    ..Default::default()
                },
            )
            .item,
            0,
        ),
        21 => (
            grow_fungus(
                FungusForm::GobletCup,
                s,
                1,
                frows,
                FungusOverrides {
                    height: Some(13),
                    emissive_spots: true,
                    ..Default::default()
                },
            )
            .item,
            0,
        ),
        _ => (
            grow_fungus(
                FungusForm::ShelfCluster,
                s,
                0,
                frows,
                FungusOverrides::default(),
            )
            .item,
            0,
        ),
    }
}

/// Grows one landmark `20–40 m` (`224..=392`-voxel) gilled giant mushroom (`FungalGrove`,
/// `weight = 0` outside biome mixes, Plan 0200 Phase 3).
pub fn grow_giant_mushroom(seed: u64, variant: usize) -> Item {
    let s = mix64(seed ^ FUNGAL_GIANT_SALT ^ (variant as u64));
    let pal = flora_palette();
    let rows = FungusRows {
        cap: pal.fungus_cap_violet,
        gill: pal.fungus_gill,
        stalk: pal.fungus_stalk,
        bracket: pal.fungus_bracket,
        coral: pal.fungus_coral,
        cup: pal.fungus_coral,
        glow: pal.fungus_glow,
    };
    let mut item = grow_fungus(
        FungusForm::GiantMushroom,
        s,
        variant,
        rows,
        FungusOverrides {
            emissive_spots: true,
            ..Default::default()
        },
    )
    .item
    .with_remaps(vec![
        vec![(pal.fungus_cap_violet, pal.fungus_cap_red)],
        vec![(pal.fungus_cap_violet, pal.fungus_bracket)],
        vec![(pal.fungus_cap_violet, pal.fungus_coral)],
    ]);
    item.weight = 0;
    item
}

/// Grows one sub-canopy `14–20 m` glowing gilled mushroom for `FungalGrove`'s tall layer.
pub fn grow_tall_mushroom(seed: u64, variant: usize) -> Item {
    let s = mix64(seed ^ FUNGAL_TALL_SALT ^ (variant as u64));
    let pal = flora_palette();
    let rows = FungusRows {
        cap: if variant.is_multiple_of(2) {
            pal.fungus_cap_violet
        } else {
            pal.fungus_cap_red
        },
        gill: pal.fungus_gill,
        stalk: pal.fungus_stalk,
        bracket: pal.fungus_bracket,
        coral: pal.fungus_coral,
        cup: pal.fungus_coral,
        glow: pal.fungus_glow,
    };
    let mut item = grow_fungus(
        FungusForm::GiantMushroom,
        s,
        variant,
        rows,
        FungusOverrides {
            height: Some(144 + (variant as u32 % 2) * 44),
            radius: Some(40 + (variant as u32 % 2) * 12),
            emissive_spots: true,
            ..Default::default()
        },
    )
    .item
    .with_remaps(vec![
        vec![(rows.cap, pal.fungus_bracket)],
        vec![(rows.cap, pal.fungus_coral)],
    ]);
    item.weight = 0;
    item
}

/// Attaches overlapping [`FungusForm::ShelfCluster`] brackets to a bark prefab.
fn dress_with_brackets(
    base: &Prefab,
    anchor: [i32; 3],
    seed: u64,
    is_log: bool,
) -> (Prefab, [i32; 3]) {
    let pal = flora_palette();
    let rows = FungusRows {
        cap: pal.fungus_cap_red,
        gill: pal.fungus_gill,
        stalk: pal.fungus_stalk,
        bracket: pal.fungus_bracket,
        coral: pal.fungus_coral,
        cup: pal.fungus_coral,
        glow: pal.fungus_glow,
    };
    let shelf = grow_fungus_near(
        FungusForm::ShelfCluster,
        seed ^ 0xB4AC_0001,
        0,
        rows,
        FungusOverrides {
            height: Some(10),
            radius: Some(5),
            count: Some(3),
            ..Default::default()
        },
    )
    .prefab;
    let bsz = base.size().map(|v| v as i32);
    let pad = 6i32;
    let lo = [-pad, -pad, 0];
    let size = [
        (bsz[0] + 2 * pad) as u32,
        (bsz[1] + 2 * pad) as u32,
        (bsz[2] + 4) as u32,
    ];
    let mut sparse = svet_world::grow::SparseBricks::new(lo, size);
    base.for_each_written(|l, m| {
        sparse.set([l[0] as i32, l[1] as i32, l[2] as i32], m);
    });
    let attach_pts: [[i32; 3]; 2] = if is_log {
        [
            [bsz[0] / 3, bsz[1] / 2, (bsz[2] / 2).max(1)],
            [(bsz[0] * 2) / 3, bsz[1] / 2, (bsz[2] / 2).max(1)],
        ]
    } else {
        [
            [anchor[0], anchor[1], (bsz[2] / 5).max(8)],
            [anchor[0], anchor[1], (bsz[2] * 2 / 5).max(18)],
        ]
    };
    for (idx, pt) in attach_pts.into_iter().enumerate() {
        let dir = if idx == 0 { 1 } else { -1 };
        shelf.for_each_written(|l, m| {
            let p = [
                pt[0] + dir * (l[0] as i32 - shelf.size()[0] as i32 / 2),
                pt[1] + dir * (l[1] as i32),
                pt[2] + l[2] as i32,
            ];
            if sparse.get(p).is_none() {
                sparse.set(p, m);
            }
        });
    }
    let prefab = sparse.prefab(lo, size);
    let new_anchor = [anchor[0] - lo[0], anchor[1] - lo[1], anchor[2] - lo[2]];
    (prefab, new_anchor)
}

/// Grows one bracket-dressed dead snag for `FungalGrove` (`weight = 0` outside biome mixes).
pub fn grow_bracket_snag(seed: u64, variant: usize) -> Item {
    let s = mix64(seed ^ BRACKET_SNAG_SALT ^ (variant as u64));
    let snag = grow_species(s, &TREES[2], 2, variant % TREES[2].variants);
    let (prefab, anchor) = dress_with_brackets(&snag.prefab, snag.anchor, s, false);
    let mut item = Item::new(Arc::new(prefab), anchor, 0)
        .with_far(CANOPY_RULE)
        .with_footing(4);
    if let Some(d) = snag.drape {
        item = item.with_drape(d);
    }
    item
}

/// Grows one bracket-dressed resting fallen log for `FungalGrove` (`weight = 0` outside biome mixes).
pub fn grow_bracket_log(seed: u64, variant: usize) -> Item {
    let s = mix64(seed ^ BRACKET_LOG_SALT ^ (variant as u64));
    let log = grow_log(s, variant % LOG_VARIANTS);
    let (prefab, anchor) = dress_with_brackets(&log.prefab, log.anchor, s, true);
    let lowest = lowest_z(&prefab);
    Item::new(Arc::new(prefab), [anchor[0], anchor[1], lowest - 1], 0)
        .resting()
        .with_far(CANOPY_RULE)
        .with_footing(4)
        .with_fill_materials(vec![BARK, BARK_PALE, SAPWOOD, HEARTWOOD])
}

/// Whether undergrowth slot `slot` builds its `FarCopy` under `MipRule::Half` (cushions,
/// boulders, fungi) rather than [`CANOPY_RULE`] (bushes, tussocks, ferns).
pub const fn undergrowth_uses_half_rule(slot: usize) -> bool {
    slot >= 9
}

/// Small-class grown items (43 items: 16 trees, 23 undergrowth/boulders/fungi, 4 logs) built
/// on up to `threads`.
pub fn build(seed: u64, threads: usize) -> (Vec<Item>, Vec<Item>, Vec<Item>) {
    let b = build_classes(seed, threads, false);
    (b.trees, b.shrubs, b.logs)
}

/// [`build`], and with `classes` the tall and giant rows' variants ([`species`]) plus resting
/// `Habit::Uprooted` windthrow trees in `logs`; giants are queued first so the longest jobs
/// start first.
pub fn build_classes(seed: u64, threads: usize, classes: bool) -> Built {
    let mut jobs = Vec::new();
    if classes {
        for (i, row) in species::rows_of(Class::Giant) {
            jobs.extend((0..row.variants).map(|v| Job::Class(i, v)));
        }
        jobs.extend((0..GIANT_MUSHROOM_VARIANTS).map(Job::GiantMushroom));
        for (i, row) in species::rows_of(Class::Tall) {
            jobs.extend((0..row.variants).map(|v| Job::Class(i, v)));
        }
        jobs.extend((0..TALL_MUSHROOM_VARIANTS).map(Job::TallMushroom));
    }
    for (i, sp) in TREES.iter().enumerate() {
        jobs.extend((0..sp.variants).map(|v| Job::Tree(i, v)));
    }
    if classes {
        jobs.extend((0..BRACKET_SNAG_VARIANTS).map(Job::BracketSnag));
    }
    jobs.extend((0..UNDERGROWTH_COUNT).map(Job::Shrub));
    jobs.extend((0..LOG_VARIANTS).map(Job::Log));
    if classes {
        jobs.extend((0..UPROOTED_VARIANTS).map(Job::Uprooted));
        jobs.extend((0..BRACKET_LOG_VARIANTS).map(Job::BracketLog));
    }
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<Item>> = vec![None; jobs.len()];
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads.clamp(1, jobs.len()))
            .map(|k| {
                let (jobs, next) = (&jobs, &next);
                svet_render::threads::spawn_scoped_named(s, format!("grow {k}"), move || {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&job) = jobs.get(i) else { break };
                        out.push((i, grow_job(seed, job)));
                    }
                    out
                })
            })
            .collect();
        for w in workers {
            for (i, item) in w.join().expect("a grow worker panicked") {
                built[i] = Some(item);
            }
        }
    });
    let mut out = Built::default();
    for (job, item) in jobs.iter().zip(built) {
        let item = item.expect("every job built");
        match job {
            Job::Tree(..) | Job::BracketSnag(_) => out.trees.push(item),
            Job::Shrub(_) => out.shrubs.push(item),
            Job::Log(_) | Job::Uprooted(_) | Job::BracketLog(_) => out.logs.push(item),
            Job::GiantMushroom(_) => out.giants.push(item),
            Job::TallMushroom(_) => out.tall.push(item),
            Job::Class(r, _) => match species::ROWS[*r].class {
                Class::Tall => out.tall.push(item),
                Class::Giant => out.giants.push(item),
            },
        }
    }
    out
}

fn grow_job(seed: u64, job: Job) -> Item {
    match job {
        Job::Tree(r, v) => grow_species(seed, &TREES[r], r, v),
        Job::BracketSnag(v) => grow_bracket_snag(seed, v),
        Job::Shrub(v) => grow_undergrowth_slot(seed, v),
        Job::Log(v) => grow_log(seed, v),
        Job::Uprooted(v) => grow_uprooted(seed, v),
        Job::BracketLog(v) => grow_bracket_log(seed, v),
        Job::Class(r, v) => species::grow(seed, r, v, None),
        Job::GiantMushroom(v) => grow_giant_mushroom(seed, v),
        Job::TallMushroom(v) => grow_tall_mushroom(seed, v),
    }
}

/// The palettes a small tree of row `r` of [`TREES`] may wear in place of its own.
pub const FAMILY_PALETTES: [&[[MaterialId; 3]]; 3] = [
    &[
        TALL_BROAD_LEAVES,
        COLUMNAR_LEAVES,
        BIRCH_LEAVES,
        WILLOW_LEAVES,
        OAK_LEAVES,
    ],
    &[
        TALL_CONIFER_LEAVES,
        BLUE_SPRUCE_LEAVES,
        GIANT_CONIFER_LEAVES,
        PINE_LEAVES,
        SLIM_PINE_LEAVES,
        SCRUB_PINE_LEAVES,
    ],
    &[],
];

/// Small tree items (`trees`, by row of [`TREES`] then variant) with family leaf-palette
/// remaps (`FAMILY_PALETTES`): every leaved small broadleaf or conifer maps its 3-shade
/// `LEAF_ROWS` onto each palette in its own family; bare `DeadSnag` rows carry no leaf remaps.
pub fn remap_small(_seed: u64, trees: Vec<Item>) -> Vec<Item> {
    let mut rows = TREES
        .iter()
        .enumerate()
        .flat_map(|(r, sp)| (0..sp.variants).map(move |v| (r, v)));
    trees
        .into_iter()
        .map(|item| {
            let Some((r, _v)) = rows.next() else {
                return item;
            };
            if TREES[r].tips.is_none() || FAMILY_PALETTES[r].is_empty() {
                return item;
            }
            let remaps = FAMILY_PALETTES[r]
                .iter()
                .map(|palette| {
                    vec![
                        (LEAF_ROWS[0], palette[0]),
                        (LEAF_ROWS[1], palette[1]),
                        (LEAF_ROWS[2], palette[2]),
                    ]
                })
                .collect();
            item.with_remaps(remaps)
        })
        .collect()
}

/// The hills' three layers over the built items, `extra` joining the shrub layer.
pub fn layers(
    trees: Vec<Item>,
    mut shrubs: Vec<Item>,
    logs: Vec<Item>,
    extra: Vec<Item>,
) -> Vec<Layer> {
    shrubs.extend(extra);
    vec![
        Layer {
            cell_log2: super::TREE_CELL_LOG2,
            radius: super::TREE_RADIUS,
            cross: vec![],
            items: trees,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 4,
            radius: 10,
            cross: vec![(0, 14)],
            items: shrubs,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 6,
            radius: 48,
            cross: vec![(0, 28), (1, 10)],
            items: logs,
            mixes: Vec::new(),
        },
    ]
}
