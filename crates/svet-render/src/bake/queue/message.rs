//! The frame's message to the bake half (ADR-0083): one owned value a step reads, and the render
//! half's mailbox the edits and the stream workers' results wait in until the next step.

use std::collections::HashSet;

use super::shadow::ShadowNotes;
use super::*;

/// Internal backing of [`ResidentFn`].
#[derive(Clone)]
enum ResidentKind {
    /// Read from [`BakeQueue::resident_full`], maintained by [`Arrival::Residency`] deltas.
    Tracked,
    /// Read from a caller-provided predicate or snapshot.
    Rule(Arc<dyn Fn(ChunkCoord) -> bool + Send + Sync>),
}

/// Which chunks a streamed world holds full, as owned data the step reads on whichever thread
/// runs it: the queue's delta-fed residency set ([`ResidentFn::tracked`]), a snapshot of the
/// streamer's full tier ([`ResidentFn::of_chunks`]), or a rule of its own
/// ([`ResidentFn::of_rule`], a rig's).
#[derive(Clone)]
pub struct ResidentFn(ResidentKind);

impl ResidentFn {
    /// Reads full-chunk residency from the bake queue's own delta-fed set
    /// ([`crate::LightStoreMut::sync_residency`]), avoiding per-frame `Arc<HashSet>` sharing.
    pub fn tracked() -> Self {
        Self(ResidentKind::Tracked)
    }

    /// The chunks of `full` (the streamer's `full_chunks`, a shared snapshot).
    pub fn of_chunks(full: Arc<HashSet<ChunkCoord>>) -> Self {
        Self(ResidentKind::Rule(Arc::new(move |c| full.contains(&c))))
    }

    /// The chunks `rule` holds.
    pub fn of_rule(rule: impl Fn(ChunkCoord) -> bool + Send + Sync + 'static) -> Self {
        Self(ResidentKind::Rule(Arc::new(rule)))
    }

    /// Whether `c` is resident full (for [`ResidentFn::of_chunks`] and [`ResidentFn::of_rule`];
    /// [`ResidentFn::tracked`] requires the bake queue's delta-fed set and returns `false` here).
    pub fn holds(&self, c: ChunkCoord) -> bool {
        match &self.0 {
            ResidentKind::Tracked => false,
            ResidentKind::Rule(f) => f(c),
        }
    }

    /// Whether `c` is resident full, reading `tracked` when [`ResidentFn::tracked`] is active.
    pub(crate) fn holds_with(&self, c: ChunkCoord, tracked: &ChunkSet) -> bool {
        match &self.0 {
            ResidentKind::Tracked => tracked.contains(&c.0),
            ResidentKind::Rule(f) => f(c),
        }
    }

    /// Whether this reads from the queue's delta-fed residency set.
    pub(crate) fn is_tracked(&self) -> bool {
        matches!(self.0, ResidentKind::Tracked)
    }
}

/// The settings the frame sets each step, from its lighting and look parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StepSettings {
    pub dig_store_hold: bool,
    /// The shader's frame of the frame being encoded (`Params.frame`): the clock a fade in the
    /// light pass is stamped, read and freed in (ADR-0108). Another counter than the message's.
    pub shader_frame: u32,
    pub far_normal: [f32; 2],
}

/// A change to the bake half's knobs (the frame's `set_bake_*`, a caller's
/// [`crate::LightStoreMut::set_bake_queue`]): applied to the books in the step that reads its message,
/// in arrival order, never from the render thread directly (ADR-0083).
pub(crate) type KnobSet = Box<dyn FnOnce(&mut BakeQueue) + Send + Sync>;

/// What reached the render half between two steps, in arrival order: an order the books keep,
/// since an edit drops a chunk's masks and a result after it brings new ones.
pub(crate) enum Arrival {
    /// An edit's box (`min ..= max`, voxels).
    Box([[i32; 3]; 2]),
    /// The stream workers' prepared masks.
    Masks(Vec<(ChunkCoord, Arc<PreparedMasks>)>),
    /// Incremental (or initial whole) full-chunk residency updates from the streamer.
    Residency(svet_world::stream::FullResidencyDelta),
    /// A knob set.
    Set(KnobSet),
}

/// What the public reads must count of arrivals the books have not taken: the chunks within a
/// voxel of a box and those with masks.
#[derive(Default)]
struct Overlay {
    /// The chunks within a voxel of a box.
    near: HashSet<[i32; 3]>,
    /// The chunks with masks.
    masked: HashSet<[i32; 3]>,
}

impl Overlay {
    fn is_empty(&self) -> bool {
        self.near.is_empty() && self.masked.is_empty()
    }
}

/// The render half's mailbox: the arrivals since the last message, which the next message
/// carries whole, and what the messages sent since the last applied list carried. The public
/// reads of the books consult it ([`super::QueueRead`]), so an edit reads as it did when its
/// box went into the books at once: the chunks within a voxel of a box not yet answered have no
/// known facelessness, seal or block reason, nor have those with masks not yet answered. A
/// message is answered once a write list made from it or a later one is applied
/// ([`Inbox::answered`]): the books that list came from had taken it.
#[derive(Default)]
pub(crate) struct Inbox {
    arrivals: Vec<Arrival>,
    masks_bytes: usize,
    waiting: Overlay,
    /// The messages sent and not yet answered: their frame and their overlay.
    sent: std::collections::VecDeque<(u64, Overlay)>,
}

/// The chunks within a voxel of the box `min ..= max`.
pub(super) fn box_near(min: [i32; 3], max: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    let lo = min.map(|v| (v - 1).div_euclid(64));
    let hi = max.map(|v| (v + 1).div_euclid(64));
    (lo[2]..=hi[2]).flat_map(move |z| {
        (lo[1]..=hi[1]).flat_map(move |y| (lo[0]..=hi[0]).map(move |x| [x, y, z]))
    })
}

impl Inbox {
    /// An edit's box (`min ..= max`, voxels) into the next message, which the step takes first:
    /// the chunks within a voxel of it lose their prepared masks and their known facelessness,
    /// and a running job's block for them is thrown away; the box's rings are read in that step.
    pub(crate) fn push_box(&mut self, min: [i32; 3], max: [i32; 3]) {
        self.waiting.near.extend(box_near(min, max));
        self.arrivals.push(Arrival::Box([min, max]));
    }

    /// The stream workers' results into the next message; one made under other classes than
    /// the step's material table is dropped there.
    pub(crate) fn push_masks(&mut self, prepared: &[(ChunkCoord, svet_world::stream::Prepared)]) {
        let masks: Vec<_> = prepared
            .iter()
            .filter_map(|(c, p)| {
                let p = p.0.clone().downcast::<ChunkPrepared>().ok()?;
                Some((*c, p.masks.clone()))
            })
            .collect();
        if !masks.is_empty() {
            let batch_bytes: usize = masks.iter().map(|(_, m)| m.masks.bytes()).sum();
            self.waiting.masked.extend(masks.iter().map(|(c, _)| c.0));
            self.arrivals.push(Arrival::Masks(masks));
            self.masks_bytes += batch_bytes;
            // Bound queued mask arrivals during bulk residency streaming (ADR-0143) by dropping
            // the oldest mask batches once above INBOX_MASKS_CAP_BYTES while keeping every Box,
            // Residency and Set arrival intact.
            if self.masks_bytes > INBOX_MASKS_CAP_BYTES {
                for a in &mut self.arrivals {
                    if self.masks_bytes <= INBOX_MASKS_CAP_BYTES {
                        break;
                    }
                    if let Arrival::Masks(v) = a
                        && !v.is_empty()
                    {
                        let dropped: usize = v.iter().map(|(_, m)| m.masks.bytes()).sum();
                        v.clear();
                        self.masks_bytes = self.masks_bytes.saturating_sub(dropped);
                    }
                }
                self.arrivals
                    .retain(|a| !matches!(a, Arrival::Masks(v) if v.is_empty()));
            }
        }
    }

    /// A full-residency delta into the next message.
    pub(crate) fn push_residency(&mut self, delta: svet_world::stream::FullResidencyDelta) {
        if !matches!(delta, svet_world::stream::FullResidencyDelta::Empty) {
            self.arrivals.push(Arrival::Residency(delta));
        }
    }

    /// A knob set into the next message.
    pub(crate) fn push_set(&mut self, set: KnobSet) {
        self.arrivals.push(Arrival::Set(set));
    }

    /// The arrivals, for the message of `frame`; what they carry stays counted until a list
    /// made from that message or a later one is applied.
    pub(crate) fn take(&mut self, frame: u64) -> Vec<Arrival> {
        let o = std::mem::take(&mut self.waiting);
        if !o.is_empty() {
            self.sent.push_back((frame, o));
        }
        self.masks_bytes = 0;
        std::mem::take(&mut self.arrivals)
    }

    /// A list made from the message of `frame` was applied: every message up to it is answered.
    pub(crate) fn answered(&mut self, frame: u64) {
        while self.sent.front().is_some_and(|(f, _)| *f <= frame) {
            self.sent.pop_front();
        }
    }

    fn overlays(&self) -> impl Iterator<Item = &Overlay> {
        std::iter::once(&self.waiting).chain(self.sent.iter().map(|(_, o)| o))
    }

    /// Whether an edit's box waits or is not yet answered.
    pub(crate) fn has_box(&self) -> bool {
        self.overlays().any(|o| !o.near.is_empty())
    }

    /// Whether `c` lies within a voxel of a box not yet answered.
    pub(crate) fn near(&self, c: [i32; 3]) -> bool {
        self.overlays().any(|o| o.near.contains(&c))
    }

    /// Whether a box or masks not yet answered will clear `c`'s facelessness and block reason.
    pub(crate) fn unknown(&self, c: [i32; 3]) -> bool {
        self.overlays()
            .any(|o| o.near.contains(&c) || o.masked.contains(&c))
    }
}

/// The frame's message: everything the bake half reads of the frame in a step, owned.
pub(crate) struct FrameMessage {
    /// The message's frame: the render half's count of messages since the queue started, one a
    /// frame call. A job's stamp, an edit's stale mark and a write list's name read it
    /// (ADR-0083); in lockstep it is the step's number.
    pub frame: u64,
    /// When the frame's call began: the time to the step is its setup stage.
    pub start: StepStart,
    pub view: QueueView,
    /// The mirror's change list with each changed chunk's state ([`super::notes`]).
    pub notes: ShadowNotes,
    /// [`BakeRun::sky`].
    pub sky: u32,
    pub settings: StepSettings,
    pub arrivals: Vec<Arrival>,
    /// The fade stamps the render half wrote at apply since the last message, for the store's
    /// copy and the book of fades ([`BakeQueue::stamped`]); in lockstep the step takes them
    /// itself.
    pub landed: Vec<Stamped>,
}

impl FrameMessage {
    /// `self` followed by the `newer` message the bake half had not read yet, as one: the newest
    /// view, notes' state, sky, key and settings, the change lists, arrivals and landing words
    /// appended in order.
    pub(crate) fn coalesce(mut self, newer: FrameMessage) -> FrameMessage {
        let FrameMessage {
            frame,
            start,
            view,
            notes,
            sky,
            settings,
            arrivals,
            landed,
        } = newer;
        self.notes = self.notes.then(notes);
        self.arrivals.extend(arrivals);
        self.landed.extend(landed);
        FrameMessage {
            frame,
            start,
            view,
            sky,
            settings,
            ..self
        }
    }
}

impl BakeQueue {
    /// The message's settings and arrivals into the books, ahead of everything else the step
    /// does: the books stand as they would have had each arrival gone in where it reached the
    /// frame.
    pub(super) fn take_message(
        &mut self,
        frame: u64,
        settings: StepSettings,
        arrivals: Vec<Arrival>,
        materials: &MaterialTable,
        next_eye: [i32; 3],
    ) {
        let s = settings;
        self.frame = frame;
        self.dig_store_hold = s.dig_store_hold;
        self.shader_frame = s.shader_frame;
        self.far_normal = s.far_normal;
        for a in arrivals {
            match a {
                Arrival::Box([min, max]) => self.take_box(min, max),
                Arrival::Masks(m) => self.take_masks(m, materials, next_eye),
                Arrival::Residency(delta) => self.take_residency(delta),
                Arrival::Set(set) => set(self),
            }
        }
    }

    /// Applies one full-residency delta to the bake-side set.
    fn take_residency(&mut self, delta: svet_world::stream::FullResidencyDelta) {
        use svet_world::stream::FullResidencyDelta;
        match delta {
            FullResidencyDelta::Empty => {}
            FullResidencyDelta::Delta {
                loaded_full,
                left_full,
            } => {
                for c in loaded_full {
                    self.resident_full.insert(c.0);
                }
                for c in left_full {
                    self.resident_full.remove(&c.0);
                }
            }
            FullResidencyDelta::Whole(coords) => {
                self.resident_full.clear();
                self.resident_full.extend(coords.into_iter().map(|c| c.0));
            }
        }
    }

    /// A stream result: one made under other classes than `materials`' is dropped; chunks
    /// outside the active bake eviction ring drop their mask payload in `O(1)` (ADR-0143).
    fn take_masks(
        &mut self,
        prepared: Vec<(ChunkCoord, Arc<PreparedMasks>)>,
        materials: &MaterialTable,
        eye: [i32; 3],
    ) {
        let classes = self.classes(materials);
        let classes = classes.as_slice();
        let bake_r = self.active_radius;
        let evict_r = bake_r.map(|r| r + ACTIVE_BAKE_HYSTERESIS);
        for (c, m) in prepared {
            self.stats.hook_chunks += 1;
            self.stats.hook_ns += m.ns;
            self.stats.hook_max_ns = self.stats.hook_max_ns.max(m.ns);
            self.stats.seal_ns += m.seal_ns;
            self.stats.seal_max_ns = self.stats.seal_max_ns.max(m.seal_ns);
            if m.classes.as_slice() != classes {
                continue;
            }
            if !Self::in_ring_at(eye, evict_r, c.0) {
                continue;
            }
            let changed = self.sealed.take(&m);
            for ch in changed {
                if Self::in_ring_at(eye, bake_r, ch) {
                    self.touched.insert(ch);
                }
            }
            self.prepared_bytes += m.masks.bytes();
            if let Some(old) = self.prepared.insert(c.0, m) {
                self.prepared_bytes -= old.masks.bytes();
            }
            self.faceless.remove(&c.0);
            if Self::in_ring_at(eye, bake_r, c.0) {
                self.touched.insert(c.0);
            }
            self.blocked.remove(&c.0);
        }
        if self.prepared_bytes > PREPARED_BYTES_MAX {
            // First drop anything outside the active eviction ring in O(N) without sorting.
            if evict_r.is_some() {
                let mut bytes = self.prepared_bytes;
                self.prepared.retain(|c, m| {
                    let keep = Self::in_ring_at(eye, evict_r, *c);
                    if !keep {
                        bytes = bytes.saturating_sub(m.masks.bytes());
                    }
                    keep
                });
                self.prepared_bytes = bytes;
            }
        }
        if self.prepared_bytes > PREPARED_BYTES_MAX {
            // The farthest from the eye go first, to nine tenths of the cap.
            let mut by: Vec<(i64, [i32; 3])> = self
                .prepared
                .keys()
                .map(|c| {
                    let d: i64 = (0..3).map(|k| i64::from(c[k] - eye[k]).pow(2)).sum();
                    (d, *c)
                })
                .collect();
            by.sort_unstable();
            while self.prepared_bytes > PREPARED_BYTES_MAX / 10 * 9 {
                let Some((_, c)) = by.pop() else { break };
                if let Some(m) = self.prepared.remove(&c) {
                    self.prepared_bytes -= m.masks.bytes();
                }
            }
        }
    }

    /// An edit's box: the chunks within a voxel of it lose their prepared masks and their known
    /// facelessness, and a running job's block for them is thrown away; the box's rings are read
    /// in this step.
    fn take_box(&mut self, min: [i32; 3], max: [i32; 3]) {
        self.boxes.push([min, max]);
        self.sealed.forget(min, max);
        for c in box_near(min, max) {
            if let Some(m) = self.prepared.remove(&c) {
                self.prepared_bytes -= m.masks.bytes();
            }
            self.faceless.remove(&c);
            self.touched.insert(c);
            self.blocked.remove(&c);
            // A listing in the pool's hands read the world before the box: dropped, and the
            // chunk is listed again as a touched candidate.
            self.listing.remove(&c);
            if self.lp.chunks().any(|j| j.0 == c) {
                // The box is in this step's message: it stales a job stamped before that.
                self.stale.insert(c, self.frame);
            }
        }
    }
}
