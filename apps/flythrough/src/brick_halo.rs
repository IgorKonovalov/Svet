//! A halo ([`svet_world::decorate::Halo`]) filled brick by brick from a source's own brick function:
//! the testbed sources' direct [`svet_world::WorldSource::halo`] and `coarse_halo`, which
//! generate the chunk and its margin only instead of the trait default's 27 chunks.

use svet_world::{BRICK_EDGE, MaterialId, decorate::Halo, layout::BRICK_VOXELS, layout::Brick};

/// The box of whole bricks of the world's 8³ lattice that covers `out`'s box: its minimum
/// corner and its size, both in the halo's units (voxels, or cells on a coarse halo).
pub(crate) fn brick_cover(out: &Halo) -> ([i32; 3], [i32; 3]) {
    let min = out.min().0;
    let size = out.size();
    let lo = min.map(|c| c.div_euclid(BRICK_EDGE) * BRICK_EDGE);
    let hi = [0, 1, 2].map(|k| (min[k] + size[k] - 1).div_euclid(BRICK_EDGE) * BRICK_EDGE);
    (lo, [0, 1, 2].map(|k| hi[k] - lo[k] + BRICK_EDGE))
}

/// Fills `out` from the bricks of the world's 8³ lattice that meet its box, `brick(lo)` the
/// brick whose minimum corner is `lo` (in the halo's units), each asked once. Answers the one
/// material when every such brick is `Uniform` in it.
pub(crate) fn fill_from_bricks(
    out: &mut Halo,
    mut brick: impl FnMut([i32; 3]) -> Brick,
) -> Option<MaterialId> {
    fill_from_voxels(out, |b, v| match brick(b) {
        Brick::Uniform(m) => Some(m),
        full => {
            full.decode(v);
            None
        }
    })
}

/// [`fill_from_bricks`] without the encoding: `brick(lo, v)` answers the one material of a
/// uniform brick, or `None` with its voxels written into `v` in brick order. Answers the one
/// material when every brick answers it.
pub(crate) fn fill_from_voxels(
    out: &mut Halo,
    mut brick: impl FnMut([i32; 3], &mut [MaterialId; BRICK_VOXELS]) -> Option<MaterialId>,
) -> Option<MaterialId> {
    let (lo, size) = brick_cover(out);
    if out.size().contains(&0) {
        return None;
    }
    let n = size.map(|s| s as usize);
    let e = BRICK_EDGE as usize;
    let mut cover = vec![0 as MaterialId; n[0] * n[1] * n[2]];
    let mut scratch = [0 as MaterialId; BRICK_VOXELS];
    let mut one: Option<Option<MaterialId>> = None;
    for bz in (0..n[2]).step_by(e) {
        for by in (0..n[1]).step_by(e) {
            for bx in (0..n[0]).step_by(e) {
                let b = [bx, by, bz].map(|c| c as i32);
                let here = brick([0, 1, 2].map(|k| lo[k] + b[k]), &mut scratch);
                one = Some(match one {
                    None => here,
                    Some(prev) => prev.filter(|&p| here == Some(p)),
                });
                for z in 0..e {
                    for y in 0..e {
                        let row = bx + n[0] * (by + y + n[1] * (bz + z));
                        let dst = &mut cover[row..row + e];
                        match here {
                            Some(m) => dst.fill(m),
                            None => {
                                let src = e * (y + e * z);
                                dst.copy_from_slice(&scratch[src..src + e]);
                            }
                        }
                    }
                }
            }
        }
    }
    if lo == out.min().0 && size == out.size() {
        // The box is whole bricks: the cover is the halo, in the same order.
        let mut it = cover.into_iter();
        out.fill_with(|_| it.next().unwrap_or(0));
    } else {
        out.fill_with(|p| {
            let l = [0, 1, 2].map(|k| (p[k] - lo[k]) as usize);
            cover[l[0] + n[0] * (l[1] + n[1] * l[2])]
        });
    }
    one.flatten()
}

#[cfg(test)]
mod tests {
    use svet_world::{
        AIR, ChunkCoord, ChunkExtent, VoxelCoord, WorldSource, layout::Chunk, lod::ClipCoord,
        lod::ClipFill, lod::MipRule,
    };

    use super::*;
    use crate::cave::{CaveSource, HallSource};
    use crate::outdoor::{BARK, OutdoorSource, Spawn, is_leaf};
    use crate::trees::{ForestSource, LEAF_FILL, TreeDensity};

    /// `S` with the trait's default halos: every chunk (clip chunk) the box meets generated
    /// and copied.
    struct Default27<'a, S>(&'a S);

    impl<S: WorldSource> WorldSource for Default27<'_, S> {
        fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
            self.0.chunk(coord, out);
        }

        fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
            self.0.coarse_chunk(at, rule, out)
        }
    }

    /// The direct halo of chunk `c` with `margin`, after asserting it equals the default's
    /// voxel for voxel.
    fn same_halo<S: WorldSource>(s: &S, c: [i32; 3], margin: u8) -> Halo {
        let coord = ChunkCoord(c);
        let (mut direct, mut slow) = (Halo::around(coord, margin), Halo::around(coord, margin));
        s.halo(&mut direct);
        Default27(s).halo(&mut slow);
        assert!(
            direct == slow,
            "chunk {c:?}, margin {margin}: the halos differ"
        );
        direct
    }

    /// The direct coarse halo of clip chunk `c` at `level`, after asserting its cells equal the
    /// default's, and that a one-material answer is the default's or holds for every cell.
    fn same_coarse<S: WorldSource>(s: &S, level: u8, c: [i32; 3], margin: u8) -> ClipFill {
        let at = ClipCoord::new(level, c);
        let (mut direct, mut slow) = (
            Halo::around(at.chunk, margin),
            Halo::around(at.chunk, margin),
        );
        let fd = s.coarse_halo(at, MipRule::Half, &mut direct);
        let fs = Default27(s).coarse_halo(at, MipRule::Half, &mut slow);
        assert!(
            direct == slow,
            "clip chunk {c:?} at level {level}: the cells differ"
        );
        match (fd, fs) {
            (ClipFill::Uniform(a), ClipFill::Uniform(b)) => assert_eq!(a, b),
            (ClipFill::Cells, ClipFill::Cells) => {}
            (ClipFill::Uniform(m), ClipFill::Cells) => {
                let mut all = Halo::around(at.chunk, margin);
                all.fill(m);
                assert!(
                    slow == all,
                    "clip chunk {c:?}: uniform {m} over mixed cells"
                );
            }
            other => panic!("clip chunk {c:?} at level {level}: {other:?}"),
        }
        fd
    }

    /// The hills' direct halo is the 27-chunk halo voxel for voxel: on the surface at the
    /// outside spawn, at the tunnel's mouth with an unaligned margin, at the chamber and in the
    /// caverns deep under it.
    #[test]
    fn the_hills_direct_halo_is_the_default() {
        let hills = OutdoorSource::new(1);
        let spawn = hills.spawn(Spawn::Outside).0.chunk().0;
        let mouth = hills.tunnel()[0].map(|v| (v as i32).div_euclid(64));
        let chamber = hills.chamber().chunk().0;
        let a = same_halo(&hills, spawn, 8);
        same_halo(&hills, mouth, 13);
        let c = same_halo(&hills, chamber, 8);
        same_halo(&hills, [chamber[0], chamber[1] + 3, chamber[2] - 2], 8);
        // The cases are not trivial: air and ground both, and the chamber's air under rock.
        let size = a.size();
        let at = |h: &Halo, l: [i32; 3]| h.get(VoxelCoord([0, 1, 2].map(|k| h.min().0[k] + l[k])));
        let mixed = |h: &Halo| {
            (0..size[2]).any(|z| at(h, [0, 0, z]) == AIR)
                && (0..size[2]).any(|z| at(h, [0, 0, z]) != AIR)
        };
        assert!(mixed(&a) && mixed(&c));
    }

    /// The hills' direct coarse halo at level 1 is the 27-clip-chunk halo cell for cell: at the
    /// surface, over the tunnel and the chamber, deep in rock and high in the sky, the last
    /// two one material.
    #[test]
    fn the_hills_direct_coarse_halo_is_the_default() {
        let hills = OutdoorSource::new(1);
        let spawn = hills
            .spawn(Spawn::Outside)
            .0
            .chunk()
            .0
            .map(|v| v.div_euclid(2));
        let chamber = hills.chamber().chunk().0.map(|v| v.div_euclid(2));
        assert_eq!(same_coarse(&hills, 1, spawn, 8), ClipFill::Cells);
        assert_eq!(same_coarse(&hills, 1, [0, 0, 4], 9), ClipFill::Cells);
        same_coarse(&hills, 1, chamber, 8);
        assert!(matches!(
            same_coarse(&hills, 1, [5, -4, 1], 8),
            ClipFill::Uniform(crate::cave::ROCK)
        ));
        assert_eq!(
            same_coarse(&hills, 1, [5, -4, 7], 8),
            ClipFill::Uniform(AIR)
        );
        // A coarser level reads the same way.
        same_coarse(&hills, 3, [0, 0, 1], 8);
    }

    /// The forest's direct halo is the 27-chunk halo voxel for voxel, its trees included: at a
    /// tree's base and beside a tree whose box reaches into the margin only.
    #[test]
    fn the_forests_direct_halo_is_the_default() {
        let forest = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
        let [lo, hi] = forest.placements()[0].bounds();
        let base = VoxelCoord(lo).chunk().0;
        let h = same_halo(&forest, base, 8);
        // The chunk past the tree's +x face, when the box ends within the margin of it.
        let past = VoxelCoord([hi[0] + 5, lo[1], lo[2]]).chunk().0;
        same_halo(&forest, past, 8);
        // The far copies (and at level 1 the grown form's roots): the direct coarse halo is the
        // 27 clip chunks' over a tree.
        let grown = ForestSource::grown(OutdoorSource::new(1), TreeDensity::Forest, 4, Vec::new());
        for f in [&forest, &grown] {
            let full = VoxelCoord(f.placements()[0].bounds()[0]).chunk();
            for level in [1, 3] {
                same_coarse(f, level, ClipCoord::of_chunk(level, full).chunk.0, 8);
            }
        }
        let size = h.size();
        let tree = (0..size[2]).any(|z| {
            (0..size[1]).any(|y| {
                (0..size[0]).any(|x| {
                    let m = h.get(VoxelCoord([0, 1, 2].map(|k| h.min().0[k] + [x, y, z][k])));
                    m == BARK || is_leaf(m)
                })
            })
        });
        assert!(tree, "the halo at a tree's base holds no tree");
    }

    /// The caves' direct halos are the 27-chunk halos voxel for voxel: the unbounded cave at
    /// its spawn pocket and away from it, the bounded cave across its shell, the hall at its
    /// corner.
    #[test]
    fn the_caves_direct_halo_is_the_default() {
        let open = CaveSource::unbounded(1);
        same_halo(&open, [0, 0, 0], 8);
        same_halo(&open, [3, -2, 1], 11);
        let bounded = CaveSource::new(1, ChunkExtent::new([0, 0, 0], [4, 4, 4]));
        same_halo(&bounded, [0, 0, 0], 8);
        same_halo(&HallSource::new(1), [-1, -6, 0], 8);
        // No coarse path: the default answers on its first ask.
        let at = ClipCoord::new(1, [0, 0, 0]);
        let mut h = Halo::around(at.chunk, 8);
        assert_eq!(
            open.coarse_halo(at, MipRule::Half, &mut h),
            ClipFill::Unsupported
        );
    }
}
