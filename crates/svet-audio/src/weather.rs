//! Zero-asset, zero-allocation procedural storm and delayed-thunder synthesizer (`ADR-0134`,
//! `Plan 0182` Phase 3).
//!
//! All state (`~1.16 MiB` fixed RAM: shared `3.0 s` stereo valley-echo ring plus `4`
//! pre-allocated thunder slots with subsampled `8 kHz` crack and `256 Hz` body/duck envelopes)
//! is allocated once in [`WeatherSynth::new`]. [`WeatherSynth::set_weather`],
//! [`WeatherSynth::trigger_thunder`] and [`WeatherSynth::render_block`] never allocate, never
//! free, emit exact `0.0` when idle, and flush/settle all filter states to prevent subnormal
//! CPU spikes during fade-out.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::reverb::flush;
use crate::tuning::SPEED_OF_SOUND;
use crate::{BLOCK, RATE};

/// Sample rate as `f32`.
const SR: f32 = RATE as f32;
/// Inverse sample rate.
const INV_SR: f32 = 1.0 / SR;
/// Shared `3.0 s` stereo valley-echo ring length at `48 kHz` (`144,000` frames = `1.10 MiB`).
const VALLEY_ECHO_FRAMES: usize = 3 * RATE as usize;
/// Pre-allocated concurrent thunder slots.
const THUNDER_SLOTS: usize = 4;
/// Subsampled `8 kHz` crack envelope length (`0.23 s`, `1,841` samples).
const CRACK_RATE: f32 = 8_000.0;
const CRACK_LEN: usize = 1_841;
/// Subsampled `256 Hz` body rumble envelope length (`4.30 s`, `1,102` samples).
const BODY_RATE: f32 = 256.0;
const BODY_LEN: usize = 1_102;
/// Subsampled `256 Hz` rain-bed ducking envelope length (`4.00 s`, `1,025` samples).
const DUCK_LEN: usize = 1_025;
/// Pre-allocated frequency-swept bubble resonator slots for rain spatter and eaves/cave drips.
const BUBBLE_SLOTS: usize = 20;
/// Reference air-absorption distance scale in metres (`air = 1 / (1 + d / 430 m)`).
const AIR_ABSORPTION_M: f32 = 430.0;
/// Post-rain runoff / eaves drip decay time constant (`2.4 s`).
const RUNOFF_TAU_OFF_S: f32 = 2.4;
/// Fast runoff wet-up time constant (`0.35 s`).
const RUNOFF_TAU_ON_S: f32 = 0.35;
/// Smoother settle threshold (140 dB below unity).
const SETTLE_EPS: f32 = 1e-7;

/// 8-tap valley-echo tap delays in frames (`[0.17, 0.29, 0.46, 0.70, 1.01, 1.42, 1.96, 2.62] s`).
const VALLEY_TAPS: [usize; 8] = [
    8_160, 13_920, 22_080, 33_600, 48_480, 68_160, 94_080, 125_760,
];
/// Decaying gains per valley-echo tap.
const VALLEY_GAINS: [f32; 8] = [0.24, 0.20, 0.16, 0.13, 0.10, 0.08, 0.06, 0.04];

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
    /// Deterministic seed shaping multi-clap crack and rumble envelopes.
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
fn lp_coeff(fc_hz: f32) -> f32 {
    1.0 - (-TAU * fc_hz.clamp(1.0, SR * 0.45) * INV_SR).exp()
}

/// Fast deterministic xorshift32 PRNG (no heap, no syscalls).
#[derive(Clone, Copy)]
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x6D2B_79F5 } else { seed })
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `[0, 1)`.
    #[inline]
    fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform white noise in `[-1, 1)`.
    #[inline]
    fn bipolar(&mut self) -> f32 {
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

/// One frequency-swept 2-pole Minnaert bubble resonator for rain spatter and eaves/cave drips.
#[derive(Clone, Copy, Default)]
struct Bubble {
    active: bool,
    age: u32,
    len: u32,
    y1: f32,
    y2: f32,
    c1: f32,
    c2: f32,
    dc1: f32,
    pan_l: f32,
    pan_r: f32,
}

impl Bubble {
    fn trigger(&mut self, freq_hz: f32, amp: f32, pan: f32, is_drip: bool) {
        let r = if is_drip { 0.9965 } else { 0.9920 };
        let w0 = TAU * freq_hz.clamp(380.0, 3_600.0) * INV_SR;
        // Minnaert rising bubble pitch sweep (`~1.22x` over the bubble lifetime).
        let dur_frames = if is_drip { 1_350 } else { 620 };
        let w1 = (w0 * 1.24).min(PI * 0.85);
        let c1_0 = 2.0 * r * w0.cos();
        let c1_1 = 2.0 * r * w1.cos();
        let angle = (pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * FRAC_PI_2;
        self.active = true;
        self.age = 0;
        self.len = dur_frames;
        self.y1 = amp;
        self.y2 = 0.0;
        self.c1 = c1_0;
        self.c2 = -(r * r);
        self.dc1 = (c1_1 - c1_0) / (dur_frames as f32);
        self.pan_l = angle.cos();
        self.pan_r = angle.sin();
    }

    #[inline]
    fn step(&mut self) -> (f32, f32) {
        let y = self.c1 * self.y1 + self.c2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        self.c1 += self.dc1;
        self.age += 1;
        if self.age >= self.len || (self.y1.abs() < 1e-6 && self.y2.abs() < 1e-6) {
            self.active = false;
            self.y1 = 0.0;
            self.y2 = 0.0;
        }
        (y * self.pan_l, y * self.pan_r)
    }
}

/// Pre-allocated delayed thunder strike slot (`~15.5 KiB` fixed envelopes, `0` allocs on trigger).
struct ThunderSlot {
    active: bool,
    delay_remaining: u32,
    sample_idx: u32,
    total_frames: u32,
    pan_l: f32,
    pan_r: f32,
    crack_gain: f32,
    body_gain: f32,
    crack_lp_a: f32,
    crack_hp_a: f32,
    body_lp_a: f32,
    body_hp_a: f32,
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
            pan_l: 0.707_106_77,
            pan_r: 0.707_106_77,
            crack_gain: 0.0,
            body_gain: 0.0,
            crack_lp_a: 0.2,
            crack_hp_a: 0.02,
            body_lp_a: 0.03,
            body_hp_a: 0.004,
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
        self.total_frames = ((BODY_LEN - 1) as f32 * (SR / BODY_RATE)) as u32;
        self.active = true;

        // Air absorption `air = 1 / (1 + d / 430 m)` (`ADR-0134`).
        let air = 1.0 / (1.0 + d / AIR_ABSORPTION_M);
        self.crack_gain = strength * 0.95 * air.powf(0.78);
        self.body_gain = strength * 1.10 * air.powf(0.32);

        // Distance-dependent HF roll-off on the crack (`3.4 kHz` close -> `550 Hz` far)
        // and `31..220 Hz` pressure rumble band on the body.
        let crack_fc = 240.0 + 4_600.0 * air.powf(1.65);
        self.crack_lp_a = lp_coeff(crack_fc);
        self.crack_hp_a = lp_coeff(160.0);
        let body_fc = 115.0 + 115.0 * air;
        self.body_lp_a = lp_coeff(body_fc);
        self.body_hp_a = lp_coeff(31.0);

        self.crack_lp = [0.0; 2];
        self.crack_hp = [0.0; 2];
        self.body_lp1 = [0.0; 2];
        self.body_lp2 = [0.0; 2];
        self.body_hp = [0.0; 2];

        self.bake_envelopes(strike.seed, strength, air);
    }

    fn bake_envelopes(&mut self, seed: u32, strength: f32, air: f32) {
        let mut rng = Rng::new(seed ^ 0x51A7_9E37);

        // 1. Subsampled `8 kHz` crack envelope: 3 staggered sharp leader/return-stroke bursts.
        let c1_t = 0.002 + 0.008 * rng.unit();
        let c2_t = 0.032 + 0.038 * rng.unit();
        let c3_t = 0.088 + 0.055 * rng.unit();
        let c2_w = 0.45 + 0.40 * rng.unit();
        let c3_w = 0.25 + 0.30 * rng.unit();
        let decay_c = 0.022 + 0.035 * (1.0 - air);
        for (i, dst) in self.crack_env.iter_mut().enumerate() {
            let t = i as f32 / CRACK_RATE;
            let burst = |t0: f32, tau: f32| -> f32 {
                if t < t0 {
                    0.0
                } else {
                    let dt = t - t0;
                    (1.0 - (-dt * 420.0).exp()) * (-dt / tau).exp()
                }
            };
            let v = burst(c1_t, decay_c)
                + c2_w * burst(c2_t, decay_c * 1.15)
                + c3_w * burst(c3_t, decay_c * 1.4);
            *dst = v.clamp(0.0, 1.5);
        }

        // 2. Subsampled `256 Hz` body envelope: multi-clap pressure surges + rolling rumble.
        let mut claps = [(0.0_f32, 0.0_f32, 0.0_f32); 5];
        claps[0] = (0.0, 1.0, 0.42 + 0.30 * (1.0 - air));
        for (k, slot) in claps.iter_mut().enumerate().skip(1) {
            let t0 = 0.14 * (k as f32) + 0.22 * rng.unit();
            let amp = (0.72 - 0.11 * k as f32) * (0.65 + 0.55 * rng.unit());
            let tau = 0.34 + 0.42 * rng.unit() + 0.35 * (1.0 - air);
            *slot = (t0, amp, tau);
        }
        for (i, dst) in self.body_env.iter_mut().enumerate() {
            let t = i as f32 / BODY_RATE;
            let mut sum = 0.0_f32;
            for &(t0, amp, tau) in &claps {
                if t >= t0 {
                    let dt = t - t0;
                    sum += amp * (1.0 - (-dt * 38.0).exp()) * (-dt / tau).exp();
                }
            }
            // Smooth end taper so the slot settles cleanly to 0 before `BODY_LEN`.
            let end_t = (BODY_LEN - 1) as f32 / BODY_RATE;
            let tail_fade = ((end_t - t) * 2.5).clamp(0.0, 1.0);
            *dst = (sum * tail_fade).clamp(0.0, 1.4);
        }

        // 3. Subsampled `256 Hz` rain-bed ducking envelope: peaks at `77 %` (`0.77 * strength`).
        let peak_duck = (0.77 * strength.clamp(0.0, 1.0)).clamp(0.0, 0.85);
        for (i, dst) in self.duck_env.iter_mut().enumerate() {
            let t = i as f32 / BODY_RATE;
            let attack = 1.0 - (-t * 140.0).exp();
            let hold_rel = if t < 0.28 {
                1.0
            } else {
                (-(t - 0.28) / 1.15).exp()
            };
            let end_t = (DUCK_LEN - 1) as f32 / BODY_RATE;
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

/// Pre-allocated procedural weather and delayed-thunder synthesizer owned by [`crate::Mixer`].
pub(crate) struct WeatherSynth {
    target: WeatherAudio,
    cur: WeatherAudio,
    /// Slow asymmetric post-rain runoff/eaves drip reservoir (`tau_off = 2.4 s`).
    runoff: f32,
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
    bubbles: [Bubble; BUBBLE_SLOTS],
    next_bubble: usize,
    drip_accum: f32,
    thunders: [ThunderSlot; THUNDER_SLOTS],
    next_thunder: usize,
    echo_l: Vec<f32>,
    echo_r: Vec<f32>,
    echo_pos: usize,
    echo_tail_frames: usize,
    echo_lp_l: f32,
    echo_lp_r: f32,
    echo_lp_a: f32,
}

impl WeatherSynth {
    /// Allocates all buffers once (`~1.16 MiB` total). Never allocates again.
    pub(crate) fn new() -> Self {
        Self {
            target: WeatherAudio::default(),
            cur: WeatherAudio::default(),
            runoff: 0.0,
            smooth_k: 1.0 - (-1.0 / (0.05 * SR)).exp(),
            rng_l: Rng::new(0x1234_5679),
            rng_r: Rng::new(0x9E37_79B9),
            rng_fx: Rng::new(0xA5A5_5A5B),
            bank_l: NoiseBank::new(0.966),
            bank_r: NoiseBank::new(1.037),
            whistle_l: Whistle::new(310.0, 0.991),
            whistle_r: Whistle::new(340.0, 0.991),
            drift_phase: 0.0,
            bubbles: [Bubble::default(); BUBBLE_SLOTS],
            next_bubble: 0,
            drip_accum: 0.0,
            thunders: std::array::from_fn(|_| ThunderSlot::new()),
            next_thunder: 0,
            echo_l: vec![0.0; VALLEY_ECHO_FRAMES],
            echo_r: vec![0.0; VALLEY_ECHO_FRAMES],
            echo_pos: 0,
            echo_tail_frames: 0,
            echo_lp_l: 0.0,
            echo_lp_r: 0.0,
            echo_lp_a: lp_coeff(480.0),
        }
    }

    /// Fixed heap bytes owned by the weather synthesizer (`~1.16 MiB`).
    pub(crate) fn heap_bytes(&self) -> usize {
        let ring = (self.echo_l.capacity() + self.echo_r.capacity()) * size_of::<f32>();
        let slots: usize = self.thunders.iter().map(ThunderSlot::heap_bytes).sum();
        ring + slots
    }

    /// Updates continuous weather targets (zero allocations).
    pub(crate) fn set_weather(&mut self, weather: WeatherAudio) {
        self.target = weather.sanitize();
    }

    /// Arms the oldest/inactive thunder slot in-place (zero allocations).
    pub(crate) fn trigger_thunder(&mut self, strike: ThunderStrike) {
        if !strike.strength.is_finite() || strike.strength <= 0.0 {
            return;
        }
        let idx = self
            .thunders
            .iter()
            .position(|s| !s.active)
            .unwrap_or_else(|| {
                let i = self.next_thunder;
                self.next_thunder = (self.next_thunder + 1) % THUNDER_SLOTS;
                i
            });
        self.thunders[idx].arm(strike);
    }

    fn is_idle(&self) -> bool {
        self.target.is_silent()
            && self.cur.is_silent()
            && self.runoff == 0.0
            && self.echo_tail_frames == 0
            && !self.bubbles.iter().any(|b| b.active)
            && !self.thunders.iter().any(|t| t.active)
    }

    /// Renders `n` frames (`out.len() == 2 * n`) additively into `out` and feeds mono cave
    /// weather/drip/thunder sends into `sends[..n]` for the shared FDN `Reverb`.
    pub(crate) fn render_block(&mut self, out: &mut [f32], sends: &mut [f32]) {
        let n = (out.len() / 2).min(sends.len()).min(BLOCK);
        if n == 0 || self.is_idle() {
            return;
        }

        // Advance block-rate parameter smoothing and slow `2.4 s` post-rain runoff reservoir.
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

        let runoff_tau = if c1.rain > self.runoff {
            RUNOFF_TAU_ON_S
        } else {
            RUNOFF_TAU_OFF_S
        };
        let runoff_a = 1.0 - (-dt_block / runoff_tau).exp();
        self.runoff += (c1.rain - self.runoff) * runoff_a;
        if c1.rain == 0.0 && self.runoff < 1e-4 {
            self.runoff = 0.0;
        }

        // Update wind whistle frequencies slowly at block rate (avoiding trig per sample).
        self.drift_phase = (self.drift_phase + dt_block * 0.42) % TAU;
        let drift = 0.5 + 0.5 * self.drift_phase.sin();
        let wind_tot = (c1.wind + 0.75 * c1.storm + 0.90 * c1.gust).clamp(0.0, 1.5);
        let whistle_f = 230.0 + 290.0 * (wind_tot * 0.55 + 0.45 * drift).clamp(0.0, 1.0);
        let whistle_r = 0.986 + 0.008 * (wind_tot * 0.65).clamp(0.0, 1.0);
        self.whistle_l.tune(whistle_f * 0.97, whistle_r);
        self.whistle_r.tune(whistle_f * 1.03, whistle_r);

        self.spawn_block_bubbles(c1, dt_block);

        // Precompute block-constant bed gains (outside inner 256-sample loop for <= 0.02 ms/block).
        let rain_g = c1.rain;
        let snow_g = c1.snow;
        let shelter = c1.shelter;
        let hf_shelter = 1.0 - 0.93 * shelter; // >= 15 dB cut on > 2.5 kHz spray at shelter=1.0
        let hf_snow = 1.0 - 0.72 * snow_g; // snow damps HF wind/air rustle
        let hf_mul = hf_shelter * hf_snow;

        let spray_gain = 0.24 * rain_g * hf_mul;
        let crisp_gain = 0.11 * rain_g * hf_mul;
        let mid_rain_gain = 0.20 * rain_g * (1.0 - 0.68 * shelter) * hf_snow;
        let low_rain_gain = 0.16 * rain_g * (0.85 + 0.25 * shelter);

        let pan_angle = (c1.wind_pan * 0.5 + 0.5) * FRAC_PI_2;
        let gust_pan_l = pan_angle.cos();
        let gust_pan_r = pan_angle.sin();
        let wind_hf_gain = (0.08 * c1.wind + 0.12 * c1.gust + 0.09 * c1.storm) * hf_mul;
        let wind_body_gain =
            (0.14 * c1.wind + 0.18 * c1.storm + 0.22 * c1.gust) * (1.0 - 0.35 * shelter);
        let sub_storm_gain =
            (0.12 * c1.storm + 0.08 * c1.wind + 0.10 * c1.gust) * (0.9 + 0.15 * shelter);
        let whistle_gain =
            (0.055 * c1.wind + 0.08 * c1.storm + 0.11 * c1.gust) * (1.0 - 0.65 * shelter) * hf_snow;
        let snow_soft_gain = 0.075 * snow_g * (1.0 - 0.55 * shelter);

        let bed_live =
            rain_g > 0.0 || c1.wind > 0.0 || snow_g > 0.0 || c1.storm > 0.0 || c1.gust > 0.0;
        let any_bubbles = self.bubbles.iter().any(|b| b.active);
        let any_thunders = self.thunders.iter().any(|t| t.active);
        let cave_send_gain = 0.35 * shelter;

        for j in 0..n {
            let (th_l, th_r, duck) = if any_thunders {
                self.step_thunders()
            } else {
                (0.0, 0.0, 0.0)
            };
            let (echo_out_l, echo_out_r) = self.step_valley_echo(th_l, th_r);

            // Continuous 5-band rain/wind/snow bed, ducked by arriving thunder (`77 %` peak).
            let mut bed_l = 0.0_f32;
            let mut bed_r = 0.0_f32;
            if bed_live {
                let wl = self.rng_l.bipolar();
                let wr = self.rng_r.bipolar();
                let bl = self.bank_l.step(wl);
                let br = self.bank_r.step(wr);

                let duck_mul = 1.0 - duck;
                let rain_l = (wl - bl[0]) * crisp_gain
                    + (bl[0] - bl[1]) * spray_gain
                    + (bl[1] - bl[2]) * mid_rain_gain
                    + (bl[2] - bl[3]) * low_rain_gain;
                let rain_r = (wr - br[0]) * crisp_gain
                    + (br[0] - br[1]) * spray_gain
                    + (br[1] - br[2]) * mid_rain_gain
                    + (br[2] - br[3]) * low_rain_gain;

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

                bed_l = (rain_l + (gust_l + wh_l) * (0.55 + 0.65 * gust_pan_l) + sn_l) * duck_mul;
                bed_r = (rain_r + (gust_r + wh_r) * (0.55 + 0.65 * gust_pan_r) + sn_r) * duck_mul;
            }

            // 20-slot swept-bubble rain spatter and eaves/cave drips.
            let mut drip_l = 0.0_f32;
            let mut drip_r = 0.0_f32;
            if any_bubbles {
                for b in &mut self.bubbles {
                    if b.active {
                        let (l, r) = b.step();
                        drip_l += l;
                        drip_r += r;
                    }
                }
            }

            out[2 * j] += bed_l + drip_l + th_l + echo_out_l;
            out[2 * j + 1] += bed_r + drip_r + th_r + echo_out_r;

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
        self.echo_lp_l = flush(self.echo_lp_l);
        self.echo_lp_r = flush(self.echo_lp_r);
        for slot in &mut self.thunders {
            if slot.active {
                slot.flush_filters();
            }
        }
    }

    /// Spawns rain spatter and post-rain eaves/cave bubble drips into the 20-slot pool.
    fn spawn_block_bubbles(&mut self, c1: WeatherAudio, dt_block: f32) {
        let rain_active = c1.rain > 1e-4;
        let drip_drive = if self.runoff > 0.02 {
            self.runoff * (0.45 + 0.85 * c1.shelter)
        } else {
            0.0
        };
        let spawn_rate_hz = if rain_active {
            16.0 * c1.rain + 14.0 * drip_drive
        } else {
            18.0 * drip_drive
        };
        if spawn_rate_hz <= 0.1 {
            return;
        }
        self.drip_accum += spawn_rate_hz * dt_block;
        let mut spawns = (self.drip_accum.floor() as usize).min(3);
        self.drip_accum -= spawns as f32;
        while spawns > 0 {
            spawns -= 1;
            let is_drip = !rain_active || self.rng_fx.unit() < (0.35 + 0.55 * c1.shelter);
            let freq = if is_drip {
                520.0 + 1_450.0 * self.rng_fx.unit()
            } else {
                1_200.0 + 2_100.0 * self.rng_fx.unit()
            };
            let amp = if is_drip {
                (0.065 + 0.065 * self.rng_fx.unit()) * drip_drive.max(c1.rain).sqrt()
            } else {
                (0.032 + 0.028 * self.rng_fx.unit()) * c1.rain * (1.0 - 0.65 * c1.shelter)
            };
            let pan = self.rng_fx.bipolar() * 0.85;
            let idx = self.next_bubble;
            self.next_bubble = (self.next_bubble + 1) % BUBBLE_SLOTS;
            self.bubbles[idx].trigger(freq, amp, pan, is_drip);
        }
    }

    /// Advances all active delayed thunder slots by one sample, returning `(left, right, duck)`.
    #[inline]
    fn step_thunders(&mut self) -> (f32, f32, f32) {
        let mut th_l = 0.0_f32;
        let mut th_r = 0.0_f32;
        let mut duck = 0.0_f32;
        let n_l = self.rng_l.bipolar();
        let n_r = self.rng_r.bipolar();
        for slot in &mut self.thunders {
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
                    slot.crack_hp[ch] += slot.crack_hp_a * (slot.crack_lp[ch] - slot.crack_hp[ch]);
                }
                cl = (slot.crack_lp[0] - slot.crack_hp[0]) * c_env * slot.crack_gain;
                cr = (slot.crack_lp[1] - slot.crack_hp[1]) * c_env * slot.crack_gain;
            }

            let mut bl = 0.0_f32;
            let mut br = 0.0_f32;
            if b_env > 1e-5 {
                for (ch, &x) in [n_l, n_r].iter().enumerate() {
                    slot.body_lp1[ch] += slot.body_lp_a * (x - slot.body_lp1[ch]);
                    slot.body_lp2[ch] += slot.body_lp_a * (slot.body_lp1[ch] - slot.body_lp2[ch]);
                    slot.body_hp[ch] += slot.body_hp_a * (slot.body_lp2[ch] - slot.body_hp[ch]);
                }
                let scale = b_env * slot.body_gain * 2.8;
                bl = (slot.body_lp2[0] - slot.body_hp[0]) * scale;
                br = (slot.body_lp2[1] - slot.body_hp[1]) * scale;
            }

            th_l += (cl + bl) * slot.pan_l;
            th_r += (cr + br) * slot.pan_r;
        }
        (th_l, th_r, duck)
    }

    /// Advances the shared `3.0 s` stereo 8-tap valley-echo ring by one sample.
    #[inline]
    fn step_valley_echo(&mut self, th_l: f32, th_r: f32) -> (f32, f32) {
        if th_l != 0.0 || th_r != 0.0 {
            self.echo_tail_frames = VALLEY_ECHO_FRAMES;
        }
        if self.echo_tail_frames == 0 {
            return (0.0, 0.0);
        }
        let pos = self.echo_pos;
        self.echo_lp_l += self.echo_lp_a * (th_l - self.echo_lp_l);
        self.echo_lp_r += self.echo_lp_a * (th_r - self.echo_lp_r);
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
}
