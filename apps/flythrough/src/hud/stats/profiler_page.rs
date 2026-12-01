//! The profiler page (ADR-0092), the menu's `profiler page` entry: the stat overlay an engine
//! keeps always on, in the stats overlay's place over its strip (the frame-time strip of the
//! last [`super::STRIP_MS`], [`super::write_ticker`], against the 16.6 ms line, which is the
//! frame's budget line). Two rows:
//! - at a glance: `frame  main  bake  gpu` in ms, each against the budget table's line
//!   ([`glance_colour`]); the row takes its worst figure's colour;
//! - the state: `live, mean of the last 60 frames`, armed to freeze on the next frame over the
//!   frame's line, or the frozen frame picked.
//!
//! The scope trees, the counters and the per-frame rows are the deep view's, Tracy's
//! (`profiler-tracy`), and the dump's. [`Page::read`] sums frames into fixed slots and reused
//! buffers and [`Page::write`] writes the rows, so neither allocates once the buffers have
//! grown. A frame's wgpu scopes fold into the scope that called them, as in the engine view
//! ([`crate::profiler::Dump::engine_view`]), so a thread's outermost engine scopes are its
//! time; its GPU pass set, or its `gpu` lane's spans, is the `gpu` figure.

use crate::profiler::{FrameRecord, budget, gpu};
use std::fmt::Write as _;
use svet_render::HudColour;

/// The frames the live page's mean reads.
pub const LIVE_FRAMES: usize = 60;
/// The figures at a glance, in the row's order.
pub const GLANCE: [&str; 4] = ["frame", "main", "bake", "gpu"];
/// The threads the glance's `main` and `bake` read.
pub const MAIN_THREAD: &str = "main";
pub const BAKE_THREAD: &str = "svet bake";

/// The colour of `ms` against `line_ms`: white at or under the line, yellow up to 1.5 times
/// it, red above.
pub fn glance_colour(ms: f64, line_ms: f64) -> HudColour {
    if ms <= line_ms {
        HudColour::White
    } else if ms <= 1.5 * line_ms {
        HudColour::Yellow
    } else {
        HudColour::Red
    }
}

/// The frame's budget line in ms (`nfr.md` section 2, [`budget::Budget::Frame`]): the
/// glance's `frame`, `main` and `bake` line and the line the armed freeze waits to cross.
pub fn frame_line_ms() -> f64 {
    line_of(budget::Budget::Frame)
}

fn line_of(b: budget::Budget) -> f64 {
    budget::LINES
        .iter()
        .find(|l| l.budget == b)
        .map_or(f64::INFINITY, |l| l.line_ms)
}

/// The line each glance figure is held to: the frame's for `frame`, `main` and `bake` (the
/// table has no thread lines), the GPU total's (`gpu march`) for `gpu`.
fn glance_line(k: usize) -> f64 {
    if k == 3 {
        line_of(budget::Budget::March)
    } else {
        frame_line_ms()
    }
}

/// What the page shows: live (a mean), live and armed to freeze on the next frame over the
/// frame's line, or a frozen frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Live,
    Armed,
    /// The frozen frame: its index, its bar's place and the strip's frames.
    Frozen {
        index: u64,
        bar: usize,
        of: usize,
    },
}

/// The page's model: its buffers are kept across reads, so a steady page allocates nothing.
#[derive(Debug, Default)]
pub struct Page {
    threads: Vec<String>,
    tlen: usize,
    /// The depths of the folded (wgpu) scopes open on the thread being read.
    folded: Vec<u32>,
    /// Sums over the frames read: frame, main, bake, gpu ms, and the frames with each.
    glance: [(f64, u32); 4],
    frames: usize,
    shown: Shown,
}

impl Page {
    /// Reads `frames` (the last [`LIVE_FRAMES`] live, the picked one frozen) of a ring whose
    /// threads are named by `threads`, as `shown`. The figures are the frames' means.
    pub fn read<'a>(
        &mut self,
        frames: impl Iterator<Item = &'a FrameRecord>,
        threads: impl Iterator<Item = &'a str>,
        shown: Shown,
    ) {
        self.shown = shown;
        self.tlen = 0;
        for t in threads {
            if self.tlen == self.threads.len() {
                self.threads.push(String::new());
            }
            let slot = &mut self.threads[self.tlen];
            slot.clear();
            slot.push_str(t);
            self.tlen += 1;
        }
        self.frames = 0;
        self.glance = [(0.0, 0); 4];
        for f in frames {
            self.frames += 1;
            self.read_frame(f);
        }
    }

    fn read_frame(&mut self, f: &FrameRecord) {
        let threads = &self.threads[..self.tlen];
        let slot = |name: &str| threads.iter().position(|t| t == name);
        let (main, bake, lane) = (slot(MAIN_THREAD), slot(BAKE_THREAD), slot(gpu::LANE));
        let (mut main_ns, mut bake_ns, mut lane_ns) = (0i64, 0i64, 0i64);
        let mut lane_spans = false;
        let mut tid_open = u32::MAX;
        for s in &f.scopes {
            if s.tid != tid_open {
                tid_open = s.tid;
                self.folded.clear();
            }
            while self.folded.last().is_some_and(|&d| d >= s.depth) {
                self.folded.pop();
            }
            if s.folds() {
                self.folded.push(s.depth);
                continue;
            }
            if s.depth as usize != self.folded.len() {
                continue;
            }
            let ns = s.end_ns - s.start_ns;
            let tid = Some(s.tid as usize);
            if tid == main {
                main_ns += ns;
            } else if tid == bake {
                bake_ns += ns;
            } else if tid == lane {
                lane_ns += ns;
                lane_spans = true;
            }
        }
        let mut add = |k: usize, ms: f64| {
            self.glance[k].0 += ms;
            self.glance[k].1 += 1;
        };
        add(0, (f.end_ns - f.start_ns) as f64 / 1e6);
        if main.is_some() {
            add(1, main_ns as f64 / 1e6);
        }
        if bake.is_some() {
            add(2, bake_ns as f64 / 1e6);
        }
        if let Some(set) = &f.gpu_ms {
            add(3, set.iter().sum());
        } else if lane_spans {
            add(3, lane_ns as f64 / 1e6);
        }
    }

    /// The mean ms of glance figure `k` ([`GLANCE`]), `None` when no frame read had it.
    pub fn glance_ms(&self, k: usize) -> Option<f64> {
        let (sum, n) = self.glance[k];
        (n > 0).then(|| sum / f64::from(n))
    }

    /// Writes the page's two rows to `out`, a colour per row to `colours`: the glance, then
    /// the state.
    pub fn write(&self, out: &mut String, colours: &mut Vec<HudColour>) {
        let mut worst = HudColour::White;
        for (k, label) in GLANCE.iter().enumerate() {
            if k > 0 {
                out.push_str("  ");
            }
            match self.glance_ms(k) {
                Some(ms) => {
                    let _ = write!(out, "{label} {ms:.2}");
                    worst = worse(worst, glance_colour(ms, glance_line(k)));
                }
                None => {
                    let _ = write!(out, "{label} -");
                }
            }
        }
        out.push_str(" ms\n");
        colours.push(worst);
        let key = crate::profiler::freeze::KEY_NAME;
        match self.shown {
            Shown::Live => {
                let _ = writeln!(
                    out,
                    "profiler: live, mean of the last {} frames, {key} freezes",
                    self.frames
                );
            }
            Shown::Armed => {
                let _ = writeln!(
                    out,
                    "profiler: armed, freezes on the next frame over {:.1} ms",
                    frame_line_ms()
                );
            }
            Shown::Frozen { index, bar, of } => {
                let _ = writeln!(
                    out,
                    "profiler: frozen on frame {index}, bar {}/{of}, Left/Right pick",
                    bar + 1
                );
            }
        }
        colours.push(HudColour::Yellow);
    }
}

/// The worse of two glance colours.
fn worse(a: HudColour, b: HudColour) -> HudColour {
    let rank = |c| match c {
        HudColour::Red => 2,
        HudColour::Yellow => 1,
        _ => 0,
    };
    if rank(b) > rank(a) { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::{Page, Shown, glance_colour};
    use crate::profiler::{Category, FrameRecord, ScopeRecord, gpu};
    use svet_render::HudColour;

    fn frame(scopes: Vec<ScopeRecord>, gpu_ms: Option<[f64; gpu::PASSES]>) -> FrameRecord {
        FrameRecord {
            index: 0,
            start_ns: 0,
            end_ns: 10_000_000,
            scopes,
            gpu_ms,
            bake_gpu_ms: None,
            allocs: None,
            counters: Vec::new(),
        }
    }

    /// The glance's `gpu`: the pass set's total (each pass 0.5 ms), a `gpu` lane's spans
    /// in the engine view (2 ms), and `-` for a frame whose lane holds no span (its set not
    /// yet handed over).
    #[test]
    fn the_glance_gpu_reads_the_set_the_lane_or_nothing() {
        let mut page = Page::default();
        let set = [0.5; gpu::PASSES];
        page.read(
            std::iter::once(&frame(Vec::new(), Some(set))),
            ["main"].into_iter(),
            Shown::Live,
        );
        assert_eq!(page.glance_ms(3), Some(0.5 * gpu::PASSES as f64));
        let span = ScopeRecord {
            tid: 1,
            name: gpu::BAKE_SPAN.to_owned(),
            cat: Category::Gpu,
            start_ns: 0,
            end_ns: 2_000_000,
            depth: 0,
        };
        let lane = frame(vec![span], None);
        page.read(
            std::iter::once(&lane),
            ["main", gpu::LANE].into_iter(),
            Shown::Live,
        );
        assert_eq!(page.glance_ms(3), Some(2.0));
        let empty = frame(Vec::new(), None);
        page.read(
            std::iter::once(&empty),
            ["main", gpu::LANE].into_iter(),
            Shown::Live,
        );
        assert_eq!(page.glance_ms(3), None);
        assert_eq!(page.glance_ms(0), Some(10.0));
    }

    /// White at or under the line, yellow up to 1.5 times it, red above.
    #[test]
    fn the_glance_colours_against_the_line() {
        assert_eq!(glance_colour(16.0, 16.0), HudColour::White);
        assert_eq!(glance_colour(24.0, 16.0), HudColour::Yellow);
        assert_eq!(glance_colour(24.1, 16.0), HudColour::Red);
    }
}
