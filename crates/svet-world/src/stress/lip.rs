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
use crate::support::{CellKey, CellMap, CellSet, Seen, neighbors};

use super::hinge::brick_min_slice_area;
use super::load_graph::LoadAnalysis;
use super::{DIRS_6, ShearFailure, StressCtx, connected_cell_patches_26, is_ductile_material};

/// Maximum voxel cross-section area (`<= 3` voxels thick across an `8`-voxel brick face)
/// treated as a thin brittle breach lip neck.
const THIN_LIP_MAX_SLICE_AREA: u32 = 24;

/// Maximum cell count of an isolated coarse breach lip snapped by the thin-neck check.
const THIN_LIP_MAX_CELLS: usize = 16;

/// Maximum cell count of a connected sub-`solid_min` hanging masonry fringe component (large
/// enough to span a full curved crenellated tower bastion parapet ring).
const FRINGE_LIP_MAX_CELLS: usize = 96;

/// Minimum solid voxels in a supported sub-`solid_min` hanging fringe component before snapping
/// (avoids over-carving 1–7 voxel surface roughness corners).
const FRINGE_LIP_MIN_VOXELS: u32 = 8;

/// Minimum brick reach (`>= 3` bricks = `>= 2.4 m`) both in BFS hops through the fringe and in
/// horizontal Manhattan distance from `support_cells` before snapping a single-attachment
/// horizontal unbraced brittle cantilever (sparing 1–2 brick eaves/cornices).
const FRINGE_CANTILEVER_MIN_DIST: u32 = 3;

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

    let changed = crate::support::unique_cells(changed);
    let mut seeds = Vec::with_capacity(changed.len().saturating_mul(7));
    for &c in changed.as_ref() {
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
        let mut attach_cells = Vec::new();
        let mut attach_set = CellSet::default();
        let mut seam_lo = [i32::MAX; 3];
        let mut seam_hi = [i32::MIN; 3];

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
                    valid = false;
                    break 'bfs;
                };
                if nc.solid == 0 {
                    continue;
                }
                if nc.solid >= solid_min || ctx.rules.holds(nb, nc) {
                    // Only treat `nb` as an actual physical support if voxels in `u` and `nb`
                    // genuinely touch across their shared 8x8 brick face (not separated by an
                    // air gap inside `u`).
                    let Some((flo, fhi)) = touching_face_voxel_bounds(ctx.map, ctx.mats, u, nb)
                    else {
                        continue;
                    };
                    if nb.0[2] < u.0[2] {
                        valid = false;
                        break 'bfs;
                    }
                    if support_set.insert(nk) {
                        support_cells.push(nb);
                    }
                    if attach_set.insert(CellKey(u)) {
                        attach_cells.push(u);
                    }
                    for k in 0..3 {
                        seam_lo[k] = seam_lo[k].min(flo[k]);
                        seam_hi[k] = seam_hi[k].max(fhi[k]);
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

        if !valid || total_solid == 0 {
            continue;
        }
        let Some(seam) = fringe_lip_seam(
            &comp,
            &comp_set,
            total_solid,
            &support_cells,
            &support_set,
            &attach_cells,
            (seam_lo, seam_hi),
        ) else {
            continue;
        };

        comp.sort_unstable();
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

fn fringe_lip_seam(
    comp: &[CellCoord],
    comp_set: &CellSet,
    total_solid: u32,
    support_cells: &[CellCoord],
    support_set: &CellSet,
    attach_cells: &[CellCoord],
    (seam_lo, seam_hi): ([i32; 3], [i32; 3]),
) -> Option<EditOp> {
    if support_cells.is_empty() {
        // Completely unattached mid-air `< solid_min` island (`0` touching load-bearing
        // neighbors and `0` solid below): always detach.
        let lo = comp[0].min_voxel().0;
        let hi = lo.map(|v| v + 1);
        return Some(EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        ));
    }
    if total_solid < FRINGE_LIP_MIN_VOXELS
        || connected_cell_patches_26(support_cells, support_set).len() > 1
    {
        return None;
    }
    // Detach downward pendant lips (`min_comp_z < min_sup_z`) and long unbraced horizontal
    // brittle cantilevers (`>= 3` bricks = `>= 2.4 m` out into open air with `0` vertical
    // support beneath any cell), sparing 1–2 brick eaves/cornices.
    let min_comp_z = comp.iter().map(|c| c.0[2]).min().unwrap_or(i32::MAX);
    let min_sup_z = support_cells
        .iter()
        .map(|s| s.0[2])
        .min()
        .unwrap_or(i32::MIN);
    let is_pendant = min_comp_z < min_sup_z;
    let is_long_cantilever = !is_pendant
        && max_bfs_dist_from_attach(comp_set, attach_cells) >= FRINGE_CANTILEVER_MIN_DIST
        && max_horiz_dist_from_support(comp, support_cells) >= FRINGE_CANTILEVER_MIN_DIST;
    if !is_pendant && !is_long_cantilever {
        return None;
    }
    let (lo, hi) = if seam_lo[0] <= seam_hi[0] {
        (seam_lo, seam_hi.map(|v| v + 1))
    } else {
        bounds_voxels(attach_cells)
    };
    Some(EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        Mode::Carve,
    ))
}

fn max_bfs_dist_from_attach(comp_set: &CellSet, attach_cells: &[CellCoord]) -> u32 {
    let mut dist: CellMap<u32> = CellMap::default();
    let mut q = VecDeque::new();
    let mut max_d = 0u32;
    for &c in attach_cells {
        if dist.insert(CellKey(c), 1).is_none() {
            q.push_back(c);
            max_d = 1;
        }
    }
    while let Some(u) = q.pop_front() {
        let d = dist[&CellKey(u)];
        for nb in neighbors(u) {
            let nk = CellKey(nb);
            if comp_set.contains(&nk) && !dist.contains_key(&nk) {
                let nd = d.saturating_add(1);
                dist.insert(nk, nd);
                max_d = max_d.max(nd);
                q.push_back(nb);
            }
        }
    }
    max_d
}

fn max_horiz_dist_from_support(comp: &[CellCoord], support_cells: &[CellCoord]) -> u32 {
    comp.iter()
        .map(|c| {
            support_cells
                .iter()
                .map(|s| {
                    c.0[0]
                        .abs_diff(s.0[0])
                        .saturating_add(c.0[1].abs_diff(s.0[1]))
                })
                .min()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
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
                && touching_face_voxel_bounds(ctx.map, ctx.mats, c, below).is_some()
        }
    }
}

/// If 6-adjacent coarse bricks `a` and `b` share at least one touching pair of solid non-liquid
/// voxels across their common 8x8 boundary plane, returns the inclusive world-voxel `(lo, hi)`
/// bounds of those touching voxels on `a`'s face.
fn touching_face_voxel_bounds(
    map: &crate::store::ChunkMap,
    mats: &crate::material::MaterialTable,
    a: CellCoord,
    b: CellCoord,
) -> Option<([i32; 3], [i32; 3])> {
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
        let lo = a.min_voxel().0;
        return Some((lo, lo.map(|v| v + BRICK_EDGE - 1)));
    };
    ba.decode(&mut buf_a);
    let Ok(bb) = reader.brick(b) else {
        let lo = a.min_voxel().0;
        return Some((lo, lo.map(|v| v + BRICK_EDGE - 1)));
    };
    bb.decode(&mut buf_b);
    let solid = |m| m != crate::material::AIR && !mats.is_liquid(m);
    let (fa, fb) = if dir > 0 { (7usize, 0usize) } else { (0, 7) };
    let amin = a.min_voxel().0;
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    let mut found = false;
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
                found = true;
                for k in 0..3 {
                    let w = amin[k] + pa[k] as i32;
                    lo[k] = lo[k].min(w);
                    hi[k] = hi[k].max(w);
                }
            }
        }
    }
    found.then_some((lo, hi))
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
