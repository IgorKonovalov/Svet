//! The showcase's hall as the goldens render it: the shot, its bake, the fly-through's
//! default upscaler and an optional profile and colour rows.

use super::*;
use svet_render::internals::UNIT_BYTES;
use svet_render::test_support::FrameSetters;
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::*;

/// The showcase's `hall` shot at the golden's size after `frames` frames at the
/// fly-through's defaults (indirect light on at the default probe spacing, FSR 2 at its default
/// scale 1.5 with sharpening 0.5, the lighting at its default resolution,
/// `LookPreset::DEFAULT` with its store read and filter weights), the lamp off, the shot's exposure and the showcase's light radius,
/// the light store baked over [`SHOWCASE_BAKE`], under `table`. With `profile`, the frame
/// renders at its internal scale and then applies its `Live` and `Settle` fields, its lamp
/// included, with the shot's exposure; its `Rebuild` fields do not reach the hall's fixed
/// mirror. `colours` are the frame's colour rows (`Frame::set_material_colours`), set before
/// the bake; none leaves every albedo as it is.
pub fn showcase_hall(
    table: &MaterialTable,
    frames: u32,
    profile: Option<svet_render::Profile>,
    colours: &[(u16, svet_render::settings::MaterialColour)],
) -> Option<(Vec<u8>, u64)> {
    showcase_hall_with(
        table,
        frames,
        profile.map(svet_render::RenderSettings::profile),
        colours,
    )
}

/// [`showcase_hall`] under `settings` in place of a profile's (a profile's row with one field
/// moved, as the bloom's goldens take it).
pub fn showcase_hall_with(
    table: &MaterialTable,
    frames: u32,
    settings: Option<svet_render::RenderSettings>,
    colours: &[(u16, svet_render::settings::MaterialColour)],
) -> Option<(Vec<u8>, u64)> {
    use flythrough::showcase::{SHOTS, ShowcaseSource};
    let source = ShowcaseSource::new(1);
    let world = World::generate(source.extent(), &source, table);
    let look = flythrough::LookPreset::DEFAULT;
    // The default look's mirror: band slots only under the field look.
    let field = look.normal_mode == svet_render::settings::NormalMode::Contour;
    let pool = flythrough::level_pool_units(&world, field) * UNIT_BYTES;
    let (device, queue) = software_device(pool)?;
    let chunks = world.extent().len() as u64;
    let cfg = GpuWorldConfig {
        budget_bytes: flythrough::level_mirror_budget(&world, chunks, field),
        light_radius: 19,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = if field {
        GpuWorld::with_field_surface(&device, cfg)
    } else {
        GpuWorld::with_config(&device, cfg)
    };
    let shot = SHOTS[0];
    gpu.set_focus(shot.eye);
    let mut last = None;
    for _ in 0..256 {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &queue, &mut enc).expect("the mirror fits");
        gpu.update_field(&mut enc);
        queue.submit([enc.finish()]);
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll after a sync");
        if last == Some(gpu.light_samples()) {
            break;
        }
        last = Some(gpu.light_samples());
    }
    // The fly-through's default upscaler: FSR 2 at internal scale 1.5 with sharpening 0.5.
    let output = [WIDTH, HEIGHT];
    let scale = settings
        .as_ref()
        .map_or(svet_render::settings::RenderScale::OneHalf, |s| s.scale);
    let mut frame = Frame::with_sizes(&device, scale.internal(output), output);
    frame.set_upscaler_kind(
        &device,
        svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings {
            sharpness: 0.5,
            ..svet_render::settings::Fsr2Settings::default()
        }),
    );
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        lamp_bounce: true,
        exposure: svet_render::exposure::Exposure::Manual(shot.exposure_milli as f32 / 1000.0),
        store_read: flythrough::DEFAULT_STORE_READ,
        light_weights: flythrough::DEFAULT_LIGHT_WEIGHTS,
        ..svet_render::settings::Lighting::default()
    });
    frame.set_look(svet_render::settings::LookSettings {
        normal_mode: look.normal_mode,
        tuning: look.tuning,
        far_normal: look.far_normal,
        ..svet_render::settings::LookSettings::default()
    });
    if let Some(mut s) = settings {
        s.lighting.exposure =
            svet_render::exposure::Exposure::Manual(shot.exposure_milli as f32 / 1000.0);
        frame.apply_settings(&device, &queue, &s);
    }
    if !colours.is_empty() {
        frame.set_material_colours(&device, &queue, colours);
    }
    let camera = Camera {
        position: shot.eye.0.map(|v| v as f32 + 0.5).into(),
        yaw: (shot.yaw_deg as f32).to_radians(),
        pitch: (shot.pitch_deg as f32).to_radians(),
        vfov: 70f32.to_radians(),
    };
    // The store the cube faces read: every chunk of the hall, as the fly-through's pre-roll
    // and coarse pass leave it before its first frame. Unbaked faces read no light at all, so
    // only the ores' own emission would show.
    bake_around(
        &device,
        &queue,
        &mut gpu,
        &mut frame,
        &world,
        shot.eye.0,
        SHOWCASE_BAKE.0,
        SHOWCASE_BAKE.1,
    );
    for _ in 0..frames {
        frame.render_once(&device, &queue, &gpu, &camera, &LightSettings::headlamp());
    }
    Some((
        svet_render::debug::read_rgba8(&device, &queue, frame.target()),
        gpu.light_samples(),
    ))
}

/// The showcase's bake: a radius in chunks around the eye's that covers the whole
/// 14 x 12 x 7-chunk world, and samples a brick direction.
pub const SHOWCASE_BAKE: (i32, u32) = (14, 64);

/// Frames the showcase golden settles over.
pub const SHOWCASE_FRAMES: u32 = 64;

/// Frames the showcase's dark pass renders: with every emission and the lamp off there is no
/// light to settle, so the first frames are as black as the 64th.
pub const SHOWCASE_DARK_FRAMES: u32 = 8;
