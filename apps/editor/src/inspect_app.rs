//! Host seam (`InspectApp`) and normalized viewport input events (`ViewportEvent`) shared
//! between `svet_editor::app::Editor` and CPU tests (ADR-0115, ADR-0124, ADR-0126).

use std::path::PathBuf;
use svet_app::App;
use svet_app::winit::event::{ElementState, MouseButton};
use svet_app::winit::keyboard::KeyCode;
use svet_runtime::inspect::{Glance, Roles, Session};
use svet_runtime::profiler::{FramePose, ProfilerControl, ProfilerSnapshot, TimingSample};

/// Application seam wrapped by [`crate::app::Editor`] (ADR-0115): any [`svet_app::App`] speaking
/// the `svet-inspect` line protocol can be hosted inside the editor window without linking
/// `flythrough`.
pub trait InspectApp: App {
    /// Answers one `svet-inspect` line in process, pushing reply lines into `out`.
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>);
    /// Last frame's timing figures for the glance overlay, `None` when unavailable.
    fn glance(&self, dt: f32) -> Option<Glance>;
    /// Whether the simulation tick is paused and the current tick count, `None` before start.
    fn held(&self) -> Option<(bool, u64)>;
    /// Camera `(forward, right, up)` basis for the axis gizmo, `None` before start.
    fn camera_basis(&self) -> Option<[[f32; 3]; 3]>;
    /// Current transient notice line, if any.
    fn notice(&self) -> Option<&str>;
    /// Static editor UI role hints (toolbar, wheel, main menus, fixed key rows).
    fn roles(&self) -> Roles {
        Roles::default()
    }
    /// Whether the hosted app is settled (camera still, tick held/idle, streamer and bake queue
    /// drained) so the editor may throttle redraws to [`crate::app::IDLE_HEARTBEAT`]. Defaults to
    /// `false`.
    fn is_settled(&self) -> bool {
        false
    }
    /// Monotonic generation bumped when host settings, scene hierarchy, or files change so
    /// [`crate::app::Editor`] skips redundant `tree`/`scene` protocol refreshes on clean frames
    /// (ADR-0124).
    fn state_generation(&self) -> u64 {
        0
    }
    /// Tells the hosted app whether it is embedded inside an editor window (ADR-0124) so it
    /// suppresses duplicate bitmap HUD/meter/menu overlays in favour of `egui` viewport pills.
    fn set_embedded(&mut self, embedded: bool) {
        let _ = embedded;
    }
    /// Tells the hosted app whether the editor currently needs per-pass GPU timings (`true` when
    /// the floating Timing HUD or live/armed `Profiler` capture is active; `false` when closed so
    /// default editor frames coalesce `ComputePass`es untimed, Plan 0218 Phase 3).
    fn set_want_pass_timings(&mut self, want: bool) {
        let _ = want;
    }
    /// Typed in-process frame profiler snapshot (`gpu_passes` includes `"egui"` when `egui_gpu_ms`
    /// is supplied), `None` when unsupported or before start (ADR-0126). Never called by
    /// [`crate::app::Editor`] while the `Profiler` tab is closed and disarmed.
    fn profiler_snapshot(&self, egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        let _ = egui_gpu_ms;
        None
    }
    /// Single newest frame's lightweight timing sample (`CpuStages` + `FRAME_PASSES` + optional
    /// `"egui"` GPU ms), `None` when unsupported or before start (Plan 0186). Never called by
    /// [`crate::app::Editor`] while the floating Timing HUD is hidden.
    fn latest_timing(&self, egui_gpu_ms: Option<f32>) -> Option<TimingSample> {
        let _ = egui_gpu_ms;
        None
    }
    /// Sends an in-process profiler control command (freeze, arm, disarm, resume, export) without
    /// touching the ASCII line protocol (ADR-0126).
    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        let _ = cmd;
        Err("profiler: unsupported".to_owned())
    }
    /// Snaps the live 3D camera and time of day to a recorded profiler [`FramePose`] while
    /// keeping the profiler session frozen (Plan 0193 Phase 3).
    fn jump_viewport_to_pose(&mut self, pose: FramePose) -> Result<(), String> {
        let _ = pose;
        Err("profiler: pose jump unsupported".to_owned())
    }
    /// Returns the cached `64x64` RGBA8 icon bytes for belt `tile_id` when ready (`None` while
    /// still rendering or unsupported; Plan 0198 Phase 4).
    fn tile_rgba(&self, _tile_id: u32) -> Option<&[u8]> {
        None
    }
    /// Whether the hosted app launches in specimen-studio mode so `svet-editor` auto-focuses
    /// `Tab::Specimens` and defaults the creative belt hidden on launch (Plan 0199 Phase 5).
    fn prefers_specimens_tab(&self) -> bool {
        false
    }
}

#[cfg(feature = "flythrough")]
impl InspectApp for flythrough::app::Flythrough {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        flythrough::app::Flythrough::inspect_line(self, session, line, out);
    }

    fn glance(&self, dt: f32) -> Option<Glance> {
        flythrough::app::Flythrough::glance(self, dt)
    }

    fn held(&self) -> Option<(bool, u64)> {
        flythrough::app::Flythrough::held(self)
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        flythrough::app::Flythrough::camera_basis(self)
    }

    fn notice(&self) -> Option<&str> {
        flythrough::app::Flythrough::notice(self)
    }

    fn roles(&self) -> Roles {
        flythrough::inspect::roles::ROLES
    }

    fn is_settled(&self) -> bool {
        flythrough::app::Flythrough::is_settled(self)
    }

    fn state_generation(&self) -> u64 {
        flythrough::app::Flythrough::state_generation(self)
    }

    fn set_embedded(&mut self, embedded: bool) {
        flythrough::app::Flythrough::set_embedded(self, embedded);
    }

    fn set_want_pass_timings(&mut self, want: bool) {
        flythrough::app::Flythrough::set_want_pass_timings(self, want);
    }

    fn profiler_snapshot(&self, egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        flythrough::app::Flythrough::profiler_snapshot(self, egui_gpu_ms)
    }

    fn latest_timing(&self, egui_gpu_ms: Option<f32>) -> Option<TimingSample> {
        flythrough::app::Flythrough::latest_timing(self, egui_gpu_ms)
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        flythrough::app::Flythrough::profiler_control(self, cmd)
    }

    fn jump_viewport_to_pose(&mut self, pose: FramePose) -> Result<(), String> {
        flythrough::app::Flythrough::jump_viewport_to_pose(self, pose)
    }

    fn tile_rgba(&self, tile_id: u32) -> Option<&[u8]> {
        flythrough::app::Flythrough::tile_rgba(self, tile_id)
    }

    fn prefers_specimens_tab(&self) -> bool {
        flythrough::app::Flythrough::is_specimens_mode(self)
    }
}

/// Window-free viewport input event routed through [`crate::app::Editor::handle_viewport_event`],
/// shared between [`App::window_event`] and CPU tests (ADR-0124).
#[derive(Clone, Debug, PartialEq)]
pub enum ViewportEvent {
    CursorMoved(egui::Pos2),
    MouseButton {
        button: MouseButton,
        state: ElementState,
    },
    Key {
        code: KeyCode,
        state: ElementState,
    },
    Scroll,
    Focused(bool),
    HoveredFile(PathBuf),
    HoveredFileCanceled,
    DroppedFile(PathBuf),
}
