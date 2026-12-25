//! Far-field lifecycle, event ingestion, window scroll and clip chunk upload sync in [`GpuWorld`].

use super::*;

impl GpuWorld {
    /// Draws levels 1 to `levels` of the far field from the next sync on, their windows around
    /// the focus ([`GpuWorld::set_focus`]); 0 drops the far field. `switch` is where levels 1 to
    /// 3 start along a ray and the far limit, voxels (the frame's `clip_switch`): the queue
    /// uploads the clip chunks each level draws before those the finer level covers. A change
    /// of the levels drops what the far field held and places it again.
    pub fn set_far(&mut self, levels: u8, switch: [f32; 4]) {
        let levels = levels.min(svet_world::lod::CLIP_LEVELS);
        if self.cfg.clip_window == 0 {
            return;
        }
        if let Some(f) = self.far.as_mut()
            && f.levels == levels
        {
            f.absent_stale |= f.switch[3] != switch[3];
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
        self.level_columns = columns::level_texture(&self.device, w as u32);
        self.level_materials = None;
        self.level_store = columns::level_store_textures(&self.device, w as u32);
        let square = (w * w) as usize;
        let mut table = vec![ABSENT; 3 * cube];
        table.truncate(usize::from(levels) * cube);
        let table_dirty = (0..table.len() as u32).collect();
        self.far = Some(FarState {
            levels,
            min: [[0; 3]; 3],
            placed: [false; 3],
            mesh: Some(MeshPool::new(
                &self.device,
                self.cfg.clip_quads,
                (3 * cube) as u32,
            )),
            switch,
            view: None,
            held: HashMap::new(),
            pending: HashSet::new(),
            order: BTreeSet::new(),
            order_at: None,
            arrived: Vec::new(),
            held_back: HashSet::new(),
            prepared: std::mem::take(&mut self.clip_meshes),
            sheets: Default::default(),
            column_cache: LevelColumnCache::new(w),
            dirty_columns: BTreeSet::new(),
            urgent_columns: HashSet::new(),
            table,
            table_dirty,
            absent: true,
            absent_stale: true,
            radius: self.cfg.clip_window,
            ball: None,
            marks: vec![1; 3 * square],
            marks_dirty: Vec::new(),
            marks_all: true,
            marks_stale: [true; 3],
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
        self.clip_meshes = far.prepared;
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
        if far.ball != events.clip_ball {
            far.ball = events.clip_ball;
            far.marks_stale = [true; 3];
        }
        for (at, p) in &events.clip_prepared {
            if let Ok(m) = p.0.clone().downcast::<ClipMesh>() {
                far.prepared.insert(*at, m);
            }
        }
        for &at in events.clip_loaded.iter().chain(&events.clip_patched) {
            if events.clip_patched.contains(&at) {
                far.prepared.remove(&at);
            }
            if at.level <= far.levels {
                far.pend(at);
            }
        }
        for &at in &events.clip_evicted {
            far.prepared.remove(&at);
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
        }
        let l = usize::from(at.level) - 1;
        let col = [at.chunk.0[0], at.chunk.0[1]];
        if let Some(s) = far.sheets[l].get_mut(&col)
            && s.remove(&at.chunk.0[2]).is_some()
        {
            far.column_cache.note_sheets_changed(at.level, col);
        }
        // The column's tops or its absent mark may change.
        far.dirty_columns.insert((at.level, col));
        if h.draws && in_window(at.chunk.0, far.min[l], w) {
            far.urgent_columns.insert((at.level, col));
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
        self.scroll(&mut far, world);
        // The free entries' time is no part of the far field's budget.
        let before = (self.clock.read)(SyncPoint::Start);
        self.place_arrived(&mut far, world);
        let from = from + (self.clock.read)(SyncPoint::Start).saturating_sub(before);
        self.upload_queue(&mut far, world, enc, st, from);
        self.flush_far(&mut far, from);
        self.far = Some(far);
    }

    /// Moves each level's window to the focus's clip chunk of that level.
    fn scroll(&mut self, far: &mut FarState, world: &World) {
        profiling::scope!("mirror sync: far scroll");
        let w = clip_edge(&self.cfg);
        let focus = self.window.focus.0;
        for k in 1..=far.levels {
            let l = usize::from(k) - 1;
            let n = 1i32 << k;
            let min = focus.map(|c| c.div_euclid(n) - self.cfg.clip_window);
            if far.placed[l] && far.min[l] == min {
                continue;
            }
            let (old, was) = (far.min[l], far.placed[l]);
            far.min[l] = min;
            far.placed[l] = true;
            far.marks_stale[l] = true;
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
            let order_at = far.order_at;
            far.pending.retain(|&at| {
                let keep = at.level != k || in_window(at.chunk.0, min, w);
                if !keep && let Some(o) = order_at {
                    far.order.remove(&(order_key(at, o), at));
                }
                keep
            });
            far.prepared
                .retain(|at, _| at.level != k || in_window(at.chunk.0, min, w));
            self.sun_terms().place(k, [min[0], min[1]]);
            far.column_cache.place(k, [min[0], min[1]]);
            for y in min[1]..min[1] + w {
                for x in min[0]..min[0] + w {
                    if !(was && in_window([x, y, old[2]], old, w)) {
                        far.dirty_columns.insert((k, [x, y]));
                    }
                }
            }
            for at in world.clips_in_window(k, min, w, was.then_some(old)) {
                far.pend(at);
            }
        }
    }

    /// Uploads the queued clip chunks in [`OrderKey`]'s order until the sync's byte budget is
    /// spent or the records or the quad pool are full.
    fn upload_queue(
        &mut self,
        far: &mut FarState,
        world: &World,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
        from: std::time::Duration,
    ) {
        if far.pending.is_empty() {
            return;
        }
        profiling::scope!("mirror sync: far upload");
        let at_now: OrderAt = (
            self.window.focus.0,
            far.switch.map(f32::to_bits),
            far.view,
            far.levels,
        );
        if far.order_at != Some(at_now) {
            profiling::scope!("mirror sync: far upload: order");
            far.order_at = Some(at_now);
            far.order = far
                .pending
                .iter()
                .map(|&at| (order_key(at, at_now), at))
                .collect();
        }
        let budget = self.cfg.sync_budget_bytes;
        loop {
            if st.bytes >= budget {
                far.stats.stopped[1] += 1;
                break;
            }
            let Some(&(_, at)) = far.order.iter().find(|(_, at)| !far.held_back.contains(at))
            else {
                break;
            };
            let up = {
                profiling::scope!("mirror sync: far upload: writes");
                self.upload_clip(far, world, at, enc, st)
            };
            match up {
                Ok(()) => far.unpend(at),
                Err(r) => {
                    far.stats.deferred_syncs += 1;
                    far.stats.refused[r as usize] += 1;
                    break;
                }
            }
            if self.far_time_spent(from) {
                far.stats.stopped[0] += u64::from(!far.pending.is_empty());
                break;
            }
        }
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
            ClipChunk::Cells(_) => match far.prepared.get(&at) {
                Some(m) if m.flags_key == self.mats.key => Some(std::sync::Arc::clone(m)),
                Some(_) => {
                    far.prepared.remove(&at);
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
        let quads_holder = match &*chunk {
            ClipChunk::Cells(_) => match prepared {
                Some(m) => ClipQuads::Prepared(m),
                None => {
                    far.stats.meshed += 1;
                    ClipQuads::Owned(mesh_alone(world, &chunk))
                }
            },
            ClipChunk::Uniform(m) if !shows_a_side(entry) && uniform_drawn(far, at, w) => {
                ClipQuads::Uniform(uniform_quads(*m))
            }
            ClipChunk::Uniform(_) => ClipQuads::Empty,
        };
        let quads: &[[u32; 2]] = match &quads_holder {
            ClipQuads::Prepared(m) => &m.quads,
            ClipQuads::Owned(v) => v,
            ClipQuads::Uniform(u) => u,
            ClipQuads::Empty => &[],
        };
        let slot = slot_of(at, w);
        let draws = !quads.is_empty();
        if draws {
            if !self.write_draw(far, at, slot, quads) {
                self.free_clip_record(entry);
                return Err(Refusal::Quads);
            }
            far.urgent_columns
                .insert((at.level, [at.chunk.0[0], at.chunk.0[1]]));
        }
        let quad_bytes = quads.len() as u64 * QUAD_BYTES;
        let prep_entry = match quads_holder {
            ClipQuads::Prepared(m) => {
                far.prepared.remove(&at);
                far.stats.worker_meshes += 1;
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
        far.table[slot as usize] = entry;
        far.table_dirty.push(slot);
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

    /// Gives or takes the draw of each uniform solid clip chunk beside `at`, whose table
    /// entry just changed: six fixed quads while one of its neighbours is `Cells` or uniform
    /// air ([`uniform_drawn`]), none otherwise. No mesh call; a full pool leaves it undrawn
    /// until a neighbour changes again.
    fn draw_uniform_beside(&self, far: &mut FarState, at: ClipCoord) {
        let w = clip_edge(&self.cfg);
        for n in beside(at) {
            let Some(h) = far.held.get(&n).copied() else {
                continue;
            };
            if shows_a_side(h.entry) {
                continue;
            }
            let want = uniform_drawn(far, n, w);
            if want == h.draws {
                continue;
            }
            let slot = slot_of(n, w);
            let draws = if want {
                let m = (h.entry & MATERIAL_MASK) as MaterialId;
                let drawn = self.write_draw(far, n, slot, &uniform_quads(m));
                far.stats.refused[2] += u64::from(!drawn);
                drawn
            } else {
                let pool = far.mesh.as_mut().expect("set_far makes the pool");
                if let Some(d) = pool.draws.remove(&slot) {
                    pool.release(&d);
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
}
