//! Which world a run opens: `--source` and `--room`.

/// The world a run builds; the flags that pick one (`--source`, `--level`, `--room`) exclude
/// each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    /// The streamed cave (the default), with the castle or the vault if asked.
    Cave,
    /// The bounded level.
    Level,
    /// The bounded showcase cavern.
    Showcase,
    /// The streamed outdoor hills (`flythrough::outdoor`).
    Outdoor,
    /// The streamed ruins demo world (the `ruins` crate).
    Ruins,
    /// The streamed alpine mountains with kilometre relief (the `terrain` crate, Plan 0166).
    Mountains,
    /// A closed cube of air of this edge in voxels inside 2 m of rock.
    Room(i32),
}

impl RunMode {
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

    pub(crate) fn is_mountains(self) -> bool {
        self == RunMode::Mountains
    }

    /// The world lies under an open sky: the outdoor hills, the ruins and the mountains. A sky
    /// is set and the exposure starts from the sun's unless a flag says otherwise.
    pub(crate) fn open_sky(self) -> bool {
        matches!(self, RunMode::Outdoor | RunMode::Ruins | RunMode::Mountains)
    }

    /// The world streams around the camera: the cave, the outdoor hills, the ruins and the
    /// mountains.
    pub(crate) fn streams(self) -> bool {
        matches!(
            self,
            RunMode::Cave | RunMode::Outdoor | RunMode::Ruins | RunMode::Mountains
        )
    }

    /// The `--source` value naming this world; `None` for a room.
    pub fn source_name(self) -> Option<&'static str> {
        match self {
            RunMode::Cave => Some("cave"),
            RunMode::Level => Some("level"),
            RunMode::Showcase => Some("showcase"),
            RunMode::Outdoor => Some("outdoor"),
            RunMode::Ruins => Some("ruins"),
            RunMode::Mountains => Some("mountains"),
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
