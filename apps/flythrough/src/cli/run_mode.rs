//! Which world a run opens: `--source` and `--room`.

/// The world a run builds; the flags that pick one (`--source`, `--level`, `--room`) exclude
/// each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    /// The streamed cave (the default), with the castle or the vault if asked.
    Cave,
    /// The endless streamed seven-hue crystal cavern (`flythrough::crystals`, Plan 0167).
    Crystals,
    /// The bounded level.
    Level,
    /// The bounded showcase cavern.
    Showcase,
    /// The streamed outdoor hills (`flythrough::outdoor`).
    Outdoor,
    /// The streamed ruins demo world (the `ruins` crate).
    Ruins,
    /// The streamed tropical atoll and open ocean demo world (the `atoll` crate).
    Beach,
    /// The streamed alpine mountains with kilometre relief (the `terrain` crate, Plan 0166).
    Mountains,
    /// The streamed 5 cm Notre-Dame de Paris cathedral and Ile de la Cite site (`notre_dame`).
    NotreDame,
    /// The streamed flora & coral specimens plinth studio (`flora`, ADR-0141).
    Specimens,
    /// The streamed 1:1 Upper Khumbu Nepal Himalayas DEM world (`nepal`, Plan 0203).
    Nepal,
    /// A closed cube of air of this edge in voxels inside 2 m of rock.
    Room(i32),
}

impl RunMode {
    pub(crate) fn is_crystals(self) -> bool {
        self == RunMode::Crystals
    }

    pub(crate) fn is_level(self) -> bool {
        self == RunMode::Level
    }

    pub(crate) fn is_showcase(self) -> bool {
        self == RunMode::Showcase
    }

    pub(crate) fn is_outdoor(self) -> bool {
        self == RunMode::Outdoor
    }

    pub(crate) fn is_ruins(self) -> bool {
        self == RunMode::Ruins
    }

    pub(crate) fn is_beach(self) -> bool {
        self == RunMode::Beach
    }

    /// Default shore surf, whitecap and beach swash intensity multiplier
    /// (`RenderSettings::water_foam`, ADR-0146): `1.0` on open sea (`RunMode::Beach`), `0.0` on
    /// calm inland lakes, rivers and dry worlds unless overridden by `--water-foam` or
    /// `settings.toml`.
    pub(crate) fn default_water_foam(self) -> f32 {
        if self.is_beach() {
            svet_render::RenderSettings::default().water_foam
        } else {
            0.0
        }
    }

    pub(crate) fn is_mountains(self) -> bool {
        self == RunMode::Mountains
    }

    pub(crate) fn is_notre_dame(self) -> bool {
        self == RunMode::NotreDame
    }

    pub(crate) fn is_specimens(self) -> bool {
        self == RunMode::Specimens
    }

    pub(crate) fn is_nepal(self) -> bool {
        self == RunMode::Nepal
    }

    /// The world lies under an open sky: the outdoor hills, the ruins, the atoll beach, the
    /// mountains, Notre-Dame and the specimens studio. A sky is set and the exposure starts
    /// from the sun's unless a flag says otherwise.
    pub(crate) fn open_sky(self) -> bool {
        matches!(
            self,
            RunMode::Outdoor
                | RunMode::Ruins
                | RunMode::Beach
                | RunMode::Mountains
                | RunMode::NotreDame
                | RunMode::Specimens
                | RunMode::Nepal
        )
    }

    /// The world streams around the camera: the cave, the outdoor hills, the ruins, the atoll
    /// beach, the mountains, Notre-Dame, the specimens studio and the Nepal Himalayas.
    pub(crate) fn streams(self) -> bool {
        matches!(
            self,
            RunMode::Cave
                | RunMode::Crystals
                | RunMode::Outdoor
                | RunMode::Ruins
                | RunMode::Beach
                | RunMode::Mountains
                | RunMode::NotreDame
                | RunMode::Specimens
                | RunMode::Nepal
        )
    }

    /// The `--source` value naming this world; `None` for a room.
    pub fn source_name(self) -> Option<&'static str> {
        match self {
            RunMode::Cave => Some("cave"),
            RunMode::Crystals => Some("crystals"),
            RunMode::Level => Some("level"),
            RunMode::Showcase => Some("showcase"),
            RunMode::Outdoor => Some("outdoor"),
            RunMode::Ruins => Some("ruins"),
            RunMode::Beach => Some("beach"),
            RunMode::Mountains => Some("mountains"),
            RunMode::NotreDame => Some("notre-dame"),
            RunMode::Specimens => Some("specimens"),
            RunMode::Nepal => Some("nepal"),
            RunMode::Room(_) => None,
        }
    }

    /// The room's edge in voxels, for [`RunMode::Room`].
    pub(crate) fn room(self) -> Option<i32> {
        match self {
            RunMode::Room(edge) => Some(edge),
            _ => None,
        }
    }
}
