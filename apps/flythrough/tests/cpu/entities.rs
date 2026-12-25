//! The entities library under `assets/entities/` with no device: every entry
//! (`<name>/<name>.voxtext`, `.vox` and `.rig`) in step and built against the fly-through's
//! tables, so a new entry is checked by being there; and the spider's rows and clips.

use std::path::{Path, PathBuf};

use flythrough::entities::library::with_entity_materials;
use flythrough::viewer::{Viewer, material};
use flythrough::{RUBBLE, cave, showcase, showcase_materials};
use svet_assets::{Rig, VoxFile, VoxText, encode, rig::RigBody};
use svet_world::MaterialTable;

fn library() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities")
}

/// The showcase's table with the sample entities' rows: the table the clip recorder and
/// `--source showcase --model` draw an entry under.
fn showcase_table() -> MaterialTable {
    with_entity_materials(&showcase_materials())
}

/// The library's entries by directory name, sorted.
fn entries() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(library())
        .expect("the library reads")
        .map(|e| e.expect("an entry"))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every entry holds `<name>.voxtext`, `<name>.vox` and `<name>.rig`; the voxtext converts to
/// the committed `.vox`'s bytes; the rig names that `.vox`, builds against the showcase's
/// table with the walker's rows, and has a clip; and the library's README names the entry.
#[test]
fn every_library_entry_is_in_step_and_builds() {
    let names = entries();
    assert!(
        names.contains(&"walker".to_owned())
            && names.contains(&"slime".to_owned())
            && names.contains(&"spider".to_owned())
    );
    let readme = std::fs::read_to_string(library().join("README.md")).expect("README reads");
    for name in &names {
        let dir = library().join(name);
        let text = std::fs::read_to_string(dir.join(format!("{name}.voxtext")))
            .unwrap_or_else(|e| panic!("{name}.voxtext: {e}"));
        let vt = VoxText::parse(&text).unwrap_or_else(|e| panic!("{name}.voxtext: {e}"));
        let committed = std::fs::read(dir.join(format!("{name}.vox")))
            .unwrap_or_else(|e| panic!("{name}.vox: {e}"));
        assert!(
            encode(&vt.to_vox_file()) == committed,
            "{name}.vox is not {name}.voxtext's: regenerate it with the voxtext example"
        );
        let rig_path = dir.join(format!("{name}.rig"));
        let rig_text =
            std::fs::read_to_string(&rig_path).unwrap_or_else(|e| panic!("{name}.rig: {e}"));
        let rig = Rig::parse(&rig_text).unwrap_or_else(|e| panic!("{name}.rig: {e}"));
        assert_eq!(rig.vox, format!("{name}.vox"), "{name}.rig's vox line");
        let mut v = Viewer::open(&rig_path, None).expect("opens");
        assert_eq!(
            v.build_pending(&showcase_table()),
            None,
            "{name}.rig builds"
        );
        let l = v.loaded.as_ref().expect("built");
        assert!(!l.clips.is_empty(), "{name}.rig has a clip");
        assert!(
            readme.contains(&format!("`{name}`")),
            "the library's README.md lists `{name}`"
        );
    }
}

/// The spider maps its nine colours to the named rows (the showcase's three glowing rows among
/// them) and builds into fourteen parts, the body the root and every other part its child,
/// with looping clips `walk` (48 ticks), `idle` (120) and `rear` (60), the one-shot holding
/// clip `death` (36 ticks), and `damaged`/`dead` variants at 30 ticks a second; against the
/// bare cave table, which lacks the showcase's rows, it does not build. A run's own table takes
/// those rows from the material file (`setup::world_table`), so a run builds it on every source.
#[test]
fn the_spider_has_its_rows_parts_and_clips() {
    let path = library().join("spider/spider.rig");
    let rig = Rig::parse(&std::fs::read_to_string(&path).expect("reads")).expect("parses");
    assert!(
        rig.warnings().is_empty(),
        "spider.rig warnings: {:?}",
        rig.warnings()
    );
    let t = showcase_table();
    let body_row = material(&t, "walker").expect("walker row");
    let eye_row = material(&t, "walker eye").expect("walker eye row");
    let mapped: Vec<(u8, Option<svet_world::MaterialId>)> = rig
        .materials
        .iter()
        .map(|m| (m.index, material(&t, &m.name)))
        .collect();
    assert_eq!(
        mapped,
        [
            (1, Some(cave::SHELL)),
            (2, Some(RUBBLE)),
            (3, Some(cave::ROCK)),
            (4, Some(cave::ORE)),
            (5, Some(showcase::CRYSTAL)),
            (6, Some(showcase::AMETHYST)),
            (7, Some(showcase::EMBER)),
            (8, Some(body_row)),
            (9, Some(eye_row)),
        ]
    );
    let parents: Vec<Option<&str>> = rig.parts.iter().map(|p| p.parent.as_deref()).collect();
    assert_eq!(parents[0], None);
    assert!(parents[1..].iter().all(|p| *p == Some("body")));
    let clip_looped: Vec<(&str, bool)> = rig
        .clips
        .iter()
        .map(|c| (c.name.as_str(), c.looped))
        .collect();
    assert_eq!(
        clip_looped,
        [
            ("walk", true),
            ("idle", true),
            ("rear", true),
            ("death", false)
        ]
    );

    let mut v = Viewer::open(&path, Some("walk".into())).expect("opens");
    assert_eq!(v.build_pending(&t), None);
    let l = v.loaded.as_ref().expect("built");
    let legs = (1..=4).flat_map(|i| [format!("leg_l{i}"), format!("leg_r{i}")]);
    let names: Vec<String> = ["body", "abdomen"]
        .map(str::to_owned)
        .into_iter()
        .chain(legs)
        .chain(["palp_l", "palp_r", "fang_l", "fang_r"].map(str::to_owned))
        .collect();
    assert_eq!(l.part_names, names);
    assert_eq!(l.model.parts().len(), 14);
    assert_eq!(l.model.alternates().len(), 1);
    assert_eq!(l.variant_names, ["damaged", "dead"]);
    assert_eq!(l.rate, 30);
    let clips: Vec<(&str, u32)> = l
        .clips
        .iter()
        .map(|(n, c)| (n.as_str(), c.length()))
        .collect();
    assert_eq!(
        clips,
        [("walk", 48), ("idle", 120), ("rear", 60), ("death", 36)]
    );
    assert_eq!(v.clip_name(), Some("walk"));

    let mut cave_only = Viewer::open(&path, None).expect("opens");
    let e = cave_only
        .build_pending(&with_entity_materials(&flythrough::cave_materials()))
        .expect("the cave's table has no crystal row");
    assert!(e.contains("unknown material `crystal`"), "{e}");
}

/// Plan 0085 Phase 3: `spider.rig` defines one-shot `death` (`Playback::ended(36) == true`,
/// holding its final pose) and `damaged`/`dead` variants (`leg_l2` hidden, `leg_r2` swapped
/// to `leg_broken`, charred `shell -> rubble`/`rock` and extinguished eyes/crystals).
#[test]
fn the_spider_has_damaged_dead_variants_and_holding_death_clip() {
    use svet_entity::{EntitySet, Playback, sample};
    use svet_world::Fixed3;

    let path = library().join("spider/spider.rig");
    let t = showcase_table();
    let eye_row = material(&t, "walker eye").expect("walker eye row");
    let mut v = Viewer::open(&path, Some("walk".into())).expect("opens");
    assert_eq!(v.build_pending(&t), None);
    let l = v.loaded.as_ref().expect("built");

    let walk = &l.clips[0].1;
    let death = &l.clips[3].1;
    let pb_walk = Playback {
        clip: walk.clone(),
        start_tick: 0,
        rate: 256,
    };
    assert!(!pb_walk.ended(0));
    assert!(!pb_walk.ended(48));
    assert!(!pb_walk.ended(500));
    let pb_death = Playback {
        clip: death.clone(),
        start_tick: 0,
        rate: 256,
    };
    assert!(!pb_death.ended(0));
    assert!(!pb_death.ended(35));
    assert!(pb_death.ended(36));
    assert!(pb_death.ended(100));
    assert_eq!(
        sample(&l.model, &l.rest, death, 36),
        sample(&l.model, &l.rest, death, 120)
    );

    let damaged = l.model.variant(1).expect("damaged variant");
    assert_ne!(damaged.hidden & (1 << 4), 0, "leg_l2 hidden");
    assert_eq!(damaged.volume[5], 1, "leg_r2 swapped to leg_broken");
    assert_eq!(l.model.remap_material(1, cave::SHELL), RUBBLE);
    assert_eq!(
        l.model.remap_material(1, showcase::AMETHYST),
        showcase::EMBER
    );
    assert_eq!(l.model.remap_material(2, cave::SHELL), cave::ROCK);
    assert_eq!(l.model.remap_material(2, eye_row), RUBBLE);

    let walk0 = sample(&l.model, &l.rest, walk, 0);
    let mut set = EntitySet::new();
    let id = set
        .insert(l.model.clone(), walk0.clone())
        .expect("spider fits");
    let composed = walk0.compose(&l.model).expect("walk0 composes");
    let find_exposed_shell = |set: &EntitySet, part_idx: usize| -> Fixed3 {
        let vol = &l.model.parts()[part_idx].volume;
        let [sx, sy, sz] = vol.size();
        for z in (0..sz).rev() {
            for y in 0..sy {
                for x in 0..sx {
                    if vol.get([x as i32, y as i32, z as i32]) != Some(cave::SHELL) {
                        continue;
                    }
                    let pt = composed
                        .part_point(
                            part_idx,
                            [
                                x as i32 * 256 + 128,
                                y as i32 * 256 + 128,
                                z as i32 * 256 + 128,
                            ],
                        )
                        .expect("part point");
                    let o = Fixed3([pt.0[0], pt.0[1], pt.0[2] + 40 * 256]);
                    if let Some(hit) = set.raycast(o, [0, 0, -256], 80 * 256)
                        && hit.part == part_idx as u8
                        && hit.material == cave::SHELL
                    {
                        return o;
                    }
                }
            }
        }
        panic!("exposed SHELL voxel on part {part_idx}");
    };
    let leg_origin = find_exposed_shell(&set, 4);
    let body_origin = find_exposed_shell(&set, 0);

    set.set_variant(id, 1).expect("set damaged");
    assert!(
        set.raycast(leg_origin, [0, 0, -256], 80 * 256)
            .is_none_or(|h| h.part != 4),
        "damaged hides leg_l2"
    );
    let body_hit = set
        .raycast(body_origin, [0, 0, -256], 80 * 256)
        .expect("damaged hits body");
    assert_eq!(body_hit.part, 0);
    assert_eq!(body_hit.material, RUBBLE);
}

/// The library's rigs built against the showcase's table carry their bodies and strides in
/// world units (detail 2: two model voxels to a world voxel): the walker a ground body, the
/// spider a surface body, each a non-zero `walk` stride.
#[test]
fn the_committed_library_builds() {
    let mut t = showcase_table();
    let mut build = |name: &str| {
        let dir = library().join(name);
        let rig =
            Rig::parse(&std::fs::read_to_string(dir.join(format!("{name}.rig"))).unwrap()).unwrap();
        let vox = VoxFile::parse(&std::fs::read(dir.join(&rig.vox)).unwrap()).unwrap();
        let lookup = t.clone();
        let mut rows = svet_assets::PaletteRows::new(&mut t, svet_assets::DEFAULT_EMISSION_FACTOR);
        rig.build(&vox, &|n| material(&lookup, n), &mut rows)
            .unwrap()
    };
    let walk_stride = |m: &svet_assets::rig::RigModel| {
        m.clips
            .iter()
            .find(|(n, _)| n == "walk")
            .map(|(_, c)| c.stride())
    };
    let walker = build("walker");
    assert_eq!(
        walker.body,
        Some(RigBody::Ground {
            radius: 512,
            height: 3328,
            step: 512
        })
    );
    assert_eq!(walk_stride(&walker), Some(2048));
    let spider = build("spider");
    assert_eq!(
        spider.body,
        Some(RigBody::Surface {
            radius: 1536,
            reach: 384
        })
    );
    assert_eq!(walk_stride(&spider), Some(3072));
}

/// Plan 0079 Phase 4 done-when 3: the walker's `walk` (30 ticks, stride 2048) follows the
/// distance: 2048 units moved is clip tick 0 again, exactly, and 1024 is tick 15; a wandering
/// walker that stands still fades into `idle` over 8 ticks (weight 32 a tick from the last
/// walk pose) and at the 8th tick stands in `blend(last walk pose, idle at tick 0, 256)`.
#[test]
fn the_walk_clip_follows_the_distance() {
    use flythrough::entities::mover::{Mover, walk_tick};
    use flythrough::viewer::Play;
    use svet_entity::{blend, sample};

    let path = library().join("walker/walker.rig");
    let mut v = Viewer::open(&path, Some("walk".into())).expect("opens");
    assert_eq!(v.build_pending(&showcase_table()), None);
    let l = v.loaded.clone().expect("built");
    let clip = |name: &str| {
        l.clips
            .iter()
            .find(|(n, _)| n == name)
            .expect(name)
            .1
            .clone()
    };
    let (walk, idle) = (clip("walk"), clip("idle"));
    let at = |d: i64| walk.clip_tick(walk_tick(d, &walk).expect("a stride"));
    assert_eq!((at(0), at(1024), at(2048), at(3072)), (0, 15, 0, 15));

    let body = v.body.expect("a body");
    let play = Play::start(&l, 0);
    let rest = sample(&l.model, &l.rest, &walk, 0);
    let mut m = Mover::new(
        body,
        [0.0; 3],
        [0.0, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        (1, 0),
        rest,
    );
    // 1024 units in 24 ticks of 43 (and 8 more): the walk at the distance's tick.
    for _ in 0..24 {
        m.animate(43, true, true, (&l, &play));
    }
    m.animate(8, true, true, (&l, &play));
    assert_eq!(m.distance, 1040);
    let last_walk = sample(&l.model, &l.rest, &walk, 1040 * 30 / 2048);
    assert_eq!(*m.parts(), last_walk);
    let idle0 = sample(&l.model, &l.rest, &idle, 0);
    for k in 1..=8u16 {
        m.animate(0, true, true, (&l, &play));
        assert_eq!(
            *m.parts(),
            blend(&last_walk, &idle0, 32 * k),
            "still tick {k}"
        );
    }
    assert_eq!(*m.parts(), blend(&last_walk, &idle0, 256));
    assert_eq!(m.still, 8);
}

/// Plan 0082 Phase 3: `slime.rig` builds cleanly against the showcase table with three parts
/// (`body`, `eye_l`, `eye_r`), `bounce` (40 ticks, stride 2048) and `idle` (60 ticks) clips,
/// volume-preserving non-uniform `body` scale keys, and child eyes that follow `body`'s scaled
/// pivots while keeping `SCALE_ONE` during `bounce` (ADR-0064).
#[test]
fn the_slime_has_its_rows_parts_scale_clips_and_child_pivots() {
    use svet_entity::{SCALE_ONE, sample};

    let path = library().join("slime/slime.rig");
    let _rig = Rig::parse(&std::fs::read_to_string(&path).expect("reads")).expect("parses");
    let t = showcase_table();
    let mut v = Viewer::open(&path, Some("bounce".into())).expect("opens");
    assert_eq!(v.build_pending(&t), None);
    let l = v.loaded.as_ref().expect("built");
    assert_eq!(l.part_names, ["body", "eye_l", "eye_r"]);
    assert_eq!(l.model.parts()[0].parent, None);
    assert_eq!(l.model.parts()[1].parent, Some(0));
    assert_eq!(l.model.parts()[2].parent, Some(0));
    assert_eq!(l.rate, 30);
    let clips: Vec<(&str, u32, i32)> = l
        .clips
        .iter()
        .map(|(n, c)| (n.as_str(), c.length(), c.stride()))
        .collect();
    assert_eq!(clips, [("bounce", 40, 2048), ("idle", 60, 0)]);
    assert_eq!(
        v.body,
        Some(RigBody::Ground {
            radius: 640,
            height: 1280,
            step: 512,
        })
    );

    let bounce = &l.clips[0].1;
    let rest_c = l.rest.compose(&l.model).unwrap();
    let rest_eye_l = rest_c.part_point(1, l.model.parts()[1].pivot).unwrap();

    // Tick 6: anticipation squash (1.375, 1.375, 0.5) = [352, 352, 128].
    let squash = sample(&l.model, &l.rest, bounce, 6);
    assert_eq!(squash.parts[0].s, [352, 352, 128]);
    assert_eq!(squash.parts[1].s, [SCALE_ONE; 3]);
    assert_eq!(squash.parts[2].s, [SCALE_ONE; 3]);
    let squash_c = squash.compose(&l.model).unwrap();
    let squash_eye_l = squash_c.part_point(1, l.model.parts()[1].pivot).unwrap();
    // Eye moves outward (-x/-y) and downward (-z) with the squashed body pivot!
    assert!(squash_eye_l.0[0] < rest_eye_l.0[0]);
    assert!(squash_eye_l.0[1] < rest_eye_l.0[1]);
    assert!(squash_eye_l.0[2] < rest_eye_l.0[2]);

    // Tick 11: launch stretch (0.75, 0.75, 1.5) = [192, 192, 384] + upward lift.
    let stretch = sample(&l.model, &l.rest, bounce, 11);
    assert_eq!(stretch.parts[0].s, [192, 192, 384]);
    assert_eq!(stretch.parts[1].s, [SCALE_ONE; 3]);
    let stretch_c = stretch.compose(&l.model).unwrap();
    let stretch_eye_l = stretch_c.part_point(1, l.model.parts()[1].pivot).unwrap();
    assert!(stretch_eye_l.0[2] > rest_eye_l.0[2]);

    // Wandering mover falls back to the first striding clip (`bounce`) when no clip is named
    // `walk`, animating non-uniform scale instead of freezing in `SCALE_ONE` rest pose.
    let play = flythrough::viewer::Play::start(l, 0);
    let mut m = flythrough::entities::mover::Mover::new(
        v.body.expect("slime ground body"),
        [0.0; 3],
        [0.0, 0.0, 1.0],
        [0.0, -1.0, 0.0],
        (1, 0),
        l.rest.clone(),
    );
    // 10 ticks * 32 = 320 fixed units -> 320 * 40 / 2048 = tick 6 (squash [352, 352, 128]).
    for _ in 0..10 {
        m.animate(32, true, true, (l, &play));
    }
    assert_ne!(
        m.parts().parts[0].s,
        [SCALE_ONE; 3],
        "wandering slime must animate bounce scale"
    );
    assert_eq!(m.parts().parts[0].s, [352, 352, 128]);
    assert_eq!(m.parts().parts[1].s, [SCALE_ONE; 3]);
    assert_eq!(m.parts().parts[2].s, [SCALE_ONE; 3]);
}

/// `rig_material_names` also collects `from` and `to` material names declared only inside
/// `variant` `remap` blocks, without duplicates.
#[test]
fn rig_material_names_collects_variant_remap_rows() {
    use flythrough::cli::parse_args_from;
    use flythrough::entities::library::rig_material_names;

    let tmp = std::env::temp_dir().join(format!("svet-rig-remap-names-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let rig_path = tmp.join("remap_only.rig");
    std::fs::write(
        &rig_path,
        "vox dummy.vox\n\
         rate 30\n\
         material 1 shell\n\
         part body node body at 0 0 0 pivot 0 0 0 detail 2\n\
         variant charred\n\
         remap shell obsidian\n\
         remap ash cinder\n\
         remap obsidian cinder\n",
    )
    .expect("writes temp rig");

    let args = parse_args_from(["--model".into(), rig_path.to_string_lossy().into_owned()])
        .expect("parses args");
    let names = rig_material_names(&args);
    let _ = std::fs::remove_dir_all(&tmp);

    assert!(
        names.contains(&"obsidian".to_owned()),
        "missing to-row: {names:?}"
    );
    assert!(
        names.contains(&"ash".to_owned()),
        "missing from-row: {names:?}"
    );
    assert!(
        names.contains(&"cinder".to_owned()),
        "missing second to-row: {names:?}"
    );
    assert_eq!(
        names.iter().filter(|n| n.as_str() == "cinder").count(),
        1,
        "duplicate remap row: {names:?}"
    );
}
