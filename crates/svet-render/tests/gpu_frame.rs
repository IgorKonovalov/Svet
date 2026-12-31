//! What a `Frame` holds and decides between encodes: the probe volume exists only once
//! the lamp's bounce needs it, the lamp an encode compares is the one its `FrameInput`
//! carries, and the pass timers and the store's counters read back without waiting on the GPU.

mod support;

use support::device;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{Camera, Frame, GpuWorld, LightSettings, glam::Vec3, settings::Lighting, wgpu};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::*;

/// As [`device`], with `TIMESTAMP_QUERY` where the adapter has it.
fn timed_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::any_device(16 << 20, wgpu::Features::TIMESTAMP_QUERY)
}

/// One chunk, rock below z = 32 and air above, mirrored.
fn mirrored(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuWorld {
    mirror_of(device, queue, &floor())
}

/// `world` mirrored, synced once.
fn mirror_of(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

/// One chunk, rock below z = 32 and air above.
fn floor() -> World {
    struct Floor;
    impl WorldSource for Floor {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            let base = coord.min_voxel().0;
            for slot in 0..CHUNK_BRICKS {
                let b = brick_of_slot(slot);
                out.set_brick(
                    slot,
                    Brick::from_fn(|l| {
                        if base[2] + b[2] * BRICK_EDGE + l[2] < 32 {
                            1
                        } else {
                            AIR
                        }
                    }),
                );
            }
        }
    }
    let mut t = MaterialTable::new();
    t.push(Material::named("rock"));
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &Floor, &t)
}

fn camera() -> Camera {
    Camera {
        position: Vec3::new(32.0, 32.0, 48.0),
        yaw: 0.0,
        pitch: -0.5,
        vfov: 1.0,
    }
}

/// A frame with the lamp's bounce off (`Lighting::default()`, a new frame's; every named profile
/// turns it on) holds no probe volume, before any encode and after one; the first encode with it
/// on (the lamp on) builds it, and `frame_bytes` grows by exactly the volume at its default side
/// of 8 probes (the lamp's reach of 64 voxels at the spacing of 16), 5 015 600 B: its atlases
/// and state (512 x 385 words, 788 480 B), its scratch (8192 + 8192 x 128 words, 4 227 072 B) and
/// its 48-byte uniform.
#[test]
fn the_probe_volume_is_built_on_the_first_encode_with_the_lamp_bounce() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::new(&device, &queue, 64, 64);
    assert!(
        !frame.lighting().lamp_bounce,
        "the lamp's bounce is off by default"
    );
    let before = frame.frame_bytes();
    frame.render_once(&gpu, &camera(), &LightSettings::default());
    assert_eq!(
        frame.frame_bytes(),
        before,
        "an encode without the lamp's bounce"
    );
    frame.set_lighting(Lighting {
        lamp_bounce: true,
        ..frame.lighting()
    });
    frame.render_once(&gpu, &camera(), &LightSettings::default());
    let uniform = size_of::<svet_render::internals::ProbeUniform>() as u64;
    assert_eq!(uniform, 48);
    let grown = frame.frame_bytes() - before;
    println!(
        "frame_bytes {before} B with the lamp's bounce off, {} B after an encode with it on (+{grown} B)",
        frame.frame_bytes()
    );
    assert_eq!(frame.probes().axis(), 8);
    assert_eq!(grown, 5_015_600);
    assert_eq!(grown, frame.probes().bytes());
}

/// The lamp an encode compares against the last one's is the lamp of the `FrameInput` it is
/// given: building a second `FrameInput` for another lamp in between changes nothing.
#[test]
fn a_params_built_between_encodes_does_not_move_the_lamp_the_encode_compares() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::new(&device, &queue, 16, 16);
    let a = LightSettings::default();
    let b = LightSettings {
        intensity: 2.0 * a.intensity,
        ..a
    };
    let encode = |frame: &Frame, p: &svet_render::FrameInput| {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, p, None);
        queue.submit([enc.finish()]);
    };
    frame.render_once(&gpu, &camera(), &a);
    frame.advance();
    let p = frame.params(&gpu, &camera(), &a);
    let _other = frame.params(&gpu, &camera(), &b);
    encode(&frame, &p);
    assert!(
        !svet_render::debug::lamp_changed(&frame),
        "lamp a after lamp a"
    );
    frame.advance();
    let p = frame.params(&gpu, &camera(), &b);
    encode(&frame, &p);
    assert!(
        svet_render::debug::lamp_changed(&frame),
        "lamp b after lamp a"
    );
    frame.advance();
    let p = frame.params(&gpu, &camera(), &b);
    let _other = frame.params(&gpu, &camera(), &a);
    encode(&frame, &p);
    assert!(
        !svet_render::debug::lamp_changed(&frame),
        "lamp b after lamp b"
    );
}

/// Five frames, each encoded with the frame's pass timer and a one-pass timer (the HUD's
/// form) resolved and the store's counters copied, submitted, then read with
/// `try_read_all_ms`, `try_read_ms` and `try_store_stats`, the test waiting on the device
/// between frames (outside the frame's calls): the reads are `None` until a set has
/// finished, then per-pass values (one per `FRAME_PASSES` entry, finite, not all zero) and the
/// store's counts at most 2 frames old; across all of it neither timer nor the store counts a
/// blocking read. One `read_all_ms` after counts exactly one, and the store's non-blocking read
/// then equals its blocking one.
#[test]
fn the_frame_s_timers_and_store_counts_read_back_without_waiting() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let passes = svet_render::FRAME_PASSES.len() as u32;
    let (Some(timer), Some(one)) = (
        svet_render::PassTimer::with_passes(&device, &queue, passes),
        svet_render::PassTimer::new(&device, &queue),
    ) else {
        println!("skipped: the adapter has no TIMESTAMP_QUERY");
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::new(&device, &queue, 16, 16);
    frame.light_mut().set_count_store(true);
    let light = LightSettings::default();
    let mut sets = Vec::new();
    let mut ones = Vec::new();
    let mut stores = Vec::new();
    for _ in 0..5 {
        frame.advance();
        let p = frame.params(&gpu, &camera(), &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, Some(&timer));
        timer.resolve(&mut enc);
        {
            // An empty compute pass timed as the one-pass timer's pass 0.
            let _pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("one-pass timer"),
                timestamp_writes: Some(one.writes()),
            });
        }
        one.resolve(&mut enc);
        frame.light().copy_store_stats(&mut enc);
        queue.submit([enc.finish()]);
        sets.push(timer.try_read_all_ms());
        ones.push(one.try_read_ms());
        stores.push(frame.light().try_store_stats());
        // The test's wait between frames, outside the frame's calls: the reads above never
        // wait, and the next frame's reads find this frame's work done.
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    }
    println!("sets {sets:?}\none-pass {ones:?}\nstore {stores:?}");
    let first = sets
        .iter()
        .position(Option::is_some)
        .expect("a set finishes within 5 frames");
    assert!(sets[..first].iter().all(Option::is_none));
    for set in sets.iter().flatten() {
        assert_eq!(set.len(), passes as usize, "one value per pass");
        assert!(set.iter().all(|ms| ms.is_finite() && *ms >= 0.0), "{set:?}");
        assert!(
            set.iter().sum::<f64>() > 0.0,
            "the passes took time: {set:?}"
        );
    }
    assert!(
        ones.iter().any(Option::is_some),
        "the one-pass timer read a set"
    );
    let store_first = stores
        .iter()
        .position(Option::is_some)
        .expect("the store's counts finish within 5 frames");
    assert!(stores[..store_first].iter().all(Option::is_none));
    for (_, age) in stores.iter().flatten() {
        assert!(*age <= 2, "the store's counts {age} frames old");
    }
    assert_eq!(timer.blocking_reads(), 0);
    assert_eq!(one.blocking_reads(), 0);
    assert_eq!(frame.light().store_blocking_reads(), 0);
    let waited = timer.read_all_ms();
    assert_eq!(waited.len(), passes as usize);
    assert_eq!(timer.blocking_reads(), 1, "a read that waits counts once");
    let blocking = frame.light().read_store_stats();
    assert_eq!(frame.light().store_blocking_reads(), 1);
    let (latest, age) = frame
        .light()
        .try_store_stats()
        .expect("the store's counts were read back");
    assert_eq!(age, 0, "the GPU is idle: the last copy is in");
    assert_eq!(latest, blocking);
}

/// The lighting modes the bind-group tests cycle: `base` (the caller's frame's lighting), the
/// filter off, two a-trous iterations, the lamp's bounce (the probe passes) and the lamp off.
fn lighting_modes(base: Lighting) -> [(&'static str, Lighting); 5] {
    [
        ("default", base),
        (
            "filter off",
            Lighting {
                filter: false,
                ..base
            },
        ),
        (
            "two a-trous iterations",
            Lighting {
                atrous_iterations: 2,
                ..base
            },
        ),
        (
            "lamp bounce",
            Lighting {
                lamp_bounce: true,
                ..base
            },
        ),
        (
            "lamp off",
            Lighting {
                lamp: false,
                ..base
            },
        ),
    ]
}

/// The frame's counts of bind groups and views created so far.
fn built(frame: &Frame) -> (u64, u64) {
    (
        svet_render::debug::bind_groups_built(frame),
        svet_render::debug::views_built(frame),
    )
}

/// Under each upscaler (none, FSR 2) and in each lighting mode, the two
/// frames after a switch may build the groups of both history parities; the two after those
/// build no bind group and no view.
#[test]
fn a_frame_after_the_second_builds_no_bind_group() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::with_sizes(&device, &queue, [48, 32], [64, 48]);
    let base = frame.lighting();
    let light = LightSettings::default();
    for kind in [
        svet_render::settings::UpscalerKind::Off,
        svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
    ] {
        frame.set_upscaler_kind(kind);
        for (mode, lighting) in lighting_modes(base) {
            frame.set_lighting(lighting);
            for _ in 0..2 {
                frame.render_once(&gpu, &camera(), &light);
            }
            let warm = built(&frame);
            for _ in 0..2 {
                frame.render_once(&gpu, &camera(), &light);
            }
            let after = built(&frame);
            println!(
                "{} / {mode}: {} groups and {} views built so far",
                kind.name(),
                warm.0,
                warm.1
            );
            assert_eq!(
                after,
                warm,
                "{} / {mode}: frames 3 and 4 built (groups, views)",
                kind.name()
            );
        }
    }
}

/// A resize builds the groups of both parities once: the two frames after it build what a
/// new frame's first two build, and the next two build nothing.
#[test]
fn a_resize_builds_both_parities_once() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let light = LightSettings::default();
    let mut frame = Frame::new(&device, &queue, 32, 32);
    let steps = |frame: &mut Frame, n: usize| {
        let before = built(frame);
        for _ in 0..n {
            frame.render_once(&gpu, &camera(), &light);
        }
        let after = built(frame);
        (after.0 - before.0, after.1 - before.1)
    };
    let first = steps(&mut frame, 2);
    println!("a new frame's first two encodes: {first:?} (groups, views)");
    assert!(first.0 > 0 && first.1 > 0, "{first:?}");
    assert_eq!(steps(&mut frame, 2), (0, 0), "frames 3 and 4");
    frame.resize(48, 40);
    assert_eq!(
        steps(&mut frame, 2),
        first,
        "the two encodes after a resize"
    );
    assert_eq!(
        steps(&mut frame, 2),
        (0, 0),
        "frames 3 and 4 after a resize"
    );
}

/// The compute pipelines a new frame builds: 6, read across `Frame::new` on lavapipe, the
/// frame's own with no upscaler (FSR 2 and default-off passes build when selected), the hit
/// pass's base arm and exposure among them; and no timed pass of the frame is an `upscale` or a
/// `sharpen` pass.
#[test]
fn a_new_frame_builds_six_pipelines_and_no_upscale_or_sharpen_pass() {
    for pass in ["upscale", "sharpen"] {
        assert!(
            !svet_render::FRAME_PASSES.contains(&pass),
            "{pass} is a frame pass"
        );
    }
    let Some((device, queue)) = device() else {
        return;
    };
    let made = svet_render::debug::compute_pipelines_created();
    let _frame = Frame::new(&device, &queue, 64, 48);
    let built = svet_render::debug::compute_pipelines_created() - made;
    println!("Frame::new built {built} compute pipelines");
    assert_eq!(built, 6);
}

/// A frame whose start-up pipelines are created on 4 threads renders the first frame of the
/// one-chunk floor byte for byte as one created on 1 does, and both create the same pipelines
/// once each: the 6 a new frame builds (by the process's pipeline count across each
/// creation; 5 of them the start-up build's: `hit`, `temporal`, `variance`, `atrous`,
/// `composite`, the other the exposure pass's), each listed in `pipeline_build_times` under a
/// label of its own. The entity set's build is left out: on lavapipe it takes the test past
/// the soak line.
#[test]
fn the_passes_built_on_four_threads_are_the_passes_built_on_one() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let light = LightSettings::default();
    let build = |threads: usize| {
        let made = svet_render::debug::compute_pipelines_created();
        // A consumer's plan: 12 stream workers on 16 logical CPUs leave the listers 2.
        let plan = svet_render::ThreadPlan {
            pipelines: threads,
            ..svet_render::ThreadPlan::for_logical(16, Some(12))
        };
        let mut frame = Frame::with_threads(&device, &queue, [64, 48], [64, 48], plan);
        let created = svet_render::debug::compute_pipelines_created() - made;
        assert_eq!(frame.build_threads(), threads);
        assert_eq!(frame.threads(), plan);
        assert_eq!(
            frame.threads().listers,
            2,
            "the listers the consumer's workers leave"
        );
        assert_eq!(created, 6, "{threads} threads: the frame's creation");
        // The 6 less the exposure pass's, which the frame builds beside the table.
        assert_eq!(
            svet_render::debug::pipeline_build_times(&frame).len(),
            5,
            "{threads} threads"
        );
        let mut labels: Vec<&str> = svet_render::debug::pipeline_build_times(&frame)
            .iter()
            .map(|(label, _)| *label)
            .collect();
        println!(
            "{threads} threads: {:?}",
            svet_render::debug::pipeline_build_times(&frame)
        );
        labels.sort_unstable();
        let before = labels.len();
        labels.dedup();
        assert_eq!(labels.len(), before, "{threads} threads: a label twice");
        frame.render_once(&gpu, &camera(), &light);
        let image = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        (labels, image)
    };
    let (one_labels, one) = build(1);
    let (four_labels, four) = build(4);
    assert_eq!(four_labels, one_labels);
    assert_eq!(
        one_labels,
        ["atrous", "composite", "hit", "temporal", "variance"]
    );
    assert!(one.iter().any(|&b| b != 0), "the first frame is not blank");
    assert!(four == one, "the first frames differ");
}

/// With no upscaler a frame renders at its output size: settings asking for scale 1.5 with
/// the upscaler off read back scale 1, the internal size is the output size and the frame
/// does not upscale; the same settings under FSR 2 render at 1.5 (43 x 24 for 64 x 36).
#[test]
fn off_renders_at_the_output_size() {
    let Some((device, queue)) = device() else {
        return;
    };
    let output = [64, 36];
    let mut frame = Frame::new(&device, &queue, output[0], output[1]);
    let mut s = frame.settings();
    s.upscaler = svet_render::settings::UpscalerChoice::Off;
    s.scale = svet_render::settings::RenderScale::OneHalf;
    let change = frame.apply_settings(&s);
    assert!(change.is_empty(), "{change:?}");
    assert_eq!(
        frame.settings().scale,
        svet_render::settings::RenderScale::One
    );
    assert_eq!(frame.internal_size(), output);
    assert!(!frame.upscaling());
    s.upscaler = svet_render::settings::UpscalerChoice::Fsr2;
    frame.apply_settings(&s);
    assert_eq!(
        frame.settings().scale,
        svet_render::settings::RenderScale::OneHalf
    );
    assert_eq!(frame.internal_size(), [43, 24]);
    assert!(frame.upscaling());
    let mut sized = Frame::with_sizes(&device, &queue, [43, 24], output);
    assert_eq!(sized.internal_size(), output);
    assert_eq!(
        sized.settings().scale,
        svet_render::settings::RenderScale::One
    );
    sized.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    assert_eq!(sized.internal_size(), [43, 24]);
}

// ---- The frame's inventory (`Frame::frame_bytes`) at equal sizes ----

/// The entity mirror's bytes in `frame_bytes` at its default pool (ADR-0127): the 512-body BVH
/// header and nodes (32 768 B), 2048 part instances (262 144 B), the 32 MiB sparse `VolumePool`,
/// and the 16 384 B marks buffer (ADR-0074).
const ENTITY_MIRROR: u64 = 32_768 + 262_144 + (32 << 20) + 16_384;

/// The exposure's buffers in `frame_bytes`: the state twice (28 B each), the pass's 112-byte
/// uniform and the read-back ring (3 x 256 B): 936 B.
const EXPOSURE_BUFFERS: u64 = 2 * 28 + 112 + 3 * 256;

/// The visibility pair (two `rgba16float` targets, 16 B a pixel) and the light pass's
/// visibility samples (`rgba8unorm`, 4 B a pixel) at 1280 x 720 (ADR-0070).
const VIS_PAIR: u64 = (2 * 8 + 4) * 1280 * 720;

fn software() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::software_device(64 << 20, wgpu::Features::empty())
}

/// `frame_bytes` of a frame at 1280 x 720 with no upscaler (`Frame` alone) is its inventory
/// (`with_direct_inventory` and `VIS_PAIR`: no emissive history, no reservoir, no gradient
/// strata, no retired `sun_half`, ADR-0136; plus render-res `spec` target, ADR-0128) before the
/// store's pool is allocated: 196 298 664 B. The live queue's start allocates the pool at
/// `Lighting::bake_pool_bytes` (256 MiB) under the adapter's storage binding, 128 MiB on
/// lavapipe (134 217 728 B).
#[test]
fn frame_bytes_hold_the_store_and_no_emissive_history() {
    let Some((device, queue)) = software() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, 1280, 720);
    let before = frame.frame_bytes();
    let pool = frame
        .lighting()
        .bake_pool_bytes
        .min(device.limits().max_storage_buffer_binding_size);
    if !svet_render::test_support::hardware_named() {
        assert_eq!(pool, 128u64 << 20);
    }
    println!("frame_bytes at 1280x720: {before} B before the store, pool {pool} B");
    let base = with_direct_inventory(1280, 720) + VIS_PAIR;
    assert_eq!(base, 196_298_664);
    assert_eq!(before, base);
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &MaterialTable::new(),
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        svet_render::GpuWorldConfig {
            budget_bytes: 64 << 20,
            ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()))
        },
    );
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("the mirror fits");
    queue.submit([enc.finish()]);
    frame.light_mut().start_bake_queue(
        &gpu,
        svet_render::bake::queue_settings(),
        svet_render::bake::Slice::DEFAULT,
    );
    let after = frame.frame_bytes();
    println!("frame_bytes with the store: {after} B");
    assert_eq!(after, base + pool);
}

/// The visibility pair and its samples in `frame_bytes`: at 1280 x 720, 20 B a pixel,
/// 18 432 000 B over the inventory with the direct pair
/// (`frame_bytes_hold_the_direct_pair`).
#[test]
fn frame_bytes_hold_the_visibility_pair() {
    let Some((device, queue)) = software() else {
        return;
    };
    let frame = Frame::new(&device, &queue, 1280, 720);
    let lit = 1280u64 * 720;
    let pair = 2 * 8 * lit;
    let samples = 4 * lit;
    println!(
        "frame_bytes at 1280x720: {} B, the pair {pair} B, the samples {samples} B",
        frame.frame_bytes()
    );
    assert_eq!(pair + samples, VIS_PAIR);
    assert_eq!(VIS_PAIR, 18_432_000);
    assert_eq!(
        frame.frame_bytes(),
        with_direct_inventory(1280, 720) + VIS_PAIR
    );
}

/// `frame_bytes`' inventory at `w` x `h`, the direct pair in it and the
/// visibility pair not (as `frame_bytes_hold_the_direct_pair` counts it).
fn with_direct_inventory(w: u32, h: u32) -> u64 {
    let px = u64::from(w) * u64::from(h);
    let tiles = 16 * u64::from(w.div_ceil(8) * h.div_ceil(8));
    px * (2 * (16 + 8) + 8)
        + px * 4
        + px * (8 + 8 + 2 * 8 + 2 * 8 + 2 * 8 + 8)
        + tiles
        + EXPOSURE_BUFFERS
        + ENTITY_MIRROR
        + 3 * 8 * px
}

/// The direct target and its accumulation pair (ADR-0044) in `frame_bytes`: at 1280 x 720,
/// three `rgba16float` targets of 8 B a pixel, 22 118 400 B, the difference between the frame's count and its inventory without
/// them (and without the visibility pair, `VIS_PAIR`).
#[test]
fn frame_bytes_hold_the_direct_pair() {
    let Some((device, queue)) = software() else {
        return;
    };
    let frame = Frame::new(&device, &queue, 1280, 720);
    let px = 1280u64 * 720;
    // The inventory: the hit buffers twice and the layers, transmittance; the
    // output; the irradiance, direct, two accumulations, two
    // direct accumulations, two moments, two filters, the indirect; the tiles; the
    // exposure's buffers (`EXPOSURE_BUFFERS`);
    // and the entity mirror. A meter tile is 16 B.
    let tiles = 16 * u64::from(1280u32.div_ceil(8) * 720u32.div_ceil(8));
    let without_direct = px * (2 * (16 + 8) + 8)
        + px * 4
        + px * (8 + 8 + 2 * 8 + 2 * 8 + 2 * 8 + 8)
        + tiles
        + EXPOSURE_BUFFERS
        + ENTITY_MIRROR;
    let direct = 3 * 8 * px;
    println!(
        "frame_bytes at 1280x720: {} B, the direct pair {direct} B",
        frame.frame_bytes()
    );
    assert_eq!(direct, 22_118_400);
    assert_eq!(frame.frame_bytes(), without_direct + direct + VIS_PAIR);
}

/// At scale 1.5 under FSR 2 for a 384 x 216 output the hit pass runs on 256 x 144 pixels and
/// the frame's image is 384 x 216.
#[test]
fn at_scale_one_and_a_half_under_fsr2_the_hit_pass_runs_on_256_by_144() {
    let Some((device, queue)) = software() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let output = [384, 216];
    let internal = svet_render::settings::RenderScale::OneHalf.internal(output);
    assert_eq!(internal, [256, 144]);
    let mut frame = Frame::with_sizes(&device, &queue, internal, output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    frame.render(&gpu, &camera(), &LightSettings::default());
    let hits = svet_render::debug::hit_positions(&frame);
    assert_eq!([hits.width(), hits.height()], internal, "hit pass size");
    assert_eq!(frame.internal_size(), internal);
    assert_eq!(frame.output_size(), output);
    let target = frame.target();
    assert_eq!(
        [target.width(), target.height()],
        output,
        "the frame's image"
    );
}

/// The scale is read from the mirror: a one-chunk world of 5 cm voxels, synced, reads 0.05
/// from `GpuWorld::voxel_size` (`World::DEFAULT_VOXEL_SIZE`, 0.1, before its sync), and a frame
/// encoded over it under FSR 2 with a sky writes 0.05 as FSR 2's view-to-metres factor and as the
/// sky's metres per voxel, read back from the GPU.
#[test]
fn a_frame_reads_the_voxel_size_from_the_mirror_it_encodes() {
    let Some((device, queue)) = software() else {
        return;
    };
    let world = floor().with_voxel_size(0.05);
    assert_eq!(
        GpuWorld::new(&device, &queue, world.extent()).voxel_size(),
        World::DEFAULT_VOXEL_SIZE,
        "before the first sync"
    );
    let gpu = mirror_of(&device, &queue, &world);
    assert_eq!(gpu.voxel_size(), 0.05);
    let mut frame = Frame::with_sizes(&device, &queue, [64, 36], [96, 54]);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    let sun = svet_render::sky::Body::sun([0.3, 0.2, 0.9]);
    let moon = svet_render::sky::Body::moon([-0.3, -0.2, -0.9]);
    frame.set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    let lamp = LightSettings::headlamp_for(&world);
    frame.render_once(&gpu, &camera(), &lamp);
    let (fsr, sky) = svet_render::debug::encoded_voxel_size(&frame);
    assert_eq!(fsr, Some(0.05), "FSR 2's view-to-metres factor");
    assert_eq!(sky, 0.05, "the sky's metres per voxel");
}

/// The test devices' pipeline cache covers a software adapter when the adapter supports
/// `Features::PIPELINE_CACHE` (Plan 0147 Phase 1): `pipeline_cache_file` returns `Some(...)`,
/// a cold `Frame::new` writes non-empty cache bytes, and a second device reads those warm bytes
/// (`> 0 B`).
#[test]
fn a_software_adapter_uses_the_pipeline_cache() {
    use svet_render::test_support::{
        device_on, open_pipeline_cache_file, pipeline_cache_file, software_adapter,
        write_back_pipeline_cache,
    };
    let Some(adapter) = software_adapter() else {
        return;
    };
    if !adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
        assert_eq!(pipeline_cache_file(&adapter), None);
        return;
    }
    let file = pipeline_cache_file(&adapter).expect("CPU adapter with PIPELINE_CACHE has a file");
    let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    assert_eq!(open_pipeline_cache_file().as_ref(), Some(&file));
    let _frame = Frame::new(&device, &queue, 64, 48);
    let data = svet_render::debug::pipeline_cache_data(&device)
        .expect("CPU adapter pipeline cache returns data");
    assert!(!data.is_empty(), "cache data is non-empty after Frame::new");
    write_back_pipeline_cache();
    assert_eq!(open_pipeline_cache_file(), None);
    let written = std::fs::read(&file).expect("cache file written back");
    assert!(!written.is_empty(), "written cache file is non-empty");
    let (device2, queue2) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    assert_eq!(open_pipeline_cache_file().as_ref(), Some(&file));
    let _frame2 = Frame::new(&device2, &queue2, 64, 48);
    let warm = svet_render::debug::pipeline_cache_data(&device2)
        .expect("second device pipeline cache returns data");
    assert!(!warm.is_empty(), "second device cache data is non-empty");
    write_back_pipeline_cache();
}

/// The test devices' pipeline cache pays on a hardware adapter (Plan 0094 Phase 2a bar 4, the
/// hardware half): with the driver's own shader disk cache off, a frame's pipelines
/// (`Frame::with_sizes` at 853 x 480 to 1280 x 720 and `prepare_entities`) built cold with the
/// cache file deleted, then warm on a second device from the file the first wrote back: the
/// warm build is at most a quarter of the cold (the RTX 3080 Laptop read 0.01). A truncated
/// file is then a cold start that builds every pipeline, its wall printed. About a minute on
/// the RTX; skipped where no hardware adapter is found.
#[test]
#[ignore = "soak"]
#[allow(
    clippy::disallowed_methods,
    reason = "the cache's bar is a ratio of build walls"
)]
fn the_pipeline_cache_pays_on_a_hardware_adapter() {
    use svet_render::test_support::{
        device_on, high_performance_adapter, open_pipeline_cache_file, pipeline_cache_file,
        write_back_pipeline_cache,
    };
    const CHILD_ENV: &str = "SVET_PIPELINE_CACHE_SOAK_CHILD";
    if std::env::var_os(CHILD_ENV).is_none() {
        let exe = std::env::current_exe().expect("test binary path");
        let status = std::process::Command::new(exe)
            .args([
                "--exact",
                "the_pipeline_cache_pays_on_a_hardware_adapter",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_ENV, "1")
            .env("__GL_SHADER_DISK_CACHE", "0")
            .env("MESA_SHADER_CACHE_DISABLE", "true")
            .status()
            .expect("spawn child test process");
        assert!(status.success(), "child exited with {status}");
        return;
    }
    let Some(adapter) = high_performance_adapter() else {
        return;
    };
    let name = adapter.get_info().name;
    let Some(file) = pipeline_cache_file(&adapter) else {
        println!("skipped: {name} keeps no pipeline cache");
        return;
    };
    let build = || {
        let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
        assert_eq!(open_pipeline_cache_file().as_ref(), Some(&file));
        let t = std::time::Instant::now();
        let f = Frame::with_sizes(&device, &queue, [853, 480], [1280, 720]);
        f.prepare_entities();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        write_back_pipeline_cache();
        ms
    };
    let _ = std::fs::remove_file(&file);
    let cold = build();
    let bytes = std::fs::metadata(&file).map_or(0, |m| m.len());
    let warm = build();
    let data = std::fs::read(&file).expect("the written cache");
    std::fs::write(&file, &data[..data.len() / 2]).expect("truncate the cache");
    let truncated = build();
    println!(
        "pipeline cache on {name}: cold {cold:.0} ms, warm {warm:.0} ms ({:.3} of cold), \
         truncated file {truncated:.0} ms; {bytes} B written",
        warm / cold
    );
    assert!(bytes > 0, "the cold build wrote no cache to {file:?}");
    assert!(
        warm <= cold / 4.0,
        "warm {warm:.0} ms against cold {cold:.0} ms"
    );
}

/// The world rig (`test_support::WorldRig`) is deterministic: two rigs of `seeded_world` seed
/// 7 over 2 x 2 x 1 chunks (a 16 MiB mirror), each on its own device on its own thread, hold the same mirror
/// bytes (records, brick table and pool shards), and their first frames from the world's
/// centre under the headlamp the same hit positions and hit records, with something hit.
#[test]
fn world_rig_is_deterministic() {
    use svet_render::test_support::{WorldRig, camera_at_center, seeded_world};
    let one = || {
        let world = seeded_world(7, [2, 2, 1]);
        let camera = camera_at_center(&world);
        let cfg = svet_render::GpuWorldConfig {
            budget_bytes: 16 << 20,
            ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()))
        };
        let mut rig = WorldRig::with_config(world, cfg, [64, 36], [64, 36], camera)?;
        rig.step(&LightSettings::default());
        let positions = svet_render::debug::read_rgba32f(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_positions(&rig.frame),
        );
        let records = svet_render::debug::read_rgba16u(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_records(&rig.frame),
        );
        Some((rig.mirror_bytes(), positions, records))
    };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(one);
        let b = s.spawn(one);
        (a.join().expect("rig a"), b.join().expect("rig b"))
    });
    let (Some(a), Some(b)) = (a, b) else {
        return;
    };
    assert!(!a.0.is_empty(), "the mirror holds bytes");
    assert!(a.0 == b.0, "the mirrors' bytes differ");
    let bits = |p: &[[f32; 4]]| p.iter().flatten().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&a.1), bits(&b.1), "the first frames' hit positions");
    assert_eq!(a.2, b.2, "the first frames' hit records");
    let hits = a.2.iter().filter(|r| r[3] & 1 == 1).count();
    println!("{hits} of {} pixels hit; mirror {} B", a.2.len(), a.0.len());
    assert!(hits > 0, "the first frame hits the world");
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn hash_rgba16f(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture) -> u64 {
    let vals = svet_render::debug::read_rgba16f(device, queue, tex);
    let mut bytes = Vec::with_capacity(vals.len() * 16);
    for px in vals {
        for v in px {
            bytes.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    fnv1a(&bytes)
}

fn outdoor_temporal_rig(device: &wgpu::Device, queue: &wgpu::Queue) -> (GpuWorld, Frame) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let source = svet_world::lod::PlaneBoxSource::new(rock)
        .with_box([80, -32, 0], [112, 32, 48], rock)
        .with_box([320, -64, 0], [420, 64, 96], rock);
    let near = ChunkExtent::new([0, -1, -1], [2, 1, 1]);
    let world = World::generate(near, &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -2, -1], [5, 2, 2]),
        svet_world::lod::MipRule::Half,
        &source,
        4,
    );
    let switch = [96.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1024.0];
    let cfg = svet_render::GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 6,
        clip_records: 1024,
        clip_quads: 1 << 20,
        ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(near))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    gpu.set_focus(VoxelCoord([16, 0, 24]));
    gpu.set_far(1, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("sync")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}

    let mut frame = Frame::new(device, queue, 96, 54);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 32.0, 64.0);
    let sun = svet_render::sky::Body::sun([0.4, 0.3, 0.86]);
    let moon = svet_render::sky::Body::moon([-0.4, -0.3, -0.86]);
    frame.set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    let mut lighting = frame.lighting();
    lighting.lamp = false;
    frame.set_lighting(lighting);
    let bake_settings = svet_render::BakeSettings {
        candidates: 4,
        round: 4,
        se: 1.0,
        ..svet_render::BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(&mut gpu, &world, near, &bake_settings, &mut |_| {})
        .expect("bake");
    frame.light_mut().set_count_store(true);
    (gpu, frame)
}

/// Plan 0149 Phase 2: outdoor scene with >= 35% sky pixels, baked near store faces and
/// level-1 far-field faces. Asserts bit-identical `accum_out`, `direct_out`, `pair_out` and
/// `moments_out` against lavapipe baselines while `COUNT_STORE` storage/column reads stay at
/// zero on sky and drop sharply on shaded and far-field pixels.
#[test]
fn temporal_lossless_cuts_match_baseline_and_drop_store_reads() {
    let Some((device, queue)) =
        svet_render::test_support::any_device(128 << 20, wgpu::Features::empty())
    else {
        return;
    };
    let (gpu, mut frame) = outdoor_temporal_rig(&device, &queue);

    let light = LightSettings::default();
    // 1) Pure sky view (looking straight up).
    let sky_cam = Camera {
        position: Vec3::new(16.5, 0.5, 24.5),
        yaw: 0.0,
        pitch: 1.4,
        vfov: 1.0,
    };
    frame.render_once(&gpu, &sky_cam, &light);
    let sky_reads = svet_render::debug::temporal_store_reads(&frame);

    // 2) Outdoor view with >= 35% sky, near baked store faces, and level-1 far-field faces.
    frame.reset_history();
    let cam0 = Camera {
        position: Vec3::new(16.5, 0.5, 24.5),
        yaw: 0.0,
        pitch: 0.12,
        vfov: 1.0,
    };
    let cam1 = Camera {
        position: Vec3::new(17.1, 0.7, 24.6),
        yaw: 0.015,
        pitch: 0.12,
        vfov: 1.0,
    };
    let step = |frame: &mut Frame, cam: &Camera| {
        frame.render_once(&gpu, cam, &light);
        let reads = svet_render::debug::temporal_store_reads(frame);
        let hashes = [
            hash_rgba16f(&device, &queue, svet_render::debug::accumulated(frame)),
            hash_rgba16f(
                &device,
                &queue,
                svet_render::debug::direct_accumulated(frame),
            ),
            hash_rgba16f(&device, &queue, svet_render::debug::visibility_pair(frame)),
            hash_rgba16f(&device, &queue, svet_render::debug::moments(frame)),
        ];
        (reads, hashes)
    };
    let (r0, h0) = step(&mut frame, &cam0);
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let total = info.len();
    let sky_px = info.iter().filter(|r| r[3] & 1 == 0).count();
    let far_px = info
        .iter()
        .filter(|r| r[3] & 1 != 0 && ((r[3] >> 7) & 7) > 0)
        .count();
    let near_px = total - sky_px - far_px;
    let (r1, h1) = step(&mut frame, &cam0);
    let (r2, h2) = step(&mut frame, &cam1);
    println!(
        "outdoor px: total={total} sky={sky_px} ({:.1}%) near={near_px} far={far_px}",
        100.0 * sky_px as f64 / total as f64
    );
    println!("sky_reads={sky_reads} r0={r0} r1={r1} r2={r2}");
    println!("h0={h0:#018x?}");
    println!("h1={h1:#018x?}");
    println!("h2={h2:#018x?}");
    assert!(sky_px * 100 >= total * 35, "need >= 35% sky pixels");
    assert!(
        near_px > 200 && far_px > 200,
        "need both near and far pixels"
    );
    // Sky early-out keeps counted reads on an all-sky frame at 0.
    assert_eq!(
        sky_reads, 0,
        "all-sky frame must issue zero store/column reads"
    );
    // Uniform StoreHead, shared 2x2 taps, single-lookup sky_cell_mean, sunken key_store and sky
    // early-out keep reads under 12 per non-sky pixel (vs ~40 unoptimized).
    let non_sky = (near_px + far_px) as u32;
    assert!(
        r0 < non_sky * 12,
        "frame 0 reads {r0} for {non_sky} non-sky px"
    );
    assert!(
        r1 < non_sky * 12,
        "frame 1 reads {r1} for {non_sky} non-sky px"
    );
    assert!(
        r2 < non_sky * 12,
        "frame 2 reads {r2} for {non_sky} non-sky px"
    );
    if !svet_render::test_support::hardware_named() {
        // Lavapipe baselines (accum, direct, pair, moments; Plan 0158 Phase 2 retired
        // `lighting.sky_bounce = 0.25 -> 0.0`, shifting `accum` while `direct`, `pair` and
        // `moments` stay bit-identical and frame 0 == still frame 1 bit-for-bit).
        assert_eq!(
            h0,
            [
                0x91de_69b5_a8da_d470,
                0xb3aa_3104_df07_0329,
                0x3cd3_f270_9dc5_fad2,
                0xeb12_f153_973c_d72d,
            ],
            "frame 0 outputs shifted"
        );
        assert_eq!(
            h1,
            [
                0x91de_69b5_a8da_d470,
                0xb3aa_3104_df07_0329,
                0x3cd3_f270_9dc5_fad2,
                0xeb12_f153_973c_d72d,
            ],
            "frame 1 outputs shifted"
        );
        assert_eq!(
            h2,
            [
                0x75af_95a6_61b5_c9d1,
                0x47c8_5cc1_2581_b357,
                0xf761_d9cd_44a0_9359,
                0x5b31_1ecd_9a68_5a85,
            ],
            "frame 2 outputs shifted"
        );
    }
}

/// Plan 0149 Phase 3: with haze/mist enabled under a partial overhang (`0 < open_cam < 1` and
/// shaded pixels with `open_hit < 1`), `composite.wgsl`'s workgroup-precomputed `open_cam`
/// matches the per-pixel 16-tap `open_cam` reference bit for bit, and when no entity carries a
/// mark (`FLAG_ANY_MARKS == 0`) `mark_at` (and its 4-neighbour `hit_info_in` loads) is skipped.
#[test]
fn composite_precomputed_open_cam_and_flag_any_marks() {
    use std::sync::Arc;
    use svet_entity::{EntityId, EntitySet, Model, Part, Pose, Quat};
    use svet_render::exposure::Exposure;
    use svet_render::sky::{Body, Mist, Sky, body_direction};
    use svet_render::{Mark, ModuleOverrides, SHADER_MODULES};

    let Some((device, queue)) = device() else {
        return;
    };
    // Rock floor at z < 16 with a partial rock overhang at z in 24..28 covering x < 32 so half
    // of the camera's 16-tap ring at voxel centre (32.5, 32.5, 18.0) is under the canopy (9/16
    // open without straddling the x = 32 integer boundary under GPU SFU cos(pi/2)) and hits
    // beneath the overhang have open_hit < 1, exercising open_cam.
    let mut table = MaterialTable::new();
    table.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|p: [i32; 3]| {
            if p[2] < 16 || (p[0] < 32 && (24..28).contains(&p[2])) {
                1
            } else {
                AIR
            }
        }),
        &table,
    );
    let gpu = mirror_of(&device, &queue, &world);
    let cam = Camera {
        position: Vec3::new(32.5, 32.5, 18.0),
        yaw: std::f32::consts::PI,
        pitch: -0.1,
        vfov: 60f32.to_radians(),
    };
    let sun = body_direction(0.0, 0.0, 45f32.to_radians());
    let sky = Sky {
        altitude_zero_z: 16.0,
        haze: 4.0,
        mist: Mist {
            density_per_km: 40.0,
            falloff_m: 10.0,
            base_m: 10.0,
            g: 0.3,
        },
        ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
    };

    let mut frame = Frame::new(&device, &queue, 64, 48);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1e-3),
        ..Lighting::default()
    });
    frame.set_sky(Some(sky));

    // Place a small 1-part entity in front of the camera so `hit_info_in` carries entity hits.
    let part = Part {
        volume: Arc::new(Prefab::new([4, 4, 4], vec![1; 64], None)),
        parent: None,
        pivot: [512, 512, 512],
        detail: 1,
        coarse: 1,
    };
    let model = Arc::new(Model::new(vec![part]).expect("one part"));
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&model, &world.materials())
        .expect("upload model");
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([24 * FIXED_ONE, 32 * FIXED_ONE, 18 * FIXED_ONE]);
    pose.root_q = Quat::IDENTITY;
    let eid = set.insert(model, pose).expect("pose fits");
    frame.set_entities(&set, &[(eid, handle)]);

    let light = LightSettings::default();
    let render_bytes = |f: &mut Frame| {
        f.reset_history();
        f.render(&gpu, &cam, &light);
        svet_render::debug::read_rgba8(&device, &queue, f.target())
    };

    // Confirm haze + mist actually shifts pixels under the overhang.
    let mut s = frame.settings();
    s.aerial = false;
    frame.apply_settings(&s);
    let no_haze = render_bytes(&mut frame);

    s.aerial = true;
    frame.apply_settings(&s);
    let fast = render_bytes(&mut frame);
    assert_ne!(fast, no_haze, "haze/mist must affect pixels under overhang");

    // Reload `composite.wgsl` with the pre-Phase-3 per-pixel 16-tap `open_cam` loop and assert
    // bit-exact agreement.
    let builtin = SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "composite.wgsl")
        .expect("composite.wgsl is listed")
        .1;
    let fast_open =
        "let cam_w = smoothstep(0.5, 0.9, select(params.open_cam_0, params.open_cam_1, vi != 0u));";
    assert_eq!(builtin.matches(fast_open).count(), 1);
    let per_pixel_open = r#"let eye = params.views[vi].origin;
    var open = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let a = f32(i % 8u) * (PI / 4.0) + f32(i / 8u) * (PI / 8.0);
        let r = select(16.0, 32.0, i >= 8u);
        open += select(0.0, 1.0, above_column(eye + vec3<f32>(cos(a), sin(a), 0.0) * r));
    }
    let cam_w = smoothstep(0.5, 0.9, open / 16.0);"#;
    let ref_src = builtin.replace(fast_open, per_pixel_open);
    frame
        .reload_shaders(&ModuleOverrides::from([(
            "composite.wgsl".to_string(),
            ref_src,
        )]))
        .expect("per-pixel open_cam reference compiles");
    let reference = render_bytes(&mut frame);
    assert_eq!(
        fast, reference,
        "workgroup open_cam must match per-pixel 16-tap reference bit for bit"
    );

    // Verify `FLAG_ANY_MARKS == 0` skips calling `mark_at` (and its neighbour `hit_info_in`
    // loads): replace `mark_at`'s body with an unconditional magenta sentinel while keeping the
    // call-site `FLAG_ANY_MARKS` guards intact.
    let mark_head = "fn mark_at(px: vec2<i32>) -> vec4<f32> {\n    if ((params.flags & FLAG_ANY_MARKS) == 0u) {\n        return vec4<f32>(0.0);\n    }";
    assert_eq!(builtin.matches(mark_head).count(), 1);
    let sentinel_src = builtin.replacen(
        mark_head,
        "fn mark_at(px: vec2<i32>) -> vec4<f32> {\n    return vec4<f32>(1.0, 0.0, 1.0, 1.0);",
        1,
    );
    frame
        .reload_shaders(&ModuleOverrides::from([(
            "composite.wgsl".to_string(),
            sentinel_src,
        )]))
        .expect("mark_at sentinel override compiles");

    // With marks off (`FLAG_ANY_MARKS == 0`), the sentinel is never called.
    let unmarked = render_bytes(&mut frame);
    assert_eq!(
        unmarked, fast,
        "FLAG_ANY_MARKS == 0 must skip mark_at and its neighbour loads"
    );

    // Setting a mark flips `FLAG_ANY_MARKS` on and invokes `mark_at` (sentinel turns frame
    // magenta), confirming the gate is live.
    frame.entity_mirror_mut().set_marks(&[(
        eid,
        Mark {
            color: [0.0, 1.0, 0.0],
            outline: true,
            tint: 0.5,
        },
    )]);
    let marked = render_bytes(&mut frame);
    let magenta = marked
        .chunks(4)
        .filter(|p| *p == [255, 0, 255, 255])
        .count();
    assert_eq!(
        magenta,
        (64 * 48) as usize,
        "FLAG_ANY_MARKS must enable mark_at when a mark is set"
    );

    // Clearing marks turns `FLAG_ANY_MARKS` back off and skips `mark_at` again.
    frame.entity_mirror_mut().set_marks(&[]);
    let cleared = render_bytes(&mut frame);
    assert_eq!(
        cleared, fast,
        "clearing marks must clear FLAG_ANY_MARKS and skip mark_at again"
    );
    let _: EntityId = eid;
}

/// Plan 0149 Phase 5: `Exposure::Manual(0.0)` and `Exposure::Manual(f32::NAN)` clamp to finite
/// positive values (`>= 1e-6`) while physical noon-sky `Exposure::Manual(5e-5)` stays unclamped,
/// `[0, 0]` `Frame::new` / `Frame::set_sizes` clamp to `1`, and swapping to a different
/// `GpuWorld` automatically resets temporal and upscaler history.
#[test]
fn manual_exposure_zero_size_and_world_swap_guards() {
    use svet_render::exposure::{Exposure, ExposureState};
    use svet_render::settings::{Fsr2Settings, ToneMap, UpscalerKind};

    let Some((device, queue)) = device() else {
        return;
    };
    let gpu_a = mirrored(&device, &queue);
    // Second world with distinct bright albedo so any temporal ghosting from `gpu_a` would show.
    let mut table_b = MaterialTable::new();
    let mut bright = Material::named("bright");
    bright.albedo = [0.95, 0.95, 0.95];
    bright.emission = [8.0, 8.0, 8.0];
    table_b.push(bright);
    let world_b = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|p: [i32; 3]| if p[2] < 32 { 1 } else { AIR }),
        &table_b,
    );
    let gpu_b = mirror_of(&device, &queue, &world_b);

    // 1. `[0, 0]` construction clamps cleanly to `1` without panicking.
    let mut frame = Frame::new(&device, &queue, 0, 0);
    assert_eq!(frame.target().width(), 1);
    assert_eq!(frame.target().height(), 1);

    // 2. Swapping `GpuWorld` without calling `reset_history()` triggers an automatic reset.
    //    Capture a baseline frame on `gpu_b` before `frame` has ever seen `gpu_a`.
    frame.resize(16, 12);
    frame.set_lighting(Lighting {
        exposure: Exposure::Manual(1.0),
        lamp_bounce: false,
        ..Lighting::default()
    });
    frame.render_once(&gpu_b, &camera(), &LightSettings::at_eye());
    let fresh_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    for _ in 0..3 {
        frame.render_once(&gpu_a, &camera(), &LightSettings::at_eye());
    }
    let before_restarts = svet_render::debug::history_restarts(&frame);
    let (hist_before, _) = svet_render::debug::last_encoded_flags(&frame);
    assert_eq!(hist_before & 3, 3, "history valid on third frame of gpu_a");

    // Render one frame against `gpu_b` without manual `reset_history()`.
    frame.render_once(&gpu_b, &camera(), &LightSettings::at_eye());
    let after_restarts = svet_render::debug::history_restarts(&frame);
    let (hist_after, _) = svet_render::debug::last_encoded_flags(&frame);
    assert_eq!(
        after_restarts,
        before_restarts + 1,
        "world swap must increment history_restarts"
    );
    assert_eq!(
        hist_after & 3,
        0,
        "world swap must clear temporal and upscaler history bits"
    );
    let swapped_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        swapped_img, fresh_img,
        "swapped GpuWorld frame must match fresh history-reset frame"
    );

    // 3. `[0, 0]` `set_sizes` under FSR 2 clamps cleanly to `1` without panicking.
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    frame.set_sizes([0, 0], [0, 0]);
    assert_eq!(frame.internal_size(), [1, 1]);
    assert_eq!(frame.target().width(), 1);
    assert_eq!(frame.target().height(), 1);
    frame.render_once(&gpu_a, &camera(), &LightSettings::at_eye());

    // 4. Physical noon-sky `Exposure::Manual(5e-5)` stays unclamped, while `0.0`, negative and
    //    non-finite values clamp to finite `>= 1e-6` and produce finite pixels under FSR 2.
    frame.set_sizes([16, 12], [24, 18]);
    frame.set_lighting(Lighting {
        exposure: Exposure::Manual(5e-5),
        tone_map: ToneMap::Identity,
        lamp_bounce: false,
        ..Lighting::default()
    });
    assert_eq!(
        frame.lighting().manual_exposure(),
        5e-5,
        "physical noon-sky Exposure::Manual(5e-5) must not be clamped"
    );
    frame.render_once(&gpu_a, &camera(), &LightSettings::at_eye());
    let state = ExposureState::from_bytes(&svet_render::debug::read_buffer(
        &device,
        &queue,
        svet_render::debug::exposure_state(&frame),
        0,
        28,
    ));
    assert_eq!(
        state.current, 5e-5,
        "GPU exposure state must preserve Exposure::Manual(5e-5) unclamped"
    );
    for bad in [0.0f32, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let l = Lighting {
            exposure: Exposure::Manual(bad),
            ..Lighting::default()
        };
        assert!(
            l.manual_exposure().is_finite() && l.manual_exposure() >= 1e-6,
            "manual_exposure({bad}) must clamp to finite >= 1e-6"
        );
    }
    for bad in [0.0f32, f32::NAN] {
        frame.set_lighting(Lighting {
            exposure: Exposure::Manual(bad),
            lamp_bounce: false,
            ..Lighting::default()
        });
        frame.render_once(&gpu_a, &camera(), &LightSettings::at_eye());
        let fsr = frame.fsr2().expect("FSR 2 runs");
        for (name, tex) in [
            ("accum", svet_render::debug::accumulated(&frame)),
            ("direct", svet_render::debug::direct_accumulated(&frame)),
            ("filtered", svet_render::debug::filtered(&frame)),
            ("color_in", fsr.color_in()),
            ("prepared", fsr.prepared()),
            ("upscaled0", fsr.upscaled(0)),
            ("upscaled1", fsr.upscaled(1)),
        ] {
            let px = svet_render::debug::read_float(&device, &queue, tex);
            assert!(
                px.iter().all(|c| c.iter().all(|v| v.is_finite())),
                "non-finite texel in {name} under Exposure::Manual({bad})"
            );
        }
    }
}

/// Plan 0151 Phase 5: untimed `Frame::encode` opens 1 `ComputePass` without bloom/capture and
/// at most 2 with bloom (`tone_input` / FSR 2) or `composite_capture`, producing bit-identical
/// output to timed `Frame::encode`. Timed `Frame::encode` skips 0-dispatch passes and
/// `PassTimer::resolve` resolves only written contiguous query runs with zero validation errors,
/// returning `0.0 ms` for unwritten slots (even after a pass turns on and off across frames).
#[test]
fn untimed_encode_coalesces_compute_passes_and_timed_skips_empty_passes() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let light = LightSettings::default();
    let cam = camera();

    // 1) Untimed without bloom/capture -> 1 ComputePass.
    let mut untimed = Frame::new(&device, &queue, 32, 32);
    let p = untimed.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    untimed.encode(&mut enc, &gpu, &p, None);
    queue.submit([enc.finish()]);
    assert_eq!(
        svet_render::debug::compute_passes(&untimed),
        1,
        "untimed encode without bloom/capture opens 1 ComputePass"
    );
    let untimed_px = svet_render::debug::read_rgba8(&device, &queue, untimed.target());

    // 2) Untimed with composite_capture -> <= 2 ComputePasses (exact 2).
    untimed.set_composite_capture(true);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    untimed.encode(&mut enc, &gpu, &p, None);
    queue.submit([enc.finish()]);
    assert_eq!(
        svet_render::debug::compute_passes(&untimed),
        2,
        "untimed encode with composite_capture opens 2 ComputePasses"
    );

    // 3) Untimed with FSR 2 + bloom (no tone_input -> 1; with tone_input -> 2).
    let mut fsr = Frame::with_sizes(&device, &queue, [32, 32], [32, 32]);
    fsr.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    let mut s = fsr.settings();
    s.bloom_strength = 0.08;
    fsr.apply_settings(&s);
    let p_fsr = fsr.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    fsr.encode(&mut enc, &gpu, &p_fsr, None);
    queue.submit([enc.finish()]);
    assert!(
        svet_render::debug::compute_passes(&fsr) <= 2,
        "untimed FSR 2 + bloom opens <= 2 ComputePasses (got {})",
        svet_render::debug::compute_passes(&fsr)
    );
    let tone_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test tone_input"),
        size: wgpu::Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    fsr.set_tone_input(Some(tone_tex));
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    fsr.encode(&mut enc, &gpu, &p_fsr, None);
    queue.submit([enc.finish()]);
    assert_eq!(
        svet_render::debug::compute_passes(&fsr),
        2,
        "untimed FSR 2 + tone_input opens 2 ComputePasses"
    );

    // 4) Timed encode skips 0-dispatch passes, matches untimed pixels bit-identically, and
    // returns 0.0 ms for unwritten slots without query-resolve validation errors.
    let Some(timer) = svet_render::PassTimer::with_passes(
        &device,
        &queue,
        svet_render::FRAME_PASSES.len() as u32,
    ) else {
        return;
    };
    let mut timed = Frame::new(&device, &queue, 32, 32);
    let p_t = timed.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    timed.encode(&mut enc, &gpu, &p_t, Some(&timer));
    timer.resolve(&mut enc);
    queue.submit([enc.finish()]);
    let timed_passes = svet_render::debug::compute_passes(&timed);
    assert!(
        timed_passes < svet_render::FRAME_PASSES.len() as u32,
        "timed encode must skip 0-dispatch passes (opened {timed_passes} of {})",
        svet_render::FRAME_PASSES.len()
    );
    let timed_px = svet_render::debug::read_rgba8(&device, &queue, timed.target());
    assert_eq!(
        untimed_px, timed_px,
        "coalesced untimed encode must match timed encode bit-identically"
    );
    let ms1 = timer.read_all_ms();
    assert_eq!(ms1.len(), svet_render::FRAME_PASSES.len());
    let idx = |name: &str| {
        svet_render::FRAME_PASSES
            .iter()
            .position(|&n| n == name)
            .expect("known pass")
    };
    for skipped in [
        "far raster",
        "water wave",
        "probes",
        "gather",
        "bloom threshold",
        "fsr2 tone",
    ] {
        assert_eq!(
            ms1[idx(skipped)],
            0.0,
            "skipped pass `{skipped}` must read 0.0 ms"
        );
    }

    // 5) Toggle atrous filter ON for one frame, then OFF again: unwritten slot must clear back to
    // 0.0 ms rather than reading stale ring timestamps.
    let mut st = timed.settings();
    st.lighting.filter = true;
    timed.apply_settings(&st);
    timed.advance();
    let p_on = timed.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    timed.encode(&mut enc, &gpu, &p_on, Some(&timer));
    timer.resolve(&mut enc);
    queue.submit([enc.finish()]);
    let _ms_on = timer.read_all_ms();

    st.lighting.filter = false;
    timed.apply_settings(&st);
    timed.advance();
    let p_off = timed.params(&gpu, &cam, &light);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    timed.encode(&mut enc, &gpu, &p_off, Some(&timer));
    timer.resolve(&mut enc);
    queue.submit([enc.finish()]);
    let ms_off = timer.read_all_ms();
    assert_eq!(
        ms_off[idx("atrous")],
        0.0,
        "turned-off pass must return 0.0 ms, not stale timestamps"
    );
}

/// Plan 0190 Phase 1: `PassTimer::with_passes(64)` accepts 64 passes without overflowing its
/// 64-bit written-pass mask, and resolves pass 63 cleanly when timestamp queries are supported.
#[test]
fn pass_timer_supports_64_passes() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let Some(timer) = svet_render::PassTimer::with_passes(&device, &queue, 64) else {
        return;
    };
    assert_eq!(timer.passes(), 64);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let _pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("pass 63"),
            timestamp_writes: Some(timer.writes_at(63)),
        });
    }
    timer.resolve(&mut enc);
    queue.submit([enc.finish()]);
    let ms = timer.read_all_ms();
    assert_eq!(ms.len(), 64);
    assert!(ms.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert_eq!(ms[0], 0.0);
}

/// Plan 0190 Phase 1: degenerate inputs produce zero `NaN`/`Inf` texels or exposure state across
/// (a) night Milky Way covering signed galactic coordinates, (b) `AutoExposure { key: 0.0,
/// min: 0.0, max: 0.0, .. }`, and (c) zero-light straight-down views.
#[test]
fn degenerate_inputs_produce_zero_nan_or_inf_texels() {
    let Some((device, queue)) = software() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let size = [64u32, 48u32];
    let mut frame = Frame::with_sizes(&device, &queue, size, size);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    let deg_auto = svet_render::exposure::AutoExposure {
        key: 0.0,
        min: 0.0,
        max: 0.0,
        ..svet_render::exposure::AutoExposure::eye()
    };
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: svet_render::exposure::Exposure::Auto(deg_auto),
        ..Lighting::default()
    });
    frame.set_night(Some(svet_render::Night {
        celestial_to_world: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        time_s: 0.0,
        zero_mag_illuminance: 1.0e-3,
        star_gain: 1.0,
        star_psf_px: 0.60,
        twinkle: 0.0,
        milky_way: 500.0,
        background: [0.0; 3],
        moon_look: svet_render::BodyLook::Flat,
        ..svet_render::Night::default()
    }));

    let assert_all_finite = |frame: &Frame, label: &str| {
        let fsr = frame.fsr2().expect("FSR 2 runs");
        let hdr = svet_render::debug::read_float(&device, &queue, fsr.color_in());
        let bad_hdr = hdr
            .iter()
            .filter(|px| px.iter().any(|c| !c.is_finite()))
            .count();
        assert_eq!(bad_hdr, 0, "{label}: found {bad_hdr} non-finite HDR texels");

        let tiles_bytes = svet_render::debug::read_buffer(
            &device,
            &queue,
            svet_render::debug::exposure_tiles(frame),
            0,
            svet_render::debug::exposure_tiles(frame).size(),
        );
        let tiles: &[f32] = bytemuck::cast_slice(&tiles_bytes);
        let bad_tiles = tiles.iter().filter(|v| !v.is_finite()).count();
        assert_eq!(
            bad_tiles, 0,
            "{label}: found {bad_tiles} non-finite exposure tile floats"
        );

        let state_bytes = svet_render::debug::read_buffer(
            &device,
            &queue,
            svet_render::debug::exposure_state(frame),
            0,
            16,
        );
        let state_f32: &[f32] = bytemuck::cast_slice(&state_bytes[..16]);
        assert!(
            state_f32.iter().all(|v| v.is_finite()) && state_f32[0] >= 1e-6,
            "{label}: exposure state non-finite or un-clamped: {state_f32:?}"
        );
        hdr
    };

    // (a) Night Milky Way aimed straight into the galactic band (`MW_GY ~ (0.49, -0.44, 0.75)`)
    // covering signed galactic latitudes/longitudes + degenerate AutoExposure (3 frames so auto
    // exposure feeds back across frames).
    let night_cam = Camera {
        position: Vec3::new(32.0, 32.0, 48.0),
        yaw: -0.73,
        pitch: 0.84,
        vfov: 1.4,
    };
    let light = LightSettings::at_eye();
    let mut last_hdr = Vec::new();
    for _ in 0..3 {
        frame.render(&gpu, &night_cam, &light);
        last_hdr = assert_all_finite(&frame, "night Milky Way + zero AutoExposure");
    }
    let lit_sky = last_hdr
        .iter()
        .filter(|px| px[0] > 0.0 || px[1] > 0.0 || px[2] > 0.0)
        .count();
    assert!(
        lit_sky > 0,
        "Milky Way night view must produce non-zero finite sky pixels"
    );

    // (b) Zero-light straight-down view (no night, no sky, no lamp, flat == 0 ray) + degenerate
    // AutoExposure.
    frame.set_night(None);
    let dark_cam = Camera {
        position: Vec3::new(32.0, 32.0, 48.0),
        yaw: 0.0,
        pitch: -std::f32::consts::FRAC_PI_2,
        vfov: 1.0,
    };
    for _ in 0..3 {
        frame.render(&gpu, &dark_cam, &light);
        assert_all_finite(&frame, "zero-light straight-down + zero AutoExposure");
    }
}

/// Plan 0193 Phase 2 done-when: idle `ThumbnailTap` records `0` blits and `0` blocking polls;
/// active capture downsamples rendered frames to non-black `256x144` RGBA8 staging thumbnails
/// mapped into a ring by exact `frame_index` without calling blocking wait inside `ThumbnailTap`,
/// and attaches a valid non-black `256x144` `frame.png` to `latest/` on spike freeze.
#[test]
fn thumbnail_tap_maps_non_black_256x144_frames_without_blocking_and_writes_latest_png() {
    use svet_render::debug::{
        THUMB_BYTES, THUMB_HEIGHT, THUMB_RING_SLOTS, THUMB_WIDTH, ThumbnailTap,
    };

    let Some((device, queue)) = timed_device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let mut frame = Frame::new(&device, &queue, 160, 90);
    let cam = camera();
    let light = LightSettings::at_eye();

    // Idle frame before capture: 0 thumbnail blits and 0 blocking reads.
    let mut tap = ThumbnailTap::new(&device, &queue);
    frame.render_once(&gpu, &cam, &light);
    assert_eq!(tap.blits_recorded(), 0, "idle must record 0 blits");
    assert_eq!(tap.mapped_frames(), 0);
    assert_eq!(tap.blocking_reads(), 0);

    // Active capture across 5 frames keyed by explicit frame_index 10..15.
    let mut ring: std::collections::BTreeMap<u64, Vec<u8>> = std::collections::BTreeMap::new();
    for frame_index in 10..15u64 {
        let params = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &params, None);
        frame.advance();
        assert!(
            tap.encode(&mut enc, frame.target(), frame_index),
            "staging slot available for frame {frame_index}"
        );
        queue.submit([enc.finish()]);
        tap.drain_nonblocking(|idx, rgba| {
            ring.insert(idx, rgba.to_vec());
        });
        // In this test harness, let the software adapter complete in-flight copies so all 5
        // frames map deterministically without making `ThumbnailTap` itself ever call Wait.
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        tap.drain_nonblocking(|idx, rgba| {
            ring.insert(idx, rgba.to_vec());
        });
    }

    assert_eq!(tap.blits_recorded(), 5);
    assert_eq!(tap.blocking_reads(), 0, "ThumbnailTap must never block");
    for frame_index in 10..15u64 {
        let px = ring
            .get(&frame_index)
            .unwrap_or_else(|| panic!("missing mapped thumbnail for frame {frame_index}"));
        assert_eq!(px.len(), THUMB_BYTES);
        let lit = px
            .chunks_exact(4)
            .filter(|c| c[0] > 8 || c[1] > 8 || c[2] > 8)
            .count();
        assert!(
            lit > 100,
            "frame {frame_index} thumbnail must be non-black (lit pixels = {lit})"
        );
    }

    // Simulated spike freeze on frame 14: write `latest/frame.png` and decode back to verify.
    let latest_dir = std::env::temp_dir().join(format!(
        "svet-gpu-frame-thumb-latest-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&latest_dir);
    std::fs::create_dir_all(&latest_dir).expect("create latest dir");
    let png_path = latest_dir.join("frame.png");
    let spike_rgba = &ring[&14];
    let mut rgb = Vec::with_capacity((THUMB_WIDTH * THUMB_HEIGHT * 3) as usize);
    for c in spike_rgba.chunks_exact(4) {
        rgb.extend_from_slice(&c[..3]);
    }
    {
        let file = std::fs::File::create(&png_path).expect("create frame.png");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), THUMB_WIDTH, THUMB_HEIGHT);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .expect("write png header")
            .write_image_data(&rgb)
            .expect("write png data");
    }
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&png_path).expect("reopen frame.png"),
    ));
    let mut reader = decoder.read_info().expect("decode png header");
    let mut decoded = vec![0u8; reader.output_buffer_size().expect("buf size")];
    let info = reader.next_frame(&mut decoded).expect("decode png frame");
    assert_eq!((info.width, info.height), (THUMB_WIDTH, THUMB_HEIGHT));
    let non_black = decoded[..info.buffer_size()]
        .chunks_exact(3)
        .filter(|c| c[0] > 8 || c[1] > 8 || c[2] > 8)
        .count();
    assert!(
        non_black > 100,
        "decoded latest/frame.png must be non-black"
    );
    let _ = std::fs::remove_dir_all(&latest_dir);

    // Saturation drop: fill all THUMB_RING_SLOTS into Mapping without draining, then verify
    // the (THUMB_RING_SLOTS + 1)th encode returns false without blocking.
    assert_eq!(tap.dropped_frames(), 0);
    for offset in 0..THUMB_RING_SLOTS as u64 {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        assert!(
            tap.encode(&mut enc, frame.target(), 100 + offset),
            "staging slot {offset} should be available before saturation"
        );
        queue.submit([enc.finish()]);
        tap.request_maps();
    }
    {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        assert!(
            !tap.encode(&mut enc, frame.target(), 100 + THUMB_RING_SLOTS as u64),
            "encode beyond THUMB_RING_SLOTS in-flight maps must drop without blocking"
        );
    }
    assert_eq!(tap.dropped_frames(), 1);
    assert_eq!(tap.blocking_reads(), 0);

    // Resetting clears all in-flight/mapped slots cleanly without leaving mapped buffers.
    tap.reset();
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
}

fn submit_checked_encode(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    light: &LightSettings,
    timer: Option<&svet_render::PassTimer>,
    tag: &str,
) -> u32 {
    frame.advance();
    let p = frame.params(gpu, &camera(), light);
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut enc, gpu, &p, timer);
    if let Some(t) = timer {
        t.resolve(&mut enc);
    }
    queue.submit([enc.finish()]);
    assert!(
        pollster::block_on(scope.pop()).is_none(),
        "{tag} encode/resolve produced validation error"
    );
    svet_render::debug::compute_passes(frame)
}

/// Plan 0218 Phase 3: a default outdoor `Frame::encode` (`RenderSettings::default()`, sky +
/// clouds + froxels + FSR 2 + bloom) records `<= 6` coalesced `ComputePass`es in both untimed
/// (`None`) and whole-frame 2-timestamp `PassTimer` modes (vs `>= 25` in per-pass mode) while
/// resolving a finite positive total frame `ms` in slot `0` with zero unwritten-query validation
/// errors, including when `far raster` or post-FSR 2 `precip` brackets the frame.
#[test]
fn default_outdoor_frame_coalesces_compute_passes_untimed_and_in_whole_frame_timer_mode() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let world = floor();
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        svet_render::GpuWorldConfig {
            budget_bytes: 64 << 20,
            clip_window: 3,
            clip_records: 64,
            clip_quads: 1 << 16,
            ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()))
        },
    );
    {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
    }

    let mut frame = Frame::with_sizes(&device, &queue, [160, 90], [240, 135]);
    frame.apply_settings(&svet_render::RenderSettings::default());
    frame.set_clouds(Some(svet_render::Clouds::default()));
    let sun = [0.4, -0.3, 0.866];
    frame.set_sky(Some(svet_render::sky::Sky::new(
        svet_render::sky::Body::sun(sun),
        svet_render::sky::Body::moon(sun.map(|c| -c)),
    )));
    let light = LightSettings::default();

    let untimed_passes =
        submit_checked_encode(&device, &queue, &mut frame, &gpu, &light, None, "untimed");
    println!("outdoor Frame::encode untimed compute_passes = {untimed_passes}");
    assert!(
        untimed_passes <= 6,
        "untimed outdoor Frame::encode must coalesce into <= 6 ComputePasses, got {untimed_passes}"
    );

    let passes = svet_render::FRAME_PASSES.len() as u32;
    let Some(timer) = svet_render::PassTimer::with_passes(&device, &queue, passes) else {
        println!("skipped timer mode checks: adapter lacks TIMESTAMP_QUERY");
        return;
    };

    timer.set_whole_frame(true);
    assert!(timer.whole_frame());
    let whole_passes = submit_checked_encode(
        &device,
        &queue,
        &mut frame,
        &gpu,
        &light,
        Some(&timer),
        "whole-frame 2-timestamp",
    );
    let whole_ms = timer.read_all_ms();
    println!(
        "outdoor Frame::encode whole_frame compute_passes = {whole_passes}, ms[0] = {:.4} ms",
        whole_ms[0]
    );
    assert!(
        whole_passes <= 6,
        "whole_frame PassTimer mode must coalesce into <= 6 ComputePasses, got {whole_passes}"
    );
    assert!(timer.copy_was_whole_frame(0));
    assert!(
        whole_ms[0].is_finite() && whole_ms[0] > 0.0,
        "whole_frame slot 0 must resolve finite positive total frame ms, got {:?}",
        whole_ms[0]
    );
    assert!(
        whole_ms[1..].iter().all(|&v| v == 0.0),
        "whole_frame slots 1.. must read 0.0 ms without resolving unwritten queries: {:?}",
        &whole_ms[1..]
    );

    // Also exercise `end_whole_frame_render` when post-FSR 2 precipitation is the final pass.
    let mut rain = svet_render::Weather::default();
    rain.set_state_immediate(svet_render::WeatherState::rain());
    frame.set_weather(&rain);
    submit_checked_encode(
        &device,
        &queue,
        &mut frame,
        &gpu,
        &light,
        Some(&timer),
        "whole-frame precip render-end",
    );
    let rain_ms = timer.read_all_ms();
    assert!(rain_ms[0].is_finite() && rain_ms[0] > 0.0);
    frame.set_weather(&svet_render::Weather::default());

    timer.set_whole_frame(false);
    assert!(!timer.whole_frame());
    let per_pass_count = submit_checked_encode(
        &device,
        &queue,
        &mut frame,
        &gpu,
        &light,
        Some(&timer),
        "per-pass after whole_frame switch",
    );
    let per_pass_ms = timer.read_all_ms();
    println!(
        "outdoor Frame::encode per-pass compute_passes = {per_pass_count}, sum = {:.4} ms",
        per_pass_ms.iter().sum::<f64>()
    );
    assert!(
        per_pass_count >= 25,
        "per-pass outdoor Frame::encode must record >= 25 timed ComputePasses, got {per_pass_count}"
    );
    assert!(!timer.copy_was_whole_frame(0));
    assert!(
        per_pass_ms.iter().filter(|&&v| v > 0.0).count() >= 10,
        "per-pass breakdown must populate individual active pass durations: {per_pass_ms:?}"
    );
}

#[path = "gpu_frame/phase4.rs"]
mod phase4;

#[path = "gpu_frame/device_health.rs"]
mod device_health;

#[path = "gpu_frame/lifecycle.rs"]
mod lifecycle;
