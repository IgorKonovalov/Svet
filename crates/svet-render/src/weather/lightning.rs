//! Five-stage seeded lightning discharge timeline (`ADR-0134`, `Plan 0182` Phase 2).
//!
//! Pure CPU timing math (zero `wgpu` types):
//! 1. `leader` (`t in [-0.116 s, 0)`): faint stepped downward channel growth (`t0..t1` arrival).
//! 2. `bolt` & `return_stroke` (`t >= 0`): 2-3 fast exponential flares (`tau ~ 42..64 ms`).
//! 3. `impact` (`tau ~ 68..108 ms`): local inverse-square contact glow at `to_m`.
//! 4. `afterglow` (`tau ~ 470 ms`, dying strictly to `0` at `t >= 2.4 s`): slower intra-cloud
//!    charge-pocket illumination.
//!
//! Also supports pure intra-cloud (**sheet**) lightning (`StrikeKind::Sheet`), firing Schneider's
//! analytic 3D cloud-pocket multi-scatter glow inside storm towers without a ground-strike ribbon.

/// Stepped leader anticipation window before contact (`116 ms`).
pub(crate) const LEADER_TIME_S: f32 = 0.116;
/// Strict cutoff after contact where every stage returns `0.0` (`2.4 s`).
pub(crate) const AFTERGLOW_END_S: f32 = 2.4;

/// Discharge morphology for an active lightning event (`ADR-0134`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StrikeKind {
    /// Cloud-to-ground forked 3D bolt with leader, return strokes, ground impact and pocket glow.
    CloudToGround,
    /// Pure intra-cloud ("sheet") discharge illuminating only the 3D storm-cloud charge pocket.
    Sheet,
    /// Point-to-point [`super::DirectedStrike`] (or megacave `WeatherZoneKind::Arcs` vault arc).
    Directed,
}

/// Instantaneous 5-stage discharge envelopes evaluated by [`stroke_at`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StrokeStage {
    /// Seconds since contact (`< 0` during leader, `>= 2.4` when idle).
    pub(crate) age_s: f32,
    /// Normalized stepped-leader growth progress in `[0, 1]`.
    pub(crate) leader: f32,
    /// Main bolt ribbon radiance envelope in `[0, 1]`.
    pub(crate) bolt: f32,
    /// Return-stroke multi-pulse flare envelope in `[0, 1]`.
    pub(crate) return_stroke: f32,
    /// Localized ground/target impact flash envelope in `[0, 1]`.
    pub(crate) impact: f32,
    /// Slower intra-cloud charge-pocket afterglow in `[0, 1]`.
    pub(crate) afterglow: f32,
    /// Combined cloud-pocket excitation (`return_stroke` + `afterglow` + `impact`) in `[0, 1]`.
    pub(crate) charge: f32,
}

impl StrokeStage {
    /// True when any discharge stage is non-zero.
    pub(crate) fn is_live(self) -> bool {
        self.leader > 0.0
            || self.bolt > 0.0
            || self.return_stroke > 0.0
            || self.impact > 0.0
            || self.afterglow > 0.0
            || self.charge > 0.0
    }
}

#[inline]
fn decay(t: f32, tau: f32) -> f32 {
    if t < 0.0 { 0.0 } else { (-t / tau).exp() }
}

/// Evaluates the 5-stage lightning discharge envelopes at `age_s` seconds relative to ground
/// contact (`age_s = 0`). Returns all zeros when `age_s < -0.116`, `age_s >= 2.4`, or
/// `strength <= 0`.
pub(crate) fn stroke_at(age_s: f32, strength: f32, index: u32, kind: StrikeKind) -> StrokeStage {
    if !age_s.is_finite()
        || !strength.is_finite()
        || strength <= 0.0
        || !(-LEADER_TIME_S..AFTERGLOW_END_S).contains(&age_s)
    {
        return StrokeStage {
            age_s: AFTERGLOW_END_S,
            ..StrokeStage::default()
        };
    }

    let s = strength.clamp(0.0, 2.0);
    let late = (index & 1) == 1;

    // Pure intra-cloud ("sheet") lightning pulses Schneider's 3D cloud-pocket glow without a
    // ground-strike ribbon or ground impact flash.
    if kind == StrikeKind::Sheet {
        if age_s < 0.0 {
            let lead = ((age_s + LEADER_TIME_S) / LEADER_TIME_S).clamp(0.0, 1.0);
            let pre = (0.14 * lead * lead * s).clamp(0.0, 1.0);
            return StrokeStage {
                age_s,
                leader: 0.0,
                bolt: 0.0,
                return_stroke: 0.0,
                impact: 0.0,
                afterglow: pre,
                charge: pre,
            };
        }
        let second = age_s - if late { 0.16 } else { 0.12 };
        let third = age_s - if late { 0.41 } else { 0.33 };
        let flare =
            decay(age_s, 0.068) * 1.15 + decay(second, 0.058) * 0.92 + decay(third, 0.085) * 0.65;
        let return_stroke = (flare * s).clamp(0.0, 1.0);
        let afterglow = (s
            * ((1.0 - (-age_s * 30.0).exp()) * 0.95 * decay(age_s, 0.52)
                + 0.25 * decay(second, 0.34)
                + 0.22 * decay(third, 0.44))
            .clamp(0.0, 1.0)
            * ((AFTERGLOW_END_S - age_s) * 1.8).clamp(0.0, 1.0))
        .clamp(0.0, 1.0);
        let charge = (0.72 * return_stroke + 0.80 * afterglow).clamp(0.0, 1.0);
        return StrokeStage {
            age_s,
            leader: 0.0,
            bolt: 0.0,
            return_stroke,
            impact: 0.0,
            afterglow,
            charge,
        };
    }

    let lead = ((age_s + LEADER_TIME_S) / LEADER_TIME_S).clamp(0.0, 1.0);
    let leader = lead * (0.91 + 0.09 * lead);
    if age_s < 0.0 {
        let bolt = (s * (0.04 + 0.14 * lead) * lead).clamp(0.0, 1.0);
        let charge = (s * 0.08 * lead * lead).clamp(0.0, 1.0);
        return StrokeStage {
            age_s,
            leader,
            bolt,
            return_stroke: 0.0,
            impact: 0.0,
            afterglow: 0.0,
            charge,
        };
    }

    let second = age_s - if late { 0.143 } else { 0.154 };
    let last = age_s - if late { 0.379 } else { 0.307 };
    let flare = decay(age_s, 0.052) * 1.41
        + decay(second, 0.042) * if late { 1.06 } else { 0.86 }
        + decay(last, 0.064) * if late { 0.73 } else { 0.32 };
    let tail = decay(age_s, 0.269) + 0.42 * decay(second, 0.19) + 0.53 * decay(last, 0.31);
    let return_stroke = (flare.clamp(0.0, 1.0) * s).clamp(0.0, 1.0);
    let bolt_cutoff = ((0.55 - age_s) * 5.0).clamp(0.0, 1.0);
    let bolt = (s * (flare + 0.117 * tail).clamp(0.0, 1.0) * bolt_cutoff).clamp(0.0, 1.0);
    // Impact decays sharply so by t = 0.6 s only the cloud's 3D charge pocket glows.
    let impact_cutoff = ((0.52 - age_s) * 6.0).clamp(0.0, 1.0);
    let impact = (s
        * (1.38 * decay(age_s, 0.081)
            + 0.84 * decay(second, 0.068)
            + if late { 0.67 } else { 0.29 } * decay(last, 0.108))
        .clamp(0.0, 1.0)
        * impact_cutoff)
        .clamp(0.0, 1.0);
    let afterglow = (s
        * ((1.0 - (-age_s * 39.0).exp()) * 0.82 * decay(age_s, 0.47)
            + 0.19 * decay(second, 0.31)
            + 0.17 * decay(last, 0.41))
        .clamp(0.0, 1.0)
        * ((AFTERGLOW_END_S - age_s) * 1.8).clamp(0.0, 1.0))
    .clamp(0.0, 1.0);
    let charge = (0.71 * return_stroke + 0.66 * afterglow + 0.12 * impact).clamp(0.0, 1.0);

    StrokeStage {
        age_s,
        leader: 1.0,
        bolt,
        return_stroke,
        impact,
        afterglow,
        charge,
    }
}

/// Active world-space lightning event resolved by [`crate::Weather`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveStrike {
    pub(crate) kind: StrikeKind,
    /// Start point of the 3D channel (cloud anchor or `DirectedStrike::from_m`), Z-up metres.
    pub(crate) from_m: [f32; 3],
    /// End / contact point (`to_m`), Z-up metres.
    pub(crate) to_m: [f32; 3],
    /// Cloud charge-pocket center `[x_m, y_m, alt_m]` (altitude above sea level in metres).
    pub(crate) pocket_m: [f32; 3],
    /// Deterministic channel geometry seed.
    pub(crate) seed: u32,
    /// Event sequence index (selects restrike spacing).
    pub(crate) index: u32,
    /// Number of primary forks (used by `StrikeKind::Directed`).
    pub(crate) forks: u8,
    /// Evaluated 5-stage discharge envelopes.
    pub(crate) stage: StrokeStage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_stage_discharge_progression_and_strict_zero_at_2_4s() {
        // Before leader window: strictly 0.
        let pre = stroke_at(-0.20, 1.0, 0, StrikeKind::CloudToGround);
        assert!(!pre.is_live());

        // Leader descent at t = -0.05 s: leader and faint bolt active, zero impact/return_stroke.
        let lead = stroke_at(-0.05, 1.0, 0, StrikeKind::CloudToGround);
        assert!(lead.leader > 0.3 && lead.leader < 0.8);
        assert!(lead.bolt > 0.0);
        assert_eq!(lead.impact, 0.0);
        assert_eq!(lead.return_stroke, 0.0);

        // Contact at t = 0.0 s: peak bolt, return stroke and impact.
        let hit = stroke_at(0.0, 1.0, 0, StrikeKind::CloudToGround);
        assert_eq!(hit.leader, 1.0);
        assert!(hit.bolt > 0.9);
        assert!(hit.return_stroke > 0.9);
        assert!(hit.impact > 0.9);
        assert!(hit.charge > 0.7);

        // Afterglow at t = 0.6 s: ribbon & ground impact gone, cloud pocket still glowing.
        let glow = stroke_at(0.6, 1.0, 0, StrikeKind::CloudToGround);
        assert_eq!(glow.bolt, 0.0);
        assert_eq!(glow.impact, 0.0);
        assert!(glow.afterglow > 0.2);
        assert!(glow.charge > 0.15);

        // At and past 2.4 s: strictly 0.
        for t in [2.4_f32, 2.5, 10.0] {
            let dead = stroke_at(t, 1.0, 0, StrikeKind::CloudToGround);
            assert!(!dead.is_live(), "stroke_at({t}) must be strictly 0");
            assert_eq!(dead.leader, 0.0);
            assert_eq!(dead.bolt, 0.0);
            assert_eq!(dead.return_stroke, 0.0);
            assert_eq!(dead.impact, 0.0);
            assert_eq!(dead.afterglow, 0.0);
            assert_eq!(dead.charge, 0.0);
        }
    }

    #[test]
    fn sheet_lightning_excites_cloud_pocket_without_ground_bolt_or_impact() {
        let s0 = stroke_at(0.05, 1.0, 1, StrikeKind::Sheet);
        assert_eq!(s0.bolt, 0.0);
        assert_eq!(s0.impact, 0.0);
        assert_eq!(s0.leader, 0.0);
        assert!(s0.charge > 0.5);
        assert!(s0.afterglow > 0.4);

        let s_end = stroke_at(2.4, 1.0, 1, StrikeKind::Sheet);
        assert!(!s_end.is_live());
    }
}
