//! Camera paths: a keyframed flight through a scene, the same on every machine, which the
//! fly-through plays as a benchmark (`--path NAME`, once, timed by the wall clock) and the
//! tester build's launcher starts per scene (ADR-0054).
//!
//! A path is a list of [`Keyframe`]s `(t_s, eye, yaw, pitch)`. The eye between two keyframes
//! is a centripetal Catmull-Rom spline (Barry and Goldman's pyramid, knots spaced by the square
//! root of the distance), which neither overshoots nor loops on unevenly spaced keys; the
//! segment's share of time maps linearly onto its knot interval. Yaw and pitch are a monotone
//! cubic (Fritsch and Butland's tangents) over the keyframe times, the yaw unwrapped key to key
//! along the shortest arc, so a turn from 350 to 10 degrees passes through 0, and no angle
//! reverses inside a segment whose keys move one way.
//!
//! Sampling at a keyframe's time returns that keyframe exactly; before the first time the first,
//! after the last the last. Every path is laid against the scene's world at [`PATH_SEED`], and
//! the air test (`tests/path.rs`) checks every keyframe and every quarter-second sample against
//! the scene's source, so a generator change that moves rock into a path fails the gate.

use svet_app::{Axis, Input, KeyCode, MouseButton, PadButton};

/// The world seed every path is laid against: the fly-through's default `--seed`.
pub const PATH_SEED: u64 = 1;

/// The first seconds of a benchmark run, excluded from its percentiles (streaming and the
/// light's first passes settle) and reported on their own.
pub const WARMUP_S: f32 = 2.0;

/// The longest a tester benchmark over a far field holds its start for the field's fill, in
/// seconds from the first world frame ([`far_wait_over`]). The RTX 3080 Laptop's 5900HS, hot
/// and under four other lanes' builds, filled the hills' in 10 s, the woods' at the forest's
/// density in 47 s (25 s at the scene's sparse, under a lighter load) and the ruins' in 121 s
/// (headless, Floor, 1280 x 720), so the limit leaves a slower CPU the ruins'.
pub const FAR_WAIT_MAX_S: f32 = 300.0;

/// Whether a tester benchmark's wait for the far field is over, `since_first_s` seconds after
/// the first world frame (`None` before it): `Some(false)` once the field is `filled` (every
/// level's ball generated and mirrored), `Some(true)` at [`FAR_WAIT_MAX_S`] with the field
/// still short (the timeout the report names), `None` while the wait goes on.
pub fn far_wait_over(filled: bool, since_first_s: Option<f32>) -> Option<bool> {
    let s = since_first_s?;
    if filled {
        Some(false)
    } else if s >= FAR_WAIT_MAX_S {
        Some(true)
    } else {
        None
    }
}

/// One keyframe: the time from the path's start in seconds, the eye in voxels (z up), the
/// view's yaw (0 looks along +x, 90 along +y) and pitch (up positive) in degrees, and whether
/// the camera cuts to it: a cut key starts a new leg, the camera holding the previous key's pose
/// until the cut key's time and no spline joining the two (a room no 1 m wide passage reaches).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    pub t_s: f32,
    pub eye: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub cut: bool,
}

/// Shorthand for the path tables: a key the spline flies to.
pub const fn key(t_s: f32, eye: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> Keyframe {
    Keyframe {
        t_s,
        eye,
        yaw_deg,
        pitch_deg,
        cut: false,
    }
}

/// A key the camera cuts to (see [`Keyframe::cut`]).
pub const fn cut(t_s: f32, eye: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> Keyframe {
    Keyframe {
        cut: true,
        ..key(t_s, eye, yaw_deg, pitch_deg)
    }
}

/// The scene a path flies through, and the fly-through's flags that build it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// The streamed cave (`--source cave`, the default).
    Cave,
    /// The showcase hall (`--source showcase`).
    Showcase,
    /// The castle in the streamed cave's hall (`--castle`).
    Castle,
    /// The crusader fortress on the outdoor hills at golden sunset (`--source outdoor --castle
    /// --time 16:45`), the hills' default sparse trees around it.
    CastleSun,
    /// The outdoor hills with the sparse trees, under a fixed low southern sun (`--source
    /// outdoor --spawn outside --trees sparse --sun 10,180`).
    Outdoor,
    /// The grown woods by biome over the outdoor hills, on the border of a glade and a giant
    /// grove under a fixed afternoon sun, with no entity (`--source outdoor --spawn edge
    /// --trees sparse --woods biomes --sun 35,215`).
    Woods,
    /// The ruins demo world, planted and overgrown, at golden sunset (`--source ruins --time
    /// 16:45`).
    Ruins,
}

impl Scene {
    pub const ALL: [Self; 7] = [
        Self::Cave,
        Self::Showcase,
        Self::Castle,
        Self::CastleSun,
        Self::Outdoor,
        Self::Woods,
        Self::Ruins,
    ];

    /// The scenes the tester build's launcher offers, in its menu's order: all seven scenes,
    /// including the crusader fortress on the hills (`castle-sun`).
    pub const TESTER: [Self; 7] = [
        Self::Cave,
        Self::Showcase,
        Self::Castle,
        Self::CastleSun,
        Self::Outdoor,
        Self::Woods,
        Self::Ruins,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cave => "cave",
            Self::Showcase => "showcase",
            Self::Castle => "castle",
            Self::CastleSun => "castle-sun",
            Self::Outdoor => "outdoor",
            Self::Woods => "woods",
            Self::Ruins => "ruins",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The fly-through's flags that build this scene. The outdoor and woods scenes' `--sun`
    /// and the castle-sun and ruins scenes' `--time` fix their light and move no voxel, so a
    /// path through them does not require them (`--path`'s rule).
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Cave => &["--source", "cave"],
            Self::Showcase => &["--source", "showcase"],
            Self::Castle => &["--castle"],
            Self::CastleSun => &["--source", "outdoor", "--castle", "--time", "16:45"],
            Self::Outdoor => &[
                "--source", "outdoor", "--spawn", "outside", "--trees", "sparse", "--sun", "10,180",
            ],
            Self::Woods => &[
                "--source", "outdoor", "--spawn", "edge", "--trees", "sparse", "--woods", "biomes",
                "--sun", "35,215",
            ],
            Self::Ruins => &["--source", "ruins", "--time", "16:45"],
        }
    }
}

/// A named path through one scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPath {
    pub name: &'static str,
    pub scene: Scene,
    pub keys: &'static [Keyframe],
}

/// The camera a path places at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPose {
    pub eye: [f32; 3],
    /// Unwrapped: a path that turns twice round reads 720.
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

/// The showcase hall: from its `hall` shot down to the floor, east past the chasm's rim, round
/// south by the crystal clusters and back up over the hall to the start, at about 3 m/s. The
/// keys are an air route found on a 6-voxel lattice with 2.2 m of clearance, smoothed and thinned
/// to the farthest key in a clear straight line.
pub const SHOWCASE: CameraPath = CameraPath {
    name: "showcase",
    scene: Scene::Showcase,
    keys: SHOWCASE_KEYS,
};

const SHOWCASE_KEYS: &[Keyframe] = &[
    key(0.0, [189.5, 387.5, 219.5], -39.0, -20.0),
    key(5.3, [315.5, 321.5, 147.5], -16.0, 0.0),
    key(5.6, [321.5, 327.5, 147.5], -20.0, 0.0),
    key(9.3, [423.5, 285.5, 153.5], 8.0, 0.0),
    key(13.8, [549.5, 339.5, 156.0], 0.0, 1.0),
    key(16.3, [621.5, 351.5, 159.5], -35.0, -2.0),
    key(21.6, [585.5, 199.5, 134.0], 179.0, 8.0),
    key(23.7, [525.5, 185.0, 152.5], 138.0, 11.0),
    key(28.9, [417.5, 282.0, 210.0], 162.0, -1.0),
    key(32.1, [327.5, 315.5, 201.5], 168.0, -13.0),
    key(37.4, [189.5, 387.5, 219.5], 135.0, 0.0),
];

/// The streamed cave from its spawn pocket (`UNBOUNDED_SPAWN`) about 140 m along +x, down
/// through the caverns to 31 m under the spawn and up again, crossing some twenty chunk
/// borders, so the streamer loads new chunks the whole way. Laid like [`SHOWCASE`], to a goal
/// 1400 voxels along +x.
pub const CAVE: CameraPath = CameraPath {
    name: "cave",
    scene: Scene::Cave,
    keys: CAVE_KEYS,
};

const CAVE_KEYS: &[Keyframe] = &[
    key(0.0, [33.5, 33.5, 33.5], 122.0, 25.0),
    key(1.7, [10.0, 65.5, 63.5], 112.0, 25.0),
    key(5.9, [-15.0, 147.5, 159.5], 43.0, 20.0),
    key(8.1, [17.0, 189.0, 199.0], 32.0, 10.0),
    key(8.4, [22.0, 194.0, 203.0], 32.0, 8.0),
    key(8.9, [27.5, 201.5, 213.5], 30.0, 5.0),
    key(9.2, [33.5, 207.5, 219.5], 30.0, 3.0),
    key(14.5, [159.5, 291.5, 261.5], 8.0, -16.0),
    key(15.0, [171.5, 303.5, 261.5], -4.0, -20.0),
    key(16.0, [189.5, 321.5, 249.5], -27.0, -20.0),
    key(16.6, [207.5, 315.5, 249.5], -33.0, -23.0),
    key(17.0, [219.5, 315.5, 243.5], -38.0, -23.0),
    key(17.3, [225.5, 315.5, 237.5], -41.0, -22.0),
    key(18.9, [255.5, 297.5, 207.5], -45.0, -18.0),
    key(24.1, [357.5, 201.0, 138.0], -10.0, -4.0),
    key(25.1, [381.5, 189.5, 153.5], 12.0, -12.0),
    key(25.4, [387.5, 183.5, 153.5], 16.0, -13.0),
    key(28.3, [465.5, 207.5, 123.5], 27.0, -25.0),
    key(32.5, [549.5, 249.5, 39.5], 9.0, -14.0),
    key(36.3, [657.5, 267.5, 3.5], -27.0, -2.0),
    key(39.0, [729.5, 237.5, -8.5], -45.0, -7.0),
    key(39.3, [735.5, 231.5, -2.5], -45.0, -10.0),
    key(40.2, [753.5, 213.5, -2.5], -43.0, -15.0),
    key(41.9, [789.5, 177.5, -8.5], -30.0, -24.0),
    key(45.4, [855.5, 127.5, -74.0], 34.0, -8.0),
    key(48.5, [933.5, 177.5, -92.5], 30.0, -25.0),
    key(49.2, [945.5, 189.5, -104.5], 20.0, -25.0),
    key(49.6, [951.5, 195.5, -110.5], 12.0, -25.0),
    key(51.7, [993.5, 219.5, -152.5], -24.0, -25.0),
    key(53.1, [1023.5, 225.5, -182.5], -34.0, -23.0),
    key(58.3, [1131.5, 170.5, -280.0], 34.0, 5.0),
    key(60.8, [1191.5, 215.0, -273.0], 13.0, 5.0),
    key(61.4, [1197.5, 225.5, -260.5], 4.0, -2.0),
    key(61.7, [1203.5, 231.5, -260.5], 4.0, 0.0),
    key(65.2, [1305.5, 255.5, -248.5], -32.0, 16.0),
    key(65.6, [1317.5, 255.5, -248.5], -36.0, 18.0),
    key(68.4, [1371.5, 213.5, -200.5], -24.0, 6.0),
    key(70.0, [1407.5, 189.5, -182.5], -11.0, -7.0),
    key(71.0, [1437.5, 183.5, -188.5], -16.0, 4.0),
];

/// The castle in the streamed cave's hall, its four shots in order: from the gate (the spawn)
/// up and south over the approach; a cut into the church before the crossing, west along the
/// nave to the rose; a cut outside the north aisle, facing its lancets and flyers, then west and
/// up past the west front's corner; a cut to the dungeon's corridor, panning along the cells. No
/// passage into the church or down the stair is 1 m clear on every side (the stair house's
/// doorway is 13 voxels wide), so the legs join by cuts.
pub const CASTLE: CameraPath = CameraPath {
    name: "castle",
    scene: Scene::Castle,
    keys: CASTLE_KEYS,
};

const CASTLE_KEYS: &[Keyframe] = &[
    key(0.0, [32.5, 32.5, 32.5], 0.0, 0.0),
    key(1.5, [32.5, 32.5, 32.5], 0.0, 0.0),
    key(6.7, [99.5, -56.5, 141.5], -45.0, -10.0),
    cut(8.0, [427.5, 32.5, 112.5], 180.0, 12.0),
    key(13.0, [312.5, 26.5, 102.5], 180.0, 5.0),
    key(14.1, [297.5, 32.5, 122.5], 180.0, 10.0),
    cut(15.5, [362.5, -117.5, 112.5], 90.0, 10.0),
    key(17.0, [362.5, -117.5, 112.5], 90.0, 10.0),
    key(22.3, [272.5, -148.0, 117.5], 150.0, 10.0),
    key(24.1, [232.5, -128.5, 153.5], 135.0, 0.0),
    cut(25.5, [392.5, 182.5, -68.5], -25.0, 0.0),
    key(31.5, [392.5, 182.5, -68.5], 25.0, 0.0),
];

/// The crusader fortress on the hills at golden sunset, at about 3 m/s: from the `gate` shot
/// at the ramp's foot up its three legs, about 1.8 m over the ramp, through the outer gate's
/// passage under the half-raised portcullis to the `approach` shot, east along the
/// processional way between the cypresses, straight through the inner gate and the church's
/// west portal entrance, down the nave and crossing to the altar and gilded corona under the
/// golden apse, then rising back through the crossing and `nave` shot up toward the backlit
/// west rose stained-glass window. The keys are the castle's local poses moved by the hills'
/// site at [`PATH_SEED`] (origin (-280, 680, 538)); the first key is the `gate` shot's eye,
/// and the `approach` and `nave` keys are their shots'.
pub const CASTLE_SUN: CameraPath = CameraPath {
    name: "castle-sun",
    scene: Scene::CastleSun,
    keys: CASTLE_SUN_KEYS,
};

const CASTLE_SUN_KEYS: &[Keyframe] = &[
    key(0.0, [-575.5, 780.5, 499.5], 0.0, 0.0),
    key(1.5, [-575.5, 780.5, 499.5], 0.0, 0.0),
    key(3.3, [-523.5, 780.5, 506.5], 90.0, 8.0),
    key(7.3, [-526.5, 910.5, 526.5], 90.0, 5.0),
    key(9.0, [-523.5, 960.5, 538.5], 90.0, 5.0),
    key(10.0, [-515.5, 980.5, 542.5], 0.0, 5.0),
    key(12.4, [-465.5, 980.5, 551.5], 0.0, 5.0),
    key(14.0, [-419.5, 980.5, 550.5], 0.0, 10.0),
    key(14.2, [-415.5, 980.5, 556.5], 0.0, 14.0),
    key(15.8, [-415.5, 980.5, 556.5], 0.0, 14.0),
    key(20.5, [-249.5, 980.5, 558.5], 0.0, 8.0),
    key(22.0, [-209.5, 980.5, 558.5], 0.0, 4.0),
    key(24.5, [-133.5, 980.5, 560.5], 0.0, 4.0),
    key(27.0, [-69.5, 980.5, 570.5], 0.0, 6.0),
    key(31.0, [50.5, 980.5, 574.5], 0.0, 2.0),
    key(34.0, [125.5, 980.5, 566.5], 0.0, -6.0),
    key(36.0, [125.5, 980.5, 574.5], 0.0, 18.0),
    key(38.5, [70.5, 980.5, 613.5], -90.0, 12.0),
    key(41.5, [15.5, 980.5, 638.5], 180.0, 15.0),
    key(46.5, [-74.5, 980.5, 690.5], 180.0, 8.0),
    key(48.5, [-94.5, 980.5, 702.5], 180.0, 4.0),
];

/// The outdoor hills at about 4 m over the ground: from the `outside` spawn north-east over the
/// hills and between the sparse trees to the `forest` spawn's column, back south with the low
/// sun ahead, over the tunnel's mouth and down the tunnel's axis to the chamber, where the last
/// 3 s turn the view about. The keys up to the mouth are an air route found like [`SHOWCASE`]'s
/// (a lattice search preferring 4 m over the ground, thinned without the smoothing pass); the
/// tunnel's keys lie on its axis, about 150 voxels apart, so the spline holds the line.
pub const OUTDOOR: CameraPath = CameraPath {
    name: "outdoor",
    scene: Scene::Outdoor,
    keys: OUTDOOR_KEYS,
};

const OUTDOOR_KEYS: &[Keyframe] = &[
    key(0.0, [-299.5, 0.5, 549.5], 48.0, 16.0),
    key(0.5, [-299.5, 0.5, 564.5], 48.0, 14.0),
    key(5.7, [-203.5, 108.5, 624.5], 72.0, -3.0),
    key(11.0, [-155.5, 258.5, 612.5], 59.0, 3.0),
    key(14.2, [-110.5, 340.5, 680.5], 68.0, 4.0),
    key(16.1, [-77.5, 390.5, 648.5], 74.0, 5.0),
    key(21.4, [-35.5, 540.5, 648.5], 69.0, -17.0),
    key(25.2, [0.5, 636.5, 594.5], -108.0, 15.0),
    key(29.6, [-35.5, 522.5, 648.5], -90.0, -5.0),
    key(34.9, [-25.5, 366.5, 654.5], -95.0, 0.0),
    key(36.5, [-25.5, 318.5, 654.5], -97.0, 0.0),
    key(36.7, [-25.5, 312.5, 654.5], -97.0, 0.0),
    key(36.9, [-25.5, 306.5, 654.5], -95.0, 0.0),
    key(37.1, [-25.5, 300.5, 654.5], -95.0, 0.0),
    key(37.3, [-25.5, 294.5, 654.5], -96.0, 0.0),
    key(37.5, [-25.5, 288.5, 654.5], -96.0, 0.0),
    key(41.4, [-30.5, 174.5, 624.5], -90.0, -4.0),
    key(46.6, [-53.5, 18.5, 606.5], -11.0, -18.0),
    key(47.3, [-59.5, 0.5, 594.5], 0.0, -14.0),
    key(50.9, [39.5, 0.5, 552.5], 0.0, -10.0),
    key(54.8, [150.5, 0.5, 519.5], 0.0, -10.0),
    key(60.0, [300.5, 0.5, 475.5], 0.0, -10.0),
    key(65.2, [450.5, 0.5, 431.5], 0.0, -10.0),
    key(70.4, [600.5, 0.5, 386.5], 0.0, 0.0),
    key(73.4, [600.5, 0.5, 386.5], 180.0, 0.0),
];

/// The grown woods by biome, a loop of about 5 to 6 m/s: 3 s at the `edge` spawn, 2 m over the
/// glade's ground; back and up to 9 m, looking down on
/// the start; east into the giant grove at 20 to 30 m over the ground,
/// past the giants' crowns; up north-east to 70 m over the grove and round to the west, the
/// far field to the horizon; down west over the glade to 15 m; back south-east round the
/// giant west of the start to the pose over the start, where the tour's loop closes. The keys
/// are read off the columns' tops (the hills' height and the plants' boxes on a 16-voxel
/// grid) at 3 m or more over every top within 4 m of the line past the first three.
pub const WOODS: CameraPath = CameraPath {
    name: "woods",
    scene: Scene::Woods,
    keys: WOODS_KEYS,
};

const WOODS_KEYS: &[Keyframe] = &[
    key(0.0, [240.5, 400.5, 628.5], 90.0, -10.0),
    key(3.0, [240.5, 400.5, 628.5], 90.0, -10.0),
    key(8.0, [160.5, 320.5, 690.5], 45.0, -36.0),
    key(11.0, [160.5, 320.5, 690.5], 45.0, -36.0),
    key(18.0, [480.5, 500.5, 820.5], 10.0, -5.0),
    key(26.0, [900.5, 480.5, 900.5], 10.0, 0.0),
    key(34.0, [1180.5, 800.5, 1000.5], 60.0, -5.0),
    key(42.0, [1300.5, 1000.5, 1300.5], 150.0, -15.0),
    key(50.0, [900.5, 1050.5, 1250.5], 180.0, -12.0),
    key(62.0, [200.5, 950.5, 900.5], 190.0, -8.0),
    key(72.0, [-250.5, 700.5, 760.5], 260.0, -5.0),
    key(78.0, [80.5, 560.5, 720.5], 337.0, -10.0),
    key(84.0, [160.5, 320.5, 690.5], 45.0, -36.0),
];

/// The ruins demo world, planted and overgrown: from high over the plateau's edge south of the
/// first lake, north over the ridge and down into the basin, round to the `lake` shot facing
/// the water, east over the canyon's floor past the `canyon` shot, back west over the basin to
/// the `facade` shot facing the tallest ruin's wall, about 3 to 6 m/s (the owner's slower pace). The keys are an air
/// route read off the columns' tops (`ruins::Sites::top`) at 3 m or more of clearance within
/// 3 m of the line; the shots' keys are the shots' eyes at [`PATH_SEED`].
pub const RUINS: CameraPath = CameraPath {
    name: "ruins",
    scene: Scene::Ruins,
    keys: RUINS_KEYS,
};

const RUINS_KEYS: &[Keyframe] = &[
    key(0.0, [1000.5, -199.5, 300.5], 74.0, -30.0),
    key(19.5, [1200.5, 800.5, -279.5], 68.0, -30.0),
    key(25.5, [1350.5, 1000.5, -329.5], 76.0, -25.0),
    key(36.0, [1700.5, 1150.5, -559.5], 135.0, -10.0),
    key(45.0, [1885.5, 1406.5, -531.5], 180.0, -16.0),
    key(54.0, [2135.5, 1136.5, -500.5], 350.0, -8.0),
    key(70.5, [2900.5, 1136.5, -539.5], 0.0, -5.0),
    key(76.5, [3000.5, 1200.5, -529.5], 170.0, 0.0),
    key(97.5, [1700.5, 1300.5, -499.5], 180.0, -5.0),
    key(106.5, [1313.5, 1253.5, -497.5], 270.0, -20.0),
    key(111.0, [1313.5, 1253.5, -497.5], 270.0, -20.0),
];

/// Temporary 2-second ruins take for Plan 0146 Phase 1's RTX repeatability reading (removed in
/// Phase 2 when the showcase shot tables land).
const RUINS_TAKE_2S: CameraPath = CameraPath {
    name: "ruins-2s",
    scene: Scene::Ruins,
    keys: &[
        key(0.0, [1000.5, -199.5, 300.5], 74.0, -30.0),
        key(2.0, [1021.0, -97.0, 241.0], 73.0, -30.0),
    ],
};

/// Every benchmark path, one per scene, by name.
pub const PATHS: [CameraPath; 7] = [CAVE, SHOWCASE, CASTLE, CASTLE_SUN, OUTDOOR, WOODS, RUINS];

/// Showcase take paths, also accepted by `--path NAME`.
pub const TAKES: &[CameraPath] = &[RUINS_TAKE_2S];

impl CameraPath {
    /// The path named `name`, across benchmark paths and take paths.
    pub fn named(name: &str) -> Option<&'static CameraPath> {
        PATHS.iter().chain(TAKES.iter()).find(|p| p.name == name)
    }

    /// Every path's name, comma-separated, for an error message.
    pub fn names() -> String {
        PATHS
            .iter()
            .chain(TAKES.iter())
            .map(|p| p.name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Exact path time in seconds for offline take frame `frame` at 60 fps (`frame / 60`).
    pub fn take_time_s(frame: u32) -> f32 {
        (f64::from(frame) / 60.0) as f32
    }

    /// Frame count of a 60 fps offline take covering `[0, duration_s()]` inclusive:
    /// `0..=round(duration_s * 60)` (an 8.0 s path takes 481 frames, `0..=480`).
    pub fn take_frames(&self) -> u32 {
        (f64::from(self.duration_s()) * 60.0).round() as u32 + 1
    }

    /// The last keyframe's time.
    pub fn duration_s(&self) -> f32 {
        self.keys.last().map_or(0.0, |k| k.t_s)
    }

    /// The camera at `t_s` seconds from the start, clamped to the path's span; between a key and
    /// a cut key after it, the first key's pose.
    pub fn sample(&self, t_s: f32) -> PathPose {
        let keys = self.keys;
        let n = keys.len();
        let first = keys[0];
        if n == 1 || t_s <= first.t_s {
            return pose_of(&first);
        }
        let last = keys[n - 1];
        if t_s >= last.t_s {
            let mut p = pose_of(&last);
            p.yaw_deg = unwrapped_yaw(keys, n - 1);
            return p;
        }
        // The segment [i, i + 1] holding t_s: keys[i].t_s <= t_s < keys[i + 1].t_s.
        let i = keys.partition_point(|k| k.t_s <= t_s) - 1;
        let (a, b) = (keys[i], keys[i + 1]);
        if t_s == a.t_s {
            let mut p = pose_of(&a);
            p.yaw_deg = unwrapped_yaw(keys, i);
            return p;
        }
        if b.cut {
            let mut p = pose_of(&a);
            p.yaw_deg = unwrapped_yaw(keys, i);
            return p;
        }
        let u = (t_s - a.t_s) / (b.t_s - a.t_s);
        let p0 = if i == 0 || a.cut {
            phantom(a.eye, b.eye)
        } else {
            keys[i - 1].eye
        };
        let p3 = if i + 2 < n && !keys[i + 2].cut {
            keys[i + 2].eye
        } else {
            phantom(b.eye, a.eye)
        };
        let eye = centripetal(p0, a.eye, b.eye, p3, u);
        let yaw = |k: usize| unwrapped_yaw(keys, k);
        let pitch = |k: usize| keys[k].pitch_deg;
        PathPose {
            eye,
            yaw_deg: monotone(keys, i, t_s, yaw),
            pitch_deg: monotone(keys, i, t_s, pitch),
        }
    }

    /// The time in `[0, duration]` whose eye is nearest `eye`, searched every 50 ms.
    pub fn nearest_time(&self, eye: [f32; 3]) -> f32 {
        let end = self.duration_s();
        let steps = (end / 0.05).ceil() as u32;
        let mut best = (f32::INFINITY, 0.0);
        for s in 0..=steps {
            let t = (s as f32 * 0.05).min(end);
            let d = dist2(self.sample(t).eye, eye);
            if d < best.0 {
                best = (d, t);
            }
        }
        best.1
    }
}

fn pose_of(k: &Keyframe) -> PathPose {
    PathPose {
        eye: k.eye,
        yaw_deg: k.yaw_deg,
        pitch_deg: k.pitch_deg,
    }
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum()
}

/// The point past `end` mirrored from `inner`: `2 end - inner`, the end tangent of a spline
/// that keeps its last segment's direction.
fn phantom(end: [f32; 3], inner: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|k| 2.0 * end[k] - inner[k])
}

/// Key `k`'s yaw unwrapped from key 0 along the shortest arc between neighbours.
fn unwrapped_yaw(keys: &[Keyframe], k: usize) -> f32 {
    let mut yaw = keys[0].yaw_deg;
    for w in keys[..=k].windows(2) {
        yaw += shortest_arc(w[1].yaw_deg - w[0].yaw_deg);
    }
    yaw
}

/// `d` wrapped into `(-180, 180]`.
fn shortest_arc(d: f32) -> f32 {
    let r = d.rem_euclid(360.0);
    if r > 180.0 { r - 360.0 } else { r }
}

/// Barry and Goldman's pyramid for the centripetal Catmull-Rom segment between `p1` and `p2`
/// at `u` in `[0, 1]`.
fn centripetal(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3], p3: [f32; 3], u: f32) -> [f32; 3] {
    // Knot spacing: the square root of the distance, kept off zero for repeated points.
    let step = |a: [f32; 3], b: [f32; 3]| dist2(a, b).sqrt().sqrt().max(1e-4);
    let t0 = 0.0;
    let t1 = t0 + step(p0, p1);
    let t2 = t1 + step(p1, p2);
    let t3 = t2 + step(p2, p3);
    let t = t1 + u * (t2 - t1);
    let lerp = |a: [f32; 3], b: [f32; 3], ta: f32, tb: f32| {
        let w = (t - ta) / (tb - ta);
        [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * w)
    };
    let a1 = lerp(p0, p1, t0, t1);
    let a2 = lerp(p1, p2, t1, t2);
    let a3 = lerp(p2, p3, t2, t3);
    let b1 = lerp(a1, a2, t0, t2);
    let b2 = lerp(a2, a3, t1, t3);
    lerp(b1, b2, t1, t2)
}

/// A monotone cubic through `value(k)` at the keys' times, sampled at `t_s` inside segment
/// `[i, i + 1]`: Fritsch and Butland's tangents, zero where the secants change sign, so the
/// curve never passes a key's value inside a segment.
fn monotone(keys: &[Keyframe], i: usize, t_s: f32, value: impl Fn(usize) -> f32) -> f32 {
    let n = keys.len();
    let secant = |k: usize| (value(k + 1) - value(k)) / (keys[k + 1].t_s - keys[k].t_s);
    let tangent = |k: usize| -> f32 {
        // A leg's first and last keys take their one segment's secant.
        if k == 0 || keys[k].cut {
            return secant(k);
        }
        if k == n - 1 || keys[k + 1].cut {
            return secant(k - 1);
        }
        let (d0, d1) = (secant(k - 1), secant(k));
        if d0 == 0.0 || d1 == 0.0 || (d0 > 0.0) != (d1 > 0.0) {
            return 0.0;
        }
        let h0 = keys[k].t_s - keys[k - 1].t_s;
        let h1 = keys[k + 1].t_s - keys[k].t_s;
        3.0 * (h0 + h1) / ((2.0 * h1 + h0) / d0 + (h1 + 2.0 * h0) / d1)
    };
    let h = keys[i + 1].t_s - keys[i].t_s;
    let s = (t_s - keys[i].t_s) / h;
    let (y0, y1) = (value(i), value(i + 1));
    let (m0, m1) = (tangent(i) * h, tangent(i + 1) * h);
    let s2 = s * s;
    let s3 = s2 * s;
    (2.0 * s3 - 3.0 * s2 + 1.0) * y0
        + (s3 - 2.0 * s2 + s) * m0
        + (-2.0 * s3 + 3.0 * s2) * y1
        + (s3 - s2) * m1
}

/// How a path plays: once as a benchmark, or looping as a tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathMode {
    /// Once, by wall time; the run ends at the path's end.
    Bench,
    /// Looping, until the tester takes the camera.
    Tour,
}

impl PathMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bench => "bench",
            Self::Tour => "tour",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Bench, Self::Tour]
            .into_iter()
            .find(|m| m.name() == name)
    }

    /// The flags a run in this mode adds to its scene's [`Scene::flags`]: a benchmark runs
    /// with the headlamp off (`--lamp off`, also the fly-through's default), so its frame
    /// times read the world's own light in every scene whatever the default; a tour adds none
    /// and keeps the fly-through's lamp default (off; `F7` turns it on), since a tester flies it.
    pub fn flags(self) -> &'static [&'static str] {
        match self {
            Self::Bench => &["--lamp", "off"],
            Self::Tour => &[],
        }
    }
}

/// Who drives the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drive {
    /// The path, at `t_s` seconds into it.
    Path { t_s: f32 },
    /// The tester, in free flight.
    Free,
    /// The run was ended before the benchmark path's end.
    Aborted,
    /// The run ended: the benchmark path's end, or `Esc` in a tour.
    Done,
}

/// The inputs a path player reads in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    /// A move key or the move stick.
    pub moved: bool,
    /// Mouse motion or the look stick.
    pub looked: bool,
    /// A dig (the left click or `R2`).
    pub dug: bool,
    /// `T`: resume the tour.
    pub resume: bool,
    /// `Esc`: end the run.
    pub escape: bool,
}

impl Controls {
    /// This frame's controls from the window's input: the move keys (`W A S D`, `Space`, `C`)
    /// or the pad's move stick and `R1`/`L1`; mouse motion or the look stick; the left click or
    /// `R2` past half its travel; `T`; `Esc`.
    pub fn read(input: &Input) -> Self {
        let stick = |x: Axis, y: Axis| input.axis(x).hypot(input.axis(y)) > DEAD_ZONE;
        let [dx, dy] = input.mouse_delta();
        Self {
            moved: [
                KeyCode::KeyW,
                KeyCode::KeyA,
                KeyCode::KeyS,
                KeyCode::KeyD,
                KeyCode::Space,
                KeyCode::KeyC,
            ]
            .into_iter()
            .any(|k| input.held(k))
                || stick(Axis::MoveX, Axis::MoveY)
                || input.pad_held(PadButton::R1)
                || input.pad_held(PadButton::L1),
            looked: dx != 0.0 || dy != 0.0 || stick(Axis::LookX, Axis::LookY),
            dug: input.clicked(MouseButton::Left) || input.axis(Axis::TriggerR) > 0.5,
            resume: input.pressed(KeyCode::KeyT),
            escape: input.pressed(KeyCode::Escape),
        }
    }
}

/// A stick deflection under this reads as no input (the fly-through's own dead zone).
const DEAD_ZONE: f32 = 0.15;

/// A path played as a benchmark or a tour: its drive, and the seconds since the run's first
/// frame, which the report splits into the warm-up and the measured span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPlayer {
    pub path: &'static CameraPath,
    pub mode: PathMode,
    pub drive: Drive,
    /// Seconds since the first frame.
    pub clock_s: f32,
}

impl PathPlayer {
    pub fn new(path: &'static CameraPath, mode: PathMode) -> Self {
        Self {
            path,
            mode,
            drive: Drive::Path { t_s: 0.0 },
            clock_s: 0.0,
        }
    }

    /// Advances by `dt` seconds with this frame's `controls`, the camera's eye at `eye`, and
    /// returns the pose the path sets this frame (`None` while the tester flies or after the
    /// run ended). A benchmark reads only `Esc`.
    pub fn step(&mut self, dt: f32, controls: Controls, eye: [f32; 3]) -> Option<PathPose> {
        self.clock_s += dt;
        let end = self.path.duration_s();
        self.drive = match (self.drive, self.mode) {
            (Drive::Aborted | Drive::Done, _) => self.drive,
            (Drive::Path { .. }, PathMode::Bench) if controls.escape => Drive::Aborted,
            (_, PathMode::Tour) if controls.escape => Drive::Done,
            (Drive::Path { t_s }, PathMode::Bench) => {
                let t = t_s + dt;
                if t >= end {
                    Drive::Done
                } else {
                    Drive::Path { t_s: t }
                }
            }
            (Drive::Path { .. }, PathMode::Tour)
                if controls.moved || controls.looked || controls.dug =>
            {
                Drive::Free
            }
            (Drive::Path { t_s }, PathMode::Tour) => Drive::Path {
                t_s: if end > 0.0 { (t_s + dt) % end } else { 0.0 },
            },
            (Drive::Free, _) if controls.resume => Drive::Path {
                t_s: self.path.nearest_time(eye),
            },
            (Drive::Free, _) => Drive::Free,
        };
        match self.drive {
            Drive::Path { t_s } => Some(self.path.sample(t_s)),
            _ => None,
        }
    }

    /// Steps an offline take (`--take DIR`, ADR-0120) to exact integer frame `frame`
    /// (`frame / 60` s): returns `None` and sets `Drive::Done` once `frame >= take_frames()`.
    pub fn step_take(&mut self, frame: u32) -> Option<PathPose> {
        if frame >= self.path.take_frames() {
            self.drive = Drive::Done;
            return None;
        }
        let t_s = CameraPath::take_time_s(frame);
        self.clock_s = t_s;
        self.drive = Drive::Path { t_s };
        Some(self.path.sample(t_s))
    }

    /// Whether the run is over.
    pub fn ended(&self) -> bool {
        matches!(self.drive, Drive::Aborted | Drive::Done)
    }

    /// The report's `ended`: `aborted` for a benchmark stopped before its end, else
    /// `completed`.
    pub fn ended_word(&self) -> &'static str {
        match (self.mode, self.drive) {
            (PathMode::Bench, Drive::Done) | (PathMode::Tour, _) => "completed",
            (PathMode::Bench, _) => "aborted",
        }
    }
}

/// An input event of the fly-through's window, as the tester mode's filter sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TesterInput {
    Key(KeyCode),
    /// A pad button.
    Pad(PadButton),
    /// Mouse motion (or the look stick).
    MouseLook,
    Click(MouseButton),
}

/// What an input does under `--tester`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TesterAction {
    Move,
    Look,
    Dig,
    /// `F1`: the help panel.
    Help,
    /// `T`: resume the tour.
    Resume,
    /// `Esc`: end the run.
    End,
}

/// The keys `--tester` moves the camera with: `W A S D`, `Space` and `C` (up and down), `Shift`
/// (faster).
pub const TESTER_MOVE_KEYS: [KeyCode; 7] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::Space,
    KeyCode::KeyC,
    KeyCode::ShiftLeft,
];

/// The pad buttons `--tester` moves the camera with: `R1` and `L1` (up and down), `R3`
/// (faster).
pub const TESTER_MOVE_PAD: [PadButton; 3] = [PadButton::R1, PadButton::L1, PadButton::R3];

/// The tester mode's filter: movement, look, the left click's dig, `F1`, `T` and `Esc` map to
/// their action; every other key and button (the debug keys, the menu's `Tab` and the pad's
/// `Start` among them) to none. The frame loop passes on only what maps
/// (`run::frame`'s key step).
pub fn tester_action(input: TesterInput) -> Option<TesterAction> {
    match input {
        TesterInput::Key(k) if TESTER_MOVE_KEYS.contains(&k) => Some(TesterAction::Move),
        TesterInput::Key(KeyCode::F1) => Some(TesterAction::Help),
        TesterInput::Key(KeyCode::KeyT) => Some(TesterAction::Resume),
        TesterInput::Key(KeyCode::Escape) => Some(TesterAction::End),
        TesterInput::Key(_) => None,
        TesterInput::Pad(b) if TESTER_MOVE_PAD.contains(&b) => Some(TesterAction::Move),
        TesterInput::Pad(_) => None,
        TesterInput::MouseLook => Some(TesterAction::Look),
        TesterInput::Click(MouseButton::Left) => Some(TesterAction::Dig),
        TesterInput::Click(_) => None,
    }
}
