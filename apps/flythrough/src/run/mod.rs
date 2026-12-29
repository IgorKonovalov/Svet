//! The running fly-through once the world exists: [`Run`] holds the world, its server and
//! client, the streamer, the GPU objects and the HUD, and its methods are spread over this
//! module's children by topic (the frame in `frame`, keys in `keys`, edits in `edit`, the
//! loading screen and pre-roll in `loading`, the bake queue's per-frame line in `queue`, and
//! so on). This file builds the GPU side: the device request, the recipe the GPU objects are
//! built from ([`GfxPlan`], [`build_gfx`]), the mirror's reservation and the upscaler, and
//! the start-up timing lines. [`Run`]'s `Drop` tears the session down in a fixed order: the
//! `--save` file, the server and client, the streamer's workers, the GPU objects, then the
//! world.

use crate::app::ms_since;
use crate::audio::{Audio, RoomProbe};
use crate::autopilot::Autopilot;
use crate::castle;
use crate::cli::Args;
use crate::edits::{Coarse, Failure, Net};
use crate::fly::{Fly, Walk};
use crate::hud::{self};
use crate::now;
use crate::path::PathPlayer;
use crate::report::Recorder;
use crate::run::hud_feed::{HUD_SCALE, Hud, Samples};
use crate::run::queue::QueueRun;
use crate::setup::Gfx;
use crate::streaming::{STREAM_POOL_BYTES, Stream};
use crate::{ScrollSteps, chunk_ram, level_mirror_budget, mips_ram};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use svet_app::{Flow, Gpu};
use svet_render::{
    Camera, FRAME_PASSES, Frame, GpuWorld, GpuWorldConfig, HudOverlay, LightSettings, MirrorWindow,
    PassTimer, Presenter,
    loading::LoadingScreen,
    settings::{Lighting, LodSettings, RenderScale, UpscalerKind},
    wgpu,
};
use svet_world::{MaterialTable, VoxelCoord, World};

pub(crate) mod edit;
pub(crate) mod far;
#[cfg(feature = "flight-trace")]
pub(crate) mod flight_trace;
pub(crate) mod frame;
pub(crate) mod frame_prepare;
pub(crate) mod hold;
pub(crate) mod hud_feed;
pub(crate) mod hud_lines;
pub(crate) mod hud_notes;
pub(crate) mod hud_state;
pub(crate) mod keys;
pub(crate) mod loading;
pub(crate) mod pilot;
pub(crate) mod placement;
pub(crate) mod profile;
pub(crate) mod profiler_ctl;
pub(crate) mod queue;
pub(crate) mod settle;
#[cfg(feature = "flight-trace")]
pub(crate) mod slow_frames;
pub(crate) mod still;
pub(crate) mod switch;
pub(crate) mod tables;
pub(crate) mod tour;
pub(crate) mod window;

/// The running fly-through, once the world exists.
pub(crate) struct Run {
    pub(crate) start: Instant,
    /// Set by every error path that ends the session; see [`Failure`].
    pub(crate) failure: Failure,
    /// How `--settled-start` ended: `settled`, `far unsettled` (`--settle-far` stopped
    /// waiting for a stalled far field) or `failed`; `None` without a settle. The run
    /// report's `settle`.
    pub(crate) settle_end: Option<&'static str>,
    /// Offline path take state (`--take DIR`, ADR-0120); `None` without `--take`.
    pub(crate) take: Option<settle::TakeRun>,
    /// The server's world, which the shared client, the mirror and the queries read.
    pub(crate) world: Arc<World>,
    /// The rows the ore's pulse scales each frame: the world's ore kinds (`cave::OreKinds::three`
    /// over its table, else the one ore row); the table is fixed once the world exists.
    pub(crate) pulse_ids: [svet_world::MaterialId; 3],
    /// `None` only while dropping.
    pub(crate) net: Option<Net>,
    /// The voxel the camera starts in; the mirror uploads nearest it first.
    pub(crate) spawn: VoxelCoord,
    pub(crate) args: Args,
    pub(crate) fly: Fly,
    pub(crate) light: LightSettings,
    /// Every mode a key toggles (`toggles::TOGGLES`) and the banner naming them; the frame
    /// takes the lighting, the look, the cutaway and the upscaler from them at the start of
    /// each frame (`F10`'s upscaler needs the device).
    pub(crate) modes: hud::Modes,
    /// `F10` changed the upscaler: applied at the next frame.
    pub(crate) upscaler_changed: bool,
    /// `Z` changed the sharpening: applied at the next frame.
    pub(crate) sharpen_changed: bool,
    /// The scene's banner row (`castle gate`) and when it was last shown, by the frame loop's
    /// clock; `None` without one.
    pub(crate) scene: Option<(String, f64)>,
    /// `--castle`'s current shot, which `I` advances; `None` without the castle.
    pub(crate) castle_shot: Option<castle::CastleShot>,
    /// `--pose`'s banner row (`pose vein`) and the camera it starts at: the row shows until
    /// the camera first moves.
    pub(crate) pose: Option<(String, Camera)>,
    /// Scroll banked toward the next dig-radius step.
    pub(crate) scroll: ScrollSteps,
    /// `L2` and `R2` held, for their press edges.
    pub(crate) triggers: [bool; 2],
    pub(crate) bench_runs: u64,
    /// The server's tick at `TICK_HZ`, fed each frame's time (a headless frame feeds one
    /// period, so a headless run ticks once a frame).
    pub(crate) tick_step: svet_runtime::tick::FixedStep,
    /// `pause`, `play` and `step` (the inspect protocol) on the tick and the clock.
    pub(crate) held: hold::Held,
    pub(crate) frame: u32,
    pub(crate) gfx: Option<Gfx>,
    pub(crate) samples: Option<Samples>,
    /// Whether the far field is placed in the mirror (`--far-field`).
    pub(crate) far_placed: bool,
    /// Per-frame far-field state: applied on/off flag, live switch distances and first fill.
    pub(crate) far_step: svet_runtime::far::FarStep,
    /// Per-frame toroidal heightfield far-skirt controller (`ADR-0142`, `Plan 0202`).
    pub(crate) far_skirt_step: svet_runtime::far::FarSkirtStep,
    pub(crate) stream: Option<Stream>,
    pub(crate) pilot: Option<Autopilot>,
    /// Walk mode's body, `None` in fly mode.
    pub(crate) walk: Option<Walk>,
    pub(crate) coarse: Option<Coarse>,
    pub(crate) hud: Hud,
    pub(crate) audio: Option<Audio>,
    /// `--room-line` without an output device.
    pub(crate) room_probe: Option<RoomProbe>,
    /// When the exposure line was last checked for printing (ms since the start) and its EV.
    pub(crate) exposure_print: Option<(f64, f32)>,
    /// The live queue's readings.
    pub(crate) queue: QueueRun,
    /// `--path`'s player and the frame times its report reads.
    pub(crate) player: Option<PathPlayer>,
    pub(crate) recorder: Option<Recorder>,
    /// The adapter the device was created on, for the report.
    pub(crate) adapter: Option<wgpu::AdapterInfo>,
    /// The surface's format and colour space, for the report.
    pub(crate) surface: Option<(wgpu::TextureFormat, Option<wgpu::SurfaceColorSpace>)>,
    /// `--tester`'s help panel (`F1`) is shown.
    pub(crate) help: bool,
    /// The material file, read again once a second (`crate::materials`); `None` for the
    /// built-in copy.
    pub(crate) materials: Option<crate::materials::Watch>,
    /// `--watch-shaders`: the WGSL modules polled for a change (`crate::shaders`).
    pub(crate) shaders: Option<crate::shaders::ShaderWatch>,
    /// `--inspect`: the inspector's server (`crate::inspect`), carried across a source switch.
    pub(crate) inspect: Option<crate::inspect::Server>,
    /// `--vox-op`'s ops, until they are submitted.
    pub(crate) vox_ops: Option<crate::structures::VoxOps>,
    /// A structure placed from the belt, until the tick that applies its ops says the notice.
    pub(crate) structure_placed: Option<PlacedNotice>,
    /// Placed structures tracked for `next stage`, `reveal` and `demolish` (Plan 0084 Phase 3).
    pub(crate) staged_structures: Vec<crate::structures::StagedStructure>,
    /// Pending slab-by-slab op batches (`reveal` / `demolish`), popped one batch per server tick.
    pub(crate) staged_queue: std::collections::VecDeque<Vec<svet_world::Op>>,
    /// Whether `demolish` detached rigid bodies that need `Op::BodyStep` ticks to fall.
    pub(crate) staged_body_steps: bool,
    /// Sequence numbers of ops submitted directly via `net.server.submit` (outside `DigLogic`),
    /// kept out of `DigLogic`'s per-tick `pair_op` index table (Plan 0084).
    pub(crate) direct_seqs: std::collections::BTreeSet<u32>,
    /// The menu (`Tab`, `F1`); never opened under `--tester`.
    pub(crate) menu: crate::hud::menu::Menu,
    /// The last line an action said (`Run::say`) and when (the run's clock, ms): the menu's
    /// notice row, for `hud::BANNER_MS`.
    pub(crate) notice: Option<(String, f64)>,
    /// When (the run's clock, ms) a first `Esc` with the menu closed and placement off asked
    /// before quitting: a second within [`QUIT_ASK_MS`] ends the run, any other key or the
    /// timeout drops the question (`Run::key_step`).
    pub(crate) quit_asked: Option<f64>,
    /// The menu's `source` entry or `--switch-at` asked for the next world source: the app rebuilds the run
    /// after this frame (`run::switch`).
    pub(crate) switch: bool,
    /// The arguments an `open` asked the next run for (`crate::inspect::files`); taken by the
    /// switch in place of the next source's.
    pub(crate) opened: Option<Args>,
    /// The menu's `trees` entry asked for the outdoor hills' next `--trees`: the app rebuilds the run after
    /// this frame through the switch's path (`run::switch`).
    pub(crate) retree: bool,
    /// Start-up still stepping behind loading frames; `None` once the first world frame may
    /// draw.
    pub(crate) loading: Option<loading::Loading>,
    /// `--flight-trace` or `--exit-after`'s state, from the first drawn frame.
    #[cfg(feature = "flight-trace")]
    pub(crate) flight: Option<flight_trace::FlightTrace>,
    /// Previous frame's camera pose and consecutive still frames, for idle settle checks.
    pub(crate) prev_camera: Option<Camera>,
    pub(crate) still_frames: u32,
    /// Monotonic generation bumped on settings, hierarchy, or placement mutations (ADR-0124).
    pub(crate) state_gen: u64,
    /// Active single-specimen live staging state (`specimen` inspect verbs, ADR-0141).
    pub(crate) specimen_stage: Option<crate::specimens::SpecimenStage>,
    /// Embedded inside an editor shell (ADR-0124): skips bitmap HUD, meter, and in-engine menu.
    pub(crate) embedded: bool,
    /// Last known physical viewport size in pixels, used for pointer hit-testing.
    pub(crate) last_size: [u32; 2],
    /// Device-scoped `ShaderCache` session handle shared with `Flythrough` (ADR-0150).
    pub(crate) pipeline_cache: Option<Arc<crate::pipeline_cache::SessionCache>>,
}

/// The features and limits the fly-through asks of `adapter` for a brick pool of
/// `pool_bytes`: the timestamp queries where offered, and the limits of a mirror budgeted at
/// `pool_bytes` ([`GpuWorldConfig::limits`]).
pub(crate) fn device_request_for(
    adapter: &wgpu::Adapter,
    pool_bytes: u64,
) -> (wgpu::Features, wgpu::Limits) {
    // An adapter below the shaders' floor: name the limit, then request the floor, which the
    // device request refuses on the same limit and the shell reports as a setup error.
    let mirror = GpuWorldConfig {
        budget_bytes: pool_bytes,
        ..GpuWorldConfig::default()
    };
    let limits = mirror.limits(adapter).unwrap_or_else(|e| {
        eprintln!("flythrough: {e}");
        *e.requested
    });
    (
        (adapter.features() & wgpu::Features::TIMESTAMP_QUERY)
            | svet_render::ShaderCache::wanted_features(adapter),
        limits,
    )
}

/// What [`build_gfx`] builds the run's GPU objects from: read from the run on the main thread,
/// so the build itself needs only the device and the queue.
pub(crate) struct GfxPlan {
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) output: [u32; 2],
    pub(crate) internal: [u32; 2],
    /// The scale `internal` is of `output`.
    pub(crate) scale: RenderScale,
    pub(crate) kind: UpscalerKind,
    pub(crate) probe_spacing: u32,
    pub(crate) lighting: Lighting,
    pub(crate) mark_colors: [[f32; 3]; 2],
    /// The streamed world's LOD rule; `None` on a level.
    pub(crate) lod: Option<LodSettings>,
    pub(crate) mirror: GpuWorldConfig,
    /// The level's mirror focus (the spawn); `None` on the streamed world.
    pub(crate) focus: Option<VoxelCoord>,
    /// The settings at start pick a light pass arm ([`Run::light_arms_at_start`]): the
    /// worker builds the arms' light pipelines too.
    pub(crate) arms: bool,
    /// The water/glossy reflection tier at start: [`svet_render::settings::WaterReflection::FullTrace`]
    /// (`Profile::Rich`) pre-warms `P_LIGHT_RICH*` on the start-up worker so Frame 0 never
    /// stalls compiling them on the UI thread (ADR-0128).
    pub(crate) water_reflection: svet_render::settings::WaterReflection,
    /// Coastal surf foam, storm whitecap and beach swash multiplier at start (`ADR-0146`).
    pub(crate) water_foam: f32,
    /// Seabed caustics and submerged volumetric sun-shaft multiplier at start (`ADR-0146`).
    pub(crate) water_caustics: f32,
    /// Aerial perspective flag at start: combined with `volumetrics` to pre-warm froxel pipelines.
    pub(crate) aerial: bool,
    /// The 3D froxel volumetrics tier at start (`ADR-0133`): allocates froxel targets and
    /// pre-warms froxel pipelines on the start-up worker when active.
    pub(crate) volumetrics: svet_render::VolumetricQuality,
    /// Volumetric cloud quality tier at start (`ADR-0030`).
    pub(crate) clouds: svet_render::CloudQuality,
    /// Cosmetic weather quality tier at start (`ADR-0031`).
    pub(crate) weather: svet_render::WeatherQuality,
    /// Bloom chain settings at start (`ADR-0096`): pre-builds the bloom pipelines during
    /// `Stage::Build` so Frame 0 compiles zero bloom shaders.
    pub(crate) bloom: crate::cli::settings::BloomArgs,
    /// Whether to pre-build the corner FPS meter overlay in `build_gfx` (`!headless && !embedded`).
    pub(crate) prebuild_meter: bool,
    /// Active Frame-0 pass capabilities compiled in parallel by [`Frame::prepare_startup`]
    /// during start-up (ADR-0150).
    pub(crate) warmup: svet_render::FrameWarmup,
    /// The run's threads ([`crate::cli::Args::thread_plan`]): the start-up pipelines are created
    /// on its pipeline threads, and the bake lists on its listers.
    pub(crate) threads: svet_render::ThreadPlan,
}

impl GfxPlan {
    /// Expected `(non_arm_pipelines, arm_pipelines)` compiled by a fresh [`build_gfx`] with
    /// `entities = true`, used as the denominator for live `"done / total pipelines"` progress
    /// during `Stage::Build`.
    pub(crate) fn expected_pipeline_counts(&self) -> (u64, u64) {
        let mut total = 6u64; // Frame::with_threads: hit, temporal, variance, atrous, composite, exposure
        if matches!(self.kind, UpscalerKind::Fsr2(_)) {
            total += 9; // 8 FSR 2 + composite hdr
            if self.bloom.levels > 0 {
                total += 4; // 4 bloom passes
            }
        }
        total += 2; // Presenter + HudOverlay
        if self.prebuild_meter {
            total += 1;
        }
        let w = self.warmup;
        total += 1; // bare active light variant
        if w.entities {
            total += 2; // hit entities + entity active light variant
        }
        if w.steps_view {
            total += 2; // hit counting + light counting
        }
        if w.count_store {
            total += 1; // temporal counting
        }
        if w.probes || self.lighting.lamp {
            total += 3; // gather, probe_trace, probe_blend
        }
        if w.sky {
            total += 5; // 4 sky LUTs + sky aerial
        }
        if w.clouds && self.clouds != svet_render::CloudQuality::Off {
            total += 7; // 7 cloud passes
        }
        if w.far_field {
            total += if w.steps_view { 6 } else { 4 }; // far sun (2) + far raster (2 or 4)
        }
        if w.far_skirt {
            total += 1; // far skirt
        }
        if w.has_liquid {
            total += 3; // liquid + water bathy + water wave
        }
        if w.froxels && self.volumetrics != svet_render::VolumetricQuality::Off {
            total += 3; // froxel depth/scatter/integrate
        }
        if w.weather && self.weather != svet_render::WeatherQuality::Off {
            total += 5; // 3 fall map + precip + lightning
        }
        total += 1; // prepare_bake
        let arms = if self.arms { 2 } else { 0 };
        (total, arms)
    }
}

#[cfg(test)]
impl GfxPlan {
    /// Whether this start-up plan pre-warms `Profile::Rich`'s `P_LIGHT_RICH*` pipelines inside
    /// [`build_gfx`] (`WaterReflection::FullTrace`).
    pub(crate) fn prewarms_rich_light(&self) -> bool {
        self.water_reflection == svet_render::settings::WaterReflection::FullTrace
    }
}

/// A belt placement's notice before its tick: its words (`placed chapel 4.8 x 3.2 x 4.0 m`) and
/// the sequence numbers of the ops it submitted, whose `Applied` and `Refused` events the tick
/// counts.
#[derive(Clone, Debug)]
pub(crate) struct PlacedNotice {
    pub(crate) words: String,
    pub(crate) seqs: Vec<u32>,
}

/// How long (ms) the first `Esc` waits for the second before the question drops.
pub(crate) const QUIT_ASK_MS: f64 = 2000.0;
/// The banner row while a first `Esc` waits for the second.
pub(crate) const QUIT_ASK_WORDS: &str = "Esc again to quit";

/// Units of [`build_gfx`]'s progress, from the stages' times read on the RTX 3080 Laptop with
/// the driver compiling (`docs/plans/logs/0075.md`): the frame's creation about 6 s (its
/// compute pipelines), its settings about 0.6 s, the entity pipelines about 6 s.
pub(crate) const BUILD_UNITS: u64 = 21;
/// Units of the light pass arms' build ([`Frame::prepare_light_arms`]) beyond
/// [`BUILD_UNITS`], at the same 0.6 s a unit: 18.2 s read cold on the RTX 3080 Laptop
/// (`docs/plans/logs/0094.md`, window 94a's run 6).
pub(crate) const ARMS_UNITS: u64 = 30;
const FRAME_UNITS: u64 = 10;
const SETTINGS_UNITS: u64 = 1;

/// The run's GPU objects from `plan`: the frame and its settings, the mirror, the presenter,
/// the overlay and the timers, then, when `entities` (the loading screen's worker), the
/// entity pipelines ([`Frame::prepare_entities`]), the light bake's
/// ([`svet_render::LightStoreMut::prepare_bake`]) and, when `plan.arms`, the light pass arms'
/// ([`Frame::prepare_light_arms`]). Adds each part's units to `built` as it ends (of
/// [`BUILD_UNITS`], then [`ARMS_UNITS`] more); safe to run off the main thread (it touches nothing but the device and
/// the queue).
pub(crate) fn build_gfx(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    plan: GfxPlan,
    entities: bool,
    built: &AtomicU64,
) -> Gfx {
    let timer = PassTimer::with_passes(device, queue, FRAME_PASSES.len() as u32);
    let t = now();
    let mut frame = Frame::with_threads(device, queue, plan.internal, plan.output, plan.threads);
    println!("{}", start_up_line(&frame, FRAME_SET, 0, ms_since(t)));
    built.fetch_add(FRAME_UNITS, Ordering::Relaxed);
    set_plan(&mut frame, &plan);
    let mut mirror = reserve_mirror(device, queue, plan.mirror);
    if let Some(focus) = plan.focus {
        mirror.set_focus(focus);
    }
    let mut gfx = Gfx {
        mirror,
        frame,
        presenter: Presenter::new(device, plan.format),
        timer,
        hud: HudOverlay::new(device, queue, plan.format, HUD_SCALE),
        hud_timer: PassTimer::new(device, queue),
        meter: plan.prebuild_meter.then(|| {
            HudOverlay::new(
                device,
                queue,
                plan.format,
                crate::hud::fps_meter::METER_SCALE,
            )
        }),
        tables: None,
        thumb_tap: None,
    };
    built.fetch_add(SETTINGS_UNITS, Ordering::Relaxed);
    if entities {
        // Warm every active Frame-0 pass (entities, active profile light, sky, clouds,
        // far field/skirt, liquid, froxels, weather, probes, store counter) in parallel on the
        // start-up worker before Frame 0 renders on the UI thread (ADR-0150).
        timed_prepare(&gfx.frame, ENTITY_SET, || {
            gfx.frame
                .prepare_startup(plan.warmup, plan.threads.pipelines)
        });
        gfx.frame.light_mut().prepare_bake();
        built.store(BUILD_UNITS, Ordering::Relaxed);
        if plan.arms {
            // The arms picked at start are built here, under the loading stage's bar
            // (`run::loading::ARMS`), not by the first world frame.
            timed_prepare(&gfx.frame, ARMS_SET, || gfx.frame.prepare_light_arms());
            built.store(BUILD_UNITS + ARMS_UNITS, Ordering::Relaxed);
        }
    } else {
        built.store(BUILD_UNITS, Ordering::Relaxed);
    }
    gfx
}

/// The start-up builds' names in their `start-up:` lines.
pub(crate) const FRAME_SET: &str = "the frame's";
pub(crate) const ENTITY_SET: &str = "the entity set's";
pub(crate) const ARMS_SET: &str = "the light pass arms'";

/// The `start-up:` line of the build `what` that took `ms` of wall time: the frame's thread
/// count, then each pipeline it created (the frame's build times from index `from`) with
/// its own wall time, in build order:
/// `start-up: pipelines on 4 threads: the frame's 13 in 812 ms (hit 310, temporal 1205, ...)`.
pub(crate) fn start_up_line(frame: &Frame, what: &str, from: usize, ms: f64) -> String {
    let times = svet_render::debug::pipeline_build_times(frame);
    start_up_text(
        frame.build_threads(),
        what,
        &times[from.min(times.len())..],
        ms,
    )
}

/// [`start_up_line`]'s text from the thread count and the build's pipeline times.
pub(crate) fn start_up_text(threads: usize, what: &str, times: &[(&str, f64)], ms: f64) -> String {
    let each: Vec<String> = times
        .iter()
        .map(|(label, ms)| format!("{label} {ms:.0}"))
        .collect();
    format!(
        "start-up: pipelines on {threads} thread{}: {what} {} in {ms:.0} ms ({})",
        if threads == 1 { "" } else { "s" },
        times.len(),
        each.join(", ")
    )
}

/// Runs the start-up build `build` on `frame` and prints its `start-up:` line as `what`.
pub(crate) fn timed_prepare(frame: &Frame, what: &str, build: impl FnOnce()) {
    let from = svet_render::debug::pipeline_build_times(frame).len();
    let t = now();
    build();
    println!("{}", start_up_line(frame, what, from, ms_since(t)));
}

/// `plan`'s settings on `frame`: the probe spacing, the upscaler (FSR 2's sharpening in its
/// settings), bloom levels, the lighting, and the LOD rule (the default on a level).
pub(crate) fn set_plan(frame: &mut Frame, plan: &GfxPlan) {
    crate::setup::apply_to(frame, |s| {
        s.probe_spacing = plan.probe_spacing;
        set_upscaler(s, plan.kind, plan.scale);
        s.bloom_levels = plan.bloom.levels;
        s.bloom_threshold = plan.bloom.threshold;
        s.bloom_knee = plan.bloom.knee;
        s.bloom_strength = plan.bloom.strength;
        s.lighting = plan.lighting;
        s.aerial = plan.aerial;
        s.water_reflection = plan.water_reflection;
        s.water_foam = plan.water_foam;
        s.water_caustics = plan.water_caustics;
        s.volumetrics = plan.volumetrics;
        s.clouds = plan.clouds;
        s.weather = plan.weather;
        s.lod = plan.lod.unwrap_or_default();
        s.mark_colors = plan.mark_colors;
    });
}

/// `kind` and `scale` into `s`: the upscaler, FSR 2's settings when it runs, and the scale.
pub(crate) fn set_upscaler(
    s: &mut svet_render::RenderSettings,
    kind: UpscalerKind,
    scale: RenderScale,
) {
    s.upscaler = svet_render::settings::UpscalerChoice::of(&kind);
    if let UpscalerKind::Fsr2(f) = kind {
        s.fsr2 = f;
    }
    s.scale = scale;
}

/// A mirror under `cfg`. Prints what it reserved and how long creating its buffers took.
pub(crate) fn reserve_mirror(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cfg: GpuWorldConfig,
) -> GpuWorld {
    let t = now();
    let mirror = GpuWorld::with_config(device, queue, cfg);
    let ms = ms_since(t);
    let l = mirror.shard_layout();
    println!(
        "mirror: reserved {} B of a {} B budget ({} units over {} shards, {} records) in {ms:.1} ms",
        mirror.allocated_bytes(),
        cfg.budget_bytes,
        l.reserved_units,
        l.reserved_units.div_ceil(l.units_per_shard),
        l.reserved_records
    );
    mirror
}

/// Logs a teardown stage before and after it runs, like the shell's, so a hang at exit
/// names its stage.
pub(crate) fn teardown_stage(what: &str, f: impl FnOnce()) {
    log::info!("teardown: dropping the {what}");
    let t = now();
    f();
    log::info!("teardown: {what} dropped in {:.1} ms", ms_since(t));
}

/// [`Run::pulse_ids`] of `world`: the dim, ore and beacon rows when its table holds the kinds'
/// rows, else the ore row three times.
pub(crate) fn pulse_ids(world: &World) -> [svet_world::MaterialId; 3] {
    crate::cave::OreKinds::three(&world.materials())
        .unwrap_or(crate::cave::OreKinds::ONE)
        .ids
}

impl Run {
    /// RAM held by resident chunks: full chunks' voxels and LOD-only chunks' mips.
    pub(crate) fn resident_ram(&self) -> u64 {
        let full: u64 = self
            .world
            .store()
            .coords()
            .into_iter()
            .filter_map(|c| self.world.store().get(c))
            .map(|c| chunk_ram(&c.read().unwrap_or_else(std::sync::PoisonError::into_inner)))
            .sum();
        let lod: u64 = self
            .world
            .lod_coords()
            .into_iter()
            .filter_map(|c| self.world.lod(c))
            .map(|m| mips_ram(&m))
            .sum();
        full + lod
    }

    pub(crate) fn device_request(
        &mut self,
        adapter: &wgpu::Adapter,
    ) -> (wgpu::Features, wgpu::Limits) {
        let pool = if self.stream.is_some() {
            STREAM_POOL_BYTES
        } else {
            svet_render::MirrorBudget::for_world(&self.world).pool_bytes
        };
        device_request_for(adapter, pool)
    }

    /// Flushes fresh pipeline cache bytes atomically to disk when a cache session is open.
    pub(crate) fn flush_pipeline_cache(&self) {
        if let Some(cache) = self.pipeline_cache.as_ref() {
            cache.flush();
        }
    }

    /// Reads the device, then builds the frame and the mirror and starts loading. With the
    /// loading screen on, the build ([`build_gfx`], the entity pipelines included) runs on a
    /// worker thread and the frame loop draws loading frames with `splash` (the screen the
    /// first frame was drawn with, else a new one) until it hands the objects back; with it
    /// off, the build and the whole load run here.
    pub(crate) fn init(&mut self, gpu: &Gpu, splash: Option<LoadingScreen>) {
        self.adapter = Some(gpu.adapter.get_info());
        self.surface = Some((gpu.surface_format, gpu.surface_color_space));
        println!("device ready after {:.0} ms", ms_since(self.start));
        if let Some(rec) = self.recorder.as_mut() {
            rec.device_ms = Some(ms_since(self.start));
        }
        let plan = self.gfx_plan(gpu);
        println!("{}", self.modes.upscaler.line());
        println!("{}", self.modes.line());
        let screen = self.args.loading.screen_on(self.args.headless);
        if screen {
            let build = loading::Build::spawn(gpu, plan, self.pipeline_cache.clone());
            self.loading = Some(self.start_loading(gpu, splash, build));
            return;
        }
        self.gfx = Some(build_gfx(
            &gpu.device,
            &gpu.queue,
            plan,
            false,
            &AtomicU64::new(0),
        ));
        self.clamp_radii_to_mirror();
        let loading = self.start_loading_unscreened();
        self.load_all(gpu, loading);
    }

    /// Clamps the streamer's live `r_full` when the adapter's single-binding limit
    /// (`max_storage_buffer_binding_size`, e.g. lavapipe's `128 MiB` = `63,550` records)
    /// reserves fewer records than `r_full`'s ball (`chunks_in_ball(r_full + h)`). Leaves
    /// discrete adapters (`2 GiB` binding limit -> `>= 215,048` records) untouched at `32`.
    pub(crate) fn clamp_radii_to_mirror(&mut self) {
        use svet_runtime::streaming::{PRESSURE_HIGH, RadiusRule, pressure_radii};
        use svet_world::stream::chunks_in_ball;
        let (Some(stream), Some(gfx)) = (self.stream.as_mut(), self.gfx.as_mut()) else {
            return;
        };
        let reserved = u64::from(gfx.mirror.reserved_records());
        let cur = stream.streamer.config().residency;
        if chunks_in_ball(cur.r_lod.max(cur.r_full) + cur.hysteresis) <= reserved {
            return;
        }
        let target_cap = (reserved as f64 * f64::from(PRESSURE_HIGH)) as u64;
        let floor = svet_runtime::streaming::R_FULL_FLOOR.min(cur.r_full);
        let mut r = cur.r_full;
        while r > floor && chunks_in_ball(r + cur.hysteresis) > target_cap {
            r -= 1;
        }
        let (r_full, r_lod) = pressure_radii(cur, r);
        let r_lod = r_lod.min(r_full);
        println!(
            "mirror: adapter binding caps records at {reserved}; clamping live r_full {} -> {r_full}",
            cur.r_full
        );
        stream.streamer.set_radii(r_full, r_lod);
        stream.rule = RadiusRule::new(stream.streamer.config().residency);
        crate::setup::apply_to(&mut gfx.frame, |s| s.lod = LodSettings { r_full });
    }

    /// What [`build_gfx`] builds the run's GPU objects from, read from the run and the device.
    fn gfx_plan(&self, gpu: &Gpu) -> GfxPlan {
        self.gfx_plan_for(gpu.surface_format, gpu.size)
    }

    /// Pure-CPU [`GfxPlan`] construction for `(format, surface_size)` from the run's live
    /// [`svet_render::RenderSettings`], shared by [`Run::gfx_plan`] and CPU tests.
    pub(crate) fn gfx_plan_for(&self, format: wgpu::TextureFormat, size: [u32; 2]) -> GfxPlan {
        let settings = self.live_settings();
        let output = self.args.output_size(size);
        let (kind, scale) = self.args.upscaler_settings(self.modes.upscaler.mode);
        let streamed = self.stream.is_some();
        let mirror = if streamed {
            GpuWorldConfig {
                sync_budget_bytes: settings.build.sync_budget_bytes,
                sync_budget_time: settings.build.sync_budget_time,
                record_chunks: settings.build.record_chunks,
                light_samples: settings.build.light_samples,
                light_chunk_cap: settings.build.light_chunk_cap,
                light_sync_samples: settings.build.light_sync_samples,
                ..GpuWorldConfig::new(MirrorWindow::Follow {
                    side: crate::window_side(self.args.residency),
                })
            }
        } else {
            GpuWorldConfig {
                sync_budget_bytes: settings.build.sync_budget_bytes,
                light_samples: settings.build.light_samples,
                light_chunk_cap: settings.build.light_chunk_cap,
                light_sync_samples: settings.build.light_sync_samples,
                ..GpuWorldConfig::new(MirrorWindow::Fixed(self.world.extent()))
            }
        };
        let far_field = self.args.far_draw && streamed;
        let far_skirt = far_field && self.modes.sky;
        let clouds = self.modes.sky
            && self.modes.clouds != svet_render::CloudQuality::Off
            && self
                .modes
                .cloud_modes
                .clouds_at(self.modes.sky, self.modes.clouds, 0.0)
                .is_some();
        let weather = self.modes.weather != svet_render::WeatherQuality::Off
            && (!self.modes.weather_modes.sim.is_clear()
                || !self
                    .modes
                    .weather_modes
                    .active_zones(
                        self.args.mode,
                        self.modes.weather,
                        self.fly.camera.position.to_array(),
                        self.modes.voxel_size,
                    )
                    .is_empty());
        let cave_mist = self.args.mode == crate::cli::RunMode::Cave
            && !self.modes.sky
            && self.modes.aerial
            && self
                .modes
                .media
                .mist
                .is_some_and(|(_, m)| m.density_per_km > 0.0);
        let froxels = self.modes.volumetrics != svet_render::VolumetricQuality::Off
            && (cave_mist
                || (weather && self.modes.weather_modes.sim.state().haze > 0.0)
                || (self.modes.sky && self.modes.aerial));
        let hud_stats = !self.embedded && !self.args.tester && self.hud.visible;
        let warmup = svet_render::FrameWarmup {
            entities: true,
            has_liquid: self.world.materials().has_liquid(),
            sky: self.modes.sky,
            clouds,
            far_field,
            far_skirt,
            froxels,
            weather,
            probes: settings.lighting.lamp,
            count_store: hud_stats || self.args.bake.pre_roll_drain.is_some(),
            steps_view: self.modes.look.view == svet_render::settings::ViewMode::Steps,
        };
        GfxPlan {
            format,
            output,
            internal: scale.internal(output),
            scale,
            kind,
            probe_spacing: settings.probe_spacing,
            lighting: settings.lighting,
            mark_colors: settings.mark_colors,
            lod: streamed.then_some(settings.lod),
            mirror: self.mirror_config(mirror),
            focus: (!streamed).then_some(self.spawn),
            arms: self.light_arms_at_start(),
            water_reflection: self.modes.water_reflection,
            water_foam: self.modes.water_foam,
            water_caustics: self.modes.water_caustics,
            aerial: self.modes.aerial,
            volumetrics: self.modes.volumetrics,
            clouds: self.modes.clouds,
            weather: self.modes.weather,
            bloom: self.modes.bloom,
            prebuild_meter: !self.args.headless && !self.embedded,
            warmup,
            threads: self.args.thread_plan(),
        }
    }

    /// Whether the settings at start pick `Profile::Rich`'s glossy reflection light pass
    /// (`WaterReflection::FullTrace`), pre-warmed during start-up ([`Frame::prepare_entities`]).
    #[cfg(test)]
    pub(crate) fn light_rich_at_start(&self) -> bool {
        self.modes.water_reflection == svet_render::settings::WaterReflection::FullTrace
    }

    /// Whether the settings at start pick a light pass arm (`--leaf-shadow absorb`,
    /// `--penumbra approach`), whose pipelines the loading stage then builds
    /// ([`Frame::prepare_light_arms`]); a pick at runtime builds them on its first frame.
    pub(crate) fn light_arms_at_start(&self) -> bool {
        self.args.light_arms_at_start()
    }

    /// The mirror's VRAM budget: `--mirror-budget`, else the level's from its content and
    /// extent, else the streamed default.
    pub(crate) fn mirror_budget(&self) -> u64 {
        self.args.mirror_budget.unwrap_or_else(|| {
            if self.stream.is_some() {
                self.args.stream_mirror_budget()
            } else {
                let chunks = self
                    .world
                    .extent()
                    .size()
                    .iter()
                    .map(|&v| v as u64)
                    .product();
                level_mirror_budget(&self.world, chunks)
            }
        })
    }

    /// `cfg` reserving [`Run::mirror_budget`] with the run's light radius, and the far field's
    /// share on top of that budget under `--far-field` ([`Run::far_config`]).
    pub(crate) fn mirror_config(&self, cfg: GpuWorldConfig) -> GpuWorldConfig {
        self.far_config(GpuWorldConfig {
            budget_bytes: self.mirror_budget(),
            light_radius: self.args.light.radius(),
            ..cfg
        })
    }

    /// Sizes the frame to the window (`gpu.size`) unless `--render` or the profile fixes it
    /// (`Args::output_size`). While the loading screen's worker holds the frame there is none
    /// to size: the hand-back sizes it.
    pub(crate) fn resized(&mut self, gpu: &Gpu) {
        let output = self.args.output_size(gpu.size);
        if let Some(gfx) = self.gfx.as_mut()
            && gfx.frame.output_size() != output
        {
            let (_, scale) = self.args.upscaler_settings(self.modes.upscaler.mode);
            gfx.frame.set_sizes(scale.internal(output), output);
        }
    }

    /// Ticks the server, then streams, syncs, marches and presents one frame begun at `t0`;
    /// `dt` is the frame interval the exposure adapts over in a window.
    /// Records a failed mirror sync as the session's failure and ends it.
    pub(crate) fn mirror_failed(&mut self, e: impl std::fmt::Display) -> Flow {
        self.failure.set(format!("mirror sync failed: {e}"));
        Flow::Exit
    }
}

impl Drop for Run {
    /// Writes the `--save` file, drops the server and client, stops and joins the streamer's
    /// workers, then drops the GPU mirror and passes, then the world (swapped for an empty
    /// one, whose drop is free; the server and client held the other references).
    fn drop(&mut self) {
        // The loading screen's worker, when the run ends before it handed the GPU objects
        // back (the window closed during the build): joined, so its objects drop in the
        // GPU stage below and the device outlives no build.
        if let Some(gfx) = self.loading.as_mut().and_then(loading::Loading::take_built) {
            self.gfx = Some(gfx);
        }
        self.save();
        self.hud.run.blocking_reads = self.gfx.as_ref().map(Gfx::blocking_reads);
        for line in self.queue.tally.summary() {
            println!("frames: {line}");
        }
        if let Some(line) = self.queue.split_line() {
            println!("frames: {line}");
        }
        #[cfg(feature = "flight-trace")]
        for line in self.flight_lines() {
            println!("{line}");
        }
        if let Some(line) = self.queue.fed.line() {
            println!("frames: queue fed: while in view waits {line}");
        }
        if let Some(line) = self.queue.cycles.line() {
            println!("frames: bake thread cycle: while in view waits {line}");
        }
        if let Some(g) = self.gfx.as_ref()
            && !g.frame.light().bake_snapshot_ms().is_empty()
        {
            println!(
                "frames: bake thread snapshot: {}",
                queue::snapshot_ms_text(g.frame.light().bake_snapshot_ms())
            );
        }
        if let Some(g) = self.gfx.as_ref() {
            if let Some(line) = queue::render_laps_line(g.frame.light().bake_render_laps()) {
                println!("frames: {line}");
            }
            for line in queue::dig_wait_lines(&self.queue.dig_frames)
                .into_iter()
                .chain(queue::dig_call_lines(&self.queue.dig_frames))
            {
                println!("frames: {line}");
            }
            if let Some(line) = queue::round_trip_line(&g.frame.light().bake_round_trip()) {
                println!("frames: {line}");
            }
            if let Some(line) = queue::bake_lists_line(&g.frame.light().bake_lists_applied()) {
                println!("frames: {line}");
            }
            if let Some(line) = queue::landings_line(self.queue.stats.as_ref()) {
                println!("frames: {line}");
            }
            if svet_render::debug::subvoxel_reserved_bytes(&g.frame) > 0 {
                let st = svet_render::debug::subvoxel_stats(&g.frame);
                println!(
                    "subvoxel: live_slots={} max_slots={} live_bytes={} reserved_bytes={} alloc_cursor={} overflow={}",
                    st.live_slots,
                    st.max_slots,
                    st.live_bytes,
                    st.reserved_bytes,
                    st.alloc_cursor,
                    st.overflow_count,
                );
            }
        }
        if let Some(line) = self.hud.run.line() {
            println!("{line}");
        }
        #[cfg(feature = "flight-trace")]
        for line in self.hud.run.slow.lines() {
            println!("{line}");
        }
        if let Some(s) = self.stream.as_ref() {
            let rss =
                crate::app::peak_rss_bytes().map_or_else(|| "n/a".to_owned(), |b| format!("{b} B"));
            println!(
                "{}; process peak RSS {rss}",
                s.tally.residency_line(&s.latency_ms)
            );
            println!(
                "{}",
                s.tally.images_line(
                    s.images.packing(),
                    s.images.stats(),
                    svet_render::ImageHook::DEFAULT_IMAGE_CAP_BYTES,
                    self.queue.stats.as_ref()
                )
            );
        }
        if self.queue.first_light.take().is_some() {
            println!(
                "first frame light: not read (no opening after the pre-roll by the run's end)"
            );
        }
        self.write_report();
        if self.args.spawn_hash || !self.args.switch_at.is_empty() {
            if self.args.spawn_hash_wait {
                switch::wait_for_stream(self.stream.as_mut());
            }
            println!("{}", switch::spawn_hash_line(&self.world, self.spawn));
        }
        if self.args.census {
            println!("{}", self.world.brick_census());
            println!("packed: {:?}", self.world.packed_stats());
        }
        // The server and client hold the world's other references and their logs; their
        // drop is cheap and is not a traced stage.
        drop(self.net.take());
        if let Some(stream) = self.stream.take() {
            teardown_stage("streamer", || drop(stream));
        }
        self.flush_pipeline_cache();
        if let Some(gfx) = self.gfx.take() {
            teardown_stage("GPU mirror and passes", || drop(gfx));
        }
        let world = std::mem::replace(&mut self.world, Arc::new(World::new(&MaterialTable::new())));
        teardown_stage("world", || drop(world));
    }
}

#[cfg(test)]
mod banner_tests;
#[cfg(test)]
mod hud_live_tests;
#[cfg(test)]
mod inert_tests;
#[cfg(test)]
mod menu_edit_tests;
#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod picker_belt_tests;
#[cfg(test)]
mod picker_tests;
#[cfg(test)]
mod structure_belt_tests;
#[cfg(test)]
mod structure_limit_tests;
#[cfg(test)]
mod structure_tests;
#[cfg(test)]
mod tests;
