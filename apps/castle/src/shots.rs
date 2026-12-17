//! The castle's named camera poses, for `--castle-shot` and the shot key.

use crate::{FLOOR, Fortress, RAMP, Site, church::NAVE_V, ramp_top};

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
    /// The crusader fortress's outer ward, its north-west corner, looking east along the
    /// great hall's loggia.
    Ward,
    /// On the ramp's first landing, looking up its second leg at the gate's towers.
    Ramp,
    /// On the outer wall's walk north of the gate, looking south along it.
    Wall,
    /// Under the loggia, looking east along its arcade.
    Loggia,
    /// In the outer gate's passage, looking east up the processional way between the cypresses
    /// at the inner gate, the church's west front and its spires framed in it.
    Approach,
    /// Over the outer wall's south-west corner, looking north-east across both wards at the
    /// church's spires and lantern.
    Skyline,
}

impl CastleShot {
    pub const ALL: [Self; 14] = [
        Self::Gate,
        Self::Nave,
        Self::Window,
        Self::Dungeon,
        Self::Crossing,
        Self::Apse,
        Self::Aisle,
        Self::Exterior,
        Self::Ward,
        Self::Ramp,
        Self::Wall,
        Self::Loggia,
        Self::Approach,
        Self::Skyline,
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
            Self::Ward => "ward",
            Self::Ramp => "ramp",
            Self::Wall => "wall",
            Self::Loggia => "loggia",
            Self::Approach => "approach",
            Self::Skyline => "skyline",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// The fortress whose parts the shot looks at, `None` for the church's, which both
    /// fortresses hold: the dungeon is the hall's, the ward, ramp, wall, loggia, approach and
    /// skyline the crusader's.
    pub fn fortress(self) -> Option<Fortress> {
        match self {
            Self::Dungeon => Some(Fortress::Hall),
            Self::Ward
            | Self::Ramp
            | Self::Wall
            | Self::Loggia
            | Self::Approach
            | Self::Skyline => Some(Fortress::Crusader),
            _ => None,
        }
    }

    /// Whether the shot has its parts in `fortress`.
    pub fn on(self, fortress: Fortress) -> bool {
        self.fortress().is_none_or(|f| f == fortress)
    }

    /// The next shot in `fortress`, wrapping after the last.
    pub fn next_on(self, fortress: Fortress) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        (1..=Self::ALL.len())
            .map(|k| Self::ALL[(i + k) % Self::ALL.len()])
            .find(|s| s.on(fortress))
            .unwrap_or(self)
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
            Self::Ward => (at([-100, -100, 30]), 20, 5),
            Self::Ramp => {
                let [u, v] = RAMP[1];
                (at([u, v, ramp_top(40) + 18]), 90, 10)
            }
            Self::Wall => (at([-150, 470, 118]), 270, -5),
            Self::Loggia => (at([175, -38, 20]), 0, 5),
            Self::Approach => (at([-136, 300, 18]), 0, 14),
            Self::Skyline => (at([-290, -290, 160]), 45, 12),
        }
    }
}
