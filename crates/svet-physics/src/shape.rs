//! Fixed-point rigid-body shapes, greedy `8^3` brick-box decomposition, mass properties and
//! `Q30` integer math helpers (ADR-0127).
//!
//! Every quantity is integer arithmetic (`i64` / `i128`), with positions and lever arms in
//! [`FIXED_ONE`] (`1/256` voxel), rotation matrices and unit normals in [`Q30_ONE`] (`2^30`),
//! angular velocities in [`ANG_ONE`] (`1/65536` rad/tick), inverse mass scaled by `2^48`, and
//! inverse inertia tensors scaled by `2^72` (in `1 / (mass * fixed^2)`).

use svet_entity::{Q14_ONE, Quat};
use svet_world::fixed::{FIXED_HALF, isqrt};
use svet_world::{AIR, FIXED_ONE, MaterialId, MaterialTable, Prefab};

/// Fixed-point unit for `Q30` quaternions, rotation matrix entries and unit normals (`2^30`).
pub const Q30_ONE: i64 = 1 << 30;
/// Bit shift of `Q30`.
pub(crate) const Q30_SHIFT: u32 = 30;
/// Fixed-point unit for angular velocity: `1` rad/tick in `Q16` (`65536`).
pub const ANG_ONE: i64 = 1 << 16;
/// Bit shift of `ANG_ONE`.
pub(crate) const ANG_SHIFT: u32 = 16;
/// Scale shift of `inv_mass`: `2^48 / mass`.
pub(crate) const INV_MASS_SHIFT: u32 = 48;
/// Scale shift of `inv_inertia`: `2^72 / (mass * fixed^2)`.
pub(crate) const INV_INERTIA_SHIFT: u32 = 72;
/// Shift converting `inv_inertia * fixed^2` (`2^72`) to `inv_mass` (`2^48`).
pub(crate) const INERTIA_TO_MASS_SHIFT: u32 = INV_INERTIA_SHIFT - INV_MASS_SHIFT;
/// Scale shift of solver impulses (`Q16 * mass * Fixed3 / tick`).
pub(crate) const IMPULSE_SHIFT: u32 = 16;
/// Identity quaternion in `Q30` (`[w, x, y, z]`).
pub const QUAT_Q30_IDENTITY: [i32; 4] = [Q30_ONE as i32, 0, 0, 0];

/// A `3x3` rotation matrix in `Q30` (`m[row][col]`).
pub type Mat3Q30 = [[i64; 3]; 3];

/// A `3x3` symmetric tensor in `i128` (`m[row][col]`).
pub type Tensor3 = [[i128; 3]; 3];

/// One greedy-merged solid sub-box of a body in local `Fixed3` coordinates relative to the
/// body's center of mass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalBox {
    /// Center of the box relative to the body's center of mass, in `1/256` voxel.
    pub center: [i32; 3],
    /// Half-extents of the box along local axes, in `1/256` voxel (always `>= 128`).
    pub half: [i32; 3],
}

impl LocalBox {
    /// Minimum corner relative to center of mass, in `1/256` voxel.
    #[inline]
    pub const fn min(self) -> [i64; 3] {
        [
            self.center[0] as i64 - self.half[0] as i64,
            self.center[1] as i64 - self.half[1] as i64,
            self.center[2] as i64 - self.half[2] as i64,
        ]
    }

    /// Maximum corner relative to center of mass, in `1/256` voxel.
    #[inline]
    pub const fn max(self) -> [i64; 3] {
        [
            self.center[0] as i64 + self.half[0] as i64,
            self.center[1] as i64 + self.half[1] as i64,
            self.center[2] as i64 + self.half[2] as i64,
        ]
    }
}

/// Mass properties and greedy brick-box compound collision geometry derived from a [`Prefab`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyShape {
    /// Greedy-merged solid sub-boxes relative to [`Self::com_local`].
    pub boxes: Vec<LocalBox>,
    /// Center of mass relative to the prefab's minimum corner `(0, 0, 0)`, in `1/256` voxel.
    pub com_local: [i64; 3],
    /// Total mass (sum of per-voxel `Material::density`, clamped to `>= 1` per solid voxel).
    pub mass: i64,
    /// Inverse mass scaled by `2^48` (`0` for empty/static shapes).
    pub inv_mass: i64,
    /// Local-space inverse inertia tensor scaled by `2^72 / (mass * fixed^2)`.
    pub inv_inertia_local: Tensor3,
    /// Solid voxel count in the prefab.
    pub solid_voxels: u32,
    /// Mass-weighted average friction in `1/256` units (`0..=255`).
    pub friction: u8,
    /// Mass-weighted average restitution in `1/256` units (`0..=255`).
    pub restitution: u8,
    /// Most frequent non-air material in the prefab (lower id on tie), for proxy occupancy.
    pub dominant_material: MaterialId,
    /// Bounding sphere radius around [`Self::com_local`], in `1/256` voxel.
    pub bound_radius: i64,
    /// Mass-weighted average `Material::strength` across breakable voxels (`0` = unbreakable).
    pub(crate) fracture_strength: u16,
    /// Approximate cross-section area in voxels (`cbrt(solid_voxels^2)`), for impact stress.
    pub(crate) cross_section_voxels: u32,
}

impl BodyShape {
    /// Builds compound boxes and mass/inertia properties from `prefab` and `materials`.
    ///
    /// Returns `None` when `prefab` contains no non-air written voxels.
    pub fn from_prefab(prefab: &Prefab, materials: &MaterialTable) -> Option<Self> {
        let mut mass_sum: i128 = 0;
        let mut breakable_mass: i128 = 0;
        let mut strength_num: i128 = 0;
        let mut com_num = [0i128; 3];
        let mut fric_num: i128 = 0;
        let mut rest_num: i128 = 0;
        let mut solid_voxels: u32 = 0;
        let mut mat_counts: std::collections::BTreeMap<MaterialId, u32> =
            std::collections::BTreeMap::new();

        prefab.for_each_written(|[x, y, z], mat| {
            if mat == AIR {
                return;
            }
            *mat_counts.entry(mat).or_insert(0) += 1;
            let row = materials.get(mat);
            let d = i128::from(row.map_or(1000u16, |m| m.density).max(1));
            let f = i128::from(row.map_or(128u8, |m| m.friction));
            let r = i128::from(row.map_or(25u8, |m| m.restitution));
            mass_sum += d;
            if !materials.is_indestructible(mat) {
                let s = i128::from(row.map_or(1000u16, |m| m.strength));
                if s > 0 {
                    breakable_mass += d;
                    strength_num += d * s;
                }
            }
            fric_num += d * f;
            rest_num += d * r;
            com_num[0] += d * (i128::from(x) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF));
            com_num[1] += d * (i128::from(y) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF));
            com_num[2] += d * (i128::from(z) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF));
            solid_voxels += 1;
        });
        if solid_voxels == 0 || mass_sum <= 0 {
            return None;
        }
        let fracture_strength = if breakable_mass > 0 && solid_voxels >= 10 {
            div_round(strength_num, breakable_mass).clamp(1, i128::from(u16::MAX)) as u16
        } else {
            0
        };
        let cross_section_voxels =
            cbrt_u64(u64::from(solid_voxels).saturating_mul(u64::from(solid_voxels))).max(1) as u32;

        let com_local = [
            div_round(com_num[0], mass_sum) as i64,
            div_round(com_num[1], mass_sum) as i64,
            div_round(com_num[2], mass_sum) as i64,
        ];
        let friction = div_round(fric_num, mass_sum).clamp(0, 255) as u8;
        let restitution = div_round(rest_num, mass_sum).clamp(0, 255) as u8;
        let dominant_material = mat_counts
            .into_iter()
            .fold((AIR, 0u32), |(best_m, best_c), (m, c)| {
                if c > best_c { (m, c) } else { (best_m, best_c) }
            })
            .0;

        // Accumulate 12 * I_local in mass * fixed^2 to keep every per-voxel cube exact.
        let mut i12 = [[0i128; 3]; 3];
        let vox_self_12 = 2 * i128::from(FIXED_ONE) * i128::from(FIXED_ONE);
        prefab.for_each_written(|[x, y, z], mat| {
            if mat == AIR {
                return;
            }
            let d = i128::from(materials.get(mat).map_or(1000u16, |m| m.density).max(1));
            let dx = i128::from(x) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF)
                - i128::from(com_local[0]);
            let dy = i128::from(y) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF)
                - i128::from(com_local[1]);
            let dz = i128::from(z) * i128::from(FIXED_ONE) + i128::from(FIXED_HALF)
                - i128::from(com_local[2]);
            i12[0][0] += d * (vox_self_12 + 12 * (dy * dy + dz * dz));
            i12[1][1] += d * (vox_self_12 + 12 * (dx * dx + dz * dz));
            i12[2][2] += d * (vox_self_12 + 12 * (dx * dx + dy * dy));
            let xy = -12 * d * dx * dy;
            let xz = -12 * d * dx * dz;
            let yz = -12 * d * dy * dz;
            i12[0][1] += xy;
            i12[1][0] += xy;
            i12[0][2] += xz;
            i12[2][0] += xz;
            i12[1][2] += yz;
            i12[2][1] += yz;
        });
        let mut inertia = [[0i128; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                inertia[r][c] = div_round(i12[r][c], 12);
            }
        }
        let inv_inertia_local = invert_symmetric_3x3(inertia);
        let mass = mass_sum as i64;
        let inv_mass = div_round(1i128 << INV_MASS_SHIFT, mass_sum) as i64;

        let voxel_boxes = greedy_brick_boxes(prefab);
        let mut boxes = Vec::with_capacity(voxel_boxes.len());
        let mut max_r2: u128 = 0;
        for [lo, hi] in voxel_boxes {
            let min_f = [0, 1, 2].map(|k| i64::from(lo[k]) * FIXED_ONE - com_local[k]);
            let max_f = [0, 1, 2].map(|k| i64::from(hi[k]) * FIXED_ONE - com_local[k]);
            let half = [0, 1, 2].map(|k| ((max_f[k] - min_f[k]) / 2) as i32);
            let center = [0, 1, 2].map(|k| (min_f[k] + i64::from(half[k])) as i32);
            let far = [0, 1, 2].map(|k| min_f[k].abs().max(max_f[k].abs()) as u128);
            max_r2 = max_r2.max(far[0] * far[0] + far[1] * far[1] + far[2] * far[2]);
            boxes.push(LocalBox { center, half });
        }
        let bound_radius = isqrt(max_r2) as i64 + 1;

        Some(Self {
            boxes,
            com_local,
            mass,
            inv_mass,
            inv_inertia_local,
            solid_voxels,
            friction,
            restitution,
            dominant_material,
            bound_radius,
            fracture_strength,
            cross_section_voxels,
        })
    }
}

/// Exact integer cube root `floor(n^(1/3))` for `u64`.
fn cbrt_u64(n: u64) -> u64 {
    let mut lo = 0u64;
    let mut hi = 2_642_246u64; // floor(u64::MAX^(1/3)) + 1
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if mid.saturating_mul(mid).saturating_mul(mid) <= n {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Decomposes solid voxels of `prefab` into greedy-merged boxes per `8^3` brick, then merges
/// exact-matching adjacent boxes across brick boundaries. Iterates only written voxels via
/// `Prefab::for_each_written` and visits bricks in ascending `(bz, by, bx)` order.
fn greedy_brick_boxes(prefab: &Prefab) -> Vec<[[u32; 3]; 2]> {
    let mut bricks: std::collections::BTreeMap<[u32; 3], [u8; 64]> =
        std::collections::BTreeMap::new();
    prefab.for_each_written(|[x, y, z], mat| {
        if mat == AIR {
            return;
        }
        let key = [z / 8, y / 8, x / 8];
        let lx = (x & 7) as usize;
        let ly = (y & 7) as usize;
        let lz = (z & 7) as usize;
        bricks.entry(key).or_insert([0u8; 64])[lz * 8 + ly] |= 1u8 << lx;
    });
    let mut out = Vec::new();
    for ([bz, by, bx], mut mask) in bricks {
        greedy_merge_mask_8(&mut mask, [bx * 8, by * 8, bz * 8], &mut out);
    }
    merge_adjacent_boxes_u32(&mut out);
    out
}

/// Greedy-merges set bits in an `8^3` mask (`mask[z * 8 + y]` holds X bits `0..8`) into boxes
/// `[min, max)` offset by `origin`.
pub(crate) fn greedy_merge_mask_8(
    mask: &mut [u8; 64],
    origin: [u32; 3],
    out: &mut Vec<[[u32; 3]; 2]>,
) {
    for z in 0..8usize {
        for y in 0..8usize {
            let mut row = mask[z * 8 + y];
            while row != 0 {
                let x0 = row.trailing_zeros() as usize;
                let shifted = row >> x0;
                let w = shifted.trailing_ones() as usize;
                let run_bits = (((1u16 << w) - 1) << x0) as u8;
                // Expand along Y.
                let mut h = 1usize;
                while y + h < 8 && (mask[z * 8 + y + h] & run_bits) == run_bits {
                    h += 1;
                }
                // Expand along Z.
                let mut d = 1usize;
                'z_loop: while z + d < 8 {
                    for yy in y..y + h {
                        if (mask[(z + d) * 8 + yy] & run_bits) != run_bits {
                            break 'z_loop;
                        }
                    }
                    d += 1;
                }
                // Clear claimed voxels.
                for zz in z..z + d {
                    for yy in y..y + h {
                        mask[zz * 8 + yy] &= !run_bits;
                    }
                }
                out.push([
                    [
                        origin[0] + x0 as u32,
                        origin[1] + y as u32,
                        origin[2] + z as u32,
                    ],
                    [
                        origin[0] + (x0 + w) as u32,
                        origin[1] + (y + h) as u32,
                        origin[2] + (z + d) as u32,
                    ],
                ]);
                row = mask[z * 8 + y];
            }
        }
    }
}

/// Merges pairs of axis-aligned boxes sharing identical extents on two axes and touching on the
/// third, iterating along X, Y, then Z until fixed point.
fn merge_adjacent_boxes_u32(boxes: &mut Vec<[[u32; 3]; 2]>) {
    if boxes.len() <= 1 {
        return;
    }
    let mut changed = true;
    while changed {
        changed = false;
        for axis in 0..3usize {
            let a1 = (axis + 1) % 3;
            let a2 = (axis + 2) % 3;
            boxes.sort_unstable_by_key(|b| (b[0][a1], b[1][a1], b[0][a2], b[1][a2], b[0][axis]));
            let mut write = 0usize;
            for read in 0..boxes.len() {
                let cur = boxes[read];
                if write > 0 {
                    let prev = &mut boxes[write - 1];
                    if prev[0][a1] == cur[0][a1]
                        && prev[1][a1] == cur[1][a1]
                        && prev[0][a2] == cur[0][a2]
                        && prev[1][a2] == cur[1][a2]
                        && prev[1][axis] == cur[0][axis]
                    {
                        prev[1][axis] = cur[1][axis];
                        changed = true;
                        continue;
                    }
                }
                boxes[write] = cur;
                write += 1;
            }
            boxes.truncate(write);
        }
    }
}

/// Inverts a positive-definite symmetric `3x3` inertia tensor (in `mass * fixed^2`) to
/// `inv_inertia` scaled by `2^72 / (mass * fixed^2)` without `i128` overflow.
pub(crate) fn invert_symmetric_3x3(m: Tensor3) -> Tensor3 {
    let max_diag = m[0][0].abs().max(m[1][1].abs()).max(m[2][2].abs());
    if max_diag <= 0 {
        return [[0; 3]; 3];
    }
    let bits = 128 - max_diag.unsigned_abs().leading_zeros() as i32;
    let shift = (bits - 25).max(0);
    let mut a = [[0i128; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            a[r][c] = if shift > 0 {
                shr_round(m[r][c], shift as u32)
            } else {
                m[r][c]
            };
        }
    }
    let c00 = a[1][1] * a[2][2] - a[1][2] * a[2][1];
    let c01 = -(a[1][0] * a[2][2] - a[1][2] * a[2][0]);
    let c02 = a[1][0] * a[2][1] - a[1][1] * a[2][0];
    let c11 = a[0][0] * a[2][2] - a[0][2] * a[2][0];
    let c12 = -(a[0][0] * a[2][1] - a[0][1] * a[2][0]);
    let c22 = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    let det = a[0][0] * c00 + a[0][1] * c01 + a[0][2] * c02;
    if det <= 0 {
        // Fallback: diagonal inverse if degenerate.
        let mut out = [[0i128; 3]; 3];
        for k in 0..3 {
            if m[k][k] > 0 {
                out[k][k] = mul_pow2_div_round(1, INV_INERTIA_SHIFT as i32, m[k][k]);
            }
        }
        return out;
    }
    let net_shift = INV_INERTIA_SHIFT as i32 - shift;
    let inv = |cof: i128| mul_pow2_div_round(cof, net_shift, det);
    let i00 = inv(c00);
    let i01 = inv(c01);
    let i02 = inv(c02);
    let i11 = inv(c11);
    let i12 = inv(c12);
    let i22 = inv(c22);
    [[i00, i01, i02], [i01, i11, i12], [i02, i12, i22]]
}

/// Computes `round(num * 2^shift / den)` for `den > 0` without intermediate `i128` overflow.
pub(crate) fn mul_pow2_div_round(num: i128, shift: i32, den: i128) -> i128 {
    debug_assert!(den > 0);
    if num == 0 {
        return 0;
    }
    let neg = num < 0;
    let nu = num.unsigned_abs();
    let du = den.unsigned_abs();
    let q = if shift <= 0 {
        let s = (-shift) as u32;
        if s >= 128 {
            0
        } else {
            let scaled_nu = nu >> s;
            let q = scaled_nu / du;
            let r = scaled_nu % du;
            if r >= du - r { q + 1 } else { q }
        }
    } else {
        let mut q = nu / du;
        let mut r = nu % du;
        let mut rem = shift as u32;
        let den_bits = 128 - du.leading_zeros();
        let max_step = 127u32.saturating_sub(den_bits).max(1);
        while rem > 0 {
            let step = rem.min(max_step);
            r <<= step;
            q = (q << step) + (r / du);
            r %= du;
            rem -= step;
        }
        if r >= du - r { q + 1 } else { q }
    };
    if neg { -(q as i128) } else { q as i128 }
}

/// Exact integer division `n / d` (`d > 0`), rounded half away from zero, overflow-free.
#[inline]
pub(crate) fn div_round(n: i128, d: i128) -> i128 {
    debug_assert!(d > 0);
    let du = d.unsigned_abs();
    let nu = n.unsigned_abs();
    let q = nu / du;
    let r = nu % du;
    let rounded = if r >= du - r { q + 1 } else { q };
    if n < 0 {
        -(rounded as i128)
    } else {
        rounded as i128
    }
}

/// Right-shift by `shift` with round-half-away-from-zero.
#[inline]
pub(crate) fn shr_round(n: i128, shift: u32) -> i128 {
    if shift == 0 {
        return n;
    }
    let half = 1u128 << (shift - 1);
    let nu = n.unsigned_abs();
    let q = nu.saturating_add(half) >> shift;
    if n < 0 { -(q as i128) } else { q as i128 }
}

/// Dot product of two `[i64; 3]` vectors in `i128`.
#[inline]
pub(crate) fn dot64(a: [i64; 3], b: [i64; 3]) -> i128 {
    i128::from(a[0]) * i128::from(b[0])
        + i128::from(a[1]) * i128::from(b[1])
        + i128::from(a[2]) * i128::from(b[2])
}

/// Cross product of two `[i64; 3]` vectors in `i128`.
#[inline]
pub(crate) fn cross64(a: [i64; 3], b: [i64; 3]) -> [i128; 3] {
    let a = a.map(i128::from);
    let b = b.map(i128::from);
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Cross product of two `[i128; 3]` vectors.
#[inline]
pub(crate) fn cross128(a: [i128; 3], b: [i128; 3]) -> [i128; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Normalizes a vector in `i128` to unit length [`Q30_ONE`]; returns `None` if zero.
pub(crate) fn normalize_vec_q30(mut v: [i128; 3]) -> Option<[i64; 3]> {
    while v.iter().any(|c| c.unsigned_abs() >= 1 << 60) {
        v = v.map(|c| c >> 1);
    }
    let n2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if n2 == 0 {
        return None;
    }
    let n = isqrt(n2.cast_unsigned()).cast_signed();
    if n == 0 {
        return None;
    }
    let one = i128::from(Q30_ONE);
    Some([
        div_round(v[0] * one, n) as i64,
        div_round(v[1] * one, n) as i64,
        div_round(v[2] * one, n) as i64,
    ])
}

/// Normalizes a quaternion in `i128` to unit length in `Q30`.
pub(crate) fn normalize_quat_q30(mut q: [i128; 4]) -> [i32; 4] {
    while q.iter().any(|c| c.unsigned_abs() >= 1 << 60) {
        q = q.map(|c| c >> 1);
    }
    let n2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if n2 == 0 {
        return QUAT_Q30_IDENTITY;
    }
    let n = isqrt(n2.cast_unsigned()).cast_signed();
    let one = i128::from(Q30_ONE);
    q.map(|c| div_round(c * one, n) as i32)
}

/// Converts a `Q30` quaternion to a `Q14` [`Quat`] for `svet-entity` poses.
pub fn quat_q30_to_q14(q: [i32; 4]) -> Quat {
    let scaled = q.map(|c| shr_round(i128::from(c), 16) as i16);
    Quat(scaled).normalized()
}

/// Promotes a `Q14` [`Quat`] to a unit `Q30` quaternion.
pub fn quat_q14_to_q30(q: Quat) -> [i32; 4] {
    normalize_quat_q30(q.0.map(|c| i128::from(c) << 16))
}

/// Rotation matrix in `Q30` from a `Q30` quaternion (`m[row][col]`).
pub fn quat_q30_matrix(q: [i32; 4]) -> Mat3Q30 {
    let [w, x, y, z] = q.map(i128::from);
    let n2 = w * w + x * x + y * y + z * z;
    if n2 == 0 {
        return [[Q30_ONE, 0, 0], [0, Q30_ONE, 0], [0, 0, Q30_ONE]];
    }
    let one = i128::from(Q30_ONE);
    let e = |num: i128| div_round(num * one, n2) as i64;
    [
        [
            e(n2 - 2 * (y * y + z * z)),
            e(2 * (x * y - w * z)),
            e(2 * (x * z + w * y)),
        ],
        [
            e(2 * (x * y + w * z)),
            e(n2 - 2 * (x * x + z * z)),
            e(2 * (y * z - w * x)),
        ],
        [
            e(2 * (x * z - w * y)),
            e(2 * (y * z + w * x)),
            e(n2 - 2 * (x * x + y * y)),
        ],
    ]
}

/// Rotates `v` by `m` (`m * v / 2^30`, rounded half away from zero).
#[inline]
pub fn rotate_q30(m: &Mat3Q30, v: [i64; 3]) -> [i64; 3] {
    [0, 1, 2].map(|r| {
        let s = i128::from(m[r][0]) * i128::from(v[0])
            + i128::from(m[r][1]) * i128::from(v[1])
            + i128::from(m[r][2]) * i128::from(v[2]);
        shr_round(s, Q30_SHIFT) as i64
    })
}

/// Transforms a local `3x3` inverse inertia tensor to world space: `R * inv_I_local * R^T` in `i128`.
pub(crate) fn world_inv_inertia(r: &Mat3Q30, inv_local: &Tensor3) -> Tensor3 {
    let mut t = [[0i128; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let sum = i128::from(r[i][0]) * inv_local[0][j]
                + i128::from(r[i][1]) * inv_local[1][j]
                + i128::from(r[i][2]) * inv_local[2][j];
            t[i][j] = shr_round(sum, Q30_SHIFT);
        }
    }
    let mut out = [[0i128; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let sum = t[i][0] * i128::from(r[j][0])
                + t[i][1] * i128::from(r[j][1])
                + t[i][2] * i128::from(r[j][2]);
            out[i][j] = shr_round(sum, Q30_SHIFT);
        }
    }
    out
}

/// Multiplies a `Tensor3` by an `[i128; 3]` vector.
#[inline]
pub(crate) fn tensor_mul_vec(t: &Tensor3, v: [i128; 3]) -> [i128; 3] {
    [
        t[0][0] * v[0] + t[0][1] * v[1] + t[0][2] * v[2],
        t[1][0] * v[0] + t[1][1] * v[1] + t[1][2] * v[2],
        t[2][0] * v[0] + t[2][1] * v[1] + t[2][2] * v[2],
    ]
}

/// Integrates a `Q30` quaternion by an angular velocity `ang_vel` (`Q16` rad/tick) using a
/// 4-term integer Taylor exponential map. Substeps when any component exceeds `2 * ANG_ONE`
/// so extreme inputs never overflow `i128` or diverge from the Taylor radius.
pub fn integrate_quat_q30(q: [i32; 4], ang_vel: [i32; 3]) -> [i32; 4] {
    if ang_vel == [0; 3] {
        return q;
    }
    let max_c = ang_vel.iter().map(|c| c.unsigned_abs()).max().unwrap_or(0);
    if max_c > (2 * ANG_ONE) as u32 {
        let steps = u64::from(max_c / 32_768) + 1;
        let step = ang_vel.map(|c| (i64::from(c) / steps as i64) as i32);
        let rem =
            [0, 1, 2].map(|k| (i64::from(ang_vel[k]) - i64::from(step[k]) * steps as i64) as i32);
        let mut cur = q;
        for _ in 0..steps {
            cur = integrate_quat_q30(cur, step);
        }
        if rem != [0; 3] {
            cur = integrate_quat_q30(cur, rem);
        }
        return cur;
    }
    let one = i128::from(Q30_ONE);
    // Half-angle vector h = ang_vel / 2 in Q30.
    let h = ang_vel.map(|c| i128::from(c) << 13);
    let h2 = shr_round(h[0] * h[0] + h[1] * h[1] + h[2] * h[2], Q30_SHIFT);
    if h2 == 0 {
        return q;
    }
    let h4 = shr_round(h2 * h2, Q30_SHIFT);
    let h6 = shr_round(h4 * h2, Q30_SHIFT);
    let cos_h = one - div_round(h2, 2) + div_round(h4, 24) - div_round(h6, 720);
    let sinc_h = one - div_round(h2, 6) + div_round(h4, 120) - div_round(h6, 5040);
    let dq = [
        cos_h,
        shr_round(sinc_h * h[0], Q30_SHIFT),
        shr_round(sinc_h * h[1], Q30_SHIFT),
        shr_round(sinc_h * h[2], Q30_SHIFT),
    ];
    let q128 = q.map(i128::from);
    let prod = [
        shr_round(
            dq[0] * q128[0] - dq[1] * q128[1] - dq[2] * q128[2] - dq[3] * q128[3],
            Q30_SHIFT,
        ),
        shr_round(
            dq[0] * q128[1] + dq[1] * q128[0] + dq[2] * q128[3] - dq[3] * q128[2],
            Q30_SHIFT,
        ),
        shr_round(
            dq[0] * q128[2] - dq[1] * q128[3] + dq[2] * q128[0] + dq[3] * q128[1],
            Q30_SHIFT,
        ),
        shr_round(
            dq[0] * q128[3] + dq[1] * q128[2] - dq[2] * q128[1] + dq[3] * q128[0],
            Q30_SHIFT,
        ),
    ];
    normalize_quat_q30(prod)
}

/// Builds a `Q30` unit quaternion rotating by `angle_q16` (`Q16` radians, `65536 = 1 rad`)
/// about `axis`. Returns [`QUAT_Q30_IDENTITY`] when `axis` is zero.
pub fn quat_q30_from_axis_angle(axis: [i64; 3], angle_q16: i32) -> [i32; 4] {
    let Some(u) = normalize_vec_q30(axis.map(i128::from)) else {
        return QUAT_Q30_IDENTITY;
    };
    if angle_q16 == 0 {
        return QUAT_Q30_IDENTITY;
    }
    let steps = (angle_q16.unsigned_abs() / 32_768 + 1) as i64;
    let step_angle = i128::from(angle_q16) / i128::from(steps);
    let rem = i128::from(angle_q16) - step_angle * i128::from(steps);
    let make_vel =
        |ang: i128| [0, 1, 2].map(|k| shr_round(i128::from(u[k]) * ang, Q30_SHIFT) as i32);
    let mut q = QUAT_Q30_IDENTITY;
    let step_vel = make_vel(step_angle);
    for _ in 0..steps {
        q = integrate_quat_q30(q, step_vel);
    }
    if rem != 0 {
        q = integrate_quat_q30(q, make_vel(rem));
    }
    q
}

/// Unit helper ensuring `Q14_ONE` is referenced consistently with `svet-entity`.
pub(crate) const _Q14_CHECK: i32 = Q14_ONE;
