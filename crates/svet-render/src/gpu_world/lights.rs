//! The light-sample buffer (ADR-0025): each mirrored chunk's exposed emitters, and their
//! ranges of the buffer by the light radius.

use super::*;
use churn::Churn;
use ranges::{PlaceOutcome, Ranges, Released};

mod churn;
mod ranges;

/// The light-sample buffer and each chunk's samples.
pub(super) struct LightMirror {
    /// The buffer and its ranges.
    pub(super) buf: wgpu::Buffer,
    pub(super) ranges: Ranges,
    /// Ranges are held out to at least this many chunks of the focus ([`GpuWorld::hold_lights`]).
    pub(super) hold: i32,
    /// Each chunk's samples.
    pub(super) chunks: HashMap<ChunkCoord, ChunkLights>,
    pub(super) live: u64,
    /// Bumped whenever a chunk's range is written, released or dropped: what a reader of
    /// [`GpuWorld::light_chunks`] keys a cache on.
    pub(super) epoch: u64,
    /// Ranges of chunks dropped outside a sync, zeroed and freed at the next one.
    pub(super) dropped: Vec<(u32, u32)>,
    /// Chunks whose lists changed since their range was written; chunks inside the radius
    /// waiting for a range, with the sync they started waiting at; syncs so far.
    pub(super) dirty: HashSet<ChunkCoord>,
    pub(super) wait: HashMap<ChunkCoord, u64>,
    pub(super) syncs: u64,
    /// The focus chunk and held radius of `place_lights`' last full walk; `None` before it.
    pub(super) walked: Option<(ChunkCoord, i64)>,
    /// Whether an input of `place_lights`' walks changed since its last full walk: a chunk's
    /// lists or dirty mark, a chunk entering or leaving `chunks`, a range released, or a chunk
    /// the last walk refused.
    pub(super) stale: bool,
    /// Bumped with every change to `chunks`' membership or `dirty`; with `epoch`, the key of
    /// [`GpuWorld::lights_ready_near`]'s answers.
    pub(super) changes: u64,
    pub(super) ready: std::sync::Mutex<ReadyCache>,
    /// Every sync walks in full ([`crate::debug::force_light_walks`]).
    pub(super) force_walks: bool,
    /// The write walks run so far ([`crate::debug::light_walks`]).
    pub(super) walks: u64,
    /// The chunks whose light note may have changed ([`GpuWorld::take_light_changes`]): every
    /// site that changes a chunk's membership in `chunks`, its lists, its range's placement
    /// or its dirty mark notes the chunk here.
    pub(super) noted: Changes,
    /// The evictions of the last syncs, for the written chunks' churn counts.
    pub(super) churn: Churn,
}

/// [`GpuWorld::lights_ready_near`]'s answers by chunk and reach, valid while `epoch` and
/// `changes` are those of `key`.
#[derive(Default)]
pub(super) struct ReadyCache {
    pub(super) key: (u64, u64),
    pub(super) answers: HashMap<(ChunkCoord, i32), bool>,
}

impl LightMirror {
    /// A buffer of `samples` light samples and the candidate table's slots past them.
    pub(super) fn new(device: &wgpu::Device, samples: u32) -> Self {
        Self {
            buf: GpuWorld::storage_buffer(
                device,
                "light_samples",
                (u64::from(samples) + LIGHT_TABLE_SLOTS) * LIGHT_SAMPLE_BYTES,
            ),
            ranges: Ranges::new(samples),
            hold: 0,
            chunks: HashMap::new(),
            live: 0,
            epoch: 0,
            dropped: Vec::new(),
            dirty: HashSet::new(),
            wait: HashMap::new(),
            syncs: 0,
            walked: None,
            stale: true,
            changes: 0,
            ready: Default::default(),
            force_walks: false,
            walks: 0,
            noted: Changes::default(),
            churn: Churn::default(),
        }
    }

    /// Notes a change of `c` to an input of the walks and of `lights_ready_near`.
    pub(super) fn touch(&mut self, c: ChunkCoord) {
        self.stale = true;
        self.changes += 1;
        self.noted.push(c);
    }

    /// Notes `c`'s range released (freed, its zeroing the caller's).
    fn released(&mut self, c: ChunkCoord, r: Released) {
        self.touch(c);
        self.epoch += 1;
        self.live -= u64::from(r.len);
    }
}

/// A chunk `place_lights`' write walk wants written: its squared chunk distance to the focus,
/// whether it holds a range (a dirty placed chunk) and its thinned count (0 for empty lists).
pub(super) struct Wanted {
    pub(super) d2: i64,
    pub(super) coord: ChunkCoord,
    pub(super) placed: bool,
    pub(super) n: u32,
}

/// Outcome of [`WriteWalk::write`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteOutcome {
    /// Wrote `samples` light samples (0 when a chunk became empty).
    Wrote(u64),
    /// Refused: no free run or contiguous `d > d2` window held the chunk. `any_far` is false
    /// when zero placed chunks lie strictly beyond `d2`.
    Refused { any_far: bool },
}

/// What [`write_walk`] does to the buffer and the light mirror's sets.
pub(super) trait WriteWalk {
    /// Writes `coord` at squared distance `d2`, its old range released first
    /// ([`GpuWorld::write_chunk_lights`]).
    fn write(&mut self, coord: ChunkCoord, d2: i64) -> WriteOutcome;
    /// Whether `n` samples fit the buffer without an eviction ([`Ranges::fits`]).
    fn fits(&self, n: u32) -> bool;
    /// Counts `coord`, of `n` thinned samples, refused without trying to place it.
    fn refuse(&mut self, coord: ChunkCoord, n: u32);
    /// `coord` waits for the next sync's sample budget.
    fn wait(&mut self, coord: ChunkCoord);
    /// `coord` was walked: it leaves the dirty and waiting sets.
    fn walked(&mut self, coord: ChunkCoord);
}

/// The write walk over `wanted` (nearest first) until `budget` samples are written; the rest
/// wait. When a chunk is refused with no placed chunk beyond it (`!any_far`), no later unplaced
/// chunk (at `>= d2`) has any victim either and is skipped unless a free run holds it. When some
/// farther chunks remain (`any_far`) but no contiguous `d > d2` window fits `n`, any later
/// unplaced chunk of at least `n` samples cannot fit by eviction either until a dirty placed
/// chunk is rewritten and alters the barriers. The outcome matches walking every wanted chunk.
pub(super) fn write_walk(wanted: &[Wanted], budget: u64, w: &mut impl WriteWalk) {
    let mut written = 0u64;
    let mut no_far_left = false;
    let mut refused_min = u32::MAX;
    for x in wanted {
        if written >= budget {
            w.wait(x.coord);
            continue;
        }
        if !x.placed && !w.fits(x.n) && (no_far_left || x.n >= refused_min) {
            w.refuse(x.coord, x.n);
        } else {
            match w.write(x.coord, x.d2) {
                WriteOutcome::Wrote(n) => {
                    if x.placed {
                        refused_min = u32::MAX;
                    }
                    written += n;
                }
                WriteOutcome::Refused { any_far } => {
                    if x.placed {
                        refused_min = u32::MAX;
                    }
                    if !any_far {
                        no_far_left = true;
                    } else {
                        refused_min = refused_min.min(x.n);
                    }
                }
            }
        }
        w.walked(x.coord);
    }
}

/// [`WriteWalk`] on the mirror inside a sync.
struct SyncWalk<'a> {
    gw: &'a mut GpuWorld,
    enc: &'a mut wgpu::CommandEncoder,
    st: &'a mut SyncStats,
}

impl WriteWalk for SyncWalk<'_> {
    fn write(&mut self, coord: ChunkCoord, d2: i64) -> WriteOutcome {
        self.gw.write_chunk_lights(coord, d2, self.enc, self.st)
    }

    fn fits(&self, n: u32) -> bool {
        self.gw.lights.ranges.fits(n)
    }

    fn refuse(&mut self, _: ChunkCoord, n: u32) {
        self.st.light_refused += 1;
        let l = &self.gw.lights;
        l.churn.refused(n, &l.ranges, self.st);
    }

    fn wait(&mut self, coord: ChunkCoord) {
        let syncs = self.gw.lights.syncs;
        self.gw.lights.wait.entry(coord).or_insert(syncs);
    }

    fn walked(&mut self, coord: ChunkCoord) {
        if self.gw.lights.dirty.remove(&coord) {
            self.gw.lights.noted.push(coord);
        }
        self.gw.lights.wait.remove(&coord);
    }
}

/// Light samples [`GpuWorldConfig::new`] reserves, and the samples one chunk keeps at most.
pub(crate) const DEFAULT_LIGHT_SAMPLES: u32 = 1 << 20;
/// The light samples one chunk keeps at most, by default.
pub(crate) const DEFAULT_LIGHT_CHUNK_CAP: u32 = 8192;
/// The light radius in chunks and the light samples one sync writes, by default.
pub(crate) const DEFAULT_LIGHT_RADIUS: i32 = 4;
pub(crate) const DEFAULT_LIGHT_SYNC_SAMPLES: u32 = 16_384;

/// One exposed emissive voxel in the light-sample buffer, 16 bytes: its world voxel
/// coordinate, then its material in bits 0..16 and the faces it shows in bits 16..22 (bit
/// `16 + 2 k` the face toward -k, the next toward +k). Material 0 is no sample.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightSample {
    /// The emissive voxel's world voxel coordinate.
    pub voxel: [i32; 3],
    /// The material in bits 0..16 and the faces it shows in bits 16..22.
    pub material_faces: u32,
}

impl LightSample {
    /// The sample's material (bits 0..16); 0 is no sample.
    pub fn material(&self) -> MaterialId {
        (self.material_faces & 0xFFFF) as MaterialId
    }

    /// The faces the voxel shows: bit `2 k` toward -k, bit `2 k + 1` toward +k.
    pub fn faces(&self) -> u32 {
        self.material_faces >> 16
    }
}

/// Bytes of one [`LightSample`].
pub const LIGHT_SAMPLE_BYTES: u64 = 16;

/// Sample-sized slots past the reservation that hold the frame's candidate table: a header
/// and up to 1024 entries (`Frame` writes them; ADR-0025).
pub(crate) const LIGHT_TABLE_SLOTS: u64 = 1025;

/// The exposed emissive voxels of `Full` brick `brick` at brick slot `slot` of chunk `coord`,
/// in voxel-index order (x fastest); `emissive` and `opaque` are by material id. A voxel on
/// the brick's face looks across it into `neighbor(k, dir)`, the chunk's brick beside this
/// one on axis `k` toward `dir` (-1 or 1); with `None` (the chunk's face) that face counts
/// as exposed.
pub fn exposed_emitters<'a>(
    coord: ChunkCoord,
    slot: usize,
    brick: &Brick,
    emissive: &[bool],
    opaque: &[bool],
    neighbor: impl Fn(usize, i32) -> Option<&'a Brick>,
) -> Vec<LightSample> {
    scan_emitters(coord, slot, brick, emissive, opaque, neighbor).unwrap_or_default()
}

/// [`exposed_emitters`], `None` when the brick is not `Full` or its palette holds no emissive
/// material. The brick is read as masks ([`emitters::scan_masks`]), not decoded.
pub(super) fn scan_emitters<'a>(
    coord: ChunkCoord,
    slot: usize,
    brick: &Brick,
    emissive: &[bool],
    opaque: &[bool],
    neighbor: impl Fn(usize, i32) -> Option<&'a Brick>,
) -> Option<Vec<LightSample>> {
    let Brick::Full(p) = brick else {
        return None;
    };
    if !materials_of(p, |m| emissive[usize::from(m)]) {
        return None;
    }
    Some(emitters::scan_masks(
        coord, slot, p, emissive, opaque, neighbor,
    ))
}

/// The length of `n` samples thinned by [`thin_samples`] to at most `cap`.
pub(crate) fn thinned_len(n: usize, cap: u32) -> usize {
    let cap = cap.max(1) as usize;
    if n <= cap {
        n
    } else {
        n.div_ceil(n.div_ceil(cap))
    }
}

/// `samples` thinned to at most `cap` by keeping every `k`-th by index, `k` the least that
/// fits.
#[cfg(test)]
pub(super) fn thin_samples(samples: Vec<LightSample>, cap: u32) -> Vec<LightSample> {
    let n = samples.len();
    let cap = cap.max(1) as usize;
    if n <= cap {
        return samples;
    }
    let k = n.div_ceil(cap);
    samples.into_iter().step_by(k).collect()
}

/// A chunk's light samples: each emissive brick's list by brick slot (its range of the
/// light-sample buffer is in [`Ranges`]), plus cached total count and clean gathered/thinned
/// upload slice and power (Plan 0151 Phase 4).
#[derive(Default)]
pub(super) struct ChunkLights {
    pub(super) bricks: BTreeMap<u16, Vec<LightSample>>,
    /// Exact total samples across `bricks`, maintained in `O(1)` on every brick mutation.
    pub(super) total: usize,
    /// Cached `(thinned_samples, power)` for the current `bricks` at `light_chunk_cap`.
    cached: Option<(Box<[LightSample]>, f32)>,
    /// Whether the chunk holds a range in [`Ranges`]: the walks' and the readiness checks'
    /// test without a lookup there.
    pub(super) placed: bool,
}

impl ChunkLights {
    /// Replaces brick `slot`'s emitter list (removing it when empty) and invalidates the cache.
    pub(super) fn set_brick(&mut self, slot: u16, found: Vec<LightSample>) {
        if let Some(old) = self.bricks.remove(&slot) {
            self.total -= old.len();
        }
        if !found.is_empty() {
            self.total += found.len();
            self.bricks.insert(slot, found);
        }
        self.cached = None;
    }

    /// Inserts or replaces every `(slot, list)` pair and invalidates the cache.
    pub(super) fn extend_bricks(&mut self, lists: Vec<(u16, Vec<LightSample>)>) {
        for (slot, found) in lists {
            self.set_brick(slot, found);
        }
    }

    /// Clears all brick lists, returning whether any were present.
    pub(super) fn clear_bricks(&mut self) -> bool {
        if self.bricks.is_empty() {
            return false;
        }
        self.bricks.clear();
        self.total = 0;
        self.cached = None;
        true
    }

    /// Returns the cached thinned sample slice and unthinned emitted power, building it once on
    /// first read after a brick mutation.
    pub(super) fn samples(&mut self, cap: u32, emit_lum: &[f32]) -> (&[LightSample], f32) {
        if self.cached.is_none() {
            let cap_usize = cap.max(1) as usize;
            let mut power = 0.0f32;
            let mut out = Vec::with_capacity(thinned_len(self.total, cap));
            if self.total <= cap_usize {
                for s in self.bricks.values().flatten() {
                    power += emit_lum[usize::from(s.material())] * s.faces().count_ones() as f32;
                    out.push(*s);
                }
            } else {
                let k = self.total.div_ceil(cap_usize);
                for (idx, s) in self.bricks.values().flatten().enumerate() {
                    power += emit_lum[usize::from(s.material())] * s.faces().count_ones() as f32;
                    if idx % k == 0 {
                        out.push(*s);
                    }
                }
            }
            self.cached = Some((out.into_boxed_slice(), power));
        }
        let (samples, power) = self.cached.as_ref().expect("populated above");
        (samples, *power)
    }
}

impl GpuWorld {
    /// Replaces the light lists of `coord`'s bricks in `rescan` with their exposed emissive
    /// voxels, slot by slot in ascending order. The chunk's lists are looked up once for the
    /// record, not per slot: a fresh record visits every slot, most of them with no emitter.
    pub(super) fn note_lights(
        &mut self,
        coord: ChunkCoord,
        rescan: RescanSet,
        bricks: &Bricks<'_>,
        st: &mut SyncStats,
    ) {
        let mut held = self.lights.chunks.get_mut(&coord);
        // The lists of a chunk that held none, inserted after the walk.
        let mut fresh: Option<ChunkLights> = None;
        for slot in rescan.iter() {
            let brick = bricks.get(slot);
            let found = if brick.is_full() {
                st.light_bricks += 1;
                let found = self.mats.scan(coord, slot, |i| bricks.get(i));
                st.light_emitter_bricks += u64::from(found.is_some());
                found.unwrap_or_default()
            } else {
                Vec::new()
            };
            let chunk = match (&mut held, &mut fresh) {
                (Some(l), _) => l,
                (None, Some(l)) => l,
                (None, None) if !found.is_empty() => fresh.insert(ChunkLights::default()),
                (None, None) => continue,
            };
            chunk.set_brick(slot as u16, found);
        }
        if let Some(l) = fresh {
            self.lights.chunks.insert(coord, l);
            self.lights.touch(coord);
        }
    }

    /// Sets the light lists of a new full record of `coord` from its slot image: `lists`, the
    /// exposed emitters of each brick that has any by ascending slot, are what
    /// [`GpuWorld::note_lights`] makes over every slot of the record, with no brick scanned
    /// here. The record's held lists were cleared by its upload.
    pub(super) fn take_lights(&mut self, coord: ChunkCoord, lists: Vec<(u16, Vec<LightSample>)>) {
        if let Some(l) = self.lights.chunks.get_mut(&coord) {
            l.extend_bricks(lists);
        } else if !lists.is_empty() {
            let mut l = ChunkLights::default();
            l.extend_bricks(lists);
            self.lights.chunks.insert(coord, l);
            self.lights.touch(coord);
        }
    }

    /// The ranges of the light-sample buffer by the light radius (ADR-0025): a range more
    /// than `light_radius + 1` chunks from the focus chunk is released; a chunk within
    /// `light_radius` whose lists changed or that holds no range is written, nearest first,
    /// until the sync's sample budget is spent (each chunk at most once; the rest wait for the
    /// next sync). A chunk the buffer cannot fit evicts the farthest range beyond itself.
    ///
    /// The walks over `chunks` run only when their result can differ from the last full
    /// walk's: the release walk when the focus chunk or the held radius moved, the write walk
    /// also when an input changed since ([`LightMirror::stale`]) or a chunk waits for the
    /// sample budget. Otherwise the last walk left every chunk inside the radius written and
    /// nothing outside `r + 1` holding a range, and nothing since changed that.
    pub(super) fn place_lights(&mut self, enc: &mut wgpu::CommandEncoder, st: &mut SyncStats) {
        self.flush_dropped_lights(enc);
        self.lights.syncs += 1;
        let r = i64::from(self.cfg.light_radius.max(self.lights.hold));
        let f = self.window.focus;
        let moved = self.lights.walked != Some((f, r));
        let force = self.lights.force_walks;
        if !force && !moved && !self.lights.stale && self.lights.wait.is_empty() {
            st.light_oldest_wait = 0;
            return;
        }
        self.lights.walks += 1;
        let refused = st.light_refused;
        let d2 = |c: ChunkCoord| -> i64 { c.distance2(f) };
        if moved || force {
            let far: Vec<ChunkCoord> = self
                .lights
                .ranges
                .placed_coords()
                .filter(|c| d2(*c) > (r + 1) * (r + 1))
                .collect();
            for c in far {
                self.release_lights(c, enc);
            }
        }
        let cap = self.cfg.light_chunk_cap;
        let wanted = {
            profiling::scope!("mirror sync: wanted lights");
            let mut wanted: Vec<Wanted> = self
                .lights
                .chunks
                .iter()
                .filter(|(c, l)| d2(**c) <= r * r && (!l.placed || self.lights.dirty.contains(*c)))
                .map(|(c, l)| Wanted {
                    d2: d2(*c),
                    coord: *c,
                    placed: l.placed,
                    n: thinned_len(l.total, cap) as u32,
                })
                .collect();
            wanted.sort_unstable_by_key(|w| (w.d2, w.coord.0));
            wanted
        };
        let budget = u64::from(self.cfg.light_sync_samples);
        {
            profiling::scope!("mirror sync: write lights");
            write_walk(&wanted, budget, &mut SyncWalk { gw: self, enc, st });
        }
        st.light_demand = self.lights.live
            + wanted
                .iter()
                .filter(|w| self.lights.ranges.get(w.coord).is_none())
                .map(|w| u64::from(w.n))
                .sum::<u64>();
        // A dirty chunk outside the radius is rewritten when it comes back inside it.
        self.lights.wait.retain(|c, _| d2(*c) <= r * r);
        st.light_oldest_wait = self
            .lights
            .wait
            .values()
            .map(|&since| self.lights.syncs - since)
            .max()
            .unwrap_or(0);
        self.lights.walked = Some((f, r));
        // A refused chunk holds no range and stays wanted: the next sync walks again.
        self.lights.stale = st.light_refused != refused;
        self.lights.changes += 1;
    }

    /// Writes `coord`'s samples (thinned to the cap) into a new range, its old range zeroed and
    /// freed; `d2` is its squared chunk distance to the focus. When the buffer has no run, the
    /// farthest range beyond `d2` is evicted until one fits; with none left the chunk is
    /// refused (`None`) and holds no range. The samples written.
    pub(super) fn write_chunk_lights(
        &mut self,
        coord: ChunkCoord,
        d2: i64,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> WriteOutcome {
        let held = {
            profiling::scope!("mirror sync: release light range");
            let held = self.lights.ranges.get(coord).is_some();
            self.release_lights(coord, enc);
            held
        };
        let Some(l) = self.lights.chunks.get(&coord) else {
            return WriteOutcome::Wrote(0);
        };
        if l.total == 0 {
            self.lights.chunks.remove(&coord);
            self.lights.touch(coord);
            return WriteOutcome::Wrote(0);
        }
        // The thinned count first: a chunk the buffer refuses is not gathered.
        let n = thinned_len(l.total, self.cfg.light_chunk_cap) as u32;
        let placed = {
            profiling::scope!("mirror sync: place light range");
            let mut evicted = Vec::new();
            let placed =
                self.lights
                    .ranges
                    .place(coord, n, d2, self.window.focus, &mut evicted, st);
            let sync = self.lights.syncs;
            for (v, r) in evicted {
                if let Some(l) = self.lights.chunks.get_mut(&v) {
                    l.placed = false;
                }
                self.lights.released(v, r);
                self.zero_light_range((r.start, r.cap), enc);
                self.lights.wait.entry(v).or_insert(sync);
                self.lights.churn.evicted(v, sync);
                st.light_evicted += 1;
            }
            placed
        };
        let start = match placed {
            PlaceOutcome::Placed(s) => s,
            PlaceOutcome::Refused { any_far } => {
                st.light_refused += 1;
                self.lights.churn.refused(n, &self.lights.ranges, st);
                return WriteOutcome::Refused { any_far };
            }
        };
        profiling::scope!("mirror sync: gather lights");
        let power = {
            let l = self
                .lights
                .chunks
                .get_mut(&coord)
                .expect("a placed chunk has lists");
            l.placed = true;
            let (samples, power) = l.samples(self.cfg.light_chunk_cap, &self.mats.emit_lum);
            debug_assert_eq!(samples.len() as u32, n);
            self.up.belt.write(
                enc,
                &self.lights.buf,
                u64::from(start) * LIGHT_SAMPLE_BYTES,
                bytemuck::cast_slice(samples),
            );
            power
        };
        self.lights.noted.push(coord);
        st.writes += 1;
        st.bytes += u64::from(n) * LIGHT_SAMPLE_BYTES;
        st.light_samples += u64::from(n);
        st.light_chunks_written += 1;
        let sync = self.lights.syncs;
        self.lights.churn.written(coord, sync, held, st);
        self.lights.live += u64::from(n);
        self.lights.ranges.set_power(coord, power);
        self.lights.epoch += 1;
        WriteOutcome::Wrote(u64::from(n))
    }

    /// Zeroes and frees `coord`'s range, keeping its lists.
    pub(super) fn release_lights(&mut self, coord: ChunkCoord, enc: &mut wgpu::CommandEncoder) {
        if let Some(r) = self.lights.ranges.release(coord) {
            if let Some(l) = self.lights.chunks.get_mut(&coord) {
                l.placed = false;
            }
            self.lights.released(coord, r);
            self.zero_light_range((r.start, r.cap), enc);
        }
    }

    /// The chunks holding a range of the light-sample buffer: coordinate, start, length and
    /// power (the sum over the chunk's samples, before thinning, of its material's emitted
    /// luminance times its exposed faces; the render-side scale left out).
    pub fn light_chunks(&self) -> impl Iterator<Item = (ChunkCoord, u32, u32, f32)> + '_ {
        self.lights.ranges.placed_power()
    }

    /// The first slot of the candidate table in the light-sample buffer: just past the
    /// reservation.
    pub(crate) fn light_table_base(&self) -> u32 {
        self.cfg.light_samples
    }

    /// Holds ranges of the light-sample buffer out to `r` chunks of the focus, however small the
    /// light radius: a bake's chunk reads every emitter within the light radius of itself, not of
    /// the camera. The frame's candidate table still reads only the light radius.
    pub fn hold_lights(&mut self, r: i32) {
        self.lights.hold = r;
    }

    /// Whether every chunk with lights within the held radius holds a current range.
    pub(crate) fn lights_settled(&self) -> bool {
        let r = i64::from(self.cfg.light_radius.max(self.lights.hold));
        let f = self.window.focus;
        self.lights.chunks.iter().all(|(c, l)| {
            let d2: i64 = (0..3).map(|k| i64::from(c.0[k] - f.0[k]).pow(2)).sum();
            d2 > r * r || (l.placed && !self.lights.dirty.contains(c))
        })
    }

    /// A count that changes whenever [`GpuWorld::light_chunks`] does.
    pub(crate) fn light_epoch(&self) -> u64 {
        self.lights.epoch
    }

    /// Every chunk with lights and its note ([`GpuWorld::light_note`]), by coordinate. The bake
    /// half's shadow notes when they replace the whole (ADR-0083).
    pub(crate) fn light_notes(&self) -> Vec<([i32; 3], crate::bake::LightNote)> {
        let mut v: Vec<_> = self
            .lights
            .chunks
            .iter()
            .map(|(c, l)| (c.0, self.note_of(*c, l)))
            .collect();
        v.sort_unstable_by_key(|e| e.0);
        v
    }

    /// `c`'s light note: whether it holds an exposed emitter (as [`GpuWorld::emitters_near`]
    /// reads it), and whether its range is placed and clean (as
    /// [`GpuWorld::lights_ready_near`] reads it); `None` when the chunk holds no lights. A held
    /// chunk's note can read neither, which is not `None`: it still counts as not current.
    pub(crate) fn light_note(&self, c: ChunkCoord) -> Option<crate::bake::LightNote> {
        self.lights.chunks.get(&c).map(|l| self.note_of(c, l))
    }

    fn note_of(&self, c: ChunkCoord, l: &ChunkLights) -> crate::bake::LightNote {
        crate::bake::LightNote {
            emitter: l.total > 0,
            current: l.placed && !self.lights.dirty.contains(&c),
        }
    }

    /// The light radius in chunks ([`GpuWorldConfig::light_radius`]).
    pub fn light_radius(&self) -> i32 {
        self.cfg.light_radius
    }

    /// Forgets `coord`'s light samples; their range is zeroed and freed on the next sync.
    pub(super) fn drop_lights(&mut self, coord: ChunkCoord) {
        let dirty = self.lights.dirty.remove(&coord);
        let waited = self.lights.wait.remove(&coord).is_some();
        let held = self.lights.chunks.remove(&coord);
        if dirty || waited || held.is_some() {
            self.lights.touch(coord);
        }
        if let Some(r) = self.lights.ranges.forget(coord) {
            self.lights.noted.push(coord);
            self.lights.epoch += 1;
            self.lights.live -= u64::from(r.len);
            self.lights.dropped.push((r.start, r.cap));
        }
    }

    /// Zeroes and frees the ranges `drop_lights` set aside.
    pub(super) fn flush_dropped_lights(&mut self, enc: &mut wgpu::CommandEncoder) {
        if self.lights.dropped.is_empty() {
            return;
        }
        for r in std::mem::take(&mut self.lights.dropped) {
            self.zero_light_range(r, enc);
            self.lights.ranges.free_range(r);
        }
    }

    /// Zeroes a range of the light-sample buffer in the sync's encoder, ordered with its belt
    /// copies (a queue write would run before every command buffer of the submission and
    /// could zero a range a later copy refilled).
    pub(super) fn zero_light_range(
        &self,
        (start, len): (u32, u32),
        enc: &mut wgpu::CommandEncoder,
    ) {
        enc.clear_buffer(
            &self.lights.buf,
            u64::from(start) * LIGHT_SAMPLE_BYTES,
            Some(u64::from(len) * LIGHT_SAMPLE_BYTES),
        );
    }

    /// The light-sample buffer: [`LightSample`]s, holes of material 0 between the chunks'
    /// ranges.
    pub fn light_buffer(&self) -> &wgpu::Buffer {
        &self.lights.buf
    }

    /// Light samples live in the buffer: the sum of the chunks' ranges.
    pub fn light_samples(&self) -> u64 {
        self.lights.live
    }

    /// Whether every chunk with lights whose box lies within `r` chunks of `coord`'s box (the
    /// bake's candidate table's reach, `bake::job_table`) holds a current range of the
    /// light-sample buffer. The answer is kept by `coord` and `r` until a range, a chunk's
    /// membership or a dirty mark changes.
    pub fn lights_ready_near(&self, coord: ChunkCoord, r: i32) -> bool {
        let key = (self.lights.epoch, self.lights.changes);
        let mut cache = self
            .lights
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if cache.key != key {
            cache.key = key;
            cache.answers.clear();
        }
        *cache
            .answers
            .entry((coord, r))
            .or_insert_with(|| crate::debug::lights_ready_near_uncached(self, coord, r))
    }

    /// Whether a chunk holding an exposed emitter lies with its box within `r` chunks of
    /// `coord`'s box (the bake's candidate table's reach, as [`GpuWorld::lights_ready_near`]
    /// reads it).
    pub(crate) fn emitters_near(&self, coord: ChunkCoord, r: i32) -> bool {
        self.lights
            .chunks
            .iter()
            .any(|(c, l)| boxes_within(*c, coord, r) && l.total > 0)
    }

    /// `coord`'s range of the light-sample buffer, start and length.
    pub fn light_range(&self, coord: ChunkCoord) -> Option<(u32, u32)> {
        self.lights.ranges.get(coord)
    }
}

/// Whether chunk `a`'s box lies within `r` chunks of chunk `b`'s: the squared gap between the
/// boxes, in chunks, under `r^2` (the bake's candidate table's reach).
pub(crate) fn boxes_within(a: ChunkCoord, b: ChunkCoord, r: i32) -> bool {
    let gap2: i64 = (0..3)
        .map(|k| i64::from(((a.0[k] - b.0[k]).abs() - 1).max(0)).pow(2))
        .sum();
    gap2 < i64::from(r).pow(2)
}

#[cfg(test)]
mod tests;
