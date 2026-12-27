//! Pure-integer revolved and azimuth-waved volume builder (Plan 0200, ADR-0141).
//!
//! Evaluates closed-form piecewise-linear radial profiles with optional hollow interiors,
//! dual-harmonic azimuthal wave modulation, wavy rims, lateral lean and central top dimples.
//! Uses per-slice radial bounds into [`SparseBricks`] so tall narrow-stemmed volumes (up to
//! `400` voxels high) rasterise in a few milliseconds. Strictly plant-agnostic; zero floats.

use crate::fixed::isqrt;
use crate::grow::SparseBricks;
use crate::hash::mix64;
use crate::material::MaterialId;
use crate::prefab::Prefab;

/// Fixed-point trigonometric unit (`4096 = 1.0`).
pub(super) const TRIG_ONE: i64 = 4096;

/// First-quadrant cosine LUT for `256` angular steps (`0..=64` = `0..=90 deg`).
const COS_Q12: [i32; 65] = [
    4096, 4095, 4091, 4085, 4076, 4065, 4052, 4036, 4017, 3996, 3973, 3948, 3920, 3889, 3857, 3822,
    3784, 3745, 3703, 3659, 3612, 3564, 3513, 3461, 3406, 3349, 3290, 3229, 3166, 3102, 3035, 2967,
    2896, 2824, 2751, 2675, 2598, 2520, 2440, 2359, 2276, 2191, 2106, 2019, 1931, 1842, 1751, 1660,
    1567, 1474, 1380, 1285, 1189, 1092, 995, 897, 799, 700, 601, 501, 401, 301, 201, 101, 0,
];

/// `(cos, sin)` in `[-4096, 4096]` for `angle` in `1/256`ths of a full turn.
#[inline]
pub(super) fn dir256(angle: i32) -> [i64; 2] {
    let a = angle.rem_euclid(256) as usize;
    let cos = match a {
        0..=64 => COS_Q12[a],
        65..=128 => -COS_Q12[128 - a],
        129..=192 => -COS_Q12[a - 128],
        _ => COS_Q12[256 - a],
    };
    let s = (a + 192) & 255;
    let sin = match s {
        0..=64 => COS_Q12[s],
        65..=128 => -COS_Q12[128 - s],
        129..=192 => -COS_Q12[s - 128],
        _ => COS_Q12[256 - s],
    };
    [i64::from(cos), i64::from(sin)]
}

/// Pure-integer `atan2(y, x)` in `0..256` (`1/256`ths of a full turn) using [`COS_Q12`].
#[inline]
pub(super) fn atan2_256(y: i64, x: i64) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = x.abs();
    let ay = y.abs();
    let (maj, min, swap) = if ax >= ay {
        (ax, ay, false)
    } else {
        (ay, ax, true)
    };
    // Binary search `k in 0..=32` with `min * cos(k) <= maj * sin(k)`.
    let mut lo = 0usize;
    let mut hi = 32usize;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if min * i64::from(COS_Q12[mid]) <= maj * i64::from(COS_Q12[64 - mid]) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let oct = if swap { 64 - lo as i32 } else { lo as i32 };
    match (x >= 0, y >= 0) {
        (true, true) => oct,
        (false, true) => 128 - oct,
        (false, false) => 128 + oct,
        (true, false) => (256 - oct) & 255,
    }
}

/// One radial profile ring at height `z` in voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VesselRing {
    /// Height in voxels from `0` (ascending).
    pub z: u32,
    /// Outer radius in Q8 voxels (`256 = 1` voxel).
    pub outer_q8: u32,
    /// Inner hollow radius in Q8 voxels (`0` = solid disk).
    pub inner_q8: u32,
    /// Ring material.
    pub material: MaterialId,
}

/// Pure-integer revolved and azimuth-waved volume specification (Plan 0200).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VesselSpec<'a> {
    /// Deterministic seed (sets harmonic phase offsets).
    pub seed: u64,
    /// Profile rings sorted by ascending `z` (at least 2 rings).
    pub rings: &'a [VesselRing],
    /// Primary azimuthal wave harmonic (e.g. `3`; `0` = circular).
    pub wave_harmonic: u8,
    /// Primary wave radial amplitude in Q8 voxels.
    pub wave_amp_q8: u16,
    /// Secondary azimuthal wave harmonic (e.g. `5`; `0` = off).
    pub wave2_harmonic: u8,
    /// Secondary wave radial amplitude in Q8 voxels.
    pub wave2_amp_q8: u16,
    /// Vertical rim waviness amplitude in Q8 voxels near the top of the vessel.
    pub rim_wave_q8: u16,
    /// Lateral lean `[dx_q8, dy_q8]` applied smoothly from base (`0`) to top (`lean_q8`).
    pub lean_q8: [i32; 2],
    /// Central top-surface dimple depth in Q8 voxels (`0` = none).
    pub cap_dimple_q8: u16,
    /// Optional distinct inner-wall material when `inner_q8 > 0`.
    pub inner_material: Option<MaterialId>,
}

/// Evaluates `spec` into a tight [`Prefab`] resting flush at local `z = 0`.
///
/// # Panics
///
/// When `spec.rings.len() < 2` or ring heights are not non-decreasing.
pub fn vessel(spec: &VesselSpec<'_>) -> Prefab {
    let (lo, size, mut sparse) = alloc_vessel_bricks(spec, [0, 0, 0]);
    let bounds = paint_vessel_tracked(spec, [0, 0, 0], &mut sparse);
    let Some((b_lo, b_hi)) = bounds else {
        return sparse.prefab(lo, size);
    };
    let tight = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as u32);
    sparse.prefab(b_lo, tight)
}

/// Paints `spec` directly into `out` anchored at `origin` (`z = 0` ring at `origin[2]`).
///
/// # Panics
///
/// When `spec.rings.len() < 2` or ring heights are not non-decreasing.
pub fn paint_vessel(spec: &VesselSpec<'_>, origin: [i32; 3], out: &mut SparseBricks) {
    let _ = paint_vessel_tracked(spec, origin, out);
}

fn alloc_vessel_bricks(
    spec: &VesselSpec<'_>,
    origin: [i32; 3],
) -> ([i32; 3], [u32; 3], SparseBricks) {
    assert!(
        spec.rings.len() >= 2,
        "a vessel requires at least two profile rings"
    );
    let max_outer_q8 = spec.rings.iter().map(|r| r.outer_q8).max().unwrap_or(256);
    let wave_pad = i32::from(spec.wave_amp_q8) + i32::from(spec.wave2_amp_q8);
    let r_pad = ((max_outer_q8 as i32 + wave_pad) >> 8) + 3;
    let lean_x = (spec.lean_q8[0].abs() >> 8) + 2;
    let lean_y = (spec.lean_q8[1].abs() >> 8) + 2;
    let z_max =
        spec.rings.last().map_or(1, |r| r.z) as i32 + (i32::from(spec.rim_wave_q8) >> 8) + 3;
    let lo = [
        origin[0] - r_pad - lean_x,
        origin[1] - r_pad - lean_y,
        origin[2] - 1,
    ];
    let size = [
        (2 * (r_pad + lean_x) + 1) as u32,
        (2 * (r_pad + lean_y) + 1) as u32,
        (z_max + 2).max(1) as u32,
    ];
    (lo, size, SparseBricks::new(lo, size))
}

/// Evaluates `spec` into `out` and returns the inclusive written `[lo, hi]` bounds, if any.
fn paint_vessel_tracked(
    spec: &VesselSpec<'_>,
    origin: [i32; 3],
    out: &mut SparseBricks,
) -> Option<([i32; 3], [i32; 3])> {
    assert!(
        spec.rings.len() >= 2,
        "a vessel requires at least two profile rings"
    );
    for w in spec.rings.windows(2) {
        assert!(
            w[0].z <= w[1].z,
            "vessel rings must be sorted by ascending z"
        );
    }
    let z_first = spec.rings[0].z as i32;
    let z_last = spec.rings.last().expect("at least 2 rings").z as i32;
    let z_span = (z_last - z_first).max(1);
    let max_outer_q8 = spec
        .rings
        .iter()
        .map(|r| r.outer_q8)
        .max()
        .unwrap_or(256)
        .max(1) as i64;
    let rim_extra = (i32::from(spec.rim_wave_q8) + 255) >> 8;
    let z_top_scan = z_last + rim_extra;

    let h = mix64(spec.seed ^ 0x5E55_E100_0000_0001);
    let p1 = (h & 255) as i32;
    let p2 = ((h >> 8) & 255) as i32;
    let h1 = i32::from(spec.wave_harmonic);
    let h2 = i32::from(spec.wave2_harmonic);
    let a1 = i64::from(spec.wave_amp_q8);
    let a2 = i64::from(spec.wave2_amp_q8);
    let rim_amp = i64::from(spec.rim_wave_q8);
    let dimple = i64::from(spec.cap_dimple_q8);
    let has_wave = (h1 > 0 && a1 > 0) || (h2 > 0 && a2 > 0) || rim_amp > 0;

    // Precompute azimuthal wave LUTs once per vessel so the inner voxel loop skips trig.
    let mut w_unit_lut = [0i64; 256];
    let mut w_rim_lut = [0i64; 256];
    if has_wave {
        for ang in 0..256usize {
            let a = ang as i32;
            let w1 = if h1 > 0 { dir256(a * h1 + p1)[0] } else { 0 };
            let w2 = if h2 > 0 { dir256(a * h2 + p2)[0] } else { 0 };
            w_unit_lut[ang] = (w1 * a1 + w2 * a2) / TRIG_ONE;
            if rim_amp > 0 {
                w_rim_lut[ang] = ((w1 * 3 + w2 * 2) * rim_amp) / (5 * TRIG_ONE);
            }
        }
    }

    let mut b_lo = [i32::MAX; 3];
    let mut b_hi = [i32::MIN; 3];
    let mut wrote = false;

    for z in z_first..=z_top_scan {
        let sample_z = z.min(z_last) as u32;
        let (outer_q8, inner_q8, mat) = sample_rings(spec.rings, sample_z);
        if outer_q8 == 0 {
            continue;
        }
        let t_q8 = ((z - z_first).clamp(0, z_span) * 256) / z_span;
        // Quadratic lean curve for organic curved stalks.
        let t_quad = (t_q8 * t_q8) >> 8;
        let cx_q8 = (i64::from(spec.lean_q8[0]) * i64::from(t_quad)) >> 8;
        let cy_q8 = (i64::from(spec.lean_q8[1]) * i64::from(t_quad)) >> 8;
        let cx_i = (cx_q8 >> 8) as i32;
        let cy_i = (cy_q8 >> 8) as i32;

        // Scale radial wave proportionally to ring radius so narrow feet stay clean.
        let scale_q8 = (i64::from(outer_q8) * 256 / max_outer_q8).min(256);
        let max_wave = (((a1 + a2) * scale_q8) >> 8) + 2;
        let r_lim = ((i64::from(outer_q8) + max_wave) >> 8) as i32 + 2;
        let outer_hi = i64::from(outer_q8) + max_wave + 2;
        let outer_hi2 = outer_hi * outer_hi;
        let inner_lo = if inner_q8 > 0 {
            (i64::from(inner_q8) - (max_wave * 3) / 4 - 2).max(0)
        } else {
            0
        };
        let inner_lo2 = inner_lo * inner_lo;

        for dy in -r_lim..=r_lim {
            let vy_q8 = i64::from(cy_i + dy) * 256 - cy_q8;
            let vy2 = vy_q8 * vy_q8;
            if vy2 >= outer_hi2 {
                continue;
            }
            for dx in -r_lim..=r_lim {
                let vx_q8 = i64::from(cx_i + dx) * 256 - cx_q8;
                let r2 = vx_q8 * vx_q8 + vy2;
                if r2 >= outer_hi2 || (inner_lo > 0 && r2 < inner_lo2) {
                    continue;
                }
                let r_q8 = isqrt(r2 as u128) as i64;

                let (w_rad, w_rim) = if has_wave {
                    let ang = atan2_256(vy_q8, vx_q8) as usize;
                    ((w_unit_lut[ang] * scale_q8) >> 8, w_rim_lut[ang])
                } else {
                    (0, 0)
                };

                // Optional top-center dimple for concave-centered mushroom caps.
                let dimple_drop = if dimple > 0 && z >= z_last - ((dimple >> 8) as i32 + 2) {
                    let third = (i64::from(outer_q8) / 3).max(256);
                    if r_q8 < third {
                        dimple * (third - r_q8) / third
                    } else {
                        0
                    }
                } else {
                    0
                };

                let top_limit_q8 = i64::from(z_last) * 256 + w_rim - dimple_drop;
                if i64::from(z) * 256 > top_limit_q8 {
                    continue;
                }

                let eff_outer = (i64::from(outer_q8) + w_rad).max(0);
                if r_q8 > eff_outer {
                    continue;
                }
                let eff_inner = if inner_q8 > 0 {
                    (i64::from(inner_q8) + (w_rad * 3) / 4).max(0)
                } else {
                    0
                };
                if eff_inner > 0 && r_q8 < eff_inner {
                    continue;
                }

                let chosen = if eff_inner > 0 && r_q8 <= eff_inner + 256 {
                    spec.inner_material.unwrap_or(mat)
                } else {
                    mat
                };
                let p = [origin[0] + cx_i + dx, origin[1] + cy_i + dy, origin[2] + z];
                out.set(p, chosen);
                for k in 0..3 {
                    b_lo[k] = b_lo[k].min(p[k]);
                    b_hi[k] = b_hi[k].max(p[k]);
                }
                wrote = true;
            }
        }
    }
    wrote.then_some((b_lo, b_hi))
}

fn sample_rings(rings: &[VesselRing], z: u32) -> (u32, u32, MaterialId) {
    if z <= rings[0].z {
        return (rings[0].outer_q8, rings[0].inner_q8, rings[0].material);
    }
    for w in rings.windows(2) {
        if z <= w[1].z {
            let dz = w[1].z.saturating_sub(w[0].z);
            if dz == 0 {
                return (w[1].outer_q8, w[1].inner_q8, w[1].material);
            }
            let num = u64::from(z - w[0].z);
            let den = u64::from(dz);
            let lerp = |a: u32, b: u32| -> u32 {
                let a = i64::from(a);
                let b = i64::from(b);
                (a + ((b - a) * num as i64) / den as i64).max(0) as u32
            };
            let mat = if z == w[1].z {
                w[1].material
            } else {
                w[0].material
            };
            return (
                lerp(w[0].outer_q8, w[1].outer_q8),
                lerp(w[0].inner_q8, w[1].inner_q8),
                mat,
            );
        }
    }
    let last = rings.last().expect("non-empty rings");
    (last.outer_q8, last.inner_q8, last.material)
}
