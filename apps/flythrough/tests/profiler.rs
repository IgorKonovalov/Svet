//! The frame profiler's exporter on frames puffin recorded (feature `profiler`): a loop of
//! scopes shaped like the fly-through's frame (`frame`, with `encode` inside), collected by
//! `flythrough::profiler::Collector`, written as `trace.json` and read back. CPU only.

use flythrough::profiler::{Collector, Dump};
use flythrough::report::json::{self, Value};
use std::hint::black_box;

/// The frames the loop runs.
const FRAMES: usize = 24;

/// puffin's profiler is one per process: the tests take it in turn when they share one.
static PUFFIN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn take_puffin() -> std::sync::MutexGuard<'static, ()> {
    PUFFIN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Work for a scope to time: a sum the optimizer cannot drop.
fn work(n: u64) -> u64 {
    (0..black_box(n)).fold(0u64, |a, i| black_box(a.wrapping_mul(31).wrapping_add(i)))
}

/// `FRAMES` frames the way the fly-through marks them: the frame closes
/// (`finish_frame!`) at the top of the next one, before its `frame` scope opens; the dump
/// closes the last.
fn record() -> Dump {
    let collector = Collector::start();
    for _ in 0..FRAMES {
        profiling::finish_frame!();
        profiling::scope!("frame");
        black_box(work(2_000));
        {
            profiling::scope!("encode");
            black_box(work(20_000));
        }
        black_box(work(2_000));
    }
    collector.dump()
}

fn num(e: &Value, key: &str) -> f64 {
    e.get(key)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("event without a numeric {key}: {e:?}"))
}

fn text<'a>(e: &'a Value, key: &str) -> &'a str {
    e.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("event without a string {key}: {e:?}"))
}

/// Every event is a Chrome trace event (`M` names the thread; `X` carries `name`, `ts`, `dur`,
/// `pid`, `tid`); the `frame` scopes number the frames run, one per dumped frame, and each
/// `encode` lies inside a `frame` on its thread.
#[test]
fn the_trace_holds_one_frame_scope_per_frame_with_encode_inside() {
    let _puffin = take_puffin();
    let dump = record();
    // puffin names a thread by `std::thread::current().name()`: the harness names the test's
    // thread after the test.
    let thread = std::thread::current().name().unwrap().to_owned();
    assert_eq!(dump.frames.len(), FRAMES, "one dumped frame per frame run");
    assert_eq!(
        dump.threads,
        std::slice::from_ref(&thread),
        "the test's one thread"
    );

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-trace");
    let path = dump.write(&dir).unwrap();
    let events = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let events = events.as_array().unwrap();

    let pid = f64::from(std::process::id());
    let mut frames = Vec::new();
    let mut encodes = Vec::new();
    for e in events {
        match text(e, "ph") {
            "M" => {
                assert_eq!(text(e, "name"), "thread_name");
                assert_eq!(num(e, "tid"), 0.0);
                assert_eq!(
                    e.get("args").and_then(|a| a.get("name")),
                    Some(&Value::Str(thread.clone()))
                );
            }
            "X" => {
                assert_eq!(num(e, "pid"), pid);
                assert_eq!(num(e, "tid"), 0.0);
                let (ts, dur) = (num(e, "ts"), num(e, "dur"));
                assert!(ts >= 0.0 && dur >= 0.0, "ts {ts}, dur {dur}");
                assert_eq!(
                    e.get("args").and_then(|a| a.get("thread")),
                    Some(&Value::Str(thread.clone()))
                );
                match text(e, "name") {
                    "frame" => frames.push((ts, ts + dur)),
                    "encode" => encodes.push((ts, ts + dur)),
                    other => panic!("a scope the loop did not open: {other}"),
                }
            }
            other => panic!("an event of phase {other}"),
        }
    }
    assert_eq!(frames.len(), FRAMES, "frame scopes");
    assert_eq!(encodes.len(), FRAMES, "encode scopes");
    for (i, &(s, e)) in encodes.iter().enumerate() {
        let (fs, fe) = frames[i];
        assert!(
            fs <= s && e <= fe,
            "encode {i} [{s}, {e}] outside its frame [{fs}, {fe}]"
        );
    }
}

/// The thread a test's worker scope runs on, named so its lane is.
const WORKER: &str = "profiler test worker";

/// Four frames on the test's thread, a `frame` scope with a `wgpu_core::`-named scope inside
/// (an engine scope under it), and in frame 2 a named thread's `work` scope.
fn record_two_threads() -> Dump {
    let collector = Collector::start();
    for k in 0..4 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        {
            profiling::scope!("wgpu_core::Queue::submit");
            black_box(work(2_000));
            {
                profiling::scope!("under wgpu");
                black_box(work(2_000));
            }
        }
        if k == 2 {
            std::thread::Builder::new()
                .name(WORKER.to_owned())
                .spawn(|| {
                    profiling::register_thread!();
                    profiling::scope!("work");
                    black_box(work(20_000));
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }
    collector.dump()
}

/// Two named threads are two `tid`s, each named by an `M` event and in its scopes' args; a
/// `wgpu_core::` scope is in the trace and not in the engine view (the tree's and the HUD's),
/// where the scope under it moves up to its depth.
#[test]
fn a_trace_names_both_threads_and_the_engine_view_folds_wgpu_core() {
    let _puffin = take_puffin();
    let dump = record_two_threads();
    let main = std::thread::current().name().unwrap().to_owned();
    assert_eq!(dump.threads, [main.clone(), WORKER.to_owned()]);

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-threads");
    let path = dump.write(&dir).unwrap();
    let events = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let events = events.as_array().unwrap();
    let names: Vec<(f64, &str)> = events
        .iter()
        .filter(|e| text(e, "ph") == "M")
        .map(|e| {
            let name = e
                .get("args")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str);
            (num(e, "tid"), name.unwrap())
        })
        .collect();
    assert_eq!(names, [(0.0, main.as_str()), (1.0, WORKER)]);
    let scopes = |name: &str| -> Vec<(f64, &str)> {
        events
            .iter()
            .filter(|e| text(e, "ph") == "X" && text(e, "name") == name)
            .map(|e| {
                let thread = e.get("args").and_then(|a| a.get("thread"));
                (num(e, "tid"), thread.and_then(Value::as_str).unwrap())
            })
            .collect()
    };
    assert_eq!(scopes("work"), [(1.0, WORKER)]);
    assert_eq!(scopes("frame").len(), 4);
    assert_eq!(
        scopes("wgpu_core::Queue::submit").len(),
        4,
        "the trace keeps it"
    );

    let view = dump.engine_view();
    let mut under = 0;
    for f in &view.frames {
        for s in &f.scopes {
            assert!(!s.name.starts_with("wgpu_core::"), "folded: {}", s.name);
            if s.name == "under wgpu" {
                assert_eq!(s.depth, 1, "up to the folded scope's depth");
                under += 1;
            }
        }
    }
    assert_eq!(under, 4);
}
