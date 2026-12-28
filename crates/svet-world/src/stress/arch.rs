//! Opposing-arch horizontal thrust equilibrium, station cross-sectional continuity and
//! brick-slice area evaluation (ADR-0144, Plan 0205).

use std::collections::{BTreeMap, VecDeque};

use crate::brick::Brick;
use crate::coarse::{CellCoord, CoarseCell};
use crate::coords::BRICK_VOXELS;
use crate::material::{AIR, MaterialTable};
use crate::store::ChunkReader;
use crate::support::{CellKey, CellMap, CellSet, neighbors};

use super::StressCtx;
use super::load_graph::THRUST_COMP_UNIT;

/// Per-node horizontal station continuity across each cell's vertically contiguous column at
/// `(cx, cy)` (ADR-0144, Plan 0205).
#[derive(Clone, Copy, Debug)]
pub(super) struct StationContinuity {
    /// Whether the vertically contiguous column has solid voxels on its `-ax` face (`s = 0`).
    pub(super) face_neg: [bool; 2],
    /// Whether the vertically contiguous column has solid voxels on its `+ax` face (`s = 7`).
    pub(super) face_pos: [bool; 2],
    /// Whether every vertical plane `s in 0..8` perpendicular to `ax` across the vertically
    /// contiguous column has `>= 1` solid voxel (`false` when a complete vertical cut severs the
    /// column along `ax`).
    pub(super) spans: [bool; 2],
    /// Whether this brick has solid voxels on its bottom Z face (`lz = 0`).
    pub(super) face_z_neg: bool,
    /// Whether this brick has solid voxels on its top Z face (`lz = 7`).
    pub(super) face_z_pos: bool,
}

impl StationContinuity {
    pub(super) const FULL: Self = Self {
        face_neg: [true, true],
        face_pos: [true, true],
        spans: [true, true],
        face_z_neg: true,
        face_z_pos: true,
    };

    /// Whether this column has solid voxels on both opposite faces of `ax` yet has an empty
    /// vertical air gap strictly between them (`0 < s < 7`).
    #[inline]
    pub(super) fn internally_severed(self, ax: usize) -> bool {
        self.face_neg[ax] && self.face_pos[ax] && !self.spans[ax]
    }
}

#[derive(Clone, Copy, Debug)]
struct ArchReach {
    abut_pos: i32,
    abut_z: i32,
    hops: u32,
}

impl ArchReach {
    fn better_than(self, other: Self) -> bool {
        (self.abut_z, self.hops, self.abut_pos) < (other.abut_z, other.hops, other.abut_pos)
    }
}

/// Opposing-arch bracing status for one cell along horizontal axes `0 = X` and `1 = Y`.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ArchCellInfo {
    /// For each axis `0 = X, 1 = Y`: `Some((pos_L, pos_R, rise_cells))` when mutually braced.
    pub(super) braced: [Option<(i32, i32, u32)>; 2],
}

/// Computes horizontal cross-sectional continuity along X and Y for every vertically contiguous
/// column of cells in `nodes`. Columns containing any full (`solid == 512`) brick short-circuit
/// with zero brick decoding; only all-partial columns decode bricks once for both axes.
pub(super) fn compute_station_continuity(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
) -> Vec<StationContinuity> {
    let n = nodes.len();
    let mut out = vec![StationContinuity::FULL; n];
    let mut by_xy: BTreeMap<(i32, i32), Vec<(i32, usize)>> = BTreeMap::new();
    for (i, &(c, _)) in nodes.iter().enumerate() {
        by_xy.entry((c.0[0], c.0[1])).or_default().push((c.0[2], i));
    }

    let mut reader = ChunkReader::new(ctx.map);
    for (_, mut col) in by_xy {
        col.sort_unstable_by_key(|&(z, _)| z);
        // Decode partial bricks once to know both X/Y slice counts and Z-face touch so vertically
        // separated layers (e.g. a roof truss hovering above a vault crown inside an adjacent Z
        // brick) never merge into one station run.
        let mut decoded: Vec<([u32; 8], [u32; 8], bool, bool)> = Vec::with_capacity(col.len());
        for &(_, i) in &col {
            if nodes[i].1.solid == 512 {
                decoded.push(([64; 8], [64; 8], true, true));
            } else {
                decoded.push(brick_xy_slices_and_z_faces(
                    &mut reader,
                    ctx.mats,
                    nodes[i].0,
                ));
            }
        }
        let mut start = 0;
        while start < col.len() {
            let mut end = start + 1;
            while end < col.len()
                && col[end].0 == col[end - 1].0.saturating_add(1)
                && decoded[end - 1].3
                && decoded[end].2
            {
                end += 1;
            }
            let run = &col[start..end];
            let run_dec = &decoded[start..end];
            start = end;

            let has_full = run.iter().any(|&(_, i)| nodes[i].1.solid == 512);
            let (face_neg, face_pos, spans) = if has_full {
                ([true, true], [true, true], [true, true])
            } else {
                let mut sum_x = [0u32; 8];
                let mut sum_y = [0u32; 8];
                for &(sx, sy, _, _) in run_dec {
                    for s in 0..8 {
                        sum_x[s] += sx[s];
                        sum_y[s] += sy[s];
                    }
                }
                (
                    [sum_x[0] > 0, sum_y[0] > 0],
                    [sum_x[7] > 0, sum_y[7] > 0],
                    [sum_x.iter().all(|&a| a > 0), sum_y.iter().all(|&a| a > 0)],
                )
            };
            for (&(_, i), &(_, _, z_neg, z_pos)) in run.iter().zip(run_dec.iter()) {
                out[i] = StationContinuity {
                    face_neg,
                    face_pos,
                    spans,
                    face_z_neg: z_neg,
                    face_z_pos: z_pos,
                };
            }
        }
    }
    out
}

/// Whether a horizontal step from node `ui` to adjacent node `vi = u + dir * e_ax` (`dir` in
/// `{-1, +1}`) crosses touching solid masonry without jumping a sub-brick vertical cut.
#[inline]
pub(super) fn can_cross_horiz(
    cont: &[StationContinuity],
    ui: usize,
    vi: usize,
    ax: usize,
    dir: i32,
) -> bool {
    let touch = if dir > 0 {
        cont[ui].face_pos[ax] && cont[vi].face_neg[ax]
    } else {
        cont[ui].face_neg[ax] && cont[vi].face_pos[ax]
    };
    touch && !cont[ui].internally_severed(ax) && !cont[vi].internally_severed(ax)
}

/// Whether two adjacent cells `(u, v)` touch on their shared horizontal face without requiring
/// `spans` (used for diagonal corbel checks where a vertical pier may occupy half a brick).
#[inline]
pub(super) fn faces_touch_horiz(
    cont: &[StationContinuity],
    ui: usize,
    vi: usize,
    ax: usize,
    dir: i32,
) -> bool {
    if dir > 0 {
        cont[ui].face_pos[ax] && cont[vi].face_neg[ax]
    } else {
        cont[ui].face_neg[ax] && cont[vi].face_pos[ax]
    }
}

/// Whether anchor cell `cell` has at least one solid voxel on its face `s = 7` (`pos_face`) or
/// `s = 0` (`!pos_face`) along `axis` (`0 = X`, `1 = Y`). Unknown/out-of-extent chunks count as
/// solid boundary anchors.
pub(super) fn anchor_face_solid(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    cell: CellCoord,
    axis: usize,
    pos_face: bool,
) -> bool {
    let Ok(brick) = reader.brick(cell) else {
        return true;
    };
    match brick {
        Brick::Uniform(AIR) => false,
        Brick::Uniform(m) => !mats.is_liquid(*m),
        Brick::Full(p) => {
            let mut v = [AIR; BRICK_VOXELS];
            p.decode(&mut v);
            let want = if pos_face { 7 } else { 0 };
            for (idx, &m) in v.iter().enumerate() {
                if m == AIR || mats.is_liquid(m) {
                    continue;
                }
                let coord = if axis == 0 { idx & 7 } else { (idx >> 3) & 7 };
                if coord == want {
                    return true;
                }
            }
            false
        }
    }
}

/// Groups `cells` into 6-connected patches without crossing sub-brick horizontal cuts recorded in
/// `continuity` (ADR-0144).
pub(super) fn connected_cell_patches_continuous(
    cells: &[CellCoord],
    set: &CellSet,
    cell_index: &CellMap<usize>,
    continuity: &[StationContinuity],
) -> Vec<Vec<CellCoord>> {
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
            let ui = cell_index.get(&CellKey(u)).copied();
            for n in neighbors(u) {
                let k = CellKey(n);
                if !set.contains(&k) || seen.contains(&k) {
                    continue;
                }
                if n.0[2] == u.0[2]
                    && let (Some(ui), Some(&ni)) = (ui, cell_index.get(&k))
                {
                    let (ax, dir) = if n.0[0] != u.0[0] {
                        (0, n.0[0] - u.0[0])
                    } else {
                        (1, n.0[1] - u.0[1])
                    };
                    if !can_cross_horiz(continuity, ui, ni, ax, dir) {
                        continue;
                    }
                }
                seen.insert(k);
                patch.push(n);
                q.push_back(n);
            }
        }
        patch.sort_unstable();
        out.push(patch);
    }
    out
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal arch-reach sweep borrows graph slices, continuity and chunk reader"
)]
fn compute_arch_reach(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
    vert_dist: &[u32],
    continuity: &[StationContinuity],
    ortho_braced: &[bool],
    axis: usize,
    dir: i32,
) -> Vec<Option<ArchReach>> {
    let n = nodes.len();
    let other = 1 - axis;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by_key(|&i| {
        let c = nodes[i].0.0;
        (c[2], if dir < 0 { c[axis] } else { -c[axis] }, c[other])
    });

    let mut reach: Vec<Option<ArchReach>> = vec![None; n];
    for i in order {
        let c = nodes[i].0;
        let is_grounded = vert_dist[i] < u32::MAX || ortho_braced[i];
        if !is_grounded && !continuity[i].spans[axis] {
            continue;
        }
        let mut best = is_grounded.then_some(ArchReach {
            abut_pos: c.0[axis],
            abut_z: c.0[2],
            hops: 0,
        });
        let mut try_cand = |cand: ArchReach| {
            if best.is_none_or(|b| cand.better_than(b)) {
                best = Some(cand);
            }
        };

        let c_faces_nb = if dir < 0 {
            continuity[i].face_neg[axis]
        } else {
            continuity[i].face_pos[axis]
        };
        if c_faces_nb && let Some(nx) = c.0[axis].checked_add(dir) {
            for dz in [0i32, -1i32] {
                let Some(nz) = c.0[2].checked_add(dz) else {
                    continue;
                };
                let mut nb = c.0;
                nb[axis] = nx;
                nb[2] = nz;
                let nb_c = CellCoord(nb);
                if anchors.contains(&CellKey(nb_c)) {
                    if anchor_face_solid(reader, mats, nb_c, axis, dir < 0) {
                        try_cand(ArchReach {
                            abut_pos: nb[axis],
                            abut_z: nb[2],
                            hops: 1,
                        });
                    }
                } else if let Some(&ni) = cell_index.get(&CellKey(nb_c))
                    && let Some(r) = reach[ni]
                {
                    let nb_faces_c = if dir < 0 {
                        continuity[ni].face_pos[axis]
                    } else {
                        continuity[ni].face_neg[axis]
                    };
                    if nb_faces_c {
                        try_cand(ArchReach {
                            abut_pos: r.abut_pos,
                            abut_z: r.abut_z,
                            hops: r.hops.saturating_add(1),
                        });
                    }
                }
            }
        }
        if continuity[i].face_z_neg
            && let Some(bz) = c.0[2].checked_sub(1)
            && let Some(&bi) = cell_index.get(&CellKey(CellCoord([c.0[0], c.0[1], bz])))
            && continuity[bi].face_z_pos
            && let Some(r) = reach[bi]
            && ((dir < 0 && r.abut_pos < c.0[axis]) || (dir > 0 && r.abut_pos > c.0[axis]))
        {
            try_cand(ArchReach {
                abut_pos: r.abut_pos,
                abut_z: r.abut_z,
                hops: r.hops.saturating_add(1),
            });
        }
        reach[i] = best;
    }
    reach
}

/// Detects mutually opposing arch/vault bracing along X and Y without transmitting horizontal
/// thrust across sub-brick vertical cuts (`!continuity[i].spans[ax]`).
pub(super) fn detect_arch_bracing(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    cell_index: &CellMap<usize>,
    anchors: &CellSet,
    vert_dist: &[u32],
    continuity: &[StationContinuity],
) -> Vec<ArchCellInfo> {
    let n = nodes.len();
    let mut arch_info = vec![ArchCellInfo::default(); n];
    let mut reader = ChunkReader::new(ctx.map);

    // Two-pass opposing-arch detection: pass 0 finds arches springing from vertical piers/anchors,
    // pass 1 allows perpendicular vaults (e.g. transverse nave vaults over longitudinal arcades).
    for pass in 0..2 {
        let ortho = [
            (0..n)
                .map(|i| pass > 0 && arch_info[i].braced[1].is_some())
                .collect::<Vec<bool>>(),
            (0..n)
                .map(|i| pass > 0 && arch_info[i].braced[0].is_some())
                .collect::<Vec<bool>>(),
        ];
        let reach_neg = [
            compute_arch_reach(
                &mut reader,
                ctx.mats,
                nodes,
                cell_index,
                anchors,
                vert_dist,
                continuity,
                &ortho[0],
                0,
                -1,
            ),
            compute_arch_reach(
                &mut reader,
                ctx.mats,
                nodes,
                cell_index,
                anchors,
                vert_dist,
                continuity,
                &ortho[1],
                1,
                -1,
            ),
        ];
        let reach_pos = [
            compute_arch_reach(
                &mut reader,
                ctx.mats,
                nodes,
                cell_index,
                anchors,
                vert_dist,
                continuity,
                &ortho[0],
                0,
                1,
            ),
            compute_arch_reach(
                &mut reader,
                ctx.mats,
                nodes,
                cell_index,
                anchors,
                vert_dist,
                continuity,
                &ortho[1],
                1,
                1,
            ),
        ];

        for i in 0..n {
            let c = nodes[i].0;
            if vert_dist[i] == u32::MAX {
                for ax in [0usize, 1] {
                    if arch_info[i].braced[ax].is_some() || !continuity[i].spans[ax] {
                        continue;
                    }
                    if let (Some(rl), Some(rr)) = (reach_neg[ax][i], reach_pos[ax][i])
                        && rl.abut_pos < c.0[ax]
                        && c.0[ax] < rr.abut_pos
                    {
                        let rise =
                            (i64::from(c.0[2]) - i64::from(rl.abut_z.max(rr.abut_z))).max(0) as u32;
                        arch_info[i].braced[ax] = Some((rl.abut_pos, rr.abut_pos, rise));
                    }
                }
            }
        }

        // Propagate curved-arch compression (`rise >= 1`) downward from crowns into haunches.
        let mut down_q: VecDeque<(usize, usize)> = VecDeque::new();
        for (i, info) in arch_info.iter().enumerate() {
            for ax in [0usize, 1] {
                if info.braced[ax].is_some_and(|(_, _, r)| r >= 1) {
                    down_q.push_back((i, ax));
                }
            }
        }
        while let Some((ui, ax)) = down_q.pop_front() {
            let Some((pos_l, pos_r, rise)) = arch_info[ui].braced[ax] else {
                continue;
            };
            let u = nodes[ui].0;
            for dz in [-1i32, 0i32] {
                let Some(nz) = u.0[2].checked_add(dz) else {
                    continue;
                };
                for d_ax in [-1i32, 0i32, 1i32] {
                    if dz == 0 && d_ax == 0 {
                        continue;
                    }
                    let Some(n_ax) = u.0[ax].checked_add(d_ax) else {
                        continue;
                    };
                    if !(pos_l < n_ax && n_ax < pos_r) {
                        continue;
                    }
                    let mut nb = u.0;
                    nb[ax] = n_ax;
                    nb[2] = nz;
                    let Some(&vi) = cell_index.get(&CellKey(CellCoord(nb))) else {
                        continue;
                    };
                    if d_ax != 0 && !can_cross_horiz(continuity, ui, vi, ax, d_ax) {
                        continue;
                    }
                    if d_ax == 0
                        && dz == -1
                        && !(continuity[ui].face_z_neg && continuity[vi].face_z_pos)
                    {
                        continue;
                    }
                    if vert_dist[vi] == u32::MAX
                        && continuity[vi].spans[ax]
                        && arch_info[vi].braced[ax].is_none()
                        && (reach_neg[ax][vi].is_some() || reach_pos[ax][vi].is_some())
                    {
                        arch_info[vi].braced[ax] = Some((pos_l, pos_r, rise));
                        down_q.push_back((vi, ax));
                    }
                }
            }
        }
    }
    arch_info
}

/// Evaluates concentrated horizontal arch thrust across summed per-plane station cross-sections.
/// A braced station whose minimum summed plane area is `0` fails decisively (`u16::MAX`) instead
/// of silently passing.
#[allow(
    clippy::too_many_arguments,
    reason = "internal load-graph evaluator writes thrust, utilization and axis slices in one pass"
)]
pub(super) fn evaluate_arch_thrust(
    ctx: &StressCtx<'_>,
    nodes: &[(CellCoord, CoarseCell)],
    arch_info: &[ArchCellInfo],
    self_weights: &[u64],
    lateral_thrust: &mut [[i64; 2]],
    thrust_util: &mut [u16],
    thrust_axis: &mut [u8],
    util: &mut [u16],
) {
    let mut reader = ChunkReader::new(ctx.map);
    for ax in [0usize, 1] {
        let other = 1 - ax;
        let mut strip_weight: BTreeMap<(i32, i32, i32), (u128, u32)> = BTreeMap::new();
        let mut stations: BTreeMap<(i32, i32, i32, i32), Vec<usize>> = BTreeMap::new();

        for (i, &(c, _)) in nodes.iter().enumerate() {
            let Some((pos_l, pos_r, rise)) = arch_info[i].braced[ax] else {
                continue;
            };
            if rise == 0 {
                continue;
            }
            let entry = strip_weight
                .entry((c.0[other], pos_l, pos_r))
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(u128::from(self_weights[i]));
            entry.1 = entry.1.max(rise);
            stations
                .entry((c.0[other], pos_l, pos_r, c.0[ax]))
                .or_default()
                .push(i);
        }

        for ((other_c, pos_l, pos_r, x_pos), col_indices) in stations {
            let Some(&(w_strip, max_rise)) = strip_weight.get(&(other_c, pos_l, pos_r)) else {
                continue;
            };
            if max_rise == 0 || w_strip == 0 {
                continue;
            }
            let span_cells = u128::from((i64::from(pos_r) - i64::from(pos_l)).max(1) as u64);
            let h_thrust = w_strip.saturating_mul(span_cells) / (8 * u128::from(max_rise));
            let sign: i64 = if i64::from(x_pos) * 2 < i64::from(pos_l) + i64::from(pos_r) {
                -1
            } else {
                1
            };

            let mut plane_area = [0u128; 8];
            let mut plane_cap = [0u128; 8];
            let mut per_cell_slices: Vec<(usize, [u32; 8])> = Vec::with_capacity(col_indices.len());
            for &i in &col_indices {
                let (c, cc) = nodes[i];
                let slices = if cc.solid == 512 {
                    [64u32; 8]
                } else {
                    brick_slice_areas(&mut reader, ctx.mats, c, ax)
                };
                let sigma_c = if ctx.mats.is_indestructible(cc.dominant) {
                    u16::MAX
                } else {
                    ctx.mats
                        .get(cc.dominant)
                        .map_or(1000u16, |m| m.compressive_strength)
                        .max(1)
                };
                for s in 0..8 {
                    let a = u128::from(slices[s]);
                    plane_area[s] += a;
                    plane_cap[s] =
                        plane_cap[s].saturating_add(a * u128::from(sigma_c) * THRUST_COMP_UNIT);
                }
                per_cell_slices.push((i, slices));
            }
            let min_s = (0..8)
                .min_by_key(|&s| (plane_cap[s], plane_area[s], s))
                .unwrap_or(0);
            let total_area = plane_area[min_s];
            let total_cap = plane_cap[min_s];
            if total_area == 0 || total_cap == 0 {
                for &i in &col_indices {
                    thrust_util[i] = u16::MAX;
                    thrust_axis[i] = ax as u8;
                    util[i] = u16::MAX;
                }
                continue;
            }
            let u_th = (h_thrust.saturating_mul(1000) / total_cap).min(65535) as u16;
            for (i, slices) in per_cell_slices {
                let area = slices[min_s];
                if area == 0 {
                    continue;
                }
                let share =
                    ((h_thrust * u128::from(area)) / total_area).min(i64::MAX as u128) as i64;
                lateral_thrust[i][ax] = share.saturating_mul(sign);
                if u_th > thrust_util[i] {
                    thrust_util[i] = u_th;
                    thrust_axis[i] = ax as u8;
                }
                util[i] = util[i].max(u_th);
            }
        }
    }
}

/// Solid voxel counts across the `8` planes perpendicular to `axis` (`0 = X`, `1 = Y`) inside `cell`.
fn brick_slice_areas(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    cell: CellCoord,
    axis: usize,
) -> [u32; 8] {
    let Ok(brick) = reader.brick(cell) else {
        return [0; 8];
    };
    match brick {
        Brick::Uniform(AIR) => [0; 8],
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                [0; 8]
            } else {
                [64; 8]
            }
        }
        Brick::Full(p) => {
            let mut v = [AIR; BRICK_VOXELS];
            p.decode(&mut v);
            let mut counts = [0u32; 8];
            for (idx, &m) in v.iter().enumerate() {
                if m == AIR || mats.is_liquid(m) {
                    continue;
                }
                let coord = if axis == 0 { idx & 7 } else { (idx >> 3) & 7 };
                counts[coord] += 1;
            }
            counts
        }
    }
}

/// Solid voxel counts across X and Y `8`-plane slices plus bottom/top Z-face presence inside
/// `cell` in one brick decode.
fn brick_xy_slices_and_z_faces(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    cell: CellCoord,
) -> ([u32; 8], [u32; 8], bool, bool) {
    let Ok(brick) = reader.brick(cell) else {
        return ([0; 8], [0; 8], false, false);
    };
    match brick {
        Brick::Uniform(AIR) => ([0; 8], [0; 8], false, false),
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                ([0; 8], [0; 8], false, false)
            } else {
                ([64; 8], [64; 8], true, true)
            }
        }
        Brick::Full(p) => {
            let mut v = [AIR; BRICK_VOXELS];
            p.decode(&mut v);
            let mut cx = [0u32; 8];
            let mut cy = [0u32; 8];
            let (mut z_neg, mut z_pos) = (false, false);
            for (idx, &m) in v.iter().enumerate() {
                if m == AIR || mats.is_liquid(m) {
                    continue;
                }
                cx[idx & 7] += 1;
                cy[(idx >> 3) & 7] += 1;
                let lz = idx >> 6;
                if lz == 0 {
                    z_neg = true;
                } else if lz == 7 {
                    z_pos = true;
                }
            }
            (cx, cy, z_neg, z_pos)
        }
    }
}
