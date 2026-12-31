//! The shell's defaults a user sees before an app overrides them.

/// An app that keeps the default config gets a window titled with the engine's name.
#[test]
fn the_default_window_title_is_the_engines_name() {
    assert_eq!(svet_app::ShellConfig::default().title, "svet");
}

/// Plan 0169 Phase 1: an `App` returning `Cursor::Free` starts unlocked even when `lock_cursor`
/// is true, and `CursorState::sync` grabs/frees on the exact event transition rather than waiting
/// for the next frame redraw.
#[test]
fn free_cursor_app_starts_unlocked_and_syncs_immediately_on_transition() {
    use svet_app::shell::CursorState;
    use svet_app::{App, Cursor, Flow, Gpu, Input};

    struct ToggleCursorApp {
        cursor: Cursor,
    }

    impl App for ToggleCursorApp {
        fn init(&mut self, _gpu: &Gpu) {}

        fn cursor(&self) -> Cursor {
            self.cursor
        }

        fn frame(
            &mut self,
            _gpu: &Gpu,
            _input: &Input,
            _dt: f32,
            _surface: &svet_app::wgpu::TextureView,
        ) -> Flow {
            Flow::Continue
        }
    }

    // Starting with Cursor::Free stays unlocked even when lock_cursor == true.
    let mut app = ToggleCursorApp {
        cursor: Cursor::Free,
    };
    let (mut state, initial_grab) = CursorState::initial(true, &app);
    assert_eq!(initial_grab, None);
    assert_eq!(state.current(), Cursor::Free);
    assert_eq!(state.sync(&app), None);

    // Event transitions app.cursor() -> Grabbed: sync returns Grabbed immediately.
    app.cursor = Cursor::Grabbed;
    assert_eq!(state.sync(&app), Some(Cursor::Grabbed));
    assert_eq!(state.current(), Cursor::Grabbed);
    assert_eq!(state.sync(&app), None);

    // Event transitions app.cursor() -> Free: sync returns Free immediately.
    app.cursor = Cursor::Free;
    assert_eq!(state.sync(&app), Some(Cursor::Free));
    assert_eq!(state.current(), Cursor::Free);

    // Default Grabbed app with lock_cursor == true still grabs on window creation.
    let grabbed_app = ToggleCursorApp {
        cursor: Cursor::Grabbed,
    };
    let (grabbed_state, grabbed_initial) = CursorState::initial(true, &grabbed_app);
    assert_eq!(grabbed_initial, Some(Cursor::Grabbed));
    assert_eq!(grabbed_state.current(), Cursor::Grabbed);

    // With lock_cursor == false, neither initial nor sync requests an OS cursor grab.
    let mut unlocked_app = ToggleCursorApp {
        cursor: Cursor::Free,
    };
    let (mut unlocked, init_unlocked) = CursorState::initial(false, &unlocked_app);
    assert_eq!(init_unlocked, None);
    unlocked_app.cursor = Cursor::Grabbed;
    assert_eq!(unlocked.sync(&unlocked_app), None);
    assert_eq!(unlocked.current(), Cursor::Grabbed);
}

/// Plan 0169 Phase 4b: while unfocused and unsettled (`!focused && idle_redraw_interval.is_none()`),
/// compositor-paced apps skip Wayland `pre_present_notify()` frame callbacks and schedule a ~30 Hz
/// `WaitUntil` fallback so loading, streaming and baking finish in the background; once settled,
/// unfocused windows keep the `1 Hz` `WaitUntil` idle sleep.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "anchor instant for shell redraw scheduling test"
)]
fn unfocused_loading_avoids_frame_callback_stall_while_settled_sleeps_at_1hz() {
    use std::time::{Duration, Instant};
    use svet_app::Pacing;
    use svet_app::shell::{
        RedrawPlan, UNFOCUSED_ACTIVE_INTERVAL, plan_redraw_for_focus, should_request_frame_callback,
    };
    use svet_app::winit::event_loop::ControlFlow;

    let t0 = Instant::now();
    let hz1 = Duration::from_secs(1);

    // Focused + unsettled under Compositor pacing uses compositor frame callbacks and Poll.
    assert!(should_request_frame_callback(
        Pacing::Compositor,
        true,
        None
    ));
    assert_eq!(
        plan_redraw_for_focus(
            t0 + Duration::from_millis(5),
            Some(t0),
            None,
            Pacing::Compositor,
            None,
            false,
            true
        ),
        RedrawPlan::RedrawNow(ControlFlow::Poll)
    );

    // Unfocused + unsettled (`idle_interval == None`) skips frame callbacks and paces at ~30 Hz
    // so Wayland/Hyprland frame-callback starvation cannot pause startup loading or baking.
    assert!(!should_request_frame_callback(
        Pacing::Compositor,
        false,
        None
    ));
    assert_eq!(
        plan_redraw_for_focus(t0, None, None, Pacing::Compositor, None, false, false),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );
    assert_eq!(
        plan_redraw_for_focus(
            t0 + Duration::from_millis(10),
            Some(t0),
            None,
            Pacing::Compositor,
            None,
            false,
            false
        ),
        RedrawPlan::WaitUntil(t0 + UNFOCUSED_ACTIVE_INTERVAL)
    );
    assert_eq!(
        plan_redraw_for_focus(
            t0 + UNFOCUSED_ACTIVE_INTERVAL,
            Some(t0),
            None,
            Pacing::Compositor,
            None,
            false,
            false
        ),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );

    // Unfocused + settled (`idle_interval == Some(1s)`) preserves the 1 Hz WaitUntil idle sleep.
    assert!(!should_request_frame_callback(
        Pacing::Compositor,
        false,
        Some(hz1)
    ));
    assert_eq!(
        plan_redraw_for_focus(
            t0 + Duration::from_millis(200),
            Some(t0),
            None,
            Pacing::Compositor,
            Some(hz1),
            false,
            false
        ),
        RedrawPlan::WaitUntil(t0 + hz1)
    );
    assert_eq!(
        plan_redraw_for_focus(
            t0 + hz1,
            Some(t0),
            None,
            Pacing::Compositor,
            Some(hz1),
            false,
            false
        ),
        RedrawPlan::RedrawNow(ControlFlow::Wait)
    );
}

/// Plan 0226 Phase 3: `Pacing::cap` is a `const fn` constructor for `Pacing::Cap { hz }`.
#[test]
fn pacing_cap_is_a_const_constructor_for_cap_variant() {
    use svet_app::Pacing;
    const CAP: Pacing = Pacing::cap(60);
    assert_eq!(CAP, Pacing::Cap { hz: 60 });
}
