//! Optical liquid surfaces (ADR-0029, Plan 0034 Phase 1): exact dielectric Fresnel reflection,
//! Snell refraction invariance across voxel sizes, metric Beer-Lambert depth absorption and
//! lazy dry-world target allocation.

mod support;

use std::f32::consts::FRAC_PI_2;

use support::device;
use svet_render::debug::{
    hit_positions, liquid_add, liquid_mul, liquid_rec, read_rgba8, read_rgba16f, read_rgba32f,
};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    sky::Sky,
    wgpu,
};
use svet_world::*;

/// Exact unpolarized dielectric Fresnel reflectance for air (`eta_i`) into medium (`eta_t`).
fn fresnel_exact(cos_i: f32, eta_i: f32, eta_t: f32) -> f32 {
    let cos_i = cos_i.clamp(0.0, 1.0);
    let sin2_i = (1.0 - cos_i * cos_i).max(0.0);
    let eta = eta_i / eta_t;
    let sin2_t = eta * eta * sin2_i;
    if sin2_t >= 1.0 {
        return 1.0;
    }
    let cos_t = (1.0 - sin2_t).sqrt();
    let r_par = (eta_t * cos_i - eta_i * cos_t) / (eta_t * cos_i + eta_i * cos_t);
    let r_perp = (eta_i * cos_i - eta_t * cos_t) / (eta_i * cos_i + eta_t * cos_t);
    0.5 * (r_par * r_par + r_perp * r_perp)
}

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

fn pond_world(
    extent: ChunkExtent,
    floor_top_z: i32,
    water_top_z: i32,
    floor: Material,
    water: Material,
    voxel_size: f32,
) -> World {
    let mut table = MaterialTable::new();
    let floor_id = table.push(floor);
    let water_id = table.push(water);
    World::generate(
        extent,
        &FnSource(move |v: [i32; 3]| {
            if v[2] < floor_top_z {
                floor_id
            } else if v[2] < water_top_z {
                water_id
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size)
}

/// Plan 0034 Phase 1: a flat `ior = 1.333` pond under a unit uniform sky matches exact
/// unpolarized dielectric Fresnel at 0, 45, 60 and 80 deg within `1e-3`.
#[test]
fn flat_pond_matches_exact_dielectric_fresnel() {
    let Some((device, queue)) = device() else {
        return;
    };
    let floor = Material {
        albedo: [0.0; 3],
        ..Material::named("black_floor")
    };
    let water = Material::liquid(
        "pond",
        LiquidOptics {
            absorption_m: [0.0; 3],
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    );
    let world = pond_world(
        ChunkExtent::new([0, 0, 0], [4, 1, 1]),
        10,
        20,
        floor,
        water,
        0.10,
    );
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = linear_frame(&device, &queue, 1, 1);
    frame.set_sky(Some(Sky::uniform(1.0)));

    for deg in [0.0_f32, 45.0, 60.0, 80.0] {
        let pitch = -(90.0 - deg).to_radians();
        let camera = Camera {
            position: Vec3::new(16.0, 32.5, 24.0),
            yaw: 0.0,
            pitch,
            vfov: 1.0,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
        let want = fresnel_exact(deg.to_radians().cos(), 1.0, 1.333);
        for (c, &got) in add[..3].iter().enumerate() {
            let err = (got - want).abs();
            assert!(
                err < 1e-3,
                "angle {deg} deg ch {c}: got {got:.6}, want {want:.6} (err {err:.6})",
            );
        }
        let px = read_rgba8(&device, &queue, frame.target());
        let want_srgb = want.powf(1.0 / 2.2) * 255.0;
        for (c, &byte) in px[..3].iter().enumerate() {
            assert!(
                (byte as f32 - want_srgb).abs() <= 1.5,
                "angle {deg} deg LDR ch {c}: got {byte}, want {want_srgb:.2}",
            );
        }
    }
}

/// Plan 0034 Phase 1: a 45-deg ray entering a flat `ior = 1.333` pond refracts onto a `2 m`
/// floor within `0.01` voxel of Snell's horizontal offset, identically in physical metres at
/// `0.10 m` and `0.05 m` `voxel_size`.
#[test]
fn snell_refraction_matches_offset_identically_at_ten_and_five_cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sin_t = std::f32::consts::FRAC_1_SQRT_2 / 1.333;
    let cos_t = (1.0 - sin_t * sin_t).sqrt();
    let tan_t = sin_t / cos_t;

    let frame = linear_frame(&device, &queue, 1, 1);
    let mut offsets_m = Vec::new();
    for (voxel_size, depth_vox) in [(0.10_f32, 20_i32), (0.05_f32, 40_i32)] {
        let floor_z = 10;
        let surface_z = floor_z + depth_vox;
        let world = pond_world(
            ChunkExtent::new([0, 0, 0], [2, 1, 1]),
            floor_z,
            surface_z,
            Material::named("floor"),
            Material::liquid(
                "pond",
                LiquidOptics {
                    absorption_m: [0.0; 3],
                    scattering_m: 0.0,
                    ior: 1.333,
                    wave_scale: 0.0,
                },
            ),
            voxel_size,
        );
        let gpu = sync_world(&device, &queue, &world);
        let eye_x = 10.0;
        let height_above = 5.0;
        let camera = Camera {
            position: Vec3::new(eye_x, 32.5, surface_z as f32 + height_above),
            yaw: 0.0,
            pitch: -45.0_f32.to_radians(),
            vfov: 1.0,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let pos = read_rgba32f(&device, &queue, hit_positions(&frame))[0];
        let surface_x = eye_x + height_above;
        let want_dx_vox = depth_vox as f32 * tan_t;
        let want_x = surface_x + want_dx_vox;
        let got_dx_vox = pos[0] - surface_x;
        assert!(
            (pos[0] - want_x).abs() < 0.01,
            "voxel_size={voxel_size}: hit x={:.5}, want {want_x:.5} (got_dx={got_dx_vox:.5}, want_dx={want_dx_vox:.5})",
            pos[0]
        );
        assert!(
            (pos[2] - floor_z as f32).abs() < 0.01,
            "voxel_size={voxel_size}: hit z={:.5}, want {floor_z}",
            pos[2]
        );
        offsets_m.push(got_dx_vox * voxel_size);
    }
    assert!(
        (offsets_m[0] - offsets_m[1]).abs() < 1e-3,
        "physical Snell offsets differ between 0.10 m ({:.5} m) and 0.05 m ({:.5} m)",
        offsets_m[0],
        offsets_m[1]
    );
}

/// Plan 0034 Phase 1: `1 m` of water (`absorption_m = [0.45, 0.06, 0.02]`) absorbs an
/// emissive floor within `1e-3` of `(1 - F) * exp(-sigma_a)` at both `0.10 m` and `0.05 m`
/// voxel sizes, and adding `scattering_m > 0` adds turquoise-weighted in-scatter.
#[test]
fn beer_lambert_absorbs_one_meter_of_water_within_1e_3() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sigma_a = [0.45_f32, 0.06, 0.02];
    let f0 = fresnel_exact(1.0, 1.0, 1.333);
    let want: [f32; 3] = sigma_a.map(|s| (1.0 - f0) * (-s).exp());

    let mut frame = linear_frame(&device, &queue, 1, 1);
    for (voxel_size, depth_vox) in [(0.10_f32, 10_i32), (0.05_f32, 20_i32)] {
        let floor_z = 10;
        let surface_z = floor_z + depth_vox;
        let floor = Material {
            albedo: [0.0; 3],
            emission: [1.0; 3],
            ..Material::named("glow_floor")
        };
        let water = Material::liquid(
            "pond",
            LiquidOptics {
                absorption_m: sigma_a,
                scattering_m: 0.0,
                ior: 1.333,
                wave_scale: 0.0,
            },
        );
        let world = pond_world(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            floor_z,
            surface_z,
            floor,
            water,
            voxel_size,
        );
        let gpu = sync_world(&device, &queue, &world);
        let camera = Camera {
            position: Vec3::new(32.5, 32.5, surface_z as f32 + 4.0),
            yaw: 0.0,
            pitch: -FRAC_PI_2,
            vfov: 1.0,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let mul = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"))[0];
        let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
        for c in 0..3 {
            let err = (mul[c] - want[c]).abs();
            assert!(
                err < 1e-3,
                "voxel_size={voxel_size} ch {c}: mul={:.6}, want {:.6} (err {err:.6})",
                mul[c],
                want[c]
            );
            assert!(
                add[c].abs() < 1e-4,
                "voxel_size={voxel_size} ch {c}: expected zero add without sky/scatter, got {}",
                add[c]
            );
        }
        let px = read_rgba8(&device, &queue, frame.target());
        for c in 0..3 {
            let want_srgb = want[c].powf(1.0 / 2.2) * 255.0;
            assert!(
                (px[c] as f32 - want_srgb).abs() <= 1.5,
                "voxel_size={voxel_size} LDR ch {c}: got {}, want {want_srgb:.2}",
                px[c]
            );
        }
    }

    // With scattering > 0 and lit floor, in-scatter contributes positive turquoise-tinted light
    // (blue > green > red under water's red-heavy absorption).
    let scatter_world = pond_world(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        10,
        30,
        Material::named("sand"),
        Material {
            albedo: [0.2, 0.5, 0.6],
            ..Material::liquid(
                "turbid",
                LiquidOptics {
                    absorption_m: sigma_a,
                    scattering_m: 0.08,
                    ior: 1.333,
                    wave_scale: 0.0,
                },
            )
        },
        0.10,
    );
    let gpu = sync_world(&device, &queue, &scatter_world);
    frame.set_sky(Some(Sky::uniform(1.0)));
    let camera = Camera {
        position: Vec3::new(32.5, 32.5, 34.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 1.0,
    };
    frame.render(&gpu, &camera, &LightSettings::at_eye());
    let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
    // Subtract Fresnel sky reflection `f0 * 1.0` to isolate in-scatter.
    let inscatter = [add[0] - f0, add[1] - f0, add[2] - f0];
    assert!(
        inscatter[2] > inscatter[1] && inscatter[1] > inscatter[0] && inscatter[0] > 0.0,
        "expected blue > green > red > 0 in-scatter, got {inscatter:?}"
    );
}

/// Plan 0034 Phase 1: dry worlds keep `+0 B` `frame_bytes` with lazy liquid targets unallocated,
/// and liquid worlds allocate exactly `32 B/px`.
#[test]
fn dry_worlds_keep_zero_liquid_frame_bytes() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut dry_table = MaterialTable::new();
    let rock = dry_table.push(Material::named("rock"));
    let dry_world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| if v[2] < 10 { rock } else { AIR }),
        &dry_table,
    );
    let dry_gpu = sync_world(&device, &queue, &dry_world);
    assert!(!dry_gpu.has_liquid());

    let (w, h) = (32, 24);
    let mut frame = linear_frame(&device, &queue, w, h);
    let base_bytes = frame.frame_bytes();
    let camera = Camera {
        position: Vec3::new(32.5, 32.5, 20.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 1.0,
    };
    frame.render(&dry_gpu, &camera, &LightSettings::at_eye());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "dry world must add +0 B frame_bytes"
    );
    assert!(liquid_add(&frame).is_none());
    assert!(liquid_mul(&frame).is_none());
    assert!(liquid_rec(&frame).is_none());

    let wet_world = pond_world(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        10,
        15,
        Material::named("floor"),
        Material::liquid("water", LiquidOptics::default()),
        0.10,
    );
    let wet_gpu = sync_world(&device, &queue, &wet_world);
    assert!(wet_gpu.has_liquid());
    frame.render(&wet_gpu, &camera, &LightSettings::at_eye());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes + u64::from(w) * u64::from(h) * 32,
        "wet world must allocate exactly 32 B/px"
    );
    assert!(liquid_add(&frame).is_some());
    assert!(liquid_mul(&frame).is_some());
    assert!(liquid_rec(&frame).is_some());

    frame.resize(w, h);
    frame.render(&dry_gpu, &camera, &LightSettings::at_eye());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "after resize back to dry world, liquid targets stay unallocated (+0 B)"
    );
}
