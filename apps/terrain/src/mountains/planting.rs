//! Pure-integer alpine timberline habit zone classification and conifer mix weights for
//! [`super::MountainSource`] (Plan 0199 Phase 3).
//!
//! Lower glacial valley floors favor upright `Natural`, `Sapling` and `Ancient` subalpine
//! spruces and pines; exposed high-elevation ridges and upper timberline aprons bias strongly
//! toward `Windswept`, `DeadSnag` and `StormBroken` krummholz conifers.

use super::{LAKE_LEVEL, MountainColumn, TIMBERLINE_BASE_Z};

/// Number of alpine elevation/exposure habit mixes (`Valley`, `Subalpine`, `UpperTimberline`).
pub const TIMBERLINE_MIX_COUNT: usize = 3;

/// Vertical band below [`TIMBERLINE_BASE_Z`] classified as exposed upper timberline (voxels).
pub const UPPER_TIMBERLINE_BAND: i32 = 180;

/// Lower bound of the glacial lake shoreline elevation band (voxels strictly above [`LAKE_LEVEL`]).
pub const LAKE_SHORE_MIN_Z: i32 = LAKE_LEVEL + 1;
/// Upper bound of the glacial lake shoreline elevation band (voxels).
pub const LAKE_SHORE_MAX_Z: i32 = LAKE_LEVEL + 24;

/// Lower elevation bound for wind-clipped alpine cushions across upper timberline and tundra.
pub const ALPINE_CUSHION_MIN_Z: i32 = TIMBERLINE_BASE_Z - 260;
/// Upper elevation bound for wind-clipped alpine cushions.
pub const ALPINE_CUSHION_MAX_Z: i32 = TIMBERLINE_BASE_Z + 480;

/// Lower elevation bound for damped-bedding (`0.22x`) talus scree aprons and alpine boulders.
pub const SCREE_MIN_Z: i32 = LAKE_LEVEL + 30;
/// Upper elevation bound for damped-bedding (`0.22x`) talus scree aprons and alpine boulders.
pub const SCREE_MAX_Z: i32 = TIMBERLINE_BASE_Z + 520;

/// Alpine ground-layer zone for cushions vs damped-bedding talus scree (Plan 0200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlpineGroundZone {
    /// Wind-clipped alpine tundra cushions on exposed upper shelves.
    Cushion = 0,
    /// Damped-bedding (`0.22x`) talus scree & erratic boulder slopes.
    Scree = 1,
}

/// Classifies `col` into an alpine ground zone (`Some((zone, density))`) or `None`.
#[inline]
pub fn alpine_ground_sample(col: &MountainColumn) -> Option<(AlpineGroundZone, u16)> {
    if col.terrain <= LAKE_LEVEL {
        return None;
    }
    if (SCREE_MIN_Z..=SCREE_MAX_Z).contains(&col.terrain) && (92..=196).contains(&col.slope_q8) {
        return Some((AlpineGroundZone::Scree, 38_000));
    }
    if (ALPINE_CUSHION_MIN_Z..=ALPINE_CUSHION_MAX_Z).contains(&col.terrain) && col.slope_q8 <= 136 {
        return Some((AlpineGroundZone::Cushion, 32_000));
    }
    None
}

/// Returns shore boulder/driftwood scatter density when `col` sits inside the dry glacial
/// lake littoral shoreline belt (`LAKE_SHORE_MIN_Z..=LAKE_SHORE_MAX_Z`) on gentle banks.
#[inline]
pub fn glacial_shore_density(col: &MountainColumn) -> u16 {
    if (LAKE_SHORE_MIN_Z..=LAKE_SHORE_MAX_Z).contains(&col.terrain) && col.slope_q8 <= 96 {
        44_000
    } else {
        0
    }
}

/// Alpine conifer ecological zone derived from elevation, slope and aspect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimberZone {
    /// Sheltered glacial valley floor & lower forested aprons.
    Valley = 0,
    /// Mid-elevation subalpine slopes transitioning toward timberline.
    Subalpine = 1,
    /// Exposed upper timberline & steep wind-scoured scree margins.
    UpperTimberline = 2,
}

/// Abstract ecological habit role for timberline mix weighting (keeps `terrain` independent
/// of `apps/flora`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimberHabit {
    /// Healthy upright subalpine adult.
    Natural,
    /// Young sapling conifer.
    Sapling,
    /// Heavy old-growth conifer.
    Ancient,
    /// Wind-sculpted krummholz or flag-formed conifer.
    Windswept,
    /// Standing dead bleached conifer snag.
    DeadSnag,
    /// Storm-damaged survivor with lopped upper boughs.
    StormBroken,
}

/// Classifies `col` into [`TimberZone`] using elevation, slope and aspect (pure integer).
#[inline]
pub fn timber_zone(col: &MountainColumn) -> TimberZone {
    // North-facing shaded slopes depress effective timberline slightly; steep exposed ridges
    // push trees into wind-scoured upper-timberline form earlier.
    let eff_z = col.terrain + (col.aspect_north_q8 / 4);
    let upper_start = TIMBERLINE_BASE_Z - UPPER_TIMBERLINE_BAND;
    let mid_start = LAKE_LEVEL + (upper_start - LAKE_LEVEL) / 2;
    if eff_z >= upper_start || (eff_z >= mid_start && col.slope_q8 >= 156) {
        TimberZone::UpperTimberline
    } else if eff_z >= mid_start || col.slope_q8 >= 120 {
        TimberZone::Subalpine
    } else {
        TimberZone::Valley
    }
}

/// Mix index (`0..TIMBERLINE_MIX_COUNT`) for `PlantSurface::mix` on `col`.
#[inline]
pub fn timberline_mix_index(col: &MountainColumn) -> usize {
    timber_zone(col) as usize
}

/// Builds `[Valley, Subalpine, UpperTimberline]` per-item scatter weights for a mountain
/// conifer layer whose items carry `habits`.
pub fn timberline_mixes(habits: &[TimberHabit]) -> Vec<Vec<u16>> {
    let weight_for = |zone: TimberZone, habit: TimberHabit| -> u16 {
        match (zone, habit) {
            (TimberZone::Valley, TimberHabit::Natural) => 6,
            (TimberZone::Valley, TimberHabit::Sapling) => 4,
            (TimberZone::Valley, TimberHabit::Ancient) => 3,
            (TimberZone::Valley, TimberHabit::StormBroken) => 1,
            (TimberZone::Valley, TimberHabit::Windswept) => 1,
            (TimberZone::Valley, TimberHabit::DeadSnag) => 1,

            (TimberZone::Subalpine, TimberHabit::Natural) => 4,
            (TimberZone::Subalpine, TimberHabit::Sapling) => 3,
            (TimberZone::Subalpine, TimberHabit::Ancient) => 2,
            (TimberZone::Subalpine, TimberHabit::Windswept) => 4,
            (TimberZone::Subalpine, TimberHabit::StormBroken) => 2,
            (TimberZone::Subalpine, TimberHabit::DeadSnag) => 2,

            (TimberZone::UpperTimberline, TimberHabit::Windswept) => 9,
            (TimberZone::UpperTimberline, TimberHabit::DeadSnag) => 6,
            (TimberZone::UpperTimberline, TimberHabit::StormBroken) => 3,
            (TimberZone::UpperTimberline, TimberHabit::Ancient) => 2,
            (TimberZone::UpperTimberline, TimberHabit::Sapling) => 1,
            (TimberZone::UpperTimberline, TimberHabit::Natural) => 1,
        }
    };
    [
        TimberZone::Valley,
        TimberZone::Subalpine,
        TimberZone::UpperTimberline,
    ]
    .into_iter()
    .map(|z| habits.iter().map(|&h| weight_for(z, h)).collect())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MountainSource;

    /// Upper timberline columns map to `TimberZone::UpperTimberline` and strongly bias conifer
    /// weights toward `Windswept` and `DeadSnag` habits (> 65 % of mix weight).
    #[test]
    fn upper_timberline_biases_toward_windswept_and_dead_snag_conifers() {
        let habits = [
            TimberHabit::Natural,
            TimberHabit::Sapling,
            TimberHabit::Ancient,
            TimberHabit::Windswept,
            TimberHabit::DeadSnag,
            TimberHabit::StormBroken,
        ];
        let mixes = timberline_mixes(&habits);
        assert_eq!(mixes.len(), TIMBERLINE_MIX_COUNT);

        let valley_sum: u32 = mixes[TimberZone::Valley as usize]
            .iter()
            .map(|&w| u32::from(w))
            .sum();
        let valley_upright: u32 = mixes[TimberZone::Valley as usize][0..=2]
            .iter()
            .map(|&w| u32::from(w))
            .sum();
        assert!(
            valley_upright * 100 >= valley_sum * 75,
            "valley must favor upright Natural/Sapling/Ancient: {valley_upright}/{valley_sum}"
        );

        let upper = &mixes[TimberZone::UpperTimberline as usize];
        let upper_sum: u32 = upper.iter().map(|&w| u32::from(w)).sum();
        let upper_wind_snag = u32::from(upper[3]) + u32::from(upper[4]);
        assert!(
            upper_wind_snag * 100 >= upper_sum * 65,
            "upper timberline must bias >= 65% toward Windswept + DeadSnag: {upper_wind_snag}/{upper_sum}"
        );

        // Verify real `MountainSource` terrain produces both Valley and UpperTimberline columns.
        let src = MountainSource::standalone(1);
        let (mut valley_n, mut upper_n) = (0usize, 0usize);
        for y in (-3_200..=3_200).step_by(128) {
            for x in (-3_200..=3_200).step_by(128) {
                let col = src.column(x, y);
                if col.timber_density == 0 {
                    continue;
                }
                match timber_zone(&col) {
                    TimberZone::Valley => valley_n += 1,
                    TimberZone::UpperTimberline => upper_n += 1,
                    TimberZone::Subalpine => {}
                }
            }
        }
        assert!(
            valley_n >= 10 && upper_n >= 10,
            "expected both Valley ({valley_n}) and UpperTimberline ({upper_n}) timber columns"
        );
    }
}
