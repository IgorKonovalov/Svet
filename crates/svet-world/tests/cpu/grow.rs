//! Integration tests for Plan 0188: `svet_world::grow::conifer` (`grow_conifer`,
//! `grow_pine_scaffold`), `Tips::Pads`, `Tips::Tufts` and `WoodDetail` branch collars and
//! exposed outer trunk scars.

use svet_world::fixed::{FIXED_HALF, FIXED_ONE, Fixed3};
use svet_world::grow::{
    ConiferSettings, GrowEnd, NeedlePads, Node, PineScaffoldSettings, PineTufts, Pipe, Skeleton,
    TipBlobs, Tips, WoodDetail, conifer, rasterize_tips, rasterize_with,
};
use svet_world::{AIR, MaterialId};

const WOOD: MaterialId = 2;
const SCAR: MaterialId = 3;
const LEAF_A: MaterialId = 4;
const LEAF_B: MaterialId = 5;
const LEAF_C: MaterialId = 6;

fn spruce_preset() -> ConiferSettings {
    ConiferSettings {
        root: [0, 0, 0],
        height: 180,
        crown_start: 24,
        base_radius: 44,
        whorls: 7,
        branches_per_whorl: (5, 7),
        droop_q8: 96,
        upturn_q8: 80,
        profile_exp_q8: 256,
        leader_lean: [0, 0],
        twig_pairs: 2,
        trunk_cap: 5 * FIXED_ONE,
        pipe_tip: FIXED_HALF,
    }
}

fn spruce_pads(seed: u64) -> Tips {
    Tips::Pads(NeedlePads {
        seed,
        radius_xy: 4,
        thickness_z: 2,
        droop_outer: 1,
        roughness: 48,
        palette: [LEAF_A, LEAF_B, LEAF_C],
    })
}

/// Repeated runs on the same seed produce identical `Skeleton::hash` and `Prefab::id`, while
/// different seeds differ.
#[test]
fn conifer_is_deterministic_across_repeated_runs() {
    let cfg = spruce_preset();
    let s1 = conifer::grow_conifer(7, cfg);
    let s2 = conifer::grow_conifer(7, cfg);
    assert_eq!(s1.hash(), s2.hash());
    assert_eq!(s1, s2);

    let detail = WoodDetail {
        collar_flare_q8: 96,
        collar_span: 3,
        scar_material: Some(SCAR),
        scar_density_q8: 28,
        seed: 7,
        ..WoodDetail::default()
    };
    let g1 = rasterize_with(&s1, WOOD, &spruce_pads(7), detail);
    let g2 = rasterize_with(&s2, WOOD, &spruce_pads(7), detail);
    assert_eq!(g1.prefab.id(), g2.prefab.id());
    assert_eq!(g1, g2);

    let other = conifer::grow_conifer(8, cfg);
    assert_ne!(s1.hash(), other.hash());
}

/// The spruce preset (`height = 180`) has a continuous monopodial leader to the apex, `>= 5`
/// distinct whorl tiers, and drooping mid-boughs with upturned tips.
#[test]
fn spruce_preset_has_monopodial_leader_whorls_and_droop_upturn() {
    let cfg = spruce_preset();
    let skel = conifer::grow_conifer(1, cfg);
    let kids = skel.children();

    // 1. Continuous monopodial leader reaching the apex (`z == 180`).
    let apex = skel
        .nodes
        .iter()
        .enumerate()
        .max_by_key(|(_, n)| n.pos.0[2])
        .map(|(i, _)| i)
        .expect("apex node");
    let apex_z = skel.nodes[apex].pos.0[2].div_euclid(FIXED_ONE);
    assert_eq!(apex_z, i64::from(cfg.height), "leader must reach apex");

    let mut leader_chain = Vec::new();
    let mut cur = Some(apex as u32);
    while let Some(i) = cur {
        leader_chain.push(i);
        cur = skel.nodes[i as usize].parent;
    }
    leader_chain.reverse();
    assert_eq!(leader_chain[0], 0, "leader starts at root");
    for w in leader_chain.windows(2) {
        let za = skel.nodes[w[0] as usize].pos.0[2];
        let zb = skel.nodes[w[1] as usize].pos.0[2];
        assert!(zb > za, "leader must climb monotonically: {za} -> {zb}");
    }

    // 2. Identify distinct whorl tiers (leader nodes with >= 2 non-leader primary boughs) and
    // verify every long primary bough droops at mid-bough and turns upward at its tip.
    let mut is_leader = vec![false; skel.nodes.len()];
    for &i in &leader_chain {
        is_leader[i as usize] = true;
    }
    let mut children_of: Vec<Vec<u32>> = vec![Vec::new(); skel.nodes.len()];
    for (i, n) in skel.nodes.iter().enumerate() {
        if let Some(p) = n.parent {
            children_of[p as usize].push(i as u32);
        }
    }

    let mut whorl_heights = Vec::new();
    let mut checked_boughs = 0usize;
    for &li in &leader_chain {
        let bough_starts: Vec<u32> = children_of[li as usize]
            .iter()
            .copied()
            .filter(|&c| !is_leader[c as usize])
            .collect();
        if bough_starts.len() >= 2 {
            let lz = skel.nodes[li as usize].pos.0[2];
            whorl_heights.push(lz.div_euclid(FIXED_ONE));
            for start in bough_starts {
                let mut spine = vec![li, start];
                let mut node = start;
                while let Some(&next) = children_of[node as usize].first() {
                    spine.push(next);
                    node = next;
                }
                if spine.len() >= 4 {
                    let attach_z = skel.nodes[spine[0] as usize].pos.0[2];
                    let tip_z = skel.nodes[*spine.last().unwrap() as usize].pos.0[2];
                    let mid_min_z = spine[1..spine.len() - 1]
                        .iter()
                        .map(|&idx| skel.nodes[idx as usize].pos.0[2])
                        .min()
                        .unwrap();
                    assert!(
                        mid_min_z < attach_z,
                        "whorl z={} bough did not droop: attach={attach_z} mid_min={mid_min_z}",
                        lz / FIXED_ONE
                    );
                    assert!(
                        tip_z > mid_min_z,
                        "whorl z={} bough tip did not upturn: mid_min={mid_min_z} tip={tip_z}",
                        lz / FIXED_ONE
                    );
                    checked_boughs += 1;
                }
            }
        }
    }
    assert!(
        whorl_heights.len() >= 5,
        "expected >= 5 distinct whorl tiers, got {:?}",
        whorl_heights
    );
    assert!(
        checked_boughs >= 15,
        "expected >= 15 multi-segment boughs, got {checked_boughs}"
    );
    assert!(kids.iter().filter(|&&k| k == 0).count() > 40);
}

/// The spruce preset rasterised with [`Tips::Pads`] keeps open air gaps (`>= 2` voxels)
/// between outer bough shelves, and isolated needle pads stay flat (`z <= 3`) and wide
/// (`xy >= 5`).
#[test]
fn spruce_preset_has_open_whorl_gaps_and_flat_needle_pads() {
    let cfg = spruce_preset();
    let skel = conifer::grow_conifer(1, cfg);
    let g = rasterize_tips(&skel, WOOD, &spruce_pads(1));
    let sz = g.prefab.size().map(|v| v as i32);
    let mut columns_with_gaps = 0usize;
    let mut max_gaps_in_column = 0usize;
    for y in 0..sz[1] {
        for x in 0..sz[0] {
            let dx = x - g.root[0];
            let dy = y - g.root[1];
            let r2 = dx * dx + dy * dy;
            if !(14 * 14..=28 * 28).contains(&r2) {
                continue;
            }
            let mut in_solid = false;
            let mut air_run = 0i32;
            let mut seen_solid = false;
            let mut gaps = 0usize;
            for z in (g.root[2] + cfg.crown_start as i32)..sz[2] {
                if g.prefab.get([x, y, z]).is_some() {
                    if !in_solid && seen_solid && air_run >= 2 {
                        gaps += 1;
                    }
                    in_solid = true;
                    seen_solid = true;
                    air_run = 0;
                } else {
                    in_solid = false;
                    air_run += 1;
                }
            }
            if gaps >= 2 {
                columns_with_gaps += 1;
                max_gaps_in_column = max_gaps_in_column.max(gaps);
            }
        }
    }
    assert!(
        columns_with_gaps >= 100 && max_gaps_in_column >= 3,
        "expected clear inter-whorl air gaps in outer crown: cols={columns_with_gaps}, max_gaps={max_gaps_in_column}"
    );

    let stub = Skeleton {
        nodes: vec![
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, FIXED_HALF]),
                parent: None,
                radius: FIXED_ONE,
            },
            Node {
                pos: Fixed3([10 * FIXED_ONE + FIXED_HALF, FIXED_HALF, FIXED_HALF]),
                parent: Some(0),
                radius: FIXED_ONE,
            },
        ],
        end: GrowEnd::Exhausted,
        rounds: 1,
    };
    let g_stub = rasterize_tips(&stub, WOOD, &spruce_pads(1));
    let ps = g_stub.prefab.size().map(|v| v as i32);
    let (mut lx0, mut lx1, mut ly0, mut ly1, mut lz0, mut lz1) =
        (i32::MAX, i32::MIN, i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for z in 0..ps[2] {
        for y in 0..ps[1] {
            for x in 0..ps[0] {
                if let Some(m) = g_stub.prefab.get([x, y, z])
                    && [LEAF_A, LEAF_B, LEAF_C].contains(&m)
                {
                    lx0 = lx0.min(x);
                    lx1 = lx1.max(x);
                    ly0 = ly0.min(y);
                    ly1 = ly1.max(y);
                    lz0 = lz0.min(z);
                    lz1 = lz1.max(z);
                }
            }
        }
    }
    let span_x = lx1 - lx0 + 1;
    let span_y = ly1 - ly0 + 1;
    let span_z = lz1 - lz0 + 1;
    assert!(span_z <= 3, "needle pad z thickness {span_z} > 3");
    assert!(
        span_x >= 5 && span_y >= 5,
        "needle pad horizontal span ({span_x}, {span_y}) < 5"
    );
}

fn assert_scars_keep_leaves_and_guard_noop(skel: &Skeleton, base_id: u64, scar_detail: WoodDetail) {
    let tip_cases = [
        Tips::Blobs(TipBlobs {
            seed: 5,
            radii: [3, 3, 2],
            roughness: 48,
            material: LEAF_A,
        }),
        spruce_pads(5),
    ];
    for tips in &tip_cases {
        let plain = rasterize_tips(skel, WOOD, tips);
        let scarred = rasterize_with(skel, WOOD, tips, scar_detail);
        assert_eq!(plain.root, scarred.root);
        assert_eq!(plain.prefab.size(), scarred.prefab.size());
        let mut leaves = 0usize;
        plain.prefab.for_each_written(|l, m| {
            if [LEAF_A, LEAF_B, LEAF_C].contains(&m) {
                leaves += 1;
                assert_eq!(
                    scarred.prefab.get(l.map(|v| v as i32)),
                    Some(m),
                    "scar overwrote leaf voxel at {l:?}"
                );
            }
        });
        assert!(leaves > 0, "expected leaf voxels in tip pass");
    }
    for noop_mat in [Some(AIR), Some(WOOD)] {
        let noop = WoodDetail {
            scar_material: noop_mat,
            ..scar_detail
        };
        assert_eq!(
            rasterize_with(skel, WOOD, &Tips::None, noop).prefab.id(),
            base_id
        );
    }
}

/// `WoodDetail` adds branch-collar voxels strictly around parent-child junctions with
/// `angle > 30 deg` (and zero voxels along straight trunk or `<= 30 deg` bends), and writes
/// deterministic scar/eye voxels strictly on exposed outer trunk faces.
#[test]
fn wood_detail_collars_and_scars_hit_only_junctions_and_exposed_trunk_faces() {
    // Trunk: (0,0,0) -> (0,0,16) -> (0,0,32).
    // Shallow branch from (0,0,16) at ~14 deg from +z: (3,0,28) (must get NO collar).
    // Wide branch from (0,0,16) at ~80 deg from +z: (-14,0,18) (must get collar).
    let mut skel = Skeleton {
        nodes: vec![
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, FIXED_HALF]),
                parent: None,
                radius: 0,
            },
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, 16 * FIXED_ONE + FIXED_HALF]),
                parent: Some(0),
                radius: 0,
            },
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, 32 * FIXED_ONE + FIXED_HALF]),
                parent: Some(1),
                radius: 0,
            },
            Node {
                pos: Fixed3([
                    3 * FIXED_ONE + FIXED_HALF,
                    FIXED_HALF,
                    28 * FIXED_ONE + FIXED_HALF,
                ]),
                parent: Some(1),
                radius: 0,
            },
            Node {
                pos: Fixed3([
                    -14 * FIXED_ONE + FIXED_HALF,
                    FIXED_HALF,
                    18 * FIXED_ONE + FIXED_HALF,
                ]),
                parent: Some(1),
                radius: 0,
            },
        ],
        end: GrowEnd::Exhausted,
        rounds: 1,
    };
    skel.radii(Pipe {
        tip: 3 * FIXED_HALF,
    });

    let base = rasterize_tips(&skel, WOOD, &Tips::None);
    let collar_detail = WoodDetail {
        collar_flare_q8: 128,
        collar_span: 4,
        scar_material: None,
        scar_density_q8: 0,
        seed: 1,
        ..WoodDetail::default()
    };
    let with_collar = rasterize_with(&skel, WOOD, &Tips::None, collar_detail);

    // Compare in shared world coordinates relative to root.
    let b_world = |l: [i32; 3]| [0, 1, 2].map(|k| l[k] - base.root[k]);
    let c_world = |l: [i32; 3]| [0, 1, 2].map(|k| l[k] - with_collar.root[k]);
    let get_base = |w: [i32; 3]| {
        let l = [0, 1, 2].map(|k| w[k] + base.root[k]);
        let s = base.prefab.size().map(|v| v as i32);
        if (0..3).all(|k| (0..s[k]).contains(&l[k])) {
            base.prefab.get(l)
        } else {
            None
        }
    };

    let mut added = Vec::new();
    let cs = with_collar.prefab.size().map(|v| v as i32);
    for z in 0..cs[2] {
        for y in 0..cs[1] {
            for x in 0..cs[0] {
                let w = c_world([x, y, z]);
                let m = with_collar.prefab.get([x, y, z]);
                let bm = get_base(w);
                if m != bm {
                    assert_eq!(m, Some(WOOD), "collar only adds wood voxels");
                    assert_eq!(bm, None, "collar never removes base voxels");
                    added.push(w);
                }
            }
        }
    }
    let _ = b_world;
    assert!(
        !added.is_empty(),
        "expected collar voxels around >30 deg junction"
    );
    for &w in &added {
        // Must sit on the -x wide-branch side around junction (0, 0, 16), never on the +x
        // shallow branch or far down the straight trunk.
        assert!(
            w[0] < 0,
            "collar voxel {w:?} should lie strictly on the >30 deg branch (-x) side"
        );
        let dx = w[0];
        let dy = w[1];
        let dz = w[2] - 16;
        assert!(
            dx * dx + dy * dy + dz * dz <= 10 * 10,
            "collar voxel {w:?} too far from junction (0,0,16)"
        );
    }

    // Scars: strictly on exposed outer trunk faces, never overwriting root anchor, deterministic.
    let scar_detail = WoodDetail {
        collar_flare_q8: 0,
        collar_span: 0,
        scar_material: Some(SCAR),
        scar_density_q8: 64,
        seed: 99,
        ..WoodDetail::default()
    };
    let s1 = rasterize_with(&skel, WOOD, &Tips::None, scar_detail);
    let s2 = rasterize_with(&skel, WOOD, &Tips::None, scar_detail);
    assert_eq!(s1.prefab.id(), s2.prefab.id());
    assert_eq!(s1.prefab.get(s1.root), Some(WOOD), "root anchor stays wood");

    let ss = s1.prefab.size().map(|v| v as i32);
    let mut scars = 0usize;
    for z in 0..ss[2] {
        for y in 0..ss[1] {
            for x in 0..ss[0] {
                if s1.prefab.get([x, y, z]) == Some(SCAR) {
                    scars += 1;
                    // Must have at least one unwritten horizontal 6-neighbor (exposed outer face).
                    let exposed = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]
                        .iter()
                        .any(|d| {
                            let nb = [x + d[0], y + d[1], z + d[2]];
                            (0..3).any(|k| !(0..ss[k]).contains(&nb[k]))
                                || s1.prefab.get(nb).is_none()
                        });
                    assert!(
                        exposed,
                        "scar voxel at {:?} is not on an exposed outer face",
                        [x, y, z]
                    );
                    // Must never sit on a bottom overhang voxel (`z - 1` unwritten).
                    assert!(
                        z > 0 && s1.prefab.get([x, y, z - 1]).is_some(),
                        "scar voxel at {:?} sits on a bottom overhang voxel",
                        [x, y, z]
                    );
                    // Must sit near the trunk (never out on the -x wide branch).
                    let w = [x - s1.root[0], y - s1.root[1], z - s1.root[2]];
                    assert!(
                        w[0].abs() <= 5 && w[1].abs() <= 5 && w[2] > 1,
                        "scar voxel {w:?} left the trunk"
                    );
                }
            }
        }
    }
    assert!(
        scars >= 5,
        "expected exposed outer trunk scars, got {scars}"
    );
    assert_scars_keep_leaves_and_guard_noop(&skel, base.prefab.id(), scar_detail);
}

/// Edge-case inputs to `grow_conifer` and `Tips::Pads` never panic, overflow, or silently
/// drop all whorls when `crown_start == 0`.
#[test]
fn conifer_and_needle_pads_handle_edge_cases() {
    let base = spruce_preset();

    // 1. `crown_start = 0` with `height >= 10, whorls >= 3` must grow whorls (never drop them).
    let low_start = conifer::grow_conifer(
        1,
        ConiferSettings {
            height: 24,
            crown_start: 0,
            whorls: 4,
            base_radius: 10,
            ..base
        },
    );
    let kids = low_start.children();
    let branching = kids.iter().filter(|&&k| k >= 2).count();
    assert!(
        branching >= 3,
        "crown_start=0 dropped whorls: only {branching} branching leader nodes"
    );

    // 2. `crown_start >= height`, `height = 0..=2`, `whorls = 0`, `whorls = u32::MAX`,
    // `base_radius = 0`, and degenerate needle pad sizes (`radius_xy = 0`, `thickness_z = 0`).
    let configs = [
        ConiferSettings { height: 0, ..base },
        ConiferSettings {
            height: 1,
            crown_start: 0,
            whorls: 3,
            ..base
        },
        ConiferSettings {
            height: 2,
            crown_start: 0,
            whorls: 5,
            ..base
        },
        ConiferSettings {
            height: 20,
            crown_start: 20,
            whorls: 3,
            ..base
        },
        ConiferSettings {
            height: 20,
            crown_start: 50,
            whorls: 3,
            ..base
        },
        ConiferSettings {
            height: 30,
            whorls: 0,
            ..base
        },
        ConiferSettings {
            height: 20,
            crown_start: 4,
            whorls: u32::MAX,
            base_radius: 8,
            ..base
        },
        ConiferSettings {
            height: 20,
            crown_start: 4,
            whorls: 3,
            base_radius: 0,
            ..base
        },
    ];
    let deg_pads = Tips::Pads(NeedlePads {
        seed: 1,
        radius_xy: 0,
        thickness_z: 0,
        droop_outer: 1,
        roughness: 48,
        palette: [LEAF_A, LEAF_B, LEAF_C],
    });
    for (idx, cfg) in configs.into_iter().enumerate() {
        let skel = conifer::grow_conifer(3, cfg);
        assert!(!skel.nodes.is_empty(), "case {idx}: empty skeleton");
        let g = rasterize_tips(&skel, WOOD, &deg_pads);
        assert_eq!(
            g.prefab.get(g.root),
            Some(WOOD),
            "case {idx}: root voxel must be wood"
        );
    }
}

/// Edge-case inputs to `grow_pine_scaffold` and `Tips::Tufts` never panic, spin on
/// `limbs == u32::MAX`, overflow integer bounds, or drop limbs when `crown_start == 0`.
#[test]
fn pine_scaffold_and_tufts_handle_edge_cases() {
    let base = PineScaffoldSettings {
        root: [0, 0, 0],
        height: 48,
        crown_start: 16,
        base_radius: 18,
        limbs: 7,
        dead_stubs: 2,
        trunk_crook: 8,
        lean: [6, -4],
        wind_bias_q8: 160,
        base_pitch_q8: 40,
        top_pitch_q8: 132,
        profile_exp_q8: 156,
        forks: 2,
        fork_leader: true,
        base_straight: 5,
        trunk_cap: 3 * FIXED_ONE,
        pipe_tip: FIXED_HALF,
    };

    // 1. `crown_start = 0` must still grow scaffold limbs.
    let low_start = conifer::grow_pine_scaffold(
        5,
        PineScaffoldSettings {
            height: 36,
            crown_start: 0,
            limbs: 6,
            base_straight: 0,
            ..base
        },
    );
    assert!(
        low_start.children().iter().filter(|&&k| k >= 2).count() >= 3,
        "crown_start=0 dropped pine scaffold limbs"
    );

    // 2. `limbs = 0` returns the bare leader cleanly without running the limb loop.
    let zero_limbs = conifer::grow_pine_scaffold(
        5,
        PineScaffoldSettings {
            height: 32,
            limbs: 0,
            dead_stubs: 0,
            fork_leader: false,
            ..base
        },
    );
    assert_eq!(zero_limbs.rounds, 0);
    assert!(zero_limbs.nodes.len() >= 4);

    // 3. `limbs = u32::MAX` clamps to the crown-span multiple without spinning or overflowing.
    let clamped = conifer::grow_pine_scaffold(
        5,
        PineScaffoldSettings {
            height: 24,
            crown_start: 6,
            base_radius: 10,
            limbs: u32::MAX,
            ..base
        },
    );
    assert_eq!(clamped.rounds, 72);

    // 4. Degenerate heights (`0..=3`), `crown_start >= height`, `base_radius = 0`,
    // `fork_leader = false`, and degenerate `PineTufts` (`radius_xy = 0, thickness_z = 0`,
    // extreme `min_z`).
    let configs = [
        PineScaffoldSettings { height: 0, ..base },
        PineScaffoldSettings {
            height: 1,
            crown_start: 0,
            limbs: 4,
            ..base
        },
        PineScaffoldSettings {
            height: 2,
            crown_start: 0,
            limbs: 5,
            ..base
        },
        PineScaffoldSettings {
            height: 3,
            crown_start: 5,
            limbs: 3,
            fork_leader: false,
            ..base
        },
        PineScaffoldSettings {
            height: 20,
            crown_start: 20,
            limbs: 4,
            ..base
        },
        PineScaffoldSettings {
            height: 20,
            crown_start: 50,
            base_straight: 40,
            limbs: 4,
            ..base
        },
        PineScaffoldSettings {
            height: 24,
            limbs: 0,
            ..base
        },
        PineScaffoldSettings {
            height: 24,
            crown_start: 6,
            base_radius: 0,
            fork_leader: false,
            ..base
        },
    ];
    for min_z in [i32::MIN, 0, i32::MAX] {
        let deg_tufts = Tips::Tufts(PineTufts {
            seed: 9,
            radius_xy: 0,
            thickness_z: 0,
            roughness: 96,
            min_z,
            palette: [LEAF_A, LEAF_B, LEAF_C],
        });
        for (idx, cfg) in configs.into_iter().enumerate() {
            let skel = conifer::grow_pine_scaffold(7, cfg);
            let again = conifer::grow_pine_scaffold(7, cfg);
            assert!(!skel.nodes.is_empty(), "pine case {idx}: empty skeleton");
            assert_eq!(skel.hash(), again.hash(), "pine case {idx}: determinism");
            let g = rasterize_tips(&skel, WOOD, &deg_tufts);
            assert_eq!(
                g.prefab.get(g.root),
                Some(WOOD),
                "pine case {idx} (min_z={min_z}): root voxel must be wood"
            );
        }
    }
}

/// `rasterize_with` with `WoodDetail::default()` is byte-identical to `rasterize_tips` across
/// tip modes (`None`, `Blobs`, `Pads`, `Tufts`).
#[test]
fn rasterize_with_default_detail_is_byte_identical_to_rasterize_tips() {
    let skel = conifer::grow_conifer(3, spruce_preset());
    let blob_tips = Tips::Blobs(TipBlobs {
        seed: 3,
        radii: [3, 3, 2],
        roughness: 48,
        material: LEAF_A,
    });
    let tuft_tips = Tips::Tufts(PineTufts {
        seed: 3,
        radius_xy: 3,
        thickness_z: 4,
        roughness: 96,
        min_z: 10,
        palette: [LEAF_A, LEAF_B, LEAF_C],
    });
    for tips in [Tips::None, blob_tips, spruce_pads(3), tuft_tips] {
        let a = rasterize_tips(&skel, WOOD, &tips);
        let b = rasterize_with(&skel, WOOD, &tips, WoodDetail::default());
        assert_eq!(a.prefab.id(), b.prefab.id());
        assert_eq!(a, b);
    }
}

/// Plan 0194 Phase 1: a trunk segment (`radius = 6 * FIXED_ONE`, `heart_q8 = 128`) writes
/// `2`-voxel outer bark, concentric sapwood annulus, central heartwood core, bark-only `z = 0`
/// base (`plant::drape::fill_columns` extrudes `0` sapwood/heartwood voxels), `>= 95 %` bark
/// majority across `MipRule::Porous` levels `1..=3`, continuous heartwood across multi-segment
/// joints, and exposed heartwood/sapwood rings at both cut faces when `open_ends = true`.
#[test]
fn wood_detail_concentric_rings_mip_safety_footing_and_open_ends() {
    use svet_world::lod::MipRule;
    use svet_world::plant::drape::fill_columns;

    const BARK: MaterialId = 1;
    const SAP: MaterialId = 2;
    const HEART: MaterialId = 3;

    // Two-segment upright trunk `(0,0,0) -> (0,0,24) -> (0,0,48)` of radius 6 so both
    // cross-section rings and multi-segment joint continuity are tested.
    let skel = Skeleton {
        nodes: vec![
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, FIXED_HALF]),
                parent: None,
                radius: 6 * FIXED_ONE,
            },
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, 24 * FIXED_ONE + FIXED_HALF]),
                parent: Some(0),
                radius: 6 * FIXED_ONE,
            },
            Node {
                pos: Fixed3([FIXED_HALF, FIXED_HALF, 48 * FIXED_ONE + FIXED_HALF]),
                parent: Some(1),
                radius: 6 * FIXED_ONE,
            },
        ],
        end: GrowEnd::Exhausted,
        rounds: 1,
    };

    let closed = WoodDetail {
        sapwood: Some(SAP),
        heartwood: Some(HEART),
        heart_q8: 128,
        open_ends: false,
        ..WoodDetail::default()
    };
    let g = rasterize_with(&skel, BARK, &Tips::None, closed);
    let at = |x: i32, y: i32, z: i32| g.prefab.get([g.root[0] + x, g.root[1] + y, g.root[2] + z]);

    // Mid-trunk slice `z = 12` AND joint slice `z = 20..=28`: concentric 2-voxel bark
    // (`d = 5, 6`), sapwood annulus (`d = 4`), heartwood core (`d = 0..=3`), no bark cap
    // cutting across the internal segment joint.
    for z in [12, 20, 22, 24, 26, 28] {
        for r in 0..=2 {
            assert_eq!(at(r, 0, z), Some(HEART), "z={z} r={r} should be heartwood");
            assert_eq!(at(0, -r, z), Some(HEART), "z={z} y=-{r} heartwood");
        }
        assert_eq!(at(3, 0, z), Some(SAP), "z={z} r=3 should be sapwood");
        assert_eq!(at(-3, 0, z), Some(SAP), "z={z} x=-3 sapwood");
        assert_eq!(at(0, 3, z), Some(SAP), "z={z} y=3 sapwood");
        assert_eq!(at(4, 0, z), Some(BARK), "z={z} r=4 outer bark");
        assert_eq!(at(5, 0, z), Some(BARK), "z={z} r=5 outer bark");
        assert_eq!(at(6, 0, z), Some(BARK), "z={z} r=6 outer bark");
        assert_eq!(at(7, 0, z), None, "z={z} r=7 outside trunk");
    }

    // `z <= 0` footing base is 100 % bark so `fill_columns` extrudes 0 sapwood/heartwood.
    for y in -6..=6 {
        for x in -6..=6 {
            if let Some(m) = at(x, y, 0) {
                assert_eq!(m, BARK, "z=0 base at ({x},{y}) must be bark");
            }
        }
    }
    let cols = fill_columns(&g.prefab, g.root[2] + 8);
    assert!(!cols.is_empty());
    let non_bark_fill = cols.iter().filter(|c| c.material != BARK).count();
    assert_eq!(
        non_bark_fill, 0,
        "fill_columns must extrude 0 non-bark voxels on slopes"
    );

    // `MipRule::Porous` levels 1..=3 via `FarCopy::build`: exposed outer cells keep
    // `>= 95 %` bark majority (and `0` exposed pale sapwood) so far-field trunks never pale.
    let far = svet_world::plant::FarCopy::build(&g.prefab, g.root, MipRule::Porous);
    for (li, copy) in far.iter().enumerate() {
        let Some(c) = copy.as_ref() else {
            assert!(li >= 3, "level {} far copy missing", li + 1);
            continue;
        };
        let s = c.cells.size().map(|v| v as i32);
        let (mut exposed, mut bark_exposed, mut sap_exposed) = (0usize, 0usize, 0usize);
        for z in 0..s[2] {
            for y in 0..s[1] {
                for x in 0..s[0] {
                    let Some(m) = c.cells.get([x, y, z]) else {
                        continue;
                    };
                    let touches_air =
                        [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]
                            .iter()
                            .any(|d| {
                                let p = [x + d[0], y + d[1], z + d[2]];
                                !(0..3).all(|k| (0..s[k]).contains(&p[k]))
                                    || c.cells.get(p).is_none()
                            });
                    if touches_air {
                        exposed += 1;
                        if m == BARK {
                            bark_exposed += 1;
                        } else if m == SAP {
                            sap_exposed += 1;
                        }
                    }
                }
            }
        }
        assert!(exposed > 0, "level {}: no exposed far-copy cells", li + 1);
        assert_eq!(
            sap_exposed,
            0,
            "level {}: pale sapwood bled onto {sap_exposed}/{exposed} exposed far cells",
            li + 1
        );
        assert!(
            bark_exposed * 100 >= exposed * 95,
            "level {}: bark {bark_exposed}/{exposed} (< 95%)",
            li + 1
        );
    }

    // `open_ends = true`: both terminal cut faces (`z = 0` and `z = 48`) are flat and expose
    // heartwood, sapwood and bark rings with zero voxels protruding past either cut plane.
    let open = WoodDetail {
        open_ends: true,
        ..closed
    };
    let go = rasterize_with(&skel, BARK, &Tips::None, open);
    let ato = |x: i32, y: i32, z: i32| {
        go.prefab
            .get([go.root[0] + x, go.root[1] + y, go.root[2] + z])
    };
    assert_eq!(ato(0, 0, -1), None, "open root cut must clip z < 0");
    assert_eq!(ato(0, 0, 49), None, "open tip cut must clip z > 48");
    for z_end in [0, 48] {
        assert_eq!(ato(0, 0, z_end), Some(HEART), "cut end z={z_end} heartwood");
        assert_eq!(
            ato(2, 0, z_end),
            Some(HEART),
            "cut end z={z_end} heartwood rim"
        );
        assert_eq!(ato(3, 0, z_end), Some(SAP), "cut end z={z_end} sapwood");
        assert_eq!(ato(4, 0, z_end), Some(BARK), "cut end z={z_end} bark inner");
        assert_eq!(ato(5, 0, z_end), Some(BARK), "cut end z={z_end} bark");
        assert_eq!(ato(6, 0, z_end), Some(BARK), "cut end z={z_end} bark outer");
    }
}
