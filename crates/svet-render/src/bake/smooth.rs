//! Edge-preserving 3D bilateral sky visibility and chromatic tint smoothing over one chunk block
//! (Plan 0155 Phases 4 & 4b, Plan 0176, ADR-0131). Pure CPU.

use super::*;

struct SmoothGrid<'a> {
    grid: usize,
    sigma_y: f32,
    cell_idx: &'a [u32],
    vals: &'a [[f32; 6]],
    masks: &'a [u8],
}

struct SmoothRgbGrid<'a> {
    grid: usize,
    sigma_y: f32,
    cell_idx: &'a [u32],
    vals: &'a [[[f32; 3]; 6]],
    masks: &'a [u8],
}

/// Variance-stabilized scalar sky intensity `sqrt((r + g + b) / 3)` used for bilateral
/// edge-stopping weights on glazed chunks: invariant across equal-energy hue splits (red vs blue
/// rays hitting the same stained-glass mosaic) while preserving sharp doorway/shadow edges.
fn sky_intensity_sqrt(c: [f32; 3]) -> f32 {
    ((c[0] + c[1] + c[2]) / 3.0).max(0.0).sqrt()
}

/// Bilateral 3x3x3 smooth for one cell's six sky visibilities in `sqrt(v)` space (coplanar and
/// 1-cell diagonally stepped vault/arch neighbors; skips directly stacked parallel walls).
fn smooth_sky_cell(g: &SmoothGrid<'_>, c: [usize; 3], mask: u8, yc_all: [f32; 6]) -> [f32; 6] {
    let flat = |p: [usize; 3]| p[0] + g.grid * (p[1] + g.grid * p[2]);
    let mut out = yc_all;
    for (f, out_y) in out.iter_mut().enumerate() {
        if (mask >> f) & 1 == 0 {
            continue;
        }
        let yc = yc_all[f];
        let axis = f / 2;
        let ta = (axis + 1) % 3;
        let tb = (axis + 2) % 3;
        let mut sum = 0.0f32;
        let mut w_sum = 0.0f32;
        for dn in -1i32..=1 {
            for db in -1i32..=1 {
                for da in -1i32..=1 {
                    let manh = da.abs() + db.abs();
                    if dn != 0 && manh == 0 {
                        continue;
                    }
                    let mut nc = [c[0] as i32, c[1] as i32, c[2] as i32];
                    nc[axis] += dn;
                    nc[ta] += da;
                    nc[tb] += db;
                    if nc.iter().any(|&v| v < 0 || v >= g.grid as i32) {
                        continue;
                    }
                    let nid = g.cell_idx[flat([nc[0] as usize, nc[1] as usize, nc[2] as usize])];
                    if nid == u32::MAX || (g.masks[nid as usize] >> f) & 1 == 0 {
                        continue;
                    }
                    let yn = g.vals[nid as usize][f];
                    let spatial = match (dn == 0, manh) {
                        (true, 0) => 1.0f32,
                        (true, 1) => 0.7,
                        (true, _) => 0.45,
                        (false, 1) => 0.35,
                        (false, _) => 0.2,
                    };
                    let diff = (yn - yc) / g.sigma_y;
                    let w = spatial * (-diff * diff).exp();
                    sum += w * yn;
                    w_sum += w;
                }
            }
        }
        *out_y = if w_sum > 0.0 { sum / w_sum } else { yc };
    }
    out
}

/// Intensity-guided bilateral 3x3x3 smooth for one glazed cell's six linear RGB sky
/// transmittances (`peak * tint`): averages linear RGB to conserve energy across hue mixtures
/// while gating weights by `sky_intensity_sqrt` so stained-glass mosaic noise smooths out
/// without blurring sharp doorway or shadow edges (ADR-0131).
fn smooth_sky_cell_rgb(
    g: &SmoothRgbGrid<'_>,
    c: [usize; 3],
    mask: u8,
    rgb_all: [[f32; 3]; 6],
) -> [[f32; 3]; 6] {
    let flat = |p: [usize; 3]| p[0] + g.grid * (p[1] + g.grid * p[2]);
    let mut out = rgb_all;
    for (f, out_rgb) in out.iter_mut().enumerate() {
        if (mask >> f) & 1 == 0 {
            continue;
        }
        let rgb_c = rgb_all[f];
        let yc = sky_intensity_sqrt(rgb_c);
        let axis = f / 2;
        let ta = (axis + 1) % 3;
        let tb = (axis + 2) % 3;
        let mut sum = [0.0f32; 3];
        let mut w_sum = 0.0f32;
        for dn in -1i32..=1 {
            for db in -1i32..=1 {
                for da in -1i32..=1 {
                    let manh = da.abs() + db.abs();
                    if dn != 0 && manh == 0 {
                        continue;
                    }
                    let mut nc = [c[0] as i32, c[1] as i32, c[2] as i32];
                    nc[axis] += dn;
                    nc[ta] += da;
                    nc[tb] += db;
                    if nc.iter().any(|&v| v < 0 || v >= g.grid as i32) {
                        continue;
                    }
                    let nid = g.cell_idx[flat([nc[0] as usize, nc[1] as usize, nc[2] as usize])];
                    if nid == u32::MAX || (g.masks[nid as usize] >> f) & 1 == 0 {
                        continue;
                    }
                    let rgb_n = g.vals[nid as usize][f];
                    let yn = sky_intensity_sqrt(rgb_n);
                    let spatial = match (dn == 0, manh) {
                        (true, 0) => 1.0f32,
                        (true, 1) => 0.85,
                        (true, _) => 0.65,
                        (false, 1) => 0.40,
                        (false, _) => 0.25,
                    };
                    let diff = (yn - yc) / g.sigma_y;
                    let w = spatial * (-diff * diff).exp();
                    for k in 0..3 {
                        sum[k] += w * rgb_n[k];
                    }
                    w_sum += w;
                }
            }
        }
        *out_rgb = if w_sum > 0.0 {
            sum.map(|s| s / w_sum)
        } else {
            rgb_c
        };
    }
    out
}

/// Holds indexed baked-sky cells for one chunk block during [`smooth_block_sky`].
struct SmoothIndex {
    grid: usize,
    cell_idx: Vec<u32>,
    masks: Vec<u8>,
    offs: Vec<usize>,
    coords: Vec<[usize; 3]>,
    editable: Vec<usize>,
    any_tinted: bool,
}

fn compute_scalar_smooth(block: &[u32], idx: &SmoothIndex, coarse_or_far: bool) -> Vec<[f32; 6]> {
    // Exact scalar `sqrt(v)` bilateral smooth so unglazed chunks and unglazed exterior faces
    // stay bit-identical with `SKY_TINT_BAKED == 0`.
    let n_eff = if coarse_or_far { 24.0f32 } else { 64.0f32 };
    let sigma_y = if coarse_or_far {
        0.24f32
    } else {
        (2.4 / (2.0 * n_eff.sqrt())).max(0.14)
    };
    let mut vals: Vec<[f32; 6]> = idx
        .offs
        .iter()
        .zip(&idx.masks)
        .map(|(&off, &mask)| {
            let rec = &block[off..off + BRICK_WORDS];
            std::array::from_fn(|f| {
                if (mask >> f) & 1 != 0 {
                    ((rec[VIS_WORD + f / 4] >> (8 * (f % 4))) & 255) as f32 / 255.0
                } else {
                    0.0
                }
            })
        })
        .collect();
    let mut next = vals.clone();
    for _ in 0..2 {
        let sg = SmoothGrid {
            grid: idx.grid,
            sigma_y,
            cell_idx: &idx.cell_idx,
            vals: &vals,
            masks: &idx.masks,
        };
        for &id in &idx.editable {
            next[id] = smooth_sky_cell(&sg, idx.coords[id], idx.masks[id], vals[id]);
        }
        std::mem::swap(&mut vals, &mut next);
    }
    vals
}

fn smooth_block_sky_scalar(block: &mut [u32], idx: &SmoothIndex, coarse_or_far: bool) {
    let vals = compute_scalar_smooth(block, idx, coarse_or_far);
    for &id in &idx.editable {
        let off = idx.offs[id];
        let flags = block[off + VIS_WORD + 1] & !0xFFFF;
        let b = vals[id].map(|y| (y.clamp(0.0, 1.0) * 255.0).round() as u32);
        block[off + VIS_WORD] = b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24;
        block[off + VIS_WORD + 1] = b[4] | b[5] << 8 | flags;
    }
}

/// Per-cell 6-bit face mask of faces that carry a non-neutral chromatic sky tint or belong to the
/// same intensity-continuous coplanar surface component on that face direction. Flooding across
/// coplanar same-face neighbors (`dn == 0`) within `|y_n - y_c| <= 0.45` heals multi-brick 0-hit
/// dark patches on coarse or near glazed interior walls/floors without jumping to parallel planes
/// (such as a window lintel onto an unglazed ceiling slab), crossing sharp sunlit doorways, or
/// touching disconnected unglazed exterior surfaces, which stay on the bit-identical scalar path
/// (ADR-0131).
fn tinted_face_masks(block: &[u32], idx: &SmoothIndex, vals: &[[[f32; 3]; 6]]) -> Vec<u8> {
    let mut visited = vec![0u8; idx.offs.len()];
    let mut queue = std::collections::VecDeque::new();
    for (id, (&off, &mask)) in idx.offs.iter().zip(&idx.masks).enumerate() {
        let rec = &block[off..off + BRICK_WORDS];
        if !record_sky_tint_baked(rec) {
            continue;
        }
        for f in 0..6 {
            if (mask >> f) & 1 == 0 {
                continue;
            }
            let q = (rec[TINT_WORD + f / 3] >> (10 * (f % 3))) & 0x3FF;
            if q != TINT_NEUTRAL {
                visited[id] |= 1 << f;
                queue.push_back((id, f));
            }
        }
    }
    let flat = |p: [usize; 3]| p[0] + idx.grid * (p[1] + idx.grid * p[2]);
    while let Some((id, f)) = queue.pop_front() {
        let c = idx.coords[id];
        let yc = sky_intensity_sqrt(vals[id][f]);
        let axis = f / 2;
        let ta = (axis + 1) % 3;
        let tb = (axis + 2) % 3;
        for db in -1i32..=1 {
            for da in -1i32..=1 {
                if da == 0 && db == 0 {
                    continue;
                }
                let mut nc = [c[0] as i32, c[1] as i32, c[2] as i32];
                nc[ta] += da;
                nc[tb] += db;
                if nc.iter().any(|&v| v < 0 || v >= idx.grid as i32) {
                    continue;
                }
                let nid = idx.cell_idx[flat([nc[0] as usize, nc[1] as usize, nc[2] as usize])];
                if nid == u32::MAX {
                    continue;
                }
                let nu = nid as usize;
                if (idx.masks[nu] >> f) & 1 == 0 || (visited[nu] >> f) & 1 != 0 {
                    continue;
                }
                let yn = sky_intensity_sqrt(vals[nu][f]);
                if (yn - yc).abs() <= 0.45 {
                    visited[nu] |= 1 << f;
                    queue.push_back((nu, f));
                }
            }
        }
    }
    visited
}

fn smooth_block_sky_rgb(block: &mut [u32], idx: &SmoothIndex, coarse_or_far: bool) {
    let scalar_vals = compute_scalar_smooth(block, idx, coarse_or_far);
    let sigma_y = if coarse_or_far { 0.28f32 } else { 0.22f32 };
    let passes = if coarse_or_far { 5 } else { 4 };
    let mut vals: Vec<[[f32; 3]; 6]> = idx
        .offs
        .iter()
        .zip(&idx.masks)
        .map(|(&off, &mask)| {
            let rec = &block[off..off + BRICK_WORDS];
            std::array::from_fn(|f| {
                if (mask >> f) & 1 != 0 {
                    let peak = decode_sky_byte(rec[VIS_WORD + f / 4] >> (8 * (f % 4)));
                    let tint = record_sky_tint(rec, f);
                    [peak * tint[0], peak * tint[1], peak * tint[2]]
                } else {
                    [0.0; 3]
                }
            })
        })
        .collect();
    let tinted_masks = tinted_face_masks(block, idx, &vals);
    let mut next = vals.clone();
    for _ in 0..passes {
        let sg = SmoothRgbGrid {
            grid: idx.grid,
            sigma_y,
            cell_idx: &idx.cell_idx,
            vals: &vals,
            masks: &idx.masks,
        };
        for &id in &idx.editable {
            let tm = tinted_masks[id];
            if tm != 0 {
                next[id] = smooth_sky_cell_rgb(&sg, idx.coords[id], tm, vals[id]);
            }
        }
        std::mem::swap(&mut vals, &mut next);
    }
    for &id in &idx.editable {
        let off = idx.offs[id];
        let mask = idx.masks[id];
        let tm = tinted_masks[id];
        let flags = block[off + VIS_WORD + 1] & !0xFFFF;
        let mut b = [0u32; 6];
        let mut tints = [[1.0f32; 3]; 6];
        for f in 0..6 {
            if (mask >> f) & 1 == 0 {
                continue;
            }
            if (tm >> f) & 1 == 0 {
                b[f] = (scalar_vals[id][f].clamp(0.0, 1.0) * 255.0).round() as u32;
                continue;
            }
            let rgb = vals[id][f];
            let peak = rgb[0].max(rgb[1]).max(rgb[2]).clamp(0.0, 1.0);
            b[f] = encode_sky_byte(peak);
            if peak > 0.0 {
                tints[f] = rgb.map(|x| (x / peak).clamp(0.0, 1.0));
            }
        }
        block[off + VIS_WORD] = b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24;
        block[off + VIS_WORD + 1] = b[4] | b[5] << 8 | flags;
        let tw = tint_words(tints);
        block[off + TINT_WORD] = tw[0];
        block[off + TINT_WORD + 1] = tw[1];
    }
}

/// Edge-preserving 3D bilateral smooth of newly baked sky visibilities (and chromatic tints on
/// glazed faces, ADR-0131) within one chunk block (Plan 0155 Phases 4 & 4b, Plan 0176):
/// - Unglazed chunks (`SKY_TINT_BAKED == 0` on every cell) and unglazed exterior faces far from
///   tinted neighbors run the exact 2-pass scalar `sqrt(v)` bilateral filter and leave
///   `TINT_WORD == [0, 0]` bit-identical.
/// - Tinted faces and their intensity-continuous same-face surface component smooth full
///   3-channel linear RGB sky transmittance `peak * tint` with intensity-guided bilateral weights
///   in `sqrt((r+g+b)/3)` space across 4 passes (5 on coarse/far) and re-factor each cell back
///   into `(VIS_WORD, TINT_WORD)`, eliminating single-brick rainbow polka-dots and multi-brick
///   dark interior holes while preserving sharp doorway edges and unglazed exterior parity.
pub(super) fn smooth_block_sky(
    block: &mut [u32],
    cell: u32,
    bricks: &[(u16, Vec<u16>)],
    kept_bricks: &std::collections::HashMap<u16, Vec<u32>>,
    coarse_or_far: bool,
) {
    let side = (8 / cell.max(1)) as usize;
    let grid = 8 * side;
    let cells = side * side * side;
    let rec_offset = |blk: &[u32], c: [usize; 3]| -> Option<usize> {
        let b = [c[0] / side, c[1] / side, c[2] / side];
        let dir = blk[b[0] + 8 * (b[1] + 8 * b[2])];
        if dir == 0 {
            return None;
        }
        let run = (dir >> 11) as usize;
        let l = [c[0] % side, c[1] % side, c[2] % side];
        Some(run - BRICK_WORDS * cells + BRICK_WORDS * (l[0] + side * (l[1] + side * l[2])))
    };
    let mut idx = SmoothIndex {
        grid,
        cell_idx: vec![u32::MAX; grid * grid * grid],
        masks: Vec::new(),
        offs: Vec::new(),
        coords: Vec::new(),
        editable: Vec::new(),
        any_tinted: false,
    };
    let flat = |c: [usize; 3]| c[0] + grid * (c[1] + grid * c[2]);
    for slot in 0..CHUNK_BRICKS {
        if block[slot] == 0 {
            continue;
        }
        let b = [slot % 8, (slot / 8) % 8, slot / 64];
        for lz in 0..side {
            for ly in 0..side {
                for lx in 0..side {
                    let c = [b[0] * side + lx, b[1] * side + ly, b[2] * side + lz];
                    let Some(off) = rec_offset(block, c) else {
                        continue;
                    };
                    let rec = &block[off..off + BRICK_WORDS];
                    if rec[VIS_WORD + 1] & VIS_BAKED == 0 || record_sky_stale(rec) {
                        continue;
                    }
                    let mask = ((rec[6] >> 16) & 63) as u8;
                    if mask == 0 {
                        continue;
                    }
                    if record_sky_tint_baked(rec) {
                        idx.any_tinted = true;
                    }
                    let id = idx.offs.len();
                    idx.cell_idx[flat(c)] = id as u32;
                    idx.masks.push(mask);
                    idx.offs.push(off);
                    idx.coords.push(c);
                }
            }
        }
    }
    for &(slot, _) in bricks {
        if kept_bricks.contains_key(&slot) {
            continue;
        }
        let s = usize::from(slot);
        let b = [s % 8, (s / 8) % 8, s / 64];
        for lz in 0..side {
            for ly in 0..side {
                for lx in 0..side {
                    let id =
                        idx.cell_idx[flat([b[0] * side + lx, b[1] * side + ly, b[2] * side + lz])];
                    if id != u32::MAX {
                        idx.editable.push(id as usize);
                    }
                }
            }
        }
    }
    if idx.editable.is_empty() {
        return;
    }
    if idx.any_tinted {
        smooth_block_sky_rgb(block, &idx, coarse_or_far);
    } else {
        smooth_block_sky_scalar(block, &idx, coarse_or_far);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_block_sky_reduces_vault_variance_and_preserves_edges() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, vis_neg_z: f32| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << (16 + 5);
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([0.0, 0.0, 0.0, 0.0, 0.0, vis_neg_z]));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // Diagonal stepped vault (low noisy visibility) plus a sharp sunlit doorway brick.
        for (i, v) in [0.08f32, 0.16, 0.09, 0.17].into_iter().enumerate() {
            push_brick(i, 2, i, v);
        }
        push_brick(4, 2, 3, 0.85);
        let kept = std::collections::HashMap::new();
        let before: Vec<f32> = (0..4)
            .map(|i| {
                let run = (block[i + 8 * (2 + 8 * i)] >> 11) as usize;
                record_visibility(&block[run - BRICK_WORDS..run], 5).unwrap()
            })
            .collect();
        let spread = |xs: &[f32]| {
            xs.iter().copied().fold(0.0f32, f32::max) - xs.iter().copied().fold(1.0f32, f32::min)
        };
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);
        let after: Vec<f32> = (0..4)
            .map(|i| {
                let run = (block[i + 8 * (2 + 8 * i)] >> 11) as usize;
                record_visibility(&block[run - BRICK_WORDS..run], 5).unwrap()
            })
            .collect();
        let door_run = (block[4 + 8 * (2 + 8 * 3)] >> 11) as usize;
        let door = record_visibility(&block[door_run - BRICK_WORDS..door_run], 5).unwrap();
        assert!(
            spread(&after) < spread(&before) * 0.7,
            "diagonal vault spread should drop: before {before:?} after {after:?}"
        );
        assert!(
            door > 0.80,
            "sharp sunlit doorway jump should stay preserved: {door}"
        );
    }

    #[test]
    fn smooth_block_sky_lifts_dark_interior_zero_holes_without_blurring_doorway() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, vis_neg_x: f32| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << 16;
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([vis_neg_x, 0.0, 0.0, 0.0, 0.0, 0.0]));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // 3x3 flat interior wall at bx = 4 with a 0.0 drop-out at the center surrounded by 0.003,
        // plus an adjacent sunlit doorway at by = 4, bz = 2 (0.85).
        for by in 1..=3 {
            for bz in 1..=3 {
                let v = if by == 2 && bz == 2 { 0.0 } else { 0.003 };
                push_brick(4, by, bz, v);
            }
        }
        push_brick(4, 4, 2, 0.85);
        let kept = std::collections::HashMap::new();
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);
        let center_run = (block[4 + 8 * (2 + 8 * 2)] >> 11) as usize;
        let center = record_visibility(&block[center_run - BRICK_WORDS..center_run], 0).unwrap();
        let door_run = (block[4 + 8 * (4 + 8 * 2)] >> 11) as usize;
        let door = record_visibility(&block[door_run - BRICK_WORDS..door_run], 0).unwrap();
        assert!(
            center > 0.001,
            "isolated 0.0 hole on dark flat interior wall must lift smoothly: {center}"
        );
        assert!(
            door > 0.80,
            "sharp sunlit doorway jump beside dark wall must stay preserved: {door}"
        );
        // Unglazed chunk must keep SKY_TINT_BAKED == 0 on every brick.
        for &(slot, _) in &bricks {
            let run = (block[usize::from(slot)] >> 11) as usize;
            let rec = &block[run - BRICK_WORDS..run];
            assert!(!record_sky_tint_baked(rec));
            assert_eq!(rec[TINT_WORD], 0);
            assert_eq!(rec[TINT_WORD + 1], 0);
        }
    }

    /// Plan 0176 Phase 4: `smooth_block_sky` smooths 3-channel linear RGB sky transmittance on
    /// glazed faces, eliminating alternating red/blue/0-hit single-brick polka-dots while
    /// preserving sharp sunlit doorway edges and leaving unglazed chunks at `SKY_TINT_BAKED == 0`.
    #[test]
    fn smooth_block_sky_smooths_chromatic_polka_dots_and_preserves_doorway() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, peak: f32, tint: [f32; 3]| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << 16;
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([peak, 0.0, 0.0, 0.0, 0.0, 0.0]));
            let mut tints = [[1.0f32; 3]; 6];
            tints[0] = tint;
            rec[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words(tints));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // 5x5 flat glazed interior wall at bx = 4 with alternating 100%-saturated red and blue
        // polka-dots (`peak = 0.04`) and a 0-hit dark hole at the center (by=3, bz=3), plus an
        // adjacent bright neutral doorway at by = 6, bz = 3 (`peak = 0.85`).
        for by in 1..=5 {
            for bz in 1..=5 {
                let (peak, tint) = if by == 3 && bz == 3 {
                    (0.0, [1.0, 1.0, 1.0])
                } else if (by + bz) % 2 == 0 {
                    (0.04, [1.0, 0.0, 0.0])
                } else {
                    (0.04, [0.0, 0.0, 1.0])
                };
                push_brick(4, by, bz, peak, tint);
            }
        }
        push_brick(4, 6, 3, 0.85, [1.0, 1.0, 1.0]);
        let kept = std::collections::HashMap::new();
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);

        // Interior bricks (2..=4 x 2..=4) must blend into smooth balanced violet (both R and B
        // strong, green near zero, no single-brick red/blue flips, no dark hole at center).
        let mut peaks = Vec::new();
        for by in 2..=4 {
            for bz in 2..=4 {
                let run = (block[4 + 8 * (by + 8 * bz)] >> 11) as usize;
                let rec = &block[run - BRICK_WORDS..run];
                let vis = record_visibility(rec, 0).unwrap();
                let tint = record_sky_tint(rec, 0);
                assert!(
                    record_sky_tint_baked(rec),
                    "glazed brick (4,{by},{bz}) should stay tinted"
                );
                assert!(
                    vis > 0.012,
                    "center/interior brick (4,{by},{bz}) must not stay dark: vis={vis}"
                );
                assert!(
                    tint[0] > 0.7 && tint[2] > 0.7 && tint[1] < 0.15,
                    "red+blue polka-dots at (4,{by},{bz}) should blend to smooth violet: {tint:?}"
                );
                peaks.push(vis);
            }
        }
        let max_v = peaks.iter().copied().fold(0.0f32, f32::max);
        let min_v = peaks.iter().copied().fold(1.0f32, f32::min);
        assert!(
            max_v / min_v < 1.35,
            "smoothed interior visibility must be uniform: min={min_v:.5} max={max_v:.5}"
        );

        // Sharp bright neutral doorway stays bright and neutral (no violet bleed).
        let door_run = (block[4 + 8 * (6 + 8 * 3)] >> 11) as usize;
        let door_rec = &block[door_run - BRICK_WORDS..door_run];
        let door_vis = record_visibility(door_rec, 0).unwrap();
        let door_tint = record_sky_tint(door_rec, 0);
        assert!(door_vis > 0.80, "doorway vis preserved: {door_vis}");
        assert!(
            !record_sky_tint_baked(door_rec) && door_tint == [1.0, 1.0, 1.0],
            "doorway must stay neutral (SKY_TINT_BAKED == 0): baked={} tint={door_tint:?}",
            record_sky_tint_baked(door_rec)
        );
    }

    /// Unglazed exterior faces in a chunk that also holds stained glass must stay bit-identical to
    /// an unglazed chunk (ADR-0131): only tinted faces and their intensity-continuous same-face
    /// component run the chromatic RGB smooth.
    #[test]
    fn smooth_block_sky_keeps_unglazed_exterior_faces_bit_identical() {
        let build = |glazed: bool| {
            let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
            let mut bricks = Vec::new();
            let mut push =
                |bx: usize, by: usize, bz: usize, face: usize, vis: f32, tint: [f32; 3]| {
                    let slot = (bx + 8 * (by + 8 * bz)) as u16;
                    let mut rec = [0u32; BRICK_WORDS];
                    rec[6] = 1 << (16 + face);
                    let mut v = [0.0f32; 6];
                    v[face] = vis;
                    rec[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words(v));
                    let mut tints = [[1.0f32; 3]; 6];
                    tints[face] = tint;
                    rec[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words(tints));
                    block.extend_from_slice(&rec);
                    block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
                    bricks.push((slot, vec![]));
                };
            // Glazed interior wall on face 0 (+X) at bz = 2.
            let tint = if glazed { [0.1, 0.2, 1.0] } else { [1.0; 3] };
            push(2, 2, 2, 0, 0.05, tint);
            // Disconnected unglazed exterior roof on face 5 (+Z) at bz = 6 with slight gradient.
            for bx in 2..=4 {
                let v = if bx == 3 { 0.99 } else { 0.92 };
                push(bx, 3, 6, 5, v, [1.0; 3]);
            }
            let kept = std::collections::HashMap::new();
            smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);
            let run = (block[3 + 8 * (3 + 8 * 6)] >> 11) as usize;
            block[run - BRICK_WORDS..run].to_vec()
        };
        assert_eq!(
            build(true),
            build(false),
            "unglazed exterior roof record in a glazed chunk must be bit-identical"
        );
    }
}
