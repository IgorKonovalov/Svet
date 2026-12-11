//! What a `Frame` holds and decides between encodes: the probe volume exists only once
//! the lamp's bounce needs it, the lamp an encode compares is the one its `FrameInput`
//! carries, and the pass timers and the store's counters read back without waiting on the GPU.

use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    glam::Vec3,
    settings::{Lighting, LightingResolution},
    wgpu,
};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::*;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::any_device(16 << 20, wgpu::Features::empty())
}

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

/// Five frames, each encoded with the frame's pass timer and a one-pass timer (the HUD's and
/// the field pass's form) resolved and the store's counters copied, submitted, then read with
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
/// filter off, two a-trous iterations, the gradient's history kill, the lamp's bounce (the probe
/// passes) and the lamp off.
fn lighting_modes(base: Lighting) -> [(&'static str, Lighting); 6] {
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
            "gradient",
            Lighting {
                history: svet_render::settings::HistoryKill::Gradient,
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

/// The compute pipelines a new frame builds: 15, read across `Frame::new` on lavapipe, the
/// frame's own with no upscaler (FSR 2 builds its pipelines when it is selected), the sun
/// term's pass and its store's mips among them; and no timed pass of the frame is an `upscale` or a `sharpen` pass.
#[test]
fn a_new_frame_builds_fifteen_pipelines_and_no_upscale_or_sharpen_pass() {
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
    assert_eq!(built, 15);
}

/// A frame whose start-up pipelines are created on 4 threads renders the first frame of the
/// one-chunk floor byte for byte as one created on 1 does, and both create the same pipelines
/// once each: the 15 a new frame builds (by the process's pipeline count across each
/// creation; 12 of them the start-up build's, the hit pass's three and every non-lazy pass of
/// the table, the others the exposure pass's and the sun term's two), each listed in `pipeline_build_times` under a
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
        assert_eq!(created, 15, "{threads} threads: the frame's creation");
        // The 15 less the exposure pass's and the sun term's two, which the frame builds beside
        // the table.
        assert_eq!(
            svet_render::debug::pipeline_build_times(&frame).len(),
            12,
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
    assert_eq!(one_labels.len(), 12);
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

/// The entity mirror's bytes in `frame_bytes` at its default pool (ADR-0050): the tree 4096 B,
/// the instances 65 536 B and the pool 8 MiB; and its marks buffer, 4096 B (ADR-0074).
const ENTITY_MIRROR: u64 = 4096 + 65_536 + (8 << 20) + 4096;

/// The exposure's buffers in `frame_bytes`: the state twice (32 B each), the highlight state
/// (16 B), the pass's 144-byte uniform and the read-back ring (3 x 256 B): 992 B.
const EXPOSURE_BUFFERS: u64 = 2 * 32 + 16 + 144 + 3 * 256;

/// The exposure's growth over the figures main's frame held before the sky count and the
/// highlight: the meter tile from 8 to 16 B over 160 x 90 tiles at 1280 x 720 internal, the
/// pass's uniform from 96 to 144 B, and the highlight state's 16 B buffer.
const EXPOSURE_GROWTH: u64 = (16 - 8) * 160 * 90 + (144 - 96) + 16;

/// The visibility pair (two `rgba16float` targets, 8 B a lighting pixel each) and the light
/// pass's visibility samples (`rgba8unorm`, 4 B) at 640 x 360 lighting pixels (ADR-0070).
const VIS_PAIR: u64 = (2 * 8 + 4) * 640 * 360;

fn software() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::software_device(64 << 20, wgpu::Features::empty())
}

/// `frame_bytes` of a frame at 1280 x 720 with no upscaler (half-resolution lighting at
/// 640 x 360, set, `Frame` alone) holds the store and no emissive history. The figure is derived
/// from main's 130 267 216 B before ADR-0043, read at 1280 x 720 internal for a 1080p output
/// under the engine's former upscaler: less the `rgba32float` accumulation pair's excess over
/// `rgba16float` (2 x 8 B x 640 x 360 = 3 686 400 B, ADR-0036's figure), less the two
/// `rgba32uint` reservoir textures (2 x 16 B x 640 x 360 = 7 372 800 B), plus the direct target
/// and its accumulation pair (3 x 8 B x 640 x 360 = 5 529 600 B, ADR-0044): 124 737 616 B;
/// less that upscaler's two 1080p `rgba16float` histories (2 x 8 B x 1920 x 1080 =
/// 33 177 600 B) and its `rgba8unorm` output's growth from 1280 x 720 to 1080p (4 B x
/// 1 152 000 = 4 608 000 B): 86 952 016 B; plus the entity mirror (8 458 240 B, ADR-0050),
/// the exposure's growth (`EXPOSURE_GROWTH`, 115 264 B) and the visibility pair (`VIS_PAIR`)
/// before the store's pool is allocated. The live queue's start allocates the pool at
/// `Lighting::bake_pool_bytes` (256 MiB) under the adapter's storage binding, 128 MiB on
/// lavapipe (134 217 728 B).
#[test]
fn frame_bytes_hold_the_store_and_no_emissive_history() {
    let Some((device, queue)) = software() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, 1280, 720);
    frame.set_resolution(LightingResolution::Half);
    let before = frame.frame_bytes();
    let lighting = 640u64 * 360;
    let base = 130_267_216 - 2 * 8 * lighting - 2 * 16 * lighting + 3 * 8 * lighting;
    assert_eq!(base, 124_737_616);
    let (out, int) = (1920u64 * 1080, 1280u64 * 720);
    let base = base - 2 * 8 * out - 4 * (out - int);
    assert_eq!(base, 86_952_016);
    let pool = 128u64 << 20;
    println!("frame_bytes at 1280x720: {before} B before the store, pool {pool} B");
    let base = base + VIS_PAIR + ENTITY_MIRROR + EXPOSURE_GROWTH;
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
    frame
        .light_mut()
        .start_bake_queue(&gpu, svet_render::bake::queue_settings(), 1.0);
    let after = frame.frame_bytes();
    println!("frame_bytes with the store: {after} B");
    assert_eq!(after, base + pool);
}

/// The visibility pair and its samples in `frame_bytes`: at 1280 x 720 on the half tier, 20 B
/// a lighting pixel, 4 608 000 B over the inventory with the direct pair
/// (`frame_bytes_hold_the_direct_pair`).
#[test]
fn frame_bytes_hold_the_visibility_pair() {
    let Some((device, queue)) = software() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, 1280, 720);
    frame.set_resolution(LightingResolution::Half);
    let lit = 640u64 * 360;
    let pair = 2 * 8 * lit;
    let samples = 4 * lit;
    println!(
        "frame_bytes at 1280x720, half tier: {} B, the pair {pair} B, the samples {samples} B",
        frame.frame_bytes()
    );
    assert_eq!(pair + samples, VIS_PAIR);
    assert_eq!(VIS_PAIR, 4_608_000);
    assert_eq!(
        frame.frame_bytes(),
        with_direct_inventory(1280, 720) + VIS_PAIR
    );
}

/// `frame_bytes`' inventory at `w` x `h` on the half tier, the direct pair in it and the
/// visibility pair not (as `frame_bytes_hold_the_direct_pair` counts it).
fn with_direct_inventory(w: u32, h: u32) -> u64 {
    let px = u64::from(w) * u64::from(h);
    let (lw, lh) = (w.div_ceil(2), h.div_ceil(2));
    let lit = u64::from(lw) * u64::from(lh);
    let strata = u64::from(lw.div_ceil(3)) * u64::from(lh.div_ceil(3));
    let tiles = 16 * u64::from(w.div_ceil(8) * h.div_ceil(8));
    px * (2 * (16 + 8) + 8)
        + px * 4
        + lit * (2 * (16 + 8) + 8 + 2 * 8 + 2 * 8 + 2 * 8 + 8)
        + strata * 8
        + tiles
        + 32
        + 16
        + EXPOSURE_BUFFERS
        + ENTITY_MIRROR
        + 3 * 8 * lit
}

/// The direct target and its accumulation pair (ADR-0044) in `frame_bytes`: at 1280 x 720 on
/// the half tier (640 x 360 lighting pixels), three `rgba16float` targets of 8 B a lighting
/// pixel, 5 529 600 B, the difference between the frame's count and its inventory without
/// them (and without the visibility pair, `VIS_PAIR`).
#[test]
fn frame_bytes_hold_the_direct_pair() {
    let Some((device, queue)) = software() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, 1280, 720);
    frame.set_resolution(LightingResolution::Half);
    let px = 1280u64 * 720;
    let lit = 640u64 * 360;
    // The inventory at the half tier: the hit buffers twice and the layers, transmittance; the
    // output; the half grid's hit buffers twice; the irradiance, direct, two accumulations, two
    // direct accumulations, two moments, two filters, the indirect; the strata; the tiles; the
    // split walk's stub (32 B) and dispatch (16 B); the exposure's buffers (`EXPOSURE_BUFFERS`);
    // and the entity mirror. A meter tile is 16 B.
    let strata = 640u64.div_ceil(3) * 360u64.div_ceil(3);
    let tiles = 16 * u64::from(1280u32.div_ceil(8) * 720u32.div_ceil(8));
    let without_direct = px * (2 * (16 + 8) + 8)
        + px * 4
        + lit * (2 * (16 + 8) + 8 + 2 * 8 + 2 * 8 + 2 * 8 + 8)
        + strata * 8
        + tiles
        + 32
        + 16
        + EXPOSURE_BUFFERS
        + ENTITY_MIRROR;
    let direct = 3 * 8 * lit;
    println!(
        "frame_bytes at 1280x720, half tier: {} B, the direct pair {direct} B",
        frame.frame_bytes()
    );
    assert_eq!(direct, 5_529_600);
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

/// The test devices' pipeline cache skips a software adapter: no cache file is named for it,
/// none is open after its device opens, the renderer builds through no cache, and a write-back
/// writes nothing (Plan 0094 Phase 2a bar 4, the gate's half; a software driver's cache holds
/// no compiled code, 84 B of data on llvmpipe).
#[test]
fn a_software_adapter_opens_no_pipeline_cache() {
    use svet_render::test_support::{
        device_on, open_pipeline_cache_file, pipeline_cache_file, pipeline_cache_root,
        software_adapter, write_back_pipeline_cache,
    };
    let Some(adapter) = software_adapter() else {
        return;
    };
    let key = wgpu::util::pipeline_cache_key(&adapter.get_info());
    let dir = pipeline_cache_root().zip(key).map(|(r, k)| r.join(k));
    let files = || {
        dir.as_ref()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map_or(0, Iterator::count)
    };
    let before = files();
    assert_eq!(pipeline_cache_file(&adapter), None);
    let (_device, _queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    assert_eq!(open_pipeline_cache_file(), None);
    assert!(svet_render::debug::pipeline_cache_data().is_none());
    write_back_pipeline_cache();
    assert_eq!(files(), before, "files under {dir:?}");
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
    // SAFETY: set before this process loads a driver, on the test's only thread that reads
    // the environment; nextest runs each test in a process of its own.
    unsafe {
        std::env::set_var("__GL_SHADER_DISK_CACHE", "0");
        std::env::set_var("MESA_SHADER_CACHE_DISABLE", "true");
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

/// Readings run by hand: `cargo nextest run -p svet-render --run-ignored only -E
/// 'test(=reading::<name>)'`; the soak and full tiers leave this module out by its name.
mod reading {
    use super::*;

    /// Plan 0094 Phase 2a bar 4, as a reading first: on the software adapter and on the
    /// high-performance one, a frame's pipelines (`Frame::with_sizes` at 853 x 480 to 1280 x
    /// 720 and `prepare_entities`, the light pass's two default variants) built on a device
    /// under an empty pipeline cache (`debug::set_pipeline_cache`), the cache's data taken,
    /// then built again on a second device under a cache made from that data: both walls, the
    /// data's size and the warm over the cold, printed.
    #[test]
    #[ignore = "a reading"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the pipelines' build time"
    )]
    fn the_pipeline_cache_pays() {
        use svet_render::test_support::{
            device_on_uncached, high_performance_adapter, software_adapter,
        };
        for adapter in [software_adapter(), high_performance_adapter()]
            .into_iter()
            .flatten()
        {
            let name = adapter.get_info().name;
            if !adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
                println!("reading: pipeline cache on {name}: the adapter has no PIPELINE_CACHE");
                continue;
            }
            let build = |data: Option<&[u8]>| {
                let (device, queue) =
                    device_on_uncached(&adapter, 16 << 20, wgpu::Features::PIPELINE_CACHE);
                // SAFETY: the data is this process's own `get_data` from the same adapter, or none;
                // `fallback` takes an empty cache for data the driver refuses.
                let cache = unsafe {
                    device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                        label: Some("reading"),
                        data,
                        fallback: true,
                    })
                };
                svet_render::debug::set_pipeline_cache(Some(cache));
                let t = std::time::Instant::now();
                let f = Frame::with_sizes(&device, &queue, [853, 480], [1280, 720]);
                f.prepare_entities();
                let ms = t.elapsed().as_secs_f64() * 1e3;
                let out = svet_render::debug::pipeline_cache_data();
                svet_render::debug::set_pipeline_cache(None);
                (ms, out)
            };
            let (cold, data) = build(None);
            let Some(data) = data else {
                println!(
                    "reading: pipeline cache on {name}: no data from the backend; cold {cold:.0} ms"
                );
                continue;
            };
            let (warm, _) = build(Some(&data));
            let (again, _) = build(None);
            println!(
                "reading: pipeline cache on {name}: cold {cold:.0} ms, warm {warm:.0} ms ({:.2} of cold), cold again {again:.0} ms; {} B of data",
                warm / cold,
                data.len()
            );
        }
    }

    /// The CPU time of `Frame::encode` at the fly-through's default sizes (853 x 480 for a
    /// 1280 x 720 image under FSR 2, half-resolution lighting) over the one-chunk floor, on the
    /// high-performance adapter (`VK_DRIVER_FILES` picks another): 300 encodes after 20, each
    /// submitted and waited on, so the CPU times the encode alone. Prints p50 and p99.
    #[test]
    #[ignore = "a CPU timing reading; run by hand"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the encode's wall time on the CPU"
    )]
    fn encode_cpu_time_at_the_default_sizes() {
        let Some((device, queue, adapter)) =
            svet_render::test_support::high_performance_device(16 << 20, wgpu::Features::empty())
        else {
            return;
        };
        let gpu = mirrored(&device, &queue);
        let mut frame = Frame::with_sizes(&device, &queue, [853, 480], [1280, 720]);
        frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
            svet_render::settings::Fsr2Settings::default(),
        ));
        let light = LightSettings::default();
        let mut ms = Vec::new();
        for i in 0..320 {
            frame.advance();
            let params = frame.params(&gpu, &camera(), &light);
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let t = std::time::Instant::now();
            frame.encode(&mut enc, &gpu, &params, None);
            let dt = t.elapsed().as_secs_f64() * 1e3;
            queue.submit([enc.finish()]);
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the frame finishes");
            if i >= 20 {
                ms.push(dt);
            }
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "reading[{adapter}]: encode CPU p50 {:.4} ms, p99 {:.4} ms over {} encodes",
            ms[ms.len() / 2],
            ms[ms.len() * 99 / 100],
            ms.len()
        );
    }
}
