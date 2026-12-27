//! Pointer hold mode (`Cursor`), transition tracker (`CursorState`) and OS window grab helper
//! extracted from `shell.rs` (Plan 0198 Phase 1).

use winit::window::{CursorGrabMode, Window};

use crate::shell::App;

/// How the shell holds the pointer, asked of the app before every frame ([`App::cursor`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    /// As [`crate::ShellConfig::lock_cursor`] says: hidden and locked for mouse look when it is
    /// set, free otherwise.
    #[default]
    Grabbed,
    /// Shown and free, for a pointer over the app's own interface; the shell keeps raw mouse
    /// motion out of [`crate::Input`] while it is.
    Free,
}

/// Tracks the cursor hold applied to the window so `Shell` honours [`App::cursor`] at window
/// creation and immediately after every [`App::window_event`] transition instead of waiting for
/// the next redraw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorState {
    lock_cursor: bool,
    applied: Cursor,
}

impl CursorState {
    /// Initializes cursor state at window creation from `lock_cursor` and `app.cursor()`.
    /// Returns `Some(Cursor::Grabbed)` only when both `lock_cursor` is true and `app.cursor()`
    /// requests [`Cursor::Grabbed`]; an app starting with [`Cursor::Free`] stays unlocked.
    pub fn initial<A: App + ?Sized>(lock_cursor: bool, app: &A) -> (Self, Option<Cursor>) {
        let want = app.cursor();
        let state = Self {
            lock_cursor,
            applied: want,
        };
        let apply = (lock_cursor && want == Cursor::Grabbed).then_some(Cursor::Grabbed);
        (state, apply)
    }

    /// The last cursor mode reported by the app.
    pub fn current(&self) -> Cursor {
        self.applied
    }

    /// Reconciles the applied cursor mode with `app.cursor()` immediately after a window event
    /// or before a frame. Returns `Some(new_cursor)` when the OS window grab must change.
    pub fn sync<A: App + ?Sized>(&mut self, app: &A) -> Option<Cursor> {
        let want = app.cursor();
        if want == self.applied {
            return None;
        }
        self.applied = want;
        self.lock_cursor.then_some(want)
    }
}

/// Locks and hides the cursor for mouse look (`Grabbed`), or frees and shows it (`Free`).
pub(crate) fn grab(window: &Window, cursor: Cursor) {
    let grabbed = match cursor {
        Cursor::Grabbed => window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined)),
        Cursor::Free => window.set_cursor_grab(CursorGrabMode::None),
    };
    if let Err(e) = grabbed {
        log::warn!("cursor grab refused: {e}");
    }
    window.set_cursor_visible(cursor == Cursor::Free);
}
