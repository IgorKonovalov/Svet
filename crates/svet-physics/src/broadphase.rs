//! Deterministic ID-ordered AABB broadphase (ADR-0127).

use crate::solver::RigidBody;

/// Padding added around each body's AABB during broadphase pair detection (`1/64` voxel) so
/// resting touching stacks generate persistent contact manifolds before penetrating.
pub(crate) const BROADPHASE_MARGIN: i64 = 4;

/// Cached sleeping-body X-interval entry: `(min_x, max_x, body_index)`, sorted by `(min_x, id)`.
pub(crate) type SleepX = (i64, i64, usize);

/// Finds all overlapping body index pairs `(ia, ib)` where `bodies[ia].id < bodies[ib].id` and
/// at least one body is awake, using `awake` indices (`O(A log A)`) and cached sleeping X
/// intervals (`O(A log S + K)`). Output is bit-identical to scanning all bodies.
pub(crate) fn find_pairs_active(
    bodies: &[RigidBody],
    aabbs: &[([i64; 3], [i64; 3])],
    awake: &[usize],
    sleep_x: &[SleepX],
    sleep_prefix_max_x: &[i64],
    order_scratch: &mut Vec<usize>,
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    if awake.is_empty() || bodies.len() < 2 {
        return;
    }

    // 1. Awake vs awake: sweep-and-prune along X.
    if awake.len() >= 2 {
        order_scratch.clear();
        order_scratch.extend_from_slice(awake);
        order_scratch.sort_unstable_by_key(|&i| (aabbs[i].0[0], bodies[i].id));
        for p in 0..order_scratch.len() {
            let i = order_scratch[p];
            let (ilo, ihi) = aabbs[i];
            let i_max_x = ihi[0] + BROADPHASE_MARGIN;
            for &j in &order_scratch[p + 1..] {
                let (jlo, jhi) = aabbs[j];
                if jlo[0] > i_max_x {
                    break;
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
    }

    // 2. Awake vs sleeping: binary-search cached X intervals with prefix max_x pruning.
    if !sleep_x.is_empty() {
        for &ia in awake {
            let (alo, ahi) = aabbs[ia];
            let x_hi = ahi[0] + BROADPHASE_MARGIN;
            let x_lo = alo[0] - BROADPHASE_MARGIN;
            // All sleeping entries with `min_x <= x_hi` lie in `0..end`.
            let end = sleep_x.partition_point(|&(min_x, _, _)| min_x <= x_hi);
            // All entries before `start` have `prefix_max_x < x_lo`, so none can overlap `x_lo`.
            let start = sleep_prefix_max_x[..end].partition_point(|&pmax| pmax < x_lo);
            for &(_, smax_x, js) in &sleep_x[start..end] {
                if smax_x < x_lo {
                    continue;
                }
                let (slo, shi) = aabbs[js];
                if aabb_overlaps(alo, ahi, slo, shi, BROADPHASE_MARGIN) {
                    let pair = if bodies[ia].id < bodies[js].id {
                        (ia, js)
                    } else {
                        (js, ia)
                    };
                    out.push(pair);
                }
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
