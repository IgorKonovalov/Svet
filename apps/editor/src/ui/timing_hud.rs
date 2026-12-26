//! Floating collapsible `GPU time` and `CPU time` viewport cards with `120`-frame filled area
//! sparklines for `svet-editor` (Plan 0186).
//!
//! Off by default (`0` polls, `0` draws when hidden), respecting `svet-editor`'s `1 Hz` idle
//! throttle when settled. Stores a compact `120`-frame history (`< 32 KiB` RAM, `+0 B` VRAM)
//! fed by `InspectApp::latest_timing` in every build (no `--features profiler` required).

#[path = "timing_hud_mesh.rs"]
mod mesh;

use egui::{
    Align2, Color32, FontId, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    epaint::Mesh,
    pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};
use mesh::{
    card_height, clamp_card_pos, compute_card_bottom_y, push_rect, push_sparkline, sanitize_ms,
    soften_color,
};
use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::sync::Arc;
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
    /// Optional user-dragged top-left position for the `GPU time` card (`None` = default corner).
    pub gpu_card_pos: Option<egui::Pos2>,
    /// Optional user-dragged top-left position for the `CPU time` card (`None` = default corner).
    pub cpu_card_pos: Option<egui::Pos2>,
    /// Last rendered `GPU time` card rect in logical points.
    pub last_gpu_card_rect: Option<Rect>,
    /// Last rendered `CPU time` card rect in logical points.
    pub last_cpu_card_rect: Option<Rect>,
    /// Rendered rows from the last `GPU time` card paint.
    pub last_gpu_rows: Vec<TimingRowSnapshot>,
    /// Rendered rows from the last `CPU time` card paint.
    pub last_cpu_rows: Vec<TimingRowSnapshot>,
    /// Reused scratch buffer for sparkline series values (zero per-row heap allocation).
    scratch: Vec<f32>,
    /// Reused scratch string for batched per-card `ms` column formatting.
    ms_scratch: String,
    /// Cached static label galleys per card (rebuilt only when row labels or expand state change).
    gpu_text_cache: CardTextCache,
    cpu_text_cache: CardTextCache,
}

#[derive(Default)]
struct CardTextCache {
    label_key: Vec<(Cow<'static, str>, bool, bool, bool)>,
    label_galley: Option<Arc<egui::Galley>>,
    hdr_key: Option<(u32, u32)>,
    title_galley: Option<Arc<egui::Galley>>,
    stage_hdr_galley: Option<Arc<egui::Galley>>,
    ms_hdr_galley: Option<Arc<egui::Galley>>,
    hist_hdr_galley: Option<Arc<egui::Galley>>,
}

impl std::fmt::Debug for CardTextCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CardTextCache")
            .field("rows", &self.label_key.len())
            .field("has_label_galley", &self.label_galley.is_some())
            .finish()
    }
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
            gpu_card_pos: None,
            cpu_card_pos: None,
            last_gpu_card_rect: None,
            last_cpu_card_rect: None,
            last_gpu_rows: Vec::new(),
            last_cpu_rows: Vec::new(),
            scratch: Vec::with_capacity(TIMING_HUD_CAPACITY),
            ms_scratch: String::with_capacity(256),
            gpu_text_cache: CardTextCache::default(),
            cpu_text_cache: CardTextCache::default(),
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

    /// Clears recorded rects and row snapshots when the HUD is hidden.
    pub fn clear_painted(&mut self) {
        self.last_gpu_card_rect = None;
        self.last_cpu_card_rect = None;
        self.last_gpu_rows.clear();
        self.last_cpu_rows.clear();
    }

    /// Resets any custom dragged card positions back to their default bottom corners.
    pub fn reset_card_positions(&mut self) {
        self.gpu_card_pos = None;
        self.cpu_card_pos = None;
    }

    /// Header drag/double-click bar rect for a painted card rect.
    pub fn card_header_rect(card_rect: Rect) -> Rect {
        Rect::from_min_size(
            card_rect.min,
            vec2(card_rect.width(), CARD_INNER_PAD + HEADER_H),
        )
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

    /// Draws the `GPU time` and `CPU time` floating cards over viewport rect `r` (defaulting to
    /// bottom-left and bottom-right corners, draggable with double-click header reset and clamped
    /// inside `r`), returning their painted rects for `Chrome::pill_rects` hit protection.
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        placement_bar_rect: Option<Rect>,
        gizmo_rect: Option<Rect>,
    ) -> [Rect; 2] {
        profiling::scope!("editor: timing hud ui");
        self.last_gpu_rows.clear();
        self.last_cpu_rows.clear();

        let card_w = (r.width() * 0.45)
            .clamp(210.0, 292.0)
            .min((r.width() - 12.0).max(120.0));
        let bottom_y = compute_card_bottom_y(r, card_w, placement_bar_rect);
        let free_max_h = (r.height() - CARD_PAD * 2.0).max(84.0);
        let max_h = (bottom_y - (r.min.y + 8.0)).max(84.0);
        let right_max_h = gizmo_rect.map_or(max_h, |g| (bottom_y - (g.max.y + 6.0)).max(84.0));

        let gpu_spec = self.build_gpu_rows();
        let cpu_spec = self.build_cpu_rows();

        let gpu_h = card_height(gpu_spec.len(), self.gpu_unavailable()).min(
            if self.gpu_card_pos.is_some() {
                free_max_h
            } else {
                max_h
            },
        );
        let cpu_h = card_height(cpu_spec.len(), self.history.is_empty()).min(
            if self.cpu_card_pos.is_some() {
                free_max_h
            } else {
                right_max_h
            },
        );

        let gpu_size = vec2(card_w, gpu_h);
        let cpu_size = vec2(card_w, cpu_h);
        let gpu_min = match self.gpu_card_pos {
            Some(pos) => {
                let clamped = clamp_card_pos(pos, gpu_size, r);
                self.gpu_card_pos = Some(clamped);
                clamped
            }
            None => pos2(r.min.x + CARD_PAD, (bottom_y - gpu_h).max(r.min.y + 4.0)),
        };
        let cpu_min = match self.cpu_card_pos {
            Some(pos) => {
                let clamped = clamp_card_pos(pos, cpu_size, r);
                self.cpu_card_pos = Some(clamped);
                clamped
            }
            None => pos2(
                (r.max.x - CARD_PAD - card_w).max(r.min.x + CARD_PAD),
                (bottom_y - cpu_h).max(r.min.y + 4.0),
            ),
        };

        let gpu_rect = Rect::from_min_size(gpu_min, gpu_size);
        let cpu_rect = Rect::from_min_size(cpu_min, cpu_size);

        let gpu_act = self.paint_card(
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
        let cpu_act = self.paint_card(
            ui,
            cpu_rect,
            "CPU time",
            &cpu_spec,
            self.history
                .is_empty()
                .then_some("Waiting for timing samples..."),
            false,
        );

        if gpu_act.reset_pos {
            self.gpu_card_pos = None;
            ui.ctx().request_repaint();
        } else if let Some(delta) = gpu_act.drag_delta {
            self.gpu_card_pos = Some(clamp_card_pos(gpu_rect.min + delta, gpu_size, r));
            ui.ctx().request_repaint();
        }
        if cpu_act.reset_pos {
            self.cpu_card_pos = None;
            ui.ctx().request_repaint();
        } else if let Some(delta) = cpu_act.drag_delta {
            self.cpu_card_pos = Some(clamp_card_pos(cpu_rect.min + delta, cpu_size, r));
            ui.ctx().request_repaint();
        }

        if let Some(RowAction::Gpu(g)) = gpu_act.row_action {
            let expanded = !self.expanded_gpu.contains(&g);
            self.set_gpu_group_expanded(g, expanded);
            ui.ctx().request_repaint();
        }
        if let Some(RowAction::Cpu(g)) = cpu_act.row_action {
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
            label: Cow::Borrowed("Frame"),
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
                label: Cow::Borrowed(grp.label()),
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
                            label: name.clone(),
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
                label: Cow::Borrowed("Bake GPU"),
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
            label: Cow::Borrowed("Frame"),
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
                label: Cow::Borrowed(grp.label()),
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
                                label: Cow::Borrowed(name),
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
                                label: Cow::Borrowed(name),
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
                                label: Cow::Borrowed(name),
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

    fn paint_card_chrome(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        card_rect: Rect,
        title: &str,
        is_gpu: bool,
    ) -> (Option<egui::Vec2>, bool) {
        let bg = Color32::from_rgba_unmultiplied(14, 17, 23, 212);
        let header_rect = Self::card_header_rect(card_rect);
        let body_rect = Rect::from_min_max(
            pos2(card_rect.min.x, header_rect.max.y.min(card_rect.max.y)),
            card_rect.max,
        );

        // Register background drag/click on body below header so expandable `>` rows registered
        // below win clicks while dragging anywhere on the header or card body moves the card.
        let card_resp = ui.interact(
            body_rect,
            ui.make_persistent_id(("timing_hud_card", title)),
            Sense::click_and_drag(),
        );
        let header_resp = ui
            .interact(
                header_rect,
                ui.make_persistent_id(("timing_hud_header", title)),
                Sense::click_and_drag(),
            )
            .on_hover_text("Drag to move; double-click to reset corner");
        let dragging = header_resp.dragged() || card_resp.dragged();
        if header_resp.hovered() || dragging {
            ui.ctx().set_cursor_icon(if dragging {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        let stroke = if dragging || header_resp.hovered() {
            Stroke::new(1.0, Color32::from_rgb(122, 168, 240))
        } else {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(84, 94, 114, 155))
        };
        painter.rect(card_rect, 6.0, bg, stroke, StrokeKind::Inside);
        if header_resp.hovered() || dragging {
            painter.rect_filled(
                header_rect.shrink(1.0),
                4.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            );
        }

        let reset_pos = header_resp.double_clicked() || header_resp.triple_clicked();
        let drag_delta = if reset_pos {
            None
        } else if header_resp.dragged() && header_resp.drag_delta() != egui::Vec2::ZERO {
            Some(header_resp.drag_delta())
        } else if card_resp.dragged() && card_resp.drag_delta() != egui::Vec2::ZERO {
            Some(card_resp.drag_delta())
        } else {
            None
        };

        // Cache static header galleys (title + Stage/ms/History) once per DPI/title.
        let ppp_bits = ui.ctx().pixels_per_point().to_bits();
        let col_font = FontId::monospace(9.5);
        let hdr_color = Color32::from_rgb(142, 150, 166);
        let cache = if is_gpu {
            &mut self.gpu_text_cache
        } else {
            &mut self.cpu_text_cache
        };
        if cache.hdr_key != Some((ppp_bits, title.len() as u32)) {
            cache.title_galley = Some(painter.layout_no_wrap(
                title.to_owned(),
                FontId::monospace(11.5),
                Color32::WHITE,
            ));
            cache.stage_hdr_galley =
                Some(painter.layout_no_wrap("Stage".to_owned(), col_font.clone(), hdr_color));
            cache.ms_hdr_galley =
                Some(painter.layout_no_wrap("ms".to_owned(), col_font.clone(), hdr_color));
            cache.hist_hdr_galley =
                Some(painter.layout_no_wrap("History".to_owned(), col_font, hdr_color));
            cache.hdr_key = Some((ppp_bits, title.len() as u32));
        }
        (drag_delta, reset_pos)
    }

    fn paint_card(
        &mut self,
        ui: &mut Ui,
        card_rect: Rect,
        title: &str,
        rows: &[CardRowSpec],
        empty_msg: Option<&str>,
        is_gpu: bool,
    ) -> CardInteraction {
        let painter = ui.painter_at(card_rect);
        let (drag_delta, reset_pos) =
            self.paint_card_chrome(ui, &painter, card_rect, title, is_gpu);

        let inner = card_rect.shrink(CARD_INNER_PAD);
        let col_font = FontId::monospace(9.5);
        let row_font = FontId::monospace(10.5);
        let hdr_color = Color32::from_rgb(142, 150, 166);

        // Title bar.
        let mut y = inner.min.y;
        let title_galley = if is_gpu {
            self.gpu_text_cache.title_galley.clone()
        } else {
            self.cpu_text_cache.title_galley.clone()
        };
        if let Some(g) = title_galley {
            painter.galley(
                pos2(inner.min.x, y + (HEADER_H - g.size().y) * 0.5),
                g,
                Color32::WHITE,
            );
        }
        self.ms_scratch.clear();
        let _ = write!(self.ms_scratch, "{:>3}f", self.history.len());
        painter.text(
            pos2(inner.max.x, y + HEADER_H * 0.5),
            Align2::RIGHT_CENTER,
            &self.ms_scratch,
            col_font,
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
            return CardInteraction {
                row_action: None,
                drag_delta,
                reset_pos,
            };
        }

        // Column headers: Stage | ms | History.
        let spark_x1 = inner.max.x;
        let spark_x0 = (spark_x1 - SPARK_W).max(inner.min.x + 80.0);
        let ms_x1 = spark_x0 - 6.0;
        let stage_x1 = (ms_x1 - MS_COL_W - 4.0).max(inner.min.x + 40.0);
        let cache = if is_gpu {
            &self.gpu_text_cache
        } else {
            &self.cpu_text_cache
        };
        if let Some(g) = cache.stage_hdr_galley.clone() {
            painter.galley(
                pos2(inner.min.x, y + (COL_HDR_H - g.size().y) * 0.5),
                g,
                hdr_color,
            );
        }
        if let Some(g) = cache.ms_hdr_galley.clone() {
            painter.galley(
                pos2(ms_x1 - g.size().x, y + (COL_HDR_H - g.size().y) * 0.5),
                g,
                hdr_color,
            );
        }
        if let Some(g) = cache.hist_hdr_galley.clone() {
            painter.galley(
                pos2(spark_x0 + 2.0, y + (COL_HDR_H - g.size().y) * 0.5),
                g,
                hdr_color,
            );
        }
        y += COL_HDR_H;
        painter.line_segment(
            [pos2(inner.min.x, y), pos2(inner.max.x, y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 100, 120, 100)),
        );
        let rows_y0 = y + 3.0;
        let visible_count = rows
            .iter()
            .enumerate()
            .take_while(|(i, _)| rows_y0 + (*i as f32 + 1.0) * ROW_H <= inner.max.y + 1.0)
            .count();
        let visible_rows = &rows[..visible_count];

        let cols = CardCols {
            inner,
            rows_y0,
            stage_x1,
            ms_x1,
            spark_x0,
            spark_x1,
        };
        let clicked_action =
            self.paint_card_rows(ui, &painter, title, visible_rows, &cols, &row_font, is_gpu);

        CardInteraction {
            row_action: clicked_action,
            drag_delta,
            reset_pos,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "paints batched card rows mesh, cached label galley and ms galley"
    )]
    fn paint_card_rows(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        title: &str,
        visible_rows: &[CardRowSpec],
        cols: &CardCols,
        row_font: &FontId,
        is_gpu: bool,
    ) -> Option<RowAction> {
        let visible_count = visible_rows.len();
        let mut clicked_action = None;
        let mut mesh = Mesh::default();
        mesh.vertices.reserve(visible_count * 140);
        mesh.indices.reserve(visible_count * 400);

        let mut ms_job = LayoutJob::default();
        for (i, row) in visible_rows.iter().enumerate() {
            let row_y = cols.rows_y0 + i as f32 * ROW_H;
            let row_rect = Rect::from_min_size(
                pos2(cols.inner.min.x, row_y),
                vec2(cols.inner.width(), ROW_H),
            );
            let cy = row_rect.center().y;
            let mut toggle_rect = None;

            if let Some(act) = row.action {
                let hit_rect = Rect::from_min_max(row_rect.min, pos2(cols.ms_x1, row_rect.max.y));
                let resp = ui
                    .interact(
                        hit_rect,
                        ui.make_persistent_id(("timing_hud_row", title, i, row.label.as_ref())),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    push_rect(
                        &mut mesh,
                        row_rect,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                    );
                }
                if resp.clicked() {
                    clicked_action = Some(act);
                }
                toggle_rect = Some(hit_rect);
            }

            let indent = if row.is_child { 12.0 } else { 0.0 };
            let swatch_cx = cols.inner.min.x + indent + 13.5;
            push_rect(
                &mut mesh,
                Rect::from_center_size(pos2(swatch_cx, cy), vec2(5.0, 5.0)),
                row.color,
            );

            let spark_rect = Rect::from_min_max(
                pos2(cols.spark_x0, row_rect.min.y + 1.5),
                pos2(cols.spark_x1, row_rect.max.y - 1.5),
            );
            self.fill_series(row.source);
            push_sparkline(
                &mut mesh,
                spark_rect,
                &self.scratch,
                row.color,
                row.show_budget_line,
            );

            self.ms_scratch.clear();
            let _ = write!(self.ms_scratch, "{:>6.2}", row.ms);
            if i + 1 < visible_count {
                self.ms_scratch.push('\n');
            }
            ms_job.append(
                &self.ms_scratch,
                0.0,
                TextFormat {
                    font_id: row_font.clone(),
                    color: row_text_color(row),
                    line_height: Some(ROW_H),
                    ..Default::default()
                },
            );

            let snap = TimingRowSnapshot {
                label: row.label.as_ref().to_owned(),
                ms: row.ms,
                is_child: row.is_child,
                expanded: row.expanded,
                row_rect,
                toggle_rect,
            };
            if is_gpu {
                self.last_gpu_rows.push(snap);
            } else {
                self.last_cpu_rows.push(snap);
            }
        }

        if !mesh.is_empty() {
            painter.add(Shape::mesh(mesh));
        }

        if let Some(galley) = self.cached_label_galley(painter, visible_rows, row_font, is_gpu) {
            let stage_clip = Rect::from_min_max(
                pos2(cols.inner.min.x, cols.rows_y0),
                pos2(
                    cols.stage_x1.max(cols.inner.min.x),
                    cols.rows_y0 + visible_count as f32 * ROW_H,
                ),
            );
            painter.with_clip_rect(stage_clip).galley(
                pos2(cols.inner.min.x, cols.rows_y0),
                galley,
                Color32::WHITE,
            );
        }

        if !ms_job.is_empty() {
            let ms_galley = painter.layout_job(ms_job);
            painter.galley(
                pos2(cols.ms_x1 - ms_galley.size().x, cols.rows_y0),
                ms_galley,
                Color32::WHITE,
            );
        }
        clicked_action
    }

    fn cached_label_galley(
        &mut self,
        painter: &egui::Painter,
        visible_rows: &[CardRowSpec],
        row_font: &FontId,
        is_gpu: bool,
    ) -> Option<Arc<egui::Galley>> {
        let visible_count = visible_rows.len();
        let cache = if is_gpu {
            &mut self.gpu_text_cache
        } else {
            &mut self.cpu_text_cache
        };
        let matches_cache = cache.label_galley.is_some()
            && cache.label_key.len() == visible_count
            && cache
                .label_key
                .iter()
                .zip(visible_rows)
                .all(|((l, c, a, e), r)| {
                    l.as_ref() == r.label.as_ref()
                        && *c == r.is_child
                        && *a == r.action.is_some()
                        && *e == r.expanded
                });
        if !matches_cache {
            cache.label_key.clear();
            let mut label_job = LayoutJob::default();
            let mut line_buf = String::with_capacity(48);
            for (i, row) in visible_rows.iter().enumerate() {
                cache.label_key.push((
                    row.label.clone(),
                    row.is_child,
                    row.action.is_some(),
                    row.expanded,
                ));
                line_buf.clear();
                if row.is_child {
                    line_buf.push_str("     ");
                } else if row.action.is_some() {
                    line_buf.push(if row.expanded { 'v' } else { '>' });
                    line_buf.push_str("  ");
                } else {
                    line_buf.push_str("   ");
                }
                line_buf.push_str(row.label.as_ref());
                if i + 1 < visible_count {
                    line_buf.push('\n');
                }
                label_job.append(
                    &line_buf,
                    0.0,
                    TextFormat {
                        font_id: row_font.clone(),
                        color: row_text_color(row),
                        line_height: Some(ROW_H),
                        ..Default::default()
                    },
                );
            }
            cache.label_galley = Some(painter.layout_job(label_job));
        }
        cache.label_galley.clone()
    }
}

struct CardCols {
    inner: Rect,
    rows_y0: f32,
    stage_x1: f32,
    ms_x1: f32,
    spark_x0: f32,
    spark_x1: f32,
}

fn row_text_color(row: &CardRowSpec) -> Color32 {
    if row.label.as_ref() == "Waiting" {
        Color32::from_rgb(148, 156, 170)
    } else if row.is_child {
        Color32::from_rgb(198, 204, 218)
    } else {
        Color32::from_rgb(232, 236, 244)
    }
}

const FRAME_COLOR: Color32 = Color32::from_rgb(178, 186, 202);
const BAKE_GPU_COLOR: Color32 = Color32::from_rgb(245, 206, 86);

struct CardInteraction {
    row_action: Option<RowAction>,
    drag_delta: Option<egui::Vec2>,
    reset_pos: bool,
}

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
    label: Cow<'static, str>,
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
