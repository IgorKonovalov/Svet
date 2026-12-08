//! The mirror oracle's comparison (ADR-0073): a mirror synced over time against a fresh one
//! after one unbudgeted sync, per chunk of the window: the table entry's presence, `LOD_BIT`
//! and `EMPTY_BIT`, and per brick its record bit, its entry and its slot's words, not the
//! record index or slot addresses, which differ by allocation history; then the column map's
//! tiles.

use super::{LogicalChunk, Readback};
use svet_render::{GpuWorld, internals::COLUMN_CELLS, wgpu};
use svet_world::ChunkCoord;

/// What a comparison covered: the window's chunks mirrored full and LOD-only, and the column
/// map's tiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Compared {
    pub full: u64,
    pub lod: u64,
    pub tiles: u64,
}

/// The first difference between a mirror `a` synced over time and the fresh one `b`, chunk by
/// chunk of the window in coordinate order, then the column map's tiles; else the chunks
/// compared, full and LOD-only, and the tiles.
pub fn compare_mirrors(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    a: &GpuWorld,
    b: &GpuWorld,
) -> Result<Compared, String> {
    let mut r = Compared::default();
    let w = a.window();
    if w != b.window() {
        return Err(format!("windows {w:?} and {:?}", b.window()));
    }
    let (ra, rb) = (
        Readback::new(device, queue, a),
        Readback::new(device, queue, b),
    );
    for z in w.min.0[2]..w.max.0[2] {
        for y in w.min.0[1]..w.max.0[1] {
            for x in w.min.0[0]..w.max.0[0] {
                let c = ChunkCoord([x, y, z]);
                compare_chunk(c, ra.logical(a, c), rb.logical(b, c), &mut r)?;
            }
        }
    }
    let (ta, tb) = (
        svet_render::debug::read_r32i(device, queue, a.column_map()),
        svet_render::debug::read_r32i(device, queue, b.column_map()),
    );
    let tiles = svet_render::debug::column_tiles(a);
    let width = (tiles[0] * COLUMN_CELLS) as usize;
    if let Some(i) = (0..ta.len().max(tb.len())).find(|&i| ta.get(i) != tb.get(i)) {
        let (tx, ty) = ((i % width) as i32, (i / width) as i32);
        let slot = [tx / COLUMN_CELLS, ty / COLUMN_CELLS];
        let column = [0, 1].map(|k| {
            (w.min.0[k]..w.max.0[k])
                .find(|c| c.rem_euclid(tiles[k]) == slot[k])
                .expect("every tile slot names a window column")
        });
        return Err(format!(
            "column ({}, {}) cell ({}, {}): the column map holds {:?}, a fresh upload {:?}",
            column[0],
            column[1],
            tx % COLUMN_CELLS,
            ty % COLUMN_CELLS,
            ta.get(i),
            tb.get(i)
        ));
    }
    r.tiles = (tiles[0] * tiles[1]) as u64;
    Ok(r)
}

fn compare_chunk(
    c: ChunkCoord,
    a: Option<LogicalChunk>,
    b: Option<LogicalChunk>,
    r: &mut Compared,
) -> Result<(), String> {
    let (a, b) = match (a, b) {
        (None, None) => return Ok(()),
        (Some(a), Some(b)) => (a, b),
        (a, b) => {
            return Err(format!(
                "chunk {c:?}: mirrored {} in the synced mirror, {} in a fresh upload",
                a.is_some(),
                b.is_some()
            ));
        }
    };
    if a.lod != b.lod {
        return Err(format!(
            "chunk {c:?}: LOD {} in the synced mirror, {} in a fresh upload",
            a.lod, b.lod
        ));
    }
    for (i, (x, y)) in a.bricks.iter().zip(&b.bricks).enumerate() {
        if x == y {
            continue;
        }
        let word = (0..x.words.len().max(y.words.len()))
            .find(|&k| x.words.get(k) != y.words.get(k))
            .unwrap_or(0);
        return Err(format!(
            "chunk {c:?} brick {i}: bit {} / {}, word {word} {:#x?} / {:#x?} \
             (the synced mirror / a fresh upload)",
            x.bit,
            y.bit,
            x.words.get(word),
            y.words.get(word)
        ));
    }
    if a.empty != b.empty {
        return Err(format!(
            "chunk {c:?}: EMPTY_BIT {} in the synced mirror, {} in a fresh upload",
            a.empty, b.empty
        ));
    }
    if a.lod {
        r.lod += 1;
    } else {
        r.full += 1;
    }
    Ok(())
}
