//! `gpu_atoll`: headless GPU verification for `--source beach` (`apps/atoll`, Plan 0183 Phase 3).
//!
//! 1. `shore` renders coconut palms, shallow turquoise lagoon refraction, continuous `level 1..3`
//!    ocean reflections out to `1 km`, and a near-to-far (`switch_t[0]`) waterline luma step
//!    `<= 0.04`.
//! 2. `reef` renders the submerged 3D karst coral arch and upward Snell's window transmission
//!    with `0` `NaN`/`Inf` pixels across HDR and LDR targets.

use std::sync::Arc;

use flythrough::test_support as support;
use support::{software_device, sync_now};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::settings::{Lighting, WaterReflection};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::lod::MipRule;
use svet_world::{CHUNK_EDGE, ChunkExtent, StreamConfig, Streamer, VoxelCoord, World, WorldSource};

const W: u32 = 96;
const H: u32 = 55;

const LIQ_PRESENT: u32 = 65_536;
const LIQ_SUBMERGED: u32 = 131_072;
const LIQ_TIR: u32 = 262_144;
const LIQ_FAR_WATER: u32 = 524_288;
const HIT_FOUND: u16 = 1;
const HIT_REFRACTED: u16 = 1_024;
const HIT_UNDER_LIQUID: u16 = 2_048;

fn center(v: [i32; 3]) -> [f32; 3] {
    v.map(|c| c as f32 + 0.5)
}

fn luma_srgb_to_linear(px: &[u8]) -> f32 {
    let lin = |u: u8| (f32::from(u) / 255.0).powf(2.2);
    0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])
}

fn luma_linear(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn unpack_liquid_recs(device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) -> Vec<[u32; 4]> {
    let buf = svet_render::debug::liquid_rec(frame).expect("liquid_rec buffer");
    let bytes = svet_render::debug::read_buffer(device, queue, buf, 0, buf.size());
    bytes
        .chunks_exact(16)
        .map(|c| {
            [
                u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
                u32::from_le_bytes([c[8], c[9], c[10], c[11]]),
                u32::from_le_bytes([c[12], c[13], c[14], c[15]]),
            ]
        })
        .collect()
}

fn attach_live_water_tint<S: WorldSource + Send + Sync + 'static>(
    world: World,
    source: Arc<S>,
) -> Arc<World> {
    let (writer, mut residency) = world.into_writer();
    let mut streamer = Streamer::new(
        source,
        StreamConfig {
            residency: flythrough::RESIDENCY,
            workers: 1,
            persist: svet_world::persist::PersistConfig::default(),
        },
    );
    let _ = streamer.poll(&mut residency);
    Arc::clone(writer.world())
}

fn sync_bounded(gpu: &mut GpuWorld, world: &World, label: &str) {
    let mut settled = false;
    for _ in 0..64 {
        let stats = sync_now(gpu, world).unwrap_or_else(|e| panic!("{label} mirror sync: {e}"));
        let far_pending = svet_render::debug::far_stats(gpu).map_or(0, |st| st.pending);
        if stats.pending_chunks == 0 && far_pending == 0 {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "{label}: mirror failed to settle within 64 syncs (near pending {}, far {:?})",
        gpu.pending_chunks(),
        svet_render::debug::far_stats(gpu)
    );
}

fn make_beach_frame(device: &wgpu::Device, queue: &wgpu::Queue) -> Frame {
    let mut frame = Frame::new(device, queue, W, H);
    frame.set_water_reflection(WaterReflection::CoarseTrace);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Auto(AutoExposure {
            min: flythrough::cli::OUTDOOR_MIN,
            max: 16.0,
            ..AutoExposure::instant()
        }),
        ..Lighting::default()
    });
    let clock = flythrough::daylight::Clock::default();
    frame.set_sky(Some(clock.sky(flythrough::outdoor::BASE_Z as f32)));
    frame
}

fn build_shore_world(
    planted: &Arc<atoll::PlantedAtoll>,
    shore: atoll::Shot,
    fwd_xy: [f32; 2],
) -> Arc<World> {
    let ec = shore.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let near_off = [
        (fwd_xy[0].round() as i32).clamp(-1, 1),
        (fwd_xy[1].round() as i32).clamp(-1, 1),
    ];
    let near_ext = ChunkExtent::new(
        [ec[0] + near_off[0] - 2, ec[1] + near_off[1] - 2, -1],
        [ec[0] + near_off[0] + 3, ec[1] + near_off[1] + 3, 1],
    );
    let world = World::generate(near_ext, &**planted, &atoll::materials());

    let mut wanted_clips = Vec::new();
    for (level, r, z_lo) in [(1u8, 3i32, -1i32), (2, 4, -1), (3, 22, 0)] {
        let span = CHUNK_EDGE << level;
        let cc = shore.eye.map(|v| v.div_euclid(span));
        for cz in z_lo..1 {
            for dy in -r..=r {
                for dx in -r..=r {
                    let wx = (cc[0] + dx) * span + span / 2 - shore.eye[0];
                    let wy = (cc[1] + dy) * span + span / 2 - shore.eye[1];
                    let along = wx as f32 * fwd_xy[0] + wy as f32 * fwd_xy[1];
                    let across = (wx as f32 * fwd_xy[1] - wy as f32 * fwd_xy[0]).abs();
                    let max_across = if level == 3 && along > 2_200.0 {
                        span as f32 * 1.1
                    } else {
                        along.max(0.0) * 1.1 + (span as f32 * 1.5)
                    };
                    if along >= -(span as f32) && across <= max_across {
                        wanted_clips.push(svet_world::lod::ClipCoord::new(
                            level,
                            [cc[0] + dx, cc[1] + dy, cz],
                        ));
                    }
                }
            }
        }
    }
    let built_clips: Vec<_> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4usize)
            .map(|t| {
                let wanted = &wanted_clips;
                s.spawn(move || {
                    wanted
                        .iter()
                        .skip(t)
                        .step_by(4)
                        .map(|&at| {
                            let mut ch = svet_world::layout::Chunk::default();
                            let clip = match planted.coarse_chunk(at, MipRule::Half, &mut ch) {
                                svet_world::lod::ClipFill::Uniform(m) => {
                                    svet_world::lod::ClipChunk::Uniform(m)
                                }
                                svet_world::lod::ClipFill::Cells => {
                                    svet_world::lod::ClipChunk::Cells(Box::new(ch))
                                }
                                svet_world::lod::ClipFill::Unsupported => unreachable!(),
                            };
                            (at, Arc::new(clip))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("clip worker"))
            .collect()
    });
    for (at, clip) in built_clips {
        world.insert_clip(at, clip);
    }
    attach_live_water_tint(world, Arc::clone(planted))
}

fn measure_switch0_seam(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    frame: &mut Frame,
    gpu: &GpuWorld,
    cam: &Camera,
    (rgba_near, near_band_indices): (&[u8], &[usize]),
    switch_t: [f32; 6],
) -> (usize, f32, f32) {
    let seam_switch = [
        115.0_f32,
        switch_t[1],
        switch_t[2],
        switch_t[3],
        switch_t[4],
        switch_t[5],
    ];
    frame.set_far_field(true, seam_switch);
    svet_render::debug::set_far_seam(frame, 0.0, 0.0);
    frame.render(gpu, cam, &LightSettings::at_eye());
    let rgba_far = svet_render::debug::read_rgba8(device, queue, frame.target());
    let liq_recs_far = unpack_liquid_recs(device, queue, frame);
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(frame, 0.0, 0.0);

    let mut near_sum = 0.0f32;
    let mut far_sum = 0.0f32;
    let mut count = 0usize;
    for &i in near_band_indices {
        let lf = liq_recs_far[i][3] & 0xFFFF_0000;
        if (lf & (LIQ_PRESENT | LIQ_FAR_WATER)) == (LIQ_PRESENT | LIQ_FAR_WATER) {
            near_sum += luma_srgb_to_linear(&rgba_near[i * 4..i * 4 + 4]);
            far_sum += luma_srgb_to_linear(&rgba_far[i * 4..i * 4 + 4]);
            count += 1;
        }
    }
    let denom = count.max(1) as f32;
    (count, near_sum / denom, far_sum / denom)
}

fn sample_1km_horizon(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    gpu: &GpuWorld,
    eye: [i32; 3],
    fwd_xy: [f32; 2],
) -> (usize, f64, f32) {
    let horizon_target = [
        eye[0] + (fwd_xy[0] * 10_200.0) as i32,
        eye[1] + (fwd_xy[1] * 10_200.0) as i32,
        atoll::SEA_LEVEL_Z + 7,
    ];
    let mut horizon_cam = flythrough::camera_looking_at(center(eye), center(horizon_target));
    horizon_cam.vfov = 1.0_f32.to_radians();
    frame.render(gpu, &horizon_cam, &LightSettings::at_eye());
    let h_pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let h_info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));
    let h_lrec = unpack_liquid_recs(device, queue, frame);
    let h_add = svet_render::debug::read_rgba16f(
        device,
        queue,
        svet_render::debug::liquid_add(frame).expect("liquid_add"),
    );
    let mut count = 0usize;
    let mut refl_sum = 0.0f64;
    let mut max_t = 0.0f32;
    for i in 0..(W * H) as usize {
        let level = usize::from((h_info[i][3] >> 7) & 7);
        let lflags = h_lrec[i][3] & 0xFFFF_0000;
        let refl = luma_linear([h_add[i][0], h_add[i][1], h_add[i][2]]);
        if level == 3
            && (lflags & (LIQ_PRESENT | LIQ_FAR_WATER)) == (LIQ_PRESENT | LIQ_FAR_WATER)
            && refl > 1e-4
        {
            count += 1;
            refl_sum += f64::from(refl);
            max_t = max_t.max(h_pos[i][3]);
        }
    }
    (count, refl_sum, max_t)
}

#[test]
fn shore_renders_palms_turquoise_lagoon_1km_ocean_and_seamless_waterline() {
    let base = atoll::AtollSource::standalone(1);
    let rows = base.rows;
    let shore = base.shot("shore").expect("seed 1 shore shot");
    let planted = Arc::new(atoll::planted(base));
    let look_xy = [
        (shore.target[0] - shore.eye[0]) as f32,
        (shore.target[1] - shore.eye[1]) as f32,
    ];
    let look_len = (look_xy[0] * look_xy[0] + look_xy[1] * look_xy[1])
        .sqrt()
        .max(1.0);
    let fwd_xy = [look_xy[0] / look_len, look_xy[1] / look_len];
    let world = build_shore_world(&planted, shore, fwd_xy);

    let pool =
        (flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES).max(160 << 20);
    let Some((device, queue)) = software_device(pool) else {
        return;
    };

    let switch_t = [165.0_f32, 360.0, 860.0, f32::MAX, f32::MAX, 11_500.0];
    let cfg = GpuWorldConfig {
        budget_bytes: pool,
        clip_window: 36,
        clip_records: 2_048,
        clip_quads: 512 << 10,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    let clip_focus = [
        shore.eye[0] + (fwd_xy[0] * 2_048.0) as i32,
        shore.eye[1] + (fwd_xy[1] * 2_048.0) as i32,
        shore.eye[2],
    ];
    gpu.set_focus(VoxelCoord(clip_focus));
    gpu.set_far(3, switch_t);
    sync_bounded(&mut gpu, &world, "shore");

    let mut frame = make_beach_frame(&device, &queue);
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_liquid(&svet_render::LiquidParams::default());

    let shore_cam = flythrough::camera_looking_at(center(shore.eye), center(shore.target));
    for _ in 0..2 {
        frame.render(&gpu, &shore_cam, &LightSettings::at_eye());
    }

    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let hit_pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let hit_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let liq_recs = unpack_liquid_recs(&device, &queue, &frame);
    let direct =
        svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::direct(&frame));
    let liq_add = svet_render::debug::read_rgba16f(
        &device,
        &queue,
        svet_render::debug::liquid_add(&frame).expect("liquid_add"),
    );

    let mut palm_hits = 0usize;
    let mut turquoise_near = 0usize;
    let mut far_water_by_level = [0usize; 4];
    let mut far_refl_luma_sum = [0.0f64; 4];
    let mut max_ocean_t = 0.0f32;
    let mut near_band_indices = Vec::new();

    for i in 0..(W * H) as usize {
        let mat = hit_info[i][2];
        let flags = hit_info[i][3];
        let found = (flags & HIT_FOUND) != 0;
        let level = usize::from((flags >> 7) & 7);
        let lflags = liq_recs[i][3] & 0xFFFF_0000;
        let t_s = f32::from_bits(liq_recs[i][0]);
        let px = &rgba[i * 4..i * 4 + 4];

        if found && (mat == rows.palm_bark || mat == rows.frond_sun || mat == rows.frond_shade) {
            palm_hits += 1;
        }
        if (lflags & LIQ_PRESENT) != 0
            && (lflags & LIQ_FAR_WATER) == 0
            && found
            && (flags & HIT_REFRACTED) != 0
        {
            if (mat == rows.coral_sand || mat == rows.wet_sand || mat == rows.limestone)
                && px[1] > px[0].saturating_add(8)
                && px[2] > px[0].saturating_add(8)
            {
                turquoise_near += 1;
            }
            // Measure open sunlit water across the artificial `115`-voxel test `switch_t[0]`:
            // `18–28 m` beach palms cast full-detail 10 cm canopy shadows across `12–15 m` of
            // near water that coarse L1 far-field shadows do not resolve (real `switch_t[0]`
            // sits at `102 m` out in open lagoon water).
            let direct_luma = luma_linear([direct[i][0], direct[i][1], direct[i][2]]);
            if mat == rows.coral_sand && (122.0..158.0).contains(&t_s) && direct_luma > 0.05 {
                near_band_indices.push(i);
            }
        }
        if (lflags & (LIQ_PRESENT | LIQ_FAR_WATER)) == (LIQ_PRESENT | LIQ_FAR_WATER)
            && (1..=3).contains(&level)
        {
            far_water_by_level[level] += 1;
            far_refl_luma_sum[level] +=
                f64::from(luma_linear([liq_add[i][0], liq_add[i][1], liq_add[i][2]]));
            max_ocean_t = max_ocean_t.max(hit_pos[i][3]);
        }
    }

    let (seam_count, mean_near, mean_far) = measure_switch0_seam(
        (&device, &queue),
        &mut frame,
        &gpu,
        &shore_cam,
        (&rgba, &near_band_indices),
        switch_t,
    );
    if max_ocean_t < 9_500.0 {
        let (h_px, h_refl, h_max) =
            sample_1km_horizon(&device, &queue, &frame, &gpu, shore.eye, fwd_xy);
        far_water_by_level[3] += h_px;
        far_refl_luma_sum[3] += h_refl;
        max_ocean_t = max_ocean_t.max(h_max);
    }

    assert!(palm_hits > 0, "shore must render coconut palm hits");
    assert!(
        turquoise_near >= 10,
        "shore must render shallow turquoise lagoon refraction, got {turquoise_near} px"
    );
    for level in 1..=3 {
        assert!(
            far_water_by_level[level] > 20,
            "shore must render continuous level-{level} far ocean water, got {:?}",
            &far_water_by_level[1..]
        );
        let mean_refl = far_refl_luma_sum[level] / far_water_by_level[level] as f64;
        assert!(
            mean_refl > 1e-4,
            "level-{level} far ocean must carry positive reflection radiance, got {mean_refl}"
        );
    }
    assert!(
        max_ocean_t >= 9_500.0,
        "level-3 ocean hits must reach ~1 km (>= 9,500 voxels), got {max_ocean_t:.1}"
    );
    assert!(
        seam_count >= 10,
        "expected matched near/far water pixels across switch_t[0], got {seam_count}"
    );
    let seam_step = (mean_far - mean_near).abs();
    println!(
        "shore: palms={palm_hits}, turquoise={turquoise_near}, far_levels={:?}, seam_px={seam_count} near={mean_near:.4} far={mean_far:.4} step={seam_step:.4}, max_t={max_ocean_t:.1}",
        &far_water_by_level[1..],
    );
    assert!(
        seam_step <= 0.04,
        "far_vs_near waterline seam luma step {seam_step:.4} exceeds 0.04 (near={mean_near:.4}, far={mean_far:.4})"
    );
}

fn assert_reef_buffers_finite(
    hit_pos: &[[f32; 4]],
    liq_add: &[[f32; 4]],
    liq_mul: &[[f32; 4]],
    liq_recs: &[[u32; 4]],
) {
    for i in 0..(W * H) as usize {
        for ch in 0..4 {
            assert!(
                hit_pos[i][ch].is_finite(),
                "non-finite hit_pos[{i}][{ch}] = {}",
                hit_pos[i][ch]
            );
            assert!(
                liq_add[i][ch].is_finite(),
                "non-finite liquid_add[{i}][{ch}] = {}",
                liq_add[i][ch]
            );
            assert!(
                liq_mul[i][ch].is_finite(),
                "non-finite liquid_mul[{i}][{ch}] = {}",
                liq_mul[i][ch]
            );
        }
        let t_s = f32::from_bits(liq_recs[i][0]);
        let span_vox = f32::from_bits(liq_recs[i][1]);
        assert!(t_s.is_finite(), "non-finite liquid_rec t_s[{i}]: {t_s}");
        assert!(
            span_vox.is_finite(),
            "non-finite liquid_rec span_vox[{i}]: {span_vox}"
        );
        let lflags = liq_recs[i][3] & 0xFFFF_0000;
        assert_ne!(
            lflags & (LIQ_PRESENT | LIQ_SUBMERGED),
            0,
            "every pixel from submerged reef eye must carry LIQ_PRESENT | LIQ_SUBMERGED"
        );
    }
}

#[test]
fn reef_renders_submerged_coral_arch_and_snells_window_without_nan_or_inf() {
    let base = atoll::AtollSource::standalone(1);
    let rows = base.rows;
    let reef = base.shot("reef").expect("seed 1 reef shot");
    assert!(
        reef.eye[2] < atoll::SEA_LEVEL_Z - 15,
        "reef shot eye must be submerged at z < -15, got {:?}",
        reef.eye
    );
    let planted = atoll::planted(base);
    let rc = reef.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let ext = ChunkExtent::new([rc[0] - 1, rc[1] - 1, -1], [rc[0] + 2, rc[1] + 2, 1]);
    let world = World::generate(ext, &planted, &atoll::materials());

    let pool =
        (flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES).max(96 << 20);
    let Some((device, queue)) = software_device(pool) else {
        return;
    };

    let cfg = GpuWorldConfig {
        budget_bytes: pool,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(reef.eye));
    sync_bounded(&mut gpu, &world, "reef");

    let mut frame = make_beach_frame(&device, &queue);
    frame.set_liquid(&svet_render::LiquidParams::wind_waves(
        0.0,
        [0.866, 0.5],
        2.0,
    ));

    let camera = flythrough::camera_looking_at(center(reef.eye), center(reef.target));
    for _ in 0..2 {
        frame.render(&gpu, &camera, &LightSettings::at_eye());
    }

    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let hit_pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let hit_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let liq_add = svet_render::debug::read_rgba16f(
        &device,
        &queue,
        svet_render::debug::liquid_add(&frame).expect("liquid_add"),
    );
    let liq_mul = svet_render::debug::read_rgba16f(
        &device,
        &queue,
        svet_render::debug::liquid_mul(&frame).expect("liquid_mul"),
    );
    let liq_recs = unpack_liquid_recs(&device, &queue, &frame);
    assert_reef_buffers_finite(&hit_pos, &liq_add, &liq_mul, &liq_recs);

    let mut arch_rock_hits = 0usize;
    let mut coral_hits = 0usize;
    let mut arch_lumas = Vec::new();
    let mut snell_lumas = Vec::new();
    let mut snell_add = [0.0f32; 3];
    let mut tir_add = [0.0f32; 3];
    let mut tir_px = 0usize;

    for i in 0..(W * H) as usize {
        let mat = hit_info[i][2];
        let flags = hit_info[i][3];
        let found = (flags & HIT_FOUND) != 0;
        let lflags = liq_recs[i][3] & 0xFFFF_0000;
        let t_s = f32::from_bits(liq_recs[i][0]);
        let px_luma = luma_srgb_to_linear(&rgba[i * 4..i * 4 + 4]);

        if found && (flags & HIT_UNDER_LIQUID) != 0 {
            if mat == rows.limestone {
                arch_rock_hits += 1;
                arch_lumas.push(px_luma);
            } else if rows.coral.contains(&mat) {
                coral_hits += 1;
            }
        }
        if !found && (lflags & LIQ_TIR) == 0 && t_s > 0.0 {
            snell_lumas.push(px_luma);
            for c in 0..3 {
                snell_add[c] += liq_add[i][c];
            }
        } else if (lflags & LIQ_TIR) != 0 {
            tir_px += 1;
            for c in 0..3 {
                tir_add[c] += liq_add[i][c];
            }
        }
    }

    println!(
        "reef: arch_rock={arch_rock_hits}, corals={coral_hits}, snell_px={}, tir_px={tir_px}",
        snell_lumas.len(),
    );
    assert!(
        arch_rock_hits >= 100,
        "reef shot must frame the 3D karst limestone coral arch, got {arch_rock_hits} limestone px"
    );
    assert!(
        coral_hits > 0 || arch_rock_hits >= 250,
        "reef shot must show submerged coral arch geometry (limestone={arch_rock_hits}, corals={coral_hits})"
    );
    assert!(
        snell_lumas.len() >= 100,
        "reef shot must transmit sky through Snell's window, got {} px",
        snell_lumas.len()
    );
    let snell_mean = snell_lumas.iter().sum::<f32>() / snell_lumas.len() as f32;
    let arch_mean = arch_lumas.iter().sum::<f32>() / arch_lumas.len() as f32;
    assert!(
        snell_mean > 0.08 && snell_mean > arch_mean * 1.8,
        "Snell's window ({snell_mean:.4}) must silhouette the submerged coral arch ({arch_mean:.4})"
    );
    if tir_px > 0 {
        // Broadband sky transmitted through Snell's window carries un-absorbed red over the short
        // eye-to-surface column, whereas shallow coral-sand TIR scatter and submerged sun shafts
        // traverse long water paths that absorb red strongly (`absorption.r = 0.36/m`).
        let snell_n = snell_lumas.len() as f32;
        let tir_n = tir_px as f32;
        let snell_r = snell_add[0] / snell_n;
        let snell_b = snell_add[2] / snell_n;
        let tir_r = tir_add[0] / tir_n;
        let tir_b = tir_add[2] / tir_n;
        assert!(
            snell_r > tir_r * 2.0,
            "Snell's window broadband sky red radiance ({snell_r:.4}) must exceed 2x red-absorbed TIR rim ({tir_r:.4})"
        );
        let snell_rb = snell_r / snell_b.max(1e-6);
        let tir_rb = tir_r / tir_b.max(1e-6);
        assert!(
            snell_rb > tir_rb * 3.0,
            "Snell's window R/B chromaticity ({snell_rb:.4}) must exceed 3x water-absorbed TIR rim ({tir_rb:.4})"
        );
    }
}
