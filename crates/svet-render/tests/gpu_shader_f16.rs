//! GPU parity and cache-isolation tests for capability-driven `Features::SHADER_F16` (`alias hf`,
//! ADR-0088, Plan 0110 Phase 2).
//!
//! Renders an outdoor lit scene (sky, sun, mist, shadows, point light, bright emissives up to
//! 25 000 radiance + glossy metal, full bloom chain `bloom_threshold`/`bloom_down`/`bloom_up`/
//! `bloom_add`, a-trous, composite, and tone map) on both an `f32`-only device (`SHADER_F16`
//! omitted -> `alias hf = f32;`) and an `f16`-enabled device (`SHADER_F16` enabled ->
//! `enable f16; alias hf = f16;`) on the same adapter, asserting:
//! - all bloom passes (`bloom threshold`, `bloom down`, `bloom up`) execute on both devices,
//! - `0` `NaN`/`Inf` texels across active HDR `rgba16float` pass outputs (including bloom),
//! - post-tonemap `SSIM >= 0.99`,
//! - post-tonemap per-channel pixel delta `<= 2` (`<= 2/255`),
//! - `ShaderCache` refuses cross-precision blobs with `CacheStatus::Cold(ColdReason::Key)`.

use svet_render::glam::Vec3;
use svet_render::sky::{Body, Mist, Sky};
use svet_render::test_support::{
    FrameSetters, any_adapter, device_on_uncached, device_on_with_f16, pool_bytes_for, sync_now,
};
use svet_render::{
    CacheStatus, Camera, ColdReason, Frame, GpuWorld, GpuWorldConfig, Light, LightSettings,
    MirrorWindow, ShaderCache, ThreadPlan, debug,
    exposure::Exposure,
    settings::{Fsr2Settings, Lighting, UpscalerKind},
    wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

const WIDTH: u32 = 48;
const HEIGHT: u32 = 32;

/// Mean SSIM over Rec. 709 luma on non-overlapping 8x8 windows (`K1 = 0.01`, `K2 = 0.03`,
/// `L = 255`), matching `flythrough::test_support::ssim`.
fn ssim(a: &[u8], b: &[u8], w: u32) -> f64 {
    assert_eq!(a.len(), b.len());
    let (w, h) = (w as usize, a.len() / 4 / w as usize);
    let luma =
        |p: &[u8]| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut sum, mut n) = (0.0, 0usize);
    for wy in (0..h - h % 8).step_by(8) {
        for wx in (0..w - w % 8).step_by(8) {
            let (mut ma, mut mb, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for y in wy..wy + 8 {
                for x in wx..wx + 8 {
                    let i = 4 * (y * w + x);
                    let (p, q) = (luma(&a[i..i + 4]), luma(&b[i..i + 4]));
                    (ma, mb) = (ma + p, mb + q);
                    (aa, bb, ab) = (aa + p * p, bb + q * q, ab + p * q);
                }
            }
            let k = 64.0;
            let (ma, mb) = (ma / k, mb / k);
            let (va, vb, cov) = (aa / k - ma * ma, bb / k - mb * mb, ab / k - ma * mb);
            sum += ((2.0 * ma * mb + c1) * (2.0 * cov + c2))
                / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            n += 1;
        }
    }
    sum / n.max(1) as f64
}

fn outdoor_lit_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.46, 0.43, 0.39],
        roughness: 0.72,
        ..Material::named("stone")
    });
    let gloss = table.push(Material {
        albedo: [0.75, 0.72, 0.68],
        roughness: 0.18,
        metallic: 0.85,
        ..Material::named("gloss")
    });
    let glow = table.push(Material {
        albedo: [0.98, 0.72, 0.35],
        emission: [12.0, 6.5, 2.0],
        ..Material::named("glow")
    });
    let spark = table.push(Material {
        albedo: [1.0, 1.0, 1.0],
        emission: [25_000.0, 25_000.0, 25_000.0],
        ..Material::named("spark")
    });
    let source = FnSource(move |v: [i32; 3]| {
        if v[2] < 8 {
            return stone;
        }
        // Stepped cliff wall casting shadows + dark/bright gradient.
        if v[0] >= 46 && v[2] < 24 + ((v[1] / 6) & 3) * 3 {
            if v[0] == 46 && v[1] >= 28 && v[1] <= 34 && v[2] >= 16 && v[2] <= 21 {
                return gloss;
            }
            if v[0] == 46 && v[1] == 23 && v[2] == 15 {
                return spark;
            }
            if v[0] == 46 && v[1] >= 22 && v[1] <= 24 && v[2] >= 14 && v[2] <= 16 {
                return glow;
            }
            return stone;
        }
        // Side overhang for dark shadow gradients.
        if v[1] < 18 && v[0] >= 24 && v[2] < 22 {
            return stone;
        }
        AIR
    });
    World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &source, &table)
}

fn count_non_finite_rgba16f(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
) -> usize {
    debug::read_rgba16f(device, queue, tex)
        .into_iter()
        .filter(|px| px.iter().any(|c| !c.is_finite()))
        .count()
}

struct RenderOutcome {
    rgba8: Vec<u8>,
    non_finite: usize,
    has_f16: bool,
}

fn render_on(adapter: &wgpu::Adapter, world: &World, shader_f16: bool) -> RenderOutcome {
    let (device, queue) = device_on_with_f16(
        adapter,
        pool_bytes_for(world),
        wgpu::Features::empty(),
        shader_f16,
    );
    let has_f16 = device.features().contains(wgpu::Features::SHADER_F16);
    if shader_f16 && adapter.features().contains(wgpu::Features::SHADER_F16) {
        assert!(has_f16, "SHADER_F16 requested on supporting adapter");
    } else {
        assert!(!has_f16, "f32-only device must not enable SHADER_F16");
    }

    let cfg = GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()));
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    sync_now(&mut gpu, world).expect("mirror sync");

    let threads = ThreadPlan {
        pipelines: 4,
        ..ThreadPlan::here(None)
    };
    let mut frame = Frame::with_threads(&device, &queue, [WIDTH, HEIGHT], [WIDTH, HEIGHT], threads);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(0.01),
        ..Lighting::default()
    });
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    if let Some(fsr) = frame.fsr2_mut() {
        fsr.set_bypass(true);
    }
    frame.set_bloom_levels(3);
    frame.set_bloom_threshold(0.6);
    frame.set_bloom_knee(0.4);
    frame.set_bloom_strength(0.25);

    let sun = Vec3::new(0.45, 0.25, 0.85).normalize().to_array();
    let moon = sun.map(|c| -c);
    let mut sky = Sky::new(Body::sun(sun), Body::moon(moon));
    sky.mist = Mist {
        density_per_km: 8.0,
        falloff_m: 12.0,
        base_m: 0.0,
        g: 0.6,
    };
    frame.set_sky(Some(sky));
    frame.set_sky_multiscatter(false);

    let cam = Camera {
        position: Vec3::new(10.0, 32.0, 17.5),
        yaw: 0.0,
        pitch: -0.08,
        vfov: 65f32.to_radians(),
    };
    let mut point = Light::point([36.0, 26.0, 18.0], 140.0);
    point.color = [1.0, 0.82, 0.55];
    frame.set_lights(&[point]);
    let light = LightSettings::default();

    frame.render_once(&gpu, &cam, &light);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");

    let bloom = frame.bloom().expect("bloom chain active");
    assert_eq!(
        bloom.dispatched(),
        ["bloom threshold", "bloom down", "bloom up"],
        "all three bloom stages must execute"
    );

    let mut non_finite = 0usize;
    for tex in [
        debug::irradiance(&frame),
        debug::direct(&frame),
        debug::filtered(&frame),
    ] {
        non_finite += count_non_finite_rgba16f(&device, &queue, tex);
    }
    let bloom_out = bloom.output().expect("bloom output texture");
    non_finite += count_non_finite_rgba16f(&device, &queue, bloom_out);

    RenderOutcome {
        rgba8: frame.read_rgba8(),
        non_finite,
        has_f16,
    }
}

/// Comparing an `f32`-only device against a `SHADER_F16` device on the same adapter across an
/// outdoor lit scene with sky, mist, water, bloom, shadows and glossy/high-radiance emissive
/// surfaces maintains `SSIM >= 0.99`, max post-tonemap delta `<= 2/255`, and `0` `NaN`/`Inf`
/// texels.
#[test]
fn f16_matches_f32_within_ssim_and_pixel_delta_with_zero_non_finite() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let world = outdoor_lit_world();
    let (f32_out, f16_out) = std::thread::scope(|s| {
        let a = s.spawn(|| render_on(&adapter, &world, false));
        let b = s.spawn(|| render_on(&adapter, &world, true));
        (a.join().expect("f32 render"), b.join().expect("f16 render"))
    });

    assert!(!f32_out.has_f16);
    if adapter.features().contains(wgpu::Features::SHADER_F16) {
        assert!(f16_out.has_f16);
    }
    assert_eq!(f32_out.non_finite, 0, "f32 HDR targets hold NaN/Inf");
    assert_eq!(f16_out.non_finite, 0, "f16 HDR targets hold NaN/Inf");

    let score = ssim(&f32_out.rgba8, &f16_out.rgba8, WIDTH);
    let mut max_delta = 0u8;
    let mut over_two = 0usize;
    for (a, b) in f32_out
        .rgba8
        .chunks_exact(4)
        .zip(f16_out.rgba8.chunks_exact(4))
    {
        let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
        max_delta = max_delta.max(d);
        if d > 2 {
            over_two += 1;
        }
    }
    println!(
        "gpu_shader_f16 ({}, f16={}): SSIM = {score:.6}, max_delta = {max_delta}/255, pixels > 2/255 = {over_two}",
        adapter.get_info().name,
        f16_out.has_f16
    );
    assert!(
        score >= 0.99,
        "f16 vs f32 SSIM {score:.6} fell below 0.99 (max_delta = {max_delta}/255)"
    );
    assert!(
        max_delta <= 2,
        "f16 vs f32 max post-tonemap delta {max_delta}/255 exceeded 2/255 ({over_two} pixels > 2)"
    );
}

/// `ShaderCache` keys `SHADER_F16` into its envelope hash (ADR-0088, ADR-0150): opening an
/// `f16` cache envelope on an `f32`-only device on the same adapter returns
/// `CacheStatus::Cold(ColdReason::Key)` and never shares pipeline blobs across precisions.
#[test]
fn shader_cache_isolates_f32_and_f16_devices_on_same_adapter() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let supports_cache = adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
        && wgpu::util::pipeline_cache_key(&adapter.get_info()).is_some();
    let supports_f16 = adapter.features().contains(wgpu::Features::SHADER_F16);
    if !supports_cache || !supports_f16 {
        return;
    }

    let wanted = ShaderCache::wanted_features(&adapter);
    let (dev_f16, _q_f16) =
        device_on_uncached(&adapter, 16 << 20, wanted | wgpu::Features::SHADER_F16);
    let cache_f16 = ShaderCache::open(&adapter, &dev_f16, None);
    let bytes_f16 = cache_f16
        .bytes()
        .expect("f16 cache produces envelope bytes");
    drop(cache_f16);

    let (dev_f32, _q_f32) = device_on_uncached(&adapter, 16 << 20, wanted);
    assert!(!dev_f32.features().contains(wgpu::Features::SHADER_F16));
    let cross = ShaderCache::open(&adapter, &dev_f32, Some(&bytes_f16));
    assert_eq!(
        cross.status(),
        CacheStatus::Cold(ColdReason::Key),
        "f16 ShaderCache bytes must be rejected as Cold(Key) on an f32-only device"
    );
}
