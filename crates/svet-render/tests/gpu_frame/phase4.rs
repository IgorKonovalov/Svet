//! Plan 0218 Phase 4 white-box GPU tests: non-walking pass module slimming, shared
//! `LIGHT_MODULES` `wgpu::ShaderModule`, bounded `History::dig_held` ring, and `BindCache::KEEP =
//! 64` retention across 16-frame intermittent idle gaps.

use std::sync::Arc;

use super::{camera, device, floor, mirrored};
use svet_render::settings::{Grass, Lighting};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameSetters;
use svet_render::{
    Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, Weather, WeatherState, wgpu,
};
use svet_world::lod::{ClipChunk, ClipCoord};

/// Plan 0218 Phase 4 Done-when (a): `P_WATER_WAVE`, `P_FALL_MAP_CLOSE`, `P_FALL_MAP_SCATTER`, and
/// `P_PROBE_BLEND` omit `WALK_WGSL` and `MIRROR_WGSL`, while their paired walking passes retain
/// both.
#[test]
fn non_walking_passes_drop_walk_and_mirror() {
    for slim in [
        "water wave",
        "fall map close",
        "fall map scatter",
        "probe_blend",
    ] {
        assert_eq!(
            svet_render::internals::pass_links_walk_and_mirror(slim),
            (false, false),
            "`{slim}` must link neither WALK_WGSL nor MIRROR_WGSL"
        );
    }
    for walking in ["water bathy", "fall map trace", "probe_trace"] {
        assert_eq!(
            svet_render::internals::pass_links_walk_and_mirror(walking),
            (true, true),
            "`{walking}` must retain WALK_WGSL and MIRROR_WGSL"
        );
    }
}

/// Plan 0218 Phase 4 Done-when (a): building all `LIGHT_MODULES` specialization variants
/// parses/creates `1` shared `wgpu::ShaderModule` (`>= 7` fewer module parses), and `probe_trace`
/// + walk-free `probe_blend` compile and run on the GPU without validation errors.
#[test]
#[ignore = "soak"]
fn light_variants_share_one_shader_module_and_probe_blend_runs_walk_free() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, 64, 64);
    let m0 = svet_render::debug::shader_modules_created();
    let p0 = svet_render::debug::compute_pipelines_created();
    let built = svet_render::internals::build_all_light_variants(&frame);
    let m_delta = svet_render::debug::shader_modules_created() - m0;
    let p_delta = svet_render::debug::compute_pipelines_created() - p0;
    println!("LIGHT_MODULES variants built={built}, pipelines={p_delta}, shader_modules={m_delta}");
    assert!(
        built >= 8 && p_delta == built as u64,
        "expected >= 8 fresh LIGHT_MODULES pipelines on new Frame, got built={built}, p_delta={p_delta}"
    );
    assert_eq!(
        m_delta, 1,
        "all {built} LIGHT_MODULES variants must share 1 wgpu::ShaderModule, got {m_delta}"
    );
    assert!(
        p_delta.saturating_sub(m_delta) >= 7,
        "shared LIGHT_MODULES must save >= 7 module parses, saved {}",
        p_delta.saturating_sub(m_delta)
    );

    // Exercise `probe_trace` + walk-free `probe_blend` on the GPU inside a validation scope.
    let gpu = mirrored(&device, &queue);
    frame.set_lighting(Lighting {
        lamp: true,
        lamp_bounce: true,
        ..Lighting::default()
    });
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let p = frame.params(&gpu, &camera(), &LightSettings::at_eye());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut enc, &gpu, &p, None);
    queue.submit([enc.finish()]);
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "probe_trace + walk-free probe_blend produced validation error"
    );
}

/// Plan 0218 Phase 4 Done-when (b): `MAX_EDITS + 8` (`72`) staggered carves within `17` frames
/// keep `History::dig_held.len() <= MAX_EDITS` (`64`), retaining the `MAX_EDITS` newest boxes and
/// expiring them cleanly once `17` edit-free frames pass.
#[test]
fn staggered_carves_bound_dig_held_to_max_edits_newest_boxes() {
    const MAX_EDITS: usize = 64;
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::new(&device, &queue, 32, 32);
    let cam = camera();
    let light = LightSettings::default();

    // Feed `MAX_EDITS + 8 = 72` carves staggered across 12 frames (6 carves/frame, all < 17
    // frames old so none has expired yet).
    let total = MAX_EDITS + 8;
    let mut next_id = 0i32;
    for _frame_idx in 0..12 {
        for _ in 0..6 {
            frame.invalidate([next_id, 0, 0], [next_id, 1, 1]);
            next_id += 1;
        }
        let p = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, None);
        queue.submit([enc.finish()]);
        frame.advance();
        assert!(
            svet_render::debug::dig_held_boxes(&frame).len() <= MAX_EDITS,
            "dig_held exceeded MAX_EDITS during staggered carves"
        );
    }
    assert_eq!(next_id as usize, total);

    let held = svet_render::debug::dig_held_boxes(&frame);
    assert_eq!(held.len(), MAX_EDITS);
    let expected_aabbs: Vec<[[i32; 3]; 2]> =
        (8..total as i32).map(|i| [[i, 0, 0], [i, 1, 1]]).collect();
    let got_aabbs: Vec<[[i32; 3]; 2]> = held.iter().map(|&(aabb, _)| aabb).collect();
    assert_eq!(
        got_aabbs, expected_aabbs,
        "dig_held must retain the exact MAX_EDITS newest boxes in arrival order"
    );

    // After 17 edit-free frames (`DIG_HOLD_FADE`), all retained boxes expire to 0.
    for _ in 0..17 {
        let p = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, None);
        queue.submit([enc.finish()]);
        frame.advance();
    }
    assert!(
        svet_render::debug::dig_held_boxes(&frame).is_empty(),
        "dig_held must expire all boxes after DIG_HOLD_FADE edit-free frames"
    );
}

/// Plan 0218 Phase 4 Done-when (c): intermittent passes (`sky` LUTs, `subvoxel`, `fall_map`,
/// `far_sun`) incur `0` `BindCache` recreations across `16`-frame idle gaps (`KEEP = 64`).
#[test]
fn intermittent_passes_incur_zero_bind_cache_recreations_across_16_frame_idle_gaps() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = floor();
    let rock = 1u16;
    world.insert_clip(
        ClipCoord::new(1, [0, 0, 0]),
        Arc::new(ClipChunk::Uniform(rock)),
    );
    world.insert_clip(
        ClipCoord::new(3, [0, 0, 0]),
        Arc::new(ClipChunk::Uniform(rock)),
    );

    let switch_t = [128.0_f32, 256.0, 512.0, f32::MAX, f32::MAX, 1024.0];
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 64 << 20,
            clip_window: 4,
            clip_records: 64,
            clip_quads: 1 << 15,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_far(3, switch_t);
    {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
    }

    let mut frame = Frame::new(&device, &queue, 64, 64);
    let mut settings = frame.settings();
    settings.grass = Grass::On;
    frame.apply_settings(&settings);
    frame.set_grass_materials(&[rock]);
    frame.set_far_field(true, switch_t);
    let mut rain = Weather::default();
    rain.set_state_immediate(WeatherState::rain());
    frame.set_weather(&rain);
    let sun_a = [0.3, -0.4, 0.866];
    frame.set_sky(Some(Sky::new(
        Body::sun(sun_a),
        Body::moon(sun_a.map(|c| -c)),
    )));

    let cam = camera();
    let light = LightSettings::default();
    // Warm up both history parities and drain initial `FallMap` / `far_sun` / `subvoxel`
    // (including incremental `subvoxel_clear`) / `sky` LUT work so every intermittent pass has
    // populated `BindCache` before the 16-frame idle gap.
    for i in 0..18 {
        if i == 2 {
            frame.invalidate([8, 8, 12], [15, 15, 19]);
        }
        let p = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, None);
        queue.submit([enc.finish()]);
        frame.advance();
    }

    // Run 16 consecutive idle frames where `sky` LUTs, `subvoxel_fill`, `fall_map_trace/close/
    // scatter`, and `far_sun` all sit idle (0 dirty tiles, still camera, unchanged sun).
    let (bg_before, vw_before) = (
        svet_render::debug::bind_groups_built(&frame),
        svet_render::debug::views_built(&frame),
    );
    for _ in 0..16 {
        let p = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, None);
        queue.submit([enc.finish()]);
        frame.advance();
        assert_eq!(svet_render::debug::sun_term_run(&frame).tiles, 0);
        assert_eq!(
            svet_render::debug::fall_map_stats(&frame).last_dispatched_tiles,
            0
        );
    }

    // Re-trigger all four intermittent passes after the 16-frame gap: turn sun (`sky` LUTs),
    // dirty a near brick (`subvoxel` + `fall_map`), and update clip chunks (`far_sun` + mips).
    let sun_b = [0.45, -0.25, 0.856];
    frame.set_sky(Some(Sky::new(
        Body::sun(sun_b),
        Body::moon(sun_b.map(|c| -c)),
    )));
    frame.invalidate([8, 8, 12], [15, 15, 19]);
    let c1 = ClipCoord::new(1, [1, 0, 0]);
    let c3 = ClipCoord::new(3, [1, 0, 0]);
    world.insert_clip(c1, Arc::new(ClipChunk::Uniform(rock)));
    world.insert_clip(c3, Arc::new(ClipChunk::Uniform(rock)));
    gpu.apply_events(&svet_world::StreamEvents {
        clip_loaded: vec![c1, c3],
        ..Default::default()
    });
    {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).expect("sync updated clip");
        queue.submit([enc.finish()]);
    }
    let p = frame.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut enc, &gpu, &p, None);
    queue.submit([enc.finish()]);
    frame.advance();

    assert!(
        svet_render::debug::sun_term_run(&frame).tiles > 0,
        "far_sun must re-dispatch on updated clip tiles"
    );
    assert!(
        svet_render::debug::fall_map_stats(&frame).last_dispatched_tiles > 0,
        "fall_map must re-dispatch on invalidated brick"
    );
    let bg_after = svet_render::debug::bind_groups_built(&frame);
    let vw_after = svet_render::debug::views_built(&frame);
    assert_eq!(
        (bg_after - bg_before, vw_after - vw_before),
        (0, 0),
        "intermittent passes must incur 0 BindCache recreations across 16-frame idle gap"
    );
}
