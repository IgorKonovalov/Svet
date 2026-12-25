//! Pan/zoom horizontal mini-timeline across `Main`, `svet bake`, `gpu`, and `gpu bake` tracks
//! for the selected profiler frame (Plan 0171 Phase 3, ADR-0126). Uses cached zero-alloc
//! index-based track layouts and sub-pixel span culling so even giant settle frames draw well
//! under `< 0.1 ms`.

use super::graph::{DEFAULT_ARM_THRESHOLD_MS, effective_frame_ms, is_idle_sleep_frame, pass_color};
use super::table::{ScopeKey, display_thread_name};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::Arc;
use svet_runtime::profiler::{ProfilerFrame, ScopeCategory};

/// Minimum visible fraction of the frame (`200x` max zoom).
const MIN_VIEW_SPAN: f32 = 0.005;
/// Left gutter reserved for track labels (`Main`, `svet bake`, `gpu`, `gpu bake`).
const GUTTER_W: f32 = 74.0;
/// Top time ruler height in logical points.
const RULER_H: f32 = 16.0;
/// Height of one nested scope bar inside a track.
const BAR_H: f32 = 13.0;
/// Vertical gap between nested depth levels inside a track.
const BAR_GAP: f32 = 2.0;
/// Top/bottom padding around bars in a track.
const TRACK_PAD: f32 = 3.0;
/// Maximum nesting rows rendered per track in the compact mini-timeline.
const MAX_DEPTH: usize = 6;

/// Compact inline navigation shortcut hint displayed in the timeline header and tooltip.
pub const TIMELINE_SHORTCUT_HINT: &str =
    "Drag: pan | Ctrl+Wheel / W,S: zoom | Shift+Wheel / A,D: pan | Dbl-click: fit | 0: reset";

/// Screen-space hit record for a single painted span in the mini-timeline.
#[derive(Clone, Debug)]
pub struct TimelineSpanRect {
    pub scope_idx: Option<usize>,
    pub tid: u32,
    pub name: Arc<str>,
    pub track: Arc<str>,
    pub location: Option<Arc<str>>,
    pub start_rel_ms: f32,
    pub dur_ms: f32,
    pub start_frac: f32,
    pub end_frac: f32,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum TimelineDragMode {
    #[default]
    None,
    Pan,
    RulerSelect {
        start_x_frac: f32,
        cur_x_frac: f32,
    },
}

#[derive(Clone, Debug)]
struct SpanRef {
    scope_idx: Option<usize>,
    tid: u32,
    cat: ScopeCategory,
    start_ns: i64,
    end_ns: i64,
    depth: u32,
    synthetic_name: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
struct TrackLayout {
    label: Arc<str>,
    spans: Vec<SpanRef>,
    max_depth: u32,
}

#[derive(Clone, Debug, Default)]
struct CachedTimeline {
    key: Option<(u64, usize, usize, u32)>,
    origin_ns: i64,
    total_ns: i64,
    tracks: Vec<TrackLayout>,
}

/// Persistent pan/zoom state and hit-test geometry for the selected-frame mini-timeline.
#[derive(Clone, Debug)]
pub struct TimelineState {
    /// Visible horizontal window start as a fraction of the frame span (`0.0..1.0`).
    pub view_start: f32,
    /// Visible horizontal window end as a fraction of the frame span (`0.0..1.0`).
    pub view_end: f32,
    /// Screen rect of the timeline plot region from the last draw pass.
    pub last_plot_rect: Option<Rect>,
    /// Screen rect of the timeline time-ruler header from the last draw pass.
    pub last_ruler_rect: Option<Rect>,
    /// Painted spans from the last draw pass (deepest spans last for hit-testing).
    pub last_spans: Vec<TimelineSpanRect>,
    drag_mode: TimelineDragMode,
    cache: CachedTimeline,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            view_start: 0.0,
            view_end: 1.0,
            last_plot_rect: None,
            last_ruler_rect: None,
            last_spans: Vec::new(),
            drag_mode: TimelineDragMode::None,
            cache: CachedTimeline::default(),
        }
    }
}

impl TimelineState {
    /// Resets pan and zoom back to the full frame (`0.0..1.0`).
    pub fn reset(&mut self) {
        self.view_start = 0.0;
        self.view_end = 1.0;
    }

    /// Current horizontal zoom factor (`1.0` = full frame).
    pub fn zoom_factor(&self) -> f32 {
        1.0 / (self.view_end - self.view_start).clamp(MIN_VIEW_SPAN, 1.0)
    }

    /// Zooms by `factor` (`> 1.0` zooms in, `< 1.0` zooms out) around `anchor_frac` (`0.0..1.0`),
    /// keeping the timestamp under `anchor_frac` fixed on screen while within `[0.0, 1.0]`.
    pub fn zoom_around(&mut self, factor: f32, anchor_frac: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let span = (self.view_end - self.view_start).clamp(MIN_VIEW_SPAN, 1.0);
        let new_span = (span / factor).clamp(MIN_VIEW_SPAN, 1.0);
        let anchor = anchor_frac.clamp(0.0, 1.0);
        let pivot = self.view_start + anchor * span;
        let start = (pivot - anchor * new_span).clamp(0.0, 1.0 - new_span);
        self.view_start = start;
        self.view_end = (start + new_span).min(1.0);
    }

    /// Fits the visible horizontal window to `[f0, f1]` (in frame-fraction units `0.0..1.0`)
    /// with optional fractional padding on both sides (`pad_frac`, e.g. `0.08` for 8%).
    pub fn fit_fraction_range(&mut self, f0: f32, f1: f32, pad_frac: f32) {
        if !f0.is_finite() || !f1.is_finite() {
            return;
        }
        let lo = f0.min(f1).clamp(0.0, 1.0);
        let hi = f0.max(f1).clamp(0.0, 1.0);
        let raw_span = (hi - lo).max(0.0);
        let pad = (raw_span * pad_frac.max(0.0)).max(MIN_VIEW_SPAN * 0.25);
        let target_span = (raw_span + 2.0 * pad).clamp(MIN_VIEW_SPAN, 1.0);
        let center = 0.5 * (lo + hi);
        let start = (center - 0.5 * target_span).clamp(0.0, 1.0 - target_span);
        self.view_start = start;
        self.view_end = (start + target_span).min(1.0);
    }

    /// Pans horizontally by `delta_view_frac` of the current visible width.
    pub fn pan_by(&mut self, delta_view_frac: f32) {
        if !delta_view_frac.is_finite() {
            return;
        }
        let span = (self.view_end - self.view_start).clamp(MIN_VIEW_SPAN, 1.0);
        let start = (self.view_start - delta_view_frac * span).clamp(0.0, 1.0 - span);
        self.view_start = start;
        self.view_end = (start + span).min(1.0);
    }

    /// Returns the active frame duration spanned by the timeline's `0..1` axis, in milliseconds.
    pub fn total_ms(&self) -> f32 {
        self.cache.total_ns as f32 / 1e6
    }

    /// Returns the painted screen rect of the first span matching `name` from the last draw pass.
    pub fn span_rect_by_name(&self, name: &str) -> Option<Rect> {
        self.last_spans
            .iter()
            .find(|s| s.name.as_ref() == name)
            .map(|s| s.rect)
    }

    fn ensure_cache(&mut self, frame: &ProfilerFrame, threads: &[String]) {
        let key = (
            frame.index,
            frame.scopes.len(),
            frame.gpu_passes.len(),
            frame.wall_ms.to_bits(),
        );
        if self.cache.key != Some(key) {
            let (origin_ns, total_ns, tracks) = build_tracks(frame, threads);
            self.cache = CachedTimeline {
                key: Some(key),
                origin_ns,
                total_ns,
                tracks,
            };
        }
    }
}

/// Output of one [`draw_timeline`] pass.
#[derive(Clone, Debug, Default)]
pub struct TimelineOutput {
    pub clicked_key: Option<ScopeKey>,
}

fn track_priority(label: &str) -> (u8, &str) {
    match label {
        "Main" => (0, label),
        "svet bake" => (1, label),
        "gpu" => (2, label),
        "gpu bake" => (3, label),
        other => (4, other),
    }
}

fn span_color(cat: ScopeCategory, name: &str) -> Color32 {
    match cat {
        ScopeCategory::Gpu => {
            let pass = name.strip_prefix("gpu:").unwrap_or(name);
            pass_color(pass)
        }
        ScopeCategory::Engine => Color32::from_rgb(76, 174, 134),
        ScopeCategory::App => Color32::from_rgb(78, 146, 232),
        ScopeCategory::Wgpu => Color32::from_rgb(148, 126, 212),
    }
}

fn scope_key_at(frame: &ProfilerFrame, span: &SpanRef) -> ScopeKey {
    let Some(idx) = span.scope_idx else {
        return ScopeKey {
            tid: span.tid,
            path: vec![span.synthetic_name.as_deref().unwrap_or("").to_owned()],
        };
    };
    let s = &frame.scopes[idx];
    let mut rev_path = vec![s.name.to_string()];
    let mut want_depth = s.depth;
    let mut k = idx;
    while want_depth > 0 && k > 0 {
        k -= 1;
        let prev = &frame.scopes[k];
        if prev.tid != s.tid {
            break;
        }
        if prev.depth < want_depth {
            rev_path.push(prev.name.to_string());
            want_depth = prev.depth;
        }
    }
    rev_path.reverse();
    ScopeKey {
        tid: s.tid,
        path: rev_path,
    }
}

fn scope_key_for_hit(frame: &ProfilerFrame, hit: &TimelineSpanRect) -> ScopeKey {
    let Some(idx) = hit.scope_idx.filter(|&i| i < frame.scopes.len()) else {
        return ScopeKey {
            tid: hit.tid,
            path: vec![hit.name.to_string()],
        };
    };
    let s = &frame.scopes[idx];
    let mut rev_path = vec![s.name.to_string()];
    let mut want_depth = s.depth;
    let mut k = idx;
    while want_depth > 0 && k > 0 {
        k -= 1;
        let prev = &frame.scopes[k];
        if prev.tid != s.tid {
            break;
        }
        if prev.depth < want_depth {
            rev_path.push(prev.name.to_string());
            want_depth = prev.depth;
        }
    }
    rev_path.reverse();
    ScopeKey {
        tid: s.tid,
        path: rev_path,
    }
}

fn span_name<'a>(frame: &'a ProfilerFrame, span: &'a SpanRef) -> &'a str {
    span.scope_idx
        .and_then(|i| frame.scopes.get(i).map(|s| s.name.as_ref()))
        .or(span.synthetic_name.as_deref())
        .unwrap_or("")
}

fn span_name_arc(frame: &ProfilerFrame, span: &SpanRef) -> Arc<str> {
    span.scope_idx
        .and_then(|i| frame.scopes.get(i).map(|s| Arc::clone(&s.name)))
        .or_else(|| span.synthetic_name.as_ref().map(Arc::clone))
        .unwrap_or_else(|| Arc::from(""))
}

fn build_tracks(frame: &ProfilerFrame, threads: &[String]) -> (i64, i64, Vec<TrackLayout>) {
    let mut by_tid: Vec<(u32, Arc<str>, Vec<SpanRef>)> = threads
        .iter()
        .enumerate()
        .map(|(i, name)| (i as u32, Arc::from(display_thread_name(name)), Vec::new()))
        .collect();

    for (idx, s) in frame.scopes.iter().enumerate() {
        if s.depth as usize >= MAX_DEPTH {
            continue;
        }
        let item = SpanRef {
            scope_idx: Some(idx),
            tid: s.tid,
            cat: s.cat,
            start_ns: s.start_ns,
            end_ns: s.end_ns,
            depth: s.depth,
            synthetic_name: None,
        };
        if let Some(entry) = by_tid.iter_mut().find(|(t, _, _)| *t == s.tid) {
            entry.2.push(item);
        } else {
            let label: Arc<str> = if s.cat == ScopeCategory::Gpu {
                Arc::from("gpu")
            } else {
                Arc::from(format!("T{}", s.tid))
            };
            by_tid.push((s.tid, label, vec![item]));
        }
    }

    let has_gpu_spans = frame.scopes.iter().any(|s| s.cat == ScopeCategory::Gpu);
    if !has_gpu_spans && !frame.gpu_passes.is_empty() {
        let gpu_tid = by_tid.len() as u32;
        let mut cursor = frame.start_ns;
        let mut gpu_spans = Vec::with_capacity(frame.gpu_passes.len());
        for p in &frame.gpu_passes {
            let dur_ns = (f64::from(p.ms.max(0.0)) * 1e6).round() as i64;
            gpu_spans.push(SpanRef {
                scope_idx: None,
                tid: gpu_tid,
                cat: ScopeCategory::Gpu,
                start_ns: cursor,
                end_ns: cursor + dur_ns,
                depth: 0,
                synthetic_name: Some(Arc::from(format!("gpu:{}", p.name))),
            });
            cursor += dur_ns;
        }
        by_tid.push((gpu_tid, Arc::from("gpu"), gpu_spans));
        if let Some(bake_ms) = frame.bake_gpu_ms {
            let bake_tid = by_tid.len() as u32;
            let dur_ns = (f64::from(bake_ms.max(0.0)) * 1e6).round() as i64;
            by_tid.push((
                bake_tid,
                Arc::from("gpu bake"),
                vec![SpanRef {
                    scope_idx: None,
                    tid: bake_tid,
                    cat: ScopeCategory::Gpu,
                    start_ns: frame.start_ns,
                    end_ns: frame.start_ns + dur_ns,
                    depth: 0,
                    synthetic_name: Some(Arc::from("gpu:bake")),
                }],
            ));
        }
    }

    let mut tracks: Vec<TrackLayout> = by_tid
        .into_iter()
        .filter(|(_, label, spans)| {
            !spans.is_empty() || matches!(label.as_ref(), "Main" | "svet bake" | "gpu" | "gpu bake")
        })
        .map(|(_, label, spans)| {
            let max_depth = spans.iter().map(|s| s.depth).max().unwrap_or(0);
            TrackLayout {
                label,
                spans,
                max_depth,
            }
        })
        .collect();
    for canonical in ["Main", "svet bake", "gpu", "gpu bake"] {
        if !tracks.iter().any(|t| t.label.as_ref() == canonical) {
            tracks.push(TrackLayout {
                label: Arc::from(canonical),
                spans: Vec::new(),
                max_depth: 0,
            });
        }
    }
    tracks.sort_by(|a, b| track_priority(&a.label).cmp(&track_priority(&b.label)));

    let (origin_ns, total_ns) = if is_idle_sleep_frame(frame) {
        let active_ms = effective_frame_ms(frame);
        let active_ns = (f64::from(active_ms.max(0.0)) * 1e6).round() as i64;
        let mut first_span_ns: Option<i64> = None;
        for t in &tracks {
            for s in &t.spans {
                first_span_ns = Some(first_span_ns.map_or(s.start_ns, |cur| cur.min(s.start_ns)));
            }
        }
        let origin = first_span_ns.unwrap_or(frame.start_ns);
        let cluster_limit = origin.saturating_add(
            (f64::from(active_ms.max(DEFAULT_ARM_THRESHOLD_MS)) * 3.0 * 1e6).round() as i64,
        );
        let mut cluster_max = origin;
        let mut any_in_cluster = false;
        for t in &tracks {
            for s in &t.spans {
                if s.start_ns <= cluster_limit {
                    cluster_max = cluster_max.max(s.end_ns);
                    any_in_cluster = true;
                }
            }
        }
        let span_len = if any_in_cluster {
            (cluster_max - origin).max(0)
        } else {
            0
        };
        (origin, span_len.max(active_ns).max(1))
    } else {
        let mut min_ns = frame.start_ns;
        let mut max_ns = frame.end_ns;
        let mut saw_span = false;
        for t in &tracks {
            for s in &t.spans {
                if !saw_span {
                    min_ns = if frame.end_ns > frame.start_ns {
                        min_ns.min(s.start_ns)
                    } else {
                        s.start_ns
                    };
                    max_ns = max_ns.max(s.end_ns);
                    saw_span = true;
                } else {
                    min_ns = min_ns.min(s.start_ns);
                    max_ns = max_ns.max(s.end_ns);
                }
            }
        }
        let wall_ns = (f64::from(frame.wall_ms.max(0.0)) * 1e6).round() as i64;
        (min_ns, (max_ns - min_ns).max(wall_ns).max(1))
    };
    (origin_ns, total_ns, tracks)
}

/// Draws the pan/zoom horizontal mini-timeline across `Main`, `svet bake`, `gpu`, and `gpu bake`.
pub fn draw_timeline(
    ui: &mut Ui,
    frame: Option<&ProfilerFrame>,
    threads: &[String],
    state: &mut TimelineState,
    selected: Option<&ScopeKey>,
    height: f32,
) -> TimelineOutput {
    state.last_spans.clear();
    state.last_plot_rect = None;
    state.last_ruler_rect = None;
    let mut out = TimelineOutput::default();

    let Some(frame) = frame else {
        ui.weak("Waiting for frame scopes...");
        return out;
    };

    state.ensure_cache(frame, threads);
    let total_ms = state.cache.total_ns as f32 / 1e6;
    let vis_start_ms = state.view_start * total_ms;
    let vis_end_ms = state.view_end * total_ms;

    ui.horizontal(|ui| {
        ui.strong("Timeline");
        ui.monospace(format!(
            "{vis_start_ms:.2}..{vis_end_ms:.2} ms ({:.1}x)",
            state.zoom_factor()
        ));
        if ui.small_button("-").on_hover_text("Zoom out (S)").clicked() {
            state.zoom_around(0.65, 0.5);
        }
        if ui.small_button("+").on_hover_text("Zoom in (W)").clicked() {
            state.zoom_around(1.5, 0.5);
        }
        if ui
            .small_button("1x")
            .on_hover_text("Reset zoom (0 / Home)")
            .clicked()
        {
            state.reset();
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(TIMELINE_SHORTCUT_HINT)
                    .weak()
                    .monospace()
                    .size(9.5),
            )
            .truncate(),
        )
        .on_hover_text(TIMELINE_SHORTCUT_HINT);
    });

    let avail_w = ui.available_width().max(180.0);
    let content_h: f32 = RULER_H
        + state
            .cache
            .tracks
            .iter()
            .map(|t| {
                let rows = (t.max_depth + 1).min(MAX_DEPTH as u32) as f32;
                rows * (BAR_H + BAR_GAP) + TRACK_PAD * 2.0
            })
            .sum::<f32>();
    let box_h = (height - 22.0).max(24.0);

    egui::ScrollArea::vertical()
        .id_salt("profiler_timeline_tracks")
        .max_height(box_h)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                vec2(avail_w, content_h.max(box_h - 2.0)),
                Sense::click_and_drag(),
            );
            let plot_min_x = (rect.min.x + GUTTER_W).min(rect.max.x - 40.0);
            let plot = Rect::from_min_max(pos2(plot_min_x, rect.min.y + RULER_H), rect.max);
            let ruler = Rect::from_min_max(pos2(plot_min_x, rect.min.y), pos2(rect.max.x, plot.min.y));
            state.last_plot_rect = Some(plot);
            state.last_ruler_rect = Some(ruler);

            if response.clicked() || response.drag_started() {
                response.request_focus();
            }
            handle_pan_zoom(ui, &response, plot, ruler, state);
            paint_timeline(ui, rect, plot, frame, state, selected);

            if response.double_clicked() {
                if let Some(pos) = response.interact_pointer_pos()
                    && let Some(hit) = hit_test(&state.last_spans, pos).cloned()
                {
                    state.fit_fraction_range(hit.start_frac, hit.end_frac, 0.08);
                    out.clicked_key = Some(scope_key_for_hit(frame, &hit));
                } else {
                    state.reset();
                }
            } else if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some(hit) = hit_test(&state.last_spans, pos)
            {
                out.clicked_key = Some(scope_key_for_hit(frame, hit));
            }

            if let Some(hover) = response.hover_pos() {
                if let Some(hit) = hit_test(&state.last_spans, hover) {
                    let pct = if total_ms > 1e-4 {
                        (hit.dur_ms / total_ms) * 100.0
                    } else {
                        0.0
                    };
                    let loc = hit
                        .location
                        .as_deref()
                        .map(|l| format!("\nsource: {l}"))
                        .unwrap_or_default();
                    response.on_hover_text(format!(
                        "{}\ntrack: {}{loc}\nduration: {:.3} ms ({pct:.1}% frame)\nstart: +{:.3} ms",
                        hit.name, hit.track, hit.dur_ms, hit.start_rel_ms
                    ));
                } else if ruler.contains(hover) {
                    response
                        .on_hover_cursor(egui::CursorIcon::Crosshair)
                        .on_hover_text("Drag on ruler to zoom to range | Double-click to reset");
                } else if plot.contains(hover) {
                    let cursor = if state.drag_mode == TimelineDragMode::Pan {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    };
                    response.on_hover_cursor(cursor);
                }
            }
        });

    out
}

fn handle_pan_zoom(
    ui: &Ui,
    response: &egui::Response,
    plot: Rect,
    ruler: Rect,
    state: &mut TimelineState,
) {
    if plot.width() <= 1.0 {
        return;
    }

    // Left-drag: ruler drags select a zoom range; canvas drags pan horizontally.
    if response.drag_started() {
        let start_pos = response.interact_pointer_pos().or(response.hover_pos());
        if let Some(pos) = start_pos
            && ruler.contains(pos)
        {
            let frac = ((pos.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
            state.drag_mode = TimelineDragMode::RulerSelect {
                start_x_frac: frac,
                cur_x_frac: frac,
            };
        } else {
            state.drag_mode = TimelineDragMode::Pan;
        }
    }
    if response.dragged() {
        match &mut state.drag_mode {
            TimelineDragMode::Pan => {
                state.pan_by(response.drag_delta().x / plot.width());
            }
            TimelineDragMode::RulerSelect { cur_x_frac, .. } => {
                if let Some(pos) = response.interact_pointer_pos().or(response.hover_pos()) {
                    *cur_x_frac = ((pos.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
                }
            }
            TimelineDragMode::None => {}
        }
    }
    if response.drag_stopped() {
        if let TimelineDragMode::RulerSelect {
            start_x_frac,
            cur_x_frac,
        } = state.drag_mode
            && (cur_x_frac - start_x_frac).abs() * plot.width() >= 6.0
        {
            let span = (state.view_end - state.view_start).max(MIN_VIEW_SPAN);
            let f0 = state.view_start + start_x_frac.min(cur_x_frac) * span;
            let f1 = state.view_start + start_x_frac.max(cur_x_frac) * span;
            state.fit_fraction_range(f0, f1, 0.0);
        }
        state.drag_mode = TimelineDragMode::None;
    }

    let anchor = response
        .hover_pos()
        .filter(|p| plot.x_range().contains(p.x))
        .map_or(0.5, |p| ((p.x - plot.min.x) / plot.width()).clamp(0.0, 1.0));

    // Wheel navigation when hovered:
    // - Ctrl+Wheel (or pinch): zoom anchored at cursor timestamp.
    // - Shift+Wheel (or horizontal wheel): pan horizontally.
    // - Plain Wheel: untouched so ScrollArea::vertical() scrolls tracks vertically.
    if response.hovered() {
        let (zoom_delta, scroll, modifiers) =
            ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers));
        if (zoom_delta - 1.0).abs() > 1e-3 {
            state.zoom_around(zoom_delta, anchor);
        } else if (modifiers.ctrl || modifiers.command) && scroll.y.abs() > 0.1 {
            state.zoom_around((scroll.y * 0.005).exp(), anchor);
        } else if scroll.x.abs() > 0.1 {
            state.pan_by(scroll.x / plot.width());
        } else if modifiers.shift && scroll.y.abs() > 0.1 {
            state.pan_by(scroll.y / plot.width());
        }
    }

    // Keyboard shortcuts when hovered or focused (and no text field owns keyboard input).
    let kbd_active =
        (response.hovered() || response.has_focus()) && !ui.ctx().egui_wants_keyboard_input();
    if kbd_active {
        ui.input(|i| {
            if i.key_pressed(egui::Key::W) {
                state.zoom_around(1.35, anchor);
            }
            if i.key_pressed(egui::Key::S) {
                state.zoom_around(1.0 / 1.35, anchor);
            }
            if i.key_pressed(egui::Key::A) {
                state.pan_by(0.15);
            }
            if i.key_pressed(egui::Key::D) {
                state.pan_by(-0.15);
            }
            if i.key_pressed(egui::Key::Num0) || i.key_pressed(egui::Key::Home) {
                state.reset();
            }
        });
    }
}

fn paint_ruler_and_grid(
    painter: &egui::Painter,
    rect: Rect,
    plot: Rect,
    view_start: f32,
    vis_span: f32,
    total_ms: f32,
) {
    painter.rect(
        rect,
        3.0,
        Color32::from_rgb(18, 20, 26),
        Stroke::new(1.0, Color32::from_rgb(52, 58, 70)),
        StrokeKind::Inside,
    );
    let ticks = 4usize;
    for t in 0..=ticks {
        let frac = t as f32 / ticks as f32;
        let x = plot.min.x + frac * plot.width();
        let ms = (view_start + frac * vis_span) * total_ms;
        painter.line_segment(
            [pos2(x, rect.min.y + RULER_H - 3.0), pos2(x, rect.max.y)],
            Stroke::new(1.0, Color32::from_rgb(36, 40, 50)),
        );
        let align = if t == ticks {
            Align2::RIGHT_TOP
        } else {
            Align2::LEFT_TOP
        };
        painter.text(
            pos2(if t == ticks { x - 2.0 } else { x + 2.0 }, rect.min.y + 2.0),
            align,
            format!("{ms:.1}ms"),
            FontId::monospace(9.5),
            Color32::from_rgb(142, 150, 166),
        );
    }
    painter.line_segment(
        [pos2(rect.min.x, plot.min.y), pos2(rect.max.x, plot.min.y)],
        Stroke::new(1.0, Color32::from_rgb(56, 62, 74)),
    );
    painter.line_segment(
        [pos2(plot.min.x, rect.min.y), pos2(plot.min.x, rect.max.y)],
        Stroke::new(1.0, Color32::from_rgb(56, 62, 74)),
    );
}

fn paint_timeline(
    ui: &Ui,
    rect: Rect,
    plot: Rect,
    frame: &ProfilerFrame,
    state: &mut TimelineState,
    selected: Option<&ScopeKey>,
) {
    let painter = ui.painter_at(rect);
    let origin_ns = state.cache.origin_ns;
    let total_ns = state.cache.total_ns;
    let total_ms = total_ns as f32 / 1e6;
    let vis_span = (state.view_end - state.view_start).max(MIN_VIEW_SPAN);
    paint_ruler_and_grid(&painter, rect, plot, state.view_start, vis_span, total_ms);

    let plot_painter = ui.painter_at(plot);
    let mut y = plot.min.y;
    for (ti, track) in state.cache.tracks.iter().enumerate() {
        let rows = (track.max_depth + 1).min(MAX_DEPTH as u32) as f32;
        let track_h = rows * (BAR_H + BAR_GAP) + TRACK_PAD * 2.0;
        let band = Rect::from_min_max(pos2(rect.min.x, y), pos2(rect.max.x, y + track_h));
        if ti % 2 == 1 {
            painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 6));
        }
        painter.text(
            pos2(rect.min.x + 5.0, y + TRACK_PAD + BAR_H * 0.5),
            Align2::LEFT_CENTER,
            &track.label,
            FontId::monospace(10.0),
            Color32::from_rgb(184, 192, 208),
        );
        if track.spans.is_empty() {
            plot_painter.text(
                pos2(plot.min.x + 6.0, y + track_h * 0.5),
                Align2::LEFT_CENTER,
                "(idle)",
                FontId::monospace(9.5),
                Color32::from_rgb(92, 98, 112),
            );
        }

        let mut last_x1 = [f32::NEG_INFINITY; MAX_DEPTH];
        for span in &track.spans {
            let depth = span.depth as usize;
            if depth >= MAX_DEPTH {
                continue;
            }
            let f0 = (span.start_ns - origin_ns) as f32 / total_ns as f32;
            let f1 = (span.end_ns - origin_ns) as f32 / total_ns as f32;
            if f1 < state.view_start || f0 > state.view_end {
                continue;
            }
            let x0 = plot.min.x + ((f0 - state.view_start) / vis_span) * plot.width();
            let x1 = plot.min.x + ((f1 - state.view_start) / vis_span) * plot.width();
            let clamped_x0 = x0.max(plot.min.x);
            let clamped_x1 = x1.min(plot.max.x).max(clamped_x0 + 2.0);
            let name = span_name(frame, span);
            let maybe_selected =
                selected.is_some_and(|sel| sel.tid == span.tid && sel.leaf() == name);
            if !maybe_selected && (x1 - x0) < 1.5 && clamped_x0 < last_x1[depth] + 1.0 {
                continue;
            }
            last_x1[depth] = clamped_x1;

            let sy = y + TRACK_PAD + span.depth as f32 * (BAR_H + BAR_GAP);
            let span_rect = Rect::from_min_max(pos2(clamped_x0, sy), pos2(clamped_x1, sy + BAR_H));
            plot_painter.rect_filled(span_rect, 2.0, span_color(span.cat, name));

            if maybe_selected && selected == Some(&scope_key_at(frame, span)) {
                plot_painter.rect_stroke(
                    span_rect,
                    2.0,
                    Stroke::new(1.5, Color32::WHITE),
                    StrokeKind::Outside,
                );
            }
            if span_rect.width() >= 36.0 {
                plot_painter.with_clip_rect(span_rect).text(
                    pos2(span_rect.min.x + 3.0, span_rect.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::monospace(9.5),
                    Color32::from_rgb(14, 16, 22),
                );
            }
            if state.last_spans.len() < 512 {
                let location = span
                    .scope_idx
                    .and_then(|i| frame.scopes.get(i))
                    .and_then(|s| s.location.as_ref().map(Arc::clone));
                state.last_spans.push(TimelineSpanRect {
                    scope_idx: span.scope_idx,
                    tid: span.tid,
                    name: span_name_arc(frame, span),
                    track: Arc::clone(&track.label),
                    location,
                    start_rel_ms: (span.start_ns - origin_ns) as f32 / 1e6,
                    dur_ms: (span.end_ns - span.start_ns).max(0) as f32 / 1e6,
                    start_frac: f0,
                    end_frac: f1,
                    rect: span_rect,
                });
            }
        }

        y += track_h;
        painter.line_segment(
            [pos2(rect.min.x, y), pos2(rect.max.x, y)],
            Stroke::new(1.0, Color32::from_rgb(38, 42, 52)),
        );
    }

    if let TimelineDragMode::RulerSelect {
        start_x_frac,
        cur_x_frac,
    } = state.drag_mode
    {
        let lo = start_x_frac.min(cur_x_frac);
        let hi = start_x_frac.max(cur_x_frac);
        let sel = Rect::from_min_max(
            pos2(plot.min.x + lo * plot.width(), rect.min.y),
            pos2(plot.min.x + hi * plot.width(), rect.max.y),
        );
        painter.rect_filled(sel, 0.0, Color32::from_rgba_unmultiplied(92, 168, 255, 48));
        painter.rect_stroke(
            sel,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(132, 198, 255)),
            StrokeKind::Inside,
        );
    }
}

fn hit_test(spans: &[TimelineSpanRect], pos: Pos2) -> Option<&TimelineSpanRect> {
    spans
        .iter()
        .rev()
        .find(|s| s.rect.expand(1.0).contains(pos))
}
