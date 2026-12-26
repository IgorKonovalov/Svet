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

/// Multi-track synthetic frame host (`Main`, `svet bake`, `gpu`, `gpu bake`) with nested CPU
/// scopes and real temp-directory `trace.json` + `tree.txt` export for Phase 3 UI tests.
struct DrilldownApp {
    snapshot: ProfilerSnapshot,
    export_dir: Option<PathBuf>,
    exported_paths: Vec<PathBuf>,
}

impl DrilldownApp {
    fn new(export_dir: Option<PathBuf>) -> Self {
        let scope = |tid, name: &str, loc: Option<&str>, cat, start_ms: i64, end_ms: i64, depth| {
            PuffinScope {
                tid,
                name: name.into(),
                location: loc.map(Into::into),
                cat,
                start_ns: start_ms * 1_000_000,
                end_ns: end_ms * 1_000_000,
                depth,
            }
        };
        let frame = ProfilerFrame {
            index: 180,
            start_ns: 0,
            end_ns: 16_000_000,
            wall_ms: 16.0,
            main_ms: 16.0,
            bake_ms: Some(4.0),
            gpu_passes: vec![
                GpuPassSample::new("march", 6.5),
                GpuPassSample::new("egui", 0.5),
            ],
            bake_gpu_ms: Some(1.2),
            allocs: Some(Allocs {
                count: 37,
                bytes: 8192,
            }),
            scopes: vec![
                // Main (tid 0): frame total 16 (self 1) -> sync total 10 (self 2) -> upload_bricks 8, raymarch 5
                scope(
                    0,
                    "frame",
                    Some("apps/flythrough/src/run/frame.rs:10"),
                    ScopeCategory::App,
                    0,
                    16,
                    0,
                ),
                scope(
                    0,
                    "sync",
                    Some("crates/svet-render/src/sync.rs:55"),
                    ScopeCategory::Engine,
                    1,
                    11,
                    1,
                ),
                scope(
                    0,
                    "upload_bricks",
                    Some("crates/svet-render/src/upload.rs:142"),
                    ScopeCategory::Engine,
                    2,
                    10,
                    2,
                ),
                scope(
                    0,
                    "raymarch",
                    Some("crates/svet-render/src/march.rs:77"),
                    ScopeCategory::Engine,
                    11,
                    16,
                    1,
                ),
                // svet bake (tid 1): bake step 4 ms
                scope(
                    1,
                    "bake step",
                    Some("crates/svet-render/src/bake.rs:31"),
                    ScopeCategory::Engine,
                    0,
                    4,
                    0,
                ),
                // gpu (tid 2): gpu:march 6.5 ms, gpu:egui 0.5 ms
                PuffinScope {
                    tid: 2,
                    name: "gpu:march".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 11_500_000,
                    depth: 0,
                },
                PuffinScope {
                    tid: 2,
                    name: "gpu:egui".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 11_500_000,
                    end_ns: 12_000_000,
                    depth: 0,
                },
                // gpu bake (tid 3): gpu:bake 1.2 ms
                PuffinScope {
                    tid: 3,
                    name: "gpu:bake".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 6_200_000,
                    depth: 0,
                },
            ],
            pose: None,
        };
        Self {
            snapshot: ProfilerSnapshot {
                frames: vec![frame],
                threads: vec![
                    "main".to_owned(),
                    "svet bake".to_owned(),
                    "gpu".to_owned(),
                    "gpu bake".to_owned(),
                ],
                frozen: true,
                armed_threshold_ms: None,
                cpu_scopes_built: true,
                ..Default::default()
            },
            export_dir,
            exported_paths: Vec::new(),
        }
    }
}

impl svet_app::App for DrilldownApp {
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

impl InspectApp for DrilldownApp {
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
        Some((true, 180))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn profiler_snapshot(&self, _egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        Some(self.snapshot.clone())
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        use svet_runtime::profiler::{PuffinDump, PuffinFrame};
        match cmd {
            ProfilerControl::ExportDump => {
                let dir = self
                    .export_dir
                    .clone()
                    .ok_or_else(|| "no export dir configured".to_owned())?;
                let dump = PuffinDump {
                    frames: self
                        .snapshot
                        .frames
                        .iter()
                        .map(|f| PuffinFrame {
                            index: f.index,
                            start_ns: f.start_ns,
                            end_ns: f.end_ns,
                            scopes: f.scopes.clone(),
                            allocs: f.allocs,
                        })
                        .collect(),
                    threads: self.snapshot.threads.clone(),
                };
                let trace_path = dump.write_trace(&dir).map_err(|e| e.to_string())?;
                let tree = svet_editor::ui::profiler::table::format_tree_text(
                    &self.snapshot.frames[0],
                    &self.snapshot.threads,
                );
                std::fs::write(dir.join("tree.txt"), tree).map_err(|e| e.to_string())?;
                self.exported_paths.push(trace_path.clone());
                Ok(Some(trace_path))
            }
            _ => Ok(None),
        }
    }
}

/// Plan 0171 Phase 3: sorting the scope tree by `Self ms` ranks the hottest scopes first in both
/// hierarchical (roots + siblings) and flat hot-list modes, and collapsing a parent hides its
/// children.
#[test]
fn profiler_tab_sort_scope_tree_by_self_ms_ranks_hottest_first() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::{ScopeKey, SortColumn, TableMode};

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    // Default Hierarchy sort is Total ms descending: frame (16.0) -> sync (10.0) -> upload_bricks (8.0) -> raymarch (5.0).
    let default_names: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        default_names,
        [
            "frame",
            "sync",
            "upload_bricks",
            "raymarch",
            "gpu:march",
            "bake step",
            "gpu:bake",
            "gpu:egui",
        ]
    );
    assert_eq!(
        editor.model().profiler.table.last_visible_rows[0].allocs,
        Some(37)
    );

    // Click the "Self ms" column header in the scope table.
    let self_hdr = editor
        .model()
        .profiler
        .table
        .header_rect(SortColumn::SelfMs)
        .expect("Self ms column header painted");
    click_at(&mut editor, surface, &mut t, self_hdr.center());
    assert_eq!(editor.model().profiler.table.sort_col, SortColumn::SelfMs);
    assert!(editor.model().profiler.table.sort_desc);

    // Hierarchy mode sorted by Self ms descending:
    // roots: gpu:march (6.5) > bake step (4.0) > gpu:bake (1.2) > frame (1.0) > gpu:egui (0.5);
    // under frame: raymarch (5.0 self) ranks ahead of sync (2.0 self) -> upload_bricks (8.0 self).
    let hierarchy_self: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        hierarchy_self,
        [
            "gpu:march",
            "bake step",
            "gpu:bake",
            "frame",
            "raymarch",
            "sync",
            "upload_bricks",
            "gpu:egui",
        ]
    );

    // Collapsing "frame" hides its children ("raymarch", "sync", "upload_bricks").
    editor
        .model_mut()
        .profiler
        .table
        .collapsed
        .insert(ScopeKey {
            tid: 0,
            path: vec!["frame".to_owned()],
        });
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let collapsed_names: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        collapsed_names,
        ["gpu:march", "bake step", "gpu:bake", "frame", "gpu:egui"]
    );

    // Flat hot-list sorted by Self ms descending ranks the globally hottest scope
    // (`upload_bricks`, 8.0 ms self) strictly first at row 0.
    editor.model_mut().profiler.table.mode = TableMode::FlatList;
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let flat_self: Vec<(String, f32)> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| (r.name.clone(), r.self_ms))
        .collect();
    assert_eq!(flat_self[0].0, "upload_bricks");
    assert!((flat_self[0].1 - 8.0).abs() < 1e-4);
    for pair in flat_self.windows(2) {
        assert!(
            pair[0].1 >= pair[1].1,
            "Self ms must be descending: {:?}",
            flat_self
        );
    }
}

/// Plan 0171 Phase 3: clicking a span in the multi-track mini-timeline (`Main`, `svet bake`,
/// `gpu`, `gpu bake`) auto-expands ancestors and highlights the matching row in the scope table;
/// pan/zoom clamps cleanly inside `[0.0, 1.0]`.
#[test]
fn profiler_tab_timeline_span_click_highlights_scope_table_row_and_pan_zoom() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::ScopeKey;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    // Collapse "frame" before clicking a nested span in the timeline to prove auto-expansion.
    editor
        .model_mut()
        .profiler
        .table
        .collapsed
        .insert(ScopeKey {
            tid: 0,
            path: vec!["frame".to_owned()],
        });

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    // Verify spans from all 4 canonical tracks were painted.
    let painted_tracks: std::collections::BTreeSet<String> = editor
        .model()
        .profiler
        .timeline
        .last_spans
        .iter()
        .map(|s| s.track.to_string())
        .collect();
    assert_eq!(
        painted_tracks,
        ["Main", "gpu", "gpu bake", "svet bake"]
            .into_iter()
            .map(String::from)
            .collect()
    );

    // Click the nested "upload_bricks" span in the mini-timeline.
    let span_rect = editor
        .model()
        .profiler
        .timeline
        .span_rect_by_name("upload_bricks")
        .expect("upload_bricks span painted in timeline");
    click_at(&mut editor, surface, &mut t, span_rect.center());
    // Step one more frame so the scope table paints with expanded ancestors and highlight.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let want_key = ScopeKey {
        tid: 0,
        path: vec![
            "frame".to_owned(),
            "sync".to_owned(),
            "upload_bricks".to_owned(),
        ],
    };
    assert_eq!(
        editor.model().profiler.selected_scope,
        Some(want_key.clone())
    );
    let highlighted: Vec<&str> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .filter(|r| r.highlighted)
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(highlighted, ["upload_bricks"]);

    // Reverse sync: clicking "bake step" in the scope table updates selected_scope.
    let bake_row_rect = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .find(|r| r.name == "bake step")
        .expect("bake step row painted")
        .rect;
    click_at(&mut editor, surface, &mut t, bake_row_rect.center());
    assert_eq!(
        editor.model().profiler.selected_scope,
        Some(ScopeKey {
            tid: 1,
            path: vec!["bake step".to_owned()],
        })
    );

    // Pan and zoom state invariants.
    let tl = &mut editor.model_mut().profiler.timeline;
    tl.zoom_around(2.0, 0.5);
    assert!((tl.view_start - 0.25).abs() < 1e-4 && (tl.view_end - 0.75).abs() < 1e-4);
    tl.pan_by(-0.5);
    assert!((tl.view_start - 0.5).abs() < 1e-4 && (tl.view_end - 1.0).abs() < 1e-4);
    tl.reset();
    assert_eq!((tl.view_start, tl.view_end), (0.0, 1.0));
}

/// Plan 0171 Phase 3: clicking `Export trace.json` writes valid parseable Chrome Trace JSON
/// (`trace.json`) + `tree.txt` to disk and updates visible status feedback with the path.
#[test]
fn profiler_tab_export_trace_json_writes_valid_chrome_trace_and_tree() {
    use svet_editor::app::Layout;

    let dir =
        std::env::temp_dir().join(format!("svet-profiler-export-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(Some(dir.clone())), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let export_rect = editor
        .model()
        .profiler
        .last_export_button_rect
        .expect("Export trace.json button painted");
    click_at(&mut editor, surface, &mut t, export_rect.center());

    let trace_path = dir.join("trace.json");
    let tree_path = dir.join("tree.txt");
    assert!(trace_path.is_file(), "trace.json must be written");
    assert!(tree_path.is_file(), "tree.txt must be written");

    let status = editor
        .model()
        .profiler
        .last_export_status
        .as_deref()
        .expect("export status feedback shown");
    assert!(
        status.starts_with("exported ") && status.contains(&dir.display().to_string()),
        "expected status naming exported path, got: {status}"
    );

    let trace_json = std::fs::read_to_string(&trace_path).expect("reads trace.json");
    assert!(trace_json.trim_start().starts_with('['));
    assert!(trace_json.trim_end().ends_with(']'));
    assert!(trace_json.contains("\"ph\":\"M\""));
    assert!(trace_json.contains("\"ph\":\"X\""));
    assert!(trace_json.contains("\"upload_bricks\""));
    assert!(trace_json.contains("\"gpu:march\""));
    #[cfg(feature = "flythrough")]
    {
        let parsed = flythrough::report::json::parse(&trace_json)
            .expect("trace.json must parse as valid Chrome Trace JSON");
        let events = parsed.as_array().expect("root JSON value must be an array");
        assert!(
            events.len() >= 12,
            "expected 4 thread metadata + 8 scope events, got {}",
            events.len()
        );
        assert!(events.iter().any(|e| {
            e.get("name")
                == Some(&flythrough::report::json::Value::Str(
                    "upload_bricks".into(),
                ))
                && e.get("ph") == Some(&flythrough::report::json::Value::Str("X".into()))
                && e.get("dur")
                    .and_then(flythrough::report::json::Value::as_f64)
                    .is_some_and(|d| (d - 8000.0).abs() < 1e-2)
        }));
    }

    let tree_txt = std::fs::read_to_string(&tree_path).expect("reads tree.txt");
    assert!(tree_txt.contains("upload_bricks"));
    assert!(tree_txt.contains("gpu:march"));
    assert!(tree_txt.contains("hot list by self_ms:"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan 0171 Phase 4 UX: opening the `Profiler` tab starts idle (`0` snapshot polls), clicking
/// `Record` starts live capture, and clicking `Stop` freezes the ring with `0` further polls.
#[test]
fn profiler_tab_idle_by_default_record_and_stop_transitions() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingProfilerApp {
        snapshot_calls: Arc::clone(&calls),
        controls: Vec::new(),
        frozen: false,
        armed: None,
    });
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);

    let mut t = 0.0;
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert!(!editor.model().profiler.recording);
    assert!(!editor.model().profiler.frozen);
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    // Click the toolbar "Record" button.
    let rec_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Record button painted");
    click_at(&mut editor, surface, &mut t, rec_rect.center());
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.model().profiler.recording);
    assert!(!editor.model().profiler.frozen);
    assert!(calls.load(Ordering::Relaxed) >= 1);
    assert!(editor.last_profiler_snapshot().is_some());

    // Click the toolbar "Stop" button: stops recording, freezes host, zero further polls.
    let stop_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Stop button painted");
    click_at(&mut editor, surface, &mut t, stop_rect.center());
    assert!(!editor.model().profiler.recording);
    assert!(editor.model().profiler.frozen);
    assert!(editor.app().frozen);
    let calls_after_stop = calls.load(Ordering::Relaxed);
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        calls_after_stop,
        "stopped capture must perform zero snapshot polls"
    );
}

/// Plan 0171 Phase 4 UX: automatic abnormal-frame flagging detects both wall-time hitches and
/// allocation spikes, and `Prev Spike` / `Next Spike` buttons jump deterministically across them.
#[test]
fn profiler_tab_abnormal_frame_detection_and_spike_navigation() {
    use svet_editor::ui::profiler::{FrameAnomaly, detect_abnormal_frames};

    let mut app = SyntheticRingApp::spike_at_180(true);
    // Add a wall-only spike at 60, an alloc-only spike at 120, and an alloc spike on 180 too.
    app.frames[60].wall_ms = 24.5;
    app.frames[60].end_ns = 24_500_000;
    app.frames[120].allocs = Some(Allocs {
        count: 5000,
        bytes: 200_000,
    });
    app.frames[180].allocs = Some(Allocs {
        count: 8000,
        bytes: 320_000,
    });

    let summary = detect_abnormal_frames(&app.frames);
    assert_eq!(summary.spike_indices, [60, 120, 180]);
    assert_eq!(
        summary.flags[60],
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: false
        }
    );
    assert_eq!(
        summary.flags[120],
        FrameAnomaly {
            wall_spike: false,
            alloc_spike: true
        }
    );
    assert_eq!(
        summary.flags[180],
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: true
        }
    );
    assert!(!summary.flags[10].is_abnormal());

    let surface = [1280, 720];
    let mut editor = Editor::new(app);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);
    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor.model().profiler.abnormal.spike_indices,
        [60, 120, 180]
    );

    // Click Prev Spike from live tail (pos 239): freezes and jumps to 180 -> 120 -> 60 -> wraps 180.
    for want in [180usize, 120, 60, 180] {
        let prev = editor
            .model()
            .profiler
            .last_prev_spike_rect
            .expect("Prev Spike button painted");
        click_at(&mut editor, surface, &mut t, prev.center());
        assert!(editor.model().profiler.frozen);
        assert!(!editor.model().profiler.recording);
        assert_eq!(editor.model().profiler.selected_pos, Some(want));
    }

    // Click Next Spike from 180: wraps to 60 -> 120 -> 180.
    for want in [60usize, 120, 180] {
        let next = editor
            .model()
            .profiler
            .last_next_spike_rect
            .expect("Next Spike button painted");
        click_at(&mut editor, surface, &mut t, next.center());
        assert_eq!(editor.model().profiler.selected_pos, Some(want));
    }
}

/// Plan 0171 Phase 4 UX: dragging the vertical splitter between Timeline and Scope Table resizes
/// both panes with clamping and persists across frames; double-clicking resets to default.
#[test]
fn profiler_tab_draggable_splitter_clamping_and_persistence() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::{DEFAULT_SPLIT_FRACTION, MIN_PANE_WIDTH};

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let initial_frac = editor.model().profiler.split_fraction;
    assert!((initial_frac - DEFAULT_SPLIT_FRACTION).abs() < 1e-4);

    let splitter = editor
        .model()
        .profiler
        .last_splitter_rect
        .expect("splitter rect painted");
    let start = splitter.center();
    let target = egui::pos2(start.x + 120.0, start.y);

    for events in [
        vec![egui::Event::PointerMoved(start)],
        vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerMoved(target)],
        vec![egui::Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, events), surface, 1.0 / 60.0);
    }

    let moved_frac = editor.model().profiler.split_fraction;
    assert!(
        moved_frac > initial_frac + 0.08,
        "dragging splitter right must widen left pane ({initial_frac} -> {moved_frac})"
    );

    // Persists across subsequent frames.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!((editor.model().profiler.split_fraction - moved_frac).abs() < 1e-5);

    // Extreme values clamp cleanly to MIN_PANE_WIDTH on both sides.
    editor.model_mut().profiler.split_fraction = 0.01;
    let (l_min, r_max) = editor.model().profiler.clamped_pane_widths(1000.0);
    assert!(l_min >= MIN_PANE_WIDTH && r_max >= MIN_PANE_WIDTH);
    editor.model_mut().profiler.split_fraction = 0.99;
    let (l_max, r_min) = editor.model().profiler.clamped_pane_widths(1000.0);
    assert!(l_max >= MIN_PANE_WIDTH && r_min >= MIN_PANE_WIDTH);
}

fn wheel_event(delta_y: f32, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, delta_y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers,
    }]
}

/// Plan 0171 Phase 4 UX: `Ctrl+Wheel` zooms anchored at the mouse cursor timestamp, plain wheel
/// leaves horizontal zoom untouched (for vertical track scrolling), `Shift+Wheel` / `W,A,S,D` /
/// `0` navigate cleanly, and double-clicking a span fits it with padding.
#[test]
fn profiler_tab_timeline_cursor_anchored_ctrl_wheel_zoom_pan_fit_and_reset() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::TIMELINE_SHORTCUT_HINT;

    assert!(TIMELINE_SHORTCUT_HINT.contains("Ctrl+Wheel"));
    assert!(TIMELINE_SHORTCUT_HINT.contains("Dbl-click"));

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let plot = editor
        .model()
        .profiler
        .timeline
        .last_plot_rect
        .expect("timeline plot rect painted");

    // Hover at 25% across the timeline plot.
    let anchor = 0.25f32;
    let hover = egui::pos2(plot.min.x + anchor * plot.width(), plot.center().y);
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, vec![egui::Event::PointerMoved(hover)]),
        surface,
        1.0 / 60.0,
    );

    // 1. Plain mouse wheel (no Ctrl/Shift) must NOT change horizontal zoom/pan.
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(2.0, egui::Modifiers::NONE)),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        (
            editor.model().profiler.timeline.view_start,
            editor.model().profiler.timeline.view_end
        ),
        (0.0, 1.0),
        "plain mouse wheel must leave horizontal timeline zoom unchanged"
    );

    // 2. Ctrl + mouse wheel zooms in while keeping timestamp under cursor (`anchor = 0.25`) fixed.
    let ts_before = {
        let tl = &editor.model().profiler.timeline;
        tl.view_start + anchor * (tl.view_end - tl.view_start)
    };
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(3.0, egui::Modifiers::CTRL)),
        surface,
        1.0 / 60.0,
    );
    let (v0, v1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        (v1 - v0) < 0.9,
        "Ctrl+Wheel must zoom in (view={v0:.4}..{v1:.4})"
    );
    let ts_after = v0 + anchor * (v1 - v0);
    assert!(
        (ts_after - ts_before).abs() < 1e-3,
        "timestamp under cursor must stay fixed during Ctrl+Wheel zoom ({ts_before:.4} vs {ts_after:.4})"
    );

    // 3. Shift + mouse wheel pans horizontally while preserving visible span.
    let span_before_pan = v1 - v0;
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(-2.0, egui::Modifiers::SHIFT)),
        surface,
        1.0 / 60.0,
    );
    let (p0, p1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        (p0 - v0).abs() > 1e-3,
        "Shift+Wheel must pan horizontally ({v0:.4} -> {p0:.4})"
    );
    assert!(((p1 - p0) - span_before_pan).abs() < 1e-3);

    // 4. Key `0` resets zoom back to full frame `[0.0, 1.0]`.
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            t,
            vec![egui::Event::Key {
                key: egui::Key::Num0,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        (
            editor.model().profiler.timeline.view_start,
            editor.model().profiler.timeline.view_end
        ),
        (0.0, 1.0)
    );

    // 5. Double-clicking "upload_bricks" (2..10 ms of 16 ms = 0.125..0.625) fits it with padding.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let span_rect = editor
        .model()
        .profiler
        .timeline
        .span_rect_by_name("upload_bricks")
        .expect("upload_bricks painted");
    click_at(&mut editor, surface, &mut t, span_rect.center());
    click_at(&mut editor, surface, &mut t, span_rect.center());
    let (f0, f1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        f0 > 0.05 && f0 <= 0.125 && (0.625..0.72).contains(&f1),
        "double-click must zoom-fit upload_bricks (0.125..0.625) with slight padding, got {f0:.3}..{f1:.3}"
    );
}

/// Plan 0171 Phase 4 UX: scope table rows carry puffin `file:line` source locations and
/// `% Parent`, and clicking the inline Copy button copies the scope name with toolbar feedback.
#[test]
fn profiler_tab_scope_location_metadata_and_copy_name_action() {
    use svet_editor::app::Layout;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let row = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .find(|r| r.name == "upload_bricks")
        .expect("upload_bricks row painted")
        .clone();
    assert_eq!(
        row.location.as_deref(),
        Some("crates/svet-render/src/upload.rs:142")
    );
    // upload_bricks is 8 ms inside 10 ms parent `sync` -> 80.0% parent.
    assert!(
        row.pct_parent.is_some_and(|p| (p - 80.0).abs() < 1e-2),
        "expected ~80% parent, got {:?}",
        row.pct_parent
    );

    // Click the inline [cp] button on upload_bricks.
    click_at(&mut editor, surface, &mut t, row.copy_rect.center());
    assert_eq!(
        editor.model().profiler.last_copied_text.as_deref(),
        Some("upload_bricks")
    );
    assert_eq!(
        editor.model().profiler.last_copy_status.as_deref(),
        Some("Copied \"upload_bricks\"")
    );
}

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
