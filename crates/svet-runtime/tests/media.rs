//! CPU tests for `svet_runtime::media::ThermalEmitter` (`ADR-0133`, `Plan 0181` Phase 2).

use svet_render::{Light, MAX_LIGHTS, MAX_MEDIA_VOLUMES, MediaVolume};
use svet_runtime::media::{ThermalEmitter, sample_prioritized};

#[test]
fn thermal_emitter_sample_is_deterministic_and_bounded_smoothly() {
    let emitter = ThermalEmitter {
        seed: 42,
        base_m: [10.0, 20.0, 1.5],
        radius_m: 0.45,
        height_m: 2.6,
        peak_temp_k: 2900.0,
        smoke_density: 1.2,
        buoyancy_m_s: 1.8,
        wind_m_s: [0.2, -0.1, 0.0],
        light_intensity: 800.0,
        light_bounce: true,
    };

    // Identical `(seed, t_s)` produces bit-identical volumes and lights.
    for &t_s in &[0.0_f32, 0.25, 1.37, 42.5, 3600.25] {
        assert_eq!(emitter.sample(t_s), emitter.sample(t_s));
    }

    // Distinct seeds yield distinct flicker phases.
    let other = ThermalEmitter {
        seed: 99,
        ..emitter
    };
    assert_ne!(
        emitter.sample(0.5).light.unwrap().intensity,
        other.sample(0.5).light.unwrap().intensity
    );

    // Smooth modulation strictly inside `[0.75, 1.25] * light_intensity` with zero NaN/negative.
    let mut min_ratio = f32::INFINITY;
    let mut max_ratio = f32::NEG_INFINITY;
    let mut prev_ratio: Option<f32> = None;
    let mut max_step = 0.0_f32;
    let dt = 1.0 / 60.0;
    for step in 0..1200 {
        let t_s = step as f32 * dt;
        let s = emitter.sample(t_s);
        let l = s.light.expect("coupled light");
        assert!(l.intensity.is_finite() && l.intensity >= 0.0);
        assert!(l.color.iter().all(|c| c.is_finite() && *c >= 0.0));
        assert!(l.color[0] > l.color[1] && l.color[1] > l.color[2]);
        assert_ne!(l.flags & Light::BOUNCE, 0);
        let ratio = l.intensity / emitter.light_intensity;
        assert!(
            (0.75..=1.25).contains(&ratio),
            "ratio {ratio} escaped [0.75, 1.25] at t={t_s}"
        );
        min_ratio = min_ratio.min(ratio);
        max_ratio = max_ratio.max(ratio);
        if let Some(p) = prev_ratio {
            max_step = max_step.max((ratio - p).abs());
        }
        prev_ratio = Some(ratio);
    }
    assert!(
        max_ratio - min_ratio > 0.25,
        "flicker must visibly modulate intensity: [{min_ratio}, {max_ratio}]"
    );
    assert!(
        max_step < 0.08,
        "flicker must vary smoothly per 60 Hz frame, got max step {max_step}"
    );

    // Non-finite time or negative intensity never emits NaN or negative radiance.
    let bad = ThermalEmitter {
        light_intensity: -10.0,
        peak_temp_k: f32::NAN,
        ..emitter
    };
    let s_bad = bad.sample(f32::NAN);
    assert!(s_bad.light.is_none());
    assert!(s_bad.volume.params.iter().all(|x| x.is_finite()));

    let s_nan_t = emitter.sample(f32::INFINITY);
    let l_nan_t = s_nan_t.light.expect("still emits safe light");
    assert_eq!(l_nan_t.intensity, emitter.light_intensity);
}

#[test]
fn static_fog_and_smoke_emitters_stay_strictly_constant_at_rest() {
    let static_smoke = ThermalEmitter {
        seed: 7,
        base_m: [0.0, 0.0, 0.0],
        radius_m: 1.0,
        height_m: 3.0,
        peak_temp_k: 0.0,
        smoke_density: 0.8,
        buoyancy_m_s: 0.5,
        wind_m_s: [0.0; 3],
        light_intensity: 200.0,
        light_bounce: false,
    };
    let rest_fire = ThermalEmitter {
        seed: 13,
        peak_temp_k: 2800.0,
        buoyancy_m_s: 0.0,
        wind_m_s: [0.0; 3],
        light_intensity: 500.0,
        light_bounce: false,
        ..static_smoke
    };
    let ref_smoke = static_smoke.sample(0.0);
    let ref_rest = rest_fire.sample(0.0);
    assert_eq!(ref_smoke.light.unwrap().intensity, 200.0);
    assert_eq!(ref_smoke.light.unwrap().flags & Light::BOUNCE, 0);
    assert_eq!(ref_rest.light.unwrap().intensity, 500.0);
    for &t_s in &[0.1_f32, 1.5, 17.3, 123.45] {
        assert_eq!(
            static_smoke.sample(t_s),
            ref_smoke,
            "static smoke emitter must stay bit-constant across time (ADR-0076)"
        );
        assert_eq!(
            rest_fire.sample(t_s),
            ref_rest,
            "zero-velocity emitter must stay bit-constant across time (ADR-0076)"
        );
    }
}

#[test]
fn prioritization_caps_at_max_lights_and_volumes_by_camera_distance() {
    let mut emitters = Vec::new();
    // Place 40 emitters at distances 1 m..40 m along +X; interleave uncoupled smoke plumes so
    // uncoupled emitters do not steal light slots from farther lit braziers.
    for i in 0..40u32 {
        let dist_m = (40 - i) as f32;
        emitters.push(ThermalEmitter {
            seed: i + 1,
            base_m: [dist_m, 0.0, 0.0],
            light_intensity: if i % 2 == 0 { 500.0 } else { 0.0 },
            ..ThermalEmitter::default()
        });
    }

    let sampled = sample_prioritized(
        &emitters,
        1.25,
        [0.0, 0.0, 0.0],
        0.10,
        MAX_MEDIA_VOLUMES + 10,
        MAX_LIGHTS + 4,
    );
    assert_eq!(sampled.volumes.len(), MAX_MEDIA_VOLUMES);
    assert_eq!(sampled.lights.len(), MAX_LIGHTS);

    // Volumes are strictly ordered by ascending distance from camera (1.0 m .. 32.0 m).
    for (k, v) in sampled.volumes.iter().enumerate() {
        assert_eq!(v.center_m[0], (k + 1) as f32);
        assert_eq!(
            v.flags,
            MediaVolume::SHAPE_PLUME | MediaVolume::THERMAL_BLACKBODY
        );
    }

    // Lights hold only the 16 nearest coupled emitters (`light_intensity > 0`: even `i` ->
    // distances 2.0, 4.0, ..., 32.0 m -> voxel x = 20, 40, ..., 320).
    for (k, l) in sampled.lights.iter().enumerate() {
        let expected_x_vox = ((k + 1) * 2) as f32 * 10.0;
        assert!(
            (l.pos[0] - expected_x_vox).abs() < 1e-4,
            "slot {k}: expected x={expected_x_vox}, got {}",
            l.pos[0]
        );
    }

    // Tighter light cap (e.g. when headlamp or user lights occupy slots) is respected.
    let capped = sample_prioritized(&emitters, 1.25, [0.0; 3], 0.10, 6, 4);
    assert_eq!(capped.volumes.len(), 6);
    assert_eq!(capped.lights.len(), 4);
}
