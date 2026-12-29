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

struct BeltMockHost {
    slots: [Option<(String, String, String, u32)>; 9],
    armed: Option<usize>,
    commands: Vec<String>,
    state_gen: u64,
    tile_pixels: Vec<u8>,
}

impl BeltMockHost {
    fn new() -> Self {
        let mut slots: [Option<(String, String, String, u32)>; 9] = Default::default();
        slots[0] = Some((
            "item:alpha".to_owned(),
            "alpha".to_owned(),
            "E".to_owned(),
            1,
        ));
        slots[1] = Some(("item:beta".to_owned(), "beta".to_owned(), "S".to_owned(), 2));
        Self {
            slots,
            armed: None,
            commands: Vec::new(),
            state_gen: 1,
            tile_pixels: vec![180u8; 64 * 64 * 4],
        }
    }
}

impl Host for BeltMockHost {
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
        let active = self
            .armed
            .and_then(|i| self.slots[i].as_ref())
            .map(|(_, l, _, _)| l.as_str())
            .unwrap_or("none");
        out.push(format!(
            "entry\tstructures\tchoose a structure\taction\tchoose a structure: {active}\t-\t-\t-\tnone|alpha|beta|demo"
        ));
        out.push("entry\tstructures\tclear box\tflip\tclear box on\t-\t-\t-".to_owned());
    }

    fn files(&mut self, _dir: Option<&str>, out: &mut Vec<String>) {
        out.push("file\tscene\tassets/structures/demo.vox".to_owned());
    }

    fn belt(&mut self, out: &mut Vec<String>) {
        for (i, slot) in self.slots.iter().enumerate() {
            let num = i + 1;
            let state = if self.armed == Some(i) {
                "armed"
            } else {
                "holstered"
            };
            match slot {
                Some((id, label, kind, tile)) => {
                    out.push(format!(
                        "slot\t{num}\t{id}\t{label}\t{kind}\t{tile}\t{state}"
                    ));
                }
                None => out.push(format!("slot\t{num}\tnone\t-\t-\tnone\t{state}")),
            }
        }
    }

    fn belt_assign(&mut self, slot: u32, item: Option<&str>) -> String {
        let idx = (slot - 1) as usize;
        let tok = item.unwrap_or("none");
        self.commands.push(format!("belt\tassign\t{slot}\t{tok}"));
        self.state_gen += 1;
        if tok == "none" {
            self.slots[idx] = None;
            return format!("ok\tbelt\tassign\t{slot}\tnone");
        }
        let stem = std::path::Path::new(tok)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(tok)
            .to_owned();
        self.slots[idx] = Some((tok.to_owned(), stem, "S".to_owned(), 3));
        format!("ok\tbelt\tassign\t{slot}\t{tok}")
    }

    fn belt_select(&mut self, slot: Option<u32>) -> String {
        self.state_gen += 1;
        match slot {
            None => {
                self.armed = None;
                self.commands.push("belt\tselect\toff".to_owned());
                "ok\tbelt\tselect\toff\toff".to_owned()
            }
            Some(s) => {
                self.armed = Some((s - 1) as usize);
                self.commands.push(format!("belt\tselect\t{s}"));
                format!("ok\tbelt\tselect\t{s}\tselected")
            }
        }
    }

    fn belt_pick(&mut self) -> String {
        self.commands.push("belt\tpick".to_owned());
        self.armed = Some(0);
        self.state_gen += 1;
        "ok\tbelt\tpick\titem:alpha".to_owned()
    }
}

struct BeltMockApp {
    host: BeltMockHost,
}

impl App for BeltMockApp {
    fn init(&mut self, _gpu: &Gpu) {}
    fn frame(&mut self, _gpu: &Gpu, _input: &Input, _dt: f32, _s: &wgpu::TextureView) -> Flow {
        Flow::Continue
    }
}

impl InspectApp for BeltMockApp {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        session.handle(line, &mut self.host, out);
    }
    fn glance(&self, _dt: f32) -> Option<Glance> {
        None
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
            placement: &[("choose a structure", &["clear box"])],
            ..Roles::default()
        }
    }
    fn state_generation(&self) -> u64 {
        self.host.state_gen
    }
    fn tile_rgba(&self, tile_id: u32) -> Option<&[u8]> {
        (1..=3)
            .contains(&tile_id)
            .then_some(self.host.tile_pixels.as_slice())
    }
}

/// Plan 0198 Phase 4:
/// - Steady frames upload `0` duplicate belt icon textures after initial upload.
/// - Dragging a `.vox` asset onto slot `4` emits `belt\tassign\t4\t...` without entering `Latched`.
/// - Clicking slot `1` arms Amber `PLACING` with the contextual controls strip directly above the belt.
/// - Quick `MMB` (`< 180 ms`, `< 4 px`) emits `belt\tpick`; hold-`MMB` (`>= 180 ms`) or dragged
///   `MMB` (`>= 4 px`) pans cleanly without triggering `belt\tpick`.
#[test]
fn visual_belt_caches_icons_drops_onto_slot_4_arms_and_quick_mmb_picks() {
    let surface = [1280, 720];
    let mut editor = Editor::new(BeltMockApp {
        host: BeltMockHost::new(),
    });
    editor.init_layout_for(surface);
    editor.step_ui_cpu(raw_input(surface, 0.0, Vec::new()), surface, 1.0 / 60.0);
    editor.step_ui_cpu(raw_input(surface, 0.02, Vec::new()), surface, 1.0 / 60.0);

    // 2 ready tiles uploaded once; 10 steady frames upload 0 duplicate icon textures.
    assert_eq!(editor.belt_icon_uploads(), 2);
    for f in 1..=10 {
        editor.step_ui_cpu(
            raw_input(surface, 0.02 + f as f64 * 0.016, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(
        editor.belt_icon_uploads(),
        2,
        "steady frames must upload 0 duplicate belt icon textures"
    );
    let belt_rect = editor.belt_rect().expect("persistent 9-slot belt painted");
    let slot4 = editor.belt_slot_rect(4).expect("slot 4 rect");
    let slot1 = editor.belt_slot_rect(1).expect("slot 1 rect");

    // Drag `.vox` asset onto slot 4 -> assigns slot 4 without entering Latched placement.
    editor.belt_state_mut().dragging = Some("assets/structures/demo.vox".to_owned());
    editor.step_ui_cpu(
        raw_input(
            surface,
            0.30,
            vec![
                egui::Event::PointerMoved(slot4.center()),
                egui::Event::PointerButton {
                    pos: slot4.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor.app().host.commands.last().map(String::as_str),
        Some("belt\tassign\t4\tassets/structures/demo.vox")
    );
    assert_eq!(
        editor.cursor(),
        Cursor::Free,
        "drop must not latch viewport"
    );
    assert!(
        editor.belt_state().armed_slot().is_none(),
        "drop must not arm placement"
    );
    // Refresh picks up tile 3 for slot 4 -> exactly 1 new upload (3 total).
    editor.step_ui_cpu(raw_input(surface, 0.32, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(editor.belt_icon_uploads(), 3);

    // Click slot 1 -> arms Amber PLACING with contextual strip directly above the belt.
    editor.step_ui_cpu(
        raw_input(
            surface,
            0.34,
            vec![
                egui::Event::PointerMoved(slot1.center()),
                egui::Event::PointerButton {
                    pos: slot1.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: slot1.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor.app().host.commands.last().map(String::as_str),
        Some("belt\tselect\t1")
    );
    editor.step_ui_cpu(raw_input(surface, 0.36, Vec::new()), surface, 1.0 / 60.0);
    let strip = editor
        .placement_bar_rect()
        .expect("contextual strip shown above belt when armed");
    assert!(
        strip.max.y <= belt_rect.min.y + 1.0,
        "contextual strip {strip:?} sits above belt {belt_rect:?}"
    );

    // Quick MMB (< 180 ms, < 4 px) in bare viewport triggers eyedropper (`belt\tpick`), while
    // hold-MMB (>= 180 ms) or dragged MMB (>= 4 px) pans cleanly without picking.
    let bare = egui::pos2(belt_rect.center().x, belt_rect.min.y - 120.0);
    let mmb = |ed: &mut Editor<BeltMockApp>, t0: f64, t1: f64, p0: egui::Pos2, p1: egui::Pos2| {
        ed.set_ui_time(t0);
        ed.handle_viewport_event(ViewportEvent::CursorMoved(p0));
        ed.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Middle,
            state: ElementState::Pressed,
        });
        ed.set_ui_time(t1);
        if p1 != p0 {
            ed.handle_viewport_event(ViewportEvent::CursorMoved(p1));
        }
        ed.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Middle,
            state: ElementState::Released,
        });
    };
    let picks = |ed: &Editor<BeltMockApp>| {
        ed.app()
            .host
            .commands
            .iter()
            .filter(|c| c.as_str() == "belt\tpick")
            .count()
    };
    mmb(&mut editor, 1.00, 1.08, bare, bare);
    assert_eq!(picks(&editor), 1, "quick MMB triggers eyedropper");
    mmb(&mut editor, 2.00, 2.30, bare, bare);
    mmb(&mut editor, 3.00, 3.05, bare, bare + egui::vec2(12.0, 0.0));
    assert_eq!(picks(&editor), 1, "hold/drag MMB pan must not pick");
}

struct MockMediaItem {
    id: u32,
    kind: String,
    pos: [f32; 3],
    density: f32,
    albedo: [f32; 3],
    peak_temp_k: f32,
    buoyancy: f32,
    radius: f32,
    height: f32,
    coupled_light: f32,
}

struct MediaPlacementMock {
    commands: Vec<String>,
    media_picker: String,
    armed_slot: Option<u32>,
    items: Vec<MockMediaItem>,
    next_id: u32,
    state_gen: u64,
}

impl MediaPlacementMock {
    fn new() -> Self {
        Self {
            commands: Vec::new(),
            media_picker: "none".to_owned(),
            armed_slot: None,
            items: Vec::new(),
            next_id: 1,
            state_gen: 1,
        }
    }
}

impl Host for MediaPlacementMock {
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
            "entry\tlights\tplace media\taction\tplace media: {}\t-\t-\t-\tnone|Fog Box|Smoke Plume|Fire Plume",
            self.media_picker
        ));
    }

    fn scene(&mut self, out: &mut Vec<String>) {
        out.push("node\trun\t-\trun\trun\tlights".to_owned());
        out.push("node\tmedia\trun\tmedia\tmedia\tlights".to_owned());
        for it in &self.items {
            out.push(format!(
                "node\tmedia-{}\tmedia\tmedia\t{} #{}\tlights",
                it.id, it.kind, it.id
            ));
        }
    }

    fn belt(&mut self, out: &mut Vec<String>) {
        for slot in 1..=9u32 {
            let state = if self.armed_slot == Some(slot) {
                "armed"
            } else {
                "holstered"
            };
            match slot {
                7 => out.push(format!("slot\t7\tmedia:fog\tFog Box\tM\tnone\t{state}")),
                8 => out.push(format!(
                    "slot\t8\tmedia:smoke\tSmoke Plume\tM\tnone\t{state}"
                )),
                9 => out.push(format!("slot\t9\tmedia:fire\tFire Plume\tM\tnone\t{state}")),
                _ => out.push(format!("slot\t{slot}\tnone\t-\t-\tnone\t{state}")),
            }
        }
    }

    fn belt_select(&mut self, slot: Option<u32>) -> String {
        let which = slot.map_or_else(|| "off".to_owned(), |s| s.to_string());
        self.commands.push(format!("belt\tselect\t{which}"));
        self.armed_slot = slot;
        self.state_gen += 1;
        format!("ok\tbelt\tselect\t{which}\tmedia:fire")
    }

    fn set(&mut self, label: Option<&str>, words: Option<&str>) -> String {
        let (Some(l), Some(w)) = (label, words) else {
            return err(2, "missing");
        };
        self.commands.push(format!("set\t{l}\t{w}"));
        if l == "place media" {
            self.media_picker = w.to_owned();
            self.state_gen += 1;
            return format!("ok\t{l}\t{l}: {w}");
        }
        err(2, "unknown")
    }

    fn media_list(&mut self, out: &mut Vec<String>) {
        for it in &self.items {
            out.push(format!(
                "media\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3},{:.3},{:.3}\t{:.1}\t{:.3}\t{:.3}\t{:.3}\t{:.1}",
                it.id,
                it.kind,
                it.pos[0],
                it.pos[1],
                it.pos[2],
                it.density,
                it.albedo[0],
                it.albedo[1],
                it.albedo[2],
                it.peak_temp_k,
                it.buoyancy,
                it.radius,
                it.height,
                it.coupled_light,
            ));
        }
    }

    fn media_add(&mut self, args: &[&str], out: &mut Vec<String>) {
        let kind = args.first().copied().unwrap_or("fire").to_owned();
        self.commands.push(format!("media\tadd\t{kind}"));
        let id = self.next_id;
        self.next_id += 1;
        let temp = if kind == "fire" { 2900.0 } else { 0.0 };
        self.items.push(MockMediaItem {
            id,
            kind: kind.clone(),
            pos: [3.0, 2.0, 1.0],
            density: 1.2,
            albedo: [0.16, 0.15, 0.14],
            peak_temp_k: temp,
            buoyancy: 1.85,
            radius: 0.45,
            height: 2.8,
            coupled_light: 650.0,
        });
        self.state_gen += 1;
        out.push(format!("ok\tmedia\tadd\t{id}\t{kind}"));
    }

    fn media_set(&mut self, args: &[&str], out: &mut Vec<String>) {
        if args.len() < 3 {
            out.push(err(3, "missing"));
            return;
        }
        self.commands
            .push(format!("media\tset\t{}\t{}\t{}", args[0], args[1], args[2]));
        let id: u32 = args[0].parse().unwrap_or(0);
        if let Some(it) = self.items.iter_mut().find(|v| v.id == id) {
            if let Ok(v) = args[2].parse::<f32>() {
                match args[1] {
                    "density" => it.density = v,
                    "peak_temp_k" => it.peak_temp_k = v,
                    "buoyancy" => it.buoyancy = v,
                    "radius" => it.radius = v,
                    "height" => it.height = v,
                    "coupled_light" => it.coupled_light = v,
                    _ => {}
                }
            }
            self.state_gen += 1;
            out.push(format!("ok\tmedia\tset\t{id}\t{}\t{}", args[1], args[2]));
        } else {
            out.push(err(3, "missing id"));
        }
    }

    fn media_remove(&mut self, id: &str, out: &mut Vec<String>) {
        self.commands.push(format!("media\tremove\t{id}"));
        let parsed: u32 = id.parse().unwrap_or(0);
        self.items.retain(|v| v.id != parsed);
        self.state_gen += 1;
        out.push(format!("ok\tmedia\tremove\t{parsed}"));
    }
}

struct MediaPlacementMockApp {
    host: MediaPlacementMock,
}

impl App for MediaPlacementMockApp {
    fn init(&mut self, _gpu: &Gpu) {}
    fn frame(&mut self, _gpu: &Gpu, _input: &Input, _dt: f32, _s: &wgpu::TextureView) -> Flow {
        Flow::Continue
    }
}

impl InspectApp for MediaPlacementMockApp {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        session.handle(line, &mut self.host, out);
    }
    fn glance(&self, _dt: f32) -> Option<Glance> {
        None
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
            placement: &[("place media", &[])],
            ..Roles::default()
        }
    }
    fn state_generation(&self) -> u64 {
        self.host.state_generation()
    }
}

/// Plan 0181 Phase 3 (`< 2 s`): selecting `Fire Plume` on the belt/placement strip, clicking in
/// the viewport to spawn it, and dragging Inspector `density` and `peak_temp_k` sliders emits
/// exact `media\t...` protocol commands (zero host entry literals in `apps/editor/src/`).
#[test]
fn media_placement_strip_belt_and_inspector_sliders_emit_protocol_commands() {
    let surface = [1280, 720];
    let mut editor = Editor::new(MediaPlacementMockApp {
        host: MediaPlacementMock::new(),
    });
    editor.init_layout_for(surface);
    // Initial sync: belt slots 7..=9 hold Fog Box, Smoke Plume, Fire Plume.
    editor.step_ui_cpu(raw_input(surface, 0.01, Vec::new()), surface, 1.0 / 60.0);
    editor.step_ui_cpu(raw_input(surface, 0.03, Vec::new()), surface, 1.0 / 60.0);
    let slot9 = editor
        .belt_slot_rect(9)
        .expect("belt slot 9 (Fire Plume) painted");

    // 1. Click belt slot 9 (`Fire Plume`) -> emits `belt\tselect\t9` and arms contextual strip.
    editor.step_ui_cpu(
        raw_input(
            surface,
            0.05,
            vec![
                egui::Event::PointerMoved(slot9.center()),
                egui::Event::PointerButton {
                    pos: slot9.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: slot9.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ),
        surface,
        1.0 / 60.0,
    );
    assert!(
        editor
            .app()
            .host
            .commands
            .iter()
            .any(|c| c == "belt\tselect\t9"),
        "clicking slot 9 must arm Fire Plume: {:?}",
        editor.app().host.commands
    );
    editor.step_ui_cpu(raw_input(surface, 0.07, Vec::new()), surface, 1.0 / 60.0);
    assert!(
        editor.placement_bar_rect().is_some(),
        "contextual placement strip must appear above belt when Fire Plume is armed"
    );

    // 2. Click inside bare 3D viewport -> spawns Fire Plume via `media\tadd\tfire` and selects `media-1`.
    let [sx, sy, sw, sh] = editor.scene_rect();
    let vp_center = egui::pos2(sx as f32 + sw as f32 * 0.5, sy as f32 + sh as f32 * 0.4);
    editor.handle_viewport_event(ViewportEvent::CursorMoved(vp_center));
    let consumed = editor.handle_viewport_event(ViewportEvent::MouseButton {
        button: MouseButton::Left,
        state: ElementState::Pressed,
    });
    assert_eq!(consumed, Some(true));
    assert!(
        editor
            .app()
            .host
            .commands
            .iter()
            .any(|c| c == "media\tadd\tfire"),
        "viewport click with Fire Plume armed must emit media add fire: {:?}",
        editor.app().host.commands
    );
    assert_eq!(editor.model().selected.as_deref(), Some("media-1"));
    assert_eq!(editor.model().tree.media.len(), 1);

    // 3. Drag Inspector `density` and `peak_temp_k` sliders directly in `egui` and assert exact
    // `media\tset\t1\t...` protocol commands are emitted.
    let ctx = egui::Context::default();
    let vol = editor.model().tree.media[0].clone();
    let run_panel = |time: f64, events: Vec<egui::Event>| -> Vec<String> {
        let mut out = Vec::new();
        let mut full = ctx.run_ui(raw_input([360, 400], time, events), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                svet_editor::ui::settings::draw_media_inspector(ui, &vol, &mut out);
            });
        });
        full.textures_delta.clear();
        out
    };
    assert!(run_panel(0.10, Vec::new()).is_empty());

    let mut emitted = Vec::new();
    let mut t = 0.12;
    for row_y in (40..112).step_by(8) {
        let p0 = egui::pos2(120.0, row_y as f32);
        let p1 = egui::pos2(175.0, row_y as f32);
        emitted.extend(run_panel(
            t,
            vec![
                egui::Event::PointerMoved(p0),
                egui::Event::PointerButton {
                    pos: p0,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ));
        t += 0.02;
        emitted.extend(run_panel(t, vec![egui::Event::PointerMoved(p1)]));
        t += 0.02;
        emitted.extend(run_panel(
            t,
            vec![egui::Event::PointerButton {
                pos: p1,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ));
        t += 0.02;
    }
    assert!(
        emitted
            .iter()
            .any(|c| c.starts_with("media\tset\t1\tdensity\t")),
        "dragging density slider must emit media set 1 density: {emitted:?}"
    );
    assert!(
        emitted
            .iter()
            .any(|c| c.starts_with("media\tset\t1\tpeak_temp_k\t")),
        "dragging peak_temp_k slider must emit media set 1 peak_temp_k: {emitted:?}"
    );
    // Forward emitted commands through the live editor session and verify host state updates.
    for cmd in &emitted {
        let rep = editor.send_inspect_line(cmd);
        assert!(
            rep.first()
                .is_some_and(|r| r.starts_with("ok\tmedia\tset\t1\t")),
            "expected ok media set for {cmd}, got {rep:?}"
        );
    }
    assert_ne!(editor.model().tree.media[0].density, 1.2);
    assert_ne!(editor.model().tree.media[0].peak_temp_k, 2900.0);
}
