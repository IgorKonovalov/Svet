//! The `streamed` example's `run` on the software adapter (lavapipe), through the device helper
//! the example's `main` opens it with, plus lockstep vs threaded delta-fed residency parity
//! (Plan 0151 Phase 1).

use std::collections::BTreeSet;
use std::sync::Arc;
use svet_render::bake::{ChunkWork, Slice, queue_settings};
use svet_render::test_support::LightSetters;
use svet_render::{
    Camera, DeviceError, DevicePreference, Frame, GpuWorld, GpuWorldConfig, MirrorWindow,
    glam::Vec3, test_support, wgpu,
};
use svet_runtime::light::{StreamedView, queue_view};
use svet_world::stream::{Residency, Tier};
use svet_world::{
    AIR, ChunkCoord, FnSource, Material, MaterialTable, StreamConfig, Streamer, VoxelCoord, World,
};

#[allow(
    dead_code,
    reason = "the example's `main` prints its end; the test calls its `run`"
)]
#[path = "../examples/streamed.rs"]
mod example;

/// The frames the example's `main` allows.
const MAX_FRAMES: u32 = 3000;

/// The streamed terraces on lavapipe: the loop ends before its frame cap with the camera's
/// chunk resident full and holding a block of baked light (`run` gives a frame only then).
#[test]
fn the_example_ends_with_the_cameras_chunk_resident_and_lit() {
    let (device, queue) = match svet_render::headless_device(DevicePreference::Software) {
        Ok(dq) => dq,
        Err(DeviceError::NoAdapter(_)) if !test_support::software_required() => {
            println!("skipped: no software adapter");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let lit_at = example::run(&device, &queue, MAX_FRAMES).expect("the terraces stream");
    println!("resident and lit at frame {lit_at:?}");
    assert!(
        lit_at.is_some_and(|f| f < MAX_FRAMES),
        "the camera's chunk was not resident and lit within {MAX_FRAMES} frames"
    );
}

struct QueueArm {
    world: Arc<World>,
    res: svet_world::Residency,
    streamer: Streamer,
    gpu: GpuWorld,
    frame: Frame,
}

impl QueueArm {
    fn new<S: svet_world::WorldSource + Send + Sync + 'static>(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        table: &MaterialTable,
        source: Arc<S>,
        radii: Residency,
        threaded: bool,
    ) -> Self {
        let (writer, res) = World::new(table).into_writer();
        let world = Arc::clone(writer.world());
        let mut streamer = Streamer::new(
            source,
            StreamConfig {
                residency: radii,
                workers: 2,
                persist: Default::default(),
            },
        );
        streamer.set_prep(Some(Arc::new(ChunkWork::new(table))));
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
        radii: Residency,
        focus: VoxelCoord,
        threaded: bool,
    ) {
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
            position: Vec3::new(focus.0[0] as f32, focus.0[1] as f32, focus.0[2] as f32),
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
            let view = queue_view(
                &camera,
                self.frame.output_size(),
                Some(StreamedView {
                    streamer: &self.streamer,
                    r_full: radii.r_full,
                    light_radius: self.gpu.light_radius(),
                }),
            );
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

    fn baked_set(&self) -> BTreeSet<ChunkCoord> {
        let mut out = BTreeSet::new();
        for x in -4..=12 {
            for y in -4..=4 {
                for z in -4..=4 {
                    let c = ChunkCoord([x, y, z]);
                    if matches!(self.frame.light().store_holds(c), Some((true, _))) {
                        assert_eq!(self.streamer.tier(c), Some(Tier::Full));
                        out.insert(c);
                    }
                }
            }
        }
        out
    }
}

/// Lockstep and threaded `BakeQueue` fed by `sync_residency` + `queue_view` open and bake the
/// exact same resident full chunks across loads, demotions, evictions and `join_bake` handoff,
/// while keeping `streamer.full_chunks_strong_count() == 1` (zero `HashSet` CoW clones).
#[test]
fn lockstep_and_threaded_bake_queue_match_delta_residency() {
    let Some((device, queue)) = test_support::software_device(128 << 20, wgpu::Features::empty())
    else {
        return;
    };
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let source = Arc::new(FnSource(
        move |[_, _, z]: [i32; 3]| {
            if (0..8).contains(&z) { rock } else { AIR }
        },
    ));
    let radii = Residency {
        r_full: 2,
        r_lod: 3,
        hysteresis: 0,
        clip: None,
    };
    let mut lock = QueueArm::new(&device, &queue, &table, Arc::clone(&source), radii, false);
    let mut thr = QueueArm::new(&device, &queue, &table, source, radii, true);
    let ptr_thr_init = Arc::as_ptr(&thr.streamer.full_chunks()) as usize;
    assert_eq!(thr.streamer.full_chunks_strong_count(), 1);

    // Loads -> demotions & evictions -> `join_bake` handoff -> re-enabled bake thread.
    // Stepping by 3 chunks demotes the previous focus chunk (`d2 = 9 <= r_lod^2`) and evicts
    // the one before it (`d2 = 36 > r_lod^2`).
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
        assert_eq!(
            Arc::as_ptr(&thr.streamer.full_chunks()) as usize,
            ptr_thr_init,
            "zero HashSet CoW clones across threaded bake steps"
        );
        let lock_held = lock.baked_set();
        let thr_held = thr.baked_set();
        assert_eq!(lock_held, BTreeSet::from([focus.chunk()]));
        assert_eq!(lock_held, thr_held);
    }
}
