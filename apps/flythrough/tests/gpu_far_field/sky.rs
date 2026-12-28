//! Far-field sky horizon and `GpuWorld::set_far` lifecycle tests (Plan 0153 Phase 4b).

use super::*;

/// Plan 0153 Phase 4b (Defect C + Defect A): (1) a sunlit fluted vertical cliff positioned near a
/// 32-voxel `mip 3` boundary facing open air does not self-occlude `far_sky_horizon` down to
/// `COVER_CAP` (0.15) on its vertical wall faces; (2) calling `GpuWorld::set_far` to change level
/// counts resets `SunTerms` layers `1..=3` so `uncomputed > 0` and re-uploaded identical tops are
/// never skipped (`writes_same` does not absorb them).
#[test]
fn far_fluted_vertical_cliff_and_set_far_sun_reset() {
    use svet_render::sky::Sky;
    let source = PlaneBoxSource::new(GROUND)
        // Main cliff at x = 190..320 (2 voxels inside the [160, 192) 32-voxel mip-3 tile),
        // with protruding 6-voxel flutes along Y to stress 4x4 MAX-dilated `level_columns`.
        .with_box([190, -128, 0], [320, 128, 160], GROUND)
        .with_box([184, -48, 0], [190, -32, 160], GROUND)
        .with_box([184, -16, 0], [190, 0, 160], GROUND)
        .with_box([184, 16, 0], [190, 32, 160], GROUND)
        .with_box([184, 48, 0], [190, 64, 160], GROUND);
    let world = World::generate(
        ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
        &source,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-2, -1, -1], [3, 1, 2]),
        MipRule::Half,
        &source,
        4,
    );
    world.generate_clip(
        2,
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    let eye = [0.5f32, 0.5, 64.5];
    let Some((device, queue)) = software_device(64 << 20) else {
        return;
    };
    let switch2 = [64.0, 512.0, f32::MAX, f32::MAX, f32::MAX, 1.0e9];
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        clip_window: 8,
        clip_records: 256,
        clip_quads: 1 << 16,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(2, switch2);
    let sync_all = |gpu: &mut GpuWorld| {
        while svet_render::test_support::sync_now(gpu, &world)
            .expect("the mirror fits")
            .pending_chunks
            > 0
            || svet_render::debug::far_stats(gpu).is_some_and(|s| s.pending > 0)
        {}
    };
    sync_all(&mut gpu);

    let mut frame = Frame::new(&device, &queue, 64, 36);
    frame.set_far_field(true, switch2);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        filter: false,
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        ..svet_render::settings::Lighting::default()
    });
    frame.set_sky(Some(Sky::uniform(1.0)));

    let cam = svet_render::Camera {
        yaw: 0.0,
        pitch: 0.0,
        ..camera_looking_x(eye)
    };
    frame.render_once(&gpu, &cam, &LightSettings::default());
    use svet_render::debug::{
        hit_positions, hit_records, read_rgba16f, read_rgba16u, read_rgba32f, sun_term_books,
        sun_term_causes, sun_term_state, visibility_pair,
    };
    let pos = read_rgba32f(&device, &queue, hit_positions(&frame));
    let info = read_rgba16u(&device, &queue, hit_records(&frame));
    let pair = read_rgba16f(&device, &queue, visibility_pair(&frame));
    let mut wall_sky = Vec::new();
    for ((p, r), g) in pos.iter().zip(&info).zip(&pair) {
        if r[3] & 1 == 0 || (r[3] >> 7) & 7 == 0 || p[3] < switch2[0] + 64.0 {
            continue;
        }
        let n = svet_render::test_support::octa16_normal(r[0], r[1]);
        if (180.0..194.0).contains(&p[0])
            && p[1].abs() < 64.0
            && (20.0..140.0).contains(&p[2])
            && n[0] < -0.6
        {
            wall_sky.push(g[0]);
        }
    }
    let min_sky = wall_sky.iter().copied().fold(f32::INFINITY, f32::min);
    let mean_sky = wall_sky.iter().copied().sum::<f32>() / wall_sky.len().max(1) as f32;
    println!(
        "fluted vertical cliff far sky: {} px, mean {mean_sky:.3}, min {min_sky:.3}",
        wall_sky.len()
    );
    assert!(wall_sky.len() >= 30, "wall px {}", wall_sky.len());
    assert!(
        mean_sky >= 0.42,
        "fluted open vertical cliff mean sky {mean_sky:.3} < 0.42 (self-occluding)"
    );
    assert!(
        min_sky >= 0.30,
        "fluted open vertical cliff min sky {min_sky:.3} < 0.30 (COVER_CAP / mip-3 self-hit)"
    );

    // Part 2 (Defect A): drain SunTerms under sun, then call `GpuWorld::set_far` (2 -> 1) and
    // verify layers 1..=3 reset cleanly (uncomputed > 0, no stale version hash skipping writes).
    let e = 30f32.to_radians();
    frame.set_sky(Some(Sky::new(
        svet_render::sky::Body {
            direction: [e.cos(), 0.0, e.sin()],
            illuminance: [1.0; 3],
            angular_radius: svet_render::sky::SUN_ANGULAR_RADIUS,
        },
        svet_render::sky::Body {
            direction: [-1.0, 0.0, -0.2],
            illuminance: [0.0; 3],
            angular_radius: svet_render::sky::SUN_ANGULAR_RADIUS,
        },
    )));
    frame.drain_sun_terms(&gpu, eye);
    assert_eq!(sun_term_books(&gpu)[1], 0, "all tiles computed after drain");
    let before_causes = sun_term_causes(&gpu);

    let switch1 = [64.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9];
    gpu.set_far(1, switch1);
    let [stale_after, uncomp_after, _] = sun_term_books(&gpu);
    assert!(
        uncomp_after > 0,
        "set_far must reset active far SunTerms to uncomputed (got {uncomp_after})"
    );
    // Plan 0156 Phase 3 retired near_store: there are no near SunTerms tiles to mark stale.
    assert_eq!(stale_after, 0, "near_store is retired (got {stale_after})");
    assert_eq!(
        sun_term_state(&gpu, 2, [192, 0]).0,
        svet_render::debug::SunTileState::Absent,
        "dropped level 2 must be unplaced"
    );
    assert_eq!(
        sun_term_state(&gpu, 1, [192, 0]).0,
        svet_render::debug::SunTileState::NeverComputed,
        "retained level 1 must be NeverComputed"
    );

    sync_all(&mut gpu);
    let after_causes = sun_term_causes(&gpu);
    let new_writes = after_causes.writes[1] - before_causes.writes[1];
    let new_same = after_causes.writes_same[1] - before_causes.writes_same[1];
    println!("after set_far(1) resync: far writes +{new_writes}, writes_same +{new_same}");
    assert!(new_writes > 0, "resync flushed level-1 columns");
    assert_eq!(
        new_same, 0,
        "re-uploaded identical tops after set_far must not be skipped as writes_same"
    );
}
