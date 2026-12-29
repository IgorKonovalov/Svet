//! Near-camera cosmetic sub-voxel meadow grass setting (`ADR-0129`, `Plan 0127`).

/// Near-camera cosmetic sub-voxel meadow grass & wildflowers (`ADR-0129`, `Plan 0127`).
///
/// Locked at `2.5 cm` (`4x`, `32^3` sub-cells per `8^3` world brick) after the Phase 2 window
/// pick (`Floor..Rich` default [`Self::On`]; `Portable` data preset [`Self::Off`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grass {
    /// Cosmetic sub-voxel grass disabled (`0 B` pool allocated, `0.00 ms` hit cost).
    Off,
    /// `2.5 cm` (`4x`, `32^3` sub-cells per `8^3` world brick) meadow tufts and wildflowers.
    #[default]
    On,
}

impl Grass {
    /// Every arm, in the order the menu and live toggle cycle them.
    pub const ALL: [Self; 2] = [Self::Off, Self::On];

    /// The lower-case CLI and settings-file name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }

    /// Parses [`Grass::name`] (also accepting `"2.5cm"` as an alias for [`Self::On`]).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Self::Off),
            "on" | "2.5cm" => Some(Self::On),
            _ => None,
        }
    }

    /// The next arm in cycle order (`Off -> On -> Off`).
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Off,
        }
    }

    /// Whether cosmetic sub-voxel grass is enabled.
    pub const fn enabled(self) -> bool {
        matches!(self, Self::On)
    }

    /// Shader uniform mode code (`0` off, `1` active `2.5 cm` `4x`).
    pub const fn mode_code(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::On => 1,
        }
    }
}
