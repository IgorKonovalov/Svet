//! The window's panels around the scene (ADR-0115), laid out with egui and holding no GPU
//! state: the main menu (File, then the fly-through's menus of actions by group, then Help),
//! the toolbar (the source, the profile, the view mode, the run's hold, the wheel's moves), the
//! status bar, the dock, the hierarchy on the left, the inspector on the right, and the scene
//! in the middle with the glance row and an axis gizmo over it. `F11` maximises the scene to
//! the whole window. What the menus and the toolbar hold comes from
//! `flythrough::inspect::roles` and the tree, so this source names no entry.

use crate::line::{EntryRow, Kind};
use crate::ui::bottom::{GlanceAt, Tab};
use crate::ui::{Arm, Model, settings};
use flythrough::inspect::roles::{MENUS, TOOLBAR, WHEEL};

/// The fixed panels' sizes in points, each with its margins; the scene panel takes the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The menu bar over everything.
    pub top: f32,
    /// The toolbar under the menu bar; 0 leaves it out.
    pub tools: f32,
    /// The status bar under everything.
    pub bottom: f32,
    /// The dock (project, console, log, readings) under the scene, over the status bar: its
    /// start height when `resizable`; 0 leaves it out.
    pub dock: f32,
    /// The hierarchy on the left, between the bars: its start width when `resizable`; 0 leaves
    /// it out.
    pub left: f32,
    /// The inspector on the right, between the bars: its start width when `resizable`.
    pub right: f32,
    /// Whether the dock's and the side panels' edges drag.
    pub resizable: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            top: 24.0,
            tools: 30.0,
            bottom: 24.0,
            dock: 200.0,
            left: 220.0,
            right: 360.0,
            resizable: true,
        }
    }
}

impl Layout {
    /// The scene panel's size in pixels in a window of `size` at one pixel per point, before
    /// the first layout reads it.
    pub fn scene_guess(&self, size: [u32; 2]) -> [u32; 2] {
        let w = (size[0] as f32 - self.left - self.right).max(1.0);
        let h = (size[1] as f32 - self.top - self.tools - self.bottom - self.dock).max(1.0);
        [w as u32, h as u32]
    }
}

/// How the view takes the input from the panels: an arm of the View menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewInput {
    /// A click in the view or `Tab`.
    #[default]
    ClickOrTab,
    /// `Tab` only: a click in the view is the panels'.
    TabOnly,
}

impl ViewInput {
    pub const ALL: [Self; 2] = [Self::ClickOrTab, Self::TabOnly];

    pub fn words(self) -> &'static str {
        match self {
            Self::ClickOrTab => "view input: a click or Tab",
            Self::TabOnly => "view input: Tab only",
        }
    }
}

/// The panels' state between frames.
#[derive(Debug, Default)]
pub struct Chrome {
    pub model: Model,
    pub layout: Layout,
    /// Whether the view has the input rather than the panels.
    pub view: bool,
    pub input: ViewInput,
    /// `F11`: the scene takes the whole window.
    pub full: bool,
    /// The last line a panel sent and its first reply.
    pub status: String,
    /// The run's last frame's glance row.
    pub glance: Option<String>,
    /// Whether the run's tick is held and the tick, as the run gave them this frame.
    pub held: Option<(bool, u64)>,
    /// The camera's forward, right and up axes, for the gizmo.
    pub basis: Option<[[f32; 3]; 3]>,
    /// The Help menu's keys window is open.
    pub keys: bool,
}

/// The glance row's words: the frame, the main thread, the bake thread and the GPU in
/// milliseconds, and the frames per second.
pub fn glance_words(g: &flythrough::inspect::Glance) -> String {
    let opt = |v: Option<f32>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"));
    let fps = if g.frame_ms > 0.0 {
        1000.0 / g.frame_ms
    } else {
        0.0
    };
    format!(
        "{:.1} ms  main {:.1}  bake {}  gpu {}  {fps:.0} fps",
        g.frame_ms,
        g.main_ms,
        opt(g.bake_ms),
        opt(g.gpu_ms)
    )
}

/// `rect` (points) in whole pixels at `ppp` pixels per point, inside `screen`: `[x, y, w, h]`,
/// at least 1 x 1.
pub fn snap(rect: egui::Rect, ppp: f32, screen: [u32; 2]) -> [u32; 4] {
    let px = |v: f32, max: u32| ((v * ppp).round().max(0.0) as u32).min(max);
    let x0 = px(rect.min.x, screen[0].saturating_sub(1));
    let y0 = px(rect.min.y, screen[1].saturating_sub(1));
    let x1 = px(rect.max.x, screen[0]).max(x0 + 1);
    let y1 = px(rect.max.y, screen[1]).max(y0 + 1);
    [x0, y0, x1 - x0, y1 - y0]
}

/// The side panel `panel` at `size` points: dragged from there when `resizable`, else fixed.
fn sized(panel: egui::Panel, size: f32, resizable: bool) -> egui::Panel {
    if resizable {
        panel.default_size(size).resizable(true)
    } else {
        panel.exact_size(size).resizable(false)
    }
}

impl Chrome {
    /// `F11`: the scene takes the whole window, or gives the panels back.
    pub fn toggle_full(&mut self) {
        self.full = !self.full;
    }

    /// The run's hold in words: `playing, tick N` or `paused at tick N`.
    pub fn run_words(&self) -> String {
        match self.held {
            Some((true, t)) => format!("paused at tick {t}"),
            Some((false, t)) => format!("playing, tick {t}"),
            None => "no run yet".to_owned(),
        }
    }

    /// The panels for one frame, into `ui`; the scene panel shows `scene` at the pixels it
    /// snaps to (`screen` the surface's size). Gives the lines the clicks send and the scene's
    /// rect in pixels, `[x, y, w, h]`.
    pub fn panels(
        &mut self,
        ui: &mut egui::Ui,
        scene: Option<egui::TextureId>,
        screen: [u32; 2],
    ) -> (Vec<String>, [u32; 4]) {
        let mut send = Vec::new();
        if !self.full {
            self.sides(ui, &mut send);
        }
        let mut px = [0; 4];
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let ppp = ui.ctx().pixels_per_point();
                px = snap(ui.max_rect(), ppp, screen);
                if let Some(id) = scene {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(px[0] as f32 / ppp, px[1] as f32 / ppp),
                        egui::vec2(px[2] as f32 / ppp, px[3] as f32 / ppp),
                    );
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(id, r, uv, egui::Color32::WHITE);
                }
                let over = self.model.bottom.glance_at == GlanceAt::View || self.full;
                if let (Some(g), true) = (&self.glance, over) {
                    let at = ui.max_rect().left_top() + egui::vec2(6.0, 4.0);
                    let font = egui::FontId::monospace(13.0);
                    ui.painter()
                        .text(at, egui::Align2::LEFT_TOP, g, font, egui::Color32::WHITE);
                }
                if let Some(b) = self.basis {
                    gizmo(ui.painter(), ui.max_rect(), b);
                }
            });
        if self.keys {
            self.keys_window(ui);
        }
        (send, px)
    }

    /// Every panel but the scene.
    fn sides(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        let l = self.layout;
        egui::Panel::top("bar")
            .exact_size(l.top)
            .resizable(false)
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| self.menus(ui, send));
            });
        if l.tools > 0.0 {
            egui::Panel::top("tools")
                .exact_size(l.tools)
                .resizable(false)
                .show(ui, |ui| ui.horizontal(|ui| self.toolbar(ui, send)));
        }
        egui::Panel::bottom("status")
            .exact_size(l.bottom)
            .resizable(false)
            .show(ui, |ui| {
                self.model
                    .draw_status(ui, self.glance.as_deref(), &self.status)
            });
        if l.dock > 0.0 {
            sized(egui::Panel::bottom("dock"), l.dock, l.resizable)
                .show(ui, |ui| send.extend(self.model.draw_dock(ui)));
        }
        if l.left > 0.0 {
            sized(egui::Panel::left("scene"), l.left, l.resizable)
                .show(ui, |ui| self.model.draw_scene(ui));
        }
        sized(egui::Panel::right("inspector"), l.right, l.resizable)
            .show(ui, |ui| send.extend(self.model.draw(ui)));
    }

    /// The main menu: File, the fly-through's menus, Help; then the input hint.
    fn menus(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        ui.strong("svet-editor");
        ui.menu_button("File", |ui| {
            let mut kind = "";
            for (k, path) in &self.model.tree.files {
                if k != kind {
                    kind = k;
                    ui.separator();
                    ui.weak(k.as_str());
                }
                if ui.button(path.as_str()).clicked() {
                    send.push(format!("open\t{path}"));
                }
            }
            ui.separator();
            if ui.button("the project tab").clicked() {
                self.model.bottom.tab = Tab::Project;
            }
        });
        for (name, groups) in MENUS {
            ui.menu_button(*name, |ui| {
                match *name {
                    "View" => self.view_items(ui),
                    "Run" => self.hold_items(ui, send),
                    _ => {}
                }
                let names: Vec<&str> = groups.iter().map(|g| g.name()).collect();
                for e in self
                    .model
                    .tree
                    .entries
                    .iter()
                    .filter(|e| e.kind == Kind::Action && names.contains(&e.group.as_str()))
                {
                    if ui.button(&e.words).on_hover_text(&e.keys).clicked() {
                        send.push(settings::press(e));
                    }
                }
            });
        }
        ui.menu_button("Help", |ui| {
            ui.checkbox(&mut self.keys, "the keys");
            ui.weak(format!(
                "svet-inspect protocol {}",
                flythrough::inspect::session::VERSION
            ));
        });
        ui.separator();
        // The View menu's arms as picked, so a still names them.
        for words in [
            self.model.arm.words(),
            self.model.bottom.glance_at.words(),
            self.input.words(),
        ] {
            ui.weak(words);
            ui.separator();
        }
        ui.weak(if self.view {
            "the view has the input: Esc or Tab gives it back"
        } else {
            match self.input {
                ViewInput::ClickOrTab => "Tab or a click in the view gives it the input",
                ViewInput::TabOnly => "Tab gives the view the input",
            }
        });
    }

    /// The View menu's arms and the maximised view.
    fn view_items(&mut self, ui: &mut egui::Ui) {
        for arm in Arm::ALL {
            ui.radio_value(&mut self.model.arm, arm, arm.words());
        }
        ui.separator();
        for at in GlanceAt::ALL {
            ui.radio_value(&mut self.model.bottom.glance_at, at, at.words());
        }
        ui.separator();
        for i in ViewInput::ALL {
            ui.radio_value(&mut self.input, i, i.words());
        }
        ui.separator();
        ui.checkbox(&mut self.full, "the view maximised (F11)");
        ui.separator();
    }

    /// Play, pause and one tick.
    fn hold_items(&self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        ui.weak(self.run_words());
        for verb in ["play", "pause", "step"] {
            if ui.button(verb).clicked() {
                send.push(verb.to_owned());
            }
        }
        ui.separator();
    }

    /// The toolbar: each of `TOOLBAR`'s entries as a button with its words, the hold, and the
    /// wheel's moves.
    fn toolbar(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        let find = |label: &str| -> Option<&EntryRow> {
            self.model.tree.entries.iter().find(|e| e.label == label)
        };
        for label in TOOLBAR {
            if let Some(e) = find(label)
                && ui.button(&e.words).on_hover_text(&e.keys).clicked()
            {
                send.push(settings::press(e));
            }
        }
        ui.separator();
        ui.monospace(self.run_words());
        let paused = self.held.is_some_and(|(p, _)| p);
        let (toggle, words) = if paused {
            ("play", "play")
        } else {
            ("pause", "pause")
        };
        if ui.button(words).clicked() {
            send.push(toggle.to_owned());
        }
        if ui.button("step one tick").clicked() {
            send.push("step".to_owned());
        }
        ui.separator();
        for label in WHEEL {
            if let Some(e) = find(label)
                && ui
                    .button(&e.words)
                    .on_hover_text("the wheel's move")
                    .clicked()
            {
                send.push(settings::press(e));
            }
        }
    }

    /// Help's keys: the window's own keys, then each entry's binds as the tree gives them.
    fn keys_window(&mut self, ui: &mut egui::Ui) {
        let mut open = self.keys;
        egui::Window::new("keys")
            .open(&mut open)
            .default_height(400.0)
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (k, does) in flythrough::hud::menu::FIXED_ROWS {
                        ui.monospace(format!("{k:<18}{does}"));
                    }
                    ui.separator();
                    for e in self
                        .model
                        .tree
                        .entries
                        .iter()
                        .filter(|e| !e.keys.is_empty())
                    {
                        ui.monospace(format!("{:<18}{}", e.keys, e.label));
                    }
                });
            });
        self.keys = open;
    }
}

/// The world's axes as the camera sees them, in `rect`'s bottom-left corner: x red, y green,
/// z blue, each the axis's reach along the view's right and up.
fn gizmo(painter: &egui::Painter, rect: egui::Rect, [_, right, up]: [[f32; 3]; 3]) {
    let center = rect.left_bottom() + egui::vec2(36.0, -36.0);
    let axes = [
        ("x", egui::Color32::from_rgb(230, 70, 70)),
        ("y", egui::Color32::from_rgb(90, 200, 90)),
        ("z", egui::Color32::from_rgb(90, 130, 240)),
    ];
    for (i, (name, color)) in axes.into_iter().enumerate() {
        let tip = center + egui::vec2(right[i], -up[i]) * 26.0;
        painter.line_segment([center, tip], egui::Stroke::new(2.0, color));
        let font = egui::FontId::monospace(11.0);
        painter.text(tip, egui::Align2::CENTER_CENTER, name, font, color);
    }
}
