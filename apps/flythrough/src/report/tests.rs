use super::json::{Value, parse};
use super::*;

fn report() -> RunReport {
    RunReport {
        version: "0.0.0",
        commit: "abc",
        scene: "showcase",
        path: "showcase",
        mode: "bench",
        output: [1280, 720],
        internal: [853, 480],
        internal_scale: "1.5",
        upscaler: "fsr2",
        lamp: false,
        ore_kinds: "three",
        ore_shares: [26214, 3277],
        adapter: Some(AdapterLine {
            name: "Test \"GPU\" \\ v2\nline".to_owned(),
            vendor: 0x10de,
            device: 0x24dd,
            device_type: "DiscreteGpu".to_owned(),
            driver: "drv".to_owned(),
            driver_info: "1.2.3".to_owned(),
            backend: "Vulkan".to_owned(),
        }),
        surface: Some(SurfaceLine {
            format: "Bgra8Unorm".to_owned(),
            color_space: Some("Srgb".to_owned()),
        }),
        path_s: 37.4,
        frames: 0,
        warmup_frames: 0,
        warmup_s: 0.0,
        wall_ms: None,
        cpu_ms: None,
        gpu_ms: None,
        over_33ms: 0,
        over_100ms: 0,
        peak_rss_bytes: Some(123_456_789),
        scopes_top: None,
        allocs_per_frame: None,
        budget_overruns: Vec::new(),
        streaming: None,
        load_ms: None,
        load_stages: Vec::new(),
        pipeline_cache_status: None,
        far_fill: None,
        queue: None,
        ended: "completed",
        settle: None,
        take: None,
    }
}

/// A report round-trips its load time and its stages, in order.
#[test]
fn a_report_carries_its_load_time() {
    let mut rec = Recorder::for_path(30.0);
    rec.load_ms = Some(7412.0);
    rec.load_stages = vec![("streaming the near chunks", 310.5), ("pre-roll", 6120.0)];
    let mut r = report();
    rec.fill(&mut r);
    let v = parse(&r.to_json()).expect("the report parses");
    assert_eq!(v.get("schema").and_then(Value::as_f64), Some(3.0));
    assert_eq!(v.get("load_ms").and_then(Value::as_f64), Some(7412.0));
    let stages: Vec<(String, f64)> = v
        .get("load_stages")
        .and_then(Value::as_array)
        .expect("an array")
        .iter()
        .map(|s| {
            (
                s.get("name")
                    .and_then(Value::as_str)
                    .expect("a name")
                    .to_owned(),
                s.get("ms").and_then(Value::as_f64).expect("ms"),
            )
        })
        .collect();
    assert_eq!(
        stages,
        [
            ("streaming the near chunks".to_owned(), 310.5),
            ("pre-roll".to_owned(), 6120.0)
        ]
    );
    let none = report();
    let v = parse(&none.to_json()).expect("parses");
    assert_eq!(v.get("load_ms"), Some(&Value::Null));
    assert_eq!(
        v.get("load_stages")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(0)
    );
}

/// A schema 3 report carries a tester benchmark's wait for the far field (its length, whether
/// it timed out, the far bytes at its end), `null` for a run that waited for none.
#[test]
fn a_schema_3_report_carries_the_far_fill() {
    let mut rec = Recorder::for_path(30.0);
    let mut r = report();
    rec.fill(&mut r);
    let v = parse(&r.to_json()).expect("parses");
    assert_eq!(v.get("far_fill"), Some(&Value::Null));
    rec.far_fill = Some(FarFill {
        ms: 31_250.0,
        timed_out: false,
        bytes: 187_654_321,
    });
    rec.fill(&mut r);
    let v = parse(&r.to_json()).expect("parses");
    let f = v.get("far_fill").expect("far_fill");
    assert_eq!(f.get("ms").and_then(Value::as_f64), Some(31_250.0));
    assert_eq!(f.get("timed_out"), Some(&Value::Bool(false)));
    assert_eq!(f.get("bytes").and_then(Value::as_f64), Some(187_654_321.0));
    rec.far_fill = Some(FarFill {
        ms: 300_000.0,
        timed_out: true,
        bytes: 9,
    });
    rec.fill(&mut r);
    let v = parse(&r.to_json()).expect("parses");
    assert_eq!(
        v.get("far_fill").and_then(|f| f.get("timed_out")),
        Some(&Value::Bool(true))
    );
}

/// 100 measured frames whose wall times are 1 to 100 ms in a shuffled order
/// (`(37 k mod 100) + 1` is a permutation), after 3 warm-up frames of 500 ms. Nearest rank over 1..=100:
/// p50 is the 50th value, 50 ms; p95 95; p99 99; max 100. Over 33.3 ms: 34..=100, 67
/// frames; over 100 ms: none (100 is not over).
#[test]
fn the_report_reads_nearest_rank_percentiles_and_hitches() {
    let mut rec = Recorder::for_path(30.0);
    for k in 0..3 {
        rec.push(0.5 * k as f32, 500.0, 1.0, None);
    }
    for k in 0..100u32 {
        let wall = f64::from((37 * k) % 100 + 1);
        rec.push(3.0 + k as f32 * 0.01, wall, wall / 2.0, Some(wall / 4.0));
    }
    let mut r = report();
    rec.fill(&mut r);
    assert_eq!(r.frames, 100);
    assert_eq!(r.warmup_frames, 3);
    assert_eq!(r.warmup_s, 1.0);
    let wall = r.wall_ms.expect("wall");
    assert_eq!(
        [wall.p50, wall.p95, wall.p99, wall.max],
        [50.0, 95.0, 99.0, 100.0]
    );
    let gpu = r.gpu_ms.expect("gpu");
    assert_eq!([gpu.p50, gpu.max], [12.5, 25.0]);
    assert_eq!(r.over_33ms, 67);
    assert_eq!(r.over_100ms, 0);

    let v = parse(&r.to_json()).expect("the report parses");
    let num = |path: &[&str]| {
        path.iter()
            .try_fold(&v, |v, k| v.get(k))
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("{path:?} is not a number"))
    };
    assert_eq!(num(&["schema"]), 3.0);
    assert_eq!(num(&["wall_ms", "p50"]), 50.0);
    assert_eq!(num(&["wall_ms", "p95"]), 95.0);
    assert_eq!(num(&["wall_ms", "p99"]), 99.0);
    assert_eq!(num(&["wall_ms", "max"]), 100.0);
    assert_eq!(num(&["cpu_ms", "p50"]), 25.0);
    assert_eq!(num(&["over_33ms"]), 67.0);
    assert_eq!(num(&["over_100ms"]), 0.0);
    assert_eq!(num(&["frames"]), 100.0);
    assert_eq!(num(&["warmup_frames"]), 3.0);
    assert_eq!(num(&["peak_rss_bytes"]), 123_456_789.0);
    assert_eq!(num(&["adapter", "vendor"]), f64::from(0x10de_u32));
    assert_eq!(v.get("scene").and_then(Value::as_str), Some("showcase"));
    assert_eq!(v.get("ended").and_then(Value::as_str), Some("completed"));
    assert_eq!(v.get("lamp").and_then(Value::as_str), Some("off"));
    assert_eq!(v.get("ore_kinds").and_then(Value::as_str), Some("three"));
    assert_eq!(
        v.get("ore_shares")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()),
        Some(vec![26214.0, 3277.0])
    );
    assert_eq!(
        v.get("output")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(2)
    );
    assert_eq!(
        v.get("adapter")
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str),
        Some("Test \"GPU\" \\ v2\nline")
    );
    let surface = |k: &str| {
        v.get("surface")
            .and_then(|s| s.get(k))
            .and_then(Value::as_str)
    };
    assert_eq!(surface("format"), Some("Bgra8Unorm"));
    assert_eq!(surface("color_space"), Some("Srgb"));
}

#[test]
fn a_string_with_a_quote_a_backslash_and_a_newline_is_escaped() {
    let mut out = String::new();
    write_json_string(&mut out, "a\"b\\c\nd\u{1}");
    assert_eq!(out, r#""a\"b\\c\nd\u0001""#);
    assert_eq!(parse(&out), Ok(Value::Str("a\"b\\c\nd\u{1}".to_owned())));
}

#[test]
fn missing_series_and_memory_are_null() {
    let r = report();
    let v = parse(&r.to_json()).expect("parses");
    assert_eq!(v.get("gpu_ms"), Some(&Value::Null));
    let r = RunReport {
        peak_rss_bytes: None,
        adapter: None,
        surface: None,
        ..report()
    };
    let v = parse(&r.to_json()).expect("parses");
    assert_eq!(v.get("peak_rss_bytes"), Some(&Value::Null));
    assert_eq!(v.get("scopes_top"), Some(&Value::Null));
    assert_eq!(v.get("allocs_per_frame_p50"), Some(&Value::Null));
    assert_eq!(v.get("allocs_per_frame_max"), Some(&Value::Null));
    assert_eq!(v.get("adapter"), Some(&Value::Null));
    assert_eq!(v.get("surface"), Some(&Value::Null));
    assert_eq!(v.get("settle"), Some(&Value::Null));
    let far = RunReport {
        settle: Some("far unsettled"),
        ..report()
    };
    let v = parse(&far.to_json()).expect("parses");
    assert_eq!(
        v.get("settle").and_then(Value::as_str),
        Some("far unsettled")
    );
    let headless = RunReport {
        surface: Some(SurfaceLine {
            format: "Rgba8Unorm".to_owned(),
            color_space: None,
        }),
        ..report()
    };
    let v = parse(&headless.to_json()).expect("parses");
    assert_eq!(
        v.get("surface").and_then(|s| s.get("color_space")),
        Some(&Value::Null)
    );
}

/// Past its capacity a series keeps its newest frames, and the hitch counts keep every
/// frame.
#[test]
fn a_full_recorder_keeps_its_newest_frames() {
    let mut rec = Recorder::for_path(1.0);
    let cap = rec.wall.v.capacity();
    for k in 0..(cap + 10) {
        rec.push(5.0, if k < 10 { 1000.0 } else { 1.0 }, 1.0, None);
    }
    let mut r = report();
    rec.fill(&mut r);
    assert_eq!(r.frames as usize, cap + 10);
    assert_eq!(r.over_100ms, 10);
    assert_eq!(r.wall_ms.map(|p| p.max), Some(1.0));
    assert_eq!(rec.wall.v.capacity(), cap);
}

/// The readings line's (`Enter`) median, the exit line's p50, the report's p50 and the
/// HUD frame row's p50 are one statistic, the nearest rank: an even series, where the upper median (4)
/// and the nearest rank (3) differ, gives 3 on each.
#[test]
fn the_median_and_the_p50_agree() {
    let ms = [4.0, 1.0, 3.0, 2.0, 6.0, 5.0];
    assert_eq!(
        percentile(&mut ms.to_vec(), 50.0),
        3.0,
        "the readings line's median"
    );
    let mut times = crate::run::hud_feed::RunTimes::default();
    for m in ms {
        times.push(m, Some(m), Some(m));
    }
    let line = times.line().expect("a frame was pushed");
    assert!(
        line.contains("frame CPU p50 3.000 ms") && line.contains("march GPU p50 3.000 ms"),
        "{line}"
    );
    assert_eq!(Percentiles::of(&mut ms.to_vec()).map(|p| p.p50), Some(3.0));
    let mut ring = crate::hud::FrameStats::new();
    for m in ms {
        ring.record((m / 1000.0) as f32);
    }
    assert!(
        (ring.frame_ms_p50() - 3.0).abs() < 1e-4,
        "{}",
        ring.frame_ms_p50()
    );
}

#[test]
fn percentiles_by_nearest_rank() {
    let mut v: Vec<f64> = (1..=100).rev().map(f64::from).collect();
    assert_eq!(percentile(&mut v, 50.0), 50.0);
    assert_eq!(percentile(&mut v, 99.0), 99.0);
    assert_eq!(percentile(&mut v, 100.0), 100.0);
    assert_eq!(percentile(&mut [3.0], 95.0), 3.0);
    assert!(percentile(&mut [], 50.0).is_nan());
}

/// The chunks a sync writes and those its time budget deferred are series of their own:
/// syncs writing 3, 5 and 7 chunks read p50 5, and the `sync:` line carries both.
#[test]
fn the_sync_series_counts_chunks_written_and_deferred() {
    let mut s = SyncSeries::with_capacity(8);
    for (chunks, deferred) in [(3, 0), (5, 2), (7, 4)] {
        s.push(&SyncStats {
            chunks,
            time_deferred_chunks: deferred,
            ..SyncStats::default()
        });
    }
    let p = s.percentiles().expect("three syncs");
    assert_eq!(p.get("chunks").map(|p| p.p50), Some(5.0));
    assert_eq!(p.get("time_deferred_chunks").map(|p| p.p50), Some(2.0));
    let line = s.line().expect("three syncs");
    assert!(
        line.contains("chunks 5/7, time deferred chunks 2/4,"),
        "{line}"
    );
}

#[test]
fn series_reads_newest_first_before_and_after_it_wraps() {
    let mut s = Series::with_capacity(3);
    s.push(1.0);
    s.push(2.0);
    assert_eq!(s.newest_first().collect::<Vec<_>>(), [2.0, 1.0]);
    s.push(3.0);
    s.push(4.0);
    s.push(5.0);
    assert_eq!(s.newest_first().collect::<Vec<_>>(), [5.0, 4.0, 3.0]);
}

/// `run.json` schema 3 carries `take` (`null` without `--take`, and `frames`, `wall_s`,
/// `settle_steps`, `residency` when present), and `residency_hash` is order-independent.
#[test]
fn a_schema_3_report_carries_the_take_object_and_sorted_residency_hash() {
    let none = report();
    let v = parse(&none.to_json()).expect("parses");
    assert_eq!(v.get("take"), Some(&Value::Null));

    let h1 = residency_hash(&mut [[2, 0, 1], [-1, 3, 0]], &mut [[5, 5, 5], [0, 0, 0]]);
    let h2 = residency_hash(&mut [[-1, 3, 0], [2, 0, 1]], &mut [[0, 0, 0], [5, 5, 5]]);
    let h3 = residency_hash(&mut [[-1, 3, 0], [2, 0, 1]], &mut [[0, 0, 0], [5, 5, 6]]);
    assert_eq!(h1.len(), 16);
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);

    let r = RunReport {
        take: Some(TakeLine {
            frames: 2,
            wall_s: 1.25,
            settle_steps: vec![12, 3],
            residency: vec![h1.clone(), h3.clone()],
        }),
        ..report()
    };
    let v = parse(&r.to_json()).expect("parses");
    let t = v.get("take").expect("take");
    assert_eq!(t.get("frames").and_then(Value::as_f64), Some(2.0));
    assert_eq!(t.get("wall_s").and_then(Value::as_f64), Some(1.25));
    let steps: Vec<f64> = t
        .get("settle_steps")
        .and_then(Value::as_array)
        .expect("steps")
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    assert_eq!(steps, [12.0, 3.0]);
    let res: Vec<&str> = t
        .get("residency")
        .and_then(Value::as_array)
        .expect("residency")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(res, [h1.as_str(), h3.as_str()]);
}
