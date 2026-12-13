use super::*;

/// The exposure pass parses and validates headless, after the prelude.
#[test]
fn exposure_wgsl_validates_through_naga() {
    let source = exposure_source();
    let module = wgpu::naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("exposure.wgsl parses: {}", e.emit_to_string(&source)));
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("exposure.wgsl validates: {e:?}"));
}

/// The state and the uniform are the shader's sizes: 28 bytes and 112; a meter tile is 16.
#[test]
fn the_state_and_the_uniform_have_the_shaders_layout() {
    assert_eq!(size_of::<ExposureState>(), 28);
    assert_eq!(size_of::<ExposureUniform>(), 112);
    assert_eq!(METER_TILE_BYTES, 16);
}

/// The centre weight is 1 + strength at the centre and falls to 1 far out; the average
/// weighs 1 everywhere.
#[test]
fn the_center_weight_peaks_at_one_plus_strength() {
    let c = Metering::default();
    assert_eq!(c.weight(0.0), 4.0);
    assert!((c.weight(0.5) - (1.0 + 3.0 * (-0.5f32).exp())).abs() < 1e-6);
    assert!((c.weight(5.0) - 1.0).abs() < 1e-6);
    assert_eq!(Metering::Average.weight(0.0), 1.0);
}

/// The reference model's worked numbers (Plan 0040): from `a = -4` toward `t = -8` the
/// floor `-6` is reached at `2 ln 2` s, and the rod stage leaves `2 exp(-(t - 2 ln 2) / 10)`;
/// toward bright the step is `4 exp(-t / 0.15)`; a step of 0 holds; `instant` jumps.
#[test]
fn the_reference_step_follows_the_two_stage_curve() {
    let e = AutoExposure {
        rate_ev_s: 0.0,
        ..AutoExposure::eye()
    };
    let a = |t: f64| e.step(-4.0, -8.0, t);
    let floor_at = 2.0 * std::f64::consts::LN_2;
    assert!((a(floor_at) + 6.0).abs() < 1e-12);
    assert!((a(0.5) - (-8.0 + 4.0 * (-0.25f64).exp())).abs() < 1e-12);
    for t in [2.0, 4.0, 16.0] {
        let want = -8.0 + 2.0 * (-(t - floor_at) / 10.0).exp();
        assert!((a(t) - want).abs() < 1e-12, "{t}: {} {want}", a(t));
    }
    // Stepping in frames lands on the closed form.
    let mut x = -4.0;
    for _ in 0..600 {
        x = e.step(x, -8.0, 1.0 / 60.0);
    }
    assert!((x - a(10.0)).abs() < 1e-9, "{x} {}", a(10.0));
    assert!(
        (e.step(-8.0, -4.0, 0.15) - (-4.0 - 4.0 * (-1f64).exp())).abs() < 1e-6,
        "tau_light is 0.15 in f32"
    );
    assert_eq!(e.step(-5.3, -8.0, 0.0), -5.3);
    assert_eq!(AutoExposure::instant().step(-5.3, -8.0, 1.0 / 60.0), -8.0);
    assert!((e.exposure(-6.0) - f64::from(0.18f32) * 64.0).abs() < 1e-9);
    assert_eq!(e.exposure(-8.0), 16.0);
    assert_eq!(e.exposure(-12.0), 16.0);
    let s = AutoExposure::symmetric(2.0);
    assert!((s.step(-1.0, -3.0, 0.5) - (-3.0 + 2.0 * (-1f64).exp())).abs() < 1e-12);
}

/// The frame after a step of `d` EV toward a brighter meter by which the capped eye is within
/// 1/64 EV of its target, from the model's constants: with `r` the per-frame cap and `tau`
/// ADR-0033's light constant in frames, the cap binds while the gap exceeds `tau r`, then the
/// exponential tail decays from there, plus 2 frames of rounding.
pub(crate) fn landing_frame(d: f64, r: f64, tau: f64) -> u32 {
    ((d - tau * r) / r).ceil() as u32 + (tau * (64.0 * tau * r).ln()).ceil() as u32 + 2
}

/// ADR-0076 rule 5 (Plan 0094 Phase 4, the rate of Phase 7a): at the default rate and `dt`
/// 1/60 a 2 EV step toward a brighter meter moves the adapted level by at most the rate's
/// frame step (1/16 EV at 3.75 EV/s) within 1/256, monotonically, the first step being the
/// cap, and is within 1/64 EV of the target by [`landing_frame`] (the frame it reaches printed);
/// a long `dt` steps no further than a 15 fps frame's; with the rate 0 the step is
/// ADR-0033's; a still meter holds the level.
#[test]
fn the_rate_caps_a_step() {
    let e = AutoExposure::eye();
    assert_eq!(e.rate_ev_s, DEFAULT_EXPOSURE_RATE_EV_S);
    let dt = 1.0 / 60.0;
    let r_f = f64::from(DEFAULT_EXPOSURE_RATE_EV_S) * dt;
    let landing = landing_frame(2.0, r_f, f64::from(e.tau_light) / dt);
    let (a0, t) = (-4.0, -2.0);
    let mut a = a0;
    let mut trace = vec![a];
    let mut reached = None;
    for k in 1..=160 {
        let next = e.step(a, t, dt);
        assert!(
            next >= a && next <= t,
            "monotonic toward the target: {a} -> {next}"
        );
        assert!((next - a) <= r_f + 1.0 / 256.0, "{a} -> {next}");
        a = next;
        trace.push(a);
        if reached.is_none() && (a - t).abs() <= 1.0 / 64.0 {
            reached = Some(k);
        }
    }
    println!(
        "reading: a 2 EV step at {DEFAULT_EXPOSURE_RATE_EV_S} EV/s is within 1/64 EV at frame \
         {reached:?}, the derived landing frame {landing}"
    );
    assert!(
        reached.is_some_and(|k| k <= landing),
        "{reached:?} {landing}"
    );
    assert!((trace[1] - (a0 + r_f)).abs() <= 1.0 / 256.0, "{trace:?}");
    let long = e.step(a0, t, 1.0);
    assert!((long - a0 - f64::from(DEFAULT_EXPOSURE_RATE_EV_S * MAX_RATE_DT)).abs() < 1e-6);
    let free = AutoExposure {
        rate_ev_s: 0.0,
        ..e
    };
    assert!(
        free.step(a0, t, dt) > a0 + r_f,
        "ADR-0033's bright step is faster"
    );
    assert_eq!(e.step(-3.0, -3.0, dt), -3.0);
    assert!((AutoExposure::eye().step(-3.0, -3.0 + 1.0 / 128.0, dt) + 3.0).abs() <= 1.0 / 64.0);
}

/// The owner's window of 2026-12-04: the default eye compensates at strength 0.5 under a
/// constant ceiling of +4 EV.
#[test]
fn the_default_is_half_strength_under_a_constant_ceiling() {
    let d = AutoExposure::default();
    assert_eq!(d, AutoExposure::eye());
    assert_eq!((d.strength, d.max), (0.5, 16.0));
    assert_eq!(d.strength, DEFAULT_EXPOSURE_STRENGTH);
}

/// At strength 1 the target is the meter bit for bit, so every step over a grid
/// of adapted levels, meters, frame steps and pivots (the sunlit ground's by day and at
/// night, and the no-sky one) is the step toward the meter itself; the uniform carries
/// exactly 1.
#[test]
fn strength_1_steps_bit_identically_to_the_meter() {
    use std::f32::consts::PI;
    let eye = AutoExposure {
        strength: 1.0,
        ..AutoExposure::eye()
    };
    assert_eq!(eye.strength, 1.0);
    let mut u = ExposureUniform::default();
    u.set_auto(&eye, true);
    assert_eq!(u.ev_strength.to_bits(), 1f32.to_bits());
    let pivots = [
        eye.pivot_log2(Some(ground_irradiance([PI * 2400.0; 3], 0.0))),
        eye.pivot_log2(Some(ground_irradiance([PI * 1e-3; 3], 0.0))),
        eye.pivot_log2(None),
    ];
    let levels = [-12.0, -6.5, -2.473, 0.0, 1.25, 7.9, 11.0];
    let one = |a: AutoExposure| AutoExposure { strength: 1.0, ..a };
    for a in [
        eye,
        one(AutoExposure::symmetric(1.5)),
        one(AutoExposure::instant()),
    ] {
        for &p in &pivots {
            for &adapted in &levels {
                for &metered in &levels {
                    for dt in [0.0, 1.0 / 144.0, 1.0 / 60.0, 0.25, 3.0] {
                        let today = a.step(adapted, metered, dt);
                        let now = a.step(adapted, a.target(metered, p), dt);
                        assert_eq!(now.to_bits(), today.to_bits(), "{adapted} {metered} {dt}");
                    }
                }
            }
        }
    }
}

/// At strength 0.5 the target sits half as many EV from the pivot as the meter, for a dark
/// and a bright meter, under a sky (pivot `log2(0.5 E / pi)`, the luminance of the sunlit
/// albedo-0.5 face) and with no sky (pivot `log2 key`, exposure 1.0); the settled exposure (before the clamps: limits wide open)
/// then sits half as many EV from the pivot's exposure. The rate cap still bounds the step.
#[test]
fn strength_half_halves_the_ev_distance_from_the_pivot() {
    use std::f32::consts::PI;
    let half = AutoExposure {
        strength: 0.5,
        min: 2f32.powi(-30),
        max: 2f32.powi(30),
        ..AutoExposure::eye()
    };
    let day = Some(ground_irradiance([PI * 2400.0; 3], 0.0));
    let day_pivot = half.pivot_log2(day);
    assert!(
        (day_pivot - (0.5f64 * 2400.0).log2()).abs() < 1e-5,
        "{day_pivot}"
    );
    let cave_pivot = half.pivot_log2(None);
    assert_eq!(cave_pivot, f64::from(half.key).log2());
    assert!((half.exposure(cave_pivot) - 1.0).abs() < 1e-12);
    assert_eq!(half.pivot_log2(Some(0.0)), cave_pivot);
    let mut u = ExposureUniform::default();
    u.set_auto(&half, true);
    assert_eq!((u.pivot_sky, u.ev_strength), (1.0, 0.5));
    u.set_auto(&half, false);
    assert_eq!(u.pivot_sky, 0.0);
    for (p, metered) in [
        (day_pivot, day_pivot - 3.0),
        (day_pivot, day_pivot + 3.0),
        (cave_pivot, -9.0),
        (cave_pivot, 2.5),
    ] {
        let t = half.target(metered, p);
        assert!(
            ((t - p) - 0.5 * (metered - p)).abs() < 1e-12,
            "{metered} -> {t}"
        );
        let settled = AutoExposure::instant().step(0.0, t, 1.0);
        let full = half.exposure(metered).log2();
        let pulled = half.exposure(settled).log2();
        let pivot_ev = half.exposure(p).log2();
        assert!(((pulled - pivot_ev) - 0.5 * (full - pivot_ev)).abs() < 1e-9);
        let capped = half.step(p, t, 1.0 / 60.0) - p;
        let r = f64::from(half.rate_ev_s) / 60.0;
        assert!(capped.abs() <= r + 1e-12, "{capped} over the cap {r}");
        assert_eq!(capped.signum(), (t - p).signum());
    }
}
