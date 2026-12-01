//! Budget scopes: a stage timed against its `nfr.md` line, whose overruns are counted. One
//! table, [`LINES`], holds the lines; the HUD's rows are coloured against the same entries
//! (`hud::stats`), so a line has one source. The CPU stages are timed by [`budget_scope!`]
//! (`frame`, the queue's `step`; a clock pair around the work) or handed a time the caller
//! read ([`record`]: the sync); the GPU groups by [`passes`], from the frame timer's set
//! through [`Budget::group_ms`], the sums the HUD colours its rows by.
//!
//! Counting runs in every build, one compare a scope: the totals go to `run.json`'s
//! `budget_overruns` ([`overruns`], [`write_json`]); a window of the last [`RING`] frames
//! (rolled when the `frame` scope closes) feeds the HUD's `over:` row ([`window`],
//! [`OverRow`]). With the `profiler` feature and a collecting session, an overrun also marks
//! the trace with an instant event `over: <scope>` ([`super::Mark`]).

use super::RING;
use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// A stage with a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Budget {
    /// The frame loop's CPU time, `Run::frame`.
    Frame,
    /// The mirror's sync, streamed or bounded.
    Sync,
    /// The live queue's step on the render thread.
    Step,
    /// The frame's GPU total, the HUD's `gpu march` row.
    March,
    /// The lighting passes: light, temporal, the probes' update and gather.
    Lighting,
    /// The a-trous filter.
    Denoise,
    /// The composite, FSR 2's passes and the bloom's.
    Upscale,
}

/// One budget's row: the scope it times, its line and the `nfr.md` line it stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub budget: Budget,
    pub scope: &'static str,
    pub line_ms: f64,
    pub nfr: &'static str,
}

/// The budgets, in [`Budget`]'s order: the scope names and the lines the HUD's rows read.
pub const LINES: [Line; 7] = [
    Line {
        budget: Budget::Frame,
        scope: "frame",
        line_ms: 1000.0 / 60.0,
        nfr: "section 2: 60 fps, the Floor profile's 16.6 ms",
    },
    Line {
        budget: Budget::Sync,
        scope: "mirror sync",
        line_ms: 1.0,
        nfr: "section 2: streaming, upload, light extraction",
    },
    Line {
        budget: Budget::Step,
        scope: "light queue: step",
        line_ms: 1.0,
        nfr: "provisional: section 2's row for the live queue's step",
    },
    Line {
        budget: Budget::March,
        scope: "gpu march",
        line_ms: 3.0,
        nfr: "section 2: primary rays",
    },
    Line {
        budget: Budget::Lighting,
        scope: "gpu lighting",
        line_ms: 6.0,
        nfr: "section 2: lighting (the HUD's line before Plan 0069's rebalance)",
    },
    Line {
        budget: Budget::Denoise,
        scope: "gpu denoise",
        line_ms: 3.0,
        nfr: "section 2: denoise (the HUD's line before Plan 0069's rebalance)",
    },
    Line {
        budget: Budget::Upscale,
        scope: "gpu upscale",
        line_ms: 1.5,
        nfr: "section 2: upscale, tone map, post (the HUD's line before Plan 0069's rebalance)",
    },
];

/// The budgets the HUD's `over:` row names, in its order.
pub const ROW: [Budget; 3] = [Budget::Frame, Budget::Sync, Budget::Step];

impl Budget {
    /// The budget's row in [`LINES`].
    pub const fn line(self) -> Line {
        LINES[self as usize]
    }

    /// The line in milliseconds.
    pub const fn line_ms(self) -> f64 {
        self.line().line_ms
    }

    /// The scope's name.
    pub const fn scope(self) -> &'static str {
        self.line().scope
    }

    /// A GPU group's time in a set of `(pass, ms)`: the frame's total for [`Budget::March`],
    /// the named passes' sum for the others; `None` for a CPU stage.
    pub fn group_ms<'a>(self, passes: impl IntoIterator<Item = (&'a str, f64)>) -> Option<f64> {
        let take: fn(&str) -> bool = match self {
            Self::Frame | Self::Sync | Self::Step => return None,
            Self::March => |_| true,
            Self::Lighting => |n| matches!(n, "light" | "temporal" | "probes" | "gather"),
            Self::Denoise => |n| n == "atrous",
            Self::Upscale => {
                |n| n == "composite" || n.starts_with("fsr2 ") || n.starts_with("bloom ")
            }
        };
        Some(
            passes
                .into_iter()
                .filter(|&(n, _)| take(n))
                .map(|(_, ms)| ms)
                .sum(),
        )
    }
}

/// A budget's tally: the times it was read and how many of them were over its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub frames: u64,
    pub over: u64,
}

impl Counts {
    /// Counts one reading of `ms` against `line_ms`; whether it was over.
    pub fn record(&mut self, ms: f64, line_ms: f64) -> bool {
        let over = ms > line_ms;
        self.frames += 1;
        self.over += u64::from(over);
        over
    }
}

/// `run.json`'s `budget_overruns` row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overrun {
    pub scope: &'static str,
    pub line_ms: f64,
    pub frames: u64,
    pub over: u64,
}

struct Counter {
    frames: AtomicU64,
    over: AtomicU64,
}

#[allow(
    clippy::declare_interior_mutable_const,
    reason = "the initializer of the counters' array, each element a fresh pair"
)]
const ZERO: Counter = Counter {
    frames: AtomicU64::new(0),
    over: AtomicU64::new(0),
};

static COUNTERS: [Counter; LINES.len()] = [ZERO; LINES.len()];

/// Counts a reading of `ms` for `b`; with a collecting session an overrun marks the trace.
/// The `frame` budget's reading closes the window's frame ([`window`]). Whether it was over.
pub fn record(b: Budget, ms: f64) -> bool {
    let c = &COUNTERS[b as usize];
    let over = ms > b.line_ms();
    c.frames.fetch_add(1, Ordering::Relaxed);
    if over {
        c.over.fetch_add(1, Ordering::Relaxed);
        super::mark(b.scope(), ms, b.line_ms());
    }
    if b == Budget::Frame {
        WINDOW.lock().unwrap_or_else(PoisonError::into_inner).roll();
    }
    over
}

/// Every budget's totals since the start, in [`LINES`]' order.
pub fn overruns() -> Vec<Overrun> {
    LINES
        .iter()
        .zip(&COUNTERS)
        .map(|(l, c)| Overrun {
            scope: l.scope,
            line_ms: l.line_ms,
            frames: c.frames.load(Ordering::Relaxed),
            over: c.over.load(Ordering::Relaxed),
        })
        .collect()
}

/// Counts the GPU groups of a frame timer's set (`FRAME_PASSES` order), when one was read.
pub fn passes(set: Option<&[f64]>) {
    let Some(set) = set else { return };
    for b in [
        Budget::March,
        Budget::Lighting,
        Budget::Denoise,
        Budget::Upscale,
    ] {
        let pairs = svet_render::FRAME_PASSES
            .iter()
            .copied()
            .zip(set.iter().copied());
        if let Some(ms) = b.group_ms(pairs) {
            record(b, ms);
        }
    }
}

/// Times `f` against `b`'s line (no profiler scope of its own: for a stage whose scope is
/// opened inside the call).
pub fn counted<T>(b: Budget, f: impl FnOnce() -> T) -> T {
    let t = crate::report::now();
    let out = f();
    record(b, crate::app::ms_since(t));
    out
}

/// Closes a budget's reading when dropped: [`budget_scope!`]'s statement form.
pub struct Guard {
    budget: Budget,
    start: std::time::Instant,
}

impl Guard {
    pub fn start(budget: Budget) -> Self {
        Self {
            budget,
            start: crate::report::now(),
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        record(self.budget, crate::app::ms_since(self.start));
    }
}

/// A budget scope: a `profiling::scope!` named after the budget's [`Line::scope`], timed
/// against its line. `budget_scope!(Budget::Frame);` runs to the end of the enclosing block;
/// `budget_scope!(Budget::Step, expr)` times `expr` alone.
macro_rules! budget_scope {
    ($b:expr) => {
        profiling::scope!($crate::profiler::budget::Budget::scope($b));
        let _budget = $crate::profiler::budget::Guard::start($b);
    };
    ($b:expr, $e:expr) => {{
        profiling::scope!($crate::profiler::budget::Budget::scope($b));
        $crate::profiler::budget::counted($b, || $e)
    }};
}
pub(crate) use budget_scope;

/// The last [`RING`] frames' overruns per budget: a frame's slot holds, per budget, bit 0
/// when it was read in that frame and bit 1 when a reading was over.
struct Window {
    slots: [[u8; LINES.len()]; RING],
    head: usize,
    len: usize,
    /// The totals at the last roll.
    seen: [Counts; LINES.len()],
}

static WINDOW: Mutex<Window> = Mutex::new(Window {
    slots: [[0; LINES.len()]; RING],
    head: 0,
    len: 0,
    seen: [Counts { frames: 0, over: 0 }; LINES.len()],
});

impl Window {
    /// Closes a frame: each budget's readings since the last roll fill the next slot.
    fn roll(&mut self) {
        let mut slot = [0u8; LINES.len()];
        for ((s, seen), c) in slot.iter_mut().zip(&mut self.seen).zip(&COUNTERS) {
            let now = Counts {
                frames: c.frames.load(Ordering::Relaxed),
                over: c.over.load(Ordering::Relaxed),
            };
            *s = u8::from(now.frames > seen.frames) | (u8::from(now.over > seen.over) << 1);
            *seen = now;
        }
        self.slots[self.head] = slot;
        self.head = (self.head + 1) % RING;
        self.len = (self.len + 1).min(RING);
    }

    fn counts(&self, b: Budget) -> Counts {
        self.slots[..self.len]
            .iter()
            .map(|s| s[b as usize])
            .fold(Counts::default(), |c, s| Counts {
                frames: c.frames + u64::from(s & 1),
                over: c.over + u64::from(s >> 1),
            })
    }
}

/// The HUD's `over:` row's figures, [`ROW`]'s budgets in order: of the window's frames, those
/// that read the budget, and those with a reading over its line.
pub fn window() -> OverRow {
    let w = WINDOW.lock().unwrap_or_else(PoisonError::into_inner);
    OverRow(ROW.map(|b| w.counts(b)))
}

/// The HUD's row, `over: frame 3/240  mirror sync 12/240  light queue: step 0/240`: per
/// [`ROW`] budget, of the window's frames that read it, those with a reading over its line.
/// Written in place, nothing allocated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverRow(pub [Counts; ROW.len()]);

impl fmt::Display for OverRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("over:")?;
        for (i, (b, c)) in ROW.iter().zip(&self.0).enumerate() {
            let gap = if i == 0 { " " } else { "  " };
            write!(f, "{gap}{} {}/{}", b.scope(), c.over, c.frames)?;
        }
        Ok(())
    }
}

/// Appends `budget_overruns`' value: one `{scope, line_ms, frames, over}` object a budget.
pub fn write_json(out: &mut String, rows: &[Overrun]) {
    out.push('[');
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str("{\"scope\": ");
        crate::report::write_json_string(out, r.scope);
        let _ = write!(
            out,
            ", \"line_ms\": {:.3}, \"frames\": {}, \"over\": {}}}",
            r.line_ms, r.frames, r.over
        );
    }
    out.push(']');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 readings against a 1.0 ms line, 7 of them over (one exactly on the line, which is
    /// not over): `{frames: 100, over: 7}`.
    #[test]
    fn counts_the_readings_over_the_line() {
        let mut c = Counts::default();
        let over: usize = (0..100)
            .map(|k| {
                let ms = match k {
                    10..17 => 1.5,
                    50 => 1.0,
                    _ => 0.5,
                };
                usize::from(c.record(ms, 1.0))
            })
            .sum();
        assert_eq!(
            c,
            Counts {
                frames: 100,
                over: 7
            }
        );
        assert_eq!(over, 7);
    }

    /// The table's rows are in [`Budget`]'s order, so `Budget::line` finds its own.
    #[test]
    fn the_table_is_in_the_budgets_order() {
        for (i, l) in LINES.iter().enumerate() {
            assert_eq!(l.budget as usize, i, "{}", l.scope);
        }
        assert_eq!(
            Budget::Step.line().nfr.split(':').next(),
            Some("provisional")
        );
    }

    /// The GPU groups sum the passes the HUD's rows sum: lighting is light, temporal, probes
    /// and gather; denoise atrous; upscale the composite, FSR 2's passes and the bloom's;
    /// march them all.
    #[test]
    fn the_gpu_groups_sum_their_passes() {
        let set: Vec<f64> = (1..=svet_render::FRAME_PASSES.len())
            .map(|k| k as f64)
            .collect();
        let of = |b: Budget| {
            b.group_ms(
                svet_render::FRAME_PASSES
                    .iter()
                    .copied()
                    .zip(set.iter().copied()),
            )
        };
        let at = |name: &str| {
            let i = svet_render::FRAME_PASSES.iter().position(|&n| n == name);
            set[i.unwrap()]
        };
        assert_eq!(of(Budget::March), Some(set.iter().sum()));
        assert_eq!(
            of(Budget::Lighting),
            Some(at("light") + at("temporal") + at("probes") + at("gather"))
        );
        assert_eq!(of(Budget::Denoise), Some(at("atrous")));
        let fsr: f64 = svet_render::FRAME_PASSES
            .iter()
            .filter(|n| n.starts_with("fsr2 ") || n.starts_with("bloom "))
            .map(|n| at(n))
            .sum();
        assert_eq!(of(Budget::Upscale), Some(at("composite") + fsr));
        assert_eq!(of(Budget::Sync), None);
    }

    /// A window of frames: frame 0 reads sync over its line, frame 1 under it, frame 2 not at
    /// all; the row reads 1 of 2 for sync.
    #[test]
    fn the_window_counts_frames_read_and_over() {
        let mut w = Window {
            slots: [[0; LINES.len()]; RING],
            head: 0,
            len: 0,
            seen: [Counts::default(); LINES.len()],
        };
        for k in 0..3 {
            w.slots[w.head][Budget::Sync as usize] = match k {
                0 => 3,
                1 => 1,
                _ => 0,
            };
            w.head += 1;
            w.len += 1;
        }
        assert_eq!(w.counts(Budget::Sync), Counts { frames: 2, over: 1 });
        let row = OverRow([
            Counts {
                frames: 240,
                over: 3,
            },
            Counts {
                frames: 240,
                over: 12,
            },
            Counts {
                frames: 240,
                over: 0,
            },
        ]);
        assert_eq!(
            row.to_string(),
            "over: frame 3/240  mirror sync 12/240  light queue: step 0/240"
        );
    }
}
