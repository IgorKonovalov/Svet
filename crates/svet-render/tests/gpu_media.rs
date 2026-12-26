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
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Low,
        aerial,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(exposure),
            tone_map,
            light_floor: 2.0,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

fn reset_frame(frame: &mut Frame, settings: &RenderSettings, sky_rays_off: bool) {
    frame.set_sky(None);
    frame.set_lights(&[]);
    frame.set_media(&[]);
    frame.apply_settings(settings);
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off,
        key_no_jitter: true,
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

/// Phase 1a-1b: Bounded smoke attenuation in a `sky`-off dark room (`T < 0.70`) and sunlit
/// stained-glass red volumetric shaft invariance across `0.10 m` and `0.05 m` (`R > 2.2 * G`,
/// `<= 2/255`).
fn check_phase1_smoke_and_stained_glass(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    check_smoke_box_attenuation(device, queue, frame);
    check_stained_glass_red_shaft_10cm_and_5cm(device, queue, frame);
}

/// Phase 2a: A point light in a foggy `sky`-off cave produces a smooth radial volumetric halo
/// that stops crisply behind an intervening `10 cm` (`1`-voxel at `0.10 m`) stone pillar
/// (shadowed air `< 15 %` of symmetric lit air beside it).
fn check_point_light_pillar_shadow_halo(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    let mut table = MaterialTable::new();
    let basalt = table.push(Material {
        albedo: [0.005, 0.005, 0.005],
        ..Material::named("basalt")
    });
    assert_eq!(basalt, 1);

    // Closed 1 x 1 x 1 dark cave (6.4 m cube at 0.10 m) with a 10 cm-thick (1-voxel: vy == 33,
    // y in 3.30..3.40 m) stone pillar/fin spanning vx in 24..40, vz in 4..60.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|[vx, vy, vz]: [i32; 3]| {
            if !(4..60).contains(&vx) || !(4..60).contains(&vy) || !(4..60).contains(&vz) {
                return 1;
            }
            if vy == 33 && (24..40).contains(&vx) {
                return 1;
            }
            AIR
        }),
        &table,
    );
    let gpu = small_gpu(device, queue, &world);

    reset_frame(frame, &base_settings(0.45, ToneMap::Identity, false), true);
    // Point light at [3.2 m, 3.0 m, 3.2 m] with reach = sqrt(450 / 2.0) = 15.0 voxels = 1.50 m
    // (stops at x = 4.70 m < 6.00 m back wall so 100% of screen light is volumetric air scatter).
    frame.set_lights(&[Light::point([32.0, 30.0, 32.0], 450.0)]);

    let mut cave_fog = MediaVolume::box_volume([3.2, 3.2, 3.2], [0.5, 1.4, 0.9], 0.22);
    cave_fog.albedo = [0.92, 0.92, 0.92];
    cave_fog.phase_g = 0.15;
    frame.set_media(&[cave_fog]);

    let cam = Camera {
        position: Vec3::new(6.0, 32.0, 32.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    let lit_near = patch_linear_rgb(&rgba, W, [59, 62], [25, 29]);
    let lit_mid = patch_linear_rgb(&rgba, W, [65, 69], [25, 29]);
    let shadowed = patch_linear_rgb(&rgba, W, [34, 38], [25, 29]);
    println!(
        "cave point-light halo linear: lit_near={:.5}, lit_mid={:.5}, shadowed_behind_10cm_pillar={:.5}",
        lit_near[0], lit_mid[0], shadowed[0]
    );
    assert!(
        lit_mid[0] > 0.015 && lit_near[0] > 1.5 * lit_mid[0],
        "unblocked cave fog must show a smooth radial volumetric halo: near={lit_near:?}, mid={lit_mid:?}"
    );
    assert!(
        shadowed[0] < 0.15 * lit_mid[0],
        "air shadowed behind 10 cm stone pillar ({:.5}) must be < 15% of symmetric lit air ({:.5})",
        shadowed[0],
        lit_mid[0]
    );
}

/// Phase 2b: A `5 cm`-thick (`1`-voxel at `0.05 m`) wall separating sunlit foggy outdoor air
/// from a dark roofed chamber shows `< 2/255` volumetric light bleed onto the dark wall face
/// (both through the `5 cm` wall in depth and laterally beside an open sunlit doorway).
fn check_five_cm_wall_zero_bleed(device: &wgpu::Device, queue: &wgpu::Queue, frame: &mut Frame) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.22, 0.22, 0.22],
        ..Material::named("stone")
    });
    assert_eq!(stone, 1);

    let voxel_size = 0.05f32;
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |[vx, vy, vz]: [i32; 3]| {
            let x_m = (vx as f32 + 0.5) * voxel_size;
            let y_m = (vy as f32 + 0.5) * voxel_size;
            let z_m = (vz as f32 + 0.5) * voxel_size;
            // Ground floor below z = 0.20 m everywhere.
            if z_m < 0.20 {
                return 1;
            }
            // Sunlit exterior east of the 5 cm wall (vx > 60, x_m > 3.05 m) is open to the sky.
            if vx > 60 {
                return AIR;
            }
            // 1-voxel (5 cm) east wall at vx == 60 (x in 3.00..3.05 m), with an open sunlit
            // doorway on the right side (y in 0.60..2.10 m, z in 0.50..2.40 m).
            if vx == 60 {
                if (0.60..2.10).contains(&y_m) && (0.50..2.40).contains(&z_m) {
                    return AIR;
                }
                return 1;
            }
            // Closed dark chamber hollow inside x in 0.25..3.00 m, y in 0.25..6.15 m,
            // z in 0.20..2.95 m.
            if (0.25..3.00).contains(&x_m)
                && (0.25..6.15).contains(&y_m)
                && (0.20..2.95).contains(&z_m)
            {
                return AIR;
            }
            1
        }),
        &table,
    )
    .with_voxel_size(voxel_size);
    let gpu = small_gpu(device, queue, &world);

    let elev = 14.0f32.to_radians();
    let sun_dir = [elev.cos(), 0.0, elev.sin()];
    let sky = Sky {
        altitude_zero_z: 0.20 / voxel_size,
        haze: 50.0,
        mist: svet_render::sky::Mist {
            density_per_km: 30.0,
            falloff_m: 10.0,
            base_m: 2.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)))
    };
    let mut exterior_fog = MediaVolume::box_volume([4.60, 3.20, 1.50], [1.55, 2.90, 1.30], 0.65);
    exterior_fog.albedo = [0.95, 0.95, 0.95];
    exterior_fog.falloff_m = 0.02;
    exterior_fog.phase_g = 0.55;

    let inv_vox = 1.0 / voxel_size;
    let cam = Camera {
        position: Vec3::new(0.80 * inv_vox, 3.20 * inv_vox, 1.55 * inv_vox),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };

    let mut s_on = base_settings(0.015, ToneMap::Aces, true);
    s_on.volumetrics = VolumetricQuality::Low;
    reset_frame(frame, &s_on, true);
    frame.set_sky(Some(sky));
    frame.set_media(&[exterior_fog]);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let on_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    let s_off = base_settings(0.015, ToneMap::Aces, false);
    reset_frame(frame, &s_off, true);
    frame.set_sky(Some(sky));
    frame.set_media(&[]);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let off_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    // Open doorway on the right (`px in [74, 88], py in [22, 32]`) must show strong sunlit fog.
    let door_on = patch_bytes_rgb(&on_rgba, W, [74, 88], [22, 32]);
    let door_off = patch_bytes_rgb(&off_rgba, W, [74, 88], [22, 32]);
    println!("5 cm wall open doorway sRGB bytes: on={door_on:?}, off={door_off:?}");
    assert!(
        door_on[0] - door_off[0] > 30.0,
        "open doorway must show strong sunlit exterior fog: on={door_on:?}, off={door_off:?}"
    );

    // Dark inner face of the 1-voxel (5 cm) wall (`px in [16, 58], py in [18, 36]`, right up to
    // the doorway boundary) must suffer < 2/255 light bleed from the sunlit fog 5 cm behind it.
    let mut max_bleed = 0u8;
    for y in 18..=36 {
        for x in 16..=58 {
            let idx = ((y * W + x) * 4) as usize;
            for k in 0..3 {
                max_bleed = max_bleed.max(on_rgba[idx + k].saturating_sub(off_rgba[idx + k]));
            }
        }
    }
    println!("5 cm wall dark inner face max volumetric bleed: {max_bleed}/255");
    assert!(
        max_bleed < 2,
        "5 cm wall must show < 2/255 volumetric light bleed onto dark chamber wall, got {max_bleed}/255"
    );
}

/// Phase 2c: 16 static frames converge with frame-to-frame p99 delta `< 1/255`, while a
/// `90`-degree sun jump resets froxel history in `1` frame with zero ghost shaft.
fn check_temporal_convergence_and_sun_jump_reset(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    let mut table = MaterialTable::new();
    let dark_stone = table.push(Material {
        albedo: [0.003, 0.003, 0.003],
        ..Material::named("dark_stone")
    });
    assert_eq!(dark_stone, 1);

    let voxel_size = 0.10f32;
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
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
            if (0.50..5.90).contains(&x_m)
                && (0.50..5.70).contains(&y_m)
                && (0.50..2.80).contains(&z_m)
            {
                return AIR;
            }
            if y_m < 0.50 && (2.20..4.40).contains(&x_m) && (1.10..2.50).contains(&z_m) {
                return AIR;
            }
            1
        }),
        &table,
    );
    let gpu = small_gpu(device, queue, &world);

    reset_frame(frame, &base_settings(0.06, ToneMap::Aces, true), true);
    let elev = 22.0f32.to_radians();
    let sun_south = [0.0, -elev.cos(), elev.sin()];
    let sky_south = Sky {
        altitude_zero_z: 5.0,
        haze: 6.0,
        ..Sky::new(Body::sun(sun_south), Body::moon(sun_south.map(|c| -c)))
    };
    frame.set_sky(Some(sky_south));

    let mut chamber_dust = MediaVolume::box_volume([3.3, 2.2, 1.5], [2.4, 1.6, 0.9], 0.07);
    chamber_dust.albedo = [0.90, 0.90, 0.90];
    chamber_dust.phase_g = 0.35;
    frame.set_media(&[chamber_dust]);

    let cam = Camera {
        position: Vec3::new(9.0, 22.0, 14.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };

    let mut prev_img = Vec::new();
    let mut last_img = Vec::new();
    for i in 0..16 {
        frame.render_once(&gpu, &cam, &LightSettings::default());
        if i == 14 {
            prev_img = svet_render::debug::read_rgba8(device, queue, frame.target());
        } else if i == 15 {
            last_img = svet_render::debug::read_rgba8(device, queue, frame.target());
        }
    }

    let beam_south = patch_bytes_rgb(&last_img, W, [43, 53], [23, 31]);
    assert!(
        beam_south[0] > 35.0,
        "south sun must cast a bright volumetric shaft before jump, got {beam_south:?}"
    );

    let mut diffs: Vec<u8> = prev_img
        .chunks_exact(4)
        .zip(last_img.chunks_exact(4))
        .map(|(a, b)| {
            a[0].abs_diff(b[0])
                .max(a[1].abs_diff(b[1]))
                .max(a[2].abs_diff(b[2]))
        })
        .collect();
    diffs.sort_unstable();
    let p99 = diffs[(diffs.len() * 99) / 100];
    println!(
        "16-frame static convergence delta: p99={p99}/255, max={}/255, beam={beam_south:?}",
        diffs.last().copied().unwrap_or(0)
    );
    assert!(
        p99 < 1,
        "16 static frames must converge to frame-to-frame p99 < 1/255, got {p99}/255"
    );

    // Jump sun 90 degrees to the east (+X, blocked by the closed solid east wall): history must
    // reset in 1 single frame with zero ghost shaft remaining from the south window beam.
    let sun_east = [elev.cos(), 0.0, elev.sin()];
    let sky_east = Sky {
        altitude_zero_z: 5.0,
        haze: 6.0,
        ..Sky::new(Body::sun(sun_east), Body::moon(sun_east.map(|c| -c)))
    };
    frame.set_sky(Some(sky_east));
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let jumped_1 = svet_render::debug::read_rgba8(device, queue, frame.target());

    frame.reset_history();
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let fresh_east = svet_render::debug::read_rgba8(device, queue, frame.target());

    let beam_jumped = patch_bytes_rgb(&jumped_1, W, [43, 53], [23, 31]);
    let beam_fresh = patch_bytes_rgb(&fresh_east, W, [43, 53], [23, 31]);
    println!("90-deg sun jump 1-frame shaft bytes: jumped={beam_jumped:?}, fresh={beam_fresh:?}");
    for ch in 0..3 {
        let ghost = (beam_jumped[ch] - beam_fresh[ch]).abs();
        assert!(
            ghost <= 1.0 && beam_jumped[ch] < 4.0,
            "90-deg sun jump must reset history in 1 frame with zero ghost shaft: ch={ch}, jumped={beam_jumped:?}, fresh={beam_fresh:?}"
        );
    }
}

/// Phases 1 & 2 (`< 9 s` on lavapipe): bounded smoke attenuation (`T < 0.70`), stained-glass red
/// shaft invariance at `0.10 m` and `0.05 m` (`R > 2.2 * G`, `<= 2/255`), analytic point-light
/// halo with `10 cm` pillar shadow (`< 15%`), `5 cm` wall anti-leak bilateral lookup (`< 2/255`),
/// and 16-frame static convergence (`p99 < 1/255`) with 1-frame `90`-degree sun-jump reset.
#[test]
fn froxel_media_smoke_stained_glass_point_halo_five_cm_wall_and_temporal() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, W, H);
    check_phase1_smoke_and_stained_glass(&device, &queue, &mut frame);
    check_point_light_pillar_shadow_halo(&device, &queue, &mut frame);
    check_five_cm_wall_zero_bleed(&device, &queue, &mut frame);
    check_temporal_convergence_and_sun_jump_reset(&device, &queue, &mut frame);
}
