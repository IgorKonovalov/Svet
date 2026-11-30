//! The frame profiler's dump from a headless fly-through on lavapipe (feature `profiler`):
//! llvmpipe has `TIMESTAMP_QUERY`, so with the HUD shown the frame timer is `Some`, and the
//! dump carries a `gpu` lane of the frame's pass sets and a `gpu bake` lane of the bake's
//! submits. Soak: 72 s for a debug build at a loaded start (load 2.7), far over the gate's
//! 10 s line.

use flythrough::profiler::gpu;
use flythrough::report::json::{self, Value};
use std::collections::BTreeSet;
use std::process::Command;

const FRAMES: u32 = 16;

fn text<'a>(e: &'a Value, k: &str) -> &'a str {
    e.get(k).and_then(Value::as_str).unwrap_or("")
}

fn num(e: &Value, k: &str) -> f64 {
    e.get(k).and_then(Value::as_f64).unwrap()
}

/// Nanoseconds from the trace's microseconds, which it writes to three decimals.
fn ns(us: f64) -> i64 {
    (us * 1e3).round() as i64
}

/// `flythrough --headless --adapter llvmpipe --level --hud --frames 16 --profiler-dump DIR`
/// exits 0, prints its dump line, and writes a `trace.json` whose threads end with the `gpu`
/// and `gpu bake` lanes. On `gpu`, every frame's spans are the `FRAME_PASSES` in order, the
/// first at the `ts` of a `submit` scope (each frame its own), each next at the last's end;
/// their length in ns is the frame's set's sum (`args.ms`, the `f64`s the timer handed over)
/// rounded to the ns. `gpu bake` holds `gpu:bake` spans. `tree.txt` has a `thread gpu` block.
#[test]
#[ignore = "soak"]
fn a_lavapipe_dump_has_a_gpu_lane_from_the_timers_sets_and_a_bake_lane() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("gpu-profiler-dump");
    let _ = std::fs::remove_dir_all(&dir);
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--level",
            "--hud",
            "--frames",
            &FRAMES.to_string(),
            "--render",
            "64x36",
            "--profiler-dump",
        ])
        .arg(&dir)
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() && stderr.contains("no adapter") {
        if std::env::var("SVET_REQUIRE_SOFTWARE_ADAPTER").as_deref() == Ok("1") {
            panic!(
                "SVET_REQUIRE_SOFTWARE_ADAPTER=1 but the fly-through found no adapter: {stderr}"
            );
        }
        println!("skipped: no adapter ({})", stderr.trim());
        return;
    }
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("profiler: ") && l.ends_with("trace.json and tree.txt")),
        "the dump line:\n{stdout}"
    );

    let trace = std::fs::read_to_string(dir.join("trace.json")).unwrap();
    let events = json::parse(&trace).unwrap();
    let events = events.as_array().unwrap();
    let threads: Vec<(f64, &str)> = events
        .iter()
        .filter(|e| text(e, "ph") == "M")
        .map(|e| {
            let n = e.get("args").and_then(|a| a.get("name"));
            (num(e, "tid"), n.and_then(Value::as_str).unwrap())
        })
        .collect();
    assert!(threads.iter().any(|&(_, t)| t == "main"), "{threads:?}");
    let tid_of = |lane: &str| {
        threads
            .iter()
            .find(|&&(_, t)| t == lane)
            .map(|&(tid, _)| tid)
            .unwrap_or_else(|| panic!("no {lane} lane in {threads:?}"))
    };
    let (gpu_tid, bake_tid) = (tid_of(gpu::LANE), tid_of(gpu::BAKE_LANE));
    let n = threads.len() as f64;
    assert_eq!(
        (gpu_tid, bake_tid),
        (n - 2.0, n - 1.0),
        "the lanes come last"
    );

    let submits: BTreeSet<i64> = events
        .iter()
        .filter(|e| text(e, "ph") == "X" && text(e, "name") == gpu::SUBMIT)
        .map(|e| ns(num(e, "ts")))
        .collect();
    let lane: Vec<&Value> = events
        .iter()
        .filter(|e| text(e, "ph") == "X" && num(e, "tid") == gpu_tid)
        .collect();
    assert!(
        !lane.is_empty() && lane.len().is_multiple_of(gpu::PASSES),
        "{} spans",
        lane.len()
    );
    let mut origins = BTreeSet::new();
    for (k, spans) in lane.chunks(gpu::PASSES).enumerate() {
        let start = ns(num(spans[0], "ts"));
        assert!(submits.contains(&start), "set {k} starts at no submit");
        assert!(origins.insert(start), "set {k} shares its submit");
        let (mut at, mut sum) = (start, 0.0);
        for (i, e) in spans.iter().enumerate() {
            let pass = svet_render::FRAME_PASSES[i];
            assert_eq!(text(e, "name"), format!("gpu:{pass}"), "set {k} pass {i}");
            assert_eq!(text(e, "cat"), "gpu");
            let args = e.get("args").unwrap();
            assert_eq!(
                args.get("placement").and_then(Value::as_str),
                Some(gpu::PLACEMENT)
            );
            assert_eq!(
                ns(num(e, "ts")),
                at,
                "set {k} pass {i} starts where the last ended"
            );
            at += ns(num(e, "dur"));
            sum += args.get("ms").and_then(Value::as_f64).unwrap();
        }
        assert_eq!(
            at - start,
            (sum * 1e6).round() as i64,
            "set {k}: the set's sum in ns"
        );
    }
    let bake: Vec<&Value> = events
        .iter()
        .filter(|e| text(e, "ph") == "X" && num(e, "tid") == bake_tid)
        .collect();
    assert!(!bake.is_empty());
    assert!(
        bake.iter()
            .all(|e| text(e, "name") == gpu::BAKE_SPAN && text(e, "cat") == "gpu")
    );
    let tree = std::fs::read_to_string(dir.join("tree.txt")).unwrap();
    assert!(tree.contains("\nthread gpu\n"), "{tree}");
    println!(
        "gpu lane: {} sets of {} passes; gpu bake: {} spans",
        lane.len() / gpu::PASSES,
        gpu::PASSES,
        bake.len()
    );
}
