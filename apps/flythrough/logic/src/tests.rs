use super::*;
use svet_world::{BodyStepResult, DetachResult, EditError, EditResult, Hit, PileResult};

/// A host that carves for any edit, reports one region after it, and answers detach,
/// body-step and settle with the results it holds, of whatever kind.
struct Answers {
    detach: OpResult,
    step: OpResult,
    settle: OpResult,
}

impl Host for Answers {
    fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
        Ok(match op {
            Op::Detach { .. } => self.detach.clone(),
            Op::BodyStep { .. } => self.step.clone(),
            Op::Settle { .. } => self.settle.clone(),
            _ => OpResult::Edit(EditResult {
                changed_from: vec![(3, 1)],
                touched: Vec::new(),
                aabb: Some((VoxelCoord([0; 3]), VoxelCoord([7; 3]))),
                skipped: 0,
            }),
        })
    }

    fn material_at(&self, _v: VoxelCoord) -> Option<MaterialId> {
        None
    }

    fn raycast(&self, _origin: Fixed3, _dir: [i64; 3], _max: i64) -> Option<Hit> {
        None
    }

    fn count_in_box(&self, _lo: VoxelCoord, _hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
        Vec::new()
    }

    fn unsupported(&self, _changed: &[CellCoord]) -> Vec<Region> {
        vec![Region {
            cells: vec![CellCoord([0, 0, 1])],
            counts: vec![(3, 512)],
            aabb: (VoxelCoord([0, 0, 8]), VoxelCoord([7, 7, 15])),
        }]
    }
}

#[test]
fn surface_dig_applies_deterministic_ragged_seed() {
    struct RecordingHost {
        applied: Vec<Op>,
    }
    impl Host for RecordingHost {
        fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
            self.applied.push(op);
            Ok(OpResult::Edit(EditResult::default()))
        }
        fn material_at(&self, _v: VoxelCoord) -> Option<MaterialId> {
            Some(1)
        }
        fn raycast(&self, _o: Fixed3, _d: [i64; 3], _m: i64) -> Option<Hit> {
            Some(Hit {
                voxel: VoxelCoord([10, 20, 30]),
                face: Some(svet_world::Face::NegX),
                material: 1,
                t: 8 * FIXED_ONE,
            })
        }
        fn count_in_box(&self, _lo: VoxelCoord, _hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
            Vec::new()
        }
        fn unsupported(&self, _cells: &[CellCoord]) -> Vec<Region> {
            Vec::new()
        }
    }
    let mut host = RecordingHost {
        applied: Vec::new(),
    };
    let mut logic = DigLogic::default();
    logic.init(&mut host, 0);
    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [FIXED_ONE, 0, 0],
        radius: 5 * FIXED_ONE,
    };
    let _ = logic.tick(
        &mut host,
        4,
        &[ClientInput {
            client: 0,
            bytes: dig.encode(),
        }],
    );
    let Some(Op::Edit(op)) = host.applied.first() else {
        panic!("expected Edit op");
    };
    assert_ne!(op.ragged_seed, 0, "surface dig >= 3 voxels must be ragged");
    assert_eq!(op.ragged_seed, ragged_dig_seed(4, VoxelCoord([10, 20, 30])));
}

/// A detach answered with a pile result is refused like an error, not a panic.
#[test]
fn a_detach_answered_with_a_pile_result_is_refused() {
    let mut host = Answers {
        detach: OpResult::Pile(PileResult::default()),
        step: OpResult::Pile(PileResult::default()),
        settle: OpResult::Pile(PileResult::default()),
    };
    let mut logic = DigLogic::default();
    logic.init(&mut host, 0);
    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [256, 0, 0],
        radius: FIXED_ONE,
    };
    let out = logic.tick(
        &mut host,
        0,
        &[ClientInput {
            client: 0,
            bytes: dig.encode(),
        }],
    );
    let lines: Vec<String> = String::from_utf8(out.broadcast)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "op 0 carved",
            "region 1 3:512",
            "op 1 detached",
            "detach refused: the host answered a detach with a pile result"
        ]
    );
}

/// A pending settle answered with a pile result is refused without panicking.
#[test]
fn a_settle_answered_with_a_pile_result_is_refused() {
    let mut host = Answers {
        detach: OpResult::Detach(DetachResult {
            body_id: 7,
            detached: vec![(3, 512)],
            ..DetachResult::default()
        }),
        step: OpResult::BodyStep(BodyStepResult {
            active_bodies: 0,
            pending_settle: vec![7],
            ..BodyStepResult::default()
        }),
        settle: OpResult::Pile(PileResult::default()),
    };
    let mut logic = DigLogic::default();
    logic.init(&mut host, 0);
    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [256, 0, 0],
        radius: FIXED_ONE,
    };
    let _ = logic.tick(
        &mut host,
        0,
        &[ClientInput {
            client: 0,
            bytes: dig.encode(),
        }],
    );
    let out = logic.tick(&mut host, 1, &[]);
    let lines: Vec<String> = String::from_utf8(out.broadcast)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "op 0 stepped",
            "op 1 settled",
            "settle refused: the host answered a settle with a pile result"
        ]
    );
}

/// An `op` event names its tick's op by index: one that names an op the client received
/// for that tick pairs with it (whatever other ticks' ops arrived between), and one whose
/// index names none is an `UnmatchedOp` error, not a skipped line. The event round-trips
/// through its line, and any other line decodes as itself.
#[test]
fn an_event_with_no_matching_op_is_an_error() {
    let ticks = [5, 5, 6, 5];
    assert_eq!(pair_op(&ticks, 5, 0, OpVerb::Carved), Ok(0));
    assert_eq!(pair_op(&ticks, 5, 2, OpVerb::Dropped), Ok(3));
    assert_eq!(pair_op(&ticks, 6, 0, OpVerb::Piled), Ok(2));
    let e = pair_op(&ticks, 5, 3, OpVerb::Bench);
    assert_eq!(
        e,
        Err(UnmatchedOp {
            tick: 5,
            index: 3,
            verb: OpVerb::Bench,
            ops: 3
        })
    );
    assert_eq!(
        e.unwrap_err().to_string(),
        "the logic's event `op 3 bench` of tick 5 names none of its 3 ops"
    );
    assert!(pair_op(&ticks, 7, 0, OpVerb::Carved).is_err());
    for verb in OpVerb::ALL {
        let ev = DigEvent::Op { index: 12, verb };
        assert_eq!(DigEvent::decode(&ev.encode()), ev);
    }
    assert_eq!(
        DigEvent::Op {
            index: 1,
            verb: OpVerb::Piled
        }
        .encode(),
        "op 1 piled"
    );
    for line in [
        "region 9 1:4608",
        "op carved",
        "op x carved",
        "op 1 sculpted",
    ] {
        assert_eq!(DigEvent::decode(line), DigEvent::Line(line.to_owned()));
    }
}

/// An unsupported region larger than `MAX_DETACH_CELLS` falls back to `Op::Remove` even
/// when crumble mode is off, preventing giant compound rigid bodies from stalling SAT.
#[test]
fn an_oversized_unsupported_region_falls_back_to_remove() {
    struct OversizedHost {
        saw_remove: bool,
        saw_detach: bool,
    }
    impl Host for OversizedHost {
        fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
            match op {
                Op::Remove { .. } => {
                    self.saw_remove = true;
                    Ok(OpResult::Remove(svet_world::RemoveResult::default()))
                }
                Op::Detach { .. } => {
                    self.saw_detach = true;
                    Ok(OpResult::Detach(DetachResult::default()))
                }
                _ => Ok(OpResult::Edit(EditResult {
                    changed_from: vec![(3, 1)],
                    touched: Vec::new(),
                    aabb: Some((VoxelCoord([0; 3]), VoxelCoord([7; 3]))),
                    skipped: 0,
                })),
            }
        }
        fn material_at(&self, _v: VoxelCoord) -> Option<MaterialId> {
            None
        }
        fn raycast(&self, _origin: Fixed3, _dir: [i64; 3], _max: i64) -> Option<Hit> {
            None
        }
        fn count_in_box(&self, _lo: VoxelCoord, _hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
            Vec::new()
        }
        fn unsupported(&self, _changed: &[CellCoord]) -> Vec<Region> {
            let n = MAX_DETACH_CELLS + 1;
            let cells = (0..n).map(|i| CellCoord([i as i32, 0, 1])).collect();
            vec![Region {
                cells,
                counts: vec![(3, (n as u32) * 512)],
                aabb: (
                    VoxelCoord([0, 0, 8]),
                    VoxelCoord([(n as i32) * 8 - 1, 7, 15]),
                ),
            }]
        }
    }

    let mut host = OversizedHost {
        saw_remove: false,
        saw_detach: false,
    };
    let mut logic = DigLogic::default();
    logic.init(&mut host, 0);
    let dig = DigInput::Dig {
        origin: Fixed3([0; 3]),
        dir: [256, 0, 0],
        radius: FIXED_ONE,
    };
    let out = logic.tick(
        &mut host,
        0,
        &[ClientInput {
            client: 0,
            bytes: dig.encode(),
        }],
    );
    let lines: Vec<String> = String::from_utf8(out.broadcast)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(host.saw_remove, "oversized region must emit Op::Remove");
    assert!(
        !host.saw_detach,
        "oversized region must not emit Op::Detach"
    );
    assert_eq!(lines[0], "op 0 carved");
    assert_eq!(lines[2], "op 1 removed");
}

/// A bench origin at the end of `i64`, as a damaged save can hold, gives its hundred
/// carves at the saturated centre (half a voxel up from `i64::MIN`) instead of
/// overflowing.
#[test]
fn a_bench_origin_at_the_end_of_the_range_saturates() {
    for (end, center) in [(i64::MAX, i64::MAX), (i64::MIN, i64::MIN + FIXED_ONE / 2)] {
        let ops = bench_ops([end; 3], 7);
        assert_eq!(ops.len(), BENCH_CARVES);
        for op in ops {
            assert_eq!(
                op,
                EditOp::sphere(Fixed3([center; 3]), BENCH_RADIUS, Mode::Carve)
            );
        }
    }
}

#[test]
fn sea_level_input_round_trips() {
    let input = DigInput::SeaLevel { z: 0, water: 4 };
    let bytes = input.encode();
    assert_eq!(bytes.len(), 7);
    assert_eq!(DigInput::decode(&bytes), Ok(input));
}

/// `DropProp` encodes all 109 wire bytes within a single 112-byte allocation and round-trips.
#[test]
fn drop_prop_round_trips_in_109_bytes() {
    let input = DigInput::DropProp {
        origin: Fixed3([1024, -2048, 4096]),
        dir: [181, -181, 0],
        prefab: 0xdead_beef_cafe_babe,
        rot_q30: [987_654_321, -123_456_789, 42, -7],
        lin_vel: Fixed3([-16, 24, -64]),
        ang_vel: [512, -1024, 256],
    };
    let mut bytes = input.encode();
    assert_eq!(bytes.len(), 109);
    assert_eq!(bytes.capacity(), 112);
    assert_eq!(DigInput::decode(&bytes), Ok(input));
    bytes.push(0);
    assert_eq!(
        DigInput::decode(&bytes),
        Err(WireError::Trailing { at: 109 })
    );
}
