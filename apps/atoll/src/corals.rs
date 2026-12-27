//! Submerged coral reef [`Item`] builders (`z < SEA_LEVEL_Z - 4` only), delegating
//! multi-plate scalloped table acropora with golden-angle branchlets, staghorn colonies,
//! brain corals, barrel sponges and reef boulders to `apps/flora` (ADR-0141, Plan 0183,
//! Plan 0199).

use flora::coral::{
    CoralRows, build_barrel_sponge, build_brain_coral, build_reef_boulder as flora_reef_boulder,
    build_staghorn as flora_staghorn, build_table_coral as flora_table_coral,
};
use svet_world::plant::Item;

use crate::bathymetry::Rows;

/// Tall coral layer max height in voxels (`<= 20`, requiring `bed_z <= -26` so every voxel sits
/// strictly at `z < SEA_LEVEL_Z - 4`).
pub const MAX_TALL_CORAL_H: i32 = flora::coral::MAX_TALL_CORAL_H;
/// Low coral layer max height in voxels (`<= 12`, requiring `bed_z <= -18` so every voxel sits
/// strictly at `z < SEA_LEVEL_Z - 4`).
pub const MAX_LOW_CORAL_H: i32 = flora::coral::MAX_LOW_CORAL_H;

fn coral_rows(rows: &Rows) -> CoralRows {
    CoralRows {
        limestone: rows.limestone,
        coral: rows.coral,
    }
}

/// Builds tall submerged coral items (`bed_z <= -26`): 3 golden-angle staghorn thickets and 2
/// coral-encrusted reef bommie boulders, each with level `1..3` `FarCopy` mips.
pub fn build_tall_corals(seed: u64, rows: &Rows) -> Vec<Item> {
    let mut items = Vec::with_capacity(5);
    for v in 0..3 {
        items.push(build_staghorn(seed, v, rows));
    }
    for v in 0..2 {
        items.push(build_reef_boulder(seed, v, rows));
    }
    items
}

/// Builds low submerged coral items (`bed_z <= -18`): 3 multi-plate scalloped table corals and
/// 3 brain coral / barrel sponge heads, each with level `1..3` `FarCopy` mips.
pub fn build_low_corals(seed: u64, rows: &Rows) -> Vec<Item> {
    let mut items = Vec::with_capacity(6);
    for v in 0..3 {
        items.push(build_table_coral(seed, v, rows));
    }
    for v in 0..3 {
        items.push(build_brain_or_sponge(seed, v, rows));
    }
    items
}

/// Golden-angle dichotomously branching staghorn coral (`14–19` voxels tall).
pub fn build_staghorn(seed: u64, variant: usize, rows: &Rows) -> Item {
    flora_staghorn(seed, variant, coral_rows(rows), None).item
}

/// Multi-plate (`2..=3` offset tiers) scalloped table acropora with golden-angle surface
/// branchlets (`< MAX_LOW_CORAL_H`).
pub fn build_table_coral(seed: u64, variant: usize, rows: &Rows) -> Item {
    flora_table_coral(seed, variant, coral_rows(rows), None).item
}

/// Grooved meandroid brain coral dome (`variant = 0, 1`) or fluted hollow-topped barrel sponge
/// (`variant = 2`).
pub fn build_brain_or_sponge(seed: u64, variant: usize, rows: &Rows) -> Item {
    if variant == 2 {
        build_barrel_sponge(seed, variant, coral_rows(rows)).item
    } else {
        build_brain_coral(seed, variant, coral_rows(rows)).item
    }
}

/// Coral-encrusted reef limestone bommie boulder (`13–17` voxels tall).
pub fn build_reef_boulder(seed: u64, variant: usize, rows: &Rows) -> Item {
    flora_reef_boulder(seed, variant, coral_rows(rows)).item
}
