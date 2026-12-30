//! Kilometre-relief alpine mountains in deterministic integer math (Plan 0166, ADR-0102):
//! ridged multifractal peaks up to `1.5 km` (`15,000` voxels), a U-shaped glacial valley and
//! calm alpine lake, branching downhill couloirs carved by [`crate::erosion::Erosion`],
//! spatial-hash dithered rock/scree/snow/firn transitions, and a subalpine conifer timberline
//! density field shared with near-camera grown conifers and their far-field clip copies.
//!
//! Zero floating point, zero `libm`, zero wall clock and zero `RandomState` iteration: every
//! column, chunk and clip chunk is a pure integer function of `(seed, coord)`.

use std::cell::RefCell;

pub mod planting;
mod shots;
mod surface;

pub use shots::{MOUNTAIN_SHOT_NAMES, MountainShot};

use svet_world::curve::{Curve, CurveKind};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::noise::GradientNoise;
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId};

use crate::erosion::{Erosion, ErosionOctave, Pivots};
use crate::fbm::Height2;
use crate::warp::Warp;

/// Water surface top solid voxel `z` (`z <= LAKE_LEVEL` is water where `terrain < z`).
/// Chosen as `199` so the water top plane lies at exact world `z = 200.0`, an exact multiple
/// of clip cell edges `1, 2, 4, 8` with zero vertical seam across clip-level switches.
pub const LAKE_LEVEL: i32 = 199;

/// Hard upper bound on mountain peak height, in voxels (`1.5 km` at 10 cm voxels).
pub const MAX_PEAK_Z: i32 = 15_000;

/// Base subalpine conifer timberline elevation, in voxels (`210 m`, `190 m` above the lake).
pub const TIMBERLINE_BASE_Z: i32 = 2_100;

/// Absolute upper elevation above which no subalpine conifer grows, in voxels.
/// Allows planted forest wrappers to bypass scatter on all upper alpine walls.
pub const TIMBERLINE_MAX_Z: i32 = 2_800;

/// Main alpine snowline elevation on open faces, in voxels; concave couloirs hold snow lower.
pub const SNOWLINE_BASE_Z: i32 = 3_800;

/// Material IDs written by [`MountainSource`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountainMaterials {
    /// Cool dark alpine granite / gneiss bedrock and steep shadowed cliffs.
    pub bedrock: MaterialId,
    /// Warm sunlit granite cliff strata.
    pub rock_warm: MaterialId,
    /// Grey-tan loose talus / scree aprons.
    pub scree: MaterialId,
    /// Sandy gravelly glacial lakeshore and shallow lakebed.
    pub gravel: MaterialId,
    /// Dark cobbles strewn along the shallow gravelly shoreline.
    pub cobble: MaterialId,
    /// Crisp alpine snow on upper ridges, ledges and couloirs.
    pub snow: MaterialId,
    /// Cool blue-white shaded glacial firn / snowpack margin.
    pub ice: MaterialId,
    /// Deep subalpine mossy forest floor / needle litter under the timberline.
    pub meadow: MaterialId,
    /// Optical `LIQUID` glacial lake water.
    pub water: MaterialId,
}

impl MountainMaterials {
    /// Standalone material IDs `1..=9` for headless tests and tools without a scene table.
    pub const STANDALONE: Self = Self {
        bedrock: 1,
        rock_warm: 2,
        scree: 3,
        gravel: 4,
        cobble: 5,
        snow: 6,
        ice: 7,
        meadow: 8,
        water: 9,
    };
}

/// Evaluated terrain state at one `(x, y)` column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountainColumn {
    /// Top solid terrain voxel `z` (inclusive).
    pub terrain: i32,
    /// Top occupied voxel `z` including glacial lake water (`LAKE_LEVEL` when `terrain < LAKE_LEVEL`).
    pub water: i32,
    /// Surface slope magnitude `|grad|` in Q8 voxels per voxel (`256` = 45 degrees).
    pub slope_q8: i32,
    /// Signed north-facing aspect in `-256..=256` (`> 0` faces north / cooler shaded slope).
    pub aspect_north_q8: i32,
    /// Signed erosion couloir offset in voxels (`< 0` = concave couloir/chute, `> 0` = convex rib).
    pub couloir: i32,
    /// Snow retention weight in `0..=256` (`0` bare rock, `256` solid snow, `1..=255` dithered).
    pub snow_q8: i32,
    /// Scree/talus weight in `0..=256`.
    pub scree_q8: i32,
    /// Subalpine conifer planting density (`0..=65535`).
    pub timber_density: u16,
}

/// One ridged noise octave.
#[derive(Clone, Copy, Debug)]
struct RidgedOctave {
    cell_log2: u32,
    weight: i64,
    rotated: bool,
    salt: u64,
}

/// Six ridged alpine octaves spanning `1.6 km` massifs down to `12.8 m` crags.
const RIDGED_OCTAVES: [RidgedOctave; 6] = [
    RidgedOctave {
        cell_log2: 14,
        weight: 6_200,
        rotated: false,
        salt: 0xA101_0000_0000_0001,
    },
    RidgedOctave {
        cell_log2: 13,
        weight: 4_200,
        rotated: true,
        salt: 0xA101_0000_0000_0002,
    },
    RidgedOctave {
        cell_log2: 12,
        weight: 2_600,
        rotated: false,
        salt: 0xA101_0000_0000_0003,
    },
    RidgedOctave {
        cell_log2: 11,
        weight: 1_500,
        rotated: true,
        salt: 0xA101_0000_0000_0004,
    },
    RidgedOctave {
        cell_log2: 9,
        weight: 650,
        rotated: false,
        salt: 0xA101_0000_0000_0005,
    },
    RidgedOctave {
        cell_log2: 7,
        weight: 240,
        rotated: true,
        salt: 0xA101_0000_0000_0006,
    },
];

/// Sum of [`RIDGED_OCTAVES`] weights.
const RIDGED_MAX: i64 = 15_390;

const WARP_SALT: u64 = 0xA102_0000_0000_0001;
const VALLEY_X_SALT: u64 = 0xA103_0000_0000_0001;
const SHORE_SALT: u64 = 0xA104_0000_0000_0001;
const FLOOR_SALT: u64 = 0xA105_0000_0000_0001;
const EROSION_SALT: u64 = 0xA106_0000_0000_0001;
const SNOW_NOISE_SALT: u64 = 0xA107_0000_0000_0001;
const STRATA_SALT: u64 = 0xA108_0000_0000_0001;
const TIMBER_NOISE_SALT: u64 = 0xA109_0000_0000_0001;
const COBBLE_NOISE_SALT: u64 = 0xA10A_0000_0000_0001;
const DITHER_SALT: u64 = 0xA10B_0000_0000_0001;
const MASSIF_SALT: u64 = 0xA10C_0000_0000_0001;
const OUTER_RANGE_SALT: u64 = 0xA10D_0000_0000_0001;

/// Inner radius (`4.5 km` at `10 cm`) inside which outer 20 km massif modulation is exactly `0`
/// so all near chunks, `L1..L5` from origin, and existing tests stay bit-identical.
const OUTER_RANGE_START: i64 = 45_000;
const OUTER_RANGE_SPAN: i64 = 30_000;
const OUTER_RANGE_AMP: i64 = 3_400;

const WARP_CELL_LOG2: u32 = 13;
const WARP_AMOUNT: i32 = 1_100;
const VALLEY_MEANDER_CELL_LOG2: u32 = 14;
const VALLEY_MEANDER_AMP: i64 = 1_300;
const SHORE_WIGGLE_CELL_LOG2: u32 = 10;
const SHORE_WIGGLE_AMP: i64 = 240;

/// Maximum depth below `col.terrain` (voxels) that carries warm/cool granite surface mottling;
/// deeper subsurface voxels are uniform `bedrock` so `fill_deep_rock`, `coarse_chunk`, and
/// `WorldSource::column` are 100% voxel-identical everywhere.
const ROCK_SKIN_DEPTH: i32 = 12;

/// Maximum cached erosion pivots per worker thread before clearing (pure memoization cache).
const PIVOT_CACHE_LIMIT: usize = 8_192;

struct ErosionCache {
    seed: u64,
    pivots: Pivots,
}

thread_local! {
    static EROSION_CACHE: RefCell<ErosionCache> = RefCell::new(ErosionCache {
        seed: 0,
        pivots: Pivots::default(),
    });
}

/// Deterministic kilometre-relief alpine mountain [`svet_world::WorldSource`].
#[derive(Clone, Debug)]
pub struct MountainSource {
    /// World generation seed.
    pub seed: u64,
    /// Material IDs written by [`MountainSource::fill`] and `coarse_chunk`.
    pub materials: MountainMaterials,
    warp: Warp,
    valley_x0: i32,
    u_curve: Curve,
    lake_curve: Curve,
    relief_curve: Curve,
    erosion: Erosion,
    erosion_max_voxels: i32,
}

impl MountainSource {
    /// Builds the alpine mountain source for `seed` writing `materials`.
    pub fn new(seed: u64, materials: MountainMaterials) -> Self {
        let warp = Warp {
            seed: seed ^ WARP_SALT,
            cell_log2: WARP_CELL_LOG2,
            amount: WARP_AMOUNT,
        };
        let valley_x0 = raw_valley_x(seed, 0);
        // U-shaped glacial valley cross-section: dx (voxels from valley centerline) -> open_q12 (0..=4096).
        // Calm deep lake basin out to ~120 m, gentle cobble beach 120..155 m, broad conifer-clad
        // lower talus apron 155..270 m, natural 38-52 deg U-shaped glacial valley walls 270..540 m
        // rising into jagged peaks against open blue sky, and full 1.3-1.5 km alpine range past 900 m.
        let u_curve = Curve::new(
            vec![
                (0, 0),
                (1_200, 0),
                (1_550, 115),
                (2_100, 340),
                (2_750, 620),
                (4_000, 1_320),
                (5_600, 2_180),
                (8_000, 3_250),
                (11_500, 3_920),
                (15_000, 4_096),
            ],
            CurveKind::Smooth,
            None,
        )
        .expect("u_curve knots strictly increasing");
        // Continuous open U-valley trough along y (never closes the horizon into a vertical wall):
        // gentle cobble-strewn south beach at y = -120..+60 (z ~ 205 at y = -50), calm 600 m glacial
        // lake at y = 80..6200, low forested far shoreline at y = 6400..9600 keeping center sky open.
        let lake_curve = Curve::new(
            vec![
                (-6_000, 2_800),
                (-1_400, 3_450),
                (-240, 3_880),
                (-50, 3_975),
                (120, 4_096),
                (6_000, 4_096),
                (6_600, 3_960),
                (7_600, 3_760),
                (10_500, 3_550),
                (16_000, 2_400),
            ],
            CurveKind::Smooth,
            None,
        )
        .expect("lake_curve knots strictly increasing");
        // Hypsometric alpine relief remap: raw elevation (0..=16384) -> voxel height (45..=15000).
        // Smooth shallow lakebed & cobble beach at low raw, sweeping 35-52 deg valley walls and
        // jagged 400-700 m framing peaks in mid range, soaring 1.3-1.5 km summits at high raw.
        let relief_curve = Curve::new(
            vec![
                (0, 45),
                (360, 204),
                (1_050, 580),
                (2_400, 1_750),
                (4_800, 4_250),
                (7_600, 7_700),
                (10_400, 11_400),
                (13_000, 14_250),
                (16_384, MAX_PEAK_Z),
            ],
            CurveKind::Smooth,
            None,
        )
        .expect("relief_curve knots strictly increasing");
        // Two-octave downhill couloir erosion: primary alpine chutes (51.2 m) + secondary gullies
        // (12.8 m). Fades to 0 on flat lake floors and beaches (`full_slope = 0.5`).
        let erosion = Erosion {
            seed: seed ^ EROSION_SALT,
            octaves: vec![
                ErosionOctave {
                    cell_log2: 9,
                    amplitude: 148,
                },
                ErosionOctave {
                    cell_log2: 7,
                    amplitude: 40,
                },
            ],
            full_slope: 1 << 15,
        };
        let erosion_max_voxels = (erosion.max_delta() >> 16) as i32;
        Self {
            seed,
            materials,
            warp,
            valley_x0,
            u_curve,
            lake_curve,
            relief_curve,
            erosion,
            erosion_max_voxels,
        }
    }

    /// Standalone source using [`MountainMaterials::STANDALONE`].
    pub fn standalone(seed: u64) -> Self {
        Self::new(seed, MountainMaterials::STANDALONE)
    }

    /// Centerline `x` of the U-shaped glacial valley at `y`, shifted so `valley_x(0) == 0`.
    #[inline]
    pub fn valley_x(&self, y: i32) -> i32 {
        raw_valley_x(self.seed, y) - self.valley_x0
    }

    /// Evaluates the uneroded macro alpine height (Q16 voxels) and its analytic gradient
    /// (Q16 voxels per voxel) at column `p`.
    fn macro_height(&self, p: [i32; 2]) -> Height2 {
        let (ridged, r_grad) = self.ridged_alpine(p);
        let (open_q12, open_grad_q12) = self.valley_open(p);
        // High-massif lift outside the central lake valley so peaks reliably reach 13.5-15 km
        // within a few kilometres of the origin without raising the glacial valley floor.
        let massif_n = GradientNoise::new(self.seed ^ MASSIF_SALT, 14).sample2(p);
        let massif_boost = ((i64::from(massif_n.value) + 32_768) * 1_650) >> 16; // 0..1650
        let massif_grad = massif_n.grad.map(|g| (g * 1_650) >> 16);
        let (outer_boost, outer_grad) = self.outer_range_relief(p);
        let raw_alpine = (ridged + massif_boost + outer_boost).clamp(0, 16_384);
        let raw_alpine_grad = [
            r_grad[0] + massif_grad[0] + outer_grad[0],
            r_grad[1] + massif_grad[1] + outer_grad[1],
        ];

        // Lakebed gentle undulation (0..180 raw units) so deep lakebed and beaches vary naturally.
        let bed_n = GradientNoise::new(self.seed ^ FLOOR_SALT, 10).sample2(p);
        let bed_raw = 90 + ((i64::from(bed_n.value) * 70) >> 15);
        let bed_grad = bed_n.grad.map(|g| (g * 70) >> 15);

        let raw_q12 = raw_alpine * open_q12 + bed_raw * (4_096 - open_q12);
        let raw_i = (raw_q12 >> 12).clamp(0, 16_384) as i32;
        let (remapped_z, curve_slope_q16) = self.relief_curve.eval(raw_i);

        // Chain rule for d(raw)/dp (Q16 raw units per voxel), then through `relief_curve`.
        let diff = raw_alpine - bed_raw;
        let raw_grad_q16 = [0, 1].map(|k| {
            let term1 = (raw_alpine_grad[k] * open_q12 + bed_grad[k] * (4_096 - open_q12)) >> 12;
            let term2 = (diff * open_grad_q12[k]) >> 12;
            term1 + term2
        });
        let grad = raw_grad_q16.map(|g| (g * curve_slope_q16) >> 16);
        // Preserve sub-voxel smoothness from `raw_q12`'s low 12 bits via `curve_slope_q16`.
        let frac_raw_q16 = (raw_q12 & 4_095) << 4;
        let height = (i64::from(remapped_z) << 16) + ((frac_raw_q16 * curve_slope_q16) >> 16);
        Height2 { height, grad }
    }

    /// Ridged multifractal alpine field at `p`: value in `0..=RIDGED_MAX` and analytic gradient
    /// (Q16 units per voxel).
    fn ridged_alpine(&self, p: [i32; 2]) -> (i64, [i64; 2]) {
        let (q, jac) = self.warp.warp2(p);
        let mut sum = 0i64;
        let mut gq = [0i64; 2];
        // Running ridge gain in Q15 (0.35..1.0): sharpens secondary peaks on upper crests.
        let mut gain_q15 = 32_768i64;
        for (idx, o) in RIDGED_OCTAVES.iter().enumerate() {
            let s = sample_octave(self.seed ^ o.salt, o.cell_log2, o.rotated, q);
            let v = i64::from(s.value);
            let r = 32_768 - v.abs(); // 0..=32768
            let r2 = (r * r) >> 15; // 0..=32768
            let eff_w = if idx == 0 {
                o.weight
            } else {
                (o.weight * gain_q15) >> 15
            };
            sum += (eff_w * r2) >> 15;
            // d(r2)/dq = -(2 * r * sign(v) * grad_v) >> 15
            let sgn = if v >= 0 { -1i64 } else { 1i64 };
            let factor = (sgn * 2 * r * eff_w) >> 15;
            gq[0] += (factor * s.grad[0]) >> 15;
            gq[1] += (factor * s.grad[1]) >> 15;
            // Update gain for finer octave: 0.35 + 0.65 * r2 / 32768 (in Q15).
            gain_q15 = 11_468 + ((21_300 * r2) >> 15);
        }
        // Pull gradient back through warp Jacobian transpose.
        let grad = [0, 1].map(|k| (gq[0] * jac[0][k] + gq[1] * jac[1][k]) >> 16);
        (sum.clamp(0, RIDGED_MAX), grad)
    }

    /// Glacial valley mask `open_q12` in `0..=4096` (`0` = deep lake trough, `4096` = open high
    /// alpine range) and its analytic gradient in Q16 units of `open_q12` per voxel.
    fn valley_open(&self, p: [i32; 2]) -> (i64, [i64; 2]) {
        let vx_s = GradientNoise::new(self.seed ^ VALLEY_X_SALT, VALLEY_MEANDER_CELL_LOG2)
            .sample2([0, p[1]]);
        let vx = ((i64::from(vx_s.value) * VALLEY_MEANDER_AMP) >> 15) - i64::from(self.valley_x0);
        let dvx_dy = (vx_s.grad[1] * VALLEY_MEANDER_AMP) >> 15; // Q16 voxels/voxel

        let wig_s = GradientNoise::new(self.seed ^ SHORE_SALT, SHORE_WIGGLE_CELL_LOG2).sample2(p);
        let wig = (i64::from(wig_s.value) * SHORE_WIGGLE_AMP) >> 15;
        let dwig = wig_s.grad.map(|g| (g * SHORE_WIGGLE_AMP) >> 15); // Q16

        let signed_dx = i64::from(p[0]) - vx + wig;
        let dx = signed_dx.abs().min(i64::from(i32::MAX)) as i32;
        let sgn_dx = if signed_dx >= 0 { 1i64 } else { -1i64 };
        let ddx = [sgn_dx * ((1 << 16) + dwig[0]), sgn_dx * (-dvx_dy + dwig[1])];

        let (u_i, u_slope) = self.u_curve.eval(dx);
        let u = i64::from(u_i);
        let du = ddx.map(|d| (d * u_slope) >> 16);

        let (lake_i, lake_slope) = self.lake_curve.eval(p[1]);
        // Smooth C1 outer-basin closure past the central valley (`y > 16,000` or `y < -6,000`,
        // Plan 0201 Phase 3): leaves `y in [-6,000, +16,000]` bit-identical while closing the
        // valley into full 1.0-1.5 km outer alpine massifs across +-45,000 voxels (4.5 km).
        let (lake, d_lake_dy) = outer_lake_taper(p[1], i64::from(lake_i), lake_slope);
        // open = 4096 - (lake * (4096 - u)) / 4096
        let open = 4_096 - ((lake * (4_096 - u)) >> 12);
        let dopen_dx = (lake * du[0]) >> 12;
        let dopen_dy = ((lake * du[1]) - ((4_096 - u) * d_lake_dy)) >> 12;
        (open.clamp(0, 4_096), [dopen_dx, dopen_dy])
    }

    /// Sweeping `6.55 km` (`cell_log2 = 16`) outer alpine range undulation across `4.5..20 km`
    /// (`Plan 0202 Phase 3`): strictly `0` inside `max(|x|, |y|) <= 45,000` (`4.5 km`), ramping
    /// C1-smoothly across `4.5..7.5 km` so distant 20 km horizons carry multi-range peaks and
    /// broad intermontane basins while keeping all inner `L1..L5` chunks bit-identical.
    fn outer_range_relief(&self, p: [i32; 2]) -> (i64, [i64; 2]) {
        let ax = i64::from(p[0]).abs();
        let ay = i64::from(p[1]).abs();
        let r = ax.max(ay);
        if r <= OUTER_RANGE_START {
            return (0, [0, 0]);
        }
        let s = GradientNoise::new(self.seed ^ OUTER_RANGE_SALT, 16).sample2(p);
        let raw_val = (i64::from(s.value) * OUTER_RANGE_AMP) >> 15;
        let raw_grad = s.grad.map(|g| (g * OUTER_RANGE_AMP) >> 15);
        let dist = r - OUTER_RANGE_START;
        if dist >= OUTER_RANGE_SPAN {
            return (raw_val, raw_grad);
        }
        let t = (dist << 16) / OUTER_RANGE_SPAN;
        let t2 = (t * t) >> 16;
        let w = 3 * t2 - ((2 * t2 * t) >> 16);
        let dw_dr = ((6 * t * ((1i64 << 16) - t)) >> 16) / OUTER_RANGE_SPAN;
        let val = (raw_val * w) >> 16;
        let mut grad = raw_grad.map(|g| (g * w) >> 16);
        if ax >= ay {
            let sgn = if p[0] >= 0 { 1i64 } else { -1i64 };
            grad[0] += (raw_val * dw_dr * sgn) >> 16;
        } else {
            let sgn = if p[1] >= 0 { 1i64 } else { -1i64 };
            grad[1] += (raw_val * dw_dr * sgn) >> 16;
        }
        (val, grad)
    }

    /// Exact conservative `[min_z, max_z]` bound for all solid and water voxels over the square
    /// footprint `origin[0]..origin[0] + span`, `origin[1]..origin[1] + span` (voxels), computed
    /// in `O(1)` from the center column without evaluating erosion or all `4096` columns.
    ///
    /// Guarantees: for every `(x, y)` in the footprint, `lo <= col.terrain` and `col.water <= hi`.
    pub fn footprint_z_bounds(&self, origin: [i32; 2], span: i32) -> (i32, i32) {
        let half = span / 2;
        let center = [origin[0] + half, origin[1] + half];
        // Euclidean radius from center to any column in `[0, span)` is at most `ceil(span * sqrt(2) / 2)`.
        // Use exact integer over-approximation `(span * 725 + 1023) >> 10` (`725 / 1024 = 0.7080 > sqrt(2)/2 = 0.7071`).
        let radius = (i64::from(span) * 725 + 1023) >> 10;

        // 1. Bound warp displacement: `q(p)` lies within `warp_radius` of `q(center)`.
        // Max Jacobian stretch per axis: `1 + amount * MAX_SLOPE / (32768 * 2^warp_cell_log2)`.
        let warp_extra_q16 =
            (i64::from(WARP_AMOUNT) * GradientNoise::MAX_SLOPE * 2) >> (15 + WARP_CELL_LOG2 - 16);
        let warp_stretch_q16 = (1i64 << 16) + warp_extra_q16;
        let q_radius = ((radius * warp_stretch_q16) >> 16) + 4;

        // 2. Bound `ridged_alpine` around `center` using per-octave `min(weight, max_slope * q_radius)`.
        let (ridged_c, _) = self.ridged_alpine(center);
        let mut ridged_reach = 0i64;
        for o in &RIDGED_OCTAVES {
            let (rot_num, rot_den) = if o.rotated { (5i64, 4i64) } else { (1, 1) };
            // |d(r2)/dq| <= 2 * MAX_SLOPE / cell (noise units/voxel); weight scales Q15 -> raw.
            // Also include gain_q15 variation from earlier octave (at most `o.weight`).
            let slope_delta = ((2 * o.weight * GradientNoise::MAX_SLOPE * rot_num * q_radius)
                / rot_den)
                >> (15 + o.cell_log2);
            // Secondary octaves are modulated by `gain_q15` (0.35..1.0); their total swing is
            // conservatively bounded by `min(o.weight, slope_delta + o.weight * 65 / 100)` or
            // `min(o.weight, slope_delta * 2)` — use `o.weight.min(slope_delta * 2 + 8)` which is
            // provably >= actual swing since `d(gain * r2) = gain * dr2 + r2 * dgain`.
            let d = if o.cell_log2 == RIDGED_OCTAVES[0].cell_log2 {
                o.weight.min(slope_delta + 8)
            } else {
                o.weight.min(slope_delta * 2 + 12)
            };
            ridged_reach += d;
        }
        let ridged_lo = (ridged_c - ridged_reach).max(0);
        let ridged_hi = (ridged_c + ridged_reach).min(RIDGED_MAX);

        // 3. Bound `massif_boost` (`cell_log2 = 14`, amp `1650`).
        let massif_c = ((i64::from(
            GradientNoise::new(self.seed ^ MASSIF_SALT, 14)
                .sample2(center)
                .value,
        ) + 32_768)
            * 1_650)
            >> 16;
        let massif_reach =
            1_650i64.min(((1_650 * GradientNoise::MAX_SLOPE * radius) >> (16 + 14)) + 4);
        let max_coord = i64::from(origin[0])
            .abs()
            .max(i64::from(origin[0]).saturating_add(i64::from(span)).abs())
            .max(i64::from(origin[1]).abs())
            .max(i64::from(origin[1]).saturating_add(i64::from(span)).abs());
        let outer_pad = if max_coord > OUTER_RANGE_START {
            OUTER_RANGE_AMP
        } else {
            0
        };
        let alpine_lo = (ridged_lo + (massif_c - massif_reach).max(0) - outer_pad).clamp(0, 16_384);
        let alpine_hi =
            (ridged_hi + (massif_c + massif_reach).min(1_650) + outer_pad).clamp(0, 16_384);

        // 4. Bound `valley_open` via exact `u_curve.range` and `lake_curve.range`.
        let vx_c = i64::from(self.valley_x(center[1]));
        let wig_c = (i64::from(
            GradientNoise::new(self.seed ^ SHORE_SALT, SHORE_WIGGLE_CELL_LOG2)
                .sample2(center)
                .value,
        ) * SHORE_WIGGLE_AMP)
            >> 15;
        let signed_dx_c = i64::from(center[0]) - vx_c + wig_c;
        let vx_reach = (2 * VALLEY_MEANDER_AMP).min(
            ((VALLEY_MEANDER_AMP * GradientNoise::MAX_SLOPE * radius)
                >> (15 + VALLEY_MEANDER_CELL_LOG2))
                + 4,
        );
        let wig_reach = (2 * SHORE_WIGGLE_AMP).min(
            ((SHORE_WIGGLE_AMP * GradientNoise::MAX_SLOPE * radius)
                >> (15 + SHORE_WIGGLE_CELL_LOG2))
                + 4,
        );
        let dx_reach = radius + vx_reach + wig_reach;
        let dx_lo = (signed_dx_c.abs() - dx_reach)
            .max(0)
            .min(i64::from(i32::MAX)) as i32;
        let dx_hi = (signed_dx_c.abs() + dx_reach).min(i64::from(i32::MAX)) as i32;
        let (u_lo, u_hi) = self.u_curve.range(dx_lo, dx_hi);
        let (raw_lake_lo, raw_lake_hi) = self.lake_curve.range(origin[1], origin[1] + span);
        let (lake_lo, lake_hi) = outer_lake_range(
            origin[1],
            origin[1].saturating_add(span),
            i64::from(raw_lake_lo),
            i64::from(raw_lake_hi),
        );
        // open = 4096 - lake * (4096 - u) / 4096: minimized at (lake_hi, u_lo), maximized at (lake_lo, u_hi).
        let open_lo = (4_096 - ((lake_hi * (4_096 - i64::from(u_lo))) >> 12)).clamp(0, 4_096);
        let open_hi = (4_096 - ((lake_lo * (4_096 - i64::from(u_hi))) >> 12)).clamp(0, 4_096);

        // 5. Bound `bed_raw` (`[20, 160]`) and combine into `raw_i` range.
        let raw_lo =
            (((alpine_lo * open_lo + 20 * (4_096 - open_hi)) >> 12) - 2).clamp(0, 16_384) as i32;
        let raw_hi =
            (((alpine_hi * open_hi + 160 * (4_096 - open_lo)) >> 12) + 2).clamp(0, 16_384) as i32;

        // 6. Pass through `relief_curve.range` and widen by erosion bound + rounding margin.
        let (z_lo, z_hi) = self.relief_curve.range(raw_lo, raw_hi);
        let pad = self.erosion_max_voxels + 4;
        let lo = (z_lo - pad).max(1);
        let hi_solid = (z_hi + pad).min(MAX_PEAK_Z);
        let hi = if lo <= LAKE_LEVEL {
            hi_solid.max(LAKE_LEVEL)
        } else {
            hi_solid
        };
        (lo, hi)
    }

    /// Fills full-detail `64^3` chunk `coord` into `out` with tight per-chunk and per-brick `z`
    /// band early-outs so air and deep-rock chunks finish in `< 0.01 ms`.
    pub fn fill(&self, coord: ChunkCoord, out: &mut Chunk) {
        let lo = coord.min_voxel().0;
        let z0 = lo[2];
        let z1 = z0 + CHUNK_EDGE - 1;

        // O(1) global early-out above peak ceiling or below bedrock floor.
        if z0 > MAX_PEAK_Z {
            *out = Chunk::uniform(AIR);
            return;
        }
        if z1 < 0 {
            self.fill_deep_rock(lo, out);
            return;
        }

        // O(1) exact analytical per-footprint early-out.
        let (fz_lo, fz_hi) = self.footprint_z_bounds([lo[0], lo[1]], CHUNK_EDGE);
        if z0 > fz_hi {
            *out = Chunk::uniform(AIR);
            return;
        }
        if z1 < fz_lo - ROCK_SKIN_DEPTH {
            self.fill_deep_rock(lo, out);
            return;
        }

        // Surface band: evaluate 64 x 64 columns using thread-local erosion cache.
        let mut cols = [MountainColumn {
            terrain: 0,
            water: 0,
            slope_q8: 0,
            aspect_north_q8: 0,
            couloir: 0,
            snow_q8: 0,
            scree_q8: 0,
            timber_density: 0,
        }; (CHUNK_EDGE * CHUNK_EDGE) as usize];
        let mut col_lo = i32::MAX;
        let mut col_hi = i32::MIN;
        EROSION_CACHE.with_borrow_mut(|cache| {
            if cache.seed != self.seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
                cache.seed = self.seed;
                cache.pivots.clear();
            }
            for ly in 0..CHUNK_EDGE {
                let wy = lo[1] + ly;
                let row = (ly * CHUNK_EDGE) as usize;
                for lx in 0..CHUNK_EDGE {
                    let c = self.column_with_pivots([lo[0] + lx, wy], &mut cache.pivots);
                    col_lo = col_lo.min(c.terrain);
                    col_hi = col_hi.max(c.water);
                    cols[row + lx as usize] = c;
                }
            }
        });

        if z0 > col_hi {
            *out = Chunk::uniform(AIR);
            return;
        }
        if z1 < col_lo - ROCK_SKIN_DEPTH {
            self.fill_deep_rock(lo, out);
            return;
        }

        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let bx0 = b[0] * BRICK_EDGE;
            let by0 = b[1] * BRICK_EDGE;
            let bz0 = z0 + b[2] * BRICK_EDGE;
            let bz1 = bz0 + BRICK_EDGE - 1;

            let mut b_lo = i32::MAX;
            let mut b_hi = i32::MIN;
            let mut b_terrain_hi = i32::MIN;
            for dy in 0..BRICK_EDGE {
                let row = ((by0 + dy) * CHUNK_EDGE + bx0) as usize;
                for dx in 0..BRICK_EDGE {
                    let c = &cols[row + dx as usize];
                    b_lo = b_lo.min(c.terrain);
                    b_terrain_hi = b_terrain_hi.max(c.terrain);
                    b_hi = b_hi.max(c.water);
                }
            }
            if bz0 > b_hi {
                out.set_brick(slot, Brick::Uniform(AIR));
                continue;
            }
            if bz0 > b_terrain_hi && bz1 <= LAKE_LEVEL {
                out.set_brick(slot, Brick::Uniform(self.materials.water));
                continue;
            }
            if bz1 < b_lo - ROCK_SKIN_DEPTH {
                out.set_brick(slot, Brick::Uniform(self.materials.bedrock));
                continue;
            }
            out.set_brick(
                slot,
                Brick::from_fn(|[dx, dy, dz]| {
                    let wx = lo[0] + bx0 + dx;
                    let wy = lo[1] + by0 + dy;
                    let wz = bz0 + dz;
                    let col = &cols[((by0 + dy) * CHUNK_EDGE + bx0 + dx) as usize];
                    self.material_at(col, wx, wy, wz)
                }),
            );
        }
    }

    /// Deep subsurface chunks are uniform bedrock (invisible unless dug; keeps deep-rock chunks
    /// `< 0.001 ms` and uniform in both full chunks and clip chunks).
    #[inline]
    fn fill_deep_rock(&self, _lo: [i32; 3], out: &mut Chunk) {
        *out = Chunk::uniform(self.materials.bedrock);
    }
}

/// Raw unshifted valley centerline meander `x(y)`.
#[inline]
fn raw_valley_x(seed: u64, y: i32) -> i32 {
    let s = GradientNoise::new(seed ^ VALLEY_X_SALT, VALLEY_MEANDER_CELL_LOG2).sample2([0, y]);
    ((i64::from(s.value) * VALLEY_MEANDER_AMP) >> 15) as i32
}

/// Smooth C1 outer-basin closure on `lake_curve` past `[-6_000, +16_000]` (Plan 0201 Phase 3).
#[inline]
fn outer_lake_taper(y: i32, lake: i64, lake_slope: i64) -> (i64, i64) {
    const SPAN: i64 = 14_000;
    let yi = i64::from(y);
    let (dist, sign) = match yi {
        16_001.. => (yi - 16_000, 1i64),
        ..=-6_001 => (-6_000 - yi, -1i64),
        _ => return (lake, lake_slope),
    };
    if dist >= SPAN {
        return (0, 0);
    }
    let t = (dist << 16) / SPAN;
    let t2 = (t * t) >> 16;
    let w = (1i64 << 16) - (3 * t2 - ((2 * t2 * t) >> 16));
    let dw_dy = (-sign * ((6 * t * ((1i64 << 16) - t)) >> 16)) / SPAN;
    ((lake * w) >> 16, (lake * dw_dy) >> 16)
}

/// Conservative `(lake_lo, lake_hi)` bounds over `[y0, y1]` under [`outer_lake_taper`].
#[inline]
fn outer_lake_range(y0: i32, y1: i32, raw_lo: i64, raw_hi: i64) -> (i64, i64) {
    let (a, b) = (y0.min(y1), y0.max(y1));
    if a >= -6_000 && b <= 16_000 {
        return (raw_lo, raw_hi);
    }
    let s = |y, v| outer_lake_taper(y, v, 0).0;
    let hi = if a <= 16_000 && b >= -6_000 {
        raw_hi
    } else {
        s(a, raw_hi).max(s(b, raw_hi))
    };
    (
        s(a, raw_lo).min(s(b, raw_lo)).clamp(0, 4_096),
        hi.clamp(0, 4_096),
    )
}

/// Samples a `GradientNoise` octave with optional exact `(3, 4) / (-4, 3)` integer rotation.
#[inline]
fn sample_octave(
    seed: u64,
    cell_log2: u32,
    rotated: bool,
    p: [i32; 2],
) -> svet_world::noise::Sample2 {
    if !rotated {
        return GradientNoise::new(seed, cell_log2).sample2(p);
    }
    let [x, y] = p;
    let q = [
        x.wrapping_mul(3).wrapping_add(y.wrapping_mul(4)),
        y.wrapping_mul(3).wrapping_sub(x.wrapping_mul(4)),
    ];
    let s = GradientNoise::new(seed, cell_log2 + 2).sample2(q);
    let [a, b] = s.grad;
    svet_world::noise::Sample2 {
        value: s.value,
        grad: [3 * a - 4 * b, 4 * a + 3 * b],
    }
}
