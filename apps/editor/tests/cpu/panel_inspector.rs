//! Dirty-refresh, viewport-pill, slider/ComboBox, and full live-host Inspector wiring CPU
//! tests extracted from `panel.rs` (Plan 0169).

use super::*;

/// Counting `InspectApp` recording every protocol query for dirty-refresh assertions.
struct CountingInspectApp {
    state_gen: u64,
    queries: Vec<String>,
}

impl svet_app::App for CountingInspectApp {
    fn init(&mut self, _gpu: &svet_app::Gpu) {}

    fn frame(
        &mut self,
        _gpu: &svet_app::Gpu,
        _input: &svet_app::Input,
        _dt: f32,
        _surface: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl svet_editor::app::InspectApp for CountingInspectApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        line: &str,
        out: &mut Vec<String>,
    ) {
        self.queries.push(line.to_owned());
        if line.starts_with("hello") {
            out.push("ok\tsvet-inspect\t1\tcounting\t0.1.0\tplace,perf,light".to_owned());
        } else if line == "tree" {
            out.push("entry\tg0\tlamp\tflip\tlamp off\tL\t-\t-".to_owned());
            out.push("end".to_owned());
        } else if line == "scene" {
            out.push("node\trun\t-\trun\trun\tg0".to_owned());
            out.push("end".to_owned());
        } else if line == "files" {
            out.push("end".to_owned());
        } else if let Some(page) = line.strip_prefix("rows\t") {
            out.push(format!("row\t{page}\t1\twhite\tok"));
            out.push("end".to_owned());
        }
    }

    fn glance(&self, _dt: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn state_generation(&self) -> u64 {
        self.state_gen
    }
}

/// Plan 0169 Phase 2: 120 idle frames with `Readings` closed issue `0` `rows\t*` protocol queries
/// and `0` redundant `tree` re-parses when no host state changed; bumping `state_generation()`
/// refreshes `tree`/`scene` once, and opening `Readings` polls `rows\t*`.
#[test]
fn dirty_driven_refresh_skips_rows_and_redundant_tree_on_idle_frames() {
    use svet_editor::app::Editor;
    use svet_editor::ui::bottom::Tab;

    let surface = [1280, 720];
    let mut editor = Editor::new(CountingInspectApp {
        state_gen: 1,
        queries: Vec::new(),
    });
    editor.init_layout_for(surface);

    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.model().bottom.tab, Tab::Project);
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        1
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0
    );

    editor.app_mut().queries.clear();
    for frame in 1..=120u32 {
        editor.step_ui_cpu(
            raw_input(surface, 1.0, f64::from(frame) / 60.0, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0,
        "120 idle frames with Readings closed must issue 0 rows queries: {:?}",
        editor.app().queries
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        0,
        "120 idle frames with unchanged state_generation must issue 0 redundant tree parses: {:?}",
        editor.app().queries
    );

    editor.app_mut().state_gen = 2;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 121.0 / 60.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        1
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0
    );

    editor.model_mut().bottom.tab = Tab::Readings;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 122.0 / 60.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        3
    );
}

/// Plan 0169 Phase 3: `Editor::new` calls `InspectApp::set_embedded(true)`, viewport pills draw
/// top-left toolbar, top-right timing pill + axis gizmo and bottom wheel bar without overlapping,
/// and `F11` hides all panels and viewport pills.
#[test]
fn embedded_flag_viewport_pills_and_pure_f11() {
    use svet_app::{App, Flow, Gpu, Input};
    use svet_editor::app::{Editor, InspectApp};
    use svet_runtime::inspect::{Glance, Roles, Session};

    struct PillApp {
        embedded: bool,
    }

    impl App for PillApp {
        fn init(&mut self, _gpu: &Gpu) {}
        fn frame(
            &mut self,
            _gpu: &Gpu,
            _input: &Input,
            _dt: f32,
            _surface: &svet_render::wgpu::TextureView,
        ) -> Flow {
            Flow::Continue
        }
    }

    impl InspectApp for PillApp {
        fn inspect_line(&mut self, _session: &mut Session, line: &str, out: &mut Vec<String>) {
            if line.starts_with("hello") {
                out.push("ok\tsvet-inspect\t1\tpill-app\t0.1.0\t".to_owned());
            } else if line == "tree" {
                out.push("entry\tg0\tmode\tflip\tmode A\tM\t-\t-".to_owned());
                out.push("entry\tg0\tslot next\taction\tslot +\t-\t-\t-".to_owned());
                out.push("end".to_owned());
            } else if line == "scene" || line == "files" {
                out.push("end".to_owned());
            }
        }

        fn glance(&self, _dt: f32) -> Option<Glance> {
            Some(Glance {
                frame_ms: 16.6,
                main_ms: 1.4,
                bake_ms: Some(0.3),
                gpu_ms: Some(2.8),
            })
        }

        fn held(&self) -> Option<(bool, u64)> {
            Some((true, 0))
        }

        fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
            Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        }

        fn notice(&self) -> Option<&str> {
            None
        }

        fn roles(&self) -> Roles {
            Roles {
                toolbar: &["mode"],
                wheel: &["slot next"],
                menus: &[],
                placement: &[],
                fixed_keys: &[],
                sim_group: None,
                belt_toggle: None,
                time_entry: None,
            }
        }

        fn set_embedded(&mut self, embedded: bool) {
            self.embedded = embedded;
        }
    }

    let surface = [1280, 720];
    let mut editor = Editor::new(PillApp { embedded: false });
    assert!(
        editor.app().embedded,
        "Editor::new must call set_embedded(true)"
    );
    editor.init_layout_for(surface);
    // Frame 0 refreshes tree; Frame 1 draws the 1 idle viewport pill (top-right timing;
    // bottom belt pill was removed in Plan 0170 Phase 3 in favour of the contextual placement bar).
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.02, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.pill_rects().len(), 1);
    assert!(editor.timing_pill_rect().is_some());
    assert!(editor.gizmo_rect().is_some());
    // Ensure no two viewport pills overlap, and clicking any pill never focuses/grabs viewport.
    let pills = editor.pill_rects().to_vec();
    for i in 0..pills.len() {
        for j in (i + 1)..pills.len() {
            assert!(
                !pills[i].intersects(pills[j]),
                "viewport pills {i} and {j} must not overlap: {:?} vs {:?}",
                pills[i],
                pills[j]
            );
        }
        editor.handle_viewport_event(svet_editor::app::ViewportEvent::CursorMoved(
            pills[i].center(),
        ));
        assert_eq!(
            editor.handle_viewport_event(svet_editor::app::ViewportEvent::MouseButton {
                button: svet_app::winit::event::MouseButton::Left,
                state: svet_app::winit::event::ElementState::Pressed,
            }),
            None,
            "clicking viewport pill {i} must not hijack viewport focus"
        );
        assert_eq!(editor.cursor(), svet_app::Cursor::Free);
    }

    // F11 hides all side panels AND all viewport pills + gizmo, and locks engine focus.
    editor.toggle_full();
    assert_eq!(editor.cursor(), svet_app::Cursor::Grabbed);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.04, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.scene_rect(), [0, 0, 1280, 720]);
    assert!(editor.pill_rects().is_empty());
    assert!(editor.timing_pill_rect().is_none());
    assert!(editor.gizmo_rect().is_none());

    // Restoring F11 brings panels and pills back with a free cursor.
    editor.toggle_full();
    assert_eq!(editor.cursor(), svet_app::Cursor::Free);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.06, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.pill_rects().len(), 1);
}

/// Plan 0169 Phase 4: dragging a ranged `Number` slider or picking a `ComboBox` choice sends
/// `set\t<label>\t<value>`.
#[test]
fn slider_drag_and_combobox_pick_send_set_commands() {
    use svet_editor::ui::Model;

    let mut model = Model::default();
    model.tree.entries = vec![
        EntryRow {
            group: "g0".into(),
            label: "radius".into(),
            kind: Kind::Number,
            words: "radius 0.5 m".into(),
            keys: String::new(),
            range: "0.1 m..4 m".into(),
            needs: None,
            choices: Vec::new(),
            meta: String::new(),
        },
        EntryRow {
            group: "g0".into(),
            label: "mode".into(),
            kind: Kind::Flip,
            words: "mode alpha".into(),
            keys: String::new(),
            range: String::new(),
            needs: None,
            choices: vec!["alpha".into(), "beta".into(), "gamma".into()],
            meta: String::new(),
        },
    ];
    model.group = Some("g0".into());

    let ctx = egui::Context::default();
    let surface = [360, 320];
    let mut run_inspector = |time: f64, events: Vec<egui::Event>| -> Vec<String> {
        let mut out = Vec::new();
        let mut full = ctx.run_ui(raw_input(surface, 1.0, time, events), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                out = model.draw(ui);
            });
        });
        full.textures_delta.clear();
        out
    };

    assert!(run_inspector(0.0, Vec::new()).is_empty());

    let mut slider_sent = Vec::new();
    let mut t = 0.02;
    for row_y in (64..140).step_by(8) {
        let start = egui::pos2(110.0, row_y as f32);
        let end = egui::pos2(165.0, row_y as f32);
        slider_sent.extend(run_inspector(
            t,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ));
        t += 0.02;
        slider_sent.extend(run_inspector(t, vec![egui::Event::PointerMoved(end)]));
        t += 0.02;
        slider_sent.extend(run_inspector(
            t,
            vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ));
        t += 0.02;
        if slider_sent.iter().any(|s| s.starts_with("set\tradius\t")) {
            break;
        }
    }
    assert!(
        slider_sent.iter().any(|s| s.starts_with("set\tradius\t")),
        "dragging a ranged Number slider must emit set\\tradius\\t<value>, got {slider_sent:?}"
    );

    struct RecordLink(Vec<String>);
    impl svet_editor::link::Link for RecordLink {
        fn send(&mut self, line: &str) -> Vec<String> {
            self.0.push(line.to_owned());
            vec!["ok\tmode\tmode gamma".to_owned()]
        }
    }
    let mut link = RecordLink(Vec::new());
    let reply = model
        .pick_choice("mode", "gamma", &mut link)
        .expect("mode entry");
    assert_eq!(link.0, ["set\tmode\tgamma"]);
    assert_eq!(reply, ["ok\tmode\tmode gamma"]);
    assert_eq!(words(&model, "mode"), "mode gamma");
}

/// Plan 0169 Phase 4: spawning 2 entities and 1 light adds 3 selectable instance nodes under
/// `entities` and `lights` in `scene`, and `tree` emits pipe-separated enum choices that `set`
/// accepts (including snapping continuous slider numbers to the nearest step).
#[cfg(feature = "flythrough")]
#[test]
fn live_scene_hierarchy_instances_and_flythrough_choices_and_slider_set() {
    use svet_editor::link::{Link, Over};
    use svet_editor::ui::Model;

    let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
    let (mut modes, view) = flythrough::hud::menu::start_state(&args);
    let mut table = flythrough::cave_materials();
    let (file, _) = flythrough::materials::load(None).expect("materials");
    let names: Vec<String> = flythrough::entities::library::rig_material_names(&args)
        .into_iter()
        .filter_map(|n| {
            let spaced = n.replace('_', " ");
            [n, spaced].into_iter().find(|f| file.row(f).is_some())
        })
        .collect();
    flythrough::materials::append_named(&mut table, &file, names.iter().map(String::as_str));
    modes.walkers = modes
        .walkers
        .with_library(flythrough::entities::library::of_args(&args));

    assert!(
        modes
            .walkers
            .place(&table, [10.0, 20.0, 3.0], [0.0, 0.0, 3.0])
    );
    assert!(
        modes
            .walkers
            .place(&table, [14.0, 22.0, 3.0], [0.0, 0.0, 3.0])
    );
    modes.lights.lights.push(flythrough::lights::TestLight {
        light: svet_render::Light::point([5.0, 6.0, 7.0], 600.0),
        flight: None,
    });
    modes
        .stamped_structures
        .push(("chapel".to_owned(), [4, 8, 2]));

    let mut link = Over::new(flythrough::inspect::Sink::new(modes, view));
    let mut model = Model::default();
    model.refresh(&mut link);

    let entity_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("entities"))
        .collect();
    let light_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("lights"))
        .collect();
    let structure_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("structures") && n.id.starts_with("structure-"))
        .collect();
    assert_eq!(entity_nodes.len(), 2, "{entity_nodes:?}");
    assert_eq!(light_nodes.len(), 1, "{light_nodes:?}");
    assert_eq!(structure_nodes.len(), 1, "{structure_nodes:?}");

    let first_entity_id = entity_nodes[0].id.clone();
    let first_light_id = light_nodes[0].id.clone();
    model.select(&first_entity_id);
    assert_eq!(model.selected.as_deref(), Some(first_entity_id.as_str()));
    assert_eq!(model.group.as_deref(), Some("entities"));
    model.select(&first_light_id);
    assert_eq!(model.selected.as_deref(), Some(first_light_id.as_str()));
    assert_eq!(model.group.as_deref(), Some("lights"));

    let look_entry = model
        .tree
        .entries
        .iter()
        .find(|e| e.label == "look")
        .expect("look entry");
    assert!(
        look_entry.choices.len() >= 2,
        "look must advertise enum choices: {:?}",
        look_entry.choices
    );
    let target_choice = look_entry
        .choices
        .iter()
        .find(|c| *c != "face")
        .expect("non-default choice")
        .clone();
    let reply = model
        .pick_choice("look", &target_choice, &mut link)
        .expect("look pick");
    assert!(
        reply[0].starts_with("ok\tlook\t"),
        "set on ComboBox choice must succeed: {reply:?}"
    );

    let snap_reply = link.send("set\tdig radius\t1.37");
    assert_eq!(
        snap_reply,
        ["ok\tdig radius\tdig radius 1.4 m"],
        "slider value 1.37 must snap to nearest discrete step 1.4 m"
    );
}

#[cfg(feature = "flythrough")]
fn collect_texts_in_band(
    shape: &egui::epaint::Shape,
    min_y: f32,
    max_y: f32,
    out: &mut Vec<String>,
) {
    match shape {
        egui::epaint::Shape::Text(t) if t.pos.y >= min_y && t.pos.y <= max_y => {
            out.push(t.galley.text().to_owned());
        }
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_texts_in_band(s, min_y, max_y, out);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "flythrough")]
fn assert_top_toolbar_and_pickers(
    editor: &mut svet_editor::app::Editor<flythrough::app::Flythrough>,
    surface: [u32; 2],
) {
    use svet_editor::app::InspectApp;

    assert_eq!(editor.app().roles().toolbar, ["source", "profile", "view"]);
    for label in editor.app().roles().toolbar {
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == *label)
            .unwrap_or_else(|| panic!("missing toolbar entry {label}"));
        assert!(
            entry.choices.len() >= 2,
            "toolbar entry {label} must be a ComboBox dropdown, got {:?}",
            entry.choices
        );
    }

    let mut toolbar_texts = Vec::new();
    let ctx = egui::Context::default();
    let mut chrome = svet_editor::chrome::Chrome {
        roles: editor.app().roles(),
        ..svet_editor::chrome::Chrome::default()
    };
    chrome.model.tree.entries = editor.model().tree.entries.clone();
    chrome.held = editor.app().held();
    let mut full = ctx.run_ui(raw_input(surface, 1.0, 0.0, Vec::new()), |ui| {
        let _ = chrome.panels(ui, None, surface);
    });
    full.textures_delta.clear();
    let toolbar_max_y = chrome.layout.top + chrome.layout.tools + 2.0;
    let toolbar_min_y = chrome.layout.top - 1.0;
    for clipped in &full.shapes {
        collect_texts_in_band(
            &clipped.shape,
            toolbar_min_y,
            toolbar_max_y,
            &mut toolbar_texts,
        );
    }
    assert!(
        !toolbar_texts
            .iter()
            .any(|t| t.contains("belt next") || t.contains("belt before")),
        "permanent top toolbar must not contain belt next / belt before: {toolbar_texts:?}"
    );
    assert!(
        !toolbar_texts
            .iter()
            .any(|t| t.contains("step one tick") || t.contains("playing, tick")),
        "top toolbar must omit simulation clock clutter while playing: {toolbar_texts:?}"
    );
    // Paused: compact amber badge on top bar; full Simulation clock controls in `entities` tab.
    chrome.held = Some((true, 42));
    chrome.model.group = Some("entities".into());
    let mut paused_full = ctx.run_ui(raw_input(surface, 1.0, 0.016, Vec::new()), |ui| {
        let _ = chrome.panels(ui, None, surface);
    });
    paused_full.textures_delta.clear();
    let (mut paused_toolbar, mut all_paused) = (Vec::new(), Vec::new());
    for c in &paused_full.shapes {
        collect_texts_in_band(&c.shape, toolbar_min_y, toolbar_max_y, &mut paused_toolbar);
        collect_texts_in_band(&c.shape, 0.0, surface[1] as f32, &mut all_paused);
    }
    assert!(
        paused_toolbar
            .iter()
            .any(|t| t.contains("Sim paused (tick 42)"))
    );
    assert!(paused_toolbar.iter().any(|t| t == "Resume"));
    assert!(all_paused.iter().any(|t| t.contains("Simulation: tick 42")));
    assert!(all_paused.iter().any(|t| t == "Step +1 tick"));
    assert!(
        editor.pill_rects().len() <= 2,
        "duplicated top-left toolbar pill must be removed, got {:?}",
        editor.pill_rects()
    );

    let (paused_0, tick_0) = editor.app().held().expect("held state");
    let pause_rep = editor.send_inspect_line(if paused_0 { "play" } else { "pause" });
    assert!(
        pause_rep.first().is_some_and(|r| r.starts_with("ok\t")),
        "{pause_rep:?}"
    );
    assert_ne!(editor.app().held().unwrap().0, paused_0);
    let _ = editor.send_inspect_line("pause");
    let step_rep = editor.send_inspect_line("step");
    assert_eq!(
        step_rep,
        [format!("ok\tpaused\t{}", tick_0 + 1)],
        "step must schedule one tick ahead of {tick_0}"
    );
    let _ = editor.send_inspect_line("play");

    let entity_picker = editor
        .model()
        .tree
        .entries
        .iter()
        .find(|e| e.label == "choose an entity")
        .expect("choose an entity entry");
    assert!(
        entity_picker.choices.iter().any(|c| c == "walker")
            && entity_picker.choices.iter().any(|c| c == "spider"),
        "entities picker must list library entities, got {:?}",
        entity_picker.choices
    );
    let struct_picker = editor
        .model()
        .tree
        .entries
        .iter()
        .find(|e| e.label == "choose a structure")
        .expect("choose a structure entry");
    assert!(
        struct_picker.choices.iter().any(|c| c == "chapel"),
        "structures picker must list library structures, got {:?}",
        struct_picker.choices
    );
}

#[cfg(feature = "flythrough")]
fn widget_command(group: &str, entry: &EntryRow, widget: Widget) -> String {
    use svet_editor::ui::settings::{current_choice, format_number};

    match widget {
        Widget::Check { .. } => format!("flip\t{}", entry.label),
        Widget::Cycle => {
            if !entry.choices.is_empty() {
                let cur = current_choice(entry);
                let target = entry
                    .choices
                    .iter()
                    .find(|c| c.as_str() != cur)
                    .unwrap_or_else(|| {
                        panic!(
                            "cycle `{}` in `{group}` has no alternate choice (cur={cur:?}, choices={:?})",
                            entry.label, entry.choices
                        )
                    });
                format!("set\t{}\t{target}", entry.label)
            } else {
                format!("flip\t{}", entry.label)
            }
        }
        Widget::Number { value, range } => {
            if let (Some(cur), Some((lo, hi))) = (value, range) {
                let (min, max) = if lo <= hi { (lo, hi) } else { (hi, lo) };
                let target = if (max - cur).abs() >= (cur - min).abs() {
                    max
                } else {
                    min
                };
                format!("set\t{}\t{}", entry.label, format_number(target))
            } else {
                format!("step\t{}\t+1", entry.label)
            }
        }
        Widget::Action => {
            if !entry.choices.is_empty() {
                let cur = current_choice(entry);
                let target = entry
                    .choices
                    .iter()
                    .find(|c| c.as_str() != cur)
                    .unwrap_or(&entry.choices[0]);
                format!("set\t{}\t{target}", entry.label)
            } else {
                format!("act\t{}", entry.label)
            }
        }
    }
}

/// Plan 0169 Phase 4b: verifies the top toolbar holds the single `source / profile / view`
/// dropdowns without `belt next` / `belt before`, `entities` and `structures` Inspector tabs
/// present real `egui` entity/structure pickers, and EVERY toolbar button and Inspector entry
/// across all 13 tabs on a real `Flythrough` host is wired with zero enabled silent no-ops.
#[cfg(feature = "flythrough")]
#[test]
fn every_editor_inspector_entry_is_wired_or_disabled() {
    use svet_editor::app::Editor;
    use svet_editor::ui::bottom::Tab;
    use svet_editor::ui::settings;

    let args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("--level parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    fly.start_cpu_run().expect("cpu run starts");

    let surface = [1280, 720];
    let mut editor = Editor::new(fly);
    editor.init_layout_for(surface);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.02, Vec::new()),
        surface,
        1.0 / 60.0,
    );

    assert_top_toolbar_and_pickers(&mut editor, surface);

    let all_panels = settings::panels(&editor.model().tree.entries, "");
    assert_eq!(all_panels.len(), 15, "expected all 15 Inspector tabs");
    let entry_labels: Vec<(String, String)> = all_panels
        .iter()
        .flat_map(|p| {
            p.items
                .iter()
                .map(|i| (p.group.to_owned(), i.entry.label.clone()))
        })
        .collect();

    let mut tested_enabled = 0usize;
    let mut tested_disabled = 0usize;
    for (group, label) in entry_labels {
        let _ = editor.send_inspect_line("tree");
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("missing live entry `{label}` in tab `{group}`"))
            .clone();
        let widget = settings::widget(&entry);
        if entry.needs.is_some() {
            assert!(
                entry.needs.as_deref().is_some_and(|n| !n.trim().is_empty()),
                "disabled entry `{}` in tab `{group}` must carry a non-empty reason",
                entry.label
            );
            tested_disabled += 1;
            continue;
        }
        tested_enabled += 1;
        let gen_before = editor.app().state_generation();
        let words_before = entry.words.clone();
        let notice_before = editor.app().notice().map(str::to_owned);
        let cmd = widget_command(&group, &entry, widget);
        let replies = editor.send_inspect_line(&cmd);
        assert!(
            replies.first().is_some_and(|r| r.starts_with("ok\t")),
            "enabled entry `{}` in tab `{group}` failed on `{cmd}`: {replies:?}",
            entry.label
        );
        let gen_after = editor.app().state_generation();
        let notice_after = editor.app().notice().map(str::to_owned);
        let words_after = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == entry.label)
            .map(|e| e.words.clone())
            .unwrap_or_default();
        assert!(
            gen_after > gen_before || words_after != words_before || notice_after != notice_before,
            "enabled entry `{}` in tab `{group}` was a silent no-op on `{cmd}` (replies={replies:?})",
            entry.label
        );
        if group == "readings"
            && entry.label.ends_with(" page")
            && replies.first().is_some_and(|r| r.ends_with(" on"))
        {
            assert_eq!(editor.model().bottom.tab, Tab::Readings);
            assert!(editor.model().readings.focus_page.is_some());
        }
    }
    assert!(
        tested_enabled >= 40,
        "expected >= 40 enabled entries, tested {tested_enabled}"
    );
    assert!(
        tested_disabled >= 10,
        "expected >= 10 disabled entries, found {tested_disabled}"
    );

    // Dynamic preconditions become enabled and wired once satisfied (`drop a light` + pickers).
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.04, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    for (label, cmd) in [
        ("bounce", "flip\tbounce"),
        ("turn the ghost", "act\tturn the ghost"),
        ("remove the newest", "act\tremove the newest"),
    ] {
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("missing {label}"));
        assert!(entry.needs.is_none(), "`{label}` should now be enabled");
        let rep = editor.send_inspect_line(cmd);
        assert!(
            rep.first().is_some_and(|r| r.starts_with("ok\t")),
            "`{label}` failed on `{cmd}`: {rep:?}"
        );
    }
}
