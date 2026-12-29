//! Protocol-driven 9-slot visual thumbnail belt, icon texture cache and contextual placement
//! controls strip for `svet-editor` (ADR-0140, Plan 0198 Phase 4).
//!
//! Reads slot state exclusively from `svet-inspect` `slot` rows and caches `64x64` RGBA8 icon
//! textures once per `tile_id` (`0` duplicate steady-frame uploads). Names no host-specific
//! game items or menu entries (ADR-0115).

use crate::line::{EntryRow, Line, SlotRow};
use crate::ui::{ActivePlacement, settings};
use std::collections::HashMap;

/// Number of creative belt slots (`1..=9`).
pub const BELT_SLOTS: usize = 9;
/// Semantic Slate border/fill color for the holstered free-fly belt.
pub const SLATE_BORDER: egui::Color32 = egui::Color32::from_rgb(102, 118, 140);
/// Semantic Amber border color for active world placement (`PLACING`).
pub const AMBER_BORDER: egui::Color32 = egui::Color32::from_rgb(255, 204, 0);
/// Semantic Cyan border color for drag-and-drop belt assignment (`FILLING BELT`).
pub const CYAN_BORDER: egui::Color32 = egui::Color32::from_rgb(64, 230, 255);

/// Cached belt state populated from `svet-inspect` `belt` replies, plus active `Project` drag
/// state and painted slot hit rects.
#[derive(Debug, Default)]
pub struct BeltState {
    /// Current slots (`1..=9`, up to [`BELT_SLOTS`]) from the host's last `belt` reply.
    pub slots: Vec<SlotRow>,
    pending: Vec<SlotRow>,
    reading: bool,
    /// Asset path or token currently being dragged from the `Project` dock tab.
    pub dragging: Option<String>,
    /// Painted slot rects on the latest frame (indexed `0..9` for slots `1..=9`).
    pub slot_rects: [Option<egui::Rect>; BELT_SLOTS],
    /// Outer belt bar rect painted on the latest frame.
    pub belt_rect: Option<egui::Rect>,
    /// Last non-empty holstered slot highlighted for convenience.
    pub focus_slot: Option<u32>,
}

impl BeltState {
    /// Begins collecting a fresh `belt` reply sequence.
    pub fn begin(&mut self, line: &str) {
        if line == "belt" {
            self.pending.clear();
            self.reading = true;
        }
    }

    /// Consumes one parsed protocol line belonging to a `belt` query.
    pub fn take(&mut self, line: &Line) {
        if !self.reading {
            return;
        }
        match line {
            Line::Slot(s) => self.pending.push(s.clone()),
            Line::End => {
                self.reading = false;
                if !self.pending.is_empty() {
                    self.slots = std::mem::take(&mut self.pending);
                }
            }
            Line::Err { .. } => {
                self.reading = false;
                self.pending.clear();
            }
            _ => {}
        }
    }

    /// Returns the currently armed slot (if any).
    pub fn armed_slot(&self) -> Option<&SlotRow> {
        self.slots.iter().find(|s| s.armed)
    }

    /// Whether the belt has any slot rows advertised by the host.
    pub fn is_present(&self) -> bool {
        !self.slots.is_empty()
    }
}

/// Caches `64x64` RGBA8 icon textures in `egui` keyed by `tile_id` so steady frames upload `0`
/// duplicate textures.
#[derive(Default)]
pub struct BeltIconCache {
    textures: HashMap<u32, egui::TextureHandle>,
    uploads: u64,
}

impl std::fmt::Debug for BeltIconCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BeltIconCache")
            .field("cached", &self.textures.len())
            .field("uploads", &self.uploads)
            .finish()
    }
}

impl BeltIconCache {
    /// Total number of `egui` texture uploads performed across the session.
    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    /// Ensures every ready `tile_id` present in `belt.slots` is cached in `egui`, uploading each
    /// distinct `tile_id` at most once.
    pub fn sync<'a>(
        &mut self,
        ctx: &egui::Context,
        belt: &BeltState,
        mut fetch: impl FnMut(u32) -> Option<&'a [u8]>,
    ) {
        for slot in &belt.slots {
            let Some(tile_id) = slot.tile_id else {
                continue;
            };
            if self.textures.contains_key(&tile_id) {
                continue;
            }
            let Some(rgba) = fetch(tile_id) else {
                continue;
            };
            if rgba.len() != 64 * 64 * 4 {
                continue;
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], rgba);
            let handle = ctx.load_texture(
                format!("belt_tile_{tile_id}"),
                img,
                egui::TextureOptions::NEAREST,
            );
            self.textures.insert(tile_id, handle);
            self.uploads += 1;
        }
    }

    /// Cached `egui::TextureId` for `tile_id`, if uploaded.
    pub fn id(&self, tile_id: u32) -> Option<egui::TextureId> {
        self.textures.get(&tile_id).map(egui::TextureHandle::id)
    }
}

/// Output rects painted by [`draw_belt_and_controls`].
#[derive(Clone, Copy, Debug, Default)]
pub struct BeltPaint {
    pub belt_rect: Option<egui::Rect>,
    pub placement_bar_rect: Option<egui::Rect>,
}

/// Draws the persistent 9-slot visual thumbnail belt (when host reports belt slots) and the
/// contextual Amber placement controls strip directly above it (when placement is active),
/// replacing the legacy text-only placement bar (Plan 0198 Phase 4).
#[allow(
    clippy::too_many_arguments,
    reason = "single viewport painter coordinating belt state, icon cache, active placement and entries"
)]
pub fn draw_belt_and_controls(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    pill_frame: &egui::Frame,
    belt: &mut BeltState,
    icons: &BeltIconCache,
    active: Option<&ActivePlacement>,
    entries: &[EntryRow],
    show_belt_bar: bool,
    send: &mut Vec<String>,
) -> BeltPaint {
    let mut out = BeltPaint::default();
    belt.slot_rects = [None; BELT_SLOTS];
    belt.belt_rect = None;
    if viewport.height() <= 64.0 || viewport.width() <= 64.0 {
        return out;
    }

    let mut controls_bottom = viewport.max.y - 6.0;
    if show_belt_bar && belt.is_present() {
        let painted = draw_belt_bar(
            ui,
            viewport,
            controls_bottom,
            belt,
            icons,
            active.is_some(),
            send,
        );
        belt.belt_rect = Some(painted);
        out.belt_rect = Some(painted);
        controls_bottom = painted.min.y - 4.0;
    }

    let armed_belt = belt.armed_slot().cloned();
    if active.is_some() || armed_belt.is_some() {
        out.placement_bar_rect = Some(draw_controls_strip(
            ui,
            viewport,
            controls_bottom,
            pill_frame,
            active,
            armed_belt.as_ref(),
            entries,
            send,
        ));
    } else if let Some(payload) = belt.dragging.as_deref() {
        draw_drag_banner(ui, viewport, controls_bottom, payload);
    }

    out
}

fn draw_belt_bar(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    bottom_y: f32,
    belt: &mut BeltState,
    icons: &BeltIconCache,
    active_placement: bool,
    send: &mut Vec<String>,
) -> egui::Rect {
    let drag_active = belt.dragging.is_some();
    let armed = belt.armed_slot().is_some() || active_placement;
    let bar_stroke = if drag_active {
        CYAN_BORDER
    } else if armed {
        AMBER_BORDER
    } else {
        SLATE_BORDER
    };
    let slot_w = 50.0f32;
    let slot_h = 54.0f32;
    let gap = 4.0f32;
    let count = belt.slots.len().min(BELT_SLOTS);
    let total_w = (count as f32 * slot_w + (count.saturating_sub(1)) as f32 * gap + 18.0)
        .min((viewport.width() - 16.0).max(0.0));
    let bar_h = slot_h + 10.0;
    let bar_rect = egui::Rect::from_min_size(
        egui::pos2(viewport.center().x - total_w * 0.5, bottom_y - bar_h),
        egui::vec2(total_w, bar_h),
    );
    let frame = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(14, 17, 24, 224))
        .stroke(egui::Stroke::new(1.5, bar_stroke))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(6, 4));
    let pointer_pos = ui.ctx().input(|i| i.pointer.latest_pos());
    let pointer_released = ui.ctx().input(|i| i.pointer.any_released());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let resp = frame.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let mut drop_slot: Option<u32> = None;
        for (idx, slot) in belt.slots.iter().take(BELT_SLOTS).enumerate() {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(slot_w, slot_h), egui::Sense::click());
            belt.slot_rects[idx] = Some(rect);
            let hovered = response.hovered() || pointer_pos.is_some_and(|p| rect.contains(p));
            paint_slot_card(ui.painter(), rect, slot, icons, drag_active, hovered);
            if drag_active && hovered && pointer_released {
                drop_slot = Some(slot.slot);
            } else if response.clicked() && !drag_active {
                if slot.armed {
                    send.push("belt\tselect\toff".to_owned());
                } else if slot.item_id.is_some() {
                    belt.focus_slot = Some(slot.slot);
                    send.push(format!("belt\tselect\t{}", slot.slot));
                }
            }
        }
        if let Some(target_slot) = drop_slot
            && let Some(payload) = belt.dragging.take()
        {
            send.push(format!("belt\tassign\t{target_slot}\t{payload}"));
        }
    });
    if drag_active && pointer_released {
        belt.dragging = None;
    }
    resp.response.rect
}

fn paint_slot_card(
    painter: &egui::Painter,
    rect: egui::Rect,
    slot: &SlotRow,
    icons: &BeltIconCache,
    drag_active: bool,
    hovered: bool,
) {
    let (fill, stroke) = if drag_active {
        let bg = if hovered {
            egui::Color32::from_rgba_unmultiplied(24, 72, 92, 235)
        } else {
            egui::Color32::from_rgba_unmultiplied(18, 42, 56, 220)
        };
        (
            bg,
            egui::Stroke::new(if hovered { 2.0 } else { 1.2 }, CYAN_BORDER),
        )
    } else if slot.armed {
        (
            egui::Color32::from_rgba_unmultiplied(54, 42, 16, 235),
            egui::Stroke::new(2.0, AMBER_BORDER),
        )
    } else if hovered {
        (
            egui::Color32::from_rgba_unmultiplied(30, 36, 48, 225),
            egui::Stroke::new(1.2, egui::Color32::from_rgb(156, 174, 198)),
        )
    } else {
        (
            egui::Color32::from_rgba_unmultiplied(20, 24, 34, 215),
            egui::Stroke::new(1.0, SLATE_BORDER),
        )
    };
    painter.rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
    let digit_color = if drag_active {
        CYAN_BORDER
    } else if slot.armed {
        AMBER_BORDER
    } else {
        egui::Color32::from_rgb(185, 196, 212)
    };
    painter.text(
        egui::pos2(rect.min.x + 4.0, rect.min.y + 2.0),
        egui::Align2::LEFT_TOP,
        slot.slot.to_string(),
        egui::FontId::monospace(10.0),
        digit_color,
    );
    if !slot.kind.is_empty() && slot.kind != "-" {
        painter.text(
            egui::pos2(rect.max.x - 4.0, rect.min.y + 2.0),
            egui::Align2::RIGHT_TOP,
            &slot.kind,
            egui::FontId::monospace(10.0),
            egui::Color32::from_rgb(142, 158, 178),
        );
    }
    let thumb = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.center().y + 1.0),
        egui::vec2(30.0, 30.0),
    );
    if let Some(tid) = slot.tile_id.and_then(|id| icons.id(id)) {
        painter.image(
            tid,
            thumb,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else if slot.item_id.is_some() {
        let short: String = slot.label.chars().take(6).collect();
        painter.text(
            thumb.center(),
            egui::Align2::CENTER_CENTER,
            short,
            egui::FontId::monospace(9.5),
            egui::Color32::WHITE,
        );
    }
    if slot.item_id.is_some() {
        let short: String = slot.label.chars().take(7).collect();
        painter.text(
            egui::pos2(rect.center().x, rect.max.y - 2.0),
            egui::Align2::CENTER_BOTTOM,
            short,
            egui::FontId::monospace(8.5),
            if slot.armed {
                AMBER_BORDER
            } else {
                egui::Color32::from_rgb(200, 208, 220)
            },
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "renders contextual Amber controls strip directly above the belt"
)]
fn draw_controls_strip(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    bottom_y: f32,
    pill_frame: &egui::Frame,
    active: Option<&ActivePlacement>,
    armed_belt: Option<&SlotRow>,
    entries: &[EntryRow],
    send: &mut Vec<String>,
) -> egui::Rect {
    let strip_h = 28.0;
    let strip_w = (viewport.width() - 24.0).clamp(180.0, 720.0);
    let strip_rect = egui::Rect::from_min_size(
        egui::pos2(viewport.center().x - strip_w * 0.5, bottom_y - strip_h),
        egui::vec2(strip_w, strip_h),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(strip_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let amber_frame = egui::Frame::new()
        .fill(pill_frame.fill)
        .stroke(egui::Stroke::new(1.5, AMBER_BORDER))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 3));
    let inner = amber_frame.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
        let title = active
            .map(|a| a.value.as_str())
            .or_else(|| armed_belt.map(|s| s.label.as_str()))
            .unwrap_or("");
        ui.colored_label(AMBER_BORDER, format!("PLACING: {title}"));
        if let Some(act) = active {
            let picker_idx = entries.iter().position(|e| e.label == act.picker);
            let control_indices: Vec<usize> = act
                .controls
                .iter()
                .filter_map(|label| entries.iter().position(|e| e.label == *label))
                .collect();
            ui.separator();
            if control_indices.is_empty()
                && let Some(picker) = picker_idx.and_then(|i| entries.get(i))
            {
                for choice in picker
                    .choices
                    .iter()
                    .filter(|c| !c.eq_ignore_ascii_case("none"))
                {
                    let selected = choice == &act.value;
                    if ui.selectable_label(selected, choice).clicked() && !selected {
                        send.push(settings::set_choice(picker, choice));
                    }
                }
                if let Some(kind) = crate::ui::media_kind_token(&act.value)
                    && ui.small_button("Spawn").clicked()
                {
                    send.push(format!("media\tadd\t{kind}"));
                }
            } else {
                for &idx in &control_indices {
                    let e = &entries[idx];
                    let enabled = e.needs.is_none();
                    ui.add_enabled_ui(enabled, |ui| draw_placement_control(ui, e, send));
                }
            }
        } else if let Some(slot) = armed_belt
            && let Some(kind) = slot
                .item_id
                .as_deref()
                .and_then(|id| id.strip_prefix("media:"))
                .and_then(crate::ui::media_kind_token)
            && ui.small_button("Spawn").clicked()
        {
            send.push(format!("media\tadd\t{kind}"));
        }
        if ui.small_button("Exit (None)").clicked() {
            if let Some(act) = active {
                send.push(format!("set\t{}\tnone", act.picker));
            } else {
                send.push("belt\tselect\toff".to_owned());
            }
        }
    });
    inner.response.rect
}

fn draw_drag_banner(ui: &mut egui::Ui, viewport: egui::Rect, bottom_y: f32, payload: &str) {
    let strip_h = 24.0;
    let strip_w = (viewport.width() - 24.0).clamp(180.0, 420.0);
    let strip_rect = egui::Rect::from_min_size(
        egui::pos2(viewport.center().x - strip_w * 0.5, bottom_y - strip_h),
        egui::vec2(strip_w, strip_h),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(strip_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let cyan_frame = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(12, 34, 46, 224))
        .stroke(egui::Stroke::new(1.5, CYAN_BORDER))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 2));
    let name = std::path::Path::new(payload)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| payload.to_owned());
    let _ = cyan_frame.show(&mut child, |ui| {
        ui.colored_label(
            CYAN_BORDER,
            format!("FILLING BELT: drop {name} on slot 1-9"),
        );
    });
}

/// One compact inline widget inside the contextual placement controls strip, driven purely by
/// [`EntryRow`].
fn draw_placement_control(ui: &mut egui::Ui, e: &EntryRow, send: &mut Vec<String>) {
    match e.kind {
        crate::line::Kind::Number => {
            ui.label(&e.label);
            if ui.small_button("-").clicked() {
                send.push(format!("step\t{}\t-1", e.label));
            }
            ui.monospace(settings::current_choice(e));
            if ui.small_button("+").clicked() {
                send.push(format!("step\t{}\t+1", e.label));
            }
        }
        crate::line::Kind::Flip if !e.choices.is_empty() => {
            settings::draw_combo(ui, e, "placement_combo", false, send);
        }
        crate::line::Kind::Flip => {
            let mut on = e.words.ends_with(" on");
            if ui.checkbox(&mut on, &e.label).changed() {
                send.push(format!("flip\t{}", e.label));
            }
        }
        crate::line::Kind::Action => {
            if ui.small_button(&e.label).clicked() {
                send.push(format!("act\t{}", e.label));
            }
        }
    }
}
