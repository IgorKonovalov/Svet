//! Natural multi-layered rainfall and post-rain drip DSP (`ADR-0134`, `Plan 0182` Phase 5).
//!
//! Combines three zero-allocation layers:
//! 1. Decorrelated stereo pink-tilted diffuse rain wash with slow independent atmospheric breath
//!    so distant and mid-range rain curtains never sound like flat static white noise.
//! 2. Sparse velvet-noise micro-impulse texture shaped by rain intensity and shelter muffling,
//!    giving natural silky rain-sheet granularity.
//! 3. A pre-allocated `24`-slot Poisson-timed stochastic impact pool with power-law drop
//!    amplitudes across three physical surface timbres: soft damped stone/soil thuds
//!    (`4..10 ms`), mid-band foliage patter (`6..15 ms`), and subtle wet-puddle / eaves-runoff
//!    swept-bubble pings (`10..22 ms` in rain, longer for sheltered `2.4 s` runoff drips).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::reverb::flush;

use super::{INV_SR, Rng, SR, lp_coeff};

/// Pre-allocated stochastic drop/drip impact voice slots (`0` callback allocations).
const DROP_SLOTS: usize = 24;
/// Post-rain runoff / eaves drip decay time constant (`2.4 s`).
const RUNOFF_TAU_OFF_S: f32 = 2.4;
/// Fast runoff wet-up time constant (`0.35 s`).
const RUNOFF_TAU_ON_S: f32 = 0.35;

/// Lightweight 3-stage pink-tilted filter (`~ -3 dB/oct` roll-off over `200 Hz..12 kHz`),
/// replacing flat white hiss with warm natural rainfall broadband wash.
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
            let mag = 0.35 + 0.65 * u * u;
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

/// Physical surface timbre for a stochastic raindrop micro-impact.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DropTimbre {
    /// Soft damped stone/soil thud (`4..10 ms`, `240..750 Hz`).
    StoneThud,
    /// Mid-band foliage/canopy patter (`6..15 ms`, `900..2,600 Hz`).
    FoliagePatter,
    /// Subtle open-rain wet-puddle swept-bubble ping (`10..22 ms`).
    PuddleBubble,
    /// Post-rain eaves or cave stalactite runoff drip (`18..34 ms`).
    RunoffDrip,
}

/// One pre-allocated stochastic raindrop / eaves-drip resonator voice (`0` heap allocs).
#[derive(Clone, Copy, Default)]
struct DropVoice {
    active: bool,
    age: u32,
    len: u32,
    /// Short `2..4` sample soft excitation burst (eliminates synthetic unit-impulse clicks).
    excite_left: u8,
    excite_amp: f32,
    y1: f32,
    y2: f32,
    c1: f32,
    c2: f32,
    dc1: f32,
    pan_l: f32,
    pan_r: f32,
    /// Extra HF damping state so sheltered impacts warm naturally.
    lp: f32,
    lp_a: f32,
}

impl DropVoice {
    fn trigger(
        &mut self,
        timbre: DropTimbre,
        freq_hz: f32,
        amp: f32,
        pan: f32,
        shelter: f32,
        rng: &mut Rng,
    ) {
        let is_runoff_drip = timbre == DropTimbre::RunoffDrip;
        let (r, dur_ms, sweep, excite_n) = match timbre {
            DropTimbre::StoneThud => {
                // Heavily damped earthy thud: `4..10 ms`, no upward pitch chirp.
                let dur = 4.0 + 6.0 * rng.unit();
                let r = 0.915 + 0.040 * rng.unit();
                (r, dur, 0.96, 4u8)
            }
            DropTimbre::FoliagePatter => {
                // Organic mid-band leaf/rock patter: `6..15 ms`, slight downward relaxation.
                let dur = 6.0 + 9.0 * rng.unit();
                let r = 0.935 + 0.032 * rng.unit();
                (r, dur, 0.98, 3u8)
            }
            DropTimbre::PuddleBubble => {
                let dur = 10.0 + 12.0 * rng.unit();
                let r = 0.985 + 0.006 * rng.unit();
                let sweep = 1.10 + 0.08 * rng.unit();
                (r, dur, sweep, 3u8)
            }
            DropTimbre::RunoffDrip => {
                let dur = 18.0 + 16.0 * rng.unit();
                let r = 0.9945 + 0.0020 * rng.unit();
                let sweep = 1.18 + 0.08 * rng.unit();
                (r, dur, sweep, 3u8)
            }
        };

        let dur_frames = ((dur_ms * 0.001) * SR).round().clamp(160.0, 1_800.0) as u32;
        let w0 = TAU * freq_hz.clamp(220.0, 3_400.0) * INV_SR;
        let w1 = (w0 * sweep).clamp(TAU * 180.0 * INV_SR, PI * 0.85);
        let c1_0 = 2.0 * r * w0.cos();
        let c1_1 = 2.0 * r * w1.cos();
        let angle = (pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * FRAC_PI_2;

        // Under shelter, low-pass raindrop impacts more heavily while keeping eaves drips clear.
        let lp_fc = if is_runoff_drip {
            3_600.0 - 1_600.0 * shelter
        } else {
            4_200.0 * (1.0 - 0.72 * shelter) + 520.0
        };

        self.active = true;
        self.age = 0;
        self.len = dur_frames;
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
    }

    #[inline]
    fn step(&mut self, rng: &mut Rng) -> (f32, f32) {
        let drive = if self.excite_left > 0 {
            self.excite_left -= 1;
            // Soft half-sine / noise-textured onset avoids sharp metallic clicks.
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
        if self.age >= self.len || (self.age > 32 && self.y1.abs() < 1e-6 && self.y2.abs() < 1e-6) {
            self.active = false;
            self.y1 = 0.0;
            self.y2 = 0.0;
            self.lp = 0.0;
        }
        (self.lp * self.pan_l, self.lp * self.pan_r)
    }

    fn flush_state(&mut self) {
        self.y1 = flush(self.y1);
        self.y2 = flush(self.y2);
        self.lp = flush(self.lp);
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
    /// Pre-allocated stochastic drop impact / drip pool.
    drops: [DropVoice; DROP_SLOTS],
    next_drop: usize,
    /// Poisson exponential inter-arrival timer in seconds until the next raindrop impact.
    next_drop_s: f32,
    /// Poisson exponential inter-arrival timer in seconds until the next eaves/cave runoff drip.
    next_drip_s: f32,
    /// Shelter-muffled rain wash LP states (`L`, `R`) for smooth natural roll-off.
    wash_lp_l: f32,
    wash_lp_r: f32,
    wash_hp_l: f32,
    wash_hp_r: f32,
    wash_hp_a: f32,
}

impl RainLayer {
    pub(super) fn new() -> Self {
        Self {
            pink_l: PinkTilt::new(),
            pink_r: PinkTilt::new(),
            velvet_l: VelvetChannel::new(3_900.0, 1_150.0, 7),
            velvet_r: VelvetChannel::new(4_250.0, 1_040.0, 19),
            breath_l: 0.3,
            breath_r: 2.1,
            runoff: 0.0,
            drops: [DropVoice::default(); DROP_SLOTS],
            next_drop: 0,
            next_drop_s: 0.0,
            next_drip_s: 0.0,
            wash_lp_l: 0.0,
            wash_lp_r: 0.0,
            wash_hp_l: 0.0,
            wash_hp_r: 0.0,
            wash_hp_a: lp_coeff(145.0),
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
        let breath_gain_l = 1.0 + 0.11 * self.breath_l.sin();
        let breath_gain_r = 1.0 + 0.11 * self.breath_r.sin();

        // Spawn natural Poisson-timed stochastic raindrops (active rain) and eaves/cave drips.
        self.spawn_poisson_impacts(rain, shelter, snow, dt_block, rng);

        // Shelter smoothly lowers the rain-sheet cutoff (`~6.2 kHz` open -> `~680 Hz` deep cover),
        // giving `>= 15 dB` attenuation above `2.5 kHz` without sounding hollow or metallic.
        let open_fc = 3_600.0 + 2_800.0 * rain;
        let wash_fc = (open_fc * (1.0 - 0.87 * shelter) + 520.0 * shelter) * (1.0 - 0.50 * snow);
        let wash_lp_a = lp_coeff(wash_fc.clamp(420.0, 7_200.0));

        // Velvet impulse density scales smoothly with rain intensity (`~105..28` samples/pulse).
        let velvet_grid = (112.0 - 82.0 * rain.sqrt()).clamp(24.0, 120.0);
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
        // 1. Open/mid-field raindrop micro-impacts: Poisson exponential inter-arrival times
        //    (never a regular clock!) with power-law amplitudes and natural surface timbres.
        if rain > 0.01 {
            let rate_hz = (28.0 + 135.0 * rain * rain) * (1.0 - 0.65 * snow);
            self.next_drop_s -= dt_block;
            let mut budget = 4usize;
            while self.next_drop_s <= 0.0 && budget > 0 {
                budget -= 1;
                let u_wait = (1.0 - rng.unit()).max(1e-4);
                self.next_drop_s += (-u_wait.ln()) / rate_hz;

                let sel = rng.unit();
                let (timbre, freq_hz) = if sel < 0.46 {
                    // Soft damped stone / soil thud (`240..760 Hz`).
                    (DropTimbre::StoneThud, 240.0 + 520.0 * rng.unit())
                } else if sel < 0.86 {
                    // Mid-band foliage / rock patter (`880..2,550 Hz`).
                    (DropTimbre::FoliagePatter, 880.0 + 1_670.0 * rng.unit())
                } else {
                    // Occasional subtle wet-puddle bubble ping (`580..1,650 Hz`).
                    (DropTimbre::PuddleBubble, 580.0 + 1_070.0 * rng.unit())
                };

                // Power-law amplitude distribution (`u^2.3`): mostly subtle soft drops, rare bold drops.
                let u_sz = rng.unit();
                let sz = 0.22 + 0.78 * u_sz * u_sz * u_sz.sqrt();
                let base_gain = match timbre {
                    DropTimbre::StoneThud => 0.070,
                    DropTimbre::FoliagePatter => 0.056,
                    DropTimbre::PuddleBubble | DropTimbre::RunoffDrip => 0.026,
                };
                let shelter_atten = 1.0 - 0.82 * shelter;
                let amp = base_gain * sz * rain.sqrt() * shelter_atten;
                if amp > 5e-4 {
                    let pan = rng.bipolar() * 0.90;
                    let idx = self.next_drop;
                    self.next_drop = (self.next_drop + 1) % DROP_SLOTS;
                    self.drops[idx].trigger(timbre, freq_hz, amp, pan, shelter, rng);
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
                let freq = 480.0 + 1_220.0 * rng.unit();
                let amp = (0.042 + 0.068 * u_sz * u_sz) * drip_drive.sqrt();
                let pan = rng.bipolar() * 0.85;
                let idx = self.next_drop;
                self.next_drop = (self.next_drop + 1) % DROP_SLOTS;
                self.drops[idx].trigger(DropTimbre::RunoffDrip, freq, amp, pan, shelter, rng);
            }
            if self.next_drip_s < 0.0 {
                self.next_drip_s = 0.0;
            }
        } else {
            self.next_drip_s = 0.0;
        }
    }

    /// Synthesizes one stereo sample of the diffuse pink + velvet rain sheet (`bed_l`, `bed_r`).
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
        // Layer 1: Smooth decorrelated stereo pink-tilted distant rain sheet.
        let pl = self.pink_l.step(wl);
        let pr = self.pink_r.step(wr);
        // Layer 2: Sparse velvet-noise micro-granularity (organic droplet sheet texture).
        let (vl_hi, vl_mid) = self.velvet_l.step(velvet_grid, rng_l);
        let (vr_hi, vr_mid) = self.velvet_r.step(velvet_grid, rng_r);

        // Blend velvety diffuse rain wash (`~65 %` pink sheet + `~35 %` velvet texture),
        // shaping upper hiss smoothly by `hf_mul` (shelter + snow damping).
        let raw_l = pl * (0.48 + 0.14 * rain) + vl_mid * 0.34 + (vl_hi - vl_mid) * (0.36 * hf_mul);
        let raw_r = pr * (0.48 + 0.14 * rain) + vr_mid * 0.34 + (vr_hi - vr_mid) * (0.36 * hf_mul);

        // Shelter low-pass + gentle 145 Hz high-pass so rain wash never turns muddy/boomy.
        self.wash_lp_l += wash_lp_a * (raw_l - self.wash_lp_l);
        self.wash_lp_r += wash_lp_a * (raw_r - self.wash_lp_r);
        self.wash_hp_l += self.wash_hp_a * (self.wash_lp_l - self.wash_hp_l);
        self.wash_hp_r += self.wash_hp_a * (self.wash_lp_r - self.wash_hp_r);

        let level = (0.34 * rain.powf(0.85)) * (1.0 - 0.38 * shelter);
        (
            (self.wash_lp_l - self.wash_hp_l) * level * breath_l,
            (self.wash_lp_r - self.wash_hp_r) * level * breath_r,
        )
    }

    /// Advances all active stochastic raindrop / eaves-drip impact voices by one stereo sample.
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
        self.wash_lp_l = flush(self.wash_lp_l);
        self.wash_lp_r = flush(self.wash_lp_r);
        self.wash_hp_l = flush(self.wash_hp_l);
        self.wash_hp_r = flush(self.wash_hp_r);
        for d in &mut self.drops {
            if d.active {
                d.flush_state();
            }
        }
    }
}
