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
            let x_lo = alo[0] - BROADPHASE_MARGIN;
            let x_hi = ahi[0] + BROADPHASE_MARGIN;
            for &(_, smax_x, js) in sleep_x_window(sleep_x, sleep_prefix_max_x, x_lo, x_hi) {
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

/// Returns the sub-slice of `sleep_x` whose intervals can overlap `[x_lo, x_hi]`, pruning
/// `min_x > x_hi` on the right and `prefix_max_x < x_lo` on the left in `O(log S)`.
#[inline]
pub(crate) fn sleep_x_window<'a>(
    sleep_x: &'a [SleepX],
    sleep_prefix_max_x: &[i64],
    x_lo: i64,
    x_hi: i64,
) -> &'a [SleepX] {
    if sleep_x.is_empty() {
        return &[];
    }
    let end = sleep_x.partition_point(|&(min_x, _, _)| min_x <= x_hi);
    let start = sleep_prefix_max_x[..end].partition_point(|&pmax| pmax < x_lo);
    &sleep_x[start..end]
}

/// Finds overlapping body index pairs `(ia, ib)` (`bodies[ia].id < bodies[ib].id`) strictly
/// among newly woken bodies `woken` (`W x W`) and against remaining sleeping bodies (`W x S_1`),
/// so partial island wakes append manifolds incrementally without re-evaluating `A_0` pairs.
pub(crate) fn find_woken_pairs(
    bodies: &[RigidBody],
    aabbs: &[([i64; 3], [i64; 3])],
    woken: &[usize],
    sleep_x: &[SleepX],
    sleep_prefix_max_x: &[i64],
    order_scratch: &mut Vec<usize>,
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    if woken.is_empty() || bodies.len() < 2 {
        return;
    }

    if woken.len() >= 2 {
        order_scratch.clear();
        order_scratch.extend_from_slice(woken);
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

    if !sleep_x.is_empty() {
        for &iw in woken {
            let (alo, ahi) = aabbs[iw];
            let x_lo = alo[0] - BROADPHASE_MARGIN;
            let x_hi = ahi[0] + BROADPHASE_MARGIN;
            for &(_, smax_x, js) in sleep_x_window(sleep_x, sleep_prefix_max_x, x_lo, x_hi) {
                if smax_x < x_lo || !bodies[js].sleeping {
                    continue;
                }
                let (slo, shi) = aabbs[js];
                if aabb_overlaps(alo, ahi, slo, shi, BROADPHASE_MARGIN) {
                    let pair = if bodies[iw].id < bodies[js].id {
                        (iw, js)
                    } else {
                        (js, iw)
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
