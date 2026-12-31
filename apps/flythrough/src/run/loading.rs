//! Start-up as stages of steps (ADR-0059): the pipelines built ahead of the first world frame
//! (the frame's own and the entity set, [`svet_render::Frame::prepare_entities`]), the level's
//! first upload or the streamed world's near residency, the light pre-roll
//! ([`svet_render::bake::PreRoll`]) and the far ground when the run draws a far field (the
//! coarsest clip level in view, ADR-0116).
//! Under `--loading-screen off` [`Run::load_all`] steps them to the end inside `init`; under
//! `on` the pipelines build on a worker thread ([`Build`]) while the frame loop keeps drawing,
//! and each frame spends `--load-slice` of wall time on steps (or waiting on the worker), then
//! draws a loading frame and returns without touching any per-frame world path (the frame
//! counter, the path player, the recorder, the HUD's wall times). The bar reads a
//! [`LoadProgress`] of the stages below, weighted by their share of the loading time read on
//! the RTX 3080 Laptop.

use crate::app::{mark, ms_since};
use crate::cli::{Args, PreRollMode, RunMode};
use crate::edits::voxel_of;
use crate::now;
use crate::run::hud_feed::HUD_SCALE;
use crate::run::queue::PRE_ROLL_SAMPLES;
use crate::run::{ARMS_SET, ENTITY_SET, GfxPlan, Run, build_gfx, timed_prepare};
use crate::setup::{Gfx, castle_banner, start_camera};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use svet_app::{Flow, Gpu, Input, KeyCode};
use svet_render::{
    Camera, SyncStats,
    bake::{PreRoll, PreRollConfig, PreRollState},
    loading::{EasedBar, LoadingScreen, LoadingView},
    wgpu,
};
use svet_runtime::startup::{self, Stage as Startup, Stages};
use svet_world::ChunkCoord;

mod pre_roll;

pub(crate) use pre_roll::first_light_line;

/// The pre-roll's coarse box and cap in ms of work ([`startup::pre_roll_limits`]).
/// `--pre-roll-stepped`: no box and no cap, so the pre-roll ends by its chunks alone.
/// `--pre-roll near|off`: the box is 0 ms, so the pre-roll ends at the step after the near
/// chunks' moment, stepped or not.
pub(crate) fn pre_roll_limits(args: &Args) -> (f64, f64) {
    startup::pre_roll_limits(
        args.loading.pre_roll_stepped,
        args.pre_roll() == PreRollMode::Full,
    )
}

/// The stages' names, as the loading frame and the `loading frame` mark lines show them
/// ([`Startup::name`]), and the settle's, which `--settled-start` adds unweighted.
pub(crate) const PIPELINES: &str = Startup::Pipelines.name();
pub(crate) const ARMS: &str = Startup::Arms.name();
pub(crate) const UPLOAD: &str = Startup::Upload.name();
pub(crate) const RESIDENCY: &str = Startup::Residency.name();
pub(crate) const NEAR: &str = Startup::Near.name();
pub(crate) const COARSE: &str = Startup::Coarse.name();
pub(crate) const FAR: &str = Startup::Far.name();
pub(crate) const SETTLE: &str = "settling the world";

/// The streamed world's near residency between steps.
pub(crate) struct Residency {
    near: Vec<ChunkCoord>,
    /// The light extraction of the first sync that scanned a brick, and of all of them.
    first_light: Option<SyncStats>,
    light_us: u64,
    syncs: u32,
    mirrored: usize,
}

/// The level's first upload between steps: the syncs' totals.
#[derive(Default)]
pub(crate) struct Upload {
    syncs: u32,
    ms: f64,
    stats: SyncStats,
}

/// The light pre-roll between steps: the engine's [`PreRoll`], the camera it bakes for and
/// the work time spent, which its box and cap count.
pub(crate) struct PreRollRun {
    pre: PreRoll,
    camera: Camera,
    center: ChunkCoord,
    work_ms: f64,
    longest_ms: f64,
    /// The near chunks' light footprint has been whole on a streamed world (its line printed).
    reach_whole: bool,
}

/// The run's GPU objects building on a worker thread ([`build_gfx`] or switched warm-up):
/// pipeline creation and `ShaderCache` disk writes are synchronous on the calling thread and
/// take seconds when the driver compiles, so under the loading screen they run off the event
/// loop while `svet_render::debug::pipelines_finished()` ticks per completed pipeline
/// (ADR-0150). Nothing reads the frame or the mirror until [`Build::join`] hands them back.
pub(crate) struct Build {
    worker: startup::Build<Gfx>,
    /// When the worker started: the stage's time is the worker's wall time.
    began: Instant,
    /// The worker builds the light pass arms after the pipelines ([`ARMS`]).
    arms: bool,
    /// Process-wide `pipelines_finished()` reading when the worker spawned.
    base_finished: u64,
    /// Expected non-arm pipelines for this build (updated dynamically on source switches once
    /// `set_plan` applies the new profile/settings).
    pipeline_total: Arc<AtomicU64>,
    /// Expected arm pipelines (`2` when `arms`, else `0`).
    arms_total: u64,
}

impl Build {
    /// Starts the build of `plan` on a worker thread over clones of the device and the queue,
    /// flushing `pipeline_cache` on the same worker thread once all startup pipelines finish so
    /// the main UI thread never blocks on `cache.bytes()` or disk I/O (ADR-0150).
    pub(crate) fn spawn(
        gpu: &Gpu,
        plan: GfxPlan,
        pipeline_cache: Option<Arc<crate::pipeline_cache::SessionCache>>,
    ) -> Self {
        let arms = plan.arms;
        let (p_total, a_total) = plan.expected_pipeline_counts();
        let base_finished = svet_render::debug::pipelines_finished();
        let pipeline_total = Arc::new(AtomicU64::new(p_total));
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let worker = startup::Build::spawn("start-up build", move |done| {
            profiling::scope!("loading: build renderer");
            let gfx = build_gfx(&device, &queue, plan, true, done);
            if let Some(cache) = pipeline_cache.as_ref() {
                cache.flush();
            }
            gfx
        })
        .expect("the start-up build's thread starts");
        Self {
            worker,
            began: now(),
            arms,
            base_finished,
            pipeline_total,
            arms_total: a_total,
        }
    }

    /// Rebuilds `old` for an in-process `--source` switch on a background worker thread,
    /// warming every unbuilt Frame-0 pipeline for `plan` and flushing `pipeline_cache` on that
    /// worker thread so switching e.g. `cave -> ruins` never freezes the UI thread (ADR-0150).
    pub(crate) fn spawn_switched(
        gpu: &Gpu,
        plan: GfxPlan,
        old: Gfx,
        pipeline_cache: Option<Arc<crate::pipeline_cache::SessionCache>>,
    ) -> Self {
        let arms = plan.arms;
        let base_finished = svet_render::debug::pipelines_finished();
        let initial_est = svet_render::debug::startup_pipeline_count(&old.frame, plan.warmup);
        let pipeline_total = Arc::new(AtomicU64::new(initial_est));
        let total_ref = Arc::clone(&pipeline_total);
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let worker = startup::Build::spawn("switch build", move |_done| {
            profiling::scope!("loading: build renderer");
            let gfx = crate::run::switch::rebuild_gfx(&device, &queue, &plan, old);
            let after_plan = svet_render::debug::pipelines_finished().saturating_sub(base_finished);
            let remaining = svet_render::debug::startup_pipeline_count(&gfx.frame, plan.warmup);
            total_ref.store(after_plan + remaining, Ordering::Relaxed);
            timed_prepare(&gfx.frame, ENTITY_SET, || {
                gfx.frame
                    .prepare_startup(plan.warmup, plan.threads.pipelines)
            });
            if plan.arms {
                timed_prepare(&gfx.frame, ARMS_SET, || gfx.frame.prepare_light_arms());
            }
            if let Some(cache) = pipeline_cache.as_ref() {
                cache.flush();
            }
            gfx
        })
        .expect("the switch build's thread starts");
        Self {
            worker,
            began: now(),
            arms,
            base_finished,
            pipeline_total,
            arms_total: if arms { 2 } else { 0 },
        }
    }

    /// Whether the worker has ended (its objects wait in [`Build::join`]).
    fn finished(&self) -> bool {
        self.worker.finished()
    }

    /// Waits up to `limit` for the worker to end, checking every millisecond.
    fn wait(&self, limit: Duration) {
        let until = now() + limit;
        while !self.finished() && now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Completed pipelines compiled since this build spawned.
    fn done_count(&self) -> u64 {
        svet_render::debug::pipelines_finished().saturating_sub(self.base_finished)
    }

    /// Expected non-arm pipelines for this build.
    fn pipeline_total(&self) -> u64 {
        self.pipeline_total.load(Ordering::Relaxed)
    }

    /// The worker's objects, blocking until it ends; `None` once taken. A panic on the worker
    /// resumes here.
    fn join(&mut self) -> Option<Gfx> {
        self.worker.join()
    }
}

/// The stage being stepped.
pub(crate) enum Stage {
    /// The pipelines on a worker under the loading screen ([`Build`]); the next stage starts
    /// when it hands the objects back.
    Build(Box<Build>),
    /// The entity pipelines' build without the screen, one step that blocks for its whole
    /// time, then the stage it holds.
    Pipelines(Box<Stage>),
    /// The light pass arms' build without the screen when the settings at start pick an arm,
    /// one blocking step, then the stage it holds.
    Arms(Box<Stage>),
    Upload(Upload),
    Residency(Residency),
    PreRoll(Box<PreRollRun>),
    /// The far ground: the coarsest clip level in view, generated and mirrored.
    Far(Box<pre_roll::FarGround>),
    /// `--settled-start`'s wait for full residency and an idle queue ([`crate::run::settle`]).
    Settle(Box<crate::run::settle::Settle>),
    /// The last step: the progress bar filled.
    Finish,
    Done,
}

/// The loading state while start-up steps.
pub(crate) struct Loading {
    pub(crate) stage: Stage,
    /// The start-up stages' order, weights and counts ([`Stages`]).
    pub(crate) progress: Stages,
    /// The loading frame, under `--loading-screen on`.
    screen: Option<LoadingScreen>,
    /// The bar's shown value.
    bar: EasedBar,
    /// When the last loading frame was drawn: the fade runs from there.
    ended: Option<Instant>,
    /// `Esc` (or `--quit-at-loading-frame`) came while the worker built: the run ends once it
    /// hands its objects back, the loading frames drawn meanwhile.
    quitting: bool,
    /// Wall time a frame spends on steps, in ms.
    slice_ms: f64,
    /// When loading began (device ready).
    began: Instant,
    /// The scene's row.
    title: String,
    /// Loading frames drawn, and the start of the last one.
    pub(crate) frames: u32,
    last: Option<Instant>,
    /// The intervals between loading frames' starts, in ms.
    pub(crate) intervals: Vec<f64>,
    /// The longest single step of each stage, by name, in ms.
    longest: Vec<(&'static str, f64)>,
    /// The step time of each stage, by name, in order, in ms.
    stage_ms: Vec<(&'static str, f64)>,
    /// The run was switched in process: its banner and the menu's notice are shown afresh
    /// from loading's end, so they are not spent behind loading frames.
    switched: bool,
}

impl Loading {
    pub(crate) fn done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }

    /// Whether the worker is still building.
    fn building(&self) -> bool {
        matches!(&self.stage, Stage::Build(b) if !b.finished())
    }

    /// The worker's objects, when loading still holds it; blocks until it ends. For the run's
    /// teardown.
    pub(crate) fn take_built(&mut self) -> Option<Gfx> {
        let Stage::Build(b) = &mut self.stage else {
            return None;
        };
        b.join()
    }

    /// The current stage's name.
    fn stage_name(&self) -> &'static str {
        match &self.stage {
            Stage::Build(b) if b.arms && b.done_count() >= b.pipeline_total() => ARMS,
            Stage::Build(_) | Stage::Pipelines(_) => PIPELINES,
            Stage::Arms(_) => ARMS,
            Stage::Upload(_) => UPLOAD,
            Stage::Residency(_) => RESIDENCY,
            Stage::PreRoll(p) => match p.pre.state() {
                PreRollState::Near { .. } => NEAR,
                _ => COARSE,
            },
            Stage::Far(_) => FAR,
            Stage::Settle(_) => SETTLE,
            Stage::Finish | Stage::Done => "done",
        }
    }

    /// The current stage's count for the loading frame's row.
    fn detail(&self) -> String {
        match &self.stage {
            Stage::Build(b) => {
                let done = b.done_count();
                let p_total = b.pipeline_total();
                if b.arms && done >= p_total {
                    let a_total = b.arms_total.max(1);
                    let a_done = (done - p_total).min(a_total);
                    pipeline_detail(a_done, a_total)
                } else if p_total > 0 {
                    pipeline_detail(done.min(p_total), p_total)
                } else {
                    String::new()
                }
            }
            Stage::Upload(u) => format!("{} chunks", u.stats.chunks),
            Stage::Residency(r) => format!("{} / {} chunks", r.mirrored, r.near.len()),
            Stage::PreRoll(p) => match p.pre.state() {
                PreRollState::Near {
                    settled,
                    of,
                    reach_owed,
                    reach_of,
                } => near_detail(*settled, *of, *reach_owed, *reach_of),
                PreRollState::Coarse { passed, of } => format!("{passed} / {of} chunks"),
                PreRollState::Done(s) => format!("{} chunks", s.baked),
            },
            Stage::Far(f) => f.detail(),
            Stage::Pipelines(_)
            | Stage::Arms(_)
            | Stage::Settle(_)
            | Stage::Finish
            | Stage::Done => String::new(),
        }
    }

    fn note_step(&mut self, name: &'static str, ms: f64) {
        match self.longest.iter_mut().find(|(n, _)| *n == name) {
            Some((_, l)) => *l = l.max(ms),
            None => self.longest.push((name, ms)),
        }
        match self.stage_ms.iter_mut().find(|(n, _)| *n == name) {
            Some((_, t)) => *t += ms,
            None => self.stage_ms.push((name, ms)),
        }
    }
}

/// The scene a loading frame names: under `--tester` the path's scene and mode
/// (`castle - benchmark`), else the castle's or the pose's banner, else the source.
pub(crate) fn scene_title(args: &Args) -> String {
    if args.tester
        && let Some(path) = args.path
    {
        let mode = match args.path_mode {
            crate::path::PathMode::Bench => "benchmark",
            crate::path::PathMode::Tour => "tour",
        };
        return format!("{} - {mode}", path.scene.name());
    }
    if args.castle {
        return castle_banner(args.castle_shot);
    }
    if let Some(p) = args.pose {
        return crate::hud::pose_banner(p.name);
    }
    match args.mode {
        RunMode::Cave => "cave".to_owned(),
        RunMode::Crystals => "crystals".to_owned(),
        RunMode::Level => "level".to_owned(),
        RunMode::Showcase => "showcase".to_owned(),
        RunMode::Outdoor => args.outdoor.source_words().to_owned(),
        RunMode::Ruins => format!("ruins {}", args.ruins_shot),
        RunMode::Beach => format!("beach {}", args.beach_shot),
        RunMode::Mountains => format!("mountains {}", args.mountain_shot),
        RunMode::NotreDame => format!("notre-dame {}", args.notre_dame_shot),
        RunMode::Specimens => format!("specimens {}", args.specimens_shot),
        RunMode::Nepal => format!("nepal {}", args.nepal_shot),
        RunMode::Room(edge) => format!("room of {edge} voxels"),
    }
}

impl Run {
    /// Loading's start under the screen: the worker's `build` first, drawn with `drawn` (the
    /// screen the first frame was drawn with, else a new one).
    pub(crate) fn start_loading(
        &mut self,
        gpu: &Gpu,
        drawn: Option<LoadingScreen>,
        build: Build,
    ) -> Loading {
        let screen = drawn.unwrap_or_else(|| {
            LoadingScreen::new(&gpu.device, &gpu.queue, gpu.surface_format, HUD_SCALE)
        });
        self.new_loading(Stage::Build(Box::new(build)), Some(screen))
    }

    /// Loading's start under the screen for a run switched in process
    /// (`run::switch`), its GPU objects rebuilt and newly needed Frame-0 passes warmed on a
    /// background worker thread (`build`) so the UI thread never blocks (ADR-0150).
    pub(crate) fn start_loading_switched(
        &mut self,
        screen: LoadingScreen,
        build: Build,
    ) -> Loading {
        let mut loading = self.new_loading(Stage::Build(Box::new(build)), Some(screen));
        loading.switched = true;
        loading
    }

    /// Loading's start without the screen, the run's GPU objects built: the entity pipelines,
    /// then the level's upload or the streamed near residency.
    pub(crate) fn start_loading_unscreened(&mut self) -> Loading {
        let next = self.first_stage(false);
        self.new_loading(Stage::Pipelines(Box::new(next)), None)
    }

    fn new_loading(&self, stage: Stage, screen: Option<LoadingScreen>) -> Loading {
        let streamed = self.stream.is_some();
        Loading {
            stage,
            progress: Stages::new(
                streamed,
                self.light_arms_at_start(),
                self.far_ground_level().is_some(),
            ),
            screen,
            bar: EasedBar::default(),
            ended: None,
            quitting: false,
            slice_ms: self.args.loading.slice_ms,
            began: now(),
            title: scene_title(&self.args),
            frames: 0,
            last: None,
            intervals: Vec::new(),
            longest: Vec::new(),
            stage_ms: Vec::new(),
            switched: false,
        }
    }

    /// The stage after the pipelines, once the run holds its GPU objects: the level's upload
    /// or the streamed near residency. Under the screen (`sliced`) the first stage's syncs
    /// take a time budget of the slice, so no step holds a loading frame for a whole upload;
    /// the run's own budget is restored when the pre-roll starts.
    fn first_stage(&mut self, sliced: bool) -> Stage {
        if let Some(gfx) = self.gfx.as_mut() {
            gfx.mirror.set_focus(self.spawn);
            if sliced {
                gfx.mirror
                    .set_sync_budget_time(Some(Duration::from_secs_f64(
                        self.args.loading.slice_ms * 1e-3,
                    )));
            }
        }
        if self.stream.is_none() {
            return Stage::Upload(Upload::default());
        }
        Stage::Residency(Residency {
            near: startup::near_chunks(self.spawn.chunk()),
            first_light: None,
            light_us: 0,
            syncs: 0,
            mirrored: 0,
        })
    }

    /// The worker's objects handed to the run (blocking until it ends): the frame sized to the
    /// window as it is now, then the next stage.
    fn hand_back(&mut self, gpu: &Gpu, mut build: Build, loading: &mut Loading) -> Stage {
        let Some(gfx) = build.join() else {
            return Stage::Done;
        };
        self.gfx = Some(gfx);
        self.clamp_radii_to_mirror();
        self.resized(gpu);
        if build.arms {
            loading.progress.enter(Startup::Arms);
        }
        loading.progress.next();
        self.first_stage(true)
    }

    /// Every stage stepped to its end, in one call: `--loading-screen off`.
    pub(crate) fn load_all(&mut self, gpu: &Gpu, mut loading: Loading) {
        while !loading.done() && !self.failure.is_some() {
            self.load_step(gpu, &mut loading);
        }
        self.end_loading(&loading);
    }

    /// One step of the current stage, timed into the stage's longest; moves to the next stage
    /// when it ends.
    pub(crate) fn load_step(&mut self, gpu: &Gpu, loading: &mut Loading) {
        let name = loading.stage_name();
        let t = now();
        if matches!(loading.stage, Stage::Build(_)) {
            let Stage::Build(build) = std::mem::replace(&mut loading.stage, Stage::Done) else {
                unreachable!("matched above");
            };
            let worked = ms_since(build.began);
            loading.stage = self.hand_back(gpu, *build, loading);
            loading.note_step(name, worked.max(ms_since(t)));
            return;
        }
        // The settle steps the run's own stream and queue, which read the run's objects.
        if let Stage::Settle(s) = &mut loading.stage {
            if self.settle_step(gpu, s) {
                loading.stage = if self.failure.is_some() {
                    Stage::Done
                } else {
                    Stage::Finish
                };
            }
            loading.note_step(name, ms_since(t));
            return;
        }
        let Some(mut gfx) = self.gfx.take() else {
            loading.stage = Stage::Done;
            return;
        };
        let stage = std::mem::replace(&mut loading.stage, Stage::Done);
        loading.stage = match stage {
            // Handled above, before the run's objects are taken.
            Stage::Build(_) | Stage::Settle(_) => Stage::Done,
            Stage::Pipelines(next) => {
                // Unscreened headless start-up: warm every active Frame-0 pass in parallel
                // before flushing `ShaderCache` to disk (ADR-0150).
                let plan = self.gfx_plan_for(gpu.surface_format, gpu.size);
                timed_prepare(&gfx.frame, ENTITY_SET, || {
                    gfx.frame
                        .prepare_startup(plan.warmup, plan.threads.pipelines)
                });
                gfx.frame.light_mut().prepare_bake();
                loading.progress.next();
                if self.light_arms_at_start() {
                    Stage::Arms(next)
                } else {
                    self.flush_pipeline_cache();
                    *next
                }
            }
            Stage::Arms(next) => {
                timed_prepare(&gfx.frame, ARMS_SET, || gfx.frame.prepare_light_arms());
                self.flush_pipeline_cache();
                loading.progress.next();
                *next
            }
            Stage::Upload(u) => self.upload_step(gpu, &mut gfx, u, loading),
            Stage::Residency(r) => self.residency_step(gpu, &mut gfx, r, loading),
            Stage::PreRoll(p) => self.pre_roll_stage(gpu, &mut gfx, p, loading),
            Stage::Far(f) => self.far_ground_stage(gpu, &mut gfx, f, loading),
            Stage::Finish => {
                loading.progress.finish();
                Stage::Done
            }
            Stage::Done => Stage::Done,
        };
        self.gfx = Some(gfx);
        if self.failure.is_some() {
            loading.stage = Stage::Done;
        }
        loading.note_step(name, ms_since(t));
    }

    /// One sync of the level's first upload; the upload ends when nothing is pending.
    fn upload_step(&mut self, gpu: &Gpu, gfx: &mut Gfx, mut u: Upload, l: &mut Loading) -> Stage {
        let t = now();
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let synced = gfx.mirror.sync(&self.world, &mut enc);
        u.ms += ms_since(t);
        gpu.queue.submit([enc.finish()]);
        match synced {
            Ok(s) => {
                u.syncs += 1;
                let a = &mut u.stats;
                a.bytes += s.bytes;
                a.bricks += s.bricks;
                a.chunks += s.chunks;
                a.writes += s.writes;
                a.light_samples += s.light_samples;
                a.light_bricks += s.light_bricks;
                a.light_us += s.light_us;
            }
            Err(e) => {
                self.failure.set(format!("mirror sync failed: {e}"));
                return Stage::Done;
            }
        }
        let pending = gfx.mirror.pending_chunks() as u64;
        l.progress
            .set(u.stats.chunks, Some(u.stats.chunks + pending));
        if pending > 0 {
            return Stage::Upload(u);
        }
        let s = &u.stats;
        println!(
            "mirror: uploaded {} B ({} bricks, {} chunks, {} writes) in {:.0} ms over {} syncs; mirror {} B live, {} B allocated; lights: {} samples from {} bricks in {:.3} ms",
            s.bytes,
            s.bricks,
            s.chunks,
            s.writes,
            u.ms,
            u.syncs,
            gfx.mirror.mirror_bytes(),
            gfx.mirror.allocated_bytes(),
            s.light_samples,
            s.light_bricks,
            s.light_us as f64 / 1e3
        );
        self.enter_pre_roll(gfx, l)
    }

    /// One tick of the streamed world's near residency: update, poll, apply, sync, track; it
    /// ends once the chunks within squared distance `NEAR_D2` of the spawn chunk are resident
    /// and mirrored full.
    fn residency_step(
        &mut self,
        gpu: &Gpu,
        gfx: &mut Gfx,
        mut r: Residency,
        l: &mut Loading,
    ) -> Stage {
        let reach = (self.args.top_span(), self.live_switch()[5]);
        let Some(stream) = self.stream.as_mut() else {
            return self.enter_pre_roll(gfx, l);
        };
        let view = super::far::swept_view(
            &self.fly.camera,
            &gfx.frame,
            super::far::VIEW_MARGIN_DEG,
            reach,
        );
        stream.streamer.set_view(Some(view));
        let mirror = &mut gfx.mirror;
        stream.streamer.update(&[self.spawn]);
        stream.push_tick_ms(ms_since(self.start));
        let ev = stream.poll();
        mirror.apply_events(&ev);
        self.queue.prepared.extend(ev.prepared.iter().cloned());
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let synced = mirror.sync(&self.world, &mut enc);
        gpu.queue.submit([enc.finish()]);
        match synced {
            Ok(s) => {
                r.syncs += 1;
                r.light_us += s.light_us;
                if s.light_bricks > 0 {
                    r.first_light.get_or_insert(s);
                }
            }
            Err(e) => {
                self.failure.set(format!("mirror sync failed: {e}"));
                return Stage::Done;
            }
        }
        stream.track(&ev, mirror);
        r.mirrored = r
            .near
            .iter()
            .filter(|&&c| mirror.is_mirrored(c) && !mirror.is_lod(c))
            .count();
        l.progress.set(r.mirrored as u64, Some(r.near.len() as u64));
        if r.mirrored < r.near.len() {
            std::thread::sleep(Duration::from_millis(1));
            return Stage::Residency(r);
        }
        if let Some(s) = r.first_light {
            println!(
                "lights: first sync with bricks extracted {} samples from {} bricks in {:.3} ms; {} syncs to near residency spent {:.3} ms, {} samples live",
                s.light_samples,
                s.light_bricks,
                s.light_us as f64 / 1e3,
                r.syncs,
                r.light_us as f64 / 1e3,
                mirror.light_samples()
            );
        }
        println!(
            "near residency ({} chunks resident and mirrored) after {:.0} ms",
            r.near.len(),
            ms_since(self.start)
        );
        self.enter_pre_roll(gfx, l)
    }

    /// Loading's end: the loading lines.
    fn end_loading(&mut self, loading: &Loading) {
        let longest = loading
            .longest
            .iter()
            .map(|(n, ms)| format!("{n} {ms:.1}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!("loading: the longest step of each stage (ms): {longest}");
        let times = loading
            .stage_ms
            .iter()
            .map(|(n, ms)| format!("{n} {ms:.1}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!("loading: each stage's step time (ms): {times}");
        if let Some(rec) = self.recorder.as_mut() {
            rec.load_stages.clone_from(&loading.stage_ms);
        }
        if loading.screen.is_some() {
            let worst = loading.intervals.iter().copied().fold(0.0, f64::max);
            println!(
                "loading: {} loading frames, longest frame {:.1} ms, {}; {:.0} ms from device ready to the last loading frame",
                loading.frames,
                worst,
                interval_line(&loading.intervals),
                ms_since(loading.began)
            );
        }
        if loading.switched {
            let at = ms_since(self.start);
            self.modes.banner_at = at;
            if let Some((_, said)) = self.notice.as_mut() {
                *said = at;
            }
        }
        if self.args.walk && self.stream.is_some() && self.walk.is_none() {
            let w = crate::fly::Walk::at_camera(&self.world, &self.fly.camera);
            if w.is_none() {
                println!("walk: no room for the body at the spawn; flying");
            }
            self.walk = w;
        }
    }

    /// One loading frame: waits for the previous slice's GPU work (so a present never queues
    /// behind more than one slice of bake work), steps until the slice is spent or loading
    /// ends, then draws the loading frame with the eased bar. The frame after the last loading
    /// frame is the first world frame, over which [`Run::fade_loading`] fades the screen out.
    /// `Esc`, or `--quit-at-loading-frame` at its frame, ends the run before the slice: the
    /// ordinary teardown follows, and a benchmark's report reads `aborted` with 0 frames.
    pub(crate) fn loading_frame(
        &mut self,
        gpu: &Gpu,
        input: &Input,
        surface: &wgpu::TextureView,
    ) -> Flow {
        let Some(mut loading) = self.loading.take() else {
            return Flow::Exit;
        };
        if input.pressed(KeyCode::Escape) || self.args.loading.quit_at == Some(loading.frames) {
            loading.quitting = true;
        }
        // A quit while the worker builds waits for it behind loading frames, so the window
        // stays live and the teardown finds no build in flight.
        if loading.quitting && !loading.building() {
            println!("loading: ended at loading frame {}", loading.frames);
            self.loading = Some(loading);
            return Flow::Exit;
        }
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let t0 = now();
        let dt = loading.last.replace(t0).map_or(0.0, |last| {
            let ms = (t0 - last).as_secs_f64() * 1e3;
            loading.intervals.push(ms);
            ms * 1e-3
        });
        while !loading.done() && ms_since(t0) < loading.slice_ms {
            if let Stage::Build(b) = &loading.stage {
                // The worker's wait spends the rest of the slice, so the loading frames keep
                // the slice's cadence while it builds.
                b.wait(Duration::from_secs_f64(
                    (loading.slice_ms - ms_since(t0)).max(0.0) * 1e-3,
                ));
                if !b.finished() {
                    let done = b.done_count();
                    let p_total = b.pipeline_total();
                    if b.arms && done >= p_total {
                        loading.progress.enter(Startup::Arms);
                        let a_total = b.arms_total.max(1);
                        loading
                            .progress
                            .set((done - p_total).min(a_total), Some(a_total));
                    } else if p_total > 0 {
                        loading.progress.set(done.min(p_total), Some(p_total));
                    }
                    break;
                }
            }
            if loading.quitting {
                break;
            }
            self.load_step(gpu, &mut loading);
        }
        if self.failure.is_some() {
            return Flow::Exit;
        }
        if loading.done() {
            loading.bar.snap();
        } else {
            loading
                .bar
                .update(loading.progress.progress().fraction, dt as f32);
        }
        draw_loading(gpu, surface, &mut loading, 1.0);
        mark(format_args!(
            "loading frame {}: {} {:.6}",
            loading.frames,
            loading.stage_name(),
            loading.progress.progress().fraction
        ));
        loading.frames += 1;
        if loading.done() {
            self.end_loading(&loading);
            // Kept to the first world frame even without a fade, which logs its gap.
            loading.ended = Some(now());
        }
        self.loading = Some(loading);
        Flow::Continue
    }

    /// Whether start-up is still stepping; `false` once the first world frame may draw, the
    /// fade included.
    pub(crate) fn is_loading(&self) -> bool {
        self.loading.as_ref().is_some_and(|l| !l.done())
    }
}

/// The loading frame's fade over the first world frames, in ms.
const LOADING_FADE_MS: f64 = 250.0;

/// Over the first world frames after loading, the loading frame drawn over `surface` at an
/// alpha falling from 1 to 0 over `LOADING_FADE_MS`; dropped once it reaches 0.
pub(crate) fn fade_loading(slot: &mut Option<Loading>, gpu: &Gpu, surface: &wgpu::TextureView) {
    let Some(loading) = slot.as_mut() else {
        return;
    };
    let Some(ended) = loading.ended else {
        return;
    };
    loading.last = None;
    let alpha = 1.0 - (now() - ended).as_secs_f64() * 1e3 / LOADING_FADE_MS;
    if alpha <= 0.0 {
        *slot = None;
        return;
    }
    draw_loading(gpu, surface, loading, alpha as f32);
}

/// The pipeline build stage's live per-pipeline progress row (`14 / 38 pipelines`).
pub(crate) fn pipeline_detail(done: u64, total: u64) -> String {
    format!("{done} / {total} pipelines")
}

/// The loading frames' intervals as `interval p50 .. p95 .. max .. ms over n`.
/// The near stage's count: the near chunks settled and, while a streamed world owes chunks of
/// their light footprint, how many it still streams of the footprint's
/// (`22 / 125, streaming 840 of 2 033 reach chunks`).
fn near_detail(settled: usize, of: usize, reach_owed: usize, reach_of: usize) -> String {
    if reach_owed == 0 {
        format!("{settled} / {of} chunks")
    } else {
        format!(
            "{settled} / {of}, streaming {} of {} reach chunks",
            grouped(reach_owed),
            grouped(reach_of)
        )
    }
}

/// `n` with its thousands apart by a space (`2 033`).
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

fn interval_line(intervals: &[f64]) -> String {
    if intervals.is_empty() {
        return "no intervals".to_owned();
    }
    let mut v = intervals.to_vec();
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!(
        "interval p50 {:.1} p95 {:.1} max {:.1} ms over {}",
        p(0.5),
        p(0.95),
        v[v.len() - 1],
        v.len()
    )
}

/// Draws the loading frame over `surface` at `alpha`: the scene, the stage and its count,
/// the eased bar and the seconds since loading began.
fn draw_loading(gpu: &Gpu, surface: &wgpu::TextureView, loading: &mut Loading, alpha: f32) {
    let detail = loading.detail();
    let stage = loading.stage_name();
    let seconds = ms_since(loading.began) as f32 * 1e-3;
    let progress = loading.bar.value();
    let title = format!("loading {}", loading.title);
    let Some(screen) = loading.screen.as_mut() else {
        return;
    };
    draw_view(
        gpu,
        surface,
        screen,
        &LoadingView {
            title: &title,
            stage,
            detail: &detail,
            progress,
            seconds,
            alpha,
        },
    );
}

/// Draws `view` with `screen` over `surface` at the window's current size (`gpu.size`, the
/// surface's): the one route of every loading frame, the first frame after the device
/// ([`crate::app::Flythrough`]'s splash) included, so each is the same picture centred in
/// the window as it is when drawn.
pub(crate) fn draw_view(
    gpu: &Gpu,
    surface: &wgpu::TextureView,
    screen: &mut LoadingScreen,
    view: &LoadingView<'_>,
) {
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    screen.encode(&mut enc, surface, gpu.size, view);
    gpu.queue.submit([enc.finish()]);
}

#[cfg(test)]
mod tests {
    use super::{NEAR, grouped, near_detail};

    /// A streamed start loads through no stage between the near residency and the pre-roll,
    /// the far field on or off; with it on, the far ground follows the pre-roll as the last
    /// stage before the first frame (ADR-0116), where the far field is placed
    /// (`Run::far_ground_stage`). The stage's row names what is still waited for.
    #[test]
    fn the_far_ground_is_the_last_stage_of_a_far_start() {
        use svet_runtime::startup::{Stage, Stages};
        let near = [
            Stage::Pipelines,
            Stage::Residency,
            Stage::Near,
            Stage::Coarse,
        ];
        assert_eq!(Stages::list(true, false, false), near);
        assert_eq!(
            Stages::list(true, false, true),
            [near.as_slice(), &[Stage::Far]].concat(),
        );
        assert_eq!(super::FAR, "streaming the far ground");
        assert_eq!(
            super::pre_roll::far_ground_detail(3, 7652, 7902),
            "7 652 / 7 902 clip chunks of level 3 in view"
        );
        assert_eq!(super::pipeline_detail(14, 38), "14 / 38 pipelines");
    }

    /// The near stage's row (`stage: detail`, as the loading screen draws it) names the reach
    /// chunks still owed, and drops that clause once none are.
    #[test]
    fn the_near_row_names_the_reach_chunks_owed() {
        assert_eq!(
            format!("{NEAR}: {}", near_detail(22, 125, 840, 2033)),
            "lighting the near chunks: 22 / 125, streaming 840 of 2 033 reach chunks"
        );
        assert_eq!(
            format!("{NEAR}: {}", near_detail(22, 125, 0, 2033)),
            "lighting the near chunks: 22 / 125 chunks"
        );
        assert_eq!(
            [0, 999, 1000, 12_345, 1_234_567].map(grouped),
            ["0", "999", "1 000", "12 345", "1 234 567"]
        );
    }
}
