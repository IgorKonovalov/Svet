//! Frame pacing for the windowed shell: unthrottled, compositor-driven, or phase-locked rate cap.

use std::time::{Duration, Instant};

use winit::event_loop::ControlFlow;

/// When the shell starts the next frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pacing {
    /// Request the next frame as soon as the event loop is idle (`ControlFlow::Poll`), with
    /// no frame callback: the next frame does not wait for the compositor to show this one.
    #[default]
    Unthrottled,
    /// Request the next frame as soon as the event loop is idle, but ask the compositor for a
    /// frame callback before each present (`Window::pre_present_notify`). On Wayland winit
    /// delivers no redraw while that callback is outstanding, so the next frame starts only
    /// after the compositor showed this one.
    Compositor,
    /// Start a frame at most `hz` times a second: the loop sleeps
    /// (`ControlFlow::WaitUntil`) until `1 / hz` after the last frame started. `hz` 0 is
    /// treated as 1. Each present also asks for a frame callback, as [`Pacing::Compositor`].
    Cap {
        /// Frames a second at most; 0 reads as 1.
        hz: u32,
    },
}

impl Pacing {
    /// Phase-locked frame-rate cap at `hz` frames per second (`0` reads as `1`).
    pub const fn cap(hz: u32) -> Self {
        Self::Cap { hz }
    }

    /// When the frame after one started at `last_start` may start; `None` for at once.
    pub fn next_deadline(self, last_start: Instant) -> Option<Instant> {
        match self {
            Pacing::Unthrottled | Pacing::Compositor => None,
            Pacing::Cap { hz } => {
                Some(last_start + Duration::from_micros(1_000_000 / u64::from(hz.max(1))))
            }
        }
    }

    /// Advances the phase-locked deadline for [`Pacing::Cap`] from `prev` at frame start `at`
    /// without accumulating post-frame wake-up drift; skips missed periods cleanly after a stall.
    pub(crate) fn advance_deadline(self, prev: Option<Instant>, at: Instant) -> Option<Instant> {
        let Pacing::Cap { hz } = self else {
            return None;
        };
        let period = Duration::from_nanos(1_000_000_000 / u64::from(hz.max(1)));
        let Some(d) = prev else {
            return Some(at + period);
        };
        let next = d + period;
        if next > at {
            return Some(next);
        }
        let behind = at.saturating_duration_since(d);
        let steps = behind.as_nanos() / period.as_nanos().max(1) + 1;
        u32::try_from(steps)
            .ok()
            .and_then(|s| period.checked_mul(s))
            .and_then(|dt| d.checked_add(dt))
            .or_else(|| Some(at + period))
    }

    /// The event loop's default control flow for this pacing while the window is visible.
    pub(crate) fn control_flow(self) -> ControlFlow {
        match self {
            Pacing::Unthrottled | Pacing::Compositor => ControlFlow::Poll,
            Pacing::Cap { .. } => ControlFlow::Wait,
        }
    }

    /// Whether the shell asks the compositor for a frame callback before each present.
    pub fn frame_callback(self) -> bool {
        match self {
            Pacing::Unthrottled => false,
            Pacing::Compositor | Pacing::Cap { .. } => true,
        }
    }

    /// The mode's word: `free`, `compositor` or `cap` (without its rate).
    pub fn word(self) -> &'static str {
        match self {
            Pacing::Unthrottled => "free",
            Pacing::Compositor => "compositor",
            Pacing::Cap { .. } => "cap",
        }
    }

    /// The mode a word names: `free` ([`Pacing::Unthrottled`]) or `compositor`.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "free" => Some(Pacing::Unthrottled),
            "compositor" => Some(Pacing::Compositor),
            _ => None,
        }
    }
}
