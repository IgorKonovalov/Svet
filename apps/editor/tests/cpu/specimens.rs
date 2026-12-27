//! CPU unit tests for `svet-editor`'s protocol-driven `Tab::Specimens` dock tab
//! (ADR-0141, Plan 0199 Phase 2).

use svet_editor::line::{KnobKind, Line, parse};
use svet_editor::link::Link;
use svet_editor::ui::Model;
use svet_editor::ui::bottom::Tab;
use svet_editor::ui::specimens::SpecimensState;

#[cfg(feature = "flythrough")]
struct FlySinkLink {
    session: flythrough::inspect::Session,
    sink: flythrough::inspect::Sink,
}

#[cfg(feature = "flythrough")]
impl FlySinkLink {
    fn new() -> Self {
        Self {
            session: flythrough::inspect::Session::default(),
            sink: flythrough::inspect::Sink::new(
                flythrough::hud::Modes::new(Default::default(), 0.0),
                flythrough::hud::menu::RunView::default(),
            ),
        }
    }
}

#[cfg(feature = "flythrough")]
impl Link for FlySinkLink {
    fn send(&mut self, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.session.handle(line, &mut self.sink, &mut out);
        out
    }
}

#[test]
fn line_parser_decodes_specimen_knob_and_stat_rows() {
    assert_eq!(
        parse("specimen\toak\tbroadleaf\tOak"),
        Line::Specimen(svet_editor::line::SpecimenRow {
            id: "oak".to_owned(),
            category: "broadleaf".to_owned(),
            label: "Oak".to_owned(),
        })
    );
    assert_eq!(
        parse("knob\theight\tint\t170\t10..560"),
        Line::Knob(svet_editor::line::KnobRow {
            key: "height".to_owned(),
            value: "170".to_owned(),
            kind: KnobKind::Int { min: 10, max: 560 },
        })
    );
    assert_eq!(
        parse("knob\thabit\tenum\tnatural\tnatural|sapling|ancient"),
        Line::Knob(svet_editor::line::KnobRow {
            key: "habit".to_owned(),
            value: "natural".to_owned(),
            kind: KnobKind::Enum(vec![
                "natural".to_owned(),
                "sapling".to_owned(),
                "ancient".to_owned(),
            ]),
        })
    );
    assert_eq!(
        parse("stat\tvoxels\t12345"),
        Line::Stat(svet_editor::line::StatRow {
            key: "voxels".to_owned(),
            value: "12345".to_owned(),
        })
    );
}

#[cfg(feature = "flythrough")]
#[test]
fn specimens_tab_drives_list_load_scrub_habit_and_reset_over_protocol() {
    let mut link = FlySinkLink::new();
    let mut model = Model::default();
    model.bottom.tab = Tab::Specimens;

    // 1. Opening the tab with an empty catalog emits `specimen\tlist`.
    let ctx = egui::Context::default();
    let mut sent = Vec::new();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::Panel::bottom("dock").show(ui, |ui| {
            sent = model.draw_dock(ui);
        });
    });
    out.textures_delta.clear();
    assert_eq!(sent, vec!["specimen\tlist"]);
    for cmd in &sent {
        model.send(cmd, &mut link);
    }
    assert!(model.specimens.catalog.len() >= 18);
    assert!(model.specimens.categories().len() >= 4);

    // Search & category filter work dynamically from host-sent rows.
    model.specimens.search = "coral".to_owned();
    let filtered = model.specimens.filtered_catalog();
    assert!(!filtered.is_empty());
    assert!(
        filtered
            .iter()
            .all(|r| r.id.contains("coral") || r.category == "coral")
    );
    model.specimens.search.clear();

    // 2. Load a preset, capture baseline stats & prefab_id.
    let load_cmd = SpecimensState::load_command("oak");
    assert_eq!(load_cmd, "specimen\tload\toak");
    model.send(&load_cmd, &mut link);
    assert_eq!(model.specimens.active_id.as_deref(), Some("oak"));
    assert_eq!(model.specimens.knobs.len(), 11);
    let base_id = model
        .specimens
        .stat("prefab_id")
        .expect("prefab_id stat")
        .to_owned();
    let base_voxels = model
        .specimens
        .stat("voxels")
        .expect("voxels stat")
        .to_owned();

    // 3. Scrubbing a numeric knob emits `specimen\tset` and refreshes stats.
    let scrub_cmd = SpecimensState::set_command("height", "96");
    assert_eq!(scrub_cmd, "specimen\tset\theight\t96");
    model.send(&scrub_cmd, &mut link);
    assert_eq!(model.specimens.knob("height"), Some("96"));
    assert_ne!(
        model.specimens.stat("prefab_id").unwrap_or(""),
        base_id.as_str()
    );
    assert_ne!(
        model.specimens.stat("voxels").unwrap_or(""),
        base_voxels.as_str()
    );

    // 4. Switching `habit` emits `specimen\tset\thabit\t...` and updates stats.
    let habit_cmd = SpecimensState::set_command("habit", "dead-snag");
    assert_eq!(habit_cmd, "specimen\tset\thabit\tdead-snag");
    model.send(&habit_cmd, &mut link);
    assert_eq!(model.specimens.knob("habit"), Some("dead-snag"));
    let snag_voxels: u64 = model
        .specimens
        .stat("voxels")
        .expect("snag voxels")
        .parse()
        .expect("u64");
    assert!(snag_voxels > 0);

    // 5. Reset restores exact preset `Prefab::id` and baseline stats.
    let reset_cmd = SpecimensState::reset_command();
    assert_eq!(reset_cmd, "specimen\treset");
    model.send(&reset_cmd, &mut link);
    assert_eq!(model.specimens.stat("prefab_id"), Some(base_id.as_str()));
    assert_eq!(model.specimens.knob("habit"), Some("natural"));

    // 6. Switching studio layout emits `specimen\tlayout\t...` and updates `model.specimens.view`.
    let lc_cmd = SpecimensState::view_command("lifecycle");
    assert_eq!(lc_cmd, "specimen\tlayout\tlifecycle");
    model.send(&lc_cmd, &mut link);
    assert_eq!(model.specimens.view, "lifecycle");
    let gal_cmd = SpecimensState::view_command("gallery");
    model.send(&gal_cmd, &mut link);
    assert_eq!(model.specimens.view, "gallery");
    model.send(&SpecimensState::view_command("single"), &mut link);
    assert_eq!(model.specimens.view, "single");

    // 7. Drawing the populated `Specimens` dock tab completes cleanly with dropdown, stages,
    //    sliders & stats.
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::Panel::bottom("dock").show(ui, |ui| {
            let _ = model.draw_dock(ui);
        });
    });
    out.textures_delta.clear();
}

/// Plan 0199 Phase 5: `svet-editor` auto-focuses `Tab::Specimens` and hides the creative belt by
/// default on `--source specimens`, shows the belt by default on standard worlds, and live-toggles
/// `belt_visible` / `belt_rect()` cleanly.
#[cfg(feature = "flythrough")]
#[test]
fn specimens_launch_auto_opens_tab_hides_belt_and_toggles_live() {
    use svet_editor::app::{Editor, Layout};

    let spec_args =
        flythrough::cli::parse_args_from(["--source", "specimens"].map(String::from).to_vec())
            .expect("parses specimens");
    let spec_fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), spec_args).expect("spec fly");
    let spec_ed = Editor::with_layout(spec_fly, Layout::default());
    assert_eq!(
        spec_ed.model().bottom.tab,
        Tab::Specimens,
        "svet-editor --source specimens must auto-focus Tab::Specimens"
    );
    assert!(
        !spec_ed.belt_visible(),
        "svet-editor --source specimens must hide creative belt by default"
    );

    // On a standard bounded world, the belt defaults visible and toggles live.
    let std_args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("parses level");
    let mut app =
        flythrough::setup::flythrough(flythrough::app::start_clock(), std_args).expect("std fly");
    app.start_cpu_run().expect("starts cpu run");
    let mut ed = Editor::with_layout(app, Layout::default());
    assert_eq!(ed.model().bottom.tab, Tab::Project);
    assert!(ed.belt_visible());

    let raw = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        ..Default::default()
    };
    ed.step_ui_cpu(raw(), [1280, 720], 0.016);
    ed.step_ui_cpu(raw(), [1280, 720], 0.016);
    assert!(
        ed.belt_rect().is_some(),
        "creative belt must render on standard world by default"
    );

    ed.set_belt_visible(false);
    assert!(!ed.belt_visible());
    ed.step_ui_cpu(raw(), [1280, 720], 0.016);
    assert!(
        ed.belt_rect().is_none(),
        "hiding creative belt must suppress belt_rect live"
    );

    ed.set_belt_visible(true);
    assert!(ed.belt_visible());
    ed.step_ui_cpu(raw(), [1280, 720], 0.016);
    assert!(
        ed.belt_rect().is_some(),
        "showing creative belt must restore belt_rect live"
    );
}

/// Plan 0199 Phase 5: inline sun / time-of-day bar in `Tab::Specimens` emits `set\ttime\tHH:00`
/// over the inspect protocol using `Roles::time_entry` (zero host entry literals in editor src)
/// and stays synced with the host clock across Dawn / Noon / Golden / Night presets.
#[cfg(feature = "flythrough")]
#[test]
fn specimens_tab_inline_sun_bar_controls_host_time_of_day() {
    use svet_editor::ui::specimens::SUN_PRESETS;

    assert_eq!(SpecimensState::parse_hour("time 12:00"), Some(12));
    assert_eq!(SpecimensState::parse_hour("time 06:30"), Some(6));
    assert_eq!(SpecimensState::parse_hour("sun 10/180 fixed"), None);
    assert_eq!(SpecimensState::time_command("time", 6), "set\ttime\t06:00");
    assert_eq!(SpecimensState::time_command("time", 17), "set\ttime\t17:00");
    assert_eq!(SpecimensState::time_command("time", 99), "set\ttime\t23:00");

    let mut modes = flythrough::hud::Modes::new(Default::default(), 0.0);
    // Enable sky on the sink so the `"time"` entry is available (`Needs::Sky`).
    modes.sky = true;
    let mut link = FlySinkLink {
        session: flythrough::inspect::Session::default(),
        sink: flythrough::inspect::Sink::new(modes, flythrough::hud::menu::RunView::default()),
    };
    let mut model = Model::default();
    model.bottom.tab = Tab::Specimens;
    model.refresh(&mut link);

    let time_label = flythrough::inspect::roles::ROLES
        .time_entry
        .expect("flythrough advertises time_entry role");
    for (hour, _name) in SUN_PRESETS {
        let cmd = SpecimensState::time_command(time_label, hour);
        let replies = model.send(&cmd, &mut link);
        assert!(
            replies
                .iter()
                .any(|r| r == &format!("ok\t{time_label}\ttime {hour:02}:00")),
            "expected ok reply for {cmd}, got {replies:?}"
        );
        let words = model
            .tree
            .entries
            .iter()
            .find(|e| e.label == time_label)
            .map(|e| e.words.as_str())
            .expect("time entry in tree");
        assert_eq!(SpecimensState::parse_hour(words), Some(hour));
    }

    // Rendering `draw_dock_with_roles` with `ROLES` draws the inline Sun bar cleanly.
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::Panel::bottom("dock").show(ui, |ui| {
            let _ = model.draw_dock_with_roles(ui, &flythrough::inspect::roles::ROLES);
        });
    });
    out.textures_delta.clear();
}
