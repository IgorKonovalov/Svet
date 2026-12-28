//! The op log, input log and log file encodings (ADR-0007): entry sizes, round trips, the
//! decode errors, and replay.

use crate::support;

use support::*;
use svet_world::log::InputEntry;
use svet_world::log::{LOG_FORMAT, LogEntry};
use svet_world::prefab::PrefabCollision;
use svet_world::wire::*;
use svet_world::*;

fn p(x: i64, y: i64, z: i64) -> Fixed3 {
    Fixed3([x, y, z])
}

fn sphere_carve() -> EditOp {
    EditOp::sphere(p(1, -2, 3), 4 * FIXED_ONE, Mode::Carve)
}

fn box_fill() -> EditOp {
    EditOp::box_(p(-5, 6, -7), p(8, -9, 10), Mode::Fill(2))
}

fn capsule_replace() -> EditOp {
    EditOp::capsule(
        p(11, 12, -13),
        p(-14, 15, 16),
        3 * FIXED_ONE + 7,
        Mode::Replace { from: 3, to: 5 },
    )
}

fn entry_bytes(tick: u64, seq: u32, op: EditOp) -> Vec<u8> {
    op_entry_bytes(tick, seq, Op::Edit(op))
}

fn op_entry_bytes(tick: u64, seq: u32, op: Op) -> Vec<u8> {
    let mut out = Vec::new();
    LogEntry::Op { tick, seq, op }.encode(&mut out);
    out
}

/// `n` distinct cells, x fastest over a 16-wide slab.
fn cells(n: usize) -> Vec<CellCoord> {
    (0..n as i32)
        .map(|i| CellCoord([i % 16 - 8, (i / 16) % 16 - 8, i / 256 - 3]))
        .collect()
}

fn stamp_op(prefab: u64) -> Op {
    Op::Stamp {
        prefab,
        origin: VoxelCoord([32, -32, 7]),
        rot: Rot::from_index(5).unwrap(),
        policy: StampPolicy::Overwrite,
        region: None,
    }
}

fn drop_op(n: usize) -> Op {
    Op::Drop {
        cells: cells(n),
        max_drop: 8,
        yield_below: 0,
    }
}

/// A drop through cells under 64 solid voxels: kind 5.
fn through_op(n: usize) -> Op {
    Op::Drop {
        cells: cells(n),
        max_drop: 8,
        yield_below: 64,
    }
}

fn pile_op(n: usize) -> Op {
    Op::Pile {
        cells: cells(n),
        rubble: 4,
        count: 141,
        max_depth: 64,
    }
}

fn remove_op(n: usize) -> Op {
    Op::Remove {
        cells: cells(n),
        rubble: 4,
        fraction: (1, 4),
        max_depth: 64,
    }
}

#[test]
fn entry_sizes_are_the_documented_ones() {
    // tick 8 + seq 4 + kind 1 + mode 1 (+ payload) + shape 1 + payload.
    assert_eq!(entry_bytes(0, 0, sphere_carve()).len(), 47);
    assert_eq!(entry_bytes(0, 0, box_fill()).len(), 65);
    assert_eq!(entry_bytes(0, 0, capsule_replace()).len(), 75);
    // tick 8 + seq 4 + kind 1 + id 8 + origin 12 + rotation 1.
    assert_eq!(op_entry_bytes(0, 0, stamp_op(7)).len(), 34);
    for n in [0usize, 1, 9, 4096] {
        // + kind 1 + max_drop 4 + count 4 + cells.
        assert_eq!(op_entry_bytes(0, 0, drop_op(n)).len(), 21 + 12 * n);
        // + kind 1 + rubble 2 + fraction 8 + max_depth 4 + count 4 + cells.
        assert_eq!(op_entry_bytes(0, 0, remove_op(n)).len(), 31 + 12 * n);
        // + kind 1 + max_drop 4 + yield_below 2 + count 4 + cells.
        assert_eq!(op_entry_bytes(0, 0, through_op(n)).len(), 23 + 12 * n);
        // + kind 1 + rubble 2 + count 4 + max_depth 4 + cell count 4 + cells.
        assert_eq!(op_entry_bytes(0, 0, pile_op(n)).len(), 27 + 12 * n);
    }
    assert_eq!(op_entry_bytes(0, 0, drop_op(9)).len(), 129);
    assert_eq!(op_entry_bytes(0, 0, drop_op(4096)).len(), 49_173);
    assert_eq!(op_entry_bytes(0, 0, through_op(9)).len(), 131);
    assert_eq!(op_entry_bytes(0, 0, through_op(4096)).len(), 49_175);
    assert_eq!(op_entry_bytes(0, 0, pile_op(9)).len(), 135);
    for n in [0usize, 1, 7, 300] {
        let mut out = Vec::new();
        InputEntry {
            tick: 9,
            client: 2,
            bytes: vec![0xAB; n],
        }
        .encode(&mut out);
        assert_eq!(out.len(), 14 + n);
    }
}

#[test]
fn entry_bytes_are_little_endian_fields_in_order() {
    let b = entry_bytes(0x0102_0304_0506_0708, 0x0A0B_0C0D, sphere_carve());
    assert_eq!(&b[0..8], &0x0102_0304_0506_0708u64.to_le_bytes());
    assert_eq!(&b[8..12], &0x0A0B_0C0Du32.to_le_bytes());
    assert_eq!(b[12], OP_EDIT);
    assert_eq!(b[13], MODE_CARVE);
    assert_eq!(b[14], SHAPE_SPHERE);
    assert_eq!(&b[15..23], &1i64.to_le_bytes());
    assert_eq!(&b[23..31], &(-2i64).to_le_bytes());
    assert_eq!(&b[31..39], &3i64.to_le_bytes());
    assert_eq!(&b[39..47], &(4 * FIXED_ONE).to_le_bytes());

    let b = entry_bytes(1, 2, box_fill());
    assert_eq!((b[13], b[14], b[15], b[16]), (MODE_FILL, 2, 0, SHAPE_BOX));
    let b = entry_bytes(1, 2, capsule_replace());
    assert_eq!(&b[13..19], &[MODE_REPLACE, 3, 0, 5, 0, SHAPE_CAPSULE]);

    let b = op_entry_bytes(1, 2, stamp_op(0x0102_0304_0506_0708));
    assert_eq!(b[12], OP_STAMP);
    assert_eq!(&b[13..21], &0x0102_0304_0506_0708u64.to_le_bytes());
    assert_eq!(&b[21..25], &32i32.to_le_bytes());
    assert_eq!(&b[25..29], &(-32i32).to_le_bytes());
    assert_eq!(&b[29..33], &7i32.to_le_bytes());
    assert_eq!(b[33], 5);
    let b = op_entry_bytes(1, 2, drop_op(2));
    assert_eq!(b[12], OP_DROP);
    assert_eq!(&b[13..17], &8i32.to_le_bytes());
    assert_eq!(&b[17..21], &2u32.to_le_bytes());
    assert_eq!(&b[21..25], &(-8i32).to_le_bytes());
    let b = op_entry_bytes(1, 2, remove_op(1));
    assert_eq!(b[12], OP_REMOVE);
    assert_eq!(&b[13..15], &4u16.to_le_bytes());
    assert_eq!(&b[15..23], &[1, 0, 0, 0, 4, 0, 0, 0]);
    assert_eq!(&b[23..27], &64i32.to_le_bytes());
    assert_eq!(&b[27..31], &1u32.to_le_bytes());
    let b = op_entry_bytes(1, 2, through_op(2));
    assert_eq!(b[12], OP_DROP_THROUGH);
    assert_eq!(OP_DROP_THROUGH, 5);
    assert_eq!(&b[13..17], &8i32.to_le_bytes());
    assert_eq!(&b[17..19], &64u16.to_le_bytes());
    assert_eq!(&b[19..23], &2u32.to_le_bytes());
    assert_eq!(&b[23..27], &(-8i32).to_le_bytes());
    let b = op_entry_bytes(1, 2, pile_op(1));
    assert_eq!(b[12], OP_PILE);
    assert_eq!(OP_PILE, 6);
    assert_eq!(&b[13..15], &4u16.to_le_bytes());
    assert_eq!(&b[15..19], &141u32.to_le_bytes());
    assert_eq!(&b[19..23], &64i32.to_le_bytes());
    assert_eq!(&b[23..27], &1u32.to_le_bytes());

    let mut b = Vec::new();
    InputEntry {
        tick: 7,
        client: 0x0102_0304,
        bytes: vec![9, 8, 7],
    }
    .encode(&mut b);
    assert_eq!(
        b,
        [7, 0, 0, 0, 0, 0, 0, 0, 4, 3, 2, 1, 3, 0, 9, 8, 7].to_vec()
    );
}

/// One value of every tag: each mode on each shape, a stamp at each rotation index, a drop
/// of each kind, a removal and a pile (one of 4 096 cells), each op result kind, and each
/// error.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one value of every wire tag in one list, so a new tag is one more line here"
)]
fn every_tag_round_trips() {
    let modes = [
        Mode::Carve,
        Mode::Fill(7),
        Mode::Replace { from: 1, to: 65535 },
    ];
    let shapes = [
        Shape::Sphere {
            c: p(-1, 2, -3),
            r: 99,
        },
        Shape::Box_ {
            min: p(i64::MIN, 0, 5),
            max: p(i64::MAX, 1, 6),
        },
        Shape::Capsule {
            a: p(1, 2, 3),
            b: p(4, 5, 6),
            r: -1,
        },
    ];
    for mode in modes {
        for shape in shapes {
            let op = Op::Edit(EditOp {
                shape,
                mode,
                ragged_seed: 0,
            });
            let mut out = Vec::new();
            encode_op(&mut out, &op);
            let mut r = Reader::new(&out);
            assert_eq!(decode_op(&mut r), Ok(op));
            assert!(r.is_empty());
        }
    }

    let results = [
        EditResult::default(),
        EditResult {
            changed_from: vec![(0, 1), (3, 4169), (65535, u32::MAX)],
            touched: vec![ChunkCoord([-1, 0, 2]), ChunkCoord([i32::MIN, i32::MAX, 0])],
            aabb: Some((VoxelCoord([-10, -9, -8]), VoxelCoord([10, 9, 8]))),
            skipped: 42,
        },
    ];
    for res in results {
        let mut out = Vec::new();
        encode_result(&mut out, &res);
        assert_eq!(
            out.len(),
            2 + 6 * res.changed_from.len()
                + 2
                + 12 * res.touched.len()
                + 1
                + if res.aabb.is_some() { 24 } else { 0 }
                + 4
        );
        let mut r = Reader::new(&out);
        assert_eq!(decode_result(&mut r), Ok(res));
        assert!(r.is_empty());
    }

    let mut ops: Vec<Op> = (0..24)
        .map(|i| Op::Stamp {
            prefab: u64::MAX - i,
            origin: VoxelCoord([i32::MIN, i32::MAX, -(i as i32)]),
            rot: Rot::from_index(i as u8).unwrap(),
            policy: StampPolicy::Overwrite,
            region: None,
        })
        .collect();
    ops.extend([drop_op(0), drop_op(4096), remove_op(0), remove_op(4096)]);
    ops.extend([through_op(0), through_op(4096), pile_op(0), pile_op(4096)]);
    ops.push(Op::Drop {
        cells: cells(3),
        max_drop: i32::MIN,
        yield_below: 0,
    });
    ops.push(Op::Drop {
        cells: cells(3),
        max_drop: i32::MAX,
        yield_below: u16::MAX,
    });
    ops.push(Op::Pile {
        cells: cells(2),
        rubble: u16::MAX,
        count: u32::MAX,
        max_depth: i32::MIN,
    });
    ops.push(Op::Remove {
        cells: cells(5),
        rubble: u16::MAX,
        fraction: (u32::MAX, 0),
        max_depth: -1,
    });
    for op in ops {
        let mut out = Vec::new();
        encode_op(&mut out, &op);
        let kind = match &op {
            Op::Drop { yield_below: 0, .. } => OP_DROP,
            Op::Drop { .. } => OP_DROP_THROUGH,
            Op::Pile { .. } => OP_PILE,
            _ => out[0],
        };
        assert_eq!(out[0], kind, "{op:?}");
        let mut r = Reader::new(&out);
        assert_eq!(decode_op(&mut r), Ok(op));
        assert!(r.is_empty());
    }
    assert_eq!(Rot::from_index(23).map(Rot::index), Some(23));
    assert_eq!(Rot::from_index(24), None);
    // A rotation index past 23 is an unknown tag.
    let mut out = Vec::new();
    encode_op(&mut out, &stamp_op(1));
    *out.last_mut().unwrap() = 24;
    assert_eq!(
        decode_op(&mut Reader::new(&out)),
        Err(WireError::UnknownKind(24))
    );
    // A cell count past the bytes is truncated, not allocated.
    let mut out = Vec::new();
    encode_op(&mut out, &drop_op(1));
    out[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_op(&mut Reader::new(&out)),
        Err(WireError::Truncated { at: 0 })
    );

    let extent = (
        vec![ChunkCoord([-1, 0, 2])],
        Some((VoxelCoord([-10, -9, -8]), VoxelCoord([10, 9, 8]))),
    );
    let op_results = [
        OpResult::Edit(EditResult::default()),
        OpResult::Edit(EditResult {
            changed_from: vec![(3, 4169)],
            touched: extent.0.clone(),
            aabb: extent.1,
            skipped: 17,
        }),
        OpResult::Drop(DropResult::default()),
        OpResult::Drop(DropResult {
            moved: vec![(1, 4608), (65535, 1)],
            dropped: 8,
            crushed: Vec::new(),
            touched: extent.0.clone(),
            aabb: extent.1,
        }),
        OpResult::Drop(DropResult {
            moved: vec![(1, 4608)],
            dropped: 32,
            crushed: vec![(1, 32), (65535, u32::MAX)],
            touched: extent.0.clone(),
            aabb: extent.1,
        }),
        OpResult::Remove(RemoveResult::default()),
        OpResult::Remove(RemoveResult {
            removed: vec![(1, 4608)],
            placed: 1152,
            touched: extent.0.clone(),
            aabb: extent.1,
        }),
        OpResult::Pile(PileResult::default()),
        OpResult::Pile(PileResult {
            placed: 32,
            touched: extent.0.clone(),
            aabb: extent.1,
        }),
    ];
    let kinds = [
        OP_EDIT, OP_EDIT, OP_DROP, OP_DROP, OP_DROP, OP_REMOVE, OP_REMOVE, OP_PILE, OP_PILE,
    ];
    for (res, kind) in op_results.into_iter().zip(kinds) {
        let mut out = Vec::new();
        encode_op_result(&mut out, &res);
        assert_eq!(out[0], kind);
        let mut r = Reader::new(&out);
        assert_eq!(decode_op_result(&mut r), Ok(res));
        assert!(r.is_empty());
    }
    assert_eq!(
        decode_op_result(&mut Reader::new(&[2])),
        Err(WireError::UnknownKind(2))
    );

    let err = EditError::NotResident(ChunkCoord([4, -1, 1]));
    let mut out = Vec::new();
    encode_error(&mut out, &err);
    assert_eq!(out[0], ERROR_NOT_RESIDENT);
    assert_eq!(out.len(), 13);
    assert_eq!(decode_error(&mut Reader::new(&out)), Ok(err));

    let err = EditError::UnknownPrefab(0xDEAD_BEEF_0000_0001);
    let mut out = Vec::new();
    encode_error(&mut out, &err);
    assert_eq!(out[0], ERROR_UNKNOWN_PREFAB);
    assert_eq!(ERROR_UNKNOWN_PREFAB, 3);
    assert_eq!(out.len(), 9);
    assert_eq!(decode_error(&mut Reader::new(&out)), Ok(err));
    for (i, what) in Field::ALL.into_iter().enumerate() {
        let err = EditError::OutOfRange { what };
        let mut out = Vec::new();
        encode_error(&mut out, &err);
        assert_eq!(out, [ERROR_OUT_OF_RANGE, i as u8 + 1]);
        assert_eq!(decode_error(&mut Reader::new(&out)), Ok(err));
    }
    assert_eq!(ERROR_OUT_OF_RANGE, 2);
    assert_eq!(
        Field::ALL,
        [
            Field::Coord,
            Field::Radius,
            Field::CapsuleLength,
            Field::EditExtent,
            Field::RayLength,
            Field::QueryAxis,
            Field::QueryVolume,
            Field::RegionCells,
        ]
    );
    assert_eq!(
        decode_error(&mut Reader::new(&[2, 0])),
        Err(WireError::UnknownKind(0))
    );
    assert_eq!(
        decode_error(&mut Reader::new(&[2, 9])),
        Err(WireError::UnknownKind(9))
    );
    let cap_err = EditError::MaterialCapacity {
        current: 4090,
        requested: 12,
        limit: MAX_MATERIALS as u32,
    };
    let mut cap_bytes = Vec::new();
    encode_error(&mut cap_bytes, &cap_err);
    assert_eq!(decode_error(&mut Reader::new(&cap_bytes)), Ok(cap_err));
    assert_eq!(
        decode_error(&mut Reader::new(&[7, 0, 0, 0, 0])),
        Err(WireError::UnknownKind(7))
    );
}

/// A kind-3 entry in the layout logs held before kind 5 existed, as literal bytes (tick 3,
/// seq 1, max drop 8, one cell `[2, -1, 5]`): it decodes to a drop with no yield threshold
/// and encodes back to the same bytes. The same drop as kind 5 with a threshold of 0 is
/// refused: only kind 3 encodes it.
#[test]
fn a_kind_3_drop_keeps_its_bytes_and_a_kind_5_drop_of_threshold_0_is_refused() {
    let bytes: Vec<u8> = [
        &3u64.to_le_bytes()[..],
        &1u32.to_le_bytes(),
        &[3],
        &8i32.to_le_bytes(),
        &1u32.to_le_bytes(),
        &2i32.to_le_bytes(),
        &(-1i32).to_le_bytes(),
        &5i32.to_le_bytes(),
    ]
    .concat();
    assert_eq!(bytes.len(), 21 + 12);
    let log = OpLog::decode(&bytes).unwrap();
    let drop = Op::Drop {
        cells: vec![CellCoord([2, -1, 5])],
        max_drop: 8,
        yield_below: 0,
    };
    assert_eq!(
        log.entries(),
        [LogEntry::Op {
            tick: 3,
            seq: 1,
            op: drop
        }]
    );
    assert_eq!(log.encode(), bytes);

    let mut kind5: Vec<u8> = bytes[..12].to_vec();
    kind5.push(OP_DROP_THROUGH);
    kind5.extend_from_slice(&8i32.to_le_bytes());
    kind5.extend_from_slice(&0u16.to_le_bytes());
    kind5.extend_from_slice(&bytes[17..]);
    assert_eq!(
        OpLog::decode(&kind5),
        Err(WireError::NonCanonical { at: 0 })
    );
    assert_eq!(
        decode_op(&mut Reader::new(&kind5[12..])),
        Err(WireError::NonCanonical { at: 0 })
    );
}

fn three_entry_log() -> OpLog {
    let mut log = OpLog::new();
    assert_eq!(log.push(0, sphere_carve()), 0);
    assert_eq!(log.push(0, box_fill()), 1);
    assert_eq!(log.push(5, capsule_replace()), 2);
    log
}

#[test]
fn logs_round_trip_through_bytes() {
    let log = three_entry_log();
    let seqs: Vec<u32> = log.entries().iter().map(|e| e.seq()).collect();
    assert_eq!(seqs, [0, 1, 2]);
    let bytes = log.encode();
    assert_eq!(bytes.len(), 47 + 65 + 75);
    assert_eq!(OpLog::decode(&bytes), Ok(log));
    assert_eq!(OpLog::decode(&[]), Ok(OpLog::new()));

    let mut inputs = InputLog::new();
    inputs.push(0, 0, vec![]);
    inputs.push(0, 1, vec![1, 2, 3]);
    inputs.push(4, 0, vec![0xFF; 1000]);
    let bytes = inputs.encode();
    assert_eq!(bytes.len(), 14 + 17 + 1014);
    assert_eq!(InputLog::decode(&bytes), Ok(inputs));
}

#[test]
fn record_keeps_caller_seqs_with_gaps() {
    let mut log = OpLog::new();
    log.record(0, 3, sphere_carve());
    log.record(1, 7, box_fill());
    assert_eq!(log.push(1, capsule_replace()), 8);
    assert_eq!(OpLog::decode(&log.encode()), Ok(log));
}

/// A log as a server writes it after a tick with submitted ops: the ops that applied, a
/// boundary, then the logic's ops.
fn log_with_boundary() -> OpLog {
    let mut log = OpLog::new();
    log.record(3, 0, sphere_carve());
    log.record(3, 2, box_fill());
    log.record_boundary(3, 3);
    log.record(3, 4, capsule_replace());
    log
}

#[test]
fn a_boundary_entry_is_13_bytes_and_round_trips() {
    let mut b = Vec::new();
    LogEntry::Boundary {
        tick: 0x0102_0304_0506_0708,
        seq: 0x0A0B_0C0D,
    }
    .encode(&mut b);
    assert_eq!(b.len(), 13);
    assert_eq!(&b[0..8], &0x0102_0304_0506_0708u64.to_le_bytes());
    assert_eq!(&b[8..12], &0x0A0B_0C0Du32.to_le_bytes());
    assert_eq!(b[12], KIND_BOUNDARY);
    assert_eq!(KIND_BOUNDARY, 0x80);

    let log = log_with_boundary();
    assert_eq!(log.len(), 3);
    assert_eq!(log.entries().len(), 4);
    assert_eq!(log.entries()[2], LogEntry::Boundary { tick: 3, seq: 3 });
    assert_eq!(log.entries()[2].op(), None);
    // The next pushed seq follows the boundary's like any entry's.
    let mut pushed = log.clone();
    assert_eq!(pushed.push(4, sphere_carve()), 5);

    let bytes = log.encode();
    assert_eq!(bytes.len(), 47 + 65 + 13 + 75);
    assert_eq!(bytes[47 + 65 + 12], KIND_BOUNDARY);
    assert_eq!(OpLog::decode(&bytes), Ok(log.clone()));
    // A cut after the boundary's seq is truncated at the boundary's start.
    assert_eq!(
        OpLog::decode(&bytes[..47 + 65 + 12]),
        Err(WireError::Truncated { at: 47 + 65 })
    );

    // The file header counts every entry, the boundary included.
    let f = LogFile {
        seed: 1,
        source_version: 1,
        extent: ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        ops: log,
        inputs: InputLog::new(),
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    };
    let mut bytes = Vec::new();
    f.write_to(&mut bytes).unwrap();
    assert_eq!(bytes.len(), 68 + 47 + 65 + 13 + 75);
    assert_eq!(&bytes[44..52], &4u64.to_le_bytes());
    assert_eq!(LogFile::read_from(&mut bytes.as_slice()), Ok(f));
}

#[test]
fn replay_skips_boundaries() {
    let (mut direct_writer, _residency) = solid3_world().into_writer();
    let direct = std::sync::Arc::clone(direct_writer.world());
    let expected: Vec<_> = [sphere_carve(), box_fill(), capsule_replace()]
        .iter()
        .map(|op| direct_writer.apply(op))
        .collect();
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let results = writer.replay(&log_with_boundary(), &PrefabRegistry::new());
    let results: Vec<_> = results
        .into_iter()
        .map(|r| r.map(|r| r.edit_result()))
        .collect();
    assert_eq!(results, expected);
    assert_eq!(world_hash(&world), world_hash(&direct));
}

#[test]
#[should_panic(expected = "op log seqs ascend")]
fn a_boundary_out_of_order_is_refused() {
    let mut log = OpLog::new();
    log.record(0, 3, sphere_carve());
    log.record_boundary(0, 3);
}

#[test]
#[should_panic(expected = "op log seqs ascend")]
fn record_refuses_a_seq_out_of_order() {
    let mut log = OpLog::new();
    log.record(0, 3, sphere_carve());
    log.record(0, 3, box_fill());
}

/// Bytes whose seqs do not strictly ascend decode to `OutOfOrder` at the offending entry's
/// offset, through an op log and through a log file (offsets there count the 64-byte header
/// with its empty prefab table),
/// instead of reaching `record`'s panic.
#[test]
fn seqs_that_do_not_ascend_are_out_of_order() {
    for second in [3, 5] {
        let mut ops = entry_bytes(0, 5, sphere_carve());
        assert_eq!(ops.len(), 47);
        ops.extend(entry_bytes(0, second, sphere_carve()));
        assert_eq!(
            OpLog::decode(&ops),
            Err(WireError::OutOfOrder { at: 47 }),
            "seqs 5, {second}"
        );

        let mut bytes = LogFile {
            seed: 1,
            source_version: 1,
            extent: ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            ops: OpLog::new(),
            inputs: InputLog::new(),
            prefabs: PrefabRegistry::new(),
            materials: Vec::new(),
        }
        .encode();
        assert_eq!(bytes.len(), 68);
        bytes[44..52].copy_from_slice(&2u64.to_le_bytes());
        bytes.extend(&ops);
        assert_eq!(
            LogFile::decode(&bytes),
            Err(WireError::OutOfOrder { at: 68 + 47 }),
            "file, seqs 5, {second}"
        );
    }
    assert_eq!(
        WireError::OutOfOrder { at: 47 }.to_string(),
        "op log seq out of order at offset 47"
    );
}

#[test]
fn a_cut_inside_an_entry_is_truncated_at_that_entry() {
    let bytes = three_entry_log().encode();
    let starts = [0usize, 47, 112];
    for cut in 1..bytes.len() {
        if starts.contains(&cut) {
            assert!(OpLog::decode(&bytes[..cut]).is_ok(), "cut {cut}");
            continue;
        }
        let at = *starts.iter().rev().find(|&&s| s < cut).unwrap();
        assert_eq!(
            OpLog::decode(&bytes[..cut]),
            Err(WireError::Truncated { at }),
            "cut {cut}"
        );
    }
}

#[test]
fn an_unknown_op_kind_is_reported() {
    let mut bytes = three_entry_log().encode();
    for k in [0u8, 14, KIND_BOUNDARY - 1, 200] {
        bytes[47 + 12] = k;
        assert_eq!(OpLog::decode(&bytes), Err(WireError::UnknownKind(k)));
    }
    let mut bytes = three_entry_log().encode();
    bytes[13] = 9;
    assert_eq!(OpLog::decode(&bytes), Err(WireError::UnknownKind(9)));
    let mut bytes = three_entry_log().encode();
    bytes[14] = 0;
    assert_eq!(OpLog::decode(&bytes), Err(WireError::UnknownKind(0)));
}

#[test]
fn an_input_len_past_the_end_is_truncated() {
    let mut inputs = InputLog::new();
    inputs.push(0, 0, vec![1, 2]);
    inputs.push(1, 0, vec![3, 4, 5]);
    let mut bytes = inputs.encode();
    // The second entry starts at 16; claim 4 bytes where 3 remain.
    bytes[16 + 12] = 4;
    assert_eq!(
        InputLog::decode(&bytes),
        Err(WireError::Truncated { at: 16 })
    );
    // A len the bytes cannot hold at all.
    bytes[16 + 12..16 + 14].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        InputLog::decode(&bytes),
        Err(WireError::Truncated { at: 16 })
    );
}

fn file() -> LogFile {
    let mut inputs = InputLog::new();
    inputs.push(0, 0, vec![1, 2, 3]);
    LogFile {
        seed: 0x5EED_0001,
        source_version: 1,
        extent: ChunkExtent::new([-2, -1, 0], [3, 4, 5]),
        ops: three_entry_log(),
        inputs,
        prefabs: PrefabRegistry::new(),
        materials: Vec::new(),
    }
}

#[test]
fn a_log_file_round_trips_with_a_68_byte_header() {
    let f = file();
    let mut bytes = Vec::new();
    f.write_to(&mut bytes).unwrap();
    assert_eq!(f.header_len(), 68);
    assert_eq!(bytes.len(), 68 + 47 + 65 + 75 + 17);
    assert_eq!(&bytes[0..4], b"VXEL");
    assert_eq!(&bytes[4..8], &LOG_FORMAT.to_le_bytes());
    assert_eq!(&bytes[8..16], &0x5EED_0001u64.to_le_bytes());
    assert_eq!(&bytes[16..20], &1u32.to_le_bytes());
    assert_eq!(&bytes[20..24], &(-2i32).to_le_bytes());
    assert_eq!(&bytes[40..44], &5i32.to_le_bytes());
    assert_eq!(&bytes[44..52], &3u64.to_le_bytes());
    assert_eq!(&bytes[52..60], &1u64.to_le_bytes());
    assert_eq!(&bytes[60..64], &0u32.to_le_bytes());
    assert_eq!(&bytes[64..68], &0u32.to_le_bytes());
    assert_eq!(LogFile::read_from(&mut bytes.as_slice()), Ok(f));
}

/// A save whose log stamps the 16³ vault: a 34-byte stamp entry, and a header of 60 fixed
/// bytes, the table's count, the vault's id and its 8 724 bytes of content (12 of size, then
/// its eight bricks, each a tag byte and 1088 bytes, since every one holds shell and air).
fn vault_file() -> (LogFile, u64) {
    let vault = std::sync::Arc::new(Prefab::vault(16, 4));
    let mut all = PrefabRegistry::new();
    let id = all.register(vault.clone()).unwrap();
    // A second registered prefab the log does not name stays out of the table.
    all.register(std::sync::Arc::new(Prefab::vault(4, 2)))
        .unwrap();
    let mut ops = OpLog::new();
    ops.push(0, sphere_carve());
    ops.push(1, stamp_op(id));
    let prefabs = all.subset(ops.prefab_ids());
    assert_eq!(prefabs.len(), 1);
    let f = LogFile {
        seed: 9,
        source_version: 1,
        extent: ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        ops,
        inputs: InputLog::new(),
        prefabs,
        materials: Vec::new(),
    };
    (f, id)
}

#[test]
fn a_save_with_a_stamp_carries_its_prefab_in_the_header() {
    let (f, id) = vault_file();
    assert_eq!(Prefab::vault(16, 4).encoded_len(), 8_724);
    let bytes = f.encode();
    assert_eq!(&bytes[4..8], &LOG_FORMAT.to_le_bytes());
    assert_eq!(LOG_FORMAT, 7);
    assert_eq!(f.header_len(), 60 + 4 + 8 + 8_724 + 4);
    assert_eq!(bytes.len(), 60 + 4 + 8 + 8_724 + 4 + 47 + 34);
    assert_eq!(&bytes[60..64], &1u32.to_le_bytes());
    assert_eq!(&bytes[64..72], &id.to_le_bytes());
    assert_eq!(&bytes[72..76], &16u32.to_le_bytes());
    let back = LogFile::decode(&bytes).unwrap();
    assert_eq!(back, f);
    assert_eq!(back.prefabs.get(id).map(|p| p.id()), Some(id));

    // The first brick is stored whole (tag 2).
    assert_eq!(bytes[72 + 12], 2);
    // One byte of the vault's content flipped (an air voxel inside the first brick): refused,
    // naming the id the table gave it.
    let mut bad = bytes.clone();
    bad[72 + 12 + 1 + 2 * 100] ^= 1;
    assert_eq!(LogFile::decode(&bad), Err(WireError::PrefabMismatch { id }));
    // A mask bit flipped: the voxel it clears changes the content too.
    let mut bad = bytes.clone();
    bad[72 + 12 + 1 + 2 * 512] ^= 1;
    assert_eq!(LogFile::decode(&bad), Err(WireError::PrefabMismatch { id }));
}

/// A format-1 file (the fixed header, no table) still decodes, with an empty table.
#[test]
fn a_format_1_file_still_decodes() {
    let f = file();
    let mut bytes = f.encode();
    bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
    bytes.drain(60..68);
    assert_eq!(bytes.len(), 60 + 47 + 65 + 75 + 17);
    assert_eq!(LogFile::decode(&bytes), Ok(f));
}

/// Replay resolves a stamp in the table it is given; without the id it is refused, naming the
/// id, and changes nothing.
#[test]
fn replay_resolves_stamps_in_the_table() {
    let (f, id) = vault_file();
    let (mut direct_writer, _residency) = solid3_world().into_writer();
    let direct = std::sync::Arc::clone(direct_writer.world());
    let vault = Prefab::vault(16, 4);
    let expected = [
        direct_writer.apply(&sphere_carve()),
        direct_writer.stamp(
            &vault,
            VoxelCoord([32, -32, 7]),
            Rot::from_index(5).unwrap(),
        ),
    ];
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let results = writer.replay(&f.ops, &f.prefabs);
    assert_eq!(results.len(), 2);
    for (r, e) in results.iter().zip(&expected) {
        assert_eq!(&r.clone().map(|r| r.edit_result()), e);
    }
    assert_eq!(world_hash(&world), world_hash(&direct));

    let (mut bare_writer, _residency) = solid3_world().into_writer();
    let bare = std::sync::Arc::clone(bare_writer.world());
    let results = bare_writer.replay(&f.ops, &PrefabRegistry::new());
    assert_eq!(results[1], Err(EditError::UnknownPrefab(id)));
    let (mut only_carve_writer, _residency) = solid3_world().into_writer();
    let only_carve = std::sync::Arc::clone(only_carve_writer.world());
    only_carve_writer.apply(&sphere_carve()).unwrap();
    assert_eq!(world_hash(&bare), world_hash(&only_carve));
}

/// The registry keeps the first prefab under an id; the same content again is a no-op.
#[test]
fn a_registry_refuses_a_second_content_under_one_id_only() {
    let mut reg = PrefabRegistry::new();
    let a = std::sync::Arc::new(Prefab::vault(16, 4));
    let id = reg.register(a.clone()).unwrap();
    assert_eq!(id, a.id());
    assert_eq!(
        reg.register(std::sync::Arc::new(Prefab::vault(16, 4))),
        Ok(id)
    );
    assert_eq!(reg.len(), 1);
    assert!(reg.contains(id));
    assert_eq!(
        PrefabCollision { id }.to_string(),
        format!("another prefab is registered under id {id:#018x}")
    );
}

#[test]
fn a_log_file_with_a_wrong_header_is_refused() {
    let mut bytes = file().encode();
    bytes[0] = b'X';
    assert_eq!(LogFile::decode(&bytes), Err(WireError::BadMagic));

    for format in [0u32, LOG_FORMAT + 1] {
        let mut bytes = file().encode();
        bytes[4..8].copy_from_slice(&format.to_le_bytes());
        assert_eq!(
            LogFile::decode(&bytes),
            Err(WireError::UnsupportedFormat(format))
        );
    }

    let bytes = file().encode();
    assert_eq!(
        LogFile::decode(&bytes[..59]),
        Err(WireError::Truncated { at: 0 })
    );
    // The input entry starts after the header and three op entries.
    assert_eq!(
        LogFile::decode(&bytes[..bytes.len() - 1]),
        Err(WireError::Truncated { at: 68 + 187 })
    );
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(
        LogFile::decode(&long),
        Err(WireError::Trailing { at: bytes.len() })
    );
}

#[test]
fn replay_applies_in_seq_order_and_matches_direct_apply() {
    let ops = [
        EditOp::sphere(center_of_voxel([0, 0, 0]), 10 * FIXED_ONE, Mode::Carve),
        EditOp::sphere(center_of_voxel([0, 0, 0]), 10 * FIXED_ONE, Mode::Fill(2)),
        EditOp::sphere(
            center_of_voxel([0, 0, 0]),
            10 * FIXED_ONE,
            Mode::Replace { from: 2, to: 5 },
        ),
        EditOp::sphere(center_of_voxel([10000, 0, 0]), FIXED_ONE, Mode::Carve),
    ];
    let (mut direct_writer, _residency) = solid3_world().into_writer();
    let direct = std::sync::Arc::clone(direct_writer.world());
    let expected: Vec<_> = ops.iter().map(|op| direct_writer.apply(op)).collect();

    let mut log = OpLog::new();
    for op in ops {
        log.push(0, op);
    }
    let decoded = OpLog::decode(&log.encode()).unwrap();
    let (mut writer, _residency) = solid3_world().into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let results: Vec<_> = writer
        .replay(&decoded, &PrefabRegistry::new())
        .into_iter()
        .map(|r| r.map(|r| r.edit_result()))
        .collect();
    assert_eq!(results, expected);
    assert_eq!(results[0].as_ref().unwrap().changed_from, [(3, 4169)]);
    assert_eq!(
        results[3],
        Err(EditError::NotResident(ChunkCoord([156, -1, 0])))
    );
    assert_eq!(world_hash(&world), world_hash(&direct));
}

/// Plan 0083 Phase 3 done-when 3: a log file encoded under format 2 (dense prefabs; bytes
/// committed before the brick form, `tests/fixtures/format2_stamps.vxl`: a carve and two
/// stamps, the 16³ vault turned by rotation 5 and a 20 x 12 x 41 masked prefab of partial
/// bricks turned by rotation 13) decodes and replays to the hash pinned when it was written,
/// and its format-3 re-encoding decodes and replays to the same hash.
#[test]
fn a_format_2_save_still_replays() {
    let bytes = include_bytes!("../fixtures/format2_stamps.vxl");
    assert_eq!(&bytes[4..8], &2u32.to_le_bytes(), "the fixture is format 2");
    let f = LogFile::decode(bytes).expect("a format-2 file decodes");
    assert_eq!(f.prefabs.len(), 2);
    assert!(f.prefabs.contains(0x9fd1_757b_6f4c_eb45), "the vault's id");
    assert!(
        f.prefabs.contains(0xdc5c_b41b_4c2c_8a64),
        "the masked prefab's id"
    );
    let replay = |f: &LogFile| {
        let (mut w_writer, _residency) = solid3_world().into_writer();
        let w = std::sync::Arc::clone(w_writer.world());
        for r in w_writer.replay(&f.ops, &f.prefabs) {
            r.expect("each op applies");
        }
        w.voxel_hash()
    };
    // Pinned on the dense form when the fixture was written.
    assert_eq!(replay(&f), 0x0e7d_734c_3109_70ef);
    let again = f.encode();
    assert_eq!(&again[4..8], &LOG_FORMAT.to_le_bytes());
    let g = LogFile::decode(&again).expect("its format-4 encoding decodes");
    assert_eq!(g, f);
    assert_eq!(replay(&g), 0x0e7d_734c_3109_70ef);
    assert!(
        again.len() < bytes.len(),
        "{} >= {}",
        again.len(),
        bytes.len()
    );
}

/// A prefab table record whose size the bytes cannot hold is refused before anything is
/// allocated for it: the vault file's size (three `u32` at byte 72) rewritten in place, and
/// the same sizes read alone by both prefab decoders.
#[test]
fn a_prefab_record_with_a_hostile_size_is_refused() {
    let (f, _) = vault_file();
    let bytes = f.encode();
    let with_size = |size: [u32; 3]| {
        let mut bad = bytes.clone();
        for (k, s) in size.iter().enumerate() {
            bad[72 + 4 * k..76 + 4 * k].copy_from_slice(&s.to_le_bytes());
        }
        bad
    };
    let big = u32::MAX - 7;
    let half = i32::MAX.unsigned_abs();
    // One zero dimension: no brick is counted, so nothing else would bound the other two.
    for size in [[0, big, big], [big, 0, 16], [16, 16, 0], [0, 0, 0]] {
        assert_eq!(
            LogFile::decode(&with_size(size)),
            Err(WireError::PrefabSize { at: 0 }),
            "{size:?}"
        );
    }
    // A dimension past `i32::MAX`.
    assert_eq!(
        LogFile::decode(&with_size([half + 1, 16, 16])),
        Err(WireError::PrefabSize { at: 0 })
    );
    // A grid whose brick count overflows `usize`, and one of one brick more than the bytes
    // left after the size (8 712 of content, 4 of materials count, 34 and 47 of entries: 8 797).
    assert_eq!(
        LogFile::decode(&with_size([half, half, half])),
        Err(WireError::Truncated { at: 0 })
    );
    assert_eq!(
        LogFile::decode(&with_size([8 * 8_798, 8, 8])),
        Err(WireError::Truncated { at: 0 })
    );

    // The decoders alone, on the 12 bytes of a size and nothing after.
    let record = |size: [u32; 3]| {
        size.iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>()
    };
    for size in [[0, big, big], [big, big, 0], [half + 1, 1, 1]] {
        let b = record(size);
        assert_eq!(
            Prefab::decode(&mut Reader::new(&b)).map(|p| p.size()),
            Err(WireError::PrefabSize { at: 0 }),
            "{size:?}"
        );
        assert_eq!(
            Prefab::decode_dense(&mut Reader::new(&b)).map(|p| p.size()),
            Err(WireError::PrefabSize { at: 0 }),
            "{size:?}"
        );
    }
    let b = record([8, 8, 16]);
    assert_eq!(
        Prefab::decode(&mut Reader::new(&b)).map(|p| p.size()),
        Err(WireError::Truncated { at: 0 })
    );
    assert_eq!(
        Prefab::decode_dense(&mut Reader::new(&b)).map(|p| p.size()),
        Err(WireError::Truncated { at: 0 })
    );
    // One brick with its tag byte present decodes: the smallest record there is.
    let mut b = record([8, 8, 8]);
    b.push(0);
    assert_eq!(
        Prefab::decode(&mut Reader::new(&b)).map(|p| p.size()),
        Ok([8, 8, 8])
    );
}

/// A header's extent is any two corners (bytes 20 to 44). One spanning the whole `i32` range
/// decodes, and its size and chunk count saturate instead of overflowing; reversed corners
/// are an empty extent.
#[test]
fn a_header_extent_wider_than_i32_saturates() {
    let mut bytes = file().encode();
    for k in 0..3 {
        bytes[20 + 4 * k..24 + 4 * k].copy_from_slice(&i32::MIN.to_le_bytes());
        bytes[32 + 4 * k..36 + 4 * k].copy_from_slice(&i32::MAX.to_le_bytes());
    }
    let wide = LogFile::decode(&bytes).unwrap().extent;
    assert_eq!(wide, ChunkExtent::new([i32::MIN; 3], [i32::MAX; 3]));
    assert_eq!(wide.size(), [i32::MAX; 3]);
    assert_eq!(wide.len(), usize::MAX);
    assert!(!wide.is_empty());
    let reversed = ChunkExtent::new([i32::MAX; 3], [i32::MIN; 3]);
    assert_eq!((reversed.size(), reversed.len()), ([0; 3], 0));
    assert_eq!(file().extent.size(), [5, 5, 5]);
    assert_eq!(file().extent.len(), 125);
}

#[test]
fn physics_ops_results_and_errors_round_trip_on_wire() {
    use svet_world::wire::{
        OP_BODY_STEP, OP_DETACH, OP_SETTLE, OP_SPAWN_BODY, decode_error, decode_op,
        decode_op_result, encode_error, encode_op, encode_op_result,
    };
    use svet_world::{BodyStepResult, DetachResult, SettleResult, SpawnBodyResult};

    let ops = [
        (
            OP_SPAWN_BODY,
            Op::SpawnBody {
                prefab: 0x0123_4567_89ab_cdef,
                kind: 1,
                pos: Fixed3([1024, -512, 2048]),
                rot_q30: [1 << 30, 0, 0, 0],
                lin_vel: Fixed3([12, -4, 0]),
                ang_vel: [100, -200, 300],
            },
        ),
        (
            OP_DETACH,
            Op::Detach {
                cells: vec![CellCoord([1, 2, 3]), CellCoord([-1, 0, 4])],
                kind: 0,
            },
        ),
        (OP_BODY_STEP, Op::BodyStep { ticks: 4 }),
        (OP_SETTLE, Op::Settle { body_id: 42 }),
    ];

    for (want_kind, op) in &ops {
        let mut buf = Vec::new();
        encode_op(&mut buf, op);
        assert_eq!(buf[0], *want_kind);
        let mut r = Reader::new(&buf);
        assert_eq!(decode_op(&mut r), Ok(op.clone()));
        assert!(r.is_empty());
    }

    // Invalid kind tag (> 1) and zero-tick BodyStep are rejected.
    let mut bad_step = Vec::new();
    encode_op(&mut bad_step, &Op::BodyStep { ticks: 0 });
    assert_eq!(
        decode_op(&mut Reader::new(&bad_step)),
        Err(WireError::NonCanonical { at: 0 })
    );
    let mut bad_kind = Vec::new();
    encode_op(
        &mut bad_kind,
        &Op::Detach {
            cells: vec![],
            kind: 2,
        },
    );
    assert_eq!(
        decode_op(&mut Reader::new(&bad_kind)),
        Err(WireError::UnknownKind(2))
    );

    let results = [
        OpResult::SpawnBody(SpawnBodyResult {
            body_id: 7,
            voxels: vec![(1, 64), (3, 12)],
        }),
        OpResult::Detach(DetachResult {
            body_id: 8,
            detached: vec![(2, 512)],
            touched: vec![ChunkCoord([0, 0, 0])],
            aabb: Some((VoxelCoord([0, 0, 0]), VoxelCoord([7, 7, 7]))),
        }),
        OpResult::BodyStep(BodyStepResult {
            active_bodies: 5,
            active_islands: 2,
            contacts_solved: 16,
            state_hash: 0xdead_beef_cafe_babe,
            pending_settle: vec![1, 3],
            crushed: Vec::new(),
            touched: Vec::new(),
            aabb: None,
        }),
        OpResult::BodyStep(BodyStepResult {
            active_bodies: 3,
            active_islands: 1,
            contacts_solved: 8,
            state_hash: 0x0197_0002_cafe_babe,
            pending_settle: vec![],
            crushed: vec![(2, 128), (5, 16)],
            touched: vec![ChunkCoord([0, 0, 0])],
            aabb: Some((VoxelCoord([8, 8, 16]), VoxelCoord([23, 23, 19]))),
        }),
        OpResult::Settle(SettleResult {
            body_id: 7,
            placed: vec![(1, 62)],
            gained: vec![(3, 1)],
            lost: vec![(1, 2)],
            touched: vec![ChunkCoord([0, 0, 0])],
            aabb: Some((VoxelCoord([8, 8, 8]), VoxelCoord([15, 15, 15]))),
        }),
    ];
    for res in &results {
        let mut buf = Vec::new();
        encode_op_result(&mut buf, res);
        let mut r = Reader::new(&buf);
        assert_eq!(decode_op_result(&mut r), Ok(res.clone()));
        assert!(r.is_empty());
    }

    // Non-crushing BodyStepResult adds exactly 1 trailing zero byte (compact wire format),
    // while crushing BodyStepResult exposes (crushed, touched, aabb) via OpResult::edit_result().
    let quiet_step = OpResult::BodyStep(BodyStepResult {
        active_bodies: 1,
        active_islands: 1,
        contacts_solved: 2,
        state_hash: 99,
        pending_settle: vec![],
        crushed: vec![],
        touched: vec![],
        aabb: None,
    });
    let mut quiet_buf = Vec::new();
    encode_op_result(&mut quiet_buf, &quiet_step);
    // 1 kind + 4+4+4+8 + 2 (0 pending_settle) + 1 (0 crush flag) = 24 bytes.
    assert_eq!(quiet_buf.len(), 24);
    assert_eq!(*quiet_buf.last().unwrap(), 0);
    assert_eq!(quiet_step.edit_result(), EditResult::default());
    assert_eq!(quiet_step.aabb(), None);

    let crush_step = OpResult::BodyStep(BodyStepResult {
        active_bodies: 1,
        active_islands: 1,
        contacts_solved: 4,
        state_hash: 100,
        pending_settle: vec![],
        crushed: vec![(2, 64)],
        touched: vec![ChunkCoord([0, 0, 0])],
        aabb: Some((VoxelCoord([0, 0, 0]), VoxelCoord([7, 7, 1]))),
    });
    let er = crush_step.edit_result();
    assert_eq!(er.changed_from, vec![(2, 64)]);
    assert_eq!(er.touched, vec![ChunkCoord([0, 0, 0])]);
    assert_eq!(
        er.aabb,
        Some((VoxelCoord([0, 0, 0]), VoxelCoord([7, 7, 1])))
    );
    assert_eq!(crush_step.aabb(), er.aabb);

    for err in [EditError::NoDynamics, EditError::UnknownBody(99)] {
        let mut buf = Vec::new();
        encode_error(&mut buf, &err);
        let mut r = Reader::new(&buf);
        assert_eq!(decode_error(&mut r), Ok(err));
        assert!(r.is_empty());
    }

    // Applying physics ops without a Dynamics handler returns EditError::NoDynamics.
    let (mut w, _r) = solid3_world().into_writer();
    assert_eq!(
        Op::BodyStep { ticks: 1 }.apply(&mut w, &PrefabRegistry::new()),
        Err(EditError::NoDynamics)
    );
}

#[test]
fn carve_body_op_and_result_round_trip_on_wire() {
    use svet_world::wire::{
        OP_CARVE_BODY, decode_op, decode_op_result, encode_op, encode_op_result,
    };
    use svet_world::{CarveBodyResult, Shape};

    let sphere_op = Op::CarveBody {
        body_id: 7,
        shape: Shape::Sphere {
            c: Fixed3([256, -128, 512]),
            r: 384,
        },
        ragged_seed: 0,
    };
    let mut buf = Vec::new();
    encode_op(&mut buf, &sphere_op);
    assert_eq!(buf[0], OP_CARVE_BODY);
    // Plan 0195 NFR §4: sphere Op::CarveBody wire encoding <= 56 B.
    assert_eq!(buf.len(), 42);
    let mut r = Reader::new(&buf);
    assert_eq!(decode_op(&mut r), Ok(sphere_op.clone()));
    assert!(r.is_empty());

    let capsule_op = Op::CarveBody {
        body_id: 9,
        shape: Shape::Capsule {
            a: Fixed3([0, 0, 0]),
            b: Fixed3([1024, 0, 0]),
            r: 512,
        },
        ragged_seed: 0x1234_5678,
    };
    buf.clear();
    encode_op(&mut buf, &capsule_op);
    assert_eq!(buf[0], OP_CARVE_BODY);
    let mut r = Reader::new(&buf);
    assert_eq!(decode_op(&mut r), Ok(capsule_op));
    assert!(r.is_empty());

    for res in [
        OpResult::CarveBody(CarveBodyResult {
            body_id: 7,
            removed: vec![(1, 18), (4, 6)],
            spawned: vec![9, 10],
            survived: true,
            world_aabb: ([1, 2, 3], [8, 9, 10]),
        }),
        OpResult::CarveBody(CarveBodyResult {
            body_id: 11,
            removed: vec![(2, 4)],
            spawned: vec![],
            survived: false,
            world_aabb: ([-3, -2, -1], [0, 1, 2]),
        }),
    ] {
        buf.clear();
        encode_op_result(&mut buf, &res);
        assert_eq!(buf[0], OP_CARVE_BODY);
        let mut r = Reader::new(&buf);
        assert_eq!(decode_op_result(&mut r), Ok(res));
        assert!(r.is_empty());
    }

    let (mut w, _r) = solid3_world().into_writer();
    assert_eq!(
        sphere_op.apply(&mut w, &PrefabRegistry::new()),
        Err(EditError::NoDynamics)
    );
}

/// Plan 0191 Phase 2 / Plan 0173 Phase 1 / Plan 0205 Phase 1: format 7 preserves
/// `Material::metallic`, integer `hardness` (`u16`), `compressive_strength` and
/// `tensile_strength`, formats 4..=6 decode cleanly with deterministic fallbacks, and
/// `LogFile::replay` appends `self.materials` before replaying ops.
#[test]
fn format_7_round_trips_constitutive_and_formats_4_5_6_decode_with_defaults() {
    let lead = Material {
        albedo: [0.3, 0.3, 0.35],
        roughness: 0.25,
        metallic: 0.9,
        hardness: 420,
        density: 11_340,
        friction: 210,
        restitution: 5,
        compressive_strength: 4_500,
        tensile_strength: 3_600,
        debris: 2,
        ..Material::named("lead")
    };
    let brine = Material {
        hardness: 0,
        density: 1_025,
        friction: 10,
        restitution: 0,
        compressive_strength: 0,
        tensile_strength: 0,
        debris: AIR,
        ..Material::liquid("brine", LiquidOptics::default())
    };
    let mut ops = OpLog::new();
    // Fill a voxel with the appended material id (table starts with 4 rows: 0..4, so `lead` is 4).
    ops.push(
        0,
        Op::Edit(EditOp::box_(
            Fixed3([10 * FIXED_ONE, 10 * FIXED_ONE, 10 * FIXED_ONE]),
            Fixed3([12 * FIXED_ONE, 12 * FIXED_ONE, 12 * FIXED_ONE]),
            Mode::Fill(4),
        )),
    );
    let f7 = LogFile {
        seed: 7,
        source_version: 1,
        extent: ChunkExtent::new([0; 3], [1; 3]),
        ops,
        inputs: InputLog::new(),
        prefabs: PrefabRegistry::new(),
        materials: vec![lead.clone(), brine.clone()],
    };
    let bytes7 = f7.encode();
    assert_eq!(&bytes7[4..8], &7u32.to_le_bytes());
    let decoded7 = LogFile::decode(&bytes7).expect("format 7 decodes");
    assert_eq!(decoded7, f7);
    let m7 = &decoded7.materials[0];
    assert_eq!((m7.metallic, m7.roughness, m7.hardness), (0.9, 0.25, 420));
    assert_eq!(
        (m7.density, m7.friction, m7.restitution, m7.debris),
        (11_340, 210, 5, 2)
    );
    assert_eq!(
        (m7.compressive_strength, m7.tensile_strength),
        (4_500, 3_600)
    );
    assert_eq!(
        (
            decoded7.materials[1].metallic,
            decoded7.materials[1].density,
            decoded7.materials[1].hardness
        ),
        (0.0, 1_025, 0)
    );

    // `LogFile::replay` appends `self.materials` onto the writer's world before applying ops.
    let mut base_table = MaterialTable::new();
    for name in ["dirt", "stone", "rock"] {
        base_table.push(Material::named(name));
    }
    let (mut writer, _r) = World::generate(
        ChunkExtent::new([0; 3], [1; 3]),
        &UniformSource(AIR),
        &base_table,
    )
    .into_writer();
    assert_eq!(writer.world().materials().len(), 4);
    let results = decoded7.replay(&mut writer, None);
    assert_eq!(results.len(), 1);
    assert!(results[0].is_ok());
    assert_eq!(writer.world().materials().len(), 6);
    assert_eq!(writer.world().materials().get(4), Some(&lead));
    assert_eq!(writer.world().materials().get(5), Some(&brine));
    assert_eq!(writer.world().material_at([10, 10, 10]), Some(4));
}

#[test]
fn formats_4_5_6_decode_with_constitutive_defaults_and_validate_metallic() {
    let lead = Material {
        albedo: [0.3, 0.3, 0.35],
        roughness: 0.25,
        metallic: 0.9,
        hardness: 420,
        density: 11_340,
        friction: 210,
        restitution: 5,
        compressive_strength: 4_500,
        tensile_strength: 3_600,
        debris: 2,
        ..Material::named("lead")
    };
    let single_row = LogFile {
        seed: 7,
        source_version: 1,
        extent: ChunkExtent::new([0; 3], [1; 3]),
        ops: OpLog::new(),
        inputs: InputLog::new(),
        prefabs: PrefabRegistry::new(),
        materials: vec![lead],
    };
    let bytes_single = single_row.encode();
    let defaults = Material::named("lead");

    let decode_trunc = |fmt: u32, strip: usize| {
        let mut buf = bytes_single.clone();
        buf[4..8].copy_from_slice(&fmt.to_le_bytes());
        buf.truncate(bytes_single.len() - strip);
        LogFile::decode(&buf)
            .expect("legacy format decodes")
            .materials
            .remove(0)
    };
    let m6 = decode_trunc(6, 2);
    assert_eq!(
        (m6.name.as_str(), m6.metallic, m6.hardness),
        ("lead", 0.9, defaults.hardness)
    );
    assert_eq!(
        (m6.compressive_strength, m6.tensile_strength),
        (4_500, 4_500 / 4)
    );

    let m5 = decode_trunc(5, 6);
    assert_eq!(
        (m5.name.as_str(), m5.metallic, m5.hardness),
        ("lead", 0.0, defaults.hardness)
    );
    assert_eq!(
        (m5.density, m5.friction, m5.restitution, m5.debris),
        (11_340, 210, 5, 2)
    );
    assert_eq!(
        (m5.compressive_strength, m5.tensile_strength),
        (4_500, 4_500 / 4)
    );

    let m4 = decode_trunc(4, 14);
    assert_eq!(
        (m4.albedo, m4.metallic, m4.hardness),
        ([0.3, 0.3, 0.35], 0.0, defaults.hardness)
    );
    assert_eq!(m4.density, defaults.density);
    assert_eq!(
        (m4.friction, m4.restitution, m4.debris),
        (defaults.friction, defaults.restitution, defaults.debris)
    );
    assert_eq!(
        (m4.compressive_strength, m4.tensile_strength),
        (defaults.compressive_strength, defaults.tensile_strength)
    );

    // Format-7 decode rejects `hardness_word > u16::MAX` as `InvalidMaterial`.
    {
        let mut bad_hardness = bytes_single.clone();
        let n = bad_hardness.len();
        assert_eq!(&bad_hardness[n - 46..n - 42], &420u32.to_le_bytes());
        bad_hardness[n - 46..n - 42].copy_from_slice(&65_536u32.to_le_bytes());
        assert!(
            matches!(
                LogFile::decode(&bad_hardness),
                Err(WireError::InvalidMaterial { .. })
            ),
            "expected InvalidMaterial for hardness_word = 65536"
        );
    }

    // Format-7 decode rejects non-finite or out-of-range `metallic` values and normalizes -0.0.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
        let mut corrupt = bytes_single.clone();
        let n = corrupt.len();
        corrupt[n - 6..n - 2].copy_from_slice(&bad.to_bits().to_le_bytes());
        assert!(
            matches!(
                LogFile::decode(&corrupt),
                Err(WireError::InvalidMaterial { .. })
            ),
            "expected InvalidMaterial for metallic={bad:?}"
        );
    }
    let mut neg_zero = bytes_single;
    let n = neg_zero.len();
    neg_zero[n - 6..n - 2].copy_from_slice(&(-0.0_f32).to_bits().to_le_bytes());
    let decoded_nz = LogFile::decode(&neg_zero).expect("-0.0 metallic normalizes to +0.0");
    assert_eq!(
        decoded_nz.materials[0].metallic.to_bits(),
        0.0_f32.to_bits()
    );
}

/// Plan 0084 Phase 1: wire kind `2` (`OP_STAMP`) stays 34 B for default `Overwrite` + `None`,
/// while wire kind `11` (`OP_STAMP_POLICY`) round-trips policy + region (`35 B` without region,
/// `59 B` with region) and rejects non-canonical / unknown flag bytes.
#[test]
fn stamp_policy_wire_kind_11_sizes_round_trip_and_canonical_errors() {
    assert_eq!(OP_STAMP, 2);
    assert_eq!(OP_STAMP_POLICY, 11);

    let base = stamp_op(0x1122_3344_5566_7788);
    let b2 = op_entry_bytes(1, 2, base.clone());
    assert_eq!(b2.len(), 34);
    assert_eq!(b2[12], OP_STAMP);

    let into_air_full = Op::Stamp {
        prefab: 0x1122_3344_5566_7788,
        origin: VoxelCoord([32, -32, 7]),
        rot: Rot::from_index(5).unwrap(),
        policy: StampPolicy::IntoAir,
        region: None,
    };
    let b_no_reg = op_entry_bytes(1, 2, into_air_full.clone());
    assert_eq!(b_no_reg.len(), 35);
    assert_eq!(b_no_reg[12], OP_STAMP_POLICY);

    let variants = [
        Op::Stamp {
            prefab: 7,
            origin: VoxelCoord([1, -2, 3]),
            rot: Rot::IDENTITY,
            policy: StampPolicy::IntoAir,
            region: None,
        },
        Op::Stamp {
            prefab: 8,
            origin: VoxelCoord([1, -2, 3]),
            rot: Rot::Z90,
            policy: StampPolicy::Erase,
            region: None,
        },
        Op::Stamp {
            prefab: 9,
            origin: VoxelCoord([-10, 20, -30]),
            rot: Rot::from_index(13).unwrap(),
            policy: StampPolicy::Overwrite,
            region: Some(([0, 1, 2], [7, 8, 9])),
        },
        Op::Stamp {
            prefab: 10,
            origin: VoxelCoord([0, 0, 0]),
            rot: Rot::from_index(23).unwrap(),
            policy: StampPolicy::IntoAir,
            region: Some(([-1, 0, 4], [15, 16, 17])),
        },
        Op::Stamp {
            prefab: 11,
            origin: VoxelCoord([4, 5, 6]),
            rot: Rot::from_index(3).unwrap(),
            policy: StampPolicy::Erase,
            region: Some(([0, 0, 0], [3, 3, 3])),
        },
    ];
    for op in variants {
        let entry = op_entry_bytes(9, 10, op.clone());
        let has_region = matches!(
            op,
            Op::Stamp {
                region: Some(_),
                ..
            }
        );
        assert_eq!(entry[12], OP_STAMP_POLICY);
        assert_eq!(entry.len(), if has_region { 59 } else { 35 });
        let mut r = Reader::new(&entry);
        let decoded = LogEntry::decode(&mut r).expect("decode kind 11");
        assert_eq!(decoded.op(), Some(&op));
        assert!(r.is_empty());
    }

    // Non-canonical: kind 11 carrying `Overwrite` + `region: None` (`flags == 0`).
    let mut non_canon = b_no_reg.clone();
    non_canon[34] = STAMP_POLICY_OVERWRITE;
    assert_eq!(
        LogEntry::decode(&mut Reader::new(&non_canon)),
        Err(WireError::NonCanonical { at: 0 })
    );

    // Unknown policy value `3` and reserved flag bit `0x40`.
    for bad in [3u8, 0x40, STAMP_FLAG_REGION | 3, 0xFF] {
        let mut raw = b_no_reg.clone();
        raw[34] = bad;
        assert_eq!(
            LogEntry::decode(&mut Reader::new(&raw)),
            Err(WireError::UnknownKind(bad))
        );
    }

    // Truncated region payload on kind 11 reports entry start offset `0`.
    let with_reg = op_entry_bytes(
        1,
        2,
        Op::Stamp {
            prefab: 99,
            origin: VoxelCoord([0, 0, 0]),
            rot: Rot::IDENTITY,
            policy: StampPolicy::IntoAir,
            region: Some(([0, 0, 0], [1, 1, 1])),
        },
    );
    assert_eq!(with_reg.len(), 59);
    assert_eq!(
        LogEntry::decode(&mut Reader::new(&with_reg[..58])),
        Err(WireError::Truncated { at: 0 })
    );
}

/// Plan 0084 Phase 1: `PrefabRegistry::register` refuses a colliding content id with different
/// prefab voxels and leaves the first prefab intact.
#[test]
fn a_registry_refuses_colliding_id_with_different_content() {
    let mut reg = PrefabRegistry::new();
    let a = std::sync::Arc::new(Prefab::uniform([4, 4, 4], 2).with_id_for_test(0xDEAD_BEEF));
    let b = std::sync::Arc::new(Prefab::uniform([4, 4, 4], 4).with_id_for_test(0xDEAD_BEEF));
    assert_ne!(*a, *b);
    assert_eq!(a.id(), b.id());

    assert_eq!(reg.register(a.clone()), Ok(0xDEAD_BEEF));
    assert_eq!(reg.register(b), Err(PrefabCollision { id: 0xDEAD_BEEF }));
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.get(0xDEAD_BEEF).map(|p| p.as_ref()), Some(a.as_ref()));
}

/// Plan 0194 Phase 1: `EditOp` with `ragged_seed == 0` encodes identically to `OP_EDIT`
/// (`47 B` sphere carve), while non-zero `ragged_seed` uses `OP_EDIT_RAGGED` (kind `12`,
/// `+4 B`), round-trips losslessly across shapes/modes, and rejects `seed == 0` as
/// `WireError::NonCanonical`.
#[test]
fn ragged_edit_wire_kind_12_round_trips_and_keeps_smooth_47b() {
    assert_eq!(OP_EDIT, 1);
    assert_eq!(OP_EDIT_RAGGED, 12);

    let smooth = sphere_carve();
    let smooth_bytes = entry_bytes(0, 0, smooth);
    assert_eq!(smooth_bytes.len(), 47);
    assert_eq!(smooth_bytes[12], OP_EDIT);
    assert_eq!(entry_bytes(0, 0, smooth.with_ragged(0)), smooth_bytes);

    let ragged = smooth.with_ragged(7);
    let ragged_bytes = entry_bytes(0, 0, ragged);
    assert_eq!(ragged_bytes.len(), 51);
    assert_eq!(ragged_bytes[12], OP_EDIT_RAGGED);
    assert_eq!(&ragged_bytes[13..47], &smooth_bytes[13..47]);
    assert_eq!(&ragged_bytes[47..51], &7u32.to_le_bytes());

    for op in [
        sphere_carve().with_ragged(7),
        box_fill().with_ragged(0xDEAD_BEEF),
        capsule_replace().with_ragged(1),
    ] {
        let bytes = entry_bytes(11, 22, op);
        assert_eq!(bytes[12], OP_EDIT_RAGGED);
        let mut r = Reader::new(&bytes);
        let entry = LogEntry::decode(&mut r).expect("decode OP_EDIT_RAGGED");
        assert_eq!(entry.op(), Some(&Op::Edit(op)));
        assert!(r.is_empty());
    }

    // Non-canonical: kind 12 with ragged_seed == 0.
    let mut non_canon = ragged_bytes.clone();
    non_canon[47..51].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        LogEntry::decode(&mut Reader::new(&non_canon)),
        Err(WireError::NonCanonical { at: 0 })
    );

    // Truncated seed reports entry offset 0.
    assert_eq!(
        LogEntry::decode(&mut Reader::new(&ragged_bytes[..50])),
        Err(WireError::Truncated { at: 0 })
    );
}
