//! The ruins: blocks, towers and wall runs, each a [`Structure`] whose voxels are an integer
//! rule of its hashed parameters (box, modulus and circle tests), never a stored shape.
//!
//! A block or a tower is a hollow box of walls [`Structure::wall`] voxels thick, in storeys of
//! [`STORY`] voxels; a wall run is one solid wall with a row of arches. Every wall is cut into
//! bays of [`Structure::bay`] voxels along its length. A full bay holds one opening in its
//! middle (a window, or on the ground storey of a block sometimes an arched door; an arch in a
//! wall run), at least one pier column on either side, and, on a block's upper storeys, a
//! recess of the outer layer under its window. A storey line (the first voxel of each storey
//! above the ground one) is never opened or recessed, and a one-voxel ledge runs around a
//! block or a tower there.
//!
//! The collapse removes a hashed share of the height from the top, one cut per bay: a voxel of
//! a bay stands when it is at or under the bay's cut. So every voxel of a bay reaches its
//! piers along its own row (the opening between is a rectangle or a circle, both convex along
//! a row), and a pier column stands solid from the base to the cut: nothing a structure keeps
//! hangs in the air. A ledge voxel stands when the wall voxel inside it does.
//!
//! Corners: the walls along `x` own the corner columns; the walls along `y` count their bays
//! from the same origin, so their first and last bays are short of their corner part.

use svet_world::MaterialId;
use svet_world::hash::hash3;

/// A storey's height in voxels (4 m).
pub const STORY: i32 = 40;
/// The tallest intact height a structure is drawn with, in voxels: a tower's six storeys. The
/// far field's air bound stands on it.
pub const MAX_HEIGHT: i32 = 6 * STORY;
/// The flattened border around a structure's footprint, in voxels: its ledges stand over it.
pub const FLAT_MARGIN: i32 = 2;
/// The collapse's salt.
const COLLAPSE_SALT: u64 = 0xC011_0000_0000_0000;

/// What a structure is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A hollow box of walls with window grids, 1 to 4 storeys.
    Block,
    /// A tall hollow box with a small footprint, 3 to 6 storeys.
    Tower,
    /// One wall with a row of arches along its longer side.
    Wall,
}

/// One ruin: its footprint, the ground it stands on, its size and its facade's parameters,
/// all decided by its site ([`crate::sites`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Structure {
    pub kind: Kind,
    /// The footprint's minimum column.
    pub min: [i32; 2],
    /// The footprint's size in columns.
    pub size: [i32; 2],
    /// The flattened ground's z: the structure's lowest voxel is `base + 1`.
    pub base: i32,
    /// The intact height in voxels: the highest voxel is at most `base + height`.
    pub height: i32,
    /// The wall's thickness in voxels.
    pub wall: i32,
    /// The bay's length along a wall in voxels.
    pub bay: i32,
    /// The collapse's strength, 0 (intact) to 255.
    pub collapse: u32,
    /// The structure's own hash: the doors and the bays' cuts.
    pub seed: u64,
}

impl Structure {
    /// The columns a structure may fill or flatten: its footprint grown by [`FLAT_MARGIN`],
    /// `[min, max)` per axis.
    pub fn flat_rect(&self) -> ([i32; 2], [i32; 2]) {
        (
            self.min.map(|v| v - FLAT_MARGIN),
            [0, 1].map(|k| self.min[k] + self.size[k] + FLAT_MARGIN),
        )
    }

    /// Whether column `(x, y)` is in [`Structure::flat_rect`].
    pub fn flattens(&self, x: i32, y: i32) -> bool {
        let (lo, hi) = self.flat_rect();
        x >= lo[0] && x < hi[0] && y >= lo[1] && y < hi[1]
    }

    /// The highest voxel's z the structure can reach.
    pub fn top(&self) -> i32 {
        self.base + self.height
    }

    /// The opening's margin in a bay: the pier columns on either side of it.
    fn margin(&self) -> i32 {
        match self.kind {
            Kind::Wall => (self.bay / 5).max(2),
            _ => (self.bay / 4).max(self.wall + 1),
        }
    }

    /// The cut of bay `bay` of wall `wall`: the highest z a voxel of the bay keeps.
    pub fn cut(&self, wall: i32, bay: i32) -> i32 {
        let h = hash3(self.seed ^ COLLAPSE_SALT, [wall, bay, 0]);
        let share = i64::from((h & 0xff) as u32 * self.collapse);
        // One bay in eight of a strongly collapsed structure is gone to its base.
        if self.collapse >= 128 && (h >> 8) & 7 == 0 {
            return self.base;
        }
        self.top() - (i64::from(self.height) * share / 65536) as i32
    }

    /// Whether the structure holds voxel `(x, y, z)`.
    pub fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        if z <= self.base || z > self.top() {
            return false;
        }
        let (u, v) = (x - self.min[0], y - self.min[1]);
        let [sx, sy] = self.size;
        let h = z - self.base - 1;
        let inside = u >= 0 && v >= 0 && u < sx && v < sy;
        if self.kind == Kind::Wall {
            if !inside {
                return false;
            }
            let (along, len) = if sx >= sy { (u, sx) } else { (v, sy) };
            return self.wall_voxel(0, along, len, 1, h, z);
        }
        if !inside {
            // A ledge: one column out from a side (not a corner), on a storey line above the
            // ground storey, standing when the wall voxel inside it does.
            let ledge_line = h >= STORY && h % STORY == 0;
            let out_u = u == -1 || u == sx;
            let out_v = v == -1 || v == sy;
            let beside = (out_u && v >= 0 && v < sy) || (out_v && u >= 0 && u < sx);
            return ledge_line
                && beside
                && self.solid(
                    x + i32::from(u == -1) - i32::from(u == sx),
                    y + i32::from(v == -1) - i32::from(v == sy),
                    z,
                );
        }
        let t = self.wall;
        if v < t || v >= sy - t {
            let depth = v.min(sy - 1 - v);
            return self.wall_voxel(i32::from(v >= sy - t), u, sx, depth, h, z);
        }
        if u < t || u >= sx - t {
            let depth = u.min(sx - 1 - u);
            // The walls along y stop short of the corners: their last full bay ends there.
            return self.wall_voxel(2 + i32::from(u >= sx - t), v, sy - t, depth, h, z);
        }
        false
    }

    /// The material of voxel `(x, y, z)` if the structure holds it: `rubble_core` strictly
    /// inside walls (`wall >= 3`) where every 6-neighbour is also solid (or flattened ground
    /// beneath `base + 1`), and dressed `stone` on every untouched exterior, interior, opening
    /// reveal, ledge and collapsed top face (Plan 0194).
    pub fn material(
        &self,
        x: i32,
        y: i32,
        z: i32,
        stone: MaterialId,
        rubble_core: MaterialId,
    ) -> Option<MaterialId> {
        if !self.solid(x, y, z) {
            return None;
        }
        if self.wall < 3 || z >= self.top() {
            return Some(stone);
        }
        let (u, v) = (x - self.min[0], y - self.min[1]);
        let [sx, sy] = self.size;
        if u <= 0 || v <= 0 || u >= sx - 1 || v >= sy - 1 {
            return Some(stone);
        }
        let enclosed = self.solid(x - 1, y, z)
            && self.solid(x + 1, y, z)
            && self.solid(x, y - 1, z)
            && self.solid(x, y + 1, z)
            && self.solid(x, y, z + 1)
            && (z == self.base + 1 || self.solid(x, y, z - 1));
        Some(if enclosed { rubble_core } else { stone })
    }

    /// A voxel of wall `wall` at `along` (bays from 0, the wall's full bays ending by `len`),
    /// `depth` voxels in from the outer face, `h` voxels over the base, at `z`.
    fn wall_voxel(&self, wall: i32, along: i32, len: i32, depth: i32, h: i32, z: i32) -> bool {
        let p = self.bay;
        let bay = along.div_euclid(p);
        if z > self.cut(wall, bay) {
            return false;
        }
        let off = along.rem_euclid(p);
        let m = self.margin();
        let full = (bay + 1) * p <= len;
        if !full || off < m || off >= p - m {
            return true;
        }
        let w = p - 2 * m;
        // The column's doubled offset from the opening's centre (`p` doubled).
        let du = 2 * off + 1 - p;
        let bay_hash = hash3(self.seed, [wall, bay, 1]);
        match self.kind {
            Kind::Wall => {
                let spring = self.height / 2;
                !arch(du, w, h, 0, spring)
            }
            Kind::Block | Kind::Tower => {
                let (k, hz) = (h / STORY, h % STORY);
                let door = self.kind == Kind::Block && k == 0 && bay_hash & 3 == 0;
                if door {
                    return !arch(du, w, hz, 0, STORY / 2);
                }
                let (sill, head) = (STORY / 4, STORY * 3 / 4);
                let window = hz >= sill && hz < head;
                let recess = depth == 0 && k >= 1 && hz >= 2 && hz < sill - 1;
                !(window || recess)
            }
        }
    }
}

/// Whether row `h` at doubled offset `du` from the centre is inside an arch `w` wide from `from`:
/// a rectangle up to `spring`, then a half circle of diameter `w` on it.
fn arch(du: i32, w: i32, h: i32, from: i32, spring: i32) -> bool {
    if h < from {
        return false;
    }
    if h < spring {
        return true;
    }
    let dz = 2 * (h - spring) + 1;
    du * du + dz * dz <= w * w
}
