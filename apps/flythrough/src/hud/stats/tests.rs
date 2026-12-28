//! The stats HUD's tests: its rows, its cadence and its samples.

use super::*;

/// The `pace` row names the mode and shows the window's median wall time beside the
/// frame's CPU and GPU, under the cpu row, for both modes; without a mode it is hidden.
#[test]
fn a_shown_hud_names_the_pace() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.write_rows(&mut out, &mut colors);
    assert!(!out.contains("pace "), "{out}");
    for (pace, want) in [
        ("free", "pace free  wall 16.50 / cpu 4.12 / gpu 1.75 ms"),
        (
            "compositor",
            "pace compositor  wall 16.50 / cpu 4.12 / gpu 1.75 ms",
        ),
    ] {
        s.pace = Some(pace);
        s.write_rows(&mut out, &mut colors);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "cpu 4.125 ms", "{out}");
        assert_eq!(lines[2], want, "{out}");
        assert_eq!(colors[2], HudColor::White);
        assert_eq!(lines.len(), colors.len());
    }
    s.march_ms = None;
    s.write_rows(&mut out, &mut colors);
    assert!(
        out.lines()
            .any(|l| l == "pace compositor  wall 16.50 / cpu 4.12 / gpu n/a ms"),
        "{out}"
    );
}

fn fed(ms: impl IntoIterator<Item = f32>) -> FrameStats {
    let mut s = FrameStats::new();
    for v in ms {
        s.record(v / 1000.0);
    }
    s
}

#[test]
fn equal_deltas_read_as_mean_median_and_p99() {
    let s = fed([5.0; RING]);
    let f = s.frame_ms();
    assert!((f.mean - 5.0).abs() < 1e-3, "mean {}", f.mean);
    assert!((f.p50 - 5.0).abs() < 1e-4, "p50 {}", f.p50);
    assert!((f.p99 - 5.0).abs() < 1e-4, "p99 {}", f.p99);
    assert!((s.fps() - 200.0).abs() < 0.1, "fps {}", s.fps());
}

/// One spike in a full window: index `round(0.99 x 239) = 237` of the sorted window is
/// still a 1 ms sample, so the spike shows in the max and not in the p99.
#[test]
fn one_spike_among_239_reads_in_the_max_not_the_p99() {
    let s = fed(std::iter::once(100.0).chain([1.0; RING - 1]));
    let f = s.frame_ms();
    assert!((f.p50 - 1.0).abs() < 1e-4, "p50 {}", f.p50);
    assert!((f.p99 - 1.0).abs() < 1e-4, "p99 {}", f.p99);
    assert!((f.max - 100.0).abs() < 1e-3, "max {}", f.max);
}

/// Three spikes in a full window sort to indices 237 to 239, so the p99 index
/// `round(0.99 x 239) = 237` holds a spike; the median index `round(0.5 x 239) = 120`
/// still holds 1 ms. Two spikes would leave index 237 at 1 ms.
#[test]
fn three_spikes_among_237_read_in_the_p99() {
    let s = fed([100.0; 3].into_iter().chain([1.0; RING - 3]));
    let f = s.frame_ms();
    assert!((f.p99 - 100.0).abs() < 1e-3, "p99 {}", f.p99);
    assert!((f.p50 - 1.0).abs() < 1e-4, "p50 {}", f.p50);
    assert!((f.max - 100.0).abs() < 1e-3, "max {}", f.max);
}

#[test]
fn a_known_sequence_reads_nearest_rank() {
    let s = fed((1..=100).map(|v| v as f32));
    assert_eq!(s.frames_total(), 100);
    assert!((s.fps() - 19.801_98).abs() < 1e-2, "fps {}", s.fps());
    assert!((s.frame_ms_avg() - 50.5).abs() < 1e-3);
    // Sorted 1..=100: nearest rank ceil(0.99 x 100) = 99 holds 99 ms.
    assert!((s.frame_ms_p99() - 99.0).abs() < 1e-3);
}

#[test]
fn an_empty_window_reads_zero() {
    let s = FrameStats::new();
    assert_eq!(s.fps(), 0.0);
    assert_eq!(s.frame_ms(), FrameMs::default());
    assert_eq!(s.samples().count(), 0);
}

#[test]
fn samples_are_chronological_after_wrap() {
    let mut s = FrameStats::new();
    for i in 0..(RING + 10) {
        s.record(i as f32);
    }
    let got: Vec<f32> = s.samples().collect();
    assert_eq!(got.len(), RING);
    assert_eq!(got.first().copied(), Some(10.0));
    assert_eq!(got.last().copied(), Some((RING + 9) as f32));
    assert!(got.windows(2).all(|w| w[1] == w[0] + 1.0));
}

/// The cadence driving a stub counter: no call while hidden, one on turning visible, then
/// one every `every`th visible frame.
#[test]
fn the_world_is_sampled_on_toggle_and_every_nth_visible_frame() {
    for every in [60, 240] {
        let mut cadence = Cadence::new(every);
        let mut calls = 0u32;
        let mut frame = |visible: bool, calls: &mut u32| {
            if cadence.due(visible) {
                *calls += 1;
            }
        };
        for _ in 0..300 {
            frame(false, &mut calls);
        }
        assert_eq!(calls, 0, "every {every}: hidden frames sample nothing");
        frame(true, &mut calls);
        assert_eq!(calls, 1, "every {every}: turning visible samples once");
        for _ in 0..120 {
            frame(true, &mut calls);
        }
        assert_eq!(calls, 1 + 120 / every, "every {every}: 120 visible frames");
    }
}

#[test]
fn hiding_and_showing_again_samples_on_the_toggle() {
    let mut c = Cadence::new(60);
    assert!(c.due(true));
    assert!(!c.due(true));
    assert_eq!(c.age(), 1);
    assert!(!c.due(false));
    assert!(c.due(true));
    assert_eq!(c.age(), 0);
}

#[test]
fn cpu_bytes_counts_full_brick_voxels_and_chunks_and_the_pool() {
    assert_eq!(cpu_bytes_estimate(0, 1, 0), 1024);
    let old = 3 * 1024 + 2 * size_of::<Chunk>() as u64;
    assert_eq!(cpu_bytes_estimate(2, 3, 0), old);
    assert_eq!(cpu_bytes_estimate(2, 3, 4096), old + 4_194_304);
}

#[test]
fn an_edit_line_reads_like_the_printed_one() {
    let e = EditLine {
        verb: "carved",
        counts: vec![("rock".to_owned(), 1234), ("ore".to_owned(), 12)],
        chunks: 3,
        ms: 0.214,
    };
    assert_eq!(
        e.to_string(),
        "carved: rock 1234, ore 12 (3 chunks, 0.21 ms)"
    );
    let none = EditLine {
        verb: "filled",
        ..EditLine::default()
    };
    assert_eq!(none.to_string(), "filled: nothing (0 chunks, 0.00 ms)");
}

#[test]
fn a_row_over_its_line_is_yellow_and_one_per_line() {
    let stats = HudStats {
        frame_ms: FrameMs {
            mean: 10.0,
            p50: 10.0,
            p99: 20.0,
            max: 20.0,
        },
        march_ms: Some(1.0),
        upload_ms: 2.0,
        ..HudStats::default()
    };
    let (mut out, mut colors) = (String::new(), Vec::new());
    stats.write_rows(&mut out, &mut colors);
    assert_eq!(out.lines().count(), colors.len());
    assert_eq!(colors[0], HudColor::Yellow, "frame p99 over 16.67 ms");
    assert_eq!(colors[2], HudColor::White, "march under 3 ms");
    assert_eq!(colors[3], HudColor::Yellow, "upload over 1 ms");
    assert!(out.lines().any(|l| l == "cpu bytes 0 (estimate)"));
    assert_eq!(stats.to_string(), out.trim_end());
    let spike = HudStats {
        frame_ms: FrameMs {
            max: 40.0,
            ..FrameMs::default()
        },
        ..HudStats::default()
    };
    spike.write_rows(&mut out, &mut colors);
    assert_eq!(colors[0], HudColor::Red, "a frame over 33.3 ms");
}

/// The steps row appears only with a steps sample, before the format row, and reads the
/// sample's five figures.
#[test]
fn the_steps_row_prints_the_last_frame_s_sample() {
    let stats = HudStats {
        steps: Some(StepsSample {
            mean_steps: 15.55,
            p99_steps: 84,
            block_max_mean: 31.2,
            mean_loads: 12.4,
            mean_pool_reads: 2.45,
            key: None,
        }),
        ..HudStats::default()
    };
    let lines = stats.to_string();
    let lines: Vec<&str> = lines.lines().collect();
    assert_eq!(
        lines[lines.len() - 2],
        "steps per ray mean 15.55 p99 84 block-max mean 31.20; loads mean 12.40, pool 2.45"
    );
    assert!(lines[lines.len() - 1].starts_with("format "));
    assert!(
        !HudStats::default()
            .to_string()
            .lines()
            .any(|l| l.starts_with("steps per ray")),
        "no row without a sample"
    );
}

/// The cutaway row follows the camera row while the view is on, and is absent otherwise.
#[test]
fn the_cutaway_row_shows_while_the_view_is_on() {
    let stats = HudStats {
        cutaway: Some("auto"),
        ..HudStats::default()
    };
    let text = stats.to_string();
    let lines: Vec<&str> = text.lines().collect();
    let i = lines
        .iter()
        .position(|l| l.contains(", fly at "))
        .expect("the camera row");
    assert_eq!(lines[i + 1], "cutaway (auto)");
    assert!(
        !HudStats::default()
            .to_string()
            .lines()
            .any(|l| l.starts_with("cutaway")),
        "no row while the view is off"
    );
}

/// The camera row names the chunk first and closes on the eye's three coordinates, each named
/// in full.
#[test]
fn the_camera_row_closes_on_the_eye() {
    let stats = HudStats {
        camera: [-352.84, -30.2, 671.8],
        chunk: [-6, -1, 10],
        ..HudStats::default()
    };
    let text = stats.to_string();
    assert!(
        text.lines()
            .any(|l| l == "chunk -6 -1 10, fly at x -352.8 y -30.2 z 671.8 (voxels)"),
        "{text}"
    );
}

/// The pressure row follows the mirror row when there is a reading: yellow past 0.9, its two
/// terms apart (a bounded level's records read full while its pool does not), and with the
/// full radius while streaming.
#[test]
fn a_pressure_reading_adds_its_row() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.pressure = Some(Pressure {
        pressure: 0.921_875,
        terms: [0.921_875, 0.5],
        budget_bytes: 3 << 30,
        r_full: Some([15, 16]),
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 13);
    assert_eq!(
        lines[5],
        "mirror pressure 0.922 (units 0.922, records 0.500) of 3221225472 B, r_full 15 of 16"
    );
    assert_eq!(colors[5], HudColor::Yellow);
    s.pressure = Some(Pressure {
        pressure: 1.0,
        terms: [0.25, 1.0],
        budget_bytes: 1 << 20,
        r_full: None,
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[5],
        "mirror pressure 1.000 (units 0.250, records 1.000) of 1048576 B"
    );
    assert_eq!(colors[5], HudColor::Yellow);
}

/// The golden's fixture: twelve rows, the frame and upload rows yellow, the rest white.
#[test]
fn fixed_stats_format_to_their_rows() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    HudStats::fixed().write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 12);
    assert_eq!(
        lines[0],
        "fps 58.8  frame mean 17.00 p50 16.50 p99 24.25 max 31.50 ms (240 frames)"
    );
    assert_eq!(lines[2], "gpu march 1.750 ms  hud 0.038 ms");
    assert_eq!(lines[3], "upload 1310720 B, 3 chunks, 1.500 ms");
    assert_eq!(
        lines[4],
        "mirror 268435456 B live, gpu pool 245760 live / 16384 free slots"
    );
    assert_eq!(lines[9], "carved: rock 4169 (2 chunks, 0.25 ms)");
    let yellow: Vec<usize> = (0..colors.len())
        .filter(|&i| colors[i] != HudColor::White)
        .collect();
    assert_eq!(yellow, [0, 3]);
    assert!(colors.iter().all(|&c| c != HudColor::Red));
}

/// The queue row counts the chunks in view still waiting from the queue's in-view census, of
/// them the coarse ones, and the seconds their need takes at the given rate: 12 waiting
/// needing 6.0e7 samples at 1.5e7 a second drain in 4.0 s; nothing drawn reads `n/a`.
#[test]
fn the_queue_row_counts_the_view() {
    let mut st = svet_render::bake::QueueStats::default();
    st.in_view.chunks = [[3, 1], [2, 2], [2, 2]];
    st.in_view.samples = 60_000_000;
    assert_eq!(
        queue_row(&st, 1.5e7, [1.254, 0.404, 0.85], ""),
        "in view: 12 waiting (5 coarse), drain 4.0 s, withdrawn 0, step 1.25 ms (render 0.40, movable 0.85)"
    );
    assert_eq!(
        queue_row(&st, 0.0, [1.254, 0.404, 0.85], ""),
        "in view: 12 waiting (5 coarse), drain n/a, withdrawn 0, step 1.25 ms (render 0.40, movable 0.85)"
    );
    let keyed = svet_render::bake::QueueStats { keys: 40, ..st };
    assert_eq!(
        queue_row(&keyed, 1.5e7, [1.254, 0.404, 0.85], ""),
        "in view: 12 waiting (5 coarse), drain 4.0 s, withdrawn 0, step 1.25 ms (render 0.40, movable 0.85), key 40"
    );
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.write_rows(&mut out, &mut colors);
    assert!(!out.contains("in view:"), "{out}");
    s.queue = Some(queue_row(&st, 1.5e7, [1.254, 0.404, 0.85], ""));
    s.write_rows(&mut out, &mut colors);
    assert!(
        out.lines()
            .any(|l| l == "in view: 12 waiting (5 coarse), drain 4.0 s, withdrawn 0, step 1.25 ms (render 0.40, movable 0.85)"),
        "{out}"
    );
    assert_eq!(out.lines().count(), colors.len());
}

/// The lighting row shows the store's chunks, megabytes and missing pixels under the store,
/// and the missing-light mode with its fallback and still-black pixels.
#[test]
fn the_store_row_reads_its_counts() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.lighting = Some(LightingRow {
        passes: vec![("light", 0.5)],
        light_samples: 7,
        live_probes: None,
        store: Some(svet_render::bake::StoreStats {
            chunks: 12,
            bytes: 3_400_000,
            missing: 56,
            brick_reads: 0,
            coarse_reads: 0,
            coarse_chunks: 0,
            fallback: 40,
            still_black: 16,
            ..Default::default()
        }),
        missing_light: "chain",
        store_note: ", queue depth 4, coarse 2, jobs 9, slice 1.25 ms".to_owned(),
        modes: "light baked".to_owned(),
        sizes: None,
    });
    s.write_rows(&mut out, &mut colors);
    assert!(
        out.contains(
            "store 12 3.4 MB missing 56 (light chain: fallback 40 black 16), queue depth 4, coarse 2, jobs 9, slice 1.25 ms; light baked"
        ),
        "{out}"
    );
}

/// The lighting rows follow the march row: every pass's time, yellow when light,
/// temporal and the probe update and gather pass the 6.0 ms line or the filter the 3.0 ms
/// one, then the light samples, the live probes and the modes.
#[test]
fn the_lighting_rows_follow_the_march_row() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.lighting = Some(LightingRow {
        passes: vec![
            ("hit", 1.25),
            ("light", 4.5),
            ("temporal", 0.5),
            ("atrous", 2.5),
            ("probes", 0.25),
            ("gather", 0.5),
        ],
        light_samples: 18_522,
        live_probes: Some(9_876),
        store: Some(svet_render::bake::StoreStats {
            chunks: 806,
            bytes: 15_400_000,
            missing: 3,
            brick_reads: 59_724,
            ..Default::default()
        }),
        store_note: String::new(),
        missing_light: "",
        modes: "lamp off".to_owned(),
        sizes: None,
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 14);
    assert_eq!(
        lines[3],
        "gpu hit 1.25 light 4.50 temporal 0.50 atrous 2.50 probes 0.25 gather 0.50 ms"
    );
    assert_eq!(
        lines[4],
        "lights 18522 samples, 9876 probes live, store 806 15.4 MB missing 3 brick level 59724; lamp off"
    );
    assert_eq!(colors[3], HudColor::White);
    s.lighting.as_mut().unwrap().passes[5].1 = 1.25;
    s.write_rows(&mut out, &mut colors);
    assert_eq!(
        colors[3],
        HudColor::Yellow,
        "light, temporal, probes and gather over 6.0 ms"
    );
    s.lighting.as_mut().unwrap().passes[5].1 = 0.5;
    s.lighting.as_mut().unwrap().live_probes = None;
    s.lighting.as_mut().unwrap().store = None;
    s.write_rows(&mut out, &mut colors);
    assert_eq!(out.lines().nth(4), Some("lights 18522 samples; lamp off"));
    s.lighting.as_mut().unwrap().passes[1].1 = 6.0;
    s.write_rows(&mut out, &mut colors);
    assert_eq!(colors[3], HudColor::Yellow, "light + temporal over 6.0 ms");
}

/// The exposure row follows the march row's block (here, with no lighting rows, the march
/// row) and reads the mode, the exposure and the metered scene in EV; in auto, the
/// settled exposure too.
#[test]
fn the_exposure_row_names_the_mode_and_the_scene() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.exposure = Some(ExposureRow {
        mode: "manual".to_owned(),
        ev: 0.0,
        scene_ev: Some(-7.94),
        target_ev: None,
        ceiling: None,
        strength: None,
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[3], "exposure manual +0.00 EV  scene -7.9 EV");
    assert_eq!(colors[3], HudColor::White);
    s.exposure = Some(ExposureRow {
        mode: "auto eye".to_owned(),
        ev: 2.411,
        scene_ev: None,
        target_ev: Some(5.526),
        ceiling: Some(2.0),
        strength: None,
    });
    s.write_rows(&mut out, &mut colors);
    assert_eq!(
        out.lines().nth(3),
        Some("exposure auto eye +2.41 EV  scene n/a  settles +5.53 EV  ceiling +2.00 EV")
    );
}

/// Under FSR 2 a row follows the light samples: FSR 2's passes' total and the two sizes, and
/// the gpu row leaves the passes out; the total and the composite count towards the 1.5 ms
/// line.
#[test]
fn the_upscale_row_sums_fsr2s_passes() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.lighting = Some(LightingRow {
        passes: vec![
            ("composite", 0.2),
            ("fsr2 input", 0.1),
            ("fsr2 accumulate", 0.4),
            ("fsr2 tone", 0.05),
        ],
        light_samples: 0,
        live_probes: None,
        store: None,
        store_note: String::new(),
        missing_light: "",
        modes: "lamp off".to_owned(),
        sizes: Some(FrameSizes {
            internal: [1280, 720],
            output: [1920, 1080],
            window: None,
            upscaling: true,
        }),
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[5], "fsr2 0.55 ms, 1280x720 to 1920x1080");
    assert_eq!(colors[5], HudColor::White);
    assert!(!out.contains("fsr2 input"), "{out}");
    s.lighting.as_mut().unwrap().passes[2].1 = 1.4;
    s.write_rows(&mut out, &mut colors);
    assert_eq!(colors[5], HudColor::Yellow, "0.2 + 1.55 over 1.5 ms");
}

/// In a window the size row reads the internal, the output and the window's size, so a
/// profile that renders at its hint while the window scales it shows on screen; with no
/// upscaler it reads the output and the window.
#[test]
fn the_size_row_reads_the_window_beside_the_internal_and_output_sizes() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.lighting = Some(LightingRow {
        passes: vec![("composite", 0.2), ("fsr2 accumulate", 0.4)],
        light_samples: 0,
        live_probes: None,
        store: None,
        store_note: String::new(),
        missing_light: "",
        modes: "lamp off".to_owned(),
        sizes: Some(FrameSizes {
            internal: [853, 480],
            output: [1280, 720],
            window: Some([2530, 1378]),
            upscaling: true,
        }),
    });
    s.write_rows(&mut out, &mut colors);
    assert_eq!(
        out.lines().nth(5),
        Some("fsr2 0.40 ms, 853x480 to 1280x720, window 2530x1378")
    );
    let z = s.lighting.as_mut().unwrap().sizes.as_mut().unwrap();
    (z.internal, z.upscaling) = ([1280, 720], false);
    s.write_rows(&mut out, &mut colors);
    assert_eq!(out.lines().nth(5), Some("frame 1280x720, window 2530x1378"));
    assert_eq!(colors[5], HudColor::White);
}

/// A pad row sits before the format row, and a run without a pad source shows none.
#[test]
fn the_pad_row_shows_before_the_format_row() {
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.pad = Some(PadRow {
        name: "PS5 Controller".to_owned(),
        power: Some(PadPower::Charging(5)),
    });
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 13);
    assert_eq!(lines[11], "pad PS5 Controller, charging 5%");
    assert_eq!(lines[12], "format 6 us");
    assert_eq!(colors[11], HudColor::White);
}

#[test]
fn rss_and_peak_rss_read_on_supported_platforms() {
    if cfg!(any(target_os = "linux", windows, target_os = "macos")) {
        let page = page_bytes();
        assert!(page.is_power_of_two() && page >= 4096, "page {page}");
        assert!(rss_bytes(page).is_some_and(|b| b > 0));
        assert!(crate::app::peak_rss_bytes().is_some_and(|b| b > 0));
    }
}

/// Darwin `getrusage(RUSAGE_SELF).ru_maxrss` is already in bytes (unlike Linux KiB); converting
/// it must not multiply by 1024 on macOS.
#[test]
fn rusage_maxrss_units_differ_between_macos_and_linux() {
    assert_eq!(rusage_maxrss_to_bytes(65_536, true), Some(65_536));
    assert_eq!(rusage_maxrss_to_bytes(65_536, false), Some(65_536 * 1024));
    assert_eq!(rusage_maxrss_to_bytes(0, true), None);
    assert_eq!(rusage_maxrss_to_bytes(-1, true), None);
    assert_eq!(rusage_maxrss_to_bytes(-1, false), None);
}

/// The sky row appears only while a sky is set, and reads the sky passes' and the light
/// pass's GPU time, the exposure in EV and the body lighting the frame.
#[test]
fn the_sky_row_reads_its_passes_exposure_and_body() {
    let stats = HudStats {
        sky: Some(SkyRow {
            sky_ms: 0.125,
            light_ms: 1.75,
            ev: -9.8125,
            body: "moon",
        }),
        ..HudStats::default()
    };
    assert!(
        stats.to_string().lines().any(
            |l| l == "sky passes 0.12 ms  light 1.75 ms (sky on)  exposure -9.81 EV  body moon"
        ),
        "{stats}"
    );
    assert!(
        !HudStats::default()
            .to_string()
            .lines()
            .any(|l| l.starts_with("sky passes")),
        "no row without a sky"
    );
}

/// With the key light's ray read, the steps row ends with its mean and p99 steps; the
/// direct target's texels that cast it (alpha 1) give those figures.
#[test]
fn the_steps_row_names_the_key_light_s_ray() {
    let texels = [
        [10.0, 20.0, 2.0, 1.0],
        [30.0, 40.0, 4.0, 1.0],
        [99.0, 99.0, 9.0, 0.0],
    ];
    let (n, [mean, p99, loads, pool]) =
        crate::run::hud_lines::key_ray_steps(&texels).expect("two rays cast");
    assert_eq!((n, mean, loads, pool), (2, 20.0, 30.0, 3.0));
    assert!((10.0..=30.0).contains(&p99), "{p99}");
    assert!(crate::run::hud_lines::key_ray_steps(&[[5.0, 5.0, 5.0, 0.0]]).is_none());
    let stats = HudStats {
        steps: Some(StepsSample {
            key: Some([20.0, 30.0]),
            ..StepsSample::default()
        }),
        ..HudStats::default()
    };
    assert!(
        stats
            .to_string()
            .lines()
            .any(|l| l.starts_with("steps per ray")
                && l.ends_with("; key ray steps mean 20.00 p99 30")),
        "{stats}"
    );
}

/// Each row's line is its budget scope's, read from one table: the frame, march, upload
/// (the sync's streaming line), lighting, denoise and upscale lines equal
/// `profiler::budget::LINES`' entries, and those are the values the rows have been coloured by.
#[test]
fn the_rows_lines_are_the_budget_scopes_lines() {
    use crate::profiler::budget::LINES;
    let line = |b: Budget| LINES.iter().find(|l| l.budget == b).unwrap().line_ms as f32;
    for (row, b, ms) in [
        (FRAME_LINE_MS, Budget::Frame, 1000.0 / 60.0),
        (MARCH_LINE_MS, Budget::March, 3.0),
        (UPLOAD_LINE_MS, Budget::Sync, 1.0),
        (LIGHTING_LINE_MS, Budget::Lighting, 6.0),
        (DENOISE_LINE_MS, Budget::Denoise, 3.0),
        (UPSCALE_LINE_MS, Budget::Upscale, 1.5),
    ] {
        assert_eq!(row, line(b), "{b:?}");
        assert_eq!(row, ms, "{b:?}");
    }
    assert_eq!(line(Budget::Step), 1.0, "the queue step's provisional line");
}

/// The budget row sits under the cpu row, reads the window's counts per scope, and is yellow
/// with any overrun in the window, white with none; without counts it is hidden.
#[test]
fn the_over_row_counts_the_budget_scopes_overruns() {
    use crate::profiler::budget::{Counts, OverRow};
    let counts = |frame, sync| {
        OverRow([
            Counts {
                frames: 240,
                over: frame,
            },
            Counts {
                frames: 240,
                over: sync,
            },
            Counts {
                frames: 240,
                over: 0,
            },
        ])
    };
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.write_rows(&mut out, &mut colors);
    assert!(!out.contains("over:"), "{out}");
    s.over = Some(counts(3, 12));
    s.write_rows(&mut out, &mut colors);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[1], "cpu 4.125 ms");
    assert_eq!(
        lines[2],
        "over: frame 3/240  mirror sync 12/240  light queue: step 0/240"
    );
    assert_eq!(colors[2], HudColor::Yellow);
    s.over = Some(counts(0, 0));
    s.write_rows(&mut out, &mut colors);
    assert_eq!(
        out.lines().nth(2),
        Some("over: frame 0/240  mirror sync 0/240  light queue: step 0/240")
    );
    assert_eq!(colors[2], HudColor::White);
}

/// The allocation row sits under the cpu row (with no budget row) and reads the last frame's
/// count and bytes in white; without a count it is hidden.
#[test]
fn the_allocs_row_reads_the_last_frames_count() {
    use crate::profiler::alloc::Allocs;
    let (mut out, mut colors) = (String::new(), Vec::new());
    let mut s = HudStats::fixed();
    s.write_rows(&mut out, &mut colors);
    assert!(!out.contains("allocs/frame"), "{out}");
    s.allocs = Some(Allocs {
        count: 3,
        bytes: 192,
    });
    s.write_rows(&mut out, &mut colors);
    assert_eq!(out.lines().nth(2), Some("allocs/frame 3 (192 B)"));
    assert_eq!(colors[2], HudColor::White);
}

/// The `perf` page's pass rows of `s`: those the rank writes (`1  light  1.85 ms`, `+3
/// others  0.41 ms`), as (name, ms).
fn ranked(s: &HudStats) -> Vec<(String, f32)> {
    let (mut out, mut colors) = (String::new(), Vec::new());
    s.write_page(pages::Page::Perf, &mut out, &mut colors);
    out.lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit() || c == '+'))
        .map(|l| {
            let ms = l.trim_end_matches(" ms").rsplit("  ").next().unwrap();
            let name = l.rsplit_once("  ").unwrap().0;
            (name.to_owned(), ms.parse().unwrap())
        })
        .collect()
}

/// `s` with the passes `passes` (and their sum as the `gpu` figure), ranked on one frame.
fn with_passes(passes: &[(&'static str, f32)]) -> HudStats {
    let mut s = HudStats::fixed();
    s.lighting = Some(LightingRow {
        passes: passes.to_vec(),
        ..Default::default()
    });
    s.march_ms = Some(passes.iter().map(|&(_, v)| v).sum());
    s.rank.push(passes, 16.7);
    s
}

/// Plan 0118 Phase 4 (amended 2026-12-02): eight passes give five rows in falling time order
/// and `+3 others` with the three smallest summed, the six adding to the `gpu` figure; four
/// passes give four rows and no `others`; FSR 2's two passes rank as one `fsr2` row with
/// their sum. The whole dump keeps every pass in its fixed order.
#[test]
fn the_perf_page_ranks_the_five_costliest_passes() {
    let eight = [
        ("march", 0.5),
        ("light", 1.85),
        ("temporal", 0.25),
        ("probes", 0.75),
        ("gather", 0.125),
        ("atrous", 1.25),
        ("composite", 0.0625),
        ("present", 1.0),
    ];
    let s = with_passes(&eight);
    let rows = ranked(&s);
    let names: Vec<&str> = rows.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "1  light",
            "2  atrous",
            "3  present",
            "4  probes",
            "5  march",
            "+3 others"
        ]
    );
    assert_eq!(rows[5].1, 0.44, "0.25 + 0.125 + 0.0625, to two places");
    let sum: f32 = rows.iter().map(|&(_, v)| v).sum();
    assert!((sum - s.march_ms.unwrap()).abs() < 0.01, "{sum}");
    let mut dump = String::new();
    s.write_rows(&mut dump, &mut Vec::new());
    assert!(
        dump.contains(
            "gpu march 0.50 light 1.85 temporal 0.25 probes 0.75 gather 0.12 atrous 1.25 composite 0.06 present 1.00 ms"
        ),
        "{dump}"
    );
    let four = with_passes(&eight[..4]);
    let names: Vec<String> = ranked(&four).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["1  light", "2  probes", "3  march", "4  temporal"]);
    let fsr = with_passes(&[("march", 1.0), ("fsr2 a", 0.75), ("fsr2 b", 0.5)]);
    assert_eq!(
        ranked(&fsr),
        [("1  fsr2".to_owned(), 1.25), ("2  march".to_owned(), 1.0)]
    );
}

/// Plan 0118 Phase 4: two passes whose times cross every frame keep their order between two
/// re-ranks [`pages::RANK_EVERY_MS`] of fed frame time apart, and take the order of their
/// means at the re-rank.
#[test]
fn the_rank_holds_for_half_a_second() {
    let mut r = pages::Rank::default();
    r.push(&[("a", 1.0), ("b", 2.0)], 10.0);
    assert_eq!(r.order(), ["b", "a"], "the first frame ranks");
    // Frames of 10 ms: the next re-rank comes when 500 ms are fed, the 50th frame on.
    for i in 1..50 {
        let (a, b) = if i % 2 == 0 { (1.0, 2.0) } else { (4.0, 0.5) };
        r.push(&[("a", a), ("b", b)], 10.0);
        assert_eq!(r.order(), ["b", "a"], "held at frame {i}");
    }
    // The 50th: a's mean over the window (2.5) is over b's (1.25).
    r.push(&[("a", 1.0), ("b", 2.0)], 10.0);
    assert_eq!(r.order(), ["a", "b"]);
}

/// Plan 0118 Phase 4 (amended 2026-12-02): a mirror of 503316480 B live in a 3221225472 B
/// reservation and a pool of 1000 live, 3000 free slots read as used of capacity; a pressure
/// of 0.922 reads `mirror pressure 92 % of 3072 MB` in yellow; the RSS row holds no `/` and
/// no `%`.
#[test]
fn the_memory_page_shows_pools_used_of_capacity() {
    let mut s = HudStats::fixed();
    s.mirror_bytes = 503_316_480;
    s.pool_live = 1000;
    s.pool_free = 3000;
    s.pressure = Some(Pressure {
        pressure: 0.922,
        terms: [0.922, 0.5],
        budget_bytes: 3_221_225_472,
        r_full: Some([15, 16]),
    });
    let (mut out, mut colors) = (String::new(), Vec::new());
    s.write_page(pages::Page::Memory, &mut out, &mut colors);
    let rows: Vec<&str> = out.lines().collect();
    let at = |prefix: &str| {
        rows.iter()
            .position(|r| r.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix} row in {out}"))
    };
    assert_eq!(rows[at("mirror 4")], "mirror 480 / 3072 MB (16 %)");
    assert_eq!(colors[at("mirror 4")], HudColor::White);
    assert_eq!(rows[at("gpu pool")], "gpu pool 1000 / 4000 slots (25 %)");
    let p = at("mirror pressure");
    assert_eq!(rows[p], "mirror pressure 92 % of 3072 MB, r_full 15 of 16");
    assert_eq!(colors[p], HudColor::Yellow);
    let rss = rows[at("rss")];
    assert!(!rss.contains('/') && !rss.contains('%'), "{rss}");
}

/// The far row (Plan 0139 Phase 4): each level's resident clip chunks against the ball, then
/// the clip chunks in view the mirror still waits for, then the far bytes live and the
/// overlay; yellow while a level is short of its ball. With no far field in the mirror the
/// row has no waiting clause.
#[test]
fn the_far_row_names_the_clip_chunks_in_view_still_waiting() {
    let mut s = HudStats::fixed();
    let mut far = FarSample {
        levels: 3,
        resident: [44_228, 43_491, 24_127, 0, 0],
        ball: [44_473; 5],
        waiting: Some(310),
        live_bytes: 94 << 20,
        overlay: (0, 0),
    };
    let row = |s: &HudStats| {
        let (mut out, mut colors) = (String::new(), Vec::new());
        s.write_page(pages::Page::Memory, &mut out, &mut colors);
        let i = out
            .lines()
            .position(|r| r.starts_with("far levels"))
            .unwrap_or_else(|| panic!("no far row in {out}"));
        (
            out.lines().nth(i).expect("found above").to_owned(),
            colors[i],
        )
    };
    s.world.far = Some(far);
    assert_eq!(
        row(&s),
        (
            "far levels 44228 43491 24127 of 44473, 310 in view waiting, 94 MiB live, overlay 0 (0 B)"
                .to_owned(),
            HudColor::Yellow
        )
    );
    far.resident = [44_473; 5];
    far.waiting = None;
    s.world.far = Some(far);
    assert_eq!(
        row(&s),
        (
            "far levels 44473 44473 44473 of 44473, 94 MiB live, overlay 0 (0 B)".to_owned(),
            HudColor::White
        )
    );
}

/// Plan 0201: when the outer clip level uses a larger ball (`r_clip_outer = 22` -> `44,473`
/// beside `r_clip = 17` -> `20,479`), the far row prints `of 20479/44473`, stays yellow while
/// L5 is still filling past `20,479`, and turns white once every level reaches its own ball.
#[test]
fn the_far_row_formats_and_highlights_split_outer_ball() {
    let mut s = HudStats::fixed();
    let ball = [20_479, 20_479, 20_479, 20_479, 44_473];
    let row = |s: &HudStats| {
        let (mut out, mut colors) = (String::new(), Vec::new());
        s.write_page(pages::Page::Memory, &mut out, &mut colors);
        let i = out
            .lines()
            .position(|r| r.starts_with("far levels"))
            .unwrap_or_else(|| panic!("no far row in {out}"));
        (
            out.lines().nth(i).expect("found above").to_owned(),
            colors[i],
        )
    };
    s.world.far = Some(FarSample {
        levels: 5,
        resident: [20_479, 20_479, 20_479, 20_479, 20_479],
        ball,
        waiting: Some(42),
        live_bytes: 120 << 20,
        overlay: (0, 0),
    });
    assert_eq!(
        row(&s),
        (
            "far levels 20479 20479 20479 20479 20479 of 20479/44473, 42 in view waiting, 120 MiB live, overlay 0 (0 B)"
                .to_owned(),
            HudColor::Yellow
        )
    );
    s.world.far = Some(FarSample {
        levels: 5,
        resident: [20_479, 20_479, 20_479, 20_479, 44_473],
        ball,
        waiting: None,
        live_bytes: 120 << 20,
        overlay: (0, 0),
    });
    assert_eq!(
        row(&s),
        (
            "far levels 20479 20479 20479 20479 44473 of 20479/44473, 120 MiB live, overlay 0 (0 B)"
                .to_owned(),
            HudColor::White
        )
    );
}
