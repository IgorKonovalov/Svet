//! The castle's palette: the indices its parts write, the colours the `.vox` carries, the
//! material rows each index takes, and the maps from index to row.

use svet_assets::{MaterialFile, Slot, VoxMap};
use svet_world::{AIR, MaterialId};

use crate::Site;

/// Palette indices of the generated `.vox`.
pub const STONE: u8 = 1;
/// Darker stone for ribs, tracery and merlons.
pub const TRIM: u8 = 2;
pub const SLATE: u8 = 3;
pub const WOOD: u8 = 4;
pub const IRON: u8 = 5;
/// The blue of the stained glass, the first of [`GLASSES`].
pub const GLASS: u8 = 6;
pub const TORCH: u8 = 7;
/// Air written explicitly: the dungeon's rooms, carved out of the plinth.
pub const EXPLICIT_AIR: u8 = 8;
/// The plinth: every voxel of the footprint below the floor that no other part claims. Castle
/// stone where the site has no rock of its own ([`Site::plinth`]), else left to the ground.
pub const PLINTH: u8 = 9;
/// The stained glass's other hues: ruby, amber, green, violet and azure.
pub const GLASS_RED: u8 = 10;
pub const GLASS_AMBER: u8 = 11;
pub const GLASS_GREEN: u8 = 12;
pub const GLASS_VIOLET: u8 = 13;
pub const GLASS_AZURE: u8 = 14;
/// A candle's flame.
pub const CANDLE: u8 = 15;
/// The apse's mosaic: its metallic gold ground (`metallic = 1.0, roughness = 0.22`) and its
/// glazed blue and red smalti figures.
pub const GOLD: u8 = 16;
pub const MOSAIC_BLUE: u8 = 17;
pub const MOSAIC_RED: u8 = 18;
/// The Cosmatesque floor's polished white marble, green and red porphyry (`roughness = 0.24`).
pub const FLOOR_WHITE: u8 = 19;
pub const FLOOR_GREEN: u8 = 20;
pub const FLOOR_RED: u8 = 21;
/// The crusader fortress's walls: limestone, and the basalt of its ablaq courses.
pub const LIMESTONE: u8 = 22;
pub const BASALT: u8 = 23;
/// A palm's trunk and its fronds.
pub const PALM_BARK: u8 = 24;
pub const PALM_FROND: u8 = 25;
/// The ashlar's two other tints, a block of the crusader's walls in one of three by its hash.
pub const LIMESTONE_PALE: u8 = 26;
pub const LIMESTONE_OCHRE: u8 = 27;
/// The banners' cloth: a red field and a white cross.
pub const CLOTH_RED: u8 = 28;
pub const CLOTH_WHITE: u8 = 29;
/// The wards' packed earth, under the paving.
pub const EARTH: u8 = 30;
/// A cypress's foliage.
pub const CYPRESS: u8 = 31;
/// The bougainvillea's flowers, hanging over the walls among its leaves (palm frond green).
pub const BLOOM: u8 = 32;
/// The cistern's water.
pub const WATER: u8 = 33;
/// Mortar-bound rubble-core fill inside thick castle walls (Plan 0194).
pub const RUBBLE_CORE: u8 = 34;
/// The last palette index with a row.
const LAST: u8 = RUBBLE_CORE;
/// The floor's three rows.
pub const FLOORS: [u8; 3] = [FLOOR_WHITE, FLOOR_GREEN, FLOOR_RED];
/// The mosaic's three rows.
pub const MOSAICS: [u8; 3] = [GOLD, MOSAIC_BLUE, MOSAIC_RED];
/// The six glass hues, each a translucent non-emitting row (ADR-0121).
pub const GLASSES: [u8; 6] = [
    GLASS,
    GLASS_RED,
    GLASS_AMBER,
    GLASS_GREEN,
    GLASS_VIOLET,
    GLASS_AZURE,
];

/// The castle's material file, in the `.rig` line grammar: one row per name of [`ROW_NAMES`],
/// in its order. A table takes the rows by name after its own (the castle's ids are found
/// through [`stone_row`]).
pub const MATERIALS: &str = include_str!("../assets/materials.txt");

/// [`MATERIALS`] parsed.
pub fn material_file() -> MaterialFile {
    MaterialFile::parse(MATERIALS).unwrap_or_else(|e| panic!("castle materials: {e}"))
}

/// The castle's rows in a material table, in their file's order; [`ROW_INDICES`] gives each
/// one's palette index.
pub const ROW_NAMES: [&str; 32] = [
    "castle stone",
    "castle trim",
    "castle slate",
    "castle wood",
    "castle iron",
    "castle glass",
    "castle torch",
    "castle glass red",
    "castle glass amber",
    "castle glass green",
    "castle glass violet",
    "castle glass azure",
    "castle candle",
    "castle gold",
    "castle mosaic blue",
    "castle mosaic red",
    "castle floor white",
    "castle floor green",
    "castle floor red",
    "castle limestone",
    "castle basalt",
    "castle palm bark",
    "castle palm frond",
    "castle limestone pale",
    "castle limestone ochre",
    "castle cloth red",
    "castle cloth white",
    "castle earth",
    "castle cypress",
    "castle bloom",
    "castle water",
    "castle rubble",
];

/// The palette index of each of [`ROW_NAMES`], in its order: [`STONE`] to [`TORCH`], then
/// [`GLASS_RED`] to [`RUBBLE_CORE`] (8 and 9 are the dungeon's air and the plinth, which have
/// no row of their own).
pub const ROW_INDICES: [u8; 32] = [
    1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29, 30, 31, 32, 33, 34,
];

/// The material ids the castle's rows take, appended to the cave's table by
/// `flythrough::castle_materials`: the row [`row_of`] palette index `i` is `MATERIAL_BASE` on.
pub const MATERIAL_BASE: MaterialId = 5;

/// The row palette index `i` takes, as its place in [`ROW_NAMES`]: [`STONE`] to [`TORCH`]
/// and [`GLASS_RED`] to [`WATER`] their own, [`PLINTH`] the stone's; `None` for air (0),
/// [`EXPLICIT_AIR`] and any index the castle does not write.
pub const fn row_of(i: u8) -> Option<usize> {
    match i {
        STONE..=TORCH => Some(i as usize - 1),
        PLINTH => Some(0),
        GLASS_RED..=LAST => Some(i as usize - 3),
        _ => None,
    }
}

/// The name of the row palette index `i` takes ([`row_of`]).
pub fn row_name(i: u8) -> Option<&'static str> {
    row_of(i).map(|r| ROW_NAMES[r])
}

/// The material id palette index `i` maps to in the cave's table ([`material_from`] at
/// [`MATERIAL_BASE`]).
pub const fn material(i: u8) -> MaterialId {
    material_from(MATERIAL_BASE, i)
}

/// The material id palette index `i` maps to in a table whose castle stone row is `stone`:
/// the castle's rows follow it in [`ROW_NAMES`]' order, and an index with no row
/// ([`row_of`]) is [`AIR`].
pub const fn material_from(stone: MaterialId, i: u8) -> MaterialId {
    match row_of(i) {
        Some(r) => stone + r as MaterialId,
        None => AIR,
    }
}

/// The id of `table`'s castle stone row (the first of [`ROW_NAMES`]), the
/// rest of the castle's rows after it in palette order.
pub fn stone_row(table: &svet_world::MaterialTable) -> Option<MaterialId> {
    let name = ROW_NAMES[0];
    (1..table.len())
        .map(|i| i as MaterialId)
        .find(|&i| table.get(i).is_some_and(|m| m.name == name))
}

/// The castle's colours of palette indices 1 to 34. A `.vox` carries those up to its list's
/// highest index ([`crate::Fortress::colors`]), the rest MagicaVoxel's default.
pub(crate) const PALETTE_COLORS: [[u8; 4]; 34] = [
    [140, 135, 128, 255], // stone
    [92, 89, 86, 255],    // trim
    [51, 56, 69, 255],    // slate
    [102, 69, 38, 255],   // wood
    [46, 46, 51, 255],    // iron
    [64, 90, 217, 255],   // glass
    [255, 179, 77, 255],  // torch
    [255, 0, 255, 255],   // explicit air, a colour no material has
    [128, 123, 116, 255], // plinth
    [204, 31, 26, 255],   // glass red
    [230, 153, 38, 255],  // glass amber
    [38, 166, 64, 255],   // glass green
    [128, 51, 204, 255],  // glass violet
    [51, 179, 217, 255],  // glass azure
    [255, 217, 128, 255], // candle
    [217, 166, 51, 255],  // gold
    [26, 51, 153, 255],   // mosaic blue
    [153, 26, 26, 255],   // mosaic red
    [217, 212, 199, 255], // floor white
    [38, 102, 64, 255],   // floor green
    [140, 38, 31, 255],   // floor red
    [199, 178, 140, 255], // limestone
    [46, 43, 41, 255],    // basalt
    [107, 82, 56, 255],   // palm bark
    [56, 107, 38, 255],   // palm frond
    [214, 199, 168, 255], // limestone pale
    [191, 148, 92, 255],  // limestone ochre
    [158, 20, 26, 255],   // cloth red
    [232, 226, 212, 255], // cloth white
    [148, 112, 74, 255],  // earth
    [28, 54, 30, 255],    // cypress
    [204, 36, 140, 255],  // bloom
    [40, 92, 112, 255],   // water
    [130, 122, 108, 255], // rubble core
];

/// The map for the tiles above the floor: index 0 leaves the hall's air alone, [`ROW_INDICES`]
/// are the castle's materials. Indices 8 and 9 are left unset, so an explicit air or plinth
/// voxel above the floor is an error.
pub fn above_map() -> VoxMap {
    above_map_from(MATERIAL_BASE)
}

/// [`above_map`] in a table whose castle stone row is `stone` ([`material_from`]).
pub fn above_map_from(stone: MaterialId) -> VoxMap {
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    for i in ROW_INDICES {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn castle_gold_iron_and_polished_floor_carry_metallic_and_roughness() {
        let file = material_file();
        let (_, gold) = file.row("castle gold").expect("castle gold");
        assert_eq!(gold.metallic, 1.0);
        assert!(gold.roughness <= 0.30, "gold roughness {}", gold.roughness);
        let (_, iron) = file.row("castle iron").expect("castle iron");
        assert!(iron.metallic >= 0.8, "iron metallic {}", iron.metallic);
        assert!(iron.roughness <= 0.40, "iron roughness {}", iron.roughness);
        for name in [
            "castle floor white",
            "castle floor green",
            "castle floor red",
        ] {
            let (_, fl) = file.row(name).expect(name);
            assert_eq!(fl.metallic, 0.0, "{name} metallic");
            assert!(fl.roughness <= 0.30, "{name} roughness {}", fl.roughness);
        }
    }
}
