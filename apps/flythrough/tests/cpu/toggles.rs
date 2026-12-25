//! The toggle table against the HUD: every toggle's mode shows in the HUD's text grid, in the
//! row the table names. CPU only, no device.

use flythrough::hud::{HudRow, HudStats, Modes};
use flythrough::toggles::{TOGGLES, Toggle};
use svet_render::settings::Lighting;

/// The modes a run starts with (the fly-through's penumbra, `flythrough::DEFAULT_PENUMBRA`, and
/// its far light history), a pan running so `Period` has one to stop, a sky so the clock and
/// the sky rays show, and one dropped light so `5` has one to flag.
fn start() -> Modes {
    let mut m = Modes::new(Lighting::default(), 0.0).with_pan(10.0, 0.0);
    m.sky = true;
    m.far = Some(flythrough::hud::FarRow {
        mode: flythrough::hud::FarMode::On,
        levels: 3,
        limit_m: 1024,
    });
    m.lights
        .drop_at(true, [0.0; 3], [1.0, 0.0, 0.0], None)
        .unwrap();
    m
}

/// The HUD's rows for `modes`, as `HudStats::write_rows` writes them each frame.
fn grid(modes: &Modes) -> Vec<String> {
    let mut stats = HudStats::default();
    modes.write_rows(&mut stats.modes);
    let (mut text, mut colors) = (String::new(), Vec::new());
    stats.write_rows(&mut text, &mut colors);
    assert_eq!(text.lines().count(), colors.len(), "a colour per row");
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
    for name in ["carry", "color", "bounce"] {
        assert_eq!(named(name).press, Press::Menu, "{name}");
        assert_eq!(named(name).row, HudRow::Lights, "{name}");
    }
    for name in ["queue order", "queue angle", "queue withdraw", "full-first"] {
        let t = named(name);
        assert_eq!(t.press, Press::Menu, "{name}");
        assert_eq!(t.row, HudRow::Queue);
        let mut m = start();
        let before = m.row(HudRow::Queue);
        (t.flip)(&mut m, 1.0);
        assert_ne!(m.row(HudRow::Queue), before, "{name} changes the queue row");
    }
}

/// The menu's `voxel color` row (the light's `color` row is another) names the colour layers
/// on: `color: off` on bare modes; `color: speckle + drift 48 m` with no flag (the floor
/// profile's picks); `color: speckle` under `--color-drift off`; `color: drift 24 m + ramp`
/// under `--color-speckle off --color-drift-cell 24 --color-ramp on`, which the HUD's look
/// row then names with the drift's amount (it names none on bare modes); its flip steps the
/// layers' cycle.
#[test]
fn the_color_row_names_its_layers() {
    let color = TOGGLES
        .iter()
        .find(|t| t.name == "voxel color")
        .expect("voxel colour is a toggle");
    let m = start();
    assert_eq!((color.get)(&m), "colour: off");
    assert!(!row_of(&grid(&m), color.row).contains("color"));
    let with = |flags: &[&str]| {
        let args = flythrough::cli::parse_args_from(flags.iter().map(|s| (*s).to_owned()))
            .expect("the colour flags parse");
        let mut m = start();
        m.color = args.render_settings().color;
        m
    };
    let floor = with(&[]);
    assert_eq!((color.get)(&floor), "colour: speckle + drift 48 m");
    assert!(
        row_of(&grid(&floor), color.row).ends_with(", colour: speckle picked + drift 0.5@48 m"),
        "{}",
        row_of(&grid(&floor), color.row)
    );
    let on = with(&["--color-drift", "off"]);
    assert_eq!((color.get)(&on), "colour: speckle");
    // Layer 2 and its arm: the drift with its cell, the ramp.
    let two = with(&[
        "--color-speckle",
        "off",
        "--color-drift-cell",
        "24",
        "--color-ramp",
        "on",
    ]);
    assert_eq!((color.get)(&two), "colour: drift 24 m + ramp");
    assert!(row_of(&grid(&two), color.row).contains("colour: drift 0.5@24 m + ramp"));
    // The menu's flip steps the cycle: off, speckle, drift, ramp, speckle + drift, all three.
    let mut m = start();
    let mut seen = Vec::new();
    for _ in 0..6 {
        (color.flip)(&mut m, 0.0);
        seen.push((color.get)(&m));
    }
    assert_eq!(
        seen,
        [
            "colour: speckle",
            "colour: drift 48 m",
            "colour: ramp",
            "colour: speckle + drift 48 m",
            "colour: speckle + drift 48 m + ramp",
            "colour: off",
        ]
    );
}

/// Two colour rows at the owner's picks: grass-like (speckle 0.05) and stone-like (0.1), the
/// drift at the preset's amount with a hue turn.
fn picked_rows() -> Vec<(u16, svet_render::settings::MaterialColor)> {
    let row = |speckle: f32, hue: f32| svet_render::settings::MaterialColor {
        speckle,
        drift: [hue, flythrough::PRESET_DRIFT_AMOUNT],
        ..Default::default()
    };
    vec![(3, row(0.05, -0.04)), (4, row(0.1, 0.04))]
}

/// The look row names the speckle's amplitude, the drift's amount, its octave and the grain's
/// cells and fade band: the menu's `speckle amount` row steps from the rows' picks
/// (`speckle 0.05-0.1`) through 0.05, 0.1, 0.2 and 0.3 back to the picks, each amplitude on
/// every drawn row; the `drift amount` row steps 0.5, 0.7, 0.3, 0.5, scaling the rows' two
/// drift words; the `drift octave` row turns the second octave (and the drift) on, named
/// `octave 6 m`; the `voxel grain` row turns the grain on and off live, named `grain 4@8-16px`
/// at the defaults and `grain 8@16-20px` under `--color-grain-cells 8 --color-grain-px
/// 10,20` (the low end raised to twice the cells); the `voxel color` row names the grain
/// bare and holds within the menu's room for an entry's words at every layer on.
#[test]
fn the_look_row_names_the_color_amounts_and_the_grain_band() {
    let named = |name: &str| {
        TOGGLES
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} is a toggle"))
    };
    let (amount, drift, octave, grain, color) = (
        named("speckle amount"),
        named("drift amount"),
        named("drift octave"),
        named("voxel grain"),
        named("voxel color"),
    );
    let mut m = start();
    m.color_rows = picked_rows();
    assert_eq!((amount.get)(&m), "speckle 0.05-0.1");
    let drawn = |m: &Modes| -> Vec<f32> {
        flythrough::hud::drawn_rows(m)
            .iter()
            .map(|(_, r)| r.speckle)
            .collect()
    };
    assert_eq!(drawn(&m), [0.05, 0.1], "the picks drawn");
    let mut seen = Vec::new();
    for _ in 0..5 {
        (amount.flip)(&mut m, 0.0);
        let look = row_of(&grid(&m), HudRow::Look).to_owned();
        seen.push(((amount.get)(&m), drawn(&m), look));
    }
    let want: [(&str, [f32; 2]); 5] = [
        ("0.05", [0.05; 2]),
        ("0.1", [0.1; 2]),
        ("0.2", [0.2; 2]),
        ("0.3", [0.3; 2]),
        ("0.05-0.1", [0.05, 0.1]),
    ];
    for ((words, a, look), (w, wa)) in seen.iter().zip(want) {
        assert_eq!(words, &format!("speckle {w}"));
        assert_eq!(a, &wa, "the rows' amplitudes");
        assert!(look.ends_with(&format!(", colour: speckle {w}")), "{look}");
    }
    // The drift's amount: the rows' brightness word set to it, the hue's turn scaled with it.
    assert_eq!((drift.get)(&m), "drift 0.5");
    let mut seen = Vec::new();
    for _ in 0..3 {
        (drift.flip)(&mut m, 0.0);
        let rows = flythrough::hud::drawn_rows(&m);
        seen.push(((drift.get)(&m), rows[0].1.drift, rows[1].1.drift));
    }
    assert_eq!(seen[0].0, "drift 0.7");
    assert_eq!(seen[1].0, "drift 0.3");
    assert_eq!(seen[2].0, "drift 0.5");
    for (words, a, b) in &seen {
        let k: f32 = words["drift ".len()..].parse().expect("a number");
        assert!(
            (a[1] - k).abs() < 1e-6 && (b[1] - k).abs() < 1e-6,
            "{words}"
        );
        let hue = 0.04 * k / flythrough::PRESET_DRIFT_AMOUNT;
        assert!(
            (a[0] + hue).abs() < 1e-6 && (b[0] - hue).abs() < 1e-6,
            "{words}"
        );
    }
    assert!(
        row_of(&grid(&m), HudRow::Look).ends_with(", colour: speckle 0.05-0.1 + drift 0.5@48 m"),
        "{}",
        row_of(&grid(&m), HudRow::Look)
    );
    assert_eq!((octave.get)(&m), "octave off");
    (octave.flip)(&mut m, 0.0);
    assert_eq!((octave.get)(&m), "octave 6 m");
    assert!(m.color.drift_octave && m.color.drift);
    assert!(
        row_of(&grid(&m), HudRow::Look)
            .ends_with(", colour: speckle 0.05-0.1 + drift 0.5@48 m + octave 6 m"),
        "{}",
        row_of(&grid(&m), HudRow::Look)
    );
    (octave.flip)(&mut m, 0.0);
    assert_eq!((octave.get)(&m), "octave off");
    assert!(m.color.drift, "turning the octave off keeps the drift");
    m.color.drift = false;
    assert_eq!((grain.get)(&m), "grain off");
    (grain.flip)(&mut m, 0.0);
    assert_eq!((grain.get)(&m), "grain 4@8-16px");
    assert!(
        row_of(&grid(&m), HudRow::Look).ends_with(", colour: speckle 0.05-0.1 + grain 4@8-16px"),
        "{}",
        row_of(&grid(&m), HudRow::Look)
    );
    assert_eq!((color.get)(&m), "colour: speckle + grain");
    (grain.flip)(&mut m, 0.0);
    assert_eq!((grain.get)(&m), "grain off");
    assert!(row_of(&grid(&m), HudRow::Look).ends_with(", colour: speckle 0.05-0.1"));
    // The band as the flags set it, the low end held at twice the cells.
    let argv = [
        "--color-speckle",
        "off",
        "--color-drift",
        "off",
        "--color-grain",
        "on",
        "--color-grain-cells",
        "8",
        "--color-grain-px",
        "10,20",
    ]
    .map(str::to_owned);
    let args = flythrough::cli::parse_args_from(argv).expect("the grain's flags parse");
    let mut g = start();
    g.color = args.render_settings().color;
    assert_eq!((grain.get)(&g), "grain 8@16-20px");
    assert!(row_of(&grid(&g), HudRow::Look).ends_with(", colour: grain 8@16-20px"));
    // Every layer on, the widest drift cell and the octave: the menu row's words fit an
    // entry's room (the key column, less the selection mark and a gap).
    let mut all = start();
    all.speckle = Some(0.15);
    all.color = svet_render::settings::ColorLayers {
        speckle: true,
        drift: true,
        drift_cell_m: 64.0,
        drift_octave: true,
        ao_ramp: true,
        ..g.color
    };
    let words = (color.get)(&all);
    assert_eq!(words, "colour: speckle + drift 64 m + ramp + grain");
    assert!(words.len() <= flythrough::hud::menu::KEY_COL - 4, "{words}");
}

/// The scene presets hold the owner's picks (Plan 0112 Phase 5): the speckle at 0.05 on the
/// hills' grass and soil and 0.1 on their rock, the cave's rock, ore and shell and every row of
/// the showcase; the drift's brightness amount 0.5 on every row, its hue turned 0.04 of a turn
/// toward the dry yellow (down from the grass's green, up from the soil's and the rock's
/// browns, none for a grey or a blue row); the grain 0.15. With no flag the run draws the floor
/// profile's layers over them, and `--profile rich` adds the AO ramp; the grain is off in both.
#[test]
fn the_presets_hold_the_owners_picks() {
    use flythrough::cli::RunMode;
    use flythrough::{cave, outdoor};
    let rows = |mode, table| -> Vec<(u16, f32, [f32; 2], f32)> {
        flythrough::color_preset(mode, &table)
            .into_iter()
            .map(|(m, r)| (m, r.speckle, r.drift, r.grain))
            .collect()
    };
    let hills = rows(RunMode::Outdoor, flythrough::outdoor_materials());
    assert_eq!(
        hills[..3],
        [
            (outdoor::GRASS, 0.05, [-0.04, 0.5], 0.15),
            (outdoor::SOIL, 0.05, [0.04, 0.5], 0.15),
            (cave::ROCK, 0.1, [0.04, 0.5], 0.15),
        ]
    );
    // The species' rows and the ground rows follow (Plan 0122): every leaf and ground fine,
    // every bark stone.
    let species: Vec<u16> = hills[3..].iter().map(|r| r.0).collect();
    let end = flythrough::outdoor_materials().len() as u16;
    assert_eq!(species, (11..end).collect::<Vec<u16>>());
    for (m, speckle, drift, grain) in &hills[3..] {
        let fine = outdoor::is_leaf(*m) || outdoor::is_ground(*m);
        let want = if fine { 0.05 } else { 0.1 };
        assert_eq!((*speckle, drift[1], *grain), (want, 0.5, 0.15), "row {m}");
    }
    // The cave's default table holds the ore's dim and beacon rows (ids 5 and 6), which
    // follow the rock, the ore and the shell.
    let cave_rows = rows(
        RunMode::Cave,
        flythrough::with_ore_kind_rows(&flythrough::cave_materials()),
    );
    assert_eq!(
        cave_rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        [cave::ROCK, cave::ORE, cave::SHELL, 5, 6]
    );
    assert_eq!(
        rows(RunMode::Cave, flythrough::cave_materials())
            .iter()
            .map(|r| r.0)
            .collect::<Vec<_>>(),
        [cave::ROCK, cave::ORE, cave::SHELL],
        "one kind"
    );
    let hall = rows(RunMode::Showcase, flythrough::showcase_materials());
    assert!(!hall.is_empty());
    for (m, speckle, drift, grain) in cave_rows.iter().chain(&hall) {
        assert_eq!((*speckle, drift[1], *grain), (0.1, 0.5, 0.15), "row {m}");
        assert!(drift[0].abs() == 0.04 || drift[0] == 0.0, "row {m}");
    }
    assert_eq!(flythrough::drift_hue_turn([0.4; 3]), 0.0, "gray");
    assert_eq!(flythrough::drift_hue_turn([0.1, 0.2, 0.8]), 0.0, "blue");
    assert_eq!(
        flythrough::drift_hue_turn([0.8, 0.1, 0.1]),
        0.04,
        "red turns up"
    );
    // The run's layers: the floor's with no flag, the rich profile's ramp on top.
    let layers = |flags: &[&str]| {
        flythrough::cli::parse_args_from(flags.iter().map(|s| (*s).to_owned()))
            .expect("the flags parse")
            .render_settings()
            .color
    };
    let floor = svet_render::RenderSettings::profile(svet_render::Profile::Floor).color;
    assert_eq!(layers(&[]), floor);
    assert!(floor.speckle && floor.drift && !floor.ao_ramp && !floor.grain);
    assert_eq!(floor.drift_cell_m, 48.0);
    let rich = layers(&["--profile", "rich"]);
    assert_eq!(
        rich,
        svet_render::settings::ColorLayers {
            ao_ramp: true,
            ..floor
        }
    );
    let edited = layers(&["--profile", "rich", "--color-drift-octave", "on"]);
    assert!(edited.drift_octave && edited.ao_ramp && !edited.grain);
    let grain = layers(&["--profile", "rich", "--color-grain", "on"]);
    assert!(grain.grain, "the grain stays a setting a flag turns on");
}

/// Plan 0084 Phase 3: `build in stages` and `foundation` live in `Group::Structures` on
/// `HudRow::Structures`, and `next stage`, `reveal`, `demolish` live as menu-only actions in
/// `Group::Structures` with zero CLI flags added.
#[test]
fn staged_structure_toggles_and_actions_live_in_structures_group() {
    use flythrough::hud::menu::Group;
    use flythrough::toggles::{ACTIONS, Act, Press};

    for name in ["build in stages", "foundation"] {
        let t = TOGGLES
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing toggle {name}"));
        assert_eq!(t.group, Group::Structures);
        assert_eq!(t.row, HudRow::Structures);
        assert_eq!(t.press, Press::Menu);
    }
    for (label, act) in [
        ("next stage", Act::NextStage),
        ("reveal", Act::RevealStage),
        ("demolish", Act::DemolishStructure),
    ] {
        let a = ACTIONS
            .iter()
            .find(|a| a.label == label)
            .unwrap_or_else(|| panic!("missing action {label}"));
        assert_eq!(a.group, Group::Structures);
        assert_eq!(a.act, act);
        assert!(a.binds.is_empty(), "{label} is menu-only");
    }
}
