//! GPU tests for volumetric clouds, cirrus and the Beer Shadow Map (`ADR-0030`, `Plan 0187`).

mod support;

use support::{device, small, sync_now};
use svet_render::debug::{
    aerial_volume, cloud_bsm, cloud_frame, cloud_noise_base, cloud_noise_detail, hit_positions,
    read_buffer, read_rgba8, read_rgba16f, read_rgba32f, set_clouds_every_pixel, sky_irradiance,
};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, FRAME_PASSES, Frame, GpuWorld, LightSettings, MirrorWindow,
    PassTimer, Profile, RenderSettings, VolumetricQuality,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, RenderScale, ToneMap, UpscalerChoice, WaterReflection},
    wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, LiquidOptics, Material, MaterialTable, World};

const W: u32 = 64;
const H: u32 = 48;

fn small_gpu(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::with_config(device, queue, small(MirrorWindow::Fixed(world.extent())));
    sync_now(&mut gpu, world).expect("sync small test world");
    gpu
}

fn flat_floor_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.45, 0.43, 0.40],
        ..Material::named("stone")
    });
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| if z < 8 { stone } else { AIR }),
        &table,
    )
}

fn sunlit_sky() -> Sky {
    let sun_dir = Vec3::new(0.45, 0.25, 0.86).normalize().to_array();
    let moon_dir = sun_dir.map(|c| -c);
    Sky::new(Body::sun(sun_dir), Body::moon(moon_dir))
}

fn base_settings(clouds: CloudQuality, exposure: f32) -> RenderSettings {
    RenderSettings {
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        clouds,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(exposure),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

fn sky_and_floor_camera() -> Camera {
    Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.42,
        vfov: 1.25,
    }
}

fn mean_luma(rgba: &[u8]) -> f64 {
    let mut sum = 0.0;
    let mut n = 0usize;
    for px in rgba.chunks_exact(4) {
        let r = f64::from(px[0]) / 255.0;
        let g = f64::from(px[1]) / 255.0;
        let b = f64::from(px[2]) / 255.0;
        sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        n += 1;
    }
    sum / (n.max(1) as f64)
}

fn check_off_zero_bytes_and_pixels(frame: &mut Frame, gpu: &GpuWorld, sky: Sky) {
    let cam = sky_and_floor_camera();
    let light = LightSettings::at_eye();

    frame.apply_settings(&base_settings(CloudQuality::Off, 0.006));
    frame.set_sky(Some(sky));
    frame.set_clouds(None);
    let bytes_without = frame.frame_bytes();
    frame.render(gpu, &cam, &light);
    let img_without = frame.read_rgba8();

    frame.set_clouds(Some(Clouds::default()));
    frame.render(gpu, &cam, &light);
    let bytes_off = frame.frame_bytes();
    let img_off = frame.read_rgba8();

    assert_eq!(
        bytes_off, bytes_without,
        "CloudQuality::Off must allocate 0 B of cloud textures"
    );
    assert!(
        cloud_noise_base(frame).is_none() && cloud_noise_detail(frame).is_none(),
        "CloudQuality::Off must not allocate 3D noise textures"
    );
    assert_eq!(
        img_off, img_without,
        "CloudQuality::Off must change 0 pixels vs baseline"
    );
}

fn check_cirrus_brightens_zenith_and_preserves_foreground(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    sky: Sky,
) {
    let cam = sky_and_floor_camera();
    let light = LightSettings::at_eye();

    frame.apply_settings(&base_settings(CloudQuality::Medium, 0.008));
    frame.set_sky(Some(sky));

    frame.set_clouds(Some(Clouds {
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let clear_img = frame.read_rgba8();
    let hits = read_rgba32f(device, queue, hit_positions(frame));

    frame.set_clouds(Some(Clouds {
        coverage: 0.0,
        cirrus_coverage: 0.6,
        cirrus_optical_depth: 0.45,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let cirrus_img = frame.read_rgba8();

    let mut fg_count = 0usize;
    let mut fg_diff = 0usize;
    let mut sky_count = 0usize;
    let mut sky_brighter = 0usize;
    let mut clear_sky_px = Vec::new();
    let mut cirrus_sky_px = Vec::new();

    for i in 0..(W * H) as usize {
        let a = &clear_img[4 * i..4 * i + 4];
        let b = &cirrus_img[4 * i..4 * i + 4];
        if hits[i][3] < 1.0e30 {
            fg_count += 1;
            if a != b {
                fg_diff += 1;
            }
        } else {
            sky_count += 1;
            clear_sky_px.extend_from_slice(a);
            cirrus_sky_px.extend_from_slice(b);
            let la = u16::from(a[0]) + u16::from(a[1]) + u16::from(a[2]);
            let lb = u16::from(b[0]) + u16::from(b[1]) + u16::from(b[2]);
            if lb > la {
                sky_brighter += 1;
            }
        }
    }

    assert!(
        fg_count > 100,
        "expected foreground terrain pixels, got {fg_count}"
    );
    assert_eq!(
        fg_diff, 0,
        "cirrus must leave all {fg_count} foreground terrain pixels bit-identical"
    );
    assert!(
        sky_count > 100,
        "expected zenith sky pixels, got {sky_count}"
    );
    let clear_luma = mean_luma(&clear_sky_px);
    let cirrus_luma = mean_luma(&cirrus_sky_px);
    assert!(
        cirrus_luma > clear_luma + 0.01 && sky_brighter > sky_count / 5,
        "expected cirrus_coverage=0.6 to brighten sunlit sky streaks: clear={clear_luma:.4}, cirrus={cirrus_luma:.4}, brighter={sky_brighter}/{sky_count}"
    );
}

fn check_noise_bake_non_degenerate_and_deterministic(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    sky: Sky,
) {
    let cam = sky_and_floor_camera();
    let light = LightSettings::at_eye();

    frame.apply_settings(&base_settings(CloudQuality::Medium, 0.006));
    frame.set_sky(Some(sky));

    let mut bake_seed = |seed: u32| -> (Vec<u8>, Vec<u8>, u64) {
        frame.set_clouds(Some(Clouds {
            seed,
            ..Clouds::default()
        }));
        frame.render(gpu, &cam, &light);
        let base_tex = cloud_noise_base(frame).expect("base 3D noise baked");
        let detail_tex = cloud_noise_detail(frame).expect("detail 3D noise baked");
        let base_bytes = read_rgba8(device, queue, base_tex);
        let detail_bytes = read_rgba8(device, queue, detail_tex);
        (base_bytes, detail_bytes, frame.frame_bytes())
    };

    let (base_a, detail_a, bytes_a) = bake_seed(7);
    let (base_b, detail_b, _) = bake_seed(99);
    let (base_a2, detail_a2, _) = bake_seed(7);

    assert_eq!(base_a.len(), 128 * 128 * 128 * 4);
    assert_eq!(detail_a.len(), 32 * 32 * 32 * 4);
    assert_eq!(
        base_a, base_a2,
        "base 3D noise must be deterministic per seed"
    );
    assert_eq!(
        detail_a, detail_a2,
        "detail 3D noise must be deterministic per seed"
    );
    assert_ne!(
        base_a, base_b,
        "different seeds must produce distinct base noise"
    );
    assert_ne!(
        detail_a, detail_b,
        "different seeds must produce distinct detail noise"
    );
    assert!(
        bytes_a > 9_000_000,
        "noise volumes accounted in frame_bytes"
    );

    for (label, data) in [("base", &base_a), ("detail", &detail_a)] {
        let stride = if data.len() > 256 * 1024 { 17 } else { 1 };
        let mut lo = [u8::MAX; 4];
        let mut hi = [0u8; 4];
        let mut sum = [0u64; 4];
        let mut count = 0u64;
        for texel in data.chunks_exact(4).step_by(stride) {
            for ch in 0..4 {
                let v = texel[ch];
                lo[ch] = lo[ch].min(v);
                hi[ch] = hi[ch].max(v);
                sum[ch] += u64::from(v);
            }
            count += 1;
        }
        for ch in 0..4 {
            let mean = sum[ch] as f64 / count as f64;
            assert!(
                hi[ch] > lo[ch] + 60 && mean > 20.0 && mean < 240.0,
                "{label} channel {ch} degenerate: lo={}, hi={}, mean={mean:.1}",
                lo[ch],
                hi[ch]
            );
        }
    }
}

#[test]
fn clouds_phase1_off_and_cirrus() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);

    check_off_zero_bytes_and_pixels(&mut frame, &gpu, sky);
    check_cirrus_brightens_zenith_and_preserves_foreground(&device, &queue, &mut frame, &gpu, sky);
}

#[test]
fn clouds_phase1_noise_bake() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    // Sun below horizon skips unrelated `cloud_bsm` dispatches while still running the
    // `128^3` + `32^3` noise bake (`cloud_noise` depends solely on `seed`).
    let sky = Sky::new(Body::sun([1.0, 0.0, -0.3]), Body::moon([-1.0, 0.0, -0.3]));
    let mut frame = Frame::new(&device, &queue, W, H);

    check_noise_bake_non_degenerate_and_deterministic(&device, &queue, &mut frame, &gpu, sky);
}

fn flat_lake_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.12, 0.14, 0.15],
        ..Material::named("stone")
    });
    let water = table.push(Material::liquid(
        "water",
        LiquidOptics {
            ior: 1.333,
            absorption_m: [0.95, 0.55, 0.38],
            scattering_m: 0.02,
            wave_scale: 0.0,
        },
    ));
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| {
            if z < 2 {
                stone
            } else if z < 12 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
}

fn read_esky_plus_z(device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) -> [f32; 3] {
    let bytes = read_buffer(device, queue, sky_irradiance(frame), 0, 6 * 16);
    let vals: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
    [vals[5][0], vals[5][1], vals[5][2]]
}

fn check_cumulus_finite_and_deterministic(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    sky: Sky,
) {
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 14.0),
        yaw: 0.0,
        pitch: 0.65,
        vfov: 1.25,
    };
    let light = LightSettings::at_eye();
    frame.apply_settings(&base_settings(CloudQuality::Low, 0.0012));
    frame.set_sky(Some(sky));
    set_clouds_every_pixel(frame, true);

    let cfg = Clouds {
        seed: 7,
        coverage: 0.6,
        cirrus_coverage: 0.0,
        time_s: 0.0,
        ..Clouds::default()
    };
    frame.set_clouds(Some(cfg));
    frame.render(gpu, &cam, &light);
    let img1 = frame.read_rgba8();
    let cf_tex = cloud_frame(frame).expect("cloud_frame allocated");
    let cf = read_rgba16f(device, queue, cf_tex);
    let mut opaque_count = 0usize;
    let mut lit_sum = 0.0f64;
    for px in &cf {
        for &ch in px {
            assert!(ch.is_finite(), "non-finite cloud_frame texel: {px:?}");
        }
        if px[3] < 0.92 {
            opaque_count += 1;
            lit_sum +=
                0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2]);
        }
    }
    assert!(
        opaque_count > cf.len() / 12,
        "expected lit cumulus over sky misses, got {opaque_count}/{}",
        cf.len()
    );
    let mean_lit = lit_sum / (opaque_count as f64);
    assert!(
        mean_lit > 1.0,
        "expected positive lit cumulus radiance, got {mean_lit:.4}"
    );

    // Second render at identical (seed, time) must be bit-identical.
    frame.render(gpu, &cam, &light);
    let img2 = frame.read_rgba8();
    assert_eq!(
        img1, img2,
        "cumulus output must be deterministic across repeated frames"
    );

    // Exercise 2x2 temporal reconstruction path across 2 frames (cold + hist_valid): 0 NaN/Inf.
    set_clouds_every_pixel(frame, false);
    frame.set_clouds(Some(cfg));
    for _ in 0..2 {
        frame.render_once(gpu, &cam, &light);
    }
    let cf = read_rgba16f(device, queue, cloud_frame(frame).expect("cloud_frame"));
    for px in &cf {
        assert!(
            px.iter().all(|c| c.is_finite()),
            "non-finite 2x2 reconstructed texel: {px:?}"
        );
    }
}

fn check_cloud_sky_shifts_esky_under_overcast(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    sky: Sky,
) {
    let cam = sky_and_floor_camera();
    let light = LightSettings::at_eye();
    frame.apply_settings(&base_settings(CloudQuality::Low, 0.0012));
    frame.set_sky(Some(sky));

    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let esky_clear = read_esky_plus_z(device, queue, frame);

    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.95,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let esky_overcast = read_esky_plus_z(device, queue, frame);

    assert!(
        esky_overcast.iter().all(|v| v.is_finite() && *v > 0.0),
        "overcast E_sky[+z] must be finite and positive: {esky_overcast:?}"
    );
    let y_clear = 0.2126 * esky_clear[0] + 0.7152 * esky_clear[1] + 0.0722 * esky_clear[2];
    let y_overcast =
        0.2126 * esky_overcast[0] + 0.7152 * esky_overcast[1] + 0.0722 * esky_overcast[2];
    let rel_shift = (y_overcast - y_clear).abs() / y_clear.max(1e-5);
    assert!(
        rel_shift > 0.05,
        "expected overcast cloud_sky to shift E_sky[+z]: clear={esky_clear:?} (Y={y_clear:.2}), overcast={esky_overcast:?} (Y={y_overcast:.2}), shift={rel_shift:.3}"
    );
}

fn check_water_reflects_cloud_modulation(frame: &mut Frame, gpu: &GpuWorld, sky: Sky) {
    let cam = Camera {
        position: Vec3::new(8.0, 32.0, 14.0),
        yaw: 0.0,
        pitch: -0.14,
        vfov: 1.10,
    };
    let light = LightSettings::at_eye();
    let mut s = base_settings(CloudQuality::Low, 0.008);
    s.water_reflection = WaterReflection::Sky;
    frame.apply_settings(&s);
    frame.set_sky(Some(sky));

    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let clear_lake = frame.read_rgba8();

    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.7,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let cloud_lake = frame.read_rgba8();

    // Lower half of the frame looks across the flat water surface reflecting the upper sky.
    let mut water_px = 0usize;
    let mut modulated_px = 0usize;
    let mut min_delta = i32::MAX;
    let mut max_delta = i32::MIN;
    for y in (H / 2)..H {
        for x in 0..W {
            let idx = ((y * W + x) * 4) as usize;
            let la = i32::from(clear_lake[idx])
                + i32::from(clear_lake[idx + 1])
                + i32::from(clear_lake[idx + 2]);
            let lb = i32::from(cloud_lake[idx])
                + i32::from(cloud_lake[idx + 1])
                + i32::from(cloud_lake[idx + 2]);
            let delta = lb - la;
            min_delta = min_delta.min(delta);
            max_delta = max_delta.max(delta);
            if delta.abs() >= 3 {
                modulated_px += 1;
            }
            water_px += 1;
        }
    }
    assert!(
        modulated_px > water_px / 5 && (max_delta - min_delta) > 8,
        "expected flat LIQUID tile to reflect cloud luminance modulation: modulated={modulated_px}/{water_px}, delta range=[{min_delta}, {max_delta}]"
    );
}

#[test]
fn clouds_phase2_cumulus_and_esky() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);

    check_cumulus_finite_and_deterministic(&device, &queue, &mut frame, &gpu, sky);
    check_cloud_sky_shifts_esky_under_overcast(&device, &queue, &mut frame, &gpu, sky);
}

#[test]
fn clouds_phase2_water_reflection() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_lake_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);

    check_water_reflects_cloud_modulation(&mut frame, &gpu, sky);
}

fn wide_floor_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.55, 0.54, 0.52],
        ..Material::named("stone")
    });
    // 1x1x1 chunk at 50 m/voxel = 3,200 m x 3,200 m floor spanning ~205 x 205 BSM texels
    // (15.625 m/texel) so cloud shadows and moving shadow edges span multiple cloud cells.
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| if z < 4 { stone } else { AIR }),
        &table,
    )
    .with_voxel_size(50.0)
}

fn check_bsm_ground_shadow_and_altitude_shading(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
) {
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 22.0),
        yaw: 0.0,
        pitch: -0.95,
        vfov: 1.15,
    };
    let light = LightSettings::at_eye();
    frame.apply_settings(&base_settings(CloudQuality::Low, 0.0012));

    let sun_dir = Vec3::new(0.25, 0.15, 0.95).normalize().to_array();
    let moon_dir = sun_dir.map(|c| -c);
    let low_sky = Sky::new(Body::sun(sun_dir), Body::moon(moon_dir));
    let mut high_sky = low_sky;
    high_sky.base_altitude_m = 9000.0;

    // 1. Ground below the cloud deck (`alt ~ 80 m` < `base_m = 1500 m`).
    frame.set_sky(Some(low_sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let low_clear = mean_luma(&frame.read_rgba8());

    let heavy = Clouds {
        seed: 7,
        coverage: 0.85,
        density: 0.06,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    };
    frame.set_clouds(Some(heavy));
    frame.render(gpu, &cam, &light);
    let low_cloud = mean_luma(&frame.read_rgba8());

    let bsm_tex = cloud_bsm(frame).expect("cloud_bsm allocated when cumulus active");
    assert_eq!(bsm_tex.width(), 512);
    assert_eq!(bsm_tex.height(), 512);
    let bsm = read_rgba16f(device, queue, bsm_tex);
    let mut shadow_texels = 0usize;
    let mut max_front_alt = 0.0f32;
    for px in &bsm {
        assert!(
            px.iter().all(|c| c.is_finite()),
            "non-finite BSM texel: {px:?}"
        );
        if px[3] < 0.75 {
            shadow_texels += 1;
            max_front_alt = max_front_alt.max(px[0]);
        }
    }
    assert!(
        shadow_texels > bsm.len() / 5,
        "expected widespread BSM cloud shadow at coverage=0.85, got {shadow_texels}/{}",
        bsm.len()
    );
    assert!(
        max_front_alt > 1500.0 && max_front_alt < 9000.0,
        "expected BSM front_alt_m inside cloud shell, got {max_front_alt:.1} m"
    );

    let low_ratio = low_cloud / low_clear.max(1e-5);
    assert!(
        low_ratio < 0.75 && low_cloud > 0.05,
        "expected ground direct sun attenuation with E_sky > 0: clear={low_clear:.4}, cloud={low_cloud:.4}, ratio={low_ratio:.3}"
    );

    // 2. High-altitude receiver above BSM `front_alt_m` (`alt ~ 9080 m` > `8500 m`).
    frame.set_sky(Some(high_sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);
    let high_clear = mean_luma(&frame.read_rgba8());

    frame.set_clouds(Some(heavy));
    frame.render(gpu, &cam, &light);
    let high_cloud = mean_luma(&frame.read_rgba8());
    let high_ratio = high_cloud / high_clear.max(1e-5);
    assert!(
        high_ratio > low_ratio + 0.15 && high_ratio > 0.85,
        "expected high-altitude receiver above BSM front_alt to receive higher sun transmittance: low_ratio={low_ratio:.3}, high_ratio={high_ratio:.3}"
    );
}

fn check_aerial_crepuscular_shafts(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
) {
    let elev = 10.0_f32.to_radians();
    let sun_dir = Vec3::new(elev.cos(), 0.0, elev.sin())
        .normalize()
        .to_array();
    let moon_dir = sun_dir.map(|c| -c);
    let mut sky = Sky::new(Body::sun(sun_dir), Body::moon(moon_dir));
    sky.haze = 4.0;
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.14,
        vfov: 1.15,
    };
    let light = LightSettings::at_eye();
    let mut s = base_settings(CloudQuality::Low, 0.008);
    s.aerial = true;
    frame.apply_settings(&s);
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.55,
        density: 0.06,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(gpu, &cam, &light);

    let aerial_tex = aerial_volume(frame).expect("aerial volume allocated");
    let aerial = read_rgba16f(device, queue, aerial_tex);
    let w = aerial_tex.width() as usize;
    // Slice k = 10 (`~3.1 km`, inside the 8 km BSM) across horizontal columns x = 2..30 at mid-sky y = 12.
    let slice_k = 10usize;
    let y = 12usize;
    let mut min_l = f64::INFINITY;
    let mut max_l = 0.0f64;
    for x in 2..30 {
        let px = aerial[y * w + slice_k * 32 + x];
        assert!(px.iter().all(|c| c.is_finite()), "non-finite aerial texel");
        let l = 0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2]);
        min_l = min_l.min(l);
        max_l = max_l.max(l);
    }
    let ratio = max_l / min_l.max(1e-6);
    assert!(
        ratio > 1.25,
        "expected sky_aerial crepuscular variation under 10 deg sun (max/min > 1.25): min={min_l:.4}, max={max_l:.4}, ratio={ratio:.3}"
    );
}

fn check_fsr2_shadow_edge_reactive_mask(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
) {
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 26.0),
        yaw: 0.0,
        pitch: -0.85,
        vfov: 1.20,
    };
    let light = LightSettings::at_eye();
    let sun_dir = Vec3::new(0.25, 0.15, 0.95).normalize().to_array();
    let moon_dir = sun_dir.map(|c| -c);
    let sky = Sky::new(Body::sun(sun_dir), Body::moon(moon_dir));
    let mut s = base_settings(CloudQuality::Low, 0.008);
    s.upscaler = UpscalerChoice::Fsr2;
    frame.apply_settings(&s);
    frame.set_sky(Some(sky));

    let base_clouds = Clouds {
        seed: 7,
        coverage: 0.55,
        density: 0.07,
        wind_m_s: [25.0, 0.0],
        time_s: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    };
    // Frame 0: warm history (`bsm[0]` + `prev_bsm`).
    frame.set_clouds(Some(base_clouds));
    frame.render_once(gpu, &cam, &light);

    // Frame 1: stationary clouds (`time_s = 0.0`) -> 0 shadow-edge reactive pixels.
    frame.render_once(gpu, &cam, &light);
    let react_still = read_rgba8(device, queue, frame.fsr2().expect("fsr2").reactive());
    let still_reactive = react_still.chunks_exact(4).filter(|px| px[0] > 0).count();
    assert_eq!(
        still_reactive, 0,
        "stationary clouds must mark 0 pixels reactive, got {still_reactive}"
    );

    // Frame 2: shift clouds via wind (`time_s = 60.0`, 1,500 m shift across 3,200 m floor) ->
    // only moving shadow-edge pixels become reactive while steady sunlit/shadowed pixels stay 0.
    frame.set_clouds(Some(Clouds {
        time_s: 60.0,
        ..base_clouds
    }));
    frame.render_once(gpu, &cam, &light);
    let react_moved = read_rgba8(device, queue, frame.fsr2().expect("fsr2").reactive());
    let total_px = react_moved.len() / 4;
    let moved_reactive = react_moved.chunks_exact(4).filter(|px| px[0] > 8).count();
    let moved_zero = react_moved.chunks_exact(4).filter(|px| px[0] == 0).count();
    assert!(
        moved_reactive > 0 && moved_zero > total_px / 10,
        "expected only moving shadow-edge pixels reactive under cloud wind: reactive={moved_reactive}/{total_px}, zero={moved_zero}/{total_px}"
    );
}

#[test]
fn clouds_phase3_bsm_altitude_and_crepuscular() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = wide_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let mut frame = Frame::new(&device, &queue, W, H);

    check_bsm_ground_shadow_and_altitude_shading(&device, &queue, &mut frame, &gpu);
    check_aerial_crepuscular_shafts(&device, &queue, &mut frame, &gpu);
}

#[test]
fn clouds_phase3_fsr2_shadow_edge_reactive() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = wide_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let mut frame = Frame::new(&device, &queue, W, H);

    check_fsr2_shadow_edge_reactive_mask(&device, &queue, &mut frame, &gpu);
}

fn terraced_flythrough_world() -> World {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.35, 0.34, 0.32],
        ..Material::named("stone")
    });
    // 1x1x1 chunk at 20 m/voxel = 1280 m cube:
    // - low valley floor at z < 4 (alt <= 80 m, well below low cloud slab [200..600 m])
    // - near foreground cliff platform at x in 10..20, z < 36 (alt = 720 m, above cloud slab)
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, _, z]: [i32; 3]| {
            if z < 4 || ((10..20).contains(&x) && z < 36) {
                stone
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(20.0)
}

#[test]
fn clouds_phase5_depth_clipped_flythrough_and_immersion() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = terraced_flythrough_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);
    let light = LightSettings::at_eye();
    frame.apply_settings(&base_settings(CloudQuality::Low, 0.004));
    frame.set_sky(Some(sky));

    // 1. Camera above the low cloud slab (`alt = 820 m`, slab `[200 m, 600 m]`) looking down
    // across both the near foreground cliff (`t_hit < 150 m`, above cloud top) and the distant
    // valley floor (`t_hit > 700 m`, behind the cloud slab).
    let cam_above = Camera {
        position: Vec3::new(16.0, 32.0, 41.0),
        yaw: 0.0,
        pitch: -0.82,
        vfov: 1.25,
    };
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam_above, &light);
    let clear_img = frame.read_rgba8();
    let hits = read_rgba32f(&device, &queue, hit_positions(&frame));

    let low_clouds = Clouds {
        seed: 7,
        coverage: 0.85,
        density: 0.06,
        base_m: 200.0,
        thickness_m: 400.0,
        anvil_top_m: 600.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    };
    frame.set_clouds(Some(low_clouds));
    frame.render(&gpu, &cam_above, &light);
    let cloud_img = frame.read_rgba8();
    let cf = read_rgba16f(&device, &queue, cloud_frame(&frame).expect("cloud_frame"));

    let mut near_count = 0usize;
    let mut near_cloud_leaks = 0usize;
    let mut far_count = 0usize;
    let mut far_overlaid = 0usize;
    let mut far_delta_sum = 0.0f64;
    let qw = W.div_ceil(2) as usize;
    for y in 0..H as usize {
        for x in 0..W as usize {
            let i = y * W as usize + x;
            let t_vox = hits[i][3];
            if t_vox >= 1.0e20 {
                continue;
            }
            let t_m = t_vox * 20.0;
            let q = cf[(y / 2) * qw + (x / 2)];
            assert!(q.iter().all(|c| c.is_finite()), "non-finite cloud_frame");
            let a = &clear_img[4 * i..4 * i + 4];
            let b = &cloud_img[4 * i..4 * i + 4];
            let d = (f64::from(b[0]) - f64::from(a[0])).abs()
                + (f64::from(b[1]) - f64::from(a[1])).abs()
                + (f64::from(b[2]) - f64::from(a[2])).abs();
            if t_m < 150.0 {
                near_count += 1;
                // Foreground cliff sits strictly in front of the cloud slab (`t_hit < t_enter`);
                // cloud opacity must stay 0 (only BSM ground shadow may darken terrain, never
                // white cloud overlay; and cliff at 720 m is above BSM front_alt <= 600 m!).
                if d > 1.0 {
                    near_cloud_leaks += 1;
                }
            } else if t_m > 450.0 {
                far_count += 1;
                far_delta_sum += d / 3.0;
                if q[3] < 0.85 && d > 8.0 {
                    far_overlaid += 1;
                }
            }
        }
    }
    assert!(
        near_count > 100 && far_count > 100,
        "expected both near foreground ({near_count}) and far behind-cloud ({far_count}) terrain pixels"
    );
    assert_eq!(
        near_cloud_leaks, 0,
        "foreground terrain above/in front of cloud slab must receive 0 cloud opacity ({near_cloud_leaks}/{near_count})"
    );
    let far_mean_delta = far_delta_sum / (far_count as f64);
    assert!(
        far_overlaid > far_count / 4 && far_mean_delta > 6.0,
        "expected distant terrain behind low cloud slab to be visibly overlaid by cumulus: overlaid={far_overlaid}/{far_count}, mean_delta={far_mean_delta:.2}"
    );

    // 2. Camera placed INSIDE the cloud slab (`alt = 360 m` inside `[200 m, 600 m]`): renders
    // smooth finite 3D cloud immersion (`0` NaN/Inf) across both cold full-rate and `2x2`
    // checker temporal frames with gentle camera translation.
    let mut cam_inside = Camera {
        position: Vec3::new(36.0, 32.0, 18.0),
        yaw: 0.0,
        pitch: 0.05,
        vfov: 1.20,
    };
    frame.render(&gpu, &cam_inside, &light);
    for step in 0..4 {
        cam_inside.position.x = 36.0 + (step as f32) * 0.25;
        frame.render_once(&gpu, &cam_inside, &light);
    }
    let cf_in = read_rgba16f(&device, &queue, cloud_frame(&frame).expect("cloud_frame"));
    let mut immersed_px = 0usize;
    for px in &cf_in {
        assert!(
            px.iter().all(|c| c.is_finite()),
            "non-finite cloud_frame inside cloud slab: {px:?}"
        );
        if px[3] < 0.80 && (px[0] + px[1] + px[2]) > 0.5 {
            immersed_px += 1;
        }
    }
    assert!(
        immersed_px > cf_in.len() / 5,
        "expected visible 3D cloud immersion when camera is inside slab: {immersed_px}/{}",
        cf_in.len()
    );
}

fn mean_abs_rgb_delta(a: &[u8], b: &[u8]) -> f64 {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for ch in 0..3 {
            sum += (f64::from(pa[ch]) - f64::from(pb[ch])).abs();
            n += 1;
        }
    }
    sum / (n.max(1) as f64)
}

#[test]
fn clouds_phase5_low_cloud_rest_stability() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);
    frame.apply_settings(&base_settings(CloudQuality::Medium, 0.002));
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.75,
        density: 0.05,
        base_m: 300.0,
        thickness_m: 1200.0,
        anvil_top_m: 3000.0,
        wind_m_s: [0.0, 0.0],
        time_s: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.12,
        vfov: 1.15,
    };
    let light = LightSettings::at_eye();
    for _ in 0..8 {
        frame.render_once(&gpu, &cam, &light);
    }
    frame.render_once(&gpu, &cam, &light);
    let img8 = frame.read_rgba8();
    frame.render_once(&gpu, &cam, &light);
    let img9 = frame.read_rgba8();

    let cf = read_rgba16f(&device, &queue, cloud_frame(&frame).expect("cloud_frame"));
    for px in &cf {
        assert!(
            px.iter().all(|c| c.is_finite()),
            "non-finite cloud_frame at rest: {px:?}"
        );
    }
    let mad = mean_abs_rgb_delta(&img8, &img9);
    assert!(
        mad < 1.5,
        "expected low-cloud rest shimmer < 1.5 / 255 after 8 settle frames, got {mad:.4} / 255"
    );
}

#[test]
#[ignore = "soak"]
fn clouds_soak_16_frame_temporal_convergence() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, 128, 72);
    frame.apply_settings(&base_settings(CloudQuality::High, 0.002));
    frame.set_sky(Some(sky));
    frame.set_clouds(Some(Clouds {
        seed: 7,
        coverage: 0.75,
        density: 0.05,
        base_m: 300.0,
        thickness_m: 1200.0,
        anvil_top_m: 3000.0,
        wind_m_s: [0.0, 0.0],
        time_s: 0.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 12.0),
        yaw: 0.0,
        pitch: 0.12,
        vfov: 1.15,
    };
    let light = LightSettings::at_eye();
    for _ in 0..15 {
        frame.render_once(&gpu, &cam, &light);
    }
    frame.render_once(&gpu, &cam, &light);
    let img15 = frame.read_rgba8();
    frame.render_once(&gpu, &cam, &light);
    let img16 = frame.read_rgba8();
    let mad = mean_abs_rgb_delta(&img15, &img16);
    assert!(
        mad < 1.0,
        "expected 16-frame converged low-cloud delta < 1.0 / 255, got {mad:.4} / 255"
    );
}

mod reading {
    use super::*;

    /// Exploration reading (`Lane Rule 2b`): measures lit cumulus luminance across `0 deg`
    /// (front-lit, sun behind camera), `90 deg` (side-lit), and `180 deg` (backlit, looking
    /// toward sun).
    #[test]
    #[ignore = "reading"]
    fn sun_azimuth_sweep() {
        let Some((device, queue)) = device() else {
            return;
        };
        let world = flat_floor_world();
        let gpu = small_gpu(&device, &queue, &world);
        let mut frame = Frame::new(&device, &queue, 128, 72);
        frame.apply_settings(&base_settings(CloudQuality::Medium, 0.008));
        set_clouds_every_pixel(&mut frame, true);
        let light = LightSettings::at_eye();

        let cam = Camera {
            position: Vec3::new(32.0, 32.0, 14.0),
            yaw: 0.0, // looks along +X (`Camera::basis`)
            pitch: 0.35,
            vfov: 1.15,
        };
        for (elev_label, elev_deg) in [("mid_25deg", 25.0f32), ("sunset_10deg", 10.0f32)] {
            let er = elev_deg.to_radians();
            // Fixed camera looking along +X so all three azimuths measure the exact same
            // clouds: 0 deg = sun behind camera (-X, front-lit), 90 deg = side (+Y),
            // 180 deg = sun ahead (+X, backlit).
            let sun_dirs = [
                Vec3::new(-er.cos(), 0.0, er.sin()).normalize(),
                Vec3::new(0.0, er.cos(), er.sin()).normalize(),
                Vec3::new(er.cos(), 0.0, er.sin()).normalize(),
            ];

            frame.set_clouds(Some(Clouds {
                seed: 7,
                coverage: 0.60,
                cirrus_coverage: 0.0,
                ..Clouds::default()
            }));
            let mut means = [0.0f64; 3];
            let mut p95s = [0.0f64; 3];
            for (idx, sun_v) in sun_dirs.into_iter().enumerate() {
                let sun_dir = sun_v.to_array();
                let moon_dir = sun_dir.map(|c| -c);
                frame.set_sky(Some(Sky::new(Body::sun(sun_dir), Body::moon(moon_dir))));
                frame.render(&gpu, &cam, &light);
                let cf = read_rgba16f(&device, &queue, cloud_frame(&frame).expect("cloud_frame"));
                let mut lumas: Vec<f64> = cf
                    .iter()
                    .filter(|p| p[3] < 0.80)
                    .map(|p| {
                        0.2126 * f64::from(p[0])
                            + 0.7152 * f64::from(p[1])
                            + 0.0722 * f64::from(p[2])
                    })
                    .collect();
                lumas.sort_by(f64::total_cmp);
                let n = lumas.len().max(1);
                means[idx] = lumas.iter().sum::<f64>() / (n as f64);
                p95s[idx] = lumas.get((n * 95) / 100).copied().unwrap_or(0.0);
            }
            let r90 = means[1] / means[0].max(1e-4);
            let r180 = means[2] / means[0].max(1e-4);
            println!(
                "SWEEP {elev_label}: mean(0/90/180)=({:.2}, {:.2}, {:.2}) p95=({:.2}, {:.2}, {:.2}) ratios(90/0={:.2}x, 180/0={:.2}x)",
                means[0], means[1], means[2], p95s[0], p95s[1], p95s[2], r90, r180
            );
        }
    }

    /// Session 4 inside-cloud GPU cost benchmark: `1920x1080` `Rich` (`960x540` internal FSR 2,
    /// `CloudQuality::High`) with camera inside a low thick cumulus deck (`base_m = 100 m`,
    /// `thickness_m = 3900 m`, `density = 0.12 /m`, `coverage = 0.55`, `alt = 1136.7 m`,
    /// looking nearly horizontally at `pitch = -2 deg`), plus `Floor`/`Rich` default sanity.
    #[test]
    #[ignore = "reading"]
    fn inside_cloud_stress_gpu_ms() {
        let Some((device, queue)) =
            svet_render::test_support::any_device(16 << 20, wgpu::Features::TIMESTAMP_QUERY)
        else {
            return;
        };
        let Some(timer) = PassTimer::with_passes(&device, &queue, FRAME_PASSES.len() as u32) else {
            eprintln!("PassTimer unavailable on adapter");
            return;
        };
        let world = flat_floor_world();
        let gpu = small_gpu(&device, &queue, &world);
        let mut frame = Frame::new(&device, &queue, 1920, 1080);
        let light = LightSettings::at_eye();

        let slot = |name: &str| {
            FRAME_PASSES
                .iter()
                .position(|&n| n == name)
                .unwrap_or_else(|| panic!("missing pass {name}"))
        };
        let s_sky = slot("cloud sky");
        let s_bsm = slot("cloud bsm");
        let s_march = slot("cloud march");
        let s_recon = slot("cloud reconstruct");

        let cases = [
            (
                "rich_inside_s4",
                Profile::Rich,
                1135.5_f32,
                -2.0_f32.to_radians(),
                Clouds {
                    seed: 7,
                    coverage: 0.55,
                    density: 0.12,
                    base_m: 100.0,
                    thickness_m: 3900.0,
                    anvil_top_m: 8500.0,
                    cirrus_coverage: 0.30,
                    ..Clouds::default()
                },
            ),
            (
                "rich_inside_thin_002",
                Profile::Rich,
                1135.5_f32,
                -2.0_f32.to_radians(),
                Clouds {
                    seed: 7,
                    coverage: 0.55,
                    density: 0.02,
                    base_m: 100.0,
                    thickness_m: 3900.0,
                    anvil_top_m: 8500.0,
                    cirrus_coverage: 0.30,
                    ..Clouds::default()
                },
            ),
            (
                "rich_inside_dense_085",
                Profile::Rich,
                1135.5_f32,
                -2.0_f32.to_radians(),
                Clouds {
                    seed: 7,
                    coverage: 0.85,
                    density: 0.12,
                    base_m: 100.0,
                    thickness_m: 3900.0,
                    anvil_top_m: 8500.0,
                    cirrus_coverage: 0.30,
                    ..Clouds::default()
                },
            ),
            (
                "rich_default_1500m",
                Profile::Rich,
                0.0_f32,
                15.0_f32.to_radians(),
                Clouds::default(),
            ),
            (
                "floor_default_1500m",
                Profile::Floor,
                0.0_f32,
                15.0_f32.to_radians(),
                Clouds::default(),
            ),
        ];

        for (label, profile, base_alt_m, pitch, clouds) in cases {
            frame.apply_settings(&RenderSettings::profile(profile));
            let mut sky = sunlit_sky();
            sky.base_altitude_m = base_alt_m;
            frame.set_sky(Some(sky));
            frame.set_clouds(Some(clouds));
            frame.reset_history();
            let cam = Camera {
                position: Vec3::new(32.0, 32.0, 12.0),
                yaw: 95.6_f32.to_radians(),
                pitch,
                vfov: 60.0_f32.to_radians(),
            };
            // Warmup (includes 1-time 3D noise bake + pipeline + GPU P0 boost).
            for _ in 0..30 {
                let p = frame.params(&gpu, &cam, &light);
                let mut enc =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                frame.encode(&mut enc, &gpu, &p, Some(&timer));
                timer.resolve(&mut enc);
                queue.submit([enc.finish()]);
                let _ = timer.read_all_ms();
                frame.advance();
            }
            let mut v_sky = Vec::new();
            let mut v_bsm = Vec::new();
            let mut v_march = Vec::new();
            let mut v_recon = Vec::new();
            let mut v_total = Vec::new();
            for _ in 0..30 {
                let p = frame.params(&gpu, &cam, &light);
                let mut enc =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                frame.encode(&mut enc, &gpu, &p, Some(&timer));
                timer.resolve(&mut enc);
                queue.submit([enc.finish()]);
                let ms = timer.read_all_ms();
                v_sky.push(ms[s_sky]);
                v_bsm.push(ms[s_bsm]);
                v_march.push(ms[s_march]);
                v_recon.push(ms[s_recon]);
                v_total.push(ms.iter().filter(|x| x.is_finite()).sum::<f64>());
                frame.advance();
            }
            let med = |mut v: Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            let m_sky = med(v_sky);
            let m_bsm = med(v_bsm);
            let m_march = med(v_march);
            let m_recon = med(v_recon);
            let m_tot = med(v_total);
            println!(
                "STRESS {label}: sky={m_sky:.3}ms bsm={m_bsm:.3}ms march={m_march:.3}ms recon={m_recon:.3}ms march+recon={:.3}ms clouds={:.3}ms total={m_tot:.3}ms",
                m_march + m_recon,
                m_sky + m_bsm + m_march + m_recon
            );
        }
    }
}
