//! Testbed night-sky showcase wiring (ADR-0032, Plan 0037 Phase 3): real J2000 Earth
//! naked-eye star catalogue (`StarCatalog::earth()`), bold Milky Way arch, phased silver-blue
//! moonlight + airglow, Purkinje `NightTint`, optional sky-body presets, and the menu's
//! `moon phase` and `sky bodies` entries.
//!
//! `Clock::sky` stays physical (`MOON_OVER_SUN`). All artistic night moonlight, airglow and
//! `NightTint` scaling is applied here only once `sun_dir.z <= 0`, keeping daytime and
//! `Clock::sky`-only goldens byte-identical.

use std::sync::OnceLock;

use crate::daylight::LATITUDE_DEG;
use crate::hud::Modes;
use svet_render::sky::{MOON_OVER_SUN, SUN_ILLUMINANCE, Sky};
use svet_render::{
    BodyLook, Frame, MoonMap, Night, NightTint, SkyBody, StarCatalog, Tail, TailAxis,
    celestial_to_world, moon_phase_illuminance, phase_angle,
};

/// Artistic full-moon illuminance in frame units at deep night (clamped by `AutoExposure::max = 16`).
pub const ARTISTIC_FULL_MOON: f32 = 0.045;
/// Warm buff-silver top-of-atmosphere mean lit-disc radiance for the lunar disc under night
/// `AutoExposure::max = 16` (decoupled from cool silver-blue `sky.moon.illuminance`, ADR-0148).
const MOON_DISC_RADIANCE: [f32; 3] = [0.056, 0.053, 0.049];
/// Cool silver-blue moonlight tint (near unit Rec. 709 luminance).
const MOONLIGHT_TINT: [f32; 3] = [0.82, 0.99, 1.39];
/// Deep indigo-blue night airglow zenith radiance fed through `sky_view` into `E_sky`: keeps
/// moonless terrain silhouettes readable while leaving the outer sky dome dark enough for the
/// Milky Way and real constellations to pop.
const NIGHT_AIRGLOW: [f32; 3] = [0.000_64, 0.001_08, 0.002_35];
/// Magnitude-0 star illuminance in frame units matched to `AutoExposure::max = 16` and tight
/// pinpoint `star_psf_px` so faint mag 4..6 stars read as fine pinpoints, mag 1..3
/// constellation stars pop cleanly, and only mag < 0.5 beacons reach peak white.
const TESTBED_ZERO_MAG_ILLUMINANCE: f32 = 3.0e-6;
/// Procedural Milky Way band radiance scale in dark-sky testbed nights.
const TESTBED_MILKY_WAY: f32 = 1.05;
/// Sidereal hour-angle offset placing Orion + Taurus/Pleiades + the Winter Milky Way across
/// the eastern sky (`outdoor`, `outdoor --castle`) and the Summer Triangle + Cygnus/Aquila/
/// Scutum Great Rift Milky Way across the western sky (`ruins --shot lake`) at `00:00`
/// (with the Sagittarius Galactic Core sweeping over the lake at `20:30`).
const MILKY_WAY_LST_OFFSET: f32 = 3.30;

/// Menu preset for consumer-supplied [`SkyBody`] entries (`MAX_SKY_BODIES = 16`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkyBodiesPreset {
    #[default]
    Off,
    Comet,
    CometAndPlanets,
}

impl SkyBodiesPreset {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Comet => "comet",
            Self::CometAndPlanets => "comet+planets",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Comet,
            Self::Comet => Self::CometAndPlanets,
            Self::CometAndPlanets => Self::Off,
        }
    }
}

/// Night-sky menu state carried on [`Modes`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NightModes {
    pub bodies: SkyBodiesPreset,
}

/// Cached real J2000 Earth star catalogue (`StarCatalog::earth()`, 9,096 BSC5 stars) built
/// once on the first night frame.
pub fn default_star_catalog() -> &'static StarCatalog {
    static CATALOG: OnceLock<StarCatalog> = OnceLock::new();
    CATALOG.get_or_init(StarCatalog::earth)
}

/// Cached `256 x 256` NASA LRO near-side lunar albedo/height pyramid (`MoonMap::earth()`) built
/// once on the first night frame (ADR-0148).
pub fn default_moon_map() -> &'static MoonMap {
    static MAP: OnceLock<MoonMap> = OnceLock::new();
    MAP.get_or_init(MoonMap::earth)
}

/// Short human label for `--moon-phase` degrees (`0` = full, `90` = waxing, `180` = new,
/// `270` = waning).
pub fn moon_phase_label(deg: f32) -> &'static str {
    let d = deg.rem_euclid(360.0);
    if !(22.5..337.5).contains(&d) {
        "full"
    } else if d < 67.5 {
        "waxing gibbous"
    } else if d < 112.5 {
        "waxing quarter"
    } else if d < 157.5 {
        "waxing crescent"
    } else if d < 202.5 {
        "new"
    } else if d < 247.5 {
        "waning crescent"
    } else if d < 292.5 {
        "waning quarter"
    } else {
        "waning gibbous"
    }
}

pub(crate) fn moon_phase_words(m: &Modes) -> String {
    let d = m.clock.moon_phase_deg.rem_euclid(360.0);
    format!("moon phase {:.0} deg", d)
}

pub(crate) fn step_moon_phase(m: &mut Modes, d: i32) {
    m.clock.moon_phase_deg = (m.clock.moon_phase_deg + 15.0 * d as f32).rem_euclid(360.0);
}

pub(crate) fn flip_moon_phase(m: &mut Modes, now: f64) {
    m.clock.moon_phase_deg = (m.clock.moon_phase_deg + 45.0).rem_euclid(360.0);
    m.banner_at = now;
}

pub(crate) fn sky_bodies_words(m: &Modes) -> String {
    format!("sky bodies {}", m.night.bodies.name())
}

pub(crate) fn flip_sky_bodies(m: &mut Modes, now: f64) {
    m.night.bodies = m.night.bodies.next();
    m.banner_at = now;
}

/// The menu's `moon phase` entry (`World` page, needs sky).
pub(crate) const MOON_PHASE: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "moon phase",
    group: crate::hud::menu::Group::World,
    needs: Some(crate::toggles::Needs::Sky),
    number: Some(crate::toggles::Number {
        step: step_moon_phase,
        range: |_, _| "0..345 deg, 15 deg a step".to_owned(),
    }),
    row: crate::hud::HudRow::Lighting,
    get: moon_phase_words,
    flip: flip_moon_phase,
};

/// The menu's `sky bodies` entry (`World` page, needs sky).
pub(crate) const SKY_BODIES: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "sky bodies",
    group: crate::hud::menu::Group::World,
    needs: Some(crate::toggles::Needs::Sky),
    number: None,
    row: crate::hud::HudRow::Lighting,
    get: sky_bodies_words,
    flip: flip_sky_bodies,
};

fn preset_bodies(preset: SkyBodiesPreset) -> Vec<SkyBody> {
    let comet = SkyBody {
        direction: normalize([-0.42, 0.76, 0.49]),
        angular_radius: 0.0045,
        illuminance: [0.001_0, 0.001_2, 0.001_5],
        look: BodyLook::Flat,
        tail: Some(Tail {
            axis: TailAxis::AwayFromSun,
            length: 0.24,
            width: 0.015,
            color: [0.016, 0.026, 0.044],
        }),
    };
    match preset {
        SkyBodiesPreset::Off => Vec::new(),
        SkyBodiesPreset::Comet => vec![comet],
        SkyBodiesPreset::CometAndPlanets => vec![
            comet,
            SkyBody {
                direction: normalize([0.52, 0.65, 0.55]),
                angular_radius: 0.0040,
                illuminance: [0.000_95, 0.000_82, 0.000_62],
                look: BodyLook::Lit {
                    earthshine: 0.02,
                    maria: 0.0,
                },
                tail: None,
            },
            SkyBody {
                direction: normalize([-0.68, -0.42, 0.60]),
                angular_radius: 0.0032,
                illuminance: [0.000_75, 0.000_48, 0.000_32],
                look: BodyLook::Lit {
                    earthshine: 0.02,
                    maria: 0.0,
                },
                tail: None,
            },
        ],
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / n, v[1] / n, v[2] / n]
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Applies the testbed night-sky configuration (`StarCatalog::earth()`, Milky Way, phased
/// silver-blue moonlight, airglow, Purkinje `NightTint`, and optional sky bodies) to `sky` and
/// `frame` for a night `clock` (`sun_dir.z <= 0`). Returns `true` when night was applied.
pub fn configure_night_frame(
    clock: &crate::daylight::Clock,
    bodies: SkyBodiesPreset,
    sky: &mut Sky,
    frame: &mut Frame,
    catalog_uploaded: &mut bool,
    last_bodies: &mut SkyBodiesPreset,
) -> bool {
    // Daytime (`sun_dir.z > 0.0`): leave `sky`, `Night`, and `NightTint` untouched and release
    // active GPU night-sky assets (`+0 B` in daytime).
    if sky.sun.direction[2] > 0.0 {
        frame.set_night(None);
        frame.set_night_tint(None);
        if *catalog_uploaded {
            frame.set_star_catalog(None);
            frame.set_moon_map(None);
            *catalog_uploaded = false;
        }
        if *last_bodies != SkyBodiesPreset::Off {
            let _ = frame.set_sky_bodies(&[]);
            *last_bodies = SkyBodiesPreset::Off;
        }
        return false;
    }

    // Twilight -> deep night blend (`0.0` right at sunset `sun_z == 0`, `1.0` at `-6 deg`).
    let night_w = smoothstep(0.0, -0.10, sky.sun.direction[2]);

    // Phased silver-blue artistic moonlight blended smoothly from physical `MOON_OVER_SUN`.
    let alpha = phase_angle(sky.sun.direction, sky.moon.direction);
    let phase_scale = moon_phase_illuminance(1.0, alpha);
    let phys_e = SUN_ILLUMINANCE * MOON_OVER_SUN * phase_scale;
    sky.moon.illuminance = MOONLIGHT_TINT
        .map(|tint| phys_e * (1.0 - night_w) + ARTISTIC_FULL_MOON * phase_scale * tint * night_w);

    if !*catalog_uploaded {
        frame.set_star_catalog(Some(default_star_catalog()));
        frame.set_moon_map(Some(default_moon_map()));
        *catalog_uploaded = true;
    }
    if *last_bodies != bodies {
        let list = preset_bodies(bodies);
        let _ = frame.set_sky_bodies(&list);
        *last_bodies = bodies;
    }

    let lst = clock.hour_angle() + MILKY_WAY_LST_OFFSET;
    let moon_up = smoothstep(-0.05, 0.25, sky.moon.direction[2]);
    let mw_scale = TESTBED_MILKY_WAY * (1.0 - 0.45 * phase_scale * moon_up);
    frame.set_night(Some(Night {
        celestial_to_world: celestial_to_world(lst, LATITUDE_DEG.to_radians()),
        time_s: clock.elapsed_s as f32,
        zero_mag_illuminance: TESTBED_ZERO_MAG_ILLUMINANCE,
        milky_way: mw_scale,
        background: NIGHT_AIRGLOW.map(|c| c * night_w),
        moon_look: BodyLook::Lit {
            earthshine: 0.012,
            maria: 1.0,
        },
        moon_disc: Some(MOON_DISC_RADIANCE),
        moon_relief: 1.0,
        ..Night::default()
    }));

    let tint = NightTint::default();
    frame.set_night_tint(Some(NightTint {
        strength: tint.strength * night_w,
        ..tint
    }));
    true
}

/// Applies night-sky parameters, star catalogue, sky bodies, artistic moonlight and Purkinje
/// `NightTint` to `sky` and `frame`.
///
/// Leaves daytime (`sun_dir.z > 0`) and cave (`sky.is_none()`) frames strictly untouched so
/// daytime and `Clock::sky`-only goldens stay byte-identical.
pub(crate) fn apply_night(
    modes: &Modes,
    sky: &mut Option<Sky>,
    frame: &mut Frame,
    catalog_uploaded: &mut bool,
    last_bodies: &mut SkyBodiesPreset,
) {
    let Some(s) = sky.as_mut() else {
        frame.set_night(None);
        frame.set_night_tint(None);
        if *catalog_uploaded {
            frame.set_star_catalog(None);
            frame.set_moon_map(None);
            *catalog_uploaded = false;
        }
        if *last_bodies != SkyBodiesPreset::Off {
            let _ = frame.set_sky_bodies(&[]);
            *last_bodies = SkyBodiesPreset::Off;
        }
        return;
    };
    configure_night_frame(
        &modes.clock,
        modes.night.bodies,
        s,
        frame,
        catalog_uploaded,
        last_bodies,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::daylight::{Clock, parse_moon_phase};
    use crate::hud::menu::{EntryKind, Group, RunView, group_entries};
    use crate::test_support::argv;

    #[test]
    fn moon_phase_flag_parses_and_refuses_out_of_range() {
        for (raw, want) in [("0", 0.0), ("90", 90.0), ("180", 180.0), ("270", 270.0)] {
            assert_eq!(parse_moon_phase(raw), Ok(want), "{raw}");
            let args =
                parse_args_from(argv(&["--source", "outdoor", "--moon-phase", raw])).expect("ok");
            assert_eq!(args.outdoor.clock.moon_phase_deg, want);
        }
        for bad in ["-1", "360", "400", "nan", "inf", "half"] {
            assert!(parse_moon_phase(bad).is_err(), "{bad}");
            assert!(
                parse_args_from(argv(&["--source", "outdoor", "--moon-phase", bad])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn clock_sky_phases_follow_h_plus_pi_plus_deg_and_keep_physical_moon_over_sun() {
        let at = |hours: f64, deg: f32| {
            Clock {
                minutes: hours * 60.0,
                moon_phase_deg: deg,
                ..Clock::default()
            }
            .sky(0.0)
        };
        // Unscripted Clock::sky always keeps physical MOON_OVER_SUN illuminance.
        let phys = SUN_ILLUMINANCE * MOON_OVER_SUN;
        for deg in [0.0, 90.0, 180.0, 270.0] {
            let s = at(0.0, deg);
            assert_eq!(s.moon.illuminance, [phys; 3], "deg={deg}");
        }
        // 0 = full (phase angle 0, opposite sun).
        let full = at(0.0, 0.0);
        assert!(phase_angle(full.sun.direction, full.moon.direction) < 1e-4);
        // 90 = waxing western quarter (at 20:30 moon is up in the west: x < 0, z > 0).
        let wax = at(20.5, 90.0);
        let a90 = phase_angle(wax.sun.direction, wax.moon.direction);
        assert!(
            (a90 - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
            "a90={a90}"
        );
        assert!(
            wax.moon.direction[0] < -0.3 && wax.moon.direction[2] > 0.3,
            "waxing quarter at 20:30 should sit in the western sky: {:?}",
            wax.moon.direction
        );
        // 180 = new (phase angle PI, aligned with sun).
        let new = at(0.0, 180.0);
        assert!(
            (phase_angle(new.sun.direction, new.moon.direction) - std::f32::consts::PI).abs()
                < 1e-4
        );
        // 270 = waning quarter (phase angle PI/2, opposite waxing quarter).
        let wan = at(3.5, 270.0);
        assert!(
            (phase_angle(wan.sun.direction, wan.moon.direction) - std::f32::consts::FRAC_PI_2)
                .abs()
                < 1e-4
        );
        assert!(
            wan.moon.direction[0] > 0.3 && wan.moon.direction[2] > 0.3,
            "waning quarter at 03:30 should sit in the eastern sky: {:?}",
            wan.moon.direction
        );
    }

    #[test]
    fn world_menu_entries_step_moon_phase_and_cycle_sky_bodies() {
        let args = parse_args_from(argv(&["--source", "outdoor"])).expect("parses");
        let mut m = args.start_modes(0.0);
        let entry = |label: &str| {
            group_entries(Group::World)
                .find(|e| e.label == label)
                .unwrap_or_else(|| panic!("missing World entry {label}"))
        };
        let toggle = |label: &str| match entry(label).kind {
            EntryKind::Toggle(t) => t,
            EntryKind::Action(_) => panic!("{label} is not a toggle"),
        };

        let mp = toggle("moon phase");
        assert_eq!((mp.get)(&m), "moon phase 0 deg");
        let step = mp.number.expect("moon phase number").step;
        (0..6).for_each(|_| step(&mut m, 1));
        assert_eq!((mp.get)(&m), "moon phase 90 deg");
        assert!(m.line().contains("moon phase 90 deg"));

        let sb = toggle("sky bodies");
        assert_eq!((sb.get)(&m), "sky bodies off");
        let row = crate::toggles::press(sb, &mut m, 5000.0);
        assert!(row.contains("sky bodies comet"), "{row}");
        assert_eq!((sb.get)(&m), "sky bodies comet");
        let row2 = crate::toggles::press(sb, &mut m, 6000.0);
        assert!(row2.contains("sky bodies comet+planets"), "{row2}");

        let v = RunView::default();
        assert_eq!(entry("moon phase").available(&m, &v), Ok(()));
        assert_eq!(entry("sky bodies").available(&m, &v), Ok(()));
        let cave = parse_args_from(Vec::new()).expect("ok").start_modes(0.0);
        assert_eq!(
            entry("moon phase").available(&cave, &v),
            Err("needs --sky on")
        );
        assert_eq!(
            entry("sky bodies").available(&cave, &v),
            Err("needs --sky on")
        );
    }
}
