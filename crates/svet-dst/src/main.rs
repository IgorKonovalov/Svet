//! `svet-dst (--seed N [--net] [--faults r|l] [--steps K]
//! [--plant counts|locality|support|desync] | --scenario FILE) [--out DIR]`: runs one seed's
//! scenario (with `--net`, its net scenario of `K` ticks; with `--faults`, that over a
//! simulated channel in mode R or L) or a scenario file, printing a line per step. On a
//! failed check it prints the seed, step, invariant and detail, shrinks the scenario to a
//! minimal one, writes it to `DIR/<seed>.dst` (a file run: `DIR/<file stem>.min.dst`), prints
//! one JSON line naming it, and exits 1.

use std::path::PathBuf;
use std::process::ExitCode;

use svet_dst::report::{json_line, write_scenario};
use svet_dst::{
    Mode, Plant, Scenario, Start, fault_steps, run_from, run_traced, scenario_text, shrink,
};

const USAGE: &str = "usage: svet-dst (--seed N [--net] [--faults r|l] [--steps K] \
                     [--plant counts|locality|support|desync] | --scenario FILE) [--out DIR]\n\
                     N and K decimal or 0x-prefixed hex; K is steps (default 256), with --net \
                     ticks (default 64); --faults implies --net; DIR defaults to target/dst";

fn number(s: &str) -> Result<u64, String> {
    let r = match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.map_err(|e| format!("bad number {s:?}: {e}"))
}

enum Source {
    Seed {
        seed: u64,
        net: bool,
        faults: Option<Mode>,
        steps: usize,
        plant: Option<Plant>,
    },
    File(PathBuf),
}

struct Args {
    source: Source,
    out: PathBuf,
}

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut seed, mut steps, mut plant, mut file) = (None, None, None, None);
    let mut net = false;
    let mut faults = None;
    let mut out = PathBuf::from("target/dst");
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--seed" => seed = Some(number(&value()?)?),
            "--steps" => {
                steps = Some(usize::try_from(number(&value()?)?).map_err(|e| e.to_string())?);
            }
            "--plant" => plant = Some(value()?.parse()?),
            "--net" => net = true,
            "--faults" => {
                net = true;
                faults = Some(match value()?.as_str() {
                    "r" => Mode::Reliable,
                    "l" => Mode::Lossy,
                    m => return Err(format!("--faults {m:?}: r or l")),
                });
            }
            "--scenario" => file = Some(PathBuf::from(value()?)),
            "--out" => out = PathBuf::from(value()?),
            "-h" | "--help" => return Err(String::new()),
            _ => return Err(format!("unknown argument {flag:?}")),
        }
    }
    if plant.is_some_and(|p| (p == Plant::Desync) != net) {
        return Err("the desync plant is a net scenario's, the others a world scenario's".into());
    }
    let source = match (seed, file) {
        (Some(seed), None) => Source::Seed {
            seed,
            net,
            faults,
            steps: steps.unwrap_or(if net { 64 } else { 256 }),
            plant,
        },
        (None, Some(f)) if steps.is_none() && plant.is_none() && !net => Source::File(f),
        (None, Some(_)) => return Err("a scenario file carries its own steps and plant".into()),
        _ => return Err("give one of --seed and --scenario".into()),
    };
    Ok(Args { source, out })
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let print = &mut |l: String| println!("{l}");
    let (mut scenario, name) = match &args.source {
        Source::Seed {
            seed,
            net,
            faults,
            steps,
            ..
        } => {
            let s = match (*net, *faults) {
                (_, Some(m)) => fault_steps::generate(*seed, *steps, m),
                (true, None) => Scenario::generate_net(*seed, *steps),
                (false, None) => Scenario::generate(*seed, *steps),
            };
            let kind = match faults {
                Some(Mode::Reliable) => ".r",
                Some(Mode::Lossy) => ".l",
                None if *net => ".net",
                None => "",
            };
            (s, format!("{seed:#x}{kind}.dst"))
        }
        Source::File(path) => {
            let text = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("{}: {e}", path.display());
                    return ExitCode::from(2);
                }
            };
            match scenario_text::parse(&text) {
                Ok(s) => {
                    let stem = path
                        .file_stem()
                        .map_or("scenario".into(), |s| s.to_string_lossy());
                    (s, format!("{stem}.min.dst"))
                }
                Err(e) => {
                    eprintln!("{}: {e}", path.display());
                    return ExitCode::from(2);
                }
            }
        }
    };
    let start = Start::new(scenario.world);
    let result = match args.source {
        Source::Seed { plant, .. } => {
            let (r, fired) = run_traced(&start, &scenario, plant, print);
            // The plant rides on the step it fired at, so the shrink keeps it with that step.
            scenario.plant = plant.zip(fired.map(|s| s - 1));
            r
        }
        Source::File(_) => run_from(&start, &scenario, print),
    };
    let failure = match result {
        Ok(s) => {
            println!(
                "seed {:#x} ok: {} steps, {} ops, voxel hash {:#018x}",
                scenario.seed, s.steps, s.ops, s.voxel_hash
            );
            return ExitCode::SUCCESS;
        }
        Err(f) => f,
    };
    println!("{failure}");
    let shrunk = shrink(&start, &scenario, &failure);
    match write_scenario(&args.out, &name, &shrunk) {
        Ok(path) => println!("{}", json_line(&shrunk, &path)),
        Err(e) => eprintln!("{}: {e}", args.out.join(&name).display()),
    }
    ExitCode::FAILURE
}
