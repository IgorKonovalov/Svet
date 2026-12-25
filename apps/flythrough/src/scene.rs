//! The scenes' fixed parts: the rigs' poses and cameras, the material tables, and the
//! residency and mirror budgets the streamed and bounded worlds run under.

use crate::castle;
use crate::cave;
use crate::logic::RUBBLE;
use crate::showcase;
use std::sync::Arc;
use svet_audio::Listener;
use svet_render::Camera;

use svet_world::{
    Material, MaterialFlags, MaterialId, MaterialTable, Prefab, Rot, StampedSource, VoxelCoord,
    stream::Residency,
};

/// A still camera on the bounded level (seed 1), with the manual exposure the stillness and
/// settle rigs pin it at. `--level --pose NAME` starts the fly-through there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub name: &'static str,
    pub position: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub exposure: f32,
}

/// Facing the wall where the lamp-off patches were first counted. The exposure is the eye's
/// adapted value after 600 frames with the lamp on and 900 off at 192 x 108.
pub const PATCH_POSE: Pose = Pose {
    name: "patch",
    position: [676.2, 514.8, 193.1],
    yaw_deg: 59.0,
    pitch_deg: -9.7,
    exposure: 10.9624,
};

/// Out from an ore vein along its normal, looking at it, at its eye's adapted value, read the
/// same way.
pub const VEIN_POSE: Pose = Pose {
    name: "vein",
    position: [727.5, 644.3, 208.5],
    yaw_deg: 153.4,
    pitch_deg: 0.0,
    exposure: VEIN_EXPOSURE,
};

/// `VEIN_POSE`'s adapted exposure.
pub const VEIN_EXPOSURE: f32 = 5.3720;

/// Far from the spawn, in chunk [18, 15, 3], where the owner judged the brick level at the
/// position the HUD read (1191.5 1013.9 240.4); the heading is the flight's from `VEIN_POSE`, out
/// along the cave, a little up toward the wall and its ceiling lamp. Not a rig's pose.
pub const FAR_POSE: Pose = Pose {
    name: "far",
    position: [1191.5, 1013.9, 240.4],
    yaw_deg: 38.6,
    pitch_deg: 10.0,
    exposure: VEIN_EXPOSURE,
};

/// Out from the beacon vein nearest the level's spawn (under the default three ore kinds) that
/// a straight line of air leaves for 30 m: 10 m from the beacon's light (peak `[46, 47, 17]`,
/// the light just out of the vein's face at 733.5 751.5 272.5), looking back at it turned 10
/// degrees aside so a dim and an ordinary vein share the view.
pub const BEACON_POSE: Pose = Pose {
    name: "beacon",
    position: [749.8, 659.0, 306.7],
    yaw_deg: 90.0,
    pitch_deg: -20.0,
    exposure: VEIN_EXPOSURE,
};

/// On [`BEACON_POSE`]'s line 30 m from the light, past the baked light's radius (the line's air
/// ends 2 m farther), facing the light: `--glide 20` flies to `BEACON_POSE`'s point in 10 s.
pub const BEACON_FAR_POSE: Pose = Pose {
    name: "beacon-far",
    position: [781.1, 481.7, 372.2],
    yaw_deg: 100.0,
    pitch_deg: -20.0,
    exposure: VEIN_EXPOSURE,
};

/// The poses the rigs read, by name.
pub const POSES: [Pose; 2] = [VEIN_POSE, PATCH_POSE];

/// The start of the settle rig's flight to `VEIN_POSE` (`VEIN_FLIGHT` in its support), facing
/// along it: 180 voxels to the vein pose, which `--glide 30` flies in 360 frames. Not a rig's pose.
pub const VEIN_FLIGHT_POSE: Pose = Pose {
    name: "vein-flight",
    position: [882.7914, 733.9575, 192.81197],
    yaw_deg: 210.0,
    pitch_deg: 5.0,
    exposure: VEIN_EXPOSURE,
};

/// The poses `--pose` takes: the rigs', [`FAR_POSE`], the flight's and the beacon's two.
pub const START_POSES: [Pose; 6] = [
    VEIN_POSE,
    PATCH_POSE,
    FAR_POSE,
    VEIN_FLIGHT_POSE,
    BEACON_POSE,
    BEACON_FAR_POSE,
];

impl Pose {
    /// The pose `--pose` names `name`, if any.
    pub fn named(name: &str) -> Option<Pose> {
        START_POSES.into_iter().find(|p| p.name == name)
    }

    pub fn camera(&self) -> Camera {
        Camera {
            position: self.position.into(),
            yaw: self.yaw_deg.to_radians(),
            pitch: self.pitch_deg.to_radians(),
            vfov: 70f32.to_radians(),
        }
    }
}

/// The fly-through's residency defaults (Plan 0002): full detail to 16 chunks (102 m), mips
/// to 24 (154 m), one chunk of hysteresis.
pub const RESIDENCY: Residency = Residency {
    r_full: 16,
    r_lod: 24,
    hysteresis: 1,
    clip: None,
};

/// The side of the mirror window that holds a residency: `2 (r_lod + h) + 1` chunks.
pub fn window_side(r: Residency) -> i32 {
    2 * (r.r_lod.max(r.r_full) + r.hysteresis) + 1
}

// The radius rule's restore line: the streamed mirror's records are sized so their occupancy
// stays under it.
pub use svet_runtime::streaming::PRESSURE_LOW;

/// Records the streamed mirror reserves for residency `r`: the chunks one focus can keep,
/// `chunks_in_ball(max(r_lod, r_full) + h)`, over [`PRESSURE_LOW`] (as `* 10 / 7`, rounded
/// up), so the record term of the pressure stays under the restore line while the streamer
/// keeps its radius. 93 239 at the defaults.
pub fn stream_record_chunks(r: Residency) -> u64 {
    let ball = svet_world::stream::chunks_in_ball(r.r_lod.max(r.r_full) + r.hysteresis);
    (ball * 10).div_ceil(7)
}

/// The mirror budget of the streamed cave unless `--mirror-budget` sets one: the world line
/// of `nfr.md` §3, 3 GiB, of which the residency's records take their share.
pub const STREAM_MIRROR_BUDGET: u64 = svet_render::GpuWorldConfig::DEFAULT_BUDGET_BYTES;

/// The pool units the bounded level `world` needs ([`svet_render::MirrorBudget::for_world`],
/// dig headroom included).
pub fn level_pool_units(world: &svet_world::World) -> u64 {
    svet_render::MirrorBudget::for_world(world).pool_units
}

/// The mirror budget of the bounded level unless `--mirror-budget` sets one: the pool
/// [`level_pool_units`] needs and a record for each of its `chunks`, sized from the world it
/// loads rather than the streamed default.
pub fn level_mirror_budget(world: &svet_world::World, chunks: u64) -> u64 {
    svet_render::MirrorBudget::for_world(world).budget_bytes(chunks)
}

/// The audio listener for `camera`: its position (voxel units), its forward and its up. The
/// mixer derives the listener's right as `forward x up`, which is the camera's right
/// (`forward x Z`), so a source on the right of the screen plays on the right channel.
pub fn listener(camera: &Camera) -> Listener {
    let (forward, _, up) = camera.basis();
    Listener {
        position: camera.position.to_array(),
        forward: forward.to_array(),
        up: up.to_array(),
    }
}

/// A camera at `eye` looking at `target` (voxel units), 70 degrees vertical field of view.
pub fn camera_looking_at(eye: [f32; 3], target: [f32; 3]) -> Camera {
    let d = [0, 1, 2].map(|k| target[k] - eye[k]);
    let len = d.iter().map(|v| v * v).sum::<f32>().sqrt();
    Camera {
        position: eye.into(),
        yaw: d[1].atan2(d[0]),
        pitch: (d[2] / len).asin(),
        vfov: 70f32.to_radians(),
    }
}

/// The cave's table: air, rock, ore, the indestructible shell (at the ids `cave` uses), and
/// [`RUBBLE`]. It lives here rather than in `cave.rs` so that file stays free of floating point.
pub fn cave_materials() -> MaterialTable {
    let mut t = MaterialTable::new();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    assert_eq!(t.push(row("rock", [0.42, 0.38, 0.34])), cave::ROCK);
    assert_eq!(t.push(row("ore", [0.72, 0.45, 0.20])), cave::ORE);
    let mut shell = row("shell", [0.12, 0.12, 0.14]);
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    assert_eq!(t.push(shell), cave::SHELL);
    assert_eq!(t.push(row("rubble", [0.36, 0.33, 0.30])), RUBBLE);
    t
}

/// The outdoor source's table (`outdoor::OutdoorSource`): [`cave_materials`] with `grass` and
/// `soil` appended at `outdoor::GRASS` and `outdoor::SOIL`, then the trees' `bark` and `leaf`
/// at `outdoor::BARK` and `outdoor::LEAF`, then `leaf 2` and `leaf 3` at `outdoor::LEAF_2`
/// and `outdoor::LEAF_3`, so every earlier id keeps its meaning.
pub fn outdoor_materials() -> MaterialTable {
    let mut t = cave_materials();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    assert_eq!(
        t.push(row("grass", [0.18, 0.32, 0.10])),
        crate::outdoor::GRASS
    );
    assert_eq!(
        t.push(row("soil", [0.30, 0.22, 0.15])),
        crate::outdoor::SOIL
    );
    assert_eq!(
        t.push(row("bark", [0.25, 0.17, 0.11])),
        crate::outdoor::BARK
    );
    assert_eq!(
        t.push(row("leaf", [0.12, 0.26, 0.08])),
        crate::outdoor::LEAF
    );
    assert_eq!(
        t.push(row("leaf 2", [0.17, 0.30, 0.07])),
        crate::outdoor::LEAF_2
    );
    assert_eq!(
        t.push(row("leaf 3", [0.09, 0.22, 0.11])),
        crate::outdoor::LEAF_3
    );
    for (i, (name, albedo)) in SPECIES_ROWS
        .iter()
        .chain(&GROUND_ROWS)
        .chain(&EXTRA_SPECIES_ROWS)
        .enumerate()
    {
        assert_eq!(
            usize::from(t.push(row(name, *albedo))),
            usize::from(crate::outdoor::LEAF_3) + 1 + i
        );
    }
    t
}

/// The region kinds' ground rows after the species' (`outdoor::NEEDLES`, `outdoor::MOSS`,
/// `outdoor::DRY_GRASS`, `outdoor::FLOWER_YELLOW`, `outdoor::FLOWER_VIOLET`): first guesses
/// for the owner's window.
pub const GROUND_ROWS: [(&str, [f32; 3]); 5] = [
    ("needles", [0.27, 0.18, 0.10]),
    ("moss", [0.12, 0.27, 0.08]),
    ("dry grass", [0.36, 0.34, 0.16]),
    ("flower yellow", [0.80, 0.72, 0.30]),
    ("flower violet", [0.70, 0.62, 0.78]),
];

/// Additional pine and broadleaf species' leaf palettes appended after [`GROUND_ROWS`]
/// (`outdoor::PINE_LEAVES` through `outdoor::BLUE_SPRUCE_LEAVES`, Plan 0159).
pub const EXTRA_SPECIES_ROWS: [(&str, [f32; 3]); 21] = [
    ("scots pine leaf 1", [0.07, 0.18, 0.09]),
    ("scots pine leaf 2", [0.09, 0.21, 0.10]),
    ("scots pine leaf 3", [0.05, 0.14, 0.08]),
    ("lodgepole pine leaf 1", [0.09, 0.20, 0.07]),
    ("lodgepole pine leaf 2", [0.12, 0.23, 0.08]),
    ("lodgepole pine leaf 3", [0.07, 0.16, 0.06]),
    ("scrub pine leaf 1", [0.13, 0.20, 0.10]),
    ("scrub pine leaf 2", [0.16, 0.23, 0.11]),
    ("scrub pine leaf 3", [0.10, 0.16, 0.09]),
    ("birch leaf 1", [0.22, 0.34, 0.08]),
    ("birch leaf 2", [0.29, 0.36, 0.09]),
    ("birch leaf 3", [0.17, 0.28, 0.07]),
    ("willow leaf 1", [0.16, 0.28, 0.13]),
    ("willow leaf 2", [0.20, 0.32, 0.15]),
    ("willow leaf 3", [0.12, 0.23, 0.11]),
    ("oak leaf 1", [0.10, 0.22, 0.06]),
    ("oak leaf 2", [0.15, 0.24, 0.06]),
    ("oak leaf 3", [0.07, 0.17, 0.05]),
    ("blue spruce leaf 1", [0.10, 0.23, 0.21]),
    ("blue spruce leaf 2", [0.15, 0.29, 0.26]),
    ("blue spruce leaf 3", [0.07, 0.18, 0.17]),
];

/// The species' rows appended after `leaf 3` ([`outdoor_materials`]): five palettes of three
/// leaf rows (at `outdoor::TALL_BROAD_LEAVES` on, in `outdoor::SPECIES_LEAVES`' order), then
/// four barks (`outdoor::BARK_DARK`, `BARK_PALE`, `BARK_GRAY`, `BARK_RED`). First guesses for
/// the owner's window.
pub const SPECIES_ROWS: [(&str, [f32; 3]); 19] = [
    ("tall broadleaf leaf 1", [0.10, 0.24, 0.07]),
    ("tall broadleaf leaf 2", [0.14, 0.28, 0.08]),
    ("tall broadleaf leaf 3", [0.08, 0.20, 0.06]),
    ("tall conifer leaf 1", [0.06, 0.16, 0.09]),
    ("tall conifer leaf 2", [0.07, 0.19, 0.11]),
    ("tall conifer leaf 3", [0.05, 0.14, 0.08]),
    ("columnar leaf 1", [0.20, 0.32, 0.08]),
    ("columnar leaf 2", [0.24, 0.34, 0.09]),
    ("columnar leaf 3", [0.17, 0.29, 0.07]),
    ("giant broadleaf leaf 1", [0.11, 0.25, 0.10]),
    ("giant broadleaf leaf 2", [0.13, 0.22, 0.06]),
    ("giant broadleaf leaf 3", [0.16, 0.27, 0.12]),
    ("giant conifer leaf 1", [0.07, 0.17, 0.07]),
    ("giant conifer leaf 2", [0.09, 0.20, 0.08]),
    ("giant conifer leaf 3", [0.06, 0.15, 0.06]),
    ("bark dark", [0.18, 0.14, 0.11]),
    ("bark pale", [0.62, 0.60, 0.55]),
    ("bark grey", [0.30, 0.27, 0.22]),
    ("bark red", [0.38, 0.18, 0.10]),
];

/// How the outdoor testbed's `leaf` shadows (`--leaf-shadow`): a light's shadow ray stops at a
/// brick holding leaves (the renderer's `SHADOW_AS_BRICK` style), or at a leaf voxel, or the
/// key and sky rays pass the leaves attenuated by their path through them (`SHADOW_ABSORB`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeafShadow {
    /// The canopy shadows as its bricks: no sun fleck through it.
    Brick,
    /// The canopy shadows voxel by voxel. The default.
    #[default]
    Voxel,
    /// The canopy transmits the sun and the sky by `exp(-sigma x)` over the path `x` through
    /// its leaf voxels, sigma [`LEAF_SIGMA`].
    Absorb,
}

/// The leaf's shadow absorption under [`LeafShadow::Absorb`], a voxel: a guess, about 5 %
/// through 20 voxels of leaves.
pub const LEAF_SIGMA: f32 = 0.15;

impl LeafShadow {
    pub const ALL: [Self; 3] = [Self::Brick, Self::Voxel, Self::Absorb];

    pub fn name(self) -> &'static str {
        match self {
            Self::Brick => "brick",
            Self::Voxel => "voxel",
            Self::Absorb => "absorb",
        }
    }

    /// The banner's words after the sky rays: `leaf shadow brick, `, and none for the default
    /// (the outdoor start banner is at its row cap).
    pub fn words(self) -> &'static str {
        match self {
            Self::Brick => "leaf shadow brick, ",
            Self::Voxel => "",
            Self::Absorb => "leaf shadow absorb, ",
        }
    }
}

/// The renderer's style words for [`outdoor_materials`] (`Frame::set_material_styles`):
/// `SHADOW_AS_BRICK` on every row of `outdoor::ALL_LEAF_ROWS` under [`LeafShadow::Brick`],
/// `shadow_absorb(LEAF_SIGMA)` under [`LeafShadow::Absorb`], and `SMOOTH_NORMAL` when
/// `smooth_foliage` is set (`Profile::Rich` only, ADR-0090, Plan 0159). Never sets any style
/// bit on rock, bark, soil, or masonry.
pub fn outdoor_styles_for(leaf: LeafShadow, smooth_foliage: bool) -> Vec<u32> {
    let shadow = match leaf {
        LeafShadow::Brick => svet_render::settings::SHADOW_AS_BRICK,
        LeafShadow::Absorb => svet_render::settings::shadow_absorb(LEAF_SIGMA),
        LeafShadow::Voxel => 0,
    };
    let smooth = if smooth_foliage {
        svet_render::settings::SMOOTH_NORMAL
    } else {
        0
    };
    let word = shadow | smooth;
    if word == 0 {
        return Vec::new();
    }
    let rows = crate::outdoor::ALL_LEAF_ROWS;
    let mut v = vec![0; rows.iter().map(|&m| usize::from(m)).max().unwrap_or(0) + 1];
    for m in rows {
        v[usize::from(m)] = word;
    }
    v
}

/// [`outdoor_styles_for`] without smooth foliage normals.
pub fn outdoor_styles(leaf: LeafShadow) -> Vec<u32> {
    outdoor_styles_for(leaf, false)
}

/// The castle's foliage palette indices whose bricks absorb sun and sky rays rather than
/// escalating to 80 cm coarse shadow blocks past `SUN_3D_ESCALATE_M`: palm fronds, cypress
/// needles, and bougainvillea blossoms.
pub const CASTLE_FOLIAGE_INDICES: [u8; 3] = [castle::PALM_FROND, castle::CYPRESS, castle::BLOOM];

/// [`outdoor_styles_for`] extended with the castle's foliage rows (`CASTLE_FOLIAGE_INDICES`)
/// in a table whose castle stone row is `stone` (`outdoor_castle_materials`): assigns
/// `SHADOW_ABSORB` (or `SHADOW_AS_BRICK` under [`LeafShadow::Brick`]) to the castle's palms,
/// cypresses and bougainvillea so tall canopies keep soft voxel-level shadows instead of
/// escalating to 80 cm bricks, plus `SMOOTH_NORMAL` when `smooth_foliage` is set
/// (`Profile::Rich`). Never sets style bits on stone, limestone, bark, earth or masonry.
pub fn outdoor_castle_styles_for(
    leaf: LeafShadow,
    smooth_foliage: bool,
    stone: MaterialId,
) -> Vec<u32> {
    let mut v = outdoor_styles_for(leaf, smooth_foliage);
    let shadow = match leaf {
        LeafShadow::Brick => svet_render::settings::SHADOW_AS_BRICK,
        LeafShadow::Voxel | LeafShadow::Absorb => svet_render::settings::shadow_absorb(LEAF_SIGMA),
    };
    let smooth = if smooth_foliage {
        svet_render::settings::SMOOTH_NORMAL
    } else {
        0
    };
    let word = shadow | smooth;
    let ids = CASTLE_FOLIAGE_INDICES.map(|i| castle::material_from(stone, i));
    let need = ids.iter().map(|&m| usize::from(m) + 1).max().unwrap_or(0);
    if v.len() < need {
        v.resize(need, 0);
    }
    for m in ids {
        v[usize::from(m)] = word;
    }
    v
}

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
        RunMode::Showcase => (1..=showcase::SAPPHIRE).collect(),
        RunMode::Outdoor => {
            let first = usize::from(crate::outdoor::LEAF_3) + 1;
            let n = SPECIES_ROWS.len() + GROUND_ROWS.len() + EXTRA_SPECIES_ROWS.len();
            let species = (first..first + n).map(|m| m as MaterialId);
            [crate::outdoor::GRASS, crate::outdoor::SOIL, cave::ROCK]
                .into_iter()
                .chain(species)
                .collect()
        }
        RunMode::Mountains => {
            let (_, mats) = mountain_materials();
            let first = usize::from(crate::outdoor::LEAF_3) + 1;
            let n = SPECIES_ROWS.len() + GROUND_ROWS.len() + EXTRA_SPECIES_ROWS.len();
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
        _ => Vec::new(),
    };
    let fine = |m: MaterialId| {
        if mode == RunMode::Mountains {
            let (_, mats) = mountain_materials();
            return [mats.snow, mats.ice, mats.meadow, mats.gravel].contains(&m)
                || crate::outdoor::is_leaf(m);
        }
        mode == RunMode::Outdoor
            && ([crate::outdoor::GRASS, crate::outdoor::SOIL].contains(&m)
                || crate::outdoor::is_leaf(m)
                || crate::outdoor::is_ground(m))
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
/// index maps to.
fn with_castle_rows(table: &MaterialTable) -> MaterialTable {
    let mut t = table.clone();
    let stone = t.len() as MaterialId;
    for (row, i) in castle::material_file()
        .rows
        .into_iter()
        .zip(castle::ROW_INDICES)
    {
        assert_eq!(t.push(row), castle::material_from(stone, i));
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
    let row = |name: &str, albedo: [f32; 3], emission: [f32; 3]| Material {
        albedo,
        emission,
        acoustic,
        ..Material::named(name)
    };
    let rows = [
        (
            showcase::CRYSTAL,
            row("crystal", [0.35, 0.75, 0.85], CRYSTAL_EMISSION),
        ),
        (
            showcase::AMETHYST,
            row("amethyst", [0.45, 0.25, 0.60], AMETHYST_EMISSION),
        ),
        (
            showcase::EMBER,
            row("ember", [0.60, 0.22, 0.10], EMBER_EMISSION),
        ),
        (
            showcase::JADE,
            row("jade", [0.30, 0.80, 0.42], [0.18, 0.85, 0.3]),
        ),
        (
            showcase::CITRINE,
            row("citrine", [0.85, 0.75, 0.30], [0.75, 0.6, 0.12]),
        ),
        (
            showcase::ROSE,
            row("rose", [0.80, 0.30, 0.60], [0.85, 0.14, 0.5]),
        ),
        (
            showcase::SAPPHIRE,
            row("sapphire", [0.25, 0.35, 0.85], [0.12, 0.28, 1.0]),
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

/// Maximum vertical height of any planted subalpine conifer in [`MountainForest`], in voxels.
const MAX_CONIFER_HEIGHT: i32 = 260;

/// [`svet_world::scatter::PlantSurface`] driving Plan 0188 whorled conifers over a
/// [`terrain::MountainSource`]: dense subalpine spruce/pine stands on the valley floor and
/// lower talus aprons, thinning organically up steep slopes and vanishing above timberline.
#[derive(Clone, Debug)]
struct MountainTimberSurface {
    base: terrain::MountainSource,
    /// Per-layer density scale in `0..=65535` (layer 0 tall conifers, layer 1 timberline scrub).
    scale: [u16; 2],
}

impl svet_world::scatter::PlantSurface for MountainTimberSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let s = self.scale.get(usize::from(layer)).copied().unwrap_or(0);
        if s == 0 {
            return None;
        }
        let col = self.base.column(xy[0], xy[1]);
        if col.timber_density == 0 {
            return None;
        }
        // Layer 1 (krummholz / scrub pine) thrives higher and on steeper talus margins.
        let base_d = if layer == 1 {
            col.timber_density
        } else if col.terrain > terrain::MOUNTAIN_TIMBERLINE_Z - 150 {
            col.timber_density / 3
        } else {
            col.timber_density
        };
        let d = (u32::from(base_d) * u32::from(s) / 65_535) as u16;
        (d > 0).then_some((col.terrain, d))
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        m != svet_world::AIR && m != self.base.materials.water
    }
}

/// [`terrain::MountainSource`] clothed in Plan 0188 grown whorled conifers (`TALL_CONIFER`,
/// `SLIM_PINE`, `BLUE_SPRUCE`, `SCRUB_PINE`) across near chunks and far-field clip levels
/// `1..=3`, behind tight `z`-band bounds so air, deep-rock and upper-wall chunks bypass
/// scatter completely.
#[derive(Clone, Debug)]
pub struct MountainForest {
    base: terrain::MountainSource,
    planted: svet_world::plant::PlantedSource<
        terrain::MountainSource,
        svet_world::plant::Scattered<MountainTimberSurface>,
    >,
}

impl MountainForest {
    /// Builds the planted alpine conifer forest over `base` at `density` (reusing Plan 0188's
    /// whorled conifers with `MipRule::Porous` far copies and deep trunk footings).
    pub fn new(base: terrain::MountainSource, density: crate::trees::TreeDensity) -> Self {
        use crate::trees::species::{ROWS, grow_row};
        use svet_world::plant::{Layer, PlantedSource, Scattered};

        // Indices in `species::ROWS`: 1 = TALL_CONIFER (spruce), 6 = SLIM_PINE,
        // 7 = SCRUB_PINE (timberline pine), 11 = BLUE_SPRUCE.
        let mut tall_items = Vec::new();
        for &idx in &[1usize, 6, 11] {
            let n = ROWS[idx].variants.min(4);
            for v in 0..n {
                tall_items.push(grow_row(base.seed, idx, v));
            }
        }
        let mut scrub_items = Vec::new();
        for v in 0..ROWS[7].variants.min(4) {
            scrub_items.push(grow_row(base.seed, 7, v));
        }

        let layers = vec![
            Layer {
                cell_log2: 6,
                radius: 56,
                cross: Vec::new(),
                items: tall_items,
                mixes: Vec::new(),
            },
            Layer {
                cell_log2: 5,
                radius: 36,
                cross: vec![(0, 42)],
                items: scrub_items,
                mixes: Vec::new(),
            },
        ];
        let scale = match density {
            crate::trees::TreeDensity::None => [0, 0],
            crate::trees::TreeDensity::Sparse => [52_000, 36_000],
            crate::trees::TreeDensity::Forest => [65_535, 58_000],
        };
        let surface = MountainTimberSurface {
            base: base.clone(),
            scale,
        };
        let scattered = Scattered::new(base.seed ^ 0xA1F0_0000_0000_0001, layers, surface)
            .expect("mountain conifer layers valid");
        let planted = PlantedSource::new(base.clone(), scattered);
        Self { base, planted }
    }

    pub fn base(&self) -> &terrain::MountainSource {
        &self.base
    }

    /// Whether a vertical voxel band `z0..=z1` over `[x0..x0+span, y0..y0+span]` can hold any
    /// planted conifer voxel (including trunk footing down to `LAKE_LEVEL` and crown up to
    /// `TIMBERLINE_MAX_Z + MAX_CONIFER_HEIGHT`).
    #[inline]
    fn band_has_conifers(&self, origin_xy: [i32; 2], span: i32, z0: i32, z1: i32) -> bool {
        if z1 < terrain::MOUNTAIN_LAKE_LEVEL - 16
            || z0 > terrain::MOUNTAIN_TIMBERLINE_MAX_Z + MAX_CONIFER_HEIGHT
        {
            return false;
        }
        // Widen footprint by max conifer horizontal reach (~64 voxels) so neighbouring crowns
        // overhanging into this chunk are never missed.
        let reach = 64;
        let (lo, hi) = self.base.footprint_z_bounds(
            [origin_xy[0] - reach, origin_xy[1] - reach],
            span + 2 * reach,
        );
        z0 <= hi + MAX_CONIFER_HEIGHT && z1 >= lo - 24
    }
}

impl svet_world::WorldSource for MountainForest {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let lo = coord.min_voxel().0;
        let z0 = lo[2];
        let z1 = z0 + svet_world::CHUNK_EDGE - 1;
        if !self.band_has_conifers([lo[0], lo[1]], svet_world::CHUNK_EDGE, z0, z1) {
            self.base.fill(coord, out);
            return;
        }
        self.planted.chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: svet_world::lod::MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        let span = svet_world::CHUNK_EDGE << at.level;
        let lo = at.min_voxel().map(|v| v as i32);
        let z0 = lo[2];
        let z1 = z0 + span - 1;
        if !self.band_has_conifers([lo[0], lo[1]], span, z0, z1) {
            return self.base.coarse_chunk(at, rule, out);
        }
        self.planted.coarse_chunk(at, rule, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_streamed_mirror_reserves_records_for_the_residency_ball_over_the_restore_line() {
        assert_eq!(svet_world::stream::chunks_in_ball(25), 65_267);
        let n = stream_record_chunks(RESIDENCY);
        assert_eq!(n, 93_239);
        assert_eq!(n * 2624, 244_659_136);
        // The smallest count whose occupancy at the full ball stays at or under 0.7.
        assert!(65_267 * 10 <= n * 7 && 65_267 * 10 > (n - 1) * 7);
        assert!((PRESSURE_LOW - 0.7).abs() < f32::EPSILON);
    }

    /// The material file reproduces every table the scenes were written with in Rust, row for
    /// row: the cave's (its ore plain and emissive), the castle's, the showcase's and the
    /// outdoor hills', each through the selection its scene takes; and each scene's id constants
    /// name the file's rows.
    #[test]
    fn the_material_file_reproduces_the_rust_tables() {
        use crate::materials::{
            CASTLE_ROWS, OUTDOOR_ROWS, SHOWCASE_BASE_ROWS, SHOWCASE_ROWS, Selection, load,
        };
        let (file, _) = load(None).expect("the material file loads");
        let compose = |extra: &[&'static str], ore: bool| {
            Selection::cave_and(extra, ore)
                .compose(&file)
                .expect("composes")
        };
        assert_eq!(compose(&[], false), cave_materials());
        assert_eq!(
            compose(&cave::ORE_KIND_ROWS, false),
            with_ore_kind_rows(&cave_materials())
        );
        // The kinds' rows emit with the ore, and `--emissive-ore off` clears all three.
        let lit = compose(&cave::ORE_KIND_ROWS, true);
        let kinds = cave::OreKinds::three(&lit).expect("the kinds' rows");
        assert_eq!(kinds.ids, [5, cave::ORE, 6]);
        assert_eq!(
            lit,
            with_emissive_ore(&with_ore_kind_rows(&cave_materials()))
        );
        let emission = |id| lit.get(id).map(|m| m.emission);
        assert_eq!(emission(kinds.ids[0]), Some(ORE_DIM_EMISSION));
        assert_eq!(emission(kinds.ids[2]), Some(ORE_BEACON_EMISSION));
        assert_eq!(compose(&[], true), with_emissive_ore(&cave_materials()));
        assert_eq!(
            compose(&CASTLE_ROWS, true),
            castle_materials(&with_emissive_ore(&cave_materials()))
        );
        let showcase = |ore: bool| {
            Selection::base_and(&SHOWCASE_BASE_ROWS, &SHOWCASE_ROWS, ore)
                .compose(&file)
                .expect("composes")
        };
        assert_eq!(showcase(true), showcase_materials());
        let mut dark = MaterialTable::new();
        for (id, row) in showcase_materials().rows().iter().enumerate().skip(1) {
            let mut m = row.clone();
            if id == usize::from(cave::ORE) {
                m.emission = [0.0; 3];
            }
            dark.push(m);
        }
        assert_eq!(showcase(false), dark);
        assert_eq!(
            compose(&OUTDOOR_ROWS, true),
            with_emissive_ore(&outdoor_materials())
        );
        let mut hills_castle = OUTDOOR_ROWS.to_vec();
        hills_castle.extend_from_slice(&CASTLE_ROWS);
        assert_eq!(compose(&hills_castle, true), outdoor_castle_materials());
        // The ids the scenes write voxels with name the file's rows.
        let id = |n: &str| file.row(n).map(|(id, _)| id);
        assert_eq!(id("rock"), Some(cave::ROCK));
        assert_eq!(id("ore"), Some(cave::ORE));
        assert_eq!(id("shell"), Some(cave::SHELL));
        assert_eq!(id("rubble"), Some(RUBBLE));
        assert_eq!(id("crystal"), Some(showcase::CRYSTAL));
        assert_eq!(id("amethyst"), Some(showcase::AMETHYST));
        assert_eq!(id("ember"), Some(showcase::EMBER));
        let glow = showcase_materials();
        for (i, n) in (showcase::CRYSTAL..=showcase::SAPPHIRE).zip(SHOWCASE_ROWS) {
            assert_eq!(glow.get(i).map(|m| m.name.as_str()), Some(n));
        }
        let leaves = with_emissive_ore(&outdoor_materials());
        for (m, n) in crate::outdoor::LEAF_ROWS
            .into_iter()
            .zip(["leaf", "leaf 2", "leaf 3"])
        {
            assert_eq!(leaves.get(m).map(|r| r.name.as_str()), Some(n));
        }
        let castle = compose(&CASTLE_ROWS, true);
        for (i, n) in castle::ROW_INDICES.into_iter().zip(CASTLE_ROWS) {
            assert_eq!(
                castle.get(castle::material(i)).map(|m| m.name.as_str()),
                Some(n)
            );
        }
        // The built-in copy is the file, joined to the castle's rows.
        assert_eq!(
            crate::materials::with_castle_rows(
                svet_assets::MaterialFile::parse(crate::materials::BUILT_IN).unwrap()
            ),
            file
        );
    }

    #[test]
    fn the_default_window_holds_the_default_residency() {
        assert_eq!(window_side(RESIDENCY), 51);
    }

    /// The world the tests size a mirror for by `name`: the golden cave with its carve
    /// (`tests/support`'s `carved_world`), the castle gate golden's world, the showcase hall.
    fn budget_world(name: &str) -> std::sync::Arc<svet_world::World> {
        use svet_world::{ChunkExtent, EditOp, FIXED_ONE, Fixed3, Mode, World, center_of_voxel};
        match name {
            "cave" => {
                let source = cave::CaveSource::new(7, ChunkExtent::new([0, 0, 0], [6, 6, 6]));
                let (mut cave_writer, _residency) =
                    World::generate(source.extent, &source, &cave_materials()).into_writer();
                let cave = std::sync::Arc::clone(cave_writer.world());
                let o = center_of_voxel(source.spawn());
                let hit = cave
                    .raycast(o, [FIXED_ONE, 0, 0], 400 * FIXED_ONE)
                    .expect("the view ray is in range")
                    .expect("the view ray meets rock");
                let carve = EditOp::sphere(
                    Fixed3([o.0[0] + hit.t, o.0[1], o.0[2]]),
                    10 * FIXED_ONE,
                    Mode::Carve,
                );
                cave_writer.apply(&carve).expect("the carve applies");
                cave
            }
            "castle" => {
                let extent = ChunkExtent::new([-1, -4, -1], [4, 5, 4]);
                let (lo, hi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
                let file = castle::castle_vox_where(4, castle::tiles_meeting(lo, hi));
                let src = hall_castle_source(1, castle::castle_prefabs(&file).expect("mapped"));
                let table = castle_materials(&with_emissive_ore(&cave_materials()));
                std::sync::Arc::new(World::generate(extent, &src, &table))
            }
            _ => {
                let hall = showcase::ShowcaseSource::new(1);
                std::sync::Arc::new(World::generate(hall.extent(), &hall, &showcase_materials()))
            }
        }
    }

    /// The pool units and the budget (a record per extent chunk) the fly-through's own
    /// arithmetic gave for [`budget_world`]s at Plan 0071 Phase 4's start commit (`1ed05353`),
    /// read from a run of that code: `(world, pool units, budget bytes)`.
    const OLD_BUDGETS: [(&str, u64, u64); 3] = [
        ("cave", 479_232, 31_127_296),
        ("castle", 425_984, 27_738_432),
        ("showcase", 581_632, 39_708_416),
    ];

    /// The engine's budget call against [`OLD_BUDGETS`]' row for world `name`.
    fn check_budget(name: &str) {
        let &(_, units, budget) = OLD_BUDGETS
            .iter()
            .find(|r| r.0 == name)
            .expect("a row for the world");
        let world = budget_world(name);
        let chunks = world.extent().len() as u64;
        let b = svet_render::MirrorBudget::for_world(&world);
        assert_eq!(b.pool_units, units, "{name}: pool units");
        assert_eq!(b.pool_bytes, units * 64, "{name}: bytes");
        assert_eq!(b.budget_bytes(chunks), budget, "{name}");
    }

    /// Plan 0071 Phase 4: `MirrorBudget::for_world` gives what the fly-through's
    /// `level_pool_units` and `level_mirror_budget` gave, for the three worlds as the tests
    /// size their mirrors. One world per test, so each builds one: the cave's row here, the
    /// castle's and the showcase's in the two tests after.
    #[test]
    fn budget_matches_the_apps_arithmetic() {
        check_budget("cave");
    }

    /// [`budget_matches_the_apps_arithmetic`]'s castle row.
    #[test]
    fn budget_matches_the_apps_arithmetic_castle() {
        check_budget("castle");
    }

    /// [`budget_matches_the_apps_arithmetic`]'s showcase row.
    #[test]
    fn budget_matches_the_apps_arithmetic_showcase() {
        check_budget("showcase");
    }
}
