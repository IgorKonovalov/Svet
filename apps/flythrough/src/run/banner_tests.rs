//! Banner, view cycle, cutaway, look preset, benchmark and clip key tests on a bare run.

use super::tests::enter;
use super::*;
use crate::castle;
use crate::cli::parse_args_from;
use crate::fly::CutawayMode;
use crate::hud::{self};
use crate::run::hud_lines::look_line;
use crate::setup::castle_camera;
use crate::test_support::{argv, bare_run, carved_rock};
use crate::toggles::TOGGLES;
use svet_app::{Input, KeyCode, PadButton};
use svet_render::glam::Vec3;
use svet_render::settings::ViewMode;

/// `--reach` parses `full` and `partial` and refuses the rest; a plain start reads `full`;
/// `8` toggles `partial` and `full`, each press changing the banner and the HUD's queue row
/// in the same frame, the row adding the partial blocks under `partial`.
#[test]
fn the_banner_names_the_reach() {
    use svet_render::bake::ReachMode;
    let mut run = bare_run(carved_rock());
    run.refresh_hud_stats(None);
    let banner = run.banner().expect("the queue's row is on the banner");
    assert!(banner.contains(", reach full, ring 3 "), "{banner}");
    assert!(banner.contains("(Tab: the light queue page)"), "{banner}");
    let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
    assert!(row.contains("; reach full; slice "), "{row}");
    for (want, note) in [("partial", "partial (0 partial)"), ("full", "full")] {
        enter(&mut run, "reach");
        run.refresh_hud_stats(None);
        let banner = run.banner().expect("the queue's row is on the banner");
        assert!(
            banner.contains(&format!(", reach {want}, ring 3 ")),
            "{want}: {banner}"
        );
        let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
        assert!(
            row.contains(&format!("; reach {note}; slice ")),
            "{want}: {row}"
        );
    }
    let f = |args: &[&str]| parse_args_from(argv(args)).map(|a| a.bake.reach);
    assert_eq!(f(&[]), Ok(ReachMode::Full));
    for m in ReachMode::ALL {
        assert_eq!(f(&["--reach", m.name()]), Ok(m));
    }
    for bad in ["partials", "on", "chain", ""] {
        assert!(f(&["--reach", bad]).is_err(), "{bad}");
    }
}

/// `--bake-slice WAITING,LANDED,DIG` parses its three numbers and refuses the rest; a plain
/// start reads the profile's `1.5,1,3`, which the banner and the HUD's queue row name
/// (Plan 0133 Phase 3).
#[test]
fn the_banner_names_the_slice() {
    use svet_render::bake::Slice;
    let mut run = bare_run(carved_rock());
    run.refresh_hud_stats(None);
    let banner = run.banner().expect("the queue's row is on the banner");
    assert!(
        banner.contains(", slice 1.5,1,3, missing light chain, reach full, ring 3 "),
        "{banner}"
    );
    let row = run.hud.stats.queue.clone().expect("the HUD's queue row");
    assert!(row.ends_with("; slice 1.5,1,3"), "{row}");
    let b = |args: &[&str]| parse_args_from(argv(args)).map(|a| a.bake.slice);
    assert_eq!(b(&[]), Ok(Slice::DEFAULT));
    assert_eq!(
        b(&["--bake-slice", "6,1,3"]),
        Ok(Slice {
            waiting_ms: 6.0,
            landed_ms: 1.0,
            dig_extra_ms: 3.0
        })
    );
    assert_eq!(
        b(&["--bake-slice", "2,0.5,0"]),
        Ok(Slice {
            waiting_ms: 2.0,
            landed_ms: 0.5,
            dig_extra_ms: 0.0
        })
    );
    for bad in ["3", "1,1", "1,1,1,1", "0,1,3", "1,1,-1", "1,x,3", "200,1,3"] {
        assert!(b(&["--bake-slice", bad]).is_err(), "{bad}");
    }
}

/// `F9` cycles the views shaded, normals, hitmask, steps, cracks, albedo, shaded; each
/// press shows the banner, which names the view (`view cracks`) unless it is shaded;
/// `--view cracks` parses.
#[test]
fn f9_cycles_the_views_and_the_banner_names_them() {
    let mut run = bare_run(carved_rock());
    let mut input = Input::default();
    let mut seen = Vec::new();
    for _ in 0..ViewMode::ALL.len() {
        input.end_frame();
        input.key_up(KeyCode::F9);
        input.key_down(KeyCode::F9);
        run.handle_input(&input);
        let banner = run.banner().expect("a press shows the banner");
        let named = banner
            .lines()
            .any(|l| l.split(", ").any(|p| p == "view cracks"));
        assert_eq!(named, run.modes.look.view == ViewMode::Cracks, "{banner}");
        if run.modes.look.view != ViewMode::Shaded {
            let want = format!("view {}", run.modes.look.view.name());
            assert!(banner.contains(&want), "{banner}");
        } else {
            assert!(!banner.contains("view "), "{banner}");
        }
        seen.push(run.modes.look.view.name());
    }
    assert_eq!(
        seen,
        ["normals", "hitmask", "steps", "cracks", "albedo", "shaded"]
    );
    let a = parse_args_from(argv(&["--view", "cracks"])).expect("parses");
    assert_eq!(a.look.view, ViewMode::Cracks);
}

/// With the castle, the menu's `next castle shot` moves the camera to the next shot's pose
/// and puts its name on the banner: gate, nave, window, dungeon, crossing, apse, aisle,
/// exterior, gate. Without it, it does
/// nothing.
#[test]
fn the_castle_shot_entry_cycles_the_shots() {
    let mut run = bare_run(carved_rock());
    enter(&mut run, "next castle shot");
    assert!(run.scene.is_none() && run.fly.camera.position == Vec3::splat(0.5));
    run.castle_shot = Some(castle::CastleShot::Gate);
    for want in [
        "nave", "window", "dungeon", "crossing", "apse", "aisle", "exterior", "gate",
    ] {
        enter(&mut run, "next castle shot");
        let shot = run.castle_shot.unwrap();
        assert_eq!(shot.name(), want);
        let (eye, _, _) = shot.pose();
        assert_eq!(
            run.fly.camera.position,
            Vec3::from(eye.map(|v| v as f32 + 0.5))
        );
        assert_eq!(run.scene.as_ref().unwrap().0, format!("castle {want}"));
        // Under the default light the queue's row comes first.
        assert!(
            run.banner()
                .unwrap()
                .lines()
                .any(|l| l == format!("castle {want}"))
        );
    }
    let (_, yaw, pitch) = castle::CastleShot::Nave.pose();
    let nave = castle_camera(&run.args, castle::CastleShot::Nave);
    assert_eq!(
        (nave.yaw, nave.pitch),
        ((yaw as f32).to_radians(), (pitch as f32).to_radians())
    );
}

/// `X` and the pad's `West` (Square) cycle the cutaway alike: auto, on, off, auto.
#[test]
fn x_and_west_cycle_the_cutaway() {
    for press in [
        (|i: &mut Input| i.key_down(KeyCode::KeyX)) as fn(&mut Input),
        |i: &mut Input| i.pad_down(PadButton::West),
    ] {
        let mut run = bare_run(carved_rock());
        let mut input = Input::default();
        let mut seen = Vec::new();
        for _ in 0..3 {
            press(&mut input);
            run.handle_input(&input);
            seen.push(run.modes.cutaway);
            input.end_frame();
            input.key_up(KeyCode::KeyX);
            input.pad_up(PadButton::West);
        }
        assert_eq!(seen, [CutawayMode::On, CutawayMode::Off, CutawayMode::Auto]);
    }
}

/// With `--source showcase` the banner's look row is followed by a line that starts
/// `source showcase` and reads `lamp off`; `F7` turns it to `lamp on`. Other sources name none.
#[test]
fn the_showcase_banner_names_its_source_and_the_lamp() {
    let a = parse_args_from(argv(&["--source", "showcase"])).expect("parses");
    let mut m = a.start_modes(0.0);
    let line = m.line();
    assert!(line.starts_with("source showcase, "), "{line}");
    assert!(line.contains("lamp off"), "{line}");
    let banner = m.banner(0.0).expect("the banner shows at the start");
    let row = |b: &str| b.lines().nth(1).unwrap_or("").to_owned();
    assert!(banner.starts_with("look face, "), "{banner}");
    assert!(row(&banner).starts_with("source showcase"), "{banner}");
    assert!(banner.contains("lamp off"), "{banner}");
    assert!(banner.lines().all(|l| l.len() <= hud::BANNER_COLS));
    m.press(hud::ModeKey::Lamp, 1000.0);
    let banner = m.banner(1000.0).expect("F7 shows the banner");
    assert!(row(&banner).starts_with("source showcase"), "{banner}");
    assert!(
        banner.contains("lamp on") && !banner.contains("lamp off"),
        "{banner}"
    );
    let level = parse_args_from(argv(&["--level"])).expect("parses");
    assert!(
        level
            .start_modes(0.0)
            .line()
            .starts_with("source level, ore three, 5 % beacons, beacon lights 0, store read ")
    );
}

/// While the lamp's bounce is on (the default) the banner names it and the probe spacing,
/// `probes 16` by default and `probes 32` with `--probe-spacing 32`, in every mode and
/// source; with it off (`--lamp-bounce off`, or its alias `--indirect off`) it names none.
#[test]
fn the_banner_names_the_probe_spacing_while_the_lamp_bounce_is_on() {
    // The table's own `probes` (the slots a key probes) is not the spacing.
    let spacing = |b: String| b.replace("table 2^22 probes 16", "table");
    for source in [&["--level"][..], &["--source", "showcase"][..], &[][..]] {
        let banner = |extra: &[&str]| {
            let mut v = source.to_vec();
            v.extend_from_slice(extra);
            let a = parse_args_from(argv(&v)).expect("parses");
            spacing(
                a.start_modes(0.0)
                    .banner(0.0)
                    .expect("the banner shows at the start"),
            )
        };
        let default = banner(&[]);
        assert!(
            default.contains("lamp bounce on") && default.contains("probes 16"),
            "the lamp's bounce is on by default: {source:?}: {default}"
        );
        for flag in ["--lamp-bounce", "--indirect"] {
            let off = banner(&[flag, "off"]);
            assert!(
                off.contains("lamp bounce off") && !off.contains("probes"),
                "{flag}: {off}"
            );
        }
        let wide = banner(&["--probe-spacing", "32", "--lamp-bounce", "on"]);
        assert!(
            wide.contains("probes 32") && !wide.contains("probes 16"),
            "{source:?}: {wide}"
        );
        assert!(wide.lines().all(|l| l.len() <= hud::BANNER_COLS));
        let off = banner(&["--probe-spacing", "32", "--lamp-bounce", "off"]);
        assert!(!off.contains("probes"), "{source:?}: {off}");
    }
    let a = parse_args_from(argv(&["--probe-spacing", "32"])).expect("parses");
    let mut m = a.start_modes(0.0);
    m.press(hud::ModeKey::LampBounce, 1000.0);
    let off = spacing(m.banner(1000.0).unwrap());
    assert!(off.contains("lamp bounce off") && !off.contains("probes"));
    m.press(hud::ModeKey::LampBounce, 2000.0);
    assert!(spacing(m.banner(2000.0).unwrap()).contains("probes 32"));
}

/// The start's banner is `look face, far normal 4..8` over the lighting modes,
/// `--far-normal` shows and takes the look's far normal, and `N`'s cycle reaches every
/// preset from there.
#[test]
fn the_start_banner_names_the_look_and_n_cycles() {
    let a = parse_args_from(argv(&[])).unwrap();
    let banner = a.start_modes(0.0).banner(0.0).expect("the start shows it");
    let mut bare = hud::Modes::new(a.start_lighting(), 0.0)
        .with_source(a.mode.source_name())
        .with_probe_spacing(a.light.probe_spacing);
    bare.set_auto(a.light.adaptation, a.start_auto());
    bare.ore = Some(crate::cave::OreChoice::Three);
    bare.beacon_lights = Some(0);
    bare.beacon_share = Some(5.0);
    let lighting = bare.banner(0.0).expect("the start shows it");
    assert_eq!(banner, format!("look face, far normal 4..8\n{lighting}"));
    let knob = parse_args_from(argv(&["--far-normal", "3,10"])).unwrap();
    assert_eq!(knob.start_look().far_normal, [3.0, 10.0]);
    assert_eq!(
        look_line(&knob.start_look(), &knob.look.preset),
        "look face (normals face, far normal 3..10), view shaded"
    );
    let banner = knob.start_modes(0.0).banner(0.0).unwrap();
    assert!(
        banner.starts_with("look face, far normal 3..10\n"),
        "{banner}"
    );
    for bad in ["6,2", "2,2", "-1,2", "2", "x,6"] {
        assert!(
            parse_args_from(argv(&["--far-normal", bad])).is_err(),
            "{bad}"
        );
    }
    let mut seen = vec![a.look.preset.name];
    let mut p = a.look.preset.next();
    while p.name != a.look.preset.name {
        seen.push(p.name);
        p = p.next();
    }
    assert_eq!(seen, ["face", "gradient27"]);
}

/// The banner and the look line name the far normal in face mode only, the one mode that
/// reads it: from the default `N` reads `far normal off` in gradient27 and
/// `far normal 4..8` back in face, and `--look gradient27 --far-normal 2,6` starts off.
#[test]
fn the_far_normal_is_named_in_face_mode_only() {
    let a = parse_args_from(argv(&[])).unwrap();
    let mut modes = a.start_modes(0.0);
    let n = TOGGLES
        .iter()
        .find(|t| t.name == "look")
        .expect("N is a toggle");
    let mut t = 5000.0;
    for (name, far) in [("gradient27", "off"), ("face", "4..8")] {
        (n.flip)(&mut modes, t);
        let (preset, look) = (modes.preset, modes.look);
        assert_eq!(look.far_normal, [4.0, 8.0], "{name}");
        let banner = modes.banner(t).expect("a press shows the banner");
        assert!(
            banner.starts_with(&format!("look {name}, far normal {far}\n")),
            "{banner}"
        );
        assert_eq!(
            look_line(&look, &preset),
            format!("look {name} (normals {name}, far normal {far}), view shaded")
        );
        t += 5000.0;
    }
    let other = parse_args_from(argv(&["--look", "gradient27", "--far-normal", "2,6"])).unwrap();
    assert_eq!(other.start_look().far_normal, [2.0, 6.0]);
    assert_eq!(
        look_line(&other.start_look(), &other.look.preset),
        "look gradient27 (normals gradient27, far normal off), view shaded"
    );
    let banner = other.start_modes(0.0).banner(0.0).unwrap();
    assert!(
        banner.starts_with("look gradient27, far normal off\n"),
        "{banner}"
    );
}

/// A benchmark path runs with the headlamp off and its `run.json` says so: the tester's
/// arguments for each benchmark scene (the scene's flags, the mode's `--lamp off`, `--tester`,
/// the path) start the lamp off, the help panel's first row and the plain banner name `lamp
/// off`, and the report written at exit reads `"lamp": "off"`. A tour keeps the fly-through's
/// default, off too, and `--lamp on` turns it back on for a benchmark.
#[test]
fn a_benchmark_path_runs_with_the_lamp_off_and_its_report_says_so() {
    use crate::path::{CameraPath, PathMode, Scene};
    use crate::report::json::{self, Value};
    let path_args = |scene: Scene, mode: PathMode, extra: &[&str]| {
        let mut a: Vec<&str> = scene.flags().iter().chain(mode.flags()).copied().collect();
        a.extend(["--path", scene.name(), "--path-mode", mode.name()]);
        a.extend(extra);
        parse_args_from(argv(&a)).unwrap_or_else(|e| panic!("{a:?}: {e}"))
    };
    let lamp_of = |a: &Args| a.start_modes(0.0).lighting.lamp;
    for scene in Scene::ALL {
        let bench = path_args(scene, PathMode::Bench, &["--tester"]);
        assert!(!bench.light.lamp() && !lamp_of(&bench), "{scene:?} bench");
        let tour = path_args(scene, PathMode::Tour, &["--tester"]);
        assert!(!tour.light.lamp() && !lamp_of(&tour), "{scene:?} tour");
    }
    // The default holds without the mode's flags too, and `--lamp on` wins over it.
    let bare = parse_args_from(argv(&["--path", "cave"])).expect("parses");
    assert!(!bare.light.lamp());
    let lit = parse_args_from(argv(&["--path", "cave", "--lamp", "on"])).expect("parses");
    assert!(lit.light.lamp());

    let dir = std::env::temp_dir().join(format!("svet-bench-lamp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let report = dir.display().to_string();
    let args = path_args(
        Scene::Cave,
        PathMode::Bench,
        &["--tester", "--report", &report],
    );
    let path = CameraPath::named("cave").expect("the cave path");
    let mut run = bare_run(carved_rock());
    run.modes = args.start_modes(0.0);
    run.modes.upscaler = hud::UpscalerBanner::new(hud::UpscalerMode::Off, "1");
    run.args = args;
    run.player = Some(PathPlayer::new(path, PathMode::Bench));
    run.recorder = Some(Recorder::for_path(path.duration_s()));
    run.start = now();
    run.help = true;
    let banner = run.banner().expect("the banner shows");
    let panel = banner
        .lines()
        .find(|l| l.starts_with("scene "))
        .unwrap_or("");
    assert_eq!(panel, "scene cave, benchmark, lamp off", "{banner}");
    run.args.tester = false;
    let banner = run.banner().expect("the banner shows");
    assert!(
        banner.contains("lamp off") && !banner.contains("lamp on"),
        "{banner}"
    );

    run.write_report();
    let text = std::fs::read_to_string(dir.join("run.json")).expect("run.json written");
    let _ = std::fs::remove_dir_all(&dir);
    let v = json::parse(&text).expect("run.json parses");
    assert_eq!(v.get("lamp").and_then(Value::as_str), Some("off"), "{text}");
    assert_eq!(v.get("scene").and_then(Value::as_str), Some("cave"));
    assert_eq!(v.get("mode").and_then(Value::as_str), Some("bench"));
}

/// A tester benchmark over a placed far field holds its start: the player's time and clock
/// stay at 0 and the banner's row reads the wait, until the wait's result is filed
/// (`Run::far_wait_step`, which a bare run with no stream never ends), from when the path
/// advances a frame's step. A tour over the same far field, and a benchmark outside
/// `--tester` or with no far field placed, start at once.
#[test]
fn a_tester_benchmark_holds_its_start_for_the_far_field() {
    use crate::path::{Drive, OUTDOOR, PathMode, Scene};
    use crate::report::FarFill;
    let run_of = |mode: PathMode, tester: bool, far: bool| {
        let scene = Scene::Outdoor;
        let mut a: Vec<&str> = scene.flags().iter().chain(mode.flags()).copied().collect();
        a.extend(["--path", scene.name(), "--path-mode", mode.name()]);
        if tester {
            a.push("--tester");
        }
        let mut run = bare_run(carved_rock());
        run.args = parse_args_from(argv(&a)).unwrap_or_else(|e| panic!("{a:?}: {e}"));
        run.player = Some(PathPlayer::new(&OUTDOOR, mode));
        run.recorder = Some(Recorder::for_path(OUTDOOR.duration_s()));
        run.far_placed = far;
        run.frame = 1;
        run
    };
    let input = Input::default();
    let time = |run: &Run| match run.player.expect("a player").drive {
        Drive::Path { t_s } => t_s,
        d => panic!("{d:?}"),
    };
    let mut held = run_of(PathMode::Bench, true, true);
    for _ in 0..30 {
        assert_eq!(held.path_step(&input, 0.1), Some(Flow::Continue));
    }
    assert!(held.far_waits());
    assert_eq!(time(&held), 0.0);
    assert_eq!(held.player.expect("a player").clock_s, 0.0);
    assert_eq!(held.fly.camera.position.to_array(), OUTDOOR.keys[0].eye);
    held.recorder.as_mut().expect("a recorder").far_fill = Some(FarFill {
        ms: 3000.0,
        timed_out: false,
        bytes: 1,
    });
    assert!(!held.far_waits());
    held.path_step(&input, 0.1);
    assert_eq!(time(&held), 0.1);
    for (mode, tester, far) in [
        (PathMode::Tour, true, true),
        (PathMode::Bench, false, true),
        (PathMode::Bench, true, false),
    ] {
        let mut run = run_of(mode, tester, far);
        assert!(!run.far_waits(), "{mode:?} tester {tester} far {far}");
        run.path_step(&input, 0.1);
        assert_eq!(time(&run), 0.1, "{mode:?} tester {tester} far {far}");
    }
    let mut row = String::new();
    let player = PathPlayer::new(&OUTDOOR, PathMode::Bench);
    hud::write_path_row(&mut row, &player, false, Some(12.7));
    assert_eq!(row, "far field filling 12 s, benchmark next");
    row.clear();
    hud::write_path_row(&mut row, &player, false, None);
    assert_eq!(row, "benchmark 0 s / 74 s");
}

/// Under `--model`, the chooser hands the model to placement mode, a click places it, the
/// right click leaves the mode, and `Right` and `Left` cycle the placed entity's clips and
/// `Down` pauses it, each named in the banner; the HUD's mode block carries the entity's clip
/// row and the viewer's own row, which the keys leave on its first clip.
#[test]
fn the_clip_keys_name_the_clip_and_the_pause() {
    let mut run = bare_run(carved_rock());
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities/walker/walker.rig");
    let mut viewer = crate::viewer::Viewer::open(&path, None).expect("walker.rig opens");
    let table = crate::walker::with_walker(&crate::cave_materials());
    assert_eq!(viewer.build_pending(&table), None);
    run.modes.walkers = std::mem::take(&mut run.modes.walkers).with_viewer(Some(viewer));
    let mut input = Input::default();
    let mut press = |run: &mut Run, key: KeyCode| {
        input.end_frame();
        input.key_up(key);
        input.key_down(key);
        run.handle_input(&input);
        run.banner().expect("a press shows the banner")
    };
    run.act(crate::toggles::Act::Picker);
    run.menu_act(crate::hud::menu::Activated::Choose {
        item: crate::entities::belt::Item::Entity(0),
    });
    let mut click = Input::default();
    click.button_down(svet_app::MouseButton::Left);
    run.handle_input(&click);
    assert!(run.banner().unwrap().contains("placed walker #1 (idle)"));
    let mut click = Input::default();
    click.button_down(svet_app::MouseButton::Right);
    run.handle_input(&click);
    assert!(!run.modes.walkers.belt.on);
    assert!(press(&mut run, KeyCode::ArrowRight).contains("walker #1 clip walk"));
    assert!(press(&mut run, KeyCode::ArrowDown).contains("walker #1 paused"));
    let mut rows = String::new();
    run.modes.write_rows(&mut rows);
    assert!(rows.contains("\nwalker #1 walk 0/30 paused\n"), "{rows}");
    assert!(rows.contains("model walker clip idle 0/60\n"), "{rows}");
    assert!(press(&mut run, KeyCode::ArrowLeft).contains("clip idle"));
    assert!(press(&mut run, KeyCode::ArrowDown).contains("walker #1 playing"));
}
