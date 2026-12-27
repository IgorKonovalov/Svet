//! Consolidated CPU integration tests for `svet-editor`.

#[path = "cpu/line.rs"]
mod line;
#[path = "cpu/panel.rs"]
mod panel;
#[path = "cpu/placement.rs"]
mod placement;
#[path = "cpu/profiler.rs"]
mod profiler;
#[path = "cpu/profiler_replay.rs"]
mod profiler_replay;
#[path = "cpu/source.rs"]
mod source;
#[path = "cpu/specimens.rs"]
mod specimens;
#[path = "cpu/timing_hud.rs"]
mod timing_hud;

mod idle {
    use std::time::{Duration, Instant};
    use svet_app::shell::{RedrawPlan, plan_redraw};
    use svet_app::winit::event_loop::ControlFlow;
    use svet_app::{App, Flow, Gpu, Input, Pacing};
    use svet_editor::app::{Editor, IDLE_HEARTBEAT, InspectApp};
    use svet_render::wgpu;
    use svet_runtime::inspect::{Glance, Hello, Host, Session, err};

    #[derive(Default)]
    struct MockHost {
        flag: bool,
    }

    impl Host for MockHost {
        fn hello(&self) -> Hello {
            Hello {
                app: "mock",
                label: "mock",
                version: "0.1.0",
                pages: &[],
            }
        }

        fn tree(&mut self, out: &mut Vec<String>) {
            let state = if self.flag { "on" } else { "off" };
            out.push(format!("entry\tview\tflag\tflip\tflag {state}\t-\t-\t-"));
        }

        fn flip(&mut self, label: Option<&str>) -> String {
            if label == Some("flag") {
                self.flag = !self.flag;
                let state = if self.flag { "on" } else { "off" };
                format!("ok\tflag\tflag {state}")
            } else {
                err(2, "unknown")
            }
        }
    }

    struct MockApp {
        host: MockHost,
        settled: bool,
    }

    impl App for MockApp {
        fn init(&mut self, _gpu: &Gpu) {}

        fn frame(
            &mut self,
            _gpu: &Gpu,
            _input: &Input,
            _dt: f32,
            _surface: &wgpu::TextureView,
        ) -> Flow {
            Flow::Continue
        }
    }

    impl InspectApp for MockApp {
        fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
            session.handle(line, &mut self.host, out);
        }

        fn glance(&self, _dt: f32) -> Option<Glance> {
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

        fn is_settled(&self) -> bool {
            self.settled
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "anchor instant for simulated idle schedule test"
    )]
    fn anchor() -> Instant {
        Instant::now()
    }

    /// Plan 0164 Phase 1: a settled `InspectApp` with no input schedules at most 2 redraws over
    /// 1.5 s of simulated idle time (initial frame + 1 Hz heartbeat), wakes on the exact frame an
    /// input or inspect command arrives, and stays continuous whenever `is_settled` is `false`.
    #[test]
    fn settled_editor_throttles_idle_redraws_and_wakes_on_input_or_inspect() {
        let mut editor = Editor::new(MockApp {
            host: MockHost::default(),
            settled: true,
        });
        assert_eq!(editor.idle_redraw_interval(), None);

        let t0 = anchor();
        let step = Duration::from_millis(16);
        let mut last_frame: Option<Instant> = None;
        let mut redraws = 0u32;

        for tick in 0..=94u32 {
            let now = t0 + step * tick;
            if now - t0 > Duration::from_millis(1500) {
                break;
            }
            let plan = plan_redraw(
                now,
                last_frame,
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            );
            if matches!(plan, RedrawPlan::RedrawNow(_)) {
                redraws += 1;
                last_frame = Some(now);
                editor.note_frame_drawn(false, false);
            }
        }
        assert!(
            redraws <= 2,
            "expected <= 2 redraws over 1.5 s settled idle, got {redraws}"
        );
        assert_eq!(redraws, 2);
        assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

        let mid = last_frame.unwrap() + Duration::from_millis(200);
        assert_eq!(
            plan_redraw(
                mid,
                last_frame,
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            ),
            RedrawPlan::WaitUntil(last_frame.unwrap() + IDLE_HEARTBEAT)
        );

        // Wakes on the exact frame an input arrives.
        editor.mark_input_dirty();
        assert_eq!(editor.idle_redraw_interval(), None);
        assert_eq!(
            plan_redraw(
                mid,
                last_frame,
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            ),
            RedrawPlan::RedrawNow(ControlFlow::Poll)
        );
        last_frame = Some(mid);
        editor.note_frame_drawn(false, false);
        assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

        // Wakes on the exact frame an inspect command arrives.
        let mid2 = mid + Duration::from_millis(150);
        assert_eq!(
            plan_redraw(
                mid2,
                last_frame,
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            ),
            RedrawPlan::WaitUntil(mid + IDLE_HEARTBEAT)
        );
        assert_eq!(
            editor.send_inspect_line("flip\tflag"),
            ["ok\tflag\tflag on"]
        );
        assert_eq!(editor.idle_redraw_interval(), None);
        assert_eq!(
            plan_redraw(
                mid2,
                last_frame,
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            ),
            RedrawPlan::RedrawNow(ControlFlow::Poll)
        );
        editor.note_frame_drawn(false, false);
        assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

        // Unsettled app never throttles.
        editor.app_mut().settled = false;
        assert_eq!(editor.idle_redraw_interval(), None);
        assert_eq!(
            plan_redraw(
                mid2 + Duration::from_millis(16),
                Some(mid2),
                None,
                Pacing::Compositor,
                editor.idle_redraw_interval(),
                false,
            ),
            RedrawPlan::RedrawNow(ControlFlow::Poll)
        );
    }
}

mod overlay {
    use svet_editor::chrome::{Chrome, Layout};
    use svet_editor::ui::overlay::{ViewportTextures, render_contour_rgba};
    use svet_runtime::inspect::{ElevationGrid, Host, Session};

    struct SlopeHost;

    impl Host for SlopeHost {
        fn contour(&mut self, size: u32, step: u32) -> Option<ElevationGrid> {
            let mut heights = Vec::with_capacity((size * size) as usize);
            let mut z_max = 0;
            for y in 0..size {
                for x in 0..size {
                    let z = ((x + y) * 3) as i32;
                    z_max = z_max.max(z);
                    heights.push(Some(z));
                }
            }
            Some(ElevationGrid {
                size,
                step,
                origin: [-32, -32],
                range: [0, z_max],
                heights,
            })
        }
    }

    fn run_frame(
        ctx: &egui::Context,
        chrome: &mut Chrome,
        screen: [u32; 2],
        events: Vec<egui::Event>,
    ) -> [u32; 4] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(screen[0] as f32, screen[1] as f32),
            )),
            events,
            ..Default::default()
        };
        let textures = ViewportTextures {
            scene: Some(egui::TextureId::Managed(1)),
            scene_size: None,
            reference: Some(egui::TextureId::Managed(2)),
            contour: None,
        };
        let mut px = [0; 4];
        let mut full = ctx.run_ui(raw, |ui| {
            px = chrome.panels_with_overlays(ui, textures, screen).1;
        });
        full.textures_delta.clear();
        px
    }

    /// Plan 0164 Phase 3: pinning reference A, dragging the A/B split divider to `0.5` through
    /// egui pointer events, and toggling the top-down contour map backed by `svet-inspect`
    /// `contour` work without linking `flythrough`.
    #[test]
    fn pin_drag_ab_split_and_toggle_contour_overlay() {
        let screen = [640, 360];
        let mut chrome = Chrome {
            layout: Layout {
                top: 24.0,
                tools: 0.0,
                bottom: 24.0,
                dock: 0.0,
                left: 0.0,
                right: 200.0,
                resizable: false,
            },
            ..Chrome::default()
        };
        let ctx = egui::Context::default();

        // Pin reference A and start divider at 0.25.
        chrome.overlay.pin_reference();
        assert!(chrome.overlay.pin_requested);
        assert!(chrome.overlay.ab_split_on);
        chrome.overlay.pinned = true;
        chrome.overlay.pin_requested = false;
        chrome.overlay.set_split(0.25);

        let px = run_frame(&ctx, &mut chrome, screen, Vec::new());
        let [sx, sy, sw, sh] = px;
        assert!(sw >= 200 && sh >= 100, "{px:?}");
        assert!(chrome.overlay.last_divider_rect.is_some());

        let start = egui::pos2(sx as f32 + sw as f32 * 0.25, sy as f32 + sh as f32 * 0.5);
        let target = egui::pos2(sx as f32 + sw as f32 * 0.50, sy as f32 + sh as f32 * 0.5);
        assert!(chrome.overlay.pointer_in_controls(start));

        // Pointer down on divider, drag to midpoint (0.5), release.
        run_frame(
            &ctx,
            &mut chrome,
            screen,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run_frame(
            &ctx,
            &mut chrome,
            screen,
            vec![egui::Event::PointerMoved(target)],
        );
        run_frame(
            &ctx,
            &mut chrome,
            screen,
            vec![egui::Event::PointerButton {
                pos: target,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            (chrome.overlay.split - 0.5).abs() < 0.02,
            "expected split dragged to ~0.5, got {}",
            chrome.overlay.split
        );

        // Toggle top-down contour view and feed `svet-inspect` reply.
        chrome.overlay.contour_size = 16;
        chrome.overlay.contour_step = 4;
        chrome.overlay.toggle_contour();
        assert!(chrome.overlay.contour_on && chrome.overlay.contour_dirty);
        let cmd = chrome.overlay.contour_command();
        assert_eq!(cmd, "contour\t16\t4");

        let mut session = Session::default();
        let mut host = SlopeHost;
        let mut out = Vec::new();
        session.handle(&cmd, &mut host, &mut out);
        assert!(chrome.overlay.apply_contour_reply(&out));
        assert!(!chrome.overlay.contour_dirty);
        let grid = chrome
            .overlay
            .grid
            .as_ref()
            .expect("decoded elevation grid");
        assert_eq!(grid.size, 16);
        assert_eq!(grid.step, 4);

        let (w, h, rgba) = render_contour_rgba(grid, chrome.overlay.contour_interval);
        assert_eq!((w, h), (16, 16));
        assert_eq!(rgba.len(), 16 * 16 * 4);
        let unique: std::collections::BTreeSet<[u8; 4]> = rgba
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
        assert!(
            unique.len() >= 6,
            "expected distinct elevation ramp + contour bands, got {}",
            unique.len()
        );

        chrome.overlay.toggle_contour();
        assert!(!chrome.overlay.contour_on);
    }
}

mod panel_cache {
    use svet_editor::line::{EntryRow, Kind, Line};
    use svet_editor::ui::Model;

    fn sample_entries() -> Vec<EntryRow> {
        vec![
            EntryRow {
                group: "g0".into(),
                label: "lamp".into(),
                kind: Kind::Flip,
                words: "lamp off".into(),
                keys: String::new(),
                range: String::new(),
                needs: None,
                choices: Vec::new(),
                meta: String::new(),
            },
            EntryRow {
                group: "g1".into(),
                label: "dig radius".into(),
                kind: Kind::Number,
                words: "dig radius 0.5 m".into(),
                keys: String::new(),
                range: "0.1 m..4 m".into(),
                needs: None,
                choices: Vec::new(),
                meta: String::new(),
            },
        ]
    }

    /// Plan 0189 Phase 3: the inspector caches `settings::panels` on
    /// `(tree.generation, tree.entries.len(), search, group)` so drawing repeated frames on an
    /// unchanged tree rebuilds the panel layout exactly once per `tree.generation`.
    #[test]
    fn inspector_panel_cache_rebuilds_once_per_tree_generation() {
        let mut model = Model::default();
        model.tree.entries = sample_entries();
        model.tree.generation = 1;
        let ctx = egui::Context::default();
        let roles = svet_runtime::inspect::Roles::default();
        let run_frame = |model: &mut Model| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let _ = model.draw_with_roles(ui, &roles);
            });
            out.textures_delta.clear();
        };

        assert_eq!(model.panel_cache_rebuilds(), 0);
        for _ in 0..8 {
            run_frame(&mut model);
        }
        assert_eq!(
            model.panel_cache_rebuilds(),
            1,
            "steady frames on generation 1 must rebuild panels only once"
        );

        // Mutating an entry via Tree::take bumps tree.generation and triggers exactly 1 rebuild.
        model.tree.take(&Line::Value {
            label: "lamp".to_owned(),
            words: "lamp on".to_owned(),
        });
        assert_eq!(model.tree.generation, 2);
        for _ in 0..5 {
            run_frame(&mut model);
        }
        assert_eq!(
            model.panel_cache_rebuilds(),
            2,
            "generation 2 must rebuild panels exactly once across repeated frames"
        );

        // A no-op Value update leaves generation unchanged and triggers zero rebuilds.
        model.tree.take(&Line::Value {
            label: "lamp".to_owned(),
            words: "lamp on".to_owned(),
        });
        assert_eq!(model.tree.generation, 2);
        run_frame(&mut model);
        assert_eq!(model.panel_cache_rebuilds(), 2);
    }
}
