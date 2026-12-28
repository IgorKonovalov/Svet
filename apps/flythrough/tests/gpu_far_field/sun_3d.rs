//! Plan 0156 Phase 2 (ADR-0122): unified 3D sun shadows on level-1 arches, cliffs and open
//! lake bands, and `Profile::Portable` half-res bilateral sun visibility (`4a`).

use super::*;

fn assert_arch_cliff_shadows(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    cam: &svet_render::Camera,
    label: &str,
) {
    frame.reset_history();
    frame.render_once(gpu, cam, &LightSettings::default());
    use svet_render::debug::{
        hit_positions, hit_records, read_rgba16f, read_rgba16u, read_rgba32f, visibility_pair,
    };
    let pos = read_rgba32f(device, queue, hit_positions(frame));
    let info = read_rgba16u(device, queue, hit_records(frame));
    let pair = read_rgba16f(device, queue, visibility_pair(frame));
    let (mut lake_lit, mut under_arch_lit, mut arch_deck_shadow, mut cliff_shadow) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for ((p, r), g) in pos.iter().zip(&info).zip(&pair) {
        if r[3] & 1 == 0 || p[2].abs() > 1.5 || ((r[3] >> 7) & 7) != 1 {
            continue;
        }
        let v = g[1];
        if (108.0..220.0).contains(&p[0]) && (-110.0..-58.0).contains(&p[1]) {
            lake_lit.push(v);
        }
        if (224.0..254.0).contains(&p[0]) && (-26.0..26.0).contains(&p[1]) {
            under_arch_lit.push(v);
        }
        if (148.0..178.0).contains(&p[0]) && (-24.0..24.0).contains(&p[1]) {
            arch_deck_shadow.push(v);
        }
        if (130.0..210.0).contains(&p[0]) && (64.0..124.0).contains(&p[1]) {
            cliff_shadow.push(v);
        }
    }
    println!(
        "{label}: lake_lit={} under_arch_lit={} arch_deck_shadow={} cliff_shadow={}",
        lake_lit.len(),
        under_arch_lit.len(),
        arch_deck_shadow.len(),
        cliff_shadow.len()
    );
    assert!(
        lake_lit.len() >= 12
            && under_arch_lit.len() >= 8
            && arch_deck_shadow.len() >= 12
            && cliff_shadow.len() >= 12,
        "{label}: missing sample pixels"
    );
    assert!(
        lake_lit.iter().all(|&v| v >= 0.85),
        "{label}: azimuth lake-band strip detected: min={:.3}",
        lake_lit.iter().copied().fold(f32::INFINITY, f32::min)
    );
    assert!(
        under_arch_lit.iter().all(|&v| v >= 0.85),
        "{label}: level-1 ground under arch not sunlit: min={:.3}",
        under_arch_lit.iter().copied().fold(f32::INFINITY, f32::min)
    );
    assert!(
        arch_deck_shadow.iter().all(|&v| v <= 0.02),
        "{label}: cast shadow of arch deck leaked: max={:.3}",
        arch_deck_shadow
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max)
    );
    assert!(
        cliff_shadow.iter().all(|&v| v <= 0.02),
        "{label}: cast shadow of cliff leaked: max={:.3}",
        cliff_shadow
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max)
    );
}

/// Plan 0156 Phase 2 (ADR-0122): a level-1 arch and canyon cliff cast true 3D shadows on a
/// flat ground and open lake strip (slant sunlight passes under the arch deck with `>= 0.85`
/// visibility, cast shadows behind the deck and cliff read `<= 0.02`, zero azimuth lake-band
/// strips), and `Profile::Portable` half-res bilateral sun visibility preserves clean shadows
/// without edge bleed.
#[test]
fn level1_arch_cliff_3d_shadows_and_portable_half_res() {
    let Some((device, queue)) = software_device(96 << 20) else {
        return;
    };
    let src = PlaneBoxSource::new(GROUND)
        .with_box([220, -48, 44], [260, 48, 60], GROUND)
        .with_box([220, -48, 0], [260, -32, 44], GROUND)
        .with_box([220, 32, 0], [260, 48, 44], GROUND)
        .with_box([220, 56, 0], [260, 140, 80], GROUND);
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 1]),
        &src,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -1, -1], [3, 2, 2]),
        MipRule::Half,
        &src,
        2,
    );
    let switch = [96.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9];
    let eye = [0.5, 16.0, 28.0];
    let cfg = GpuWorldConfig {
        budget_bytes: 96 << 20,
        clip_window: 6,
        clip_records: 256,
        clip_quads: 512 << 10,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(1, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    let mut frame = Frame::new(&device, &queue, 96, 54);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    let el = 35f32.to_radians();
    let sun_dir = [el.cos(), 0.0, el.sin()];
    let body = |direction, illuminance| svet_render::sky::Body {
        direction,
        illuminance,
        angular_radius: svet_render::sky::SUN_ANGULAR_RADIUS,
    };
    frame.set_sky(Some(svet_render::sky::Sky {
        altitude_zero_z: 0.0,
        ..svet_render::sky::Sky::new(body(sun_dir, [1.0; 3]), body([-1.0, 0.0, -0.2], [0.0; 3]))
    }));
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        filter: false,
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        ..svet_render::settings::Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let cam = svet_render::Camera {
        position: svet_render::glam::Vec3::from([0.5, 0.0, 32.0]),
        yaw: 0.0,
        pitch: -0.18,
        vfov: 0.95,
    };

    assert_arch_cliff_shadows(&device, &queue, &gpu, &mut frame, &cam, "full-res");

    // Portable half-res bilateral sun visibility (`4a`, ADR-0122).
    let mut ps = svet_render::RenderSettings::profile(svet_render::Profile::Portable);
    ps.upscaler = svet_render::settings::UpscalerChoice::Off;
    ps.scale = svet_render::settings::RenderScale::One;
    ps.lighting.lamp = false;
    ps.lighting.filter = false;
    ps.lighting.exposure = svet_render::exposure::Exposure::Manual(1.0);
    frame.apply_settings(&ps);
    assert_arch_cliff_shadows(&device, &queue, &gpu, &mut frame, &cam, "portable-half-res");
}
