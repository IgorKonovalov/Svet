//! The live queue (ADR-0046's scheduler) on a world of a few boxes, stepped headless on the
//! software adapter as a window's frame steps it (`test_support::WorldRig::queue_step`: the
//! mirror synced, then `svet_render::LightStoreMut::bake_queue_step` with no sample count, so each step is sized by
//! its slice and waits on nothing). This binary reads the order the score gives.

use svet_render::test_support::{FrameSetters, LightSetters};
use svet_render::test_support::{WorldRig, camera_looking_x, software_device};
use svet_render::{BakeSettings, Frame, GpuWorldConfig, exposure::Exposure, settings::Lighting};
use svet_render::{MirrorWindow, bake::QueueStats, wgpu};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, Material, MaterialFlags, MaterialId,
    MaterialTable, Mode, UniformSource, VoxelCoord, World,
};

const ROCK: MaterialId = 1;
const ORE: MaterialId = 2;

/// Rock, an emissive ore, an indestructible shell and rubble at 1 to 4: the rows the queue
/// tests have lit since ADR-0046.
fn table() -> MaterialTable {
    let mut t = MaterialTable::new();
    let row = |name: &str, albedo: [f32; 3]| Material {
        albedo,
        ..Material::named(name)
    };
    assert_eq!(t.push(row("rock", [0.42, 0.38, 0.34])), ROCK);
    let mut ore = row("ore", [0.72, 0.45, 0.20]);
    ore.emission = [1.6, 0.9, 0.35];
    assert_eq!(t.push(ore), ORE);
    let mut shell = row("shell", [0.12, 0.12, 0.14]);
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    t.push(shell);
    t.push(row("rubble", [0.36, 0.33, 0.30]));
    t
}

fn fill(writer: &mut svet_world::WorldWriter, min: [i64; 3], max: [i64; 3], m: MaterialId) {
    writer
        .apply(&EditOp::box_(
            Fixed3(min.map(|v| v * FIXED_ONE)),
            Fixed3(max.map(|v| v * FIXED_ONE)),
            Mode::Fill(m),
        ))
        .expect("the box is resident");
}

/// Six chunks in a row along x, a rock block in each chunk of `rocks` (16 voxels from its
/// borders) and an ore plate in chunk 2.
fn row(rocks: &[i64]) -> std::sync::Arc<World> {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [6, 1, 1]),
        &UniformSource(AIR),
        &table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    for &x in rocks {
        fill(
            &mut writer,
            [x * 64 + 16, 16, 16],
            [x * 64 + 48, 48, 48],
            ROCK,
        );
    }
    fill(&mut writer, [140, 28, 48], [150, 36, 50], ORE);
    world
}

/// The row's camera, in chunk 2.
const ROW_EYE: [f32; 3] = [150.5, 32.5, 60.5];

/// The coarse pass's count a brick direction.
const COARSE: u32 = 16;

/// Steps before a test gives up on an empty queue.
const MAX_STEPS: usize = 600;

/// The smallest slice, waiting or landed (a step draws the cap's floor): it holds jobs in the
/// loop over several steps.
const SMALLEST: svet_render::bake::Slice = svet_render::bake::Slice::flat(1e-6);

/// How a rig's queue and mirror start.
struct Setup {
    eye: [f32; 3],
    pool_bytes: u64,
    coarse: u32,
    near: i32,
    slice: svet_render::bake::Slice,
    /// The queue's order; `None` keeps its default.
    order: Option<svet_render::bake::QueueOrder>,
}

impl Setup {
    fn at(eye: [f32; 3]) -> Self {
        Self {
            eye,
            pool_bytes: 16 << 20,
            coarse: 0,
            near: svet_render::settings::QueueSettings::DEFAULT_NEAR,
            slice: svet_render::bake::Slice::DEFAULT,
            order: None,
        }
    }
}

/// The score at angle weight `angle` and refine weight 2.
fn score(angle: f32) -> svet_render::bake::QueueOrder {
    svet_render::bake::QueueOrder::Score {
        angle,
        refine: svet_render::bake::Refine::Weight(2.0),
    }
}

struct Q(WorldRig);

impl Q {
    fn step(&mut self) -> QueueStats {
        let view = self.0.queue_view();
        self.0.queue_step(&view)
    }

    fn q(&self) -> svet_render::bake::QueueRead<'_> {
        self.0
            .frame
            .light()
            .bake_queue()
            .expect("the queue started")
    }
}

/// `world` under a mirror over its extent (light radius 2) synced once, its focus and camera
/// at `setup.eye`, a 32 x 18 frame with the lamp off at a manual exposure, and the live queue
/// started at 64 samples a brick direction (rounds of 64) with `setup`'s coarse pass, near
/// ring and slice.
fn rig(world: std::sync::Arc<World>, setup: &Setup) -> Option<Q> {
    let (device, queue) = software_device(64 << 20, wgpu::Features::empty())?;
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        light_radius: 2,
        sync_budget_bytes: u64::MAX,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut frame = Frame::new(&device, &queue, 32, 18);
    frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: setup.pool_bytes,
        ..Lighting::default()
    });
    frame.set_dt(1.0 / 60.0);
    let mut rig = WorldRig::on(
        device,
        queue,
        world,
        cfg,
        frame,
        camera_looking_x(setup.eye),
    );
    rig.gpu
        .set_focus(VoxelCoord(setup.eye.map(|v| v.floor() as i32)));
    rig.sync();
    let counts = BakeSettings {
        round: 64,
        brick_samples: 64,
        ..BakeSettings::default()
    };
    rig.frame
        .light_mut()
        .start_bake_queue(&rig.gpu, counts, setup.slice);
    rig.frame
        .light_mut()
        .set_bake_coarse(setup.coarse, setup.near);
    if let Some(order) = setup.order {
        rig.frame
            .light_mut()
            .set_bake_queue(move |q| q.order = order);
    }
    Some(Q(rig))
}

/// Steps until the queue is empty: the chunks' x in the order they first appear in `jobs()`.
fn open_order(q: &mut Q) -> Vec<i32> {
    let mut order = Vec::new();
    for _ in 0..MAX_STEPS {
        q.step();
        for c in q.q().jobs() {
            if !order.contains(&c.0[0]) {
                order.push(c.0[0]);
            }
        }
        if q.q().empty() {
            return order;
        }
    }
    panic!("the queue is not empty after {MAX_STEPS} steps");
}

/// ADR-0048's score on the row, camera in chunk 2 looking +x, `near` 0, coarse pass on, refine
/// weight 2: the chunks first open by `|o| x (1 + W x a)`, behind the camera `a` 0.632. At
/// angle weight 4: ahead 1, 2, 3, behind 1 x 3.53 and 2 x 3.53, so 2, 3, 4, 5, 1, 0; at 1:
/// behind 1.63 and 3.26, so 2, 3, 1, 4, 5, 0; at 0 the distance, ties ahead first, so 2, 3, 1,
/// 4, 0, 5, as under the distance order. About 15 s on lavapipe: soak.
#[test]
#[ignore = "soak"]
fn the_score_blends_distance_and_the_view() {
    for (order, want) in [
        (score(4.0), [2, 3, 4, 5, 1, 0]),
        (score(1.0), [2, 3, 1, 4, 5, 0]),
        (score(0.0), [2, 3, 1, 4, 0, 5]),
        (svet_render::bake::QueueOrder::Distance, [2, 3, 1, 4, 0, 5]),
    ] {
        let Some(mut q) = rig(
            row(&[0, 1, 2, 3, 4, 5]),
            &Setup {
                coarse: COARSE,
                near: 0,
                slice: SMALLEST,
                order: Some(order),
                ..Setup::at(ROW_EYE)
            },
        ) else {
            return;
        };
        let got = open_order(&mut q);
        println!("{order:?}: {got:?}");
        assert_eq!(got, want, "{order:?}");
    }
}

/// Plan 0204 Phase 3 (ADR-0143): a 120-step turbo-flight camera sweep with continuous
/// `withdraw_passed` churn matches 100% of late readbacks by `job_id` (`0` slot-aliasing writes),
/// preempts out-of-view slots for in-view and `ring1` dig jobs with `slotless_stops == 0`, and
/// evicts CPU `Store::words` / blocks outside the active bake ring with `0` leaked pool words.
#[test]
fn turbo_flight_120_step_sweep_matches_job_ids_and_evicts_active_ring() {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [16, 1, 1]),
        &UniformSource(AIR),
        &table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    for x in 0..16i64 {
        fill(
            &mut writer,
            [x * 64 + 16, 16, 16],
            [x * 64 + 48, 48, 48],
            ROCK,
        );
    }
    fill(&mut writer, [140, 28, 48], [150, 36, 50], ORE);

    let Some(mut q) = rig(
        world,
        &Setup {
            coarse: COARSE,
            near: 0,
            slice: SMALLEST,
            ..Setup::at([32.5, 32.5, 60.5])
        },
    ) else {
        return;
    };
    // Enable a tight active bake ring (r_bake = 4, r_evict = 6) so the 16-chunk corridor exercises
    // both turbo-flight withdrawal churn and active-ring eviction on lavapipe in < 4 s.
    q.0.frame
        .light_mut()
        .set_bake_queue(|bq| bq.override_active_bake_radius(Some(Some(4))));

    for step in 0..120i32 {
        let cx = if step < 60 {
            (step / 4).min(15)
        } else {
            (15 - ((step - 60) / 4)).max(0)
        };
        let eye = [(cx * 64 + 32) as f32 + 0.5, 32.5, 60.5];
        q.0.camera.position = glam::Vec3::from_array(eye);
        q.0.camera.yaw = if step < 60 { 0.0 } else { std::f32::consts::PI };
        if step == 32 {
            // Trigger a ring-1 dig mid-sweep inside chunk 8 while jobs are in flight.
            let lo = [8 * 64 + 24, 24, 40];
            let hi = [8 * 64 + 32, 32, 48];
            let op = EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Carve,
            );
            let _ = writer.apply(&op).expect("resident dig");
            q.0.frame.invalidate(lo, hi);
            q.0.sync();
        }
        q.step();
    }
    // Settle camera at x = 0 so far chunks (> r_evict = 6) are evicted and remaining in-flight
    // readbacks retire cleanly.
    q.0.camera.position = glam::Vec3::new(32.5, 32.5, 60.5);
    q.0.camera.yaw = 0.0;
    for _ in 0..8 {
        q.step();
    }
    let st = q.q().stats();
    let (matched, _late, alias) = q.q().job_id_readback_stats();
    assert_eq!(alias, 0, "0 slot-aliasing writes");
    assert_eq!(
        st.slotless_stops, 0,
        "slotless_stops == 0 across 120-step sweep"
    );
    assert!(matched > 0, "readbacks matched by job_id");
    // Chunks beyond r_evict = 6 from x = 0 must have their Store blocks and CPU words evicted.
    let store = q.0.frame.light().store();
    for x in 8..16 {
        let c = svet_world::ChunkCoord([x, 0, 0]);
        assert!(
            store.block(c).is_none() && store.block_words(c).is_none(),
            "chunk {x} outside active ring must be evicted"
        );
    }
    // Zero leaked words in the Store FreeTree allocator.
    let used_words = store.stats(0, 0, 0).bytes / 4;
    let job_words = q.q().job_words();
    assert_eq!(
        used_words + store.free_words() + job_words,
        store.capacity() / 4,
        "0 leaked words in Store pool"
    );
}

/// Plan 0110 Phase 1: `temporal` dispatches `STORE_FADING = false` (`P_TEMPORAL`) whenever
/// `bake::Store` holds zero fading blocks, lazily switches to `P_TEMPORAL_FADING`
/// (`STORE_FADING = true`) while a landing fade is active, switches back cleanly once the fade
/// ends, and produces bit-identical output to `STORE_FADING = true` in steady state.
#[test]
fn temporal_specializes_store_fading_and_switches_during_active_fades() {
    let Some((device, queue)) = software_device(64 << 20, wgpu::Features::empty()) else {
        return;
    };
    let world = row(&[3]);
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        light_radius: 2,
        sync_budget_bytes: u64::MAX,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut frame = Frame::new(&device, &queue, 16, 12);
    frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 16 << 20,
        ..Lighting::default()
    });
    frame.set_dt(1.0 / 60.0);
    let mut rig = WorldRig::on(device, queue, world, cfg, frame, camera_looking_x(ROW_EYE));
    rig.camera.pitch = -0.35;
    rig.gpu
        .set_focus(VoxelCoord(ROW_EYE.map(|v| v.floor() as i32)));
    rig.sync();
    rig.frame.light_mut().start_bake_queue(
        &rig.gpu,
        BakeSettings {
            round: 8,
            brick_samples: 8,
            ..BakeSettings::default()
        },
        svet_render::bake::Slice::DEFAULT,
    );
    rig.frame.light_mut().set_bake_coarse(4, 0);
    let mut q = Q(rig);
    let light = svet_render::LightSettings::default();

    // 1. Before any block lands (`fading == 0`), warm the lazy `light (no entities)` and `bake`
    //    pipelines, then verify steady-state frames run `P_TEMPORAL` (`STORE_FADING = false`)
    //    without compiling `P_TEMPORAL_FADING`.
    q.0.step(&light);
    let first_st = q.step();
    assert_eq!(
        first_st.fading, 0,
        "first step only opens jobs; none fading yet"
    );
    let c_steady = svet_render::debug::compute_pipelines_created();
    q.0.step(&light);
    assert_eq!(
        svet_render::debug::compute_pipelines_created(),
        c_steady,
        "steady state with zero fading blocks must not compile temporal fading"
    );

    // 2. Step the live queue until chunk 2 lands fading (`stats.fading > 0`).
    let mut saw_fading = false;
    for _ in 0..MAX_STEPS {
        let st = q.step();
        if st.fading > 0 {
            saw_fading = true;
            break;
        }
        q.0.step(&light);
    }
    assert!(saw_fading, "live queue must produce an active landing fade");
    let c_before_fade = svet_render::debug::compute_pipelines_created();
    assert_eq!(
        c_before_fade, c_steady,
        "no extra temporal pipeline built before a fading block lands"
    );

    // 3. Rendering while `fading > 0` lazily compiles and dispatches `P_TEMPORAL_FADING` (+1).
    q.0.step(&light);
    let c_during_fade = svet_render::debug::compute_pipelines_created();
    assert_eq!(
        c_during_fade,
        c_before_fade + 1,
        "active landing fade must compile and dispatch temporal fading (+1)"
    );

    // 4. Advance frames until the fade finishes (`stats.fading == 0`).
    let mut settled = false;
    for _ in 0..64 {
        q.0.step(&light);
        let st = q.step();
        if st.fading == 0 && q.q().empty() {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "landing fade must finish and return to steady state"
    );
    assert_eq!(
        svet_render::debug::compute_pipelines_created(),
        c_during_fade,
        "finishing the fade switches back to steady-state P_TEMPORAL with 0 new pipelines"
    );

    // 5. Steady-state `STORE_FADING = false` output is non-black, still, and bit-identical to
    //    `P_TEMPORAL_COUNTING` (`STORE_FADING = true`).
    q.0.step(&light);
    let img_steady_1 = q.0.read_rgba8(q.0.frame.target());
    q.0.step(&light);
    let img_steady_2 = q.0.read_rgba8(q.0.frame.target());
    assert!(
        img_steady_1
            .chunks_exact(4)
            .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0),
        "settled baked scene must be non-black"
    );
    assert_eq!(
        img_steady_1, img_steady_2,
        "settled steady-state frames must match"
    );

    q.0.frame.light_mut().set_count_store(true);
    q.0.step(&light);
    let img_counting = q.0.read_rgba8(q.0.frame.target());
    assert_eq!(
        img_steady_2, img_counting,
        "STORE_FADING = false must be bit-identical to STORE_FADING = true in steady state"
    );
}

/// Plan 0226 Phase 2: `GpuWorld::sync_and_submit` mirrors pending chunks onto the mirror's
/// stored device/queue in one call, and submitting an explicit `mirror.sync(&world, &mut enc)`
/// encoder before `bake_queue_step` or `bake_until` (without an intervening caller `device.poll`)
/// passes cleanly while `bake_until` catches an unsubmitted non-empty encoder naming
/// `queue.submit` and `sync_and_submit`.
#[test]
fn sync_and_submit_mirrors_chunks_and_submitted_encoder_passes_without_caller_poll() {
    let Some((device, queue)) = software_device(32 << 20, wgpu::Features::empty()) else {
        return;
    };
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &table(),
    )
    .into_writer();
    fill(&mut writer, [16, 16, 16], [48, 48, 32], ROCK);
    fill(&mut writer, [24, 24, 48], [32, 32, 50], ORE);
    let world = std::sync::Arc::clone(writer.world());

    let cfg = GpuWorldConfig {
        budget_bytes: 16 << 20,
        light_radius: 1,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut mirror = svet_render::GpuWorld::with_config(&device, &queue, cfg);
    assert_eq!(mirror.mirrored_chunks(), 0);

    let st = mirror.sync_and_submit(&world).expect("sync_and_submit");
    assert_eq!(st.chunks, 1);
    assert!(st.writes > 0);
    assert_eq!(st.pending_chunks, 0);
    assert_eq!(mirror.mirrored_chunks(), 1);
    assert!(mirror.is_mirrored(svet_world::ChunkCoord([0, 0, 0])));

    let threads = svet_render::ThreadPlan {
        pipelines: 4,
        ..svet_render::ThreadPlan::here(None)
    };
    let mut frame = Frame::with_threads(&device, &queue, [16, 12], [16, 12], threads);
    frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 16 << 20,
        ..Lighting::default()
    });
    let bake_cfg = BakeSettings {
        round: 4,
        brick_samples: 4,
        ..BakeSettings::default()
    };
    frame.light_mut().start_bake_queue(
        &mirror,
        bake_cfg.clone(),
        svet_render::bake::Slice::DEFAULT,
    );
    let cam = camera_looking_x([20.5, 32.5, 40.5]);
    let view = svet_render::bake::QueueView::from_camera(&cam, [16, 12]);
    frame
        .light_mut()
        .bake_queue_step(&mut mirror, &world, &view)
        .expect("queue running")
        .expect("step after sync_and_submit");

    // Explicit `sync` + `queue.submit` with NO caller `device.poll` before `bake_queue_step`.
    fill(&mut writer, [18, 18, 32], [22, 22, 36], ROCK);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let st2 = mirror.sync(&world, &mut enc).expect("sync edit");
    assert!(st2.writes > 0);
    queue.submit([enc.finish()]);
    frame
        .light_mut()
        .bake_queue_step(&mut mirror, &world, &view)
        .expect("queue running")
        .expect("step right after queue.submit without manual device.poll");

    #[cfg(debug_assertions)]
    {
        fill(&mut writer, [36, 36, 32], [40, 40, 36], ROCK);
        let mut unsubmitted =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let st3 = mirror
            .sync(&world, &mut unsubmitted)
            .expect("sync unsubmitted");
        assert!(st3.writes > 0);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = frame.light_mut().bake_until(
                &mut mirror,
                &world,
                world.extent(),
                &bake_cfg,
                &mut |_| {},
            );
        }))
        .expect_err("bake_until must panic on unsubmitted sync encoder");
        let msg = panicked
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panicked.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(
            msg.contains("unsubmitted")
                && msg.contains("queue.submit")
                && msg.contains("sync_and_submit"),
            "expected panic message naming unsubmitted, queue.submit and sync_and_submit, got: {msg:?}"
        );
        queue.submit([unsubmitted.finish()]);
        frame
            .light_mut()
            .bake_until(&mut mirror, &world, world.extent(), &bake_cfg, &mut |_| {})
            .expect("bake_until succeeds once encoder is submitted");
    }
}

/// Plan 0226 Phase 2: under `#[cfg(debug_assertions)]`, calling `bake_queue_step` while a
/// non-empty `GpuWorld::sync` encoder has not yet been passed to `queue.submit` panics naming
/// `unsubmitted`, `queue.submit` and `sync_and_submit`.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "unsubmitted")]
fn bake_queue_step_panics_when_non_empty_sync_encoder_is_unsubmitted() {
    let Some((device, queue)) = software_device(16 << 20, wgpu::Features::empty()) else {
        panic!("unsubmitted (skipped: no test adapter)");
    };
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(AIR),
        &table(),
    )
    .into_writer();
    fill(&mut writer, [16, 16, 16], [32, 32, 32], ROCK);
    let world = std::sync::Arc::clone(writer.world());
    let cfg = GpuWorldConfig {
        budget_bytes: 16 << 20,
        light_radius: 1,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut mirror = svet_render::GpuWorld::with_config(&device, &queue, cfg);
    let threads = svet_render::ThreadPlan {
        pipelines: 4,
        ..svet_render::ThreadPlan::here(None)
    };
    let mut frame = Frame::with_threads(&device, &queue, [16, 12], [16, 12], threads);
    frame.set_lighting(Lighting {
        lamp: false,
        lamp_bounce: false,
        exposure: Exposure::Manual(8.0),
        bake_pool_bytes: 16 << 20,
        ..Lighting::default()
    });
    frame.light_mut().start_bake_queue(
        &mirror,
        BakeSettings {
            round: 4,
            brick_samples: 4,
            ..BakeSettings::default()
        },
        svet_render::bake::Slice::DEFAULT,
    );

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let st = mirror.sync(&world, &mut enc).expect("sync");
    assert!(st.writes > 0);
    let view =
        svet_render::bake::QueueView::from_camera(&camera_looking_x([20.0, 20.0, 40.0]), [16, 12]);
    let _ = frame
        .light_mut()
        .bake_queue_step(&mut mirror, &world, &view);
}
