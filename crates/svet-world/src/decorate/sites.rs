//! The anchor search sought from a rule's sites ([`Decoration::SITE_OFFSETS`]): the site test
//! over the region the offsets cover, tile by tile on the site's small read box, and
//! [`Decoration::anchors`] only where a holding site names an anchor.
//!
//! The site region is the anchor region moved by every offset, as a box: per axis from the
//! anchor region's low bound plus the least offset to its high bound plus the greatest. Every
//! voxel of it reads inside the inner box, because each offset's site box lies inside the
//! rule's read box ([`super::Reads::holds_sites`], checked where the rule is used) and the anchor
//! region grown by the read box is in the halo. A tile whose site boxes are one material holds
//! no site, nor does one the rule's pre-test skips (the site's contract).

use crate::coords::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, VoxelCoord};

use super::cells::Cells;
use super::{Anchored, Decoration, Pass, PassCount, Span};

/// `rule`'s anchors for chunk `coord` with anchor extents `e`, sought from its sites: the
/// site tested at every voxel of the site region (through `site`, the site's pass), and
/// `anchors` called once at each distinct `s - o` inside the anchor region for a holding site
/// `s` and an offset `o` (through `pass`), pushed onto `found` tagged `pass_id`. The anchors
/// found are those of the every-voxel search by the site's contract.
pub(super) fn find_from_sites<R: Decoration>(
    cells: &Cells<'_>,
    rule: &R,
    (pass, site): (&Pass, &Pass),
    (coord, e): (ChunkCoord, [u8; 3]),
    pass_id: u8,
    found: &mut Vec<Anchored>,
    count: &mut PassCount,
) {
    let read = cells.halo;
    let cmin = coord.min_voxel().0;
    let region = Span::anchors(e);
    let amin = [0, 1, 2].map(|k| cmin[k] + region.lo[k]);
    let aend = cmin.map(|c| c + CHUNK_EDGE);
    let offsets = R::SITE_OFFSETS.iter().map(|o| o.map(i32::from));
    let (olo, ohi) = offsets
        .clone()
        .fold(([i32::MAX; 3], [i32::MIN; 3]), |(lo, hi), o| {
            (
                [0, 1, 2].map(|k| lo[k].min(o[k])),
                [0, 1, 2].map(|k| hi[k].max(o[k])),
            )
        });
    let smin = [0, 1, 2].map(|k| amin[k] + olo[k]);
    let send = [0, 1, 2].map(|k| aend[k] + ohi[k]);
    let lo = smin.map(|c| c.div_euclid(BRICK_EDGE));
    let hi = send.map(|c| (c - 1).div_euclid(BRICK_EDGE));
    let mut named = Vec::new();
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let tile = [cx, cy, cz].map(|v| v * BRICK_EDGE);
                let a = [0, 1, 2].map(|k| tile[k].max(smin[k]));
                let b = [0, 1, 2].map(|k| (tile[k] + BRICK_EDGE).min(send[k]));
                if site.uniform(cells, a, b).is_some() {
                    count.anchor_tiles_uniform += 1;
                    continue;
                }
                if site.skips(rule, cells, a, b) {
                    count.anchor_tiles_skipped += 1;
                    continue;
                }
                count.anchor_tiles_searched += 1;
                for z in a[2]..b[2] {
                    for y in a[1]..b[1] {
                        for x in a[0]..b[0] {
                            let s = [x, y, z];
                            count.site_tests += 1;
                            if !rule.site(&site.at(read, s)) {
                                continue;
                            }
                            count.sites += 1;
                            for o in offsets.clone() {
                                let v = [0, 1, 2].map(|k| s[k] - o[k]);
                                if (0..3).all(|k| amin[k] <= v[k] && v[k] < aend[k]) {
                                    named.push([v[2], v[1], v[0]]);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    named.sort_unstable();
    named.dedup();
    for [z, y, x] in named {
        let v = [x, y, z];
        count.anchor_calls += 1;
        if let Some((id, rot)) = rule.anchors(&pass.at(read, v), VoxelCoord(v)) {
            count.anchors += 1;
            found.push(Anchored {
                pass: pass_id,
                at: v,
                id,
                rot,
            });
        }
    }
}

/// `rule`'s anchors at every voxel of chunk `coord`'s anchor region for extents `e` (the
/// chunk's box grown on the minus side of each axis by `e - 1`, since a prefab's minimum
/// corner sits at its anchor), reading `cells`' halo, pushed onto `found` tagged `pass_id`. A
/// tile of the brick lattice whose voxels' read boxes are one material anchors nothing (the
/// contract).
pub(super) fn find_anchors<R: Decoration>(
    cells: &Cells<'_>,
    rule: &R,
    pass: &Pass,
    (coord, e): (ChunkCoord, [u8; 3]),
    pass_id: u8,
    found: &mut Vec<Anchored>,
    count: &mut PassCount,
) {
    let read = cells.halo;
    let cmin = coord.min_voxel().0;
    let region = Span::anchors(e);
    let amin = [0, 1, 2].map(|k| cmin[k] + region.lo[k]);
    let aend = cmin.map(|c| c + CHUNK_EDGE);
    let lo = amin.map(|c| c.div_euclid(BRICK_EDGE));
    let hi = aend.map(|c| (c - 1).div_euclid(BRICK_EDGE));
    for cz in lo[2]..=hi[2] {
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let tile = [cx, cy, cz].map(|v| v * BRICK_EDGE);
                let a = [0, 1, 2].map(|k| tile[k].max(amin[k]));
                let b = [0, 1, 2].map(|k| (tile[k] + BRICK_EDGE).min(aend[k]));
                if pass.uniform(cells, a, b).is_some() {
                    count.anchor_tiles_uniform += 1;
                    continue;
                }
                if pass.skips(rule, cells, a, b) {
                    count.anchor_tiles_skipped += 1;
                    continue;
                }
                count.anchor_tiles_searched += 1;
                for z in a[2]..b[2] {
                    for y in a[1]..b[1] {
                        for x in a[0]..b[0] {
                            let v = [x, y, z];
                            let n = pass.at(read, v);
                            count.anchor_calls += 1;
                            if let Some((id, rot)) = rule.anchors(&n, VoxelCoord(v)) {
                                count.anchors += 1;
                                found.push(Anchored {
                                    pass: pass_id,
                                    at: v,
                                    id,
                                    rot,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}
