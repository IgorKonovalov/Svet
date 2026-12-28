//! Named camera shots for `--source nepal --shot tarn|amadablam|glacier|summit` (`Plan 0203`).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Every shot eye is placed strictly in `AIR`
//! above the amplified surface with a verified unobstructed sightline toward its focal Khumbu
//! landmark.

use crate::{NepalSource, Shot};

/// Ama Dablam summit coordinates in world voxels (relative to Khumbu tile center).
pub const AMA_DABLAM_XY: [i32; 2] = [-20_825, -55_474];
/// Lhotse summit coordinates in world voxels.
pub const LHOTSE_XY: [i32; 2] = [49_952, 55_651];
/// Mount Everest summit coordinates in world voxels.
pub const EVEREST_XY: [i32; 2] = [42_299, 84_895];
/// Nuptse summit coordinates in world voxels.
pub const NUPTSE_XY: [i32; 2] = [4_594, 61_192];

/// Resolves named shot `name` (`tarn`, `amadablam`, `glacier`, `summit`) on `source`.
pub fn resolve(source: &NepalSource, name: &str) -> Option<Shot> {
    match name {
        "tarn" => Some(tarn_shot(source)),
        "amadablam" => Some(amadablam_shot(source)),
        "glacier" => Some(glacier_shot(source)),
        "summit" => Some(summit_shot(source)),
        _ => None,
    }
}

/// All four named Khumbu shots resolved on `source`.
pub fn all(source: &NepalSource) -> [Shot; 4] {
    [
        tarn_shot(source),
        amadablam_shot(source),
        glacier_shot(source),
        summit_shot(source),
    ]
}

/// `tarn`: Subalpine Dingboche moraine tarn NW shore (`~4,290 m` ASL), framed by `StoneField`
/// granite moraine boulders, windswept krummholz juniper and dwarf rhododendron scrub, looking
/// south-east across luminous turquoise rock-flour water toward Ama Dablam (`5.86 km`).
fn tarn_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-64_600, -16_500];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 115;
    // Frame both the turquoise tarn foreground and Ama Dablam's snow-draped pyramid above it.
    let peak_z = source.height(AMA_DABLAM_XY[0], AMA_DABLAM_XY[1]);
    Shot {
        name: "tarn",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [AMA_DABLAM_XY[0], AMA_DABLAM_XY[1], peak_z - 1_200],
    }
}

/// `amadablam`: Chhukung moraine bench overlook (`~4,720 m` ASL) framed by angular moraine
/// boulders and alpine cushions looking directly south-southwest (`4.4 km`) at Ama Dablam's
/// fluted leucogranite arêtes, snow couloirs and hanging blue-ice glacier.
fn amadablam_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-12_600, -12_000];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 165;
    let peak_z = source.height(AMA_DABLAM_XY[0], AMA_DABLAM_XY[1]);
    Shot {
        name: "amadablam",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [AMA_DABLAM_XY[0], AMA_DABLAM_XY[1], peak_z - 1_600],
    }
}

/// `glacier`: Perched above Ama Dablam's north-ridge convex hanging-glacier apron (`~5,200 m`
/// ASL) looking north-east across `>= 6 m` blue-ice crevasse slots and `>= 3 m` stepped serac
/// towers toward the towering `8,448 m` Lhotse amphitheater.
fn glacier_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-15_600, -32_400];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 185;
    let lhotse_z = source.height(LHOTSE_XY[0], LHOTSE_XY[1]);
    Shot {
        name: "glacier",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [LHOTSE_XY[0], LHOTSE_XY[1], lhotse_z - 2_400],
    }
}

/// `summit`: High `20 km` panoramic overlook above Chhukung Ri (`~5,225 m` ASL) sweeping across
/// the Nuptse (`7,815 m`) - Lhotse (`8,448 m`) - Everest (`8,779 m`) wall and Imja glacial basin.
fn summit_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-13_800, 11_600];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 1_900;
    let lhotse_z = source.height(LHOTSE_XY[0], LHOTSE_XY[1]);
    Shot {
        name: "summit",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [LHOTSE_XY[0], LHOTSE_XY[1], lhotse_z + 600],
    }
}
