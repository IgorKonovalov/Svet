//! Draws the fly-through's hills as a hillshade PNG, with value noise as the fly-through does or
//! with gradient noise at the same octaves (`terrain::relief`).
//!
//! `cargo run --release -p terrain --example relief -- --noise value|gradient [--seed N] [--region X,Y,W,H] --out DIR`
//!
//! Writes `DIR/relief-<noise>.png`. The seed defaults to 1 and the region to the 2048 x 2048
//! columns centred on the origin.

use std::path::PathBuf;

use terrain::relief::{self, Noise};

const USAGE: &str = "usage: relief --noise value|gradient [--seed N] [--region X,Y,W,H] --out DIR";

fn main() {
    if let Err(e) = run(std::env::args().skip(1).collect()) {
        eprintln!("relief: {e}\n{USAGE}");
        std::process::exit(2);
    }
}

fn run(argv: Vec<String>) -> Result<(), String> {
    let mut noise: Option<Noise> = None;
    let mut seed = 1u64;
    let mut region = [-1024, -1024, 2048, 2048];
    let mut out: Option<PathBuf> = None;
    let mut it = argv.into_iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} takes a value"));
        match flag.as_str() {
            "--noise" => noise = Some(value()?.parse()?),
            "--seed" => seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--region" => {
                let v = value()?;
                let parts: Vec<i32> = v
                    .split(',')
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("--region {v}: {e}"))?;
                let r: [i32; 4] = parts
                    .try_into()
                    .map_err(|_| format!("--region takes X,Y,W,H, not {v}"))?;
                if r[2] <= 0 || r[3] <= 0 {
                    return Err(format!(
                        "--region {v}: the width and height must be positive"
                    ));
                }
                region = r;
            }
            "--out" => out = Some(PathBuf::from(value()?)),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let noise = noise.ok_or("--noise value|gradient is required")?;
    let out = out.ok_or("--out DIR is required")?;
    let r = relief::draw(noise, seed, region);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(format!("relief-{}.png", noise.name()));
    std::fs::write(&path, r.png()).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "relief: {} noise, seed {seed}, region {region:?}, wrote {}",
        noise.name(),
        path.display()
    );
    Ok(())
}
