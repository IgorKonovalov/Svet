//! Live cloud state and `Tab`/Inspector sliders (`ADR-0030`, `Plan 0187`).

use crate::hud::menu::Group;
use crate::hud::{HudRow, Modes};
use crate::toggles::{Needs, Number, Press, Toggle};
use svet_render::{CloudQuality, Clouds};

/// Per-session live cloud parameters held on [`Modes`] and stepped by the `Tab` menu and
/// Inspector `tree`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudModes {
    /// Whether `Frame::set_clouds` passes `Some(...)` while a sky is on.
    pub enabled: bool,
    /// Active cloud configuration handed to [`svet_render::Frame::set_clouds`].
    pub config: Clouds,
    /// Set once the user explicitly edits a cirrus slider; while `false`, dragging `cloud cover`
    /// (`config.coverage`) to `0.00` clears the profile's default upper cirrus too.
    pub cirrus_explicit: bool,
    /// Wind speed in `m/s` (paired with `wind_dir_deg` to form `config.wind_m_s`).
    pub wind_speed: f32,
    /// Horizontal wind direction in degrees (`0..360`, `+X` east, `+Y` north).
    pub wind_dir_deg: f32,
    /// Dedicated cloud advection clock in seconds, stepped on frame `dt` independent of
    /// `day cycle` (`Clock::running`) while unpaused (`Plan 0187 Phase 5`).
    pub elapsed_s: f64,
}

impl Default for CloudModes {
    fn default() -> Self {
        let mut m = Self {
            enabled: false,
            config: Clouds::default(),
            cirrus_explicit: false,
            wind_speed: 8.0,
            wind_dir_deg: 20.0,
            elapsed_s: 0.0,
        };
        m.sync_wind();
        m
    }
}

impl CloudModes {
    /// Recomputes `config.wind_m_s` from `wind_speed` and `wind_dir_deg`.
    pub fn sync_wind(&mut self) {
        let rad = self.wind_dir_deg.to_radians();
        self.config.wind_m_s = [self.wind_speed * rad.cos(), self.wind_speed * rad.sin()];
    }

    /// Advances the cloud advection clock by `dt_s` seconds independent of `day cycle`.
    pub fn advance(&mut self, dt_s: f32) {
        if dt_s.is_finite() && dt_s > 0.0 {
            self.elapsed_s += f64::from(dt_s);
        }
    }

    /// Effective cirrus coverage sent to the renderer: tracks `config.cirrus_coverage` directly
    /// once edited, and smoothly zeroes default upper cirrus when `cloud cover` reaches `0.00`.
    pub fn effective_cirrus_coverage(&self) -> f32 {
        if self.cirrus_explicit {
            return self.config.cirrus_coverage;
        }
        let t = (self.config.coverage / 0.05).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        self.config.cirrus_coverage * s
    }

    /// Cloud input for the current frame at simulation clock `time_s`, or `None` when disabled.
    pub fn clouds_at(&self, sky_on: bool, quality: CloudQuality, time_s: f32) -> Option<Clouds> {
        if !sky_on || !self.enabled || quality == CloudQuality::Off {
            return None;
        }
        Some(Clouds {
            cirrus_coverage: self.effective_cirrus_coverage(),
            time_s,
            ..self.config
        })
    }
}

fn ensure_enabled(m: &mut Modes) {
    m.cloud_modes.enabled = true;
    if m.clouds == CloudQuality::Off {
        m.clouds = CloudQuality::Medium;
    }
}

fn step_coverage(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let next =
        (((m.cloud_modes.config.coverage + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    m.cloud_modes.config.coverage = next;
}

fn step_density(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let next = (((m.cloud_modes.config.density + 0.005 * d as f32) * 200.0).round() / 200.0)
        .clamp(0.005, 0.120);
    m.cloud_modes.config.density = next;
}

fn step_base_m(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let next = ((m.cloud_modes.config.base_m + 100.0 * d as f32).round()).clamp(100.0, 4000.0);
    m.cloud_modes.config.base_m = next;
}

fn step_thickness_m(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let next = ((m.cloud_modes.config.thickness_m + 100.0 * d as f32).round()).clamp(500.0, 5000.0);
    m.cloud_modes.config.thickness_m = next;
}

fn step_wind_speed(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    m.cloud_modes.wind_speed =
        ((m.cloud_modes.wind_speed + 4.0 * d as f32).round()).clamp(0.0, 120.0);
    m.cloud_modes.sync_wind();
}

fn step_wind_dir(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    m.cloud_modes.wind_dir_deg =
        ((m.cloud_modes.wind_dir_deg + 15.0 * d as f32).round()).rem_euclid(360.0);
    m.cloud_modes.sync_wind();
}

fn step_cirrus_coverage(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let base = m.cloud_modes.effective_cirrus_coverage();
    let next = (((base + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(0.0, 1.0);
    m.cloud_modes.config.cirrus_coverage = next;
    m.cloud_modes.cirrus_explicit = true;
}

fn step_cirrus_optical_depth(m: &mut Modes, d: i32) {
    ensure_enabled(m);
    let next = (((m.cloud_modes.config.cirrus_optical_depth + 0.05 * d as f32) * 20.0).round()
        / 20.0)
        .clamp(0.0, 1.50);
    m.cloud_modes.config.cirrus_optical_depth = next;
    m.cloud_modes.cirrus_explicit = true;
}

/// Quality tier toggle (`RenderSettings::clouds`: `off | low | medium | high`).
pub const CLOUDS_QUALITY: Toggle = Toggle {
    press: Press::Menu,
    name: "clouds",
    group: Group::Look,
    needs: None,
    number: None,
    row: HudRow::Look,
    get: |m| format!("clouds {}", m.clouds.name()),
    flip: |m, _| {
        m.clouds = m.clouds.next();
        if m.clouds != CloudQuality::Off {
            m.cloud_modes.enabled = true;
        }
    },
};

/// Cumulus coverage slider (`0.00..1.00`, `0.05` step).
pub const CLOUD_COVERAGE: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud cover",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_coverage,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud cover {:.2}", m.cloud_modes.config.coverage),
    flip: |m, _| step_coverage(m, 1),
};

/// Cumulus extinction density slider (`0.005..0.120 /m`, `0.005` step).
pub const CLOUD_DENSITY: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud density",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_density,
        range: |_, _| "0.005..0.120 /m, 0.005 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud density {:.3}/m", m.cloud_modes.config.density),
    flip: |m, _| step_density(m, 1),
};

/// Cumulus base altitude slider (`100..4000 m`, `100 m` step).
pub const CLOUD_BASE: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud base",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_base_m,
        range: |_, _| "100..4000 m, 100 m a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud base {:.0} m", m.cloud_modes.config.base_m),
    flip: |m, _| step_base_m(m, 1),
};

/// Cumulus thickness slider (`500..5000 m`, `100 m` step).
pub const CLOUD_THICKNESS: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud thick",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_thickness_m,
        range: |_, _| "500..5000 m, 100 m a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud thick {:.0} m", m.cloud_modes.config.thickness_m),
    flip: |m, _| step_thickness_m(m, 1),
};

/// Cloud wind speed slider (`0..120 m/s`, `4 m/s` step).
pub const CLOUD_WIND_SPEED: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud wind",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_wind_speed,
        range: |_, _| "0..120 m/s, 4 m/s a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud wind {:.0} m/s", m.cloud_modes.wind_speed),
    flip: |m, _| step_wind_speed(m, 1),
};

/// Cloud wind direction slider (`0..360 deg`, `15 deg` step).
pub const CLOUD_WIND_DIR: Toggle = Toggle {
    press: Press::Menu,
    name: "cloud dir",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_wind_dir,
        range: |_, _| "0..360 deg, 15 deg a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| format!("cloud dir {:.0} deg", m.cloud_modes.wind_dir_deg),
    flip: |m, _| step_wind_dir(m, 1),
};

/// Cirrus coverage slider (`0.00..1.00`, `0.05` step).
pub const CLOUD_CIRRUS_COVERAGE: Toggle = Toggle {
    press: Press::Menu,
    name: "cirrus cover",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_cirrus_coverage,
        range: |_, _| "0.00..1.00, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| {
        format!(
            "cirrus cover {:.2}",
            m.cloud_modes.effective_cirrus_coverage()
        )
    },
    flip: |m, _| step_cirrus_coverage(m, 1),
};

/// Cirrus optical depth slider (`0.00..1.50`, `0.05` step).
pub const CLOUD_CIRRUS_OPTICAL_DEPTH: Toggle = Toggle {
    press: Press::Menu,
    name: "cirrus depth",
    group: Group::Look,
    needs: Some(Needs::Sky),
    number: Some(Number {
        step: step_cirrus_optical_depth,
        range: |_, _| "0.00..1.50, 0.05 a step".to_owned(),
    }),
    row: HudRow::Lighting,
    get: |m| {
        format!(
            "cirrus depth {:.2}",
            m.cloud_modes.config.cirrus_optical_depth
        )
    },
    flip: |m, _| step_cirrus_optical_depth(m, 1),
};

/// Formats a non-default cloud quality suffix onto `HudRow::Look`.
pub fn write_look_words(out: &mut String, quality: CloudQuality) {
    use std::fmt::Write as _;
    if quality != CloudQuality::default() {
        let _ = write!(out, ", clouds {}", quality.name());
    }
}

/// Appends non-default cloud slider values onto `HudRow::Lighting` (prints nothing at defaults).
pub fn write_lighting_words(out: &mut String, modes: &CloudModes) {
    use std::fmt::Write as _;
    let def = CloudModes::default();
    let c = &modes.config;
    let dc = &def.config;
    if (c.coverage - dc.coverage).abs() > 1e-4 {
        let _ = write!(out, "cloud cover {:.2}, ", c.coverage);
    }
    if (c.density - dc.density).abs() > 1e-5 {
        let _ = write!(out, "cloud density {:.3}/m, ", c.density);
    }
    if (c.base_m - dc.base_m).abs() > 0.5 {
        let _ = write!(out, "cloud base {:.0} m, ", c.base_m);
    }
    if (c.thickness_m - dc.thickness_m).abs() > 0.5 {
        let _ = write!(out, "cloud thick {:.0} m, ", c.thickness_m);
    }
    if (modes.wind_speed - def.wind_speed).abs() > 0.5 {
        let _ = write!(out, "cloud wind {:.0} m/s, ", modes.wind_speed);
    }
    if (modes.wind_dir_deg - def.wind_dir_deg).abs() > 0.5 {
        let _ = write!(out, "cloud dir {:.0} deg, ", modes.wind_dir_deg);
    }
    if (c.cirrus_coverage - dc.cirrus_coverage).abs() > 1e-4 {
        let _ = write!(out, "cirrus cover {:.2}, ", c.cirrus_coverage);
    }
    if (c.cirrus_optical_depth - dc.cirrus_optical_depth).abs() > 1e-4 {
        let _ = write!(out, "cirrus depth {:.2}, ", c.cirrus_optical_depth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::hud::menu::{EntryKind, RunView};
    use crate::inspect::tree;
    use crate::test_support::argv;

    #[test]
    fn clouds_flag_follows_profile_and_rejects_unknown_tiers() {
        let floor = parse_args_from(argv(&[])).expect("floor");
        assert_eq!(floor.render_settings().clouds, CloudQuality::Medium);
        let portable = parse_args_from(argv(&["--profile", "portable"])).expect("portable");
        assert_eq!(portable.render_settings().clouds, CloudQuality::Low);
        let rich = parse_args_from(argv(&["--profile", "rich"])).expect("rich");
        assert_eq!(rich.render_settings().clouds, CloudQuality::High);
        for tier in CloudQuality::ALL {
            let args = parse_args_from(argv(&["--clouds", tier.name()])).expect("parses");
            assert_eq!(args.render_settings().clouds, tier);
            assert!(args.look.clouds_given);
        }
        assert!(parse_args_from(argv(&["--clouds", "ultra"])).is_err());
    }

    #[test]
    fn cloud_sliders_mutate_modes_via_inspector_tree() {
        let mut m = parse_args_from(argv(&["--source", "outdoor"]))
            .expect("parses")
            .start_modes(0.0);
        let rv = RunView::default();
        let slider_names = [
            "clouds",
            "cloud cover",
            "cloud density",
            "cloud base",
            "cloud thick",
            "cloud wind",
            "cloud dir",
            "cirrus cover",
            "cirrus depth",
        ];
        for name in slider_names {
            let entry = tree::find(name).unwrap_or_else(|| panic!("missing tree entry `{name}`"));
            let before = tree::entry_row(&entry, &m, &rv);
            match entry.kind {
                EntryKind::Toggle(t) => {
                    if let Some(num) = t.number {
                        (num.step)(&mut m, 1);
                    } else {
                        (t.flip)(&mut m, 0.0);
                    }
                }
                EntryKind::Action(_) => panic!("expected toggle for `{name}`"),
            }
            let after = tree::entry_row(&entry, &m, &rv);
            assert_ne!(before, after, "tree entry `{name}` did not mutate state");
        }
        assert!(tree::find("cloud style").is_none(), "CloudStyle retired");
        assert!(m.cloud_modes.enabled);
        assert_eq!(m.clouds, CloudQuality::High);
        assert!((m.cloud_modes.config.coverage - 0.50).abs() < 1e-5);
        assert!((m.cloud_modes.config.density - 0.045).abs() < 1e-5);
        assert!((m.cloud_modes.config.base_m - 1600.0).abs() < 1e-4);
        assert!((m.cloud_modes.config.thickness_m - 2600.0).abs() < 1e-4);
        assert!((m.cloud_modes.wind_speed - 12.0).abs() < 1e-4);
        assert!((m.cloud_modes.wind_dir_deg - 35.0).abs() < 1e-4);
        assert!((m.cloud_modes.config.cirrus_coverage - 0.35).abs() < 1e-5);
        assert!((m.cloud_modes.config.cirrus_optical_depth - 0.40).abs() < 1e-5);
    }

    #[test]
    fn cloud_wind_advances_time_s_when_day_cycle_is_off() {
        let mut m = parse_args_from(argv(&["--source", "outdoor"]))
            .expect("parses")
            .start_modes(0.0);
        assert!(!m.clock.running, "day cycle starts off");
        let start_min = m.clock.minutes;
        assert!(m.cloud_modes.wind_speed > 0.0);
        let c0 = m
            .cloud_modes
            .clouds_at(m.sky, m.clouds, m.cloud_modes.elapsed_s as f32)
            .expect("clouds active");
        assert_eq!(c0.time_s, 0.0);

        for _ in 0..30 {
            let dt = 1.0 / 60.0;
            m.clock.advance(dt);
            m.cloud_modes.advance(dt);
        }
        assert_eq!(m.clock.minutes, start_min, "day cycle off holds sun time");
        let c1 = m
            .cloud_modes
            .clouds_at(m.sky, m.clouds, m.cloud_modes.elapsed_s as f32)
            .expect("clouds active");
        assert!(
            (c1.time_s - 0.5).abs() < 1e-3,
            "expected cloud time_s ~0.5 s after 30 frames with day cycle off, got {}",
            c1.time_s
        );
        assert!(c1.wind_m_s[0].hypot(c1.wind_m_s[1]) > 0.0);
    }

    #[test]
    fn outdoor_scenes_default_to_partly_cloudy_and_cave_stays_disabled() {
        for src in ["outdoor", "ruins", "beach", "notre-dame", "mountains"] {
            let m = parse_args_from(argv(&["--source", src]))
                .expect("parses")
                .start_modes(0.0);
            let c = m
                .cloud_modes
                .clouds_at(m.sky, m.clouds, 0.0)
                .unwrap_or_else(|| panic!("expected default clouds on --source {src}"));
            assert!((c.coverage - 0.45).abs() < 1e-4, "{src}: {c:?}");
            assert!((c.base_m - 1500.0).abs() < 1e-4, "{src}: {c:?}");
        }
        let cave = parse_args_from(argv(&["--source", "cave"]))
            .expect("parses")
            .start_modes(0.0);
        assert!(
            cave.cloud_modes
                .clouds_at(cave.sky, cave.clouds, 0.0)
                .is_none()
        );
        let off = parse_args_from(argv(&["--source", "outdoor", "--clouds", "off"]))
            .expect("parses")
            .start_modes(0.0);
        assert!(
            off.cloud_modes
                .clouds_at(off.sky, off.clouds, 0.0)
                .is_none()
        );
    }

    #[test]
    fn cloud_cover_zero_clears_default_cirrus_until_cirrus_is_explicitly_set() {
        let mut m = parse_args_from(argv(&["--source", "beach"]))
            .expect("parses")
            .start_modes(0.0);
        // Step `cloud cover` down from 0.45 to 0.00 (9 steps of 0.05).
        step_coverage(&mut m, -9);
        assert_eq!(m.cloud_modes.config.coverage, 0.0);
        let clear = m
            .cloud_modes
            .clouds_at(m.sky, m.clouds, 0.0)
            .expect("clouds still enabled");
        assert_eq!(clear.coverage, 0.0);
        assert_eq!(
            clear.cirrus_coverage, 0.0,
            "cloud cover 0.00 must clear default upper cirrus"
        );
        // Stepping cloud cover back up restores default upper cirrus automatically.
        step_coverage(&mut m, 1);
        let back = m.cloud_modes.clouds_at(m.sky, m.clouds, 0.0).expect("on");
        assert!((back.cirrus_coverage - 0.30).abs() < 1e-5);
        // Explicitly dialing cirrus while cloud cover is 0.00 allows cirrus-only skies.
        step_coverage(&mut m, -1);
        step_cirrus_coverage(&mut m, 3);
        let cirrus_only = m.cloud_modes.clouds_at(m.sky, m.clouds, 0.0).expect("on");
        assert_eq!(cirrus_only.coverage, 0.0);
        assert!((cirrus_only.cirrus_coverage - 0.15).abs() < 1e-5);
    }
}
