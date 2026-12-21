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
