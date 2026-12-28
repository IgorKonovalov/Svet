//! Far-field lifecycle, event ingestion, window scroll and clip chunk upload sync in [`GpuWorld`].

use super::*;

impl GpuWorld {
    /// Draws levels 1 to `levels` of the far field from the next sync on, their windows around
    /// the focus ([`GpuWorld::set_focus`]); 0 drops the far field. `switch` is where levels 1 to
    /// 5 start along a ray and the far limit (index 5), voxels (the frame's `clip_switch`): the
    /// queue uploads the clip chunks each level draws before those the finer level covers. A
    /// change of the levels drops what the far field held and places it again.
    pub fn set_far(&mut self, levels: u8, switch: [f32; SWITCH_LEN]) {
        let levels = levels.min(svet_world::lod::CLIP_LEVELS);
        if self.cfg.clip_window == 0 {
            return;
        }
        if let Some(f) = self.far.as_mut()
            && f.levels == levels
        {
            f.absent_stale |= f.switch[N_LEVELS] != switch[N_LEVELS];
            f.switch = switch;
            return;
        }
        let had_far = self.far.is_some();
        if let Some(old) = self.far.take() {
            self.drop_far(old);
        }
        if had_far || levels > 0 {
            self.sun_terms().reset_far(levels);
        }
        if levels == 0 {
            self.level_materials = None;
            return;
        }
        let w = clip_edge(&self.cfg);
        let cube = (w * w * w) as usize;
        self.level_columns = columns::level_texture(&self.device, &self.queue, w as u32);
        self.level_materials = None;
        self.level_store = columns::level_store_textures(&self.device, w as u32);
        let square = (w * w) as usize;
        let mut table = vec![ABSENT; N_LEVELS * cube];
        table.truncate(usize::from(levels) * cube);
        let table_dirty = (0..table.len() as u32).collect();
        self.far = Some(FarState {
            levels,
            min: [[0; 3]; N_LEVELS],
            placed: [false; N_LEVELS],
            mesh: Some(MeshPool::new(
                &self.device,
                self.cfg.clip_quads,
                (N_LEVELS * cube) as u32,
            )),
            switch,
            view: None,
            held: HashMap::new(),
            pending: Default::default(),
            pending_cols: Default::default(),
            order: order::FarOrder::new(self.cfg.clip_window),
            arrived: Vec::new(),
            held_back: HashSet::new(),
            prepared: {
                let mut by_level: [ClipMeshes; N_LEVELS] = Default::default();
                for (at, m) in std::mem::take(&mut self.clip_meshes) {
                    let l = usize::from(at.level).saturating_sub(1);
                    if l < N_LEVELS {
                        by_level[l].insert(at, m);
                    }
                }
                by_level
            },
            sheets: Default::default(),
            column_cache: LevelColumnCache::new(w),
            dirty_columns: BTreeSet::new(),
            uploaded_columns: HashSet::new(),
            urgent_columns: BTreeSet::new(),
            table,
            table_dirty,
            absent: true,
            absent_witness: None,
            absent_focus: self.window.focus.0,
            absent_stale: true,
            scroll_deferred: false,
            radius: self.cfg.clip_window,
            ball: None,
            ball_inner: None,
            suppressed: HashSet::new(),
            evict_check: HashSet::new(),
            restore_check: HashSet::new(),
            last_draw_focus: self.window.focus.0,
            last_draw_switch: switch.map(f32::to_bits),
            last_near_min: self.window.min,
            marks: vec![1; N_LEVELS * square],
            marks_dirty: Vec::new(),
            marks_all: true,
            marks_stale: [true; N_LEVELS],
            marks_cursor: [0; N_LEVELS],
            flushed_uploaded_this_sync: false,
            liquid_chunks: HashSet::new(),
            stats: FarStats::default(),
        });
    }

    /// Frees every record and slot `far` held; its meshes not yet uploaded stay for the next
    /// far state.
    fn drop_far(&mut self, far: FarState) {
        for h in far.held.values() {
            self.free_clip_record(h.entry);
        }
        self.clip_meshes.clear();
        for map in far.prepared {
            self.clip_meshes.extend(map);
        }
    }

    /// Frees the record a clip chunk's table entry names, if any.
    fn free_clip_record(&mut self, entry: u32) {
        if entry == ABSENT || entry == EMPTY_BIT || entry & CLIP_UNIFORM_BIT != 0 {
            return;
        }
        self.free_record(entry & RECORD_MASK);
    }

    /// Takes the clip chunks a stream poll changed: its workers' meshes held until the upload,
    /// the loaded and patched clip chunks queued, the evicted ones freed.
    pub(in crate::gpu_world) fn take_clip_events(&mut self, events: &StreamEvents) {
        let Some(mut far) = self.far.take() else {
            self.hold_clip_meshes(events);
            return;
        };
        far.view = events.view;
        if far.ball != events.clip_ball || far.ball_inner != events.clip_ball_inner {
            far.ball = events.clip_ball;
            far.ball_inner = events.clip_ball_inner;
            for l in 0..N_LEVELS {
                far.mark_level_stale(l);
            }
        }
        for (at, p) in &events.clip_prepared {
            if let Ok(m) = p.0.clone().downcast::<ClipMesh>() {
                let l = usize::from(at.level).saturating_sub(1);
                if l < N_LEVELS {
                    far.prepared[l].insert(*at, m);
                }
            }
        }
        for &at in events.clip_loaded.iter().chain(&events.clip_patched) {
            if events.clip_patched.contains(&at) {
                let l = usize::from(at.level).saturating_sub(1);
                if l < N_LEVELS {
                    far.prepared[l].remove(&at);
                }
            }
            if at.level <= far.levels {
                far.pend(at);
            }
        }
        for &at in &events.clip_evicted {
            let l = usize::from(at.level).saturating_sub(1);
            if l < N_LEVELS {
                far.prepared[l].remove(&at);
            }
            far.unpend(at);
            far.dirty_columns
                .insert((at.level, [at.chunk.0[0], at.chunk.0[1]]));
            self.free_clip(&mut far, at);
        }
        self.far = Some(far);
    }

    /// Holds the workers' meshes while no far state exists: the clip chunks the stream loads
    /// before [`GpuWorld::set_far`] (the start-up's residency) are uploaded with them, not
    /// meshed on the render thread. Nothing is held when the mirror reserves no far field.
    fn hold_clip_meshes(&mut self, events: &StreamEvents) {
        if self.cfg.clip_window == 0 {
            return;
        }
        for (at, p) in &events.clip_prepared {
            if let Ok(m) = p.0.clone().downcast::<ClipMesh>() {
                self.clip_meshes.insert(*at, m);
            }
        }
        for at in events.clip_patched.iter().chain(&events.clip_evicted) {
            self.clip_meshes.remove(at);
        }
    }

    /// Frees clip chunk `at`'s record, quads and sheet and writes its entry absent.
    pub(super) fn free_clip(&mut self, far: &mut FarState, at: ClipCoord) {
        far.suppressed.remove(&at);
        far.evict_check.remove(&at);
        far.restore_check.remove(&at);
        let Some(h) = far.held.remove(&at) else {
            return;
        };
        far.liquid_chunks.remove(&at);
        self.free_clip_record(h.entry);
        let w = clip_edge(&self.cfg);
        let slot = slot_of(at, w);
        if h.draws
            && let Some(pool) = far.mesh.as_mut()
            && let Some(d) = pool.draws.remove(&slot)
        {
            pool.release(&d);
        }
        if far.table[slot as usize] != ABSENT {
            far.table[slot as usize] = ABSENT;
            far.table_dirty.push(slot);
            if at.level < far.levels {
                far.restore_check
                    .insert(ClipCoord::new(at.level + 1, at.chunk.0.map(|v| v >> 1)));
            }
        }
        let l = usize::from(at.level) - 1;
        let col = [at.chunk.0[0], at.chunk.0[1]];
        if let Some(s) = far.sheets[l].get_mut(&col)
            && s.remove(&at.chunk.0[2]).is_some()
        {
            far.column_cache.note_sheets_changed(at.level, col);
        }
        // The column's tops or its absent mark may change if it lies inside the live window.
        if in_window(at.chunk.0, far.min[l], w) {
            far.dirty_columns.insert((at.level, col));
            if h.draws {
                far.urgent_columns.insert((at.level, col));
            }
        }
        self.draw_uniform_beside(far, at);
    }

    /// The far field's part of a sync, after the near window's: the windows moved to the
    /// focus, the queue uploaded in its order ([`OrderKey`]) under the byte budget, and the
    /// table entries and column tiles written.
    pub(in crate::gpu_world) fn sync_far(
        &mut self,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) {
        let Some(mut far) = self.far.take() else {
            return;
        };
        profiling::scope!("mirror sync: far field");
        let from = (self.clock.read)(SyncPoint::Start);
        self.scroll(&mut far, world, from);
        self.place_arrived(&mut far, world, from);
        self.reconcile_evictions(&mut far);
        self.upload_queue(&mut far, world, enc, st, from);
        self.reconcile_draws(&mut far, world);
        self.flush_far(&mut far, from);
        self.far = Some(far);
    }

    /// Moves each level's window to the focus's clip chunk of that level, coarsest level first,
    /// slicing multi-level shifts inside `sync_budget_time` (ADR-0143).
    fn scroll(&mut self, far: &mut FarState, world: &World, from: std::time::Duration) {
        profiling::scope!("mirror sync: far scroll");
        let w = clip_edge(&self.cfg);
        let focus = self.window.focus.0;
        far.scroll_deferred = false;
        let mut scrolled_any = false;
        for k in (1..=far.levels).rev() {
            let l = usize::from(k) - 1;
            let n = 1i32 << k;
            let min = focus.map(|c| c.div_euclid(n) - self.cfg.clip_window);
            if far.placed[l] && far.min[l] == min {
                continue;
            }
            if scrolled_any && self.far_wall_spent_half(from) {
                far.scroll_deferred = true;
                break;
            }
            scrolled_any = true;
            let (old, was) = (far.min[l], far.placed[l]);
            far.min[l] = min;
            far.placed[l] = true;
            far.mark_level_stale(l);
            if k == far.levels {
                far.absent_stale = true;
            }
            far.stats.moves[l] += u64::from(was);
            let leaving: Vec<ClipCoord> = if was {
                let old_box = ChunkExtent::new(old, old.map(|v| v + w));
                let new_box = ChunkExtent::new(min, min.map(|v| v + w));
                let overlap: i64 = (0..3)
                    .map(|a| {
                        let lo = old[a].max(min[a]);
                        let hi = (old[a] + w).min(min[a] + w);
                        i64::from((hi - lo).max(0))
                    })
                    .product();
                let vol = i64::from(w).pow(3);
                if (vol - overlap) as u64 <= far.held.len() as u64 {
                    window::box_difference(old_box, new_box)
                        .into_iter()
                        .map(|c| ClipCoord::new(k, c.0))
                        .filter(|&at| far.table[slot_of(at, w) as usize] != ABSENT)
                        .collect()
                } else {
                    far.held
                        .keys()
                        .filter(|at| at.level == k && !in_window(at.chunk.0, min, w))
                        .copied()
                        .collect()
                }
            } else {
                far.held
                    .keys()
                    .filter(|at| at.level == k && !in_window(at.chunk.0, min, w))
                    .copied()
                    .collect()
            };
            for at in leaving {
                self.free_clip(far, at);
            }
            debug_assert!(
                !far.held
                    .keys()
                    .any(|at| at.level == k && !in_window(at.chunk.0, min, w)),
                "slab eviction left out-of-window level-{k} clip chunks in far.held"
            );
            let pending_cols = &mut far.pending_cols[l];
            far.pending[l].retain(|&at| {
                let keep = in_window(at.chunk.0, min, w);
                if !keep {
                    let col = [at.chunk.0[0], at.chunk.0[1]];
                    if let std::collections::hash_map::Entry::Occupied(mut e) =
                        pending_cols.entry(col)
                    {
                        if *e.get() <= 1 {
                            e.remove();
                        } else {
                            *e.get_mut() -= 1;
                        }
                    }
                }
                keep
            });
            if !far.prepared[l].is_empty() {
                far.prepared[l].retain(|at, _| in_window(at.chunk.0, min, w));
            }
            self.sun_terms().place(k, [min[0], min[1]]);
            far.column_cache.place(k, [min[0], min[1]]);
            // Dirty only the newly entering 2D column slab instead of scanning all W^2 columns.
            if was {
                let (x0, x1) = (min[0], min[0] + w);
                let (y0, y1) = (min[1], min[1] + w);
                let (ox0, ox1) = (old[0], old[0] + w);
                let (oy0, oy1) = (old[1], old[1] + w);
                for y in y0..y1 {
                    if y >= oy0 && y < oy1 {
                        let lo = ox0.clamp(x0, x1);
                        let hi = ox1.clamp(x0, x1);
                        for x in x0..lo {
                            far.dirty_columns.insert((k, [x, y]));
                        }
                        for x in hi..x1 {
                            far.dirty_columns.insert((k, [x, y]));
                        }
                    } else {
                        for x in x0..x1 {
                            far.dirty_columns.insert((k, [x, y]));
                        }
                    }
                }
            } else {
                for y in min[1]..min[1] + w {
                    for x in min[0]..min[0] + w {
                        far.dirty_columns.insert((k, [x, y]));
                    }
                }
            }
            for at in world.clips_in_window(k, min, w, was.then_some(old)) {
                far.pend(at);
            }
        }
    }

    /// Uploads the queued clip chunks in coarse ring-bucketed [`OrderKey`] order until the
    /// sync's byte or time budget is spent or the records or the quad pool are full (ADR-0143).
    fn upload_queue(
        &mut self,
        far: &mut FarState,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
        from: std::time::Duration,
    ) {
        if far.pending_len() == 0 {
            return;
        }
        if self.far_wall_spent(from) {
            far.stats.stopped[0] += 1;
            far.flushed_uploaded_this_sync = false;
            return;
        }
        profiling::scope!("mirror sync: far upload");
        let pending_lens = std::array::from_fn(|l| far.pending[l].len());
        far.order.sync_params(
            self.window.focus.0,
            far.switch.map(f32::to_bits),
            far.view,
            far.levels,
            pending_lens,
        );
        let budget = self.cfg.sync_budget_bytes;
        let w = clip_edge(&self.cfg);
        let mut uploaded_any = false;
        let mut flushed_in_upload = false;
        loop {
            if st.bytes >= budget {
                far.stats.stopped[1] += 1;
                break;
            }
            if uploaded_any && self.far_wall_spent(from) {
                far.stats.stopped[0] += u64::from(far.pending_len() > 0);
                break;
            }
            let at = {
                profiling::scope!("mirror sync: far upload: order");
                let time_budget = self.cfg.sync_budget_time;
                let clock = &mut self.clock;
                far.order
                    .pop_next(far.levels, &far.pending, &far.held_back, || {
                        time_budget.is_some_and(|b| {
                            (clock.read)(SyncPoint::Start).saturating_sub(from) >= b
                        })
                    })
            };
            let Some(at) = at else {
                if far.pending_len() > far.held_back.len() && self.far_wall_spent(from) {
                    far.stats.stopped[0] += 1;
                }
                break;
            };
            if self.far_wall_spent(from) {
                far.order.push(at);
                far.stats.stopped[0] += 1;
                break;
            }
            let up = {
                profiling::scope!("mirror sync: far upload: writes");
                self.upload_clip(far, world, at, enc, st)
            };
            match up {
                Ok(()) => {
                    far.unpend(at);
                    uploaded_any = true;
                    // Flush this drawn chunk's column inside `sync_budget_time` so column
                    // texture uploads never pile up past the frame's time budget (ADR-0143).
                    if !far.uploaded_columns.is_empty() {
                        let mut cols: Vec<(u8, [i32; 2])> = far.uploaded_columns.drain().collect();
                        cols.sort_unstable();
                        for (k, col) in cols {
                            far.urgent_columns.remove(&(k, col));
                            far.dirty_columns.remove(&(k, col));
                            if self.flush_column(far, k, col, w) {
                                flushed_in_upload = true;
                            }
                        }
                    }
                }
                Err(r) => {
                    far.stats.deferred_syncs += 1;
                    far.stats.refused[r as usize] += 1;
                    // Put the refused chunk back for the next sync without re-scanning pending.
                    far.order.push(at);
                    break;
                }
            }
            if self.far_time_spent(from) {
                far.stats.stopped[0] += u64::from(far.pending_len() > 0);
                break;
            }
        }
        far.flushed_uploaded_this_sync = flushed_in_upload;
    }

    /// Uploads clip chunk `at` (again, when held): its entry, its record and slots for
    /// `Cells`, its quads; `Err` with the one that had no room, the records or the quad pool,
    /// with nothing of it held.
    fn upload_clip(
        &mut self,
        far: &mut FarState,
        world: &World,
        at: ClipCoord,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), Refusal> {
        let w = clip_edge(&self.cfg);
        let l = usize::from(at.level) - 1;
        if at.level > far.levels || !in_window(at.chunk.0, far.min[l], w) {
            return Ok(());
        }
        self.free_clip(far, at);
        let Some(chunk) = world.clip(at) else {
            return Ok(());
        };
        self.mats.sync_flags(&world.materials());
        let prepared = match &*chunk {
            ClipChunk::Cells(_) => match far.prepared[l].get(&at) {
                Some(m) if m.flags_key == self.mats.key => Some(std::sync::Arc::clone(m)),
                Some(_) => {
                    far.prepared[l].remove(&at);
                    None
                }
                None => None,
            },
            ClipChunk::Uniform(_) => None,
        };
        let entry = match &*chunk {
            ClipChunk::Uniform(m) => free::uniform_entry(world, *m),
            ClipChunk::Cells(ch) => {
                match self.upload_clip_record(ch, prepared.as_deref(), enc, st) {
                    Ok(e) => e,
                    Err(_) => return Err(Refusal::Records),
                }
            }
        };
        enum ClipQuads {
            Prepared(std::sync::Arc<ClipMesh>),
            Owned(Vec<[u32; 2]>),
            Uniform([[u32; 2]; 6]),
            Empty,
        }
        let suppress = self.clip_draw_suppressed(far, at);
        let mut suppressed_draw = false;
        let quads_holder = match &*chunk {
            ClipChunk::Cells(_) => {
                if suppress {
                    suppressed_draw = entry & EMPTY_BIT == 0;
                    match prepared {
                        Some(m) => ClipQuads::Prepared(m),
                        None => ClipQuads::Empty,
                    }
                } else {
                    match prepared {
                        Some(m) => ClipQuads::Prepared(m),
                        None => {
                            far.stats.meshed += 1;
                            ClipQuads::Owned(mesh_alone(world, &chunk))
                        }
                    }
                }
            }
            ClipChunk::Uniform(m) if !shows_a_side(entry) && uniform_drawn(far, at, w) => {
                if suppress {
                    suppressed_draw = true;
                    ClipQuads::Empty
                } else {
                    ClipQuads::Uniform(uniform_quads(*m))
                }
            }
            ClipChunk::Uniform(_) => ClipQuads::Empty,
        };
        let quads: &[[u32; 2]] = if suppress {
            &[]
        } else {
            match &quads_holder {
                ClipQuads::Prepared(m) => &m.quads,
                ClipQuads::Owned(v) => v,
                ClipQuads::Uniform(u) => u,
                ClipQuads::Empty => &[],
            }
        };
        let slot = slot_of(at, w);
        let draws = !quads.is_empty();
        if draws {
            if !self.write_draw(far, at, slot, quads) {
                self.free_clip_record(entry);
                return Err(Refusal::Quads);
            }
            far.uploaded_columns
                .insert((at.level, [at.chunk.0[0], at.chunk.0[1]]));
        }
        let quad_bytes = quads.len() as u64 * QUAD_BYTES;
        let prep_entry = match quads_holder {
            ClipQuads::Prepared(m) => {
                far.prepared[l].remove(&at);
                if !suppress {
                    far.stats.worker_meshes += 1;
                } else {
                    suppressed_draw = !m.quads.is_empty();
                }
                let has_liquid = m.has_liquid;
                let sheet = match std::sync::Arc::try_unwrap(m) {
                    Ok(owned) => owned.sheet,
                    Err(shared) => shared.sheet.clone(),
                };
                Some((sheet, has_liquid))
            }
            _ => None,
        };
        self.hold_clip_entry(far, at, &chunk, entry, draws, prep_entry);
        if suppressed_draw {
            far.suppressed.insert(at);
        } else {
            far.suppressed.remove(&at);
        }
        far.stats.uploaded += 1;
        st.bytes += quad_bytes + CHUNK_ENTRY_BYTES + 4;
        Ok(())
    }

    /// Holds clip chunk `at` with table entry `entry`: the entry, its column's sheet, and
    /// the draws of the uniform solid chunks beside it.
    pub(super) fn hold_clip_entry(
        &mut self,
        far: &mut FarState,
        at: ClipCoord,
        chunk: &ClipChunk,
        entry: u32,
        draws: bool,
        prepared: Option<(Option<ClipSheet>, bool)>,
    ) {
        let slot = slot_of(at, clip_edge(&self.cfg));
        far.held.insert(at, Held { entry, draws });
        let (prep_sheet, prep_liquid) = match prepared {
            Some((sheet, has_liquid)) => (Some(sheet), Some(has_liquid)),
            None => (None, None),
        };
        if self.mats.has_liquid {
            let has_liq = match prep_liquid {
                Some(v) => v,
                None => match chunk {
                    ClipChunk::Uniform(m) => self.mats.liquid[usize::from(*m)],
                    ClipChunk::Cells(ch) => {
                        (0..CHUNK_BRICKS).any(|i| self.mats.brick_has_liquid(ch.brick(i)))
                    }
                },
            };
            if has_liq {
                far.liquid_chunks.insert(at);
            } else {
                far.liquid_chunks.remove(&at);
            }
        }
        let was_absent = far.table[slot as usize] == ABSENT;
        far.table[slot as usize] = entry;
        far.table_dirty.push(slot);
        if was_absent && entry != ABSENT && at.level < far.levels {
            far.evict_check
                .insert(ClipCoord::new(at.level + 1, at.chunk.0.map(|v| v >> 1)));
        }
        let col = [at.chunk.0[0], at.chunk.0[1]];
        let sheet = match prep_sheet {
            Some(s) => s,
            None => columns::clip_sheet(at.level, at.chunk.0[2], chunk, &self.mats),
        };
        if let Some(s) = sheet {
            far.sheets[usize::from(at.level) - 1]
                .entry(col)
                .or_default()
                .insert(at.chunk.0[2], s);
            far.column_cache.note_sheets_changed(at.level, col);
        }
        // The column's tops or its absent mark may change.
        far.dirty_columns.insert((at.level, col));
        self.draw_uniform_beside(far, at);
    }

    /// Writes `quads` into a range of the pool and clip chunk `at`'s draw at `slot`; false
    /// when the pool has no room.
    fn write_draw(&self, far: &mut FarState, at: ClipCoord, slot: u32, quads: &[[u32; 2]]) -> bool {
        let pool = far.mesh.as_mut().expect("set_far makes the pool");
        let Some(first) = pool.alloc(quads.len() as u32) else {
            return false;
        };
        pool.hold_indices(&self.device, &self.queue, quads.len() as u32);
        self.queue.write_buffer(
            &pool.quads,
            u64::from(first) * QUAD_BYTES,
            bytemuck::cast_slice(quads),
        );
        let lo = at.min_voxel();
        let span = at.span();
        let entry = [
            lo[0] as i32,
            lo[1] as i32,
            lo[2] as i32,
            i32::from(at.level),
        ];
        self.queue.write_buffer(
            &pool.chunks,
            u64::from(slot) * CHUNK_ENTRY_BYTES,
            bytemuck::cast_slice(&entry),
        );
        let [qlo, qhi] = quad_bounds(quads);
        let cell = span / 64;
        let (ends, plane) = directions(quads);
        pool.draws.insert(
            slot,
            DrawChunk {
                first,
                ends,
                plane: std::array::from_fn(|s| (lo[s % 3] + i64::from(plane[s]) * cell) as f32),
                slot,
                level: at.level,
                chunk: at.chunk.0,
                min: [0, 1, 2].map(|a| (lo[a] + i64::from(qlo[a]) * cell) as f32),
                max: [0, 1, 2].map(|a| (lo[a] + i64::from(qhi[a]) * cell) as f32),
            },
        );
        true
    }

    /// Whether the far field's part of the sync, begun at `from` on the sync clock, has spent
    /// the sync's time budget: its own, after the near window's, so a near window that spent
    /// its budget leaves the far field one upload, not none.
    pub(super) fn far_time_spent(&mut self, from: std::time::Duration) -> bool {
        self.cfg.sync_budget_time.is_some_and(|budget| {
            (self.clock.read)(SyncPoint::Uploaded).saturating_sub(from) >= budget
        })
    }

    /// Wall-clock time check (`SyncPoint::Start`) for far-field bookkeeping (`scroll`,
    /// `restale_marks`, `order` classification, freed `urgent_columns`) so real runs obey
    /// `sync_budget_time` without advancing synthetic `SyncPoint::Uploaded` stepping clocks.
    pub(super) fn far_wall_spent(&mut self, from: std::time::Duration) -> bool {
        self.cfg.sync_budget_time.is_some_and(|budget| {
            (self.clock.read)(SyncPoint::Start).saturating_sub(from) >= budget
        })
    }

    /// Half-budget wall-clock check (`SyncPoint::Start`) used between clip levels in `scroll`
    /// so multi-level shifts leave room for `place_arrived`, `upload_queue` and `flush_far`
    /// inside `sync_budget_time` (ADR-0143).
    pub(super) fn far_wall_spent_half(&mut self, from: std::time::Duration) -> bool {
        self.cfg.sync_budget_time.is_some_and(|budget| {
            (self.clock.read)(SyncPoint::Start).saturating_sub(from) >= budget / 2
        })
    }

    /// Gives or takes the draw of each uniform solid clip chunk beside `at`, whose table
    /// entry just changed: six fixed quads while one of its neighbours is `Cells` or uniform
    /// air ([`uniform_drawn`]), none otherwise. No mesh call; a full pool leaves it undrawn
    /// until a neighbour changes again.
    fn draw_uniform_beside(&self, far: &mut FarState, at: ClipCoord) {
        let w = clip_edge(&self.cfg);
        let min = far.min[usize::from(at.level) - 1];
        for n in beside(at) {
            if !in_window(n.chunk.0, min, w) {
                continue;
            }
            let Some(h) = far.held.get(&n).copied() else {
                continue;
            };
            if shows_a_side(h.entry) {
                continue;
            }
            let want = uniform_drawn(far, n, w);
            if want == (h.draws || far.suppressed.contains(&n)) {
                continue;
            }
            let slot = slot_of(n, w);
            let draws = if want {
                if self.clip_draw_suppressed(far, n) {
                    far.suppressed.insert(n);
                    false
                } else {
                    far.suppressed.remove(&n);
                    let m = (h.entry & MATERIAL_MASK) as MaterialId;
                    let drawn = self.write_draw(far, n, slot, &uniform_quads(m));
                    far.stats.refused[2] += u64::from(!drawn);
                    drawn
                }
            } else {
                far.suppressed.remove(&n);
                if h.draws {
                    let pool = far.mesh.as_mut().expect("set_far makes the pool");
                    if let Some(d) = pool.draws.remove(&slot) {
                        pool.release(&d);
                    }
                }
                false
            };
            far.held.insert(n, Held { draws, ..h });
        }
    }

    /// One `Cells` clip chunk's record and 1-unit (`64 B`) opaque-mask slots (`far_sun.wgsl`'s
    /// `record_cell_solid` reads only per-cell opacity): all-empty bricks write `0`, all-opaque
    /// bricks (including multi-material solid bricks) write sentinel `1` (`0` pool units), and
    /// mixed surface bricks take 1 unit from `bin_of(1)`. On a failure what it took is freed.
    fn upload_clip_record(
        &mut self,
        ch: &svet_world::layout::Chunk,
        prepared: Option<&ClipMesh>,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<u32, GpuWorldError> {
        let rec = self.recs.alloc(self.pool.layout.reserved_records)?;
        let base = rec as usize * RECORD_WORDS;
        self.recs.entries[base..base + RECORD_WORDS].fill(0);
        let k = bin_of(1);
        if let Some(prep) = prepared {
            let mut mixed_idx = 0usize;
            for (w, &non_empty) in prep.non_empty_bricks.iter().enumerate() {
                let mut bits = non_empty;
                let mixed_w = prep.mixed_bricks[w];
                while bits != 0 {
                    let b = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let i = w * 64 + b;
                    let entry = if (mixed_w >> b) & 1 != 0 {
                        let words = &prep.mixed_masks[mixed_idx];
                        mixed_idx += 1;
                        match self.pool.alloc(k) {
                            Ok(u) => {
                                self.stage(k, u, words, enc, st);
                                st.bytes += UNIT_BYTES;
                                st.bricks += 1;
                                FULL_BIT | (1 << CLASS_SHIFT) | u
                            }
                            Err(e) => {
                                self.free_record(rec);
                                return Err(e);
                            }
                        }
                    } else {
                        1
                    };
                    self.recs.entries[base + ENTRY_WORD + i] = entry;
                }
            }
            debug_assert_eq!(mixed_idx, prep.mixed_masks.len());
        } else {
            for i in 0..CHUNK_BRICKS {
                let entry = match self.mats.clip_brick_mask(ch.brick(i)) {
                    ClipBrickMask::AllEmpty => 0,
                    ClipBrickMask::AllOpaque => 1,
                    ClipBrickMask::Mask(words) => match self.pool.alloc(k) {
                        Ok(u) => {
                            self.stage(k, u, &words, enc, st);
                            st.bytes += UNIT_BYTES;
                            st.bricks += 1;
                            FULL_BIT | (1 << CLASS_SHIFT) | u
                        }
                        Err(e) => {
                            self.free_record(rec);
                            return Err(e);
                        }
                    },
                };
                self.recs.entries[base + ENTRY_WORD + i] = entry;
            }
        }
        let empty = self.recs.write_bits(base);
        self.stage_record(rec, enc, st);
        st.bytes += RECORD_BYTES;
        Ok(rec | if empty { EMPTY_BIT } else { 0 })
    }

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
    fn reconcile_evictions(&self, far: &mut FarState) {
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
    fn reconcile_draws(&self, far: &mut FarState, world: &World) {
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
            } else if let Some(chunk) = world.clip(at) {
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
pub(super) fn clip_nearest_from_focus(at: ClipCoord, focus: [i32; 3]) -> f64 {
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
pub(super) fn clip_farthest_from_focus(at: ClipCoord, focus: [i32; 3]) -> f64 {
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
