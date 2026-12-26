//! Plan 0083 Phase 4: a `.vox` scene for the world. Hidden layers and nodes, reflected frames,
//! and the whole scale.

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_assets::vox::*;
use svet_assets::*;
use svet_world::{
    AIR, ChunkExtent, Material, MaterialTable, Rot, UniformSource, VoxelCoord, World,
};

fn trn(child: u32, translation: [i32; 3]) -> Node {
    Node::Transform {
        child,
        translation,
        rot: Rot::IDENTITY,
    }
}

fn shp(model: u32) -> Node {
    Node::Shape {
        models: vec![model],
    }
}

/// One voxel of index 1 per model.
fn dot() -> VoxModel {
    VoxModel {
        size: [1, 1, 1],
        voxels: vec![[0, 0, 0, 1]],
    }
}

/// Every palette index to material 1, index 0 to "leave alone".
fn map() -> VoxMap {
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    for i in 1..=255 {
        m.set(i, Slot::Material(1));
    }
    m
}

/// Done-when 1: a model on a hidden layer and one under a `_hidden 1` transform are not
/// placed; with the flags off both are. The file goes through `encode` and `parse` first.
#[test]
fn hidden_layers_and_nodes_are_not_placed() {
    let mut nodes = BTreeMap::new();
    nodes.insert(0, trn(1, [0; 3]));
    nodes.insert(
        1,
        Node::Group {
            children: vec![2, 4, 6],
        },
    );
    nodes.insert(2, trn(3, [10, 0, 0]));
    nodes.insert(3, shp(0));
    nodes.insert(4, trn(5, [20, 0, 0]));
    nodes.insert(5, shp(1));
    nodes.insert(6, trn(7, [30, 0, 0]));
    nodes.insert(7, shp(2));
    let mut file = VoxFile {
        models: vec![dot(), dot(), dot()],
        nodes,
        ..VoxFile::default()
    };
    file.node_layers.insert(2, 3);
    file.layers.insert(
        3,
        VoxLayer {
            name: "scaffold".into(),
            hidden: true,
        },
    );
    file.layers.insert(0, VoxLayer::default());
    file.hidden.insert(4);
    let file = VoxFile::parse(&encode(&file)).expect("parses");
    assert_eq!(file.layer_of(2), 3);
    assert_eq!(file.layer_of(6), 0);
    assert!(file.hidden.contains(&4));
    assert!(file.layers[&3].hidden);
    assert_eq!(VoxFile::parse(&encode(&file)).unwrap(), file);

    let shown = VoxScene::load(&file, &map(), SceneOptions::default()).unwrap();
    let corners: Vec<[i32; 3]> = shown.placements.iter().map(|p| p.1.0).collect();
    assert_eq!(corners, [[30, 0, 0]], "only the visible model");
    assert_eq!(shown.layers, [("layer 0".to_owned(), vec![0])]);
    let all = VoxScene::load(
        &file,
        &map(),
        SceneOptions {
            honor_hidden: false,
            ..SceneOptions::default()
        },
    )
    .unwrap();
    let corners: Vec<[i32; 3]> = all.placements.iter().map(|p| p.1.0).collect();
    assert_eq!(corners, [[10, 0, 0], [20, 0, 0], [30, 0, 0]]);
    assert_eq!(
        all.layers,
        [
            ("layer 0".to_owned(), vec![1, 2]),
            ("scaffold".to_owned(), vec![0])
        ]
    );
    assert_eq!(all.bounds, ([10, 0, 0], [30, 0, 0]));

    // Nested: a transform on a hidden layer under one on a shown layer hides its subtree too;
    // the placement's layer stays the outermost's.
    let mut nodes = BTreeMap::new();
    nodes.insert(0, trn(1, [0; 3]));
    nodes.insert(1, Node::Group { children: vec![2] });
    nodes.insert(2, trn(3, [0; 3]));
    nodes.insert(
        3,
        Node::Group {
            children: vec![4, 6],
        },
    );
    nodes.insert(4, trn(5, [10, 0, 0]));
    nodes.insert(5, shp(0));
    nodes.insert(6, trn(7, [20, 0, 0]));
    nodes.insert(7, shp(1));
    let mut file = VoxFile {
        models: vec![dot(), dot()],
        nodes,
        ..VoxFile::default()
    };
    file.node_layers.insert(2, 0);
    file.node_layers.insert(4, 3);
    file.layers.insert(0, VoxLayer::default());
    file.layers.insert(
        3,
        VoxLayer {
            name: "scaffold".into(),
            hidden: true,
        },
    );
    let file = VoxFile::parse(&encode(&file)).expect("parses");
    assert_eq!(file.layer_of(4), 3);
    let shown = VoxScene::load(&file, &map(), SceneOptions::default()).unwrap();
    let corners: Vec<[i32; 3]> = shown.placements.iter().map(|p| p.1.0).collect();
    assert_eq!(
        corners,
        [[20, 0, 0]],
        "the inner hidden layer hides its model"
    );
    assert_eq!(shown.layers, [("layer 0".to_owned(), vec![0])]);
    let all = VoxScene::load(
        &file,
        &map(),
        SceneOptions {
            honor_hidden: false,
            ..SceneOptions::default()
        },
    )
    .unwrap();
    let corners: Vec<[i32; 3]> = all.placements.iter().map(|p| p.1.0).collect();
    assert_eq!(corners, [[10, 0, 0], [20, 0, 0]]);
    assert_eq!(all.layers, [("layer 0".to_owned(), vec![0, 1])]);
}

/// The L: four voxels of index 1 at x 0..3 on y 0, and x 0 on y 1, z 0 and 1 at x 0 (an
/// L with a post, so no reflection maps it onto itself), size 3 x 2 x 2.
fn ell() -> VoxModel {
    VoxModel {
        size: [3, 2, 2],
        voxels: vec![
            [0, 0, 0, 1],
            [1, 0, 0, 1],
            [2, 0, 0, 1],
            [0, 1, 0, 2],
            [0, 0, 1, 3],
        ],
    }
}

/// Done-when 2: an `_r` byte with determinant -1 over the L yields a placement whose `Rot` has
/// determinant +1 and whose voxels, stamped, land where the reflection puts them, voxel by
/// voxel against a hand-mirrored copy; `VoxFile::try_placements` refuses the file, `VoxScene`
/// does not.
#[test]
fn a_reflected_frame_loads_as_a_mirrored_model() {
    let mut table = MaterialTable::new();
    for n in ["a", "b", "c"] {
        table.push(Material::named(n));
    }
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    for i in 1..=3 {
        m.set(i, Slot::Material(u16::from(i)));
    }
    // x mirrored; x and y swapped; y and z swapped with x and the new z negated.
    for byte in [4 | 16, 1, (1 << 6) | (1 << 4) | 8] {
        assert!(decode_rotation(byte).is_err(), "{byte} is a reflection");
        let t = [40, 50, 60];
        let mut nodes = BTreeMap::new();
        nodes.insert(0, trn(1, [0; 3]));
        nodes.insert(1, Node::Group { children: vec![2] });
        nodes.insert(2, trn(3, t));
        nodes.insert(3, shp(0));
        let mut file = VoxFile {
            models: vec![ell()],
            nodes,
            ..VoxFile::default()
        };
        let (proper, mirrored) = decode_frame(byte).unwrap();
        assert!(mirrored);
        if let Some(Node::Transform { rot, .. }) = file.nodes.get_mut(&2) {
            *rot = proper;
        }
        file.reflected.insert(2, byte);
        let file = VoxFile::parse(&encode(&file)).expect("a reflected frame parses");
        assert_eq!(file.reflected.get(&2), Some(&byte));
        assert_eq!(file.try_placements(), Err(VoxError::Rotation(byte)));

        let scene = VoxScene::load(&file, &m, SceneOptions::default()).unwrap();
        assert_eq!(scene.placements.len(), 1);
        let (_, origin, rot) = scene.placements[0];
        assert_eq!(rot.determinant(), 1);

        // The hand-mirrored copy: row k of the byte reads source axis a, from the far side
        // when negative; the box's minimum corner is the translation less half the turned size.
        let axis = [
            byte & 3,
            (byte >> 2) & 3,
            3 - (byte & 3) - ((byte >> 2) & 3),
        ]
        .map(usize::from);
        let neg = [byte >> 4 & 1 != 0, byte >> 5 & 1 != 0, byte >> 6 & 1 != 0];
        let size = ell().size;
        let turned = axis.map(|a| size[a]);
        let corner = [0, 1, 2].map(|k| t[k] - (turned[k] / 2) as i32);
        assert_eq!(origin.0, corner, "byte {byte}");
        let world = || {
            World::generate(
                ChunkExtent::new([0, 0, 0], [2, 2, 2]),
                &UniformSource(AIR),
                &table,
            )
            .into_writer()
            .0
        };
        let mut want = world();
        for &[x, y, z, i] in &ell().voxels {
            let l = [x, y, z].map(u32::from);
            let d = [0, 1, 2].map(|k| {
                let a = axis[k];
                let c = if neg[k] { size[a] - 1 - l[a] } else { l[a] };
                corner[k] + c as i32
            });
            let p = svet_world::Prefab::new([1, 1, 1], vec![u16::from(i)], None);
            want.stamp(&p, VoxelCoord(d), Rot::IDENTITY).unwrap();
        }
        let mut got = world();
        for (p, o, r) in scene.placed_at([0; 3], 0) {
            got.stamp(&p, o, r).unwrap();
        }
        assert_eq!(
            got.world().voxel_hash(),
            want.world().voxel_hash(),
            "byte {byte}"
        );
        for z in 0..6 {
            for y in 0..6 {
                for x in 0..6 {
                    let v = VoxelCoord([corner[0] - 1 + x, corner[1] - 1 + y, corner[2] - 1 + z]);
                    assert_eq!(
                        got.world().material_at(v),
                        want.world().material_at(v),
                        "{v:?}"
                    );
                }
            }
        }
    }
}

/// Done-when 3: a 2 x 1 x 1 model at scale 3 is a 6 x 3 x 3 prefab of 54 written voxels; scale
/// 5 is refused naming the range.
#[test]
fn scale_repeats_voxels() {
    let file = VoxFile {
        models: vec![VoxModel {
            size: [2, 1, 1],
            voxels: vec![[0, 0, 0, 1], [1, 0, 0, 2]],
        }],
        ..VoxFile::default()
    };
    let scaled = |k| {
        VoxScene::load(
            &file,
            &map(),
            SceneOptions {
                scale: k,
                ..SceneOptions::default()
            },
        )
    };
    let s = scaled(3).unwrap();
    let p = &s.prefabs[0];
    assert_eq!(p.size(), [6, 3, 3]);
    assert_eq!(p.written_count(), 54);
    assert_eq!(s.size(), [6, 3, 3]);
    let e = scaled(5).unwrap_err();
    assert_eq!(e, SceneError::Scale(5));
    assert!(e.to_string().contains("1..=4"), "{e}");
    assert_eq!(scaled(0).unwrap_err(), SceneError::Scale(0));
}

/// The fly-through's chapel, every palette index its own material (index 0 left alone).
fn chapel() -> VoxScene {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/flythrough/assets/structures/chapel/chapel.vox"
    );
    let bytes = std::fs::read(p).expect("the fly-through's chapel.vox reads");
    let file = VoxFile::parse(&bytes).expect("chapel.vox parses");
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    for i in 1..=255u8 {
        m.set(i, Slot::Material(u16::from(i)));
    }
    VoxScene::load(&file, &m, SceneOptions::default()).expect("the chapel loads")
}

/// Plan 0083 Phase 6 done-when 3: the chapel turned one quarter turn has every placement's
/// origin and rotation where a turn by hand about the box's minimum corner puts them, its box
/// with x and y swapped, and stamps the unturned chapel's voxels turned; four quarter turns
/// are none.
#[test]
fn a_quarter_turn_turns_the_scene() {
    let scene = chapel();
    let (lo, _) = scene.bounds;
    let by = lo.map(|v| -v);
    let size = scene.size().map(|v| v as i32);
    // By hand: (x, y, z) about the corner goes to (-y, x, z), moved back by the box's y.
    let turned = scene.placed_at(by, 1);
    let plain = scene.placed_at(by, 0);
    assert_eq!(turned.len(), plain.len());
    for ((p, o, r), (q, to, tr)) in plain.iter().zip(&turned) {
        assert!(Arc::ptr_eq(p, q));
        let s = r.apply_size(p.size()).map(|v| v as i32);
        let (a, b) = (o.0, [0, 1, 2].map(|k| o.0[k] + s[k] - 1));
        assert_eq!(to.0, [size[1] - 1 - b[1], a[0], a[2]], "{o:?} {r:?}");
        assert_eq!(*tr, r.then(Rot::Z90));
    }
    let (tlo, thi) = scene.turned_bounds(1);
    assert_eq!(tlo, lo);
    assert_eq!(
        [0, 1, 2].map(|k| thi[k] - tlo[k] + 1),
        [size[1], size[0], size[2]]
    );
    assert_eq!(scene.turned_bounds(2), scene.bounds);

    let world = || {
        World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &UniformSource(AIR),
            &MaterialTable::new(),
        )
        .into_writer()
        .0
    };
    let (mut a, mut b) = (world(), world());
    for (p, o, r) in &plain {
        a.stamp(p, *o, *r).unwrap();
    }
    for (p, o, r) in &turned {
        b.stamp(p, *o, *r).unwrap();
    }
    let mut solid = 0;
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let want = a.world().material_at(VoxelCoord([x, y, z]));
                let got = b.world().material_at(VoxelCoord([size[1] - 1 - y, x, z]));
                assert_eq!(got, want, "({x}, {y}, {z})");
                solid += usize::from(want != Some(AIR));
            }
        }
    }
    assert!(solid > 0);
    // Four quarter turns, each of the last one's placements, come back to none.
    let key = |v: &[(Arc<svet_world::Prefab>, VoxelCoord, Rot)]| -> Vec<_> {
        v.iter().map(|(p, o, r)| (p.id(), *o, *r)).collect()
    };
    let mut at = plain.clone();
    let mut bounds = ([0; 3], [0, 1, 2].map(|k| size[k] - 1));
    for _ in 0..4 {
        let s = VoxScene {
            prefabs: at.iter().map(|(p, _, _)| p.clone()).collect(),
            placements: at
                .iter()
                .enumerate()
                .map(|(i, (_, o, r))| (i, *o, *r))
                .collect(),
            layers: Vec::new(),
            stages: Vec::new(),
            bounds,
        };
        at = s.placed_at([0; 3], 1);
        bounds = s.turned_bounds(1);
    }
    assert_eq!(key(&at), key(&plain));
    assert_eq!(key(&scene.placed_at(by, 4)), key(&plain));
}

/// Plan 0148 Phase 2: `VoxScene::load` on a `SIZE [256, 256, 256]` + `XYZI(0)` model at
/// `scale = 4` builds sparsely with tiny RAM (< 1 MiB) and refuses non-skip `Slot::Air`
/// above `MAX_TOTAL_VOXELS` without dense allocation.
#[test]
fn sparse_empty_256_model_at_scale_4_enforces_budget() {
    let empty_big = VoxFile {
        models: vec![VoxModel {
            size: [256, 256, 256],
            voxels: Vec::new(),
        }],
        ..VoxFile::default()
    };
    let opts = SceneOptions {
        scale: 4,
        honor_hidden: true,
    };

    // With `Slot::Skip` for empty cells: 0 non-skip voxels, returns empty prefab using < 1 KiB.
    let scene = VoxScene::load(&empty_big, &map(), opts).expect("all-skip empty model loads");
    assert_eq!(scene.prefabs.len(), 1);
    assert_eq!(scene.prefabs[0].written_count(), 0);
    assert!(
        scene.prefabs[0].bytes() < 1024,
        "bytes={}",
        scene.prefabs[0].bytes()
    );

    // With `Slot::Air` for empty cells: 1024^3 > MAX_TOTAL_VOXELS, refused immediately.
    let air_map = VoxMap::new();
    let err = VoxScene::load(&empty_big, &air_map, opts).unwrap_err();
    assert!(
        matches!(err, SceneError::Vox(VoxError::Malformed { .. })),
        "{err:?}"
    );
}

/// Plan 0148 Phase 2: `VoxScene::load` refuses `i64` placement translations or scene spans
/// overflowing `i32`, and `placed_at` / `turned_bounds` use `i64` arithmetic.
#[test]
fn scene_refuses_translations_overflowing_i32() {
    let mut nodes = BTreeMap::new();
    nodes.insert(0, trn(1, [i32::MAX / 2, 0, 0]));
    nodes.insert(1, Node::Group { children: vec![2] });
    nodes.insert(2, trn(3, [i32::MAX / 2, 0, 0]));
    nodes.insert(3, shp(0));
    let file = VoxFile {
        models: vec![dot()],
        nodes,
        ..VoxFile::default()
    };
    // Composed translation is i32::MAX - 1; at scale 4 that overflows i32.
    let err = VoxScene::load(
        &file,
        &map(),
        SceneOptions {
            scale: 4,
            honor_hidden: true,
        },
    )
    .unwrap_err();
    assert!(
        matches!(err, SceneError::Vox(VoxError::Malformed { .. })),
        "{err:?}"
    );

    // Two placements at opposite extremes whose span `hi - lo` exceeds `i32::MAX` are refused.
    let mut wide_nodes = BTreeMap::new();
    wide_nodes.insert(0, trn(1, [0; 3]));
    wide_nodes.insert(
        1,
        Node::Group {
            children: vec![2, 4],
        },
    );
    wide_nodes.insert(2, trn(3, [-(1 << 30) - 10, 0, 0]));
    wide_nodes.insert(3, shp(0));
    wide_nodes.insert(4, trn(5, [(1 << 30) + 10, 0, 0]));
    wide_nodes.insert(5, shp(0));
    let wide = VoxFile {
        models: vec![dot()],
        nodes: wide_nodes,
        ..VoxFile::default()
    };
    let err = VoxScene::load(&wide, &map(), SceneOptions::default()).unwrap_err();
    assert!(
        matches!(err, SceneError::Vox(VoxError::Malformed { .. })),
        "{err:?}"
    );
}

/// Plan 0084 Phase 2: `VoxScene::stages` orders visible `LAYR` layers in ascending layer-id
/// order (skipping hidden layers), falls back to numerically ordered `stage <n>` groups when
/// only one layer is used, and falls back to a single stage when neither is present.
#[test]
fn vox_scene_extracts_stages_from_layers_stage_groups_or_single_fallback() {
    // 1. Multiple visible LAYR layers + a hidden layer in between.
    let mut nodes = BTreeMap::new();
    nodes.insert(0, trn(1, [0; 3]));
    nodes.insert(
        1,
        Node::Group {
            children: vec![2, 4, 6, 8],
        },
    );
    nodes.insert(2, trn(3, [0, 0, 0]));
    nodes.insert(3, shp(0));
    nodes.insert(4, trn(5, [10, 0, 0]));
    nodes.insert(5, shp(1));
    nodes.insert(6, trn(7, [20, 0, 0]));
    nodes.insert(7, shp(2));
    nodes.insert(8, trn(9, [30, 0, 0]));
    nodes.insert(9, shp(3));
    let mut file = VoxFile {
        models: vec![dot(), dot(), dot(), dot()],
        nodes,
        ..VoxFile::default()
    };
    file.node_layers.insert(2, 0);
    file.node_layers.insert(4, 2);
    file.node_layers.insert(6, 1); // hidden scaffold
    file.node_layers.insert(8, 3);
    file.layers.insert(
        0,
        VoxLayer {
            name: "foundation".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        1,
        VoxLayer {
            name: "scaffold".into(),
            hidden: true,
        },
    );
    file.layers.insert(
        2,
        VoxLayer {
            name: "walls".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        3,
        VoxLayer {
            name: "roof".into(),
            hidden: false,
        },
    );
    let file = VoxFile::parse(&encode(&file)).expect("round-trips");
    let scene = VoxScene::load(&file, &map(), SceneOptions::default()).unwrap();
    assert_eq!(
        scene.stages,
        vec![
            Stage {
                name: "foundation".into(),
                placements: vec![0],
            },
            Stage {
                name: "walls".into(),
                placements: vec![1],
            },
            Stage {
                name: "roof".into(),
                placements: vec![2],
            },
        ]
    );
    // `stage_placed_at` across all stages reproduces `placed_at` at every quarter turn.
    for q in 0..4u8 {
        let all = scene.placed_at([5, -3, 7], q);
        let staged: Vec<_> = (0..scene.stages.len())
            .flat_map(|s| scene.stage_placed_at(s, [5, -3, 7], q))
            .collect();
        let key = |v: &[(Arc<svet_world::Prefab>, VoxelCoord, Rot)]| -> Vec<_> {
            v.iter().map(|(p, o, r)| (p.id(), *o, *r)).collect()
        };
        assert_eq!(key(&staged), key(&all), "quarters={q}");
    }

    // 2. Single layer with `stage <n>` groups orders numerically (`2` before `10`).
    let mut gnodes = BTreeMap::new();
    gnodes.insert(0, trn(1, [0; 3]));
    gnodes.insert(
        1,
        Node::Group {
            children: vec![2, 5, 8],
        },
    );
    gnodes.insert(2, trn(3, [10, 0, 0]));
    gnodes.insert(3, Node::Group { children: vec![4] });
    gnodes.insert(4, shp(0));
    gnodes.insert(5, trn(6, [20, 0, 0]));
    gnodes.insert(6, Node::Group { children: vec![7] });
    gnodes.insert(7, shp(1));
    gnodes.insert(8, trn(9, [30, 0, 0]));
    gnodes.insert(9, Node::Group { children: vec![10] });
    gnodes.insert(10, shp(2));
    let mut gfile = VoxFile {
        models: vec![dot(), dot(), dot()],
        nodes: gnodes,
        ..VoxFile::default()
    };
    gfile.names.insert(2, "stage 10 spire".into());
    gfile.names.insert(5, "Stage 0 base".into());
    gfile.names.insert(8, "stage 2 walls".into());
    let gfile = VoxFile::parse(&encode(&gfile)).expect("round-trips");
    let gscene = VoxScene::load(&gfile, &map(), SceneOptions::default()).unwrap();
    assert_eq!(
        gscene.stages,
        vec![
            Stage {
                name: "Stage 0 base".into(),
                placements: vec![1],
            },
            Stage {
                name: "stage 2 walls".into(),
                placements: vec![2],
            },
            Stage {
                name: "stage 10 spire".into(),
                placements: vec![0],
            },
        ]
    );

    // 3. Single-stage fallback when there is no scene graph (no LAYR, no stage groups).
    let flat = VoxFile {
        models: vec![dot(), dot()],
        ..VoxFile::default()
    };
    let fscene = VoxScene::load(&flat, &map(), SceneOptions::default()).unwrap();
    assert_eq!(
        fscene.stages,
        vec![Stage {
            name: "stage 0".into(),
            placements: vec![0, 1],
        }]
    );
}

/// Plan 0084 pre-close audit: when a scene has multiple visible `LAYR` layers alongside
/// unlayered placements (`layer_id == -1`), `VoxScene::stages` appends an `"other"` stage so
/// `stages` always partitions `0..placements.len()`.
#[test]
fn vox_scene_appends_other_stage_for_unlayered_placements_beside_multiple_layers() {
    let mut nodes = BTreeMap::new();
    nodes.insert(0, trn(1, [0; 3]));
    nodes.insert(
        1,
        Node::Group {
            children: vec![2, 4, 6],
        },
    );
    nodes.insert(2, trn(3, [0, 0, 0]));
    nodes.insert(3, shp(0));
    nodes.insert(4, trn(5, [10, 0, 0]));
    nodes.insert(5, shp(1));
    nodes.insert(6, trn(7, [20, 0, 0]));
    nodes.insert(7, shp(2));
    let mut file = VoxFile {
        models: vec![dot(), dot(), dot()],
        nodes,
        ..VoxFile::default()
    };
    file.node_layers.insert(2, 0);
    file.node_layers.insert(4, -1); // explicitly unlayered
    file.node_layers.insert(6, 2);
    file.layers.insert(
        0,
        VoxLayer {
            name: "base".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        2,
        VoxLayer {
            name: "roof".into(),
            hidden: false,
        },
    );
    let file = VoxFile::parse(&encode(&file)).expect("round-trips");
    let scene = VoxScene::load(&file, &map(), SceneOptions::default()).unwrap();
    assert_eq!(
        scene.stages,
        vec![
            Stage {
                name: "base".into(),
                placements: vec![0],
            },
            Stage {
                name: "roof".into(),
                placements: vec![2],
            },
            Stage {
                name: "other".into(),
                placements: vec![1],
            },
        ]
    );
    let mut covered: Vec<usize> = scene
        .stages
        .iter()
        .flat_map(|s| s.placements.iter().copied())
        .collect();
    covered.sort_unstable();
    assert_eq!(covered, (0..scene.placements.len()).collect::<Vec<_>>());
}
