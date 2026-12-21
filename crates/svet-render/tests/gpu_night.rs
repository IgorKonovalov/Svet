//! Night sky GPU tests (ADR-0032, Plan 0037): flux-conserving `erf` star splatting across
//! FSR 2 jitter phases, air-mass twinkle, daylight skip, lazy VRAM accounting and FSR 2 PSF
//! stability readings.

mod support;

use std::f32::consts::FRAC_PI_2;
use support::device;
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{Fsr2Settings, Lighting, ToneMap, UpscalerKind};
use svet_render::sky::{Body, Sky, body_direction};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    BodyLook, Camera, Frame, GpuWorld, LightSettings, Night, Star, StarCatalog, StarParams, wgpu,
};
use svet_world::*;

fn empty_world(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuWorld {
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|_: [i32; 3]| AIR),
        &MaterialTable::new(),
    );
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

const IDENTITY_CEL: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn make_frame(device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], exposure: f32) -> Frame {
    let mut f = Frame::new(device, queue, size[0], size[1]);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(exposure),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    f
}

/// Phase 1: A single star's summed flux over `9 x 9` pixels in FSR 2's linear HDR composite
/// input equals its top-of-atmosphere illuminance `E` within `1 %` across all 16 FSR 2 jitter
/// phases.
#[test]
fn star_flux_is_conserved_within_1_pct_across_all_fsr2_jitter_phases() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let size = [160u32, 90u32];
    let ex = 1.0_f32;
    let mut f = make_frame(&device, &queue, size, ex);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    // Place a single star slightly off-centre inside view 0 (`yaw = 0` looks along +x).
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60.0_f32.to_radians(),
    };
    let (fwd, right, up) = cam.basis();
    let star_dir = (fwd + right * 0.07 + up * 0.04).normalize();
    let e_want = 1.0e-4_f32;
    let cat = StarCatalog::from_stars(&[Star {
        direction: star_dir.to_array(),
        color: [1.0, 1.0, 1.0],
        magnitude: 0.0,
    }]);
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night {
        celestial_to_world: IDENTITY_CEL,
        time_s: 0.0,
        zero_mag_illuminance: e_want,
        star_gain: 1.0,
        star_psf_px: 0.60,
        twinkle: 0.0,
        milky_way: 0.0,
        background: [0.0; 3],
        moon_look: BodyLook::Flat,
    }));

    // Exact pixel solid angle at `star_dir`: `dA_plane * dot(star_dir, fwd)^3`.
    let w = size[0] as f32;
    let h = size[1] as f32;
    let hv = (cam.vfov * 0.5).tan();
    let aspect = w / h;
    let da_plane = (2.0 * hv * aspect / w) * (2.0 * hv / h);
    let z_proj = star_dir.dot(fwd);
    let omega_star = da_plane * z_proj.powi(3);

    // Star centre pixel index in unjittered coordinates.
    let nx = (star_dir.dot(right) / z_proj) / (hv * aspect);
    let ny = -(star_dir.dot(up) / z_proj) / hv;
    let cx = (((nx + 1.0) * 0.5) * w) as i32;
    let cy = (((ny + 1.0) * 0.5) * h) as i32;

    let light = LightSettings::at_eye();
    for phase in 0..16u32 {
        f.set_frame_index(phase);
        f.render(&gpu, &cam, &light);
        let fsr = f.fsr2().expect("FSR 2 runs");
        let color = svet_render::debug::read_float(&device, &queue, fsr.color_in());
        let cw = fsr.color_in().width() as i32;
        let mut sum = [0.0_f64; 3];
        for dy in -4..=4 {
            for dx in -4..=4 {
                let px = (cx + dx) as usize;
                let py = (cy + dy) as usize;
                let tex = color[py * cw as usize + px];
                for k in 0..3 {
                    sum[k] += f64::from(tex[k]) / f64::from(ex) * f64::from(omega_star);
                }
            }
        }
        for (k, &flux) in sum.iter().enumerate() {
            let err = (flux / f64::from(e_want) - 1.0).abs();
            assert!(
                err < 0.01,
                "jitter phase {phase} channel {k}: summed flux {flux:.6e} vs E {e_want:.6e} (err {:.3}%)",
                err * 100.0
            );
        }
    }
}

/// Phase 1: Zenith star stays bit-identical across `time_s`, while a 10-degree elevation star
/// twinkles smoothly over time.
#[test]
fn zenith_twinkle_is_bit_identical_while_low_elevation_twinkles() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let size = [64u32, 64u32];
    let mut f = make_frame(&device, &queue, size, 1.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    let low_el = 10.0_f32.to_radians();
    let low_dir = [low_el.cos(), 0.0, low_el.sin()];
    let cat = StarCatalog::from_stars(&[
        Star {
            direction: [0.0, 0.0, 1.0],
            color: [1.0, 1.0, 1.0],
            magnitude: 0.0,
        },
        Star {
            direction: low_dir,
            color: [1.0, 1.0, 1.0],
            magnitude: 0.0,
        },
    ]);
    f.set_star_catalog(Some(&cat));
    let mut night = Night {
        celestial_to_world: IDENTITY_CEL,
        time_s: 0.0,
        zero_mag_illuminance: 1.0e-4,
        star_gain: 1.0,
        star_psf_px: 0.60,
        twinkle: 1.0,
        milky_way: 0.0,
        background: [0.0; 3],
        moon_look: BodyLook::Flat,
    };
    let light = LightSettings::at_eye();

    // Looking straight up at zenith (`pitch = +89.9 deg`): bit-identical across `time_s`.
    let cam_zenith = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: 0.0,
        pitch: 89.5_f32.to_radians(),
        vfov: 40.0_f32.to_radians(),
    };
    f.set_night(Some(night));
    f.set_frame_index(0);
    f.render(&gpu, &cam_zenith, &light);
    let base_zenith =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    assert!(
        base_zenith.iter().any(|p| p[0] > 0.0),
        "zenith star must be visible"
    );
    for t in [0.37_f32, 1.23, 3.25, 7.89] {
        night.time_s = t;
        f.set_night(Some(night));
        f.set_frame_index(0);
        f.render(&gpu, &cam_zenith, &light);
        let got =
            svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
        assert_eq!(got, base_zenith, "zenith star changed at time_s={t}");
    }

    // Looking at 10-degree elevation star: total flux varies cleanly with `time_s`.
    let cam_low = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: 0.0,
        pitch: low_el,
        vfov: 40.0_f32.to_radians(),
    };
    let mut fluxes = Vec::new();
    for step in 0..10 {
        night.time_s = step as f32 * 0.35;
        f.set_night(Some(night));
        f.set_frame_index(0);
        f.render(&gpu, &cam_low, &light);
        let img =
            svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
        let sum: f64 = img.iter().map(|p| f64::from(p[0])).sum();
        fluxes.push(sum);
    }
    let min_f = fluxes.iter().copied().fold(f64::INFINITY, f64::min);
    let max_f = fluxes.iter().copied().fold(0.0_f64, f64::max);
    assert!(
        min_f > 0.0 && max_f / min_f > 1.15,
        "10-deg star did not twinkle meaningfully: min={min_f:.4e}, max={max_f:.4e}, fluxes={fluxes:?}"
    );
}

/// Phase 1: Daylight (`sun` 45 deg up) skips the night loop byte-identically, and
/// `set_night(None)` / `set_star_catalog(None)` reserve `+0 B` in `Frame::frame_bytes()`.
#[test]
fn daylight_is_byte_identical_and_night_none_reserves_zero_bytes() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let mut f = make_frame(&device, &queue, [96, 54], 1e-3);

    // Lazy VRAM check: +0 B with Night::None and no catalogue.
    let base_bytes = f.frame_bytes();
    f.set_night(None);
    f.set_star_catalog(None);
    assert_eq!(
        f.frame_bytes(),
        base_bytes,
        "set_night(None) must reserve +0 B"
    );

    let sun = body_direction(0.0, 0.0, 45.0_f32.to_radians());
    let noon = Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: -FRAC_PI_2,
        pitch: 15.0_f32.to_radians(),
        vfov: 60.0_f32.to_radians(),
    };
    let light = LightSettings::at_eye();
    f.set_sky(Some(noon));
    f.render(&gpu, &cam, &light);
    let day_off = f.read_rgba8();

    let cat = StarCatalog::generate(&StarParams::default());
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night::default()));
    let delta_bytes = f.frame_bytes() - base_bytes;
    // Sky LUTs were already allocated before `cat`, so measure around catalog upload explicitly.
    let with_cat = f.frame_bytes();
    f.set_star_catalog(None);
    f.set_night(None);
    let without_cat = f.frame_bytes();
    let night_vram = with_cat - without_cat;
    assert!(
        (160_000..=180_000).contains(&night_vram),
        "9000-star night_data + NightUniform expected ~170 KiB, got {night_vram} B (delta_bytes={delta_bytes})"
    );

    // Re-bind night + 9,000 stars in daylight and verify byte-identical output.
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night::default()));
    f.render(&gpu, &cam, &light);
    let day_on = f.read_rgba8();
    assert_eq!(
        day_on, day_off,
        "daylight frame must stay byte-identical with Night enabled"
    );
}

/// Phase 1: FSR 2 selected `star_psf_px` (`0.60`, `Night::default()`) holds flux spread
/// `<= 10 %` over 36 frames at both `RenderScale::Two` and `RenderScale::One` (`sharpness = 0.5`).
#[test]
fn fsr2_selected_star_psf_holds_flux_spread_within_10_pct() {
    let Some((device, queue)) = device() else {
        return;
    };
    let psf = Night::default().star_psf_px;
    let (spread_scale2, spread_scale1) = measure_fsr2_spread(&device, &queue, psf, 36);
    assert!(
        spread_scale2 <= 0.10,
        "FSR 2 scale=2 flux spread {:.2}% > 10% at star_psf_px={psf}",
        spread_scale2 * 100.0
    );
    assert!(
        spread_scale1 <= 0.10,
        "FSR 2 scale=1 flux spread {:.2}% > 10% at star_psf_px={psf}",
        spread_scale1 * 100.0
    );
}

fn measure_fsr2_spread(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    star_psf_px: f32,
    frames: u32,
) -> (f64, f64) {
    let gpu = empty_world(device, queue);
    let mut f = Frame::with_sizes(device, queue, [64, 36], [128, 72]);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(16.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings {
        sharpness: 0.5,
        ..Fsr2Settings::default()
    }));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: 0.0,
        pitch: 20.0_f32.to_radians(),
        vfov: 60.0_f32.to_radians(),
    };
    let (fwd, right, up) = cam.basis();
    let star_dir = (fwd + right * 0.05 + up * 0.03).normalize();
    let cat = StarCatalog::from_stars(&[Star {
        direction: star_dir.to_array(),
        color: [1.0, 1.0, 1.0],
        magnitude: 2.0,
    }]);
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night {
        celestial_to_world: IDENTITY_CEL,
        time_s: 0.0,
        zero_mag_illuminance: 2.0e-6,
        star_gain: 1.0,
        star_psf_px,
        twinkle: 0.0,
        milky_way: 0.0,
        background: [0.0; 3],
        moon_look: BodyLook::Flat,
    }));
    let light = LightSettings::at_eye();

    let mut run_scale = |internal: [u32; 2], output: [u32; 2]| -> f64 {
        f.set_sizes(internal, output);
        f.restart_as_new();
        // Warm up 8 frames for FSR 2 history convergence, then record `frames` frames.
        for _ in 0..8 {
            f.render_once(&gpu, &cam, &light);
        }
        let mut fluxes = Vec::with_capacity(frames as usize);
        for _ in 0..frames {
            f.render_once(&gpu, &cam, &light);
            let rgba = f.read_rgba8();
            let mut sum = 0.0_f64;
            for px in rgba.chunks_exact(4) {
                if px[0] > 0 || px[1] > 0 || px[2] > 0 {
                    let lin = |c: u8| (f64::from(c) / 255.0).powf(2.2);
                    sum += 0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2]);
                }
            }
            fluxes.push(sum);
        }
        let mean = fluxes.iter().sum::<f64>() / fluxes.len() as f64;
        let min_v = fluxes.iter().copied().fold(f64::INFINITY, f64::min);
        let max_v = fluxes.iter().copied().fold(0.0_f64, f64::max);
        if mean <= 1e-12 {
            1.0
        } else {
            (max_v - min_v) / mean
        }
    };
    let s2 = run_scale([64, 36], [128, 72]);
    let s1 = run_scale([64, 36], [64, 36]);
    (s2, s1)
}

mod reading {
    use super::*;

    /// Phase 1 reading: sweep `star_psf_px` in `{0.45, 0.60, 0.80, 1.0}` under FSR 2 (`scale=2`
    /// and `scale=1`, `sharpness = 0.5`) over 36 frames to pick the default PSF sigma.
    #[test]
    #[ignore = "reading"]
    fn fsr2_star_psf_sweep() {
        let Some((device, queue)) = device() else {
            return;
        };
        for psf in [0.45_f32, 0.60, 0.80, 1.00] {
            let (s2, s1) = measure_fsr2_spread(&device, &queue, psf, 36);
            println!(
                "star_psf_px={psf:.2}: scale=2 spread={:.3}%  scale=1 spread={:.3}%",
                s2 * 100.0,
                s1 * 100.0
            );
        }
    }
}
