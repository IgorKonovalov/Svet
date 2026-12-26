//! 240-frame stacked bar chart and per-pass horizontal GPU budget bars for the in-editor
//! `Profiler` tab (Plan 0171 Phase 2, ADR-0126).

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use svet_runtime::profiler::ProfilerFrame;

/// Number of frame slots spanned by the profiler bar chart by default (matches `flythrough::profiler::RING`).
pub const GRAPH_SLOTS: usize = 240;

/// Minimum visible frame slots when zoomed into the bar chart.
pub const MIN_GRAPH_SLOTS: usize = 60;

/// Minimum `wall_ms` before a low-work frame is classified as an editor idle-sleep interval
/// (1 Hz idle heartbeat wakes can report ~800-1000 ms wall time while CPU/GPU work is < 16 ms).
pub const IDLE_SLEEP_MIN_WALL_MS: f32 = 80.0;

/// Height in logical points of the session horizontal scrubber bar shown when `frames.len() > visible_slots`.
const SCRUBBER_H: f32 = 12.0;

/// Whether `frame` was inflated by editor idle-throttling sleep (`wall_ms >= 80 ms` while actual
/// CPU/GPU/bake work stayed well under one 60 Hz frame).
pub fn is_idle_sleep_frame(frame: &ProfilerFrame) -> bool {
    if frame.wall_ms < IDLE_SLEEP_MIN_WALL_MS {
        return false;
    }
    let main_ms = frame.main_ms.max(0.0);
    let gpu_ms = frame.gpu_total_ms().max(0.0);
    if main_ms <= 0.0 && frame.gpu_passes.is_empty() {
        return false;
    }
    let active_ms = main_ms
        .max(gpu_ms)
        .max(frame.bake_ms.unwrap_or(0.0).max(0.0));
    active_ms < DEFAULT_ARM_THRESHOLD_MS
}

/// Effective active frame duration in milliseconds: returns `frame.wall_ms` for normal frames,
/// or `max(main_ms, gpu_total_ms, bake_ms)` when `wall_ms` was inflated by an idle-sleep gap.
pub fn effective_frame_ms(frame: &ProfilerFrame) -> f32 {
    if is_idle_sleep_frame(frame) {
        frame
            .main_ms
            .max(0.0)
            .max(frame.gpu_total_ms().max(0.0))
            .max(frame.bake_ms.unwrap_or(0.0).max(0.0))
    } else {
        frame.wall_ms.max(0.0)
    }
}

/// Horizontal scroll/zoom window for the session bar chart when a recording exceeds [`GRAPH_SLOTS`].
#[derive(Clone, Copy, Debug)]
pub struct GraphViewState {
    /// First visible frame position in `0..frames.len()`.
    pub view_start: usize,
    /// Number of frame slots currently visible across the bar chart width.
    pub visible_slots: usize,
    /// Keeps the chart pinned to the newest recorded frames while capturing.
    pub follow_tail: bool,
    pan_accum_px: f32,
}

impl Default for GraphViewState {
    fn default() -> Self {
        Self {
            view_start: 0,
            visible_slots: GRAPH_SLOTS,
            follow_tail: true,
            pan_accum_px: 0.0,
        }
    }
}

impl GraphViewState {
    /// Resets view to the default 240-slot tail-following window.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Clamps `visible_slots` and `view_start` against `frame_count`.
    pub fn clamp(&mut self, frame_count: usize) {
        let max_slots = frame_count.max(GRAPH_SLOTS);
        self.visible_slots = self.visible_slots.clamp(MIN_GRAPH_SLOTS, max_slots);
        if frame_count <= self.visible_slots {
            self.view_start = 0;
            return;
        }
        let max_start = frame_count - self.visible_slots;
        if self.follow_tail {
            self.view_start = max_start;
        } else {
            self.view_start = self.view_start.min(max_start);
        }
    }

    /// Returns the `[start, end)` frame index range currently visible in the bar chart.
    pub fn visible_range(&self, frame_count: usize) -> (usize, usize) {
        if frame_count == 0 {
            return (0, 0);
        }
        let slots = self.visible_slots.max(MIN_GRAPH_SLOTS);
        if frame_count <= slots {
            return (0, frame_count);
        }
        let start = self.view_start.min(frame_count - slots);
        (start, (start + slots).min(frame_count))
    }

    /// Pans `view_start` if needed so `pos` is visible inside the chart window.
    pub fn ensure_visible(&mut self, pos: usize, frame_count: usize) {
        self.clamp(frame_count);
        if frame_count <= self.visible_slots {
            self.view_start = 0;
            return;
        }
        let max_start = frame_count - self.visible_slots;
        if pos < self.view_start {
            self.view_start = pos;
            self.follow_tail = false;
        } else if pos >= self.view_start + self.visible_slots {
            self.view_start = (pos + 1).saturating_sub(self.visible_slots).min(max_start);
            self.follow_tail = self.view_start >= max_start;
        }
    }

    /// Pans horizontally by `delta_slots` (negative moves older / left, positive moves newer / right).
    pub fn pan_by_slots(&mut self, delta_slots: isize, frame_count: usize) {
        self.clamp(frame_count);
        if frame_count <= self.visible_slots {
            return;
        }
        let max_start = (frame_count - self.visible_slots) as isize;
        let next = (self.view_start as isize + delta_slots).clamp(0, max_start) as usize;
        self.view_start = next;
        self.follow_tail = next >= max_start as usize;
    }

    /// Zooms the number of visible slots by `factor` (`> 1.0` zooms in / fewer slots) around `anchor_frac`.
    pub fn zoom_slots(&mut self, factor: f32, anchor_frac: f32, frame_count: usize) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let max_slots = frame_count.max(GRAPH_SLOTS);
        let old_slots = self.visible_slots.clamp(MIN_GRAPH_SLOTS, max_slots);
        let new_slots =
            ((old_slots as f32 / factor).round() as usize).clamp(MIN_GRAPH_SLOTS, max_slots);
        if new_slots == old_slots {
            return;
        }
        let anchor = anchor_frac.clamp(0.0, 1.0);
        let pivot = self.view_start as f32 + anchor * old_slots as f32;
        self.visible_slots = new_slots;
        if frame_count <= new_slots {
            self.view_start = 0;
            self.follow_tail = true;
            return;
        }
        let max_start = frame_count - new_slots;
        let next = (pivot - anchor * new_slots as f32)
            .round()
            .clamp(0.0, max_start as f32) as usize;
        self.view_start = next;
        self.follow_tail = next >= max_start;
    }
}

/// 60 FPS frame budget line in milliseconds.
pub const BUDGET_60_MS: f32 = 16.6;

/// 30 FPS frame budget line in milliseconds.
pub const BUDGET_30_MS: f32 = 33.3;

/// Default spike auto-freeze threshold in milliseconds (`Arm > 16.7 ms`).
pub const DEFAULT_ARM_THRESHOLD_MS: f32 = 16.7;

/// Stacking mode for the 240-frame profiler bar chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphMode {
    /// Stacked main CPU, GPU total, and remaining wall-time cap per frame.
    #[default]
    CpuVsGpu,
    /// Stacked per-pass GPU durations per frame in encode order (including `gpu:egui`).
    PerPass,
}

impl GraphMode {
    /// Human-readable toggle label for the toolbar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::CpuVsGpu => "CPU / GPU",
            Self::PerPass => "GPU Passes",
        }
    }
}

/// Output of one [`draw_frame_graph`] pass: the plot rect and any frame position clicked or hovered.
#[derive(Clone, Copy, Debug, Default)]
pub struct GraphOutput {
    pub rect: Option<Rect>,
    pub clicked_pos: Option<usize>,
    pub hovered_pos: Option<usize>,
}

/// Per-frame anomaly flags computed across the captured 240-frame ring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameAnomaly {
    /// Frame wall time exceeded the robust outlier / budget threshold.
    pub wall_spike: bool,
    /// Frame heap allocation count exceeded the robust outlier threshold.
    pub alloc_spike: bool,
}

impl FrameAnomaly {
    /// Whether this frame is flagged as abnormal for any reason.
    pub const fn is_abnormal(self) -> bool {
        self.wall_spike || self.alloc_spike
    }
}

/// Summary of automatically flagged abnormal frames in the current capture ring.
#[derive(Clone, Debug, Default)]
pub struct AbnormalSummary {
    /// Per-frame anomaly flags aligned 1:1 with `frames`.
    pub flags: Vec<FrameAnomaly>,
    /// Sorted frame positions (`0..frames.len()`) flagged as abnormal.
    pub spike_indices: Vec<usize>,
    /// Median frame wall time across the ring, in milliseconds.
    pub wall_p50_ms: f32,
    /// Active wall-time spike threshold, in milliseconds.
    pub wall_threshold_ms: f32,
    /// Median `allocs/frame` count when allocation counts are present.
    pub alloc_p50: Option<u64>,
    /// Active `allocs/frame` spike threshold when allocation counts are present.
    pub alloc_threshold: Option<u64>,
}

fn median_f32(vals: &mut [f32]) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(f32::total_cmp);
    vals[vals.len() / 2]
}

fn median_u64(vals: &mut [u64]) -> u64 {
    if vals.is_empty() {
        return 0;
    }
    vals.sort_unstable();
    vals[vals.len() / 2]
}

/// Automatically detects abnormal frames in `frames`: flags frames whose `wall_ms` exceeds
/// `max(16.7, 1.5 * p50)` or the robust outlier line `max(16.7, p50 + max(3 * MAD, 4.0))`,
/// and/or whose `allocs.count` spikes above `max(500, 2 * p50, p50 + 3 * MAD + 256)`.
pub fn detect_abnormal_frames(frames: &[ProfilerFrame]) -> AbnormalSummary {
    if frames.is_empty() {
        return AbnormalSummary::default();
    }

    let mut walls: Vec<f32> = frames.iter().map(effective_frame_ms).collect();
    let wall_p50 = median_f32(&mut walls);
    let wall_threshold = if frames.len() < 3 {
        DEFAULT_ARM_THRESHOLD_MS
    } else {
        let mut devs: Vec<f32> = frames
            .iter()
            .map(|f| (effective_frame_ms(f) - wall_p50).abs())
            .collect();
        let mad = median_f32(&mut devs);
        let ratio_thresh = DEFAULT_ARM_THRESHOLD_MS.max(1.5 * wall_p50);
        let mad_thresh = (wall_p50 + 3.0 * mad)
            .max(DEFAULT_ARM_THRESHOLD_MS)
            .max(wall_p50 + 4.0);
        if frames.len() >= 5 {
            ratio_thresh.min(mad_thresh)
        } else {
            ratio_thresh
        }
    };

    let mut allocs: Vec<u64> = frames
        .iter()
        .filter_map(|f| f.allocs.map(|a| a.count))
        .collect();
    let (alloc_p50, alloc_threshold) = if allocs.len() >= 4 {
        let p50 = median_u64(&mut allocs);
        let mut devs: Vec<u64> = frames
            .iter()
            .filter_map(|f| f.allocs.map(|a| a.count.abs_diff(p50)))
            .collect();
        let mad = median_u64(&mut devs);
        let thresh = p50
            .saturating_mul(2)
            .max(
                p50.saturating_add(mad.saturating_mul(3))
                    .saturating_add(256),
            )
            .max(500);
        (Some(p50), Some(thresh))
    } else {
        (None, None)
    };

    let mut flags = Vec::with_capacity(frames.len());
    let mut spike_indices = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        let wall_spike = effective_frame_ms(f) > wall_threshold;
        let alloc_spike = alloc_threshold.is_some_and(|t| f.allocs.is_some_and(|a| a.count > t));
        let flag = FrameAnomaly {
            wall_spike,
            alloc_spike,
        };
        if flag.is_abnormal() {
            spike_indices.push(i);
        }
        flags.push(flag);
    }

    AbnormalSummary {
        flags,
        spike_indices,
        wall_p50_ms: wall_p50,
        wall_threshold_ms: wall_threshold,
        alloc_p50,
        alloc_threshold,
    }
}

/// Returns the logical center point of bar `frame_pos` inside a graph `rect` holding `frame_count`
/// right-aligned frames out of [`GRAPH_SLOTS`].
pub fn bar_center_in(rect: Rect, frame_count: usize, frame_pos: usize) -> Option<Pos2> {
    bar_center_in_view(rect, frame_count, &GraphViewState::default(), frame_pos)
}

/// Returns the logical center point of bar `frame_pos` inside `rect` using `view`'s visible window.
pub fn bar_center_in_view(
    rect: Rect,
    frame_count: usize,
    view: &GraphViewState,
    frame_pos: usize,
) -> Option<Pos2> {
    if frame_count == 0 || frame_pos >= frame_count || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let (start, end) = view.visible_range(frame_count);
    if frame_pos < start || frame_pos >= end {
        return None;
    }
    let plot_rect = if frame_count > view.visible_slots {
        Rect::from_min_max(
            rect.min,
            pos2(rect.max.x, (rect.max.y - SCRUBBER_H).max(rect.min.y + 1.0)),
        )
    } else {
        rect
    };
    let shown = end - start;
    let slots = view.visible_slots.max(shown);
    let offset = slots - shown;
    let bar_w = plot_rect.width() / slots as f32;
    let x = plot_rect.min.x + (offset + (frame_pos - start)) as f32 * bar_w + bar_w * 0.5;
    let y = plot_rect.center().y;
    Some(pos2(x, y))
}

/// Maps an X coordinate inside `rect` back to a visible frame index in `start..end`.
fn pos_x_to_frame(
    rect: Rect,
    start: usize,
    shown: usize,
    visible_slots: usize,
    x: f32,
) -> Option<usize> {
    if shown == 0 || rect.width() <= 0.0 {
        return None;
    }
    let slots = visible_slots.max(shown);
    let offset = slots - shown;
    let bar_w = rect.width() / slots as f32;
    let slot = ((x - rect.min.x) / bar_w).floor() as isize;
    let rel = slot - offset as isize;
    if rel < 0 {
        return Some(start);
    }
    Some(start + (rel as usize).min(shown - 1))
}

/// Deterministic pass color keyed by pass name, with a distinct cyan-violet accent for `"egui"`.
pub fn pass_color(name: &str) -> Color32 {
    if name == "egui" {
        return Color32::from_rgb(196, 118, 245);
    }
    let mut hash = 2_166_136_261u32;
    for b in name.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(16_777_619);
    }
    const PALETTE: [Color32; 12] = [
        Color32::from_rgb(86, 168, 245),
        Color32::from_rgb(98, 206, 152),
        Color32::from_rgb(240, 178, 76),
        Color32::from_rgb(235, 108, 108),
        Color32::from_rgb(122, 208, 224),
        Color32::from_rgb(174, 212, 92),
        Color32::from_rgb(245, 138, 86),
        Color32::from_rgb(144, 152, 242),
        Color32::from_rgb(228, 128, 182),
        Color32::from_rgb(108, 190, 196),
        Color32::from_rgb(218, 196, 98),
        Color32::from_rgb(164, 146, 228),
    ];
    PALETTE[(hash as usize) % PALETTE.len()]
}

/// Draws the session stacked bar chart with `16.6 ms` and `33.3 ms` budget lines, automatic
/// abnormal-frame markers, click-to-freeze hit-testing, and horizontal pan/zoom/scrubber
/// navigation across recorded sessions longer than [`GRAPH_SLOTS`].
#[allow(
    clippy::too_many_arguments,
    reason = "draws the profiler frame graph with explicit view, mode, threshold, anomaly, elapsed and empty-state text"
)]
pub fn draw_frame_graph(
    ui: &mut Ui,
    frames: &[ProfilerFrame],
    abnormal: &AbnormalSummary,
    view: &mut GraphViewState,
    selected_pos: Option<usize>,
    mode: GraphMode,
    arm_threshold_ms: Option<f32>,
    session_elapsed_s: f32,
    empty_label: &str,
    height: f32,
) -> GraphOutput {
    let width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, height.max(52.0)), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    painter.rect(
        rect,
        4.0,
        Color32::from_rgb(18, 20, 26),
        Stroke::new(1.0, Color32::from_rgb(56, 62, 74)),
        StrokeKind::Inside,
    );

    if frames.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            empty_label,
            FontId::monospace(11.0),
            Color32::from_rgb(145, 152, 168),
        );
        return GraphOutput {
            rect: Some(rect),
            clicked_pos: None,
            hovered_pos: None,
        };
    }

    view.clamp(frames.len());
    let has_scrubber = frames.len() > view.visible_slots;
    let plot_rect = if has_scrubber {
        Rect::from_min_max(
            rect.min,
            pos2(rect.max.x, (rect.max.y - SCRUBBER_H).max(rect.min.y + 16.0)),
        )
    } else {
        rect
    };
    let scrub_rect = has_scrubber.then(|| {
        Rect::from_min_max(
            pos2(rect.min.x + 2.0, plot_rect.max.y + 1.0),
            pos2(rect.max.x - 2.0, rect.max.y - 2.0),
        )
    });

    handle_graph_nav(ui, &response, plot_rect, scrub_rect, frames.len(), view);

    let (start, end) = view.visible_range(frames.len());
    let visible = &frames[start..end];
    let visible_flags = abnormal.flags.get(start..end).unwrap_or(&[]);
    let rel_selected =
        selected_pos.and_then(|p| p.checked_sub(start).filter(|&r| r < visible.len()));

    let max_ms = visible
        .iter()
        .map(|f| match mode {
            GraphMode::CpuVsGpu => effective_frame_ms(f).max(f.main_ms + f.gpu_total_ms()),
            GraphMode::PerPass => f.gpu_total_ms().max(0.1),
        })
        .fold(0.0f32, f32::max);
    let y_max = (max_ms * 1.12).max(BUDGET_30_MS + 4.0);

    paint_bars(
        &painter,
        plot_rect,
        visible,
        visible_flags,
        view.visible_slots,
        rel_selected,
        mode,
        y_max,
    );
    paint_budget_lines(&painter, plot_rect, y_max, arm_threshold_ms);

    let caption = if has_scrubber {
        format!(
            "Frame {}..{} / {} ({:.1}s since Record)",
            start + 1,
            end,
            frames.len(),
            session_elapsed_s
        )
    } else {
        format!(
            "Frame 1..{} ({:.1}s since Record)",
            frames.len(),
            session_elapsed_s
        )
    };
    painter.text(
        pos2(plot_rect.max.x - 5.0, plot_rect.min.y + 3.0),
        Align2::RIGHT_TOP,
        caption,
        FontId::monospace(9.5),
        Color32::from_rgb(166, 174, 192),
    );

    if let Some(srect) = scrub_rect {
        paint_session_scrubber(&painter, srect, frames.len(), start, end, abnormal);
    }

    let clicked_pos = if response.clicked() {
        response
            .interact_pointer_pos()
            .filter(|p| plot_rect.contains(*p))
            .and_then(|p| pos_x_to_frame(plot_rect, start, visible.len(), view.visible_slots, p.x))
    } else {
        None
    };

    let hovered_pos = response
        .hover_pos()
        .filter(|hover| plot_rect.contains(*hover))
        .and_then(|hover| {
            pos_x_to_frame(plot_rect, start, visible.len(), view.visible_slots, hover.x)
        });
    if let Some(pos) = hovered_pos {
        response.on_hover_text(format_bar_tooltip(frames, abnormal, pos));
    }

    GraphOutput {
        rect: Some(rect),
        clicked_pos,
        hovered_pos,
    }
}

fn handle_graph_nav(
    ui: &Ui,
    response: &egui::Response,
    plot_rect: Rect,
    scrub_rect: Option<Rect>,
    frame_count: usize,
    view: &mut GraphViewState,
) {
    let has_scrubber = scrub_rect.is_some();
    if response.hovered() && frame_count > MIN_GRAPH_SLOTS {
        let anchor = response.hover_pos().map_or(0.5, |p| {
            ((p.x - plot_rect.min.x) / plot_rect.width().max(1.0)).clamp(0.0, 1.0)
        });
        let (zoom_delta, scroll, modifiers) =
            ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.modifiers));
        if (zoom_delta - 1.0).abs() > 1e-3 {
            view.zoom_slots(zoom_delta, anchor, frame_count);
        } else if (modifiers.ctrl || modifiers.command) && scroll.y.abs() > 0.1 {
            view.zoom_slots((scroll.y * 0.005).exp(), anchor, frame_count);
        } else if has_scrubber
            && (scroll.x.abs() > 0.1 || (modifiers.shift && scroll.y.abs() > 0.1))
        {
            let delta_px = if scroll.x.abs() > 0.1 {
                scroll.x
            } else {
                scroll.y
            };
            let slots_per_px = view.visible_slots as f32 / plot_rect.width().max(1.0);
            let step = (-delta_px * slots_per_px).round() as isize;
            if step != 0 {
                view.pan_by_slots(step, frame_count);
            }
        }
    }

    if let Some(srect) = scrub_rect
        && let Some(pos) = response.interact_pointer_pos()
        && (response.dragged() || response.clicked())
        && pos.y >= plot_rect.max.y - 1.0
    {
        let frac = ((pos.x - srect.min.x) / srect.width().max(1.0)).clamp(0.0, 1.0);
        let max_start = frame_count.saturating_sub(view.visible_slots);
        let target_center = frac * frame_count as f32;
        let next = (target_center - view.visible_slots as f32 * 0.5)
            .round()
            .clamp(0.0, max_start as f32) as usize;
        view.view_start = next;
        view.follow_tail = next >= max_start;
    } else if has_scrubber && response.dragged() {
        view.pan_accum_px += response.drag_delta().x;
        let bar_w = plot_rect.width() / view.visible_slots.max(1) as f32;
        let slots = (-view.pan_accum_px / bar_w.max(0.5)).trunc() as isize;
        if slots != 0 {
            view.pan_accum_px += slots as f32 * bar_w;
            view.pan_by_slots(slots, frame_count);
        }
    } else if response.drag_stopped() {
        view.pan_accum_px = 0.0;
    }
}

fn format_bar_tooltip(frames: &[ProfilerFrame], abnormal: &AbnormalSummary, pos: usize) -> String {
    let f = &frames[pos];
    let gpu_total = f.gpu_total_ms();
    let top_pass = f
        .gpu_passes
        .iter()
        .max_by(|a, b| a.ms.total_cmp(&b.ms))
        .map(|p| format!(" | top gpu:{} {:.2} ms", p.name, p.ms))
        .unwrap_or_default();
    let idle_note = if is_idle_sleep_frame(f) {
        format!(" (idle sleep {:.1} ms)", f.wall_ms)
    } else {
        String::new()
    };
    let spike_note = match abnormal.flags.get(pos).copied().unwrap_or_default() {
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: true,
        } => format!(
            "\nSPIKE: wall > {:.1} ms & allocs > {}",
            abnormal.wall_threshold_ms,
            abnormal.alloc_threshold.unwrap_or(0)
        ),
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: false,
        } => format!("\nSPIKE: wall > {:.1} ms", abnormal.wall_threshold_ms),
        FrameAnomaly {
            wall_spike: false,
            alloc_spike: true,
        } => format!(
            "\nSPIKE: allocs {} > {}",
            f.allocs.map_or(0, |a| a.count),
            abnormal.alloc_threshold.unwrap_or(0)
        ),
        _ => String::new(),
    };
    format!(
        "frame #{} ({}/{}) | wall {:.2} ms{idle_note} | CPU {:.2} ms | GPU {:.2} ms{top_pass}{spike_note}",
        f.index,
        pos + 1,
        frames.len(),
        effective_frame_ms(f),
        f.main_ms,
        gpu_total
    )
}

fn paint_session_scrubber(
    painter: &egui::Painter,
    rect: Rect,
    total: usize,
    start: usize,
    end: usize,
    abnormal: &AbnormalSummary,
) {
    painter.rect_filled(rect, 2.0, Color32::from_rgb(26, 29, 38));
    if total == 0 {
        return;
    }
    let f0 = start as f32 / total as f32;
    let f1 = end as f32 / total as f32;
    let thumb_x0 = rect.min.x + f0 * rect.width();
    let thumb_x1 = (rect.min.x + f1 * rect.width())
        .max(thumb_x0 + 12.0)
        .min(rect.max.x);
    let thumb = Rect::from_min_max(
        pos2(thumb_x0, rect.min.y + 1.0),
        pos2(thumb_x1, rect.max.y - 1.0),
    );
    painter.rect_filled(thumb, 2.0, Color32::from_rgb(86, 114, 158));
    // Plot tiny spike markers across the entire recorded session on the scrubber track.
    for &idx in &abnormal.spike_indices {
        let sx = rect.min.x + (idx as f32 / total as f32) * rect.width();
        painter.line_segment(
            [pos2(sx, rect.min.y + 1.0), pos2(sx, rect.max.y - 1.0)],
            Stroke::new(1.5, Color32::from_rgb(245, 78, 72)),
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints visible bar window with anomaly markers, mode, slot count and y-scale"
)]
fn paint_bars(
    painter: &egui::Painter,
    rect: Rect,
    frames: &[ProfilerFrame],
    flags: &[FrameAnomaly],
    visible_slots: usize,
    selected_pos: Option<usize>,
    mode: GraphMode,
    y_max: f32,
) {
    let slots = visible_slots.max(frames.len());
    let offset = slots - frames.len();
    let bar_w = rect.width() / slots as f32;
    let gap = if bar_w >= 4.0 { 0.8 } else { 0.0 };
    let y_of = |ms: f32| -> f32 {
        let frac = (ms.max(0.0) / y_max).clamp(0.0, 1.0);
        rect.max.y - frac * rect.height()
    };

    let cpu_color = Color32::from_rgb(78, 154, 240);
    let gpu_color = Color32::from_rgb(230, 162, 60);
    let wait_color = Color32::from_rgb(96, 104, 122);
    let spike_color = Color32::from_rgb(245, 78, 72);
    let alloc_spike_color = Color32::from_rgb(250, 198, 66);

    for (i, f) in frames.iter().enumerate() {
        let x0 = rect.min.x + (offset + i) as f32 * bar_w;
        let x1 = (x0 + bar_w - gap).max(x0 + 1.0);
        let anomaly = flags.get(i).copied().unwrap_or_default();
        let eff_wall = effective_frame_ms(f);
        let top_y = match mode {
            GraphMode::CpuVsGpu => {
                let mut acc = 0.0f32;
                let cpu = f.main_ms.max(0.0);
                if cpu > 0.0 {
                    let next = acc + cpu;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, y_of(next)), pos2(x1, y_of(acc))),
                        0.0,
                        cpu_color,
                    );
                    acc = next;
                }
                let gpu = f.gpu_total_ms().max(0.0);
                if gpu > 0.0 {
                    let next = acc + gpu;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, y_of(next)), pos2(x1, y_of(acc))),
                        0.0,
                        gpu_color,
                    );
                    acc = next;
                }
                let wall = eff_wall.max(acc);
                if wall > acc {
                    let cap_color = if anomaly.wall_spike || eff_wall > BUDGET_60_MS {
                        spike_color
                    } else {
                        wait_color
                    };
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, y_of(wall)), pos2(x1, y_of(acc))),
                        0.0,
                        cap_color,
                    );
                }
                y_of(wall)
            }
            GraphMode::PerPass => {
                let mut acc = 0.0f32;
                for pass in &f.gpu_passes {
                    let ms = pass.ms.max(0.0);
                    if ms <= 0.0 {
                        continue;
                    }
                    let next = acc + ms;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, y_of(next)), pos2(x1, y_of(acc))),
                        0.0,
                        pass_color(&pass.name),
                    );
                    acc = next;
                }
                y_of(acc)
            }
        };
        if anomaly.is_abnormal() {
            let accent = if anomaly.wall_spike {
                spike_color
            } else {
                alloc_spike_color
            };
            // Top-edge spike tick so abnormal frames stand out immediately at a glance.
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x0, rect.min.y + 1.0),
                    pos2(x1.max(x0 + 2.0), rect.min.y + 4.5),
                ),
                0.0,
                accent,
            );
            // Highlight cap on top of the bar itself.
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x0, (top_y - 2.0).max(rect.min.y + 4.5)),
                    pos2(x1, top_y.min(rect.max.y)),
                ),
                0.0,
                accent,
            );
        }
        if selected_pos == Some(i) {
            let sel_rect = Rect::from_min_max(pos2(x0, rect.min.y), pos2(x1, rect.max.y));
            painter.rect_stroke(
                sel_rect,
                0.0,
                Stroke::new(1.5, Color32::from_rgb(245, 248, 255)),
                StrokeKind::Outside,
            );
        }
    }
}

fn paint_budget_lines(
    painter: &egui::Painter,
    rect: Rect,
    y_max: f32,
    arm_threshold_ms: Option<f32>,
) {
    let draw_line = |ms: f32, color: Color32, label: &str| {
        if ms > y_max {
            return;
        }
        let y = rect.max.y - (ms / y_max).clamp(0.0, 1.0) * rect.height();
        painter.line_segment(
            [pos2(rect.min.x, y), pos2(rect.max.x, y)],
            Stroke::new(1.0, color),
        );
        painter.text(
            pos2(rect.min.x + 4.0, (y - 2.0).max(rect.min.y + 10.0)),
            Align2::LEFT_BOTTOM,
            label,
            FontId::monospace(10.0),
            color,
        );
    };

    draw_line(BUDGET_60_MS, Color32::from_rgb(108, 212, 134), "16.6 ms");
    draw_line(BUDGET_30_MS, Color32::from_rgb(242, 112, 92), "33.3 ms");
    if let Some(arm) = arm_threshold_ms
        && (arm - BUDGET_60_MS).abs() > 0.25
        && (arm - BUDGET_30_MS).abs() > 0.25
    {
        let label = format!("arm {arm:.1} ms");
        draw_line(arm, Color32::from_rgb(250, 214, 86), &label);
    }
}

/// Renders horizontal GPU pass budget bars for `frame` in exact encode order (including
/// `gpu:egui`), returning the rendered `(label, ms)` rows in order.
pub fn draw_gpu_pass_bars(
    ui: &mut Ui,
    frame: Option<&ProfilerFrame>,
    rendered_out: &mut Vec<(String, f32)>,
) {
    rendered_out.clear();
    let Some(frame) = frame else {
        ui.weak("No GPU pass timings captured yet");
        return;
    };
    if frame.gpu_passes.is_empty() {
        ui.weak(
            "GPU pass timestamps unavailable (adapter lacks TIMESTAMP_QUERY or no readback yet)",
        );
        return;
    }

    let gpu_total = frame.gpu_total_ms().max(1e-4);
    let scale_ms = frame
        .gpu_passes
        .iter()
        .map(|p| p.ms)
        .fold(BUDGET_60_MS, f32::max);

    ui.horizontal(|ui| {
        ui.strong("GPU Passes");
        ui.monospace(format!("total {gpu_total:.2} ms"));
        if let Some(bake_gpu) = frame.bake_gpu_ms {
            ui.weak(format!("| gpu bake {bake_gpu:.2} ms"));
        }
    });

    for pass in &frame.gpu_passes {
        rendered_out.push((format!("gpu:{}", pass.name), pass.ms.max(0.0)));
    }

    let row_h = 16.0;
    let name_w = 152.0;
    let val_w = 104.0;
    let scroll_h = ui.available_height().max(16.0);
    egui::ScrollArea::vertical()
        .id_salt("profiler_gpu_passes")
        .max_height(scroll_h)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show_rows(ui, row_h, frame.gpu_passes.len(), |ui, row_range| {
            for idx in row_range {
                let pass = &frame.gpu_passes[idx];
                let (ref label, ms) = rendered_out[idx];
                let pct = (ms / gpu_total) * 100.0;
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(name_w, row_h),
                        egui::Label::new(egui::RichText::new(label).monospace().size(11.0))
                            .truncate(),
                    );
                    let bar_w = (ui.available_width() - val_w - 8.0).max(40.0);
                    let (bar_rect, _) =
                        ui.allocate_exact_size(vec2(bar_w, row_h - 2.0), Sense::hover());
                    let painter = ui.painter_at(bar_rect);
                    painter.rect_filled(bar_rect, 2.0, Color32::from_rgb(28, 31, 40));
                    let fill_w = ((ms / scale_ms).clamp(0.0, 1.0) * bar_rect.width())
                        .max(if ms > 0.0 { 1.5 } else { 0.0 });
                    let fill = Rect::from_min_size(bar_rect.min, vec2(fill_w, bar_rect.height()));
                    painter.rect_filled(fill, 2.0, pass_color(&pass.name));
                    ui.add_sized(
                        Vec2::new(val_w, row_h),
                        egui::Label::new(
                            egui::RichText::new(format!("{ms:5.2} ms ({pct:4.1}%)"))
                                .monospace()
                                .size(11.0),
                        ),
                    );
                });
            }
        });
}
