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
