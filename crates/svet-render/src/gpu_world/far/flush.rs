//! The far field's table, column-tile and absent-mark flushes (ADR-0112, ADR-0119, Plan 0145
//! Phase 5): writes changed level table entries, flushes every column whose drawn clip chunk
//! changed in the same sync ahead of the time-budgeted scroll/free backlog, resets and clears
//! changed level sun-term tiles, and writes the absent marks.

use super::*;
use crate::gpu_world::columns::{COLUMN_CELLS, SHEET_CELLS};

/// The clip levels' top opaque material tiles (Plan 0034 Fix 2): an `r16uint` array texture
/// of three layers, mip 0 only, matching [`columns::level_texture`]'s wrapped `(W*32) x (W*32)`
/// addressing. Lazily allocated only on liquid worlds with a far field (`+0 B` on dry worlds).
fn level_material_texture(device: &wgpu::Device, edge: u32) -> wgpu::Texture {
    let side = if edge > 0 {
        edge * COLUMN_CELLS as u32
    } else {
        1
    };
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("level column materials"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: u32::from(svet_world::lod::CLIP_LEVELS),
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Writes one level tile of top opaque materials (`u16` `MaterialId`s) at column `col`'s
/// wrapped place in layer `layer` of [`level_material_texture`] of edge `edge`.
fn write_level_material_tile(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    edge: i32,
    layer: u32,
    col: [i32; 2],
    mats: &[u16; SHEET_CELLS],
) {
    let origin = col.map(|c| (c.rem_euclid(edge) * COLUMN_CELLS) as u32);
    let per = COLUMN_CELLS as u32;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: origin[0],
                y: origin[1],
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(mats),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(per * 2),
            rows_per_image: Some(per),
        },
        wgpu::Extent3d {
            width: per,
            height: per,
            depth_or_array_layers: 1,
        },
    );
}

impl GpuWorld {
    /// Whether coarsest clip chunk `at` meets the far-limit ball around focus `f`.
    fn clip_in_far_ball(at: ClipCoord, f: [f64; 3], r2: f64) -> bool {
        let span = at.span() as f64;
        let lo = at.min_voxel();
        let d2: f64 = (0..3)
            .map(|a| {
                let l = lo[a] as f64;
                (l - f[a]).max(f[a] - (l + span)).max(0.0).powi(2)
            })
            .sum();
        d2 < r2
    }

    /// [`GpuWorld::far_absent`] read from `far`'s table: an absent entry of the coarsest level
    /// whose clip chunk meets the ball of the far limit about the focus chunk's centre, the
    /// limit widened by half a chunk's diagonal (the eye lies anywhere in the focus chunk).
    /// Uses an `O(1)` witness fast path and an `O(dirty)` non-absent fast path before scanning
    /// only the intersection of the coarsest window with the far-limit bounding box (ADR-0143).
    pub(super) fn refresh_coarsest_absent(&self, far: &mut FarState) {
        let focus = self.window.focus.0;
        let w = clip_edge(&self.cfg);
        let k = far.levels;
        let l = usize::from(k) - 1;
        let min = far.min[l];
        let f = focus.map(|c| f64::from(c) * 64.0 + 32.0);
        let r = f64::from(far.switch[N_LEVELS]) + 32.0 * 3f64.sqrt();
        let r2 = r * r;
        let stale = far.absent_stale || far.absent_focus != focus;
        if far.absent
            && let Some(wit) = far.absent_witness
            && wit.level == k
            && in_window(wit.chunk.0, min, w)
            && far.table[slot_of(wit, w) as usize] == ABSENT
            && Self::clip_in_far_ball(wit, f, r2)
        {
            far.absent_focus = focus;
            far.absent_stale = false;
            return;
        }
        if !stale && !far.absent {
            let cube = (w * w * w) as u32;
            let lo_slot = (u32::from(k) - 1) * cube;
            let hi_slot = lo_slot + cube;
            let any_newly_absent = far
                .table_dirty
                .iter()
                .any(|&s| s >= lo_slot && s < hi_slot && far.table[s as usize] == ABSENT);
            if !any_newly_absent {
                return;
            }
        }
        far.absent_focus = focus;
        far.absent_stale = false;
        let span = (64i64 << k) as f64;
        let mut lo_c = min;
        let mut hi_c = min.map(|v| v + w);
        if r.is_finite() && r < 1.0e12 {
            for a in 0..3 {
                let b0 = ((f[a] - r) / span).floor() as i32;
                let b1 = ((f[a] + r) / span).ceil() as i32 + 1;
                lo_c[a] = lo_c[a].max(b0);
                hi_c[a] = hi_c[a].min(b1);
            }
        }
        for z in lo_c[2]..hi_c[2] {
            for y in lo_c[1]..hi_c[1] {
                for x in lo_c[0]..hi_c[0] {
                    let at = ClipCoord::new(k, [x, y, z]);
                    if far.table[slot_of(at, w) as usize] != ABSENT {
                        continue;
                    }
                    if Self::clip_in_far_ball(at, f, r2) {
                        far.absent = true;
                        far.absent_witness = Some(at);
                        return;
                    }
                }
            }
        }
        far.absent = false;
        far.absent_witness = None;
    }

    /// The marked level tiles as the GPU holds them after the last flush
    /// (`debug::far_marked_tiles`); a level not placed reads none.
    pub(crate) fn far_marked_tiles(&self) -> [Vec<[i32; 2]>; N_LEVELS] {
        let mut out: [Vec<[i32; 2]>; N_LEVELS] = Default::default();
        let Some(f) = self.far.as_ref() else {
            return out;
        };
        let w = clip_edge(&self.cfg);
        for k in 1..=f.levels {
            let l = usize::from(k) - 1;
            if !f.placed[l] {
                continue;
            }
            let min = f.min[l];
            for y in min[1]..min[1] + w {
                for x in min[0]..min[0] + w {
                    if f.marks[mark_slot(k, [x, y], w) as usize] != 0 {
                        out[l].push([x, y]);
                    }
                }
            }
            out[l].sort_unstable();
        }
        out
    }

    /// Writes the changed level table entries, in runs, and the changed column tiles with their
    /// sun terms, in order: every column whose drawn clip chunk changed in this sync
    /// (`urgent_columns`, Plan 0145 Phase 5) flushes unconditionally first, then the remaining
    /// `dirty_columns` backlog until the far field's part of the sync has spent the time budget
    /// ([`GpuWorld::far_time_spent`]), guaranteeing at least one non-urgent tile only when no
    /// urgent column flushed.
    pub(super) fn flush_far(&mut self, far: &mut FarState, from: std::time::Duration) {
        profiling::scope!("mirror sync: far flush");
        if far.absent_stale
            || far.absent_focus != self.window.focus.0
            || !far.table_dirty.is_empty()
        {
            self.refresh_coarsest_absent(far);
        }
        if !far.table_dirty.is_empty() {
            profiling::scope!("mirror sync: far table");
            let mut d = std::mem::take(&mut far.table_dirty);
            d.sort_unstable();
            d.dedup();
            let base = u64::from(self.clip_table_base());
            let mut i = 0;
            while i < d.len() {
                let mut j = i + 1;
                while j < d.len() && d[j] == d[j - 1] + 1 {
                    j += 1;
                }
                let (a, b) = (d[i] as usize, d[j - 1] as usize + 1);
                self.queue.write_buffer(
                    &self.up.table,
                    (base + a as u64) * 4,
                    bytemuck::cast_slice(&far.table[a..b]),
                );
                i = j;
            }
        }
        profiling::scope!("mirror sync: far columns");
        let w = clip_edge(&self.cfg);
        self.restale_marks(far, from);
        let mut flushed_any = std::mem::take(&mut far.flushed_uploaded_this_sync);
        let mut uploaded: Vec<(u8, [i32; 2])> = far.uploaded_columns.drain().collect();
        uploaded.sort_unstable();
        for (k, col) in uploaded {
            far.urgent_columns.remove(&(k, col));
            far.dirty_columns.remove(&(k, col));
            if self.flush_column(far, k, col, w) {
                flushed_any = true;
            }
        }
        if !flushed_any || !self.far_wall_spent(from) {
            while let Some((k, col)) = far.urgent_columns.pop_last() {
                far.dirty_columns.remove(&(k, col));
                if !self.flush_column(far, k, col, w) {
                    continue;
                }
                flushed_any = true;
                if self.far_wall_spent(from) {
                    break;
                }
            }
        }
        if (!flushed_any && !self.far_wall_spent(from)) || !self.far_time_spent(from) {
            let mut skipped = 0usize;
            while let Some((k, col)) = far.dirty_columns.pop_first() {
                if !self.flush_column(far, k, col, w) {
                    skipped += 1;
                    if skipped.is_multiple_of(8) && self.far_wall_spent(from) {
                        break;
                    }
                    continue;
                }
                if self.far_time_spent(from) {
                    break;
                }
            }
        }
        self.write_marks(far);
    }

    /// Flushes level `k`'s column tile at `col` if it lies in the window: merges its clip chunks'
    /// sheets top-down, skips the GPU `level_columns` tile write when the merged top texels match
    /// what is already in the wrapped slot (Plan 0161 Phase 3), updates its absent mark, and
    /// notifies `SunTerms` / clears its level store texels only when the slot column, texels or
    /// mark changed. Returns whether any GPU texture write ran (tile upload or store clear).
    pub(super) fn flush_column(
        &mut self,
        far: &mut FarState,
        k: u8,
        col: [i32; 2],
        w: i32,
    ) -> bool {
        let l = usize::from(k) - 1;
        let min = far.min[l];
        if k > far.levels || !in_window([col[0], col[1], min[2]], min, w) {
            return false;
        }
        if far.sheets[l].get(&col).is_some_and(BTreeMap::is_empty) {
            far.sheets[l].remove(&col);
        }
        let marked = self.column_marked(far, k, col);
        let i = mark_slot(k, col, w);
        let mark_changed = far.marks[i as usize] != u32::from(marked);
        if mark_changed {
            far.marks[i as usize] = u32::from(marked);
            far.marks_dirty.push(i);
        }
        let track_mats = self.mats.has_liquid;
        let sheets = far.sheets[l].get(&col);
        let device = &self.device;
        let queue = &self.queue;
        let level_columns = &self.level_columns;
        let level_materials = &mut self.level_materials;
        let res = far.column_cache.flush_column(
            k,
            col,
            mark_changed,
            track_mats,
            sheets.into_iter().flat_map(BTreeMap::values),
            |tile, mats| {
                columns::write_level_tile(queue, level_columns, w, l as u32, col, tile);
                if let Some(mats) = mats {
                    let mat_tex = level_materials
                        .get_or_insert_with(|| level_material_texture(device, w as u32));
                    write_level_material_tile(queue, mat_tex, w, l as u32, col, mats);
                }
            },
        );
        if res.wrote_tile {
            far.stats.columns_written += 1;
        }
        let mut cleared_store = false;
        if res.notify_sun
            && self.sun_terms().written_marked_version(
                super::super::sun_term::SunTile { layer: k, col },
                res.version,
                res.high,
                marked,
            )
        {
            columns::clear_level_store_tile(&self.queue, &self.level_store, w, l as u32, col);
            cleared_store = true;
        }
        res.wrote_tile || cleared_store
    }

    /// Whether level `k`'s column `col` carries the absent mark: a clip chunk of the column
    /// in the level's window that the level holds at rest (its ball, [`FarState::in_ball`],
    /// or one waiting for an upload) has an absent entry. The horizon walk passes over a
    /// marked tile for the next coarser level (`key_horizon.wgsl`'s `level_box`).
    fn column_marked(&self, far: &FarState, k: u8, col: [i32; 2]) -> bool {
        let w = clip_edge(&self.cfg);
        let l = usize::from(k) - 1;
        let min = far.min[l];
        if let Some(r) = far.ball_for(k) {
            let dx = i64::from(col[0] - (min[0] + far.radius));
            let dy = i64::from(col[1] - (min[1] + far.radius));
            let rem = i64::from(r) * i64::from(r) - dx * dx - dy * dy;
            if rem >= 0 {
                let hz = (rem as u64).isqrt() as i32;
                let cz = min[2] + far.radius;
                let z0 = (cz - hz).max(min[2]);
                let z1 = (cz + hz).min(min[2] + w - 1);
                for z in z0..=z1 {
                    let at = ClipCoord::new(k, [col[0], col[1], z]);
                    if far.table[slot_of(at, w) as usize] == ABSENT {
                        return true;
                    }
                }
            }
        }
        if far.pending_cols[l].get(&col).copied().unwrap_or(0) > 0 {
            for z in min[2]..min[2] + w {
                let at = ClipCoord::new(k, [col[0], col[1], z]);
                if far.table[slot_of(at, w) as usize] == ABSENT && far.pending[l].contains(&at) {
                    return true;
                }
            }
        }
        false
    }

    /// Dirties each column of a level whose marks went stale ([`FarState::marks_stale`])
    /// whose mark now reads otherwise than the GPU holds it, sliced across syncs via
    /// [`FarState::marks_cursor`] inside `sync_budget_time` (ADR-0143).
    fn restale_marks(&mut self, far: &mut FarState, from: std::time::Duration) {
        if self.far_wall_spent(from) {
            return;
        }
        const RESTALE_BATCH: usize = 32;
        let w = clip_edge(&self.cfg);
        let total = (w * w) as usize;
        let mut checked = 0usize;
        for k in (1..=far.levels).rev() {
            let l = usize::from(k) - 1;
            if !far.marks_stale[l] || !far.placed[l] {
                continue;
            }
            let min = far.min[l];
            let mut idx = far.marks_cursor[l];
            while idx < total {
                let col = [min[0] + (idx as i32 % w), min[1] + (idx as i32 / w)];
                let m = u32::from(self.column_marked(far, k, col));
                if far.marks[mark_slot(k, col, w) as usize] != m {
                    far.dirty_columns.insert((k, col));
                }
                idx += 1;
                checked += 1;
                if checked.is_multiple_of(RESTALE_BATCH) && self.far_wall_spent(from) {
                    far.marks_cursor[l] = idx;
                    return;
                }
            }
            far.marks_stale[l] = false;
            far.marks_cursor[l] = 0;
        }
    }

    /// Writes the changed marks into the chunk table after the levels' entries, in runs
    /// (every mark after [`GpuWorld::set_far`]).
    fn write_marks(&self, far: &mut FarState) {
        let base = u64::from(self.clip_table_base())
            + N_LEVELS as u64 * (clip_edge(&self.cfg) as u64).pow(3);
        if std::mem::take(&mut far.marks_all) {
            far.marks_dirty.clear();
            self.queue
                .write_buffer(&self.up.table, base * 4, bytemuck::cast_slice(&far.marks));
            return;
        }
        let mut d = std::mem::take(&mut far.marks_dirty);
        d.sort_unstable();
        d.dedup();
        let mut i = 0;
        while i < d.len() {
            let mut j = i + 1;
            while j < d.len() && d[j] == d[j - 1] + 1 {
                j += 1;
            }
            let (a, b) = (d[i] as usize, d[j - 1] as usize + 1);
            self.queue.write_buffer(
                &self.up.table,
                (base + a as u64) * 4,
                bytemuck::cast_slice(&far.marks[a..b]),
            );
            i = j;
        }
    }
}

/// Level `k`'s tile of column `col` among the absent marks: `(k - 1) W^2` plus the column
/// wrapped per axis, as the tile's place in the level's column texture.
fn mark_slot(k: u8, col: [i32; 2], w: i32) -> u32 {
    let wr = col.map(|c| c.rem_euclid(w));
    (u32::from(k) - 1) * (w * w) as u32 + (wr[0] + w * wr[1]) as u32
}
