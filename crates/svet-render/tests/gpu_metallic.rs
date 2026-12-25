//! Opaque metallic and GGX specular shading tests (ADR-0128, Plan 0173).

mod support;

use std::f32::consts::FRAC_PI_4;

use support::device;
use svet_render::debug::read_rgba8;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, Light, LightSettings,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    wgpu,
};
use svet_world::*;

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn linear_frame(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32) -> Frame {
    let mut frame = Frame::new(device, queue, w, h);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        lamp_bounce: false,
        light_floor: 0.0,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    frame
}

fn srgb_to_linear_u8(v: u8) -> f32 {
    (f32::from(v) / 255.0).powf(2.2)
}

fn linear_lum(px: [u8; 4]) -> f32 {
    0.2126 * srgb_to_linear_u8(px[0])
        + 0.7152 * srgb_to_linear_u8(px[1])
        + 0.0722 * srgb_to_linear_u8(px[2])
}

/// Plan 0173 Phase 1:
/// 1. A matte `roughness = 1.0, metallic = 0.0` wall matches analytic Lambertian diffuse
///    baseline within `1/255`.
/// 2. A `metallic = 1.0, roughness = 0.2` gold floor produces a tinted highlight (`R > G > B`,
///    `> 3x` off-axis luminance) at the mirror angle to an unshadowed spot light.
/// 3. Placing an occluder between the spot light and gold surface drops that highlight to `0`.
#[test]
fn matte_invariance_gold_ggx_highlight_and_occlusion() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let matte_albedo = [0.60_f32, 0.45, 0.30];
    let matte = table.push(Material {
        albedo: matte_albedo,
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("matte_wall")
    });
    let gold = table.push(Material {
        albedo: [0.95, 0.72, 0.22],
        roughness: 0.2,
        metallic: 1.0,
        ..Material::named("gold")
    });
    let blocker = table.push(Material {
        albedo: [0.2; 3],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("blocker")
    });

    // Two adjacent flat slabs at z < 8: y < 32 matte wall, y >= 32 gold block.
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let world = World::generate(
        extent,
        &FnSource(move |[_, y, z]: [i32; 3]| {
            if z < 8 {
                if y < 32 { matte } else { gold }
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut gpu = sync_world(&device, &queue, &world);
    let (w, h) = (33u32, 33u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let center = ((h / 2) * w + (w / 2)) as usize * 4;

    // 1. Matte wall at (32.0, 16.0, 8.0) lit by a point light at (32.0, 16.0, 16.0):
    //    dist = 8.0, ndl = 1.0, intensity = 32.0 -> lit = 0.5 -> linear = matte_albedo * 0.5.
    let matte_cam = Camera {
        position: Vec3::new(24.0, 16.0, 16.0),
        yaw: 0.0,
        pitch: -FRAC_PI_4,
        vfov: 0.8,
    };
    let matte_light = Light::point([32.0, 16.0, 16.0], 32.0);
    frame.set_lights(&[matte_light]);
    frame.render(&gpu, &matte_cam, &LightSettings::at_eye());
    let matte_img = read_rgba8(&device, &queue, frame.target());
    let matte_px = &matte_img[center..center + 4];
    for c in 0..3 {
        let want = (matte_albedo[c] * 0.5).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
        let diff = (f32::from(matte_px[c]) - want).abs();
        assert!(
            diff <= 1.0,
            "matte wall ch {c}: got {}, want {want:.2} (diff {diff:.2} > 1/255)",
            matte_px[c]
        );
    }

    // 2. Gold surface at (32.0, 48.0, 8.0) viewed at 45 deg from (24.0, 48.0, 16.0):
    //    mirror direction is (+1, 0, +1)/sqrt(2), so spot light at (40.0, 48.0, 16.0) aims
    //    directly at the hit along the mirror angle (`vpx > 2.5`, crisp GGX lobe).
    let gold_cam = Camera {
        position: Vec3::new(24.0, 48.0, 16.0),
        yaw: 0.0,
        pitch: -FRAC_PI_4,
        vfov: 0.8,
    };
    let hit_pt = Vec3::new(32.0, 48.0, 8.0);
    let mirror_pos = Vec3::new(40.0, 48.0, 16.0);
    let mirror_spot = Light {
        pos: mirror_pos.to_array(),
        dir: (hit_pt - mirror_pos).normalize().to_array(),
        intensity: 0.4,
        color: [1.0; 3],
        cos_inner: 0.90,
        cos_outer: 0.75,
        flags: Light::ON | Light::SHADOWS,
        _pad: [0; 3],
    };
    frame.set_lights(&[mirror_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let mirror_img = read_rgba8(&device, &queue, frame.target());
    let mpx = [
        mirror_img[center],
        mirror_img[center + 1],
        mirror_img[center + 2],
        mirror_img[center + 3],
    ];
    assert!(
        mpx[0] > mpx[1] && mpx[1] > mpx[2] && mpx[0] > 120,
        "gold mirror highlight must be tinted R > G > B and bright, got {mpx:?}"
    );

    // Off-axis spot light at the exact same distance (8*sqrt(2)) and elevation (ndl = cos 45),
    // rotated 90 deg in azimuth so the half-vector tilts well away from +Z.
    let off_pos = Vec3::new(32.0, 40.0, 16.0);
    let off_spot = Light {
        pos: off_pos.to_array(),
        dir: (hit_pt - off_pos).normalize().to_array(),
        ..mirror_spot
    };
    frame.set_lights(&[off_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let off_img = read_rgba8(&device, &queue, frame.target());
    let opx = [
        off_img[center],
        off_img[center + 1],
        off_img[center + 2],
        off_img[center + 3],
    ];
    let mirror_lum = linear_lum(mpx);
    let off_lum = linear_lum(opx);
    assert!(
        mirror_lum > 3.0 * off_lum.max(1e-4),
        "gold mirror highlight lum ({mirror_lum:.4}, {mpx:?}) must exceed 3x off-axis ({off_lum:.4}, {opx:?})"
    );

    // 3. Place an occluder between the hit (32, 48, 8) and the mirror spot (40, 48, 16),
    //    restore the mirror spot light, and verify the highlight drops to 0.
    let (mut writer, _residency) = world.into_writer();
    writer
        .apply(&EditOp::box_(
            Fixed3([35 * FIXED_ONE, 45 * FIXED_ONE, 11 * FIXED_ONE]),
            Fixed3([38 * FIXED_ONE, 51 * FIXED_ONE, 14 * FIXED_ONE]),
            Mode::Fill(blocker),
        ))
        .expect("place occluder");
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(writer.world(), &mut enc).expect("sync occluder");
    queue.submit([enc.finish()]);

    frame.set_lights(&[mirror_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let occ_img = read_rgba8(&device, &queue, frame.target());
    let occ_px = &occ_img[center..center + 3];
    assert_eq!(
        occ_px,
        &[0, 0, 0],
        "occluded gold highlight must drop to 0, got {occ_px:?}"
    );
}
