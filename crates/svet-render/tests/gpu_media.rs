//! GPU tests for the world-meter 3D froxel participating-media pipeline (ADR-0133, Plan 0180).

mod support;

use support::{device, small, sync_now};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, Frame, GpuWorld, Light, LightSettings, MediaVolume, MirrorWindow, RenderSettings,
    VolumetricQuality,
    exposure::Exposure,
    glam::Vec3,
    settings::{LightHooks, Lighting, RenderScale, ToneMap, UpscalerChoice},
    wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialFlags, MaterialTable, World};

const W: u32 = 96;
const H: u32 = 54;

fn small_gpu(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::with_config(device, queue, small(MirrorWindow::Fixed(world.extent())));
    sync_now(&mut gpu, world).expect("sync small test world");
    gpu
}

/// Mean linear RGB in `[0, 1]^3` decoded from display `rgba8unorm` (`pow(v / 255, 2.2)`) over
/// the inclusive pixel box `[x0..=x1] x [y0..=y1]`.
fn patch_linear_rgb(rgba: &[u8], width: u32, [x0, x1]: [u32; 2], [y0, y1]: [u32; 2]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let mut count = 0u64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let idx = ((y * width + x) * 4) as usize;
            for k in 0..3 {
                let srgb = f64::from(rgba[idx + k]) / 255.0;
                sum[k] += srgb.powf(2.2);
            }
            count += 1;
        }
    }
    let inv = 1.0 / (count.max(1) as f64);
    sum.map(|v| (v * inv) as f32)
}

/// Mean `rgba8unorm` channels in `[0, 255]` over `[x0..=x1] x [y0..=y1]`.
fn patch_bytes_rgb(rgba: &[u8], width: u32, [x0, x1]: [u32; 2], [y0, y1]: [u32; 2]) -> [f32; 3] {
    let mut sum = [0.0f64; 3];
    let mut count = 0u64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let idx = ((y * width + x) * 4) as usize;
            for k in 0..3 {
                sum[k] += f64::from(rgba[idx + k]);
            }
            count += 1;
        }
    }
    let inv = 1.0 / (count.max(1) as f64);
    sum.map(|v| (v * inv) as f32)
}

fn base_settings(exposure: f32, tone_map: ToneMap, aerial: bool) -> RenderSettings {
    let mut s = RenderSettings::default();
    s.upscaler = UpscalerChoice::Off;
    s.scale = RenderScale::One;
    s.volumetrics = VolumetricQuality::Low;
    s.aerial = aerial;
    s.lighting = Lighting {
        lamp: false,
        lamp_bounce: false,
        filter: false,
        exposure: Exposure::Manual(exposure),
        tone_map,
        light_floor: 2.0,
        ..Lighting::default()
    };
    s
}

fn reset_frame(frame: &mut Frame, settings: &RenderSettings, sky_rays_off: bool) {
    frame.set_sky(None);
    frame.set_lights(&[]);
    frame.set_media(&[]);
    frame.apply_settings(settings);
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off,
        ..LightHooks::default()
    });
    frame.reset_history();
    frame.set_frame_index(0);
}

/// Phase 1a: In a `sky`-off dark closed room (`sky: None`, headlamp off), a bounded smoke box
/// placed between the camera and a lit background wall attenuates the wall through Beer-Lambert
/// extinction (`T < 0.70`), while the lit wall beside the bounded box remains unattenuated.
fn check_smoke_box_attenuation(device: &wgpu::Device, queue: &wgpu::Queue, frame: &mut Frame) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.85, 0.85, 0.85],
        ..Material::named("stone")
    });
    assert_eq!(stone, 1);

    // Closed 2 x 2 x 1 chunk room (12.8 m x 12.8 m x 6.4 m at 0.10 m voxels), hollow inside
    // [4..124] x [4..124] x [4..60].
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if (4..124).contains(&x) && (4..124).contains(&y) && (4..60).contains(&z) {
                AIR
            } else {
                1
            }
        }),
        &table,
    );
    let gpu = small_gpu(device, queue, &world);

    reset_frame(frame, &base_settings(0.35, ToneMap::Identity, false), true);
    // Short-reach point lights at x = 11.2 m (voxel 112, reach = sqrt(800 / 2) = 20 voxels = 2.0 m)
    // lighting the back wall at x = 12.4 m without reaching the smoke box at x = 4.0..8.0 m.
    frame.set_lights(&[
        Light::point([112.0, 64.0, 32.0], 800.0),
        Light::point([112.0, 26.0, 32.0], 800.0),
        Light::point([112.0, 102.0, 32.0], 800.0),
    ]);

    let cam = Camera {
        position: Vec3::new(15.0, 64.0, 32.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };

    frame.set_media(&[]);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let clear_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    // Bounded 4.0 m x 0.9 m x 1.6 m dark smoke box centered at [6.0 m, 6.4 m, 3.2 m] with
    // density 0.35 m^-1 (optical depth ~1.4 -> T ~ 0.25 < 0.70).
    let mut smoke = MediaVolume::box_volume([6.0, 6.4, 3.2], [2.0, 0.45, 0.8], 0.35);
    smoke.albedo = [0.10, 0.10, 0.10];
    smoke.falloff_m = 0.08;
    frame.set_media(&[smoke]);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let smoke_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    let clear_center = patch_linear_rgb(&clear_rgba, W, [45, 51], [24, 30]);
    let smoke_center = patch_linear_rgb(&smoke_rgba, W, [45, 51], [24, 30]);
    assert!(
        clear_center[0] > 0.15,
        "background wall must be lit without smoke, got {clear_center:?}"
    );
    let transmittance = smoke_center[0] / clear_center[0];
    println!(
        "smoke box center linear: clear={:.4}, smoke={:.4}, T={transmittance:.4}",
        clear_center[0], smoke_center[0]
    );
    assert!(
        transmittance < 0.70,
        "bounded smoke box must attenuate background lit wall to T < 0.70, got T = {transmittance:.4}"
    );

    // Pixels looking past the side of the bounded smoke box at the lit wall stay unattenuated.
    let clear_side = patch_linear_rgb(&clear_rgba, W, [62, 66], [24, 30]);
    let smoke_side = patch_linear_rgb(&smoke_rgba, W, [62, 66], [24, 30]);
    assert!(
        clear_side[0] > 0.08,
        "side background wall must also be lit: {clear_side:?}"
    );
    let side_ratio = smoke_side[0] / clear_side[0];
    assert!(
        (side_ratio - 1.0).abs() < 0.05,
        "wall outside bounded smoke box must remain unattenuated, got ratio {side_ratio:.4}"
    );
}

/// Renders a roofed `6.0 m x 6.0 m x 3.0 m` dark stone chamber (`1 x 1 x 1` chunk at `0.10 m`,
/// `2 x 2 x 1` chunks at `0.05 m`) with a `0.10 m`-thick red `TRANSLUCENT` stained-glass window in
/// its south wall, returning the `rgba8unorm` image looking across the mid-air sunbeam.
fn render_stained_glass_beam(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    voxel_size: f32,
) -> Vec<u8> {
    let mut table = MaterialTable::new();
    let dark_stone = table.push(Material {
        albedo: [0.03, 0.03, 0.03],
        ..Material::named("dark_stone")
    });
    let red_glass = table.push(Material {
        albedo: [0.96, 0.04, 0.04],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.80,
        ..Material::named("red_glass")
    });
    assert_eq!((dark_stone, red_glass), (1, 2));

    let scale = (0.10 / voxel_size).round() as i32;
    let chunks = [scale, scale, 1];
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], chunks),
        &FnSource(move |[vx, vy, vz]: [i32; 3]| {
            let x_m = (vx as f32 + 0.5) * voxel_size;
            let y_m = (vy as f32 + 0.5) * voxel_size;
            let z_m = (vz as f32 + 0.5) * voxel_size;
            if !(0.20..6.20).contains(&x_m)
                || !(0.20..6.00).contains(&y_m)
                || !(0.20..3.10).contains(&z_m)
            {
                return AIR;
            }
            let in_hollow = (0.50..5.90).contains(&x_m)
                && (0.50..5.70).contains(&y_m)
                && (0.50..2.80).contains(&z_m);
            if in_hollow {
                return AIR;
            }
            let in_window =
                y_m < 0.50 && (2.20..4.40).contains(&x_m) && (1.10..2.50).contains(&z_m);
            if in_window {
                if (0.30..0.40).contains(&y_m) {
                    return 2;
                }
                return AIR;
            }
            1
        }),
        &table,
    )
    .with_voxel_size(voxel_size);

    let gpu = small_gpu(device, queue, &world);
    reset_frame(frame, &base_settings(0.08, ToneMap::Aces, true), true);

    let elev = 22.0f32.to_radians();
    let sun_dir = [0.0, -elev.cos(), elev.sin()];
    let sky = Sky {
        altitude_zero_z: 0.50 / voxel_size,
        haze: 6.0,
        ..Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)))
    };
    frame.set_sky(Some(sky));

    let mut chamber_dust = MediaVolume::box_volume([3.3, 2.2, 1.5], [2.4, 1.6, 0.9], 0.06);
    chamber_dust.albedo = [0.90, 0.90, 0.90];
    chamber_dust.phase_g = 0.35;
    frame.set_media(&[chamber_dust]);

    let inv_vox = 1.0 / voxel_size;
    let cam = Camera {
        position: Vec3::new(0.9 * inv_vox, 2.2 * inv_vox, 1.4 * inv_vox),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    svet_render::debug::read_rgba8(device, queue, frame.target())
}

/// Phase 1b: A sunlit window beam through a red `TRANSLUCENT` pane scatters red volumetric shaft
/// light (`R > 2.2 * G`) in mid-air against a shadowed background wall, and renders identically
/// at `0.10 m` and `0.05 m` `voxel_size` within `2/255`.
fn check_stained_glass_red_shaft_10cm_and_5cm(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    let img_10cm = render_stained_glass_beam(device, queue, frame, 0.10);
    let img_05cm = render_stained_glass_beam(device, queue, frame, 0.05);

    let beam_10 = patch_linear_rgb(&img_10cm, W, [43, 53], [23, 31]);
    let beam_05 = patch_linear_rgb(&img_05cm, W, [43, 53], [23, 31]);
    let dark_10 = patch_linear_rgb(&img_10cm, W, [8, 16], [6, 12]);

    println!(
        "stained-glass beam linear: 10cm={beam_10:?}, 5cm={beam_05:?}, dark_corner={dark_10:?}"
    );
    assert!(
        beam_10[0] > 0.01 && beam_10[0] > 4.0 * dark_10[0],
        "sunbeam patch must scatter way above shadowed room corner: beam={beam_10:?}, dark={dark_10:?}"
    );
    assert!(
        beam_10[0] > 2.2 * beam_10[1] && beam_10[0] > 2.2 * beam_10[2],
        "10 cm stained-glass shaft must be strongly red (R > 2.2 * G): {beam_10:?}"
    );
    assert!(
        beam_05[0] > 2.2 * beam_05[1] && beam_05[0] > 2.2 * beam_05[2],
        "5 cm stained-glass shaft must be strongly red (R > 2.2 * G): {beam_05:?}"
    );

    let bytes_10 = patch_bytes_rgb(&img_10cm, W, [43, 53], [23, 31]);
    let bytes_05 = patch_bytes_rgb(&img_05cm, W, [43, 53], [23, 31]);
    println!("stained-glass beam sRGB bytes: 10cm={bytes_10:?}, 5cm={bytes_05:?}");
    for ch in 0..3 {
        let diff = (bytes_10[ch] - bytes_05[ch]).abs();
        assert!(
            diff <= 2.0,
            "channel {ch} differed by {diff:.2}/255 (> 2/255) between 0.10 m ({bytes_10:?}) and 0.05 m ({bytes_05:?})"
        );
    }
}

/// Phase 1: Bounded smoke attenuation in a `sky`-off dark room (`T < 0.70`) and sunlit stained-glass
/// red volumetric shaft invariance across `0.10 m` and `0.05 m` (`R > 2.2 * G`, `<= 2/255`).
#[test]
fn smoke_box_attenuation_and_stained_glass_red_shaft_at_10cm_and_5cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, W, H);
    check_smoke_box_attenuation(&device, &queue, &mut frame);
    check_stained_glass_red_shaft_10cm_and_5cm(&device, &queue, &mut frame);
}
