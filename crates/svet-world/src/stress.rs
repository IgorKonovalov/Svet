//! Edit-triggered constitutive tributary load-path routing, opposing-arch thrust balance,
//! cantilever shear, partial-brick voxel-hinge failure and `< solid_min` fringe-brick sweeping
//! (ADR-0139, ADR-0144).

use std::collections::VecDeque;

mod arch;
mod hinge;
mod lip;
mod load_graph;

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

/// Emits up to `max_shears` constitutive [`ShearFailure`]s (pier crush, arch keystone-neck crush,
/// flat-span cavern cave-in, and tensile cantilever shear) from one solved `LoadAnalysis`.
fn emit_load_graph_failures(
    ctx: &mut StressCtx<'_>,
    analysis: &load_graph::LoadAnalysis,
    changed: &[CellCoord],
    max_shears: usize,
    out: &mut Vec<ShearFailure>,
) {
    if analysis.graph.cells.is_empty() || out.len() >= max_shears {
        return;
    }
    let mut claimed = CellSet::default();
    for f in out.iter() {
        for &c in &f.cells {
            claimed.insert(CellKey(c));
        }
    }
    emit_pier_crush_failures(ctx, analysis, max_shears, &mut claimed, out);
    if out.len() < max_shears {
        emit_band_failures(
            ctx,
            analysis,
            &analysis.thrust_util,
            &analysis.thrust_axis,
            false,
            max_shears,
            &mut claimed,
            out,
        );
    }
    if out.len() < max_shears {
        emit_band_failures(
            ctx,
            analysis,
            &analysis.flat_util,
            &analysis.flat_axis,
            true,
            max_shears,
            &mut claimed,
            out,
        );
    }
    if out.len() < max_shears {
        let mut changed_near = CellSet::default();
        for &c in changed {
            changed_near.insert(CellKey(c));
            for nb in neighbors(c) {
                changed_near.insert(CellKey(nb));
            }
        }
        emit_cantilever_failures(ctx, analysis, &changed_near, max_shears, &mut claimed, out);
    }
}

fn emit_pier_crush_failures(
    ctx: &mut StressCtx<'_>,
    analysis: &load_graph::LoadAnalysis,
    max_shears: usize,
    claimed: &mut CellSet,
    out: &mut Vec<ShearFailure>,
) {
    let mut over_cells = Vec::new();
    let mut over_set = CellSet::default();
    for (i, lc) in analysis.graph.cells.iter().enumerate() {
        if analysis.pier_util[i] >= 1000 && !claimed.contains(&CellKey(lc.cell)) {
            over_cells.push(lc.cell);
            over_set.insert(CellKey(lc.cell));
        }
    }
    for patch in connected_cell_patches(&over_cells, &over_set) {
        if out.len() >= max_shears {
            break;
        }
        let z_min = patch.iter().map(|c| c.0[2]).min().unwrap_or(0);
        let neck: Vec<CellCoord> = patch.into_iter().filter(|c| c.0[2] == z_min).collect();
        let mut neck_set = CellSet::default();
        for &c in &neck {
            neck_set.insert(CellKey(c));
        }

        let mut still_anchored = CellSet::default();
        let mut q = VecDeque::new();
        for lc in &analysis.graph.cells {
            let ck = CellKey(lc.cell);
            if !neck_set.contains(&ck)
                && neighbors(lc.cell).any(|nb| analysis.anchors.contains(&CellKey(nb)))
                && still_anchored.insert(ck)
            {
                q.push_back(lc.cell);
            }
        }
        while let Some(u) = q.pop_front() {
            for nb in neighbors(u) {
                let nk = CellKey(nb);
                if analysis.cell_index.contains_key(&nk)
                    && !neck_set.contains(&nk)
                    && still_anchored.insert(nk)
                {
                    q.push_back(nb);
                }
            }
        }

        let mut core: Vec<CellCoord> = analysis
            .graph
            .cells
            .iter()
            .filter_map(|lc| {
                let ck = CellKey(lc.cell);
                (!still_anchored.contains(&ck) && !claimed.contains(&ck)).then_some(lc.cell)
            })
            .collect();
        if core.is_empty() {
            core = neck.clone();
        }
        let (lo, hi) = cell_bounds_voxels(&neck);
        let seam_hi = [hi[0], hi[1], (lo[2] + 2).min(hi[2])];
        let seam = EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(seam_hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        )
        .with_ragged(seam_seed(lo, seam_hi));
        let wood_prop = is_ductile_patch(ctx.mats, &neck, analysis);
        let mut forbidden = analysis.anchors.clone();
        for lc in &analysis.graph.cells {
            if still_anchored.contains(&CellKey(lc.cell)) {
                forbidden.insert(CellKey(lc.cell));
            }
        }
        let swept = sweep_fringe_cells(
            &mut ctx.cells,
            ctx.mats,
            &mut ctx.reader,
            &ctx.rules,
            &ctx.params.support,
            &core,
            &forbidden,
            claimed,
            claimed,
            &mut ctx.steps,
        );
        core.extend(swept);
        core.sort_unstable();
        core.dedup();
        for &c in &core {
            claimed.insert(CellKey(c));
        }
        out.push(ShearFailure {
            seam,
            cells: core,
            wood_prop,
        });
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "shared band-failure emitter handles both arch-thrust and flat-span overloads"
)]
fn emit_band_failures(
    ctx: &mut StressCtx<'_>,
    analysis: &load_graph::LoadAnalysis,
    utils: &[u16],
    axes: &[u8],
    sweep_fringe: bool,
    max_shears: usize,
    claimed: &mut CellSet,
    out: &mut Vec<ShearFailure>,
) {
    let mut over_cells = Vec::new();
    let mut over_set = CellSet::default();
    for (i, lc) in analysis.graph.cells.iter().enumerate() {
        if utils[i] >= 1000 && !claimed.contains(&CellKey(lc.cell)) {
            over_cells.push(lc.cell);
            over_set.insert(CellKey(lc.cell));
        }
    }
    for mut patch in connected_cell_patches(&over_cells, &over_set) {
        if out.len() >= max_shears {
            break;
        }
        let ax = usize::from(axes[analysis.cell_index[&CellKey(patch[0])]]).min(1);
        let (mut lo, mut hi) = cell_bounds_voxels(&patch);
        let mid = (lo[ax] + hi[ax]) / 2;
        if hi[ax] - lo[ax] > 2 {
            lo[ax] = mid - 1;
            hi[ax] = mid + 1;
        }
        let seam = EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        )
        .with_ragged(seam_seed(lo, hi));
        let wood_prop = is_ductile_patch(ctx.mats, &patch, analysis);
        if sweep_fringe {
            let mut forbidden = analysis.anchors.clone();
            for (i, lc) in analysis.graph.cells.iter().enumerate() {
                if analysis.vert_dist[i] < u32::MAX {
                    forbidden.insert(CellKey(lc.cell));
                }
            }
            let swept = sweep_fringe_cells(
                &mut ctx.cells,
                ctx.mats,
                &mut ctx.reader,
                &ctx.rules,
                &ctx.params.support,
                &patch,
                &forbidden,
                claimed,
                claimed,
                &mut ctx.steps,
            );
            patch.extend(swept);
            patch.sort_unstable();
            patch.dedup();
        }
        for &c in &patch {
            claimed.insert(CellKey(c));
        }
        out.push(ShearFailure {
            seam,
            cells: patch,
            wood_prop,
        });
    }
}

fn emit_cantilever_failures(
    ctx: &mut StressCtx<'_>,
    analysis: &load_graph::LoadAnalysis,
    changed_near: &CellSet,
    max_shears: usize,
    claimed: &mut CellSet,
    out: &mut Vec<ShearFailure>,
) {
    let mut non_vert_cells = Vec::new();
    let mut non_vert_set = CellSet::default();
    let mut grounded_core = analysis.anchors.clone();
    for (i, lc) in analysis.graph.cells.iter().enumerate() {
        let ck = CellKey(lc.cell);
        if claimed.contains(&ck) {
            continue;
        }
        if analysis.vert_dist[i] == u32::MAX {
            non_vert_cells.push(lc.cell);
            non_vert_set.insert(ck);
        } else {
            grounded_core.insert(ck);
        }
    }

    let mut reader = ChunkReader::new(ctx.map);
    for comp in analysis.connected_cell_patches(&non_vert_cells, &non_vert_set) {
        if out.len() >= max_shears {
            break;
        }
        if !comp
            .iter()
            .any(|&c| analysis.graph.cells[analysis.cell_index[&CellKey(c)]].lever > 0)
        {
            continue;
        }
        let mut abut = Vec::new();
        let mut abut_set = CellSet::default();
        for &u in &comp {
            if neighbors(u).any(|nb| {
                grounded_core.contains(&CellKey(nb))
                    && analysis.can_step_to_neighbor(&mut reader, ctx.mats, u, nb)
            }) && abut_set.insert(CellKey(u))
            {
                abut.push(u);
            }
        }
        let abut_patches = connected_cell_patches_26(&abut, &abut_set);
        if abut_patches.len() == 1 {
            let neck = &abut_patches[0];
            let neck_has_zero = neck
                .iter()
                .any(|&c| analysis.graph.cells[analysis.cell_index[&CellKey(c)]].lever == 0);
            let (mut cant_w, mut cant_m) = (0u128, 0u128);
            for &c in &comp {
                let lc = &analysis.graph.cells[analysis.cell_index[&CellKey(c)]];
                if lc.lever > 0 {
                    let w = u128::from(lc.self_weight);
                    cant_w = cant_w.saturating_add(w);
                    cant_m = cant_m.saturating_add(
                        w.saturating_mul(u128::from(lc.lever) + u128::from(neck_has_zero)),
                    );
                }
            }
            if load_graph::cantilever_neck_util(
                ctx,
                neck,
                &analysis.cell_data,
                &analysis.cell_index,
                cant_w,
                cant_m,
            ) >= 1000
                || lip::is_thin_or_pendant_breach_lip(
                    ctx,
                    neck,
                    &comp,
                    &grounded_core,
                    analysis,
                    changed_near,
                )
            {
                let failure =
                    build_seam_failure(ctx, neck, &comp, &grounded_core, analysis, claimed);
                for &c in &failure.cells {
                    claimed.insert(CellKey(c));
                }
                out.push(failure);
                continue;
            }
        }

        let mut core0 = CellSet::default();
        let mut cant_cells = Vec::new();
        let mut cant_set = CellSet::default();
        for &c in &comp {
            if analysis.graph.cells[analysis.cell_index[&CellKey(c)]].lever > 0 {
                cant_cells.push(c);
                cant_set.insert(CellKey(c));
            } else {
                core0.insert(CellKey(c));
            }
        }
        for wing in analysis.connected_cell_patches(&cant_cells, &cant_set) {
            if out.len() >= max_shears {
                break;
            }
            let mut neck = Vec::new();
            let mut neck_set = CellSet::default();
            for &u in &wing {
                if neighbors(u).any(|nb| {
                    (grounded_core.contains(&CellKey(nb)) || core0.contains(&CellKey(nb)))
                        && analysis.can_step_to_neighbor(&mut reader, ctx.mats, u, nb)
                }) && neck_set.insert(CellKey(u))
                {
                    neck.push(u);
                }
            }
            if connected_cell_patches_26(&neck, &neck_set).len() != 1 {
                continue;
            }
            let (mut cant_w, mut cant_m) = (0u128, 0u128);
            for &c in &wing {
                let lc = &analysis.graph.cells[analysis.cell_index[&CellKey(c)]];
                let w = u128::from(lc.self_weight);
                cant_w = cant_w.saturating_add(w);
                cant_m = cant_m.saturating_add(w.saturating_mul(u128::from(lc.lever.max(1))));
            }
            let mut ref_support = CellSet::default();
            for &u in &neck {
                for nb in neighbors(u) {
                    if grounded_core.contains(&CellKey(nb)) || core0.contains(&CellKey(nb)) {
                        ref_support.insert(CellKey(nb));
                    }
                }
            }
            if load_graph::cantilever_neck_util(
                ctx,
                &neck,
                &analysis.cell_data,
                &analysis.cell_index,
                cant_w,
                cant_m,
            ) < 1000
                && !lip::is_thin_or_pendant_breach_lip(
                    ctx,
                    &neck,
                    &wing,
                    &ref_support,
                    analysis,
                    changed_near,
                )
            {
                continue;
            }
            let failure = build_seam_failure(ctx, &neck, &wing, &ref_support, analysis, claimed);
            for &c in &failure.cells {
                claimed.insert(CellKey(c));
            }
            out.push(failure);
        }
    }
}

fn build_seam_failure(
    ctx: &mut StressCtx<'_>,
    neck: &[CellCoord],
    core: &[CellCoord],
    ref_support: &CellSet,
    analysis: &load_graph::LoadAnalysis,
    claimed: &CellSet,
) -> ShearFailure {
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
    let (mut lo, mut hi) = cell_bounds_voxels(neck);
    if hi[axis] - lo[axis] <= BRICK_EDGE {
        if positive {
            lo[axis] = hi[axis] - 2;
        } else {
            hi[axis] = lo[axis] + 2;
        }
    }
    let seam = EditOp::box_(
        Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
        Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
        Mode::Carve,
    )
    .with_ragged(seam_seed(lo, hi));
    let wood_prop = is_ductile_patch(ctx.mats, neck, analysis);
    let mut cells = core.to_vec();
    let added = sweep_fringe_cells(
        &mut ctx.cells,
        ctx.mats,
        &mut ctx.reader,
        &ctx.rules,
        &ctx.params.support,
        &cells,
        ref_support,
        claimed,
        claimed,
        &mut ctx.steps,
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

fn cell_bounds_voxels(cells: &[CellCoord]) -> ([i32; 3], [i32; 3]) {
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

fn is_ductile_patch(
    mats: &MaterialTable,
    patch: &[CellCoord],
    analysis: &load_graph::LoadAnalysis,
) -> bool {
    let (mut ductile_vox, mut total_vox) = (0u64, 0u64);
    for &c in patch {
        if let Some(&i) = analysis.cell_index.get(&CellKey(c)) {
            let cc = analysis.cell_data[i];
            total_vox += u64::from(cc.solid);
            if mats.get(cc.dominant).is_some_and(is_ductile_material) {
                ductile_vox += u64::from(cc.solid);
            }
        }
    }
    total_vox > 0 && ductile_vox * 2 >= total_vox
}

/// Groups `cells` into 26-connected patches (`|dx|, |dy|, |dz| <= 1`) so diagonal `45 deg`
/// corbel fracture staircases count as one continuous fracture neck.
pub(super) fn connected_cell_patches_26(cells: &[CellCoord], set: &CellSet) -> Vec<Vec<CellCoord>> {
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
            for dz in -1..=1i32 {
                let Some(nz) = u.0[2].checked_add(dz) else {
                    continue;
                };
                for dy in -1..=1i32 {
                    let Some(ny) = u.0[1].checked_add(dy) else {
                        continue;
                    };
                    for dx in -1..=1i32 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        let Some(nx) = u.0[0].checked_add(dx) else {
                            continue;
                        };
                        let n = CellCoord([nx, ny, nz]);
                        if set.contains(&CellKey(n)) && seen.insert(CellKey(n)) {
                            patch.push(n);
                            q.push_back(n);
                        }
                    }
                }
            }
        }
        patch.sort_unstable();
        out.push(patch);
    }
    out
}
