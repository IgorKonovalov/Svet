//! Edit-triggered constitutive tributary load-path routing, opposing-arch thrust balance,
//! cantilever shear, partial-brick voxel-hinge failure and `< solid_min` fringe-brick sweeping
//! (ADR-0139, ADR-0144).

use std::collections::VecDeque;

mod arch;
mod failures;
mod hinge;
mod lip;
mod load_graph;

pub(super) use self::failures::connected_cell_patches_26;
use self::failures::emit_load_graph_failures;

pub use load_graph::{LoadCell, LoadGraph, compute_load_graph};

use crate::coarse::{CellCoord, CoarseCell, CoarseGrid};
use crate::coords::BRICK_EDGE;
use crate::edit::{EditOp, Mode};
use crate::fixed::{FIXED_ONE, Fixed3};
use crate::hash::mix64;
use crate::material::{Material, MaterialTable};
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
pub(super) const DIRS_6: [[i32; 3]; 6] = [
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

    let mut ctx = StressCtx::new(&map, &mats, reader, cells, rules, params);

    let mut out = Vec::new();
    let max_shears = usize::from(params.max_shears);

    // 1. Partial-brick voxel-hinge felling/notching and unbraced blast-edge slivers first so
    // carved trunk/pier notches snap at the exact notch layer `z_h` while sparing rooted stumps.
    ctx.find_voxel_hinge_shears(changed, max_shears, &mut out);

    // 2. Localized directed tributary load-path DAG: pier crush, arch keystone-neck thrust
    // crush, flat-span cavern cave-in, and tensile cantilever shear (ADR-0144).
    if out.len() < max_shears {
        let analysis = load_graph::analyze_load_graph(&mut ctx, changed);
        emit_load_graph_failures(&mut ctx, &analysis, changed, max_shears, &mut out);
    }

    // 3. Sub-`solid_min` hanging brittle masonry breach lips (Plan 0205 Phase 5).
    if out.len() < max_shears {
        let mut claimed = CellSet::default();
        for f in &out {
            for &c in &f.cells {
                claimed.insert(CellKey(c));
            }
        }
        lip::find_hanging_fringe_lips(&mut ctx, changed, max_shears, &mut claimed, &mut out);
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

    let changed = crate::support::unique_cells(changed);
    let region_cells: usize = regions.iter().map(|r| r.cells.len()).sum();
    let mut seeds: Vec<CellCoord> =
        Vec::with_capacity(changed.len().saturating_add(region_cells).saturating_mul(7));
    for &c in changed.as_ref() {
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

/// Shared mutable state for one [`find_overstressed_with_stats`] or [`compute_load_graph`] query.
pub(super) struct StressCtx<'a> {
    pub(super) map: &'a ChunkMap,
    pub(super) mats: &'a MaterialTable,
    pub(super) reader: Option<ChunkReader<'a>>,
    pub(super) cells: Cells<'a>,
    pub(super) rules: AnchorRules<'a>,
    pub(super) params: &'a StressSettings,
    vert_grounded: CellMap<bool>,
    pub(super) massif_cache: CellMap<bool>,
    pub(super) steps: u64,
}

impl<'a> StressCtx<'a> {
    pub(super) fn new(
        map: &'a ChunkMap,
        mats: &'a MaterialTable,
        reader: Option<ChunkReader<'a>>,
        cells: Cells<'a>,
        rules: AnchorRules<'a>,
        params: &'a StressSettings,
    ) -> Self {
        Self {
            map,
            mats,
            reader,
            cells,
            rules,
            params,
            vert_grounded: CellMap::default(),
            massif_cache: CellMap::default(),
            steps: 0,
        }
    }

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
    pub(super) fn is_vertically_grounded(&mut self, start: CellCoord) -> bool {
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

    pub(super) fn cell_weight(&self, cc: CoarseCell) -> u128 {
        let d = self
            .mats
            .get(cc.dominant)
            .map_or(1000u16, |m| m.density)
            .max(1);
        u128::from(cc.solid) * u128::from(d)
    }

    /// Order-independent check whether `start` belongs to a broad vertically-grounded massif/slab
    /// (`>= 16` vertically-grounded XY cells with at least one 4-neighbor interior cell),
    /// terminating the local load graph cleanly without false cliff-mountain collapses.
    pub(super) fn is_massif_anchor(&mut self, start: CellCoord) -> bool {
        const MASSIF_SLAB_MIN: usize = 16;
        const MASSIF_PROBE_CAP: usize = 32;
        if let Some(&cached) = self.massif_cache.get(&CellKey(start)) {
            return cached;
        }
        if !self.is_vertically_grounded(start) {
            self.massif_cache.insert(CellKey(start), false);
            return false;
        }
        let z = start.0[2];
        let mut visited = CellSet::default();
        let mut order = Vec::with_capacity(MASSIF_PROBE_CAP);
        let mut q = VecDeque::new();
        visited.insert(CellKey(start));
        order.push(start);
        q.push_back(start);
        let (mut has_interior, mut truncated) = (false, false);

        while let Some(u) = q.pop_front() {
            let mut grounded_nbs = 0u8;
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (Some(nx), Some(ny)) = (u.0[0].checked_add(dx), u.0[1].checked_add(dy)) else {
                    continue;
                };
                let nb = CellCoord([nx, ny, z]);
                if self.is_vertically_grounded(nb) {
                    grounded_nbs += 1;
                    if !visited.contains(&CellKey(nb)) {
                        if order.len() >= MASSIF_PROBE_CAP {
                            truncated = true;
                        } else {
                            visited.insert(CellKey(nb));
                            order.push(nb);
                            q.push_back(nb);
                        }
                    }
                }
            }
            if grounded_nbs == 4 {
                has_interior = true;
            }
            if has_interior && order.len() >= MASSIF_SLAB_MIN {
                break;
            }
        }
        let is_massif = has_interior && order.len() >= MASSIF_SLAB_MIN;
        if !truncated && !is_massif {
            for c in order {
                self.massif_cache.insert(CellKey(c), false);
            }
        } else {
            self.massif_cache.insert(CellKey(start), is_massif);
        }
        is_massif
    }
}

/// Groups `cells` into 6-connected patches, deterministically ordered by minimum cell.
pub(super) fn connected_cell_patches(cells: &[CellCoord], set: &CellSet) -> Vec<Vec<CellCoord>> {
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

/// Whether `m` behaves as fibrous/ductile timber (`tensile_strength >= compressive_strength`,
/// detaching as a coherent `BodyKind::Prop`; ADR-0144).
#[inline]
pub(super) fn is_ductile_material(m: &Material) -> bool {
    m.tensile_strength > 0 && m.tensile_strength >= m.compressive_strength
}
