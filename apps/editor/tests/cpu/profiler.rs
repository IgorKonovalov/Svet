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
                        name: "frame".to_owned(),
                        cat: ScopeCategory::App,
                        start_ns: 0,
                        end_ns: 12_500_000,
                        depth: 0,
                    },
                    PuffinScope {
                        tid: 0,
                        name: "sync".to_owned(),
                        cat: ScopeCategory::Engine,
                        start_ns: 1_000_000,
                        end_ns: 3_000_000,
                        depth: 1,
                    },
                ],
            }],
            threads: vec!["main".to_owned()],
            frozen: self.frozen,
            armed_threshold_ms: self.armed,
            cpu_scopes_built: true,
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
            ProfilerControl::Resume => {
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

    for step in 0..10 {
        editor.step_ui_cpu(
            raw_input(surface, 1.0, step as f64 * 0.016, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "profiler_snapshot must not be called while closed and disarmed"
    );
    assert!(editor.last_profiler_snapshot().is_none());

    editor.set_profiler_active(true);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.2, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let active = editor
        .last_profiler_snapshot()
        .expect("snapshot populated while active");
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
    assert_eq!(f.scopes[1].name, "sync");

    assert_eq!(
        editor.send_profiler_control(ProfilerControl::Freeze),
        Ok(None)
    );
    let calls_at_freeze = calls.load(Ordering::Relaxed);
    assert!(editor.last_profiler_snapshot().is_some_and(|s| s.frozen));
    for step in 0..5 {
        editor.step_ui_cpu(
            raw_input(surface, 1.0, 0.3 + step as f64 * 0.016, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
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
    for step in 0..5 {
        editor.step_ui_cpu(
            raw_input(surface, 1.0, 0.5 + step as f64 * 0.016, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(calls.load(Ordering::Relaxed), calls_at_freeze);
    assert_eq!(
        editor.app().controls,
        [ProfilerControl::Freeze, ProfilerControl::Resume]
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
        name: name.to_owned(),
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
            .map(|s| (s.name.as_str(), s.depth))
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
        assert!(f.scopes.iter().any(|s| s.name == "gpu:egui"));
        assert!(f.scopes.iter().any(|s| s.name == gpu::BAKE_SPAN));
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
            ProfilerControl::Resume => {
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
        let scope = |tid, name: &str, cat, start_ms: i64, end_ms: i64, depth| PuffinScope {
            tid,
            name: name.to_owned(),
            cat,
            start_ns: start_ms * 1_000_000,
            end_ns: end_ms * 1_000_000,
            depth,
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
                scope(0, "frame", ScopeCategory::App, 0, 16, 0),
                scope(0, "sync", ScopeCategory::Engine, 1, 11, 1),
                scope(0, "upload_bricks", ScopeCategory::Engine, 2, 10, 2),
                scope(0, "raymarch", ScopeCategory::Engine, 11, 16, 1),
                // svet bake (tid 1): bake step 4 ms
                scope(1, "bake step", ScopeCategory::Engine, 0, 4, 0),
                // gpu (tid 2): gpu:march 6.5 ms, gpu:egui 0.5 ms
                PuffinScope {
                    tid: 2,
                    name: "gpu:march".to_owned(),
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 11_500_000,
                    depth: 0,
                },
                PuffinScope {
                    tid: 2,
                    name: "gpu:egui".to_owned(),
                    cat: ScopeCategory::Gpu,
                    start_ns: 11_500_000,
                    end_ns: 12_000_000,
                    depth: 0,
                },
                // gpu bake (tid 3): gpu:bake 1.2 ms
                PuffinScope {
                    tid: 3,
                    name: "gpu:bake".to_owned(),
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 6_200_000,
                    depth: 0,
                },
            ],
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
        .map(|s| s.track.clone())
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
