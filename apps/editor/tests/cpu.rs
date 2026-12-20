//! Consolidated CPU integration tests for `svet-editor`.

#[path = "cpu/line.rs"]
mod line;
#[path = "cpu/panel.rs"]
mod panel;
#[path = "cpu/source.rs"]
mod source;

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
