//! Zero-asset, zero-allocation procedural storm and delayed-thunder synthesizer (`ADR-0134`,
//! `Plan 0182` Phases 3 & 5).
//!
//! All state (`~1.20 MiB` fixed RAM: shared `3.0 s` stereo valley-echo ring plus `4`
//! pre-allocated thunder slots with subsampled `8 kHz` crack and `256 Hz` body/duck envelopes
//! supporting up to `7.2 s` rolling thunder, plus a `24`-slot Poisson raindrop/drip impact pool)
//! is allocated once in [`WeatherSynth::new`]. [`WeatherSynth::set_weather`],
//! [`WeatherSynth::trigger_thunder`] and [`WeatherSynth::render_block`] never allocate, never
//! free, emit exact `0.0` when idle, and flush/settle all filter states to prevent subnormal
//! CPU spikes during fade-out.

mod rain;
mod thunder;

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::reverb::flush;
use crate::{BLOCK, RATE};

use rain::RainLayer;
use thunder::ThunderBank;

/// Sample rate as `f32`.
pub(super) const SR: f32 = RATE as f32;
/// Inverse sample rate.
pub(super) const INV_SR: f32 = 1.0 / SR;
/// Smoother settle threshold (140 dB below unity).
const SETTLE_EPS: f32 = 1e-7;

/// Continuous weather audio parameters pushed by the consumer (`Command::SetWeatherAudio`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeatherAudio {
    /// Local precipitation rain intensity in `[0, 1]`.
    pub rain: f32,
    /// Ambient horizontal wind intensity in `[0, 1]`.
    pub wind: f32,
    /// Snowfall intensity in `[0, 1]` (muffles high-frequency air/wind rustle).
    pub snow: f32,
    /// Approaching/overhead storm intensity in `[0, 1]`.
    pub storm: f32,
    /// Transient pre-rain / squall gust intensity in `[0, 1]`.
    pub gust: f32,
    /// Stereo horizontal wind-gust pan in `[-1, 1]` (`-1` left, `+1` right).
    pub wind_pan: f32,
    /// Overhead shelter factor in `[0, 1]` (`0` open sky/vault, `1` deep cover/overhang).
    pub shelter: f32,
}

impl WeatherAudio {
    /// Clamps non-finite or out-of-range fields onto valid synthesizer domains.
    pub(crate) fn sanitize(self) -> Self {
        let u = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let p = |v: f32| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        Self {
            rain: u(self.rain),
            wind: u(self.wind),
            snow: u(self.snow),
            storm: u(self.storm),
            gust: u(self.gust),
            wind_pan: p(self.wind_pan),
            shelter: u(self.shelter),
        }
    }

    fn is_silent(self) -> bool {
        self.rain == 0.0
            && self.wind == 0.0
            && self.snow == 0.0
            && self.storm == 0.0
            && self.gust == 0.0
    }
}

/// Delayed thunder strike event pushed by the consumer (`Command::TriggerThunder`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThunderStrike {
    /// Physical distance from listener to strike channel in metres (`delay = distance_m / 343`).
    pub distance_m: f32,
    /// Stereo pan in `[-1, 1]` (`-1` left, `+1` right).
    pub pan: f32,
    /// Strike intensity in `[0, 2]` (`1.0` standard cloud-to-ground bolt).
    pub strength: f32,
    /// Deterministic seed shaping thunder archetype, crack and pressure-rumble envelopes.
    pub seed: u32,
}

#[inline]
fn settle(x: f32, target: f32) -> f32 {
    if !x.is_finite() || (x - target).abs() < SETTLE_EPS {
        target
    } else {
        x
    }
}

#[inline]
pub(super) fn lp_coeff(fc_hz: f32) -> f32 {
    1.0 - (-TAU * fc_hz.clamp(1.0, SR * 0.45) * INV_SR).exp()
}

/// Fast deterministic xorshift32 PRNG (no heap, no syscalls).
#[derive(Clone, Copy)]
pub(super) struct Rng(u32);

impl Rng {
    pub(super) fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x6D2B_79F5 } else { seed })
    }

    #[inline]
    pub(super) fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `[0, 1)`.
    #[inline]
    pub(super) fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform white noise in `[-1, 1)`.
    #[inline]
    pub(super) fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// 5-band cascaded one-pole noise bank (`6850, 2380, 680, 187, 39 Hz`) per stereo channel.
struct NoiseBank {
    coeff: [f32; 5],
    state: [f32; 5],
}

impl NoiseBank {
    fn new(detune: f32) -> Self {
        let freqs = [6_850.0, 2_380.0, 680.0, 187.0, 39.0];
        Self {
            coeff: freqs.map(|f| lp_coeff(f * detune)),
            state: [0.0; 5],
        }
    }

    /// Advances all 5 cascaded one-poles from white sample `x`, returning the 5 LP outputs.
    #[inline]
    fn step(&mut self, x: f32) -> [f32; 5] {
        let mut v = x;
        for i in 0..5 {
            self.state[i] += self.coeff[i] * (v - self.state[i]);
            v = self.state[i];
        }
        self.state
    }

    fn flush_state(&mut self) {
        for s in &mut self.state {
            *s = flush(*s);
        }
    }
}

/// 2-pole narrowband resonator for wind whistle (`230..570 Hz`).
struct Whistle {
    y1: f32,
    y2: f32,
    c1: f32,
    c2: f32,
    in_gain: f32,
}

impl Whistle {
    fn new(freq_hz: f32, r: f32) -> Self {
        let mut w = Self {
            y1: 0.0,
            y2: 0.0,
            c1: 0.0,
            c2: 0.0,
            in_gain: 0.0,
        };
        w.tune(freq_hz, r);
        w
    }

    fn tune(&mut self, freq_hz: f32, r: f32) {
        let omega = TAU * freq_hz.clamp(120.0, 1_200.0) * INV_SR;
        self.c1 = 2.0 * r * omega.cos();
        self.c2 = -(r * r);
        self.in_gain = (1.0 - r) * 0.65;
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let y = self.in_gain * x + self.c1 * self.y1 + self.c2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn flush_state(&mut self) {
        self.y1 = flush(self.y1);
        self.y2 = flush(self.y2);
    }
}

/// Pre-allocated procedural weather and delayed-thunder synthesizer owned by [`crate::Mixer`].
pub(crate) struct WeatherSynth {
    target: WeatherAudio,
    cur: WeatherAudio,
    /// Per-block smoothing factor for continuous controls.
    smooth_k: f32,
    rng_l: Rng,
    rng_r: Rng,
    rng_fx: Rng,
    bank_l: NoiseBank,
    bank_r: NoiseBank,
    whistle_l: Whistle,
    whistle_r: Whistle,
    drift_phase: f32,
    swell_phase: f32,
    rain: RainLayer,
    thunder: ThunderBank,
}

impl WeatherSynth {
    /// Allocates all buffers once (`~1.20 MiB` total). Never allocates again.
    pub(crate) fn new() -> Self {
        Self {
            target: WeatherAudio::default(),
            cur: WeatherAudio::default(),
            smooth_k: 1.0 - (-1.0 / (0.05 * SR)).exp(),
            rng_l: Rng::new(0x1234_5679),
            rng_r: Rng::new(0x9E37_79B9),
            rng_fx: Rng::new(0xA5A5_5A5B),
            bank_l: NoiseBank::new(0.966),
            bank_r: NoiseBank::new(1.037),
            whistle_l: Whistle::new(310.0, 0.991),
            whistle_r: Whistle::new(340.0, 0.991),
            drift_phase: 0.0,
            swell_phase: 1.4,
            rain: RainLayer::new(),
            thunder: ThunderBank::new(),
        }
    }

    /// Fixed heap bytes owned by the weather synthesizer (`~1.20 MiB`).
    pub(crate) fn heap_bytes(&self) -> usize {
        self.thunder.heap_bytes()
    }

    /// Updates continuous weather targets (zero allocations).
    pub(crate) fn set_weather(&mut self, weather: WeatherAudio) {
        self.target = weather.sanitize();
    }

    /// Arms the oldest/inactive thunder slot in-place (zero allocations).
    pub(crate) fn trigger_thunder(&mut self, strike: ThunderStrike) {
        self.thunder.trigger(strike);
    }

    fn is_idle(&self) -> bool {
        self.target.is_silent()
            && self.cur.is_silent()
            && self.rain.is_idle()
            && self.thunder.is_idle()
    }

    /// Renders `n` frames (`out.len() == 2 * n`) additively into `out` and feeds mono cave
    /// weather/drip/thunder sends into `sends[..n]` for the shared FDN `Reverb`.
    pub(crate) fn render_block(&mut self, out: &mut [f32], sends: &mut [f32]) {
        let n = (out.len() / 2).min(sends.len()).min(BLOCK);
        if n == 0 || self.is_idle() {
            return;
        }

        // Advance block-rate parameter smoothing.
        let dt_block = n as f32 * INV_SR;
        let block_decay = (1.0 - self.smooth_k).powi(n as i32);
        let step_s = |cur: f32, tgt: f32| settle(tgt + (cur - tgt) * block_decay, tgt);
        let c0 = self.cur;
        let c1 = WeatherAudio {
            rain: step_s(c0.rain, self.target.rain),
            wind: step_s(c0.wind, self.target.wind),
            snow: step_s(c0.snow, self.target.snow),
            storm: step_s(c0.storm, self.target.storm),
            gust: step_s(c0.gust, self.target.gust),
            wind_pan: step_s(c0.wind_pan, self.target.wind_pan),
            shelter: step_s(c0.shelter, self.target.shelter),
        };
        self.cur = c1;

        // Update wind whistle frequencies and overlapping slow airflow swell at block rate.
        self.drift_phase = (self.drift_phase + dt_block * 0.42) % TAU;
        self.swell_phase = (self.swell_phase + dt_block * 0.19) % TAU;
        let drift = 0.5 + 0.5 * self.drift_phase.sin();
        let swell = 0.88 + 0.18 * (0.5 + 0.5 * self.swell_phase.sin());
        let wind_tot = (c1.wind + 0.75 * c1.storm + 0.90 * c1.gust).clamp(0.0, 1.5);
        let whistle_f = 230.0 + 290.0 * (wind_tot * 0.55 + 0.45 * drift).clamp(0.0, 1.0);
        let whistle_r = 0.986 + 0.008 * (wind_tot * 0.65).clamp(0.0, 1.0);
        self.whistle_l.tune(whistle_f * 0.97, whistle_r);
        self.whistle_r.tune(whistle_f * 1.03, whistle_r);

        let (wash_lp_a, velvet_grid, breath_l, breath_r, any_drops) =
            self.rain
                .prepare_block(c1.rain, c1.shelter, c1.snow, dt_block, &mut self.rng_fx);

        // Precompute block-constant bed gains outside the 256-sample inner loop.
        let rain_g = c1.rain;
        let snow_g = c1.snow;
        let shelter = c1.shelter;
        let hf_shelter = 1.0 - 0.93 * shelter; // >= 15 dB cut on > 2.5 kHz spray at shelter=1.0
        let hf_snow = 1.0 - 0.72 * snow_g; // snow damps HF wind/air rustle
        let hf_mul = hf_shelter * hf_snow;

        let pan_angle = (c1.wind_pan * 0.5 + 0.5) * FRAC_PI_2;
        let gust_pan_l = pan_angle.cos();
        let gust_pan_r = pan_angle.sin();
        let wind_hf_gain = (0.08 * c1.wind + 0.12 * c1.gust + 0.09 * c1.storm) * hf_mul;
        let wind_body_gain =
            (0.15 * c1.wind + 0.18 * c1.storm + 0.22 * c1.gust) * (1.0 - 0.35 * shelter) * swell;
        let sub_storm_gain =
            (0.12 * c1.storm + 0.09 * c1.wind + 0.10 * c1.gust) * (0.9 + 0.15 * shelter);
        let whistle_gain =
            (0.055 * c1.wind + 0.08 * c1.storm + 0.11 * c1.gust) * (1.0 - 0.65 * shelter) * hf_snow;
        let snow_soft_gain = 0.075 * snow_g * (1.0 - 0.55 * shelter);

        let wind_live = c1.wind > 0.0 || snow_g > 0.0 || c1.storm > 0.0 || c1.gust > 0.0;
        let bed_live = rain_g > 0.0 || wind_live;
        let any_thunders = self.thunder.any_active();
        let cave_send_gain = 0.35 * shelter;

        for j in 0..n {
            let n_l = self.rng_l.bipolar();
            let n_r = self.rng_r.bipolar();
            let (th_l, th_r, echo_l, echo_r, duck) = self.thunder.step(any_thunders, n_l, n_r);

            // Continuous natural rain wash + wind/snow bed, ducked by arriving thunder.
            let mut bed_l = 0.0_f32;
            let mut bed_r = 0.0_f32;
            if bed_live {
                let duck_mul = 1.0 - duck;
                let (rain_l, rain_r) = self.rain.step_wash(
                    n_l,
                    n_r,
                    rain_g,
                    shelter,
                    hf_mul,
                    wash_lp_a,
                    velvet_grid,
                    breath_l,
                    breath_r,
                    &mut self.rng_l,
                    &mut self.rng_r,
                );

                let (wind_l, wind_r) = if wind_live {
                    let bl = self.bank_l.step(n_l);
                    let br = self.bank_r.step(n_r);
                    let gust_l = (bl[0] - bl[1]) * wind_hf_gain
                        + (bl[2] - bl[3]) * wind_body_gain
                        + (bl[3] - bl[4]) * sub_storm_gain;
                    let gust_r = (br[0] - br[1]) * wind_hf_gain
                        + (br[2] - br[3]) * wind_body_gain
                        + (br[3] - br[4]) * sub_storm_gain;
                    let wh_l = self.whistle_l.step(bl[1] - bl[3]) * whistle_gain;
                    let wh_r = self.whistle_r.step(br[1] - br[3]) * whistle_gain;
                    let sn_l = (bl[2] - bl[4]) * snow_soft_gain;
                    let sn_r = (br[2] - br[4]) * snow_soft_gain;
                    (
                        (gust_l + wh_l) * (0.62 + 0.56 * gust_pan_l) + sn_l,
                        (gust_r + wh_r) * (0.62 + 0.56 * gust_pan_r) + sn_r,
                    )
                } else {
                    (0.0, 0.0)
                };

                bed_l = (rain_l + wind_l) * duck_mul;
                bed_r = (rain_r + wind_r) * duck_mul;
            }

            // 24-slot Poisson stochastic raindrop patter & sheltered eaves/cave drips.
            let (drip_l, drip_r) = if any_drops {
                self.rain.step_drops(&mut self.rng_fx)
            } else {
                (0.0, 0.0)
            };

            out[2 * j] += bed_l + drip_l + th_l + echo_l;
            out[2 * j + 1] += bed_r + drip_r + th_r + echo_r;

            // Feed cave/sheltered drips & thunder into the shared FDN Reverb (`ADR-0015`).
            if cave_send_gain > 0.0 {
                sends[j] += 0.5 * (drip_l + drip_r + th_l + th_r) * cave_send_gain;
            }
        }

        // Flush filter states at block edge so fading storms never sit in subnormal floats.
        self.bank_l.flush_state();
        self.bank_r.flush_state();
        self.whistle_l.flush_state();
        self.whistle_r.flush_state();
        self.rain.flush_state();
        self.thunder.flush_state();
    }
}
