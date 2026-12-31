use std::collections::BTreeMap;
use std::path::Path;

use super::*;

/// Every `.wgsl` file under `src/shaders/`, by its path from there, and its text.
fn shader_files() -> BTreeMap<String, String> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
        for e in std::fs::read_dir(dir).expect("shaders dir reads") {
            let p = e.expect("dir entry").path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "wgsl") {
                let rel = p.strip_prefix(root).expect("under root");
                let text = std::fs::read_to_string(&p).expect("shader reads");
                out.insert(rel.to_string_lossy().replace('\\', "/"), text);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders");
    let mut out = BTreeMap::new();
    walk(&root, &root, &mut out);
    out
}

/// The functions defined in `text` that are not entry points (no stage attribute on the
/// line before or on their own line).
fn helper_fns(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(rest) = l.strip_prefix("fn ") else {
            continue;
        };
        let stage =
            |s: &str| s.contains("@compute") || s.contains("@vertex") || s.contains("@fragment");
        if i > 0 && stage(lines[i - 1]) {
            continue;
        }
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        out.push(name);
    }
    out
}

fn count(source: &str, needle: &str) -> usize {
    source.lines().filter(|l| l.starts_with(needle)).count()
}

/// Every composed source parses and validates under naga for both `alias hf = f32;`
/// (`Capabilities::default()`) and `enable f16; alias hf = f16;` (`SHADER_FLOAT16`, ADR-0088).
#[test]
fn every_composed_source_validates() {
    let mut failed = Vec::new();
    for (shader_f16, caps) in [
        (false, wgpu::naga::valid::Capabilities::default()),
        (true, wgpu::naga::valid::Capabilities::SHADER_FLOAT16),
    ] {
        let tag = if shader_f16 { "f16" } else { "f32" };
        for ShaderSource { label, source, .. } in shader_sources_for(shader_f16) {
            let module = match wgpu::naga::front::wgsl::parse_str(&source) {
                Ok(m) => m,
                Err(e) => {
                    failed.push(format!("{label} [{tag}]: {}", e.emit_to_string(&source)));
                    continue;
                }
            };
            if let Err(e) =
                wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), caps)
                    .validate(&module)
            {
                failed.push(format!("{label} [{tag}]: {e:?}"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// [`SHADER_MODULES`] lists every file under `src/shaders/` but the four standalone sources
/// that join no module, each text as the file holds it, and every module a composed source
/// joins by its text.
#[test]
fn the_module_table_lists_every_composed_file() {
    let files = shader_files();
    let listed: BTreeMap<String, String> = SHADER_MODULES
        .iter()
        .map(|(n, t)| ((*n).to_string(), (*t).to_string()))
        .collect();
    let mut expected = files.clone();
    for alone in ["hud.wgsl", "present.wgsl", "loading.wgsl", "bloom.wgsl"] {
        assert!(expected.remove(alone).is_some(), "{alone} is a file");
    }
    assert_eq!(listed, expected);
    for spec in &PASSES {
        for m in spec.modules {
            assert!(
                module_name(m).is_some(),
                "{} joins an unlisted module",
                spec.label
            );
        }
    }
    assert!(HIT_MODULES.iter().all(|m| module_name(m).is_some()));
    assert!(
        COMPOSITE_HDR_MODULES
            .iter()
            .all(|m| module_name(m).is_some())
    );
    for (label, modules, _) in &SKY_PASSES {
        assert!(
            modules.iter().all(|m| module_name(m).is_some()),
            "{label} joins an unlisted module"
        );
    }
    for spec in &crate::fsr2::FSR2_PIPES {
        assert!(
            spec.modules.iter().all(|m| module_name(m).is_some()),
            "{} joins an unlisted module",
            spec.label
        );
    }
    assert!(
        super::far_sun::FAR_SUN_MODULES
            .iter()
            .all(|m| module_name(m).is_some())
    );
}

/// An override replaces its module by name, [`Composed::locate`] maps a line of the
/// composed source back to the module's own line, and with no override the source is
/// [`compose`]'s.
#[test]
fn an_override_composes_in_place_and_its_lines_locate() {
    let spec = &PASSES[super::super::pass_specs::P_COMPOSITE];
    assert_eq!(
        compose_over(spec.modules, &NO_OVERRIDES).source,
        spec.source()
    );
    let text = "fn a() {}\nfn b() {}\n".to_string();
    let o = ModuleOverrides::from([("composite.wgsl".to_string(), text.clone())]);
    let c = compose_over(spec.modules, &o);
    assert!(c.source.ends_with(&text));
    assert!(!c.source.contains(COMPOSITE_WGSL));
    let line = c.source.lines().count();
    assert_eq!(c.locate(line), Some(("composite.wgsl", 2)));
    assert_eq!(c.locate(1), None, "the prelude");
    let m = locate_message(&c, "composite", "error\n   ┌─ wgsl:7:3\n");
    assert_eq!(
        m, "composite: error\n\nerror\n   ┌─ wgsl:7:3",
        "a span in the prelude"
    );
    let m = locate_message(&c, "composite", &format!("error\n   ┌─ wgsl:{line}:3\n"));
    assert_eq!(
        m,
        "composite.wgsl:2: error\nin pass composite\n\nerror\n   ┌─ composite.wgsl:2:3"
    );
}

/// [`Composed::locate`] maps lines of `walk.wgsl` past `WALK_ARMS` to their exact 1-based
/// line numbers with zero arm-offset drift (Plan 0152 Phase 4).
#[test]
fn walk_lines_past_arms_locate_without_drift() {
    let spec = &PASSES[super::super::pass_specs::P_LIGHT];
    let c = compose_over(spec.modules, &NO_OVERRIDES);
    let needle = "march_end = o + d * t;";
    let own = WALK_WGSL
        .lines()
        .position(|l| l.contains(needle))
        .expect("needle in walk.wgsl")
        + 1;
    let composed_line = c
        .source
        .lines()
        .position(|l| l.contains(needle))
        .expect("needle in composed light source")
        + 1;
    assert_eq!(c.locate(composed_line), Some(("walk.wgsl", own)));
    let last_own = WALK_WGSL.lines().count();
    let walk_start = composed_line - (own - 1);
    assert_eq!(
        c.locate(walk_start + last_own - 1),
        Some(("walk.wgsl", last_own))
    );
}

#[test]
fn the_present_source_holds_no_walk() {
    assert_eq!(
        count(crate::present::PRESENT_WGSL, "fn descend("),
        0,
        "present holds the walk"
    );
}

#[test]
fn the_emissive_estimator_is_defined_once() {
    let files = shader_files();
    for needle in ["fn draw_candidates(", "struct Reservoir {"] {
        let homes: Vec<&String> = files
            .iter()
            .filter(|(_, t)| count(t, needle) > 0)
            .map(|(p, _)| p)
            .collect();
        assert_eq!(
            homes,
            ["emissive.wgsl"],
            "`{needle}` is defined only in emissive.wgsl"
        );
    }
    let light = PASSES
        .iter()
        .find(|p| p.label == "light")
        .expect("a light pass")
        .source();
    for (label, source) in [("light", light), ("bake", crate::bake::bake_source())] {
        for needle in ["fn draw_candidates(", "struct Reservoir {"] {
            assert_eq!(count(&source, needle), 1, "{label} holds `{needle}` once");
        }
    }
}

#[test]
fn no_wgsl_function_is_defined_in_two_shader_files() {
    let mut homes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, text) in shader_files() {
        for name in helper_fns(&text) {
            homes.entry(name).or_default().push(path.clone());
        }
    }
    let twice: Vec<(String, Vec<String>)> =
        homes.into_iter().filter(|(_, h)| h.len() > 1).collect();
    let expected = vec![
        (
            "light_table_at".to_string(),
            vec![
                "bake.wgsl".to_string(),
                "light_table_frame.wgsl".to_string(),
            ],
        ),
        (
            "lod_origin_chunk".to_string(),
            vec![
                "bake.wgsl".to_string(),
                "lod_origin_camera.wgsl".to_string(),
            ],
        ),
    ];
    assert_eq!(
        twice, expected,
        "only the mutually-exclusive bake/frame adapter hooks may share a function name"
    );
}

#[test]
fn no_constant_rust_defines_is_a_wgsl_literal() {
    for (path, text) in shader_files() {
        for (name, _) in PRELUDE {
            let decl = format!("const {name}:");
            assert!(
                !text.lines().any(|l| l.trim_start().starts_with(&decl)),
                "{path} writes {name} as a literal; the prelude defines it"
            );
        }
    }
    let names: std::collections::BTreeSet<_> = PRELUDE.iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), PRELUDE.len(), "each prelude name once");
}

/// The walk's `floor_div` (`mirror.wgsl`) is an arithmetic shift by log2 of the divisor and
/// `exit_cell`'s cell corner (`walk.wgsl`) a mask; for `v` in -4096..=4096 at every cell
/// edge the walk uses (1 to 128) both equal `div_euclid` and the float floor division they
/// replace (`floor(f32(v) / f32(size))`, times `size` for the corner).
#[test]
fn the_shift_and_mask_forms_equal_the_floor_division() {
    assert!(MIRROR_WGSL.contains("return a >> vec3<u32>(countTrailingZeros(u32(b)));"));
    assert!(WALK_WGSL.contains("let cell_min = v & vec3<i32>(-size);"));
    for size in [1i32, 2, 4, 8, 16, 32, 64, 128] {
        for v in -4096i32..=4096 {
            let shift = v >> size.trailing_zeros();
            let mask = v & -size;
            let float = (v as f32 / size as f32).floor() as i32;
            assert_eq!(shift, v.div_euclid(size), "{v} / {size}");
            assert_eq!(shift, float, "{v} / {size}");
            assert_eq!(mask, float * size, "{v} at {size}");
        }
    }
}

#[test]
fn the_prelude_holds_the_rust_values() {
    let p = prelude();
    assert!(p.contains("const FULL_BIT: u32 = 2147483648u;"));
    assert!(p.contains("const HEADER_TRANSLUCENT_WORD: u32 = 8u;"));
    assert!(p.contains("const MAX_EDITS: u32 = 64u;"));
    assert!(p.contains("const PAYLOAD_WORD: u32 = 32u;"));
    assert!(p.contains("const MATERIAL_TRANSLUCENT: u32 = 2u;"));
}

/// The light pass's default pipelines leave `WALK_ARMS` false (the absorbing step folds out at
/// pipeline creation, Plan 0152 Phase 4), while the arms variants and steps view override
/// `WALK_ARMS` to true; `walk.wgsl` carries no `arms:begin`/`arms:end` markers.
#[test]
fn the_default_light_pipelines_compile_no_arm() {
    use super::super::pass_specs::{
        P_LIGHT, P_LIGHT_ARMS, P_LIGHT_BARE, P_LIGHT_BARE_ARMS, P_LIGHT_STEPS,
    };
    assert!(WALK_WGSL.contains("override WALK_ARMS: bool = false;"));
    assert!(!WALK_WGSL.contains("arms:begin") && !WALK_WGSL.contains("arms:end"));
    let absorb = "absorb_tau += 0.001";
    for p in [P_LIGHT, P_LIGHT_BARE] {
        assert!(
            !PASSES[p].constants.iter().any(|(k, _)| *k == "WALK_ARMS"),
            "{} enables WALK_ARMS",
            PASSES[p].label
        );
    }
    for p in [P_LIGHT_ARMS, P_LIGHT_BARE_ARMS, P_LIGHT_STEPS] {
        let src = PASSES[p].source();
        assert!(src.contains(absorb), "{} lacks {absorb}", PASSES[p].label);
        assert!(
            PASSES[p].constants.contains(&("WALK_ARMS", 1.0)),
            "{} lacks WALK_ARMS = 1.0",
            PASSES[p].label
        );
    }
    let bake = crate::bake::bake_source();
    assert!(bake.contains(absorb), "the bake lacks the absorbing step");
}

/// The temporal passes link neither `walk.wgsl` (`var<private> walk: Walk`) nor `entity.wgsl`
/// (Plan 0143 Phase 3), and steady-state `P_TEMPORAL` specializes `STORE_FADING = 0.0` while
/// `P_TEMPORAL_FADING` and `P_TEMPORAL_COUNTING` keep `STORE_FADING` enabled (Plan 0110 Phase 1).
#[test]
fn temporal_links_neither_walk_nor_entity() {
    use super::super::pass_specs::{P_TEMPORAL, P_TEMPORAL_COUNTING, P_TEMPORAL_FADING};
    assert!(TEMPORAL_WGSL.contains("override STORE_FADING: bool = true;"));
    assert!(
        PASSES[P_TEMPORAL]
            .constants
            .contains(&("STORE_FADING", 0.0))
    );
    for p in [P_TEMPORAL_FADING, P_TEMPORAL_COUNTING] {
        assert!(
            !PASSES[p]
                .constants
                .iter()
                .any(|(k, _)| *k == "STORE_FADING"),
            "{} must leave STORE_FADING true",
            PASSES[p].label
        );
    }
    for p in [P_TEMPORAL, P_TEMPORAL_FADING, P_TEMPORAL_COUNTING] {
        assert!(
            !PASSES[p].modules.contains(&WALK_WGSL),
            "{} links WALK_WGSL",
            PASSES[p].label
        );
        assert!(
            !PASSES[p].modules.contains(&ENTITY_WGSL),
            "{} links ENTITY_WGSL",
            PASSES[p].label
        );
        let src = PASSES[p].source();
        assert!(
            !src.contains("var<private> walk: Walk"),
            "{} compiles private Walk state",
            PASSES[p].label
        );
    }
}

/// Plan 0190 Phase 2: `composite`, `composite hdr`, and `far_sun` link no `WALK_WGSL`
/// (`var<private> walk: Walk`), and `fsr2 input` links no `ENTITY_WGSL` or `SKY*`.
#[test]
fn composite_far_sun_and_fsr2_input_drop_dead_modules() {
    use super::super::far_sun::FAR_SUN_MODULES;
    use super::super::pass_specs::P_COMPOSITE;
    use super::super::upscale::COMPOSITE_HDR_MODULES;
    assert!(!PASSES[P_COMPOSITE].modules.contains(&WALK_WGSL));
    assert!(!COMPOSITE_HDR_MODULES.contains(&WALK_WGSL));
    assert!(!FAR_SUN_MODULES.contains(&WALK_WGSL));
    let fsr_in = &crate::fsr2::FSR2_PIPES[0];
    assert_eq!(fsr_in.label, "fsr2 input");
    assert!(!fsr_in.modules.contains(&ENTITY_WGSL));
    assert!(!fsr_in.modules.contains(&SKY_ATMOSPHERE_WGSL));
    assert!(!fsr_in.modules.contains(&SKY_WGSL));
}

#[test]
fn uses_hf_alias_matches_only_precision_identifiers_outside_comments() {
    assert!(!uses_hf_alias(
        "fn shift(a: f32, hf_scale: f32, hf5: f32) -> f32 { return a; }"
    ));
    assert!(!uses_hf_alias("// hf hf2 hf3 hf4\nfn f() {}"));
    assert!(!uses_hf_alias("/* outer /* hf3 */ hf4 */ fn f() {}"));
    assert!(uses_hf_alias("let x = hf(0.5);"));
    assert!(uses_hf_alias("let v = hf2(1.0, 2.0);"));
    assert!(uses_hf_alias("fn foo() -> hf3 { return hf3(0.0); }"));
    assert!(uses_hf_alias("var<workgroup> tile: array<hf4, 400>;"));
}

/// ADR-0088 / Plan 0110: `enable f16;` is emitted strictly for shaders that reference
/// `hf`/`hf2`/`hf3`/`hf4` (`bloom.wgsl`), keeping pure-`f32` mega-shaders (`light (rich)`,
/// `hit`, `temporal`, `froxel*`, `cloud*`, `fsr2*`) free of `enable f16;` while allowing
/// hot-reloaded overrides to opt in dynamically.
#[test]
fn enable_f16_emitted_only_for_shaders_using_hf_aliases() {
    let f16_labels: Vec<&str> = shader_sources_for(true)
        .into_iter()
        .filter(|s| s.source.contains("enable f16;"))
        .map(|s| s.label)
        .collect();
    assert_eq!(
        f16_labels,
        ["bloom_threshold", "bloom_down", "bloom_up", "bloom_add"],
        "only hf-using shaders may emit `enable f16;`"
    );
    for s in shader_sources_for(true) {
        let is_bloom = matches!(
            s.label,
            "bloom_threshold" | "bloom_down" | "bloom_up" | "bloom_add"
        );
        assert_eq!(
            s.source.contains("alias hf = f16;"),
            is_bloom,
            "{} unexpected alias hf = f16; state",
            s.label
        );
        assert!(
            !s.source.contains("alias hf = f32;"),
            "{} should not emit alias hf = f32; when shader_f16 = true",
            s.label
        );
    }
    for s in shader_sources_for(false) {
        let is_bloom = matches!(
            s.label,
            "bloom_threshold" | "bloom_down" | "bloom_up" | "bloom_add"
        );
        assert!(
            !s.source.contains("enable f16;"),
            "{} must never emit enable f16; when shader_f16 = false",
            s.label
        );
        assert_eq!(
            s.source.contains("alias hf = f32;"),
            is_bloom,
            "{} unexpected alias hf = f32; state",
            s.label
        );
    }
    // Hot-reloading a pure-f32 pass with an override using `hf3` opts in dynamically.
    let spec = &PASSES[super::super::pass_specs::P_COMPOSITE];
    let o = ModuleOverrides::from([(
        "composite.wgsl".to_string(),
        "fn helper(c: hf3) -> hf3 { return c; }\n".to_string(),
    )]);
    assert!(
        compose_over_for(spec.modules, &o, true)
            .source
            .starts_with("enable f16;\n")
    );
    assert!(
        compose_over_for(spec.modules, &o, false)
            .source
            .starts_with("alias hf = f32;\n")
    );
}

/// Without `feature = "test-support"`, `ENABLE_LIGHT_HOOKS` is `false` so Naga constant-folds
/// `light_hook` and `light2_hook` out of every shader, no shader branches directly on
/// `params.lighting & LIGHTING_HOOK_*` or `params.lighting2 & LIGHTING2_HOOK_*`, and the 4
/// retired hooks (`column_prior`, `pool`, `seed_stale_f`, `sky_end_is_sky`) are absent.
#[test]
fn non_test_support_prelude_folds_light_hooks_and_retired_arms_are_gone() {
    let release_prelude = prelude_with_hf_and_hooks(None, false);
    assert!(release_prelude.contains("const ENABLE_LIGHT_HOOKS: bool = false;\n"));
    for retired in [
        "LIGHTING_HOOK_COLUMN_PRIOR",
        "LIGHTING_HOOK_POOL",
        "LIGHTING_HOOK_SEED_STALE_F",
        "LIGHTING_HOOK_SKY_END_IS_SKY",
    ] {
        assert!(
            !release_prelude.contains(retired),
            "{retired} still in prelude"
        );
    }
    for (path, text) in shader_files() {
        for retired in [
            "LIGHTING_HOOK_COLUMN_PRIOR",
            "LIGHTING_HOOK_POOL",
            "LIGHTING_HOOK_SEED_STALE_F",
            "LIGHTING_HOOK_SKY_END_IS_SKY",
        ] {
            assert!(!text.contains(retired), "{path} still references {retired}");
        }
        assert!(
            !text.contains("params.lighting & LIGHTING_HOOK_")
                && !text.contains("params.lighting2 & LIGHTING2_HOOK_"),
            "{path} branches directly on LIGHTING_HOOK_* instead of light_hook/light2_hook"
        );
    }
    // Every pass composed with `ENABLE_LIGHT_HOOKS = false` parses and validates under Naga.
    let caps = wgpu::naga::valid::Capabilities::default();
    for spec in &PASSES {
        let uses_hf = spec.modules.iter().copied().any(uses_hf_alias);
        let header = prelude_with_hf_and_hooks(uses_hf.then_some(false), false);
        let composed = join_with_header(header, spec.modules, &NO_OVERRIDES);
        let module = wgpu::naga::front::wgsl::parse_str(&composed.source)
            .unwrap_or_else(|e| panic!("{}: {}", spec.label, e.emit_to_string(&composed.source)));
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), caps)
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}: {e:?}", spec.label));
    }
}
