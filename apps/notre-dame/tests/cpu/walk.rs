//! `5 cm` (`0.05 m`) `svet-sim` walkability tests across Notre-Dame de Paris (`Plan 0177 Phase 4`):
//! walks a `ControllerSettings::for_voxel_size(0.05)` body from the Parvis through all three
//! splayed West Portal thresholds to the Crossing, and climbs the North Tower helical stone
//! staircase from `z = 0` all the way onto the `46.0 m` (`z = 920`) Chimera Gallery sky-bridge
//! with `embedded == false` on every tick.

use notre_dame::{
    NotreDameSource, PARVIS_Z, materials,
    plan::{CENTRAL_PORTAL_Y, CHIMERA_GALLERY_Z, CROSSING_MID_X, NORTH_PORTAL_Y, SOUTH_PORTAL_Y},
};
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput, overlaps};
use svet_world::{ChunkExtent, FIXED_ONE, Fixed3, World};

/// Walks `state` toward target voxel `(tx, ty)` using `1`-voxel/tick (`3 m/s` at `60 Hz`)
/// horizontal steps, asserting `embedded == false` and `!overlaps(...)` on every single tick.
fn walk_to_xy(
    world: &World,
    ctrl: &CharacterController,
    state: &mut CharacterState,
    target_xy: [i32; 2],
    max_ticks: usize,
    label: &str,
) {
    let goal = target_xy.map(|v| i64::from(v) * FIXED_ONE + FIXED_ONE / 2);
    for tick in 0..max_ticks {
        let dx = goal[0] - state.foot.0[0];
        let dy = goal[1] - state.foot.0[1];
        if dx.abs() <= FIXED_ONE / 2 && dy.abs() <= FIXED_ONE / 2 {
            // Settle vertical grounding for 8 ticks at arrival.
            for _ in 0..8 {
                let r = ctrl.tick(world, state, &MoveInput::default());
                assert!(!r.embedded, "{label}: embedded during arrival settle");
                assert!(
                    !overlaps(world, &ctrl.body(state.foot.0)),
                    "{label}: overlapped solid during arrival settle"
                );
            }
            return;
        }
        let step = FIXED_ONE; // 1.0 voxel = 5 cm per tick (`3.0 m/s` at `60 Hz`)
        let wish = [dx.clamp(-step, step), dy.clamp(-step, step)];
        let r = ctrl.tick(
            world,
            state,
            &MoveInput {
                wish,
                jump: false,
                climb: false,
            },
        );
        assert!(
            !r.embedded,
            "{label}: embedded at tick {tick}, foot={:?}",
            state.foot
        );
        assert!(
            !overlaps(world, &ctrl.body(state.foot.0)),
            "{label}: overlapped solid at tick {tick}, foot={:?}",
            state.foot
        );
    }
    panic!(
        "{label}: did not reach {target_xy:?} within {max_ticks} ticks (stuck at {:?})",
        state.foot.0.map(|v| v / FIXED_ONE)
    );
}

#[test]
fn five_cm_body_walks_from_parvis_through_all_three_west_portals_to_crossing() {
    let src = NotreDameSource::standalone(1);
    // Compact ground corridor (`x in [-128, 1600)`, `y in [-384, 384)`, `z in [-64, 128)`)
    // covering the Parvis steps, all three West Portal *tambours*, Nave, Aisles and the
    // stepped `z = 0..18` Crossing Sanctuary platform.
    let world = World::generate(
        ChunkExtent::new([-2, -6, -1], [25, 6, 2]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);

    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));
    let south_waypoints: &[[i32; 2]] = &[
        [66, SOUTH_PORTAL_Y + 22],
        [66, -276],
        [136, -276],
        [136, -194],
        [1380, -194],
        [1380, 0],
    ];
    let central_waypoints: &[[i32; 2]] = &[[66, 24], [66, 82], [140, 82], [180, 0], [1380, 0]];
    let north_waypoints: &[[i32; 2]] = &[
        [66, NORTH_PORTAL_Y - 24],
        [66, 256],
        [136, 256],
        [136, 194],
        [1380, 194],
        [1380, 0],
    ];

    for (portal_name, py, leaf_y, waypoints) in [
        (
            "South Portal (St. Anne)",
            SOUTH_PORTAL_Y,
            SOUTH_PORTAL_Y + 22,
            south_waypoints,
        ),
        (
            "Central Portal (Last Judgment)",
            CENTRAL_PORTAL_Y,
            24,
            central_waypoints,
        ),
        (
            "North Portal (Virgin)",
            NORTH_PORTAL_Y,
            NORTH_PORTAL_Y - 24,
            north_waypoints,
        ),
    ] {
        // Central `y = py` holds the sculpted Gothic trumeau pier, while each flanking door leaf
        // (`>= 44` voxels wide) enters its dark-oak *tambour* vestibule and exits laterally into
        // the open marble checkerboard Nave/Aisles up onto the `z = 18` Crossing Sanctuary.
        assert_ne!(
            src.material([22, py, 24]),
            svet_world::AIR,
            "{portal_name}: central trumeau pier expected at y={py}"
        );
        let start_foot = [
            -80 * FIXED_ONE + FIXED_ONE / 2,
            i64::from(leaf_y) * FIXED_ONE + FIXED_ONE / 2,
            i64::from(PARVIS_Z) * FIXED_ONE,
        ];
        assert!(
            !overlaps(&world, &ctrl.body(start_foot)),
            "{portal_name}: spawn on Parvis overlaps solid"
        );
        let mut state = CharacterState::new(Fixed3(start_foot));

        for &wp in waypoints {
            walk_to_xy(&world, &ctrl, &mut state, wp, 2000, portal_name);
        }
        assert_eq!(
            state.foot.0[2],
            18 * FIXED_ONE,
            "{portal_name}: body did not climb stepped Crossing Sanctuary platform onto z = 18"
        );
        assert!(
            state.grounded,
            "{portal_name}: body not grounded on Crossing Sanctuary"
        );
        let _ = CROSSING_MID_X;
    }
}

#[test]
fn five_cm_body_climbs_north_tower_stair_to_46m_chimera_gallery_without_embedding() {
    let src = NotreDameSource::standalone(1);
    // Compact `476`-chunk vertical slice (`x in [0, 256)`, `y in [0, 448)`, `z in [-64, 1024)`)
    // enclosing the North Tower ground chamber, helical stairwell (`z = 0..920`) and Chimera Gallery.
    let world = World::generate(ChunkExtent::new([0, 0, -1], [4, 7, 16]), &src, &materials())
        .with_voxel_size(0.05);

    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));
    let start_foot = [
        116 * FIXED_ONE + FIXED_ONE / 2,
        i64::from(NORTH_PORTAL_Y) * FIXED_ONE + FIXED_ONE / 2,
        0,
    ];
    assert!(
        !overlaps(&world, &ctrl.body(start_foot)),
        "North Tower vestibule spawn overlaps solid"
    );
    let mut state = CharacterState::new(Fixed3(start_foot));

    // Enter the ground-floor stairwell doorway (`y = 264..276`) onto Turn 0 SW landing `(116, 296, 0)`.
    walk_to_xy(&world, &ctrl, &mut state, [116, 296], 180, "stair entrance");
    assert_eq!(state.foot.0[2], 0);

    // Climb all 10 helical turns (`k = 0..=9`) around the `[136..168, 316..348]` stone newel up
    // to the top NW landing at `z = 920` (`46.00 m`).
    for k in 0..=9 {
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            [188, 296],
            160,
            "south flight -> SE",
        );
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            [188, 368],
            160,
            "east flight -> NE",
        );
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            [116, 368],
            160,
            "north flight -> NW",
        );
        if k < 9 {
            walk_to_xy(
                &world,
                &ctrl,
                &mut state,
                [116, 296],
                160,
                "west flight -> SW",
            );
        }
    }

    assert_eq!(
        state.foot.0[2],
        i64::from(CHIMERA_GALLERY_Z) * FIXED_ONE,
        "top stairwell NW landing must reach exact z = 920 (46.0 m)"
    );
    assert!(state.grounded);

    // Step westward out through the upper turret doorway (`x in 84..96`) onto the Chimera Gallery
    // (`x = 52, y = 368, z = 920`) and walk south out onto the central Chimera Gallery sky-bridge
    // (`x = 52, y = 32, z = 920`) overlooking the Parvis at `46.0 m`!
    walk_to_xy(
        &world,
        &ctrl,
        &mut state,
        [52, 368],
        140,
        "chimera gallery exit doorway",
    );
    walk_to_xy(
        &world,
        &ctrl,
        &mut state,
        [52, 32],
        500,
        "chimera gallery sky-bridge walk",
    );
    assert_eq!(
        state.foot.0[2],
        i64::from(CHIMERA_GALLERY_Z) * FIXED_ONE,
        "Chimera Gallery walk must remain level at z = 920 (46.0 m)"
    );
    assert!(state.grounded);
}

/// Plan 0222 Phase 3 Done-when (c):
/// Parvis holds *Point Zéro* flush at `[-560, 0, PARVIS_Z - 1]` and the bronze Charlemagne
/// equestrian monument on its south pedestal (`[-260, -500]`) without obstructing `5 cm` walks.
#[test]
fn parvis_point_zero_and_charlemagne_monument_preserve_walkability() {
    use notre_dame::landmarks::{
        CHARLEMAGNE_PEDESTAL_CENTER, CHARLEMAGNE_PEDESTAL_TOP_Z, POINT_ZERO_XY,
    };
    use svet_world::AIR;

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. *Point Zero* bronze medallion & gilded 8-point compass star flush at `[-560, 0, PARVIS_Z - 1]`:
    assert_eq!(POINT_ZERO_XY, [-560, 0]);
    assert_eq!(src.material([-560, 0, PARVIS_Z - 1]), rows.bronze);
    assert_eq!(src.material([-556, 0, PARVIS_Z - 1]), rows.gilt);
    assert_eq!(src.material([-550, 0, PARVIS_Z - 1]), rows.trim);
    assert_eq!(src.material([-560, 0, PARVIS_Z]), AIR);

    // 2. Moulded stone pedestal + bronze/gilt Charlemagne equestrian monument on the South Parvis:
    let [cx, cy] = CHARLEMAGNE_PEDESTAL_CENTER;
    assert!(rows.is_stone(src.material([cx, cy, CHARLEMAGNE_PEDESTAL_TOP_Z - 2])));
    let mut bronze_vox = 0usize;
    let mut gilt_vox = 0usize;
    for z in (CHARLEMAGNE_PEDESTAL_TOP_Z..CHARLEMAGNE_PEDESTAL_TOP_Z + 86).step_by(2) {
        for dy in (-22..=22).step_by(2) {
            for dx in (-36..=36).step_by(2) {
                let m = src.material([cx + dx, cy + dy, z]);
                if m == rows.bronze || m == rows.verdigris_dark || m == rows.verdigris {
                    bronze_vox += 1;
                } else if m == rows.gilt {
                    gilt_vox += 1;
                }
            }
        }
    }
    assert!(
        bronze_vox >= 800 && gilt_vox >= 8,
        "Charlemagne equestrian statue missing bronze ({bronze_vox}) or gilt crown/sceptre ({gilt_vox})"
    );

    // 3. Walk a `5 cm` character straight across *Point Zero* (`[-610, 0] -> [-510, 0]`) and
    // past the Charlemagne monument esplanade (`[-340, -456] -> [-180, -456]`) with zero overlap:
    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));

    let pz_world = World::generate(
        ChunkExtent::new([-10, -1, -1], [-8, 1, 1]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);
    let mut pz_state = CharacterState::new(Fixed3([
        -610 * FIXED_ONE + FIXED_ONE / 2,
        FIXED_ONE / 2,
        i64::from(PARVIS_Z) * FIXED_ONE,
    ]));
    walk_to_xy(
        &pz_world,
        &ctrl,
        &mut pz_state,
        [-510, 0],
        240,
        "Point Zero walk",
    );
    assert_eq!(pz_state.foot.0[2], i64::from(PARVIS_Z) * FIXED_ONE);
    assert!(pz_state.grounded);

    let ch_world = World::generate(
        ChunkExtent::new([-6, -9, -1], [-2, -6, 3]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);
    let mut ch_state = CharacterState::new(Fixed3([
        -340 * FIXED_ONE + FIXED_ONE / 2,
        -456 * FIXED_ONE + FIXED_ONE / 2,
        i64::from(PARVIS_Z) * FIXED_ONE,
    ]));
    walk_to_xy(
        &ch_world,
        &ctrl,
        &mut ch_state,
        [-180, -456],
        320,
        "Charlemagne esplanade walk",
    );
    assert_eq!(ch_state.foot.0[2], i64::from(PARVIS_Z) * FIXED_ONE);
    assert!(ch_state.grounded);
}

/// Plan 0223 Phase 3 Done-when:
/// Walks a `0.05 m` `CharacterController` from the Parvis through the Central Portal's south
/// *tambour* arch onto the open chair-free marble checkerboard Nave, climbs the stepped
/// Crossing Sanctuary platform (`z = 0 -> 6 -> 12 -> 18`), circumnavigates Jean Touret's
/// bronze Crossing Altar on all four sides atop `z = 18`, descends the eastern sanctuary steps
/// into the Choir (`z = 0`), and loops around the outside of the Crossing Sanctuary past both
/// the SE-pier *Vierge du Pilier* and SW-pier St. Denis with `embedded == false` and `!overlaps`
/// on every tick.
#[test]
fn five_cm_body_circumnavigates_crossing_sanctuary_touret_altar_and_choir_descent() {
    let src = NotreDameSource::standalone(1);
    let world = World::generate(
        ChunkExtent::new([-2, -4, -1], [26, 4, 2]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);

    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));
    let start_foot = [
        -80 * FIXED_ONE + FIXED_ONE / 2,
        -24 * FIXED_ONE + FIXED_ONE / 2,
        i64::from(PARVIS_Z) * FIXED_ONE,
    ];
    assert!(!overlaps(&world, &ctrl.body(start_foot)));
    let mut state = CharacterState::new(Fixed3(start_foot));

    // 1. Parvis -> Central Portal south leaf -> south tambour doorway -> open checkerboard Nave:
    for wp in [[66, -24], [66, -82], [140, -82], [180, 0], [1260, 0]] {
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            wp,
            1600,
            "nave south-tambour approach",
        );
    }
    assert_eq!(
        state.foot.0[2], 0,
        "open checkerboard Nave must remain level at z = 0"
    );
    assert!(state.grounded);

    // 2. Ascend 3 west marble steps onto Crossing Sanctuary (`z = 18`) and circumnavigate
    // Jean Touret's bronze Crossing Altar (`x in [1436, 1468), y in [-28, 28)`):
    for wp in [
        [1380, 0],
        [1380, -56],
        [1500, -56],
        [1500, 56],
        [1380, 56],
        [1380, 0],
        [1380, -56],
        [1500, -56],
        [1500, 0],
    ] {
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            wp,
            600,
            "Touret altar sanctuary circuit",
        );
        assert_eq!(
            state.foot.0[2],
            18 * FIXED_ONE,
            "sanctuary top deck circuit dropped off z = 18 at {wp:?}"
        );
        assert!(state.grounded);
    }

    // 3. Descend 3 east marble steps into the Choir (`z = 0`), re-cross the Sanctuary to the
    // south steps, and walk past both SE-pier Vierge du Pilier and SW-pier St. Denis:
    walk_to_xy(
        &world,
        &ctrl,
        &mut state,
        [1585, 4],
        300,
        "east sanctuary descent to Choir",
    );
    assert_eq!(state.foot.0[2], 0);
    assert!(state.grounded);

    walk_to_xy(
        &world,
        &ctrl,
        &mut state,
        [1500, 4],
        300,
        "re-ascend east sanctuary steps",
    );
    assert_eq!(state.foot.0[2], 18 * FIXED_ONE);

    for wp in [[1500, -194], [1250, -194], [1250, 0]] {
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            wp,
            800,
            "south sanctuary descent & pillar statues loop",
        );
        assert_eq!(state.foot.0[2], 0);
        assert!(state.grounded);
    }
}
