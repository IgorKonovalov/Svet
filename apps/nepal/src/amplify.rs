//! Sub-`30 m` Himalayan amplification: fluted leucogranite crags, eroded snow couloirs
//! (`terrain::Erosion`), hanging glaciers (`glacier`), and hydrostatic glacial tarns (`tarns`)
//! (`Plan 0203 Phase 2`).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap` in `apps/nepal`, `0` wall clock).

#[cfg(any(test, feature = "test-support"))]
use std::cell::Cell;
use std::cell::RefCell;

use svet_world::hash::hash3;
use svet_world::noise::GradientNoise;
use svet_world::{AIR, MaterialId};
use terrain::erosion::{Erosion, ErosionOctave, Pivots};
use terrain::fbm::Height2;

use crate::bicubic::{self, DemSample};
use crate::dem::DemGrid;
use crate::glacier::{self, GlacierSample, MAX_GLACIER_DOWN, MAX_GLACIER_UP};
use crate::tarns;
use crate::{ROCK_SKIN_DEPTH, Rows};

const EROSION_SALT: u64 = 0x4E45_5045_524F_5349;
const FLUTE_BIG_SALT: u64 = 0x4E45_5046_4C55_5445;
const FLUTE_FINE_SALT: u64 = 0x4E45_5046_4C55_5446;
const SNOW_JITTER_SALT: u64 = 0x4E45_5053_4E4F_574A;
const STRATA_WARP_SALT: u64 = 0x4E45_5053_5452_4154;
const DITHER_SALT: u64 = 0x4E45_5044_4954_4852;

/// Maximum upward amplification from fluted granite ridges, erosion ribs, seracs & cornices.
pub const MAX_CRAG_UP: i32 = 96;
/// Maximum downward carving from sub-30 m erosion chutes & granite fractures (before tarns).
pub const MAX_CRAG_DOWN: i32 = 52;
/// Snowline base elevation in voxels relative to `DATUM_ASL_M = 4,000 m` (`4,850 m` ASL).
pub const SNOWLINE_BASE_Z: i32 = 8_500;
/// Slope threshold in `Q8` above which walls are steep granite (`tan(50 deg) * 256 = 305`).
pub const STEEP_GRANITE_SLOPE_Q8: i32 = 305;

const PIVOT_CACHE_LIMIT: usize = 32_768;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static COLUMN_EVALS: Cell<usize> = const { Cell::new(0) };
}

/// Resets the thread-local amplified column evaluation counter (measures uniform early-out rate).
#[cfg(any(test, feature = "test-support"))]
pub fn reset_column_evals() {
    COLUMN_EVALS.with(|c| c.set(0));
}

/// Returns the number of amplified column evaluations on this thread since [`reset_column_evals`].
#[cfg(any(test, feature = "test-support"))]
pub fn column_evals() -> usize {
    COLUMN_EVALS.with(Cell::get)
}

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

/// Builds the 3-octave sub-`30 m` [`terrain::Erosion`] filter (`25.6 m`, `12.8 m`, `6.4 m`)
/// that carves branching chutes and sharp ribs down steep Himalayan faces.
pub fn build_erosion(seed: u64) -> Erosion {
    Erosion {
        seed: seed ^ EROSION_SALT,
        octaves: vec![
            ErosionOctave {
                cell_log2: 8,
                amplitude: 18,
            },
            ErosionOctave {
                cell_log2: 7,
                amplitude: 10,
            },
            ErosionOctave {
                cell_log2: 6,
                amplitude: 5,
            },
        ],
        full_slope: 1 << 14, // full couloir depth from slope >= 0.25 (~14 deg)
    }
}

/// Complete amplified column state at world voxel `(x, y)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmplifiedColumn {
    /// Final solid surface voxel `z` (relative to `DATUM_ASL_M` = `4,000 m`).
    pub solid_z: i32,
    /// Hydrostatic water surface voxel `z` (`== solid_z` on dry ground, `> solid_z` in tarns).
    pub water_z: i32,
    /// Bicubic base DEM height before sub-`30 m` amplification.
    pub base_z: i32,
    /// Effective slope magnitude in `Q8` voxels/voxel (`256 = 45 deg`, `305 = 50 deg`).
    pub slope_q8: i32,
    /// Bicubic Laplacian curvature (`> 0` convex arête/serac, `< 0` concave couloir).
    pub curv_q8: i32,
    /// Signed sub-`30 m` erosion offset in voxels (`< 0` eroded chute/couloir, `> 0` convex rib).
    pub erode_vox: i32,
    /// Glacier feature state at this column.
    pub glacier: GlacierSample,
    /// Snow retention weight in `0..=256`.
    pub snow_q8: i32,
    /// Subalpine turf weight in `0..=256`.
    pub turf_q8: i32,
    /// Moraine/scree apron weight in `0..=256`.
    pub moraine_q8: i32,
}

impl AmplifiedColumn {
    /// Highest non-air voxel `z` in this column (max of solid ground and tarn water).
    #[inline]
    pub const fn top_z(&self) -> i32 {
        if self.water_z > self.solid_z {
            self.water_z
        } else {
            self.solid_z
        }
    }
}

/// Fast Nyquist-safe single-column macro evaluation for `WorldSource::macro_surface` at
/// `FarSkirt` cell sizes (`cell_voxels >= 160`, i.e., `16..128 m` rings `4..20 km` away):
/// evaluates smooth bicubic height, ridge-crest sharpening and hydrostatic tarns only —
/// skipping `10 cm`-scale crevasse/serac blue-ice hits and sub-Nyquist `terrain::Erosion` so
/// `4..20 km` mountains stay crisp and coherent with zero `64 m` cyan/grey squares.
pub fn macro_column(seed: u64, dem: &DemGrid, x: i32, y: i32) -> AmplifiedColumn {
    let base = bicubic::sample(dem, x, y);
    let slope_q8 =
        (i64::from(base.grad_q8[0]).pow(2) + i64::from(base.grad_q8[1]).pow(2)).isqrt() as i32;
    let tarn_hit = tarns::sample(seed, x, y, base.z_vox);
    let in_tarn_water = tarn_hit.is_some_and(|t| t.water_z > t.bed_z);
    // Smooth spire sharpening on high convex ridges (`curv_q8 > 14`, `z > 5,400 m`) without
    // high-frequency 1.6-6.4 m crag noise or 10 cm blue-ice crevasses.
    let spire_z = if !in_tarn_water && base.z_vox > 14_000 && base.curv_q8 > 14 {
        let alt_w = ((base.z_vox - 14_000) * 256 / 10_000).clamp(0, 256);
        let curv_w = ((base.curv_q8 - 14) * 6).clamp(0, 256);
        ((((48 * alt_w) >> 8) * curv_w) >> 8).min(48)
    } else {
        0
    };
    let glacier = GlacierSample::default();
    let (solid_z, water_z) = if let Some(tarn) = tarn_hit {
        if tarn.water_z > tarn.bed_z {
            (tarn.bed_z, tarn.water_z)
        } else if tarn.in_basin {
            let blend_q8 = ((tarn.bed_z - tarn.level_z) * 256 / 40).clamp(0, 256);
            let s = (tarn.bed_z + ((spire_z * blend_q8) >> 8)).max(tarn.level_z);
            (s, s)
        } else {
            let s = tarn.bed_z + ((spire_z * tarn.outer_amp_q8) >> 8);
            (s, s)
        }
    } else {
        let s = base.z_vox + spire_z;
        (s, s)
    };
    let (snow_q8, turf_q8, moraine_q8) = surface_weights(
        seed,
        x,
        y,
        solid_z,
        slope_q8,
        base.grad_q8[1],
        base.curv_q8,
        0,
        &glacier,
    );
    AmplifiedColumn {
        solid_z,
        water_z,
        base_z: base.z_vox,
        slope_q8,
        curv_q8: base.curv_q8,
        erode_vox: 0,
        glacier,
        snow_q8,
        turf_q8,
        moraine_q8,
    }
}

/// Nyquist-safe coherent material classification for `4..20 km` `FarSkirt` cells
/// (`cell_voxels >= 160`): zero per-voxel random dither, zero `10 cm` crevasse blue-ice, and
/// smooth snow -> firn -> granite/gneiss alpine transitions on far walls.
#[inline]
pub fn macro_material(rows: &Rows, col: &AmplifiedColumn) -> MaterialId {
    if col.water_z > col.solid_z {
        return rows.scree;
    }
    if col.snow_q8 >= 150 {
        return rows.snow;
    }
    if col.snow_q8 >= 64 && col.solid_z >= 9_000 {
        return rows.firn;
    }
    if col.slope_q8 >= 235 || col.solid_z > 9_200 {
        return if col.curv_q8 > 10 && col.solid_z > 14_500 {
            rows.granite
        } else {
            rows.gneiss
        };
    }
    if col.turf_q8 >= 128 {
        return rows.turf;
    }
    if col.moraine_q8 >= 140 {
        rows.moraine
    } else {
        rows.scree
    }
}

/// Evaluates an [`AmplifiedColumn`] at `(x, y)` using the thread-local erosion pivot cache.
pub fn column(seed: u64, dem: &DemGrid, erosion: &Erosion, x: i32, y: i32) -> AmplifiedColumn {
    EROSION_CACHE.with_borrow_mut(|cache| {
        if cache.seed != seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
            cache.seed = seed;
            cache.pivots.clear();
        }
        column_with_pivots(seed, dem, erosion, x, y, &mut cache.pivots)
    })
}

/// Evaluates a full square grid of columns sharing a single thread-local `Pivots` borrow.
pub fn fill_columns(
    seed: u64,
    dem: &DemGrid,
    erosion: &Erosion,
    origin_xy: [i32; 2],
    dims: [i32; 2],
    step: i32,
    out: &mut Vec<AmplifiedColumn>,
) -> (i32, i32) {
    out.clear();
    out.reserve((dims[0] * dims[1]) as usize);
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    EROSION_CACHE.with_borrow_mut(|cache| {
        if cache.seed != seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
            cache.seed = seed;
            cache.pivots.clear();
        }
        for dy in 0..dims[1] {
            let wy = origin_xy[1] + dy * step;
            for dx in 0..dims[0] {
                let wx = origin_xy[0] + dx * step;
                let c = column_with_pivots(seed, dem, erosion, wx, wy, &mut cache.pivots);
                lo = lo.min(c.solid_z);
                hi = hi.max(c.top_z());
                out.push(c);
            }
        }
    });
    (lo, hi)
}

/// Evaluates one amplified column with a caller-owned `Pivots` cache.
pub fn column_with_pivots(
    seed: u64,
    dem: &DemGrid,
    erosion: &Erosion,
    x: i32,
    y: i32,
    pivots: &mut Pivots,
) -> AmplifiedColumn {
    #[cfg(any(test, feature = "test-support"))]
    COLUMN_EVALS.with(|c| c.set(c.get() + 1));

    let base = bicubic::sample(dem, x, y);
    let base_slope_q8 =
        (i64::from(base.grad_q8[0]).pow(2) + i64::from(base.grad_q8[1]).pow(2)).isqrt() as i32;

    // Evaluate tarn basin first: calm water bowls dampen sub-30 m rock erosion smoothly.
    let tarn_hit = tarns::sample(seed, x, y, base.z_vox);
    let in_tarn_water = tarn_hit.is_some_and(|t| t.water_z > t.bed_z);

    // Sub-30 m branching couloir & rib erosion (skipped on flat tarn beds for speed & cleanliness).
    let (erode_vox, erode_grad_q8) = if in_tarn_water || base_slope_q8 < 24 {
        (0, [0, 0])
    } else {
        let delta = {
            let mut eroder = erosion.over_with(|q| dem_to_height2(dem, q), pivots);
            eroder.delta([x, y])
        };
        let mask_q8 = ((base_slope_q8 - 24) * 256 / 96).clamp(0, 256);
        let h_vox = (((delta.height >> 16) as i32) * mask_q8) >> 8;
        let gx = (((delta.grad[0] >> 8) as i32) * mask_q8) >> 8;
        let gy = (((delta.grad[1] >> 8) as i32) * mask_q8) >> 8;
        (h_vox.clamp(-36, 36), [gx, gy])
    };

    let gx_eff = base.grad_q8[0] + erode_grad_q8[0];
    let gy_eff = base.grad_q8[1] + erode_grad_q8[1];
    let slope_q8 = (i64::from(gx_eff).pow(2) + i64::from(gy_eff).pow(2)).isqrt() as i32;

    // Fluted leucogranite crags & knife-edge arête crest sharpening on steep convex rock walls
    // (`slope > 50 deg` / `slope_q8 >= 305` or high convex ridges).
    let crag_z = if in_tarn_water {
        0
    } else {
        fluted_crag_delta(seed, x, y, &base, slope_q8)
    };

    // Hanging glacier crevasses, stepped seracs & leeward snow cornices (`z > 4,950 m`).
    let glacier = if in_tarn_water {
        GlacierSample::default()
    } else {
        glacier::sample(seed, x, y, &base, slope_q8)
    };

    let amp_delta = erode_vox + crag_z + glacier.delta_z;
    let (solid_z, water_z) = if let Some(tarn) = tarn_hit {
        if tarn.water_z > tarn.bed_z {
            (tarn.bed_z, tarn.water_z)
        } else if tarn.in_basin {
            // Smooth shoreline blend from basin lip to amplified surrounding moraine without
            // letting negative erosion drop the inner rim below hydrostatic `level_z`.
            let blend_q8 = ((tarn.bed_z - tarn.level_z) * 256 / 40).clamp(0, 256);
            let s = (tarn.bed_z + ((amp_delta * blend_q8) >> 8)).max(tarn.level_z);
            (s, s)
        } else {
            // Outer terminal-moraine embankment tapers smoothly back to natural `base_z + amp_delta`.
            let s = tarn.bed_z + ((amp_delta * tarn.outer_amp_q8) >> 8);
            (s, s)
        }
    } else {
        let s = base.z_vox + amp_delta;
        (s, s)
    };

    let (snow_q8, turf_q8, moraine_q8) = surface_weights(
        seed,
        x,
        y,
        solid_z,
        slope_q8,
        base.grad_q8[1],
        base.curv_q8,
        erode_vox,
        &glacier,
    );

    AmplifiedColumn {
        solid_z,
        water_z,
        base_z: base.z_vox,
        slope_q8,
        curv_q8: base.curv_q8,
        erode_vox,
        glacier,
        snow_q8,
        turf_q8,
        moraine_q8,
    }
}

/// Conservative analytical `(z_lo, z_hi)` bounds for the amplified terrain + tarn water over
/// world voxel rectangle `lo_xy..=hi_xy`.
///
/// Tightly brackets all sub-`30 m` amplification (crags, erosion, seracs, crevasses, tarns) so
/// `> 90 %` of air and deep-crust chunks across the `45,000`-voxel vertical span early-out as
/// uniform without per-voxel noise evaluation.
pub fn footprint_z_bounds(dem: &DemGrid, lo_xy: [i32; 2], hi_xy: [i32; 2]) -> (i32, i32) {
    let (dem_lo, dem_hi) = dem.footprint_z_bounds(lo_xy, hi_xy);
    let (tarn_down, tarn_top_max) = tarns::footprint_bounds(lo_xy, hi_xy);

    let glacier_active = dem_hi >= glacier::GLACIER_MIN_Z - 400;
    let max_up = MAX_CRAG_UP + if glacier_active { MAX_GLACIER_UP } else { 0 };
    let max_down =
        (MAX_CRAG_DOWN + if glacier_active { MAX_GLACIER_DOWN } else { 0 }).max(tarn_down + 16);

    let z_lo = dem_lo - max_down;
    let z_hi = dem_hi.max(tarn_top_max) + max_up;
    (z_lo, z_hi)
}

/// Resolves voxel material at `(x, y, z)` for amplified column `col` at full detail.
#[inline]
pub fn material_at(
    seed: u64,
    rows: &Rows,
    col: &AmplifiedColumn,
    x: i32,
    y: i32,
    z: i32,
) -> MaterialId {
    material_at_lod(seed, rows, col, x, y, z, false)
}

/// Resolves voxel material at `(x, y, z)` for amplified column `col`. When `coarse_far` is true
/// (`L3..L5`, cell edge `>= 0.8 m`), narrow sub-cell crevasse/serac blue-ice hits map to `firn`
/// so far snowfields stay clean without isolated cyan speckle.
#[inline]
pub fn material_at_lod(
    seed: u64,
    rows: &Rows,
    col: &AmplifiedColumn,
    x: i32,
    y: i32,
    z: i32,
    coarse_far: bool,
) -> MaterialId {
    if z > col.solid_z {
        if z <= col.water_z {
            return rows.water;
        }
        return AIR;
    }

    // Deep subsurface crust is uniform dark Himalayan gneiss bedrock.
    if z < col.solid_z - ROCK_SKIN_DEPTH {
        return rows.gneiss;
    }

    // Underwater tarn floor: pale glacial silt & cobble scree.
    if col.water_z > col.solid_z {
        return if z >= col.solid_z - 8 {
            rows.scree
        } else {
            rows.moraine
        };
    }

    // Exposed hanging-glacier blue ice in tensile crevasse walls/floors and steep serac faces
    // (suppressed to pale firn on coarse `L3..L5` clips where cells exceed serac face width).
    if col.glacier.exposed_ice && z >= col.solid_z - 28 {
        return if coarse_far { rows.firn } else { rows.ice };
    }
    if col.glacier.crevasse_depth >= 12 && z >= col.solid_z - 36 {
        return if coarse_far { rows.firn } else { rows.ice };
    }

    // Sculpted leeward snow cornices and snow/firn mantle.
    let depth = col.solid_z - z;
    if col.glacier.is_cornice && depth <= 24 {
        return rows.snow;
    }
    if col.snow_q8 > 0 && depth <= 10 {
        let dither = (hash3(seed ^ DITHER_SALT, [x, y, 0]) & 255) as i32;
        if col.snow_q8 >= 248 || dither < col.snow_q8 {
            if col.glacier.ice_q8 >= 150 && (depth >= 4 || col.glacier.serac_step >= 16) {
                return rows.firn;
            }
            return rows.snow;
        }
    }

    // Steep granite & gneiss rock walls (`slope > 50 deg` or bare high rock): exposed dipping
    // bands of dark Himalayan gneiss and pale Miocene leucogranite strata.
    if col.slope_q8 >= 240 || col.solid_z > 8_800 {
        return granite_strata(seed, rows, x, y, z, col.curv_q8);
    }

    // Subalpine valley turf benches below the snowline (`< 4,650 m` ASL).
    if col.turf_q8 > 0 && depth <= 6 {
        let dither = (hash3(seed ^ DITHER_SALT ^ 7, [x, y, 0]) & 255) as i32;
        if col.turf_q8 >= 240 || dither < col.turf_q8 {
            return rows.turf;
        }
    }

    // Lateral/terminal moraine aprons & talus scree.
    if col.moraine_q8 >= 140 {
        rows.moraine
    } else {
        rows.scree
    }
}

/// Irregular steep-dipping (`~65 deg`) Miocene leucogranite pluton intrusions, fractured veins
/// and vertical couloir streaks over dark Himalayan gneiss (zero periodic horizontal zebra bands).
#[inline]
fn granite_strata(seed: u64, rows: &Rows, x: i32, y: i32, z: i32, curv_q8: i32) -> MaterialId {
    // Broad 3D irregular leucogranite pluton patches tilted steeply (~63 deg) along the wall.
    let n_patch = GradientNoise::new(seed ^ STRATA_WARP_SALT, 8)
        .sample2([x + (z >> 1), y - (z / 3)])
        .value;
    // Steeply dipping narrow pale granite veins & fracture dikes (~68 deg dip).
    let n_vein = GradientNoise::new(seed ^ STRATA_WARP_SALT ^ 0x5A, 6)
        .sample2([x * 2 + z, y * 2 - (z >> 1)])
        .value;
    // Vertical downslope couloir / weathering streak modulation (`(x, y)` only, no `z` striping).
    let n_streak = GradientNoise::new(seed ^ STRATA_WARP_SALT ^ 0xA5, 5)
        .sample2([x, y])
        .value;

    let vein_ridge = 32_768 - n_vein.abs();
    // Smooth clamped linear ramp: convex arêtes expose more pale leucogranite; shaded concave
    // faces read darker gneiss (zero binary curvature step).
    let curv_bias = ((curv_q8 + 6) * 225 - 1_800).clamp(-1_800, 3_600);
    let score = (n_patch >> 1) + ((vein_ridge - 16_384) >> 1) + (n_streak >> 2) + curv_bias;
    if score >= 1_200 {
        rows.granite
    } else {
        rows.gneiss
    }
}

/// Sub-`30 m` fluted granite crag and sharp arête crest amplification (clamped to
/// `[-16, MAX_CRAG_UP - 36]`, keeping `erode + crag` strictly inside `[-MAX_CRAG_DOWN, MAX_CRAG_UP]`).
#[inline]
fn fluted_crag_delta(seed: u64, x: i32, y: i32, base: &DemSample, slope_q8: i32) -> i32 {
    if slope_q8 < 140 && base.curv_q8 <= 16 {
        return 0;
    }
    let n_big = GradientNoise::new(seed ^ FLUTE_BIG_SALT, 6)
        .sample2([x, y])
        .value;
    let n_fine = GradientNoise::new(seed ^ FLUTE_FINE_SALT, 4)
        .sample2([x, y])
        .value;
    // Ridged fluting (`0..=32_768`, sharp positive ribs & narrow grooves).
    let ridge_big = 32_768 - n_big.abs();
    let ridge_fine = 32_768 - n_fine.abs();

    // Gate fluting smoothly onto steep granite walls (`slope_q8 >= 160` -> full at `320`).
    let steep_w = ((slope_q8 - 140) * 256 / 180).clamp(0, 256);
    let flute = ((((ridge_big - 16_384) * 24 + (ridge_fine - 16_384) * 10) >> 15) * steep_w) >> 8;

    // Knife-edge arête crest restoration on high convex summits (`curv_q8 > 14`, `z > 14_000`
    // = `5,400 m` ASL): sharpens 30 m radar-averaged peaks like Ama Dablam & Lhotse back to
    // crisp pyramidal spires without bloating lower valleys.
    let spire_boost = if base.z_vox > 14_000 && base.curv_q8 > 14 {
        let alt_w = ((base.z_vox - 14_000) * 256 / 10_000).clamp(0, 256);
        let curv_w = ((base.curv_q8 - 14) * 6).clamp(0, 256);
        let sharp = (((ridge_big * 64) >> 15) + 28).min(82);
        ((((sharp * alt_w) >> 8) * curv_w) >> 8).min(56)
    } else {
        0
    };

    (flute + spire_boost).clamp(-16, 60)
}

#[allow(
    clippy::too_many_arguments,
    reason = "pure column material-weight kernel sharing already-computed slope/curvature/glacier state"
)]
#[inline]
fn surface_weights(
    seed: u64,
    x: i32,
    y: i32,
    solid_z: i32,
    slope_q8: i32,
    grad_y_q8: i32,
    curv_q8: i32,
    erode_vox: i32,
    glacier: &GlacierSample,
) -> (i32, i32, i32) {
    // Aspect-modulated snowline (`4,200..4,850 m` ASL): north-facing slopes (`grad_y_q8 < 0`)
    // hold snow ~450 m lower; concave eroded couloirs hold snow deep into rock faces!
    let aspect_north_q8 = if slope_q8 > 0 {
        ((-grad_y_q8 * 256) / slope_q8).clamp(-256, 256)
    } else {
        0
    };
    let n_snow = GradientNoise::new(seed ^ SNOW_JITTER_SALT, 9)
        .sample2([x, y])
        .value;
    let n_snow_fine = GradientNoise::new(seed ^ SNOW_JITTER_SALT ^ 0x3C, 6)
        .sample2([x, y])
        .value;
    let snow_jitter = (n_snow * 520 + n_snow_fine * 160) >> 15;
    let aspect_shift = (aspect_north_q8 * 1_600) >> 8;

    // Multi-scale organic curvature perturbation so snow-to-scree iso-contours curve naturally
    // with zero axis-aligned 30 m grid lines.
    let curv_eff = curv_q8 + ((n_snow >> 12) + (n_snow_fine >> 13));

    // Concave chutes (`curv_eff < 0` or `erode_vox < 0`) collect windblown snow couloirs.
    let concavity = (-erode_vox).max(0) * 95 + (-curv_eff).max(0) * 35;
    let couloir_bonus = concavity.min(3_200);
    let eff_z = solid_z + snow_jitter + aspect_shift + couloir_bonus;

    // Smooth clamped linear ramps for snow retention slope: steep convex granite walls
    // (`slope_q8 >= 305`, `curv_eff > 2`) shed snow cleanly while concave chutes smoothly ramp
    // retention up to ~65 deg (`slope_q8 = 560`) with zero binary curvature/erosion steps.
    let erode_chute_q8 = ((-erode_vox - 1) * 48).clamp(0, 256);
    let curv_chute_q8 = ((-curv_eff - 2) * 24).clamp(0, 256);
    let chute_q8 = erode_chute_q8.max(curv_chute_q8);
    let convex_q8 = ((curv_eff - 2) * 20).clamp(0, 256);
    let neutral_slope = 310 + ((solid_z - 20_000).max(0) / 140).min(60);
    let convex_slope = 265 + ((solid_z - 28_000).max(0) / 160).min(30);
    let base_slope = neutral_slope - (((neutral_slope - convex_slope) * convex_q8) >> 8);
    let max_snow_slope = base_slope + (((560 - base_slope) * chute_q8) >> 8);
    let slope_keep = ((max_snow_slope - slope_q8) * 4).clamp(0, 256);
    let alt_snow = ((eff_z - (SNOWLINE_BASE_Z - 600)) * 256 / 1_200).clamp(0, 256);
    let mut snow_q8 = ((alt_snow * slope_keep) >> 8).clamp(0, 256);
    if glacier.ice_q8 >= 120 && !glacier.exposed_ice && glacier.crevasse_depth == 0 {
        snow_q8 = snow_q8.max(220);
    }

    // Subalpine dry meadow turf strictly below the aspect-modulated snowline (`< 4,650 m` ASL)
    // on gentle-to-moderate valley benches (`slope_q8 < 185`).
    let turf_z = solid_z + ((aspect_north_q8 * 600) >> 8);
    let turf_alt = ((6_500 - turf_z) * 256 / 1_200).clamp(0, 256);
    let turf_slope = ((190 - slope_q8) * 3).clamp(0, 256);
    let turf_q8 = ((((turf_alt * turf_slope) >> 8) * (256 - snow_q8)) >> 8).clamp(0, 256);

    // Glacial moraine aprons on moderate slopes (`slope_q8 in 70..250`) and valley troughs.
    let moraine_q8 = if slope_q8 < 245 && solid_z < 12_500 {
        ((245 - slope_q8) * 2).clamp(0, 256)
    } else {
        0
    };

    (snow_q8, turf_q8, moraine_q8)
}

/// Adapts [`bicubic::sample`] into [`terrain::fbm::Height2`] (`Q16` voxels) for `terrain::Erosion`.
#[inline]
fn dem_to_height2(dem: &DemGrid, p: [i32; 2]) -> Height2 {
    let s = bicubic::sample(dem, p[0], p[1]);
    Height2 {
        height: i64::from(s.z_vox) << 16,
        grad: [i64::from(s.grad_q8[0]) << 8, i64::from(s.grad_q8[1]) << 8],
    }
}
