//! Near-camera cosmetic sub-voxel meadow grass setting (`ADR-0129`, `Plan 0127`).

/// Near-camera cosmetic sub-voxel meadow grass grain (`ADR-0129`).
///
/// During `Plan 0127` Phases 1–2, both `5 cm` (`2x`, `16^3` cells/brick) and `2.5 cm` (`4x`,
/// `32^3` cells/brick) arms are exposed so the owner can compare grain, stability and cost live
/// before Phase 3 retires the unpicked arm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grass {
    /// Cosmetic sub-voxel grass disabled (`0 B` pool allocated, `0.00 ms` hit cost).
    #[default]
    Off,
    /// `5 cm` (`2x`, `16^3` sub-cells per `8^3` world brick) sub-voxel meadow blades.
    Cm5,
    /// `2.5 cm` (`4x`, `32^3` sub-cells per `8^3` world brick) sub-voxel meadow blades.
    Cm2_5,
}

impl Grass {
    /// Every grain arm, in the order the menu and live toggle cycle them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Cm5, Self::Cm2_5];

    /// The lower-case CLI and settings-file name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Cm5 => "5cm",
            Self::Cm2_5 => "2.5cm",
        }
    }

    /// Parses [`Grass::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == name)
    }

    /// The next grain arm in cycle order (`Off -> Cm5 -> Cm2_5 -> Off`).
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Cm5,
            Self::Cm5 => Self::Cm2_5,
            Self::Cm2_5 => Self::Off,
        }
    }

    /// Sub-voxels per world voxel edge (`0` off, `2` at `5 cm`, `4` at `2.5 cm`).
    pub const fn subdivisions(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Cm5 => 2,
            Self::Cm2_5 => 4,
        }
    }

    /// Shader uniform mode code (`0` off, `1` = `5 cm`, `2` = `2.5 cm`).
    pub const fn mode_code(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Cm5 => 1,
            Self::Cm2_5 => 2,
        }
    }
}
