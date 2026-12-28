//! Natural multi-layered rainfall and post-rain drip DSP (`ADR-0134`, `Plan 0182` Phase 5).
//!
//! Combines two real physical rainfall layers plus post-rain sheltered drips (all zero-allocation):
//! 1. Warm, non-hissy `320 Hz .. 3.2 kHz` bandlimited stereo rain-curtain wash (2-pole LP
//!    trimming harsh `> 5.5 kHz` static hiss, blended with gentle velvet-noise water-sheet
//!    granularity and slow decorrelated atmospheric breath).
//! 2. Dense (`180–340` drops/s across `32` pre-allocated slots), ultra-short (`1.2..5.5 ms`
//!    exponential decay) un-pitched broadband bandpass-filtered (`1.1..6.2 kHz`) wet
//!    water-splatter micro-transients with `u^3` power-law amplitude dynamics and L/R stereo
//!    micro-panning. Pitched swept-bubble 2-pole resonators are reserved strictly for `<= 6 %`
//!    standing-puddle drops and sheltered `2.4 s` eaves/cave `RunoffDrip`s.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::reverb::flush;

use super::{INV_SR, Rng, SR, lp_coeff};

/// Pre-allocated stochastic drop/drip impact voice slots (`0` callback allocations).
const DROP_SLOTS: usize = 32;
/// Post-rain runoff / eaves drip decay time constant (`2.4 s`).
const RUNOFF_TAU_OFF_S: f32 = 2.4;
/// Fast runoff wet-up time constant (`0.35 s`).
const RUNOFF_TAU_ON_S: f32 = 0.35;

/// Lightweight 3-stage pink-tilted filter (`~ -3 dB/oct` roll-off over `200 Hz..12 kHz`),
/// giving a warm natural rainfall broadband sheet without flat white hiss.
struct PinkTilt {
    b0: f32,
    b1: f32,
    b2: f32,
}

impl PinkTilt {
    fn new() -> Self {
        Self {
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
        }
    }

    #[inline]
    fn step(&mut self, white: f32) -> f32 {
        self.b0 = 0.997_65 * self.b0 + white * 0.099_046;
        self.b1 = 0.963_00 * self.b1 + white * 0.296_516;
        self.b2 = 0.570_00 * self.b2 + white * 1.052_691;
        (self.b0 + self.b1 + self.b2 + white * 0.1848) * 0.23
    }

    fn flush_state(&mut self) {
        self.b0 = flush(self.b0);
        self.b1 = flush(self.b1);
        self.b2 = flush(self.b2);
    }
}

/// Sparse velvet-noise generator per stereo channel: emits jittered `+/-1` micro-impulses
/// inside irregular grid cells and smooths them through two cascaded one-poles for organic
/// droplet-sheet granularity without harsh static or tonal periodicity.
struct VelvetChannel {
    countdown: u32,
    lp_fast: f32,
    lp_warm: f32,
    a_fast: f32,
    a_warm: f32,
}

impl VelvetChannel {
    fn new(fast_hz: f32, warm_hz: f32, init_delay: u32) -> Self {
        Self {
            countdown: init_delay,
            lp_fast: 0.0,
            lp_warm: 0.0,
            a_fast: lp_coeff(fast_hz),
            a_warm: lp_coeff(warm_hz),
        }
    }

    #[inline]
    fn step(&mut self, grid_samples: f32, rng: &mut Rng) -> (f32, f32) {
        let imp = if self.countdown == 0 {
            let u = rng.unit();
            // Irregular jittered inter-pulse spacing (`0.25x..1.75x` cell width) avoids comb pitch.
            let next = ((0.25 + 1.50 * u) * grid_samples).max(2.0) as u32;
            self.countdown = next;
            let sign = if (rng.next_u32() & 1) == 0 { 1.0 } else { -1.0 };
            // Power-law amplitude scaling across micro-droplets.
            let mag = 0.30 + 0.70 * u * u;
            sign * mag
        } else {
            self.countdown -= 1;
            0.0
        };
        self.lp_fast += self.a_fast * (imp - self.lp_fast);
        self.lp_warm += self.a_warm * (self.lp_fast - self.lp_warm);
        (self.lp_fast, self.lp_warm)
    }

    fn flush_state(&mut self) {
        self.lp_fast = flush(self.lp_fast);
        self.lp_warm = flush(self.lp_warm);
    }
}

/// Physical surface timbre for a swept-bubble raindrop / eaves-drip resonator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BubbleTimbre {
    /// Rare open-rain standing-puddle swept-bubble ping (`<= 6 %` of rain drops, `10..20 ms`).
    PuddleBubble,
    /// Post-rain eaves or cave stalactite runoff drip (`18..34 ms`).
    RunoffDrip,
}

/// One pre-allocated stochastic raindrop splatter / eaves-drip voice (`0` heap allocs).
#[derive(Clone, Copy, Default)]
struct DropVoice {
    active: bool,
    /// `true` for 2-pole swept-bubble resonator (`PuddleBubble`/`RunoffDrip`),
    /// `false` for un-pitched broadband bandpass `WaterSplatter`.
    is_bubble: bool,
    age: u32,
    len: u32,
    /// Broadband splatter exponential amplitude envelope & per-sample decay multiplier.
    env: f32,
    env_decay: f32,
    /// Short `2..4` sample soft excitation burst for bubble drips.
    excite_left: u8,
    excite_amp: f32,
    y1: f32,
    y2: f32,
    c1: f32,
    c2: f32,
    dc1: f32,
    pan_l: f32,
    pan_r: f32,
    /// Bandpass / shelter damping one-pole filter states.
    lp: f32,
    lp_a: f32,
    hp: f32,
    hp_a: f32,
}

impl DropVoice {
    /// Triggers an un-pitched ultra-short (`1.2..5.5 ms`) broadband bandpass-filtered
    /// (`1.1..6.2 kHz`) wet water-splatter micro-transient.
    fn trigger_splatter(&mut self, amp: f32, pan: f32, shelter: f32, rng: &mut Rng) {
        let dur_ms = 1.2 + 4.3 * rng.unit();
        let dur_frames = ((dur_ms * 0.001) * SR).round().clamp(58.0, 264.0) as u32;
        // Exponential decay reaching ~5 % at `dur_frames` (`tau ~ dur / 3.0`).
        let tau_frames = (dur_frames as f32 / 3.0).max(16.0);
        let env_decay = (-1.0 / tau_frames).exp();

        // Broadband wet splatter passband (`1.1..6.2 kHz` open; strongly darkened under shelter).
        let u_band = rng.unit();
        let hp_open = 1_100.0 + 1_200.0 * u_band;
        let lp_open = (hp_open + 1_400.0 + 2_500.0 * rng.unit()).clamp(2_200.0, 6_200.0);
        let lp_fc = lp_open * (1.0 - shelter) + 520.0 * shelter;
        let hp_fc = hp_open * (1.0 - shelter) + 220.0 * shelter;
        let angle = (pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * FRAC_PI_2;

        self.active = true;
        self.is_bubble = false;
        self.age = 0;
        self.len = dur_frames;
        self.env = amp;
        self.env_decay = env_decay;
        self.excite_left = 0;
        self.excite_amp = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
        self.c1 = 0.0;
        self.c2 = 0.0;
        self.dc1 = 0.0;
        self.pan_l = angle.cos();
        self.pan_r = angle.sin();
        self.lp = 0.0;
        self.lp_a = lp_coeff(lp_fc);
        self.hp = 0.0;
        self.hp_a = lp_coeff(hp_fc.min(lp_fc * 0.72));
    }

    /// Triggers a swept-bubble 2-pole resonator strictly for rare standing-puddle drops (`<= 6 %`)
    /// or sheltered post-rain eaves/cave `RunoffDrip`s.
    fn trigger_bubble(
        &mut self,
        timbre: BubbleTimbre,
        freq_hz: f32,
        amp: f32,
        pan: f32,
        shelter: f32,
        rng: &mut Rng,
    ) {
        let is_runoff_drip = timbre == BubbleTimbre::RunoffDrip;
        let (r, dur_ms, sweep, excite_n) = if is_runoff_drip {
            let dur = 18.0 + 16.0 * rng.unit();
            let r = 0.9945 + 0.0020 * rng.unit();
            let sweep = 1.18 + 0.08 * rng.unit();
            (r, dur, sweep, 3u8)
        } else {
            let dur = 10.0 + 10.0 * rng.unit();
            let r = 0.985 + 0.005 * rng.unit();
            let sweep = 1.10 + 0.07 * rng.unit();
            (r, dur, sweep, 3u8)
        };

        let dur_frames = ((dur_ms * 0.001) * SR).round().clamp(160.0, 1_800.0) as u32;
        let w0 = TAU * freq_hz.clamp(280.0, 2_200.0) * INV_SR;
        let w1 = (w0 * sweep).clamp(TAU * 240.0 * INV_SR, PI * 0.85);
        let c1_0 = 2.0 * r * w0.cos();
        let c1_1 = 2.0 * r * w1.cos();
        let angle = (pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * FRAC_PI_2;

        // Under shelter, low-pass drips cleanly below 2.5 kHz while keeping warm cave clarity.
        let lp_fc = if is_runoff_drip {
            2_200.0 * (1.0 - shelter) + 900.0 * shelter
        } else {
            3_600.0 * (1.0 - shelter) + 460.0 * shelter
        };

        self.active = true;
        self.is_bubble = true;
        self.age = 0;
        self.len = dur_frames;
        self.env = 0.0;
        self.env_decay = 0.0;
        self.excite_left = excite_n;
        self.excite_amp = amp / f32::from(excite_n);
        self.y1 = 0.0;
        self.y2 = 0.0;
        self.c1 = c1_0;
        self.c2 = -(r * r);
        self.dc1 = (c1_1 - c1_0) / (dur_frames as f32);
        self.pan_l = angle.cos();
        self.pan_r = angle.sin();
        self.lp = 0.0;
        self.lp_a = lp_coeff(lp_fc);
        self.hp = 0.0;
        self.hp_a = 0.0;
    }

    #[inline]
    fn step(&mut self, rng: &mut Rng) -> (f32, f32) {
        let out = if self.is_bubble {
            let drive = if self.excite_left > 0 {
                self.excite_left -= 1;
                self.excite_amp * (0.55 + 0.45 * rng.bipolar())
            } else {
                0.0
            };
            let y = drive + self.c1 * self.y1 + self.c2 * self.y2;
            self.y2 = self.y1;
            self.y1 = y;
            self.c1 += self.dc1;
            self.lp += self.lp_a * (y - self.lp);
            self.age += 1;
            if self.age >= self.len
                || (self.age > 32 && self.y1.abs() < 1e-6 && self.y2.abs() < 1e-6)
            {
                self.active = false;
                self.y1 = 0.0;
                self.y2 = 0.0;
                self.lp = 0.0;
            }
            self.lp
        } else {
            // Soft 4-sample onset avoids harsh click while preserving crisp wet splatter attack.
            let rise = if self.age < 4 {
                (self.age + 1) as f32 * 0.25
            } else {
                1.0
            };
            let x = rng.bipolar() * self.env * rise;
            self.env *= self.env_decay;
            self.lp += self.lp_a * (x - self.lp);
            self.hp += self.hp_a * (self.lp - self.hp);
            let y = self.lp - self.hp;
            self.age += 1;
            if self.age >= self.len || self.env < 1e-5 {
                self.active = false;
                self.env = 0.0;
                self.lp = 0.0;
                self.hp = 0.0;
            }
            y
        };
        (out * self.pan_l, out * self.pan_r)
    }

    fn flush_state(&mut self) {
        self.y1 = flush(self.y1);
        self.y2 = flush(self.y2);
        self.lp = flush(self.lp);
        self.hp = flush(self.hp);
    }
}

/// Natural multi-layered rainfall + post-rain runoff drip synthesizer owned by `WeatherSynth`.
pub(super) struct RainLayer {
    pink_l: PinkTilt,
    pink_r: PinkTilt,
    velvet_l: VelvetChannel,
    velvet_r: VelvetChannel,
    /// Two slow independent rain-curtain breath phases (decorrelated L/R modulation).
    breath_l: f32,
    breath_r: f32,
    /// Slow asymmetric post-rain runoff/eaves drip reservoir (`tau_off = 2.4 s`).
    runoff: f32,
    /// Pre-allocated stochastic drop splatter / drip pool (`32` slots).
    drops: [DropVoice; DROP_SLOTS],
    next_drop: usize,
    /// Poisson exponential inter-arrival timer in seconds until the next raindrop impact.
    next_drop_s: f32,
    /// Poisson exponential inter-arrival timer in seconds until the next eaves/cave runoff drip.
    next_drip_s: f32,
    /// Cascaded 2-pole low-pass + 320 Hz high-pass wash states (`L`, `R`) for warm non-hissy
    /// `320 Hz .. 3.2 kHz` falling-water rain curtain (trims harsh `> 5.5 kHz` static).
    wash_lp1_l: f32,
    wash_lp1_r: f32,
    wash_lp2_l: f32,
    wash_lp2_r: f32,
    wash_lp2_a: f32,
    wash_hp_l: f32,
    wash_hp_r: f32,
    wash_hp_a: f32,
}

impl RainLayer {
    pub(super) fn new() -> Self {
        Self {
            pink_l: PinkTilt::new(),
            pink_r: PinkTilt::new(),
            velvet_l: VelvetChannel::new(3_400.0, 1_120.0, 7),
            velvet_r: VelvetChannel::new(3_750.0, 1_020.0, 19),
            breath_l: 0.3,
            breath_r: 2.1,
            runoff: 0.0,
            drops: [DropVoice::default(); DROP_SLOTS],
            next_drop: 0,
            next_drop_s: 0.0,
            next_drip_s: 0.0,
            wash_lp1_l: 0.0,
            wash_lp1_r: 0.0,
            wash_lp2_l: 0.0,
            wash_lp2_r: 0.0,
            wash_lp2_a: lp_coeff(5_200.0),
            wash_hp_l: 0.0,
            wash_hp_r: 0.0,
            wash_hp_a: lp_coeff(320.0),
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.runoff == 0.0 && !self.drops.iter().any(|d| d.active)
    }

    /// Updates block-rate runoff reservoir, atmospheric breath modulation, and Poisson-timed
    /// raindrop / eaves-drip spawns. Returns `(wash_lp_a, velvet_grid, breath_gain_l, breath_gain_r, any_drops)`.
    pub(super) fn prepare_block(
        &mut self,
        rain: f32,
        shelter: f32,
        snow: f32,
        dt_block: f32,
        rng: &mut Rng,
    ) -> (f32, f32, f32, f32, bool) {
        let runoff_tau = if rain > self.runoff {
            RUNOFF_TAU_ON_S
        } else {
            RUNOFF_TAU_OFF_S
        };
        let runoff_a = 1.0 - (-dt_block / runoff_tau).exp();
        self.runoff += (rain - self.runoff) * runoff_a;
        if rain == 0.0 && self.runoff < 1e-4 {
            self.runoff = 0.0;
        }

        // Slow, non-harmonic stereo sheet undulation so rain breathes naturally across the valley.
        self.breath_l = (self.breath_l + dt_block * 0.23 * TAU) % TAU;
        self.breath_r = (self.breath_r + dt_block * 0.31 * TAU) % TAU;
        let breath_gain_l = 1.0 + 0.10 * self.breath_l.sin();
        let breath_gain_r = 1.0 + 0.10 * self.breath_r.sin();

        // Spawn natural Poisson-timed stochastic raindrops (active rain) and eaves/cave drips.
        self.spawn_poisson_impacts(rain, shelter, snow, dt_block, rng);

        // Warm 320 Hz .. 3.2 kHz open rain-curtain wash (paired with second pole at 5.2 kHz to
        // trim harsh > 5.5 kHz white-noise static); both poles lower smoothly under shelter for
        // >= 15 dB attenuation above 2.5 kHz.
        let open_fc = 2_300.0 + 1_100.0 * rain;
        let wash_fc = (open_fc * (1.0 - shelter) + 480.0 * shelter) * (1.0 - 0.50 * snow);
        let wash_lp_a = lp_coeff(wash_fc.clamp(360.0, 4_200.0));
        let lp2_fc = (5_200.0 * (1.0 - shelter) + 680.0 * shelter) * (1.0 - 0.40 * snow);
        self.wash_lp2_a = lp_coeff(lp2_fc.clamp(500.0, 5_500.0));

        // Velvet impulse density scales smoothly with rain intensity (`~108..26` samples/pulse).
        let velvet_grid = (108.0 - 80.0 * rain.sqrt()).clamp(24.0, 116.0);
        let any_drops = self.drops.iter().any(|d| d.active);
        (
            wash_lp_a,
            velvet_grid,
            breath_gain_l,
            breath_gain_r,
            any_drops,
        )
    }

    fn spawn_poisson_impacts(
        &mut self,
        rain: f32,
        shelter: f32,
        snow: f32,
        dt_block: f32,
        rng: &mut Rng,
    ) {
        // 1. Dense un-pitched broadband wet water-splatter micro-transients (`180–340 drops/s`
        //    across moderate..heavy rain) with wide `u^3` power-law amplitude dynamics and L/R
        //    stereo micro-panning; `<= 6 %` rare standing-puddle swept bubbles.
        if rain > 0.01 {
            let rate_hz = (180.0 + 160.0 * rain) * rain.powf(0.45) * (1.0 - 0.65 * snow);
            self.next_drop_s -= dt_block;
            let mut budget = 8usize;
            while self.next_drop_s <= 0.0 && budget > 0 {
                budget -= 1;
                let u_wait = (1.0 - rng.unit()).max(1e-4);
                self.next_drop_s += (-u_wait.ln()) / rate_hz;

                let sel = rng.unit();
                // Wide `u^3` power-law amplitude dynamics: mostly soft subtle patters, occasional
                // close bold wet splatters.
                let u_sz = rng.unit();
                let sz = 0.08 + 0.92 * u_sz * u_sz * u_sz;
                let shelter_atten = 1.0 - 0.90 * shelter;
                let pan = rng.bipolar() * 0.92;

                if sel < 0.055 {
                    // `<= 6 %` rare standing-puddle swept-bubble ping.
                    let freq_hz = 560.0 + 1_050.0 * rng.unit();
                    let amp = 0.018 * (0.25 + 0.75 * sz) * rain.sqrt() * shelter_atten;
                    if amp > 5e-4 {
                        let idx = self.next_drop;
                        self.next_drop = (self.next_drop + 1) % DROP_SLOTS;
                        self.drops[idx].trigger_bubble(
                            BubbleTimbre::PuddleBubble,
                            freq_hz,
                            amp,
                            pan,
                            shelter,
                            rng,
                        );
                    }
                } else {
                    // `94.5 %` un-pitched broadband wet water-splatter micro-transient.
                    let amp = 0.085 * sz * rain.sqrt() * shelter_atten;
                    if amp > 5e-4 {
                        let idx = self.next_drop;
                        self.next_drop = (self.next_drop + 1) % DROP_SLOTS;
                        self.drops[idx].trigger_splatter(amp, pan, shelter, rng);
                    }
                }
            }
            if self.next_drop_s < 0.0 {
                self.next_drop_s = 0.0;
            }
        } else {
            self.next_drop_s = 0.0;
        }

        // 2. Post-rain eaves / cave stalactite runoff drips (sustained across `tau_off = 2.4 s`).
        let drip_drive = if self.runoff > 0.015 {
            self.runoff * (0.30 + 0.95 * shelter)
        } else {
            0.0
        };
        if drip_drive > 0.01 {
            // Slower, organic irregular dripping (`3..14 drips/s`) — distinct from heavy patter.
            let drip_rate_hz = if rain > 0.02 {
                3.5 + 7.5 * drip_drive
            } else {
                4.5 + 11.0 * drip_drive
            };
            self.next_drip_s -= dt_block;
            let mut budget = 2usize;
            while self.next_drip_s <= 0.0 && budget > 0 {
                budget -= 1;
                let u_wait = (1.0 - rng.unit()).max(1e-4);
                self.next_drip_s += (-u_wait.ln()) / drip_rate_hz;

                let u_sz = rng.unit();
                let freq = 480.0 + 1_120.0 * rng.unit();
                let amp = (0.042 + 0.068 * u_sz * u_sz) * drip_drive.sqrt();
                let pan = rng.bipolar() * 0.85;
                let idx = self.next_drop;
                self.next_drop = (self.next_drop + 1) % DROP_SLOTS;
                self.drops[idx].trigger_bubble(
                    BubbleTimbre::RunoffDrip,
                    freq,
                    amp,
                    pan,
                    shelter,
                    rng,
                );
            }
            if self.next_drip_s < 0.0 {
                self.next_drip_s = 0.0;
            }
        } else {
            self.next_drip_s = 0.0;
        }
    }

    /// Synthesizes one stereo sample of the warm `320 Hz .. 3.2 kHz` bandlimited rain-curtain
    /// wash (`bed_l`, `bed_r`).
    #[inline]
    #[allow(
        clippy::too_many_arguments,
        reason = "hot per-sample rain-sheet step takes precomputed block-rate gains to stay <= 0.02 ms"
    )]
    pub(super) fn step_wash(
        &mut self,
        wl: f32,
        wr: f32,
        rain: f32,
        shelter: f32,
        hf_mul: f32,
        wash_lp_a: f32,
        velvet_grid: f32,
        breath_l: f32,
        breath_r: f32,
        rng_l: &mut Rng,
        rng_r: &mut Rng,
    ) -> (f32, f32) {
        if rain <= 0.0 {
            return (0.0, 0.0);
        }
        // Decorrelated stereo pink-tilted falling-water curtain + gentle velvet sheet granularity.
        let pl = self.pink_l.step(wl);
        let pr = self.pink_r.step(wr);
        let (vl_hi, vl_mid) = self.velvet_l.step(velvet_grid, rng_l);
        let (vr_hi, vr_mid) = self.velvet_r.step(velvet_grid, rng_r);

        let raw_l = pl * (0.56 + 0.14 * rain) + vl_mid * 0.30 + (vl_hi - vl_mid) * (0.26 * hf_mul);
        let raw_r = pr * (0.56 + 0.14 * rain) + vr_mid * 0.30 + (vr_hi - vr_mid) * (0.26 * hf_mul);

        // 2-pole LP (rolling off harsh > 5.5 kHz static) + 320 Hz HP for warm falling-water body.
        self.wash_lp1_l += wash_lp_a * (raw_l - self.wash_lp1_l);
        self.wash_lp1_r += wash_lp_a * (raw_r - self.wash_lp1_r);
        self.wash_lp2_l += self.wash_lp2_a * (self.wash_lp1_l - self.wash_lp2_l);
        self.wash_lp2_r += self.wash_lp2_a * (self.wash_lp1_r - self.wash_lp2_r);
        self.wash_hp_l += self.wash_hp_a * (self.wash_lp2_l - self.wash_hp_l);
        self.wash_hp_r += self.wash_hp_a * (self.wash_lp2_r - self.wash_hp_r);

        let level = (0.38 * rain.powf(0.85)) * (1.0 - 0.38 * shelter);
        (
            (self.wash_lp2_l - self.wash_hp_l) * level * breath_l,
            (self.wash_lp2_r - self.wash_hp_r) * level * breath_r,
        )
    }

    /// Advances all active stochastic raindrop splatter / eaves-drip voices by one stereo sample.
    #[inline]
    pub(super) fn step_drops(&mut self, rng: &mut Rng) -> (f32, f32) {
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for d in &mut self.drops {
            if d.active {
                let (dl, dr) = d.step(rng);
                l += dl;
                r += dr;
            }
        }
        (l, r)
    }

    /// Flushes all filter states at block edge to prevent subnormal CPU spikes.
    pub(super) fn flush_state(&mut self) {
        self.pink_l.flush_state();
        self.pink_r.flush_state();
        self.velvet_l.flush_state();
        self.velvet_r.flush_state();
        self.wash_lp1_l = flush(self.wash_lp1_l);
        self.wash_lp1_r = flush(self.wash_lp1_r);
        self.wash_lp2_l = flush(self.wash_lp2_l);
        self.wash_lp2_r = flush(self.wash_lp2_r);
        self.wash_hp_l = flush(self.wash_hp_l);
        self.wash_hp_r = flush(self.wash_hp_r);
        for d in &mut self.drops {
            if d.active {
                d.flush_state();
            }
        }
    }
}
