//! Headless unit tests for sample-free procedural storm and delayed-thunder synthesis
//! (`ADR-0134`, `Plan 0182` Phase 3).

use std::f32::consts::TAU;

use svet_audio::*;

use crate::support;

const MPV: f32 = 0.1;

fn mixer() -> Mixer {
    let mut m = Mixer::panning(MPV);
    m.set_mix(MixSettings::flat());
    m
}

/// Computes high-pass RMS energy above `cutoff_hz` (2nd-order cascaded one-pole high-pass)
/// over interleaved stereo `samples`.
fn highpass_rms(samples: &[f32], cutoff_hz: f32) -> f32 {
    let a = 1.0 - (-TAU * cutoff_hz / RATE as f32).exp();
    let mut lp1 = [0.0_f32; 2];
    let mut lp2 = [0.0_f32; 2];
    let mut sum = 0.0_f64;
    let frames = samples.len() / 2;
    for f in 0..frames {
        for c in 0..2 {
            let x = samples[2 * f + c];
            lp1[c] += a * (x - lp1[c]);
            let hp1 = x - lp1[c];
            lp2[c] += a * (hp1 - lp2[c]);
            let hp2 = hp1 - lp2[c];
            sum += f64::from(hp2) * f64::from(hp2);
        }
    }
    (sum / (2 * frames).max(1) as f64).sqrt() as f32
}

/// Broadband RMS over interleaved stereo `samples`.
fn rms(samples: &[f32]) -> f32 {
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len().max(1) as f64).sqrt() as f32
}

#[test]
fn idle_weather_emits_exact_zero_and_ram_fits_budget() {
    let mut m = mixer();
    assert!(
        m.weather_bytes() <= 1_300_000,
        "WeatherSynth fixed RAM {} B exceeds ~1.15 MiB budget",
        m.weather_bytes()
    );
    let mut out = vec![1.0_f32; 2 * 4 * BLOCK];
    m.render(&mut out, 4 * BLOCK);
    assert!(
        out.iter().all(|&s| s == 0.0),
        "idle WeatherSynth must emit exact 0.0"
    );
}

#[test]
fn storm_and_thunder_render_without_callback_allocations() {
    let mut m = mixer();
    let mut out = vec![0.0_f32; 2 * BLOCK];
    let ((), counts) = support::count(|| {
        m.apply(Command::SetWeatherAudio(WeatherAudio {
            rain: 0.9,
            wind: 0.8,
            snow: 0.0,
            storm: 1.0,
            gust: 0.7,
            wind_pan: 0.5,
            shelter: 0.2,
        }));
        m.apply(Command::TriggerThunder(ThunderStrike {
            distance_m: 150.0,
            pan: -0.4,
            strength: 1.0,
            seed: 42,
        }));
        m.apply(Command::TriggerThunder(ThunderStrike {
            distance_m: 600.0,
            pan: 0.6,
            strength: 0.8,
            seed: 99,
        }));
        for _ in 0..32 {
            m.render(&mut out, BLOCK);
        }
    });
    assert_eq!(
        counts,
        support::Counts::NONE,
        "WeatherSynth must perform 0 heap allocations/frees in callback"
    );
    assert!(out.iter().all(|s| s.is_finite()));
    assert!(rms(&out) > 0.01);
}

#[test]
fn shelter_cuts_spray_above_2500hz_by_12db_and_sustains_2_4s_runoff_drips() {
    let frames = RATE as usize; // 1.0 s measurement window after smoothing settles
    let mut m_open = mixer();
    m_open.apply(Command::SetWeatherAudio(WeatherAudio {
        rain: 1.0,
        shelter: 0.0,
        ..WeatherAudio::default()
    }));
    let mut warm = vec![0.0_f32; 2 * (RATE as usize / 2)];
    m_open.render(&mut warm, RATE as usize / 2);
    let mut open_out = vec![0.0_f32; 2 * frames];
    m_open.render(&mut open_out, frames);
    let open_hf = highpass_rms(&open_out, 2_500.0);

    let mut m_shel = mixer();
    m_shel.apply(Command::SetWeatherAudio(WeatherAudio {
        rain: 1.0,
        shelter: 1.0,
        ..WeatherAudio::default()
    }));
    m_shel.render(&mut warm, RATE as usize / 2);
    let mut shel_out = vec![0.0_f32; 2 * frames];
    m_shel.render(&mut shel_out, frames);
    let shel_hf = highpass_rms(&shel_out, 2_500.0);

    let cut_db = 20.0 * (open_hf / shel_hf.max(1e-9)).log10();
    assert!(
        cut_db >= 12.0,
        "shelter=1.0 must cut > 2.5 kHz spray by >= 12 dB (got {cut_db:.2} dB: open={open_hf:.5}, shel={shel_hf:.5})"
    );

    // Stop rain (`rain -> 0`) while sheltered: eaves/runoff drips must stay audible at t = 2.4 s.
    m_shel.apply(Command::SetWeatherAudio(WeatherAudio {
        rain: 0.0,
        shelter: 1.0,
        ..WeatherAudio::default()
    }));
    let mut skip = vec![0.0_f32; 2 * (RATE as usize / 2)];
    for _ in 0..4 {
        m_shel.render(&mut skip, RATE as usize / 2); // advance 2.0 s
    }
    let mut drip_window = vec![0.0_f32; 2 * (RATE as usize)]; // 2.0 s..3.0 s spanning 2.4 s
    m_shel.render(&mut drip_window, RATE as usize);
    let drip_rms = rms(&drip_window);
    assert!(
        drip_rms > 5e-4,
        "post-rain runoff drips must stay audible past 2.4 s (rms={drip_rms:.6})"
    );
}

#[test]
fn snow_damps_high_frequency_air_and_wind_rustle() {
    let frames = RATE as usize;
    let mut warm = vec![0.0_f32; 2 * (RATE as usize / 2)];

    let mut m_wind = mixer();
    m_wind.apply(Command::SetWeatherAudio(WeatherAudio {
        wind: 1.0,
        gust: 0.6,
        snow: 0.0,
        ..WeatherAudio::default()
    }));
    m_wind.render(&mut warm, RATE as usize / 2);
    let mut wind_out = vec![0.0_f32; 2 * frames];
    m_wind.render(&mut wind_out, frames);
    let wind_hf = highpass_rms(&wind_out, 2_500.0);

    let mut m_snow = mixer();
    m_snow.apply(Command::SetWeatherAudio(WeatherAudio {
        wind: 1.0,
        gust: 0.6,
        snow: 1.0,
        ..WeatherAudio::default()
    }));
    m_snow.render(&mut warm, RATE as usize / 2);
    let mut snow_out = vec![0.0_f32; 2 * frames];
    m_snow.render(&mut snow_out, frames);
    let snow_hf = highpass_rms(&snow_out, 2_500.0);

    let damp_db = 20.0 * (wind_hf / snow_hf.max(1e-9)).log10();
    assert!(
        damp_db >= 6.0,
        "snow=1.0 must damp HF rustle significantly (got {damp_db:.2} dB: wind={wind_hf:.5}, snow={snow_hf:.5})"
    );
}

#[test]
fn thunder_at_1029m_delays_3_00s_rolls_off_hf_vs_200m_and_ducks_rain_bed() {
    // 1. Exact 3.00 s (144,000 frames at 48 kHz) silence before onset at 1,029 m.
    let delay_frames = 3 * RATE as usize; // 144,000 frames
    let mut m_far = mixer();
    m_far.apply(Command::TriggerThunder(ThunderStrike {
        distance_m: 1_029.0,
        pan: 0.0,
        strength: 1.0,
        seed: 7,
    }));
    let mut pre = vec![0.0_f32; 2 * delay_frames];
    m_far.render(&mut pre, delay_frames);
    assert!(
        pre.iter().all(|&s| s == 0.0),
        "1,029 m thunder must emit exact 0.0 before 3.00 s (144,000 frames)"
    );
    let mut far_onset = vec![0.0_f32; 2 * (RATE as usize)];
    m_far.render(&mut far_onset, RATE as usize);
    let far_total = rms(&far_onset);
    let far_hf = highpass_rms(&far_onset, 1_200.0);
    assert!(
        far_total > 0.01,
        "1,029 m thunder must arrive cleanly at t=3.00 s (rms={far_total:.5})"
    );

    // 2. Compare HF/total ratio against 200 m strike: 1,029 m must have stronger HF roll-off.
    let mut m_near = mixer();
    m_near.apply(Command::TriggerThunder(ThunderStrike {
        distance_m: 200.0,
        pan: 0.0,
        strength: 1.0,
        seed: 7,
    }));
    let near_delay = ((200.0 / 343.0) * RATE as f32).round() as usize;
    let mut near_skip = vec![0.0_f32; 2 * near_delay];
    m_near.render(&mut near_skip, near_delay);
    let mut near_onset = vec![0.0_f32; 2 * (RATE as usize)];
    m_near.render(&mut near_onset, RATE as usize);
    let near_total = rms(&near_onset);
    let near_hf = highpass_rms(&near_onset, 1_200.0);
    let near_ratio = near_hf / near_total.max(1e-9);
    let far_ratio = far_hf / far_total.max(1e-9);
    assert!(
        far_ratio < near_ratio * 0.6,
        "1,029 m thunder must roll off HF strongly vs 200 m (far_ratio={far_ratio:.4}, near_ratio={near_ratio:.4})"
    );

    // 3. Rain-bed ducking >= 40 % when 1,029 m thunder arrives (measured in HF > 4 kHz where
    //    distant thunder has negligible energy and rain spray dominates).
    let mut m_rain_only = mixer();
    let mut m_rain_duck = mixer();
    let rain = WeatherAudio {
        rain: 1.0,
        shelter: 0.0,
        ..WeatherAudio::default()
    };
    m_rain_only.apply(Command::SetWeatherAudio(rain));
    m_rain_duck.apply(Command::SetWeatherAudio(rain));
    m_rain_duck.apply(Command::TriggerThunder(ThunderStrike {
        distance_m: 1_029.0,
        pan: 0.0,
        strength: 1.0,
        seed: 7,
    }));
    let mut buf_a = vec![0.0_f32; 2 * delay_frames];
    let mut buf_b = vec![0.0_f32; 2 * delay_frames];
    m_rain_only.render(&mut buf_a, delay_frames);
    m_rain_duck.render(&mut buf_b, delay_frames);
    // Before onset, rain bed is 100 % unducked.
    let pre_hf_a = highpass_rms(&buf_a[buf_a.len() - 2 * 16_384..], 4_000.0);
    let pre_hf_b = highpass_rms(&buf_b[buf_b.len() - 2 * 16_384..], 4_000.0);
    assert!(
        (pre_hf_a - pre_hf_b).abs() / pre_hf_a.max(1e-6) < 0.05,
        "rain bed must stay unducked before thunder arrives (a={pre_hf_a:.5}, b={pre_hf_b:.5})"
    );
    // During first 250 ms after thunder arrival, rain bed ducks by >= 40 % (target ~77 %).
    let win = RATE as usize / 4;
    let mut post_a = vec![0.0_f32; 2 * win];
    let mut post_b = vec![0.0_f32; 2 * win];
    m_rain_only.render(&mut post_a, win);
    m_rain_duck.render(&mut post_b, win);
    let post_hf_a = highpass_rms(&post_a, 4_000.0);
    let post_hf_b = highpass_rms(&post_b, 4_000.0);
    let duck_frac = 1.0 - (post_hf_b / post_hf_a.max(1e-9));
    assert!(
        duck_frac >= 0.40,
        "arriving thunder must duck rain bed by >= 40 % (got {:.1} %: base={post_hf_a:.5}, ducked={post_hf_b:.5})",
        duck_frac * 100.0
    );
}
