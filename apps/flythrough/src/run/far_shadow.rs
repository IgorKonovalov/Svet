//! The shadow reading, `--far-read shadow,FROM` (feature `far-read`; ADR-0079, ADR-0095): at
//! run frames FROM and the last, the key light's visibility of each world cell of [`CELL`]
//! voxels the lighting pixels hit, with the source that gave it. A far record's key is its ray
//! over the mirror window: shadowed, it ended in the window; lit, it left the window by its top
//! or by a side, where no occluder past the window is seen. A store pixel's is a near ray's mean,
//! the baked record, the column horizon or a fade between them (the key slot's tag,
//! `pair.wgsl`'s `key_slot_decode`). One line a cell, `far shadow FRAME X Y Z SOURCE KEY PIXELS`
//! with the cell's most common source and its mean key there: two runs' lines join by cell (two
//! poses), one run's two frames give the difference at a still camera.

use super::far_read::region;
use std::collections::BTreeMap;
use svet_app::Gpu;

/// A world cell's edge, voxels.
const CELL: f32 = 8.0;

/// The sources a lighting pixel's key came from, as the lines number them.
pub(super) const SOURCES: [&str; 7] = [
    "far ray, shadowed (ended in the window)",
    "far ray, lit (left by the window's top)",
    "far ray, lit (left by a side)",
    "near ray",
    "record",
    "horizon",
    "fade",
];

/// Key slot `y`'s value and its source among [`SOURCES`] 3 to 6 (`key_slot_decode`'s ranges:
/// a mean in 0..1, a record as `-1 - v`, the horizon as `2 + v`, a fade as `4 + v`); `None`
/// between them.
fn decode(y: f32) -> Option<(f32, usize)> {
    let e = 1.0 / 512.0;
    [(0.0, 3), (-2.0, 4), (2.0, 5), (4.0, 6)]
        .into_iter()
        .find(|&(lo, _)| y >= lo - e && y <= lo + 1.0 + e)
        .map(|(lo, s)| {
            let v = if s == 4 { -1.0 - y } else { y - lo };
            (v.clamp(0.0, 1.0), s)
        })
}

/// Whether a ray from `p` along `d` leaves the box `[lo, hi)` by its top face.
fn leaves_by_top(p: [f32; 3], d: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> bool {
    let exit = |k: usize| match d[k] {
        v if v > 0.0 => (hi[k] - p[k]) / v,
        v if v < 0.0 => (lo[k] - p[k]) / v,
        _ => f32::INFINITY,
    };
    exit(2) <= exit(0).min(exit(1)) && d[2] > 0.0
}

/// The lines of drawn frame `frame` of `f` over `mirror`, its hit records `records` read.
pub(super) fn shadow_frame(
    f: &svet_render::Frame,
    mirror: &svet_render::GpuWorld,
    gpu: &Gpu,
    records: &[[u16; 4]],
    frame: u32,
) {
    let (device, queue) = (&gpu.device, &gpu.queue);
    let Some((_, key)) = f.sky().and_then(|s| s.key_light()) else {
        println!("far read shadow frame {frame}: no key light");
        return;
    };
    let full =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
    let tex = svet_render::debug::visibility_pair(f);
    let [lw, lh] = [tex.width(), tex.height()];
    let pair = svet_render::debug::read_rgba16f(device, queue, tex);
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::light_hit_positions(f));
    let [iw, ih] = f.internal_size();
    let (sx, sy) = (iw / lw, ih / lh);
    let w = mirror.window();
    let lo = w.min.min_voxel().0.map(|v| v as f32);
    let hi = w.max.min_voxel().0.map(|v| v as f32);
    // Per cell, per source: pixels and their summed key.
    let mut cells: BTreeMap<[i32; 3], [(u32, f32); 7]> = BTreeMap::new();
    for i in 0..(lw * lh) as usize {
        let p = pos[i];
        let (lx, ly) = (i as u32 % lw, i as u32 / lw);
        let hit = (0..sx * sy)
            .map(|k| ((ly * sy + k / sx) * iw + lx * sx + k % sx) as usize)
            .find(|&j| full[j] == p);
        let Some(j) = hit else {
            continue;
        };
        let level = region(records[j]);
        let Some((v, mut src)) = decode(pair[i][1]).filter(|_| level < 4) else {
            continue;
        };
        if level > 0 && src == 3 {
            let q = [p[0], p[1], p[2]];
            src = if v < 0.5 {
                0
            } else if leaves_by_top(q, key.direction, lo, hi) {
                1
            } else {
                2
            };
        }
        let c = [p[0], p[1], p[2]].map(|x| (x / CELL).floor() as i32);
        let e = &mut cells.entry(c).or_default()[src];
        e.0 += 1;
        e.1 += v;
    }
    let mut lines = String::new();
    for (c, s) in &cells {
        let (src, (n, sum)) = s
            .iter()
            .enumerate()
            .max_by_key(|(_, e)| e.0)
            .expect("seven sources");
        let mean = sum / *n as f32;
        lines += &format!(
            "far shadow {frame} {} {} {} {src} {mean:.3} {n}\n",
            c[0], c[1], c[2]
        );
    }
    print!("{lines}");
    println!(
        "far read shadow frame {frame}: {} cells; sources {}",
        cells.len(),
        SOURCES
            .iter()
            .enumerate()
            .map(|(k, s)| format!("{k} {s}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}
