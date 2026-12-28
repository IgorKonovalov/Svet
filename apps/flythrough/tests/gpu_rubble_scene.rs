//! Plan 0196 Phase 3 scene verification: exact-material `5 cm` carve chips (`bark` + `sapwood` +
//! `heartwood` trunk and `ashlar` -> `rubble_core` castle wall), `10 cm` fracture bricks from
//! `BodyWorld::drain_rubble_bursts`, proportional mega-carve capping without dropping minority
//! materials, and lavapipe GPU rendering of spawned chips (`< 9 s`).

use std::collections::BTreeMap;
use std::sync::Arc;

use flythrough::materials::{BUILT_IN, CASTLE_ROWS, OUTDOOR_ROWS, Selection, with_castle_rows};
use flythrough::rubble::{
    RUBBLE_BRICK_HALF_VOXELS, RUBBLE_CHIP_HALF_VOXELS, RUBBLE_FRAME_CAP, aggregate_rubble_counts,
    cap_rubble_spawns, spawns_from_carve_body, spawns_from_edit, spawns_from_rubble_burst,
};
use flythrough::test_support::{software_device, sync_now};
use svet_assets::MaterialFile;
use svet_physics::{BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, LookSettings, ToneMap, ViewMode};
use svet_render::sky::{Body as SkyBody, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::FrameSetters;
use svet_render::{Frame, GpuRubbleSpawn, GpuWorld, LightSettings, ThreadPlan, wgpu};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, EditResult, FIXED_ONE, Fixed3, MaterialId, MaterialTable,
    Mode, Prefab, Shape, UniformSource, VoxelCoord, World, WorldWriter,
};

fn outdoor_castle_table() -> MaterialTable {
    let file = with_castle_rows(MaterialFile::parse(BUILT_IN).expect("built-in materials"));
    let names: Vec<&str> = OUTDOOR_ROWS.iter().chain(&CASTLE_ROWS).copied().collect();
    Selection::cave_and(&names, true)
        .compose(&file)
        .expect("outdoor + castle table")
}

fn mat_id(table: &MaterialTable, name: &str) -> MaterialId {
    (1..table.len())
        .find_map(|i| {
            table
                .get(i as MaterialId)
                .filter(|m| m.name == name)
                .map(|_| i as MaterialId)
        })
        .unwrap_or_else(|| panic!("missing material `{name}`"))
}

fn count_by_material(spawns: &[GpuRubbleSpawn]) -> BTreeMap<MaterialId, u32> {
    let mut map = BTreeMap::new();
    for s in spawns {
        *map.entry((s.material_id & 0xFFFF) as MaterialId)
            .or_insert(0) += 1;
    }
    map
}

fn voxel_box(v: [i32; 3]) -> Fixed3 {
    Fixed3(v.map(|c| i64::from(c) * FIXED_ONE))
}

#[test]
fn mega_carve_scales_proportionally_without_dropping_minority_materials() {
    let table = outdoor_castle_table();
    let ashlar = mat_id(&table, "castle stone");
    let rubble_core = mat_id(&table, "castle rubble");
    let trim_wood = mat_id(&table, "castle wood");
    let slate = mat_id(&table, "castle slate");
    let heartwood = mat_id(&table, "wood heartwood");

    let mega = EditResult {
        changed_from: vec![
            (ashlar, 12_000),
            (rubble_core, 3_000),
            (trim_wood, 24),
            (slate, 6),
            (heartwood, 1),
        ],
        touched: Vec::new(),
        aabb: Some((VoxelCoord([4, 4, 4]), VoxelCoord([36, 36, 36]))),
        skipped: 0,
    };

    let spawns = spawns_from_edit(&mega, &table, 196, RUBBLE_FRAME_CAP);
    assert_eq!(spawns.len(), RUBBLE_FRAME_CAP);
    assert!(
        spawns
            .iter()
            .all(|s| (s.half_voxels - RUBBLE_CHIP_HALF_VOXELS).abs() < 1e-6)
    );

    let counts = count_by_material(&spawns);
    assert_eq!(counts.get(&ashlar), None);
    let n_rubble = *counts.get(&rubble_core).unwrap_or(&0);
    let n_wood = *counts.get(&trim_wood).unwrap_or(&0);
    let n_slate = *counts.get(&slate).unwrap_or(&0);
    let n_heart = *counts.get(&heartwood).unwrap_or(&0);
    assert!(
        n_rubble > 4_070,
        "majority rubble share preserved: {n_rubble}"
    );
    assert!((1..=24).contains(&n_wood), "minority wood kept: {n_wood}");
    assert!((1..=6).contains(&n_slate), "minority slate kept: {n_slate}");
    assert_eq!(
        n_heart, 1,
        "1-voxel heartwood minority kept without over-allocation"
    );
    assert_eq!(
        n_rubble + n_wood + n_slate + n_heart,
        RUBBLE_FRAME_CAP as u32
    );
}

fn build_and_carve_trunk_and_wall(table: &MaterialTable) -> (WorldWriter, Vec<GpuRubbleSpawn>) {
    let bark = mat_id(table, "bark dark");
    let sapwood = mat_id(table, "wood sapwood");
    let heartwood = mat_id(table, "wood heartwood");
    let ashlar = mat_id(table, "castle stone");
    let rubble_core = mat_id(table, "castle rubble");

    let (mut writer, _) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        table,
    )
    .into_writer();

    // Solid courtyard floor z = 0..8, concentric trunk (heartwood -> sapwood -> bark), and
    // masonry wall (rubble_core interior -> ashlar outer shell).
    for (lo, hi, mat) in [
        ([0, 0, 0], [64, 64, 8], ashlar),
        ([19, 31, 8], [22, 34, 28], heartwood),
        ([18, 30, 8], [23, 35, 28], sapwood),
        ([17, 29, 8], [24, 36, 28], bark),
        ([39, 29, 9], [45, 35, 23], rubble_core),
        ([38, 28, 8], [46, 36, 24], ashlar),
    ] {
        writer
            .apply(&EditOp::box_(voxel_box(lo), voxel_box(hi), Mode::Fill(mat)))
            .unwrap();
    }

    // 1. Multi-layer trunk carve -> exact conserved 5 cm bark + sapwood + heartwood chips.
    let trunk_carve = writer
        .apply(&EditOp::box_(
            voxel_box([16, 28, 12]),
            voxel_box([25, 37, 16]),
            Mode::Carve,
        ))
        .unwrap();
    let trunk_spawns = spawns_from_edit(&trunk_carve, table, 1, RUBBLE_FRAME_CAP);
    let expected_trunk = aggregate_rubble_counts(table, &trunk_carve.changed_from);
    assert!(
        expected_trunk.iter().any(|&(m, n)| m == bark && n > 0)
            && expected_trunk.iter().any(|&(m, n)| m == sapwood && n > 0)
            && expected_trunk.iter().any(|&(m, n)| m == heartwood && n > 0),
        "trunk carve removed all three wood rings: {expected_trunk:?}"
    );
    assert_eq!(
        count_by_material(&trunk_spawns),
        expected_trunk.iter().copied().collect::<BTreeMap<_, _>>(),
        "trunk 5 cm chip counts must exactly conserve removed bark/sapwood/heartwood"
    );
    assert!(
        trunk_spawns
            .iter()
            .all(|s| (s.half_voxels - RUBBLE_CHIP_HALF_VOXELS).abs() < 1e-6)
    );

    // 2. Castle wall carve -> ashlar maps via `Material::debris` into `castle rubble`.
    let wall_carve = writer
        .apply(&EditOp::box_(
            voxel_box([37, 29, 10]),
            voxel_box([47, 35, 16]),
            Mode::Carve,
        ))
        .unwrap();
    let ashlar_removed = wall_carve
        .changed_from
        .iter()
        .find(|&&(m, _)| m == ashlar)
        .map_or(0, |&(_, n)| n);
    let rubble_removed = wall_carve
        .changed_from
        .iter()
        .find(|&&(m, _)| m == rubble_core)
        .map_or(0, |&(_, n)| n);
    assert!(ashlar_removed > 0 && rubble_removed > 0);
    let wall_spawns = spawns_from_edit(&wall_carve, table, 2, RUBBLE_FRAME_CAP);
    assert_eq!(
        count_by_material(&wall_spawns)
            .get(&rubble_core)
            .copied()
            .unwrap_or(0),
        ashlar_removed + rubble_removed
    );
    assert_eq!(
        wall_spawns.len(),
        (ashlar_removed + rubble_removed) as usize
    );

    let mut spawns = trunk_spawns;
    spawns.extend(wall_spawns);
    (writer, spawns)
}

fn fracture_and_carve_masonry_prop(
    writer: &mut WorldWriter,
    table: &MaterialTable,
) -> Vec<GpuRubbleSpawn> {
    let ashlar = mat_id(table, "castle stone");
    let rubble_core = mat_id(table, "castle rubble");
    let world = Arc::clone(writer.world());
    let masonry_prop = Arc::new(Prefab::from_fn([12, 12, 12], |[x, y, _z]| {
        if (x == 0 || x == 11) && (y == 0 || y == 11) {
            Some(ashlar)
        } else {
            Some(rubble_core)
        }
    }));

    let mut bw = BodyWorld::default();
    assert!(bw.spawn_with_id(
        BodyId(1),
        BodyKind::Prop,
        Arc::clone(&masonry_prop),
        table,
        (voxel_box([31, 32, 24]), QUAT_Q30_IDENTITY),
        (Fixed3([0, 0, -1600]), [0; 3]),
    ));
    let mut drained_bursts = Vec::new();
    for _ in 0..25 {
        bw.step(&world);
        drained_bursts.extend(bw.drain_rubble_bursts());
        if drained_bursts.iter().any(|b| b.full_voxel) {
            break;
        }
    }
    assert!(
        drained_bursts.iter().any(|b| b.full_voxel),
        "high-speed masonry Prop impact must emit full-voxel 10 cm fracture RubbleBurst"
    );
    let mut fracture_spawns = Vec::new();
    let mut expected_burst_counts: BTreeMap<MaterialId, u32> = BTreeMap::new();
    for b in &drained_bursts {
        for (m, n) in aggregate_rubble_counts(table, &b.counts) {
            *expected_burst_counts.entry(m).or_insert(0) += n;
        }
        fracture_spawns.extend(spawns_from_rubble_burst(b, table, 60.0, RUBBLE_FRAME_CAP));
    }
    assert_eq!(count_by_material(&fracture_spawns), expected_burst_counts);
    assert!(
        fracture_spawns
            .iter()
            .any(|s| (s.half_voxels - RUBBLE_BRICK_HALF_VOXELS).abs() < 1e-6)
    );

    // Off-grid CarveBody emits exact 5 cm chips matching `cb.removed`.
    let mut bw_carve = BodyWorld::default();
    let pid = bw_carve
        .spawn(
            BodyKind::Prop,
            masonry_prop,
            table,
            voxel_box([32, 32, 30]),
            QUAT_Q30_IDENTITY,
        )
        .expect("spawn carve target");
    let cb = bw_carve
        .carve_body(
            writer,
            pid.0,
            Shape::Sphere {
                c: voxel_box([32, 32, 30]),
                r: 3 * FIXED_ONE,
            },
            7,
        )
        .expect("carve_body succeeds");
    assert!(!cb.removed.is_empty());
    let cb_spawns = spawns_from_carve_body(&cb, table, 3, RUBBLE_FRAME_CAP);
    let expected_cb: BTreeMap<_, _> = aggregate_rubble_counts(table, &cb.removed)
        .into_iter()
        .collect();
    assert_eq!(count_by_material(&cb_spawns), expected_cb);
    fracture_spawns
}

fn render_rubble_on_lavapipe(world: &World, spawns: &[GpuRubbleSpawn]) {
    let Some((device, queue)) = software_device(128 * 1024 * 1024) else {
        return;
    };
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    while sync_now(&mut gpu, world)
        .expect("scene fits")
        .pending_chunks
        > 0
    {}

    let mut frame =
        Frame::with_threads(&device, &queue, [64, 64], [64, 64], ThreadPlan::here(None));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Aces,
        exposure: Exposure::Manual(0.9),
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    let sun = SkyBody {
        direction: Vec3::new(0.20, -0.35, 0.915).normalize().to_array(),
        illuminance: [36.0, 32.0, 26.0],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = SkyBody {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    frame.set_sky(Some(Sky::new(sun, moon)));
    frame.set_dt(1.0 / 60.0);

    let camera = flythrough::camera_looking_at([31.0, 12.0, 18.0], [31.0, 32.0, 11.0]);
    let light = LightSettings::default();
    frame.render_once(&gpu, &camera, &light);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let before_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    frame.push_rubble(spawns);
    for _ in 0..8 {
        frame.render_once(&gpu, &camera, &light);
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let after_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let changed_pixels = before_rgba
        .chunks_exact(4)
        .zip(after_rgba.chunks_exact(4))
        .filter(|(a, b)| {
            a[0].abs_diff(b[0]) > 4 || a[1].abs_diff(b[1]) > 4 || a[2].abs_diff(b[2]) > 4
        })
        .count();
    assert!(
        changed_pixels >= 24,
        "spawned 5 cm carve chips and 10 cm fracture bricks must render visibly on lavapipe (changed_pixels={changed_pixels})"
    );
}

#[test]
fn carve_trunk_castle_wall_and_prop_fracture_emit_conserved_rubble_and_render() {
    let table = outdoor_castle_table();
    let (mut writer, mut combined) = build_and_carve_trunk_and_wall(&table);
    combined.extend(fracture_and_carve_masonry_prop(&mut writer, &table));
    cap_rubble_spawns(&mut combined, RUBBLE_FRAME_CAP);
    assert!(!combined.is_empty() && combined.len() <= RUBBLE_FRAME_CAP);
    render_rubble_on_lavapipe(writer.world(), &combined);
}
