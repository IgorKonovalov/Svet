//! The profiles' picks, as data the profiles' tests read (ADR-0055, ADR-0090).

use super::RenderSettings;

impl RenderSettings {
    /// The owner's picks (Plan 0069 Phase 5), one row per field a profile sets, each value
    /// as [`RenderSettings::table`] prints it, in [`super::Profile::ALL`]'s order. Every field not
    /// listed is the floor's in every profile. The profiles' tests and the fly-through's
    /// `--settings` test read it.
    #[cfg(any(test, feature = "test-support"))]
    pub const PROFILE_PICKS: &'static [(
        &'static str,
        [&'static str; super::Profile::ALL.len()],
    )] = &[
        ("scale", ["Two", "Two", "Two", "One", "Two"]),
        ("upscaler", ["Fsr2", "Fsr2", "Fsr2", "Fsr2", "Fsr2"]),
        ("look.translucent_layers", ["4", "2", "4", "4", "4"]),
        ("light_cap", ["16", "4", "16", "16", "16"]),
        (
            "lighting.lamp_bounce",
            ["true", "false", "true", "true", "true"],
        ),
        ("lod.r_full", ["16", "12", "16", "16", "16"]),
        ("build.far_draw", ["true", "true", "true", "true", "true"]),
        (
            "build.residency",
            [
                "Residency { r_full: 16, r_lod: 24, hysteresis: 1, clip: None }",
                "Residency { r_full: 12, r_lod: 18, hysteresis: 1, clip: None }",
                "Residency { r_full: 16, r_lod: 24, hysteresis: 1, clip: None }",
                "Residency { r_full: 16, r_lod: 24, hysteresis: 1, clip: None }",
                "Residency { r_full: 16, r_lod: 24, hysteresis: 1, clip: None }",
            ],
        ),
        (
            "build.mirror_budget_bytes",
            [
                "3221225472",
                "1358954496",
                "3221225472",
                "3221225472",
                "3221225472",
            ],
        ),
        (
            "bake.slice",
            [
                "Slice { waiting_ms: 1.5, landed_ms: 1.0, dig_extra_ms: 3.0 }",
                "Slice { waiting_ms: 6.0, landed_ms: 1.0, dig_extra_ms: 3.0 }",
                "Slice { waiting_ms: 1.5, landed_ms: 1.0, dig_extra_ms: 3.0 }",
                "Slice { waiting_ms: 1.5, landed_ms: 1.0, dig_extra_ms: 3.0 }",
                "Slice { waiting_ms: 1.5, landed_ms: 1.0, dig_extra_ms: 3.0 }",
            ],
        ),
        (
            "bake.tiers",
            [
                "[4096, 1024, 256]",
                "[1024, 256, 256]",
                "[4096, 1024, 256]",
                "[4096, 1024, 256]",
                "[4096, 1024, 256]",
            ],
        ),
        (
            "output_hint",
            [
                "Some([1920, 1080])",
                "Some([1280, 720])",
                "None",
                "Some([1920, 1080])",
                "Some([1920, 1080])",
            ],
        ),
        (
            "color.ao_ramp",
            ["false", "false", "false", "false", "true"],
        ),
        ("bloom_levels", ["3", "0", "3", "3", "5"]),
        (
            "water_reflection",
            [
                "CoarseTrace",
                "Sky",
                "CoarseTrace",
                "CoarseTrace",
                "FullTrace",
            ],
        ),
        ("volumetrics", ["Medium", "Low", "Medium", "Medium", "High"]),
        ("clouds", ["Medium", "Low", "Medium", "Medium", "High"]),
        ("weather", ["Medium", "Low", "Medium", "Medium", "High"]),
        ("grass", ["On", "Off", "On", "On", "On"]),
        (
            "foliage_detail",
            ["Fringes", "Off", "Fringes", "Fringes", "RichDapple"],
        ),
    ];

    /// The fields whose [`super::Profile::Rich`] value differs from [`super::Profile::Floor`]'s: the rows of
    /// `RenderSettings::PROFILE_PICKS` (test support) whose fifth column differs from its first (ADR-0090,
    /// the rich forms). Every other field is the floor's.
    pub const RICH_FIELDS: &'static [&'static str] = &[
        "color.ao_ramp",
        "bloom_levels",
        "water_reflection",
        "volumetrics",
        "clouds",
        "weather",
        "foliage_detail",
    ];
}
