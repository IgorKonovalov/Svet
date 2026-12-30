//! Constitutive load-graph [`ShearFailure`] emitters and 26-connected fracture-neck helpers
//! extracted from `stress.rs` (ADR-0139, ADR-0144).

use super::*;

/// Emits up to `max_shears` constitutive [`ShearFailure`]s (pier crush, arch keystone-neck crush,
/// flat-span cavern cave-in, and tensile cantilever shear) from one solved `LoadAnalysis`.
pub(super) fn emit_load_graph_failures(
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
pub(crate) fn connected_cell_patches_26(cells: &[CellCoord], set: &CellSet) -> Vec<Vec<CellCoord>> {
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
