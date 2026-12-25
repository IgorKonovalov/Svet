//! The Chrome trace writer: a [`Dump`] as the Trace Event Format's JSON array, which Perfetto
//! and `chrome://tracing` open. One `M` (metadata) event names each thread; one `X` (complete)
//! event a scope, with `ts` and `dur` in microseconds from the dump's first frame start, `pid`
//! the process, `tid` the thread's index in [`Dump::threads`], `cat` the scope's [`super::Category`]
//! and `args.thread` the thread's name. The GPU lanes ([`super::gpu`]) follow the CPU threads:
//! their spans carry `cat` `gpu`, `args.placement` ([`super::gpu::PLACEMENT`]) and `args.ms`,
//! the duration as the timer handed it over. A budget scope's overrun ([`super::Mark`]) is an
//! `i` (instant) event named `over: <scope>` on its thread, with `args.ms` and `args.line_ms`.
//! A frame's allocation count ([`super::alloc`]) is a `C` (counter) event named `allocs` at
//! the frame's start, on thread 0, with `args.allocs` (the count) and `args.bytes`. Each
//! counter the frame loop filed for the frame ([`super::counters`]) is a `C` event of its name
//! at the frame's start, on thread 0, with `args.value`.
//!
//! [`trace_with`] can fold a run: more than [`FOLD_CALLS`] calls of one scope under one parent
//! (one thread's outermost scopes share a parent) in one frame become one event, named as the
//! scope, spanning the first call's start to the last call's end, with `args.calls`,
//! `args.total_ms` (the calls' summed time) and `args.max_ms`. The calls' children are read
//! as the children of that one event, so a run under the run folds too.

use super::{Dump, ScopeRecord, gpu};
use crate::report::write_json_string;
use std::borrow::Cow;
use std::fmt::Write;

/// The most calls of one scope under one parent in a frame that [`trace_with`] writes one by
/// one when it folds; more become one event.
pub const FOLD_CALLS: usize = 64;

/// The trace of `dump` as process `pid`, every scope its own event.
pub fn trace(dump: &Dump, pid: u32) -> String {
    trace_with(dump, pid, false)
}

/// The trace of `dump` as process `pid`, with each frame's runs folded when `fold` is set.
pub fn trace_with(dump: &Dump, pid: u32, fold: bool) -> String {
    let origin = dump.frames.iter().map(|f| f.start_ns).min().unwrap_or(0);
    let mut out = String::from("[\n");
    let mut first = true;
    let mut sep = |out: &mut String| {
        if !first {
            out.push_str(",\n");
        }
        first = false;
    };
    let lanes = gpu::lanes(dump);
    let threads: Vec<String> = dump
        .threads
        .iter()
        .cloned()
        .chain(gpu::lane_names(dump))
        .collect();
    for (tid, name) in threads.iter().enumerate() {
        sep(&mut out);
        let _ = write!(
            out,
            r#"{{"name":"thread_name","ph":"M","pid":{pid},"tid":{tid},"args":{{"name":"#
        );
        write_json_string(&mut out, name);
        out.push_str("}}");
    }
    for frame in &dump.frames {
        if let Some(a) = frame.allocs {
            sep(&mut out);
            let _ = write!(
                out,
                r#"{{"name":"allocs","cat":"app","ph":"C","ts":{:.3},"pid":{pid},"tid":0,"args":{{"allocs":{},"bytes":{}}}}}"#,
                micros(frame.start_ns - origin),
                a.count,
                a.bytes,
            );
        }
        for k in &frame.counters {
            sep(&mut out);
            out.push_str(r#"{"name":"#);
            write_json_string(&mut out, k.name);
            let _ = write!(
                out,
                r#","cat":"app","ph":"C","ts":{:.3},"pid":{pid},"tid":0,"args":{{"value":{}}}}}"#,
                micros(frame.start_ns - origin),
                k.value,
            );
        }
        for e in events(&frame.scopes, fold) {
            sep(&mut out);
            event(&mut out, &e.scope, origin, pid, &threads);
            if let Some(r) = e.run {
                let _ = write!(
                    out,
                    r#","calls":{},"total_ms":{},"max_ms":{}"#,
                    r.calls,
                    r.total_ns as f64 / 1e6,
                    r.max_ns as f64 / 1e6,
                );
            }
            out.push_str("}}");
        }
        for g in gpu::spans(frame, lanes) {
            sep(&mut out);
            event(&mut out, &g.scope, origin, pid, &threads);
            out.push_str(r#","placement":"#);
            write_json_string(&mut out, gpu::PLACEMENT);
            // `{}` writes the shortest text that reads back as the same `f64`, no exponent.
            let _ = write!(out, r#","ms":{}}}}}"#, g.ms);
        }
    }
    for m in &dump.marks {
        sep(&mut out);
        out.push_str(r#"{"name":"#);
        write_json_string(&mut out, &format!("over: {}", m.scope));
        let _ = write!(
            out,
            r#","cat":"app","ph":"i","s":"t","ts":{:.3},"pid":{pid},"tid":{},"args":{{"thread":"#,
            micros(m.at_ns - origin),
            m.tid,
        );
        write_json_string(
            &mut out,
            threads.get(m.tid as usize).map_or("", String::as_str),
        );
        let _ = write!(out, r#","ms":{},"line_ms":{}}}}}"#, m.ms, m.line_ms);
    }
    out.push_str("\n]\n");
    out
}

/// One `X` event: a scope, or a folded run of one.
struct Event<'a> {
    scope: Cow<'a, ScopeRecord>,
    run: Option<Run>,
}

/// A folded run's figures.
struct Run {
    calls: usize,
    total_ns: i64,
    max_ns: i64,
}

/// A frame's scopes as events: each its own, or with every run folded when `fold` is set. The
/// events keep the scopes' order, a folded run at its first call's place.
fn events(scopes: &[ScopeRecord], fold: bool) -> Vec<Event<'_>> {
    if !fold {
        return scopes
            .iter()
            .map(|s| Event {
                scope: Cow::Borrowed(s),
                run: None,
            })
            .collect();
    }
    // Each scope's children, and each thread's outermost scopes, from the pre-order stream:
    // a scope's parent is the last open scope of its thread one level up.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); scopes.len()];
    let mut roots: Vec<(u32, Vec<usize>)> = Vec::new();
    let mut open: Vec<(u32, Vec<usize>)> = Vec::new();
    for (i, s) in scopes.iter().enumerate() {
        let stack = match open.iter().position(|(t, _)| *t == s.tid) {
            Some(k) => &mut open[k].1,
            None => {
                open.push((s.tid, Vec::new()));
                &mut open.last_mut().expect("pushed").1
            }
        };
        stack.truncate(s.depth as usize);
        match stack.last() {
            Some(&p) => children[p].push(i),
            None => match roots.iter_mut().find(|(t, _)| *t == s.tid) {
                Some((_, r)) => r.push(i),
                None => roots.push((s.tid, vec![i])),
            },
        }
        stack.push(i);
    }
    let mut out = Vec::with_capacity(scopes.len());
    for (_, r) in &roots {
        fold_siblings(scopes, &children, r, &mut out);
    }
    out
}

/// Writes `siblings` (scopes under one parent, in order) and their subtrees to `out`, each
/// name with more than [`FOLD_CALLS`] calls as one folded event followed by its calls'
/// children, read as siblings.
fn fold_siblings<'a>(
    scopes: &'a [ScopeRecord],
    children: &[Vec<usize>],
    siblings: &[usize],
    out: &mut Vec<Event<'a>>,
) {
    let mut calls: Vec<(&str, usize)> = Vec::new();
    for &i in siblings {
        let name: &str = &scopes[i].name;
        match calls.iter_mut().find(|(n, _)| *n == name) {
            Some((_, c)) => *c += 1,
            None => calls.push((name, 1)),
        }
    }
    let mut written: Vec<&str> = Vec::new();
    for &i in siblings {
        let s = &scopes[i];
        let runs = calls
            .iter()
            .any(|&(n, c)| n == s.name.as_ref() && c > FOLD_CALLS);
        if !runs {
            out.push(Event {
                scope: Cow::Borrowed(s),
                run: None,
            });
            fold_siblings(scopes, children, &children[i], out);
            continue;
        }
        if written.contains(&s.name.as_ref()) {
            continue;
        }
        written.push(&s.name);
        let members: Vec<usize> = siblings
            .iter()
            .copied()
            .filter(|&j| scopes[j].name == s.name)
            .collect();
        let durs = members
            .iter()
            .map(|&j| scopes[j].end_ns - scopes[j].start_ns);
        let run = Run {
            calls: members.len(),
            total_ns: durs.clone().sum(),
            max_ns: durs.max().unwrap_or(0),
        };
        out.push(Event {
            scope: Cow::Owned(ScopeRecord {
                start_ns: members
                    .iter()
                    .map(|&j| scopes[j].start_ns)
                    .min()
                    .unwrap_or(0),
                end_ns: members.iter().map(|&j| scopes[j].end_ns).max().unwrap_or(0),
                ..s.clone()
            }),
            run: Some(run),
        });
        let under: Vec<usize> = members
            .iter()
            .flat_map(|&j| children[j].iter().copied())
            .collect();
        fold_siblings(scopes, children, &under, out);
    }
}

/// An `X` event of `s` up to its `args.thread`, leaving `args` open.
fn event(out: &mut String, s: &ScopeRecord, origin: i64, pid: u32, threads: &[String]) {
    out.push_str(r#"{"name":"#);
    write_json_string(out, &s.name);
    let _ = write!(
        out,
        r#","cat":"{}","ph":"X","ts":{:.3},"dur":{:.3},"pid":{pid},"tid":{},"args":{{"thread":"#,
        s.cat.name(),
        micros(s.start_ns - origin),
        micros(s.end_ns - s.start_ns),
        s.tid,
    );
    let thread = threads.get(s.tid as usize).map_or("", String::as_str);
    write_json_string(out, thread);
}

/// Nanoseconds as microseconds.
fn micros(ns: i64) -> f64 {
    ns as f64 / 1e3
}

#[cfg(test)]
mod tests {
    use super::super::{Category, Dump, FrameRecord, ScopeRecord};
    use super::{trace, trace_with};
    use crate::report::json::{self, Value};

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

    /// A hand-built dump: microseconds from the first frame's start, the thread's name in
    /// both the metadata event and the scope's args, and a name with a quote escaped.
    #[test]
    fn writes_x_events_in_microseconds_from_the_first_frame() {
        let dump = Dump {
            frames: vec![FrameRecord {
                index: 7,
                start_ns: 1_000_000,
                end_ns: 4_000_000,
                scopes: vec![
                    scope(0, "frame", 1_000_000, 4_000_000, 0),
                    scope(0, "say \"hi\"", 2_500_000, 3_000_000, 1),
                ],
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }],
            threads: vec!["main".to_owned()],
            marks: Vec::new(),
        };
        let v = json::parse(&trace(&dump, 42)).unwrap();
        let events = v.as_array().unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].get("ph"), Some(&Value::Str("M".into())));
        assert_eq!(
            events[0].get("args").and_then(|a| a.get("name")),
            Some(&Value::Str("main".into()))
        );
        let child = &events[2];
        assert_eq!(child.get("name"), Some(&Value::Str("say \"hi\"".into())));
        assert_eq!(child.get("ts").and_then(Value::as_f64), Some(1500.0));
        assert_eq!(child.get("dur").and_then(Value::as_f64), Some(500.0));
        assert_eq!(child.get("pid").and_then(Value::as_f64), Some(42.0));
        assert_eq!(child.get("tid").and_then(Value::as_f64), Some(0.0));
        assert_eq!(child.get("cat"), Some(&Value::Str("app".into())));
        assert_eq!(
            child.get("args").and_then(|a| a.get("thread")),
            Some(&Value::Str("main".into()))
        );
    }

    /// One frame on `main`: `frame` with 1200 calls of `staging belt: write` under `upload`
    /// (call `i` lasting `1000 + i` ns, each with one `copy` under it), then 3 calls of
    /// `light`, the frame's tail.
    fn a_run_of_1200() -> Dump {
        let mut scopes = vec![
            scope(0, "frame", 0, 10_000_000, 0),
            scope(0, "upload", 0, 5_000_000, 1),
        ];
        for i in 0..1200_i64 {
            let start = 1000 + i * 3000;
            scopes.push(scope(0, "staging belt: write", start, start + 1000 + i, 2));
            scopes.push(scope(0, "copy", start, start + 10, 3));
        }
        for i in 0..3_i64 {
            let start = 6_000_000 + i * 1000;
            scopes.push(scope(0, "light", start, start + 500, 1));
        }
        Dump {
            frames: vec![FrameRecord {
                index: 0,
                start_ns: 0,
                end_ns: 10_000_000,
                scopes,
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }],
            threads: vec!["main".to_owned()],
            marks: Vec::new(),
        }
    }

    fn named<'a>(events: &'a [Value], name: &str) -> Vec<&'a Value> {
        events
            .iter()
            .filter(|e| e.get("name") == Some(&Value::Str(name.into())))
            .collect()
    }

    fn arg(e: &Value, key: &str) -> Option<f64> {
        e.get("args")
            .and_then(|a| a.get(key))
            .and_then(Value::as_f64)
    }

    /// 1200 calls under one parent fold into one event: from the first call's start (1 us) to
    /// the last's end (1000 + 1199 * 3000 + 2199 ns), `calls` 1200, `total_ms` the summed
    /// time (1200 * 1000 + 0 + ... + 1199 ns = 1 919 400 ns), `max_ms` the last call's
    /// 2199 ns; their 1200 `copy` children fold under it in turn. The 3 `light` calls stay
    /// 3 events. With every call asked for (`trace`, `--profiler-dump-all`) the trace holds
    /// 1200 events of the scope and no `calls` arg.
    #[test]
    fn a_run_of_1200_calls_folds_into_one_event_unless_every_call_is_asked_for() {
        let dump = a_run_of_1200();
        let v = json::parse(&trace_with(&dump, 1, true)).unwrap();
        let events = v.as_array().unwrap();
        let writes = named(events, "staging belt: write");
        assert_eq!(writes.len(), 1);
        let w = writes[0];
        assert_eq!(w.get("ph"), Some(&Value::Str("X".into())));
        assert_eq!(w.get("ts").and_then(Value::as_f64), Some(1.0));
        let end_ns = 1000 + 1199 * 3000 + 2199;
        assert_eq!(
            w.get("dur").and_then(Value::as_f64),
            Some((end_ns - 1000) as f64 / 1e3)
        );
        assert_eq!(arg(w, "calls"), Some(1200.0));
        assert_eq!(arg(w, "total_ms"), Some(1_919_400.0 / 1e6));
        assert_eq!(arg(w, "max_ms"), Some(2199.0 / 1e6));
        let copies = named(events, "copy");
        assert_eq!(copies.len(), 1);
        assert_eq!(arg(copies[0], "calls"), Some(1200.0));
        assert_eq!(arg(copies[0], "total_ms"), Some(12_000.0 / 1e6));
        let lights = named(events, "light");
        assert_eq!(lights.len(), 3);
        assert!(lights.iter().all(|e| arg(e, "calls").is_none()));
        // thread_name, frame, upload, the run, its children's run, 3 lights.
        assert_eq!(events.len(), 8);

        let v = json::parse(&trace(&dump, 1)).unwrap();
        let events = v.as_array().unwrap();
        let writes = named(events, "staging belt: write");
        assert_eq!(writes.len(), 1200);
        assert!(writes.iter().all(|e| arg(e, "calls").is_none()));
        assert_eq!(named(events, "copy").len(), 1200);
    }

    /// 64 calls is the most that stay one by one; each thread's outermost scopes share their
    /// own parent, so 66 outermost calls split 40, 1 and 25 over three threads fold on none.
    #[test]
    fn sixty_four_calls_stay_and_each_thread_is_its_own_parent() {
        let mut dump = a_run_of_1200();
        let f = &mut dump.frames[0];
        f.scopes.truncate(2);
        for i in 0..64_i64 {
            f.scopes.push(scope(0, "w", i * 10, i * 10 + 5, 2));
        }
        for i in 0..40_i64 {
            f.scopes.push(scope(1, "t", i * 10, i * 10 + 5, 0));
        }
        f.scopes.push(scope(0, "t", 0, 5, 0));
        for i in 0..25_i64 {
            f.scopes.push(scope(2, "t", i * 10, i * 10 + 5, 0));
        }
        dump.threads = vec!["main".into(), "a".into(), "b".into()];
        let v = json::parse(&trace_with(&dump, 1, true)).unwrap();
        let events = v.as_array().unwrap();
        assert_eq!(named(events, "w").len(), 64);
        assert_eq!(named(events, "t").len(), 66);
        assert!(events.iter().all(|e| arg(e, "calls").is_none()));
    }

    #[test]
    fn an_empty_dump_is_an_empty_array() {
        let v = json::parse(&trace(&Dump::default(), 1)).unwrap();
        assert_eq!(v.as_array().map(<[Value]>::len), Some(0));
    }
}
