//! Connected-island sleeping, contact wake propagation and edit-box stack waking (ADR-0127).

use std::collections::VecDeque;

use crate::BodyId;
use crate::broadphase::{BROADPHASE_MARGIN, aabb_overlaps};
use crate::manifold::Manifold;
use crate::solver::{RigidBody, SolverSettings, is_body_calm};

/// Disjoint-set union over dense body indices `0..n`.
struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra < rb {
            self.parent[rb] = ra;
        } else if rb < ra {
            self.parent[ra] = rb;
        }
    }
}

/// Propagates wakefulness from any body in `seeds` to all sleeping bodies transitively touching
/// them via cached AABBs (so carving a floor under a stack wakes the entire stack immediately).
pub(crate) fn wake_connected_aabbs(
    bodies: &mut [RigidBody],
    aabbs: &[([i64; 3], [i64; 3])],
    seeds: &[usize],
) {
    let mut queue: VecDeque<usize> = seeds.iter().copied().collect();
    for &i in seeds {
        bodies[i].wake();
    }
    while let Some(i) = queue.pop_front() {
        let (ilo, ihi) = aabbs[i];
        for j in 0..bodies.len() {
            if !bodies[j].sleeping {
                continue;
            }
            let (jlo, jhi) = aabbs[j];
            if aabb_overlaps(ilo, ihi, jlo, jhi, BROADPHASE_MARGIN) {
                bodies[j].wake();
                queue.push_back(j);
            }
        }
    }
}

/// Evaluates connected awake islands across `manifolds`, puts any island whose every body has
/// been calm for at least `settings.sleep_ticks` to sleep, and returns
/// `(active_islands_count, newly_slept_body_ids)` in ascending `BodyId` order.
pub(crate) fn evaluate_islands_and_sleep(
    bodies: &mut [RigidBody],
    aabbs: &mut [([i64; 3], [i64; 3])],
    manifolds: &[Manifold],
    pairs: &[(Option<usize>, usize)],
    settings: &SolverSettings,
) -> (usize, Vec<BodyId>) {
    let n = bodies.len();
    let mut uf = UnionFind::new(n);

    // Update each awake body's individual calm counter first.
    for b in bodies.iter_mut() {
        if b.sleeping {
            continue;
        }
        if is_body_calm(b, settings) {
            b.sleep_ticks = b.sleep_ticks.saturating_add(1);
        } else {
            b.sleep_ticks = 0;
        }
    }

    // Union awake bodies connected by active body-body manifolds.
    for (m, &(idx_a, idx_b)) in manifolds.iter().zip(pairs.iter()) {
        if m.len == 0 {
            continue;
        }
        if let Some(ia) = idx_a
            && !bodies[ia].sleeping
            && !bodies[idx_b].sleeping
        {
            uf.union(ia, idx_b);
        }
    }

    // Group awake body indices by island root.
    let mut island_min_ticks = vec![u16::MAX; n];
    let mut island_has_awake = vec![false; n];
    for (i, b) in bodies.iter().enumerate() {
        if b.sleeping {
            continue;
        }
        let r = uf.find(i);
        island_has_awake[r] = true;
        island_min_ticks[r] = island_min_ticks[r].min(b.sleep_ticks);
    }

    let active_islands = island_has_awake.iter().filter(|&&a| a).count();

    let mut newly_slept = Vec::new();
    for i in 0..n {
        if bodies[i].sleeping {
            continue;
        }
        let r = uf.find(i);
        if island_min_ticks[r] >= settings.sleep_ticks {
            bodies[i].sleeping = true;
            bodies[i].lin_vel = svet_world::Fixed3([0; 3]);
            bodies[i].ang_vel = [0; 3];
            aabbs[i] = bodies[i].world_aabb();
            newly_slept.push(bodies[i].id);
        }
    }
    newly_slept.sort_unstable();
    (active_islands, newly_slept)
}
