//! Plan 0167 Phase 6: lavapipe `320 x 180` golden pinning `--source crystals` at the spawn atrium
//! (`CrystalCaveSource`, seed 1), showing paired whole glowing (`CRYSTAL..=SAPPHIRE`) and whole
//! `TRANSLUCENT` (`crystal sheath..=sapphire sheath`) Naica mega-beams and rosettes across all
//! seven hues under the locked hue-keeping tone map. `SVET_BLESS=1` rewrites the golden.

use flythrough::crystals::{CrystalCaveSource, SPAWN};
use flythrough::path::CRYSTALS;
use flythrough::test_support as support;
use support::{
    HEIGHT, WIDTH, assert_golden, bake_around, bins_covering, software_device, sync_now,
};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::glam::Vec3;
use svet_render::settings::{UpscalerChoice, VolumetricQuality};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, Profile, RenderSettings,
    wgpu,
};
use svet_world::{ChunkExtent, World};

/// `crystals_atrium.png`: `--source crystals` spawn atrium (seed 1, first key of `--path crystals`)
/// showing whole glowing and whole translucent paired Naica crystals across all seven hues under
/// the hue-keeping tone map (`<= 10 s` on lavapipe).
#[test]
fn crystals_atrium_golden() {
    let source = CrystalCaveSource::new(1);
    let table = flythrough::crystals_materials();
    let extent = ChunkExtent::new([0, -1, -1], [3, 2, 2]);
    let world = World::generate(extent, &source, &table);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool.max(64 << 20)) else {
        return;
    };
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()));
    cfg.budget_bytes = (128 << 20).max(pool);
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(SPAWN);
    while sync_now(&mut gpu, &world)
        .expect("atrium fits the mirror")
        .pending_chunks
        > 0
    {}

    let mut s = RenderSettings::profile(Profile::Floor);
    s.lighting.lamp = false;
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: 1e-4,
        max: 4.0,
        ..AutoExposure::instant()
    });
    s.volumetrics = VolumetricQuality::Off;
    s.upscaler = UpscalerChoice::Off;

    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.apply_settings(&s);
    frame.set_dt(1.0 / 60.0);
    frame.reset_exposure();

    bake_around(&mut gpu, &mut frame, &world, [96, 32, 32], 1, 16);
    let pose = CRYSTALS.sample(0.0);
    let camera = Camera {
        position: Vec3::from(pose.eye),
        yaw: pose.yaw_deg.to_radians(),
        pitch: pose.pitch_deg.to_radians(),
        vfov: 70f32.to_radians(),
    };
    for _ in 0..12 {
        frame.render_once(&gpu, &camera, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    assert_golden("crystals_atrium.png", &img);

    let bins = bins_covering(&img, 0.02);
    let saturated = img
        .chunks_exact(4)
        .filter(|p| {
            let hi = p[0].max(p[1]).max(p[2]);
            let lo = p[0].min(p[1]).min(p[2]);
            hi >= 96 && hi - lo >= 48
        })
        .count();
    println!(
        "crystals_atrium.png: bins(>=2%) {bins}, vivid chromatic pixels {saturated}/{}",
        WIDTH * HEIGHT
    );
    assert!(
        bins >= 3,
        "expected structured cavern + crystals, got {bins} bins"
    );
    assert!(
        saturated >= 1500,
        "expected vivid multi-hue crystals under hue-keeping tone map, got {saturated} px"
    );
}
