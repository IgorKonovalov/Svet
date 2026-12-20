//! Plan 0170 Phase 3 CPU tests (plus folded Plan 0169 Phase 5 placement UX tweaks):
//! - OS drag-and-drop (`HoveredFile` / `HoveredFileCancelled` / `DroppedFile`) and `Import .vox...`
//!   modal preview + confirmation emit `import\t<path>[\tcopy]` and activate the contextual
//!   bottom placement bar without hijacking viewport focus.
//! - Project-tab `.vox` clicks emit `import\t<path>` (live zero-reload) instead of `open\t<path>`.
//! - Embedded `svet-editor` hides `belt next`/`belt before`/`clip before`/`clip after`, replaces
//!   the floating bottom belt pill with the contextual placement bar, exposes `clip` as a dropdown,
//!   offers `none` exit choices in entity/structure/light pickers, and auto-exits active placement
//!   when switching Inspector tabs.

use std::path::PathBuf;
use svet_app::winit::event::{ElementState, MouseButton};
use svet_app::{App, Cursor, Flow, Gpu, Input};
use svet_assets::vox::{VoxMaterial, VoxMaterialKind};
use svet_assets::{VoxFile, VoxModel};
use svet_editor::app::{Editor, InspectApp, ViewportEvent};
use svet_editor::ui::import::{import_command, inspect_vox};
use svet_render::wgpu;
use svet_runtime::inspect::{Glance, Hello, Host, Roles, Session, err};

fn write_fixture_vox(name: &str) -> PathBuf {
    let mut file = VoxFile::default();
    file.palette[1] = [230, 50, 40, 255];
    file.palette[2] = [40, 220, 80, 255];
    file.palette[3] = [50, 110, 240, 255];
    file.models.push(VoxModel {
        size: [2, 2, 2],
        voxels: vec![
            [0, 0, 0, 1],
            [1, 0, 0, 2],
            [0, 1, 0, 3],
            [1, 1, 0, 1],
            [0, 0, 1, 2],
            [1, 0, 1, 3],
            [0, 1, 1, 1],
            [1, 1, 1, 2],
        ],
    });
    file.materials[2] = VoxMaterial {
        kind: VoxMaterialKind::Emit { emit: 0.9, flux: 1 },
    };
    file.materials[3] = VoxMaterial {
        kind: VoxMaterialKind::Glass {
            trans: 0.5,
            rough: 0.1,
        },
    };
    let dir = std::env::temp_dir().join(format!("svet-editor-p0170-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.vox"));
    std::fs::write(&path, svet_assets::encode(&file)).expect("write vox fixture");
    path
}

fn raw_input(size: [u32; 2], time: f64, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(size[0] as f32, size[1] as f32),
        )),
        time: Some(time),
        events,
        ..Default::default()
    }
}

#[derive(Default)]
struct PlacementMock {
    commands: Vec<String>,
    structure: String,
    entity: String,
    light: String,
    place_as: String,
    state_gen: u64,
    files: Vec<(String, String)>,
}

impl PlacementMock {
    fn new() -> Self {
        Self {
            commands: Vec::new(),
            structure: "none".to_owned(),
            entity: "none".to_owned(),
            light: "none".to_owned(),
            place_as: "stamp".to_owned(),
            state_gen: 1,
            files: vec![
                ("scene".to_owned(), "assets/structures/demo.vox".to_owned()),
                ("model".to_owned(), "assets/entities/walker.rig".to_owned()),
            ],
        }
    }
}

impl Host for PlacementMock {
    fn hello(&self) -> Hello {
        Hello {
            app: "mock",
            label: "mock",
            version: "0.1.0",
            pages: &[],
        }
    }

    fn state_generation(&self) -> u64 {
        self.state_gen
    }

    fn tree(&mut self, out: &mut Vec<String>) {
        out.push(format!(
            "entry\tstructures\tchoose a structure\taction\tchoose a structure: {}\t-\t-\t-\tnone|demo|imported",
            self.structure
        ));
        out.push(format!(
            "entry\tstructures\tplace as\tflip\tplace as {}\t-\t-\t-\tstamp|prop",
            self.place_as
        ));
        out.push(
            "entry\tstructures\tstructure scale\tnumber\tstructure scale 1\t-\t1..4\t-".to_owned(),
        );
        out.push("entry\tstructures\tsnap\tflip\tsnap ground\t-\t-\t-\tground|free".to_owned());
        out.push("entry\tstructures\tclear box\tflip\tclear box on\t-\t-\t-".to_owned());
        out.push(format!(
            "entry\tentities\tchoose an entity\taction\tchoose an entity: {}\t-\t-\t-\tnone|walker",
            self.entity
        ));
        out.push(format!(
            "entry\tlights\tplace a light\taction\tplace a light: {}\t-\t-\t-\tnone|analytic point light|emissive voxel lamp",
            self.light
        ));
    }

    fn files(&mut self, _dir: Option<&str>, out: &mut Vec<String>) {
        for (k, p) in &self.files {
            out.push(format!("file\t{k}\t{p}"));
        }
    }

    fn import(&mut self, path: Option<&str>, copy: bool) -> String {
        let Some(p) = path else {
            return err(2, "missing path");
        };
        let cmd = if copy {
            format!("import\t{p}\tcopy")
        } else {
            format!("import\t{p}")
        };
        self.commands.push(cmd);
        let stem = std::path::Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imported".to_owned());
        self.structure = stem.clone();
        self.entity = "none".to_owned();
        self.light = "none".to_owned();
        self.state_gen += 1;
        format!("ok\timport\t{stem}\t0\t+3")
    }

    fn set(&mut self, label: Option<&str>, words: Option<&str>) -> String {
        let (Some(l), Some(w)) = (label, words) else {
            return err(2, "missing");
        };
        self.commands.push(format!("set\t{l}\t{w}"));
        self.state_gen += 1;
        match l {
            "choose a structure" => {
                self.structure = w.to_owned();
                if w != "none" {
                    self.entity = "none".to_owned();
                    self.light = "none".to_owned();
                }
                format!("ok\t{l}\t{l}: {w}")
            }
            "choose an entity" => {
                self.entity = w.to_owned();
                if w != "none" {
                    self.structure = "none".to_owned();
                    self.light = "none".to_owned();
                }
                format!("ok\t{l}\t{l}: {w}")
            }
            "place a light" => {
                self.light = w.to_owned();
                if w != "none" {
                    self.structure = "none".to_owned();
                    self.entity = "none".to_owned();
                }
                format!("ok\t{l}\t{l}: {w}")
            }
            "place as" => {
                self.place_as = w.to_owned();
                format!("ok\t{l}\tplace as {w}")
            }
            _ => err(2, "unknown"),
        }
    }

    fn open(&mut self, target: Option<&str>) -> String {
        let t = target.unwrap_or_default();
        self.commands.push(format!("open\t{t}"));
        format!("ok\topen\t{t}")
    }
}

struct PlacementMockApp {
    host: PlacementMock,
}

impl App for PlacementMockApp {
    fn init(&mut self, _gpu: &Gpu) {}
    fn frame(&mut self, _gpu: &Gpu, _input: &Input, _dt: f32, _s: &wgpu::TextureView) -> Flow {
        Flow::Continue
    }
}

impl InspectApp for PlacementMockApp {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        session.handle(line, &mut self.host, out);
    }
    fn glance(&self, _dt: f32) -> Option<Glance> {
        Some(Glance {
            frame_ms: 16.0,
            main_ms: 1.0,
            bake_ms: None,
            gpu_ms: Some(2.0),
        })
    }
    fn held(&self) -> Option<(bool, u64)> {
        Some((false, 1))
    }
    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }
    fn notice(&self) -> Option<&str> {
        None
    }
    fn roles(&self) -> Roles {
        Roles {
            placement: &[
                (
                    "choose a structure",
                    &["place as", "structure scale", "snap", "clear box"],
                ),
                ("choose an entity", &[]),
                ("place a light", &[]),
            ],
            ..Roles::default()
        }
    }
    fn state_generation(&self) -> u64 {
        self.host.state_gen
    }
}

/// Plan 0170 Phase 3 done-when: dropping a `.vox` via `WindowEvent::DroppedFile` and confirming
/// the `Import .vox` modal both emit `import\t<path>` and activate the contextual placement bar.
#[test]
fn dropped_vox_file_and_import_modal_emit_import_and_activate_placement_bar() {
    let vox_path = write_fixture_vox("modal_drop_crate");
    let surface = [1280, 720];
    let mut editor = Editor::new(PlacementMockApp {
        host: PlacementMock::new(),
    });
    editor.init_layout_for(surface);
    editor.step_ui_cpu(raw_input(surface, 0.0, Vec::new()), surface, 1.0 / 60.0);
    editor.step_ui_cpu(raw_input(surface, 0.02, Vec::new()), surface, 1.0 / 60.0);

    // Idle: no placement bar and no floating belt bar.
    assert!(editor.placement_bar_rect().is_none());
    assert!(editor.active_placement().is_none());

    // Hovering a `.vox` activates the drop overlay; cancelling clears it.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::HoveredFile(vox_path.clone())),
        Some(true)
    );
    assert_eq!(editor.hovered_file(), Some(vox_path.as_path()));
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::HoveredFileCanceled),
        Some(true)
    );
    assert!(editor.hovered_file().is_none());

    // Dropping a non-`.vox` file is ignored with an error and emits no `import`.
    let txt = vox_path.with_extension("txt");
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::DroppedFile(txt)),
        Some(true)
    );
    assert!(editor.app().host.commands.is_empty());
    assert!(editor.model().last_err.is_some());

    // Dropping the `.vox` file emits `import\t<path>` and activates the placement bar.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::DroppedFile(vox_path.clone())),
        Some(true)
    );
    assert_eq!(
        editor.app().host.commands.last().map(String::as_str),
        Some(import_command(&vox_path, false).as_str())
    );
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("choose a structure", "modal_drop_crate"))
    );
    editor.step_ui_cpu(raw_input(surface, 0.04, Vec::new()), surface, 1.0 / 60.0);
    let bar_rect = editor
        .placement_bar_rect()
        .expect("placement bar must appear when structure placement is active");

    // Clicking inside the placement bar must NOT focus/grab the viewport.
    editor.handle_viewport_event(ViewportEvent::CursorMoved(bar_rect.center()));
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Left,
            state: ElementState::Pressed,
        }),
        None
    );
    assert_eq!(editor.cursor(), Cursor::Free);

    // Inspecting and confirming via `ImportModal` (with copy checked) emits `import\t<path>\tcopy`.
    let meta = inspect_vox(&vox_path).expect("vox preview parses");
    assert_eq!(meta.size, [2, 2, 2]);
    assert_eq!(meta.models, 1);
    assert_eq!(meta.palette_used, 3);
    assert_eq!(meta.emissive_rows, 1);
    assert_eq!(meta.glass_rows, 1);

    editor.import_modal_mut().open_default();
    editor.import_modal_mut().select_path(vox_path.clone());
    assert!(editor.import_modal().preview().is_some_and(Result::is_ok));
    editor.import_modal_mut().copy_to_project = true;
    let cmd = editor
        .import_modal_mut()
        .confirm_line()
        .expect("modal confirm produces import command");
    assert_eq!(cmd, import_command(&vox_path, true));
    assert!(!editor.import_modal().open);
    let replies = editor.send_inspect_line(&cmd);
    assert!(replies.first().is_some_and(|r| r.starts_with("ok\timport")));
    assert_eq!(
        editor.app().host.commands.last().map(String::as_str),
        Some(cmd.as_str())
    );

    let _ = std::fs::remove_file(&vox_path);
}

/// Plan 0170 Phase 3: Inspector tab switches auto-exit any active placement mode (structure,
/// entity, or light) so the previous 3D ghost clears immediately.
#[test]
fn inspector_tab_switch_auto_exits_active_placement() {
    let surface = [1280, 720];
    let mut editor = Editor::new(PlacementMockApp {
        host: PlacementMock::new(),
    });
    editor.init_layout_for(surface);
    editor.step_ui_cpu(raw_input(surface, 0.0, Vec::new()), surface, 1.0 / 60.0);

    // Activate structure placement -> switching tab to `lights` emits `set\tchoose a structure\tnone`.
    let _ = editor.send_inspect_line("set\tchoose a structure\tdemo");
    editor.step_ui_cpu(raw_input(surface, 0.02, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("choose a structure", "demo"))
    );
    let exit = editor
        .switch_inspector_group("lights")
        .expect("tab switch exits structure placement");
    assert_eq!(exit, "set\tchoose a structure\tnone");
    let _ = editor.send_inspect_line(&exit);
    editor.step_ui_cpu(raw_input(surface, 0.04, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.active_placement().is_none());
    assert!(editor.placement_bar_rect().is_none());

    // Activate light placement -> switching tab to `entities` emits `set\tplace a light\tnone`.
    let _ = editor.send_inspect_line("set\tplace a light\tanalytic point light");
    editor.step_ui_cpu(raw_input(surface, 0.06, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("place a light", "analytic point light"))
    );
    assert!(editor.placement_bar_rect().is_some());
    let exit = editor
        .switch_inspector_group("entities")
        .expect("tab switch exits light placement");
    assert_eq!(exit, "set\tplace a light\tnone");
    let _ = editor.send_inspect_line(&exit);
    editor.step_ui_cpu(raw_input(surface, 0.08, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.active_placement().is_none());

    // Activate entity placement -> switching tab to `structures` emits `set\tchoose an entity\tnone`.
    let _ = editor.send_inspect_line("set\tchoose an entity\twalker");
    editor.step_ui_cpu(raw_input(surface, 0.10, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("choose an entity", "walker"))
    );
    let exit = editor
        .switch_inspector_group("structures")
        .expect("tab switch exits entity placement");
    assert_eq!(exit, "set\tchoose an entity\tnone");
}

/// Plan 0170 Phase 3: clicking a `.vox` entry in the `Project` dock tab emits `import\t<path>`
/// live instead of restarting the world with `open\t<path>`.
#[test]
fn project_tab_vox_click_emits_import_not_open() {
    let surface = [1280, 720];
    let mut editor = Editor::new(PlacementMockApp {
        host: PlacementMock::new(),
    });
    editor.init_layout_for(surface);
    editor.step_ui_cpu(raw_input(surface, 0.0, Vec::new()), surface, 1.0 / 60.0);
    editor.step_ui_cpu(raw_input(surface, 0.02, Vec::new()), surface, 1.0 / 60.0);

    // Find the `.vox` label rendered inside the bottom `Project` dock and click it.
    let ctx = egui::Context::default();
    let mut f0 = ctx.run_ui(raw_input(surface, 0.04, Vec::new()), |ui| {
        let _ = editor.model_mut().draw_dock(ui);
    });
    f0.textures_delta.clear();
    let mut full = ctx.run_ui(raw_input(surface, 0.06, Vec::new()), |ui| {
        let _ = editor.model_mut().draw_dock(ui);
    });
    full.textures_delta.clear();
    let mut vox_center = None;
    for clipped in &full.shapes {
        if let egui::Shape::Text(t) = &clipped.shape
            && t.galley.text().contains("assets/structures/demo.vox")
        {
            vox_center = Some(clipped.shape.visual_bounding_rect().center());
            break;
        }
    }
    let pos = vox_center.expect("Project tab must render the .vox entry");
    let mut sent = Vec::new();
    let mut f2 = ctx.run_ui(
        raw_input(
            surface,
            0.08,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ),
        |ui| {
            sent = editor.model_mut().draw_dock(ui);
        },
    );
    f2.textures_delta.clear();
    assert_eq!(sent, vec!["import\tassets/structures/demo.vox"]);
}

/// Plan 0170 Phase 3 + folded Plan 0169 Phase 5 tweaks on a real `Flythrough` host:
/// embedded editor hides `belt next`/`belt before`/`clip before`/`clip after`, exposes `clip`,
/// `choose an entity`, `choose a structure` and `place a light` with `none` choices, and drops
/// a real `.vox` live without reloading the world.
#[cfg(feature = "flythrough")]
#[test]
fn embedded_flythrough_hides_belt_and_clip_step_and_drops_vox_live() {
    let vox_path = write_fixture_vox("live_drop_tower");
    let args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("--level parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    fly.start_cpu_run().expect("cpu run starts");

    let surface = [1280, 720];
    let mut editor = Editor::new(fly);
    editor.init_layout_for(surface);
    editor.step_ui_cpu(raw_input(surface, 0.0, Vec::new()), surface, 1.0 / 60.0);
    editor.step_ui_cpu(raw_input(surface, 0.02, Vec::new()), surface, 1.0 / 60.0);

    // Embedded Inspector must hide `belt next`, `belt before`, `clip before`, `clip after`.
    for hidden in ["belt next", "belt before", "clip before", "clip after"] {
        assert!(
            editor
                .model()
                .tree
                .entries
                .iter()
                .all(|e| e.label != hidden),
            "embedded Inspector must hide `{hidden}`"
        );
    }

    // `clip` entry exists in `entities` tab; entity/structure/light pickers include `none`.
    assert!(
        editor
            .model()
            .tree
            .entries
            .iter()
            .any(|e| e.group == "entities" && e.label == "clip"),
        "`entities` tab must expose `clip` dropdown entry"
    );
    for picker in ["choose an entity", "choose a structure", "place a light"] {
        let e = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == picker)
            .unwrap_or_else(|| panic!("missing picker `{picker}`"));
        assert!(
            e.choices.first().map(String::as_str) == Some("none"),
            "`{picker}` must offer `none` exit choice first: {:?}",
            e.choices
        );
    }

    // Drop a real `.vox` file live: activates structure placement bar without world reload.
    assert!(editor.placement_bar_rect().is_none());
    let gen_before = editor.app().state_generation();
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::DroppedFile(vox_path.clone())),
        Some(true)
    );
    assert!(editor.app().state_generation() > gen_before);
    editor.step_ui_cpu(raw_input(surface, 0.04, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("choose a structure", "live_drop_tower"))
    );
    assert!(editor.placement_bar_rect().is_some());

    // Exit placement via `none` choice clears placement bar.
    let replies = editor.send_inspect_line("set\tchoose a structure\tnone");
    assert!(replies.first().is_some_and(|r| r.starts_with("ok\t")));
    editor.step_ui_cpu(raw_input(surface, 0.06, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.active_placement().is_none());
    assert!(editor.placement_bar_rect().is_none());

    let _ = std::fs::remove_file(&vox_path);
}
