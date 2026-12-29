//! Optical liquid surfaces (ADR-0029, Plan 0034 Phase 1): exact dielectric Fresnel reflection,
//! Snell refraction invariance across voxel sizes, metric Beer-Lambert depth absorption and
//! lazy dry-world target allocation.

#[path = "gpu_liquid/continuity.rs"]
mod continuity;
mod support;

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use support::device;
use svet_render::debug::{
    direct, hit_positions, liquid_add, liquid_mul, liquid_rec, read_buffer, read_rgba8,
    read_rgba16f, read_rgba32f, read_store_pool,
};
use svet_render::test_support::{FrameOnce, FrameSetters, read_f32_texels};
use svet_render::{
    BakeSettings, Camera, Frame, GpuWorld, GpuWorldConfig, Light, LightSettings, LiquidParams,
    MirrorWindow, Profile, RenderSettings, Wave,
    exposure::Exposure,
    glam::Vec3,
    settings::{
        Lighting, LookSettings, RenderScale, ToneMap, UpscalerChoice, ViewMode, WaterReflection,
    },
    sky::{Body, Sky},
    wgpu,
};
use svet_world::layout::{Brick, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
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
    let water_wave_bytes =
        3 * u64::from(svet_render::WATER_WAVE_RES) * u64::from(svet_render::WATER_WAVE_RES) * 8;
    assert_eq!(
        frame.frame_bytes(),
        base_bytes + u64::from(w) * u64::from(h) * 32 + water_wave_bytes,
        "wet world must allocate 32 B/px plus 6.00 MiB toroidal shallow-water heightfield"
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
    assert_eq!(
        dry_gpu.water_tint_bytes(),
        0,
        "dry world allocates 0 B tints"
    );
}

/// Decodes a packed octahedral snorm16 normal from `liquid_rec.z` (matching `hitrec.wgsl`).
fn decode_octa16_u32(packed: u32) -> [f32; 3] {
    let x = ((packed & 0xFFFF) as i16) as f32 / 32767.0;
    let y = ((packed >> 16) as i16) as f32 / 32767.0;
    let mut dx = x;
    let mut dy = y;
    let dz = 1.0 - dx.abs() - dy.abs();
    if dz < 0.0 {
        let ox = dx;
        let oy = dy;
        dx = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        dy = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    [dx / len, dy / len, dz / len]
}

fn read_liquid_rec_px(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    index: usize,
) -> [u32; 4] {
    let buf = liquid_rec(frame).expect("liquid_rec");
    let bytes = read_buffer(device, queue, buf, (index as u64) * 16, 16);
    [
        u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
        u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
    ]
}

/// Plan 0034 Phase 2: a single metric Gerstner wave tilts the `+z` normal by its exact analytic
/// slope when resolved and smoothly fades to `(0, 0, 1)` past 4-pixel footprints.
#[test]
fn single_metric_wave_tilts_normal_by_exact_slope_and_fades_past_four_px() {
    let Some((device, queue)) = device() else {
        return;
    };
    let floor_z = 10;
    let water_top_z = 20;
    let voxel_size = 0.10_f32;
    let world = pond_world(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        floor_z,
        water_top_z,
        Material::named("floor"),
        Material::liquid(
            "wave_pond",
            LiquidOptics {
                absorption_m: [0.0; 3],
                scattering_m: 0.0,
                ior: 1.333,
                wave_scale: 1.0,
            },
        ),
        voxel_size,
    );
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = linear_frame(&device, &queue, 1, 1);

    let lambda = 4.0_f32;
    let amp = 0.25_f32;
    let k = TAU / lambda;
    let mut waves = [Wave::default(); 8];
    waves[0] = Wave {
        dir: [1.0, 0.0],
        wavelength_m: lambda,
        amplitude_m: amp,
        steepness: 0.5,
    };
    frame.set_liquid(&LiquidParams {
        time_s: 0.0,
        gravity_m_s2: LiquidParams::DEFAULT_GRAVITY_M_S2,
        waves,
    });

    // Small pixel footprint (`vfov = 0.02`, `t_s = 10` vox -> `footprint_m ~ 0.02 m << lambda/4`):
    // wave is unattenuated and matches exact analytic 2D swell-envelope Gerstner normal at every phase.
    for x_vox in [5.0_f32, 10.0, 20.0, 40.0] {
        let camera = Camera {
            position: Vec3::new(x_vox, 32.5, water_top_z as f32 + 10.0),
            yaw: 0.0,
            pitch: -FRAC_PI_2,
            vfov: 0.02,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let rec = read_liquid_rec_px(&device, &queue, &frame, 0);
        let got = decode_octa16_u32(rec[2]);
        let px_m = x_vox * voxel_size;
        let py_m = 32.5 * voxel_size;
        let g1x = 0.13 * k;
        let g1y = 0.27 * k;
        let g2x = 0.21 * k;
        let g2y = -0.19 * k;
        let phi1 = g1x * px_m + g1y * py_m + 0.7;
        let phi2 = g2x * px_m + g2y * py_m + 1.9;
        let env = 0.66 + 0.22 * phi1.cos() + 0.12 * phi2.cos();
        let d_env_x = -0.22 * g1x * phi1.sin() - 0.12 * g2x * phi2.sin();
        let d_env_y = -0.22 * g1y * phi1.sin() - 0.12 * g2y * phi2.sin();
        let theta = k * px_m;
        let (s, c) = theta.sin_cos();
        let q = 0.5_f32;
        let ka = k * amp * env;
        let tx = Vec3::new(
            1.0 - q * ka * s + d_env_x * q * amp * c,
            0.0,
            ka * c + d_env_x * amp * s,
        );
        let ty = Vec3::new(d_env_y * q * amp * c, 1.0, d_env_y * amp * s);
        let want = tx.cross(ty).normalize().to_array();
        for c in 0..3 {
            let err = (got[c] - want[c]).abs();
            assert!(
                err < 2e-3,
                "x={x_vox}: normal[{c}] got {:.5}, want {:.5} (err {err:.5})",
                got[c],
                want[c]
            );
        }
    }

    // Large footprint (`vfov = 1.0`, `t_s = 10` vox -> `footprint_m ~ 1.09 m`) with short
    // `wavelength_m = 0.20 m` (well past 4-px footprints): normal fades to exact `(0, 0, 1)`.
    waves[0] = Wave {
        dir: [1.0, 0.0],
        wavelength_m: 0.20,
        amplitude_m: 0.02,
        steepness: 0.0,
    };
    frame.set_liquid(&LiquidParams {
        time_s: 0.0,
        gravity_m_s2: LiquidParams::DEFAULT_GRAVITY_M_S2,
        waves,
    });
    let camera = Camera {
        position: Vec3::new(40.0, 32.5, water_top_z as f32 + 10.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 1.0,
    };
    frame.render(&gpu, &camera, &LightSettings::at_eye());
    let rec = read_liquid_rec_px(&device, &queue, &frame, 0);
    let faded = decode_octa16_u32(rec[2]);
    assert!(
        faded[0].abs() < 1e-4 && faded[1].abs() < 1e-4 && (faded[2] - 1.0).abs() < 1e-4,
        "expected wave past 4-px footprint to fade to (0, 0, 1), got {faded:?}"
    );
}

struct TintedPond {
    floor_id: MaterialId,
    water_id: MaterialId,
}

impl WorldSource for TintedPond {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..512 {
            let b = brick_of_slot(slot);
            let z0 = base[2] + b[2] * 8;
            out.set_brick(
                slot,
                Brick::from_fn(|l| {
                    let z = z0 + l[2];
                    if z < 10 {
                        self.floor_id
                    } else if z < 20 {
                        self.water_id
                    } else {
                        AIR
                    }
                }),
            );
        }
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        // Shared corners along x = 64 (`cx = 0` east == `cx = 1` west): `[64, 255, 224, 180]`.
        let corner = |gx: i32| match gx {
            0 => [255, 64, 64, 255],
            1 => [64, 255, 224, 180],
            _ => [64, 128, 255, 100],
        };
        let west = corner(chunk_xy[0]);
        let east = corner(chunk_xy[0] + 1);
        [west, east, west, east]
    }
}

/// Plan 0034 Phase 2: 4-corner chunk water tints upload into the wrapped `16 B`/column buffer
/// and interpolate seamlessly across chunk borders in `liquid.wgsl`.
#[test]
fn four_corner_water_tints_interpolate_seamlessly_across_chunk_borders() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sigma_a = [0.45_f32, 0.06, 0.02];
    let sigma_s = 0.20_f32;
    let mut table = MaterialTable::new();
    let floor_id = table.push(Material {
        albedo: [1.0, 1.0, 1.0],
        ..Material::named("sand")
    });
    let water_id = table.push(Material {
        albedo: [1.0, 1.0, 1.0],
        ..Material::liquid(
            "tinted",
            LiquidOptics {
                absorption_m: sigma_a,
                scattering_m: sigma_s,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &TintedPond { floor_id, water_id },
        &table,
    )
    .with_voxel_size(0.10);
    let gpu = sync_world(&device, &queue, &world);
    assert_eq!(
        gpu.water_tint_bytes(),
        2 * 16,
        "2 x 1 window allocates exactly 16 B/column"
    );

    let mut frame = linear_frame(&device, &queue, 1, 1);
    frame.set_sky(Some(Sky::uniform(1.0)));

    let sample = |x: f32| {
        let camera = Camera {
            position: Vec3::new(x, 32.5, 24.0),
            yaw: 0.0,
            pitch: -FRAC_PI_2,
            vfov: 1.0,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
        let mul = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"))[0];
        (add, mul)
    };

    let (add_w, mul_w) = sample(32.0);
    let (add_l, mul_l) = sample(63.75);
    let (add_r, mul_r) = sample(64.25);
    let (add_e, mul_e) = sample(96.0);

    // Seamlessness right across the x = 64 chunk border.
    for c in 0..3 {
        assert!(
            (add_l[c] - add_r[c]).abs() < 5e-3,
            "chunk border seam in liquid_add[{c}]: left={:.5}, right={:.5}",
            add_l[c],
            add_r[c]
        );
        assert!(
            (mul_l[c] - mul_r[c]).abs() < 5e-3,
            "chunk border seam in liquid_mul[{c}]: left={:.5}, right={:.5}",
            mul_l[c],
            mul_r[c]
        );
    }

    // Clarity alpha interpolates from 255 (west) -> 180 (seam) -> 100 (east), raising
    // clarity_scale = mix(2, 1, a) and strictly darkening red transmission across the pond.
    let f0 = fresnel_exact(1.0, 1.0, 1.333);
    for (x, mul, a_u8) in [
        (32.0_f32, mul_w, 0.5 * (255.0 + 180.0)),
        (96.0_f32, mul_e, 0.5 * (180.0 + 100.0)),
    ] {
        let clarity_scale = 2.0 - (a_u8 / 255.0);
        let want_r = (1.0 - f0) * (-(sigma_a[0] * clarity_scale + sigma_s) * 1.0).exp();
        assert!(
            (mul[0] - want_r).abs() < 2e-3,
            "x={x}: mul_r got {:.5}, want {:.5}",
            mul[0],
            want_r
        );
    }
    assert!(
        mul_w[0] > mul_l[0] && mul_r[0] > mul_e[0],
        "transmission must decrease monotonically as clarity drops"
    );
    // West chunk tint has high red / low blue; east chunk tint has low red / high blue.
    assert!(
        add_w[0] > add_e[0] + 0.01 && add_e[2] > add_w[2] + 0.01,
        "expected west redder and east bluer: west={add_w:?}, east={add_e:?}"
    );
}

/// Plan 0034 Phase 2 & Fix 2: a far-field level-1 lake probes its downward clip-level bed
/// depth and material so a `1 m` shallow far lake matches an identical near-field `1 m` pond
/// within `0.06` linear (preserving the turquoise shallow rim with `B > G > 1.8 * R`), while
/// a deep (`> 16 m`) far lake reflects pure Fresnel sky instead of dry sand.
#[test]
fn far_field_level_one_lake_reflects_sky_instead_of_dry_sand() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sigma_a = [0.45_f32, 0.06, 0.02];
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.75, 0.78, 0.80],
        ..Material::named("sand")
    });
    let water = table.push(Material {
        albedo: [0.08, 0.45, 0.58],
        ..Material::liquid(
            "water",
            LiquidOptics {
                absorption_m: sigma_a,
                scattering_m: 0.04,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });

    // 1. Shallow `1.0 m` lake (`10` voxels = `5` level-1 clip cells of water over sand):
    //    compare near-field pond against level-1 far-field lake at the exact same view angle.
    let near_world = World::generate(
        ChunkExtent::new([0, 0, 0], [4, 2, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 16 {
                sand
            } else if v[2] < 26 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);
    let near_gpu = sync_world(&device, &queue, &near_world);

    let far_world = World::new(&table).with_voxel_size(0.10);
    // Level-1 lake (`cell_edge = 2` -> 128^3 voxels) at `[1, 0, 0]`: sand cells `0..8`
    // (`z < 16`), water cells `8..13` (`z = 16..26`, `1.0 m` deep), air above.
    let mut lake_cells = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        if b[2] < 2 {
            lake_cells.set_brick(
                slot,
                Brick::from_fn(|l| {
                    let cz = b[2] * 8 + l[2];
                    if cz < 8 {
                        sand
                    } else if cz < 13 {
                        water
                    } else {
                        AIR
                    }
                }),
            );
        }
    }
    let lake_clip = Arc::new(ClipChunk::Cells(Box::new(lake_cells)));
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    for cz in -1..=1 {
        for cy in -1..=1 {
            for cx in -1..=1 {
                let at = ClipCoord::new(1, [cx, cy, cz]);
                if [cx, cy, cz] == [1, 0, 0] {
                    far_world.insert_clip(at, Arc::clone(&lake_clip));
                } else {
                    far_world.insert_clip(at, Arc::clone(&air_clip));
                }
            }
        }
    }

    let switch_t = [100.0_f32, 400.0, 800.0, f32::MAX, f32::MAX, 1600.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new([0, 0, 0], [1, 1, 1])));
    cfg.clip_window = 1;
    cfg.clip_records = 8;
    cfg.clip_quads = 4096;
    let mut far_gpu = GpuWorld::with_config(&device, &queue, cfg);
    far_gpu.set_focus(VoxelCoord([32, 32, 32]));
    far_gpu.set_far(1, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    far_gpu.sync(&far_world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let eye_far = Vec3::new(32.0, 64.0, 186.0);
    let target_far = Vec3::new(192.0, 64.0, 26.0);
    let dir = (target_far - eye_far).normalize(); // -45 deg pitch downward
    let pitch = dir.z.asin();

    let mut frame = linear_frame(&device, &queue, 3, 3);
    frame.set_sky(Some(Sky::new(
        Body::sun([0.0, 0.0, 1.0]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.001),
        ..Lighting::default()
    });

    // Near-field `1.0 m` reference at identical pitch under zenith sun + open sky.
    let near_cam = Camera {
        position: Vec3::new(32.0, 64.0, 26.0 + 30.0 * (-pitch).tan()),
        yaw: 0.0,
        pitch,
        vfov: 0.1,
    };
    frame.set_far_field(false, switch_t);
    frame.render(&near_gpu, &near_cam, &LightSettings::at_eye());
    let center = 3 + 1;
    let near_px = read_rgba8(&device, &queue, frame.target());
    let near_lin: [f32; 3] =
        std::array::from_fn(|c| (near_px[center * 4 + c] as f32 / 255.0).powf(2.2));

    // Far-field `1.0 m` level-1 lake at identical pitch across `switch_t[0]`.
    let far_cam = Camera {
        position: eye_far,
        yaw: 0.0,
        pitch,
        vfov: 0.1,
    };
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.render(&far_gpu, &far_cam, &LightSettings::at_eye());

    let rec = read_liquid_rec_px(&device, &queue, &frame, center);
    const LIQ_PRESENT: u32 = 65536;
    const LIQ_FAR_WATER: u32 = 524288;
    assert_eq!(
        rec[3] & (LIQ_PRESENT | LIQ_FAR_WATER),
        LIQ_PRESENT | LIQ_FAR_WATER,
        "expected LIQ_PRESENT | LIQ_FAR_WATER on level-1 lake, got flags {:#x}",
        rec[3]
    );
    let mul = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"))[center];
    assert!(
        mul[0] == 0.0 && mul[1] == 0.0 && mul[2] == 0.0 && mul[3] > switch_t[0],
        "far water folds bed transmission into liquid_add (mul={mul:?})"
    );
    let far_add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[center];
    for c in 0..3 {
        let err = (far_add[c] - near_lin[c]).abs();
        assert!(
            err < 0.06,
            "1 m shallow far vs near mismatch ch {c}: far={:.4}, near={:.4} (err {err:.4} >= 0.06)",
            far_add[c],
            near_lin[c]
        );
    }
    assert!(
        far_add[2] > far_add[1] && far_add[1] > 1.8 * far_add[0],
        "shallow 1 m far lake must stay turquoise (B > G > 1.8*R), got {far_add:?}"
    );

    assert_deep_far_lake_reflects_pure_sky(
        &device, &queue, &mut frame, cfg, switch_t, sigma_a, &air_clip, center,
    );
}

#[allow(
    clippy::too_many_arguments,
    reason = "test helper sharing device, queue, frame and clip setup"
)]
fn assert_deep_far_lake_reflects_pure_sky(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    cfg: GpuWorldConfig,
    switch_t: [f32; 6],
    sigma_a: [f32; 3],
    air_clip: &Arc<ClipChunk>,
    center: usize,
) {
    // 2. Deep (`> 16 m` with no bed in range and `scattering = 0`) far-field lake reflects
    //    pure Fresnel sky without showing dry sand.
    frame.set_sky(Some(Sky::uniform(1.0)));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let mut deep_table = MaterialTable::new();
    let deep_water = deep_table.push(Material::liquid(
        "deep_water",
        LiquidOptics {
            absorption_m: sigma_a,
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    ));
    let deep_world = World::new(&deep_table).with_voxel_size(0.10);
    // Water occupies cells `0..56` (`11.2 m` in chunk 0 + `12.8 m` uniform water in chunk z=-1
    // = `24 m` > `16 m` probe cap).
    let mut top_cells = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        if b[2] < 7 {
            top_cells.set_brick(slot, Brick::Uniform(deep_water));
        }
    }
    let top_clip = Arc::new(ClipChunk::Cells(Box::new(top_cells)));
    let under_clip = Arc::new(ClipChunk::Uniform(deep_water));
    for cz in -1..=1 {
        for cy in -1..=1 {
            for cx in -1..=1 {
                let at = ClipCoord::new(1, [cx, cy, cz]);
                if [cx, cy, cz] == [1, 0, 0] {
                    deep_world.insert_clip(at, Arc::clone(&top_clip));
                } else if [cx, cy, cz] == [1, 0, -1] {
                    deep_world.insert_clip(at, Arc::clone(&under_clip));
                } else {
                    deep_world.insert_clip(at, Arc::clone(air_clip));
                }
            }
        }
    }
    let mut deep_gpu = GpuWorld::with_config(device, queue, cfg);
    deep_gpu.set_focus(VoxelCoord([32, 32, 32]));
    deep_gpu.set_far(1, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    deep_gpu.sync(&deep_world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let deep_eye = Vec3::new(32.0, 64.0, 142.0);
    let deep_target = Vec3::new(192.0, 64.0, 112.0);
    let deep_dir = (deep_target - deep_eye).normalize();
    let deep_cam = Camera {
        position: deep_eye,
        yaw: 0.0,
        pitch: deep_dir.z.asin(),
        vfov: 0.1,
    };
    frame.render(&deep_gpu, &deep_cam, &LightSettings::at_eye());
    let deep_add = read_rgba16f(device, queue, liquid_add(frame).expect("liquid_add"))[center];
    let want_f = fresnel_exact(-deep_dir.z, 1.0, 1.333);
    for (c, &got) in deep_add[..3].iter().enumerate() {
        let err = (got - want_f).abs();
        assert!(
            err < 5e-3,
            "deep far lake ch {c}: liquid_add got {got:.5}, want Fresnel sky {want_f:.5} (err {err:.5})",
        );
    }
}

/// Plan 0034 Phase 3: `CoarseTrace` and `FullTrace` reflect an off-screen emissive wall behind
/// the camera within `1e-3` of `F * E` while `Sky` and `Off` read `0`.
#[test]
fn trace_reflects_off_screen_emissive_wall_within_1e_3_while_sky_reads_zero() {
    let Some((device, queue)) = device() else {
        return;
    };
    let emission = [0.8_f32, 0.5, 0.3];
    let mut table = MaterialTable::new();
    let floor_id = table.push(Material {
        albedo: [0.0; 3],
        ..Material::named("black_floor")
    });
    let water_id = table.push(Material::liquid(
        "mirror_pond",
        LiquidOptics {
            absorption_m: [0.0; 3],
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    ));
    let wall_id = table.push(Material {
        albedo: [0.0; 3],
        emission,
        ..Material::named("emissive_wall")
    });
    // Pond at z = 10..20; an off-screen emissive wall behind/above the camera at z = 32..36
    // (camera at z = 24 pitching -45 deg with vfov = 0.5 sees only z <= 24 on primary rays,
    // while the 45-deg reflected ray hits z = 32 cleanly).
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 10 {
                floor_id
            } else if v[2] < 20 {
                water_id
            } else if (32..36).contains(&v[2]) {
                wall_id
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);
    let gpu = sync_world(&device, &queue, &world);

    let mut frame = linear_frame(&device, &queue, 1, 1);
    let camera = Camera {
        position: Vec3::new(20.0, 32.5, 24.0),
        yaw: 0.0,
        pitch: -45.0_f32.to_radians(),
        vfov: 0.5,
    };
    let f45 = fresnel_exact(45.0_f32.to_radians().cos(), 1.0, 1.333);

    for mode in [WaterReflection::CoarseTrace, WaterReflection::FullTrace] {
        frame.set_water_reflection(mode);
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
        for c in 0..3 {
            let want = f45 * emission[c];
            let err = (add[c] - want).abs();
            assert!(
                err < 1e-3,
                "{mode:?} ch {c}: got {:.6}, want F*E={want:.6} (err {err:.6})",
                add[c]
            );
        }
    }

    frame.set_water_reflection(WaterReflection::Sky);
    frame.render(&gpu, &camera, &LightSettings::at_eye());
    let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
    for (c, &v) in add[..3].iter().enumerate() {
        assert!(
            v.abs() < 1e-5,
            "Sky ch {c}: expected 0 without sky, got {v:.6}",
        );
    }
}

/// Plan 0034 Phase 3 & Fix 1: a submerged camera sees Fresnel-blended sky + internal
/// reflection inside the `48.6`-deg critical angle (Snell's window) and deterministic,
/// noise-free total internal reflection beyond it (shaded in `liquid.wgsl` with `hit_pos`
/// left as a miss so moving waves never trigger 1-spp temporal rejection stipples).
#[test]
fn submerged_camera_sees_snells_window_and_total_internal_reflection() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sigma_a = [0.45_f32, 0.06, 0.02];
    let floor_em = [0.0_f32, 0.4, 0.0];
    let floor = Material {
        albedo: [0.0; 3],
        emission: floor_em,
        ..Material::named("green_floor")
    };
    let water = Material::liquid(
        "deep_pond",
        LiquidOptics {
            absorption_m: sigma_a,
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    );
    let world = pond_world(
        ChunkExtent::new([0, 0, 0], [4, 1, 1]),
        8,
        24,
        floor,
        water,
        0.10,
    );
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = linear_frame(&device, &queue, 1, 1);
    frame.set_sky(Some(Sky::uniform(1.0)));

    const LIQ_PRESENT: u32 = 65536;
    const LIQ_SUBMERGED: u32 = 131072;
    const LIQ_TIR: u32 = 262144;
    const LIQ_FLOOR_FOUND: u32 = 1048576;

    // Inside Snell's window (< 48.6 deg from zenith): 0 deg and 30 deg from zenith.
    // Smooth Fresnel blend of refracted sky `(1 - F) * tr_eye * sky` + deterministic
    // internal floor reflection `F * tr_total * floor_em`.
    for zenith_deg in [0.0_f32, 30.0] {
        let pitch = (90.0 - zenith_deg).to_radians();
        let camera = Camera {
            position: Vec3::new(32.5, 32.5, 16.0),
            yaw: 0.0,
            pitch,
            vfov: 0.5,
        };
        frame.render(&gpu, &camera, &LightSettings::at_eye());
        let rec = read_liquid_rec_px(&device, &queue, &frame, 0);
        assert_eq!(
            rec[3] & (LIQ_PRESENT | LIQ_SUBMERGED | LIQ_TIR),
            LIQ_PRESENT | LIQ_SUBMERGED,
            "zenith {zenith_deg} deg must be inside Snell's window (flags {:#x})",
            rec[3]
        );
        let cos_i = zenith_deg.to_radians().cos();
        let f_int = fresnel_exact(cos_i, 1.333, 1.0);
        let l_eye_m = 0.8 / cos_i;
        let l_tot_m = (0.8 + 1.6) / cos_i;
        let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
        for c in 0..3 {
            let want = (1.0 - f_int) * (-sigma_a[c] * l_eye_m).exp()
                + f_int * floor_em[c] * (-sigma_a[c] * l_tot_m).exp();
            let err = (add[c] - want).abs();
            assert!(
                err < 2e-3,
                "Snell window zenith {zenith_deg} deg ch {c}: got {:.5}, want {want:.5} (err {err:.5})",
                add[c]
            );
        }
    }

    // Beyond the 48.6-deg critical angle (60 deg from zenith -> pitch +30 deg): total internal
    // reflection leaves `hit_pos` as a miss (`LIQ_FLOOR_FOUND == 0`, `mul == 0`) and shades
    // the reflected green floor deterministically in `liquid_add`.
    let zenith_deg = 60.0_f32;
    let camera = Camera {
        position: Vec3::new(32.5, 32.5, 16.0),
        yaw: 0.0,
        pitch: (90.0 - zenith_deg).to_radians(),
        vfov: 0.5,
    };
    frame.render(&gpu, &camera, &LightSettings::at_eye());
    let rec = read_liquid_rec_px(&device, &queue, &frame, 0);
    assert_eq!(
        rec[3] & (LIQ_PRESENT | LIQ_SUBMERGED | LIQ_TIR | LIQ_FLOOR_FOUND),
        LIQ_PRESENT | LIQ_SUBMERGED | LIQ_TIR,
        "zenith 60 deg must undergo deterministic TIR with hit_pos miss (flags {:#x})",
        rec[3]
    );
    let mul = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"))[0];
    for (c, &v) in mul[..3].iter().enumerate() {
        assert!(
            v.abs() < 1e-5,
            "deterministic TIR ch {c}: expected mul == 0, got {v:.6}",
        );
    }
    let cos_i = zenith_deg.to_radians().cos();
    let total_l_m = (0.8 + 1.6) / cos_i; // 4.8 m underwater eye -> surface -> floor
    let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[0];
    for c in 0..3 {
        let want = floor_em[c] * (-sigma_a[c] * total_l_m).exp();
        let err = (add[c] - want).abs();
        assert!(
            err < 2e-3,
            "TIR ch {c}: add got {:.5}, want floor_em*exp(-sigma_a*L)={want:.5} (err {err:.5})",
            add[c]
        );
    }
    let px = read_rgba8(&device, &queue, frame.target());
    let want_g = (floor_em[1] * (-sigma_a[1] * total_l_m).exp()).powf(1.0 / 2.2) * 255.0;
    assert!(
        px[0] == 0 && px[2] == 0 && (px[1] as f32 - want_g).abs() <= 2.0,
        "TIR final pixel must show green reflected floor (~[0, {want_g:.1}, 0]), got {:?}",
        &px[..3]
    );

    assert_moving_wave_tir_is_deterministic(&device, &queue, &mut frame, sigma_a);
}

fn assert_moving_wave_tir_is_deterministic(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wave_frame: &mut Frame,
    sigma_a: [f32; 3],
) {
    // Moving-wave TIR determinism check (Plan 0034 Fix 1): under stochastic sky rays + waves,
    // TIR pixels stay 100% deterministic with zero frame-to-frame 1-spp noise across RNG seeds.
    let wave_world = pond_world(
        ChunkExtent::new([0, 0, 0], [4, 2, 1]),
        8,
        24,
        Material {
            albedo: [0.65, 0.55, 0.42],
            ..Material::named("lit_sand")
        },
        Material {
            albedo: [0.08, 0.40, 0.48],
            ..Material::liquid(
                "wave_pond",
                LiquidOptics {
                    absorption_m: sigma_a,
                    scattering_m: 0.04,
                    ior: 1.333,
                    wave_scale: 1.0,
                },
            )
        },
        0.10,
    );
    let wave_gpu = sync_world(device, queue, &wave_world);
    wave_frame.resize(16, 16);
    wave_frame.set_lighting(Lighting {
        lamp: false,
        filter: true,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.05),
        ..Lighting::default()
    });
    wave_frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks::default());
    wave_frame.set_sky(Some(Sky::new(
        Body::sun([0.4, 0.3, 0.86]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    wave_frame.set_liquid(&LiquidParams::wind_waves(1.25, [0.866, 0.5], 3.5));
    let tir_cam = Camera {
        position: Vec3::new(32.5, 64.0, 16.0),
        yaw: 0.0,
        pitch: 24.0_f32.to_radians(), // 66 deg from zenith -> all pixels inside TIR
        vfov: 0.25,
    };
    wave_frame.render(&wave_gpu, &tir_cam, &LightSettings::at_eye());
    let f1 = read_rgba8(device, queue, wave_frame.target());
    wave_frame.render(&wave_gpu, &tir_cam, &LightSettings::at_eye());
    let f2 = read_rgba8(device, queue, wave_frame.target());
    let max_diff = f1
        .iter()
        .zip(&f2)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert_eq!(
        max_diff, 0,
        "deterministic TIR with moving waves & sky_rays=4 must have 0 frame-to-frame noise, got max_diff={max_diff}"
    );
    let mean_lum = f1
        .chunks_exact(4)
        .map(|p| f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2]))
        .sum::<f32>()
        / (16.0 * 16.0 * 3.0);
    assert!(
        mean_lum > 1.0,
        "TIR over lit underwater sand must carry positive reflected energy, got mean={mean_lum:.2}"
    );
}

/// Plan 0034 Phase 3: a shadow ray through `1 m` of water dims an underwater floor by
/// `exp(-sigma_a * L_m)` within `1 %` for both sun key light and point lights, while
/// `bake::Store` stays byte-unchanged.
#[test]
fn under_liquid_shadow_ray_dims_floor_within_one_percent_and_keeps_bake_store_unchanged() {
    let Some((device, queue)) = device() else {
        return;
    };
    let sigma_a = [0.45_f32, 0.06, 0.02];
    let floor = Material {
        albedo: [1.0; 3],
        ..Material::named("white_floor")
    };
    let clear_water = Material::liquid(
        "clear_water",
        LiquidOptics {
            absorption_m: [0.0; 3],
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    );
    let absorbing_water = Material::liquid(
        "absorbing_water",
        LiquidOptics {
            absorption_m: sigma_a,
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    );

    let wet_clear = pond_world(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        10,
        20,
        floor.clone(),
        clear_water,
        0.10,
    );
    let wet_absorb = pond_world(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        10,
        20,
        floor,
        absorbing_water,
        0.10,
    );
    let mut gpu_clear = sync_world(&device, &queue, &wet_clear);
    let mut gpu_absorb = sync_world(&device, &queue, &wet_absorb);

    let camera = Camera {
        position: Vec3::new(32.5, 32.5, 25.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 0.5,
    };

    let assert_ratio = |label: &str, base: [f32; 4], wet: [f32; 4]| {
        for c in 0..3 {
            assert!(base[c] > 0.1, "{label} reference must be bright: {base:?}");
            let ratio = wet[c] / base[c];
            let want = (-sigma_a[c]).exp();
            let rel_err = (ratio - want).abs() / want;
            assert!(
                rel_err < 0.01,
                "{label} ch {c}: ratio={ratio:.5}, want {want:.5} (rel err {rel_err:.4} >= 1%)"
            );
        }
    };

    // 1. Direct sun key light (`sky_light.wgsl`): 1 m straight-down water path dims floor by
    //    `exp(-sigma_a * 1.0)` within 1 %.
    let mut frame = linear_frame(&device, &queue, 1, 1);
    let base_lighting = |exposure| Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(exposure),
        ..Lighting::default()
    };
    frame.set_lighting(base_lighting(0.05));
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(Sky::new(
        Body::sun([0.0, 0.0, 1.0]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    // Compare untinted sun irradiance (dry floor in `direct_accum`) vs tinted underwater floor
    // in `direct`: `direct` receives `key_light_at * exp(-sigma_a * 1.0) * ex`.
    let dry_world = pond_world(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        10,
        10,
        Material {
            albedo: [1.0; 3],
            ..Material::named("white_floor")
        },
        Material::named("unused"),
        0.10,
    );
    let gpu_dry = sync_world(&device, &queue, &dry_world);
    frame.render(&gpu_dry, &camera, &LightSettings::at_eye());
    let dry_key = read_rgba16f(
        &device,
        &queue,
        svet_render::debug::direct_accumulated(&frame),
    )[0];
    frame.render(&gpu_absorb, &camera, &LightSettings::at_eye());
    let wet_key = read_rgba16f(&device, &queue, direct(&frame))[0];
    assert_ratio("sun shadow", dry_key, wet_key);

    // 2. Point light (`light.wgsl`): 1 m straight-down water path dims floor within 1 %.
    frame.set_sky(None);
    frame.set_lighting(base_lighting(1.0));
    frame.set_lights(&[Light::point([32.5, 32.5, 30.0], 400.0)]);
    frame.render(&gpu_clear, &camera, &LightSettings::at_eye());
    let clear_pt = read_rgba16f(&device, &queue, direct(&frame))[0];
    frame.render(&gpu_absorb, &camera, &LightSettings::at_eye());
    let absorb_pt = read_rgba16f(&device, &queue, direct(&frame))[0];
    assert_ratio("point-light shadow", clear_pt, absorb_pt);

    // 3. `bake::Store` stays byte-unchanged between clear and absorbing water.
    let sky = Sky::new(Body::sun([0.0, 0.0, 1.0]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_lights(&[]);
    frame.set_sky(Some(sky));
    let bake_cfg = BakeSettings {
        brick_samples: 8,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(
            &mut gpu_clear,
            &wet_clear,
            wet_clear.extent(),
            &bake_cfg,
            &mut |_| {},
        )
        .expect("bake clear");
    let pool_clear = read_store_pool(&frame);
    frame
        .light_mut()
        .bake_until(
            &mut gpu_absorb,
            &wet_absorb,
            wet_absorb.extent(),
            &bake_cfg,
            &mut |_| {},
        )
        .expect("bake absorb");
    let pool_absorb = read_store_pool(&frame);
    assert_eq!(
        pool_clear, pool_absorb,
        "bake::Store must stay byte-unchanged under absorbing liquid"
    );
}

/// Plan 0034 Phase 3: under FSR 2 (`scale = 2`), a still camera over frozen waves records
/// `0` surface motion, positive liquid reactive mask, and frame-to-frame delta `<= 1.5x` dry
/// shore.
#[test]
fn fsr2_still_camera_over_frozen_waves_keeps_zero_motion_and_bounded_delta() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let shore_id = table.push(Material {
        albedo: [0.55, 0.50, 0.42],
        ..Material::named("shore_sand")
    });
    let water_id = table.push(Material {
        albedo: [0.10, 0.45, 0.50],
        ..Material::liquid(
            "lake",
            LiquidOptics {
                absorption_m: [0.45, 0.06, 0.02],
                scattering_m: 0.08,
                ior: 1.333,
                wave_scale: 1.0,
            },
        )
    });
    // Left half (`y < 32`) is dry shore at z = 20; right half (`y >= 32`) is a 1 m pond with
    // water surface at z = 20 so both halves sit at the exact same distance from the camera.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[1] < 32 {
                if v[2] < 20 { shore_id } else { AIR }
            } else if v[2] < 10 {
                shore_id
            } else if v[2] < 20 {
                water_id
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);
    let gpu = sync_world(&device, &queue, &world);

    let out_size = [64, 64];
    let int_size = RenderScale::Two.internal(out_size);
    let mut frame = Frame::with_sizes(&device, &queue, int_size, out_size);
    let mut settings = RenderSettings::profile(Profile::Floor);
    settings.upscaler = UpscalerChoice::Fsr2;
    settings.scale = RenderScale::Two;
    settings.lighting.lamp = false;
    settings.lighting.exposure = Exposure::Manual(0.05);
    settings.aerial = false;
    frame.apply_settings(&settings);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(Sky::new(
        Body::sun([0.5, 0.3, 0.81]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.set_liquid(&LiquidParams::wind_waves(1.5, [0.866, 0.5], 3.5));

    let camera = Camera {
        position: Vec3::new(10.0, 32.0, 34.0),
        yaw: 0.0,
        pitch: -35.0_f32.to_radians(),
        vfov: 1.0,
    };
    let light = LightSettings::at_eye();

    let mut prev: Option<Vec<u8>> = None;
    let mut shore_sum = 0.0_f64;
    let mut water_sum = 0.0_f64;
    let mut shore_n = 0u64;
    let mut water_n = 0u64;

    for f in 0..16 {
        frame.render_once(&gpu, &camera, &light);
        let cur = frame.read_rgba8();
        if f >= 10
            && let Some(p) = &prev
        {
            // Stay clear of the center shoreline seam (`x in 26..38`) so shore and water
            // regions are measured cleanly.
            for y in 16..48usize {
                for x in 8..24usize {
                    let i = (y * 64 + x) * 4;
                    shore_sum += ((cur[i] as f64 - p[i] as f64).abs()
                        + (cur[i + 1] as f64 - p[i + 1] as f64).abs()
                        + (cur[i + 2] as f64 - p[i + 2] as f64).abs())
                        / 3.0;
                    shore_n += 1;
                }
                for x in 40..56usize {
                    let i = (y * 64 + x) * 4;
                    water_sum += ((cur[i] as f64 - p[i] as f64).abs()
                        + (cur[i + 1] as f64 - p[i + 1] as f64).abs()
                        + (cur[i + 2] as f64 - p[i + 2] as f64).abs())
                        / 3.0;
                    water_n += 1;
                }
            }
        }
        prev = Some(cur);
    }

    // Check surface motion == 0 and positive reactive mask on the water half (camera looks along
    // +x with +y to the left, so `x < width/2` is `y > 32` water and `x > width/2` is `y < 32`
    // shore — verify directly via `liquid_rec`).
    let fsr = frame.fsr2().expect("FSR 2 active");
    let mv = read_f32_texels(&device, &queue, fsr.motion());
    let react = read_rgba8(&device, &queue, fsr.reactive());
    let [iw, ih] = int_size;
    let mut water_px = 0usize;
    let mut max_water_mv = 0.0_f32;
    let mut min_water_react = 255u8;
    for y in 0..ih as usize {
        for x in 0..iw as usize {
            let idx = y * iw as usize + x;
            let lrec = read_liquid_rec_px(&device, &queue, &frame, idx);
            if (lrec[3] & 65536) != 0 {
                water_px += 1;
                max_water_mv = max_water_mv
                    .max(mv[idx * 2].abs())
                    .max(mv[idx * 2 + 1].abs());
                min_water_react = min_water_react.min(react[idx * 4]);
            }
        }
    }
    assert!(
        water_px > 64,
        "expected water pixels in frame, got {water_px}"
    );
    assert!(
        max_water_mv < 1e-6,
        "still camera over frozen waves must have 0 surface motion, got max {max_water_mv}"
    );
    assert!(
        min_water_react > 0,
        "liquid pixels must carry positive FSR 2 reactive mask"
    );

    // Note: camera looks along +x, so +y (water) is on the LEFT (`x in 8..24`) and -y (shore)
    // is on the RIGHT (`x in 40..56`).
    let left_water_delta = shore_sum / shore_n as f64;
    let right_shore_delta = water_sum / water_n as f64;
    println!(
        "fsr2 frozen waves: water_delta={left_water_delta:.4} / 255, shore_delta={right_shore_delta:.4} / 255, water_px={water_px}, max_mv={max_water_mv:.6}, min_react={min_water_react}"
    );
    assert!(
        left_water_delta <= (1.5 * right_shore_delta).max(1.0),
        "still camera over frozen waves delta ({left_water_delta:.4}) exceeded 1.5x dry shore ({right_shore_delta:.4})"
    );
    assert_submerged_fsr2_reactive_weight(
        &device,
        &queue,
        &gpu,
        &mut frame,
        int_size,
        &light,
        min_water_react,
    );
}

fn assert_submerged_fsr2_reactive_weight(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    int_size: [u32; 2],
    light: &LightSettings,
    above_water_react: u8,
) {
    // Phase 5 polish: when submerged looking up at the undulating ceiling (`lrec.submerged &&
    // lrec.t_s > 0.0`), FSR 2 uses `SUBMERGED_LIQUID_REACTIVE = 0.85` (vs `0.25` above water)
    // so moving Snell/TIR refractions do not trail ghost frames.
    let sub_cam = Camera {
        position: Vec3::new(10.0, 48.0, 15.0),
        yaw: 0.0,
        pitch: 45.0_f32.to_radians(),
        vfov: 1.0,
    };
    frame.render_once(gpu, &sub_cam, light);
    let sub_react = read_rgba8(device, queue, frame.fsr2().expect("FSR 2").reactive());
    let [iw, ih] = int_size;
    let mut sub_px = 0usize;
    let mut min_sub_react = 255u8;
    for y in 0..ih as usize {
        for x in 0..iw as usize {
            let idx = y * iw as usize + x;
            let lrec = read_liquid_rec_px(device, queue, frame, idx);
            let present = (lrec[3] & 65536) != 0;
            let submerged = (lrec[3] & 131072) != 0;
            let t_s = f32::from_bits(lrec[0]);
            if present && submerged && t_s > 0.0 {
                sub_px += 1;
                min_sub_react = min_sub_react.min(sub_react[idx * 4]);
            }
        }
    }
    assert!(
        sub_px > 64,
        "expected submerged ceiling pixels, got {sub_px}"
    );
    assert!(
        min_sub_react >= 200 && min_sub_react > above_water_react,
        "submerged ceiling reactive ({min_sub_react}) must be >= 200 and exceed above-water ({above_water_react})"
    );
}

fn deep_nadir_lake_world(near_extent: ChunkExtent) -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.18, 0.19, 0.21],
        ..Material::named("rock")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.35, 0.65],
        ..Material::liquid(
            "glacial_water",
            LiquidOptics {
                absorption_m: [0.42, 0.14, 0.08],
                scattering_m: 0.06,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });

    // Lake surface at z = 200, deep lakebed at z = 0 (20 m deep). Near window covers
    // z = 128..320 (chunks z in 2..5), so nadir refracted rays exit the near window at z = 128
    // before reaching the lakebed at z = 0 (`lrec.floor_found == false`).
    let world = World::generate(
        near_extent,
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 0 {
                rock
            } else if v[2] < 200 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);

    // Level-1 clip chunks (`cell_edge = 2`, 128^3 voxels per clip chunk):
    // cz = -1 -> z = -128..0 (uniform rock), cz = 0 -> z = 0..128 (uniform water),
    // cz =  1 -> z = 128..256 (water for local cell z < 36 -> z < 200, air above),
    // cz =  2 -> z = 256..384 (uniform air).
    let mut top_cells = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        let cz0 = b[2] * 8;
        if cz0 + 8 <= 36 {
            top_cells.set_brick(slot, Brick::Uniform(water));
        } else if cz0 < 36 {
            top_cells.set_brick(
                slot,
                Brick::from_fn(|l| if cz0 + l[2] < 36 { water } else { AIR }),
            );
        }
    }
    let rock_clip = Arc::new(ClipChunk::Uniform(rock));
    let water_clip = Arc::new(ClipChunk::Uniform(water));
    let top_clip = Arc::new(ClipChunk::Cells(Box::new(top_cells)));
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    for cz in -1..=2 {
        for cy in -3..=2 {
            for cx in -3..=2 {
                let c = match cz {
                    -1 => Arc::clone(&rock_clip),
                    0 => Arc::clone(&water_clip),
                    1 => Arc::clone(&top_clip),
                    _ => Arc::clone(&air_clip),
                };
                world.insert_clip(ClipCoord::new(1, [cx, cy, cz]), c);
            }
        }
    }
    world
}

/// Plan 0166 Phase 3: looking straight down from high altitude onto a deep (`20 m`) lake whose
/// lakebed lies below the near `GpuWorld` window (`!lrec.floor_found`) must fall back to
/// `liquid_far_bed_probe` with depth-attenuated irradiance and `mul_rgb = 0`, producing zero
/// bright-sky / cobalt-blue circle seam across `switch_t[0]`.
#[test]
fn deep_lake_nadir_view_has_no_sky_seam_across_switch_t0() {
    let Some((device, queue)) = device() else {
        return;
    };
    let near_extent = ChunkExtent::new([-3, -3, 2], [3, 3, 5]);
    let world = deep_nadir_lake_world(near_extent);

    let switch_t = [130.0_f32, 512.0, 1024.0, f32::MAX, f32::MAX, 2048.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 6;
    cfg.clip_records = 256;
    cfg.clip_quads = 32_768;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 200]));
    gpu.set_far(1, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (32u32, 32u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    // Low sun (~25 deg elevation) so specular sun disc glint lies outside the nadir cone while
    // direct key light still illuminates the water surface and tests shadow/attenuation parity.
    frame.set_sky(Some(Sky::new(
        Body::sun([0.9, 0.0, 0.436]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.002),
        ..Lighting::default()
    });
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    // Camera inside near window (z = 300, 100 voxels above lake) looking straight down
    // (`pitch = -89.9 deg`, `vfov = 95 deg`): center distance is 100 < switch_t[0] - 16 = 114
    // (near water, !floor_found because bed at z = 0 lies below near window_min.z = 128), while
    // outer ring distance is ~140..175 > switch_t[0] (far water).
    let cam = Camera {
        position: Vec3::new(0.5, 0.5, 300.0),
        yaw: 0.0,
        pitch: -89.9_f32.to_radians(),
        vfov: 95.0_f32.to_radians(),
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());

    const LIQ_PRESENT: u32 = 65536;
    const LIQ_FAR_WATER: u32 = 524288;
    const LIQ_FLOOR_FOUND: u32 = 1048576;

    let mul_buf = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));
    let add_buf = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    let rgba = read_rgba8(&device, &queue, frame.target());

    let center_idx = (h / 2 * w + w / 2) as usize;
    let center_rec = read_liquid_rec_px(&device, &queue, &frame, center_idx);
    assert_ne!(
        center_rec[3] & LIQ_PRESENT,
        0,
        "center pixel must hit near lake water"
    );
    assert_eq!(
        center_rec[3] & LIQ_FAR_WATER,
        0,
        "center pixel must lie inside switch_t[0] (near water)"
    );
    assert_eq!(
        center_rec[3] & LIQ_FLOOR_FOUND,
        0,
        "center pixel refracted ray must exit near window before reaching deep lakebed"
    );
    let cmul = mul_buf[center_idx];
    assert!(
        cmul[0] == 0.0 && cmul[1] == 0.0 && cmul[2] == 0.0,
        "deep near water with !floor_found must zero liquid_mul rgb (got {cmul:?})"
    );

    // Compare near-deep pixels (`!far_water && !floor_found`) against far-water pixels
    // (`far_water`) right outside `switch_t[0]`: zero bright cobalt-blue circle seam.
    let (mut near_sum, mut near_n) = ([0.0f64; 3], 0usize);
    let (mut far_sum, mut far_n) = ([0.0f64; 3], 0usize);
    for (idx, &add) in add_buf.iter().enumerate().take((w * h) as usize) {
        let rec = read_liquid_rec_px(&device, &queue, &frame, idx);
        if (rec[3] & LIQ_PRESENT) == 0 {
            continue;
        }
        if (rec[3] & LIQ_FAR_WATER) == 0 {
            for c in 0..3 {
                near_sum[c] += f64::from(add[c]);
            }
            near_n += 1;
        } else {
            for c in 0..3 {
                far_sum[c] += f64::from(add[c]);
            }
            far_n += 1;
        }
    }
    assert!(
        near_n > 64 && far_n > 64,
        "expected both near-circle ({near_n}) and outer far-water ({far_n}) pixels"
    );
    let near_mean = near_sum.map(|s| s / near_n as f64);
    let far_mean = far_sum.map(|s| s / far_n as f64);
    let center_px = &rgba[center_idx * 4..center_idx * 4 + 3];
    let corner_px = &rgba[0..3];
    println!(
        "nadir deep lake: near_n={near_n} mean={near_mean:.4?} center_rgb={center_px:?}, \
         far_n={far_n} mean={far_mean:.4?} corner_rgb={corner_px:?}"
    );
    for c in 0..3 {
        let diff = (near_mean[c] - far_mean[c]).abs();
        assert!(
            diff < 0.02,
            "channel {c} seam across switch_t[0]: near={:.4}, far={:.4} (diff={diff:.4})",
            near_mean[c],
            far_mean[c]
        );
    }
}
