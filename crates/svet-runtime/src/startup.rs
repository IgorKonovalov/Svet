//! Start-up as stages of steps (ADR-0059): the stage order and weights a loading bar fills
//! ([`Stages`], [`Stage`], [`Progress`]), the near chunks a streamed start waits for
//! ([`near_chunks`]), the light pre-roll's limits ([`pre_roll_limits`]), the far ground a
//! streamed start with a far field waits for ([`far_ground`], ADR-0116), headless settle and
//! stall detection ([`Settle`], [`Watch`], [`FarRead`], [`settled_after`]) and the pipelines'
//! build on a worker thread ([`Build`]), which a game that builds them on its own thread skips.
//! The steps themselves are the game's: `GpuWorld::sync`, the streamer's poll,
//! `svet_render::bake::PreRoll::step`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use svet_render::GpuWorld;
use svet_render::bake::QueueStats;
use svet_render::loading::LoadProgress;
use svet_world::lod::ClipCoord;
use svet_world::stream::{StreamStats, StreamView};
use svet_world::{ChunkCoord, VoxelCoord};

/// The pre-roll's cap on its step time, in milliseconds.
pub const PRE_ROLL_CAP_MS: f64 = 120_000.0;

/// A streamed start waits for the chunks within this squared distance of the spawn chunk
/// (33 chunks).
pub const NEAR_D2: i32 = 4;

/// The coarse stage's count: thousandths of the larger of its chunks passed and its box spent.
pub const COARSE_UNITS: u64 = 1000;

/// Wall time a headless settle goes on with no progress counter moving before it fails: a bound
/// on a stage waiting for something that never arrives, not a reading of how long settling takes.
pub const SETTLE_STALL: Duration = Duration::from_secs(30);

/// Consecutive steps, with the streamer and near mirror idle, whose sync deferred far-field
/// uploads and uploaded none before [`Watch::far_stalled`] stops waiting for the far field.
pub const FAR_STALL_SYNCS: u32 = 64;

/// Consecutive idle queue steps (with full residency on each) required before [`settled_after`]
/// ends a headless settle.
pub const IDLE_STEPS: u32 = 3;

/// The far field after a settle step's sync, as [`Watch::far_stalled`] reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FarRead {
    /// Nothing queued or in flight on the streamer (near or clip) and no near chunk pending on
    /// the mirror.
    pub idle: bool,
    /// Clip chunks, remeshes and column tiles waiting on the mirror.
    pub pending: u64,
    /// Clip chunks uploaded since the mirror started.
    pub uploaded: u64,
    /// Syncs whose clip uploads stopped at a full record list or quad pool.
    pub deferred_syncs: u64,
}

impl FarRead {
    /// Builds a [`FarRead`] from the latest streamer and mirror counters; `None` when `mirror`
    /// has no active far field.
    pub fn from_mirror(st: &StreamStats, mirror: &GpuWorld) -> Option<Self> {
        let f = mirror.far_stats()?;
        Some(Self {
            idle: st.queued == 0
                && st.in_flight == 0
                && st.queued_clip == 0
                && st.clip_in_flight == 0
                && mirror.pending_chunks() == 0,
            pending: f.pending,
            uploaded: f.uploaded,
            deferred_syncs: f.deferred_syncs,
        })
    }
}

/// What a headless settle has seen move: the last progress mark and when it changed, and the
/// far field's last read with its run of stalled steps.
#[derive(Debug, Default)]
pub struct Watch {
    mark: Vec<u64>,
    moved_at: Option<Instant>,
    far: Option<FarRead>,
    far_run: u32,
}

impl Watch {
    /// Whether nothing has moved for [`SETTLE_STALL`] at `now`, given the step's `mark`: any
    /// change from the previous step's mark is progress and resets the stall clock.
    pub fn stuck(&mut self, mark: &[u64], now: Instant) -> bool {
        if self.moved_at.is_none() || self.mark != mark {
            self.mark.clear();
            self.mark.extend_from_slice(mark);
            self.moved_at = Some(now);
            return false;
        }
        self.moved_at
            .is_some_and(|at| now.saturating_duration_since(at) >= SETTLE_STALL)
    }

    /// Whether the far field has stalled after the step reading `r`: the streamer and near
    /// mirror idle, chunks pending, the sync deferred (its count up since the last step) and
    /// nothing uploaded, on [`FAR_STALL_SYNCS`] steps in a row.
    pub fn far_stalled(&mut self, r: FarRead) -> bool {
        let stalled = self.far.is_some_and(|last| {
            r.idle
                && r.pending > 0
                && r.deferred_syncs > last.deferred_syncs
                && r.uploaded == last.uploaded
        });
        self.far = Some(r);
        self.far_run = if stalled { self.far_run + 1 } else { 0 };
        self.far_run >= FAR_STALL_SYNCS
    }
}

/// Whether a headless settle ends after a queue step: `idle` on [`IDLE_STEPS`] steps in a row,
/// counted in `run`.
pub fn settled_after(run: &mut u32, idle: bool) -> bool {
    *run = if idle { *run + 1 } else { 0 };
    *run >= IDLE_STEPS
}

/// Builds the progress counter vector [`Watch::stuck`] compares across settle steps: streamer
/// generation/residency/queue counters, mirror near/far counters and bake-queue progress.
pub fn settle_progress_mark(
    stream: Option<&StreamStats>,
    mirror: Option<&GpuWorld>,
    queue: Option<&QueueStats>,
) -> Vec<u64> {
    let mut m = Vec::with_capacity(24);
    if let Some(st) = stream {
        m.extend([
            st.generated_chunks,
            st.restored_chunks,
            st.generated_clip,
            st.resident_full as u64,
            st.resident_lod as u64,
            st.queued as u64,
            st.in_flight as u64,
            st.queued_clip as u64,
            st.clip_in_flight as u64,
        ]);
        m.extend(st.resident_clip.iter().map(|&n| n as u64));
    }
    if let Some(mirror) = mirror {
        m.push(mirror.pending_chunks() as u64);
        if let Some(f) = mirror.far_stats() {
            m.extend([f.pending, f.uploaded, f.meshed, f.columns_written]);
        }
    }
    if let Some(q) = queue {
        m.extend([
            q.baked,
            q.total_samples,
            q.jobs,
            q.coarse,
            q.provisional,
            q.depth,
        ]);
    }
    m
}

/// Headless settle state carried between steps (ADR-0107): tracks step counts, consecutive
/// idle queue steps, stall detection and far-field pool-full fallback without owning the loop.
#[derive(Debug, Default)]
pub struct Settle {
    /// Steps while residency was not yet full.
    pub residency_steps: u64,
    /// Steps of the live bake queue after residency filled.
    pub queue_steps: u64,
    /// Consecutive queue steps read idle with full residency.
    pub idle_run: u32,
    /// When the settle began, recorded by the caller on the first step.
    pub began: Option<Instant>,
    /// General progress and far-field stall detector.
    pub watch: Watch,
    /// Pending far chunks when the far field stalled; residency stops waiting on it once set.
    pub far_stalled: Option<u64>,
}

impl Settle {
    /// Total settle steps taken (`residency_steps + queue_steps`).
    pub fn steps(&self) -> u64 {
        self.residency_steps + self.queue_steps
    }

    /// Whether a streamed world's residency is full now; waits on the far field too when
    /// `far_wait` is true and [`Self::far_stalled`] is `None`.
    pub fn resident_now(
        &self,
        stream_stats: Option<StreamStats>,
        mirror: &GpuWorld,
        far_wait: bool,
    ) -> bool {
        let far_idle = |st: &StreamStats| {
            !far_wait
                || self.far_stalled.is_some()
                || (st.queued_clip == 0 && st.clip_in_flight == 0 && mirror.far_pending() == 0)
        };
        stream_stats.is_some_and(|st| st.in_flight == 0 && st.queued == 0 && far_idle(&st))
            && mirror.pending_chunks() == 0
    }

    /// Notes one far-field reading; returns `Some(pending)` once when the far field first
    /// stalls on [`FAR_STALL_SYNCS`] consecutive deferred empty syncs.
    pub fn check_far_stall(&mut self, read: Option<FarRead>) -> Option<u64> {
        if self.far_stalled.is_some() {
            return None;
        }
        let r = read?;
        if self.watch.far_stalled(r) {
            self.far_stalled = Some(r.pending);
            Some(r.pending)
        } else {
            None
        }
    }

    /// Records one residency-waiting step and clears `idle_run`.
    pub fn note_residency_step(&mut self) {
        self.residency_steps += 1;
        self.idle_run = 0;
    }

    /// Records one bake-queue step and returns `true` when `idle` has held for [`IDLE_STEPS`]
    /// consecutive steps.
    pub fn note_queue_step(&mut self, idle: bool) -> bool {
        self.queue_steps += 1;
        settled_after(&mut self.idle_run, idle)
    }
}

/// The pre-roll's coarse box and cap in milliseconds of work: `stepped`, no box and no cap (the
/// pre-roll ends by its chunks alone); `coarse` off, a box of 0 ms (it ends at the step after
/// the near chunks'); else [`crate::light::COARSE_PRE_ROLL_MS`] and [`PRE_ROLL_CAP_MS`].
pub fn pre_roll_limits(stepped: bool, coarse: bool) -> (f64, f64) {
    let (box_ms, cap_ms) = if stepped {
        (f64::INFINITY, f64::INFINITY)
    } else {
        (crate::light::COARSE_PRE_ROLL_MS, PRE_ROLL_CAP_MS)
    };
    if coarse {
        (box_ms, cap_ms)
    } else {
        (0.0, cap_ms)
    }
}

/// The chunks within squared distance [`NEAR_D2`] of `spawn`, x outermost: the near residency a
/// streamed start waits for before its pre-roll.
pub fn near_chunks(spawn: ChunkCoord) -> Vec<ChunkCoord> {
    let r = (0..).find(|r| r * r > NEAR_D2).unwrap_or(1);
    let mut v = Vec::new();
    for x in -r..=r {
        for y in -r..=r {
            for z in -r..=r {
                if x * x + y * y + z * z <= NEAR_D2 {
                    v.push(ChunkCoord([spawn.0[0] + x, spawn.0[1] + y, spawn.0[2] + z]));
                }
            }
        }
    }
    v
}

/// The clip chunks of `level` a streamer keeps within `r_clip` of the focus voxel `focus`
/// that `view`'s exact frustum holds ([`StreamView::frustum_holds_clip`], falling back to
/// [`StreamView::holds_clip`] when no frustum planes are set; ADR-0150), x outermost: with
/// `level` the coarsest one streamed, the far ground a streamed start waits for after its
/// pre-roll ([`Stage::Far`]), generated and mirrored, so the first frame has ground wherever
/// the full tier has not landed.
pub fn far_ground(level: u8, r_clip: i32, focus: VoxelCoord, view: &StreamView) -> Vec<ClipCoord> {
    let chunk = focus.chunk();
    let f = chunk.0.map(|c| c >> level);
    let mut v = Vec::new();
    for x in -r_clip..=r_clip {
        for y in -r_clip..=r_clip {
            for z in -r_clip..=r_clip {
                let at = ClipCoord::new(level, [f[0] + x, f[1] + y, f[2] + z]);
                if x * x + y * y + z * z <= r_clip * r_clip && view.frustum_holds_clip(chunk, at) {
                    v.push(at);
                }
            }
        }
    }
    v
}

/// A start-up stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The frame's pipelines and the entity set.
    Pipelines,
    /// The light pass arms, when the settings at start pick one.
    Arms,
    /// A bounded level's first upload.
    Upload,
    /// A streamed world's near residency ([`near_chunks`]).
    Residency,
    /// The pre-roll's near chunks.
    Near,
    /// The pre-roll's coarse pass.
    Coarse,
    /// A streamed world's far ground ([`far_ground`]).
    Far,
}

impl Stage {
    /// Every stage, in order.
    pub const ALL: [Stage; 7] = [
        Stage::Pipelines,
        Stage::Arms,
        Stage::Upload,
        Stage::Residency,
        Stage::Near,
        Stage::Coarse,
        Stage::Far,
    ];

    /// The stage's name, as a loading frame shows it.
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Pipelines => "building the pipelines",
            Stage::Arms => "building the light pass arms",
            Stage::Upload => "uploading the level",
            Stage::Residency => "streaming the near chunks",
            Stage::Near => "lighting the near chunks",
            Stage::Coarse => "lighting the coarse pass",
            Stage::Far => "streaming the far ground",
        }
    }

    /// The stage's weight: its share of the loading time on the RTX 3080 Laptop, headless at
    /// 1280 x 720. The streamed cave's and the castle's near residency about 5 % and the
    /// showcase's upload 2 %, the near chunks' light 23 to 30 % (63 % on the showcase), the
    /// coarse pass 66 to 72 % (boxed at 5 s; 28 % on the showcase). Ahead of them the
    /// pipelines: the frame's creation and the entity set, about 6 s each when the driver
    /// compiles them, 0.2 to 0.3 s from a warm shader cache; the weight is the compiled
    /// case's, against the other stages' sum of about 1. The light pass arms: 18.2 s read cold
    /// against the pipelines' about 12 s. The far ground: a guess, the near residency's share.
    pub const fn weight(self) -> f32 {
        match self {
            Stage::Pipelines => 1.6,
            Stage::Arms => 2.4,
            Stage::Upload => 0.03,
            Stage::Residency => 0.05,
            Stage::Near => 0.30,
            Stage::Coarse => 0.63,
            Stage::Far => 0.05,
        }
    }

    /// The stage named `name`, `None` for another name.
    pub fn named(name: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Where start-up stands: the current stage (`None` once every stage has ended) and the bar's
/// fraction, 0 to 1, never below one it reported before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// The stage being stepped; `None` once loading has ended.
    pub stage: Option<Stage>,
    /// The loading bar's fraction.
    pub fraction: f32,
}

/// The stages a start loads through and how far it is: the pipelines, the arms when the
/// settings at start pick one, the level's upload or the streamed near residency, the
/// pre-roll's near chunks and coarse pass, and the far ground when the streamed world draws a far
/// field. A stage fills its weight by its count; a stage that ends fills all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stages {
    progress: LoadProgress,
}

impl Stages {
    /// The stages of a `streamed` start (else a bounded level's), with the arms' build
    /// (`arms`) and, streamed, the far ground (`far`), at the start of the first.
    pub fn new(streamed: bool, arms: bool, far: bool) -> Self {
        let named: Vec<(&'static str, f32)> = Self::list(streamed, arms, far)
            .into_iter()
            .map(|s| (s.name(), s.weight()))
            .collect();
        Self {
            progress: LoadProgress::new(&named),
        }
    }

    /// The stages [`Stages::new`] loads through, in order.
    pub fn list(streamed: bool, arms: bool, far: bool) -> Vec<Stage> {
        let mut v = vec![Stage::Pipelines];
        if arms {
            v.push(Stage::Arms);
        }
        v.push(if streamed {
            Stage::Residency
        } else {
            Stage::Upload
        });
        v.extend([Stage::Near, Stage::Coarse]);
        if streamed && far {
            v.push(Stage::Far);
        }
        v
    }

    /// The current stage's count: `done` of `of` (`None` unknown).
    pub fn set(&mut self, done: u64, of: Option<u64>) {
        self.progress.set(done, of);
    }

    /// The coarse pass's count: the larger of its chunks `passed` of `of` and `box_spent` (the
    /// share of its box spent, 0 to 1), in [`COARSE_UNITS`].
    pub fn set_coarse(&mut self, passed: usize, of: usize, box_spent: f64) {
        let by_count = (passed as u64 * COARSE_UNITS) / (of.max(1) as u64);
        let by_box = (box_spent * COARSE_UNITS as f64) as u64;
        self.progress
            .set(by_count.max(by_box).min(COARSE_UNITS), Some(COARSE_UNITS));
    }

    /// Ends the current stage and starts the next.
    pub fn next(&mut self) {
        self.progress.next();
    }

    /// Moves to `stage` if it lies ahead, ending every stage before it; one behind or not in
    /// the list is ignored.
    pub fn enter(&mut self, stage: Stage) {
        self.progress.enter(stage.name());
    }

    /// Ends every stage.
    pub fn finish(&mut self) {
        self.progress.finish();
    }

    /// Where start-up stands.
    pub fn progress(&self) -> Progress {
        Progress {
            stage: if self.progress.finished() {
                None
            } else {
                self.progress.stage().and_then(|s| Stage::named(s.name))
            },
            fraction: self.progress.fraction(),
        }
    }
}

/// A build on a worker thread: start-up's pipelines, which take seconds when the driver
/// compiles them, built off the loop that draws the loading frames. The closure counts its
/// units done into the counter it is handed; [`Build::units`] reads it.
pub struct Build<T> {
    worker: Option<JoinHandle<T>>,
    built: Arc<AtomicU64>,
}

impl<T: Send + 'static> Build<T> {
    /// Starts `build` on a worker thread named `name`.
    ///
    /// # Errors
    /// The thread's spawn error.
    pub fn spawn(
        name: &str,
        build: impl FnOnce(&AtomicU64) -> T + Send + 'static,
    ) -> std::io::Result<Self> {
        let built = Arc::new(AtomicU64::new(0));
        let done = built.clone();
        let worker = svet_render::threads::spawn_named(name, move || build(&done))?;
        Ok(Self {
            worker: Some(worker),
            built,
        })
    }

    /// Whether the worker has ended (its result waits in [`Build::join`]).
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// The units the build has counted so far.
    pub fn units(&self) -> u64 {
        self.built.load(Ordering::Relaxed)
    }

    /// The worker's result, blocking until it ends; `None` once taken. A panic on the worker
    /// resumes here.
    pub fn join(&mut self) -> Option<T> {
        let worker = self.worker.take()?;
        Some(
            worker
                .join()
                .unwrap_or_else(|e| std::panic::resume_unwind(e)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts `stages` stands at `stage` with the bar at `fraction` (to 1e-6).
    #[track_caller]
    fn at(stages: &Stages, stage: Option<Stage>, fraction: f32) {
        let p = stages.progress();
        assert_eq!(p.stage, stage);
        assert!(
            (p.fraction - fraction).abs() < 1e-6,
            "{} against {fraction}",
            p.fraction
        );
    }

    /// A bounded level (weights 1.6, 0.03, 0.30, 0.63; 2.56 in all) stepped as the fly-through
    /// steps it: the pipelines' build counted in units, the upload in chunks, the pre-roll's near
    /// chunks, its coarse pass by the larger of its chunks and its box, then the end.
    #[test]
    fn a_level_steps_through_its_stages() {
        assert_eq!(
            Stages::list(false, false, false),
            [Stage::Pipelines, Stage::Upload, Stage::Near, Stage::Coarse]
        );
        let mut s = Stages::new(false, false, false);
        at(&s, Some(Stage::Pipelines), 0.0);
        s.set(10, Some(21));
        at(&s, Some(Stage::Pipelines), 10.0 / 21.0 * 1.6 / 2.56);
        s.next();
        at(&s, Some(Stage::Upload), 1.6 / 2.56);
        s.set(500, Some(1000));
        at(&s, Some(Stage::Upload), 1.615 / 2.56);
        s.enter(Stage::Near);
        s.set(0, Some(27));
        at(&s, Some(Stage::Near), 1.63 / 2.56);
        s.set(27, Some(27));
        at(&s, Some(Stage::Near), 1.93 / 2.56);
        s.enter(Stage::Coarse);
        // 100 of 400 chunks is 250 units, half the box 500: the box's count.
        s.set_coarse(100, 400, 0.5);
        at(&s, Some(Stage::Coarse), 2.245 / 2.56);
        // A smaller count holds the bar.
        s.set_coarse(0, 400, 0.0);
        at(&s, Some(Stage::Coarse), 2.245 / 2.56);
        s.enter(Stage::Coarse);
        s.next();
        at(&s, None, 1.0);
    }

    /// A streamed start with an arm picked at start (weights 1.6, 2.4, 0.05, 0.30, 0.63; 4.98 in
    /// all): the build's units into the arms, the near residency of the 33 chunks within squared
    /// distance 4, the pre-roll, then the end.
    #[test]
    fn a_streamed_start_steps_through_its_stages() {
        assert_eq!(
            Stages::list(true, true, false),
            [
                Stage::Pipelines,
                Stage::Arms,
                Stage::Residency,
                Stage::Near,
                Stage::Coarse,
            ]
        );
        assert_eq!(
            Stages::list(true, false, false),
            [
                Stage::Pipelines,
                Stage::Residency,
                Stage::Near,
                Stage::Coarse
            ]
        );
        let mut s = Stages::new(true, true, false);
        s.set(21, Some(21));
        at(&s, Some(Stage::Pipelines), 1.6 / 4.98);
        s.enter(Stage::Arms);
        s.set(15, Some(30));
        at(&s, Some(Stage::Arms), 2.8 / 4.98);
        s.enter(Stage::Arms);
        s.next();
        at(&s, Some(Stage::Residency), 4.0 / 4.98);
        let near = near_chunks(ChunkCoord([3, -2, 5]));
        assert_eq!(near.len(), 33);
        assert_eq!(near[0], ChunkCoord([1, -2, 5]));
        s.set(near.len() as u64, Some(near.len() as u64));
        at(&s, Some(Stage::Residency), 4.05 / 4.98);
        s.enter(Stage::Near);
        s.set(27, Some(27));
        at(&s, Some(Stage::Near), 4.35 / 4.98);
        s.enter(Stage::Coarse);
        s.set_coarse(400, 400, 0.1);
        at(&s, Some(Stage::Coarse), 1.0);
        s.finish();
        at(&s, None, 1.0);
    }

    /// A streamed start that draws a far field waits for the far ground after the pre-roll
    /// (ADR-0116); a bounded level has no such stage. Its count fills its weight (0.05 of 2.63
    /// with the pipelines, the near residency, the near chunks and the coarse pass).
    #[test]
    fn a_far_start_waits_for_the_far_ground_after_the_pre_roll() {
        assert_eq!(
            Stages::list(true, false, true),
            [
                Stage::Pipelines,
                Stage::Residency,
                Stage::Near,
                Stage::Coarse,
                Stage::Far,
            ]
        );
        assert_eq!(
            Stages::list(false, false, true),
            Stages::list(false, false, false)
        );
        assert_eq!(Stage::named("streaming the far ground"), Some(Stage::Far));
        let mut s = Stages::new(true, false, true);
        s.enter(Stage::Coarse);
        s.next();
        at(&s, Some(Stage::Far), 2.58 / 2.63);
        s.set(50, Some(200));
        at(&s, Some(Stage::Far), 2.5925 / 2.63);
        s.next();
        at(&s, None, 1.0);
    }

    /// The far ground is the streamer's ball of the level around the focus's clip chunk,
    /// held to the view: every chunk of the ball (123 at radius 3) under a view of 180
    /// degrees, and under a cone of 30 degrees along +x exactly the ball's chunks the view
    /// holds, the chunk 3 ahead among them and the one 3 behind not.
    #[test]
    fn the_far_ground_is_the_levels_ball_in_view() {
        let focus = VoxelCoord([700, -300, 90]);
        let (level, r) = (2, 3);
        let f = focus.chunk().0.map(|c| c >> level);
        let whole = far_ground(level, r, focus, &StreamView::new([16384, 0, 0], -16384));
        assert_eq!(whole.len(), 123);
        assert_eq!(whole[0], ClipCoord::new(level, [f[0] - 3, f[1], f[2]]));
        let view = StreamView::new([16384, 0, 0], 14189);
        let seen = far_ground(level, r, focus, &view);
        let want: Vec<ClipCoord> = whole
            .iter()
            .copied()
            .filter(|&at| view.holds_clip(focus.chunk(), at))
            .collect();
        assert_eq!(seen, want);
        assert!(seen.len() < whole.len() / 2, "{} of 123", seen.len());
        assert!(seen.contains(&ClipCoord::new(level, [f[0] + 3, f[1], f[2]])));
        assert!(!seen.contains(&ClipCoord::new(level, [f[0] - 3, f[1], f[2]])));

        // When frustum planes are attached, `far_ground` filters by `frustum_holds_clip`
        // rather than the widened turn-margin cone (`holds_clip`) (ADR-0150).
        let q = |v: f64| (v * 16384.0).round() as i32;
        let a = 20.0_f64.to_radians();
        let (s, c) = (q(a.sin()), q(a.cos()));
        let frustum = view.with_frustum([[s, c, 0], [s, -c, 0], [s, 0, c], [s, 0, -c]]);
        let tight = far_ground(level, r, focus, &frustum);
        let want_tight: Vec<ClipCoord> = whole
            .iter()
            .copied()
            .filter(|&at| frustum.frustum_holds_clip(focus.chunk(), at))
            .collect();
        assert_eq!(tight, want_tight);
        assert!(
            tight.len() < seen.len(),
            "frustum {} < cone {}",
            tight.len(),
            seen.len()
        );
    }

    /// The pre-roll's limits: stepped, unbounded; with the coarse pass, the 5 s box and the
    /// 120 s cap; without it, no box.
    #[test]
    fn the_pre_roll_limits_follow_the_mode() {
        assert_eq!(pre_roll_limits(true, true), (f64::INFINITY, f64::INFINITY));
        assert_eq!(pre_roll_limits(true, false), (0.0, f64::INFINITY));
        assert_eq!(pre_roll_limits(false, true), (5000.0, 120_000.0));
        assert_eq!(pre_roll_limits(false, false), (0.0, 120_000.0));
    }

    /// The build's units and result come back from its worker.
    #[test]
    fn a_build_counts_its_units_and_hands_back_its_result() {
        let mut b = Build::spawn("test build", |done| {
            done.store(7, Ordering::Relaxed);
            41 + 1
        })
        .expect("the thread starts");
        assert_eq!(b.join(), Some(42));
        assert!(b.finished());
        assert_eq!(b.units(), 7);
        assert_eq!(b.join(), None);
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "unit tests build synthetic Instant offsets for Watch::stuck"
    )]
    fn test_now() -> Instant {
        Instant::now()
    }

    const STEP: Duration = Duration::from_micros(1800);

    /// `settled_after` ends on the third idle step in a row; any busy step restarts the count.
    #[test]
    fn settled_after_requires_consecutive_idle_steps() {
        assert_eq!(IDLE_STEPS, 3);
        let mut run = 0;
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, false));
        assert_eq!(run, 0);
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, true));
        assert!(settled_after(&mut run, true));
    }

    /// Moving progress counters keep `Watch::stuck` false past 50,000 steps; stasis for
    /// `SETTLE_STALL` flips it true, and a move resets the timer.
    #[test]
    fn watch_stuck_tracks_progress_and_stall_duration() {
        assert_eq!(SETTLE_STALL, Duration::from_secs(30));
        let t0 = test_now();
        let mut w = Watch::default();
        for i in 0..60_000_u64 {
            assert!(!w.stuck(&[i / 3, 17_077, 0], t0 + STEP * i as u32));
        }

        let mut w = Watch::default();
        let mark = [5, 17_077, 40_700];
        assert!(!w.stuck(&mark, t0));
        assert!(!w.stuck(&mark, t0 + SETTLE_STALL - STEP));
        assert!(!w.stuck(&[6, 17_077, 40_700], t0 + SETTLE_STALL));
        assert!(!w.stuck(&[6, 17_077, 40_700], t0 + 2 * SETTLE_STALL - STEP));
        assert!(w.stuck(&[6, 17_077, 40_700], t0 + 2 * SETTLE_STALL));
    }

    /// `Watch::far_stalled` fires on the `FAR_STALL_SYNCS`th consecutive deferred empty sync
    /// while idle; any busy streamer or landed upload resets the run.
    #[test]
    fn watch_far_stalled_detects_full_pool_and_resets_on_progress() {
        assert_eq!(FAR_STALL_SYNCS, 64);
        let mut w = Watch::default();
        let read = |k: u64| FarRead {
            idle: true,
            pending: 5406,
            uploaded: 131_000,
            deferred_syncs: 2241 + k,
        };
        assert!(!w.far_stalled(read(0)));
        for k in 1..u64::from(FAR_STALL_SYNCS) {
            assert!(!w.far_stalled(read(k)), "step {k}");
        }
        assert!(w.far_stalled(read(u64::from(FAR_STALL_SYNCS))));

        let mut w = Watch::default();
        let mut r = FarRead {
            idle: true,
            pending: 900,
            uploaded: 100,
            deferred_syncs: 0,
        };
        assert!(!w.far_stalled(r));
        for k in 1..=10 * u64::from(FAR_STALL_SYNCS) {
            r.deferred_syncs += 1;
            match k % 10 {
                0 => r.idle = false,
                5 => r.uploaded += 1,
                _ => r.idle = true,
            }
            assert!(!w.far_stalled(r), "step {k}");
        }
    }
}
