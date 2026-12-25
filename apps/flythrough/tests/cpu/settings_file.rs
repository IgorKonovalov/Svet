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
