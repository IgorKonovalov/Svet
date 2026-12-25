//! In-editor `Profiler` dock tab (Plan 0171, ADR-0126): 240-frame stacked CPU/GPU bar chart,
//! click-to-freeze, `Arm > 16.7 ms` spike auto-freeze, `Left`/`Right` frame stepping, pan/zoom
//! horizontal mini-timeline (`Main`, `svet bake`, `gpu`, `gpu bake`), GPU pass breakdown bars
//! (including `gpu:egui`), collapsible/sortable scope hierarchy table, and one-click
//! `trace.json` + `tree.txt` export.

pub mod graph;
pub mod replay;
pub mod table;
pub mod timeline;

pub use graph::{
    AbnormalSummary, BUDGET_30_MS, BUDGET_60_MS, DEFAULT_ARM_THRESHOLD_MS, FrameAnomaly,
    GRAPH_SLOTS, GraphMode, GraphViewState, IDLE_SLEEP_MIN_WALL_MS, MIN_GRAPH_SLOTS,
    detect_abnormal_frames, effective_frame_ms, is_idle_sleep_frame,
};
pub use replay::{
    OUTSIDE_FILMSTRIP_NOTE, PREVIEW_CARD_WIDTH, ReplayPreviewState, RetentionChipState,
};
pub use table::{ScopeKey, ScopeRowSummary, ScopeTableState, SortColumn, TableMode};
pub use timeline::{TIMELINE_SHORTCUT_HINT, TimelineSpanRect, TimelineState};

use std::path::PathBuf;
use svet_runtime::profiler::{
    FramePose, FrameThumbnail, ProfilerControl, ProfilerFrame, ProfilerSnapshot, ThumbnailRing,
};

/// Maximum frames retained sequentially in one recorded session (~60 s @ 60 fps).
pub const SESSION_FRAME_CAP: usize = 3_600;
/// Maximum recent frames retaining full puffin CPU/GPU scope trees in RAM; older frames in the
/// recorded session keep wall/CPU/bake clocks, GPU pass bars and allocation counts.
pub const SESSION_SCOPES_CAP: usize = 480;

/// Hint displayed when the host was compiled without `--features profiler`.
pub const CPU_SCOPES_HINT: &str =
    "CPU scope trees unavailable: build with --features profiler for scopes and allocs/frame";

/// Default left-pane fraction for the Timeline / Scope Table draggable splitter.
pub const DEFAULT_SPLIT_FRACTION: f32 = 0.48;
/// Minimum width in logical points for either side of the draggable splitter.
pub const MIN_PANE_WIDTH: f32 = 180.0;
/// Logical width of the vertical draggable splitter hit handle.
pub const SPLITTER_WIDTH: f32 = 8.0;

/// Persistent UI state for the `Profiler` dock tab.
#[derive(Debug)]
pub struct ProfilerUi {
    /// Latest live or frozen snapshot pulled from [`crate::app::InspectApp::profiler_snapshot`].
    pub snapshot: Option<ProfilerSnapshot>,
    /// Automatic abnormal-frame flags and spike indices for [`Self::snapshot`].
    pub abnormal: AbnormalSummary,
    /// Whether live frame capture is actively running (idle/`false` by default until `Record`).
    pub recording: bool,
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
    /// Horizontal pan/zoom/scrubber window over the accumulated session bar chart.
    pub graph_view: GraphViewState,
    /// Cumulative active elapsed time in seconds since `Record` / `Arm` started this session.
    pub session_elapsed_s: f32,
    /// Persisted left-pane split ratio (`0.0..1.0`) for the Timeline / Scope Table splitter.
    pub split_fraction: f32,
    /// Queued control commands drained by [`crate::app::Editor`] after each UI pass.
    pub pending_controls: Vec<ProfilerControl>,
    /// Most recent graph rect painted (in logical points), for hit-testing and tests.
    pub last_graph_rect: Option<egui::Rect>,
    /// Most recent `Record` / `Stop` toolbar button rect (in logical points), for tests.
    pub last_record_button_rect: Option<egui::Rect>,
    /// Most recent `Prev Spike` toolbar button rect (in logical points), for tests.
    pub last_prev_spike_rect: Option<egui::Rect>,
    /// Most recent `Next Spike` toolbar button rect (in logical points), for tests.
    pub last_next_spike_rect: Option<egui::Rect>,
    /// Most recent `<<` (jump to Record start) toolbar button rect (in logical points), for tests.
    pub last_jump_start_rect: Option<egui::Rect>,
    /// Most recent `>>` (jump to Record end) toolbar button rect (in logical points), for tests.
    pub last_jump_end_rect: Option<egui::Rect>,
    /// Most recent draggable splitter handle rect (in logical points), for tests.
    pub last_splitter_rect: Option<egui::Rect>,
    /// Most recent `Export trace.json` toolbar button rect (in logical points), for tests.
    pub last_export_button_rect: Option<egui::Rect>,
    /// Most recent GPU pass bar labels and durations rendered in exact order.
    pub last_rendered_passes: Vec<(String, f32)>,
    /// Whether the `--features profiler` hint banner was rendered on the last frame.
    pub last_cpu_scopes_hint_shown: bool,
    /// Last export status message (populated when `ExportDump` completes).
    pub last_export_status: Option<String>,
    /// Most recent scope name / location copied via the scope table Copy action.
    pub last_copied_text: Option<String>,
    /// Brief toolbar confirmation shown after copying a scope name or location.
    pub last_copy_status: Option<String>,
    /// `egui` time until [`Self::last_copy_status`] stays visible in the toolbar.
    copy_status_until: f64,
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
    /// Discards any stale pre-record frames with `index <= capture_after_index` when starting a
    /// new session after an earlier capture.
    capture_after_index: Option<u64>,
    /// Disk retention scanner and toolbar `[Purge old]` chip state (`live/profiles/`).
    pub retention: RetentionChipState,
    /// Bounded `480`-frame `320x180` thumbnail ring accumulated from host snapshots (Plan 0193).
    pub thumbnails: ThumbnailRing,
    /// Single reusable thumbnail preview texture + `FramePose` card state (Plan 0193 Phase 3).
    pub replay: ReplayPreviewState,
    /// Frame bar currently hovered in the top chart (`None` falls back to selected/newest).
    pub hovered_pos: Option<usize>,
    /// Queued `Jump viewport to frame` pose drained by [`crate::app::Editor`] after UI pass.
    pub pending_jump_pose: Option<FramePose>,
}

impl Default for ProfilerUi {
    fn default() -> Self {
        Self {
            snapshot: None,
            abnormal: AbnormalSummary::default(),
            recording: false,
            frozen: false,
            armed: false,
            arm_threshold_ms: 0.0,
            selected_pos: None,
            graph_mode: GraphMode::default(),
            graph_view: GraphViewState::default(),
            session_elapsed_s: 0.0,
            split_fraction: DEFAULT_SPLIT_FRACTION,
            pending_controls: Vec::new(),
            last_graph_rect: None,
            last_record_button_rect: None,
            last_prev_spike_rect: None,
            last_next_spike_rect: None,
            last_jump_start_rect: None,
            last_jump_end_rect: None,
            last_splitter_rect: None,
            last_export_button_rect: None,
            last_rendered_passes: Vec::new(),
            last_cpu_scopes_hint_shown: false,
            last_export_status: None,
            last_copied_text: None,
            last_copy_status: None,
            copy_status_until: 0.0,
            timeline: TimelineState::default(),
            table: ScopeTableState::default(),
            selected_scope: None,
            scroll_table_to_selected: false,
            live_poll_tick: 0,
            capture_after_index: None,
            retention: RetentionChipState::default(),
            thumbnails: ThumbnailRing::new(),
            replay: ReplayPreviewState::default(),
            hovered_pos: None,
            pending_jump_pose: None,
        }
    }
}

impl ProfilerUi {
    /// Whether live recording or spike auto-freeze is active (bypasses 1 Hz idle throttle).
    pub const fn is_capturing(&self) -> bool {
        self.recording || self.armed
    }

    /// Whether `Editor::poll_profiler` should pull a fresh live snapshot on this frame:
    /// `false` while idle or stopped/frozen (`0` poll calls); immediate on first capture frame
    /// or while spike auto-freeze is armed; every 4th frame (~15 Hz) while streaming live.
    pub fn should_poll_live(&mut self) -> bool {
        if !self.recording && !self.armed {
            return false;
        }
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

    /// Resets session history cleanly before starting a fresh `Record` or `Arm > 16.7 ms` capture.
    fn reset_session_for_capture(&mut self) {
        if let Some(last_idx) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.frames.last().map(|f| f.index))
        {
            self.capture_after_index = Some(last_idx);
        }
        self.snapshot = None;
        self.thumbnails.clear();
        self.replay.reset();
        self.hovered_pos = None;
        self.pending_jump_pose = None;
        self.abnormal = AbnormalSummary::default();
        self.selected_pos = None;
        self.session_elapsed_s = 0.0;
        self.graph_view.reset();
        self.live_poll_tick = 0;
    }

    /// Starts a clean live capture session (discarding pre-record frames) and queues
    /// [`ProfilerControl::Resume`].
    pub fn start_recording(&mut self) {
        self.reset_session_for_capture();
        self.recording = true;
        self.frozen = false;
        self.armed = false;
        self.pending_controls.push(ProfilerControl::Resume);
    }

    /// Stops live capture and freezes the recorded session for inspection.
    pub fn stop_recording(&mut self) {
        self.freeze_at(None);
    }

    /// Active spike auto-freeze threshold in milliseconds (defaults to [`DEFAULT_ARM_THRESHOLD_MS`]).
    pub fn threshold_ms(&self) -> f32 {
        if self.arm_threshold_ms > 0.0 {
            self.arm_threshold_ms
        } else {
            DEFAULT_ARM_THRESHOLD_MS
        }
    }

    /// Starts a clean capture session armed to auto-freeze on the next real frame exceeding
    /// `threshold_ms`, and queues [`ProfilerControl::ArmOverMs`].
    pub fn arm_over_ms(&mut self, threshold_ms: f32) {
        self.reset_session_for_capture();
        self.recording = true;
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

    /// Freezes/stops collection on `pos` (or the newest frame when `None`) and queues
    /// [`ProfilerControl::Freeze`] if not already frozen.
    pub fn freeze_at(&mut self, pos: Option<usize>) {
        let was_frozen = self.frozen && !self.recording && !self.armed;
        self.recording = false;
        self.frozen = true;
        self.armed = false;
        if let Some(snap) = &self.snapshot
            && !snap.frames.is_empty()
        {
            let target = pos
                .unwrap_or(snap.frames.len() - 1)
                .min(snap.frames.len() - 1);
            self.selected_pos = Some(target);
            self.graph_view.ensure_visible(target, snap.frames.len());
        } else {
            self.selected_pos = pos;
        }
        if !was_frozen {
            self.pending_controls.push(ProfilerControl::Freeze);
        }
    }

    /// Jumps selection all the way back to frame 0 (when `Record` was pressed), freezing capture
    /// if currently recording and scrolling the bar chart to the start.
    pub fn jump_start(&mut self) {
        if self.snapshot.as_ref().is_some_and(|s| !s.frames.is_empty()) {
            self.freeze_at(Some(0));
            self.graph_view.view_start = 0;
            self.graph_view.follow_tail = false;
        }
    }

    /// Jumps selection to the newest recorded frame (`len - 1`) and scrolls the bar chart to the
    /// end of the session.
    pub fn jump_end(&mut self) {
        if let Some(len) = self
            .snapshot
            .as_ref()
            .map(|s| s.frames.len())
            .filter(|&n| n > 0)
        {
            self.freeze_at(Some(len - 1));
            self.graph_view.follow_tail = true;
            self.graph_view.clamp(len);
        }
    }

    /// Resumes live collection (equivalent to [`Self::start_recording`]).
    pub fn resume(&mut self) {
        self.start_recording();
    }

    /// Jumps selection to the previous flagged abnormal frame (wrapping to the newest spike),
    /// freezing capture if currently recording.
    pub fn jump_prev_spike(&mut self) -> Option<usize> {
        let spikes = &self.abnormal.spike_indices;
        if spikes.is_empty() {
            return None;
        }
        let len = self.snapshot.as_ref().map_or(0, |s| s.frames.len());
        let cur = self.selected_pos.unwrap_or_else(|| len.saturating_sub(1));
        let target = spikes
            .iter()
            .rev()
            .copied()
            .find(|&idx| idx < cur)
            .unwrap_or_else(|| *spikes.last().unwrap());
        self.freeze_at(Some(target));
        Some(target)
    }

    /// Jumps selection to the next flagged abnormal frame (wrapping to the oldest spike),
    /// freezing capture if currently recording.
    pub fn jump_next_spike(&mut self) -> Option<usize> {
        let spikes = &self.abnormal.spike_indices;
        if spikes.is_empty() {
            return None;
        }
        let len = self.snapshot.as_ref().map_or(0, |s| s.frames.len());
        let cur = self.selected_pos.unwrap_or_else(|| len.saturating_sub(1));
        let target = spikes
            .iter()
            .copied()
            .find(|&idx| idx > cur)
            .unwrap_or(spikes[0]);
        self.freeze_at(Some(target));
        Some(target)
    }

    /// Computes clamped `(left_width, right_width)` in logical points for the draggable split
    /// pane inside `total_w`, honoring [`MIN_PANE_WIDTH`].
    pub fn clamped_pane_widths(&self, total_w: f32) -> (f32, f32) {
        let usable = (total_w - SPLITTER_WIDTH).max(1.0);
        let min_w = MIN_PANE_WIDTH.min(usable * 0.45);
        let frac = if self.split_fraction.is_finite() && self.split_fraction > 0.0 {
            self.split_fraction
        } else {
            DEFAULT_SPLIT_FRACTION
        };
        let max_left = (usable - min_w).max(min_w);
        let left_w = (usable * frac).clamp(min_w, max_left);
        let right_w = (usable - left_w).max(min_w);
        (left_w, right_w)
    }

    /// Formats and stores the export status banner after a [`ProfilerControl::ExportDump`] reply.
    pub fn set_export_status(&mut self, res: &Result<Option<PathBuf>, String>) {
        self.retention.invalidate();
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
                self.recording = false;
                self.frozen = true;
                self.armed = false;
                if let Some(snap) = frozen_snap {
                    self.ingest_snapshot(snap);
                    self.pending_controls.clear();
                }
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.reset_session_for_capture();
                self.recording = true;
                self.armed = true;
                self.frozen = false;
                self.arm_threshold_ms = ms;
            }
            ProfilerControl::Disarm => self.armed = false,
            ProfilerControl::Resume => {
                self.reset_session_for_capture();
                self.recording = true;
                self.frozen = false;
                self.armed = false;
            }
            ProfilerControl::ExportDump => self.set_export_status(res),
            ProfilerControl::Clear => {
                self.recording = false;
                self.frozen = false;
                self.armed = false;
                self.snapshot = None;
                self.thumbnails.clear();
                self.replay.reset();
                self.hovered_pos = None;
                self.pending_jump_pose = None;
                self.abnormal = AbnormalSummary::default();
                self.selected_pos = None;
                self.session_elapsed_s = 0.0;
                self.graph_view.reset();
            }
        }
    }

    /// Steps the selected frozen frame by `delta` (`-1` older / `Left`, `+1` newer / `Right`),
    /// clamped to `0..frames.len()`, and keeps it visible in the session bar chart.
    pub fn step_selected(&mut self, delta: isize) {
        let Some(snap) = &self.snapshot else {
            return;
        };
        if snap.frames.is_empty() {
            return;
        }
        let len = snap.frames.len();
        let cur = self.selected_pos.unwrap_or(len - 1) as isize;
        let next = (cur + delta).clamp(0, len as isize - 1) as usize;
        self.selected_pos = Some(next);
        self.graph_view.ensure_visible(next, len);
    }

    /// Merges a freshly pulled [`ProfilerSnapshot`] sequentially into the active recorded session
    /// (deduplicated by `frame.index`, up to [`SESSION_FRAME_CAP`] frames with full CPU scopes
    /// retained on the latest [`SESSION_SCOPES_CAP`] frames). If armed and a non-idle frame
    /// exceeds the armed threshold, automatically freezes on the newest offending frame.
    pub fn ingest_snapshot(&mut self, snap: ProfilerSnapshot) {
        let prev_selected_index = self
            .selected_pos
            .and_then(|sel| self.snapshot.as_ref()?.frames.get(sel).map(|f| f.index));
        let min_after = self.capture_after_index;
        let incoming_frozen = snap.frozen;
        let incoming_armed = snap.armed_threshold_ms;
        let incoming_cpu_built = snap.cpu_scopes_built;
        let incoming_thumb_ms = snap.thumb_gpu_ms;
        let incoming_thumbs: Vec<FrameThumbnail> = snap.thumbnails;

        let mut session = self.snapshot.take().unwrap_or_else(|| ProfilerSnapshot {
            frames: Vec::new(),
            threads: snap.threads.clone(),
            frozen: incoming_frozen,
            armed_threshold_ms: incoming_armed,
            cpu_scopes_built: incoming_cpu_built,
            thumbnails: Vec::new(),
            thumb_gpu_ms: incoming_thumb_ms,
        });
        if !snap.threads.is_empty() {
            session.threads = snap.threads;
        }
        session.frozen = incoming_frozen;
        session.armed_threshold_ms = incoming_armed;
        session.cpu_scopes_built = incoming_cpu_built;
        if incoming_thumb_ms.is_some() {
            session.thumb_gpu_ms = incoming_thumb_ms;
        }
        if incoming_frozen {
            for thumb in incoming_thumbs {
                if let Some(after) = min_after
                    && thumb.frame_index <= after
                {
                    continue;
                }
                self.thumbnails.push_shared(thumb);
            }
        } else if let Some(newest) = incoming_thumbs
            .into_iter()
            .filter(|t| min_after.is_none_or(|after| t.frame_index > after))
            .max_by_key(|t| t.frame_index)
        {
            self.thumbnails.clear();
            self.thumbnails.push_shared(newest);
        } else if self.thumbnails.len() > 1 {
            let latest = self.thumbnails.latest().cloned();
            self.thumbnails.clear();
            if let Some(t) = latest {
                self.thumbnails.push_shared(t);
            }
        }

        for frame in snap.frames {
            if let Some(after) = min_after
                && frame.index <= after
            {
                continue;
            }
            if session
                .frames
                .last()
                .is_none_or(|last| frame.index > last.index)
            {
                session.frames.push(frame);
            } else {
                let idx = session
                    .frames
                    .partition_point(|existing| existing.index < frame.index);
                if let Some(existing) = session.frames.get_mut(idx)
                    && existing.index == frame.index
                {
                    if (!frame.scopes.is_empty() && existing.scopes.is_empty())
                        || (!frame.gpu_passes.is_empty() && existing.gpu_passes.is_empty())
                    {
                        let preserved_pose = frame.pose.or(existing.pose);
                        *existing = frame;
                        existing.pose = preserved_pose;
                    } else if existing.pose.is_none() && frame.pose.is_some() {
                        existing.pose = frame.pose;
                    }
                }
            }
        }

        if session.frames.len() > SESSION_FRAME_CAP {
            let excess = session.frames.len() - SESSION_FRAME_CAP;
            session.frames.drain(..excess);
            self.graph_view.view_start = self.graph_view.view_start.saturating_sub(excess);
        }
        if session.frames.len() > SESSION_SCOPES_CAP {
            let trim_end = session.frames.len() - SESSION_SCOPES_CAP;
            for old in &mut session.frames[..trim_end] {
                if !old.scopes.is_empty() {
                    old.scopes.clear();
                    old.scopes.shrink_to_fit();
                }
            }
        }

        let threshold = self.threshold_ms();
        let spike_pos = self
            .armed
            .then(|| {
                session
                    .frames
                    .iter()
                    .rposition(|f| graph::effective_frame_ms(f) > threshold)
            })
            .flatten();

        if let Some(pos) = spike_pos {
            self.recording = false;
            self.armed = false;
            self.frozen = true;
            self.selected_pos = Some(pos);
            self.graph_view.ensure_visible(pos, session.frames.len());
            if !session.frozen {
                self.pending_controls.push(ProfilerControl::Freeze);
            }
        } else if session.frozen && !self.frozen {
            self.recording = false;
            self.frozen = true;
            self.armed = false;
            if !session.frames.is_empty() {
                let over = session
                    .frames
                    .iter()
                    .rposition(|f| graph::effective_frame_ms(f) > threshold);
                let target = over.unwrap_or(session.frames.len() - 1);
                self.selected_pos = Some(target);
                self.graph_view.ensure_visible(target, session.frames.len());
            }
        } else if let Some(sel) = self.selected_pos {
            if session.frames.is_empty() {
                self.selected_pos = None;
            } else if let Some(idx) = prev_selected_index
                && let Some(found) = session.frames.iter().position(|f| f.index == idx)
            {
                self.selected_pos = Some(found);
            } else {
                self.selected_pos = Some(sel.min(session.frames.len() - 1));
            }
        }

        self.session_elapsed_s = session
            .frames
            .iter()
            .map(graph::effective_frame_ms)
            .sum::<f32>()
            / 1000.0;
        self.abnormal = graph::detect_abnormal_frames(&session.frames);
        self.graph_view.clamp(session.frames.len());
        self.snapshot = Some(session);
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

    /// Screen-space center of bar `frame_pos` from the last drawn frame chart.
    pub fn bar_center(&self, frame_pos: usize) -> Option<egui::Pos2> {
        let rect = self.last_graph_rect?;
        let count = self.snapshot.as_ref()?.frames.len();
        graph::bar_center_in_view(rect, count, &self.graph_view, frame_pos)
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
        let empty_label = if self.recording || self.armed {
            "Capturing frames..."
        } else {
            "Idle — click Record (or Arm > 16.7 ms) to capture frames"
        };
        let out = {
            let frames = self
                .snapshot
                .as_ref()
                .map_or(&[][..], |s| s.frames.as_slice());
            graph::draw_frame_graph(
                ui,
                frames,
                &self.abnormal,
                &mut self.graph_view,
                selected_pos,
                self.graph_mode,
                armed_line,
                self.session_elapsed_s,
                empty_label,
                graph_h,
            )
        };
        self.last_graph_rect = out.rect;
        self.hovered_pos = out.hovered_pos;
        if let Some(clicked) = out.clicked_pos {
            self.freeze_at(Some(clicked));
        }
        if self.frozen
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| {
                !i.modifiers.any()
                    && i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key {
                                key: egui::Key::J,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.any()
                        )
                    })
            })
        {
            let active_pos = self
                .selected_pos
                .map(|p| p.min(frame_count.saturating_sub(1)))
                .or_else(|| frame_count.checked_sub(1));
            let jump_pos = self.hovered_pos.filter(|&p| p < frame_count).or(active_pos);
            if let Some(pose) = jump_pos
                .and_then(|p| self.snapshot.as_ref()?.frames.get(p))
                .and_then(|f| f.pose)
            {
                self.pending_jump_pose = Some(pose);
            }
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
            self.last_splitter_rect = None;
            self.replay.last_card_rect = None;
            self.replay.last_jump_button_rect = None;
            self.replay.last_outside_filmstrip_shown = false;
            if self.recording || self.armed {
                ui.weak("Waiting for frames...");
            } else {
                ui.weak("Idle — click Record to start capturing frames, or Arm > 16.7 ms to auto-freeze on a hitch.");
            }
            return;
        }

        self.draw_split_pane(ui);
    }

    fn draw_split_pane(&mut self, ui: &mut egui::Ui) {
        let full_w = ui.available_width().max(360.0);
        let total_h = ui.available_height().max(48.0);

        let snap_ref = self.snapshot.as_ref();
        let frame_count = snap_ref.map_or(0, |s| s.frames.len());
        let active_pos = if frame_count == 0 {
            None
        } else {
            Some(
                self.selected_pos
                    .map_or(frame_count - 1, |p| p.min(frame_count - 1)),
            )
        };
        let preview_pos = self.hovered_pos.filter(|&p| p < frame_count).or(active_pos);
        let active = active_pos.and_then(|p| snap_ref?.frames.get(p));
        let preview = preview_pos.and_then(|p| snap_ref?.frames.get(p));
        let show_preview = full_w >= 580.0
            && preview.is_some_and(|f| f.pose.is_some() || !self.thumbnails.is_empty());
        let preview_reserve = if show_preview {
            PREVIEW_CARD_WIDTH + 6.0
        } else {
            0.0
        };
        let total_w = (full_w - preview_reserve).max(360.0);
        let (left_w, right_w) = self.clamped_pane_widths(total_w);
        let timeline_h = (total_h * 0.62).clamp(44.0, (total_h - 32.0).max(44.0));

        let threads: &[String] = snap_ref.map_or(&[], |s| s.threads.as_slice());
        let mut copied_event: Option<(String, String)> = None;
        let mut new_split_fraction: Option<f32> = None;
        let mut jumped_pose: Option<FramePose> = None;
        if !show_preview {
            self.replay.last_card_rect = None;
            self.replay.last_jump_button_rect = None;
            self.replay.last_outside_filmstrip_shown = false;
        }

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if show_preview && let (Some(pf), Some(ppos)) = (preview, preview_pos) {
                let anomaly = self.abnormal.flags.get(ppos).copied().unwrap_or_default();
                let thumb = self
                    .thumbnails
                    .get(pf.index)
                    .or_else(|| self.thumbnails.latest_at_or_before(pf.index));
                let has_any = !self.thumbnails.is_empty();
                let frozen = self.frozen;
                ui.allocate_ui_with_layout(
                    egui::vec2(PREVIEW_CARD_WIDTH, total_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.set_max_height(total_h);
                        jumped_pose = self.replay.draw_card(
                            ui,
                            pf,
                            ppos,
                            frame_count,
                            anomaly,
                            thumb,
                            has_any,
                            frozen,
                        );
                    },
                );
                ui.add_space(6.0);
            }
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

            let (split_rect, dragged_frac) = draw_splitter_handle(ui, total_w, total_h, left_w);
            self.last_splitter_rect = Some(split_rect);
            if dragged_frac.is_some() {
                new_split_fraction = dragged_frac;
            }

            ui.allocate_ui_with_layout(
                egui::vec2(right_w, total_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_max_height(total_h);
                    let cpu_scopes_built = snap_ref.is_none_or(|s| s.cpu_scopes_built);
                    let tbl_out = table::draw_scope_table(
                        ui,
                        active,
                        threads,
                        cpu_scopes_built,
                        &mut self.table,
                        self.selected_scope.as_ref(),
                        &mut self.scroll_table_to_selected,
                    );
                    if let Some(key) = tbl_out.clicked_key {
                        self.selected_scope = Some(key);
                    }
                    if tbl_out.copied.is_some() {
                        copied_event = tbl_out.copied;
                    }
                },
            );
        });

        if let Some(frac) = new_split_fraction {
            self.split_fraction = frac;
        }
        if let Some(pose) = jumped_pose {
            self.pending_jump_pose = Some(pose);
        }
        if let Some((text, status)) = copied_event {
            self.last_copied_text = Some(text);
            self.last_copy_status = Some(status);
            self.copy_status_until = ui.input(|i| i.time) + 3.5;
        }
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        self.last_record_button_rect = None;
        self.last_prev_spike_rect = None;
        self.last_next_spike_rect = None;
        self.last_jump_start_rect = None;
        self.last_jump_end_rect = None;
        self.last_export_button_rect = None;
        let now = ui.input(|i| i.time);
        if self.last_copy_status.is_some() && now > self.copy_status_until {
            self.last_copy_status = None;
        }

        let max_w = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(max_w, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_max_width(max_w);
                ui.spacing_mut().item_spacing.x = 5.0;
                let rec_btn = if self.recording {
                    egui::Button::new(
                        egui::RichText::new("Stop")
                            .strong()
                            .color(egui::Color32::from_rgb(255, 118, 108)),
                    )
                } else {
                    egui::Button::new(
                        egui::RichText::new("Record")
                            .strong()
                            .color(egui::Color32::from_rgb(112, 224, 146)),
                    )
                };
                let rec_resp = ui.add(rec_btn).on_hover_text(if self.recording {
                    "Stop recording and freeze the captured session"
                } else {
                    "Start a clean live capture session from this moment"
                });
                self.last_record_button_rect = Some(rec_resp.rect);
                if rec_resp.clicked() {
                    if self.recording {
                        self.stop_recording();
                    } else {
                        self.start_recording();
                    }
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

                self.draw_toolbar_nav(ui);

                ui.separator();
                let export_resp = ui
                    .button("Export trace.json")
                    .on_hover_text("Write Chrome Trace JSON (trace.json) + tree.txt");
                self.last_export_button_rect = Some(export_resp.rect);
                if export_resp.clicked() {
                    self.pending_controls.push(ProfilerControl::ExportDump);
                }
                if self.snapshot.is_some()
                    && ui
                        .small_button("Clear")
                        .on_hover_text("Clear recorded session and free thumbnail ring RAM")
                        .clicked()
                {
                    self.pending_controls.push(ProfilerControl::Clear);
                }
                self.retention.draw_toolbar_chip(ui);

                if let Some(copy_msg) = &self.last_copy_status {
                    ui.colored_label(
                        egui::Color32::from_rgb(122, 208, 245),
                        egui::RichText::new(copy_msg).monospace().size(11.0),
                    );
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
            },
        );
    }

    fn draw_toolbar_nav(&mut self, ui: &mut egui::Ui) {
        let spike_count = self.abnormal.spike_indices.len();
        if self.snapshot.is_some() {
            ui.separator();
            let spike_label = if spike_count == 1 {
                "1 spike".to_owned()
            } else {
                format!("{spike_count} spikes")
            };
            let spike_color = if spike_count > 0 {
                egui::Color32::from_rgb(255, 128, 96)
            } else {
                egui::Color32::from_rgb(138, 146, 162)
            };
            let spike_tip = format!(
                "Abnormal frames: wall > {:.1} ms (p50 {:.1} ms){}",
                self.abnormal.wall_threshold_ms,
                self.abnormal.wall_p50_ms,
                self.abnormal
                    .alloc_threshold
                    .map(|t| format!(" or allocs > {t}"))
                    .unwrap_or_default()
            );
            ui.colored_label(spike_color, spike_label)
                .on_hover_text(spike_tip);
            let prev_resp = ui
                .add_enabled(spike_count > 0, egui::Button::new("Prev Spike").small())
                .on_hover_text("Jump to previous abnormal frame");
            self.last_prev_spike_rect = Some(prev_resp.rect);
            if prev_resp.clicked() {
                self.jump_prev_spike();
            }
            let next_resp = ui
                .add_enabled(spike_count > 0, egui::Button::new("Next Spike").small())
                .on_hover_text("Jump to next abnormal frame");
            self.last_next_spike_rect = Some(next_resp.rect);
            if next_resp.clicked() {
                self.jump_next_spike();
            }
        }

        let has_frames = self.snapshot.as_ref().is_some_and(|s| !s.frames.is_empty());
        if has_frames {
            ui.separator();
            let start_resp = ui
                .small_button("<<")
                .on_hover_text("Jump to frame 1 (when Record was pressed)");
            self.last_jump_start_rect = Some(start_resp.rect);
            if start_resp.clicked() {
                self.jump_start();
            }
            if self.frozen {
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
            let end_resp = ui
                .small_button(">>")
                .on_hover_text("Jump to newest recorded frame");
            self.last_jump_end_rect = Some(end_resp.rect);
            if end_resp.clicked() {
                self.jump_end();
            }
        }
    }

    fn draw_frame_summary(&self, ui: &mut egui::Ui) {
        let Some(frame) = self.active_frame() else {
            ui.weak(if self.recording || self.armed {
                "recording..."
            } else {
                "IDLE"
            });
            return;
        };
        let total = self.snapshot.as_ref().map_or(0, |s| s.frames.len());
        let pos = self
            .selected_pos
            .map_or(total.saturating_sub(1), |p| p.min(total.saturating_sub(1)));
        let state = if self.frozen {
            format!(
                "FROZEN #{} ({}/{total}, {:.1}s)",
                frame.index,
                pos + 1,
                self.session_elapsed_s
            )
        } else if self.armed {
            format!(
                "ARMED #{} ({total}, {:.1}s)",
                frame.index, self.session_elapsed_s
            )
        } else if self.recording {
            format!(
                "REC #{} ({total}, {:.1}s)",
                frame.index, self.session_elapsed_s
            )
        } else {
            format!(
                "IDLE #{} ({}/{total}, {:.1}s)",
                frame.index,
                pos + 1,
                self.session_elapsed_s
            )
        };
        let bake = frame
            .bake_ms
            .map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        let allocs = frame.allocs.map(|a| format!(" | {a}")).unwrap_or_default();
        let text = format!(
            "{state} | wall {:.2} ms | CPU {:.2} ms | Bake {bake} ms | GPU {:.2} ms{allocs}",
            graph::effective_frame_ms(frame),
            frame.main_ms,
            frame.gpu_total_ms()
        );
        ui.add(egui::Label::new(egui::RichText::new(&text).monospace().size(11.0)).truncate())
            .on_hover_text(&text);
    }
}

fn draw_splitter_handle(
    ui: &mut egui::Ui,
    total_w: f32,
    total_h: f32,
    left_w: f32,
) -> (egui::Rect, Option<f32>) {
    let (split_rect, split_resp) = ui.allocate_exact_size(
        egui::vec2(SPLITTER_WIDTH, total_h),
        egui::Sense::click_and_drag(),
    );
    let split_resp = split_resp
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        .on_hover_text("Drag to resize Timeline / Scope Table (double-click to reset)");
    let mut new_split_fraction = None;
    if split_resp.double_clicked() {
        new_split_fraction = Some(DEFAULT_SPLIT_FRACTION);
    } else if split_resp.dragged() {
        let usable = (total_w - SPLITTER_WIDTH).max(1.0);
        let min_w = MIN_PANE_WIDTH.min(usable * 0.45);
        let new_left =
            (left_w + split_resp.drag_delta().x).clamp(min_w, (usable - min_w).max(min_w));
        new_split_fraction = Some((new_left / usable).clamp(0.1, 0.9));
    }
    let line_color = if split_resp.dragged() {
        egui::Color32::from_rgb(138, 196, 255)
    } else if split_resp.hovered() {
        egui::Color32::from_rgb(112, 130, 162)
    } else {
        egui::Color32::from_rgb(56, 62, 74)
    };
    let cx = split_rect.center().x;
    ui.painter().line_segment(
        [
            egui::pos2(cx, split_rect.min.y + 2.0),
            egui::pos2(cx, split_rect.max.y - 2.0),
        ],
        egui::Stroke::new(
            if split_resp.hovered() || split_resp.dragged() {
                2.0
            } else {
                1.0
            },
            line_color,
        ),
    );
    (split_rect, new_split_fraction)
}
