//! The ticker: the stats overlay's strip of frame bars, one a frame, oldest at the left and
//! the newest at the right, against the overlay's two red lines (one and two 60 Hz frames,
//! `svet_render::HudOverlay::set_samples`; the first is the frame's budget line). The stats
//! rows show the whole [`FrameStats`] window. The profiler page shows the last [`STRIP_MS`]
//! of it live; frozen it shows the frozen strip and the pick over it
//! ([`crate::profiler::freeze::Frozen`], cut to the same span when it froze), so the bar
//! picked is the frame whose figures show.

use super::FrameStats;
use crate::profiler::freeze::Frozen;

/// The span of frames the profiler page's strip shows, in ms of their summed lengths.
pub const STRIP_MS: f32 = 2000.0;

/// The newest run of `bars` (ms, oldest first) whose lengths sum to at most `span_ms`, at
/// least the newest bar: the index its first bar has in `bars`.
pub fn strip_start(
    bars: impl DoubleEndedIterator<Item = f32> + ExactSizeIterator,
    span_ms: f32,
) -> usize {
    let len = bars.len();
    let mut sum = 0.0;
    let mut kept = 0;
    for b in bars.rev() {
        sum += b;
        if kept > 0 && sum > span_ms {
            break;
        }
        kept += 1;
    }
    len - kept
}

/// The ticker's bars into `out` (cleared, reused) in ms, oldest first, and the picked bar's
/// place: the frozen strip and its pick while frozen; otherwise the frame window, its last
/// [`STRIP_MS`] when `page` (the profiler page shows), and no pick. Allocates nothing once
/// `out` has grown to the ring.
pub fn write_ticker(
    frames: &FrameStats,
    frozen: Option<&Frozen>,
    page: bool,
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
            if page {
                let from = strip_start(out.iter().copied(), STRIP_MS);
                out.drain(..from);
            }
            None
        }
    }
}
