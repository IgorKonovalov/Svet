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

/// Renders a single thunder strike after its exact `d / 343 m/s` propagation delay and returns
/// `(active_duration_s, window_rms_per_100ms, hf_over_500hz_ratio)`.
fn measure_thunder_profile(strike: ThunderStrike, measure_s: usize) -> (f32, Vec<f32>, f32) {
    let mut m = mixer();
    m.apply(Command::TriggerThunder(strike));
    let delay_frames = ((strike.distance_m / 343.0) * RATE as f32).round() as usize;
    if delay_frames > 0 {
        let mut skip = vec![0.0_f32; 2 * delay_frames];
        m.render(&mut skip, delay_frames);
    }
    let frames = measure_s * RATE as usize;
    let mut buf = vec![0.0_f32; 2 * frames];
    m.render(&mut buf, frames);

    let win = (RATE as usize) / 10; // 100 ms windows
    let mut wins = Vec::with_capacity(measure_s * 10);
    for w in 0..(frames / win) {
        let lo = 2 * w * win;
        let hi = 2 * (w + 1) * win;
        wins.push(rms(&buf[lo..hi]));
    }
    let peak = wins.iter().copied().fold(0.0_f32, f32::max);
    // Active duration = last 100 ms window holding >= 6 % of the strike's peak RMS.
    let thresh = peak * 0.06;
    let active_wins = wins
        .iter()
        .rposition(|&v| v >= thresh)
        .map_or(0, |idx| idx + 1);
    let active_s = active_wins as f32 * 0.1;

    // HF/total ratio across the opening 1.0 s window (> 500 Hz vs broadband).
    let first_sec = &buf[..(2 * RATE as usize).min(buf.len())];
    let hf_ratio = highpass_rms(first_sec, 500.0) / rms(first_sec).max(1e-9);
    (active_s, wins, hf_ratio)
}

#[test]
fn thunder_varies_duration_and_profile_across_seeds_and_distances() {
    // Find one close sharp whip-crack, one mid-range multi-peaked crooked roll, and one distant
    // long rolling rumble from deterministic `(seed, distance_m)` pairs.
    let mut shortest = (f32::INFINITY, 0.0_f32); // (dur_s, hf_ratio)
    let mut longest = (0.0_f32, 0.0_f32);
    let mut found_multi_peak = false;

    for seed in 1..=24u32 {
        let (dur_close, _w_close, hf_close) = measure_thunder_profile(
            ThunderStrike {
                distance_m: 160.0,
                pan: -0.3,
                strength: 1.0,
                seed,
            },
            5,
        );
        if dur_close < shortest.0 {
            shortest = (dur_close, hf_close);
        }

        let (dur_far, _w_far, hf_far) = measure_thunder_profile(
            ThunderStrike {
                distance_m: 1_050.0,
                pan: 0.4,
                strength: 1.0,
                seed,
            },
            9,
        );
        if dur_far > longest.0 {
            longest = (dur_far, hf_far);
        }

        if !found_multi_peak {
            let (dur_mid, wins_mid, _) = measure_thunder_profile(
                ThunderStrike {
                    distance_m: 540.0,
                    pan: 0.1,
                    strength: 1.0,
                    seed,
                },
                7,
            );
            // Look for at least two distinct local RMS peaks separated by a real trough
            // (valley <= 0.78 * smaller peak), characteristic of crooked-channel arrival delays.
            let peak_max = wins_mid.iter().copied().fold(0.0_f32, f32::max);
            let mut local_peaks = Vec::new();
            for i in 1..(wins_mid.len() - 1) {
                if wins_mid[i] > peak_max * 0.28
                    && wins_mid[i] >= wins_mid[i - 1]
                    && wins_mid[i] >= wins_mid[i + 1]
                {
                    local_peaks.push((i, wins_mid[i]));
                }
            }
            for a in 0..local_peaks.len() {
                for b in (a + 1)..local_peaks.len() {
                    let (ia, pa) = local_peaks[a];
                    let (ib, pb) = local_peaks[b];
                    if ib >= ia + 3 {
                        let valley = wins_mid[(ia + 1)..ib]
                            .iter()
                            .copied()
                            .fold(f32::INFINITY, f32::min);
                        if valley <= pa.min(pb) * 0.78 && dur_mid >= 2.2 {
                            found_multi_peak = true;
                        }
                    }
                }
            }
        }
    }

    assert!(
        longest.0 > shortest.0 * 2.0,
        "thunder archetypes must span > 2.0x active RMS duration (shortest={:.2} s, longest={:.2} s)",
        shortest.0,
        longest.0
    );
    assert!(
        longest.0 >= 4.4,
        "long rolling thunder must sustain past 4.4 s (got {:.2} s)",
        longest.0
    );
    assert!(
        shortest.1 > longest.1 * 2.0,
        "close whip-crack must carry > 2x the >500 Hz spectral ratio of long rolling thunder (close={:.4}, long={:.4})",
        shortest.1,
        longest.1
    );
    assert!(
        found_multi_peak,
        "mid-range crooked-channel thunder must exhibit >= 2 distinct staggered arrival peaks"
    );
}

#[test]
fn natural_rain_layer_is_decorrelated_non_periodic_and_sheltered() {
    let mut m = mixer();
    m.apply(Command::SetWeatherAudio(WeatherAudio {
        rain: 0.85,
        wind: 0.30,
        storm: 0.45,
        shelter: 0.0,
        ..WeatherAudio::default()
    }));
    let mut warm = vec![0.0_f32; 2 * (RATE as usize / 2)];
    m.render(&mut warm, RATE as usize / 2);

    let frames = RATE as usize;
    let mut out = vec![0.0_f32; 2 * frames];
    m.render(&mut out, frames);

    let mut l_sq = 0.0_f64;
    let mut r_sq = 0.0_f64;
    let mut lr = 0.0_f64;
    let mut peak = 0.0_f32;
    for f in 0..frames {
        let l = out[2 * f];
        let r = out[2 * f + 1];
        l_sq += f64::from(l) * f64::from(l);
        r_sq += f64::from(r) * f64::from(r);
        lr += f64::from(l) * f64::from(r);
        peak = peak.max(l.abs()).max(r.abs());
    }
    let corr = lr / (l_sq * r_sq).sqrt().max(1e-12);
    let level = rms(&out);
    assert!(
        level > 0.02,
        "rain layer must be clearly audible (rms={level:.4})"
    );
    assert!(
        corr.abs() < 0.35,
        "stereo rain wash must stay naturally decorrelated (L/R corr={corr:.3})"
    );
    // Natural rain has moderate crest factor (no harsh uniform metallic click spikes).
    let crest = peak / level.max(1e-9);
    assert!(
        crest < 9.5,
        "rain layer must avoid harsh click spikes (crest={crest:.2}, peak={peak:.4}, rms={level:.4})"
    );
}

#[test]
fn pure_wind_suffers_zero_rms_drop_when_thunder_fires() {
    let strike = ThunderStrike {
        distance_m: 1_029.0,
        pan: 0.25,
        strength: 1.0,
        seed: 7,
    };
    let delay_frames = 3 * RATE as usize; // 3.00 s arrival delay
    let win = RATE as usize / 2; // 500 ms spanning peak thunder duck envelope
    let wind = WeatherAudio {
        rain: 0.0,
        wind: 0.8,
        shelter: 0.0,
        ..WeatherAudio::default()
    };

    let mut m_wind = mixer();
    m_wind.apply(Command::SetWeatherAudio(wind));

    let mut m_thunder = mixer();
    m_thunder.apply(Command::TriggerThunder(strike));

    let mut m_both = mixer();
    m_both.apply(Command::SetWeatherAudio(wind));
    m_both.apply(Command::TriggerThunder(strike));

    let mut skip_w = vec![0.0_f32; 2 * delay_frames];
    let mut skip_t = vec![0.0_f32; 2 * delay_frames];
    let mut skip_b = vec![0.0_f32; 2 * delay_frames];
    m_wind.render(&mut skip_w, delay_frames);
    m_thunder.render(&mut skip_t, delay_frames);
    m_both.render(&mut skip_b, delay_frames);

    let mut post_w = vec![0.0_f32; 2 * win];
    let mut post_t = vec![0.0_f32; 2 * win];
    let mut post_b = vec![0.0_f32; 2 * win];
    m_wind.render(&mut post_w, win);
    m_thunder.render(&mut post_t, win);
    m_both.render(&mut post_b, win);

    // Isolate the wind contribution inside `m_both` by subtracting the exact deterministic
    // thunder-only render; wind must experience 0 % RMS drop when thunder arrives.
    let isolated_wind: Vec<f32> = post_b.iter().zip(&post_t).map(|(&b, &t)| b - t).collect();
    let wind_rms = rms(&post_w);
    let iso_rms = rms(&isolated_wind);
    assert!(
        wind_rms > 0.005,
        "pure wind baseline must be audible (rms={wind_rms:.5})"
    );
    let drop_frac = (1.0 - iso_rms / wind_rms).abs();
    assert!(
        drop_frac < 1e-4,
        "pure wind must suffer 0 % RMS drop during thunder (wind={wind_rms:.6}, isolated={iso_rms:.6}, diff={:.4} %)",
        drop_frac * 100.0
    );

    // Also verify high-frequency wind air (> 4 kHz) does not dip during thunder onset.
    let hf_wind = highpass_rms(&post_w, 4_000.0);
    let hf_both = highpass_rms(&post_b, 4_000.0);
    assert!(
        hf_both >= hf_wind * 0.99,
        "HF wind must not drop during thunder (wind={hf_wind:.6}, with_thunder={hf_both:.6})"
    );
}
