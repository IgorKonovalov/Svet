//! The render settings' tests: the fields, the profiles and the apply classes.

use super::*;

/// Every leaf of the pretty `Debug` text with no stops.
fn all_leaves(s: &RenderSettings) -> Vec<String> {
    debug_leaves(&format!("{s:#?}"), &[])
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

/// The field names `FIELDS` lists are the leaves of `RenderSettings`'s `Debug` output,
/// each once: every leaf is a field or lies under exactly one (a struct-like enum
/// variant's fields, such as the bake budget's `ms`, or the residency's radii), and every
/// field holds a leaf. Read on the default settings and on settings whose enums take their
/// other variants.
#[test]
fn the_fields_are_the_leaves_of_the_debug_output_each_once() {
    let names: Vec<&str> = RenderSettings::FIELDS.iter().map(|&(n, _)| n).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "a field is listed twice");
    let mut other = RenderSettings::default();
    other.bake.budget = Budget::PerSecond {
        ms_per_s: 2.0,
        cap: 1.0,
    };
    other.metering = Metering::Average;
    other.lighting.exposure = crate::exposure::Exposure::Auto(Default::default());
    other.output_hint = Some([1280, 720]);
    other.build.sync_budget_time = Some(std::time::Duration::from_millis(3));
    for s in [RenderSettings::default(), other] {
        let leaves = all_leaves(&s);
        for leaf in &leaves {
            let under: Vec<&&str> = names
                .iter()
                .filter(|n| leaf == *n || leaf.starts_with(&format!("{n}.")))
                .collect();
            assert_eq!(under.len(), 1, "leaf {leaf} lies under {under:?}");
        }
        for n in &names {
            assert!(
                leaves
                    .iter()
                    .any(|l| l == n || l.starts_with(&format!("{n}."))),
                "field {n} holds no leaf of {leaves:?}"
            );
        }
        assert_eq!(s.table().len(), names.len());
        assert!(s.table().iter().all(|(_, _, v)| !v.is_empty()));
    }
}

/// The default settings are the floor's, and the other profiles differ from it in the
/// rows of `RenderSettings::profile`'s table alone.
#[test]
fn the_default_is_the_floor_and_the_profiles_differ_in_their_rows() {
    let floor = RenderSettings::profile(Profile::Floor);
    assert_eq!(RenderSettings::default(), floor);
    assert_eq!(
        floor.changed_fields(&RenderSettings::profile(Profile::Portable)),
        [
            "lighting.lamp_bounce",
            "look.translucent_layers",
            "lod.r_full",
            "light_cap",
            "bake.budget",
            "bake.tiers",
            "bake.drain",
            "build.mirror_budget_bytes",
            "build.residency",
            "output_hint",
            "bloom_levels",
        ]
    );
    assert_eq!(
        floor.changed_fields(&RenderSettings::profile(Profile::Performance)),
        ["scale", "output_hint"]
    );
    assert_eq!(
        floor.changed_fields(&RenderSettings::profile(Profile::High)),
        ["scale"]
    );
    for p in Profile::ALL {
        assert_eq!(Profile::from_name(p.name()), Some(p));
    }
}

/// Each profile's values equal the owner's picks field by field, and it differs from the
/// floor in no field outside them.
#[test]
fn the_profiles_hold_the_owners_picks() {
    assert_eq!(
        Profile::ALL,
        [
            Profile::Floor,
            Profile::Portable,
            Profile::Performance,
            Profile::High,
            Profile::Rich
        ]
    );
    let floor = RenderSettings::profile(Profile::Floor);
    for (i, p) in Profile::ALL.into_iter().enumerate() {
        let s = RenderSettings::profile(p);
        let table = s.table();
        for (field, values) in RenderSettings::PROFILE_PICKS {
            let (_, _, v) = table
                .iter()
                .find(|(n, _, _)| n == field)
                .unwrap_or_else(|| panic!("no row {field}"));
            assert_eq!(v, values[i], "{} {field}", p.name());
        }
        for f in floor.changed_fields(&s) {
            assert!(
                RenderSettings::PROFILE_PICKS.iter().any(|(n, _)| *n == f),
                "{} differs from the floor in {f}, not a pick",
                p.name()
            );
        }
    }
}

/// The rich profile (ADR-0090) differs from the floor in the fields `RICH_FIELDS` lists and no
/// other, and each listed field is a `PROFILE_PICKS` row whose Rich value differs from its Floor
/// value; with the list empty, the two profiles' settings are equal.
#[test]
fn the_rich_profile_differs_from_floor_only_in_its_listed_fields() {
    use std::collections::BTreeSet;
    let floor = RenderSettings::profile(Profile::Floor);
    let rich = RenderSettings::profile(Profile::Rich);
    let rich_column = Profile::ALL
        .iter()
        .position(|&p| p == Profile::Rich)
        .expect("Rich is in Profile::ALL");
    let changed: BTreeSet<&str> = floor.changed_fields(&rich).into_iter().collect();
    let listed: BTreeSet<&str> = RenderSettings::RICH_FIELDS.iter().copied().collect();
    assert_eq!(changed, listed);
    assert_eq!(
        listed.len(),
        RenderSettings::RICH_FIELDS.len(),
        "a field listed twice"
    );
    for f in RenderSettings::RICH_FIELDS {
        let (_, values) = RenderSettings::PROFILE_PICKS
            .iter()
            .find(|(n, _)| n == f)
            .unwrap_or_else(|| panic!("{f} is listed in RICH_FIELDS but is no PROFILE_PICKS row"));
        assert_ne!(
            values[rich_column], values[0],
            "{f}: Rich's pick is Floor's"
        );
    }
    for (f, values) in RenderSettings::PROFILE_PICKS {
        if values[rich_column] != values[0] {
            assert!(
                listed.contains(f),
                "{f} differs at Rich but is not in RICH_FIELDS"
            );
        }
    }
    if RenderSettings::RICH_FIELDS.is_empty() {
        assert_eq!(rich, floor);
    }
    // The AO ramp is the rich form of the voxels' colour: on under Rich alone. The grain is
    // off in every profile (the owner's pick, Plan 0112 Phase 6).
    for p in Profile::ALL {
        let c = RenderSettings::profile(p).color;
        assert!(!c.grain, "{} grain", p.name());
        assert_eq!(c.ao_ramp, p == Profile::Rich, "{} ramp", p.name());
    }
}

/// The owner's colour picks (Plan 0112 Phase 5): every profile draws the speckle and the
/// drift over 48 m cells with one octave; Rich adds the AO ramp. The grain is off everywhere,
/// its band at 4 cells a voxel over 8 to 16 output pixels a voxel.
#[test]
fn every_profile_holds_the_color_picks() {
    for p in Profile::ALL {
        let c = RenderSettings::profile(p).color;
        let rich = p == Profile::Rich;
        assert_eq!(
            c,
            crate::settings::ColorLayers {
                speckle: true,
                drift: true,
                drift_cell_m: 48.0,
                drift_octave: false,
                ao_ramp: rich,
                grain: false,
                grain_px: [8.0, 16.0],
                grain_cells: 4,
            },
            "{}",
            p.name()
        );
        assert_eq!(c.grain_band(), [8.0, 16.0], "{}", p.name());
        let voxel = svet_world::World::DEFAULT_VOXEL_SIZE;
        assert_eq!(c.drift_cell_voxels(voxel), 480.0, "{}", p.name());
    }
}

/// Plan 0098 Phase 4 (ADR-0082, window W2's picks): the library's lighting by default takes the
/// five picks, no light history, the key light's far from the column map's horizon stepped in
/// at the band's half and the disc penumbra, with the arms not picked off (the landing's two
/// fades, the far's wide light) and the far's light history off; and every named profile holds the
/// five, the far normal's band 4..8 among them. Plan 0105 Phase 7a (the owner's window): a dig
/// holds a value until its re-bake lands, by the `depth` estimate, on the default and on every
/// profile (none overrides the field, ADR-0055). Plan 0033 brief 11e-2 (the owner's pick): every
/// profile, each lighting at half resolution, keeps the light history at the far
/// (`light_history_far`), which the library's default leaves off.
#[test]
fn every_profile_holds_the_calm_picks() {
    use crate::frame::{DigEstimate, DigHold, KeyFar, KeyFarMix, Penumbra};
    let picks = |l: &Lighting| (l.light_history, l.key_far, l.key_far_mix, l.penumbra);
    let calm = (false, KeyFar::Column, KeyFarMix::Step, Penumbra::Disc);
    let dig = |l: &Lighting| (l.dig_hold, l.dig_estimate);
    let held = (DigHold::On, DigEstimate::Depth);
    let l = Lighting::default();
    assert_eq!(picks(&l), calm);
    assert_eq!(dig(&l), held);
    assert_eq!(
        (l.landing_fade, l.source_fade, l.light_history_far),
        (false, false, false)
    );
    assert_eq!(DEFAULT_FAR_NORMAL, [4.0, 8.0]);
    for p in Profile::ALL {
        let s = RenderSettings::profile(p);
        assert_eq!(picks(&s.lighting), calm, "{}", p.name());
        assert_eq!(dig(&s.lighting), held, "{}", p.name());
        assert_eq!(s.look.far_normal, DEFAULT_FAR_NORMAL, "{}", p.name());
        assert_eq!(
            s.lighting_resolution,
            crate::settings::LightingResolution::Half,
            "{}",
            p.name()
        );
        assert!(s.lighting.light_history_far, "{}", p.name());
    }
}

/// Plan 0033 brief 7b's two temporary arms: every profile holds the footprint switch off and
/// the far sun step at the key's, and both are live rows that step through their names.
#[test]
fn every_profile_holds_the_far_arms_off() {
    use crate::frame::{FarFootprint, FarSunStep};
    for p in Profile::ALL {
        let s = RenderSettings::profile(p);
        assert_eq!(
            (s.look.far_footprint, s.look.far_sun_step),
            (FarFootprint::Off, FarSunStep::Key),
            "{}",
            p.name()
        );
    }
    for name in ["look.far_footprint", "look.far_sun_step"] {
        assert_eq!(RenderSettings::class_of(name), Some(ApplyClass::Live));
    }
    let names = |a: &[&'static str]| a.to_vec();
    assert_eq!(
        names(&FarFootprint::ALL.map(FarFootprint::name)),
        ["off", "1", "2"]
    );
    assert_eq!(
        names(&FarSunStep::ALL.map(FarSunStep::name)),
        ["key", "disc"]
    );
    assert_eq!(
        FarFootprint::ALL.map(FarFootprint::px),
        [None, Some(1), Some(2)]
    );
}

/// Each field's test value changes that field alone.
#[test]
fn each_test_value_changes_its_field_alone() {
    let base = RenderSettings::default();
    for &(name, _) in RenderSettings::FIELDS {
        let s = base.with_test_value(name).expect("a test value");
        assert_eq!(base.changed_fields(&s), [name]);
    }
    assert!(base.with_test_value("no.such").is_none());
}

/// The `set_` names declared with each of `heads` (`"pub fn set_"`) in the crate's source
/// files, read at test time.
fn setters_in_source(heads: &[&str]) -> Vec<String> {
    fn walk(dir: &std::path::Path, heads: &[&str], out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).expect("a source dir") {
            let p = e.expect("an entry").path();
            if p.is_dir() {
                walk(&p, heads, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).expect("a source file");
                for (i, _) in heads.iter().flat_map(|h| text.match_indices(h)) {
                    let after = &text[i..];
                    let start = after.find("fn ").expect("a fn") + "fn ".len();
                    let name: String = after[start..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    // The search's own literal ends at `set_`.
                    if name.len() > "set_".len() {
                        out.push(name);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        heads,
        &mut out,
    );
    out.sort_unstable();
    out.dedup();
    out
}

/// Every `pub fn set_` of the crate is the setter of a field or listed as not a setting;
/// every listed setter exists (public, or crate-private behind `apply_settings`), and each
/// field it names is a row of `FIELDS`.
#[test]
fn every_setter_is_a_setting_or_an_input() {
    let found = setters_in_source(&["pub fn set_"]);
    let declared = setters_in_source(&["pub fn set_", "pub(crate) fn set_"]);
    assert!(
        found.len() > 30,
        "only {} setters found: {found:?}",
        found.len()
    );
    let listed: Vec<&str> = RenderSettings::SETTERS
        .iter()
        .map(|&(n, _)| n)
        .chain(RenderSettings::NOT_SETTINGS.iter().map(|&(n, _)| n))
        .collect();
    for setter in &found {
        assert!(
            listed.contains(&setter.as_str()),
            "pub fn {setter} is neither a setting's setter (RenderSettings::SETTERS) nor \
             listed in RenderSettings::NOT_SETTINGS"
        );
    }
    for n in &listed {
        assert!(
            declared.iter().any(|f| f == n),
            "{n} is listed but not in the source"
        );
    }
    for &(setter, fields) in RenderSettings::SETTERS {
        for f in fields {
            assert!(
                RenderSettings::FIELDS
                    .iter()
                    .any(|(n, _)| n == f || (f.ends_with('.') && n.starts_with(f))),
                "{setter} names {f}, no field"
            );
        }
    }
}

/// A changed leaf is named by its field, an enum's variant change too; equal settings
/// change nothing.
#[test]
fn a_changed_value_names_its_field() {
    let a = RenderSettings::default();
    assert!(a.changed_fields(&a.clone()).is_empty());
    let mut b = a.clone();
    b.look.translucent_layers = 2;
    b.bake.budget = Budget::PerSecond {
        ms_per_s: 2.0,
        cap: 1.0,
    };
    b.build.residency.r_full = 12;
    assert_eq!(
        a.changed_fields(&b),
        ["look.translucent_layers", "bake.budget", "build.residency"]
    );
    let row = |s: &RenderSettings, n: &str| {
        s.table()
            .into_iter()
            .find(|(f, _, _)| *f == n)
            .expect("a row")
            .2
    };
    assert_eq!(row(&b, "look.translucent_layers"), "2");
    assert_eq!(
        row(&b, "bake.budget"),
        "PerSecond { ms_per_s: 2.0, cap: 1.0 }"
    );
    assert_eq!(row(&a, "output_hint"), "Some([1920, 1080])");
}

/// Plan 0100 Phase 6: `lighting.key_cover` is a row of its own, applied live, and every profile
/// holds `off`, the image before the setting (Plan 0100 Phase 9 kept it); its test value is
/// `ray`.
#[test]
fn the_key_cover_row_is_live_and_every_profile_is_off() {
    assert_eq!(
        RenderSettings::FIELDS
            .iter()
            .filter(|&&(n, _)| n == "lighting.key_cover")
            .map(|&(_, c)| c)
            .collect::<Vec<_>>(),
        [ApplyClass::Live]
    );
    for p in Profile::ALL {
        let s = RenderSettings::profile(p);
        assert_eq!(
            s.lighting.key_cover,
            crate::frame::KeyCover::Off,
            "{}",
            p.name()
        );
        let t = s
            .with_test_value("lighting.key_cover")
            .expect("a test value");
        assert_eq!(t.lighting.key_cover, crate::frame::KeyCover::Ray);
    }
}

#[test]
fn the_build_settings_give_the_mirror_config_they_were_read_from() {
    // `BuildSettings::default` reads `GpuWorldConfig::default`, and the `From` writes the same
    // fields back: the round trip is the default config, window and shard cap included.
    let build = BuildSettings::default();
    assert_eq!(GpuWorldConfig::from(&build), GpuWorldConfig::default());
    let edited = BuildSettings {
        mirror_budget_bytes: 1 << 30,
        record_chunks: Some(512),
        light_samples: 4096,
        light_chunk_cap: 64,
        light_radius: 3,
        light_sync_samples: 256,
        sync_budget_bytes: 1 << 20,
        sync_budget_time: Some(std::time::Duration::from_millis(2)),
        ..build
    };
    let window = crate::MirrorWindow::Follow { side: 9 };
    let cfg = GpuWorldConfig {
        window,
        ..GpuWorldConfig::from(&edited)
    };
    assert_eq!(
        cfg,
        GpuWorldConfig {
            window,
            sync_budget_bytes: 1 << 20,
            sync_budget_time: Some(std::time::Duration::from_millis(2)),
            max_shard_units: None,
            budget_bytes: 1 << 30,
            record_chunks: Some(512),
            light_samples: 4096,
            light_chunk_cap: 64,
            light_radius: 3,
            light_sync_samples: 256,
            pull_max: GpuWorldConfig::DEFAULT_PULL_MAX,
            clip_window: 0,
            clip_records: 0,
            clip_quads: 0,
        }
    );
}
