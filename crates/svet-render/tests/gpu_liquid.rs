//! Optical liquid surfaces (ADR-0029, Plan 0034 Phase 1): exact dielectric Fresnel reflection,
//! Snell refraction invariance across voxel sizes, metric Beer-Lambert depth absorption and
//! lazy dry-world target allocation.

mod support;

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use support::device;
use svet_render::debug::{
    hit_positions, liquid_add, liquid_mul, liquid_rec, read_buffer, read_rgba8, read_rgba16f,
    read_rgba32f,
};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, LiquidParams, MirrorWindow, Wave,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    sky::Sky,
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
    // wave is unattenuated and matches exact analytic Gerstner normal at every phase.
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
        let theta = k * (x_vox * voxel_size);
        let nx = -k * amp * theta.cos();
        let nz = 1.0 - 0.5 * k * amp * theta.sin();
        let len = (nx * nx + nz * nz).sqrt();
        let want = [nx / len, 0.0, nz / len];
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

/// Plan 0034 Phase 2: a far-field level-1 lake meshes its `+z` water surface and reflects the
/// sky via `LIQ_FAR_WATER` instead of showing dry sand.
#[test]
fn far_field_level_one_lake_reflects_sky_instead_of_dry_sand() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.85, 0.65, 0.30],
        ..Material::named("sand")
    });
    let water = table.push(Material::liquid(
        "water",
        LiquidOptics {
            absorption_m: [0.45, 0.06, 0.02],
            scattering_m: 0.0,
            ior: 1.333,
            wave_scale: 0.0,
        },
    ));
    let world = World::new(&table).with_voxel_size(0.10);

    // Populate the level-1 window `[-1..=1]^3` with uniform air and place a level-1 lake
    // (`cell_edge = 2` -> 128^3 voxels) at `[1, 0, 0]`: sand cells `0..8` (z < 16), water
    // cells `8..12` (z = 16..24, top plane z = 24.0), air above.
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
                    } else if cz < 12 {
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
                    world.insert_clip(at, Arc::clone(&lake_clip));
                } else {
                    world.insert_clip(at, Arc::clone(&air_clip));
                }
            }
        }
    }

    let switch_t = [100.0_f32, 400.0, 800.0, 1600.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new([0, 0, 0], [1, 1, 1])));
    cfg.clip_window = 1;
    cfg.clip_records = 8;
    cfg.clip_quads = 4096;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([32, 32, 32]));
    gpu.set_far(1, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let mut frame = linear_frame(&device, &queue, 3, 3);
    frame.set_far_field(true, switch_t);
    frame.set_sky(Some(Sky::uniform(1.0)));

    // Aim across `switch_t[0] = 100` onto the level-1 lake surface at `(192, 64, 24)`.
    let eye = Vec3::new(32.0, 64.0, 54.0);
    let target = Vec3::new(192.0, 64.0, 24.0);
    let dir = (target - eye).normalize();
    let camera = Camera {
        position: eye,
        yaw: 0.0,
        pitch: dir.z.asin(),
        vfov: 0.1,
    };
    frame.render(&gpu, &camera, &LightSettings::at_eye());

    let center = 3 + 1;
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
        "far water must suppress dry-sand floor transmission (mul={mul:?})"
    );
    let add = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"))[center];
    let want_f = fresnel_exact(-dir.z, 1.0, 1.333);
    for (c, &got) in add[..3].iter().enumerate() {
        let err = (got - want_f).abs();
        assert!(
            err < 5e-3,
            "far lake ch {c}: liquid_add got {got:.5}, want Fresnel sky {want_f:.5} (err {err:.5})",
        );
    }
    let px = read_rgba8(&device, &queue, frame.target());
    let off = center * 4;
    let [r, g, b] = [px[off], px[off + 1], px[off + 2]];
    let want_srgb = want_f.powf(1.0 / 2.2) * 255.0;
    assert!(
        (r as f32 - want_srgb).abs() <= 2.0
            && (g as f32 - want_srgb).abs() <= 2.0
            && (b as f32 - want_srgb).abs() <= 2.0,
        "expected neutral sky reflection (~{want_srgb:.1}), got [{r}, {g}, {b}] (not dry sand)"
    );
}
