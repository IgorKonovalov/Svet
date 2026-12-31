//! Material row bindings and deterministic `5 cm` running-bond Lutetian limestone ashlar
//! coursing + sheltered soffit patina (`ADR-0132`, `Plan 0222 Phase 1`).
//!
//! Restricting per-block coursing to the outer `2`-voxel (`10 cm`) masonry skin (`skin_d <= 2`)
//! keeps buried wall cores uniform `rows.ashlar` so `8 x 8 x 8` interior wall bricks collapse
//! to `Brick::Uniform` in O(1).

use crate::glass::GLASS_ROW_COUNT;
use svet_world::{MaterialId, MaterialTable};

/// Canonical named non-glass row names in [`crate::MATERIALS`] order (`192` contiguous
/// `nd-glass-000`..`nd-glass-191` `TRANSLUCENT` stained-glass rows sit between `nd-lead-came`
/// and the sculpture/furnishing rows, and Plan 0222/0223 rows append at the end).
pub const ROW_NAMES: [&str; 45] = [
    "nd-ashlar",
    "nd-trim",
    "nd-plinth",
    "nd-cobble",
    "nd-quay",
    "nd-slate",
    "nd-park",
    "nd-water",
    "nd-oak-beam",
    "nd-oak-timber",
    "nd-oak-plank",
    "nd-lead-plate",
    "nd-lead-batten",
    "nd-lead-crest",
    "nd-gilt",
    "nd-lead-came",
    "nd-verdigris",
    "nd-verdigris-dark",
    "nd-bronze",
    "nd-organ-pipe",
    "nd-choir-oak",
    "nd-marble",
    "nd-wax",
    "nd-candle-flame",
    "nd-velvet",
    "nd-bark",
    "nd-bark-dark",
    "nd-leaf-1",
    "nd-leaf-2",
    "nd-leaf-3",
    "nd-willow-1",
    "nd-willow-2",
    "nd-willow-3",
    "nd-ashlar-warm",
    "nd-ashlar-pale",
    "nd-ashlar-weathered",
    "nd-soffit-patina",
    "nd-iron",
    "nd-boxwood",
    "nd-autumn-1",
    "nd-autumn-2",
    "nd-marble-black",
    "nd-polychrome-blue",
    "nd-uplight-amber",
    "nd-facade-flood",
];

/// Resolved [`MaterialId`] handles for [`crate::NotreDameSource`] inside a [`MaterialTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    pub ashlar: MaterialId,
    pub trim: MaterialId,
    pub plinth: MaterialId,
    pub cobble: MaterialId,
    pub quay: MaterialId,
    pub slate: MaterialId,
    pub park: MaterialId,
    pub water: MaterialId,
    pub oak_beam: MaterialId,
    pub oak_timber: MaterialId,
    pub oak_plank: MaterialId,
    pub lead_plate: MaterialId,
    pub lead_batten: MaterialId,
    pub lead_crest: MaterialId,
    pub gilt: MaterialId,
    pub lead_came: MaterialId,
    pub verdigris: MaterialId,
    pub verdigris_dark: MaterialId,
    pub bronze: MaterialId,
    pub organ_pipe: MaterialId,
    pub choir_oak: MaterialId,
    pub marble: MaterialId,
    pub wax: MaterialId,
    pub candle_flame: MaterialId,
    pub velvet: MaterialId,
    pub bark: MaterialId,
    pub bark_dark: MaterialId,
    pub leaf_1: MaterialId,
    pub leaf_2: MaterialId,
    pub leaf_3: MaterialId,
    pub willow_1: MaterialId,
    pub willow_2: MaterialId,
    pub willow_3: MaterialId,
    pub ashlar_warm: MaterialId,
    pub ashlar_pale: MaterialId,
    pub ashlar_weathered: MaterialId,
    pub soffit_patina: MaterialId,
    pub iron: MaterialId,
    pub boxwood: MaterialId,
    pub autumn_1: MaterialId,
    pub autumn_2: MaterialId,
    pub marble_black: MaterialId,
    pub polychrome_blue: MaterialId,
    pub uplight_amber: MaterialId,
    pub facade_flood: MaterialId,
    /// First [`MaterialId`] of `192` contiguous `TRANSLUCENT` stained-glass rows (`nd-glass-000`..`nd-glass-191`).
    pub glass_base: MaterialId,
}

impl Rows {
    /// Returns the [`MaterialId`] for stained-glass palette index `idx` (`0..192`).
    #[inline]
    pub const fn glass(self, idx: u8) -> MaterialId {
        self.glass_base + idx as MaterialId
    }

    /// Returns true if `m` is any Lutetian limestone or structural masonry row.
    #[inline]
    pub const fn is_stone(self, m: MaterialId) -> bool {
        m == self.ashlar
            || m == self.ashlar_warm
            || m == self.ashlar_pale
            || m == self.ashlar_weathered
            || m == self.soffit_patina
            || m == self.trim
            || m == self.plinth
    }

    /// Resolves every row of [`ROW_NAMES`] and all `192` contiguous `nd-glass-NNN` rows in `table`.
    pub fn from_table(table: &MaterialTable) -> Result<Self, String> {
        let find = |name: &str| -> Result<MaterialId, String> {
            (1..table.len())
                .map(|i| i as MaterialId)
                .find(|&id| table.get(id).is_some_and(|m| m.name == name))
                .ok_or_else(|| format!("notre-dame: missing material row `{name}`"))
        };
        let glass_base = find("nd-glass-000")?;
        for idx in 1..GLASS_ROW_COUNT {
            let expected = format!("nd-glass-{idx:03}");
            let id = glass_base + idx as MaterialId;
            let got = table.get(id).map(|m| m.name.as_str());
            if got != Some(expected.as_str()) {
                return Err(format!(
                    "notre-dame: stained-glass rows must be contiguous (`{expected}` expected at id {id}, found {got:?})"
                ));
            }
        }
        Ok(Self {
            ashlar: find("nd-ashlar")?,
            trim: find("nd-trim")?,
            plinth: find("nd-plinth")?,
            cobble: find("nd-cobble")?,
            quay: find("nd-quay")?,
            slate: find("nd-slate")?,
            park: find("nd-park")?,
            water: find("nd-water")?,
            oak_beam: find("nd-oak-beam")?,
            oak_timber: find("nd-oak-timber")?,
            oak_plank: find("nd-oak-plank")?,
            lead_plate: find("nd-lead-plate")?,
            lead_batten: find("nd-lead-batten")?,
            lead_crest: find("nd-lead-crest")?,
            gilt: find("nd-gilt")?,
            lead_came: find("nd-lead-came")?,
            verdigris: find("nd-verdigris")?,
            verdigris_dark: find("nd-verdigris-dark")?,
            bronze: find("nd-bronze")?,
            organ_pipe: find("nd-organ-pipe")?,
            choir_oak: find("nd-choir-oak")?,
            marble: find("nd-marble")?,
            wax: find("nd-wax")?,
            candle_flame: find("nd-candle-flame")?,
            velvet: find("nd-velvet")?,
            bark: find("nd-bark")?,
            bark_dark: find("nd-bark-dark")?,
            leaf_1: find("nd-leaf-1")?,
            leaf_2: find("nd-leaf-2")?,
            leaf_3: find("nd-leaf-3")?,
            willow_1: find("nd-willow-1")?,
            willow_2: find("nd-willow-2")?,
            willow_3: find("nd-willow-3")?,
            ashlar_warm: find("nd-ashlar-warm")?,
            ashlar_pale: find("nd-ashlar-pale")?,
            ashlar_weathered: find("nd-ashlar-weathered")?,
            soffit_patina: find("nd-soffit-patina")?,
            iron: find("nd-iron")?,
            boxwood: find("nd-boxwood")?,
            autumn_1: find("nd-autumn-1")?,
            autumn_2: find("nd-autumn-2")?,
            marble_black: find("nd-marble-black")?,
            polychrome_blue: find("nd-polychrome-blue")?,
            uplight_amber: find("nd-uplight-amber")?,
            facade_flood: find("nd-facade-flood")?,
            glass_base,
        })
    }
}

/// Deterministic 32-bit integer hash for staggered ashlar block variation (`0` floats).
#[inline]
pub const fn mix_ashlar(block: i32, course: i32) -> u32 {
    let mut h =
        (block as u32).wrapping_mul(0x9E37_79B9) ^ (course as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h
}

/// Evaluates `5 cm` running-bond Lutetian limestone ashlar coursing (`7`-voxel = `35 cm` course
/// height, `14`-voxel = `70 cm` staggered block length, `5 cm` weathered mortar beds) and dark
/// gypsum/soot weathering patina on sheltered exterior soffits (`skin_d <= 2`).
///
/// Buried masonry (`skin_d > 2` or `skin_d < 0`) returns uniform `rows.ashlar` so subsurface
/// wall bricks remain `Brick::Uniform(rows.ashlar)`.
#[inline]
pub fn ashlar_skin_at(
    x: i32,
    y: i32,
    z: i32,
    skin_d: i32,
    sheltered: bool,
    rows: &Rows,
) -> MaterialId {
    if !(0..=2).contains(&skin_d) {
        return rows.ashlar;
    }
    if sheltered {
        return rows.soffit_patina;
    }
    let course = z.div_euclid(7);
    let stagger = (course & 1) * 7;
    let along = x + y + stagger;
    let block = along.div_euclid(14);
    if skin_d == 0 && (z.rem_euclid(7) == 0 || along.rem_euclid(14) == 0) {
        return rows.ashlar_weathered;
    }
    match mix_ashlar(block, course) & 7 {
        0 | 1 => rows.ashlar_warm,
        2 | 3 => rows.ashlar_pale,
        4 => rows.ashlar_weathered,
        _ => rows.ashlar,
    }
}
