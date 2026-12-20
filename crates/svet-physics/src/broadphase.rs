//! Deterministic ID-ordered AABB broadphase (ADR-0127).

use crate::solver::RigidBody;

/// Padding added around each body's AABB during broadphase pair detection (`1/64` voxel) so
/// resting touching stacks generate persistent contact manifolds before penetrating.
pub(crate) const BROADPHASE_MARGIN: i64 = 4;

/// Finds all overlapping body index pairs `(ia, ib)` where `bodies[ia].id < bodies[ib].id` and
/// at least one body is awake. Output is sorted by `(bodies[ia].id, bodies[ib].id)`.
pub(crate) fn find_pairs(
    bodies: &[RigidBody],
    aabbs: &[([i64; 3], [i64; 3])],
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    let n = bodies.len();
    if n < 2 {
        return;
    }

    // Sweep-and-prune along X, breaking ties deterministically by BodyId.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by_key(|&i| (aabbs[i].0[0], bodies[i].id));

    for p in 0..n {
        let i = order[p];
        let (ilo, ihi) = aabbs[i];
        let i_max_x = ihi[0] + BROADPHASE_MARGIN;
        let i_awake = !bodies[i].sleeping;
        for &j in &order[p + 1..] {
            let (jlo, jhi) = aabbs[j];
            if jlo[0] > i_max_x {
                break;
            }
            if !i_awake && bodies[j].sleeping {
                continue;
            }
            if aabb_overlaps(ilo, ihi, jlo, jhi, BROADPHASE_MARGIN) {
                let pair = if bodies[i].id < bodies[j].id {
                    (i, j)
                } else {
                    (j, i)
                };
                out.push(pair);
            }
        }
    }

    out.sort_unstable_by_key(|&(a, b)| (bodies[a].id, bodies[b].id));
}

/// Returns whether two `Fixed3` AABBs overlap when expanded by `margin`.
#[inline]
pub(crate) fn aabb_overlaps(
    alo: [i64; 3],
    ahi: [i64; 3],
    blo: [i64; 3],
    bhi: [i64; 3],
    margin: i64,
) -> bool {
    alo[0] <= bhi[0] + margin
        && ahi[0] + margin >= blo[0]
        && alo[1] <= bhi[1] + margin
        && ahi[1] + margin >= blo[1]
        && alo[2] <= bhi[2] + margin
        && ahi[2] + margin >= blo[2]
}
