//! The session over a real run under the `profiler` feature: the agent's way to take a dump
//! mid-run. CPU only; ci.yml runs it beside `tests/profiler.rs`.

use super::Session;
use crate::profiler::{Export, Session as Profiler};
use crate::test_support::{bare_run, carved_rock};

/// Plan 0118 Phase 2: `act profiler dump` over a run whose collector holds 10 frames answers
/// `ok profiler dump`, the notice names the dump's directory, and that directory holds
/// `tree.txt`.
#[test]
fn act_takes_a_dump_under_the_feature() {
    let base = std::env::temp_dir().join(format!("svet-inspect-dump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let _profiler = Profiler::start(Some(&base), Export::default());
    for _ in 0..10 {
        profiling::finish_frame!();
        profiling::scope!("frame");
        std::hint::black_box((0..1000u64).sum::<u64>());
    }
    profiling::finish_frame!();
    let mut run = bare_run(carved_rock());
    let mut s = Session::default();
    let mut out = Vec::new();
    s.handle("act\tprofiler dump", &mut run, &mut out);
    assert_eq!(out, ["ok\tprofiler dump"]);
    let notice = run
        .notice
        .as_ref()
        .map(|(l, _)| l.clone())
        .expect("a notice");
    let trace = notice
        .strip_prefix("profiler: dump written to ")
        .unwrap_or_else(|| panic!("the notice names the dump: {notice}"));
    let dir = std::path::Path::new(trace)
        .parent()
        .expect("the trace's directory");
    assert!(
        dir.starts_with(&base),
        "{} under {}",
        dir.display(),
        base.display()
    );
    assert!(dir.join("tree.txt").is_file(), "{}", dir.display());
    let _ = std::fs::remove_dir_all(&base);
}
