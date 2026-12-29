//! The in-process source switch (the menu's `source` and `trees` entries, `--switch-at`): the run is torn down (its server and
//! logic, its stream and its world, and the GPU mirror) and the next `--source` value's run is
//! built as `--source NAME` with the run's other flags would start it, while the window, the
//! `Frame` (its pipelines, targets and LUTs) and the sky's clock are kept. The frame's
//! histories, exposure and entity mirror start afresh; the light store is emptied by the new
//! run's live queue at its pre-roll. Under the loading screen the frame that asked is followed
//! by a loading frame naming the next world, presented before the teardown and the world's
//! build block, and the new run loads behind loading frames as start-up does (ADR-0059).

use super::hud_feed::HUD_SCALE;
use super::loading::{draw_view, scene_title};
use super::{GfxPlan, Run, reserve_mirror, set_plan};
use crate::app::{Flythrough, Pending, mark, ms_since};
use crate::cli::{Args, SOURCES, next_source, parse_args_preserving};
use crate::outdoor::{GRASS, SOIL};
use crate::setup::{Gfx, build_world, load_logic, start_camera};
use crate::streaming::Stream;
use svet_app::Gpu;
use svet_render::{
    loading::{LoadingScreen, LoadingView},
    wgpu,
};
use svet_world::{ChunkCoord, VoxelCoord, World, layout::BRICK_VOXELS};

/// The flags of `argv` with every world-picking flag (`--source NAME`, `--level`) dropped and
/// `--source NAME` of `mode` appended.
pub(crate) fn argv_for(argv: &[String], mode: crate::cli::RunMode) -> Vec<String> {
    let mut out = Vec::with_capacity(argv.len() + 2);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--source" => {
                it.next();
            }
            "--level" => {}
            _ => out.push(a.clone()),
        }
    }
    out.push("--source".to_owned());
    out.push(mode.source_name().unwrap_or("cave").to_owned());
    out
}

/// The arguments of the first source after `args.mode` (in `--source`'s order) whose flags
/// parse beside the run's others; a source that refuses one prints why and the next is
/// tried. Under `--switch-to` that source alone is tried. `--frames` and `--switch-at` count
/// on from `frames_run`, the frames the run drew. `--eye` is the first source's pose, so the
/// next source starts at its own.
pub(crate) fn switched_args(args: &Args, frames_run: u32) -> Option<Args> {
    let mut mode = args.mode;
    let tries = if args.switch_to.is_some() {
        1
    } else {
        SOURCES.len() - 1
    };
    for _ in 0..tries {
        mode = args.switch_to.unwrap_or_else(|| next_source(mode));
        match parse_args_preserving(argv_for(&args.argv, mode), args) {
            Ok(mut a) => {
                a.eye = None;
                a.frames = args.frames.map(|n| n.saturating_sub(frames_run));
                a.spawn_hash |= !args.switch_at.is_empty();
                a.switch_at = args
                    .switch_at
                    .iter()
                    .filter(|&&f| f > frames_run)
                    .map(|f| f - frames_run)
                    .collect();
                a.still.at = count_on(&args.still.at, frames_run);
                return Some(a);
            }
            Err(e) => println!(
                "switch: source {} refused: {e}",
                mode.source_name().unwrap_or("?")
            ),
        }
    }
    None
}

/// `--still-at`'s frames still to come after `frames_run`, counted from the next run's first.
fn count_on(at: &[u32], frames_run: u32) -> Vec<u32> {
    at.iter()
        .filter(|&&f| f >= frames_run)
        .map(|f| f - frames_run)
        .collect()
}

/// The flags of `argv` with `--trees` dropped and `--trees NAME` of `trees` appended.
pub(crate) fn argv_with_trees(argv: &[String], trees: crate::trees::TreeDensity) -> Vec<String> {
    let mut out = Vec::with_capacity(argv.len() + 2);
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if a == "--trees" {
            it.next();
        } else {
            out.push(a.clone());
        }
    }
    out.push("--trees".to_owned());
    out.push(trees.name().to_owned());
    out
}

/// The run's arguments with the next `--trees` density, `--frames` and `--switch-at` counted
/// on from `frames_run` as [`switched_args`] does; `None` when they do not parse.
pub(crate) fn retreed_args(args: &Args, frames_run: u32) -> Option<Args> {
    let trees = args.outdoor.trees().next();
    match parse_args_preserving(argv_with_trees(&args.argv, trees), args) {
        Ok(mut a) => {
            a.frames = args.frames.map(|n| n.saturating_sub(frames_run));
            a.switch_at = args
                .switch_at
                .iter()
                .filter(|&&f| f > frames_run)
                .map(|f| f - frames_run)
                .collect();
            a.still.at = count_on(&args.still.at, frames_run);
            Some(a)
        }
        Err(e) => {
            println!("trees: {} refused: {e}", trees.name());
            None
        }
    }
}

/// The chunks within 2 of `spawn`'s chunk on each axis, in a fixed order.
fn spawn_block(spawn: VoxelCoord) -> Vec<ChunkCoord> {
    let c = spawn.chunk().0;
    let r = -2..=2;
    r.clone()
        .flat_map(|z| {
            r.clone()
                .flat_map(move |y| (-2..=2).map(move |x| [x, y, z]))
        })
        .map(|d| ChunkCoord([c[0] + d[0], c[1] + d[1], c[2] + d[2]]))
        .collect()
}

/// After the run's last frame, blocks in `Streamer::wait_idle` until no stream job is queued
/// or running, so the chunks around the spawn that the residency asked for are in the world
/// whatever the workers' pace; logs `mark: spawn hash: waited <ms> ms for the stream, <n>
/// chunks arrived (<f> full)`. The events' errors are printed as a frame prints them; the rest
/// are dropped: no frame follows, and the mirror, the bake queue and the streamer they would
/// feed are torn down next, while the chunks themselves are already in the world's store.
pub(crate) fn wait_for_stream(stream: Option<&mut Stream>) {
    let t = crate::now();
    let ev = stream.map(|s| s.streamer.wait_idle(&mut s.residency));
    let ms = ms_since(t);
    let (n, full) = ev.as_ref().map_or((0, 0), |ev| {
        let full = ev
            .loaded
            .iter()
            .filter(|(_, tier)| *tier == svet_world::stream::Tier::Full)
            .count();
        (ev.loaded.len(), full)
    });
    for e in ev.iter().flat_map(|ev| &ev.errors) {
        eprintln!("stream: {e:?}");
    }
    mark(format_args!(
        "spawn hash: waited {ms:.1} ms for the stream, {n} chunks arrived ({full} full)"
    ));
}

/// `spawn hash 0x... over 125 chunks around chunk [..], 0 voxels of ids 5 and 6`: the voxel
/// hash (`flythrough::chunks_hash`) of the chunks within 2 of `spawn`'s, and how many of their
/// voxels hold the outdoor rows' ids ([`GRASS`], [`SOIL`]); or how many are not resident.
pub(crate) fn spawn_hash_line(world: &World, spawn: VoxelCoord) -> String {
    let block = spawn_block(spawn);
    let c = spawn.chunk().0;
    let Some(hash) = crate::chunks_hash(world, &block) else {
        let resident = block
            .iter()
            .filter(|&&k| world.store().get(k).is_some())
            .count();
        return format!(
            "spawn hash: {resident} of {} chunks around chunk {c:?} resident",
            block.len()
        );
    };
    let mut outdoor_ids = 0u64;
    for k in &block {
        let Some(chunk) = world.store().get(*k) else {
            continue;
        };
        let chunk = chunk
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for b in chunk.bricks() {
            outdoor_ids += (0..BRICK_VOXELS)
                .filter(|&i| matches!(b.get(i), GRASS | SOIL))
                .count() as u64;
        }
    }
    format!(
        "spawn hash 0x{hash:016x} over {} chunks around chunk {c:?}, {outdoor_ids} voxels of ids \
         {GRASS} and {SOIL}",
        block.len()
    )
}

/// The kept `old` GPU objects under `plan`: the frame with `plan`'s settings, its histories,
/// exposure and entity mirror started afresh, and a new mirror in place of the old one.
pub(crate) fn rebuild_gfx(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    plan: &GfxPlan,
    old: Gfx,
) -> Gfx {
    let Gfx {
        mirror,
        mut frame,
        presenter,
        timer,
        hud,
        hud_timer,
        mut meter,
        tables,
        thumb_tap,
    } = old;
    drop(mirror);
    frame.set_sizes(plan.internal, plan.output);
    set_plan(&mut frame, plan);
    frame.reset_history();
    frame.reset_exposure();
    frame.set_entity_mirror(svet_render::EntityMirror::new(
        device,
        queue,
        svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES,
    ));
    if plan.prebuild_meter && meter.is_none() {
        meter = Some(svet_render::HudOverlay::new(
            device,
            queue,
            plan.format,
            crate::hud::fps_meter::METER_SCALE,
        ));
    }
    let mut mirror = reserve_mirror(device, queue, plan.mirror);
    if let Some(focus) = plan.focus {
        mirror.set_focus(focus);
    }
    Gfx {
        mirror,
        frame,
        presenter,
        timer,
        hud,
        hud_timer,
        meter,
        // The frame is kept, and with it the tables it holds.
        tables,
        thumb_tap,
    }
}

impl Run {
    /// Builds the run's GPU objects from `old`'s ([`rebuild_gfx`]) and loads the world. Under
    /// the loading screen the rebuild, Frame-0 warm-up and `ShaderCache` flush run on a
    /// background worker thread (`Build::spawn_switched`) behind loading frames drawn with
    /// `screen` so switching e.g. `cave -> ruins` never freezes the UI thread (ADR-0150);
    /// without it, as `--loading-screen off` does, the frame that switched holds until the
    /// near residency and the pre-roll end.
    pub(crate) fn init_switched(&mut self, gpu: &Gpu, old: Gfx, screen: Option<LoadingScreen>) {
        self.adapter = Some(gpu.adapter.get_info());
        self.surface = Some((gpu.surface_format, gpu.surface_color_space));
        let plan = self.gfx_plan(gpu);
        println!("{}", self.modes.line());
        if self.args.loading.screen_on(self.args.headless) {
            let screen = screen.unwrap_or_else(|| {
                LoadingScreen::new(&gpu.device, &gpu.queue, gpu.surface_format, HUD_SCALE)
            });
            let build = crate::run::loading::Build::spawn_switched(
                gpu,
                plan,
                old,
                self.pipeline_cache.clone(),
            );
            self.loading = Some(self.start_loading_switched(screen, build));
            return;
        }
        self.gfx = Some(rebuild_gfx(&gpu.device, &gpu.queue, &plan, old));
        self.clamp_radii_to_mirror();
        let loading = self.start_loading_unscreened();
        self.load_all(gpu, loading);
    }
}

/// The loading frame's stage row while the old run is torn down and the next one's world is
/// built: `switching from cave`.
pub(crate) fn switching_stage(from: &Args) -> String {
    format!("switching from {}", scene_title(from))
}

impl Flythrough {
    /// The switch the run asked for, begun after the frame that asked: the next source's
    /// arguments ([`switched_args`]) or the next trees' ([`retreed_args`]), and, under the
    /// loading screen, a loading frame over `surface` naming what loads (`loading outdoor,
    /// trees sparse`), presented before the next frame's [`Flythrough::switch_source`] blocks
    /// on the teardown and the world's build. With nothing to switch to the run goes on.
    pub(crate) fn begin_switch(&mut self, gpu: &Gpu, surface: &wgpu::TextureView) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        let retree = std::mem::take(&mut run.retree) && !run.switch;
        run.switch = false;
        let next = if let Some(opened) = run.opened.take() {
            Some(opened)
        } else if retree {
            retreed_args(&run.args, run.frame)
        } else {
            switched_args(&run.args, run.frame)
        };
        let Some(args) = next else {
            return;
        };
        if args.loading.screen_on(args.headless) {
            let mut screen =
                LoadingScreen::new(&gpu.device, &gpu.queue, gpu.surface_format, HUD_SCALE);
            let title = format!("loading {}", scene_title(&args));
            let stage = switching_stage(&run.args);
            draw_view(
                gpu,
                surface,
                &mut screen,
                &LoadingView {
                    title: &title,
                    stage: &stage,
                    detail: "",
                    progress: 0.0,
                    seconds: 0.0,
                    alpha: 1.0,
                },
            );
            mark(format_args!("switch splash drawn: {title}, {stage}"));
            self.splash = Some(screen);
        }
        self.switching = Some((args, retree));
    }

    /// The switch [`Flythrough::begin_switch`] began: the run over `args` in place of the
    /// current one, keeping the GPU objects but the mirror, the audio and the clock; `retree`
    /// when only the trees changed.
    pub(crate) fn switch_source(&mut self, gpu: &Gpu, args: Args, retree: bool) {
        let screen = self.splash.take();
        let Some(mut old) = self.run.take() else {
            return;
        };
        let (menu, notice) = (std::mem::take(&mut old.menu), old.notice.take());
        let (Some(gfx), clock) = (old.gfx.take(), old.modes.clock) else {
            (old.menu, old.notice) = (menu, notice);
            self.run = Some(old);
            return;
        };
        self.audio = old.audio.take();
        self.room_probe = old.room_probe.take();
        self.inspect = old.inspect.take();
        let (from, frame) = (old.args.mode, old.frame);
        drop(old);
        self.args = args;
        let logic = match load_logic(&self.args.logic) {
            Ok(l) => l,
            Err(e) => return self.failure.set(e),
        };
        self.logic = Some(logic);
        let (spawn, pending) = match build_world(&mut self.args, &self.failure) {
            Ok(v) => v,
            Err(e) => return self.failure.set(e),
        };
        self.camera = start_camera(&self.args, spawn);
        match pending {
            Pending::StreamBuilding(build)
                if self.args.loading.screen_on(self.args.headless) && !build.is_finished() =>
            {
                self.splash = screen;
                self.pending_switch = Some(crate::app::PendingSwitch {
                    build,
                    gfx,
                    clock,
                    menu,
                    notice,
                    from,
                    frame,
                    retree,
                    began: crate::now(),
                });
                return;
            }
            Pending::Level(g) => match g.join().unwrap_or_else(|e| std::panic::resume_unwind(e)) {
                Ok(world) => self.start_run(world, None),
                Err(e) => return self.failure.set(e),
            },
            Pending::Failed => return,
            streamed => self.start_streamed_run(streamed),
        }
        self.finish_switch(gpu, gfx, screen, clock, menu, notice, from, frame, retree);
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "forwards kept run state into Run::init_switched"
    )]
    pub(crate) fn finish_switch(
        &mut self,
        gpu: &Gpu,
        gfx: Gfx,
        screen: Option<LoadingScreen>,
        clock: crate::daylight::Clock,
        menu: crate::hud::menu::Menu,
        notice: Option<(String, f64)>,
        from: crate::cli::RunMode,
        frame: u32,
        retree: bool,
    ) {
        let now = ms_since(self.start);
        let Some(run) = self.run.as_mut() else {
            return;
        };
        run.modes.clock = clock;
        run.modes.banner_at = now;
        // The menu stays as it was, so its world page can switch again.
        (run.menu, run.notice) = (menu, notice);
        let ops = run.net.as_ref().map_or(0, |n| n.server.ops().len());
        run.say(if retree {
            format!(
                "switch: trees {} after {frame} frames, op log {ops}",
                self.args.outdoor.trees().name()
            )
        } else {
            format!(
                "switch: source {} to {} after {frame} frames, op log {ops}",
                from.source_name().unwrap_or("?"),
                self.args.mode.source_name().unwrap_or("?"),
            )
        });
        run.init_switched(gpu, gfx, screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::test_support::argv;

    /// The switch cycles the sources in `--source`'s order and back, each starting with its
    /// own banner text (`source NAME`), and the sources under a sky (the outdoor hills, the
    /// ruins) name the clock.
    #[test]
    fn the_switch_cycles_the_sources_and_the_banner_names_each() {
        let mut a = parse_args_from(argv(&[
            "--headless",
            "--frames",
            "600",
            "--switch-at",
            "200",
        ]))
        .expect("parses");
        let mut seen = Vec::new();
        for _ in 0..SOURCES.len() {
            a = switched_args(&a, 0).expect("every source parses beside these flags");
            let banner = a.start_modes(0.0).banner(0.0).expect("shows at the start");
            assert!(
                banner.lines().count() <= crate::hud::BANNER_ROWS
                    && banner.lines().all(|l| l.len() <= crate::hud::BANNER_COLS),
                "{banner}"
            );
            let row = banner.lines().skip(1).collect::<Vec<_>>().join(", ");
            seen.push(row.split(',').next().unwrap_or("").to_owned());
            assert_eq!(
                row.contains("time 12:00, day cycle off"),
                a.mode.open_sky(),
                "{row}"
            );
            assert!(a.headless && a.frames == Some(600));
        }
        assert_eq!(
            seen,
            [
                "source level",
                "source showcase",
                "source outdoor",
                "source ruins",
                "source beach",
                "source notre-dame",
                "source mountains",
                "source specimens",
                "source nepal",
                "source crystals",
                "source cave"
            ]
        );
        let on = switched_args(&a, 250).expect("parses");
        assert_eq!((on.frames, on.switch_at.as_slice()), (Some(350), &[][..]));
    }

    /// `--spawn-hash` on the command line sets the stream's wait before the hash, and the
    /// switched run keeps it (its flags are parsed again from the kept argv); `--switch-at`
    /// alone prints the hash at the switched run's end and sets no wait, before or after the
    /// switch.
    #[test]
    fn the_spawn_hash_waits_for_the_stream_only_under_its_flag() {
        let flags = ["--headless", "--frames", "60", "--switch-at", "20"];
        let given =
            parse_args_from(argv(&[&flags[..], &["--spawn-hash"]].concat())).expect("parses");
        assert!(given.spawn_hash && given.spawn_hash_wait);
        let next = switched_args(&given, 21).expect("the next source parses");
        assert!(next.spawn_hash && next.spawn_hash_wait);
        let implied = parse_args_from(argv(&flags)).expect("parses");
        assert!(!implied.spawn_hash && !implied.spawn_hash_wait);
        let next = switched_args(&implied, 21).expect("the next source parses");
        assert!(next.spawn_hash && !next.spawn_hash_wait);
    }

    /// `--switch-to` names the source every switch goes to, whatever follows in the list: from
    /// the outdoor hills (whose next is the ruins) it is the cave, and the switched run keeps
    /// the flag.
    #[test]
    fn the_switch_goes_to_the_named_source() {
        let a = parse_args_from(argv(&[
            "--source",
            "outdoor",
            "--switch-at",
            "20",
            "--switch-to",
            "cave",
        ]))
        .expect("parses");
        assert_eq!(next_source(a.mode), crate::cli::RunMode::Ruins);
        let next = switched_args(&a, 21).expect("the cave parses");
        assert_eq!(next.mode, crate::cli::RunMode::Cave);
        assert_eq!(next.switch_to, Some(crate::cli::RunMode::Cave));
        assert!(parse_args_from(argv(&["--switch-to", "moon"])).is_err());
    }

    /// A source that refuses the run's flags is passed over: the castle stands in the cave and
    /// on the outdoor hills, so the switch from a castle run in the cave passes over the level
    /// and the showcase and goes to the hills, the castle with it; from the hills, past the
    /// ruins, back to the cave.
    #[test]
    fn a_source_that_refuses_the_flags_is_passed_over() {
        let a = parse_args_from(argv(&["--castle"])).expect("parses");
        let next = switched_args(&a, 0).expect("the hills take the castle");
        assert!(next.castle && next.mode == crate::cli::RunMode::Outdoor);
        let back = switched_args(&next, 0).expect("the cave takes the castle");
        assert!(back.castle && back.mode == crate::cli::RunMode::Cave);
        let v = argv_for(
            &argv(&["--level", "--seed", "3", "--source", "cave"]),
            crate::cli::RunMode::Outdoor,
        );
        assert_eq!(v, argv(&["--seed", "3", "--source", "outdoor"]));
    }

    /// The loading frame a switch draws names what loads and what it leaves: the menu's
    /// `source` entry from the cave reads `loading level` over `switching from cave`, and its
    /// `trees` entry on the outdoor hills `loading outdoor, trees forest` over `switching from
    /// outdoor, trees sparse`.
    #[test]
    fn the_switch_loading_frame_names_the_next_world() {
        let cave = parse_args_from(argv(&[])).expect("parses");
        let next = switched_args(&cave, 0).expect("the level parses");
        assert_eq!(scene_title(&next), "level");
        assert_eq!(switching_stage(&cave), "switching from cave");
        let outdoor = parse_args_from(argv(&["--source", "outdoor"])).expect("parses");
        let retreed = retreed_args(&outdoor, 0).expect("the next trees parse");
        assert_eq!(scene_title(&retreed), "outdoor, trees forest");
        assert_eq!(
            switching_stage(&outdoor),
            "switching from outdoor, trees sparse"
        );
    }
}
