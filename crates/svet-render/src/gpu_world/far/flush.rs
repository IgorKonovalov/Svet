//! The far field's table, column-tile and absent-mark flushes (ADR-0112, ADR-0119, Plan 0145
//! Phase 5): writes changed level table entries, flushes every column whose drawn clip chunk
//! changed in the same sync ahead of the time-budgeted scroll/free backlog, resets and clears
//! changed level sun-term tiles, and writes the absent marks.

use super::*;

impl GpuWorld {
    /// [`GpuWorld::far_absent`] read from `far`'s table: an absent entry of the coarsest level
    /// whose clip chunk meets the ball of the far limit about the focus chunk's centre, the
    /// limit widened by half a chunk's diagonal (the eye lies anywhere in the focus chunk).
    pub(super) fn coarsest_absent(&self, far: &FarState) -> bool {
        let w = clip_edge(&self.cfg);
        let k = far.levels;
        let min = far.min[usize::from(k) - 1];
        let f = self.window.focus.0.map(|c| f64::from(c) * 64.0 + 32.0);
        let r = f64::from(far.switch[3]) + 32.0 * 3f64.sqrt();
        let span = (64i64 << k) as f64;
        (0..w * w * w).any(|i| {
            let c = [min[0] + i % w, min[1] + i / w % w, min[2] + i / (w * w)];
            let at = ClipCoord::new(k, c);
            if far.table[slot_of(at, w) as usize] != ABSENT {
                return false;
            }
            let lo = at.min_voxel();
            let d2: f64 = (0..3)
                .map(|a| {
                    let l = lo[a] as f64;
                    (l - f[a]).max(f[a] - (l + span)).max(0.0).powi(2)
                })
                .sum();
            d2 < r * r
        })
    }

    /// The marked level tiles as the GPU holds them after the last flush
    /// (`debug::far_marked_tiles`); a level not placed reads none.
    pub(crate) fn far_marked_tiles(&self) -> [Vec<[i32; 2]>; 3] {
        let mut out: [Vec<[i32; 2]>; 3] = Default::default();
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
        if far.absent_stale || !far.table_dirty.is_empty() {
            far.absent = self.coarsest_absent(far);
            far.absent_stale = false;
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
        self.restale_marks(far);
        let mut flushed_any = false;
        let mut urgent: Vec<(u8, [i32; 2])> = far.urgent_columns.drain().collect();
        urgent.sort_unstable();
        for (k, col) in urgent {
            far.dirty_columns.remove(&(k, col));
            if self.flush_column(far, k, col, w) {
                flushed_any = true;
            }
        }
        if !flushed_any || !self.far_time_spent(from) {
            while let Some((k, col)) = far.dirty_columns.pop_first() {
                if !self.flush_column(far, k, col, w) {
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
    fn flush_column(&mut self, far: &mut FarState, k: u8, col: [i32; 2], w: i32) -> bool {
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
        let sheets = far.sheets[l].get(&col);
        let queue = &self.queue;
        let level_columns = &self.level_columns;
        let res = far.column_cache.flush_column(
            k,
            col,
            mark_changed,
            sheets.into_iter().flat_map(BTreeMap::values),
            |tile| {
                columns::write_level_tile(queue, level_columns, w, l as u32, col, tile);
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
        let min = far.min[usize::from(k) - 1];
        (min[2]..min[2] + w).any(|z| {
            let at = ClipCoord::new(k, [col[0], col[1], z]);
            far.table[slot_of(at, w) as usize] == ABSENT
                && (far.in_ball(at) || far.pending.contains(&at))
        })
    }

    /// Dirties each column of a level whose marks went stale ([`FarState::marks_stale`])
    /// whose mark now reads otherwise than the GPU holds it, so the flush writes it with its
    /// tile.
    fn restale_marks(&self, far: &mut FarState) {
        let w = clip_edge(&self.cfg);
        for k in 1..=far.levels {
            let l = usize::from(k) - 1;
            if !std::mem::take(&mut far.marks_stale[l]) || !far.placed[l] {
                continue;
            }
            let min = far.min[l];
            for y in min[1]..min[1] + w {
                for x in min[0]..min[0] + w {
                    let m = u32::from(self.column_marked(far, k, [x, y]));
                    if far.marks[mark_slot(k, [x, y], w) as usize] != m {
                        far.dirty_columns.insert((k, [x, y]));
                    }
                }
            }
        }
    }

    /// Writes the changed marks into the chunk table after the levels' entries, in runs
    /// (every mark after [`GpuWorld::set_far`]).
    fn write_marks(&self, far: &mut FarState) {
        let base = u64::from(self.clip_table_base()) + 3 * (clip_edge(&self.cfg) as u64).pow(3);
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
