//! The streaming storm: two readers keep a copy of a streamed world only from its change feed
//! (ADR-0106), one paused while the focus loads and evicts past the `Gone` cap. On the gate's
//! seed both copies equal the world whenever caught up, the paused one after
//! `removals_lost`; a planted feed that skips the index move on eviction is caught, shrunk to
//! a `.dst` file, and the file fails the same way.

use std::path::Path;

use svet_dst::storm::{CAPS, Storm, format, parse, run, shrink};
use svet_world::World;

const STEPS: usize = 48;

/// The mutant's storm: half the gate's, so its shrink's trials stay short.
const MUTANT_STEPS: usize = 24;

/// The mutant: a chunk that leaves residency keeps its index entry.
fn skip_gone(w: &World) {
    w.plant_skip_gone(true);
}

#[test]
fn the_gate_seed_keeps_both_copies_equal_to_the_world() {
    let storm = Storm::generate(0, STEPS);
    let s = run(&storm, &|_| {}).unwrap_or_else(|f| panic!("{f}"));
    println!("{s:?}");
    assert_eq!(s.steps, STEPS);
    assert!(s.edits_applied > 0, "{s:?}");
    // The paused reader fell behind a trim of the `Gone` entries and checked what it held.
    // (The first falls behind too: a settle's changes outrun its 16 entries a step.)
    assert!(s.removals_lost[1] >= 1, "{s:?}");
    // Both compared with the world during the run, not only at its end.
    assert!(s.compared[0] > 1 && s.compared[1] > 1, "{s:?}");
    // The paused reader read fewer entries: the coalesced backlog, not every change.
    assert!(s.pulled[1] < s.pulled[0], "{s:?}");
    assert!(s.max_unread > CAPS.gone, "{s:?}");
}

#[test]
fn a_feed_that_skips_the_eviction_is_caught_and_shrunk_to_a_file() {
    let storm = Storm::generate(0, MUTANT_STEPS);
    // The kept entries break the unread bound, or a caught-up copy holds an evicted chunk.
    let f = run(&storm, &skip_gone).expect_err("the mutant fails the storm");
    assert!(["unread", "shadow"].contains(&f.check), "{f}");

    let s = shrink(&storm, &skip_gone, &f);
    println!(
        "{} trials, {} steps: {}",
        s.trials,
        s.minimal.steps.len(),
        s.failure
    );
    assert!(
        s.minimal.steps.len() < storm.steps.len() / 2,
        "{:?}",
        s.minimal
    );
    assert_eq!(s.failure.check, f.check);

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("storm-skip-gone");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("0x0.dst");
    std::fs::write(&path, format(&s.minimal, Some(&s.failure))).unwrap();
    let back = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back, s.minimal);
    assert_eq!(
        run(&back, &skip_gone).expect_err("the file fails"),
        s.failure
    );
    // The failure is the mutant's: the same steps on a sound feed pass.
    run(&back, &|_| {}).unwrap_or_else(|f| panic!("{f}"));
}
