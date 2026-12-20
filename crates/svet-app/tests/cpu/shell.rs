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
