//! `MaterialFlags::LIQUID` passability, wading drag, submerged swim buoyancy and surface-crossing
//! events in `svet-sim` (ADR-0135, Plan 0184 Phase 3).

use svet_sim::{Body, CharacterController, CharacterState, ControllerSettings, MoveInput, sweep};
use svet_world::{
    AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, LiquidOptics, Material, MaterialId,
    MaterialTable, World,
};

fn build_basin_world(
    with_liquid_row: bool,
    fill_water: bool,
    water_top_z: i32,
) -> (World, MaterialId) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let water = if with_liquid_row {
        table.push(Material::liquid("water", LiquidOptics::default()))
    } else {
        0
    };
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &FnSource(move |[x, _y, z]: [i32; 3]| {
            if z < 0 || (x < 0 && z < 12) {
                rock
            } else if fill_water && x >= 0 && z < water_top_z {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    (world, water)
}

/// Plan 0184 Phase 3: dry-world sweeps and multi-step `CharacterController` courses stay
/// bit-identical whether or not `MaterialTable` defines an unused `LIQUID` row.
#[test]
fn dry_world_sweeps_and_controller_courses_stay_bit_identical() {
    let (dry_no_row, _) = build_basin_world(false, false, 12);
    let (dry_with_row, _) = build_basin_world(true, false, 12);

    let probe = Body {
        foot: Fixed3([-20 * FIXED_ONE, 8 * FIXED_ONE, 18 * FIXED_ONE]),
        radius: 3 * FIXED_ONE,
        height: 18 * FIXED_ONE,
    };
    let delta = Fixed3([28 * FIXED_ONE, 3 * FIXED_ONE, -12 * FIXED_ONE]);
    assert_eq!(
        sweep(&dry_no_row, &probe, delta),
        sweep(&dry_with_row, &probe, delta),
        "dry sweep must stay bit-identical when MaterialTable holds an unused LIQUID row"
    );

    let controller = CharacterController::new(ControllerSettings::default());
    let run_course = |world: &World| {
        let mut st = CharacterState::new(Fixed3([-24 * FIXED_ONE, 8 * FIXED_ONE, 14 * FIXED_ONE]));
        let mut trace = Vec::with_capacity(48);
        for tick in 0..48 {
            let input = MoveInput {
                wish: [120, if tick % 8 < 4 { 24 } else { -24 }],
                jump: tick == 10 || tick == 28,
                climb: tick >= 30,
            };
            let r = controller.tick(world, &mut st, &input);
            assert_eq!(r.liquid_depth, 0);
            assert!(!r.entered_liquid);
            assert!(!r.exited_liquid);
            assert!(!st.in_liquid());
            assert_eq!(st.liquid_surface_z(), None);
            trace.push((st, r));
        }
        trace
    };
    assert_eq!(run_course(&dry_no_row), run_course(&dry_with_row));
}

/// Plan 0184 Phase 3: a character walking off a solid bank into `MaterialFlags::LIQUID` enters
/// the water instead of walking on its top face and reports `entered_liquid` on entry.
#[test]
fn walking_into_liquid_enters_water_instead_of_walking_on_surface() {
    let (world, _) = build_basin_world(true, true, 12);
    let controller = CharacterController::new(ControllerSettings::default());
    let mut st = CharacterState::new(Fixed3([-5 * FIXED_ONE, 8 * FIXED_ONE, 12 * FIXED_ONE]));

    // Settle onto the z = 12 dry stone bank first.
    let settle = controller.tick(&world, &mut st, &MoveInput::default());
    assert!(st.grounded && !st.in_liquid() && !settle.entered_liquid);
    assert_eq!(st.foot.0[2], 12 * FIXED_ONE);

    let forward = MoveInput {
        wish: [128, 0],
        jump: false,
        climb: false,
    };
    let mut entered_count = 0;
    for _ in 0..60 {
        let r = controller.tick(&world, &mut st, &forward);
        if r.entered_liquid {
            entered_count += 1;
        }
    }
    assert_eq!(
        entered_count, 1,
        "expected exactly one dry -> liquid transition"
    );
    assert!(st.in_liquid(), "character must be inside the liquid basin");
    assert_eq!(st.liquid_surface_z(), Some(12 * FIXED_ONE));
    assert!(
        st.foot.0[2] < 6 * FIXED_ONE,
        "character must sink through the z = 12 water surface toward the z = 0 bed, got z = {}",
        st.foot.0[2]
    );
}

/// Plan 0184 Phase 3: wading through waist-deep `LIQUID` decelerates horizontal displacement
/// deterministically compared to walking on the same dry floor.
#[test]
fn wading_drag_decelerates_horizontal_progress_deterministically() {
    let (dry_world, _) = build_basin_world(true, false, 9);
    let (wet_world, _) = build_basin_world(true, true, 9);
    let controller = CharacterController::new(ControllerSettings::default());

    let walk_distance = |world: &World| -> i64 {
        let mut st = CharacterState::new(Fixed3([8 * FIXED_ONE, 8 * FIXED_ONE, 0]));
        // Establish initial floor & liquid state before measuring 30 steady ticks.
        let _ = controller.tick(world, &mut st, &MoveInput::default());
        let x0 = st.foot.0[0];
        let input = MoveInput {
            wish: [128, 0],
            jump: false,
            climb: false,
        };
        for _ in 0..30 {
            let _ = controller.tick(world, &mut st, &input);
        }
        st.foot.0[0] - x0
    };

    let dry_dx = walk_distance(&dry_world);
    let wet_dx_a = walk_distance(&wet_world);
    let wet_dx_b = walk_distance(&wet_world);

    assert_eq!(dry_dx, 30 * 128);
    assert_eq!(
        wet_dx_a, wet_dx_b,
        "wading drag must be bit-identical across runs"
    );
    assert!(
        wet_dx_a > dry_dx / 2 && wet_dx_a < (dry_dx * 4) / 5,
        "waist-deep wading displacement ({wet_dx_a}) must decelerate clearly below dry ({dry_dx})"
    );
}

/// Plan 0184 Phase 3: a submerged character sinks slowly under damped underwater gravity when idle,
/// rises under `input.jump` swim input up to surface-treading height, and fires `exited_liquid`
/// when climbing out onto a dry pier.
#[test]
fn submerged_character_rises_on_swim_input_and_reports_exit_when_climbing_out() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let water = table.push(Material::liquid("water", LiquidOptics::default()));
    // Deep pool `z in 0..40` (`4.0 m`) for `x < 24`, with a dry stone pier at `x >= 24, z < 42`
    // (`0.2 m` above the `z = 40` water surface).
    let world = World::generate(
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        &FnSource(move |[x, _y, z]: [i32; 3]| {
            if z < 0 || (x >= 24 && z < 42) {
                rock
            } else if z < 40 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    let dry_air_world = World::generate(
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| if z < 0 { rock } else { AIR }),
        &table,
    );
    let controller = CharacterController::new(ControllerSettings::default());

    // 1. Passive underwater sink is strongly damped compared to dry free-fall.
    let mut st_water =
        CharacterState::new(Fixed3([12 * FIXED_ONE, 16 * FIXED_ONE, 20 * FIXED_ONE]));
    let mut st_air = st_water;
    for _ in 0..20 {
        let _ = controller.tick(&world, &mut st_water, &MoveInput::default());
        let _ = controller.tick(&dry_air_world, &mut st_air, &MoveInput::default());
    }
    let water_drop = 20 * FIXED_ONE - st_water.foot.0[2];
    let air_drop = 20 * FIXED_ONE - st_air.foot.0[2];
    assert!(
        water_drop > 0 && water_drop * 2 < air_drop,
        "underwater passive sink ({water_drop}) must be < 50 % of dry air fall ({air_drop})"
    );

    // 2. Submerged swim input (`jump: true`) lifts the body from near the pool floor up to the
    //    water surface (`z_surf = 40 * FIXED_ONE`).
    let mut swimmer = CharacterState::new(Fixed3([14 * FIXED_ONE, 16 * FIXED_ONE, 2 * FIXED_ONE]));
    let r0 = controller.tick(&world, &mut swimmer, &MoveInput::default());
    assert!(r0.entered_liquid && swimmer.in_liquid());
    assert_eq!(swimmer.liquid_surface_z(), Some(40 * FIXED_ONE));
    let z_bottom = swimmer.foot.0[2];

    let swim_up = MoveInput {
        wish: [0, 0],
        jump: true,
        climb: false,
    };
    for _ in 0..120 {
        let _ = controller.tick(&world, &mut swimmer, &swim_up);
    }
    let z_surface_tread = swimmer.foot.0[2];
    assert!(
        z_surface_tread >= 30 * FIXED_ONE,
        "swimmer must rise from z={z_bottom} to surface-treading height >= 30 vox, got {z_surface_tread}"
    );
    assert!(swimmer.in_liquid());

    // 3. Swim toward the `x = 24, z = 42` pier with `jump + climb` held to climb out onto dry land
    //    and observe `exited_liquid == true`.
    let swim_and_climb = MoveInput {
        wish: [128, 0],
        jump: true,
        climb: true,
    };
    let mut exited_count = 0;
    for _ in 0..120 {
        let r = controller.tick(&world, &mut swimmer, &swim_and_climb);
        if r.exited_liquid {
            exited_count += 1;
        }
        if !swimmer.in_liquid() && swimmer.grounded && swimmer.foot.0[0] >= 25 * FIXED_ONE {
            break;
        }
    }
    assert_eq!(
        exited_count, 1,
        "expected exited_liquid == true upon climbing onto dry pier"
    );
    assert!(!swimmer.in_liquid());
    assert_eq!(swimmer.liquid_depth(), 0);
    assert_eq!(swimmer.liquid_surface_z(), None);
    assert_eq!(swimmer.foot.0[2], 42 * FIXED_ONE);
}
