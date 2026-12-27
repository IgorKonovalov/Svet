//! The run's tests of the menu's place in the frame: the key step's `Esc`, the capture of the
//! dig and the wheel, the tester's filter in the loop, and the overlay's choice.

use super::menu_edit_tests::{pad, search};
use super::*;
use crate::hud::HudRow;
use crate::hud::menu::{PageId, all_keys};
use crate::path::{TesterInput, tester_action};
use crate::run::hud_feed::Overlay;
use crate::test_support::{bare_run, carved_rock};
use svet_app::{Flow, Input, KeyCode, MouseButton};
use svet_world::OpResult;

/// The ops one server tick of `run` applied.
fn tick_ops(run: &mut Run) -> usize {
    let net = run.net.as_mut().unwrap();
    assert_eq!(net.server.tick().logic_error, None);
    crate::test_support::applied(&net.client.poll())
        .into_iter()
        .filter(|r| matches!(r, OpResult::Edit(_)))
        .count()
}

/// One frame's input step on `run`: the key step, then interactive flight with what passed.
pub(super) fn frame_keys(run: &mut Run, input: &Input) -> Option<Flow> {
    let (pass, exit) = run.key_step(input);
    if exit.is_none() {
        run.flight_step(pass.input(), 1.0 / 60.0);
    }
    exit
}

pub(super) fn pressed(k: KeyCode) -> Input {
    let mut i = Input::default();
    i.key_down(k);
    i
}

/// Every HUD row's words and the lighting modes: what a key that acts would change.
pub(super) fn rows(run: &Run) -> Vec<String> {
    let mut out: Vec<String> = HudRow::ALL.iter().map(|&r| run.modes.row(r)).collect();
    out.push(format!("{:?}", run.modes.lighting));
    out
}

/// Two key steps with `Esc` and the menu closed end the run; with it open `Esc` closes the
/// menu (a filter first, then a page) and the run goes on. While open the left click does not
/// dig and the wheel does nothing to the run; closed, the click digs and the wheel enters
/// placement mode (the dig radius unchanged), which `Esc` ends before it asks to end the run.
#[test]
fn esc_closed_ends_the_run_and_open_never_does() {
    let mut run = bare_run(carved_rock());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert_eq!(
        frame_keys(&mut run, &pressed(KeyCode::Escape)),
        Some(Flow::Exit)
    );

    let mut run = bare_run(carved_rock());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Tab)), None);
    assert!(run.menu.is_open());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::KeyA)), None);
    assert_eq!(run.menu.filter(), "a");
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert!(run.menu.is_open() && run.menu.filter().is_empty());
    let radius = run.modes.dig_radius;
    let mut click = Input::default();
    click.button_down(MouseButton::Left);
    click.add_scroll(2.0);
    assert_eq!(frame_keys(&mut run, &click), None);
    assert_eq!(tick_ops(&mut run), 0, "no dig while open");
    assert_eq!(run.modes.dig_radius, radius, "no dig radius while open");
    // The click is the menu's `Enter`: it opened the first group.
    assert_eq!(
        run.menu.page(),
        Some(PageId::Group(crate::hud::menu::Group::Moving))
    );
    for _ in 0..2 {
        assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    }
    assert!(!run.menu.is_open());
    assert_eq!(frame_keys(&mut run, &click), None);
    assert_eq!(tick_ops(&mut run), 1, "closed, the click digs");
    assert_eq!(run.modes.dig_radius, radius, "the wheel is the belt's");
    assert!(
        run.modes.walkers.belt.on,
        "closed, the wheel enters placement mode"
    );
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert!(!run.modes.walkers.belt.on, "Esc ends placement mode first");
    assert!(run.quit_asked.is_none(), "leaving the mode asks nothing");
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert_eq!(
        frame_keys(&mut run, &pressed(KeyCode::Escape)),
        Some(Flow::Exit)
    );
}

/// With the menu closed and placement off the first `Esc` shows `Esc again to quit` in the
/// banner and the run goes on; a second within 2 s ends it. Another key between the two, or
/// 2 s gone by, drops the question (the banner row with it), so the next `Esc` asks again.
/// Under `--tester` the first `Esc` ends the run.
#[test]
fn esc_asks_before_it_quits() {
    let words = "Esc again to quit";
    let asks = |run: &Run| run.banner().unwrap().lines().any(|l| l == words);
    let mut run = bare_run(carved_rock());
    assert!(!asks(&run));
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert!(asks(&run), "{:?}", run.banner());
    assert_eq!(
        frame_keys(&mut run, &Input::default()),
        None,
        "no key keeps it"
    );
    assert!(asks(&run));
    assert_eq!(
        frame_keys(&mut run, &pressed(KeyCode::Escape)),
        Some(Flow::Exit)
    );

    // Another key cancels.
    let mut run = bare_run(carved_rock());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::KeyW)), None);
    assert!(run.quit_asked.is_none() && !asks(&run));
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert!(asks(&run), "the next Esc asks again");

    // The timeout cancels: the question asked 2 s before now.
    let mut run = bare_run(carved_rock());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    let at = run.quit_asked.expect("asked");
    run.quit_asked = Some(at - super::QUIT_ASK_MS);
    assert!(!asks(&run), "the row goes with the timeout");
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert!(asks(&run), "a late second Esc asks again");
    assert_eq!(super::QUIT_ASK_MS, 2000.0);

    let mut run = bare_run(carved_rock());
    run.args.tester = true;
    assert_eq!(
        frame_keys(&mut run, &pressed(KeyCode::Escape)),
        Some(Flow::Exit)
    );
}

/// Done-when 7 of Plan 0083 Phase 7d: after `Esc` asks, a left click cancels the question
/// (the banner drops `Esc again to quit`, and the next `Esc` asks again rather than quitting);
/// so does the pad's `South`; `Esc`, `Esc` still quits.
#[test]
fn a_click_cancels_the_quit_question() {
    let words = "Esc again to quit";
    let asks = |run: &Run| run.banner().is_some_and(|b| b.lines().any(|l| l == words));
    let mut click = Input::default();
    click.button_down(svet_app::MouseButton::Left);
    let mut south = Input::default();
    south.pad_down(svet_app::PadButton::South);
    for cancel in [click, south] {
        let mut run = bare_run(carved_rock());
        assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
        assert!(asks(&run));
        assert_eq!(frame_keys(&mut run, &cancel), None);
        assert!(run.quit_asked.is_none() && !asks(&run));
        assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
        assert!(asks(&run), "the next Esc asks again");
    }
    let mut run = bare_run(carved_rock());
    assert_eq!(frame_keys(&mut run, &pressed(KeyCode::Escape)), None);
    assert_eq!(
        frame_keys(&mut run, &pressed(KeyCode::Escape)),
        Some(Flow::Exit)
    );
}

/// Under `--tester` the frame loop's input step passes on only what `tester_action` maps:
/// every other key the fly-through knows (the debug keys, `Tab`, the typed letters) changes
/// no mode, opens no menu, starts no readings, shows no stats and edits nothing; the left
/// click still digs and `F1` still flips the tester's help.
#[test]
fn the_tester_loop_reaches_the_keys_step_with_the_filter_s_keys_only() {
    let mut run = bare_run(carved_rock());
    run.args.tester = true;
    let start = rows(&run);
    let visible = run.hud.visible;
    let mut dropped = 0;
    for k in all_keys() {
        if tester_action(TesterInput::Key(k)).is_some() {
            continue;
        }
        dropped += 1;
        assert_eq!(frame_keys(&mut run, &pressed(k)), None, "{k:?}");
        assert_eq!(rows(&run), start, "{k:?} changed a mode");
        assert!(!run.menu.is_open(), "{k:?} opened the menu");
        assert!(run.samples.is_none(), "{k:?} started the readings");
        assert!(run.walk.is_none(), "{k:?} walks");
        assert_eq!(run.hud.visible, visible, "{k:?}");
        assert_eq!(tick_ops(&mut run), 0, "{k:?} edited the world");
    }
    assert!(dropped > 30, "{dropped}");
    let mut click = Input::default();
    click.button_down(MouseButton::Left);
    frame_keys(&mut run, &click);
    assert_eq!(tick_ops(&mut run), 1, "the left click digs");
    assert!(!run.help);
    frame_keys(&mut run, &pressed(KeyCode::F1));
    assert!(run.help, "F1 shows the tester's help");
}

/// The overlay is one function of (tester, menu open, stats shown): outside `--tester` the
/// open menu's page alone whatever the stats; else the stats or the banner. `F1` twice opens
/// and closes the Keys page and leaves the stats as they were; `F2` with the menu open still
/// steps their page (`perf` to `light`).
#[test]
fn the_overlay_is_chosen_by_tester_menu_and_stats() {
    use Overlay::*;
    for (tester, menu, stats, want) in [
        (false, false, false, Banner),
        (false, false, true, Stats),
        (false, true, false, Menu),
        (false, true, true, Menu),
        (true, false, false, Banner),
        (true, false, true, Stats),
        (true, true, false, Banner),
        (true, true, true, Stats),
    ] {
        assert_eq!(
            Overlay::of(tester, menu, stats),
            want,
            "{tester} {menu} {stats}"
        );
    }
    let mut run = bare_run(carved_rock());
    run.hud = super::hud_feed::Hud::new(true);
    frame_keys(&mut run, &pressed(KeyCode::F1));
    assert_eq!(run.menu.page(), Some(PageId::Keys));
    run.write_menu();
    assert!(
        run.hud.text.starts_with("menu  >  keys"),
        "{}",
        run.hud.text
    );
    frame_keys(&mut run, &pressed(KeyCode::F1));
    assert!(!run.menu.is_open() && run.hud.visible);
    frame_keys(&mut run, &pressed(KeyCode::Tab));
    frame_keys(&mut run, &pressed(KeyCode::F2));
    assert!(run.menu.is_open() && run.hud.visible);
    assert_eq!(run.shown_page(), Some(crate::hud::pages::Page::Light));
}

/// The keys the menu-only entries had before the minimal key set (ADR-0061's table, the Menu
/// rows; the profile's `PageDown`, the source's `Home`, the hour's `PageUp`, the day cycle's
/// `End` and the trees' `CapsLock`): text here, bound to nothing now (`Delete` is bound again,
/// to the remove key of the entities; `F3` to the profiler's freeze; `2`, `3`, `5`, `7`, `8` and `R` to the belt's
/// placement mode and turn; `F` to the structures' snap; `E` places only in the mode; `H` toggles
/// `show belt` for Plan 0199 Phase 5).
// keys:typed-begin
const FORMER_KEYS: [KeyCode; 33] = [
    KeyCode::PageDown,
    KeyCode::Home,
    KeyCode::PageUp,
    KeyCode::End,
    KeyCode::CapsLock,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F8,
    KeyCode::KeyM,
    KeyCode::KeyQ,
    KeyCode::Comma,
    KeyCode::Semicolon,
    KeyCode::Insert,
    KeyCode::KeyN,
    KeyCode::KeyV,
    KeyCode::KeyZ,
    KeyCode::Period,
    KeyCode::Slash,
    KeyCode::Quote,
    KeyCode::Backspace,
    KeyCode::Backslash,
    KeyCode::KeyL,
    KeyCode::KeyI,
    KeyCode::KeyK,
    KeyCode::F11,
    KeyCode::F12,
    KeyCode::KeyJ,
    KeyCode::KeyE,
    KeyCode::KeyY,
    KeyCode::BracketLeft,
    KeyCode::BracketRight,
    KeyCode::Minus,
    KeyCode::Equal,
];
// keys:typed-end

/// Everything a menu-only entry's former key could change: the rows and lighting, the menu,
/// the readings, walking, the castle shot, the walkers' switches, the lights' count, the world
/// (an edit), the profile and a source or trees switch asked for.
pub(super) type State = (
    Vec<String>,
    bool,
    bool,
    bool,
    Option<&'static str>,
    [bool; 2],
    u32,
    (String, bool, bool),
);

pub(super) fn state(run: &mut Run) -> State {
    let w = [run.modes.walkers.walking, run.modes.walkers.eye_lights_off];
    (
        rows(run),
        run.menu.is_open(),
        run.samples.is_some(),
        run.walk.is_some(),
        run.castle_shot.map(|c| c.name()),
        w,
        tick_ops(run) as u32,
        (run.modes.profile.clone(), run.switch, run.retree),
    )
}

/// With the menu closed, a key step with a menu-only entry's former key pressed changes
/// nothing (the modes, the menu, the readings, walking, the castle shot, the walkers, the
/// world); the same entry through `Tab`, its words and `Enter` (the run's `menu_act`) changes
/// what the key did.
#[test]
fn a_menu_only_entry_has_no_key() {
    let mut run = bare_run(carved_rock());
    run.castle_shot = Some(crate::castle::CastleShot::Gate);
    let before = state(&mut run);
    for k in FORMER_KEYS {
        assert_eq!(frame_keys(&mut run, &pressed(k)), None, "{k:?}");
        assert_eq!(state(&mut run), before, "{k:?} acted");
    }
    let lamp_before = rows(&run);
    // `Tab`, `filter iterations`' first letters, `Enter`: the first match is filter iterations.
    // keys:typed-begin
    for k in [
        KeyCode::Tab,
        KeyCode::KeyF,
        KeyCode::KeyI,
        KeyCode::KeyL,
        KeyCode::KeyT,
    ] {
        frame_keys(&mut run, &pressed(k));
    }
    // keys:typed-end
    assert_eq!(run.menu.filter(), "filt");
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert_ne!(
        rows(&run),
        lamp_before,
        "the menu flipped filter iterations"
    );
    assert!(
        run.modes.row(HudRow::Lighting).contains("filter 2"),
        "{}",
        run.modes.row(HudRow::Lighting)
    );
}

/// The keys that stay: closed, `F7` flips the lamp, `F9` the view, `F10` the upscaler, `X`
/// the cutaway, `F4` cycles the profile, `1` drops a light, `6` fires one, `4` removes the newest, `` ` `` tries a
/// walker, `T` resumes a tour in free flight and `Enter` starts the readings. Open, the
/// function keys still act and the open page's row shows the new value; a letter or digit
/// shortcut is the filter's and acts on nothing.
#[test]
fn a_shortcut_still_acts_and_shows() {
    let mut run = bare_run(carved_rock());
    for (k, row, closed_word) in [
        (KeyCode::F7, HudRow::Lighting, "lamp on"),
        (KeyCode::F9, HudRow::Look, "view"),
        (KeyCode::F10, HudRow::Upscaler, "upscaler fsr2"),
        (KeyCode::KeyX, HudRow::Controls, "cutaway on"),
    ] {
        let before = run.modes.row(row);
        frame_keys(&mut run, &pressed(k));
        let after = run.modes.row(row);
        assert_ne!(after, before, "{k:?} closed");
        assert!(after.contains(closed_word), "{k:?}: {after}");
    }
    assert_eq!(run.modes.profile, "profile: floor");
    let count = |run: &Run| run.modes.lights.count_words(true, run.modes.light_cap);
    let start = count(&run);
    run.act(crate::toggles::Act::DropLight);
    let dropped = count(&run);
    assert_ne!(dropped, start, "DropLight drops a light");
    run.act(crate::toggles::Act::FireLight);
    assert_ne!(count(&run), dropped, "FireLight fires a light");
    frame_keys(&mut run, &pressed(KeyCode::Backspace));
    assert_eq!(count(&run), dropped, "Backspace removes the newest");
    frame_keys(&mut run, &pressed(KeyCode::Digit1));
    assert!(run.modes.walkers.belt.on, "1 arms belt slot 1");
    frame_keys(&mut run, &pressed(KeyCode::Digit1));
    assert!(!run.modes.walkers.belt.on, "re-pressing 1 holsters belt");
    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    assert_eq!(
        run.menu.page(),
        Some(PageId::Palette),
        "` opens the unified asset palette"
    );
    frame_keys(&mut run, &pressed(KeyCode::Escape));
    assert!(!run.menu.is_open(), "Esc closes it");
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(run.samples.is_some(), "Enter starts the readings");
    run.samples = None;
    let mut player = crate::path::PathPlayer::new(&crate::path::CAVE, crate::path::PathMode::Tour);
    player.drive = crate::path::Drive::Free;
    run.player = Some(player);
    frame_keys(&mut run, &pressed(KeyCode::KeyT));
    assert!(
        matches!(run.player.unwrap().drive, crate::path::Drive::Path { .. }),
        "T resumes the tour"
    );
    run.player = None;

    frame_keys(&mut run, &pressed(KeyCode::Tab));
    frame_keys(&mut run, &pressed(KeyCode::F7));
    assert!(
        !run.modes.lighting.lamp,
        "F7 flips the lamp back while open"
    );
    // keys:typed-begin
    for k in [KeyCode::KeyL, KeyCode::KeyA] {
        frame_keys(&mut run, &pressed(k));
    }
    // keys:typed-end
    run.write_menu();
    assert!(
        run.hud
            .text
            .lines()
            .any(|l| l.contains("> lamp") && l.contains("[ OFF ]")),
        "{}",
        run.hud.text
    );
    frame_keys(&mut run, &pressed(KeyCode::F7));
    run.write_menu();
    assert!(
        run.hud
            .text
            .lines()
            .any(|l| l.contains("> lamp") && l.contains("[ ON ]")),
        "the row follows F7 while open: {}",
        run.hud.text
    );
    let lights = count(&run);
    let cutaway = run.modes.row(HudRow::Controls);
    for k in [KeyCode::KeyX, KeyCode::Digit1] {
        frame_keys(&mut run, &pressed(k));
    }
    assert_eq!(
        run.modes.row(HudRow::Controls),
        cutaway,
        "X is the filter's while open"
    );
    assert_eq!(count(&run), lights, "1 is the filter's while open");
    assert_eq!(run.menu.filter(), "lax1");
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(run.samples.is_none(), "Enter acts on the menu while open");
    // `F4` is a function key: it cycles the profile open, and closed.
    frame_keys(&mut run, &pressed(KeyCode::F4));
    assert!(
        run.modes.profile.starts_with("profile: portable"),
        "F4 cycles the profile while open: {}",
        run.modes.profile
    );
    frame_keys(&mut run, &pressed(KeyCode::Tab));
    assert!(!run.menu.is_open());
    frame_keys(&mut run, &pressed(KeyCode::F4));
    assert!(
        run.modes.profile.starts_with("profile: performance"),
        "F4 cycles the profile closed: {}",
        run.modes.profile
    );
    // Past `high` the cycle reaches the rich profile (ADR-0090), then wraps to the floor.
    frame_keys(&mut run, &pressed(KeyCode::F4));
    assert!(
        run.modes.profile.starts_with("profile: high"),
        "F4 steps to high: {}",
        run.modes.profile
    );
    frame_keys(&mut run, &pressed(KeyCode::F4));
    assert!(
        run.modes.profile.starts_with("profile: rich"),
        "F4 steps past high to rich: {}",
        run.modes.profile
    );
    frame_keys(&mut run, &pressed(KeyCode::F4));
    assert!(
        run.modes.profile.starts_with("profile: floor"),
        "F4 wraps from rich to floor: {}",
        run.modes.profile
    );
}

/// On a pad: `Start` opens the root; `DpadDown` and `South` open the second group; `East`
/// returns to the root; `Start` closes. Closed, `Select` shows or hides the stats overlay and
/// `DpadUp` leaves the dig radius as it was (the menu's only).
#[test]
fn the_pad_walks_the_menu() {
    use crate::hud::menu::Group;
    use svet_app::PadButton;
    let pad = |b: PadButton| {
        let mut i = Input::default();
        i.pad_down(b);
        i
    };
    let mut run = bare_run(carved_rock());
    frame_keys(&mut run, &pad(PadButton::Start));
    assert_eq!(run.menu.page(), Some(PageId::Root));
    frame_keys(&mut run, &pad(PadButton::DpadDown));
    frame_keys(&mut run, &pad(PadButton::South));
    assert_eq!(run.menu.page(), Some(PageId::Group(Group::ALL[1])));
    frame_keys(&mut run, &pad(PadButton::East));
    assert_eq!(run.menu.page(), Some(PageId::Root));
    frame_keys(&mut run, &pad(PadButton::Start));
    assert!(!run.menu.is_open());
    let visible = run.hud.visible;
    frame_keys(&mut run, &pad(PadButton::Select));
    assert_eq!(run.hud.visible, !visible);
    let radius = run.modes.dig_radius;
    frame_keys(&mut run, &pad(PadButton::DpadUp));
    assert_eq!(run.modes.dig_radius, radius);
}

/// Plan 0077 Phase 5 done-when: with the menu closed the wheel and `DpadUp` leave the dig
/// radius as it was; `Tab`, `dig`, `Enter`, `Up` still steps it; `--keys` lists it under
/// `moving` with no key.
#[test]
fn the_dig_radius_is_menu_only() {
    use svet_app::PadButton;
    let mut run = bare_run(carved_rock());
    let radius = run.modes.dig_radius;
    let mut wheel = Input::default();
    wheel.add_scroll(1.0);
    frame_keys(&mut run, &wheel);
    frame_keys(&mut run, &pad(PadButton::DpadUp));
    assert_eq!(run.modes.dig_radius, radius);
    frame_keys(&mut run, &pressed(KeyCode::Escape));
    assert!(!run.modes.walkers.belt.on);
    frame_keys(&mut run, &pressed(KeyCode::Tab));
    search(&mut run, "dig");
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(run.menu.editing());
    // keys:typed-begin
    frame_keys(&mut run, &pressed(KeyCode::ArrowUp));
    // keys:typed-end
    assert_eq!(run.modes.dig_radius, radius + crate::edits::DIG_STEP);
    let args = crate::cli::parse_args_from(vec!["--keys".to_owned()]).expect("parses");
    let tree = crate::hud::menu::keys_text(&args);
    let moving = tree
        .split("\nmoving\n")
        .nth(1)
        .and_then(|t| t.split("\ncamera and paths\n").next())
        .expect("the moving group");
    let row = moving
        .lines()
        .find(|l| l.trim_start().starts_with("dig radius"))
        .expect("a dig radius row");
    assert!(row.trim_end().ends_with(" menu"), "{row}");
}

/// `Enter` starts the readings; `F1` opens the Keys page and starts none.
#[test]
fn the_readings_moved_to_enter() {
    let mut run = bare_run(carved_rock());
    frame_keys(&mut run, &pressed(KeyCode::F1));
    assert_eq!(run.menu.page(), Some(PageId::Keys));
    assert!(run.samples.is_none());
    frame_keys(&mut run, &pressed(KeyCode::F1));
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(run.samples.is_some());
}

/// The banner at a run's start holds the row `Tab menu, F1 keys` and loses it after
/// `hud::BANNER_MS`; under `--tester` it never shows.
#[test]
fn the_start_banner_names_the_menu_keys() {
    let mut run = bare_run(carved_rock());
    run.start = crate::now();
    let has = |run: &Run| {
        run.banner()
            .unwrap()
            .lines()
            .any(|l| l == "Tab menu, F1 keys")
    };
    assert!(has(&run), "{}", run.banner().unwrap());
    run.start =
        crate::now() - std::time::Duration::from_secs_f64(crate::hud::BANNER_MS / 1e3 + 0.001);
    assert!(!has(&run));
    let mut tester = bare_run(carved_rock());
    tester.args.tester = true;
    tester.start = crate::now();
    tester.player = Some(crate::path::PathPlayer::new(
        &crate::path::CAVE,
        crate::path::PathMode::Tour,
    ));
    assert!(!has(&tester), "{}", tester.banner().unwrap());
}

/// With sixty 16.7 ms frames recorded and the `Tab` settings drawer open, the overlay's row 0
/// holds the left-docked `SETTINGS` title and ends at the window's last whole column with
/// `fps 59.9  frame 16.7 ms p99 16.7`, while the drawer's backdrop width stays `<= DRAWER_COLS`
/// (`56` cols) so the live 3D viewport remains visible on the right.
#[test]
fn the_readout_shows_with_the_menu_open() {
    const READOUT: &str = "fps 59.9  frame 16.7 ms p99 16.7";
    for stats in [true, false] {
        let mut run = bare_run(carved_rock());
        run.hud = super::hud_feed::Hud::new(stats);
        for _ in 0..60 {
            run.hud.frames.record(0.0167);
        }
        frame_keys(&mut run, &pressed(KeyCode::Tab));
        assert!(run.wants_free_cursor(), "Tab drawer unlocks Cursor::Free");
        assert_eq!(
            Overlay::of(false, run.menu.is_open(), run.hud.visible),
            Overlay::Menu
        );
        run.write_menu();
        let b_wide = run.place_menu([2530, 1378]);
        assert!(b_wide.cols as usize <= crate::hud::menu::DRAWER_COLS);
        let row0 = run.hud.overlay.lines().next().unwrap();
        assert!(row0.trim_start().starts_with("SETTINGS"), "{row0:?}");
        assert!(row0.ends_with(READOUT), "{row0:?}");
        assert_eq!(row0.len(), 105, "ends at the last whole column: {row0:?}");
        assert_eq!(run.hud.overlay_colors[0], svet_render::hud::HudColor::White);
        let b_hd = run.place_menu([1280, 720]);
        assert!(b_hd.cols as usize <= crate::hud::menu::DRAWER_COLS);
        let row0 = run.hud.overlay.lines().next().unwrap();
        assert!(row0.trim_start().starts_with("SETTINGS"), "{row0:?}");
        assert!(row0.ends_with(READOUT), "{row0:?}");
        assert_eq!(row0.len(), 80);
    }
    let mut run = bare_run(carved_rock());
    run.hud = super::hud_feed::Hud::new(false);
    assert_eq!(Overlay::of(false, false, false), Overlay::Banner);
    run.write_banner();
    assert!(!run.hud.banner.contains("fps"), "{}", run.hud.banner);
}

pub(super) use super::menu_edit_tests::{select, selected_row};
