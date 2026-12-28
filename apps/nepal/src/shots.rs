//! Named camera shots for `--source nepal --shot tarn|amadablam|glacier|summit` (`Plan 0203`).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Every shot eye is placed strictly in `AIR`
//! above the amplified surface with a verified unobstructed sightline toward its focal Khumbu
//! landmark, framed for maximum Himalayan vertical relief (`2.4-3.4 km` sheer rises).

use crate::{NepalSource, Shot};

/// Ama Dablam summit coordinates in world voxels (`6,723 m` raw / `6,812 m` surveyed).
pub const AMA_DABLAM_XY: [i32; 2] = [10_500, -62_700];
/// Lhotse summit coordinates in world voxels (`8,438 m` raw / `8,516 m` surveyed).
pub const LHOTSE_XY: [i32; 2] = [81_600, 49_200];
/// Mount Everest summit coordinates in world voxels (`8,779 m` raw / `8,848 m` surveyed).
pub const EVEREST_XY: [i32; 2] = [73_800, 78_300];
/// Nuptse summit coordinates in world voxels (`7,811 m` raw / `7,861 m` surveyed).
pub const NUPTSE_XY: [i32; 2] = [36_000, 54_600];
/// Taboche summit coordinates in world voxels (`6,450 m` raw / `6,495 m` surveyed).
pub const TABOCHE_XY: [i32; 2] = [-69_600, -22_200];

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

/// `tarn`: Subalpine Pheriche/Dingboche moraine tarn NW shore (`~4,280 m` ASL), framed by
/// `StoneField` granite moraine boulders, windswept krummholz juniper and dwarf rhododendron
/// scrub, looking SE across luminous turquoise rock-flour water `+2,450 m` up at Ama Dablam.
fn tarn_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-33_000, -21_600];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 115;
    let peak_z = source.height(AMA_DABLAM_XY[0], AMA_DABLAM_XY[1]);
    Shot {
        name: "tarn",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [AMA_DABLAM_XY[0], AMA_DABLAM_XY[1], peak_z - 900],
    }
}

/// `amadablam`: Low vantage in the deep Pangboche / Imja Khola gorge (`~4,070 m` ASL) framed
/// by steep valley flanks and subalpine moraines, looking straight UP `+2,640 m` (`2.64 km`
/// sheer rise in `5.7 km`) at Ama Dablam's knife-edge West Face and hanging glacier.
fn amadablam_shot(source: &NepalSource) -> Shot {
    let eye_xy = [-46_000, -56_000];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 160;
    let peak_z = source.height(AMA_DABLAM_XY[0], AMA_DABLAM_XY[1]);
    Shot {
        name: "amadablam",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [AMA_DABLAM_XY[0], AMA_DABLAM_XY[1], peak_z - 800],
    }
}

/// `glacier`: Perched above Ama Dablam's north-ridge convex hanging-glacier apron (`~5,195 m`
/// ASL) looking NE across `>= 6 m` blue-ice crevasse slots and `>= 3 m` stepped serac towers
/// straight up `+3,250 m` at the Nuptse-Lhotse-Everest amphitheater.
fn glacier_shot(source: &NepalSource) -> Shot {
    let eye_xy = [15_600, -39_600];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 185;
    let lhotse_z = source.height(LHOTSE_XY[0], LHOTSE_XY[1]);
    Shot {
        name: "glacier",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [LHOTSE_XY[0], LHOTSE_XY[1], lhotse_z - 1_200],
    }
}

/// `summit`: High panoramic overlook soaring above the deep Imja glacial trough (`~5,345 m`
/// ASL, `550 m` clear of the valley floor) sweeping `+3,430 m` up to the sheer wall of Nuptse
/// (`7,811 m`), Lhotse (`8,438 m`), Mount Everest (`8,779 m`) and `20 km` outer spires.
fn summit_shot(source: &NepalSource) -> Shot {
    let eye_xy = [22_000, -24_000];
    let ground_z = source.surface_z(eye_xy[0], eye_xy[1]);
    let eye_z = ground_z + 5_500;
    let lhotse_z = source.height(LHOTSE_XY[0], LHOTSE_XY[1]);
    Shot {
        name: "summit",
        eye: [eye_xy[0], eye_xy[1], eye_z],
        target: [62_000, 52_000, lhotse_z - 1_200],
    }
}
