//! The castle's named camera poses, for `--castle-shot` and the shot key.

use crate::{FLOOR, Site, church::NAVE_V};

/// A named camera pose in the castle, for `--castle-shot` and the shot key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastleShot {
    /// The spawn pose, facing the gate across the hall.
    Gate,
    /// Inside the keep, looking west along the vault at the rose window.
    Nave,
    /// Outside, 6 m from a lancet and its buttresses.
    Window,
    /// In the dungeon's corridor, looking along the cells.
    Dungeon,
}

impl CastleShot {
    pub const ALL: [Self; 4] = [Self::Gate, Self::Nave, Self::Window, Self::Dungeon];

    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Nave => "nave",
            Self::Window => "window",
            Self::Dungeon => "dungeon",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The next shot, wrapping after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// The pose in the hall ([`CastleShot::pose_on`] at [`Site::HALL`]).
    pub fn pose(self) -> ([i32; 3], i32, i32) {
        self.pose_on(&Site::HALL)
    }

    /// The eye's world voxel at `site` (the camera sits at its centre), the yaw (0 looks along
    /// +x, 90 along +y) and the pitch (up positive), in whole degrees.
    pub fn pose_on(self, site: &Site) -> ([i32; 3], i32, i32) {
        let at = |l: [i32; 3]| site.world(l);
        match self {
            Self::Gate => (site.gate_eye, 0, 0),
            Self::Nave => (at([470, NAVE_V, 100]), 180, 12),
            Self::Window => (at([360, 160, 100]), 90, 0),
            Self::Dungeon => (at([260, 450, FLOOR + 15]), 0, 0),
        }
    }
}
