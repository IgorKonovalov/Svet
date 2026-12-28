//! Partial-brick voxel-hinge structural failure for tree felling wedges and notched vertical
//! piers (ADR-0139, Plan 0197 Phase 1).

use std::collections::{BTreeSet, VecDeque};

use crate::brick::Brick;
use crate::coarse::{CellCoord, CoarseCell};
use crate::coords::{BRICK_EDGE, BRICK_VOXELS};
use crate::edit::{EditOp, Mode};
use crate::fixed::{FIXED_ONE, Fixed3};
use crate::material::{AIR, MaterialId, MaterialTable};
use crate::store::ChunkReader;
use crate::support::{CellKey, CellSet, Seen, neighbors};

use super::{
    MAX_HINGE_WINDOW_AXIS, STRESS_DENOM, ShearFailure, StressCtx, is_ductile_material, seam_seed,
    sweep_fringe_cells,
};

#[derive(Clone, Debug)]
struct HingeSlice {
    lz: usize,
    area: usize,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    cx: i32,
    cy: i32,
    thickness: u32,
    strength_sum: u128,
    wood_voxels: usize,
    voxels: Vec<(usize, usize)>,
}

impl StressCtx<'_> {
    /// Part B: scans edit-touched partial bricks (`0 < solid < 512`) for narrowed trunk/pier
    /// voxel hinges whose isolated upper body overloads the remaining cross-section (ADR-0139).
    pub(super) fn find_voxel_hinge_shears(
        &mut self,
        changed: &[CellCoord],
        max_shears: usize,
        out: &mut Vec<ShearFailure>,
    ) {
        let mut changed_set = CellSet::default();
        let mut partial_by_z: Vec<(i32, CellCoord)> = Vec::new();
        for &c in changed {
            changed_set.insert(CellKey(c));
            let Seen::Cell(cc) = self.cells.get(c, 1, self.mats, &mut self.reader) else {
                continue;
            };
            if cc.solid > 0 && cc.solid < 512 && !self.mats.is_indestructible(cc.dominant) {
                partial_by_z.push((c.0[2], c));
            }
        }
        // Also collect adjacent thin-sliver partial bricks (`solid <= 128`, e.g. a `3 x 3` stone
        // needle left beside a blast box) separately so they never bloat a trunk group's XY span.
        let mut adj_slivers: Vec<CellCoord> = Vec::new();
        for &c in changed {
            for nb in neighbors(c) {
                if changed_set.contains(&CellKey(nb)) {
                    continue;
                }
                let Seen::Cell(cc) = self.cells.get(nb, 1, self.mats, &mut self.reader) else {
                    continue;
                };
                if cc.solid > 0 && cc.solid <= 128 && !self.mats.is_indestructible(cc.dominant) {
                    adj_slivers.push(nb);
                }
            }
        }
        adj_slivers.sort_unstable();
        adj_slivers.dedup();
        if partial_by_z.is_empty() && adj_slivers.is_empty() {
            return;
        }
        partial_by_z.sort_unstable();
        partial_by_z.dedup();

        // Exclude cells already detached by a Part A cantilever failure.
        let mut claimed = CellSet::default();
        for f in out.iter() {
            for &c in &f.cells {
                claimed.insert(CellKey(c));
            }
        }

        let mut i = 0;
        while i < partial_by_z.len() && out.len() < max_shears {
            let cz = partial_by_z[i].0;
            let mut j = i + 1;
            while j < partial_by_z.len() && partial_by_z[j].0 == cz {
                j += 1;
            }
            let slice_cells: Vec<CellCoord> = partial_by_z[i..j].iter().map(|&(_, c)| c).collect();
            i = j;

            for group in cluster_xy_cells(&slice_cells) {
                if out.len() >= max_shears {
                    break;
                }
                if group.iter().any(|c| claimed.contains(&CellKey(*c))) {
                    continue;
                }
                if let Some(failure) = self.check_hinge_group(cz, &group) {
                    for &c in &failure.cells {
                        claimed.insert(CellKey(c));
                    }
                    out.push(failure);
                }
            }
        }

        for c in adj_slivers {
            if out.len() >= max_shears {
                break;
            }
            if claimed.contains(&CellKey(c)) {
                continue;
            }
            if let Some(failure) = self.check_hinge_group(c.0[2], &[c]) {
                for &fc in &failure.cells {
                    claimed.insert(CellKey(fc));
                }
                out.push(failure);
            }
        }
    }

    fn check_hinge_group(&mut self, cz: i32, group: &[CellCoord]) -> Option<ShearFailure> {
        let mut cx_lo = i32::MAX;
        let mut cx_hi = i32::MIN;
        let mut cy_lo = i32::MAX;
        let mut cy_hi = i32::MIN;
        for &c in group {
            cx_lo = cx_lo.min(c.0[0]);
            cx_hi = cx_hi.max(c.0[0]);
            cy_lo = cy_lo.min(c.0[1]);
            cy_hi = cy_hi.max(c.0[1]);
        }
        // Expand by 1 cell around the edited group so a full trunk/pier cross-section fits inside
        // the window; skip huge horizontal edits (floors/long walls) and extreme coordinate edges.
        let wx0 = cx_lo.checked_sub(1)?;
        let wx1 = cx_hi.checked_add(1)?;
        let wy0 = cy_lo.checked_sub(1)?;
        let wy1 = cy_hi.checked_add(1)?;
        let cw = wx1.checked_sub(wx0)?.checked_add(1)?;
        let ch = wy1.checked_sub(wy0)?.checked_add(1)?;
        if cw > MAX_HINGE_WINDOW_AXIS || ch > MAX_HINGE_WINDOW_AXIS {
            return None;
        }
        let vx0 = wx0.checked_mul(BRICK_EDGE)?;
        let vy0 = wy0.checked_mul(BRICK_EDGE)?;
        let vz0 = cz.checked_mul(BRICK_EDGE)?;
        let nx = (cw * BRICK_EDGE) as usize;
        let ny = (ch * BRICK_EDGE) as usize;
        // 3 brick layers vertically (`cz - 1`, `cz`, `cz + 1`) so every slice in `cz` (`lz = 8..16`)
        // can verify both its rooted base directly below (`lz - 1`) and intact trunk above.
        let nz = (3 * BRICK_EDGE) as usize;

        let mut grid_mat = vec![AIR; nx * ny * nz];
        let mut reader = ChunkReader::new(self.map);
        for dz_c in -1..=1i32 {
            let z_cell = cz + dz_c;
            for cy in wy0..=wy1 {
                for cx in wx0..=wx1 {
                    let cc = CellCoord([cx, cy, z_cell]);
                    let Ok(brick) = reader.brick(cc) else {
                        continue;
                    };
                    let bx = ((cx - wx0) * BRICK_EDGE) as usize;
                    let by = ((cy - wy0) * BRICK_EDGE) as usize;
                    let bz = ((dz_c + 1) * BRICK_EDGE) as usize;
                    fill_window_brick(&mut grid_mat, (nx, ny), (bx, by, bz), brick, self.mats);
                }
            }
        }
        self.steps += (cw * ch * 3) as u64;

        let mut edited_xy = BTreeSet::new();
        for &c in group {
            edited_xy.insert((c.0[0], c.0[1]));
        }

        // Scan each z layer in `cz` (`lz in 0..8`, stored at grid z = `8 + lz`) for isolated
        // narrowed hinge cross-sections resting on a solid base directly below.
        let mut best_area = usize::MAX;
        let mut candidates: Vec<HingeSlice> = Vec::new();
        for lz in 0..8usize {
            let Some(slice) = analyze_hinge_slice(
                &grid_mat,
                (nx, ny, nz),
                (vx0, vy0, vz0),
                lz,
                &edited_xy,
                self.mats,
            ) else {
                continue;
            };
            if slice.area < best_area {
                best_area = slice.area;
                candidates.clear();
                candidates.push(slice);
            } else if slice.area == best_area {
                candidates.push(slice);
            }
        }
        if candidates.is_empty() {
            return None;
        }
        // For a uniform-width slender sliver starting at the base of the brick (`lz == 0`), snap
        // flush at its base (`candidates[0]`) so no stub remains; for a carved felling notch, pick
        // the upper-middle slice so `z = 4..6` snaps at `z = 5` and leaves `z = 0..4` untouched.
        let hinge = if candidates[0].lz == 0 && candidates.len() >= 6 && candidates[0].area <= 16 {
            candidates[0].clone()
        } else {
            candidates[candidates.len() / 2].clone()
        };
        let z_h = vz0 + hinge.lz as i32;

        // Trace 6-connected upper voxels inside `cz`..=`cz+1` strictly at `z > z_h` starting from
        // the voxels directly on `z_h + 1` above `hinge.voxels`.
        let trace =
            trace_upper_from_hinge(&grid_mat, (nx, ny, nz), (vx0, vy0, vz0), &hinge, self.mats);
        if trace.4 == 0 && trace.1.is_empty() {
            return None;
        }
        self.evaluate_hinge_upper(cz, vx0, vy0, z_h, &hinge, trace)
    }

    fn evaluate_hinge_upper(
        &mut self,
        cz: i32,
        vx0: i32,
        vy0: i32,
        z_h: i32,
        hinge: &HingeSlice,
        trace: UpperTrace,
    ) -> Option<ShearFailure> {
        let (split_cz_cells, upper_seeds, split_weight, split_xy_sum, _, top_local_z) = trace;

        // Flood upward in `CoarseGrid` from `upper_seeds` (at `cz + 1`), blocking downward
        // crossings only through the hinge's own `cz` cells so neighboring walls/piers remain
        // reachable as alternate anchors.
        let solid_min = self.params.support.solid_min;
        let cap = usize::try_from(self.params.support.max_region).unwrap_or(usize::MAX);
        let mut upper_set = CellSet::default();
        let mut upper_core: Vec<(CellCoord, CoarseCell)> = Vec::new();
        let mut q: VecDeque<CellCoord> = VecDeque::new();
        let mut blocked_below = CellSet::default();
        for &(lx, ly) in &hinge.voxels {
            let hcx = (vx0 + lx as i32).div_euclid(BRICK_EDGE);
            let hcy = (vy0 + ly as i32).div_euclid(BRICK_EDGE);
            blocked_below.insert(CellKey(CellCoord([hcx, hcy, cz])));
        }
        for &sc in &split_cz_cells {
            blocked_below.insert(CellKey(sc));
        }

        let min_solid = if hinge.area <= 16 { 1 } else { solid_min };
        for seed in upper_seeds {
            let Seen::Cell(sc) = self.cells.get(seed, min_solid, self.mats, &mut self.reader)
            else {
                return None;
            };
            if sc.solid < min_solid {
                continue;
            }
            if self.rules.holds(seed, sc) {
                return None;
            }
            if upper_set.insert(CellKey(seed)) {
                upper_core.push((seed, sc));
                q.push_back(seed);
            }
        }

        while let Some(u) = q.pop_front() {
            for n in neighbors(u) {
                let key = CellKey(n);
                if upper_set.contains(&key) || blocked_below.contains(&key) {
                    continue;
                }
                let Seen::Cell(nc) = self.cells.get(n, min_solid, self.mats, &mut self.reader)
                else {
                    return None;
                };
                if nc.solid < min_solid {
                    continue;
                }
                if self.rules.holds(n, nc) {
                    return None;
                }
                upper_set.insert(key);
                upper_core.push((n, nc));
                if upper_core.len() > cap {
                    return None;
                }
                q.push_back(n);
            }
        }
        self.steps += upper_core.len() as u64;

        // Sweep `< solid_min` canopy/spire fringe bricks attached to the upper body (excluding
        // `blocked_below` so ground/stump fringe stays untouched!).
        let mut upper_cells: Vec<CellCoord> = upper_core.iter().map(|&(c, _)| c).collect();
        let swept = sweep_fringe_cells(
            &mut self.cells,
            self.mats,
            &mut self.reader,
            &self.rules,
            &self.params.support,
            &upper_cells,
            &blocked_below,
            &CellSet::default(),
            &CellSet::default(),
            &mut self.steps,
        );

        // Accumulate total weight, centroid and height of the isolated upper body (`z > z_h`).
        let mut total_w: u128 = split_weight;
        let mut sum_wx: i128 = split_xy_sum[0];
        let mut sum_wy: i128 = split_xy_sum[1];
        let mut max_z: i32 = top_local_z;
        for &(c, cc) in &upper_core {
            let w = self.cell_weight(cc);
            total_w = total_w.saturating_add(w);
            let cx_v = i128::from(c.0[0]) * i128::from(BRICK_EDGE) + 4;
            let cy_v = i128::from(c.0[1]) * i128::from(BRICK_EDGE) + 4;
            sum_wx = sum_wx.saturating_add(i128::try_from(w).unwrap_or(i128::MAX) * cx_v);
            sum_wy = sum_wy.saturating_add(i128::try_from(w).unwrap_or(i128::MAX) * cy_v);
            max_z = max_z.max(c.0[2] * BRICK_EDGE + BRICK_EDGE - 1);
        }
        for &c in &swept {
            if let Seen::Cell(cc) = self.cells.get(c, 1, self.mats, &mut self.reader) {
                let w = self.cell_weight(cc);
                total_w = total_w.saturating_add(w);
                let cx_v = i128::from(c.0[0]) * i128::from(BRICK_EDGE) + 4;
                let cy_v = i128::from(c.0[1]) * i128::from(BRICK_EDGE) + 4;
                sum_wx = sum_wx.saturating_add(i128::try_from(w).unwrap_or(i128::MAX) * cx_v);
                sum_wy = sum_wy.saturating_add(i128::try_from(w).unwrap_or(i128::MAX) * cy_v);
                max_z = max_z.max(c.0[2] * BRICK_EDGE + BRICK_EDGE - 1);
            }
        }
        if total_w == 0 || hinge.strength_sum == 0 {
            return None;
        }

        let w_i128 = i128::try_from(total_w).unwrap_or(i128::MAX).max(1);
        let com_x = sum_wx / w_i128;
        let com_y = sum_wy / w_i128;
        let ecc = ((com_x - i128::from(hinge.cx)).abs() + (com_y - i128::from(hinge.cy)).abs())
            .clamp(0, 1024) as u128;
        let height_above = u128::from((max_z - z_h).max(1) as u32);
        let wood_prop = hinge.wood_voxels * 2 >= hinge.area;
        let slender_brittle_sliver =
            !wood_prop && hinge.area <= 16 && height_above >= 4 * u128::from(hinge.thickness);
        let e_eff = if slender_brittle_sliver {
            ecc.max(1).saturating_add(
                height_above.saturating_mul(height_above) / u128::from(hinge.thickness).max(1),
            )
        } else {
            ecc.max(1) + height_above / 32
        };
        let m_hinge = total_w.saturating_mul(e_eff);
        let r_hinge = hinge
            .strength_sum
            .saturating_mul(u128::from(hinge.thickness));
        let slice_denom = 8 * STRESS_DENOM;

        let bend_fail = m_hinge.saturating_mul(u128::from(self.params.bend_scale))
            > r_hinge.saturating_mul(slice_denom);
        let shear_fail = total_w.saturating_mul(u128::from(self.params.shear_scale))
            > hinge.strength_sum.saturating_mul(slice_denom);
        if !bend_fail && !shear_fail {
            return None;
        }

        // Include split `cz` bricks holding upper voxels above `z_h` when `z_h` is not the top
        // voxel of `cz`, so `Op::Detach` detaches the base layers `z_h + 1 .. cz * 8 + 8` too
        // while `retain_isolated_component_if_split` leaves the rooted stump `<= z_h - 1` intact.
        upper_cells.extend(swept);
        if hinge.lz < 7 {
            upper_cells.extend(split_cz_cells);
        }
        upper_cells.sort_unstable();
        upper_cells.dedup();
        if upper_cells.is_empty() {
            return None;
        }

        let lo = [hinge.min_x, hinge.min_y, z_h];
        let hi = [hinge.max_x + 1, hinge.max_y + 1, z_h + 1];
        let seed = seam_seed(lo, hi);
        let seam = EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Carve,
        )
        .with_ragged(seed);

        Some(ShearFailure {
            seam,
            cells: upper_cells,
            wood_prop,
        })
    }
}

fn fill_window_brick(
    grid: &mut [MaterialId],
    (nx, ny): (usize, usize),
    (bx, by, bz): (usize, usize, usize),
    brick: &Brick,
    mats: &MaterialTable,
) {
    match brick {
        Brick::Uniform(AIR) => {}
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                return;
            }
            for lz in 0..8 {
                let z_off = (bz + lz) * nx * ny;
                for ly in 0..8 {
                    let y_off = z_off + (by + ly) * nx + bx;
                    grid[y_off..y_off + 8].fill(*m);
                }
            }
        }
        Brick::Full(p) => {
            let mut v = [AIR; BRICK_VOXELS];
            p.decode(&mut v);
            for (idx, &m) in v.iter().enumerate() {
                if m == AIR || mats.is_liquid(m) {
                    continue;
                }
                let lx = idx & 7;
                let ly = (idx >> 3) & 7;
                let lz = idx >> 6;
                grid[(bz + lz) * nx * ny + (by + ly) * nx + (bx + lx)] = m;
            }
        }
    }
}

fn analyze_hinge_slice(
    grid: &[MaterialId],
    (nx, ny, nz): (usize, usize, usize),
    (vx0, vy0, _vz0): (i32, i32, i32),
    lz: usize,
    edited_xy: &BTreeSet<(i32, i32)>,
    mats: &MaterialTable,
) -> Option<HingeSlice> {
    let gz = lz + 8;
    let plane = &grid[gz * nx * ny..(gz + 1) * nx * ny];
    let below_plane = &grid[(gz - 1) * nx * ny..gz * nx * ny];
    let mut visited = vec![false; nx * ny];
    let mut best: Option<HingeSlice> = None;

    for y in 1..ny - 1 {
        for x in 1..nx - 1 {
            let idx = y * nx + x;
            if visited[idx] || plane[idx] == AIR {
                continue;
            }
            let mut comp = vec![(x, y)];
            visited[idx] = true;
            let mut head = 0;
            let mut touches_border = false;
            let mut has_indestructible = false;
            let mut touches_edited = false;
            let mut min_lx = x;
            let mut max_lx = x;
            let mut min_ly = y;
            let mut max_ly = y;
            let mut sum_x: i64 = 0;
            let mut sum_y: i64 = 0;
            let mut strength_sum: u128 = 0;
            let mut wood_voxels = 0usize;

            while head < comp.len() {
                let (ux, uy) = comp[head];
                head += 1;
                if ux == 0 || ux + 1 == nx || uy == 0 || uy + 1 == ny {
                    touches_border = true;
                }
                let m = plane[uy * nx + ux];
                if mats.is_indestructible(m) {
                    has_indestructible = true;
                }
                let row = mats.get(m);
                let s = row.map_or(250u16, |r| r.tensile_strength).max(1);
                strength_sum = strength_sum.saturating_add(u128::from(s));
                if row.is_some_and(is_ductile_material) {
                    wood_voxels += 1;
                }
                let gcx = (vx0 + ux as i32).div_euclid(BRICK_EDGE);
                let gcy = (vy0 + uy as i32).div_euclid(BRICK_EDGE);
                if edited_xy.contains(&(gcx, gcy)) {
                    touches_edited = true;
                }
                min_lx = min_lx.min(ux);
                max_lx = max_lx.max(ux);
                min_ly = min_ly.min(uy);
                max_ly = max_ly.max(uy);
                sum_x += i64::from(vx0) + ux as i64;
                sum_y += i64::from(vy0) + uy as i64;

                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nx_i = ux as isize + dx;
                    let ny_i = uy as isize + dy;
                    if nx_i < 0 || ny_i < 0 {
                        continue;
                    }
                    let (vx, vy) = (nx_i as usize, ny_i as usize);
                    if vx >= nx || vy >= ny {
                        continue;
                    }
                    let nidx = vy * nx + vx;
                    if !visited[nidx] && plane[nidx] != AIR {
                        visited[nidx] = true;
                        comp.push((vx, vy));
                    }
                }
            }

            if touches_border || has_indestructible || !touches_edited {
                continue;
            }
            // A vertical trunk/pier hinge rests directly on solid stump/base voxels beneath it
            // (`gz - 1`); an overhanging vault underside or thin sloping rib has mostly air below.
            let supported_below = comp
                .iter()
                .filter(|&&(ux, uy)| below_plane[uy * nx + ux] != AIR)
                .count();
            if supported_below * 2 < comp.len() {
                continue;
            }
            let area = comp.len();
            // Measure intact reference cross-section connected above this component (`gz+1..=gz+8`).
            let ref_area = max_connected_slice_above(grid, (nx, ny, nz), gz, &comp);
            if ref_area == 0 {
                continue;
            }
            // Require genuine narrowing (> 40% carved away) or a very thin sliver (<= 16 voxels).
            if area * 10 > ref_area * 6 && area > 16 {
                continue;
            }
            let span_x = (max_lx - min_lx + 1) as u32;
            let span_y = (max_ly - min_ly + 1) as u32;
            let cand = HingeSlice {
                lz,
                area,
                min_x: vx0 + min_lx as i32,
                max_x: vx0 + max_lx as i32,
                min_y: vy0 + min_ly as i32,
                max_y: vy0 + max_ly as i32,
                cx: (sum_x / area as i64) as i32,
                cy: (sum_y / area as i64) as i32,
                thickness: span_x.min(span_y).max(1),
                strength_sum,
                wood_voxels,
                voxels: comp,
            };
            if best.as_ref().is_none_or(|b| cand.area < b.area) {
                best = Some(cand);
            }
        }
    }
    best
}

/// Returns the maximum 2D cross-section area across `lz + 1 ..= (lz + 8).min(nz - 1)` of voxels
/// 6-connected upward from `base_xy` on layer `lz` without touching the window border.
fn max_connected_slice_above(
    grid: &[MaterialId],
    (nx, ny, nz): (usize, usize, usize),
    lz: usize,
    base_xy: &[(usize, usize)],
) -> usize {
    let mut visited = vec![false; nx * ny * nz];
    let mut q: VecDeque<(usize, usize, usize)> = VecDeque::new();
    let max_z = (lz + 8).min(nz - 1);
    if lz + 1 > max_z {
        return 0;
    }
    for &(x, y) in base_xy {
        let idx = (lz + 1) * nx * ny + y * nx + x;
        if grid[idx] != AIR && !visited[idx] {
            visited[idx] = true;
            q.push_back((x, y, lz + 1));
        }
    }
    let mut per_layer = [0usize; 24];
    let mut border_layer = [false; 24];
    while let Some((x, y, z)) = q.pop_front() {
        per_layer[z] += 1;
        if x == 0 || x + 1 == nx || y == 0 || y + 1 == ny {
            border_layer[z] = true;
        }
        for (dx, dy, dz) in [
            (-1isize, 0isize, 0isize),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, 1),
        ] {
            let (tx, ty, tz) = (x as isize + dx, y as isize + dy, z as isize + dz);
            if tx < 0 || ty < 0 || tz < (lz + 1) as isize || tz > max_z as isize {
                continue;
            }
            let (ux, uy, uz) = (tx as usize, ty as usize, tz as usize);
            if ux >= nx || uy >= ny {
                continue;
            }
            let idx = uz * nx * ny + uy * nx + ux;
            if !visited[idx] && grid[idx] != AIR {
                visited[idx] = true;
                q.push_back((ux, uy, uz));
            }
        }
    }
    ((lz + 1)..=max_z)
        .filter(|&z| !border_layer[z])
        .map(|z| per_layer[z])
        .max()
        .unwrap_or(0)
}

type UpperTrace = (Vec<CellCoord>, Vec<CellCoord>, u128, [i128; 2], usize, i32);

/// Floods 6-connected voxels strictly above `hinge.lz` inside the `3`-brick-tall local window
/// (`lz + 9 .. nz`), returning `(split_cz_cells, upper_cz1_seeds, split_weight, split_xy_sum,
/// split_vox_count, max_world_z)`.
fn trace_upper_from_hinge(
    grid: &[MaterialId],
    (nx, ny, nz): (usize, usize, usize),
    (vx0, vy0, vz0): (i32, i32, i32),
    hinge: &HingeSlice,
    mats: &MaterialTable,
) -> UpperTrace {
    let z_start = hinge.lz + 9;
    if z_start >= nz {
        return (Vec::new(), Vec::new(), 0, [0, 0], 0, vz0 + hinge.lz as i32);
    }
    let mut visited = vec![false; nx * ny * nz];
    let mut q: VecDeque<(usize, usize, usize)> = VecDeque::new();
    for &(x, y) in &hinge.voxels {
        let idx = z_start * nx * ny + y * nx + x;
        if grid[idx] != AIR && !visited[idx] {
            visited[idx] = true;
            q.push_back((x, y, z_start));
        }
    }
    let mut split_cz = BTreeSet::new();
    let mut upper_seeds = BTreeSet::new();
    let mut split_weight: u128 = 0;
    let mut split_xy_sum = [0i128; 2];
    let mut split_vox_count = 0usize;
    let mut top_z = vz0 + hinge.lz as i32;

    while let Some((x, y, z)) = q.pop_front() {
        let wx = vx0 + x as i32;
        let wy = vy0 + y as i32;
        let wz = vz0 + (z as i32 - 8);
        top_z = top_z.max(wz);
        let cell = CellCoord([
            wx.div_euclid(BRICK_EDGE),
            wy.div_euclid(BRICK_EDGE),
            wz.div_euclid(BRICK_EDGE),
        ]);
        if z < 16 {
            split_cz.insert(cell);
            let m = grid[z * nx * ny + y * nx + x];
            let d = mats.get(m).map_or(1000u16, |r| r.density).max(1);
            split_weight = split_weight.saturating_add(u128::from(d));
            split_xy_sum[0] += i128::from(d) * i128::from(wx);
            split_xy_sum[1] += i128::from(d) * i128::from(wy);
            split_vox_count += 1;
        } else {
            upper_seeds.insert(cell);
        }
        for (dx, dy, dz) in [
            (-1isize, 0isize, 0isize),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ] {
            let (tx, ty, tz) = (x as isize + dx, y as isize + dy, z as isize + dz);
            if tx < 0 || ty < 0 || tz < z_start as isize || tz >= nz as isize {
                continue;
            }
            let (ux, uy, uz) = (tx as usize, ty as usize, tz as usize);
            if ux >= nx || uy >= ny {
                continue;
            }
            let idx = uz * nx * ny + uy * nx + ux;
            if !visited[idx] && grid[idx] != AIR {
                visited[idx] = true;
                q.push_back((ux, uy, uz));
            }
        }
    }

    (
        split_cz.into_iter().collect(),
        upper_seeds.into_iter().collect(),
        split_weight,
        split_xy_sum,
        split_vox_count,
        top_z,
    )
}

/// Clusters partial cells at the same `z` within Chebyshev XY distance `<= 2` into trunk/pier
/// hinge candidate groups.
fn cluster_xy_cells(cells: &[CellCoord]) -> Vec<Vec<CellCoord>> {
    let mut visited = vec![false; cells.len()];
    let mut groups = Vec::new();
    for i in 0..cells.len() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let mut group = vec![cells[i]];
        let mut head = 0;
        while head < group.len() {
            let cur = group[head];
            head += 1;
            for j in 0..cells.len() {
                if visited[j] {
                    continue;
                }
                let dx = (cells[j].0[0] - cur.0[0]).abs();
                let dy = (cells[j].0[1] - cur.0[1]).abs();
                if dx <= 2 && dy <= 2 {
                    visited[j] = true;
                    group.push(cells[j]);
                }
            }
        }
        group.sort_unstable();
        groups.push(group);
    }
    groups
}

/// Minimum cross-sectional solid voxel count across the `8` planes perpendicular to `axis` inside
/// brick `cell`.
pub(super) fn brick_min_slice_area(
    reader: &mut ChunkReader<'_>,
    mats: &MaterialTable,
    cell: CellCoord,
    axis: usize,
) -> u32 {
    let Ok(brick) = reader.brick(cell) else {
        return 0;
    };
    match brick {
        Brick::Uniform(AIR) => 0,
        Brick::Uniform(m) => {
            if mats.is_liquid(*m) {
                0
            } else {
                64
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
                let coord = match axis {
                    0 => idx & 7,
                    1 => (idx >> 3) & 7,
                    _ => idx >> 6,
                };
                counts[coord] += 1;
            }
            let min_all = counts.into_iter().min().unwrap_or(0);
            if min_all > 0 || axis < 2 {
                min_all
            } else {
                counts.into_iter().filter(|&c| c > 0).min().unwrap_or(0)
            }
        }
    }
}
