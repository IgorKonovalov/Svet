//! `ruins_lake.png`: the ruins demo world's `lake` shot at the Floor profile on the software
//! adapter (lavapipe), 320 x 180, blessed with `SVET_BLESS=1`.

use flythrough::test_support as support;

use support::{HEIGHT, WIDTH, assert_golden_ssim, software_device, sync_now};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::test_support::FrameSetters;
use svet_render::{Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::{ChunkExtent, VoxelCoord, World};

/// The chunks the golden's world holds: the lake's basin seen from the `lake` shot at seed 1
/// (eye `[1885, 1406, -532]`, the lake's centre `[1448, 1406]`, radius 287, level -660), x from
/// behind the eye to past the far shore, y over the frame's width at the far shore, z from
/// under the lake's bed to over the basin's rim in view. Outside them a ray meets sky.
const EXTENT: ([i32; 3], [i32; 3]) = ([16, 12, -12], [31, 32, -6]);

/// Frames the golden renders after the bake: FSR 2's history and the instant exposure settle.
const FRAMES: u32 = 32;

/// The `lake` shot of the ruins at seed 1 as the fly-through starts it under `--source ruins
/// --shot lake --profile floor` (its render settings, its sky at the default clock with the
/// ruins' media on the lake's level), over [`EXTENT`] of the demo world as designed
/// (`ruins::vegetated` over the demo's own table), the store baked one chunk around the eye
/// at 64 samples, [`FRAMES`] frames under the outdoor auto exposure made instant, read back
/// as RGBA8; `None` without a software adapter.
fn lake_image() -> Option<Vec<u8>> {
    let argv = ["--source", "ruins", "--shot", "lake", "--profile", "floor"].map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("the flags parse")
        .render_settings();
    let Exposure::Auto(auto) = s.lighting.exposure else {
        panic!("the ruins start under the auto exposure");
    };
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: auto.min,
        max: auto.max,
        ..AutoExposure::instant()
    });

    let source = ruins::RuinsSource::standalone(1);
    let shot = source.shot("lake").expect("seed 1 has a lake shot");
    let lake = source.canyon.first_lake().expect("seed 1 has a lake");
    let world = World::generate(
        ChunkExtent::new(EXTENT.0, EXTENT.1),
        &ruins::vegetated(source),
        &ruins::materials(),
    );

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let (device, queue) = software_device(pool)?;
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(shot.eye));
    // Until every chunk is mirrored: an absent chunk is air, and sky to a lighting ray.
    while sync_now(&mut gpu, &world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
    {}

    let output = [WIDTH, HEIGHT];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.apply_settings(&s);
    let media = flythrough::hud::Media {
        level_z: (lake.level + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let clock = flythrough::daylight::Clock::default();
    frame.set_sky(Some(
        media.on(clock.sky(flythrough::outdoor::BASE_Z as f32)),
    ));
    frame.set_liquid(&svet_render::LiquidParams::wind_waves(
        0.0,
        [0.866, 0.5],
        3.5,
    ));
    frame.set_dt(1.0 / 60.0);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let camera = flythrough::camera_looking_at(center(shot.eye), center(shot.target));
    support::bake_around(&mut gpu, &mut frame, &world, shot.eye, 1, 64);
    for _ in 0..FRAMES {
        frame.render_once(&gpu, &camera, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    Some(svet_render::debug::read_rgba8(
        &device,
        &queue,
        frame.target(),
    ))
}

/// Plan 0114 Phase 8: `ruins_lake.png`, the `lake` shot at the Floor profile ([`lake_image`]),
/// matches the bless with an SSIM of at least 0.98. Over the 10 s line on lavapipe (21.8 s
/// loaded, 8.2 s of it the 1,800 chunks' generation), and the gate's only test of the demo's
/// image.
#[test]
#[ignore = "sole: the ruins demo's lake shot at the Floor profile"]
fn ruins_lake_golden() {
    let Some(img) = lake_image() else {
        return;
    };
    assert_golden_ssim("ruins_lake.png", &img, 0.98);
}

mod reading {
    use super::*;
    use flythrough::entities::bodies::{PROP_COUNT, PropSpec};
    use std::path::PathBuf;
    use std::sync::Arc;
    use support::{reading_device, write_png};
    use svet_physics::{BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, quat_q30_from_axis_angle};
    use svet_render::{Camera, FRAME_PASSES, PassTimer, Profile, sky::Sky};
    use svet_world::{FIXED_ONE, Fixed3, MaterialTable, Prefab};

    fn median(xs: &mut [f64]) -> f64 {
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        xs[xs.len() / 2]
    }

    fn spawn_lake_props(
        prefabs: &[(PropSpec, Arc<Prefab>); PROP_COUNT],
        mats: &MaterialTable,
        x_shore: i32,
        z_surf_vox: i32,
    ) -> (BodyWorld, BodyId, BodyId, BodyId) {
        let [(_, crate_p), (_, plank_p), (_, boulder_p)] = prefabs;
        let mut bw = BodyWorld::default();
        let _ = bw.spawn(
            BodyKind::Prop,
            Arc::clone(boulder_p),
            mats,
            Fixed3([
                (x_shore - 78) as i64 * FIXED_ONE,
                1406 * FIXED_ONE,
                (z_surf_vox + 18) as i64 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
        let shallow_boulder = bw
            .spawn(
                BodyKind::Prop,
                Arc::clone(boulder_p),
                mats,
                Fixed3([
                    (x_shore - 30) as i64 * FIXED_ONE,
                    1403 * FIXED_ONE,
                    (z_surf_vox + 12) as i64 * FIXED_ONE,
                ]),
                QUAT_Q30_IDENTITY,
            )
            .expect("shallow boulder");
        let crate_a = bw
            .spawn(
                BodyKind::Prop,
                Arc::clone(crate_p),
                mats,
                Fixed3([
                    (x_shore - 36) as i64 * FIXED_ONE,
                    1390 * FIXED_ONE,
                    (z_surf_vox + 14) as i64 * FIXED_ONE,
                ]),
                quat_q30_from_axis_angle([0, 1, 0], 8_000),
            )
            .expect("crate a");
        let _ = bw.spawn(
            BodyKind::Prop,
            Arc::clone(crate_p),
            mats,
            Fixed3([
                (x_shore - 52) as i64 * FIXED_ONE,
                1422 * FIXED_ONE,
                (z_surf_vox + 20) as i64 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
        let plank_id = BodyId(99);
        assert!(bw.spawn_with_id(
            plank_id,
            BodyKind::Prop,
            Arc::clone(plank_p),
            mats,
            (
                Fixed3([
                    (x_shore - 34) as i64 * FIXED_ONE,
                    1416 * FIXED_ONE,
                    (z_surf_vox + 10) as i64 * FIXED_ONE,
                ]),
                quat_q30_from_axis_angle([1, 0, 0], 46_000),
            ),
            (Fixed3([-48, 12, 0]), [1200, 350, 0]),
        ));
        (bw, crate_a, plank_id, shallow_boulder)
    }

    fn measure_lake_pass_timings(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &GpuWorld,
        adapter_name: &str,
        sky: Sky,
        lake_cam: &Camera,
        z_surf_m: f32,
    ) {
        let ww_idx = FRAME_PASSES
            .iter()
            .position(|&n| n == "water wave")
            .expect("water wave slot");
        let hd = [1920u32, 1080u32];
        for (profile, name) in [(Profile::Floor, "floor"), (Profile::Rich, "rich")] {
            let ps = flythrough::cli::parse_args_from(
                ["--source", "ruins", "--shot", "lake", "--profile", name].map(String::from),
            )
            .expect("ruins profile flags parse")
            .render_settings();
            let mut pf = Frame::with_sizes(device, queue, ps.scale.internal(hd), hd);
            pf.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(ps.fsr2));
            pf.apply_settings(&ps);
            pf.prepare_entities();
            pf.set_sky(Some(sky));
            pf.set_liquid(&svet_render::LiquidParams::wind_waves(
                0.0,
                [0.866, 0.5],
                3.5,
            ));
            pf.set_dt(1.0 / 60.0);
            let Some(timer) = PassTimer::with_passes(device, queue, FRAME_PASSES.len() as u32)
            else {
                println!("{adapter_name} {profile:?}: TIMESTAMP_QUERY unavailable");
                continue;
            };
            pf.push_wave_impulses(&[svet_render::WaveImpulse {
                pos_xy_m: [148.0, 140.6],
                z_surf_m,
                radius_m: 0.65,
                dv_dt_m3_s: 6.0,
                vel_xy_m_s: [1.2, 0.4],
                _pad: 0.0,
            }]);
            for _ in 0..8 {
                pf.render_once(gpu, lake_cam, &LightSettings::default());
            }
            let mut ww_samples = Vec::with_capacity(30);
            let mut total_samples = Vec::with_capacity(30);
            for _ in 0..30 {
                let params = pf.params(gpu, lake_cam, &LightSettings::default());
                let mut enc =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                pf.encode(&mut enc, gpu, &params, Some(&timer));
                timer.resolve(&mut enc);
                pf.advance();
                queue.submit([enc.finish()]);
                let ms = timer.read_all_ms();
                ww_samples.push(ms[ww_idx]);
                total_samples.push(ms.iter().sum());
            }
            println!(
                "timing [{adapter_name}] {profile:?} 1920x1080 ruins --shot lake (30 frames): gpu:water wave p50={:.4} ms, march GPU p50={:.3} ms",
                median(&mut ww_samples),
                median(&mut total_samples),
            );
        }
    }

    fn capture_lake_stills(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &GpuWorld,
        world: &World,
        frame: &mut Frame,
        prefabs: &[(PropSpec, Arc<Prefab>); PROP_COUNT],
        (x_shore, z_surf_vox, out_size): (i32, i32, [u32; 2]),
    ) {
        let (mut bw, crate_a, plank_id, shallow_boulder) =
            spawn_lake_props(prefabs, &world.materials(), x_shore, z_surf_vox);
        let splash_cam = flythrough::camera_looking_at(
            [
                (x_shore + 38) as f32 + 0.5,
                1406.5,
                (z_surf_vox + 48) as f32 + 0.5,
            ],
            [
                (x_shore - 64) as f32 + 0.5,
                1406.5,
                (z_surf_vox - 4) as f32 + 0.5,
            ],
        );
        let props_cam = flythrough::camera_looking_at(
            [
                (x_shore + 8) as f32 + 0.5,
                1405.5,
                (z_surf_vox + 20) as f32 + 0.5,
            ],
            [
                (x_shore - 34) as f32 + 0.5,
                1405.5,
                (z_surf_vox - 3) as f32 + 0.5,
            ],
        );
        let stills_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../live/stills");
        std::fs::create_dir_all(&stills_dir).expect("create live/stills");
        let mut walkers = flythrough::entities::Walkers::default();
        let vs = world.voxel_size();
        for tick in 0..160u32 {
            bw.step(world);
            walkers.bodies.sync_from(&bw, true);
            let waves: Vec<svet_render::WaveImpulse> = bw
                .drain_water_impulses()
                .iter()
                .map(|imp| {
                    flythrough::entities::bodies::water_impulse_to_wave(imp, vs, 60.0, 1.0 / 60.0)
                })
                .collect();
            if !waves.is_empty() {
                frame.push_wave_impulses(&waves);
            }
            let cam = if tick < 56 { &splash_cam } else { &props_cam };
            if tick == 56 {
                frame.reset_history();
                frame.reset_upscaler_history();
            }
            let _ = flythrough::entities::feed(&mut walkers, world, cam.position.to_array(), frame);
            frame.render_once(gpu, cam, &LightSettings::default());
            if tick == 52 {
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
                let p = stills_dir.join("lake-splash-waves-rework.png");
                write_png(&p, &rgba, out_size[0], out_size[1]);
                println!("wrote still {}", p.display());
            }
        }
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
        let p = stills_dir.join("lake-floating-props.png");
        write_png(&p, &rgba, out_size[0], out_size[1]);
        println!(
            "wrote still {} (crate_z={:.2}, plank_z={:.2}, boulder_z={:.2}, z_surf={})",
            p.display(),
            bw.get(crate_a).unwrap().pos.0[2] as f64 / 256.0,
            bw.get(plank_id).unwrap().pos.0[2] as f64 / 256.0,
            bw.get(shallow_boulder).unwrap().pos.0[2] as f64 / 256.0,
            z_surf_vox
        );
    }

    #[test]
    #[ignore = "reading: headless RTX lake splash waves, floating props stills and pass timings"]
    fn lake_waves_stills_and_pass_timings() {
        let source = ruins::RuinsSource::standalone(1);
        let shot = source.shot("lake").expect("seed 1 has a lake shot");
        let lake = source.canyon.first_lake().expect("seed 1 has a lake");
        let mut table = ruins::materials();
        let prop_ids = flythrough::entities::bodies::prop_material_rows().map(|m| table.push(m));
        let prefabs = flythrough::entities::bodies::prop_prefabs_from_ids(prop_ids);

        let world = World::generate(
            ChunkExtent::new(EXTENT.0, EXTENT.1),
            &ruins::vegetated(source),
            &table,
        );
        let mats = world.materials();

        let mut z_surf_vox = lake.level + 1;
        for z in (lake.level - 8..=lake.level + 8).rev() {
            if world
                .material_at(VoxelCoord([1500, 1406, z]))
                .is_some_and(|m| mats.is_liquid(m))
            {
                z_surf_vox = z + 1;
                break;
            }
        }
        let x_shore = (1480..1860)
            .find(|&x| {
                !(z_surf_vox - 12..z_surf_vox).any(|z| {
                    world
                        .material_at(VoxelCoord([x, 1406, z]))
                        .is_some_and(|m| mats.is_liquid(m))
                })
            })
            .unwrap_or(1680);
        println!("ruins lake scan: z_surf_vox={z_surf_vox}, east x_shore={x_shore}");

        let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
        let mut s = flythrough::cli::parse_args_from(
            ["--source", "ruins", "--shot", "lake", "--profile", "rich"].map(String::from),
        )
        .expect("ruins rich flags parse")
        .render_settings();
        let Some((device, queue, adapter_name)) =
            reading_device(s.build.mirror_budget_bytes.max(pool))
        else {
            return;
        };
        let cfg = GpuWorldConfig {
            budget_bytes: s.build.mirror_budget_bytes.max(pool),
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        };
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(VoxelCoord([x_shore - 30, 1406, z_surf_vox]));
        while sync_now(&mut gpu, &world)
            .expect("the mirror fits")
            .pending_chunks
            > 0
        {}

        let media = flythrough::hud::Media {
            level_z: z_surf_vox as f32,
            ..flythrough::hud::Media::default()
        };
        let sky = media
            .on(flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32));
        if let Exposure::Auto(auto) = s.lighting.exposure {
            s.lighting.exposure = Exposure::Auto(AutoExposure {
                min: auto.min,
                max: auto.max,
                ..AutoExposure::instant()
            });
        }
        let out_size = [1920u32, 1080u32];
        let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(out_size), out_size);
        frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
        frame.apply_settings(&s);
        frame.prepare_entities();
        frame.set_sky(Some(sky));
        frame.set_liquid(&svet_render::LiquidParams::wind_waves(
            0.0,
            [0.866, 0.5],
            1.4,
        ));
        frame.set_dt(1.0 / 60.0);
        support::bake_around(
            &mut gpu,
            &mut frame,
            &world,
            [x_shore - 24, 1406, z_surf_vox + 16],
            3,
            128,
        );
        capture_lake_stills(
            &device,
            &queue,
            &gpu,
            &world,
            &mut frame,
            &prefabs,
            (x_shore, z_surf_vox, out_size),
        );

        let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
        let lake_cam = flythrough::camera_looking_at(center(shot.eye), center(shot.target));
        measure_lake_pass_timings(
            &device,
            &queue,
            &gpu,
            &adapter_name,
            sky,
            &lake_cam,
            z_surf_vox as f32 * world.voxel_size(),
        );
    }
}
