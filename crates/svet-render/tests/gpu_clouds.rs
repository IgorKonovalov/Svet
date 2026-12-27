//! GPU tests for volumetric clouds, cirrus and the Beer Shadow Map (`ADR-0030`, `Plan 0187`).

mod support;

use support::{device, small, sync_now};
use svet_render::debug::{
    cloud_noise_base, cloud_noise_detail, hit_positions, read_rgba8, read_rgba32f,
};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameOnce;
use svet_render::{
    Camera, CloudQuality, Clouds, Frame, GpuWorld, LightSettings, MirrorWindow, RenderSettings,
    VolumetricQuality,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, RenderScale, ToneMap, UpscalerChoice},
    wgpu,
};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

const W: u32 = 96;
const H: u32 = 64;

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
fn clouds_phase1_off_cirrus_and_noise_bake() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = flat_floor_world();
    let gpu = small_gpu(&device, &queue, &world);
    let sky = sunlit_sky();
    let mut frame = Frame::new(&device, &queue, W, H);

    check_off_zero_bytes_and_pixels(&mut frame, &gpu, sky);
    check_cirrus_brightens_zenith_and_preserves_foreground(&device, &queue, &mut frame, &gpu, sky);
    check_noise_bake_non_degenerate_and_deterministic(&device, &queue, &mut frame, &gpu, sky);
}
