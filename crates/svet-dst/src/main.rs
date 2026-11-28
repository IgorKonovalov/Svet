//! `svet-dst --seed N [--steps K] [--plant counts|locality|support]`: runs one seed's scenario,
//! prints a line per step, and exits 1 on a failed check with the seed, step, invariant and
//! detail on the last line.

use std::process::ExitCode;

use svet_dst::{Plant, run};

const USAGE: &str = "usage: svet-dst --seed N [--steps K] [--plant counts|locality|support]\n\
                     N and K decimal or 0x-prefixed hex; K defaults to 256";

fn number(s: &str) -> Result<u64, String> {
    let r = match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.map_err(|e| format!("bad number {s:?}: {e}"))
}

struct Args {
    seed: u64,
    steps: usize,
    plant: Option<Plant>,
}

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut seed, mut steps, mut plant) = (None, 256, None);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--seed" => seed = Some(number(&value()?)?),
            "--steps" => steps = usize::try_from(number(&value()?)?).map_err(|e| e.to_string())?,
            "--plant" => plant = Some(value()?.parse()?),
            "-h" | "--help" => return Err(String::new()),
            _ => return Err(format!("unknown argument {flag:?}")),
        }
    }
    let seed = seed.ok_or("--seed is required")?;
    Ok(Args { seed, steps, plant })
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
    match run(args.seed, args.steps, args.plant, &mut |l| println!("{l}")) {
        Ok(s) => {
            println!(
                "seed {:#x} ok: {} steps, {} ops, voxel hash {:#018x}",
                args.seed, s.steps, s.ops, s.voxel_hash
            );
            ExitCode::SUCCESS
        }
        Err(f) => {
            println!("{f}");
            ExitCode::FAILURE
        }
    }
}
