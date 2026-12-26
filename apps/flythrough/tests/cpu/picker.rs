//! Unified Asset Palette (`PageId::Palette`, ADR-0140) tests with no GPU run: 3D-icon card
//! grid rendering, Red error styling, asset-scoped filtering, and backquote/digit/Delete routing.

use std::path::{Path, PathBuf};

use flythrough::entities::belt::Item;
use flythrough::entities::library::with_entity_materials;
use flythrough::entities::{self, library};
use flythrough::hud::Modes;
use flythrough::hud::menu::{
    Activated, MENU_COLS, MENU_ROWS, Menu, PageId, PaletteTab, RouteInput, RunView, step, taken,
};
use svet_app::{Input, KeyCode};
use svet_render::{
    hud::{HudColor, HudFill},
    settings::Lighting,
};

fn library_abs(tag: &str) -> library::Library {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("picker-rows-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    let rig = std::fs::read_to_string(from.join("walker/walker.rig")).expect("reads");
    for (name, text) in [
        ("a", rig.replace("vox walker.vox", "vox a.vox")),
        ("b", {
            let mut l: Vec<&str> = rig.lines().collect();
            l[2] = "bogus 1 2 3";
            l.join("\n").replace("vox walker.vox", "vox b.vox") + "\n"
        }),
    ] {
        std::fs::create_dir_all(dir.join(name)).expect("dir");
        std::fs::write(dir.join(format!("{name}/{name}.rig")), text).expect("rig");
        std::fs::copy(
            from.join("walker/walker.vox"),
            dir.join(format!("{name}/{name}.vox")),
        )
        .expect("vox");
    }
    std::fs::create_dir_all(dir.join("spider")).expect("dir");
    for ext in ["rig", "vox"] {
        let f = format!("spider/spider.{ext}");
        std::fs::copy(from.join(&f), dir.join(&f)).expect("copied");
    }
    let mut lib = library::scan(&dir);
    lib.build(&with_entity_materials(&flythrough::showcase_materials()));
    lib
}

fn modes_with(lib: library::Library) -> Modes {
    let mut m = Modes::new(Lighting::default(), 0.0);
    m.walkers = entities::Walkers::default().with_library(lib);
    m
}

/// Plan 0198 Phase 2: `a`, `b` (in error) and `spider` render as a 3D-icon card grid on
/// `PageId::Palette` (`Entities` tab) with `spider` selected in Amber, `b` marked Red, the
/// inspector showing `spider`'s clip and `[ Place ]`, and ready icons placed on cards & inspector.
#[test]
fn the_picker_draws_its_rows() {
    let mut lib = library_abs("rows");
    let v = lib.entries[2].viewer_mut().expect("a rig");
    assert_eq!(v.cycle(1), "clip idle");
    let mut m = modes_with(lib);
    let order = m.walkers.library.order();
    assert_eq!(order, [0, 2, 1]);
    m.walkers.belt.fill(&order, &[]);
    m.walkers
        .refresh_icons(&with_entity_materials(&flythrough::showcase_materials()));
    m.walkers.icons.wait();
    let mut menu = Menu::default();
    menu.open_entities(1);
    assert_eq!(menu.page(), Some(PageId::Palette));
    assert_eq!(menu.palette.tab, PaletteTab::Entities);
    let (mut text, mut colors) = (String::new(), Vec::new());
    let mut paint = entities::belt::Paint::default();
    menu.write_with(
        &m,
        &RunView::default(),
        None,
        &mut text,
        &mut colors,
        &mut paint,
    );
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows.len() <= MENU_ROWS && rows.iter().all(|r| r.len() <= MENU_COLS));
    assert!(rows[0].contains("ASSET PALETTE"), "{}", rows[0]);
    assert!(text.contains("spider"), "{text}");
    assert!(text.contains("Clip: idle"), "{text}");
    assert!(text.contains("[ Place ]"), "{text}");
    // Cards for `a` (tile 0) and `spider` (tile 2) carry their 4x4 icons; `b` (error) carries Red fill.
    assert!(
        paint.tiles.iter().any(|t| t.index == 0),
        "{:?}",
        paint.tiles
    );
    assert!(
        paint.tiles.iter().any(|t| t.index == 2),
        "{:?}",
        paint.tiles
    );
    assert!(
        paint.fills.iter().any(|(_, f)| *f == HudFill::Amber),
        "selected card carries Amber fill"
    );
    assert!(
        paint.fills.iter().any(|(_, f)| *f == HudFill::Red),
        "error card `b` carries Red fill"
    );
}

/// An entity in error renders a Red card & Red error text in the palette inspector and a Red
/// `CANNOT PLACE:` action pill when selected on the belt.
#[test]
fn an_entry_in_error_reads_its_reason_red() {
    let table = with_entity_materials(&flythrough::cave_materials());
    let mut lib = library::scan(Path::new(library::DEFAULT_DIR));
    lib.build(&table);
    let spider = lib
        .entries
        .iter()
        .position(|e| e.name == "spider")
        .expect("spider");
    let err = lib.entries[spider].error().expect("in error").to_owned();
    assert!(err.contains("crystal"), "{err}");
    let line = library::entry_line(&lib.entries[spider], &table);
    assert!(line.starts_with("spider     error: "), "{line}");
    let mut m = modes_with(lib);
    let order = m.walkers.library.order();
    m.walkers.belt.fill(&order, &[]);
    let spider_pos = order.iter().position(|&i| i == spider).unwrap();
    let mut menu = Menu::default();
    menu.open_entities(spider_pos);
    let (mut text, mut colors) = (String::new(), Vec::new());
    let mut paint = entities::belt::Paint::default();
    menu.write_with(
        &m,
        &RunView::default(),
        None,
        &mut text,
        &mut colors,
        &mut paint,
    );
    assert!(
        paint.fills.iter().any(|(_, f)| *f == HudFill::Red),
        "error card in palette must have Red fill"
    );
    assert!(
        paint.spans.iter().any(|(_, c)| *c == HudColor::Red),
        "inspector error reason must have Red span"
    );

    // The belt's action pill with the spider's slot selected shows Red CANNOT PLACE.
    let slot = m
        .walkers
        .belt
        .slot_of(Item::Entity(spider))
        .expect("a slot");
    m.walkers.belt.select(slot, 0.0);
    let (mut text, mut colors) = (String::new(), Vec::new());
    let mut paint = entities::belt::Paint::default();
    entities::belt::append_belt(
        &mut text,
        &mut colors,
        (80, 45),
        &m,
        0.0,
        flythrough::hud::BANNER_MS,
        &mut paint,
    );
    let first = 45 - entities::belt::BELT_ROWS;
    let name_row = text.split('\n').nth(first).expect("the action pill row");
    assert!(
        name_row.contains("CANNOT PLACE: spider:") && name_row.contains(&err[..err.len().min(20)]),
        "{name_row:?}"
    );
    assert_eq!(colors[first], HudColor::Red);
    assert!(
        paint
            .fills
            .iter()
            .any(|(b, f)| b.row as usize == first && *f == HudFill::Red)
    );
}

/// `` ` `` opens `PageId::Palette` from another menu page and toggles it closed; `Delete`
/// passes through; digits `1..9` assign the focused/hovered card while keeping the palette
/// open (even under an active asset filter when search is unfocused).
#[test]
fn the_backquote_and_delete_route() {
    let bq = RouteInput::Key(KeyCode::Backquote);
    let del = RouteInput::Key(KeyCode::Delete);
    assert!(taken(bq, true).menu && !taken(bq, true).pass);
    assert!(taken(bq, false).pass && !taken(bq, false).menu);
    assert!(taken(del, true).pass && !taken(del, true).menu);
    let m = modes_with(library_abs("route"));
    let mut menu = Menu::default();
    menu.open_at(PageId::Keys);
    let mut input = Input::default();
    input.key_down(KeyCode::Backquote);
    let routed = step(&mut menu, &input, &m, &RunView::default());
    assert!(routed.acts.is_empty());
    assert_eq!(menu.page(), Some(PageId::Palette));
    let routed = step(&mut menu, &input, &m, &RunView::default());
    assert!(routed.acts.is_empty());
    assert!(!menu.is_open(), "second backquote closes palette");

    menu.open_entities(1);
    let mut input = Input::default();
    input.key_down(KeyCode::Digit7);
    let routed = step(&mut menu, &input, &m, &RunView::default());
    assert!(
        matches!(
            routed.acts[..],
            [Activated::Assign {
                item: Item::Entity(2),
                slot: 6
            }]
        ),
        "{:?}",
        routed.acts
    );
    assert_eq!(menu.page(), Some(PageId::Palette));
    assert_eq!(menu.filter(), "");

    // Typing an asset filter scopes to assets only; while search is unfocused, `8` still binds.
    for k in [KeyCode::KeyS, KeyCode::KeyP] {
        let mut f = Input::default();
        f.key_down(k);
        step(&mut menu, &f, &m, &RunView::default());
    }
    assert_eq!(menu.filter(), "sp");
    let mut d8 = Input::default();
    d8.key_down(KeyCode::Digit8);
    let routed = step(&mut menu, &d8, &m, &RunView::default());
    assert!(
        matches!(
            routed.acts[..],
            [Activated::Assign {
                item: Item::Entity(2),
                slot: 7
            }]
        ),
        "unfocused digit assigns filtered asset without typing into filter: {:?}",
        routed.acts
    );
    assert_eq!(menu.page(), Some(PageId::Palette));
}
