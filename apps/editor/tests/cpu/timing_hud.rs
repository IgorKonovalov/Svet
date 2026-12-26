//! CPU-only integration tests for `CpuStages`, `InspectApp::latest_timing`, fixed-width tabular
//! timing readouts, and the floating collapsible Timing HUD (Plan 0186).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use svet_app::winit::event::{ElementState, MouseButton};
use svet_editor::app::{Editor, InspectApp, ViewportEvent};
use svet_editor::chrome::{ViewInput, glance_words};
use svet_editor::ui::profiler::table::format_scope_numbers;
use svet_editor::ui::timing_hud::{CpuGroup, GpuGroup, TIMING_HUD_CAPACITY, classify_gpu_pass};
use svet_render::FRAME_PASSES;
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

struct TimingPlacementHost {
    active_placement: bool,
    state_gen: u64,
}

impl svet_runtime::inspect::Host for TimingPlacementHost {
    fn hello(&self) -> svet_runtime::inspect::Hello {
        svet_runtime::inspect::Hello {
            app: "mock",
            label: "mock",
            version: "0.1.0",
            pages: &[],
        }
    }

    fn state_generation(&self) -> u64 {
        self.state_gen
    }

    fn tree(&mut self, out: &mut Vec<String>) {
        let choice = if self.active_placement {
            "demo"
        } else {
            "none"
        };
        out.push(format!(
            "entry\tstructures\tchoose a structure\taction\tchoose a structure: {choice}\t-\t-\t-\tnone|demo"
        ));
    }
}

struct CountingTimingApp {
    timing_calls: Arc<AtomicUsize>,
    next_index: Arc<AtomicU64>,
    sample: TimingSample,
    settled: bool,
    host: TimingPlacementHost,
}

impl CountingTimingApp {
    fn new(
        timing_calls: Arc<AtomicUsize>,
        next_index: Arc<AtomicU64>,
        sample: TimingSample,
        settled: bool,
    ) -> Self {
        Self {
            timing_calls,
            next_index,
            sample,
            settled,
            host: TimingPlacementHost {
                active_placement: false,
                state_gen: 1,
            },
        }
    }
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
        session: &mut svet_runtime::inspect::Session,
        line: &str,
        out: &mut Vec<String>,
    ) {
        session.handle(line, &mut self.host, out);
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

    fn is_settled(&self) -> bool {
        self.settled
    }

    fn roles(&self) -> svet_runtime::inspect::Roles {
        svet_runtime::inspect::Roles {
            placement: &[("choose a structure", &[])],
            ..svet_runtime::inspect::Roles::default()
        }
    }

    fn state_generation(&self) -> u64 {
        self.host.state_gen
    }

    fn latest_timing(&self, egui_gpu_ms: Option<f32>) -> Option<TimingSample> {
        self.timing_calls.fetch_add(1, Ordering::Relaxed);
        let idx = self.next_index.fetch_add(1, Ordering::Relaxed);
        let mut s = self.sample.clone();
        s.index = idx;
        if let Some(ms) = egui_gpu_ms {
            s.gpu_passes.push(GpuPassSample::new("egui", ms));
        }
        Some(s)
    }
}

fn click_ui<A: InspectApp>(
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
        editor.step_ui_cpu(raw_input(surface, *time, events), surface, 1.0 / 60.0);
    }
}

fn full_synthetic_sample() -> TimingSample {
    let mut gpu_passes: Vec<GpuPassSample> = FRAME_PASSES
        .iter()
        .enumerate()
        .map(|(i, &name)| GpuPassSample::new(name, 0.1 + i as f32 * 0.02))
        .collect();
    gpu_passes.push(GpuPassSample::new("egui", 0.35));
    let cpu = CpuStages {
        update_ms: 0.12,
        poll_ms: 0.18,
        events_ms: 0.05,
        sync_ms: 0.45,
        bake_queue_ms: 0.60,
        prepare_ms: 0.70,
        encode_ms: 1.10,
        submit_ms: 0.25,
        after_ms: 0.15,
        waiting_ms: 0.0,
    }
    .with_waiting(16.6, 3.60);
    TimingSample {
        index: 0,
        wall_ms: 16.6,
        main_ms: 3.60,
        bake_ms: Some(0.95),
        cpu,
        gpu_passes,
        bake_gpu_ms: Some(0.55),
    }
}

/// Plan 0186 Phase 1: `InspectApp::latest_timing` receives `0` calls while the Timing HUD is
/// hidden (default).
#[test]
fn latest_timing_zero_calls_when_hud_hidden() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::clone(&calls),
        Arc::new(AtomicU64::new(1)),
        TimingSample {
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
        true,
    ));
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
    let args = flythrough::cli::parse_args_from(["--room", "16"].map(String::from).to_vec())
        .expect("--room 16 parses");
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

/// Plan 0186 Phase 2: enabling `Timing HUD` accumulates up to `120` synthetic `TimingSample`s,
/// renders bottom-left `GPU time` and bottom-right `CPU time` corner cards with exact group sums
/// matching `FRAME_PASSES` + `"egui"` and `CpuStages`, and preserves `1 Hz` idle throttling when
/// settled.
#[test]
fn timing_hud_accumulates_120_samples_and_sums_gpu_and_cpu_groups() {
    let calls = Arc::new(AtomicUsize::new(0));
    let sample = full_synthetic_sample();
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::clone(&calls),
        Arc::new(AtomicU64::new(1)),
        sample.clone(),
        true,
    ));
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    let mut t = 0.0;

    // Default off: 0 polls, no cards painted.
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(!editor.timing_hud_visible());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(editor.timing_hud().last_gpu_card_rect.is_none());
    assert!(editor.timing_hud().last_cpu_card_rect.is_none());

    // Toggle on via the top-right `HUD` chip next to the FPS pill.
    let hud_chip = editor
        .timing_hud_pill_rect()
        .expect("top-right HUD toggle chip painted");
    click_ui(&mut editor, surface, &mut t, hud_chip.center());
    assert!(editor.timing_hud_visible());

    // Accumulate 140 frames: ring caps at exactly 120 samples.
    for _ in 0..140 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(editor.timing_hud().len(), TIMING_HUD_CAPACITY);

    // Idle throttle stays active (`true`) when settled with the Timing HUD visible.
    assert!(
        editor.is_idle_throttled(),
        "settled editor must remain 1 Hz idle-throttled while Timing HUD is visible"
    );

    // Verify exact GPU group sums matching FRAME_PASSES + "egui" + Bake GPU.
    let expected_gpu = |grp: GpuGroup| -> f32 {
        sample
            .gpu_passes
            .iter()
            .filter(|p| classify_gpu_pass(&p.name) == grp)
            .map(|p| p.ms)
            .sum()
    };
    let gpu_rows = &editor.timing_hud().last_gpu_rows;
    let gpu_val = |label: &str| {
        gpu_rows
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("missing GPU row {label:?} in {gpu_rows:?}"))
            .ms
    };
    let expected_gpu_total: f32 = sample.gpu_passes.iter().map(|p| p.ms).sum();
    assert!((gpu_val("Frame") - expected_gpu_total).abs() < 1e-4);
    for grp in GpuGroup::EXPLICIT {
        assert!(
            (gpu_val(grp.label()) - expected_gpu(grp)).abs() < 1e-4,
            "mismatch on GPU group {}",
            grp.label()
        );
    }
    assert!((gpu_val("Bake GPU") - 0.55).abs() < 1e-4);
    let visible_group_sum: f32 = GpuGroup::EXPLICIT.iter().map(|g| gpu_val(g.label())).sum();
    assert!((gpu_val("Frame") - visible_group_sum).abs() < 1e-4);

    // Verify exact CPU group sums matching CpuStages.
    let cpu_rows = &editor.timing_hud().last_cpu_rows;
    let cpu_val = |label: &str| {
        cpu_rows
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("missing CPU row {label:?} in {cpu_rows:?}"))
            .ms
    };
    assert!((cpu_val("Frame") - 3.60).abs() < 1e-4);
    assert!((cpu_val("Stream & Sync") - sample.cpu.stream_sync_ms()).abs() < 1e-4);
    assert!((cpu_val("Bake Queue") - 0.60).abs() < 1e-4);
    assert!((cpu_val("Prepare") - 0.70).abs() < 1e-4);
    assert!((cpu_val("Encode") - 1.10).abs() < 1e-4);
    assert!((cpu_val("Submit & Readback") - sample.cpu.submit_readback_ms()).abs() < 1e-4);
    assert!((cpu_val("Waiting") - 13.0).abs() < 1e-4);
}

/// Plan 0186 Phase 2: clicking either corner card never triggers viewport focus grab, clicking
/// `>` reveals GPU and CPU child rows, and disabling drops `latest_timing` calls to `0`.
#[test]
fn timing_hud_expands_children_blocks_viewport_grab_and_disables() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::clone(&calls),
        Arc::new(AtomicU64::new(1)),
        full_synthetic_sample(),
        true,
    ));
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    editor.set_timing_hud_visible(true);
    let mut t = 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);

    // Clicking either card never triggers viewport focus grab (LMB or RMB).
    let gpu_rect = editor
        .timing_hud()
        .last_gpu_card_rect
        .expect("bottom-left GPU card rect");
    let cpu_rect = editor
        .timing_hud()
        .last_cpu_card_rect
        .expect("bottom-right CPU card rect");
    assert!(
        gpu_rect.center().x < cpu_rect.center().x,
        "GPU card must sit bottom-left and CPU card bottom-right"
    );
    for card_pt in [gpu_rect.center(), cpu_rect.center()] {
        editor.handle_viewport_event(ViewportEvent::CursorMoved(card_pt));
        assert_eq!(
            editor.handle_viewport_event(ViewportEvent::MouseButton {
                button: MouseButton::Left,
                state: ElementState::Pressed,
            }),
            None,
            "LMB click on Timing HUD card must not be intercepted by viewport focus"
        );
        assert_eq!(editor.view_input(), ViewInput::Free);
        assert!(!editor.view_has_input());
        assert_eq!(
            editor.handle_viewport_event(ViewportEvent::MouseButton {
                button: MouseButton::Right,
                state: ElementState::Pressed,
            }),
            None,
            "RMB click on Timing HUD card must not enter RmbFly"
        );
        assert_eq!(editor.view_input(), ViewInput::Free);
    }

    // Expanding `>` on GPU (`Sky & Atmosphere`) and CPU (`Stream & Sync`) reveals child rows.
    let sky_toggle = editor
        .timing_hud()
        .last_gpu_rows
        .iter()
        .find(|r| r.label == "Sky & Atmosphere")
        .and_then(|r| r.toggle_rect)
        .expect("Sky & Atmosphere toggle rect");
    click_ui(&mut editor, surface, &mut t, sky_toggle.center());
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(
        editor
            .timing_hud()
            .is_gpu_group_expanded(GpuGroup::SkyAtmosphere)
    );
    assert!(
        editor
            .timing_hud()
            .last_gpu_rows
            .iter()
            .any(|r| r.is_child && r.label == "sky transmittance")
    );
    assert!(
        editor
            .timing_hud()
            .last_gpu_rows
            .iter()
            .any(|r| r.is_child && r.label == "sky aerial")
    );

    let stream_toggle = editor
        .timing_hud()
        .last_cpu_rows
        .iter()
        .find(|r| r.label == "Stream & Sync")
        .and_then(|r| r.toggle_rect)
        .expect("Stream & Sync toggle rect");
    click_ui(&mut editor, surface, &mut t, stream_toggle.center());
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(
        editor
            .timing_hud()
            .is_cpu_group_expanded(CpuGroup::StreamSync)
    );
    for child in ["update", "poll", "events", "sync"] {
        assert!(
            editor
                .timing_hud()
                .last_cpu_rows
                .iter()
                .any(|r| r.is_child && r.label == child),
            "expected child CPU row {child}"
        );
    }

    // Disabling drops `latest_timing` calls to 0 and hides both cards.
    editor.set_timing_hud_visible(false);
    let calls_at_disable = calls.load(Ordering::Relaxed);
    for _ in 0..8 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        calls_at_disable,
        "disabling Timing HUD must drop latest_timing calls to 0"
    );
    assert!(editor.timing_hud().last_gpu_card_rect.is_none());
    assert!(editor.timing_hud().last_cpu_card_rect.is_none());
}

/// Plan 0186 Phase 2: unassigned future `FRAME_PASSES` names land in `Other` so `Frame` always
/// equals the sum of visible groups, and empty `gpu_passes` (no `TIMESTAMP_QUERY`) degrades
/// gracefully while `CPU time` still renders all live stages.
#[test]
fn timing_hud_handles_unassigned_pass_and_missing_gpu_timestamps() {
    let mut sample = full_synthetic_sample();
    sample
        .gpu_passes
        .push(GpuPassSample::new("future_pass", 1.25));
    assert_eq!(classify_gpu_pass("future_pass"), GpuGroup::Other);

    let surface = [1280, 720];
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicU64::new(1)),
        sample,
        true,
    ));
    editor.init_layout_for(surface);
    editor.set_timing_hud_visible(true);
    editor.step_ui_cpu(raw_input(surface, 0.016, Vec::new()), surface, 1.0 / 60.0);
    let gpu_rows = &editor.timing_hud().last_gpu_rows;
    let other = gpu_rows
        .iter()
        .find(|r| r.label == "Other")
        .expect("unassigned pass appears in Other");
    assert!((other.ms - 1.25).abs() < 1e-4);

    // Hardware without TIMESTAMP_QUERY (`gpu_passes` empty, `bake_gpu_ms` None): CPU card renders
    // cleanly while GPU card shows the unavailable state without empty zero rows.
    let mut no_gpu = full_synthetic_sample();
    no_gpu.gpu_passes.clear();
    no_gpu.bake_gpu_ms = None;
    let mut editor2 = Editor::new(CountingTimingApp::new(
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicU64::new(1)),
        no_gpu,
        true,
    ));
    editor2.init_layout_for(surface);
    editor2.set_timing_hud_visible(true);
    editor2.step_ui_cpu(raw_input(surface, 0.016, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor2.timing_hud().last_gpu_card_rect.is_some());
    assert!(editor2.timing_hud().last_gpu_rows.is_empty());
    assert!(!editor2.timing_hud().last_cpu_rows.is_empty());
}

/// Plan 0186: an active `placement_bar_rect` on a narrow viewport lifts both cards cleanly above
/// `placement_bar_rect.min.y`.
#[test]
fn timing_hud_lifts_above_placement_bar_when_narrow() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::clone(&calls),
        Arc::new(AtomicU64::new(1)),
        full_synthetic_sample(),
        true,
    ));
    let narrow = [860, 720];
    editor.init_layout_for(narrow);
    editor.set_timing_hud_visible(true);
    let mut t = 0.016;
    editor.step_ui_cpu(raw_input(narrow, t, Vec::new()), narrow, 1.0 / 60.0);
    assert!(editor.timing_hud().last_gpu_card_rect.is_some());
    assert!(editor.timing_hud().last_cpu_card_rect.is_some());
    assert!(calls.load(Ordering::Relaxed) > 0);

    editor.app_mut().host.active_placement = true;
    editor.app_mut().host.state_gen += 1;
    // Two steps: first populates `tree` (via `send`), second paints placement bar + lifted cards.
    for _ in 0..2 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(narrow, t, Vec::new()), narrow, 1.0 / 60.0);
    }
    let pbar = editor
        .placement_bar_rect()
        .expect("active placement bar must be rendered on narrow viewport");
    let gpu_rect = editor
        .timing_hud()
        .last_gpu_card_rect
        .expect("GPU card painted");
    let cpu_rect = editor
        .timing_hud()
        .last_cpu_card_rect
        .expect("CPU card painted");
    assert!(
        gpu_rect.max.y <= pbar.min.y,
        "narrow viewport GPU card bottom ({}) must lift above placement bar top ({})",
        gpu_rect.max.y,
        pbar.min.y
    );
    assert!(
        cpu_rect.max.y <= pbar.min.y,
        "narrow viewport CPU card bottom ({}) must lift above placement bar top ({})",
        cpu_rect.max.y,
        pbar.min.y
    );
}

/// Plan 0186 Phase 4: `F11` fullscreen keeps the top-right timing pill, both `GPU time` /
/// `CPU time` cards, and `latest_timing` polling active when `timing_hud.visible == true`, while
/// keeping `F11` pure (`0` polls, `0` pills/cards) when `timing_hud.visible == false`.
#[test]
fn timing_hud_f11_keeps_timings_when_enabled_and_pure_when_hidden() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::clone(&calls),
        Arc::new(AtomicU64::new(1)),
        full_synthetic_sample(),
        true,
    ));
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    let mut t = 0.0;

    // 1. F11 with Timing HUD hidden: pure view, 0 polls, 0 pills/cards.
    editor.toggle_full();
    assert!(editor.is_full());
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(editor.timing_pill_rect().is_none());
    assert!(editor.timing_hud().last_gpu_card_rect.is_none());
    assert!(editor.timing_hud().last_cpu_card_rect.is_none());
    assert!(editor.pill_rects().is_empty());

    // 2. Enable Timing HUD while still in F11: top-right timing pill + both cards paint and
    //    polling stays active.
    editor.set_timing_hud_visible(true);
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    }
    let calls_during_full = calls.load(Ordering::Relaxed);
    assert!(
        calls_during_full >= 5,
        "expected polling to stay active in F11 when Timing HUD is enabled, got {calls_during_full}"
    );
    assert!(editor.timing_pill_rect().is_some());
    assert!(editor.timing_hud().last_gpu_card_rect.is_some());
    assert!(editor.timing_hud().last_cpu_card_rect.is_some());
    assert_eq!(editor.pill_rects().len(), 3);

    // 3. Disabling Timing HUD again in F11 returns immediately to 0 polls and pure view.
    editor.set_timing_hud_visible(false);
    let calls_at_hide = calls.load(Ordering::Relaxed);
    for _ in 0..4 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(calls.load(Ordering::Relaxed), calls_at_hide);
    assert!(editor.timing_pill_rect().is_none());
    assert!(editor.timing_hud().last_gpu_card_rect.is_none());
    assert!(editor.timing_hud().last_cpu_card_rect.is_none());
    assert!(editor.pill_rects().is_empty());
}

fn drag_ui<A: InspectApp>(
    editor: &mut Editor<A>,
    surface: [u32; 2],
    time: &mut f64,
    start: egui::Pos2,
    end: egui::Pos2,
) {
    let mid = egui::pos2((start.x + end.x) * 0.5, (start.y + end.y) * 0.5);
    for events in [
        vec![egui::Event::PointerMoved(start)],
        vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerMoved(mid)],
        vec![egui::Event::PointerMoved(end)],
        vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        Vec::new(),
    ] {
        *time += 0.016;
        editor.step_ui_cpu(raw_input(surface, *time, events), surface, 1.0 / 60.0);
    }
}

fn assert_card_inside(card: egui::Rect, scene: egui::Rect, name: &str) {
    assert!(
        card.min.x >= scene.min.x
            && card.min.y >= scene.min.y
            && card.max.x <= scene.max.x + 1.0
            && card.max.y <= scene.max.y + 1.0,
        "{name} card {card:?} escaped scene {scene:?}"
    );
}

fn scene_rect_of<A: InspectApp>(editor: &Editor<A>) -> egui::Rect {
    let [sx, sy, sw, sh] = editor.scene_rect();
    egui::Rect::from_min_size(
        egui::pos2(sx as f32, sy as f32),
        egui::vec2(sw as f32, sh as f32),
    )
}

/// Plan 0186 Phase 4: dragging either Timing HUD card moves it without capturing viewport flight
/// or breaking `>` group toggles, shrinking the viewport clamps custom positions inside the new
/// scene rect, and double-clicking the header resets the card to its default corner.
#[test]
fn timing_hud_cards_drag_clamp_on_resize_and_double_click_reset() {
    use svet_editor::ui::timing_hud::TimingHudUi;

    let mut editor = Editor::new(CountingTimingApp::new(
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicU64::new(1)),
        full_synthetic_sample(),
        true,
    ));
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    editor.set_timing_hud_visible(true);
    let mut t = 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);

    let initial_gpu = editor
        .timing_hud()
        .last_gpu_card_rect
        .expect("initial GPU card rect");
    let initial_cpu = editor
        .timing_hud()
        .last_cpu_card_rect
        .expect("initial CPU card rect");
    let gpu_header = TimingHudUi::card_header_rect(initial_gpu);

    // Pressing LMB on the header to start a drag never captures/latches viewport flight.
    editor.handle_viewport_event(ViewportEvent::CursorMoved(gpu_header.center()));
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Left,
            state: ElementState::Pressed,
        }),
        None,
        "dragging Timing HUD card must never latch viewport flight"
    );
    assert_eq!(editor.view_input(), ViewInput::Free);

    // Drag GPU card up-right by (+140, -110) and CPU card up-left by (-90, -80).
    let delta = egui::vec2(140.0, -110.0);
    drag_ui(
        &mut editor,
        surface,
        &mut t,
        gpu_header.center(),
        gpu_header.center() + delta,
    );
    let dragged_gpu = editor.timing_hud().last_gpu_card_rect.expect("dragged GPU");
    assert!(editor.timing_hud().gpu_card_pos.is_some());
    assert!(((dragged_gpu.min.x - initial_gpu.min.x) - delta.x).abs() < 2.0);
    assert!(((dragged_gpu.min.y - initial_gpu.min.y) - delta.y).abs() < 2.0);

    let cpu_header = TimingHudUi::card_header_rect(initial_cpu);
    let cpu_delta = egui::vec2(-90.0, -80.0);
    drag_ui(
        &mut editor,
        surface,
        &mut t,
        cpu_header.center(),
        cpu_header.center() + cpu_delta,
    );
    let dragged_cpu = editor.timing_hud().last_cpu_card_rect.expect("dragged CPU");
    assert!(editor.timing_hud().cpu_card_pos.is_some());
    assert!(((dragged_cpu.min.x - initial_cpu.min.x) - cpu_delta.x).abs() < 2.0);
    assert!(((dragged_cpu.min.y - initial_cpu.min.y) - cpu_delta.y).abs() < 2.0);

    // Expanding `>` on the moved GPU card still works cleanly.
    let sky_toggle = editor
        .timing_hud()
        .last_gpu_rows
        .iter()
        .find(|r| r.label == "Sky & Atmosphere")
        .and_then(|r| r.toggle_rect)
        .expect("Sky & Atmosphere toggle rect after drag");
    click_ui(&mut editor, surface, &mut t, sky_toggle.center());
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(
        editor
            .timing_hud()
            .is_gpu_group_expanded(GpuGroup::SkyAtmosphere)
    );

    // Shrink surface to [900, 520] and confirm both dragged cards clamp inside the scene rect.
    let small = [900, 520];
    t += 0.016;
    editor.step_ui_cpu(raw_input(small, t, Vec::new()), small, 1.0 / 60.0);
    let scene = scene_rect_of(&editor);
    let clamped_gpu = editor.timing_hud().last_gpu_card_rect.expect("clamped GPU");
    let clamped_cpu = editor.timing_hud().last_cpu_card_rect.expect("clamped CPU");
    assert_card_inside(clamped_gpu, scene, "GPU");
    assert_card_inside(clamped_cpu, scene, "CPU");

    // Double-clicking CPU header resets CPU card; resizing wide and double-clicking GPU header
    // resets GPU card back to its bottom-left corner.
    let reset_cpu_header = TimingHudUi::card_header_rect(clamped_cpu).center();
    click_ui(&mut editor, small, &mut t, reset_cpu_header);
    click_ui(&mut editor, small, &mut t, reset_cpu_header);
    t += 0.016;
    editor.step_ui_cpu(raw_input(small, t, Vec::new()), small, 1.0 / 60.0);
    assert_eq!(editor.timing_hud().cpu_card_pos, None);

    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    let gpu_before = editor.timing_hud().last_gpu_card_rect.expect("GPU card");
    let reset_gpu_header = TimingHudUi::card_header_rect(gpu_before).center();
    click_ui(&mut editor, surface, &mut t, reset_gpu_header);
    click_ui(&mut editor, surface, &mut t, reset_gpu_header);
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, t, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(editor.timing_hud().gpu_card_pos, None);
    let wide_scene = scene_rect_of(&editor);
    let reset_gpu = editor.timing_hud().last_gpu_card_rect.expect("reset GPU");
    assert!((reset_gpu.min.x - (wide_scene.min.x + 8.0)).abs() < 1.5);
}
