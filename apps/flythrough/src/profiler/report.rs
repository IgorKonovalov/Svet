//! `run.json`'s `scopes_top`: the [`SCOPES_TOP`] scope paths by per-frame self p50, read from
//! the same [`Aggregate`] as `tree.txt`. `null` in a run without a collector (a build without
//! the `profiler` feature, or no `--profiler-dump`), like `peak_rss_bytes` where it is unknown.

use super::tree::Aggregate;
use crate::report::write_json_string;
use std::fmt::Write;

/// The rows `scopes_top` holds.
pub const SCOPES_TOP: usize = 20;

/// One `scopes_top` row: the scope's path (`frame / sync / light_place`), its thread's name,
/// its per-frame self p50 and p99 in ms, and its calls per frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopeTop {
    pub name: String,
    pub thread: String,
    pub self_p50_ms: f64,
    pub self_p99_ms: f64,
    pub calls_per_frame: f64,
}

/// The [`SCOPES_TOP`] rows of `agg` by self p50, largest first; ties by self total, then path.
pub fn scopes_top(agg: &Aggregate) -> Vec<ScopeTop> {
    let mut rows: Vec<_> = agg.rows.iter().collect();
    rows.sort_by(|a, b| {
        b.self_p50_ms
            .total_cmp(&a.self_p50_ms)
            .then_with(|| b.self_ns.cmp(&a.self_ns))
            .then_with(|| a.path.cmp(&b.path))
    });
    rows.into_iter()
        .take(SCOPES_TOP)
        .map(|r| ScopeTop {
            name: r.name(),
            thread: agg.thread(r).to_owned(),
            self_p50_ms: r.self_p50_ms,
            self_p99_ms: r.self_p99_ms,
            calls_per_frame: agg.calls_per_frame(r),
        })
        .collect()
}

/// A JSON number with three decimals, `null` when not finite.
fn number(out: &mut String, v: f64) {
    if v.is_finite() {
        let _ = write!(out, "{v:.3}");
    } else {
        out.push_str("null");
    }
}

/// Appends `scopes_top`'s value: an array of row objects, or `null`.
pub fn write_json(out: &mut String, top: Option<&[ScopeTop]>) {
    let Some(top) = top else {
        out.push_str("null");
        return;
    };
    out.push('[');
    for (i, t) in top.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str("{\"name\": ");
        write_json_string(out, &t.name);
        out.push_str(", \"thread\": ");
        write_json_string(out, &t.thread);
        for (key, v) in [
            ("self_p50_ms", t.self_p50_ms),
            ("self_p99_ms", t.self_p99_ms),
            ("calls_per_frame", t.calls_per_frame),
        ] {
            let _ = write!(out, ", \"{key}\": ");
            number(out, v);
        }
        out.push('}');
    }
    out.push(']');
}
