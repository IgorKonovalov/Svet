//! Endless streamed seven-hue crystal cavern (`--source crystals`, Plan 0167).
//!
//! Pure integer math (`i64`/`i128` only, zero floats), so every chunk generates identically on
//! any thread, in any order, and on any platform. Uses the showcase material rows (`showcase
//! rock` at [`ROCK`] and all seven glowing crystal hues: [`CRYSTAL`], [`AMETHYST`], [`EMBER`],
//! [`JADE`], [`CITRINE`], [`ROSE`], [`SAPPHIRE`]).
//!
//! Cavern volume combines three brick-aligned integer `ValueNoise` octaves (cell sizes 128, 64
//! and 16 voxels) into wide interconnected subterranean chambers, joined seamlessly with an
//! open spawn atrium around [`SPAWN`] holding seven hero crystal clusters (one per hue). Across
//! the infinite world, every 64-voxel cell deterministically anchors up to [`CLUSTERS_PER_CELL`]
//! multi-prism crystal clusters onto rock floors, walls and ceilings; every prism stays within
//! one cell edge of its anchor, so evaluating a chunk's 3x3x3 cell neighbourhood is exact.

use svet_world::hash::{ValueNoise, hash3};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource,
    layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot},
};

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

/// All seven glowing crystal cluster material rows, in table order.
pub const CRYSTAL_HUES: [MaterialId; 7] = [CRYSTAL, AMETHYST, EMBER, JADE, CITRINE, ROSE, SAPPHIRE];

/// Spawn voxel in the crystal cavern atrium (matches `cave::UNBOUNDED_SPAWN`).
pub const SPAWN: VoxelCoord = VoxelCoord([32, 32, 32]);

/// Coarse cell edge for procedural crystal cluster seeding (one chunk = 6.4 m).
const CLUSTER_CELL: i32 = CHUNK_EDGE;
/// Maximum procedural crystal clusters anchored per 64^3 cell (tuned so dense 7-hue emitters
/// exercise `lights.rs` sliding-window eviction while keeping `light place` p99 under 2 ms).
const CLUSTERS_PER_CELL: i32 = 1;

/// Density threshold above which a voxel is cavern air (~52-55% air: wide interconnected
/// subterranean chambers with solid rock floors, walls, arches and ceilings).
const AIR_ABOVE: i64 = 3600;
/// Medium octave shift (1/4 weight).
const MID_SHIFT: u32 = 2;
/// Fine octave shift (1/8 weight).
const FINE_SHIFT: u32 = 3;
/// Corner-bound rounding slack across the three brick-aligned octaves.
const MARGIN: i64 = 12;

/// Spawn atrium ellipsoid centre, semi-axes and undulating floor height (voxels).
const ATRIUM_CENTER: [i64; 3] = [56, 32, 28];
const ATRIUM_AXES: [i64; 3] = [84, 72, 48];
const ATRIUM_FLOOR_Z: i64 = 2;
const ATRIUM_FLOOR_THICK: i64 = 12;
const ATRIUM_K: i64 = 1 << 16;

/// Minimum clearance (voxels) between any crystal anchor and [`SPAWN`].
const SPAWN_EYE_CLEAR: i64 = 26;

const MACRO_SALT: u64 = 0xC275_7A10_0000_0001;
const MID_SALT: u64 = 0xC275_7A10_0000_0002;
const FINE_SALT: u64 = 0xC275_7A10_0000_0003;
const CLUSTER_SALT: u64 = 0xC275_7A10_0000_0004;
const PRISM_SALT: u64 = 0xC275_7A10_0000_0005;
const HERO_SALT: u64 = 0xC275_7A10_0000_0006;

/// One tapered crystal prism segment with its inclusive voxel AABB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Prism {
    a: [i64; 3],
    b: [i64; 3],
    r: i64,
    mat: MaterialId,
    lo: [i32; 3],
    hi: [i32; 3],
}

impl Prism {
    fn new(a: [i64; 3], b: [i64; 3], r: i64, mat: MaterialId) -> Self {
        let lo = [0, 1, 2].map(|k| (a[k].min(b[k]) - r) as i32);
        let hi = [0, 1, 2].map(|k| (a[k].max(b[k]) + r) as i32);
        Self {
            a,
            b,
            r,
            mat,
            lo,
            hi,
        }
    }

    fn overlaps(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (0..3).all(|k| self.lo[k] <= hi[k] && self.hi[k] >= lo[k])
    }

    fn contains(&self, p: [i32; 3]) -> bool {
        if (0..3).any(|k| p[k] < self.lo[k] || p[k] > self.hi[k]) {
            return false;
        }
        in_tapered_prism(self.a, self.b, self.r, p.map(i64::from))
    }
}

/// Pure integer SDF for a crystal prism from `a` to `b` with radius `r`, tapering linearly to
/// a 1-voxel-radius tip over the final 40% of its shaft (staying 6-connected on tilted shafts
/// with zero detached tip voxels).
fn in_tapered_prism(a: [i64; 3], b: [i64; 3], r: i64, p: [i64; 3]) -> bool {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let w = [0, 1, 2].map(|k| p[k] - a[k]);
    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if l2 == 0 {
        return w[0] * w[0] + w[1] * w[1] + w[2] * w[2] <= r * r;
    }
    let t = (w[0] * d[0] + w[1] * d[1] + w[2] * d[2]).clamp(0, l2);
    let e: i128 = (0..3)
        .map(|k| {
            let v = i128::from(w[k]) * i128::from(l2) - i128::from(d[k]) * i128::from(t);
            v * v
        })
        .sum();
    let l2_128 = i128::from(l2);
    let taper_start = l2 * 60 / 100;
    if t > taper_start && r > 1 {
        let span = i128::from((l2 - taper_start).max(1));
        let rem = i128::from(l2 - t);
        let r_num = i128::from(r - 1) * rem + span;
        let rhs = r_num * l2_128;
        e * span * span <= rhs * rhs
    } else {
        let rhs = i128::from(r) * l2_128;
        e <= rhs * rhs
    }
}

/// Endless streamed seven-hue crystal cave world source.
#[derive(Clone, Debug)]
pub struct CrystalCaveSource {
    pub seed: u64,
    macro_n: ValueNoise,
    mid_n: ValueNoise,
    fine_n: ValueNoise,
    hero_prisms: Vec<Prism>,
    hero_lo: [i32; 3],
    hero_hi: [i32; 3],
}

impl CrystalCaveSource {
    /// Constructs a seeded endless crystal cave source.
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            seed,
            macro_n: ValueNoise::new(seed ^ MACRO_SALT, 7),
            mid_n: ValueNoise::new(seed ^ MID_SALT, 6),
            fine_n: ValueNoise::new(seed ^ FINE_SALT, 4),
            hero_prisms: Vec::new(),
            hero_lo: [i32::MAX; 3],
            hero_hi: [i32::MIN; 3],
        };
        s.build_hero_clusters();
        s
    }

    /// The spawn voxel in the open crystal atrium.
    pub fn spawn(&self) -> VoxelCoord {
        SPAWN
    }

    /// Raw three-octave cavern density at `p`.
    fn density(&self, p: [i32; 3]) -> i64 {
        self.macro_n.sample(p)
            + (self.mid_n.sample(p) >> MID_SHIFT)
            + (self.fine_n.sample(p) >> FINE_SHIFT)
    }

    /// Horizontal ellipsoid footprint term `q_xy` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q_xy(x: i64, y: i64) -> i64 {
        let dx = x - ATRIUM_CENTER[0];
        let dy = y - ATRIUM_CENTER[1];
        dx * dx * ATRIUM_K / (ATRIUM_AXES[0] * ATRIUM_AXES[0])
            + dy * dy * ATRIUM_K / (ATRIUM_AXES[1] * ATRIUM_AXES[1])
    }

    /// Full 3D ellipsoid term `q` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q(p: [i32; 3]) -> i64 {
        let dz = i64::from(p[2]) - ATRIUM_CENTER[2];
        Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]))
            + dz * dz * ATRIUM_K / (ATRIUM_AXES[2] * ATRIUM_AXES[2])
    }

    /// Gently undulating floor height inside the spawn atrium.
    fn atrium_floor_z(&self, x: i32, y: i32) -> i64 {
        ATRIUM_FLOOR_Z + (self.fine_n.sample([x, y, 0]) >> 13)
    }

    /// Whether `p` is air before crystal prisms are stamped (natural caverns + spawn atrium).
    fn base_air(&self, p: [i32; 3]) -> bool {
        let qxy = Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]));
        if qxy <= ATRIUM_K {
            let floor = self.atrium_floor_z(p[0], p[1]);
            let z = i64::from(p[2]);
            if z <= floor && z > floor - ATRIUM_FLOOR_THICK {
                return false;
            }
            if z > floor && Self::atrium_q(p) <= ATRIUM_K {
                return true;
            }
        }
        self.density(p) > AIR_ABOVE
    }

    /// Whether box `lo..=hi` can intersect the spawn atrium or its floor slab.
    fn box_near_atrium(lo: [i32; 3], hi: [i32; 3]) -> bool {
        let min_b = [
            (ATRIUM_CENTER[0] - ATRIUM_AXES[0] - 4) as i32,
            (ATRIUM_CENTER[1] - ATRIUM_AXES[1] - 4) as i32,
            (ATRIUM_FLOOR_Z - ATRIUM_FLOOR_THICK - 6) as i32,
        ];
        let max_b = [
            (ATRIUM_CENTER[0] + ATRIUM_AXES[0] + 4) as i32,
            (ATRIUM_CENTER[1] + ATRIUM_AXES[1] + 4) as i32,
            (ATRIUM_CENTER[2] + ATRIUM_AXES[2] + 4) as i32,
        ];
        (0..3).all(|k| lo[k] <= max_b[k] && hi[k] >= min_b[k])
    }

    /// Builds seven guaranteed hero crystal clusters (all 7 hues) framing the spawn atrium
    /// in front of the start camera.
    fn build_hero_clusters(&mut self) {
        // (x, y, z_hint, out_dir, mat): floor spires framing the atrium + ceiling spires overhead.
        let sites: [([i32; 3], [i64; 3], MaterialId); 7] = [
            ([94, 8, 2], [0, 0, 1], CRYSTAL),
            ([98, 56, 2], [0, 0, 1], ROSE),
            ([122, 32, 2], [0, 0, 1], CITRINE),
            ([84, -18, 4], [0, 1, 1], SAPPHIRE),
            ([84, 82, 4], [0, -1, 1], JADE),
            ([106, 16, 60], [0, 0, -1], AMETHYST),
            ([104, 50, 60], [0, 0, -1], EMBER),
        ];
        for (idx, &(hint, dir, mat)) in sites.iter().enumerate() {
            let foot = if dir[2] < 0 {
                // Scan upward from hint to anchor directly in the cavern ceiling rock.
                let mut z = hint[2];
                while z < 110 && self.base_air([hint[0], hint[1], z]) {
                    z += 1;
                }
                [i64::from(hint[0]), i64::from(hint[1]), i64::from(z)]
            } else {
                let floor = self.atrium_floor_z(hint[0], hint[1]);
                [i64::from(hint[0]), i64::from(hint[1]), floor]
            };
            let h = hash3(self.seed ^ HERO_SALT, [idx as i32, 0, 0]);
            let count = 4 + (h % 2) as i32;
            for k in 0..count {
                let hk = hash3(self.seed ^ HERO_SALT, [idx as i32, k + 1, 0]);
                let prism = make_prism(foot, dir, mat, hk, 16, 12);
                for a in 0..3 {
                    self.hero_lo[a] = self.hero_lo[a].min(prism.lo[a]);
                    self.hero_hi[a] = self.hero_hi[a].max(prism.hi[a]);
                }
                self.hero_prisms.push(prism);
            }
        }
    }

    /// Appends all procedural crystal prisms anchored inside coarse cell `cell = [cx, cy, cz]`.
    fn cell_prisms(&self, cell: [i32; 3], out: &mut Vec<Prism>) {
        let base = cell.map(|v| v * CLUSTER_CELL);
        let spawn = SPAWN.0.map(i64::from);
        for slot in 0..CLUSTERS_PER_CELL {
            let h = hash3(
                self.seed ^ CLUSTER_SALT,
                [cell[0].wrapping_mul(4).wrapping_add(slot), cell[1], cell[2]],
            );
            let ox = 6 + (h % 52) as i32;
            let oy = 6 + ((h >> 8) % 52) as i32;
            let oz = 6 + ((h >> 16) % 52) as i32;
            let start = [base[0] + ox, base[1] + oy, base[2] + oz];
            // Bias toward floor spires (50%), wall clusters (33%), ceiling clusters (17%).
            let out_dir: [i64; 3] = match (h >> 24) % 6 {
                0..=2 => [0, 0, 1],
                3 => [0, 0, -1],
                4 => {
                    if (h >> 28) & 1 == 0 {
                        [1, 0, 0]
                    } else {
                        [-1, 0, 0]
                    }
                }
                _ => {
                    if (h >> 28) & 1 == 0 {
                        [0, 1, 0]
                    } else {
                        [0, -1, 0]
                    }
                }
            };
            let Some(foot) = self.find_surface_in_cell(base, start, out_dir) else {
                continue;
            };
            // Verify open cavern air in front of the anchor so prisms emerge into chambers.
            let probe1 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 8) as i32);
            let probe2 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 18) as i32);
            if !self.base_air(probe1) || !self.base_air(probe2) {
                continue;
            }
            // Keep clear of the spawn eye.
            let d2: i64 = (0..3).map(|k| (foot[k] - spawn[k]).pow(2)).sum();
            if d2 < SPAWN_EYE_CLEAR * SPAWN_EYE_CLEAR {
                continue;
            }
            // Distribute all 7 hues across cells and slots so adjacent clusters contrast.
            let mix = cell[0]
                .wrapping_mul(3)
                .wrapping_add(cell[1].wrapping_mul(5))
                .wrapping_add(cell[2].wrapping_mul(7))
                .wrapping_add(slot * 2)
                .wrapping_add(((h >> 36) & 7) as i32);
            let mat = CRYSTAL_HUES[mix.rem_euclid(CRYSTAL_HUES.len() as i32) as usize];
            let count = 3 + ((h >> 44) % 2) as i32;
            for k in 0..count {
                let hk = hash3(
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(32) + slot * 8 + k, cell[1], cell[2]],
                );
                out.push(make_prism(foot, out_dir, mat, hk, 11, 13));
            }
        }
    }

    /// Marches from `start` along `±out_dir` inside the cell `[base, base + 64)` to locate a
    /// rock-to-air boundary (`foot` rock, `foot + 2 * out_dir` air).
    fn find_surface_in_cell(
        &self,
        base: [i32; 3],
        start: [i32; 3],
        out_dir: [i64; 3],
    ) -> Option<[i64; 3]> {
        let start_air = self.base_air(start);
        // If starting in air, march backward (-out_dir) to hit rock; if in rock, march forward.
        let step_dir: [i32; 3] = if start_air {
            out_dir.map(|v| -(v as i32) * 4)
        } else {
            out_dir.map(|v| (v as i32) * 4)
        };
        let mut p = start;
        for _ in 0..14 {
            let next = [0, 1, 2].map(|k| p[k] + step_dir[k]);
            if (0..3).any(|k| next[k] < base[k] || next[k] >= base[k] + CLUSTER_CELL) {
                return None;
            }
            let next_air = self.base_air(next);
            if next_air != start_air {
                let rock = if start_air { next } else { p };
                return Some(rock.map(i64::from));
            }
            p = next;
        }
        None
    }

    /// Collects every prism (hero + procedural in the 3x3x3 cell neighbourhood) whose AABB
    /// overlaps `lo..=hi`.
    fn prisms_overlapping(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<Prism> {
        let mut prisms = Vec::new();
        if (0..3).all(|k| self.hero_lo[k] <= hi[k] && self.hero_hi[k] >= lo[k]) {
            for p in &self.hero_prisms {
                if p.overlaps(lo, hi) {
                    prisms.push(*p);
                }
            }
        }
        let c_lo = lo.map(|v| v.div_euclid(CLUSTER_CELL) - 1);
        let c_hi = hi.map(|v| v.div_euclid(CLUSTER_CELL) + 1);
        let mut cell_buf = Vec::new();
        for cz in c_lo[2]..=c_hi[2] {
            for cy in c_lo[1]..=c_hi[1] {
                for cx in c_lo[0]..=c_hi[0] {
                    cell_buf.clear();
                    self.cell_prisms([cx, cy, cz], &mut cell_buf);
                    for p in &cell_buf {
                        if p.overlaps(lo, hi) {
                            prisms.push(*p);
                        }
                    }
                }
            }
        }
        prisms
    }

    /// Pure per-voxel evaluation, matching [`WorldSource::chunk`] byte for byte.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        let prisms = self.prisms_overlapping(p, p);
        for pr in &prisms {
            if pr.contains(p) {
                return pr.mat;
            }
        }
        if self.base_air(p) { AIR } else { ROCK }
    }

    /// Uniform-brick proof from the eight brick corners when no prism or spawn atrium overlaps.
    fn uniform_from_corners(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let corners: [[i32; 3]; 8] =
            std::array::from_fn(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }));
        let d = corners.map(|c| self.density(c));
        if d.iter().all(|&v| v > AIR_ABOVE + MARGIN) {
            return Some(AIR);
        }
        if d.iter().all(|&v| v <= AIR_ABOVE - MARGIN) {
            return Some(ROCK);
        }
        None
    }

    /// Evaluates one 8x8x8 brick at minimum voxel `b` given the chunk's overlapping prisms.
    fn brick_with(&self, b: [i32; 3], chunk_prisms: &[Prism]) -> Brick {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let brick_prisms: Vec<Prism> = chunk_prisms
            .iter()
            .copied()
            .filter(|pr| pr.overlaps(b, hi))
            .collect();
        let near_atrium = Self::box_near_atrium(b, hi);
        if brick_prisms.is_empty()
            && !near_atrium
            && let Some(m) = self.uniform_from_corners(b, hi)
        {
            return Brick::Uniform(m);
        }
        let mc = self.macro_n.corners(self.macro_n.cell_of(b));
        let dc = self.mid_n.corners(self.mid_n.cell_of(b));
        let fc = self.fine_n.corners(self.fine_n.cell_of(b));
        Brick::from_fn(|l| {
            let p = [0, 1, 2].map(|k| b[k] + l[k]);
            for pr in &brick_prisms {
                if pr.contains(p) {
                    return pr.mat;
                }
            }
            if near_atrium {
                if self.base_air(p) {
                    return AIR;
                }
                return ROCK;
            }
            let d = self.macro_n.interpolate(&mc, p)
                + (self.mid_n.interpolate(&dc, p) >> MID_SHIFT)
                + (self.fine_n.interpolate(&fc, p) >> FINE_SHIFT);
            if d > AIR_ABOVE { AIR } else { ROCK }
        })
    }
}

/// Constructs one tilted, rooted crystal prism from `foot` growing along `out_dir`.
fn make_prism(
    foot: [i64; 3],
    out_dir: [i64; 3],
    mat: MaterialId,
    h: u64,
    min_len: i64,
    len_span: i64,
) -> Prism {
    let r = 2 + (h % 2) as i64;
    let len = min_len + ((h >> 8) % len_span as u64) as i64;
    // Two orthogonal tangent axes perpendicular to `out_dir` (which has 1 or 2 non-zero axes).
    let (u, v): ([i64; 3], [i64; 3]) = if out_dir[2] != 0 && out_dir[0] == 0 && out_dir[1] == 0 {
        ([1, 0, 0], [0, 1, 0])
    } else if out_dir[0] != 0 {
        ([0, 1, 0], [0, 0, 1])
    } else {
        ([1, 0, 0], [0, 0, 1])
    };
    let jit_u = ((h >> 16) % 11) as i64 - 5;
    let jit_v = ((h >> 24) % 11) as i64 - 5;
    let tilt_max = (len / 2).max(2);
    let tilt_span = (2 * tilt_max + 1) as u64;
    let tu = ((h >> 32) % tilt_span) as i64 - tilt_max;
    let tv = ((h >> 44) % tilt_span) as i64 - tilt_max;
    // Embed root 4 voxels into rock along -out_dir so prisms stay anchored on sloped surfaces.
    let a = [0, 1, 2].map(|k| foot[k] - out_dir[k] * 4 + u[k] * jit_u + v[k] * jit_v);
    let b = [0, 1, 2].map(|k| a[k] + out_dir[k] * len + u[k] * tu + v[k] * tv);
    Prism::new(a, b, r, mat)
}

impl WorldSource for CrystalCaveSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let hi = base.map(|v| v + CHUNK_EDGE - 1);
        let prisms = self.prisms_overlapping(base, hi);
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let b = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick_with(b, &prisms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_matches_material_and_populates_all_seven_hues() {
        let src = CrystalCaveSource::new(1);
        let mut counts = [0u64; 16];
        for cz in -1..=1 {
            for cy in -1..=1 {
                for cx in 0..=2 {
                    let coord = ChunkCoord([cx, cy, cz]);
                    let mut chunk = Chunk::default();
                    src.chunk(coord, &mut chunk);
                    let base = coord.min_voxel().0;
                    for slot in 0..CHUNK_BRICKS {
                        let bm = brick_of_slot(slot);
                        let br = chunk.brick(slot);
                        for idx in 0..512 {
                            counts[usize::from(br.get(idx))] += 1;
                        }
                        if slot % 16 == 0 {
                            let p = [
                                base[0] + bm[0] * BRICK_EDGE + 3,
                                base[1] + bm[1] * BRICK_EDGE + 5,
                                base[2] + bm[2] * BRICK_EDGE + 2,
                            ];
                            let idx = (2 * 64 + 5 * 8 + 3) as usize;
                            assert_eq!(br.get(idx), src.material(p), "mismatch at {p:?}");
                        }
                    }
                }
            }
        }
        for &h in &CRYSTAL_HUES {
            assert!(counts[usize::from(h)] > 0, "missing crystal hue {h}");
        }
    }
}
