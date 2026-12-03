//! The mark colours and the bloom as render settings (ADR-0074, ADR-0096, ADR-0055), on the CPU.

use svet_render::{Profile, RenderSettings, entities::MARK_COLOURS, settings::ApplyClass};

/// Plan 0077 Phase 6 done-when 4: the first and the second mark colours are one `Live` field
/// of the settings, the blue `[0.35, 0.65, 1.0]` and the orange `[1.0, 0.55, 0.15]`, the same
/// in every profile, and the settings' table prints them.
#[test]
fn the_mark_colours_are_settings() {
    assert_eq!(MARK_COLOURS, [[0.35, 0.65, 1.0], [1.0, 0.55, 0.15]]);
    assert_eq!(
        RenderSettings::class_of("mark_colours"),
        Some(ApplyClass::Live)
    );
    for p in Profile::ALL {
        let s = RenderSettings::profile(p);
        assert_eq!(s.mark_colours, MARK_COLOURS, "{p:?}");
        let row = s
            .table()
            .into_iter()
            .find(|(n, _, _)| *n == "mark_colours")
            .expect("a row");
        assert_eq!(row.2, "[[0.35, 0.65, 1.0], [1.0, 0.55, 0.15]]", "{p:?}");
    }
    assert!(
        RenderSettings::PROFILE_PICKS
            .iter()
            .all(|(n, _)| *n != "mark_colours"),
        "no profile picks its own"
    );
}

/// Plan 0119 Phase 1 done-when 6: the bloom's four fields are `Live` settings with a setter
/// each; the level count is the profiles' pick (3 at Floor, Performance and High, 0 at
/// Portable, 5 at Rich, the one field of the bloom in `RICH_FIELDS`), and the threshold 1.0,
/// the knee 0.5 and the strength 0.04 hold in every profile.
#[test]
fn the_bloom_fields_are_settings() {
    for f in [
        "bloom_levels",
        "bloom_threshold",
        "bloom_knee",
        "bloom_strength",
    ] {
        assert_eq!(RenderSettings::class_of(f), Some(ApplyClass::Live), "{f}");
        assert!(
            RenderSettings::SETTERS
                .iter()
                .any(|(s, fields)| *s == format!("set_{f}") && *fields == [f]),
            "{f} has its own setter"
        );
    }
    let levels = |p: Profile| RenderSettings::profile(p).bloom_levels;
    assert_eq!(
        Profile::ALL.map(levels),
        [3, 0, 3, 3, 5],
        "Floor, Portable, Performance, High, Rich"
    );
    assert!(RenderSettings::RICH_FIELDS.contains(&"bloom_levels"));
    for p in Profile::ALL {
        let s = RenderSettings::profile(p);
        assert_eq!(
            (s.bloom_threshold, s.bloom_knee, s.bloom_strength),
            (1.0, 0.5, 0.08),
            "{p:?}"
        );
    }
}
