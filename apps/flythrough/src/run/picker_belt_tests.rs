//! Belt overlay layout, async icon arrival, pad placement, removal and cap tests.

use super::picker_tests::{
    cave_table, click, enter_slot, entry, frame_keys, look, notice, pad, picker_run, pressed,
    rock_box, wheel_down,
};
use super::*;
use crate::entities::belt::{self, BELT_ROWS, Item};
use crate::entities::library;
use crate::hud::menu::{Activated, PageId};
use crate::run::hud_feed::Overlay;
use crate::test_support::bare_run;
use svet_app::{Axis, Input, KeyCode, MouseButton, PadButton};

/// The cell words of `text` (one row a line, white) with `colors` per row and `paint`
/// laid over them, as the overlay writes them: rows of `svet_render::hud::GRID_COLS` words.
fn cell_words(
    text: &str,
    colors: &[svet_render::hud::HudColor],
    paint: svet_render::hud::HudPaint<'_>,
) -> Vec<u32> {
    let cols = svet_render::hud::GRID_COLS as usize;
    let mut cells = vec![0u32; text.split('\n').count().max(45) * cols];
    for (r, line) in text.split('\n').enumerate() {
        for (c, b) in line.bytes().enumerate().take(cols) {
            cells[r * cols + c] = u32::from(b) | (colors[r] as u32) << 8;
        }
    }
    paint.apply(&mut cells);
    cells
}

/// Phase 5 done-when, re-asserted whole at Phase 7: in the mode at 1280 x 720 (80 x 45 cells
/// at the HUD's scale 2) the belt's rows are the overlay's last seven, centred: the name row,
/// slot 1's frame top, the nine slots' digits, their names, two blank rows, the frame's
/// bottom; slot 1 framed by `+ - |`, and in the cell words the overlay writes every `+`, `-`
/// and `|` cell yellow and every other belt cell white; the backdrop's box under the slot
/// rows; the name row reads `walker` (yellow) for `BANNER_MS` after a wheel step and is blank
/// after; out of the mode the overlay has no belt rows and the stats overlay is as `F2` left
/// it.
#[test]
fn the_belt_draws_its_slots() {
    let mut run = picker_run();
    let stats = run.hud.visible;
    frame_keys(&mut run, &wheel_down());
    let w = &run.modes.walkers;
    let at = w.belt.changed_at.expect("a change");
    let draw = |now: f64| {
        let mut text = String::from("row a\nrow b");
        let mut colors = vec![svet_render::hud::HudColor::White; 2];
        let mut paint = belt::Paint::default();
        let b = belt::append_belt(
            &mut text,
            &mut colors,
            (80, 45),
            &run.modes,
            now,
            crate::hud::BANNER_MS,
            &mut paint,
        );
        (text, colors, b, paint)
    };
    let (text, colors, b, paint) = draw(at + crate::hud::BANNER_MS - 1.0);
    let rows: Vec<&str> = text.split('\n').collect();
    assert_eq!((rows.len(), colors.len()), (45, 45));
    assert_eq!(&rows[..3], ["row a", "row b", ""]);
    let belt = &rows[45 - BELT_ROWS..];
    let pad = |n: usize| " ".repeat(n);
    assert_eq!(belt[0], format!("{}walker", pad(4 + (72 - 6) / 2)));
    assert_eq!(belt[1], format!("{}+------+", pad(4)));
    let digits: String = (1..=9).map(|d| format!(" {d}      ")).collect();
    assert_eq!(
        belt[2],
        format!("{}|1     |{}", pad(4), &digits[8..]).trim_end()
    );
    assert!(
        belt[3].starts_with(&format!("{}|walker|", pad(4))),
        "{}",
        belt[3]
    );
    assert_eq!(&belt[3][12..], " slime   spider");
    assert_eq!(belt[4], format!("{}|      |", pad(4)));
    assert_eq!(belt[5], belt[4]);
    assert_eq!(belt[6], belt[1]);
    use svet_render::hud::HudColor::{White, Yellow};
    assert_eq!(
        &colors[45 - BELT_ROWS..],
        [Yellow, White, White, White, White, White, White]
    );
    assert!(paint.tiles.is_empty(), "no icon has arrived");
    let cells = cell_words(&text, &colors, paint.with(&[b]));
    let cols = svet_render::hud::GRID_COLS as usize;
    let mut framed = 0;
    for (r, line) in rows.iter().enumerate().skip(45 - BELT_ROWS + 1) {
        for c in 0..80 {
            let byte = line.as_bytes().get(c).copied().unwrap_or(b' ');
            let color = (cells[r * cols + c] >> 8) & 0xff;
            let frame = matches!(byte, b'+' | b'-' | b'|');
            framed += usize::from(frame);
            let want = if frame { Yellow } else { White } as u32;
            assert_eq!(color, want, "cell ({c}, {r}) {:?}", byte as char);
        }
    }
    assert_eq!(framed, 2 * 8 + 2 * 4, "the selected slot's frame");
    assert_eq!(
        b,
        svet_render::hud::HudBox {
            col: 3,
            row: 39,
            cols: 74,
            rows: 6
        }
    );
    let (text, _, _, _) = draw(at + crate::hud::BANNER_MS + 1.0);
    assert_eq!(text.split('\n').nth(45 - BELT_ROWS), Some(""));

    let (text, colors) = (run.hud.text.clone(), run.hud.colors.clone());
    assert!(run.belt_rows([1280, 720], false).is_some());
    frame_keys(&mut run, &pressed(KeyCode::Escape));
    run.hud.text = text.clone();
    run.hud.colors = colors.clone();
    assert_eq!(run.belt_rows([1280, 720], false), None);
    assert_eq!((&run.hud.text, &run.hud.colors), (&text, &colors));
    assert_eq!(run.hud.visible, stats);
}

/// Phase 7 done-when 3: on the first frame in the mode the walker's icon has not arrived
/// (asked for at the library's build, taken at a later poll), so slot 1 lays no tile and
/// shows `walker`; once the worker's icon is taken the belt lays tile `walker`'s entry index
/// over the slot's 4 x 4 block (the tile bit in those cell words) and drops the slot's name,
/// and the chooser lays the same tile at the entry's first line; the overlay is handed the
/// icon once. A reload of the walker's rig that changes its model (a pivot moved) forgets the
/// icon until the new one arrives, under the same tile index.
#[test]
fn the_icon_arrives_after_the_words() {
    let from = std::path::Path::new(library::DEFAULT_DIR);
    let dir = std::env::temp_dir().join(format!("svet-icon-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for name in ["walker", "spider"] {
        std::fs::create_dir_all(dir.join(name)).expect("dir");
        for ext in ["rig", "vox"] {
            let f = format!("{name}/{name}.{ext}");
            std::fs::copy(from.join(&f), dir.join(&f)).expect("copied");
        }
    }
    let mut run = bare_run(rock_box(&cave_table(), 60));
    run.modes.walkers = crate::entities::Walkers::default().with_library(library::scan(&dir));
    run.poll_viewer(0.0);
    frame_keys(&mut run, &wheel_down());
    let wi = run
        .modes
        .walkers
        .belt
        .entry()
        .expect("slot 1 holds the walker");
    let belt_of = |run: &Run| {
        let (mut text, mut colors) = (String::new(), Vec::new());
        let mut paint = belt::Paint::default();
        let b = belt::append_belt(
            &mut text,
            &mut colors,
            (80, 45),
            &run.modes,
            0.0,
            crate::hud::BANNER_MS,
            &mut paint,
        );
        (text, colors, b, paint)
    };
    let (text, _, _, paint) = belt_of(&run);
    assert!(!run.modes.walkers.icons.ready(wi));
    assert!(paint.tiles.is_empty());
    assert!(text.split('\n').nth(45 - 4).unwrap().contains("|walker|"));

    run.modes.walkers.icons.wait();
    assert!(run.modes.walkers.icons.ready(wi));
    let (text, colors, b, paint) = belt_of(&run);
    let tile = svet_render::hud::HudTile {
        col: 4 + 2,
        row: (45 - BELT_ROWS + 2) as u32,
        index: wi as u32,
    };
    assert_eq!(paint.tiles, [tile]);
    assert!(!text.split('\n').nth(45 - 4).unwrap().contains("walker"));
    let cells = cell_words(&text, &colors, paint.with(&[b]));
    let cols = svet_render::hud::GRID_COLS as usize;
    for r in 0..45 {
        for c in 0..80 {
            let inside = (6..10).contains(&c) && (40..44).contains(&r);
            let bit = cells[r * cols + c] & svet_render::hud::TILE_BIT != 0;
            assert_eq!(bit, inside, "cell ({c}, {r})");
        }
    }
    let ups: Vec<u32> = run.modes.walkers.icons.uploads().map(|(i, _)| i).collect();
    assert_eq!(ups, [wi as u32]);
    assert_eq!(
        run.modes.walkers.icons.uploads().count(),
        0,
        "handed over once"
    );
    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    let mut paint = belt::Paint::default();
    run.menu.write_with(
        &run.modes,
        &run.run_view(),
        None,
        &mut String::new(),
        &mut Vec::new(),
        &mut paint,
    );
    assert_eq!(
        paint
            .tiles
            .iter()
            .map(|t| (t.col, t.index))
            .collect::<Vec<_>>(),
        [(2, wi as u32)]
    );
    frame_keys(&mut run, &pressed(KeyCode::Escape));

    let rig = dir.join("walker/walker.rig");
    let text = std::fs::read_to_string(&rig).expect("reads");
    let moved = text.replace("pivot 3 3 0 detail 2", "pivot 3 3 1 detail 2");
    assert_ne!(moved, text, "the head's pivot line");
    std::fs::write(&rig, moved).expect("saved");
    std::fs::File::options()
        .write(true)
        .open(&rig)
        .expect("opens")
        .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10))
        .expect("stamped");
    run.poll_viewer(1000.0);
    assert!(
        !run.modes.walkers.icons.ready(wi),
        "the old icon is forgotten"
    );
    run.modes.walkers.icons.wait();
    assert!(run.modes.walkers.icons.ready(wi));
    let ups: Vec<u32> = run.modes.walkers.icons.uploads().map(|(i, _)| i).collect();
    assert_eq!(ups, [wi as u32], "the same tile index");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Phase 5 done-when: on the pad, `DpadRight` enters the mode at slot 2, `DpadLeft` back to
/// 1, `West` turns the ghost (the cutaway as it was), `R2` places, `East` ends the mode;
/// `Start`, the `entities` row, `choose an entity` and `South` on the spider reach the mode
/// at the spider's slot.
#[test]
fn the_pad_places_from_the_view() {
    let mut run = picker_run();
    look(&mut run, [0.0, 0.0, 9.0], -40.0);
    frame_keys(&mut run, &pad(PadButton::DpadRight));
    assert!(run.modes.walkers.belt.on);
    assert_eq!(run.modes.walkers.belt.selected, 1);
    frame_keys(&mut run, &pad(PadButton::DpadLeft));
    assert_eq!(run.modes.walkers.belt.selected, 0);
    assert!(run.modes.walkers.preview.is_some());
    let cutaway = run.modes.row(crate::hud::HudRow::Controls);
    frame_keys(&mut run, &pad(PadButton::West));
    assert_eq!(run.modes.walkers.belt.turn, 1);
    assert_eq!(run.modes.row(crate::hud::HudRow::Controls), cutaway);
    let mut r2 = Input::default();
    r2.set_axis(Axis::TriggerR, 1.0);
    frame_keys(&mut run, &r2);
    assert_eq!(run.modes.walkers.placed.len(), 1);
    frame_keys(&mut run, &Input::default());
    frame_keys(&mut run, &pad(PadButton::East));
    assert!(!run.modes.walkers.belt.on && run.modes.walkers.preview.is_none());
    assert_eq!(run.modes.walkers.placed.len(), 1);

    frame_keys(&mut run, &pad(PadButton::Start));
    let at = crate::hud::menu::Group::ALL
        .iter()
        .position(|&g| g == crate::hud::menu::Group::Entities)
        .expect("a group");
    for _ in 0..at {
        frame_keys(&mut run, &pad(PadButton::DpadDown));
    }
    frame_keys(&mut run, &pad(PadButton::South));
    assert_eq!(
        run.menu.page(),
        Some(PageId::Group(crate::hud::menu::Group::Entities))
    );
    run.write_menu();
    assert!(
        run.hud
            .text
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("> choose an entity"),
        "{}",
        run.hud.text
    );
    frame_keys(&mut run, &pad(PadButton::South));
    assert_eq!(run.menu.page(), Some(PageId::Entities));
    frame_keys(&mut run, &pad(PadButton::DpadDown));
    frame_keys(&mut run, &pad(PadButton::DpadDown));
    frame_keys(&mut run, &pad(PadButton::South));
    let spider = entry(&run, "spider");
    let w = &run.modes.walkers;
    assert!(!run.menu.is_open() && w.belt.on);
    assert_eq!(w.belt.entry(), Some(spider));
}

/// Phase 3 done-when, in the mode: with three placed and the crosshair on the second,
/// `Delete` removes the second only, with the menu closed, in placement mode and with the
/// chooser open; `4` afterwards removes the third out of the mode, and in the mode selects
/// slot 4 and removes nothing (Phase 9 (1)).
#[test]
fn the_remove_key_takes_the_aimed_entity() {
    for state in ["closed", "placing", "open"] {
        let mut run = picker_run();
        let ids = three_in_a_row(&mut run);
        match state {
            "placing" => enter_slot(&mut run, 2),
            "open" => run.act(crate::toggles::Act::Picker),
            _ => {}
        }
        frame_keys(&mut run, &pressed(KeyCode::Delete));
        let placed = |run: &Run| {
            run.modes
                .walkers
                .placed
                .iter()
                .map(|p| p.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(placed(&run), [ids[0], ids[2]], "{state}");
        assert!(run.modes.walkers.set.get(ids[1]).is_none());
        assert_eq!(run.menu.is_open(), state == "open");
        assert_eq!(run.modes.walkers.belt.on, state == "placing");
        if state == "open" {
            // `4` types into the open menu's search: close it first.
            frame_keys(&mut run, &pressed(KeyCode::Escape));
        }
        frame_keys(&mut run, &pressed(KeyCode::Digit4));
        if state == "placing" {
            assert_eq!(placed(&run), [ids[0], ids[2]], "{state}");
            assert_eq!(run.modes.walkers.belt.selected, 3);
        } else {
            assert_eq!(placed(&run), [ids[0]], "{state}");
        }
    }
}

/// Three walkers standing on the floor across the view, the second dead ahead; `4`'s marks
/// pushed as a placement pushes them.
pub(super) fn three_in_a_row(run: &mut Run) -> Vec<svet_entity::EntityId> {
    let table = run.world.materials().clone();
    let walker = entry(run, "walker");
    let ids = [-12.0, 0.5, 12.0].map(|y| {
        run.modes
            .walkers
            .place_entry(&table, walker, [20.0, y, -8.0], 0.0)
            .expect("placed")
    });
    run.modes.walkers.newest.extend([true; 3]);
    run.aim_entities();
    assert_eq!(run.modes.walkers.aimed, Some(ids[1]));
    ids.to_vec()
}

/// Phase 3 done-when: from the Keys page `` ` `` shows the chooser (no ghost: the chooser
/// only chooses); `F1` from it shows the Keys page; `Esc` closes, and the stats overlay is as
/// `F2` left it, in both states of it.
#[test]
fn the_overlay_shows_one_panel() {
    for stats in [false, true] {
        let mut run = picker_run();
        run.hud.visible = stats;
        frame_keys(&mut run, &pressed(KeyCode::F1));
        assert_eq!(run.menu.page(), Some(PageId::Keys));
        frame_keys(&mut run, &pressed(KeyCode::Backquote));
        assert_eq!(run.menu.page(), Some(PageId::Entities));
        assert!(run.modes.walkers.preview.is_none());
        assert_eq!(Overlay::of(false, run.menu.is_open(), stats), Overlay::Menu);
        frame_keys(&mut run, &pressed(KeyCode::F1));
        assert_eq!(run.menu.page(), Some(PageId::Keys));
        assert_eq!(run.modes.walkers.set.len(), 0);
        frame_keys(&mut run, &pressed(KeyCode::Escape));
        assert!(!run.menu.is_open());
        assert_eq!(run.hud.visible, stats);
    }
}

/// Phase 3 done-when, in the mode: with `MAX_ENTITIES` (512) placed the mode shows no ghost
/// and the notice row reads `entities 512/512 full`; a click places nothing.
#[test]
fn the_caps_hold_with_a_ghost() {
    let mut run = picker_run();
    let table = run.world.materials().clone();
    let walker = entry(&run, "walker");
    for i in 0..svet_render::entities::MAX_ENTITIES {
        let feet = [(i % 24) as f32 * 6.0, (i / 24) as f32 * 6.0 - 24.0, -8.0];
        run.modes
            .walkers
            .place_entry(&table, walker, feet, 0.0)
            .expect("placed");
    }
    frame_keys(&mut run, &wheel_down());
    assert!(run.modes.walkers.belt.on);
    assert!(run.modes.walkers.preview.is_none());
    assert_eq!(notice(&run), Some("entities 512/512 full"));
    frame_keys(&mut run, &click(MouseButton::Left));
    assert_eq!(
        run.modes.walkers.placed.len(),
        svet_render::entities::MAX_ENTITIES
    );
    assert_eq!(
        run.modes.walkers.set.len(),
        svet_render::entities::MAX_ENTITIES
    );
    assert_eq!(notice(&run), Some("entities 512/512 full"));
}

/// Phase 3 and 5 done-when: under `--tester` `` ` ``, the wheel and `2` map to no tester
/// action, so the tester has no chooser and no placement mode; and an entry in error handed
/// over from the chooser stands no ghost and says its error in the notice row.
#[test]
fn the_tester_has_no_picker_and_an_entry_in_error_refuses() {
    use crate::path::{TesterInput, tester_action};
    assert_eq!(tester_action(TesterInput::Key(KeyCode::Backquote)), None);
    assert_eq!(tester_action(TesterInput::Key(KeyCode::Digit2)), None);
    let mut run = picker_run();
    run.args.tester = true;
    frame_keys(&mut run, &wheel_down());
    frame_keys(&mut run, &pressed(KeyCode::Digit2));
    assert!(!run.modes.walkers.belt.on && run.modes.walkers.preview.is_none());
    run.args.tester = false;

    let spider = entry(&run, "spider");
    run.act(crate::toggles::Act::Picker);
    run.menu_act(Activated::Choose {
        item: Item::Entity(spider),
    });
    let words = notice(&run).expect("the refusal");
    assert!(
        words.starts_with("spider: ") && words.contains("crystal"),
        "{words}"
    );
    assert!(run.modes.walkers.belt.on);
    assert!(run.modes.walkers.placed.is_empty() && run.modes.walkers.preview.is_none());
}

/// Plan 0166 Phase 3: `Shift` + `Ctrl` (left or right modifiers) flies at `32x` turbo (`8x`
/// `Shift` boost) and drops immediately back to `4x` when `Ctrl` is released; `Shift` alone does
/// not intercept mouse wheel events, while `RMB` + wheel scales flight speed without opening the
/// belt and posts a HUD speed notice mentioning `Shift` and `Shift+Ctrl`.
#[test]
fn shift_ctrl_turbo_flight_and_rmb_wheel_speed_notice() {
    for (shift, ctrl) in [
        (KeyCode::ShiftLeft, KeyCode::ControlLeft),
        (KeyCode::ShiftRight, KeyCode::ControlRight),
    ] {
        let mut run = picker_run();
        let x0 = run.fly.camera.position.x;
        let mut i = Input::default();
        i.key_down(KeyCode::KeyW);
        i.key_down(shift);
        i.key_down(ctrl);
        run.flight_step(&i, 0.1);
        let turbo_dx = (run.fly.camera.position.x - x0).abs();
        assert!(
            (turbo_dx - 96.0).abs() < 1e-3,
            "{shift:?}+{ctrl:?} must fly 96 voxels in 0.1 s (32x base), got {turbo_dx}"
        );

        let x1 = run.fly.camera.position.x;
        i.key_up(ctrl);
        run.flight_step(&i, 0.1);
        let boost_dx = (run.fly.camera.position.x - x1).abs();
        assert!(
            (boost_dx - 12.0).abs() < 1e-3,
            "releasing {ctrl:?} must drop immediately to 12 voxels in 0.1 s (4x), got {boost_dx}"
        );
    }

    // Shift + wheel does not hijack wheel input: belt opens and speed_scale stays 1.0.
    let mut shift_run = picker_run();
    assert!(!shift_run.modes.walkers.belt.on);
    let mut shift_wheel = Input::default();
    shift_wheel.key_down(KeyCode::ShiftLeft);
    shift_wheel.add_scroll(4.0);
    shift_run.flight_step(&shift_wheel, 0.0);
    assert_eq!(shift_run.fly.speed_scale(), 1.0);
    assert!(
        shift_run.modes.walkers.belt.on,
        "Shift alone must not suppress wheel belt entry"
    );

    // RMB + wheel scales flight speed without opening belt and posts the Shift / Shift+Ctrl HUD notice.
    let mut rmb_run = picker_run();
    let mut rmb_wheel = Input::default();
    rmb_wheel.button_down(MouseButton::Right);
    rmb_wheel.add_scroll(4.0);
    rmb_run.flight_step(&rmb_wheel, 0.0);
    assert!(
        !rmb_run.modes.walkers.belt.on,
        "RMB+Wheel must not open belt"
    );
    assert!(
        rmb_run.fly.speed_scale() > 1.5,
        "RMB+Wheel must increase fly speed_scale, got {}",
        rmb_run.fly.speed_scale()
    );
    let words = notice(&rmb_run).expect("speed change notice");
    assert!(
        words.starts_with("fly speed ")
            && words.contains("m/s")
            && words.contains("Shift")
            && words.contains("Shift+Ctrl"),
        "unexpected speed notice: {words}"
    );
}
