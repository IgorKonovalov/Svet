//! Interior liturgical furnishings for Notre-Dame de Paris stamped from shared `.vox`
//! prefabs: Cavaillé-Coll Grand Organ, `10` carved oak *Stalles du Chœur* (choir stalls),
//! High Altar & Nicolas Coustou's marble *Pietà*, `12` suspended candlelit chandeliers, and
//! `6` wrought-bronze votive candle stands (`ADR-0132`, `Plan 0179 Phase 2`).

use std::sync::Arc;

use crate::plan::{
    APSE_CY, CHOIR_BAY_LEN, CHOIR_START_X, NAVE_BAY_LEN, NAVE_START_X, centerline_y,
};
use crate::sculptures::{PrefabLibrary, rot_180};
use svet_world::{Prefab, Rot, VoxelCoord};

/// Tuple of categorized liturgical furnishing placement vectors.
pub type FurnishingGroups = (
    Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
);

/// Builds shared `(Arc<Prefab>, VoxelCoord, Rot)` placements for the Cavaillé-Coll organ,
/// `10` choir stalls, high altar *Pietà*, `12` candlelit chandeliers and `6` votive stands.
pub fn furnishing_placements(lib: &PrefabLibrary) -> FurnishingGroups {
    // 1. Cavaillé-Coll Grand Organ (`x in [44, 116)`, `y in [-112, +112)`, `z in [196, 396)`):
    // rests above the ground portals (`z < 196` open) and dips below the `12.9 m` West Rose.
    let organ = vec![(
        Arc::clone(&lib.organ),
        VoxelCoord([44, -112, 196]),
        Rot::IDENTITY,
    )];

    // 2. `10` carved oak *Stalles du Chœur* (`5` North + `5` South modules, `z = 0..74 < 80`,
    // rotated `180 deg` across the bent Choir axis so both rows face inward).
    let mut choir_stalls = Vec::with_capacity(10);
    for bay in 0..5 {
        let x_mid = CHOIR_START_X + bay * CHOIR_BAY_LEN + CHOIR_BAY_LEN / 2;
        let cy = centerline_y(x_mid);
        let x0 = x_mid - 48;
        // North Choir row facing South (`-y`):
        choir_stalls.push((
            Arc::clone(&lib.choir_stall),
            VoxelCoord([x0, cy + 84, 0]),
            Rot::IDENTITY,
        ));
        // South Choir row facing North (`+y`), rotated 180 deg around `+z`:
        choir_stalls.push((
            Arc::clone(&lib.choir_stall),
            VoxelCoord([x0, cy - 116, 0]),
            rot_180(),
        ));
    }

    // 3. High Altar & Nicolas Coustou's white Carrara marble *Pietà* at the Apse chord
    // (`x in [2136, 2208)`, centered on `y = APSE_CY = 34`, `z in [0, 92)`).
    let high_altar = vec![(
        Arc::clone(&lib.high_altar_pieta),
        VoxelCoord([2136, APSE_CY - 56, 0]),
        Rot::IDENTITY,
    )];

    // 4. `12` suspended Gothic bronze & gilt candlelit chandeliers (`7` Nave + `5` Choir bays,
    // hung mid-bay at `z = 160` / `z = 152` well clear of piers and walking paths).
    let mut chandeliers = Vec::with_capacity(12);
    for bay in 0..7 {
        let x_mid = NAVE_START_X + bay * NAVE_BAY_LEN + NAVE_BAY_LEN / 2;
        chandeliers.push((
            Arc::clone(&lib.chandelier),
            VoxelCoord([x_mid - 19, -19, 160]),
            Rot::IDENTITY,
        ));
    }
    for bay in 0..5 {
        let x_mid = CHOIR_START_X + bay * CHOIR_BAY_LEN + CHOIR_BAY_LEN / 2;
        let cy = centerline_y(x_mid);
        chandeliers.push((
            Arc::clone(&lib.chandelier),
            VoxelCoord([x_mid - 19, cy - 19, 152]),
            Rot::IDENTITY,
        ));
    }

    // 5. `6` wrought-bronze sanctuary and choir votive candle stands (`z = 0..28`, flanking
    // the Choir entrance and High Altar approaches without obstructing the central aisle).
    let votives = vec![
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([1570, -76, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([1570, 52, 0]),
            rot_180(),
        ),
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([2040, APSE_CY - 76, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([2040, APSE_CY + 52, 0]),
            rot_180(),
        ),
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([2106, APSE_CY - 76, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.votive_stand),
            VoxelCoord([2106, APSE_CY + 52, 0]),
            rot_180(),
        ),
    ];

    (organ, choir_stalls, high_altar, chandeliers, votives)
}
