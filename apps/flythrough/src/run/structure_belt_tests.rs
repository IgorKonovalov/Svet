//! Structure belt, ghost box rule, snap key, placement and logged-stamp tests.

use super::structure_tests::{
    EYE, base_table, click, enter_slot, floor_hit_x, frame_keys, frame_size, look, notice, pressed,
    rock_box, run_in, structure, structure_run, wheel_down, world_table,
};
use super::*;
use crate::entities::belt::{self, BELT_ROWS, Item};
use crate::hud::menu::{Activated, Group, PageId, Row};
use crate::structures::{self as st, CLEAR_MARGIN};
use svet_app::{Input, KeyCode};
use svet_world::{AIR, ChunkExtent, Op};

/// Done-when 4: the belt fills walker, spider, chapel, castle, slot 5 empty; the wheel to slot
/// 3 enters the mode with the chapel's ghost in the set (13 parts: its coarse body and twelve
/// edges, marked in the ghost colour) and nothing placed; `Tab`, `structures`, `choose a structure`, `Down` to the
/// castle and `7` put it in slot 7 with the page staying; `Enter` on the chapel selects slot
/// 3, closes the menu and enters the mode; `` ` `` on the Structures page does the same; the
/// Entities page lists no structure.
#[test]
fn the_belt_holds_a_structure() {
    let mut run = structure_run();
    let walker = run
        .modes
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name == "walker");
    let slime = run
        .modes
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name == "slime");
    let spider = run
        .modes
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name == "spider");
    let (chapel, castle) = (structure(&run, "chapel"), structure(&run, "castle"));
    run.fill_belt();
    let b = &run.modes.walkers.belt;
    assert_eq!(
        b.slots[..9],
        [
            walker.map(Item::Entity),
            slime.map(Item::Entity),
            spider.map(Item::Entity),
            Some(Item::Structure(chapel)),
            Some(Item::Structure(castle)),
            Some(Item::Light(crate::lights::LightPlaceKind::Analytic)),
            Some(Item::Light(crate::lights::LightPlaceKind::VoxelLamp)),
            Some(Item::Prop(0)),
            Some(Item::Prop(1)),
        ]
    );

    look(&mut run, EYE, -40.0);
    for _ in 0..4 {
        frame_keys(&mut run, &wheel_down());
    }
    let w = &mut run.modes.walkers;
    assert!(w.belt.on);
    assert_eq!((w.belt.selected, w.belt.structure()), (3, Some(chapel)));
    let f = w.frame.as_ref().expect("the chapel's frame");
    assert_eq!(f.model.parts().len(), 13);
    let id = f.id;
    assert!(w.set.get(id).is_some());
    assert!(w.placed.is_empty() && w.preview.is_none());
    w.refresh_displays();
    let color = svet_render::entities::MARK_COLORS[0];
    assert!(
        w.marks()
            .iter()
            .any(|(i, m)| *i == id && m.outline && m.color == color),
        "{:?}",
        w.marks()
    );

    // `Tab`, the `structures` group, `choose a structure`.
    frame_keys(&mut run, &pressed(KeyCode::Tab));
    let at = Group::ALL
        .iter()
        .position(|&g| g == Group::Structures)
        .unwrap();
    for _ in 0..at {
        frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
    }
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert_eq!(run.menu.page(), Some(PageId::Group(Group::Structures)));
    let v = run.run_view();
    let labels: Vec<&str> = run
        .menu
        .rows(&run.modes, &v)
        .iter()
        .filter_map(|r| match r {
            Row::Entry(e) => Some(e.label),
            _ => None,
        })
        .collect();
    let choose = labels.iter().position(|&l| l == "choose a structure");
    for _ in 0..choose.expect("the action") {
        frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
    }
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_eq!(
        run.menu.palette.tab,
        crate::hud::menu::PaletteTab::Structures
    );
    assert!(!run.modes.walkers.belt.on, "the menu ends the mode");
    let row = |run: &Run| run.menu.selected_row(&run.modes, &run.run_view());
    assert!(matches!(row(&run), Some(Row::Item(Item::Structure(j))) if j == chapel));
    frame_keys(&mut run, &pressed(KeyCode::ArrowDown));
    assert!(matches!(row(&run), Some(Row::Item(Item::Structure(j))) if j == castle));
    frame_keys(&mut run, &pressed(KeyCode::Digit7));
    let b = &run.modes.walkers.belt;
    assert_eq!(
        (b.slots[4], b.slots[6]),
        (
            Some(Item::Light(crate::lights::LightPlaceKind::VoxelLamp)),
            Some(Item::Structure(castle))
        )
    );
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_eq!(
        notice(&run),
        Some("slot 7 castle, slot 5 emissive voxel lamp")
    );

    // keys:typed-begin
    frame_keys(&mut run, &pressed(KeyCode::ArrowUp));
    // keys:typed-end
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(!run.menu.is_open());
    let b = &run.modes.walkers.belt;
    assert!(b.on);
    assert_eq!((b.selected, b.structure()), (3, Some(chapel)));
    assert!(run.modes.walkers.frame.is_some());

    run.act(crate::toggles::Act::StructurePicker);
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_eq!(
        run.menu.palette.tab,
        crate::hud::menu::PaletteTab::Structures
    );
    frame_keys(&mut run, &pressed(KeyCode::Enter));
    assert!(!run.menu.is_open());
    assert_eq!(run.modes.walkers.belt.structure(), Some(chapel));
    assert!(run.modes.walkers.belt.on);

    run.act(crate::toggles::Act::Picker);
    assert_eq!(run.menu.page(), Some(PageId::Palette));
    assert_eq!(run.menu.palette.tab, crate::hud::menu::PaletteTab::All);
    let rows = run.menu.rows(&run.modes, &run.run_view());
    assert!(
        rows.iter().any(|r| matches!(r, Row::Item(Item::Entity(_))))
            && rows
                .iter()
                .any(|r| matches!(r, Row::Item(Item::Structure(_))))
            && rows.iter().any(|r| matches!(r, Row::Item(Item::Light(_))))
            && rows.iter().any(|r| matches!(r, Row::Item(Item::Prop(_)))),
        "All tab lists entities, structures, lights and props: {rows:?}"
    );
}

/// Done-when 5: the camera 1.7 m over the floor looking 40 degrees down along +x: the chapel's
/// box has its minimum x at the floor hit's voxel, its y centre within a voxel of the hit's y
/// and its base on the floor's top, the eye outside it; `R` swaps its x and y extents and
/// the corner follows; at `structure scale` 2 the box doubles with its corner at the hit;
/// aimed level into an empty world, the corner's x is the view's 3 m point's; a 600-wide box
/// starts at the hit too and does not hold the eye (its base the snap's cap past the world's
/// end, the hit's when free).
#[test]
fn a_structure_stands_by_the_box_rule() {
    let mut run = structure_run();
    let chapel = structure(&run, "chapel");
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 3);
    assert_eq!(run.modes.walkers.belt.structure(), Some(chapel));
    let hit = floor_hit_x().floor() as i32;
    let corner = |run: &Run| run.modes.walkers.frame.as_ref().expect("a frame").corner;
    let c = corner(&run);
    assert_eq!(frame_size(&run), [48, 32, 40]);
    assert_eq!(c[0], hit, "{c:?}");
    assert!((c[1] as f32 + 16.0 - EYE[1]).abs() <= 1.0, "{c:?}");
    assert_eq!(c[2], -8);
    assert!(EYE[0] < c[0] as f32, "the eye is outside the box");

    frame_keys(&mut run, &pressed(KeyCode::KeyR));
    assert_eq!(notice(&run), Some("structure turned 90 degrees"));
    assert_eq!(run.modes.walkers.belt.quarters(), 1);
    let c = corner(&run);
    assert_eq!(frame_size(&run), [32, 48, 40]);
    assert_eq!(c[0], hit, "{c:?}");
    assert!((c[1] as f32 + 24.0 - EYE[1]).abs() <= 1.0, "{c:?}");
    frame_keys(&mut run, &pressed(KeyCode::KeyR));
    frame_keys(&mut run, &pressed(KeyCode::KeyR));
    frame_keys(&mut run, &pressed(KeyCode::KeyR));
    assert_eq!(run.modes.walkers.belt.quarters(), 0);

    let scale = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "structure scale")
        .expect("the toggle");
    run.menu_act(Activated::Step(scale, 1));
    run.sync_ghost();
    assert_eq!(run.modes.structure_scale, 2);
    let f = run.modes.walkers.frame.as_ref().expect("a frame");
    assert_eq!(
        f.model.parts().len(),
        9,
        "a box over 64 a side: its body and its corners"
    );
    assert_eq!(frame_size(&run), [96, 64, 80]);
    let c = corner(&run);
    assert_eq!((c[0], c[2]), (hit, -8));
    assert!((c[1] as f32 + 32.0 - EYE[1]).abs() <= 1.0, "{c:?}");

    // The 600-wide box's footprint runs past the rock box's world, where the ground snap's
    // columns miss: its base is the cap, `FLOOR_DROP` under the hit; freed, it is the hit's.
    let big = run.aim_corner([600, 600, 500]);
    assert_eq!((big[0], big[2]), (hit, -8 - belt::FLOOR_DROP as i32));
    run.modes.snap = belt::Snap::Free;
    let free = run.aim_corner([600, 600, 500]);
    run.modes.snap = belt::Snap::Ground;
    assert_eq!((free[0], free[2]), (hit, -8));
    let inside = (0..3).all(|k| {
        let s = [600, 600, 500][k] as f32;
        (big[k] as f32) <= EYE[k] && EYE[k] < big[k] as f32 + s
    });
    assert!(!inside, "{big:?}");

    let air = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &svet_world::UniformSource(AIR),
        &world_table(),
    );
    let mut dark = run_in(air.into_writer().0);
    look(&mut dark, [0.5, 0.5, 0.5], 0.0);
    let c = dark.aim_corner([48, 32, 40]);
    assert_eq!(c[0], (0.5 + belt::NEAR_MIN).floor() as i32, "{c:?}");
}

/// The belt's digits row drawn for a 100-cell-wide window, and whether a yellow span covers
/// `free` on it.
fn belt_digits(run: &Run) -> (String, bool) {
    let (mut text, mut colors, mut paint) = (String::new(), Vec::new(), belt::Paint::default());
    belt::append_belt(
        &mut text,
        &mut colors,
        (100, 45),
        &run.modes,
        0.0,
        crate::hud::BANNER_MS,
        &mut paint,
    );
    let row = 45 - BELT_ROWS + 2;
    let line = text.lines().nth(row).unwrap_or("").to_owned();
    let yellow = line.find("free").is_some_and(|c| {
        paint.spans.iter().any(|(b, col)| {
            *col == svet_render::hud::HudColor::Yellow
                && b.row as usize == row
                && b.col as usize == c
        })
    });
    (line, yellow)
}

/// Where `stand_box` stands the chapel's box for the run's camera now by `snap`, to the voxel.
fn chapel_corner(run: &Run, snap: belt::Snap) -> [i32; 3] {
    let c = &run.fly.camera;
    let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
    belt::stand_box(eye, fwd, [48.0, 32.0, 40.0], snap, |o, d, m| {
        run.cast_world(o, d, m)
    })
    .map(|v| (v + 1e-3).floor() as i32)
}

/// Done-when 3 of Plan 0083 Phase 7d: in the chapel's slot, looking 20 degrees up at the rock
/// box's ceiling, `F` frees the snap (the HUD row, the notice, `free` in yellow on the belt,
/// the ghost at `stand_box`'s free answer, which is not the ground one); `F` again grounds it;
/// the pad's D-pad up does the same with the menu closed; with the menu open `F` types into
/// the filter and the snap stays; `--keys` lists `snap` with `F`.
#[test]
fn the_snap_key_frees_the_ghost() {
    use crate::hud::HudRow;
    let mut run = structure_run();
    look(&mut run, EYE, 20.0);
    enter_slot(&mut run, 3);
    let corner = |run: &Run| run.modes.walkers.frame.as_ref().expect("a frame").corner;
    let ground = chapel_corner(&run, belt::Snap::Ground);
    let free = chapel_corner(&run, belt::Snap::Free);
    assert_ne!(ground, free);
    assert_eq!(corner(&run), ground);
    assert!(!belt_digits(&run).0.contains("free"));

    frame_keys(&mut run, &pressed(KeyCode::KeyF));
    assert_eq!(run.modes.snap, belt::Snap::Free);
    assert_eq!(
        run.modes.row(HudRow::Structures),
        "clear box on, structure scale 1, snap free, place as stamp, build in stages off, foundation off"
    );
    assert_eq!(notice(&run), Some("snap free"));
    let (digits, yellow) = belt_digits(&run);
    assert!(digits.ends_with(" free") && yellow, "{digits:?}");
    assert_eq!(corner(&run), free);

    frame_keys(&mut run, &pressed(KeyCode::KeyF));
    assert_eq!(notice(&run), Some("snap ground"));
    assert!(run.modes.row(HudRow::Structures).contains("snap ground"));
    assert!(!belt_digits(&run).0.contains("free"));
    assert_eq!(corner(&run), ground);

    let mut up = Input::default();
    up.pad_down(svet_app::PadButton::DpadUp);
    frame_keys(&mut run, &up);
    assert_eq!(run.modes.snap, belt::Snap::Free);
    assert_eq!(corner(&run), free);
    frame_keys(&mut run, &up);
    assert_eq!(run.modes.snap, belt::Snap::Ground);

    frame_keys(&mut run, &pressed(KeyCode::Tab));
    frame_keys(&mut run, &pressed(KeyCode::KeyF));
    assert_eq!(run.menu.filter(), "f");
    assert_eq!(run.modes.snap, belt::Snap::Ground);

    let keys = crate::hud::menu::keys_text(
        &crate::cli::parse_args_from(crate::test_support::argv(&["--keys"])).unwrap(),
    );
    let row = keys
        .lines()
        .find(|l| l.trim_start().starts_with("snap "))
        .expect("the snap row");
    assert!(row.trim_end().ends_with(" F / pad D-pad up"), "{row}");
}

/// Done-when 5 of Plan 0083 Phase 7d: `E` in the chapel's slot submits the stamps the click
/// does (the air box, then the placements), says the click's notice and keeps the mode; in
/// the walker's slot it places `walker #1`; out of the mode it submits nothing and says
/// nothing.
#[test]
fn a_key_places_as_the_click_does() {
    let place = |input: &Input| {
        let mut run = structure_run();
        look(&mut run, EYE, -40.0);
        enter_slot(&mut run, 3);
        frame_keys(&mut run, input);
        run.tick_server();
        assert!(run.modes.walkers.belt.on && run.modes.walkers.frame.is_some());
        (stamps(&run), notice(&run).map(str::to_owned))
    };
    let (by_key, said) = place(&pressed(KeyCode::KeyE));
    let (by_click, clicked) = place(&click());
    assert_eq!(by_key.len(), 5);
    assert_eq!(by_key, by_click);
    assert_eq!(said, clicked);
    let said = said.expect("a notice");
    assert!(
        said.starts_with("placed chapel 4.8 x 3.2 x 4.0 m: 5 ops, "),
        "{said}"
    );

    let mut run = structure_run();
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 0);
    assert_eq!(
        run.modes.walkers.belt.item(),
        Some(Item::Entity(walker_index(&run)))
    );
    frame_keys(&mut run, &pressed(KeyCode::KeyE));
    assert_eq!(run.modes.walkers.placed.len(), 1);
    assert!(
        notice(&run).is_some_and(|n| n.starts_with("placed walker #1")),
        "{:?}",
        notice(&run)
    );
    assert!(run.modes.walkers.belt.on);

    let mut out = structure_run();
    look(&mut out, EYE, -40.0);
    let before = out.notice.clone();
    frame_keys(&mut out, &pressed(KeyCode::KeyE));
    out.tick_server();
    assert!(out.modes.walkers.placed.is_empty());
    assert_eq!(out.net.as_ref().unwrap().server.ops().entries().len(), 0);
    assert_eq!(out.notice, before);
}

fn walker_index(run: &Run) -> usize {
    run.modes
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name == "walker")
        .expect("the walker")
}

/// The run's op log's stamps, in order: each one's prefab id.
pub(super) fn stamps(run: &Run) -> Vec<u64> {
    let net = run.net.as_ref().unwrap();
    net.server
        .ops()
        .entries()
        .iter()
        .filter_map(|e| match e.op() {
            Some(Op::Stamp { prefab, .. }) => Some(*prefab),
            _ => None,
        })
        .collect()
}

/// Done-when 6: the left click on the chapel's slot submits one stamp of a uniform air prefab
/// the size of `clear_box` and four stamps of the scene's prefabs, logged in that order and
/// applied in one tick; the world then holds the chapel's per-row counts (Phase 4's) in its
/// box, air in the margin; the mode stays with a new frame; the notice names the ops, the
/// chunks and the pending placements. With `clear box` off there are four stamps and no air.
/// A replay of the log on a fresh world hashes equal.
#[test]
fn a_placed_structure_is_logged_stamps() {
    let mut run = structure_run();
    let chapel = structure(&run, "chapel");
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 3);
    let c = run.modes.walkers.frame.as_ref().expect("a frame").corner;
    frame_keys(&mut run, &click());
    run.tick_server();
    let scene = run.modes.structures.entries[chapel]
        .scene()
        .unwrap()
        .clone();
    let offset = [0, 1, 2].map(|k| c[k] - scene.bounds.0[k]);
    let (lo, hi) = st::clear_box(&scene, offset, 0).unwrap();
    let air = svet_world::Prefab::uniform([0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32), AIR);
    let mut want = vec![air.id()];
    want.extend(
        scene
            .placements
            .iter()
            .map(|&(i, _, _)| scene.prefabs[i].id()),
    );
    assert_eq!(stamps(&run), want);

    // Phase 4's per-row counts of the chapel, in its box.
    let base = base_table().len() as u16;
    let mut counts = std::collections::BTreeMap::<u16, u64>::new();
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let m = run
                    .world
                    .material_at(svet_world::VoxelCoord([x, y, z]))
                    .unwrap();
                if m >= base {
                    *counts.entry(m).or_default() += 1;
                }
            }
        }
    }
    let mut got: Vec<u64> = counts.into_values().collect();
    got.sort_unstable();
    assert_eq!(got, [16, 710, 804, 1728, 6724]);
    let mid = [c[0] - 5, c[1] + 16, c[2] + 20];
    assert_eq!(
        run.world.material_at(svet_world::VoxelCoord(mid)),
        Some(AIR)
    );
    assert!(lo[0] == c[0] - CLEAR_MARGIN && hi[2] == c[2] + 39 + CLEAR_MARGIN);

    assert!(run.modes.walkers.belt.on);
    assert!(run.modes.walkers.frame.is_some());
    let n = notice(&run).expect("a notice");
    assert!(
        n.starts_with("placed chapel 4.8 x 3.2 x 4.0 m: 5 ops, ")
            && n.ends_with(" chunks now, 0 pending"),
        "{n}"
    );

    let mut fresh = rock_box(&world_table());
    let net = run.net.as_ref().unwrap();
    for e in net.server.ops().entries() {
        if let Some(op) = e.op() {
            op.apply(&mut fresh, net.server.prefabs()).expect("applies");
        }
    }
    assert_eq!(fresh.world().voxel_hash(), run.world.voxel_hash());

    let mut off = structure_run();
    off.modes.clear_box = false;
    look(&mut off, EYE, -40.0);
    enter_slot(&mut off, 3);
    frame_keys(&mut off, &click());
    off.tick_server();
    assert_eq!(stamps(&off), want[1..]);
    assert!(notice(&off).is_some_and(|n| n.contains(": 4 ops, ")));
}

/// Done-when 8's belt words: slot 3 shows `chapel` and slot 4 `castle`, the chapel's icon in
/// slot 3 once made; the name row on slot 3 reads `chapel  4.8 x 3.2 x 4.0 m`, at scale 2
/// `chapel  9.6 x 6.4 x 8.0 m  x2`, and on the castle before its build `castle: building`.
#[test]
fn the_belt_names_a_structure() {
    let mut run = structure_run();
    look(&mut run, EYE, -40.0);
    let draw = |run: &Run| {
        let (mut text, mut colors) = (String::new(), Vec::new());
        let at = run.modes.walkers.belt.changed_at.expect("a change");
        belt::append_belt(
            &mut text,
            &mut colors,
            (80, 45),
            &run.modes,
            at,
            crate::hud::BANNER_MS,
            &mut belt::Paint::default(),
        );
        let rows: Vec<String> = text.lines().map(str::to_owned).collect();
        (
            rows[45 - BELT_ROWS].trim().to_owned(),
            rows[45 - BELT_ROWS + 4].clone(),
            colors,
        )
    };
    enter_slot(&mut run, 3);
    let (name, slots, _) = draw(&run);
    assert!(
        name.contains("PLACING: chapel  4.8 x 3.2 x 4.0 m"),
        "{name}"
    );
    let x0 = (80 - belt::BELT_COLS) / 2;
    let cell = |s: usize| {
        slots[x0 + s * belt::SLOT_COLS + 1..x0 + (s + 1) * belt::SLOT_COLS - 1]
            .trim()
            .to_owned()
    };
    assert_eq!(
        (cell(3), cell(4)),
        ("chapel".to_owned(), "castle".to_owned())
    );
    // The chapel's icon, once made, in slot 4's tile after the entities'.
    run.modes.walkers.icons.wait();
    let tile = belt::tile_of(&run.modes, Item::Structure(structure(&run, "chapel")));
    assert!(run.modes.walkers.icons.ready(tile));
    let mut paint = belt::Paint::default();
    belt::append_belt(
        &mut String::new(),
        &mut Vec::new(),
        (80, 45),
        &run.modes,
        0.0,
        crate::hud::BANNER_MS,
        &mut paint,
    );
    let col = (x0 + 3 * belt::SLOT_COLS + 2) as u32;
    assert!(
        paint
            .tiles
            .iter()
            .any(|t| t.index == tile as u32 && t.col == col),
        "{:?}",
        paint.tiles
    );
    run.modes.structure_scale = 2;
    assert!(
        draw(&run)
            .0
            .contains("PLACING: chapel  9.6 x 6.4 x 8.0 m  x2"),
        "{}",
        draw(&run).0
    );
    frame_keys(&mut run, &pressed(KeyCode::Digit5));
    let (name, _, colors) = draw(&run);
    assert!(name.contains("CANNOT PLACE: castle: building"), "{name}");
    assert_eq!(colors[45 - BELT_ROWS], svet_render::hud::HudColor::Red);
}

/// `Esc` on a structure's slot ends the mode and takes its frame out of the set; the run goes
/// on.
#[test]
fn escape_leaves_a_structure_slot() {
    let mut run = structure_run();
    enter_slot(&mut run, 3);
    let id = run.modes.walkers.frame.as_ref().expect("a frame").id;
    let (_, exit) = run.key_step(&pressed(KeyCode::Escape));
    assert_eq!(exit, None);
    assert!(!run.modes.walkers.belt.on);
    assert!(run.modes.walkers.frame.is_none());
    assert!(run.modes.walkers.set.get(id).is_none());
}
