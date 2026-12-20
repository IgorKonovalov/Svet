//! Viewport inspection overlays for `svet-editor` (Plan 0164 Phase 3):
//! - Top-down elevation/contour map driven by the `svet-inspect` `contour` verb.
//! - Draggable A/B vertical split comparing a pinned reference capture A against the live view B.

use svet_runtime::inspect::{CONTOUR_DEFAULT_SIZE, CONTOUR_DEFAULT_STEP, ElevationGrid};

/// High-visibility divider line colour separating pinned reference A (left) and live view B (right).
pub const DIVIDER_COLOR: egui::Color32 = egui::Color32::from_rgb(255, 220, 64);

/// Maximum height of the top-right viewport overlay bar in points (fits inside `OVERLAY_TOP = 24`).
pub const OVERLAY_BAR_HEIGHT: f32 = 22.0;

/// Half-width in points of the interactive drag strip centred on the A/B split divider.
const DIVIDER_HIT_HALF: f32 = 8.0;

/// Viewport textures handed to [`Chrome::panels_with_overlays`](crate::chrome::Chrome::panels_with_overlays).
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewportTextures {
    /// Live scene offscreen target (`B`).
    pub scene: Option<egui::TextureId>,
    /// Physical pixel dimensions of `scene`, used to UV-crop 1:1 while a splitter drags (ADR-0124).
    pub scene_size: Option<[u32; 2]>,
    /// Pinned reference capture (`A`), when captured.
    pub reference: Option<egui::TextureId>,
    /// Rasterized top-down elevation/contour map texture, when available.
    pub contour: Option<egui::TextureId>,
}

/// Computes the 1:1 texel draw rect, UV rect and whether a backdrop fill is needed when painting
/// a held offscreen scene texture of `tex_size` physical pixels into viewport rect `r` (`px` in
/// physical pixels at `ppp` pixels per point) during an active splitter drag (ADR-0124).
pub fn viewport_uv_crop(
    r: egui::Rect,
    px: [u32; 4],
    ppp: f32,
    tex_size: [u32; 2],
) -> (egui::Rect, egui::Rect, bool) {
    let tex_w = tex_size[0].max(1);
    let tex_h = tex_size[1].max(1);
    if px[2] == tex_w && px[3] == tex_h {
        return (
            r,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            false,
        );
    }
    let vis_w = px[2].min(tex_w);
    let vis_h = px[3].min(tex_h);
    let u_max = vis_w as f32 / tex_w as f32;
    let v_max = vis_h as f32 / tex_h as f32;
    let draw_rect =
        egui::Rect::from_min_size(r.min, egui::vec2(vis_w as f32 / ppp, vis_h as f32 / ppp));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(u_max, v_max));
    let needs_backdrop = px[2] > tex_w || px[3] > tex_h;
    (draw_rect, uv, needs_backdrop)
}

/// Interactive state for the editor viewport overlay bar.
#[derive(Clone, Debug)]
pub struct OverlayState {
    /// Whether the top-down elevation/contour map view is active.
    pub contour_on: bool,
    /// Contour line interval in voxels (`10` voxels = `1.0 m`).
    pub contour_interval: i32,
    /// Requested sample grid side length (`size x size`).
    pub contour_size: u32,
    /// Requested horizontal spacing between samples, in voxels.
    pub contour_step: u32,
    /// Latest decoded elevation grid received from `contour`.
    pub grid: Option<ElevationGrid>,
    /// Set whenever a fresh `contour` query should be issued to the hosted app.
    pub contour_dirty: bool,
    /// Whether a reference capture `A` is currently pinned on the GPU.
    pub pinned: bool,
    /// Set to capture the current live scene texture into reference `A` on this frame.
    pub pin_requested: bool,
    /// Whether the A/B vertical split slider is active (effective once `pinned` is true).
    pub ab_split_on: bool,
    /// Normalized vertical split divider in `[0.0, 1.0]` (`0.5` splits left A / right B evenly).
    pub split: f32,
    /// Last rendered screen rect of the overlay bar (kept out of fly-look click capture).
    pub last_bar_rect: Option<egui::Rect>,
    /// Last rendered screen rect of the A/B divider drag strip (kept out of fly-look click capture).
    pub last_divider_rect: Option<egui::Rect>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            contour_on: false,
            contour_interval: 10,
            contour_size: CONTOUR_DEFAULT_SIZE,
            contour_step: CONTOUR_DEFAULT_STEP,
            grid: None,
            contour_dirty: false,
            pinned: false,
            pin_requested: false,
            ab_split_on: false,
            split: 0.5,
            last_bar_rect: None,
            last_divider_rect: None,
        }
    }
}

impl OverlayState {
    /// Requests pinning the current live scene target as reference frame `A` and enables A/B split.
    pub fn pin_reference(&mut self) {
        self.pin_requested = true;
        self.ab_split_on = true;
    }

    /// Clears the pinned reference frame `A` and turns off the A/B split slider.
    pub fn clear_reference(&mut self) {
        self.pinned = false;
        self.pin_requested = false;
        self.ab_split_on = false;
        self.last_divider_rect = None;
    }

    /// Sets the A/B split divider fraction, clamped to `[0.0, 1.0]`.
    pub fn set_split(&mut self, frac: f32) {
        self.split = if frac.is_nan() {
            0.5
        } else {
            frac.clamp(0.0, 1.0)
        };
    }

    /// Toggles the top-down elevation/contour map view and marks the grid dirty when enabled.
    pub fn toggle_contour(&mut self) {
        self.set_contour(!self.contour_on);
    }

    /// Enables or disables the top-down elevation/contour map view.
    pub fn set_contour(&mut self, on: bool) {
        self.contour_on = on;
        if on {
            self.contour_dirty = true;
        }
    }

    /// Formats the `svet-inspect` command line that fetches the top-down elevation grid.
    pub fn contour_command(&self) -> String {
        format!("contour\t{}\t{}", self.contour_size, self.contour_step)
    }

    /// Decodes a `contour` reply into `self.grid`; returns `true` if a valid grid was applied.
    pub fn apply_contour_reply(&mut self, lines: &[String]) -> bool {
        self.contour_dirty = false;
        if let Some(grid) = ElevationGrid::parse_reply_lines(lines) {
            self.grid = Some(grid);
            true
        } else {
            false
        }
    }

    /// Whether a pointer position in points lies over the overlay bar or the A/B split drag strip.
    pub fn pointer_in_controls(&self, pos: egui::Pos2) -> bool {
        self.last_bar_rect.is_some_and(|r| r.contains(pos))
            || self.last_divider_rect.is_some_and(|r| r.contains(pos))
    }

    /// Paints the scene rect (`r`, physical pixel rect `px`) with normal view, A/B vertical split,
    /// or top-down elevation/contour map, and handles divider dragging. Returns `true` if the
    /// divider was dragged this frame.
    pub fn paint_viewport(
        &mut self,
        ui: &mut egui::Ui,
        r: egui::Rect,
        px: [u32; 4],
        ppp: f32,
        textures: ViewportTextures,
        basis: Option<[[f32; 3]; 3]>,
    ) -> bool {
        self.last_divider_rect = None;
        if self.contour_on {
            if let Some(id) = textures.contour {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(id, r, uv, egui::Color32::WHITE);
                draw_camera_marker(ui.painter(), r, basis);
            } else {
                ui.painter()
                    .rect_filled(r, 0.0, egui::Color32::from_rgb(20, 24, 30));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "top-down contour map unavailable",
                    egui::FontId::monospace(13.0),
                    egui::Color32::LIGHT_GRAY,
                );
            }
            return false;
        }

        if self.ab_split_on
            && self.pinned
            && let (Some(id_a), Some(id_b)) = (textures.reference, textures.scene)
        {
            let w_px = px[2].max(1);
            let cut_px = ((w_px as f32) * self.split.clamp(0.0, 1.0)).round() as u32;
            let cut_px = cut_px.min(w_px);
            let u = cut_px as f32 / w_px as f32;
            let split_x = r.min.x + cut_px as f32 / ppp;

            if cut_px > 0 {
                let left_rect = egui::Rect::from_min_max(r.min, egui::pos2(split_x, r.max.y));
                let left_uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(u, 1.0));
                ui.painter()
                    .image(id_a, left_rect, left_uv, egui::Color32::WHITE);
            }
            if cut_px < w_px {
                let right_rect = egui::Rect::from_min_max(egui::pos2(split_x, r.min.y), r.max);
                let right_uv = egui::Rect::from_min_max(egui::pos2(u, 0.0), egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(id_b, right_rect, right_uv, egui::Color32::WHITE);
            }

            ui.painter().line_segment(
                [egui::pos2(split_x, r.min.y), egui::pos2(split_x, r.max.y)],
                egui::Stroke::new(2.0, DIVIDER_COLOR),
            );

            // Interactive drag strip across the scene below the top overlay bar.
            let handle_rect = egui::Rect::from_min_max(
                egui::pos2(
                    (split_x - DIVIDER_HIT_HALF).max(r.min.x),
                    r.min.y + OVERLAY_BAR_HEIGHT,
                ),
                egui::pos2((split_x + DIVIDER_HIT_HALF).min(r.max.x), r.max.y),
            );
            self.last_divider_rect = Some(handle_rect);
            let resp = ui.interact(
                handle_rect,
                ui.make_persistent_id("ab_split_divider"),
                egui::Sense::drag(),
            );
            if resp.dragged()
                && let Some(ptr) = ui.ctx().pointer_latest_pos()
                && r.width() > 0.0
            {
                self.set_split((ptr.x - r.min.x) / r.width());
                return true;
            }
            return false;
        }

        if let Some(id) = textures.scene {
            let tex_size = textures.scene_size.unwrap_or([px[2], px[3]]);
            let (draw_rect, uv, needs_backdrop) = viewport_uv_crop(r, px, ppp, tex_size);
            if needs_backdrop {
                ui.painter().rect_filled(r, 0.0, egui::Color32::BLACK);
            }
            ui.painter().image(id, draw_rect, uv, egui::Color32::WHITE);
        }
        false
    }

    /// Draws the compact right-aligned viewport overlay bar inside the top `22 pt` strip of
    /// `scene_rect`. Returns `true` if any toggle or button mutated overlay state.
    pub fn draw_bar(&mut self, ui: &mut egui::Ui, scene_rect: egui::Rect) -> bool {
        let bar_rect = egui::Rect::from_min_max(
            egui::pos2(scene_rect.min.x, scene_rect.min.y),
            egui::pos2(
                scene_rect.max.x,
                (scene_rect.min.y + OVERLAY_BAR_HEIGHT).min(scene_rect.max.y),
            ),
        );
        self.draw_bar_in(ui, bar_rect)
    }

    /// Draws the compact right-aligned viewport overlay bar inside `bar_rect`. Returns `true` if
    /// any toggle or button mutated overlay state.
    pub fn draw_bar_in(&mut self, ui: &mut egui::Ui, bar_rect: egui::Rect) -> bool {
        let mut changed = false;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 4.0;
        child.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
        let inner = child.horizontal(|ui| {
            let map_btn = ui.selectable_label(self.contour_on, "Top-down");
            if map_btn.clicked() {
                self.toggle_contour();
                changed = true;
            }
            if self.contour_on {
                if ui.small_button("Refresh").clicked() {
                    self.contour_dirty = true;
                    changed = true;
                }
                if let Some(grid) = &self.grid {
                    ui.monospace(format!("z {}..{}", grid.range[0], grid.range[1]));
                }
            }
            if self.pinned {
                if ui.small_button("Clear A").clicked() {
                    self.clear_reference();
                    changed = true;
                }
                let prev_split = self.split;
                ui.add(
                    egui::DragValue::new(&mut self.split)
                        .range(0.0..=1.0)
                        .speed(0.01)
                        .fixed_decimals(2)
                        .prefix("A/B "),
                );
                if (self.split - prev_split).abs() > f32::EPSILON {
                    changed = true;
                }
                if ui.selectable_label(self.ab_split_on, "A/B Split").clicked() {
                    self.ab_split_on = !self.ab_split_on;
                    changed = true;
                }
            }
            if ui.small_button("Pin A").clicked() {
                self.pin_reference();
                changed = true;
            }
        });
        self.last_bar_rect = Some(inner.response.rect);
        changed
    }
}

/// Rasterizes an [`ElevationGrid`] into an RGBA8 top-down elevation/contour map (`size x size`).
/// Elevations map onto a hypsometric ramp across `grid.range`, with dark contour bands every
/// `interval` voxels and darker index contours every `5 * interval` voxels.
pub fn render_contour_rgba(grid: &ElevationGrid, interval: i32) -> (u32, u32, Vec<u8>) {
    let side = grid.size.max(1) as usize;
    let step = interval.max(1);
    let major = step.saturating_mul(5);
    let z_min = grid.range[0];
    let z_span = (grid.range[1] - grid.range[0]).max(1) as f32;
    let mut out = vec![0u8; side * side * 4];

    for y in 0..side {
        for x in 0..side {
            let idx = y * side + x;
            let px = match grid.heights.get(idx).copied().flatten() {
                None => [24u8, 28, 36, 255],
                Some(z) => {
                    let t = ((z - z_min) as f32 / z_span).clamp(0.0, 1.0);
                    let mut rgb = hypsometric(t);
                    let band = z.div_euclid(step);
                    let major_band = z.div_euclid(major);
                    let east = (x + 1 < side)
                        .then(|| grid.heights.get(idx + 1).copied().flatten())
                        .flatten();
                    let south = (y + 1 < side)
                        .then(|| grid.heights.get(idx + side).copied().flatten())
                        .flatten();
                    let on_major = east.is_some_and(|e| e.div_euclid(major) != major_band)
                        || south.is_some_and(|s| s.div_euclid(major) != major_band);
                    let on_minor = east.is_some_and(|e| e.div_euclid(step) != band)
                        || south.is_some_and(|s| s.div_euclid(step) != band);
                    if on_major {
                        rgb = rgb.map(|c| (u16::from(c) * 4 / 10) as u8);
                    } else if on_minor {
                        rgb = rgb.map(|c| (u16::from(c) * 7 / 10) as u8);
                    }
                    [rgb[0], rgb[1], rgb[2], 255]
                }
            };
            let off = idx * 4;
            out[off..off + 4].copy_from_slice(&px);
        }
    }
    (side as u32, side as u32, out)
}

/// 5-stop hypsometric elevation ramp from deep teal (low) through olive/ochre to warm ivory (high).
fn hypsometric(t: f32) -> [u8; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.00, [34.0, 74.0, 108.0]),
        (0.25, [76.0, 132.0, 96.0]),
        (0.50, [164.0, 168.0, 102.0]),
        (0.75, [196.0, 134.0, 84.0]),
        (1.00, [238.0, 232.0, 218.0]),
    ];
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            return [
                (c0[0] + (c1[0] - c0[0]) * f).round() as u8,
                (c0[1] + (c1[1] - c0[1]) * f).round() as u8,
                (c0[2] + (c1[2] - c0[2]) * f).round() as u8,
            ];
        }
    }
    [238, 232, 218]
}

/// Draws a centre camera crosshair and optional forward heading arrow on the top-down contour map.
fn draw_camera_marker(painter: &egui::Painter, rect: egui::Rect, basis: Option<[[f32; 3]; 3]>) {
    let c = rect.center();
    let stroke = egui::Stroke::new(2.0, DIVIDER_COLOR);
    painter.circle_stroke(c, 5.0, stroke);
    if let Some([forward, _, _]) = basis {
        let len = (forward[0] * forward[0] + forward[1] * forward[1]).sqrt();
        if len > 1e-3 {
            let tip = c + egui::vec2(forward[0] / len, forward[1] / len) * 16.0;
            painter.line_segment([c, tip], stroke);
        }
    }
}
