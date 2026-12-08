//! The shadow reading, `--far-read shadow,FROM` (feature `far-read`; ADR-0079, ADR-0095): at
//! run frames FROM and the last, the key light's visibility of each world cell of [`CELL`]
//! voxels the lighting pixels hit, with the source that gave it: a near ray's mean, the baked
//! record, the column horizon or a fade between them (the key slot's tag, `pair.wgsl`'s
//! `key_slot_decode`). A far record's key is the horizon over the column tiles (Plan 0033 Phase
//! 6); sources 0 to 2, its ray's before, number the lines of the dumps taken before it. One line a cell, `far shadow FRAME X Y Z SOURCE KEY PIXELS`
//! with the cell's most common source and its mean key there: two runs' lines join by cell (two
//! poses), one run's two frames give the difference at a still camera.

use super::far_read::region;
use std::collections::BTreeMap;
use svet_app::Gpu;

/// A world cell's edge, voxels.
const CELL: f32 = 8.0;

/// The sources a lighting pixel's key came from, as the lines number them; 0 to 2 are read in
/// the dumps of the far ray, before Plan 0033 Phase 6.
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

/// The lines of drawn frame `frame` of `f`, its hit records `records` read.
pub(super) fn shadow_frame(
    f: &svet_render::Frame,
    gpu: &Gpu,
    records: &[[u16; 4]],
    frame: u32,
) {
    let (device, queue) = (&gpu.device, &gpu.queue);
    if f.sky().and_then(|s| s.key_light()).is_none() {
        println!("far read shadow frame {frame}: no key light");
        return;
    }
    let full =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(f));
    let tex = svet_render::debug::visibility_pair(f);
    let [lw, lh] = [tex.width(), tex.height()];
    let pair = svet_render::debug::read_rgba16f(device, queue, tex);
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::light_hit_positions(f));
    let [iw, ih] = f.internal_size();
    let (sx, sy) = (iw / lw, ih / lh);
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
        let Some((v, src)) = decode(pair[i][1]).filter(|_| level < 4) else {
            continue;
        };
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
