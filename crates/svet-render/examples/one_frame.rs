//! One frame, headless: a closed rock room lit only by a glowing panel in its ceiling, rendered
//! with the renderer's floor profile and written to `one_frame.png` beside the example's binary
//! (`target/debug/examples/`). This is the path a consumer follows from a `World` to an image
//! (ADR-0057): a device, the world's GPU mirror, a frame, its settings, the light store's bake,
//! then frames encoded and read back.
//!
//!     cargo run -p svet-render --example one_frame
//!
//! The crate doc of `svet-render` and the README's "Render a frame" section quote this file;
//! `tests/one_frame.rs` holds them equal and the consumer code short, and
//! `tests/gpu_one_frame.rs` mounts this file as a module, runs `render` on the software adapter
//! and pins its image.

use svet_render::{BakeSettings, Camera, DevicePreference, Frame, GpuWorld, LightSettings, wgpu};
use svet_render::{Profile, RenderSettings, glam::Vec3};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

type Error = Box<dyn std::error::Error>;

/// The image's size in pixels.
pub const SIZE: [u32; 2] = [320, 180];

/// 4 x 4 x 4 chunks of rock holding a room 64 voxels on a side, its walls speckled with a
/// darker rock by `seed`, and a glowing panel 32 voxels on a side set into its ceiling.
pub fn world(seed: u64) -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let (mut dark, mut glow) = (Material::named("dark rock"), Material::named("glow"));
    (dark.albedo, glow.emission) = ([0.25; 3], [8.0, 6.0, 4.0]);
    let (dark, glow) = (table.push(dark), table.push(glow));
    let room = |c: i32| (96..160).contains(&c);
    let panel = |c: i32| (112..144).contains(&c);
    let source = FnSource(move |v: [i32; 3]| match v {
        [x, y, z] if panel(x) && panel(y) && (156..160).contains(&z) => glow,
        [x, y, z] if room(x) && room(y) && room(z) => AIR,
        _ if v.iter().all(|&c| (92..164).contains(&c)) && speckle(seed, v) => dark,
        _ => rock,
    });
    World::generate(ChunkExtent::new([0; 3], [4; 3]), &source, &table)
}

/// One voxel in four, picked by a hash of `seed` and the voxel.
fn speckle(seed: u64, [x, y, z]: [i32; 3]) -> bool {
    let h = seed ^ (x as u64) << 42 ^ (y as u64) << 21 ^ z as u64;
    h.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 62 == 0
}

/// The room seen from beside a corner, under its panel, as RGBA8 bytes of [`SIZE`]; `seed`
/// speckles the walls. `Err` when the mirror or the light store cannot hold the world.
pub fn render(device: &wgpu::Device, queue: &wgpu::Queue, seed: u64) -> Result<Vec<u8>, Error> {
    let world = world(seed);
    let mut mirror = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&Default::default());
    mirror.sync(&world, &mut enc)?;
    queue.submit([enc.finish()]);
    let mut frame = Frame::new(device, queue, SIZE[0], SIZE[1]);
    frame.apply_settings(&RenderSettings::profile(Profile::Floor));
    let (all, bake) = (world.extent(), BakeSettings::default());
    let mut light = frame.light_mut();
    light.bake_until(&mut mirror, &world, all, &bake, &mut |_| {})?;
    let eye = Camera {
        position: Vec3::new(100.0, 100.0, 140.0),
        yaw: 0.78,
        pitch: -0.45,
        vfov: 1.2,
    };
    let mut lamp_off = LightSettings::at_eye();
    lamp_off.intensity = 0.0;
    // Eight frames: the temporal passes and the exposure start from nothing.
    for _ in 0..8 {
        let params = frame.params(&mirror, &eye, &lamp_off);
        let mut enc = device.create_command_encoder(&Default::default());
        frame.encode(&mut enc, &mirror, &params, None);
        queue.submit([enc.finish()]);
        frame.advance();
    }
    Ok(frame.read_rgba8())
}

fn main() -> Result<(), Error> {
    let (device, queue) = svet_render::headless_device(DevicePreference::Software)?;
    let rgba = render(&device, &queue, 7)?;
    let file = std::fs::File::create(std::env::current_exe()?.with_file_name("one_frame.png"))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), SIZE[0], SIZE[1]);
    png.set_color(png::ColorType::Rgba);
    png.write_header()?.write_image_data(&rgba)?;
    Ok(())
}
