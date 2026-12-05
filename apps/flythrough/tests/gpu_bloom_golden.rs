//! Golden images of the bloom (ADR-0096) on the software adapter (lavapipe): the showcase's
//! hall at the floor profile (the floor form, 3 levels) and the rich profile (the rich form, 5
//! levels), and the level's ore vein with the lamp off under the cave's exposure (the floor
//! form), the threshold, knee and strength at their defaults. `SVET_BLESS=1` rewrites them.

mod support;

use support::showcase::*;
use support::*;
use svet_render::test_support::FrameSetters;
use svet_render::{Profile, RenderSettings};

/// The hall in `p`, or in `p` with the bloom off.
fn bloom_hall(p: Profile, bloom: bool) -> Option<Vec<u8>> {
    let table = flythrough::showcase_materials();
    let mut s = RenderSettings::profile(p);
    if !bloom {
        s.bloom_levels = 0;
    }
    showcase_hall_with(&table, SHOWCASE_FRAMES, Some(s), &[]).map(|(img, _)| img)
}

/// `bloom_floor_hall.png`: the hall at the floor profile, its bloom at 3 levels, held to the
/// goldens' floor (0.1 % of pixels over 2/255), and differing from the same view with the bloom
/// off in more than that share, so the glow reached the frame.
#[test]
#[ignore = "soak"]
fn bloom_floor_hall_golden() {
    let Some(img) = bloom_hall(Profile::Floor, true) else {
        return;
    };
    assert_eq!(RenderSettings::profile(Profile::Floor).bloom_levels, 3);
    assert_golden("bloom_floor_hall.png", &img);
    let off = bloom_hall(Profile::Floor, false).expect("the adapter rendered once");
    let f = fraction_differing(&img, &off, 2);
    println!(
        "bloom_floor_hall.png: {:.4} % of pixels differ from the hall with the bloom off by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the bloom off", f * 100.0);
}

/// `bloom_rich_hall.png`: the hall at the rich profile, its bloom at 5 levels, held to the
/// goldens' floor, and differing from the floor profile's image in more than 0.1 % of pixels by
/// more than 2/255: the rich form's wider halo is visible (Rich also draws the colour's AO
/// ramp, which needs colour rows this view does not set).
#[test]
#[ignore = "soak"]
fn bloom_rich_hall_golden() {
    let Some(img) = bloom_hall(Profile::Rich, true) else {
        return;
    };
    assert_eq!(RenderSettings::profile(Profile::Rich).bloom_levels, 5);
    assert_golden("bloom_rich_hall.png", &img);
    let floor = bloom_hall(Profile::Floor, true).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "bloom_rich_hall.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the floor", f * 100.0);
}

/// The level's ore vein at `VEIN_POSE`, the lamp on or off (`lamp`), at the floor profile with the cave's start
/// exposure the fly-through sets (its ceiling and highlight protection's bound on the pull,
/// `flythrough::cli::CAVE_EXPOSURE_MAX_EV` and `CAVE_HIGHLIGHT_PULL_EV`, as
/// `OutdoorArgs::set_ceiling_and_pull` reads them), the bloom at the profile's levels or
/// off: the 320 x 180 still after [`VEIN_FRAMES`] frames, and the ore's own pixels (the output
/// pixels whose internal hit record is a hit on any of the ore's kinds' rows).
fn vein_still(
    level: &mut support::stillness::VeinLevel,
    bloom: bool,
    lamp: bool,
) -> (Vec<u8>, Vec<bool>) {
    use svet_render::{Frame, LightSettings, exposure::Exposure};
    let (device, queue) = (&level.device, &level.queue);
    let mut s = RenderSettings::profile(Profile::Floor);
    if !bloom {
        s.bloom_levels = 0;
    }
    match &mut s.lighting.exposure {
        Exposure::Auto(a) => {
            a.max = flythrough::cli::CAVE_EXPOSURE_MAX_EV.exp2();
            a.highlight_max_pull_ev = Some(flythrough::cli::CAVE_HIGHLIGHT_PULL_EV);
        }
        Exposure::Manual(_) => panic!("the floor profile meters"),
    }
    let output = [WIDTH, HEIGHT];
    let internal = s.scale.internal(output);
    let mut frame = Frame::with_sizes(device, queue, internal, output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings {
            sharpness: 0.5,
            ..svet_render::settings::Fsr2Settings::default()
        },
    ));
    s.lighting.lamp = lamp;
    frame.apply_settings(&s);
    frame.set_dt(1.0 / 60.0);
    frame.reset_exposure();
    let pose = support::stillness::VEIN_POSE;
    let camera = pose.camera();
    bake_around(
        &mut level.gpu,
        &mut frame,
        &level.world,
        pose.position.map(|c| c.floor() as i32),
        support::stillness::STILL_BAKE.0,
        support::stillness::STILL_BAKE.1,
    );
    for _ in 0..VEIN_FRAMES {
        frame.render_once(&level.gpu, &camera, &LightSettings::default());
    }
    let e = svet_render::exposure::ExposureState::from_bytes(&svet_render::debug::read_buffer(
        device,
        queue,
        svet_render::debug::exposure_state(&frame),
        0,
        32,
    ));
    println!(
        "vein, lamp {lamp}, bloom {}: eye {:+.3} EV",
        if bloom { s.bloom_levels } else { 0 },
        f64::from(e.current).log2()
    );
    let rec =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(&frame));
    // Every ore kind the level's table holds (the one row under `OreKinds::ONE`).
    let ores = flythrough::cave::OreKinds::three(level.world.materials())
        .map_or(vec![flythrough::cave::ORE], |k| k.ids.to_vec());
    let ore: Vec<bool> = (0..output[0] * output[1])
        .map(|i| {
            let (x, y) = (i % output[0], i / output[0]);
            let (u, v) = (x * internal[0] / output[0], y * internal[1] / output[1]);
            let r = rec[(v * internal[0] + u) as usize];
            r[3] & 1 != 0 && ores.contains(&r[2])
        })
        .collect();
    let per_row: Vec<(u16, usize)> = ores
        .iter()
        .map(|&id| {
            let n = rec.iter().filter(|r| r[3] & 1 != 0 && r[2] == id).count();
            (id, n)
        })
        .collect();
    println!("vein, lamp {lamp}: internal hit pixels per ore row (id, count) {per_row:?}");
    (
        svet_render::debug::read_rgba8(device, queue, frame.target()),
        ore,
    )
}

/// The vein still's frames: the exposure settles from its reset and FSR 2's history fills.
const VEIN_FRAMES: u32 = 64;

/// The Rec. 709 luma of an rgba8 pixel, in /255.
fn luma(p: &[u8]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// Each output pixel's Euclidean distance in pixels to the nearest pixel of `mask`.
fn distance_to(mask: &[bool]) -> Vec<f64> {
    let w = WIDTH as i64;
    let inside: Vec<(i64, i64)> = (0..mask.len() as i64)
        .filter(|&i| mask[i as usize])
        .map(|i| (i % w, i / w))
        .collect();
    (0..mask.len() as i64)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            inside
                .iter()
                .map(|&(a, b)| (((x - a).pow(2) + (y - b).pow(2)) as f64).sqrt())
                .fold(f64::INFINITY, f64::min)
        })
        .collect()
}

/// The mean luma in /255 of `img` over the pixels whose distance lies in `[lo, hi]`, and their
/// count.
fn ring_mean(img: &[u8], d: &[f64], lo: f64, hi: f64) -> (f64, usize) {
    let px: Vec<f64> = img
        .chunks(4)
        .zip(d)
        .filter(|(_, d)| (lo..=hi).contains(*d))
        .map(|(p, _)| luma(p))
        .collect();
    (px.iter().sum::<f64>() / px.len().max(1) as f64, px.len())
}

/// `bloom_vein_golden.png`: the vein still under the fly-through's default ore kinds (dim, ore
/// and beacon, the material file's emission) with the lamp off at the floor profile, its bloom
/// at 3 levels, held to the goldens' floor (0.1 % of pixels over 2/255). Soak: one still is
/// about 10 s on lavapipe.
#[test]
#[ignore = "soak"]
fn bloom_vein_golden() {
    let Some(mut level) = support::stillness::vein_level_three() else {
        return;
    };
    let (img, _) = vein_still(&mut level, true, false);
    assert_golden("bloom_vein.png", &img);
}

/// The glow lies outside the emitter: in the vein still with the lamp off, the mean display
/// luma of the ring 4 to 12 pixels from the ore's own pixels (their hit records at the bloom
/// off) is higher at the floor's 3 levels than with the bloom off by at least 4/255, and the
/// ring 40 to 44 pixels out moves by under 0.5/255 (unchanged on the display; the floor
/// form's footprint ends before it). Soak: two stills, about 20 s on lavapipe.
#[test]
#[ignore = "soak"]
fn the_glow_is_outside_the_emitter() {
    let Some(mut level) = support::stillness::vein_level() else {
        return;
    };
    let (off, ore) = vein_still(&mut level, false, false);
    let (on, _) = vein_still(&mut level, true, false);
    let n = ore.iter().filter(|&&o| o).count();
    assert!(n > 1000, "the ore covers {n} pixels");
    let d = distance_to(&ore);
    let (near_off, near_n) = ring_mean(&off, &d, 4.0, 12.0);
    let (near_on, _) = ring_mean(&on, &d, 4.0, 12.0);
    let (far_off, far_n) = ring_mean(&off, &d, 40.0, 44.0);
    let (far_on, _) = ring_mean(&on, &d, 40.0, 44.0);
    println!(
        "ore {n} px; ring 4..12 ({near_n} px) {near_off:.3} -> {near_on:.3}; ring 40..44 ({far_n} px) {far_off:.3} -> {far_on:.3}"
    );
    assert!(near_n > 0 && far_n > 0, "both rings hold pixels");
    assert!(
        near_on - near_off >= 4.0,
        "the near ring rises {:.3}/255",
        near_on - near_off
    );
    assert!(
        (far_on - far_off).abs() < 0.5,
        "the far ring moves {:.3}/255",
        far_on - far_off
    );
}
