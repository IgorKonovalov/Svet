//! A window on a small voxel world: a stone floor with a wall, an arch and a crater carved into
//! it, ray-marched under a sunlit sky with the settings of the renderer's default profile.
//! Escape quits.
//!
//!     cargo run --release -p svet-app --example minimal_window
//!
//! The span between the `readme:` markers (the frame) is quoted in the README's `Use it as a
//! library` section; `tests/readme_example.rs` holds the two equal, and
//! `tests/gpu_minimal_window.rs` mounts this file as a module and runs it without a window,
//! which is why `Demo` is `pub(crate)`.

use std::sync::Arc;

use svet_app::{App, Flow, Gpu, Input, KeyCode, ShellConfig, wgpu};
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow};
use svet_render::{Presenter, glam::Vec3};
use svet_render::{Profile, RenderSettings, sky::Body, sky::Sky};
use svet_world::{AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, Mode, World};

/// The eye, in voxels: over the floor's corner, looking at the arch.
const EYE: Camera = Camera {
    position: Vec3::new(10.0, 8.0, 30.0),
    yaw: 0.78,
    pitch: -0.2,
    vfov: 1.0,
};
/// Toward the sun, high in the south-east.
const SUN: [f32; 3] = [0.48, -0.29, 0.83];

/// The world's size in chunks, from the origin.
const CHUNKS: [i32; 3] = [2, 2, 1];

/// The mirror's configuration: the world's chunks, fixed, with the default budgets. The device
/// request asks for its limits.
fn mirror_config() -> GpuWorldConfig {
    GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new([0; 3], CHUNKS)))
}

/// A stone floor 8 voxels deep over 128 x 128 voxels with a wall on it, then three carves: a
/// box and a sphere make the arch, a sphere the crater.
fn world() -> Arc<World> {
    let table = [Material::named("stone")].into_iter().collect();
    let wall = |v: [i32; 3]| (40..88).contains(&v[0]) && (60..68).contains(&v[1]) && v[2] < 40;
    let solid = FnSource(move |v: [i32; 3]| if v[2] < 8 || wall(v) { 1 } else { AIR });
    let (mut writer, _residency) =
        World::generate(ChunkExtent::new([0; 3], CHUNKS), &solid, &table).into_writer();
    for op in [
        EditOp::box_(
            Fixed3::voxels([54, 56, 8]),
            Fixed3::voxels([74, 72, 26]),
            Mode::Carve,
        ),
        EditOp::sphere(Fixed3::voxels([64, 64, 26]), 10 * FIXED_ONE, Mode::Carve),
        EditOp::sphere(Fixed3::voxels([36, 30, 8]), 8 * FIXED_ONE, Mode::Carve),
    ] {
        writer
            .apply(&op)
            .expect("the shape lies in resident chunks");
    }
    Arc::clone(writer.world())
}

/// The mirror of the world on the GPU, the frame that ray-marches it, the blit to the window
/// and the headlamp at the world's scale.
pub(crate) struct Demo(pub(crate) Option<(GpuWorld, Frame, Presenter, LightSettings)>);

impl App for Demo {
    fn device_request(&mut self, adapter: &wgpu::Adapter) -> (wgpu::Features, wgpu::Limits) {
        mirror_config()
            .device_request(adapter)
            .expect("a capable adapter")
    }
    fn init(&mut self, gpu: &Gpu) {
        let (dev, queue, world) = (&gpu.device, &gpu.queue, &world());
        let lamp = LightSettings::headlamp_for(world);
        let mut mirror = GpuWorld::with_config(dev, queue, mirror_config());
        let mut enc = dev.create_command_encoder(&Default::default());
        mirror.sync(world, &mut enc).expect("the world fits");
        queue.submit([enc.finish()]);
        let mut frame = Frame::new(dev, queue, gpu.size[0], gpu.size[1]);
        frame.apply_settings(&RenderSettings::profile(Profile::Floor));
        frame.set_sky(Some(Sky::new(Body::sun(SUN), Body::moon([0.0, 0.0, -1.0]))));
        let (all, bake, mut light) = (world.extent(), Default::default(), frame.light_mut());
        let baked = light.bake_until(&mut mirror, world, all, &bake, &mut |_| {});
        baked.expect("the light store holds the world");
        self.0 = Some((mirror, frame, Presenter::new(dev, gpu.surface_format), lamp));
    }
    fn resized(&mut self, gpu: &Gpu) {
        if let Some((_, frame, _, _)) = self.0.as_mut() {
            frame.resize_output(gpu.size);
        }
    }
    // readme:begin
    fn frame(&mut self, gpu: &Gpu, input: &Input, dt: f32, out: &wgpu::TextureView) -> Flow {
        let (mirror, frame, presenter, lamp) = self.0.as_mut().expect("init ran");
        let quit = input.pressed(KeyCode::Escape);
        frame.set_dt(dt);
        frame.render_once(mirror, &EYE, lamp);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        presenter.encode(&mut enc, frame.target(), out);
        gpu.queue.submit([enc.finish()]);
        if quit { Flow::Exit } else { Flow::Continue }
    }
    // readme:end
}

fn main() -> Result<(), svet_app::ShellError> {
    svet_app::run(ShellConfig::default(), Demo(None))
}
