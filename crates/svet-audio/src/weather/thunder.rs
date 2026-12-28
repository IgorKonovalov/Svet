//! Seed- and distance-varied delayed thunder synthesis and stereo valley echo
//! (`ADR-0134`, `Plan 0182` Phases 3 & 5).
//!
//! Pre-allocates `4` concurrent thunder slots plus a shared `3.0 s` stereo 8-tap valley-echo
//! ring (`1,254,448 B` = `1.196 MiB` total fixed RAM, `0` callback allocations). Each strike
//! deterministically selects an acoustic archetype from `(seed, distance_m, strength)`:
//! - **WhipCrack (`1.1–1.8 s`):** fast electric N-wave snap + crisp staccato `400–2,400 Hz`
//!   leader crackle + full-bodied `90–420 Hz` punchy turbulent impact (favored for close strikes).
//! - **CrookedRoll (`2.5–4.5 s`):** `2–4` distinct staggered arrival peaks modeling acoustic
//!   delay differences along a `2–4 km` jagged/forked 3D bolt channel with chest-punching
//!   `90–380 Hz` turbulent roar sweeping down toward `80–105 Hz`.
//! - **LongRolling (`4.6–7.2 s`):** slow-building deep rolling atmospheric roar sweeping from
//!   `190–310 Hz` onset down into `75–95 Hz` valley sub-bass swell with extended stereo echo tail.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::RATE;
use crate::reverb::flush;
use crate::tuning::SPEED_OF_SOUND;

use super::{INV_SR, Rng, SR, ThunderStrike, lp_coeff};

/// Shared `3.0 s` stereo valley-echo ring length at `48 kHz` (`144,000` frames = `1.10 MiB`).
const VALLEY_ECHO_FRAMES: usize = 3 * RATE as usize;
/// Pre-allocated concurrent thunder slots.
const THUNDER_SLOTS: usize = 4;
/// Subsampled `8 kHz` crack envelope length (`0.40 s`, `3,201` samples).
const CRACK_RATE: f32 = 8_000.0;
const CRACK_LEN: usize = 3_201;
/// Subsampled `256 Hz` body rumble envelope length (`7.50 s`, `1,921` samples).
const BODY_RATE: f32 = 256.0;
const BODY_LEN: usize = 1_921;
/// Subsampled `256 Hz` rain-bed ducking envelope length (`5.00 s`, `1,281` samples).
const DUCK_LEN: usize = 1_281;
/// Reference air-absorption distance scale in metres (`air = 1 / (1 + d / 430 m)`).
const AIR_ABSORPTION_M: f32 = 430.0;

/// 8-tap valley-echo tap delays in frames (`[0.17, 0.29, 0.46, 0.70, 1.01, 1.42, 1.96, 2.62] s`).
const VALLEY_TAPS: [usize; 8] = [
    8_160, 13_920, 22_080, 33_600, 48_480, 68_160, 94_080, 125_760,
];
/// Decaying gains per valley-echo tap.
const VALLEY_GAINS: [f32; 8] = [0.24, 0.20, 0.16, 0.13, 0.10, 0.08, 0.06, 0.04];

/// Acoustic thunder character selected deterministically per bolt `(seed, distance_m, strength)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThunderArchetype {
    /// Close/sharp whip-crack (`1.1–1.8 s`): fast N-wave snap, tearing crackle, punchy decay.
    WhipCrack,
    /// Mid-range multi-peaked crooked-channel roll (`2.5–4.5 s`): `2–4` distinct staggered peaks.
    CrookedRoll,
    /// Long rolling / intra-cloud thunder (`4.6–7.2 s`): slow-building deep `28–95 Hz` swell.
    LongRolling,
}

impl ThunderArchetype {
    /// Selects an archetype deterministically from distance and strike seed so close bolts favor
    /// sharp whip-cracks, mid-range bolts vary richly across all three characters, and distant
    /// strikes stretch into crooked and long rolling valley rumbles.
    fn pick(distance_m: f32, rng: &mut Rng) -> Self {
        let u = rng.unit();
        if distance_m < 280.0 {
            if u < 0.72 {
                Self::WhipCrack
            } else {
                Self::CrookedRoll
            }
        } else if distance_m < 850.0 {
            if u < 0.28 {
                Self::WhipCrack
            } else if u < 0.72 {
                Self::CrookedRoll
            } else {
                Self::LongRolling
            }
        } else if u < 0.35 {
            Self::CrookedRoll
        } else {
            Self::LongRolling
        }
    }
}

/// Fast Padé `tanh` approximation for warm acoustic air-compression saturation on thunder roar.
#[inline]
fn fast_tanh(x: f32) -> f32 {
    let xc = x.clamp(-3.0, 3.0);
    let x2 = xc * xc;
    xc * (27.0 + x2) / (27.0 + 9.0 * x2)
}

/// Pre-allocated delayed thunder strike slot (`25.6 KiB` fixed envelopes, `0` allocs on trigger).
struct ThunderSlot {
    active: bool,
    delay_remaining: u32,
    sample_idx: u32,
    total_frames: u32,
    inv_total_frames: f32,
    pan_l: f32,
    pan_r: f32,
    crack_gain: f32,
    body_gain: f32,
    echo_send: f32,
    crack_lp_a: f32,
    crack_hp_a: f32,
    body_lp_a_start: f32,
    body_lp_a_end: f32,
    body_hp_a: f32,
    /// Dual-rate `5..14 Hz` complex-phasor oscillators for turbulent channel-interference flutter.
    flut1_re: f32,
    flut1_im: f32,
    flut1_dr: f32,
    flut1_di: f32,
    flut2_re: f32,
    flut2_im: f32,
    flut2_dr: f32,
    flut2_di: f32,
    crack_lp: [f32; 2],
    crack_hp: [f32; 2],
    body_lp1: [f32; 2],
    body_lp2: [f32; 2],
    body_hp: [f32; 2],
    crack_env: Vec<f32>,
    body_env: Vec<f32>,
    duck_env: Vec<f32>,
}

impl ThunderSlot {
    fn new() -> Self {
        Self {
            active: false,
            delay_remaining: 0,
            sample_idx: 0,
            total_frames: 0,
            inv_total_frames: 0.0,
            pan_l: 0.707_106_77,
            pan_r: 0.707_106_77,
            crack_gain: 0.0,
            body_gain: 0.0,
            echo_send: 1.0,
            crack_lp_a: 0.2,
            crack_hp_a: 0.02,
            body_lp_a_start: 0.04,
            body_lp_a_end: 0.012,
            body_hp_a: 0.004,
            flut1_re: 1.0,
            flut1_im: 0.0,
            flut1_dr: 1.0,
            flut1_di: 0.0,
            flut2_re: 1.0,
            flut2_im: 0.0,
            flut2_dr: 1.0,
            flut2_di: 0.0,
            crack_lp: [0.0; 2],
            crack_hp: [0.0; 2],
            body_lp1: [0.0; 2],
            body_lp2: [0.0; 2],
            body_hp: [0.0; 2],
            crack_env: vec![0.0; CRACK_LEN],
            body_env: vec![0.0; BODY_LEN],
            duck_env: vec![0.0; DUCK_LEN],
        }
    }

    fn heap_bytes(&self) -> usize {
        (self.crack_env.capacity() + self.body_env.capacity() + self.duck_env.capacity())
            * size_of::<f32>()
    }

    /// Re-initializes this slot in-place for `strike` (zero allocations).
    fn arm(&mut self, strike: ThunderStrike) {
        let d = if strike.distance_m.is_finite() {
            strike.distance_m.clamp(0.0, 20_000.0)
        } else {
            500.0
        };
        let strength = if strike.strength.is_finite() {
            strike.strength.clamp(0.0, 2.0)
        } else {
            0.0
        };
        if strength <= 0.0 {
            return;
        }
        let pan = if strike.pan.is_finite() {
            strike.pan.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let angle = (pan * 0.5 + 0.5) * FRAC_PI_2;
        self.pan_l = angle.cos();
        self.pan_r = angle.sin();

        // Exact `d / 343 m/s` propagation delay (`1,029 m` -> `144,000` frames at `48 kHz`).
        self.delay_remaining = ((d / SPEED_OF_SOUND) * SR).round() as u32;
        self.sample_idx = 0;
        self.active = true;

        // Air absorption `air = 1 / (1 + d / 430 m)` (`ADR-0134`).
        let air = 1.0 / (1.0 + d / AIR_ABSORPTION_M);
        let mut rng = Rng::new(strike.seed ^ 0x51A7_9E37);
        let archetype = ThunderArchetype::pick(d, &mut rng);

        // Configure archetype-specific filter bands, gains, active duration and valley-echo send.
        // Body LP opens at `190..420 Hz` for full-bodied atmospheric roar and sweeps smoothly
        // down toward `75..110 Hz` across the tail.
        let (
            dur_s,
            crack_mul,
            body_mul,
            crack_hp_hz,
            crack_lp_hz,
            body_hp_hz,
            body_lp_start_hz,
            body_lp_end_hz,
            echo,
        ) = match archetype {
            ThunderArchetype::WhipCrack => {
                let dur = 1.10 + 0.70 * rng.unit();
                let c_lp = 460.0 + 4_400.0 * air.powf(1.30);
                let b_lp0 = 285.0 + 135.0 * air;
                let b_lp1 = 90.0 + 20.0 * air;
                (dur, 1.42, 1.06, 360.0, c_lp, 44.0, b_lp0, b_lp1, 0.48)
            }
            ThunderArchetype::CrookedRoll => {
                let dur = 2.55 + 1.95 * rng.unit();
                let c_lp = 280.0 + 3_700.0 * air.powf(1.55);
                let b_lp0 = 235.0 + 145.0 * air;
                let b_lp1 = 80.0 + 22.0 * air;
                (dur, 1.02, 1.22, 230.0, c_lp, 36.0, b_lp0, b_lp1, 0.96)
            }
            ThunderArchetype::LongRolling => {
                let dur = 4.65 + 2.55 * rng.unit();
                let c_lp = 190.0 + 2_100.0 * air.powf(1.85);
                let b_lp0 = 190.0 + 115.0 * air;
                let b_lp1 = 75.0 + 18.0 * air;
                (dur, 0.46, 1.32, 150.0, c_lp, 26.0, b_lp0, b_lp1, 1.35)
            }
        };

        let max_dur_s = (BODY_LEN - 1) as f32 / BODY_RATE;
        let active_dur_s = dur_s.min(max_dur_s);
        self.total_frames = (active_dur_s * SR).round() as u32;
        self.inv_total_frames = 1.0 / (self.total_frames.max(1) as f32);
        self.crack_gain = strength * crack_mul * air.powf(0.78);
        self.body_gain = strength * body_mul * air.powf(0.32);
        self.echo_send = echo;

        self.crack_lp_a = lp_coeff(crack_lp_hz);
        self.crack_hp_a = lp_coeff(crack_hp_hz);
        self.body_lp_a_start = lp_coeff(body_lp_start_hz);
        self.body_lp_a_end = lp_coeff(body_lp_end_hz);
        self.body_hp_a = lp_coeff(body_hp_hz);

        // Two incommensurate turbulent flutter rates in `5..14 Hz` (complex phasors, 0 trig/sample).
        let f1 = 5.2 + 3.8 * rng.unit();
        let f2 = 9.4 + 4.4 * rng.unit();
        let w1 = TAU * f1 * INV_SR;
        let w2 = TAU * f2 * INV_SR;
        let p1 = TAU * rng.unit();
        let p2 = TAU * rng.unit();
        self.flut1_re = p1.cos();
        self.flut1_im = p1.sin();
        self.flut1_dr = w1.cos();
        self.flut1_di = w1.sin();
        self.flut2_re = p2.cos();
        self.flut2_im = p2.sin();
        self.flut2_dr = w2.cos();
        self.flut2_di = w2.sin();

        self.crack_lp = [0.0; 2];
        self.crack_hp = [0.0; 2];
        self.body_lp1 = [0.0; 2];
        self.body_lp2 = [0.0; 2];
        self.body_hp = [0.0; 2];

        self.bake_envelopes(archetype, active_dur_s, strength, air, &mut rng);
    }

    fn bake_envelopes(
        &mut self,
        archetype: ThunderArchetype,
        active_dur_s: f32,
        strength: f32,
        air: f32,
        rng: &mut Rng,
    ) {
        self.bake_crack_env(archetype, air, rng);
        self.bake_body_env(archetype, active_dur_s, air, rng);
        self.bake_duck_env(archetype, active_dur_s, strength);
    }

    fn bake_crack_env(&mut self, archetype: ThunderArchetype, air: f32, rng: &mut Rng) {
        match archetype {
            ThunderArchetype::WhipCrack => {
                // Fast electric N-wave snap (< 2 ms) + crisp staccato opening leader crackle.
                let c0_t = 0.0004 + 0.0015 * rng.unit();
                let c1_t = 0.011 + 0.014 * rng.unit();
                let c2_t = 0.032 + 0.024 * rng.unit();
                let c3_t = 0.072 + 0.042 * rng.unit();
                let c4_t = 0.130 + 0.055 * rng.unit();
                let c1_w = 0.78 + 0.28 * rng.unit();
                let c2_w = 0.62 + 0.30 * rng.unit();
                let c3_w = 0.36 + 0.24 * rng.unit();
                let tau_snap = 0.009 + 0.010 * (1.0 - air);
                let tau = 0.016 + 0.018 * (1.0 - air);
                for (i, dst) in self.crack_env.iter_mut().enumerate() {
                    let t = i as f32 / CRACK_RATE;
                    let burst = |t0: f32, d: f32| -> f32 {
                        if t < t0 {
                            0.0
                        } else {
                            let dt = t - t0;
                            (1.0 - (-dt * 1_600.0).exp()) * (-dt / d).exp()
                        }
                    };
                    let v = 1.30 * burst(c0_t, tau_snap)
                        + c1_w * burst(c1_t, tau_snap * 1.15)
                        + c2_w * burst(c2_t, tau)
                        + c3_w * burst(c3_t, tau * 1.4)
                        + 0.24 * burst(c4_t, tau * 1.6);
                    *dst = v.clamp(0.0, 1.7);
                }
            }
            ThunderArchetype::CrookedRoll => {
                // Crisp staccato multi-burst leader crackle across the opening 0.36 s of a jagged
                // bolt channel before the turbulent body roar swells.
                let c0_t = 0.002 + 0.008 * rng.unit();
                let c1_t = 0.024 + 0.022 * rng.unit();
                let c2_t = 0.068 + 0.048 * rng.unit();
                let c3_t = 0.145 + 0.075 * rng.unit();
                let c4_t = 0.245 + 0.075 * rng.unit();
                let tau_stac = 0.012 + 0.014 * (1.0 - air);
                let tau = 0.024 + 0.028 * (1.0 - air);
                for (i, dst) in self.crack_env.iter_mut().enumerate() {
                    let t = i as f32 / CRACK_RATE;
                    let burst = |t0: f32, d: f32| -> f32 {
                        if t < t0 {
                            0.0
                        } else {
                            let dt = t - t0;
                            (1.0 - (-dt * 820.0).exp()) * (-dt / d).exp()
                        }
                    };
                    let v = 1.10 * burst(c0_t, tau_stac)
                        + 0.85 * burst(c1_t, tau_stac * 1.25)
                        + 0.72 * burst(c2_t, tau)
                        + 0.54 * burst(c3_t, tau * 1.3)
                        + 0.34 * burst(c4_t, tau * 1.4);
                    *dst = v.clamp(0.0, 1.6);
                }
            }
            ThunderArchetype::LongRolling => {
                // Softer, dispersed leader rumble rather than a crisp whip snap.
                let c1_t = 0.025 + 0.040 * rng.unit();
                let c2_t = 0.130 + 0.080 * rng.unit();
                let tau = 0.055 + 0.045 * (1.0 - air);
                for (i, dst) in self.crack_env.iter_mut().enumerate() {
                    let t = i as f32 / CRACK_RATE;
                    let burst = |t0: f32, d: f32| -> f32 {
                        if t < t0 {
                            0.0
                        } else {
                            let dt = t - t0;
                            (1.0 - (-dt * 140.0).exp()) * (-dt / d).exp()
                        }
                    };
                    let v = 0.65 * burst(c1_t, tau) + 0.45 * burst(c2_t, tau * 1.3);
                    *dst = v.clamp(0.0, 1.2);
                }
            }
        }
    }

    fn bake_body_env(
        &mut self,
        archetype: ThunderArchetype,
        active_dur_s: f32,
        air: f32,
        rng: &mut Rng,
    ) {
        self.body_env.fill(0.0);
        let fade_win = (active_dur_s * 0.22).clamp(0.22, 0.95);
        match archetype {
            ThunderArchetype::WhipCrack => {
                // Tight, punchy initial boom (`tau ~ 0.16..0.28 s`) + optional brief rebound.
                let tau0 = 0.16 + 0.12 * rng.unit();
                let has_second = rng.unit() < 0.55;
                let t1 = 0.22 + 0.18 * rng.unit();
                let a1 = if has_second {
                    0.35 + 0.25 * rng.unit()
                } else {
                    0.0
                };
                let tau1 = 0.15 + 0.14 * rng.unit();
                for (i, dst) in self.body_env.iter_mut().enumerate() {
                    let t = i as f32 / BODY_RATE;
                    if t >= active_dur_s {
                        break;
                    }
                    let mut sum = 1.18 * (1.0 - (-t * 160.0).exp()) * (-t / tau0).exp();
                    if a1 > 0.0 && t >= t1 {
                        let dt = t - t1;
                        sum += a1 * (1.0 - (-dt * 65.0).exp()) * (-dt / tau1).exp();
                    }
                    let tail_fade = ((active_dur_s - t) / fade_win).clamp(0.0, 1.0);
                    *dst = (sum * tail_fade).clamp(0.0, 1.45);
                }
            }
            ThunderArchetype::CrookedRoll => {
                // `2..=4` distinct staggered arrival peaks modeling acoustic path differences
                // along a `2..4 km` crooked/forked 3D bolt channel, with audible troughs between.
                let peak_count = 2 + (rng.next_u32() as usize % 3);
                let mut peaks = [(0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); 4];
                let spacing = (active_dur_s * 0.62) / (peak_count as f32);
                for (k, slot) in peaks.iter_mut().enumerate().take(peak_count) {
                    let t0 = if k == 0 {
                        0.0
                    } else {
                        (k as f32 * spacing + (rng.unit() - 0.35) * 0.22 * spacing)
                            .clamp(0.35, active_dur_s - 0.65)
                    };
                    // Give a mid/late channel kink strong prominence so peaks clearly re-surge.
                    let amp = if k == 0 {
                        0.92 + 0.18 * rng.unit()
                    } else if k == 1 {
                        0.82 + 0.32 * rng.unit()
                    } else {
                        (0.66 - 0.08 * k as f32) * (0.75 + 0.45 * rng.unit())
                    };
                    let attack = 22.0 + 28.0 * rng.unit();
                    let tau = 0.22 + 0.18 * rng.unit() + 0.12 * (1.0 - air);
                    *slot = (t0, amp, attack, tau);
                }
                for (i, dst) in self.body_env.iter_mut().enumerate() {
                    let t = i as f32 / BODY_RATE;
                    if t >= active_dur_s {
                        break;
                    }
                    let mut sum = 0.0_f32;
                    for &(t0, amp, attack, tau) in &peaks[..peak_count] {
                        if t >= t0 {
                            let dt = t - t0;
                            sum += amp * (1.0 - (-dt * attack).exp()) * (-dt / tau).exp();
                        }
                    }
                    let tail_fade = ((active_dur_s - t) / fade_win).clamp(0.0, 1.0);
                    *dst = (sum * tail_fade).clamp(0.0, 1.45);
                }
            }
            ThunderArchetype::LongRolling => {
                // Slow-building deep rolling intra-cloud / distant canyon rumble (`4.6..7.2 s`):
                // opens with an audible first arrival wave, then swells into broad overlapping
                // sub-bass rolls with an extended undulating tail.
                let rise0 = 4.5 + 3.5 * rng.unit();
                let t1 = 0.95 + 0.75 * rng.unit();
                let t2 = 2.25 + 1.15 * rng.unit();
                let t3 = (3.55 + 1.10 * rng.unit()).min(active_dur_s - 1.0);
                let w1 = 0.88 + 0.32 * rng.unit();
                let w2 = 0.72 + 0.30 * rng.unit();
                let w3 = 0.48 + 0.25 * rng.unit();
                let tau0 = 1.05 + 0.55 * rng.unit();
                let tau1 = 1.25 + 0.75 * rng.unit();
                let tau2 = 1.35 + 0.80 * rng.unit();
                let tau3 = 1.20 + 0.65 * rng.unit();
                for (i, dst) in self.body_env.iter_mut().enumerate() {
                    let t = i as f32 / BODY_RATE;
                    if t >= active_dur_s {
                        break;
                    }
                    let mut sum = 0.82 * (1.0 - (-t * rise0).exp()) * (-t / tau0).exp();
                    if t >= t1 {
                        let dt = t - t1;
                        sum += w1 * (1.0 - (-dt * 4.2).exp()) * (-dt / tau1).exp();
                    }
                    if t >= t2 {
                        let dt = t - t2;
                        sum += w2 * (1.0 - (-dt * 3.2).exp()) * (-dt / tau2).exp();
                    }
                    if t >= t3 {
                        let dt = t - t3;
                        sum += w3 * (1.0 - (-dt * 2.8).exp()) * (-dt / tau3).exp();
                    }
                    let tail_fade = ((active_dur_s - t) / fade_win).clamp(0.0, 1.0);
                    *dst = (sum * tail_fade).clamp(0.0, 1.45);
                }
            }
        }
    }

    fn bake_duck_env(&mut self, archetype: ThunderArchetype, active_dur_s: f32, strength: f32) {
        // Rain-bed ducking peaks at `77 %` (`0.77 * strength`) on arrival so close and distant
        // thunder alike punch cleanly through heavy rain (`>= 40 %` gate).
        let peak_duck = (0.77 * strength.clamp(0.0, 1.0)).clamp(0.0, 0.85);
        let (hold_s, release_s) = match archetype {
            ThunderArchetype::WhipCrack => (0.24, 0.55),
            ThunderArchetype::CrookedRoll => (0.34, 1.25),
            ThunderArchetype::LongRolling => (0.45, 1.85),
        };
        let end_t = active_dur_s.min((DUCK_LEN - 1) as f32 / BODY_RATE);
        for (i, dst) in self.duck_env.iter_mut().enumerate() {
            let t = i as f32 / BODY_RATE;
            if t >= end_t {
                *dst = 0.0;
                continue;
            }
            let attack = 1.0 - (-t * 140.0).exp();
            let hold_rel = if t < hold_s {
                1.0
            } else {
                (-(t - hold_s) / release_s).exp()
            };
            let tail_fade = ((end_t - t) * 3.0).clamp(0.0, 1.0);
            *dst = (peak_duck * attack * hold_rel * tail_fade).clamp(0.0, 0.85);
        }
    }

    #[inline]
    fn sample_env(table: &[f32], pos: f32) -> f32 {
        if pos < 0.0 {
            return 0.0;
        }
        let i = pos as usize;
        if i + 1 >= table.len() {
            return 0.0;
        }
        let f = pos - i as f32;
        table[i] + (table[i + 1] - table[i]) * f
    }

    fn flush_filters(&mut self) {
        for c in 0..2 {
            self.crack_lp[c] = flush(self.crack_lp[c]);
            self.crack_hp[c] = flush(self.crack_hp[c]);
            self.body_lp1[c] = flush(self.body_lp1[c]);
            self.body_lp2[c] = flush(self.body_lp2[c]);
            self.body_hp[c] = flush(self.body_hp[c]);
        }
    }
}

/// Pre-allocated bank of `4` thunder slots + shared `3.0 s` stereo valley-echo ring.
pub(super) struct ThunderBank {
    slots: [ThunderSlot; THUNDER_SLOTS],
    next_slot: usize,
    echo_l: Vec<f32>,
    echo_r: Vec<f32>,
    echo_pos: usize,
    echo_tail_frames: usize,
    echo_lp_l: f32,
    echo_lp_r: f32,
    echo_lp_a: f32,
}

impl ThunderBank {
    pub(super) fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| ThunderSlot::new()),
            next_slot: 0,
            echo_l: vec![0.0; VALLEY_ECHO_FRAMES],
            echo_r: vec![0.0; VALLEY_ECHO_FRAMES],
            echo_pos: 0,
            echo_tail_frames: 0,
            echo_lp_l: 0.0,
            echo_lp_r: 0.0,
            echo_lp_a: lp_coeff(520.0),
        }
    }

    pub(super) fn heap_bytes(&self) -> usize {
        let ring = (self.echo_l.capacity() + self.echo_r.capacity()) * size_of::<f32>();
        let slots: usize = self.slots.iter().map(ThunderSlot::heap_bytes).sum();
        ring + slots
    }

    pub(super) fn trigger(&mut self, strike: ThunderStrike) {
        if !strike.strength.is_finite() || strike.strength <= 0.0 {
            return;
        }
        let idx = self
            .slots
            .iter()
            .position(|s| !s.active)
            .unwrap_or_else(|| {
                let i = self.next_slot;
                self.next_slot = (self.next_slot + 1) % THUNDER_SLOTS;
                i
            });
        self.slots[idx].arm(strike);
    }

    pub(super) fn any_active(&self) -> bool {
        self.slots.iter().any(|s| s.active)
    }

    pub(super) fn is_idle(&self) -> bool {
        self.echo_tail_frames == 0 && !self.any_active()
    }

    /// Advances all active thunder slots + stereo valley-echo ring by one sample.
    /// Returns `(direct_l, direct_r, echo_l, echo_r, duck)`.
    #[inline]
    pub(super) fn step(
        &mut self,
        any_active: bool,
        n_l: f32,
        n_r: f32,
    ) -> (f32, f32, f32, f32, f32) {
        let mut th_l = 0.0_f32;
        let mut th_r = 0.0_f32;
        let mut feed_l = 0.0_f32;
        let mut feed_r = 0.0_f32;
        let mut duck = 0.0_f32;

        if any_active {
            for slot in &mut self.slots {
                if !slot.active {
                    continue;
                }
                if slot.delay_remaining > 0 {
                    slot.delay_remaining -= 1;
                    continue;
                }
                let sidx = slot.sample_idx;
                if sidx >= slot.total_frames {
                    slot.active = false;
                    slot.flush_filters();
                    continue;
                }
                slot.sample_idx = sidx + 1;
                let t_s = sidx as f32 * INV_SR;
                let c_env = ThunderSlot::sample_env(&slot.crack_env, t_s * CRACK_RATE);
                let b_env = ThunderSlot::sample_env(&slot.body_env, t_s * BODY_RATE);
                let d_env = ThunderSlot::sample_env(&slot.duck_env, t_s * BODY_RATE);
                duck = duck.max(d_env);

                let mut cl = 0.0_f32;
                let mut cr = 0.0_f32;
                if c_env > 1e-5 {
                    for (ch, &x) in [n_l, n_r].iter().enumerate() {
                        slot.crack_lp[ch] += slot.crack_lp_a * (x - slot.crack_lp[ch]);
                        slot.crack_hp[ch] +=
                            slot.crack_hp_a * (slot.crack_lp[ch] - slot.crack_hp[ch]);
                    }
                    cl = (slot.crack_lp[0] - slot.crack_hp[0]) * c_env * slot.crack_gain;
                    cr = (slot.crack_lp[1] - slot.crack_hp[1]) * c_env * slot.crack_gain;
                }

                let mut bl = 0.0_f32;
                let mut br = 0.0_f32;
                if b_env > 1e-5 {
                    // Sweep body LP smoothly from `190..420 Hz` onset down to `75..110 Hz` tail.
                    let remain = (1.0 - sidx as f32 * slot.inv_total_frames).clamp(0.0, 1.0);
                    let b_lp_a = slot.body_lp_a_end
                        + (slot.body_lp_a_start - slot.body_lp_a_end) * (remain * remain);

                    // Advance `5..14 Hz` turbulent channel-interference flutter phasors.
                    let f1_re = slot.flut1_re * slot.flut1_dr - slot.flut1_im * slot.flut1_di;
                    let f1_im = slot.flut1_re * slot.flut1_di + slot.flut1_im * slot.flut1_dr;
                    slot.flut1_re = f1_re;
                    slot.flut1_im = f1_im;
                    let f2_re = slot.flut2_re * slot.flut2_dr - slot.flut2_im * slot.flut2_di;
                    let f2_im = slot.flut2_re * slot.flut2_di + slot.flut2_im * slot.flut2_dr;
                    slot.flut2_re = f2_re;
                    slot.flut2_im = f2_im;
                    let flutter = 0.80 + 0.13 * f1_re + 0.07 * f2_re;

                    for (ch, &x) in [n_l, n_r].iter().enumerate() {
                        slot.body_lp1[ch] += b_lp_a * (x - slot.body_lp1[ch]);
                        slot.body_lp2[ch] += b_lp_a * (slot.body_lp1[ch] - slot.body_lp2[ch]);
                        slot.body_hp[ch] += slot.body_hp_a * (slot.body_lp2[ch] - slot.body_hp[ch]);
                    }
                    // Soft `tanh` air-compression saturation adds chest-punching harmonics and
                    // natural acoustic N-wave weight without harsh clipping.
                    let scale = b_env * slot.body_gain * flutter * 3.10;
                    bl = fast_tanh((slot.body_lp2[0] - slot.body_hp[0]) * scale) * 0.72;
                    br = fast_tanh((slot.body_lp2[1] - slot.body_hp[1]) * scale) * 0.72;
                }

                let sl = (cl + bl) * slot.pan_l;
                let sr = (cr + br) * slot.pan_r;
                th_l += sl;
                th_r += sr;
                feed_l += sl * slot.echo_send;
                feed_r += sr * slot.echo_send;
            }
        }

        let (el, er) = self.step_valley_echo(feed_l, feed_r);
        (th_l, th_r, el, er, duck)
    }

    #[inline]
    fn step_valley_echo(&mut self, feed_l: f32, feed_r: f32) -> (f32, f32) {
        if feed_l != 0.0 || feed_r != 0.0 {
            self.echo_tail_frames = VALLEY_ECHO_FRAMES;
        }
        if self.echo_tail_frames == 0 {
            return (0.0, 0.0);
        }
        let pos = self.echo_pos;
        self.echo_lp_l += self.echo_lp_a * (feed_l - self.echo_lp_l);
        self.echo_lp_r += self.echo_lp_a * (feed_r - self.echo_lp_r);
        self.echo_l[pos] = self.echo_lp_l;
        self.echo_r[pos] = self.echo_lp_r;
        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;
        for (ti, (&tap, &g)) in VALLEY_TAPS.iter().zip(&VALLEY_GAINS).enumerate() {
            let rpos = if pos >= tap {
                pos - tap
            } else {
                pos + VALLEY_ECHO_FRAMES - tap
            };
            if (ti & 1) == 0 {
                out_l += self.echo_l[rpos] * g;
                out_r += self.echo_r[rpos] * g;
            } else {
                out_l += self.echo_r[rpos] * g;
                out_r += self.echo_l[rpos] * g;
            }
        }
        self.echo_pos = if pos + 1 == VALLEY_ECHO_FRAMES {
            0
        } else {
            pos + 1
        };
        self.echo_tail_frames -= 1;
        (out_l, out_r)
    }

    pub(super) fn flush_state(&mut self) {
        self.echo_lp_l = flush(self.echo_lp_l);
        self.echo_lp_r = flush(self.echo_lp_r);
        for slot in &mut self.slots {
            if slot.active {
                slot.flush_filters();
            }
        }
    }
}
