//! Session tests over a real `Run`: live `.vox` import, Stamp vs Entity Prop placement,
//! light wall preview (Analytic + Emissive voxel lamp), and `--features profiler` dump.

use super::Session;
#[cfg(feature = "profiler")]
use crate::profiler::{Export, Session as Profiler};
use crate::test_support::{bare_run, carved_rock};

/// Plan 0118 Phase 2: `act profiler dump` over a run whose collector holds 10 frames answers
/// `ok profiler dump`, the notice names the dump's directory, and that directory holds
/// `tree.txt`.
#[cfg(feature = "profiler")]
#[test]
fn act_takes_a_dump_under_the_feature() {
    let base = std::env::temp_dir().join(format!("svet-inspect-dump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let _profiler = Profiler::start(Some(&base), Export::default());
    for _ in 0..10 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        std::hint::black_box((0..1000u64).sum::<u64>());
    }
    profiling::finish_frame!();
    let mut run = bare_run(carved_rock());
    let mut s = Session::default();
    let mut out = Vec::new();
    s.handle("act\tprofiler dump", &mut run, &mut out);
    assert_eq!(out, ["ok\tprofiler dump"]);
    let notice = run
        .notice
        .as_ref()
        .map(|(l, _)| l.clone())
        .expect("a notice");
    let trace = notice
        .strip_prefix("profiler: dump written to ")
        .unwrap_or_else(|| panic!("the notice names the dump: {notice}"));
    let dir = std::path::Path::new(trace)
        .parent()
        .expect("the trace's directory");
    assert!(
        dir.starts_with(&base),
        "{} under {}",
        dir.display(),
        base.display()
    );
    assert!(dir.join("tree.txt").is_file(), "{}", dir.display());
    let _ = std::fs::remove_dir_all(&base);
}

fn write_test_vox(name: &str) -> std::path::PathBuf {
    let mut file = svet_assets::VoxFile::default();
    file.palette[1] = [220, 40, 30, 255];
    file.palette[2] = [30, 210, 70, 255];
    file.palette[3] = [40, 90, 230, 255];
    file.models.push(svet_assets::VoxModel {
        size: [2, 2, 2],
        voxels: vec![
            [0, 0, 0, 1],
            [1, 0, 0, 2],
            [0, 1, 0, 3],
            [1, 1, 0, 1],
            [0, 0, 1, 2],
            [1, 0, 1, 3],
            [0, 1, 1, 1],
            [1, 1, 1, 2],
        ],
    });
    file.materials[2] = svet_assets::vox::VoxMaterial {
        kind: svet_assets::vox::VoxMaterialKind::Emit { emit: 0.8, flux: 1 },
    };
    file.materials[3] = svet_assets::vox::VoxMaterial {
        kind: svet_assets::vox::VoxMaterialKind::Glass {
            trans: 0.5,
            rough: 0.1,
        },
    };
    let dir = std::env::temp_dir().join(format!("svet-import-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.vox"));
    std::fs::write(&path, svet_assets::encode(&file)).expect("write fixture vox");
    path
}

/// Plan 0170 Phase 2 done-when: sending `import\t<fixture.vox>` on a live `Run` keeps
/// `run.frame > 0` (zero world reload), appends new palette rows live, selects its 3D ghost,
/// stamps exact voxel counts in Stamp mode (`Op::Stamp`), and spawns a ray-pickable `EntityId`
/// in Prop mode.
#[test]
fn import_vox_live_zero_reload_stamps_and_spawns_ray_pickable_prop() {
    let vox_path = write_test_vox("live_crate");
    let mut run = bare_run(carved_rock());
    run.frame = 7;
    run.modes.clear_box = false;
    run.fly.camera.position = svet_render::glam::Vec3::new(10.5, 10.5, 10.5);
    run.fly.camera.yaw = 0.0;
    run.fly.camera.pitch = 0.0;
    let mats_before = run.world.materials().len();

    let mut s = Session::default();
    let mut out = Vec::new();
    s.handle(
        &format!("import\t{}", vox_path.display()),
        &mut run,
        &mut out,
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].starts_with("ok\timport\tlive_crate\t"),
        "unexpected import reply: {}",
        out[0]
    );
    assert_eq!(run.frame, 7, "zero world teardown/restart");
    assert!(!run.switch, "import must not trigger run switch");
    let mats_after = run.world.materials().len();
    assert_eq!(
        mats_after,
        mats_before + 3,
        "three new .vox palette rows appended"
    );
    assert!(run.modes.walkers.belt.on, "placement mode activated");
    assert!(
        run.modes.walkers.frame.is_some(),
        "3D structure ghost active"
    );

    // Stamp mode: Left-Click stamps all 8 voxels (2x2x2) with the newly appended material ids.
    let corner = run.modes.walkers.frame.as_ref().expect("ghost").corner;
    let mut click = svet_app::Input::default();
    click.button_down(svet_app::MouseButton::Left);
    run.handle_input(&click);
    let _ = run.net.as_mut().expect("net").server.tick();
    let mut stamped = 0usize;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let m = run
                    .world
                    .material_at([corner[0] + dx, corner[1] + dy, corner[2] + dz])
                    .expect("resident");
                assert!(
                    usize::from(m) >= mats_before && usize::from(m) < mats_after,
                    "stamped voxel at ({dx},{dy},{dz}) has material {m}, expected in {mats_before}..{mats_after}"
                );
                stamped += 1;
            }
        }
    }
    assert_eq!(stamped, 8);

    // Prop mode: switch via `set place as prop`, click to spawn a ray-pickable EntityId.
    out.clear();
    s.handle("set\tplace as\tprop", &mut run, &mut out);
    assert_eq!(out, ["ok\tplace as\tplace as prop"]);
    let placed_before = run.modes.walkers.placed.len();
    run.handle_input(&click);
    assert_eq!(run.modes.walkers.placed.len(), placed_before + 1);
    let prop = run.modes.walkers.placed.last().expect("spawned prop");
    let prop_id = prop.id;
    let prop_corner = prop.feet;
    // Exit placement mode so the ghost is dismissed, leaving only the placed prop to ray-pick.
    out.clear();
    s.handle("set\tchoose a structure\tnone", &mut run, &mut out);
    assert!(out.first().is_some_and(|r| r.starts_with("ok\t")));
    let ray_origin = svet_world::Fixed3([
        ((prop_corner[0] - 5.0) * svet_world::FIXED_ONE as f32) as i64,
        ((prop_corner[1] + 1.0) * svet_world::FIXED_ONE as f32) as i64,
        ((prop_corner[2] + 1.0) * svet_world::FIXED_ONE as f32) as i64,
    ]);
    let hit = run
        .modes
        .walkers
        .set
        .raycast(
            ray_origin,
            [svet_world::FIXED_ONE, 0, 0],
            20 * svet_world::FIXED_ONE,
        )
        .expect("spawned prop must be ray-pickable");
    assert_eq!(hit.entity, prop_id);

    let _ = std::fs::remove_file(&vox_path);
}

/// Plan 0170 close review fixes: `import` accepts ASCII case-insensitive `.VOX` extensions and
/// guards `copy = true` with canonical-path equality so importing a relative or symlinked alias of
/// the destination file never truncates the source `.vox`.
#[test]
fn import_vox_accepts_uppercase_extension_and_skips_self_copy_truncation() {
    let base = std::env::temp_dir().join(format!("svet-import-edge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let src = write_test_vox("edge_src");
    let orig_bytes = std::fs::read(&src).expect("read fixture vox");

    let mut run = bare_run(carved_rock());
    run.args.structures_dir = Some(base.clone());
    let mut s = Session::default();
    let mut out = Vec::new();

    // 1. Uppercase `.VOX` extension is accepted.
    let upper = base.join("upper_box.VOX");
    std::fs::create_dir_all(&base).expect("create temp structures dir");
    std::fs::write(&upper, &orig_bytes).expect("write uppercase .VOX");
    s.handle(&format!("import\t{}", upper.display()), &mut run, &mut out);
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].starts_with("ok\timport\tupper_box\t"),
        "uppercase .VOX should import cleanly: {}",
        out[0]
    );

    // 2. Non-canonical path pointing to the exact destination must not truncate on `copy`.
    let dst_dir = base.join("same_box");
    std::fs::create_dir_all(&dst_dir).expect("create same_box dir");
    let dst = dst_dir.join("same_box.vox");
    std::fs::write(&dst, &orig_bytes).expect("write dst .vox");
    let alias = dst_dir.join("..").join("same_box").join("same_box.vox");
    assert_ne!(dst, alias);
    out.clear();
    s.handle(
        &format!("import\t{}\tcopy", alias.display()),
        &mut run,
        &mut out,
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].starts_with("ok\timport\tsame_box\t"),
        "relative alias self-copy should succeed: {}",
        out[0]
    );
    assert_eq!(
        std::fs::read(&dst).expect("read dst after alias import"),
        orig_bytes,
        "self-copy via non-canonical path must not truncate source .vox"
    );

    // 3. Symlink pointing to the destination must also skip self-copy truncation.
    #[cfg(unix)]
    {
        let link = base.join("same_box.vox");
        std::os::unix::fs::symlink(&dst, &link).expect("symlink to dst");
        out.clear();
        s.handle(
            &format!("import\t{}\tcopy", link.display()),
            &mut run,
            &mut out,
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(
            out[0].starts_with("ok\timport\tsame_box\t"),
            "symlink self-copy should succeed: {}",
            out[0]
        );
        assert_eq!(
            std::fs::read(&dst).expect("read dst after symlink import"),
            orig_bytes,
            "self-copy via symlink must not truncate source .vox"
        );
    }

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_dir_all(&base);
}

/// Plan 0170 Phase 2 (2026-12-20): live 3D wall placement preview for both Analytic point light
/// and Emissive voxel lamp, `None` exit-placement choice, and red carve silhouette in carve mode.
#[test]
fn light_wall_preview_places_analytic_and_emissive_voxel_lamp_and_none_exits() {
    let mut run = bare_run(carved_rock());
    run.fly.camera.position = svet_render::glam::Vec3::new(10.5, 10.5, 10.5);
    run.fly.camera.yaw = 0.0;
    run.fly.camera.pitch = 0.0;
    let mut s = Session::default();
    let mut out = Vec::new();

    // Carve mode (not placing): aiming at rock wall activates semi-transparent red carve ghost.
    run.sync_ghost();
    let carve = run
        .modes
        .walkers
        .overlay
        .as_ref()
        .expect("carve silhouette active");
    assert!(matches!(
        carve.key,
        crate::entities::OverlayKey::CarveSphere(_)
    ));
    assert!(carve.rgba[0] > 0.6 && carve.rgba[1] < 0.2 && carve.rgba[3] > 0.3);

    // Analytic point light wall placement preview + LMB commit.
    s.handle(
        "set\tplace a light\tanalytic point light",
        &mut run,
        &mut out,
    );
    assert_eq!(out, ["ok\tplace a light\tanalytic point light"]);
    assert_eq!(
        run.modes.light_place,
        Some(crate::lights::LightPlaceKind::Analytic)
    );
    assert!(matches!(
        run.modes.walkers.overlay.as_ref().map(|o| o.key),
        Some(crate::entities::OverlayKey::LightWall(_))
    ));
    assert!(run.light_preview_point().is_some());
    let mut click = svet_app::Input::default();
    click.button_down(svet_app::MouseButton::Left);
    run.handle_input(&click);
    assert_eq!(
        run.modes.lights.lights.len(),
        1,
        "analytic point light committed"
    );

    // Emissive voxel lamp wall placement preview + LMB stamps 19 emissive voxels into world.
    out.clear();
    s.handle(
        "set\tplace a light\temissive voxel lamp",
        &mut run,
        &mut out,
    );
    assert_eq!(out, ["ok\tplace a light\temissive voxel lamp"]);
    assert_eq!(
        run.modes.light_place,
        Some(crate::lights::LightPlaceKind::VoxelLamp)
    );
    assert!(run.light_preview_point().is_none());
    let mats_before = run.world.materials().len();
    run.handle_input(&click);
    let _ = run.net.as_mut().expect("net").server.tick();
    assert_eq!(
        run.world.materials().len(),
        mats_before + 1,
        "emissive voxel lamp material appended live"
    );
    let lamp_id = mats_before as svet_world::MaterialId;
    let lamp_mat = run
        .world
        .materials()
        .get(lamp_id)
        .cloned()
        .expect("lamp row");
    assert!(
        lamp_mat.emission[0] > 1.0,
        "voxel lamp material is emissive"
    );
    let (_, corner) = run.modes.stamped_structures.last().expect("lamp stamped");
    let mut lamp_voxels = 0usize;
    for dz in 0..3 {
        for dy in 0..3 {
            for dx in 0..3 {
                if run
                    .world
                    .material_at([corner[0] + dx, corner[1] + dy, corner[2] + dz])
                    == Some(lamp_id)
                {
                    lamp_voxels += 1;
                }
            }
        }
    }
    assert_eq!(
        lamp_voxels, 19,
        "3x3x3 chamfered voxel lamp has 19 emissive voxels"
    );

    // Picking `none` exits light placement cleanly.
    out.clear();
    s.handle("set\tplace a light\tnone", &mut run, &mut out);
    assert_eq!(out, ["ok\tplace a light\tnone"]);
    assert_eq!(run.modes.light_place, None);
}

/// Plan 0193 Phase 1 done-when: repeated armed spike freezes overwrite
/// `<root>/latest/{trace.json,tree.txt,frame.png,pose.json}` without adding sibling directories,
/// `dump-profile` refreshes `latest/` headlessly over `svet-inspect`, and manual export writes
/// `<root>/profile-<secs>/` (defaulting to `live/profiles/profile-<secs>/`, never `./profile-*`).
#[test]
fn armed_spike_freeze_and_dump_profile_overwrite_latest_bundle_cleanly() {
    let root = std::env::temp_dir().join(format!("svet-plan0193-p1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut run = bare_run(carved_rock());
    run.hud.profiles_root = Some(root.clone());

    // Push a few frames into the clock ring and trigger three repeated armed spike freezes.
    for spike in 0..3u32 {
        run.fly.camera.position = svet_render::glam::Vec3::new(10.0 + spike as f32 * 2.5, 4.0, 6.0);
        run.modes.clock.minutes = 60.0 * (8.0 + f64::from(spike));
        run.profiler_control(svet_runtime::profiler::ProfilerControl::ArmOverMs(16.7))
            .expect("arm");
        run.hud.profiler_ring.push(crate::profiler::ClockSample {
            index: u64::from(spike + 1),
            wall_ms: 25.0 + spike as f32,
            main_ms: 14.0,
            bake_ms: None,
            cpu: svet_runtime::profiler::CpuStages::default(),
            gpu_ms: None,
            bake_gpu_ms: None,
        });
        run.freeze_if_over(25.0 + spike as f32);
    }

    // Only `latest/` must exist under `root` — zero sibling `profile-*` or temp directories.
    let entries: Vec<String> = std::fs::read_dir(&root)
        .expect("read profiles root")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["latest"]);
    let latest = root.join("latest");
    for name in ["trace.json", "tree.txt", "frame.png", "pose.json"] {
        assert!(latest.join(name).is_file(), "missing latest/{name}");
    }
    let png_bytes = std::fs::read(latest.join("frame.png")).expect("read frame.png");
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n", "valid PNG header");
    let pose_txt = std::fs::read_to_string(latest.join("pose.json")).expect("read pose.json");
    assert!(
        pose_txt.contains("15.000,4.000,6.000"),
        "latest pose updated: {pose_txt}"
    );
    assert!(
        pose_txt.contains("\"--eye\""),
        "repro CLI flags included: {pose_txt}"
    );

    // `dump-profile` over `svet-inspect` refreshes `latest/` headlessly with the updated pose.
    run.fly.camera.position = svet_render::glam::Vec3::new(42.0, -3.5, 9.25);
    let mut s = Session::default();
    let mut out = Vec::new();
    s.handle(
        &format!("dump-profile\t{}", root.display()),
        &mut run,
        &mut out,
    );
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0].starts_with("ok\tdump-profile\t"),
        "unexpected dump-profile reply: {}",
        out[0]
    );
    let refreshed_pose = std::fs::read_to_string(latest.join("pose.json")).expect("read pose.json");
    assert!(
        refreshed_pose.contains("42.000,-3.500,9.250"),
        "dump-profile refreshed pose.json: {refreshed_pose}"
    );

    // Manual export writes `profile-<secs>/` under the profiles root and keeps `latest/` intact.
    let trace_path = run
        .export_profile_bundle(Some(&root), 1_700_000_000)
        .expect("manual export");
    assert_eq!(
        trace_path,
        root.join("profile-1700000000").join("trace.json")
    );
    for name in ["trace.json", "tree.txt", "frame.png", "pose.json"] {
        assert!(
            root.join("profile-1700000000").join(name).is_file(),
            "manual export missing {name}"
        );
    }
    assert_eq!(
        crate::profiler::freeze::dump_dir(None, 42),
        std::path::Path::new("live/profiles").join("profile-42")
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// Plan 0193 Phase 2 done-when: idle `Run` holds `0` poses and `0` thumbnails, armed spike
/// freeze attaches the spike frame's real non-black `320x180` thumbnail to `latest/frame.png`,
/// `ProfilerSnapshot` carries both pose and thumbnails, and `ProfilerControl::Clear` frees RAM.
#[test]
fn profiler_idle_zero_thumbnails_spike_attaches_non_black_png_and_clear_frees_ram() {
    use svet_runtime::profiler::{ProfilerControl, THUMB_HEIGHT, THUMB_RGBA_BYTES, THUMB_WIDTH};

    let root = std::env::temp_dir().join(format!("svet-plan0193-p2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut run = bare_run(carved_rock());
    run.hud.profiles_root = Some(root.clone());

    // Idle by default: capturing off, 0 poses, 0 thumbnails.
    assert!(!run.hud.profiler_capturing);
    assert!(run.hud.pose_ring.is_empty());
    assert!(run.hud.thumb_ring.is_empty());

    // Arm capture, push a real non-black 320x180 thumbnail + pose for spike frame 7, and freeze.
    run.profiler_control(ProfilerControl::ArmOverMs(16.7))
        .expect("arm");
    assert!(run.hud.profiler_capturing);
    let mut rgba = vec![0u8; THUMB_RGBA_BYTES];
    for px in rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[180, 120, 60, 255]);
    }
    run.hud.thumb_ring.push(7, &rgba);
    let spike_pose = svet_runtime::profiler::FramePose {
        position: [11.0, 22.0, 33.0],
        yaw: 0.75,
        pitch: -0.2,
        vfov: 1.0,
        time_of_day_s: 36_000.0,
        entity_tick: 55,
        op_seq: 9,
    };
    run.hud.pose_ring.push(7, spike_pose);
    run.hud.profiler_ring.push(crate::profiler::ClockSample {
        index: 7,
        wall_ms: 28.0,
        main_ms: 14.0,
        bake_ms: None,
        cpu: svet_runtime::profiler::CpuStages::default(),
        gpu_ms: None,
        bake_gpu_ms: None,
    });

    run.freeze_if_over(28.0);
    assert!(!run.hud.profiler_capturing);

    // Snapshot carries both the recorded pose and the thumbnail.
    let snap = run.profiler_snapshot(None);
    assert!(
        snap.frames
            .iter()
            .any(|f| f.index == 7 && f.pose == Some(spike_pose))
    );
    assert_eq!(snap.thumbnails.len(), 1);
    assert_eq!(snap.thumbnails[0].frame_index, 7);

    // `latest/frame.png` decodes to the non-black 320x180 spike thumbnail (not a black placeholder).
    let png_path = root.join("latest").join("frame.png");
    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&png_path).expect("open latest/frame.png"),
    ));
    let mut reader = decoder.read_info().expect("read png info");
    let mut decoded = vec![0u8; reader.output_buffer_size().expect("buf size")];
    let info = reader.next_frame(&mut decoded).expect("decode png");
    assert_eq!((info.width, info.height), (THUMB_WIDTH, THUMB_HEIGHT));
    assert_eq!(&decoded[0..3], &[180, 120, 60]);

    // `ProfilerControl::Clear` frees both rings immediately.
    run.profiler_control(ProfilerControl::Clear).expect("clear");
    assert_eq!(run.hud.thumb_ring.pixel_bytes(), 0);
    assert_eq!(run.hud.pose_ring.bytes(), 0);

    let _ = std::fs::remove_dir_all(&root);
}

/// Plan 0073 Phase 2: `act\tsettings save` persists only window/file deltas (omitting CLI flags)
/// atomically to `settings.toml`, and `act\tsettings reset` restores profile defaults and removes
/// the saved file.
#[test]
fn inspect_settings_save_and_reset_actions_persist_and_clear_file() {
    use crate::settings_file::{ConfigTarget, Layer, load_file};

    let dir = std::env::temp_dir().join(format!("svet-p0073-inspect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("settings.toml");

    let mut run = bare_run(carved_rock());
    run.args.config_target = ConfigTarget::Explicit(path.clone());
    // Simulate a CLI flag override that must NOT be persisted by `settings save`.
    run.args
        .settings_layers
        .set_edit(Layer::Flag, "aerial", "false")
        .unwrap();

    let mut s = Session::default();
    let mut out = Vec::new();
    // Flip `bloom` in window (3 -> 5), then save via `svet-inspect`.
    s.handle("flip\tbloom", &mut run, &mut out);
    assert_eq!(run.modes.bloom.levels, 5);
    out.clear();
    s.handle("act\tsettings save", &mut run, &mut out);
    assert_eq!(out, ["ok\tsettings save"]);
    assert!(path.is_file(), "settings.toml written");
    let loaded = load_file(&path);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(
        loaded.edits.get("bloom_levels").map(String::as_str),
        Some("5")
    );
    assert!(
        !loaded.edits.contains_key("aerial"),
        "CLI flag must not be saved"
    );
    let notice = run.notice.as_ref().map(|(l, _)| l.as_str()).unwrap_or("");
    assert!(notice.starts_with("settings saved:"), "{notice}");

    // Reset via `svet-inspect`: restores bloom to Floor (3) and removes the disk file.
    out.clear();
    s.handle("act\tsettings reset", &mut run, &mut out);
    assert_eq!(out, ["ok\tsettings reset"]);
    assert_eq!(run.modes.bloom.levels, 3);
    assert!(!path.exists(), "settings.toml removed on reset");
    let notice = run.notice.as_ref().map(|(l, _)| l.as_str()).unwrap_or("");
    assert!(notice.starts_with("settings reset:"), "{notice}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan 0085 Phase 3: the `variant` entry exposes `base|damaged|dead` choices on a placed
/// `spider`, switches live via `set\tvariant\t<name>` and `act\tvariant`, updates both
/// `EntitySet::variant` and `Walkers::variants()`, and refuses unknown variant names.
#[test]
fn variant_control_lists_choices_and_switches_live() {
    let table = crate::entities::library::with_entity_materials(&crate::showcase_materials());
    let mut run = bare_run(carved_rock());
    let lib =
        crate::entities::library::scan(std::path::Path::new(crate::entities::library::DEFAULT_DIR));
    run.modes.walkers = crate::entities::Walkers::default().with_library(lib);
    assert_eq!(run.modes.walkers.poll_viewer(0.0, &table), None);
    let si = run
        .modes
        .walkers
        .library
        .entries
        .iter()
        .position(|e| e.name == "spider")
        .expect("spider entry");
    let id = run
        .modes
        .walkers
        .place_entry(&table, si, [10.0, 10.0, 2.0], 0.0)
        .expect("spider placed");

    let mut s = Session::default();
    let mut out = Vec::new();
    s.handle("tree", &mut run, &mut out);
    let row = out
        .iter()
        .find(|line| line.starts_with("entry\tentities\tvariant\t"))
        .expect("variant entry in tree");
    assert!(
        row.ends_with("\tbase|damaged|dead"),
        "expected base|damaged|dead choices, got: {row}"
    );

    out.clear();
    s.handle("set\tvariant\tdamaged", &mut run, &mut out);
    assert_eq!(out, ["ok\tvariant\tdamaged"]);
    assert_eq!(run.modes.walkers.set.variant(id), Some(1));
    assert_eq!(run.modes.walkers.active_variant_name(), Some("damaged"));

    out.clear();
    s.handle("act\tvariant", &mut run, &mut out);
    assert_eq!(out, ["ok\tvariant\tvariant: dead"]);
    assert_eq!(run.modes.walkers.set.variant(id), Some(2));

    out.clear();
    s.handle("set\tvariant\tbase", &mut run, &mut out);
    assert_eq!(out, ["ok\tvariant\tbase"]);
    assert_eq!(run.modes.walkers.set.variant(id), Some(0));

    out.clear();
    s.handle("set\tvariant\tunknown", &mut run, &mut out);
    assert!(
        out.first().is_some_and(|l| l.starts_with("err\t3\t")),
        "expected field 3 error, got: {out:?}"
    );
}

/// Plan 0199 Phase 2: `specimen` protocol verbs (`list`, `load`, `set`, `reset`) enumerate every
/// catalog preset, emit all 11 typed `knob` and `stat` rows, restamp the `stage` plinth cleanly
/// via `WorldWriter` leaving `0` leftover voxels when shrinking, preserve concentric Plan 0194
/// wood rings on carve, and restore the exact preset `Prefab::id` on `reset`.
fn assert_specimen_protocol_verbs() {
    let mut host = super::Sink::new(
        crate::hud::Modes::new(Default::default(), 0.0),
        crate::hud::menu::RunView::default(),
    );
    let mut s = Session::default();
    fn ask(s: &mut Session, host: &mut super::Sink, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        s.handle(line, host, &mut out);
        out
    }
    let listed = ask(&mut s, &mut host, "specimen\tlist");
    assert_eq!(listed.last().map(String::as_str), Some("end"));
    let spec_rows: Vec<&String> = listed
        .iter()
        .filter(|l| l.starts_with("specimen\t"))
        .collect();
    assert_eq!(spec_rows.len(), flora::CATALOG.len());

    let loaded = ask(&mut s, &mut host, "specimen\tload\toak");
    assert!(
        loaded[0].starts_with("ok\tspecimen\tload\toak\t"),
        "{loaded:?}"
    );
    let default_id = host.specimen_stage.last_prefab_id;
    assert_ne!(default_id, 0);
    for key in [
        "seed",
        "habit",
        "height",
        "radius",
        "crown_start",
        "leaders_or_whorls",
        "lean",
        "droop",
        "flare",
        "collar_flare",
        "scar_density",
    ] {
        assert!(
            loaded
                .iter()
                .any(|l| l.starts_with(&format!("knob\t{key}\t"))),
            "missing knob {key} in {loaded:?}"
        );
    }
    for stat in ["voxels", "bricks", "bytes", "build_us", "prefab_id"] {
        assert!(
            loaded
                .iter()
                .any(|l| l.starts_with(&format!("stat\t{stat}\t"))),
            "missing stat {stat} in {loaded:?}"
        );
    }

    let edited = ask(&mut s, &mut host, "specimen\tset\thabit\tdead-snag");
    assert!(
        edited[0] == "ok\tspecimen\tset\thabit\tdead-snag",
        "{edited:?}"
    );
    assert_ne!(host.specimen_stage.last_prefab_id, default_id);

    let reset = ask(&mut s, &mut host, "specimen\treset");
    assert!(
        reset[0].starts_with("ok\tspecimen\treset\toak\t"),
        "{reset:?}"
    );
    assert_eq!(host.specimen_stage.last_prefab_id, default_id);

    // Plan 0200 Phase 1: every new undergrowth, rock, driftwood and fungal preset loads,
    // live-tunes and resets cleanly over the exact same protocol with 0 `apps/editor` edits.
    for (id, knob, val) in [
        ("woody-bush", "height", "20"),
        ("woodland-fern", "radius", "16"),
        ("sedge-tussock", "leaders_or_whorls", "48"),
        ("alpine-cushion", "lean", "4"),
        ("erratic-boulder", "leaders_or_whorls", "8"),
        ("talus-scree", "radius", "16"),
        ("driftwood-log", "height", "48"),
        ("toadstool", "flare", "0"),
        ("goblet-cup", "height", "15"),
        ("giant-mushroom", "height", "220"),
    ] {
        let ld = ask(&mut s, &mut host, &format!("specimen\tload\t{id}"));
        assert!(
            ld[0].starts_with(&format!("ok\tspecimen\tload\t{id}\t")),
            "load {id}: {ld:?}"
        );
        let base_id = host.specimen_stage.last_prefab_id;
        assert_ne!(base_id, 0, "{id} produced zero prefab id");
        let ed = ask(&mut s, &mut host, &format!("specimen\tset\t{knob}\t{val}"));
        assert_eq!(
            ed[0],
            format!("ok\tspecimen\tset\t{knob}\t{val}"),
            "set {id} {knob}={val}: {ed:?}"
        );
        assert_ne!(
            host.specimen_stage.last_prefab_id, base_id,
            "{id} {knob}={val} did not mutate prefab"
        );
        let rs = ask(&mut s, &mut host, "specimen\treset");
        assert!(
            rs[0].starts_with(&format!("ok\tspecimen\treset\t{id}\t")),
            "reset {id}: {rs:?}"
        );
        assert_eq!(host.specimen_stage.last_prefab_id, base_id);
    }
}

#[test]
fn specimen_protocol_and_world_writer_restamp_cleanly_with_wood_rings() {
    // 1. Protocol coverage through `Session` + `Sink`: list, load, set, reset.
    assert_specimen_protocol_verbs();

    // 2. Live `WorldWriter` restamping on a stage plinth: shrinking leaves 0 leftover voxels,
    //    and carving into the trunk exposes concentric sapwood/heartwood wood rings.
    let args = crate::cli::parse_args_from(crate::test_support::argv(&["--source", "specimens"]))
        .expect("parses specimens");
    let table = crate::setup::materials(&args).expect("specimens materials");
    let pal = crate::specimens::palette_from_table(&table);
    let stage = flora::STAGE_ORIGIN;
    let c0 = svet_world::VoxelCoord([stage[0] - 64, stage[1] - 64, 0]).chunk();
    let c1 = svet_world::VoxelCoord([stage[0] + 64, stage[1] + 64, 192]).chunk();
    let extent = svet_world::ChunkExtent::new(
        c0.0,
        [
            c1.0[0] - c0.0[0] + 1,
            c1.0[1] - c0.0[1] + 1,
            c1.0[2] - c0.0[2] + 1,
        ],
    );
    let floor = svet_world::FnSource(|v: [i32; 3]| {
        if v[2] <= stage[2] && (v[0] - stage[0]).abs() <= 44 && (v[1] - stage[1]).abs() <= 44 {
            pal.plinth_stone
        } else if v[2] <= 0 {
            pal.studio_ground
        } else {
            svet_world::AIR
        }
    });
    let (mut writer, _residency) =
        svet_world::World::generate(extent, &floor, &table).into_writer();
    let mut st = crate::specimens::SpecimenStage::new(false);
    st.load_on_writer("oak", &mut writer, &pal)
        .expect("load oak");
    let oak_id = st.last_prefab_id;
    let tall_box = st.active_box.expect("tall oak box");

    // Carve a slice across the lower oak bole (`z = 12..=24`) and verify concentric sapwood &
    // heartwood wood rings are present inside the stamped trunk.
    let carve = svet_world::EditOp::box_(
        svet_world::Fixed3(
            [stage[0] - 12, stage[1] - 12, stage[2] + 12]
                .map(|v| i64::from(v) * svet_world::FIXED_ONE),
        ),
        svet_world::Fixed3(
            [stage[0] + 12, stage[1] + 12, stage[2] + 24]
                .map(|v| i64::from(v) * svet_world::FIXED_ONE),
        ),
        svet_world::Mode::Carve,
    );
    let carved = writer.apply(&carve).expect("carve oak trunk");
    let had_sap = carved
        .changed_from
        .iter()
        .any(|&(m, n)| m == pal.sapwood && n > 0);
    let had_heart = carved
        .changed_from
        .iter()
        .any(|&(m, n)| m == pal.heartwood && n > 0);
    assert!(
        had_sap && had_heart,
        "carving stage oak trunk must expose sapwood & heartwood rings: {:?}",
        carved.changed_from
    );

    // Shrink to a small coral (`table-coral`, height 12) and assert 0 leftover voxels remain
    // anywhere above the coral's height inside the prior oak bounding box.
    st.load_on_writer("table-coral", &mut writer, &pal)
        .expect("load table-coral");
    let mut leftover = 0usize;
    let world = std::sync::Arc::clone(writer.world());
    for z in (stage[2] + 16)..=tall_box[1][2].min(190) {
        for y in tall_box[0][1].max(stage[1] - 60)..=tall_box[1][1].min(stage[1] + 60) {
            for x in tall_box[0][0].max(stage[0] - 60)..=tall_box[1][0].min(stage[0] + 60) {
                let v = svet_world::VoxelCoord([x, y, z]);
                if let Some(ch) = world.store().get(v.chunk()) {
                    let ch = ch.read().unwrap();
                    if ch.brick(v.brick_slot()).get(v.index_in_brick()) != svet_world::AIR {
                        leftover += 1;
                    }
                }
            }
        }
    }
    assert_eq!(
        leftover, 0,
        "shrinking stage specimen left {leftover} stale voxels"
    );

    // Reload oak, edit height, then reset: exact original `Prefab::id` is restored.
    st.load_on_writer("oak", &mut writer, &pal)
        .expect("reload oak");
    let oak_us = st.last_build_us;
    assert_eq!(st.last_prefab_id, oak_id);
    st.set_on_writer("height", "96", &mut writer, &pal)
        .expect("set height");
    let scrub_us = st.last_build_us;
    assert_ne!(st.last_prefab_id, oak_id);
    st.reset_on_writer(&mut writer, &pal).expect("reset oak");
    let reset_us = st.last_build_us;
    assert_eq!(st.last_prefab_id, oak_id);
    println!("specimen stage build_us: oak={oak_us} scrub={scrub_us} reset={reset_us}");

    // Switch to 7-stage lifecycle comparison row and back to isolated single stage.
    st.view_on_writer(flora::StudioView::Lifecycle, &mut writer, &pal)
        .expect("lifecycle view");
    assert_eq!(st.view, flora::StudioView::Lifecycle);
    assert!(st.last_span_x > 160, "lifecycle row spans multiple plinths");
    st.view_on_writer(flora::StudioView::Single, &mut writer, &pal)
        .expect("single view");
    assert_eq!(st.view, flora::StudioView::Single);
}

/// Plan 0199 Phase 5: `--source specimens` defaults `--shot stage` and `show_belt = false`,
/// `--source outdoor` defaults `show_belt = true`, and `show belt` toggles live via protocol and
/// `H`, suppressing/restoring the free-fly creative belt.
#[test]
fn specimens_defaults_to_stage_hides_belt_and_toggles_live() {
    let spec_args =
        crate::cli::parse_args_from(crate::test_support::argv(&["--source", "specimens"]))
            .expect("parses specimens");
    assert_eq!(spec_args.specimens_shot, "stage");
    let spec_modes = spec_args.start_modes(0.0);
    assert!(
        !spec_modes.show_belt,
        "--source specimens must hide creative belt by default"
    );

    let out_args = crate::cli::parse_args_from(crate::test_support::argv(&["--source", "outdoor"]))
        .expect("parses outdoor");
    let out_modes = out_args.start_modes(0.0);
    assert!(
        out_modes.show_belt,
        "--source outdoor must show creative belt by default"
    );

    // Live toggle via `svet-inspect` protocol (`flip\tshow belt`) and `Run::show_free_fly_belt`.
    let mut run = bare_run(carved_rock());
    run.args.headless = false;
    run.modes.show_belt = false;
    assert!(!run.show_free_fly_belt());
    assert!(run.belt_rows([1280, 720], false).is_none());

    let mut s = Session::default();
    let mut r1 = Vec::new();
    s.handle("flip\tshow belt", &mut run, &mut r1);
    assert_eq!(r1, vec!["ok\tshow belt\tshow belt on"]);
    assert!(run.modes.show_belt);
    assert!(run.show_free_fly_belt());
    assert!(run.belt_rows([1280, 720], false).is_some());

    let mut r2 = Vec::new();
    s.handle("flip\tshow belt", &mut run, &mut r2);
    assert_eq!(r2, vec!["ok\tshow belt\tshow belt off"]);
    assert!(!run.modes.show_belt);
    assert!(!run.show_free_fly_belt());
    assert!(run.belt_rows([1280, 720], false).is_none());
}

/// Plan 0199 Phase 5: `STUDIO_RESIDENCY` keeps the full stage plinth, 7-stage lifecycle row and
/// long low-sun shadow rays inside `Tier::Full` (`r_full == 24`), and switching `SpecimenStage`
/// from the initial `SpecimensSource::new_stage` oak to `birch` or `table-coral` leaves `0`
/// ghost oak voxels in either `L0` `World` or `L1` `coarse_chunk`.
#[test]
fn stage_residency_and_specimen_switch_leave_zero_l0_or_l1_ghost_voxels() {
    use svet_world::WorldSource as _;
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    assert_eq!(crate::specimens::STUDIO_RESIDENCY.r_full, 24);
    assert_eq!(crate::specimens::STUDIO_RESIDENCY.r_lod, 28);

    let args = crate::cli::parse_args_from(crate::test_support::argv(&["--source", "specimens"]))
        .expect("parses specimens");
    let table = crate::setup::materials(&args).expect("specimens materials");
    let pal = crate::specimens::palette_from_table(&table);
    let src = flora::SpecimensSource::new_stage(args.seed, pal);
    let stage = flora::STAGE_ORIGIN;
    let c0 = svet_world::VoxelCoord([stage[0] - 128, stage[1] - 128, 0]).chunk();
    let c1 = svet_world::VoxelCoord([stage[0] + 128, stage[1] + 128, stage[2] + 240]).chunk();
    let extent = svet_world::ChunkExtent::new(
        c0.0,
        [
            c1.0[0] - c0.0[0] + 1,
            c1.0[1] - c0.0[1] + 1,
            c1.0[2] - c0.0[2] + 1,
        ],
    );
    let (mut writer, _residency) = svet_world::World::generate(extent, &src, &table).into_writer();
    let mut st = crate::specimens::SpecimenStage::new(true);

    // Switch from initial `new_stage` oak to `birch`, then to small `table-coral`.
    st.load_on_writer("birch", &mut writer, &pal)
        .expect("load birch");
    st.load_on_writer("table-coral", &mut writer, &pal)
        .expect("load table-coral");

    // 0 voxels from the initial oak or birch remain above the coral's height (`z >= stage[2] + 20`)
    // anywhere inside `[-128..=128]` around `STAGE_ORIGIN`.
    let world = std::sync::Arc::clone(writer.world());
    let mut leftover = 0usize;
    for z in (stage[2] + 20)..=(stage[2] + 220) {
        for y in (stage[1] - 120)..=(stage[1] + 120) {
            for x in (stage[0] - 120)..=(stage[0] + 120) {
                let v = svet_world::VoxelCoord([x, y, z]);
                if let Some(ch) = world.store().get(v.chunk()) {
                    let ch = ch.read().unwrap();
                    if ch.brick(v.brick_slot()).get(v.index_in_brick()) != svet_world::AIR {
                        leftover += 1;
                    }
                }
            }
        }
    }
    assert_eq!(
        leftover, 0,
        "switching from initial new_stage oak left {leftover} ghost L0 voxels"
    );

    // `new_stage` L1 `coarse_chunk` emits 0 voxels above plinth (`wz >= 4`).
    let mut l1 = svet_world::layout::Chunk::default();
    let l1_cc = svet_world::ChunkCoord([stage[0].div_euclid(128), stage[1].div_euclid(128), 0]);
    if src.coarse_chunk(ClipCoord::new(1, l1_cc), MipRule::AnySolid, &mut l1) == ClipFill::Cells {
        for z in 2..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let v = svet_world::VoxelCoord([x, y, z]);
                    assert_eq!(
                        l1.brick(v.brick_slot()).get(v.index_in_brick()),
                        svet_world::AIR,
                        "L1 stage coarse_chunk must not retain ghost oak voxels"
                    );
                }
            }
        }
    }
}

/// Plan 0181 Phase 3 (`< 2 s`): `media\tadd\tfire\t...`, `media\tmove`, `media\tset`,
/// `media\tlist` and `media\tremove` mutate the live `Run`'s media list without reloading the
/// world, surface nodes in `scene`, and refuse volumes past `MAX_MEDIA_VOLUMES`.
#[test]
fn media_verb_mutates_live_run_and_refuses_past_max_volumes() {
    fn ask(s: &mut Session, run: &mut crate::run::Run, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        s.handle(line, run, &mut out);
        out
    }

    let mut run = bare_run(carved_rock());
    let mut s = Session::default();

    assert_eq!(ask(&mut s, &mut run, "media\tlist"), ["end"]);
    assert!(!run.switch, "media must never trigger a world reload");

    let added = ask(
        &mut s,
        &mut run,
        "media\tadd\tfire\t4.5\t6.0\t1.2\t0.5\t3.0\t1.3\t3100\t2.0\t700",
    );
    assert_eq!(added, ["ok\tmedia\tadd\t1\tfire"]);
    assert!(!run.switch);
    assert_eq!(run.modes.lights.media.items.len(), 1);
    assert_eq!(run.modes.lights.media.items[0].peak_temp_k, 3100.0);
    assert_eq!(run.modes.lights.media.items[0].coupled_light, 700.0);

    // Mutate parameters and move live without reloading.
    assert_eq!(
        ask(&mut s, &mut run, "media\tset\t1\tpeak_temp_k\t2400"),
        ["ok\tmedia\tset\t1\tpeak_temp_k\t2400"]
    );
    assert_eq!(
        ask(&mut s, &mut run, "media\tset\t1\tdensity\t1.75"),
        ["ok\tmedia\tset\t1\tdensity\t1.75"]
    );
    assert_eq!(
        ask(&mut s, &mut run, "media\tset\t1\talbedo\t0.2,0.18,0.15"),
        ["ok\tmedia\tset\t1\talbedo\t0.2,0.18,0.15"]
    );
    assert_eq!(
        ask(&mut s, &mut run, "media\tmove\t1\t5.0\t6.5\t1.5"),
        ["ok\tmedia\tmove\t1\t5.000\t6.500\t1.500"]
    );

    let listed = ask(&mut s, &mut run, "media\tlist");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1], "end");
    let cols: Vec<&str> = listed[0].split('\t').collect();
    assert_eq!(cols.len(), 13);
    assert_eq!(cols[0], "media");
    assert_eq!(cols[1], "1");
    assert_eq!(cols[2], "fire");
    assert_eq!(cols[3], "5.000");
    assert_eq!(cols[6], "1.750");
    assert_eq!(cols[7], "0.200,0.180,0.150");
    assert_eq!(cols[8], "2400.0");

    // Hierarchy `scene` lists the live volume node under `media`, and `focus` aims at it.
    let scene = ask(&mut s, &mut run, "scene");
    assert!(
        scene
            .iter()
            .any(|l| l.starts_with("node\tmedia-1\tmedia\t"))
    );
    let foc = ask(&mut s, &mut run, "focus\tmedia-1");
    assert!(foc[0].starts_with("ok\tfocus\tmedia-1\t"), "{foc:?}");

    // Belt assignment & placement picker accept media kinds.
    assert_eq!(
        ask(&mut s, &mut run, "set\tplace media\tFire Plume"),
        ["ok\tplace media\tFire Plume"]
    );
    assert_eq!(
        ask(&mut s, &mut run, "belt\tassign\t9\tmedia:fire"),
        ["ok\tbelt\tassign\t9\tmedia:fire"]
    );

    // Fill up to `MAX_MEDIA_VOLUMES` and confirm volume `MAX_MEDIA_VOLUMES + 1` is refused.
    for k in 2..=svet_render::MAX_MEDIA_VOLUMES {
        let rep = ask(
            &mut s,
            &mut run,
            &format!("media\tadd\tfog\t{k}.0\t0.0\t1.0"),
        );
        assert_eq!(rep, [format!("ok\tmedia\tadd\t{k}\tfog")]);
    }
    assert_eq!(
        run.modes.lights.media.items.len(),
        svet_render::MAX_MEDIA_VOLUMES
    );
    let over = ask(&mut s, &mut run, "media\tadd\tsmoke\t99.0\t0.0\t1.0");
    assert!(
        over[0].starts_with("err\t") && over[0].contains("limit of 32"),
        "expected MAX_MEDIA_VOLUMES refusal, got {over:?}"
    );

    // Removing volume 1 frees a slot without reloading the world.
    assert_eq!(
        ask(&mut s, &mut run, "media\tremove\t1"),
        ["ok\tmedia\tremove\t1"]
    );
    assert_eq!(
        run.modes.lights.media.items.len(),
        svet_render::MAX_MEDIA_VOLUMES - 1
    );
    assert!(!run.switch);

    // Malformed trailing args roll back the inserted volume, leaving zero partial volumes.
    let count_before = run.modes.lights.media.items.len();
    let bad = ask(
        &mut s,
        &mut run,
        "media\tadd\tfire\t1.0\t2.0\t3.0\tnot_a_num",
    );
    assert!(
        bad[0].starts_with("err\t"),
        "malformed trailing arg must error, got {bad:?}"
    );
    assert_eq!(
        run.modes.lights.media.items.len(),
        count_before,
        "failed trailing arg must roll back the inserted volume"
    );
}
