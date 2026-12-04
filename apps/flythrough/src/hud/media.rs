//! The outdoor media (ADR-0030): the aerial perspective (a render setting), and the distance
//! haze and the ground mist the fly-through sets on its sky, named on the lighting row while a
//! sky is on, each menu entry's banner word and the steps it takes.

use std::fmt::Write as _;
use svet_render::sky::{Mist, Sky};

/// The haze strengths the `aerial` entry steps through after `aerial on` (1, physical).
pub const HAZE_STEPS: [f32; 4] = [30.0, 100.0, 300.0, 1000.0];

/// A mist by name (empty for `--mist D,F,B`), its base over the scene's level.
pub type MistPick = (&'static str, Mist);

/// The presets, starting guesses the owner moves: a deep dawn mist and a thin lake layer.
pub const MIST_PRESETS: [MistPick; 2] = [
    ("dawn", mist(30.0, 8.0, 0.0)),
    ("lake", mist(40.0, 1.5, 0.0)),
];

/// A mist of `d` per km and falloff `f` m, its base `b` m over the level, forward scattering.
const fn mist(d: f32, f: f32, b: f32) -> Mist {
    Mist {
        density_per_km: d,
        falloff_m: f,
        base_m: b,
        g: 0.6,
    }
}

/// The sky's media: the haze's strength (1 physical), the mist (none off), and the scene's
/// level the mist's base stands on (world voxel z: the ruins' first lake's water, else the
/// hills' base).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Media {
    pub haze: f32,
    pub mist: Option<MistPick>,
    pub level_z: f32,
}

impl Default for Media {
    fn default() -> Self {
        Self {
            haze: 1.0,
            mist: None,
            level_z: crate::outdoor::BASE_Z as f32,
        }
    }
}

impl Media {
    /// `sky` with these media, its altitude 0 at voxel z `sky.altitude_zero_z`.
    pub fn on(&self, sky: Sky) -> Sky {
        let level_m = (self.level_z - sky.altitude_zero_z) * svet_world::World::DEFAULT_VOXEL_SIZE;
        let mist = self.mist.map_or(Mist::default(), |(_, m)| Mist {
            base_m: sky.base_altitude_m + level_m + m.base_m,
            ..m
        });
        Sky {
            haze: self.haze,
            mist,
            ..sky
        }
    }
}

/// The `aerial` entry's word: `aerial off`, `aerial on`, or the haze past physical, `haze
/// x300`.
pub fn aerial_word(on: bool, haze: f32) -> String {
    match (on, haze) {
        (false, _) => "aerial off".to_owned(),
        (true, 1.0) => "aerial on".to_owned(),
        (true, h) => format!("haze x{h}"),
    }
}

/// The `mist` entry's word: `mist off`, `mist dawn 30/km 8 m`, or with no name and a base
/// off the level `mist 25/km 4 m +2 m`.
pub fn mist_word(m: Option<MistPick>) -> String {
    let Some((name, m)) = m else {
        return "mist off".to_owned();
    };
    let mut s = format!("mist {name} {}/km {} m", m.density_per_km, m.falloff_m).replace("  ", " ");
    if m.base_m != 0.0 {
        let _ = write!(s, " {:+} m", m.base_m);
    }
    s
}

/// The `aerial` entry's step: off, on, then each of [`HAZE_STEPS`], then off.
pub fn next_aerial(on: &mut bool, haze: &mut f32) {
    let next = [1.0]
        .iter()
        .chain(&HAZE_STEPS)
        .skip_while(|h| *h != haze)
        .nth(1);
    (*on, *haze) = match (*on, next) {
        (true, Some(&h)) => (true, h),
        (on, _) => (!on, 1.0),
    };
}

/// The `mist` entry's step: off, each of [`MIST_PRESETS`], then off.
pub fn next_mist(m: &mut Option<MistPick>) {
    let at = MIST_PRESETS
        .iter()
        .position(|p| Some(p.0) == m.map(|q| q.0));
    *m = match at {
        None if m.is_none() => Some(MIST_PRESETS[0]),
        Some(i) => MIST_PRESETS.get(i + 1).copied(),
        None => None,
    };
}

/// `--mist off|dawn|lake|D,F[,B]`: none, a preset, or a density per km, a falloff in metres
/// and a base in metres over the scene's level (0 by default); `None` for anything else.
pub fn parse_mist(s: &str) -> Option<Option<MistPick>> {
    if s == "off" {
        return Some(None);
    }
    if let Some(p) = MIST_PRESETS.iter().find(|p| p.0 == s) {
        return Some(Some(*p));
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

/// Appends the lighting row's media words: `aerial off, ` while off, else the haze past
/// physical (`haze x300, `); the mist while on (`mist dawn 30/km 8 m, `). The defaults write
/// nothing: the start-up banner has no row to spare.
pub fn write_media_words(out: &mut String, on: bool, media: &Media) {
    if !on || media.haze != 1.0 {
        let _ = write!(out, "{}, ", aerial_word(on, media.haze));
    }
    if media.mist.is_some() {
        let _ = write!(out, "{}, ", mist_word(media.mist));
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::parse_args_from;
    use crate::hud::HudRow;
    use crate::test_support::argv;

    /// With a sky (the outdoor source), the lighting row names no medium by default. The
    /// menu's `aerial` entry steps from `aerial on` through `haze x30`, `x100`, `x300` and
    /// `x1000` to `aerial off` and on again, and the `mist` entry `mist dawn 30/km 8 m`, `mist lake 40/km
    /// 1.5 m` and off, the row naming each while not off and not physical. `--aerial 300`
    /// starts at `haze x300`, `--mist 25,4,2` at `mist 25/km 4 m +2 m`; 0 and a lone number
    /// are refused.
    #[test]
    fn the_media_entries_name_their_mode() {
        let modes = |a: &[&str]| {
            let mut v = vec!["--source", "outdoor"];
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
        for (name, words) in [
            (
                "aerial",
                &[
                    "haze x30",
                    "haze x100",
                    "haze x300",
                    "haze x1000",
                    "aerial off",
                    "aerial on",
                ][..],
            ),
            (
                "mist",
                &["mist dawn 30/km 8 m", "mist lake 40/km 1.5 m", "mist off"][..],
            ),
        ] {
            let e = entry(name);
            for w in words {
                (e.flip)(&mut m, 0.0);
                assert_eq!(&(e.get)(&m), w);
                let row = m.row(HudRow::Lighting);
                let named = row.contains(&format!("{w}, "));
                assert_eq!(named, !["aerial on", "mist off"].contains(w), "{w}: {row}");
            }
        }
        let row = modes(&["--aerial", "300", "--mist", "25,4,2"]).row(HudRow::Lighting);
        assert!(row.contains("haze x300, mist 25/km 4 m +2 m, "), "{row}");
        for bad in [["--mist", "0,4"], ["--mist", "30"], ["--aerial", "0"]] {
            assert!(parse_args_from(argv(&bad)).is_err(), "{bad:?}");
        }
    }
}
