//! The cave's ore in its three kinds (dim, ore, beacon; `--ore-kinds three`, the fly-through's
//! default) on the software adapter (lavapipe): the level's beacon vein at `BEACON_POSE` as a
//! golden, the kinds' order of brightness on screen, and the eye's swing on the approach from
//! `BEACON_FAR_POSE`. The rows' emission is the material file's (`ORE_DIM_EMISSION`,
//! `ORE_EMISSION`, `ORE_BEACON_EMISSION`). `SVET_BLESS=1` rewrites the golden.

use flythrough::test_support as support;

use support::stillness::{VeinLevel, vein_level_three};
use support::*;
use svet_render::exposure::Exposure;
use svet_render::test_support::FrameSetters;
use svet_render::{Camera, Frame, LightSettings, Profile, RenderSettings};

/// The floor profile with the auto exposure's `max` at +2 EV, the lamp `lamp`.
fn cave_settings(lamp: bool) -> RenderSettings {
    let mut s = RenderSettings::profile(Profile::Floor);
    match &mut s.lighting.exposure {
        Exposure::Auto(a) => a.max = 4.0,
        Exposure::Manual(_) => panic!("the floor profile meters"),
    }
    s.lighting.lamp = lamp;
    s
}

/// The beacon still's bake: the chunks within 2 of `BEACON_POSE`'s, at 64 samples a brick
/// direction. Radius 2 reaches the rock wall 14 m beyond the vein (chunk y 12, two from the
/// pose's 10); at radius 1 that wall reads unbaked.
const BEACON_BAKE: (i32, u32) = (2, 64);

/// A 320 x 180 frame on `level` under [`cave_settings`] with FSR 2 (sharpness 0.5), its store
/// baked over [`BEACON_BAKE`]'s chunks around `BEACON_POSE` (the beacon's chunk among them).
fn beacon_frame(level: &mut VeinLevel, lamp: bool) -> Frame {
    let s = cave_settings(lamp);
    let output = [WIDTH, HEIGHT];
    let mut frame = Frame::with_sizes(
        &level.device,
        &level.queue,
        s.scale.internal(output),
        output,
    );
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings {
            sharpness: 0.5,
            ..svet_render::settings::Fsr2Settings::default()
        },
    ));
    frame.apply_settings(&s);
    frame.set_dt(1.0 / 60.0);
    frame.reset_exposure();
    bake_around(
        &mut level.gpu,
        &mut frame,
        &level.world,
        flythrough::BEACON_POSE.position.map(|c| c.floor() as i32),
        BEACON_BAKE.0,
        BEACON_BAKE.1,
    );
    frame
}

/// The eye's exposure in EV.
fn eye_ev(level: &VeinLevel, frame: &Frame) -> f64 {
    let e = svet_render::exposure::ExposureState::from_bytes(&svet_render::debug::read_buffer(
        &level.device,
        &level.queue,
        svet_render::debug::exposure_state(frame),
        0,
        28,
    ));
    f64::from(e.current).log2()
}

/// The frames the beacon still renders: the exposure settles from its reset and FSR 2's
/// history fills (the vein still's count).
const STILL_FRAMES: u32 = 64;

/// The Rec. 709 luma of an rgba8 pixel, in /255.
fn luma(p: &[u8]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// The pre-exposed linear radiance behind a display-encoded pixel under `tone_map.wgsl`'s
/// hue-keeping shoulder (`tone_map_undisplay`), solving Narkowicz's scalar fit on the peak
/// channel. 255 reads the fit's value at 0.999, a lower bound for a clipped channel.
fn undisplay_rgb(p: &[u8]) -> [f64; 3] {
    let m = [0, 1, 2].map(|k| (f64::from(p[k]) / 255.0).clamp(0.0, 0.999).powf(2.2));
    let peak = m[0].max(m[1]).max(m[2]);
    let (a, b, k) = (2.43 * peak - 2.51, 0.59 * peak - 0.03, 0.14 * peak);
    let inv_peak = (-b - (b * b - 4.0 * a * k).sqrt()) / (2.0 * a);
    let scale = inv_peak / peak.max(1e-6);
    m.map(|v| v * scale)
}

/// The Rec. 709 luma of an rgba8 pixel's [`undisplay_rgb`] channels: linear in the exposure.
fn linear_luma(p: &[u8]) -> f64 {
    let c = undisplay_rgb(p);
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// `ore_beacon.png`: the level at `BEACON_POSE` under the three kinds, the lamp off, after
/// [`STILL_FRAMES`] frames, held to the goldens' floor (0.1 % of pixels over 2/255). In the
/// same still, from the hit records (each output pixel's internal hit), the beacon's own
/// pixels' mean linear luma ([`linear_luma`]) is above the ordinary ore's, and the ordinary's
/// above the dim's: lighting and the bloom move the rows' 12 : 1 : 0.25 radiance, so the bar
/// is the order. The means are taken before the tone curve: a kind's pixels mix a lit face
/// near the curve's shoulder with shaded edges, so display means can swap order when the
/// eye opens (ore's lit face clips while dim's mid tones climb), where linear means scale
/// with the exposure together.
/// Soak: the level's mirror and one still are over 10 s on lavapipe.
#[test]
#[ignore = "soak"]
fn ore_beacon_golden_orders_the_kinds() {
    let Some(mut level) = vein_level_three() else {
        return;
    };
    let kinds = flythrough::cave::OreKinds::three(&level.world.materials()).expect("three kinds");
    let mut frame = beacon_frame(&mut level, false);
    let camera: Camera = flythrough::BEACON_POSE.camera();
    for _ in 0..STILL_FRAMES {
        frame.render_once(&level.gpu, &camera, &LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&level.device, &level.queue, frame.target());
    println!("ore_beacon.png: eye {:+.3} EV", eye_ev(&level, &frame));
    assert_golden("ore_beacon.png", &img);

    let internal = frame.internal_size();
    let rec = svet_render::debug::read_rgba16u(
        &level.device,
        &level.queue,
        svet_render::debug::hit_records(&frame),
    );
    // Per kind (dim, ore, beacon): the summed display luma, the summed linear luma and the
    // pixel count.
    let mut sums = [(0.0f64, 0.0f64, 0usize); 3];
    for i in 0..WIDTH * HEIGHT {
        let (x, y) = (i % WIDTH, i / WIDTH);
        let (u, v) = (x * internal[0] / WIDTH, y * internal[1] / HEIGHT);
        let r = rec[(v * internal[0] + u) as usize];
        if r[3] & 1 == 0 {
            continue;
        }
        if let Some(k) = kinds.ids.iter().position(|&id| id == r[2]) {
            let p = &img[4 * i as usize..4 * i as usize + 4];
            sums[k].0 += luma(p);
            sums[k].1 += linear_luma(p);
            sums[k].2 += 1;
        }
    }
    let shown = sums.map(|(s, _, n)| s / n.max(1) as f64);
    let mean = sums.map(|(_, s, n)| s / n.max(1) as f64);
    println!(
        "ore_beacon.png: dim {} px mean {:.2} linear {:.3}, ore {} px mean {:.2} linear {:.3}, beacon {} px mean {:.2} linear {:.3} (display /255); linear beacon / ore {:.3}, ore / dim {:.3}",
        sums[0].2,
        shown[0],
        mean[0],
        sums[1].2,
        shown[1],
        mean[1],
        sums[2].2,
        shown[2],
        mean[2],
        mean[2] / mean[1],
        mean[1] / mean[0]
    );
    assert!(
        sums.iter().all(|&(_, _, n)| n > 0),
        "every kind is on screen: {sums:?}"
    );
    assert!(mean[2] > mean[1], "the beacon over the ore: {mean:?}");
    assert!(mean[1] > mean[0], "the ore over the dim: {mean:?}");
}

/// The eye's swing past a beacon: from `BEACON_FAR_POSE`, 240 frames still, then 600 frames
/// flying to `BEACON_POSE`'s point, then a turn of 180 degrees there over 120 frames and 120
/// more still, the lamp off and then on; the eye's highest and lowest exposure over the flight
/// and the turn differ by at most 2.0 EV in each (Plan 0119's line for the vein). Soak: 2160
/// frames on lavapipe.
#[test]
#[ignore = "soak"]
fn the_eye_swings_at_most_two_ev_past_a_beacon() {
    let Some(mut level) = vein_level_three() else {
        return;
    };
    let mut frame = beacon_frame(&mut level, false);
    for lamp in [false, true] {
        frame.apply_settings(&cave_settings(lamp));
        frame.reset_exposure();
        let (a, b) = (flythrough::BEACON_FAR_POSE, flythrough::BEACON_POSE);
        let mut cam = a.camera();
        for _ in 0..240 {
            frame.render_once(&level.gpu, &cam, &LightSettings::default());
        }
        let mut evs = Vec::new();
        for i in 1..=600 {
            let t = i as f32 / 600.0;
            cam.position = [0, 1, 2]
                .map(|k| a.position[k] + (b.position[k] - a.position[k]) * t)
                .into();
            frame.render_once(&level.gpu, &cam, &LightSettings::default());
            evs.push(eye_ev(&level, &frame));
        }
        for i in 1..=240 {
            let t = (i as f32 / 120.0).min(1.0);
            cam.yaw = (a.yaw_deg + 180.0 * t).to_radians();
            frame.render_once(&level.gpu, &cam, &LightSettings::default());
            evs.push(eye_ev(&level, &frame));
        }
        let hi = evs.iter().copied().fold(f64::MIN, f64::max);
        let lo = evs.iter().copied().fold(f64::MAX, f64::min);
        println!(
            "lamp {lamp}: highest {hi:+.2} EV, lowest {lo:+.2} EV, swing {:.2} EV",
            hi - lo
        );
        assert!(
            hi - lo <= 2.0,
            "lamp {lamp}: the eye swings {:.2} EV",
            hi - lo
        );
    }
}
