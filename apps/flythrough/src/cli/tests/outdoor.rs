//! The outdoor section's lighting flags: the penumbra, the key light's far source, the defaults' picks,
//! the sky term's normal and bounce, the exposure's rate and strength.

use crate::cli::parse_args_from;
use crate::test_support::argv;

/// `--vines` is off by default and unnamed on the banner; `on` streams the hills through the
/// vines' pass and is named `vines on` on the outdoor hills, nowhere else; `off` is the default;
/// another word is refused.
#[test]
fn the_vines_are_a_setting_off_by_default() {
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert!(!r.outdoor.vines());
    let line = r.start_modes(0.0).line();
    assert!(!line.contains("vines"), "{line}");
    let r = parse_args_from(argv(&["--source", "outdoor", "--vines", "on"])).unwrap();
    assert!(r.outdoor.vines());
    let line = r.start_modes(0.0).line();
    assert!(line.contains("vines on, "), "{line}");
    let r = parse_args_from(argv(&["--source", "outdoor", "--vines", "off"])).unwrap();
    assert!(!r.outdoor.vines());
    let r = parse_args_from(argv(&["--source", "ruins", "--vines", "on"])).unwrap();
    let line = r.start_modes(0.0).line();
    assert!(!line.contains("vines"), "{line}");
    assert!(parse_args_from(argv(&["--vines", "maybe"])).is_err());
}

/// Retired outdoor reading flags are rejected as unknown arguments.
#[test]
fn retired_outdoor_flags_are_refused() {
    for flag in [
        "--dump-black",
        "--fade-reading",
        "--queue-rule-reading",
        "--read-missing",
        "--lamp-toggle",
    ] {
        assert!(parse_args_from(argv(&[flag])).is_err(), "{flag}");
    }
    assert!(parse_args_from(argv(&["--column-wait", "on"])).is_err());
    assert!(parse_args_from(argv(&["--sky-bounce", "0.3"])).is_err());
    assert!(parse_args_from(argv(&["--light-history-far", "off"])).is_err());
}

/// `--exposure-strength` reaches the auto exposure outdoors and in the cave, 0.5 by default
/// and unnamed in the banner; another value is named `exposure strength K` there; the
/// exposure row names `strength K` while it is not 1; it survives `Q`'s pass through the
/// symmetric preset; 0, over 1 or a word is refused.
#[test]
fn the_exposure_strength_reaches_the_run() {
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert_eq!(r.start_auto().strength, 0.5);
    let m = r.start_modes(0.0);
    assert!(!m.line().contains("exposure strength"), "{}", m.line());
    assert!(m.exposure_row().to_string().contains("  strength 0.50"));
    for source in ["outdoor", "cave"] {
        for (v, k) in [("0.5", 0.5f32), ("0.75", 0.75), ("1", 1.0)] {
            let r = parse_args_from(argv(&["--source", source, "--exposure-strength", v])).unwrap();
            assert_eq!(r.start_auto().strength, k, "{source} {v}");
            let mut m = r.start_modes(0.0);
            let (line, row) = (m.line(), m.exposure_row().to_string());
            if k == 0.5 {
                assert!(!line.contains("exposure strength"), "{line}");
            } else {
                assert!(line.contains(&format!("exposure strength {k}, ")), "{line}");
            }
            if k == 1.0 {
                assert!(!row.contains("strength"), "{row}");
                continue;
            }
            assert!(row.contains(&format!("  strength {k:.2}")), "{row}");
            m.press(crate::hud::ModeKey::Exposure, 0.0);
            let svet_render::exposure::Exposure::Auto(sym) = m.lighting.exposure else {
                panic!("Q passes through auto symmetric");
            };
            assert_eq!(sym.strength, k);
        }
    }
    for bad in ["0", "-0.5", "1.01", "half"] {
        assert!(
            parse_args_from(argv(&["--exposure-strength", bad])).is_err(),
            "{bad}"
        );
    }
}

/// `--exposure-rate` reaches the auto exposure, 3.75 EV/s by default and unnamed; another
/// value, 0 among them, is named `exposure rate N EV/s`; out of 0 to 64 it is refused.
#[test]
fn the_exposure_rate_reaches_the_run() {
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert_eq!(
        r.start_auto().rate_ev_s,
        svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_RATE_EV_S
    );
    assert_eq!(
        svet_render::exposure::AutoExposure::DEFAULT_EXPOSURE_RATE_EV_S,
        3.75
    );
    assert!(!r.start_modes(0.0).line().contains("exposure rate"));
    let r = parse_args_from(argv(&["--source", "outdoor", "--exposure-rate", "3.75"])).unwrap();
    assert!(!r.start_modes(0.0).line().contains("exposure rate"));
    for (v, rate) in [("0", 0.0f32), ("1.875", 1.875), ("7.5", 7.5)] {
        let r = parse_args_from(argv(&["--source", "outdoor", "--exposure-rate", v])).unwrap();
        assert_eq!(r.start_auto().rate_ev_s, rate);
        let line = r.start_modes(0.0).line();
        assert!(
            line.contains(&format!("exposure rate {rate} EV/s, ")),
            "{line}"
        );
    }
    for bad in ["-1", "65", "fast"] {
        assert!(
            parse_args_from(argv(&["--exposure-rate", bad])).is_err(),
            "{bad}"
        );
    }
}

/// The light pass arms are built in the loading stage (`run::loading::ARMS`) when the flags
/// pick one at start, `--leaf-shadow absorb`, and not otherwise: the approach penumbra (the
/// default outdoors) is in the default light pipelines.
#[test]
fn an_arm_picked_at_start_is_built_while_loading() {
    let stages = |r: &crate::cli::Args| {
        svet_runtime::startup::Stages::list(true, r.light_arms_at_start(), false)
            .into_iter()
            .map(svet_runtime::startup::Stage::name)
            .collect::<Vec<_>>()
    };
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert!(!r.light_arms_at_start());
    assert!(!stages(&r).contains(&crate::run::loading::ARMS));
    let r = parse_args_from(argv(&["--source", "outdoor", "--sky", "off"])).unwrap();
    assert!(!r.light_arms_at_start());
    let r = parse_args_from(argv(&["--source", "outdoor", "--leaf-shadow", "absorb"])).unwrap();
    assert!(r.light_arms_at_start());
    assert_eq!(stages(&r)[1], crate::run::loading::ARMS);
    let r = parse_args_from(argv(&["--source", "outdoor", "--leaf-shadow", "voxel"])).unwrap();
    assert!(!r.light_arms_at_start());
    let r = parse_args_from(argv(&["--source", "outdoor", "--castle"])).unwrap();
    assert!(r.light_arms_at_start());
    let r = parse_args_from(argv(&[
        "--source",
        "outdoor",
        "--castle",
        "--leaf-shadow",
        "brick",
    ]))
    .unwrap();
    assert!(!r.light_arms_at_start());
}

/// The settle is gone (Plan 0094 Phase 7a, ADR-0076's Alternative F): `--settle` is refused
/// and the banner names no settle.
#[test]
fn the_settle_is_refused() {
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert!(!r.start_modes(0.0).line().contains("settle"));
    for v in ["on", "off"] {
        assert!(
            parse_args_from(argv(&["--source", "outdoor", "--settle", v])).is_err(),
            "{v}"
        );
    }
}

#[test]
fn the_pre_roll_drain_takes_seconds_and_its_banner_names_the_state() {
    use crate::run::queue::{Drain, write_drain_banner};
    let drain = |a: &[&str]| parse_args_from(argv(a)).map(|r| r.bake.pre_roll_drain);
    assert_eq!(drain(&["--source", "outdoor"]), Ok(None));
    assert_eq!(drain(&["--pre-roll-drain", "90"]), Ok(Some(90.0)));
    assert!(drain(&["--pre-roll-drain", "0"]).is_err());
    assert!(drain(&["--pre-roll-drain", "601"]).is_err());
    let stats = svet_render::bake::QueueStats {
        jobs: 12,
        coarse: 340,
        ..Default::default()
    };
    let row = |d: Drain, now: f64| {
        let mut out = String::new();
        write_drain_banner(&mut out, d, Some(&stats), 120.0, now);
        out
    };
    let draining = Drain::Draining {
        from_ms: 1000.0,
        clear_ms: None,
    };
    assert_eq!(
        row(draining, 31_000.0).trim(),
        "pre-roll: draining 12 jobs, 340 coarse chunks to refine, 90 s at most; HOLD STILL"
    );
    let done = Drain::Done {
        at_ms: 40_000.0,
        secs: 39.0,
        landed: true,
    };
    assert_eq!(
        row(done, 41_000.0).trim(),
        "pre-roll: landed after 39 s; move now"
    );
    assert_eq!(row(done, 40_000.0 + crate::hud::BANNER_MS), "");
    assert_eq!(row(Drain::Off, 0.0), "");
}

/// Plan 0108 Phase 1: `--pre-roll` takes full, near and off, is full headless unless given
/// (the window's default by source is the test below), refuses a fourth value, and names itself on the banner's queue row beside the bake thread; near and
/// off refuse `--pre-roll-drain`, full takes it. Near and off box the coarse pass at 0 ms with
/// `--pre-roll-stepped` too (which then lifts only the cap), full keeps the 5 s box and the
/// 120 s cap, or neither with the stepped flag.
#[test]
fn the_pre_roll_takes_full_near_or_off_and_the_banner_names_it() {
    use crate::cli::PreRollMode;
    use crate::run::hud_feed::write_queue_banner_row;
    use crate::run::loading::pre_roll_limits;
    let mode = |a: &[&str]| parse_args_from(argv(a)).map(|r| r.pre_roll());
    assert_eq!(
        mode(&["--headless", "--source", "outdoor"]),
        Ok(PreRollMode::Full)
    );
    assert_eq!(mode(&["--headless"]), Ok(PreRollMode::Full));
    for (v, want) in [
        ("full", PreRollMode::Full),
        ("near", PreRollMode::Near),
        ("off", PreRollMode::Off),
    ] {
        assert_eq!(
            mode(&["--source", "outdoor", "--pre-roll", v]),
            Ok(want),
            "{v}"
        );
        let r = parse_args_from(argv(&["--headless", "--pre-roll", v])).unwrap();
        let mut row = String::new();
        write_queue_banner_row(&mut row, &r, "w");
        assert!(
            row.contains(&format!(", ring 3 on, pre-roll {v}, bake thread off; w")),
            "{row}"
        );
    }
    assert!(mode(&["--pre-roll", "coarse"]).is_err());
    assert!(mode(&["--pre-roll"]).is_err());

    let drain = |v: &str| parse_args_from(argv(&["--pre-roll", v, "--pre-roll-drain", "30"]));
    assert!(drain("full").is_ok());
    for v in ["near", "off"] {
        let Err(e) = drain(v) else {
            panic!("--pre-roll {v} with --pre-roll-drain is refused");
        };
        assert!(
            e.contains(&format!("--pre-roll {v}")) && e.contains("--pre-roll-drain"),
            "{e}"
        );
    }

    let limits = |a: &[&str]| pre_roll_limits(&parse_args_from(argv(a)).unwrap());
    assert_eq!(limits(&["--source", "outdoor"]), (0.0, 120_000.0));
    assert_eq!(limits(&["--source", "showcase"]), (5000.0, 120_000.0));
    assert_eq!(limits(&["--headless"]), (5000.0, 120_000.0));
    assert_eq!(
        limits(&["--headless", "--pre-roll", "near"]),
        (0.0, 120_000.0)
    );
    assert_eq!(
        limits(&["--headless", "--pre-roll", "off"]),
        (0.0, 120_000.0)
    );
    let stepped = |v: &str| limits(&["--headless", "--pre-roll-stepped", "--pre-roll", v]);
    assert_eq!(stepped("full"), (f64::INFINITY, f64::INFINITY));
    assert_eq!(stepped("near"), (0.0, f64::INFINITY));
    assert_eq!(stepped("off"), (0.0, f64::INFINITY));
}

/// Unset, `--pre-roll` is `near` in a window over `outdoor` only and `full` over every other
/// source (the streamed `cave`, the bounded `level` and `showcase`);
/// `full` under `--headless` for all four, and `full` with `--pre-roll-drain` in a window. The
/// banner's queue row names the mode in effect beside the bake thread's. A given value wins
/// everywhere.
#[test]
fn the_pre_roll_defaults_to_near_in_a_window_over_the_outdoor_source_only() {
    use crate::cli::PreRollMode;
    use crate::run::hud_feed::write_queue_banner_row;
    let parse = |a: &[&str]| parse_args_from(argv(a)).unwrap();
    for (source, window) in [
        ("cave", PreRollMode::Full),
        ("outdoor", PreRollMode::Near),
        ("level", PreRollMode::Full),
        ("showcase", PreRollMode::Full),
    ] {
        for (headless, want, thread) in [(false, window, "on"), (true, PreRollMode::Full, "off")] {
            let mut a = vec!["--source", source];
            if headless {
                a.push("--headless");
            }
            let r = parse(&a);
            assert_eq!(r.pre_roll(), want, "{a:?}");
            let mut row = String::new();
            write_queue_banner_row(&mut row, &r, "w");
            assert!(
                row.contains(&format!(
                    ", ring 3 on, pre-roll {}, bake thread {thread}; w",
                    want.name()
                )),
                "{a:?}: {row}"
            );
            for given in ["full", "near", "off"] {
                let mut g = a.clone();
                g.extend(["--pre-roll", given]);
                assert_eq!(parse(&g).pre_roll().name(), given, "{g:?}");
            }
        }
    }
    let drained = parse(&["--source", "outdoor", "--pre-roll-drain", "30"]);
    assert_eq!(drained.pre_roll(), PreRollMode::Full);
}

/// `default_pre_roll` over every run mode: in a window without a drain only the outdoor hills
/// resolve `Near`; the streamed cave resolves `Full` like the bounded worlds, and a drain or
/// `--headless` gives `Full` everywhere.
#[test]
fn the_cave_in_a_window_pre_rolls_full_and_the_outdoor_hills_near() {
    use crate::cli::{PreRollMode, RunMode, default_pre_roll};
    let modes = [
        RunMode::Cave,
        RunMode::Level,
        RunMode::Showcase,
        RunMode::Outdoor,
        RunMode::Room(32),
    ];
    for mode in modes {
        let window = if mode == RunMode::Outdoor {
            PreRollMode::Near
        } else {
            PreRollMode::Full
        };
        assert_eq!(default_pre_roll(false, mode, false), window, "{mode:?}");
        assert_eq!(
            default_pre_roll(true, mode, false),
            PreRollMode::Full,
            "{mode:?}"
        );
        assert_eq!(
            default_pre_roll(false, mode, true),
            PreRollMode::Full,
            "{mode:?}"
        );
    }
}

/// Plan 0098 Phase 4 (ADR-0082, window W2's picks): with no flag the start's lighting and look
/// are the picks (key far column, key far mix step, the disc penumbra, far normal 4..8), the
/// arms not picked are off (`far light wide`) and `light history far` is on
/// (Plan 0033 brief 11e-2); the lighting row and the banner name none of them. Each flag
/// moves its row alone and is named: `--key-far baked` and `--key-far-mix blend` read `key far
/// baked, key far mix blend`, `--penumbra approach` reads `penumbra approach`, `--far-normal
/// 2,6` sets the band. `--calm` and `--light-history` are refused (the light history's one
/// switch is `--light-history-far`).
#[test]
fn the_defaults_are_the_five_picks_and_a_flag_names_its_row() {
    use crate::hud::HudRow;
    let base = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert_eq!(base.start_look().far_normal, [4.0, 8.0]);
    let m = base.start_modes(0.0);
    assert!(!m.row(HudRow::Lighting).contains("light history"));
    let banner = m.banner(0.0).unwrap().replace('\n', ", ");
    for word in ["calm", "light history", "key far", "penumbra"] {
        assert!(!banner.contains(word), "{word}: {banner}");
    }

    let r = parse_args_from(argv(&["--source", "outdoor", "--far-normal", "2,6"])).unwrap();
    assert_eq!(r.start_look().far_normal, [2.0, 6.0]);

    for retired in [
        &["--source", "outdoor", "--calm"][..],
        &["--source", "outdoor", "--light-history", "on"],
        &["--source", "outdoor", "--key-far", "baked"],
        &["--source", "outdoor", "--key-far-mix", "blend"],
        &["--source", "outdoor", "--key-cover", "ray"],
        &["--source", "outdoor", "--penumbra", "approach"],
    ] {
        assert!(parse_args_from(argv(retired)).is_err(), "{retired:?}");
    }
}

/// Retired key-horizon flags fail to parse as unknown arguments.
#[test]
fn the_removed_key_settings_fail_to_parse() {
    let err = |a: &[&str]| parse_args_from(argv(a)).err();
    for flag in [
        "--key-at",
        "--key-horizon",
        "--key-far",
        "--key-far-mix",
        "--key-cover",
        "--penumbra",
    ] {
        assert_eq!(
            err(&[flag, "x"]).as_deref(),
            Some(format!("unknown argument {flag}").as_str()),
            "{flag}"
        );
    }
}

/// Plan 0140 Phase 4: `--entity-sun-shadow` is `hard` unless named, which the lighting row and
/// the banner leave out; `off` reaches the lighting, the row and the banner; the withdrawn
/// `soft` and another word are refused with the two values named.
#[test]
fn entity_sun_shadow_is_hard_unless_named() {
    use crate::hud::HudRow;
    use svet_render::settings::EntitySunShadow;
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert_eq!(r.start_lighting().entity_sun_shadow, EntitySunShadow::Hard);
    let m = r.start_modes(0.0);
    assert!(!m.row(HudRow::Lighting).contains("entity sun shadow"));
    assert!(!m.banner(0.0).unwrap().contains("entity sun shadow"));
    let r = parse_args_from(argv(&["--source", "outdoor", "--entity-sun-shadow", "off"])).unwrap();
    assert_eq!(r.start_lighting().entity_sun_shadow, EntitySunShadow::Off);
    let m = r.start_modes(0.0);
    let row = m.row(HudRow::Lighting);
    assert!(row.contains("entity sun shadow off, "), "{row}");
    let banner = m.banner(0.0).unwrap().replace('\n', ", ");
    assert!(banner.contains("entity sun shadow off"), "{banner}");
    let named = parse_args_from(argv(&["--entity-sun-shadow", "hard"])).unwrap();
    assert_eq!(
        named.start_lighting().entity_sun_shadow,
        EntitySunShadow::Hard
    );
    for word in ["soft", "blob"] {
        assert_eq!(
            parse_args_from(argv(&["--entity-sun-shadow", word])).err(),
            Some(format!("--entity-sun-shadow takes off or hard, not {word}"))
        );
    }
}

/// Plan 0034 Phase 3: `--water-reflection sky|trace` overrides the profile default (`Sky`
/// on `Portable`, `CoarseTrace` on `Floor`, `FullTrace` on `Rich`), with `trace` picking the
/// profile's traced tier, and the Look menu's `water reflection` entry cycles the tiers.
#[test]
fn water_reflection_flag_follows_profile_and_cycles_in_menu() {
    use crate::hud::HudRow;
    use svet_render::settings::WaterReflection;

    let floor = parse_args_from(argv(&["--source", "ruins"])).unwrap();
    assert_eq!(
        floor.render_settings().water_reflection,
        WaterReflection::CoarseTrace
    );
    assert!(
        !floor
            .start_modes(0.0)
            .row(HudRow::Look)
            .contains("water reflection")
    );

    let portable = parse_args_from(argv(&["--profile", "portable"])).unwrap();
    assert_eq!(
        portable.render_settings().water_reflection,
        WaterReflection::Sky
    );
    let rich = parse_args_from(argv(&["--profile", "rich"])).unwrap();
    assert_eq!(
        rich.render_settings().water_reflection,
        WaterReflection::FullTrace
    );

    // `trace` picks the profile's traced tier regardless of flag order.
    let rich_trace =
        parse_args_from(argv(&["--water-reflection", "trace", "--profile", "rich"])).unwrap();
    assert_eq!(
        rich_trace.render_settings().water_reflection,
        WaterReflection::FullTrace
    );
    let floor_trace =
        parse_args_from(argv(&["--profile", "floor", "--water-reflection", "trace"])).unwrap();
    assert_eq!(
        floor_trace.render_settings().water_reflection,
        WaterReflection::CoarseTrace
    );
    let sky = parse_args_from(argv(&["--water-reflection", "sky"])).unwrap();
    assert_eq!(sky.render_settings().water_reflection, WaterReflection::Sky);
    assert!(
        sky.start_modes(0.0)
            .row(HudRow::Look)
            .contains(", water reflection sky")
    );
    assert_eq!(
        parse_args_from(argv(&["--water-reflection", "off"])).err(),
        Some("--water-reflection takes sky or trace, not off".to_owned())
    );
    assert_eq!(
        parse_args_from(argv(&["--water-reflection", "planar"])).err(),
        Some("--water-reflection takes sky or trace, not planar".to_owned())
    );

    let mut m = floor.start_modes(0.0);
    let toggle = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "water reflection")
        .expect("water reflection toggle");
    assert_eq!((toggle.get)(&m), "water reflection coarse");
    (toggle.flip)(&mut m, 0.0);
    assert_eq!((toggle.get)(&m), "water reflection full");
    (toggle.flip)(&mut m, 0.0);
    assert_eq!((toggle.get)(&m), "water reflection sky");
    (toggle.flip)(&mut m, 0.0);
    assert_eq!((toggle.get)(&m), "water reflection coarse");
}

#[test]
fn water_foam_defaults_to_open_sea_only_and_survives_profile_and_source_switches() {
    use crate::hud::HudRow;
    use crate::settings_file::Layer;
    use svet_render::Profile;

    // Open sea (`--source beach`) defaults to `water_foam = 1.0` across profiles.
    for extra in [
        &["--source", "beach"][..],
        &["--source", "beach", "--profile", "rich"][..],
    ] {
        let a = parse_args_from(argv(extra)).unwrap();
        assert_eq!(a.render_settings().water_foam, 1.0, "{extra:?}");
        let m = a.start_modes(0.0);
        assert_eq!(m.water_foam, 1.0, "{extra:?}");
        assert!(
            !m.row(HudRow::Look).contains("water foam"),
            "untouched beach banner must omit default water foam: {}",
            m.row(HudRow::Look)
        );
    }

    // Calm inland / river / sheltered sources default to `water_foam = 0.0` (including under
    // `--profile rich`), with `0` off-profile edits and no HUD banner spam.
    for src in [
        "ruins",
        "mountains",
        "nepal",
        "notre-dame",
        "outdoor",
        "cave",
        "showcase",
    ] {
        for prof in [None, Some("rich")] {
            let mut flags = vec!["--source", src];
            if let Some(p) = prof {
                flags.extend(["--profile", p]);
            }
            let a = parse_args_from(argv(&flags)).unwrap();
            let s = a.render_settings();
            assert_eq!(s.water_foam, 0.0, "{flags:?}");
            assert_eq!(a.profile_edits(&s), Vec::<&str>::new(), "{flags:?}");
        }
    }
    for src in ["ruins", "cave"] {
        let m = parse_args_from(argv(&["--source", src]))
            .unwrap()
            .start_modes(0.0);
        assert_eq!(m.water_foam, 0.0, "{src}");
        assert!(
            !m.row(HudRow::Look).contains("water foam"),
            "untouched {src} banner must omit water foam 0.00: {}",
            m.row(HudRow::Look)
        );
    }

    // Explicit `--water-foam` overrides both inland and open-sea sources and shows on HUD.
    let ruins_custom =
        parse_args_from(argv(&["--source", "ruins", "--water-foam", "1.2"])).unwrap();
    assert_eq!(ruins_custom.render_settings().water_foam, 1.2);
    assert!(
        ruins_custom
            .start_modes(0.0)
            .row(HudRow::Look)
            .contains("water foam 1.20")
    );
    let beach_off = parse_args_from(argv(&["--source", "beach", "--water-foam", "0"])).unwrap();
    assert_eq!(beach_off.render_settings().water_foam, 0.0);
    assert!(
        beach_off
            .start_modes(0.0)
            .row(HudRow::Look)
            .contains("water foam 0.00")
    );

    // `settings.toml` (`Layer::File`) override wins over the inland `0.0` default.
    let cfg_path =
        std::env::temp_dir().join(format!("svet-water-foam-file-{}.toml", std::process::id()));
    std::fs::write(
        &cfg_path,
        "profile = \"floor\"\n\n[render]\nwater_foam = 0.8\n",
    )
    .unwrap();
    let cfg_str = cfg_path.to_string_lossy().into_owned();
    let from_file = crate::cli::parse_args_with_env(
        argv(&["--source", "ruins"]),
        crate::settings_file::Os::Linux,
        |k| (k == crate::settings_file::ENV_CONFIG).then(|| cfg_str.clone()),
    )
    .unwrap();
    let _ = std::fs::remove_file(&cfg_path);
    assert!((from_file.render_settings().water_foam - 0.8).abs() < 1e-6);

    // Live profile cycling on `--source ruins` must never clobber `water_foam` back to `1.0`.
    let mut run = crate::test_support::bare_run(crate::test_support::carved_rock());
    let ruins_args = parse_args_from(argv(&["--source", "ruins"])).unwrap();
    run.modes = ruins_args.start_modes(0.0);
    run.args = ruins_args;
    for _ in Profile::ALL {
        run.cycle_profile();
        assert_eq!(
            run.live_settings().water_foam,
            0.0,
            "profile switch to {:?} must not clobber ruins water_foam",
            run.args.profile
        );
        assert_eq!(run.args.look.water_foam, 0.0);
        assert_eq!(run.modes.water_foam, 0.0);
        assert_eq!(
            run.gfx_plan_for(
                svet_render::wgpu::TextureFormat::Bgra8UnormSrgb,
                [1280, 720]
            )
            .water_foam,
            0.0
        );
    }

    // Live source switching updates unpinned `water_foam` (`ruins 0.0 <-> beach 1.0`) while
    // preserving explicit CLI `--water-foam` and in-window `Layer::Window` overrides.
    let ruins_to_beach = crate::run::switch::switched_args(
        &parse_args_from(argv(&["--source", "ruins"])).unwrap(),
        0,
    )
    .expect("ruins switches to beach");
    assert_eq!(ruins_to_beach.mode, crate::cli::RunMode::Beach);
    assert_eq!(ruins_to_beach.render_settings().water_foam, 1.0);
    let beach_to_ruins = crate::run::switch::switched_args(
        &parse_args_from(argv(&["--source", "beach", "--switch-to", "ruins"])).unwrap(),
        0,
    )
    .expect("beach switches to ruins");
    assert_eq!(beach_to_ruins.mode, crate::cli::RunMode::Ruins);
    assert_eq!(beach_to_ruins.render_settings().water_foam, 0.0);
    let pinned_cli = crate::run::switch::switched_args(
        &parse_args_from(argv(&[
            "--source",
            "beach",
            "--water-foam",
            "1.2",
            "--switch-to",
            "ruins",
        ]))
        .unwrap(),
        0,
    )
    .expect("pinned cli switches to ruins");
    assert_eq!(pinned_cli.render_settings().water_foam, 1.2);
    let mut pinned_win_src =
        parse_args_from(argv(&["--source", "beach", "--switch-to", "ruins"])).unwrap();
    pinned_win_src
        .settings_layers
        .set_edit(Layer::Window, "water_foam", "0.6")
        .unwrap();
    let pinned_win = crate::run::switch::switched_args(&pinned_win_src, 0)
        .expect("window-edited foam switches to ruins");
    assert!((pinned_win.render_settings().water_foam - 0.6).abs() < 1e-6);
}

#[test]
fn water_foam_flag_clamps_and_round_trips_settings_toml() {
    use crate::settings_file::{field, format_settings_toml, load_str};
    use svet_render::RenderSettings;

    let def = parse_args_from(argv(&["--source", "beach"])).unwrap();
    assert_eq!(def.render_settings().water_foam, 1.0);

    let custom = parse_args_from(argv(&["--water-foam", "1.5"])).unwrap();
    assert_eq!(custom.render_settings().water_foam, 1.5);
    assert!(parse_args_from(argv(&["--water-foam", "0"])).is_ok());
    assert!(parse_args_from(argv(&["--water-foam", "2.0"])).is_ok());
    assert!(parse_args_from(argv(&["--water-foam", "-0.1"])).is_err());
    assert!(parse_args_from(argv(&["--water-foam", "2.5"])).is_err());

    let mut s = RenderSettings {
        water_foam: -0.5,
        ..RenderSettings::default()
    };
    assert_eq!(s.clamped().water_foam, 0.0);
    s.water_foam = 3.5;
    assert_eq!(s.clamped().water_foam, 2.0);
    s.water_foam = f32::NAN;
    assert_eq!(s.clamped().water_foam, 1.0);

    let row = field("water_foam").expect("water_foam row");
    let mut rt = RenderSettings::default();
    (row.set)(&mut rt, "1.35").expect("accepts 1.35");
    assert!((rt.water_foam - 1.35).abs() < 1e-6);
    assert!((row.set)(&mut rt, "2.5").is_err());
    let toml_text =
        format_settings_toml(svet_render::Profile::Floor, &rt, false).expect("formats toml");
    let loaded = load_str(&toml_text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut parsed = RenderSettings::default();
    for (name, val) in &loaded.edits {
        let r = field(name).expect("known field");
        (r.set)(&mut parsed, val).expect("valid toml value");
    }
    assert!((parsed.water_foam - 1.35).abs() < 1e-6);
}

#[test]
fn water_caustics_flag_clamps_round_trips_and_water_group_steps() {
    use crate::hud::menu::Group;
    use crate::settings_file::{field, format_settings_toml, load_str};
    use svet_render::RenderSettings;

    let def = parse_args_from(argv(&["--source", "beach"])).unwrap();
    assert_eq!(def.render_settings().water_caustics, 1.0);

    let custom = parse_args_from(argv(&["--water-caustics", "1.6"])).unwrap();
    assert_eq!(custom.render_settings().water_caustics, 1.6);
    assert!(parse_args_from(argv(&["--water-caustics", "0"])).is_ok());
    assert!(parse_args_from(argv(&["--water-caustics", "2.0"])).is_ok());
    assert!(parse_args_from(argv(&["--water-caustics", "-0.1"])).is_err());
    assert!(parse_args_from(argv(&["--water-caustics", "2.5"])).is_err());

    let mut s = RenderSettings {
        water_caustics: -0.5,
        ..RenderSettings::default()
    };
    assert_eq!(s.clamped().water_caustics, 0.0);
    s.water_caustics = 3.5;
    assert_eq!(s.clamped().water_caustics, 2.0);
    s.water_caustics = f32::NAN;
    assert_eq!(s.clamped().water_caustics, 1.0);

    let row = field("water_caustics").expect("water_caustics row");
    let mut rt = RenderSettings::default();
    (row.set)(&mut rt, "1.45").expect("accepts 1.45");
    assert!((rt.water_caustics - 1.45).abs() < 1e-6);
    assert!((row.set)(&mut rt, "2.5").is_err());
    let toml_text =
        format_settings_toml(svet_render::Profile::Floor, &rt, false).expect("formats toml");
    let loaded = load_str(&toml_text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut parsed = RenderSettings::default();
    for (name, val) in &loaded.edits {
        let r = field(name).expect("known field");
        (r.set)(&mut parsed, val).expect("valid toml value");
    }
    assert!((parsed.water_caustics - 1.45).abs() < 1e-6);

    let water_names: Vec<&str> = crate::toggles::TOGGLES
        .iter()
        .filter(|t| t.group == Group::Water)
        .map(|t| t.name)
        .collect();
    assert_eq!(
        water_names,
        ["water reflection", "water foam", "water caustics"]
    );
}

#[test]
fn grass_flag_spawn_meadow_banner_and_settings_round_trip() {
    use crate::hud::HudRow;
    use crate::outdoor::Spawn;
    use crate::settings_file::{field, format_settings_toml, load_str};
    use svet_render::{Profile, RenderSettings, settings::Grass};

    let def = parse_args_from(argv(&["--source", "outdoor", "--spawn", "meadow"])).unwrap();
    assert_eq!(def.outdoor.spawn, Spawn::Meadow);
    assert_eq!(def.render_settings().grass, Grass::On);

    let portable = parse_args_from(argv(&["--profile", "portable"])).unwrap();
    assert_eq!(portable.render_settings().grass, Grass::Off);

    for (arg, want) in [("off", Grass::Off), ("on", Grass::On), ("2.5cm", Grass::On)] {
        let a = parse_args_from(argv(&[
            "--source", "outdoor", "--spawn", "meadow", "--grass", arg,
        ]))
        .unwrap();
        assert_eq!(a.render_settings().grass, want);
        let m = a.start_modes(0.0);
        if want != Grass::default() {
            let banner = m.banner(0.0).expect("banner shows non-default grass");
            assert!(
                banner.contains(&format!("grass {}", want.name())),
                "banner `{banner}` missing `grass {}`",
                want.name()
            );
            assert!(
                m.row(HudRow::Look)
                    .contains(&format!("grass {}", want.name())),
                "look row missing `grass {}`",
                want.name()
            );
        }
    }
    assert!(parse_args_from(argv(&["--grass", "5cm"])).is_err());
    assert!(parse_args_from(argv(&["--grass", "10cm"])).is_err());

    let toggle = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "grass")
        .expect("grass menu toggle");
    let mut m = def.start_modes(0.0);
    assert_eq!(m.grass, Grass::On);
    (toggle.flip)(&mut m, 100.0);
    assert_eq!(m.grass, Grass::Off);
    (toggle.flip)(&mut m, 200.0);
    assert_eq!(m.grass, Grass::On);

    let row = field("grass").expect("grass settings_file row");
    let mut rt = RenderSettings::default();
    (row.set)(&mut rt, "off").expect("accepts off");
    assert_eq!(rt.grass, Grass::Off);
    assert!((row.set)(&mut rt, "5cm").is_err());
    assert!((row.set)(&mut rt, "bogus").is_err());
    let toml_text = format_settings_toml(Profile::Floor, &rt, false).expect("formats toml");
    let loaded = load_str(&toml_text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut parsed = RenderSettings::default();
    for (name, val) in &loaded.edits {
        let r = field(name).expect("known field");
        (r.set)(&mut parsed, val).expect("valid toml value");
    }
    assert_eq!(parsed.grass, Grass::Off);
}

#[test]
fn foliage_detail_flag_toggle_banner_and_settings_round_trip() {
    use crate::hud::HudRow;
    use crate::settings_file::{field, format_settings_toml, load_str};
    use svet_render::{Profile, RenderSettings, settings::FoliageDetail};

    let def = parse_args_from(argv(&["--source", "outdoor", "--trees", "forest"])).unwrap();
    assert_eq!(def.render_settings().foliage_detail, FoliageDetail::Vines);

    let portable = parse_args_from(argv(&["--profile", "portable"])).unwrap();
    assert_eq!(
        portable.render_settings().foliage_detail,
        FoliageDetail::Off
    );
    let perf = parse_args_from(argv(&["--profile", "performance"])).unwrap();
    assert_eq!(perf.render_settings().foliage_detail, FoliageDetail::Off);
    let rich = parse_args_from(argv(&["--profile", "rich"])).unwrap();
    assert_eq!(
        rich.render_settings().foliage_detail,
        FoliageDetail::RichVines
    );

    for (arg, want) in [
        ("off", FoliageDetail::Off),
        ("on", FoliageDetail::Vines),
        ("vines", FoliageDetail::Vines),
        ("rich-vines", FoliageDetail::RichVines),
        ("fringes", FoliageDetail::Fringes),
        ("rich-dapple", FoliageDetail::RichDapple),
    ] {
        let a = parse_args_from(argv(&["--source", "outdoor", "--foliage-detail", arg])).unwrap();
        assert_eq!(a.render_settings().foliage_detail, want);
        let m = a.start_modes(0.0);
        if want != FoliageDetail::default() {
            let banner = m
                .banner(0.0)
                .expect("banner shows non-default foliage detail");
            assert!(
                banner.contains(&format!("foliage detail {}", want.name())),
                "banner `{banner}` missing `foliage detail {}`",
                want.name()
            );
            assert!(
                m.row(HudRow::Look)
                    .contains(&format!("foliage detail {}", want.name())),
                "look row missing `foliage detail {}`",
                want.name()
            );
        }
    }
    assert!(parse_args_from(argv(&["--foliage-detail", "bogus"])).is_err());

    let toggle = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "foliage detail")
        .expect("foliage detail menu toggle");
    let mut m = def.start_modes(0.0);
    assert_eq!(m.foliage_detail, FoliageDetail::Vines);
    (toggle.flip)(&mut m, 100.0);
    assert_eq!(m.foliage_detail, FoliageDetail::RichVines);
    (toggle.flip)(&mut m, 200.0);
    assert_eq!(m.foliage_detail, FoliageDetail::Fringes);
    (toggle.flip)(&mut m, 300.0);
    assert_eq!(m.foliage_detail, FoliageDetail::RichDapple);
    (toggle.flip)(&mut m, 400.0);
    assert_eq!(m.foliage_detail, FoliageDetail::Off);
    (toggle.flip)(&mut m, 500.0);
    assert_eq!(m.foliage_detail, FoliageDetail::Vines);

    let row = field("foliage_detail").expect("foliage_detail settings_file row");
    assert_eq!(
        row.kind,
        crate::settings_file::FieldKind::Choice(&[
            "off",
            "vines",
            "rich-vines",
            "fringes",
            "rich-dapple",
        ])
    );
    let tree_entry =
        crate::inspect::tree::find("foliage detail").expect("foliage detail inspect::tree entry");
    let tree_choices =
        crate::inspect::tree::choices(&tree_entry, &m, &crate::hud::menu::RunView::default());
    assert_eq!(
        tree_choices,
        ["off", "vines", "rich-vines", "fringes", "rich-dapple"]
    );
    let mut rt = RenderSettings::default();
    (row.set)(&mut rt, "off").expect("accepts off");
    assert_eq!(rt.foliage_detail, FoliageDetail::Off);
    let toml_text = format_settings_toml(Profile::Floor, &rt, false).expect("formats toml");
    let loaded = load_str(&toml_text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut parsed = RenderSettings::default();
    for (name, val) in &loaded.edits {
        let r = field(name).expect("known field");
        (r.set)(&mut parsed, val).expect("valid toml value");
    }
    assert_eq!(parsed.foliage_detail, FoliageDetail::Off);
}

#[test]
fn wind_flag_menu_toggle_hud_and_settings_round_trip() {
    use crate::hud::HudRow;
    use crate::settings_file::{field, format_settings_toml, load_str};
    use svet_render::{Profile, RenderSettings, settings::Wind};

    let def = parse_args_from(argv(&["--source", "outdoor", "--spawn", "meadow"])).unwrap();
    assert_eq!(def.render_settings().wind, Wind::default());

    let off = parse_args_from(argv(&["--wind", "off"])).unwrap();
    assert_eq!(off.render_settings().wind.strength, 0.0);
    let m_off = off.start_modes(0.0);
    assert!(m_off.row(HudRow::Look).contains("grass wind off"));
    assert!(m_off.banner(0.0).unwrap().contains("grass wind off"));

    let full = parse_args_from(argv(&["--wind", "8,120,22,6.5"])).unwrap();
    let w = full.render_settings().wind;
    assert_eq!(w.strength, 8.0);
    assert_eq!(w.direction_deg, 120.0);
    assert_eq!(w.gust_scale_m, 22.0);
    assert_eq!(w.gust_speed, 6.5);
    assert!(parse_args_from(argv(&["--wind", "99"])).is_err());
    assert!(parse_args_from(argv(&["--wind", "3,0,2"])).is_err());

    let toggle = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "grass wind")
        .expect("grass wind menu toggle");
    let mut m = off.start_modes(0.0);
    assert_eq!(m.wind.strength, 0.0);
    (toggle.flip)(&mut m, 100.0);
    assert_eq!(m.wind.strength, 3.0);
    (toggle.flip)(&mut m, 200.0);
    assert_eq!(m.wind.strength, 6.0);
    (toggle.flip)(&mut m, 300.0);
    assert_eq!(m.wind.strength, 8.0);
    (toggle.flip)(&mut m, 400.0);
    assert_eq!(m.wind.strength, 0.0);

    let mut rt = RenderSettings::default();
    for (name, val) in [
        ("wind.strength", "8"),
        ("wind.direction_deg", "120"),
        ("wind.gust_scale_m", "24"),
        ("wind.gust_speed", "6.5"),
    ] {
        let row = field(name).expect("wind settings_file row");
        (row.set)(&mut rt, val).expect("valid wind setting");
    }
    let toml_text = format_settings_toml(Profile::Floor, &rt, false).expect("formats toml");
    let loaded = load_str(&toml_text);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let mut parsed = RenderSettings::default();
    for (name, val) in &loaded.edits {
        let r = field(name).expect("known field");
        (r.set)(&mut parsed, val).expect("valid toml value");
    }
    assert_eq!(parsed.wind, rt.wind);
}

/// `--eye`: the outdoor camera starts at the named point and view in place of the spawn's;
/// unset, the spawn's camera; a wrong count or a pitch past 89 degrees is refused.
#[test]
fn eye_places_the_outdoor_camera() {
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert_eq!(r.eye, None);
    let r = parse_args_from(argv(&[
        "--source",
        "outdoor",
        "--eye",
        "496.0,-648.7,456.7,34.5,-46.2",
    ]))
    .unwrap();
    let cam = crate::setup::outdoor_camera(&r);
    assert_eq!(<[f32; 3]>::from(cam.position), [496.0, -648.7, 456.7]);
    assert_eq!(cam.yaw, 34.5f32.to_radians());
    assert_eq!(cam.pitch, (-46.2f32).to_radians());
    assert!(parse_args_from(argv(&["--eye", "1,2,3,4"])).is_err());
    assert!(parse_args_from(argv(&["--eye", "1,2,3,4,90"])).is_err());
    assert!(parse_args_from(argv(&["--eye", "1,2,x,4,5"])).is_err());
}

/// The default mist is the forest's: with no `--mist`, `--source ruins` starts with no mist,
/// and the sky it carries at 17:20 equals `--aerial on --mist off`'s;
/// `--source outdoor` starts with the dawn mist; `--source ruins --mist dawn` with the dawn mist.
#[test]
fn the_default_mist_is_the_forests() {
    let modes = |a: &[&str]| {
        let mut v = vec!["--time", "17:20"];
        v.extend_from_slice(a);
        parse_args_from(argv(&v)).expect("parses").start_modes(0.0)
    };
    let sky = |m: &crate::hud::Modes| m.media.on(m.clock.sky(crate::outdoor::BASE_Z as f32));
    let ruins = modes(&["--source", "ruins"]);
    assert_eq!(ruins.media.mist, None);
    let given = modes(&["--source", "ruins", "--aerial", "on", "--mist", "off"]);
    assert_eq!(sky(&ruins), sky(&given));
    assert_eq!(sky(&ruins).mist.density_per_km, 0.0);
    let hills = modes(&["--source", "outdoor"]);
    assert_eq!(hills.media.mist, Some(crate::hud::DAWN));
    assert_eq!(
        modes(&["--source", "ruins", "--mist", "dawn"]).media.mist,
        Some(crate::hud::DAWN)
    );
}

/// `--aerial` takes `on|off` or a peak of 1 or more and `--mist` `off|dawn`: `--aerial 0.5`,
/// `--aerial x` and `--mist 30,8` are refused with the usage's words; `--aerial on` resolves to
/// haze 50 (the sky's haze with the sun on the horizon, where the sun leaves the whole pick);
/// the menu's `aerial` entry steps off and on only, the media unchanged.
#[test]
fn the_media_flags_take_their_picks() {
    use svet_render::sky::{Body, Sky};
    let refused = |a: &[&str]| parse_args_from(argv(a)).err();
    assert_eq!(
        refused(&["--aerial", "0.5"]).as_deref(),
        Some("--aerial takes on, off or a peak of 1 or more, not 0.5")
    );
    assert_eq!(
        refused(&["--aerial", "x"]).as_deref(),
        Some("--aerial takes on or off, not x")
    );
    assert_eq!(
        refused(&["--mist", "30,8"]).as_deref(),
        Some("--mist takes off or dawn, not 30,8")
    );
    let args = ["--source", "outdoor", "--sun", "10,180", "--aerial", "on"];
    let mut m = parse_args_from(argv(&args))
        .expect("parses")
        .start_modes(0.0);
    let horizon = Sky::new(Body::sun([1.0, 0.0, 0.0]), Body::moon([-1.0, 0.0, 0.0]));
    assert!(m.aerial);
    assert_eq!(m.media.on(horizon).haze, 50.0);
    let media = m.media;
    let aerial = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "aerial")
        .expect("the entry");
    let steps: Vec<(bool, String)> = (0..4)
        .map(|_| {
            (aerial.flip)(&mut m, 0.0);
            (m.aerial, (aerial.get)(&m))
        })
        .collect();
    let (off, on) = (
        (false, "aerial off".to_owned()),
        (true, "haze x50 at 0.94".to_owned()),
    );
    assert_eq!(steps, [off.clone(), on.clone(), off, on]);
    assert_eq!(m.media, media);
}

/// `--aerial N` turns the aerial perspective on with the haze's peak N times physical: under
/// `--aerial 100` the sky's haze with the sun on the horizon is 100 and the lighting row (the
/// banner's modes line) names `haze x100, ` where the default peak (50) names no haze; the menu's
/// `aerial` entry reads `haze x100 at 0.94` at a 10-degree sun and steps off and back to 100;
/// a later `--aerial on` restores the default peak.
#[test]
fn the_aerial_flag_takes_a_haze_peak() {
    use crate::hud::HudRow;
    use svet_render::sky::{Body, Sky};
    let modes = |a: &[&str]| {
        let mut v = vec!["--source", "outdoor", "--sun", "10,180"];
        v.extend_from_slice(a);
        parse_args_from(argv(&v)).expect("parses").start_modes(0.0)
    };
    let horizon = Sky::new(Body::sun([1.0, 0.0, 0.0]), Body::moon([-1.0, 0.0, 0.0]));
    let mut m = modes(&["--aerial", "off", "--aerial", "100"]);
    assert!(m.aerial);
    assert_eq!(m.media.haze_peak, 100.0);
    assert_eq!(m.media.on(horizon).haze, 100.0);
    let row = m.row(HudRow::Lighting);
    assert!(row.contains("haze x100, "), "{row}");
    assert!(!modes(&[]).row(HudRow::Lighting).contains("haze"));
    let aerial = crate::toggles::TOGGLES
        .iter()
        .find(|t| t.name == "aerial")
        .expect("the entry");
    assert_eq!((aerial.get)(&m), "haze x100 at 0.94");
    (aerial.flip)(&mut m, 0.0);
    assert_eq!((aerial.get)(&m), "aerial off");
    (aerial.flip)(&mut m, 0.0);
    assert_eq!((aerial.get)(&m), "haze x100 at 0.94");
    let back = modes(&["--aerial", "30", "--aerial", "on"]);
    assert_eq!(back.media.haze_peak, 50.0);
    assert_eq!(back.media.on(horizon).haze, 50.0);
}

/// Plan 0145 Phase 6: `--no-record-hold` and `--no-record-sky` are refused, there is no
/// `no record hold` toggle, and a flag off the default is named in the start banner and the
/// queue row in its own words.
#[test]
fn the_no_record_hold_flag_is_refused_and_start_banner_names_flags() {
    use crate::hud::HudRow;
    let r = parse_args_from(argv(&["--source", "outdoor"])).unwrap();
    assert!(
        !r.start_modes(0.0)
            .row(HudRow::Lighting)
            .contains("no record hold")
    );
    assert!(parse_args_from(argv(&["--no-record-sky", "parents"])).is_err());
    assert!(parse_args_from(argv(&["--no-record-hold", "held"])).is_err());
    assert!(parse_args_from(argv(&["--no-record-hold", "seeded"])).is_err());
    assert!(
        !crate::toggles::TOGGLES
            .iter()
            .any(|t| t.name == "no record hold")
    );
    let window = parse_args_from(argv(&[
        "--source",
        "outdoor",
        "--trees",
        "forest",
        "--woods",
        "biomes",
        "--full-first",
        "2",
    ]))
    .unwrap();
    let banner = window
        .start_modes(0.0)
        .banner(0.0)
        .expect("shows at the start");
    let text = banner.replace('\n', ", ") + &window.start_modes(0.0).row(HudRow::Queue);
    for words in ["trees forest", "woods biomes", "full first 2"] {
        assert!(text.contains(words), "{words}: {banner}");
    }
}

/// The streamer's footprint is the near chunks (`--near`, 1 by default) dilated by the light
/// radius (ADR-0104).
#[test]
fn the_footprint_is_near_dilated_by_the_light_radius() {
    use svet_world::stream::Footprint;
    let parse = |v: &[&str]| parse_args_from(argv(v)).expect("parses");
    assert_eq!(parse(&[]).footprint(), Footprint { half: 1, reach: 4 });
    assert_eq!(
        parse(&["--near", "2"]).footprint(),
        Footprint { half: 2, reach: 4 }
    );
}
