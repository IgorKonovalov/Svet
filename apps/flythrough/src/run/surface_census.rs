//! The surface census, `--far-read census,FROM` (feature `far-read`; Plan 0137 Phase 1 item
//! 7a): at the first frame from FROM on with the streamer's near jobs done and the mirror
//! holding nothing to upload, the resident full chunks' bricks that hold a surface voxel (a
//! non-air voxel with an air face neighbour, the neighbours read across brick and chunk faces;
//! a neighbour chunk not resident counts as solid), and their 2 x 2 x 2 cells that do, by the
//! brick centre's distance from the eye against level 1's switch `s`: before `s - 64`, within
//! 64 of it, past `s + 64` (the reference's near, band and far). `Full` bricks take a mirror
//! slot; uniform solid bricks take none and are counted apart. The LOD-only ring's `Full` mip
//! bricks follow. The reading ends the run.

use svet_world::layout::CHUNK_EDGE_BRICKS;
use svet_world::layout::{
    Brick, CHUNK_BRICKS, Chunk, brick_of_slot, brick_slot, solid_mask, surface_mask,
};
use svet_world::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, World};

/// Half the band about level 1's switch, voxels (the reference's).
const BAND: f32 = 64.0;

/// Bytes a brick's cells take (64 cells of a `u32`).
const CELL_BYTES: u64 = 256;

/// Tiles the census run's surface store reserves: six layers, 192 MiB (the cave's census reads
/// 1.44 M surface bricks).
pub(super) const STORE_TILES: u32 = 6 * svet_render::debug::LAYER_TILES;

/// The store's line beside the census: what the mirror's CPU rule allotted and what it
/// holds, with `slots` the mirror's live brick slots.
pub(super) fn store_line(st: &svet_render::debug::SurfaceStats, slots: u32) -> String {
    let tile = svet_render::debug::TILE_BYTES;
    format!(
        "far read census store: tiles live {} ({} MB at {tile} B), high water {} of {} ({} MB reserved), bricks left without a tile {}, baked {}, chunks tracked {}, CPU state {} MB; the index is a header word of each of the mirror's {slots} live slots (0 B more)",
        st.tiles,
        u64::from(st.tiles) * tile / 1_000_000,
        st.high_water,
        st.capacity,
        st.reserved_bytes / 1_000_000,
        st.without,
        st.baked,
        st.chunks,
        st.cpu_bytes / 1_000_000,
    )
}

/// Counts by class (before, within, past the band).
#[derive(Default)]
struct Row {
    /// `Full` bricks.
    full: [u64; 3],
    /// `Full` bricks with a surface voxel.
    surface: [u64; 3],
    /// Their 2 x 2 x 2 cells with a surface voxel.
    cells: [u64; 3],
    /// Uniform solid bricks with a surface voxel.
    uniform: [u64; 3],
}

/// The surface voxels of `brick` at chunk-local brick `b` of `here`, its neighbours read from
/// `here` and the six chunks about it (`None`: not resident, read as solid).
fn surface(
    here: &Chunk,
    around: &[Option<std::sync::RwLockReadGuard<'_, Chunk>>; 6],
    b: [i32; 3],
) -> [u64; 8] {
    let edge = CHUNK_EDGE_BRICKS;
    let beside: [[Option<[u64; 8]>; 2]; 3] = std::array::from_fn(|k| {
        std::array::from_fn(|d| {
            let mut n = b;
            n[k] += if d == 0 { -1 } else { 1 };
            if (0..edge).contains(&n[k]) {
                return Some(solid_mask(here.brick(brick_slot(n))));
            }
            n[k] = n[k].rem_euclid(edge);
            Some(
                around[2 * k + d]
                    .as_ref()
                    .map_or([u64::MAX; 8], |c| solid_mask(c.brick(brick_slot(n)))),
            )
        })
    });
    surface_mask(&solid_mask(here.brick(brick_slot(b))), &beside)
}

/// The 2 x 2 x 2 cells of a brick's `mask` (layer-major, bit `x + 8 y`) with a bit set.
fn cells(mask: &[u64; 8]) -> u64 {
    let mut n = 0;
    for cz in 0..4 {
        let layers = mask[2 * cz] | mask[2 * cz + 1];
        for cy in 0..4 {
            for cx in 0..4 {
                let bits =
                    0b11u64 << (2 * cx + 8 * 2 * cy) | 0b11u64 << (2 * cx + 8 * (2 * cy + 1));
                n += u64::from(layers & bits != 0);
            }
        }
    }
    n
}

/// The census line of `world`'s resident chunks about `eye` (voxels), level 1's switch `s`.
pub(super) fn line(world: &World, eye: [f32; 3], s: f32) -> String {
    let start = crate::now();
    let mut row = Row::default();
    let coords = world.store().coords();
    for &c in &coords {
        let Some(arc) = world.store().get(c) else {
            continue;
        };
        let here = arc.read().expect("chunk lock");
        if here
            .bricks()
            .iter()
            .all(|b| matches!(b, Brick::Uniform(m) if *m == svet_world::AIR))
        {
            continue;
        }
        let arcs: Vec<_> = (0..6)
            .map(|i| {
                let mut n = c.0;
                n[i / 2] += if i % 2 == 0 { -1 } else { 1 };
                world.store().get(ChunkCoord(n))
            })
            .collect();
        let guards: Vec<_> = arcs
            .iter()
            .map(|a| a.as_ref().map(|a| a.read().expect("chunk lock")))
            .collect();
        let mut it = guards.into_iter();
        let around: [Option<_>; 6] = std::array::from_fn(|_| it.next().flatten());
        for slot in 0..CHUNK_BRICKS {
            let brick = here.brick(slot);
            let full = brick.is_full();
            if !full && solid_mask(brick) == [0; 8] {
                continue;
            }
            let b = brick_of_slot(slot);
            let mid = [0, 1, 2].map(|k| {
                (c.0[k] * CHUNK_EDGE + b[k] * BRICK_EDGE) as f32 + BRICK_EDGE as f32 * 0.5
            });
            let t = (0..3)
                .map(|k| (mid[k] - eye[k]).powi(2))
                .sum::<f32>()
                .sqrt();
            let k = usize::from(s > 0.0 && t >= s - BAND) + usize::from(s > 0.0 && t >= s + BAND);
            let m = surface(&here, &around, b);
            let any = m.iter().any(|w| *w != 0);
            if full {
                row.full[k] += 1;
                if any {
                    row.surface[k] += 1;
                    row.cells[k] += cells(&m);
                }
            } else if any {
                row.uniform[k] += 1;
            }
        }
    }
    let lod = world.lod_coords();
    let mips: usize = lod
        .iter()
        .filter_map(|&c| world.lod(c))
        .map(|m| m.full_bricks())
        .sum();
    let sum = |a: [u64; 3]| a.iter().sum::<u64>();
    format!(
        "far read census: {} full chunks, eye {eye:?}, s {s}; [before, within, past] the band: Full bricks {:?} ({}), with a surface voxel {:?} ({}, cells {} MB at {CELL_BYTES} B), their surface cells {:?} ({} of {}), uniform solid bricks with a surface voxel {:?}; LOD-only chunks {}, Full mip bricks {mips} ({} MB at {CELL_BYTES} B); {:.1} s",
        coords.len(),
        row.full,
        sum(row.full),
        row.surface,
        sum(row.surface),
        sum(row.surface) * CELL_BYTES / 1_000_000,
        row.cells,
        sum(row.cells),
        64 * sum(row.surface),
        row.uniform,
        lod.len(),
        mips as u64 * CELL_BYTES / 1_000_000,
        (crate::now() - start).as_secs_f64()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell counts once whichever of its eight voxels is set; the 64 cells tile the brick.
    #[test]
    fn cells_count_each_2x2x2_block_once() {
        let mut m = [0u64; 8];
        assert_eq!(cells(&m), 0);
        m[0] = 1; // voxel (0, 0, 0)
        m[1] = 1 << (1 + 8); // voxel (1, 1, 1): the same cell
        assert_eq!(cells(&m), 1);
        m[7] = 1 << (7 + 8 * 7); // voxel (7, 7, 7)
        assert_eq!(cells(&m), 2);
        assert_eq!(cells(&[u64::MAX; 8]), 64);
    }
}
