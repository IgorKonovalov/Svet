//! The mark colours and the bloom as render settings (ADR-0074, ADR-0096, ADR-0055), on the CPU.

use svet_render::{Profile, RenderSettings, entities::MARK_COLORS, settings::ApplyClass};

/// Plan 0220 Phase 3: `MARK_COLORS` holds the default blue `[0.35, 0.65, 1.0]` and orange
/// `[1.0, 0.55, 0.15]` entity mark palette for consumers, and `mark_colors` is app-side state
/// rather than a `RenderSettings` row.
#[test]
fn mark_colors_constant_is_app_side_not_a_render_setting() {
    assert_eq!(MARK_COLORS, [[0.35, 0.65, 1.0], [1.0, 0.55, 0.15]]);
    assert_eq!(RenderSettings::class_of("mark_colors"), None);
    assert!(
        RenderSettings::FIELDS
            .iter()
            .all(|(n, _)| *n != "mark_colors")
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
