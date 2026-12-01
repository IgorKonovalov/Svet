//! Which world a run opens: `--source`, `--room` and the rigs.

/// The world a run builds; the flags that pick one (`--source`, `--level`, `--room`,
/// `--thin-rig`, `--seam-rig`) exclude each other.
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
    /// A closed cube of air of this edge in voxels inside 2 m of rock.
    Room(i32),
    /// The bounded thin-feature scene.
    ThinRig,
    /// The bounded seam scene.
    SeamRig,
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

    /// The world lies under an open sky: the outdoor hills and the ruins. A sky is set and the
    /// exposure starts from the sun's unless a flag says otherwise.
    pub(crate) fn open_sky(self) -> bool {
        matches!(self, RunMode::Outdoor | RunMode::Ruins)
    }

    /// The world streams around the camera: the cave, the outdoor hills and the ruins.
    pub(crate) fn streams(self) -> bool {
        matches!(self, RunMode::Cave | RunMode::Outdoor | RunMode::Ruins)
    }

    /// The `--source` value naming this world; `None` for a room or a rig.
    pub fn source_name(self) -> Option<&'static str> {
        match self {
            RunMode::Cave => Some("cave"),
            RunMode::Level => Some("level"),
            RunMode::Showcase => Some("showcase"),
            RunMode::Outdoor => Some("outdoor"),
            RunMode::Ruins => Some("ruins"),
            RunMode::Room(_) | RunMode::ThinRig | RunMode::SeamRig => None,
        }
    }

    pub(crate) fn is_thin_rig(self) -> bool {
        self == RunMode::ThinRig
    }

    pub(crate) fn is_seam_rig(self) -> bool {
        self == RunMode::SeamRig
    }

    /// The room's edge in voxels, for [`RunMode::Room`].
    pub(crate) fn room(self) -> Option<i32> {
        match self {
            RunMode::Room(edge) => Some(edge),
            _ => None,
        }
    }
}
