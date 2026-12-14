//! The surface cells in the mirror (ADR-0114, Plan 0137 Phase 2): the bake's tiles read back
//! on lavapipe over rigs of a few chunks. A slab's top cells hold +z at full length, a stair's
//! diagonal cells its 45 degree normal across brick and chunk faces, a sparse sphere's cells a
//! short mean, and a still world dispatches nothing. Nothing reads the cells yet: the tests
//! read the store's texture and the bricks' index words.

use std::f32::consts::FRAC_1_SQRT_2;
use svet_render::debug::{self, decode_cell, tile_texel};
use svet_render::test_support::{WorldRig, camera_at_center};
use svet_render::{GpuWorldConfig, LightSettings, MirrorWindow};
use svet_world::layout::brick_slot;
use svet_world::*;

const ROCK: MaterialId = 1;
const DIRT: MaterialId = 2;
const LEAF: MaterialId = 3;
const SIZE: [u32; 2] = [64, 36];

fn table() -> MaterialTable {
    [
        Material::named("rock"),
        Material::named("dirt"),
        Material::named("leaf"),
    ]
    .into_iter()
    .collect()
}

fn hash(p: [i32; 3], salt: u64) -> u64 {
    let w = |v: i32| u64::from(v as u32 & 0xFFFF);
    svet_world::hash::mix64(w(p[0]) | w(p[1]) << 16 | w(p[2]) << 32 | salt << 48)
}

/// A rig over `extent` filled by `f`, its store of 8192 tiles over every full chunk, the bake
/// drained (no frame rendered); `None` with no adapter.
fn rig(extent: ChunkExtent, f: impl Fn([i32; 3]) -> MaterialId + Sync) -> Option<WorldRig> {
    let world = World::generate(extent, &FnSource(f), &table());
    let cfg = GpuWorldConfig {
        surface_tiles: 8192,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
    };
    let camera = camera_at_center(&world);
    let rig = WorldRig::with_config(world, cfg, SIZE, SIZE, camera)?;
    let run = debug::drain_surface_cells(&rig.frame, &rig.gpu);
    let st = debug::surface_stats(&rig.gpu);
    assert!(run.tiles > 0 && st.stale == 0 && st.pending == 0, "{st:?}");
    assert_eq!(st.without, 0, "{st:?}");
    Some(rig)
}

/// The store read back, and each cell by its place in the world.
struct Cells<'a> {
    rig: &'a WorldRig,
    texels: Vec<[u16; 4]>,
    size: [u32; 3],
}

impl<'a> Cells<'a> {
    fn read(rig: &'a WorldRig) -> Self {
        let (texels, size) =
            debug::read_surface_cells(&rig.device, &rig.queue, &rig.gpu).expect("a store");
        Self { rig, texels, size }
    }

    /// The cell at cell coordinate `c` (its first voxel is `2 c`): 0 where the brick holds no
    /// written tile.
    fn at(&self, c: [i32; 3]) -> u16 {
        let v = c.map(|x| 2 * x);
        let chunk = ChunkCoord(v.map(|x| x.div_euclid(CHUNK_EDGE)));
        let local = v.map(|x| x.rem_euclid(CHUNK_EDGE));
        let slot = brick_slot(local.map(|x| x / BRICK_EDGE));
        let Some(tile) = debug::surface_tile(&self.rig.gpu, chunk, slot) else {
            return 0;
        };
        let cell = local.map(|x| (x % BRICK_EDGE) as u32 / 2);
        let [x, y, layer] = tile_texel(tile, cell[1], cell[2]);
        let [w, h, _] = self.size;
        self.texels[((layer * h + y) * w + x) as usize][cell[0] as usize]
    }
}

/// Every cell coordinate of `extent` at least `margin` cells from its faces.
fn inner_cells(extent: ChunkExtent, margin: i32) -> impl Iterator<Item = [i32; 3]> {
    let (lo, hi) = (
        extent.min.0.map(|v| v * 32 + margin),
        extent.max.0.map(|v| v * 32 - margin),
    );
    (lo[2]..hi[2])
        .flat_map(move |z| (lo[1]..hi[1]).flat_map(move |y| (lo[0]..hi[0]).map(move |x| [x, y, z])))
}

/// A slab of two materials solid for z < 8 over one chunk and the chunk below: every cell
/// holding voxels of z = 7 reads the code (0, 0) with length 15 (so the mean length over the
/// slab's cells is 15), every other cell 0, two cells or more from the rig's edge. A brick
/// with a tile carries its number plus one in its index word, a buried brick 0.
#[test]
fn a_slabs_top_cells_hold_plus_z_at_full_length() {
    let extent = ChunkExtent::new([0, 0, -1], [1, 1, 1]);
    let f = |p: [i32; 3]| match (p[2] < 8, hash(p, 1) % 2) {
        (false, _) => AIR,
        (true, 0) => ROCK,
        (true, _) => DIRT,
    };
    let Some(rig) = rig(extent, f) else {
        return;
    };
    let cells = Cells::read(&rig);
    let mut top = 0;
    for c in inner_cells(extent, 2) {
        let want = if c[2] == 3 { 0xF000 } else { 0 };
        assert_eq!(cells.at(c), want, "cell {c:?}");
        top += u32::from(c[2] == 3);
    }
    assert_eq!(top, 28 * 28);
    let index = |c, b| {
        debug::read_surface_index(
            &rig.device,
            &rig.queue,
            &rig.gpu,
            ChunkCoord(c),
            brick_slot(b),
        )
    };
    let tile = debug::surface_tile(&rig.gpu, ChunkCoord([0; 3]), brick_slot([3, 3, 0]));
    assert!(tile.is_some(), "a top brick holds a tile");
    assert_eq!(index([0; 3], [3, 3, 0]), tile.map(|t| t + 1));
    assert_eq!(
        index([0, 0, -1], [3, 3, 4]),
        Some(0),
        "a buried brick with a slot"
    );
    assert_eq!(index([0; 3], [3, 3, 4]), None, "an air brick has no slot");
}

/// A stair solid where z <= x over 2 x 1 x 2 chunks and the layer below: every cell with
/// `cx == cz` decodes to (-0.7071, 0, 0.7071) within 0.04 a component with length 15, every
/// other cell reads 0, across the bricks' and the chunks' faces (x = 64 and z = 64).
#[test]
fn a_stairs_diagonal_cells_hold_its_normal_across_brick_and_chunk_faces() {
    let extent = ChunkExtent::new([0, 0, -1], [2, 1, 2]);
    let Some(rig) = rig(extent, |p| if p[2] <= p[0] { ROCK } else { AIR }) else {
        return;
    };
    let cells = Cells::read(&rig);
    let mut diagonal = Vec::new();
    for c in inner_cells(extent, 2) {
        let got = cells.at(c);
        if c[0] != c[2] {
            assert_eq!(got, 0, "cell {c:?}");
            continue;
        }
        let (n, len) = decode_cell(got).unwrap_or_else(|| panic!("cell {c:?} holds no tap"));
        assert_eq!(len, 15, "cell {c:?}");
        for (k, want) in [-FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2].into_iter().enumerate() {
            assert!((n[k] - want).abs() <= 0.04, "cell {c:?}: {n:?}");
        }
        diagonal.push(c[0]);
    }
    diagonal.sort_unstable();
    diagonal.dedup();
    assert_eq!(diagonal, (2..62).collect::<Vec<_>>());
    assert!(
        [3, 4, 31, 32].iter().all(|c| diagonal.contains(c)),
        "cells on both sides of a brick's face and of the chunks' face"
    );
}

/// A sphere of leaf kept at 96 voxels of 256 by a hash: the mean length over its cells with a
/// surface voxel is under 12 of 15 (the slab's is 15, read in its own test).
#[test]
fn a_sparse_crowns_cells_keep_a_short_mean() {
    let extent = ChunkExtent::new([0; 3], [1, 1, 1]);
    let sphere = |p: [i32; 3]| {
        let d2: i32 = p.iter().map(|v| (v - 32) * (v - 32)).sum();
        if d2 <= 24 * 24 && hash(p, 2) % 256 < 96 {
            LEAF
        } else {
            AIR
        }
    };
    let Some(rig) = rig(extent, sphere) else {
        return;
    };
    let cells = Cells::read(&rig);
    let lens: Vec<f64> = inner_cells(extent, 2)
        .filter_map(|c| decode_cell(cells.at(c)))
        .map(|(_, len)| f64::from(len))
        .collect();
    assert!(
        lens.len() > 500,
        "{} cells with a surface voxel",
        lens.len()
    );
    let mean = lens.iter().sum::<f64>() / lens.len() as f64;
    assert!(mean < 12.0, "the crown's mean length {mean}");
}

/// With the world still the pass dispatches nothing: 0 dispatches over 8 frames, after a
/// first frame that baked the stair's tiles.
#[test]
fn a_still_world_dispatches_nothing() {
    let extent = ChunkExtent::new([0; 3], [1, 1, 1]);
    let world = World::generate(
        extent,
        &FnSource(|p: [i32; 3]| if p[2] <= p[0] { ROCK } else { AIR }),
        &table(),
    );
    let cfg = GpuWorldConfig {
        surface_tiles: 8192,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
    };
    let camera = camera_at_center(&world);
    let Some(mut rig) = WorldRig::with_config(world, cfg, SIZE, SIZE, camera) else {
        return;
    };
    rig.step(&LightSettings::default());
    let first = debug::surface_bake_run(&rig.frame);
    let st = debug::surface_stats(&rig.gpu);
    assert_eq!(
        first.dispatches, 2,
        "the tiles' and the index words': {first:?}"
    );
    assert!(
        first.tiles > 0 && first.tiles == st.tiles && st.stale == 0,
        "{first:?} {st:?}"
    );
    let mut dispatches = 0;
    for _ in 0..8 {
        rig.sync();
        rig.step(&LightSettings::default());
        dispatches += debug::surface_bake_run(&rig.frame).dispatches;
    }
    assert_eq!(dispatches, 0);
    assert_eq!(debug::surface_stats(&rig.gpu).baked, st.baked);
}
