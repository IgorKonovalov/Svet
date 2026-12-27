//! The run's tests of a structure in the belt (Plan 0083 Phases 6 and 7b): the belt's fill and
//! the Structures chooser, the ghost (a coarse copy in its frame), the box rule, the quarter
//! turn and the scale, the click's logged stamps and the words, and the spider on every
//! source's table. A rock box of the cave's table with the walker's rows and the structures
//! library's rows, the committed entities and structures libraries, the castle entry left
//! unbuilt.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::entities::belt::{self, Item};
use crate::entities::library;
use crate::hud::menu::Activated;
use crate::structures as st;
use crate::test_support::bare_run;
use svet_app::{Input, KeyCode, MouseButton};
use svet_assets::VoxScene;
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, MaterialTable, Mode, Prefab, Rot, World,
    WorldWriter,
};

pub(super) use super::structure_belt_tests::stamps;

/// The cave's table with the walker's rows: the table before the library's rows.
pub(super) fn base_table() -> MaterialTable {
    crate::entities::library::with_entity_materials(&crate::cave_materials())
}

/// [`base_table`] with the structures library's rows (`structures::add_library_rows`).
pub(super) fn world_table() -> MaterialTable {
    let mut t = base_table();
    st::add_library_rows(Path::new(st::LIBRARY), None, &mut t);
    t
}

/// A rock box of `table` hollow over `[-8, 120) x [-40, 40) x [-8, 60)`: the floor's top at
/// z = -8, room for the chapel's box and its margin 2.6 m ahead.
pub(super) fn rock_box(table: &MaterialTable) -> WorldWriter {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &svet_world::UniformSource(crate::cave::ROCK),
        table,
    )
    .into_writer();
    writer
        .apply(&EditOp::box_(
            Fixed3([-8, -40, -8].map(|v: i64| v * FIXED_ONE)),
            Fixed3([120, 40, 60].map(|v: i64| v * FIXED_ONE)),
            Mode::Carve,
        ))
        .expect("resident");
    writer
}

/// [`rock_box`]'s voxels generated rather than carved (a box carve empties the rock voxels
/// whose centres lie in the box, here those in the box's voxel bounds), for a test that
/// narrows the world's limits below the carve's extent before it takes a writer.
pub(super) fn rock_box_generated(table: &MaterialTable) -> World {
    let (lo, hi) = ([-8, -40, -8], [120, 40, 60]);
    World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 1, 1]),
        &svet_world::FnSource(move |v: [i32; 3]| {
            if (0..3).all(|k| lo[k] <= v[k] && v[k] < hi[k]) {
                AIR
            } else {
                crate::cave::ROCK
            }
        }),
        table,
    )
}

/// A run in `writer`'s world with the committed libraries, the entities built against its table.
pub(super) fn run_in(writer: WorldWriter) -> Run {
    let mut run = bare_run(writer);
    let lib = library::scan(Path::new(library::DEFAULT_DIR));
    run.modes.walkers = crate::entities::Walkers::default().with_library(lib);
    let table = run.world.materials().clone();
    run.modes.structures = st::Library::load(Path::new(st::LIBRARY), &table, &base_table());
    run.poll_viewer(0.0);
    run
}

pub(super) fn structure_run() -> Run {
    run_in(rock_box(&world_table()))
}

pub(super) fn frame_keys(run: &mut Run, input: &Input) {
    let (pass, exit) = run.key_step(input);
    assert!(exit.is_none(), "the run goes on");
    run.flight_step(pass.input(), 1.0 / 60.0);
}

pub(super) fn pressed(k: KeyCode) -> Input {
    let mut i = Input::default();
    i.key_down(k);
    i
}

pub(super) fn wheel_down() -> Input {
    let mut i = Input::default();
    i.add_scroll(-1.0);
    i
}

pub(super) fn click() -> Input {
    let mut i = Input::default();
    i.button_down(MouseButton::Left);
    i
}

/// The camera at `at`, `pitch_deg` above the horizon, looking along +x.
pub(super) fn look(run: &mut Run, at: [f32; 3], pitch_deg: f32) {
    run.fly.camera.position = svet_render::glam::Vec3::from_array(at);
    run.fly.camera.yaw = 0.0;
    run.fly.camera.pitch = pitch_deg.to_radians();
}

/// The eye 1.7 m over the floor's top (z = -8), looking 40 degrees down along +x.
pub(super) const EYE: [f32; 3] = [0.5, 0.5, 9.0];
/// Where that view meets the floor's top: x = 0.5 + 17 / tan 40 degrees.
pub(super) fn floor_hit_x() -> f32 {
    0.5 + 17.0 / 40f32.to_radians().tan()
}

/// The library index of the structure named `name`.
pub(super) fn structure(run: &Run, name: &str) -> usize {
    run.modes
        .structures
        .entries
        .iter()
        .position(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name} in the structures"))
}

/// Into placement mode at slot `s` (0-based): directly equips slot `s` with its digit key.
pub(super) fn enter_slot(run: &mut Run, s: usize) {
    if run.modes.walkers.belt.on && run.modes.walkers.belt.selected == s {
        return;
    }
    frame_keys(run, &pressed(crate::toggles::BELT_KEYS[s]));
}

/// The ghost's frame: the extent of its frame's parts' voxels in its rest pose (part 0, the
/// coarse body, left out when there is one: 13 or 9 parts, against the frame's 12 or 8).
pub(super) fn frame_size(run: &Run) -> [u32; 3] {
    let f = run.modes.walkers.frame.as_ref().expect("a frame ghost");
    let parts = f.model.parts();
    let body = usize::from(parts.len() % 2 == 1);
    let mut hi = [0u32; 3];
    for p in &parts[body..] {
        let s = p.volume.size();
        for k in 0..3 {
            hi[k] = hi[k].max((-p.pivot[k] / 256) as u32 + s[k]);
        }
    }
    hi
}

pub(super) fn notice(run: &Run) -> Option<&str> {
    run.notice.as_ref().map(|(l, _)| l.as_str())
}

/// The table of the world `flags` start (`setup::build_world`, one worker): the run's own
/// table, the generation or the castle's build joined. `--castle` streams over an empty world
/// of [`crate::setup::world_table`] made before its source's build (`setup::streamed_world`;
/// the castle's prefabs are mapped to that table, not added to it), so its table is read
/// there and the castle is not built.
fn table_of_run(flags: &[&str]) -> MaterialTable {
    use crate::app::Pending;
    if flags.contains(&"--castle") {
        let a = crate::cli::parse_args_from(crate::test_support::argv(flags)).expect("parses");
        return crate::setup::world_table(&a, &crate::setup::materials(&a).expect("materials"));
    }
    let mut v = flags.to_vec();
    v.extend(["--workers", "1"]);
    let mut a = crate::cli::parse_args_from(crate::test_support::argv(&v)).expect("parses");
    let (_, pending) =
        crate::setup::build_world(&mut a, &crate::edits::Failure::default()).expect("w");
    match pending {
        Pending::Stream(b) => b.0.materials().clone(),
        Pending::StreamBuilding(h) => h.join().unwrap().unwrap().0.materials().clone(),
        Pending::Level(h) => h.join().unwrap().unwrap().materials().clone(),
        Pending::Failed => panic!("{flags:?}: no world"),
    }
}

/// Asserts that each library file's scene loads against the table of the world `flags` start
/// with no refusal (an unmapped palette index refuses it), that the entries are the cave's,
/// and that the castle's palette maps.
fn assert_maps_the_structures(flags: &[&str]) {
    let cave = st::Library::load(Path::new(st::LIBRARY), &world_table(), &base_table());
    let table = table_of_run(flags);
    let args = crate::cli::parse_args_from(crate::test_support::argv(flags)).unwrap();
    let base = crate::setup::base_table(&args, &crate::setup::materials(&args).expect("materials"));
    let lib = st::Library::load(Path::new(st::LIBRARY), &table, &base);
    assert_eq!(lib.entries.len(), cave.entries.len(), "{flags:?}");
    for (e, c) in lib.entries.iter().zip(&cave.entries) {
        assert_eq!(e.error(), None, "{flags:?}: {}", e.name);
        assert_eq!(e.name, c.name, "{flags:?}");
    }
    let chapel = &lib.entries[structure_index(&lib, "chapel")];
    assert!(chapel.scene().is_some(), "{flags:?}: the chapel's scene");
    assert!(
        st::castle_map(&table).is_ok(),
        "{flags:?}: the castle's palette maps"
    );
}

/// The streamed cave's and the outdoor hills' worlds hold the structures library's rows and
/// the castle's.
#[test]
fn the_cave_and_outdoor_worlds_map_the_structures() {
    assert_maps_the_structures(&[]);
    assert_maps_the_structures(&["--source", "outdoor"]);
}

/// `--castle`'s world holds the structures library's rows and the castle's.
#[test]
fn the_castle_world_maps_the_structures() {
    assert_maps_the_structures(&["--castle"]);
}

/// The showcase's world holds the structures library's rows and the castle's.
#[test]
fn the_showcase_world_maps_the_structures() {
    assert_maps_the_structures(&["--source", "showcase"]);
}

fn structure_index(lib: &st::Library, name: &str) -> usize {
    lib.entries.iter().position(|e| e.name == name).expect(name)
}

/// A scene of `placements` (prefab index, minimum corner, turn) of `prefabs`, its bounds
/// their turned boxes'.
fn scene_of(prefabs: Vec<Prefab>, placements: Vec<(usize, [i32; 3], Rot)>) -> VoxScene {
    let mut hi = [i32::MIN; 3];
    for &(i, o, r) in &placements {
        let s = r.apply_size(prefabs[i].size());
        for k in 0..3 {
            hi[k] = hi[k].max(o[k] + s[k] as i32 - 1);
        }
    }
    VoxScene {
        prefabs: prefabs.into_iter().map(Arc::new).collect(),
        placements: placements
            .into_iter()
            .map(|(i, o, r)| (i, VoxelCoord(o), r))
            .collect(),
        layers: Vec::new(),
        stages: Vec::new(),
        bounds: ([0; 3], hi),
    }
}

/// The coarse icon model at one voxel a voxel: a 3 x 2 x 2 prefab of twelve materials under
/// each of the 24 turns (plus 9 repeats for 33 placements, over `MAX_PARTS = 32`, so
/// `scene_model` makes none), in a 6 x 6 grid 4 voxels apart, reads back every placement's
/// voxels as `Prefab::rotated` turns them, and nothing else.
#[test]
fn the_coarse_icon_turns_as_the_stamp() {
    let p = Prefab::from_fn([3, 2, 2], |l| Some((1 + l[0] + 3 * l[1] + 6 * l[2]) as u16));
    let turns: Vec<Rot> = Rot::all().collect();
    assert_eq!(turns.len(), 24);
    let placements: Vec<_> = (0..33)
        .map(|i| (0, [4 * (i % 6), 4 * (i / 6), 0], turns[(i as usize) % 24]))
        .collect();
    let scene = scene_of(vec![p.clone()], placements.clone());
    assert!(st::scene_model(&scene).is_none(), "33 parts fit no model");
    let model = st::icon_model(&scene).expect("a coarse model");
    assert_eq!(model.parts().len(), 1);
    let v = &model.parts()[0].volume;
    assert_eq!(v.size(), scene.size());
    let mut written = 0;
    for (_, o, r) in placements {
        let t = p.rotated(r);
        let s = t.size().map(|n| n as i32);
        for z in 0..s[2] {
            for y in 0..s[1] {
                for x in 0..s[0] {
                    let at = [o[0] + x, o[1] + y, o[2] + z];
                    assert_eq!(v.get(at), t.get([x, y, z]), "{r:?} at {at:?}");
                    written += 1;
                }
            }
        }
    }
    assert_eq!(v.written_count(), written, "nothing outside the placements");
}

/// A scene over [`MAX_EDGE`] a side: a 200 x 10 x 10 bar of material 3 under a 1 x 1 x 1 cube
/// of material 5 at its far end. Its icon model is one part, 4 voxels a voxel (50 x 3 x 3),
/// every voxel written: 3 where the bar's samples land, 5 in the cell the cube's sample
/// (its own corner) leads.
#[test]
fn the_coarse_icon_shrinks_a_large_scene() {
    let bar = Prefab::uniform([200, 10, 10], 3);
    let cube = Prefab::uniform([1, 1, 1], 5);
    let scene = scene_of(
        vec![bar, cube],
        vec![
            (0, [0, 0, 0], Rot::IDENTITY),
            (1, [196, 0, 0], Rot::IDENTITY),
        ],
    );
    assert!(
        st::scene_model(&scene).is_none(),
        "200 voxels is over the edge"
    );
    let model = st::icon_model(&scene).expect("a coarse model");
    let v = &model.parts()[0].volume;
    assert_eq!(v.size(), [50, 3, 3]);
    assert_eq!(v.written_count(), 50 * 3 * 3);
    assert_eq!(v.get([49, 0, 0]), Some(5), "the later placement first");
    assert_eq!(v.get([48, 0, 0]), Some(3));
    assert_eq!(v.get([49, 1, 0]), Some(3));
}

/// The castle's build carries its icon: on the run's first selection of the castle the build
/// starts, and once it arrives the castle's belt slot has an icon, a coarse model of its
/// 600 x 600 x 540 voxel box (dungeon floor to lantern; over a model's limits) at 10 a voxel.
#[test]
fn the_built_castle_has_an_icon() {
    let mut run = structure_run();
    look(&mut run, EYE, -40.0);
    let castle = structure(&run, st::CASTLE_NAME);
    run.fill_belt();
    let slot = run
        .modes
        .walkers
        .belt
        .slots
        .iter()
        .position(|s| *s == Some(Item::Structure(castle)))
        .expect("the castle in the belt");
    enter_slot(&mut run, slot);
    run.modes.structures.wait();
    let scene = run.modes.structures.entries[castle]
        .scene()
        .expect("built")
        .clone();
    assert!(st::scene_model(&scene).is_none());
    let model = st::icon_model(&scene).expect("a coarse model");
    assert_eq!(
        model.parts()[0].volume.size(),
        scene.size().map(|v| v.div_ceil(10))
    );
    run.poll_viewer(0.0);
    run.modes.walkers.icons.wait();
    let tile = belt::tile_of(&run.modes, Item::Structure(castle));
    assert!(run.modes.walkers.icons.ready(tile), "the castle's icon");
}

/// The written, non-air voxels of `scene` turned `quarters` quarter turns, with its box's
/// minimum corner at the origin: each placement's prefab turned as placed
/// (`Prefab::rotated`) at its place, a later placement's voxel over an earlier one's.
fn placed_voxels(scene: &VoxScene, quarters: u8) -> BTreeMap<[i32; 3], svet_world::MaterialId> {
    let (lo, _) = scene.turned_bounds(quarters);
    let mut out = BTreeMap::new();
    for (p, o, r) in scene.placed_at([0; 3], quarters) {
        let at = [0, 1, 2].map(|k| o.0[k] - lo[k]);
        out.extend(voxels(&p.rotated(r), at));
    }
    out
}

/// The written, non-air voxels of `p`, moved by `at`.
fn voxels(p: &Prefab, at: [i32; 3]) -> BTreeMap<[i32; 3], svet_world::MaterialId> {
    let s = p.size().map(|v| v as i32);
    let mut out = BTreeMap::new();
    for z in 0..s[2] {
        for y in 0..s[1] {
            for x in 0..s[0] {
                if let Some(m) = p.get([x, y, z]).filter(|&m| m != AIR) {
                    out.insert([at[0] + x, at[1] + y, at[2] + z], m);
                }
            }
        }
    }
    out
}

/// Phase 7b done-when 3: the chapel's slot stands one ghost of 13 parts, part 0 a 48 x 32 x 40
/// body at `coarse` 1 whose voxels are the chapel's scene placed at the origin, parts 1 to 12
/// its frame's edges, with its corner at the box rule's and the ghost colour's mark; after `R`
/// the body is 32 x 48 x 40 and is the scene turned once, the frame's extents swapped; at
/// `structure scale` 2 the ghost is 9 parts, its body 48 x 32 x 40 at `coarse` 2 inside the
/// 96 x 64 x 80 frame's eight corners; at scale 4 the frame stands alone until the body
/// (64 x 43 x 54 at `coarse` 3) arrives from its worker; the castle's ghost, once built, is 9 parts, its body
/// 60 x 60 x 50 at `coarse` 10 and its icon's volume. The world's voxels never change.
#[test]
fn the_ghost_is_a_coarse_copy_in_its_frame() {
    let mut run = structure_run();
    let hash = run.world.voxel_hash();
    let (chapel, castle) = (structure(&run, "chapel"), structure(&run, st::CASTLE_NAME));
    look(&mut run, EYE, -40.0);
    enter_slot(&mut run, 3);
    assert_eq!(run.modes.walkers.belt.structure(), Some(chapel));
    let ghost = |run: &Run| run.modes.walkers.frame.clone().expect("a ghost");
    let scene = run.modes.structures.entries[chapel]
        .scene()
        .expect("the chapel's scene")
        .clone();

    let f = ghost(&run);
    let parts = f.model.parts();
    assert_eq!(parts.len(), 13);
    let body = &parts[0];
    assert_eq!(
        (body.volume.size(), body.coarse, body.detail, body.pivot),
        ([48, 32, 40], 1, 1, [0; 3])
    );
    assert_eq!(voxels(&body.volume, [0; 3]), placed_voxels(&scene, 0));
    assert!(parts[1..].iter().all(|p| p.coarse == 1 && p.detail == 1));
    assert_eq!(frame_size(&run), [48, 32, 40]);
    assert_eq!(f.corner, run.aim_corner([48, 32, 40]));
    let w = &mut run.modes.walkers;
    w.refresh_displays();
    let color = svet_render::entities::MARK_COLORS[0];
    assert!(
        w.marks().iter().any(|(i, m)| *i == f.id
            && m.outline
            && m.color == color
            && m.tint == crate::entities::placed::GHOST_TINT),
        "{:?}",
        w.marks()
    );

    frame_keys(&mut run, &pressed(KeyCode::KeyR));
    let f = ghost(&run);
    let body = &f.model.parts()[0];
    assert_eq!((body.volume.size(), body.coarse), ([32, 48, 40], 1));
    assert_eq!(voxels(&body.volume, [0; 3]), placed_voxels(&scene, 1));
    assert_eq!(frame_size(&run), [32, 48, 40]);
    assert_eq!(f.corner, run.aim_corner([32, 48, 40]));
    for _ in 0..3 {
        frame_keys(&mut run, &pressed(KeyCode::KeyR));
    }

    let scale = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "structure scale")
        .expect("the toggle");
    run.menu_act(Activated::Step(scale, 1));
    run.sync_ghost();
    assert_eq!(run.modes.structure_scale, 2);
    let f = ghost(&run);
    assert_eq!(f.model.parts().len(), 9);
    let body = &f.model.parts()[0];
    assert_eq!((body.volume.size(), body.coarse), ([48, 32, 40], 2));
    assert_eq!(frame_size(&run), [96, 64, 80]);
    assert_eq!(f.corner, run.aim_corner([96, 64, 80]));
    // At scale 4 the box (192 x 128 x 160) is over `FRAME_BODY_VOXELS`: the frame stands alone
    // until the body arrives from its worker, then the ghost is remade with it.
    run.menu_act(Activated::Step(scale, 1));
    run.menu_act(Activated::Step(scale, 1));
    run.sync_ghost();
    assert_eq!(run.modes.structure_scale, 4);
    assert_eq!(ghost(&run).model.parts().len(), 8, "the frame alone");
    let table = run.world.materials().clone();
    let made = run.modes.structures.wait_body(chapel, 4, &table);
    assert!(matches!(made, Ok(Some(_))), "the body at scale 4");
    run.sync_ghost();
    let f = ghost(&run);
    assert_eq!(f.model.parts().len(), 9);
    let body = &f.model.parts()[0];
    assert_eq!((body.volume.size(), body.coarse), ([64, 43, 54], 3));
    assert_eq!(frame_size(&run), [192, 128, 160]);
    for _ in 0..3 {
        run.menu_act(Activated::Step(scale, -1));
    }
    assert_eq!(run.modes.structure_scale, 1);

    run.fill_belt();
    let slot = run
        .modes
        .walkers
        .belt
        .slots
        .iter()
        .position(|s| *s == Some(Item::Structure(castle)))
        .expect("the castle in the belt");
    enter_slot(&mut run, slot);
    run.modes.structures.wait();
    run.sync_ghost();
    let f = ghost(&run);
    assert_eq!(f.model.parts().len(), 9);
    let body = &f.model.parts()[0];
    assert_eq!((body.volume.size(), body.coarse), ([60, 60, 54], 10));
    let built = run.modes.structures.entries[castle]
        .scene()
        .expect("built")
        .clone();
    let icon = st::icon_model(&built).expect("the castle's icon");
    assert_eq!(*icon.parts()[0].volume, *body.volume);
    assert_eq!(f.corner, run.aim_corner([600, 600, 540]));
    assert_eq!(run.world.voxel_hash(), hash, "a ghost writes no voxel");
}

/// The spider's `material` lines' names, in the rig's order.
const SPIDER_ROWS: [&str; 9] = [
    "shell",
    "rubble",
    "rock",
    "ore",
    "crystal",
    "amethyst",
    "ember",
    "walker",
    "walker_eye",
];

/// Phase 7b done-when 4 on the world `flags` start: the committed entities library built
/// against the run's table loads `spider` with no error; the rig's nine `material` lines name
/// [`SPIDER_ROWS`], each a row of the table; `crystal`, `amethyst`, `ember`, `walker` and
/// `walker_eye` are the table's last five rows (after the structures library's) and the start-up
/// line says `+5 rows`, or, with `own`, `crystal`, `amethyst` and `ember` are rows of the
/// scene's own selection and only `walker` and `walker_eye` are appended (`+2 rows`); a run on a
/// world of that table fills the belt's slot 1 with the walker and slot 2 with the spider (it
/// builds) and the spider's icon is made.
fn assert_spider_builds(flags: &[&str], own: bool) {
    let table = table_of_run(flags);
    let args = crate::cli::parse_args_from(crate::test_support::argv(flags)).unwrap();
    let dir = Path::new(library::DEFAULT_DIR);
    let mut lib = library::scan(dir);
    let errors = lib.build(&table);
    assert!(errors.is_empty(), "{flags:?}: {errors:?}");
    let spider = lib
        .entries
        .iter()
        .position(|e| e.name == "spider")
        .expect("the spider");
    assert_eq!(lib.entries[spider].error(), None, "{flags:?}");
    let rig = std::fs::read_to_string(dir.join("spider/spider.rig")).expect("the rig");
    let rig = svet_assets::Rig::parse(&rig).expect("parses");
    let names: Vec<&str> = rig.materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, SPIDER_ROWS);
    let id_of = |n: &str| crate::viewer::material(&table, n).map(usize::from);
    for n in SPIDER_ROWS {
        assert!(id_of(n).is_some(), "{flags:?}: no `{n}` row");
    }
    let showcase = ["jade", "crystal", "amethyst", "ember"].map(|n| id_of(n).unwrap());
    let walker = ["walker", "walker_eye"].map(|n| id_of(n).unwrap());
    let line = library::start_line(&lib, &args, &table);
    let n = table.len();
    if own {
        let scene = crate::setup::materials(&args).expect("materials").len();
        assert!(
            showcase.iter().all(|&i| i < scene),
            "{flags:?}: {showcase:?}"
        );
        assert_eq!(walker, [n - 2, n - 1], "{flags:?}");
        assert_eq!(line, "entities: 3 entries, +2 rows");
    } else {
        // Library scans in name order (`slime` then `spider`): `jade`, `crystal`, `walker`,
        // `amethyst`, `ember`, `walker_eye`.
        assert_eq!(showcase, [n - 6, n - 5, n - 3, n - 2], "{flags:?}");
        assert_eq!(walker, [n - 4, n - 1], "{flags:?}");
        assert_eq!(line, "entities: 3 entries, +6 rows");
    }

    let mut run = bare_run(rock_box(&table));
    run.modes.walkers = crate::entities::Walkers::default().with_library(library::scan(dir));
    run.modes.structures = st::Library::load(Path::new(st::LIBRARY), &table, &base_table());
    run.poll_viewer(0.0);
    run.fill_belt();
    let idx = |name: &str| {
        run.modes
            .walkers
            .library
            .entries
            .iter()
            .position(|e| e.name == name)
            .expect(name)
    };
    let (walker_i, slime_i, spider) = (idx("walker"), idx("slime"), idx("spider"));
    // The belt's order puts the walker first, then slime and spider (`belt::entity_order`).
    assert_eq!(
        run.modes.walkers.belt.slots[..3],
        [
            Some(Item::Entity(walker_i)),
            Some(Item::Entity(slime_i)),
            Some(Item::Entity(spider)),
        ],
        "{flags:?}"
    );
    run.poll_viewer(0.0);
    run.modes.walkers.icons.wait();
    let tile = belt::tile_of(&run.modes, Item::Entity(spider));
    assert!(
        run.modes.walkers.icons.ready(tile),
        "{flags:?}: the spider's icon"
    );
}

/// [`assert_spider_builds`] on the streamed cave and the outdoor hills.
#[test]
fn the_spider_builds_on_every_source_cave_and_outdoor() {
    assert_spider_builds(&[], false);
    // `outdoor_world` builds `World::new(&table)` from `world_table` identically regardless of
    // `--trees`; skipping trees avoids building the 80-item `Woods::Sizes` library on 1 worker
    // thread in debug (`tests/cpu/planted.rs` tests `Woods::Sizes` directly).
    assert_spider_builds(&["--source", "outdoor", "--trees", "none"], false);
}

/// [`assert_spider_builds`] on `--castle`.
#[test]
fn the_spider_builds_on_every_source_castle() {
    assert_spider_builds(&["--castle"], false);
}

/// [`assert_spider_builds`] on the showcase, whose own rows the spider takes.
#[test]
fn the_spider_builds_on_every_source_showcase() {
    assert_spider_builds(&["--source", "showcase"], true);
}

fn two_stage_tower(stone: svet_world::MaterialId) -> Arc<svet_assets::VoxScene> {
    use svet_assets::{Stage, VoxScene};
    use svet_world::{Prefab, Rot};

    let base_prefab = Arc::new(Prefab::uniform([4, 4, 8], stone));
    let cap_prefab = Arc::new(Prefab::uniform([8, 8, 8], stone));
    Arc::new(VoxScene {
        prefabs: vec![base_prefab, cap_prefab],
        placements: vec![
            (0, VoxelCoord([2, 2, 0]), Rot::IDENTITY),
            (1, VoxelCoord([0, 0, 8]), Rot::IDENTITY),
        ],
        layers: Vec::new(),
        stages: vec![
            Stage {
                name: "base".into(),
                placements: vec![0],
            },
            Stage {
                name: "cap".into(),
                placements: vec![1],
            },
        ],
        bounds: ([0, 0, 0], [7, 7, 15]),
    })
}

/// Plan 0084 pre-close audit: direct `staged_queue` (`reveal` / `demolish`) and
/// `collapse_erased_aabbs` submissions must never shift `DigLogic`'s per-tick `pair_op`
/// indices when a player carves or `DigLogic::step_bodies` steps an awake body on the same
/// tick; `demolish_structure` also clears pending reveal slabs and shows the viewport banner.
#[test]
fn staged_demolish_and_simultaneous_dig_do_not_collide_in_tick_server() {
    use crate::logic::DigInput;
    use svet_world::{AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, World};

    let mut table = crate::cave_materials();
    let stone = table.push(Material::named("masonry"));
    let scene = two_stage_tower(stone);

    let ground = FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 1 } else { AIR });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &ground, &table);
    let mut run = bare_run(world.into_writer().0);
    {
        let net = run.net.as_mut().expect("server");
        for p in &scene.prefabs {
            net.server.register_prefab(p.clone()).unwrap();
            net.client.register_prefab(p.clone()).unwrap();
        }
    }
    let prop_id = run.net.as_mut().unwrap().ensure_props().unwrap()[0].1;

    run.staged_structures.push(st::StagedStructure {
        name: "tower".into(),
        scene,
        offset: [24, 24, 8],
        quarters: 0,
        built_stages: 0,
        foundation: None,
    });

    // Queue stage 0 (`base`) slab-by-slab via `reveal_stage` (8 slabs at REVEAL_SLAB = 1).
    run.reveal_stage();
    assert!(
        run.modes
            .banner(crate::app::ms_since(run.start))
            .as_deref()
            .is_some_and(|w| w.contains("revealing tower")),
        "reveal_stage must show the viewport notice banner"
    );
    assert_eq!(run.staged_queue.len(), 8);

    // Tick 1: reveal slab 0 AND send a simultaneous `DigInput::Dig` into the rock floor.
    let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
    run.send(DigInput::Dig {
        origin: f([8, 8, 10]),
        dir: [0, 0, -FIXED_ONE],
        radius: 2 * FIXED_ONE,
    });
    run.tick_server();
    assert_eq!(
        run.hud.stats.last_edit.as_ref().map(|e| e.verb),
        Some("carved"),
        "simultaneous reveal stamp must not steal DigLogic's carve op index"
    );
    assert_eq!(
        run.world.material_at(VoxelCoord([8, 8, 7])),
        Some(AIR),
        "DigLogic carve applied on the same tick as reveal slab 0"
    );
    assert_eq!(
        run.world.material_at(VoxelCoord([26, 26, 8])),
        Some(stone),
        "direct reveal slab 0 also applied on the same tick"
    );

    // Finish revealing stage 0, reveal 6 slabs of stage 1 (`z = 16..22`), then place a player
    // rock block (`z = 22..30`, 2 coarse cells <= MAX_DETACH_CELLS) on top of `cap` so top-down
    // demolition severs its support and triggers `Op::Detach` alongside `DigLogic`.
    while !run.staged_queue.is_empty() {
        run.tick_server();
    }
    run.reveal_stage();
    for _ in 0..6 {
        run.tick_server();
    }
    assert_eq!(run.staged_queue.len(), 2);
    run.submit_direct(svet_world::Op::Edit(svet_world::EditOp::box_(
        f([24, 24, 22]),
        f([32, 32, 30]),
        svet_world::Mode::Fill(1),
    )));
    run.tick_server();

    // Spawn a prop via `DigLogic` (away from the `y = 8` terrain dig line so unified
    // body-vs-world raycasting targets the floor) so `step_bodies` emits `op 0 stepped` during demolish.
    run.send(DigInput::DropProp {
        origin: f([12, 48, 16]),
        dir: [0, 0, -FIXED_ONE],
        prefab: prop_id,
        rot_q30: svet_physics::QUAT_Q30_IDENTITY,
        lin_vel: Fixed3([0; 3]),
        ang_vel: [0; 3],
    });
    run.tick_server();
    let live_bodies = |r: &Run| {
        r.net
            .as_ref()
            .unwrap()
            .bodies
            .lock()
            .unwrap()
            .bodies()
            .len()
    };
    assert_eq!(live_bodies(&run), 1);

    // Clicking `demolish_structure` mid-reveal clears queued reveal slabs and shows the banner.
    run.demolish_structure();
    assert!(
        run.modes
            .banner(crate::app::ms_since(run.start))
            .as_deref()
            .is_some_and(|w| w.contains("demolishing tower")),
        "demolish_structure must show the viewport notice banner"
    );
    assert!(
        run.staged_queue.iter().flatten().all(|op| matches!(
            op,
            svet_world::Op::Stamp {
                policy: svet_world::StampPolicy::Erase,
                ..
            }
        )),
        "demolish_structure must clear pending reveal slabs before queueing Erase slabs"
    );

    // Run 14 demolish slabs (erasing `cap` and upper `base` beneath the roof rock block) while
    // simultaneously sending `DigInput::Dig` and stepping `DigLogic`'s prop on the same ticks.
    let mut saw_carve_during_demolish = false;
    let mut dig_x = 16i32;
    for _ in 0..14 {
        if run.staged_queue.is_empty() {
            break;
        }
        run.hud.stats.last_edit = None;
        run.send(DigInput::Dig {
            origin: f([dig_x, 8, 10]),
            dir: [0, 0, -FIXED_ONE],
            radius: 2 * FIXED_ONE,
        });
        run.tick_server();
        assert_eq!(
            run.hud.stats.last_edit.as_ref().map(|e| e.verb),
            Some("carved"),
            "direct Erase/BodyStep ops must not steal DigLogic's step/carve indices"
        );
        assert_eq!(
            run.world.material_at(VoxelCoord([dig_x, 8, 7])),
            Some(AIR),
            "carve at x={dig_x} applied cleanly alongside demolish"
        );
        saw_carve_during_demolish = true;
        dig_x += 3;
    }
    // Tick twice more so queued `Op::Detach` + `Op::BodyStep` apply.
    run.tick_server();
    run.tick_server();
    assert!(saw_carve_during_demolish);
    let body_count = live_bodies(&run);
    assert!(
        body_count >= 2,
        "demolish must detach the unsupported roof rock block alongside the DigLogic prop (got {body_count} bodies)"
    );
    run.staged_queue.clear();
    run.staged_body_steps = false;
    run.tick_server();
    assert!(
        run.direct_seqs.is_empty(),
        "direct_seqs must drain cleanly: {:?}",
        run.direct_seqs
    );
}
