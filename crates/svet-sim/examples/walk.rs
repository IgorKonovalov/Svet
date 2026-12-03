//! A character walked across voxel terrain, headless and deterministic: a floor, a step it
//! climbs, a wall that stops it, then a jump. Positions are fixed point, 256 units a voxel.
//!
//!     cargo run -p svet-sim --example walk
//!
//! `docs/consumer-guide.md` quotes this file from its first `use` line, and
//! `scripts/check-guide-examples.mjs` holds the quote equal to it.

use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput};
use svet_world::{AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable, World};

fn main() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    // A floor below z = 0, a step 3 voxels high from x = 30, a wall from x = 50.
    let source = FnSource(move |[x, _, z]: [i32; 3]| match (x, z) {
        (_, ..0) | (30.., ..3) | (50.., _) => rock,
        _ => AIR,
    });
    let world = World::generate(ChunkExtent::new([-1; 3], [2; 3]), &source, &table);

    // A body 1.8 m tall and 0.6 m wide at 0.1 m a voxel; speeds are per tick.
    let controller = CharacterController::new(ControllerSettings {
        radius: 3 * FIXED_ONE,
        height: 18 * FIXED_ONE,
        step_height: 4 * FIXED_ONE,
        climb_height: 12 * FIXED_ONE,
        climb_speed: 64,
        gravity: -8,
        max_fall: 4 * FIXED_ONE,
        jump_speed: 160,
        ground_probe: 2,
    });
    let mut state = CharacterState::new(Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 0]));

    // Walk +x half a voxel a tick: the step lifts the body, the wall blocks it.
    let walk = MoveInput {
        wish: [FIXED_ONE / 2, 0],
        ..MoveInput::default()
    };
    let (mut stepped, mut blocked) = (0, 0);
    for _ in 0..120 {
        let r = controller.tick(&world, &mut state, &walk);
        (stepped, blocked) = (stepped + r.stepped as u32, blocked + r.blocked as u32);
    }
    assert_eq!(
        state.foot.0,
        [47 * FIXED_ONE, 10 * FIXED_ONE, 3 * FIXED_ONE]
    );
    assert!(state.grounded && stepped == 1 && blocked > 0);

    // A jump: off the ground, then back down on the same step.
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };
    controller.tick(&world, &mut state, &jump);
    let mut airborne = 1;
    while !controller
        .tick(&world, &mut state, &MoveInput::default())
        .grounded
    {
        airborne += 1;
    }
    assert_eq!(state.foot.0[2], 3 * FIXED_ONE);
    println!("stepped {stepped}, blocked {blocked} ticks, {airborne} ticks in the air");
}
