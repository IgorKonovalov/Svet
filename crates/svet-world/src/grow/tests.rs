use std::collections::VecDeque;

use super::*;

const WOOD: MaterialId = 2;
const LEAF: MaterialId = 3;

fn crown() -> Ellipsoid {
    Ellipsoid {
        center: [0, 0, 44],
        radii: [20, 20, 16],
    }
}

fn params() -> GrowSettings {
    GrowSettings {
        root: [0, 0, 0],
        points: 600,
        influence: 14,
        kill: 4,
        step: 2 * FIXED_ONE,
        rounds: 200,
        tropism: [0, 0, 0],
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
    p: GrowSettings,
    tips: Option<TipBlobs>,
) -> (Skeleton, Grown) {
    let mut s = colonize(seed, env, p);
    s.radii(PIPE);
    let g = rasterize(&s, WOOD, tips.map(|t| TipBlobs { seed, ..t }));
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
        center: [0, 0, 0],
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
            GrowSettings {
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
        let mut s = colonize(
            5,
            &disc,
            GrowSettings {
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
    // Plan 0122's shapes: a revolved tier profile, a union of two lobes, a shell, an upward
    // tropism and a scaffold with crown tips.
    let revolved = Revolved {
        base: [0, 0, 14],
        height: 50,
        radii: vec![16, 6, 13, 4, 9, 0],
    };
    let union = Union(vec![
        Box::new(Ellipsoid {
            center: [-8, 0, 44],
            radii: [14, 12, 12],
        }),
        Box::new(Ellipsoid {
            center: [9, 3, 48],
            radii: [12, 12, 10],
        }),
    ]);
    let shell = Shell {
        outer: crown(),
        core: 160,
    };
    let up = GrowSettings {
        tropism: [0, 0, FIXED_ONE / 2],
        ..params()
    };
    let (_, scaffold) = crowned(5);
    let new = [
        grown(5, &revolved, params(), Some(TIPS)).1.prefab.id(),
        grown(5, &union, params(), Some(TIPS)).1.prefab.id(),
        grown(5, &shell, params(), Some(TIPS)).1.prefab.id(),
        grown(5, &crown(), up, Some(TIPS)).1.prefab.id(),
        {
            let (tips, s) = crowned(5);
            rasterize_tips(&s, WOOD, &tips).prefab.id() ^ scaffold.hash()
        },
    ];
    assert_eq!(
        new,
        [
            0xae2b_cf34_d760_1efe,
            0x24a8_e1fc_a0b7_0c8b,
            0xb2b4_22e5_8163_7281,
            0xafdb_2760_86c7_52ef,
            0x7935_414c_1082_1006,
        ]
    );
}

/// Growth ends: at the round cap, reported; with points beyond every node's reach and the
/// trunk inside the bounds, reported; and with every point killed.
#[test]
fn growth_ends() {
    let capped = colonize(
        1,
        &crown(),
        GrowSettings {
            rounds: 3,
            ..params()
        },
    );
    assert_eq!((capped.end, capped.rounds), (GrowEnd::Capped, 3));
    let full = colonize(1, &crown(), params());
    assert!(full.rounds < params().rounds, "{} rounds", full.rounds);
    assert_ne!(full.end, GrowEnd::Capped);
    // A root inside a wide flat disc with a tiny influence radius: no point is in reach.
    let disc = Disc {
        center: [0, 0, 0],
        radius: 60,
        thickness: 1,
    };
    let stuck = colonize(
        1,
        &disc,
        GrowSettings {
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
    let s = colonize(
        2,
        &thin,
        GrowSettings {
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
fn sparse_rasterize_equals_the_dense_one() {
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
            let mut s = colonize(seed, env, params());
            s.radii(PIPE);
            let t = tips.map(|t| TipBlobs { seed, ..t });
            let sparse = rasterize(&s, WOOD, t);
            let dense = rasterize_dense(&s, WOOD, t);
            assert_eq!(sparse, dense, "seed {seed}");
            assert_eq!(sparse.prefab.id(), dense.prefab.id());
        }
    }
    let big = Ellipsoid {
        center: [0, 0, 132],
        radii: [60, 60, 48],
    };
    let three = 3 * FIXED_ONE;
    let mut s = colonize(1, &big, params().scaled(three));
    s.radii(Pipe {
        tip: 3 * FIXED_HALF,
    });
    let t = Some(TIPS.scaled(three));
    let sparse = rasterize(&s, WOOD, t);
    assert_eq!(sparse, rasterize_dense(&s, WOOD, t));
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
        center: [0, 0, 100],
        radii: [70, 50, 40],
    };
    let mut s = colonize(7, &big, params().scaled(5 * FIXED_HALF));
    s.radii(Pipe { tip: FIXED_ONE });
    let g = rasterize(&s, WOOD, Some(TIPS.scaled(2 * FIXED_ONE)));
    assert!(g.prefab.size()[0] > 128, "{:?}", g.prefab.size());
    prefabs.push((g.prefab, g.root));
    for (i, (p, root)) in prefabs.iter().enumerate() {
        // The wide prefab under the far field's rule and the porous one (whose hash reads the
        // tile's place in the cube) alone: its cube build is the slow side.
        let rules: &[MipRule] = if i == 3 {
            &[MipRule::Half, MipRule::Porous]
        } else {
            &[MipRule::AnySolid, MipRule::Half, MipRule::Porous]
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

/// Over every voxel centre of its box, a [`Revolved`] contains a point exactly when a brute
/// force over its radius table agrees: the radius at the centre's height interpolated between
/// the two entries about it, compared squared in integers.
#[test]
fn a_revolved_envelope_is_its_profile() {
    let r = Revolved {
        base: [3, -2, 5],
        height: 37,
        radii: vec![4, 11, 2, 9, 0, 6],
    };
    let (lo, hi) = r.bounds();
    let mut inside = 0;
    for z in lo[2] - 1..=hi[2] + 1 {
        for y in lo[1] - 1..=hi[1] + 1 {
            for x in lo[0] - 1..=hi[0] + 1 {
                let p = center_of([x, y, z]);
                // Brute force in voxel units times 2 (centres sit on half voxels): height
                // dz = z - base, the table read at dz * 5 / 37.
                let dz = i128::from(z - r.base[2]);
                let dx = i128::from(x - r.base[0]);
                let dy = i128::from(y - r.base[1]);
                let want = if !(0..=37).contains(&dz) {
                    false
                } else {
                    let n = dz * 5;
                    let seg = (n / 37).min(4);
                    let rem = n - seg * 37;
                    let r0 = i128::from(r.radii[seg as usize]);
                    let r1 = i128::from(r.radii[seg as usize + 1]);
                    let rad = r0 * (37 - rem) + r1 * rem; // radius times 37
                    (dx * dx + dy * dy) * 37 * 37 <= rad * rad
                };
                assert_eq!(r.contains(p), want, "{x} {y} {z}");
                inside += usize::from(want);
            }
        }
    }
    assert!(inside > 1000, "{inside}");
}

fn center_of(v: [i32; 3]) -> Fixed3 {
    Fixed3(v.map(|c| i64::from(c) * FIXED_ONE + FIXED_HALF))
}

/// A [`Union`] holds a voxel centre exactly when one of its parts does, and its bounds are
/// the parts' together.
#[test]
fn a_union_is_any_of_its_parts() {
    let a = Ellipsoid {
        center: [0, 0, 20],
        radii: [10, 6, 8],
    };
    let b = Ellipsoid {
        center: [9, 4, 26],
        radii: [7, 7, 5],
    };
    let u = Union(vec![Box::new(a), Box::new(b)]);
    assert_eq!(u.bounds(), ([-10, -6, 12], [16, 11, 31]));
    let (lo, hi) = u.bounds();
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let p = center_of([x, y, z]);
                assert_eq!(u.contains(p), a.contains(p) || b.contains(p));
            }
        }
    }
}

/// A [`Shell`] of an ellipsoid with core 128 holds a voxel centre exactly when the ellipsoid
/// does and the ellipsoid of half its radii about the same centre does not.
#[test]
fn a_shell_is_the_envelope_less_its_core() {
    let outer = Ellipsoid {
        center: [2, -3, 40],
        radii: [32, 24, 20],
    };
    let core = Ellipsoid {
        center: outer.center,
        radii: [16, 12, 10],
    };
    let s = Shell { outer, core: 128 };
    let (lo, hi) = s.bounds();
    let mut n = [0usize; 2];
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let p = center_of([x, y, z]);
                let want = outer.contains(p) && !core.contains(p);
                assert_eq!(s.contains(p), want, "{x} {y} {z}");
                n[usize::from(want)] += 1;
            }
        }
    }
    assert!(n[1] > 10_000, "{n:?}");
    assert!(Shell { outer, core: 0 }.contains(center_of(outer.center)));
}

/// The mean vertical component of a skeleton's step directions, in 1/256, over 16 seeds.
fn mean_step_z(tropism: [i64; 3]) -> i64 {
    let mut sum = 0i64;
    let mut n = 0i64;
    for seed in 0..16u64 {
        let s = colonize(
            seed,
            &crown(),
            GrowSettings {
                tropism,
                ..params()
            },
        );
        for node in &s.nodes {
            let Some(p) = node.parent else { continue };
            let d = [0, 1, 2].map(|k| node.pos.0[k] - s.nodes[p as usize].pos.0[k]);
            let l = isqrt(d.iter().map(|v| i128::from(*v).pow(2)).sum::<i128>() as u128) as i64;
            if l > 0 {
                sum += d[2] * FIXED_ONE / l;
                n += 1;
            }
        }
    }
    sum / n
}

/// A downward tropism lowers the steps' mean vertical direction and an upward one raises it.
#[test]
fn tropism_bends_growth() {
    let t = FIXED_ONE / 2;
    let down = mean_step_z([0, 0, -t]);
    let none = mean_step_z([0, 0, 0]);
    let up = mean_step_z([0, 0, t]);
    assert!(down < none && none < up, "{down} {none} {up}");
}

/// After `cap_root(r)` the root's radius is `r`, and every node's is its pipe radius times
/// `r / root`, floored, at least one voxel.
#[test]
fn capped_radii_keep_their_ratios() {
    let mut s = colonize(3, &crown(), params());
    s.radii(PIPE);
    let before: Vec<i64> = s.nodes.iter().map(|n| n.radius).collect();
    let root = before[0];
    let r = root / 3;
    assert!(r > FIXED_ONE, "{root}");
    s.cap_root(r);
    assert_eq!(s.nodes[0].radius, r);
    for (n, b) in s.nodes.iter().zip(&before) {
        let want = (i128::from(*b) * i128::from(r) / i128::from(root)) as i64;
        assert_eq!(n.radius, want.max(FIXED_ONE));
    }
    // A cap over the root's radius leaves the skeleton as it was.
    let mut t = colonize(3, &crown(), params());
    t.radii(PIPE);
    let same = t.clone();
    t.cap_root(root * 2);
    assert_eq!(t, same);
}

/// Crowns of two cluster variants on a scaffold: every cluster's root voxel is a scaffold
/// tip's voxel, every tip's radius is its cluster's root radius, and the prefab is one piece.
#[test]
fn crowns_sit_on_their_tips() {
    for seed in [1u64, 2] {
        let (tips, scaffold) = crowned(seed);
        let Tips::Crowns(c) = &tips else {
            unreachable!()
        };
        let kids = scaffold.children();
        let stamps = c.stamps(&scaffold);
        assert!(stamps.len() > 10, "{}", stamps.len());
        for st in &stamps {
            let (_, root) = c.turned(st.variant, st.turn);
            let tip = voxel_of(scaffold.nodes[st.node as usize].pos);
            assert_eq!([0, 1, 2].map(|k| st.at[k] + root[k]), tip);
            assert_eq!(kids[st.node as usize], 0);
            assert_eq!(scaffold.nodes[st.node as usize].radius, c.radius(st.node));
        }
        let g = rasterize_tips(&scaffold, WOOD, &tips);
        assert!(one_piece(&g.prefab).0, "seed {seed}");
    }
}

/// Two cluster variants (shrub-sized crowns) and a scaffold of step 6 whose tips take their
/// clusters' radii before the pipe model.
fn crowned(seed: u64) -> (Tips, Skeleton) {
    let clusters = (0..2u64)
        .map(|v| {
            let env = Ellipsoid {
                center: [0, 0, 6],
                radii: [7, 7, 5],
            };
            let p = GrowSettings {
                points: 150,
                influence: 6,
                kill: 2,
                step: 3 * FIXED_HALF,
                ..params()
            };
            let mut s = colonize(seed ^ (v << 8), &env, p);
            s.radii(PIPE);
            let radius = s.nodes[0].radius;
            let tips = TipBlobs {
                seed: seed ^ v,
                radii: [3, 3, 2],
                roughness: 48,
                material: LEAF,
            };
            Cluster {
                grown: rasterize(&s, WOOD, Some(tips)),
                radius,
            }
        })
        .collect();
    let tips = Tips::Crowns(Crowns::new(seed, clusters));
    let env = Ellipsoid {
        center: [0, 0, 90],
        radii: [50, 50, 36],
    };
    let p = GrowSettings {
        points: 400,
        influence: 30,
        kill: 10,
        step: 6 * FIXED_ONE,
        ..params()
    };
    let mut s = colonize(seed, &env, p);
    s.radii_by(|i| tips.tip_radius(i, FIXED_HALF));
    (tips, s)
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

    /// Build time per variant (colonize, radii, rasterise; median of 16 seeds, one thread) and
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
            center: [0, 0, 0],
            radius: 30,
            thickness: 1,
        };
        let rows: [(&str, &dyn Envelope, GrowSettings, Option<TipBlobs>); 4] = [
            ("ellipsoid", &crown(), params(), Some(TIPS)),
            ("cone", &cone, params(), Some(TIPS)),
            (
                "capsule",
                &capsule,
                GrowSettings {
                    influence: 8,
                    kill: 2,
                    ..params()
                },
                None,
            ),
            (
                "disc",
                &disc,
                GrowSettings {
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

    /// Plan 0122 Phase 2: build time (median of 4 seeds, one thread) and prefab bytes per
    /// envelope and mode, and a giant-sized scaffold (an ellipsoid crown (132, 132, 96) at z
    /// 336, 1500 points, step 6) carrying crowns of 4 shrub-sized cluster variants, its root
    /// capped at 25 voxels.
    #[test]
    #[ignore = "reading"]
    fn shapes_build_time() {
        let revolved = Revolved {
            base: [0, 0, 14],
            height: 50,
            radii: vec![16, 6, 13, 4, 9, 0],
        };
        let union = Union(vec![
            Box::new(Ellipsoid {
                center: [-8, 0, 44],
                radii: [14, 12, 12],
            }),
            Box::new(Ellipsoid {
                center: [9, 3, 48],
                radii: [12, 12, 10],
            }),
        ]);
        let shell = Shell {
            outer: crown(),
            core: 160,
        };
        let up = GrowSettings {
            tropism: [0, 0, FIXED_ONE / 2],
            ..params()
        };
        let rows: [(&str, &dyn Envelope, GrowSettings); 5] = [
            ("ellipsoid", &crown(), params()),
            ("revolved", &revolved, params()),
            ("union", &union, params()),
            ("shell", &shell, params()),
            ("ellipsoid, tropism up 0.5", &crown(), up),
        ];
        for (name, env, p) in rows {
            let mut us = Vec::new();
            let mut bytes = Vec::new();
            for seed in 0..4 {
                let ((_, g), t) = timed(|| grown(seed, env, p, Some(TIPS)));
                us.push(t);
                bytes.push(g.prefab.bytes());
            }
            us.sort_unstable();
            bytes.sort_unstable();
            println!(
                "{name}: median {} ms (min {}, max {}), bytes median {}",
                ms((us[1] + us[2]) / 2),
                ms(us[0]),
                ms(us[3]),
                (bytes[1] + bytes[2]) / 2
            );
        }
        let mut rows = Vec::new();
        for seed in 0..4u64 {
            let ((g, nodes, clusters, size), t) = timed(|| {
                let clusters: Vec<Cluster> = (0..4u64)
                    .map(|v| {
                        let env = Ellipsoid {
                            center: [0, 0, 7],
                            radii: [8, 8, 6],
                        };
                        let p = GrowSettings {
                            points: 150,
                            influence: 6,
                            kill: 2,
                            step: 3 * FIXED_HALF,
                            ..params()
                        };
                        let mut s = colonize(seed ^ (v << 8), &env, p);
                        s.radii(PIPE);
                        let radius = s.nodes[0].radius;
                        let tips = TipBlobs {
                            seed: seed ^ v,
                            radii: [3, 3, 2],
                            roughness: 48,
                            material: LEAF,
                        };
                        Cluster {
                            grown: rasterize(&s, WOOD, Some(tips)),
                            radius,
                        }
                    })
                    .collect();
                let tips = Tips::Crowns(Crowns::new(seed, clusters));
                let env = Ellipsoid {
                    center: [0, 0, 336],
                    radii: [132, 132, 96],
                };
                let p = GrowSettings {
                    points: 1500,
                    influence: 36,
                    kill: 12,
                    step: 6 * FIXED_ONE,
                    ..params()
                };
                let mut s = colonize(seed, &env, p);
                s.radii_by(|i| tips.tip_radius(i, FIXED_HALF));
                s.cap_root(25 * FIXED_ONE);
                let Tips::Crowns(c) = &tips else {
                    unreachable!()
                };
                let n = c.stamps(&s).len();
                let g = rasterize_tips(&s, WOOD, &tips);
                let size = g.prefab.size();
                (g, s.nodes.len(), n, size)
            });
            rows.push((t, g.prefab.bytes(), nodes, clusters, size));
        }
        rows.sort_unstable_by_key(|r| r.0);
        for (t, bytes, nodes, clusters, size) in &rows {
            println!(
                "giant scaffold with crowns: {} ms, {bytes} B, {nodes} nodes, {clusters} clusters, box {size:?}",
                ms(*t)
            );
        }
    }
}
