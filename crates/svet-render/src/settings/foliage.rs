//! Near-camera cosmetic sub-voxel canopy leaf fringes, hanging vines and `Rich` shadow dapple
//! setting (`ADR-0129`, `Plan 0174`).

/// Near-camera cosmetic `2.5 cm` (`4x`) sub-voxel hanging vine/moss strands, weeping willow
/// tendrils, opt-in still canopy leaf fringes and `Profile::Rich` macro-mask sun dapple shadows
/// (`ADR-0129`, `Plan 0174`).
///
/// Shares [`crate::settings::Grass`]'s fixed toroidal `<= 26 MiB` GPU sub-brick pool at `+0 B`
/// VRAM and `0.00 ms` CPU chunk-generation overhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FoliageDetail {
    /// Hanging vines, canopy leaf fringes and dapple shadows disabled (`Portable`/`Performance`).
    Off,
    /// Ceiling-pinned overhang vine/moss strands and weeping willow tendrils while general trees
    /// keep clean `10 cm` crowns (`Floor`/`High` default; `10 cm` shadows).
    #[default]
    Vines,
    /// [`Self::Vines`] plus `4^3` sub-brick macro-mask near shadow dapple (`Rich` default).
    RichVines,
    /// [`Self::Vines`] plus opt-in still (`0` wind) 6-face broadleaf/conifer canopy leaf fringes.
    Fringes,
    /// [`Self::Fringes`] plus `4^3` sub-brick macro-mask near shadow dapple.
    RichDapple,
}

impl FoliageDetail {
    /// Every arm, in the order the menu and live toggle cycle them.
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Vines,
        Self::RichVines,
        Self::Fringes,
        Self::RichDapple,
    ];

    /// The lower-case CLI and settings-file name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Vines => "vines",
            Self::RichVines => "rich-vines",
            Self::Fringes => "fringes",
            Self::RichDapple => "rich-dapple",
        }
    }

    /// Parses [`FoliageDetail::name`] (also accepting `"on"` as an alias for [`Self::Vines`],
    /// and `"dapple"` / `"rich"` as aliases for [`Self::RichDapple`]).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Self::Off),
            "vines" | "on" => Some(Self::Vines),
            "rich-vines" => Some(Self::RichVines),
            "fringes" => Some(Self::Fringes),
            "rich-dapple" | "dapple" | "rich" => Some(Self::RichDapple),
            _ => None,
        }
    }

    /// The next arm in cycle order (`Off -> Vines -> RichVines -> Fringes -> RichDapple -> Off`).
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Vines,
            Self::Vines => Self::RichVines,
            Self::RichVines => Self::Fringes,
            Self::Fringes => Self::RichDapple,
            Self::RichDapple => Self::Off,
        }
    }

    /// Whether any cosmetic sub-voxel foliage detail (hanging vines/willows or fringes) is active.
    pub const fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether ceiling-pinned overhang vine/moss strands and weeping willow tendrils are enabled.
    pub const fn vines_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether opt-in still 6-face broadleaf/conifer canopy leaf fringes are enabled.
    pub const fn fringes_enabled(self) -> bool {
        matches!(self, Self::Fringes | Self::RichDapple)
    }

    /// Whether `Profile::Rich` `4^3` macro-mask near shadow dapple is enabled.
    pub const fn shadow_dapple(self) -> bool {
        matches!(self, Self::RichVines | Self::RichDapple)
    }
}
