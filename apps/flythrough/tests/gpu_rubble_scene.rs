//! Plan 0196 Phase 3 scene verification: exact-material `5 cm` carve chips (`bark` + `sapwood` +
//! `heartwood` trunk and `ashlar` -> `rubble_core` castle wall), `10 cm` fracture bricks from
//! `BodyWorld::drain_rubble_bursts`, proportional mega-carve capping without dropping minority
//! materials, and lavapipe GPU rendering of spawned chips (`< 9 s`).

use std::collections::BTreeMap;
use std::sync::Arc;

use flythrough::materials::{BUILT_IN, CASTLE_ROWS, OUTDOOR_ROWS, Selection, with_castle_rows};
use flythrough::rubble::{
    BURST_TALUS_FRAC, BURST_TALUS_MAX_VOXELS, CARVE_CHIP_DIVISOR, RUBBLE_BRICK_HALF_VOXELS,
    RUBBLE_CHIP_HALF_VOXELS, RUBBLE_FRAME_CAP, TalusBudget, aggregate_rubble_counts,
    cap_rubble_spawns, spawns_from_carve_body, spawns_from_edit, split_rubble_burst_with_talus,
    talus_from_edit,
};
use flythrough::test_support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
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
    Mode, Prefab, Rot, Shape, StampPolicy, UniformSource, VoxelCoord, World, WorldWriter,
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
            (ashlar, 16_000),
            (rubble_core, 4_000),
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
    let trunk_total: usize = expected_trunk.iter().map(|&(_, n)| n as usize).sum();
    let trunk_counts = count_by_material(&trunk_spawns);
    assert_eq!(
        trunk_spawns.len(),
        trunk_total
            .div_ceil(CARVE_CHIP_DIVISOR)
            .max(expected_trunk.len()),
        "trunk 5 cm chips must dial down by CARVE_CHIP_DIVISOR while keeping all wood layers"
    );
    assert!(
        trunk_counts.get(&bark).copied().unwrap_or(0) >= 1
            && trunk_counts.get(&sapwood).copied().unwrap_or(0) >= 1
            && trunk_counts.get(&heartwood).copied().unwrap_or(0) >= 1,
        "trunk chips keep every removed wood layer: {trunk_counts:?}"
    );
    assert!(
        trunk_spawns
            .iter()
            .all(|s| (s.half_voxels - RUBBLE_CHIP_HALF_VOXELS).abs() < 1e-6)
    );

    // 2. Castle wall carve -> ashlar maps via `Material::debris` into `castle rubble`, dialed
    //    down by CARVE_CHIP_DIVISOR plus settled surface talus stamped onto the courtyard floor.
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
    if let Some((origin, talus_prefab)) = talus_from_edit(writer.world(), &wall_carve, table, 2) {
        let stamped = writer
            .stamp_with(
                &talus_prefab,
                origin,
                Rot::IDENTITY,
                StampPolicy::IntoAir,
                None,
            )
            .expect("stamp wall talus");
        assert!(
            stamped.changed_from.iter().map(|&(_, n)| n).sum::<u32>() > 0,
            "wall carve settles rubble voxels onto the courtyard floor"
        );
    }
    let wall_spawns = spawns_from_edit(&wall_carve, table, 2, RUBBLE_FRAME_CAP);
    let expected_wall_chips =
        ((ashlar_removed + rubble_removed) as usize).div_ceil(CARVE_CHIP_DIVISOR);
    assert_eq!(
        count_by_material(&wall_spawns)
            .get(&rubble_core)
            .copied()
            .unwrap_or(0) as usize,
        expected_wall_chips
    );
    assert_eq!(wall_spawns.len(), expected_wall_chips);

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
    let mut settled_talus_voxels = 0usize;
    for b in &drained_bursts {
        for (m, n) in aggregate_rubble_counts(table, &b.counts) {
            *expected_burst_counts.entry(m).or_insert(0) += n;
        }
        let (talus, spawns) = split_rubble_burst_with_talus(
            writer.world(),
            b,
            table,
            60.0,
            RUBBLE_FRAME_CAP,
            TalusBudget {
                frac: BURST_TALUS_FRAC,
                max_voxels: BURST_TALUS_MAX_VOXELS,
            },
        );
        if let Some((origin, prefab)) = talus {
            settled_talus_voxels += prefab.written_count();
            writer
                .stamp_with(&prefab, origin, Rot::IDENTITY, StampPolicy::IntoAir, None)
                .expect("stamp fracture talus");
        }
        fracture_spawns.extend(spawns);
    }
    let expected_total: usize = expected_burst_counts.values().map(|&n| n as usize).sum();
    assert!(
        settled_talus_voxels > 0,
        "fracture burst must settle a surface talus mound on the courtyard floor"
    );
    assert_eq!(
        settled_talus_voxels + fracture_spawns.len(),
        expected_total,
        "settled world talus + 10 cm GPU chips must conserve 100% of fracture RubbleBurst voxels"
    );
    assert!(
        fracture_spawns
            .iter()
            .any(|s| (s.half_voxels - RUBBLE_BRICK_HALF_VOXELS).abs() < 1e-6)
    );

    // Off-grid CarveBody emits dialed-down 5 cm chips preserving every material in `cb.removed`.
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
    let expected_cb = aggregate_rubble_counts(table, &cb.removed);
    let cb_total: usize = expected_cb.iter().map(|&(_, n)| n as usize).sum();
    assert_eq!(
        cb_spawns.len(),
        cb_total.div_ceil(CARVE_CHIP_DIVISOR).max(expected_cb.len())
    );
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

    let mut frame = Frame::with_threads(
        &device,
        &queue,
        [WIDTH, HEIGHT],
        [WIDTH, HEIGHT],
        ThreadPlan::here(None),
    );
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Aces,
        exposure: Exposure::Manual(0.12),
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
    assert_golden("rubble_scene.png", &after_rgba);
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

mod reading {
    use super::*;
    use flythrough::castle;
    use svet_render::{FRAME_PASSES, PassTimer, Profile, RenderSettings};

    fn castle_courtyard_world() -> World {
        let extent = ChunkExtent::new([-1, -4, -1], [4, 5, 4]);
        let (lo, hi) = (extent.min.0.map(|c| c * 64), extent.max.0.map(|c| c * 64));
        let file = castle::castle_vox_where(4, castle::tiles_meeting(lo, hi));
        let src = flythrough::hall_castle_source(
            1,
            castle::castle_prefabs(&file).expect("every castle tile index is mapped"),
        );
        drop(file);
        let table = flythrough::castle_materials(&flythrough::with_emissive_ore(
            &flythrough::cave_materials(),
        ));
        World::generate(extent, &src, &table)
    }

    fn make_spawns(
        count: usize,
        origin: [f32; 3],
        spread: f32,
        mat: MaterialId,
        seed_base: u32,
        half: f32,
        vel_z: f32,
    ) -> Vec<GpuRubbleSpawn> {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let k = (i as u32).wrapping_add(seed_base);
            let h1 = (k.wrapping_mul(2654435761) >> 16) as f32 / 65536.0;
            let h2 = (k.wrapping_mul(2246822519) >> 16) as f32 / 65536.0;
            let h3 = (k.wrapping_mul(3266489917) >> 16) as f32 / 65536.0;
            out.push(GpuRubbleSpawn {
                pos_voxels: [
                    origin[0] + (h1 - 0.5) * spread,
                    origin[1] + (h2 - 0.5) * spread,
                    origin[2] + h3 * 12.0,
                ],
                half_voxels: half,
                vel_voxels_s: [(h1 - 0.5) * 8.0, (h2 - 0.5) * 8.0, vel_z + h3 * 6.0],
                material_id: u32::from(mat) | ((k & 0xFFFF) << 16),
            });
        }
        out
    }

    struct AbbaCtx<'a> {
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        world: &'a World,
        gpu: &'a mut GpuWorld,
        camera: &'a svet_render::Camera,
        eye: [i32; 3],
        pile_center: [f32; 3],
        rubble_mat: MaterialId,
        sky: Sky,
        timer: &'a PassTimer,
        passes: (usize, usize),
    }

    fn run_frames(ctx: &AbbaCtx<'_>, frame: &mut Frame, n: usize) -> (f64, f64, f64) {
        let med = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let light = LightSettings::default();
        let (mut vs, mut vd, mut vt) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        for _ in 0..n {
            let p = frame.params(ctx.gpu, ctx.camera, &light);
            let mut enc = ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            frame.encode(&mut enc, ctx.gpu, &p, Some(ctx.timer));
            ctx.timer.resolve(&mut enc);
            ctx.queue.submit([enc.finish()]);
            let ms = ctx.timer.read_all_ms();
            vs.push(if ms[ctx.passes.0].is_finite() {
                ms[ctx.passes.0]
            } else {
                0.0
            });
            vd.push(if ms[ctx.passes.1].is_finite() {
                ms[ctx.passes.1]
            } else {
                0.0
            });
            vt.push(ms.iter().filter(|x| x.is_finite()).sum());
            frame.advance();
        }
        (med(vs), med(vd), med(vt))
    }

    fn run_profile_abba(ctx: &mut AbbaCtx<'_>, prof_name: &str, profile: Profile) {
        let s = RenderSettings::profile(profile);
        let out_size = [1920, 1080];
        let mut frame =
            Frame::with_sizes(ctx.device, ctx.queue, s.scale.internal(out_size), out_size);
        frame.apply_settings(&s);
        frame.set_sky(Some(ctx.sky));
        frame.set_dt(1.0 / 60.0);
        let eye_chunk = ctx.eye.map(|v| v.div_euclid(64));
        let bake_ext = ChunkExtent::new(
            [eye_chunk[0] - 1, eye_chunk[1] - 1, eye_chunk[2] - 1],
            [eye_chunk[0] + 2, eye_chunk[1] + 2, eye_chunk[2] + 2],
        );
        let bake_cfg = svet_render::BakeSettings {
            brick_samples: 8,
            ..svet_render::BakeSettings::default()
        };
        frame
            .light_mut()
            .bake_until(ctx.gpu, ctx.world, bake_ext, &bake_cfg, &mut |_| {})
            .expect("bake courtyard chunks");

        let _ = run_frames(ctx, &mut frame, 30);
        let idle_frame_bytes = frame.frame_bytes();
        let idle_rubble_bytes = svet_render::debug::rubble_bytes(&frame);
        let med = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };

        for pair in 0..2u32 {
            frame.restart_as_new();
            let _ = run_frames(ctx, &mut frame, 10);
            let (a_s, a_d, a_t) = run_frames(ctx, &mut frame, 30);

            for batch in 0..16u32 {
                let sp = make_spawns(
                    4_096,
                    [
                        ctx.camera.position.x,
                        ctx.camera.position.y,
                        ctx.camera.position.z - 2.0,
                    ],
                    240.0,
                    ctx.rubble_mat,
                    pair * 100_000 + batch * 4_096,
                    0.50,
                    -12.0,
                );
                frame.push_rubble(&sp);
                let _ = run_frames(ctx, &mut frame, 1);
            }
            let _ = run_frames(ctx, &mut frame, 130);
            let active_rubble_bytes = svet_render::debug::rubble_bytes(&frame);
            let vram_delta = frame.frame_bytes().saturating_sub(idle_frame_bytes);
            let (sl_s, sl_d, sl_t) = run_frames(ctx, &mut frame, 30);

            let (mut bs, mut bd, mut bt) = (
                Vec::with_capacity(20),
                Vec::with_capacity(20),
                Vec::with_capacity(20),
            );
            for f in 0..20u32 {
                if f % 4 == 0 {
                    let sp = make_spawns(
                        4_096,
                        ctx.pile_center,
                        36.0,
                        ctx.rubble_mat,
                        pair * 200_000 + 70_000 + f * 4_096,
                        0.25,
                        4.0,
                    );
                    frame.push_rubble(&sp);
                }
                let (s_ms, d_ms, t_ms) = run_frames(ctx, &mut frame, 1);
                bs.push(s_ms);
                bd.push(d_ms);
                bt.push(t_ms);
            }
            let (bu_s, bu_d, bu_t) = (med(bs), med(bd), med(bt));

            frame.restart_as_new();
            let _ = run_frames(ctx, &mut frame, 10);
            let (a2_s, a2_d, a2_t) = run_frames(ctx, &mut frame, 30);

            println!(
                "RUBBLE_ABBA {prof_name} pair={pair} idle_vram={idle_rubble_bytes}B active_rubble={active_rubble_bytes}B vram_delta={vram_delta}B ({:.2}MiB) | A1: step={a_s:.4} draw={a_d:.4} tot={a_t:.3} | SLEEP64K: step={sl_s:.4} draw={sl_d:.4} sum={:.4} tot={sl_t:.3} | BURST4K: step={bu_s:.4} draw={bu_d:.4} sum={:.4} tot={bu_t:.3} | A2: step={a2_s:.4} draw={a2_d:.4} tot={a2_t:.3}",
                vram_delta as f64 / (1024.0 * 1024.0),
                sl_s + sl_d,
                bu_s + bu_d,
            );
        }
    }

    /// Plan 0196 Phase 5 2-pair RTX 3080 ABBA (`Floor` and `Rich` 1080p `castle`): measures
    /// `"rubble step"` + `"rubble draw"` during idle, `65,536`-chip sleeping pile, and active
    /// `4,096`-chip burst (+`61,440` sleeping), plus lazy VRAM (`+0 B` idle, `<= 8.25 MiB` active).
    /// Run under `perf-lock.sh exclusive` + `lane-run.sh auto` in `--release`.
    #[test]
    #[ignore = "reading"]
    fn rtx_1080p_castle_abba_budget() {
        let (device, queue, adapter_name) = svet_render::test_support::high_performance_device(
            256 << 20,
            wgpu::Features::TIMESTAMP_QUERY,
        )
        .expect("RTX hardware adapter with TIMESTAMP_QUERY required");
        println!("RUBBLE_ABBA adapter={adapter_name}");
        let timer =
            PassTimer::with_passes(&device, &queue, FRAME_PASSES.len() as u32).expect("PassTimer");
        let i_step = FRAME_PASSES
            .iter()
            .position(|&p| p == "rubble step")
            .expect("rubble step pass");
        let i_draw = FRAME_PASSES
            .iter()
            .position(|&p| p == "rubble draw")
            .expect("rubble draw pass");

        let world = castle_courtyard_world();
        let mats = world.materials();
        let rubble_mat = mat_id(&mats, "castle rubble");
        let (eye, yaw, pitch) = castle::CastleShot::Gate.pose();
        let camera = svet_render::Camera {
            position: eye.map(|v| v as f32 + 0.5).into(),
            yaw: (yaw as f32).to_radians(),
            pitch: (pitch as f32).to_radians(),
            vfov: 70.0_f32.to_radians(),
        };
        let (fwd, _, _) = camera.basis();
        let pile_center = [
            camera.position.x + fwd.x * 26.0,
            camera.position.y + fwd.y * 26.0,
            camera.position.z - 2.0,
        ];

        let mut gpu = GpuWorld::new(&device, &queue, world.extent());
        gpu.set_focus(VoxelCoord(eye));
        while sync_now(&mut gpu, &world).expect("sync").pending_chunks > 0 {}

        let sky = Sky::new(
            SkyBody {
                direction: Vec3::new(0.25, -0.35, 0.90).normalize().to_array(),
                illuminance: [45.0, 42.0, 38.0],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
            SkyBody {
                direction: [0.0, 0.0, -1.0],
                illuminance: [0.0; 3],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
        );
        let mut ctx = AbbaCtx {
            device: &device,
            queue: &queue,
            world: &world,
            gpu: &mut gpu,
            camera: &camera,
            eye,
            pile_center,
            rubble_mat,
            sky,
            timer: &timer,
            passes: (i_step, i_draw),
        };
        for (prof_name, profile) in [("Floor", Profile::Floor), ("Rich", Profile::Rich)] {
            run_profile_abba(&mut ctx, prof_name, profile);
        }
    }
}
