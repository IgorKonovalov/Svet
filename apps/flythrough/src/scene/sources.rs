//! Scene colour presets and per-source material/world builders extracted from `scene.rs`.

use std::sync::Arc;

use crate::showcase;
use svet_world::{Prefab, Rot, StampedSource, VoxelCoord};

use super::*;

/// The speckle's amplitude on the grass and the soil rows (ADR-0090's layer 1; the owner's
/// pick, Plan 0112 Phase 5): a 10 cm patch of grass averages many blades, so neighbours differ
/// by a few per cent.
pub const SPECKLE_FINE: f32 = 0.05;

/// The speckle's amplitude on every other preset row: the rock, the ore, the shell and the
/// showcase's palette (the owner's pick, Plan 0112 Phase 5).
pub const SPECKLE_STONE: f32 = 0.1;

/// The drift's brightness amount on every preset row (ADR-0090's layer 2; the owner's pick,
/// Plan 0112 Phase 5, "about doubled"): the factor `1 + 0.5 n` spans 0.85 to 1.15 over about
/// 90 % of the ground (the one-octave value noise `n` reads -0.31 to 0.31 between its 5th
/// and 95th percentiles) and 0.80 to 1.20 at its 1st and 99th.
pub const PRESET_DRIFT_AMOUNT: f32 = 0.5;

/// The drift's hue turn on a preset row at [`PRESET_DRIFT_AMOUNT`], in turns of the hue
/// circle, toward [`DRY_HUE_DEG`] (the sign each row's [`drift_hue_turn`] gives): about 14
/// degrees at the brightest patches.
pub const PRESET_DRIFT_HUE: f32 = 0.04;

/// The hue the drift turns a row toward, in degrees: a dry yellow.
pub const DRY_HUE_DEG: f32 = 50.0;

/// The grain's amplitude on every preset row (ADR-0090's layer 3), drawn only while
/// `color.grain` is on, which no profile turns on (the owner's pick, Plan 0112 Phase 6).
pub const PRESET_GRAIN: f32 = 0.15;

/// The AO ramp's `t_mid` and `t_high` on every preset row.
pub const PRESET_RAMP_T: [f32; 2] = [0.35, 0.8];

/// The drift's signed hue turn for a row of albedo `a`: [`PRESET_DRIFT_HUE`] toward
/// [`DRY_HUE_DEG`] the short way round the hue circle (positive turns red toward green), none
/// for a grey albedo or one more than 90 degrees from the dry hue (a blue gem does not dry).
pub fn drift_hue_turn(a: [f32; 3]) -> f32 {
    let [r, g, b] = a;
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    if hi - lo < 1e-3 {
        return 0.0;
    }
    let d = hi - lo;
    let h = if hi == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let to = (DRY_HUE_DEG - h + 540.0).rem_euclid(360.0) - 180.0;
    if to.abs() > 90.0 || to == 0.0 {
        0.0
    } else {
        PRESET_DRIFT_HUE.copysign(to)
    }
}

/// The colour rows the fly-through sets while a colour layer is on (`--color-speckle`,
/// `--color-drift`, `--color-ramp`, `--color-grain`, the menu's `voxel color` row), at the
/// owner's picks: on the showcase every row of [`showcase_materials`] after air, on the
/// outdoor hills `outdoor::GRASS`, `outdoor::SOIL`, `cave::ROCK`, the species' rows
/// ([`SPECIES_ROWS`]; their leaves fine, their barks stone) and the ground rows
/// ([`GROUND_ROWS`], fine), in the cave `cave::ROCK`, `cave::ORE` and `cave::SHELL`, then the
/// ore's dim and beacon rows when `table` holds them (`cave::OreKinds::three`); none on
/// another source. Each row has a seed of its own, the
/// speckle at [`SPECKLE_FINE`] on the grass, the soil and the leaves and [`SPECKLE_STONE`] on
/// the rest,
/// the drift at [`PRESET_DRIFT_AMOUNT`] with the hue turn of [`drift_hue_turn`], an AO ramp
/// from `table`'s albedo (bright the albedo, mid 0.7 of it, dark 0.35 of it toward a damp
/// green) at [`PRESET_RAMP_T`], and the grain at [`PRESET_GRAIN`]; a row `table` lacks reads
/// an albedo of 0.5. The menu's amounts apply over these (`crate::hud::drawn_rows`).
pub fn color_preset(
    mode: crate::cli::RunMode,
    table: &MaterialTable,
) -> Vec<(MaterialId, svet_render::settings::MaterialColor)> {
    use crate::cli::RunMode;
    let ids: Vec<MaterialId> = match mode {
        RunMode::Showcase | RunMode::Crystals => (1..=showcase::SAPPHIRE).collect(),
        RunMode::Outdoor => {
            let first = usize::from(crate::outdoor::LEAF_3) + 1;
            let n = SPECIES_ROWS.len() + GROUND_ROWS.len() + EXTRA_SPECIES_ROWS.len() + 12;
            let species = (first..first + n).map(|m| m as MaterialId);
            [crate::outdoor::GRASS, crate::outdoor::SOIL, cave::ROCK]
                .into_iter()
                .chain(species)
                .collect()
        }
        RunMode::Mountains => {
            let (_, mats) = mountain_materials();
            let first = usize::from(crate::outdoor::LEAF_3) + 1;
            let n = SPECIES_ROWS.len() + GROUND_ROWS.len() + EXTRA_SPECIES_ROWS.len() + 12;
            let species = (first..first + n).map(|m| m as MaterialId);
            [
                mats.bedrock,
                mats.rock_warm,
                mats.scree,
                mats.gravel,
                mats.cobble,
                mats.snow,
                mats.ice,
                mats.meadow,
            ]
            .into_iter()
            .chain(species)
            .collect()
        }
        RunMode::Cave => {
            let mut ids = vec![cave::ROCK, cave::ORE, cave::SHELL];
            if let Some(k) = cave::OreKinds::three(table) {
                ids.extend([k.ids[0], k.ids[2]]);
            }
            ids
        }
        RunMode::NotreDame => match ::notre_dame::Rows::from_table(table) {
            Ok(r) => vec![
                r.ashlar, r.trim, r.plinth, r.cobble, r.quay, r.slate, r.park,
            ],
            Err(_) => Vec::new(),
        },
        RunMode::Nepal => crate::nepal::color_ids(table),
        _ => Vec::new(),
    };
    let fine = |m: MaterialId| {
        if mode == RunMode::Mountains {
            let (_, mats) = mountain_materials();
            return [mats.snow, mats.ice, mats.meadow, mats.gravel].contains(&m)
                || crate::outdoor::is_leaf(m);
        }
        (mode == RunMode::Outdoor
            && ([crate::outdoor::GRASS, crate::outdoor::SOIL].contains(&m)
                || crate::outdoor::is_leaf(m)
                || crate::outdoor::is_ground(m)))
            || (mode == RunMode::NotreDame && table.get(m).is_some_and(|row| row.name == "nd-park"))
            || (mode == RunMode::Nepal && crate::nepal::is_fine_material(table, m))
    };
    ids.into_iter()
        .map(|m| {
            let a = table.get(m).map_or([0.5; 3], |r| r.albedo);
            let row = svet_render::settings::MaterialColor {
                seed: 0x9E37 * u32::from(m) + 1,
                speckle: if fine(m) { SPECKLE_FINE } else { SPECKLE_STONE },
                drift: [drift_hue_turn(a), PRESET_DRIFT_AMOUNT],
                ramp: [
                    [a[0] * 0.3, a[1] * 0.35, a[2] * 0.25],
                    a.map(|c| c * 0.7),
                    a,
                ],
                ramp_t: PRESET_RAMP_T,
                grain: PRESET_GRAIN,
            };
            (m, row)
        })
        .collect()
}

/// `table` (the cave's four rows after air) with the castle's rows appended at
/// `castle::MATERIAL_BASE` on, as its material file lists them (`castle::material_file`):
/// stone, trim, slate, wood and iron, the six emitting glass hues, the torch and the candle.
/// None is indestructible, so a dig into the castle is an ordinary edit.
pub fn castle_materials(table: &MaterialTable) -> MaterialTable {
    assert_eq!(
        table.len(),
        usize::from(castle::MATERIAL_BASE),
        "the castle's rows follow the cave's"
    );
    with_castle_rows(table)
}

/// The outdoor hills' table with the ore emissive and the castle's rows
/// ([`castle_materials`]') after it: `--source outdoor --castle`'s, its castle stone row
/// [`castle::stone_row`].
pub fn outdoor_castle_materials() -> MaterialTable {
    with_castle_rows(&with_emissive_ore(&outdoor_materials()))
}

/// `table` with the castle's file's rows appended in its order, each at the id its palette
/// index maps to, resolving named `debris` links into the composed table.
fn with_castle_rows(table: &MaterialTable) -> MaterialTable {
    let mut t = table.clone();
    let stone = t.len() as MaterialId;
    let file = castle::material_file();
    let target_id = |name: &str| -> Option<MaterialId> {
        (1..table.len())
            .find(|&idx| table.get(idx as MaterialId).is_some_and(|r| r.name == name))
            .map(|idx| idx as MaterialId)
            .or_else(|| {
                file.rows
                    .iter()
                    .zip(castle::ROW_INDICES)
                    .find(|(r, _)| r.name == name)
                    .map(|(_, idx)| castle::material_from(stone, idx))
            })
    };
    for (row, i) in file.rows.iter().zip(castle::ROW_INDICES) {
        let mut m = row.clone();
        m.debris = file
            .debris_name(row)
            .and_then(target_id)
            .unwrap_or(svet_world::AIR);
        assert_eq!(t.push(m), castle::material_from(stone, i));
    }
    t
}

/// The hall in the cave of `seed` with the castle's placements (from `castle::castle_prefabs`)
/// written over it. Each `Arc` is moved in, so a prefab's unrotated copy is freed as its
/// rotated one is made.
pub fn hall_castle_source(
    seed: u64,
    placements: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
) -> StampedSource<cave::HallSource> {
    StampedSource::new(cave::HallSource::new(seed), placements)
}

/// `base` with the castle's `placements` (from `castle::castle_prefabs_on` at `site`, in a
/// table whose castle stone row is `stone`) written over it, after the site's
/// `castle::Site::clear_box` is cleared to air (its sides banked by
/// `castle::Site::clear_bank`) and its `castle::Site::fill_box` filled with the castle's
/// stone.
pub fn castle_stamped<S: svet_world::WorldSource>(
    base: S,
    site: &castle::Site,
    stone: MaterialId,
    placements: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
) -> StampedSource<crate::structures::ClearedSource<S>> {
    let (lo, hi) = site.clear_box();
    let fill = site.fill_box().map(|(lo, hi)| (lo, hi, stone));
    StampedSource::new(
        crate::structures::ClearedSource {
            base,
            lo,
            hi,
            fill,
            bank: site.clear_bank(),
        },
        placements,
    )
}

/// `table` with the ore's dim and beacon rows ([`cave::ORE_KIND_ROWS`]) appended, in the
/// ore's albedo and, as `table`'s ore, without emission: the table a three-kind save replays
/// with ([`crate::replay_file`]).
pub fn with_ore_kind_rows(table: &MaterialTable) -> MaterialTable {
    let mut t = table.clone();
    let albedo = table
        .get(cave::ORE)
        .map_or([0.72, 0.45, 0.20], |m| m.albedo);
    for name in cave::ORE_KIND_ROWS {
        t.push(Material {
            albedo,
            ..Material::named(name)
        });
    }
    t
}

/// The ore's emission under `--emissive-ore on`: an orange glow, radiance per channel.
pub const ORE_EMISSION: [f32; 3] = [1.6, 0.9, 0.35];

/// The dim ore's emission (`ore dim`, `--ore-kinds three`): a quarter of [`ORE_EMISSION`].
pub const ORE_DIM_EMISSION: [f32; 3] = [0.4, 0.225, 0.0875];

/// The beacon ore's emission (`ore beacon`, `--ore-kinds three`): twelve times
/// [`ORE_EMISSION`].
pub const ORE_BEACON_EMISSION: [f32; 3] = [19.2, 10.8, 4.2];

/// `table` with the ore row emitting [`ORE_EMISSION`] and, where `table` holds them, the rows
/// named [`cave::ORE_KIND_ROWS`] emitting [`ORE_DIM_EMISSION`] and [`ORE_BEACON_EMISSION`]:
/// the fly-through's table unless `--emissive-ore off`.
pub fn with_emissive_ore(table: &MaterialTable) -> MaterialTable {
    let mut t = MaterialTable::new();
    for (id, row) in table.rows().iter().enumerate().skip(1) {
        let mut m = row.clone();
        if id == usize::from(cave::ORE) {
            m.emission = ORE_EMISSION;
        } else if m.name == cave::ORE_KIND_ROWS[0] {
            m.emission = ORE_DIM_EMISSION;
        } else if m.name == cave::ORE_KIND_ROWS[1] {
            m.emission = ORE_BEACON_EMISSION;
        }
        assert_eq!(usize::from(t.push(m)), id);
    }
    t
}

/// The showcase's crystal emission: cyan, radiance per channel.
pub const CRYSTAL_EMISSION: [f32; 3] = [0.14, 0.64, 0.8];

/// The showcase's amethyst emission: a dim violet.
pub const AMETHYST_EMISSION: [f32; 3] = [0.3, 0.1, 0.55];

/// The showcase's ember emission: deep red.
pub const EMBER_EMISSION: [f32; 3] = [1.0, 0.12, 0.03];

/// The showcase's amber emission: the cave ore's orange, [`ORE_EMISSION`], at three times its
/// radiance, so the hall's ores pass the bloom's knee at the hall shot's manual exposure (Plan
/// 0119 Phase 4b).
pub const AMBER_EMISSION: [f32; 3] = [4.8, 2.7, 1.05];

/// The showcase's rows at the cave's ids and under its names: a pale tan-pink `rock` the
/// glowing rows tint at `cave::ROCK`, an `ore` emitting [`AMBER_EMISSION`] at `cave::ORE`, then
/// the cave's shell and rubble.
pub fn showcase_base_materials() -> MaterialTable {
    let cave = cave_materials();
    let mut t = MaterialTable::new();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    assert_eq!(t.push(row("rock", [0.74, 0.66, 0.60])), cave::ROCK);
    let amber = Material {
        roughness: 0.3,
        metallic: 0.75,
        emission: AMBER_EMISSION,
        ..row("ore", [0.72, 0.45, 0.20])
    };
    assert_eq!(t.push(amber), cave::ORE);
    for id in [cave::SHELL, RUBBLE] {
        let m = cave.get(id).expect("the cave's row").clone();
        assert_eq!(t.push(m), id);
    }
    t
}

/// `table` (four rows after air) with the showcase's seven emissive rows appended from
/// `showcase::CRYSTAL` on: crystal, amethyst, ember, jade, citrine, rose and sapphire, each
/// with the table's rock's acoustics.
pub fn with_showcase_rows(table: &MaterialTable) -> MaterialTable {
    let mut t = table.clone();
    assert_eq!(
        t.len(),
        usize::from(showcase::CRYSTAL),
        "the showcase's rows follow the cave's"
    );
    let acoustic = t.get(cave::ROCK).map_or([0.0; 3], |r| r.acoustic);
    let row = |name: &str, albedo: [f32; 3], roughness: f32, emission: [f32; 3]| Material {
        albedo,
        roughness,
        emission,
        acoustic,
        ..Material::named(name)
    };
    let rows = [
        (
            showcase::CRYSTAL,
            row("crystal", [0.35, 0.75, 0.85], 0.16, CRYSTAL_EMISSION),
        ),
        (
            showcase::AMETHYST,
            row("amethyst", [0.45, 0.25, 0.60], 0.16, AMETHYST_EMISSION),
        ),
        (
            showcase::EMBER,
            row("ember", [0.60, 0.22, 0.10], 0.55, EMBER_EMISSION),
        ),
        (
            showcase::JADE,
            row("jade", [0.30, 0.80, 0.42], 0.16, [0.18, 0.85, 0.3]),
        ),
        (
            showcase::CITRINE,
            row("citrine", [0.85, 0.75, 0.30], 0.16, [0.75, 0.6, 0.12]),
        ),
        (
            showcase::ROSE,
            row("rose", [0.80, 0.30, 0.60], 0.16, [0.85, 0.14, 0.5]),
        ),
        (
            showcase::SAPPHIRE,
            row("sapphire", [0.25, 0.35, 0.85], 0.16, [0.12, 0.28, 1.0]),
        ),
    ];
    for (id, m) in rows {
        assert_eq!(t.push(m), id);
    }
    t
}

/// The showcase's table: [`showcase_base_materials`] and the seven emissive rows of
/// [`with_showcase_rows`].
pub fn showcase_materials() -> MaterialTable {
    with_showcase_rows(&showcase_base_materials())
}

/// The alpine mountains' material table (`--source mountains`, Plan 0166): starts from
/// [`outdoor_materials`] so all Plan 0188 grown whorled conifers keep their exact material IDs,
/// then appends the nine alpine rock, scree, gravel, cobble, snow, firn, meadow and optical
/// `LIQUID` glacial lake water rows.
pub fn mountain_materials() -> (MaterialTable, terrain::MountainMaterials) {
    let mut t = outdoor_materials();
    let row = |name: &str, albedo: [f32; 3], roughness: f32| Material {
        albedo,
        roughness,
        ..Material::named(name)
    };
    let bedrock = t.push(row("alpine rock", [0.16, 0.15, 0.14], 0.92));
    let rock_warm = t.push(row("alpine cliff", [0.23, 0.19, 0.16], 0.90));
    let scree = t.push(row("scree", [0.20, 0.18, 0.16], 0.95));
    let gravel = t.push(row("gravel", [0.33, 0.29, 0.24], 0.92));
    let cobble = t.push(row("cobble", [0.12, 0.11, 0.10], 0.85));
    let snow = t.push(row("snow", [0.84, 0.87, 0.90], 0.80));
    let ice = t.push(row("firn", [0.58, 0.69, 0.80], 0.68));
    let meadow = t.push(row("alpine meadow", [0.06, 0.13, 0.05], 0.95));
    let water = t.push(Material {
        albedo: [0.05, 0.14, 0.19],
        roughness: 0.06,
        flags: MaterialFlags::TRANSLUCENT | MaterialFlags::LIQUID,
        liquid: Some(svet_world::LiquidOptics {
            absorption_m: [0.36, 0.13, 0.08],
            scattering_m: 0.025,
            ior: 1.333,
            wave_scale: 0.70,
        }),
        ..Material::named("glacial water")
    });
    (
        t,
        terrain::MountainMaterials {
            bedrock,
            rock_warm,
            scree,
            gravel,
            cobble,
            snow,
            ice,
            meadow,
            water,
        },
    )
}

pub use crate::mountains::MountainForest;
