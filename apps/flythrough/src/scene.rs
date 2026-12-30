//! The scenes' fixed parts: the rigs' poses and cameras, the material tables, and the
//! residency and mirror budgets the streamed and bounded worlds run under.

use crate::castle;
use crate::cave;
use crate::logic::RUBBLE;
#[cfg(test)]
use crate::showcase;
use svet_audio::Listener;
use svet_render::Camera;

use svet_world::{Material, MaterialFlags, MaterialId, MaterialTable, stream::Residency};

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

/// Constitutive row builder mirroring `materials.txt` (`phys = [hardness, density, friction,
/// restitution, compressive_strength, tensile_strength]`).
fn solid_mat(name: &str, albedo: [f32; 3], p: [u16; 6], debris: MaterialId) -> Material {
    Material {
        albedo,
        hardness: p[0],
        density: p[1],
        friction: p[2] as u8,
        restitution: p[3] as u8,
        compressive_strength: p[4],
        tensile_strength: p[5],
        debris,
        ..Material::named(name)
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
    let rock = solid_mat(
        "rock",
        [0.42, 0.38, 0.34],
        [580, 2450, 184, 8, 2600, 190],
        RUBBLE,
    );
    let rubble = solid_mat(
        "rubble",
        [0.36, 0.33, 0.30],
        [300, 2100, 198, 4, 1350, 100],
        RUBBLE,
    );
    let mut shell = row("shell", [0.12, 0.12, 0.14]);
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    assert_eq!(t.push(rock), cave::ROCK);
    assert_eq!(t.push(row("ore", [0.72, 0.45, 0.20])), cave::ORE);
    assert_eq!(t.push(shell), cave::SHELL);
    assert_eq!(t.push(rubble), RUBBLE);
    t
}

/// The outdoor source's table (`outdoor::OutdoorSource`): [`cave_materials`] with `grass` and
/// `soil` appended at `outdoor::GRASS` and `outdoor::SOIL`, then the trees' `bark` and `leaf`
/// at `outdoor::BARK` and `outdoor::LEAF`, then `leaf 2` and `leaf 3` at `outdoor::LEAF_2`
/// and `outdoor::LEAF_3`, so every earlier id keeps its meaning.
pub fn outdoor_materials() -> MaterialTable {
    use crate::outdoor::{
        BARK, CONIFER_HEARTWOOD, CONIFER_SAPWOOD, GRASS, HEARTWOOD, LEAF, LEAF_2, LEAF_3, SAPWOOD,
        SOIL,
    };
    let mut t = cave_materials();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    let grass = solid_mat(
        "grass",
        [0.18, 0.32, 0.10],
        [40, 1550, 205, 0, 400, 45],
        SOIL,
    );
    let soil_m = solid_mat(
        "soil",
        [0.30, 0.22, 0.15],
        [45, 1650, 205, 0, 450, 50],
        SOIL,
    );
    let bark = solid_mat(
        "bark",
        [0.25, 0.17, 0.11],
        [140, 540, 190, 18, 600, 800],
        BARK,
    );
    assert_eq!(t.push(grass), GRASS);
    assert_eq!(t.push(soil_m), SOIL);
    assert_eq!(t.push(bark), BARK);
    assert_eq!(t.push(row("leaf", [0.12, 0.26, 0.08])), LEAF);
    assert_eq!(t.push(row("leaf 2", [0.17, 0.30, 0.07])), LEAF_2);
    assert_eq!(t.push(row("leaf 3", [0.09, 0.22, 0.11])), LEAF_3);
    for (i, (name, albedo)) in SPECIES_ROWS
        .iter()
        .chain(&GROUND_ROWS)
        .chain(&EXTRA_SPECIES_ROWS)
        .enumerate()
    {
        let id = (usize::from(LEAF_3) + 1 + i) as MaterialId;
        let m = match *name {
            "bark dark" => solid_mat(name, *albedo, [145, 560, 192, 18, 640, 840], id),
            "bark pale" => solid_mat(name, *albedo, [135, 520, 178, 18, 560, 740], id),
            "bark grey" => solid_mat(name, *albedo, [150, 580, 194, 18, 680, 880], id),
            "bark red" => solid_mat(name, *albedo, [140, 520, 186, 18, 580, 760], id),
            _ => row(name, *albedo),
        };
        assert_eq!(t.push(m), id);
    }
    for (name, albedo, p, id) in [
        (
            "wood sapwood",
            [0.68, 0.54, 0.34],
            [185, 620, 154, 22, 900, 1350],
            SAPWOOD,
        ),
        (
            "wood heartwood",
            [0.34, 0.19, 0.09],
            [220, 780, 160, 24, 1400, 1900],
            HEARTWOOD,
        ),
        (
            "wood conifer sapwood",
            [0.74, 0.62, 0.40],
            [160, 500, 150, 20, 750, 1100],
            CONIFER_SAPWOOD,
        ),
        (
            "wood conifer heartwood",
            [0.44, 0.24, 0.11],
            [180, 620, 156, 22, 1150, 1600],
            CONIFER_HEARTWOOD,
        ),
    ] {
        let mut m = solid_mat(name, albedo, p, id);
        m.roughness = 0.85;
        assert_eq!(t.push(m), id);
    }
    push_fungal_materials(&mut t);
    t
}

/// Appends Plan 0200 Phases 3 & 5 earthy Vvardenfell fungal and mycelium rows
/// (`MYCELIUM..=FUNGUS_GLOW`) to `t`.
fn push_fungal_materials(t: &mut MaterialTable) {
    use crate::outdoor::{
        FUNGUS_BRACKET, FUNGUS_CAP_RED, FUNGUS_CAP_VIOLET, FUNGUS_CORAL, FUNGUS_GILL, FUNGUS_GLOW,
        FUNGUS_STALK, MYCELIUM,
    };
    type FungalRow = (&'static str, [f32; 3], f32, [f32; 3], MaterialId);
    const ROWS: [FungalRow; 8] = [
        ("mycelium", [0.18, 0.19, 0.17], 0.90, [0.0; 3], MYCELIUM),
        (
            "fungus cap violet",
            [0.27, 0.19, 0.13],
            0.84,
            [0.0; 3],
            FUNGUS_CAP_VIOLET,
        ),
        (
            "fungus cap red",
            [0.38, 0.22, 0.13],
            0.82,
            [0.0; 3],
            FUNGUS_CAP_RED,
        ),
        (
            "fungus gill",
            [0.46, 0.35, 0.21],
            0.85,
            [0.0; 3],
            FUNGUS_GILL,
        ),
        (
            "fungus stalk",
            [0.48, 0.43, 0.34],
            0.88,
            [0.0; 3],
            FUNGUS_STALK,
        ),
        (
            "fungus bracket",
            [0.22, 0.24, 0.19],
            0.86,
            [0.0; 3],
            FUNGUS_BRACKET,
        ),
        (
            "fungus coral",
            [0.46, 0.34, 0.18],
            0.80,
            [0.0; 3],
            FUNGUS_CORAL,
        ),
        (
            "fungus glow",
            [0.42, 0.56, 0.46],
            0.45,
            [1.22, 1.95, 1.30],
            FUNGUS_GLOW,
        ),
    ];
    for (name, albedo, roughness, emission, id) in ROWS {
        let m = Material {
            albedo,
            roughness,
            emission,
            ..Material::named(name)
        };
        assert_eq!(t.push(m), id);
    }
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

mod sources;
pub use self::sources::*;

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
        ("castle", 434_176, 28_262_720),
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
