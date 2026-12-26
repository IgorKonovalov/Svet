//! The outdoor media (ADR-0030): the aerial perspective (a render setting, the one switch of
//! both media), and the distance haze and the ground mist the fly-through sets on its sky,
//! scaled by the sun's height, named on the lighting row while a sky is on, each menu entry's
//! banner word and the steps it takes.

use std::fmt::Write as _;
use svet_render::sky::{Mist, Sky};

/// The haze's pick at its peak, times physical: what `aerial on` turns on (`--aerial N` sets
/// another, [`Media::haze_peak`]).
pub const HAZE_PEAK: f32 = 50.0;

/// A mist by name, its base on the scene's level.
pub type MistPick = (&'static str, Mist);

/// The dawn mist at its peak (30 per km, falling by e every 8 m, forward scattering), the
/// default under `--source outdoor` and the `mist` entry's step after off.
pub const DAWN: MistPick = (
    "dawn",
    Mist {
        density_per_km: 30.0,
        falloff_m: 8.0,
        base_m: 0.0,
        g: 0.6,
    },
);

/// The sun's elevation sine over which the media fall by `e` (`sun_share`).
const SUN_SPAN: f32 = 0.35;

/// The share of their picks the media keep with the sun's direction at zenith cosine `z`:
/// `exp(-(z / 0.35)^4)`, 1 on the horizon, about 0.99 at 5 to 7 degrees, 0.40 at 20 and
/// 0.016 at 30, and the same under the horizon, so the night fades as noon does.
pub fn sun_share(z: f32) -> f32 {
    (-(z / SUN_SPAN).powi(4)).exp()
}

/// The sky's media at their peaks: the haze's, times physical ([`HAZE_PEAK`] unless
/// `--aerial N`; the row names one that differs), the mist (none off), the mist the scene
/// starts with when `--mist` is not given (the row names a mist that differs from it), and the
/// scene's level the mist's base stands on (world voxel z: the ruins' first lake's water, else
/// the hills' base). The default is the outdoor hills': the haze at 50 and the dawn mist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    pub haze_peak: f32,
    pub mist: Option<MistPick>,
    pub source_mist: Option<MistPick>,
    pub level_z: f32,
}

impl Default for Media {
    fn default() -> Self {
        Self {
            haze_peak: HAZE_PEAK,
            mist: Some(DAWN),
            source_mist: Some(DAWN),
            level_z: crate::outdoor::BASE_Z as f32,
        }
    }
}

impl Media {
    /// `sky` with these media at [`svet_world::World::DEFAULT_VOXEL_SIZE`].
    pub fn on(&self, sky: Sky) -> Sky {
        self.on_at(sky, svet_world::World::DEFAULT_VOXEL_SIZE)
    }

    /// `sky` with these media, its altitude 0 at voxel z `sky.altitude_zero_z` with `voxel_size`-
    /// metre voxels, each pick scaled by the sun's [`sun_share`] `f`: the haze `1 + (S - 1) f`
    /// with `S` the haze's peak ([`Self::haze_peak`]), the mist's density `D f`.
    pub fn on_at(&self, sky: Sky, voxel_size: f32) -> Sky {
        let f = sun_share(sky.sun.direction[2]);
        let level_m = (self.level_z - sky.altitude_zero_z) * voxel_size;
        let mist = self.mist.map_or(Mist::default(), |(_, m)| Mist {
            density_per_km: m.density_per_km * f,
            base_m: sky.base_altitude_m + level_m,
            ..m
        });
        Sky {
            haze: 1.0 + (self.haze_peak - 1.0) * f,
            mist,
            ..sky
        }
    }
}

impl super::modes::Modes {
    /// The sun's zenith cosine at the clock's time while a sky is set ([`sun_share`]'s `z`).
    pub fn sun_z(&self) -> Option<f32> {
        self.sky.then(|| self.clock.sky(0.0).sun.direction[2])
    }

    /// The `aerial` entry's word: `aerial off`, or the haze at its pick with, under a sky, the
    /// share of it the sun leaves ([`Self::sun_z`]), `haze x50 at 0.99`.
    pub fn aerial_word(&self) -> String {
        let peak = self.media.haze_peak;
        match (self.aerial, self.sun_z()) {
            (false, _) => "aerial off".to_owned(),
            (true, None) => format!("haze x{peak}"),
            (true, Some(z)) => format!("haze x{peak} at {:.2}", sun_share(z)),
        }
    }
}

/// The `mist` entry's word: `mist off` or `mist dawn 30/km 8 m` (plus `fog g 0.65` when its
/// anisotropy differs from [`DAWN`]'s); under a sky the share as [`crate::hud::Modes::aerial_word`]'s,
/// `mist dawn 30/km 8 m at 0.99`.
pub fn mist_word(m: Option<MistPick>, sun_z: Option<f32>) -> String {
    let Some((name, m)) = m else {
        return "mist off".to_owned();
    };
    let mut s = format!("mist {name} {}/km {} m", m.density_per_km, m.falloff_m);
    if (m.g - DAWN.1.g).abs() > 1e-4 {
        let _ = write!(s, " fog g {:.2}", m.g);
    }
    if let Some(z) = sun_z {
        let _ = write!(s, " at {:.2}", sun_share(z));
    }
    s
}

/// The `mist` entry's step: a mist to off, off to [`DAWN`].
pub fn next_mist(m: &mut Option<MistPick>) {
    *m = if m.is_some() { None } else { Some(DAWN) };
}

fn step_fog_density(m: &mut super::Modes, d: i32) {
    let (name, cur) = m.media.mist.unwrap_or((
        DAWN.0,
        Mist {
            density_per_km: 0.0,
            ..DAWN.1
        },
    ));
    let next = ((cur.density_per_km + 5.0 * d as f32).round()).clamp(0.0, 120.0);
    if next <= 0.0
        && (cur.falloff_m - DAWN.1.falloff_m).abs() < 1e-4
        && (cur.g - DAWN.1.g).abs() < 1e-4
    {
        m.media.mist = None;
    } else {
        if next > 0.0 {
            m.aerial = true;
        }
        m.media.mist = Some((
            name,
            Mist {
                density_per_km: next,
                ..cur
            },
        ));
    }
}

fn step_fog_falloff(m: &mut super::Modes, d: i32) {
    m.aerial = true;
    let (name, cur) = m.media.mist.unwrap_or(DAWN);
    let next = ((cur.falloff_m + 2.0 * d as f32).round()).clamp(2.0, 48.0);
    m.media.mist = Some((
        name,
        Mist {
            falloff_m: next,
            ..cur
        },
    ));
}

fn step_fog_anisotropy(m: &mut super::Modes, d: i32) {
    m.aerial = true;
    let (name, cur) = m.media.mist.unwrap_or(DAWN);
    let next = (((cur.g + 0.05 * d as f32) * 20.0).round() / 20.0).clamp(-0.20, 0.85);
    m.media.mist = Some((name, Mist { g: next, ..cur }));
}

fn step_fog_haze(m: &mut super::Modes, d: i32) {
    m.aerial = true;
    m.media.haze_peak = ((m.media.haze_peak + 5.0 * d as f32).round()).clamp(5.0, 150.0);
}

/// Live `Tab`/Inspector slider for ground/cave fog peak extinction density (`0..120 /km`).
pub const FOG_DENSITY: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "fog density",
    group: super::menu::Group::Look,
    row: super::HudRow::Lighting,
    needs: None,
    number: Some(crate::toggles::Number {
        step: step_fog_density,
        range: |_, _| "0..120 /km, 5 /km a step".to_owned(),
    }),
    get: |m| {
        let d = m.media.mist.map_or(0.0, |(_, mist)| mist.density_per_km);
        format!("{d}/km")
    },
    flip: |m, _| step_fog_density(m, 1),
};

/// Live `Tab`/Inspector slider for valley-fog vertical scale height (`2..48 m`).
pub const FOG_FALLOFF: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "fog falloff",
    group: super::menu::Group::Look,
    row: super::HudRow::Lighting,
    needs: Some(crate::toggles::Needs::Sky),
    number: Some(crate::toggles::Number {
        step: step_fog_falloff,
        range: |_, _| "2..48 m, 2 m a step".to_owned(),
    }),
    get: |m| {
        let f = m
            .media
            .mist
            .map_or(DAWN.1.falloff_m, |(_, mist)| mist.falloff_m);
        format!("{f} m")
    },
    flip: |m, _| step_fog_falloff(m, 1),
};

/// Live `Tab`/Inspector slider for Henyey-Greenstein forward scattering anisotropy (`-0.20..0.85`).
pub const FOG_ANISOTROPY: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "fog anisotropy",
    group: super::menu::Group::Look,
    row: super::HudRow::Lighting,
    needs: Some(crate::toggles::Needs::Sky),
    number: Some(crate::toggles::Number {
        step: step_fog_anisotropy,
        range: |_, _| "-0.20..0.85, 0.05 a step".to_owned(),
    }),
    get: |m| {
        let g = m.media.mist.map_or(DAWN.1.g, |(_, mist)| mist.g);
        format!("fog g {g:.2}")
    },
    flip: |m, _| step_fog_anisotropy(m, 1),
};

/// Live `Tab`/Inspector slider for Rayleigh/Mie distance haze peak (`5..150x` physical).
pub const FOG_HAZE: crate::toggles::Toggle = crate::toggles::Toggle {
    press: crate::toggles::Press::Menu,
    name: "haze peak",
    group: super::menu::Group::Look,
    row: super::HudRow::Lighting,
    needs: Some(crate::toggles::Needs::Sky),
    number: Some(crate::toggles::Number {
        step: step_fog_haze,
        range: |_, _| "5..150, 5 a step".to_owned(),
    }),
    get: |m| format!("haze x{}", m.media.haze_peak),
    flip: |m, _| step_fog_haze(m, 1),
};

/// Appends the lighting row's media words where they differ from the defaults (on at
/// [`HAZE_PEAK`], with the source's mist), each entry's word: `aerial off, ` while off (the
/// mist goes with it), else a haze peak that is not [`HAZE_PEAK`] (`haze x100, `) and the mist
/// that is not the source's ([`mist_word`]), with its share under a sky at `sun_z`. The
/// defaults write nothing: the start-up banner has no row to spare.
pub fn write_media_words(out: &mut String, on: bool, media: &Media, sun_z: Option<f32>) {
    if !on {
        out.push_str("aerial off, ");
        return;
    }
    if media.haze_peak != HAZE_PEAK {
        let _ = write!(out, "haze x{}, ", media.haze_peak);
    }
    if media.mist != media.source_mist {
        let _ = write!(out, "{}, ", mist_word(media.mist, sun_z));
    }
}

#[cfg(test)]
mod tests {
    use super::{Media, sun_share};
    use crate::cli::parse_args_from;
    use crate::hud::HudRow;
    use crate::test_support::argv;
    use svet_render::sky::{Body, Sky};

    /// With a sky (the outdoor source, the sun fixed 10 degrees up: a share of 0.94), the
    /// lighting row names no medium at the defaults. The menu's `aerial` entry steps `aerial
    /// off` (the mist goes with it) and `haze x50 at 0.94`, the `mist` entry `mist off` and
    /// `mist dawn 30/km 8 m at 0.94`; the row names each step that is not a default.
    #[test]
    fn the_media_entries_name_their_mode() {
        let mut m = parse_args_from(argv(&["--source", "outdoor", "--sun", "10,180"]))
            .expect("parses")
            .start_modes(0.0);
        let row = m.row(HudRow::Lighting);
        assert!(!row.contains("aerial") && !row.contains("haze") && !row.contains("mist"));
        let entry = |name| {
            crate::toggles::TOGGLES
                .iter()
                .find(|t| t.name == name)
                .expect("the entry")
        };
        let steps: [(&str, &str, &[&str], &[&str]); 4] = [
            ("aerial", "aerial off", &["aerial off, "], &["haze", "mist"]),
            (
                "aerial",
                "haze x50 at 0.94",
                &[],
                &["haze", "aerial", "mist"],
            ),
            ("mist", "mist off", &["mist off, "], &["haze", "aerial"]),
            (
                "mist",
                "mist dawn 30/km 8 m at 0.94",
                &[],
                &["haze", "aerial", "mist"],
            ),
        ];
        for (name, word, named, unnamed) in steps {
            let e = entry(name);
            (e.flip)(&mut m, 0.0);
            assert_eq!((e.get)(&m), word);
            let row = m.row(HudRow::Lighting);
            for w in named {
                assert!(row.contains(w), "{word}: {w} in {row}");
            }
            for w in unnamed {
                assert!(!row.contains(w), "{word}: no {w} in {row}");
            }
        }
    }

    /// The share the sun leaves the media, `exp(-(z / 0.35)^4)`: 1 on the horizon, `exp(-1)`
    /// at 0.35 above and under it, under 1e-6 at 0.7. The defaults at full share (z 0) are haze
    /// 50 and 30 per km; at 0.7 the haze is within 1e-3 of physical and the mist under 1e-4
    /// per km.
    #[test]
    fn the_media_follow_the_sun() {
        assert_eq!(sun_share(0.0), 1.0);
        for z in [0.35, -0.35] {
            assert!(
                (sun_share(z) - 0.367_879_4).abs() < 1e-6,
                "{z}: {}",
                sun_share(z)
            );
        }
        assert!(sun_share(0.7) < 1e-6, "{}", sun_share(0.7));
        let sky = |z: f32| {
            let d = [(1.0 - z * z).sqrt(), 0.0, z];
            Media::default().on(Sky::new(Body::sun(d), Body::moon(d.map(|c| -c))))
        };
        let (dawn, noon) = (sky(0.0), sky(0.7));
        assert_eq!(dawn.haze, 50.0);
        assert_eq!(dawn.mist.density_per_km, 30.0);
        assert!((noon.haze - 1.0).abs() < 1e-3, "{}", noon.haze);
        assert!(
            noon.mist.density_per_km < 1e-4,
            "{}",
            noon.mist.density_per_km
        );
        // Mist base altitude scales with voxel_size: 200 voxels above zero at 0.05 m equals
        // 100 voxels at 0.10 m (both 10 m).
        let base_sky = Sky::new(Body::sun([1.0, 0.0, 0.0]), Body::moon([-1.0, 0.0, 0.0]));
        let m10 = Media {
            level_z: 100.0,
            ..Media::default()
        }
        .on_at(base_sky, 0.10);
        let m5 = Media {
            level_z: 200.0,
            ..Media::default()
        }
        .on_at(base_sky, 0.05);
        assert!((m10.mist.base_m - m5.mist.base_m).abs() < 1e-5);
    }
}
