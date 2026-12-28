//! Hydrostatic Himalayan glacial tarn basins and continuous 4-corner `water_tint`
//! (`Plan 0203 Phase 2`, `ADR-0029`).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`, `0` wall clock).

use svet_world::CHUNK_EDGE;
use svet_world::noise::GradientNoise;

const SHORE_WARP_BIG_SALT: u64 = 0x5441_524E_5741_5250;
const SHORE_WARP_FINE_SALT: u64 = 0x5441_524E_4649_4E45;
const SILT_SALT: u64 = 0x5441_524E_5349_4C54;

/// A glacial tarn or moraine-dammed alpine lake positioned over a real flat Khumbu DEM basin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tarn {
    pub name: &'static str,
    /// Basin center in world voxels `(x, y)`.
    pub center: [i32; 2],
    /// Semi-axes in world voxels `(rx, ry)`.
    pub radii: [i32; 2],
    /// Hydrostatic water surface elevation in voxels relative to `DATUM_ASL_M` (`4,000 m`).
    pub level_z: i32,
    /// Maximum basin carving depth below `level_z` in voxels (`10 cm` each).
    pub max_depth: i32,
}

/// Real Upper Khumbu glacial lakes and moraine tarns located on flat NASADEM depressions
/// (in the `27.918 deg N, 86.850 deg E` `5,204 m`-relief Khumbu sector):
/// - **Imja Tsho** (`5,004 m`): real `1.4 km` glacial lake below Lhotse and Imja Tse.
/// - **Dingboche / Pheriche Tarn** (`4,274 m`): subalpine moraine tarn surrounded by krummholz &
///   boulders looking straight up `+2,450 m` at Ama Dablam and flanking sheer granite ridges.
/// - **Ama Dablam Tarn** (`4,681 m`): moraine bench tarn directly beneath Ama Dablam's west wall.
/// - **Chhukung Tarn** (`4,833 m`): upper moraine tarn facing Ama Dablam's hanging glacier.
pub const TARNS: [Tarn; 4] = [
    Tarn {
        name: "imja-tsho",
        center: [69_000, -21_600],
        radii: [7_200, 2_500],
        level_z: 10_045,
        max_depth: 170,
    },
    Tarn {
        name: "dingboche-tarn",
        center: [-31_800, -22_500],
        radii: [1_350, 1_050],
        level_z: 2_765,
        max_depth: 90,
    },
    Tarn {
        name: "amadablam-tarn",
        center: [-6_600, -36_000],
        radii: [1_050, 850],
        level_z: 6_815,
        max_depth: 85,
    },
    Tarn {
        name: "chhukung-tarn",
        center: [24_900, -30_300],
        radii: [1_000, 820],
        level_z: 8_335,
        max_depth: 80,
    },
];

/// Maximum organic shoreline warp amplitude around a tarn perimeter, in voxels.
const WARP_PAD: i32 = 420;

/// Evaluates tarn basin carving and hydrostatic water level at `(x, y)` for base elevation `base_z`.
///
/// Returns `Some((bed_z, water_level_z))` when `(x, y)` sits inside an active tarn bowl (note
/// `bed_z` may equal or slightly exceed `water_level_z` right on the damp cobble shoreline),
/// or `None` outside all tarn footprints (`O(1)` 4-box AABB early-out).
#[inline]
pub fn sample(seed: u64, x: i32, y: i32, base_z: i32) -> Option<(i32, i32)> {
    for tarn in &TARNS {
        let dx = x - tarn.center[0];
        let dy = y - tarn.center[1];
        let pad_x = tarn.radii[0] + WARP_PAD;
        let pad_y = tarn.radii[1] + WARP_PAD;
        if dx.abs() > pad_x || dy.abs() > pad_y {
            continue;
        }
        // Steep surrounding mountain walls far above the basin are untouched.
        if base_z > tarn.level_z + 240 {
            continue;
        }
        let w_big = GradientNoise::new(seed ^ SHORE_WARP_BIG_SALT, 8)
            .sample2([x, y])
            .value;
        let w_fine = GradientNoise::new(seed ^ SHORE_WARP_FINE_SALT, 6)
            .sample2([x, y])
            .value;
        let warp_x = ((i64::from(w_big) * 260 + i64::from(w_fine) * 90) >> 15) as i32;
        let warp_y = ((i64::from(w_big) * 220 - i64::from(w_fine) * 85) >> 15) as i32;

        // Normalized squared distance in Q16 (`65_536` = shoreline).
        let nx = (i64::from(dx + warp_x) << 8) / i64::from(tarn.radii[0]);
        let ny = (i64::from(dy + warp_y) << 8) / i64::from(tarn.radii[1]);
        let r2_q16 = nx * nx + ny * ny;
        if r2_q16 >= 65_536 {
            continue;
        }

        // Smooth C1 bowl factor `(1 - r^2)^2` in Q16.
        let one_minus = 65_536 - r2_q16;
        let bowl_q16 = (one_minus * one_minus) >> 16;
        // Fade basin excavation cleanly as natural terrain rises above `level_z + 90` so
        // surrounding moraine slopes meet the shore naturally without vertical cuts.
        let wall_excess = (base_z - (tarn.level_z + 40)).max(0);
        let wall_keep_q8 = ((200 - wall_excess) * 256 / 200).clamp(0, 256);
        let depth = ((((i64::from(tarn.max_depth) * bowl_q16) >> 16) * i64::from(wall_keep_q8))
            >> 8) as i32;

        // Carve smooth bowl below `min(base_z, level_z)` so shallow margins grade gently from
        // cobble shore into turquoise rock-flour water.
        let floor_ref = base_z.min(tarn.level_z + 18);
        let bed_z = (floor_ref - depth).min(base_z);
        return Some((bed_z, tarn.level_z));
    }
    None
}

/// Conservative `(extra_down_vox, max_water_z)` adjustment if world rectangle `lo_xy..=hi_xy`
/// overlaps any tarn AABB (`(0, i32::MIN)` outside all tarns).
#[inline]
pub fn footprint_bounds(lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
    let mut extra_down = 0i32;
    let mut max_water = i32::MIN;
    for tarn in &TARNS {
        let min_x = tarn.center[0] - tarn.radii[0] - WARP_PAD;
        let max_x = tarn.center[0] + tarn.radii[0] + WARP_PAD;
        let min_y = tarn.center[1] - tarn.radii[1] - WARP_PAD;
        let max_y = tarn.center[1] + tarn.radii[1] + WARP_PAD;
        if hi_xy[0] >= min_x && lo_xy[0] <= max_x && hi_xy[1] >= min_y && lo_xy[1] <= max_y {
            // `tarns::sample` activates up to `base_z <= level_z + 240` and clamps
            // `floor_ref = base_z.min(level_z + 18)`, lowering `bed_z` by up to `222 + max_depth`
            // below `base_z` on steep shorelines; `max_depth + 240` conservatively brackets both
            // flat basins and steep shoreline walls.
            extra_down = extra_down.max(tarn.max_depth + 240);
            max_water = max_water.max(tarn.level_z);
        }
    }
    (extra_down, max_water)
}

/// Continuous rock-flour turquoise glacial tarn `water_tint` at chunk corner `(cx, cy)`.
///
/// Computed purely from the corner's world coordinate `(cx * CHUNK_EDGE, cy * CHUNK_EDGE)`,
/// guaranteeing bit-identical RGBA across all four chunks meeting at any shared corner.
pub fn water_tint_corner(seed: u64, cx: i32, cy: i32) -> [u8; 4] {
    let wx = cx * CHUNK_EDGE;
    let wy = cy * CHUNK_EDGE;

    // Normalized depth proxy `depth_q8` in `0..=256`: 0 at shallow milky-turquoise shore,
    // 256 in deep glacial emerald-teal basin center.
    let mut depth_q8 = 40i32;
    for tarn in &TARNS {
        let dx = i64::from(wx - tarn.center[0]);
        let dy = i64::from(wy - tarn.center[1]);
        let rx = i64::from(tarn.radii[0] + WARP_PAD);
        let ry = i64::from(tarn.radii[1] + WARP_PAD);
        if dx.abs() <= rx && dy.abs() <= ry {
            let nx = (dx << 8) / rx;
            let ny = (dy << 8) / ry;
            let r2_q16 = (nx * nx + ny * ny).min(65_536);
            let d = ((65_536 - r2_q16) * 256 / 65_536) as i32;
            depth_q8 = depth_q8.max(d);
        }
    }

    // Subtle rock-flour glacial silt plume drift (pure integer noise).
    let plume = GradientNoise::new(seed ^ SILT_SALT, 9)
        .sample2([wx, wy])
        .value;
    let silt_shift = (plume >> 10).clamp(-18, 18);
    let t = (depth_q8 + silt_shift).clamp(0, 256);

    // Lerp shallow luminous milky glacier turquoise `[104, 224, 222]` -> deep teal `[42, 148, 172]`.
    let lerp = |a: i32, b: i32| -> u8 { (a + (((b - a) * t) >> 8)).clamp(0, 255) as u8 };
    [lerp(104, 42), lerp(224, 148), lerp(222, 172), 255]
}

/// 4-corner `water_tint` for chunk `chunk_xy = [cx, cy]` in `[00, 10, 01, 11]` order.
#[inline]
pub fn water_tint_chunk(seed: u64, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
    let [cx, cy] = chunk_xy;
    [
        water_tint_corner(seed, cx, cy),
        water_tint_corner(seed, cx + 1, cy),
        water_tint_corner(seed, cx, cy + 1),
        water_tint_corner(seed, cx + 1, cy + 1),
    ]
}
