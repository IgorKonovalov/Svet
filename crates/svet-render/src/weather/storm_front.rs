//! Renderer-free Z-up moving storm fronts (`ADR-0134`, `Plan 0182` Phase 1).
//!
//! Evaluates a world-space squall front in closed form over horizontal `(x_m, y_m)` metres
//! (Z-up, altitude `+z`). Regional `front` cloud/curtain presence separates from undulating
//! local `rain` cells so distant rain curtains hang over valleys before drops arrive locally,
//! a leading outflow `gust` wave bends vegetation ahead of rain, and global cloud `travel`
//! integrates smoothstep ramps analytically so step subdivision never drifts.

use std::f32::consts::TAU;

use super::DEFAULT_TICK_HZ;

/// Default horizontal front span in metres (`3.3 km`).
const DEFAULT_SPAN_M: f32 = 3300.0;
/// Default full passage duration in simulation ticks (`30 s` at `60 Hz`).
const DEFAULT_DURATION_TICKS: u64 = 1_800;
/// Leader anticipation window before ground contact in seconds (`116 ms`, `ADR-0134`).
const LEADER_TIME_S: f32 = 0.116;
/// Active afterglow tail after ground contact in seconds (`2.4 s`, `ADR-0134`).
const STRIKE_TAIL_S: f32 = 2.4;

/// Smoothstep ramp on `[a, b]` evaluated in `f64` for drift-free kinematics.
fn smoothstep_f64(a: f64, b: f64, t: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Smoothstep band rising on `[a, b]` and falling on `[c, d]`.
fn band_f64(a: f64, b: f64, c: f64, d: f64, t: f64) -> f64 {
    (smoothstep_f64(a, b, t) - smoothstep_f64(c, d, t)).clamp(0.0, 1.0)
}

/// Closed-form integral of `smoothstep(a, b, x)` from `0` to `t`, keeping cloud advection
/// independent of observer motion, gusts, and tick subdivision.
fn area_f64(a: f64, b: f64, t: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    (b - a) * u * u * u * (1.0 - 0.5 * u) + (t - b).max(0.0)
}

/// Moving world-space storm front evaluated in closed form in Z-up horizontal metres
/// (`ADR-0134`, `Plan 0182`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StormFront {
    /// Horizontal world-metre origin `(x_m, y_m)` where the front crosses at `phase ~ 9..22`.
    pub origin_xy_m: [f32; 2],
    /// Downwind travel bearing in radians in Z-up `(x, y)` (`0` = `+X`, `PI/2` = `+Y`).
    pub bearing_rad: f32,
    /// Horizontal front span in metres (clamped to `>= 30.0`, default `3300.0`).
    pub span_m: f32,
    /// Full storm passage duration in simulation ticks (clamped to `>= 60`, default `1800`).
    pub duration_ticks: u64,
    /// Deterministic seed controlling cross-front undulation twist and strike placement.
    pub seed: u64,
}

impl Default for StormFront {
    fn default() -> Self {
        Self {
            origin_xy_m: [0.0, 0.0],
            bearing_rad: 0.65,
            span_m: DEFAULT_SPAN_M,
            duration_ticks: DEFAULT_DURATION_TICKS,
            seed: 1,
        }
    }
}

/// Instantaneous meteorological and spatial front fields sampled by [`StormFront::sample`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StormSample {
    /// Regional storm-front / distant rain-curtain presence in `[0, 1]`.
    pub front: f32,
    /// Local precipitation rate at `(x_m, y_m)` in `[0, 1]`.
    pub rain: f32,
    /// Pre-rain outflow and squall wind-gust intensity in `[0, 1]`.
    pub gust: f32,
    /// Instantaneous Z-up horizontal wind velocity `(x, y)` in `m/s`.
    pub wind_m_s: [f32; 2],
    /// Instantaneous storm-front lightning discharge envelope in `[0, 1]`.
    pub strike: f32,
    /// Regional storm cloud coverage in `[0, 1]`.
    pub cloud_coverage: f32,
    /// Local Koschmieder humidity haze in `[0, 1]`.
    pub haze: f32,
    /// Regional electrical storm intensity in `[0, 1]`.
    pub storm: f32,
    /// Receding-shower antisolar rainbow weight in `[0, 1]`.
    pub rainbow: f32,
    /// Analytically integrated global cloud advection travel distance in metres.
    pub cloud_travel_m: f32,
    /// Front phase in `[0, 30]`.
    pub phase: f32,
    /// Undulating local phase at `(x_m, y_m)`.
    pub local_phase: f32,
    /// Overall front envelope weight in `[0, 1]`.
    pub weight: f32,
    /// Downwind unit axis `(cos(bearing), sin(bearing))` in Z-up `(x, y)`.
    pub axis_xy: [f32; 2],
    /// Sanitized front origin `(x_m, y_m)`.
    pub origin_xy_m: [f32; 2],
    /// Deterministic cross-front undulation twist angle in `[0, 2*PI)`.
    pub twist: f32,
    /// Phase-per-metre scale (`30.0 / span_m`).
    pub scale: f32,
    /// Active scheduled strike contact position `[x_m, y_m, z_cloud_m]` when a front strike is live.
    pub strike_pos_m: [f32; 3],
    /// Active scheduled strike upper charge-pocket `[x_m, y_m]` in metres.
    pub strike_cloud_xy_m: [f32; 2],
    /// Seconds elapsed since strike contact (`< 0` during leader, `>= 2.4` when idle).
    pub strike_age_s: f32,
    /// Scheduled strike peak strength (`0.0` when idle).
    pub strike_strength: f32,
    /// Scheduled strike index within the front (`None` when idle).
    pub strike_index: Option<u8>,
    /// Deterministic strike seed derived from `(front.seed, strike_index)`.
    pub strike_seed: u32,
}

impl StormFront {
    /// Clamps non-finite or out-of-range fields so kinematics never produce `NaN` or `Inf`.
    pub(crate) fn sanitize(self) -> Self {
        let fin = |x: f32, fallback: f32| if x.is_finite() { x } else { fallback };
        Self {
            origin_xy_m: [fin(self.origin_xy_m[0], 0.0), fin(self.origin_xy_m[1], 0.0)],
            bearing_rad: fin(self.bearing_rad, 0.65).rem_euclid(TAU),
            span_m: fin(self.span_m, DEFAULT_SPAN_M).max(30.0),
            duration_ticks: self.duration_ticks.max(60),
            seed: self.seed,
        }
    }

    /// Evaluates the moving storm front in Z-up `(x_m, y_m)` metres at `tick` (at the default
    /// `60 Hz` simulation tick rate).
    pub fn sample(&self, tick: u64, x_m: f32, y_m: f32) -> StormSample {
        self.sample_at_hz(tick, DEFAULT_TICK_HZ, x_m, y_m)
    }

    /// Evaluates the moving storm front in Z-up `(x_m, y_m)` metres at `tick` and `tick_hz`.
    pub fn sample_at_hz(&self, tick: u64, tick_hz: u32, x_m: f32, y_m: f32) -> StormSample {
        let f = self.sanitize();
        let hz = f64::from(tick_hz.max(1));
        let duration_ticks = f.duration_ticks as f64;
        let duration_s = duration_ticks / hz;
        let progress = ((tick as f64) / duration_ticks).clamp(0.0, 1.0);
        let phase = 30.0 * progress;
        let elapsed_s = progress * duration_s;

        let bearing = f64::from(f.bearing_rad);
        let axis_x = bearing.cos();
        let axis_y = bearing.sin();
        // Perpendicular cross-front unit vector (90 deg CCW in Z-up XY).
        let cross_x = -axis_y;
        let cross_y = axis_x;
        let scale = 30.0 / f64::from(f.span_m);
        let twist_u32 = (f.seed as u32).wrapping_mul(0x9E37_79B9);
        let twist = (f64::from(twist_u32) / 4_294_967_296.0) * std::f64::consts::TAU;

        let x = if x_m.is_finite() { f64::from(x_m) } else { 0.0 };
        let y = if y_m.is_finite() { f64::from(y_m) } else { 0.0 };
        let dx = x - f64::from(f.origin_xy_m[0]);
        let dy = y - f64::from(f.origin_xy_m[1]);
        let along = (axis_x * dx + axis_y * dy) * scale;
        let cross = (cross_x * dx + cross_y * dy) * scale;
        let local = phase - along
            + 0.61 * (cross * 0.68 + twist).sin()
            + 0.24 * (cross * 2.08 - twist).sin();

        let weight = band_f64(0.0, 3.0, 26.0, 30.0, phase);
        let front = band_f64(1.0, 3.8, 24.0, 28.0, phase);
        let rain = front * band_f64(9.0, 11.8, 18.1, 22.4, local);
        let squall = band_f64(8.15, 10.7, 19.5, 23.4, local);
        let eddy =
            (local * 2.38 + cross * 1.41 + twist).sin() + 0.46 * (local * 4.8 - cross * 3.1).sin();
        // Pre-rain outflow gust peaks strictly ahead of rain arrival (`local ~ 5.3`), then hands
        // smoothly into the squall band so airflow never drops into a silent gap between stages.
        let pre_gust = band_f64(3.1, 5.0, 6.2, 9.1, local);
        let gust = weight * (0.82 * pre_gust + squall * (0.72 + 0.23 * eddy)).clamp(0.0, 1.0);
        let turn = 0.32 * gust * (local * 1.51 - cross * 2.2 + twist).sin();
        // Continuous ambient storm airflow persists across approach, inter-stage transition,
        // recession and wraparound (`>= 4.4 m/s`), swelling smoothly under gusts and squalls.
        let base_airflow = 10.8 + 1.0 * (phase * 0.42 + cross * 0.45 + twist).sin();
        let lull = band_f64(6.7, 7.5, 8.0, 8.9, local);
        let speed =
            (base_airflow + weight * (3.0 + 9.5 * squall + 14.0 * gust - 1.2 * lull)).max(9.8);
        let ct = turn.cos();
        let st = turn.sin();
        let wind_x = 0.45 * speed * (axis_x * ct - axis_y * st);
        let wind_y = 0.45 * speed * (axis_y * ct + axis_x * st);

        let cloud_band = band_f64(2.0, 9.75, 18.8, 24.3, phase);
        let cloud_coverage = (0.42 + 0.45 * cloud_band
            - 0.074 * band_f64(21.0, 24.0, 26.0, 30.0, phase))
        .clamp(0.0, 1.0);
        let storm = band_f64(4.0, 9.4, 18.0, 23.0, phase);
        let haze = (0.04
            + 0.14 * cloud_band
            + 0.45 * rain
            + 0.20 * band_f64(19.0, 22.0, 23.0, 27.0, local))
        .clamp(0.0, 1.0);
        // Antisolar primary bow strengthens as the shower recedes and sun breaks behind the viewer.
        let recede_bow = band_f64(17.0, 20.5, 25.0, 28.5, phase);
        let rainbow = (front * (0.20 * (1.0 - rain) + 0.80 * recede_bow)).clamp(0.0, 1.0);

        let cloud_travel_m = (7.0 * (area_f64(0.0, 3.0, phase) - area_f64(26.0, 30.0, phase))
            + 14.0 * (area_f64(4.0, 10.0, phase) - area_f64(19.0, 25.0, phase)))
            * (duration_s / 30.0);

        let st = sample_front_strike(
            f,
            elapsed_s,
            duration_s,
            twist,
            [axis_x, axis_y],
            [cross_x, cross_y],
        );

        StormSample {
            front: front as f32,
            rain: rain as f32,
            gust: gust as f32,
            wind_m_s: [wind_x as f32, wind_y as f32],
            strike: st.env,
            cloud_coverage: cloud_coverage as f32,
            haze: haze as f32,
            storm: storm as f32,
            rainbow: rainbow as f32,
            cloud_travel_m: cloud_travel_m as f32,
            phase: phase as f32,
            local_phase: local as f32,
            weight: weight as f32,
            axis_xy: [axis_x as f32, axis_y as f32],
            origin_xy_m: f.origin_xy_m,
            twist: twist as f32,
            scale: scale as f32,
            strike_pos_m: st.pos_m,
            strike_cloud_xy_m: st.cloud_xy_m,
            strike_age_s: st.age_s,
            strike_strength: st.strength,
            strike_index: st.index,
            strike_seed: st.seed,
        }
    }

    /// Horizontal Z-up vegetation shear fraction `(dx, dy)` at `(x_m, y_m)` driven by the
    /// pre-rain gust wave and squall curls (mirrors `weather_storm_bend` in `weather.wgsl`,
    /// ready for `ADR-0129` grass and crown wind).
    pub fn bend_xy(&self, tick: u64, x_m: f32, y_m: f32) -> [f32; 2] {
        let s = self.sample(tick, x_m, y_m);
        if s.weight <= 0.0 {
            return [0.0, 0.0];
        }
        let f = self.sanitize();
        let dx = x_m - f.origin_xy_m[0];
        let dy = y_m - f.origin_xy_m[1];
        let cross_axis = [-s.axis_xy[1], s.axis_xy[0]];
        let side = (cross_axis[0] * dx + cross_axis[1] * dy) * s.scale;
        let t = f64::from(s.local_phase);
        let twist = f64::from(s.twist);
        let side64 = f64::from(side);
        let pre_gust = band_f64(3.1, 5.0, 5.6, 7.45, t);
        let blast = band_f64(8.35, 10.7, 19.5, 23.0, t);
        let curl = (t * 2.38 + side64 * 1.41 + twist).sin() + 0.46 * (t * 4.8 - side64 * 3.1).sin();
        let shove = (0.125 * pre_gust + blast * (0.122 + 0.045 * curl)) * f64::from(s.weight);
        let sway = 0.37 * (t * 1.51 - side64 * 2.2 + twist).sin();
        let bx = shove * (f64::from(s.axis_xy[0]) + f64::from(cross_axis[0]) * sway);
        let by = shove * (f64::from(s.axis_xy[1]) + f64::from(cross_axis[1]) * sway);
        [bx as f32, by as f32]
    }
}

struct FrontStrikeSample {
    env: f32,
    pos_m: [f32; 3],
    cloud_xy_m: [f32; 2],
    age_s: f32,
    strength: f32,
    index: Option<u8>,
    seed: u32,
}

/// Evaluates the four seeded storm-core strikes across close/mid/far ranges and varied bearings.
fn sample_front_strike(
    f: StormFront,
    elapsed_s: f64,
    duration_s: f64,
    twist: f64,
    axis: [f64; 2],
    cross: [f64; 2],
) -> FrontStrikeSample {
    let strike_specs = [
        (
            8.85 + 0.31 * twist.sin(),
            -680.0_f64,
            740.0 + 130.0 * twist.cos(),
            410.0_f64,
            0.96_f32,
            -92.0_f64,
        ),
        (
            12.45 + 0.38 * twist.cos(),
            -185.0_f64,
            -210.0 + 68.0 * twist.sin(),
            345.0_f64,
            1.00_f32,
            135.0_f64,
        ),
        (
            16.35 + 0.42 * twist.sin(),
            -240.0_f64,
            515.0 + 82.0 * twist.cos(),
            375.0_f64,
            1.00_f32,
            190.0_f64,
        ),
        (
            20.15 + 0.35 * twist.cos(),
            490.0_f64,
            -860.0 + 125.0 * twist.sin(),
            430.0_f64,
            0.92_f32,
            -150.0_f64,
        ),
    ];
    let mut active_idx: Option<usize> = None;
    for (i, &(s_phase, _, _, _, _, _)) in strike_specs.iter().enumerate() {
        let t_s = s_phase * duration_s / 30.0;
        let age = elapsed_s - t_s;
        if age >= -f64::from(LEADER_TIME_S) && age < f64::from(STRIKE_TAIL_S) {
            active_idx = Some(i);
        }
    }
    let Some(i) = active_idx else {
        return FrontStrikeSample {
            env: 0.0,
            pos_m: [0.0; 3],
            cloud_xy_m: [0.0; 2],
            age_s: STRIKE_TAIL_S,
            strength: 0.0,
            index: None,
            seed: 0,
        };
    };
    let (s_phase, s_along, s_cross, s_h, s_strength, lean) = strike_specs[i];
    let t_s = s_phase * duration_s / 30.0;
    let age = (elapsed_s - t_s) as f32;
    let sx = f64::from(f.origin_xy_m[0]) + s_along * axis[0] + s_cross * cross[0];
    let sy = f64::from(f.origin_xy_m[1]) + s_along * axis[1] + s_cross * cross[1];
    let cx = sx + cross[0] * lean;
    let cy = sy + cross[1] * lean;
    let env = if age < 0.0 {
        let u = ((age + LEADER_TIME_S) / LEADER_TIME_S).clamp(0.0, 1.0);
        0.18 * u * u * s_strength
    } else {
        let main = (-age / 0.055).exp();
        let restrike = 0.65 * (-((age - 0.15).max(0.0)) / 0.050).exp() * f32::from(age >= 0.15);
        let tail = 0.35 * (-age / 0.47).exp();
        (main.max(restrike).max(tail) * s_strength).clamp(0.0, 1.0)
    };
    let seed_i = (f.seed as u32)
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add((i as u32 + 1).wrapping_mul(0x85EB_CA6B));
    FrontStrikeSample {
        env,
        pos_m: [sx as f32, sy as f32, s_h as f32],
        cloud_xy_m: [cx as f32, cy as f32],
        age_s: age,
        strength: s_strength,
        index: Some(i as u8),
        seed: seed_i,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_rain_gust_peaks_strictly_ahead_of_local_rain_at_origin() {
        let front = StormFront {
            origin_xy_m: [0.0, 0.0],
            bearing_rad: 0.0,
            span_m: 3300.0,
            duration_ticks: 1800,
            seed: 7,
        };
        let mut first_pre_gust_peak_tick = None;
        let mut pre_gust_max = 0.0f32;
        let mut first_rain_tick = None;
        for tick in 0..=front.duration_ticks {
            let s = front.sample(tick, 0.0, 0.0);
            if first_rain_tick.is_none() && s.rain > 1e-4 {
                first_rain_tick = Some(tick);
            }
            if first_rain_tick.is_none() && s.gust > pre_gust_max {
                pre_gust_max = s.gust;
                first_pre_gust_peak_tick = Some(tick);
            }
        }
        let gust_peak = first_pre_gust_peak_tick.expect("pre-rain gust must occur");
        let rain_start = first_rain_tick.expect("local rain must arrive at origin");
        assert!(
            pre_gust_max > 0.65,
            "pre-rain gust peak must be strong ahead of rain (got {pre_gust_max})"
        );
        assert!(
            gust_peak < rain_start,
            "pre-rain gust peak (tick {gust_peak}) must precede rain arrival (tick {rain_start})"
        );
        // Vegetation shear bends ahead of rain while rain is still 0.
        let bend = front.bend_xy(gust_peak, 0.0, 0.0);
        assert!(
            bend[0].hypot(bend[1]) > 0.05,
            "pre-rain gust wave must drive vegetation bend ahead of rain (got {bend:?})"
        );
        assert_eq!(front.sample(gust_peak, 0.0, 0.0).rain, 0.0);
    }

    #[test]
    fn integrated_cloud_travel_agrees_within_1e5_across_1_tick_vs_60_tick_steps() {
        let front = StormFront {
            origin_xy_m: [120.0, -80.0],
            bearing_rad: 1.1,
            span_m: 3300.0,
            duration_ticks: 1800,
            seed: 42,
        };
        let mut travel_1 = 0.0f64;
        let mut prev_1 = f64::from(front.sample(0, 0.0, 0.0).cloud_travel_m);
        for t in 1..=front.duration_ticks {
            let cur = f64::from(front.sample(t, 0.0, 0.0).cloud_travel_m);
            assert!(cur >= prev_1 - 1e-6, "cloud travel must be monotonic");
            travel_1 += cur - prev_1;
            prev_1 = cur;
        }
        let mut travel_60 = 0.0f64;
        let mut prev_60 = f64::from(front.sample(0, 0.0, 0.0).cloud_travel_m);
        for t in (60..=front.duration_ticks).step_by(60) {
            let cur = f64::from(front.sample(t, 0.0, 0.0).cloud_travel_m);
            travel_60 += cur - prev_60;
            prev_60 = cur;
        }
        let direct = f64::from(front.sample(front.duration_ticks, 0.0, 0.0).cloud_travel_m);
        assert!(direct > 100.0, "front must advect clouds (got {direct} m)");
        assert!(
            (travel_1 - travel_60).abs() < 1e-5,
            "1-tick vs 60-tick travel mismatch: {travel_1} vs {travel_60}"
        );
        assert!(
            (travel_1 - direct).abs() < 1e-5,
            "summed vs direct travel mismatch: {travel_1} vs {direct}"
        );
    }

    #[test]
    fn z_up_spatial_approach_places_rain_800m_upwind_while_origin_is_dry() {
        // Front moving along +X: upwind is -X.
        let front = StormFront {
            origin_xy_m: [0.0, 0.0],
            bearing_rad: 0.0,
            span_m: 3300.0,
            duration_ticks: 1800,
            seed: 3,
        };
        // phase = 6.5 (tick 390): origin is dry, 800 m upwind (-800, 0) has heavy rain.
        let tick = 390;
        let here = front.sample(tick, 0.0, 0.0);
        let upwind = front.sample(tick, -800.0, 0.0);
        assert!(
            here.front > 0.9,
            "regional front active (got {})",
            here.front
        );
        assert_eq!(here.rain, 0.0, "observer at origin must still be dry");
        assert!(
            upwind.rain > 0.9,
            "approaching shower 800 m upwind must be raining (got {})",
            upwind.rain
        );

        // Receding phase = 23.0 (tick 1380): origin dry again, 800 m downwind (+800, 0) raining.
        let rec_tick = 1380;
        let rec_here = front.sample(rec_tick, 0.0, 0.0);
        let downwind = front.sample(rec_tick, 800.0, 0.0);
        assert_eq!(rec_here.rain, 0.0);
        assert!(
            rec_here.rainbow > 0.7,
            "receding phase lifts rainbow weight"
        );
        assert!(
            downwind.rain > 0.9,
            "receding shower 800 m downwind still raining (got {})",
            downwind.rain
        );
    }

    #[test]
    fn bearing_rotates_front_cleanly_in_z_up_xy_plane() {
        // Front moving along +Y (bearing = PI/2): upwind is -Y.
        let front = StormFront {
            origin_xy_m: [10.0, 20.0],
            bearing_rad: std::f32::consts::FRAC_PI_2,
            span_m: 3300.0,
            duration_ticks: 1800,
            seed: 5,
        };
        let tick = 390;
        let here = front.sample(tick, 10.0, 20.0);
        let upwind_y = front.sample(tick, 10.0, 20.0 - 800.0);
        assert_eq!(here.rain, 0.0);
        assert!(upwind_y.rain > 0.9);
        assert!(
            here.wind_m_s[1] > here.wind_m_s[0].abs(),
            "wind should blow primarily along +Y (got {:?})",
            here.wind_m_s
        );
    }

    #[test]
    fn storm_front_wind_never_drops_into_silence_across_full_cycle() {
        let front = StormFront {
            origin_xy_m: [0.0, 0.0],
            bearing_rad: 2.65,
            span_m: 3300.0,
            duration_ticks: 3600,
            seed: 1,
        };
        let mut min_speed = f32::INFINITY;
        let mut max_speed = 0.0_f32;
        for tick in 0..=front.duration_ticks {
            let s = front.sample(tick, 0.0, 0.0);
            let spd = s.wind_m_s[0].hypot(s.wind_m_s[1]);
            min_speed = min_speed.min(spd);
            max_speed = max_speed.max(spd);
        }
        assert!(
            min_speed >= 4.3,
            "storm front wind must maintain continuous base airflow across all stages and wraparound (min={min_speed:.3} m/s)"
        );
        assert!(
            max_speed > min_speed * 2.0,
            "storm front wind must still swell dynamically during gusts/squalls (min={min_speed:.3}, max={max_speed:.3})"
        );
    }
}
