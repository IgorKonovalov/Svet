//! The outdoor media (ADR-0030): the aerial perspective (a render setting, the one switch of
//! both media), and the distance haze and the ground mist the fly-through sets on its sky,
//! scaled by the sun's height, named on the lighting row while a sky is on, each menu entry's
//! banner word and the steps it takes.

use std::fmt::Write as _;
use svet_render::sky::{Mist, Sky};

/// The haze's pick at its peak, the default and the `aerial` entry's step after off.
pub const HAZE_PEAK: f32 = 1000.0;

/// A mist by name (empty for `--mist D,F,B`), its base over the scene's level.
pub type MistPick = (&'static str, Mist);

/// The dawn mist at its peak, the default and the `mist` entry's step after off.
pub const DAWN: MistPick = ("dawn", mist(30.0, 8.0, 0.0));

/// The sun's elevation sine over which the media fall by `e` (`sun_share`).
const SUN_SPAN: f32 = 0.35;

/// The share of their picks the media keep with the sun's direction at zenith cosine `z`:
/// `exp(-(z / 0.35)^4)`, 1 on the horizon, about 0.99 at 5 to 7 degrees, 0.40 at 20 and
/// 0.016 at 30, and the same under the horizon, so the night fades as noon does.
pub fn sun_share(z: f32) -> f32 {
    (-(z / SUN_SPAN).powi(4)).exp()
}

/// A mist of `d` per km and falloff `f` m, its base `b` m over the level, forward scattering.
const fn mist(d: f32, f: f32, b: f32) -> Mist {
    Mist {
        density_per_km: d,
        falloff_m: f,
        base_m: b,
        g: 0.6,
    }
}

/// The sky's media at their peaks: the haze's strength (1 physical), the mist (none off), the
/// mist the scene starts with when `--mist` is not given (the row names a mist that differs
/// from it), and the scene's level the mist's base stands on (world voxel z: the ruins' first
/// lake's water, else the hills' base). The default is the outdoor hills': haze x1000 and the
/// dawn mist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    pub haze: f32,
    pub mist: Option<MistPick>,
    pub source_mist: Option<MistPick>,
    pub level_z: f32,
}

impl Default for Media {
    fn default() -> Self {
        Self {
            haze: HAZE_PEAK,
            mist: Some(DAWN),
            source_mist: Some(DAWN),
            level_z: crate::outdoor::BASE_Z as f32,
        }
    }
}

impl Media {
    /// `sky` with these media, its altitude 0 at voxel z `sky.altitude_zero_z`, each pick
    /// scaled by the sun's [`sun_share`] `f`: the haze `1 + (S - 1) f`, the mist's density
    /// `D f`.
    pub fn on(&self, sky: Sky) -> Sky {
        let f = sun_share(sky.sun.direction[2]);
        let level_m = (self.level_z - sky.altitude_zero_z) * svet_world::World::DEFAULT_VOXEL_SIZE;
        let mist = self.mist.map_or(Mist::default(), |(_, m)| Mist {
            density_per_km: m.density_per_km * f,
            base_m: sky.base_altitude_m + level_m + m.base_m,
            ..m
        });
        Sky {
            haze: 1.0 + (self.haze - 1.0) * f,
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
}

/// The `aerial` entry's word: `aerial off`, `aerial on`, or the haze past physical with,
/// under a sky, the share of its pick the sun at zenith cosine `sun_z` leaves, `haze x1000 at
/// 0.99`.
pub fn aerial_word(on: bool, haze: f32, sun_z: Option<f32>) -> String {
    match (on, haze, sun_z) {
        (false, _, _) => "aerial off".to_owned(),
        (true, 1.0, _) => "aerial on".to_owned(),
        (true, h, None) => format!("haze x{h}"),
        (true, h, Some(z)) => format!("haze x{h} at {:.2}", sun_share(z)),
    }
}

/// The `mist` entry's word: `mist off`, `mist dawn 30/km 8 m`, or with no name and a base
/// off the level `mist 25/km 4 m +2 m`; under a sky the share as [`aerial_word`]'s, `mist
/// dawn 30/km 8 m at 0.99`.
pub fn mist_word(m: Option<MistPick>, sun_z: Option<f32>) -> String {
    let Some((name, m)) = m else {
        return "mist off".to_owned();
    };
    let mut s = format!("mist {name} {}/km {} m", m.density_per_km, m.falloff_m).replace("  ", " ");
    if m.base_m != 0.0 {
        let _ = write!(s, " {:+} m", m.base_m);
    }
    if let Some(z) = sun_z {
        let _ = write!(s, " at {:.2}", sun_share(z));
    }
    s
}

/// The `aerial` entry's step: a haze past physical to `aerial on`, on to off, off to
/// [`HAZE_PEAK`].
pub fn next_aerial(on: &mut bool, haze: &mut f32) {
    (*on, *haze) = match (*on, *haze == 1.0) {
        (true, false) => (true, 1.0),
        (true, true) => (false, 1.0),
        (false, _) => (true, HAZE_PEAK),
    };
}

/// The `mist` entry's step: a mist to off, off to [`DAWN`].
pub fn next_mist(m: &mut Option<MistPick>) {
    *m = if m.is_some() { None } else { Some(DAWN) };
}

/// `--mist off|dawn|D,F[,B]`: none, the dawn mist, or a density per km, a falloff in metres
/// and a base in metres over the scene's level (0 by default); `None` for anything else.
pub fn parse_mist(s: &str) -> Option<Option<MistPick>> {
    match s {
        "off" => return Some(None),
        "dawn" => return Some(Some(DAWN)),
        _ => {}
    }
    let v: Vec<f32> = s
        .split(',')
        .map(|x| x.parse().ok())
        .collect::<Option<_>>()?;
    match v[..] {
        [d, f] | [d, f, _] if d > 0.0 && f > 0.0 => {
            Some(Some(("", mist(d, f, v.get(2).copied().unwrap_or(0.0)))))
        }
        _ => None,
    }
}

/// Appends the lighting row's media words where they differ from the defaults (haze x1000 and
/// the source's mist, on), each entry's word ([`aerial_word`], [`mist_word`]):
/// `aerial off, ` while off (the mist goes with it), else the haze that is not its pick and the
/// mist that is not the source's, with their share under a sky at `sun_z`. The defaults write
/// nothing: the start-up banner has no row to spare.
pub fn write_media_words(out: &mut String, on: bool, media: &Media, sun_z: Option<f32>) {
    if !on {
        out.push_str("aerial off, ");
        return;
    }
    if media.haze != HAZE_PEAK {
        let _ = write!(out, "{}, ", aerial_word(on, media.haze, sun_z));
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
    /// on`, `aerial off` (the mist goes with it) and `haze x1000 at 0.94`, the `mist` entry
    /// `mist off` and `mist dawn 30/km 8 m at 0.94`; the row names each step that is not a
    /// default. `--aerial 300` starts at `haze x300 at 0.94`, `--mist 25,4,2` at `mist 25/km 4
    /// m +2 m at 0.94`; 0, a lone number and `lake` are refused.
    #[test]
    fn the_media_entries_name_their_mode() {
        let modes = |a: &[&str]| {
            let mut v = vec!["--source", "outdoor", "--sun", "10,180"];
            v.extend_from_slice(a);
            parse_args_from(argv(&v)).expect("parses").start_modes(0.0)
        };
        let mut m = modes(&[]);
        let row = m.row(HudRow::Lighting);
        assert!(!row.contains("aerial") && !row.contains("haze") && !row.contains("mist"));
        let entry = |name| {
            crate::toggles::TOGGLES
                .iter()
                .find(|t| t.name == name)
                .expect("the entry")
        };
        let steps: [(&str, &str, &[&str], &[&str]); 5] = [
            ("aerial", "aerial on", &["aerial on, "], &["haze", "mist"]),
            ("aerial", "aerial off", &["aerial off, "], &["haze", "mist"]),
            (
                "aerial",
                "haze x1000 at 0.94",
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
        let row = modes(&["--aerial", "300", "--mist", "25,4,2"]).row(HudRow::Lighting);
        assert!(
            row.contains("haze x300 at 0.94, mist 25/km 4 m +2 m at 0.94, "),
            "{row}"
        );
        for bad in [
            ["--mist", "0,4"],
            ["--mist", "30"],
            ["--aerial", "0"],
            ["--mist", "lake"],
        ] {
            assert!(parse_args_from(argv(&bad)).is_err(), "{bad:?}");
        }
    }

    /// The share the sun leaves the media, `exp(-(z / 0.35)^4)`: 1 on the horizon, `exp(-1)`
    /// at 0.35 above and under it, under 1e-6 at 0.7. The defaults at full share (z 0) are haze
    /// 1000 and 30 per km; at 0.7 the haze is within 1e-3 of physical and the mist under 1e-4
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
        assert_eq!(dawn.haze, 1000.0);
        assert_eq!(dawn.mist.density_per_km, 30.0);
        assert!((noon.haze - 1.0).abs() < 1e-3, "{}", noon.haze);
        assert!(
            noon.mist.density_per_km < 1e-4,
            "{}",
            noon.mist.density_per_km
        );
    }
}
