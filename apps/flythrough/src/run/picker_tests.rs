//! The run's tests of the chooser and placement mode (Plan 0077 Phases 3 and 5): the wheel,
//! the digits and the pad on the belt, the chooser's hand-over, where the ghost stands, the
//! clicks, the remove key, the one panel, the caps and the tester's filter. A rock box with
//! the walker's rows around the camera, the committed library scanned against the cave's table
//! (the walker builds; the spider is in error, since the bare `cave_materials()` lacks the
//! showcase's rows it names), unless a test names another. A run's own table holds those rows
//! (`setup::world_table`), so there the spider builds on every source.

use super::picker_belt_tests::three_in_a_row;
use super::*;
use crate::entities::belt::{self, BELT_ROWS, Item};
use crate::entities::library;
use crate::hud::menu::{PageId, Row};
use crate::test_support::bare_run;
use svet_app::{Flow, Input, KeyCode, MouseButton, PadButton};
use svet_world::{
    ChunkExtent, EditOp, FIXED_ONE, Fixed3, MaterialTable, Mode, OpResult, World, WorldWriter,
};

/// A rock box of `table` hollow over `[-8, x_end) x [-30, 30) x [-8, 30)`: the floor's top at
/// z = -8, the far wall's face at x = `x_end`.
pub(super) fn rock_box(table: &MaterialTable, x_end: i64) -> WorldWriter {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &svet_world::UniformSource(crate::cave::ROCK),
        table,
    )
    .into_writer();
    writer
        .apply(&EditOp::box_(
            Fixed3([-8, -30, -8].map(|v: i64| v * FIXED_ONE)),
            Fixed3([x_end, 30, 30].map(|v: i64| v * FIXED_ONE)),
            Mode::Carve,
        ))
        .expect("resident");
    writer
}

/// The cave's table with the sample entities' rows.
pub(super) fn cave_table() -> MaterialTable {
    library::with_entity_materials(&crate::cave_materials())
}

/// A run in `writer`'s world with the committed library built against its table.
pub(super) fn run_in(writer: WorldWriter) -> Run {
    let mut run = bare_run(writer);
    let lib = library::scan(std::path::Path::new(library::DEFAULT_DIR));
    run.modes.walkers = crate::entities::Walkers::default().with_library(lib);
    run.poll_viewer(0.0);
    run
}

/// A run in a 60-voxel rock box of the cave's table: the camera at 0.5 looks along +x at the
/// far wall, 59.5 voxels away.
pub(super) fn picker_run() -> Run {
    run_in(rock_box(&cave_table(), 60))
}

/// One frame's input step: the key step, then interactive flight with what passed; the
/// key step's exit.
pub(super) fn step(run: &mut Run, input: &Input) -> Option<Flow> {
    let (pass, exit) = run.key_step(input);
    if exit.is_none() {
        run.flight_step(pass.input(), 1.0 / 60.0);
    }
    exit
}

pub(super) fn frame_keys(run: &mut Run, input: &Input) {
    assert!(step(run, input).is_none(), "the run goes on");
}

pub(super) fn pressed(k: KeyCode) -> Input {
    let mut i = Input::default();
    i.key_down(k);
    i
}

pub(super) fn pad(b: PadButton) -> Input {
    let mut i = Input::default();
    i.pad_down(b);
    i
}

/// One wheel line toward the user: the belt's next slot.
pub(super) fn wheel_down() -> Input {
    let mut i = Input::default();
    i.add_scroll(-1.0);
    i
}

pub(super) fn click(b: MouseButton) -> Input {
    let mut i = Input::default();
    i.button_down(b);
    i
}

/// The notice row's words, when one is shown.
pub(super) fn notice(run: &Run) -> Option<&str> {
    run.notice.as_ref().map(|(l, _)| l.as_str())
}

/// The library index of the entry named `name`.
pub(super) fn entry(run: &Run, name: &str) -> usize {
    let lib = &run.modes.walkers.library;
    lib.entries
        .iter()
        .position(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name} in the library"))
}

/// The edit ops one server tick of `run` applied.
pub(super) fn tick_ops(run: &mut Run) -> usize {
    let net = run.net.as_mut().unwrap();
    assert_eq!(net.server.tick().logic_error, None);
    crate::test_support::applied(&net.client.poll())
        .into_iter()
        .filter(|r| matches!(r, OpResult::Edit(_)))
        .count()
}

/// The camera at `at`, `pitch_deg` above the horizon, looking along +x.
pub(super) fn look(run: &mut Run, at: [f32; 3], pitch_deg: f32) {
    run.fly.camera.position = svet_render::glam::Vec3::from_array(at);
    run.fly.camera.yaw = 0.0;
    run.fly.camera.pitch = pitch_deg.to_radians();
}

/// Phase 5 done-when, amended by Phase 9 (1): closed, one wheel step enters the mode at slot
/// 1 with the walker's ghost standing and the dig radius unchanged; a second selects slot 2
/// (the spider, in error under the cave's table: no ghost, its reason in the notice); eight
/// more wrap to slot 1; `3` selects the empty slot 3 (no ghost, the name row names it). In the
/// mode `4` selects slot 4 and removes nothing, `1` and `6` select slots 1 and 6 and drop and
/// fire nothing, and `Delete` removes the aimed placed entity. `Esc` ends the mode and the run
/// goes on. Out of the mode `2 3 5 7 8 9` leave the run as it was, `4` removes the newest (its
/// bind's old function), `1` drops a light and `6` fires one; the wheel still enters the mode.
/// A second `Esc` is the quit. No action is `placement mode`.
#[test]
fn the_wheel_and_the_digits_enter_the_mode() {
    let mut run = picker_run();
    let (walker, slime, spider) = (
        entry(&run, "walker"),
        entry(&run, "slime"),
        entry(&run, "spider"),
    );
    let radius = run.modes.dig_radius;
    frame_keys(&mut run, &wheel_down());
    let w = &run.modes.walkers;
    assert!(w.belt.on);
    assert_eq!((w.belt.selected, w.belt.entry()), (0, Some(walker)));
    assert_eq!(w.preview.as_ref().map(|p| p.entry), Some(walker));
    assert_eq!(run.modes.dig_radius, radius);

    frame_keys(&mut run, &wheel_down());
    let w = &run.modes.walkers;
    assert_eq!((w.belt.selected, w.belt.entry()), (1, Some(slime)));
    assert!(w.preview.is_none() && w.set.is_empty());
    let words = notice(&run).expect("the refusal");
    assert!(
        words.starts_with("slime: ") && words.contains("jade"),
        "{words}"
    );
    frame_keys(&mut run, &wheel_down());
    let w = &run.modes.walkers;
    assert_eq!((w.belt.selected, w.belt.entry()), (2, Some(spider)));
    assert!(w.preview.is_none() && w.set.is_empty());
    let words = notice(&run).expect("the refusal");
    assert!(
        words.starts_with("spider: ") && words.contains("crystal"),
        "{words}"
    );
    for _ in 0..7 {
        frame_keys(&mut run, &wheel_down());
    }
    assert_eq!(run.modes.walkers.belt.selected, 0);
    assert!(run.modes.walkers.preview.is_some());

    // Slot 9 is empty in `picker_run` (3 entities + 2 lights + 3 props = 8 default items).
    frame_keys(&mut run, &pressed(KeyCode::Digit9));
    let w = &run.modes.walkers;
    assert_eq!((w.belt.selected, w.belt.item()), (8, None));
    assert!(w.preview.is_none() && w.set.is_empty());
    let (mut text, mut colors) = (String::new(), Vec::new());
    let now = w.belt.changed_at.expect("a change");
    belt::append_belt(
        &mut text,
        &mut colors,
        (80, 45),
        &run.modes,
        now,
        crate::hud::BANNER_MS,
        &mut belt::Paint::default(),
    );
    let name_row = text.lines().nth(45 - BELT_ROWS).expect("the name row");
    assert!(
        name_row.contains("CANNOT PLACE: slot 9 empty"),
        "{name_row:?}"
    );

    // Every digit 1..9 addresses its belt slot directly (never drops/fires/removes lights).
    let ids = three_in_a_row(&mut run);
    let newest = |run: &Run| run.modes.walkers.newest.len();
    let placed = |run: &Run| {
        let w = &run.modes.walkers;
        w.placed.iter().map(|p| p.id).collect::<Vec<_>>()
    };
    for (key, slot) in [
        (KeyCode::Digit4, 3),
        (KeyCode::Digit1, 0),
        (KeyCode::Digit6, 5),
    ] {
        frame_keys(&mut run, &pressed(key));
        let b = &run.modes.walkers.belt;
        assert!(b.on, "{key:?}");
        assert_eq!(b.selected, slot, "{key:?}");
        assert_eq!(placed(&run), ids, "{key:?} removes nothing");
        assert_eq!(newest(&run), 3, "{key:?} drops and fires nothing");
    }
    frame_keys(&mut run, &pressed(KeyCode::Delete));
    assert_eq!(placed(&run), [ids[0], ids[2]]);

    assert_eq!(step(&mut run, &pressed(KeyCode::Escape)), None);
    let w = &run.modes.walkers;
    assert!(!w.belt.on && w.preview.is_none());
    assert_eq!(w.set.len(), 2);

    // Out of placement mode, any digit 1..9 equips/arms its belt slot directly, and re-pressing
    // the armed digit holsters back to SCULPT; Backspace removes newest and menu actions drop/fire.
    frame_keys(&mut run, &pressed(KeyCode::Digit4));
    assert!(run.modes.walkers.belt.on && run.modes.walkers.belt.selected == 3);
    assert_eq!(
        placed(&run),
        [ids[0], ids[2]],
        "4 arms slot 4, removes nothing"
    );
    frame_keys(&mut run, &pressed(KeyCode::Digit4));
    assert!(
        !run.modes.walkers.belt.on,
        "re-pressing armed digit holsters"
    );
    frame_keys(&mut run, &pressed(KeyCode::Backspace));
    assert_eq!(placed(&run), [ids[0]], "Backspace removes newest");
    run.act(crate::toggles::Act::DropLight);
    assert_eq!(
        run.modes.walkers.newest.last(),
        Some(&false),
        "DropLight drops"
    );
    assert_eq!(newest(&run), 2);
    run.act(crate::toggles::Act::FireLight);
    assert_eq!(newest(&run), 3, "FireLight fires");
    assert!(!run.modes.walkers.belt.on);
    frame_keys(&mut run, &wheel_down());
    assert!(run.modes.walkers.belt.on, "the wheel enters");
    assert!(
        crate::toggles::ACTIONS
            .iter()
            .all(|a| a.label != "placement mode")
    );

    assert_eq!(step(&mut run, &pressed(KeyCode::Escape)), None);
    assert_eq!(
        step(&mut run, &pressed(KeyCode::Escape)),
        None,
        "asks first"
    );
    assert_eq!(step(&mut run, &pressed(KeyCode::Escape)), Some(Flow::Exit));
}

/// The chooser's overlay at 1280 x 720 (80 x 45 cells at the menu's scale 2): the rows
/// `Run::place_menu` writes with the belt `Run::chooser_belt` appends under them, the menu's
/// backdrop box and the belt's.
fn chooser_overlay(
    run: &mut Run,
) -> (
    Vec<String>,
    svet_render::hud::HudBox,
    svet_render::hud::HudBox,
) {
    run.write_menu();
    let menu = run.place_menu([1280, 720]);
    let belt = run
        .chooser_belt([1280, 720])
        .expect("the belt under the chooser");
    let rows = run.hud.overlay.split('\n').map(str::to_owned).collect();
    (rows, menu, belt)
}

/// Asserts the chooser's overlay ends in the belt's seven rows in Cyan `FILLING BELT` mode
/// with the selected drop-target card highlighted on `slot` (0-based), the menu's backdrop
/// ending above the belt's pill row.
fn assert_belt_under(run: &mut Run, slot: usize) {
    use svet_render::hud::{HudColor, HudFill};
    let (rows, menu, belt) = chooser_overlay(run);
    assert_eq!(rows.len(), 45);
    let first = 45 - BELT_ROWS;
    assert!(
        rows[first].contains("FILLING BELT"),
        "palette belt pill: {:?}",
        rows[first]
    );
    let want_col = (4 + belt::SLOT_COLS * slot) as u32;
    assert!(
        run.hud.paint.fills.iter().any(|(bx, fill)| {
            bx.col == want_col && bx.row == (first + 2) as u32 && *fill == HudFill::Cyan
        }),
        "slot {} must have Cyan highlight fill",
        slot + 1
    );
    assert!(
        run.hud
            .paint
            .borders
            .iter()
            .any(|bd| bd.box_.col == want_col && bd.color == HudColor::Cyan),
        "slot {} must have Cyan border",
        slot + 1
    );
    assert!(
        menu.row + menu.rows <= first as u32,
        "{menu:?} over the belt"
    );
    assert_eq!(
        belt,
        svet_render::hud::HudBox {
            col: 4,
            row: first as u32 + 2,
            cols: 72,
            rows: 5
        }
    );
}

/// Phase 5 done-when, amended by Phase 9 (2): `` ` `` opens the chooser on the walker, the
/// belt drawn under the panel with its frame on slot 1; `Down` to the spider, `2` with the
/// page open puts the spider in slot 2, moves the frame there, and the page stays; `5` puts
/// it in slot 5 (out of slot 2) and the frame follows; `Enter` on the walker selects the slot
/// that holds it, closes the page and enters the mode with the walker's ghost; `` ` `` in the
/// mode opens the chooser again with the belt under it, the mode and the ghost gone, and
/// `Enter` hands back with the ghost.
#[test]
fn the_chooser_fills_the_belt_and_hands_over() {
    let mut run = picker_run();
    let (walker, spider) = (entry(&run, "walker"), entry(&run, "spider"));
    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_belt_under(&mut run, 0);
    let v = run.run_view();
    let row = |run: &Run| run.menu.selected_row(&run.modes, &v);
    assert!(matches!(row(&run), Some(Row::Item(i)) if i == Item::Entity(walker)));
    frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
    frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
    assert!(matches!(row(&run), Some(Row::Item(i)) if i == Item::Entity(spider)));
    frame_keys(&mut run, &pressed(KeyCode::Digit3));
    assert_eq!(run.modes.walkers.belt.slots[2], Some(Item::Entity(spider)));
    assert_eq!(run.modes.walkers.belt.selected, 2);
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_eq!(notice(&run), Some("spider in slot 3"));
    assert_belt_under(&mut run, 2);
    frame_keys(&mut run, &pressed(KeyCode::Digit5));
    let b = &run.modes.walkers.belt;
    assert_eq!((b.slots[4], b.selected), (Some(Item::Entity(spider)), 4));
    assert_eq!(run.menu.filter(), "");
    assert!(!b.on && run.modes.walkers.preview.is_none());
    assert_belt_under(&mut run, 4);

    // keys:typed-begin
    frame_keys(&mut run, &pressed(KeyCode::ArrowUp));
    frame_keys(&mut run, &pressed(KeyCode::ArrowUp));
    // keys:typed-end
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(!run.menu.is_open());
    let w = &run.modes.walkers;
    assert!(w.belt.on);
    assert_eq!((w.belt.selected, w.belt.entry()), (0, Some(walker)));
    assert_eq!(w.preview.as_ref().map(|p| p.entry), Some(walker));
    assert_eq!(run.chooser_belt([1280, 720]), None, "closed");

    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    let w = &run.modes.walkers;
    assert!(!w.belt.on && w.preview.is_none() && w.set.is_empty());
    assert_belt_under(&mut run, 0);
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    let w = &run.modes.walkers;
    assert!(w.belt.on && !run.menu.is_open());
    assert_eq!(w.preview.as_ref().map(|p| p.entry), Some(walker));
}

/// Done-when 4 of Plan 0083 Phase 7d: with the structures library in the belt (walker,
/// spider, chapel, castle), the entities chooser's cursor on the walker and `4` swaps it with
/// the castle (slot 4 walker, slot 1 castle), the notice says both moves, the frame is on
/// slot 4 and the castle's chooser row reads `slot 1`; `1` with the walker under the cursor
/// swaps them back.
#[test]
fn the_chooser_swaps_an_occupied_slot() {
    use crate::structures as st;
    use std::path::Path;
    let mut table = cave_table();
    st::add_library_rows(Path::new(st::LIBRARY), None, &mut table);
    let mut run = run_in(rock_box(&table, 60));
    run.modes.structures = st::Library::load(Path::new(st::LIBRARY), &table, &cave_table());
    let walker = entry(&run, "walker");
    let castle = run
        .modes
        .structures
        .entries
        .iter()
        .position(|e| e.name == "castle")
        .expect("the castle");
    run.fill_belt();
    assert_eq!(
        run.modes.walkers.belt.slots[4],
        Some(Item::Structure(castle))
    );
    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    let v = run.run_view();
    assert!(matches!(
        run.menu.selected_row(&run.modes, &v),
        Some(Row::Item(i)) if i == Item::Entity(walker)
    ));
    frame_keys(&mut run, &pressed(KeyCode::Digit5));
    let b = &run.modes.walkers.belt;
    assert_eq!(
        (b.slots[0], b.slots[4], b.selected),
        (Some(Item::Structure(castle)), Some(Item::Entity(walker)), 4)
    );
    assert_eq!(notice(&run), Some("slot 5 walker, slot 1 castle"));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    let mut rows = String::new();
    st::words::write_item_rows(&run.modes, castle, &mut rows);
    assert!(rows.ends_with("   slot 1"), "{rows}");
    frame_keys(&mut run, &pressed(KeyCode::Digit1));
    let b = &run.modes.walkers.belt;
    assert_eq!(
        (b.slots[0], b.slots[4], b.selected),
        (Some(Item::Entity(walker)), Some(Item::Structure(castle)), 0)
    );
    assert_eq!(notice(&run), Some("slot 1 walker, slot 5 castle"));
}

/// Phase 9 (4): with `--model` naming the library's own walker rig the library holds one
/// walker entry (`--model`'s, flagged): the belt is the walker in slot 1, the spider in slot
/// 2, slot 3 empty, and the chooser lists two entries.
#[test]
fn a_model_rig_from_the_library_fills_one_slot() {
    let mut run = bare_run(rock_box(&cave_table(), 60));
    let dir = std::path::Path::new(library::DEFAULT_DIR);
    let rig = dir.join("walker/walker.rig");
    let viewer = crate::viewer::Viewer::open(&rig, None).expect("opens");
    let lib = library::scan(dir).with_model(viewer);
    run.modes.walkers = crate::entities::Walkers::default().with_library(lib);
    run.poll_viewer(0.0);
    let (walker, slime, spider) = (
        entry(&run, "walker"),
        entry(&run, "slime"),
        entry(&run, "spider"),
    );
    assert!(run.modes.walkers.library.entries[walker].flagged);
    frame_keys(&mut run, &pressed(KeyCode::Backquote));
    let b = &run.modes.walkers.belt;
    assert_eq!(
        b.slots[..7],
        [
            Some(Item::Entity(walker)),
            Some(Item::Entity(slime)),
            Some(Item::Entity(spider)),
            Some(Item::Light(crate::lights::LightPlaceKind::Analytic)),
            Some(Item::Light(crate::lights::LightPlaceKind::VoxelLamp)),
            Some(Item::Prop(0)),
            Some(Item::Prop(1)),
        ]
    );
    let v = run.run_view();
    let items = run.menu.rows(&run.modes, &v);
    let items: Vec<Item> = items
        .iter()
        .filter_map(|r| match r {
            Row::Item(Item::Entity(i)) => Some(Item::Entity(*i)),
            _ => None,
        })
        .collect();
    assert_eq!(
        items,
        [
            Item::Entity(walker),
            Item::Entity(slime),
            Item::Entity(spider)
        ]
    );
}

fn click_at(run: &mut Run, pos: [f32; 2]) {
    let mut down = Input::default();
    down.set_cursor_pos(Some(pos));
    down.button_down(MouseButton::Left);
    frame_keys(run, &down);
}

fn release_at(run: &mut Run, pos: [f32; 2]) {
    let mut up = Input::default();
    up.set_cursor_pos(Some(pos));
    frame_keys(run, &up);
}

fn drag_hold(run: &mut Run, from: [f32; 2], to: [f32; 2]) {
    click_at(run, from);
    let mut mv = Input::default();
    mv.set_cursor_pos(Some(to));
    mv.button_down(MouseButton::Left);
    mv.end_frame();
    frame_keys(run, &mv);
}

fn drag_drop(run: &mut Run, from: [f32; 2], to: [f32; 2]) {
    drag_hold(run, from, to);
    release_at(run, to);
}

/// Plan 0198 Phase 2: pointer-driven Unified Asset Palette (`B` / `` ` ``) unlocks
/// `Cursor::Free`, pauses `MouseLook` and world clicks, switches tabs, selects cards &
/// previews options without closing, drags `>= 6 px` with `drag_sprite` onto belt slots,
/// swaps slot-to-slot, clears on drag-outside, assigns on click-slot and hover+`1..9` under
/// an active filter, and enters Amber `PLACING` with `Cursor::Grabbed` on `[Place]` or
/// double-click.
#[test]
fn unified_asset_palette_pointer_drag_drop_tabs_and_place() {
    use crate::hud::menu::{
        PaletteTab, Panel,
        palette::{PLACE_BTN_BOX, card_box, option_buttons},
    };
    use crate::structures as st;
    use std::path::Path;

    let mut table = cave_table();
    st::add_library_rows(Path::new(st::LIBRARY), None, &mut table);
    let mut run = run_in(rock_box(&table, 60));
    run.modes.structures = st::Library::load(Path::new(st::LIBRARY), &table, &cave_table());
    run.modes.walkers.refresh_icons(&table);
    st::refresh_icons(&mut run.modes, &table);
    run.modes.walkers.icons.wait();

    let walker = entry(&run, "walker");
    let chapel = run
        .modes
        .structures
        .entries
        .iter()
        .position(|e| e.name == "chapel")
        .expect("chapel");
    let panel = Panel::of(1280, 720);
    let cell_px = (8 * panel.scale) as f32;
    let center_of = |bx: svet_render::hud::HudBox| -> [f32; 2] {
        [
            (panel.col as f32 + bx.col as f32 + bx.cols as f32 * 0.5) * cell_px,
            (panel.row as f32 + bx.row as f32 + bx.rows as f32 * 0.5) * cell_px,
        ]
    };
    let slot_center = |s: usize| -> [f32; 2] {
        let bx = belt::slot_box((panel.cols, panel.rows), s);
        [
            (bx.col as f32 + bx.cols as f32 * 0.5) * cell_px,
            (bx.row as f32 + bx.rows as f32 * 0.5) * cell_px,
        ]
    };

    // Opening with `B` unlocks Cursor::Free and pauses MouseLook.
    assert!(!run.wants_free_cursor());
    frame_keys(&mut run, &pressed(KeyCode::KeyB));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert!(run.wants_free_cursor(), "palette unlocks Cursor::Free");
    let yaw0 = run.fly.camera.yaw;
    let mut look_move = Input::default();
    look_move.add_mouse_delta(120.0, 40.0);
    frame_keys(&mut run, &look_move);
    assert_eq!(
        run.fly.camera.yaw, yaw0,
        "MouseLook paused while palette open"
    );

    // Click Structures tab -> single-click chapel card -> selects without closing & shows options.
    click_at(&mut run, center_of(PaletteTab::Structures.box_()));
    assert_eq!(run.menu.palette.tab, PaletteTab::Structures);
    assert!(run.menu.is_open());

    let card0 = center_of(card_box(0, 0));
    click_at(&mut run, card0);
    release_at(&mut run, card0);
    assert!(run.menu.is_open(), "single-click selects without closing");
    assert!(!run.modes.walkers.belt.on);

    // Click contextual `Clear box` option in inspector without closing palette.
    let opts = option_buttons(Item::Structure(chapel));
    let clear_box_btn = opts
        .iter()
        .find(|(o, _)| *o == crate::hud::menu::PaletteOption::ClearBox)
        .unwrap()
        .1;
    let before_clear = run.modes.clear_box;
    click_at(&mut run, center_of(clear_box_btn));
    assert_eq!(run.modes.clear_box, !before_clear);
    assert!(run.menu.is_open());

    // Drag chapel card >= 6 px -> renders drag_sprite -> drop onto slot 8 assigns without closing.
    let slot8_px = slot_center(7);
    drag_hold(&mut run, card0, slot8_px);
    let sprite = run
        .menu
        .drag_sprite(&run.modes, panel.scale)
        .expect("drag_sprite active once dragged >= 6 px");
    assert_eq!(
        sprite.tile,
        belt::tile_of(&run.modes, Item::Structure(chapel)) as u32
    );
    release_at(&mut run, slot8_px);
    assert_eq!(
        run.modes.walkers.belt.slots[7],
        Some(Item::Structure(chapel))
    );
    assert!(run.menu.is_open(), "drop onto slot keeps palette open");
    assert_eq!(run.menu.drag_sprite(&run.modes, panel.scale), None);

    // Slot-to-slot drag: drag slot 8 onto slot 1 -> swaps slot 8 and slot 1.
    let s1_before = run.modes.walkers.belt.slots[0];
    let slot1_px = slot_center(0);
    drag_drop(&mut run, slot8_px, slot1_px);
    assert_eq!(
        run.modes.walkers.belt.slots[0],
        Some(Item::Structure(chapel))
    );
    assert_eq!(run.modes.walkers.belt.slots[7], s1_before);
    assert!(run.menu.is_open());

    // Drag slot 8 outside belt -> clears slot 8.
    drag_drop(&mut run, slot8_px, [20.0, 20.0]);
    assert_eq!(
        run.modes.walkers.belt.slots[7], None,
        "drag outside clears slot"
    );

    // Click empty slot 8 -> assigns currently selected card (chapel) without closing.
    click_at(&mut run, slot8_px);
    assert_eq!(
        run.modes.walkers.belt.slots[7],
        Some(Item::Structure(chapel))
    );
    assert!(run.menu.is_open());

    // Switch to All tab, type filter "walk" (asset-scoped), hover card 0 + press `9` -> slot 9.
    click_at(&mut run, center_of(PaletteTab::All.box_()));
    // keys:typed-begin
    for k in [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyL, KeyCode::KeyK] {
        frame_keys(&mut run, &pressed(k));
    }
    // keys:typed-end
    assert_eq!(run.menu.filter(), "walk");
    let mut hover_bind = Input::default();
    hover_bind.set_cursor_pos(Some(card0));
    hover_bind.key_down(KeyCode::Digit9);
    frame_keys(&mut run, &hover_bind);
    assert_eq!(run.modes.walkers.belt.slots[8], Some(Item::Entity(walker)));
    assert!(run.menu.is_open());

    // Click [ Place ] -> closes palette, restores Cursor::Grabbed, enters Amber PLACING.
    click_at(&mut run, center_of(PLACE_BTN_BOX));
    assert!(!run.menu.is_open());
    assert!(
        !run.wants_free_cursor(),
        "Cursor::Grabbed restored on Place"
    );
    assert!(run.modes.walkers.belt.on);
    assert_eq!(run.modes.walkers.belt.item(), Some(Item::Entity(walker)));

    // Double-click card 0 -> closes palette, restores Cursor::Grabbed, enters Amber PLACING.
    frame_keys(&mut run, &pressed(KeyCode::KeyB));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    click_at(&mut run, card0);
    assert!(run.menu.is_open(), "first click selects");
    click_at(&mut run, card0);
    assert!(!run.menu.is_open(), "second click within 400 ms places");
    assert!(!run.wants_free_cursor());
    assert!(run.modes.walkers.belt.on);
}

/// The ghost's feet with the camera at `at`, `pitch_deg` above the horizon along +x, in
/// placement mode at the walker's slot (or the slot holding `name`).
fn ghost_feet(run: &mut Run, name: &str, at: [f32; 3], pitch_deg: f32) -> [f32; 3] {
    look(run, at, pitch_deg);
    let i = entry(run, name);
    run.fill_belt();
    let s = run
        .modes
        .walkers
        .belt
        .slot_of(Item::Entity(i))
        .expect("a slot");
    enter_slot(run, s);
    run.modes.walkers.preview.as_ref().expect("a ghost").feet
}

/// Placement mode at slot `s` (0-based): directly equips slot `s` with its digit key.
pub(super) fn enter_slot(run: &mut Run, s: usize) {
    if run.modes.walkers.belt.on && run.modes.walkers.belt.selected == s {
        return;
    }
    frame_keys(run, &pressed(crate::toggles::BELT_KEYS[s]));
}

/// Phase 5 done-when: the camera 1.7 m over the floor looking 40 degrees down (the floor hit
/// about 2.6 m out): the walker's feet on the floor at the view's 3.0 m point, dropped down,
/// within one voxel; the spider's (showcase table) at 1.5 times its longest extent (its
/// rest pose's 6.9 m, so 10.35 m); aimed level at a wall 6 m out, the walker's feet on the floor under the hit moved back by half its
/// footprint; aimed into an empty world with no hit within 30 m, at 3.0 m along the view.
#[test]
fn the_ghost_stands_by_the_rule() {
    let a = 40f32.to_radians();
    let mut run = picker_run();
    let feet = ghost_feet(&mut run, "walker", [0.0, 0.0, 9.0], -40.0);
    let want = [30.0 * a.cos(), 0.0, -8.0];
    assert!(
        (0..3).all(|k| (feet[k] - want[k]).abs() <= 1.0),
        "{feet:?} {want:?}"
    );
    let ex = run
        .modes
        .walkers
        .extent_of(entry(&run, "walker"), &cave_table());
    assert!(ex[2] > ex[0].max(ex[1]) && ex[2] * 1.5 < 30.0, "{ex:?}");
    run.modes.walkers.belt.end();
    let feet = ghost_feet(&mut run, "walker", [0.0, 0.0, 9.0], 0.0);
    let want = [60.0 - 0.5 * ex[0].max(ex[1]), 0.0, -8.0];
    assert!(
        (0..3).all(|k| (feet[k] - want[k]).abs() <= 1.0),
        "{feet:?} {want:?}"
    );

    let mut run = run_in(World::new(&cave_table()).into_writer().0);
    let feet = ghost_feet(&mut run, "walker", [0.0, 0.0, 9.0], 20.0);
    let b = 20f32.to_radians();
    let want = [30.0 * b.cos(), 0.0, 9.0 + 30.0 * b.sin()];
    assert!(
        (0..3).all(|k| (feet[k] - want[k]).abs() < 1e-3),
        "{feet:?} {want:?}"
    );

    let table = library::with_entity_materials(&crate::showcase_materials());
    let mut run = run_in(rock_box(&table, 120));
    let spider = entry(&run, "spider");
    assert!(run.modes.walkers.library.entries[spider].error().is_none());
    let ex = run.modes.walkers.extent_of(spider, &table);
    let near = 1.5 * ex[0].max(ex[1]).max(ex[2]);
    assert!((near - 103.5).abs() < 1.0, "{ex:?}");
    let feet = ghost_feet(&mut run, "spider", [0.0, 0.0, 9.0], -40.0);
    let want = [near * a.cos(), 0.0, -8.0];
    assert!(
        (0..3).all(|k| (feet[k] - want[k]).abs() <= 1.0),
        "{feet:?} {want:?}"
    );
}

/// Plan 0079 Phase 4 done-when 4: the camera 12 m from a flat `-x` wall face (beyond the
/// spider's `near` of about 10.4 m), aiming square at it, in placement mode at the spider's
/// slot (showcase table): the ghost's mover is a surface body attached with normal `(-256, 0,
/// 0)`, its center at the hit moved 6 voxels (1536) along `-x`, its turn taking `+z` to `-x`
/// within 2 per component; the left click leaves that `Placed` with the same state, and the
/// next tick with the wander off keeps it attached with nothing moved. At the same aim the
/// walker's ghost stands on the floor below the hit moved back by half its footprint, a
/// ground body turned about `+z` only.
#[test]
fn a_spider_placed_on_a_wall_is_on_the_wall() {
    let table = library::with_entity_materials(&crate::showcase_materials());
    let mut run = run_in(rock_box(&table, 120));
    assert!(!run.modes.walkers.walking);
    let hit = [120 * FIXED_ONE, 0, 9 * FIXED_ONE];
    let feet = ghost_feet(&mut run, "spider", [0.0, 0.0, 9.0], 0.0);
    assert_eq!(feet, [120.0, 0.0, 9.0]);
    let g = run.modes.walkers.preview.clone().expect("a ghost");
    let m = g.mover.as_ref().expect("a mover");
    let st = *m.surface().expect("a surface body");
    assert!(st.attached);
    assert_eq!(st.normal, [-256, 0, 0]);
    assert_eq!(st.center.0, [hit[0] - 1536, hit[1], hit[2]]);
    let up = m.now.root_q.rotate_vector([0, 0, 256]);
    assert!(
        (0..3).all(|k| (up[k] - [-256, 0, 0][k]).abs() <= 2),
        "{up:?}"
    );
    frame_keys(&mut run, &click(MouseButton::Left));
    let w = &run.modes.walkers;
    let p = w.placed.last().expect("placed");
    assert_eq!((p.id, &p.mover), (g.id, &g.mover));
    let steps = run.modes.walkers.tick(&run.world);
    let (_, s) = steps.iter().find(|(id, _)| *id == g.id).expect("ticked");
    assert!(s.on_surface && s.moved == Fixed3::default(), "{s:?}");

    let ex = run.modes.walkers.extent_of(entry(&run, "walker"), &table);
    let feet = ghost_feet(&mut run, "walker", [0.0, 0.0, 9.0], 0.0);
    let want = [120.0 - 0.5 * ex[0].max(ex[1]), 0.0, -8.0];
    assert!(
        (0..3).all(|k| (feet[k] - want[k]).abs() <= 1.0),
        "{feet:?} {want:?}"
    );
    let g = run.modes.walkers.preview.as_ref().expect("a ghost");
    let m = g.mover.as_ref().expect("a mover");
    assert!(m.ground().is_some());
    let q = m.now.root_q.0;
    assert_eq!((q[1], q[2]), (0, 0), "{q:?}");
    assert_eq!(m.now.root_q.rotate_vector([0, 0, 256]), [0, 0, 256]);
}

/// Phase 5 done-when: the left click leaves one placed walker where the ghost stood (same id,
/// clip and yaw) and a new ghost, and digs nothing; `R` four times (22.5 degree steps, the
/// owner's answer to question 16) then a click places a walker turned 90 degrees from facing
/// and the next ghost keeps the turn; `Right` in the mode changes the ghost's clip and the
/// placed entity keeps it; the right click ends the mode with no fill and no placement.
#[test]
fn a_click_places_and_the_mode_stays() {
    let mut run = picker_run();
    look(&mut run, [0.0, 0.0, 9.0], -40.0);
    frame_keys(&mut run, &wheel_down());
    let g = run.modes.walkers.preview.clone().expect("a ghost");
    frame_keys(&mut run, &click(MouseButton::Left));
    let w = &run.modes.walkers;
    assert_eq!(w.placed.len(), 1);
    let p = &w.placed[0];
    assert_eq!(
        (p.id, p.feet, p.yaw, p.play.clip),
        (g.id, g.feet, g.yaw, g.play.clip)
    );
    let next = w.preview.as_ref().expect("a new ghost");
    assert_ne!(next.id, g.id);
    assert_eq!(notice(&run), Some("placed walker #1 (idle)"));
    assert_eq!(tick_ops(&mut run), 0, "no dig in the mode");

    for _ in 0..4 {
        frame_keys(&mut run, &pressed(KeyCode::KeyR));
    }
    frame_keys(&mut run, &click(MouseButton::Left));
    let eye = run.fly.camera.position.to_array();
    let w = &run.modes.walkers;
    let p = &w.placed[1];
    let turned = p.yaw - crate::entities::facing(p.feet, eye);
    assert!(
        (turned - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
        "{turned}"
    );
    let n = w.preview.as_ref().expect("a ghost");
    let turned = n.yaw - crate::entities::facing(n.feet, eye);
    assert!(
        (turned - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
        "{turned}"
    );

    let before = run.modes.walkers.preview.as_ref().unwrap().play.clip;
    frame_keys(&mut run, &pressed(KeyCode::ArrowRight));
    let after = run.modes.walkers.preview.as_ref().unwrap().play.clip;
    assert_ne!(after, before);
    frame_keys(&mut run, &click(MouseButton::Left));
    assert_eq!(run.modes.walkers.placed[2].play.clip, after);
    assert_eq!(notice(&run), Some("placed walker #3 (walk)"));

    frame_keys(&mut run, &click(MouseButton::Right));
    let w = &run.modes.walkers;
    assert!(!w.belt.on && w.preview.is_none());
    assert_eq!((w.placed.len(), w.set.len()), (3, 3));
    assert_eq!(tick_ops(&mut run), 0, "no fill leaving the mode");
}

/// Phase 6 done-when: in the mode the displays' marks hold the ghost's id alone, outlined
/// and tinted 0.35 in the ghost colour (the frame's first mark colour as `feed` hands it);
/// after a click the placed entity has no mark and the new ghost has it; out of the mode the
/// list is empty.
#[test]
fn the_ghost_is_marked_and_the_placed_are_not() {
    let mut run = picker_run();
    look(&mut run, [0.0, 0.0, 9.0], -40.0);
    frame_keys(&mut run, &wheel_down());
    let ghost = |run: &Run| run.modes.walkers.preview.as_ref().expect("a ghost").id;
    let mark = |color| svet_render::Mark {
        color,
        outline: true,
        tint: 0.35,
    };
    let g = ghost(&run);
    run.modes.walkers.refresh_displays();
    assert_eq!(
        run.modes.walkers.marks(),
        [(g, mark(svet_render::entities::MARK_COLORS[0]))]
    );
    frame_keys(&mut run, &click(MouseButton::Left));
    let red = [1.0, 0.0, 0.0];
    run.modes.walkers.ghost_color = Some(red);
    run.modes.walkers.refresh_displays();
    let next = ghost(&run);
    assert_ne!(next, g);
    assert_eq!(run.modes.walkers.placed[0].id, g);
    assert_eq!(run.modes.walkers.marks(), [(next, mark(red))]);
    frame_keys(&mut run, &click(MouseButton::Right));
    run.modes.walkers.refresh_displays();
    assert_eq!(run.modes.walkers.marks(), []);
}
