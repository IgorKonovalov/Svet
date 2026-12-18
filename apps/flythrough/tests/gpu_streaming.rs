//! The streaming radius rule on lavapipe (ADR-0107): the headless outdoor at the default
//! residency, whose record term sits near 0.909 once resident (the LOD ball's records against
//! the adapter's reservation), keeps its full radius. The CPU twin, which the gate tiers run, is
//! `svet-runtime`'s `a_record_term_a_smaller_radius_cannot_lower_keeps_the_radius`.

use flythrough::test_support as support;

use std::process::Command;

/// The run's frames.
const FRAMES: u32 = 400;

/// The streamed outdoor at the default residency (16, 24) and 320 x 180 on lavapipe for 400
/// frames: it reaches full residency with `r_full 16` and at least 300 frames run after it,
/// and it prints no `radius:` line (the rule changed nothing). The frame full residency lands
/// on is 0 when its line comes before `first frame after` (the load's stages hold the first
/// frame until the near and far ground are resident), else at most the frame the first
/// `sync:` line after it names; the frames after it are counted from that bound. 400 frames
/// and not more: lavapipe draws the far field, on screen from the load, at about 1.5 s a frame,
/// and full residency lands in the load (83.8 s, chore-soak-triage's reading of 2026-12-16).
#[test]
#[ignore = "soak"]
fn the_outdoor_keeps_its_full_radius_after_full_residency() {
    if !support::has_software_adapter() {
        return;
    }
    let frames = FRAMES.to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_flythrough"))
        .args([
            "--headless",
            "--adapter",
            "llvmpipe",
            "--source",
            "outdoor",
            "--render",
            "320x180",
            "--frames",
            &frames,
        ])
        .output()
        .expect("the fly-through runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with("full residency after "))
        .unwrap_or_else(|| panic!("no `full residency` line in:\n{stdout}"));
    println!("{}", lines[at]);
    assert!(lines[at].ends_with(", r_full 16"), "{}", lines[at]);
    let landed = if lines[..at]
        .iter()
        .any(|l| l.starts_with("first frame after "))
    {
        lines[at..]
            .iter()
            .find_map(|l| {
                l.strip_prefix("sync: at ")?
                    .split_once(", frame ")?
                    .1
                    .split(',')
                    .next()
            })
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or_else(|| panic!("no `sync:` line after full residency in:\n{stdout}"))
    } else {
        0
    };
    let after = FRAMES.saturating_sub(landed);
    println!("full residency by frame {landed}, {after} frames after it");
    assert!(
        after >= 300,
        "full residency by frame {landed}: {after} frames after it, under 300"
    );
    let changes: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| l.starts_with("radius: "))
        .collect();
    assert!(
        changes.is_empty(),
        "the full radius changed:\n{}",
        changes.join("\n")
    );
}
