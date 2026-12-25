//! Floating collapsible `GPU time` and `CPU time` viewport cards with `120`-frame filled area
//! sparklines for `svet-editor` (Plan 0186).
//!
//! Off by default (`0` polls, `0` draws when hidden), respecting `svet-editor`'s `1 Hz` idle
//! throttle when settled. Stores a compact `120`-frame history (`< 32 KiB` RAM, `+0 B` VRAM)
//! fed by `InspectApp::latest_timing` in every build (no `--features profiler` required).

use egui::{
    Align2, Color32, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui, epaint::Mesh,
    epaint::Vertex, pos2, vec2,
};
use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use svet_runtime::profiler::{CpuStages, TimingSample};

pub use svet_runtime::profiler::GpuPassGroup as GpuGroup;

/// Maximum number of drawn frames retained in the floating Timing HUD sparkline ring.
pub const TIMING_HUD_CAPACITY: usize = 120;

const CARD_PAD: f32 = 8.0;
const CARD_INNER_PAD: f32 = 7.0;
const ROW_H: f32 = 16.0;
const HEADER_H: f32 = 18.0;
const COL_HDR_H: f32 = 14.0;
const SPARK_W: f32 = 84.0;
const MS_COL_W: f32 = 46.0;
const BUDGET_60_MS: f32 = 16.6;

/// Classifies a named GPU pass into its [`GpuGroup`] (delegating to `svet_runtime::profiler`).
pub fn classify_gpu_pass(name: &str) -> GpuGroup {
    GpuGroup::of_pass(name)
}

/// Distinct sparkline and swatch color for one [`GpuGroup`].
pub const fn gpu_group_color(group: GpuGroup) -> Color32 {
    match group {
        GpuGroup::SkyAtmosphere => Color32::from_rgb(92, 188, 245),
        GpuGroup::MarchFar => Color32::from_rgb(242, 174, 72),
        GpuGroup::LightingGi => Color32::from_rgb(98, 212, 148),
        GpuGroup::Fsr2 => Color32::from_rgb(184, 134, 248),
        GpuGroup::PostUi => Color32::from_rgb(240, 118, 152),
        GpuGroup::Other => Color32::from_rgb(196, 178, 116),
    }
}

/// Collapsible stage groups on the bottom-right `CPU time` card (Plan 0186).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CpuGroup {
    StreamSync,
    BakeQueue,
    Prepare,
    Encode,
    SubmitReadback,
    Waiting,
}

impl CpuGroup {
    /// All CPU stage groups in card order.
    pub const ALL: [Self; 6] = [
        Self::StreamSync,
        Self::BakeQueue,
        Self::Prepare,
        Self::Encode,
        Self::SubmitReadback,
        Self::Waiting,
    ];

    /// Card row label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::StreamSync => "Stream & Sync",
            Self::BakeQueue => "Bake Queue",
            Self::Prepare => "Prepare",
            Self::Encode => "Encode",
            Self::SubmitReadback => "Submit & Readback",
            Self::Waiting => "Waiting",
        }
    }

    /// Whether this CPU group has expandable child rows.
    pub const fn has_children(self) -> bool {
        matches!(
            self,
            Self::StreamSync | Self::BakeQueue | Self::SubmitReadback
        )
    }

    /// Distinct sparkline and swatch color for this CPU group.
    pub const fn color(self) -> Color32 {
        match self {
            Self::StreamSync => Color32::from_rgb(88, 198, 214),
            Self::BakeQueue => Color32::from_rgb(240, 186, 78),
            Self::Prepare => Color32::from_rgb(104, 162, 246),
            Self::Encode => Color32::from_rgb(106, 212, 152),
            Self::SubmitReadback => Color32::from_rgb(238, 122, 116),
            Self::Waiting => Color32::from_rgb(122, 130, 146),
        }
    }

    /// Reads this group's duration from one `CpuStages` sample.
    pub fn value_of(self, cpu: &CpuStages) -> f32 {
        match self {
            Self::StreamSync => sanitize_ms(cpu.stream_sync_ms()),
            Self::BakeQueue => sanitize_ms(cpu.bake_queue_ms),
            Self::Prepare => sanitize_ms(cpu.prepare_ms),
            Self::Encode => sanitize_ms(cpu.encode_ms),
            Self::SubmitReadback => sanitize_ms(cpu.submit_readback_ms()),
            Self::Waiting => sanitize_ms(cpu.waiting_ms),
        }
    }
}

/// Snapshot of one rendered row in either corner card (for deterministic CPU tests and hit checks).
#[derive(Clone, Debug, PartialEq)]
pub struct TimingRowSnapshot {
    pub label: String,
    pub ms: f32,
    pub is_child: bool,
    pub expanded: bool,
    pub row_rect: Rect,
    pub toggle_rect: Option<Rect>,
}

/// Compact per-frame history entry keeping 120 frames well under `< 64 KiB` RAM (`~24 KiB`).
#[derive(Clone, Debug)]
struct HistoryEntry {
    index: u64,
    main_ms: f32,
    bake_ms: Option<f32>,
    bake_gpu_ms: Option<f32>,
    cpu: CpuStages,
    /// Per-pass GPU durations indexed by `TimingHudUi::pass_names`.
    gpu_pass_ms: Vec<f32>,
    /// Pre-summed GPU group durations in [`GpuGroup::ALL`] order.
    gpu_group_ms: [f32; 6],
    /// Sum of all passes in `gpu_pass_ms`.
    gpu_total_ms: f32,
}

/// Persistent UI state for the floating `GPU time` and `CPU time` sparkline HUD (Plan 0186).
#[derive(Debug)]
pub struct TimingHudUi {
    /// Whether the floating Timing HUD cards are visible (`false` by default).
    pub visible: bool,
    /// Shared pass names for `HistoryEntry::gpu_pass_ms` (allocated once per unique pass name).
    pass_names: Vec<Cow<'static, str>>,
    /// Classified [`GpuGroup`] aligned 1:1 with `pass_names`.
    pass_groups: Vec<GpuGroup>,
    /// Bounded `120`-frame live sample ring.
    history: VecDeque<HistoryEntry>,
    /// Expanded GPU stage groups.
    expanded_gpu: HashSet<GpuGroup>,
    /// Expanded CPU stage groups.
    expanded_cpu: HashSet<CpuGroup>,
    /// Last rendered bottom-left `GPU time` card rect in logical points.
    pub last_gpu_card_rect: Option<Rect>,
    /// Last rendered bottom-right `CPU time` card rect in logical points.
    pub last_cpu_card_rect: Option<Rect>,
    /// Rendered rows from the last `GPU time` card paint.
    pub last_gpu_rows: Vec<TimingRowSnapshot>,
    /// Rendered rows from the last `CPU time` card paint.
    pub last_cpu_rows: Vec<TimingRowSnapshot>,
    /// Reused scratch buffer for sparkline series values (zero per-row heap allocation).
    scratch: Vec<f32>,
}

impl Default for TimingHudUi {
    fn default() -> Self {
        Self {
            visible: false,
            pass_names: Vec::new(),
            pass_groups: Vec::new(),
            history: VecDeque::with_capacity(TIMING_HUD_CAPACITY),
            expanded_gpu: HashSet::new(),
            expanded_cpu: HashSet::new(),
            last_gpu_card_rect: None,
            last_cpu_card_rect: None,
            last_gpu_rows: Vec::new(),
            last_cpu_rows: Vec::new(),
            scratch: Vec::with_capacity(TIMING_HUD_CAPACITY),
        }
    }
}

impl TimingHudUi {
    /// Number of samples currently buffered in the ring (`0..=TIMING_HUD_CAPACITY`).
    pub fn len(&self) -> usize {
        self.history.len()
    }

    /// Whether no samples have been pushed yet.
    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    /// Clears recorded rects and row snapshots when the HUD is hidden (`F11` or toggled off).
    pub fn clear_painted(&mut self) {
        self.last_gpu_card_rect = None;
        self.last_cpu_card_rect = None;
        self.last_gpu_rows.clear();
        self.last_cpu_rows.clear();
    }

    /// Whether GPU stage group `group` is currently expanded.
    pub fn is_gpu_group_expanded(&self, group: GpuGroup) -> bool {
        self.expanded_gpu.contains(&group)
    }

    /// Sets whether GPU stage group `group` is expanded.
    pub fn set_gpu_group_expanded(&mut self, group: GpuGroup, expanded: bool) {
        if expanded {
            self.expanded_gpu.insert(group);
        } else {
            self.expanded_gpu.remove(&group);
        }
    }

    /// Whether CPU stage group `group` is currently expanded.
    pub fn is_cpu_group_expanded(&self, group: CpuGroup) -> bool {
        self.expanded_cpu.contains(&group)
    }

    /// Sets whether CPU stage group `group` is expanded.
    pub fn set_cpu_group_expanded(&mut self, group: CpuGroup, expanded: bool) {
        if expanded {
            self.expanded_cpu.insert(group);
        } else {
            self.expanded_cpu.remove(&group);
        }
    }

    /// Expands every collapsible GPU and CPU group (used by benchmark/overhead rigs).
    pub fn expand_all(&mut self) {
        for g in GpuGroup::ALL {
            self.expanded_gpu.insert(g);
        }
        for g in CpuGroup::ALL {
            if g.has_children() {
                self.expanded_cpu.insert(g);
            }
        }
    }

    /// Collapses every GPU and CPU group.
    pub fn collapse_all(&mut self) {
        self.expanded_gpu.clear();
        self.expanded_cpu.clear();
    }

    /// Appends one [`TimingSample`] into the bounded `120`-frame ring (deduplicating consecutive
    /// identical frame indices so idle/loading frames never double-record).
    pub fn push(&mut self, sample: TimingSample) {
        if self
            .history
            .back()
            .is_some_and(|last| last.index == sample.index)
        {
            return;
        }
        for pass in &sample.gpu_passes {
            if !self
                .pass_names
                .iter()
                .any(|n| n.as_ref() == pass.name.as_ref())
            {
                let grp = classify_gpu_pass(&pass.name);
                self.pass_names.push(pass.name.clone());
                self.pass_groups.push(grp);
            }
        }
        let mut gpu_pass_ms = vec![0.0f32; self.pass_names.len()];
        let mut gpu_group_ms = [0.0f32; 6];
        let mut gpu_total_ms = 0.0f32;
        for pass in &sample.gpu_passes {
            let ms = sanitize_ms(pass.ms);
            if let Some(pos) = self
                .pass_names
                .iter()
                .position(|n| n.as_ref() == pass.name.as_ref())
            {
                gpu_pass_ms[pos] += ms;
                gpu_group_ms[group_idx(self.pass_groups[pos])] += ms;
                gpu_total_ms += ms;
            }
        }
        if self.history.len() == TIMING_HUD_CAPACITY {
            self.history.pop_front();
        }
        self.history.push_back(HistoryEntry {
            index: sample.index,
            main_ms: sanitize_ms(sample.main_ms),
            bake_ms: sample.bake_ms.map(sanitize_ms),
            bake_gpu_ms: sample.bake_gpu_ms.map(sanitize_ms),
            cpu: sample.cpu,
            gpu_pass_ms,
            gpu_group_ms,
            gpu_total_ms,
        });
    }

    /// Draws the bottom-left `GPU time` and bottom-right `CPU time` corner cards over viewport
    /// rect `r`, returning their painted rects for `Chrome::pill_rects` hit protection.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        placement_bar_rect: Option<Rect>,
        gizmo_rect: Option<Rect>,
    ) -> [Rect; 2] {
        self.last_gpu_rows.clear();
        self.last_cpu_rows.clear();

        let card_w = (r.width() * 0.45).clamp(210.0, 292.0).min(r.width() - 12.0);
        let bottom_y = compute_card_bottom_y(r, card_w, placement_bar_rect);
        let max_h = (bottom_y - (r.min.y + 8.0)).max(84.0);
        let right_max_h = gizmo_rect.map_or(max_h, |g| (bottom_y - (g.max.y + 6.0)).max(84.0));

        let gpu_spec = self.build_gpu_rows();
        let cpu_spec = self.build_cpu_rows();

        let gpu_h = card_height(gpu_spec.len(), self.gpu_unavailable()).min(max_h);
        let cpu_h = card_height(cpu_spec.len(), self.history.is_empty()).min(right_max_h);

        let gpu_rect = Rect::from_min_size(
            pos2(r.min.x + CARD_PAD, (bottom_y - gpu_h).max(r.min.y + 4.0)),
            vec2(card_w, gpu_h),
        );
        let cpu_rect = Rect::from_min_size(
            pos2(
                (r.max.x - CARD_PAD - card_w).max(r.min.x + CARD_PAD),
                (bottom_y - cpu_h).max(r.min.y + 4.0),
            ),
            vec2(card_w, cpu_h),
        );

        let gpu_toggle = self.paint_card(
            ui,
            gpu_rect,
            "GPU time",
            &gpu_spec,
            self.gpu_unavailable()
                .then_some(if self.history.is_empty() {
                    "Waiting for timing samples..."
                } else {
                    "GPU timestamps unavailable"
                }),
            true,
        );
        let cpu_toggle = self.paint_card(
            ui,
            cpu_rect,
            "CPU time",
            &cpu_spec,
            self.history
                .is_empty()
                .then_some("Waiting for timing samples..."),
            false,
        );

        if let Some(RowAction::Gpu(g)) = gpu_toggle {
            let expanded = !self.expanded_gpu.contains(&g);
            self.set_gpu_group_expanded(g, expanded);
            ui.ctx().request_repaint();
        }
        if let Some(RowAction::Cpu(g)) = cpu_toggle {
            let expanded = !self.expanded_cpu.contains(&g);
            self.set_cpu_group_expanded(g, expanded);
            ui.ctx().request_repaint();
        }

        self.last_gpu_card_rect = Some(gpu_rect);
        self.last_cpu_card_rect = Some(cpu_rect);
        [gpu_rect, cpu_rect]
    }

    fn gpu_unavailable(&self) -> bool {
        self.history.is_empty()
            || (self.pass_names.is_empty()
                && self
                    .history
                    .iter()
                    .all(|h| h.bake_gpu_ms.is_none_or(|v| v <= 0.0)))
    }

    fn build_gpu_rows(&self) -> Vec<CardRowSpec> {
        let Some(latest) = self.history.back() else {
            return Vec::new();
        };
        if self.gpu_unavailable() {
            return Vec::new();
        }
        let mut rows = Vec::with_capacity(16);
        rows.push(CardRowSpec {
            label: "Frame".to_owned(),
            ms: latest.gpu_total_ms,
            color: FRAME_COLOR,
            is_child: false,
            expanded: false,
            action: None,
            source: SeriesSource::GpuTotal,
            show_budget_line: true,
        });
        let has_other = self.pass_groups.contains(&GpuGroup::Other);
        for grp in GpuGroup::ALL {
            if grp == GpuGroup::Other && !has_other {
                continue;
            }
            let gi = group_idx(grp);
            let expanded = self.expanded_gpu.contains(&grp);
            let has_kids = self.pass_groups.contains(&grp);
            let color = gpu_group_color(grp);
            rows.push(CardRowSpec {
                label: grp.label().to_owned(),
                ms: latest.gpu_group_ms[gi],
                color,
                is_child: false,
                expanded,
                action: has_kids.then_some(RowAction::Gpu(grp)),
                source: SeriesSource::GpuGroup(gi),
                show_budget_line: false,
            });
            if expanded {
                for (pi, name) in self.pass_names.iter().enumerate() {
                    if self.pass_groups[pi] == grp {
                        rows.push(CardRowSpec {
                            label: name.to_string(),
                            ms: latest.gpu_pass_ms.get(pi).copied().unwrap_or(0.0),
                            color: soften_color(color),
                            is_child: true,
                            expanded: false,
                            action: None,
                            source: SeriesSource::GpuPass(pi),
                            show_budget_line: false,
                        });
                    }
                }
            }
        }
        let has_bake_gpu = self
            .history
            .iter()
            .any(|h| h.bake_gpu_ms.is_some_and(|v| v > 0.0));
        if has_bake_gpu {
            rows.push(CardRowSpec {
                label: "Bake GPU".to_owned(),
                ms: latest.bake_gpu_ms.unwrap_or(0.0),
                color: BAKE_GPU_COLOR,
                is_child: false,
                expanded: false,
                action: None,
                source: SeriesSource::BakeGpu,
                show_budget_line: false,
            });
        }
        rows
    }

    fn build_cpu_rows(&self) -> Vec<CardRowSpec> {
        let Some(latest) = self.history.back() else {
            return Vec::new();
        };
        let has_bake_thread = self.history.iter().any(|h| h.bake_ms.is_some());
        let mut rows = Vec::with_capacity(16);
        rows.push(CardRowSpec {
            label: "Frame".to_owned(),
            ms: latest.main_ms,
            color: FRAME_COLOR,
            is_child: false,
            expanded: false,
            action: None,
            source: SeriesSource::CpuMain,
            show_budget_line: true,
        });
        for grp in CpuGroup::ALL {
            let expanded = self.expanded_cpu.contains(&grp);
            let can_expand = match grp {
                CpuGroup::BakeQueue => has_bake_thread,
                other => other.has_children(),
            };
            rows.push(CardRowSpec {
                label: grp.label().to_owned(),
                ms: grp.value_of(&latest.cpu),
                color: grp.color(),
                is_child: false,
                expanded,
                action: can_expand.then_some(RowAction::Cpu(grp)),
                source: SeriesSource::CpuGroup(grp),
                show_budget_line: false,
            });
            if expanded && can_expand {
                let child_color = soften_color(grp.color());
                match grp {
                    CpuGroup::StreamSync => {
                        for (name, field) in [
                            ("update", CpuLeaf::Update),
                            ("poll", CpuLeaf::Poll),
                            ("events", CpuLeaf::Events),
                            ("sync", CpuLeaf::Sync),
                        ] {
                            rows.push(CardRowSpec {
                                label: name.to_owned(),
                                ms: field.value_of(latest),
                                color: child_color,
                                is_child: true,
                                expanded: false,
                                action: None,
                                source: SeriesSource::CpuLeaf(field),
                                show_budget_line: false,
                            });
                        }
                    }
                    CpuGroup::BakeQueue => {
                        for (name, field) in [
                            ("queue step", CpuLeaf::BakeQueue),
                            ("bake thread", CpuLeaf::BakeThread),
                        ] {
                            rows.push(CardRowSpec {
                                label: name.to_owned(),
                                ms: field.value_of(latest),
                                color: child_color,
                                is_child: true,
                                expanded: false,
                                action: None,
                                source: SeriesSource::CpuLeaf(field),
                                show_budget_line: false,
                            });
                        }
                    }
                    CpuGroup::SubmitReadback => {
                        for (name, field) in
                            [("submit", CpuLeaf::Submit), ("readback", CpuLeaf::After)]
                        {
                            rows.push(CardRowSpec {
                                label: name.to_owned(),
                                ms: field.value_of(latest),
                                color: child_color,
                                is_child: true,
                                expanded: false,
                                action: None,
                                source: SeriesSource::CpuLeaf(field),
                                show_budget_line: false,
                            });
                        }
                    }
                    CpuGroup::Prepare | CpuGroup::Encode | CpuGroup::Waiting => {}
                }
            }
        }
        rows
    }

    fn fill_series(&mut self, source: SeriesSource) {
        self.scratch.clear();
        for entry in &self.history {
            let v = match source {
                SeriesSource::GpuTotal => entry.gpu_total_ms,
                SeriesSource::GpuGroup(gi) => entry.gpu_group_ms[gi],
                SeriesSource::GpuPass(pi) => entry.gpu_pass_ms.get(pi).copied().unwrap_or(0.0),
                SeriesSource::BakeGpu => entry.bake_gpu_ms.unwrap_or(0.0),
                SeriesSource::CpuMain => entry.main_ms,
                SeriesSource::CpuGroup(g) => g.value_of(&entry.cpu),
                SeriesSource::CpuLeaf(leaf) => leaf.value_of(entry),
            };
            self.scratch.push(sanitize_ms(v));
        }
    }

    fn paint_card(
        &mut self,
        ui: &mut Ui,
        card_rect: Rect,
        title: &str,
        rows: &[CardRowSpec],
        empty_msg: Option<&str>,
        is_gpu: bool,
    ) -> Option<RowAction> {
        let painter = ui.painter_at(card_rect);
        let bg = Color32::from_rgba_unmultiplied(14, 17, 23, 212);
        let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(84, 94, 114, 155));
        painter.rect(card_rect, 6.0, bg, stroke, StrokeKind::Inside);

        // Register background click capture so clicking card padding never reaches the viewport.
        let _ = ui.interact(
            card_rect,
            ui.make_persistent_id(("timing_hud_card", title)),
            Sense::click(),
        );

        let inner = card_rect.shrink(CARD_INNER_PAD);
        let title_font = FontId::monospace(11.5);
        let col_font = FontId::monospace(9.5);
        let row_font = FontId::monospace(10.5);

        // Title bar.
        let mut y = inner.min.y;
        painter.text(
            pos2(inner.min.x, y + HEADER_H * 0.5),
            Align2::LEFT_CENTER,
            title,
            title_font,
            Color32::WHITE,
        );
        let count_text = format!("{:>3}f", self.history.len());
        painter.text(
            pos2(inner.max.x, y + HEADER_H * 0.5),
            Align2::RIGHT_CENTER,
            count_text,
            col_font.clone(),
            Color32::from_rgb(148, 156, 172),
        );
        y += HEADER_H;

        if let Some(msg) = empty_msg {
            painter.text(
                pos2(inner.min.x, y + 12.0),
                Align2::LEFT_CENTER,
                msg,
                row_font,
                Color32::from_rgb(162, 170, 186),
            );
            return None;
        }

        // Column headers: Stage | ms | History.
        let spark_x1 = inner.max.x;
        let spark_x0 = (spark_x1 - SPARK_W).max(inner.min.x + 80.0);
        let ms_x1 = spark_x0 - 6.0;
        let stage_x1 = (ms_x1 - MS_COL_W - 4.0).max(inner.min.x + 40.0);
        let hdr_color = Color32::from_rgb(142, 150, 166);
        painter.text(
            pos2(inner.min.x, y + COL_HDR_H * 0.5),
            Align2::LEFT_CENTER,
            "Stage",
            col_font.clone(),
            hdr_color,
        );
        painter.text(
            pos2(ms_x1, y + COL_HDR_H * 0.5),
            Align2::RIGHT_CENTER,
            "ms",
            col_font.clone(),
            hdr_color,
        );
        painter.text(
            pos2(spark_x0 + 2.0, y + COL_HDR_H * 0.5),
            Align2::LEFT_CENTER,
            "History",
            col_font,
            hdr_color,
        );
        y += COL_HDR_H;
        painter.line_segment(
            [pos2(inner.min.x, y), pos2(inner.max.x, y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 100, 120, 100)),
        );
        y += 3.0;

        let mut clicked_action = None;
        let geom = CardCols {
            inner,
            stage_x1,
            ms_x1,
            spark_x0,
            spark_x1,
        };
        for (i, row) in rows.iter().enumerate() {
            if y + ROW_H > inner.max.y + 1.0 {
                break;
            }
            let (snap, act) = self.paint_card_row(ui, &painter, title, i, row, y, &geom, &row_font);
            if act.is_some() {
                clicked_action = act;
            }
            if is_gpu {
                self.last_gpu_rows.push(snap);
            } else {
                self.last_cpu_rows.push(snap);
            }
            y += ROW_H;
        }
        clicked_action
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "paints one Timing HUD row with explicit column geometry and reused scratch series"
    )]
    fn paint_card_row(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        title: &str,
        index: usize,
        row: &CardRowSpec,
        y: f32,
        geom: &CardCols,
        row_font: &FontId,
    ) -> (TimingRowSnapshot, Option<RowAction>) {
        let row_rect =
            Rect::from_min_size(pos2(geom.inner.min.x, y), vec2(geom.inner.width(), ROW_H));
        let cy = row_rect.center().y;
        let mut clicked = None;
        let mut toggle_rect = None;

        if let Some(act) = row.action {
            let hit_rect = Rect::from_min_max(row_rect.min, pos2(geom.ms_x1, row_rect.max.y));
            let resp = ui
                .interact(
                    hit_rect,
                    ui.make_persistent_id(("timing_hud_row", title, index, &row.label)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                painter.rect_filled(
                    row_rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                );
            }
            if resp.clicked() {
                clicked = Some(act);
            }
            toggle_rect = Some(hit_rect);
        }

        let indent = if row.is_child { 12.0 } else { 0.0 };
        let mut label_x = geom.inner.min.x + indent;
        if row.action.is_some() {
            let chev = if row.expanded { "v" } else { ">" };
            painter.text(
                pos2(label_x + 4.0, cy),
                Align2::CENTER_CENTER,
                chev,
                row_font.clone(),
                Color32::from_rgb(176, 184, 200),
            );
        }
        label_x += 11.0;
        painter.circle_filled(pos2(label_x + 2.5, cy), 2.5, row.color);
        label_x += 8.0;

        let stage_clip = Rect::from_min_max(
            pos2(label_x, row_rect.min.y),
            pos2(geom.stage_x1.max(label_x), row_rect.max.y),
        );
        let text_color = if row.label == "Waiting" {
            Color32::from_rgb(148, 156, 170)
        } else if row.is_child {
            Color32::from_rgb(198, 204, 218)
        } else {
            Color32::from_rgb(232, 236, 244)
        };
        painter.with_clip_rect(stage_clip).text(
            pos2(label_x, cy),
            Align2::LEFT_CENTER,
            &row.label,
            row_font.clone(),
            text_color,
        );
        painter.text(
            pos2(geom.ms_x1, cy),
            Align2::RIGHT_CENTER,
            format!("{:>6.2}", row.ms),
            row_font.clone(),
            text_color,
        );

        let spark_rect = Rect::from_min_max(
            pos2(geom.spark_x0, row_rect.min.y + 1.5),
            pos2(geom.spark_x1, row_rect.max.y - 1.5),
        );
        self.fill_series(row.source);
        paint_sparkline(
            painter,
            spark_rect,
            &self.scratch,
            row.color,
            row.show_budget_line,
        );

        let snap = TimingRowSnapshot {
            label: row.label.clone(),
            ms: row.ms,
            is_child: row.is_child,
            expanded: row.expanded,
            row_rect,
            toggle_rect,
        };
        (snap, clicked)
    }
}

struct CardCols {
    inner: Rect,
    stage_x1: f32,
    ms_x1: f32,
    spark_x0: f32,
    spark_x1: f32,
}

const FRAME_COLOR: Color32 = Color32::from_rgb(178, 186, 202);
const BAKE_GPU_COLOR: Color32 = Color32::from_rgb(245, 206, 86);

#[derive(Clone, Copy, Debug)]
enum RowAction {
    Gpu(GpuGroup),
    Cpu(CpuGroup),
}

#[derive(Clone, Copy, Debug)]
enum CpuLeaf {
    Update,
    Poll,
    Events,
    Sync,
    BakeQueue,
    BakeThread,
    Submit,
    After,
}

impl CpuLeaf {
    fn value_of(self, entry: &HistoryEntry) -> f32 {
        let c = &entry.cpu;
        match self {
            Self::Update => sanitize_ms(c.update_ms),
            Self::Poll => sanitize_ms(c.poll_ms),
            Self::Events => sanitize_ms(c.events_ms),
            Self::Sync => sanitize_ms(c.sync_ms),
            Self::BakeQueue => sanitize_ms(c.bake_queue_ms),
            Self::BakeThread => entry.bake_ms.unwrap_or(0.0),
            Self::Submit => sanitize_ms(c.submit_ms),
            Self::After => sanitize_ms(c.after_ms),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum SeriesSource {
    GpuTotal,
    GpuGroup(usize),
    GpuPass(usize),
    BakeGpu,
    CpuMain,
    CpuGroup(CpuGroup),
    CpuLeaf(CpuLeaf),
}

struct CardRowSpec {
    label: String,
    ms: f32,
    color: Color32,
    is_child: bool,
    expanded: bool,
    action: Option<RowAction>,
    source: SeriesSource,
    show_budget_line: bool,
}

const fn group_idx(g: GpuGroup) -> usize {
    match g {
        GpuGroup::SkyAtmosphere => 0,
        GpuGroup::MarchFar => 1,
        GpuGroup::LightingGi => 2,
        GpuGroup::Fsr2 => 3,
        GpuGroup::PostUi => 4,
        GpuGroup::Other => 5,
    }
}

fn sanitize_ms(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn soften_color(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgb(
        ((u16::from(r) * 3 + 180) / 4) as u8,
        ((u16::from(g) * 3 + 180) / 4) as u8,
        ((u16::from(b) * 3 + 180) / 4) as u8,
    )
}

fn card_height(rows: usize, empty: bool) -> f32 {
    if empty {
        CARD_INNER_PAD * 2.0 + HEADER_H + 24.0
    } else {
        CARD_INNER_PAD * 2.0 + HEADER_H + COL_HDR_H + 4.0 + rows as f32 * ROW_H
    }
}

/// Computes the card bottom Y coordinate, lifting both corner cards above the centered contextual
/// placement bar when viewport width is narrow enough that they would overlap.
fn compute_card_bottom_y(r: Rect, card_w: f32, placement_bar_rect: Option<Rect>) -> f32 {
    let default_bottom = r.max.y - CARD_PAD;
    let Some(pbar) = placement_bar_rect else {
        return default_bottom;
    };
    let left_card_max_x = r.min.x + CARD_PAD + card_w;
    let right_card_min_x = r.max.x - CARD_PAD - card_w;
    let overlaps_x = left_card_max_x + 6.0 > pbar.min.x || right_card_min_x - 6.0 < pbar.max.x;
    if overlaps_x {
        (pbar.min.y - 6.0).min(default_bottom)
    } else {
        default_bottom
    }
}

/// Paints a color-coded filled area sparkline right-aligned inside `rect` over up to
/// [`TIMING_HUD_CAPACITY`] samples using one triangle-strip mesh + one top polyline stroke.
fn paint_sparkline(
    painter: &egui::Painter,
    rect: Rect,
    values: &[f32],
    color: Color32,
    show_budget_line: bool,
) {
    painter.rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(8, 10, 15, 185));
    if values.is_empty() || rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let peak = values.iter().copied().fold(0.0f32, f32::max);
    let floor = if show_budget_line { 4.0 } else { 0.5 };
    let y_max = (peak * 1.15).max(floor);

    if show_budget_line && y_max >= BUDGET_60_MS {
        let by = rect.max.y - (BUDGET_60_MS / y_max).clamp(0.0, 1.0) * rect.height();
        painter.line_segment(
            [pos2(rect.min.x, by), pos2(rect.max.x, by)],
            Stroke::new(0.75, Color32::from_rgba_unmultiplied(235, 198, 96, 95)),
        );
    }

    let n = values.len();
    let slots = TIMING_HUD_CAPACITY.max(n);
    let step_x = rect.width() / (slots.saturating_sub(1).max(1)) as f32;
    let start_slot = slots - n;

    if n == 1 {
        let v = (values[0] / y_max).clamp(0.0, 1.0);
        let y = rect.max.y - v * rect.height();
        let x0 = (rect.max.x - 2.0).max(rect.min.x);
        painter.rect_filled(
            Rect::from_min_max(pos2(x0, y), pos2(rect.max.x, rect.max.y)),
            0.0,
            color,
        );
        return;
    }

    let [cr, cg, cb, _] = color.to_array();
    let fill = Color32::from_rgba_unmultiplied(cr, cg, cb, 72);
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(n * 2);
    mesh.indices.reserve((n - 1) * 6);
    let mut line_pts = Vec::with_capacity(n);

    for (i, &val) in values.iter().enumerate() {
        let x = rect.min.x + (start_slot + i) as f32 * step_x;
        let frac = (val / y_max).clamp(0.0, 1.0);
        let y = rect.max.y - frac * rect.height();
        let top = pos2(x, y);
        let bot = pos2(x, rect.max.y);
        line_pts.push(top);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos: top,
            uv: egui::epaint::WHITE_UV,
            color: fill,
        });
        mesh.vertices.push(Vertex {
            pos: bot,
            uv: egui::epaint::WHITE_UV,
            color: fill,
        });
        if i > 0 {
            let prev = base - 2;
            mesh.indices
                .extend_from_slice(&[prev, prev + 1, base, base, prev + 1, base + 1]);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(line_pts, Stroke::new(1.2, color)));
}
