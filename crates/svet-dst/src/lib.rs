//! Deterministic simulation testing (ADR-0073): a scenario drawn from one seed runs over the
//! engine's public APIs and invariants are checked after every step. A failure names its seed,
//! its step, the invariant and what differed, so `svet-dst --seed N` reproduces it.
//!
//! The only randomness is the engine's `SplitMix64`, seeded by the scenario; the world, the
//! steps and every pick a step makes follow from the seed alone.
//!
//! A world scenario ([`run`]) applies edits, stamps and collapses to one world; a net scenario
//! ([`run_net`]) drives a server, two owned clients, a shared one and a walker over the same
//! kind of world; [`run_faults`] the same over a simulated network with channel faults.
//!
//! ```
//! let summary = svet_dst::run(3, 8, None, &mut |_| {}).unwrap();
//! assert_eq!(summary.steps, 8);
//! let net = svet_dst::run_net(3, 4, None, &mut |_| {}).unwrap();
//! assert!(net.steps >= 2 + 4 * 2);
//! ```

pub mod corrupt;
pub mod disk;
pub mod fault_steps;
pub mod invariants;
pub mod net_steps;
pub mod report;
pub mod scenario;
pub mod scenario_text;
pub mod shrink;
pub mod sim_steps;
pub mod storm;
pub mod stream_steps;
pub mod world_steps;

pub use fault_steps::Mode;
pub use report::{Failure, Invariant, NetReading, Plant, Summary};
pub use scenario::{Act, Scenario, ShapeSpec, Step, WorldSpec};
pub use shrink::{Shrunk, shrink};
pub use world_steps::Start;

use svet_world::hash::Fnv1a;
use svet_world::hash::SplitMix64;

use world_steps::Arm;

/// Keeps the planted step's stream apart from the scenario's.
const PLANT_SALT: u64 = 0x0050_4c41_4e54;

/// The step from which a seed's plant is armed: seeded, in the first quarter of the run.
pub fn plant_step(seed: u64, steps: usize) -> usize {
    SplitMix64(seed ^ PLANT_SALT).range(0, (steps / 4) as i64) as usize
}

/// Runs the `steps` steps of seed `seed`'s scenario, with `plant` armed from
/// [`plant_step`] (it fires at the first step from there on where its check has input),
/// passing one line per step to `line`, then the replay check.
pub fn run(
    seed: u64,
    steps: usize,
    plant: Option<Plant>,
    line: &mut dyn FnMut(String),
) -> Result<Summary, Failure> {
    let scenario = Scenario::generate(seed, steps);
    run_traced(&Start::new(scenario.world), &scenario, plant, line).0
}

/// Runs seed `seed`'s net scenario of `ticks` ticks ([`Scenario::generate_net`]), as [`run`].
pub fn run_net(
    seed: u64,
    ticks: usize,
    plant: Option<Plant>,
    line: &mut dyn FnMut(String),
) -> Result<Summary, Failure> {
    let scenario = Scenario::generate_net(seed, ticks);
    run_traced(&Start::new(scenario.world), &scenario, plant, line).0
}

/// Runs seed `seed`'s net scenario of `ticks` ticks under mode `mode`'s channel faults
/// ([`fault_steps::generate`]), as [`run`].
pub fn run_faults(
    seed: u64,
    ticks: usize,
    mode: Mode,
    line: &mut dyn FnMut(String),
) -> Result<Summary, Failure> {
    let scenario = fault_steps::generate(seed, ticks, mode);
    run_traced(&Start::new(scenario.world), &scenario, None, line).0
}

/// [`run`] over a generated scenario from its generated world (`start`), also returning the
/// step the plant fired at, so the plant can be attached to that step ([`Scenario::plant`]).
pub fn run_traced(
    start: &Start,
    scenario: &Scenario,
    plant: Option<Plant>,
    line: &mut dyn FnMut(String),
) -> (Result<Summary, Failure>, Option<usize>) {
    let arm = plant.map(|p| Arm::From(p, plant_step(scenario.seed, scenario.steps.len())));
    execute(start, scenario, arm, line)
}

/// Runs a scenario with its own plant, if it carries one, firing only at its step.
pub fn run_scenario(scenario: &Scenario, line: &mut dyn FnMut(String)) -> Result<Summary, Failure> {
    run_from(&Start::new(scenario.world), scenario, line)
}

/// [`run_scenario`] from an already generated world (`start` must be `scenario.world`'s).
pub fn run_from(
    start: &Start,
    scenario: &Scenario,
    line: &mut dyn FnMut(String),
) -> Result<Summary, Failure> {
    let arm = scenario.plant.map(|(p, i)| Arm::At(p, i + 1));
    execute(start, scenario, arm, line).0
}

fn execute(
    start: &Start,
    scenario: &Scenario,
    arm: Option<Arm>,
    line: &mut dyn FnMut(String),
) -> (Result<Summary, Failure>, Option<usize>) {
    debug_assert_eq!(start.spec, scenario.world);
    let n = scenario.steps.len();
    let seed = scenario.seed;
    let fail = |step: usize, (invariant, detail): (Invariant, String)| Failure {
        seed,
        step,
        invariant,
        detail,
    };
    if scenario.net {
        // The logic's seed is the scenario's.
        let mut runner = net_steps::NetRunner::new(start, seed, arm);
        let mut go = || {
            start.check().map_err(|e| fail(0, e))?;
            for (i, step) in scenario.steps.iter().enumerate() {
                runner.step = i + 1;
                let out = runner.run(step).map_err(|e| fail(i + 1, e))?;
                line(format!("step {} {step} -> {out}", i + 1));
            }
            runner.finish(start, n).map_err(|(s, e)| fail(s, e))?;
            Ok(runner.summary(n))
        };
        let r = go();
        return (r, runner.fired);
    }
    let mut runner = world_steps::Runner::new(start, arm);
    let mut go = || {
        start.check().map_err(|e| fail(0, e))?;
        for (i, step) in scenario.steps.iter().enumerate() {
            runner.step = i + 1;
            let out = runner.run(step).map_err(|e| fail(i + 1, e))?;
            line(format!("step {} {step} -> {out}", i + 1));
        }
        runner.check_replay(start).map_err(|e| fail(n, e))?;
        Ok(Summary {
            steps: n,
            ops: runner.log.len(),
            voxel_hash: runner.world().voxel_hash(),
            log_bytes: runner.log.encode(),
            net: NetReading::default(),
        })
    };
    let r = go();
    (r, runner.fired)
}

/// FNV-1a over each summary's final voxel hash (little-endian) and op log bytes, in order:
/// the batch's cross-platform vector.
pub fn combined_hash<'a>(summaries: impl IntoIterator<Item = &'a Summary>) -> u64 {
    let mut h = Fnv1a::default();
    for s in summaries {
        h.write(&s.voxel_hash.to_le_bytes());
        h.write(&s.log_bytes);
    }
    h.finish()
}
