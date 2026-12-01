//! The frozen frame's rows under the stats page: a header naming the picked frame (its index,
//! its length, its bar's place in the ring), then per thread its name and its top scopes by
//! self time, `name  self  total  calls` and a bar of `#` cells, [`BAR_CELLS`] for the whole
//! frame, so a scope's bar is its share of the frame.

use crate::profiler::freeze::Frozen;
use std::fmt::Write as _;
use svet_render::HudColour;

/// The cells a scope's bar takes for a self time of the whole frame.
pub const BAR_CELLS: usize = 20;

/// Appends the frozen frame's rows to `out`, a colour per row to `colours`: the header yellow,
/// the threads' names and scopes white. Allocates nothing once the buffers have grown.
pub fn write_frozen_rows(f: &Frozen, out: &mut String, colours: &mut Vec<HudColour>) {
    let (index, ms) = f.picked_frame();
    let _ = writeln!(
        out,
        "profiler frame {index}  {ms:.2} ms  bar {}/{}  Left/Right pick",
        f.pick() + 1,
        f.bars().len()
    );
    colours.push(HudColour::Yellow);
    let _ = writeln!(
        out,
        "  {:<22} {:>8} {:>8} {:>5}",
        "scope", "self ms", "total ms", "calls"
    );
    colours.push(HudColour::White);
    for t in f.rows() {
        out.push_str(&t.thread);
        out.push('\n');
        colours.push(HudColour::White);
        for s in &t.scopes {
            let _ = write!(
                out,
                "  {:<22} {:>8.2} {:>8.2} {:>5}  ",
                s.name, s.self_ms, s.total_ms, s.calls
            );
            let share = if ms > 0.0 {
                s.self_ms / f64::from(ms)
            } else {
                0.0
            };
            let cells = (share * BAR_CELLS as f64)
                .round()
                .clamp(0.0, BAR_CELLS as f64) as usize;
            for _ in 0..cells {
                out.push('#');
            }
            out.push('\n');
            colours.push(HudColour::White);
        }
    }
}
