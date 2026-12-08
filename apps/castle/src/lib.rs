//! A gothic castle generated as a multi-model MagicaVoxel scene, read back through
//! `svet-assets`' parser and palette map, and placed as prefabs at a [`Site`]: in a cave's hall
//! whose floor is already air above and rock below ([`Site::HALL`]), or on open ground whose box
//! the caller clears first ([`Site::hills`], [`Site::clear_box`]). The caller owns the world
//! source the prefabs are stamped over (a `svet_world::StampedSource`).
//!
//! The castle is drawn in its own frame `(u, v, w)`, whose origin is the site's world voxel
//! [`Site::origin`] (the hall's is [`ORIGIN`]: `u = x - 132`, `v = y + 268`, `w = z - 12`),
//! with `w = 0` the first layer of air over the floor. Its box is `u` and `v` in `0..600` and
//! `w` in `-100..450`, split into [`tiles`] of at most 256 per axis (a `.vox` model's limit).
//! Each tile is a model whose voxels are palette indices: [`STONE`] to [`TORCH`] are the
//! castle's materials, [`EXPLICIT_AIR`] is air the dungeon carves, and [`PLINTH`] is the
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
mod fortress;
mod palette;
mod parts;
mod shots;
mod tiles;

pub use church::{
    ARCADE, CHURCH_HI, CHURCH_LO, CLERESTORY, NAVE_HI, NAVE_LO, Pane, ROSE_W, SPRING, TRIFORIUM,
    conch_cells, vault_underside, window_cells,
};
pub use fortress::{BARS_V, CELLS, FLOOR, GATE_TORCH_V, STAIR};
pub use palette::*;
pub use parts::{Stage, declared_indices};
pub use shots::CastleShot;
pub use tiles::{
    Tile, castle_vox, castle_vox_on, castle_vox_tiles_where, castle_vox_where, index_counts,
    model_stages, tiles,
};

use std::sync::Arc;

use svet_assets::{Unmapped, VoxFile};
use svet_world::{MaterialId, Prefab, Rot, VoxelCoord};

/// The world voxel at castle-local `(0, 0, 0)` in the cave's hall ([`Site::HALL`]).
pub const ORIGIN: [i32; 3] = [132, -268, 12];
/// The castle box's minimum corner, castle-local.
pub const BOX_LO: [i32; 3] = [0, 0, -100];
/// The castle box's exclusive maximum corner, castle-local.
pub const BOX_HI: [i32; 3] = [600, 600, 450];

/// The castle-local column of the gate's threshold: the gatehouse's outer face on the
/// passage's axis.
pub const GATE: [i32; 2] = [45, 300];
/// The castle-local column at the nave's center.
pub const NAVE_CENTER: [i32; 2] = [230, 300];

/// Where the castle stands: the world voxel of castle-local `(0, 0, 0)`, whether the box
/// above the floor is cleared to air first, whether the plinth is written as stone, and the
/// gate shot's eye.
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
}

/// The hills' site's column for the castle's local `(0, 0)`: north of the fly-through's outdoor
/// tunnel, the gate facing west.
pub const HILL_SITE: [i32; 2] = [-360, 160];
/// Voxels of clear air a cleared site leaves around the castle's box on its sides and above it:
/// 1 m.
pub const CLEAR_MARGIN: i32 = 10;
/// The hall's gate shot's eye, a world voxel: the fly-through cave's spawn pocket, facing the
/// gate across the hall.
pub const HALL_GATE_EYE: [i32; 3] = [32, 32, 32];
/// The hills' gate shot's eye, castle-local: in the cleared box's margin before the gate, 53
/// voxels from the gatehouse's face and 20 over the floor, where no tree or crest stands.
const HILL_GATE_EYE: [i32; 3] = [BOX_LO[0] - CLEAR_MARGIN + 2, GATE[1], 20];

impl Site {
    /// The cave's hall: its floor at `z = 12`, already air above and rock below; the gate shot
    /// is the cave's spawn.
    pub const HALL: Self = Self {
        origin: ORIGIN,
        clear: false,
        plinth: false,
        gate_eye: HALL_GATE_EYE,
    };

    /// On ground whose surface (the top solid voxel) at column `(x, y)` is `height(x, y)`: at
    /// [`HILL_SITE`], the floor one over the surface at the gate's threshold, the box cleared
    /// and the plinth written; the gate shot at [`HILL_GATE_EYE`], facing the gate.
    pub fn hills(height: impl Fn(i32, i32) -> i32) -> Self {
        let [x, y] = HILL_SITE;
        let origin = [x, y, height(x + GATE[0], y + GATE[1]) + 1];
        Self {
            origin,
            clear: true,
            plinth: true,
            gate_eye: [0, 1, 2].map(|k| origin[k] + HILL_GATE_EYE[k]),
        }
    }

    /// The world voxel of castle-local `l`.
    pub fn world(&self, l: [i32; 3]) -> [i32; 3] {
        [0, 1, 2].map(|k| self.origin[k] + l[k])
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

    /// The inclusive world box cleared to air: the castle's box over the floor with
    /// [`CLEAR_MARGIN`] on its sides and above; an empty box when the site clears nothing.
    pub fn clear_box(&self) -> ([i32; 3], [i32; 3]) {
        if !self.clear {
            return ([1, 1, 1], [0, 0, 0]);
        }
        let m = CLEAR_MARGIN;
        (
            self.world([BOX_LO[0] - m, BOX_LO[1] - m, 0]),
            self.world([BOX_HI[0] + m - 1, BOX_HI[1] + m - 1, BOX_HI[2] + m - 1]),
        )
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
