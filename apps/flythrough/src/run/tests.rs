//! The run's tests on a bare run: the banner's rows, the keys and the edits it applies.

use super::*;
use crate::LookPreset;
use crate::app::session_outcome;
use crate::cave::ROCK;
use crate::cli::parse_args_from;
use crate::edits::Coarse;
use crate::fly::Fly;
use crate::hud::{self};
use crate::now;
use crate::run::hud_feed::{Hud, write_pace_banner};
use crate::setup::{GfxSample, start_camera};
use crate::test_support::{applied, argv, bare_run, carved_rock, counting};
use svet_app::{Axis, Flow, Input, MouseButton};
use svet_render::FRAME_PASSES;
use svet_render::glam::Vec3;
use svet_world::{ChunkCoord, EditOp, EditResult, FIXED_ONE, Fixed3, Mode, OpResult, VoxelCoord};

/// A plain start's banner names the pacing, `pace free`, until the banner's time is up;
/// `--pace compositor` names its word.
#[test]
fn a_plain_start_s_banner_names_the_pace() {
    let pace_banner = |pace, now_ms| {
        let mut out = String::new();
        write_pace_banner(pace, now_ms, &mut out).then_some(out)
    };
    let a = parse_args_from(argv(&[])).expect("no flags parse");
    assert_eq!(pace_banner(a.pace, 0.0).as_deref(), Some("pace free"));
    assert_eq!(pace_banner(a.pace, hud::BANNER_MS), None);
    let c = parse_args_from(argv(&["--pace", "compositor"])).unwrap();
    assert_eq!(
        pace_banner(c.pace, 10.0).as_deref(),
        Some("pace compositor")
    );
    let mut run = bare_run(carved_rock());
    run.start = now();
    let banner = run.banner().expect("the banner shows");
    assert!(
        banner.starts_with("pace free\nlight: live queue"),
        "{banner}"
    );
}

/// A shown HUD's whole CPU half (`Run::fill_hud`: the values refreshed with a lighting row
/// from a GPU sample and the frame's passes, every page's rows and the strip formatted, and
/// the window's rows under them at the start: the glance row, the badge and the start's
/// notice) allocates on the first frame of each page and 0 bytes on frames 5 to 100.
#[test]
fn a_shown_hud_s_refresh_and_banner_allocate_nothing_after_the_first_frame() {
    let mut run = bare_run(carved_rock());
    run.hud = Hud::new(true);
    run.hud.pass_ms = Some((0..FRAME_PASSES.len()).map(|i| 0.1 * i as f64).collect());
    run.hud.store = Some(svet_render::bake::StoreStats::default());
    run.queue.stats = Some(svet_render::bake::QueueStats::default());
    run.modes.pan = Some(hud::Pan::new(1.5, 0.0));
    run.modes.upscaler = hud::UpscalerBanner::shown_from(hud::UpscalerMode::Fsr2, "1.5", 0.0);
    let g = GfxSample {
        mirror_bytes: 3 << 20,
        pool_live: 1200,
        pool_free: 34,
        pressure: 0.25,
        terms: [0.25, 0.125],
        budget_bytes: 64 << 20,
        light_samples: 4096,
        sizes: Some(hud::FrameSizes {
            internal: [640, 360],
            output: [960, 540],
            window: Some([1920, 1080]),
            upscaling: true,
        }),
    };
    run.start = now();
    let mut per_frame = Vec::with_capacity(100);
    for frame in 0..100u32 {
        let before = counting::bytes();
        run.hud.frames.record(0.016 + frame as f32 * 1e-5);
        // Every page in turn, the `perf` page on the last frame.
        run.hud.window.page = crate::hud::pages::Page::ALL[(frame as usize + 2) % 4];
        run.fill_hud(Some(g));
        per_frame.push(counting::bytes() - before);
    }
    let text = &run.hud.text;
    // FSR 2's nine passes (0.1 ms times their index) sum over any other pass.
    assert!(text.contains("1  fsr2  "), "the ranked passes: {text}");
    assert!(text.contains("frame "), "the glance row: {text}");
    assert!(text.contains("profile floor"), "the start's notice: {text}");
    println!("bytes per frame: {per_frame:?}");
    assert!(per_frame[0] > 0, "the first frame grows the buffers");
    // The first visit to each page may grow them to its rows.
    assert_eq!(per_frame[4..], [0; 96]);
}

/// A mirror sync that fails ends the session with its failure recorded, and the headless
/// runner's outcome is that failure as `Err`; with none recorded it is `Ok`.
#[test]
fn a_failed_mirror_sync_ends_the_session_as_a_failure() {
    let mut run = bare_run(carved_rock());
    assert!(!run.failure.is_some());
    assert_eq!(session_outcome(&run.failure), Ok(()));
    let e = svet_render::GpuWorldError::PoolTooLarge {
        needed: 2 << 20,
        limit: 1 << 20,
    };
    let message = format!("mirror sync failed: {e}");
    assert_eq!(run.mirror_failed(e), Flow::Exit);
    assert!(run.failure.is_some());
    // The first failure is kept.
    run.failure.set("later".to_owned());
    assert_eq!(session_outcome(&run.failure), Err(message));
    assert_eq!(session_outcome(&run.failure), Ok(()));
}

/// An op applied in a tick with no logic line naming it (here one submitted to the server
/// directly; a hosted logic that applied ops and then trapped leaves the same) still
/// reaches the coarse grid by the end of the tick.
#[test]
fn an_applied_op_no_logic_line_names_still_updates_the_coarse_grid() {
    let mut run = bare_run(carved_rock());
    run.coarse = Some(Coarse::build(&run.world));
    let solid = |run: &Run| {
        let grid = &run.coarse.as_ref().unwrap().grid;
        grid.cell(ChunkCoord([0, 0, 0]), 0).unwrap().solid
    };
    assert_eq!(solid(&run), 0, "the carve emptied cell (0, 0, 0)");
    let fill = EditOp::box_(Fixed3([0; 3]), Fixed3([8 * FIXED_ONE; 3]), Mode::Fill(ROCK));
    run.net.as_ref().unwrap().server.submit(fill);
    let (benches, refused, _) = run.tick_server();
    assert_eq!((benches, refused), (0, 0));
    assert_eq!(solid(&run), 512);
}

/// Runs the menu entry labelled `label` as `Enter` on it does.
pub(super) fn enter(run: &mut Run, label: &str) {
    use crate::hud::menu::{Activated, EntryKind, entries};
    let e = entries()
        .find(|e| e.label == label)
        .unwrap_or_else(|| panic!("{label} is an entry"));
    run.menu_act(match e.kind {
        EntryKind::Toggle(t) => Activated::Toggle(t),
        EntryKind::Action(a) => Activated::Action(a.act),
    });
}

/// The edits one server tick of `run` applied.
fn tick_edits(run: &mut Run) -> Vec<EditResult> {
    let net = run.net.as_mut().unwrap();
    assert_eq!(net.server.tick().logic_error, None);
    applied(&net.client.poll())
        .into_iter()
        .map(|r| match r {
            OpResult::Edit(e) => e,
            other => panic!("{other:?}"),
        })
        .collect()
}

/// `handle_input` digs on a left click and on `R2` pulled through `Input`'s setters
/// alike: the dig reaches the server, which carves the same rock from the wall ahead;
/// `R2` held on the next frame does not dig again, and released and pulled again does.
/// `L2` fills.
#[test]
fn r2_digs_as_the_left_click_does_and_l2_fills() {
    let mut click = bare_run(carved_rock());
    let mut input = Input::default();
    input.button_down(MouseButton::Left);
    click.handle_input(&input);
    let by_click = tick_edits(&mut click);
    let [r] = &by_click[..] else {
        panic!("{by_click:?}")
    };
    assert_eq!(r.changed_from.len(), 1);
    assert_eq!(r.changed_from[0].0, ROCK);
    assert!(r.changed_from[0].1 > 0);

    let mut pad = bare_run(carved_rock());
    let mut input = Input::default();
    input.set_axis(Axis::TriggerR, 1.0);
    pad.handle_input(&input);
    assert_eq!(tick_edits(&mut pad), by_click);
    input.end_frame();
    pad.handle_input(&input);
    assert_eq!(tick_edits(&mut pad), [], "a held trigger digs once");
    input.set_axis(Axis::TriggerR, 0.0);
    pad.handle_input(&input);
    input.set_axis(Axis::TriggerR, 0.8);
    pad.handle_input(&input);
    assert_eq!(tick_edits(&mut pad).len(), 1, "pulled again, it digs again");

    let mut input = Input::default();
    input.set_axis(Axis::TriggerL, 1.0);
    pad.handle_input(&input);
    let filled = tick_edits(&mut pad);
    let [f] = &filled[..] else {
        panic!("{filled:?}")
    };
    assert_eq!(f.changed_from.len(), 1);
    assert_eq!(f.changed_from[0].0, 0, "the fill writes rock over air");
}

/// `--level --pose vein|patch` starts the camera at exactly the settle rig's pose (its
/// position, yaw and pitch) and leaves the exposure on auto; `--pose` without `--level` and
/// an unknown name are errors that list the names; the banner's first row reads `pose vein`
/// until the camera moves.
#[test]
fn pose_starts_the_level_at_the_rigs_still_camera() {
    for want in crate::START_POSES {
        let a = parse_args_from(argv(&["--level", "--pose", want.name])).expect("parses");
        assert_eq!(a.pose, Some(want));
        assert_eq!(a.light.exposure, None, "the pose's exposure is not applied");
        let c = start_camera(&a, VoxelCoord([0, 0, 0]));
        assert_eq!(c.position, Vec3::from(want.position));
        assert_eq!(c.yaw, want.yaw_deg.to_radians());
        assert_eq!(c.pitch, want.pitch_deg.to_radians());
        assert_eq!(c, want.camera());
    }
    let e = parse_args_from(argv(&["--pose", "vein"]))
        .err()
        .expect("needs --level");
    assert!(
        e.contains("needs --level") && e.contains("vein, patch"),
        "{e}"
    );
    let e = parse_args_from(argv(&["--level", "--pose", "cave"]))
        .err()
        .expect("unknown name");
    assert_eq!(
        e,
        "--pose takes vein, patch, far, vein-flight, beacon, beacon-far, not cave"
    );
    assert!(parse_args_from(argv(&["--level", "--pose"])).is_err());

    let mut run = bare_run(carved_rock());
    let at = crate::VEIN_POSE.camera();
    run.fly = Fly::new(at);
    run.pose = Some((hud::pose_banner(crate::VEIN_POSE.name), at));
    run.forget_pose_once_moved();
    let banner = run.banner().expect("the pose's row shows");
    assert_eq!(banner.lines().next(), Some("pose vein"), "{banner}");
    run.fly.camera.position.x += 0.25;
    run.forget_pose_once_moved();
    assert!(
        run.banner().is_none_or(|b| !b.contains("pose vein")),
        "the row goes once the camera moves"
    );
}

/// The menu's `far normal` entry steps the far normal from the default `[4, 8]` through
/// `[8, 12]`, `[2, 6]`, `[1, 2]`, off and `[4, 8]`, `sharpen` the sharpening through 0.25, 0
/// and 0.5, and `pan` stops and starts `--pan`'s yaw; each press changes the
/// banner's text to the new mode, and the stats HUD's aliasing row names all four.
/// `--pan` parses a number of degrees a second and refuses a non-number and 0; FSR 2's
/// candidate knobs parse, refuse 0 and a non-word, and show in the fsr2 banner line.
#[test]
fn the_aliasing_toggles_show_in_the_banner() {
    let mut run = bare_run(carved_rock());
    run.modes.upscaler = hud::UpscalerBanner::new(hud::UpscalerMode::Fsr2, "1.5");
    run.modes.pan = Some(hud::Pan::new(1.1, -1.0e9));
    let press = |run: &mut Run, label: &str| {
        enter(run, label);
        run.banner().expect("a press shows the banner")
    };
    for want in [
        "far normal 8..12",
        "far normal 2..6",
        "far normal 1..2",
        "far normal off",
        "far normal 4..8",
    ] {
        let banner = press(&mut run, "far normal");
        assert!(banner.contains(want), "{want}: {banner}");
    }
    for want in ["sharpen 0.25", "sharpen 0", "sharpen 0.5"] {
        let banner = press(&mut run, "sharpen");
        assert!(
            banner
                .lines()
                .any(|l| l == format!("upscaler fsr2, scale 1.5, {want}")),
            "{want}: {banner}"
        );
        assert_eq!(run.args.look.sharpen.to_string(), want["sharpen ".len()..]);
    }
    for (want, on) in [("pan 1.1 deg/s stopped", false), ("pan 1.1 deg/s", true)] {
        let banner = press(&mut run, "pan");
        assert!(banner.lines().any(|l| l == want), "{want}: {banner}");
        assert_eq!(run.modes.pan.map(|p| p.on), Some(on));
    }
    assert_eq!(
        hud::aliasing_row(
            &run.modes.upscaler,
            "far normal 4..8",
            &run.modes,
            run.modes.pan.as_ref()
        ),
        "upscaler fsr2, scale 1.5, sharpen 0.5; far normal 4..8; store read normal, weights face; pan 1.1 deg/s"
    );
    let knobs = parse_args_from(argv(&["--jitter-phases", "8", "--dither", "on"]))
        .expect("the candidate knobs parse");
    assert_eq!(
        (knobs.look.jitter_phases, knobs.look.dither),
        (Some(8), true)
    );
    let banner = hud::UpscalerBanner::new(hud::UpscalerMode::Fsr2, "1.5").with_fsr2_knobs(
        hud::fsr2_knob_words(knobs.look.jitter_phases, knobs.look.dither),
    );
    assert_eq!(
        banner.line(),
        "upscaler fsr2, scale 1.5, sharpen 0.5, phases 8, dither"
    );
    for (flag, bad) in [("--jitter-phases", "0"), ("--dither", "x")] {
        assert!(
            parse_args_from(argv(&[flag, bad])).is_err(),
            "{flag} {bad} parses"
        );
    }
    let p = parse_args_from(argv(&["--pan", "1.1"])).expect("--pan 1.1 parses");
    assert_eq!(p.look.pan, Some(1.1));
    for bad in ["x", "0", "-0", "inf"] {
        assert_eq!(
            parse_args_from(argv(&["--pan", bad])).err().as_deref(),
            Some(format!("--pan takes degrees a second other than 0, not {bad}").as_str()),
            "{bad}"
        );
    }
}

/// The fly-through starts in the owner's picks of Plan 0061 Phase 4 and Plan 0098 (ADR-0082):
/// far normal `[4, 8]`,
/// the store read by the shading normal, the light's filters weighed by face; the start
/// banner's mode rows and the aliasing row name all three.
#[test]
fn the_default_look_is_the_windows_pick() {
    use svet_render::settings::{LightWeights, StoreRead};
    assert_eq!(LookPreset::DEFAULT.far_normal, [4.0, 8.0]);
    let d = parse_args_from(argv(&[])).expect("parses");
    let l = d.start_lighting();
    assert_eq!(
        (l.store_read, l.light_weights),
        (StoreRead::Normal, LightWeights::Face)
    );
    assert_eq!(d.start_look().far_normal, [4.0, 8.0]);
    let banner = d
        .start_modes(0.0)
        .banner(0.0)
        .expect("the banner shows at the start");
    let rows: Vec<&str> = banner.lines().collect();
    assert_eq!(
        rows[..3],
        [
            "look face, far normal 4..8",
            "source cave, ore three, 5 % beacons",
            "beacon lights 0, store read normal"
        ]
    );
    let run = bare_run(carved_rock());
    assert_eq!(
        hud::aliasing_row(
            &run.modes.upscaler,
            &LookPreset::far_normal_words(run.modes.look.normal_mode, run.modes.look.far_normal),
            &run.modes,
            None
        ),
        "upscaler off, scale 1; far normal 4..8; store read normal, weights face; no pan"
    );
}

/// `--store-read` and `--light-weights` parse their two modes and refuse anything else;
/// `Comma` and `Semicolon` change the banner's text and the aliasing row's to each mode.
#[test]
fn the_store_read_toggle_shows_in_the_banner() {
    use svet_render::settings::{LightWeights, StoreRead};
    for (flag, modes) in [
        ("--store-read", ["face", "normal"]),
        ("--light-weights", ["normal", "face"]),
    ] {
        for m in modes {
            let a = parse_args_from(argv(&[flag, m])).expect("a mode parses");
            let l = a.start_lighting();
            assert_eq!(
                if flag == "--store-read" {
                    l.store_read.name()
                } else {
                    l.light_weights.name()
                },
                m
            );
        }
        let what = if flag == "--store-read" {
            "face or normal"
        } else {
            "normal or face"
        };
        for bad in ["x", "Face", ""] {
            assert_eq!(
                parse_args_from(argv(&[flag, bad])).err().as_deref(),
                Some(format!("{flag} takes {what}, not {bad}").as_str()),
                "{flag} {bad}"
            );
        }
    }
    let d = parse_args_from(argv(&[])).expect("parses");
    assert_eq!(
        (
            d.start_lighting().store_read,
            d.start_lighting().light_weights
        ),
        (StoreRead::Normal, LightWeights::Face)
    );
    let mut run = bare_run(carved_rock());
    run.modes.upscaler = hud::UpscalerBanner::new(hud::UpscalerMode::Fsr2, "1.5");
    let press = |run: &mut Run, key: &str| {
        enter(run, key);
        let row = hud::aliasing_row(&run.modes.upscaler, "far normal 2..6", &run.modes, None);
        (run.banner().expect("a press shows the banner"), row)
    };
    for (key, banner_word, row_words) in [
        (
            "store read",
            "store read face",
            "store read face, weights face",
        ),
        (
            "light weights",
            "weights normal",
            "store read face, weights normal",
        ),
        (
            "store read",
            "store read normal",
            "store read normal, weights normal",
        ),
        (
            "light weights",
            "weights face",
            "store read normal, weights face",
        ),
    ] {
        let (banner, row) = press(&mut run, key);
        assert!(
            banner.replace('\n', " ").contains(banner_word),
            "{key:?}: {banner}"
        );
        assert_eq!(
            row,
            format!("upscaler fsr2, scale 1.5, sharpen 0.5; far normal 2..6; {row_words}; no pan"),
            "{key:?}"
        );
    }
}

/// `--queue-order` parses `score` and `distance` and refuses the rest, `--queue-weights` `A,R`
/// and `A,tier`; a plain start reads the score with the class as the tier; `F` cycles the
/// order, the menu's halving halves the angle weight and `Slash` doubles it, each changing the
/// banner and the HUD's queue row in the same frame.
#[test]
fn the_banner_names_the_queue_order_and_its_weights() {
    use svet_render::bake::{QUEUE_ANGLE_WEIGHT as A, QUEUE_REFINE_WEIGHT as R};
    let mut run = bare_run(carved_rock());
    let shown = |run: &mut Run, label: Option<&str>| {
        if let Some(label) = label {
            enter(run, label);
        }
        run.refresh_hud_stats(None);
        let banner = run.banner().expect("the queue's row is on the banner");
        let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
        (banner, row)
    };
    let check = |(banner, row): (String, String), want: String| {
        assert!(
            banner.contains(&format!(
                "; {want}; withdraw on (Tab: the light queue page)"
            )),
            "{want}: {banner}"
        );
        assert_eq!(
            row,
            format!(
                "in view: 0 waiting (0 coarse), drain 0.0 s, withdrawn 0, step 0.00 ms (render 0.00, movable 0.00); pre-roll full; bake thread on; {want}; withdraw on; full first 1; reach full; slice 1.5,1,3"
            )
        );
    };
    check(
        shown(&mut run, None),
        format!("order score, angle {A}, refine tier"),
    );
    for want in [
        "order distance".to_owned(),
        format!("order score, angle {A}, refine {R}"),
        format!("order score, angle {A}, refine tier"),
        "order distance".to_owned(),
        format!("order score, angle {A}, refine {R}"),
    ] {
        check(shown(&mut run, Some("queue order")), want);
    }
    // `queue angle` is a number: one step down halves the weight, one up doubles it.
    let angle = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "queue angle")
        .expect("queue angle is a toggle");
    run.menu_act(crate::hud::menu::Activated::Step(angle, -1));
    check(
        shown(&mut run, None),
        format!("order score, angle {}, refine {R}", A / 2.0),
    );
    for a in [A, A * 2.0] {
        run.menu_act(crate::hud::menu::Activated::Step(angle, 1));
        check(
            shown(&mut run, None),
            format!("order score, angle {a}, refine {R}"),
        );
    }
    use svet_render::bake::{QueueOrder, Refine};
    let order = |args: &[&str]| parse_args_from(argv(args)).map(|a| a.queue_order());
    assert_eq!(
        order(&["--queue-order", "distance"]),
        Ok(QueueOrder::Distance)
    );
    assert_eq!(
        order(&["--queue-order", "score", "--queue-weights", "1.5,3"]),
        Ok(QueueOrder::Score {
            angle: 1.5,
            refine: Refine::Weight(3.0)
        })
    );
    assert_eq!(
        order(&["--queue-weights", "4,tier"]),
        Ok(QueueOrder::Score {
            angle: 4.0,
            refine: Refine::Tier
        })
    );
    assert_eq!(
        order(&[]),
        Ok(QueueOrder::Score {
            angle: A,
            refine: Refine::Tier
        })
    );
    assert_eq!(order(&[]), Ok(QueueOrder::default()));
    for bad in [
        &["--queue-order", "near"][..],
        &["--queue-weights", "4"],
        &["--queue-weights", "x,2"],
        &["--queue-weights", "-1,2"],
        &["--queue-weights", "4,0"],
        &["--queue-weights", "4,flat"],
    ] {
        assert!(order(bad).is_err(), "{bad:?}");
    }
}

/// `--queue-withdraw` parses `on` and `off` and refuses the rest; `Quote` toggles the
/// withdrawal, the banner and the HUD's queue row saying so in the same frame; the row
/// shows the withdrawn count from the queue's counters.
#[test]
fn the_banner_names_the_withdrawal() {
    let mut run = bare_run(carved_rock());
    for want in ["withdraw off", "withdraw on", "withdraw off"] {
        enter(&mut run, "queue withdraw");
        run.refresh_hud_stats(None);
        let banner = run.banner().expect("the queue's row is on the banner");
        assert!(
            banner.contains(&format!("; {want} (Tab: the light queue page)")),
            "{want}: {banner}"
        );
        let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
        assert!(
            row.ends_with(&format!(
                "; {want}; full first 1; reach full; slice 1.5,1,3"
            )),
            "{want}: {row}"
        );
    }
    run.queue.stats = Some(svet_render::bake::QueueStats {
        withdrawn: 7,
        ..Default::default()
    });
    run.refresh_hud_stats(None);
    let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
    assert!(
        row.starts_with("in view: 0 waiting (0 coarse), drain 0.0 s, withdrawn 7, step 0.00 ms (render 0.00, movable 0.00); "),
        "{row}"
    );
    let w =
        |v: &str| parse_args_from(argv(&["--queue-withdraw", v])).map(|a| a.bake.queue_withdraw);
    assert_eq!(w("on"), Ok(true));
    assert_eq!(w("off"), Ok(false));
    assert!(w("yes").is_err());
    assert!(parse_args_from(argv(&[])).unwrap().bake.queue_withdraw);
}

/// `--full-first` parses `off` and 0 to 8 and refuses the rest, and follows `--near` when
/// absent; a plain start reads `1` (`--near`'s default); `Backslash` toggles `off` and `1`, each press changing the
/// banner and the HUD's queue row in the same frame.
#[test]
fn the_banner_names_the_full_first_radius() {
    let mut run = bare_run(carved_rock());
    run.refresh_hud_stats(None);
    let banner = run.banner().expect("the queue's row is on the banner");
    assert!(banner.contains(", full first 1, slice "), "{banner}");
    assert!(banner.contains("(Tab: the light queue page)"), "{banner}");
    let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
    assert!(
        row.ends_with("; full first 1; reach full; slice 1.5,1,3"),
        "{row}"
    );
    for want in ["off", "1", "off"] {
        enter(&mut run, "full-first");
        run.refresh_hud_stats(None);
        let banner = run.banner().expect("the queue's row is on the banner");
        assert!(
            banner.contains(&format!(", full first {want}, slice ")),
            "{want}: {banner}"
        );
        let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
        assert!(
            row.ends_with(&format!("; full first {want}; reach full; slice 1.5,1,3")),
            "{want}: {row}"
        );
    }
    let f = |args: &[&str]| parse_args_from(argv(args)).map(|a| a.full_first());
    assert_eq!(f(&[]), Ok(Some(1)));
    assert_eq!(f(&["--near", "0"]), Ok(Some(0)));
    assert_eq!(f(&["--full-first", "off"]), Ok(None));
    assert_eq!(f(&["--near", "0", "--full-first", "3"]), Ok(Some(3)));
    for bad in ["9", "-1", "on", "x"] {
        assert!(f(&["--full-first", bad]).is_err(), "{bad}");
    }
}

/// `--missing-light` parses the four modes and refuses the rest, a plain start reads
/// `chain`, and `7` cycles black, neighbour, parent and back to chain, each press changing
/// the banner's queue row in the same frame.
#[test]
fn the_banner_names_the_missing_light() {
    use svet_render::settings::MissingLight;
    let mut run = bare_run(carved_rock());
    let banner = run.banner().expect("the queue's row is on the banner");
    assert!(
        banner.contains(", missing light chain, reach full, ring 3 "),
        "{banner}"
    );
    assert!(banner.contains("(Tab: the light queue page)"), "{banner}");
    for want in ["black", "neighbor", "parent", "chain"] {
        enter(&mut run, "missing light");
        let banner = run.banner().expect("the queue's row is on the banner");
        assert!(
            banner.contains(&format!(", missing light {want}, reach full, ring 3 ")),
            "{want}: {banner}"
        );
    }
    let f = |args: &[&str]| parse_args_from(argv(args)).map(|a| a.bake.missing_light);
    assert_eq!(f(&[]), Ok(MissingLight::Chain));
    for m in MissingLight::ALL {
        assert_eq!(f(&["--missing-light", m.name()]), Ok(m));
    }
    for bad in ["nearest", "parents", "on", ""] {
        assert!(f(&["--missing-light", bad]).is_err(), "{bad}");
    }
}
