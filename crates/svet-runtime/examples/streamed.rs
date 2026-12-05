//! A streamed world stepped headless with the runtime's parts and the game's own loop: each
//! frame the fixed step runs the game's ticks, the streamer follows the camera, the mirror
//! syncs, the radius rule reads the mirror's pressure, and the live light queue steps under the
//! view `queue_view` builds. It ends when the camera's chunk is resident and lit, and prints
//! the frame it got there.
//!
//!     cargo run -p svet-runtime --example streamed
//!
//! `docs/consumer-guide.md`'s "The runtime's parts" quotes this file, and
//! `tests/gpu_runtime_example.rs` mounts it as a module and runs `run` on the software adapter.

use std::sync::Arc;
use svet_render::bake::{Budget, ChunkWork, QueueView, queue_settings};
use svet_render::{Camera, DevicePreference, Frame, GpuWorld, GpuWorldConfig, MirrorWindow};
use svet_render::{glam::Vec3, wgpu};
use svet_runtime::light::{QueueStep, StreamedView, queue_view};
use svet_runtime::streaming::{PressureTerms, RadiusRule};
use svet_runtime::tick::FixedStep;
use svet_world::stream::Residency;
use svet_world::{AIR, FnSource, Material, MaterialTable, StreamConfig, Streamer, World};

type Error = Box<dyn std::error::Error>;

/// Steps rock terraces (a voxel higher each 16 voxels in x and y) streamed around a camera
/// above them, each frame 1/60 s of game time, until the camera's chunk is resident full and
/// holds a block of baked light; gives that frame's count, `None` if `max_frames` ran first.
pub fn run(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    max_frames: u32,
) -> Result<Option<u32>, Error> {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let ground = FnSource(move |[x, y, z]: [i32; 3]| if z < (x + y) >> 4 { rock } else { AIR });
    let (writer, mut residency) = World::new(&table).into_writer();
    let world = Arc::clone(writer.world());
    let radii = Residency {
        r_full: 3,
        r_lod: 4,
        hysteresis: 1,
        clip: None,
    };
    let cfg = StreamConfig {
        residency: radii,
        workers: 2,
        persist: Default::default(),
    };
    let mut streamer = Streamer::new(Arc::new(ground), cfg);
    streamer.set_prep(Some(Arc::new(ChunkWork::new(&table))));
    // The mirror's window holds the LOD radius and its hysteresis: 2 x (4 + 1) + 1 chunks.
    let window = MirrorWindow::Follow { side: 11 };
    let cfg = GpuWorldConfig {
        budget_bytes: 256 << 20,
        // A chunk bakes once every chunk within the light radius is resident full: 1 here,
        // inside the full radius of 3.
        light_radius: 1,
        ..GpuWorldConfig::new(window)
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let mut frame = Frame::new(device, queue, 320, 180);
    let (bake, slice) = (queue_settings(), Budget::DEFAULT_BAKE_SLICE_MS);
    frame.light_mut().start_bake_queue(&gpu, bake, slice);
    let position = Vec3::new(32.0, 32.0, 24.0);
    let camera = Camera {
        position,
        yaw: 0.8,
        pitch: -0.4,
        vfov: 1.2,
    };
    let here = svet_world::VoxelCoord(position.to_array().map(|v| v as i32));
    let (mut rule, mut step) = (RadiusRule::new(radii), QueueStep::default());
    let mut fixed = FixedStep::new(60, 4);
    for f in 0..max_frames {
        // The game's simulation ticks here, at 60 Hz whatever the frame rate; a headless frame
        // is one period, so one tick.
        for _tick in 0..fixed.advance(fixed.period_us()) {}
        let now_ms = f64::from(f) * 1e3 / 60.0;
        streamer.update(&[here]);
        let ev = streamer.poll(&mut residency);
        gpu.apply_events(&ev);
        frame.light_mut().take_prepared(&ev.prepared, &world);
        gpu.set_focus(here);
        let mut enc = device.create_command_encoder(&Default::default());
        gpu.sync(&world, &mut enc)?;
        queue.submit([enc.finish()]);
        // A window's present polls the device; headless, the loop does, so the queue's reads land.
        device.poll(wgpu::PollType::Poll)?;
        if let Some(r_full) = rule.step(PressureTerms::of(&gpu)) {
            streamer.set_radii(r_full, radii.r_lod);
        }
        let interval_s = step.begin(now_ms, None).interval_ms.unwrap_or(0.0) / 1e3;
        let streamed = StreamedView {
            streamer: &streamer,
            r_full: rule.r_full(),
            light_radius: gpu.light_radius(),
        };
        let view = queue_view(&camera, frame.output_size(), Some(streamed));
        let view = QueueView { interval_s, ..view };
        let stats = frame.light_mut().bake_queue_step(&mut gpu, &world, &view);
        step.end(stats.transpose()?.as_ref(), now_ms);
        let lit = matches!(frame.light().store_holds(here.chunk()), Some((true, _)));
        if lit && streamer.full_chunks().contains(&here.chunk()) {
            return Ok(Some(f + 1));
        }
    }
    Ok(None)
}

fn main() -> Result<(), Error> {
    let (device, queue) = svet_render::headless_device(DevicePreference::Software)?;
    println!(
        "resident and lit at frame {:?}",
        run(&device, &queue, 3000)?
    );
    Ok(())
}
