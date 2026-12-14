//! The modes' tests: the banner's and the HUD's words for each mode and key.

use super::*;
use crate::toggles::Press;

/// The `lights` row and the banner name the testbed's lights: the count with the headlamp
/// counted while it is on, carry, the lights in flight and those over the cap; `1` on a
/// full list is refused with `FULL_LINE`, which names Plan 0058.
/// `3` names the picked colour in the banner and the `lights` row, and the newest light
/// takes it; `4` removes the newest and the banner names the count.
#[test]
fn the_banner_and_hud_name_the_color_and_the_removal() {
    use crate::toggles::{KEY_REMOVE, TOGGLES};
    let lamp_off = svet_render::settings::Lighting {
        lamp: false,
        ..svet_render::settings::Lighting::default()
    };
    let mut m = Modes::new(lamp_off, 0.0);
    for _ in 0..3 {
        m.lights
            .drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
            .unwrap();
    }
    let color = TOGGLES.iter().find(|t| t.name == "color").unwrap();
    assert_eq!(color.press, Press::Menu);
    (color.flip)(&mut m, 10.0);
    assert!(m.banner(10.0).unwrap().lines().any(|l| l == "colour warm"));
    (color.flip)(&mut m, 20.0);
    assert!(m.banner(20.0).unwrap().lines().any(|l| l == "colour red"));
    assert!(m.row(HudRow::Lights).ends_with("colour red"));
    assert_eq!(m.lights.lights[2].light.color, [1.0, 0.0, 0.0]);
    assert_eq!(m.lights.lights[1].light.color, [1.0; 3]);
    m.lights
        .drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    m.lights
        .fire(false, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    assert_eq!(m.lights.lights[3].light.color, [1.0, 0.0, 0.0]);
    assert_eq!(m.lights.lights[4].light.color, [1.0, 0.0, 0.0]);
    // `4` on the three: `run::keys` removes the newest and shows the count.
    assert_eq!(KEY_REMOVE, svet_app::KeyCode::Digit4);
    m.lights.lights.truncate(3);
    m.lights.remove_newest();
    m.show_lights(m.lights.count_words(false, m.light_cap), 30.0);
    assert!(m.banner(30.0).unwrap().lines().any(|l| l == "lights 2/16"));
}

/// `5` flips the newest light's bounce flag: the banner reads `bounce on`, then `bounce
/// off`, and the `lights` row marks each flagged light `*`.
#[test]
fn the_banner_and_hud_name_the_bounce_flag() {
    use crate::toggles::TOGGLES;
    let lamp_off = svet_render::settings::Lighting {
        lamp: false,
        ..svet_render::settings::Lighting::default()
    };
    let mut m = Modes::new(lamp_off, 0.0);
    for _ in 0..2 {
        m.lights
            .drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
            .unwrap();
    }
    let bounce = TOGGLES.iter().find(|t| t.name == "bounce").unwrap();
    assert_eq!(bounce.press, Press::Menu);
    (bounce.flip)(&mut m, 10.0);
    assert!(m.banner(10.0).unwrap().lines().any(|l| l == "bounce on"));
    assert_eq!(
        m.row(HudRow::Lights),
        "lights 2/16 bounce * over 0 colour white"
    );
    assert_eq!(
        m.lights.lights[1].light.flags & svet_render::Light::BOUNCE,
        svet_render::Light::BOUNCE
    );
    (bounce.flip)(&mut m, 20.0);
    assert!(m.banner(20.0).unwrap().lines().any(|l| l == "bounce off"));
    assert_eq!(m.row(HudRow::Lights), "lights 2/16 over 0 colour white");
}

/// `F4` steps the a-trous iterations 4, 2, 1 and back, in the lighting row's `filter <n>`
/// and the banner; with the filter off the row reads `filter off`.
#[test]
fn f4_steps_the_filters_iterations() {
    use crate::toggles::TOGGLES;
    let mut m = Modes::new(svet_render::settings::Lighting::default(), 0.0);
    let f4 = TOGGLES
        .iter()
        .find(|t| t.name == "filter iterations")
        .unwrap();
    assert_eq!(f4.row, HudRow::Lighting);
    assert_eq!((f4.get)(&m), "filter 4");
    for (i, want) in ["filter 2", "filter 1", "filter 4"].into_iter().enumerate() {
        let now = 10.0 * (i + 1) as f64;
        (f4.flip)(&mut m, now);
        assert_eq!((f4.get)(&m), want);
        assert!(m.line().contains(&format!(", {want}, ")), "{}", m.line());
        assert!(m.banner(now).unwrap().contains(want));
    }
    m.lighting.filter = false;
    assert_eq!((f4.get)(&m), "filter off");
}

#[test]
fn the_banner_and_hud_name_the_lights() {
    use crate::lights::{FULL_LINE, TestLights};
    use crate::toggles::TOGGLES;
    let lamp_off = svet_render::settings::Lighting {
        lamp: false,
        ..svet_render::settings::Lighting::default()
    };
    let mut m = Modes::new(lamp_off, 0.0);
    for _ in 0..3 {
        m.lights
            .drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
            .unwrap();
    }
    let carry = TOGGLES.iter().find(|t| t.name == "carry").unwrap();
    (carry.flip)(&mut m, 10.0);
    assert_eq!(
        m.row(HudRow::Lights),
        "lights 3/16 carry over 0 colour white"
    );
    assert!(m.banner(10.0).unwrap().lines().any(|l| l == "carry on"));
    m.lighting.lamp = true;
    assert!(m.row(HudRow::Lights).starts_with("lights 4/16"));
    m.lighting.lamp = false;
    (carry.flip)(&mut m, 20.0);
    assert!(m.banner(20.0).unwrap().lines().any(|l| l == "carry off"));
    // The drop key's banner, as `run::keys` shows it.
    m.show_lights(m.lights.count_words(false, m.light_cap), 30.0);
    assert!(m.banner(30.0).unwrap().lines().any(|l| l == "lights 3/16"));
    // Two lights, one in flight.
    let mut f = Modes::new(lamp_off, 0.0);
    f.lights
        .drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    f.lights
        .fire(false, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    assert_eq!(
        f.row(HudRow::Lights),
        "lights 2/16 fly 1 over 0 colour white"
    );
    f.show_lights(
        format!("fire, {}", f.lights.count_words(false, f.light_cap)),
        40.0,
    );
    let b = f.banner(40.0).unwrap();
    assert!(b.contains("fire") && b.contains("lights 2/16"), "{b}");
    // A full list refuses a drop and a shot with `FULL_LINE`.
    let mut full = TestLights::default();
    for _ in 0..16 {
        full.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None)
            .unwrap();
    }
    assert_eq!(
        full.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None),
        Err(FULL_LINE)
    );
    assert_eq!(
        full.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None),
        Err(FULL_LINE)
    );
    assert!(FULL_LINE.contains("0058"));
    // Over the cap: sixteen lights with the lamp switched on.
    let mut over = Modes::new(lamp_off, 0.0).with_lights(full);
    over.lighting.lamp = true;
    assert_eq!(over.row(HudRow::Lights), "lights 16/16 over 1 colour white");
    // `--lights 3` parses.
    let a = crate::cli::parse_args_from(["--lights", "3"].map(String::from)).unwrap();
    assert_eq!(a.light.lights, 3);
}

/// `parts` joined by `, ` into rows of at most [`BANNER_COLS`] characters where they fit,
/// row by row: the reference [`wrap_from`] is held to.
fn wrap(parts: &[&str]) -> Vec<String> {
    let mut rows = Vec::new();
    let mut row = String::new();
    for part in parts {
        if !row.is_empty() && row.len() + 2 + part.len() > BANNER_COLS {
            rows.push(std::mem::take(&mut row));
        }
        if !row.is_empty() {
            row.push_str(", ");
        }
        row.push_str(part);
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// Wrapping in place after a prefix gives the reference's rows, for parts that fill a row
/// exactly, overrun it by one, a part longer than a row, and one part alone.
#[test]
fn wrapping_in_place_matches_the_row_by_row_wrap() {
    let exact = "x".repeat(BANNER_COLS - 4);
    let long = "y".repeat(BANNER_COLS + 5);
    let cases: [Vec<&str>; 5] = [
        vec![
            "store read face",
            "shadow walk coarse",
            "history edits",
            "lamp on",
        ],
        vec![&exact, "ab", "c"],
        vec![&exact, "abc", "d"],
        vec!["a", &long, "b", "c"],
        vec!["alone"],
    ];
    for parts in cases {
        let mut out = "prefix\n".to_owned();
        let from = out.len();
        out.push_str(&parts.join(", "));
        wrap_from(&mut out, from);
        assert_eq!(out[from..], wrap(&parts).join("\n"), "{parts:?}");
        assert_eq!(&out[..from], "prefix\n");
    }
}

/// Each of `F3`, `F5` to `F8`, `M`, `Comma`, `Semicolon`, `Delete` and `Insert` changes the banner's text to the new mode; the banner is
/// empty 3 s after the last change and shows again on the next one.
#[test]
fn the_banner_names_each_change_and_fades_after_three_seconds() {
    let mut m = Modes::new(
        svet_render::settings::Lighting {
            light_history_far: true,
            ..svet_render::settings::Lighting::default()
        },
        0.0,
    );
    let start = m.banner(0.0).expect("the banner shows at the start");
    assert_eq!(
        start,
        "store read face, weights normal\nshadow walk coarse, history edits\nlamp on 3500 K\nlamp bounce off at 64 rays 1/8, filter 4\nyoung luma, entity light world\nore pulse off, exposure manual +0.00 EV"
    );
    assert!(start.lines().all(|l| l.len() <= BANNER_COLS));
    let mut t = 1000.0;
    let mut last = start;
    for (key, word) in [
        (ModeKey::ShadowWalk, "shadow walk full"),
        (ModeKey::History, "history gradient"),
        (ModeKey::Lamp, "lamp off"),
        (ModeKey::LampBounce, "lamp bounce on"),
        (ModeKey::Pulse, "ore pulse on"),
        (ModeKey::StoreRead, "store read normal"),
        (ModeKey::LightWeights, "weights face"),
        (ModeKey::StoreRead, "store read face"),
        (ModeKey::LightWeights, "weights normal"),
        (ModeKey::YoungFilter, "young edges"),
        (ModeKey::YoungFilter, "young luma"),
        (ModeKey::EntityLight, "entity light own"),
        (ModeKey::EntityLight, "entity light world"),
    ] {
        m.press(key, t);
        let now = m.banner(t).expect("a change shows the banner");
        assert_ne!(now, last, "{key:?} changes the text");
        assert!(now.contains(word), "{key:?}: {now}");
        last = now;
        t += 500.0;
    }
    let changed = t - 500.0;
    assert!(m.banner(changed + BANNER_MS - 1.0).is_some());
    assert_eq!(
        m.banner(changed + BANNER_MS),
        None,
        "empty 3 s after the last change"
    );
    // `Q` from the default auto eye: auto symmetric, then manual holding the read-back's
    // exposure, then auto eye again, each with its EV.
    let mut q = Modes::new(
        svet_render::settings::Lighting {
            exposure: svet_render::exposure::Exposure::Auto(
                svet_render::exposure::AutoExposure::eye(),
            ),
            ..svet_render::settings::Lighting::default()
        },
        0.0,
    );
    q.set_readout(Some(svet_render::exposure::ExposureReadout {
        exposure: 11.52,
        adapted_log2: -6.0,
        metered_log2: -6.0,
        frame: 9,
        held: false,
        sky_share: 0.0,
    }));
    assert!(
        q.banner(0.0)
            .unwrap()
            .contains("exposure auto eye +3.53 EV")
    );
    for (i, want) in [
        "exposure auto symmetric +3.53 EV",
        "exposure manual +3.53 EV",
        "exposure auto eye +3.53 EV",
    ]
    .into_iter()
    .enumerate()
    {
        let at = 100.0 * (i + 1) as f64;
        q.press(ModeKey::Exposure, at);
        let b = q.banner(at).expect("a change shows the banner");
        assert!(b.contains(want), "{b}");
        assert!(b.lines().all(|l| l.len() <= BANNER_COLS), "{b}");
    }
    assert_eq!(
        q.exposure_row().to_string(),
        "exposure auto eye +3.53 EV  strength 0.50  scene -6.0 EV  settles +1.76 EV  ceiling +4.00 EV"
    );
    m.press(ModeKey::Lamp, changed + 10_000.0);
    let again = m
        .banner(changed + 10_000.0)
        .expect("the next change shows it again");
    assert!(again.contains("lamp on"), "{again}");
}

/// `N` names each preset in turn on the banner's first row, then the far normal.
#[test]
fn the_banner_names_each_look_preset() {
    use crate::LookPreset;
    let mut m = Modes::new(svet_render::settings::Lighting::default(), 0.0);
    let lighting = m.banner(0.0).expect("the banner shows at the start");
    let mut preset = LookPreset::FACE;
    let mut t = 5000.0;
    let mut names = Vec::new();
    for _ in 0..LookPreset::ALL.len() {
        preset = preset.next();
        m.show_look(&preset, [0.0; 2], t);
        let b = m.banner(t).expect("a press shows the banner");
        assert_eq!(
            b,
            format!("look {}, far normal off\n{lighting}", preset.name)
        );
        assert!(b.lines().count() <= BANNER_ROWS && b.lines().all(|l| l.len() <= BANNER_COLS));
        assert_eq!(m.banner(t + BANNER_MS), None);
        names.push(preset.name);
        t += BANNER_MS;
    }
    assert_eq!(names, ["trilinear8", "gradient27", "face"]);
    assert_eq!(LookPreset::GRADIENT27.next(), LookPreset::FACE);
    let first = m.banner(t - BANNER_MS).unwrap();
    assert!(first.starts_with("look face, far normal off\n"), "{first}");
    m.show_look(&LookPreset::FACE, [2.0, 6.0], t);
    assert!(
        m.banner(t)
            .unwrap()
            .starts_with("look face, far normal 2..6\n"),
        "the knob's setting shows"
    );
    m.show_look(&LookPreset::GRADIENT27, [2.0, 6.0], t);
    assert!(
        m.banner(t)
            .unwrap()
            .starts_with("look gradient27, far normal off\n"),
        "a mode that does not read the far normal does not name it"
    );
}

/// `F9`'s view shows on the banner after the look's words, `view cracks`, from the press
/// for `BANNER_MS`; the shaded view adds nothing.
#[test]
fn the_banner_names_the_view() {
    use svet_render::settings::ViewMode;
    let mut m = Modes::new(svet_render::settings::Lighting::default(), 0.0);
    let lighting = m.banner(0.0).expect("the banner shows at the start");
    m.show_look(&crate::LookPreset::TRILINEAR8, [0.0; 2], 0.0);
    m.show_view(ViewMode::Cracks, 5000.0);
    assert_eq!(
        m.banner(5000.0).as_deref(),
        Some(
            format!(
                "{}\n{lighting}",
                wrap(&["look trilinear8", "far normal off", "view cracks"]).join("\n")
            )
            .as_str()
        )
    );
    assert_eq!(m.banner(5000.0 + BANNER_MS), None);
    m.show_view(ViewMode::Shaded, 9000.0);
    assert_eq!(
        m.banner(9000.0).as_deref(),
        Some(format!("look trilinear8, far normal off\n{lighting}").as_str())
    );
}

/// The debug page's diagnosis switches: each is menu only, its row reads its mode (`penumbra
/// approach`, `filter off`), and a flip shows the banner again with the switch's words on
/// the lighting line, which name it while it is off its default and not after the flip back.
/// All off is the start: no hook and no freeze, the default penumbra and sky normal.
#[test]
fn the_diagnosis_switches_name_their_mode_in_the_banner() {
    use crate::toggles::TOGGLES;
    let mut m = Modes::new(
        svet_render::settings::Lighting {
            penumbra: crate::DEFAULT_PENUMBRA,
            ..svet_render::settings::Lighting::default()
        },
        0.0,
    );
    m.sky = true;
    let start = m.clone();
    assert_eq!(start.diag, Diag::default());
    let line = |m: &Modes, t: f64| m.banner(t).map(|b| b.replace('\n', ", "));
    let mut t = 10_000.0;
    for (name, row, word) in [
        ("penumbra", "penumbra approach", "penumbra approach, "),
        ("sky normal", "sky normal face", "sky normal face, "),
        ("filter", "filter off", "filter off"),
        ("key jitter", "key jitter off", "key jitter off, "),
        ("stair rules", "stair rules off", "stair rules off, "),
        ("queue freeze", "queue freeze on", "queue freeze on, "),
    ] {
        let tog = TOGGLES.iter().find(|x| x.name == name).unwrap();
        assert_eq!(tog.press, Press::Menu, "{name}");
        assert_eq!(line(&m, t), None, "{name}: the banner has faded");
        (tog.flip)(&mut m, t);
        assert_eq!((tog.get)(&m), row);
        let shown = line(&m, t).expect("a flip shows the banner");
        assert!(shown.contains(word), "{name}: {shown}");
        assert!(
            m.row(HudRow::Lighting)
                .contains(word.trim_end_matches(", "))
        );
        (tog.flip)(&mut m, t + BANNER_MS);
        let back = line(&m, t + BANNER_MS).expect("a flip shows the banner");
        assert!(!back.contains(word), "{name}: {back}");
        t += 2.0 * BANNER_MS;
    }
    assert_eq!(m.diag, start.diag);
    assert_eq!(m.lighting, start.lighting);
}

/// `--light-hooks` seeds the hooks the frame takes from the modes each frame, and the line
/// names the set ones in the flag's words: `light hooks keyoff+skyalways`; none, no words.
#[test]
fn the_light_hooks_flag_seeds_the_modes_and_the_line_names_them() {
    let parse = |a: &[&str]| crate::cli::parse_args_from(crate::test_support::argv(a));
    let none = parse(&[]).expect("parses").start_modes(0.0);
    let mut words = String::new();
    none.write_diag(&mut words);
    assert!(!words.contains("light hooks"), "{words}");
    let a = parse(&["--light-hooks", "skyalways,keyoff"]).expect("parses");
    let m = a.start_modes(0.0);
    assert!(m.diag.hooks.key_off && m.diag.hooks.sky_ray_always);
    let mut words = String::new();
    m.write_diag(&mut words);
    assert!(words.contains("light hooks keyoff+skyalways, "), "{words}");
    // The far-read build's band arm (Plan 0142): `bandvoxel` seeds the hook the `band` entry
    // flips, and the lighting row names it.
    #[cfg(feature = "far-read")]
    {
        let m = parse(&["--light-hooks", "bandvoxel"])
            .expect("parses")
            .start_modes(0.0);
        assert!(m.diag.hooks.band_voxel);
        assert!(m.row(HudRow::Lighting).contains("band voxel, "));
    }
}

/// The far-read build's band arm (Plan 0142 Phase 1): the menu's `band` entry reads `band
/// cells` at the start and flips to `band voxel`, which the lighting row then names, and back.
#[cfg(feature = "far-read")]
#[test]
fn the_lighting_row_names_the_band_arm_and_its_entry_flips_it() {
    use crate::toggles::TOGGLES;
    let mut m = Modes::new(svet_render::settings::Lighting::default(), 0.0);
    let tog = TOGGLES
        .iter()
        .find(|x| x.name == "band")
        .expect("a band entry");
    assert_eq!(tog.press, Press::Menu);
    assert_eq!((tog.get)(&m), "band cells");
    assert!(!m.row(HudRow::Lighting).contains("band "));
    (tog.flip)(&mut m, 1000.0);
    assert!(m.diag.hooks.band_voxel);
    assert_eq!((tog.get)(&m), "band voxel");
    assert!(m.row(HudRow::Lighting).contains("band voxel, "));
    (tog.flip)(&mut m, 2000.0);
    assert_eq!((tog.get)(&m), "band cells");
    assert!(!m.row(HudRow::Lighting).contains("band "));
}

/// Plan 0142 Phase 2's arms in the far-read build: `keypass` seeds the hook the menu's `key
/// mean` entry flips and the lighting row names; `noreactive` sets FSR 2's `reactive_light` to 0.
#[cfg(feature = "far-read")]
#[test]
fn the_key_mean_entry_and_the_reactive_arm_seed_phase_2s_arms() {
    use crate::toggles::TOGGLES;
    let parse = |a: &[&str]| crate::cli::parse_args_from(crate::test_support::argv(a));
    let mut m = parse(&["--light-hooks", "keypass"])
        .expect("parses")
        .start_modes(0.0);
    assert!(m.diag.hooks.key_pass);
    assert!(m.row(HudRow::Lighting).contains("key mean off, "));
    let tog = TOGGLES
        .iter()
        .find(|x| x.name == "key mean")
        .expect("an entry");
    assert_eq!((tog.get)(&m), "key mean off");
    (tog.flip)(&mut m, 1000.0);
    assert_eq!((tog.get)(&m), "key mean on");
    assert!(!m.row(HudRow::Lighting).contains("key mean"));
    let reactive = |a: &[&str]| {
        let (kind, _) = parse(a)
            .expect("parses")
            .upscaler_settings(crate::hud::UpscalerMode::Fsr2);
        match kind {
            svet_render::settings::UpscalerKind::Fsr2(s) => s.reactive_light,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(reactive(&["--light-hooks", "noreactive"]), 0.0);
    assert_eq!(reactive(&[]), 1.0);
}
