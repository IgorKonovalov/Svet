//! The profiler page (ADR-0092), the menu's `profiler page` entry: the profiler's view in
//! the window, in the stats overlay's place, under the ticker (the frame graph,
//! [`super::write_ticker`]). Top to bottom:
//! - a header: `live, mean of the last 60 frames`, or the frozen frame picked;
//! - at a glance: `frame  main  bake  gpu` in ms, each against the budget table's line
//!   ([`glance_colour`]); the row takes its worst figure's colour;
//! - the timers table: per thread, the scope tree indented, each row `calls`, inclusive ms,
//!   inclusive % of its parent, self ms and a bar of [`BAR_CELLS`] for the whole frame. Rows
//!   are sorted by inclusive time; under each parent the top [`TOP_CHILDREN`] show and the rest
//!   fold into `N other entries  x.xx ms`;
//! - the selected row's line from [`crate::profiler::names`]: the row with the most self time;
//! - counters: each filed counter's value in the frame, or its mean when live.
//!
//! [`Page::read`] aggregates frames into reused buffers and [`Page::write`] writes the rows, so
//! neither allocates once the buffers have grown. A frame's wgpu scopes fold into the scope
//! that called them, as in the engine view ([`crate::profiler::Dump::engine_view`]); its GPU
//! pass set and bake time read as the `gpu` and `gpu bake` threads.

use crate::profiler::{FrameRecord, budget, counters, gpu, names};
use std::cmp::Reverse;
use std::fmt::Write as _;
use svet_render::HudColour;

/// The frames the live page's mean reads.
pub const LIVE_FRAMES: usize = 60;
/// The children a parent shows before the rest fold into one row.
pub const TOP_CHILDREN: usize = 5;
/// The cells a row's bar takes for the whole frame.
pub const BAR_CELLS: usize = 20;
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

/// The line each glance figure is held to: the frame's for `frame`, `main` and `bake` (the
/// table has no thread lines), the GPU total's (`gpu march`) for `gpu`.
fn glance_line(k: usize) -> f64 {
    let b = if k == 3 {
        budget::Budget::March
    } else {
        budget::Budget::Frame
    };
    budget::LINES
        .iter()
        .find(|l| l.budget == b)
        .map_or(f64::INFINITY, |l| l.line_ms)
}

/// One aggregated scope path.
#[derive(Debug, Default)]
struct Node {
    tid: usize,
    /// The parent's index plus one; 0 for a thread's outermost scope.
    parent: usize,
    depth: u32,
    name: String,
    calls: u64,
    incl_ns: i64,
    child_ns: i64,
    /// The children's run in [`Page::order`].
    kids: (usize, usize),
}

/// What the page shows: live (a mean) or a frozen frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Live,
    /// The frozen frame: its index, its bar's place and the ring's frames.
    Frozen { index: u64, bar: usize, of: usize },
}

/// The page's model: its buffers are kept across reads, so a steady page allocates nothing.
#[derive(Debug, Default)]
pub struct Page {
    nodes: Vec<Node>,
    len: usize,
    threads: Vec<String>,
    tlen: usize,
    /// The node indices sorted by thread, parent and inclusive time, largest first.
    order: Vec<usize>,
    /// The open path while reading a frame: each kept scope's node, and the depths of the
    /// folded (wgpu) scopes on it.
    path: Vec<usize>,
    folded: Vec<u32>,
    frames: usize,
    /// Sums over the frames read: frame, main, bake, gpu ms, and the frames with each.
    glance: [(f64, u32); 4],
    counters: Vec<(&'static str, f64, u32)>,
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
            self.thread_slot(t);
        }
        let cpu_threads = self.tlen;
        self.len = 0;
        self.frames = 0;
        self.glance = [(0.0, 0); 4];
        self.counters.clear();
        for f in frames {
            self.frames += 1;
            self.read_frame(f, cpu_threads);
        }
        self.sort();
    }

    /// The slot of thread `name`, added after the others when new.
    fn thread_slot(&mut self, name: &str) -> usize {
        if let Some(k) = self.threads[..self.tlen].iter().position(|t| t == name) {
            return k;
        }
        if self.tlen == self.threads.len() {
            self.threads.push(String::new());
        }
        let t = &mut self.threads[self.tlen];
        t.clear();
        t.push_str(name);
        self.tlen += 1;
        self.tlen - 1
    }

    /// The node of `name` under `parent` (index plus one, 0 for a root) on thread `tid`,
    /// made when new.
    fn node(&mut self, tid: usize, parent: usize, depth: u32, name: &str) -> usize {
        if let Some(k) = self.nodes[..self.len]
            .iter()
            .position(|n| n.tid == tid && n.parent == parent && n.name == name)
        {
            return k;
        }
        if self.len == self.nodes.len() {
            self.nodes.push(Node::default());
        }
        let n = &mut self.nodes[self.len];
        n.tid = tid;
        n.parent = parent;
        n.depth = depth;
        n.name.clear();
        n.name.push_str(name);
        n.calls = 0;
        n.incl_ns = 0;
        n.child_ns = 0;
        self.len += 1;
        self.len - 1
    }

    /// Adds one call of `ns` to the node of `name` under `parent`.
    fn add(&mut self, tid: usize, parent: usize, depth: u32, name: &str, ns: i64) -> usize {
        let k = self.node(tid, parent, depth, name);
        self.nodes[k].calls += 1;
        self.nodes[k].incl_ns += ns;
        if parent > 0 {
            self.nodes[parent - 1].child_ns += ns;
        }
        k
    }

    fn read_frame(&mut self, f: &FrameRecord, cpu_threads: usize) {
        let frame_ms = (f.end_ns - f.start_ns) as f64 / 1e6;
        self.glance[0].0 += frame_ms;
        self.glance[0].1 += 1;
        let main = self.threads[..cpu_threads]
            .iter()
            .position(|t| t == MAIN_THREAD);
        let bake = self.threads[..cpu_threads]
            .iter()
            .position(|t| t == BAKE_THREAD);
        let gpu_lane = self.threads[..cpu_threads]
            .iter()
            .position(|t| t == gpu::LANE);
        let (mut main_ns, mut bake_ns, mut lane_ns) = (0i64, 0i64, 0i64);
        let mut lane_spans = false;
        let mut tid_open = u32::MAX;
        for s in &f.scopes {
            if s.tid != tid_open {
                tid_open = s.tid;
                self.path.clear();
                self.folded.clear();
            }
            while self.folded.last().is_some_and(|&d| d >= s.depth) {
                self.folded.pop();
            }
            if s.folds() {
                self.folded.push(s.depth);
                continue;
            }
            let depth = s.depth - self.folded.len() as u32;
            self.path.truncate(depth as usize);
            let tid = s.tid as usize;
            let ns = s.end_ns - s.start_ns;
            if depth == 0 {
                if Some(tid) == main {
                    main_ns += ns;
                } else if Some(tid) == bake {
                    bake_ns += ns;
                } else if Some(tid) == gpu_lane {
                    lane_ns += ns;
                    lane_spans = true;
                }
            }
            let parent = self.path.last().map_or(0, |&p| p + 1);
            let k = self.add(tid, parent, depth, &s.name, ns);
            self.path.push(k);
        }
        let mut add_glance = |k: usize, ms: f64| {
            self.glance[k].0 += ms;
            self.glance[k].1 += 1;
        };
        if main.is_some() {
            add_glance(1, main_ns as f64 / 1e6);
        }
        if bake.is_some() {
            add_glance(2, bake_ns as f64 / 1e6);
        }
        if let Some(set) = &f.gpu_ms {
            add_glance(3, set.iter().sum());
            let tid = self.thread_slot(gpu::LANE);
            for (pass, ms) in svet_render::FRAME_PASSES.iter().zip(set) {
                let name = names::NAMES
                    .iter()
                    .find(|n| n.name.strip_prefix("gpu:") == Some(pass))
                    .map_or(*pass, |n| n.name);
                self.add(tid, 0, 0, name, (ms * 1e6) as i64);
            }
        } else if lane_spans {
            add_glance(3, lane_ns as f64 / 1e6);
        }
        if let Some(ms) = f.bake_gpu_ms {
            let tid = self.thread_slot(gpu::BAKE_LANE);
            self.add(tid, 0, 0, gpu::BAKE_SPAN, (ms * 1e6) as i64);
        }
        for c in counters::of(f) {
            match self.counters.iter_mut().find(|(n, ..)| *n == c.name) {
                Some((_, sum, n)) => {
                    *sum += c.value;
                    *n += 1;
                }
                None => self.counters.push((c.name, c.value, 1)),
            }
        }
    }

    /// Orders the nodes by thread, parent and inclusive time, largest first, and notes each
    /// node's run of children in the order.
    fn sort(&mut self) {
        self.order.clear();
        self.order.extend(0..self.len);
        let nodes = &self.nodes;
        self.order.sort_unstable_by_key(|&k| {
            let n = &nodes[k];
            (n.tid, n.parent, Reverse(n.incl_ns), k)
        });
        for n in &mut self.nodes[..self.len] {
            n.kids = (0, 0);
        }
        let mut i = 0;
        while i < self.order.len() {
            let n = &self.nodes[self.order[i]];
            let (tid, parent) = (n.tid, n.parent);
            let mut j = i;
            while j < self.order.len() && {
                let m = &self.nodes[self.order[j]];
                m.tid == tid && m.parent == parent
            } {
                j += 1;
            }
            if parent > 0 {
                self.nodes[parent - 1].kids = (i, j - i);
            }
            i = j;
        }
    }

    /// The mean ms of glance figure `k` ([`GLANCE`]), `None` when no frame read had it.
    pub fn glance_ms(&self, k: usize) -> Option<f64> {
        let (sum, n) = self.glance[k];
        (n > 0).then(|| sum / f64::from(n))
    }

    /// The frames read, for the mean.
    fn per_frame(&self) -> f64 {
        self.frames.max(1) as f64
    }

    /// Writes the page's rows to `out`, a colour per row to `colours`.
    pub fn write(&self, out: &mut String, colours: &mut Vec<HudColour>) {
        match self.shown {
            Shown::Live => {
                let _ = writeln!(
                    out,
                    "profiler: live, mean of the last {} frames",
                    self.frames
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
        let _ = writeln!(
            out,
            "{:<40} {:>6} {:>8} {:>6} {:>8}",
            "thread / scope", "calls", "incl ms", "%", "self ms"
        );
        colours.push(HudColour::White);
        let frame_ns = self.glance_ms(0).unwrap_or(0.0) * 1e6;
        let mut hot: Option<usize> = None;
        for tid in 0..self.tlen {
            let start = self.order[..].partition_point(|&k| self.nodes[k].tid < tid);
            let end = self.order[..].partition_point(|&k| {
                let n = &self.nodes[k];
                n.tid < tid || (n.tid == tid && n.parent == 0)
            });
            if start == end {
                continue;
            }
            out.push_str(&self.threads[tid]);
            out.push('\n');
            colours.push(HudColour::Yellow);
            let total: i64 = self.order[start..end]
                .iter()
                .map(|&k| self.nodes[k].incl_ns)
                .sum();
            self.write_run(
                (start, end - start),
                total,
                frame_ns,
                1,
                out,
                colours,
                &mut hot,
            );
        }
        out.push_str("selected: ");
        match hot.map(|k| &self.nodes[k]) {
            Some(n) => {
                out.push_str(&n.name);
                if let Some(row) = names::lookup(&n.name) {
                    out.push_str(" - ");
                    out.push_str(row.what);
                }
            }
            None => out.push_str("none"),
        }
        out.push('\n');
        colours.push(HudColour::White);
        if !self.counters.is_empty() {
            out.push_str("counters\n");
            colours.push(HudColour::Yellow);
            for &(name, sum, n) in &self.counters {
                let v = sum / f64::from(n.max(1));
                let _ = writeln!(out, "  {name:<38} {v:>10.1}");
                colours.push(HudColour::White);
            }
        }
    }

    /// Writes the run `(at, n)` of [`Page::order`] (siblings, largest first) at `indent`, the
    /// top [`TOP_CHILDREN`] and their subtrees, the rest as one fold row; `parent_ns` is the
    /// parent's inclusive time per frame read, for the % column.
    #[allow(
        clippy::too_many_arguments,
        reason = "the recursion's state: the run, the shares' bases, the buffers and the hot row"
    )]
    fn write_run(
        &self,
        (at, n): (usize, usize),
        parent_ns: i64,
        frame_ns: f64,
        indent: usize,
        out: &mut String,
        colours: &mut Vec<HudColour>,
        hot: &mut Option<usize>,
    ) {
        let per = self.per_frame();
        let ms = |ns: i64| ns as f64 / 1e6 / per;
        for (i, &k) in self.order[at..at + n].iter().enumerate() {
            if i == TOP_CHILDREN {
                let rest = &self.order[at + i..at + n];
                let rest_ns: i64 = rest.iter().map(|&r| self.nodes[r].incl_ns).sum();
                for _ in 0..indent {
                    out.push_str("  ");
                }
                let _ = writeln!(out, "{} other entries  {:.2} ms", rest.len(), ms(rest_ns));
                colours.push(HudColour::Grey);
                break;
            }
            let node = &self.nodes[k];
            let self_ns = node.incl_ns - node.child_ns;
            if hot.is_none_or(|h| {
                let m = &self.nodes[h];
                self_ns > m.incl_ns - m.child_ns
            }) {
                *hot = Some(k);
            }
            let width = 40usize.saturating_sub(2 * indent);
            for _ in 0..indent {
                out.push_str("  ");
            }
            let shown_name = truncate(&node.name, width);
            let share = if parent_ns > 0 {
                100.0 * node.incl_ns as f64 / parent_ns as f64
            } else {
                0.0
            };
            let _ = write!(
                out,
                "{shown_name:<width$} {:>6.0} {:>8.2} {:>6.1} {:>8.2}  ",
                node.calls as f64 / per,
                ms(node.incl_ns),
                share,
                ms(self_ns),
            );
            let cells = if frame_ns > 0.0 {
                (node.incl_ns as f64 / per / frame_ns * BAR_CELLS as f64)
                    .round()
                    .clamp(0.0, BAR_CELLS as f64) as usize
            } else {
                0
            };
            for _ in 0..cells {
                out.push('#');
            }
            out.push('\n');
            colours.push(HudColour::White);
            if node.kids.1 > 0 {
                self.write_run(
                    node.kids,
                    node.incl_ns,
                    frame_ns,
                    indent + 1,
                    out,
                    colours,
                    hot,
                );
            }
        }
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

/// `s` cut to at most `width` characters.
fn truncate(s: &str, width: usize) -> &str {
    match s.char_indices().nth(width) {
        Some((at, _)) => &s[..at],
        None => s,
    }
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
