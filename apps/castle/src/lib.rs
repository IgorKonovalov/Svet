//! A gothic castle generated as a multi-model MagicaVoxel scene, read back through
//! `svet-assets`' parser and palette map, and placed as prefabs at a [`Site`]: in a cave's hall
//! whose floor is already air above and rock below ([`Site::HALL`]), or on open ground whose box
//! the caller clears first ([`Site::hills`], [`Site::clear_box`]). The caller owns the world
//! source the prefabs are stamped over (a `svet_world::StampedSource`).
//!
//! The castle is drawn in its own frame `(u, v, w)`, whose origin is the site's world voxel
//! [`Site::origin`] (the hall's is [`ORIGIN`]: `u = x - 132`, `v = y + 268`, `w = z - 12`),
//! with `w = 0` the first layer of air over the floor. The site names its [`Fortress`], the
//! church's surroundings: the hall's keeps the 600 x 600 fortress with its dungeon, its box
//! `u` and `v` in `0..600` and `w` in `-100..450`; the hills' is the crusader fortress in a
//! 1200 x 1200 box around it, the church at the same local coordinates. A box is split into
//! tiles of at most 256 per axis ([`tiles_of`]; a `.vox` model's limit). Each tile is a
//! model whose voxels are palette indices: [`STONE`] to [`WATER`] are the castle's
//! materials, [`EXPLICIT_AIR`] is air a part carves, and [`PLINTH`] is the
//! stone the castle stands on, under the whole footprint below the floor where no other part
//! claims a voxel. Above the floor index 0 is "leave the world alone" (the hall is already
//! air, the hills' box is cleared); a site whose ground is already rock leaves the plinth to it
//! ([`Site::plinth`]).
//!
//! Every voxel's index is a pure integer function of its coordinate: a list of parts
//! ([`parts`]), each a box and a rule, evaluated in order with the last part that claims a
//! voxel winning. The file lists tiles in [`tiles`] order and each tile's voxels with `x`
//! fastest, so the bytes are the same however many threads build the tiles. Nothing here uses
//! floating point.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

mod church;
mod dressing;
mod fortress;
mod hall;
mod palette;
mod parts;
mod shots;
mod tiles;

pub use church::{
    ARCADE, CHURCH_HI, CHURCH_LO, CLERESTORY, NAVE_HI, NAVE_LO, Pane, ROSE_W, SPRING, TRIFORIUM,
    conch_cells, vault_underside, window_cells,
};
pub use dressing::{BrazierAnchor, BrazierKind, brazier_anchors};
pub use fortress::{
    INNER, OUTER, OUTER_GATE, RAMP, RAMP_RISE, inner_wall, inside_outer_wall, ramp_top,
};
pub use hall::{BARS_V, CELLS, FLOOR, GATE_TORCH_V, STAIR};
pub use palette::*;
pub use parts::{Stage, declared_indices, part_files};
pub use shots::CastleShot;
pub use tiles::{
    Tile, castle_vox, castle_vox_on, castle_vox_tiles_where, castle_vox_where,
    fortress_vox_tiles_where, fortress_vox_where, index_counts, indices_in, model_stages, tiles,
    tiles_of,
};

use std::sync::Arc;

use svet_assets::{Unmapped, VoxFile};
use svet_world::{MaterialId, Prefab, Rot, VoxelCoord};

/// The world voxel at castle-local `(0, 0, 0)` in the cave's hall ([`Site::HALL`]).
pub const ORIGIN: [i32; 3] = [132, -268, 12];
/// The hall's castle box's minimum corner, castle-local ([`Fortress::Hall`]).
pub const BOX_LO: [i32; 3] = [0, 0, -100];
/// The hall's castle box's exclusive maximum corner, castle-local.
pub const BOX_HI: [i32; 3] = [600, 600, 450];
/// The crusader fortress's box, castle-local ([`Fortress::Crusader`]): 1200 x 1200 around the
/// hall's box, the church at the same local coordinates, 64 m over the floor for the west
/// towers' spires.
pub const CRUSADER_LO: [i32; 3] = [-300, -300, -100];
pub const CRUSADER_HI: [i32; 3] = [900, 900, 640];

/// Which fortress stands around the church: the list of parts and the box a site builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fortress {
    /// The 600 x 600 fortress with the dungeon under its ward, in the cave's hall.
    Hall,
    /// The crusader fortress, 1200 x 1200, on the hills.
    Crusader,
}

impl Fortress {
    /// The box's minimum corner, castle-local.
    pub fn box_lo(self) -> [i32; 3] {
        match self {
            Self::Hall => BOX_LO,
            Self::Crusader => CRUSADER_LO,
        }
    }

    /// The box's exclusive maximum corner, castle-local.
    pub fn box_hi(self) -> [i32; 3] {
        match self {
            Self::Hall => BOX_HI,
            Self::Crusader => CRUSADER_HI,
        }
    }
}

/// The castle-local column of the gate's threshold: the gatehouse's outer face on the
/// passage's axis.
pub const GATE: [i32; 2] = [45, 300];
/// The castle-local column at the nave's center.
pub const NAVE_CENTER: [i32; 2] = [230, 300];

/// Where the castle stands: the world voxel of castle-local `(0, 0, 0)`, whether the box
/// above the floor is cleared to air first, whether the plinth is written as stone, the gate
/// shot's eye, and the fortress built there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub origin: [i32; 3],
    /// The box over the floor, [`CLEAR_MARGIN`] wider on each side and above, is cleared to
    /// air before the castle is stamped.
    pub clear: bool,
    /// [`PLINTH`] is written as castle stone; else it leaves the ground's voxels.
    pub plinth: bool,
    /// The gate shot's eye voxel.
    pub gate_eye: [i32; 3],
    /// The fortress around the church: its parts and its box.
    pub fortress: Fortress,
}

/// The hills' site's column for the castle's local `(0, 0)`: north of the fly-through's outdoor
/// tunnel, the gates facing west.
pub const HILL_SITE: [i32; 2] = [-280, 680];
/// Voxels of clear air a cleared site leaves around the castle's box on its sides and above it:
/// 1 m.
pub const CLEAR_MARGIN: i32 = 10;
/// Extra vertical clearance above the crusader fortress's box so tall trees standing on high
/// rim hills (up to ~675 voxels over the floor) never leave floating canopy tops above
/// [`Site::clear_box`].
pub const CLEAR_CEILING_EXTRA: i32 = 300;
/// The clear box's bank on the hills ([`Site::clear_bank`]): the hill's highest over the
/// floor at the site's edge (9.8 m) is left as a slope reaching 10 m in, which ends outside the
/// glacis's toe (14 m in from the box's side).
pub const CLEAR_BANK: i32 = 100;
/// The hall's gate shot's eye, a world voxel: the fly-through cave's spawn pocket, facing the
/// gate across the hall.
pub const HALL_GATE_EYE: [i32; 3] = [32, 32, 32];
/// The hills' gate shot's eye, castle-local: over the ramp's foot, 1.8 m over its surface,
/// looking up its first leg toward the glacis.
const HILL_GATE_EYE: [i32; 3] = [RAMP[0][0], RAMP[0][1], -RAMP_RISE + 17];

impl Site {
    /// The cave's hall: its floor at `z = 12`, already air above and rock below; the gate shot
    /// is the cave's spawn.
    pub const HALL: Self = Self {
        origin: ORIGIN,
        clear: false,
        plinth: false,
        gate_eye: HALL_GATE_EYE,
        fortress: Fortress::Hall,
    };

    /// The crusader fortress on ground whose surface (the top solid voxel) at column `(x, y)`
    /// is `height(x, y)`: at [`HILL_SITE`], the ramp's foot ([`RAMP`]) on the surface, so the
    /// floor is [`RAMP_RISE`] plus one over it; the box cleared, the ground under the outer
    /// wall filled ([`Site::fill_box`]); the gate shot at [`HILL_GATE_EYE`], up the ramp.
    pub fn hills(height: impl Fn(i32, i32) -> i32) -> Self {
        let [x, y] = HILL_SITE;
        let [fu, fv] = RAMP[0];
        let origin = [x, y, height(x + fu, y + fv) + RAMP_RISE + 1];
        Self {
            origin,
            clear: true,
            plinth: true,
            gate_eye: [0, 1, 2].map(|k| origin[k] + HILL_GATE_EYE[k]),
            fortress: Fortress::Crusader,
        }
    }

    /// The world voxel of castle-local `l`.
    pub fn world(&self, l: [i32; 3]) -> [i32; 3] {
        [0, 1, 2].map(|k| self.origin[k] + l[k])
    }

    /// World-voxel anchors for live volumetric fire plumes on this site's fortress
    /// (`brazier_anchors`, Plan 0181 Phase 2).
    pub fn brazier_world_anchors(&self) -> Vec<([i32; 3], BrazierKind, u32)> {
        brazier_anchors(self.fortress)
            .into_iter()
            .map(|a| (self.world(a.local), a.kind, a.seed))
            .collect()
    }

    /// The tiles whose box meets the world voxel box `lo..hi` (maximum exclusive).
    pub fn tiles_meeting(&self, lo: [i32; 3], hi: [i32; 3]) -> impl Fn(&Tile) -> bool + use<> {
        let o = self.origin;
        move |t| {
            (0..3).all(|k| {
                let a = o[k] + t.lo[k];
                a < hi[k] && lo[k] < a + t.size[k] as i32
            })
        }
    }

    /// The inclusive world box cleared to air: the fortress's box over the floor with
    /// [`CLEAR_MARGIN`] on its sides and above (plus [`CLEAR_CEILING_EXTRA`] on the crusader
    /// fortress so rim trees never overhang its ceiling); an empty box when the site clears
    /// nothing.
    pub fn clear_box(&self) -> ([i32; 3], [i32; 3]) {
        if !self.clear {
            return ([1, 1, 1], [0, 0, 0]);
        }
        let m = CLEAR_MARGIN;
        let top_extra = match self.fortress {
            Fortress::Crusader => CLEAR_CEILING_EXTRA,
            Fortress::Hall => 0,
        };
        let (lo, hi) = (self.fortress.box_lo(), self.fortress.box_hi());
        (
            self.world([lo[0] - m, lo[1] - m, 0]),
            self.world([hi[0] + m - 1, hi[1] + m - 1, hi[2] + m + top_extra - 1]),
        )
    }

    /// How far the clear box's sides lean back ([`CLEAR_BANK`] on a cleared crusader site, 0
    /// elsewhere): a voxel `d` in from the box's nearest side and `h` over its floor is
    /// cleared only when `h >= bank - d`, so a hill standing over the floor at the box's edge
    /// slopes down to it at one up for one in instead of standing as a cliff.
    pub fn clear_bank(&self) -> i32 {
        if self.clear && self.fortress == Fortress::Crusader {
            CLEAR_BANK
        } else {
            0
        }
    }

    /// The inclusive world box filled with castle stone before the castle is stamped: under
    /// the crusader fortress's outer wall's footprint, from the box's bottom to the floor
    /// (the parts list only the glacis and the ramp outside it); `None` for the hall, whose
    /// plinth is the hall's rock.
    pub fn fill_box(&self) -> Option<([i32; 3], [i32; 3])> {
        match self.fortress {
            Fortress::Hall => None,
            Fortress::Crusader => Some((
                self.world([OUTER[0], OUTER[0], CRUSADER_LO[2]]),
                self.world([OUTER[1] - 1, OUTER[1] - 1, -1]),
            )),
        }
    }
}

/// The tiles whose box meets the world voxel box `lo..hi` (maximum exclusive) in the hall
/// ([`Site::tiles_meeting`] at [`Site::HALL`]).
pub fn tiles_meeting(lo: [i32; 3], hi: [i32; 3]) -> impl Fn(&Tile) -> bool {
    Site::HALL.tiles_meeting(lo, hi)
}

/// The castle's placements in the hall, in the cave's table ([`castle_prefabs_on`] at
/// [`Site::HALL`] and [`MATERIAL_BASE`]).
pub fn castle_prefabs(file: &VoxFile) -> Result<Vec<(Arc<Prefab>, VoxelCoord, Rot)>, Unmapped> {
    castle_prefabs_on(file, &Site::HALL, MATERIAL_BASE)
}

/// The castle's placements at `site` in a table whose castle stone row is `stone`: each placed
/// model as a prefab through [`dungeon_map_on`] when its box lies below the floor and
/// [`above_map_from`] otherwise, at the site's origin plus the placement's minimum corner, in
/// placement order.
pub fn castle_prefabs_on(
    file: &VoxFile,
    site: &Site,
    stone: MaterialId,
) -> Result<Vec<(Arc<Prefab>, VoxelCoord, Rot)>, Unmapped> {
    let (above, dungeon) = (above_map_from(stone), dungeon_map_on(site, stone));
    file.placements()
        .into_iter()
        .map(|p| {
            let m = &file.models[p.model];
            let corner = p.min_corner(p.rot.apply_size(m.size)).0;
            let map = if corner[2] < 0 { &dungeon } else { &above };
            let prefab = map.to_prefab(m)?;
            Ok((Arc::new(prefab), VoxelCoord(site.world(corner)), p.rot))
        })
        .collect()
}

/// The bytes the kept prefabs hold in RAM ([`Prefab::bytes`]: a word per brick and 1088 per
/// brick that is not uniform).
pub fn prefab_bytes<'a>(prefabs: impl IntoIterator<Item = &'a Prefab>) -> u64 {
    prefabs.into_iter().map(|p| p.bytes() as u64).sum()
}

/// The bytes the kept prefabs would hold dense: per prefab of `n` voxels, `2 n` of material
/// and `8 * ceil(n / 64)` of mask.
pub fn dense_prefab_bytes<'a>(prefabs: impl IntoIterator<Item = &'a Prefab>) -> u64 {
    prefabs
        .into_iter()
        .map(|p| {
            let n = p.len() as u64;
            2 * n + 8 * n.div_ceil(64)
        })
        .sum()
}
