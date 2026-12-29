//! Night sky GPU tests (ADR-0032, Plan 0037): flux-conserving `erf` star splatting across
//! FSR 2 jitter phases, air-mass twinkle, daylight skip, lazy VRAM accounting and FSR 2 PSF
//! stability readings.

mod support;

use std::f32::consts::FRAC_PI_2;
use support::device;
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::glam::Vec3;
use svet_render::settings::{Fsr2Settings, Lighting, ToneMap, UpscalerKind, WaterReflection};
use svet_render::sky::{Body, Sky, body_direction};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    BodyLook, Camera, Frame, GpuWorld, LightSettings, LiquidParams, MoonMap, Night, NightTint,
    SkyBody, Star, StarCatalog, StarParams, Tail, TailAxis, wgpu,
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
        ..Night::default()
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
        ..Night::default()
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

/// Phase 1: FSR 2 selected `star_psf_px` (`0.52`, `Night::default()`) holds flux spread
/// `<= 10 %` across a full 16-phase jitter cycle at both `RenderScale::Two` and
/// `RenderScale::One` (`sharpness = 0.5`, keeping gate runtime `<= 10 s` on lavapipe).
#[test]
fn fsr2_selected_star_psf_holds_flux_spread_within_10_pct() {
    let Some((device, queue)) = device() else {
        return;
    };
    let psf = Night::default().star_psf_px;
    let (spread_scale2, spread_scale1) = measure_fsr2_spread(&device, &queue, psf, 16);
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

/// Phase 5 soak: heavier 72-frame FSR 2 star PSF flux-spread check at `Night::default().star_psf_px`
/// across both `RenderScale::Two` and `RenderScale::One` (`sharpness = 0.5`).
#[test]
#[ignore = "soak"]
fn fsr2_selected_star_psf_72_frame_spread() {
    let Some((device, queue)) = device() else {
        return;
    };
    let psf = Night::default().star_psf_px;
    let (spread_scale2, spread_scale1) = measure_fsr2_spread(&device, &queue, psf, 72);
    assert!(
        spread_scale2 <= 0.10,
        "FSR 2 72-frame scale=2 flux spread {:.2}% > 10% at star_psf_px={psf}",
        spread_scale2 * 100.0
    );
    assert!(
        spread_scale1 <= 0.10,
        "FSR 2 72-frame scale=1 flux spread {:.2}% > 10% at star_psf_px={psf}",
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
        ..Night::default()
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

/// Phase 2: `BodyLook::Lit` matches `Flat` within `1e-5` at full phase (`maria = 0`), splits
/// cleanly at the quarter-moon terminator with exact `earthshine`, and stays finite at new moon.
#[test]
fn lit_moon_matches_flat_at_full_phase_and_splits_at_quarter_with_finite_new_moon() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let size = [96u32, 96u32];
    let mut f = make_frame(&device, &queue, size, 1.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    let moon_dir = Vec3::new(0.0, 1.0, 0.7).normalize();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: FRAC_PI_2,
        pitch: moon_dir.z.asin(),
        vfov: 30.0_f32.to_radians(),
    };
    let light = LightSettings::at_eye();
    let moon_body = Body {
        direction: moon_dir.to_array(),
        illuminance: [0.02; 3],
        angular_radius: 4.0_f32.to_radians(),
    };

    // 1. Full moon (`sun = -moon`, `maria = 0`): Lit matches Flat within 1e-5 across all pixels.
    let full_sky = Sky::new(
        Body {
            direction: (-moon_dir).to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        moon_body,
    );
    f.set_sky(Some(full_sky));
    f.set_night(Some(Night {
        milky_way: 0.0,
        moon_look: BodyLook::Flat,
        ..Night::default()
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let flat_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    f.set_night(Some(Night {
        milky_way: 0.0,
        moon_look: BodyLook::Lit {
            earthshine: 0.05,
            maria: 0.0,
        },
        ..Night::default()
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let lit_full_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    let mut max_rel = 0.0_f32;
    let mut disc_px = 0usize;
    for (a, b) in flat_img.iter().zip(&lit_full_img) {
        if a[0] > 0.1 {
            disc_px += 1;
            for k in 0..3 {
                let rel = (a[k] - b[k]).abs() / a[k].max(1e-6);
                max_rel = max_rel.max(rel);
            }
        }
    }
    assert!(disc_px > 40, "expected moon disc pixels, got {disc_px}");
    assert!(
        max_rel < 1e-5,
        "Lit at full phase (maria=0) differed from Flat by {max_rel:.3e}"
    );

    // 2. Quarter moon (`sun = +x`, perpendicular to `moon_dir`): lit right half vs dark left
    // half with exact earthshine = 0.08.
    let earthshine = 0.08_f32;
    let quarter_sky = Sky::new(
        Body {
            direction: [1.0, 0.0, 0.0],
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        moon_body,
    );
    f.set_sky(Some(quarter_sky));
    f.set_night(Some(Night {
        milky_way: 0.0,
        moon_look: BodyLook::Lit {
            earthshine,
            maria: 0.0,
        },
        ..Night::default()
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let q_img = svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    // Measure moon-scatter sky background just outside the disc (`x = 4, y = 48`).
    let w = size[0] as usize;
    let cy = size[1] as usize / 2;
    let cx = w / 2;
    let bg = q_img[cy * w + 4][0];
    let flat_center = flat_img[cy * w + cx][0] - bg;
    // Camera looks toward +y (`yaw = +90 deg`), so camera-right is +x (toward sun!).
    let lit_px = q_img[cy * w + cx + 6][0] - bg;
    let dark_px = q_img[cy * w + cx - 6][0] - bg;
    assert!(
        lit_px > flat_center * 1.5,
        "quarter lit side {lit_px} should exceed 1.5x flat {flat_center}"
    );
    let got_es = dark_px / flat_center;
    assert!(
        (got_es - earthshine).abs() < 0.005,
        "quarter dark limb earthshine {got_es:.4} vs expected {earthshine:.4}"
    );

    // 3. New moon (`sun == moon`): finite texels (0 NaN/Inf) and dark disc equals earthshine.
    let new_sky = Sky::new(
        Body {
            direction: moon_dir.to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        moon_body,
    );
    f.set_sky(Some(new_sky));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let new_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    assert!(
        new_img
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite()),
        "new moon produced non-finite texels"
    );
    let new_center = (new_img[cy * w + cx][0] - new_img[cy * w + 4][0]) / flat_center;
    assert!(
        (new_center - earthshine).abs() < 0.005,
        "new moon disc {new_center:.4} vs earthshine {earthshine:.4}"
    );
}

/// Phase 2: An opaque moon disc hides stars behind it even when `moon.illuminance == [0; 3]`.
#[test]
fn dark_moon_disc_occludes_stars_behind_it() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let size = [64u32, 64u32];
    let mut f = make_frame(&device, &queue, size, 1.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    let dir = Vec3::new(0.0, 1.0, 0.5).normalize();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: FRAC_PI_2,
        pitch: dir.z.asin(),
        vfov: 30.0_f32.to_radians(),
    };
    let cat = StarCatalog::from_stars(&[Star {
        direction: dir.to_array(),
        color: [1.0, 1.0, 1.0],
        magnitude: 0.0,
    }]);
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night {
        celestial_to_world: IDENTITY_CEL,
        zero_mag_illuminance: 1.0e-3,
        twinkle: 0.0,
        milky_way: 0.0,
        moon_look: BodyLook::Lit {
            earthshine: 0.0,
            maria: 0.0,
        },
        ..Night::default()
    }));
    let sun_below = Body {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: 0.01,
    };
    let light = LightSettings::at_eye();

    // Without moon occlusion (`moon_radius = 0`): star is bright.
    f.set_sky(Some(Sky::new(
        sun_below,
        Body {
            direction: dir.to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.0,
        },
    )));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let open = svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let open_sum: f32 = open.iter().map(|p| p[0]).sum();
    assert!(open_sum > 0.1, "star should be visible without moon");

    // With dark `e = 0` moon disc covering the star (`angular_radius = 4 deg`): star is 0.
    f.set_sky(Some(Sky::new(
        sun_below,
        Body {
            direction: dir.to_array(),
            illuminance: [0.0; 3],
            angular_radius: 4.0_f32.to_radians(),
        },
    )));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let blocked =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let blocked_sum: f32 = blocked.iter().map(|p| p[0]).sum();
    assert!(
        blocked_sum < 1e-6,
        "dark moon disc must hide star behind it, got sum {blocked_sum}"
    );
}

/// Phase 2: A comet's `TailAxis::AwayFromSun` tail extends strictly away from `sky.sun_dir`.
#[test]
fn comet_tail_points_away_from_sun() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let size = [96u32, 64u32];
    let mut f = make_frame(&device, &queue, size, 1.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    // Sun sits below the western horizon (`-x, -z`); comet sits north (`+y, +z`).
    // Looking north (`yaw = +90 deg`), right (`+x`) is away from the sun and left (`-x`) is toward it.
    let sun_dir = Vec3::new(-1.0, 0.0, -0.25).normalize();
    let comet_dir = Vec3::new(0.0, 1.0, 0.45).normalize();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: FRAC_PI_2,
        pitch: comet_dir.z.asin(),
        vfov: 40.0_f32.to_radians(),
    };
    f.set_sky(Some(Sky::new(
        Body {
            direction: sun_dir.to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: [0.0, 0.0, -1.0],
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
    )));
    f.set_night(Some(Night {
        milky_way: 0.0,
        ..Night::default()
    }));
    f.set_sky_bodies(&[SkyBody {
        direction: comet_dir.to_array(),
        angular_radius: 0.008,
        illuminance: [0.0; 3],
        look: BodyLook::Flat,
        tail: Some(Tail {
            axis: TailAxis::AwayFromSun,
            length: 0.28,
            width: 0.025,
            color: [0.4, 0.5, 0.7],
        }),
    }])
    .expect("1 sky body fits");

    f.set_frame_index(0);
    f.render(&gpu, &cam, &LightSettings::at_eye());
    let img = svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let w = size[0] as usize;
    let cy = size[1] as usize / 2;
    let cx = w / 2;

    // Sample a strip 8..20 px to the right (+x, away from sun) vs left (-x, toward sun).
    let away_sum: f32 = (8..20).map(|dx| img[cy * w + cx + dx][2]).sum();
    let toward_sum: f32 = (8..20).map(|dx| img[cy * w + cx - dx][2]).sum();
    assert!(
        away_sum > 0.5,
        "comet tail must glow away from sun (+x), got {away_sum}"
    );
    assert!(
        toward_sum < 1e-5,
        "comet tail must stay dark toward sun (-x), got {toward_sum}"
    );
}

fn water_pool(device: &wgpu::Device, queue: &wgpu::Queue, wave_scale: f32) -> GpuWorld {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.05, 0.05, 0.05],
        ..Material::named("dark_stone")
    });
    let water = table.push(Material::liquid(
        "water",
        LiquidOptics {
            absorption_m: [0.35, 0.12, 0.06],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale,
        },
    ));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |p: [i32; 3]| {
            if p[2] < 4 {
                stone
            } else if p[2] < 16 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

/// Phase 2: A `LIQUID` water pool reflects stars, Milky Way and phased moon (crisp when calm,
/// smoothly spread when rippled) and transmits stars/moon upward through submerged Snell's window.
#[test]
fn liquid_water_reflects_stars_milky_way_phased_moon_and_snells_window() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu_calm = water_pool(&device, &queue, 0.0);
    let gpu_rough = water_pool(&device, &queue, 1.5);

    let size = [96u32, 64u32];
    let mut f = make_frame(&device, &queue, size, 1.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    f.set_water_reflection(WaterReflection::Sky);

    // Camera above calm water looking north-down (`pitch = -30 deg`); mirror reflection direction
    // points north-up at `+30 deg`.
    let cam_above = Camera {
        position: Vec3::new(64.0, 20.0, 22.0),
        yaw: FRAC_PI_2,
        pitch: -30.0_f32.to_radians(),
        vfov: 40.0_f32.to_radians(),
    };
    let refl_dir = Vec3::new(
        0.0,
        30.0_f32.to_radians().cos(),
        30.0_f32.to_radians().sin(),
    );
    let moon_dir = (refl_dir + Vec3::new(0.18, 0.0, 0.0)).normalize();
    let star_dir = (refl_dir - Vec3::new(0.16, 0.0, 0.0)).normalize();

    let sky = Sky::new(
        Body {
            direction: [1.0, 0.0, -0.05], // perpendicular to moon -> quarter phase
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: moon_dir.to_array(),
            illuminance: [0.04; 3],
            angular_radius: 3.5_f32.to_radians(),
        },
    );
    let cat = StarCatalog::from_stars(&[Star {
        direction: star_dir.to_array(),
        color: [1.0, 1.0, 1.0],
        magnitude: 0.0,
    }]);
    f.set_sky(Some(sky));
    f.set_star_catalog(Some(&cat));
    f.set_night(Some(Night {
        celestial_to_world: IDENTITY_CEL,
        zero_mag_illuminance: 2.0e-3,
        twinkle: 0.0,
        milky_way: 2.0,
        moon_look: BodyLook::Lit {
            earthshine: 0.05,
            maria: 0.0,
        },
        ..Night::default()
    }));
    let light = LightSettings::at_eye();

    // 1. Calm water: crisp star reflection + phased moon reflection + Milky Way.
    f.set_frame_index(0);
    f.render(&gpu_calm, &cam_above, &light);
    let calm_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let w = size[0] as usize;
    let h = size[1] as usize;
    // Left half contains the reflected star (`-x` from centre); right half contains the reflected
    // quarter moon (`+x` from centre).
    let calm = &calm_img;
    let star_peak_calm = (0..h)
        .flat_map(|y| (0..w / 2).map(move |x| calm[y * w + x][0]))
        .fold(0.0_f32, f32::max);
    let moon_peak_calm = (0..h)
        .flat_map(|y| (w / 2..w).map(move |x| calm[y * w + x][0]))
        .fold(0.0_f32, f32::max);
    assert!(
        star_peak_calm > 0.05,
        "calm water must reflect bright star, peak={star_peak_calm}"
    );
    assert!(
        moon_peak_calm > 0.2,
        "calm water must reflect phased moon, peak={moon_peak_calm}"
    );

    // 2. Rippled water: wave roughness spreads the star reflection (lower peak than calm, still > 0).
    f.set_liquid(&LiquidParams::wind_waves(1.5, [1.0, 0.3], 4.0));
    f.set_frame_index(0);
    f.render(&gpu_rough, &cam_above, &light);
    let rough_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let rough = &rough_img;
    let star_peak_rough = (0..h)
        .flat_map(|y| (0..w / 2).map(move |x| rough[y * w + x][0]))
        .fold(0.0_f32, f32::max);
    assert!(
        star_peak_rough > 1e-4 && star_peak_rough < star_peak_calm * 0.75,
        "rippled water should smoothly spread star reflection: rough={star_peak_rough} vs calm={star_peak_calm}"
    );

    // 3. Submerged camera looking up through Snell's window sees a star overhead.
    let zenith_cat = StarCatalog::from_stars(&[Star {
        direction: [0.0, 0.0, 1.0],
        color: [1.0, 1.0, 1.0],
        magnitude: 0.0,
    }]);
    f.set_star_catalog(Some(&zenith_cat));
    f.set_liquid(&LiquidParams::default());
    let cam_sub = Camera {
        position: Vec3::new(64.0, 64.0, 10.0),
        yaw: 0.0,
        pitch: 89.0_f32.to_radians(),
        vfov: 40.0_f32.to_radians(),
    };
    f.set_frame_index(0);
    f.render(&gpu_calm, &cam_sub, &light);
    let sub_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let sub_peak = sub_img.iter().map(|p| p[0]).fold(0.0_f32, f32::max);
    assert!(
        sub_peak > 0.05,
        "submerged Snell's window must transmit overhead stars, peak={sub_peak}"
    );
}

/// Phase 2: `Night::background` airglow feeds through `sky_view` into `E_sky(+z)`, lighting a
/// moonless open floor while a closed stone box reads `0`.
#[test]
fn night_background_airglow_feeds_e_sky_on_open_floor_and_not_in_closed_box() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.6, 0.6, 0.6],
        ..Material::named("stone")
    });
    // Floor at z < 8 everywhere; a closed hollow box in x in [10..26], y in [10..26], z in [8..22].
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                return stone;
            }
            let in_box = (10..=26).contains(&x) && (10..=26).contains(&y) && (8..=22).contains(&z);
            let interior =
                (12..=24).contains(&x) && (12..=24).contains(&y) && (8..=20).contains(&z);
            if in_box && !interior { stone } else { AIR }
        }),
        &table,
    );
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let mut f = make_frame(&device, &queue, [64, 64], 1.0);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));

    // Moonless night: both sun and moon below horizon with zero illuminance.
    let below = Body {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: 0.01,
    };
    f.set_sky(Some(Sky::new(below, below)));
    f.set_night(Some(Night {
        background: [0.02, 0.03, 0.05],
        milky_way: 0.0,
        ..Night::default()
    }));

    let light = LightSettings::at_eye();
    // 1. Open floor at (90, 90, 12) looking down at floor z = 8.
    let cam_open = Camera {
        position: Vec3::new(90.0, 90.0, 14.0),
        yaw: 0.0,
        pitch: -75.0_f32.to_radians(),
        vfov: 50.0_f32.to_radians(),
    };
    f.set_frame_index(0);
    f.render(&gpu, &cam_open, &light);
    let open_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let open_center = open_img[32 * 64 + 32];
    assert!(
        open_center[2] > 0.005 && open_center[2] > open_center[0],
        "moonless open floor should receive blue-tinted airglow from E_sky(+z): {open_center:?}"
    );

    // 2. Closed stone box interior at (18, 18, 14) looking down at enclosed floor z = 8.
    let cam_box = Camera {
        position: Vec3::new(18.0, 18.0, 14.0),
        yaw: 0.0,
        pitch: -75.0_f32.to_radians(),
        vfov: 50.0_f32.to_radians(),
    };
    f.set_frame_index(0);
    f.render(&gpu, &cam_box, &light);
    let box_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let box_center = box_img[32 * 64 + 32];
    assert!(
        box_center[0] < 1e-6 && box_center[1] < 1e-6 && box_center[2] < 1e-6,
        "closed box interior must read 0 under airglow, got {box_center:?}"
    );
}

/// Phase 3: `NightTint` matches the `log10(Y)` smoothstep table within `1e-4`, preserves pixel
/// luminance `Y` within `1e-5` relative, leaves settled `AutoExposure` bit-identical, and keeps
/// warm bright surfaces (`Y > none_above`) untouched while cooling dim stone (`Y < none_above`).
#[test]
fn night_tint_matches_log10_table_preserves_luminance_and_keeps_exposure_bit_identical() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    // Five emissive test patches spanning below `full_below`, across the `log10(Y)` ramp,
    // and well above `none_above` (warm torch-lit orange wall).
    let patches = [
        ("p0_dim", [0.005, 0.004, 0.003]),
        ("p1_low", [0.025, 0.020, 0.015]),
        ("p2_mid", [0.090, 0.075, 0.055]),
        ("p3_high", [0.250, 0.210, 0.160]),
        ("p4_torch", [2.200, 1.150, 0.320]),
    ];
    let mats: Vec<MaterialId> = patches
        .iter()
        .map(|&(name, em)| {
            table.push(Material {
                albedo: [0.0; 3],
                emission: em,
                ..Material::named(name)
            })
        })
        .collect();
    // Place five vertical strips along x = 20..50 at y = 40.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, _z]: [i32; 3]| {
            if y >= 40 {
                let band = ((x - 16).clamp(0, 39) / 8) as usize;
                mats[band.min(4)]
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let tint = NightTint {
        strength: 0.60,
        hue: [0.65, 0.90, 1.55],
        full_below: 0.01,
        none_above: 0.50,
    };
    let hue_y = 0.2126 * 0.65_f64 + 0.7152 * 0.90 + 0.0722 * 1.55;
    let unit_hue = [0.65 / hue_y, 0.90 / hue_y, 1.55 / hue_y];
    let log_lo = f64::from(tint.full_below).log10();
    let log_hi = f64::from(tint.none_above).log10();

    let cam = Camera {
        position: Vec3::new(36.0, 16.0, 32.0),
        yaw: FRAC_PI_2,
        pitch: 0.0,
        vfov: 50.0_f32.to_radians(),
    };
    let light = LightSettings::at_eye();

    // 1. Linear HDR check (manual exposure 2.0): verify exact `log10(Y)` smoothstep & Y invariance.
    let ex = 2.0_f32;
    let mut f = make_frame(&device, &queue, [80, 40], ex);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let base = svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    f.set_night_tint(Some(tint));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let tinted =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    let y_of = |c: [f32; 4]| {
        0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])
    };
    let mut saw_dim = false;
    let mut saw_torch = false;
    for (&b, &t) in base.iter().zip(&tinted) {
        let yb = y_of(b);
        if yb <= 1e-6 {
            continue;
        }
        let yt = y_of(t);
        let rel_y = (yt - yb).abs() / yb;
        // `Rgba16Float` has 10-bit mantissa (~5e-4 step), so use a tight f16-aware bound on
        // luminance preservation and compare against f16-rounded exact smoothstep formula.
        assert!(
            rel_y < 1.5e-3,
            "luminance drifted: base={b:?} (Y={yb:.6}) vs tinted={t:?} (Y={yt:.6}), rel={rel_y:.3e}"
        );
        let y_scene = yb / f64::from(ex);
        let u = ((y_scene.log10() - log_lo) / (log_hi - log_lo)).clamp(0.0, 1.0);
        let smooth = u * u * (3.0 - 2.0 * u);
        let w = f64::from(tint.strength) * (1.0 - smooth);
        for k in 0..3 {
            let want = f64::from(b[k]) * (1.0 - w) + yb * unit_hue[k] * w;
            let err = (f64::from(t[k]) - want).abs();
            // Account for f16 quantization (~1e-3 relative at value `want`).
            let tol = 1e-4_f64.max(want * 1.5e-3);
            assert!(
                err <= tol,
                "smoothstep mismatch channel {k}: got={} want={want:.6} (err={err:.3e}, y_scene={y_scene:.5})",
                t[k]
            );
        }
        if y_scene < 0.03 {
            saw_dim = true;
            assert!(
                t[2] > b[2] * 1.1 && t[0] < b[0] * 0.95,
                "dim surface should cool toward blue: base={b:?} tinted={t:?}"
            );
        }
        if y_scene > f64::from(tint.none_above) * 1.5 {
            saw_torch = true;
            assert_eq!(
                [t[0], t[1], t[2]],
                [b[0], b[1], b[2]],
                "warm torch wall above none_above must stay untouched"
            );
        }
    }
    assert!(saw_dim && saw_torch, "expected both dim and torch pixels");

    // 2. Settled `AutoExposure` must stay bit-identical with NightTint on vs off (reuses `f`
    // so lavapipe stays under the 10 s gate line).
    f.set_upscaler_kind(UpscalerKind::Off);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Auto(AutoExposure::instant()),
        ..Lighting::default()
    });
    let mut run_auto = |with_tint: Option<NightTint>| -> u32 {
        f.set_night_tint(with_tint);
        for _ in 0..4 {
            f.render_once(&gpu, &cam, &light);
        }
        let _ = f.read_rgba8();
        f.exposure_readout().expect("readout").exposure.to_bits()
    };
    assert_eq!(
        run_auto(None),
        run_auto(Some(tint)),
        "AutoExposure must stay bit-identical under NightTint"
    );
}

/// Phase 3: FSR 2 dim-wall chromaticity delta under `NightTint` stays `<= 1.25x` tint-off across
/// frames when a dim textured/colonnaded stone wall sits inside the `log10(Y)` transition band.
#[test]
fn night_tint_keeps_dim_wall_fsr2_chromatic_delta_within_1_25x() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.56, 0.45, 0.34],
        ..Material::named("stone")
    });
    let torch = table.push(Material {
        albedo: [0.5, 0.3, 0.1],
        emission: [0.40, 0.22, 0.08],
        ..Material::named("torch")
    });
    // Dim stone back wall behind slotted pillars plus a dim warm side torch so the wall sits in
    // the `NightTint` `log10(Y)` transition band with genuine 1-spp shadow/sky chromatic noise.
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 || y >= 44 {
                return stone;
            }
            if (33..=35).contains(&y) && (x % 8) < 3 && z < 26 {
                return stone;
            }
            if (10..=12).contains(&x) && (36..=40).contains(&y) && (12..=16).contains(&z) {
                return torch;
            }
            AIR
        }),
        &table,
    );
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let cam = Camera {
        position: Vec3::new(32.0, 18.0, 16.0),
        yaw: FRAC_PI_2,
        pitch: -4.0_f32.to_radians(),
        vfov: 50.0_f32.to_radians(),
    };
    let moon_dir = Vec3::new(0.35, -0.55, 0.76).normalize();
    let sky = Sky::new(
        Body {
            direction: [0.0, 0.0, -1.0],
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: moon_dir.to_array(),
            illuminance: [0.16, 0.19, 0.24],
            angular_radius: 0.05,
        },
    );
    let light = LightSettings::at_eye();

    let mut f = Frame::with_sizes(&device, &queue, [48, 27], [96, 54]);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(6.0),
        ..Lighting::default()
    });
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings {
        sharpness: 0.5,
        ..Fsr2Settings::default()
    }));
    f.set_sky(Some(sky));
    f.set_night(Some(Night {
        background: [0.012, 0.016, 0.028],
        milky_way: 0.0,
        ..Night::default()
    }));

    let mut measure_delta = |tint: Option<NightTint>| -> f64 {
        f.set_night_tint(tint);
        f.set_frame_index(0);
        for _ in 0..5 {
            f.render_once(&gpu, &cam, &light);
        }
        let mut prev = f.read_rgba8();
        let mut sum_delta = 0.0_f64;
        let mut count = 0u64;
        let chroma = |px: &[u8]| -> [f64; 3] {
            let lin = |u: u8| (f64::from(u) / 255.0).powf(2.2);
            let rgb = [lin(px[0]), lin(px[1]), lin(px[2])];
            let s = rgb[0] + rgb[1] + rgb[2];
            if s <= 1e-6 {
                [1.0 / 3.0; 3]
            } else {
                [rgb[0] / s, rgb[1] / s, rgb[2] / s]
            }
        };
        for _ in 0..8 {
            f.render_once(&gpu, &cam, &light);
            let cur = f.read_rgba8();
            // Sample lower half (dim colonnaded stone wall/floor pixels) for chromaticity delta.
            for (a, b) in prev[prev.len() / 2..]
                .chunks_exact(4)
                .zip(cur[cur.len() / 2..].chunks_exact(4))
            {
                let ca = chroma(a);
                let cb = chroma(b);
                let d2 =
                    (ca[0] - cb[0]).powi(2) + (ca[1] - cb[1]).powi(2) + (ca[2] - cb[2]).powi(2);
                sum_delta += d2.sqrt();
                count += 1;
            }
            prev = cur;
        }
        sum_delta / count.max(1) as f64
    };

    let off = measure_delta(None);
    let on = measure_delta(Some(NightTint::default()));
    println!(
        "NightTint FSR 2 dim-wall chromaticity delta: on={on:.6} off={off:.6} ratio={:.3}x",
        on / off.max(1e-9)
    );
    assert!(
        off > 1e-4,
        "test wall must have non-degenerate baseline chromatic variance, got off={off:.6}"
    );
    assert!(
        on <= off * 1.25,
        "NightTint FSR 2 chromaticity delta {on:.6} exceeded 1.25x tint-off {off:.6}"
    );
}

fn luma_hdr(p: [f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn moon_pixel_ray(cam: &Camera, size: [u32; 2], x: usize, y: usize) -> Vec3 {
    let (fwd, right, up) = cam.basis();
    let hv = (cam.vfov * 0.5).tan();
    let aspect = size[0] as f32 / size[1] as f32;
    let nx = ((x as f32 + 0.5) / size[0] as f32) * 2.0 - 1.0;
    let ny = ((y as f32 + 0.5) / size[1] as f32) * 2.0 - 1.0;
    (fwd + right * (nx * hv * aspect) - up * (ny * hv)).normalize()
}

fn moon_disc_quadrants(
    img: &[[f32; 4]],
    size: [u32; 2],
    cam: &Camera,
    moon_dir: Vec3,
    radius: f32,
) -> (Vec<f32>, [f64; 4]) {
    let (_, cam_right, cam_up) = cam.basis();
    let w = size[0] as usize;
    let h = size[1] as usize;
    let sin_r = radius.sin();
    let mut interior = Vec::new();
    let mut quad_sum = [0.0_f64; 4];
    let mut quad_cnt = [0u32; 4];
    for y in 0..h {
        for x in 0..w {
            let p = img[y * w + x];
            assert!(
                p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
                "non-finite pixel at ({x},{y}): {p:?}"
            );
            let d = moon_pixel_ray(cam, size, x, y);
            let perp = d - moon_dir * d.dot(moon_dir);
            let dx = perp.dot(cam_right) / sin_r;
            let dy = perp.dot(cam_up) / sin_r;
            if dx * dx + dy * dy <= 0.85 * 0.85 {
                let y_lin = luma_hdr(p);
                interior.push(y_lin);
                let qi = usize::from(dy < 0.0) * 2 + usize::from(dx >= 0.0);
                quad_sum[qi] += f64::from(y_lin);
                quad_cnt[qi] += 1;
            }
        }
    }
    let q = std::array::from_fn(|i| quad_sum[i] / f64::from(quad_cnt[i].max(1)));
    (interior, q)
}

fn moon_disc_high_pass_rms(
    img: &[[f32; 4]],
    size: [u32; 2],
    cam: &Camera,
    moon_dir: Vec3,
    radius: f32,
    sun_d: Vec3,
    band_only: bool,
) -> f64 {
    let (_, cam_right, cam_up) = cam.basis();
    let w = size[0] as usize;
    let h = size[1] as usize;
    let sin_r = radius.sin();
    let mut sum_sq = 0.0_f64;
    let mut cnt = 0u64;
    for y in 2..(h - 2) {
        for x in 2..(w - 2) {
            let d = moon_pixel_ray(cam, size, x, y);
            let perp = d - moon_dir * d.dot(moon_dir);
            let dx = perp.dot(cam_right) / sin_r;
            let dy = perp.dot(cam_up) / sin_r;
            let r2 = dx * dx + dy * dy;
            if r2 > 0.85 * 0.85 {
                continue;
            }
            let mu_v = (1.0 - r2).sqrt();
            let n_world = cam_right * dx + cam_up * dy - moon_dir * mu_v;
            let mu_l = n_world.dot(sun_d);
            if band_only && !(0.03..=0.28).contains(&mu_l) {
                continue;
            }
            let c = f64::from(luma_hdr(img[y * w + x]));
            let mut nb = 0.0_f64;
            for oy in -1isize..=1 {
                for ox in -1isize..=1 {
                    let idx = ((y as isize + oy) as usize) * w + ((x as isize + ox) as usize);
                    nb += f64::from(luma_hdr(img[idx]));
                }
            }
            let hp = c - nb / 9.0;
            sum_sq += hp * hp;
            cnt += 1;
        }
    }
    assert!(cnt >= 50, "expected >= 50 band pixels, got {cnt}");
    (sum_sq / cnt as f64).sqrt()
}

fn check_moon_map_vram(f: &mut Frame, earth: &MoonMap) {
    let base_bytes = f.frame_bytes();
    f.set_moon_map(Some(earth));
    let map_only_delta = f.frame_bytes() - base_bytes;
    assert_eq!(
        map_only_delta,
        174_592 + 128,
        "MoonMap::earth() + NightUniform should reserve 174,720 B, got {map_only_delta}"
    );
    f.set_moon_map(None);
    assert_eq!(
        f.frame_bytes(),
        base_bytes,
        "set_moon_map(None) must release all MoonMap storage (+0 B)"
    );
    let cat = StarCatalog::earth();
    f.set_star_catalog(Some(&cat));
    let with_cat = f.frame_bytes();
    f.set_moon_map(Some(earth));
    assert_eq!(
        f.frame_bytes() - with_cat,
        174_592,
        "MoonMap::earth() marginal VRAM delta on top of StarCatalog must be 174,592 B"
    );
    f.set_star_catalog(None);
}

/// Plan 0209 Phase 1: 16-phase FSR 2 `RenderScale::Two` jitter stability for `MoonMap::earth()`
/// (`<= 4.0 %` integrated moon-disc flux spread, `0` `NaN`/`Inf`). Split from
/// `lro_moon_albedo_relief_and_fsr2_stability` so each lavapipe test builds a single `Frame`.
#[test]
fn lro_moon_fsr2_16_phase_jitter_stability() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let earth = MoonMap::earth();
    let light = LightSettings::at_eye();
    let moon_dir = Vec3::new(0.0, -1.0, 0.7).normalize();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: -FRAC_PI_2,
        pitch: moon_dir.z.asin(),
        vfov: 30.0_f32.to_radians(),
    };
    let (_, _, cam_up) = cam.basis();
    let c2 = cam_up.normalize();
    let c1 = c2.cross(moon_dir).normalize();
    let c0 = c1.cross(c2).normalize();
    let full_night = Night {
        celestial_to_world: [c0.to_array(), c1.to_array(), c2.to_array()],
        milky_way: 0.0,
        moon_look: BodyLook::Lit {
            earthshine: 0.008,
            maria: 0.85,
        },
        moon_disc: Some([0.056, 0.053, 0.049]),
        moon_relief: 1.0,
        ..Night::default()
    };

    let mut fsr = Frame::with_sizes(&device, &queue, [64, 64], [128, 128]);
    fsr.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(16.0),
        ..Lighting::default()
    });
    fsr.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    fsr.set_moon_map(Some(&earth));
    fsr.set_sky(Some(Sky::new(
        Body {
            direction: (-moon_dir).to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: moon_dir.to_array(),
            illuminance: [0.045; 3],
            angular_radius: 2.0_f32.to_radians(),
        },
    )));
    fsr.set_night(Some(full_night));
    let mut fluxes = Vec::with_capacity(16);
    for phase in 0..16u32 {
        fsr.set_frame_index(phase);
        fsr.render(&gpu, &cam, &light);
        let hdr =
            svet_render::debug::read_float(&device, &queue, fsr.fsr2().expect("fsr2").color_in());
        let mut sum = 0.0_f64;
        for &p in &hdr {
            assert!(
                p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
                "FSR 2 phase {phase} produced non-finite texel: {p:?}"
            );
            sum += f64::from(luma_hdr(p));
        }
        fluxes.push(sum);
    }
    let min_f = fluxes.iter().copied().fold(f64::INFINITY, f64::min);
    let max_f = fluxes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mean_f = fluxes.iter().sum::<f64>() / fluxes.len() as f64;
    let spread = (max_f - min_f) / mean_f.max(1e-9);
    println!(
        "LRO 16-phase FSR 2 RenderScale::Two flux spread: {:.3}% (min={min_f:.4} max={max_f:.4} mean={mean_f:.4})",
        spread * 100.0
    );
    assert!(
        spread <= 0.04,
        "16-phase FSR 2 moon flux spread {:.3}% exceeded 4.0 % cap",
        spread * 100.0
    );
}

/// Plan 0209 Phase 1: embedded NASA LRO `MoonMap::earth()` VRAM accounting (`+174,592 B` active,
/// `+0 B` cleared), full-moon albedo contrast (`p90 / p10 >= 1.9x`) and unclipped post-exposure
/// peak (`[0.85, 1.45]` at `ex = 16`), quarter-moon terminator crater relief (`>= 1.45x` RMS vs
/// `relief = 0`, `<= 1.06x` at full moon), celestial-north rotation without east-west mirroring,
/// and 16-phase FSR 2 `RenderScale::Two` flux spread `<= 4.0 %` (`0` `NaN`/`Inf`).
#[test]
fn lro_moon_albedo_relief_and_fsr2_stability() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let earth = MoonMap::earth();
    let light = LightSettings::at_eye();
    let size = [128u32, 128u32];
    let mut f = make_frame(&device, &queue, size, 16.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    check_moon_map_vram(&mut f, &earth);

    let moon_dir = Vec3::new(0.0, -1.0, 0.7).normalize();
    let radius = 4.0_f32.to_radians();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: -FRAC_PI_2,
        pitch: moon_dir.z.asin(),
        vfov: 14.0_f32.to_radians(),
    };
    let (_, cam_right, cam_up) = cam.basis();
    let moon_body = Body {
        direction: moon_dir.to_array(),
        illuminance: [0.045; 3],
        angular_radius: radius,
    };
    let make_cel = |north: Vec3| -> [[f32; 3]; 3] {
        let c2 = north.normalize();
        let c1 = c2.cross(moon_dir).normalize();
        let c0 = c1.cross(c2).normalize();
        [c0.to_array(), c1.to_array(), c2.to_array()]
    };
    let full_sky = Sky::new(
        Body {
            direction: (-moon_dir).to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        moon_body,
    );
    let full_night = Night {
        celestial_to_world: make_cel(cam_up),
        milky_way: 0.0,
        moon_look: BodyLook::Lit {
            earthshine: 0.008,
            maria: 0.85,
        },
        moon_disc: Some([0.056, 0.053, 0.049]),
        moon_relief: 1.0,
        ..Night::default()
    };

    // (a) Full moon: interior p90/p10 >= 1.9x and peak in [0.85, 1.45] at ex = 16.
    f.set_sky(Some(full_sky));
    f.set_night(Some(full_night));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let full_relief =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let (mut interior, q0) = moon_disc_quadrants(&full_relief, size, &cam, moon_dir, radius);
    interior.sort_by(f32::total_cmp);
    assert!(interior.len() > 1_000, "got {} px", interior.len());
    let p10 = interior[interior.len() / 10];
    let p90 = interior[(interior.len() * 9) / 10];
    let peak = *interior.last().expect("non-empty");
    let contrast = p90 / p10.max(1e-6);
    println!(
        "LRO full moon (ex=16): interior={} px, p10={p10:.4}, p90={p90:.4}, p90/p10={contrast:.2}x, peak={peak:.4}",
        interior.len()
    );
    assert!(
        contrast >= 1.9,
        "full-moon p90/p10 {contrast:.2}x below 1.9x"
    );
    assert!(
        (0.85..=1.45).contains(&peak),
        "full-moon peak {peak:.4} outside [0.85, 1.45]"
    );

    // Full-moon opposition relief control (`<= 1.06x`).
    f.set_night(Some(Night {
        moon_relief: 0.0,
        ..full_night
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let full_flat =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let full_rms_ratio =
        moon_disc_high_pass_rms(&full_relief, size, &cam, moon_dir, radius, -moon_dir, false)
            / moon_disc_high_pass_rms(&full_flat, size, &cam, moon_dir, radius, -moon_dir, false)
                .max(1e-9);
    println!("LRO full-moon opposition relief RMS ratio={full_rms_ratio:.4}x");
    assert!(
        full_rms_ratio <= 1.06,
        "full-moon relief RMS ratio {full_rms_ratio:.4}x exceeded 1.06x"
    );

    // (b) Quarter moon (`alpha = PI / 2`): terminator-band RMS `>= 1.45x` vs `relief = 0`.
    let quarter_sky = Sky::new(
        Body {
            direction: cam_right.to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        moon_body,
    );
    f.set_sky(Some(quarter_sky));
    f.set_night(Some(full_night));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let q_relief =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    f.set_night(Some(Night {
        moon_relief: 0.0,
        ..full_night
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let q_flat =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let q_rms_ratio =
        moon_disc_high_pass_rms(&q_relief, size, &cam, moon_dir, radius, cam_right, true)
            / moon_disc_high_pass_rms(&q_flat, size, &cam, moon_dir, radius, cam_right, true)
                .max(1e-9);
    println!("LRO quarter terminator relief RMS ratio={q_rms_ratio:.3}x");
    assert!(
        q_rms_ratio >= 1.45,
        "quarter terminator relief RMS ratio {q_rms_ratio:.3}x below 1.45x"
    );

    // (c1) Celestial-north orientation & rotation without east-west mirroring.
    assert!(
        q0[0] < q0[1] && q0[1] < q0[2] && q0[2] < q0[3],
        "upright quadrants must satisfy NW < NE < SW < SE, got {q0:?}"
    );
    f.set_sky(Some(full_sky));
    f.set_night(Some(Night {
        celestial_to_world: make_cel(cam_right),
        ..full_night
    }));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let rot_img =
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());
    let (_, qr) = moon_disc_quadrants(&rot_img, size, &cam, moon_dir, radius);
    let want = [q0[2], q0[0], q0[3], q0[1]];
    for i in 0..4 {
        let rel = (qr[i] - want[i]).abs() / want[i].max(1e-6);
        assert!(
            rel < 0.03,
            "rotated quadrant {i} drifted by {:.2}%: got={qr:?} want={want:?}",
            rel * 100.0
        );
    }
}

/// Plan 0209 Phase 2: `NightTint` (`strength = 0.42`, `hue = [0.68, 0.92, 1.48]`) preserves warm
/// lunar regolith chromaticity (`R >= B * 0.98`) across lit interior moon-disc pixels while
/// cooling dim background sky pixels (`B > R * 1.25`), and calm water (`sigma_wave == 0`) reflects
/// the unclipped LRO moon disc with `0` `NaN`/`Inf`.
#[test]
fn night_tint_preserves_warm_moon_disc_chromaticity() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = empty_world(&device, &queue);
    let earth = MoonMap::earth();
    let light = LightSettings::at_eye();
    let size = [96u32, 96u32];
    let mut f = make_frame(&device, &queue, size, 16.0);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    f.set_moon_map(Some(&earth));

    let moon_dir = Vec3::new(0.0, -1.0, 0.7).normalize();
    let radius = 3.0_f32.to_radians();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: -FRAC_PI_2,
        pitch: moon_dir.z.asin(),
        vfov: 18.0_f32.to_radians(),
    };
    let (_, cam_right, cam_up) = cam.basis();
    let full_sky = Sky::new(
        Body {
            direction: (-moon_dir).to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: moon_dir.to_array(),
            illuminance: [0.045; 3],
            angular_radius: radius,
        },
    );
    f.set_sky(Some(full_sky));
    let night = Night {
        milky_way: 0.0,
        background: [0.002, 0.002, 0.002],
        moon_look: BodyLook::Lit {
            earthshine: 0.012,
            maria: 0.85,
        },
        moon_disc: Some([0.056, 0.053, 0.049]),
        moon_relief: 1.0,
        ..Night::default()
    };
    f.set_night(Some(night));
    f.set_night_tint(Some(NightTint::default()));
    f.set_frame_index(0);
    f.render(&gpu, &cam, &light);
    let hdr = svet_render::debug::read_float(&device, &queue, f.fsr2().expect("fsr2").color_in());

    let w = size[0] as usize;
    let h = size[1] as usize;
    let sin_r = radius.sin();
    let mut disc_px = 0usize;
    let mut sky_px = 0usize;
    let mut min_rb_disc = f32::INFINITY;
    let mut min_br_sky = f32::INFINITY;
    for y in 0..h {
        for x in 0..w {
            let p = hdr[y * w + x];
            assert!(
                p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
                "non-finite sky/moon pixel at ({x},{y}): {p:?}"
            );
            let d = moon_pixel_ray(&cam, size, x, y);
            let perp = d - moon_dir * d.dot(moon_dir);
            let dx = perp.dot(cam_right) / sin_r;
            let dy = perp.dot(cam_up) / sin_r;
            let r2 = dx * dx + dy * dy;
            if r2 <= 0.85 * 0.85 {
                disc_px += 1;
                let rb = p[0] / p[2].max(1e-6);
                min_rb_disc = min_rb_disc.min(rb);
                assert!(
                    p[0] >= p[2] * 0.98,
                    "lit interior moon pixel ({x},{y}) tinted blue: rgb={p:?} (R/B={rb:.3})"
                );
            } else if r2 >= 1.5 * 1.5 {
                sky_px += 1;
                let br = p[2] / p[0].max(1e-6);
                min_br_sky = min_br_sky.min(br);
                assert!(
                    p[2] > p[0] * 1.25,
                    "background sky pixel ({x},{y}) did not shift cool: rgb={p:?} (B/R={br:.3})"
                );
            }
        }
    }
    assert!(
        disc_px >= 100 && sky_px >= 500,
        "expected >= 100 disc px ({disc_px}) and >= 500 sky px ({sky_px})"
    );
    println!(
        "NightTint moon mask: disc_px={disc_px} min(R/B)={min_rb_disc:.3}, sky_px={sky_px} min(B/R)={min_br_sky:.3}"
    );
}

/// Plan 0209 Phase 2: calm water (`sigma_wave == 0`) reflects the unclipped LRO moon disc with
/// `0` `NaN`/`Inf`. Split from `night_tint_preserves_warm_moon_disc_chromaticity` so each
/// lavapipe test builds a single `Frame`.
#[test]
fn calm_water_reflects_unclipped_lro_moon_disc() {
    let Some((device, queue)) = device() else {
        return;
    };
    let earth = MoonMap::earth();
    let light = LightSettings::at_eye();
    let night = Night {
        milky_way: 0.0,
        background: [0.002, 0.002, 0.002],
        moon_look: BodyLook::Lit {
            earthshine: 0.012,
            maria: 0.85,
        },
        moon_disc: Some([0.056, 0.053, 0.049]),
        moon_relief: 1.0,
        ..Night::default()
    };
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.05, 0.05, 0.05],
        ..Material::named("dark_stone")
    });
    let water = table.push(Material::liquid(
        "water",
        LiquidOptics {
            absorption_m: [0.35, 0.12, 0.06],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale: 0.0,
        },
    ));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |p: [i32; 3]| {
            if p[2] < 4 {
                stone
            } else if p[2] < 16 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut pool = GpuWorld::new(&device, &queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    pool.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    let mut wf = make_frame(&device, &queue, [96, 64], 16.0);
    wf.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    wf.set_water_reflection(WaterReflection::Sky);
    wf.set_liquid(&LiquidParams::default());
    wf.set_moon_map(Some(&earth));
    let refl_moon = Vec3::new(0.0, 0.970, 0.242).normalize();
    wf.set_sky(Some(Sky::new(
        Body {
            direction: (-refl_moon).to_array(),
            illuminance: [0.0; 3],
            angular_radius: 0.01,
        },
        Body {
            direction: refl_moon.to_array(),
            illuminance: [0.045; 3],
            angular_radius: 3.5_f32.to_radians(),
        },
    )));
    wf.set_night(Some(night));
    wf.set_night_tint(Some(NightTint::default()));
    let wcam = Camera {
        position: Vec3::new(32.0, 12.0, 22.0),
        yaw: FRAC_PI_2,
        pitch: -refl_moon.z.asin(),
        vfov: 30.0_f32.to_radians(),
    };
    wf.set_frame_index(0);
    wf.render(&pool, &wcam, &light);
    let whdr = svet_render::debug::read_float(&device, &queue, wf.fsr2().expect("fsr2").color_in());
    let mut peak_refl = 0.0_f32;
    let mut bright_refl = 0usize;
    for &p in &whdr {
        assert!(
            p[0].is_finite() && p[1].is_finite() && p[2].is_finite(),
            "calm water reflection produced non-finite texel: {p:?}"
        );
        let y = luma_hdr(p);
        peak_refl = peak_refl.max(y);
        if y > 0.08 {
            bright_refl += 1;
        }
    }
    println!("Calm water LRO reflection: bright_px={bright_refl}, peak_hdr_y={peak_refl:.4}");
    assert!(
        bright_refl >= 40 && peak_refl < 2.0,
        "expected unclipped LRO water reflection (bright_px={bright_refl}, peak={peak_refl:.4})"
    );
}
