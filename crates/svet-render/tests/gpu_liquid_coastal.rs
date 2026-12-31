//! Coastal liquid look tests for Plan 0207 / ADR-0146:
//! - Phase 1: grazing-foreshortened Nyquist wave filter, 2D finite-crest swell envelope,
//!   `cloud_bsm` open-water in-scatter & sun glint shadowing, and `-90 deg` nadir `switch_t[0]`
//!   bed continuity across `far_turns`.
//! - Phase 2: `water_foam` storm whitecaps, sea-stack wraparound surf foam and gentle-slope
//!   beach swash (`0` vertical-wall climb).
//! - Phase 3: `water_caustics` wave-Jacobian seabed caustics, submerged wave-slope sun shafts,
//!   and Snell's-window virtual-depth FSR 2 motion vectors.

#[path = "gpu_liquid_coastal/caustics.rs"]
mod caustics;
mod support;

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2};
use std::sync::Arc;

use support::device;
use svet_render::debug::{
    cloud_bsm, hit_positions, hit_records, liquid_add, liquid_rec, read_buffer, read_rgba8,
    read_rgba16f, read_rgba16u, read_rgba32f, set_far_seam,
};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, Frame, GpuWorld, GpuWorldConfig, LightSettings, LiquidParams,
    MirrorWindow, Wave,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection},
    sky::{Body, Sky},
    wgpu,
};
use svet_world::layout::{Brick, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::*;

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::with_config(
        device,
        queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn linear_frame(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32) -> Frame {
    let mut f = Frame::new(device, queue, w, h);
    let mut s = f.settings();
    s.upscaler = UpscalerChoice::Off;
    s.scale = RenderScale::One;
    s.bloom_levels = 0;
    s.aerial = false;
    s.lighting = Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    };
    f.apply_settings(&s);
    f
}

fn read_all_liquid_recs(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    count: usize,
) -> Vec<[u32; 4]> {
    let buf = liquid_rec(frame).expect("liquid_rec");
    let bytes = read_buffer(device, queue, buf, 0, (count as u64) * 16);
    bytes
        .chunks_exact(16)
        .map(|c| {
            [
                u32::from_le_bytes(c[0..4].try_into().unwrap()),
                u32::from_le_bytes(c[4..8].try_into().unwrap()),
                u32::from_le_bytes(c[8..12].try_into().unwrap()),
                u32::from_le_bytes(c[12..16].try_into().unwrap()),
            ]
        })
        .collect()
}

fn decode_octa16_u32(packed: u32) -> [f32; 3] {
    let ex = (packed & 0xFFFF) as i16 as f32 / 32767.0;
    let ey = ((packed >> 16) & 0xFFFF) as i16 as f32 / 32767.0;
    let mut dx = ex;
    let mut dy = ey;
    let dz = 1.0 - dx.abs() - dy.abs();
    if dz < 0.0 {
        let sx = if dx >= 0.0 { 1.0 } else { -1.0 };
        let sy = if dy >= 0.0 { 1.0 } else { -1.0 };
        let ox = (1.0 - dy.abs()) * sx;
        let oy = (1.0 - dx.abs()) * sy;
        dx = ox;
        dy = oy;
    }
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-8);
    [dx / len, dy / len, dz / len]
}

fn luma(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn flat_ocean_world(voxel_size: f32, scattering_m: f32, wave_scale: f32) -> World {
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.65, 0.58, 0.44],
        ..Material::named("sand")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.24, 0.30],
        ..Material::liquid(
            "ocean",
            LiquidOptics {
                absorption_m: [0.38, 0.11, 0.06],
                scattering_m,
                ior: 1.333,
                wave_scale,
            },
        )
    });
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 4 {
                sand
            } else if v[2] < 20 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size)
}

/// Plan 0207 Phase 1: dividing wave Nyquist footprints by `max(abs(d.z), 0.06)` attenuates
/// sub-pixel `3 m` wave slope `> 8x` at a `4 deg` grazing view relative to a `45 deg` view
/// at the same range.
#[test]
fn grazing_nyquist_filter_attenuates_3m_waves_over_8x_at_4_deg() {
    let Some((device, queue)) = device() else {
        return;
    };
    let voxel_size = 0.50_f32;
    let world = flat_ocean_world(voxel_size, 0.02, 1.0);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (64u32, 64u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let mut waves = [Wave::default(); 8];
    waves[0] = Wave {
        dir: [1.0, 0.0],
        wavelength_m: 3.0,
        amplitude_m: 0.18,
        steepness: 0.4,
    };
    frame.set_liquid(&LiquidParams {
        time_s: 1.25,
        gravity_m_s2: LiquidParams::DEFAULT_GRAVITY_M_S2,
        waves,
    });

    // Aim at the same water surface target `(16 m, 16 m, 10 m)` from `10.0 m` range (`20` vox)
    // at `45 deg` and `4 deg` grazing angles (`vfov = 35 deg`, `h = 64` -> raw footprint
    // `~0.098 m`, foreshortened to `0.139 m` at `45 deg` vs `1.41 m` at `4 deg`).
    let water_z = 20.0_f32;
    let range_vox = 20.0_f32;
    let target = Vec3::new(32.0, 32.0, water_z);
    let rms_slope_for_pitch = |frame: &mut Frame, deg: f32| -> f32 {
        let rad = deg.to_radians();
        let pos = Vec3::new(
            target.x - range_vox * rad.cos(),
            target.y,
            target.z + range_vox * rad.sin(),
        );
        let cam = Camera {
            position: pos,
            yaw: 0.0,
            pitch: -rad,
            vfov: 35.0_f32.to_radians(),
        };
        frame.render(&gpu, &cam, &LightSettings::at_eye());
        let recs = read_all_liquid_recs(&device, &queue, frame, (w * h) as usize);
        let row = (h / 2) as usize;
        let mut sum_sq = 0.0_f64;
        let mut n = 0usize;
        for x in (w as usize / 4)..(3 * w as usize / 4) {
            let r = recs[row * w as usize + x];
            if (r[3] & 65536) == 0 {
                continue;
            }
            let normal = decode_octa16_u32(r[2]);
            sum_sq += f64::from(normal[0] * normal[0] + normal[1] * normal[1]);
            n += 1;
        }
        assert!(n >= 16, "{deg} deg: expected >= 16 liquid pixels, got {n}");
        (sum_sq / n as f64).sqrt() as f32
    };

    let slope_45 = rms_slope_for_pitch(&mut frame, 45.0);
    let slope_4 = rms_slope_for_pitch(&mut frame, 4.0);
    let ratio = slope_45 / slope_4.max(1e-6);
    println!(
        "grazing Nyquist: slope_45={slope_45:.5}, slope_4={slope_4:.5}, attenuation={ratio:.2}x"
    );
    assert!(
        slope_45 > 0.05,
        "45 deg view must preserve wave slope, got {slope_45:.5}"
    );
    assert!(
        ratio > 8.0,
        "4 deg grazing view must attenuate 3 m wave slope > 8x vs 45 deg, got {ratio:.2}x"
    );
}

/// Plan 0207 Phase 1: 2D swell-envelope modulation breaks infinite plane-wave washboard
/// stripes so cross-crest slope variance along a `120 m` crest line exceeds `std / mean > 0.12`
/// and stays bit-deterministic at fixed `time_s`.
#[test]
fn cross_crest_swell_envelope_breaks_infinite_washboard_deterministically() {
    let Some((device, queue)) = device() else {
        return;
    };
    // 1x1x1 chunk at `2.5 m` voxels = `160 m x 160 m` ocean patch.
    let voxel_size = 2.5_f32;
    let world = flat_ocean_world(voxel_size, 0.02, 1.0);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (3u32, 64u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let lambda = 10.0_f32;
    let k = std::f32::consts::TAU / lambda;
    let omega = (LiquidParams::DEFAULT_GRAVITY_M_S2 * k).sqrt();
    let time_s = 3.5_f32;
    let mut waves = [Wave::default(); 8];
    waves[0] = Wave {
        dir: [1.0, 0.0],
        wavelength_m: lambda,
        amplitude_m: 0.35,
        steepness: 0.4,
    };
    frame.set_liquid(&LiquidParams {
        time_s,
        gravity_m_s2: LiquidParams::DEFAULT_GRAVITY_M_S2,
        waves,
    });

    // Pick a constant `x_m` sitting on a wave slope peak (`k * x_m - omega * t == 0 mod 2*pi`)
    // near the chunk center (`~80 m`), looking straight down so the center column `x = 1`
    // sweeps a `120 m` crest line along `y` (`20 m..140 m`).
    let cycles = ((80.0 * k - omega * time_s) / std::f32::consts::TAU).round();
    let crest_x_m = (cycles * std::f32::consts::TAU + omega * time_s) / k;
    let alt_vox = 72.0_f32; // 180 m above surface -> half-span 60 m at vfov = 2*atan(60/180)
    let vfov = 2.0 * (60.0_f32 / (alt_vox * voxel_size)).atan();
    let cam = Camera {
        position: Vec3::new(crest_x_m / voxel_size, 32.0, 20.0 + alt_vox),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov,
    };

    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let recs_a = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let recs_b = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    assert_eq!(
        recs_a, recs_b,
        "wave normals at fixed time_s must be bit-deterministic"
    );

    let mut slopes = Vec::with_capacity(h as usize);
    for y in 0..h as usize {
        let r = recs_a[y * w as usize + 1];
        assert_ne!(r[3] & 65536, 0, "row {y} must hit liquid");
        let n = decode_octa16_u32(r[2]);
        slopes.push(n[0].hypot(n[1]));
    }
    let mean = slopes.iter().copied().sum::<f32>() / slopes.len() as f32;
    let var = slopes.iter().map(|&s| (s - mean) * (s - mean)).sum::<f32>() / slopes.len() as f32;
    let cv = var.sqrt() / mean.max(1e-6);
    println!(
        "cross-crest 120 m line: mean={mean:.4}, std={:.4}, std/mean={cv:.4}",
        var.sqrt()
    );
    assert!(mean > 0.04, "crest slope mean too small: {mean:.4}");
    assert!(
        cv > 0.12,
        "cross-crest slope std/mean must exceed 0.12, got {cv:.4}"
    );
}

/// Plan 0207 Phase 1: an overhead `cloud_bsm` shadow (`T ~ 0.20`) dims both open-water sun
/// in-scatter and surface sun glint by `> 3x`.
#[test]
fn cloud_bsm_shadow_dims_open_water_inscatter_and_glint_over_3x() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_ocean_world(2.0, 0.12, 0.5);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (16u32, 16u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sun_dir = [FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2];
    let sky = Sky::new(Body::sun(sun_dir), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_reflection = WaterReflection::Sky;
    st.clouds = CloudQuality::Low;
    frame.apply_settings(&st);

    // Zero waves so flat specular reflection lands cleanly on `sun_dir` at the center pixel
    // `(8, 8)`, while off-azimuth `(0, 8)` shares the same pitch/Fresnel with zero sun glint
    // and bottom pixel `(8, 15)` looks steeply down to isolate open-water sun in-scatter.
    frame.set_liquid(&LiquidParams::default());
    let cam = Camera {
        position: Vec3::new(16.0, 32.0, 36.0),
        yaw: 0.0,
        pitch: -45.0_f32.to_radians(),
        vfov: 36.0_f32.to_radians(),
    };
    let sample_luma = |frame: &mut Frame| -> (f32, f32, f32) {
        frame.render(&gpu, &cam, &LightSettings::at_eye());
        let add = read_rgba16f(&device, &queue, liquid_add(frame).expect("liquid_add"));
        let at = |x: u32, y: u32| {
            let p = add[(y * w + x) as usize];
            luma([p[0], p[1], p[2]])
        };
        (at(w / 2, h / 2), at(0, h / 2), at(w / 2, h - 1))
    };

    let no_key = svet_render::settings::LightHooks {
        key_off: true,
        ..Default::default()
    };

    // 1. Clear sky baseline (BSM = 1.0) and `key_off` diffuse-only baseline.
    frame.set_clouds(None);
    let (glint_clear, glint_clear_bg, insc_clear) = sample_luma(&mut frame);
    frame.light_mut().set_light_hooks(no_key);
    let (_, _, insc_clear_no_key) = sample_luma(&mut frame);
    frame.light_mut().set_light_hooks(Default::default());

    // 2. Overhead cloud shadow with `T ~ 0.20` (uniform overcast cloud deck).
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 1.0,
        density: 0.0055,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    let (glint_shadow, glint_shadow_bg, insc_shadow) = sample_luma(&mut frame);

    // Verify `cloud_bsm` actually wrote a shadow `T ~ 0.20` near the camera center.
    let bsm_tex = cloud_bsm(&frame).expect("cloud_bsm active");
    let bsm = read_rgba16f(&device, &queue, bsm_tex);
    let bsm_center =
        bsm[(bsm_tex.height() / 2 * bsm_tex.width() + bsm_tex.width() / 2) as usize][3];

    frame.light_mut().set_light_hooks(no_key);
    let (_, _, insc_shadow_no_key) = sample_luma(&mut frame);

    let sun_glint_clear = (glint_clear - glint_clear_bg).max(0.0);
    let sun_glint_shadow = (glint_shadow - glint_shadow_bg).max(1e-6);
    let glint_ratio = sun_glint_clear / sun_glint_shadow;

    let sun_insc_clear = (insc_clear - insc_clear_no_key).max(0.0);
    let sun_insc_shadow = (insc_shadow - insc_shadow_no_key).max(1e-6);
    let insc_ratio = sun_insc_clear / sun_insc_shadow;

    println!(
        "cloud_bsm water shadow: bsm_T={bsm_center:.3}, glint={sun_glint_clear:.4}->{sun_glint_shadow:.4} ({glint_ratio:.2}x), inscatter={sun_insc_clear:.4}->{sun_insc_shadow:.4} ({insc_ratio:.2}x)"
    );
    assert!(
        (0.10..=0.28).contains(&bsm_center),
        "expected overcast cloud_bsm T near 0.20 (0.10..=0.28), got {bsm_center:.3}"
    );
    assert!(
        glint_ratio > 3.0,
        "cloud_bsm shadow must dim open-water sun glint > 3x, got {glint_ratio:.2}x"
    );
    assert!(
        insc_ratio > 3.0,
        "cloud_bsm shadow must dim open-water sun in-scatter > 3x, got {insc_ratio:.2}x"
    );
}

fn lake_4m_clip_world(near_extent: ChunkExtent) -> World {
    let mut table = MaterialTable::new();
    let gravel = table.push(Material {
        albedo: [0.42, 0.38, 0.31],
        ..Material::named("lake_gravel")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.18, 0.24],
        ..Material::liquid(
            "alpine_water",
            LiquidOptics {
                absorption_m: [0.34, 0.12, 0.07],
                scattering_m: 0.025,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });

    // 4 m deep lake (`z_bed = 360`, `z_surf = 400`, `voxel_size = 0.10 m`).
    let world = World::generate(
        near_extent,
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 360 {
                gravel
            } else if v[2] < 400 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);

    // Matching clip levels `L1..L2` covering the lake bed (`z < 360`), water (`360..400`) and
    // air above the camera so `far_haze_walk` never flags resident hits as absent.
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    for level in 1u8..=2u8 {
        let cell = 1i32 << u32::from(level);
        let step = 64 * cell;
        for cz in 0..=5i32 {
            let z_base = cz * step;
            let z_top = z_base + step;
            let chunk = if z_base >= 400 {
                Arc::clone(&air_clip)
            } else if z_top <= 360 {
                Arc::new(ClipChunk::Uniform(gravel))
            } else if z_base >= 360 && z_top <= 400 {
                Arc::new(ClipChunk::Uniform(water))
            } else {
                let mut c = Chunk::uniform(AIR);
                for slot in 0..512 {
                    let b = brick_of_slot(slot);
                    let bz0 = z_base + b[2] * 8 * cell;
                    c.set_brick(
                        slot,
                        Brick::from_fn(|l| {
                            let z = bz0 + l[2] * cell;
                            if z < 360 {
                                gravel
                            } else if z < 400 {
                                water
                            } else {
                                AIR
                            }
                        }),
                    );
                }
                Arc::new(ClipChunk::Cells(Box::new(c)))
            };
            for cy in -3..=3 {
                for cx in -3..=3 {
                    world.insert_clip(ClipCoord::new(level, [cx, cy, cz]), Arc::clone(&chunk));
                }
            }
        }
    }
    world
}

/// Plan 0207 Phase 1: a `-90 deg` nadir camera straddling `switch_t[0]` over a `4 m` lake
/// holds `<= 0.025` linear luma step across the near/`L1` boundary (both with active
/// `far_turns` dissolve and with hard seam).
#[test]
fn nadir_90_deg_straddling_switch_t0_over_4m_lake_holds_luma_step() {
    let Some((device, queue)) = device() else {
        return;
    };
    let near_extent = ChunkExtent::new([-2, -2, 5], [2, 2, 9]);
    let world = lake_4m_clip_world(near_extent);

    let switch_t = [160.0_f32, 640.0, f32::MAX, f32::MAX, f32::MAX, 2400.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 8;
    cfg.clip_records = 256;
    cfg.clip_quads = 32_768;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 400]));
    gpu.set_far(2, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (24u32, 24u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([0.25, 0.15, 0.956]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_reflection = WaterReflection::Sky;
    frame.apply_settings(&st);
    frame.set_far_field(true, switch_t);

    // Camera 11 m (`110` vox) above the 4 m (`40` vox) lake -> nadir bed at `t = 150 < 160`,
    // frame corners at `t_s ~ 172 > 160` so `switch_t[0]` forms a full ring inside the frame.
    let nadir_cam = Camera {
        position: Vec3::new(0.5, 0.5, 510.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 85.0_f32.to_radians(),
    };

    for (label, seam_band) in [("dissolve", 24.0_f32), ("hard_seam", 0.0_f32)] {
        set_far_seam(&mut frame, seam_band, seam_band);
        frame.reset_history();
        frame.render(&gpu, &nadir_cam, &LightSettings::at_eye());
        let rgba = read_rgba8(&device, &queue, frame.target());
        let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

        const LIQ_PRESENT: u32 = 65536;
        const LIQ_FAR_WATER: u32 = 524288;
        const LIQ_FLOOR_FOUND: u32 = 1048576;

        let lin = |idx: usize| -> [f32; 3] {
            std::array::from_fn(|c| (f32::from(rgba[idx * 4 + c]) / 255.0).powf(2.2))
        };

        let mut near_floored = 0usize;
        let mut far_n = 0usize;
        let mut pairs = 0usize;
        let mut max_luma_step = 0.0_f32;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let a = y * w as usize + x;
                let fa = recs[a][3];
                if (fa & LIQ_PRESENT) == 0 {
                    continue;
                }
                let a_far = (fa & LIQ_FAR_WATER) != 0;
                if a_far {
                    far_n += 1;
                } else if (fa & LIQ_FLOOR_FOUND) != 0 {
                    near_floored += 1;
                }
                for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                    if nx >= w as usize || ny >= h as usize {
                        continue;
                    }
                    let b = ny * w as usize + nx;
                    let fb = recs[b][3];
                    if (fb & LIQ_PRESENT) == 0 {
                        continue;
                    }
                    if a_far == ((fb & LIQ_FAR_WATER) != 0) {
                        continue;
                    }
                    pairs += 1;
                    max_luma_step = max_luma_step.max((luma(lin(a)) - luma(lin(b))).abs());
                }
            }
        }
        println!(
            "nadir 4 m lake ({label}): near_floored={near_floored}, far={far_n}, pairs={pairs}, max_luma_step={max_luma_step:.4}"
        );
        assert!(
            near_floored >= 32 && far_n >= 32 && pairs >= 16,
            "{label}: expected near/far split across switch_t[0] (near={near_floored}, far={far_n}, pairs={pairs})"
        );
        assert!(
            max_luma_step <= 0.025,
            "{label}: nadir switch_t[0] luma step {max_luma_step:.4} exceeded 0.025"
        );
    }
}

/// Plan 0207 Phase 2: dry worlds keep `+0 B` VRAM with `water_foam = 1.0`, `water_foam = 0.0`
/// is deterministic and foam-free, and `water_foam = 1.0` adds lacy wraparound surf foam
/// within `1.2 m` of an emergent stone sea stack (`luma > 1.35x` deep open water).
#[test]
fn water_foam_zero_keeps_dry_vram_and_adds_sea_stack_wraparound_surf() {
    let Some((device, queue)) = device() else {
        return;
    };
    // 1. Dry world adds `+0 B` frame VRAM even with `water_foam = 1.0`.
    let mut dry_table = MaterialTable::new();
    let dry_stone = dry_table.push(Material {
        albedo: [0.45, 0.43, 0.40],
        ..Material::named("dry_stone")
    });
    let dry_world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| if v[2] < 8 { dry_stone } else { AIR }),
        &dry_table,
    )
    .with_voxel_size(0.20);
    let dry_gpu = sync_world(&device, &queue, &dry_world);
    let (w, h) = (24u32, 24u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let base_bytes = frame.frame_bytes();
    let dry_cam = Camera {
        position: Vec3::new(32.0, 32.0, 24.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 1.0,
    };
    frame.render(&dry_gpu, &dry_cam, &LightSettings::at_eye());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "dry world must keep +0 B VRAM with water_foam = 1.0"
    );

    // 2. Emergent stone sea stack (radius 1.2 m) rising out of a 3.2 m deep ocean (`0.20 m` vox).
    let voxel_size = 0.20_f32;
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.35, 0.34, 0.32],
        ..Material::named("sea_stack_stone")
    });
    let water = table.push(Material {
        albedo: [0.05, 0.16, 0.22],
        ..Material::liquid(
            "coastal_ocean",
            LiquidOptics {
                absorption_m: [0.42, 0.14, 0.08],
                scattering_m: 0.025,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            let dx = (v[0] as f32 + 0.5) - 32.0;
            let dy = (v[1] as f32 + 0.5) - 32.0;
            if (dx * dx + dy * dy <= 6.0 * 6.0 && v[2] < 30) || v[2] < 4 {
                stone
            } else if v[2] < 20 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size);
    let gpu = sync_world(&device, &queue, &world);

    let sky = Sky::new(
        Body::sun([FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    frame.apply_settings(&st);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_liquid(&LiquidParams {
        time_s: 1.5,
        ..LiquidParams::default()
    });

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 20.0 + 48.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 60.0_f32.to_radians(),
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let add_off = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let add_off_b = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    assert_eq!(
        add_off, add_off_b,
        "water_foam = 0.0 must be bit-deterministic"
    );

    st.water_foam = 1.0;
    frame.apply_settings(&st);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let add_on = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

    let half_span_vox = 48.0 * (30.0_f32.to_radians()).tan();
    let mut ring_lumas = Vec::new();
    let mut open_lumas = Vec::new();
    let mut open_off_lumas = Vec::new();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let idx = y * w as usize + x;
            if (recs[idx][3] & 65536) == 0 {
                continue;
            }
            let u = ((x as f32 + 0.5) / w as f32) * 2.0 - 1.0;
            let v = ((y as f32 + 0.5) / h as f32) * 2.0 - 1.0;
            let dist_m = (u * half_span_vox).hypot(v * half_span_vox) * voxel_size - 1.2;
            let l_on = luma([add_on[idx][0], add_on[idx][1], add_on[idx][2]]);
            let l_off = luma([add_off[idx][0], add_off[idx][1], add_off[idx][2]]);
            if (0.10..=1.20).contains(&dist_m) {
                ring_lumas.push(l_on);
            } else if (2.20..=3.80).contains(&dist_m) {
                open_lumas.push(l_on);
                open_off_lumas.push(l_off);
            }
        }
    }
    let mean = |xs: &[f32]| xs.iter().copied().sum::<f32>() / xs.len().max(1) as f32;
    let ring_mean = mean(&ring_lumas);
    let open_mean = mean(&open_lumas);
    let open_off_mean = mean(&open_off_lumas);
    let ratio = ring_mean / open_mean.max(1e-6);
    println!(
        "sea stack wraparound surf: ring_n={}, ring_mean={ring_mean:.4}, open_n={}, open_mean={open_mean:.4} (off={open_off_mean:.4}), ratio={ratio:.2}x",
        ring_lumas.len(),
        open_lumas.len(),
    );
    assert!(ring_lumas.len() >= 24 && open_lumas.len() >= 24);
    assert!(
        ratio > 1.35,
        "sea-stack wraparound surf within 1.2 m must exceed 1.35x deep open water, got {ratio:.2}x"
    );
    assert!(
        (open_mean - open_off_mean).abs() < 1e-4,
        "deep calm open water away from sea stack must stay foam-free"
    );
}

/// Plan 0207 Phase 2: storm crest whitecaps at `wind = 16 m/s` produce `> 2.5x` crest luma
/// lift over calm `wind = 3 m/s`, and `water_foam = 0.0` removes the lift completely.
#[test]
fn storm_crest_whitecaps_lift_16_m_s_crests_over_2_5x_vs_3_m_s() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_ocean_world(0.50, 0.025, 1.0);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (24u32, 24u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(
        Body::sun([FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 1.0;
    frame.apply_settings(&st);

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 20.0 + 28.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 60.0_f32.to_radians(),
    };

    let p95_luma = |frame: &mut Frame| -> f32 {
        frame.render(&gpu, &cam, &LightSettings::at_eye());
        let add = read_rgba16f(&device, &queue, liquid_add(frame).expect("liquid_add"));
        let mut ls: Vec<f32> = add.iter().map(|p| luma([p[0], p[1], p[2]])).collect();
        ls.sort_by(f32::total_cmp);
        ls[(ls.len() * 95) / 100]
    };

    frame.set_liquid(&LiquidParams::wind_waves(2.0, [1.0, 0.2], 3.0));
    let calm_p95 = p95_luma(&mut frame);

    frame.set_liquid(&LiquidParams::wind_waves(2.0, [1.0, 0.2], 16.0));
    let storm_p95 = p95_luma(&mut frame);

    st.water_foam = 0.0;
    frame.apply_settings(&st);
    let storm_off_p95 = p95_luma(&mut frame);

    let lift = storm_p95 / calm_p95.max(1e-6);
    println!(
        "storm whitecaps: calm_3ms_p95={calm_p95:.4}, storm_16ms_p95={storm_p95:.4} (foam_off={storm_off_p95:.4}), lift={lift:.2}x"
    );
    assert!(
        lift > 2.5,
        "16 m/s storm crest whitecaps must lift crest luma > 2.5x vs 3 m/s, got {lift:.2}x"
    );
    assert!(
        storm_p95 > storm_off_p95 * 2.5,
        "water_foam = 0.0 must remove storm whitecap lift ({storm_p95:.4} vs {storm_off_p95:.4})"
    );
}

fn beach_swash_world(voxel_size: f32) -> (World, u16, u16) {
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.58, 0.51, 0.37],
        ..Material::named("beach_sand")
    });
    let pier_stone = table.push(Material {
        albedo: [0.42, 0.41, 0.39],
        ..Material::named("pier_stone")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.22, 0.28],
        ..Material::liquid(
            "surf_water",
            LiquidOptics {
                absorption_m: [0.38, 0.12, 0.06],
                scattering_m: 0.025,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });
    // `z_surf = 20` (`2.0 m`). For `y < 36`: `12 deg` sand slope rising onshore past `x = 20`
    // (`0.10..=0.20 m` above `z_surf` at `x = 25..31`). For `y >= 38, x >= 22`: `90 deg` vertical
    // stone pier (`z < 36`, vertical `-x` face at `x = 22` with `n.z == 0`).
    let tan12 = 12.0_f32.to_radians().tan();
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[1] >= 38 && v[0] >= 22 && v[0] < 44 && v[2] < 36 {
                pier_stone
            } else if v[1] < 36 && v[0] >= 20 {
                let h = 20 + ((v[0] - 20) as f32 * tan12).floor() as i32;
                if v[2] < h { sand } else { AIR }
            } else if v[2] < 4 {
                sand
            } else if v[2] < 20 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size);
    (world, sand, pier_stone)
}

/// Plan 0207 Phase 2: a `12 deg` sand slope `0.15 m` above `z_surf_m` shows wave-phased swash
/// foam at crest and receding wet darkening at trough, while an adjacent `90 deg` vertical
/// stone pier (`n.z == 0`) changes `0` pixels.
#[test]
fn gentle_slope_beach_swash_phases_and_leaves_vertical_pier_unchanged() {
    let Some((device, queue)) = device() else {
        return;
    };
    let voxel_size = 0.10_f32;
    let (world, sand, pier_stone) = beach_swash_world(voxel_size);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (24u32, 24u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(
        Body::sun([-0.35, 0.15, 0.924]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    // Keep sunlit sand in linear midtones (~0.35) under `ToneMap::Identity` so `rgba8` never clips.
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.0012);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    frame.apply_settings(&st);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });

    let cam = Camera {
        position: Vec3::new(6.0, 32.0, 34.0),
        yaw: 0.0,
        pitch: -28.0_f32.to_radians(),
        vfov: 52.0_f32.to_radians(),
    };
    let omega_s = 1.6_f32;
    let t_crest = FRAC_PI_2 / omega_s;
    let t_trough = (3.0 * FRAC_PI_2) / omega_s;

    frame.set_liquid(&LiquidParams {
        time_s: t_crest,
        ..LiquidParams::default()
    });
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_off = read_rgba8(&device, &queue, frame.target());
    let pos_buf = read_rgba32f(&device, &queue, hit_positions(&frame));
    let rec_buf = read_rgba16u(&device, &queue, hit_records(&frame));

    st.water_foam = 1.0;
    frame.apply_settings(&st);
    frame.set_liquid(&LiquidParams {
        time_s: t_crest,
        ..LiquidParams::default()
    });
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_up = read_rgba8(&device, &queue, frame.target());

    frame.set_liquid(&LiquidParams {
        time_s: t_trough,
        ..LiquidParams::default()
    });
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_down = read_rgba8(&device, &queue, frame.target());

    let lin_luma = |buf: &[u8], idx: usize| -> f32 {
        let rgb = std::array::from_fn(|c| (f32::from(buf[idx * 4 + c]) / 255.0).powf(2.2));
        luma(rgb)
    };

    let mut pier_vertical_px = 0usize;
    let mut pier_changed_px = 0usize;
    let mut slope_dry_sum = 0.0_f32;
    let mut slope_up_sum = 0.0_f32;
    let mut slope_down_sum = 0.0_f32;
    let mut slope_px = 0usize;

    for idx in 0..(w * h) as usize {
        let [nx_u, ny_u, mat, flags] = rec_buf[idx];
        if (flags & 1) == 0 {
            continue;
        }
        let n = decode_octa16_u32(u32::from(nx_u) | (u32::from(ny_u) << 16));
        let p_z_m = pos_buf[idx][2] * voxel_size;
        if mat == pier_stone && n[2].abs() < 0.05 && p_z_m >= 2.0 {
            pier_vertical_px += 1;
            let o = &rgba_off[idx * 4..idx * 4 + 4];
            let u = &rgba_up[idx * 4..idx * 4 + 4];
            let d = &rgba_down[idx * 4..idx * 4 + 4];
            if o != u || o != d {
                pier_changed_px += 1;
            }
        } else if mat == sand && n[2] > 0.95 && (2.08..=2.22).contains(&p_z_m) {
            slope_px += 1;
            slope_dry_sum += lin_luma(&rgba_off, idx);
            slope_up_sum += lin_luma(&rgba_up, idx);
            slope_down_sum += lin_luma(&rgba_down, idx);
        }
    }

    assert!(
        pier_vertical_px >= 24,
        "expected >= 24 vertical stone pier pixels, got {pier_vertical_px}"
    );
    assert_eq!(
        pier_changed_px, 0,
        "vertical 90 deg stone pier (n.z == 0) must change 0 pixels, changed {pier_changed_px}/{pier_vertical_px}"
    );
    assert!(
        slope_px >= 12,
        "expected >= 12 sand slope pixels ~0.15 m above z_surf, got {slope_px}"
    );
    let dry_mean = slope_dry_sum / slope_px as f32;
    let up_mean = slope_up_sum / slope_px as f32;
    let down_mean = slope_down_sum / slope_px as f32;
    println!(
        "beach swash: pier_vertical={pier_vertical_px} (changed={pier_changed_px}), slope_px={slope_px}, dry={dry_mean:.4}, swash_up={up_mean:.4} ({:.2}x), swash_down={down_mean:.4} ({:.2}x)",
        up_mean / dry_mean.max(1e-6),
        down_mean / dry_mean.max(1e-6),
    );
    assert!(
        up_mean > dry_mean * 1.15,
        "swash crest at 0.15 m on 12 deg sand slope must brighten with foam ({up_mean:.4} vs dry {dry_mean:.4})"
    );
    assert!(
        down_mean < dry_mean * 0.85,
        "receding swash trough at 0.15 m on 12 deg sand slope must darken wet sand ({down_mean:.4} vs dry {dry_mean:.4})"
    );
}

fn luma_ssim_rgba8(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let n = (a.len() / 4) as f64;
    let to_y = |px: &[u8]| -> f64 {
        0.2126 * f64::from(px[0]) / 255.0
            + 0.7152 * f64::from(px[1]) / 255.0
            + 0.0722 * f64::from(px[2]) / 255.0
    };
    let mean_a = a.chunks_exact(4).map(to_y).sum::<f64>() / n;
    let mean_b = b.chunks_exact(4).map(to_y).sum::<f64>() / n;
    let (mut var_a, mut var_b, mut cov) = (0.0, 0.0, 0.0);
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let da = to_y(pa) - mean_a;
        let db = to_y(pb) - mean_b;
        var_a += da * da;
        var_b += db * db;
        cov += da * db;
    }
    var_a /= n;
    var_b /= n;
    cov /= n;
    let (c1, c2) = (0.01_f64 * 0.01, 0.03_f64 * 0.03);
    ((2.0 * mean_a * mean_b + c1) * (2.0 * cov + c2))
        / ((mean_a * mean_a + mean_b * mean_b + c1) * (var_a + var_b + c2))
}

fn populate_submerged_valley_clips(world: &World, rock: u16) {
    // Craggy surrounding alpine ridges across L1 (`512`, `1600` vox) and L3 (`5200` vox) so
    // `shade.wgsl`'s 8-octant x 3-ring underwater horizon taps exercise non-uniform mip maxima.
    for (level, radius, z_top_chunks) in [(1u8, 7i32, 6i32), (2u8, 6i32, 5i32), (3u8, 6i32, 4i32)] {
        let cell = 1i32 << u32::from(level);
        let step = 64 * cell;
        for cy in -radius..=radius {
            for cx in -radius..=radius {
                if cx.abs() <= 1 && cy.abs() <= 1 {
                    continue;
                }
                let ridge_h = 180 + ((cx * 37 + cy * 73).rem_euclid(520));
                for cz in 0..=z_top_chunks {
                    let z0 = cz * step;
                    let z1 = z0 + step;
                    if z0 >= ridge_h {
                        continue;
                    }
                    let clip = if z1 <= ridge_h - 4 * cell {
                        Arc::new(ClipChunk::Uniform(rock))
                    } else {
                        let mut c = Chunk::uniform(AIR);
                        for slot in 0..512 {
                            let b = brick_of_slot(slot);
                            let bx0 = cx * step + b[0] * 8 * cell;
                            let by0 = cy * step + b[1] * 8 * cell;
                            let bz0 = z0 + b[2] * 8 * cell;
                            c.set_brick(
                                slot,
                                Brick::from_fn(|l| {
                                    let wx = bx0 + l[0] * cell;
                                    let wy = by0 + l[1] * cell;
                                    let wz = bz0 + l[2] * cell;
                                    let notch = (((wx * 13) ^ (wy * 29)).rem_euclid(96)) - 48;
                                    if wz < ridge_h + notch { rock } else { AIR }
                                }),
                            );
                        }
                        Arc::new(ClipChunk::Cells(Box::new(c)))
                    };
                    world.insert_clip(ClipCoord::new(level, [cx, cy, cz]), clip);
                }
            }
        }
    }
}

/// Plan 0218 Phase 4 Done-when (c): hoisted unit octant vectors + mip-sampled `level_columns`
/// (`mips 1, 2, 3` at `d_r = 512, 1600, 5200`) in underwater `shade.wgsl` match the exact
/// `cos/sin` + mip-0 `column_top_if_loaded` reference with `SSIM >= 0.999`.
#[test]
#[ignore = "soak"]
fn underwater_distant_valley_horizon_matches_mip0_reference_ssim() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let bed = table.push(Material {
        albedo: [0.62, 0.58, 0.50],
        roughness: 0.25,
        metallic: 0.15,
        ..Material::named("polished_bed")
    });
    let water = table.push(Material::liquid(
        "lake",
        LiquidOptics {
            absorption_m: [0.10, 0.04, 0.02],
            scattering_m: 0.01,
            ior: 1.333,
            wave_scale: 0.0,
        },
    ));
    let world = World::generate(
        ChunkExtent::new([-1, -1, 0], [2, 2, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 8 {
                bed
            } else if v[2] < 36 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );

    let switch_t = [160.0_f32, 640.0, 2200.0, f32::MAX, f32::MAX, 6400.0];
    let make_gpu = |w: &World| {
        let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(w.extent()));
        cfg.budget_bytes = 64 << 20;
        cfg.clip_window = 16;
        cfg.clip_records = 512;
        cfg.clip_quads = 1 << 16;
        let mut g = GpuWorld::with_config(&device, &queue, cfg);
        g.set_far(3, switch_t);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        g.sync(w, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
        g
    };

    let (w, h) = (32u32, 32u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sun = [0.25, 0.18, 0.951];
    frame.set_sky(Some(Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))));
    let mut st = frame.settings();
    st.lighting.filter = true;
    st.lighting.exposure = Exposure::Manual(0.003);
    frame.apply_settings(&st);
    frame.set_far_field(true, switch_t);

    let cam = Camera {
        position: Vec3::new(0.5, 0.5, 18.0),
        yaw: 0.35,
        pitch: -0.55,
        vfov: 60.0_f32.to_radians(),
    };
    let light = LightSettings::default();
    let render_settled = |f: &mut Frame, g: &GpuWorld| {
        f.reset_history();
        for _ in 0..4 {
            f.render_once(g, &cam, &light);
        }
        read_rgba8(&device, &queue, f.target())
    };

    let open_gpu = make_gpu(&world);
    let open_img = render_settled(&mut frame, &open_gpu);
    populate_submerged_valley_clips(&world, bed);
    let valley_gpu = make_gpu(&world);
    let fast_img = render_settled(&mut frame, &valley_gpu);
    assert_ne!(
        open_img, fast_img,
        "distant valley clip walls must modulate submerged lakebed sky reflection"
    );

    let builtin = svet_render::SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "shade.wgsl")
        .expect("shade.wgsl listed")
        .1;
    let mip_line = "let ring_mips = array<u32, 3>(1u, 2u, 3u);";
    assert_eq!(builtin.matches(mip_line).count(), 1);
    let ref_src = builtin.replace(mip_line, "let ring_mips = array<u32, 3>(0u, 0u, 0u);");
    frame
        .reload_shaders(&svet_render::ModuleOverrides::from([(
            "shade.wgsl".to_string(),
            ref_src,
        )]))
        .expect("mip-0 shade.wgsl reference compiles");
    let ref_img = render_settled(&mut frame, &valley_gpu);
    let ssim = luma_ssim_rgba8(&fast_img, &ref_img);
    println!("underwater distant-valley horizon mip-sampled vs mip-0 SSIM = {ssim:.6}");
    assert!(
        ssim >= 0.999,
        "underwater horizon mip sampling must hold SSIM >= 0.999 against mip-0, got {ssim:.6}"
    );
}
