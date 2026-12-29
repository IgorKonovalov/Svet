//! Endless streamed seven-hue crystal cavern (`--source crystals`, Plan 0167).
//!
//! Pure integer world generation (`i64`/`u128` only, zero floats) across [`prism`], [`habits`]
//! and [`source`], so every chunk generates identically on any thread, in any order, and on any
//! platform. Uses the dedicated [`palette::crystals_materials`] table: dark fractured host
//! rock at [`ROCK`], seven whole glowing crystal rows ([`CRYSTAL`]..=[`SAPPHIRE`], rows
//! `5..=11`), and seven paired `TRANSLUCENT` whole crystal rows
//! ([`CRYSTAL_SHEATH`]..=[`SAPPHIRE_SHEATH`], rows `12..=18`).
//!
//! Crystal growth follows non-uniform Naica *Cueva de los Cristales* hydrothermal
//! mineralization: a low-frequency 3D mineralization vein field separates completely bare dark
//! fractured host-rock fault tunnels (`0` crystals) from rich cathedral chambers holding
//! interlocking multi-beam sprays (`2–4` crisscrossing mega-beams) anchored in dense basal
//! cauliflower rosette beds and chunky tabular crust shelves — never isolated single sticks.
//! Within each cluster of hue `H`, whole glowing prisms (`H`) and whole transparent twin prisms
//! (`sheath_of(H)`) of the same color grow side-by-side out of shared roots.

mod habits;
pub mod palette;
mod prism;
mod source;

#[cfg(test)]
mod tests;

use svet_world::{MaterialId, VoxelCoord};

use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

pub use source::CrystalCaveSource;

/// All seven glowing inner crystal core material rows (`5..=11`), in table order.
pub const CRYSTAL_HUES: [MaterialId; 7] = [CRYSTAL, AMETHYST, EMBER, JADE, CITRINE, ROSE, SAPPHIRE];

/// Paired `TRANSLUCENT` faceted outer crystal sheath material rows (`12..=18`), matching
/// [`CRYSTAL_HUES`] one-for-one in `crystals_materials()`.
pub const CRYSTAL_SHEATH: MaterialId = SAPPHIRE + 1;
pub const AMETHYST_SHEATH: MaterialId = SAPPHIRE + 2;
pub const EMBER_SHEATH: MaterialId = SAPPHIRE + 3;
pub const JADE_SHEATH: MaterialId = SAPPHIRE + 4;
pub const CITRINE_SHEATH: MaterialId = SAPPHIRE + 5;
pub const ROSE_SHEATH: MaterialId = SAPPHIRE + 6;
pub const SAPPHIRE_SHEATH: MaterialId = SAPPHIRE + 7;

/// All seven `TRANSLUCENT` outer crystal sheath rows (`12..=18`), in [`CRYSTAL_HUES`] order.
pub const CRYSTAL_SHEATHS: [MaterialId; 7] = [
    CRYSTAL_SHEATH,
    AMETHYST_SHEATH,
    EMBER_SHEATH,
    JADE_SHEATH,
    CITRINE_SHEATH,
    ROSE_SHEATH,
    SAPPHIRE_SHEATH,
];

/// Spawn voxel in the crystal cavern atrium (matches `cave::UNBOUNDED_SPAWN`).
pub const SPAWN: VoxelCoord = VoxelCoord([32, 32, 32]);

/// Whether `m` is one of the seven glowing inner crystal core rows (`5..=11`).
pub const fn is_crystal_core(m: MaterialId) -> bool {
    m >= CRYSTAL && m <= SAPPHIRE
}

/// Whether `m` is one of the seven `TRANSLUCENT` outer crystal sheath rows (`12..=18`).
pub const fn is_crystal_sheath(m: MaterialId) -> bool {
    m >= CRYSTAL_SHEATH && m <= SAPPHIRE_SHEATH
}

/// Whether `m` is either a crystal core (`5..=11`) or a translucent crystal sheath (`12..=18`).
pub const fn is_crystal_material(m: MaterialId) -> bool {
    is_crystal_core(m) || is_crystal_sheath(m)
}

/// Returns the paired `TRANSLUCENT` outer sheath row for a glowing core row `core` (`5..=11`),
/// or `core` unchanged for non-crystal rows such as `ROCK`.
pub const fn sheath_of(core: MaterialId) -> MaterialId {
    if is_crystal_core(core) {
        core + 7
    } else {
        core
    }
}
