//! In-editor `Profiler` dock tab (Plan 0171, ADR-0126): 240-frame stacked CPU/GPU bar chart,
//! click-to-freeze, `Arm > 16.7 ms` spike auto-freeze, `Left`/`Right` frame stepping, pan/zoom
//! horizontal mini-timeline (`Main`, `svet bake`, `gpu`, `gpu bake`), GPU pass breakdown bars
//! (including `gpu:egui`), collapsible/sortable scope hierarchy table, and one-click
//! `trace.json` + `tree.txt` export.

pub mod graph;
pub mod table;
pub mod timeline;

pub use graph::{BUDGET_30_MS, BUDGET_60_MS, DEFAULT_ARM_THRESHOLD_MS, GRAPH_SLOTS, GraphMode};
pub use table::{ScopeKey, ScopeRowSummary, ScopeTableState, SortColumn, TableMode};
pub use timeline::{TimelineSpanRect, TimelineState};

use std::path::PathBuf;
use svet_runtime::profiler::{ProfilerControl, ProfilerFrame, ProfilerSnapshot};

/// Hint displayed when the host was compiled without `--features profiler`.
pub const CPU_SCOPES_HINT: &str =
    "CPU scope trees unavailable: build with --features profiler for scopes and allocs/frame";

/// Persistent UI state for the `Profiler` dock tab.
#[derive(Debug, Default)]
pub struct ProfilerUi {
    /// Latest live or frozen snapshot pulled from [`crate::app::InspectApp::profiler_snapshot`].
    pub snapshot: Option<ProfilerSnapshot>,
    /// Whether collection is currently frozen on a captured ring.
    pub frozen: bool,
    /// Whether spike auto-freeze (`Arm > 16.7 ms`) is currently armed.
    pub armed: bool,
    /// Threshold in milliseconds for armed auto-freeze (defaults to `16.7 ms`).
    pub arm_threshold_ms: f32,
    /// Selected bar position inside `snapshot.frames` (`None` tracks the newest frame live).
    pub selected_pos: Option<usize>,
    /// Stacked bar chart mode (`CPU / GPU` vs `GPU Passes`).
    pub graph_mode: GraphMode,
    /// Queued control commands drained by [`crate::app::Editor`] after each UI pass.
    pub pending_controls: Vec<ProfilerControl>,
    /// Most recent graph rect painted (in logical points), for hit-testing and tests.
    pub last_graph_rect: Option<egui::Rect>,
    /// Most recent `Export trace.json` toolbar button rect (in logical points), for tests.
    pub last_export_button_rect: Option<egui::Rect>,
    /// Most recent GPU pass bar labels and durations rendered in exact order.
    pub last_rendered_passes: Vec<(String, f32)>,
    /// Whether the `--features profiler` hint banner was rendered on the last frame.
    pub last_cpu_scopes_hint_shown: bool,
    /// Last export status message (populated when `ExportDump` completes).
    pub last_export_status: Option<String>,
    /// Pan/zoom state and hit rects for the selected-frame mini-timeline.
    pub timeline: TimelineState,
    /// Sort/collapse state and visible rows for the hierarchical scope table.
    pub table: ScopeTableState,
    /// Currently selected scope shared between mini-timeline and scope table.
    pub selected_scope: Option<ScopeKey>,
    /// Requests the scope table to expand ancestors and scroll to [`Self::selected_scope`].
    pub scroll_table_to_selected: bool,
    /// Frame divider for unarmed live polling (refreshes at ~15 Hz to keep CPU p50 `< 0.3 ms`).
    live_poll_tick: u8,
}

impl ProfilerUi {
    /// Whether `Editor::poll_profiler` should pull a fresh live snapshot on this frame:
    /// immediate when no snapshot exists yet or spike auto-freeze is armed, and every 4th frame
    /// (~15 Hz) while streaming live un-frozen data.
    pub fn should_poll_live(&mut self) -> bool {
        if self.snapshot.is_none() || self.armed {
            self.live_poll_tick = 0;
            return true;
        }
        if self.frozen {
            return false;
        }
        let tick = self.live_poll_tick;
        self.live_poll_tick = tick.wrapping_add(1) % 4;
        tick == 0
    }
    /// Active spike auto-freeze threshold in milliseconds (defaults to [`DEFAULT_ARM_THRESHOLD_MS`]).
    pub fn threshold_ms(&self) -> f32 {
        if self.arm_threshold_ms > 0.0 {
            self.arm_threshold_ms
        } else {
            DEFAULT_ARM_THRESHOLD_MS
        }
    }

    /// Arms automatic freeze on the next frame exceeding `threshold_ms` and queues
    /// [`ProfilerControl::ArmOverMs`].
    pub fn arm_over_ms(&mut self, threshold_ms: f32) {
        self.armed = true;
        self.frozen = false;
        self.arm_threshold_ms = threshold_ms;
        self.pending_controls
            .push(ProfilerControl::ArmOverMs(threshold_ms));
    }

    /// Disarms spike auto-freeze and queues [`ProfilerControl::Disarm`].
    pub fn disarm(&mut self) {
        self.armed = false;
        self.pending_controls.push(ProfilerControl::Disarm);
    }

    /// Freezes collection on `pos` (or the newest frame when `None`) and queues
    /// [`ProfilerControl::Freeze`].
    pub fn freeze_at(&mut self, pos: Option<usize>) {
        self.frozen = true;
        self.armed = false;
        if let Some(snap) = &self.snapshot
            && !snap.frames.is_empty()
        {
            self.selected_pos = Some(
                pos.unwrap_or(snap.frames.len() - 1)
                    .min(snap.frames.len() - 1),
            );
        } else {
            self.selected_pos = pos;
        }
        self.pending_controls.push(ProfilerControl::Freeze);
    }

    /// Resumes live collection and queues [`ProfilerControl::Resume`].
    pub fn resume(&mut self) {
        self.frozen = false;
        self.armed = false;
        self.selected_pos = None;
        self.pending_controls.push(ProfilerControl::Resume);
    }

    /// Formats and stores the export status banner after a [`ProfilerControl::ExportDump`] reply.
    pub fn set_export_status(&mut self, res: &Result<Option<PathBuf>, String>) {
        self.last_export_status = match res {
            Ok(Some(path)) => Some(format!("exported {} (+ tree.txt)", path.display())),
            Ok(None) => None,
            Err(why) => Some(why.clone()),
        };
    }

    /// Synchronizes local UI state after [`crate::app::Editor`] dispatches `cmd` to the host.
    pub fn apply_control_result(
        &mut self,
        cmd: ProfilerControl,
        res: &Result<Option<PathBuf>, String>,
        frozen_snap: Option<ProfilerSnapshot>,
    ) {
        match cmd {
            ProfilerControl::Freeze => {
                self.frozen = true;
                self.armed = false;
                if let Some(snap) = frozen_snap {
                    self.ingest_snapshot(snap);
                    self.pending_controls.clear();
                }
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.armed = true;
                self.frozen = false;
                self.arm_threshold_ms = ms;
            }
            ProfilerControl::Disarm => self.armed = false,
            ProfilerControl::Resume => {
                self.frozen = false;
                self.armed = false;
                self.selected_pos = None;
            }
            ProfilerControl::ExportDump => self.set_export_status(res),
        }
    }

    /// Steps the selected frozen frame by `delta` (`-1` older / `Left`, `+1` newer / `Right`),
    /// clamped to `0..frames.len()`.
    pub fn step_selected(&mut self, delta: isize) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        if snap.frames.is_empty() {
            return;
        }
        let cur = self.selected_pos.unwrap_or(snap.frames.len() - 1) as isize;
        let next = (cur + delta).clamp(0, snap.frames.len() as isize - 1) as usize;
        self.selected_pos = Some(next);
    }

    /// Ingests a freshly pulled [`ProfilerSnapshot`]; if armed and a frame exceeds the armed
    /// threshold, automatically freezes on the newest offending frame and queues
    /// [`ProfilerControl::Freeze`].
    pub fn ingest_snapshot(&mut self, snap: ProfilerSnapshot) {
        let prev_selected_index = self
            .selected_pos
            .and_then(|sel| self.snapshot.as_ref()?.frames.get(sel).map(|f| f.index));
        let threshold = self.threshold_ms();
        let spike_pos = self
            .armed
            .then(|| snap.frames.iter().rposition(|f| f.wall_ms > threshold))
            .flatten();

        if let Some(pos) = spike_pos {
            self.armed = false;
            self.frozen = true;
            self.selected_pos = Some(pos);
            if !snap.frozen {
                self.pending_controls.push(ProfilerControl::Freeze);
            }
        } else if snap.frozen && !self.frozen {
            self.frozen = true;
            self.armed = false;
            if !snap.frames.is_empty() {
                let over = snap.frames.iter().rposition(|f| f.wall_ms > threshold);
                self.selected_pos = Some(over.unwrap_or(snap.frames.len() - 1));
            }
        } else if let Some(sel) = self.selected_pos {
            if snap.frames.is_empty() {
                self.selected_pos = None;
            } else if let Some(idx) = prev_selected_index
                && let Some(found) = snap.frames.iter().position(|f| f.index == idx)
            {
                self.selected_pos = Some(found);
            } else {
                self.selected_pos = Some(sel.min(snap.frames.len() - 1));
            }
        }

        self.snapshot = Some(snap);
    }

    /// Currently selected frame (when frozen) or newest frame (when live).
    pub fn active_frame(&self) -> Option<&ProfilerFrame> {
        let snap = self.snapshot.as_ref()?;
        if snap.frames.is_empty() {
            return None;
        }
        let pos = self
            .selected_pos
            .map_or(snap.frames.len() - 1, |p| p.min(snap.frames.len() - 1));
        snap.frames.get(pos)
    }

    /// Screen-space center of bar `frame_pos` from the last drawn 240-frame chart.
    pub fn bar_center(&self, frame_pos: usize) -> Option<egui::Pos2> {
        let rect = self.last_graph_rect?;
        let count = self.snapshot.as_ref()?.frames.len();
        graph::bar_center_in(rect, count, frame_pos)
    }

    /// Draws the complete `Profiler` dock tab (toolbar, 240-frame chart, non-`profiler` hint, and
    /// selected-frame split drill-down with pan/zoom timeline, GPU pass bars, and scope table).
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        profiling::scope!("editor: profiler ui");

        if self.frozen && !ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.step_selected(-1);
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.step_selected(1);
            }
        }

        self.draw_toolbar(ui);
        ui.separator();

        let (frames_empty, cpu_scopes_built, frame_count) = match &self.snapshot {
            Some(s) => (s.frames.is_empty(), s.cpu_scopes_built, s.frames.len()),
            None => (true, cfg!(feature = "profiler"), 0),
        };
        let selected_pos = if self.frozen {
            self.selected_pos.or_else(|| frame_count.checked_sub(1))
        } else {
            frame_count.checked_sub(1)
        };

        let avail_h = ui.available_height();
        let graph_h = (avail_h * 0.30).clamp(54.0, 100.0);
        let armed_line = self.armed.then(|| self.threshold_ms());
        let out = {
            let frames = self
                .snapshot
                .as_ref()
                .map_or(&[][..], |s| s.frames.as_slice());
            graph::draw_frame_graph(
                ui,
                frames,
                selected_pos,
                self.graph_mode,
                armed_line,
                graph_h,
            )
        };
        self.last_graph_rect = out.rect;
        if let Some(clicked) = out.clicked_pos {
            self.freeze_at(Some(clicked));
        }

        if !cpu_scopes_built {
            self.last_cpu_scopes_hint_shown = true;
            ui.colored_label(egui::Color32::from_rgb(235, 198, 96), CPU_SCOPES_HINT);
        } else {
            self.last_cpu_scopes_hint_shown = false;
        }

        ui.add_space(3.0);
        if frames_empty {
            self.last_rendered_passes.clear();
            self.timeline.last_spans.clear();
            self.table.last_visible_rows.clear();
            ui.weak("Waiting for frames...");
            return;
        }

        let total_w = ui.available_width().max(360.0);
        let total_h = ui.available_height().max(48.0);
        let left_w = ((total_w - 12.0) * 0.48).max(180.0);
        let right_w = (total_w - left_w - 12.0).max(180.0);
        let timeline_h = (total_h * 0.62).clamp(44.0, (total_h - 32.0).max(44.0));

        let snap_ref = self.snapshot.as_ref();
        let active = snap_ref.and_then(|s| {
            if s.frames.is_empty() {
                None
            } else {
                let pos = self
                    .selected_pos
                    .map_or(s.frames.len() - 1, |p| p.min(s.frames.len() - 1));
                s.frames.get(pos)
            }
        });
        let threads: &[String] = snap_ref.map_or(&[], |s| s.threads.as_slice());

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, total_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_max_height(total_h);
                    let tl_out = timeline::draw_timeline(
                        ui,
                        active,
                        threads,
                        &mut self.timeline,
                        self.selected_scope.as_ref(),
                        timeline_h,
                    );
                    if let Some(key) = tl_out.clicked_key {
                        self.selected_scope = Some(key);
                        self.scroll_table_to_selected = true;
                    }
                    ui.add_space(2.0);
                    graph::draw_gpu_pass_bars(ui, active, &mut self.last_rendered_passes);
                },
            );

            ui.separator();

            ui.allocate_ui_with_layout(
                egui::vec2(right_w, total_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_max_height(total_h);
                    let tbl_out = table::draw_scope_table(
                        ui,
                        active,
                        threads,
                        &mut self.table,
                        self.selected_scope.as_ref(),
                        &mut self.scroll_table_to_selected,
                    );
                    if let Some(key) = tbl_out.clicked_key {
                        self.selected_scope = Some(key);
                    }
                },
            );
        });
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        self.last_export_button_rect = None;
        ui.horizontal(|ui| {
            if self.frozen {
                if ui.button("Resume").clicked() {
                    self.resume();
                }
            } else if ui.button("Freeze").clicked() {
                self.freeze_at(None);
            }

            let arm_label = format!("Arm > {:.1} ms", self.threshold_ms());
            if ui.selectable_label(self.armed, arm_label).clicked() {
                if self.armed {
                    self.disarm();
                } else {
                    self.arm_over_ms(self.threshold_ms());
                }
            }

            ui.separator();
            for mode in [GraphMode::CpuVsGpu, GraphMode::PerPass] {
                ui.selectable_value(&mut self.graph_mode, mode, mode.label());
            }

            if self.frozen {
                ui.separator();
                if ui
                    .small_button("<")
                    .on_hover_text("Older frame (Left)")
                    .clicked()
                {
                    self.step_selected(-1);
                }
                if ui
                    .small_button(">")
                    .on_hover_text("Newer frame (Right)")
                    .clicked()
                {
                    self.step_selected(1);
                }
            }

            ui.separator();
            let export_resp = ui
                .button("Export trace.json")
                .on_hover_text("Write Chrome Trace JSON (trace.json) + tree.txt");
            self.last_export_button_rect = Some(export_resp.rect);
            if export_resp.clicked() {
                self.pending_controls.push(ProfilerControl::ExportDump);
            }

            if let Some(status) = &self.last_export_status {
                let color = if status.starts_with("exported") {
                    egui::Color32::from_rgb(112, 214, 140)
                } else {
                    egui::Color32::from_rgb(240, 140, 112)
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(status)
                            .color(color)
                            .monospace()
                            .size(11.0),
                    )
                    .truncate(),
                )
                .on_hover_text(status);
            }

            ui.separator();
            self.draw_frame_summary(ui);
        });
    }

    fn draw_frame_summary(&self, ui: &mut egui::Ui) {
        let Some(frame) = self.active_frame() else {
            ui.weak("idle");
            return;
        };
        let total = self.snapshot.as_ref().map_or(0, |s| s.frames.len());
        let pos = self
            .selected_pos
            .map_or(total.saturating_sub(1), |p| p.min(total.saturating_sub(1)));
        let state = if self.frozen {
            format!("FROZEN #{} ({}/{total})", frame.index, pos + 1)
        } else if self.armed {
            format!("ARMED #{}", frame.index)
        } else {
            format!("LIVE #{}", frame.index)
        };
        let bake = frame
            .bake_ms
            .map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        let allocs = frame.allocs.map(|a| format!(" | {a}")).unwrap_or_default();
        ui.monospace(format!(
            "{state} | wall {:.2} ms | CPU {:.2} ms | Bake {bake} ms | GPU {:.2} ms{allocs}",
            frame.wall_ms,
            frame.main_ms,
            frame.gpu_total_ms()
        ));
    }
}
