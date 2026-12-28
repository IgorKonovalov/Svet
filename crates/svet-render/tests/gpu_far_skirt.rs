//! GPU tests for the Tier 2 toroidal heightfield far skirt (`ADR-0142`, `Plan 0202`).
//!
//! Covers finite output, planetary curvature drop `-d^2 / (2 R_earth)` matching
//! `sky.bottom_radius`, 6-tap heightfield sun self-shadowing, Beer-Lambert deep-water absorption
//! and dielectric Fresnel sky reflection, monotone `0..32 km` `sky_aerial` convergence, and
//! `Plan 0187` `cloud_bsm` modulation on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe.

mod support;

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use support::{device, small, sync_now};
use svet_render::debug::{
    far_skirt_bytes, far_skirt_dispatches, far_skirt_output, hit_positions, read_rgba16f,
    read_rgba32f,
};
use svet_render::sky::{Atmosphere, Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    RenderSettings, VolumetricQuality,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, RenderScale, ToneMap, UpscalerChoice},
    wgpu,
};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::{
    AIR, ChunkCoord, ChunkExtent, FnSource, LiquidOptics, MacroSurface, Material, MaterialFlags,
    MaterialId, MaterialTable, UniformSource, VoxelCoord, World, WorldSource,
};

const W: u32 = 64;
const H: u32 = 48;
const FAR_SWITCH_10CM: [f32; 6] = [256.0, 512.0, 1024.0, 2048.0, 4096.0, 40_960.0];

struct SkirtOnlySource<F> {
    f: F,
}

impl<F: Fn([i32; 2]) -> MacroSurface + Send + Sync> WorldSource for SkirtOnlySource<F> {
    fn chunk(&self, _coord: ChunkCoord, _out: &mut Chunk) {}

    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<MacroSurface> {
        Some((self.f)(xy))
    }
}

fn skirt_materials() -> (MaterialTable, MaterialId, MaterialId, MaterialId) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.35, 0.34, 0.32],
        ..Material::named("rock")
    });
    let sand = table.push(Material {
        albedo: [0.88, 0.84, 0.74],
        ..Material::named("sand")
    });
    let water = table.push(Material {
        albedo: [0.05, 0.14, 0.22],
        flags: MaterialFlags::LIQUID,
        liquid: Some(LiquidOptics {
            ior: 1.333,
            absorption_m: [0.45, 0.08, 0.03],
            scattering_m: 0.012,
            ..LiquidOptics::default()
        }),
        ..Material::named("water")
    });
    (table, rock, sand, water)
}

fn build_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    table: &MaterialTable,
    f: impl Fn([i32; 2]) -> MacroSurface + Send + Sync + 'static,
    cam_xy: [i32; 2],
) -> GpuWorld {
    let src = Arc::new(SkirtOnlySource { f });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), src.as_ref(), table)
        .with_macro_surface_source(src);
    let mut gpu = GpuWorld::with_config(device, queue, small(MirrorWindow::Fixed(world.extent())));
    sync_now(&mut gpu, &world).expect("sync skirt test world");
    gpu.sync_far_skirt(&world, cam_xy);
    assert!(
        gpu.far_skirt_bytes() > 0,
        "macro_surface Some world must allocate toroidal skirt rings"
    );
    gpu
}

fn skirt_settings(aerial: bool, clouds: CloudQuality) -> RenderSettings {
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial,
        clouds,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(0.002),
            tone_map: ToneMap::Identity,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

fn sky_with(sun_dir: [f32; 3], bottom_radius_km: f32) -> Sky {
    let sun = Vec3::from_array(sun_dir).normalize().to_array();
    let moon = sun.map(|c| -c);
    Sky {
        altitude_zero_z: 0.0,
        atmosphere: Atmosphere {
            bottom_radius_km,
            top_radius_km: bottom_radius_km + 60.0,
            ..Atmosphere::default()
        },
        ..Sky::new(Body::sun(sun), Body::moon(moon))
    }
}

fn luma(rgb: [f32; 4]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn check_distant_ridge_finite_and_curvature(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    rock: MaterialId,
) {
    // 12 km north east-west ridge peaking at z = 12,000 voxels (1,200 m) over a z = 0 plain.
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |[_x, y]| {
            let dy = (y - 120_000).abs();
            let ridge = (12_000 - dy / 2).max(0);
            MacroSurface {
                solid_z: ridge,
                material: rock,
                liquid: None,
            }
        },
        [32, 32],
    );

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 1_500.0),
        yaw: FRAC_PI_2,
        pitch: 0.02,
        vfov: 0.45,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(true, CloudQuality::Off));
    frame.set_clouds(None);

    // Earth radius (6360 km): 12 km curvature drop is ~11.3 m.
    frame.set_sky(Some(sky_with([0.35, -0.45, 0.82], 6360.0)));
    frame.render(&gpu, &cam, &light);
    assert_eq!(
        far_skirt_dispatches(frame),
        1,
        "active macro_surface world must record 1 far_skirt dispatch"
    );
    assert!(far_skirt_bytes(frame) > 0);
    let earth_tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Every texel must be finite (0 NaN / Inf).
    for (idx, px) in earth_tex.iter().enumerate() {
        assert!(
            px.iter().all(|v| v.is_finite()),
            "non-finite skirt texel at {idx}: {px:?}"
        );
    }

    // Locate the highest (smallest y) center-column pixel hitting the 12 km ridge.
    let ridge_top = |tex: &[[f32; 4]]| -> Option<(u32, f32)> {
        let cx = W / 2;
        for y in 0..H {
            let p = tex[(y * W + cx) as usize];
            if p[3] >= 8.5 && p[3] <= 14.5 {
                return Some((y, p[3]));
            }
        }
        None
    };

    let (row_earth, t_earth_km) =
        ridge_top(&earth_tex).expect("12 km ridge must render past far_limit on center column");
    assert!(
        t_earth_km > 9.0 && t_earth_km < 14.0,
        "expected 12 km ridge hit distance in 9..14 km, got {t_earth_km}"
    );

    // Compact planet radius (120 km): 12 km drop is 600 m (~589 m more drop than Earth).
    frame.set_sky(Some(sky_with([0.35, -0.45, 0.82], 120.0)));
    frame.render(&gpu, &cam, &light);
    let small_r_tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );
    let (row_small, t_small_km) =
        ridge_top(&small_r_tex).expect("12 km ridge must still render under smaller bottom_radius");

    assert!(
        row_small >= row_earth + 4,
        "planetary curvature drop must lower 12 km ridge crest (earth row={row_earth}, r=120km row={row_small})"
    );

    // Compare apparent elevation angle change against analytic -d^2 / (2 R).
    let elev_at_row = |row: u32| -> f32 {
        let v = (row as f32 + 0.5) / (H as f32);
        let ndc_y = 1.0 - 2.0 * v;
        let tan_half = (cam.vfov * 0.5).tan();
        (cam.pitch + (ndc_y * tan_half).atan()).sin()
    };
    let h_earth_m = t_earth_km * 1000.0 * elev_at_row(row_earth);
    let h_small_m = t_small_km * 1000.0 * elev_at_row(row_small);
    let measured_drop_m = h_earth_m - h_small_m;
    let d_m = 0.5 * (t_earth_km + t_small_km) * 1000.0;
    let expected_drop_m = (d_m * d_m) / (2.0 * 120_000.0) - (d_m * d_m) / (2.0 * 6_360_000.0);
    let pixel_m = d_m * (cam.vfov / H as f32);
    assert!(
        (measured_drop_m - expected_drop_m).abs() < 2.2 * pixel_m,
        "curvature drop mismatch: measured={measured_drop_m:.1} m expected={expected_drop_m:.1} m (1 px={pixel_m:.1} m)"
    );
}

/// Regression check for the exact 3D slant upper-sky early-skip (`d.z * t_start > dz_top`):
/// a steep 3.5 km peak at horizontal distance ~2.7..3.1 km (`t ~ 4.1..4.5 km > far_limit =
/// 4.096 km`, `d.z ~ 0.75..0.80`) must render rather than being clipped by a horizontal-distance
/// `max_sin` bound (`0.684`).
fn check_steep_tall_peak_at_far_limit(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    rock: MaterialId,
) {
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |[_x, y]| {
            let peak = if (27_000..=31_000).contains(&y) {
                35_000
            } else if y < 27_000 {
                (35_000 - (27_000 - y) * 10).max(0)
            } else {
                (35_000 - (y - 31_000) * 10).max(0)
            };
            MacroSurface {
                solid_z: peak,
                material: rock,
                liquid: None,
            }
        },
        [32, 32],
    );

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 0.0),
        yaw: FRAC_PI_2,
        pitch: 0.85,
        vfov: 0.50,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(false, CloudQuality::Off));
    frame.set_clouds(None);
    frame.set_sky(Some(sky_with([0.35, -0.45, 0.82], 6360.0)));
    frame.render(&gpu, &cam, &light);

    let tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Center rays near pitch 0.85 (d.z ~ 0.75..0.80) must hit the upper peak at t ~ 4.0..4.6 km.
    let mut steep_hits = 0u32;
    let cx = W / 2;
    for y in 0..H {
        let p = tex[(y * W + cx) as usize];
        if p[3] >= 3.9 && p[3] <= 4.8 {
            steep_hits += 1;
        }
    }
    assert!(
        steep_hits >= 4,
        "steep tall peak near far_limit must not be clipped by upper-sky early-skip (steep_hits={steep_hits})"
    );
}

fn check_self_shadow_anti_sun_slope(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    rock: MaterialId,
) {
    // Continuous north-south alpine ridge along x = 0 rising to 1.8 km (no vertical cliff wall
    // facing the camera) with flat plains outside |x| > 24,000. Sun shines from the east (+X,
    // ~24 deg elevation):
    // - East slope (x > 0) faces the sun directly.
    // - West slope (x < 0) faces away from the sun AND the flat west plain sits in the ridge's
    //   6-tap geometric cast shadow.
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |[x, _y]| {
            let z = (18_000 - (x.abs() * 3) / 4).max(0);
            MacroSurface {
                solid_z: z,
                material: rock,
                liquid: None,
            }
        },
        [32, 32],
    );

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 22_000.0),
        yaw: FRAC_PI_2,
        pitch: -0.18,
        vfov: 0.70,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(false, CloudQuality::Off));
    frame.set_clouds(None);
    // Low sun from +X (east, elevation ~24 deg).
    frame.set_sky(Some(sky_with([0.91, 0.0, 0.41], 6360.0)));
    frame.render(&gpu, &cam, &light);

    let tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Looking +Y: +X is screen RIGHT (east, sunlit slope), -X is screen LEFT (west, anti-sun).
    let mut lit_sum = 0.0f32;
    let mut lit_n = 0u32;
    let mut shadow_sum = 0.0f32;
    let mut shadow_n = 0u32;
    for y in (H / 3)..(H * 3 / 4) {
        for x in (W / 2 + 3)..(W / 2 + 12) {
            let p = tex[(y * W + x) as usize];
            if p[3] >= 5.0 && p[3] <= 15.0 {
                lit_sum += luma(p);
                lit_n += 1;
            }
        }
        for x in (W / 2 - 12)..(W / 2 - 3) {
            let p = tex[(y * W + x) as usize];
            if p[3] >= 5.0 && p[3] <= 15.0 {
                shadow_sum += luma(p);
                shadow_n += 1;
            }
        }
    }
    assert!(
        lit_n >= 8 && shadow_n >= 8,
        "expected >=8 ridge samples per slope (lit={lit_n}, shadow={shadow_n})"
    );
    let lit_mean = lit_sum / lit_n as f32;
    let shadow_mean = shadow_sum / shadow_n as f32;
    let ratio = lit_mean / shadow_mean.max(1e-6);
    assert!(
        ratio > 1.8,
        "anti-sun slope must be darkened by self-shadow (lit={lit_mean:.4}, shadow={shadow_mean:.4}, ratio={ratio:.2})"
    );

    // Also verify 6-tap geometric cast shadow on a FLAT leeward plain (n = +Z, identical normal
    // on both sides of the screen): east-west wall at y = 90,000 with sun from +Y casts a
    // shadow south onto the flat plain at y = 60,000..85,000 while a sun-lit plain to the north
    // or without the wall stays bright.
    let gpu_cast = build_gpu(
        device,
        queue,
        table,
        move |[x, y]| {
            // High barrier on the east half (x > 0) at y = 90,000..115,000, flat plain elsewhere.
            // With sun from +Y (north, elevation 18 deg), the flat plain at y = 55,000..85,000
            // on x > 0 is cast-shadowed by the barrier, while x < 0 at the same distance is sunlit.
            let z = if x > 2_000 && (90_000..=115_000).contains(&y) {
                16_000
            } else {
                0
            };
            MacroSurface {
                solid_z: z,
                material: rock,
                liquid: None,
            }
        },
        [32, 32],
    );
    let cam_cast = Camera {
        position: Vec3::new(32.0, 32.0, 20_000.0),
        yaw: FRAC_PI_2,
        pitch: -0.28,
        vfov: 0.65,
    };
    frame.set_sky(Some(sky_with([0.0, 0.95, 0.31], 6360.0)));
    frame.render(&gpu_cast, &cam_cast, &light);
    let cast_tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );
    let mut flat_lit = 0.0f32;
    let mut flat_lit_n = 0u32;
    let mut flat_shd = 0.0f32;
    let mut flat_shd_n = 0u32;
    for y in (H / 3)..(H - 2) {
        for x in 4..(W / 2 - 4) {
            let p = cast_tex[(y * W + x) as usize];
            if p[3] >= 6.8 && p[3] <= 8.6 {
                flat_lit += luma(p);
                flat_lit_n += 1;
            }
        }
        for x in (W / 2 + 4)..(W - 4) {
            let p = cast_tex[(y * W + x) as usize];
            if p[3] >= 6.8 && p[3] <= 8.6 {
                flat_shd += luma(p);
                flat_shd_n += 1;
            }
        }
    }
    assert!(
        flat_lit_n >= 8 && flat_shd_n >= 8,
        "expected >=8 flat-plain samples on lit & cast-shadowed halves (lit={flat_lit_n}, shd={flat_shd_n})"
    );
    let cast_ratio = (flat_lit / flat_lit_n as f32) / (flat_shd / flat_shd_n as f32).max(1e-6);
    assert!(
        cast_ratio > 1.8,
        "6-tap heightfield sun self-shadow must darken flat leeward plain (lit={:.4}, shd={:.4}, ratio={cast_ratio:.2})",
        flat_lit / flat_lit_n as f32,
        flat_shd / flat_shd_n as f32
    );
}

fn check_water_beer_lambert_and_fresnel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    sand: MaterialId,
    water: MaterialId,
) {
    // Ocean at z = 200 (20 m): x < 0 has a 1 m shallow white-sand shelf (solid_z = 190),
    // x >= 0 has a 220 m deep basin (solid_z = -2000).
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |[x, _y]| {
            let bed_z = if x < 0 { 190 } else { -2_000 };
            MacroSurface {
                solid_z: bed_z,
                material: sand,
                liquid: Some((200, water)),
            }
        },
        [32, 32],
    );

    let light = LightSettings::at_eye();
    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(false, CloudQuality::Off));
    frame.set_clouds(None);
    frame.set_sky(Some(sky_with([0.25, -0.30, 0.92], 6360.0)));

    // Steep view (3 km altitude looking down at ~28 deg toward 5.5 km): low Fresnel so bed
    // transmittance dominates Beer-Lambert absorption.
    let cam_steep = Camera {
        position: Vec3::new(32.0, 32.0, 30_200.0),
        yaw: FRAC_PI_2,
        pitch: -0.48,
        vfov: 0.65,
    };
    frame.render(&gpu, &cam_steep, &light);
    let steep = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Looking +Y: x < 0 (shallow) is left half; x >= 0 (deep) is right half.
    let mut shallow_rgb = [0.0f32; 3];
    let mut shallow_n = 0u32;
    let mut deep_rgb = [0.0f32; 3];
    let mut deep_n = 0u32;
    for y in (H / 3)..(H * 2 / 3) {
        for x in (W / 6)..(W / 2 - 4) {
            let p = steep[(y * W + x) as usize];
            if p[3] >= 4.5 && p[3] <= 12.0 {
                for c in 0..3 {
                    shallow_rgb[c] += p[c];
                }
                shallow_n += 1;
            }
        }
        for x in (W / 2 + 4)..(W * 5 / 6) {
            let p = steep[(y * W + x) as usize];
            if p[3] >= 4.5 && p[3] <= 12.0 {
                for c in 0..3 {
                    deep_rgb[c] += p[c];
                }
                deep_n += 1;
            }
        }
    }
    assert!(
        shallow_n >= 16 && deep_n >= 16,
        "expected water skirt samples on both sides (shallow={shallow_n}, deep={deep_n})"
    );
    for c in 0..3 {
        shallow_rgb[c] /= shallow_n as f32;
        deep_rgb[c] /= deep_n as f32;
    }
    assert!(
        deep_rgb[0] < shallow_rgb[0] * 0.45,
        "deep water must strongly absorb red vs shallow sand bed (deep={deep_rgb:?}, shallow={shallow_rgb:?})"
    );
    let shallow_rb = shallow_rgb[0] / shallow_rgb[2].max(1e-6);
    let deep_rb = deep_rgb[0] / deep_rgb[2].max(1e-6);
    assert!(
        deep_rb < shallow_rb * 0.75,
        "Beer-Lambert must absorb red faster than blue (deep r/b={deep_rb:.3}, shallow r/b={shallow_rb:.3})"
    );

    // Grazing view (250 m altitude looking out to 10..15 km): dielectric Fresnel boosts sky
    // reflection well above steep deep-water radiance.
    let cam_grazing = Camera {
        position: Vec3::new(32.0, 32.0, 2_700.0),
        yaw: FRAC_PI_2,
        pitch: -0.025,
        vfov: 0.40,
    };
    frame.render(&gpu, &cam_grazing, &light);
    let grazing = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    let mut grazing_luma = 0.0f32;
    let mut grazing_n = 0u32;
    for y in 0..H {
        for x in (W / 2 + 4)..(W * 5 / 6) {
            let p = grazing[(y * W + x) as usize];
            if p[3] >= 8.0 && p[3] <= 16.0 {
                grazing_luma += luma(p);
                grazing_n += 1;
            }
        }
    }
    assert!(
        grazing_n >= 8,
        "expected grazing deep-water samples at 8..16 km (got {grazing_n})"
    );
    let grazing_mean = grazing_luma / grazing_n as f32;
    let steep_deep_luma = 0.2126 * deep_rgb[0] + 0.7152 * deep_rgb[1] + 0.0722 * deep_rgb[2];
    assert!(
        grazing_mean > steep_deep_luma * 2.0,
        "dielectric Fresnel must brighten grazing deep water with sky reflection (grazing={grazing_mean:.4}, steep={steep_deep_luma:.4})"
    );
}

fn check_aerial_monotone_convergence(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    rock: MaterialId,
) {
    // Flat dark plain at z = 0 extending across all 4 rings; viewed from 1.2 km up looking
    // gently downward so distance increases smoothly from ~4.5 km to ~18 km toward the horizon.
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |_| MacroSurface {
            solid_z: 0,
            material: rock,
            liquid: None,
        },
        [32, 32],
    );

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12_000.0),
        yaw: FRAC_PI_2,
        pitch: -0.14,
        vfov: 0.45,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(true, CloudQuality::Off));
    frame.set_clouds(None);
    let mut sky = sky_with([0.40, 0.60, 0.69], 6360.0);
    sky.haze = 2.0;
    frame.set_sky(Some(sky));
    frame.render(&gpu, &cam, &light);

    let tex = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Also render the exact horizon sky color (pre-exposed linear) from the rendered frame at
    // a pixel just above the horizon, and compare RGB distance from horizon sky across three
    // distance bands: [4.5, 6.5] km, [9.0, 12.0] km, [15.0, 19.5] km.
    let img = frame.read_rgba8();
    let mut sky_ref = [0.0f32; 3];
    let mut sky_n = 0u32;
    for x in (W / 4)..(W * 3 / 4) {
        let p = tex[x as usize];
        if p[3] == 0.0 {
            let off = (x as usize) * 4;
            for c in 0..3 {
                sky_ref[c] += (f32::from(img[off + c]) / 255.0).powf(2.2);
            }
            sky_n += 1;
        }
    }
    assert!(sky_n >= 8, "expected open horizon sky pixels on top row");
    for v in &mut sky_ref {
        *v /= sky_n as f32;
    }

    let band_mean = |lo_km: f32, hi_km: f32| -> ([f32; 3], u32) {
        let mut sum = [0.0f32; 3];
        let mut n = 0u32;
        for y in 0..H {
            for x in (W / 4)..(W * 3 / 4) {
                let p = tex[(y * W + x) as usize];
                if p[3] >= lo_km && p[3] <= hi_km {
                    for c in 0..3 {
                        sum[c] += p[c];
                    }
                    n += 1;
                }
            }
        }
        if n > 0 {
            for v in &mut sum {
                *v /= n as f32;
            }
        }
        (sum, n)
    };

    let (near_rgb, near_n) = band_mean(4.5, 6.5);
    let (mid_rgb, mid_n) = band_mean(9.0, 12.0);
    let (far_rgb, far_n) = band_mean(15.0, 19.5);
    assert!(
        near_n >= 8 && mid_n >= 8 && far_n >= 8,
        "expected samples in all three distance bands (near={near_n}, mid={mid_n}, far={far_n})"
    );

    let dist = |a: [f32; 3], b: [f32; 3]| -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let d_near = dist(near_rgb, sky_ref);
    let d_mid = dist(mid_rgb, sky_ref);
    let d_far = dist(far_rgb, sky_ref);
    assert!(
        d_near > d_mid && d_mid > d_far,
        "sky_aerial haze must converge monotonically toward horizon sky from 5->10->18 km (d_near={d_near:.4}, d_mid={d_mid:.4}, d_far={d_far:.4}; near={near_rgb:?}, mid={mid_rgb:?}, far={far_rgb:?}, sky={sky_ref:?})"
    );
}

fn check_cloud_bsm_hook(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    sand: MaterialId,
) {
    // Bright sand plain at z = 0 viewed at 2.2..3.4 km (inside the +-4.0 km cloud BSM span,
    // matching 5 cm voxel worlds where L5 hands off at 2.048 km).
    let gpu = build_gpu(
        device,
        queue,
        table,
        move |_| MacroSurface {
            solid_z: 0,
            material: sand,
            liquid: None,
        },
        [32, 32],
    );

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10_000.0),
        yaw: FRAC_PI_2,
        pitch: -0.34,
        vfov: 0.45,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, [256.0, 512.0, 1024.0, 2048.0, 4096.0, 20_480.0]);
    frame.set_sky(Some(sky_with([0.20, -0.20, 0.96], 6360.0)));

    // Clear sky (clouds off).
    frame.apply_settings(&skirt_settings(false, CloudQuality::Off));
    frame.set_clouds(None);
    frame.render(&gpu, &cam, &light);
    let clear = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    // Dense overcast cumulus casting Beer Shadow Map transmittance onto the skirt.
    frame.apply_settings(&skirt_settings(false, CloudQuality::Low));
    frame.set_clouds(Some(Clouds {
        coverage: 0.95,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam, &light);
    let cloudy = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );

    let mut clear_sum = 0.0f32;
    let mut cloudy_sum = 0.0f32;
    let mut n = 0u32;
    for y in (H / 4)..(H * 3 / 4) {
        for x in (W / 4)..(W * 3 / 4) {
            let c0 = clear[(y * W + x) as usize];
            let c1 = cloudy[(y * W + x) as usize];
            if c0[3] >= 2.2 && c0[3] <= 3.5 && c1[3] >= 2.2 && c1[3] <= 3.5 {
                clear_sum += luma(c0);
                cloudy_sum += luma(c1);
                n += 1;
            }
        }
    }
    assert!(n >= 16, "expected >=16 BSM-range skirt samples (got {n})");
    assert!(
        cloudy_sum < clear_sum * 0.85,
        "cloud_bsm hook must attenuate sunlit skirt under dense cumulus (clear={:.4}, cloudy={:.4})",
        clear_sum / n as f32,
        cloudy_sum / n as f32
    );
}

/// Plan 0202 Phase 3: bounded/indoor worlds whose `WorldSource::macro_surface` returns `None`
/// (`cave`-like `UniformSource` and `showcase`-like `FnSource`) allocate `0 B` of GPU skirt
/// textures/targets and record `0` `"far skirt"` dispatches. Must run first on a fresh `Frame`
/// before any outdoor `macro_surface = Some` world triggers lazy output allocation.
fn check_zero_cost_indoor_worlds(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    rock: MaterialId,
) {
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 40.0),
        yaw: FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.6,
    };
    let light = LightSettings::at_eye();
    frame.set_far_field(true, FAR_SWITCH_10CM);
    frame.apply_settings(&skirt_settings(true, CloudQuality::Off));
    frame.set_clouds(None);
    frame.set_sky(Some(sky_with([0.35, -0.45, 0.82], 6360.0)));

    // 1. Cave-like source (`UniformSource`, `macro_surface` returns `None`) attached through
    // `with_macro_surface_source` so `macro_surface_epoch() >= 1` exercises the live `None`
    // probe and `far_skirt_none` fast-path cache.
    let cave_src = Arc::new(UniformSource(rock));
    let cave_world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        cave_src.as_ref(),
        table,
    )
    .with_macro_surface_source(cave_src);
    assert!(
        cave_world.macro_surface_epoch() >= 1,
        "attached None source must bump macro_surface_epoch"
    );
    assert!(cave_world.macro_surface([0, 0], 160).is_none());
    let mut cave_gpu = GpuWorld::with_config(
        device,
        queue,
        small(MirrorWindow::Fixed(cave_world.extent())),
    );
    sync_now(&mut cave_gpu, &cave_world).expect("sync cave world");
    assert_eq!(cave_gpu.sync_far_skirt(&cave_world, [32, 32]), 0);
    // Second sync exercises the cached `far_skirt_none` early return.
    assert_eq!(cave_gpu.sync_far_skirt(&cave_world, [192, 32]), 0);
    frame.render(&cave_gpu, &cam, &light);
    assert_eq!(
        cave_gpu.far_skirt_bytes(),
        0,
        "cave world (macro_surface None) must allocate 0 B of skirt rings"
    );
    assert_eq!(
        far_skirt_bytes(frame),
        0,
        "cave world must allocate 0 B of frame skirt output"
    );
    assert_eq!(
        far_skirt_dispatches(frame),
        0,
        "cave world must record 0 far_skirt dispatches"
    );
    assert!(far_skirt_output(frame).is_none());

    // 2. Showcase-like bounded floor (`FnSource`, default unattached `epoch == 0` path).
    let showcase_src = FnSource(move |[_, _, z]: [i32; 3]| if z < 8 { rock } else { AIR });
    let showcase_world =
        World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &showcase_src, table);
    assert_eq!(showcase_world.macro_surface_epoch(), 0);
    assert!(showcase_world.macro_surface([0, 0], 160).is_none());
    let mut showcase_gpu = GpuWorld::with_config(
        device,
        queue,
        small(MirrorWindow::Fixed(showcase_world.extent())),
    );
    sync_now(&mut showcase_gpu, &showcase_world).expect("sync showcase world");
    showcase_gpu.sync_far_skirt(&showcase_world, [32, 32]);
    frame.render(&showcase_gpu, &cam, &light);
    assert_eq!(
        showcase_gpu.far_skirt_bytes(),
        0,
        "showcase world (macro_surface None) must allocate 0 B of skirt rings"
    );
    assert_eq!(
        far_skirt_bytes(frame),
        0,
        "showcase world must allocate 0 B of frame skirt output"
    );
    assert_eq!(
        far_skirt_dispatches(frame),
        0,
        "showcase world must record 0 far_skirt dispatches"
    );
    assert!(far_skirt_output(frame).is_none());
}

/// Builds a flat `L5` clip chunk (`level 5`, `32`-voxel cells -> `z in [0, 2048)`):
/// solid `mat` over `b[2] == 0` (`z in [0, 256)`, top face `z = 256.0`), or when `water` is
/// `Some`, `mat` bed over `b[2] == 0` (`z in [0, 256)`) and `water` over `b[2] == 1`
/// (`z in [256, 512)`, depth `256` voxels — exact `depth_code = 200`, top face `z = 512.0`).
/// Uses `Brick::Uniform` bricks so lavapipe debug builds mesh `L5` slabs in microseconds.
fn make_l5_slab_clip(mat: MaterialId, water: Option<MaterialId>) -> Arc<ClipChunk> {
    let mut chunk = Chunk::uniform(AIR);
    for slot in 0..CHUNK_BRICKS {
        let b = brick_of_slot(slot);
        if b[2] == 0 {
            chunk.set_brick(slot, Brick::Uniform(mat));
        } else if b[2] == 1
            && let Some(w) = water
        {
            chunk.set_brick(slot, Brick::Uniform(w));
        }
    }
    Arc::new(ClipChunk::Cells(Box::new(chunk)))
}

struct ContinuityCase {
    label: &'static str,
    voxel_size: f32,
    solid_mat: MaterialId,
    water_mat: Option<MaterialId>,
}

/// Plan 0202 Phase 3: verifies `0` sky-gap pixels and `<= 0.025` linear luma step across the
/// real `L5 -> skirt` join at `far_limit` (`4.096 km` at `10 cm`, `2.048 km` at `5 cm`) on both
/// land and `LIQUID` water horizons.
fn check_l5_to_skirt_continuity(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    case: ContinuityCase,
) {
    let ContinuityCase {
        label,
        voxel_size,
        solid_mat,
        water_mat,
    } = case;
    let (surface, surf_top_z) = match water_mat {
        Some(w) => (
            MacroSurface {
                solid_z: 255,
                material: solid_mat,
                liquid: Some((511, w)),
            },
            512.0_f32,
        ),
        None => (
            MacroSurface {
                solid_z: 255,
                material: solid_mat,
                liquid: None,
            },
            256.0_f32,
        ),
    };
    let src = Arc::new(SkirtOnlySource {
        f: move |_| surface,
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), src.as_ref(), table)
        .with_voxel_size(voxel_size)
        .with_macro_surface_source(src);

    // Populate a narrow frustum strip of real L5 clip chunks (`2048`-voxel stride) straddling
    // `far_limit = 40,960` (`cy = 16..=20`, `cx = -2..=1` covers `x in [-4096, +4096)` across
    // `W/4..3W/4`), plus `Uniform(AIR)` along the sightline above/in front so `far_haze_walk` sees
    // resident air rather than absent chunks.
    let slab = make_l5_slab_clip(solid_mat, water_mat);
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    for cz in 0..=4 {
        for cy in 0..=20 {
            for cx in -2..=1 {
                let c = if cz == 0 && cy >= 16 {
                    Arc::clone(&slab)
                } else {
                    Arc::clone(&air_clip)
                };
                world.insert_clip(ClipCoord::new(5, [cx, cy, cz]), c);
            }
        }
    }

    let switch_t = [256.0_f32, 512.0, 1024.0, 2048.0, 32_000.0, 40_960.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()));
    cfg.budget_bytes = 8 << 20;
    cfg.clip_window = 21;
    cfg.clip_records = 128;
    cfg.clip_quads = 8_192;
    cfg.sync_budget_time = None;
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 0]));
    gpu.set_far(5, switch_t);
    sync_now(&mut gpu, &world).expect("sync L5 continuity world");
    gpu.sync_far_skirt(&world, [32, 32]);

    // Camera elevated `8,000` voxels above the surface (`800 m` at `10 cm`, `400 m` at `5 cm`)
    // looking north at `pitch = -0.195 rad` so `far_limit = 40,960` falls right across the middle
    // rows of the viewport (`L5` in lower rows, `FarSkirt` in upper rows).
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, surf_top_z + 8_000.0),
        yaw: FRAC_PI_2,
        pitch: -0.195,
        vfov: 0.24,
    };
    let light = LightSettings::at_eye();

    frame.set_far_field(true, switch_t);
    frame.apply_settings(&skirt_settings(true, CloudQuality::Off));
    frame.set_clouds(None);
    frame.set_sky(Some(sky_with([0.35, -0.45, 0.82], 6360.0)));
    frame.render(&gpu, &cam, &light);

    let hits = read_rgba32f(device, queue, hit_positions(frame));
    let skirt = read_rgba16f(
        device,
        queue,
        far_skirt_output(frame).expect("far skirt output allocated"),
    );
    let rgba = frame.read_rgba8();

    let linear_luma = |x: u32, y: u32| -> f32 {
        let off = ((y * W + x) as usize) * 4;
        let r = (f32::from(rgba[off]) / 255.0).powf(2.2);
        let g = (f32::from(rgba[off + 1]) / 255.0).powf(2.2);
        let b = (f32::from(rgba[off + 2]) / 255.0).powf(2.2);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };

    let mut joins = 0u32;
    let mut sky_gaps = 0u32;
    let mut max_step = 0.0f32;
    for x in (W / 4)..(W * 3 / 4) {
        let mut first_skirt: Option<u32> = None;
        let mut last_l5: Option<u32> = None;
        let mut join_y: Option<u32> = None;
        for y in 0..H {
            let idx = (y * W + x) as usize;
            let is_l5 = hits[idx][3] < 1.0e30;
            let is_skirt = !is_l5 && skirt[idx][3] > 0.0;
            if is_skirt && first_skirt.is_none() {
                first_skirt = Some(y);
            }
            if is_l5 {
                last_l5 = Some(y);
            }
            if y > 0 && is_l5 {
                let prev = ((y - 1) * W + x) as usize;
                let prev_l5 = hits[prev][3] < 1.0e30;
                let prev_skirt = !prev_l5 && skirt[prev][3] > 0.0;
                if prev_skirt && join_y.is_none() {
                    join_y = Some(y);
                }
            }
        }
        if let (Some(y0), Some(y1)) = (first_skirt, last_l5) {
            for y in y0..=y1 {
                let idx = (y * W + x) as usize;
                if hits[idx][3] >= 1.0e30 && skirt[idx][3] <= 0.0 {
                    sky_gaps += 1;
                }
            }
        }
        if let Some(jy) = join_y {
            let l_skirt = linear_luma(x, jy - 1);
            let l_l5 = linear_luma(x, jy);
            max_step = max_step.max((l_l5 - l_skirt).abs());
            joins += 1;
        }
    }

    let l5_total = hits.iter().filter(|h| h[3] < 1.0e30).count();
    let skirt_total = skirt.iter().filter(|s| s[3] > 0.0).count();
    let drawn = frame.far_raster_reading();
    assert!(
        joins >= W / 4,
        "{label}: expected L5 -> skirt join across center columns (found {joins}, l5_total={l5_total}, skirt_total={skirt_total}, drawn={drawn:?})"
    );
    assert_eq!(
        sky_gaps, 0,
        "{label}: found {sky_gaps} sky-gap pixels across L5 -> skirt join"
    );
    assert!(
        max_step <= 0.025,
        "{label}: linear luma step across L5 -> skirt join exceeded 0.025 (max_step={max_step:.4})"
    );
}

#[test]
fn far_skirt_indoor_and_steep_peak() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_zero_cost_indoor_worlds(&device, &queue, &mut frame, &table, rock);
    check_steep_tall_peak_at_far_limit(&device, &queue, &mut frame, &table, rock);
}

#[test]
fn far_skirt_curvature() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_distant_ridge_finite_and_curvature(&device, &queue, &mut frame, &table, rock);
}

#[test]
fn far_skirt_self_shadow() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_self_shadow_anti_sun_slope(&device, &queue, &mut frame, &table, rock);
}

#[test]
fn far_skirt_water_optics() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, _rock, sand, water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_water_beer_lambert_and_fresnel(&device, &queue, &mut frame, &table, sand, water);
}

#[test]
fn far_skirt_aerial() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_aerial_monotone_convergence(&device, &queue, &mut frame, &table, rock);
}

#[test]
fn far_skirt_cloud_bsm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, _rock, sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_cloud_bsm_hook(&device, &queue, &mut frame, &table, sand);
}

#[test]
fn far_skirt_l5_land_10cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_l5_to_skirt_continuity(
        &device,
        &queue,
        &mut frame,
        &table,
        ContinuityCase {
            label: "land 10cm",
            voxel_size: 0.10,
            solid_mat: rock,
            water_mat: None,
        },
    );
}

#[test]
fn far_skirt_l5_water_10cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, _rock, sand, water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_l5_to_skirt_continuity(
        &device,
        &queue,
        &mut frame,
        &table,
        ContinuityCase {
            label: "water 10cm",
            voxel_size: 0.10,
            solid_mat: sand,
            water_mat: Some(water),
        },
    );
}

#[test]
fn far_skirt_l5_land_5cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, rock, _sand, _water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_l5_to_skirt_continuity(
        &device,
        &queue,
        &mut frame,
        &table,
        ContinuityCase {
            label: "land 5cm",
            voxel_size: 0.05,
            solid_mat: rock,
            water_mat: None,
        },
    );
}

#[test]
fn far_skirt_l5_water_5cm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (table, _rock, sand, water) = skirt_materials();
    let mut frame = Frame::new(&device, &queue, W, H);
    check_l5_to_skirt_continuity(
        &device,
        &queue,
        &mut frame,
        &table,
        ContinuityCase {
            label: "water 5cm",
            voxel_size: 0.05,
            solid_mat: sand,
            water_mat: Some(water),
        },
    );
}
