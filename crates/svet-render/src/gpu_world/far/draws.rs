//! `MeshPool` draw suppression, eviction and restoration for mirrored far-field clip chunks
//! (ADR-0142, ADR-0152).

use super::*;

impl GpuWorld {
    /// Whether clip chunk `at`'s `MeshPool` draw should currently be suppressed/evicted
    /// (ADR-0142): either its nearest corner lies strictly past `far_limit` (`switch[5]`), or
    /// its farthest corner lies strictly inside level `k`'s conservative raster start AND every
    /// covering finer chunk (`level - 1` clip or level-0 near) is mirrored.
    pub(super) fn clip_draw_suppressed(&self, far: &FarState, at: ClipCoord) -> bool {
        let focus = self.window.focus.0;
        if clip_past_far_limit(at, focus, &far.switch) {
            return true;
        }
        clip_inside_finer_ring(at, focus, &far.switch, far.levels)
            && self.finer_mirrored_with(far, at.level, at.chunk.0)
    }

    /// Releases `MeshPool` draws for newly covered or past-`far_limit` clip chunks ahead of
    /// `upload_queue` so freed quad ranges are immediately reusable within the same sync.
    pub(super) fn reconcile_evictions(&self, far: &mut FarState) {
        let full_check = self.window.focus.0 != far.last_draw_focus
            || far.switch.map(f32::to_bits) != far.last_draw_switch
            || self.window.min != far.last_near_min;
        let candidates: Vec<ClipCoord> = if full_check {
            far.mesh
                .as_ref()
                .map(|p| {
                    p.draws
                        .values()
                        .map(|d| ClipCoord::new(d.level, d.chunk))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            far.evict_check.drain().collect()
        };
        let w = clip_edge(&self.cfg);
        for at in candidates {
            let Some(&h) = far.held.get(&at) else {
                continue;
            };
            if !h.draws || !self.clip_draw_suppressed(far, at) {
                continue;
            }
            let slot = slot_of(at, w);
            if let Some(pool) = far.mesh.as_mut()
                && let Some(d) = pool.draws.remove(&slot)
            {
                pool.release(&d);
            }
            far.held.insert(at, Held { draws: false, ..h });
            far.suppressed.insert(at);
        }
    }

    /// Reconciles `MeshPool` evictions and restorations before `flush_far` writes `table_dirty`
    /// to the GPU (ADR-0142): evicts any chunk whose finer children just completed during
    /// `upload_queue`, and synchronously restores any suppressed chunk that became uncovered or
    /// moved inside `far_limit` so `fs_clip` never observes an uncovered sky hole.
    pub(super) fn reconcile_draws(&self, far: &mut FarState, world: &World) {
        let focus = self.window.focus.0;
        let sw_bits = far.switch.map(f32::to_bits);
        let full_check = focus != far.last_draw_focus
            || sw_bits != far.last_draw_switch
            || self.window.min != far.last_near_min;
        if full_check {
            far.last_draw_focus = focus;
            far.last_draw_switch = sw_bits;
            far.last_near_min = self.window.min;
            far.evict_check.clear();
            far.restore_check.clear();
        }
        let w = clip_edge(&self.cfg);
        // 1. Evict newly suppressed draws first to maximize free MeshPool space.
        let evict_list: Vec<ClipCoord> = if full_check {
            far.mesh
                .as_ref()
                .map(|p| {
                    p.draws
                        .values()
                        .map(|d| ClipCoord::new(d.level, d.chunk))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            far.evict_check.drain().collect()
        };
        for at in evict_list {
            let Some(&h) = far.held.get(&at) else {
                continue;
            };
            if !h.draws || !self.clip_draw_suppressed(far, at) {
                continue;
            }
            let slot = slot_of(at, w);
            if let Some(pool) = far.mesh.as_mut()
                && let Some(d) = pool.draws.remove(&slot)
            {
                pool.release(&d);
            }
            far.held.insert(at, Held { draws: false, ..h });
            far.suppressed.insert(at);
        }
        // 2. Restore suppressed draws that sit inside far_limit and lack full finer cover.
        let restore_list: Vec<ClipCoord> = if full_check {
            far.suppressed.iter().copied().collect()
        } else {
            far.restore_check.drain().collect()
        };
        for at in restore_list {
            if !far.suppressed.contains(&at) {
                continue;
            }
            let Some(&h) = far.held.get(&at) else {
                far.suppressed.remove(&at);
                continue;
            };
            if h.draws {
                far.suppressed.remove(&at);
                continue;
            }
            if self.clip_draw_suppressed(far, at) {
                continue;
            }
            let slot = slot_of(at, w);
            let restored = if h.entry == EMPTY_BIT {
                far.suppressed.remove(&at);
                true
            } else if h.entry & CLIP_UNIFORM_BIT != 0 {
                if !shows_a_side(h.entry) && uniform_drawn(far, at, w) {
                    let m = (h.entry & MATERIAL_MASK) as MaterialId;
                    let drawn = self.write_draw(far, at, slot, &uniform_quads(m));
                    if drawn {
                        far.held.insert(at, Held { draws: true, ..h });
                        far.suppressed.remove(&at);
                        far.uploaded_columns
                            .insert((at.level, [at.chunk.0[0], at.chunk.0[1]]));
                    }
                    drawn
                } else {
                    far.suppressed.remove(&at);
                    true
                }
            } else if let Some(chunk) = world.materialize_clip(at) {
                let quads = mesh_alone(world, &chunk);
                if quads.is_empty() {
                    far.suppressed.remove(&at);
                    true
                } else {
                    let drawn = self.write_draw(far, at, slot, &quads);
                    if drawn {
                        far.stats.meshed += 1;
                        far.held.insert(at, Held { draws: true, ..h });
                        far.suppressed.remove(&at);
                        far.uploaded_columns
                            .insert((at.level, [at.chunk.0[0], at.chunk.0[1]]));
                    }
                    drawn
                }
            } else {
                far.suppressed.remove(&at);
                true
            };
            if !restored {
                far.stats.refused[Refusal::Quads as usize] += 1;
                far.pend(at);
            }
        }
    }
}

/// Conservative dissolve band (`frame::far_field::SEAM[0]`) and overlap (`OVERLAP`) subtracted
/// from `switch_t[k - 1]` before evicting covered draws so chunks overlapping any dissolve or
/// grazing band are never prematurely evicted.
const EVICT_SEAM_BAND: f32 = 128.0;
const EVICT_OVERLAP: f32 = 16.0;

/// Nearest Euclidean distance (voxels) from any point in the `64^3` focus chunk to clip chunk
/// `at`'s bounding box.
fn clip_nearest_from_focus(at: ClipCoord, focus: [i32; 3]) -> f64 {
    let lo = at.min_voxel();
    let span = at.span() as f64;
    let d2: f64 = (0..3)
        .map(|a| {
            let f_lo = f64::from(focus[a]) * 64.0;
            let f_hi = f_lo + 64.0;
            let c_lo = lo[a] as f64;
            let c_hi = c_lo + span;
            (c_lo - f_hi).max(f_lo - c_hi).max(0.0).powi(2)
        })
        .sum();
    d2.sqrt()
}

/// Farthest Euclidean distance (voxels) from any point in the `64^3` focus chunk to clip chunk
/// `at`'s bounding box.
fn clip_farthest_from_focus(at: ClipCoord, focus: [i32; 3]) -> f64 {
    let lo = at.min_voxel();
    let span = at.span() as f64;
    let d2: f64 = (0..3)
        .map(|a| {
            let f_lo = f64::from(focus[a]) * 64.0;
            let f_hi = f_lo + 64.0;
            let c_lo = lo[a] as f64;
            let c_hi = c_lo + span;
            (c_hi - f_lo).abs().max((f_hi - c_lo).abs()).powi(2)
        })
        .sum();
    d2.sqrt()
}

/// Whether clip chunk `at`'s nearest point from anywhere in the focus chunk strictly exceeds
/// `far_limit` (`switch[5]`).
pub(super) fn clip_past_far_limit(
    at: ClipCoord,
    focus: [i32; 3],
    switch: &[f32; SWITCH_LEN],
) -> bool {
    let limit = f64::from(switch[N_LEVELS]);
    limit.is_finite() && clip_nearest_from_focus(at, focus) > limit
}

/// Whether clip chunk `at`'s farthest point from anywhere in the focus chunk lies strictly
/// inside level `at.level`'s conservative raster start (before any dissolve band or grazing
/// overlap).
pub(super) fn clip_inside_finer_ring(
    at: ClipCoord,
    focus: [i32; 3],
    switch: &[f32; SWITCH_LEN],
    levels: u8,
) -> bool {
    let k = usize::from(at.level);
    if k == 0 || k > usize::from(levels) || k > N_LEVELS {
        return false;
    }
    let s_k = switch[k - 1];
    if !s_k.is_finite() || s_k <= 0.0 {
        return false;
    }
    let band = if k == 1 {
        EVICT_SEAM_BAND
    } else {
        let scale = 1.5 * (1u32 << (k - 2)) as f32;
        let span = (s_k - switch[k - 2]).max(0.0);
        (scale * EVICT_SEAM_BAND).min(0.25 * span)
    };
    let start =
        f64::from(s_k) - f64::from(EVICT_OVERLAP) * f64::from(1u32 << (k - 1)) - f64::from(band);
    start > 0.0 && clip_farthest_from_focus(at, focus) < start
}
