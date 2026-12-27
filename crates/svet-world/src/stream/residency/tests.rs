use super::*;

fn plan(r_full: i32, r_lod: i32) -> ResidencyPlan {
    ResidencyPlan::new(Residency {
        r_full,
        r_lod,
        hysteresis: 1,
        clip: None,
    })
}

/// The full set follows every tier change, and a snapshot taken before a change keeps its
/// answers.
#[test]
fn the_full_set_is_the_full_tier_and_a_snapshot_keeps_its_answers() {
    let mut p = plan(2, 2);
    let (a, b) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
    p.set_resident(a, Tier::Full);
    p.set_resident(b, Tier::LodOnly);
    let snap = p.full.clone();
    p.set_resident(b, Tier::Full);
    p.set_resident(a, Tier::LodOnly);
    assert!(
        snap.contains(&a) && !snap.contains(&b),
        "the snapshot is unchanged"
    );
    assert!(!p.full.contains(&a) && p.full.contains(&b));
    p.unset_resident(b);
    assert!(p.full.is_empty());
    assert_eq!(p.resident_full, 0);
}

#[test]
fn queue_runs_nearest_first_with_ties_by_coordinate() {
    let mut p = plan(2, 2);
    p.focus = vec![ChunkCoord([0, 0, 0])];
    let order: Vec<[i32; 3]> = p.wanted().iter().map(|k| k.coord.0).collect();
    assert_eq!(order.len(), 33);
    assert_eq!(order[0], [0, 0, 0]);
    assert_eq!(
        order[1..7],
        [
            [-1, 0, 0],
            [0, -1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [0, 1, 0],
            [1, 0, 0]
        ]
    );
    let ring2: Vec<[i32; 3]> = order[7..19].to_vec();
    let mut expect: Vec<[i32; 3]> = Vec::new();
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1i32 {
                if x * x + y * y + z * z == 2 {
                    expect.push([x, y, z]);
                }
            }
        }
    }
    expect.sort_unstable();
    assert_eq!(ring2, expect);

    // The queue the workers pop from holds the same order.
    let mut jobs = Vec::new();
    p.rebuild_jobs(&mut jobs);
    let popped: Vec<[i32; 3]> = jobs.iter().rev().map(|j| j.key.coord.0).collect();
    assert_eq!(popped, order);
}

#[test]
fn full_loads_come_before_every_lod_load() {
    let mut p = plan(1, 2);
    p.focus = vec![ChunkCoord([0, 0, 0])];
    let mut jobs = Vec::new();
    p.rebuild_jobs(&mut jobs);
    let tiers: Vec<Tier> = jobs.iter().rev().map(|j| j.key.tier).collect();
    assert_eq!(tiers.len(), 33);
    assert!(tiers[..7].iter().all(|&t| t == Tier::Full));
    assert!(tiers[7..].iter().all(|&t| t == Tier::LodOnly));
}

/// One focus stepped by one chunk along each kind of step (an axis, a face diagonal, a
/// corner diagonal), with chunks resident, running and queued: the shifted queue, the
/// in-flight set and `wanted_since` equal a rebuild's from the same state.
#[test]
fn a_one_step_shift_gives_the_rebuilds_queue() {
    let mut p = plan(2, 4);
    assert_eq!(p.refocus(&[VoxelCoord([0, 0, 0])]), Refocus::Jump);
    let mut jobs = Vec::new();
    p.rebuild_jobs(&mut jobs);
    // The nearest twelve jobs taken by workers: nine loaded, three still running.
    for i in 0..12 {
        let key = jobs.pop().expect("a queued job").key;
        if i < 9 {
            p.in_flight.remove(&key.coord);
            p.wanted_since.remove(&key.coord);
            p.set_resident(key.coord, key.tier);
        }
    }
    let mut at = [0, 0, 0];
    for d in [[1, 0, 0], [0, -1, 1], [1, 1, 1]] {
        at = [0, 1, 2].map(|k| at[k] + d[k]);
        assert_eq!(
            p.refocus(&[VoxelCoord(at.map(|c| c * 64))]),
            Refocus::Step(d)
        );
        let (mut fresh, mut fresh_jobs) = (p.clone(), jobs.clone());
        p.shift_jobs(&mut jobs, d);
        fresh.rebuild_jobs(&mut fresh_jobs);
        let keys = |jobs: &[Job]| jobs.iter().map(|j| j.key).collect::<Vec<_>>();
        assert!(!jobs.is_empty(), "step {d:?}");
        assert_eq!(keys(&jobs), keys(&fresh_jobs), "step {d:?}");
        assert_eq!(p.in_flight, fresh.in_flight, "step {d:?}");
        assert_eq!(p.wanted_since, fresh.wanted_since, "step {d:?}");
    }
}

/// A one-step move evaluates the union of the drained jobs' chunks and the three shells
/// (the full ball's leaving and entering, the LOD ball's entering), and counts the jobs
/// drained; a rebuild counts its drained jobs.
#[test]
fn a_step_counts_the_chunks_it_evaluates() {
    let mut p = plan(2, 4);
    assert_eq!(p.refocus(&[VoxelCoord([0, 0, 0])]), Refocus::Jump);
    let mut jobs = Vec::new();
    assert_eq!(p.rebuild_jobs(&mut jobs), 0);
    // The nearest five taken by workers and loaded.
    for _ in 0..5 {
        let key = jobs.pop().expect("a queued job").key;
        p.in_flight.remove(&key.coord);
        p.wanted_since.remove(&key.coord);
        p.set_resident(key.coord, key.tier);
    }
    let d = [1, 0, 0];
    assert_eq!(p.refocus(&[VoxelCoord([64, 0, 0])]), Refocus::Step(d));
    let f = p.focus[0];
    let (full2, lod2) = (p.residency.full2(), p.residency.lod2());
    let mut union: HashSet<ChunkCoord> = jobs.iter().map(|j| j.key.coord).collect();
    for (r2, entering) in [(full2, false), (lod2, true), (full2, true)] {
        for o in p.shell(r2, d, entering).iter() {
            union.insert(ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k])));
        }
    }
    let drained = jobs.len() as u64;
    assert!(drained > 0 && union.len() as u64 > drained);
    assert_eq!(p.shift_jobs(&mut jobs, d), (drained, union.len() as u64));
    let queued = jobs.len() as u64;
    assert_eq!(p.refocus(&[VoxelCoord([640, 0, 0])]), Refocus::Jump);
    assert_eq!(p.rebuild_jobs(&mut jobs), queued);
}

/// Plan 0204 (ADR-0143): multi-chunk focus steps (`2..=MAX_INCREMENTAL_STEP`) stay on
/// `Refocus::Step` instead of falling into `Refocus::Jump`, and produce bit-identical
/// queues, `in_flight`, `wanted_since`, and `sweep_all` results as full rebuild/scan.
#[test]
fn multi_chunk_step_shift_and_sweep_match_full_rebuild_oracle() {
    let mut p = plan(3, 5);
    p.oracle = true;
    assert_eq!(p.refocus(&[VoxelCoord([0, 0, 0])]), Refocus::Jump);
    let mut jobs = Vec::new();
    p.rebuild_jobs(&mut jobs);
    // Load half the jobs as resident and leave a few running in flight.
    for i in 0..80 {
        let Some(job) = jobs.pop() else { break };
        if i % 4 != 0 {
            p.in_flight.remove(&job.key.coord);
            p.wanted_since.remove(&job.key.coord);
            p.set_resident(job.key.coord, job.key.tier);
        }
    }
    // Establish swept_focus via initial full sweep.
    let (evict, demote) = p.sweep_lists();
    for (c, _) in evict {
        p.unset_resident(c);
    }
    for c in demote {
        p.set_resident(c, Tier::LodOnly);
    }
    assert!(!p.sweep_full);

    let mut at = [0, 0, 0];
    for d in [[2, 0, 0], [3, -2, 1], [-4, 2, -3], [8, 0, -5]] {
        at = [0, 1, 2].map(|k| at[k] + d[k]);
        assert_eq!(
            p.refocus(&[VoxelCoord(at.map(|c| c * 64))]),
            Refocus::Step(d),
            "step {d:?} stays incremental"
        );
        assert!(!p.sweep_full, "step {d:?} keeps incremental sweep");
        p.shift_queue(&mut jobs, d);
        loop {
            let (evict, demote) = p.sweep_lists();
            for (c, _) in evict {
                p.unset_resident(c);
            }
            for c in demote {
                p.set_resident(c, Tier::LodOnly);
            }
            if p.deferred() == 0 {
                break;
            }
        }
    }
    assert!(
        p.oracle_checks.0 >= 4 && p.oracle_checks.1 >= 4,
        "oracle checked every multi-chunk shift and sweep: {:?}",
        p.oracle_checks
    );
    // A step past MAX_INCREMENTAL_STEP (9 > 8) still falls back to Jump.
    at[0] += MAX_INCREMENTAL_STEP + 1;
    assert_eq!(p.refocus(&[VoxelCoord(at.map(|c| c * 64))]), Refocus::Jump);
}
