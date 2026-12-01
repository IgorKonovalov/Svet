//! `run.json`'s `scopes_top`: the [`SCOPES_TOP`] scope paths by per-frame self p50, read from
//! the same [`Aggregate`] as `tree.txt`. `null` in a run without a collector (a build without
//! the `profiler` feature, or no `--profiler-dump`), like `peak_rss_bytes` where it is unknown.
//! Beside it, `allocs_per_frame_p50` and `allocs_per_frame_max` ([`AllocsTop`]) read the same
//! frames' allocation counts.

use super::Dump;
use super::tree::Aggregate;
use crate::report::{nearest_rank, write_json_string};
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

/// The allocations per frame over a dump's frames that carry a count ([`super::alloc`]): the
/// nearest-rank p50 (`report::nearest_rank`) and the max.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocsTop {
    pub p50: u64,
    pub max: u64,
}

/// [`AllocsTop`] of `dump`'s frames; `None` when no frame carries a count.
pub fn allocs_top(dump: &Dump) -> Option<AllocsTop> {
    let mut counts: Vec<u64> = dump
        .frames
        .iter()
        .filter_map(|f| f.allocs.map(|a| a.count))
        .collect();
    counts.sort_unstable();
    let max = *counts.last()?;
    Some(AllocsTop {
        p50: nearest_rank(&counts, 50.0),
        max,
    })
}

/// Appends a count, or `null`.
pub fn write_count(out: &mut String, v: Option<u64>) {
    match v {
        Some(v) => {
            let _ = write!(out, "{v}");
        }
        None => out.push_str("null"),
    }
}
