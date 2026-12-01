//! The toggle table against the HUD: every toggle's mode shows in the HUD's text grid, in the
//! row the table names. CPU only, no device.

use flythrough::hud::{HudRow, HudStats, Modes};
use flythrough::toggles::{TOGGLES, Toggle};
use svet_render::{Lighting, LightingResolution};

/// The modes a run starts with (the fly-through's penumbra, `flythrough::DEFAULT_PENUMBRA`), a
/// pan running so `Period` has one to stop, a sky so the clock and the sky rays show, and one
/// dropped light so `5` has one to flag.
fn start() -> Modes {
    let lighting = Lighting {
        penumbra: flythrough::DEFAULT_PENUMBRA,
        ..Lighting::default()
    };
    let mut m = Modes::new(lighting, LightingResolution::Half, 0.0).with_pan(10.0, 0.0);
    m.sky = true;
    m.lights
        .drop_at(true, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    m
}

/// The HUD's rows for `modes`, as `HudStats::write_rows` writes them each frame.
fn grid(modes: &Modes) -> Vec<String> {
    let mut stats = HudStats::default();
    modes.write_rows(&mut stats.modes);
    let (mut text, mut colours) = (String::new(), Vec::new());
    stats.write_rows(&mut text, &mut colours);
    assert_eq!(text.lines().count(), colours.len(), "a colour per row");
    text.lines().map(str::to_owned).collect()
}

/// The HUD row `row` names in `grid`: the one row of the mode block that starts with its
/// prefix, or (the lighting row under a sky, which names the clock first) has it after a
/// comma.
fn row_of(grid: &[String], row: HudRow) -> &str {
    let after_comma = format!(", {}", row.prefix());
    let rows: Vec<&String> = grid
        .iter()
        .filter(|l| l.starts_with(row.prefix()) || l.contains(&after_comma))
        .collect();
    assert_eq!(rows.len(), 1, "{row:?}: {grid:#?}");
    rows[0]
}

/// Flips `t` once on `m` at `now` and asserts that its mode changed and that the HUD's row the
/// table names shows the new mode; returns the new mode's words.
fn flip_and_read(t: &Toggle, m: &mut Modes, now: f64) -> String {
    let before = (t.get)(m);
    (t.flip)(m, now);
    let after = (t.get)(m);
    assert_ne!(before, after, "{}: one press changes the mode", t.name);
    let g = grid(m);
    let row = row_of(&g, t.row);
    assert!(
        row.contains(&after),
        "{}: the {:?} row `{row}` shows `{after}`",
        t.name,
        t.row
    );
    after
}

/// Each toggle of the table, flipped once from the start, changes its mode, and the HUD's
/// grid shows the new mode in the row the table names: `cutaway off` after the cutaway's
/// second press (auto, on, off), `shadow ray off` after `L`, the dig radius a step up.
#[test]
fn every_toggle_shows_its_mode_in_the_hud_grid() {
    for t in TOGGLES {
        flip_and_read(t, &mut start(), 1000.0);
    }
    let named = |name: &str| {
        TOGGLES
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} is a toggle"))
    };
    let mut m = start();
    assert_eq!(flip_and_read(named("cutaway"), &mut m, 1.0), "cutaway on");
    assert_eq!(flip_and_read(named("cutaway"), &mut m, 2.0), "cutaway off");
    assert_eq!(
        flip_and_read(named("shadow ray"), &mut m, 3.0),
        "shadow ray off"
    );
    assert_eq!(
        flip_and_read(named("dig radius"), &mut m, 4.0),
        "dig radius 0.6 m"
    );
    let g = grid(&m);
    assert_eq!(
        row_of(&g, HudRow::Controls),
        "cutaway off, shadow ray off, dig radius 0.6 m"
    );
    for row in HudRow::ALL {
        assert!(
            TOGGLES.iter().any(|t| t.row == row),
            "{row:?} shows a toggle"
        );
    }
}

/// No two inputs share a key: every key and pad button of the toggle table, of the actions
/// (`toggles::ACTIONS`) and of the fixed set (`hud::menu::FIXED_KEYS`) is bound once. `1` to
/// `1`, `4` and `6` are the lights' drop, removal and shot; the lights' carry, colour and
/// bounce and the bake queue's six toggles are the menu's only (no key), each changing its
/// row's words.
#[test]
fn no_two_inputs_share_a_key() {
    use flythrough::hud::menu::FIXED_KEYS;
    use flythrough::toggles::{ACTIONS, Bind, KEY_DROP, KEY_FIRE, KEY_REMOVE, Press};
    use svet_app::KeyCode;
    let mut keys: Vec<Bind> = TOGGLES
        .iter()
        .flat_map(|t| match t.press {
            Press::Key(k, pad) => std::iter::once(Bind::Key(k))
                .chain(pad.map(Bind::Pad))
                .collect(),
            Press::Menu => Vec::new(),
        })
        .collect();
    keys.extend(ACTIONS.iter().flat_map(|a| a.binds.iter().copied()));
    keys.extend(FIXED_KEYS.iter().map(|&k| Bind::Key(k)));
    for (i, k) in keys.iter().enumerate() {
        assert!(!keys[i + 1..].contains(k), "{k:?} is bound twice");
    }
    assert_eq!(
        [KEY_DROP, KEY_REMOVE, KEY_FIRE],
        [KeyCode::Digit1, KeyCode::Digit4, KeyCode::Digit6]
    );
    let named = |name: &str| {
        TOGGLES
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} is a toggle"))
    };
    for name in ["carry", "colour", "bounce"] {
        assert_eq!(named(name).press, Press::Menu, "{name}");
        assert_eq!(named(name).row, HudRow::Lights, "{name}");
    }
    for name in [
        "queue order",
        "queue angle",
        "queue withdraw",
        "bake budget",
        "full-first",
    ] {
        let t = named(name);
        assert_eq!(t.press, Press::Menu, "{name}");
        assert_eq!(t.row, HudRow::Queue);
        let mut m = start();
        let before = m.row(HudRow::Queue);
        (t.flip)(&mut m, 1.0);
        assert_ne!(m.row(HudRow::Queue), before, "{name} changes the queue row");
    }
}

/// The menu's `voxel colour` row (the light's `colour` row is another) names the colour layers on: `colour: off` at the start,
/// `colour: speckle 0.2` under `--colour-speckle on` and `colour: drift 24 m + ramp` under
/// `--colour-drift on --colour-drift-cell 24 --colour-ramp on`, which the HUD's look row then
/// names too (it names none at the start); its flip steps the layers' cycle.
#[test]
fn the_colour_row_names_its_layers() {
    let colour = TOGGLES
        .iter()
        .find(|t| t.name == "voxel colour")
        .expect("voxel colour is a toggle");
    let m = start();
    assert_eq!((colour.get)(&m), "colour: off");
    assert!(!row_of(&grid(&m), colour.row).contains("colour"));
    let argv = ["--colour-speckle", "on"].map(str::to_owned);
    let args = flythrough::cli::parse_args_from(argv).expect("--colour-speckle on parses");
    let mut on = start();
    on.colour = args.render_settings().colour;
    assert_eq!((colour.get)(&on), "colour: speckle 0.2");
    assert!(row_of(&grid(&on), colour.row).contains("colour: speckle 0.2"));
    // Layer 2 and its arm: the drift with its cell, the ramp.
    let argv = [
        "--colour-drift",
        "on",
        "--colour-drift-cell",
        "24",
        "--colour-ramp",
        "on",
    ]
    .map(str::to_owned);
    let args =
        flythrough::cli::parse_args_from(argv).expect("--colour-drift and --colour-ramp parse");
    let mut two = start();
    two.colour = args.render_settings().colour;
    assert_eq!((colour.get)(&two), "colour: drift 24 m + ramp");
    assert!(row_of(&grid(&two), colour.row).contains("colour: drift 24 m + ramp"));
    // The menu's flip steps the cycle: off, speckle, drift, ramp, speckle + drift, all three.
    let mut m = start();
    let mut seen = Vec::new();
    for _ in 0..6 {
        (colour.flip)(&mut m, 0.0);
        seen.push((colour.get)(&m));
    }
    assert_eq!(
        seen,
        [
            "colour: speckle 0.2",
            "colour: drift 32 m",
            "colour: ramp",
            "colour: speckle 0.2 + drift 32 m",
            "colour: speckle 0.2 + drift 32 m + ramp",
            "colour: off",
        ]
    );
}

/// The look row names the speckle's amplitude and the grain's cells and fade band: the menu's
/// `speckle amount` row steps 0.3, 0.1, 0.2 from the default 0.2, turns the speckle on and sets
/// the amplitude on every colour row; the `voxel grain` row turns the grain on and off live,
/// named `grain 4@8-16px` at the defaults and `grain 8@16-20px` under `--colour-grain-cells 8
/// --colour-grain-px 10,20` (the low end raised to twice the cells); the `voxel colour` row
/// names the grain bare and holds within the menu's room for an entry's words at every layer
/// on.
#[test]
fn the_look_row_names_the_speckle_amount_and_the_grain_band() {
    let named = |name: &str| {
        TOGGLES
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} is a toggle"))
    };
    let (amount, grain, colour) = (
        named("speckle amount"),
        named("voxel grain"),
        named("voxel colour"),
    );
    let mut m = start();
    m.colour_rows = vec![(
        3,
        svet_render::MaterialColour {
            speckle: 0.2,
            ..Default::default()
        },
    )];
    assert_eq!((amount.get)(&m), "speckle 0.2");
    let mut seen = Vec::new();
    for _ in 0..3 {
        (amount.flip)(&mut m, 0.0);
        let look = row_of(&grid(&m), HudRow::Look).to_owned();
        seen.push(((amount.get)(&m), m.colour_rows[0].1.speckle, look));
    }
    let want = [("0.3", 0.3), ("0.1", 0.1), ("0.2", 0.2)];
    for ((words, a, look), (w, wa)) in seen.iter().zip(want) {
        assert_eq!(words, &format!("speckle {w}"));
        assert_eq!(*a, wa, "the row's amplitude");
        assert!(look.ends_with(&format!(", colour: speckle {w}")), "{look}");
    }
    assert_eq!((grain.get)(&m), "grain off");
    (grain.flip)(&mut m, 0.0);
    assert_eq!((grain.get)(&m), "grain 4@8-16px");
    assert!(
        row_of(&grid(&m), HudRow::Look).ends_with(", colour: speckle 0.2 + grain 4@8-16px"),
        "{}",
        row_of(&grid(&m), HudRow::Look)
    );
    assert_eq!((colour.get)(&m), "colour: speckle 0.2 + grain");
    (grain.flip)(&mut m, 0.0);
    assert_eq!((grain.get)(&m), "grain off");
    assert!(row_of(&grid(&m), HudRow::Look).ends_with(", colour: speckle 0.2"));
    // The band as the flags set it, the low end held at twice the cells.
    let argv = [
        "--colour-grain",
        "on",
        "--colour-grain-cells",
        "8",
        "--colour-grain-px",
        "10,20",
    ]
    .map(str::to_owned);
    let args = flythrough::cli::parse_args_from(argv).expect("the grain's flags parse");
    let mut g = start();
    g.colour = args.render_settings().colour;
    assert_eq!((grain.get)(&g), "grain 8@16-20px");
    assert!(row_of(&grid(&g), HudRow::Look).ends_with(", colour: grain 8@16-20px"));
    // Every layer on, the widest drift cell and a two-place amplitude: the menu row's words
    // fit an entry's room (the key column, less the selection mark and a gap).
    let mut all = start();
    all.speckle = 0.15;
    all.colour = svet_render::ColourLayers {
        speckle: true,
        drift: true,
        drift_cell_m: 64.0,
        ao_ramp: true,
        ..g.colour
    };
    let words = (colour.get)(&all);
    assert_eq!(words, "colour: speckle 0.15 + drift 64 m + ramp + grain");
    assert!(words.len() <= flythrough::hud::menu::KEY_COL - 4, "{words}");
}
