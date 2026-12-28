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

use svet_world::curve::{Curve, CurveKind};
use svet_world::hash::hash3;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::noise::GradientNoise;
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, WorldSource};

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

/// Named camera shots on [`MountainSource`]: `lake` (glacial lake shore looking down the U-valley
/// toward the distant sunlit cirque massif), `ridge` (high-altitude overlook spanning kilometre
/// peak-to-valley relief), and `valley` (mid-wall flight near the conifer timberline).
pub const MOUNTAIN_SHOT_NAMES: [&str; 3] = ["lake", "ridge", "valley"];

/// A named camera pose: eye voxel and look-at target voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountainShot {
    /// Shot name from [`MOUNTAIN_SHOT_NAMES`].
    pub name: &'static str,
    /// Camera eye voxel coordinate.
    pub eye: [i32; 3],
    /// Camera look-at target voxel coordinate.
    pub target: [i32; 3],
}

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

/// Deterministic kilometre-relief alpine mountain [`WorldSource`].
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
        let raw_alpine = (ridged + massif_boost).min(16_384);
        let raw_alpine_grad = [r_grad[0] + massif_grad[0], r_grad[1] + massif_grad[1]];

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

    /// Evaluates one column with a caller-supplied erosion [`Pivots`] cache.
    fn column_with_pivots(&self, p: [i32; 2], pivots: &mut Pivots) -> MountainColumn {
        let base = self.macro_height(p);
        let delta = {
            let mut eroder = self.erosion.over_with(|q| self.macro_height(q), pivots);
            eroder.delta(p)
        };
        let base_z = (base.height >> 16) as i32;
        // Fade couloir erosion cleanly to 0 on the smooth lakebed and cobble shoreline.
        let erode_mask_q8 = i64::from(((base_z - (LAKE_LEVEL + 20)) * 256 / 240).clamp(0, 256));
        let eff_delta_h = (delta.height * erode_mask_q8) >> 8;
        let eff_delta_g = delta.grad.map(|g| (g * erode_mask_q8) >> 8);
        let total_h = base.height + eff_delta_h;
        let terrain = ((total_h + (1 << 15)) >> 16).clamp(20, i64::from(MAX_PEAK_Z)) as i32;
        let water = terrain.max(LAKE_LEVEL);
        let gx = base.grad[0] + eff_delta_g[0];
        let gy = base.grad[1] + eff_delta_g[1];
        let slope_q16 = (gx * gx + gy * gy).isqrt();
        let slope_q8 = (slope_q16 >> 8).min(4_096) as i32;
        // North-facing slopes have negative gy (sloping down toward +y north -> normal has +y).
        let aspect_north_q8 = if slope_q16 > 0 {
            ((-gy << 8) / slope_q16).clamp(-256, 256) as i32
        } else {
            0
        };
        let couloir = (eff_delta_h >> 16) as i32;
        let (snow_q8, scree_q8) =
            self.surface_weights(p, terrain, slope_q8, aspect_north_q8, couloir);
        let timber_density = self.timberline_density_at(p, terrain, slope_q8, couloir);
        MountainColumn {
            terrain,
            water,
            slope_q8,
            aspect_north_q8,
            couloir,
            snow_q8,
            scree_q8,
            timber_density,
        }
    }

    /// Evaluates full terrain state at column `(x, y)` using the thread-local erosion cache.
    pub fn column(&self, x: i32, y: i32) -> MountainColumn {
        EROSION_CACHE.with_borrow_mut(|cache| {
            if cache.seed != self.seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
                cache.seed = self.seed;
                cache.pivots.clear();
            }
            self.column_with_pivots([x, y], &mut cache.pivots)
        })
    }

    /// Terrain surface height (solid top voxel `z`) at column `(x, y)`.
    pub fn height(&self, x: i32, y: i32) -> i32 {
        self.column(x, y).terrain
    }

    /// Subalpine conifer planting density (`0..=65535`) at column `(x, y)` for [`svet_world::plant`].
    pub fn timberline_density(&self, x: i32, y: i32) -> u16 {
        self.column(x, y).timber_density
    }

    /// Computes snow and scree retention weights (`0..=256`) at column `p`.
    /// Snow holds selectively in upper concave couloirs/chutes (`couloir < 0`) and on high
    /// ridge crests/ledges (low `slope_q8`), shedding cleanly off steep convex cliff walls.
    fn surface_weights(
        &self,
        p: [i32; 2],
        terrain: i32,
        slope_q8: i32,
        aspect_north_q8: i32,
        couloir: i32,
    ) -> (i32, i32) {
        if terrain <= LAKE_LEVEL + 500 {
            // Below 70 m: no alpine snow; scree only on steep talus fans.
            let scree = ((slope_q8 - 170) * 2).clamp(0, 256);
            return (0, scree);
        }
        let n_macro = GradientNoise::new(self.seed ^ SNOW_NOISE_SALT, 10)
            .sample2(p)
            .value;
        let n_detail = GradientNoise::new(self.seed ^ SNOW_NOISE_SALT ^ 1, 7)
            .sample2(p)
            .value;
        let snow_jitter = ((i64::from(n_macro) * 650 + i64::from(n_detail) * 240) >> 15) as i32;
        // North-facing slopes hold snow ~450 voxels lower; concave couloirs hold snow pockets
        // selectively down to ~2,000 voxels below open snowline.
        let aspect_shift = (aspect_north_q8 * 450) >> 8;
        let couloir_bonus = if couloir < -8 {
            ((-couloir - 8) * 22).min(2_100)
        } else {
            -couloir * 10
        };
        let eff_z = terrain + snow_jitter + aspect_shift + couloir_bonus;

        // Steepness shedding: vertical cliffs (`slope_q8 > 390` ~ 57 deg) shed snow except inside
        // concave couloirs and high summit ledges; ridge crests & couloirs hold crisp snow caps.
        let max_snow_slope =
            355 + if couloir < -10 {
                ((-couloir - 10) * 4).min(210)
            } else {
                0
            } + ((terrain - 3_800).max(0) / 32).min(130);
        let slope_keep = ((max_snow_slope - slope_q8) * 3).clamp(0, 256);

        // Localized dither band (~560 voxels wide) keeps pure snowfields & rock faces greedy-meshing
        // cleanly while breaking up snowline edges with spatial-hash dithering.
        let alt_snow = ((eff_z - (SNOWLINE_BASE_Z - 280)) * 256 / 560).clamp(0, 256);
        let snow_q8 = ((alt_snow * slope_keep) >> 8).clamp(0, 256);

        // Scree / talus: moderate-to-steep aprons (`slope_q8` in `155..345`) below solid snow.
        let scree_lo = ((slope_q8 - 145) * 4).clamp(0, 256);
        let scree_hi = ((365 - slope_q8) * 4).clamp(0, 256);
        let scree_q8 = scree_lo.min(scree_hi);
        (snow_q8, scree_q8)
    }

    /// Subalpine conifer density (`0..=65535`): dense carpet along the valley floor, lake shores
    /// and lower talus aprons, thinning organically up steep faces and vanishing above timberline.
    fn timberline_density_at(&self, p: [i32; 2], terrain: i32, slope_q8: i32, couloir: i32) -> u16 {
        // Keep conifers off the water, wet cobble beach (`<= LAKE_LEVEL + 8`), and above timberline.
        if terrain <= LAKE_LEVEL + 8 || terrain > TIMBERLINE_MAX_Z {
            return 0;
        }
        // Keep a clean beach/lakefront sightline right around the `lake` shot eye at `(0, 0)`.
        if p[0].unsigned_abs() < 160 && p[1].unsigned_abs() < 160 {
            let d2_eye = i64::from(p[0]) * i64::from(p[0]) + i64::from(p[1]) * i64::from(p[1]);
            if d2_eye < 160 * 160 {
                return 0;
            }
        }
        // Too steep for conifers (> ~57 degrees, `slope_q8 > 390`).
        if slope_q8 > 390 {
            return 0;
        }
        let n_line = GradientNoise::new(self.seed ^ TIMBER_NOISE_SALT, 10)
            .sample2(p)
            .value;
        let n_patch = GradientNoise::new(self.seed ^ TIMBER_NOISE_SALT ^ 7, 7)
            .sample2(p)
            .value;
        // Organic timberline height undulation (±380 voxels) + shelter in mild hollows.
        let timber_z = TIMBERLINE_BASE_Z + ((i64::from(n_line) * 380) >> 15) as i32
            - (couloir / 2).clamp(-120, 120);
        if terrain > timber_z + 240 {
            return 0;
        }
        // Altitude taper: full density up to `timber_z - 360`, tapering to 0 at `timber_z + 240`.
        let alt_q8 = ((timber_z + 240 - terrain) * 256 / 600).clamp(0, 256);
        // Slope taper: dense on valley floor & lower talus aprons (`slope_q8 <= 210`), thinning up
        // steepening valley walls (`210..390`) so trees finger naturally up chutes & ledges.
        let slope_q8_keep = ((390 - slope_q8) * 256 / 180).clamp(0, 256);
        // Subtle clearing variation so stands cluster naturally without bald checkerboards.
        let stand_q8 = (210 + ((i64::from(n_patch) * 60) >> 15) as i32).clamp(120, 256);
        let combined_q8 = (((alt_q8 * slope_q8_keep) >> 8) * stand_q8) >> 8;
        ((combined_q8 * 65_535) >> 8).clamp(0, 65_535) as u16
    }

    /// Surface material for an exposed or near-surface voxel `(x, y, z)` on column `col`.
    /// Uses clip-coherent band-limited `GradientNoise` micro-patch dithering across snow,
    /// scree, meadow and granite transition bands (`hash3` on 2-voxel shore cobbles) so
    /// altitude/slope boundaries show no 10 cm terraces.
    #[inline]
    pub fn material_at(&self, col: &MountainColumn, x: i32, y: i32, z: i32) -> MaterialId {
        if z > col.terrain {
            return if z <= col.water {
                self.materials.water
            } else {
                AIR
            };
        }
        let depth = col.terrain - z;
        // Deep subsurface past the exposed rock skin is uniform bedrock so `fill_deep_rock`,
        // `coarse_chunk`, and `WorldSource::column` stay 100% voxel-identical everywhere while
        // steep cliff faces keep full warm/cool granite mottling.
        if depth > ROCK_SKIN_DEPTH {
            return self.materials.bedrock;
        }
        // Subsurface rock past thin surface mantle (4 voxels for snow/meadow/gravel).
        if depth > 4 {
            return self.rock_material(x, y, z);
        }
        // Shallow gravelly shoreline and cobble-strewn beach / lakebed (2-voxel cobble clusters
        // stay consistent between Level 0 and Level 1).
        if col.terrain <= LAKE_LEVEL + 26 && col.slope_q8 < 185 {
            let h_cob =
                (hash3(self.seed ^ COBBLE_NOISE_SALT, [x >> 1, y >> 1, z >> 1]) & 0xff) as i32;
            let cob_cluster = GradientNoise::new(self.seed ^ COBBLE_NOISE_SALT, 5)
                .sample2([x, y])
                .value;
            // Higher cobble density right along the water edge (`LAKE_LEVEL - 18 .. +12`).
            let shore_dist = (col.terrain - LAKE_LEVEL).abs();
            let cob_w =
                (72 - shore_dist * 2 + ((i64::from(cob_cluster) * 48) >> 15) as i32).clamp(0, 180);
            if h_cob < cob_w {
                return self.materials.cobble;
            }
            return self.materials.gravel;
        }
        // Clip-coherent band-limited micro-patch threshold in `0..=255` (1.6 m + 0.8 m integer
        // gradient noise): breaks up 10 cm terraces organically while sampling the same patches
        // across clip levels 0..=3 with zero re-rolled speckle jump at `switch_t[1]`/`switch_t[2]`.
        let p16 = GradientNoise::new(self.seed ^ DITHER_SALT, 4)
            .sample2([x, y])
            .value;
        let p8 = GradientNoise::new(self.seed ^ DITHER_SALT ^ 3, 3)
            .sample2([x + (z >> 1), y - (z >> 1)])
            .value;
        let patch_v = (i64::from(p16) * 2 + i64::from(p8)) / 3;
        let h = (((patch_v + 20_000) * 256) / 40_000).clamp(0, 255) as i32;
        if col.snow_q8 > h {
            // Cool blue-white firn at thin snow edges, deep couloir margins, or steep snow slopes.
            if depth >= 2 || (col.snow_q8 < 170 && (h & 3) == 0) || col.slope_q8 > 230 {
                return self.materials.ice;
            }
            return self.materials.snow;
        }
        // Subalpine forest floor / alpine meadow below timberline on moderate slopes.
        if col.terrain <= TIMBERLINE_MAX_Z && col.slope_q8 < 225 {
            let meadow_alt = ((TIMBERLINE_BASE_Z + 280 - col.terrain) * 256 / 640).clamp(0, 256);
            let meadow_slope = ((225 - col.slope_q8) * 256 / 85).clamp(0, 256);
            let meadow_w = (meadow_alt * meadow_slope) >> 8;
            if meadow_w > h {
                return self.materials.meadow;
            }
        }
        // Loose scree/talus aprons on moderate slopes.
        if col.scree_q8 > h && depth <= 2 {
            return self.materials.scree;
        }
        self.rock_material(x, y, z)
    }

    /// Organic alpine granite / gneiss rock material at `(x, y, z)`: broad non-periodic warm
    /// and cool granite patches modulated by multi-scale noise and slight geological dip, with a
    /// narrow spatial-hash dither margin and zero repeating horizontal zebra stripes.
    #[inline]
    fn rock_material(&self, x: i32, y: i32, z: i32) -> MaterialId {
        let macro_n = GradientNoise::new(self.seed ^ STRATA_SALT, 11)
            .sample2([x + (z >> 2), y - (z >> 3)])
            .value;
        let grain_n = GradientNoise::new(self.seed ^ STRATA_SALT ^ 3, 8)
            .sample2([x - (z >> 1), y + (z >> 2)])
            .value;
        let mix = i64::from(macro_n) * 3 + i64::from(grain_n) * 2; // roughly -163840..163840
        // Narrow dither transition around 0 so pure patches greedy-mesh cleanly.
        let warm_q8 = (((mix + 20_000) * 256) / 40_000).clamp(0, 256) as i32;
        if warm_q8 == 0 {
            return self.materials.bedrock;
        }
        if warm_q8 == 256 {
            return self.materials.rock_warm;
        }
        let p8 = GradientNoise::new(self.seed ^ STRATA_SALT ^ 9, 4)
            .sample2([x + (z >> 2), y - (z >> 2)])
            .value;
        let h = (((i64::from(p8) + 20_000) * 256) / 40_000).clamp(0, 255) as i32;
        if warm_q8 > h {
            self.materials.rock_warm
        } else {
            self.materials.bedrock
        }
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
        let alpine_lo = (ridged_lo + (massif_c - massif_reach).max(0)).clamp(0, 16_384);
        let alpine_hi = (ridged_hi + (massif_c + massif_reach).min(1_650)).clamp(0, 16_384);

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

    /// Named camera shots on this seed's alpine valley and peaks.
    pub fn shot(&self, name: &str) -> Option<MountainShot> {
        let name = MOUNTAIN_SHOT_NAMES.into_iter().find(|&n| n == name)?;
        Some(match name {
            "lake" => {
                // Standing at human eye height on the cobble-strewn southern lakeshore looking
                // north down the calm glacial lake between conifer-clothed U-shaped valley walls
                // toward open alpine sky.
                let y = -60;
                let x = self.valley_x(y);
                let g = self.height(x, y).max(LAKE_LEVEL);
                let tx = self.valley_x(6_000);
                MountainShot {
                    name,
                    eye: [x, y, g + 18],
                    target: [tx, 6_000, g + 720],
                }
            }
            "ridge" => {
                // High-altitude alpine ridge overlook perched in open air on the west flank of
                // the glacial valley, framing the highest sunlit granite spire massif across the
                // valley at ~550-750 m (squarely inside the 1.024 km level-3 clip horizon) with
                // the forested valley floor and glacial lake below.
                let mut spire = (self.valley_x(3_800) + 4_200, 3_800, 0);
                for cy in (2_600..=5_400).step_by(200) {
                    let vx = self.valley_x(cy);
                    for dx in (3_000..=5_600).step_by(200) {
                        let cx = vx + dx;
                        let h = self.height(cx, cy);
                        if h > spire.2 {
                            spire = (cx, cy, h);
                        }
                    }
                }
                let (sx, sy, sh) = spire;
                let eye_y = sy - 3_200;
                let eye_x = sx - 4_600;
                let ground = self.height(eye_x, eye_y).max(LAKE_LEVEL);
                let eye_z = (ground + 600).max((sh * 58) / 100);
                MountainShot {
                    name,
                    eye: [eye_x, eye_y, eye_z],
                    target: [sx, sy, (sh * 76) / 100],
                }
            }
            _ => {
                // Mid-elevation valley flight near the subalpine conifer timberline looking along
                // the carved couloirs, snow pockets and open alpine sky gap.
                let y = 1_400;
                let x = self.valley_x(y) - 1_950;
                let g = self.height(x, y);
                let tx = self.valley_x(6_200) + 400;
                MountainShot {
                    name,
                    eye: [x, y, g + 160],
                    target: [tx, 6_200, g + 950],
                }
            }
        })
    }
}

impl WorldSource for MountainSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        let col = self.column(xy[0], xy[1]);
        let material = self.material_at(&col, xy[0], xy[1], col.terrain);
        let liquid = (col.water > col.terrain).then_some((col.water, self.materials.water));
        Some(svet_world::MacroSurface {
            solid_z: col.terrain,
            material,
            liquid,
        })
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        if z.start > MAX_PEAK_Z {
            out.fill(AIR);
            return;
        }
        if z.end <= 0 {
            out.fill(self.materials.bedrock);
            return;
        }
        let col = self.column(xy[0], xy[1]);
        for (o, wz) in out.iter_mut().zip(z) {
            *o = self.material_at(&col, xy[0], xy[1], wz);
        }
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.fill(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = 1i32 << at.level;
        let span = CHUNK_EDGE * e;
        let lo = at.min_voxel().map(|v| v as i32);
        let z0 = lo[2];
        let z1 = z0 + span - 1;

        if z0 > MAX_PEAK_Z {
            return ClipFill::Uniform(AIR);
        }
        if z1 < 0 {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        let (fz_lo, fz_hi) = self.footprint_z_bounds([lo[0], lo[1]], span);
        if z0 > fz_hi {
            return ClipFill::Uniform(AIR);
        }
        if z1 < fz_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        // Point-sample test column `lo + c * e + e / 2 - 1` matching `OutdoorSource` and `RuinsSource`.
        let half = e / 2 - 1;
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
            for cy in 0..CHUNK_EDGE {
                let ty = lo[1] + cy * e + half;
                let row = (cy * CHUNK_EDGE) as usize;
                for cx in 0..CHUNK_EDGE {
                    let c = self.column_with_pivots([lo[0] + cx * e + half, ty], &mut cache.pivots);
                    col_lo = col_lo.min(c.terrain);
                    col_hi = col_hi.max(c.water);
                    cols[row + cx as usize] = c;
                }
            }
        });

        if z0 + half > col_hi {
            return ClipFill::Uniform(AIR);
        }
        if z1 < col_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let bx0 = b[0] * BRICK_EDGE;
            let by0 = b[1] * BRICK_EDGE;
            let bz0 = b[2] * BRICK_EDGE;
            let wz_lo = z0 + bz0 * e + half;
            let wz_hi = z0 + (bz0 + BRICK_EDGE - 1) * e + half;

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
            if wz_lo > b_hi {
                out.set_brick(slot, Brick::Uniform(AIR));
                continue;
            }
            if wz_lo > b_terrain_hi && wz_hi <= LAKE_LEVEL {
                out.set_brick(slot, Brick::Uniform(self.materials.water));
                continue;
            }
            if wz_hi < b_lo - ROCK_SKIN_DEPTH - e {
                out.set_brick(slot, Brick::Uniform(self.materials.bedrock));
                continue;
            }
            out.set_brick(
                slot,
                Brick::from_fn(|[dx, dy, dz]| {
                    let tx = lo[0] + (bx0 + dx) * e + half;
                    let ty = lo[1] + (by0 + dy) * e + half;
                    let tz = z0 + (bz0 + dz) * e + half;
                    let col = &cols[((by0 + dy) * CHUNK_EDGE + bx0 + dx) as usize];
                    // Ensure the top solid cell in every column evaluates the surface material
                    // (`z = col.terrain`) so snow, scree, meadow and cobble stay consistent
                    // across clip levels 1..=5.
                    let sample_z = if tz <= col.terrain && tz + e > col.terrain {
                        col.terrain
                    } else {
                        tz
                    };
                    self.material_at(col, tx, ty, sample_z)
                }),
            );
        }
        ClipFill::Cells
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

#[cfg(test)]
mod macro_surface_tests {
    use super::*;
    use svet_world::lod::ClipChunk;

    /// Plan 0202 Phase 1: `MountainSource::macro_surface` is deterministic and matches `L5`
    /// `coarse_chunk` elevations (both land and glacial lake `LIQUID` columns) within half an
    /// `L5` cell (`<= 16` voxels).
    #[test]
    fn macro_surface_matches_l5_coarse_chunk_on_land_and_lake() {
        let src = MountainSource::standalone(1);
        let e: i32 = 32; // L5 cell edge
        let half = e / 2 - 1;
        let mut saw_land = false;
        let mut saw_lake = false;

        // Sample L5 clip chunk columns spanning the glacial lake (x~0, y~2000) and surrounding
        // high valley walls (x~2000..6000).
        let samples: [[i32; 2]; 6] = [
            [0, 2_000],
            [200, 3_200],
            [2_500, 2_000],
            [5_000, 4_000],
            [-4_000, 3_000],
            [12_000, 12_000],
        ];
        for [sx, sy] in samples {
            // Align to an L5 cell's test column `lo + c * e + half`.
            let cx_global = sx.div_euclid(e);
            let cy_global = sy.div_euclid(e);
            let vx = cx_global * e + half;
            let vy = cy_global * e + half;
            let ms = src
                .macro_surface([vx, vy], 160)
                .expect("MountainSource returns Some(MacroSurface)");
            assert_eq!(
                src.macro_surface([vx, vy], 160),
                Some(ms),
                "deterministic at ({vx}, {vy})"
            );
            assert_ne!(ms.material, AIR);

            // Inspect L5 coarse_chunk column at (cx_global, cy_global) across z chunks covering ms.
            let top_z = ms.liquid.map_or(ms.solid_z, |(lz, _)| lz.max(ms.solid_z));
            let chunk_x = cx_global.div_euclid(CHUNK_EDGE);
            let chunk_y = cy_global.div_euclid(CHUNK_EDGE);
            let lx = cx_global.rem_euclid(CHUNK_EDGE);
            let ly = cy_global.rem_euclid(CHUNK_EDGE);
            let cz_global = top_z.div_euclid(e);
            let chunk_z = cz_global.div_euclid(CHUNK_EDGE);

            let mut highest_non_air = i32::MIN;
            let mut highest_mat = AIR;
            for dz in -1..=1 {
                let at = ClipCoord::new(5, [chunk_x, chunk_y, chunk_z + dz]);
                let mut chunk = Chunk::default();
                let fill = src.coarse_chunk(at, MipRule::Half, &mut chunk);
                let clip = match fill {
                    ClipFill::Cells => ClipChunk::Cells(Box::new(chunk)),
                    ClipFill::Uniform(m) => ClipChunk::Uniform(m),
                    ClipFill::Unsupported => panic!("L5 must be supported"),
                };
                for lz in 0..CHUNK_EDGE {
                    let m = clip.cell([lx, ly, lz]);
                    if m != AIR {
                        let cell_top = ((chunk_z + dz) * CHUNK_EDGE + lz + 1) * e - 1;
                        if cell_top > highest_non_air {
                            highest_non_air = cell_top;
                            highest_mat = m;
                        }
                    }
                }
            }
            assert!(
                (top_z - highest_non_air).abs() <= e / 2,
                "at ({vx},{vy}): macro top_z={top_z}, L5 highest={highest_non_air}"
            );
            if let Some((lz, lm)) = ms.liquid {
                assert_eq!(lm, src.materials.water);
                assert_eq!(lz, LAKE_LEVEL);
                assert_eq!(highest_mat, src.materials.water);
                saw_lake = true;
            } else {
                saw_land = true;
            }
        }
        assert!(saw_land && saw_lake, "land={saw_land}, lake={saw_lake}");
    }
}
