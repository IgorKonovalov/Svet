//! Showcase shot paths (`TAKES`, Plan 0146 Phase 2): keyframed flights composed for the
//! showcase video (`docs/showcase-script.md`), rendered offline with `--take DIR` (ADR-0120)
//! or previewed live with `--path NAME --path-mode tour`.
//!
//! Every path is laid against its scene's world at [`super::PATH_SEED`] (with `--trees sparse`
//! for `Outdoor`, `Woods` and `CastleSun` per `cli::parse::check_path`, while `--sun`, `--time`,
//! `--moon-phase`, `--entities`, `--entities-walk` and `--model` vary freely) and checked by
//! `every_take_flies_in_air` in `tests/cpu/path.rs`.

use super::{CameraPath, Scene, key};

/// Segment 1 (The world): low along the ruins canyon floor past the layered red-rock walls
/// and out over the rippled `LIQUID` canyon lake (`--source ruins --time 09:00`).
pub const RUINS_CANYON: CameraPath = CameraPath {
    name: "ruins-canyon",
    scene: Scene::Ruins,
    keys: &[
        key(0.0, [2135.5, 1136.5, -500.5], 162.0, -10.0),
        key(9.0, [2010.5, 1270.5, -516.5], 172.0, -14.0),
        key(18.5, [1885.5, 1406.5, -531.5], 180.0, -16.0),
        key(28.0, [1700.5, 1300.5, -499.5], 185.0, -12.0),
    ],
};

/// Segment 2 (Based on nature): rising from the reflective canyon lake up toward the eroded
/// basin's overlook and 1 km far-field horizon (`--source ruins --time 09:00`).
pub const RUINS_OVERLOOK: CameraPath = CameraPath {
    name: "ruins-overlook",
    scene: Scene::Ruins,
    keys: &[
        key(0.0, [1700.5, 1175.5, -525.5], 135.0, -14.0),
        key(7.0, [1525.5, 1075.5, -444.5], 100.0, -18.0),
        key(14.5, [1350.5, 1000.5, -329.5], 76.0, -25.0),
        key(22.0, [1200.5, 800.5, -279.5], 68.0, -24.0),
    ],
};

/// Segment 2 (Based on nature): the grown multi-species forest's grove edge under the owner's
/// fixed low sun (`--source outdoor --spawn edge --trees sparse --woods biomes --sun 15,215`).
pub const WOODS_EDGE: CameraPath = CameraPath {
    name: "woods-edge",
    scene: Scene::Woods,
    keys: &[
        key(0.0, [240.5, 400.5, 628.5], 90.0, -10.0),
        key(6.5, [200.5, 360.5, 660.5], 68.0, -22.0),
        key(13.0, [160.5, 320.5, 690.5], 45.0, -28.0),
        key(24.0, [480.5, 500.5, 820.5], 10.0, -6.0),
    ],
};

/// Segment 3 (Light): the outdoor castle church's sunset nave, sweeping down the nave into
/// the golden volumetric west-portal sun shaft and backlit stained-glass West Rose
/// (`--source outdoor --castle --time 17:56`).
pub const CASTLE_NAVE: CameraPath = CameraPath {
    name: "castle-nave",
    scene: Scene::CastleSun,
    keys: &[
        key(0.0, [70.5, 980.5, 613.5], 180.0, 12.0),
        key(5.0, [15.5, 980.5, 638.5], 180.0, 15.0),
        key(11.0, [-74.5, 980.5, 690.5], 180.0, 8.0),
        key(14.0, [-94.5, 980.5, 702.5], 180.0, 4.0),
    ],
};

/// Segment 3 (Light): the ruins lake at night, gliding over rippled water reflections and
/// pitching up to the BSC5 J2000 constellations, Milky Way and full moon
/// (`--source ruins --time 00:00 --moon-phase 180`).
pub const RUINS_NIGHT: CameraPath = CameraPath {
    name: "ruins-night",
    scene: Scene::Ruins,
    keys: &[
        key(0.0, [1885.5, 1406.5, -531.5], 180.0, -14.0),
        key(5.5, [1810.5, 1365.5, -520.5], 180.0, -4.0),
        key(10.5, [1745.5, 1330.5, -508.5], 182.0, 12.0),
        key(14.0, [1700.5, 1300.5, -499.5], 185.0, 22.0),
    ],
};

/// Segment 3 (Light): the showcase cavern's glowing crystal clusters in seven hues, headlamp
/// off (`--source showcase`).
pub const SHOWCASE_CRYSTALS: CameraPath = CameraPath {
    name: "showcase-crystals",
    scene: Scene::Showcase,
    keys: &[
        key(0.0, [549.5, 339.5, 156.0], 0.0, 1.0),
        key(3.5, [621.5, 351.5, 159.5], -35.0, -2.0),
        key(7.5, [585.5, 199.5, 134.0], 179.0, 8.0),
        key(10.0, [525.5, 185.0, 152.5], 138.0, 11.0),
    ],
};

/// Segment 6 (Entities): sunlit open wildflower glade hillcrest (`Woods::Biomes`) starting
/// above `(-143.5, 408.5)` so `--entities 1 --entities-walk on` spawns a hero spider cleanly
/// on the convex hilltop dome (zero bush, body, or upper-leg clipping across all 841 ticks,
/// guarded by `entities_hills_spider_walks_unclipped` in `tests/cpu/path.rs`), then orbiting
/// 9 m out as it climbs the crest, turns smoothly across the summit, and strides down the
/// sunlit flank with crisp cast shadows (`--source outdoor --spawn edge --trees sparse
/// --woods biomes --time 11:30 --entities 1 --entities-walk on --model .../spider.rig`).
pub const ENTITIES_HILLS: CameraPath = CameraPath {
    name: "entities-hills",
    scene: Scene::Woods,
    keys: &[
        key(0.0, [-143.5, 408.5, 668.5], 0.0, -58.0),
        key(3.0, [-205.5, 415.5, 672.5], 23.0, -25.0),
        key(6.5, [-212.5, 468.5, 682.5], 20.0, -26.0),
        key(10.0, [-195.5, 485.5, 688.5], 32.0, -25.0),
        key(14.0, [-145.5, 455.5, 672.5], 39.0, -24.0),
    ],
};

/// Segment 10 (Close, part 1): the hills' crusader fortress at dusk, sweeping along the
/// cypress processional way from `approach` toward the Gothic church spires backed by 1 km
/// stamped far-field hills (`--source outdoor --castle --time 18:30`).
pub const CASTLE_CLOSE: CameraPath = CameraPath {
    name: "castle-close",
    scene: Scene::CastleSun,
    keys: &[
        key(0.0, [-415.5, 980.5, 556.5], 0.0, 14.0),
        key(10.0, [-249.5, 980.5, 558.5], 0.0, 8.0),
    ],
};

/// Segment 10 (Close, part 2): the fortress night skyline over the battlements and Gothic
/// spires as warm courtyard braziers and stained-glass lancets glow beneath J2000
/// constellations and the Milky Way (`--source outdoor --castle --time 00:00 --moon-phase 45`).
pub const CASTLE_NIGHT: CameraPath = CameraPath {
    name: "castle-night",
    scene: Scene::CastleSun,
    keys: &[
        key(0.0, [-569.5, 390.5, 698.5], 45.0, 12.0),
        key(5.0, [-440.5, 350.5, 730.5], 60.0, 8.0),
        key(10.0, [-260.5, 340.5, 760.5], 76.0, 4.0),
    ],
};

/// Notre-Dame de Paris Crossing & Transept Roses take: gliding northward inside the Crossing
/// toward the sunless cobalt North Rose and pivoting south toward the backlit South Rose
/// (`--source notre-dame --time 12:00`, `Plan 0179 Phase 3`).
pub const NOTRE_DAME_ROSES: CameraPath = CameraPath {
    name: "notre-dame-roses",
    scene: Scene::NotreDame,
    keys: &[
        key(0.0, [1416.5, -140.5, 180.5], 90.0, 22.0),
        key(5.0, [1416.5, 120.5, 260.5], 90.0, 24.0),
        key(10.0, [1416.5, 60.5, 240.5], -90.0, 22.0),
        key(14.0, [1416.5, -120.5, 220.5], -90.0, 24.0),
    ],
};

/// Every showcase take path, also accepted by `--path NAME`.
pub const TAKES: &[CameraPath] = &[
    RUINS_CANYON,
    RUINS_OVERLOOK,
    WOODS_EDGE,
    CASTLE_NAVE,
    RUINS_NIGHT,
    SHOWCASE_CRYSTALS,
    ENTITIES_HILLS,
    CASTLE_CLOSE,
    CASTLE_NIGHT,
    NOTRE_DAME_ROSES,
];
