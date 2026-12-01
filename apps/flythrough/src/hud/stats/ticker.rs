//! The ticker: the stats overlay's strip of frame bars, one a frame, oldest at the left and
//! the newest at the right, against the overlay's two red lines (one and two 60 Hz frames,
//! `svet_render::HudOverlay::set_samples`). Live it shows the [`FrameStats`] window; frozen it
//! shows the frozen ring's frames and the pick over them
//! ([`crate::profiler::freeze::Frozen`]), so the bar picked is the frame whose rows show.

use super::FrameStats;
use crate::profiler::freeze::Frozen;

/// The ticker's bars into `out` (cleared, reused) in ms, oldest first, and the picked bar's
/// place: the frozen ring's frames and its pick while frozen, the frame window's and none
/// otherwise. Allocates nothing once `out` has grown to the ring.
pub fn write_ticker(
    frames: &FrameStats,
    frozen: Option<&Frozen>,
    out: &mut Vec<f32>,
) -> Option<usize> {
    out.clear();
    match frozen {
        Some(f) => {
            out.extend_from_slice(f.bars());
            Some(f.pick())
        }
        None => {
            out.extend(frames.samples().map(|s| s * 1000.0));
            None
        }
    }
}
