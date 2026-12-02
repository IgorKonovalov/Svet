use std::collections::VecDeque;

use super::*;

const WOOD: MaterialId = 2;
const LEAF: MaterialId = 3;

fn crown() -> Ellipsoid {
    Ellipsoid {
        centre: [0, 0, 44],
        radii: [20, 20, 16],
    }
}

fn params() -> GrowParams {
    GrowParams {
        root: [0, 0, 0],
        points: 600,
        influence: 14,
        kill: 4,
        step: 2 * FIXED_ONE,
        rounds: 200,
    }
}

const TIPS: TipBlobs = TipBlobs {
    seed: 9,
    radii: [4, 4, 3],
    roughness: 48,
    material: LEAF,
};

const PIPE: Pipe = Pipe { tip: FIXED_HALF };

fn grown(
    seed: u64,
    env: &dyn Envelope,
    p: GrowParams,
    tips: Option<TipBlobs>,
) -> (Skeleton, Grown) {
    let mut s = colonise(seed, env, p);
    s.radii(PIPE);
    let g = rasterise(&s, WOOD, tips.map(|t| TipBlobs { seed, ..t }));
    (s, g)
}

/// Whether the written voxels of `p` form one 6-connected piece, and how many there are: a
/// flood over a dense grid from the first written voxel.
fn one_piece(p: &Prefab) -> (bool, usize) {
    let s = p.size().map(|v| v as usize);
    let n = s[0] * s[1] * s[2];
    let idx = |v: [usize; 3]| v[0] + s[0] * (v[1] + s[1] * v[2]);
    let mut solid = vec![false; n];
    let mut count = 0;
    let mut first = None;
    for z in 0..s[2] {
        for y in 0..s[1] {
            for x in 0..s[0] {
                if p.get([x, y, z].map(|v| v as i32)).is_some() {
                    solid[idx([x, y, z])] = true;
                    count += 1;
                    first.get_or_insert([x, y, z]);
                }
            }
        }
    }
    let Some(first) = first else {
        return (true, 0);
    };
    let mut seen = vec![false; n];
    seen[idx(first)] = true;
    let mut queue = VecDeque::from([first]);
    let mut reached = 1;
    while let Some(v) = queue.pop_front() {
        for k in 0..3 {
            for up in [false, true] {
                let mut w = v;
                if up {
                    w[k] += 1;
                    if w[k] >= s[k] {
                        continue;
                    }
                } else {
                    if w[k] == 0 {
                        continue;
                    }
                    w[k] -= 1;
                }
                let i = idx(w);
                if solid[i] && !seen[i] {
                    seen[i] = true;
                    reached += 1;
                    queue.push_back(w);
                }
            }
        }
    }
    (reached == count, count)
}

/// For 32 seeds of an ellipsoid crown, the rasterised prefab (wood and tip blobs) is one
/// 6-connected piece and writes its base voxel, wood.
#[test]
fn a_grown_tree_is_one_piece() {
    for seed in 0..32 {
        let (s, g) = grown(seed, &crown(), params(), Some(TIPS));
        assert!(s.nodes.len() > 30, "seed {seed}: {} nodes", s.nodes.len());
        assert_eq!(
            g.prefab.get(g.root),
            Some(WOOD),
            "seed {seed}: the base voxel"
        );
        let (one, n) = one_piece(&g.prefab);
        assert!(one, "seed {seed}: {n} voxels in more than one piece");
    }
}

/// Every skeleton leaf node lies inside a tip blob, and every voxel inside that blob's inner
/// ellipsoid shrunk by 2 voxels is solid.
#[test]
fn every_tip_carries_a_mass() {
    for seed in 0..4 {
        let (s, g) = grown(seed, &crown(), params(), Some(TIPS));
        let kids = s.children();
        let origin = [0, 1, 2].map(|k| g.root[k] - params().root[k]);
        let r = TIPS.radii.map(|v| i64::from(v) - 2);
        let mut tips = 0;
        for (i, n) in s.nodes.iter().enumerate() {
            if kids[i] != 0 || n.parent.is_none() {
                continue;
            }
            tips += 1;
            let c = [0, 1, 2].map(|k| n.pos.0[k].div_euclid(FIXED_ONE) as i32 + origin[k]);
            assert!(
                g.prefab.get(c).is_some(),
                "seed {seed} tip {i}: its node's voxel"
            );
            for z in -r[2]..=r[2] {
                for y in -r[1]..=r[1] {
                    for x in -r[0]..=r[0] {
                        let d = [x, y, z];
                        // sum d_k^2 / r_k^2 <= 1, exact.
                        let lhs: i64 = (0..3)
                            .map(|k| d[k] * d[k] * r[(k + 1) % 3].pow(2) * r[(k + 2) % 3].pow(2))
                            .sum();
                        if lhs > r[0].pow(2) * r[1].pow(2) * r[2].pow(2) {
                            continue;
                        }
                        let v = [0, 1, 2].map(|k| c[k] + d[k] as i32);
                        assert!(
                            g.prefab.get(v).is_some(),
                            "seed {seed} tip {i}: {v:?} empty"
                        );
                    }
                }
            }
        }
        assert!(tips > 5, "seed {seed}: {tips} tips");
    }
}

/// At every branching node the squared radius is the floor of the children's squared radii's
/// sum: `r^2 <= sum < (r + 1)^2` in fixed point, before the one-voxel floor.
#[test]
fn pipe_radii_hold() {
    let (s, _) = grown(3, &crown(), params(), None);
    let kids = s.children();
    let mut sum = vec![0i128; s.nodes.len()];
    for n in &s.nodes {
        if let Some(p) = n.parent {
            sum[p as usize] += i128::from(n.radius).pow(2);
        }
    }
    let mut branching = 0;
    for (i, n) in s.nodes.iter().enumerate() {
        if kids[i] == 0 {
            assert_eq!(n.radius, PIPE.tip);
            continue;
        }
        branching += usize::from(kids[i] > 1);
        let r = i128::from(n.radius);
        assert!(
            r * r <= sum[i] && sum[i] < (r + 1) * (r + 1),
            "node {i}: {r} against {}",
            sum[i]
        );
    }
    assert!(branching > 5, "{branching} branching nodes");
    assert!(s.nodes[0].radius > s.nodes[s.nodes.len() - 1].radius);
}

/// Equal seeds and parameters give equal prefabs; a fixed vector of ids, one per envelope,
/// and a drape skeleton's hash (the cross-platform vector).
#[test]
fn growth_is_pure() {
    let cone = Cone {
        base: [0, 0, 16],
        radius: 14,
        height: 50,
    };
    let disc = Disc {
        centre: [0, 0, 0],
        radius: 30,
        thickness: 1,
    };
    let capsule = Capsule {
        a: [0, 0, 0],
        b: [40, 0, 0],
        radius: 3,
    };
    let (a, ga) = grown(5, &crown(), params(), Some(TIPS));
    let (b, gb) = grown(5, &crown(), params(), Some(TIPS));
    assert_eq!(a, b);
    assert_eq!(ga.prefab.id(), gb.prefab.id());
    let ids = [
        ga.prefab.id(),
        grown(5, &cone, params(), Some(TIPS)).1.prefab.id(),
        grown(
            5,
            &capsule,
            GrowParams {
                influence: 8,
                kill: 2,
                ..params()
            },
            None,
        )
        .1
        .prefab
        .id(),
    ];
    let drape = {
        let mut s = colonise(
            5,
            &disc,
            GrowParams {
                points: 200,
                influence: 10,
                kill: 3,
                ..params()
            },
        );
        s.radii(PIPE);
        s.hash()
    };
    assert_eq!(
        (ids, drape),
        (
            [
                0xda3d_d923_4198_3548,
                0xfc3c_6515_858c_71e7,
                0x252d_f929_f09e_b45c
            ],
            0xb5c3_0598_df79_9c7e
        )
    );
}

/// Growth ends: at the round cap, reported; with points beyond every node's reach and the
/// trunk inside the bounds, reported; and with every point killed.
#[test]
fn growth_ends() {
    let capped = colonise(
        1,
        &crown(),
        GrowParams {
            rounds: 3,
            ..params()
        },
    );
    assert_eq!((capped.end, capped.rounds), (GrowEnd::Capped, 3));
    let full = colonise(1, &crown(), params());
    assert!(full.rounds < params().rounds, "{} rounds", full.rounds);
    assert_ne!(full.end, GrowEnd::Capped);
    // A root inside a wide flat disc with a tiny influence radius: no point is in reach.
    let disc = Disc {
        centre: [0, 0, 0],
        radius: 60,
        thickness: 1,
    };
    let stuck = colonise(
        1,
        &disc,
        GrowParams {
            points: 50,
            influence: 2,
            ..params()
        },
    );
    assert_eq!(stuck.end, GrowEnd::NoPointInReach);
    assert_eq!(stuck.nodes.len(), 1);
    // Two pulls in opposite directions cancel: a node with a zero sum grows nothing, so the
    // loop still ends.
    let thin = Capsule {
        a: [-6, 0, 0],
        b: [6, 0, 0],
        radius: 0,
    };
    let s = colonise(
        2,
        &thin,
        GrowParams {
            points: 400,
            influence: 20,
            kill: 1,
            ..params()
        },
    );
    assert!(s.rounds <= params().rounds);
}

#[test]
fn isqrt_is_the_floor_root() {
    for v in (0u128..5000).chain([u64::MAX as u128, (1 << 100) + 7]) {
        let r = isqrt(v);
        assert!(r * r <= v && (r + 1) * (r + 1) > v, "{v}");
    }
}

/// The sparse build equals the dense one for grown skeletons of every envelope, with and
/// without tips, and scaled up threefold (a box of about 8 M voxels).
#[test]
fn sparse_rasterise_equals_the_dense_one() {
    let cone = Cone {
        base: [0, 0, 16],
        radius: 14,
        height: 50,
    };
    for seed in 0..4u64 {
        for (env, tips) in [
            (&crown() as &dyn Envelope, Some(TIPS)),
            (&cone, Some(TIPS)),
            (&crown(), None),
        ] {
            let mut s = colonise(seed, env, params());
            s.radii(PIPE);
            let t = tips.map(|t| TipBlobs { seed, ..t });
            let sparse = rasterise(&s, WOOD, t);
            let dense = rasterise_dense(&s, WOOD, t);
            assert_eq!(sparse, dense, "seed {seed}");
            assert_eq!(sparse.prefab.id(), dense.prefab.id());
        }
    }
    let big = Ellipsoid {
        centre: [0, 0, 132],
        radii: [60, 60, 48],
    };
    let three = 3 * FIXED_ONE;
    let mut s = colonise(1, &big, params().scaled(three));
    s.radii(Pipe {
        tip: 3 * FIXED_HALF,
    });
    let t = Some(TIPS.scaled(three));
    let sparse = rasterise(&s, WOOD, t);
    assert_eq!(sparse, rasterise_dense(&s, WOOD, t));
    assert!(sparse.prefab.size()[2] > 150, "{:?}", sparse.prefab.size());
}

/// `scaled` multiplies the step, the influence, the kill radius and the tip radii, rounded to
/// the nearest, and keeps the rest.
#[test]
fn scaled_parameters_round_to_the_nearest() {
    let p = params().scaled(FIXED_ONE * 5 / 2);
    assert_eq!((p.influence, p.kill, p.step), (35, 10, 5 * FIXED_ONE));
    assert_eq!((p.points, p.rounds, p.root), (600, 200, [0, 0, 0]));
    let q = params().scaled(FIXED_ONE / 10);
    assert_eq!((q.influence, q.kill), (1, 1));
    assert_eq!(TIPS.scaled(FIXED_ONE * 3 / 2).radii, [6, 6, 5]);
    assert_eq!(params().scaled(FIXED_ONE), params());
}

/// The tiled far build equals the cube build for grown trees under every rule, at anchors on
/// and off the lattice, and for a prefab wider than two tiles.
#[test]
fn tiled_levels_are_the_cube_ones() {
    use crate::mips::MipRule;
    let mut prefabs = Vec::new();
    for seed in 0..3u64 {
        let (_, g) = grown(seed, &crown(), params(), Some(TIPS));
        prefabs.push((g.prefab, g.root));
    }
    let big = Ellipsoid {
        centre: [0, 0, 100],
        radii: [70, 50, 40],
    };
    let mut s = colonise(7, &big, params().scaled(5 * FIXED_HALF));
    s.radii(Pipe { tip: FIXED_ONE });
    let g = rasterise(&s, WOOD, Some(TIPS.scaled(2 * FIXED_ONE)));
    assert!(g.prefab.size()[0] > 128, "{:?}", g.prefab.size());
    prefabs.push((g.prefab, g.root));
    for (i, (p, root)) in prefabs.iter().enumerate() {
        // The wide prefab under the far field's rule alone: its cube build is the slow side.
        let rules: &[MipRule] = if i == 3 {
            &[MipRule::Half]
        } else {
            &[MipRule::AnySolid, MipRule::Half, MipRule::HalfVolume]
        };
        for &rule in rules {
            for shift in [[0, 0, 0], [3, -5, 1]] {
                let a = [0, 1, 2].map(|k| root[k] + shift[k]);
                let tiled = p.levels(a, rule);
                let cube = p.levels_cube(a, rule);
                assert_eq!(tiled, cube, "{rule:?} anchor {a:?}");
            }
        }
    }
}

mod reading {
    //! Run by hand under the perf lock: `cargo nextest run -p svet-world --run-ignored only
    //! -E 'test(=grow::tests::reading::build_time)' --no-capture`.

    use super::*;

    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
        let t = std::time::Instant::now();
        let v = f();
        (v, t.elapsed().as_micros())
    }

    /// Microseconds as milliseconds with two decimals, in integers (no float in this crate).
    fn ms(us: u128) -> String {
        format!("{}.{:02}", us / 1000, us % 1000 / 10)
    }

    /// Build time per variant (colonise, radii, rasterise; median of 16 seeds, one thread) and
    /// prefab bytes, per envelope.
    #[test]
    #[ignore = "reading"]
    fn build_time() {
        let cone = Cone {
            base: [0, 0, 16],
            radius: 14,
            height: 50,
        };
        let capsule = Capsule {
            a: [0, 0, 0],
            b: [40, 0, 0],
            radius: 3,
        };
        let disc = Disc {
            centre: [0, 0, 0],
            radius: 30,
            thickness: 1,
        };
        let rows: [(&str, &dyn Envelope, GrowParams, Option<TipBlobs>); 4] = [
            ("ellipsoid", &crown(), params(), Some(TIPS)),
            ("cone", &cone, params(), Some(TIPS)),
            (
                "capsule",
                &capsule,
                GrowParams {
                    influence: 8,
                    kill: 2,
                    ..params()
                },
                None,
            ),
            (
                "disc",
                &disc,
                GrowParams {
                    points: 200,
                    influence: 10,
                    kill: 3,
                    ..params()
                },
                None,
            ),
        ];
        for (name, env, p, tips) in rows {
            let mut us = Vec::new();
            let mut bytes = Vec::new();
            let mut nodes = Vec::new();
            for seed in 0..16 {
                let ((s, g), t) = timed(|| grown(seed, env, p, tips));
                us.push(t);
                bytes.push(g.prefab.bytes());
                nodes.push(s.nodes.len());
            }
            us.sort_unstable();
            bytes.sort_unstable();
            nodes.sort_unstable();
            println!(
                "{name}: median {} ms (min {}, max {}), nodes median {}, bytes median {} (max {})",
                ms(us[8]),
                ms(us[0]),
                ms(us[15]),
                nodes[8],
                bytes[8],
                bytes[15]
            );
        }
    }
}
