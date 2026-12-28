//! Chunk mips (ADR-0003): three coarser copies of a chunk, 32³, 16³ and 8³ cells, for the
//! LOD-only tier.
//!
//! A cell of level `n` covers `2^n` voxels along each axis and is built from its eight
//! children at level `n - 1` (level 0 being the voxels): it is air only when all eight are
//! air, and otherwise takes the material most of its non-air children hold, ties going to
//! the lowest id. The rule is conservative: any solid child keeps the cell solid, so thin
//! gaps close and openings shrink by up to a cell, but no surface disappears.
//!
//! That rule is [`MipRule::AnySolid`], the one [`ChunkMips::build`] applies. The far field's
//! clip chunks and their edit overlay take the half rule instead (ADR-0028), through
//! [`ChunkMips::build_with`]: under [`MipRule::Half`] a cell of level `n` is solid when at least
//! 4 of its 8 children are. Its material is the most frequent among its *exposed* solid children
//! (a child with an air face neighbour at level `n - 1`), else among all its solid children,
//! ties to the lowest id.
//!
//! Exposure is read inside the chunk only: a neighbour across the chunk's face is not air to
//! it, so a chunk's mips depend on its own voxels alone.
//!
//! [`MipRule::Porous`] keeps a canopy's share of solid to air at every level (ADR-0114): a cell
//! of level `n` with `k` solid children is solid when [`hash3`] of its coordinate, salted by the
//! level, modulo 8 is under `k`, so a cell is solid with probability `k / 8` and a crown kept at
//! three eighths stays three eighths at every level, its holes in seeded places. Its material is
//! the children's [`majority`]. A full cell (`k` 8) is always solid and an empty one never, so a
//! solid block reduces as under the other rules. The coordinate is the cell's in the cube the
//! levels are reduced over ([`cube_levels_at`]'s origin), so a cube reduced in tiles gives the
//! cells it gives whole.
//!
//! Each level is stored as mip-bricks of 8³ cells, the same `Brick` type as voxel bricks
//! (`Uniform` when every cell agrees), so a mip-brick fills one pool slot in the mirror.
//! Level 1 has 4³ = 64 mip-bricks, level 2 has 2³ = 8 and level 3 has 1; mip-brick `i` of a
//! level with `e` mip-bricks along an edge sits at `(i % e, i / e % e, i / e²)`, and cells in
//! a mip-brick are indexed x-fastest like voxels in a brick.

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::coords::{BRICK_EDGE, BRICK_VOXELS, CHUNK_BRICKS, brick_of_slot, index_in_brick};
use crate::hash::hash3;
use crate::material::{AIR, MaterialId};

/// Mip levels kept for a LOD-only chunk and far-field edit overlay (`32^3..2^3` cells).
pub const MIP_LEVELS: usize = 5;
/// Mip-bricks in each level, level 1 first (`L4` holds `4^3` and `L5` holds `2^3` in one brick).
pub const MIP_BRICKS: [usize; MIP_LEVELS] = [64, 8, 1, 1, 1];

/// A chunk's mips: `levels[n - 1]` holds level `n`'s mip-bricks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkMips {
    levels: [Vec<Brick>; MIP_LEVELS],
}

/// How a mip cell is reduced from its children (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MipRule {
    /// Solid when any child is; the majority of the solid children. The LOD-only ring's rule.
    AnySolid,
    /// The half rule level by level, the exposed children's majority.
    Half,
    /// Solid with the share of its solid children, by a seeded hash; their majority.
    Porous,
}

/// The salt of [`MipRule::Porous`]'s hash; level `n`'s is this plus `n`.
const POROUS_SALT: u64 = 0x0114_9025;

/// The material a cell takes from its eight children: the most frequent non-air material,
/// ties to the lowest id, or air when every child is air.
pub fn majority(children: [MaterialId; 8]) -> MaterialId {
    let mut v = children;
    v.sort_unstable();
    let mut best = AIR;
    let mut best_n = 0;
    let mut i = 0;
    while i < 8 {
        let m = v[i];
        let mut j = i;
        while j < 8 && v[j] == m {
            j += 1;
        }
        // Ascending order: a later run replaces the best only with a strictly larger count.
        if m != AIR && j - i > best_n {
            best = m;
            best_n = j - i;
        }
        i = j;
    }
    best
}

impl ChunkMips {
    /// The mips of `chunk` under `rule`.
    pub fn build_with(chunk: &Chunk, rule: MipRule) -> Self {
        // A chunk of one material has every cell of every level that material under any rule.
        if let Brick::Uniform(m) = chunk.brick(0)
            && chunk.bricks().iter().all(|b| *b == Brick::Uniform(*m))
        {
            return Self {
                levels: MIP_BRICKS.map(|n| vec![Brick::Uniform(*m); n]),
            };
        }
        match rule {
            MipRule::AnySolid => Self::build(chunk),
            MipRule::Half | MipRule::Porous => {
                let [l1, l2, l3, l4, l5] = cube_levels_5(&dense(chunk), 64, rule);
                Self {
                    levels: [
                        pack(&l1, 32),
                        pack(&l2, 16),
                        pack(&l3, 8),
                        pack(&l4, 4),
                        pack(&l5, 2),
                    ],
                }
            }
        }
    }

    /// The mips of `chunk`, built level by level under the any-solid majority rule above
    /// ([`MipRule::AnySolid`]).
    pub fn build(chunk: &Chunk) -> Self {
        if let Brick::Uniform(m) = chunk.brick(0)
            && chunk.bricks().iter().all(|b| *b == Brick::Uniform(*m))
        {
            return Self {
                levels: MIP_BRICKS.map(|n| vec![Brick::Uniform(*m); n]),
            };
        }
        // Level 1 cells, 32³ x-fastest, from the voxels brick by brick.
        let mut l1 = vec![AIR; 32 * 32 * 32];
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let base = b.map(|v| v * (BRICK_EDGE / 2));
            match chunk.brick(slot) {
                Brick::Uniform(m) => {
                    for z in 0..4 {
                        for y in 0..4 {
                            for x in 0..4 {
                                l1[cell_index(32, [base[0] + x, base[1] + y, base[2] + z])] = *m;
                            }
                        }
                    }
                }
                Brick::Full(p) => {
                    let mut v = [AIR; BRICK_VOXELS];
                    p.decode(&mut v);
                    for z in 0..4 {
                        for y in 0..4 {
                            for x in 0..4 {
                                let children = std::array::from_fn(|i| {
                                    let o = [i as i32 & 1, (i as i32 >> 1) & 1, i as i32 >> 2];
                                    v[index_in_brick([2 * x + o[0], 2 * y + o[1], 2 * z + o[2]])]
                                });
                                l1[cell_index(32, [base[0] + x, base[1] + y, base[2] + z])] =
                                    majority(children);
                            }
                        }
                    }
                }
            }
        }
        let l2 = downsample(&l1, 32);
        let l3 = downsample(&l2, 16);
        let l4 = downsample(&l3, 8);
        let l5 = downsample(&l4, 4);
        Self {
            levels: [
                pack(&l1, 32),
                pack(&l2, 16),
                pack(&l3, 8),
                pack(&l4, 4),
                pack(&l5, 2),
            ],
        }
    }

    /// The mip-bricks of level `n` (1 to [`MIP_LEVELS`]).
    pub fn level(&self, n: usize) -> &[Brick] {
        &self.levels[n - 1]
    }

    /// The material of cell `c` of level `n` (each component in `0..64 >> n`).
    pub fn cell(&self, n: usize, c: [i32; 3]) -> MaterialId {
        assert!(
            (1..=MIP_LEVELS).contains(&n),
            "mip level {n} out of 1..={MIP_LEVELS}"
        );
        let edge = crate::coords::CHUNK_EDGE >> n;
        assert!(
            c.iter().all(|&v| (0..edge).contains(&v)),
            "mip level {n} cell {c:?} out of 0..{edge}"
        );
        if edge < BRICK_EDGE {
            return self.levels[n - 1][0].get(index_in_brick(c));
        }
        let e: i32 = edge / BRICK_EDGE;
        let b = c.map(|v| v / BRICK_EDGE);
        let l = c.map(|v| v % BRICK_EDGE);
        self.levels[n - 1][(b[0] + e * (b[1] + e * b[2])) as usize].get(index_in_brick(l))
    }

    /// `Full` mip-bricks over all levels.
    pub fn full_bricks(&self) -> usize {
        self.levels.iter().flatten().filter(|b| b.is_full()).count()
    }
}

/// Levels 1 to 3 of a cube of `edge`³ voxels (x-fastest, `edge` a multiple of 8) under
/// `rule`: cubes of `edge / 2`, `edge / 4` and `edge / 8` cells, x-fastest, reduced as a
/// chunk's mips are (exposure read inside the cube only). A chunk's mips are this over its
/// 64³ voxels; a prefab's far copies (ADR-0091) are this over its box.
pub fn cube_levels(l0: &[MaterialId], edge: i32, rule: MipRule) -> [Vec<MaterialId>; 3] {
    cube_levels_at(l0, edge, rule, [0; 3])
}

/// [`cube_levels`] of a cube whose voxel 0 sits at `origin` (a multiple of 8 on each axis) of a
/// larger cube: [`MipRule::Porous`] hashes a cell of level `n` at `(origin >> n) + c`, the
/// coordinate the larger cube gives it. The other rules read no coordinate.
pub(crate) fn cube_levels_at(
    l0: &[MaterialId],
    edge: i32,
    rule: MipRule,
    origin: [i32; 3],
) -> [Vec<MaterialId>; 3] {
    assert!(edge > 0 && edge % 8 == 0, "a cube edge of {edge}");
    assert!(
        origin.iter().all(|v| v % 8 == 0),
        "an origin off the 8 lattice: {origin:?}"
    );
    assert_eq!(l0.len(), (edge * edge * edge) as usize);
    match rule {
        MipRule::AnySolid => {
            let l1 = downsample(l0, edge);
            let l2 = downsample(&l1, edge / 2);
            let l3 = downsample(&l2, edge / 4);
            [l1, l2, l3]
        }
        MipRule::Half => {
            let l1 = half_down(l0, edge);
            let l2 = half_down(&l1, edge / 2);
            let l3 = half_down(&l2, edge / 4);
            [l1, l2, l3]
        }
        MipRule::Porous => {
            let l1 = porous_down(l0, edge, origin, 1);
            let l2 = porous_down(&l1, edge / 2, origin, 2);
            let l3 = porous_down(&l2, edge / 4, origin, 3);
            [l1, l2, l3]
        }
    }
}

/// Levels 1 to 5 of a cube of `edge`³ voxels (`edge` a multiple of 32) under `rule`.
fn cube_levels_5(l0: &[MaterialId], edge: i32, rule: MipRule) -> [Vec<MaterialId>; MIP_LEVELS] {
    assert!(edge > 0 && edge % 32 == 0, "a cube edge of {edge}");
    assert_eq!(l0.len(), (edge * edge * edge) as usize);
    let step = |src: &[MaterialId], cur: i32, n: u8| match rule {
        MipRule::AnySolid => downsample(src, cur),
        MipRule::Half => half_down(src, cur),
        MipRule::Porous => porous_down(src, cur, [0; 3], n),
    };
    let l1 = step(l0, edge, 1);
    let l2 = step(&l1, edge / 2, 2);
    let l3 = step(&l2, edge / 4, 3);
    let l4 = step(&l3, edge / 8, 4);
    let l5 = step(&l4, edge / 16, 5);
    [l1, l2, l3, l4, l5]
}

/// Only level `level` (`1..=5`) of [`cube_levels_at`], stopping after `level` reductions so
/// callers that keep one level skip finer-than-needed reductions at `level < 5`.
pub(crate) fn cube_level_at(
    l0: &[MaterialId],
    edge: i32,
    rule: MipRule,
    origin: [i32; 3],
    level: u8,
) -> Vec<MaterialId> {
    assert!(
        (1..=MIP_LEVELS as u8).contains(&level),
        "mip level {level} out of 1..={MIP_LEVELS}"
    );
    let align = 1i32 << level;
    assert!(edge > 0 && edge % align == 0, "a cube edge of {edge}");
    assert!(
        origin.iter().all(|v| v % align == 0),
        "an origin off the {align} lattice: {origin:?}"
    );
    assert_eq!(l0.len(), (edge * edge * edge) as usize);
    let mut cur_edge = edge;
    let mut cur = match rule {
        MipRule::AnySolid => downsample(l0, cur_edge),
        MipRule::Half => half_down(l0, cur_edge),
        MipRule::Porous => porous_down(l0, cur_edge, origin, 1),
    };
    for n in 2..=level {
        cur_edge /= 2;
        cur = match rule {
            MipRule::AnySolid => downsample(&cur, cur_edge),
            MipRule::Half => half_down(&cur, cur_edge),
            MipRule::Porous => porous_down(&cur, cur_edge, origin, n),
        };
    }
    cur
}

/// Level `n` of a cube of `edge`³ cells of level `n - 1` under [`MipRule::Porous`], the cube's
/// voxel 0 at `origin`.
fn porous_down(src: &[MaterialId], edge: i32, origin: [i32; 3], n: u8) -> Vec<MaterialId> {
    let half = edge / 2;
    let eu = edge as usize;
    let hu = half as usize;
    let plane = eu * eu;
    let at = origin.map(|v| v >> n);
    let salt = POROUS_SALT + u64::from(n);
    let mut out = vec![AIR; hu * hu * hu];
    for z in 0..hu {
        let z0 = (2 * z) * plane;
        let z1 = z0 + plane;
        let oz = z * hu * hu;
        for y in 0..hu {
            let y0 = (2 * y) * eu;
            let y1 = y0 + eu;
            let r00 = z0 + y0;
            let r10 = z0 + y1;
            let r01 = z1 + y0;
            let r11 = z1 + y1;
            let ozy = oz + y * hu;
            for x in 0..hu {
                let x0 = 2 * x;
                let x1 = x0 + 1;
                let c0 = src[r00 + x0];
                let c1 = src[r00 + x1];
                let c2 = src[r10 + x0];
                let c3 = src[r10 + x1];
                let c4 = src[r01 + x0];
                let c5 = src[r01 + x1];
                let c6 = src[r11 + x0];
                let c7 = src[r11 + x1];
                if (c0 | c1 | c2 | c3 | c4 | c5 | c6 | c7) == AIR {
                    continue;
                }
                if c0 == c1 && c0 == c2 && c0 == c3 && c0 == c4 && c0 == c5 && c0 == c6 && c0 == c7
                {
                    out[ozy + x] = c0;
                    continue;
                }
                let children = [c0, c1, c2, c3, c4, c5, c6, c7];
                let k = u64::from(c0 != AIR)
                    + u64::from(c1 != AIR)
                    + u64::from(c2 != AIR)
                    + u64::from(c3 != AIR)
                    + u64::from(c4 != AIR)
                    + u64::from(c5 != AIR)
                    + u64::from(c6 != AIR)
                    + u64::from(c7 != AIR);
                if k == 8
                    || hash3(salt, [at[0] + x as i32, at[1] + y as i32, at[2] + z as i32]) % 8 < k
                {
                    out[ozy + x] = majority(children);
                }
            }
        }
    }
    out
}

fn cell_index(edge: i32, c: [i32; 3]) -> usize {
    (c[0] + edge * (c[1] + edge * c[2])) as usize
}

/// The next level of a cube of `edge`³ cells.
fn downsample(src: &[MaterialId], edge: i32) -> Vec<MaterialId> {
    let half = edge / 2;
    let mut out = vec![AIR; (half * half * half) as usize];
    for z in 0..half {
        for y in 0..half {
            for x in 0..half {
                let children = std::array::from_fn(|i| {
                    let o = [i as i32 & 1, (i as i32 >> 1) & 1, i as i32 >> 2];
                    src[cell_index(edge, [2 * x + o[0], 2 * y + o[1], 2 * z + o[2]])]
                });
                out[cell_index(half, [x, y, z])] = majority(children);
            }
        }
    }
    out
}

/// The chunk's voxels as one 64³ array, x-fastest.
fn dense(chunk: &Chunk) -> Vec<MaterialId> {
    let mut out = vec![AIR; 64 * 64 * 64];
    let mut v = [AIR; BRICK_VOXELS];
    for slot in 0..CHUNK_BRICKS {
        let base = brick_of_slot(slot).map(|c| c * BRICK_EDGE);
        chunk.brick(slot).decode(&mut v);
        for z in 0..BRICK_EDGE {
            for y in 0..BRICK_EDGE {
                let row = cell_index(64, [base[0], base[1] + y, base[2] + z]);
                let src = index_in_brick([0, y, z]);
                out[row..row + BRICK_EDGE as usize]
                    .copy_from_slice(&v[src..src + BRICK_EDGE as usize]);
            }
        }
    }
    out
}

/// Per cell of a cube of `edge`³: solid with a face neighbour inside the cube that is air.
fn exposed(cells: &[MaterialId], edge: i32) -> Vec<bool> {
    let mut out = vec![false; cells.len()];
    for z in 0..edge {
        for y in 0..edge {
            for x in 0..edge {
                let i = cell_index(edge, [x, y, z]);
                if cells[i] == AIR {
                    continue;
                }
                let c = [x, y, z];
                out[i] = (0..3).any(|k| {
                    [-1, 1].into_iter().any(|d| {
                        let mut n = c;
                        n[k] += d;
                        (0..edge).contains(&n[k]) && cells[cell_index(edge, n)] == AIR
                    })
                });
            }
        }
    }
    out
}

/// The next level of a cube of `edge`³ cells under [`MipRule::Half`].
fn half_down(src: &[MaterialId], edge: i32) -> Vec<MaterialId> {
    let exposed = exposed(src, edge);
    let half = edge / 2;
    let mut out = vec![AIR; (half * half * half) as usize];
    for z in 0..half {
        for y in 0..half {
            for x in 0..half {
                let idx: [usize; 8] = std::array::from_fn(|i| {
                    let o = [i as i32 & 1, (i as i32 >> 1) & 1, i as i32 >> 2];
                    cell_index(edge, [2 * x + o[0], 2 * y + o[1], 2 * z + o[2]])
                });
                if idx.iter().filter(|&&i| src[i] != AIR).count() < 4 {
                    continue;
                }
                // `majority` skips air, so a hidden child is masked out as air.
                let seen = idx.map(|i| if exposed[i] { src[i] } else { AIR });
                let m = majority(seen);
                out[cell_index(half, [x, y, z])] = if m != AIR {
                    m
                } else {
                    majority(idx.map(|i| src[i]))
                };
            }
        }
    }
    out
}

/// Cuts a cube of `edge`³ cells into mip-bricks of 8³, collapsing uniform ones. Sub-brick cubes
/// (`edge` 4 or 2 for mip levels 4 and 5) pack into one brick's `[0..edge]^3` corner, collapsing
/// to [`Brick::Uniform`] when every cell in `[0..edge]^3` agrees.
fn pack(cells: &[MaterialId], edge: i32) -> Vec<Brick> {
    if edge < BRICK_EDGE {
        let first = cells[0];
        if cells.iter().all(|&c| c == first) {
            return vec![Brick::Uniform(first)];
        }
        let mut v = [AIR; BRICK_VOXELS];
        for z in 0..edge {
            for y in 0..edge {
                let row = cell_index(edge, [0, y, z]);
                let dst = index_in_brick([0, y, z]);
                v[dst..dst + edge as usize].copy_from_slice(&cells[row..row + edge as usize]);
            }
        }
        return vec![Brick::encode(&v)];
    }
    let e = edge / BRICK_EDGE;
    let mut out = Vec::with_capacity((e * e * e) as usize);
    let mut v = [AIR; BRICK_VOXELS];
    for bz in 0..e {
        for by in 0..e {
            for bx in 0..e {
                let base = [bx, by, bz].map(|c| c * BRICK_EDGE);
                for z in 0..BRICK_EDGE {
                    for y in 0..BRICK_EDGE {
                        let row = cell_index(edge, [base[0], base[1] + y, base[2] + z]);
                        let dst = index_in_brick([0, y, z]);
                        v[dst..dst + BRICK_EDGE as usize]
                            .copy_from_slice(&cells[row..row + BRICK_EDGE as usize]);
                    }
                }
                out.push(Brick::encode(&v));
            }
        }
    }
    out
}
