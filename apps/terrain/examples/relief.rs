//! Draws the fly-through's hills as a hillshade PNG, with value noise as the fly-through does or
//! with gradient noise at the same octaves (`terrain::relief`).
//!
//! `cargo run --release -p terrain --example relief -- --noise value|gradient [--seed N] [--region X,Y,W,H] [--curve FILE] --out DIR`
//!
//! Writes `DIR/relief-<noise>.png`. The seed defaults to 1 and the region to the 2048 x 2048
//! columns centred on the origin. `--curve` remaps the height through a curve file
//! (`terrain::parse_curve`'s grammar; `apps/terrain/assets/terraces.txt` is one) and also
//! writes `DIR/curve.png`, the curve plotted over its knots (three periods if it repeats).

use std::path::PathBuf;

use terrain::relief::{self, Noise};

const USAGE: &str =
    "usage: relief --noise value|gradient [--seed N] [--region X,Y,W,H] [--curve FILE] --out DIR";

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
    let mut curve = None;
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
            "--curve" => {
                let path = value()?;
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
                curve = Some(relief::parse_curve(&text).map_err(|e| format!("{path}: {e}"))?);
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
    let r = relief::draw(noise, seed, region, curve.as_ref());
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    if let Some(c) = &curve {
        let (first, last) = (c.knots()[0].0, c.knots()[c.knots().len() - 1].0);
        let (lo, hi) = match c.repeat() {
            Some((p, _)) => (first, first.saturating_add(p.saturating_mul(3))),
            None => {
                let pad = ((last - first) / 8).max(1);
                (first.saturating_sub(pad), last.saturating_add(pad))
            }
        };
        let path = out.join("curve.png");
        std::fs::write(&path, relief::plot(c, lo, hi, 512, 256).png())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        println!("relief: curve over {lo}..={hi}, wrote {}", path.display());
    }
    let path = out.join(format!("relief-{}.png", noise.name()));
    std::fs::write(&path, r.png()).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "relief: {} noise, seed {seed}, region {region:?}, wrote {}",
        noise.name(),
        path.display()
    );
    Ok(())
}
