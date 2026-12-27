//! Dry-land tropical flora [`Item`] builders (`z > SEA_LEVEL_Z` only), delegating coconut
//! palms (with basal root bulb, `3..=5` dry brown hanging skirt fronds and L3 crown-retaining
//! `FarCopy` mips) and littoral coastal scrub to `apps/flora` (ADR-0141, Plan 0183, Plan 0199).

use flora::Habit;
use flora::palm::{PalmOverrides, PalmRows, grow_coconut_palm, grow_littoral_scrub};
use svet_world::plant::Item;

use crate::bathymetry::Rows;

/// Number of majestic leaning coconut palm variants shared via `(Arc<Prefab>, Rot)`.
pub const PALM_VARIANTS: usize = 8;
/// Number of lush `1.5–3.5 m` coastal littoral scrub variants shared via `(Arc<Prefab>, Rot)`.
pub const SCRUB_VARIANTS: usize = 6;

const PALM_HABITS: [Habit; PALM_VARIANTS] = [
    Habit::Natural,
    Habit::Natural,
    Habit::Windswept,
    Habit::Natural,
    Habit::Natural,
    Habit::Ancient,
    Habit::Natural,
    Habit::Windswept,
];

fn palm_rows(rows: &Rows) -> PalmRows {
    PalmRows {
        palm_bark: rows.palm_bark,
        bleached_bark: rows.limestone,
        frond_sun: rows.frond_sun,
        frond_shade: rows.frond_shade,
        dry_frond: rows.dry_frond,
        scrub: rows.scrub,
    }
}

/// Builds all [`PALM_VARIANTS`] leaning coconut palm [`Item`]s across coastal habits with
/// `3..=5` dry hanging skirt fronds and L1..L3 crown-retaining `FarCopy` mips.
pub fn build_coconut_palms(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..PALM_VARIANTS)
        .map(|v| build_coconut_palm(seed, v, rows))
        .collect()
}

/// Builds one leaning coconut palm variant (`18–29 m` tall) via [`flora::palm::grow_coconut_palm`].
pub fn build_coconut_palm(seed: u64, variant: usize, rows: &Rows) -> Item {
    let habit = PALM_HABITS[variant % PALM_VARIANTS];
    grow_coconut_palm(
        seed,
        variant,
        habit,
        palm_rows(rows),
        PalmOverrides::default(),
    )
    .item
}

/// Builds all [`SCRUB_VARIANTS`] lush `1.5–3.5 m` coastal littoral scrub [`Item`]s.
pub fn build_littoral_scrubs(seed: u64, rows: &Rows) -> Vec<Item> {
    (0..SCRUB_VARIANTS)
        .map(|v| build_littoral_scrub(seed, v, rows))
        .collect()
}

/// Builds one coastal littoral shrub thicket via [`flora::palm::grow_littoral_scrub`].
pub fn build_littoral_scrub(seed: u64, variant: usize, rows: &Rows) -> Item {
    grow_littoral_scrub(seed, variant, palm_rows(rows)).item
}
