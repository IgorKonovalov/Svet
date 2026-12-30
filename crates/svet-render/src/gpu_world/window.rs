//! The window and its queue: chunks waiting for an upload nearest the focus first, the
//! window's moves, and the selection and upload of each sync.

use super::*;

/// Wrapped `16 B`/column 4-corner water-tint texture (`Rgba32Uint`, `W_x x W_y` texels,
/// ADR-0029): lazily allocated on the first sync over a liquid world so dry worlds pay `+0 B`.
/// Sized to `window_size.xy` on bounded fixed worlds without a far field and up to `256 x 256`
/// (`1.0 MiB`, `1.64 km` at 10 cm voxels) when far-field clip levels are active so far lakes
/// sample exact 4-corner tints across the full clipmap.
pub(super) struct WaterTints {
    texture: wgpu::Texture,
    tiles: [i32; 2],
    held: Vec<Option<[i32; 2]>>,
    last_min: Option<[i32; 2]>,
    last_epoch: u64,
}

impl WaterTints {
    pub(super) fn new(device: &wgpu::Device, tiles: [i32; 2]) -> Self {
        let tiles = [tiles[0].max(1), tiles[1].max(1)];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water tints"),
            size: wgpu::Extent3d {
                width: tiles[0] as u32,
                height: tiles[1] as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self {
            texture,
            tiles,
            held: vec![None; (tiles[0] * tiles[1]) as usize],
            last_min: None,
            last_epoch: 0,
        }
    }

    pub(super) fn tiles(&self) -> [i32; 2] {
        self.tiles
    }

    pub(super) fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub(super) fn bytes(&self) -> u64 {
        u64::from(self.texture.width()) * u64::from(self.texture.height()) * 16
    }

    /// Uploads any columns in `[min_xy, min_xy + tiles)` whose wrapped slot changed or whose
    /// world tint epoch bumped, batching contiguous changed strips into minimal `write_texture`
    /// uploads. O(1) no-op on steady frames.
    pub(super) fn sync(&mut self, queue: &wgpu::Queue, world: &World, min_xy: [i32; 2]) {
        let epoch = world.water_tint_epoch();
        let epoch_changed = epoch != self.last_epoch;
        if !epoch_changed && self.last_min == Some(min_xy) {
            return;
        }
        let [w, h] = self.tiles;
        let full_rebuild = epoch_changed
            || self.last_min.is_none_or(|prev| {
                (min_xy[0] - prev[0]).abs() >= w / 2 || (min_xy[1] - prev[1]).abs() >= h / 2
            });
        if full_rebuild {
            let mut full = vec![[u32::MAX; 4]; (w * h) as usize];
            for dy in 0..h {
                let cy = min_xy[1] + dy;
                let ty = cy.rem_euclid(h);
                for dx in 0..w {
                    let cx = min_xy[0] + dx;
                    let tx = cx.rem_euclid(w);
                    let idx = (tx + w * ty) as usize;
                    self.held[idx] = Some([cx, cy]);
                    full[idx] = world.water_tint([cx, cy]).map(u32::from_le_bytes);
                }
            }
            queue.write_texture(
                self.texture.as_image_copy(),
                bytemuck::cast_slice(&full),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w as u32 * 16),
                    rows_per_image: Some(h as u32),
                },
                wgpu::Extent3d {
                    width: w as u32,
                    height: h as u32,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let prev = self.last_min.expect("checked above");
            let dx_shift = min_xy[0] - prev[0];
            let dy_shift = min_xy[1] - prev[1];
            // Batch newly entered vertical columns (pure/mostly X scroll) and horizontal rows
            // (Y scroll) into whole-strip uploads instead of per-texel writes.
            if dx_shift != 0 {
                let x_range = if dx_shift > 0 {
                    (prev[0] + w)..(min_xy[0] + w)
                } else {
                    min_xy[0]..prev[0]
                };
                let mut col_buf = vec![[u32::MAX; 4]; h as usize];
                for cx in x_range {
                    let tx = cx.rem_euclid(w);
                    for dy in 0..h {
                        let cy = min_xy[1] + dy;
                        let ty = cy.rem_euclid(h);
                        let idx = (tx + w * ty) as usize;
                        self.held[idx] = Some([cx, cy]);
                        col_buf[ty as usize] = world.water_tint([cx, cy]).map(u32::from_le_bytes);
                    }
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: tx as u32,
                                y: 0,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytemuck::cast_slice(&col_buf),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(16),
                            rows_per_image: Some(h as u32),
                        },
                        wgpu::Extent3d {
                            width: 1,
                            height: h as u32,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
            if dy_shift != 0 {
                let y_range = if dy_shift > 0 {
                    (prev[1] + h)..(min_xy[1] + h)
                } else {
                    min_xy[1]..prev[1]
                };
                let mut row_buf = vec![[u32::MAX; 4]; w as usize];
                for cy in y_range {
                    let ty = cy.rem_euclid(h);
                    for dx in 0..w {
                        let cx = min_xy[0] + dx;
                        let tx = cx.rem_euclid(w);
                        let idx = (tx + w * ty) as usize;
                        self.held[idx] = Some([cx, cy]);
                        row_buf[tx as usize] = world.water_tint([cx, cy]).map(u32::from_le_bytes);
                    }
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: 0,
                                y: ty as u32,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        bytemuck::cast_slice(&row_buf),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(w as u32 * 16),
                            rows_per_image: Some(1),
                        },
                        wgpu::Extent3d {
                            width: w as u32,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
        self.last_min = Some(min_xy);
        self.last_epoch = epoch;
    }
}

/// The window, the chunk table wrapped into it, and the chunks waiting for an upload.
pub(super) struct WindowQueue {
    pub(super) min: [i32; 3],
    pub(super) size: [i32; 3],
    pub(super) focus: ChunkCoord,
    pub(super) initialized: bool,
    /// CPU copy of the chunk table, and the indices changed since the last write.
    pub(super) table: Vec<u32>,
    pub(super) table_changed: Vec<u32>,
    /// Chunks waiting for an upload, held by place; `select` walks them nearest the focus
    /// first through squared-distance ring buckets ([`RingPending`]).
    pub(super) pending: PendingSet,
    /// Squared-distance ring buckets around `focus` (`ADR-0143`), updated O(1) on steady
    /// frames and rebuilt once when `focus` changes.
    pub(super) rings: RingPending,
    /// Partial changed-brick masks of waiting chunks (bit `s` of word `s / 64` is slot `s`);
    /// any chunk in `pending` omitted from `bricks` is implicitly queued [`super::feed::WHOLE`],
    /// keeping `bricks` empty during unedited streaming (`ADR-0152`).
    pub(super) bricks: HashMap<ChunkCoord, [u64; 8], svet_world::hash::ChunkBuildHasher>,
    /// The chunks whose mirror state changed since the last [`GpuWorld::take_changes`].
    pub(super) changes: std::sync::Mutex<Changes>,
    /// Kept sizes of pending chunks ([`Sizing`]).
    pub(super) sizes: HashMap<ChunkCoord, Sizing, svet_world::hash::ChunkBuildHasher>,
    /// The chunks `select` chose and the stale ones it unqueues, cleared at the start of
    /// each `select` and kept for their capacity.
    pub(super) selected: Vec<Selected>,
    pub(super) stale: Vec<ChunkCoord>,
}

impl WindowQueue {
    /// A window at `min` of `size` chunks, around `focus`, with every one of its `n` table
    /// entries `ABSENT`.
    pub(super) fn new(min: [i32; 3], size: [i32; 3], focus: ChunkCoord, n: usize) -> Self {
        Self {
            min,
            size,
            focus,
            initialized: false,
            table: vec![ABSENT; n],
            table_changed: Vec::new(),
            pending: PendingSet::default(),
            rings: RingPending::default(),
            bricks: HashMap::default(),
            changes: Default::default(),
            sizes: HashMap::default(),
            selected: Vec::new(),
            stale: Vec::new(),
        }
    }
}

/// The clock the sync's time budget reads: time since some fixed start; and its reading at
/// the current sync's start.
pub(super) struct SyncTimer {
    pub(super) read: SyncClock,
    pub(super) start: std::time::Duration,
}

impl SyncTimer {
    pub(super) fn new() -> Self {
        Self {
            read: wall_clock(),
            start: std::time::Duration::ZERO,
        }
    }
}

/// The sync's stages on its stage clock ([`StageClock`], [`SyncStats`]'s `*_us`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// The window's moves, the feed's pull and `select`'s walk of the pending set.
    Select,
    /// `need`: a chunk's solid masks and slot sizes.
    Size,
    /// Per sync and per record: the light-sample ranges' rebuild and writes, the dropped
    /// ranges' flush and each record's emissive check.
    LightPlace,
    /// Per record: the exposed emitters of the bricks a write reaches.
    LightNote,
    /// The records' and table's runs and the staging-belt copies.
    Copy,
    /// The upload's brick loop: slots packed, allocated and staged, the record's entries.
    Alloc,
    /// The far field's scroll, free entries, clip uploads, meshing and column flushes.
    Far,
}

/// Stages of [`Stage`].
const STAGES: usize = 7;

/// The sync's wall time split by [`Stage`]: each switch ([`StageClock::lap`]) adds the time
/// since the last switch to the stage it leaves, so the stages of one sync sum to the time
/// between its `start` and its `stop`. Read on the wall clock, never the injectable
/// [`SyncClock`]: these are readings, not budgets. The clock is read per pass, per chunk or
/// per record, never per brick: a read can cost microseconds (an `hpet` clocksource), which a
/// lap per brick would add to the stage it times.
pub(super) struct StageClock {
    /// The first read, at `start`.
    from: std::time::Instant,
    at: std::time::Instant,
    cur: Stage,
    ns: [u64; STAGES],
    /// Time spent acquiring chunk locks, inside the stage that took them.
    lock_ns: u64,
    /// Clock reads since `start`.
    reads: u64,
}

impl StageClock {
    pub(super) fn new() -> Self {
        let at = stopwatch();
        Self {
            from: at,
            at,
            cur: Stage::Select,
            ns: [0; STAGES],
            lock_ns: 0,
            reads: 1,
        }
    }

    /// Starts a sync's split in [`Stage::Select`], every stage at zero.
    pub(super) fn start(&mut self) {
        *self = Self::new();
    }

    /// Switches to `s`, returning the stage left, for the caller to switch back to.
    pub(super) fn lap(&mut self, s: Stage) -> Stage {
        let now = stopwatch();
        self.reads += 1;
        self.ns[self.cur as usize] += now.duration_since(self.at).as_nanos() as u64;
        self.at = now;
        std::mem::replace(&mut self.cur, s)
    }

    /// Takes a chunk lock with `take`, timing the wait into [`SyncStats::lock_us`].
    pub(super) fn locked<G>(&mut self, take: impl FnOnce() -> G) -> G {
        profiling::scope!("mirror sync: wait for chunk lock");
        let t = stopwatch();
        let g = take();
        self.lock_ns += stopwatch().duration_since(t).as_nanos() as u64;
        self.reads += 2;
        g
    }

    /// Closes the split and writes each stage's microseconds into `st`, and the span between
    /// the first and the last read, which the stages' nanoseconds sum to.
    pub(super) fn stop(&mut self, st: &mut SyncStats) {
        self.lap(Stage::Select);
        st.span_us = self.at.duration_since(self.from).as_micros() as u64;
        let us = |s: Stage| self.ns[s as usize] / 1000;
        st.select_us = us(Stage::Select);
        st.size_us = us(Stage::Size);
        st.light_place_us = us(Stage::LightPlace);
        st.light_note_us = us(Stage::LightNote);
        st.light_us = st.light_place_us + st.light_note_us;
        st.copy_us = us(Stage::Copy);
        st.alloc_us = us(Stage::Alloc);
        st.far_us = us(Stage::Far);
        st.lock_us = self.lock_ns / 1000;
        st.clock_reads = self.reads;
    }
}

/// What a chosen chunk is uploaded from.
pub(super) enum Src {
    Full(svet_world::ChunkHandle),
    Lod(std::sync::Arc<ChunkMips>),
}

/// A pending chunk's size as selection estimated it, kept until the chunk uploads, leaves the
/// queue or changes (the feed names it, or it changes tier or record), so a chunk
/// deferred by the time budget is not sized again. Only selection reads it: the upload's
/// backstop sizes the chunk again under its read lock, exactly, so a kept size that went
/// stale can defer a chunk for space, never mis-write it.
#[derive(Clone, Copy)]
pub(super) struct Sizing {
    pub(super) lod: bool,
    pub(super) rec: Option<u32>,
    /// New slots of each bin, and the bytes the upload writes, record included.
    pub(super) new: [u64; BIN_COUNT],
    pub(super) bytes: u64,
}

/// A chunk chosen for this sync's upload.
pub(super) struct Selected {
    pub(super) coord: ChunkCoord,
    pub(super) src: Src,
    /// New slots of each bin its upload takes.
    pub(super) new: [u64; BIN_COUNT],
}

/// Changes [`GpuWorld::take_changes`] keeps at most between two calls.
pub(crate) const CHANGES_MAX: usize = 1 << 16;

/// The mirror's changed chunks between two [`GpuWorld::take_changes`]: kept once a reader took
/// them once, and given up past [`CHANGES_MAX`].
#[derive(Debug, Default)]
pub(super) struct Changes {
    pub(super) on: bool,
    pub(super) overflow: bool,
    pub(super) list: Vec<ChunkCoord>,
}

impl Changes {
    /// Notes `c` once a reader took the changes, giving the list up past [`CHANGES_MAX`].
    pub(super) fn push(&mut self, c: ChunkCoord) {
        if self.on && !self.overflow {
            if self.list.len() >= CHANGES_MAX {
                self.overflow = true;
                self.list = Vec::new();
            } else {
                self.list.push(c);
            }
        }
    }

    /// Notes a slice of `coords` under one lock once a reader took the changes.
    pub(super) fn extend(&mut self, coords: &[ChunkCoord]) {
        if self.on && !self.overflow && !coords.is_empty() {
            if self.list.len() + coords.len() > CHANGES_MAX {
                self.overflow = true;
                self.list = Vec::new();
            } else {
                self.list.extend_from_slice(coords);
            }
        }
    }

    /// The chunks noted since the last call, possibly repeated; `None` at the first call and
    /// after an overflow. Tracking is on from the first call.
    pub(super) fn take(&mut self) -> Option<Vec<ChunkCoord>> {
        let out = (self.on && !self.overflow).then(|| std::mem::take(&mut self.list));
        *self = Changes {
            on: true,
            overflow: false,
            list: Vec::new(),
        };
        out
    }
}

/// The chunks held (`held(c)`) that leave the window when it moves from `old` to `new`. Every
/// held chunk lies in `old`. When the slab `old - new` has no more chunks than the `count`
/// held, it is looked up chunk by chunk; otherwise the held chunks (`keys`, possibly with
/// repeats) are filtered. Either way the result holds each leaving chunk once.
#[cfg(test)]
pub(super) fn leaving_window<K: Iterator<Item = ChunkCoord>>(
    old: ChunkExtent,
    new: ChunkExtent,
    count: usize,
    held: impl Fn(ChunkCoord) -> bool,
    keys: impl FnOnce() -> K,
) -> Vec<ChunkCoord> {
    let overlap: i64 = (0..3)
        .map(|k| {
            let lo = old.min.0[k].max(new.min.0[k]);
            let hi = old.max.0[k].min(new.max.0[k]);
            i64::from((hi - lo).max(0))
        })
        .product();
    let volume: i64 = old.size().iter().map(|&v| i64::from(v)).product();
    if (volume - overlap) as u64 <= count as u64 {
        let mut out = Vec::new();
        for_box_difference(old, new, |c| {
            if held(c) {
                out.push(c);
            }
        });
        out
    } else {
        let set: HashSet<ChunkCoord> = keys().filter(|&c| !new.contains(c)).collect();
        set.into_iter().collect()
    }
}

/// Visits every chunk of `a` that is not in `b` without allocating an intermediate vector.
fn for_box_difference(a: ChunkExtent, b: ChunkExtent, mut f: impl FnMut(ChunkCoord)) {
    let inside = |k: usize, v: i32| v >= b.min.0[k] && v < b.max.0[k];
    for x in a.min.0[0]..a.max.0[0] {
        for y in a.min.0[1]..a.max.0[1] {
            if inside(0, x) && inside(1, y) {
                for z in a.min.0[2]..a.max.0[2] {
                    if !inside(2, z) {
                        f(ChunkCoord([x, y, z]));
                    }
                }
            } else {
                for z in a.min.0[2]..a.max.0[2] {
                    f(ChunkCoord([x, y, z]));
                }
            }
        }
    }
}

/// The chunks of `a` that are not in `b`.
pub(super) fn box_difference(a: ChunkExtent, b: ChunkExtent) -> Vec<ChunkCoord> {
    let mut out = Vec::new();
    for_box_difference(a, b, |c| out.push(c));
    out
}

impl GpuWorld {
    /// Queues `c` whole.
    pub(super) fn enqueue(&mut self, c: ChunkCoord) {
        self.enqueue_bricks(c, super::feed::WHOLE);
    }

    /// Queues `c` with changed bricks `mask`, joining the ones it already waits with.
    pub(super) fn enqueue_bricks(&mut self, c: ChunkCoord, mask: [u64; 8]) {
        if self.enqueue_bricks_quiet(c, mask) {
            self.note_change(c);
        }
    }

    /// [`GpuWorld::enqueue_bricks`] returning whether `c` newly entered `pending` so batched
    /// callers (`pull_changes`) can coalesce `note_changes` under one mutex lock.
    pub(super) fn enqueue_bricks_quiet(&mut self, c: ChunkCoord, mask: [u64; 8]) -> bool {
        let was_pending = self.window.pending.contains(c);
        if mask == super::feed::WHOLE {
            if was_pending && !self.window.bricks.is_empty() {
                self.window.bricks.remove(&c);
            }
        } else if !was_pending {
            self.window.bricks.insert(c, mask);
        } else if let Some(bricks) = self.window.bricks.get_mut(&c) {
            for (w, m) in bricks.iter_mut().zip(mask) {
                *w |= m;
            }
            if *bricks == super::feed::WHOLE {
                self.window.bricks.remove(&c);
            }
        }
        if !was_pending {
            self.window.pending.insert(c);
            self.window.rings.on_insert(c, self.window.focus);
            return true;
        }
        false
    }

    pub(super) fn unqueue(&mut self, c: ChunkCoord) {
        if self.window.pending.remove(c) {
            self.window.rings.on_remove(c, self.window.focus);
            if !self.window.sizes.is_empty() {
                self.window.sizes.remove(&c);
            }
            if !self.window.bricks.is_empty() {
                self.window.bricks.remove(&c);
            }
            self.note_change(c);
        }
        if !self.images.held.is_empty()
            && let Some(h) = self.images.held.remove(&c)
        {
            self.images.defer_drop(h);
        }
    }

    /// The bricks `c` waits to upload; none when it is not queued.
    pub(super) fn queued_bricks(&self, c: ChunkCoord) -> [u64; 8] {
        if !self.window.pending.contains(c) {
            return [0; 8];
        }
        self.window
            .bricks
            .get(&c)
            .copied()
            .unwrap_or(super::feed::WHOLE)
    }

    /// Notes that `c`'s mirror state changed (mirrored, dropped, its tier, queued or uploaded),
    /// once a reader takes the changes.
    pub(super) fn note_change(&self, c: ChunkCoord) {
        self.window
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(c);
    }

    /// Batched [`GpuWorld::note_change`] under one lock acquisition.
    pub(super) fn note_changes(&self, coords: &[ChunkCoord]) {
        if !coords.is_empty() {
            self.window
                .changes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(coords);
        }
    }

    /// The chunks whose mirror state changed since the last call: mirrored, dropped, turned
    /// LOD-only or full, queued for an upload or uploaded, in no order and possibly repeated.
    /// `None` at the first call, and after more than `CHANGES_MAX` changes went untaken:
    /// anything may have changed.
    pub fn take_changes(&self) -> Option<Vec<ChunkCoord>> {
        self.window
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// The chunks whose light note ([`GpuWorld::light_note`]) may have changed since the last
    /// call: lights found, taken or emptied, a range written, released, evicted or dropped, a
    /// dirty mark set or cleared; in no order and possibly repeated. `None` at the first call
    /// and past [`CHANGES_MAX`], as [`GpuWorld::take_changes`].
    pub(crate) fn take_light_changes(&mut self) -> Option<Vec<ChunkCoord>> {
        self.lights.noted.take()
    }

    /// Moves the window to follow the focus. Chunks leaving the window are dropped immediately;
    /// still-resident leaving chunks enter `outside_resident` and entering chunks are intersected
    /// against `outside_resident` (`O(1)` when the window encloses streamed residency, ADR-0143).
    /// The first call only places the window: the mirror's first pulls of the change feed name
    /// every resident chunk.
    pub(super) fn reconcile_window(&mut self, world: &World) {
        let new_min = match self.cfg.window {
            MirrorWindow::Fixed(e) => e.min.0,
            MirrorWindow::Follow { side } => self.window.focus.0.map(|v| v - side.max(1) / 2),
        };
        if !self.window.initialized {
            self.window.initialized = true;
            self.window.min = new_min;
            return;
        }
        if new_min == self.window.min {
            return;
        }
        let old = self.window();
        let new = ChunkExtent::new(new_min, [0, 1, 2].map(|k| new_min[k] + self.window.size[k]));
        let mut leaving = Vec::new();
        if !self.window.pending.cells.is_empty() {
            self.window.pending.collect_outside(new, &mut leaving);
        }
        let pending_left = leaving.len();
        if !self.recs.mirrored.is_empty() {
            let overlap: i64 = (0..3)
                .map(|k| {
                    let lo = old.min.0[k].max(new.min.0[k]);
                    let hi = old.max.0[k].min(new.max.0[k]);
                    i64::from((hi - lo).max(0))
                })
                .product();
            let volume: i64 = old.size().iter().map(|&v| i64::from(v)).product();
            if ((volume - overlap) as u64).saturating_mul(8) <= self.recs.mirrored.len() as u64 {
                for_box_difference(old, new, |c| {
                    if self.recs.mirrored.contains_key(&c) {
                        leaving.push(c);
                    }
                });
            } else {
                for &c in self.recs.mirrored.keys() {
                    if !new.contains(c) {
                        leaving.push(c);
                    }
                }
            }
        }
        if pending_left > 0 && leaving.len() > pending_left {
            leaving.sort_unstable();
            leaving.dedup();
        }
        // Dropped while the window is still the old one, so their table entries are cleared;
        // the entering chunks wrap onto the same entries.
        for c in leaving {
            let still_resident = world.store().contains(c) || world.lod(c).is_some();
            self.drop_chunk(c);
            if still_resident {
                self.feed.outside_resident.insert(c);
            }
        }
        self.window.min = new_min;
        if !self.images.held.is_empty() {
            self.images.needs_prune = true;
        }
        self.collect_entering(world, new);
    }

    /// Drops the kept size of `c`, which changed.
    pub(super) fn forget_size(&mut self, c: ChunkCoord) {
        if !self.window.sizes.is_empty() {
            self.window.sizes.remove(&c);
        }
    }

    /// Whether the sync's time budget is spent, reading the clock at `at`.
    pub(super) fn time_spent(&mut self, at: SyncPoint) -> bool {
        self.cfg
            .sync_budget_time
            .is_some_and(|budget| (self.clock.read)(at).saturating_sub(self.clock.start) >= budget)
    }

    /// Walks the pending set nearest first and picks chunks into `self.window.selected` until the
    /// estimated bytes reach the budget, replaying the fit as it goes ([`Fit`]): a chunk
    /// changing tier is credited its old record's frees, then its new slots and record are
    /// checked against what is left. The first chunk that does not fit is deferred, with every
    /// later chunk but a demotion that fits; deferred chunks stay pending and do not count
    /// against the budget. A chunk with a kept size ([`Sizing`]) is not sized again; once the
    /// time budget is spent no further chunk is sized, and the walk stops there. A chunk taking
    /// a new full record with a slot image held for it ([`GpuWorld::image_need`]) is not sized:
    /// the image's counts are its size. Returns the error of the first deferral, if any.
    pub(super) fn select(&mut self, world: &World, st: &mut SyncStats) -> Option<GpuWorldError> {
        let mats = world.materials();
        self.mats.sync_flags(&mats);
        let budget = self.cfg.sync_budget_bytes;
        // Writes that happen whatever is chosen count against the budget first.
        let mut bytes = self.window.table_changed.len() as u64 * 4;
        let pending_rows = if !self.mats.written {
            mats.len()
        } else {
            mats.len().saturating_sub(self.mats.rows as usize)
        };
        bytes += (pending_rows * MATERIAL_FLOATS * 4) as u64;
        drop(mats);
        self.window.selected.clear();
        self.window.stale.clear();
        let mut fit = std::mem::take(&mut self.pool.fit);
        fit.reset(&self.pool, &self.recs);
        let mut short = None;
        let mut sizes = std::mem::take(&mut self.window.sizes);
        let mut out_of_time = self.time_spent(SyncPoint::Start);
        // The set is not changed during the walk: the stale chunks are unqueued after it.
        let mut rings = std::mem::take(&mut self.window.rings);
        let mut cursor = rings.start_walk(&self.window.pending, self.window.focus);
        while let Some(coord) = cursor.next(&mut rings, &self.window.pending) {
            if bytes >= budget && !self.window.selected.is_empty() {
                break;
            }
            if out_of_time && (!self.window.selected.is_empty() || short.is_some()) {
                break;
            }
            st.chunks_visited += 1;
            // The full chunk wins over mips: a promoted chunk replaces its LOD record.
            let src = match world.store().get(coord) {
                Some(chunk) => Src::Full(chunk),
                None => match world.lod(coord) {
                    Some(mips) => Src::Lod(mips),
                    None => {
                        self.window.stale.push(coord);
                        continue;
                    }
                },
            };
            let mirrored = self.recs.mirrored.get(&coord);
            let lod = matches!(src, Src::Lod(_));
            // A record of the other tier is replaced whole.
            let rec = mirrored.filter(|m| m.lod == lod).map(|m| m.record);
            let demotion = mirrored.is_some_and(|m| !m.lod) && lod;
            // The frees of a tier change: the old record's slots.
            let frees = mirrored.filter(|m| m.lod != lod).map(|m| m.record);
            let new_record = mirrored.is_none();
            let kept = sizes
                .get(&coord)
                .filter(|z| z.lod == lod && z.rec == rec)
                .copied();
            // A record of this tier with nothing queued is current. A LOD record is not current
            // when its chunk is queued: the feed names a LOD-only chunk again only after it
            // changed tier, and a chunk that was full in between, unseen by this mirror, may have
            // been edited there, so its mips are new. Its bricks are queued whole, and the record
            // is rewritten from the mips.
            let stale = rec.is_some() && self.queued_bricks(coord) == [0; 8];
            if stale {
                self.window.stale.push(coord);
                continue;
            }
            let image = match &src {
                Src::Full(_) if rec.is_none() => self.image_need(coord),
                _ => None,
            };
            let sizing = match (kept, image) {
                (Some(z), _) => {
                    st.kept_sizes += 1;
                    out_of_time |= self.time_spent(SyncPoint::Start);
                    z
                }
                (None, Some((new, need_bytes))) => {
                    out_of_time |= self.time_spent(SyncPoint::Start);
                    Sizing {
                        lod,
                        rec,
                        new,
                        bytes: RECORD_BYTES + 4 + need_bytes,
                    }
                }
                (None, None) => {
                    if out_of_time && !self.window.selected.is_empty() {
                        break;
                    }
                    let (new, need_bytes) = match &src {
                        Src::Full(chunk) => {
                            let ch = self.stages.locked(|| chunk.read());
                            let left = self.lap(Stage::Size);
                            let r = {
                                profiling::scope!("mirror sync: size chunks");
                                let b = Bricks::Chunk(&ch, self.queued_bricks(coord));
                                self.need(&b, rec)
                            };
                            self.lap(left);
                            r
                        }
                        Src::Lod(mips) => {
                            let left = self.lap(Stage::Size);
                            let r = {
                                profiling::scope!("mirror sync: size chunks");
                                self.need(&Bricks::Mips(mips), rec)
                            };
                            self.lap(left);
                            r
                        }
                    };
                    let z = Sizing {
                        lod,
                        rec,
                        new,
                        bytes: RECORD_BYTES + if rec.is_none() { 4 } else { 0 } + need_bytes,
                    };
                    sizes.insert(coord, z);
                    st.sized_chunks += 1;
                    out_of_time |= self.time_spent(SyncPoint::Sized);
                    z
                }
            };
            let (new, chunk_bytes) = (sizing.new, sizing.bytes);
            if short.is_some() && !demotion {
                st.deferred_chunks += 1;
                continue;
            }
            match fit.place(self, frees, new, new_record) {
                Ok(()) => {
                    bytes += chunk_bytes;
                    self.window.selected.push(Selected { coord, src, new });
                }
                Err(e) => {
                    st.deferred_chunks += 1;
                    short.get_or_insert(e);
                }
            }
        }
        self.pool.fit = fit;
        self.window.sizes = sizes;
        self.window.rings = rings;
        let mut stale = std::mem::take(&mut self.window.stale);
        for &c in &stale {
            self.unqueue(c);
        }
        stale.clear();
        self.window.stale = stale;
        short
    }

    /// Uploads the chunks `select` chose, stopping at the first failed allocation, and
    /// empties `self.window.selected`. Each chunk is checked against the allocator as it is then
    /// before anything of it is written or its old record dropped: one that does not fit is
    /// deferred whole, and so is every later chunk but a demotion.
    pub(super) fn upload(
        &mut self,
        short: &mut Option<GpuWorldError>,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<(), GpuWorldError> {
        let mut selected = std::mem::take(&mut self.window.selected);
        let mut fit_scratch = std::mem::take(&mut self.pool.fit);
        let mut result = Ok(());
        let mut defer_rest = false;
        let mut out_of_time = false;
        for Selected { coord, src, new } in selected.drain(..) {
            if out_of_time {
                st.time_deferred_chunks += 1;
                continue;
            }
            let lod = matches!(src, Src::Lod(_));
            let mirrored = self.recs.mirrored.get(&coord);
            let demotion = lod && mirrored.is_some_and(|m| !m.lod);
            if defer_rest && !demotion {
                st.deferred_chunks += 1;
                continue;
            }
            let frees = mirrored.filter(|m| m.lod != lod).map(|m| m.record);
            let new_record = mirrored.is_none();
            let rec = mirrored.filter(|m| m.lod == lod).map(|m| m.record);
            // A full chunk is held under its read lock from the backstop to its upload, so
            // the need checked is the need written.
            let guard = match &src {
                Src::Full(chunk) => Some(self.stages.locked(|| chunk.read())),
                Src::Lod(_) => None,
            };
            let mask = self.queued_bricks(coord);
            // A new full record may be written from the chunk's slot image (ADR-0056): then
            // its counts are the backstop's need, exact since they count the slots it writes.
            let image = match guard.as_deref() {
                Some(ch) if rec.is_none() => {
                    profiling::scope!("mirror sync: take image");
                    self.usable_image(coord, ch, st)
                }
                _ => false,
            };
            let need = match &guard {
                Some(ch) if image => {
                    let n = self.images.held[&coord].meta.new;
                    #[cfg(debug_assertions)]
                    {
                        let inline = self.need(&Bricks::Chunk(ch, mask), rec);
                        assert_eq!(n, inline.0, "{coord:?}: the image's counts");
                    }
                    n
                }
                Some(ch) => {
                    self.lap(Stage::Size);
                    let n = {
                        profiling::scope!("mirror sync: size chunks");
                        self.need(&Bricks::Chunk(ch, mask), rec).0
                    };
                    self.lap(Stage::Alloc);
                    n
                }
                None => new,
            };
            // The backstop: this chunk alone against the allocator as it is now. It must be
            // exact for every need it admits, so that no admitted chunk fails part-way: the
            // state is exact since a chunk's own tier-change frees precede its allocations,
            // and a moved brick's free, which follows its allocation, is never credited.
            let fit = {
                profiling::scope!("mirror sync: fit chunk");
                if frees.is_none() {
                    Fit::check_new_only(&self.pool, &self.recs, need, new_record)
                } else {
                    fit_scratch.reset(&self.pool, &self.recs);
                    fit_scratch.place(self, frees, need, new_record)
                }
            };
            if let Err(e) = fit {
                short.get_or_insert(e);
                st.deferred_chunks += 1;
                defer_rest = true;
                continue;
            }
            // Taken out of the held images only now the chunk fits: a deferred chunk keeps it.
            let mut image = {
                profiling::scope!("mirror sync: take image");
                image.then(|| self.take_image(coord, st)).flatten()
            };
            if self.recs.mirrored.get(&coord).is_some_and(|m| m.lod != lod) {
                self.drop_record(coord);
            }
            result = match (&src, guard.as_deref()) {
                (_, Some(ch)) => {
                    profiling::scope!("mirror sync: write record");
                    self.upload_record(coord, Bricks::Chunk(ch, mask), image.as_mut(), enc, st)
                }
                (Src::Lod(mips), None) => {
                    profiling::scope!("mirror sync: write record");
                    self.upload_record(coord, Bricks::Mips(mips), None, enc, st)
                }
                (Src::Full(_), None) => unreachable!("a full chunk is locked above"),
            };
            // A written image's column sheet stands for the chunk's bricks in the column map.
            let sheet = image.as_mut().map(|img| img.sheet.take());
            {
                // Move consumed worker-allocated `SlotImage` buffers to the background dropper
                // so cross-thread free contention stays off `Stage::Alloc`.
                profiling::scope!("mirror sync: drop image");
                if let Some(img) = image {
                    self.images.defer_drop_slot(img);
                }
            }
            if result.is_err() {
                break;
            }
            {
                profiling::scope!("mirror sync: note columns");
                self.note_columns(coord, &src, guard.as_deref(), sheet);
                self.up.note_chunk_xy([coord.0[0], coord.0[1]]);
            }
            // The time budget is read after each chunk written: the chunk that crosses it is
            // whole, and the rest stay pending, nearest first, with their kept sizes, for the
            // next sync. A sync whose selection spent the budget still writes its first chunk.
            out_of_time = self.time_spent(SyncPoint::Uploaded);
        }
        self.pool.fit = fit_scratch;
        self.window.selected = selected;
        self.images.flush_drops();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 50 seeded shifts of -2..=2 chunks per axis of a 7-chunk window holding a seeded mix
    /// of mirrored and pending chunks: the slab lookup leaves the chunks the filter over every
    /// held key leaves, and clears the same wrapped table entries.
    #[test]
    fn the_window_slab_finds_the_chunks_the_key_filter_finds() {
        let side = 7;
        let mut z = 0x0023_0004_u64;
        let mut next = |n: u64| {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            svet_world::hash::mix64(z) % n
        };
        let wrap = |c: ChunkCoord| {
            let r = c.0.map(|v| v.rem_euclid(side) as usize);
            r[0] + 7 * (r[1] + 7 * r[2])
        };
        let mut min = [0i32; 3];
        let mut slab_used = 0;
        for shift in 0..50 {
            let old = ChunkExtent::new(min, min.map(|v| v + side));
            let mut mirrored = HashSet::new();
            let mut pending = HashSet::new();
            for x in old.min.0[0]..old.max.0[0] {
                for y in old.min.0[1]..old.max.0[1] {
                    for zz in old.min.0[2]..old.max.0[2] {
                        let c = ChunkCoord([x, y, zz]);
                        match next(4) {
                            0 => {}
                            1 => {
                                mirrored.insert(c);
                            }
                            2 => {
                                pending.insert(c);
                            }
                            _ => {
                                mirrored.insert(c);
                                pending.insert(c);
                            }
                        }
                    }
                }
            }
            let d = [0; 3].map(|_| next(5) as i32 - 2);
            min = [0, 1, 2].map(|k| min[k] + d[k]);
            let new = ChunkExtent::new(min, min.map(|v| v + side));
            let count = mirrored.len() + pending.len();
            let got = leaving_window(
                old,
                new,
                count,
                |c| mirrored.contains(&c) || pending.contains(&c),
                || mirrored.iter().chain(pending.iter()).copied(),
            );
            let slab = box_difference(old, new).len();
            if slab <= count {
                slab_used += 1;
            }
            let got_set: HashSet<ChunkCoord> = got.iter().copied().collect();
            assert_eq!(got.len(), got_set.len(), "shift {shift}: a repeat");
            let want: HashSet<ChunkCoord> = mirrored
                .iter()
                .chain(pending.iter())
                .copied()
                .filter(|&c| !new.contains(c))
                .collect();
            assert_eq!(got_set, want, "shift {shift} by {d:?}");
            let table = |leave: &HashSet<ChunkCoord>| {
                let mut t = vec![None; 343];
                for &c in mirrored.iter().chain(pending.iter()) {
                    t[wrap(c)] = Some(c);
                }
                for &c in leave {
                    t[wrap(c)] = None;
                }
                t
            };
            assert_eq!(table(&got_set), table(&want), "shift {shift}");
        }
        assert!(slab_used >= 25, "the slab path ran {slab_used} of 50 times");
    }

    #[test]
    fn box_difference_is_the_entering_slab() {
        let a = ChunkExtent::new([1, 0, 0], [4, 3, 3]);
        let b = ChunkExtent::new([0, 0, 0], [3, 3, 3]);
        let d = box_difference(a, b);
        assert_eq!(d.len(), 9);
        assert!(d.iter().all(|c| c.0[0] == 3));
        assert!(box_difference(b, b).is_empty());
        assert_eq!(
            box_difference(a, ChunkExtent::new([9, 9, 9], [10, 10, 10])).len(),
            27
        );
    }
}
