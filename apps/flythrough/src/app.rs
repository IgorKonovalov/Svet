//! The fly-through as a `svet_app` app ([`Flythrough`]), its headless loop and the session's
//! outcome.

use crate::ScrollSteps;
use crate::audio::{Audio, RoomProbe};
use crate::autopilot::Autopilot;
use crate::cli::Args;
use crate::edits::{Coarse, Failure, Net, voxel_of};
use crate::fly::{Fly, Walk};
use crate::hud::{self};
use crate::now;
use crate::pad::Pad;
use crate::path::PathPlayer;
use crate::report::Recorder;
use crate::run::Run;
use crate::run::hud_feed::{HUD_SCALE, Hud};
use crate::run::loading::{draw_view, scene_title};
use crate::run::queue::QueueRun;
use crate::setup::{castle_banner, shell_config};
use crate::streaming::{STREAM_POOL_BYTES, Stream};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;
use svet_app::{App, Flow, Gpu, Input, ShellTimes};
use svet_net::Logic;
use svet_render::{
    Camera,
    loading::{LoadingScreen, LoadingView},
    wgpu,
};
use svet_world::{Streamer, World};

#[allow(
    clippy::disallowed_methods,
    reason = "the fly-through times startup, edits and frames for its printed readings"
)]
pub(crate) fn ms_since(t: Instant) -> f64 {
    (now() - t).as_secs_f64() * 1e3
}

static MARK_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Logs `mark: <what> at <ms> ms` at info, timed from the session's start: the run's markers
/// a test reads from the log (each world frame submitted, each loading frame's stage, the
/// switch's splash, the sync budget after the pre-roll, the spawn hash's wait).
pub(crate) fn mark(what: std::fmt::Arguments<'_>) {
    let start = *MARK_START.get_or_init(now);
    log::info!("mark: {what} at {:.0} ms", ms_since(start));
}

/// The process's peak resident set in bytes: on Windows `GetProcessMemoryInfo`'s
/// `PeakWorkingSetSize`, on macOS `getrusage(RUSAGE_SELF).ru_maxrss`, elsewhere `VmHWM` from
/// `/proc/self/status`; `None` where none reads.
#[cfg(windows)]
pub(crate) fn peak_rss_bytes() -> Option<u64> {
    hud::process_memory().map(|m| m.PeakWorkingSetSize as u64)
}

/// The process's peak resident set in bytes: on macOS `getrusage(RUSAGE_SELF).ru_maxrss`,
/// which Darwin reports in bytes directly (not KiB as on Linux).
#[cfg(target_os = "macos")]
pub(crate) fn peak_rss_bytes() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` points to valid writable storage for `libc::rusage`.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `getrusage` returned 0, initializing `usage`.
    let usage = unsafe { usage.assume_init() };
    hud::rusage_maxrss_to_bytes(usage.ru_maxrss, true)
}

/// The process's peak resident set (`VmHWM`) in bytes, read from `/proc/self/status`; `None`
/// where that file does not exist or does not carry the line.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn peak_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: u64 = line
        .trim_start_matches("VmHWM:")
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// What the app builds its [`Run`] from once the device's limits are asked for.
pub(crate) enum Pending {
    /// The bounded level, generating on its own threads; `Err` when it cannot be built (a
    /// replay log that does not re-simulate).
    Level(JoinHandle<Result<World, String>>),
    /// No world: the session failed before generation (a replay log that does not read).
    Failed,
    /// The streaming world, its workers already generating around the spawn.
    Stream(Box<crate::setup::Streamed>),
    /// The streaming world whose source builds on its own thread first (the castle's
    /// prefabs); its workers start when the build ends.
    StreamBuilding(JoinHandle<Result<Box<crate::setup::Streamed>, String>>),
}

/// State of an in-process `--source` switch whose `Pending::StreamBuilding` source build is
/// still running on a background thread under `--loading-screen on` (ADR-0150).
pub(crate) struct PendingSwitch {
    pub(crate) build: JoinHandle<Result<Box<crate::setup::Streamed>, String>>,
    pub(crate) gfx: crate::setup::Gfx,
    pub(crate) clock: crate::daylight::Clock,
    pub(crate) menu: crate::hud::menu::Menu,
    pub(crate) notice: Option<(String, f64)>,
    pub(crate) from: crate::cli::RunMode,
    pub(crate) frame: u32,
    pub(crate) retree: bool,
    pub(crate) began: Instant,
}

/// The app around [`Run`]: the world generates on its own threads while the shell opens the
/// window and creates the device (instance creation alone can take over a second). A bounded
/// level is joined when the device's limits need its size; a streamed world, whose limits do
/// not read its content, after the device and the first loading frame.
pub struct Flythrough {
    pub(crate) start: Instant,
    pub(crate) args: Args,
    pub(crate) camera: Camera,
    /// The server's logic, loaded before the window opens; taken when the run starts.
    pub(crate) logic: Option<Box<dyn Logic>>,
    pub(crate) pending: Option<Pending>,
    pub(crate) run: Option<Run>,
    pub(crate) audio: Option<Audio>,
    pub(crate) room_probe: Option<RoomProbe>,
    /// `--inspect`'s server, handed to the run and back across a switch.
    pub(crate) inspect: Option<crate::inspect::Server>,
    /// The gamepad, `None` under `--pad off`, headless, the autopilot, or when `gilrs`
    /// cannot start.
    pub(crate) pad: Option<Pad>,
    /// The session's failure, shared with the run and `main`.
    pub(crate) failure: Failure,
    /// The loading screen [`App::splash`] drew the first frame with, handed to the run's
    /// loading frames.
    pub(crate) splash: Option<LoadingScreen>,
    /// A switch begun after the last frame ([`Flythrough::begin_switch`]): the next run's
    /// arguments and whether only the trees changed; done at the start of the next frame.
    pub(crate) switching: Option<(Args, bool)>,
    /// Floor for [`Run::state_gen`] across source switches so every new run advances the
    /// generation seen by [`svet_editor`].
    pub(crate) state_gen_base: u64,
    /// Embedded inside an editor shell (ADR-0124): suppresses bitmap `HudOverlay`, `fps_meter`,
    /// and in-engine `Tab` menu so the editor renders all viewport chrome in `egui`.
    pub(crate) embedded: bool,
    /// Whether an embedding editor currently needs per-pass GPU timings (`true` while Timing HUD
    /// or live/armed `Profiler` capture is active, Plan 0218 Phase 3).
    pub(crate) want_pass_timings: bool,
    /// Device-scoped `wgpu::PipelineCache` persisted under the user's OS cache dir (ADR-0150).
    pub(crate) pipeline_cache: Option<Arc<crate::pipeline_cache::SessionCache>>,
    /// Start instant when polling `Pending::StreamBuilding` behind loading frames (ADR-0150).
    pub(crate) pending_began: Option<Instant>,
    /// In-flight `Pending::StreamBuilding` source switch polled behind loading frames (ADR-0150).
    pub(crate) pending_switch: Option<PendingSwitch>,
}

impl Flythrough {
    /// Reopens the audio mixer when switching into a world with a different `voxel_size`.
    fn sync_audio_voxel_size(&mut self, voxel_size: f32) {
        if self
            .audio
            .as_ref()
            .is_some_and(|audio| audio.voxel_size != voxel_size)
        {
            self.audio = None;
            self.audio = crate::audio::Audio::open(
                self.args.audio.debug,
                self.args.audio.absorption,
                self.args.audio.mic,
                self.args.audio.room_line,
                self.args.audio.mix,
                voxel_size,
            );
        }
    }

    /// The run over `world`, streamed when `stream` (the streamer, its worker count and the
    /// workers' images) is given, built from the app's arguments. The world moves into its
    /// writer, which the run's server owns; the stream gets the residency handle.
    pub(crate) fn start_run(
        &mut self,
        world: World,
        stream: Option<(Streamer, usize, svet_render::ImageHook)>,
    ) {
        let pilot = self
            .args
            .autopilot
            .then(|| Autopilot::new(self.start, self.camera.position, self.args.residency.r_full));
        let coarse = stream.is_none().then(|| Coarse::build(&world));
        let (writer, residency) = world.into_writer();
        let world = Arc::clone(writer.world());
        let stream = stream.map(|(s, workers, images)| Stream::new(s, residency, workers, images));
        let logic = self
            .logic
            .take()
            .expect("the logic is loaded once, in main");
        let mut net = Net::new(writer, logic, self.args.seed);
        crate::atoll::init_beach_net(&self.args, &net, &world);
        let vox_ops = match crate::setup::vox_ops(&self.args, &world.materials()) {
            Ok(v) => v,
            Err(e) => {
                self.failure.set(e);
                return;
            }
        };
        let structures = crate::structures::Library::of_args(&self.args, &world.materials());
        let entities = crate::entities::library::of_args(&self.args);
        println!(
            "{}",
            crate::entities::library::start_line(&entities, &self.args, &world.materials())
        );
        register_vox_ops(&mut net, &vox_ops);
        let walk = if stream.is_none() {
            init_walk(&self.args, &world, &self.camera)
        } else {
            None
        };
        let light = self.args.headlamp(&world);
        let voxel_size = world.voxel_size();
        self.sync_audio_voxel_size(voxel_size);
        let next_gen = self
            .run
            .as_ref()
            .map_or(self.state_gen_base, |r| r.state_gen)
            .wrapping_add(1)
            .max(1);
        self.state_gen_base = next_gen;
        self.run = Some(Run {
            start: self.start,
            failure: self.failure.clone(),
            settle_end: None,
            take: self
                .args
                .still
                .take
                .is_some()
                .then(crate::run::settle::TakeRun::default),
            pulse_ids: crate::run::pulse_ids(&world),
            world,
            net: Some(net),
            spawn: voxel_of(self.camera.position),
            args: self.args.clone(),
            fly: Fly::new(self.camera).with_voxel_size(voxel_size),
            light,
            modes: self
                .args
                .start_modes(0.0)
                .with_voxel_size(voxel_size)
                .with_lights(crate::lights::TestLights::ring_for(
                    self.args.light.lights,
                    self.camera.position.to_array(),
                    voxel_size,
                ))
                .with_walkers(
                    crate::entities::Walkers::with_ring_walking(
                        self.args.entities,
                        self.args.entities_walk,
                    )
                    .with_library(entities)
                    .with_seed(self.args.seed),
                )
                .with_structures(structures),
            upscaler_changed: false,
            sharpen_changed: false,
            scene: self
                .args
                .castle
                .then(|| (castle_banner(self.args.castle_shot), ms_since(self.start))),
            castle_shot: self.args.castle.then_some(self.args.castle_shot),
            pose: self
                .args
                .pose
                .map(|p| (hud::pose_banner(p.name), self.camera)),
            scroll: ScrollSteps::default(),
            triggers: [false; 2],
            bench_runs: 0,
            tick_step: crate::run::edit::tick_step(),
            held: Default::default(),
            frame: 0,
            gfx: None,
            samples: None,
            far_placed: false,
            far_step: Default::default(),
            far_skirt_step: Default::default(),
            stream,
            pilot,
            walk,
            coarse,
            hud: Hud::new(self.args.hud).with_want_pass_timings(self.want_pass_timings),
            audio: self.audio.take(),
            room_probe: self.room_probe.take(),
            exposure_print: None,
            queue: QueueRun::default(),
            player: self
                .args
                .path
                .map(|p| PathPlayer::new(p, self.args.path_mode)),
            recorder: self.args.path.map(|p| Recorder::for_path(p.duration_s())),
            adapter: None,
            surface: None,
            help: false,
            materials: crate::materials::watch(&self.args),
            shaders: crate::shaders::watch(&self.args),
            inspect: self.inspect.take(),
            vox_ops,
            structure_placed: None,
            staged_structures: Vec::new(),
            staged_queue: std::collections::VecDeque::new(),
            staged_body_steps: false,
            direct_seqs: std::collections::BTreeSet::new(),
            menu: Default::default(),
            notice: crate::hud::notice::format_config_warnings(
                &self.args.config_target.label(),
                &self.args.config_warnings,
            )
            .map(|msg| (msg, ms_since(self.start))),
            quit_asked: None,
            loading: None,
            switch: false,
            opened: None,
            retree: false,
            #[cfg(feature = "flight-trace")]
            flight: None,
            prev_camera: None,
            still_frames: 0,
            state_gen: next_gen,
            specimen_stage: None,
            embedded: self.embedded,
            last_size: self.args.surface_size(),
            pipeline_cache: self.pipeline_cache.clone(),
        });
    }

    /// Answers one protocol line (`crate::inspect`) over the run into `out`, as a client of
    /// `--inspect`'s port is answered, but in process and at once, between frames: the
    /// editor's panels and console. Before the run exists the answer is `err 1 no run yet`.
    pub fn inspect_line(
        &mut self,
        session: &mut crate::inspect::Session,
        line: &str,
        out: &mut Vec<String>,
    ) {
        match self.run.as_mut() {
            Some(run) => session.handle(line, run, out),
            None => out.push("err\t1\tno run yet".to_owned()),
        }
    }

    /// The notice row the run's window shows now, if any.
    pub fn notice(&self) -> Option<&str> {
        crate::inspect::Host::notice(self.run.as_ref()?)
    }

    /// Whether the run's tick is held (`pause`) and the server's tick; `None` before the run.
    pub fn held(&self) -> Option<(bool, u64)> {
        let run = self.run.as_ref()?;
        let tick = run.net.as_ref().map_or(0, |n| n.server.current_tick());
        Some((run.held.paused(), tick))
    }

    /// The camera's forward, right and up axes in the world; `None` before the run.
    pub fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        let (f, r, u) = self.run.as_ref()?.fly.camera.basis();
        Some([f.to_array(), r.to_array(), u.to_array()])
    }

    /// The run's last frame's figures, as a `glance` line carries them (`dt` that frame's wall
    /// time in seconds); `None` before the run or on its first frame.
    pub fn glance(&self, dt: f32) -> Option<crate::inspect::Glance> {
        self.run.as_ref()?.glance(dt)
    }

    /// Typed in-process frame profiler snapshot for an embedding editor (ADR-0126); `None`
    /// before the run exists.
    pub fn profiler_snapshot(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> Option<svet_runtime::profiler::ProfilerSnapshot> {
        Some(self.run.as_ref()?.profiler_snapshot(egui_gpu_ms))
    }

    /// Single newest frame's live timing sample (`CpuStages` + `FRAME_PASSES` + optional `"egui"`
    /// GPU ms) for lightweight floating HUDs (Plan 0186); `None` before the first drawn frame.
    pub fn latest_timing(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> Option<svet_runtime::profiler::TimingSample> {
        self.run.as_ref()?.latest_timing(egui_gpu_ms)
    }

    /// Applies an in-process profiler control command (freeze, arm, disarm, resume, export) to
    /// the active run (ADR-0126).
    pub fn profiler_control(
        &mut self,
        cmd: svet_runtime::profiler::ProfilerControl,
    ) -> Result<Option<std::path::PathBuf>, String> {
        match self.run.as_mut() {
            Some(run) => run.profiler_control(cmd),
            None => Err("no run yet".to_owned()),
        }
    }

    /// Snaps the live 3D camera and time of day to a recorded profiler
    /// [`svet_runtime::profiler::FramePose`] without unfreezing the profiler (Plan 0193 Phase 3).
    pub fn jump_viewport_to_pose(
        &mut self,
        pose: svet_runtime::profiler::FramePose,
    ) -> Result<(), String> {
        match self.run.as_mut() {
            Some(run) => {
                run.jump_viewport_to_pose(pose);
                Ok(())
            }
            None => Err("no run yet".to_owned()),
        }
    }

    /// Overrides the default pacing when `--pace` was not explicitly passed on the CLI
    /// (ADR-0124: `svet-editor` defaults active frames to `Pacing::Compositor`).
    pub fn set_default_pace(&mut self, pace: svet_app::Pacing) {
        if !self.args.pace_set {
            self.args.pace = pace;
        }
    }

    /// The resolved frame pacing for the windowed shell.
    pub fn pacing(&self) -> svet_app::Pacing {
        self.args.pace
    }

    /// Monotonic generation counter bumped whenever run settings, scene hierarchy, or placements
    /// change (`0` before the run exists).
    pub fn state_generation(&self) -> u64 {
        self.run.as_ref().map_or(0, |r| r.state_gen)
    }

    /// Whether the fly-through is currently configured for `--source specimens` so `svet-editor`
    /// can auto-focus `Tab::Specimens` and default the creative belt hidden on launch.
    pub fn is_specimens_mode(&self) -> bool {
        self.run
            .as_ref()
            .map_or(self.args.mode.is_specimens(), |r| {
                r.args.mode.is_specimens()
            })
    }

    /// Marks the fly-through as embedded inside an editor window (ADR-0124), suppressing bitmap
    /// `HudOverlay`, `fps_meter`, and the in-engine `Tab` menu overlay.
    pub fn set_embedded(&mut self, embedded: bool) {
        self.embedded = embedded;
        if let Some(run) = self.run.as_mut() {
            run.embedded = embedded;
            if embedded {
                run.menu.close();
            }
        }
    }

    /// Sets whether an embedding editor needs per-pass GPU timings (`true` while Timing HUD or
    /// live/armed `Profiler` capture is active; `false` otherwise so embedded frames coalesce
    /// `ComputePass`es untimed, Plan 0218 Phase 3).
    pub fn set_want_pass_timings(&mut self, want: bool) {
        self.want_pass_timings = want;
        if let Some(run) = self.run.as_mut() {
            run.hud.want_pass_timings = want;
        }
    }

    /// Whether an embedding editor currently requests per-pass GPU timings.
    pub fn wants_pass_timings(&self) -> bool {
        self.run
            .as_ref()
            .map_or(self.want_pass_timings, |r| r.hud.want_pass_timings)
    }

    /// The pre-HUD rendered scene target (`Frame::target()`), once the GPU objects exist.
    pub fn frame_target(&self) -> Option<&wgpu::Texture> {
        self.run.as_ref()?.gfx.as_ref().map(|g| g.frame.target())
    }

    /// Whether camera, simulation tick, streamer and bake queue are settled so `svet-editor`
    /// may throttle idle redraws to a 1 Hz glance heartbeat.
    pub fn is_settled(&self) -> bool {
        self.switching.is_none() && self.run.as_ref().is_some_and(Run::is_settled)
    }

    /// Returns the cached `64x64` RGBA8 icon bytes for `tile_id` when ready (`None` while
    /// still rendering or out of range; Plan 0198 Phase 4).
    pub fn tile_rgba(&self, tile_id: u32) -> Option<&[u8]> {
        self.run
            .as_ref()?
            .modes
            .walkers
            .icons
            .pixels(tile_id as usize)
    }

    /// Starts a bounded (`--level`) [`Run`] on the CPU without opening a window or GPU device,
    /// for headless editor and `svet-inspect` integration tests (Plan 0169 Phase 4b).
    pub fn start_cpu_run(&mut self) -> Result<(), String> {
        if self.run.is_some() {
            return Ok(());
        }
        match self.pending.take() {
            Some(Pending::Level(handle)) => {
                let world = handle
                    .join()
                    .map_err(|_| "level generator thread panicked".to_owned())??;
                self.start_run(world, None);
                Ok(())
            }
            other => {
                self.pending = other;
                Err("start_cpu_run requires a bounded --level pending world".to_owned())
            }
        }
    }

    /// The streamed run, its world's build joined first when it is still on its thread.
    pub(crate) fn start_streamed_run(&mut self, pending: Pending) {
        let boxed = match pending {
            Pending::Stream(boxed) => boxed,
            Pending::StreamBuilding(build) => {
                match build
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e))
                {
                    Ok(boxed) => boxed,
                    Err(e) => {
                        self.failure.set(e);
                        return;
                    }
                }
            }
            Pending::Level(_) | Pending::Failed => return,
        };
        let (world, streamer, workers, images) = *boxed;
        self.start_run(world, Some((streamer, workers, images)));
    }
    /// Draws one non-blocking loading frame while a background `Pending::StreamBuilding`
    /// thread builds the world source (ADR-0150).
    fn draw_building_world_frame(
        &mut self,
        gpu: &Gpu,
        surface: &wgpu::TextureView,
        began: Instant,
    ) {
        let screen = self.splash.get_or_insert_with(|| {
            LoadingScreen::new(&gpu.device, &gpu.queue, gpu.surface_format, HUD_SCALE)
        });
        let title = format!("loading {}", scene_title(&self.args));
        let seconds = ms_since(began) as f32 * 1e-3;
        draw_view(
            gpu,
            surface,
            screen,
            &LoadingView {
                title: &title,
                stage: "building the world",
                detail: "",
                progress: 0.0,
                seconds,
                alpha: 1.0,
            },
        );
        let sleep_ms = self.args.loading.slice_ms.clamp(1.0, 16.0) as u64;
        std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
    }

    /// Opens the session's device-scoped pipeline cache once per device (before splash or
    /// `Run::init` creates any compute or render pipeline).
    fn ensure_pipeline_cache(&mut self, gpu: &Gpu) {
        if self.pipeline_cache.is_none() {
            self.pipeline_cache = Some(Arc::new(crate::pipeline_cache::SessionCache::open(
                &gpu.adapter,
                &gpu.device,
            )));
        }
    }
}

impl App for Flythrough {
    fn device_request(&mut self, adapter: &wgpu::Adapter) -> (wgpu::Features, wgpu::Limits) {
        match self.pending.take() {
            Some(Pending::Level(g)) => {
                match g.join().unwrap_or_else(|e| std::panic::resume_unwind(e)) {
                    Ok(world) => self.start_run(world, None),
                    Err(e) => {
                        self.failure.set(e);
                        return (wgpu::Features::empty(), wgpu::Limits::default());
                    }
                }
            }
            Some(Pending::Failed) => {
                return (wgpu::Features::empty(), wgpu::Limits::default());
            }
            Some(streamed) => {
                // A streamed world's limits do not read its content: its run is built in
                // `init`, after the device and the first loading frame.
                self.pending = Some(streamed);
                return crate::run::device_request_for(adapter, STREAM_POOL_BYTES);
            }
            None => {}
        }
        match self.run.as_mut() {
            Some(run) => run.device_request(adapter),
            None => (wgpu::Features::empty(), wgpu::Limits::default()),
        }
    }

    /// The first frame, before the world's run is built: a static loading frame (the
    /// background, the scene's name, an empty bar) when the loading screen is on.
    fn splash(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) -> bool {
        self.ensure_pipeline_cache(gpu);
        if !self.args.loading.screen_on(self.args.headless) || self.failure.is_some() {
            return false;
        }
        let mut screen = LoadingScreen::new(&gpu.device, &gpu.queue, gpu.surface_format, HUD_SCALE);
        let title = format!("loading {}", scene_title(&self.args));
        draw_view(
            gpu,
            surface,
            &mut screen,
            &LoadingView {
                title: &title,
                stage: "starting",
                detail: "",
                progress: 0.0,
                seconds: 0.0,
                alpha: 1.0,
            },
        );
        self.splash = Some(screen);
        true
    }

    fn init(&mut self, gpu: &Gpu) {
        self.ensure_pipeline_cache(gpu);
        if self.args.headless {
            let info = gpu.adapter.get_info();
            println!(
                "headless on {} ({})",
                info.name,
                svet_app::backend_label(info.backend)
            );
        }
        if self.args.loading.screen_on(self.args.headless)
            && matches!(self.pending, Some(Pending::StreamBuilding(ref h)) if !h.is_finished())
        {
            // Poll `Pending::StreamBuilding` behind loading frames in `App::frame` instead of
            // blocking the main UI thread on `handle.join()` (ADR-0150).
            self.pending_began = Some(now());
            return;
        }
        if let Some(pending) = self.pending.take() {
            self.start_streamed_run(pending);
        }
        if let Some(run) = self.run.as_mut() {
            run.pipeline_cache = self.pipeline_cache.clone();
            run.init(gpu, self.splash.take());
        }
    }

    fn resized(&mut self, gpu: &Gpu) {
        if let Some(run) = self.run.as_mut() {
            run.resized(gpu);
        }
    }

    fn poll(&mut self, input: &mut Input) {
        let Some(pad) = self.pad.as_mut() else {
            return;
        };
        for line in pad.poll(input) {
            println!("{line}");
        }
        if let Some(run) = self.run.as_mut() {
            pad.write_row(run.hud.stats.pad.get_or_insert_with(Default::default));
        }
    }

    fn shell_times(&mut self, times: ShellTimes) {
        #[cfg(feature = "flight-trace")]
        if let Some(run) = self.run.as_mut() {
            run.hud.run.slow.shell = times;
        }
        #[cfg(not(feature = "flight-trace"))]
        let _ = times;
    }

    fn cursor(&self) -> svet_app::Cursor {
        if self.run.as_ref().is_some_and(Run::wants_free_cursor) {
            svet_app::Cursor::Free
        } else {
            svet_app::Cursor::Grabbed
        }
    }

    fn frame(&mut self, gpu: &Gpu, input: &Input, dt: f32, surface: &wgpu::TextureView) -> Flow {
        if self.failure.is_some() {
            return Flow::Exit;
        }
        if matches!(self.pending, Some(Pending::StreamBuilding(_))) {
            if input.pressed(svet_app::KeyCode::Escape) {
                return Flow::Exit;
            }
            let ready = matches!(
                self.pending,
                Some(Pending::StreamBuilding(ref h)) if h.is_finished()
            );
            if !ready {
                let began = *self.pending_began.get_or_insert_with(now);
                self.draw_building_world_frame(gpu, surface, began);
                return Flow::Continue;
            }
            if let Some(pending) = self.pending.take() {
                self.start_streamed_run(pending);
            }
            if self.failure.is_some() {
                return Flow::Exit;
            }
            if let Some(run) = self.run.as_mut() {
                run.pipeline_cache = self.pipeline_cache.clone();
                run.init(gpu, self.splash.take());
            }
        }
        if self.pending_switch.is_some() {
            if input.pressed(svet_app::KeyCode::Escape) {
                return Flow::Exit;
            }
            let ready = self
                .pending_switch
                .as_ref()
                .is_some_and(|p| p.build.is_finished());
            if !ready {
                let began = self.pending_switch.as_ref().map_or_else(now, |p| p.began);
                self.draw_building_world_frame(gpu, surface, began);
                return Flow::Continue;
            }
            if let Some(ps) = self.pending_switch.take() {
                let screen = self.splash.take();
                self.start_streamed_run(Pending::StreamBuilding(ps.build));
                if self.failure.is_some() {
                    return Flow::Exit;
                }
                self.finish_switch(
                    gpu, ps.gfx, screen, ps.clock, ps.menu, ps.notice, ps.from, ps.frame, ps.retree,
                );
            }
        }
        if let Some((args, retree)) = self.switching.take() {
            self.switch_source(gpu, args, retree);
            if self.failure.is_some() {
                return Flow::Exit;
            }
        }
        let flow = match self.run.as_mut() {
            Some(run) => run.frame(gpu, input, dt, surface),
            None => Flow::Exit,
        };
        if flow == Flow::Continue && self.run.as_ref().is_some_and(|r| r.switch || r.retree) {
            self.begin_switch(gpu, surface);
        }
        flow
    }
}

/// The session's start, which [`mark`]'s lines are timed from.
pub fn start_clock() -> Instant {
    let start = now();
    MARK_START.get_or_init(|| start);
    start
}

/// A binary's `main` over the fly-through's flags, `name` in its messages: the log, the flags,
/// the print-and-exit flags (`--help`, `--keys`, `--library`, `--settings`, `--check-args`),
/// the profiler's session, then `run` of the app; exits 2 on a flag error and 1 on a failed
/// session. The fly-through's and the editor's (ADR-0115).
pub fn main_as(name: &str, run: impl FnOnce(Flythrough) -> Result<(), String>) {
    // The fly-through's own lines and the shell's teardown trace show by default; RUST_LOG
    // overrides.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("error,svet_app=info,flythrough=info"),
    )
    .init();
    let start = start_clock();
    let args = match crate::cli::parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{name}: {e}");
            std::process::exit(2);
        }
    };
    let config_label = args.config_target.label();
    for line in crate::hud::notice::config_warnings_stderr(&config_label, &args.config_warnings) {
        eprintln!("{name}: {line}");
    }
    if args.help {
        print!("{}", crate::cli::help());
        return;
    }
    if args.keys {
        print!("{}", crate::hud::menu::keys_text(&args));
        return;
    }
    if args.library {
        match crate::entities::library::try_library_text(&args) {
            Ok(text) => {
                print!("{text}");
                return;
            }
            Err(e) => {
                eprintln!("{name}: {e}");
                std::process::exit(1);
            }
        }
    }
    if args.settings {
        print!("{}", crate::cli::settings_text(&args));
        return;
    }
    if args.check_args {
        println!("{name}: arguments ok");
        return;
    }
    // Under `profiler-tracy`, Tracy's client runs before any scope (its macros expect one) and
    // before any thread is spawned; reading the flags runs neither.
    crate::profiler::tracy::start(args.profiler_tracy_sampling);
    if let Some(path) = &args.model
        && let Err(e) = crate::viewer::Viewer::open(path, args.clip.clone())
    {
        eprintln!("{name}: {e}");
        std::process::exit(2);
    }
    let profiler = crate::profiler::Session::start(args.profiler_dump(), args.profiler_export());
    let result = crate::setup::flythrough(start, args).and_then(run);
    profiler.finish();
    log::info!("teardown: done, exiting the process");
    if let Err(e) = result {
        eprintln!("{name}: {e}");
        std::process::exit(1);
    }
}

/// Runs `app` in a window, or on an offscreen target with no window under `--headless`, at
/// `--render`'s size, else the profile's hint (1280 x 720 without one), and gives the
/// session's outcome.
pub fn run(app: Flythrough) -> Result<(), String> {
    run_as(app, "flythrough", |app| app)
}

/// [`run`] of the app `wrap` builds around `app` (the editor's window around the fly-through,
/// ADR-0115), the window titled `title`: the same size, adapter, pacing and outcome.
pub fn run_as<A: App>(
    app: Flythrough,
    title: &str,
    wrap: impl FnOnce(Flythrough) -> A,
) -> Result<(), String> {
    let size = app.args.surface_size();
    let failure = app.failure.clone();
    let headless = app.args.headless;
    let adapter = app.args.adapter.clone();
    let config = svet_app::ShellConfig {
        start: Some(app.start),
        title: title.to_owned(),
        ..shell_config(&app.args, size, app.args.pace)
    };
    let app = wrap(app);
    if headless {
        // On the high-performance adapter, or with `--adapter` the first whose name contains
        // its substring, and an offscreen target in place of the surface.
        let config = svet_app::HeadlessConfig {
            size,
            adapter,
            ..svet_app::HeadlessConfig::default()
        };
        svet_app::run_headless(app, config)
            .map_err(|e| e.to_string())
            .and_then(|()| session_outcome(&failure))
    } else {
        svet_app::run(config, app)
            .map_err(|e| e.to_string())
            .and_then(|()| session_outcome(&failure))
    }
}

/// `Err` with the session's failure, if one was recorded; the headless runner's and the
/// windowed shell's result once their teardown is done.
pub(crate) fn session_outcome(failure: &Failure) -> Result<(), String> {
    failure.take().map_or(Ok(()), Err)
}

fn register_vox_ops(net: &mut Net, vox_ops: &Option<crate::structures::VoxOps>) {
    for p in vox_ops.iter().flat_map(|v| &v.prefabs) {
        // A scene's prefab named twice registers once; a collision is a 64-bit accident,
        // printed: the stamps that name the id stamp the prefab registered under it first.
        if let Err(e) = net
            .server
            .register_prefab(p.clone())
            .and_then(|_| net.client.register_prefab(p.clone()))
        {
            println!("vox op: {e}");
        }
    }
}

fn init_walk(args: &Args, world: &World, camera: &Camera) -> Option<Walk> {
    if !args.walk {
        return None;
    }
    let w = Walk::at_camera(world, camera);
    if w.is_none() {
        println!("walk: no room for the body at the spawn; flying");
    }
    w
}
