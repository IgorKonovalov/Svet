//! Pure-integer monotonic Catmull-Rom bicubic Hermite DEM evaluator (`Plan 0203`).
//!
//! Evaluates exact rational `S = 300`-voxel Hermite cubics with Fritsch-Carlson monotonic
//! tangents so:
//! - first derivatives `(dz/dx, dz/dy)` are strictly `C^1`-continuous across every `30 m` post
//!   grid line (`0` `30 m` facet breaks under grazing sun),
//! - interpolated heights stay strictly inside each cell's local `[min, max]` (`0` cliff-base
//!   or flat-tarn ringing/overshoot), and
//! - arithmetic is 100% deterministic `i64` integer math across Linux, Windows and macOS.

use crate::dem::{DATUM_ASL_M, DemGrid, GRID_ORIGIN_POST, POST_STEP_VOXELS};

const S: i64 = POST_STEP_VOXELS as i64;
const S2: i64 = S * S;
const S3: i64 = S * S * S;
/// Sub-voxel fixed-point scale for intermediate row evaluations (`1` voxel = `16` `Q4` units;
/// `1` metre = `10` voxels = `160` `Q4` units).
const Q4_PER_M: i64 = 160;

/// Bicubic DEM sample at a world `(x, y)` voxel column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemSample {
    /// Integer Catmull-Rom bicubic base height in voxels relative to [`DATUM_ASL_M`] (`4,000 m`).
    pub z_vox: i32,
    /// Analytic bicubic `(dz/dx, dz/dy)` in `Q8` voxels/voxel (`256 = 45 deg`).
    pub grad_q8: [i32; 2],
    /// Negated Laplacian curvature (`> 0` convex arête/serac zone, `< 0` concave couloir/trough).
    pub curv_q8: i32,
}

/// Evaluates the monotonic Catmull-Rom bicubic DEM at world voxel `(x, y)`.
pub fn sample(dem: &DemGrid, x: i32, y: i32) -> DemSample {
    let sx = x + GRID_ORIGIN_POST * POST_STEP_VOXELS;
    let sy = y + GRID_ORIGIN_POST * POST_STEP_VOXELS;
    let ix = sx.div_euclid(POST_STEP_VOXELS);
    let iy = sy.div_euclid(POST_STEP_VOXELS);
    let ux = i64::from(sx.rem_euclid(POST_STEP_VOXELS));
    let uy = i64::from(sy.rem_euclid(POST_STEP_VOXELS));

    let mut row_v = [0i64; 4];
    let mut row_dx = [0i64; 4];

    for r in 0..4 {
        let py = iy + r as i32 - 1;
        let p = [0, 1, 2, 3].map(|c| {
            let m = dem.post_m(ix + c - 1, py);
            i64::from(m - DATUM_ASL_M) * Q4_PER_M
        });
        let (v, dv_dt) = eval_hermite_1d(p, ux);
        row_v[r] = v;
        row_dx[r] = dv_dt;
    }

    let (z_q4, dz_dy_dt) = eval_hermite_1d(row_v, uy);
    let (dz_dx_dt, _) = eval_hermite_1d(row_dx, uy);

    let z_vox = div_round(z_q4, 16) as i32;
    // `dv_dt` is in `Q4 / post`; divide by `S` voxels/post and multiply by `16` (`Q8 / Q4`).
    let gx_q8 = div_round(dz_dx_dt * 16, S) as i32;
    let gy_q8 = div_round(dz_dy_dt * 16, S) as i32;

    // Bilinearly interpolate the 4 corner discrete post Laplacians so `curv_q8` is strictly
    // `C^0`-continuous (`0` step jump) across every `30 m` (`300`-voxel) DEM post grid line.
    // Sign: `> 0` on convex peaks/arêtes, `< 0` in concave couloirs/troughs (`voxels / post^2`).
    let post_lap = |px: i32, py: i32| -> i64 {
        4 * i64::from(dem.post_m(px, py))
            - i64::from(dem.post_m(px - 1, py))
            - i64::from(dem.post_m(px + 1, py))
            - i64::from(dem.post_m(px, py - 1))
            - i64::from(dem.post_m(px, py + 1))
    };
    let l00 = post_lap(ix, iy);
    let l10 = post_lap(ix + 1, iy);
    let l01 = post_lap(ix, iy + 1);
    let l11 = post_lap(ix + 1, iy + 1);
    let wx0 = S - ux;
    let wy0 = S - uy;
    let lap_num = (l00 * wx0 + l10 * ux) * wy0 + (l01 * wx0 + l11 * ux) * uy;
    let curv_q8 = div_round(lap_num * 10, S2).clamp(-32_768, 32_767) as i32;

    DemSample {
        z_vox,
        grad_q8: [gx_q8, gy_q8],
        curv_q8,
    }
}

/// Evaluates `z_q4` (`1/16`-voxel fixed point) for sub-voxel continuity verification.
pub fn sample_z_q4(dem: &DemGrid, x: i32, y: i32) -> i64 {
    let sx = x + GRID_ORIGIN_POST * POST_STEP_VOXELS;
    let sy = y + GRID_ORIGIN_POST * POST_STEP_VOXELS;
    let ix = sx.div_euclid(POST_STEP_VOXELS);
    let iy = sy.div_euclid(POST_STEP_VOXELS);
    let ux = i64::from(sx.rem_euclid(POST_STEP_VOXELS));
    let uy = i64::from(sy.rem_euclid(POST_STEP_VOXELS));

    let row_v: [i64; 4] = std::array::from_fn(|r| {
        let py = iy + r as i32 - 1;
        let p =
            [0, 1, 2, 3].map(|c| i64::from(dem.post_m(ix + c - 1, py) - DATUM_ASL_M) * Q4_PER_M);
        eval_hermite_1d(p, ux).0
    });
    eval_hermite_1d(row_v, uy).0
}

/// Fritsch-Carlson monotonic Catmull-Rom tangent at `b` given `(a, b, c)`.
///
/// Equals `(c - a) / 2` on smooth monotone slopes, zeros at local extrema/flats (`0` overshoot),
/// and uses identical inputs on both sides of every grid boundary -> strict `C^1` continuity.
#[inline]
fn monotonic_tangent(a: i64, b: i64, c: i64) -> i64 {
    let d0 = b - a;
    let d1 = c - b;
    if (d0 >= 0 && d1 <= 0) || (d0 <= 0 && d1 >= 0) {
        return 0;
    }
    let raw = (d0 + d1) / 2;
    let lim = 3 * d0.abs().min(d1.abs());
    raw.clamp(-lim, lim)
}

/// Evaluates 1D cubic Hermite `(value, df/dt)` at `u in 0..=300` (`t = u / 300`).
#[inline]
fn eval_hermite_1d(p: [i64; 4], u: i64) -> (i64, i64) {
    let m0 = monotonic_tangent(p[0], p[1], p[2]);
    let m1 = monotonic_tangent(p[1], p[2], p[3]);
    let u2 = u * u;
    let u3 = u2 * u;

    let h00 = 2 * u3 - 3 * S * u2 + S3;
    let h10 = u3 - 2 * S * u2 + S2 * u;
    let h01 = -2 * u3 + 3 * S * u2;
    let h11 = u3 - S * u2;
    let val = div_round(h00 * p[1] + h10 * m0 + h01 * p[2] + h11 * m1, S3);

    let dh00 = 6 * u2 - 6 * S * u;
    let dh10 = 3 * u2 - 4 * S * u + S2;
    let dh01 = -6 * u2 + 6 * S * u;
    let dh11 = 3 * u2 - 2 * S * u;
    let df_dt = div_round(dh00 * p[1] + dh10 * m0 + dh01 * p[2] + dh11 * m1, S2);

    (val, df_dt)
}

/// Symmetric round-to-nearest integer division for positive denominator `d`.
#[inline]
const fn div_round(n: i64, d: i64) -> i64 {
    if n >= 0 {
        (n + d / 2) / d
    } else {
        (n - d / 2) / d
    }
}
