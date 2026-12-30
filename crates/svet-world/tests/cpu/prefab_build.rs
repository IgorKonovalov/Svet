//! The seeded shape builders (`prefab::build`): a blob is one solid piece between two
//! ellipsoids, a strand hangs connected and drifts within its bound, a sprinkle has its count
//! at distinct columns, and each builder is a pure function of its arguments.

use std::collections::{BTreeSet, VecDeque};

use svet_world::Prefab;
use svet_world::prefab::build::{blob, sprinkle, strand};

const MAT: u16 = 3;

/// The written voxels of `p`, as local coordinates.
fn written(p: &Prefab) -> BTreeSet<[i32; 3]> {
    let s = p.size().map(|v| v as i32);
    let mut out = BTreeSet::new();
    for z in 0..s[2] {
        for y in 0..s[1] {
            for x in 0..s[0] {
                if let Some(m) = p.get([x, y, z]) {
                    assert_eq!(m, MAT, "a written voxel holds the builder's material");
                    out.insert([x, y, z]);
                }
            }
        }
    }
    out
}

/// Whether `set` is one 6-connected piece.
fn connected(set: &BTreeSet<[i32; 3]>) -> bool {
    let Some(&first) = set.iter().next() else {
        return true;
    };
    let mut seen = BTreeSet::from([first]);
    let mut queue = VecDeque::from([first]);
    while let Some(v) = queue.pop_front() {
        for k in 0..3 {
            for d in [-1, 1] {
                let mut n = v;
                n[k] += d;
                if set.contains(&n) && seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
    }
    seen.len() == set.len()
}

/// Whether offset `p` lies in the ellipsoid of radii `r`: `sum (p_k / r_k)^2 <= 1`, exact.
fn in_ellipsoid(p: [i32; 3], r: [i64; 3]) -> bool {
    let p = p.map(i64::from);
    let lhs = p[0] * p[0] * r[1] * r[1] * r[2] * r[2]
        + p[1] * p[1] * r[0] * r[0] * r[2] * r[2]
        + p[2] * p[2] * r[0] * r[0] * r[1] * r[1];
    lhs <= r[0] * r[0] * r[1] * r[1] * r[2] * r[2]
}

/// Plan 0115 Phase 1 bar 1: for 64 seeds at radii (12, 12, 8) and roughness 64, the blob is
/// 6-connected, every voxel of the ellipsoid of radii (9, 9, 6) is solid, no voxel outside the
/// ellipsoid of radii (15, 15, 10) is, and the count lies within 0.5x and 1.5x of
/// 4/3 pi 12 12 8 = 4826 voxels. The centre is the voxel at `size / 2`.
#[test]
fn a_blob_is_one_solid_piece() {
    let volume = 4826usize;
    for seed in 0..64u64 {
        let p = blob(seed, [12, 12, 8], 64, MAT);
        let center = p.size().map(|s| (s / 2) as i32);
        let solid = written(&p);
        assert!(connected(&solid), "seed {seed}: the blob is in pieces");
        let s = p.size().map(|v| v as i32);
        for z in 0..s[2] {
            for y in 0..s[1] {
                for x in 0..s[0] {
                    let l = [x, y, z];
                    let d = [0, 1, 2].map(|k| l[k] - center[k]);
                    if in_ellipsoid(d, [9, 9, 6]) {
                        assert!(solid.contains(&l), "seed {seed}: {d:?} inside is air");
                    }
                    if !in_ellipsoid(d, [15, 15, 10]) {
                        assert!(!solid.contains(&l), "seed {seed}: {d:?} outside is solid");
                    }
                }
            }
        }
        let n = solid.len();
        assert_eq!(n, p.written_count());
        assert!(
            n * 2 >= volume && n * 2 <= volume * 3,
            "seed {seed}: {n} voxels against an ellipsoid of {volume}"
        );
    }
}

/// Plan 0115 Phase 1 bar 2: for 64 seeds, length 30 and drift 3, the strand has 30 voxels, is
/// 6-connected, no voxel is higher than the one before it (walking down from the top), and its
/// lowest voxel is at least 20 below its top.
#[test]
fn a_strand_hangs_connected() {
    let mut drifted = 0;
    for seed in 0..64u64 {
        let p = strand(seed, 30, 3, MAT);
        let set = written(&p);
        assert_eq!(set.len(), 30, "seed {seed}");
        assert!(connected(&set), "seed {seed}: the strand is in pieces");
        // The top is the one voxel of the highest layer, at (m, m, length - 1).
        let top_z = p.size()[2] as i32 - 1;
        assert_eq!(top_z, 29);
        let m: i32 = (30 - 1) / 3;
        assert_eq!(p.size(), [2 * m as u32 + 1, 2 * m as u32 + 1, 30]);
        let tops: Vec<_> = set.iter().filter(|v| v[2] == top_z).collect();
        assert_eq!(tops, [&[m, m, top_z]], "seed {seed}: the top");
        // Walk the chain from the top: each next voxel is the one unvisited neighbour, and it
        // is never higher than the one before it.
        let mut at = [m, m, top_z];
        let mut seen = BTreeSet::from([at]);
        for _ in 1..30 {
            let next: Vec<[i32; 3]> = [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ]
            .iter()
            .map(|d| [at[0] + d[0], at[1] + d[1], at[2] + d[2]])
            .filter(|n| set.contains(n) && !seen.contains(n))
            .collect();
            assert_eq!(
                next.len(),
                1,
                "seed {seed}: the chain forks or ends at {at:?}"
            );
            let n = next[0];
            assert!(n[2] <= at[2], "seed {seed}: {n:?} rises over {at:?}");
            seen.insert(n);
            at = n;
        }
        let low = set.iter().map(|v| v[2]).min().expect("a voxel");
        assert!(top_z - low >= 20, "seed {seed}: drops only {}", top_z - low);
        if top_z - low < 29 {
            drifted += 1;
        }
    }
    assert!(drifted > 0, "no seed drifts at drift 3");
    // Drift 0 is a plumb line.
    let plumb = written(&strand(9, 12, 0, MAT));
    assert_eq!(plumb, (0..12).map(|z| [0, 0, z]).collect());
}

/// Plan 0115 Phase 1 bar 3: extent (16, 16), count 40, 64 seeds: exactly 40 written voxels at
/// 40 distinct columns, all at `z = 0`.
#[test]
fn a_sprinkle_has_its_count() {
    for seed in 0..64u64 {
        let p = sprinkle(seed, [16, 16], 40, MAT);
        assert_eq!(p.size(), [16, 16, 1]);
        let set = written(&p);
        assert_eq!(set.len(), 40, "seed {seed}");
        assert!(set.iter().all(|v| v[2] == 0), "seed {seed}");
        let columns: BTreeSet<[i32; 2]> = set.iter().map(|v| [v[0], v[1]]).collect();
        assert_eq!(columns.len(), 40, "seed {seed}");
    }
}

/// Plan 0115 Phase 1 bar 4: the builders are pure (equal seeds give equal ids, a different
/// seed another), and the ids of one of each at seed 1 are pinned, so the same bytes come out
/// on both CI arms.
#[test]
fn the_builders_are_pure() {
    let make = |seed: u64| {
        [
            blob(seed, [12, 12, 8], 64, MAT).id(),
            strand(seed, 30, 3, MAT).id(),
            sprinkle(seed, [16, 16], 40, MAT).id(),
        ]
    };
    assert_eq!(make(1), make(1));
    let (a, b) = (make(1), make(2));
    assert!(
        (0..3).all(|k| a[k] != b[k]),
        "seed 2 repeats seed 1: {a:x?} {b:x?}"
    );
    println!("builder ids at seed 1: {a:#018x?}");
    assert_eq!(a, BUILDER_IDS);
}

const BUILDER_IDS: [u64; 3] = [
    0x68cc_e22d_9967_a5dd,
    0x90c7_99a1_2ed7_8f54,
    0x8e14_7561_4e77_c7eb,
];

#[test]
fn decode_dense_enforces_max_decode_bricks_and_wire_rejects_truncated_counts() {
    use svet_world::wire::{Reader, WireError, decode_op_result};

    // 520^3 voxels = 65^3 = 274,625 bricks > MAX_DECODE_BRICKS (262,144).
    let mut dense = Vec::new();
    for s in [520u32, 520, 520] {
        dense.extend_from_slice(&s.to_le_bytes());
    }
    let err = svet_world::Prefab::decode_dense(&mut Reader::new(&dense)).unwrap_err();
    assert_eq!(err, WireError::PrefabSize { at: 0 });

    // Truncated OP_EDIT result claiming u16::MAX counts with 0 payload bytes left.
    let bad_counts = [1u8, 0xFF, 0xFF];
    assert_eq!(
        decode_op_result(&mut Reader::new(&bad_counts)).unwrap_err(),
        WireError::Truncated { at: 0 }
    );

    // Truncated OP_EDIT result with 0 counts, claiming u16::MAX touched chunks with 0 bytes left.
    let bad_extent = [1u8, 0, 0, 0xFF, 0xFF];
    assert_eq!(
        decode_op_result(&mut Reader::new(&bad_extent)).unwrap_err(),
        WireError::Truncated { at: 0 }
    );
}
