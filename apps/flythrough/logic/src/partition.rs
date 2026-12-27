//! Deterministic hinge-last spatial partitioning for oversized rigid-body detaches
//! (`apps/flythrough/logic`, ADR-0139).

use std::cmp::Reverse;

use svet_world::CellCoord;

use crate::{MAX_DETACH_CELLS, MAX_PART_CELL_SPAN};

fn cell_bounds(cells: &[CellCoord]) -> ([i32; 3], [i32; 3]) {
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for c in cells {
        for k in 0..3 {
            lo[k] = lo[k].min(c.0[k]);
            hi[k] = hi[k].max(c.0[k]);
        }
    }
    (lo, hi)
}

fn bisect_cells(cells: &[CellCoord]) -> Vec<Vec<CellCoord>> {
    if cells.is_empty() {
        return Vec::new();
    }
    let mut stack = vec![cells.to_vec()];
    let mut parts = Vec::new();
    while let Some(mut group) = stack.pop() {
        let (lo, hi) = cell_bounds(&group);
        let spans = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
        let max_span = spans[0].max(spans[1]).max(spans[2]);
        if group.len() <= MAX_DETACH_CELLS && max_span <= MAX_PART_CELL_SPAN {
            group.sort_unstable();
            parts.push(group);
            continue;
        }
        // Split along the widest axis (preferring Z on ties for vertical trees/spires).
        let axis = if spans[2] >= spans[0] && spans[2] >= spans[1] {
            2
        } else if spans[0] >= spans[1] {
            0
        } else {
            1
        };
        group.sort_unstable_by_key(|c| (c.0[axis], c.0[0], c.0[1], c.0[2]));
        let mid = group.len() / 2;
        let split_coord = group[mid].0[axis];
        let mut left = Vec::new();
        let mut right = Vec::new();
        for c in &group {
            if c.0[axis] < split_coord {
                left.push(*c);
            } else {
                right.push(*c);
            }
        }
        if left.is_empty() || right.is_empty() {
            let right_tail = group.split_off(mid);
            stack.push(right_tail);
            stack.push(group);
        } else {
            stack.push(right);
            stack.push(left);
        }
    }
    parts
}

fn min_chebyshev_dist(cell: CellCoord, targets: &[CellCoord]) -> i32 {
    targets
        .iter()
        .map(|t| {
            (cell.0[0] - t.0[0])
                .abs()
                .max((cell.0[1] - t.0[1]).abs())
                .max((cell.0[2] - t.0[2]).abs())
        })
        .min()
        .unwrap_or(i32::MAX)
}

/// Deterministic spatial partition of `cells` into bounded rigid sub-bodies each holding
/// `<= MAX_DETACH_CELLS` cells and spanning `<= MAX_PART_CELL_SPAN` cells per axis (ADR-0139).
///
/// Regions within the single-body cap return intact as one body. Oversized mega-structures
/// detach outer/upper parts FIRST and split-brick `hinge_cells`-adjacent parts LAST so sibling
/// parts are already carved to `AIR` before `retain_isolated_component_if_split` evaluates the
/// grounded cut boundary (never falsely anchoring half a trunk or spire on its own sibling).
pub(crate) fn partition_detach_cells(
    cells: &[CellCoord],
    hinge_cells: &[CellCoord],
) -> Vec<Vec<CellCoord>> {
    if cells.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = cell_bounds(cells);
    let max_span = (0..3).map(|k| hi[k] - lo[k] + 1).max().unwrap_or(0);
    if cells.len() <= MAX_DETACH_CELLS && max_span <= MAX_PART_CELL_SPAN {
        let mut one = cells.to_vec();
        one.sort_unstable();
        return vec![one];
    }

    let mut hinge_adj = Vec::new();
    let mut outer = Vec::new();
    if !hinge_cells.is_empty() {
        for &c in cells {
            if min_chebyshev_dist(c, hinge_cells) <= 1 {
                hinge_adj.push(c);
            } else {
                outer.push(c);
            }
        }
    }
    if !hinge_adj.is_empty() && !outer.is_empty() {
        let mut outer_parts = bisect_cells(&outer);
        outer_parts.sort_by_key(|p| {
            let (plo, phi) = cell_bounds(p);
            let dist = p
                .iter()
                .map(|&c| min_chebyshev_dist(c, hinge_cells))
                .min()
                .unwrap_or(i32::MAX);
            (Reverse(dist), Reverse(phi[2]), plo[0], plo[1], p.len())
        });
        let mut hinge_parts = bisect_cells(&hinge_adj);
        hinge_parts.sort_by_key(|p| {
            let (plo, phi) = cell_bounds(p);
            (Reverse(phi[2]), plo[0], plo[1], p.len())
        });
        outer_parts.extend(hinge_parts);
        return outer_parts;
    }

    let mut parts = bisect_cells(cells);
    parts.sort_by_key(|p| {
        let (plo, phi) = cell_bounds(p);
        (Reverse(phi[2]), plo[0], plo[1], p.len())
    });
    parts
}
