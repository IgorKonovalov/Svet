//! `--still` and `--mode-text`: a headless run writes its last frame as a PPM whose pixels are
//! not all one colour, and a mode text naming a flag it was given (the window rehearsal's
//! inputs, `scripts/rehearse-window.mjs`); `--still-at` writes the listed frame as a PNG.
//! Skipped where the machine has no software adapter, and failed there under
//! `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.

use flythrough::test_support as support;

use std::process::Command;

/// The closed 12 m room, lit by the headlamp (`--lamp on`; a closed room is dark without it),
/// at 64 x 36 on lavapipe for 3 frames under `--look gradient27`: the still is a
/// `P6` of 64 x 36 pixels with more than one colour in it, and the mode text holds the first
/// frame's banner and the mode rows, which name the look.
#[test]
fn a_headless_run_writes_a_still_and_a_mode_text_naming_its_flags() {
    if !support::has_software_adapter() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("flythrough-still-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (still, text) = (dir.join("run.ppm"), dir.join("run.txt"));
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--room",
            "12",
            "--lamp",
            "on",
            "--render",
            "64x36",
            "--look",
            "gradient27",
            "--frames",
            "3",
        ])
        .arg("--still")
        .arg(&still)
        .arg("--mode-text")
        .arg(&text)
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");

    let ppm = std::fs::read(&still).expect("the still is written");
    let head = b"P6\n64 36\n255\n";
    assert_eq!(&ppm[..head.len()], head, "a P6 of the output size");
    let px = &ppm[head.len()..];
    assert_eq!(px.len(), 64 * 36 * 3);
    let first = &px[..3];
    let other = px.chunks_exact(3).filter(|p| *p != first).count();
    assert!(other > 0, "the still is all one colour {first:?}");

    let text = std::fs::read_to_string(&text).expect("the mode text is written");
    assert!(text.starts_with("banner (first frame):\n"), "{text}");
    let modes = text
        .split("\nmodes:\n")
        .nth(1)
        .expect("the mode rows follow");
    assert!(modes.contains("look gradient27"), "{text}");
    println!("{other} of {} pixels differ from the first", px.len() / 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--still-at 1 --still-dir DIR` on the closed 4 m room, the headlamp on, at 320 x 180 on lavapipe for 2
/// frames: the run prints `still: DIR/room-40-00001.png 320x180 frame 1`, and the file is a PNG
/// of 320 x 180 whose pixels are not all one colour.
#[test]
fn still_at_writes_a_png_of_the_listed_frame() {
    if !support::has_software_adapter() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("flythrough-still-at-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--room",
            "4",
            "--lamp",
            "on",
            "--render",
            "320x180",
            "--frames",
            "2",
            "--still-at",
            "1",
            "--still-dir",
        ])
        .arg(&dir)
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    let file = dir.join("room-40-00001.png");
    let line = format!("still: {} 320x180 frame 1", file.display());
    assert!(
        stdout.lines().any(|l| l == line),
        "no `{line}` in:\n{stdout}"
    );
    let written: Vec<_> = std::fs::read_dir(&dir)
        .expect("the still dir is made")
        .map(|e| e.expect("an entry").file_name())
        .collect();
    assert_eq!(written, ["room-40-00001.png"], "one still, frame 1's");

    let decoder = png::Decoder::new(std::io::BufReader::new(
        std::fs::File::open(&file).expect("the still opens"),
    ));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut px = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut px).expect("its pixels decode");
    assert_eq!((info.width, info.height), (320, 180));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let px = &px[..info.buffer_size()];
    let first = &px[..3];
    let other = px.chunks_exact(3).filter(|p| *p != first).count();
    assert!(other > 0, "the still is all one colour {first:?}");
    println!("{other} of {} pixels differ from the first", 320 * 180);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--settled-start` on a small streamed outdoor world (`--residency 2,2`, 33 full chunks in
/// `d2 <= 4`) at 320 x 180 on lavapipe for 2 frames: converges in `< 15 s` without hitting the
/// 120 s pre-roll cap or 30 s settle stall, prints `settled: F full, L lod chunks, 0 jobs, 0 to
/// refine, ...` before frame 0, and `F` matches the closing `world F full + L lod chunks` row.
#[test]
#[ignore = "soak"]
fn settled_start_waits_for_full_residency_and_an_idle_queue() {
    assert_small_residency_settled_start("2,2", &[]);
}

/// Plan 0220 Phase 1: `--residency 3,4 --near 2 --settled-start` clamps the 125-chunk `(-2..=2)^3`
/// near wait to the 117-chunk `r_full = 3` sphere, bakes near-band chunks whose reach crosses
/// `r_full = 3` from resident chunks, and settles in `< 15 s` on lavapipe with `0 to refine`.
#[test]
#[ignore = "soak"]
fn settled_start_converges_at_residency_three_four() {
    assert_small_residency_settled_start("3,4", &["--near", "2"]);
}

fn assert_small_residency_settled_start(residency: &str, extra: &[&str]) {
    if !support::has_software_adapter() {
        return;
    }
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--source",
            "outdoor",
            "--residency",
            residency,
            "--render",
            "320x180",
            "--frames",
            "2",
            "--settled-start",
        ])
        .args(extra)
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(
        !stdout.contains("the pre-roll did not end in 120 s"),
        "hit 120 s pre-roll cap at --residency {residency}:\n{stdout}"
    );
    let settled = stdout
        .lines()
        .find_map(|l| l.strip_prefix("settled: "))
        .unwrap_or_else(|| panic!("no `settled:` line in:\n{stdout}"));
    let words: Vec<&str> = settled
        .split([' ', ',', ';'])
        .filter(|w| !w.is_empty())
        .collect();
    let count = |after: &str| -> u64 {
        let i = words
            .iter()
            .position(|w| *w == after)
            .unwrap_or_else(|| panic!("no `{after}` in `{settled}`"));
        words[i - 1].parse().expect("a count")
    };
    let settle_ms = count("ms");
    assert!(
        settle_ms < 15_000,
        "--residency {residency} settle took {settle_ms} ms (>= 15 000 ms): {settled}"
    );
    assert_eq!(count("jobs"), 0, "{settled}");
    assert_eq!(count("to"), 0, "chunks to refine: {settled}");
    let full = count("full");
    let closing = stdout
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("world ")?.split_once(" full + "))
        .unwrap_or_else(|| panic!("no closing `world N full` row in:\n{stdout}"))
        .0;
    assert_eq!(closing.parse::<u64>().ok(), Some(full), "{settled}");
    assert!(full > 0, "{settled}");
    println!("--residency {residency} (settle {settle_ms} ms): {settled}");
}
