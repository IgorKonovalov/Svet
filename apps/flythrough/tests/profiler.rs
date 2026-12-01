//! The frame profiler's exporter on frames puffin recorded (feature `profiler`): a loop of
//! scopes shaped like the fly-through's frame (`frame`, with `encode` inside), collected by
//! `flythrough::profiler::Collector`, written as `trace.json` and read back; and a frame set
//! built by hand, written as `tree.txt` and `run.json`'s `scopes_top`; and the frame timer's
//! sets handed over a frame late, read back as the `gpu` lane; and the counting allocator's
//! readings per frame, which this binary installs as the fly-through does; and the live stream
//! a TCP client reads from the server `--profiler-serve` starts. CPU only.

use flythrough::hud::profiler_page::{LIVE_FRAMES, Page, Shown};
use flythrough::profiler::alloc::{self, Allocs, Counting};
use flythrough::profiler::freeze::Frozen;
use flythrough::profiler::report::scopes_top;
use flythrough::profiler::tree::Aggregate;
use flythrough::profiler::{Category, Collector, Dump, FrameRecord, ScopeRecord, gpu};
use flythrough::report::RunReport;
use flythrough::report::json::{self, Value};
use std::hint::black_box;
use svet_render::HudColour;

/// The fly-through's allocator under the feature: every allocation in this process is counted.
#[global_allocator]
static ALLOC: Counting = Counting;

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
/// `pid`, `tid`; `C` is a frame's `allocs` counter); the `frame` scopes number the frames run, one per dumped frame, and each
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
    let path = dump
        .write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
    let events = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let events = events.as_array().unwrap();

    let pid = f64::from(std::process::id());
    let mut frames = Vec::new();
    let mut encodes = Vec::new();
    let mut counters = 0;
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
            // This binary counts allocations, so every frame carries its `allocs` counter.
            "C" => {
                assert_eq!(text(e, "name"), "allocs");
                assert_eq!(num(e, "pid"), pid);
                counters += 1;
            }
            other => panic!("an event of phase {other}"),
        }
    }
    assert_eq!(counters, dump.frames.len(), "allocs counters");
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
/// `wgpu_core::` scope is in the trace written with wgpu's scopes and not in the engine view
/// (the tree's and the HUD's) or the trace written without them, where the scope under it
/// moves up to its depth.
#[test]
fn a_trace_names_both_threads_and_the_engine_view_folds_wgpu_core() {
    let _puffin = take_puffin();
    let dump = record_two_threads();
    let main = std::thread::current().name().unwrap().to_owned();
    assert_eq!(dump.threads, [main.clone(), WORKER.to_owned()]);

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-threads");
    let path = dump
        .write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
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

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-threads-engine");
    let path = dump
        .write(&dir, flythrough::profiler::Export::default())
        .unwrap();
    let engine = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let named = |name: &str| -> Vec<(f64, f64)> {
        let events = engine.as_array().unwrap();
        let x = events.iter().filter(|e| text(e, "ph") == "X");
        x.filter(|e| text(e, "name") == name)
            .map(|e| (num(e, "ts"), num(e, "dur")))
            .collect()
    };
    assert!(named("wgpu_core::Queue::submit").is_empty(), "dropped");
    assert_eq!(
        named("under wgpu"),
        scopes_at(events, "under wgpu"),
        "kept as it was"
    );
    assert_eq!(named("work").len(), 1);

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

/// The `ts` and `dur` of the `X` events named `name`.
fn scopes_at(events: &[Value], name: &str) -> Vec<(f64, f64)> {
    events
        .iter()
        .filter(|e| text(e, "ph") == "X" && text(e, "name") == name)
        .map(|e| (num(e, "ts"), num(e, "dur")))
        .collect()
}

/// The frames the GPU lane's test hands sets over for.
const GPU_FRAMES: u64 = 10;

/// Frame `k`'s pass durations, `FRAME_PASSES` order: not whole nanoseconds, so the lane's
/// rounding to its scopes' nanoseconds is in play.
fn passes(k: u64) -> Vec<f64> {
    (0..gpu::PASSES)
        .map(|i| 0.1 + 0.013_579 * i as f64 + 0.000_123_4 * k as f64)
        .collect()
}

/// `GPU_FRAMES + 2` frames of `frame` holding a `submit`; from the second frame on, each hands
/// over the frame before's set, one resolve old (as `try_read_all_ms_aged` gives it with the GPU
/// a frame behind), so frames 0 to 9 carry a set and the last two none. Each frame resolves.
fn record_gpu() -> Dump {
    let collector = Collector::start();
    for k in 0..GPU_FRAMES + 2 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        black_box(work(2_000));
        {
            profiling::scope!(gpu::SUBMIT);
            black_box(work(2_000));
        }
        let set = (1..=GPU_FRAMES).contains(&k).then(|| passes(k - 1));
        gpu::hand_over(gpu::HandOver {
            resolved: true,
            set: set.as_deref().map(|s| (s, 1)),
            bake: None,
        });
    }
    collector.dump()
}

/// The `gpu` lane: after the test's thread, named by an `M` event; in each of the first 10
/// frames 22 spans `gpu:<pass>` in `FRAME_PASSES` order, contiguous from that frame's `submit`
/// (the frame that drew the set, not the one that read it), whose `args.ms` are the handed-over
/// `f64`s and sum to the set's total exactly; the placement marked approximate. The tree holds
/// the lane's rows, and `scopes_top` ranks them.
#[test]
fn the_gpu_lane_places_each_frames_passes_end_to_end_from_its_submit() {
    let _puffin = take_puffin();
    let dump = record_gpu();
    let main = std::thread::current().name().unwrap().to_owned();
    assert_eq!(dump.threads, std::slice::from_ref(&main));
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-gpu");
    let path = dump
        .write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
    let events = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let events = events.as_array().unwrap();
    let names: Vec<(f64, &str)> = events
        .iter()
        .filter(|e| text(e, "ph") == "M")
        .map(|e| {
            let n = e.get("args").and_then(|a| a.get("name"));
            (num(e, "tid"), n.and_then(Value::as_str).unwrap())
        })
        .collect();
    assert_eq!(names, [(0.0, main.as_str()), (1.0, gpu::LANE)]);

    // Nanoseconds from the trace's microseconds, written to three decimals.
    let ns = |us: f64| (us * 1e3).round() as i64;
    let submits: Vec<i64> = events
        .iter()
        .filter(|e| text(e, "ph") == "X" && text(e, "name") == gpu::SUBMIT)
        .map(|e| ns(num(e, "ts")))
        .collect();
    assert_eq!(submits.len() as u64, GPU_FRAMES + 2);
    let lane: Vec<&Value> = events
        .iter()
        .filter(|e| text(e, "ph") == "X" && num(e, "tid") == 1.0)
        .collect();
    assert_eq!(lane.len(), GPU_FRAMES as usize * gpu::PASSES);
    for (k, spans) in lane.chunks(gpu::PASSES).enumerate() {
        let given = passes(k as u64);
        let mut at = submits[k];
        let mut sum = 0.0;
        for (i, e) in spans.iter().enumerate() {
            assert_eq!(
                text(e, "name"),
                format!("gpu:{}", svet_render::FRAME_PASSES[i])
            );
            assert_eq!(text(e, "cat"), "gpu");
            let args = e.get("args").unwrap();
            assert_eq!(args.get("thread").and_then(Value::as_str), Some(gpu::LANE));
            assert_eq!(
                args.get("placement").and_then(Value::as_str),
                Some(gpu::PLACEMENT)
            );
            let ms = args.get("ms").and_then(Value::as_f64).unwrap();
            assert_eq!(ms, given[i], "frame {k} pass {i}: the handed-over f64");
            sum += ms;
            assert_eq!(
                ns(num(e, "ts")),
                at,
                "frame {k} pass {i} starts where the last ended"
            );
            at += ns(num(e, "dur"));
        }
        let total: f64 = given.iter().sum();
        assert_eq!(sum, total, "frame {k}: the spans sum to the set's total");
        assert_eq!(
            at - submits[k],
            (total * 1e6).round() as i64,
            "frame {k}'s span in ns"
        );
    }

    let agg = Aggregate::of(&dump.engine_view());
    assert_eq!(agg.threads, [main, gpu::LANE.to_owned()]);
    let first = format!("gpu:{}", svet_render::FRAME_PASSES[0]);
    let row = agg.rows.iter().find(|r| r.path == [first.clone()]).unwrap();
    assert_eq!((row.tid, row.calls), (1, GPU_FRAMES));
    let want: i64 = (0..GPU_FRAMES)
        .map(|k| (passes(k)[0] * 1e6).round() as i64)
        .sum();
    assert_eq!(
        (row.total_ns, row.self_ns),
        (want, want),
        "self is the duration"
    );
    let tree = std::fs::read_to_string(dir.join("tree.txt")).unwrap();
    assert!(tree.contains("\nthread gpu\n"), "{tree}");
    let top = scopes_top(&agg);
    assert!(
        top.iter()
            .any(|t| t.thread == gpu::LANE && t.name.starts_with("gpu:")),
        "{top:?}"
    );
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
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }
        })
        .collect();
    Dump {
        frames,
        threads: vec!["main".to_owned()],
        marks: Vec::new(),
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
    dump.write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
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
    fixed(0.5, 10.0)
        .write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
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
        allocs_per_frame: None,
        budget_overruns: Vec::new(),
        streaming: None,
        load_ms: None,
        load_stages: Vec::new(),
        queue: None,
        ended: "completed",
    }
}

/// A budget scope with a 1.0 ms line (the queue step's) read over 100 frames, 7 of them over
/// it (1.5 ms) and the rest under (0.5 ms): its totals read `{frames: 100, over: 7}`, in
/// `run.json`'s `budget_overruns` too; the HUD's window reads 7 of 100; and with a collector
/// the trace holds 7 instant events `over: light queue: step` on the test's thread, each
/// carrying the reading and the line.
#[test]
fn a_budget_scope_counts_its_overruns_and_marks_the_trace() {
    use flythrough::profiler::budget::{self, Budget};
    let _puffin = take_puffin();
    let collector = Collector::start();
    for k in 0..100u32 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        let ms = if (40..47).contains(&k) { 1.5 } else { 0.5 };
        assert_eq!(budget::record(Budget::Step, ms), ms > 1.0);
        budget::record(Budget::Frame, 0.0);
    }
    let dump = collector.dump();

    let rows = budget::overruns();
    let step = rows
        .iter()
        .find(|r| r.scope == "light queue: step")
        .unwrap();
    assert_eq!((step.line_ms, step.frames, step.over), (1.0, 100, 7));
    let frame = rows.iter().find(|r| r.scope == "frame").unwrap();
    assert_eq!((frame.frames, frame.over), (100, 0));
    let w = budget::window().0;
    assert_eq!(
        (w[2].frames, w[2].over),
        (100, 7),
        "the window's queue step"
    );
    assert_eq!((w[0].frames, w[0].over), (100, 0), "the window's frame");
    assert_eq!((w[1].frames, w[1].over), (0, 0), "no sync read");

    let r = RunReport {
        budget_overruns: rows.clone(),
        ..report()
    };
    let v = json::parse(&r.to_json()).unwrap();
    let json_rows = v.get("budget_overruns").and_then(Value::as_array).unwrap();
    let scopes: Vec<&str> = json_rows.iter().map(|r| text(r, "scope")).collect();
    assert_eq!(
        scopes,
        [
            "frame",
            "mirror sync",
            "light queue: step",
            "gpu march",
            "gpu lighting",
            "gpu denoise",
            "gpu upscale"
        ]
    );
    let j = &json_rows[2];
    assert_eq!(
        (num(j, "line_ms"), num(j, "frames"), num(j, "over")),
        (1.0, 100.0, 7.0)
    );

    let main = std::thread::current().name().unwrap().to_owned();
    assert_eq!(dump.marks.len(), 7, "{:?}", dump.marks);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("profiler-budget");
    let path = dump
        .write(&dir, flythrough::profiler::Export::EVERY)
        .unwrap();
    let events = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let marks: Vec<&Value> = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| text(e, "ph") == "i")
        .collect();
    assert_eq!(marks.len(), 7);
    for m in marks {
        assert_eq!(text(m, "name"), "over: light queue: step");
        assert_eq!(num(m, "tid"), 0.0);
        let args = m.get("args").unwrap();
        assert_eq!(
            args.get("thread").and_then(Value::as_str),
            Some(main.as_str())
        );
        assert_eq!(args.get("ms").and_then(Value::as_f64), Some(1.5));
        assert_eq!(args.get("line_ms").and_then(Value::as_f64), Some(1.0));
    }
}

/// The reused buffers of a HUD refresh: the rows' text and colours, the ticker's bars, sized
/// for the ring as the fly-through's HUD makes it, and the profiler page's model.
struct OverlayBuffers {
    out: String,
    colours: Vec<svet_render::HudColour>,
    strip: Vec<f32>,
    model: Page,
}

impl Default for OverlayBuffers {
    fn default() -> Self {
        Self {
            out: String::new(),
            colours: Vec::new(),
            strip: Vec::with_capacity(flythrough::hud::RING),
            model: Page::default(),
        }
    }
}

/// What the stats overlay shows in an allocation test: the stats rows, the profiler page
/// live on a fed ring's last 60 frames, or the page frozen on a fed ring.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shows {
    Stats,
    Live,
    Frozen,
}

/// One HUD refresh the way the frame loop runs it on a shown overlay: the frame's allocation
/// count closes, the frame stats record a constant delta, and the rows the frame changes are
/// refreshed in place and written into the reused text and colours: the stats page's, or the
/// profiler page's, read from the last [`LIVE_FRAMES`] frames of `ring` live or from the
/// frozen pick; then the ticker's bars into the reused strip.
fn refresh(
    frames: &mut flythrough::hud::FrameStats,
    s: &mut flythrough::hud::HudStats,
    shows: Shows,
    ring: &Dump,
    frozen: &Frozen,
    page: &mut OverlayBuffers,
) -> Option<usize> {
    alloc::frame();
    frames.record(1.0 / 60.0);
    s.fps = frames.fps();
    s.frame_ms = frames.frame_ms();
    s.over = Some(flythrough::profiler::budget::window());
    s.allocs = alloc::last();
    match shows {
        Shows::Stats => s.write_rows(&mut page.out, &mut page.colours),
        Shows::Live => {
            page.out.clear();
            page.colours.clear();
            let from = ring.frames.len() - LIVE_FRAMES;
            page.model.read(
                ring.frames[from..].iter(),
                ring.threads.iter().map(String::as_str),
                Shown::Live,
            );
            page.model.write(&mut page.out, &mut page.colours);
        }
        Shows::Frozen => {
            page.out.clear();
            page.colours.clear();
            frozen.read_page(&mut page.model);
            page.model.write(&mut page.out, &mut page.colours);
        }
    }
    let f = (shows == Shows::Frozen).then_some(frozen);
    flythrough::hud::write_ticker(frames, f, &mut page.strip)
}

/// Plan 0016's allocation-free HUD refresh, read by the counting allocator: after two refreshes
/// that grow the buffers, 240 frames of `FrameStats::record` and the overlay's refresh with
/// unchanged inputs, the ticker's bars included, allocate nothing, on any thread. On the
/// stats page the row reads `allocs/frame 0 (0 B)`; on the profiler page live (reading the
/// fed ring's last 60 frames every refresh) and frozen on the ring (its pick the ticker's),
/// the page's rows show.
#[test]
fn the_hud_refresh_allocates_nothing_over_240_frames() {
    let ring = fed_ring();
    let frozen = Frozen::of(&ring).expect("240 frames");
    for shows in [Shows::Stats, Shows::Live, Shows::Frozen] {
        let mut frames = flythrough::hud::FrameStats::new();
        let mut s = flythrough::hud::HudStats::fixed();
        let mut page = OverlayBuffers::default();
        for _ in 0..2 {
            refresh(&mut frames, &mut s, shows, &ring, &frozen, &mut page);
        }
        let before = alloc::totals();
        let mut pick = None;
        for _ in 0..240 {
            pick = refresh(&mut frames, &mut s, shows, &ring, &frozen, &mut page);
        }
        let after = alloc::totals();
        assert_eq!(after.since(before), Allocs::default(), "{shows:?}");
        assert_eq!(alloc::last(), Some(Allocs::default()));
        let out = &page.out;
        assert_eq!(page.strip.len(), 240);
        assert_eq!(pick, (shows == Shows::Frozen).then_some(239));
        let want = match shows {
            Shows::Stats => "\nallocs/frame 0 (0 B)\n",
            Shows::Live => "profiler: live, mean of the last 60 frames\n",
            Shows::Frozen => "profiler: frozen on frame 239, bar 240/240",
        };
        assert!(out.contains(want), "{shows:?}: {out}");
    }
}

/// A fed ring of 240 frames, frame `k` starting at `k * 40` ms: 16 ms long, frame 100 30 ms.
/// On `main`: `frame` (the whole frame), inside it `mirror sync` at 2, 3 or 5 ms (`k % 3`),
/// 20 ms in frame 100, then seven children of 0.5 ms (`light queue: step`, `frame submit`,
/// `present` and four more), so `frame` has eight children. On `svet bake`: `bake step`,
/// 3 ms. Each frame files the counter `light queue: depth` at `k % 10`.
fn fed_ring() -> Dump {
    let ms = 1_000_000i64;
    let frames = (0..240u64)
        .map(|k| {
            let start = k as i64 * 40 * ms;
            let len = if k == 100 { 30 * ms } else { 16 * ms };
            let sync = if k == 100 {
                20 * ms
            } else {
                [2, 3, 5][(k % 3) as usize] * ms
            };
            let s = |tid: u32, name: &str, from: i64, dur: i64, depth| ScopeRecord {
                tid,
                name: name.to_owned(),
                cat: Category::Engine,
                start_ns: start + from,
                end_ns: start + from + dur,
                depth,
            };
            let mut scopes = vec![s(0, "frame", 0, len, 0), s(0, "mirror sync", 0, sync, 1)];
            let small = [
                "light queue: step",
                "frame submit",
                "present",
                "stream: poll",
                "hud",
                "camera",
                "audio",
            ];
            for (i, name) in small.iter().enumerate() {
                scopes.push(s(0, name, sync + i as i64 * ms / 2, ms / 2, 1));
            }
            scopes.push(s(1, "bake step", 0, 3 * ms, 0));
            FrameRecord {
                index: k,
                start_ns: start,
                end_ns: start + len,
                scopes,
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: vec![flythrough::profiler::counters::Counter {
                    name: flythrough::profiler::counters::QUEUE_DEPTH,
                    value: (k % 10) as f64,
                }],
            }
        })
        .collect();
    Dump {
        frames,
        threads: vec!["main".to_owned(), "svet bake".to_owned()],
        marks: Vec::new(),
    }
}

/// The cells of a page row after its name: calls, inclusive ms, % of the parent, self ms.
fn page_cells(row: &str) -> Vec<String> {
    let at = row.find(|c: char| c.is_ascii_digit()).expect("a number");
    // Names in the fed ring hold no digit, so the first digit starts the cells.
    row[at..]
        .split_whitespace()
        .take(4)
        .map(str::to_owned)
        .collect()
}

/// Plan 0091 Phase 10: the page frozen on the fed ring's frame 100 (139 `Left` steps from the
/// newest): the header names the frame; at a glance `frame 30.00` (30 ms over 1.5 times the
/// 16.67 ms line) colours its row red; under `main`, `frame` (1 call, 30.00 ms, 100 % of the
/// thread, 6.50 self) and as its first child `mirror sync`, 20.00 ms, 66.7 % of `frame`,
/// 20.00 self;
/// `frame`'s eight children show five and fold three into `3 other entries  1.50 ms`; the
/// selected row is `mirror sync` (the most self time) with its line from the names table; the
/// counter reads frame 100's `light queue: depth`, 0.
#[test]
fn the_page_frozen_on_a_spike_reads_its_frame() {
    let ring = fed_ring();
    let mut frozen = Frozen::of(&ring).expect("240 frames");
    frozen.step(-139);
    let mut page = Page::default();
    frozen.read_page(&mut page);
    let (mut out, mut colours) = (String::new(), Vec::new());
    page.write(&mut out, &mut colours);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(rows.len(), colours.len(), "{out}");
    assert_eq!(
        rows[0],
        "profiler: frozen on frame 100, bar 101/240, Left/Right pick"
    );
    assert!(
        rows[1].starts_with("frame 30.00  main 30.00  bake 3.00"),
        "{}",
        rows[1]
    );
    assert_eq!(colours[1], HudColour::Red);
    assert_eq!(rows[3], "main");
    assert_eq!(rows[4].trim_start().split("  ").next(), Some("frame"));
    assert_eq!(page_cells(rows[4]), ["1", "30.00", "100.0", "6.50"]);
    assert!(
        rows[5].trim_start().starts_with("mirror sync "),
        "{}",
        rows[5]
    );
    assert_eq!(page_cells(rows[5]), ["1", "20.00", "66.7", "20.00"]);
    let fold = rows
        .iter()
        .position(|r| r.trim_start() == "3 other entries  1.50 ms")
        .unwrap_or_else(|| panic!("the fold row: {out}"));
    assert_eq!(fold, 10, "{out}");
    assert_eq!(colours[fold], HudColour::Grey);
    assert_eq!(rows[11], "svet bake");
    assert!(
        rows[12].trim_start().starts_with("bake step "),
        "{}",
        rows[12]
    );
    let what = flythrough::profiler::names::lookup("mirror sync")
        .unwrap()
        .what;
    assert_eq!(rows[13], format!("selected: mirror sync - {what}"));
    assert_eq!(rows[14], "counters");
    assert_eq!(
        rows[15].split_whitespace().collect::<Vec<_>>(),
        ["light", "queue:", "depth", "0.0"]
    );
    assert_eq!(page.glance_ms(0), Some(30.0));
}

/// Plan 0091 Phase 10: live, the page reads the mean of the ring's last 60 frames (180 to
/// 239): `frame 16.00`, white (under the 16.67 ms line); `frame` 9.17 ms self (16 less
/// 3.33 and 3.5); `mirror sync` at 3.33 ms (2, 3 and 5 ms, 20 frames each), 20.8 % of `frame`;
/// one call a frame; the counter's mean 4.5 (0 to 9, six times each).
#[test]
fn the_live_page_reads_the_mean_of_the_last_60_frames() {
    let ring = fed_ring();
    let mut page = Page::default();
    page.read(
        ring.frames[180..].iter(),
        ring.threads.iter().map(String::as_str),
        Shown::Live,
    );
    let (mut out, mut colours) = (String::new(), Vec::new());
    page.write(&mut out, &mut colours);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(rows[0], "profiler: live, mean of the last 60 frames");
    assert!(
        rows[1].starts_with("frame 16.00  main 16.00  bake 3.00"),
        "{}",
        rows[1]
    );
    assert_eq!(colours[1], HudColour::White);
    assert_eq!(page_cells(rows[4]), ["1", "16.00", "100.0", "9.17"]);
    assert!(
        rows[5].trim_start().starts_with("mirror sync "),
        "{}",
        rows[5]
    );
    assert_eq!(page_cells(rows[5]), ["1", "3.33", "20.8", "3.33"]);
    let depth = rows
        .iter()
        .find(|r| r.trim_start().starts_with("light queue: depth"));
    assert_eq!(
        depth.map(|r| r.split_whitespace().last()),
        Some(Some("4.5")),
        "{out}"
    );
}

/// A `Vec` of ten `u64`s between two frame closes reads as exactly one allocation of 80 bytes.
#[test]
fn a_vec_of_ten_reads_one_allocation() {
    alloc::frame();
    let v: Vec<u64> = black_box(vec![7; 10]);
    alloc::frame();
    drop(v);
    assert_eq!(
        alloc::last(),
        Some(Allocs {
            count: 1,
            bytes: 80
        })
    );
}

/// With a collector, each closed frame carries the count the frame loop closed before it
/// (`alloc::frame`, then `finish_frame!`), at least the frame's own `Vec` of ten; the trace
/// holds one `allocs` counter event per frame at the frame's start with that count and its
/// bytes, and `run.json` writes the frames' p50 and max.
#[test]
fn each_frame_carries_its_allocations_as_a_trace_counter() {
    let _puffin = take_puffin();
    let collector = Collector::start();
    for _ in 0..FRAMES {
        alloc::frame();
        profiling::finish_frame!();
        profiling::scope!("frame");
        black_box(vec![0u64; 10]);
    }
    let dump = collector.dump();
    drop(collector);
    assert!(dump.frames.len() >= FRAMES - 1, "{}", dump.frames.len());
    // The first frame closed opened before the loop; the rest each allocated their Vec.
    for f in &dump.frames[1..] {
        let a = f.allocs.expect("a counted frame");
        assert!(a.count >= 1 && a.bytes >= 80, "frame {}: {a:?}", f.index);
    }
    let v = json::parse(&flythrough::profiler::chrome::trace(&dump, 1)).unwrap();
    let origin = dump.frames.iter().map(|f| f.start_ns).min().unwrap();
    let counters: Vec<&Value> = v
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e.get("ph").and_then(Value::as_str) == Some("C"))
        .collect();
    assert_eq!(counters.len(), dump.frames.len());
    for (c, f) in counters.iter().zip(&dump.frames) {
        let a = f.allocs.unwrap();
        assert_eq!(text(c, "name"), "allocs");
        assert_eq!(num(c, "ts"), (f.start_ns - origin) as f64 / 1e3);
        let args = c.get("args").unwrap();
        assert_eq!(num(args, "allocs"), a.count as f64);
        assert_eq!(num(args, "bytes"), a.bytes as f64);
    }
    let top = flythrough::profiler::report::allocs_top(&dump).unwrap();
    let mut counts: Vec<u64> = dump
        .frames
        .iter()
        .map(|f| f.allocs.unwrap().count)
        .collect();
    counts.sort_unstable();
    assert_eq!(top.max, *counts.last().unwrap());
    assert_eq!(top.p50, counts[counts.len().div_ceil(2) - 1]);
    let r = RunReport {
        allocs_per_frame: Some(top),
        ..report()
    };
    let j = json::parse(&r.to_json()).unwrap();
    assert_eq!(num(&j, "allocs_per_frame_p50"), top.p50 as f64);
    assert_eq!(num(&j, "allocs_per_frame_max"), top.max as f64);
}

/// `allocs_top` over a hand-built set: counts 1..=9 and a frame without a count read p50 5 and
/// max 9; a set without counts reads `None`.
#[test]
fn allocs_top_reads_the_counted_frames_by_nearest_rank() {
    let frame = |i: u64, allocs| FrameRecord {
        index: i,
        start_ns: 0,
        end_ns: 1,
        scopes: Vec::new(),
        gpu_ms: None,
        bake_gpu_ms: None,
        allocs,
        counters: Vec::new(),
    };
    let mut frames: Vec<FrameRecord> = (1..=9)
        .rev()
        .map(|n| {
            frame(
                n,
                Some(Allocs {
                    count: n,
                    bytes: 8 * n,
                }),
            )
        })
        .collect();
    frames.push(frame(10, None));
    let dump = Dump {
        frames,
        ..Dump::default()
    };
    assert_eq!(
        flythrough::profiler::report::allocs_top(&dump),
        Some(flythrough::profiler::report::AllocsTop { p50: 5, max: 9 })
    );
    assert_eq!(
        flythrough::profiler::report::allocs_top(&Dump::default()),
        None
    );
}

/// 240 frames each filing the counters the frame loop files: `stream: chunks in` the frame's
/// number, `light queue: depth` 5 but 50 in frame 100, `entities` 3 filed twice (the second
/// value kept, 7). The ring holds the 240 frames; each counter reads its newest value and its
/// most, the allocations among them (this binary counts them); the trace writes one `C` event a
/// frame per counter, `args.value` the value.
#[test]
fn the_counters_read_their_last_value_and_their_most_over_240_frames() {
    use flythrough::profiler::counters::{self, CHUNKS_IN, ENTITIES, QUEUE_DEPTH};
    let _puffin = take_puffin();
    let collector = Collector::start();
    for k in 0..240u32 {
        alloc::frame();
        profiling::finish_frame!();
        profiling::scope!("frame");
        flythrough::profiler::counter(CHUNKS_IN, f64::from(k));
        flythrough::profiler::counter(QUEUE_DEPTH, if k == 100 { 50.0 } else { 5.0 });
        flythrough::profiler::counter(ENTITIES, 3.0);
        flythrough::profiler::counter(ENTITIES, 7.0);
        black_box(vec![k; 4]);
    }
    let dump = collector.dump();
    assert_eq!(dump.frames.len(), 240);
    let r = counters::readings(&dump);
    let read = |name: &str| {
        let r = r.iter().find(|r| r.name == name).unwrap();
        (r.last, r.max)
    };
    assert_eq!(read(CHUNKS_IN), (239.0, 239.0));
    assert_eq!(read(QUEUE_DEPTH), (5.0, 50.0));
    assert_eq!(read(ENTITIES), (7.0, 7.0));
    let (last, max) = read(counters::ALLOCATIONS);
    assert!(last >= 1.0 && max >= last, "{last} {max}");
    let (last, max) = read(counters::ALLOCATED_BYTES);
    assert!(last >= 16.0 && max >= last, "{last} {max}");

    let v = json::parse(&flythrough::profiler::chrome::trace(&dump, 1)).unwrap();
    let depth: Vec<f64> = v
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| text(e, "ph") == "C" && text(e, "name") == QUEUE_DEPTH)
        .map(|e| {
            e.get("args")
                .and_then(|a| a.get("value"))
                .and_then(Value::as_f64)
                .unwrap()
        })
        .collect();
    assert_eq!(depth.len(), 240);
    assert_eq!(depth.iter().filter(|&&d| d == 50.0).count(), 1);
}

/// A free loopback port: one the system hands out, released for the server to bind.
fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// What a frame of the live stream carries, read as puffin_viewer reads it: its threads'
/// names, and every scope name on them (the scope table grows from each message's delta).
fn live_frame(
    msg: &puffin::FrameData,
    scopes: &mut puffin::ScopeCollection,
) -> (Vec<String>, Vec<String>) {
    for s in &msg.scope_delta {
        scopes.insert(std::sync::Arc::clone(s));
    }
    let data = msg.unpacked().expect("an unpacked frame");
    let mut threads = Vec::new();
    let mut names = Vec::new();
    for (info, stream) in &data.thread_streams {
        threads.push(info.name.clone());
        let mut stack = vec![puffin::Reader::from_start(&stream.stream)];
        while let Some(reader) = stack.pop() {
            for scope in reader {
                let scope = scope.expect("a well-formed stream");
                let name = scopes
                    .fetch_by_id(&scope.id)
                    .map_or_else(|| format!("scope {}", scope.id.0), |d| d.name().to_string());
                names.push(name);
                if let Ok(r) =
                    puffin::Reader::with_offset(&stream.stream, scope.child_begin_position)
                {
                    stack.push(r);
                }
            }
        }
    }
    (threads, names)
}

/// The live view's stream: a server (`--profiler-serve`'s) on a free loopback port and a TCP
/// client reading it as puffin_viewer does (the protocol version, then a frame), over 30 frames
/// shaped like the fly-through's (`frame` holding `frame submit`; from the second, each hands
/// over the frame before's set). A frame reaches the client carrying the `frame` scope and a
/// thread named `gpu` whose scopes are the 22 `gpu:<pass>` in `FRAME_PASSES` order; the
/// collector's own ring holds no `gpu` thread (the dump places its lanes itself).
#[test]
fn the_live_stream_carries_the_frame_scope_and_a_gpu_thread() {
    use flythrough::profiler::serve::{Live, Serving};
    let _puffin = take_puffin();
    let collector = Collector::start();
    let addr = format!("127.0.0.1:{}", free_port());
    let live = Live {
        serve: Some(addr.clone()),
        viewer: false,
    };
    let serving = Serving::start(&live).expect("the server binds");
    let mut client = std::net::TcpStream::connect(&addr).expect("the client connects");
    client
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    for k in 0..30u64 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        {
            profiling::scope!(gpu::SUBMIT);
            black_box(work(2_000));
        }
        let set = (k > 0).then(|| passes(k - 1));
        gpu::hand_over(gpu::HandOver {
            resolved: true,
            set: set.as_deref().map(|s| (s, 1)),
            bake: None,
        });
    }
    profiling::finish_frame!();

    let mut scopes = puffin::ScopeCollection::default();
    let want: Vec<String> = svet_render::FRAME_PASSES
        .iter()
        .map(|p| format!("gpu:{p}"))
        .collect();
    let mut read = 0;
    let found = loop {
        let msg = next_frame(&mut client).expect("a frame within 5 s");
        read += 1;
        let (threads, names) = live_frame(&msg, &mut scopes);
        let Some(g) = threads.iter().position(|t| t == gpu::LANE) else {
            continue;
        };
        if !names.iter().any(|n| n == "frame") {
            continue;
        }
        // The `gpu` thread's scopes, alone: the frame's streams read one thread at a time.
        let data = msg.unpacked().unwrap();
        let (_, stream) = data.thread_streams.iter().nth(g).unwrap();
        let lane: Vec<String> = puffin::Reader::from_start(&stream.stream)
            .map(|s| {
                let s = s.unwrap();
                scopes.fetch_by_id(&s.id).unwrap().name().to_string()
            })
            .collect();
        break (threads, lane);
    };
    let (threads, lane) = found;
    assert_eq!(lane, want, "the gpu thread's spans, in FRAME_PASSES order");
    assert!(threads.len() >= 2, "{threads:?}");
    let dump = collector.dump();
    drop(serving);
    assert!(
        !dump.threads.iter().any(|t| t == gpu::LANE),
        "the ring keeps no live lane: {:?}",
        dump.threads
    );
    println!("live stream: {read} frames read");
}

/// The next frame a puffin_http server sends, read as puffin_viewer reads it: the protocol
/// version (puffin_http's), then one `FrameData`; `None` once the server closes.
fn next_frame(s: &mut impl std::io::Read) -> Option<puffin::FrameData> {
    let mut version = [0u8; 2];
    s.read_exact(&mut version).ok()?;
    assert_eq!(u16::from_le_bytes(version), puffin_http::PROTOCOL_VERSION);
    puffin::FrameData::read_next(s).expect("a well-formed frame")
}
