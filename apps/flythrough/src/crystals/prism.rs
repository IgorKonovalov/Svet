//! Pure integer faceted crystal prism SDF and fixed-point 3D vector primitives (zero floats).
//!
//! Each crystal [`Prism`] evaluates to a glowing opaque inner core (`CRYSTAL..=SAPPHIRE`,
//! `~40–45%` of outer radius, stopping `20%` short of the monoclinic chisel/pyramidal tip)
//! wrapped inside its paired `TRANSLUCENT` faceted outer sheath (`12..=18`). Rocky nucleation
//! mounds (`ROCK`) remain solid opaque rock.

use svet_world::MaterialId;

use super::{is_crystal_core, is_crystal_sheath, sheath_of};

/// Fixed-point basis unit (`1.0 == 1024`).
pub(super) const K: i64 = 1024;
/// `sin(60 deg) * 1024` for 6-sided hexagonal and beveled tabular cross-sections.
const HEX_S: i64 = 887;
/// `cos(60 deg) * 1024`.
const HEX_C: i64 = 512;

/// 16-angle cosine table scaled by [`K`] (`sin(i) == cos((i + 12) & 15)`).
const ROLL_COS: [i64; 16] = [
    1024, 946, 724, 392, 0, -392, -724, -946, -1024, -946, -724, -392, 0, 392, 724, 946,
];

pub(super) fn roll_cs(idx: usize) -> (i64, i64) {
    (ROLL_COS[idx & 15], ROLL_COS[(idx + 12) & 15])
}

/// Exact integer square root of `n`.
pub(super) fn isqrt_u128(n: u128) -> i64 {
    if n == 0 {
        return 0;
    }
    let shift = (128 - n.leading_zeros()).div_ceil(2);
    let mut x = 1u128 << shift;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x as i64;
        }
        x = next;
    }
}

pub(super) fn dot3(a: [i64; 3], b: [i64; 3]) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross3(a: [i64; 3], b: [i64; 3]) -> [i64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Normalises integer vector `v` to approximate length [`K`].
pub(super) fn norm_k(v: [i64; 3]) -> [i64; 3] {
    let n2 = u128::try_from(dot3(v, v)).unwrap_or(0);
    let len = isqrt_u128(n2).max(1);
    [v[0] * K / len, v[1] * K / len, v[2] * K / len]
}

pub(super) fn dominant_axis(v: [i64; 3]) -> [i64; 3] {
    let (ax, ay, az) = (v[0].abs(), v[1].abs(), v[2].abs());
    if az >= ax && az >= ay {
        [0, 0, if v[2] >= 0 { 1 } else { -1 }]
    } else if ax >= ay {
        [if v[0] >= 0 { 1 } else { -1 }, 0, 0]
    } else {
        [0, if v[1] >= 0 { 1 } else { -1 }, 0]
    }
}

pub(super) fn pick_surface_dir(h: u64) -> [i64; 3] {
    let s = if (h >> 4) & 1 == 0 { 1 } else { -1 };
    match h % 6 {
        0..=2 => [0, 0, 1],
        3 => [0, 0, -1],
        4 => [s, 0, 0],
        _ => [0, s, 0],
    }
}

pub(super) fn tangent_axes(out_dir: [i64; 3]) -> ([i64; 3], [i64; 3]) {
    if out_dir[2] != 0 && out_dir[0] == 0 && out_dir[1] == 0 {
        ([1, 0, 0], [0, 1, 0])
    } else if out_dir[0] != 0 {
        ([0, 1, 0], [0, 0, 1])
    } else {
        ([1, 0, 0], [0, 0, 1])
    }
}

/// Faceted shape parameters for a crystal prism (pure integer fixed-point [`K`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FacetSpec {
    pub(super) r_wide: i64,
    pub(super) aspect: i64,
    pub(super) taper_pct: i64,
    pub(super) chisel_u: i64,
    pub(super) chisel_v: i64,
    pub(super) roll_idx: usize,
}

impl FacetSpec {
    pub(super) const fn new(
        r_wide: i64,
        aspect: i64,
        taper_pct: i64,
        chisel_u: i64,
        chisel_v: i64,
        roll_idx: usize,
    ) -> Self {
        Self {
            r_wide,
            aspect,
            taper_pct,
            chisel_u,
            chisel_v,
            roll_idx,
        }
    }
}

/// One faceted hexagonal or tabular crystal prism (or rocky nucleation boss) with its inclusive
/// voxel AABB and precomputed orthonormal integer frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Prism {
    pub(super) a: [i64; 3],
    pub(super) d_hat: [i64; 3],
    pub(super) u_hat: [i64; 3],
    pub(super) v_hat: [i64; 3],
    pub(super) len_vox: i64,
    pub(super) len_k: i64,
    pub(super) r_k: i64,
    pub(super) aspect: i64,
    pub(super) taper_k: i64,
    pub(super) chisel_u: i64,
    pub(super) chisel_v: i64,
    pub(super) mat: MaterialId,
    pub(super) cored: bool,
    pub(super) lo: [i32; 3],
    pub(super) hi: [i32; 3],
}

impl Prism {
    pub(super) fn new(a: [i64; 3], b: [i64; 3], spec: FacetSpec, mat: MaterialId) -> Self {
        Self::with_core(a, b, spec, mat, true)
    }

    pub(super) fn translucent(a: [i64; 3], b: [i64; 3], spec: FacetSpec, mat: MaterialId) -> Self {
        Self::with_core(a, b, spec, mat, false)
    }

    fn with_core(a: [i64; 3], b: [i64; 3], spec: FacetSpec, mat: MaterialId, cored: bool) -> Self {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let len_vox = isqrt_u128(u128::try_from(dot3(d, d)).unwrap_or(0)).max(1);
        let d_hat = [d[0] * K / len_vox, d[1] * K / len_vox, d[2] * K / len_vox];
        // Pick the cardinal axis least aligned with `d_hat` for a stable tangent basis.
        let ax = d_hat[0].abs();
        let ay = d_hat[1].abs();
        let az = d_hat[2].abs();
        let ref_axis = if ax <= ay && ax <= az {
            [1, 0, 0]
        } else if ay <= az {
            [0, 1, 0]
        } else {
            [0, 0, 1]
        };
        let u0 = norm_k(cross3(d_hat, ref_axis));
        let v0 = norm_k(cross3(d_hat, u0));
        let (cs, sn) = roll_cs(spec.roll_idx);
        let u_hat = [0, 1, 2].map(|k| (u0[k] * cs + v0[k] * sn) / K);
        let v_hat = [0, 1, 2].map(|k| (-u0[k] * sn + v0[k] * cs) / K);

        let r_wide = spec.r_wide.max(1);
        let len_k = len_vox * K;
        let r_k = r_wide * K;
        let aspect = spec.aspect.max(K);
        let taper_k = len_k * spec.taper_pct.clamp(45, 95) / 100;
        let pad = r_wide * 2 + 3;
        let lo = [0, 1, 2].map(|k| (a[k].min(b[k]) - pad) as i32);
        let hi = [0, 1, 2].map(|k| (a[k].max(b[k]) + pad) as i32);

        Self {
            a,
            d_hat,
            u_hat,
            v_hat,
            len_vox,
            len_k,
            r_k,
            aspect,
            taper_k,
            chisel_u: spec.chisel_u.clamp(0, 680),
            chisel_v: spec.chisel_v.clamp(-280, 280),
            mat,
            cored,
            lo,
            hi,
        }
    }

    pub(super) fn overlaps(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (0..3).all(|k| self.lo[k] <= hi[k] && self.hi[k] >= lo[k])
    }

    /// Evaluates voxel `p` against this faceted prism: returns `None` outside, `Some(mat)` for
    /// rocky bosses or the glowing inner core (`~40–45%` radius, stopping `20%` short of the
    /// faceted tip), and `Some(sheath_of(mat))` for the `TRANSLUCENT` outer crystal sheath.
    pub(super) fn eval_at(&self, p: [i32; 3]) -> Option<MaterialId> {
        if (0..3).any(|k| p[k] < self.lo[k] || p[k] > self.hi[k]) {
            return None;
        }
        let w = [0, 1, 2].map(|k| i64::from(p[k]) - self.a[k]);
        let t = dot3(w, self.d_hat);
        if t < 0 || t > self.len_k + (self.r_k >> 1) {
            return None;
        }
        let pu = dot3(w, self.u_hat);
        let pv = dot3(w, self.v_hat);
        let t_chisel = t + ((pu.abs() * self.chisel_u + pv * self.chisel_v) >> 10);
        if t_chisel > self.len_k {
            return None;
        }
        let r_eff = if t > self.taper_k && self.r_k > K {
            let span = (self.len_k - self.taper_k).max(1);
            let rem = (self.len_k - t).max(0);
            K + (self.r_k - K) * rem / span
        } else {
            self.r_k
        };
        let pv_s = (pv * self.aspect) >> 10;
        let s0 = pv_s.abs();
        let s1 = (pu * HEX_S + pv_s * HEX_C).abs() >> 10;
        let s2 = (pu * HEX_S - pv_s * HEX_C).abs() >> 10;
        let s = s0.max(s1).max(s2);
        if s > r_eff {
            return None;
        }
        if !is_crystal_core(self.mat) {
            return Some(self.mat);
        }
        // Glowing inner core: only on `cored` prisms (`mega-beams` and hero rosette blades),
        // stopping 20% short of the chisel/pyramidal tip so tips and outer collar blades remain
        // pure translucent crystal catching internal glow from the core spine behind them.
        let core_len_k = self.len_k * 80 / 100;
        if self.cored && self.r_k >= 2 * K && t_chisel <= core_len_k && r_eff >= 1650 {
            let r_core = if self.r_k <= 2 * K {
                (r_eff * 40 / 100).min(820)
            } else {
                (r_eff * 50 / 100).max(820).min(r_eff - 920)
            };
            if s <= r_core {
                return Some(self.mat);
            }
        }
        Some(sheath_of(self.mat))
    }

    /// True if every point of this prism's AABB stays at least `clear` voxels from `eye`.
    pub(super) fn clears_point(&self, eye: [i64; 3], clear: i64) -> bool {
        let mut d2 = 0i64;
        for (k, &e) in eye.iter().enumerate() {
            let c = e.clamp(i64::from(self.lo[k]), i64::from(self.hi[k]));
            let d = e - c;
            d2 += d * d;
        }
        d2 >= clear * clear
    }

    /// True if the prism AABB stays strictly inside `[box_min - reach, box_max + reach]`.
    pub(super) fn within_cell_reach(
        &self,
        cell_base: [i32; 3],
        cell_edge: i32,
        reach: i32,
    ) -> bool {
        (0..3).all(|k| {
            self.lo[k] >= cell_base[k] - reach && self.hi[k] <= cell_base[k] + cell_edge - 1 + reach
        })
    }
}

/// Evaluates overlapping prisms at `p`: glowing crystal cores beat translucent crystal sheaths,
/// which beat rocky nucleation mounds (`ROCK`).
pub(super) fn eval_prisms(prisms: &[Prism], p: [i32; 3]) -> Option<MaterialId> {
    let mut best: Option<MaterialId> = None;
    for pr in prisms {
        if let Some(m) = pr.eval_at(p) {
            if is_crystal_core(m) {
                return Some(m);
            }
            if is_crystal_sheath(m) || best.is_none() {
                best = Some(m);
            }
        }
    }
    best
}
