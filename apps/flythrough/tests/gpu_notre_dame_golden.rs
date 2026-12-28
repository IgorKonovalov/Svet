//! `gpu_notre_dame_golden`: deterministic lavapipe `320 x 180` golden stills for
//! `--source notre-dame` (`Plan 0179 Phases 3 and 5`):
//! - `north_rose_bounded_rig_golden` (`< 9 s` gate test on lavapipe): bounded `96`-chunk
//!   sunless North Rose + north-transept stone reveal rig at `12:00` noon (`notre_dame_north_rose.png`).
//! - `parvis_full_golden` and `nave_full_golden` (marked `#[ignore = "soak"]` for full
//!   multi-hundred-chunk cathedral extents on lavapipe).
//!
//! `SVET_BLESS=1` writes the blessed PNGs under `apps/flythrough/tests/golden/` (Phase 5);
//! prior to blessing, every test still proves `0.0000 %` bit-identical lavapipe determinism
//! across repeated renders.

use flythrough::daylight::Clock;
use flythrough::test_support as support;
use support::{HEIGHT, WIDTH, assert_golden, golden_path, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::{
    BakeSettings, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu,
};
use svet_world::{ChunkExtent, VoxelCoord, World};

/// Compact `80`-chunk North Transept + North Rose slice (`x in [1280, 1536)`, `y in [320, 576)`,
/// `z in [320, 640)`) enclosing the `12.9 m` cobalt North Rose and north-transept reveals.
const NORTH_ROSE_EXTENT: ([i32; 3], [i32; 3]) = ([20, 5, 5], [24, 9, 10]);

/// Full West Front + Nave slice (`[-1, -4, -1] .. [10, 4, 11]`) for soak `parvis`/`nave` stills.
const PARVIS_NAVE_EXTENT: ([i32; 3], [i32; 3]) = ([-1, -4, -1], [10, 4, 11]);

fn center(v: [i32; 3]) -> [f32; 3] {
    v.map(|c| c as f32 + 0.5)
}

fn sync_bounded(gpu: &mut GpuWorld, world: &World, label: &str) {
    for _ in 0..128 {
        if sync_now(gpu, world)
            .unwrap_or_else(|e| panic!("{label}: mirror sync {e}"))
            .pending_chunks
            == 0
        {
            return;
        }
    }
    panic!("{label}: GpuWorld mirror sync did not converge");
}

fn notre_dame_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shot: &str,
    minutes: f64,
    manual_exposure: f32,
) -> (Frame, svet_render::RenderSettings) {
    let argv = [
        "--source",
        "notre-dame",
        "--shot",
        shot,
        "--profile",
        "floor",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("notre-dame flags parse")
        .render_settings();
    s.lighting.exposure = Exposure::Manual(manual_exposure);
    s.lighting.filter = false;
    s.volumetrics = svet_render::settings::VolumetricQuality::Off;
    s.bloom_levels = 0;
    s.upscaler = svet_render::settings::UpscalerChoice::Off;

    let mut frame = Frame::new(device, queue, WIDTH, HEIGHT);
    frame.apply_settings(&s);
    let clock = Clock {
        minutes,
        ..Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    frame.set_sky(Some(media.on(clock.sky(notre_dame::PARVIS_Z as f32))));
    frame.set_dt(1.0 / 60.0);
    (frame, s)
}

fn check_or_bless(name: &str, rgba_a: &[u8], rgba_b: Option<&[u8]>) {
    if let Some(b) = rgba_b {
        assert_eq!(
            rgba_a, b,
            "{name}: lavapipe render was not bit-identical across fresh reset"
        );
    }
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") || golden_path(name).exists() {
        assert_golden(name, rgba_a);
    }
}

/// Gate test (`< 9 s` on lavapipe): renders deterministic `320 x 180` sunless `north-rose`
/// still with baked cobalt sky bleed onto north-transept stone reveals.
#[test]
fn north_rose_bounded_rig_golden() {
    let source = notre_dame::NotreDameSource::standalone(1);
    let table = notre_dame::materials();
    let world = World::generate(
        ChunkExtent::new(NORTH_ROSE_EXTENT.0, NORTH_ROSE_EXTENT.1),
        &source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };
    let (mut frame, s) = notre_dame_frame(&device, &queue, "north-rose", 12.0 * 60.0, 0.45);
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([1416, 420, 460]));
    sync_bounded(&mut gpu, &world, "north-rose-golden");

    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &world,
            ChunkExtent::new([21, 7, 6], [24, 9, 9]),
            &BakeSettings {
                brick_samples: 8,
                ..BakeSettings::default()
            },
            &mut |_| {},
        )
        .expect("north-rose golden bake runs");
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let north = source.shot("north-rose").expect("north-rose shot");
    let cam = flythrough::camera_looking_at(center([1416, 360, 440]), center(north.target));

    let render_fresh = |frame: &mut Frame| -> Vec<u8> {
        frame.reset_history();
        frame.set_frame_index(0);
        frame.render_once(&gpu, &cam, &LightSettings::default());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        svet_render::debug::read_rgba8(&device, &queue, frame.target())
    };
    let rgba_a = render_fresh(&mut frame);
    let rgba_b = (!golden_path("notre_dame_north_rose.png").exists()
        && std::env::var("SVET_BLESS").as_deref() != Ok("1"))
    .then(|| render_fresh(&mut frame));
    let blue_dominant = rgba_a
        .chunks_exact(4)
        .filter(|p| p[2] > p[0].saturating_add(16) && p[2] > 40)
        .count();
    assert!(
        blue_dominant >= 400,
        "north-rose golden missing cobalt stained-glass / sky-bleed pixels ({blue_dominant})"
    );
    check_or_bless("notre_dame_north_rose.png", &rgba_a, rgba_b.as_deref());
}

/// Soak golden (`> 10 s` on lavapipe): full `1,056`-chunk West Front `parvis` still at `15:30`.
#[test]
#[ignore = "soak"]
fn parvis_full_golden() {
    let source = notre_dame::NotreDameSource::standalone(1);
    let table = notre_dame::materials();
    let world = World::generate(
        ChunkExtent::new(PARVIS_NAVE_EXTENT.0, PARVIS_NAVE_EXTENT.1),
        &source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };
    let (mut frame, s) = notre_dame_frame(&device, &queue, "parvis", 15.5 * 60.0, 0.20);
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    let parvis = source.shot("parvis").expect("parvis shot");
    gpu.set_focus(VoxelCoord(parvis.eye));
    sync_bounded(&mut gpu, &world, "parvis-golden");

    let cam = flythrough::camera_looking_at(center(parvis.eye), center(parvis.target));
    let render_fresh = |frame: &mut Frame| -> Vec<u8> {
        frame.reset_history();
        frame.set_frame_index(0);
        frame.render_once(&gpu, &cam, &LightSettings::default());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        svet_render::debug::read_rgba8(&device, &queue, frame.target())
    };
    let rgba_a = render_fresh(&mut frame);
    let rgba_b = (!golden_path("notre_dame_parvis.png").exists()
        && std::env::var("SVET_BLESS").as_deref() != Ok("1"))
    .then(|| render_fresh(&mut frame));
    check_or_bless("notre_dame_parvis.png", &rgba_a, rgba_b.as_deref());
}

/// Soak golden (`> 10 s` on lavapipe): full `1,056`-chunk interior `nave` still at `15:30`.
#[test]
#[ignore = "soak"]
fn nave_full_golden() {
    let source = notre_dame::NotreDameSource::standalone(1);
    let table = notre_dame::materials();
    let world = World::generate(
        ChunkExtent::new(PARVIS_NAVE_EXTENT.0, PARVIS_NAVE_EXTENT.1),
        &source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };
    let (mut frame, s) = notre_dame_frame(&device, &queue, "nave", 15.5 * 60.0, 0.55);
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    let nave = source.shot("nave").expect("nave shot");
    gpu.set_focus(VoxelCoord(nave.eye));
    sync_bounded(&mut gpu, &world, "nave-golden");
    support::bake_around(&mut gpu, &mut frame, &world, nave.eye, 0, 8);

    let cam = flythrough::camera_looking_at(center(nave.eye), center(nave.target));
    let render_fresh = |frame: &mut Frame| -> Vec<u8> {
        frame.reset_history();
        frame.set_frame_index(0);
        frame.render_once(&gpu, &cam, &LightSettings::default());
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        svet_render::debug::read_rgba8(&device, &queue, frame.target())
    };
    let rgba_a = render_fresh(&mut frame);
    let rgba_b = (!golden_path("notre_dame_nave.png").exists()
        && std::env::var("SVET_BLESS").as_deref() != Ok("1"))
    .then(|| render_fresh(&mut frame));
    check_or_bless("notre_dame_nave.png", &rgba_a, rgba_b.as_deref());
}
