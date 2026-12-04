//! Draws the fly-through's hills as a hillshade PNG, with value noise as the fly-through does or
//! with gradient noise at the same octaves (`terrain::relief`).
//!
//! `cargo run --release -p terrain --example relief -- --noise value|gradient [--seed N] [--region X,Y,W,H] [--octaves hills|canyon|canyon-rotated] [--curve FILE] [--erosion off|1|2|3] [--warp N] [--time] --out DIR`
//! `cargo run --release -p terrain --example relief -- --basin CELLS [--seed N] [--out DIR]`
//!
//! Writes `DIR/relief-<noise>.png` (`relief-gradient-e<strength>.png` when eroded; the
//! octaves' name follows the noise's unless they are the hills'). `--octaves` draws the hills'
//! octaves (the default), the ruins canyon's, or the canyon's with every octave after the
//! first rotated (`terrain::CANYON_ROTATED`).
//! `--erosion` cuts `terrain::Erosion::hills` at that strength into the gradient hills, and
//! `--warp N` moves each column by up to `N` voxels along noise of 512-voxel cells before the
//! octaves read it (gradient only). `--time` prints, instead of drawing, ns per column over the
//! region for `fbm2` at the canyon's four octaves with and without damping and `value_fbm2` at them, and for the eroded
//! hills at each strength. The seed defaults to 1 and the region to the 2048 x 2048
//! columns centred on the origin. `--curve` remaps the height through a curve file
//! (`terrain::parse_curve`'s grammar; `apps/terrain/assets/terraces.txt` is one) and also
//! writes `DIR/curve.png`, the curve plotted over its knots (three periods if it repeats).
//!
//! `--basin CELLS` builds a `terrain::Basin` of `CELLS` 2 m cells a side on the canyon's
//! rotated octaves, 1,200 voxels deep, centred on the origin, and prints its build time, its
//! bytes, its hash and its height range; with `--out`, `DIR/basin-<CELLS>-s<seed>.png` is its
//! hillshade, a pixel a cell.

use std::path::PathBuf;

use std::time::Instant;

use terrain::relief::{self, Noise, Shape};
use terrain::{CANYON, CANYON_ROTATED, Erosion, HILLS, Warp};

const USAGE: &str = "usage: relief --noise value|gradient [--seed N] [--region X,Y,W,H] [--octaves hills|canyon|canyon-rotated] [--curve FILE] [--erosion off|1|2|3] [--warp N] [--time] --out DIR | relief --basin CELLS [--seed N] [--out DIR]";

/// The `--basin` reading: the build timed, and its hillshade into `out`.
#[allow(
    clippy::disallowed_methods,
    reason = "the --basin reading is a wall-clock reading of the build"
)]
fn basin(seed: u64, cells: usize, out: Option<&PathBuf>) -> Result<(), String> {
    if cells < 16 || !cells.is_power_of_two() {
        return Err(format!("--basin takes a power of two from 16, not {cells}"));
    }
    let half = (cells as i32 - 1) * 10;
    let spec = terrain::BasinSpec {
        seed,
        cells,
        cell: 20,
        origin: [-half, -half],
        base_z: 600,
        plateau: &CANYON_ROTATED,
        plateau_seed: seed ^ 0x7E44_0000_0000_0000,
        depth: 1200,
    };
    let start = Instant::now();
    let b = terrain::Basin::build(&spec, 6);
    let ms = start.elapsed().as_secs_f64() * 1e3;
    let (lo, hi) = b.extent();
    println!(
        "relief: basin {cells}^2, seed {seed}: built in {ms:.0} ms, {} bytes, hash {:#018x}, heights {lo}..={hi}",
        b.bytes(),
        b.hash()
    );
    let Some(out) = out else { return Ok(()) };
    let n = cells;
    let at = |i: usize, j: usize| f64::from(b.height(i.min(n - 1), j.min(n - 1)));
    let mut pixels = Vec::with_capacity(n * n);
    for row in 0..n {
        let j = n - 1 - row;
        for i in 0..n {
            let g = [
                (at(i + 1, j) - at(i.saturating_sub(1), j)) / 40.0,
                (at(i, j + 1) - at(i, j.saturating_sub(1))) / 40.0,
            ];
            pixels.push(relief::shade(g));
        }
    }
    let r = relief::Relief {
        width: n as u32,
        height: n as u32,
        pixels,
    };
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(format!("basin-{cells}-s{seed}.png"));
    std::fs::write(&path, r.png()).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("relief: wrote {}", path.display());
    Ok(())
}

/// Times `f` over every column of `region`, ns per column; the heights are summed so the
/// work is kept.
#[allow(
    clippy::disallowed_methods,
    reason = "the --time reading is a wall-clock reading of the recipes per column"
)]
fn per_column(region: [i32; 4], mut f: impl FnMut([i32; 2]) -> i64) -> f64 {
    let [x0, y0, w, h] = region;
    let start = Instant::now();
    let mut sum = 0i64;
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            sum = sum.wrapping_add(f([x, y]));
        }
    }
    let ns = start.elapsed().as_nanos() as f64 / (f64::from(w) * f64::from(h));
    std::hint::black_box(sum);
    ns
}

/// The `--time` reading over `region`.
fn time(seed: u64, region: [i32; 4]) {
    for damping in [0, 1 << 16] {
        let ns = per_column(region, |p| {
            terrain::fbm2_damped(seed, &CANYON, 15, damping, p).height
        });
        println!("relief: fbm2 canyon octaves, damping {damping} (Q16): {ns:.1} ns/column");
    }
    let ns = per_column(region, |p| terrain::value_fbm2(seed, &CANYON, 15, p));
    println!("relief: value_fbm2 canyon octaves: {ns:.1} ns/column");
    let base = |p| relief::hills_height(seed, None, p);
    let ns = per_column(region, |p| base(p).height);
    println!("relief: hills, no erosion: {ns:.1} ns/column");
    for strength in 1..=3 {
        let e = Erosion::hills(terrain::hills_seed(seed), strength);
        let mut eroder = e.over(base);
        let ns = per_column(region, |p| eroder.eroded(p).height);
        println!("relief: hills, erosion {strength}: {ns:.1} ns/column");
    }
}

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
    let mut erosion = None;
    let mut warp = None;
    let mut timing = false;
    let mut cells = None;
    let mut octaves = ("hills", &HILLS[..]);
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
            "--erosion" => {
                erosion = match value()?.as_str() {
                    "off" => None,
                    v @ ("1" | "2" | "3") => Some(v.parse::<i64>().map_err(|e| e.to_string())?),
                    v => return Err(format!("--erosion takes off, 1, 2 or 3, not {v}")),
                }
            }
            "--octaves" => {
                octaves = match value()?.as_str() {
                    "hills" => ("hills", &HILLS[..]),
                    "canyon" => ("canyon", &CANYON[..]),
                    "canyon-rotated" => ("canyon-rotated", &CANYON_ROTATED[..]),
                    v => {
                        return Err(format!(
                            "--octaves takes hills, canyon or canyon-rotated, not {v}"
                        ));
                    }
                }
            }
            "--warp" => {
                let n: i32 = value()?.parse().map_err(|e| format!("--warp: {e}"))?;
                warp = (n > 0).then_some(n);
            }
            "--time" => timing = true,
            "--basin" => cells = Some(value()?.parse().map_err(|e| format!("--basin: {e}"))?),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    if let Some(cells) = cells {
        return basin(seed, cells, out.as_ref());
    }
    if timing {
        time(seed, region);
        return Ok(());
    }
    let noise = noise.ok_or("--noise value|gradient is required")?;
    let out = out.ok_or("--out DIR is required")?;
    if noise == Noise::Value && (erosion.is_some() || warp.is_some()) {
        return Err("--erosion and --warp take --noise gradient".into());
    }
    let eroded = erosion.map(|s| Erosion::hills(terrain::hills_seed(seed), s));
    let shape = Shape {
        octaves: Some(octaves.1),
        warp: warp.map(|amount| Warp {
            seed: terrain::hills_seed(seed) ^ 0x3A40,
            cell_log2: 9,
            amount,
        }),
        erosion: eroded.as_ref(),
        curve: curve.as_ref(),
    };
    let r = relief::draw_shaped(noise, seed, region, &shape);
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
    let mut suffix = erosion.map_or(String::new(), |s| format!("-e{s}"));
    if octaves.0 != "hills" {
        suffix = format!("-{}{suffix}", octaves.0);
    }
    let path = out.join(format!("relief-{}{suffix}.png", noise.name()));
    std::fs::write(&path, r.png()).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "relief: {} noise, seed {seed}, region {region:?}, wrote {}",
        noise.name(),
        path.display()
    );
    Ok(())
}
