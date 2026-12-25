//! The window's panels around the scene (ADR-0115), laid out with egui and holding no GPU
//! state: the main menu (File, then the fly-through's menus of actions by group, then Help),
//! the toolbar (the source, the profile, the view mode, the run's hold, the wheel's moves), the
//! status bar, the dock, the hierarchy on the left, the inspector on the right, and the scene
//! in the middle with the glance row and an axis gizmo over it. `F11` maximises the scene to
//! the whole window. What the menus and the toolbar hold comes from
//! `flythrough::inspect::roles` and the tree, so this source names no entry.

use crate::line::{EntryRow, Kind};
use crate::ui::bottom::Tab;
use crate::ui::import::{ImportModal, import_command, is_vox_path};
use crate::ui::overlay::{OVERLAY_BAR_HEIGHT, OverlayState, ViewportTextures};
use crate::ui::timing_hud::TimingHudUi;
use crate::ui::{ActivePlacement, Model, settings};
use std::path::{Path, PathBuf};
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

/// How the 3D scene viewport currently holds pointer and keyboard input (ADR-0124, Plan 0169
/// Phase 4b).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewInput {
    /// Free pointer for `egui` panels, splitters, pills and toolbar controls.
    #[default]
    Free,
    /// Right mouse button held over the scene viewport: temporary mouselook + `WASD`/`QE` + wheel
    /// speed until RMB release.
    RmbFly,
    /// Middle mouse button held over the scene viewport: camera pan until MMB release.
    MmbPan,
    /// Focused/latched engine input (LMB click in bare viewport, `Tab` latch, or `F11` maximized):
    /// grabbed cursor + `WASD`/mouse active until `Esc` or `Tab` (`F11` disables `Tab` unfocus and
    /// exits maximized on `Esc`).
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
    /// `F11`: the scene takes the whole window with all panels and viewport pills hidden.
    pub full: bool,
    /// User toggle (`View -> viewport pills`) hiding viewport overlay pills outside `F11`.
    pub hide_pills: bool,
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
    /// Interactive viewport pill rects painted this frame (kept out of RMB/MMB flight capture).
    pub pill_rects: Vec<egui::Rect>,
    /// Top-right FPS/CPU/Bake/GPU timing pill rect painted this frame, if visible.
    pub timing_pill_rect: Option<egui::Rect>,
    /// Top-right `HUD` toggle badge rect next to the timing pill, if visible.
    pub timing_hud_pill_rect: Option<egui::Rect>,
    /// Floating collapsible `GPU time` and `CPU time` sparkline HUD state (Plan 0186).
    pub timing_hud: TimingHudUi,
    /// Axis gizmo bounding rect painted this frame, if visible.
    pub gizmo_rect: Option<egui::Rect>,
    /// Whether any resizable panel splitter (`dock`, `scene`, `inspector`) is currently being
    /// dragged; suppresses offscreen target reallocation until pointer release (ADR-0124).
    pub splitter_dragging: bool,
    /// In-editor `File -> Import .vox...` modal state (Plan 0170 Phase 3).
    pub import: ImportModal,
    /// OS file path currently dragged over the editor window (`WindowEvent::HoveredFile`).
    pub hovered_file: Option<PathBuf>,
    /// Active contextual bottom placement bar rect painted this frame, if placement is active.
    pub placement_bar_rect: Option<egui::Rect>,
}

/// Compact fixed-width right-aligned glance timing pill words: FPS, main-thread CPU, bake step
/// and GPU in milliseconds (constant column positions across `0..999` fps and `0.1..999.9` ms,
/// Plan 0186).
pub fn glance_words(g: &Glance) -> String {
    let opt = |v: Option<f32>| v.map_or_else(|| "    -".to_owned(), |v| format!("{v:>5.1}"));
    let fps = if g.frame_ms > 0.0 {
        1000.0 / g.frame_ms
    } else {
        0.0
    };
    format!(
        "{fps:>3.0} fps | CPU {:>5.1} | Bake {} | GPU {} ms",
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
    /// Sets `F11` maximised pure view: entering locks focus/grab into the engine, exiting restores
    /// the editor chrome with a free cursor (Plan 0169 Phase 4b).
    pub fn set_full(&mut self, full: bool) {
        if self.full == full {
            return;
        }
        self.full = full;
        self.view_input = if full {
            ViewInput::Latched
        } else {
            ViewInput::Free
        };
    }

    /// `F11`: the scene takes the whole window (hiding panels and viewport pills and locking
    /// engine focus), or restores them with a free cursor.
    pub fn toggle_full(&mut self) {
        self.set_full(!self.full);
    }

    /// Whether viewport overlay pills, overlay bar, and axis gizmo are drawn this frame.
    pub fn pills_visible(&self) -> bool {
        !self.full && !self.hide_pills
    }

    /// Whether `pos` (in logical points) hits any viewport pill or overlay control.
    pub fn pointer_in_viewport_ui(&self, pos: egui::Pos2) -> bool {
        self.overlay.pointer_in_controls(pos) || self.pill_rects.iter().any(|r| r.contains(pos))
    }

    /// Whether `pos` (in logical points) lies within `guard_pt` of any resizable panel splitter
    /// seam bordering `scene_rect`, keeping splitter grabs immune to viewport LMB/RMB focus.
    pub fn pointer_in_splitter_margin(
        &self,
        pos: egui::Pos2,
        scene_rect: egui::Rect,
        guard_pt: f32,
    ) -> bool {
        if self.full || !self.layout.resizable || guard_pt <= 0.0 {
            return false;
        }
        let near_left = self.layout.left > 0.0 && (pos.x - scene_rect.min.x).abs() <= guard_pt;
        let near_right = self.layout.right > 0.0 && (scene_rect.max.x - pos.x).abs() <= guard_pt;
        let near_bottom = self.layout.dock > 0.0 && (scene_rect.max.y - pos.y).abs() <= guard_pt;
        near_left || near_right || near_bottom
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
        self.pill_rects.clear();
        self.timing_pill_rect = None;
        self.timing_hud_pill_rect = None;
        self.gizmo_rect = None;
        self.placement_bar_rect = None;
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
                let mut textures = textures;
                if !self.splitter_dragging {
                    // Outside an active splitter drag, `fit_scene` commits `[px[2], px[3]]`
                    // before `paint` runs so the texture matches `r` 1:1 on this frame.
                    textures.scene_size = None;
                }
                overlay_changed |= self
                    .overlay
                    .paint_viewport(ui, r, px, ppp, textures, self.basis);
                if self.pills_visible() {
                    overlay_changed |= self.draw_viewport_pills(ui, r, &mut send);
                } else {
                    self.overlay.last_bar_rect = None;
                    if self.full && self.timing_hud.visible {
                        let _ = self.draw_timing_pill(ui, r, r.min.y + 6.0);
                    }
                }
                if self.timing_hud.visible {
                    let cards =
                        self.timing_hud
                            .draw(ui, r, self.placement_bar_rect, self.gizmo_rect);
                    self.pill_rects.extend(cards);
                } else {
                    self.timing_hud.clear_painted();
                }
                if let Some(hovered) = self.hovered_file.as_deref() {
                    draw_drop_overlay(ui.painter(), r, hovered);
                }
            });
        if !self.full {
            if let Some(line) = self.import.draw(ui.ctx()) {
                send.push(line);
            }
            if self.keys {
                self.keys_window(ui);
            }
        }
        (send, px, overlay_changed)
    }

    /// Draws the unified top-right timing pill (`FPS | CPU | Bake | GPU | HUD`) inside `r` at
    /// `right_top_y`, returning the next vertical anchor below it. Clicking the main readout
    /// toggles the Timing HUD (and opens the Profiler tab outside `F11`); clicking the right-edge
    /// `HUD` segment toggles only the floating Timing HUD.
    fn draw_timing_pill(&mut self, ui: &mut egui::Ui, r: egui::Rect, mut right_top_y: f32) -> f32 {
        const PILL_PAD: f32 = 6.0;
        let pill_bg = egui::Color32::from_rgba_unmultiplied(16, 18, 24, 210);
        let pill_stroke =
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(90, 98, 115, 140));
        if let Some(g) = &self.glance {
            let font = egui::FontId::monospace(12.0);
            let hud_font = egui::FontId::monospace(11.0);
            let pad = egui::vec2(7.0, 3.0);
            let galley = ui
                .painter()
                .layout_no_wrap(g.clone(), font, egui::Color32::WHITE);
            let hud_color = if self.timing_hud.visible {
                egui::Color32::from_rgb(138, 196, 255)
            } else {
                egui::Color32::from_rgb(168, 176, 192)
            };
            let hud_galley = ui
                .painter()
                .layout_no_wrap("HUD".to_owned(), hud_font, hud_color);
            let hud_seg_w = hud_galley.size().x + 12.0;
            let main_w = galley.size().x + pad.x * 2.0;
            let total_w = main_w + hud_seg_w;
            let row_h = galley.size().y.max(hud_galley.size().y) + pad.y * 2.0;
            let pill_rect = egui::Rect::from_min_size(
                egui::pos2((r.max.x - PILL_PAD - total_w).max(r.min.x), right_top_y),
                egui::vec2(total_w, row_h),
            );
            let main_rect = egui::Rect::from_min_max(
                pill_rect.min,
                egui::pos2(
                    (pill_rect.max.x - hud_seg_w).max(pill_rect.min.x),
                    pill_rect.max.y,
                ),
            );
            let hud_rect = egui::Rect::from_min_max(
                egui::pos2(main_rect.max.x, pill_rect.min.y),
                pill_rect.max,
            );
            let main_resp = ui
                .interact(
                    main_rect,
                    ui.make_persistent_id("viewport_timing_pill"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Toggle Timing HUD and open Profiler tab");
            let hud_resp = ui
                .interact(
                    hud_rect,
                    ui.make_persistent_id("viewport_timing_hud_chip"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Toggle floating GPU/CPU Timing HUD");
            let stroke = if main_resp.hovered() || hud_resp.hovered() || self.timing_hud.visible {
                egui::Stroke::new(1.0, egui::Color32::from_rgb(130, 178, 250))
            } else {
                pill_stroke
            };
            ui.painter()
                .rect(pill_rect, 6.0, pill_bg, stroke, egui::StrokeKind::Inside);
            if self.timing_hud.visible {
                ui.painter().rect_filled(
                    hud_rect.shrink(1.0),
                    4.0,
                    egui::Color32::from_rgba_unmultiplied(36, 62, 102, 210),
                );
            }
            ui.painter().line_segment(
                [
                    egui::pos2(main_rect.max.x, pill_rect.min.y + 3.0),
                    egui::pos2(main_rect.max.x, pill_rect.max.y - 3.0),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(90, 98, 115, 140)),
            );
            ui.painter()
                .galley(main_rect.min + pad, galley, egui::Color32::WHITE);
            ui.painter().galley(
                hud_rect.center() - hud_galley.size() * 0.5,
                hud_galley,
                egui::Color32::WHITE,
            );
            if main_resp.clicked() {
                self.timing_hud.visible = !self.timing_hud.visible;
                if !self.full {
                    self.model.bottom.tab = Tab::Profiler;
                    if self.layout.dock <= 0.0 {
                        self.layout.dock = Layout::default().dock;
                    }
                }
            }
            if hud_resp.clicked() {
                self.timing_hud.visible = !self.timing_hud.visible;
            }

            self.timing_pill_rect = Some(pill_rect);
            self.timing_hud_pill_rect = Some(hud_rect);
            self.pill_rects.push(pill_rect);
            right_top_y = pill_rect.max.y + 4.0;
        }
        right_top_y
    }

    /// Draws the toggleable `egui` viewport pills over `r` (ADR-0124, Plan 0169 Phase 4b):
    /// top-right FPS/CPU/Bake/GPU timing pill + overlay bar + axis gizmo, and bottom placement
    /// belt bar from `roles.wheel`. (`source / profile / view` live exclusively in the top bar.)
    fn draw_viewport_pills(
        &mut self,
        ui: &mut egui::Ui,
        r: egui::Rect,
        send: &mut Vec<String>,
    ) -> bool {
        const PILL_PAD: f32 = 6.0;
        let pill_bg = egui::Color32::from_rgba_unmultiplied(16, 18, 24, 210);
        let pill_stroke =
            egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(90, 98, 115, 140));
        let pill_frame = egui::Frame::NONE
            .fill(pill_bg)
            .stroke(pill_stroke)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(6, 2));

        // 1. Unified top-right timing pill (`FPS | CPU | Bake | GPU | HUD`).
        let mut right_top_y = self.draw_timing_pill(ui, r, r.min.y + PILL_PAD);

        // 3. Top-right overlay controls (Pin A, A/B Split, Top-down) right below timing pill.
        let bar_rect = egui::Rect::from_min_max(
            egui::pos2(r.min.x, right_top_y),
            egui::pos2(
                (r.max.x - PILL_PAD).max(r.min.x),
                (right_top_y + OVERLAY_BAR_HEIGHT).min(r.max.y),
            ),
        );
        let overlay_changed = self.overlay.draw_bar_in(ui, bar_rect);
        right_top_y = bar_rect.max.y + 4.0;

        // 4. Top-right axis gizmo under the timing pill and overlay bar.
        if let Some(b) = self.basis {
            let center = egui::pos2(
                (r.max.x - 36.0).max(r.min.x + 36.0),
                (right_top_y + 32.0).min(r.max.y - 36.0),
            );
            gizmo(ui.painter(), center, b);
            self.gizmo_rect = Some(egui::Rect::from_center_size(center, egui::vec2(68.0, 68.0)));
        }

        // 5. Contextual viewport placement bar (only while a picker in `roles.placement` is
        // active; replaces the always-on bottom belt pill, Plan 0170 Phase 3).
        if let Some(active) = self.model.active_placement(&self.roles)
            && r.height() > 64.0
        {
            self.draw_placement_bar(ui, r, &pill_frame, &active, send);
        }

        overlay_changed
    }

    /// Draws the contextual bottom placement bar inside `r` purely from `roles.placement` and
    /// `self.model.tree.entries` (ADR-0115 part 4, Plan 0170 Phase 3).
    fn draw_placement_bar(
        &mut self,
        ui: &mut egui::Ui,
        r: egui::Rect,
        pill_frame: &egui::Frame,
        active: &ActivePlacement,
        send: &mut Vec<String>,
    ) {
        let bar_h = 28.0;
        let bar_w = (r.width() - 24.0).clamp(160.0, 720.0);
        let bar_rect = egui::Rect::from_min_size(
            egui::pos2(r.center().x - bar_w * 0.5, r.max.y - bar_h - 6.0),
            egui::vec2(bar_w, bar_h),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let picker_idx = self
            .model
            .tree
            .entries
            .iter()
            .position(|e| e.label == active.picker);
        let control_indices: Vec<usize> = active
            .controls
            .iter()
            .filter_map(|label| {
                self.model
                    .tree
                    .entries
                    .iter()
                    .position(|e| e.label == *label)
            })
            .collect();
        let entries = &self.model.tree.entries;
        let inner = pill_frame.show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
            if control_indices.is_empty()
                && let Some(picker) = picker_idx.and_then(|i| entries.get(i))
            {
                ui.strong(&picker.label);
                ui.separator();
                for choice in picker
                    .choices
                    .iter()
                    .filter(|c| !c.eq_ignore_ascii_case("none"))
                {
                    let selected = choice == &active.value;
                    if ui.selectable_label(selected, choice).clicked() && !selected {
                        send.push(settings::set_choice(picker, choice));
                    }
                }
            } else {
                ui.strong(&active.value);
                ui.separator();
                for &idx in &control_indices {
                    let e = &entries[idx];
                    let enabled = e.needs.is_none();
                    ui.add_enabled_ui(enabled, |ui| draw_placement_control(ui, e, send));
                }
            }
            if ui.small_button("Exit (None)").clicked() {
                send.push(format!("set\t{}\tnone", active.picker));
            }
        });
        let rect = inner.response.rect;
        self.placement_bar_rect = Some(rect);
        self.pill_rects.push(rect);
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
            let roles = self.roles;
            sized(egui::Panel::left("scene"), l.left, l.resizable).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                send.extend(self.model.draw_scene_with_roles(ui, &roles));
            });
            self.splitter_dragging |= panel_resize_dragged(ui, "scene");
        }
        let roles = self.roles;
        let held = self.held;
        sized(egui::Panel::right("inspector"), l.right, l.resizable).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            send.extend(self.model.draw_with_roles_and_held(ui, &roles, held));
        });
        self.splitter_dragging |= panel_resize_dragged(ui, "inspector");
    }

    /// The main menu: File, the fly-through's menus, Help; then the input hint.
    fn menus(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        ui.strong("svet-editor");
        ui.menu_button("File", |ui| {
            if ui.button("Import .vox...").clicked() {
                self.import.open_default();
                ui.close();
            }
            let mut kind = "";
            for (k, path) in &self.model.tree.files {
                if k != kind {
                    kind = k;
                    ui.separator();
                    ui.weak(k.as_str());
                }
                if ui.button(path.as_str()).clicked() {
                    let p = Path::new(path.as_str());
                    if is_vox_path(p) {
                        send.push(import_command(p, false));
                    } else {
                        send.push(format!("open\t{path}"));
                    }
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("the project tab").clicked() {
                self.model.bottom.tab = Tab::Project;
                ui.close();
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
                    let enabled = e.needs.is_none();
                    if !e.choices.is_empty() {
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.menu_button(&e.label, |ui| {
                                for choice in &e.choices {
                                    if ui.button(choice).clicked() {
                                        send.push(settings::set_choice(e, choice));
                                        ui.close();
                                    }
                                }
                            });
                        })
                        .response
                        .on_disabled_hover_text(e.needs.as_deref().unwrap_or_default());
                    } else {
                        let resp = ui
                            .add_enabled(enabled, egui::Button::new(&e.words))
                            .on_disabled_hover_text(e.needs.as_deref().unwrap_or_default());
                        let resp = if !e.keys.is_empty() {
                            resp.on_hover_text(&e.keys)
                        } else {
                            resp
                        };
                        if resp.clicked() {
                            send.push(settings::press(e));
                        }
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
            ViewInput::Free => {
                "Click view to focus (Esc/Tab frees), or hold RMB to fly, MMB to pan"
            }
            ViewInput::RmbFly => "Flying (RMB): WASD/QE move, wheel speed, release RMB to stop",
            ViewInput::MmbPan => "Panning (MMB): drag to pan, release MMB to stop",
            ViewInput::Latched => "Viewport focused: WASD/mouse active, Esc or Tab returns pointer",
        });
    }

    /// The View menu's own rows: maximised pure view, viewport pills and floating Timing HUD.
    fn view_items(&mut self, ui: &mut egui::Ui) {
        let mut full = self.full;
        if ui.checkbox(&mut full, "the view maximised (F11)").changed() {
            self.set_full(full);
        }
        let mut show_pills = !self.hide_pills;
        if ui.checkbox(&mut show_pills, "viewport pills").changed() {
            self.hide_pills = !show_pills;
        }
        ui.checkbox(&mut self.timing_hud.visible, "Timing HUD");
        ui.separator();
    }

    /// Play, pause and one tick.
    fn hold_items(&self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        const SIM_TIP: &str = "Pauses/steps 30 Hz entities, physics and world edits";
        ui.weak(self.run_words()).on_hover_text(SIM_TIP);
        for verb in ["play", "pause", "step"] {
            if ui.button(verb).on_hover_text(SIM_TIP).clicked() {
                send.push(verb.to_owned());
            }
        }
        ui.separator();
    }

    /// The toolbar: the single `source / profile / view` dropdowns (`roles.toolbar`), plus a
    /// compact amber paused badge ONLY when simulation is paused (full simulation clock controls
    /// live in the Inspector's simulation tab and `Run` menu, Plan 0193).
    fn toolbar(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        for &label in self.roles.toolbar {
            let Some(e) = self.model.tree.entries.iter().find(|e| e.label == label) else {
                continue;
            };
            let enabled = e.needs.is_none();
            ui.add_enabled_ui(enabled, |ui| {
                if !e.choices.is_empty() {
                    settings::draw_combo(ui, e, "toolbar_combo", false, send);
                } else if ui.button(&e.words).on_hover_text(&e.keys).clicked() {
                    send.push(settings::press(e));
                }
            })
            .response
            .on_disabled_hover_text(e.needs.as_deref().unwrap_or_default());
        }
        if let Some((true, tick)) = self.held {
            ui.separator();
            ui.colored_label(
                egui::Color32::from_rgb(245, 194, 86),
                egui::RichText::new(format!("Sim paused (tick {tick})")).monospace(),
            )
            .on_hover_text("Simulation is paused (30 Hz entities, physics and world edits)");
            if ui
                .small_button("Resume")
                .on_hover_text("Pauses/steps 30 Hz entities, physics and world edits")
                .clicked()
            {
                send.push("play".to_owned());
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

/// Renders one control entry inside the contextual viewport placement bar, dispatched strictly
/// by its protocol [`Kind`] and metadata so `svet-editor` names no host-specific entry.
fn draw_placement_control(ui: &mut egui::Ui, e: &EntryRow, send: &mut Vec<String>) {
    match e.kind {
        Kind::Flip if !e.choices.is_empty() => {
            let cur = settings::current_choice(e);
            for choice in &e.choices {
                let selected = choice == cur;
                if ui.selectable_label(selected, choice).clicked() && !selected {
                    send.push(settings::set_choice(e, choice));
                }
            }
        }
        Kind::Flip => {
            let on = e.words.ends_with(" on");
            if ui.selectable_label(on, &e.words).clicked() {
                send.push(settings::press(e));
            }
        }
        Kind::Number => {
            let cur = settings::first_number(&e.words).map(|v| v.round() as i32);
            if let Some((lo, hi)) = settings::range_of(&e.range) {
                let (min, max) = (lo.round() as i32, hi.round() as i32);
                if min <= max && max - min <= 8 {
                    for n in min..=max {
                        let selected = cur == Some(n);
                        if ui.selectable_label(selected, format!("{n}x")).clicked() && !selected {
                            send.push(settings::typed(e, &n.to_string()));
                        }
                    }
                    return;
                }
            }
            if ui.small_button(&e.words).clicked() {
                send.push(settings::press(e));
            }
        }
        Kind::Action => {
            if ui.small_button(&e.words).clicked() {
                send.push(settings::press(e));
            }
            if ui.small_button("90 deg").clicked() {
                for _ in 0..4 {
                    send.push(settings::press(e));
                }
            }
        }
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

/// The world's axes as the camera sees them around `center`: x red, y green, z blue, each the
/// axis's reach along the view's right and up.
fn gizmo(painter: &egui::Painter, center: egui::Pos2, [_, right, up]: [[f32; 3]; 3]) {
    let axes = [
        ("x", egui::Color32::from_rgb(230, 70, 70)),
        ("y", egui::Color32::from_rgb(90, 200, 90)),
        ("z", egui::Color32::from_rgb(90, 130, 240)),
    ];
    for (i, (name, color)) in axes.into_iter().enumerate() {
        let tip = center + egui::vec2(right[i], -up[i]) * 24.0;
        painter.line_segment([center, tip], egui::Stroke::new(2.0, color));
        let font = egui::FontId::monospace(11.0);
        painter.text(tip, egui::Align2::CENTER_CENTER, name, font, color);
    }
}

/// Translucent drop-zone banner painted over the 3D viewport while an OS file hovers over the
/// window (`WindowEvent::HoveredFile`, Plan 0170 Phase 3).
fn draw_drop_overlay(painter: &egui::Painter, r: egui::Rect, hovered: &Path) {
    let valid = is_vox_path(hovered);
    let fill = if valid {
        egui::Color32::from_rgba_unmultiplied(18, 42, 62, 190)
    } else {
        egui::Color32::from_rgba_unmultiplied(62, 36, 16, 190)
    };
    let stroke = if valid {
        egui::Stroke::new(2.0, egui::Color32::from_rgb(110, 210, 255))
    } else {
        egui::Stroke::new(2.0, egui::Color32::from_rgb(245, 180, 80))
    };
    let box_rect = r.shrink2(egui::vec2(
        (r.width() * 0.12).min(48.0),
        (r.height() * 0.12).min(48.0),
    ));
    painter.rect(box_rect, 10.0, fill, stroke, egui::StrokeKind::Inside);
    let name = hovered
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| hovered.to_string_lossy().into_owned());
    let text = if valid {
        format!("Drop .vox to import live:\n{name}")
    } else {
        format!("Only .vox files can be imported live:\n{name}")
    };
    painter.text(
        box_rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(18.0),
        egui::Color32::WHITE,
    );
}
