//! Seeded shape builders: prefabs made from a seed and a few integer parameters, for a consumer
//! to give a material and place (through a decoration anchor or a scatter).
//!
//! - [`blob`]: a noise-perturbed ellipsoid, solid throughout: one 6-connected piece with no
//!   enclosed air, so it shows no pixel-sized holes.
//! - [`strand`]: a hanging chain one voxel wide that drifts sideways at most once in every
//!   `drift` voxels.
//! - [`sprinkle`]: single voxels at distinct columns over a footprint, one voxel tall.
//!
//! Every builder is integer arithmetic over [`SplitMix64`] and [`ValueNoise`], so a seed gives
//! the same prefab, and the same [`Prefab::id`], on every platform. A voxel a shape does not
//! fill is left unwritten (its mask bit clear), so a stamp leaves the world there alone.

use std::collections::VecDeque;

use crate::hash::{SplitMix64, ValueNoise, mix64};
use crate::material::MaterialId;
use crate::prefab::Prefab;

const BLOB_SALT: u64 = 0xB10B_0000_0000_0000;
const STRAND_SALT: u64 = 0x57A4_D000_0000_0000;
const SPRINKLE_SALT: u64 = 0x5941_4E00_0000_0000;

/// A blob of `material`: the voxels `p` (offsets from the centre voxel, which is `size / 2` on
/// each axis) with `sum_k p_k^2 / r_k^2 <= (256 + n(p)) / 256`, `n` a [`ValueNoise`] sample
/// scaled to `-roughness..roughness`, then made one solid piece: voxels not 6-connected to the
/// centre are dropped and air not connected to the box's boundary is filled. The surface
/// therefore lies between the ellipsoids of radii `r_k * sqrt((256 - roughness) / 256)` and
/// `r_k * sqrt((256 + roughness) / 256)`, and everything inside the inner one is solid.
///
/// The test is exact in `i128`: `256 * sum_k p_k^2 * prod_{j != k} r_j^2 <= (256 + n) *
/// prod_j r_j^2`. The noise's cell is `2^c` voxels, `c` one less than the base-2 logarithm of
/// the smallest radius, clamped to `1..=5`. The box is `2 h_k + 1` voxels on each axis, `h_k`
/// the smallest half-extent that holds the outer ellipsoid.
///
/// # Panics
///
/// When a radius is 0.
pub fn blob(seed: u64, radii: [u32; 3], roughness: u8, material: MaterialId) -> Prefab {
    assert!(
        radii.iter().all(|&r| r > 0),
        "a blob's radii are at least 1"
    );
    let r = radii.map(i128::from);
    let rough = i128::from(roughness);
    // The smallest h with 256 h^2 >= r^2 (256 + roughness).
    let half = r.map(|rk| {
        let need = rk * rk * (256 + rough);
        let mut h = rk;
        while 256 * h * h < need {
            h += 1;
        }
        h as i32
    });
    let size = half.map(|h| (2 * h + 1) as u32);
    let min_r = radii.iter().copied().min().unwrap_or(1);
    let cell_log2 = min_r.ilog2().saturating_sub(1).clamp(1, 5);
    let noise = ValueNoise::new(mix64(seed ^ BLOB_SALT), cell_log2);
    let prod = r[0] * r[0] * r[1] * r[1] * r[2] * r[2];
    let cross = [
        r[1] * r[1] * r[2] * r[2],
        r[0] * r[0] * r[2] * r[2],
        r[0] * r[0] * r[1] * r[1],
    ];
    let mut grid = Grid::new(size);
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let l = [x, y, z];
                let p = [0, 1, 2].map(|k| l[k] as i32 - half[k]);
                let lhs: i128 = (0..3)
                    .map(|k| 256 * i128::from(p[k]) * i128::from(p[k]) * cross[k])
                    .sum();
                // A sample in -32768..=32767 to -roughness..roughness, floored.
                let n = (i128::from(noise.sample(p)) * rough) >> 15;
                if lhs <= (256 + n) * prod {
                    grid.set(l, true);
                }
            }
        }
    }
    let centre = half.map(|h| h as u32);
    let solid = grid.reached_from(&[centre], true);
    // Air reached from the box's boundary stays air; every other voxel is solid.
    let boundary: Vec<[u32; 3]> = grid
        .cells()
        .filter(|&l| (0..3).any(|k| l[k] == 0 || l[k] + 1 == size[k]) && !solid.get(l))
        .collect();
    let outside = solid.reached_from(&boundary, false);
    Prefab::from_fn(size, |l| (!outside.get(l)).then_some(material))
}

/// A strand of `material`, `length` voxels long, hanging from its top voxel at local
/// `(m, m, length - 1)`, `m` the most sideways steps it can take
/// (`(length - 1) / drift`, 0 when `drift` is 0), in a box of `2m + 1` by `2m + 1` by `length`
/// voxels. Each voxel after the top is one below the one before it, or (at most once in every
/// `drift` voxels: on the moves whose index is a multiple of `drift`, and never twice in a row)
/// one step along `±x` or `±y`, both chosen by the seed. `drift` 0 is a plumb line. The strand
/// is 6-connected and never rises, so its lowest voxel is at least `length - 1 - m` below its
/// top. Its top's fixed place lets a consumer anchor it under a voxel without reading the
/// prefab.
///
/// # Panics
///
/// When `length` is 0.
pub fn strand(seed: u64, length: u32, drift: u8, material: MaterialId) -> Prefab {
    assert!(length > 0, "a strand is at least one voxel long");
    let drift = u32::from(drift);
    let m = (length - 1).checked_div(drift).unwrap_or(0);
    let size = [2 * m + 1, 2 * m + 1, length];
    let mut rng = SplitMix64(mix64(seed ^ STRAND_SALT));
    let mut grid = Grid::new(size);
    let mut at = [m as i32, m as i32, (length - 1) as i32];
    grid.set(at.map(|c| c as u32), true);
    let mut stepped = false;
    for i in 1..length {
        let r = rng.next_u64();
        let eligible = drift != 0 && i % drift == 0 && !stepped;
        if eligible && r & 1 == 1 {
            let (axis, sign) = (
                ((r >> 1) & 1) as usize,
                if r >> 2 & 1 == 1 { 1 } else { -1 },
            );
            at[axis] += sign;
            stepped = true;
        } else {
            at[2] -= 1;
            stepped = false;
        }
        grid.set(at.map(|c| c as u32), true);
    }
    Prefab::from_fn(size, |l| grid.get(l).then_some(material))
}

/// A sprinkle of `material`: a prefab of `extent[0]` by `extent[1]` by 1 voxels with `count`
/// written voxels at distinct columns, drawn by the seed (a partial Fisher-Yates shuffle of
/// the columns over [`SplitMix64`]).
///
/// # Panics
///
/// When `count` is more than the footprint's columns.
pub fn sprinkle(seed: u64, extent: [u32; 2], count: u32, material: MaterialId) -> Prefab {
    let columns = extent[0] as usize * extent[1] as usize;
    assert!(
        count as usize <= columns,
        "a sprinkle of {count} voxels does not fit {columns} columns"
    );
    let mut order: Vec<u32> = (0..columns as u32).collect();
    let mut rng = SplitMix64(mix64(seed ^ SPRINKLE_SALT));
    let mut on = vec![false; columns];
    for i in 0..count as usize {
        let j = rng.range(i as i64, columns as i64 - 1) as usize;
        order.swap(i, j);
        on[order[i] as usize] = true;
    }
    let w = extent[0] as usize;
    Prefab::from_fn([extent[0], extent[1], 1], |l| {
        on[l[0] as usize + w * l[1] as usize].then_some(material)
    })
}

/// A box of flags, x fastest.
struct Grid {
    size: [u32; 3],
    on: Vec<bool>,
}

impl Grid {
    fn new(size: [u32; 3]) -> Self {
        let n = size.iter().map(|&s| s as usize).product();
        Self {
            size,
            on: vec![false; n],
        }
    }

    fn index(&self, l: [u32; 3]) -> usize {
        let s = self.size.map(|v| v as usize);
        l[0] as usize + s[0] * (l[1] as usize + s[1] * l[2] as usize)
    }

    fn get(&self, l: [u32; 3]) -> bool {
        self.on[self.index(l)]
    }

    fn set(&mut self, l: [u32; 3], v: bool) {
        let i = self.index(l);
        self.on[i] = v;
    }

    fn cells(&self) -> impl Iterator<Item = [u32; 3]> + use<> {
        let s = self.size;
        (0..s[2]).flat_map(move |z| (0..s[1]).flat_map(move |y| (0..s[0]).map(move |x| [x, y, z])))
    }

    /// The cells whose flag is `value` that are 6-connected to `seeds` through such cells, as a
    /// grid; a seed whose flag is not `value` starts nothing. Breadth first in a fixed order.
    fn reached_from(&self, seeds: &[[u32; 3]], value: bool) -> Grid {
        let mut out = Grid::new(self.size);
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
