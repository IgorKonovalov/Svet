//! Cosmetic client weather state, multi-rate surface moisture reservoirs, moving Z-up storm
//! fronts, seeded lightning strikes, and optional autonomous weather cycling (`ADR-0031`,
//! `ADR-0134`, `Plan 0036`, `Plan 0182`).
//!
//! All simulation is clock-free and driven strictly by integer ticks (`Weather::step`). Wind
//! velocities are Z-up horizontal `(x, y)` in physical metres per second, and Koschmieder haze
//! visual range (`150 m` floor at `haze = 1.0`, `aerosol_washout = 0.0`) is independent of
//! [`svet_world::World::voxel_size`].

pub(crate) mod channel;
pub(crate) mod lightning;
mod storm_front;
pub(crate) mod zones;

pub use channel::DirectedStrike;
pub use storm_front::{StormFront, StormSample};
pub use zones::{MAX_WEATHER_ZONES, WeatherZone, WeatherZoneKind};

use lightning::{AFTERGLOW_END_S, ActiveStrike, LEADER_TIME_S, StrikeKind, stroke_at};
use zones::WeatherZoneGpu;

/// Default simulation tick rate (`60 Hz`).
const DEFAULT_TICK_HZ: u32 = 60;

/// `WeatherUniform::info[0]` bit: weather system active this frame.
pub(crate) const WEATHER_FLAG_ACTIVE: u32 = 1 << 0;
/// `WeatherUniform::info[0]` bit: `FallMap` allocated and valid (Phase 2).
pub(crate) const WEATHER_FLAG_FALL_MAP: u32 = 1 << 1;
/// `WeatherUniform::info[0]` bit: current or previous lightning flash active (Phase 2).
pub(crate) const WEATHER_FLAG_FLASH: u32 = 1 << 2;
/// `WeatherUniform::info[0]` bit: post-FSR 2 precipitation particles active (Phase 3).
pub(crate) const WEATHER_FLAG_PRECIP: u32 = 1 << 3;
/// `WeatherUniform::info[0]` bit: spatial Z-up `StormFront` active (`Plan 0182` Phase 1).
pub(crate) const WEATHER_FLAG_STORM_FRONT: u32 = 1 << 4;
/// `WeatherUniform::info[0]` bit: 3D cloud-pocket lightning afterglow active (`Plan 0182` Phase 2).
pub(crate) const WEATHER_FLAG_POCKET: u32 = 1 << 5;
/// `WeatherUniform::info[0]` bit: one or more subterranean `WeatherZone`s active (`Plan 0182` Phase 2).
pub(crate) const WEATHER_FLAG_ZONES: u32 = 1 << 6;

/// Background `sky_aerial` aerosol scrub fraction at `aerosol_washout = 1.0`.
const AEROSOL_SCRUB_FRACTION: f32 = 0.65;

/// Surface reservoir exponential time constants in seconds (`weather-and-storm-systems.md` §2).
const TAU_WET_ROCK_S: f32 = 4.4;
const TAU_DRY_ROCK_S: f32 = 39.0;
const TAU_WET_LEAF_S: f32 = 1.45;
const TAU_DRY_LEAF_S: f32 = 12.0;
const TAU_FILL_PUDDLE_S: f32 = 8.0;
const TAU_DRAIN_PUDDLE_S: f32 = 75.0;
const TAU_SNOW_ACC_S: f32 = 42.0;
const TAU_SNOW_MELT_S: f32 = 110.0;
const TAU_WASHOUT_S: f32 = 18.0;
const TAU_RECOVER_S: f32 = 180.0;
const TAU_STATE_BLEND_S: f32 = 2.0;
const TAU_FLASH_DECAY_S: f32 = 0.055;

/// Quality tier of the weather pipeline (`RenderSettings::weather`, `ApplyClass::Live`,
/// `ADR-0031`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherQuality {
    /// Disabled: `+0 B` `FallMap` VRAM, zero weather compute/render dispatches, zero shading changes.
    Off,
    /// `16` dirty `FallMap` tiles/frame, `0.45x` particle density (`Profile::Portable`).
    Low,
    /// `64` dirty `FallMap` tiles/frame, `1.0x` particle density (`Profile::Floor`/`Performance`/`High`).
    #[default]
    Medium,
    /// `64` dirty `FallMap` tiles/frame, `1.6x` particle density (`Profile::Rich`).
    High,
}

crate::frame::named_enum!(WeatherQuality {
    Off => "off",
    Low => "low",
    Medium => "medium",
    High => "high",
});

impl WeatherQuality {
    /// Next tier in [`WeatherQuality::ALL`] order, wrapping.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&q| q == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Maximum dirty `FallMap` tiles refreshed per frame (`0` when [`WeatherQuality::Off`]).
    pub const fn tiles_per_frame(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Low => 16,
            Self::Medium | Self::High => 64,
        }
    }

    /// Particle density multiplier for `precip.wgsl` (`0.0` when [`WeatherQuality::Off`]).
    pub const fn particle_scale(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Low => 0.45,
            Self::Medium => 1.0,
            Self::High => 1.6,
        }
    }
}

/// Target or instantaneous meteorological parameters (Z-up, physical metres, no GPU types;
/// `ADR-0031`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeatherState {
    /// Rain precipitation rate in `[0, 1]`.
    pub rain: f32,
    /// Snowfall precipitation rate in `[0, 1]`.
    pub snow: f32,
    /// Z-up horizontal wind velocity `(x, y)` in `m/s`; slants `FallMap` and precipitation streaks.
    pub wind_m_s: [f32; 2],
    /// Cloud cover in `[0, 1]` driving solar insolation drying and coupled cloud coverage.
    pub cloud_coverage: f32,
    /// Koschmieder humidity haze scale in `[0, 1]` (`150 m` visual range floor at `1.0`).
    pub haze: f32,
    /// Mean seeded lightning strikes per minute (`0` for forced strikes only).
    pub lightning_per_minute: f32,
}

impl WeatherState {
    /// Clear, dry weather (`WeatherState::default()`).
    pub const fn clear() -> Self {
        Self {
            rain: 0.0,
            snow: 0.0,
            wind_m_s: [0.0, 0.0],
            cloud_coverage: 0.0,
            haze: 0.0,
            lightning_per_minute: 0.0,
        }
    }

    /// Steady rain preset.
    pub const fn rain() -> Self {
        Self {
            rain: 0.65,
            snow: 0.0,
            wind_m_s: [4.5, 1.5],
            cloud_coverage: 0.78,
            haze: 0.35,
            lightning_per_minute: 0.0,
        }
    }

    /// Heavy storm preset with wind, rain, and seeded 5-stage 3D forked + intra-cloud sheet
    /// lightning (`ADR-0134`, `Plan 0182` Phase 2).
    pub const fn storm() -> Self {
        Self {
            rain: 1.0,
            snow: 0.0,
            wind_m_s: [11.0, 3.5],
            cloud_coverage: 0.96,
            haze: 0.65,
            lightning_per_minute: 6.0,
        }
    }

    /// Steady snowfall preset.
    pub const fn snow() -> Self {
        Self {
            rain: 0.0,
            snow: 0.85,
            wind_m_s: [3.0, 1.0],
            cloud_coverage: 0.88,
            haze: 0.45,
            lightning_per_minute: 0.0,
        }
    }

    /// Heavy overcast humidity fog preset (`~180 m` range).
    pub const fn fog() -> Self {
        Self {
            rain: 0.0,
            snow: 0.0,
            wind_m_s: [1.5, 0.5],
            cloud_coverage: 0.70,
            haze: 0.85,
            lightning_per_minute: 0.0,
        }
    }

    /// Clamps non-finite or out-of-range fields so shaders never observe `NaN` or `Inf`.
    pub(crate) fn sanitize(mut self) -> Self {
        let fin = |x: f32| if x.is_finite() { x } else { 0.0 };
        self.rain = fin(self.rain).clamp(0.0, 1.0);
        self.snow = fin(self.snow).clamp(0.0, 1.0);
        self.wind_m_s = [
            fin(self.wind_m_s[0]).clamp(-50.0, 50.0),
            fin(self.wind_m_s[1]).clamp(-50.0, 50.0),
        ];
        self.cloud_coverage = fin(self.cloud_coverage).clamp(0.0, 1.0);
        self.haze = fin(self.haze).clamp(0.0, 1.0);
        self.lightning_per_minute = fin(self.lightning_per_minute).clamp(0.0, 120.0);
        self
    }

    /// True when no precipitation, haze or lightning is active.
    pub fn is_clear(&self) -> bool {
        self.rain <= 0.0 && self.snow <= 0.0 && self.haze <= 0.0 && self.lightning_per_minute <= 0.0
    }
}

/// Multi-rate surface moisture and atmospheric washout reservoirs evolved by [`Weather::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceMoisture {
    /// Porous rock/soil dampness (`tau_wet = 4.4 s`, `tau_dry = 39 s / S`).
    pub wetness: f32,
    /// Fast-drying canopy foliage film (`tau_wet = 1.45 s`, `tau_dry = 12 s / S`).
    pub leaf_water: f32,
    /// Closed-basin standing water (`tau_fill = 8 s`, `tau_drain = 75 s / S`).
    pub puddles: f32,
    /// Snow and frost blanket (`tau_acc = 42 s`, `tau_melt = 110 s / (S + 2.7 * rain)`).
    pub snow_cover: f32,
    /// Wet-deposition aerosol scrub clearing post-rain air (`tau_wash = 18 s`, `tau_recover = 180 s`).
    pub aerosol_washout: f32,
}

impl SurfaceMoisture {
    /// Clamps all channels to finite `[0, 1]`.
    pub(crate) fn sanitize(mut self) -> Self {
        let clamp01 = |x: f32| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        self.wetness = clamp01(self.wetness);
        self.leaf_water = clamp01(self.leaf_water);
        self.puddles = clamp01(self.puddles);
        self.snow_cover = clamp01(self.snow_cover);
        self.aerosol_washout = clamp01(self.aerosol_washout);
        self
    }

    /// True when all surface cover channels (excluding washout) are zero.
    pub fn is_dry(&self) -> bool {
        self.wetness <= 0.0
            && self.leaf_water <= 0.0
            && self.puddles <= 0.0
            && self.snow_cover <= 0.0
    }
}

/// Event emitted by [`Weather::step`] or [`Weather::trigger_flash`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WeatherEvent {
    /// A seeded or forced sky lightning discharge.
    LightningFlash {
        /// Simulation tick at which the flash fired.
        tick: u64,
        /// Peak flash intensity multiplier in `[0.6, 1.4]` (or caller value for forced strikes).
        intensity: f32,
        /// Seeded horizontal azimuth in `[0, 2*PI)` radians.
        azimuth_rad: f32,
    },
}

/// Optional deterministic autonomous weather cycle stepped by [`Weather::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeatherCycle {
    /// Whether the cycle drives [`Weather::target`] automatically each tick.
    pub enabled: bool,
    /// Duration of one weather regime epoch in simulation ticks (default `7200` = 2 min at 60 Hz).
    pub period_ticks: u64,
}

impl Default for WeatherCycle {
    fn default() -> Self {
        Self {
            enabled: false,
            period_ticks: 7_200,
        }
    }
}

impl WeatherCycle {
    /// Evaluates the deterministic cycle target state for `(seed, tick)`.
    pub fn state_at(&self, seed: u64, tick: u64) -> WeatherState {
        let period = self.period_ticks.max(60);
        let epoch = tick / period;
        let rem = tick % period;
        let cur = regime_state(seed, epoch);
        let fade_ticks = (period / 6).max(1);
        if epoch == 0 || rem >= fade_ticks {
            return cur;
        }
        let prev = regime_state(seed, epoch - 1);
        let u = (rem as f32) / (fade_ticks as f32);
        let s = u * u * (3.0 - 2.0 * u);
        lerp_state(prev, cur, s)
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn hash_unit_f32(h: u64) -> f32 {
    ((h >> 40) as f32) * (1.0 / 16_777_216.0)
}

fn regime_state(seed: u64, epoch: u64) -> WeatherState {
    let h = splitmix64(seed ^ epoch.wrapping_mul(0x94D0_49BB_1331_11EB) ^ 0x517C_C1B7_2722_0A95);
    let pick = (h % 6) as u32;
    let base = match pick {
        0 => WeatherState::clear(),
        1 => WeatherState::fog(),
        2 => WeatherState::rain(),
        3 => WeatherState::storm(),
        4 => WeatherState {
            rain: 0.25,
            snow: 0.0,
            wind_m_s: [3.0, -1.5],
            cloud_coverage: 0.55,
            haze: 0.15,
            lightning_per_minute: 0.0,
        },
        _ => WeatherState::snow(),
    };
    let h2 = splitmix64(h);
    let angle = hash_unit_f32(h2) * std::f32::consts::TAU;
    let speed = (base.wind_m_s[0].hypot(base.wind_m_s[1])) * (0.75 + 0.5 * hash_unit_f32(h >> 12));
    WeatherState {
        wind_m_s: [speed * angle.cos(), speed * angle.sin()],
        ..base
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_state(a: WeatherState, b: WeatherState, t: f32) -> WeatherState {
    WeatherState {
        rain: lerp_f32(a.rain, b.rain, t),
        snow: lerp_f32(a.snow, b.snow, t),
        wind_m_s: [
            lerp_f32(a.wind_m_s[0], b.wind_m_s[0], t),
            lerp_f32(a.wind_m_s[1], b.wind_m_s[1], t),
        ],
        cloud_coverage: lerp_f32(a.cloud_coverage, b.cloud_coverage, t),
        haze: lerp_f32(a.haze, b.haze, t),
        lightning_per_minute: lerp_f32(a.lightning_per_minute, b.lightning_per_minute, t),
    }
}

fn approach(x: f32, target: f32, dt: f32, tau: f32) -> f32 {
    if tau <= 1e-6 || (target - x).abs() <= 1e-7 {
        return target;
    }
    let alpha = 1.0 - (-dt / tau).exp();
    let next = x + (target - x) * alpha;
    if (target - next).abs() < 1e-6 && target == 0.0 {
        0.0
    } else {
        next.clamp(0.0, 1.0)
    }
}

/// Scheduled cloud-to-ground or intra-cloud sheet strike retained on [`Weather`] until
/// `age_s >= 2.4 s`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScheduledStrike {
    kind: StrikeKind,
    tick: u64,
    from_m: [f32; 3],
    to_m: [f32; 3],
    pocket_m: [f32; 3],
    seed: u32,
    index: u32,
    strength: f32,
}

/// Clock-free tick-stepped cosmetic weather simulator handed to [`crate::Frame::set_weather`].
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    seed: u64,
    tick_hz: u32,
    tick: u64,
    target: WeatherState,
    state: WeatherState,
    moisture: SurfaceMoisture,
    cycle: WeatherCycle,
    flash_intensity: f32,
    last_strike_tick: Option<u64>,
    strike_counter: u32,
    wind_advect_m: [f32; 2],
    storm_front: Option<StormFront>,
    front_observer_xy_m: [f32; 2],
    rainbow_override: f32,
    scheduled_strike: Option<ScheduledStrike>,
    directed_strikes: Vec<DirectedStrike>,
}

impl Default for Weather {
    fn default() -> Self {
        Self::new(1)
    }
}

impl Weather {
    /// Default simulation tick rate (`60 Hz`).
    pub const DEFAULT_TICK_HZ: u32 = DEFAULT_TICK_HZ;

    /// Creates clear weather with `seed` at [`Weather::DEFAULT_TICK_HZ`] (`60 Hz`).
    pub fn new(seed: u64) -> Self {
        Self::with_tick_hz(seed, DEFAULT_TICK_HZ)
    }

    /// Creates clear weather with `seed` at `tick_hz` ticks per second (clamped to `>= 1`).
    pub fn with_tick_hz(seed: u64, tick_hz: u32) -> Self {
        Self {
            seed,
            tick_hz: tick_hz.max(1),
            tick: 0,
            target: WeatherState::clear(),
            state: WeatherState::clear(),
            moisture: SurfaceMoisture::default(),
            cycle: WeatherCycle::default(),
            flash_intensity: 0.0,
            last_strike_tick: None,
            strike_counter: 0,
            wind_advect_m: [0.0, 0.0],
            storm_front: None,
            front_observer_xy_m: [0.0, 0.0],
            rainbow_override: 0.0,
            scheduled_strike: None,
            directed_strikes: Vec::new(),
        }
    }

    /// Schedules a consumer-placed point-to-point [`DirectedStrike`] arc (`ADR-0134`, `Plan 0182`
    /// Phase 2). Plays through its 5-stage discharge around `strike.tick` (`[-0.116 s, 2.4 s)`).
    pub fn add_directed_strike(&mut self, strike: DirectedStrike) {
        let s = strike.sanitize();
        if s.strength > 0.0 {
            self.directed_strikes.push(s);
            if self.directed_strikes.len() > 8 {
                let excess = self.directed_strikes.len() - 8;
                self.directed_strikes.drain(0..excess);
            }
        }
    }

    /// Clears all queued [`DirectedStrike`] arcs.
    pub fn clear_directed_strikes(&mut self) {
        self.directed_strikes.clear();
    }

    /// Triggers a 5-stage 3D cloud-to-ground forked lightning bolt contacting at `contact_tick`
    /// (current tick when `contact_tick == self.tick()`) with cloud charge pocket `pocket_m`.
    pub fn trigger_bolt(
        &mut self,
        contact_tick: u64,
        from_m: [f32; 3],
        to_m: [f32; 3],
        pocket_m: [f32; 3],
        strength: f32,
    ) -> WeatherEvent {
        let s = if strength.is_finite() {
            strength.clamp(0.0, 2.0)
        } else {
            1.0
        };
        let idx = self.strike_counter;
        self.strike_counter = self.strike_counter.wrapping_add(1);
        let seed = (self.seed as u32)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(idx.wrapping_mul(0x85EB_CA6B))
            ^ (contact_tick as u32);
        self.scheduled_strike = Some(ScheduledStrike {
            kind: StrikeKind::CloudToGround,
            tick: contact_tick,
            from_m,
            to_m,
            pocket_m,
            seed,
            index: idx,
            strength: s,
        });
        self.last_strike_tick = Some(contact_tick);
        let az = (to_m[1] - self.front_observer_xy_m[1])
            .atan2(to_m[0] - self.front_observer_xy_m[0])
            .rem_euclid(std::f32::consts::TAU);
        WeatherEvent::LightningFlash {
            tick: contact_tick,
            intensity: s,
            azimuth_rad: az,
        }
    }

    /// Triggers pure intra-cloud ("sheet") lightning illuminating Schneider's 3D cloud charge
    /// pocket at `pocket_m` (`[x_m, y_m, alt_m]`) without a ground-strike ribbon or ground impact
    /// (`Plan 0182` Phase 2 `### Notes`).
    pub fn trigger_sheet_lightning(
        &mut self,
        contact_tick: u64,
        pocket_m: [f32; 3],
        strength: f32,
    ) -> WeatherEvent {
        let s = if strength.is_finite() {
            strength.clamp(0.0, 2.0)
        } else {
            1.0
        };
        let idx = self.strike_counter;
        self.strike_counter = self.strike_counter.wrapping_add(1);
        let seed = (self.seed as u32)
            .wrapping_mul(0x9E37_79B9)
            .wrapping_add(idx.wrapping_mul(0x85EB_CA6B))
            ^ 0x517C_C1B7;
        self.scheduled_strike = Some(ScheduledStrike {
            kind: StrikeKind::Sheet,
            tick: contact_tick,
            from_m: pocket_m,
            to_m: pocket_m,
            pocket_m,
            seed,
            index: idx,
            strength: s,
        });
        self.last_strike_tick = Some(contact_tick);
        let az = (pocket_m[1] - self.front_observer_xy_m[1])
            .atan2(pocket_m[0] - self.front_observer_xy_m[0])
            .rem_euclid(std::f32::consts::TAU);
        WeatherEvent::LightningFlash {
            tick: contact_tick,
            intensity: s,
            azimuth_rad: az,
        }
    }

    /// Resolves the live 5-stage 3D lightning or intra-cloud sheet strike at `self.tick()`.
    pub(crate) fn active_discharge(&self) -> Option<ActiveStrike> {
        let hz = self.tick_hz.max(1) as f32;
        // 1. Consumer-placed DirectedStrikes take highest priority (newest live wins).
        for (i, ds) in self.directed_strikes.iter().enumerate().rev() {
            let age_s = (self.tick as i64 - ds.tick as i64) as f32 / hz;
            let stage = stroke_at(age_s, ds.strength, i as u32, StrikeKind::Directed);
            if stage.is_live() {
                return Some(ActiveStrike {
                    kind: StrikeKind::Directed,
                    from_m: ds.from_m,
                    to_m: ds.to_m,
                    pocket_m: ds.from_m,
                    seed: ds.seed,
                    index: i as u32,
                    forks: ds.forks,
                    stage,
                });
            }
        }
        // 2. Explicit bolt/sheet strike or seeded storm strike.
        if let Some(sc) = self.scheduled_strike {
            let age_s = (self.tick as i64 - sc.tick as i64) as f32 / hz;
            let stage = stroke_at(age_s, sc.strength, sc.index, sc.kind);
            if stage.is_live() {
                return Some(ActiveStrike {
                    kind: sc.kind,
                    from_m: sc.from_m,
                    to_m: sc.to_m,
                    pocket_m: sc.pocket_m,
                    seed: sc.seed,
                    index: sc.index,
                    forks: 5,
                    stage,
                });
            }
        }
        // 3. Scheduled StormFront strike.
        if let Some(s) = self.storm_sample()
            && let Some(idx) = s.strike_index
            && s.strike_strength > 0.0
        {
            let stage = stroke_at(
                s.strike_age_s,
                s.strike_strength,
                u32::from(idx),
                StrikeKind::CloudToGround,
            );
            if stage.is_live() {
                let from_m = [
                    s.strike_cloud_xy_m[0],
                    s.strike_cloud_xy_m[1],
                    s.strike_pos_m[2],
                ];
                let to_m = [s.strike_pos_m[0], s.strike_pos_m[1], 0.0];
                let pocket_m = [
                    s.strike_cloud_xy_m[0],
                    s.strike_cloud_xy_m[1],
                    s.strike_pos_m[2].max(1650.0),
                ];
                return Some(ActiveStrike {
                    kind: StrikeKind::CloudToGround,
                    from_m,
                    to_m,
                    pocket_m,
                    seed: s.strike_seed,
                    index: u32::from(idx),
                    forks: 5,
                    stage,
                });
            }
        }
        None
    }

    /// Attaches or clears a moving Z-up [`StormFront`] (`ADR-0134`). Immediately syncs the
    /// front's instantaneous state at the current tick and observer position so single-frame
    /// snapshots match [`StormFront::sample`].
    pub fn set_storm_front(&mut self, front: Option<StormFront>) {
        self.storm_front = front.map(StormFront::sanitize);
        if let Some(s) = self.storm_sample() {
            let st = WeatherState {
                rain: s.rain,
                snow: 0.0,
                wind_m_s: s.wind_m_s,
                cloud_coverage: s.cloud_coverage,
                haze: s.haze,
                lightning_per_minute: 0.0,
            }
            .sanitize();
            self.target = st;
            self.state = st;
        }
    }

    /// Active moving [`StormFront`], if any.
    pub fn storm_front(&self) -> Option<StormFront> {
        self.storm_front
    }

    /// Sets the horizontal Z-up observer position `(x_m, y_m)` sampled against
    /// [`Weather::storm_front`].
    pub fn set_front_observer_xy_m(&mut self, xy_m: [f32; 2]) {
        self.front_observer_xy_m = [
            if xy_m[0].is_finite() { xy_m[0] } else { 0.0 },
            if xy_m[1].is_finite() { xy_m[1] } else { 0.0 },
        ];
    }

    /// Current horizontal Z-up observer position `(x_m, y_m)` sampled by [`Weather::storm_front`].
    pub fn front_observer_xy_m(&self) -> [f32; 2] {
        self.front_observer_xy_m
    }

    /// Evaluates the active [`StormFront`] at `(self.tick(), self.front_observer_xy_m())`.
    pub fn storm_sample(&self) -> Option<StormSample> {
        self.storm_front.map(|f| {
            f.sample_at_hz(
                self.tick,
                self.tick_hz,
                self.front_observer_xy_m[0],
                self.front_observer_xy_m[1],
            )
        })
    }

    /// Sets an explicit antisolar primary rainbow intensity floor in `[0, 1]` (combined via
    /// `max` with any active [`StormFront`]'s receding-shower rainbow weight).
    pub fn set_rainbow(&mut self, weight: f32) {
        self.rainbow_override = if weight.is_finite() {
            weight.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Effective antisolar primary rainbow weight in `[0, 1]`.
    pub fn rainbow(&self) -> f32 {
        let front_bow = self.storm_sample().map_or(0.0, |s| s.rainbow);
        self.rainbow_override.max(front_bow)
    }

    /// Sets the integer simulation tick directly (for deterministic front seeking/replay).
    pub fn set_tick(&mut self, tick: u64) {
        self.tick = tick;
        if let Some(s) = self.storm_sample() {
            let st = WeatherState {
                rain: s.rain,
                snow: 0.0,
                wind_m_s: s.wind_m_s,
                cloud_coverage: s.cloud_coverage,
                haze: s.haze,
                lightning_per_minute: 0.0,
            }
            .sanitize();
            self.target = st;
            self.state = st;
        }
    }

    /// Sets the target meteorological state that [`Weather::step`] smoothly approaches.
    pub fn set_target(&mut self, target: WeatherState) {
        self.target = target.sanitize();
    }

    /// Immediately sets both `target` and instantaneous `state` without ramp lag.
    pub fn set_state_immediate(&mut self, state: WeatherState) {
        let clean = state.sanitize();
        self.target = clean;
        self.state = clean;
    }

    /// Directly sets the multi-rate surface moisture reservoirs (clamped to `[0, 1]`).
    pub fn set_moisture(&mut self, moisture: SurfaceMoisture) {
        self.moisture = moisture.sanitize();
    }

    /// Sets the autonomous weather cycle configuration.
    pub fn set_cycle(&mut self, cycle: WeatherCycle) {
        self.cycle = cycle;
    }

    /// Active autonomous weather cycle configuration.
    pub fn cycle(&self) -> WeatherCycle {
        self.cycle
    }

    /// Instantaneous meteorological state.
    pub fn state(&self) -> WeatherState {
        self.state
    }

    /// Current target meteorological state.
    pub fn target(&self) -> WeatherState {
        self.target
    }

    /// Current multi-rate surface moisture and aerosol washout reservoirs.
    pub fn moisture(&self) -> SurfaceMoisture {
        self.moisture
    }

    /// Deterministic seed.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Current integer simulation tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Simulation tick rate in Hz.
    pub fn tick_hz(&self) -> u32 {
        self.tick_hz
    }

    /// Clock-free simulation time in seconds (`tick / tick_hz`).
    pub fn time_s(&self) -> f32 {
        (self.tick as f64 / f64::from(self.tick_hz)) as f32
    }

    /// Integrated horizontal wind advection offset in metres (wrapped to `[0, 4096)`).
    pub fn wind_advect_m(&self) -> [f32; 2] {
        self.wind_advect_m
    }

    /// Current decaying lightning flash intensity multiplier (`0.0` when idle).
    pub fn flash_intensity(&self) -> f32 {
        self.flash_intensity
    }

    /// Current cool blue-white sky flash radiance added post-meter in `composite.wgsl`.
    pub fn flash_radiance(&self) -> [f32; 3] {
        if self.flash_intensity <= 0.0 {
            return [0.0; 3];
        }
        const FLASH_SCALE: f32 = 3.5;
        let s = self.flash_intensity * FLASH_SCALE;
        [0.82 * s, 0.90 * s, 1.0 * s]
    }

    /// Forces a sky lightning flash of `intensity` (clamped to `[0, 4]`) on the current tick.
    pub fn trigger_flash(&mut self, intensity: f32) -> WeatherEvent {
        let inten = if intensity.is_finite() {
            intensity.clamp(0.0, 4.0)
        } else {
            1.0
        };
        self.flash_intensity = self.flash_intensity.max(inten);
        self.last_strike_tick = Some(self.tick);
        let h = splitmix64(self.seed ^ self.tick.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let azimuth_rad = hash_unit_f32(h) * std::f32::consts::TAU;
        WeatherEvent::LightningFlash {
            tick: self.tick,
            intensity: inten,
            azimuth_rad,
        }
    }

    /// Effective background `sky_aerial` haze multiplier after rain `aerosol_washout` wet
    /// deposition (matches `weather_effective_sky_haze` in `weather.wgsl`).
    pub fn effective_sky_haze(&self, base_sky_haze: f32) -> f32 {
        effective_sky_haze_for(base_sky_haze, self.moisture.aerosol_washout)
    }

    /// True when no precipitation, haze, surface cover, aerosol washout, flash, storm front,
    /// active 3D discharge or rainbow is active.
    pub fn is_clear(&self) -> bool {
        let front_active = self
            .storm_sample()
            .is_some_and(|s| s.weight > 0.0 || s.front > 0.0 || s.rainbow > 0.0);
        self.state.is_clear()
            && self.moisture.is_dry()
            && self.moisture.aerosol_washout <= 0.0
            && self.flash_intensity <= 0.0
            && self.rainbow_override <= 0.0
            && !front_active
            && self.active_discharge().is_none()
    }

    /// Advances the weather simulation by `ticks` integer ticks, returning any emitted
    /// [`WeatherEvent`]s in tick order. Partition-invariant: `36_000 x 1` and `360 x 100`
    /// produce bit-identical state, moisture and strike lists.
    pub fn step(&mut self, ticks: u64) -> Vec<WeatherEvent> {
        let mut events = Vec::new();
        let dt = 1.0 / (self.tick_hz as f32);
        let refractory_ticks = u64::from(self.tick_hz) * 3 / 2;
        let state_alpha = 1.0 - (-dt / TAU_STATE_BLEND_S).exp();
        let flash_decay = (-dt / TAU_FLASH_DECAY_S).exp();

        for _ in 0..ticks {
            self.tick = self.tick.wrapping_add(1);
            if let Some(front) = self.storm_front {
                let s = front.sample_at_hz(
                    self.tick,
                    self.tick_hz,
                    self.front_observer_xy_m[0],
                    self.front_observer_xy_m[1],
                );
                let front_state = WeatherState {
                    rain: s.rain,
                    snow: 0.0,
                    wind_m_s: s.wind_m_s,
                    cloud_coverage: s.cloud_coverage,
                    haze: s.haze,
                    lightning_per_minute: 0.0,
                }
                .sanitize();
                self.target = front_state;
                self.state = front_state;
            } else {
                if self.cycle.enabled {
                    self.target = self.cycle.state_at(self.seed, self.tick);
                }
                // Smooth instantaneous weather state toward target.
                self.state.rain = lerp_f32(self.state.rain, self.target.rain, state_alpha);
                self.state.snow = lerp_f32(self.state.snow, self.target.snow, state_alpha);
                self.state.wind_m_s[0] =
                    lerp_f32(self.state.wind_m_s[0], self.target.wind_m_s[0], state_alpha);
                self.state.wind_m_s[1] =
                    lerp_f32(self.state.wind_m_s[1], self.target.wind_m_s[1], state_alpha);
                self.state.cloud_coverage = lerp_f32(
                    self.state.cloud_coverage,
                    self.target.cloud_coverage,
                    state_alpha,
                );
                self.state.haze = lerp_f32(self.state.haze, self.target.haze, state_alpha);
                self.state.lightning_per_minute = lerp_f32(
                    self.state.lightning_per_minute,
                    self.target.lightning_per_minute,
                    state_alpha,
                );
            }
            // Snap tiny decaying tails cleanly to 0 when target is 0.
            if self.target.rain == 0.0 && self.state.rain < 1e-5 {
                self.state.rain = 0.0;
            }
            if self.target.snow == 0.0 && self.state.snow < 1e-5 {
                self.state.snow = 0.0;
            }
            if self.target.haze == 0.0 && self.state.haze < 1e-5 {
                self.state.haze = 0.0;
            }
            if self.target.lightning_per_minute == 0.0 && self.state.lightning_per_minute < 1e-5 {
                self.state.lightning_per_minute = 0.0;
            }

            // Integrate wind advection modulo 4096 m for smooth stateless precipitation drift.
            self.wind_advect_m[0] =
                (self.wind_advect_m[0] + self.state.wind_m_s[0] * dt).rem_euclid(4096.0);
            self.wind_advect_m[1] =
                (self.wind_advect_m[1] + self.state.wind_m_s[1] * dt).rem_euclid(4096.0);

            // Multi-rate asymmetric surface reservoirs (weather-and-storm-systems.md §2).
            let r = self.state.rain;
            let sn = self.state.snow;
            let insolation = (1.28 - 0.82 * self.state.cloud_coverage).max(0.2);

            let wet_tau = if r > self.moisture.wetness {
                TAU_WET_ROCK_S
            } else {
                TAU_DRY_ROCK_S / insolation
            };
            self.moisture.wetness = approach(self.moisture.wetness, r, dt, wet_tau);

            let leaf_tau = if r > self.moisture.leaf_water {
                TAU_WET_LEAF_S
            } else {
                TAU_DRY_LEAF_S / insolation
            };
            self.moisture.leaf_water = approach(self.moisture.leaf_water, r, dt, leaf_tau);

            let puddle_target = if r > 0.1 {
                ((r - 0.1) / 0.9).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let puddle_tau = if puddle_target > self.moisture.puddles {
                TAU_FILL_PUDDLE_S
            } else {
                TAU_DRAIN_PUDDLE_S / insolation
            };
            self.moisture.puddles = approach(self.moisture.puddles, puddle_target, dt, puddle_tau);

            let snow_accumulating = sn > 0.0 && r <= 0.15;
            let snow_target = if snow_accumulating { sn } else { 0.0 };
            let snow_tau = if snow_accumulating && snow_target > self.moisture.snow_cover {
                TAU_SNOW_ACC_S
            } else {
                TAU_SNOW_MELT_S / (insolation + 2.7 * r)
            };
            self.moisture.snow_cover =
                approach(self.moisture.snow_cover, snow_target, dt, snow_tau);

            let wash_tau = if r > self.moisture.aerosol_washout {
                TAU_WASHOUT_S
            } else {
                TAU_RECOVER_S
            };
            self.moisture.aerosol_washout =
                approach(self.moisture.aerosol_washout, r, dt, wash_tau);

            self.step_lightning_tick(refractory_ticks, flash_decay, &mut events);
        }
        events
    }

    fn step_lightning_tick(
        &mut self,
        refractory_ticks: u64,
        flash_decay: f32,
        events: &mut Vec<WeatherEvent>,
    ) {
        // Lightning flash decay and seeded SplitMix64 5-stage 3D bolt / sheet draw.
        self.flash_intensity *= flash_decay;
        if self.flash_intensity < 1e-4 {
            self.flash_intensity = 0.0;
        }
        if let Some(sc) = self.scheduled_strike {
            let age_s = (self.tick as i64 - sc.tick as i64) as f32 / (self.tick_hz.max(1) as f32);
            if age_s >= AFTERGLOW_END_S {
                self.scheduled_strike = None;
            }
        }
        if self.state.lightning_per_minute <= 0.0 {
            return;
        }
        let cooled = self
            .last_strike_tick
            .is_none_or(|prev| self.tick.saturating_sub(prev) >= refractory_ticks);
        if !cooled {
            return;
        }
        let p_tick =
            (self.state.lightning_per_minute / (60.0 * self.tick_hz as f32)).clamp(0.0, 1.0);
        let h = splitmix64(self.seed ^ self.tick.wrapping_mul(0xD1B5_4A32_D192_ED03));
        if hash_unit_f32(h) >= p_tick {
            return;
        }
        let h2 = splitmix64(h);
        let h3 = splitmix64(h2);
        let intensity = 0.6 + 0.8 * hash_unit_f32(h2);
        let azimuth_rad =
            (((h2 >> 16) & 0xFF_FFFF) as f32) * (std::f32::consts::TAU / 16_777_216.0);
        let dist_m = 220.0 + 620.0 * hash_unit_f32(h3);
        let obs = self.front_observer_xy_m;
        let tx = obs[0] + dist_m * azimuth_rad.cos();
        let ty = obs[1] + dist_m * azimuth_rad.sin();
        let lean_a = hash_unit_f32(h3 >> 12) * std::f32::consts::TAU;
        let lean_r = 45.0 + 110.0 * hash_unit_f32(h3 >> 24);
        let cx = tx + lean_r * lean_a.cos();
        let cy = ty + lean_r * lean_a.sin();
        let cloud_top_m = 420.0 + 180.0 * hash_unit_f32(h >> 12);
        let pocket_alt_m = 1850.0 + 450.0 * hash_unit_f32(h2 >> 8);
        // Alternate ~65 % 3D forked ground bolts and ~35 % pure intra-cloud sheet lightning so
        // distant/night storm towers pulse organically between bolts.
        let is_sheet = (h3 & 7) < 3;
        let lead_ticks = (f64::from(LEADER_TIME_S) * f64::from(self.tick_hz)).round() as u64;
        let contact_tick = self.tick.saturating_add(lead_ticks);
        let idx = self.strike_counter;
        self.strike_counter = self.strike_counter.wrapping_add(1);
        self.scheduled_strike = Some(ScheduledStrike {
            kind: if is_sheet {
                StrikeKind::Sheet
            } else {
                StrikeKind::CloudToGround
            },
            tick: contact_tick,
            from_m: [cx, cy, cloud_top_m],
            to_m: [tx, ty, 0.0],
            pocket_m: [cx, cy, pocket_alt_m],
            seed: (h2 as u32) ^ 0xA5A5_5A5A,
            index: idx,
            strength: intensity,
        });
        self.last_strike_tick = Some(self.tick);
        events.push(WeatherEvent::LightningFlash {
            tick: self.tick,
            intensity,
            azimuth_rad,
        });
    }
}

/// Pure wet-deposition scrub of background atmospheric Mie haze (`sky.haze`), matching
/// `weather_effective_sky_haze` in `weather.wgsl`.
pub(crate) fn effective_sky_haze_for(base_sky_haze: f32, aerosol_washout: f32) -> f32 {
    let w = aerosol_washout.clamp(0.0, 1.0);
    if w <= 0.0 {
        return base_sky_haze;
    }
    let scrub = 1.0 - AEROSOL_SCRUB_FRACTION * w;
    (base_sky_haze * scrub).max(0.35)
}

/// GPU uniform block bound at `@group(0) @binding(26)` by all frame passes (`1008 B`,
/// `Pod`, `Zeroable`; `ADR-0031`, `ADR-0134`, `+0` `world_layout` slots).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WeatherUniform {
    /// `[flags, quality (0..3), seed_lo, tick_lo]`.
    pub(crate) info: [u32; 4],
    /// `[rain, snow, cloud_coverage, haze]`.
    pub(crate) precip: [f32; 4],
    /// `[wetness, leaf_water, puddles, snow_cover]`.
    pub(crate) moisture: [f32; 4],
    /// `[wind_x_m_s, wind_y_m_s, aerosol_washout, time_s]`.
    pub(crate) wind_wash: [f32; 4],
    /// `[flash_r, flash_g, flash_b, flash_prev_luma]`.
    pub(crate) flash: [f32; 4],
    /// `[fall_origin_x_m, fall_origin_y_m, cell_m (0.2), map_res (1024.0)]`.
    pub(crate) fall_origin: [f32; 4],
    /// `[slant_x, slant_y, ceiling_z_m, inv_span_m]`.
    pub(crate) fall_slant: [f32; 4],
    /// `[particle_scale, flash_now_luma, wind_advect_x_m, wind_advect_y_m]`.
    pub(crate) precip_params: [f32; 4],
    /// `[axis_x, axis_y, origin_x_m, origin_y_m]` (`ADR-0134` Z-up storm front).
    pub(crate) storm_axis: [f32; 4],
    /// `[phase, weight, twist, scale]` (`ADR-0134` Z-up storm front).
    pub(crate) storm_timing: [f32; 4],
    /// `[curtain_weight, bow_weight, gust, cloud_travel_m]` (`ADR-0134`).
    pub(crate) curtain_bow: [f32; 4],
    /// `[return_stroke, impact, afterglow, age_s]` (`ADR-0134` 5-stage discharge).
    pub(crate) discharge: [f32; 4],
    /// `[impact_x_m, impact_y_m, impact_z_m, charge]` (`ADR-0134` contact + pocket excitation).
    pub(crate) impact_pos: [f32; 4],
    /// `[pocket_x_m, pocket_y_m, pocket_alt_m, pocket_scale]` (`ADR-0134` Schneider pocket).
    pub(crate) pocket_pos: [f32; 4],
    /// `[zone_count, 0, 0, 0]` (`ADR-0134` subterranean weather zones).
    pub(crate) zone_info: [u32; 4],
    /// Up to `MAX_WEATHER_ZONES = 16` bounded subterranean micro-climate volumes (`768 B`).
    pub(crate) zones: [WeatherZoneGpu; MAX_WEATHER_ZONES],
}

const _: () = assert!(size_of::<WeatherUniform>() == 1008);
const _: () = assert!(size_of::<WeatherUniform>() <= 1024);
const _: () = assert!(size_of::<WeatherUniform>().is_multiple_of(16));
const _: () = assert!(align_of::<WeatherUniform>() == 4);

#[cfg(test)]
mod tests {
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
}
