//! The castle's palette: the indices its parts write, the colours the `.vox` carries, the
//! material rows each index takes, and the maps from index to row.

use svet_assets::{Slot, VoxMap};
use svet_world::MaterialId;

use crate::Site;

/// Palette indices of the generated `.vox`.
pub const STONE: u8 = 1;
/// Darker stone for ribs, tracery and merlons.
pub const TRIM: u8 = 2;
pub const SLATE: u8 = 3;
pub const WOOD: u8 = 4;
pub const IRON: u8 = 5;
pub const GLASS: u8 = 6;
pub const TORCH: u8 = 7;
/// Air written explicitly: the dungeon's rooms, carved out of the plinth.
pub const EXPLICIT_AIR: u8 = 8;
/// The plinth: every voxel of the footprint below the floor that no other part claims. Castle
/// stone where the site has no rock of its own ([`Site::plinth`]), else left to the ground.
pub const PLINTH: u8 = 9;

/// The castle's rows in a material table, in palette order from [`STONE`].
pub const ROW_NAMES: [&str; 7] = [
    "castle stone",
    "castle trim",
    "castle slate",
    "castle wood",
    "castle iron",
    "castle glass",
    "castle torch",
];

/// The material ids the castle's rows take, appended to the cave's table by
/// `flythrough::castle_materials`: palette index `i` in `1..=7` maps to `MATERIAL_BASE + i - 1`.
pub const MATERIAL_BASE: MaterialId = 5;

/// The material id palette index `i` (`1..=7`) maps to in the cave's table.
pub const fn material(i: u8) -> MaterialId {
    material_from(MATERIAL_BASE, i)
}

/// The material id palette index `i` (`1..=7`) maps to in a table whose castle stone row is
/// `stone`: the castle's rows follow it in palette order.
pub const fn material_from(stone: MaterialId, i: u8) -> MaterialId {
    stone + i as MaterialId - 1
}

/// The id of `table`'s castle stone row (the first of [`ROW_NAMES`]), the
/// rest of the castle's rows after it in palette order.
pub fn stone_row(table: &svet_world::MaterialTable) -> Option<MaterialId> {
    let name = ROW_NAMES[0];
    (1..table.len())
        .map(|i| i as MaterialId)
        .find(|&i| table.get(i).is_some_and(|m| m.name == name))
}

/// The palette written into the `.vox`: index 1 to 9 as the castle's colours, the rest
/// MagicaVoxel's default.
pub(crate) const PALETTE_COLORS: [[u8; 4]; 9] = [
    [140, 135, 128, 255], // stone
    [92, 89, 86, 255],    // trim
    [51, 56, 69, 255],    // slate
    [102, 69, 38, 255],   // wood
    [46, 46, 51, 255],    // iron
    [64, 90, 217, 255],   // glass
    [255, 179, 77, 255],  // torch
    [255, 0, 255, 255],   // explicit air, a colour no material has
    [128, 123, 116, 255], // plinth
];

/// The map for the tiles above the floor: index 0 leaves the hall's air alone, 1 to 7 are the
/// castle's materials. Indices 8 and 9 are left unset, so an explicit air or plinth voxel above
/// the floor is an error.
pub fn above_map() -> VoxMap {
    above_map_from(MATERIAL_BASE)
}

/// [`above_map`] in a table whose castle stone row is `stone` ([`material_from`]).
pub fn above_map_from(stone: MaterialId) -> VoxMap {
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    for i in STONE..=TORCH {
        m.set(i, Slot::Material(material_from(stone, i)));
    }
    m
}

/// The map for the dungeon's tiles in the hall: [`above_map`] with index 8 as air and the
/// plinth left to the hall's rock ([`dungeon_map_on`] at [`Site::HALL`] in the cave's table).
pub fn dungeon_map() -> VoxMap {
    dungeon_map_on(&Site::HALL, MATERIAL_BASE)
}

/// The map for the dungeon's tiles at `site`, in a table whose castle stone row is `stone`:
/// [`above_map_from`] with index 8 as air and [`PLINTH`] as castle stone when the site writes
/// its plinth, else left alone.
pub fn dungeon_map_on(site: &Site, stone: MaterialId) -> VoxMap {
    let mut m = above_map_from(stone);
    m.set(EXPLICIT_AIR, Slot::Air);
    m.set(
        PLINTH,
        if site.plinth {
            Slot::Material(stone)
        } else {
            Slot::Skip
        },
    );
    m
}
