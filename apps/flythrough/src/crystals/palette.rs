//! Dedicated material table for `--source crystals` (`RunMode::Crystals`, Plan 0167 Phase 4).
//!
//! Starts from [`crate::showcase_materials`] rows `1..=11` (darkening `rock` to fractured
//! limestone host rock for high Naica crystal-to-vault contrast while keeping `CRYSTAL..=SAPPHIRE`
//! as the seven glowing inner crystal cores) and appends seven paired `MaterialFlags::TRANSLUCENT`
//! outer crystal sheath rows (`12..=18`). [`crate::showcase_materials`] and `RunMode::Showcase`
//! remain completely untouched.

use svet_world::{Material, MaterialFlags, MaterialId, MaterialTable};

use crate::cave::ROCK;

use super::{
    AMETHYST_SHEATH, CITRINE_SHEATH, CRYSTAL_SHEATH, EMBER_SHEATH, JADE_SHEATH, ROSE_SHEATH,
    SAPPHIRE_SHEATH,
};

/// Dedicated material table for `RunMode::Crystals`:
/// - Rows `1..=11`: `showcase_materials()` with darkened fractured limestone `rock` (`[0.32,
///   0.27, 0.24]`, roughness `0.92`) and the seven glowing opaque inner crystal core rows
///   `5..=11` (`CRYSTAL..=SAPPHIRE`).
/// - Rows `12..=18`: seven paired non-emissive `MaterialFlags::TRANSLUCENT` faceted outer
///   crystal sheaths (`crystal sheath`..=`sapphire sheath`, roughness `0.06`, opacity
///   `0.38..=0.44`) so primary rays Fresnel-reflect off flat crystal facets and attenuate
///   chromatically through varying sheath thickness into the glowing inner core.
pub fn crystals_materials() -> MaterialTable {
    let base = crate::showcase_materials();
    let mut t = MaterialTable::new();
    for (id, row) in base.rows().iter().enumerate().skip(1) {
        let mut m = row.clone();
        if id == usize::from(ROCK) {
            m.albedo = [0.32, 0.27, 0.24];
            m.roughness = 0.92;
        }
        assert_eq!(usize::from(t.push(m)), id);
    }

    let acoustic = t.get(ROCK).map_or([0.0; 3], |r| r.acoustic);
    let sheath = |name: &str, albedo: [f32; 3], opacity: f32| Material {
        albedo,
        roughness: 0.06,
        emission: [0.0; 3],
        flags: MaterialFlags::TRANSLUCENT,
        acoustic,
        opacity,
        ..Material::named(name)
    };
    let rows: [(MaterialId, Material); 7] = [
        (
            CRYSTAL_SHEATH,
            sheath("crystal sheath", [0.84, 0.95, 0.98], 0.42),
        ),
        (
            AMETHYST_SHEATH,
            sheath("amethyst sheath", [0.86, 0.72, 0.97], 0.45),
        ),
        (
            EMBER_SHEATH,
            sheath("ember sheath", [0.97, 0.64, 0.50], 0.45),
        ),
        (JADE_SHEATH, sheath("jade sheath", [0.68, 0.96, 0.78], 0.44)),
        (
            CITRINE_SHEATH,
            sheath("citrine sheath", [0.98, 0.92, 0.62], 0.44),
        ),
        (ROSE_SHEATH, sheath("rose sheath", [0.97, 0.72, 0.88], 0.44)),
        (
            SAPPHIRE_SHEATH,
            sheath("sapphire sheath", [0.68, 0.80, 0.98], 0.46),
        ),
    ];
    for (id, m) in rows {
        assert_eq!(t.push(m), id);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crystals::{CRYSTAL_HUES, CRYSTAL_SHEATHS, sheath_of};

    #[test]
    fn crystals_table_keeps_showcase_cores_and_appends_seven_translucent_sheaths() {
        let showcase = crate::showcase_materials();
        let crystals = crystals_materials();
        assert_eq!(showcase.len(), 12, "showcase_materials untouched");
        assert_eq!(crystals.len(), 19, "air + 11 base + 7 translucent sheaths");

        for &core in &CRYSTAL_HUES {
            let c_row = crystals.get(core).expect("core row");
            let s_row = showcase.get(core).expect("showcase core row");
            assert_eq!(c_row, s_row, "core row {core} matches showcase");
            assert!(
                c_row.emission.iter().any(|&e| e > 0.0),
                "core row {core} emits"
            );
            assert!(
                !c_row.flags.contains(MaterialFlags::TRANSLUCENT),
                "core row {core} is opaque"
            );

            let sid = sheath_of(core);
            assert!(CRYSTAL_SHEATHS.contains(&sid));
            let sh = crystals.get(sid).expect("sheath row");
            assert!(
                sh.flags.contains(MaterialFlags::TRANSLUCENT),
                "sheath {sid} is TRANSLUCENT"
            );
            assert!(
                !sh.flags.contains(MaterialFlags::LIQUID),
                "sheath {sid} is solid translucent, not liquid"
            );
            assert_eq!(sh.emission, [0.0; 3], "sheath {sid} non-emissive");
            assert!(
                (sh.roughness - 0.06).abs() < 1e-6,
                "sheath {sid} roughness 0.06"
            );
            assert!(
                (0.36..=0.46).contains(&sh.opacity),
                "sheath {sid} opacity {} in 0.36..=0.46",
                sh.opacity
            );
        }
    }
}
