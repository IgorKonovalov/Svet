use super::super::library::{self, load_walker, walker_rig_path, with_entity_materials};
use super::super::sync_models;
use super::*;

fn walker_walkers(table: &MaterialTable) -> Walkers {
    let mut viewer = Viewer::open(&walker_rig_path(), Some("walk".into())).expect("opens");
    assert_eq!(viewer.build_pending(table), None);
    Walkers::default().with_viewer(Some(viewer))
}

#[test]
fn a_walker_faces_the_eye() {
    // At yaw 0 the front is -y: an eye at -y gives yaw 0, one at +x a quarter turn.
    assert!(facing([0.0; 3], [0.0, -5.0, 0.0]).abs() < 1e-6);
    let q = facing([0.0; 3], [5.0, 0.0, 0.0]);
    assert!((q - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "{q}");
}

#[test]
fn missing_library_returns_clean_diagnostic_without_panicking() {
    let table = with_entity_materials(&MaterialTable::new());
    let missing = std::path::Path::new("/nonexistent/svet-no-such-library-0168");
    let lib = library::scan(missing);
    assert!(lib.entries.is_empty());
    assert_eq!(lib.notes.len(), 1);
    assert!(
        lib.notes[0].contains("svet-no-such-library-0168"),
        "{:?}",
        lib.notes
    );

    let mut w = Walkers::with_ring(4).with_library(lib);
    let err = w
        .place_selected(&table, [0.0; 3], [0.0, -9.0, 0.0])
        .expect_err("missing library refuses placement");
    assert!(err.contains("svet-no-such-library-0168"), "{err}");

    // `--entities 4` ring placement reports cleanly and places zero entities.
    w.place_ring(&table, [0.0; 3], |_, _| Some(0.0));
    assert!(w.placed.is_empty());
    assert_eq!(w.ring, 0);
}

#[test]
fn the_hud_row_and_the_banner_count_the_walkers() {
    let table = with_entity_materials(&MaterialTable::new());
    let mut w = walker_walkers(&table);
    assert!(w.place(&table, [0.0; 3], [0.0, -9.0, 0.0]));
    assert!(w.place(&table, [9.0, 0.0, 0.0], [0.0, -9.0, 0.0]));
    (w.drawn, w.parts, w.over) = (2, 12, 0);
    let mut row = String::new();
    w.write_row(&mut row);
    assert_eq!(row, "entities 2/512 parts 12/2048 over 0");
    assert_eq!(w.count_words(), "entities 2/512");
    w.remove_newest();
    assert_eq!(w.placed.len(), 1);
    assert_eq!(w.set.len(), 1);
}

/// Plan 0078 Phase 3 done-when 4: the instance table's write over 64 walkers
/// allocates nothing after the first of 101 writes (the walkers' display poses refreshed in
/// place between them; the mirror's `set_entity_displays` is this write and two
/// `write_buffer` calls).
#[test]
fn write_allocates_nothing_after_warm_up() {
    use super::super::Bookkeeping;
    use crate::test_support::counting;
    use svet_render::internals::EntityInstances;

    let table = with_entity_materials(&crate::cave_materials());
    let mut w = walker_walkers(&table);
    for i in 0..64 {
        let feet = [(i % 8) as f32 * 20.0, (i / 8) as f32 * 20.0, 2.0];
        assert!(w.place(&table, feet, [0.0, -9.0, 2.0]));
    }
    let mut pool =
        Bookkeeping::new(svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    assert_eq!(sync_models(&mut w, &mut pool, &table), None);
    w.toggle_walk();
    let mut inst = EntityInstances::new();
    let mut bytes = Vec::with_capacity(101);
    for _ in 0..101 {
        w.step(1.0 / 60.0);
        w.refresh_displays();
        let before = counting::bytes();
        inst.write(
            &pool.0,
            w.displays().iter().map(|(id, h, d)| (*id, *h, Some(d))),
        );
        bytes.push(counting::bytes() - before);
    }
    assert!(bytes[0] > 0, "the first write grows the scratch");
    assert_eq!(bytes[1..], [0; 100]);
    assert_eq!((inst.entities_drawn(), inst.parts_drawn()), (64, 384));
}

/// Plan 0078 Phase 2 done-when 2: with the walker uploaded the row shows the pool bytes
/// rounded up to KB, and `pool 0/8192 KB` once the pool is cleared and read again.
#[test]
fn the_hud_row_shows_the_pool() {
    use super::super::Bookkeeping;

    let table = with_entity_materials(&MaterialTable::new());
    let (model, _) = load_walker(&table);
    let want_bytes = library::pool_bytes(&model);
    let want_kb = want_bytes.div_ceil(1024);
    let mut w = walker_walkers(&table);
    assert!(w.place(&table, [0.0; 3], [0.0, -9.0, 0.0]));
    (w.drawn, w.parts, w.over) = (1, 6, 0);
    let mut pool =
        Bookkeeping::new(svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
    assert_eq!(sync_models(&mut w, &mut pool, &table), None);
    assert_eq!(pool.0.used_bytes(), want_bytes);
    let row = |w: &Walkers| {
        let mut row = String::new();
        w.write_row(&mut row);
        row
    };
    assert_eq!(
        row(&w),
        format!("entities 1/512 parts 6/2048 over 0 pool {want_kb}/32768 KB")
    );
    pool.0.clear();
    assert_eq!(sync_models(&mut w, &mut pool, &table), None);
    assert_eq!(
        row(&w),
        "entities 1/512 parts 6/2048 over 0 pool 0/32768 KB"
    );
}

/// `` ` `` shows the count in the banner (`run::keys` passes it to `show_lights`), and the HUD's
/// mode block gains the walkers' row once one is placed.
#[test]
fn the_banner_names_the_walkers_after_the_key() {
    let table = with_entity_materials(&MaterialTable::new());
    let mut m = crate::hud::Modes::new(svet_render::settings::Lighting::default(), 0.0)
        .with_walkers(walker_walkers(&table));
    let mut rows = String::new();
    m.write_rows(&mut rows);
    assert!(!rows.contains("entities"), "no walker, no row");
    assert_eq!(crate::toggles::KEY_WALKER, svet_app::KeyCode::Backquote);
    for x in [0.0, 9.0] {
        assert!(m.walkers.place(&table, [x, 0.0, 0.0], [0.0, -9.0, 0.0]));
    }
    m.show_lights(m.walkers.count_words(), 10.0);
    assert!(
        m.banner(10.0)
            .unwrap()
            .lines()
            .any(|l| l == "entities 2/512")
    );
    (m.walkers.drawn, m.walkers.parts) = (2, 12);
    let mut rows = String::new();
    m.write_rows(&mut rows);
    assert!(
        rows.lines()
            .any(|l| l == "entities 2/512 parts 12/2048 over 0"),
        "{rows}"
    );
}

/// `F12` flips the eye lights and names the mode in the banner; on, each walker carries one
/// warm shadowing light in front of its eyes, none bouncing.
#[test]
fn the_eye_light_key_names_its_mode() {
    let table = with_entity_materials(&MaterialTable::new());
    let mut m = crate::hud::Modes::new(svet_render::settings::Lighting::default(), 0.0)
        .with_walkers(walker_walkers(&table));
    // Facing -y: the eye at -y of the feet.
    assert!(m.walkers.place(&table, [10.0, 20.0, 2.0], [10.0, 0.0, 8.0]));
    let lights = m.walkers.eye_lights();
    assert_eq!(lights.len(), 1);
    let l = lights[0];
    assert_eq!(
        (l.color, l.intensity),
        (EYE_LIGHT_COLOR, EYE_LIGHT_INTENSITY)
    );
    assert_eq!(
        l.flags,
        svet_render::Light::ON | svet_render::Light::SHADOWS
    );
    // Legs 6, torso 6 and 1.75 up the head in world voxels over the feet (walker.rig);
    // the face is 1.5 voxels in front of the feet's centre, the light half a voxel past it.
    assert_eq!(l.pos, [10.0, 18.0, 15.75]);
    let words = m.walkers.toggle_eye_lights();
    m.show_lights(words.to_owned(), 5.0);
    assert!(
        m.banner(5.0)
            .unwrap()
            .lines()
            .any(|l| l == "eye lights off")
    );
    assert!(m.walkers.eye_lights().is_empty());
    assert_eq!(m.walkers.toggle_eye_lights(), "eye lights on");
}

/// Refreshing the drawn parts allocates nothing per entity once its storage has grown:
/// the library walker's instances, each with a body, draw between their movers' two poses
/// and allocate nothing, one instance or four.
#[test]
fn refreshing_the_displays_allocates_nothing_per_entity() {
    use crate::test_support::counting;

    let table = with_entity_materials(&crate::cave_materials());
    let (model, _) = load_walker(&table);
    let mut pool = svet_render::internals::VolumePool::new(1 << 20);
    let h1 = pool.upload(&model, &table).unwrap().handle;
    let mut viewer = Viewer::open(&walker_rig_path(), Some("walk".into())).expect("opens");
    assert_eq!(viewer.build_pending(&table), None);
    viewer.handle = Some(h1);
    let mut w = Walkers::default().with_viewer(Some(viewer));
    let refresh = |w: &mut Walkers| {
        let before = counting::bytes();
        w.step(1.0 / 45.0);
        w.refresh_displays();
        counting::bytes() - before
    };
    assert!(w.place(&table, [0.0, 0.0, 2.0], [0.0, -9.0, 2.0]));
    refresh(&mut w);
    let one = refresh(&mut w);
    for i in 1..4 {
        assert!(w.place(&table, [i as f32 * 20.0, 0.0, 2.0], [0.0, -9.0, 2.0]));
    }
    refresh(&mut w);
    let four = refresh(&mut w);
    assert_eq!(w.displays().len(), 4);
    assert!(w.placed.iter().all(|p| p.mover.is_some()));
    assert_eq!(
        (one, four),
        (0, 0),
        "the movers' poses are drawn as they are"
    );
}
