//! Thin hanging upper breach-lip and sub-`solid_min` brittle masonry sliver detachment
//! (`ADR-0144`, `Plan 0205` Phase 5).
//!
//! Complements `load_graph.rs` (coarse `>= solid_min` load paths) and `hinge.rs` (upward notched
//! columns) by catching thin (`<= 3`-voxel) brittle masonry teeth and pendant lips left dangling
//! from the upper rim of a carved breach, while sparing ductile timber (`tensile >= compressive`)
//! and intact arches/vaults (`lever == 0` or bridged at `>= 2` supports).

use std::collections::VecDeque;

use crate::coarse::CellCoord;
use crate::coords::BRICK_EDGE;
use crate::edit::{EditOp, Mode};
use crate::fixed::{FIXED_ONE, Fixed3};
use crate::material::Material;
use crate::store::ChunkReader;
use crate::support::{CellKey, CellSet, Seen, neighbors};

use super::hinge::brick_min_slice_area;
use super::load_graph::LoadAnalysis;
use super::{DIRS_6, ShearFailure, StressCtx, connected_cell_patches_26, is_ductile_material};

/// Maximum voxel cross-section area (`<= 3` voxels thick across an `8`-voxel brick face)
/// treated as a thin brittle breach lip neck.
const THIN_LIP_MAX_SLICE_AREA: u32 = 24;

/// Maximum cell count of an isolated coarse breach lip snapped by the thin-neck check.
const THIN_LIP_MAX_CELLS: usize = 16;

/// Maximum cell count of a connected sub-`solid_min` hanging masonry fringe component.
const FRINGE_LIP_MAX_CELLS: usize = 12;

/// Minimum solid voxels in a sub-`solid_min` hanging fringe component before snapping (avoids
/// over-carving 1–7 voxel surface roughness corners).
const FRINGE_LIP_MIN_VOXELS: u32 = 8;

/// Whether `m` is brittle masonry/stone (`compressive_strength >= 4 * tensile_strength` and
/// non-ductile; ADR-0144).
#[inline]
pub(super) fn is_brittle_material(m: &Material) -> bool {
    !is_ductile_material(m)
        && m.tensile_strength > 0
        && u32::from(m.compressive_strength) >= u32::from(m.tensile_strength).saturating_mul(4)
}

/// Whether `cells` are predominantly brittle masonry with zero indestructible rows.
fn is_brittle_patch(ctx: &StressCtx<'_>, cells: &[CellCoord], analysis: &LoadAnalysis) -> bool {
    let (mut brittle_vox, mut total_vox) = (0u64, 0u64);
    for &c in cells {
        let Some(&i) = analysis.cell_index.get(&CellKey(c)) else {
            continue;
        };
        let cc = analysis.cell_data[i];
        if ctx.mats.is_indestructible(cc.dominant) {
            return false;
        }
        total_vox += u64::from(cc.solid);
        if ctx.mats.get(cc.dominant).is_some_and(is_brittle_material) {
            brittle_vox += u64::from(cc.solid);
        }
    }
    total_vox > 0 && brittle_vox * 2 >= total_vox
}

/// Returns true when a single-neck `lever >= 1` cantilever `wing` is either:
/// 1. A pure downward/pendant brittle masonry hang supported *only* from `+Z` above (zero
///    horizontal or below support), or
/// 2. A small (`<= 16` cells) blast-edge brittle masonry lip directly touched by `changed` (or
///    its immediate 6-neighbor) whose attachment neck is `<= 3` voxels thick (`slice_area <= 24`).
pub(super) fn is_thin_or_pendant_breach_lip(
    ctx: &StressCtx<'_>,
    neck: &[CellCoord],
    wing: &[CellCoord],
    ref_support: &CellSet,
    analysis: &LoadAnalysis,
    changed_near: &CellSet,
) -> bool {
    if neck.is_empty() || wing.is_empty() || !is_brittle_patch(ctx, neck, analysis) {
        return false;
    }

    // Check which cardinal directions attach `neck` to `ref_support`.
    let mut dir_counts = [0usize; 6];
    for &u in neck {
        for (d, &[dx, dy, dz]) in DIRS_6.iter().enumerate() {
            let n = CellCoord([
                u.0[0].saturating_add(dx),
                u.0[1].saturating_add(dy),
                u.0[2].saturating_add(dz),
            ]);
            if ref_support.contains(&CellKey(n)) {
                dir_counts[d] += 1;
            }
        }
    }

    // 1. Pure downward pendant hanging strictly from `+Z` (dir index 5) above: masonry has near-
    //    zero vertical hanging tensile capacity once undercut by an edit.
    let touches_edit = wing.iter().any(|c| changed_near.contains(&CellKey(*c)));
    if touches_edit && dir_counts[5] > 0 && dir_counts[..5].iter().all(|&n| n == 0) {
        return true;
    }

    // 2. Thin blast-edge brittle lip (`<= 3`-voxel neck) adjacent to the carved breach.
    if !touches_edit || wing.len() > THIN_LIP_MAX_CELLS || dir_counts[4] > 0 {
        return false;
    }
    let best_dir = (0..6).max_by_key(|&d| (dir_counts[d], 6 - d)).unwrap_or(0);
    let support_axis = best_dir / 2;
    let mut reader = ChunkReader::new(ctx.map);
    let mut total_slice_area = 0u32;
    for &u in neck {
        let a = brick_min_slice_area(&mut reader, ctx.mats, u, support_axis);
        total_slice_area = total_slice_area.saturating_add(a);
    }
    total_slice_area <= THIN_LIP_MAX_SLICE_AREA
}

/// Scans `changed` and its immediate 6-neighbors for sub-`solid_min` (`1 <= solid < solid_min`)
/// brittle masonry slivers/cross-lips left dangling at the edge of a carved breach with no solid
/// support beneath them and at most one support attachment patch (so bridged arches/ribs are
/// untouched).
pub(super) fn find_hanging_fringe_lips(
    ctx: &mut StressCtx<'_>,
    changed: &[CellCoord],
    max_shears: usize,
    claimed: &mut CellSet,
    out: &mut Vec<ShearFailure>,
) {
    let solid_min = ctx.params.support.solid_min;
    if changed.is_empty() || solid_min <= 1 || out.len() >= max_shears {
        return;
    }

    let mut seeds = Vec::with_capacity(changed.len() * 7);
    for &c in changed {
        seeds.push(c);
        seeds.extend(neighbors(c));
    }
    seeds.sort_unstable();
    seeds.dedup();

    let mut visited = CellSet::default();
    for start in seeds {
        if out.len() >= max_shears {
            break;
        }
        let sk = CellKey(start);
        if claimed.contains(&sk) || visited.contains(&sk) {
            continue;
        }
        let Seen::Cell(sc) = ctx.cells.get(start, 1, ctx.mats, &mut ctx.reader) else {
            continue;
        };
        if sc.solid == 0
            || sc.solid >= solid_min
            || ctx.rules.holds(start, sc)
            || ctx.mats.is_indestructible(sc.dominant)
            || !ctx.mats.get(sc.dominant).is_some_and(is_brittle_material)
        {
            continue;
        }
        // Only treat as a hanging breach lip if there is no load-bearing vertical support directly
        // beneath `start`.
        if has_solid_below(ctx, start, solid_min) {
            continue;
        }

        // Flood the connected sub-`solid_min` unsupported brittle fringe component.
        let mut comp = vec![start];
        let mut comp_set = CellSet::default();
        comp_set.insert(sk);
        visited.insert(sk);
        let mut q = VecDeque::new();
        q.push_back(start);
        let mut total_solid = u32::from(sc.solid);
        let mut valid = true;
        let mut support_cells = Vec::new();
        let mut support_set = CellSet::default();

        'bfs: while let Some(u) = q.pop_front() {
            ctx.steps += 1;
            if has_solid_below(ctx, u, solid_min) {
                valid = false;
                break 'bfs;
            }
            for nb in neighbors(u) {
                let nk = CellKey(nb);
                if comp_set.contains(&nk) || claimed.contains(&nk) {
                    continue;
                }
                let Seen::Cell(nc) = ctx.cells.get(nb, 1, ctx.mats, &mut ctx.reader) else {
                    if support_set.insert(nk) {
                        support_cells.push(nb);
                    }
                    continue;
                };
                if nc.solid == 0 {
                    continue;
                }
                if nc.solid >= solid_min || ctx.rules.holds(nb, nc) {
                    // Only treat `nb` as an actual physical support if voxels in `u` and `nb`
                    // genuinely touch across their shared 8x8 brick face (not separated by an
                    // air gap inside `u`).
                    if !bricks_touch_face(ctx.map, ctx.mats, u, nb) {
                        continue;
                    }
                    if nb.0[2] < u.0[2] {
                        valid = false;
                        break 'bfs;
                    }
                    if support_set.insert(nk) {
                        support_cells.push(nb);
                    }
                    continue;
                }
                if ctx.mats.is_indestructible(nc.dominant)
                    || !ctx.mats.get(nc.dominant).is_some_and(is_brittle_material)
                    || comp.len() >= FRINGE_LIP_MAX_CELLS
                {
                    valid = false;
                    break 'bfs;
                }
                comp_set.insert(nk);
                visited.insert(nk);
                comp.push(nb);
                total_solid = total_solid.saturating_add(u32::from(nc.solid));
                q.push_back(nb);
            }
        }

        if !valid || total_solid < FRINGE_LIP_MIN_VOXELS || support_cells.is_empty() {
            continue;
        }
        // Only snap genuinely downward-hanging pendant lips (`min_comp_z < min_support_z`,
        // spanning `>= 2` vertical bricks or suspended strictly below its support), sparing
        // horizontal eaves/cornices and 45-degree Gothic rib vaults & flying buttresses.
        let min_comp_z = comp.iter().map(|c| c.0[2]).min().unwrap_or(i32::MAX);
        let min_sup_z = support_cells
            .iter()
            .map(|s| s.0[2])
            .min()
            .unwrap_or(i32::MIN);
        if min_comp_z >= min_sup_z {
            continue;
        }
        // Must hang from a single contiguous overhead support patch (spares bridged arches).
        if connected_cell_patches_26(&support_cells, &support_set).len() > 1 {
            continue;
        }

        comp.sort_unstable();
        let (lo, hi) = bounds_voxels(&comp);
        let seam = EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        );
        for &c in &comp {
            claimed.insert(CellKey(c));
        }
        out.push(ShearFailure {
            seam,
            cells: comp,
            wood_prop: false,
        });
    }
}

fn has_solid_below(ctx: &mut StressCtx<'_>, c: CellCoord, solid_min: u16) -> bool {
    let Some(bz) = c.0[2].checked_sub(1) else {
        return true;
    };
    let below = CellCoord([c.0[0], c.0[1], bz]);
    match ctx.cells.get(below, 1, ctx.mats, &mut ctx.reader) {
        Seen::Unknown => true,
        Seen::Cell(bc) => {
            (bc.solid >= solid_min || ctx.rules.holds(below, bc))
                && bricks_touch_face(ctx.map, ctx.mats, c, below)
        }
    }
}

/// Whether 6-adjacent coarse bricks `a` and `b` share at least one touching pair of solid
/// non-liquid voxels across their common 8x8 boundary plane.
fn bricks_touch_face(
    map: &crate::store::ChunkMap,
    mats: &crate::material::MaterialTable,
    a: CellCoord,
    b: CellCoord,
) -> bool {
    let d = [b.0[0] - a.0[0], b.0[1] - a.0[1], b.0[2] - a.0[2]];
    let (ax, dir) = if d[0] != 0 {
        (0, d[0])
    } else if d[1] != 0 {
        (1, d[1])
    } else {
        (2, d[2])
    };
    let mut reader = ChunkReader::new(map);
    let mut buf_a = [crate::material::AIR; crate::coords::BRICK_VOXELS];
    let mut buf_b = [crate::material::AIR; crate::coords::BRICK_VOXELS];
    let Ok(ba) = reader.brick(a) else {
        return true;
    };
    ba.decode(&mut buf_a);
    let Ok(bb) = reader.brick(b) else {
        return true;
    };
    bb.decode(&mut buf_b);
    let solid = |m| m != crate::material::AIR && !mats.is_liquid(m);
    let (fa, fb) = if dir > 0 { (7usize, 0usize) } else { (0, 7) };
    for u in 0..8usize {
        for v in 0..8usize {
            let (pa, pb) = match ax {
                0 => ([fa, u, v], [fb, u, v]),
                1 => ([u, fa, v], [u, fb, v]),
                _ => ([u, v, fa], [u, v, fb]),
            };
            let ia = pa[0] + pa[1] * 8 + pa[2] * 64;
            let ib = pb[0] + pb[1] * 8 + pb[2] * 64;
            if solid(buf_a[ia]) && solid(buf_b[ib]) {
                return true;
            }
        }
    }
    false
}

fn bounds_voxels(cells: &[CellCoord]) -> ([i32; 3], [i32; 3]) {
    let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
    for &u in cells {
        let bmin = u.min_voxel().0;
        for k in 0..3 {
            lo[k] = lo[k].min(bmin[k]);
            hi[k] = hi[k].max(bmin[k] + BRICK_EDGE);
        }
    }
    (lo, hi)
}
