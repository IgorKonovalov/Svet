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

    // 6. Drawing the populated `Specimens` dock tab completes cleanly with sliders & stats.
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::Panel::bottom("dock").show(ui, |ui| {
            let _ = model.draw_dock(ui);
        });
    });
    out.textures_delta.clear();
}
