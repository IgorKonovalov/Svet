//! A camera path run end to end: the fly-through headless on the software adapter (`--adapter
//! llvmpipe`) with a tester benchmark's flags writes its `run.json`. Skipped where the machine
//! has no software adapter, and failed there under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.

use flythrough::test_support as support;

use std::process::Command;

use flythrough::path::{PathMode, Scene};
use flythrough::report::json::{self, Value};

/// The outdoor benchmark's flags as the tester passes them (the scene's, the mode's,
/// `--tester`, the path), headless on lavapipe at 64 x 36 for 130 frames with the residency cut
/// to 6,8 chunks and the far field off, its report in a scratch folder: the run exits 0, and
/// `run.json` names the outdoor scene and path, the benchmark mode and the lamp off, carries
/// the `streaming` block and no `far_fill`, and its measured and warm-up frames add up to the
/// 129 world frames after frame 0.
///
/// The far field is off because a tester benchmark over a placed far field holds its start for
/// the field's fill, by wall time up to `path::FAR_WAIT_MAX_S` (`Run::far_wait_step`), and on
/// lavapipe the fill outlasts the run's 130 frames: the report then has no recorded frame. The
/// wait is the CPU test `a_tester_benchmark_holds_its_start_for_the_far_field`'s.
#[test]
#[ignore = "soak"]
fn a_path_run_writes_its_report() {
    path_run_writes_its_report(Scene::Outdoor);
}

/// The ruins benchmark the same way: the tester's fifth scene runs headless in benchmark mode.
#[test]
#[ignore = "soak"]
fn the_ruins_path_run_writes_its_report() {
    path_run_writes_its_report(Scene::Ruins);
}

fn path_run_writes_its_report(scene: Scene) {
    if !support::has_software_adapter() {
        return;
    }
    let dir = std::env::temp_dir().join(format!(
        "svet-gpu-path-{}-{}",
        scene.name(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mode = PathMode::Bench;
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args(scene.flags())
        .args(mode.flags())
        .args([
            "--tester",
            "--path",
            scene.name(),
            "--path-mode",
            mode.name(),
        ])
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--frames",
            "130",
            "--render",
            "64x36",
            "--residency",
            "6,8",
            "--far-field",
            "off",
            "--report",
        ])
        .arg(&dir)
        .output()
        .expect("the fly-through runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}: stderr:\n{stderr}", out.status);
    let text = std::fs::read_to_string(dir.join("run.json")).expect("run.json");
    let v = json::parse(&text).expect("run.json parses");
    let word = |key: &str| v.get(key).and_then(Value::as_str);
    let num = |key: &str| {
        v.get(key)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("no {key} in\n{text}"))
    };
    assert_eq!(word("scene"), Some(scene.name()), "{text}");
    assert_eq!(word("path"), Some(scene.name()), "{text}");
    assert_eq!(word("mode"), Some("bench"), "{text}");
    assert_eq!(word("lamp"), Some("off"), "{text}");
    assert!(
        matches!(v.get("streaming"), Some(Value::Obj(_))),
        "streaming is an object in\n{text}"
    );
    assert!(
        matches!(v.get("far_fill"), Some(Value::Null)),
        "no far wait without a far field: {text}"
    );
    assert_eq!(
        num("frames") + num("warmup_frames"),
        129.0,
        "world frames only: {text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan 0146 Phase 1: `--take DIR` on the showcase path with `--exposure auto --frames 6
/// --render 160x90` on lavapipe writes `frame-00000.png` through `frame-00005.png`, exposes
/// `frame-00000.png` non-white (`< 220 / 255`, matching `frame-00005.png` within 10 %), and
/// writes `run.json` with `take.frames == 6` and every `settle_steps` entry `>= 3` (`IDLE_STEPS`).
/// Soak: 142.4 s debug on lavapipe (2026-12-22, Ryzen 9 5900HS), over the 10 s soak line.
#[test]
#[ignore = "soak"]
fn take_writes_exact_frames_adapted_frame_zero_and_report() {
    if !support::has_software_adapter() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("svet-gpu-take-showcase-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--source",
            "showcase",
            "--path",
            "showcase",
            "--exposure",
            "auto",
            "--frames",
            "6",
            "--render",
            "160x90",
            "--take",
        ])
        .arg(&dir)
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "{}:\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );

    let mut pngs: Vec<String> = std::fs::read_dir(&dir)
        .expect("take dir")
        .filter_map(|e| {
            let name = e.ok()?.file_name().to_string_lossy().into_owned();
            name.ends_with(".png").then_some(name)
        })
        .collect();
    pngs.sort();
    let expected: Vec<String> = (0..6).map(|n| format!("frame-{n:05}.png")).collect();
    assert_eq!(pngs, expected, "exact take PNG sequence");

    let mean_luma = |name: &str| -> f64 {
        let dec = png::Decoder::new(std::io::BufReader::new(
            std::fs::File::open(dir.join(name)).expect("png opens"),
        ));
        let mut r = dec.read_info().expect("png header");
        let mut buf = vec![0u8; r.output_buffer_size().expect("buf size")];
        let info = r.next_frame(&mut buf).expect("png frame");
        assert_eq!((info.width, info.height), (160, 90));
        let px = &buf[..info.buffer_size()];
        let sum: f64 = px
            .chunks_exact(3)
            .map(|c| 0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2]))
            .sum();
        sum / (160.0 * 90.0)
    };
    let l0 = mean_luma("frame-00000.png");
    let l5 = mean_luma("frame-00005.png");
    println!("take showcase mean luma: frame 0 = {l0:.2}, frame 5 = {l5:.2}");
    assert!(l0 < 220.0, "frame-00000.png blown out white: luma {l0:.2}");
    let rel = (l0 - l5).abs() / l5.max(1.0);
    assert!(
        rel <= 0.10,
        "frame-00000.png ({l0:.2}) diverges from frame-00005.png ({l5:.2}) by {:.1}% (> 10%)",
        rel * 100.0
    );

    let text = std::fs::read_to_string(dir.join("run.json")).expect("run.json");
    let v = json::parse(&text).expect("run.json parses");
    let take = v.get("take").expect("take object");
    assert_eq!(take.get("frames").and_then(Value::as_f64), Some(6.0));
    let steps: Vec<f64> = take
        .get("settle_steps")
        .and_then(Value::as_array)
        .expect("settle_steps")
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    assert_eq!(steps.len(), 6);
    assert!(
        steps.iter().all(|&s| s >= 3.0),
        "every frame settles >= IDLE_STEPS (3): {steps:?}"
    );
    let res: Vec<&str> = take
        .get("residency")
        .and_then(Value::as_array)
        .expect("residency")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(res.len(), 6);
    assert!(res.iter().all(|h| h.len() == 16));
    let _ = std::fs::remove_dir_all(&dir);
}
