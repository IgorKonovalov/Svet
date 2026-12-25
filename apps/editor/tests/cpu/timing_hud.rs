//! CPU-only integration tests for `CpuStages`, `InspectApp::latest_timing`, fixed-width tabular
//! timing readouts, and the floating collapsible Timing HUD (Plan 0186).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use svet_editor::app::{Editor, InspectApp};
use svet_editor::chrome::glance_words;
use svet_editor::ui::profiler::table::format_scope_numbers;
use svet_runtime::inspect::Glance;
use svet_runtime::profiler::{CpuStages, GpuPassSample, TimingSample};

fn raw_input(screen_px: [u32; 2], time: f64, events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen_px[0] as f32, screen_px[1] as f32),
        )),
        time: Some(time),
        events,
        ..Default::default()
    }
}

struct CountingTimingApp {
    timing_calls: Arc<AtomicUsize>,
    sample: TimingSample,
}

impl svet_app::App for CountingTimingApp {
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

impl InspectApp for CountingTimingApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        _line: &str,
        _out: &mut Vec<String>,
    ) {
    }

    fn glance(&self, _dt: f32) -> Option<Glance> {
        Some(Glance {
            frame_ms: self.sample.wall_ms,
            main_ms: self.sample.main_ms,
            bake_ms: self.sample.bake_ms,
            gpu_ms: Some(self.sample.gpu_total_ms()),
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

    fn latest_timing(&self, egui_gpu_ms: Option<f32>) -> Option<TimingSample> {
        self.timing_calls.fetch_add(1, Ordering::Relaxed);
        let mut s = self.sample.clone();
        if let Some(ms) = egui_gpu_ms {
            s.gpu_passes.push(GpuPassSample::new("egui", ms));
        }
        Some(s)
    }
}

/// Plan 0186 Phase 1: `InspectApp::latest_timing` receives `0` calls while the Timing HUD is
/// hidden (default).
#[test]
fn latest_timing_zero_calls_when_hud_hidden() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingTimingApp {
        timing_calls: Arc::clone(&calls),
        sample: TimingSample {
            index: 1,
            wall_ms: 16.0,
            main_ms: 3.5,
            bake_ms: Some(0.8),
            cpu: CpuStages {
                update_ms: 0.2,
                poll_ms: 0.3,
                events_ms: 0.1,
                sync_ms: 0.4,
                bake_queue_ms: 0.5,
                prepare_ms: 0.6,
                encode_ms: 0.9,
                submit_ms: 0.3,
                after_ms: 0.2,
                waiting_ms: 12.5,
            },
            gpu_passes: vec![GpuPassSample::new("hit", 4.0)],
            bake_gpu_ms: Some(0.3),
        },
    });
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    for i in 0..10u32 {
        editor.step_ui_cpu(
            raw_input(surface, f64::from(i) * 0.016, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "latest_timing must not be polled while the Timing HUD is hidden"
    );
}

/// Plan 0186 Phase 1: `ClockRing::push` performs zero heap reallocations across multiple ring
/// wraps, preserves every `CpuStages` field (`waiting_ms = (wall_ms - main_ms).max(0.0)`), and
/// `ClockRing::latest_timing` returns exact `CpuStages` + `FRAME_PASSES` + `"egui"` ms in
/// default builds without `--features profiler` or `flight-trace`.
#[cfg(feature = "flythrough")]
#[test]
fn clock_ring_zero_alloc_push_and_exact_latest_timing() {
    use flythrough::profiler::{ClockRing, ClockSample, RING, gpu};
    use svet_render::FRAME_PASSES;

    // `ClockSample` and `CpuStages` are plain `Copy` value types with no drop/heap ownership.
    assert!(!std::mem::needs_drop::<ClockSample>());
    assert!(!std::mem::needs_drop::<CpuStages>());

    let mut ring = ClockRing::new();
    assert!(ring.latest_timing(Some(0.35)).is_none());
    let cap_before = ring.capacity();
    assert!(cap_before >= RING);

    let mut gpu_ms = [0.0f32; gpu::PASSES];
    for (i, slot) in gpu_ms.iter_mut().enumerate() {
        *slot = 0.05 + i as f32 * 0.025;
    }

    for frame in 0..(RING as u64 * 3 + 7) {
        let wall_ms = if frame % 2 == 0 { 16.6 } else { 2.0 };
        let main_ms = 4.25;
        let cpu = CpuStages {
            update_ms: 0.15,
            poll_ms: 0.25,
            events_ms: 0.10,
            sync_ms: 0.55,
            bake_queue_ms: 0.65,
            prepare_ms: 0.80,
            encode_ms: 1.15,
            submit_ms: 0.35,
            after_ms: 0.25,
            waiting_ms: 0.0,
        }
        .with_waiting(wall_ms, main_ms);
        let expected_wait = (wall_ms - main_ms).max(0.0);
        assert!((cpu.waiting_ms - expected_wait).abs() < 1e-6);

        ring.push(ClockSample {
            index: frame,
            wall_ms,
            main_ms,
            bake_ms: Some(0.9),
            cpu,
            gpu_ms: Some(gpu_ms),
            bake_gpu_ms: Some(0.45),
        });
        assert_eq!(
            ring.capacity(),
            cap_before,
            "ClockRing::push must never reallocate its pre-allocated ring buffer"
        );
    }

    // Even when the Profiler dock ring is paused, `latest_timing` still reads the newest pushed
    // live frame with exact `CpuStages` and all `FRAME_PASSES` + `"egui"`.
    ring.pause(true);
    let last_cpu = CpuStages {
        update_ms: 0.12,
        poll_ms: 0.22,
        events_ms: 0.08,
        sync_ms: 0.48,
        bake_queue_ms: 0.52,
        prepare_ms: 0.71,
        encode_ms: 1.05,
        submit_ms: 0.31,
        after_ms: 0.19,
        waiting_ms: 0.0,
    }
    .with_waiting(16.667, 3.68);
    ring.push(ClockSample {
        index: 999,
        wall_ms: 16.667,
        main_ms: 3.68,
        bake_ms: Some(1.15),
        cpu: last_cpu,
        gpu_ms: Some(gpu_ms),
        bake_gpu_ms: Some(0.62),
    });
    assert_eq!(ring.capacity(), cap_before);

    let timing = ring.latest_timing(Some(0.37)).expect("latest timing");
    assert_eq!(timing.index, 999);
    assert!((timing.wall_ms - 16.667).abs() < 1e-5);
    assert!((timing.main_ms - 3.68).abs() < 1e-5);
    assert_eq!(timing.bake_ms, Some(1.15));
    assert_eq!(timing.bake_gpu_ms, Some(0.62));
    assert_eq!(timing.cpu, last_cpu);
    assert!((timing.cpu.waiting_ms - (16.667 - 3.68)).abs() < 1e-5);
    assert_eq!(timing.gpu_passes.len(), FRAME_PASSES.len() + 1);
    for (i, (&name, &ms)) in FRAME_PASSES.iter().zip(&gpu_ms).enumerate() {
        assert_eq!(timing.gpu_passes[i].name.as_ref(), name);
        assert!((timing.gpu_passes[i].ms - ms).abs() < 1e-6);
    }
    assert_eq!(timing.gpu_pass_ms("egui"), Some(0.37));

    // Default `Flythrough` CPU run exposes `InspectApp::latest_timing` without profiler/flight-trace.
    let args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("--level parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    fly.start_cpu_run().expect("cpu run starts");
    assert!(InspectApp::latest_timing(&fly, Some(0.37)).is_none());
}

/// Plan 0186 Phase 1: `Meter::write`, `glance_words`, and `Profiler` table numeric cells emit
/// fixed-width right-aligned tabular strings across `0..999` fps and `0.1..999.9` ms.
#[test]
fn tabular_readouts_are_fixed_width_across_digit_boundaries() {
    let glance_cases = [
        (
            Glance {
                frame_ms: 0.0,
                main_ms: 0.1,
                bake_ms: None,
                gpu_ms: None,
            },
            "  0 fps | CPU   0.1 | Bake     - | GPU     - ms",
        ),
        (
            Glance {
                frame_ms: 1000.0 / 9.0,
                main_ms: 9.9,
                bake_ms: Some(0.1),
                gpu_ms: Some(9.9),
            },
            "  9 fps | CPU   9.9 | Bake   0.1 | GPU   9.9 ms",
        ),
        (
            Glance {
                frame_ms: 1000.0 / 60.0,
                main_ms: 10.0,
                bake_ms: Some(12.3),
                gpu_ms: Some(14.5),
            },
            " 60 fps | CPU  10.0 | Bake  12.3 | GPU  14.5 ms",
        ),
        (
            Glance {
                frame_ms: 1000.0 / 120.0,
                main_ms: 99.9,
                bake_ms: Some(99.9),
                gpu_ms: Some(99.9),
            },
            "120 fps | CPU  99.9 | Bake  99.9 | GPU  99.9 ms",
        ),
        (
            Glance {
                frame_ms: 1000.0 / 999.0,
                main_ms: 999.9,
                bake_ms: Some(999.9),
                gpu_ms: Some(999.9),
            },
            "999 fps | CPU 999.9 | Bake 999.9 | GPU 999.9 ms",
        ),
    ];
    let first_len = glance_words(&glance_cases[0].0).len();
    for (g, want) in glance_cases {
        let got = glance_words(&g);
        assert_eq!(got, want);
        assert_eq!(got.len(), first_len);
    }

    // Profiler table numeric cells hold constant character widths across digit boundaries.
    let a = format_scope_numbers(0.1, 0.1, 0.5, 1, None);
    let b = format_scope_numbers(9.95, 9.95, 9.9, 99, Some(7));
    let c = format_scope_numbers(999.99, 999.99, 100.0, 99999, Some(999999));
    assert_eq!(a, ["  0.10", "  0.10", "  0.5%", "    1", "     -"]);
    assert_eq!(b, ["  9.95", "  9.95", "  9.9%", "   99", "     7"]);
    assert_eq!(c, ["999.99", "999.99", "100.0%", "99999", "999999"]);
    for col in 0..5 {
        assert_eq!(a[col].len(), b[col].len());
        assert_eq!(b[col].len(), c[col].len());
    }

    #[cfg(feature = "flythrough")]
    {
        use flythrough::hud::fps_meter::Meter;
        let mut out = String::new();
        let mut expected_len = None;
        for fps in [0.0, 1.0, 9.0, 10.0, 99.0, 100.0, 999.0] {
            for max_ms in [0.1, 9.9, 10.0, 99.9, 100.0, 999.9] {
                Meter {
                    fps,
                    max_ms,
                    avg_fps: fps,
                }
                .write(&mut out);
                let len = *expected_len.get_or_insert(out.len());
                assert_eq!(
                    out.len(),
                    len,
                    "width shifted for fps={fps} max_ms={max_ms}: {out:?}"
                );
                assert_eq!(out.find("fps"), Some(4));
                assert_eq!(out.find("max"), Some(9));
                assert_eq!(out.find("ms"), Some(19));
                assert_eq!(out.find("avg"), Some(23));
            }
        }
    }
}
