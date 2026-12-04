//! Draws the ruins world's preview: `height.png`, `slope.png` and `slice.png` of a region
//! (`ruins::preview`).
//!
//! `cargo run -p ruins --example preview -- [--seed N] [--canyon terraced|eroded|carved] [--region X,Y,W,H] [--z Z] --out DIR`
//!
//! The region defaults to the 1024 x 1024 columns centred on the first lake site, the slice's
//! `z` to that lake's level. `--canyon` picks the canyon's shape as the fly-through's does
//! (`terraced` by default; `eroded` at strength 2; `carved` at the demo's 2 km basin).

use std::path::PathBuf;

use ruins::{CanyonShape, RuinsSource, materials, preview};

const USAGE: &str = "usage: preview [--seed N] [--canyon terraced|eroded|carved] [--region X,Y,W,H] [--z Z] --out DIR (region and z default to the first lake)";

fn main() {
    if let Err(e) = run(std::env::args().skip(1).collect()) {
        eprintln!("preview: {e}\n{USAGE}");
        std::process::exit(2);
    }
}

fn run(argv: Vec<String>) -> Result<(), String> {
    let mut seed = 1u64;
    let mut region: Option<[i32; 4]> = None;
    let mut z: Option<i32> = None;
    let mut out: Option<PathBuf> = None;
    let mut shape = CanyonShape::Terraced;
    let mut it = argv.into_iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} takes a value"));
        match flag.as_str() {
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
                region = Some(r);
            }
            "--canyon" => {
                shape = match value()?.as_str() {
                    "terraced" => CanyonShape::Terraced,
                    "eroded" => CanyonShape::ERODED,
                    "carved" => CanyonShape::CARVED,
                    v => {
                        return Err(format!(
                            "--canyon takes terraced, eroded or carved, not {v}"
                        ));
                    }
                }
            }
            "--z" => z = Some(value()?.parse().map_err(|e| format!("--z: {e}"))?),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let out = out.ok_or("--out DIR is required")?;
    let mut source = RuinsSource::standalone(seed);
    source.canyon.shape = shape;
    let lake = source.canyon.first_lake();
    let region = region
        .or_else(|| lake.map(|l| [l.center[0] - 512, l.center[1] - 512, 1024, 1024]))
        .unwrap_or([0, 0, 1024, 1024]);
    let z = z.or(lake.map(|l| l.level)).unwrap_or(ruins::canyon::BASE_Z);
    let p = preview::draw(&source, &materials(), region, z);
    let written = p
        .write(&out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "preview: seed {seed}, canyon {}, region {:?}, slice z {z}, first lake {lake:?}",
        shape.name(),
        region
    );
    for w in written {
        println!("preview: wrote {}", w.display());
    }
    Ok(())
}
