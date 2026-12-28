//! Hanging Himalayan glacier seracs, tensile blue-ice crevasse bands and leeward snow cornices
//! (`Plan 0203 Phase 2`).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`, `0` wall clock).

use svet_world::hash::hash3;
use svet_world::noise::GradientNoise;

use crate::bicubic::DemSample;

/// Minimum elevation above `DATUM_ASL_M` (`4,000 m`) where hanging glacial ice aprons form
/// (`9,500` voxels = `4,950 m` ASL).
pub const GLACIER_MIN_Z: i32 = 9_500;
/// Maximum upward displacement from serac blocks and leeward cornices, in voxels.
pub const MAX_GLACIER_UP: i32 = 64;
/// Maximum downward carving from tensile blue-ice crevasse slots, in voxels.
pub const MAX_GLACIER_DOWN: i32 = 96;

const CREVASSE_WARP_SALT: u64 = 0x474C_4143_4352_4556;
const SERAC_WARP_SALT: u64 = 0x474C_4143_5345_5241;
const SERAC_CELL_SALT: u64 = 0x474C_4143_424C_4F43;
const CORNICE_SALT: u64 = 0x474C_4143_434F_524E;

/// Glacier surface modification evaluated at column `(x, y)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlacierSample {
    /// Signed height offset in voxels (`< 0` inside crevasse slots, `> 0` on seracs/cornices).
    pub delta_z: i32,
    /// Carved tensile crevasse depth in voxels (`>= 60` in active convex ice apron slots).
    pub crevasse_depth: i32,
    /// Positive stepped serac block elevation in voxels (`>= 30` on fractured icefalls).
    pub serac_step: i32,
    /// Glacial ice apron weight in `0..=256`.
    pub ice_q8: i32,
    /// Exposed blue glacial ice flag (`true` in crevasse walls/floors and steep serac risers).
    pub exposed_ice: bool,
    /// Sculpted leeward snow cornice flag.
    pub is_cornice: bool,
}

/// Evaluates hanging glacier crevasses, stepped serac blocks and leeward snow cornices for
/// column `(x, y)` with bicubic DEM state `dem` and slope magnitude `slope_q8` (`256 = 45 deg`).
pub fn sample(seed: u64, x: i32, y: i32, dem: &DemSample, slope_q8: i32) -> GlacierSample {
    if dem.z_vox < GLACIER_MIN_Z - 400 {
        return GlacierSample::default();
    }

    // Altitude ramp: starts gently at 4,910 m, full hanging-glacier intensity above 4,970 m.
    let alt_q8 = ((dem.z_vox - (GLACIER_MIN_Z - 400)) * 256 / 600).clamp(0, 256);

    // Leeward snow cornice along high sharp convex crests (`z > 5,100 m`, `curv_q8 > 24`,
    // leeward east/north-east of prevailing Himalayan westerly winds).
    let cornice_z = if dem.z_vox > 11_000 && dem.curv_q8 > 22 && slope_q8 < 460 {
        // East-facing / NE-facing leeward slope has `grad_q8[0] < 0` (drops toward +x east).
        let lee_q8 = (-dem.grad_q8[0] - dem.grad_q8[1] / 2).clamp(0, 256);
        let curv_w = ((dem.curv_q8 - 22) * 8).clamp(0, 256);
        let n_corn = GradientNoise::new(seed ^ CORNICE_SALT, 6)
            .sample2([x, y])
            .value;
        let mod_q8 = (160 + (n_corn >> 8)).clamp(64, 256);
        ((((42 * lee_q8 * curv_w) >> 16) * mod_q8) >> 8).min(44)
    } else {
        0
    };

    // Glacial ice aprons occupy moderate-to-steep slopes (`slope_q8 in 45..345`, ~10..53 deg)
    // above 4,950 m; convex bulges (`curv_q8 > 6`) fracture into deep tensile crevasses & seracs.
    if dem.z_vox <= GLACIER_MIN_Z || !(45..=350).contains(&slope_q8) {
        return GlacierSample {
            delta_z: cornice_z,
            is_cornice: cornice_z >= 8,
            ..GlacierSample::default()
        };
    }

    let slope_lo = ((slope_q8 - 45) * 6).clamp(0, 256);
    let slope_hi = ((350 - slope_q8) * 5).clamp(0, 256);
    let slope_w = slope_lo.min(slope_hi);
    let convex_w = ((dem.curv_q8 - 4) * 14).clamp(0, 256);
    // Broad upper glacier bowls (> 5,350 m) still hold glacial ice even at low curvature.
    let bowl_floor = ((dem.z_vox - 13_500) * 256 / 2_000).clamp(0, 140);
    let ice_q8 = ((((alt_q8 * slope_w) >> 8) * convex_w.max(bowl_floor)) >> 8).clamp(0, 256);

    if ice_q8 < 24 {
        return GlacierSample {
            delta_z: cornice_z,
            ice_q8,
            is_cornice: cornice_z >= 8,
            ..GlacierSample::default()
        };
    }

    // Compute local downslope unit direction `(dx_q8, dy_q8)` for transverse tensile crevasses.
    let (dx_q8, dy_q8) = if slope_q8 > 0 {
        (
            (-dem.grad_q8[0] * 256 / slope_q8).clamp(-256, 256),
            (-dem.grad_q8[1] * 256 / slope_q8).clamp(-256, 256),
        )
    } else {
        (256, 0)
    };

    // Warp along-flow coordinate so transverse crevasse bands bow naturally down-glacier.
    let warp_n = GradientNoise::new(seed ^ CREVASSE_WARP_SALT, 7)
        .sample2([x, y])
        .value;
    let warp_vox = (warp_n * 54) >> 15;
    let s_flow = ((i64::from(x) * i64::from(dx_q8) + i64::from(y) * i64::from(dy_q8)) >> 8) as i32
        + warp_vox;
    let s_cross =
        ((i64::from(-x) * i64::from(dy_q8) + i64::from(y) * i64::from(dx_q8)) >> 8) as i32;

    // Tensile crevasse bands: period 176 voxels (17.6 m), sharp V-slot width +-18 voxels (3.6 m),
    // carving 64..88 voxels (6.4..8.8 m >= 60 voxels) on convex ice aprons (`convex_w >= 120`).
    let period = 176;
    let band_idx = s_flow.div_euclid(period);
    let phase = s_flow.rem_euclid(period);
    let dist_center = (phase - period / 2).abs();
    // Modulate crevasse presence along cross-slope so slots taper naturally into ice bridges.
    let bridge_n = GradientNoise::new(seed ^ CREVASSE_WARP_SALT ^ 19, 8)
        .sample2([s_cross, band_idx * 97])
        .value;
    let bridge_q8 = (210 + (bridge_n >> 8)).clamp(90, 256);

    let crevasse_half_w = 20;
    let mut crevasse_depth = 0i32;
    if dist_center < crevasse_half_w && convex_w >= 80 {
        // Steep V-profile: 256 at center -> 0 at lip.
        let slot_q8 = ((crevasse_half_w - dist_center) * 256) / crevasse_half_w;
        // Sharpen walls slightly: `slot_q8` raised toward cliff-walled chasm.
        let wall_q8 = (slot_q8 * 3 + ((slot_q8 * slot_q8) >> 8)) >> 2;
        let tensile_w = ((ice_q8 * convex_w) >> 8).min(256);
        let max_slot = (92 * tensile_w) >> 8;
        crevasse_depth =
            ((((max_slot * wall_q8) >> 8) * bridge_q8) >> 8).clamp(0, MAX_GLACIER_DOWN);
    }

    // Fractured stepped hanging serac blocks on convex icefalls (`cell = 112` voxels = 11.2 m).
    let serac_warp = GradientNoise::new(seed ^ SERAC_WARP_SALT, 6)
        .sample2([x, y])
        .value;
    let sw = (serac_warp * 18) >> 15;
    let cell = 112;
    let bx = (x + sw).div_euclid(cell);
    let by = (y - sw).div_euclid(cell);
    let fx = (x + sw).rem_euclid(cell);
    let fy = (y - sw).rem_euclid(cell);
    let edge_dist = fx.min(cell - 1 - fx).min(fy).min(cell - 1 - fy);

    let mut serac_step = 0i32;
    let mut on_serac_face = false;
    if convex_w >= 80 && crevasse_depth < 12 {
        let h = hash3(seed ^ SERAC_CELL_SALT, [bx, by, 0]);
        // Quantized 3-tier serac tower height (0, 24, or 46 voxels) creating crisp >= 30-voxel
        // stepped ice blocks with steep fractured edges.
        let tier = match h % 5 {
            0 => 0,
            1 | 2 => 22,
            _ => 46,
        };
        let block_w = ((ice_q8 * convex_w) >> 8).min(256);
        let raw_step = (tier * block_w) >> 8;
        // Crisp 6-voxel steep bevel at block edges so risers read as fractured ice walls.
        let bevel_q8 = (edge_dist * 48).clamp(0, 256);
        serac_step = ((raw_step * bevel_q8) >> 8).clamp(0, MAX_GLACIER_UP);
        on_serac_face = raw_step >= 26 && edge_dist <= 8;
    }

    let delta_z =
        (serac_step + cornice_z - crevasse_depth).clamp(-MAX_GLACIER_DOWN, MAX_GLACIER_UP);
    // Expose blue glacial ice strictly inside carved crevasse slots and steep fractured serac
    // faces (never scattered across smooth snowfields).
    let exposed_ice = crevasse_depth >= 18 || on_serac_face;

    GlacierSample {
        delta_z,
        crevasse_depth,
        serac_step,
        ice_q8,
        exposed_ice,
        is_cornice: cornice_z >= 8 && crevasse_depth == 0,
    }
}
