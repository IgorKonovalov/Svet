//! GPU tests for the world-meter 3D froxel participating-media pipeline (ADR-0133, Plan 0180).

mod support;

use std::sync::Arc;
use support::{device, small, sync_now};
use svet_render::sky::{Body, Mist, Sky};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, Light, LightSettings, MediaVolume, MirrorWindow,
    Profile, RenderSettings, VolumetricQuality,
    exposure::Exposure,
    glam::Vec3,
    settings::{LightHooks, Lighting, RenderScale, ToneMap, UpscalerChoice},
    wgpu,
};
use svet_world::layout::{Brick, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialFlags, MaterialTable,
    Mode, VoxelCoord, World,
};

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

/// Plan 0181 Phase 1: A `3000 K` thermal plume renders an incandescent base (`R > G > B` and
/// luminance `> 4x` upper column), darkens a white back wall behind its upper smoke column
/// (`T < 0.75`), and under a `2 m`-high stone ceiling produces `0` smoke emission or extinction
/// (`delta < 1/255`) in the closed room above the ceiling.
fn check_thermal_plume_blackbody_smoke_and_ceiling(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    let mut table = MaterialTable::new();
    let white_stone = table.push(Material {
        albedo: [0.88, 0.88, 0.88],
        ..Material::named("white_stone")
    });
    assert_eq!(white_stone, 1);

    let luma = |rgb: [f32; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];

    // Part A: open room with a uniformly lit white back wall behind a `3000 K` thermal plume.
    let open_world = World::generate(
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
    let gpu_open = small_gpu(device, queue, &open_world);

    reset_frame(frame, &base_settings(0.14, ToneMap::Aces, false), true);
    // Short-reach lights near the back wall (`x = 11.6 m`, reach = 1.22 m) illuminate the white
    // back wall at `x = 12.4 m` across both base and upper-smoke heights without reaching the
    // plume at `x = 5.0 m` or saturating ACES behind the upper smoke column.
    frame.set_lights(&[
        Light::point([116.0, 64.0, 14.0], 280.0),
        Light::point([116.0, 64.0, 32.0], 280.0),
        Light::point([116.0, 64.0, 48.0], 280.0),
    ]);
    let cam_open = Camera {
        position: Vec3::new(12.0, 64.0, 24.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };

    frame.set_media(&[]);
    frame.render(&gpu_open, &cam_open, &LightSettings::at_eye());
    let clear_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    let plume = MediaVolume::thermal_plume([5.0, 6.4, 0.9], 0.55, 3.2, 1.4, 3000.0, 0.70, 1.8);
    frame.set_media(&[plume]);
    frame.render(&gpu_open, &cam_open, &LightSettings::at_eye());
    let plume_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());

    // Determinism (`ADR-0076`): repeating the render at identical `t_s = 0.0` is bit-identical.
    frame.render(&gpu_open, &cam_open, &LightSettings::at_eye());
    let plume_rgba_repeat = svet_render::debug::read_rgba8(device, queue, frame.target());
    assert_eq!(
        plume_rgba, plume_rgba_repeat,
        "thermal voxel flames, sparks and smoke must be bit-identical at identical t_s"
    );

    let base_rgb = patch_linear_rgb(&plume_rgba, W, [45, 51], [37, 42]);
    let upper_clear = patch_linear_rgb(&clear_rgba, W, [45, 51], [15, 21]);
    let upper_plume = patch_linear_rgb(&plume_rgba, W, [45, 51], [15, 21]);
    let base_y = luma(base_rgb);
    let upper_clear_y = luma(upper_clear);
    let upper_plume_y = luma(upper_plume);
    let upper_t = upper_plume_y / upper_clear_y.max(1e-6);
    println!(
        "thermal 3000K plume linear: base={base_rgb:?} (Y={base_y:.4}), upper_clear={upper_clear:?} (Y={upper_clear_y:.4}), upper_plume={upper_plume:?} (Y={upper_plume_y:.4}), T={upper_t:.4}, base/upper={:.2}x",
        base_y / upper_plume_y.max(1e-6)
    );
    assert!(
        base_rgb[0] > base_rgb[1] && base_rgb[1] > base_rgb[2],
        "3000 K plume incandescent base must satisfy R > G > B, got {base_rgb:?}"
    );
    assert!(
        base_y > 4.0 * upper_plume_y,
        "3000 K plume base luminance ({base_y:.4}) must exceed 4x upper smoke column ({upper_plume_y:.4})"
    );
    assert!(
        upper_clear_y > 0.05 && upper_t < 0.75,
        "upper smoke column must darken white back wall to T < 0.75, got clear={upper_clear_y:.4}, plume={upper_plume_y:.4}, T={upper_t:.4}"
    );

    // Hearth point-light self-shadowing (`Plan 0181` Phase 5): placing a coupled warm point light
    // right inside the hearth must NOT blow out the rising smoke column into a glowing white cone.
    let mut hearth_light = Light::point([50.0, 64.0, 14.0], 180.0);
    hearth_light.color = [1.0, 0.45, 0.12];
    frame.set_lights(&[
        Light::point([116.0, 64.0, 14.0], 280.0),
        Light::point([116.0, 64.0, 32.0], 280.0),
        Light::point([116.0, 64.0, 48.0], 280.0),
        hearth_light,
    ]);
    frame.render(&gpu_open, &cam_open, &LightSettings::at_eye());
    let hearth_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let upper_hearth = patch_linear_rgb(&hearth_rgba, W, [45, 51], [15, 21]);
    let upper_hearth_y = luma(upper_hearth);
    println!(
        "thermal 3000K plume with coupled 180 hearth light: upper={upper_hearth:?} (Y={upper_hearth_y:.4}) vs clear={upper_clear_y:.4}"
    );
    assert!(
        upper_hearth_y < upper_clear_y * 0.85,
        "coupled hearth point light must not turn rising dark smoke into a glowing white cone: clear={upper_clear_y:.4}, with_hearth={upper_hearth_y:.4}"
    );
    check_thermal_ceiling_and_pillar_occlusion(device, queue, frame, &table);
}

/// Part B of the Plan 0181 thermal check: a `2 m` stone ceiling seals the closed room above
/// from smoke, voxel flames and rising sparks (`delta < 1/255`), and a foreground stone pillar
/// occludes the flame base via `hit_pos` reverse-Z depth (`bleed < 2/255`).
fn check_thermal_ceiling_and_pillar_occlusion(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
) {
    let ceil_world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if !(4..124).contains(&x) || !(4..124).contains(&y) || !(4..60).contains(&z) {
                return 1;
            }
            if (26..28).contains(&z) {
                return 1;
            }
            if (30..34).contains(&x) && (62..66).contains(&y) && (4..26).contains(&z) {
                return 1;
            }
            AIR
        }),
        table,
    );
    let gpu_ceil = small_gpu(device, queue, &ceil_world);

    reset_frame(frame, &base_settings(0.25, ToneMap::Identity, false), true);
    frame.set_lights(&[Light::point([112.0, 64.0, 42.0], 800.0)]);
    let cam_upper = Camera {
        position: Vec3::new(15.0, 64.0, 40.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };

    frame.set_media(&[]);
    frame.render(&gpu_ceil, &cam_upper, &LightSettings::at_eye());
    let upper_room_clear = svet_render::debug::read_rgba8(device, queue, frame.target());

    let tall_plume = MediaVolume::thermal_plume([5.0, 6.4, 0.6], 0.60, 4.6, 1.6, 3000.0, 0.75, 2.0);
    frame.set_media(&[tall_plume]);
    frame.render(&gpu_ceil, &cam_upper, &LightSettings::at_eye());
    let upper_room_plume = svet_render::debug::read_rgba8(device, queue, frame.target());

    let mut max_delta = 0u8;
    for (a, b) in upper_room_clear
        .chunks_exact(4)
        .zip(upper_room_plume.chunks_exact(4))
    {
        for k in 0..3 {
            max_delta = max_delta.max(a[k].abs_diff(b[k]));
        }
    }
    println!("closed room above 2 m stone ceiling max delta: {max_delta}/255");
    assert!(
        max_delta < 1,
        "2 m stone ceiling must block all smoke, flame and ember cubes in closed room above (delta < 1/255), got {max_delta}/255"
    );

    // Foreground pillar occlusion (`hit_pos` reverse-Z depth): looking directly through the solid
    // stone pillar at `vx in 30..34, vy in 62..66` toward the fire at `x = 5.0 m, y = 6.4 m`
    // must show 0 flame/ember pixels bleeding across the dark pillar face.
    reset_frame(frame, &base_settings(0.14, ToneMap::Aces, false), true);
    let cam_pillar = Camera {
        position: Vec3::new(15.0, 64.0, 12.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };
    frame.set_media(&[]);
    frame.render(&gpu_ceil, &cam_pillar, &LightSettings::at_eye());
    let pillar_clear = svet_render::debug::read_rgba8(device, queue, frame.target());

    frame.set_media(&[tall_plume]);
    frame.render(&gpu_ceil, &cam_pillar, &LightSettings::at_eye());
    let pillar_plume = svet_render::debug::read_rgba8(device, queue, frame.target());
    let mut pillar_bleed = 0u8;
    for y in 20..=34 {
        for x in 46..=50 {
            let idx = ((y * W + x) * 4) as usize;
            for k in 0..3 {
                pillar_bleed =
                    pillar_bleed.max(pillar_plume[idx + k].saturating_sub(pillar_clear[idx + k]));
            }
        }
    }
    println!("foreground stone pillar occlusion max bleed: {pillar_bleed}/255");
    assert!(
        pillar_bleed < 2,
        "foreground stone pillar must occlude flame and ember cubes cleanly (bleed < 2/255), got {pillar_bleed}/255"
    );
}

/// Phases 1 & 2 (`< 9 s` on lavapipe): bounded smoke attenuation (`T < 0.70`), stained-glass red
/// shaft invariance at `0.10 m` and `0.05 m` (`R > 2.2 * G`, `<= 2/255`), analytic point-light
/// halo with `10 cm` pillar shadow (`< 15%`), `5 cm` wall anti-leak bilateral lookup (`< 2/255`),
/// 16-frame static convergence (`p99 < 1/255`) with 1-frame `90`-degree sun-jump reset, and
/// Plan 0181 Phase 1 `3000 K` blackbody fire plume, upper-column smoke extinction and `2 m`
/// stone ceiling isolation.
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
    check_thermal_plume_blackbody_smoke_and_ceiling(&device, &queue, &mut frame);
}

/// Regression (`Plan 0187` Fix 2): a column inside the near XY `mirror_window` whose floor
/// (`z < 16`) is loaded in near `GpuWorld` (`column_map`) while its high roof (`z ~ 200`) sits
/// outside the near Z window and is only present in `L1` `FarField` (`level_columns`) must keep
/// indoor froxels between floor and `L1` roof suppressed (`outdoors == 0`), blocking outdoor
/// valley mist from leaking into the interior hall.
#[test]
fn froxel_indoor_under_far_l1_roof_suppresses_outdoor_mist() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let dark_stone = table.push(Material {
        albedo: [0.02, 0.02, 0.02],
        ..Material::named("dark_stone")
    });
    assert_eq!(dark_stone, 1);

    // Near window: 2 x 2 x 1 chunks (`x,y in 0..128, z in 0..64` at 0.10 m/vox = 12.8 x 12.8 x 6.4 m)
    // holding ONLY a floor (`z < 16`) and a dark back wall (`x >= 112, z < 60`), NO roof in near
    // `column_map` (`top == 15` everywhere across the hall `x < 112`).
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(|[x, _, z]: [i32; 3]| {
            if z < 16 || (x >= 112 && z < 60) {
                1
            } else {
                AIR
            }
        }),
        &table,
    );

    // `L1` roof slab strictly above the near Z window (`ClipCoord(1, [0, 0, 1])` spans world
    // `x,y in 0..128, z in 128..256`; brick `bz = 4` fills local cells `z in 32..40` -> world
    // voxel `z in 192..207`).
    let mut roof_chunk = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        if b[2] == 4 {
            roof_chunk.set_brick(slot, Brick::Uniform(1));
        }
    }
    let roof_clip = Arc::new(ClipChunk::Cells(Box::new(roof_chunk)));
    for cy in -1..=1 {
        for cx in -1..=1 {
            world.insert_clip(ClipCoord::new(1, [cx, cy, 1]), Arc::clone(&roof_clip));
        }
    }

    let far_switch = [128.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9];
    let make_gpu = |far_on: bool| -> GpuWorld {
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                clip_window: 3,
                clip_records: 128,
                clip_quads: 1 << 18,
                ..small(MirrorWindow::Fixed(world.extent()))
            },
        );
        gpu.set_focus(VoxelCoord([64, 64, 32]));
        if far_on {
            gpu.set_far(1, far_switch);
        }
        sync_now(&mut gpu, &world).expect("sync hall world");
        gpu
    };

    let gpu_open = make_gpu(false);
    let gpu_l1_roofed = make_gpu(true);

    // Sun sits behind the back wall (`+X`) so the back wall's `-X` face facing the camera is
    // self-shadowed and dark without mist, isolating the froxel outdoor valley mist signal.
    let elev = 35.0_f32.to_radians();
    let sun_dir = [elev.cos(), 0.0, elev.sin()];
    let sky = Sky {
        altitude_zero_z: 16.0,
        haze: 30.0,
        mist: Mist {
            density_per_km: 120.0,
            falloff_m: 30.0,
            base_m: 12.0,
            g: 0.55,
        },
        ..Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)))
    };
    let cam = Camera {
        position: Vec3::new(16.0, 64.0, 30.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 50.0_f32.to_radians(),
    };

    let mut frame = Frame::new(&device, &queue, W, H);
    let settings_on = base_settings(0.06, ToneMap::Aces, true);
    let mut settings_off = base_settings(0.06, ToneMap::Aces, false);
    settings_off.volumetrics = VolumetricQuality::Off;

    reset_frame(&mut frame, &settings_off, true);
    frame.set_far_field(true, far_switch);
    frame.set_sky(Some(sky));
    frame.render(&gpu_l1_roofed, &cam, &LightSettings::at_eye());
    let base_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    reset_frame(&mut frame, &settings_on, true);
    frame.set_far_field(false, far_switch);
    frame.set_sky(Some(sky));
    frame.render(&gpu_open, &cam, &LightSettings::at_eye());
    let open_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    reset_frame(&mut frame, &settings_on, true);
    frame.set_far_field(true, far_switch);
    frame.set_sky(Some(sky));
    frame.render(&gpu_l1_roofed, &cam, &LightSettings::at_eye());
    let roofed_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    // Center patch looks straight across the hall (`z = 30`, above near floor `z = 15`, below
    // `L1`-only roof `z = 207`) at the self-shadowed dark back wall (`x = 112`, distance `9.6 m`).
    let base_mid = patch_bytes_rgb(&base_rgba, W, [32, 64], [18, 36]);
    let open_mid = patch_bytes_rgb(&open_rgba, W, [32, 64], [18, 36]);
    let roofed_mid = patch_bytes_rgb(&roofed_rgba, W, [32, 64], [18, 36]);
    let luma = |rgb: [f32; 3]| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    let base_luma = luma(base_mid);
    let open_luma = luma(open_mid);
    let roofed_luma = luma(roofed_mid);
    let open_mist = open_luma - base_luma;
    let roofed_mist = (roofed_luma - base_luma).max(0.0);
    println!(
        "far-L1-roof hall mist suppression sRGB: base={base_mid:?} (Y={base_luma:.2}), open={open_mid:?} (Y={open_luma:.2}), l1_roofed={roofed_mid:?} (Y={roofed_luma:.2}), mist_delta open={open_mist:.2} roofed={roofed_mist:.2}"
    );
    assert!(
        open_mist > 60.0,
        "unroofed control must show bright outdoor valley mist: base={base_mid:?}, open={open_mid:?}"
    );
    assert!(
        roofed_mist < 8.0 && roofed_mist < 0.10 * open_mist,
        "L1-only roof above near-window floor must suppress outdoor valley mist in indoor froxels: base={base_mid:?}, open={open_mid:?}, roofed={roofed_mid:?}"
    );
}

fn ray_hits_aabb(
    o: [f32; 3],
    d: [f32; 3],
    bmin: [f32; 3],
    bmax: [f32; 3],
    mut t0: f32,
    mut t1: f32,
) -> bool {
    for k in 0..3 {
        if d[k].abs() < 1e-6 {
            if o[k] < bmin[k] || o[k] > bmax[k] {
                return false;
            }
        } else {
            let inv = 1.0 / d[k];
            let ta = (bmin[k] - o[k]) * inv;
            let tb = (bmax[k] - o[k]) * inv;
            t0 = t0.max(ta.min(tb));
            t1 = t1.min(ta.max(tb));
            if t0 > t1 {
                return false;
            }
        }
    }
    t0 <= t1
}

fn check_bare_frame_defaults_off_until_enabled(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
) {
    assert_eq!(
        RenderSettings::default().volumetrics,
        VolumetricQuality::Medium
    );
    assert_eq!(
        RenderSettings::profile(Profile::Floor).volumetrics,
        VolumetricQuality::Medium
    );
    assert_eq!(
        RenderSettings::profile(Profile::Rich).volumetrics,
        VolumetricQuality::High
    );
    assert_eq!(
        RenderSettings::profile(Profile::Portable).volumetrics,
        VolumetricQuality::Low
    );
    assert_eq!(frame.settings().volumetrics, VolumetricQuality::Off);

    let mut table = MaterialTable::new();
    table.push(Material::named("stone"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { AIR }),
        &table,
    );
    let gpu = small_gpu(device, queue, &world);
    let sun_dir = [0.0, -0.7, 0.7141428];
    let sky = Sky {
        altitude_zero_z: 8.0,
        haze: 15.0,
        mist: Mist {
            density_per_km: 60.0,
            falloff_m: 20.0,
            base_m: 1.0,
            g: 0.5,
        },
        ..Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)))
    };
    frame.set_sky(Some(sky));
    let mut s = frame.settings();
    s.aerial = true;
    frame.apply_settings(&s);
    frame.set_media(&[MediaVolume::box_volume(
        [3.2, 3.2, 2.0],
        [1.2, 1.2, 0.8],
        0.25,
    )]);
    let cam = Camera {
        position: Vec3::new(16.0, 32.0, 20.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60.0_f32.to_radians(),
    };
    frame.render_once(&gpu, &cam, &LightSettings::default());
    assert_eq!(
        svet_render::debug::froxel_bytes(frame),
        0,
        "bare Frame::new must allocate 0 B froxel targets before volumetrics is enabled"
    );
    assert_eq!(
        svet_render::debug::froxel_dispatches(frame),
        0,
        "bare Frame::new must record 0 froxel dispatches before volumetrics is enabled"
    );
    assert!(svet_render::debug::froxel_scatter_hist(frame).is_none());

    // Enabling via `set_volumetrics(Low)` allocates `96 x 54 x 48` targets and runs 3 dispatches.
    frame.set_volumetrics(VolumetricQuality::Low);
    frame.render_once(&gpu, &cam, &LightSettings::default());
    assert!(svet_render::debug::froxel_bytes(frame) > 0);
    assert_eq!(svet_render::debug::froxel_dispatches(frame), 3);
    assert_eq!(
        svet_render::debug::froxel_scatter_hist(frame)
            .unwrap()
            .width(),
        96
    );

    // `RenderSettings::default()` (`Profile::Floor`) enables `Medium` (`128 x 72 x 64`).
    // `RenderSettings::default()` (`Profile::Floor`) enables `Medium` (`128 x 72 x 64`), and
    // `Profile::Rich` enables `High` (`192 x 108 x 64`).
    let mut probe = Frame::new(device, queue, 16, 16);
    probe.apply_settings(&RenderSettings::default());
    assert_eq!(probe.settings().volumetrics, VolumetricQuality::Medium);
    probe.apply_settings(&RenderSettings::profile(Profile::Rich));
    assert_eq!(probe.settings().volumetrics, VolumetricQuality::High);
    drop(probe);

    let mut floor = frame.settings();
    floor.volumetrics = RenderSettings::default().volumetrics;
    frame.apply_settings(&floor);
    frame.render_once(&gpu, &cam, &LightSettings::default());
    assert_eq!(frame.settings().volumetrics, VolumetricQuality::Medium);
    assert_eq!(svet_render::debug::froxel_dispatches(frame), 3);
    assert_eq!(
        svet_render::debug::froxel_scatter_hist(frame)
            .unwrap()
            .width(),
        128
    );

    let mut rich = floor;
    rich.volumetrics = RenderSettings::profile(Profile::Rich).volumetrics;
    frame.apply_settings(&rich);
    frame.render_once(&gpu, &cam, &LightSettings::default());
    assert_eq!(frame.settings().volumetrics, VolumetricQuality::High);
    assert_eq!(svet_render::debug::froxel_dispatches(frame), 3);
    assert_eq!(
        svet_render::debug::froxel_scatter_hist(frame)
            .unwrap()
            .width(),
        192
    );
}

/// Plan 0218 Phase 2: bare `Frame::new` stays at `VolumetricQuality::Off` (`0 B`, `0` dispatches)
/// until `apply_settings` or `set_volumetrics` enables a tier, and carving an `r = 1 m` hole under
/// `VolumetricQuality::Medium` updates froxels intersecting the edit AABB while preserving
/// `>= 95%` unchanged `scatter_hist` texels outside the edit ray cone.
#[test]
fn bare_frame_defaults_off_and_local_carve_preserves_froxel_history() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = Frame::new(&device, &queue, W, H);
    check_bare_frame_defaults_off_until_enabled(&device, &queue, &mut frame);

    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.35, 0.34, 0.32],
        ..Material::named("stone")
    });
    assert_eq!(stone, 1);

    // 3 x 3 x 1 chunks (`19.2 m x 19.2 m x 6.4 m` at `0.10 m/vox`) with ground `z < 8` and a
    // `1.0 m`-thick stone wall (`x in 83..93, y in 80..112, z in 8..30`) ahead of the camera so
    // an `r = 1 m` (`10`-voxel) carve at `[88, 96, 22]` punches cleanly through into sunlit air.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [3, 3, 1]),
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < 8 || ((83..93).contains(&x) && (80..112).contains(&y) && (8..30).contains(&z)) {
                1
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut gpu = small_gpu(&device, &queue, &world);

    let mut settings = base_settings(0.04, ToneMap::Aces, true);
    settings.volumetrics = VolumetricQuality::Medium;
    reset_frame(&mut frame, &settings, true);
    frame.set_dt(1.0 / 60.0);

    let elev = 52.0_f32.to_radians();
    let sun_dir = [0.0, -elev.cos(), elev.sin()];
    frame.set_sky(Some(Sky {
        altitude_zero_z: 8.0,
        haze: 20.0,
        mist: Mist {
            density_per_km: 80.0,
            falloff_m: 20.0,
            base_m: 0.8,
            g: 0.55,
        },
        ..Sky::new(Body::sun(sun_dir), Body::moon(sun_dir.map(|c| -c)))
    }));

    let cam = Camera {
        position: Vec3::new(16.0, 96.0, 22.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 70.0_f32.to_radians(),
    };
    for _ in 0..12 {
        frame.render_once(&gpu, &cam, &LightSettings::default());
    }
    let before = svet_render::debug::read_rgba16u(
        &device,
        &queue,
        svet_render::debug::froxel_scatter_hist(&frame).expect("Medium scatter_hist allocated"),
    );

    // One extra resting frame at `dt = 1/60` past `still > 7.5` must keep all outdoor froxels
    // frozen (only near-wall `!outdoors` indoor-wisp froxels within 2.2 m of the wall convect).
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let rest_check = svet_render::debug::read_rgba16u(
        &device,
        &queue,
        svet_render::debug::froxel_scatter_hist(&frame).unwrap(),
    );
    assert_resting_froxels_frozen(&cam, &before, &rest_check);

    // Carve an `r = 1 m` (`10`-voxel radius at `0.10 m/vox`) hole through the stone wall,
    // measured against `rest_check` (immediately preceding frame `N - 1`).
    let (mut writer, _) = world.into_writer();
    let center = Fixed3([88 * FIXED_ONE, 96 * FIXED_ONE, 22 * FIXED_ONE]);
    let edit = writer
        .apply(&EditOp::sphere(center, 10 * FIXED_ONE, Mode::Carve))
        .expect("carve r=1m sphere");
    let (min_v, max_v) = edit.aabb.expect("carve touched wall bricks");
    sync_now(&mut gpu, writer.world()).expect("sync carved wall");
    frame.invalidate(min_v.0, max_v.0);
    frame.render_once(&gpu, &cam, &LightSettings::default());

    let after = svet_render::debug::read_rgba16u(
        &device,
        &queue,
        svet_render::debug::froxel_scatter_hist(&frame).unwrap(),
    );
    assert_local_carve_preserves_outside_cone(
        &cam,
        sun_dir,
        [min_v.0, max_v.0],
        &rest_check,
        &after,
    );
}

fn assert_resting_froxels_frozen(cam: &Camera, before: &[[u16; 4]], rest_check: &[[u16; 4]]) {
    let rest_unchanged = before
        .iter()
        .zip(rest_check)
        .filter(|(a, b)| a == b)
        .count();
    let rest_share = rest_unchanged as f64 / before.len() as f64;
    println!(
        "resting dt=1/60 scatter_hist unchanged: {rest_unchanged}/{} ({:.2}%)",
        before.len(),
        rest_share * 100.0
    );
    assert!(
        rest_share >= 0.98,
        "resting outdoor froxel scatter_hist past still > 7.5 must keep >= 98% texels frozen, got {:.2}% ({rest_unchanged}/{})",
        rest_share * 100.0,
        before.len()
    );

    let [gw, gh, gd] = [128usize, 72usize, 64usize];
    assert_eq!(before.len(), gw * gh * gd);
    let (fwd, right, up) = cam.basis();
    let tan_v = (0.5 * cam.vfov).tan();
    let aspect = W as f32 / H as f32;
    let log_r = (96.0_f32 / 0.5_f32).ln();
    let z_at = |s: f32| 0.5_f32 * ((s / gd as f32) * log_r).exp();

    let mut outdoor_total = 0usize;
    let mut outdoor_unchanged = 0usize;
    for gz in 0..gd {
        let tc_vox = z_at(gz as f32 + 0.5) * 10.0;
        for gy in 0..gh {
            let ny = ((gy as f32 + 0.5) / gh as f32) * 2.0 - 1.0;
            for gx in 0..gw {
                let nx = ((gx as f32 + 0.5) / gw as f32) * 2.0 - 1.0;
                let dir = (fwd + right * (nx * tan_v * aspect) - up * (ny * tan_v)).normalize();
                let wc = cam.position + dir * tc_vox;
                // Froxels outside the stone wall's 2.5 m indoor-wisp shelter envelope are pure
                // open-air outdoor froxels (`outdoors == true`).
                let near_wall_wisp =
                    (58.0..118.0).contains(&wc.x) && (55.0..137.0).contains(&wc.y) && wc.z <= 35.0;
                if !near_wall_wisp {
                    let idx = (gz * gh + gy) * gw + gx;
                    outdoor_total += 1;
                    if before[idx] == rest_check[idx] {
                        outdoor_unchanged += 1;
                    }
                }
            }
        }
    }
    println!(
        "resting pure outdoor froxels unchanged: {outdoor_unchanged}/{outdoor_total} ({:.2}%)",
        (outdoor_unchanged as f64 / outdoor_total.max(1) as f64) * 100.0
    );
    assert!(
        outdoor_total > 450_000 && outdoor_unchanged == outdoor_total,
        "resting outdoor froxels past still > 7.5 must hold 100.0% bit-identical scatter_hist, got {outdoor_unchanged}/{outdoor_total}"
    );
}

fn assert_local_carve_preserves_outside_cone(
    cam: &Camera,
    sun_dir: [f32; 3],
    [min_v, max_v]: [[i32; 3]; 2],
    before: &[[u16; 4]],
    after: &[[u16; 4]],
) {
    let [gw, gh, gd] = [128usize, 72usize, 64usize];
    let (fwd, right, up) = cam.basis();
    let tan_v = (0.5 * cam.vfov).tan();
    let aspect = W as f32 / H as f32;
    let log_r = (96.0_f32 / 0.5_f32).ln();
    let z_at = |s: f32| 0.5_f32 * ((s / gd as f32) * log_r).exp();
    let cone_min = min_v.map(|c| c as f32 - 8.0);
    let cone_max = max_v.map(|c| (c + 1) as f32 + 8.0);

    let mut dirs = Vec::with_capacity(gw * gh);
    for gy in 0..gh {
        let ny = ((gy as f32 + 0.5) / gh as f32) * 2.0 - 1.0;
        for gx in 0..gw {
            let nx = ((gx as f32 + 0.5) / gw as f32) * 2.0 - 1.0;
            let dir = (fwd + right * (nx * tan_v * aspect) - up * (ny * tan_v)).normalize();
            let view_hits = ray_hits_aabb(
                cam.position.to_array(),
                dir.to_array(),
                cone_min,
                cone_max,
                0.0,
                960.0,
            );
            dirs.push((dir, view_hits));
        }
    }

    let mut carved_core_total = 0usize;
    let mut carved_core_updated = 0usize;
    let mut outside_cone_total = 0usize;
    let mut outside_cone_unchanged = 0usize;
    for gz in 0..gd {
        let tc_vox = z_at(gz as f32 + 0.5) * 10.0;
        for gy in 0..gh {
            for gx in 0..gw {
                let (dir, in_view_cone) = dirs[gy * gw + gx];
                let wc = cam.position + dir * tc_vox;
                let idx = (gz * gh + gy) * gw + gx;
                if (84.0..92.0).contains(&wc.x)
                    && (91.0..101.0).contains(&wc.y)
                    && (17.0..27.0).contains(&wc.z)
                {
                    carved_core_total += 1;
                    if before[idx] != after[idx] && after[idx][3] != 0 {
                        carved_core_updated += 1;
                    }
                }
                if !in_view_cone
                    && !ray_hits_aabb(wc.to_array(), sun_dir, cone_min, cone_max, 0.0, 960.0)
                {
                    outside_cone_total += 1;
                    if before[idx] == after[idx] {
                        outside_cone_unchanged += 1;
                    }
                }
            }
        }
    }
    let unchanged_share = outside_cone_unchanged as f64 / outside_cone_total.max(1) as f64;
    println!(
        "local r=1m carve froxels: carved_core {carved_core_updated}/{carved_core_total} updated, outside_cone {outside_cone_unchanged}/{outside_cone_total} unchanged ({:.2}%)",
        unchanged_share * 100.0
    );
    assert!(
        carved_core_total > 0 && carved_core_updated > 0,
        "froxels inside carved r=1m hole must update on carve frame: {carved_core_updated}/{carved_core_total}"
    );
    assert!(
        outside_cone_total > 400_000 && unchanged_share >= 0.95,
        "must preserve >= 95% unchanged scatter_hist texels outside edit ray cone, got {:.2}% ({outside_cone_unchanged}/{outside_cone_total})",
        unchanged_share * 100.0
    );
}
