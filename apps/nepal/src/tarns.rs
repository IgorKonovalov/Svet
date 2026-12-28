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
/// - **Imja Tsho** (`5,003 m`): real `1.4 km` glacial lake below Lhotse and Imja Tse.
/// - **Dingboche / Pheriche Tarn** (`4,270 m`): subalpine moraine tarn surrounded by krummholz &
///   boulders looking straight up `+2,450 m` at Ama Dablam and flanking sheer granite ridges.
/// - **Ama Dablam Tarn** (`4,680 m`): moraine bench tarn directly beneath Ama Dablam's west wall.
/// - **Chhukung Tarn** (`4,832 m`): upper moraine tarn facing Ama Dablam's hanging glacier.
pub const TARNS: [Tarn; 4] = [
    Tarn {
        name: "imja-tsho",
        center: [69_000, -21_600],
        radii: [7_200, 2_500],
        level_z: 10_032,
        max_depth: 170,
    },
    Tarn {
        name: "dingboche-tarn",
        center: [-31_800, -22_500],
        radii: [1_350, 1_050],
        level_z: 2_700,
        max_depth: 90,
    },
    Tarn {
        name: "amadablam-tarn",
        center: [-6_600, -36_000],
        radii: [1_050, 850],
        level_z: 6_800,
        max_depth: 85,
    },
    Tarn {
        name: "chhukung-tarn",
        center: [24_900, -30_300],
        radii: [1_000, 820],
        level_z: 8_315,
        max_depth: 80,
    },
];

/// Maximum organic shoreline warp amplitude around a tarn perimeter, in voxels.
pub const WARP_PAD: i32 = 420;
/// Inner `r^2` (Q16) where the terminal-moraine embankment begins rising (`0.64 * 65_536`).
const BERM_INNER_R2: i64 = 41_943;
/// Shoreline `r^2` (Q16) where the terminal-moraine embankment reaches its crest (`1.00 * 65_536`).
const SHORE_R2: i64 = 65_536;
/// Outer `r^2` (Q16) where the terminal-moraine embankment tapers back to natural terrain
/// (`2.10 * 65_536`, `~60-90 m` down-valley taper).
const BERM_OUTER_R2: i64 = 137_626;
/// Minimum moraine/turf bank clearance above `level_z` at the shoreline crest (`1.8 m >= 1.2 m`).
const BERM_CREST_CLEARANCE: i32 = 18;
/// Natural terrain threshold above `level_z` beyond which upslope banks add `+0` berm height.
const BERM_NEED_TOP: i32 = 20;

/// Evaluated tarn basin or enclosing terminal-moraine embankment state at column `(x, y)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarnSample {
    /// Solid bed or enclosing moraine embankment height in voxels.
    pub bed_z: i32,
    /// Hydrostatic water surface in voxels (`> bed_z` inside wet basin, `== bed_z` on dry rim/berm).
    pub water_z: i32,
    /// Tarn hydrostatic reference elevation in voxels.
    pub level_z: i32,
    /// `true` inside the inner basin (`r2_q16 < 65_536`), `false` on the outer moraine embankment.
    pub in_basin: bool,
    /// Amplification blend weight (`0..=256`) on the outer moraine embankment.
    pub outer_amp_q8: i32,
}

/// Conservative AABB half-extents `(pad_x, pad_y)` covering both the tarn basin and its outer
/// terminal-moraine embankment (`1.5 * radius + WARP_PAD`, since `1.5^2 = 2.25 > 2.10`).
#[inline]
pub const fn tarn_pad_xy(tarn: &Tarn) -> (i32, i32) {
    (
        (tarn.radii[0] * 3) / 2 + WARP_PAD,
        (tarn.radii[1] * 3) / 2 + WARP_PAD,
    )
}

/// Smooth `C^1` cubic bell (`0..=65_536`) peaking at `SHORE_R2` and vanishing with zero slope
/// at `BERM_INNER_R2` and `BERM_OUTER_R2`.
#[inline]
fn berm_bell_q16(r2_q16: i64) -> i64 {
    let t_q12 = if r2_q16 <= SHORE_R2 {
        ((r2_q16 - BERM_INNER_R2) << 12) / (SHORE_R2 - BERM_INNER_R2)
    } else {
        ((BERM_OUTER_R2 - r2_q16) << 12) / (BERM_OUTER_R2 - SHORE_R2)
    }
    .clamp(0, 4096);
    (t_q12 * t_q12 * (3 * 4096 - 2 * t_q12)) >> 20
}

/// Evaluates tarn basin carving, enclosing terminal-moraine embankment and hydrostatic water
/// level at `(x, y)` for base elevation `base_z`.
///
/// Returns `Some(TarnSample)` inside an active tarn bowl or its down-valley moraine embankment,
/// or `None` outside all tarn footprints (`O(1)` 4-box AABB early-out).
#[inline]
pub fn sample(seed: u64, x: i32, y: i32, base_z: i32) -> Option<TarnSample> {
    for tarn in &TARNS {
        let dx = x - tarn.center[0];
        let dy = y - tarn.center[1];
        let (pad_x, pad_y) = tarn_pad_xy(tarn);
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

        // Normalized squared distance in Q16 (`65_536` = shoreline crest); compute `nx, ny`
        // in Q12 before squaring so `r2_q16` increments smoothly every voxel without Q8 steps.
        let nx = (i64::from(dx + warp_x) << 12) / i64::from(tarn.radii[0]);
        let ny = (i64::from(dy + warp_y) << 12) / i64::from(tarn.radii[1]);
        let r2_q16 = (nx * nx + ny * ny) >> 8;
        if r2_q16 >= BERM_OUTER_R2 {
            continue;
        }

        // Smooth C^1 terminal-moraine embankment wherever down-valley terrain dips below
        // `level_z + 20`: guarantees `bed_z >= level_z + 18` at the shoreline `r2 == 65_536`
        // and tapers smoothly back to `base_z` down-valley while adding `+0` on upslope banks.
        let berm_add = if base_z < tarn.level_z + BERM_NEED_TOP && r2_q16 > BERM_INNER_R2 {
            let need = (tarn.level_z + BERM_CREST_CLEARANCE - base_z).max(0);
            ((i64::from(need) * berm_bell_q16(r2_q16)) >> 16) as i32
        } else {
            0
        };
        let terrain_z = base_z + berm_add;

        if r2_q16 >= SHORE_R2 {
            let start_amp = ((terrain_z - tarn.level_z) * 256 / 40).clamp(0, 256);
            if berm_add == 0 && start_amp >= 256 {
                continue;
            }
            // Match inner shoreline blend continuously across `SHORE_R2` and ramp to `256`
            // at the outer toe so the embankment meets natural amplified terrain seamlessly.
            let t_out_q8 =
                (((r2_q16 - SHORE_R2) << 8) / (BERM_OUTER_R2 - SHORE_R2)).clamp(0, 256) as i32;
            let outer_amp_q8 = start_amp + (((256 - start_amp) * t_out_q8) >> 8);
            return Some(TarnSample {
                bed_z: terrain_z,
                water_z: terrain_z,
                level_z: tarn.level_z,
                in_basin: false,
                outer_amp_q8,
            });
        }

        // Smooth C1 cubic Hermite bowl factor `3u^2 - 2u^3` (`u = 1 - r^2` in Q16): full flat
        // glacial basin floor near the center and zero-slope tangent at `SHORE_R2`.
        let u_q12 = ((SHORE_R2 - r2_q16) >> 4).clamp(0, 4096);
        let bowl_q16 = (u_q12 * u_q12 * (3 * 4096 - 2 * u_q12)) >> 20;
        // Fade basin excavation cleanly as natural terrain rises from `level_z + 120` to
        // `level_z + 240` so surrounding moraine slopes grade smoothly into the shore with
        // zero vertical cuts while keeping bench-perched tarns deep at their center.
        let wall_excess = (terrain_z - (tarn.level_z + 120)).max(0);
        let wall_keep_q8 = ((120 - wall_excess) * 256 / 120).clamp(0, 256);
        let excavate_q16 = (bowl_q16 * i64::from(wall_keep_q8)) >> 8;
        let target_bed_z = tarn.level_z - tarn.max_depth;
        let drop = (terrain_z - target_bed_z).max(0);
        let bed_z = terrain_z - (((i64::from(drop) * excavate_q16) >> 16) as i32);
        let water_z = if bed_z < tarn.level_z {
            tarn.level_z
        } else {
            bed_z
        };
        return Some(TarnSample {
            bed_z,
            water_z,
            level_z: tarn.level_z,
            in_basin: true,
            outer_amp_q8: 0,
        });
    }
    None
}

/// Conservative `(extra_down_vox, max_tarn_top_z)` adjustment if world rectangle `lo_xy..=hi_xy`
/// overlaps any tarn or terminal-moraine embankment AABB (`(0, i32::MIN)` outside all tarns).
#[inline]
pub fn footprint_bounds(lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
    let mut extra_down = 0i32;
    let mut max_top = i32::MIN;
    for tarn in &TARNS {
        let (pad_x, pad_y) = tarn_pad_xy(tarn);
        let min_x = tarn.center[0] - pad_x;
        let max_x = tarn.center[0] + pad_x;
        let min_y = tarn.center[1] - pad_y;
        let max_y = tarn.center[1] + pad_y;
        if hi_xy[0] >= min_x && lo_xy[0] <= max_x && hi_xy[1] >= min_y && lo_xy[1] <= max_y {
            // `tarns::sample` activates up to `base_z <= level_z + 240` and blends smoothly
            // toward `level_z - max_depth`, lowering `bed_z` by at most `240 + max_depth`
            // below `base_z` on steep shorelines.
            extra_down = extra_down.max(tarn.max_depth + 240);
            // Outer terminal-moraine embankment lifts down-valley ground up to
            // `level_z + BERM_CREST_CLEARANCE`.
            max_top = max_top.max(tarn.level_z + BERM_CREST_CLEARANCE);
        }
    }
    (extra_down, max_top)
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
