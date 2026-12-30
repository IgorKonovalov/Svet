//! Near-camera cosmetic sub-voxel canopy leaf fringes, hanging vines and `Rich` shadow dapple
//! setting (`ADR-0129`, `Plan 0174`).

/// Near-camera cosmetic `2.5 cm` (`4x`) sub-voxel canopy leaf fringes, hanging vine/moss strands
/// and `Profile::Rich` macro-mask sun dapple shadows (`ADR-0129`, `Plan 0174`).
///
/// Shares [`crate::settings::Grass`]'s fixed toroidal `<= 26 MiB` GPU sub-brick pool at `+0 B`
/// VRAM and `0.00 ms` CPU chunk-generation overhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FoliageDetail {
    /// Canopy leaf fringes, hanging vines and dapple shadows disabled.
    Off,
    /// Primary-ray `2.5 cm` 6-face leaf fringes and hanging vine/moss strands (`10 cm` shadows).
    #[default]
    Fringes,
    /// Primary-ray fringes and hanging vines plus `4^3` sub-brick macro-mask near shadow dapple.
    RichDapple,
}

impl FoliageDetail {
    /// Every arm, in the order the menu and live toggle cycle them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Fringes, Self::RichDapple];

    /// The lower-case CLI and settings-file name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Fringes => "fringes",
            Self::RichDapple => "rich-dapple",
        }
    }

    /// Parses [`FoliageDetail::name`] (also accepting `"on"` as an alias for [`Self::Fringes`],
    /// and `"dapple"` / `"rich"` as aliases for [`Self::RichDapple`]).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Self::Off),
            "fringes" | "on" => Some(Self::Fringes),
            "rich-dapple" | "dapple" | "rich" => Some(Self::RichDapple),
            _ => None,
        }
    }

    /// The next arm in cycle order (`Off -> Fringes -> RichDapple -> Off`).
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Fringes,
            Self::Fringes => Self::RichDapple,
            Self::RichDapple => Self::Off,
        }
    }

    /// Whether cosmetic sub-voxel leaf fringes and hanging vines are enabled.
    pub const fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether `Profile::Rich` `4^3` macro-mask near shadow dapple is enabled.
    pub const fn shadow_dapple(self) -> bool {
        matches!(self, Self::RichDapple)
    }
}
