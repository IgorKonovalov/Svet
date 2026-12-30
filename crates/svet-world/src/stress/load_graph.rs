//! Edit-seeded directed tributary load-path DAG, opposing-arch horizontal thrust balance,
//! compressive pier/keystone-neck crushing and flat-slab voussoir bending (ADR-0144, Plan 0205).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

use crate::coarse::{CellCoord, CoarseCell, CoarseGrid};
use crate::coords::BRICK_EDGE;
use crate::store::{ChunkMap, ChunkReader, World, read};
use crate::support::{AnchorRules, Anchors, CellKey, CellMap, CellSet, Cells, Seen, neighbors};

use super::arch::{
    ArchCellInfo, StationContinuity, anchor_face_solid, can_cross_horiz,
    compute_station_continuity, connected_cell_patches_continuous, detect_arch_bracing,
    evaluate_arch_thrust, faces_touch_horiz,
};
use super::hinge::brick_min_slice_area;
use super::{STRESS_DENOM, StressCtx, StressSettings, connected_cell_patches_26};

/// Maximum cells included in one edit-seeded local load-graph subgraph (`docs/nfr.md` §4).
const MAX_LOAD_SUBGRAPH: usize = 4096;

/// Compressive bearing capacity factor per voxel cross-section area (`A * sigma_c * COMP_UNIT`),
/// calibrated so intact 4-pier Gothic bays hold `>= 3.5x` safety margin while lone surviving
/// ashlar piers crush decisively.
const COMP_UNIT: u128 = 1200;

/// Peak triangular edge-stress factor for masonry arch horizontal thrust (`sigma_max = 2 * H / A`
/// at the Heyman middle-third boundary -> `COMP_UNIT / 2`).
pub(super) const THRUST_COMP_UNIT: u128 = COMP_UNIT / 2;

/// Flat-span voussoir + tensile bending capacity factor (`(sigma_t + sigma_c / 8) * FLAT_UNIT`).
const FLAT_UNIT: u128 = 1000;

/// Support neighbor offsets `(delta, dijkstra_cost, stiffness)` (`vertical 4 : diagonal/other 1`).
const SUPPORT_DIRS: [([i32; 3], u32, u32); 10] = [
    ([0, 0, -1], 1, 4),
    ([-1, 0, -1], 2, 1),
    ([1, 0, -1], 2, 1),
    ([0, -1, -1], 2, 1),
    ([0, 1, -1], 2, 1),
    ([-1, 0, 0], 4, 1),
    ([1, 0, 0], 4, 1),
    ([0, -1, 0], 4, 1),
    ([0, 1, 0], 4, 1),
    ([0, 0, 1], 16, 1),
];

/// One cell's tributary load state in a [`LoadGraph`] (ADR-0144).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadCell {
    /// Coarse brick coordinate.
    pub cell: CellCoord,
    /// Dead weight of solid voxels inside this brick (`sum(voxel_density)`).
    pub self_weight: u64,
    /// Total conserved superstructure weight routed through this cell.
    pub tributary_weight: u64,
    /// Net horizontal arch/corbel thrust vector `[Hx, Hy]` carried through this cell.
    pub lateral_thrust: [i64; 2],
    /// Accumulated cantilever / eccentric flexural moment carried by this cell.
    pub bending_moment: u64,
    /// `0` in a compressive column, `45 deg` corbel cone or mutually balanced arch; `>= 1` in
    /// tensile overhang.
    pub lever: u32,
    /// Peak stress utilization ratio in `1/1000` (`750..999` = near-limit warning, `>= 1000` =
    /// structural failure).
    pub utilization_permille: u16,
    /// Up to 4 primary supporting neighbors and their load share in `1/1024` units.
    pub supporters: [Option<(CellCoord, u32)>; 4],
}

/// Localized edit-seeded directed tributary load-path DAG ("which structure part supports what",
/// ADR-0144).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LoadGraph {
    /// Cells in the local structural subgraph, sorted ascending by [`LoadCell::cell`].
    pub cells: Vec<LoadCell>,
    /// Exact conserved dead weight delivered to each foundation/massif anchor, sorted ascending.
    pub anchor_loads: Vec<(CellCoord, u64)>,
}

/// Computes the edit-seeded localized directed tributary load-path DAG around `changed`
/// (ADR-0144).
pub fn compute_load_graph(
    world: &World,
    grid: &CoarseGrid,
    params: &StressSettings,
    anchors: &Anchors<'_>,
    changed: &[CellCoord],
) -> LoadGraph {
    if changed.is_empty() {
        return LoadGraph::default();
    }
    let map: std::sync::RwLockReadGuard<'_, ChunkMap> = read(&world.store.chunks);
    let mats = read(&world.materials);
    let reader = mats.has_liquid().then(|| ChunkReader::new(&map));
    let cells = Cells::new(world, grid);
    let rules = AnchorRules::new(world, &mats, &params.support, anchors);
    let mut ctx = StressCtx::new(&map, &mats, reader, cells, rules, params);
    analyze_load_graph(&mut ctx, changed).graph
}

/// Internal solved load-graph state reused by both [`compute_load_graph`] and
/// [`super::find_overstressed_with_stats`].
pub(super) struct LoadAnalysis {
    pub(super) graph: LoadGraph,
    pub(super) cell_index: CellMap<usize>,
    pub(super) cell_data: Vec<CoarseCell>,
    pub(super) anchors: CellSet,
    pub(super) vert_dist: Vec<u32>,
    pub(super) continuity: Vec<StationContinuity>,
    pub(super) pier_util: Vec<u16>,
    pub(super) thrust_util: Vec<u16>,
    pub(super) thrust_axis: Vec<u8>,
    pub(super) flat_util: Vec<u16>,
    pub(super) flat_axis: Vec<u8>,
}

impl LoadAnalysis {
    /// Groups `cells` into 6-connected patches without crossing sub-brick horizontal cuts.
    pub(super) fn connected_cell_patches(
        &self,
        cells: &[CellCoord],
        set: &CellSet,
    ) -> Vec<Vec<CellCoord>> {
        connected_cell_patches_continuous(cells, set, &self.cell_index, &self.continuity)
    }

    /// Whether node `u` physically touches adjacent cell `nb` (another node or anchor) across
    /// their shared face without crossing a sub-brick horizontal cut.
    pub(super) fn can_step_to_neighbor(
        &self,
        reader: &mut ChunkReader<'_>,
        mats: &crate::material::MaterialTable,
        u: CellCoord,
        nb: CellCoord,
    ) -> bool {
        if nb.0[2] != u.0[2] {
            return true;
        }
        let Some(&ui) = self.cell_index.get(&CellKey(u)) else {
            return true;
        };
        let (ax, dir) = if nb.0[0] != u.0[0] {
            (0, nb.0[0] - u.0[0])
        } else {
            (1, nb.0[1] - u.0[1])
        };
        if let Some(&ni) = self.cell_index.get(&CellKey(nb)) {
            return can_cross_horiz(&self.continuity, ui, ni, ax, dir);
        }
        let u_faces = if dir > 0 {
            self.continuity[ui].face_pos[ax]
        } else {
            self.continuity[ui].face_neg[ax]
        };
        u_faces
            && !self.continuity[ui].internally_severed(ax)
            && anchor_face_solid(reader, mats, nb, ax, dir < 0)
    }
}

/// Extracts the bounded local subgraph around `changed`, solves opposing-arch balance, routes
/// conserved dead weight top-down, and evaluates compressive, arch-thrust, flat-span and
/// cantilever utilizations.
pub(super) fn analyze_load_graph(ctx: &mut StressCtx<'_>, changed: &[CellCoord]) -> LoadAnalysis {
    let (mut nodes, anchor_set) = extract_subgraph(ctx, changed);
    if nodes.is_empty() {
        return LoadAnalysis {
            graph: LoadGraph::default(),
            cell_index: CellMap::default(),
            cell_data: Vec::new(),
            anchors: anchor_set,
            vert_dist: Vec::new(),
            continuity: Vec::new(),
            pier_util: Vec::new(),
            thrust_util: Vec::new(),
            thrust_axis: Vec::new(),
            flat_util: Vec::new(),
            flat_axis: Vec::new(),
        };
    }

    nodes.sort_unstable_by_key(|&(c, _)| c);
    let n = nodes.len();
    let mut cell_index = CellMap::default();
    let mut cell_data = Vec::with_capacity(n);
    let mut self_weights = Vec::with_capacity(n);
    for (i, &(c, cc)) in nodes.iter().enumerate() {
        cell_index.insert(CellKey(c), i);
        cell_data.push(cc);
        self_weights.push(u64::try_from(ctx.cell_weight(cc)).unwrap_or(u64::MAX));
    }

    let vert_dist = compute_vertical_dists(&nodes, &cell_index, &anchor_set);
    let continuity = compute_station_continuity(ctx, &nodes);
    let arch_info = detect_arch_bracing(
        ctx,
        &nodes,
        &cell_index,
        &anchor_set,
        &vert_dist,
        &continuity,
    );
    let lever = compute_corbel_levers(
        ctx,
        &nodes,
        &cell_index,
        &anchor_set,
        &vert_dist,
        &continuity,
        &arch_info,
    );
    let (trib, supporters, anchor_loads) =
        route_tributary_loads(&nodes, &cell_index, &anchor_set, &continuity, &self_weights);

    let mut util = vec![0u16; n];
    let mut pier_util = vec![0u16; n];
    let mut thrust_util = vec![0u16; n];
    let mut thrust_axis = vec![0u8; n];
    let mut flat_util = vec![0u16; n];
    let mut flat_axis = vec![0u8; n];
    let mut lateral_thrust = vec![[0i64; 2]; n];
    let mut bending_moment = vec![0u64; n];

    evaluate_pier_compression(ctx, &nodes, &vert_dist, &trib, &mut pier_util, &mut util);
    evaluate_arch_thrust(
        ctx,
        &nodes,
        &arch_info,
        &self_weights,
        &mut lateral_thrust,
        &mut thrust_util,
        &mut thrust_axis,
        &mut util,
    );
    evaluate_flat_spans(
        ctx,
        &nodes,
        &cell_index,
        &anchor_set,
        &vert_dist,
        &arch_info,
        &self_weights,
        &mut flat_util,
        &mut flat_axis,
        &mut util,
    );
    evaluate_cantilever_moments(
        ctx,
        &nodes,
        &cell_index,
        &cell_data,
        &anchor_set,
        &continuity,
        &lever,
        &self_weights,
        &mut bending_moment,
        &mut util,
    );

    let cells = (0..n)
        .map(|i| LoadCell {
            cell: nodes[i].0,
            self_weight: self_weights[i],
            tributary_weight: trib[i],
            lateral_thrust: lateral_thrust[i],
            bending_moment: bending_moment[i],
            lever: lever[i],
            utilization_permille: util[i],
            supporters: supporters[i],
        })
        .collect();

    LoadAnalysis {
        graph: LoadGraph {
            cells,
            anchor_loads,
        },
        cell_index,
        cell_data,
        anchors: anchor_set,
        vert_dist,
        continuity,
        pier_util,
        thrust_util,
        thrust_axis,
        flat_util,
        flat_axis,
    }
}

fn extract_subgraph(
    ctx: &mut StressCtx<'_>,
    changed: &[CellCoord],
) -> (Vec<(CellCoord, CoarseCell)>, CellSet) {
    let solid_min = ctx.params.support.solid_min;
    let cap = usize::try_from(ctx.params.support.max_region)
        .unwrap_or(MAX_LOAD_SUBGRAPH)
        .min(MAX_LOAD_SUBGRAPH);

    let changed = crate::support::unique_cells(changed);
    let mut seeds: Vec<CellCoord> = Vec::with_capacity(changed.len().saturating_mul(7));
    for &c in changed.as_ref() {
        seeds.push(c);
        seeds.extend(neighbors(c));
    }
    seeds.sort_unstable();
    seeds.dedup();
    ctx.steps += seeds.len() as u64;

    let mut nodes: Vec<(CellCoord, CoarseCell)> = Vec::new();
    let mut node_set = CellSet::default();
    let mut anchor_set = CellSet::default();
    let mut queue: VecDeque<CellCoord> = VecDeque::new();
    let mut hit_cap = false;

    let mut visit = |c: CellCoord, ctx: &mut StressCtx<'_>| -> bool {
        let ck = CellKey(c);
        if node_set.contains(&ck) || anchor_set.contains(&ck) {
            return false;
        }
        let Seen::Cell(cc) = ctx.cell(c) else {
            anchor_set.insert(ck);
            return false;
        };
        if cc.solid < solid_min {
            return false;
        }
        if ctx.rules.holds(c, cc) || ctx.is_massif_anchor(c) {
            anchor_set.insert(ck);
            return false;
        }
        if nodes.len() >= cap {
            hit_cap = true;
            anchor_set.insert(ck);
            return false;
        }
        node_set.insert(ck);
        nodes.push((c, cc));
        true
    };
    for s in seeds {
        if visit(s, ctx) {
            queue.push_back(s);
        }
    }
    while let Some(u) = queue.pop_front() {
        for nb in neighbors(u) {
            if visit(nb, ctx) {
                queue.push_back(nb);
            }
        }
    }
    ctx.steps += nodes.len() as u64;

    if hit_cap {
        let existing: Vec<CellCoord> = nodes.iter().map(|&(c, _)| c).collect();
        for u in existing {
            for nb in neighbors(u) {
                let nk = CellKey(nb);
                if node_set.contains(&nk) || anchor_set.contains(&nk) {
                    continue;
                }
                match ctx.cell(nb) {
                    Seen::Unknown => {
                        anchor_set.insert(nk);
                    }
                    Seen::Cell(nc) if nc.solid >= solid_min => {
                        anchor_set.insert(nk);
                    }
                    Seen::Cell(_) => {}
                }
            }
        }
    }
    (nodes, anchor_set)
}

fn compute_vertical_dists(
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
) -> Vec<u32> {
    let n = nodes.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by_key(|&i| (nodes[i].0.0[2], nodes[i].0.0[0], nodes[i].0.0[1]));
    let mut dist = vec![u32::MAX; n];
    for i in order {
        let c = nodes[i].0;
        let Some(bz) = c.0[2].checked_sub(1) else {
            dist[i] = 1;
            continue;
        };
        let below = CellCoord([c.0[0], c.0[1], bz]);
        if anchors.contains(&CellKey(below)) {
            dist[i] = 1;
        } else if let Some(&bi) = cell_index.get(&CellKey(below))
            && dist[bi] < u32::MAX
        {
            dist[i] = dist[bi].saturating_add(1);
        }
    }
    dist
}

fn compute_corbel_levers(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
    vert_dist: &[u32],
    continuity: &[StationContinuity],
    arch_info: &[ArchCellInfo],
) -> Vec<u32> {
    let n = nodes.len();
    let mut lever = vec![u32::MAX; n];
    let mut dq: VecDeque<usize> = VecDeque::new();
    let mut reader = ChunkReader::new(ctx.map);

    let diag_clear = |ui: usize, vi: usize, dx: i32, dy: i32| -> bool {
        (dx == 0 || faces_touch_horiz(continuity, ui, vi, 0, dx))
            && (dy == 0 || faces_touch_horiz(continuity, ui, vi, 1, dy))
    };

    for i in 0..n {
        let c = nodes[i].0;
        let is_arch_braced = arch_info[i].braced[0].is_some() || arch_info[i].braced[1].is_some();
        let mut in_corbel = vert_dist[i] < u32::MAX || is_arch_braced;
        if !in_corbel && let Some(bz) = c.0[2].checked_sub(1) {
            'cone: for dy in -1..=1i32 {
                let Some(by) = c.0[1].checked_add(dy) else {
                    continue;
                };
                for dx in -1..=1i32 {
                    let Some(bx) = c.0[0].checked_add(dx) else {
                        continue;
                    };
                    let below = CellCoord([bx, by, bz]);
                    if anchors.contains(&CellKey(below)) {
                        let x_ok = dx == 0
                            || ((if dx > 0 {
                                continuity[i].face_pos[0]
                            } else {
                                continuity[i].face_neg[0]
                            }) && anchor_face_solid(&mut reader, ctx.mats, below, 0, dx < 0));
                        let y_ok = dy == 0
                            || ((if dy > 0 {
                                continuity[i].face_pos[1]
                            } else {
                                continuity[i].face_neg[1]
                            }) && anchor_face_solid(&mut reader, ctx.mats, below, 1, dy < 0));
                        if x_ok && y_ok {
                            in_corbel = true;
                            break 'cone;
                        }
                    } else if let Some(&bi) = cell_index.get(&CellKey(below))
                        && vert_dist[bi] < u32::MAX
                        && diag_clear(i, bi, dx, dy)
                    {
                        in_corbel = true;
                        break 'cone;
                    }
                }
            }
        }
        if in_corbel {
            lever[i] = 0;
            dq.push_front(i);
        } else if neighbors(c).any(|nb| {
            if !anchors.contains(&CellKey(nb)) {
                return false;
            }
            if nb.0[2] != c.0[2] {
                return true;
            }
            let (ax, dir) = if nb.0[0] != c.0[0] {
                (0, nb.0[0] - c.0[0])
            } else {
                (1, nb.0[1] - c.0[1])
            };
            let u_faces = if dir > 0 {
                continuity[i].face_pos[ax]
            } else {
                continuity[i].face_neg[ax]
            };
            u_faces && anchor_face_solid(&mut reader, ctx.mats, nb, ax, dir < 0)
        }) {
            lever[i] = 1;
            dq.push_back(i);
        }
    }

    while let Some(ui) = dq.pop_front() {
        let u = nodes[ui].0;
        let lu = lever[ui];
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
                    if let Some(&qi) = cell_index.get(&CellKey(CellCoord([ux, uy, uz])))
                        && lever[qi] > 0
                        && diag_clear(ui, qi, dx, dy)
                    {
                        lever[qi] = 0;
                        dq.push_front(qi);
                    }
                }
            }
        }
        for q in neighbors(u) {
            let Some(&qi) = cell_index.get(&CellKey(q)) else {
                continue;
            };
            if q.0[2] == u.0[2] {
                let (ax, dir) = if q.0[0] != u.0[0] {
                    (0, q.0[0] - u.0[0])
                } else {
                    (1, q.0[1] - u.0[1])
                };
                if !can_cross_horiz(continuity, ui, qi, ax, dir) {
                    continue;
                }
            }
            let step = if lu == 0 {
                u32::from(q.0[2] <= u.0[2])
            } else {
                u32::from(q.0[2] == u.0[2])
            };
            let next_l = lu.saturating_add(step);
            if next_l < lever[qi] {
                lever[qi] = next_l;
                if step == 0 {
                    dq.push_front(qi);
                } else {
                    dq.push_back(qi);
                }
            }
        }
    }
    for lv in &mut lever {
        if *lv == u32::MAX {
            *lv = 0;
        }
    }
    lever
}

type RoutedLoads = (
    Vec<u64>,
    Vec<[Option<(CellCoord, u32)>; 4]>,
    Vec<(CellCoord, u64)>,
);

/// Directed support-potential Dijkstra + top-down stiffness-weighted load routing conserving
/// `100 %` of dead weight from every reachable cell into `anchor_loads`.
fn route_tributary_loads(
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
    continuity: &[StationContinuity],
    self_weights: &[u64],
) -> RoutedLoads {
    let edge_ok = |ui: usize, vi: usize, d: [i32; 3]| -> bool {
        if d[2] != 0 {
            return true;
        }
        if d[0] != 0 {
            faces_touch_horiz(continuity, ui, vi, 0, d[0])
        } else {
            faces_touch_horiz(continuity, ui, vi, 1, d[1])
        }
    };
    let n = nodes.len();
    let mut hop = vec![u32::MAX; n];
    let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();

    for (i, &(c, _)) in nodes.iter().enumerate() {
        let mut best_h = u32::MAX;
        for (d, cost, _) in SUPPORT_DIRS {
            if let Some(nb) = offset_cell(c, d)
                && anchors.contains(&CellKey(nb))
            {
                best_h = best_h.min(cost);
            }
        }
        if best_h < u32::MAX {
            hop[i] = best_h;
            heap.push(Reverse((best_h, i)));
        }
    }

    while let Some(Reverse((dv, vi))) = heap.pop() {
        if dv > hop[vi] {
            continue;
        }
        let v = nodes[vi].0;
        for (d, cost, _) in SUPPORT_DIRS {
            if let Some(u) = offset_cell(v, [-d[0], -d[1], -d[2]])
                && let Some(&ui) = cell_index.get(&CellKey(u))
                && edge_ok(ui, vi, d)
            {
                let nh = dv.saturating_add(cost);
                if nh < hop[ui] {
                    hop[ui] = nh;
                    heap.push(Reverse((nh, ui)));
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..n).filter(|&i| hop[i] < u32::MAX).collect();
    order.sort_unstable_by(|&a, &b| {
        (hop[b], nodes[b].0.0[2], nodes[b].0.0[0], nodes[b].0.0[1]).cmp(&(
            hop[a],
            nodes[a].0.0[2],
            nodes[a].0.0[0],
            nodes[a].0.0[1],
        ))
    });

    let mut trib = self_weights.to_vec();
    let mut supporters = vec![[None; 4]; n];
    let mut anchor_map: BTreeMap<CellCoord, u64> = BTreeMap::new();

    for ui in order {
        let u = nodes[ui].0;
        let hu = hop[ui];
        let mut cands: Vec<(u32, u32, CellCoord, Option<usize>)> = Vec::with_capacity(10);
        for (d, _, stiff) in SUPPORT_DIRS {
            let Some(v) = offset_cell(u, d) else {
                continue;
            };
            if anchors.contains(&CellKey(v)) {
                cands.push((stiff * 512, 0, v, None));
            } else if let Some(&vi) = cell_index.get(&CellKey(v))
                && hop[vi] < hu
                && edge_ok(ui, vi, d)
            {
                let eff_stiff = stiff.saturating_mul(u32::from(nodes[vi].1.solid.max(1)));
                cands.push((eff_stiff, hop[vi], v, Some(vi)));
            }
        }
        if cands.is_empty() {
            continue;
        }
        cands.sort_unstable_by(|a, b| (b.0, a.1, a.2).cmp(&(a.0, b.1, b.2)));
        cands.truncate(4);

        let w_sum: u64 = cands.iter().map(|c| u64::from(c.0)).sum();
        let total = trib[ui];
        let mut distributed: u64 = 0;
        let mut shares = [0u64; 4];
        for (slot, &(stiff, _, v, _)) in cands.iter().enumerate() {
            let share = (u128::from(total) * u128::from(stiff) / u128::from(w_sum)) as u64;
            shares[slot] = share;
            distributed += share;
            supporters[ui][slot] = Some((v, ((u64::from(stiff) * 1024) / w_sum) as u32));
        }
        let mut rem = total - distributed;
        let mut slot = 0;
        while rem > 0 {
            shares[slot] += 1;
            rem -= 1;
            slot = (slot + 1) % cands.len();
        }
        for (s_idx, &(_, _, v, opt_vi)) in cands.iter().enumerate() {
            let sh = shares[s_idx];
            if let Some(vi) = opt_vi {
                trib[vi] = trib[vi].saturating_add(sh);
            } else {
                *anchor_map.entry(v).or_insert(0) += sh;
            }
        }
    }

    (trib, supporters, anchor_map.into_iter().collect())
}

#[inline]
fn offset_cell(c: CellCoord, d: [i32; 3]) -> Option<CellCoord> {
    Some(CellCoord([
        c.0[0].checked_add(d[0])?,
        c.0[1].checked_add(d[1])?,
        c.0[2].checked_add(d[2])?,
    ]))
}

fn evaluate_pier_compression(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    vert_dist: &[u32],
    trib: &[u64],
    pier_util: &mut [u16],
    util: &mut [u16],
) {
    // Group horizontally adjacent vertically-grounded cells at each `z` layer into unified pier
    // cross-sections so brick-boundary straddling evaluates true total pier area.
    let mut by_z: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for (i, &(c, cc)) in nodes.iter().enumerate() {
        if vert_dist[i] < u32::MAX && !ctx.mats.is_indestructible(cc.dominant) {
            by_z.entry(c.0[2]).or_default().push(i);
        }
    }
    let mut reader = ChunkReader::new(ctx.map);
    for (_, idxs) in by_z {
        let mut xy_map: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for &i in &idxs {
            xy_map.insert((nodes[i].0.0[0], nodes[i].0.0[1]), i);
        }
        let mut visited: BTreeMap<(i32, i32), bool> = BTreeMap::new();
        for &start_i in &idxs {
            let start_xy = (nodes[start_i].0.0[0], nodes[start_i].0.0[1]);
            if visited.get(&start_xy).copied().unwrap_or(false) {
                continue;
            }
            let mut section = vec![start_i];
            visited.insert(start_xy, true);
            let mut head = 0;
            while head < section.len() {
                let cur = nodes[section[head]].0;
                head += 1;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (Some(nx), Some(ny)) = (cur.0[0].checked_add(dx), cur.0[1].checked_add(dy))
                    else {
                        continue;
                    };
                    let nk = (nx, ny);
                    if let Some(&ni) = xy_map.get(&nk)
                        && !visited.get(&nk).copied().unwrap_or(false)
                    {
                        visited.insert(nk, true);
                        section.push(ni);
                    }
                }
            }
            let mut total_trib: u128 = 0;
            let mut est_cap: u128 = 0;
            let mut has_partial = false;
            for &i in &section {
                let cc = nodes[i].1;
                total_trib = total_trib.saturating_add(u128::from(trib[i]));
                let sigma_c = ctx
                    .mats
                    .get(cc.dominant)
                    .map_or(1000u16, |m| m.compressive_strength)
                    .max(1);
                let est_area = if cc.solid == 512 {
                    64u32
                } else {
                    has_partial = true;
                    u32::from(cc.solid).div_ceil(8).max(1)
                };
                est_cap =
                    est_cap.saturating_add(u128::from(est_area) * u128::from(sigma_c) * COMP_UNIT);
            }
            let u_est = (total_trib.saturating_mul(1000) / est_cap.max(1)).min(65535) as u16;
            let total_cap = if has_partial && u_est >= 400 {
                section.iter().fold(0u128, |acc, &i| {
                    let (c, cc) = nodes[i];
                    let sigma_c = ctx
                        .mats
                        .get(cc.dominant)
                        .map_or(1000u16, |m| m.compressive_strength)
                        .max(1);
                    let area = if cc.solid == 512 {
                        64u32
                    } else {
                        brick_min_slice_area(&mut reader, ctx.mats, c, 2).max(1)
                    };
                    acc.saturating_add(u128::from(area) * u128::from(sigma_c) * COMP_UNIT)
                })
            } else {
                est_cap
            };
            let u_comp = (total_trib.saturating_mul(1000) / total_cap.max(1)).min(65535) as u16;
            for &i in &section {
                pier_util[i] = u_comp;
                util[i] = util[i].max(u_comp);
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal flat-span evaluator borrows read-only graph slices and updates utilization outputs"
)]
fn evaluate_flat_spans(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
    vert_dist: &[u32],
    arch_info: &[ArchCellInfo],
    self_weights: &[u64],
    flat_util: &mut [u16],
    flat_axis: &mut [u8],
    util: &mut [u16],
) {
    let mut flat_cols: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, &(c, _)) in nodes.iter().enumerate() {
        if vert_dist[i] < u32::MAX {
            continue;
        }
        let has_curved = arch_info[i]
            .braced
            .iter()
            .any(|b| b.is_some_and(|(_, _, r)| r >= 1));
        let has_flat = arch_info[i]
            .braced
            .iter()
            .any(|b| b.is_some_and(|(_, _, r)| r == 0));
        if has_flat && !has_curved {
            flat_cols.entry((c.0[0], c.0[1])).or_default().push(i);
        }
    }
    if flat_cols.is_empty() {
        return;
    }

    let mut d_sup: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    let mut q: VecDeque<(i32, i32)> = VecDeque::new();
    for (&(x, y), idxs) in &flat_cols {
        let touches_support = idxs.iter().any(|&i| {
            neighbors(nodes[i].0).any(|nb| {
                anchors.contains(&CellKey(nb))
                    || cell_index
                        .get(&CellKey(nb))
                        .is_some_and(|&ni| vert_dist[ni] < u32::MAX)
            })
        });
        if touches_support {
            d_sup.insert((x, y), 1);
            q.push_back((x, y));
        }
    }
    while let Some((x, y)) = q.pop_front() {
        let d = d_sup[&(x, y)];
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (Some(nx), Some(ny)) = (x.checked_add(dx), y.checked_add(dy)) else {
                continue;
            };
            let nk = (nx, ny);
            if flat_cols.contains_key(&nk) && !d_sup.contains_key(&nk) {
                d_sup.insert(nk, d.saturating_add(1));
                q.push_back(nk);
            }
        }
    }

    let mut visited_xy: BTreeMap<(i32, i32), bool> = BTreeMap::new();
    let col_keys: Vec<(i32, i32)> = flat_cols.keys().copied().collect();
    for start in col_keys {
        if visited_xy.get(&start).copied().unwrap_or(false) {
            continue;
        }
        let mut patch = vec![start];
        visited_xy.insert(start, true);
        let mut head = 0;
        let mut d_max = 1u32;
        while head < patch.len() {
            let (x, y) = patch[head];
            head += 1;
            d_max = d_max.max(d_sup.get(&(x, y)).copied().unwrap_or(1));
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (Some(nx), Some(ny)) = (x.checked_add(dx), y.checked_add(dy)) else {
                    continue;
                };
                let nk = (nx, ny);
                if flat_cols.contains_key(&nk) && !visited_xy.get(&nk).copied().unwrap_or(false) {
                    visited_xy.insert(nk, true);
                    patch.push(nk);
                }
            }
        }

        for &(x, y) in &patch {
            let idxs = &flat_cols[&(x, y)];
            let mut span_cells = u32::MAX;
            let mut best_ax = 0u8;
            let mut col_solid: u64 = 0;
            let mut col_weight: u128 = 0;
            let mut cap_sum: u128 = 0;
            let mut indest = false;
            for &i in idxs {
                let cc = nodes[i].1;
                if ctx.mats.is_indestructible(cc.dominant) {
                    indest = true;
                }
                col_solid += u64::from(cc.solid);
                col_weight = col_weight.saturating_add(u128::from(self_weights[i]));
                let (sc, st) = ctx.mats.get(cc.dominant).map_or((1000u16, 250u16), |m| {
                    (m.compressive_strength, m.tensile_strength)
                });
                cap_sum = cap_sum
                    .saturating_add(u128::from(cc.solid) * (u128::from(st) + u128::from(sc) / 8));
                for ax in 0..2 {
                    if let Some((pl, pr, 0)) = arch_info[i].braced[ax] {
                        let sp = (i64::from(pr) - i64::from(pl) - 1).clamp(1, i64::from(u32::MAX))
                            as u32;
                        if sp < span_cells {
                            span_cells = sp;
                            best_ax = ax as u8;
                        }
                    }
                }
            }
            if indest || col_solid == 0 || span_cells == u32::MAX {
                continue;
            }
            let l_vox =
                u128::from(span_cells.min(d_max.saturating_mul(2))) * u128::from(BRICK_EDGE as u32);
            let t_vox = u128::from((col_solid / 64).max(1));
            let sigma_flat = l_vox.saturating_mul(l_vox).saturating_mul(col_weight / 64)
                / (2 * t_vox.saturating_mul(t_vox)).max(1);
            let cap_flat = (cap_sum / u128::from(col_solid))
                .max(1)
                .saturating_mul(FLAT_UNIT);
            let u_fl = (sigma_flat.saturating_mul(1000) / cap_flat.max(1)).min(65535) as u16;
            for &i in idxs {
                flat_util[i] = u_fl;
                flat_axis[i] = best_ax;
                util[i] = util[i].max(u_fl);
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal cantilever evaluator borrows read-only graph slices and writes moments and utilization"
)]
fn evaluate_cantilever_moments(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    cell_data: &[CoarseCell],
    anchors: &CellSet,
    continuity: &[StationContinuity],
    lever: &[u32],
    self_weights: &[u64],
    bending_moment: &mut [u64],
    util: &mut [u16],
) {
    let mut cant_cells = Vec::new();
    let mut cant_set = CellSet::default();
    let mut core0 = CellSet::default();
    for (i, &(c, _)) in nodes.iter().enumerate() {
        if lever[i] > 0 {
            cant_cells.push(c);
            cant_set.insert(CellKey(c));
            bending_moment[i] = self_weights[i].saturating_mul(u64::from(lever[i]));
        } else {
            core0.insert(CellKey(c));
        }
    }
    if cant_cells.is_empty() {
        return;
    }
    let mut reader = ChunkReader::new(ctx.map);
    for wing in connected_cell_patches_continuous(&cant_cells, &cant_set, cell_index, continuity) {
        let mut neck = Vec::new();
        let mut neck_set = CellSet::default();
        for &u in &wing {
            let ui = cell_index[&CellKey(u)];
            let touches = neighbors(u).any(|nb| {
                if !(anchors.contains(&CellKey(nb)) || core0.contains(&CellKey(nb))) {
                    return false;
                }
                if nb.0[2] != u.0[2] {
                    return true;
                }
                let (ax, dir) = if nb.0[0] != u.0[0] {
                    (0, nb.0[0] - u.0[0])
                } else {
                    (1, nb.0[1] - u.0[1])
                };
                if let Some(&ni) = cell_index.get(&CellKey(nb)) {
                    can_cross_horiz(continuity, ui, ni, ax, dir)
                } else {
                    let u_faces = if dir > 0 {
                        continuity[ui].face_pos[ax]
                    } else {
                        continuity[ui].face_neg[ax]
                    };
                    u_faces
                        && !continuity[ui].internally_severed(ax)
                        && anchor_face_solid(&mut reader, ctx.mats, nb, ax, dir < 0)
                }
            });
            if touches && neck_set.insert(CellKey(u)) {
                neck.push(u);
            }
        }
        if connected_cell_patches_26(&neck, &neck_set).len() != 1 {
            continue;
        }
        let mut cant_w: u128 = 0;
        let mut cant_m: u128 = 0;
        for &c in &wing {
            let i = cell_index[&CellKey(c)];
            let w = u128::from(self_weights[i]);
            cant_w = cant_w.saturating_add(w);
            cant_m = cant_m.saturating_add(w.saturating_mul(u128::from(lever[i].max(1))));
        }
        let u_cant = cantilever_neck_util(ctx, &neck, cell_data, cell_index, cant_w, cant_m);
        for &c in &wing {
            let i = cell_index[&CellKey(c)];
            util[i] = util[i].max(u_cant);
        }
    }
}

pub(super) fn cantilever_neck_util(
    ctx: &StressCtx<'_>,
    neck: &[CellCoord],
    cell_data: &[CoarseCell],
    cell_index: &CellMap<usize>,
    cant_w: u128,
    cant_m: u128,
) -> u16 {
    if neck.is_empty() || cant_w == 0 {
        return 0;
    }
    let mut neck_tensile: u128 = 0;
    let mut z_min = i32::MAX;
    let mut z_max = i32::MIN;
    for &c in neck {
        let cc = cell_data[cell_index[&CellKey(c)]];
        if ctx.mats.is_indestructible(cc.dominant) {
            return 0;
        }
        let st = ctx
            .mats
            .get(cc.dominant)
            .map_or(250u16, |m| m.tensile_strength)
            .max(1);
        neck_tensile = neck_tensile.saturating_add(u128::from(cc.solid) * u128::from(st));
        z_min = z_min.min(c.0[2]);
        z_max = z_max.max(c.0[2]);
    }
    if neck_tensile == 0 {
        return 0;
    }
    let depth = u128::from((z_max - z_min + 1).max(1) as u32);
    let shear_cap = neck_tensile.saturating_mul(STRESS_DENOM);
    let bend_cap = shear_cap.saturating_mul(depth);
    let u_shear = (cant_w
        .saturating_mul(u128::from(ctx.params.shear_scale))
        .saturating_mul(1000)
        / shear_cap.max(1))
    .min(65535) as u16;
    let u_bend = (cant_m
        .saturating_mul(u128::from(ctx.params.bend_scale))
        .saturating_mul(1000)
        / bend_cap.max(1))
    .min(65535) as u16;
    u_shear.max(u_bend)
}
