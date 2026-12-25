//! Plan 0073 CPU tests: 1:1 `RenderSettings::FIELDS` table coverage across all five `Profile::ALL`
//! presets, `profile < file < flags < window` layering, metric `[metres]` annotations on
//! `--settings` and `inspect::tree`, and TOML round-trip. CPU only, no GPU device.

use flythrough::cli::{parse_args_from, settings_lines, settings_lines_with};
use flythrough::hud::menu::{entries, start_state};
use flythrough::inspect::tree;
use flythrough::settings_file::{
    FIELDS, Layer, Layers, Source, field, format_settings_toml, load_str,
};
use svet_render::{Profile, RenderSettings};

/// Exact 1:1 leaf coverage against `RenderSettings::FIELDS` (same count, names, order and
/// `ApplyClass`) and lossless round-trip across all 5 `Profile::ALL` presets plus every leaf's
/// `with_test_value`.
#[test]
fn field_table_covers_every_render_setting_leaf_across_all_profiles() {
    assert_eq!(FIELDS.len(), RenderSettings::FIELDS.len());
    for (row, &(name, class)) in FIELDS.iter().zip(RenderSettings::FIELDS) {
        assert_eq!(row.name, name, "leaf name mismatch");
        assert_eq!(row.apply, class, "apply class mismatch for {name}");
        assert_eq!(field(name).map(|r| r.name), Some(name));
    }

    for profile in Profile::ALL {
        let orig = RenderSettings::profile(profile);
        let toml_text = format_settings_toml(profile, &orig, true).expect("serialize full profile");
        let loaded = load_str(&toml_text);
        assert!(
            loaded.warnings.is_empty(),
            "{} warnings: {:?}",
            profile.name(),
            loaded.warnings
        );
        assert_eq!(loaded.profile, Some(profile));
        assert_eq!(loaded.edits.len(), FIELDS.len());

        let mut layers = Layers::default();
        layers.set_profile(Layer::File, loaded.profile);
        layers.edits[Layer::File as usize] = loaded.edits;
        let (rebuilt, _) = layers.resolve();
        assert_eq!(rebuilt, orig, "{} TOML round-trip mismatch", profile.name());

        // Every leaf's alternate test value also round-trips cleanly via get/set and TOML.
        for row in FIELDS {
            let mutated = orig
                .with_test_value(row.name)
                .unwrap_or_else(|| panic!("no test value for {}", row.name));
            let mut dst = orig.clone();
            let text = (row.get)(&mutated);
            (row.set)(&mut dst, &text)
                .unwrap_or_else(|e| panic!("{} set({text:?}) failed: {e}", row.name));
            assert_eq!(dst, mutated, "{} get/set round-trip mismatch", row.name);

            let mut dst_toml = orig.clone();
            let val = (row.to_toml)(&mutated);
            (row.from_toml)(&mut dst_toml, &val)
                .unwrap_or_else(|e| panic!("{} from_toml({val:?}) failed: {e}", row.name));
            assert_eq!(dst_toml, mutated, "{} toml round-trip mismatch", row.name);
        }
    }
}

/// Precedence `profile < file < flags < window` holds for both the base profile and per-leaf
/// overrides, with accurate `[source]` attribution.
#[test]
fn layers_enforce_profile_file_flag_window_precedence() {
    let mut layers = Layers::default();
    assert_eq!(layers.effective_profile(), Profile::Floor);
    assert_eq!(layers.profile_source(), Source::Profile);
    assert_eq!(layers.source_of("bloom_levels"), Source::Profile);

    // File layer selects Portable and sets bloom_levels=4, light_cap=8.
    layers.set_profile(Layer::File, Some(Profile::Portable));
    layers.set_edit(Layer::File, "bloom_levels", "4").unwrap();
    layers.set_edit(Layer::File, "light_cap", "8").unwrap();
    let (s, src) = layers.resolve();
    assert_eq!(layers.effective_profile(), Profile::Portable);
    assert_eq!(layers.profile_source(), Source::File);
    assert_eq!(s.bloom_levels, 4);
    assert_eq!(s.light_cap, 8);
    assert_eq!(s.look.translucent_layers, 2, "Portable profile base");
    assert_eq!(src["bloom_levels"], Source::File);
    assert_eq!(src["light_cap"], Source::File);
    assert_eq!(src["look.translucent_layers"], Source::Profile);

    // Flag layer overrides profile to High and bloom_levels=3; light_cap stays File.
    layers.set_profile(Layer::Flag, Some(Profile::High));
    layers.set_edit(Layer::Flag, "bloom_levels", "3").unwrap();
    let (s, src) = layers.resolve();
    assert_eq!(layers.effective_profile(), Profile::High);
    assert_eq!(layers.profile_source(), Source::Flag);
    assert_eq!(s.scale, svet_render::settings::RenderScale::One);
    assert_eq!(s.bloom_levels, 3);
    assert_eq!(s.light_cap, 8);
    assert_eq!(src["bloom_levels"], Source::Flag);
    assert_eq!(src["light_cap"], Source::File);

    // Window layer overrides profile to Rich and bloom_levels=5; overrides Flag and File.
    layers.set_profile(Layer::Window, Some(Profile::Rich));
    layers.set_edit(Layer::Window, "bloom_levels", "5").unwrap();
    let (s, src) = layers.resolve();
    assert_eq!(layers.effective_profile(), Profile::Rich);
    assert_eq!(layers.profile_source(), Source::Window);
    assert_eq!(s.bloom_levels, 5);
    assert!(s.color.ao_ramp, "Rich profile base");
    assert_eq!(s.light_cap, 8);
    assert_eq!(src["bloom_levels"], Source::Window);
    assert_eq!(src["light_cap"], Source::File);
    assert_eq!(src["color.ao_ramp"], Source::Profile);
}

/// Metric distance formatting (`102 m full, 154 m lod` at `Floor`, `1024 m` far limit) and
/// `[source]` tags match across `--settings` and `inspect::tree`.
#[test]
fn settings_and_tree_share_metres_and_source_annotations() {
    let floor = RenderSettings::profile(Profile::Floor);
    let mut layers = Layers::default();
    layers.set_edit(Layer::File, "bloom_levels", "5").unwrap();
    layers.set_edit(Layer::Flag, "aerial", "false").unwrap();
    let mut s = floor.clone();
    s.bloom_levels = 5;
    s.aerial = false;

    let vs = svet_world::World::DEFAULT_VOXEL_SIZE;
    let out = settings_lines_with(&s, &layers, vs);
    let find_line = |key: &str| {
        out.lines()
            .find(|l| l.split_whitespace().next() == Some(key))
            .unwrap_or_else(|| panic!("missing {key} in:\n{out}"))
    };
    let res_line = find_line("build.residency");
    assert!(
        res_line.contains("[profile]") && res_line.contains("[102 m full, 154 m lod]"),
        "{res_line}"
    );
    let far_line = find_line("build.far_draw");
    assert!(far_line.contains("[1024 m far limit]"), "{far_line}");
    assert!(find_line("bloom_levels").contains("[file]"));
    assert!(find_line("aerial").contains("[flag]"));

    // Plain `settings_lines(&floor)` also carries metric annotations.
    let plain = settings_lines(&floor);
    assert!(plain.contains("[102 m full, 154 m lod]"), "{plain}");
    assert!(plain.contains("[1024 m far limit]"), "{plain}");

    // `inspect::tree` reads the exact same table, layers, and metric distances.
    let rows = tree::setting_rows(&s, &layers, vs);
    assert_eq!(rows.len(), RenderSettings::FIELDS.len());
    let tree_res = rows
        .iter()
        .find(|r| r.starts_with("setting\tbuild.residency\t"))
        .expect("build.residency row");
    assert!(
        tree_res.contains("\t[profile]\t") && tree_res.contains("\t[102 m full, 154 m lod]"),
        "{tree_res}"
    );
    let tree_far = rows
        .iter()
        .find(|r| r.starts_with("setting\tbuild.far_draw\t"))
        .expect("build.far_draw row");
    assert!(tree_far.contains("\t[1024 m far limit]"), "{tree_far}");
    assert_eq!(tree::entry_source("bloom", &layers), Some(Source::File));
    assert_eq!(tree::entry_source("aerial", &layers), Some(Source::Flag));
    assert_eq!(
        tree::entry_metres("far field", &s, Profile::Floor, vs).as_deref(),
        Some("1024 m far limit")
    );

    // `entry_row_with_layers` keeps the 8/9-column editor format and surfaces `[source]`/`[metres]`.
    let args = parse_args_from(Vec::<String>::new()).expect("parses");
    let (m, v) = start_state(&args);
    let bloom = entries().find(|e| e.label == "bloom").expect("bloom entry");
    let bloom_row = tree::entry_row_with_layers(&bloom, &m, &v, &s, &layers);
    let cols: Vec<&str> = bloom_row.split('\t').collect();
    assert!(cols.len() == 8 || cols.len() == 9, "{bloom_row}");
    assert!(cols[4].contains("[file]"), "{bloom_row}");

    let full_first = entries()
        .find(|e| e.label == "full-first")
        .expect("full-first entry");
    let ff_row = tree::entry_row_with_layers(&full_first, &m, &v, &s, &layers);
    let ff_cols: Vec<&str> = ff_row.split('\t').collect();
    let expected_ff = format!(
        "[{} m]",
        flythrough::settings_file::chunks_to_metres(
            s.bake.full_first.expect("floor full_first"),
            vs
        )
    );
    assert!(ff_cols[4].contains(&expected_ff), "{ff_row}");
}

/// Phase 2: Linux (`XDG_CONFIG_HOME` / `~/.config`), Windows (`APPDATA`) and macOS
/// (`Library/Application Support`) config paths resolve cleanly from injected env maps.
#[test]
fn per_os_config_paths_resolve_from_injected_env_maps() {
    use flythrough::settings_file::{
        APP_FLYTHROUGH, APP_TESTER, ConfigTarget, ENV_CONFIG, Os, default_config_path_for,
        resolve_config_target,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;

    let env_of = |pairs: &[(&str, &str)]| {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        move |k: &str| map.get(k).cloned()
    };

    // Linux: XDG_CONFIG_HOME wins over HOME/.config.
    let linux_xdg = env_of(&[("XDG_CONFIG_HOME", "/xdg/cfg"), ("HOME", "/home/alice")]);
    assert_eq!(
        default_config_path_for(Os::Linux, APP_FLYTHROUGH, &linux_xdg),
        Some(PathBuf::from("/xdg/cfg/svet-flythrough/settings.toml"))
    );
    let linux_home = env_of(&[("HOME", "/home/alice")]);
    assert_eq!(
        default_config_path_for(Os::Linux, APP_FLYTHROUGH, &linux_home),
        Some(PathBuf::from(
            "/home/alice/.config/svet-flythrough/settings.toml"
        ))
    );
    assert_eq!(
        default_config_path_for(Os::Linux, APP_TESTER, &linux_home),
        Some(PathBuf::from(
            "/home/alice/.config/svet-tester/settings.toml"
        ))
    );

    // Windows: %APPDATA%\<app>\settings.toml.
    let win = env_of(&[("APPDATA", r"C:\Users\Alice\AppData\Roaming")]);
    let win_path =
        default_config_path_for(Os::Windows, APP_FLYTHROUGH, &win).expect("windows path");
    assert_eq!(
        win_path.to_string_lossy().replace('\\', "/"),
        "C:/Users/Alice/AppData/Roaming/svet-flythrough/settings.toml"
    );

    // macOS: $HOME/Library/Application Support/<app>/settings.toml.
    let mac = env_of(&[("HOME", "/Users/alice")]);
    assert_eq!(
        default_config_path_for(Os::MacOs, APP_FLYTHROUGH, &mac),
        Some(PathBuf::from(
            "/Users/alice/Library/Application Support/svet-flythrough/settings.toml"
        ))
    );

    // SVET_CONFIG=none disables default; SVET_CONFIG=/tmp/x.toml selects explicit even on
    // headless or tester runs; headless/tester without SVET_CONFIG ignore default disk file.
    let none_env = env_of(&[("HOME", "/home/alice"), (ENV_CONFIG, "none")]);
    assert_eq!(
        resolve_config_target(Os::Linux, APP_FLYTHROUGH, false, false, &none_env),
        ConfigTarget::Disabled
    );
    assert_eq!(
        resolve_config_target(Os::Linux, APP_FLYTHROUGH, true, false, &linux_home),
        ConfigTarget::Disabled
    );
    assert_eq!(
        resolve_config_target(Os::Linux, APP_FLYTHROUGH, false, true, &linux_home),
        ConfigTarget::Disabled
    );
    let explicit_env = env_of(&[("HOME", "/home/alice"), (ENV_CONFIG, "/tmp/x.toml")]);
    assert_eq!(
        resolve_config_target(Os::Linux, APP_FLYTHROUGH, true, false, &explicit_env),
        ConfigTarget::Explicit(PathBuf::from("/tmp/x.toml"))
    );
    assert_eq!(
        resolve_config_target(Os::Linux, APP_FLYTHROUGH, false, true, &explicit_env),
        ConfigTarget::Explicit(PathBuf::from("/tmp/x.toml"))
    );
}

/// Phase 2: `--tester` and `SVET_CONFIG=none` ignore the default disk file while
/// `SVET_CONFIG=<file>` loads it and layers CLI flags on top.
#[test]
fn tester_and_svet_config_none_ignore_default_file_while_explicit_loads() {
    use flythrough::cli::parse_args_with_env;
    use flythrough::settings_file::{APP_FLYTHROUGH, ConfigTarget, ENV_CONFIG, FILE_NAME, Os};
    use std::collections::HashMap;

    let base = std::env::temp_dir().join(format!("svet-p0073-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let default_file = base.join(APP_FLYTHROUGH).join(FILE_NAME);
    std::fs::create_dir_all(default_file.parent().unwrap()).unwrap();
    std::fs::write(
        &default_file,
        "profile = \"rich\"\n[render]\nbloom_levels = 5\nlight_cap = 8\n",
    )
    .unwrap();

    let custom_file = base.join("custom.toml");
    std::fs::write(
        &custom_file,
        "profile = \"portable\"\n[render]\nbloom_levels = 4\nlight_cap = 6\n",
    )
    .unwrap();

    let env_of = |pairs: &[(&str, &str)]| {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        move |k: &str| map.get(k).cloned()
    };

    // Interactive run loads default XDG file.
    let env_xdg = env_of(&[("XDG_CONFIG_HOME", base.to_str().unwrap())]);
    let interactive = parse_args_with_env(Vec::<String>::new(), Os::Linux, &env_xdg).unwrap();
    assert_eq!(
        interactive.config_target,
        ConfigTarget::Default(default_file.clone())
    );
    assert_eq!(interactive.render_settings().bloom_levels, 5);
    assert_eq!(interactive.render_settings().light_cap, 8);
    assert!(
        interactive.render_settings().color.ao_ramp,
        "Rich profile loaded"
    );

    // CLI flag overrides file value while untouched file keys remain active.
    let with_flag =
        parse_args_with_env(["--bloom".to_owned(), "2".to_owned()], Os::Linux, &env_xdg).unwrap();
    assert_eq!(with_flag.render_settings().bloom_levels, 2);
    assert_eq!(
        with_flag.settings_layers.source_of("bloom_levels"),
        Source::Flag
    );
    assert_eq!(with_flag.render_settings().light_cap, 8);
    assert_eq!(
        with_flag.settings_layers.source_of("light_cap"),
        Source::File
    );

    // `SVET_CONFIG=none` ignores the default disk file.
    let env_none = env_of(&[
        ("XDG_CONFIG_HOME", base.to_str().unwrap()),
        (ENV_CONFIG, "none"),
    ]);
    let disabled = parse_args_with_env(Vec::<String>::new(), Os::Linux, &env_none).unwrap();
    assert_eq!(disabled.config_target, ConfigTarget::Disabled);
    assert_eq!(disabled.render_settings().bloom_levels, 3, "Floor default");
    assert_eq!(disabled.render_settings().light_cap, 16);

    // `--tester` ignores the default disk file when `SVET_CONFIG` is unset.
    let tester = parse_args_with_env(
        [
            "--path".to_owned(),
            "cave".to_owned(),
            "--tester".to_owned(),
        ],
        Os::Linux,
        &env_xdg,
    )
    .unwrap();
    assert_eq!(tester.config_target, ConfigTarget::Disabled);
    assert_eq!(tester.render_settings().bloom_levels, 3, "Floor default");

    // Explicit `SVET_CONFIG=<file>` loads even under `--tester`.
    let env_explicit = env_of(&[
        ("XDG_CONFIG_HOME", base.to_str().unwrap()),
        (ENV_CONFIG, custom_file.to_str().unwrap()),
    ]);
    let tester_explicit = parse_args_with_env(
        [
            "--path".to_owned(),
            "cave".to_owned(),
            "--tester".to_owned(),
        ],
        Os::Linux,
        &env_explicit,
    )
    .unwrap();
    assert_eq!(
        tester_explicit.config_target,
        ConfigTarget::Explicit(custom_file.clone())
    );
    assert_eq!(tester_explicit.render_settings().bloom_levels, 4);
    assert_eq!(tester_explicit.render_settings().light_cap, 6);

    let _ = std::fs::remove_dir_all(&base);
}

/// Phase 2: unknown, mistyped and out-of-range keys warn with exact 1-based line numbers, route
/// to stderr and HUD notices, and keep profile values while valid keys in the same file apply.
#[test]
fn invalid_toml_keys_warn_with_line_numbers_and_keep_profile_values() {
    use flythrough::hud::notice::{config_warnings_stderr, format_config_warnings};

    let text = "\
profile = \"floor\"
bogus_top = 1

[render]
bloom_levels = 99
bloom_threshold = \"bright\"
aerial = false
unknown_leaf = true

[render.lighting]
lamp = \"yes\"
atrous_iterations = 2
";
    let loaded = load_str(text);
    assert_eq!(loaded.profile, Some(Profile::Floor));
    // Valid entries still loaded.
    assert_eq!(
        loaded.edits.get("aerial").map(String::as_str),
        Some("false")
    );
    assert_eq!(
        loaded
            .edits
            .get("lighting.atrous_iterations")
            .map(String::as_str),
        Some("2")
    );
    // Invalid entries did not overwrite profile values.
    assert!(!loaded.edits.contains_key("bloom_levels"));
    assert!(!loaded.edits.contains_key("bloom_threshold"));
    assert!(!loaded.edits.contains_key("lighting.lamp"));

    // Every invalid line produced a line-numbered warning.
    let by_key = |k: &str| {
        loaded
            .warnings
            .iter()
            .find(|w| w.key == k)
            .unwrap_or_else(|| panic!("missing warning for {k}: {:?}", loaded.warnings))
    };
    assert_eq!(by_key("bogus_top").line, 2);
    assert_eq!(by_key("render.bloom_levels").line, 5);
    assert_eq!(by_key("render.bloom_threshold").line, 6);
    assert_eq!(by_key("render.unknown_leaf").line, 8);
    assert_eq!(by_key("render.lighting.lamp").line, 11);

    let stderr_lines = config_warnings_stderr("settings.toml", &loaded.warnings);
    assert_eq!(stderr_lines.len(), 5);
    for l in &stderr_lines {
        assert!(l.contains("line "), "{l}");
    }
    let hud_notice =
        format_config_warnings("settings.toml", &loaded.warnings).expect("hud warning notice");
    assert!(
        hud_notice.contains("5 warnings") && hud_notice.contains("line "),
        "{hud_notice}"
    );

    // Resolving keeps profile defaults for all invalid keys.
    let mut layers = Layers::default();
    layers.set_profile(Layer::File, loaded.profile);
    layers.edits[Layer::File as usize] = loaded.edits;
    let (resolved, _) = layers.resolve();
    let floor = RenderSettings::profile(Profile::Floor);
    assert_eq!(resolved.bloom_levels, floor.bloom_levels);
    assert_eq!(resolved.bloom_threshold, floor.bloom_threshold);
    assert_eq!(resolved.lighting.lamp, floor.lighting.lamp);
    assert!(!resolved.aerial);
    assert_eq!(resolved.lighting.atrous_iterations, 2);

    // Syntax errors also report line numbers without panicking.
    let bad = load_str("profile = \"floor\"\n[render\nbloom_levels = 3\n");
    assert_eq!(bad.warnings.len(), 1);
    assert_eq!(bad.warnings[0].key, "<syntax>");
    assert_eq!(bad.warnings[0].line, 2);
}

/// Phase 2: atomic `.tmp`-rename `save_atomic` writes only profile + file/window deltas
/// (omitting CLI flags), leaves zero `.tmp` residue, and round-trips every `Profile::ALL`.
#[test]
fn atomic_save_writes_only_profile_file_window_deltas_and_round_trips_all_profiles() {
    use flythrough::settings_file::{load_file, reset_file, save_atomic, tmp_path_for};

    let dir = std::env::temp_dir().join(format!("svet-p0073-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("nested").join("settings.toml");

    // Layer has File edit (`light_cap = 8`), Flag profile + edit (`--profile rich`, `--aerial off`),
    // and Window edit (`bloom_levels = 5`). Save must persist Floor + light_cap + bloom_levels
    // and omit `--profile rich` and `--aerial off`.
    let mut layers = Layers::default();
    layers.set_profile(Layer::File, Some(Profile::Floor));
    layers.set_edit(Layer::File, "light_cap", "8").unwrap();
    layers.set_profile(Layer::Flag, Some(Profile::Rich));
    layers.set_edit(Layer::Flag, "aerial", "false").unwrap();
    layers.set_edit(Layer::Window, "bloom_levels", "5").unwrap();

    let count = save_atomic(&path, &layers).expect("atomic save succeeds");
    assert_eq!(count, 2, "only light_cap and bloom_levels deltas saved");
    assert!(path.is_file());
    assert!(!tmp_path_for(&path).exists(), "no .tmp residue left behind");

    let saved_text = std::fs::read_to_string(&path).unwrap();
    assert!(saved_text.contains("profile = \"floor\""), "{saved_text}");
    assert!(saved_text.contains("light_cap = 8"), "{saved_text}");
    assert!(saved_text.contains("bloom_levels = 5"), "{saved_text}");
    assert!(
        !saved_text.contains("aerial"),
        "CLI flag must be omitted: {saved_text}"
    );

    let reloaded = load_file(&path);
    assert!(reloaded.warnings.is_empty(), "{:?}", reloaded.warnings);
    assert_eq!(reloaded.profile, Some(Profile::Floor));
    assert_eq!(reloaded.edits.len(), 2);

    // Every Profile::ALL preset round-trips cleanly through save_atomic -> load_file.
    for p in Profile::ALL {
        let mut l = Layers::default();
        l.set_profile(Layer::Window, Some(p));
        let n = save_atomic(&path, &l).expect("save profile");
        assert_eq!(n, 0, "clean profile writes zero deltas");
        let back = load_file(&path);
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        assert_eq!(back.profile, Some(p));
        assert!(back.edits.is_empty());
        let mut check = Layers::default();
        check.set_profile(Layer::File, back.profile);
        let (resolved, _) = check.resolve();
        assert_eq!(resolved, RenderSettings::profile(p));
    }

    assert!(reset_file(&path).expect("reset removes file"));
    assert!(!path.exists());
    assert!(!reset_file(&path).expect("second reset is a no-op"));

    let _ = std::fs::remove_dir_all(&dir);
}
