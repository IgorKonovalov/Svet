//! Dry-land tropical flora, coastal shore boulders and bleached driftwood [`Item`] builders
//! (`z > SEA_LEVEL_Z` only), delegating to `apps/flora` (ADR-0141, Plan 0183, Plan 0199, Plan 0200).

use flora::Habit;
use flora::driftwood::{DriftwoodKind, DriftwoodOverrides, DriftwoodRows, grow_driftwood};
use flora::palm::{PalmOverrides, PalmRows, grow_coconut_palm, grow_littoral_scrub};
use flora::rocks::{RockKind, RockOverrides, RockRows, grow_rock};
use svet_world::plant::Item;

use crate::bathymetry::Rows;

/// Number of majestic leaning coconut palm variants shared via `(Arc<Prefab>, Rot)`.
pub const PALM_VARIANTS: usize = 8;
/// Number of lush `1.5–3.5 m` coastal littoral scrub variants shared via `(Arc<Prefab>, Rot)`.
pub const SCRUB_VARIANTS: usize = 6;
/// Number of dry beach-berm coastal boulder and bleached driftwood variants (`3` + `3`).
pub const SHORE_VARIANTS: usize = 6;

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

/// Builds [`SHORE_VARIANTS`] dry beach-berm coastal shore boulders (`0..3`) and resting bleached
/// driftwood logs/root-butts (`3..6`) strictly at local `z >= 0` (`z > SEA_LEVEL_Z` on motu
/// berms, Plan 0200 Phase 2).
pub fn build_shore_boulders_and_driftwood(seed: u64, rows: &Rows) -> Vec<Item> {
    let rrows = RockRows {
        primary: rows.limestone,
        band: rows.limestone,
        moss: rows.scrub,
    };
    let drows = DriftwoodRows {
        outer: rows.limestone,
        inner: rows.palm_bark,
    };
    let mut items = Vec::with_capacity(SHORE_VARIANTS);
    for v in 0..3 {
        let mut it = grow_rock(
            RockKind::ShoreBoulder,
            seed ^ 0xA701_5001,
            v,
            rrows,
            RockOverrides {
                radius: Some(6 + v as u32 * 2),
                ..Default::default()
            },
        )
        .item;
        it.weight = 3;
        items.push(it);
    }
    for v in 0..3 {
        let kind = if v < 2 {
            DriftwoodKind::BleachedLog
        } else {
            DriftwoodKind::RootButt
        };
        let mut it = grow_driftwood(
            kind,
            seed ^ 0xA701_5002,
            v,
            drows,
            DriftwoodOverrides {
                length: Some(22 + v as u32 * 5),
                ..Default::default()
            },
        )
        .item;
        it.weight = 2;
        items.push(it);
    }
    items
}
