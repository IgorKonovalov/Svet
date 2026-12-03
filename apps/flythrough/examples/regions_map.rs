//! The seed's region map under `--woods biomes` as a PNG: each pixel the kind of its column
//! (`flythrough::trees::biomes::kind_at`, the border dithered as the planting reads it),
//! centred on the forest spawn, with the forest spawn (white), the `grove` spawn (red), the
//! `edge` spawn (yellow) and each site (black) marked.
//!
//! `cargo run -p flythrough --example regions_map -- [--seed N] [--span VOXELS] [--px VOXELS]
//! [--out PATH]`: seed 1, a 40 000-voxel (4 km) square, 100 voxels (10 m) a pixel, written to
//! `live/regions_map.png` [defaults].

use flythrough::outdoor::{FOREST, OutdoorSource, Spawn};
use flythrough::trees::biomes::{KINDS, Kind, kind_at, regions};

/// A kind's colour: mixed wood mid green, conifer stand dark blue-green, giant grove deep
/// green, glade pale green, scrub tan.
fn colour(k: Kind) -> [u8; 3] {
    match k {
        Kind::MixedWood => [70, 130, 60],
        Kind::ConiferStand => [30, 80, 70],
        Kind::GiantGrove => [20, 70, 20],
        Kind::Glade => [170, 210, 120],
        Kind::Scrub => [190, 170, 110],
    }
}

fn main() -> Result<(), String> {
    let mut seed = 1u64;
    let mut span = 40_000i32;
    let mut px = 100i32;
    let mut out = String::from("live/regions_map.png");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut v = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--seed" => seed = v()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--span" => span = v()?.parse().map_err(|e| format!("--span: {e}"))?,
            "--px" => px = v()?.parse().map_err(|e| format!("--px: {e}"))?,
            "--out" => out = v()?,
            _ => return Err(format!("unknown argument {a}")),
        }
    }
    let map = regions(seed);
    let n = (span / px.max(1)).max(1);
    let lo = [FOREST[0] - span / 2, FOREST[1] - span / 2];
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    let mut counts = [0u64; 5];
    let put = |rgba: &mut Vec<u8>, xy: [i32; 2], c: [u8; 3], r: i32| {
        let p = [(xy[0] - lo[0]) / px, (xy[1] - lo[1]) / px];
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = (p[0] + dx, p[1] + dy);
                if (0..n).contains(&x) && (0..n).contains(&y) {
                    // North up: row 0 is the largest y.
                    let i = ((x + n * (n - 1 - y)) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
    };
    for y in 0..n {
        for x in 0..n {
            let xy = [lo[0] + x * px + px / 2, lo[1] + y * px + px / 2];
            let k = kind_at(&map, xy);
            counts[k as usize] += 1;
            put(&mut rgba, xy, colour(k), 0);
        }
    }
    let c0 = map.cell_of(lo);
    let c1 = map.cell_of([lo[0] + span, lo[1] + span]);
    let mut sites = 0;
    for cy in c0[1] - 1..=c1[1] + 1 {
        for cx in c0[0] - 1..=c1[0] + 1 {
            let s = map.site([cx, cy]);
            put(&mut rgba, s.at, [0, 0, 0], 1);
            sites += 1;
        }
    }
    let hills = OutdoorSource::new(seed);
    put(&mut rgba, FOREST, [255, 255, 255], 2);
    for (s, c) in [(Spawn::Grove, [230, 30, 30]), (Spawn::Edge, [250, 220, 30])] {
        match hills.region_spawn(s) {
            Some(xy) => {
                put(&mut rgba, xy, c, 2);
                println!("{} spawn at {xy:?}", s.name());
            }
            None => println!("{}: none found", s.name()),
        }
    }
    let path = std::path::Path::new(&out);
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{out}: {e}"))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), n as u32, n as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgba))
        .map_err(|e| format!("png: {e}"))?;
    let total: u64 = counts.iter().sum();
    let shares: Vec<String> = KINDS
        .iter()
        .zip(counts)
        .map(|(k, c)| format!("{} {:.1} %", k.name, 100.0 * c as f64 / total as f64))
        .collect();
    println!(
        "seed {seed}: {n} x {n} px of {px} voxels over {span} voxels about the forest spawn, {sites} sites; {}; written to {out}",
        shares.join(", ")
    );
    Ok(())
}
