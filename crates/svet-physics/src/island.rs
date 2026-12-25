//! Connected-island sleeping, contact wake propagation and edit-box stack waking (ADR-0127).

use std::collections::VecDeque;

use crate::BodyId;
use crate::broadphase::{BROADPHASE_MARGIN, aabb_overlaps};
use crate::manifold::Manifold;
use crate::solver::{RigidBody, SolverSettings, is_body_calm};

/// Reusable `O(active)` scratch buffers for [`evaluate_islands_active`].
#[derive(Clone, Debug, Default)]
pub(crate) struct IslandScratch {
    parent: Vec<usize>,
    island_min_ticks: Vec<u16>,
    island_has_awake: Vec<bool>,
    pub(crate) newly_slept: Vec<BodyId>,
}

impl IslandScratch {
    fn reset(&mut self, n: usize) {
        self.parent.clear();
        self.parent.extend(0..n);
        self.island_min_ticks.clear();
        self.island_min_ticks.resize(n, u16::MAX);
        self.island_has_awake.clear();
        self.island_has_awake.resize(n, false);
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

/// Evaluates connected awake islands across `active` bodies (`active_pairs` indexes `0..active.len()`),
/// puts any island whose every body has been calm for at least `settings.sleep_ticks` to sleep,
/// and writes newly-slept body ids in ascending `BodyId` order into `newly_slept`.
pub(crate) fn evaluate_islands_active(
    bodies: &mut [RigidBody],
    aabbs: &mut [([i64; 3], [i64; 3])],
    active: &[usize],
    manifolds: &[Manifold],
    active_pairs: &[(Option<usize>, usize)],
    settings: &SolverSettings,
    scratch: &mut IslandScratch,
) -> usize {
    scratch.newly_slept.clear();
    let n = active.len();
    if n == 0 {
        return 0;
    }
    scratch.reset(n);

    // Update each awake body's individual calm counter first.
    for &bi in active {
        let b = &mut bodies[bi];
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
    for (m, &(slot_a, slot_b)) in manifolds.iter().zip(active_pairs.iter()) {
        if m.len == 0 {
            continue;
        }
        if let Some(sa) = slot_a
            && !bodies[active[sa]].sleeping
            && !bodies[active[slot_b]].sleeping
        {
            scratch.union(sa, slot_b);
        }
    }

    // Group active slots by island root.
    for (s, &bi) in active.iter().enumerate() {
        let b = &bodies[bi];
        if b.sleeping {
            continue;
        }
        let r = scratch.find(s);
        scratch.island_has_awake[r] = true;
        scratch.island_min_ticks[r] = scratch.island_min_ticks[r].min(b.sleep_ticks);
    }

    let active_islands = scratch.island_has_awake.iter().filter(|&&a| a).count();

    for (s, &bi) in active.iter().enumerate() {
        if bodies[bi].sleeping {
            continue;
        }
        let r = scratch.find(s);
        if scratch.island_min_ticks[r] >= settings.sleep_ticks {
            bodies[bi].sleeping = true;
            bodies[bi].lin_vel = svet_world::Fixed3([0; 3]);
            bodies[bi].ang_vel = [0; 3];
            aabbs[bi] = bodies[bi].world_aabb();
            scratch.newly_slept.push(bodies[bi].id);
        }
    }
    scratch.newly_slept.sort_unstable();
    active_islands
}
