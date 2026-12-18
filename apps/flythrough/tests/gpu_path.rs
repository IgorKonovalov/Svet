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
