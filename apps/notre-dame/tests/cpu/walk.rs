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
    // Compact `600`-chunk ground corridor (`x in [-128, 1472)`, `y in [-256, 256)`, `z in [-64, 128)`)
    // covering the Parvis threshold steps, all three West Portals, Nave, Inner Aisles and Crossing.
    let world = World::generate(
        ChunkExtent::new([-2, -4, -1], [23, 4, 2]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);

    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));

    for (portal_name, py, leaf_y) in [
        (
            "South Portal (St. Anne)",
            SOUTH_PORTAL_Y,
            SOUTH_PORTAL_Y + 22,
        ),
        ("Central Portal (Last Judgment)", CENTRAL_PORTAL_Y, 24),
        ("North Portal (Virgin)", NORTH_PORTAL_Y, NORTH_PORTAL_Y - 24),
    ] {
        // Central `y = py` holds the sculpted Gothic trumeau pier, while each flanking door leaf
        // (`>= 44` voxels wide) walks unobstructed from the Parvis straight to the Crossing.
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

        // Walk due East up the Parvis threshold steps (`z = -6 -> 0`), through the splayed
        // West Portal leaf (`x in 0..40`), down the Nave / Inner Aisle to `x = CROSSING_MID_X` (`1,416`).
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            [CROSSING_MID_X, leaf_y],
            2000,
            portal_name,
        );
        assert_eq!(
            state.foot.0[2], 0,
            "{portal_name}: body did not climb Parvis steps onto z = 0 cathedral floor"
        );
        assert!(
            state.grounded,
            "{portal_name}: body not grounded at crossing arm"
        );

        // Converge onto the exact liturgical center of the Crossing `(1416, 0, 0)`.
        walk_to_xy(
            &world,
            &ctrl,
            &mut state,
            [CROSSING_MID_X, 0],
            420,
            portal_name,
        );
        assert_eq!(state.foot.0[2], 0);
        assert!(state.grounded);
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
