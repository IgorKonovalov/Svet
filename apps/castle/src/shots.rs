//! The castle's named camera poses, for `--castle-shot` and the shot key.

use crate::{FLOOR, Site, church::NAVE_V};

/// A named camera pose in the castle, for `--castle-shot` and the shot key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastleShot {
    /// The spawn pose, facing the gate across the hall.
    Gate,
    /// In the nave before the crossing, looking west along the vault at the rose window.
    Nave,
    /// Outside the north aisle, looking at its lancets, buttresses and flyers.
    Window,
    /// In the dungeon's corridor, looking along the cells.
    Dungeon,
    /// Under the lantern, looking up at its oculus.
    Crossing,
    /// From the crossing, looking east into the choir and the apse.
    Apse,
    /// In the north aisle, looking east along its bays.
    Aisle,
    /// Outside in the ward, west of the church, looking at the west front and the lantern.
    Exterior,
}

impl CastleShot {
    pub const ALL: [Self; 8] = [
        Self::Gate,
        Self::Nave,
        Self::Window,
        Self::Dungeon,
        Self::Crossing,
        Self::Apse,
        Self::Aisle,
        Self::Exterior,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Nave => "nave",
            Self::Window => "window",
            Self::Dungeon => "dungeon",
            Self::Crossing => "crossing",
            Self::Apse => "apse",
            Self::Aisle => "aisle",
            Self::Exterior => "exterior",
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
            Self::Nave => (at([295, NAVE_V, 100]), 180, 15),
            Self::Window => (at([230, NAVE_V - 150, 100]), 90, 10),
            Self::Dungeon => (at([260, 450, FLOOR + 15]), 0, 0),
            Self::Crossing => (at([350, NAVE_V, 60]), 0, 75),
            Self::Apse => (at([360, NAVE_V, 80]), 0, 12),
            Self::Aisle => (at([165, NAVE_V - 64, 45]), 0, 5),
            Self::Exterior => (at([115, NAVE_V - 150, 150]), 50, 15),
        }
    }
}
