//! The look presets the fly-through starts in and `N` cycles, and the light store's default
//! read and weights.

use svet_render::settings::NormalMode;

/// A named look of the window: a normal mode and the far normal. `--look` starts in one, `N` cycles them in [`LookPreset::ALL`] order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookPreset {
    pub name: &'static str,
    pub normal_mode: NormalMode,
    /// `LookSettings::far_normal`, `[0.0, 0.0]` off.
    pub far_normal: [f32; 2],
}

impl LookPreset {
    /// A preset of `mode` with the far normal off.
    const fn of(name: &'static str, normal_mode: NormalMode) -> Self {
        Self {
            name,
            normal_mode,
            far_normal: [0.0; 2],
        }
    }

    pub const FACE: Self = Self::of("face", NormalMode::Face);
    pub const GRADIENT27: Self = Self::of("gradient27", NormalMode::Gradient27);

    /// `N`'s order: face, then the diagnostic normal mode.
    pub const ALL: [Self; 2] = [Self::FACE, Self::GRADIENT27];

    /// The look the fly-through starts in without `--look`: honest cubes (ADR-0041) with the
    /// far normal at the profiles' band, `[4, 8]`
    /// (`svet_render::settings::LookSettings::DEFAULT_FAR_NORMAL`, ADR-0082). `--look face` is
    /// the same cubes with the far normal off.
    pub const DEFAULT: Self = Self {
        far_normal: svet_render::settings::LookSettings::DEFAULT_FAR_NORMAL,
        ..Self::FACE
    };

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name == name)
    }

    /// The names `--look` takes, comma-separated.
    pub fn names() -> String {
        Self::ALL.map(|p| p.name).join(", ")
    }

    /// The next preset in [`LookPreset::ALL`] order, wrapping. A preset not in the list (one
    /// with a part overridden) continues from the first of its normal mode.
    pub fn next(self) -> Self {
        let i = Self::ALL
            .iter()
            .position(|p| *p == self)
            .or_else(|| {
                Self::ALL
                    .iter()
                    .position(|p| p.normal_mode == self.normal_mode)
            })
            .unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// The far normal in words: `far normal 2..6` in face mode, the one mode that reads it, and
    /// `far normal off` in the others or with the knob off.
    pub fn far_normal_words(normal_mode: NormalMode, far_normal: [f32; 2]) -> String {
        let [lo, hi] = far_normal;
        if normal_mode == NormalMode::Face && hi > lo {
            format!("far normal {lo}..{hi}")
        } else {
            "far normal off".to_owned()
        }
    }
}

/// The lighting the fly-through's flags start from: the library's `Lighting::default()` with
/// the far light history on (every profile's, `Lighting::light_history_far`). The fly-through's
/// flag defaults and every example that renders the fly-through's image take this one base, so
/// the two cannot drift. The lamp, its bounce and the exposure stay the library's here; each
/// program settles them from its own flags.
pub fn default_lighting() -> svet_render::settings::Lighting {
    svet_render::settings::Lighting {
        light_history_far: true,
        ..svet_render::settings::Lighting::default()
    }
}
