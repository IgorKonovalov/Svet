use super::*;
use crate::settings::{ApplyClass, Profile, RenderSettings};

#[test]
fn weather_uniform_is_pod_aligned_and_within_1024_bytes() {
    assert_eq!(size_of::<WeatherUniform>(), 1008);
    assert!(size_of::<WeatherUniform>() <= 1024);
    assert_eq!(align_of::<WeatherUniform>(), 4);
    let u = WeatherUniform {
        info: [
            WEATHER_FLAG_ACTIVE | WEATHER_FLAG_STORM_FRONT | WEATHER_FLAG_ZONES,
            WeatherQuality::High as u32,
            7,
            123,
        ],
        precip: [0.8, 0.0, 0.9, 0.5],
        moisture: [0.7, 0.4, 0.6, 0.0],
        wind_wash: [5.0, -2.0, 0.3, 2.05],
        flash: [0.82, 0.90, 1.0, 0.25],
        fall_origin: [10.0, -20.0, 0.2, 1024.0],
        fall_slant: [0.25, 0.0, 250.0, 1.0 / 204.8],
        precip_params: [1.6, 0.9, 12.0, 4.0],
        storm_axis: [1.0, 0.0, 0.0, 0.0],
        storm_timing: [6.5, 1.0, 0.5, 30.0 / 3300.0],
        curtain_bow: [1.0, 0.4, 0.7, 45.0],
        discharge: [0.8, 0.9, 0.4, 0.02],
        impact_pos: [100.0, 50.0, 0.0, 0.85],
        pocket_pos: [120.0, 60.0, 1800.0, 1.0],
        zone_info: [1, 0, 0, 0],
        zones: [WeatherZoneGpu::default(); MAX_WEATHER_ZONES],
    };
    let bytes = bytemuck::bytes_of(&u);
    assert_eq!(bytes.len(), 1008);
    let round: WeatherUniform = *bytemuck::from_bytes(bytes);
    assert_eq!(round, u);
}

#[test]
fn weather_quality_and_set_weather_are_covered_in_render_settings() {
    assert_eq!(RenderSettings::class_of("weather"), Some(ApplyClass::Live));
    assert!(
        RenderSettings::SETTERS
            .iter()
            .any(|&(s, fields)| s == "set_weather_quality" && fields == ["weather"])
    );
    assert!(
        RenderSettings::NOT_SETTINGS
            .iter()
            .any(|&(s, _)| s == "set_weather")
    );
    assert_eq!(
        RenderSettings::profile(Profile::Portable).weather,
        WeatherQuality::Low
    );
    assert_eq!(
        RenderSettings::profile(Profile::Floor).weather,
        WeatherQuality::Medium
    );
    assert_eq!(
        RenderSettings::profile(Profile::Performance).weather,
        WeatherQuality::Medium
    );
    assert_eq!(
        RenderSettings::profile(Profile::High).weather,
        WeatherQuality::Medium
    );
    assert_eq!(
        RenderSettings::profile(Profile::Rich).weather,
        WeatherQuality::High
    );
    assert_eq!(WeatherQuality::Off.tiles_per_frame(), 0);
    assert_eq!(WeatherQuality::Low.tiles_per_frame(), 16);
    assert_eq!(WeatherQuality::Medium.tiles_per_frame(), 64);
    assert_eq!(WeatherQuality::High.tiles_per_frame(), 64);
    assert!((WeatherQuality::Low.particle_scale() - 0.45).abs() < 1e-6);
    assert!((WeatherQuality::Medium.particle_scale() - 1.0).abs() < 1e-6);
    assert!((WeatherQuality::High.particle_scale() - 1.6).abs() < 1e-6);
}

#[test]
fn leaf_water_dries_much_faster_than_wetness_and_puddles_drain_slower() {
    let mut w = Weather::new(7);
    w.set_state_immediate(WeatherState::clear());
    w.set_moisture(SurfaceMoisture {
        wetness: 1.0,
        leaf_water: 1.0,
        puddles: 1.0,
        snow_cover: 0.0,
        aerosol_washout: 0.0,
    });
    // Measure time (in ticks) to dry from 1.0 to 0.5 under clear sky (S = 1.28).
    let mut t_leaf = None;
    let mut t_wet = None;
    let mut t_puddle = None;
    for t in 1..=10_000u64 {
        w.step(1);
        let m = w.moisture();
        if t_leaf.is_none() && m.leaf_water <= 0.5 {
            t_leaf = Some(t);
        }
        if t_wet.is_none() && m.wetness <= 0.5 {
            t_wet = Some(t);
        }
        if t_puddle.is_none() && m.puddles <= 0.5 {
            t_puddle = Some(t);
        }
        if t_leaf.is_some() && t_wet.is_some() && t_puddle.is_some() {
            break;
        }
    }
    let tl = t_leaf.expect("leaf_water reached 0.5") as f64;
    let tw = t_wet.expect("wetness reached 0.5") as f64;
    let tp = t_puddle.expect("puddles reached 0.5") as f64;
    let leaf_vs_wet_ratio = tw / tl;
    assert!(
        leaf_vs_wet_ratio > 2.5,
        "leaf_water must dry > 2.5x faster than wetness (got {leaf_vs_wet_ratio:.2}x: leaf {tl} ticks, wet {tw} ticks)"
    );
    assert!(
        tp > tw * 1.5,
        "puddles must drain slower than wetness (puddle {tp} ticks vs wet {tw} ticks)"
    );
}

#[test]
fn sustained_rain_lifts_aerosol_washout_and_attenuates_post_rain_sky_haze() {
    let mut w = Weather::new(11);
    w.set_state_immediate(WeatherState::storm());
    // 120 s of heavy rain (~6.7 * tau_wash) lifts aerosol_washout toward 1.0.
    w.step(120 * 60);
    let washed = w.moisture().aerosol_washout;
    assert!(
        washed > 0.95,
        "sustained rain should lift aerosol_washout toward 1.0 (got {washed})"
    );
    let base_haze = 50.0;
    let post_rain_haze = w.effective_sky_haze(base_haze);
    assert!(
        post_rain_haze < base_haze * 0.5,
        "washout must attenuate background sky_aerial haze ({post_rain_haze} vs {base_haze})"
    );
    // Switch rain -> 0 and verify slow recovery over 60 s (tau_recover = 180 s).
    w.set_state_immediate(WeatherState::clear());
    w.step(60 * 60);
    let after_60s = w.moisture().aerosol_washout;
    assert!(
        after_60s < washed && after_60s > 0.55,
        "aerosol_washout should recover slowly after rain stops (washed={washed}, 60s={after_60s})"
    );
    // After 15 minutes dry, washout drops substantially and haze climbs back toward base.
    w.step(900 * 60);
    let recovered = w.moisture().aerosol_washout;
    assert!(recovered < 0.05, "long dry recovery (got {recovered})");
    assert!(w.effective_sky_haze(base_haze) > post_rain_haze * 2.0);
}

#[test]
fn rain_on_snow_melts_more_than_2_5x_faster_than_dry_overcast() {
    let overcast = WeatherState {
        rain: 0.0,
        snow: 0.0,
        wind_m_s: [0.0, 0.0],
        cloud_coverage: 0.9,
        haze: 0.0,
        lightning_per_minute: 0.0,
    };
    let rain_on_snow = WeatherState {
        rain: 1.0,
        ..overcast
    };
    let full_snow = SurfaceMoisture {
        snow_cover: 1.0,
        ..SurfaceMoisture::default()
    };
    let mut dry = Weather::new(3);
    dry.set_state_immediate(overcast);
    dry.set_moisture(full_snow);

    let mut wet = Weather::new(3);
    wet.set_state_immediate(rain_on_snow);
    wet.set_moisture(full_snow);

    let mut t_dry = None;
    let mut t_wet = None;
    for t in 1..=20_000u64 {
        dry.step(1);
        wet.step(1);
        if t_dry.is_none() && dry.moisture().snow_cover <= 0.5 {
            t_dry = Some(t);
        }
        if t_wet.is_none() && wet.moisture().snow_cover <= 0.5 {
            t_wet = Some(t);
        }
        if t_dry.is_some() && t_wet.is_some() {
            break;
        }
    }
    let td = t_dry.expect("dry overcast melted to 0.5") as f64;
    let tw = t_wet.expect("rain-on-snow melted to 0.5") as f64;
    let speedup = td / tw;
    assert!(
        speedup > 2.5,
        "rain-on-snow must melt snow_cover > 2.5x faster than dry overcast (got {speedup:.2}x: dry {td}, rain {tw})"
    );
}

#[test]
fn tick_step_partitioning_is_bit_identical_for_strikes_and_cycle() {
    let cycle = WeatherCycle {
        enabled: true,
        period_ticks: 3_600,
    };
    let mut a = Weather::new(42);
    a.set_cycle(cycle);
    let mut b = Weather::new(42);
    b.set_cycle(cycle);

    let mut strikes_a = Vec::new();
    for _ in 0..36_000 {
        strikes_a.extend(a.step(1));
    }
    let mut strikes_b = Vec::new();
    for _ in 0..360 {
        strikes_b.extend(b.step(100));
    }
    assert_eq!(strikes_a, strikes_b);
    assert_eq!(a.state(), b.state());
    assert_eq!(a.target(), b.target());
    assert_eq!(a.moisture(), b.moisture());
    assert_eq!(a.tick(), b.tick());
    assert_eq!(a.wind_advect_m(), b.wind_advect_m());
    assert_eq!(a.flash_intensity(), b.flash_intensity());

    // Explicit lightning_per_minute > 0 emits deterministic partition-invariant strike lists.
    let lit_storm = WeatherState {
        lightning_per_minute: 6.0,
        ..WeatherState::storm()
    };
    let mut la = Weather::new(42);
    la.set_state_immediate(lit_storm);
    let mut lb = Weather::new(42);
    lb.set_state_immediate(lit_storm);
    let mut ls_a = Vec::new();
    for _ in 0..36_000 {
        ls_a.extend(la.step(1));
    }
    let mut ls_b = Vec::new();
    for _ in 0..360 {
        ls_b.extend(lb.step(100));
    }
    assert!(
        !ls_a.is_empty(),
        "explicit lightning_per_minute = 6.0 over 36_000 ticks must emit strikes"
    );
    assert_eq!(ls_a, ls_b);
    assert_eq!(la.flash_intensity(), lb.flash_intensity());
}

#[test]
fn storm_preset_emits_3d_bolts_without_uniform_flash_while_forced_flash_stays_intact() {
    assert!(WeatherState::storm().lightning_per_minute > 0.0);
    let mut storm = Weather::new(99);
    storm.set_state_immediate(WeatherState::storm());
    let events = storm.step(36_000);
    assert!(
        !events.is_empty(),
        "storm preset must emit deterministic 3D forked / sheet lightning strikes"
    );
    // Uniform full-screen flash stays 0 on automatic storm strikes (replaced by 3D bolts).
    assert_eq!(storm.flash_intensity(), 0.0);

    let forced = storm.trigger_flash(1.2);
    assert!(matches!(
        forced,
        WeatherEvent::LightningFlash { intensity, .. } if (intensity - 1.2).abs() < 1e-6
    ));
    assert!(storm.flash_intensity() >= 1.2);
}
