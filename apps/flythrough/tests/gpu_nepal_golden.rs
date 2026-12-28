//! `gpu_nepal_golden`: lavapipe `320 x 180` goldens for `--source nepal` (`apps/nepal`,
//! Plan 0203 Phase 4): `nepal_tarn.png`, `nepal_amadablam.png` and `nepal_glacier.png` at
//! `14:00` afternoon Himalayan sun under `Profile::Floor` (`base_altitude_m = 4000.0`, 5-level
//! clipmap + `20 km` toroidal `FarSkirt`). `SVET_BLESS=1` rewrites them on lavapipe.

use std::sync::Arc;

use flythrough::daylight::Clock;
use flythrough::test_support as support;
use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::Exposure;
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::lod::{ClipChunk, ClipCoord, ClipFill, MipRule};
use svet_world::{CHUNK_EDGE, ChunkExtent, StreamConfig, Streamer, VoxelCoord, World, WorldSource};

fn center(v: [i32; 3]) -> [f32; 3] {
    v.map(|c| c as f32 + 0.5)
}

fn attach_live_sources<S: WorldSource + Send + Sync + 'static>(
    world: World,
    source: Arc<S>,
) -> Arc<World> {
    let world = world.with_macro_surface_source(Arc::clone(&source));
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
    for _ in 0..96 {
        let stats = sync_now(gpu, world).unwrap_or_else(|e| panic!("{label} mirror sync: {e}"));
        let far_pending = svet_render::debug::far_stats(gpu).map_or(0, |st| st.pending);
        if stats.pending_chunks == 0 && far_pending == 0 {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "{label}: mirror failed to settle within 96 syncs (near pending {}, far {:?})",
        gpu.pending_chunks(),
        svet_render::debug::far_stats(gpu)
    );
}

fn nepal_frame(device: &wgpu::Device, queue: &wgpu::Queue, shot: &str, ev: f32) -> Frame {
    let argv = [
        "--source",
        "nepal",
        "--shot",
        shot,
        "--profile",
        "floor",
        "--time",
        "14:00",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("nepal flags parse")
        .render_settings();
    s.lighting.exposure = Exposure::Manual(2.0_f32.powf(ev));
    // Native `320 x 180` lavapipe goldens disable heavy optional passes (volumetrics, clouds,
    // bloom, FSR 2, a-trous filter) so every test finishes well under 10 s while exercising
    // 10 cm voxels, L1..L5 clipmap, 20 km FarSkirt, 4,000 m aerial haze and turquoise water.
    s.lighting.filter = false;
    s.volumetrics = svet_render::settings::VolumetricQuality::Off;
    s.clouds = svet_render::CloudQuality::Off;
    s.weather = svet_render::WeatherQuality::Off;
    s.bloom_levels = 0;
    s.upscaler = svet_render::settings::UpscalerChoice::Off;

    let mut frame = Frame::new(device, queue, WIDTH, HEIGHT);
    frame.apply_settings(&s);
    let afternoon = Clock {
        minutes: 14.0 * 60.0,
        ..Clock::default()
    };
    let mut sky = afternoon.sky(0.0);
    sky.base_altitude_m = nepal::DATUM_ASL_M as f32;
    let media = flythrough::hud::Media {
        level_z: 0.0,
        mist: None,
        source_mist: None,
        ..flythrough::hud::Media::default()
    };
    frame.set_sky(Some(media.on(sky)));
    frame.set_dt(1.0 / 60.0);
    frame
}

fn forward_xy(shot: nepal::Shot) -> [f32; 2] {
    let dx = (shot.target[0] - shot.eye[0]) as f32;
    let dy = (shot.target[1] - shot.eye[1]) as f32;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    [dx / len, dy / len]
}

fn populate_frustum_clips(
    world: &World,
    planted: &Arc<nepal::PlantedNepal>,
    eye: [i32; 3],
    clip_focus: [i32; 3],
    clip_half: i32,
    fwd_xy: [f32; 2],
    specs: &[(u8, i32, f32, f32)],
) {
    let mut wanted = Vec::new();
    for &(level, r, min_along, max_along) in specs {
        let span = CHUNK_EDGE << level;
        let cc = eye.map(|v| v.div_euclid(span));
        let fc = clip_focus.map(|v| v.div_euclid(span));
        for dy in -r..=r {
            let cy = cc[1] + dy;
            if (cy - fc[1]).abs() > clip_half {
                continue;
            }
            for dx in -r..=r {
                let cx = cc[0] + dx;
                if (cx - fc[0]).abs() > clip_half {
                    continue;
                }
                let wx = cx * span + span / 2 - eye[0];
                let wy = cy * span + span / 2 - eye[1];
                let along = wx as f32 * fwd_xy[0] + wy as f32 * fwd_xy[1];
                let across = (wx as f32 * fwd_xy[1] - wy as f32 * fwd_xy[0]).abs();
                let max_across = along.max(0.0) * 1.15 + span as f32 * 1.35;
                if along < min_along || along > max_along || across > max_across {
                    continue;
                }
                let foot_lo = [cx * span, cy * span];
                let foot_hi = [(cx + 1) * span - 1, (cy + 1) * span - 1];
                let (z_lo, z_hi) = planted.base().footprint_z_bounds(foot_lo, foot_hi);
                let cz0 = (z_lo - 64).div_euclid(span);
                let cz1 = (z_hi + 64).div_euclid(span);
                for cz in cz0..=cz1 {
                    if (cz - fc[2]).abs() <= clip_half {
                        wanted.push(ClipCoord::new(level, [cx, cy, cz]));
                    }
                }
            }
        }
    }
    let built: Vec<_> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4usize)
            .map(|t| {
                let wanted = &wanted;
                s.spawn(move || {
                    wanted
                        .iter()
                        .skip(t)
                        .step_by(4)
                        .map(|&at| {
                            let mut ch = svet_world::layout::Chunk::default();
                            let clip = match planted.coarse_chunk(at, MipRule::Half, &mut ch) {
                                ClipFill::Uniform(m) => ClipChunk::Uniform(m),
                                ClipFill::Cells => ClipChunk::Cells(Box::new(ch)),
                                ClipFill::Unsupported => unreachable!(),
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
    for (at, clip) in built {
        world.insert_clip(at, clip);
    }
}

fn render_nepal_shot(shot_name: &str, golden_name: &str) {
    let base = nepal::NepalSource::standalone(1);
    let shot = base
        .shot(shot_name)
        .unwrap_or_else(|| panic!("nepal shot `{shot_name}` resolves"));
    let fwd_xy = forward_xy(shot);

    let ec = shot.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let near_off = [
        (fwd_xy[0].round() as i32).clamp(-1, 1),
        (fwd_xy[1].round() as i32).clamp(-1, 1),
    ];
    let near_ext = ChunkExtent::new(
        [ec[0] + near_off[0] - 1, ec[1] + near_off[1] - 1, ec[2] - 2],
        [ec[0] + near_off[0] + 1, ec[1] + near_off[1] + 1, ec[2] + 1],
    );
    let clip_focus = [
        shot.eye[0] + (fwd_xy[0] * 512.0) as i32,
        shot.eye[1] + (fwd_xy[1] * 512.0) as i32,
        shot.eye[2],
    ];

    // Overlap CPU world/clip generation with lavapipe pipeline compilation (`GpuWorld` + `Frame`).
    let pool = 128 << 20;
    let switch_t = [96.0, 220.0, 480.0, 1_100.0, 2_400.0, 4_200.0];
    let (world, gpu_setup) = std::thread::scope(|s| {
        let world_handle = s.spawn(move || {
            let planted = Arc::new(nepal::planted(base));
            let world = World::generate(near_ext, &*planted, &nepal::materials());
            populate_frustum_clips(
                &world,
                &planted,
                shot.eye,
                clip_focus,
                5,
                fwd_xy,
                &[
                    (1, 1, -128.0, 260.0),
                    (2, 1, -256.0, 540.0),
                    (3, 2, -512.0, 1_200.0),
                    (4, 2, -1_024.0, 2_500.0),
                    (5, 2, -2_048.0, 4_400.0),
                ],
            );
            attach_live_sources(world, planted)
        });
        let gpu_setup = software_device(pool).map(|(device, queue)| {
            let cfg = GpuWorldConfig {
                budget_bytes: pool,
                clip_window: 12,
                clip_records: 1_024,
                clip_quads: 1 << 20,
                ..GpuWorldConfig::new(MirrorWindow::Fixed(near_ext))
            };
            let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
            gpu.set_focus(VoxelCoord(clip_focus));
            gpu.set_far(5, switch_t);
            let frame = nepal_frame(&device, &queue, shot_name, -9.85);
            (device, queue, gpu, frame)
        });
        (world_handle.join().expect("world setup"), gpu_setup)
    });

    let Some((device, queue, mut gpu, mut frame)) = gpu_setup else {
        return;
    };
    assert!(
        flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES <= pool,
        "{shot_name}: near world exceeds 128 MiB test pool"
    );

    sync_bounded(&mut gpu, &world, shot_name);
    gpu.sync_far_skirt(&world, [shot.eye[0], shot.eye[1]]);

    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_liquid(&svet_render::LiquidParams::default());

    let camera: Camera = flythrough::camera_looking_at(center(shot.eye), center(shot.target));
    frame.render_once(&gpu, &camera, &LightSettings::at_eye());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden(golden_name, &img);
}

#[test]
fn nepal_tarn_golden() {
    render_nepal_shot("tarn", "nepal_tarn.png");
}

#[test]
fn nepal_amadablam_golden() {
    render_nepal_shot("amadablam", "nepal_amadablam.png");
}

#[test]
fn nepal_glacier_golden() {
    render_nepal_shot("glacier", "nepal_glacier.png");
}
