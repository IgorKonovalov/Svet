//! The bake half's step with no device (ADR-0083): a recording render half stands in for the
//! GPU, echoing each submit's entries back as drawn when the test lets it.

use super::shadow::{ChunkNote, LightNote, MirrorRead, notes};
use super::*;
use svet_world::{
    AIR, EditOp, FIXED_ONE, Fixed3, Material, MaterialTable, Mode, UniformSource, WorldWriter,
};

/// Chunks along x; a rock slab fills z 0 ..= 7 across them.
const CHUNKS: [i32; 3] = [3, 1, 1];
const SLAB_TOP: i32 = 8;

fn box_op(min: [i64; 3], max: [i64; 3], mode: Mode) -> EditOp {
    EditOp::box_(
        Fixed3(min.map(|v| v * FIXED_ONE)),
        Fixed3(max.map(|v| v * FIXED_ONE)),
        mode,
    )
}

/// The slab world `n` chunks along x.
fn world_of(n: i32) -> WorldWriter {
    let mut t = MaterialTable::new();
    let rock = t.push(Material::named("rock"));
    let (mut w_writer, _residency) = World::generate(
        ChunkExtent::new([0, 0, 0], [n, 1, 1]),
        &UniformSource(AIR),
        &t,
    )
    .into_writer();
    // One box a chunk: an edit's extent is bounded.
    for x in 0..i64::from(n) {
        let max = [64 * x + 63, 63, i64::from(SLAB_TOP) - 1];
        w_writer
            .apply(&box_op([64 * x, 0, 0], max, Mode::Fill(rock)))
            .expect("resident");
    }
    w_writer
}

/// The mirror as the render half would read it: every chunk of the world held full, its uploads
/// done, no light.
struct Mirror {
    changed: Vec<ChunkCoord>,
    /// The window's chunks along x.
    size: i32,
    /// The chunks held, `0 .. held` along x; the rest not yet streamed in.
    held: i32,
    /// Every column's lowest top: the slab's, or one over the chunks' reach (buried).
    lowest: i32,
    /// The light radius: 2, or 0 where the rule's footprint (the columns within it) must lie in
    /// the one-chunk-wide window.
    lr: i32,
    /// The window's chunks along y and z (1 and 1 but where a rule rig widens it).
    dims: [i32; 2],
    /// Chunks of the window not mirrored (not yet streamed in, or evicted).
    absent: ChunkSet,
    /// Chunks mirrored as their LOD version.
    lod: ChunkSet,
    /// Columns whose lowest top is not `lowest`.
    tops: std::collections::HashMap<[i32; 2], i32>,
    /// The chunks with lights and their state, and the chunks whose state changed.
    lights: Vec<([i32; 3], LightNote)>,
    light_changed: Vec<ChunkCoord>,
}

impl MirrorRead for Mirror {
    fn window(&self) -> ChunkExtent {
        ChunkExtent::new([0, 0, 0], [self.size, self.dims[0], self.dims[1]])
    }
    fn light_radius(&self) -> i32 {
        self.lr
    }
    fn chunk_note(&self, c: ChunkCoord) -> ChunkNote {
        let mirrored = c.0[0] < self.held && !self.absent.contains(&c.0);
        ChunkNote {
            mirrored,
            lod: mirrored && self.lod.contains(&c.0),
            pending: false,
        }
    }
    fn chunks(&self) -> Vec<ChunkCoord> {
        let mut out = Vec::new();
        for z in 0..self.dims[1] {
            for y in 0..self.dims[0] {
                for x in 0..self.held {
                    if !self.absent.contains(&[x, y, z]) {
                        out.push(ChunkCoord([x, y, z]));
                    }
                }
            }
        }
        out
    }
    fn column_lowest(&self, x: i32, y: i32) -> i32 {
        self.tops.get(&[x, y]).copied().unwrap_or(self.lowest)
    }
    fn light_note(&self, c: ChunkCoord) -> Option<LightNote> {
        self.lights.iter().find(|(k, _)| *k == c.0).map(|(_, l)| *l)
    }
    fn light_notes(&self) -> Vec<([i32; 3], LightNote)> {
        self.lights.clone()
    }
}

/// One applied write: the frame it was applied in, its offset, kind and bytes.
#[derive(Clone, Debug)]
struct Applied {
    offset: u64,
    kind: usize,
    bytes: usize,
}

struct Recorder<'a> {
    out: &'a mut Vec<Applied>,
    /// The pool's bytes as the writes leave them, in the order applied, where a test keeps one.
    pool: Option<&'a mut Vec<u8>>,
}

impl Applier for Recorder<'_> {
    fn write(&mut self, offset: u64, data: &[u8], kind: usize) {
        self.out.push(Applied {
            offset,
            kind,
            bytes: data.len(),
        });
        if let Some(pool) = self.pool.as_mut() {
            let at = offset as usize;
            if pool.len() < at + data.len() {
                pool.resize(at + data.len(), 0);
            }
            pool[at..at + data.len()].copy_from_slice(data);
        }
    }
}

/// The recording render half: submits issued in order, read back as drawn unless `hold`.
#[derive(Default)]
struct Half {
    frame: u64,
    hold: bool,
    flights: VecDeque<Vec<[u32; FACE_WORDS]>>,
    /// Each submit's entries' slots in order, by the frame it was issued in.
    issued: Vec<(u64, Vec<u32>)>,
    lists: Lists,
    /// The frame each list taken was named by ([`WriteList::frame`]), in order.
    named: Vec<u64>,
    applied: Vec<Applied>,
    /// Each read-back's GPU milliseconds, 0.1 where unset.
    ms: Option<f64>,
    /// The pool's bytes as the applied writes leave them, where a test keeps them.
    pool: Option<Vec<u8>>,
    /// Every read-back carries light: a face's samples each read its voxel's `x / 64`, and its
    /// first round 8 more in all, so a chunk's values differ from its neighbour's and a
    /// coarse block's from its refinement's. Off, every value reads 0.
    glow: bool,
}

impl RenderHalf for Half {
    fn poll(&mut self) {}
    fn tables(&mut self, _: &[(usize, ChunkCoord)]) {}
    fn refresh_tables(&mut self, _: &[(usize, ChunkCoord)]) {}
    fn write_params(&mut self) {}
    fn issue(&mut self, p: Prepared) {
        self.issued
            .push((self.frame, p.input.iter().map(|r| r[17]).collect()));
        self.flights.push_back(p.input);
    }
    fn collect(&mut self, unread: usize) -> Option<ReadBack> {
        if self.flights.is_empty() || (self.hold && self.flights.len() <= unread) {
            return None;
        }
        let mut input = self.flights.pop_front()?;
        if self.glow {
            for w in &mut input {
                let first = if w[4] == 0 { 8.0 } else { 0.0 };
                let sum = w[5] as f32 * (w[0] as i32 as f32 / 64.0) + first;
                w[6..12].fill(sum.to_bits());
            }
        }
        Some(ReadBack {
            words: input.iter().flatten().copied().collect(),
            mapped: true,
            seconds: 0.001,
            gpu_ms: Some(self.ms.unwrap_or(0.1)),
            timer_ms: None,
        })
    }
    fn cap(&self) -> Option<usize> {
        self.lists.cap
    }
    fn apply(&mut self, lists: Vec<WriteList>, frame: u64) -> Vec<Stamped> {
        self.named.extend(lists.iter().map(|l| l.frame));
        self.lists.take(lists);
        let mut out = Recorder {
            out: &mut self.applied,
            pool: self.pool.as_mut(),
        };
        let landed = self.lists.apply(frame, &mut out).1;
        self.lists.confirm_all();
        landed
    }
}

/// The bake half and its frame: the queue, the store, the shadow, and the recording half.
struct Rig {
    world: Arc<World>,
    /// The world's writer: the edits a test makes.
    writer: WorldWriter,
    mirror: Mirror,
    shadow: Shadow,
    seen: Option<ChunkExtent>,
    queue: BakeQueue,
    store: Store,
    half: Half,
    /// The settings each message carries: the queue's own at its start.
    settings: StepSettings,
    /// The render half's mailbox.
    inbox: Inbox,
    /// The shader's frame each message carries, ahead of the message's own (wrapping).
    shader_ahead: u32,
    /// The sample cap each message's view sets (`QueueView::samples`); `None` prices it.
    samples: Option<u64>,
    /// What else each message's view and run carry: the camera, a streamed world's residency
    /// (the mirror's full chunks) with the streamer's LOD and full radii, and the sky's word.
    view: RigView,
}

/// [`Rig::view`]: a bounded world under no sky, the camera at `[32, 32, 32]`, by default.
struct RigView {
    eye: [f32; 3],
    /// The residency read from the mirror's full chunks at each message (a streamed world).
    streamed: bool,
    lod_radius: Option<i32>,
    full_radius: Option<i32>,
    sky: u32,
}

impl Default for RigView {
    fn default() -> Self {
        Self {
            eye: [32.0, 32.0, 32.0],
            streamed: false,
            lod_radius: None,
            full_radius: None,
            sky: 0,
        }
    }
}

impl Rig {
    /// Puts the rig on `writer`'s world: the reads take its world, the edits its writer.
    fn set_world(&mut self, writer: WorldWriter) {
        self.world = Arc::clone(writer.world());
        self.writer = writer;
    }

    fn new(cap: Option<usize>) -> Self {
        Self::sized(cap, CHUNKS[0], CHUNKS[0])
    }

    /// The rig over [`world_of`]`(size)`, its first `held` chunks in the mirror.
    fn sized(cap: Option<usize>, size: i32, held: i32) -> Self {
        let settings = BakeSettings {
            round: 64,
            brick_samples: 64,
            ..BakeSettings::default()
        };
        let mut store = Store::new(64 << 20);
        let mirror = Mirror {
            changed: Vec::new(),
            size,
            held,
            lowest: SLAB_TOP,
            lr: 2,
            dims: [1, 1],
            absent: ChunkSet::default(),
            lod: ChunkSet::default(),
            tops: Default::default(),
            lights: Vec::new(),
            light_changed: Vec::new(),
        };
        store.start_queue(mirror.window(), settings.cell);
        let _ = store.take_direct();
        let mut half = Half::default();
        half.lists.cap = cap;
        let queue = BakeQueue::new(settings, Slice::flat(4.0));
        let step_settings = StepSettings {
            dig_store_hold: queue.dig_store_hold,
            shader_frame: 0,
            far_normal: queue.far_normal,
        };
        let writer = world_of(size);
        Self {
            world: Arc::clone(writer.world()),
            writer,
            mirror,
            shadow: Shadow::default(),
            seen: None,
            queue,
            store,
            half,
            settings: step_settings,
            inbox: Inbox::default(),
            shader_ahead: 0,
            samples: None,
            view: RigView::default(),
        }
    }

    /// One frame: the message (the mirror's changes since the last), then the bake half's step.
    fn step(&mut self) {
        let msg = self.message();
        self.run(msg);
    }

    /// The next frame's message (the mirror's changes since the last), sent: its arrivals are
    /// counted by the mailbox until a list made from it is applied.
    fn message(&mut self) -> FrameMessage {
        let changed = std::mem::take(&mut self.mirror.changed);
        let light_changed = std::mem::take(&mut self.mirror.light_changed);
        let first = self.seen.is_none();
        let n = notes(
            &self.mirror,
            (!first).then_some(changed),
            (!first).then_some(light_changed),
            self.seen,
        );
        self.seen = n.window;
        self.half.frame += 1;
        let resident = self.view.streamed.then(|| {
            let full: std::collections::HashSet<ChunkCoord> = self
                .mirror
                .chunks()
                .into_iter()
                .filter(|&c| !self.mirror.chunk_note(c).lod)
                .collect();
            ResidentFn::of_chunks(Arc::new(full))
        });
        let view = QueueView {
            eye: self.view.eye,
            forward: [1.0, 0.0, 0.0],
            resident,
            samples: self.samples,
            hold: None,
            half_angle: 1.0,
            frustum: None,
            full_radius: self.view.full_radius,
            lod_radius: self.view.lod_radius,
            focal_px: None,
        };
        let frame = self.half.frame;
        self.settings.shader_frame = (frame as u32).wrapping_add(self.shader_ahead);
        FrameMessage {
            frame,
            start: StepStart::now(),
            view,
            notes: n,
            sky: self.view.sky,
            settings: self.settings,
            arrivals: self.inbox.take(frame),
            landed: Vec::new(),
        }
    }

    /// The bake half's step on `msg` (the newest, or several coalesced); its lists apply in the
    /// same call, which answers every message up to it.
    fn run(&mut self, msg: FrameMessage) {
        let frame = msg.frame;
        self.queue
            .step(
                &mut self.shadow,
                &self.world,
                &mut self.store,
                msg,
                &mut self.half,
            )
            .expect("the step runs");
        self.inbox.answered(frame);
    }

    /// The public reads as the frame makes them.
    fn read(&self) -> QueueRead<'_> {
        QueueRead {
            src: ReadSource::Live {
                queue: &self.queue,
                store: &self.store,
            },
            inbox: &self.inbox,
        }
    }

    /// An edit's box, mirrored and handed to the queue as the frame does.
    fn carve(&mut self, min: [i32; 3], max: [i32; 3]) {
        let r = self
            .writer
            .apply(&box_op(min.map(i64::from), max.map(i64::from), Mode::Carve))
            .expect("resident");
        let (lo, hi) = r.aabb.expect("voxels changed");
        for x in lo.0[0].div_euclid(64)..=hi.0[0].div_euclid(64) {
            self.mirror.changed.push(ChunkCoord([x, 0, 0]));
        }
        self.inbox.push_box(lo.0, hi.0);
    }

    /// Steps until `pred` holds, at most 400 frames.
    fn until(&mut self, what: &str, pred: impl Fn(&Self) -> bool) {
        for _ in 0..400 {
            if pred(self) {
                return;
            }
            self.step();
        }
        panic!("{what} within 400 frames");
    }
}

const A: [i32; 3] = [0, 0, 0];

/// A box in chunk 1 within a dig's reach of chunk 0's surface bricks but more than a voxel from
/// them: chunk 0 is in its ring and not withdrawn.
const NEAR_A: ([i32; 3], [i32; 3]) = ([76, 20, 4], [79, 23, 7]);

/// Done-when (2) of Plan 0099 Phase 2, with its amended case. A job takes the stamp of the frame
/// message it joined the loop at; a change carried by a later message stales its result, which
/// is released and its chunk queued again; a change in an earlier message leaves it placed. The
/// render half holds the read-back over the later message (a submit planned from one message
/// and issued, or mapped, frames on).
#[test]
fn a_change_after_a_submit_stales_its_result_and_one_before_does_not() {
    // After: chunk 0's job is in flight, held, when the box's message arrives.
    let mut rig = Rig::new(None);
    rig.until("chunk 0's job issued", |r| {
        r.queue.lp.stamps.contains_key(&A) && !r.half.flights.is_empty()
    });
    rig.half.hold = true;
    let stamp = rig.queue.lp.stamps[&A];
    assert!(rig.store.block(ChunkCoord(A)).is_none());
    let (lo, hi) = NEAR_A;
    rig.carve(lo, hi);
    rig.step();
    let at = rig
        .queue
        .stale
        .get(&A)
        .copied()
        .expect("chunk 0 marked by the box");
    assert!(at > stamp, "the box's message {at} after the job's {stamp}");
    assert!(
        rig.queue.lp.stamps.get(&A) == Some(&stamp),
        "chunk 0 is not withdrawn"
    );
    rig.half.hold = false;
    rig.until("the held job read back", |r| {
        !r.queue.lp.stamps.get(&A).is_some_and(|&s| s == stamp)
    });
    assert!(
        rig.store.block(ChunkCoord(A)).is_none(),
        "the stale block is released"
    );
    assert!(!rig.queue.stale.contains_key(&A));
    rig.until("chunk 0 queued again", |r| {
        r.queue.lp.stamps.get(&A).is_some_and(|&s| s > at)
    });
    rig.until("chunk 0's new block", |r| {
        r.store.block(ChunkCoord(A)).is_some()
    });

    // Before: the same box's message comes before chunk 0's job joins the loop.
    let mut rig = Rig::new(None);
    rig.carve(lo, hi);
    rig.step();
    let mut stamp = None;
    for _ in 0..400 {
        if let Some(&s) = rig.queue.lp.stamps.get(&A) {
            stamp = Some(s);
        }
        if rig.store.block(ChunkCoord(A)).is_some() {
            break;
        }
        rig.step();
    }
    let stamp = stamp.expect("chunk 0's job joined the loop");
    // The box's message is frame 1: a job listed in that step is listed after the box is taken.
    assert!(stamp >= 1, "a job stamped at or after the box's message");
    assert!(!rig.queue.stale.contains_key(&A));
    assert!(
        rig.store.block(ChunkCoord(A)).is_some(),
        "a job stamped after the change is placed"
    );
}

/// Done-when (7) of Plan 0099 Phase 2, under Phase 3c's order: with landings over the frame's
/// cap already waiting, the step that takes a dig's box makes one edit list holding, for each
/// touched chunk, its sky-stale marks and its held block's words with its table word, all
/// applied in that frame behind the landings made before it; that step's submit plans ring 1's
/// rounds ahead of every other job's.
#[test]
fn a_dig_is_served_whole_in_the_edits_step() {
    let mut rig = Rig::new(Some(64 << 10));
    rig.until("every chunk holds a block", |r| {
        (0..CHUNKS[0]).all(|x| r.store.block(ChunkCoord([x, 0, 0])).is_some())
            && r.half.flights.is_empty()
    });
    // Two landings of 40 KiB wait under the 64 KiB cap.
    let landing = |frame| WriteList {
        frame,
        writes: vec![Write {
            offset: 1 << 30,
            data: vec![0; 40 << 10],
            kind: W_POOL,
            landing: None,
        }],
        bytes: 40 << 10,
        edit: false,
        whole: false,
    };
    rig.half.lists.waiting.extend([landing(901), landing(902)]);
    let before: BTreeMap<[i32; 3], Vec<u32>> = rig.store.words.clone();
    // A hole in chunk 0's slab top.
    rig.carve([20, 20, 4], [23, 23, 7]);
    let applied_at = rig.half.applied.len();
    let issued_at = rig.half.issued.len();
    rig.step();
    // A step applies once: every write after `applied_at` is this frame's.
    let applied: Vec<Applied> = rig.half.applied[applied_at..].to_vec();
    // The dug chunk's held block at its place and its table word.
    let (first, words) = rig
        .store
        .block(ChunkCoord(A))
        .expect("chunk 0 keeps a block");
    let table = rig.store.table_word(ChunkCoord(A)) * 4;
    assert!(
        applied
            .iter()
            .any(|a| a.kind == W_POOL && a.offset == first * 4 && a.bytes as u64 == words * 4),
        "the held block's words"
    );
    assert!(
        applied
            .iter()
            .any(|a| a.kind == W_TABLE && a.offset == table && a.bytes == 4),
        "its table word"
    );
    // Every ring chunk the marks changed: its block written in the same frame.
    for (c, w) in &rig.store.words {
        if before.get(c).is_some_and(|b| b != w) {
            let (f, _) = rig.store.block(ChunkCoord(*c)).expect("a block");
            assert!(
                applied
                    .iter()
                    .any(|a| a.kind == W_POOL && a.offset == f * 4),
                "chunk {c:?}'s marks"
            );
        }
    }
    // Lists apply in the order made (ADR-0083, Plan 0099 Phase 3c): the carried landings were
    // made before the edit, so both apply in its frame, ahead of its writes, whatever the cap.
    let carried: Vec<usize> = applied
        .iter()
        .enumerate()
        .filter(|(_, a)| a.offset == 1 << 30)
        .map(|(k, _)| k)
        .collect();
    assert_eq!(carried, [0, 1], "the carried landings first, both applied");
    assert!(
        rig.half
            .lists
            .waiting
            .iter()
            .all(|l| l.frame != 901 && l.frame != 902),
        "no carried landing waits behind the edit"
    );
    // The step's submit: ring 1's rounds first.
    let ring1: Vec<u32> = rig
        .queue
        .lp
        .open
        .iter()
        .filter(|j| rig.queue.dig_open.get(&j.coord.0).is_some_and(|d| d.near))
        .map(|j| j.slot as u32)
        .collect();
    assert!(!ring1.is_empty(), "ring 1 opened in the edit's step");
    let (_, slots) = rig
        .half
        .issued
        .get(issued_at)
        .expect("the edit's step issued a submit");
    let first_other = slots.iter().position(|s| !ring1.contains(s));
    let last_ring = slots.iter().rposition(|s| ring1.contains(s));
    assert!(last_ring.is_some(), "ring 1 in the submit");
    assert!(
        first_other.is_none_or(|o| last_ring.is_some_and(|r| r < o)),
        "ring 1's rounds ahead of every other job's: {slots:?}"
    );
}

/// The public reads between an edit and the next step answer as they did when the box went into
/// the books at the edit: a queue whose box waits in the mailbox against the same queue with the
/// box taken at once, over every chunk within two of the box. A faceless chunk the box touches
/// reads unsettled and not passed until the step, and the dig reads waiting.
#[test]
fn an_edit_reads_unsettled_before_the_next_step() {
    let ready = |r: &Rig| {
        (0..CHUNKS[0]).all(|x| r.store.block(ChunkCoord([x, 0, 0])).is_some())
            && r.half.flights.is_empty()
            && r.read().digs_settled()
    };
    let (mut waits, mut eager) = (Rig::new(None), Rig::new(None));
    waits.until("every chunk holds a block", ready);
    eager.until("every chunk holds a block", ready);
    // A chunk beside the slab, known faceless and blocked: the box reaches it within a voxel.
    let beside = [-1, 0, 0];
    for r in [&mut waits, &mut eager] {
        r.queue.faceless.insert(beside);
        r.queue.blocked.insert(
            beside,
            Blocked {
                at: 0,
                by: Blocker::Lights,
            },
        );
    }
    assert!(waits.read().settled(ChunkCoord(beside), false));
    let (lo, hi) = ([0, 20, 4], [3, 23, 7]);
    waits.carve(lo, hi);
    eager.carve(lo, hi);
    let arrivals = eager.inbox.take(1_000);
    eager.inbox.answered(1_000);
    eager.queue.take_message(
        1_000,
        eager.settings,
        arrivals,
        &eager.world.materials(),
        eager.queue.eye,
    );
    let (w, e) = (waits.read(), eager.read());
    assert_eq!(w.digs_settled(), e.digs_settled());
    assert_eq!(w.boxes_waiting(), e.boxes_waiting());
    assert_eq!(w.empty(), e.empty());
    assert!(!w.digs_settled() && w.boxes_waiting(), "the dig waits");
    for z in -2..=2 {
        for y in -2..=3 {
            for x in -2..=4 {
                let c = ChunkCoord([x, y, z]);
                for absent in [false, true] {
                    assert_eq!(
                        w.settled(c, absent),
                        e.settled(c, absent),
                        "settled {c:?} {absent}"
                    );
                }
                assert_eq!(w.passed(c), e.passed(c), "passed {c:?}");
                assert_eq!(w.tracks(c), e.tracks(c), "tracks {c:?}");
            }
        }
    }
    assert!(
        !w.settled(ChunkCoord(beside), false),
        "the box's faceless neighbour reads unsettled"
    );
    assert!(!w.passed(ChunkCoord(beside)));
    // The step takes the box: the books then stand as the eager queue's.
    waits.step();
    assert!(waits.inbox.take(u64::MAX).is_empty() && !waits.inbox.has_box());
    assert!(!waits.queue.faceless.contains(&beside) && !waits.queue.blocked.contains_key(&beside));
    eager.step();
    assert!(
        waits.queue.digs.keys().eq(eager.queue.digs.keys()),
        "the same dig bricks"
    );
}

/// Done when (1) of Plan 0099 Phase 2c. One open job that is not a dig's with 4 000 000 samples
/// left, 15 table slots free, a ring-2 dig job of 100 000 samples made in this step, a cap of
/// 250 000: the dig job opens into a free slot in the step and the submit plans its 100 000
/// first, then no more than 150 000 and one round of the other's. With no slot free the dig job
/// stays first of the pending ones and no job is withdrawn.
#[test]
fn a_dig_job_is_planned_ahead_of_an_open_job_that_is_not_a_digs() {
    use crate::bake::job_loop::JobCtx;
    const ROUND: u32 = 1000;
    const CAP: u64 = 250_000;
    const DIG: [i32; 3] = [0, 0, 0];
    const OTHER: [i32; 3] = [1, 0, 0];
    // `bricks` bricks of five directions, one face each: each face draws `brick_samples`.
    let job = |c: [i32; 3], bricks: u16| {
        let faces =
            ChunkFaces::from_bricks((0..bricks).map(|b| (b, (0..5u16).collect())), Vec::new());
        let samples = faces.faces() as u64 * 2000;
        Job {
            coord: ChunkCoord(c),
            faces,
            first_word: 0,
            kept_bricks: KeptBricks::default(),
            samples,
            brick_samples: None,
            tier: 0,
            class: JobClass::Other,
            in_view: true,
        }
    };
    let samples_of = |j: &OpenJob| j.states.iter().map(|s| u64::from(s.queued)).sum::<u64>();
    for free in [15usize, 0] {
        let mut rig = Rig::new(None);
        rig.queue.settings.round = ROUND;
        rig.queue.settings.brick_samples = 2000;
        let settings = rig.queue.settings.clone();
        let run = BakeRun {
            mirror: &rig.shadow,
            world: &rig.world,
            sky: 0,
        };
        let ctx = JobCtx {
            run: &run,
            settings: &settings,
            round: ROUND,
            rounds_cap: 0,
        };
        let other = job(OTHER, 400);
        assert_eq!(other.samples, 4_000_000);
        let id = rig.queue.lp.alloc_job_id();
        rig.queue.lp.open = vec![ctx.open(other, 0, id)];
        rig.queue.lp.free = (1..=free).rev().collect();
        rig.queue.lp.pending.clear();
        let dig = job(DIG, 10);
        assert_eq!(dig.samples, 100_000);
        rig.queue.dig_open.insert(
            DIG,
            DigChunk {
                slots: (0..10).collect(),
                ..DigChunk::default()
            },
        );
        rig.queue.open_pushed(&run, &mut rig.store, vec![dig], 0);
        assert_eq!(
            rig.queue.stats.dig_withdrawn, 0,
            "free {free}: no job withdrawn"
        );
        assert!(
            rig.queue.lp.open.iter().any(|j| j.coord.0 == OTHER),
            "free {free}: the other job stays open"
        );
        if free == 0 {
            assert_eq!(
                rig.queue.lp.pending.front().map(|j| j.coord.0),
                Some(DIG),
                "no slot free: the dig job is first of the pending ones"
            );
            assert_eq!(rig.queue.lp.open.len(), 1);
            continue;
        }
        assert!(
            rig.queue.lp.pending.is_empty(),
            "the dig job opened in its step"
        );
        assert_eq!(rig.queue.lp.free.len(), free - 1);
        let slot = |c: [i32; 3]| {
            rig.queue
                .lp
                .open
                .iter()
                .find(|j| j.coord.0 == c)
                .map(|j| j.slot as u32)
        };
        let (dig_slot, other_slot) = (slot(DIG).expect("dig open"), slot(OTHER).expect("open"));
        rig.queue.lp.dispatch(
            &run,
            &mut rig.half,
            &mut rig.store,
            &settings,
            CAP,
            &mut |_: &mut Store, _, _, _, _| {},
            &mut |_| {},
        );
        let drawn = |c: [i32; 3]| {
            rig.queue
                .lp
                .open
                .iter()
                .find(|j| j.coord.0 == c)
                .map_or(0, samples_of)
        };
        assert_eq!(drawn(DIG), 100_000, "the dig job's samples whole");
        let other_drawn = drawn(OTHER);
        assert!(
            other_drawn <= CAP - 100_000 + u64::from(ROUND),
            "the other job drew {other_drawn}"
        );
        let (_, slots) = rig.half.issued.last().expect("a submit");
        let last_dig = slots.iter().rposition(|s| *s == dig_slot);
        let first_other = slots.iter().position(|s| *s == other_slot);
        assert!(last_dig.is_some(), "the dig job in the submit");
        assert!(
            first_other.is_none_or(|o| last_dig.is_some_and(|d| d < o)),
            "the dig job's rounds ahead of the other's"
        );
    }
}

/// Done when (1) of Plan 0099 Phase 2d. A submit of one job's 200 000 samples and another's
/// 20 000, the first withdrawn before the read-back, read back in 4.0 ms: `samples` counts the
/// 20 000 kept and the drawn count is 220 000, which the estimate reads, so from 20 ns its mean
/// is `0.8 x 20 + 0.2 x 4.0 ms / 220 000` = 19.64 ns, where the kept samples would give 56.0.
/// With both withdrawn nothing is kept and the read-back is read all the same, to 19.64 again.
#[test]
fn a_withdrawn_round_counts_in_what_the_estimate_reads() {
    use crate::bake::job_loop::JobCtx;
    const GONE_AT: [i32; 3] = [0, 0, 0];
    const KEPT_AT: [i32; 3] = [1, 0, 0];
    // `bricks` bricks of five directions, one face each and one round a face.
    let job = |c: [i32; 3], bricks: u16| {
        let faces =
            ChunkFaces::from_bricks((0..bricks).map(|b| (b, (0..5u16).collect())), Vec::new());
        Job {
            coord: ChunkCoord(c),
            samples: faces.faces() as u64 * 2000,
            faces,
            first_word: 0,
            kept_bricks: KeptBricks::default(),
            brick_samples: None,
            tier: 0,
            class: JobClass::Other,
            in_view: true,
        }
    };
    let kept_mean = {
        let mut c = SampleCost::new(20.0);
        c.read(1, 20_000, 4.0);
        c.mean_ns
    };
    assert!((kept_mean - 56.0).abs() < 1e-9, "{kept_mean}");
    for both in [false, true] {
        let mut rig = Rig::new(None);
        rig.queue.settings.round = 2000;
        rig.queue.settings.brick_samples = 2000;
        rig.half.ms = Some(4.0);
        let settings = rig.queue.settings.clone();
        let run = BakeRun {
            mirror: &rig.shadow,
            world: &rig.world,
            sky: 0,
        };
        let ctx = JobCtx {
            run: &run,
            settings: &settings,
            round: 2000,
            rounds_cap: 0,
        };
        let (big, small) = (job(GONE_AT, 20), job(KEPT_AT, 2));
        assert_eq!((big.samples, small.samples), (200_000, 20_000));
        let (id0, id1) = (rig.queue.lp.alloc_job_id(), rig.queue.lp.alloc_job_id());
        rig.queue.lp.open = vec![ctx.open(big, 0, id0), ctx.open(small, 1, id1)];
        rig.queue.lp.free.clear();
        rig.queue.lp.pending.clear();
        let mut sink = |_: &mut Store, _, _, _, _| {};
        assert!(rig.queue.lp.dispatch(
            &run,
            &mut rig.half,
            &mut rig.store,
            &settings,
            1_000_000,
            &mut sink,
            &mut |_| {},
        ));
        assert_eq!(rig.queue.lp.last_samples, 220_000, "both jobs whole");
        let record = record_words(settings.cell);
        let gone = rig
            .queue
            .lp
            .withdraw(|c| c.0 == GONE_AT || (both && c.0 == KEPT_AT), record);
        assert_eq!(gone.len(), 1 + usize::from(both));
        let d = rig.queue.lp.collect(
            &run,
            &mut rig.half,
            &mut rig.store,
            &settings,
            &mut sink,
            &mut |_| {},
            0,
        );
        assert_eq!(d.gpu_ms, Some(4.0));
        let kept = if both { 0 } else { 20_000 };
        assert_eq!(d.samples, kept, "both {both}: the samples kept");
        assert_eq!(d.drawn, 220_000, "both {both}: the samples drawn");
        rig.queue.read_stats(&d, 1_000_000, 220_000, false);
        assert_eq!(rig.queue.stats.samples, kept);
        assert_eq!(rig.queue.stats.drawn, 220_000);
        let mean = rig.queue.cost.mean_ns;
        assert!(
            (mean - 19.636_363).abs() < 1e-3,
            "both {both}: the estimate's mean {mean}"
        );
    }
}

/// The column top the rule's rigs set: over every chunk's reach box, so the rule holds for
/// every chunk.
const BURIED: i32 = 4096;

mod links;
mod lister;
mod routing;
mod rule;
mod shader_fade;
mod shader_links;
mod start;
mod stretch;
mod thread;
mod whole;

/// `words` with the head's fade words 0 (ADR-0108): the stamp, the shape, the from place and
/// the chain's record are the landing's, not the record's, so two blocks of one bake compare
/// equal whatever landing wrote them.
pub(super) fn unfaded(words: &[u32]) -> Vec<u32> {
    let mut w = words.to_vec();
    if let Some(head) = w.get_mut(FADE_AT as usize..BLOCK_HEAD_WORDS as usize) {
        head.fill(0);
    }
    w
}

/// Plan 0220 Phase 1: demoting/evicting a sealed chunk from `World` before `Shadow` drops its
/// full mirror record, or evicting `store.blocks` outside the active ring and returning, keeps
/// `BakeQueue::pool` identical to a whole scan (`0` `self.pool != whole` drift).
#[test]
fn active_ring_sealed_prune_and_eviction_keep_pool_in_sync() {
    use crate::bake::faces::ChunkMasks;
    use crate::bake::seal::{SharedShells, Verdict};

    let mut rig = Rig::sized(None, 10, 10);
    rig.queue.override_active_bake_radius(Some(Some(3)));
    rig.samples = Some(100_000);

    // Seal chunk [2, 0, 0] via worker masks and bake [0, 0, 0] at eye [0, 0, 0].
    let classes = Arc::new(crate::bake::face_classes(&rig.world.materials()));
    let masks = ChunkMasks::of(&svet_world::layout::Chunk::uniform(1), &classes);
    let shells: SharedShells = Default::default();
    let prep = Arc::new(PreparedMasks {
        classes,
        dirs: masks.dirs_bound(),
        masks,
        ns: 0,
        seal_ns: 0,
        verdicts: vec![Verdict {
            c: [2, 0, 0],
            sealed: true,
            seq: 1,
        }],
        shells: Arc::clone(&shells),
    });
    rig.queue.take_message(
        0,
        rig.settings,
        vec![Arrival::Masks(vec![(ChunkCoord([2, 0, 0]), prep)])],
        &rig.world.materials(),
        [0, 0, 0],
    );
    for _ in 0..8 {
        rig.step();
    }
    assert!(rig.store.blocks.contains_key(&[0, 0, 0]));
    assert!(rig.queue.sealed.holds([2, 0, 0]));
    assert!(!rig.queue.pool.contains_key(&[2, 0, 0]));

    // Simulate `Streamer` demoting [2, 0, 0] out of `World::store()` before `mirror.sync`
    // drops it from `Shadow`, then step across a chunk boundary (`eye_changed = true`).
    assert!(rig.world.store().remove(ChunkCoord([2, 0, 0])).is_some());
    rig.view.eye = [96.0, 32.0, 32.0];
    rig.step();
    assert!(
        rig.queue.sealed.holds([2, 0, 0]),
        "sealed verdict stays kept while Shadow still mirrors [2, 0, 0] full"
    );

    // Also verify forced unseal of an in-ring chunk notifies `touched` so `sync_pool` stays whole.
    let eye = rig.queue.eye;
    let bake_r = rig.queue.active_radius;
    let touched = &mut rig.queue.touched;
    rig.queue.sealed.prune_capped(
        0,
        0,
        true,
        |_| false,
        |c| {
            if BakeQueue::in_ring_at(eye, bake_r, c) {
                touched.insert(c);
            }
        },
    );
    assert!(rig.queue.touched.contains(&[2, 0, 0]));
    rig.step();

    // Move camera outside `r_evict = 5` (`3 + 2`) in two `shift <= 6` hops so [0, 0, 0]'s block
    // evicts, then hop back (`shift <= 6` crescent touch) and verify [0, 0, 0] re-bakes cleanly.
    rig.view.eye = [288.0, 32.0, 32.0];
    rig.step();
    rig.view.eye = [480.0, 32.0, 32.0];
    rig.step();
    assert!(!rig.store.blocks.contains_key(&[0, 0, 0]));
    rig.view.eye = [224.0, 32.0, 32.0];
    rig.step();
    rig.view.eye = [32.0, 32.0, 32.0];
    for _ in 0..8 {
        rig.step();
    }
    assert!(rig.store.blocks.contains_key(&[0, 0, 0]));
}

/// Plan 0220 Phase 1: small-residency (`r_full = 2`, `lr = 2`) near-band chunks clamp to
/// `ReachMode::Partial`, `QueueRead::to_refine` reports `0` once Mid/Far chunks reach their band
/// count (`store.coarse > 0`), and `pool_border_blocked` / `drain_waiting == 0` hold when only
/// border-blocked chunks remain under `r_full = 0` (`focal_px: None`).
#[test]
fn small_residency_clamps_near_reach_clears_border_waiting_and_counts_to_refine() {
    // 1. Tiered camera view at `r_full = 2`, `lr = 2`: center [0,0,0] (`Band::Near`) and [2,0,0]
    //    (`Band::Far`) both settle; [2,0,0] stays `TABLE_COARSE` (`256 < 4096`) while `to_refine` is 0.
    let mut rig = Rig::sized(None, 3, 3);
    rig.view.streamed = true;
    rig.view.full_radius = Some(2);
    rig.queue.tiers = [4096, 1024, 256];
    rig.queue.coarse_samples = 256;
    rig.settings.far_normal = [4.0, 8.0];
    for _ in 0..16 {
        let mut msg = rig.message();
        msg.view.focal_px = Some(128.0);
        msg.view.samples = Some(500_000);
        rig.run(msg);
    }
    assert!(
        rig.store.blocks.contains_key(&[0, 0, 0]),
        "Band::Near center chunk bakes partial under r_full = 2"
    );
    assert!(rig.store.blocks.contains_key(&[2, 0, 0]));
    assert!(
        rig.store.is_coarse(ChunkCoord([2, 0, 0])),
        "Band::Far chunk keeps TABLE_COARSE flag at 256 samples"
    );
    assert_eq!(rig.read().to_refine(), 0);
    let books = super::books::Books::of(&mut rig.queue, &mut rig.store, rig.half.frame);
    let threaded_read = QueueRead {
        src: super::reads::Source::Books(&books),
        inbox: &rig.inbox,
    };
    assert_eq!(threaded_read.to_refine(), 0);

    // 2. Untiered `r_full = 0` (`focal_px: None`) keeps `ReachMode::Full` waiting, clears
    //    `drain_waiting` to 0 once border-blocked, and marks `pool_border_blocked`.
    let mut border = Rig::sized(None, 1, 1);
    border.view.streamed = true;
    border.view.full_radius = Some(0);
    border.step();
    assert!(!border.store.blocks.contains_key(&[0, 0, 0]));
    assert_eq!(border.queue.stats.drain_waiting, 0);
    assert!(border.read().pool_border_blocked());
}
