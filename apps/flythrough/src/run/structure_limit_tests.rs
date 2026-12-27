//! The run's tests of a structure the scale refuses (Plan 0083 Phase 8, from window 83d): a box
//! over the world's edit limit, or a scale over 1 of the generated castle, places nothing, and
//! the window says why (the banner's row at the click, the belt's name row while the slot is
//! selected), not stdout only.

use std::sync::Arc;

use super::structure_tests::{
    EYE, click, enter_slot, frame_keys, look, notice, rock_box, rock_box_generated, run_in, stamps,
    structure, world_table,
};
use super::*;
use crate::entities::belt::{self, BELT_ROWS};
use crate::structures as st;
use svet_assets::VoxScene;
use svet_render::hud::HudColor;
use svet_world::WorldLimits;

/// The belt drawn on an 80 x 45 grid at `now_ms`: its pill row, the row's colour, and whether
/// a Red fill covers the pill.
fn name_row(run: &Run, now_ms: f64) -> (String, HudColor, bool) {
    let (mut text, mut colors, mut paint) = (String::new(), Vec::new(), belt::Paint::default());
    belt::append_belt(
        &mut text,
        &mut colors,
        (80, 45),
        &run.modes,
        now_ms,
        crate::hud::BANNER_MS,
        &mut paint,
    );
    let row = 45 - BELT_ROWS;
    let line = text.lines().nth(row).unwrap_or("").to_owned();
    let red = paint
        .fills
        .iter()
        .any(|(b, f)| b.row as usize == row && *f == svet_render::hud::HudFill::Red);
    (line.trim().to_owned(), colors[row], red)
}

/// A scene of no voxels whose box is `size` voxels across: a stand-in for the castle's.
fn empty_scene(size: [i32; 3]) -> VoxScene {
    VoxScene {
        prefabs: Vec::new(),
        placements: Vec::new(),
        layers: Vec::new(),
        stages: Vec::new(),
        bounds: ([0; 3], size.map(|v| v - 1)),
    }
}

/// Done-when of Plan 0083 Phase 8's 83d addition: in a world whose edits span at most 100
/// voxels an axis, the chapel (48 x 32 x 40; with `clear box` on, its air box adds a 10-voxel
/// margin each side and above) places at scale 1 and is refused at scale 2: the click submits
/// no op; the notice and the banner's row over the view read `chapel x2: 116 x 84 x 90 voxels,
/// over the edit limit of 100` (the air box it checked), and so does the HUD's text; the belt's
/// name row reads the same in grey with the reason in red, and stays after the name row's
/// banner time. With `clear box` off the chapel at scale 2 (96 x 64 x 80, no margin) fits. The
/// castle's box (600 x 600 x 500) is refused at scale 2 by the default limit of 1024 (`castle
/// x2: 1220 x 1220 x 1010 voxels, ...`), and at scale 1 fits; with a limit that its box at
/// scale 2 fits, the castle, which has no file to scale, is still refused (`castle: scale 1
/// only`).
#[test]
fn a_structure_over_the_edit_limit_is_refused_on_the_hud() {
    let limits = WorldLimits {
        edit_axis_max: 100,
        ..WorldLimits::DEFAULT
    };
    let mut run = run_in(
        rock_box_generated(&world_table())
            .with_limits(limits)
            .into_writer()
            .0,
    );
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 3);
    let chapel = structure(&run, "chapel");
    assert_eq!(run.modes.walkers.belt.structure(), Some(chapel));
    assert_eq!(run.modes.edit_axis_max, 100);
    assert_eq!(st::words::refusal(&run.modes, chapel), None);

    run.modes.structure_scale = 2;
    assert!(run.modes.clear_box, "clear box starts on");
    run.modes.clear_box = false;
    assert_eq!(st::words::refusal(&run.modes, chapel), None, "no margin");
    run.modes.clear_box = true;
    let words = "chapel x2: 116 x 84 x 90 voxels, over the edit limit of 100";
    assert_eq!(
        st::words::refusal(&run.modes, chapel).as_deref(),
        Some(words)
    );
    frame_keys(&mut run, &click());
    run.tick_server();
    assert!(stamps(&run).is_empty());
    assert_eq!(run.net.as_ref().unwrap().server.ops().entries().len(), 0);
    assert_eq!(notice(&run), Some(words));
    let banner = run.banner().expect("a banner");
    assert!(banner.lines().any(|l| l == words), "{banner}");
    run.fill_hud(None);
    assert!(run.hud.text.lines().any(|l| l == words), "{}", run.hud.text);

    let late = run.modes.walkers.belt.changed_at.expect("a change") + 2.0 * crate::hud::BANNER_MS;
    let (row, color, red) = name_row(&run, late);
    assert!(
        row.contains("CANNOT PLACE:") && row.contains(words),
        "{row}"
    );
    assert_eq!(color, HudColor::Red);
    assert!(red, "the refusal pill carries Red fill");
    run.modes.structure_scale = 1;
    let (ok_row, ok_color, ok_red) = name_row(&run, late);
    assert!(ok_row.contains("PLACING: chapel"), "{ok_row}");
    assert_eq!(ok_color, HudColor::Amber);
    assert!(!ok_red);

    let castle = structure(&run, st::CASTLE_NAME);
    let e = &mut run.modes.structures.entries[castle];
    e.source = Ok(st::Source::Castle(st::Castle::Built(Arc::new(
        empty_scene([600, 600, 500]),
    ))));
    let limit = WorldLimits::DEFAULT.edit_axis_max;
    assert_eq!(e.refusal(1, limit, true), None);
    assert_eq!(
        e.refusal(2, limit, true).as_deref(),
        Some("castle x2: 1220 x 1220 x 1010 voxels, over the edit limit of 1024")
    );
    assert_eq!(
        e.refusal(2, limit, false).as_deref(),
        Some("castle x2: 1200 x 1200 x 1000 voxels, over the edit limit of 1024")
    );
    assert_eq!(
        e.refusal(2, 4096, true).as_deref(),
        Some("castle: scale 1 only")
    );
}

/// The placed notice counts what the tick did, not what the click submitted: the chapel's 5
/// stamps applied, and a sixth op of the placement (a stamp of a prefab no one registered)
/// refused, named with its reason after the counts.
#[test]
fn the_placed_notice_counts_the_ops_the_tick_applied() {
    let mut run = run_in(rock_box(&world_table()));
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 3);
    frame_keys(&mut run, &click());
    let unknown = 0xdead_beef_u64;
    let seq = run
        .net
        .as_ref()
        .unwrap()
        .server
        .submit(svet_world::Op::Stamp {
            prefab: unknown,
            origin: svet_world::VoxelCoord([0, 0, 0]),
            rot: svet_world::Rot::IDENTITY,
            policy: svet_world::StampPolicy::Overwrite,
            region: None,
        });
    run.structure_placed
        .as_mut()
        .expect("the click's notice waits for the tick")
        .seqs
        .push(seq);
    run.tick_server();
    assert_eq!(stamps(&run).len(), 5);
    let said = notice(&run).expect("a notice");
    assert!(
        said.starts_with("placed chapel 4.8 x 3.2 x 4.0 m: 5 ops, "),
        "{said}"
    );
    let why = svet_world::EditError::UnknownPrefab(unknown);
    assert!(said.ends_with(&format!(", 1 refused ({why})")), "{said}");
}

/// A placement at a scale whose ghost body (and the scaled scene with it) is still on its
/// worker does not make the scene again on the frame thread: `scene_at` refuses with
/// `chapel x3: building` until `body_at` takes the worker's result, and then hands over the
/// worker's scene.
#[test]
fn a_scene_its_ghost_worker_builds_is_not_built_again() {
    let table = world_table();
    let mut run = run_in(rock_box(&table));
    let chapel = structure(&run, "chapel");
    let lib = &mut run.modes.structures;
    let size = lib.entries[chapel].size(3, 0).expect("the chapel's scene");
    let voxels: u64 = size.iter().map(|&v| u64::from(v)).product();
    assert!(
        voxels > st::library::FRAME_BODY_VOXELS,
        "x3 goes to a worker"
    );
    assert_eq!(lib.body_at(chapel, 3, &table), Ok(None), "on its worker");
    assert_eq!(
        lib.scene_at(chapel, 3, &table).err().as_deref(),
        Some("chapel x3: building")
    );
    while lib
        .body_at(chapel, 3, &table)
        .expect("the worker builds")
        .is_none()
    {
        std::thread::yield_now();
    }
    let scene = lib.scene_at(chapel, 3, &table).expect("the worker's scene");
    let again = lib.scene_at(chapel, 3, &table).expect("kept");
    assert!(Arc::ptr_eq(&scene, &again), "made once, then kept");
}
