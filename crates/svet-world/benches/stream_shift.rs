//! The streamer's one-step queue shift, its stages timed apart: a seeded plan whose queue
//! holds about 23 000 jobs (the cave's largest drained queue) stepped one chunk along +x, the
//! drain, the shells, the evaluation and the sort each timed over fresh copies. Prints each
//! stage's median and mean in microseconds and its share of the median shift. Run with
//! `cargo bench -p svet-world --bench stream_shift` under the perf lock.

use std::time::Duration;

use svet_world::ShiftBench;

mod support;
use support::timed;

/// Runs timed per stage.
const RUNS: usize = 60;

fn main() {
    let bench = ShiftBench::new(8, 18, 23_000);
    let names = ShiftBench::stages();
    let mut times: Vec<Vec<Duration>> = vec![Vec::with_capacity(RUNS); names.len()];
    let mut totals = Vec::with_capacity(RUNS);
    let mut counts = (0, 0, 0);
    for _ in 0..RUNS {
        let mut run = bench.start();
        let mut total = Duration::ZERO;
        for (k, t) in times.iter_mut().enumerate() {
            let ((), dt) = timed(|| run.stage(k));
            t.push(dt);
            total += dt;
        }
        totals.push(total);
        counts = run.finish();
    }
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    let median = |v: &mut Vec<Duration>| {
        v.sort_unstable();
        v[v.len() / 2]
    };
    let mean = |v: &[Duration]| us(v.iter().sum::<Duration>()) / v.len() as f64;
    let whole = median(&mut totals);
    println!(
        "stream_shift: queued {}, drained {}, evaluated {}, queued after {}; {RUNS} runs",
        bench.queued(),
        counts.0,
        counts.1,
        counts.2
    );
    println!(
        "  shift: median {:.0} us, mean {:.0} us",
        us(whole),
        mean(&totals)
    );
    for (name, t) in names.iter().zip(&mut times) {
        let m = median(t);
        println!(
            "  {name}: median {:.0} us, mean {:.0} us, {:.0} % of the median shift",
            us(m),
            mean(t),
            100.0 * us(m) / us(whole)
        );
    }
}
