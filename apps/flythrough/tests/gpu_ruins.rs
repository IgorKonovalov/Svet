//! `ruins_lake.png` (`320 x 180`, the ruins demo world's `lake` shot at the Floor profile) and
//! `water_waves_splash.png` (`160 x 90`, Plan 0184's shallow-water splash/floating-prop golden)
//! on the software adapter (lavapipe), blessed with `SVET_BLESS=1`.

use std::sync::Arc;

use flythrough::entities::bodies::{
    prop_material_rows, prop_prefabs_from_ids, water_impulse_to_wave,
};
use flythrough::test_support as support;

use support::{HEIGHT, WIDTH, assert_golden_ssim, software_device, sync_now};
use svet_physics::{BodyId, BodyKind, BodyWorld, QUAT_Q30_IDENTITY, quat_q30_from_axis_angle};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, LookSettings, ToneMap, ViewMode};
use svet_render::sky::{Body as SkyBody, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::FrameSetters;
use svet_render::{
    Frame, GpuWorld, GpuWorldConfig, LightSettings, LiquidParams, MirrorWindow, wgpu,
};
use svet_world::{
    AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, LiquidOptics, Material, MaterialTable,
    VoxelCoord, World,
};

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

const WAVE_GOLDEN_W: u32 = 160;
const WAVE_GOLDEN_H: u32 = 90;

fn assert_wave_golden(name: &str, rgba: &[u8]) {
    if svet_render::test_support::hardware_named() {
        println!("skipped: golden {name} is blessed on lavapipe (SVET_TEST_ADAPTER names another)");
        return;
    }
    let path = support::golden_path(name);
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") {
        support::write_png(&path, rgba, WAVE_GOLDEN_W, WAVE_GOLDEN_H);
        println!("blessed {path:?}");
        return;
    }
    let (golden, w, h) = support::read_png(&path);
    assert_eq!((w, h), (WAVE_GOLDEN_W, WAVE_GOLDEN_H));
    let f = support::fraction_differing(rgba, &golden, 2);
    println!(
        "{name}: {:.4} % of pixels differ by more than 2/255",
        f * 100.0
    );
    assert!(f <= 0.001, "{name}: {:.4} % of pixels differ", f * 100.0);
}

/// Plan 0184 Phase 5: `water_waves_splash.png`, a sunlit pond with a solid stone pier, a floating
/// wooden crate (`600 kg/m^3`) and a dropped stone boulder (`2600 kg/m^3`) radiating concentric
/// shallow-water splash rings via `water_wave.wgsl` + `hit.wgsl`, blessed on lavapipe at 160 x 90.
#[test]
fn water_waves_splash_golden() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.44, 0.42, 0.38],
        roughness: 0.88,
        ..Material::named("pier_stone")
    });
    let water = table.push(Material::liquid("pond", LiquidOptics::default()));
    let prop_ids = prop_material_rows().map(|m| table.push(m));
    let [(_, crate_p), _, (_, boulder_p)] = prop_prefabs_from_ids(prop_ids);

    // 2.4 m deep sunlit pond (`2 x 2 x 1` chunks, `z = 8..32` at 0.10 m voxels) with a solid stone
    // pier wall at `x in 20..28`, `y in -24..32`, `z < 42`.
    let world = World::generate(
        ChunkExtent::new([-1, -1, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 8 || ((20..28).contains(&v[0]) && (-24..32).contains(&v[1]) && v[2] < 42) {
                stone
            } else if v[2] < 32 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    while sync_now(&mut gpu, &world)
        .expect("pond fits")
        .pending_chunks
        > 0
    {}

    let sun = SkyBody {
        direction: Vec3::new(0.18, 0.88, 0.44).normalize().to_array(),
        illuminance: [36.0, 32.0, 26.0],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = SkyBody {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sky = Sky::new(sun, moon);

    // Step ticks 0..19 at 8 x 8 so lavapipe only pays full 160 x 90 shading and entity pass on the
    // final frame (`filter: false` has no temporal history, and the `512 x 512` wave field is
    // resolution-independent across `set_sizes`).
    let mut frame = Frame::new(&device, &queue, 8, 8);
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
    frame.set_sky(Some(sky));
    frame.set_liquid(&LiquidParams::default());
    frame.set_dt(1.0 / 60.0);

    let mut bw = BodyWorld::default();
    let _ = bw.spawn(
        BodyKind::Prop,
        Arc::clone(&crate_p),
        &world.materials(),
        Fixed3([-14 * FIXED_ONE, 8 * FIXED_ONE, 33 * FIXED_ONE]),
        quat_q30_from_axis_angle([0, 1, 0], 6_000),
    );
    assert!(bw.spawn_with_id(
        BodyId(2),
        BodyKind::Prop,
        Arc::clone(&boulder_p),
        &world.materials(),
        (
            Fixed3([4 * FIXED_ONE, 0, 35 * FIXED_ONE]),
            QUAT_Q30_IDENTITY
        ),
        (Fixed3([0, 0, -120]), [0; 3]),
    ));

    let camera = flythrough::camera_looking_at([-16.0, -48.0, 50.0], [6.0, 4.0, 30.0]);
    let mut walkers = flythrough::entities::Walkers::default();
    let vs = world.voxel_size();
    let light = LightSettings::default();
    for tick in 0..20 {
        bw.step(&world);
        let waves: Vec<svet_render::WaveImpulse> = bw
            .drain_water_impulses()
            .iter()
            .map(|imp| water_impulse_to_wave(imp, vs, 60.0, 1.0 / 60.0))
            .collect();
        if !waves.is_empty() {
            frame.push_wave_impulses(&waves);
        }
        if tick == 19 {
            frame.prepare_entities();
            frame.set_sizes(
                [WAVE_GOLDEN_W, WAVE_GOLDEN_H],
                [WAVE_GOLDEN_W, WAVE_GOLDEN_H],
            );
            walkers.bodies.sync_from(&bw, true);
            let _ = flythrough::entities::feed(
                &mut walkers,
                &world,
                camera.position.to_array(),
                &mut frame,
            );
        }
        frame.render_once(&gpu, &camera, &light);
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_wave_golden("water_waves_splash.png", &img);
}
