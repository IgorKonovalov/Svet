//! The streaming radius rule on lavapipe (ADR-0107): the headless outdoor at the default
//! residency, whose record term sits near 0.909 once resident (the LOD ball's records against
//! the adapter's reservation), keeps its full radius. The CPU twin, which the gate tiers run, is
//! `svet-runtime`'s `a_record_term_a_smaller_radius_cannot_lower_keeps_the_radius`.

mod support;

use std::process::Command;

/// The streamed outdoor at the default residency (16, 24) and 320 x 180 on lavapipe for 2400
/// frames: it reaches full residency with `r_full 16` and at least 300 frames still to run (the
/// first `sync:` line after it names a frame at most 2100), and prints no `radius:` line (the
/// rule changed nothing). Soak: the frame full residency lands on follows the machine's load
/// (near 590 at a load of 12, near 1080 at 30; Plan 0129's readings log).
#[test]
#[ignore = "soak"]
fn the_outdoor_keeps_its_full_radius_after_full_residency() {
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
            "--render",
            "320x180",
            "--frames",
            "2400",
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
    let frame: u32 = lines[at..]
        .iter()
        .find_map(|l| {
            l.strip_prefix("sync: at ")?
                .split_once(", frame ")?
                .1
                .split(',')
                .next()
        })
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no `sync:` line after full residency in:\n{stdout}"));
    assert!(
        frame <= 2100,
        "full residency by frame {frame}: under 300 frames after it"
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
