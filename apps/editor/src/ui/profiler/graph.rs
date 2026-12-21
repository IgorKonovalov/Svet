//! 240-frame stacked bar chart and per-pass horizontal GPU budget bars for the in-editor
//! `Profiler` tab (Plan 0171 Phase 2, ADR-0126).

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use svet_runtime::profiler::ProfilerFrame;

/// Number of frame slots spanned by the profiler bar chart (matches `flythrough::profiler::RING`).
pub const GRAPH_SLOTS: usize = 240;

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

/// Output of one [`draw_frame_graph`] pass: the plot rect and any frame position clicked.
#[derive(Clone, Copy, Debug, Default)]
pub struct GraphOutput {
    pub rect: Option<Rect>,
    pub clicked_pos: Option<usize>,
}

/// Returns the logical center point of bar `frame_pos` inside a graph `rect` holding `frame_count`
/// right-aligned frames out of [`GRAPH_SLOTS`].
pub fn bar_center_in(rect: Rect, frame_count: usize, frame_pos: usize) -> Option<Pos2> {
    if frame_count == 0 || frame_pos >= frame_count || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let slots = GRAPH_SLOTS.max(frame_count);
    let offset = slots - frame_count;
    let bar_w = rect.width() / slots as f32;
    let x = rect.min.x + (offset + frame_pos) as f32 * bar_w + bar_w * 0.5;
    let y = rect.center().y;
    Some(pos2(x, y))
}

/// Maps an X coordinate inside `rect` back to a frame index in `0..frame_count`.
fn pos_x_to_frame(rect: Rect, frame_count: usize, x: f32) -> Option<usize> {
    if frame_count == 0 || rect.width() <= 0.0 {
        return None;
    }
    let slots = GRAPH_SLOTS.max(frame_count);
    let offset = slots - frame_count;
    let bar_w = rect.width() / slots as f32;
    let slot = ((x - rect.min.x) / bar_w).floor() as isize;
    let rel = slot - offset as isize;
    if rel < 0 {
        return Some(0);
    }
    Some((rel as usize).min(frame_count - 1))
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

/// Draws the 240-frame stacked bar chart with `16.6 ms` and `33.3 ms` budget lines and
/// click-to-freeze hit-testing.
pub fn draw_frame_graph(
    ui: &mut Ui,
    frames: &[ProfilerFrame],
    selected_pos: Option<usize>,
    mode: GraphMode,
    arm_threshold_ms: Option<f32>,
    height: f32,
) -> GraphOutput {
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height.max(52.0)), Sense::click());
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
            "No profiler frames yet",
            FontId::monospace(11.0),
            Color32::from_rgb(145, 152, 168),
        );
        return GraphOutput {
            rect: Some(rect),
            clicked_pos: None,
        };
    }

    let max_ms = frames
        .iter()
        .map(|f| match mode {
            GraphMode::CpuVsGpu => f.wall_ms.max(f.main_ms + f.gpu_total_ms()),
            GraphMode::PerPass => f.gpu_total_ms().max(0.1),
        })
        .fold(0.0f32, f32::max);
    let y_max = (max_ms * 1.12).max(BUDGET_30_MS + 4.0);

    paint_bars(&painter, rect, frames, selected_pos, mode, y_max);
    paint_budget_lines(&painter, rect, y_max, arm_threshold_ms);

    let clicked_pos = if response.clicked() {
        response
            .interact_pointer_pos()
            .and_then(|p| pos_x_to_frame(rect, frames.len(), p.x))
    } else {
        None
    };

    if let Some(hover) = response.hover_pos()
        && let Some(pos) = pos_x_to_frame(rect, frames.len(), hover.x)
    {
        let f = &frames[pos];
        let gpu_total = f.gpu_total_ms();
        let top_pass = f
            .gpu_passes
            .iter()
            .max_by(|a, b| a.ms.total_cmp(&b.ms))
            .map(|p| format!(" | top gpu:{} {:.2} ms", p.name, p.ms))
            .unwrap_or_default();
        response.on_hover_text(format!(
            "frame #{} | wall {:.2} ms | CPU {:.2} ms | GPU {:.2} ms{top_pass}",
            f.index, f.wall_ms, f.main_ms, gpu_total
        ));
    }

    GraphOutput {
        rect: Some(rect),
        clicked_pos,
    }
}

fn paint_bars(
    painter: &egui::Painter,
    rect: Rect,
    frames: &[ProfilerFrame],
    selected_pos: Option<usize>,
    mode: GraphMode,
    y_max: f32,
) {
    let slots = GRAPH_SLOTS.max(frames.len());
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
    let spike_color = Color32::from_rgb(235, 84, 84);

    for (i, f) in frames.iter().enumerate() {
        let x0 = rect.min.x + (offset + i) as f32 * bar_w;
        let x1 = (x0 + bar_w - gap).max(x0 + 1.0);
        match mode {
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
                let wall = f.wall_ms.max(acc);
                if wall > acc {
                    let cap_color = if f.wall_ms > BUDGET_60_MS {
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
            }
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
