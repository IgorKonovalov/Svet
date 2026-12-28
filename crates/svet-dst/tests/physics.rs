//! Phase 3 DST tests: 8 seeded 128-tick physics runs verifying voxel census conservation up to
//! `SettleResult::{gained, lost}`, bit-identical `LogFile` byte replay, `svet_net::mem_pair()`
//! lockstep replication with `0` `Desync` errors, ddmin shrinking, and cross-platform vector
//! hash pinning (Plan 0172, `docs/nfr.md` §6).

use svet_dst::world_steps::{
    generate_physics_ops, physics_arena, run_liquid_physics_seed, run_physics_seed,
    shrink_physics_ops,
};
use svet_world::Op;
use svet_world::hash::Fnv1a;

#[test]
fn eight_seeded_128_tick_runs_conserve_census_replay_and_sync() {
    let mut batch = Fnv1a::default();
    for seed in 1u64..=8 {
        let run = run_physics_seed(seed, 128)
            .unwrap_or_else(|e| panic!("seed {seed} failed physics DST invariants: {e}"));
        assert!(
            run.spawns >= 4,
            "seed {seed} expected spawns, got {}",
            run.spawns
        );
        assert!(
            run.detaches >= 2,
            "seed {seed} expected detaches, got {}",
            run.detaches
        );
        assert!(
            run.settles >= 2,
            "seed {seed} expected settles, got {}",
            run.settles
        );
        batch.write(&run.combined_hash.to_le_bytes());
    }
    let batch_hash = batch.finish();
    // Cross-platform determinism vector pin (docs/nfr.md §6, Plan 0172 Phase 3/4, updated for
    // Plan 0205 Phase 2 series-compliance restitution and yield clamping).
    assert_eq!(batch_hash, 0x70e1_8274_acc0_8bab);
}

#[test]
fn ddmin_shrinks_failing_physics_op_sequence_to_minimal_trigger() {
    let (_, _, _, ids) = physics_arena(7);
    let ops = generate_physics_ops(7, 64, &ids);
    assert!(ops.len() > 40);
    // Synthetic predicate: fails iff the sequence contains at least one Detach and one Settle.
    let fails = |sub: &[Op]| {
        sub.iter().any(|o| matches!(o, Op::Detach { .. }))
            && sub.iter().any(|o| matches!(o, Op::Settle { .. }))
    };
    assert!(fails(&ops));
    let shrunk = shrink_physics_ops(&ops, fails);
    assert_eq!(
        shrunk.len(),
        2,
        "ddmin should shrink to the 2-op minimal trigger, got {} ops",
        shrunk.len()
    );
    assert!(fails(&shrunk));
}

#[test]
fn eight_seeded_128_tick_liquid_runs_replay_sync_and_match_vector_pin() {
    let mut batch = Fnv1a::default();
    for seed in 1u64..=8 {
        let run = run_liquid_physics_seed(seed, 128)
            .unwrap_or_else(|e| panic!("seed {seed} failed liquid physics DST invariants: {e}"));
        assert!(
            run.spawns >= 4,
            "seed {seed} expected spawns, got {}",
            run.spawns
        );
        assert!(
            run.detaches >= 1,
            "seed {seed} expected detaches, got {}",
            run.detaches
        );
        assert!(
            run.settles >= 2,
            "seed {seed} expected settles, got {}",
            run.settles
        );
        assert!(
            run.water_impulses > 0,
            "seed {seed} expected client WaterImpulse emissions, got 0"
        );
        batch.write(&run.combined_hash.to_le_bytes());
    }
    let batch_hash = batch.finish();
    // Cross-platform liquid buoyancy determinism vector pin (docs/nfr.md §6, Plan 0184 Phase 5,
    // updated for Plan 0205 Phase 2 series-compliance restitution and yield clamping).
    assert_eq!(batch_hash, 0x6226_c9ea_6aee_9fcd);
}

#[test]
fn eight_seeded_carve_fracture_step_scenarios_conserve_voxels_with_zero_desync() {
    let mut batch = Fnv1a::default();
    for seed in 1u64..=8 {
        let run = svet_dst::world_steps::physics::run_carve_fracture_seed(seed)
            .unwrap_or_else(|e| panic!("seed {seed} failed carve/fracture DST invariants: {e}"));
        assert!(
            run.carves >= 1,
            "seed {seed} expected carved beam, got {}",
            run.carves
        );
        assert!(
            run.fractures >= 1,
            "seed {seed} expected masonry impact fracture, got {}",
            run.fractures
        );
        assert!(
            run.rubble_bursts >= 1,
            "seed {seed} expected RubbleBursts, got {}",
            run.rubble_bursts
        );
        assert!(
            run.paged_restored >= 1,
            "seed {seed} expected sleeping Prop .vxp restore, got {}",
            run.paged_restored
        );
        batch.write(&run.combined_hash.to_le_bytes());
    }
    let batch_hash = batch.finish();
    // Cross-platform carve/fracture/paging determinism vector pin (docs/nfr.md §6, Plan 0195
    // Phase 5, updated for Plan 0205 Phase 2 series-compliance restitution and yield clamping).
    assert_eq!(batch_hash, 0x6456_9106_b703_2600);
}

#[test]
fn eight_seeded_shear_crush_cascade_runs_replay_with_zero_desync_and_sync_coarse() {
    let mut batch = Fnv1a::default();
    for seed in 1u64..=8 {
        let run = svet_dst::world_steps::physics::run_shear_crush_cascade_seed(seed)
            .unwrap_or_else(|e| panic!("seed {seed} failed shear/crush cascade DST: {e}"));
        assert!(
            run.shears >= 1,
            "seed {seed} expected >= 1 abutment shear, got {}",
            run.shears
        );
        assert!(
            run.crushes >= 1,
            "seed {seed} expected >= 1 lower-bridge world crush, got {}",
            run.crushes
        );
        assert!(
            run.detaches >= 2,
            "seed {seed} expected primary + cascading secondary detach, got {}",
            run.detaches
        );
        batch.write(&run.combined_hash.to_le_bytes());
    }
    let batch_hash = batch.finish();
    // Cross-platform shear/crush/cascade determinism vector pin (docs/nfr.md §6, Plan 0197
    // Phase 5, updated for Plan 0205 Phase 5 masonry boulder preservation and fracture cooldown).
    assert_eq!(batch_hash, 0x9235_a9eb_86ba_eff7);
}
