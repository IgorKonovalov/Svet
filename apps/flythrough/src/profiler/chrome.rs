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

use super::{Dump, ScopeRecord, gpu};
use crate::report::write_json_string;
use std::fmt::Write;

/// The trace of `dump` as process `pid`.
pub fn trace(dump: &Dump, pid: u32) -> String {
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
        for s in &frame.scopes {
            sep(&mut out);
            event(&mut out, s, origin, pid, &threads);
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
    use super::trace;
    use crate::report::json::{self, Value};

    fn scope(tid: u32, name: &str, start_ns: i64, end_ns: i64, depth: u32) -> ScopeRecord {
        ScopeRecord {
            tid,
            name: name.to_owned(),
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

    #[test]
    fn an_empty_dump_is_an_empty_array() {
        let v = json::parse(&trace(&Dump::default(), 1)).unwrap();
        assert_eq!(v.as_array().map(<[Value]>::len), Some(0));
    }
}
