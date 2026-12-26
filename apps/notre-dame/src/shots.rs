//! Named camera viewpoints for `--source notre-dame` in `5 cm` integer voxel coordinates.
//!
//! `+x` points East along the liturgical nave axis (`x = 0` at the West Front threshold),
//! `+y` points North toward the Grand Bras and Right Bank, `-y` points South toward the
//! Petit Bras and Left Bank, and `z = 0` is the first air layer above the nave floor
//! (`PARVIS_Z = -6` on the Parvis, `SEINE_WATER_Z = -110` on the Seine).

/// Named shots available on `--source notre-dame` in Phase 1 (extended in Phase 3 with
/// interior and tower shots).
pub const SHOT_NAMES: [&str; 3] = ["parvis", "quai", "skyline"];

/// A named camera viewpoint in `5 cm` integer voxels: eye position and look-at target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    pub name: &'static str,
    pub eye: [i32; 3],
    pub target: [i32; 3],
}

/// Resolves a named camera viewpoint from [`SHOT_NAMES`].
pub fn shot(name: &str) -> Option<Shot> {
    let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
    Some(match name {
        // Western Parvis looking east-southeast: frames Parvis cobblestones, the cathedral
        // West Front, Petit Bras Seine water, Pont au Double and Left Bank Mansard roofs.
        "parvis" => Shot {
            name,
            eye: [-1240, -480, 124],
            target: [60, -140, 440],
        },
        // Left Bank Quai de Montebello overlook looking north-east across the Petit Bras,
        // Pont au Double and south quay wall toward Notre-Dame.
        "quai" => Shot {
            name,
            eye: [-680, -1820, 56],
            target: [720, -120, 360],
        },
        // High south-west aerial panorama across Ile de la Cite, both Seine arms, four
        // bridges, Parvis, Square Jean-XXIII and Left/Right Bank urban massing.
        "skyline" => Shot {
            name,
            eye: [-2800, -2500, 1580],
            target: [880, 120, 220],
        },
        _ => return None,
    })
}
