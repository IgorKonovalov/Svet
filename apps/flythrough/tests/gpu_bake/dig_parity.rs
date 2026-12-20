/// Plan 0165 Phase 2: digging into an emissive chunk while its reach-ring neighbour `[2, 0, 0]`
/// already has a pre-edit job in flight in `BakeQueue` (and no camera move withdraws it) marks
/// that in-flight neighbour stale and re-bakes it after the edit so every chunk including
/// `[2, 0, 0]` matches a fresh one-shot bake bit-for-bit.
#[test]
fn a_dug_row_matches_a_one_shot_bake_including_in_flight_neighbors() {
    use support::queue::{self, MAX_STEPS, SMALLEST, Setup, counts, rig};
    use svet_world::AIR;

    let (mut writer, _residency) = queue::world_of([3, 1, 1], AIR).into_writer();
    for x in 0..3i64 {
        queue::fill(
            &mut writer,
            [x * 64 + 24, 24, 24],
            [x * 64 + 32, 32, 31],
            ROCK,
        );
        queue::fill(
            &mut writer,
            [x * 64 + 24, 24, 31],
            [x * 64 + 32, 32, 32],
            ORE,
        );
    }
    let Some(mut q) = rig(
        writer,
        &Setup {
            near: 0,
            slice: SMALLEST,
            counts: BakeSettings {
                round: 32,
                brick_samples: 32,
                ..counts()
            },
            ..Setup::at([32.5, 32.5, 50.5])
        },
    ) else {
        return;
    };
    let one = ChunkCoord([1, 0, 0]);
    let two = ChunkCoord([2, 0, 0]);
    // Step at a small per-step sample count so chunk [2, 0, 0] opens in flight before chunk
    // [1, 0, 0] finishes.
    q.samples = Some(128);
    let mut n = 0;
    while q.frame.light().store().block(one).is_none() {
        q.step();
        n += 1;
        assert!(n < MAX_STEPS, "chunk 1 lands");
    }
    assert!(
        q.q().jobs().contains(&two) && q.frame.light().store().block(two).is_none(),
        "chunk [2, 0, 0] is already open in flight before the edit: jobs {:?}, block {:?}",
        q.q().jobs(),
        q.frame.light().store().block(two)
    );
    // Carve half of chunk 1's emissive ORE without moving the camera (no withdrawal).
    q.samples = Some(4_096);
    q.edit(&queue::box_op([88, 24, 24], [92, 28, 32], Mode::Carve));
    q.settle();
    let got = q.blocks();
    // Fresh mirror + emptied store one-shot bake of the edited world (reusing the compiled bake
    // pipeline rather than building a second full Frame).
    let fresh_cfg = svet_render::GpuWorldConfig {
        sync_budget_bytes: u64::MAX,
        window: svet_render::MirrorWindow::Fixed(q.world.extent()),
        ..q.cfg
    };
    let mut fresh_gpu = svet_render::GpuWorld::with_config(&q.device, &q.queue, fresh_cfg);
    fresh_gpu.set_focus(svet_world::VoxelCoord(
        q.camera.position.to_array().map(|v| v.floor() as i32),
    ));
    for _ in 0..2 {
        support::sync_now(&mut fresh_gpu, &q.world).expect("the mirror fits");
    }
    let extent = q.world.extent();
    q.frame
        .light_mut()
        .bake_until(&mut fresh_gpu, &q.world, extent, &q.counts, &mut |_| {})
        .expect("the world fits the pool");
    let fresh = q.blocks();
    for x in 0..3 {
        let c = [x, 0, 0];
        assert_eq!(
            got.get(&c),
            fresh.get(&c),
            "chunk {c:?} against a one-shot bake of the edited world"
        );
    }
}

/// Plan 0165 Phase 2: a synthetic dig burst whose final dig crosses from baked chunks into
/// unbaked chunks (whole digs) splits each whole dig's ring-1 bricks ahead of its untouched
/// bricks so ring 1 lands within `<= D+2` frames, leaves the whole dig's summary without
/// `VIS_BAKED` or `SKY_STALE` while untouched bricks wait (preserving `no_record` fallback), and
/// settles bit-identical to a fresh one-shot bake.
#[test]
fn a_dig_burst_splits_whole_dig_ring1_and_keeps_untouched_fallback() {
    use support::queue::{self, SMALLEST, Setup, counts, rig};
    use svet_render::internals::SUMMARY_AT;
    use svet_world::AIR;

    const VIS_WORD: usize = 7;
    const VIS_BAKED: u32 = 1 << 16;
    const SKY_STALE: u32 = 1 << 17;

    // 2 x 2 x 1 ground slab (z 0..16) with sky enabled: chunks [0, 0, 0] and [1, 0, 0] bake
    // first while [0, 1, 0] and [1, 1, 0] stay unbaked (64 ground bricks each).
    let (mut writer, _residency) = queue::world_of([2, 2, 1], AIR).into_writer();
    for cy in 0..2i64 {
        for cx in 0..2i64 {
            queue::fill(
                &mut writer,
                [cx * 64, cy * 64, 0],
                [cx * 64 + 64, cy * 64 + 64, 16],
                ROCK,
            );
        }
    }
    let Some(mut q) = rig(
        writer,
        &Setup {
            near: 0,
            slice: SMALLEST,
            light_radius: 1,
            counts: BakeSettings {
                round: 64,
                brick_samples: 256,
                ..counts()
            },
            ..Setup::at([64.0, 12.0, 40.0])
        },
    ) else {
        return;
    };
    // Face -y so [0, 0, 0] and [1, 0, 0] sit closer to the camera while [0, 1, 0] and [1, 1, 0]
    // wait behind.
    q.camera.yaw = -std::f32::consts::FRAC_PI_2;
    q.frame
        .set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    q.frame.light_mut().set_bake_queue(|bq| {
        bq.slice.dig_extra_ms = 0.0;
        bq.trace_digs = true;
    });
    // Bake chunks [0, 0, 0] and [1, 0, 0] at a small per-step sample count so [0, 1, 0] and
    // [1, 1, 0] remain unbaked when the dig burst starts.
    q.samples = Some(8_192);
    let baked_pair = [ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0])];
    let unbaked_pair = [ChunkCoord([0, 1, 0]), ChunkCoord([1, 1, 0])];
    for step in 0..200 {
        q.step();
        if baked_pair
            .iter()
            .all(|&c| q.frame.light().store().block(c).is_some())
        {
            break;
        }
        assert!(step < 199, "front pair baked");
    }
    q.samples = None;
    assert!(
        unbaked_pair
            .iter()
            .all(|&c| q.frame.light().store().block(c).is_none()),
        "back pair stays unbaked before the burst: {:?}",
        unbaked_pair.map(|c| q.frame.light().store().block(c).is_some())
    );

    // Burst of 4 digs inside the baked front pair, then dig 5 crossing into both unbaked chunks.
    let burst = [
        ([58, 50, 10], [62, 54, 16]),
        ([66, 50, 10], [70, 54, 16]),
        ([54, 54, 10], [58, 58, 16]),
        ([70, 54, 10], [74, 58, 16]),
    ];
    for (lo, hi) in burst {
        q.edit(&queue::box_op(lo, hi, Mode::Carve));
        q.step();
        q.step();
    }
    let whole_before = q.q().stats().digs_whole;
    let d5_lo = [60, 60, 10];
    let d5_hi = [68, 68, 16];
    q.edit(&queue::box_op(d5_lo, d5_hi, Mode::Carve));
    let st0 = q.step();
    assert_eq!(
        st0.digs_whole,
        whole_before + 2,
        "dig 5 hits both unbaked chunks as whole digs"
    );
    // At D+0: both whole chunks hold provisional blocks with unbaked, non-stale summaries (so
    // untouched bricks keep no-record fallback) and split ring-1 jobs (not all 64 bricks).
    let tr0 = q.q().dig_trace();
    for c in unbaked_pair {
        let blk = q.shown(c.0).expect("whole dig holds a provisional block");
        let sum_w8 = blk[SUMMARY_AT as usize + VIS_WORD + 1];
        assert_eq!(
            sum_w8 & (VIS_BAKED | SKY_STALE),
            0,
            "chunk {:?} summary must hold neither VIS_BAKED nor SKY_STALE while whole_rest waits: 0x{sum_w8:x}",
            c.0
        );
        let job = tr0
            .jobs
            .iter()
            .find(|j| j.coord == c.0 && j.dig && !j.stale)
            .unwrap_or_else(|| panic!("whole dig {:?} opened a ring-1 job at D+0: {:?}", c.0, tr0.jobs));
        assert!(
            job.bricks.len() < 16,
            "whole dig {:?} split ring-1 ({} bricks) instead of baking all 64 bricks",
            c.0,
            job.bricks.len()
        );
    }

    // Ring-1 bricks of dig 5 must land by D+2.
    let near = |b: [i32; 3]| {
        (0..3).all(|k| i64::from(b[k]) + 7 >= d5_lo[k] - 1 && i64::from(b[k]) <= d5_hi[k] + 1)
    };
    let reaches = |c: [i32; 3]| {
        (0..3).all(|k| i64::from(c[k]) * 64 + 63 >= d5_lo[k] - 1 && i64::from(c[k]) * 64 <= d5_hi[k] + 1)
    };
    let mut landed_at = None;
    for k in 1..=6 {
        q.step();
        let tr = q.q().dig_trace();
        let still_r1 = tr
            .jobs
            .iter()
            .any(|j| j.dig && !j.stale && j.bricks.iter().any(|b| near(b.0)))
            || tr.waiting.iter().any(|w| w.1 && reaches(w.0));
        if !still_r1 {
            landed_at = Some(k);
            break;
        }
    }
    assert!(
        landed_at.is_some_and(|k| k <= 2),
        "dig 5 ring-1 landed at D+{landed_at:?}, expected <= D+2"
    );

    // Settle and verify every chunk's summary and bricks are freshly baked with no stale flags.
    q.settle();
    assert_settled_baked_slab(&q.blocks(), VIS_WORD, VIS_BAKED, SKY_STALE);
}

fn assert_settled_baked_slab(
    got: &std::collections::BTreeMap<[i32; 3], Vec<u32>>,
    vis_word: usize,
    vis_baked: u32,
    sky_stale: u32,
) {
    use svet_render::internals::{BRICK_WORDS, SUMMARY_AT};
    for cy in 0..2 {
        for cx in 0..2 {
            let c = [cx, cy, 0];
            let blk = got.get(&c).expect("settled chunk holds a block");
            let sum_w8 = blk[SUMMARY_AT as usize + vis_word + 1];
            assert_eq!(
                sum_w8 & (vis_baked | sky_stale),
                vis_baked,
                "settled chunk {c:?} summary is freshly baked: 0x{sum_w8:x}"
            );
            let mut bricks = 0;
            for &d in &blk[..SUMMARY_AT as usize] {
                if d != 0 {
                    bricks += 1;
                    let end = (d >> 11) as usize;
                    let w8 = blk[end - BRICK_WORDS + vis_word + 1];
                    assert_eq!(
                        w8 & (vis_baked | sky_stale),
                        vis_baked,
                        "settled chunk {c:?} brick is freshly baked: 0x{w8:x}"
                    );
                }
            }
            assert!(bricks >= 60, "settled chunk {c:?} baked all bricks ({bricks})");
        }
    }
}

/// Plan 0165 Phase 3: two sequential `Frame` runs sharing one mirrored `Rig` and driven by the
/// shared `Stepper` (`device.poll` per frame) both drain `BakeQueue` deterministically within a
/// tight frame cap and produce identical baked blocks.
#[test]
fn two_sequential_frames_on_one_rig_both_drain_the_bake_queue() {
    use support::defects::{Stepper, queue_step};
    use support::queue::{self, blocks_of, camera_at, counts};
    use svet_render::{
        Frame,
        bake::{BakeSettings, Slice},
        exposure::Exposure,
        settings::Lighting,
    };
    use svet_world::{AIR, VoxelCoord};

    let (mut writer, _residency) = queue::world_of([1, 1, 1], AIR).into_writer();
    queue::fill(&mut writer, [24, 24, 24], [32, 32, 31], ROCK);
    queue::fill(&mut writer, [24, 24, 31], [32, 32, 32], ORE);
    let world = std::sync::Arc::clone(writer.world());
    drop((writer, _residency));
    let world = std::sync::Arc::try_unwrap(world).expect("sole world owner");
    let Some((device, queue)) = support::software_device(64 << 20) else {
        return;
    };
    let (writer, _) = world.into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let cfg = svet_render::GpuWorldConfig {
        budget_bytes: 64 << 20,
        ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = svet_render::GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([32, 32, 48]));
    support::sync_now(&mut gpu, &world).expect("the mirror fits");
    let mut rig = support::terms::Rig {
        device,
        queue,
        gpu,
        adapter: "llvmpipe".to_owned(),
        world,
        writer,
    };
    let cam = camera_at([32.5, 32.5, 50.5]);
    let bake_cfg = BakeSettings {
        round: 32,
        brick_samples: 32,
        ..counts()
    };

    let make_frame = |device: &svet_render::wgpu::Device, queue: &svet_render::wgpu::Queue| {
        let mut f = Frame::with_threads(
            device,
            queue,
            [16, 16],
            [16, 16],
            svet_render::ThreadPlan::here(Some(4)),
        );
        f.set_lighting(Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(8.0),
            bake_pool_bytes: 16 << 20,
            ..Lighting::default()
        });
        f.set_dt(1.0 / 60.0);
        f
    };

    let drain_one = |rig: &mut support::terms::Rig, mut f: Frame, label: &str| {
        f.light_mut()
            .start_bake_queue(&rig.gpu, bake_cfg.clone(), Slice::flat(5_000.0));
        f.light_mut().set_bake_coarse(0, 0);
        let mut s = Stepper::new(rig, f);
        assert!(s.wait, "shared Stepper must poll the device per frame");
        let mut frames = 0usize;
        while frames < 32 && !s.frame.light().bake_queue().is_some_and(|q| q.empty()) {
            queue_step(rig, &mut s.frame, &cam);
            s.run(rig, &cam);
            frames += 1;
        }
        assert!(
            s.frame.light().bake_queue().is_some_and(|q| q.empty()),
            "{label}: BakeQueue did not drain within 32 frames: {:?}",
            s.frame.light().bake_queue().map(|q| q.stats())
        );
        (frames, blocks_of(&s.frame, rig.world.extent()))
    };

    // Overlap only pipeline compilation for Frame 2 while Frame 1 runs sequentially on `rig`.
    let device2 = rig.device.clone();
    let queue2 = rig.queue.clone();
    let ((n1, b1), f2) = std::thread::scope(|s| {
        let h = s.spawn(|| {
            let mut f = make_frame(&device2, &queue2);
            f.light_mut().prepare_bake();
            f
        });
        let f1 = make_frame(&rig.device, &rig.queue);
        let r1 = drain_one(&mut rig, f1, "frame 1");
        (r1, h.join().expect("second frame built"))
    });
    let (n2, b2) = drain_one(&mut rig, f2, "frame 2");
    assert_eq!(b1.len(), 1, "frame 1 baked chunk in {n1} frames");
    assert_eq!(b2.len(), 1, "frame 2 baked chunk in {n2} frames");
    assert_eq!(b1, b2, "sequential frames on one rig match bit-for-bit");
}
