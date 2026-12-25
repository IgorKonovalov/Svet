//! The text tree: a [`Dump`]'s engine view aggregated per scope path over its frames, written
//! as `tree.txt`. One [`Row`] per path (`frame / sync / light_place` on a thread): calls,
//! total, self (total less its children's totals) and the longest call, and the per-frame self
//! time's p50 and p99 by nearest rank over every dumped frame (0 in a frame the scope did not
//! run in). `run.json`'s `scopes_top` ([`super::report`]) reads the same [`Aggregate`].
//!
//! `scripts/profile-top.mjs` parses the file: a `thread NAME` line opens each thread's rows,
//! a row is six numbers, two spaces, two spaces of indent per depth and the scope's name, and
//! the `hot list:` line ends the tree.

use super::Dump;
use crate::report::nearest_rank;
use std::collections::HashMap;
use std::fmt::Write;

/// The rows the hot list under the tree holds.
pub const HOT: usize = 25;

/// One scope path on one thread, over the dump's frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The thread's index in [`Aggregate::threads`].
    pub tid: u32,
    /// The parent row's index in [`Aggregate::rows`]; `None` for a thread's outermost scope.
    pub parent: Option<usize>,
    /// The scope names from the thread's outermost scope to this one.
    pub path: Vec<String>,
    pub calls: u64,
    pub total_ns: i64,
    pub self_ns: i64,
    /// The longest single call, its total.
    pub max_ns: i64,
    pub self_p50_ms: f64,
    pub self_p99_ms: f64,
}

impl Row {
    /// The path as the tree's hot list and `scopes_top` name it: `frame / sync / light_place`.
    pub fn name(&self) -> String {
        self.path.join(" / ")
    }

    /// The scope's own name, the path's last.
    pub fn leaf(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }
}

/// A dump's scopes per path, rows in the order their paths were first seen.
#[derive(Clone, Debug, PartialEq)]
pub struct Aggregate {
    pub frames: usize,
    pub threads: Vec<String>,
    pub rows: Vec<Row>,
}

fn ms(ns: i64) -> f64 {
    ns as f64 / 1e6
}

impl Aggregate {
    /// Aggregates `dump` as it is: the caller passes [`Dump::engine_view`] for the engine's
    /// tree. A thread's scopes are read in stream order (a parent before its children, depth
    /// from 0), so a scope's parent is the nearest earlier scope on its thread one level up.
    pub fn of(dump: &Dump) -> Self {
        let mut rows: Vec<Row> = Vec::new();
        let mut index: HashMap<(u32, Option<usize>, std::sync::Arc<str>), usize> = HashMap::new();
        // Per row, its self time in each frame read so far.
        let mut series: Vec<Vec<i64>> = Vec::new();
        for (k, frame) in dump.frames.iter().enumerate() {
            let mut this: Vec<i64> = vec![0; rows.len()];
            // The open scopes on the current thread: (depth, row).
            let mut stack: Vec<(u32, usize)> = Vec::new();
            let mut tid = None;
            for s in &frame.scopes {
                if tid != Some(s.tid) {
                    stack.clear();
                    tid = Some(s.tid);
                }
                while stack.last().is_some_and(|&(d, _)| d >= s.depth) {
                    stack.pop();
                }
                let parent = stack.last().map(|&(_, r)| r);
                let row = *index
                    .entry((s.tid, parent, std::sync::Arc::clone(&s.name)))
                    .or_insert_with(|| {
                        let mut path = parent.map_or_else(Vec::new, |p| rows[p].path.clone());
                        path.push(s.name.to_string());
                        rows.push(Row {
                            tid: s.tid,
                            parent,
                            path,
                            calls: 0,
                            total_ns: 0,
                            self_ns: 0,
                            max_ns: 0,
                            self_p50_ms: 0.0,
                            self_p99_ms: 0.0,
                        });
                        series.push(vec![0; k]);
                        this.push(0);
                        rows.len() - 1
                    });
                let dur = s.end_ns - s.start_ns;
                let r = &mut rows[row];
                r.calls += 1;
                r.total_ns += dur;
                r.max_ns = r.max_ns.max(dur);
                this[row] += dur;
                if let Some(p) = parent {
                    this[p] -= dur;
                }
                stack.push((s.depth, row));
            }
            for (s, v) in series.iter_mut().zip(this) {
                s.push(v);
            }
        }
        for (r, s) in rows.iter_mut().zip(series) {
            r.self_ns = s.iter().sum();
            let mut v: Vec<f64> = s.into_iter().map(ms).collect();
            v.sort_by(f64::total_cmp);
            if !v.is_empty() {
                r.self_p50_ms = nearest_rank(&v, 50.0);
                r.self_p99_ms = nearest_rank(&v, 99.0);
            }
        }
        Self {
            frames: dump.frames.len(),
            threads: dump.threads.clone(),
            rows,
        }
    }

    /// The thread's name of `row`.
    pub fn thread(&self, row: &Row) -> &str {
        self.threads
            .get(row.tid as usize)
            .map_or("", String::as_str)
    }

    /// The rows by self total, largest first (ties by path), at most `n`.
    pub fn hot(&self, n: usize) -> Vec<&Row> {
        let mut v: Vec<&Row> = self.rows.iter().collect();
        v.sort_by(|a, b| b.self_ns.cmp(&a.self_ns).then_with(|| a.path.cmp(&b.path)));
        v.truncate(n);
        v
    }

    /// Calls per dumped frame of `row`.
    pub fn calls_per_frame(&self, row: &Row) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            row.calls as f64 / self.frames as f64
        }
    }

    /// `tree.txt`: a header, each thread's rows as a tree (siblings by self total), then the
    /// [`HOT`] rows by self total, each as `[thread] path`.
    pub fn text(&self) -> String {
        let mut o = String::new();
        let _ = writeln!(
            o,
            "profiler tree: {} frames, {} threads; wgpu's scopes folded into the scope that called them",
            self.frames,
            self.threads.len()
        );
        o.push_str(
            "columns: calls; total, self and max (one call) ms over the frames; self p50 and p99 ms per frame; siblings by self total\n",
        );
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); self.rows.len()];
        let mut roots: Vec<Vec<usize>> = vec![Vec::new(); self.threads.len()];
        for (i, r) in self.rows.iter().enumerate() {
            match r.parent {
                Some(p) => children[p].push(i),
                None => {
                    if let Some(t) = roots.get_mut(r.tid as usize) {
                        t.push(i);
                    }
                }
            }
        }
        let by_self = |v: &mut Vec<usize>| {
            v.sort_by(|&a, &b| {
                let (a, b) = (&self.rows[a], &self.rows[b]);
                b.self_ns.cmp(&a.self_ns).then_with(|| a.path.cmp(&b.path))
            });
        };
        children.iter_mut().for_each(by_self);
        for (tid, mut top) in roots.into_iter().enumerate() {
            if top.is_empty() {
                continue;
            }
            by_self(&mut top);
            let _ = writeln!(o, "\nthread {}", self.threads[tid]);
            o.push_str(
                "     calls     total_ms      self_ms     max_ms   self_p50   self_p99  scope\n",
            );
            let mut open: Vec<usize> = top.into_iter().rev().collect();
            while let Some(i) = open.pop() {
                let r = &self.rows[i];
                let _ = writeln!(
                    o,
                    "{:>10} {:>12.3} {:>12.3} {:>10.3} {:>10.3} {:>10.3}  {}{}",
                    r.calls,
                    ms(r.total_ns),
                    ms(r.self_ns),
                    ms(r.max_ns),
                    r.self_p50_ms,
                    r.self_p99_ms,
                    "  ".repeat(r.path.len() - 1),
                    r.leaf()
                );
                open.extend(children[i].iter().rev());
            }
        }
        let _ = writeln!(o, "\nhot list: the {HOT} scopes by self total");
        o.push_str("     self_ms   self_p50   self_p99  calls/frame  scope\n");
        for r in self.hot(HOT) {
            let _ = writeln!(
                o,
                "{:>12.3} {:>10.3} {:>10.3} {:>12.2}  [{}] {}",
                ms(r.self_ns),
                r.self_p50_ms,
                r.self_p99_ms,
                self.calls_per_frame(r),
                self.thread(r),
                r.name()
            );
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Category, Dump, FrameRecord, ScopeRecord};
    use super::Aggregate;

    fn scope(tid: u32, name: &str, start_ns: i64, end_ns: i64, depth: u32) -> ScopeRecord {
        ScopeRecord {
            tid,
            name: name.into(),
            cat: Category::App,
            start_ns,
            end_ns,
            depth,
        }
    }

    /// Two frames: `frame` (10 ms) holding `a` (4 ms, which holds `b`, 1 ms) and `a` again
    /// (2 ms) in the first; in the second `frame` (6 ms) alone, and a second thread's `w`
    /// (3 ms). Self is total less the direct children's; a path's calls in one frame add up;
    /// a frame the scope missed counts 0 in its per-frame series.
    #[test]
    fn self_time_is_total_less_children_and_absent_frames_count_zero() {
        let dump = Dump {
            frames: vec![
                FrameRecord {
                    index: 0,
                    start_ns: 0,
                    end_ns: 10_000_000,
                    scopes: vec![
                        scope(0, "frame", 0, 10_000_000, 0),
                        scope(0, "a", 0, 4_000_000, 1),
                        scope(0, "b", 0, 1_000_000, 2),
                        scope(0, "a", 5_000_000, 7_000_000, 1),
                    ],
                    gpu_ms: None,
                    bake_gpu_ms: None,
                    allocs: None,
                    counters: Vec::new(),
                },
                FrameRecord {
                    index: 1,
                    start_ns: 10_000_000,
                    end_ns: 16_000_000,
                    scopes: vec![
                        scope(0, "frame", 10_000_000, 16_000_000, 0),
                        scope(1, "w", 10_000_000, 13_000_000, 0),
                    ],
                    gpu_ms: None,
                    bake_gpu_ms: None,
                    allocs: None,
                    counters: Vec::new(),
                },
            ],
            threads: vec!["main".to_owned(), "worker".to_owned()],
            marks: Vec::new(),
        };
        let agg = Aggregate::of(&dump);
        let rows: Vec<(String, u64, i64, i64, i64, f64, f64)> = agg
            .rows
            .iter()
            .map(|r| {
                (
                    format!("[{}] {}", agg.thread(r), r.name()),
                    r.calls,
                    r.total_ns,
                    r.self_ns,
                    r.max_ns,
                    r.self_p50_ms,
                    r.self_p99_ms,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "[main] frame".into(),
                    2,
                    16_000_000,
                    10_000_000,
                    10_000_000,
                    4.0,
                    6.0
                ),
                (
                    "[main] frame / a".into(),
                    2,
                    6_000_000,
                    5_000_000,
                    4_000_000,
                    0.0,
                    5.0
                ),
                (
                    "[main] frame / a / b".into(),
                    1,
                    1_000_000,
                    1_000_000,
                    1_000_000,
                    0.0,
                    1.0
                ),
                (
                    "[worker] w".into(),
                    1,
                    3_000_000,
                    3_000_000,
                    3_000_000,
                    0.0,
                    3.0
                ),
            ]
        );
        let hot: Vec<String> = agg.hot(2).iter().map(|r| r.name()).collect();
        assert_eq!(hot, ["frame", "frame / a"]);
    }
}
