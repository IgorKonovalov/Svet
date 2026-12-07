//! Start-up as stages of steps (ADR-0059): the stage order and weights a loading bar fills
//! ([`Stages`], [`Stage`], [`Progress`]), the near chunks a streamed start waits for
//! ([`near_chunks`]), the light pre-roll's limits ([`pre_roll_limits`]) and the pipelines' build
//! on a worker thread ([`Build`]), which a game that builds them on its own thread skips. The
//! steps themselves are the game's: `GpuWorld::sync`, the streamer's poll,
//! `svet_render::bake::PreRoll::step`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

use svet_render::loading::LoadProgress;
use svet_world::ChunkCoord;

/// The pre-roll's cap on its step time, in milliseconds.
pub const PRE_ROLL_CAP_MS: f64 = 120_000.0;

/// A streamed start waits for the chunks within this squared distance of the spawn chunk
/// (33 chunks).
pub const NEAR_D2: i32 = 4;

/// The coarse stage's count: thousandths of the larger of its chunks passed and its box spent.
pub const COARSE_UNITS: u64 = 1000;

/// The pre-roll's coarse box and cap in milliseconds of work: `stepped`, no box and no cap (the
/// pre-roll ends by its chunks alone); `coarse` off, a box of 0 ms (it ends at the step after
/// the near chunks'); else [`crate::light::COARSE_PRE_ROLL_MS`] and [`PRE_ROLL_CAP_MS`].
pub fn pre_roll_limits(stepped: bool, coarse: bool) -> (f64, f64) {
    let (box_ms, cap_ms) = if stepped {
        (f64::INFINITY, f64::INFINITY)
    } else {
        (crate::light::COARSE_PRE_ROLL_MS, PRE_ROLL_CAP_MS)
    };
    (if coarse { box_ms } else { 0.0 }, cap_ms)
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

/// The far stage's weight: its step time on the ruins' canyon at High on the RTX 3080 Laptop,
/// 3.8 s (the meshing 2.7 s, the placement 1.1 s), against the near residency's and the
/// pre-roll's 0.7 s together there.
pub const FAR_WEIGHT: f32 = 1.0;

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
    /// The far field's clip chunks generated and meshed, when the start places one.
    Far,
    /// The pre-roll's near chunks.
    Near,
    /// The pre-roll's coarse pass.
    Coarse,
    /// The field's initial fill.
    Field,
}

impl Stage {
    /// Every stage, in order.
    pub const ALL: [Stage; 8] = [
        Stage::Pipelines,
        Stage::Arms,
        Stage::Upload,
        Stage::Residency,
        Stage::Far,
        Stage::Near,
        Stage::Coarse,
        Stage::Field,
    ];

    /// The stage's name, as a loading frame shows it.
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Pipelines => "building the pipelines",
            Stage::Arms => "building the light pass arms",
            Stage::Upload => "uploading the level",
            Stage::Residency => "streaming the near chunks",
            Stage::Far => "placing the far field",
            Stage::Near => "lighting the near chunks",
            Stage::Coarse => "lighting the coarse pass",
            Stage::Field => "filling the field",
        }
    }

    /// The stage's weight: its share of the loading time on the RTX 3080 Laptop, headless at
    /// 1280 x 720. The streamed cave's and the castle's near residency about 5 % and the
    /// showcase's upload 2 %, the near chunks' light 23 to 30 % (63 % on the showcase), the
    /// coarse pass 66 to 72 % (boxed at 5 s; 28 % on the showcase), the field's fill under 1 %
    /// in the default look. Ahead of them the pipelines: the frame's creation and the entity
    /// set, about 6 s each when the driver compiles them, 0.2 to 0.3 s from a warm shader
    /// cache; the weight is the compiled case's, against the other stages' sum of about 1. The
    /// light pass arms: 18.2 s read cold against the pipelines' about 12 s.
    pub const fn weight(self) -> f32 {
        match self {
            Stage::Pipelines => 1.6,
            Stage::Arms => 2.4,
            Stage::Upload => 0.03,
            Stage::Residency => 0.05,
            Stage::Far => FAR_WEIGHT,
            Stage::Near => 0.30,
            Stage::Coarse => 0.63,
            Stage::Field => 0.02,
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
/// settings at start pick one, the level's upload or the streamed near residency, the far
/// field's clip chunks when the start places one, the pre-roll's near chunks and coarse pass,
/// and the field's fill when the start is in the field. A stage fills its weight by its count;
/// a stage that ends fills all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stages {
    progress: LoadProgress,
}

impl Stages {
    /// The stages of a `streamed` start (else a bounded level's), with the field's fill
    /// (`field`), the arms' build (`arms`) and the far field's placement (`far`), at the start
    /// of the first.
    pub fn new(streamed: bool, field: bool, arms: bool, far: bool) -> Self {
        let named: Vec<(&'static str, f32)> = Self::list(streamed, field, arms, far)
            .into_iter()
            .map(|s| (s.name(), s.weight()))
            .collect();
        Self {
            progress: LoadProgress::new(&named),
        }
    }

    /// The stages [`Stages::new`] loads through, in order.
    pub fn list(streamed: bool, field: bool, arms: bool, far: bool) -> Vec<Stage> {
        let start = [Stage::Upload, Stage::Residency][usize::from(streamed)];
        let mut v = vec![Stage::Pipelines];
        v.extend(arms.then_some(Stage::Arms));
        v.push(start);
        v.extend(far.then_some(Stage::Far));
        v.extend([Stage::Near, Stage::Coarse]);
        v.extend(field.then_some(Stage::Field));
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

    /// The bar's stages and counts, as the loading frame draws them.
    pub fn load_progress(&self) -> &LoadProgress {
        &self.progress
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
            Stages::list(false, false, false, false),
            [Stage::Pipelines, Stage::Upload, Stage::Near, Stage::Coarse]
        );
        let mut s = Stages::new(false, false, false, false);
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

    /// A streamed start in the field with an arm picked at start (weights 1.6, 2.4, 0.05, 0.30,
    /// 0.63, 0.02; 5.0 in all): the build's units into the arms, the near residency of the 33
    /// chunks within squared distance 4, the pre-roll, the field's fill, then the end.
    #[test]
    fn a_streamed_start_steps_through_its_stages() {
        assert_eq!(
            Stages::list(true, true, true, false),
            [
                Stage::Pipelines,
                Stage::Arms,
                Stage::Residency,
                Stage::Near,
                Stage::Coarse,
                Stage::Field
            ]
        );
        assert_eq!(
            Stages::list(true, false, false, false),
            [
                Stage::Pipelines,
                Stage::Residency,
                Stage::Near,
                Stage::Coarse
            ]
        );
        let mut s = Stages::new(true, true, true, false);
        s.set(21, Some(21));
        at(&s, Some(Stage::Pipelines), 1.6 / 5.0);
        s.enter(Stage::Arms);
        s.set(15, Some(30));
        at(&s, Some(Stage::Arms), 2.8 / 5.0);
        s.enter(Stage::Arms);
        s.next();
        at(&s, Some(Stage::Residency), 4.0 / 5.0);
        let near = near_chunks(ChunkCoord([3, -2, 5]));
        assert_eq!(near.len(), 33);
        assert_eq!(near[0], ChunkCoord([1, -2, 5]));
        s.set(near.len() as u64, Some(near.len() as u64));
        at(&s, Some(Stage::Residency), 4.05 / 5.0);
        s.enter(Stage::Near);
        s.set(27, Some(27));
        at(&s, Some(Stage::Near), 4.35 / 5.0);
        s.enter(Stage::Coarse);
        s.set_coarse(400, 400, 0.1);
        at(&s, Some(Stage::Coarse), 4.98 / 5.0);
        s.enter(Stage::Coarse);
        s.next();
        at(&s, Some(Stage::Field), 4.98 / 5.0);
        s.finish();
        at(&s, None, 1.0);
    }

    /// A streamed start that places the far field (weights 1.6, 0.05, FAR_WEIGHT, 0.30, 0.63)
    /// lists the far stage between the near residency and the pre-roll, and its bar stays under
    /// 1 until the stage's last unit is set and the stages after it end; without the far field
    /// the list holds no far stage.
    #[test]
    fn the_far_stage_is_listed_and_counted() {
        assert_eq!(
            Stages::list(true, false, false, true),
            [
                Stage::Pipelines,
                Stage::Residency,
                Stage::Far,
                Stage::Near,
                Stage::Coarse
            ]
        );
        assert_eq!(
            Stages::list(false, true, true, true),
            [
                Stage::Pipelines,
                Stage::Arms,
                Stage::Upload,
                Stage::Far,
                Stage::Near,
                Stage::Coarse,
                Stage::Field
            ]
        );
        for (streamed, field, arms) in [(true, false, false), (false, true, true)] {
            assert!(
                !Stages::list(streamed, field, arms, false).contains(&Stage::Far),
                "no far stage without the far field"
            );
        }
        let total = 1.6 + 0.05 + FAR_WEIGHT + 0.30 + 0.63;
        let mut s = Stages::new(true, false, false, true);
        s.enter(Stage::Far);
        at(&s, Some(Stage::Far), 1.65 / total);
        // 1000 clip chunks generated, 400 of 1000 meshed.
        s.set(1400, Some(2000));
        at(&s, Some(Stage::Far), (1.65 + 0.7 * FAR_WEIGHT) / total);
        s.set(1999, Some(2000));
        let last_but_one = s.progress();
        assert_eq!(last_but_one.stage, Some(Stage::Far));
        assert!(last_but_one.fraction < (1.65 + FAR_WEIGHT) / total);
        s.set(2000, Some(2000));
        at(&s, Some(Stage::Far), (1.65 + FAR_WEIGHT) / total);
        assert!(s.progress().fraction < 1.0);
        s.enter(Stage::Near);
        at(&s, Some(Stage::Near), (1.65 + FAR_WEIGHT) / total);
        s.enter(Stage::Coarse);
        s.next();
        at(&s, None, 1.0);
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
}
