//! The window's panels around the scene (ADR-0115), laid out with egui and holding no GPU
//! state: the main menu (File, then the fly-through's menus of actions by group, then Help),
//! the toolbar (the source, the profile, the view mode, the run's hold, the wheel's moves), the
//! status bar, the dock, the hierarchy on the left, the inspector on the right, and the scene
//! in the middle with the glance row and an axis gizmo over it. `F11` maximises the scene to
//! the whole window. What the menus and the toolbar hold comes from
//! `flythrough::inspect::roles` and the tree, so this source names no entry.

use crate::line::{EntryRow, Kind};
use crate::ui::bottom::Tab;
use crate::ui::overlay::{OverlayState, ViewportTextures};
use crate::ui::{Model, settings};
use svet_runtime::inspect::{Glance, Roles, VERSION};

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
        self.scene_guess_scaled(size, 1.0)
    }

    /// The scene panel's size in physical pixels in a window of `size` at `scale_factor` pixels
    /// per point (ADR-0124), matching [`snap`] on Frame 1 so HiDPI startup does not reallocate.
    pub fn scene_guess_scaled(&self, size: [u32; 2], scale_factor: f32) -> [u32; 2] {
        let ppp = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let screen_w_pt = size[0] as f32 / ppp;
        let screen_h_pt = size[1] as f32 / ppp;
        let rect = egui::Rect::from_min_max(
            egui::pos2(self.left, self.top + self.tools),
            egui::pos2(
                (screen_w_pt - self.right).max(self.left),
                (screen_h_pt - self.bottom - self.dock).max(self.top + self.tools),
            ),
        );
        let [_, _, w, h] = snap(rect, ppp, size);
        [w, h]
    }
}

/// How the 3D scene viewport currently holds pointer and keyboard input (ADR-0124).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewInput {
    /// Free pointer for `egui` panels, splitters, pills and Left-Click viewport tools.
    #[default]
    Free,
    /// Right mouse button held over the scene viewport: mouselook + `WASD`/`QE` + wheel speed
    /// until RMB release.
    RmbFly,
    /// Middle mouse button held over the scene viewport: camera pan until MMB release.
    MmbPan,
    /// `Tab` hands-free latch for trackpad flight or `Walk` playtesting until `Esc` or `Tab`.
    Latched,
}

impl ViewInput {
    /// Whether the viewport currently owns the grabbed cursor and flight input.
    pub fn active(self) -> bool {
        self != Self::Free
    }
}

/// The panels' state between frames.
#[derive(Debug, Default)]
pub struct Chrome {
    pub model: Model,
    pub layout: Layout,
    /// Host-supplied UI role hints (toolbar, wheel, main menus and fixed key rows).
    pub roles: Roles,
    /// How the 3D viewport currently holds pointer and keyboard input.
    pub view_input: ViewInput,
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
    /// Viewport inspection overlays (top-down contour map and A/B vertical split).
    pub overlay: OverlayState,
    /// Whether any resizable panel splitter (`dock`, `scene`, `inspector`) is currently being
    /// dragged; suppresses offscreen target reallocation until pointer release (ADR-0124).
    pub splitter_dragging: bool,
}

/// The glance row's words: the frame, the main thread, the bake thread and the GPU in
/// milliseconds, and the frames per second.
pub fn glance_words(g: &Glance) -> String {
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
        let (send, px, _) = self.panels_with_overlays(
            ui,
            ViewportTextures {
                scene,
                ..ViewportTextures::default()
            },
            screen,
        );
        (send, px)
    }

    /// As [`Self::panels`], with optional pinned reference `A` and top-down contour map textures.
    /// Returns `(send, scene_px, overlay_changed)`.
    pub fn panels_with_overlays(
        &mut self,
        ui: &mut egui::Ui,
        textures: ViewportTextures,
        screen: [u32; 2],
    ) -> (Vec<String>, [u32; 4], bool) {
        let mut send = Vec::new();
        self.splitter_dragging = false;
        if !self.full {
            self.sides(ui, &mut send);
        }
        let mut px = [0; 4];
        let mut overlay_changed = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let ppp = ui.ctx().pixels_per_point();
                px = snap(ui.max_rect(), ppp, screen);
                let r = egui::Rect::from_min_size(
                    egui::pos2(px[0] as f32 / ppp, px[1] as f32 / ppp),
                    egui::vec2(px[2] as f32 / ppp, px[3] as f32 / ppp),
                );
                overlay_changed |= self
                    .overlay
                    .paint_viewport(ui, r, px, ppp, textures, self.basis);
                if let Some(g) = &self.glance {
                    let at = ui.max_rect().left_top() + egui::vec2(6.0, 4.0);
                    let font = egui::FontId::monospace(13.0);
                    ui.painter()
                        .text(at, egui::Align2::LEFT_TOP, g, font, egui::Color32::WHITE);
                }
                if let Some(b) = self.basis {
                    gizmo(ui.painter(), ui.max_rect(), b);
                }
                overlay_changed |= self.overlay.draw_bar(ui, r);
            });
        if self.keys {
            self.keys_window(ui);
        }
        (send, px, overlay_changed)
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
            .frame(
                egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(8, 1)),
            )
            .show(ui, |ui| self.model.draw_status(ui, &self.status));
        if l.dock > 0.0 {
            sized(egui::Panel::bottom("dock"), l.dock, l.resizable).show(ui, |ui| {
                ui.set_min_height(ui.available_height());
                send.extend(self.model.draw_dock(ui));
            });
            self.splitter_dragging |= panel_resize_dragged(ui, "dock");
        }
        if l.left > 0.0 {
            sized(egui::Panel::left("scene"), l.left, l.resizable).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.model.draw_scene(ui);
            });
            self.splitter_dragging |= panel_resize_dragged(ui, "scene");
        }
        sized(egui::Panel::right("inspector"), l.right, l.resizable).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            send.extend(self.model.draw(ui));
        });
        self.splitter_dragging |= panel_resize_dragged(ui, "inspector");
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
        for &(name, groups) in self.roles.menus {
            ui.menu_button(name, |ui| {
                match name {
                    "View" => self.view_items(ui),
                    "Run" => self.hold_items(ui, send),
                    _ => {}
                }
                for e in self
                    .model
                    .tree
                    .entries
                    .iter()
                    .filter(|e| e.kind == Kind::Action && groups.contains(&e.group.as_str()))
                {
                    if ui.button(&e.words).on_hover_text(&e.keys).clicked() {
                        send.push(settings::press(e));
                    }
                }
            });
        }
        ui.menu_button("Help", |ui| {
            ui.checkbox(&mut self.keys, "the keys");
            ui.weak(format!("svet-inspect protocol {VERSION}"));
        });
        ui.separator();
        ui.weak(match self.view_input {
            ViewInput::Free => "Hold RMB in view to fly, MMB to pan, Tab to latch",
            ViewInput::RmbFly => "Flying (RMB): WASD/QE move, wheel speed, release RMB to stop",
            ViewInput::MmbPan => "Panning (MMB): drag to pan, release MMB to stop",
            ViewInput::Latched => "Latched flight: Esc or Tab returns pointer",
        });
    }

    /// The View menu's own row: the maximised view.
    fn view_items(&mut self, ui: &mut egui::Ui) {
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
        for label in self.roles.toolbar {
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
        for label in self.roles.wheel {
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
                    for (k, does) in self.roles.fixed_keys {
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

/// Whether `egui`'s internal resize handle for the panel named `name` is actively being dragged.
fn panel_resize_dragged(ui: &egui::Ui, name: &str) -> bool {
    let resize_id = ui
        .scope_id()
        .with_salt(egui::IdSalt::new(name))
        .with("__resize");
    ui.ctx().dragged_id() == Some(resize_id)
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
