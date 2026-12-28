//! `gpu_atoll_golden`: lavapipe `320 x 180` goldens for `--source beach` (`apps/atoll`,
//! Plan 0183 Phase 5): `atoll_shore.png`, `atoll_reef.png` and `atoll_overlook.png` at
//! `12:00` noon under `Profile::Floor`. `SVET_BLESS=1` rewrites them on lavapipe.

use std::sync::Arc;

use flythrough::daylight::Clock;
use flythrough::test_support as support;
use support::{HEIGHT, WIDTH, assert_golden, software_device, sync_now};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::lod::{ClipChunk, ClipCoord, ClipFill, MipRule};
use svet_world::{CHUNK_EDGE, ChunkExtent, StreamConfig, Streamer, VoxelCoord, World, WorldSource};

fn center(v: [i32; 3]) -> [f32; 3] {
    v.map(|c| c as f32 + 0.5)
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

fn beach_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shot: &str,
    manual_ev: Option<f32>,
    filter: bool,
) -> Frame {
    let argv = [
        "--source",
        "beach",
        "--shot",
        shot,
        "--profile",
        "floor",
        "--time",
        "12:00",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("beach flags parse")
        .render_settings();
    s.lighting.exposure = match manual_ev {
        Some(ev) => Exposure::Manual(2.0_f32.powf(ev)),
        None => {
            let Exposure::Auto(auto) = s.lighting.exposure else {
                panic!("beach starts under auto exposure");
            };
            Exposure::Auto(AutoExposure {
                min: auto.min,
                max: auto.max,
                ..AutoExposure::instant()
            })
        }
    };
    // Midday `12:00` tropical beach carries no fog shafts or emissive bloom, and goldens run
    // at native `320 x 180` without FSR 2; skipping unused lavapipe compute pipelines keeps
    // every golden well under 9 s solo while preserving aerial haze and CoarseTrace water.
    s.lighting.filter = filter;
    s.volumetrics = svet_render::settings::VolumetricQuality::Off;
    s.bloom_levels = 0;
    s.upscaler = svet_render::settings::UpscalerChoice::Off;
    let mut frame = Frame::new(device, queue, WIDTH, HEIGHT);
    frame.apply_settings(&s);
    let noon = Clock {
        minutes: 12.0 * 60.0,
        ..Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (atoll::SEA_LEVEL_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    frame.set_sky(Some(media.on(noon.sky((atoll::SEA_LEVEL_Z + 1) as f32))));
    frame.set_dt(1.0 / 60.0);
    frame
}

fn forward_xy(shot: atoll::Shot) -> [f32; 2] {
    let dx = (shot.target[0] - shot.eye[0]) as f32;
    let dy = (shot.target[1] - shot.eye[1]) as f32;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    [dx / len, dy / len]
}

fn populate_frustum_clips(
    world: &World,
    planted: &Arc<atoll::PlantedAtoll>,
    eye: [i32; 3],
    clip_focus: [i32; 3],
    clip_half: i32,
    fwd_xy: [f32; 2],
    specs: &[(u8, i32, i32, i32, f32, f32)],
) {
    let mut wanted = Vec::new();
    for &(level, r, z_lo, z_hi, min_along, max_along) in specs {
        let span = CHUNK_EDGE << level;
        let cc = eye.map(|v| v.div_euclid(span));
        let fc = clip_focus.map(|v| v.div_euclid(span));
        for cz in z_lo..z_hi {
            if (cz - fc[2]).abs() > clip_half {
                continue;
            }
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
                    let max_across = along.max(0.0) * 1.18 + span as f32 * 1.25;
                    if along >= min_along && along <= max_along && across <= max_across {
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

fn render_far_shot(
    shot_name: &str,
    golden_name: &str,
    manual_ev: f32,
    near_rel: ([i32; 3], [i32; 3]),
    switch_t: [f32; 6],
    clip_specs: &[(u8, i32, i32, i32, f32, f32)],
) {
    let base = atoll::AtollSource::standalone(1);
    let shot = base
        .shot(shot_name)
        .unwrap_or_else(|| panic!("seed 1 has {shot_name} shot"));
    let planted = Arc::new(atoll::planted(base));
    let fwd_xy = forward_xy(shot);

    let ec = shot.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let near_off = [
        (fwd_xy[0].round() as i32).clamp(-1, 1),
        (fwd_xy[1].round() as i32).clamp(-1, 1),
    ];
    let near_ext = ChunkExtent::new(
        [
            ec[0] + near_off[0] + near_rel.0[0],
            ec[1] + near_off[1] + near_rel.0[1],
            near_rel.0[2],
        ],
        [
            ec[0] + near_off[0] + near_rel.1[0],
            ec[1] + near_off[1] + near_rel.1[1],
            near_rel.1[2],
        ],
    );
    let clip_focus = [
        shot.eye[0] + (fwd_xy[0] * 1_024.0) as i32,
        shot.eye[1] + (fwd_xy[1] * 1_024.0) as i32,
        atoll::SEA_LEVEL_Z,
    ];
    let world = World::generate(near_ext, &*planted, &atoll::materials());
    populate_frustum_clips(
        &world, &planted, shot.eye, clip_focus, 9, fwd_xy, clip_specs,
    );
    let world = attach_live_water_tint(world, Arc::clone(&planted));

    let pool =
        (flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES).max(160 << 20);
    let Some((device, queue)) = software_device(pool) else {
        return;
    };

    let cfg = GpuWorldConfig {
        budget_bytes: pool,
        clip_window: 20,
        clip_records: 1_536,
        clip_quads: 512 << 10,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(clip_focus));
    gpu.set_far(3, switch_t);
    sync_bounded(&mut gpu, &world, shot_name);

    let mut frame = beach_frame(&device, &queue, shot_name, Some(manual_ev), false);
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
fn atoll_shore_golden() {
    render_far_shot(
        "shore",
        "atoll_shore.png",
        -9.59,
        ([-1, -1, -1], [2, 2, 5]),
        [128.0, 256.0, 640.0, f32::MAX, f32::MAX, 5_600.0],
        &[
            (1, 2, -1, 2, -128.0, 320.0),
            (2, 2, -1, 2, -256.0, 740.0),
            (3, 11, 0, 1, -512.0, 5_800.0),
            (3, 5, -1, 0, -512.0, 2_800.0),
            (3, 11, 1, 2, 1_000.0, 5_600.0),
        ],
    );
}

#[test]
fn atoll_overlook_golden() {
    render_far_shot(
        "overlook",
        "atoll_overlook.png",
        -9.83,
        ([-1, -1, 2], [1, 1, 6]),
        [128.0, 256.0, 640.0, f32::MAX, f32::MAX, 5_000.0],
        &[
            (1, 1, -1, 2, -128.0, 260.0),
            (2, 2, -1, 2, -256.0, 660.0),
            (3, 9, 0, 1, -512.0, 5_100.0),
            (3, 4, -1, 0, -512.0, 2_400.0),
            (3, 9, 1, 2, 1_800.0, 5_100.0),
        ],
    );
}

#[test]
fn atoll_reef_golden() {
    let base = atoll::AtollSource::standalone(1);
    let reef = base.shot("reef").expect("seed 1 has reef shot");
    let planted = Arc::new(atoll::planted(base));
    let rc = reef.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let ext = ChunkExtent::new([rc[0] - 1, rc[1] - 1, -1], [rc[0] + 2, rc[1] + 2, 1]);
    let world = World::generate(ext, &*planted, &atoll::materials());
    let world = attach_live_water_tint(world, Arc::clone(&planted));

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

    let mut frame = beach_frame(&device, &queue, "reef", None, true);
    frame.set_liquid(&svet_render::LiquidParams::wind_waves(
        0.0,
        [0.866, 0.5],
        2.0,
    ));

    let camera = flythrough::camera_looking_at(center(reef.eye), center(reef.target));
    for _ in 0..2 {
        frame.render_once(&gpu, &camera, &LightSettings::at_eye());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_golden("atoll_reef.png", &img);
}
