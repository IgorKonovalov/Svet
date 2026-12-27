//! Edit-triggered `45 deg`-corbel-cone cantilever shear, partial-brick voxel-hinge failure and
//! `< solid_min` fringe-brick sweeping (ADR-0139).
//!
//! Structural stress runs only when seeded by edited [`CellCoord`]s (never as an unedited
//! world-load sweep) and uses 100% integer deterministic arithmetic with ascending tie-breaks:
//!
//! 1. **Cantilever shear (`45 deg` corbel cone):** Starting from non-vertically-grounded
//!    load-bearing cells adjacent to `changed`, a bounded (`<= max_region`) local subgraph stops
//!    at vertically grounded boundary cells `G`. A multi-source `0-1` BFS propagates `lever = 0`
//!    upward and within a `45 deg` compressive corbel/arch cone (`dz == +1`, `|dx| <= 1`,
//!    `|dy| <= 1`) so two-pier arches, rib vaults and flying buttresses carry zero bending
//!    moment. Cells outside the compressive cone accumulate horizontal cantilever lever arm
//!    `lever >= 1`; overloaded necks emit a `2`-voxel fracture `seam` and the cantilevered
//!    `cells` (plus swept `< solid_min` fringe bricks).
//! 2. **Partial-brick voxel hinge:** Edit-touched partial bricks (`0 < solid < 512`) are scanned
//!    slice by slice across a bounded horizontal window (`<= 5 x 5` cells). An isolated trunk or
//!    pier cross-section narrowed by an edit whose upper body reaches no alternate anchor and
//!    exceeds the hinge's eccentric bending or shear capacity emits a `1`-voxel fracture `seam`
//!    strictly at the thinnest hinge layer `z_h` (leaving the rooted stump below `z_h` and ground
//!    bricks untouched) plus the upper body and all attached `< solid_min` fringe bricks.

use std::collections::VecDeque;

mod hinge;

use crate::coarse::{CellCoord, CoarseCell, CoarseGrid};
use crate::coords::BRICK_EDGE;
use crate::edit::{EditOp, Mode};
use crate::fixed::{FIXED_ONE, Fixed3};
use crate::hash::mix64;
use crate::material::MaterialTable;
use crate::store::{ChunkMap, ChunkReader, World, read};
use crate::support::{
    AnchorRules, Anchors, CellKey, CellMap, CellSet, Cells, Region, Seen, SupportSettings, measure,
    neighbors,
};

/// Fixed denominator for [`StressSettings::shear_scale`] and [`StressSettings::bend_scale`].
pub(super) const STRESS_DENOM: u128 = 256;

/// Maximum vertical column probe depth in cells (`512` bricks = `409.6 m`) before treating a
/// column as grounded in an unbounded world.
const MAX_VERTICAL_PROBE: usize = 512;

/// Maximum horizontal XY cluster extent in cells (`5 x 5 = 25` bricks) scanned per partial-brick
/// voxel-hinge group.
pub(super) const MAX_HINGE_WINDOW_AXIS: i32 = 5;

/// Cardinal neighbor directions (`-x, +x, -y, +y, -z, +z`), matching `support::neighbors`.
const DIRS_6: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

/// Configuration of the edit-triggered cantilever-shear and voxel-hinge query (ADR-0139).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StressSettings {
    /// Underlying coarse support settings (`solid_min = 64`, `max_region = 8192`, boundary
    /// anchors).
    pub support: SupportSettings,
    /// Calibrated dead-weight shear factor against `voxels * strength * 256`.
    pub shear_scale: u32,
    /// Calibrated cantilever bending factor against `depth * voxels * strength * 256`.
    pub bend_scale: u32,
    /// Maximum [`ShearFailure`] entries returned per query (default `4`).
    pub max_shears: u8,
}

impl StressSettings {
    /// [`StressSettings::default`] as a constant: default support thresholds, shear factor `16`
    /// (overloads past `16x` single-neck capacity), bending factor `12` (overloads past
    /// `~21.3x` section modulus, leaving `>= 3x` margin on intact spans/vaults/boughs), and at
    /// most `4` failures per edit.
    pub const DEFAULT: Self = Self {
        support: SupportSettings::DEFAULT,
        shear_scale: 16,
        bend_scale: 12,
        max_shears: 4,
    };
}

impl Default for StressSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One overloaded cantilever abutment or partial-brick felling hinge detected by
/// [`find_overstressed`] (ADR-0139).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShearFailure {
    /// `1..=2`-voxel fracture carve severing the over-stressed neck or hinge.
    pub seam: EditOp,
    /// Detached cells (ascending, deduplicated, including swept `< solid_min` fringe bricks)
    /// once `seam` applies.
    pub cells: Vec<CellCoord>,
    /// `true` when the dominant fractured neck/hinge material is timber/wood (`BodyKind::Prop`
    /// log).
    pub wood_prop: bool,
}

/// Returns up to `params.max_shears` structural [`ShearFailure`]s triggered by editing `changed`.
pub fn find_overstressed(
    world: &World,
    grid: &CoarseGrid,
    params: &StressSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> Vec<ShearFailure> {
    find_overstressed_with_stats(world, grid, params, anchors, changed).0
}

/// [`find_overstressed`] plus the deterministic cell-step work count for fuel accounting.
pub fn find_overstressed_with_stats(
    world: &World,
    grid: &CoarseGrid,
    params: &StressSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> (Vec<ShearFailure>, u64) {
    if changed.is_empty() || params.max_shears == 0 {
        return (Vec::new(), 0);
    }
    let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
    let mats = read(&world.materials);
    let reader = mats.has_liquid().then(|| ChunkReader::new(&map));
    let cells = Cells::new(world, grid);
    let rules = AnchorRules::new(world, &mats, &params.support, anchors);

    let mut ctx = StressCtx {
        map: &map,
        mats: &mats,
        reader,
        cells,
        rules,
        params,
        vert_grounded: CellMap::default(),
        steps: 0,
    };

    let mut out = Vec::new();
    let max_shears = usize::from(params.max_shears);

    // 1. Coarse 45-deg corbel-cone cantilever shear around non-vertically-grounded edits.
    ctx.find_cantilever_shears(changed, max_shears, &mut out);

    // 2. Partial-brick voxel-hinge felling/notching on edit-touched partial bricks.
    if out.len() < max_shears {
        ctx.find_voxel_hinge_shears(changed, max_shears, &mut out);
    }

    (out, ctx.steps)
}

/// Sweeps every 6-connected non-empty `< solid_min` fringe brick that is strictly closer to a
/// detached region than to any external supported load-bearing cell or anchor into that region's
/// `cells`, recomputing exact `counts` and `aabb` (ADR-0139).
pub(crate) fn sweep_fringe_into_regions(
    world: &World,
    grid: &CoarseGrid,
    params: &SupportSettings,
    anchors: &Anchors<'_>,
    regions: &mut [Region],
) -> u64 {
    if regions.is_empty() || params.solid_min <= 1 {
        return 0;
    }
    let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
    let mats = read(&world.materials);
    let mut reader = mats.has_liquid().then(|| ChunkReader::new(&map));
    let mut cells = Cells::new(world, grid);
    let rules = AnchorRules::new(world, &mats, params, anchors);

    let mut all_detached = CellSet::default();
    for r in regions.iter() {
        for &c in &r.cells {
            all_detached.insert(CellKey(c));
        }
    }
    let mut claimed = CellSet::default();
    let mut steps = 0u64;
    for r in regions.iter_mut() {
        let added = sweep_fringe_cells(
            &mut cells,
            &mats,
            &mut reader,
            &rules,
            params,
            &r.cells,
            &CellSet::default(),
            &all_detached,
            &claimed,
            &mut steps,
        );
        if !added.is_empty() {
            for &c in &added {
                claimed.insert(CellKey(c));
            }
            r.cells.extend(added);
            r.cells.sort_unstable();
            r.cells.dedup();
            let (counts, aabb) = measure(&map, &mats, &r.cells);
            r.counts = counts;
            r.aabb = aabb;
        }
    }
    steps
}

/// Maximum 6-connected brick hops walked outward/upward from newly cleared `changed` cells
/// when sweeping isolated `< solid_min` unsupported spire finials and needle tips (`Plan 0197`).
const MAX_FRINGE_SWEEP_HOPS: u32 = 16;

/// Bounded multi-hop (`<= MAX_FRINGE_SWEEP_HOPS`) BFS sweeping isolated `< solid_min` non-empty
/// unanchored fringe components (such as tapered 2–4-brick spire finials) adjacent to `changed`
/// that reach no load-bearing (`>= solid_min`) brick, anchor, or unknown chunk.
pub(crate) fn sweep_isolated_fringe_regions(
    world: &World,
    grid: &CoarseGrid,
    params: &SupportSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
    regions: &mut Vec<Region>,
) -> u64 {
    if changed.is_empty() || params.solid_min <= 1 {
        return 0;
    }
    let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
    let mats = read(&world.materials);
    let mut reader = mats.has_liquid().then(|| ChunkReader::new(&map));
    let mut cells = Cells::new(world, grid);
    let rules = AnchorRules::new(world, &mats, params, anchors);
    let cap = usize::try_from(params.max_region).unwrap_or(usize::MAX);

    let mut settled: CellMap<bool> = CellMap::default();
    for r in regions.iter() {
        for &c in &r.cells {
            settled.insert(CellKey(c), false);
        }
    }

    let region_cells: usize = regions.iter().map(|r| r.cells.len()).sum();
    let mut seeds: Vec<CellCoord> = Vec::with_capacity((changed.len() + region_cells) * 7);
    for &c in changed {
        seeds.push(c);
        seeds.extend(neighbors(c));
    }
    for r in regions.iter() {
        for &c in &r.cells {
            seeds.push(c);
            seeds.extend(neighbors(c));
        }
    }
    seeds.sort_unstable();
    seeds.dedup();

    let mut steps = 0u64;
    let mut flood: CellSet = CellSet::default();
    let mut order: Vec<CellCoord> = Vec::new();
    let mut queue: VecDeque<(CellCoord, u32)> = VecDeque::new();

    for start in seeds {
        if settled.contains_key(&CellKey(start)) {
            continue;
        }
        let Seen::Cell(sc) = cells.get(start, 1, &mats, &mut reader) else {
            continue;
        };
        if sc.solid == 0 || sc.solid >= params.solid_min || rules.holds(start, sc) {
            continue;
        }
        flood.clear();
        order.clear();
        queue.clear();
        flood.insert(CellKey(start));
        order.push(start);
        queue.push_back((start, 0));
        let mut supported = false;
        'bfs: while let Some((u, hop)) = queue.pop_front() {
            for n in neighbors(u) {
                let key = CellKey(n);
                if flood.contains(&key) {
                    continue;
                }
                if let Some(&sup) = settled.get(&key) {
                    if sup {
                        supported = true;
                        break 'bfs;
                    }
                    continue;
                }
                let Seen::Cell(nc) = cells.get(n, 1, &mats, &mut reader) else {
                    supported = true;
                    break 'bfs;
                };
                if nc.solid == 0 {
                    continue;
                }
                if nc.solid >= params.solid_min || rules.holds(n, nc) {
                    supported = true;
                    break 'bfs;
                }
                let next_hop = hop + 1;
                if next_hop > MAX_FRINGE_SWEEP_HOPS || order.len() >= cap {
                    supported = true;
                    break 'bfs;
                }
                flood.insert(key);
                order.push(n);
                queue.push_back((n, next_hop));
            }
        }
        steps = steps.saturating_add(order.len() as u64);
        for &c in &order {
            settled.insert(CellKey(c), supported);
        }
        if !supported {
            let mut region_cells = order.clone();
            region_cells.sort_unstable();
            let (counts, aabb) = measure(&map, &mats, &region_cells);
            if !counts.is_empty() {
                regions.push(Region {
                    cells: region_cells,
                    counts,
                    aabb,
                });
            }
        }
    }
    steps
}

/// Voronoi fringe-cell sweep around `core`: collects connected `1 <= solid < solid_min` cells
/// adjacent to `core` and returns those strictly closer (in 6-connected fringe hops) to `core`
/// than to any external supported load-bearing cell, anchor, unknown chunk, or `forbidden` cell.
///
/// By the triangle inequality on the unweighted fringe graph, every returned cell connects to
/// `core` through returned cells, and every unreturned fringe cell keeps an unbroken path to a
/// supported cell or anchor (`0` floating remnants left behind).
#[allow(
    clippy::too_many_arguments,
    reason = "shared helper borrows cell view, anchor rules, exclusion sets and step counter"
)]
pub(super) fn sweep_fringe_cells(
    cells: &mut Cells<'_>,
    mats: &MaterialTable,
    reader: &mut Option<ChunkReader<'_>>,
    rules: &AnchorRules<'_>,
    params: &SupportSettings,
    core: &[CellCoord],
    forbidden: &CellSet,
    other_detached: &CellSet,
    already_claimed: &CellSet,
    steps: &mut u64,
) -> Vec<CellCoord> {
    if core.is_empty() || params.solid_min <= 1 {
        return Vec::new();
    }
    let mut core_set = CellSet::default();
    for &c in core {
        core_set.insert(CellKey(c));
    }

    let cap = usize::try_from(params.max_region).unwrap_or(usize::MAX);
    let mut dist_core: CellMap<u32> = CellMap::default();
    let mut fringe_nodes: Vec<CellCoord> = Vec::new();
    let mut queue: VecDeque<CellCoord> = VecDeque::new();

    for &c in core {
        for n in neighbors(c) {
            let key = CellKey(n);
            if core_set.contains(&key)
                || forbidden.contains(&key)
                || other_detached.contains(&key)
                || already_claimed.contains(&key)
                || dist_core.contains_key(&key)
            {
                continue;
            }
            let Seen::Cell(nc) = cells.get(n, 1, mats, reader) else {
                continue;
            };
            if nc.solid == 0 || nc.solid >= params.solid_min || rules.holds(n, nc) {
                continue;
            }
            dist_core.insert(key, 1);
            fringe_nodes.push(n);
            queue.push_back(n);
        }
    }
    if fringe_nodes.is_empty() {
        return Vec::new();
    }

    let mut sup_seeds: Vec<CellCoord> = Vec::new();
    let mut sup_seed_set = CellSet::default();

    while let Some(u) = queue.pop_front() {
        *steps += 1;
        let du = dist_core[&CellKey(u)];
        for n in neighbors(u) {
            let key = CellKey(n);
            if core_set.contains(&key) || other_detached.contains(&key) {
                continue;
            }
            if forbidden.contains(&key) || already_claimed.contains(&key) {
                if sup_seed_set.insert(CellKey(u)) {
                    sup_seeds.push(u);
                }
                continue;
            }
            let Seen::Cell(nc) = cells.get(n, 1, mats, reader) else {
                if sup_seed_set.insert(CellKey(u)) {
                    sup_seeds.push(u);
                }
                continue;
            };
            if nc.solid == 0 {
                continue;
            }
            if nc.solid >= params.solid_min || rules.holds(n, nc) {
                if sup_seed_set.insert(CellKey(u)) {
                    sup_seeds.push(u);
                }
                continue;
            }
            if !dist_core.contains_key(&key) && fringe_nodes.len() < cap {
                dist_core.insert(key, du.saturating_add(1));
                fringe_nodes.push(n);
                queue.push_back(n);
            }
        }
    }

    if sup_seeds.is_empty() {
        fringe_nodes.sort_unstable();
        return fringe_nodes;
    }

    // Second BFS strictly over `fringe_nodes` from cells touching an external supported source.
    let mut dist_sup: CellMap<u32> = CellMap::default();
    let mut sq: VecDeque<CellCoord> = VecDeque::new();
    for u in sup_seeds {
        dist_sup.insert(CellKey(u), 1);
        sq.push_back(u);
    }
    while let Some(u) = sq.pop_front() {
        let ds = dist_sup[&CellKey(u)];
        for n in neighbors(u) {
            let key = CellKey(n);
            if dist_core.contains_key(&key) && !dist_sup.contains_key(&key) {
                dist_sup.insert(key, ds.saturating_add(1));
                sq.push_back(n);
            }
        }
    }

    let mut swept: Vec<CellCoord> = fringe_nodes
        .into_iter()
        .filter(|&u| {
            let dc = dist_core[&CellKey(u)];
            let ds = dist_sup.get(&CellKey(u)).copied().unwrap_or(u32::MAX);
            dc < ds
        })
        .collect();
    swept.sort_unstable();
    swept
}

/// Shared mutable state for one [`find_overstressed_with_stats`] query.
pub(super) struct StressCtx<'a> {
    pub(super) map: &'a ChunkMap,
    pub(super) mats: &'a MaterialTable,
    pub(super) reader: Option<ChunkReader<'a>>,
    pub(super) cells: Cells<'a>,
    pub(super) rules: AnchorRules<'a>,
    pub(super) params: &'a StressSettings,
    vert_grounded: CellMap<bool>,
    pub(super) steps: u64,
}

impl StressCtx<'_> {
    pub(super) fn cell(&mut self, c: CellCoord) -> Seen {
        self.cells.get(
            c,
            self.params.support.solid_min,
            self.mats,
            &mut self.reader,
        )
    }

    /// Whether `c` reaches a grounded anchor via a solid load-bearing vertical column straight
    /// down `(x, y, z - 1), ...`, memoized per visited cell.
    fn is_vertically_grounded(&mut self, start: CellCoord) -> bool {
        if let Some(&cached) = self.vert_grounded.get(&CellKey(start)) {
            return cached;
        }
        let solid_min = self.params.support.solid_min;
        let mut stack = Vec::new();
        let mut cur = start;
        let result = loop {
            if let Some(&cached) = self.vert_grounded.get(&CellKey(cur)) {
                break cached;
            }
            self.steps += 1;
            match self.cell(cur) {
                Seen::Unknown => break true,
                Seen::Cell(cell) => {
                    if cell.solid < solid_min {
                        break false;
                    }
                    if self.rules.holds(cur, cell) {
                        break true;
                    }
                    stack.push(cur);
                    if stack.len() >= MAX_VERTICAL_PROBE {
                        break true;
                    }
                    let Some(below_z) = cur.0[2].checked_sub(1) else {
                        break true;
                    };
                    cur = CellCoord([cur.0[0], cur.0[1], below_z]);
                }
            }
        };
        for c in stack {
            self.vert_grounded.insert(CellKey(c), result);
        }
        result
    }

    /// Part A: edit-seeded `45 deg`-corbel-cone cantilever shear over non-vertically-grounded
    /// coarse components.
    fn find_cantilever_shears(
        &mut self,
        changed: &[CellCoord],
        max_shears: usize,
        out: &mut Vec<ShearFailure>,
    ) {
        let solid_min = self.params.support.solid_min;
        let cap = usize::try_from(self.params.support.max_region).unwrap_or(usize::MAX);

        let mut candidates: Vec<CellCoord> = Vec::with_capacity(changed.len() * 7);
        for &c in changed {
            candidates.push(c);
            candidates.extend(neighbors(c));
        }
        candidates.sort_unstable();
        candidates.dedup();
        self.steps += candidates.len() as u64;

        let mut seen_comp = CellSet::default();
        for start in candidates {
            if out.len() >= max_shears {
                break;
            }
            if seen_comp.contains(&CellKey(start)) {
                continue;
            }
            let Seen::Cell(scell) = self.cell(start) else {
                continue;
            };
            if scell.solid < solid_min || self.is_vertically_grounded(start) {
                continue;
            }

            // Collect connected non-vertically-grounded component `comp` and its grounded
            // boundary `grounded`.
            let mut comp_set = CellSet::default();
            let mut comp: Vec<(CellCoord, CoarseCell)> = Vec::new();
            let mut grounded = CellSet::default();
            let mut queue: VecDeque<(CellCoord, CoarseCell)> = VecDeque::new();
            let mut over_cap = false;

            comp_set.insert(CellKey(start));
            comp.push((start, scell));
            queue.push_back((start, scell));

            'bfs: while let Some((u, _)) = queue.pop_front() {
                for n in neighbors(u) {
                    let key = CellKey(n);
                    if comp_set.contains(&key) || grounded.contains(&key) {
                        continue;
                    }
                    let Seen::Cell(nc) = self.cell(n) else {
                        grounded.insert(key);
                        continue;
                    };
                    if nc.solid < solid_min {
                        continue;
                    }
                    if self.is_vertically_grounded(n) {
                        grounded.insert(key);
                        continue;
                    }
                    comp_set.insert(key);
                    comp.push((n, nc));
                    if comp.len() > cap {
                        over_cap = true;
                        break 'bfs;
                    }
                    queue.push_back((n, nc));
                }
            }
            self.steps += comp.len() as u64;
            for &(c, _) in &comp {
                seen_comp.insert(CellKey(c));
            }
            if over_cap || grounded.is_empty() {
                continue;
            }

            self.evaluate_cantilever_component(&comp, &comp_set, &grounded, max_shears, out);
        }
    }

    /// Computes integer `45 deg` corbel-cone lever arms (`0` inside compressive cone) and
    /// grounded-boundary abutment cells for `comp`.
    fn compute_corbel_levers(
        &mut self,
        comp: &[(CellCoord, CoarseCell)],
        comp_set: &CellSet,
        grounded: &CellSet,
    ) -> (CellMap<u32>, Vec<CellCoord>, CellSet) {
        let mut lever: CellMap<u32> = CellMap::default();
        let mut dq: VecDeque<CellCoord> = VecDeque::new();
        let mut abut_cells: Vec<CellCoord> = Vec::new();
        let mut abut_set = CellSet::default();

        for &(u, _) in comp {
            let touches_g_6 = neighbors(u).any(|n| grounded.contains(&CellKey(n)));
            if touches_g_6 && abut_set.insert(CellKey(u)) {
                abut_cells.push(u);
            }
            let mut in_corbel_cone = false;
            if let Some(bz) = u.0[2].checked_sub(1) {
                'cone: for dy in -1..=1i32 {
                    let Some(by) = u.0[1].checked_add(dy) else {
                        continue;
                    };
                    for dx in -1..=1i32 {
                        let Some(bx) = u.0[0].checked_add(dx) else {
                            continue;
                        };
                        let below = CellCoord([bx, by, bz]);
                        if grounded.contains(&CellKey(below)) || self.is_vertically_grounded(below)
                        {
                            in_corbel_cone = true;
                            break 'cone;
                        }
                    }
                }
            }
            if in_corbel_cone {
                lever.insert(CellKey(u), 0);
                dq.push_front(u);
            } else if touches_g_6 {
                lever.insert(CellKey(u), 1);
                dq.push_back(u);
            }
        }

        while let Some(u) = dq.pop_front() {
            let lu = lever[&CellKey(u)];
            if lu == 0
                && let Some(uz) = u.0[2].checked_add(1)
            {
                for dy in -1..=1i32 {
                    let Some(uy) = u.0[1].checked_add(dy) else {
                        continue;
                    };
                    for dx in -1..=1i32 {
                        let Some(ux) = u.0[0].checked_add(dx) else {
                            continue;
                        };
                        let q = CellCoord([ux, uy, uz]);
                        let qk = CellKey(q);
                        if comp_set.contains(&qk) && lever.get(&qk).copied().unwrap_or(u32::MAX) > 0
                        {
                            lever.insert(qk, 0);
                            dq.push_front(q);
                        }
                    }
                }
            }
            for q in neighbors(u) {
                let qk = CellKey(q);
                if !comp_set.contains(&qk) {
                    continue;
                }
                let step = if lu == 0 {
                    // Upward stays compressive (0); horizontal or hanging downward enters tension.
                    u32::from(q.0[2] <= u.0[2])
                } else {
                    // Already cantilevered: vertical columns keep lever arm; horizontal extends it.
                    u32::from(q.0[2] == u.0[2])
                };
                let next_l = lu.saturating_add(step);
                if next_l < lever.get(&qk).copied().unwrap_or(u32::MAX) {
                    lever.insert(qk, next_l);
                    if step == 0 {
                        dq.push_front(q);
                    } else {
                        dq.push_back(q);
                    }
                }
            }
        }
        (lever, abut_cells, abut_set)
    }

    /// Runs the `45 deg` corbel-cone lever-arm pass on `comp` and emits [`ShearFailure`]s for
    /// overloaded abutment or cantilevered-wing necks.
    fn evaluate_cantilever_component(
        &mut self,
        comp: &[(CellCoord, CoarseCell)],
        comp_set: &CellSet,
        grounded: &CellSet,
        max_shears: usize,
        out: &mut Vec<ShearFailure>,
    ) {
        let mut cell_data: CellMap<CoarseCell> = CellMap::default();
        for &(c, cc) in comp {
            cell_data.insert(CellKey(c), cc);
        }

        let (lever, abut_cells, abut_set) = self.compute_corbel_levers(comp, comp_set, grounded);

        // Fast exit: every cell lies inside a 45 deg compressive corbel cone (`lever == 0`).
        if !comp
            .iter()
            .any(|&(c, _)| lever.get(&CellKey(c)).copied().unwrap_or(0) > 0)
        {
            return;
        }

        // Group grounded-boundary abutment cells into 6-connected abutment patches.
        let abut_patches = connected_cell_patches(&abut_cells, &abut_set);
        if abut_patches.len() == 1 {
            let neck = &abut_patches[0];
            let neck_has_zero = neck
                .iter()
                .any(|&c| lever.get(&CellKey(c)).copied().unwrap_or(0) == 0);
            let mut cant_w: u128 = 0;
            let mut cant_m: u128 = 0;
            for &(c, cc) in comp {
                let lv = lever.get(&CellKey(c)).copied().unwrap_or(0);
                if lv > 0 {
                    let w = self.cell_weight(cc);
                    let arm = u128::from(lv) + u128::from(neck_has_zero);
                    cant_w = cant_w.saturating_add(w);
                    cant_m = cant_m.saturating_add(w.saturating_mul(arm));
                }
            }
            if self.neck_overloaded(neck, &cell_data, cant_w, cant_m) {
                let core: Vec<CellCoord> = comp.iter().map(|&(c, _)| c).collect();
                let failure = self.build_cantilever_failure(neck, &core, grounded, &cell_data);
                out.push(failure);
            }
            return;
        }

        // Multi-abutment component (e.g. two-pier arch/bridge with a cantilevered side wing):
        // inspect each connected `lever > 0` sub-component whose `lever == 1` frontier forms one
        // single neck against `Core0 = G U { u in C : lever == 0 }`.
        let mut core0 = CellSet::default();
        for &(c, _) in comp {
            if lever.get(&CellKey(c)).copied().unwrap_or(0) == 0 {
                core0.insert(CellKey(c));
            }
        }
        let cant_cells: Vec<CellCoord> = comp
            .iter()
            .filter_map(|&(c, _)| (lever.get(&CellKey(c)).copied().unwrap_or(0) > 0).then_some(c))
            .collect();
        let mut cant_set = CellSet::default();
        for &c in &cant_cells {
            cant_set.insert(CellKey(c));
        }
        for wing in connected_cell_patches(&cant_cells, &cant_set) {
            if out.len() >= max_shears {
                break;
            }
            let mut neck = Vec::new();
            let mut neck_set = CellSet::default();
            for &u in &wing {
                let touches_core0 = neighbors(u)
                    .any(|n| grounded.contains(&CellKey(n)) || core0.contains(&CellKey(n)));
                if touches_core0 && neck_set.insert(CellKey(u)) {
                    neck.push(u);
                }
            }
            // Only single-neck wings (not two-pier spans) can shear off cleanly at one seam.
            if connected_cell_patches(&neck, &neck_set).len() != 1 {
                continue;
            }
            let mut cant_w: u128 = 0;
            let mut cant_m: u128 = 0;
            for &c in &wing {
                let cc = cell_data[&CellKey(c)];
                let lv = lever.get(&CellKey(c)).copied().unwrap_or(1).max(1);
                let w = self.cell_weight(cc);
                cant_w = cant_w.saturating_add(w);
                cant_m = cant_m.saturating_add(w.saturating_mul(u128::from(lv)));
            }
            if self.neck_overloaded(&neck, &cell_data, cant_w, cant_m) {
                let mut ref_support = CellSet::default();
                for &u in &neck {
                    for n in neighbors(u) {
                        if grounded.contains(&CellKey(n)) || core0.contains(&CellKey(n)) {
                            ref_support.insert(CellKey(n));
                        }
                    }
                }
                let failure = self.build_cantilever_failure(&neck, &wing, &ref_support, &cell_data);
                out.push(failure);
            }
        }
    }

    pub(super) fn cell_weight(&self, cc: CoarseCell) -> u128 {
        let d = self
            .mats
            .get(cc.dominant)
            .map_or(1000u16, |m| m.density)
            .max(1);
        u128::from(cc.solid) * u128::from(d)
    }

    fn cell_strength(&self, cc: CoarseCell) -> u128 {
        let s = self
            .mats
            .get(cc.dominant)
            .map_or(1000u16, |m| m.strength)
            .max(1);
        u128::from(cc.solid) * u128::from(s)
    }

    fn neck_overloaded(
        &self,
        neck: &[CellCoord],
        cell_data: &CellMap<CoarseCell>,
        cant_w: u128,
        cant_m: u128,
    ) -> bool {
        if neck.is_empty() || cant_w == 0 {
            return false;
        }
        let mut neck_strength: u128 = 0;
        let mut z_min = i32::MAX;
        let mut z_max = i32::MIN;
        for &c in neck {
            let cc = cell_data[&CellKey(c)];
            neck_strength = neck_strength.saturating_add(self.cell_strength(cc));
            z_min = z_min.min(c.0[2]);
            z_max = z_max.max(c.0[2]);
        }
        let depth = u128::from((z_max - z_min + 1).max(1) as u32);
        let shear_fail = cant_w.saturating_mul(u128::from(self.params.shear_scale))
            > neck_strength.saturating_mul(STRESS_DENOM);
        let bend_fail = cant_m.saturating_mul(u128::from(self.params.bend_scale))
            > neck_strength
                .saturating_mul(depth)
                .saturating_mul(STRESS_DENOM);
        shear_fail || bend_fail
    }

    fn build_cantilever_failure(
        &mut self,
        neck: &[CellCoord],
        core: &[CellCoord],
        ref_support: &CellSet,
        cell_data: &CellMap<CoarseCell>,
    ) -> ShearFailure {
        // Pick the cardinal direction with the most contacts from `neck` to `ref_support`.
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
        let best_dir = (0..6).max_by_key(|&d| (dir_counts[d], 6 - d)).unwrap_or(0);
        let axis = best_dir / 2;
        let positive = best_dir % 2 == 1;

        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for &u in neck {
            let bmin = u.min_voxel().0;
            for k in 0..3 {
                lo[k] = lo[k].min(bmin[k]);
                hi[k] = hi[k].max(bmin[k] + BRICK_EDGE);
            }
        }
        // Collapse the cut axis to a 2-voxel-thick slab flush with the support-facing edge of `neck`
        // (preserving full span if `neck` itself steps across multiple cells along `axis`).
        if hi[axis] - lo[axis] <= BRICK_EDGE {
            if positive {
                lo[axis] = hi[axis] - 2;
            } else {
                hi[axis] = lo[axis] + 2;
            }
        }
        let seed = seam_seed(lo, hi);
        let seam = EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        )
        .with_ragged(seed);

        let wood_prop = self.is_wood_neck(neck, cell_data);

        let mut cells = core.to_vec();
        let added = sweep_fringe_cells(
            &mut self.cells,
            self.mats,
            &mut self.reader,
            &self.rules,
            &self.params.support,
            &cells,
            ref_support,
            &CellSet::default(),
            &CellSet::default(),
            &mut self.steps,
        );
        cells.extend(added);
        cells.sort_unstable();
        cells.dedup();
        ShearFailure {
            seam,
            cells,
            wood_prop,
        }
    }

    fn is_wood_neck(&self, neck: &[CellCoord], cell_data: &CellMap<CoarseCell>) -> bool {
        let mut wood_vox: u64 = 0;
        let mut total_vox: u64 = 0;
        for &c in neck {
            if let Some(&cc) = cell_data.get(&CellKey(c)) {
                total_vox += u64::from(cc.solid);
                if self
                    .mats
                    .get(cc.dominant)
                    .is_some_and(|m| is_wood_name(&m.name))
                {
                    wood_vox += u64::from(cc.solid);
                }
            }
        }
        total_vox > 0 && wood_vox * 2 >= total_vox
    }
}

/// Groups `cells` into 6-connected patches, deterministically ordered by minimum cell.
fn connected_cell_patches(cells: &[CellCoord], set: &CellSet) -> Vec<Vec<CellCoord>> {
    let mut sorted = cells.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut seen = CellSet::default();
    let mut out = Vec::new();
    let mut q = VecDeque::new();
    for start in sorted {
        if !seen.insert(CellKey(start)) {
            continue;
        }
        let mut patch = vec![start];
        q.push_back(start);
        while let Some(u) = q.pop_front() {
            for n in neighbors(u) {
                let k = CellKey(n);
                if set.contains(&k) && seen.insert(k) {
                    patch.push(n);
                    q.push_back(n);
                }
            }
        }
        patch.sort_unstable();
        out.push(patch);
    }
    out
}

/// Deterministic non-zero ragged-seam seed derived from integer voxel bounds.
pub(super) fn seam_seed(lo: [i32; 3], hi: [i32; 3]) -> u32 {
    let mut h = mix64(0x5E4A_0197_0000_0001);
    for v in lo.into_iter().chain(hi) {
        h = mix64(h ^ u64::from(v as u32));
    }
    (h as u32).max(1)
}

/// Whether `name` identifies a timber/wood material row (ASCII case-insensitive substring check).
pub(super) fn is_wood_name(name: &str) -> bool {
    const NEEDLES: [&[u8]; 9] = [
        b"wood", b"bark", b"timber", b"oak", b"pine", b"birch", b"spruce", b"log", b"plank",
    ];
    let bytes = name.as_bytes();
    NEEDLES.iter().any(|needle| {
        bytes.len() >= needle.len()
            && bytes
                .windows(needle.len())
                .any(|w| w.eq_ignore_ascii_case(needle))
    })
}
