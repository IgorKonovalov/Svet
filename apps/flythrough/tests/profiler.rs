//! The frame profiler's exporter on frames puffin recorded (feature `profiler`): a loop of
//! scopes shaped like the fly-through's frame (`frame`, with `encode` inside), collected by
//! `flythrough::profiler::Collector`, written as `trace.json` and read back; and a frame set
//! built by hand, written as `tree.txt` and `run.json`'s `scopes_top`. CPU only.

use flythrough::profiler::report::scopes_top;
use flythrough::profiler::tree::Aggregate;
use flythrough::profiler::{Category, Collector, Dump, FrameRecord, ScopeRecord};
use flythrough::report::RunReport;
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

/// A fixed frame set: 100 frames on `main`, each a `frame` holding `encode` (2.0 ms) then
/// `sync` (`sync_ms`, or `spike_ms` on frames 50 and 51).
fn fixed(sync_ms: f64, spike_ms: f64) -> Dump {
    const MS: f64 = 1e6;
    let mut t = 0i64;
    let frames = (0..100u64)
        .map(|k| {
            let ms = if (50..=51).contains(&k) {
                spike_ms
            } else {
                sync_ms
            };
            let sync = (ms * MS) as i64;
            let encode = (2.0 * MS) as i64;
            let start = t;
            let scopes = vec![
                scope("frame", start, start + encode + sync, 0),
                scope("encode", start, start + encode, 1),
                scope("sync", start + encode, start + encode + sync, 1),
            ];
            t += encode + sync;
            FrameRecord {
                index: k,
                start_ns: start,
                end_ns: t,
                scopes,
            }
        })
        .collect();
    Dump {
        frames,
        threads: vec!["main".to_owned()],
    }
}

fn scope(name: &str, start_ns: i64, end_ns: i64, depth: u32) -> ScopeRecord {
    ScopeRecord {
        tid: 0,
        name: name.to_owned(),
        cat: Category::App,
        start_ns,
        end_ns,
        depth,
    }
}

/// The fixture dumps `scripts/profile-top.test.mjs` reads: the tree this test writes, byte for
/// byte.
fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/fixtures/profile-top")
        .join(name)
        .join("tree.txt")
}

/// The hot list's rows of a `tree.txt`: `(self_ms, p50, p99, calls/frame, "[thread] path")`.
fn hot_rows(tree: &str) -> Vec<(f64, f64, f64, f64, String)> {
    let mut lines = tree.lines().skip_while(|l| !l.starts_with("hot list:"));
    lines.next();
    lines.next(); // the column header
    lines
        .map(|l| {
            let mut f = l.split_whitespace();
            let mut n = || f.next().unwrap().parse::<f64>().unwrap();
            let row = (n(), n(), n(), n());
            let rest = l.split_once("  [").map(|(_, r)| format!("[{r}")).unwrap();
            (row.0, row.1, row.2, row.3, rest)
        })
        .collect()
}

/// The fixed frame set's `tree.txt` and `run.json` read one aggregate: the first hot row is
/// `encode` at self p50 2.0 ms, and `sync`'s per-frame self is 1.0 ms at p50 and 20 ms at p99
/// and max: nearest rank (`report::nearest_rank`) over 100 frames puts the two 20 ms frames at
/// ranks 99 and 100. `scopes_top` holds the same two rows.
#[test]
fn the_tree_and_scopes_top_read_one_aggregate_of_a_fixed_frame_set() {
    let dump = fixed(1.0, 20.0);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-tree");
    dump.write(&dir).unwrap();
    let tree = std::fs::read_to_string(dir.join("tree.txt")).unwrap();
    let hot = hot_rows(&tree);
    assert_eq!(
        hot[0],
        (200.0, 2.0, 2.0, 1.0, "[main] frame / encode".to_owned())
    );
    assert_eq!(
        hot[1],
        (138.0, 1.0, 20.0, 1.0, "[main] frame / sync".to_owned())
    );
    let sync_row = tree
        .lines()
        .find(|l| l.ends_with("    sync") && !l.contains('['))
        .unwrap();
    let cols: Vec<f64> = sync_row
        .split_whitespace()
        .take(6)
        .map(|c| c.parse().unwrap())
        .collect();
    assert_eq!(
        cols,
        [100.0, 138.0, 138.0, 20.0, 1.0, 20.0],
        "calls, total, self, max, p50, p99"
    );
    assert_eq!(
        tree,
        std::fs::read_to_string(fixture("base")).unwrap(),
        "scripts/fixtures/profile-top/base/tree.txt is this tree"
    );

    let agg = Aggregate::of(&dump.engine_view());
    let r = RunReport {
        scopes_top: Some(scopes_top(&agg)),
        ..report()
    };
    let v = json::parse(&r.to_json()).unwrap();
    let top = v.get("scopes_top").and_then(Value::as_array).unwrap();
    let row = |i: usize| {
        let t = &top[i];
        (
            text(t, "name").to_owned(),
            text(t, "thread").to_owned(),
            num(t, "self_p50_ms"),
            num(t, "self_p99_ms"),
            num(t, "calls_per_frame"),
        )
    };
    assert_eq!(top.len(), 3, "the fixed set's three paths");
    assert_eq!(
        row(0),
        ("frame / encode".into(), "main".into(), 2.0, 2.0, 1.0)
    );
    assert_eq!(
        row(1),
        ("frame / sync".into(), "main".into(), 1.0, 20.0, 1.0)
    );
    assert_eq!(row(2), ("frame".into(), "main".into(), 0.0, 0.0, 1.0));
}

/// The halved copy (`sync` 0.5 ms, its two spikes 10 ms) is the `--against` fixture.
#[test]
fn the_halved_fixture_is_the_tree_of_the_halved_frame_set() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-tree-halved");
    fixed(0.5, 10.0).write(&dir).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("tree.txt")).unwrap(),
        std::fs::read_to_string(fixture("halved")).unwrap(),
        "scripts/fixtures/profile-top/halved/tree.txt is this tree"
    );
}

/// Without a session (no `--profiler-dump`) there is nothing to rank: `scopes_top` is `None`
/// and `run.json` writes `null`.
#[test]
fn scopes_top_is_null_without_a_session() {
    let top = flythrough::profiler::scopes_top();
    assert_eq!(top, None);
    let r = RunReport {
        scopes_top: top,
        ..report()
    };
    let v = json::parse(&r.to_json()).unwrap();
    assert_eq!(v.get("scopes_top"), Some(&Value::Null));
}

/// A report with every other field empty.
fn report() -> RunReport {
    RunReport {
        version: "0.0.0",
        commit: "abc",
        scene: "cave",
        path: "cave",
        mode: "bench",
        output: [1280, 720],
        internal: [853, 480],
        internal_scale: "1.5",
        upscaler: "fsr2",
        lamp: false,
        adapter: None,
        surface: None,
        path_s: 10.0,
        frames: 0,
        warmup_frames: 0,
        warmup_s: 0.0,
        wall_ms: None,
        cpu_ms: None,
        gpu_ms: None,
        over_33ms: 0,
        over_100ms: 0,
        peak_rss_bytes: None,
        scopes_top: None,
        streaming: None,
        load_ms: None,
        load_stages: Vec::new(),
        queue: None,
        ended: "completed",
    }
}
