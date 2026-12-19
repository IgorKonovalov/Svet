// `gpu_bake`'s delta-fed residency parity test (Plan 0151 Phase 1), included by `gpu_bake.rs`.

struct DeltaArm {
    world: std::sync::Arc<World>,
    res: svet_world::Residency,
    streamer: svet_world::Streamer,
    gpu: svet_render::GpuWorld,
    frame: Frame,
}

impl DeltaArm {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        radii: svet_world::stream::Residency,
        threaded: bool,
    ) -> Self {
        use std::sync::Arc;
        use svet_render::bake::{ChunkWork, Slice, queue_settings};
        use svet_render::{GpuWorld, GpuWorldConfig, MirrorWindow};
        use svet_world::{AIR, FnSource, StreamConfig, Streamer};

        let table = cave_table();
        let source = Arc::new(FnSource(|[_, _, z]: [i32; 3]| {
            if (0..8).contains(&z) { ROCK } else { AIR }
        }));
        let (writer, res) = World::new(&table).into_writer();
        let world = Arc::clone(writer.world());
        let mut streamer = Streamer::new(
            source,
            StreamConfig {
                residency: radii,
                workers: 2,
                persist: Default::default(),
            },
        );
        streamer.set_prep(Some(Arc::new(ChunkWork::new(&table))));
        let gpu = GpuWorld::with_config(
            device,
            queue,
            GpuWorldConfig {
                budget_bytes: 128 << 20,
                light_radius: 1,
                ..GpuWorldConfig::new(MirrorWindow::Follow { side: 9 })
            },
        );
        let mut frame = Frame::new(device, queue, 64, 36);
        let mut settings = queue_settings();
        settings.brick_samples = 32;
        frame
            .light_mut()
            .start_bake_queue(&gpu, settings, Slice::DEFAULT);
        frame.light_mut().set_bake_coarse(0, 1);
        frame.light_mut().set_bake_queue(|q| q.trace_digs = true);
        frame.light_mut().share_bake_world(Arc::clone(&world));
        frame.light_mut().set_bake_thread(threaded);
        Self {
            world,
            res,
            streamer,
            gpu,
            frame,
        }
    }

    fn drive(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        radii: svet_world::stream::Residency,
        focus: svet_world::VoxelCoord,
        threaded: bool,
    ) {
        use svet_render::bake::{QueueView, ResidentFn};

        self.streamer.update(&[focus]);
        let ev = self.streamer.wait_idle(&mut self.res);
        self.gpu.apply_events(&ev);
        self.frame
            .light_mut()
            .take_prepared(&ev.prepared, &self.world);
        self.gpu.set_focus(focus);
        let mut enc = device.create_command_encoder(&Default::default());
        self.gpu.sync(&self.world, &mut enc).expect("mirror fits");
        queue.submit([enc.finish()]);
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let camera = Camera {
            position: [focus.0[0] as f32, focus.0[1] as f32, focus.0[2] as f32].into(),
            yaw: 0.0,
            pitch: -0.3,
            vfov: 1.2,
        };
        let baked_before = self
            .frame
            .light()
            .bake_queue()
            .map_or(0, |q| q.stats().baked);
        let mut idle_streak = 0u32;
        for _ in 0..400 {
            self.frame.light_mut().sync_residency(&self.streamer);
            assert_eq!(self.streamer.full_chunks_strong_count(), 1);
            let view = QueueView {
                resident: Some(ResidentFn::tracked()),
                hold: Some(radii.r_full + self.gpu.light_radius() + 1),
                full_radius: Some(radii.r_full),
                lod_radius: Some(radii.r_lod),
                ..QueueView::from_camera(&camera, self.frame.output_size())
            };
            let st = self
                .frame
                .light_mut()
                .bake_queue_step(&mut self.gpu, &self.world, &view)
                .expect("queue runs")
                .expect("queue step");
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            if threaded {
                self.frame.light().wait_bake_step();
            }
            assert_eq!(self.streamer.full_chunks_strong_count(), 1);
            if st.baked > baked_before && st.jobs == 0 && st.coarse == 0 {
                idle_streak += 1;
                if idle_streak >= 6 {
                    break;
                }
            } else {
                idle_streak = 0;
            }
        }
    }

    fn baked_set(&self) -> std::collections::BTreeSet<ChunkCoord> {
        let mut out = std::collections::BTreeSet::new();
        for x in -4..=12 {
            for y in -4..=4 {
                for z in -4..=4 {
                    let c = ChunkCoord([x, y, z]);
                    if matches!(self.frame.light().store_holds(c), Some((true, _))) {
                        assert_eq!(
                            self.streamer.tier(c),
                            Some(svet_world::stream::Tier::Full),
                            "baked chunk {c:?} must be resident full"
                        );
                        out.insert(c);
                    }
                }
            }
        }
        out
    }
}

/// Lockstep and threaded `BakeQueue` open and bake the exact same resident full chunks across
/// loads, demotions, evictions and `join_bake` handoff when fed deltas via
/// `LightStoreMut::sync_residency`, while `streamer.full_chunks_strong_count() == 1` holds on
/// every threaded step (zero `Arc<HashSet>` CoW clones).
#[test]
fn delta_residency_matches_lockstep_and_threaded_across_loads_demotions_evictions_and_join() {
    use std::sync::Arc;
    use svet_world::VoxelCoord;
    use svet_world::stream::Residency;

    let Some((device, queue)) =
        svet_render::test_support::software_device(128 << 20, wgpu::Features::empty())
    else {
        return;
    };
    let radii = Residency {
        r_full: 2,
        r_lod: 3,
        hysteresis: 0,
        clip: None,
    };
    let mut lock = DeltaArm::new(&device, &queue, radii, false);
    let mut thr = DeltaArm::new(&device, &queue, radii, true);
    let init_ptr = Arc::as_ptr(&thr.streamer.full_chunks()) as usize;
    assert_eq!(thr.streamer.full_chunks_strong_count(), 1);

    // Loads -> demotions & evictions -> `join_bake` handoff -> re-enabled bake thread.
    for (focus, toggle) in [
        (VoxelCoord([32, 32, 24]), None),
        (VoxelCoord([224, 32, 24]), None),
        (VoxelCoord([416, 32, 24]), Some(false)),
        (VoxelCoord([608, 32, 24]), Some(true)),
    ] {
        if let Some(on) = toggle {
            thr.frame.light_mut().set_bake_thread(on);
        }
        let thr_on = toggle.unwrap_or(true);
        lock.drive(&device, &queue, radii, focus, false);
        thr.drive(&device, &queue, radii, focus, thr_on);
        assert_eq!(thr.frame.light().bake_thread_running(), thr_on);
        assert_eq!(thr.streamer.full_chunks_strong_count(), 1);
        assert_eq!(Arc::as_ptr(&thr.streamer.full_chunks()) as usize, init_ptr);
        let a = lock.baked_set();
        let b = thr.baked_set();
        assert_eq!(a, std::collections::BTreeSet::from([focus.chunk()]));
        assert_eq!(a, b, "lockstep vs threaded mismatch at {focus:?}");
    }
}

/// Plan 0168 Phase 3: running a 240-frame streamed bake session spawns `<= N` standing
/// `bake list` worker threads once at queue init and reuses them across openings and censuses
/// without spawning additional OS threads.
#[test]
fn standing_bake_list_pool_reuses_threads_over_240_streamed_steps() {
    use svet_render::bake::QueueView;
    use svet_world::VoxelCoord;
    use svet_world::stream::Residency;

    let Some((device, queue)) =
        svet_render::test_support::software_device(128 << 20, wgpu::Features::empty())
    else {
        return;
    };
    let radii = Residency {
        r_full: 2,
        r_lod: 3,
        hysteresis: 0,
        clip: None,
    };
    let mut arm = DeltaArm::new(&device, &queue, radii, false);
    let max_threads = svet_render::ThreadPlan::here(None).logical.clamp(1, 8);
    let (threads_init, batches_init) = arm
        .frame
        .light_mut()
        .bake_queue_mut()
        .expect("queue")
        .list_pool_stats();
    assert_eq!(batches_init, 0);
    assert!(
        threads_init <= max_threads,
        "spawned {threads_init} > {max_threads}"
    );

    for step in 0..240i32 {
        let focus = VoxelCoord([32 + step * 4, 32, 24]);
        if step % 40 == 0 {
            arm.streamer.update(&[focus]);
            let ev = arm.streamer.wait_idle(&mut arm.res);
            arm.gpu.apply_events(&ev);
            arm.frame
                .light_mut()
                .take_prepared(&ev.prepared, &arm.world);
            arm.gpu.set_focus(focus);
            svet_render::test_support::sync_now(&mut arm.gpu, &arm.world).expect("mirror fits");
            arm.frame.light_mut().sync_residency(&arm.streamer);
        }
        let eye = [focus.0[0] as f32, focus.0[1] as f32, focus.0[2] as f32];
        let view = QueueView {
            eye,
            forward: [1.0, 0.0, 0.0],
            resident: Some(svet_render::bake::ResidentFn::tracked()),
            samples: Some(64),
            hold: Some(4),
            half_angle: 1.0,
            frustum: None,
            full_radius: Some(radii.r_full),
            lod_radius: Some(radii.r_lod),
            focal_px: None,
        };
        if step == 120 {
            let _ = arm
                .frame
                .light_mut()
                .bake_queue_mut()
                .expect("queue")
                .listing_census(&arm.gpu, &arm.world, &view);
        }
        let _ = arm
            .frame
            .light_mut()
            .bake_queue_step(&mut arm.gpu, &arm.world, &view)
            .expect("bake step")
            .expect("queue step");
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
    }

    let (threads_after, batches_after) = arm
        .frame
        .light_mut()
        .bake_queue_mut()
        .expect("queue")
        .list_pool_stats();
    assert_eq!(
        threads_after, threads_init,
        "standing pool must not spawn extra threads after init"
    );
    assert!(
        batches_after > 0,
        "240-frame streamed bake should dispatch multi-chunk batches on the standing pool"
    );
}
