//! Read-only queries, stats and diagnostic readings over the far field in [`GpuWorld`].

use super::*;

impl GpuWorld {
    /// The table's first level entry: the near window's entries come first.
    pub(crate) fn clip_table_base(&self) -> u32 {
        self.window.table.len() as u32
    }

    /// The level windows' edge `W` in clip chunks.
    pub(crate) fn clip_window_edge(&self) -> i32 {
        clip_edge(&self.cfg)
    }

    /// The far field, if levels are set: its levels and windows, for the far uniform.
    pub(crate) fn far(&self) -> Option<&FarState> {
        self.far.as_ref()
    }

    /// Whether every finer chunk under level-`k` clip chunk `chunk` has its table entry written
    /// (present or uniform air): for `k == 1`, its `2x2x2` level-0 near chunks in the mirror's
    /// near chunk table (Plan 0161 Phase 2); for `k` 2..=5, its `2x2x2` level-`k - 1` clip
    /// chunks. Where any child is absent, the raster draws level `k` inside its start in its
    /// place (`far_raster.wgsl`).
    pub(crate) fn finer_mirrored(&self, k: u8, chunk: [i32; 3]) -> bool {
        if k == 1 {
            return self.near_children_mirrored(chunk);
        }
        let Some(f) = self.far.as_ref() else {
            return true;
        };
        self.finer_mirrored_with(f, k, chunk)
    }

    /// [`Self::finer_mirrored`] operating on a borrowed [`FarState`] while `self.far` is taken
    /// inside `sync_far`.
    pub(super) fn finer_mirrored_with(&self, far: &FarState, k: u8, chunk: [i32; 3]) -> bool {
        if k == 1 {
            return self.near_children_mirrored(chunk);
        }
        let w = clip_edge(&self.cfg);
        let finer = k - 1;
        let min = far.min[usize::from(finer) - 1];
        (0..8).all(|i| {
            let c = [0, 1, 2].map(|a| 2 * chunk[a] + (i >> a & 1));
            in_window(c, min, w)
                && far.table[slot_of(ClipCoord::new(finer, c), w) as usize] != ABSENT
        })
    }

    fn near_children_mirrored(&self, chunk: [i32; 3]) -> bool {
        let min = self.window.min;
        let size = self.window.size;
        (0..8).all(|i| {
            let c = [0, 1, 2].map(|a| 2 * chunk[a] + (i >> a & 1));
            let in_win = (0..3).all(|a| c[a] >= min[a] && c[a] < min[a] + size[a]);
            if !in_win {
                return false;
            }
            let wr = [0, 1, 2].map(|a| c[a].rem_euclid(size[a]) as usize);
            let idx = wr[0] + size[0] as usize * (wr[1] + size[1] as usize * wr[2]);
            self.window.table[idx] != ABSENT
        })
    }

    /// The clip chunks waiting for an upload by the pool's range each takes: per bin with one,
    /// its range in quads and the chunks (a worker's mesh where one came, else meshed alone
    /// from `world`; uniform solid chunks as six quads). A reading: it may mesh on the caller's
    /// thread (`debug::far_pending_need`).
    pub(crate) fn far_pending_need(&self, world: &World) -> Vec<[u64; 2]> {
        let Some(f) = self.far.as_ref() else {
            return Vec::new();
        };
        let mut by = BTreeMap::<u32, u64>::new();
        for at in f.iter_pending() {
            let l = usize::from(at.level).saturating_sub(1);
            let n = match f.prepared.get(l).and_then(|m| m.get(&at)) {
                Some(m) => m.quads.len(),
                None => clip_quads(world, at).unwrap_or(0),
            };
            if let Some(r) = range_quads(n as u32).filter(|_| n > 0) {
                *by.entry(r).or_default() += 1;
            }
        }
        by.into_iter().map(|(r, n)| [u64::from(r), n]).collect()
    }

    /// Whether the far field's coarsest level has an absent table entry inside the far limit's
    /// ball: a clip chunk not yet mirrored that the hit pass's haze walk may cross
    /// (`far_field.wgsl`'s `far_haze_walk`); false with no far field set.
    pub(crate) fn far_absent(&self) -> bool {
        self.far.as_ref().is_some_and(|f| f.absent)
    }

    /// Calls `f` with each clip chunk waiting for an upload.
    pub(crate) fn for_each_pending_clip(&self, mut f: impl FnMut(ClipCoord)) {
        if let Some(far) = self.far.as_ref() {
            far.iter_pending().for_each(&mut f);
        }
    }

    /// Holds clip chunk `at` out of the mirror (`on`): freed and kept pending, never uploaded
    /// while held; released (`!on`), the next sync uploads it (`debug::hold_clip`).
    pub(crate) fn hold_clip(&mut self, at: ClipCoord, on: bool) {
        let Some(mut far) = self.far.take() else {
            return;
        };
        if on {
            far.held_back.insert(at);
            if far.held.contains_key(&at) {
                self.free_clip(&mut far, at);
            }
            far.pend(at);
        } else {
            far.held_back.remove(&at);
            if far.pending_contains(at) {
                far.order.push(at);
            }
        }
        self.far = Some(far);
    }

    /// Whether clip chunk `at` is mirrored: held by the far field with no upload of it pending;
    /// `false` with no far field set.
    pub fn clip_mirrored(&self, at: ClipCoord) -> bool {
        self.far
            .as_ref()
            .is_some_and(|f| f.held.contains_key(&at) && !f.pending_contains(at))
    }

    /// Pending far-field clip uploads plus dirty far-field column tiles, in O(1)
    /// (matches `FarStats::pending` without scanning `held`).
    pub fn far_pending(&self) -> u64 {
        self.far.as_ref().map_or(0, FarState::total_pending)
    }

    /// Pending far-field clip uploads plus dirty far-field column tiles per clip level
    /// (`[L1..=L5]`); `None` when the far field is not set.
    pub fn far_pending_by_level(&self) -> Option<[u64; N_LEVELS]> {
        let f = self.far.as_ref()?;
        let mut out = std::array::from_fn(|l| f.pending[l].len() as u64);
        for &(k, _) in f
            .dirty_columns
            .iter()
            .chain(&f.urgent_columns)
            .chain(&f.uploaded_columns)
        {
            if let Some(slot) = out.get_mut(usize::from(k).saturating_sub(1)) {
                *slot += 1;
            }
        }
        Some(out)
    }

    /// The far field's clip chunks the last frame's view would draw (inside the frustum and
    /// their level's ring) that wait for an upload, uniform air in `world` aside: each a hole
    /// the coarser level covers, or sky where none does. 0 before a frame with the far field
    /// drawn.
    pub fn far_unmirrored_in_view(&self, frame: &crate::Frame, world: &World) -> u32 {
        crate::frame::far_field::unmirrored_in_view(frame.last_far_view(), self, world)
    }

    /// The far field's counts: what it holds, waits on, and has moved; `None` with no far field
    /// set.
    pub fn far_stats(&self) -> Option<FarStats> {
        let f = self.far.as_ref()?;
        let mut s = f.stats.clone();
        s.levels = f.levels;
        s.pending = f.total_pending();
        s.cells = [0; N_LEVELS];
        s.solid = [0; N_LEVELS];
        s.air = [0; N_LEVELS];
        for (at, h) in &f.held {
            let l = usize::from(at.level) - 1;
            if h.entry == EMPTY_BIT {
                s.air[l] += 1;
            } else if h.entry & CLIP_UNIFORM_BIT != 0 {
                s.solid[l] += 1;
            } else {
                s.cells[l] += 1;
            }
        }
        s.quads = [0; N_LEVELS];
        if let Some(p) = &f.mesh {
            for d in p.draws.values() {
                s.quads[usize::from(d.level) - 1] += u64::from(d.ends[5]);
            }
            let r = &p.ranges;
            s.pool_quads = [r.live, u64::from(r.top), u64::from(r.capacity)];
            s.pool_free = r.free_by_bin();
            s.mesh_bytes = p.quads.size() + p.chunks.size() + p.index.size();
        }
        s.table_bytes = (f.table.len() + f.marks.len()) as u64 * 4;
        s.column_bytes =
            columns::mip_bytes(self.level_columns.width(), self.level_columns.height())
                * u64::from(self.level_columns.depth_or_array_layers())
                + self
                    .level_store
                    .iter()
                    .map(columns::texture_bytes)
                    .sum::<u64>();
        Some(s)
    }

    /// Per level, the `Cells` clip chunks held, their quads meshed alone (as drawn) and meshed
    /// against their neighbours as `world` holds them: what meshing alone costs.
    pub(crate) fn far_mesh_alone_cost(&self, world: &World) -> [[u64; 3]; N_LEVELS] {
        let mut out = [[0; 3]; N_LEVELS];
        let Some(f) = self.far.as_ref() else {
            return out;
        };
        for (at, h) in &f.held {
            if h.entry == EMPTY_BIT || h.entry & CLIP_UNIFORM_BIT != 0 {
                continue;
            }
            let Some(chunk) = world.materialize_clip(*at) else {
                continue;
            };
            let l = usize::from(at.level) - 1;
            out[l][0] += 1;
            out[l][1] += mesh_alone(world, &chunk).len() as u64;
            let table = world.materials();
            let mut beside = Vec::new();
            mesh_chunk(
                &chunk,
                |axis, dir| {
                    let mut c = at.chunk.0;
                    c[axis] += if dir == 0 { -1 } else { 1 };
                    world.materialize_clip(ClipCoord::new(at.level, c))
                },
                |id| id != AIR && !table.is_translucent(id),
                |id| table.is_liquid(id),
                &mut beside,
            );
            out[l][2] += beside.len() as u64;
        }
        out
    }
}

/// The quads the far field draws for clip chunk `at` as `world` holds it: a `Cells` one meshed
/// alone, a uniform solid one its six fixed quads when a neighbour `world` holds is `Cells` or
/// uniform air; none when `world` holds no `at`.
pub(crate) fn clip_quads(world: &World, at: ClipCoord) -> Option<usize> {
    clip_quad_words(world, at).map(|q| q.len())
}

/// [`clip_quads`]' quads, in the order the pool holds them.
pub(crate) fn clip_quad_words(world: &World, at: ClipCoord) -> Option<Vec<[u32; 2]>> {
    let chunk = world.materialize_clip(at)?;
    let table = world.materials();
    let air = |m: MaterialId| m == AIR || table.is_translucent(m);
    Some(match &*chunk {
        ClipChunk::Cells(_) => mesh_alone(world, &chunk),
        ClipChunk::Uploaded { .. } => Vec::new(),
        ClipChunk::Uniform(m) if air(*m) => Vec::new(),
        ClipChunk::Uniform(m) => {
            let shown = beside(at).iter().any(|n| {
                world
                    .clip(*n)
                    .is_some_and(|c| !matches!(&*c, ClipChunk::Uniform(m) if !air(*m)))
            });
            if shown {
                uniform_quads(*m).to_vec()
            } else {
                Vec::new()
            }
        }
    })
}
