//! CPU-only integration tests for the in-editor `Profiler` seam and dock tab (Plan 0171,
//! ADR-0126).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use svet_editor::app::{Editor, InspectApp};
use svet_runtime::profiler::{
    Allocs, GpuPassSample, ProfilerControl, ProfilerFrame, ProfilerSnapshot, PuffinScope,
    ScopeCategory,
};

fn raw_input(screen_px: [u32; 2], ppp: f32, time: f64, events: Vec<egui::Event>) -> egui::RawInput {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen_px[0] as f32 / ppp, screen_px[1] as f32 / ppp),
        )),
        time: Some(time),
        events,
        ..Default::default()
    };
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    raw
}

struct CountingProfilerApp {
    snapshot_calls: Arc<AtomicUsize>,
    controls: Vec<ProfilerControl>,
    frozen: bool,
    armed: Option<f32>,
}

impl svet_app::App for CountingProfilerApp {
    fn init(&mut self, _gpu: &svet_app::Gpu) {}

    fn frame(
        &mut self,
        _gpu: &svet_app::Gpu,
        _input: &svet_app::Input,
        _dt: f32,
        _surface: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl InspectApp for CountingProfilerApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        _line: &str,
        _out: &mut Vec<String>,
    ) {
    }

    fn glance(&self, _dt: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn profiler_snapshot(&self, egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        self.snapshot_calls.fetch_add(1, Ordering::Relaxed);
        let mut gpu_passes = vec![
            GpuPassSample::new("hit", 3.125),
            GpuPassSample::new("light", 2.5),
        ];
        if let Some(ms) = egui_gpu_ms {
            gpu_passes.push(GpuPassSample::new("egui", ms));
        }
        Some(ProfilerSnapshot {
            frames: vec![ProfilerFrame {
                index: 77,
                start_ns: 0,
                end_ns: 12_500_000,
                wall_ms: 12.5,
                main_ms: 4.2,
                bake_ms: Some(1.1),
                gpu_passes,
                bake_gpu_ms: Some(0.8),
                allocs: Some(Allocs {
                    count: 19,
                    bytes: 4096,
                }),
                scopes: vec![
                    PuffinScope {
                        tid: 0,
                        name: "frame".into(),
                        location: Some("apps/flythrough/src/run/frame.rs:42".into()),
                        cat: ScopeCategory::App,
                        start_ns: 0,
                        end_ns: 12_500_000,
                        depth: 0,
                    },
                    PuffinScope {
                        tid: 0,
                        name: "sync".into(),
                        location: Some("crates/svet-render/src/sync.rs:88".into()),
                        cat: ScopeCategory::Engine,
                        start_ns: 1_000_000,
                        end_ns: 3_000_000,
                        depth: 1,
                    },
                ],
                ..Default::default()
            }],
            threads: vec!["main".to_owned()],
            frozen: self.frozen,
            armed_threshold_ms: self.armed,
            cpu_scopes_built: true,
            ..Default::default()
        })
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        self.controls.push(cmd);
        match cmd {
            ProfilerControl::Freeze => {
                self.frozen = true;
                self.armed = None;
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.armed = Some(ms);
            }
            ProfilerControl::Disarm => {
                self.armed = None;
            }
            ProfilerControl::Resume | ProfilerControl::Clear => {
                self.frozen = false;
                self.armed = None;
            }
            ProfilerControl::ExportDump => return Ok(Some(PathBuf::from("trace.json"))),
        }
        Ok(None)
    }
}

/// Plan 0171 Phase 1: `InspectApp::profiler_snapshot` is never called while the `Profiler` tab
/// is closed and disarmed, and returns exact GPU pass durations, `allocs/frame` and folded
/// engine scopes when active or frozen.
#[test]
fn profiler_snapshot_zero_calls_when_closed_and_disarmed_and_exact_when_active() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingProfilerApp {
        snapshot_calls: Arc::clone(&calls),
        controls: Vec::new(),
        frozen: false,
        armed: None,
    });
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    let mut t = 0.0;
    step_n(&mut editor, surface, &mut t, 10);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "profiler_snapshot must not be called while closed and disarmed"
    );
    assert!(editor.last_profiler_snapshot().is_none());

    // Opening the Profiler tab starts idle (not recording): still zero snapshot polls.
    editor.set_profiler_active(true);
    step_n(&mut editor, surface, &mut t, 5);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "profiler_snapshot must not be called while Profiler tab is open and idle"
    );
    assert!(!editor.model().profiler.recording);

    // Explicit Record starts polling live snapshots.
    editor.set_profiler_recording(true);
    step_n(&mut editor, surface, &mut t, 1);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let active = editor
        .last_profiler_snapshot()
        .expect("snapshot populated while recording");
    assert!(!active.frozen);
    let f = &active.frames[0];
    assert_eq!(f.index, 77);
    assert_eq!(f.gpu_pass_ms("hit"), Some(3.125));
    assert_eq!(f.gpu_pass_ms("light"), Some(2.5));
    assert_eq!(
        f.allocs,
        Some(Allocs {
            count: 19,
            bytes: 4096
        })
    );
    assert_eq!(f.scopes.len(), 2);
    assert_eq!(f.scopes[1].name.as_ref(), "sync");
    assert_eq!(
        f.scopes[1].location.as_deref(),
        Some("crates/svet-render/src/sync.rs:88")
    );

    assert_eq!(
        editor.send_profiler_control(ProfilerControl::Freeze),
        Ok(None)
    );
    let calls_at_freeze = calls.load(Ordering::Relaxed);
    assert!(editor.last_profiler_snapshot().is_some_and(|s| s.frozen));
    step_n(&mut editor, surface, &mut t, 5);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        calls_at_freeze,
        "frozen profiler must not keep polling live snapshots"
    );

    assert_eq!(
        editor.send_profiler_control(ProfilerControl::Resume),
        Ok(None)
    );
    editor.set_profiler_active(false);
    step_n(&mut editor, surface, &mut t, 5);
    assert_eq!(calls.load(Ordering::Relaxed), calls_at_freeze);
    assert_eq!(
        editor.app().controls,
        [
            ProfilerControl::Resume,
            ProfilerControl::Freeze,
            ProfilerControl::Resume,
        ]
    );
}

/// Plan 0171 Phase 1: `flythrough::profiler::dump_to_snapshot` folds wgpu scopes into their
/// calling engine scopes and preserves exact `FRAME_PASSES` + `"egui"` durations and
/// `allocs/frame` in both active and frozen snapshots.
#[cfg(feature = "flythrough")]
#[test]
fn flythrough_profiler_snapshot_folds_wgpu_and_preserves_gpu_passes_and_allocs() {
    use flythrough::profiler::{Category, Dump, FrameRecord, ScopeRecord, dump_to_snapshot, gpu};
    use svet_render::FRAME_PASSES;

    let mut pass_ms = [0.0f64; gpu::PASSES];
    for (i, slot) in pass_ms.iter_mut().enumerate() {
        *slot = 0.1 + i as f64 * 0.05;
    }
    let scope = |tid, name: &str, cat, start_ns, end_ns, depth| ScopeRecord {
        tid,
        name: name.into(),
        cat,
        start_ns,
        end_ns,
        depth,
    };
    let dump = Dump {
        frames: vec![FrameRecord {
            index: 12,
            start_ns: 0,
            end_ns: 14_000_000,
            scopes: vec![
                scope(0, "frame", Category::App, 0, 14_000_000, 0),
                scope(0, "sync", Category::Engine, 1_000_000, 4_000_000, 1),
                scope(
                    0,
                    "Queue::write_buffer",
                    Category::Wgpu,
                    1_500_000,
                    2_500_000,
                    2,
                ),
                scope(
                    0,
                    "wgpu_core::submit",
                    Category::App,
                    4_000_000,
                    5_000_000,
                    1,
                ),
                scope(0, "inner_engine", Category::Engine, 4_100_000, 4_900_000, 2),
                scope(0, gpu::SUBMIT, Category::App, 5_000_000, 6_000_000, 1),
                scope(1, "bake step", Category::Engine, 0, 2_500_000, 0),
            ],
            gpu_ms: Some(pass_ms),
            bake_gpu_ms: Some(1.75),
            allocs: Some(Allocs {
                count: 42,
                bytes: 8192,
            }),
            counters: Vec::new(),
        }],
        threads: vec!["main".to_owned(), "svet bake".to_owned()],
        marks: Vec::new(),
    };

    for frozen in [false, true] {
        let snap = dump_to_snapshot(&dump, Some(0.35), frozen, Some(16.7));
        assert_eq!(snap.frozen, frozen);
        assert_eq!(snap.armed_threshold_ms, Some(16.7));
        assert_eq!(snap.threads, ["main", "svet bake", "gpu", "gpu bake"]);
        let f = &snap.frames[0];
        assert_eq!(f.index, 12);
        assert!((f.wall_ms - 14.0).abs() < 1e-4);
        assert_eq!(f.bake_ms, Some(2.5));
        assert_eq!(f.bake_gpu_ms, Some(1.75));
        assert_eq!(
            f.allocs,
            Some(Allocs {
                count: 42,
                bytes: 8192
            })
        );
        assert_eq!(f.gpu_passes.len(), FRAME_PASSES.len() + 1);
        for (i, (&name, &ms)) in FRAME_PASSES.iter().zip(&pass_ms).enumerate() {
            assert_eq!(f.gpu_passes[i].name.as_ref(), name);
            assert!((f.gpu_passes[i].ms - ms as f32).abs() < 1e-5);
        }
        assert_eq!(f.gpu_pass_ms("egui"), Some(0.35));

        let cpu_scopes: Vec<(&str, u32)> = f
            .scopes
            .iter()
            .filter(|s| s.cat != ScopeCategory::Gpu)
            .map(|s| (s.name.as_ref(), s.depth))
            .collect();
        assert_eq!(
            cpu_scopes,
            [
                ("frame", 0),
                ("sync", 1),
                ("inner_engine", 1),
                (gpu::SUBMIT, 1),
                ("bake step", 0),
            ]
        );
        assert!(f.scopes.iter().any(|s| s.name.as_ref() == "gpu:egui"));
        assert!(f.scopes.iter().any(|s| s.name.as_ref() == gpu::BAKE_SPAN));
    }
}

/// Plan 0171 Phase 1: `InspectApp::profiler_control` and `profiler_snapshot` on a live CPU
/// `Flythrough` run handle arm, freeze and resume cleanly.
#[cfg(feature = "flythrough")]
#[test]
fn flythrough_inspect_app_profiler_control_roundtrip() {
    let args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("--level parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    fly.start_cpu_run().expect("cpu run starts");
    assert_eq!(
        InspectApp::profiler_control(&mut fly, ProfilerControl::ArmOverMs(16.7)),
        Ok(None)
    );
    let armed_snap = InspectApp::profiler_snapshot(&fly, Some(0.4)).expect("snapshot");
    assert_eq!(armed_snap.armed_threshold_ms, Some(16.7));
    assert!(!armed_snap.frozen);
    assert_eq!(
        InspectApp::profiler_control(&mut fly, ProfilerControl::Freeze),
        Ok(None)
    );
    let frozen_snap = InspectApp::profiler_snapshot(&fly, Some(0.4)).expect("frozen snapshot");
    assert!(frozen_snap.frozen);
    assert_eq!(
        InspectApp::profiler_control(&mut fly, ProfilerControl::Resume),
        Ok(None)
    );
    let resumed_snap = InspectApp::profiler_snapshot(&fly, Some(0.4)).expect("resumed snapshot");
    assert!(!resumed_snap.frozen);
}

/// Synthetic 240-frame ring host with a `28.4 ms` spike at frame 180 and all `FRAME_PASSES` +
/// `"egui"` GPU pass timings for Phase 2 UI tests.
struct SyntheticRingApp {
    frames: Vec<ProfilerFrame>,
    cpu_scopes_built: bool,
    frozen: bool,
    armed: Option<f32>,
    controls: Vec<ProfilerControl>,
}

impl SyntheticRingApp {
    fn spike_at_180(cpu_scopes_built: bool) -> Self {
        use svet_render::FRAME_PASSES;
        let frames = (0..240u64)
            .map(|idx| {
                let is_spike = idx == 180;
                let mut gpu_passes: Vec<GpuPassSample> = FRAME_PASSES
                    .iter()
                    .enumerate()
                    .map(|(p, &name)| {
                        let base = 0.08 + p as f32 * 0.01;
                        let ms = if is_spike && p == 5 { 9.5 } else { base };
                        GpuPassSample::new(name, ms)
                    })
                    .collect();
                gpu_passes.push(GpuPassSample::new("egui", 0.42));
                ProfilerFrame {
                    index: idx,
                    start_ns: 0,
                    end_ns: if is_spike { 28_400_000 } else { 8_000_000 },
                    wall_ms: if is_spike { 28.4 } else { 8.0 },
                    main_ms: if is_spike { 12.5 } else { 3.2 },
                    bake_ms: Some(0.9),
                    gpu_passes,
                    bake_gpu_ms: Some(0.5),
                    allocs: cpu_scopes_built.then_some(Allocs {
                        count: 14,
                        bytes: 2048,
                    }),
                    scopes: Vec::new(),
                    pose: None,
                }
            })
            .collect();
        Self {
            frames,
            cpu_scopes_built,
            frozen: false,
            armed: None,
            controls: Vec::new(),
        }
    }
}

impl svet_app::App for SyntheticRingApp {
    fn init(&mut self, _gpu: &svet_app::Gpu) {}

    fn frame(
        &mut self,
        _gpu: &svet_app::Gpu,
        _input: &svet_app::Input,
        _dt: f32,
        _surface: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl InspectApp for SyntheticRingApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        _line: &str,
        _out: &mut Vec<String>,
    ) {
    }

    fn glance(&self, _dt: f32) -> Option<svet_runtime::inspect::Glance> {
        Some(svet_runtime::inspect::Glance {
            frame_ms: 8.0,
            main_ms: 3.2,
            bake_ms: Some(0.9),
            gpu_ms: Some(4.1),
        })
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((false, 180))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn profiler_snapshot(&self, _egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        Some(ProfilerSnapshot {
            frames: self.frames.clone(),
            threads: vec!["main".to_owned(), "gpu".to_owned()],
            frozen: self.frozen,
            armed_threshold_ms: self.armed,
            cpu_scopes_built: self.cpu_scopes_built,
            ..Default::default()
        })
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        self.controls.push(cmd);
        match cmd {
            ProfilerControl::Freeze => {
                self.frozen = true;
                self.armed = None;
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.armed = Some(ms);
                self.frozen = false;
            }
            ProfilerControl::Disarm => self.armed = None,
            ProfilerControl::Resume | ProfilerControl::Clear => {
                self.frozen = false;
                self.armed = None;
            }
            ProfilerControl::ExportDump => return Ok(Some(PathBuf::from("trace.json"))),
        }
        Ok(None)
    }
}

fn click_at<A: InspectApp>(
    editor: &mut Editor<A>,
    surface: [u32; 2],
    time: &mut f64,
    pos: egui::Pos2,
) {
    for events in [
        vec![egui::Event::PointerMoved(pos)],
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        *time += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, *time, events), surface, 1.0 / 60.0);
    }
}

/// Plan 0171 Phase 2: clicking the top-right timing pill opens the `Profiler` tab; arming
/// `> 16.7 ms` on a synthetic 240-frame ring with a `28.4 ms` spike at frame 180 freezes on
/// frame 180, steps with `Left`/`Right`, and renders all `FRAME_PASSES` plus `gpu:egui` in order.
#[test]
fn profiler_tab_arm_spike_freezes_on_frame_180_and_renders_gpu_passes_in_order() {
    use svet_editor::ui::bottom::Tab;
    use svet_render::FRAME_PASSES;

    let surface = [1280, 720];
    let mut editor = Editor::new(SyntheticRingApp::spike_at_180(true));
    editor.init_layout_for(surface);
    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    // Click-through from top-right FPS/GPU viewport timing pill opens Profiler tab.
    assert_eq!(editor.model().bottom.tab, Tab::Project);
    let pill = editor.timing_pill_rect().expect("timing pill painted");
    click_at(&mut editor, surface, &mut t, pill.center());
    assert_eq!(editor.model().bottom.tab, Tab::Profiler);

    // Arm > 16.7 ms: ingesting the 240-frame ring with 28.4 ms at frame 180 auto-freezes on 180.
    assert_eq!(
        editor.send_profiler_control(ProfilerControl::ArmOverMs(16.7)),
        Ok(None)
    );
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.model().profiler.frozen);
    assert!(!editor.model().profiler.armed);
    assert!(editor.app().frozen, "host must receive Freeze control");
    let frame = editor
        .model()
        .profiler
        .active_frame()
        .expect("selected frame");
    assert_eq!(frame.index, 180);
    assert!((frame.wall_ms - 28.4).abs() < 1e-4);

    // All FRAME_PASSES plus gpu:egui rendered in exact encode order.
    let expected: Vec<String> = FRAME_PASSES
        .iter()
        .map(|p| format!("gpu:{p}"))
        .chain(std::iter::once("gpu:egui".to_owned()))
        .collect();
    let got: Vec<String> = editor
        .model()
        .profiler
        .last_rendered_passes
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(got, expected);
    assert!(
        (editor
            .model()
            .profiler
            .last_rendered_passes
            .last()
            .unwrap()
            .1
            - 0.42)
            .abs()
            < 1e-4
    );
    assert!(!editor.model().profiler.last_cpu_scopes_hint_shown);

    // Left/Right keyboard stepping moves across frozen frames.
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            t,
            vec![egui::Event::Key {
                key: egui::Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 179);
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            t,
            vec![egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 180);
}

/// Plan 0171 Phase 2: clicking bar 180 in the 240-frame stacked chart freezes collection on
/// frame 180 and switches cleanly between `CpuVsGpu` and `PerPass` stacked modes.
#[test]
fn profiler_tab_click_bar_180_freezes_on_frame_180() {
    use svet_editor::ui::profiler::GraphMode;

    let surface = [1280, 720];
    let mut editor = Editor::new(SyntheticRingApp::spike_at_180(true));
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(!editor.model().profiler.frozen);

    let bar_pos = editor
        .model()
        .profiler
        .bar_center(180)
        .expect("bar 180 center computed");
    click_at(&mut editor, surface, &mut t, bar_pos);

    assert!(editor.model().profiler.frozen);
    assert!(editor.app().frozen, "clicking bar 180 must freeze host");
    assert_eq!(editor.model().profiler.selected_pos, Some(180));
    let f = editor.model().profiler.active_frame().unwrap();
    assert_eq!(f.index, 180);
    assert!((f.wall_ms - 28.4).abs() < 1e-4);

    // Per-pass stacked chart mode renders cleanly on the frozen ring.
    editor.model_mut().profiler.graph_mode = GraphMode::PerPass;
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 180);
}

/// Plan 0171 Phase 2: in builds without `--features profiler` (`cpu_scopes_built == false`),
/// the `Profiler` tab still shows all GPU pass bars (`FRAME_PASSES` + `gpu:egui`) and frame
/// clocks alongside a `--features profiler` hint for CPU scopes.
#[test]
fn profiler_tab_without_profiler_feature_shows_gpu_passes_clocks_and_hint() {
    use svet_editor::ui::profiler::CPU_SCOPES_HINT;
    use svet_render::FRAME_PASSES;

    let surface = [1280, 720];
    let mut editor = Editor::new(SyntheticRingApp::spike_at_180(false));
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );

    assert!(editor.model().profiler.last_cpu_scopes_hint_shown);
    assert!(CPU_SCOPES_HINT.contains("--features profiler"));
    let f = editor
        .model()
        .profiler
        .active_frame()
        .expect("clock frame present");
    assert!(f.wall_ms > 0.0 && f.main_ms > 0.0 && f.bake_ms.is_some());
    assert_eq!(
        editor.model().profiler.last_rendered_passes.len(),
        FRAME_PASSES.len() + 1
    );
    assert_eq!(
        editor
            .model()
            .profiler
            .last_rendered_passes
            .last()
            .map(|(n, _)| n.as_str()),
        Some("gpu:egui")
    );
}

#[path = "profiler_drilldown.rs"]
mod drilldown;

struct RollingSessionApp {
    settled: bool,
    ring: std::collections::VecDeque<ProfilerFrame>,
    frozen: bool,
    armed: Option<f32>,
}

impl RollingSessionApp {
    fn new(settled: bool) -> Self {
        Self {
            settled,
            ring: std::collections::VecDeque::with_capacity(240),
            frozen: false,
            armed: None,
        }
    }

    fn push_frame(&mut self, frame: ProfilerFrame) {
        if self.frozen {
            return;
        }
        if self.ring.len() == 240 {
            self.ring.pop_front();
        }
        self.ring.push_back(frame);
    }

    fn make_frame(index: u64, wall_ms: f32, main_ms: f32, gpu_ms: f32) -> ProfilerFrame {
        let dur_ns = (f64::from(main_ms) * 1e6).round() as i64;
        ProfilerFrame {
            index,
            start_ns: 0,
            end_ns: (f64::from(wall_ms) * 1e6).round() as i64,
            wall_ms,
            main_ms,
            bake_ms: Some(0.5),
            gpu_passes: vec![
                GpuPassSample::new("hit", gpu_ms),
                GpuPassSample::new("egui", 0.25),
            ],
            bake_gpu_ms: Some(0.2),
            allocs: Some(Allocs {
                count: 20,
                bytes: 4096,
            }),
            scopes: vec![PuffinScope {
                tid: 0,
                name: "frame".into(),
                location: Some("apps/flythrough/src/run/frame.rs:10".into()),
                cat: ScopeCategory::App,
                start_ns: 0,
                end_ns: dur_ns,
                depth: 0,
            }],
            pose: None,
        }
    }
}

impl svet_app::App for RollingSessionApp {
    fn init(&mut self, _: &svet_app::Gpu) {}
    fn frame(
        &mut self,
        _: &svet_app::Gpu,
        _: &svet_app::Input,
        _: f32,
        _: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl InspectApp for RollingSessionApp {
    fn inspect_line(
        &mut self,
        _: &mut svet_runtime::inspect::Session,
        _: &str,
        _: &mut Vec<String>,
    ) {
    }
    fn glance(&self, _: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }
    fn held(&self) -> Option<(bool, u64)> {
        Some((true, self.ring.back().map_or(0, |f| f.index)))
    }
    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }
    fn notice(&self) -> Option<&str> {
        None
    }
    fn is_settled(&self) -> bool {
        self.settled
    }

    fn profiler_snapshot(&self, _: Option<f32>) -> Option<ProfilerSnapshot> {
        let last_idx = self.ring.len().saturating_sub(1);
        let frames = self
            .ring
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mut out = f.clone();
                if !self.frozen && i != last_idx {
                    out.scopes.clear();
                }
                out
            })
            .collect();
        Some(ProfilerSnapshot {
            frames,
            threads: vec!["main".to_owned(), "gpu".to_owned()],
            frozen: self.frozen,
            armed_threshold_ms: self.armed,
            cpu_scopes_built: true,
            ..Default::default()
        })
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        match cmd {
            ProfilerControl::Freeze => {
                self.frozen = true;
                self.armed = None;
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.ring.clear();
                self.frozen = false;
                self.armed = Some(ms);
            }
            ProfilerControl::Disarm => self.armed = None,
            ProfilerControl::Resume | ProfilerControl::Clear => {
                self.ring.clear();
                self.frozen = false;
                self.armed = None;
            }
            ProfilerControl::ExportDump => return Ok(Some(PathBuf::from("trace.json"))),
        }
        Ok(None)
    }
}

fn step_n<A: InspectApp>(editor: &mut Editor<A>, surface: [u32; 2], t: &mut f64, n: usize) {
    for _ in 0..n {
        *t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, *t, Vec::new()), surface, 1.0 / 60.0);
    }
}

/// Plan 0171 Phase 4 recheck: clicking `Record` or `Arm > 16.7 ms` clears pre-record frames,
/// bypasses `svet-editor`'s 1 Hz idle throttle while active, ignores an idle-sleep wake frame
/// (`wall_ms = 820 ms, main_ms = 4.6 ms, gpu_ms = 3.2 ms`) without false spikes or squished
/// timeline axis, and still freezes on a genuine `> 16.7 ms` hitch.
#[test]
fn profiler_record_and_arm_bypass_idle_throttle_clear_prerecord_and_ignore_wake_spike() {
    use svet_app::App;
    use svet_editor::app::{IDLE_HEARTBEAT, Layout};

    let surface = [1280, 800];
    let mut app = RollingSessionApp::new(true);
    for idx in 1..=5u64 {
        app.push_frame(RollingSessionApp::make_frame(idx, 950.0, 4.5, 3.0));
    }
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(app, layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);

    let mut t = 0.0;
    step_n(&mut editor, surface, &mut t, 3);
    assert!(editor.is_idle_throttled());
    assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

    // Clicking Record clears pre-record frames and bypasses 1 Hz idle throttle.
    let rec_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Record btn");
    click_at(&mut editor, surface, &mut t, rec_rect.center());
    step_n(&mut editor, surface, &mut t, 1);
    assert!(editor.model().profiler.recording);
    assert!(!editor.is_idle_throttled() && editor.idle_redraw_interval().is_none());
    assert!(
        editor
            .last_profiler_snapshot()
            .is_none_or(|s| s.frames.is_empty())
    );

    // Arm > 16.7 ms: unthrottled and ignores wake frame (wall 820 ms, CPU 4.6 ms, GPU 3.2 ms).
    assert_eq!(
        editor.send_profiler_control(ProfilerControl::ArmOverMs(16.7)),
        Ok(None)
    );
    assert!(editor.model().profiler.armed && !editor.is_idle_throttled());
    editor
        .app_mut()
        .push_frame(RollingSessionApp::make_frame(10, 820.0, 4.6, 3.2));
    step_n(&mut editor, surface, &mut t, 1);
    assert!(editor.model().profiler.armed && !editor.model().profiler.frozen);
    assert!(editor.model().profiler.abnormal.spike_indices.is_empty());
    let tl_ms = editor.model().profiler.timeline.total_ms();
    assert!(
        (4.0..=10.0).contains(&tl_ms),
        "expected active timeline scale, got {tl_ms:.2} ms"
    );

    // Genuine > 16.7 ms hitch still auto-freezes, and Stop/Freeze allows idle throttle again.
    editor
        .app_mut()
        .push_frame(RollingSessionApp::make_frame(11, 24.5, 19.2, 5.1));
    step_n(&mut editor, surface, &mut t, 1);
    assert!(editor.model().profiler.frozen && !editor.model().profiler.armed);
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 11);
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, vec![egui::Event::PointerGone]),
        surface,
        1.0 / 60.0,
    );
    step_n(&mut editor, surface, &mut t, 40);
    assert!(editor.is_idle_throttled());
}

/// Plan 0171 Phase 4 recheck: recording > 240 frames (320 frames from a rolling 240-frame host)
/// retains frame 0 (when `Record` was hit) through frame 319 deduplicated by index, lets the user
/// jump/scrub all the way back to frame 0, and bounds ancient CPU scopes at `SESSION_SCOPES_CAP`.
#[test]
fn profiler_record_accumulates_over_240_frames_and_navigates_back_to_record_start() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::SESSION_SCOPES_CAP;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(RollingSessionApp::new(false), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    for offset in 0..320u64 {
        editor
            .app_mut()
            .push_frame(RollingSessionApp::make_frame(100 + offset, 10.0, 4.2, 3.1));
        step_n(&mut editor, surface, &mut t, 1);
    }

    let stop_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Stop btn");
    click_at(&mut editor, surface, &mut t, stop_rect.center());
    let snap = editor.last_profiler_snapshot().expect("recorded snapshot");
    assert_eq!(snap.frames.len(), 320);
    assert_eq!((snap.frames[0].index, snap.frames[319].index), (100, 419));
    assert!(!snap.frames[319].scopes.is_empty());

    // Jump all the way back to frame 0 (when Record was hit) via <<, then back to 319 via >>.
    let start_btn = editor
        .model()
        .profiler
        .last_jump_start_rect
        .expect("<< btn");
    click_at(&mut editor, surface, &mut t, start_btn.center());
    assert_eq!(editor.model().profiler.selected_pos, Some(0));
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 100);
    assert_eq!(editor.model().profiler.graph_view.view_start, 0);
    assert!(editor.model().profiler.bar_center(0).is_some());

    let end_btn = editor.model().profiler.last_jump_end_rect.expect(">> btn");
    click_at(&mut editor, surface, &mut t, end_btn.center());
    assert_eq!(editor.model().profiler.selected_pos, Some(319));
    assert_eq!(editor.model().profiler.active_frame().unwrap().index, 419);
    assert_eq!(editor.model().profiler.graph_view.view_start, 320 - 240);

    // Scope memory cap trims ancient CPU scopes while preserving clocks and GPU passes.
    let extra: Vec<ProfilerFrame> = (0..(SESSION_SCOPES_CAP as u64 + 60))
        .map(|i| RollingSessionApp::make_frame(1000 + i, 10.0, 4.0, 3.0))
        .collect();
    editor.model_mut().profiler.start_recording();
    editor
        .model_mut()
        .profiler
        .ingest_snapshot(ProfilerSnapshot {
            frames: extra,
            threads: vec!["main".to_owned(), "gpu".to_owned()],
            frozen: false,
            armed_threshold_ms: None,
            cpu_scopes_built: true,
            ..Default::default()
        });
    let capped = editor.last_profiler_snapshot().unwrap();
    assert_eq!(capped.frames.len(), SESSION_SCOPES_CAP + 60);
    assert!(capped.frames[0].scopes.is_empty() && !capped.frames[0].gpu_passes.is_empty());
    assert!(!capped.frames.last().unwrap().scopes.is_empty());
}

struct PassTimingGateApp {
    want_pass_timings: bool,
    history: Vec<bool>,
    frozen: bool,
    armed: Option<f32>,
}

impl PassTimingGateApp {
    fn new() -> Self {
        Self {
            want_pass_timings: true,
            history: Vec::new(),
            frozen: false,
            armed: None,
        }
    }
}

impl svet_app::App for PassTimingGateApp {
    fn init(&mut self, _: &svet_app::Gpu) {}
    fn frame(
        &mut self,
        _: &svet_app::Gpu,
        _: &svet_app::Input,
        _: f32,
        _: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl InspectApp for PassTimingGateApp {
    fn inspect_line(
        &mut self,
        _: &mut svet_runtime::inspect::Session,
        _: &str,
        _: &mut Vec<String>,
    ) {
    }
    fn glance(&self, _: f32) -> Option<svet_runtime::inspect::Glance> {
        Some(svet_runtime::inspect::Glance {
            frame_ms: 16.6,
            main_ms: 2.1,
            bake_ms: None,
            gpu_ms: self.want_pass_timings.then_some(4.5),
        })
    }
    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 0))
    }
    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }
    fn notice(&self) -> Option<&str> {
        None
    }
    fn set_want_pass_timings(&mut self, want: bool) {
        self.want_pass_timings = want;
        self.history.push(want);
    }
    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        match cmd {
            ProfilerControl::Freeze => {
                self.frozen = true;
                self.armed = None;
            }
            ProfilerControl::ArmOverMs(ms) => {
                self.frozen = false;
                self.armed = Some(ms);
            }
            ProfilerControl::Disarm => self.armed = None,
            ProfilerControl::Resume | ProfilerControl::Clear => {
                self.frozen = false;
                self.armed = None;
            }
            ProfilerControl::ExportDump => return Ok(Some(PathBuf::from("trace.json"))),
        }
        Ok(None)
    }
}

/// Plan 0218 Phase 3: `svet-editor` keeps `want_pass_timings == false` (untimed coalesced
/// `ComputePass`es) while Timing HUD and `Profiler` capture are closed (including when the
/// `Profiler` dock tab is open and idle), and switches to per-pass timings on the very first
/// frame Timing HUD or `Profiler` capture (`Record` / `Arm`) opens.
#[test]
fn idle_editor_disables_pass_timings_and_enables_on_first_timing_hud_or_profiler_frame() {
    use svet_editor::app::Layout;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(PassTimingGateApp::new(), layout);
    editor.init_layout_for(surface);
    assert!(!editor.wants_pass_timings());
    assert!(!editor.app().want_pass_timings);

    let mut t = 0.0;
    step_n(&mut editor, surface, &mut t, 3);
    assert!(!editor.wants_pass_timings());
    assert!(!editor.app().want_pass_timings);

    // Opening the Profiler tab idle (not recording, not armed) keeps pass timings disabled.
    editor.set_profiler_active(true);
    step_n(&mut editor, surface, &mut t, 2);
    assert!(!editor.wants_pass_timings());
    assert!(!editor.app().want_pass_timings);

    // Clicking the Timing HUD viewport chip enables pass timings on that very first UI pass
    // (before `InspectApp::frame` runs in `Editor::frame`).
    let hud_pill = editor.timing_hud_pill_rect().expect("Timing HUD pill");
    click_at(&mut editor, surface, &mut t, hud_pill.center());
    assert!(editor.timing_hud_visible());
    assert!(
        editor.wants_pass_timings() && editor.app().want_pass_timings,
        "Timing HUD open must enable per-pass timings on frame 1"
    );

    // Closing Timing HUD immediately returns to untimed coalesced passes.
    let hud_pill = editor.timing_hud_pill_rect().expect("Timing HUD pill");
    click_at(&mut editor, surface, &mut t, hud_pill.center());
    assert!(!editor.timing_hud_visible());
    assert!(!editor.wants_pass_timings() && !editor.app().want_pass_timings);

    // Clicking Record in the Profiler tab enables per-pass timings on frame 1; Stop disables it.
    let rec_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Record btn");
    click_at(&mut editor, surface, &mut t, rec_rect.center());
    assert!(editor.model().profiler.recording);
    assert!(
        editor.wants_pass_timings() && editor.app().want_pass_timings,
        "Profiler Record must enable per-pass timings on frame 1"
    );

    let stop_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Stop btn");
    click_at(&mut editor, surface, &mut t, stop_rect.center());
    assert!(!editor.wants_pass_timings() && !editor.app().want_pass_timings);

    // Arming auto-freeze keeps per-pass timings active even if the Profiler tab is closed, until
    // disarmed.
    assert_eq!(
        editor.send_profiler_control(ProfilerControl::ArmOverMs(16.7)),
        Ok(None)
    );
    editor.set_profiler_active(false);
    step_n(&mut editor, surface, &mut t, 1);
    assert!(editor.wants_pass_timings() && editor.app().want_pass_timings);
    assert_eq!(
        editor.send_profiler_control(ProfilerControl::Disarm),
        Ok(None)
    );
    assert!(!editor.wants_pass_timings() && !editor.app().want_pass_timings);
}
