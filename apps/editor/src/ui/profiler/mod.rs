//! In-editor `Profiler` dock tab (Plan 0171, ADR-0126): 240-frame stacked CPU/GPU bar chart,
//! click-to-freeze, `Arm > 16.7 ms` spike auto-freeze, `Left`/`Right` frame stepping, and
//! per-pass horizontal GPU budget bars (including `gpu:egui`). Split into `mod.rs` + `graph.rs`
//! (with `timeline.rs` and `table.rs` added in Phase 3) to keep every file well under the size
//! cap.

pub mod graph;

pub use graph::{BUDGET_30_MS, BUDGET_60_MS, DEFAULT_ARM_THRESHOLD_MS, GRAPH_SLOTS, GraphMode};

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
    /// Most recent GPU pass bar labels and durations rendered in exact order.
    pub last_rendered_passes: Vec<(String, f32)>,
    /// Whether the `--features profiler` hint banner was rendered on the last frame.
    pub last_cpu_scopes_hint_shown: bool,
    /// Last export status message (populated when `ExportDump` completes).
    pub last_export_status: Option<String>,
}

impl ProfilerUi {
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

    /// Synchronizes local UI state after [`crate::app::Editor`] dispatches `cmd` to the host.
    pub fn apply_control_result(
        &mut self,
        cmd: ProfilerControl,
        res: &Result<Option<std::path::PathBuf>, String>,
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
            ProfilerControl::ExportDump => match res {
                Ok(Some(path)) => {
                    self.last_export_status = Some(format!("exported {}", path.display()));
                }
                Ok(None) => {}
                Err(why) => self.last_export_status = Some(why.clone()),
            },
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

    /// Draws the complete `Profiler` dock tab (toolbar, 240-frame chart, GPU pass bars, and
    /// non-`profiler` CPU-scopes hint).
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
        let graph_h = (avail_h * 0.44).clamp(72.0, 140.0);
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

        ui.add_space(4.0);
        if frames_empty {
            self.last_rendered_passes.clear();
            ui.weak("Waiting for frames...");
        } else {
            let active = self.active_frame().cloned();
            graph::draw_gpu_pass_bars(ui, active.as_ref(), &mut self.last_rendered_passes);
        }
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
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
