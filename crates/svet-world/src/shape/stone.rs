//! Pure-integer cube-projected warped stone volume builder (Plan 0200, ADR-0141).
//!
//! Builds watertight 6-connected erratic boulders, horizontal-bedding outcrops and damped-bedding
//! scree clasts resting flush at `z = 0`. Strictly plant- and biome-agnostic; zero floats.

use std::collections::VecDeque;

use crate::fixed::isqrt;
use crate::hash::{SplitMix64, ValueNoise, hash3, mix64};
use crate::material::MaterialId;
use crate::prefab::Prefab;
use crate::shape::vessel::{TRIG_ONE, dir256};

const ANGULAR_SALT: u64 = 0x570E_A460_0000_0001;
const DETAIL_SALT: u64 = 0x570E_DE7A_0000_0002;
const CUTS_SALT: u64 = 0x570E_C075_0000_0003;
const STRATA_SALT: u64 = 0x570E_574A_0000_0004;

/// Pure-integer specification for a cube-projected warped stone volume (Plan 0200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoneSpec {
    /// Deterministic seed.
    pub seed: u64,
    /// Half-extents `[rx, ry, rz]` in voxels before settling `min_z` to `0` (each `>= 1`).
    pub radii: [u32; 3],
    /// Planar fracture facets (`0` = smooth rounded cobble, `4..=8` = angular erratic).
    pub cuts: u8,
    /// Horizontal bedding spacing in voxels (`0` = massive unbedded stone).
    pub strata_period: u8,
    /// Bedding lip relief amplitude in `1/256`ths of radius (`0` = smooth walls).
    pub strata_ledge_q8: u8,
    /// Secondary stratum band weight in `0..=255` (`255` = full horizontal bedding;
    /// `<= 56` (`0.22x`) damps bedding on tilted scree blocks so they never read as wood grain).
    pub strata_weight_q8: u8,
    /// Primary stone material.
    pub primary: MaterialId,
    /// Optional secondary stratum / clast material.
    pub band: Option<MaterialId>,
}

/// Builds a watertight, 6-connected stone [`Prefab`] resting flush at local `z = 0`.
///
/// # Panics
///
/// When any radius in `spec.radii` is `0`.
pub fn stone_boulder(spec: &StoneSpec) -> Prefab {
    assert!(
        spec.radii.iter().all(|&r| r > 0),
        "stone radii must be at least 1"
    );
    let r = spec.radii.map(i128::from);
    let half = spec.radii.map(|rk| rk as i32 + (rk as i32 / 3).max(2) + 2);
    let size = half.map(|h| (2 * h + 1) as u32);

    let angular = ValueNoise::new(mix64(spec.seed ^ ANGULAR_SALT), 3);
    let detail_log2 = spec
        .radii
        .iter()
        .copied()
        .min()
        .unwrap_or(2)
        .ilog2()
        .saturating_sub(1)
        .clamp(1, 4);
    let detail = ValueNoise::new(mix64(spec.seed ^ DETAIL_SALT), detail_log2);
    let planes = fracture_planes(spec);

    let prod = r[0] * r[0] * r[1] * r[1] * r[2] * r[2];
    let cross = [
        r[1] * r[1] * r[2] * r[2],
        r[0] * r[0] * r[2] * r[2],
        r[0] * r[0] * r[1] * r[1],
    ];
    let period = i32::from(spec.strata_period);
    let ledge_eff =
        (i32::from(spec.strata_ledge_q8) * i32::from(spec.strata_weight_q8).max(32)) / 255;

    let mut grid = BoolGrid::new(size);
    for z in 0..size[2] {
        let dz = z as i32 - half[2];
        for y in 0..size[1] {
            let dy = y as i32 - half[1];
            for x in 0..size[0] {
                let dx = x as i32 - half[0];
                let p = [dx, dy, dz];
                if !inside_planes(p, &planes) {
                    continue;
                }
                // Cube-projected angular harmonic warp: project onto ±16 cube face so poles
                // never pinch.
                let m = dx.abs().max(dy.abs()).max(dz.abs()).max(1);
                let cp = [dx * 16 / m, dy * 16 / m, dz * 16 / m];
                let n_ang = (angular.sample(cp) * 38) >> 15;
                let n_det = (detail.sample(p) * 18) >> 15;
                let ledge = if period >= 2 && ledge_eff > 0 {
                    let wobble = ((detail.sample([dx, dy, dz / 2]) >> 14) as i32).clamp(-1, 1);
                    let ph = (dz + half[2] + wobble).rem_euclid(period);
                    let saw = if ph == 0 {
                        -128
                    } else if ph * 2 <= period {
                        96
                    } else {
                        24
                    };
                    i64::from(saw * ledge_eff / 128)
                } else {
                    0
                };
                let thresh = (256 + n_ang + n_det + ledge).clamp(96, 360) as i128;
                let lhs = 256
                    * (i128::from(dx) * i128::from(dx) * cross[0]
                        + i128::from(dy) * i128::from(dy) * cross[1]
                        + i128::from(dz) * i128::from(dz) * cross[2]);
                if lhs <= thresh * prod {
                    grid.set([x, y, z], true);
                }
            }
        }
    }

    // Keep the main 6-connected solid component nearest the centre and seal any enclosed air.
    let center = half.map(|h| h as u32);
    let seed_cell = nearest_solid(&grid, center).unwrap_or(center);
    if !grid.get(seed_cell) {
        grid.set(seed_cell, true);
    }
    let connected = grid.reached_from(&[seed_cell], true);
    let boundary: Vec<[u32; 3]> = connected
        .cells()
        .filter(|&l| (0..3).any(|k| l[k] == 0 || l[k] + 1 == size[k]) && !connected.get(l))
        .collect();
    let outside = connected.reached_from(&boundary, false);

    // Compute tight bounds so `min_z` settles strictly to `0`.
    let mut lo = [u32::MAX; 3];
    let mut hi = [0u32; 3];
    for l in connected.cells() {
        if !outside.get(l) {
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(l[k]);
            }
        }
    }
    if lo[0] > hi[0] {
        return Prefab::from_fn([1, 1, 1], |_| Some(spec.primary));
    }
    let out_size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
    let strata_seed = mix64(spec.seed ^ STRATA_SALT);

    Prefab::from_fn(out_size, |l| {
        let src = [l[0] + lo[0], l[1] + lo[1], l[2] + lo[2]];
        if outside.get(src) {
            return None;
        }
        Some(strata_material(spec, strata_seed, l, &detail))
    })
}

/// Generates deterministic planar fracture cuts `[nx, ny, nz, offset]` (Q8 dot threshold).
fn fracture_planes(spec: &StoneSpec) -> Vec<[i64; 4]> {
    let count = usize::from(spec.cuts.min(16));
    if count == 0 {
        return Vec::new();
    }
    let mut rng = SplitMix64(mix64(spec.seed ^ CUTS_SALT));
    let [rx, ry, rz] = spec.radii.map(i64::from);
    let mut planes = Vec::with_capacity(count);
    for i in 0..count {
        // Spread azimuths evenly with seeded jitter so facets wrap around the boulder.
        let az = ((i as i32 * 256) / count as i32 + rng.range(-18, 18) as i32).rem_euclid(256);
        // Elevation angle in `-50..=50` (~-70..+70 deg); avoid cutting flat through the base.
        let el = rng.range(-44, 52) as i32;
        let [ca, sa] = dir256(az);
        let [ce, se] = dir256(el);
        let nx = (ca * ce) / (TRIG_ONE * 16); // Q8
        let ny = (sa * ce) / (TRIG_ONE * 16);
        let nz = se / 16;
        // Directional ellipsoid support radius along `[nx, ny, nz]` in Q8 voxels.
        let sup2 = (nx * rx).pow(2) + (ny * ry).pow(2) + (nz * rz).pow(2);
        let sup = isqrt(sup2.max(1) as u128) as i64;
        let frac = if nz < -160 {
            rng.range(220, 248)
        } else {
            rng.range(192, 240)
        };
        let off = (sup * frac) / 256;
        planes.push([nx, ny, nz, off]);
    }
    planes
}

#[inline]
fn inside_planes(p: [i32; 3], planes: &[[i64; 4]]) -> bool {
    let [dx, dy, dz] = p.map(i64::from);
    for &[nx, ny, nz, off] in planes {
        if dx * nx + dy * ny + dz * nz > off {
            return false;
        }
    }
    true
}

/// Selects `primary` or secondary `band` material according to horizontal bedding and damping.
fn strata_material(
    spec: &StoneSpec,
    strata_seed: u64,
    local: [u32; 3],
    detail: &ValueNoise,
) -> MaterialId {
    let Some(band) = spec.band else {
        return spec.primary;
    };
    if spec.strata_period < 2 || spec.strata_weight_q8 == 0 {
        return spec.primary;
    }
    let period = i32::from(spec.strata_period);
    let p = local.map(|v| v as i32);
    let warp = ((detail.sample([p[0] / 2, p[1] / 2, p[2]]) >> 14) as i32).clamp(-1, 1);
    let phase = (p[2] + warp).rem_euclid(period);
    let band_thick = (period / 3).max(1);
    if spec.strata_weight_q8 >= 128 {
        // Full horizontal bedding for in-place outcrops.
        if phase < band_thick {
            band
        } else {
            spec.primary
        }
    } else {
        // Damped bedding (`<= 0.22x` on tilted scree): break continuous stripes into muted
        // clast flecks capped below `strata_weight_q8 / 256` so rotated blocks never read as
        // sawn wood grain.
        let h = hash3(strata_seed, [p[0] >> 1, p[1] >> 1, p[2]]) & 255;
        let cap = u64::from(spec.strata_weight_q8);
        if phase < band_thick && h < cap {
            band
        } else {
            spec.primary
        }
    }
}

fn nearest_solid(grid: &BoolGrid, center: [u32; 3]) -> Option<[u32; 3]> {
    if grid.get(center) {
        return Some(center);
    }
    let mut best: Option<([u32; 3], i64)> = None;
    for l in grid.cells() {
        if grid.get(l) {
            let d2: i64 = (0..3)
                .map(|k| (i64::from(l[k]) - i64::from(center[k])).pow(2))
                .sum();
            if best.is_none_or(|(_, b)| d2 < b) {
                best = Some((l, d2));
            }
        }
    }
    best.map(|(l, _)| l)
}

/// Compact boolean box, x fastest.
struct BoolGrid {
    size: [u32; 3],
    on: Vec<bool>,
}

impl BoolGrid {
    fn new(size: [u32; 3]) -> Self {
        let n = size.iter().map(|&s| s as usize).product();
        Self {
            size,
            on: vec![false; n],
        }
    }

    #[inline]
    fn idx(&self, l: [u32; 3]) -> usize {
        let s = self.size.map(|v| v as usize);
        l[0] as usize + s[0] * (l[1] as usize + s[1] * l[2] as usize)
    }

    #[inline]
    fn get(&self, l: [u32; 3]) -> bool {
        self.on[self.idx(l)]
    }

    #[inline]
    fn set(&mut self, l: [u32; 3], v: bool) {
        let i = self.idx(l);
        self.on[i] = v;
    }

    fn cells(&self) -> impl Iterator<Item = [u32; 3]> + use<> {
        let s = self.size;
        (0..s[2]).flat_map(move |z| (0..s[1]).flat_map(move |y| (0..s[0]).map(move |x| [x, y, z])))
    }

    fn reached_from(&self, seeds: &[[u32; 3]], value: bool) -> BoolGrid {
        let mut out = BoolGrid::new(self.size);
        let mut queue = VecDeque::new();
        for &s in seeds {
            if self.get(s) == value && !out.get(s) {
                out.set(s, true);
                queue.push_back(s);
            }
        }
        while let Some(l) = queue.pop_front() {
            for k in 0..3 {
                for up in [false, true] {
                    let mut n = l;
                    if up {
                        if l[k] + 1 >= self.size[k] {
                            continue;
                        }
                        n[k] += 1;
                    } else {
                        if l[k] == 0 {
                            continue;
                        }
                        n[k] -= 1;
                    }
                    if self.get(n) == value && !out.get(n) {
                        out.set(n, true);
                        queue.push_back(n);
                    }
                }
            }
        }
        out
    }
}
