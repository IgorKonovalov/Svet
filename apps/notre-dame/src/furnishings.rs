//! Interior liturgical furnishings for Notre-Dame de Paris stamped from shared `.vox`
//! prefabs: Cavaillé-Coll Grand Organ atop the vaulted Organ Tribune Loft, `10` carved oak
//! *Stalles du Chœur* (choir stalls), High Altar, Nicolas Coustou's marble *Pietà*, gilded
//! sanctuary cross, kneeling Louis XIII & Louis XIV, `24` side-arcade gilded-bronze
//! chandeliers, carved-oak Lacordaire pulpit, Jean Touret's bronze Crossing Altar,
//! SE-pier *Vierge du Pilier* & SW-pier St. Denis, and `6` wrought-bronze votive stands
//! (`ADR-0132`, `Plan 0223 Phase 2`).

use std::sync::Arc;

use crate::plan::{
    APSE_CY, CHOIR_BAY_LEN, CHOIR_START_X, NAVE_BAY_LEN, NAVE_START_X, centerline_y,
};
use crate::sculptures::{PrefabLibrary, rot_180};
use svet_world::{Prefab, Rot, VoxelCoord};

/// Categorized liturgical furnishing placement vectors.
pub struct FurnishingGroups {
    pub organ: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub choir_stalls: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub high_altar: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub chandeliers: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub votives: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub pulpit: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub crossing_altar: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub pillar_statues: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
}

/// Builds shared `(Arc<Prefab>, VoxelCoord, Rot)` placements for Notre-Dame's interior
/// liturgical furnishings and Crossing/Sanctuary sculptures.
pub fn furnishing_placements(lib: &PrefabLibrary) -> FurnishingGroups {
    // 1. Cavaillé-Coll Grand Organ (`x in [44, 116)`, `y in [-112, +112)`, `z in [196, 396)`),
    // resting directly atop the vaulted limestone-and-oak Organ Tribune Loft (`z = 132..196`).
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
        choir_stalls.push((
            Arc::clone(&lib.choir_stall),
            VoxelCoord([x0, cy + 84, 0]),
            Rot::IDENTITY,
        ));
        choir_stalls.push((
            Arc::clone(&lib.choir_stall),
            VoxelCoord([x0, cy - 116, 0]),
            rot_180(),
        ));
    }

    // 3. High Altar, Nicolas Coustou's white Carrara marble *Pietà* & gilded sanctuary cross
    // (`x in [2136, 2208)`, `y in [-22, +90)`, `z in [0, 134)`), flanked symmetrically by
    // kneeling Louis XIV (`y in [-48, -24)`, facing North) and Louis XIII (`y in [92, 116)`,
    // facing South) fulfilling *Le Vœu de Louis XIII*.
    let high_altar = vec![
        (
            Arc::clone(&lib.high_altar_pieta),
            VoxelCoord([2136, APSE_CY - 56, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.royal_statue),
            VoxelCoord([2142, APSE_CY - 82, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.royal_statue),
            VoxelCoord([2142, APSE_CY + 58, 0]),
            rot_180(),
        ),
    ];

    // 4. `24` multi-tier gilded-bronze *couronnes de lumières* chandeliers (`14` Nave = `7` bays
    // x North/South + `10` Choir = `5` bays x North/South), suspended on vertical bronze rods
    // from the pointed side-arcade crowns (`z = 134..224`, `|two_dy| in [249, 287] subset
    // [248, 288]`), leaving the central `12 m` Nave and Choir vista 100 % unobstructed.
    let mut chandeliers = Vec::with_capacity(24);
    for bay in 0..7 {
        let x_mid = NAVE_START_X + bay * NAVE_BAY_LEN + NAVE_BAY_LEN / 2;
        for y0 in [125, -143] {
            chandeliers.push((
                Arc::clone(&lib.chandelier),
                VoxelCoord([x_mid - 9, y0, 134]),
                Rot::IDENTITY,
            ));
        }
    }
    for bay in 0..5 {
        let x_mid = CHOIR_START_X + bay * CHOIR_BAY_LEN + CHOIR_BAY_LEN / 2;
        let cy = centerline_y(x_mid);
        for y0 in [cy + 125, cy - 143] {
            chandeliers.push((
                Arc::clone(&lib.chandelier),
                VoxelCoord([x_mid - 9, y0, 134]),
                Rot::IDENTITY,
            ));
        }
    }

    // 5. Viollet-le-Duc's dark carved-oak Lacordaire Pulpit (`chaire`) with hexagonal preacher
    // drum and *abat-voix* sounding-board canopy against the South Nave Pier (`x = 856`).
    let pulpit = vec![(
        Arc::clone(&lib.pulpit),
        VoxelCoord([858, -152, 0]),
        Rot::IDENTITY,
    )];

    // 6. Jean Touret's 1989 sculpted dark-bronze Crossing Altar (`autel de la croisée`) resting
    // atop the 3-step (`z = 18`) white-and-black marble Crossing Sanctuary platform.
    let crossing_altar = vec![(
        Arc::clone(&lib.crossing_altar),
        VoxelCoord([1436, -28, 18]),
        Rot::IDENTITY,
    )];

    // 7. SE-pier 14th-century *Vierge du Pilier* (`[1524, -126, 0]`) and SW-pier St. Denis
    // (`[1292, -126, 0]`) flanking the Crossing Sanctuary approaches.
    let pillar_statues = vec![
        (
            Arc::clone(&lib.vierge_du_pilier),
            VoxelCoord([1524, -126, 0]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.st_denis),
            VoxelCoord([1292, -126, 0]),
            Rot::IDENTITY,
        ),
    ];

    // 8. `6` wrought-bronze sanctuary and choir votive candle stands (`z = 0..28`).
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

    FurnishingGroups {
        organ,
        choir_stalls,
        high_altar,
        chandeliers,
        votives,
        pulpit,
        crossing_altar,
        pillar_statues,
    }
}
