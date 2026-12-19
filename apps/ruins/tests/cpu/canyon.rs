//! The canyon's bars: generation in any order, the lake's flat fill and its berm, the basin's
//! bounds and the preview drawing what the source holds.

use ruins::canyon::{BERM, Canyon, Columns, FINE_AMP, LAKE_DEPTH, WARP, region_of};
use ruins::{RuinsSource, materials, preview};
use svet_world::hash::Fnv1a;
use svet_world::hash::SplitMix64;
use svet_world::{
    CHUNK_EDGE, ChunkCoord, ChunkExtent, WorldSource, layout::BRICK_VOXELS, layout::Chunk,
};
use terrain::Basin;

/// The 4 x 4 x 2 chunks around the first lake's centre at seed 1, the lake's level in the
/// lower layer's top half.
fn lake_extent(source: &RuinsSource) -> ChunkExtent {
    let lake = source
        .canyon
        .first_lake()
        .expect("seed 1 has a lake near the origin");
    let c = [lake.center[0], lake.center[1], lake.level].map(|v| v.div_euclid(CHUNK_EDGE));
    ChunkExtent::new([c[0] - 2, c[1] - 2, c[2]], [c[0] + 2, c[1] + 2, c[2] + 2])
}

/// FNV-1a over one chunk's voxels, bricks in slot order, x-fastest, little-endian `u16`.
fn chunk_hash(source: &RuinsSource, c: ChunkCoord) -> u64 {
    let mut chunk = Chunk::default();
    source.chunk(c, &mut chunk);
    let mut h = Fnv1a::default();
    for b in chunk.bricks() {
        for i in 0..BRICK_VOXELS {
            h.write(&b.get(i).to_le_bytes());
        }
    }
    h.finish()
}

/// A test's basin: 256 cells, 512 m a side.
const CELLS: u32 = 256;

/// The demo source of seed 1 on a test's basin.
fn source() -> RuinsSource {
    let mut s = RuinsSource::standalone(1);
    s.canyon.cells = CELLS;
    s
}

/// The canyon of `seed` on a test's basin.
fn canyon(seed: u64) -> Canyon {
    Canyon { seed, cells: CELLS }
}

/// The lower layer's chunks of the extent on a checkerboard (`x + y` even), ascending, and
/// their hashes at seed 1: the first lake lies on the basin's floor.
const VECTOR: [([i32; 3], u64); 8] = [
    ([20, 20, -10], 0x6e2a288a66762567),
    ([20, 22, -10], 0x9f754315201930c9),
    ([21, 19, -10], 0x61b25a511b5e1f59),
    ([21, 21, -10], 0xf25ef05057a62761),
    ([22, 20, -10], 0x3db12592a09ffc59),
    ([22, 22, -10], 0x6910d49753e6a325),
    ([23, 19, -10], 0x99f42fcc7e8c311b),
    ([23, 21, -10], 0x6910d49753e6a325),
];

#[test]
fn the_canyon_is_the_same_in_any_order() {
    // The lake's extent generated ascending, descending and on 4 threads gives the same chunks,
    // whose checkerboard of the lower layer is the vector.
    let source = source();
    let coords = lake_extent(&source).coords();
    assert_eq!(coords.len(), 32);
    let ascending: Vec<u64> = coords.iter().map(|&c| chunk_hash(&source, c)).collect();
    let mut descending: Vec<u64> = coords
        .iter()
        .rev()
        .map(|&c| chunk_hash(&source, c))
        .collect();
    descending.reverse();
    assert_eq!(ascending, descending);
    let threaded: Vec<u64> = std::thread::scope(|s| {
        let runs: Vec<_> = coords
            .chunks(coords.len() / 4)
            .map(|run| {
                let source = &source;
                s.spawn(move || {
                    run.iter()
                        .rev()
                        .map(|&c| chunk_hash(source, c))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        runs.into_iter()
            .flat_map(|r| {
                let mut v = r.join().expect("a worker");
                v.reverse();
                v
            })
            .collect()
    });
    assert_eq!(ascending, threaded);
    let vector: Vec<([i32; 3], u64)> = coords
        .iter()
        .zip(&ascending)
        .filter(|(c, _)| c.0[2] == coords[0].0[2] && (c.0[0] + c.0[1]) % 2 == 0)
        .map(|(c, &h)| (c.0, h))
        .collect();
    for (c, h) in &vector {
        println!("    ({c:?}, 0x{h:016x}),");
    }
    assert_eq!(vector, VECTOR);
}

/// The first lake's centre column is water from its ground to the level, and no voxel of the
/// lake's extent holds water over the level.
#[test]
fn the_lake_fills_to_its_level() {
    let source = &source();
    let rows = source.rows;
    let lake = source.canyon.first_lake().expect("a lake");
    let [cx, cy] = lake.center;
    let column = source.canyon.column(cx, cy);
    assert!(column.ground < lake.level, "{column:?} {lake:?}");
    for z in column.ground - 2..=column.ground {
        assert_ne!(source.material([cx, cy, z]), rows.water);
    }
    for z in column.ground + 1..=lake.level {
        assert_eq!(source.material([cx, cy, z]), rows.water, "z {z}");
    }
    assert_eq!(source.material([cx, cy, lake.level + 1]), svet_world::AIR);
    // No water over the level anywhere in the extent, and water under it exists.
    let mut wet = 0u64;
    for c in lake_extent(source).coords() {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        let base = c.min_voxel().0;
        for (slot, b) in chunk.bricks().iter().enumerate() {
            let bc = svet_world::layout::brick_of_slot(slot);
            for i in 0..BRICK_VOXELS {
                if b.get(i) != rows.water {
                    continue;
                }
                let z = base[2] + bc[2] * 8 + (i / 64) as i32;
                assert!(z <= lake.level, "water at z {z} in chunk {:?}", c.0);
                wet += 1;
            }
        }
    }
    assert!(wet > 0);
}

/// The first lake's center column lies at least the bowl's depth under the level, every column
/// of the berm ring at or over it, and every fourth column of the disc under it holds water to
/// the level.
#[test]
fn a_lake_is_held() {
    let canyon = canyon(1);
    let lake = canyon.first_lake().expect("a lake");
    let [cx, cy] = lake.center;
    let middle = canyon.column(cx, cy);
    assert!(
        middle.ground <= lake.level - LAKE_DEPTH as i32,
        "{middle:?} {lake:?}"
    );
    let mut columns = Columns::new(&canyon);
    let (r, outer) = (lake.radius, lake.radius + BERM);
    let (mut ring, mut wet) = (0, 0);
    for y in -outer..outer {
        for x in -outer..outer {
            let d2 = x * x + y * y;
            if d2 >= outer * outer || (d2 < r * r && (x % 2 != 0 || y % 2 != 0)) {
                continue;
            }
            let c = columns.column(cx + x, cy + y);
            if d2 >= r * r {
                ring += 1;
                assert!(c.ground >= lake.level, "berm ({x}, {y}): {c:?} {lake:?}");
            } else if c.ground < lake.level {
                wet += 1;
                assert_eq!(c.water, lake.level, "disc ({x}, {y}): {c:?}");
            }
        }
    }
    println!("{lake:?}: {ring} berm columns, {wet} wet columns of every fourth");
    assert!(ring > 0 && wet > 0);
}

/// The basin of the canyon of `seed` on a test's basin.
fn basin(seed: u64) -> &'static Basin {
    canyon(seed).basin()
}

#[test]
fn the_basin_is_bounded() {
    assert!(
        Basin::bytes_for(1024) <= 4 << 20,
        "{}",
        Basin::bytes_for(1024)
    );
    for seed in [1, 2] {
        let canyon = canyon(seed);
        let b = basin(seed);
        assert_eq!(b.bytes(), Basin::bytes_for(256));
        let n = b.spec().cells as i32;
        assert!(Basin::bytes_for(128) <= 4 * 128 * 128);
        // Columns past the square, within 2 km of it.
        let [ox, oy] = b.spec().origin;
        let side = (n - 1) * b.spec().cell;
        let mut rng = SplitMix64(seed);
        for _ in 0..1024 {
            let (x, y) = (
                rng.range(-20_000, 20_000) as i32,
                rng.range(-20_000, 20_000) as i32,
            );
            let p = [ox + side / 2 + x, oy + side / 2 + y];
            if (ox..=ox + side).contains(&p[0]) && (oy..=oy + side).contains(&p[1]) {
                continue;
            }
            assert_eq!(
                canyon.raw(p[0], p[1]),
                (i64::from(b.spec().plain(p)), false),
                "seed {seed} at {p:?}"
            );
        }
    }
}

/// The carved columns across the whole test basin, walls and plateau included (the chunk
/// vector reads only the lake's floor): every 40th column's raw height and floor flag.
#[test]
fn the_carved_columns_are_pinned() {
    let canyon = canyon(1);
    let b = basin(1);
    let [ox, oy] = b.spec().origin;
    let side = (b.spec().cells as i32 - 1) * b.spec().cell;
    let mut h = Fnv1a::default();
    for y in (oy..=oy + side).step_by(40) {
        for x in (ox..=ox + side).step_by(40) {
            let (raw, floor) = canyon.raw(x, y);
            h.write(&raw.to_le_bytes());
            h.write(&[u8::from(floor)]);
        }
    }
    println!("carved columns {:#018x}", h.finish());
    assert_eq!(h.finish(), 0xfc42_1d6d_95d2_666c);
}

#[test]
fn a_column_stays_in_its_cells_band() {
    let canyon = canyon(1);
    let b = basin(1);
    let thick = b
        .beds()
        .beds()
        .iter()
        .map(|bed| bed.thickness)
        .max()
        .unwrap_or(0);
    let side = (b.spec().cells as i32 - 1) * b.spec().cell;
    let o = b.spec().origin;
    // Dry columns inside the blend: within the cells their warped sample reaches.
    let mut rng = SplitMix64(0x0123_004c);
    let mut checked = 0;
    for _ in 0..4096 {
        let p = [0, 1].map(|k| o[k] + side / 16 + rng.range(0, i64::from(side * 7 / 8)) as i32);
        let c = canyon.column(p[0], p[1]);
        let lake = canyon.lake(region_of(p[0], p[1]));
        if lake.is_some_and(|l| {
            let reach = i64::from(l.radius + BERM);
            (0..2)
                .map(|k| i64::from(p[k] - l.center[k]).pow(2))
                .sum::<i64>()
                < reach * reach
        }) {
            continue;
        }
        let (lo, hi) = b.range(p.map(|v| v - WARP), p.map(|v| v + WARP));
        assert!(
            (lo - FINE_AMP..=hi + FINE_AMP + thick).contains(&c.ground),
            "{p:?}: {c:?} outside {lo}..={hi}"
        );
        checked += 1;
    }
    // Every column of 16 chunk footprints around the first lake within the band the
    // `Uniform` answers read.
    let lake = canyon.first_lake().expect("a lake");
    let mut columns = Columns::new(&canyon);
    let (mut lowest, mut highest) = (i32::MAX, i32::MAX);
    for t in 0..16 {
        let min = [0, 1].map(|k| (lake.center[k] / 64 + [t % 4, t / 4][k] - 2) * 64);
        let max = min.map(|v| v + 63);
        let (lo, hi) = canyon.band(min, max);
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                let c = columns.column(x, y);
                assert!(
                    lo <= c.ground && c.surface() <= hi,
                    "({x}, {y}): {c:?} {lo}..={hi}"
                );
                lowest = lowest.min(c.ground - lo);
                highest = highest.min(hi - c.surface());
            }
        }
    }
    println!("{checked} dry columns; the footprints' least room {lowest} under, {highest} over");
    assert!(checked > 2000);
}

/// Decodes a PNG into its pixels and channel count.
fn decode(bytes: &[u8]) -> (Vec<u8>, usize, u32) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("png info");
    let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut buf).expect("png frame");
    buf.truncate(info.buffer_size());
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::Rgb => 3,
        other => panic!("{other:?}"),
    };
    (buf, channels, info.width)
}

#[test]
fn the_preview_draws_the_source() {
    let source = source();
    let table = materials();
    let lake = source.canyon.first_lake().expect("a lake");
    let [cx, cy] = lake.center;
    // 256 x 256 columns with the lake's centre at pixel (128, 127) (+y up).
    let (w, h) = (256, 256);
    let region = [cx - 128, cy - 128, w, h];
    let p = preview::draw(&source, &table, region, lake.level);
    let pngs = p.pngs();
    let pixel = |name: &str, x: i32, y: i32| {
        let (_, bytes) = pngs.iter().find(|(n, _)| *n == name).expect("drawn");
        let (px, ch, width) = decode(bytes);
        let (i, j) = ((x - region[0]) as usize, (region[1] + h - 1 - y) as usize);
        let at = ch * (i + width as usize * j);
        px[at..at + ch].to_vec()
    };
    assert_eq!(
        pixel("height.png", cx, cy),
        vec![preview::height_gray(&source.canyon, lake.level)]
    );
    assert_eq!(
        pixel("slice.png", cx, cy),
        preview::row_color(&table, source.rows.water).to_vec()
    );
    assert_eq!(pixel("slope.png", cx, cy), vec![0]);
    // A step: the first column of the region whose surface steps to +x and not to +y.
    let mut columns = Columns::new(&source.canyon);
    let mut s = |x: i32, y: i32| columns.column(x, y).surface();
    let (x, y, d) = (region[1]..region[1] + h)
        .flat_map(|y| (region[0]..region[0] + w).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let d = (s(x + 1, y) - s(x, y)).abs();
            (d > 0 && s(x, y + 1) == s(x, y)).then_some((x, y, d))
        })
        .expect("a step in the region");
    assert_eq!(pixel("slope.png", x, y), vec![d.min(255) as u8]);
}

/// Exhaustive 64 x 64 (= 4,096) column grid across the basin, walls, lakes and blend margin:
/// `Canyon::band` encloses every sampled `Column::ground` and `Column::surface()`.
#[test]
fn canyon_band_encloses_4096_column_grid() {
    for seed in [1u64, 2] {
        let canyon = canyon(seed);
        let b = basin(seed);
        let [ox, oy] = b.spec().origin;
        let side = (b.spec().cells as i32 - 1) * b.spec().cell;
        // Sample 64 x 64 columns straddling the entire basin and beyond its blend edge.
        let step = (side + 640) / 63;
        let start = [ox - 320, oy - 320];
        let mut columns = Columns::new(&canyon);
        let mut checked = 0usize;
        for gy in 0..64 {
            for gx in 0..64 {
                let p = [start[0] + gx * step, start[1] + gy * step];
                let c = columns.column(p[0], p[1]);
                let (slo, shi) = canyon.band(p, p);
                assert!(
                    slo <= c.ground && c.surface() <= shi,
                    "seed {seed} single {p:?}: {c:?} outside {slo}..={shi}"
                );
                let tile_lo = p.map(|v| v.div_euclid(CHUNK_EDGE) * CHUNK_EDGE);
                let tile_hi = tile_lo.map(|v| v + CHUNK_EDGE - 1);
                let (tlo, thi) = canyon.band(tile_lo, tile_hi);
                assert!(
                    tlo <= c.ground && c.surface() <= thi,
                    "seed {seed} tile {p:?}: {c:?} outside {tlo}..={thi}"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 4096);
    }
}

/// `RuinsSource::coarse_chunk` (`fill_clip`) across clip levels 1..=3 is bit-identical in
/// ascending, descending and 4-thread parallel order.
#[test]
fn coarse_clip_is_the_same_in_any_order() {
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    let source = source();
    let lake = source
        .canyon
        .first_lake()
        .expect("seed 1 has a lake near the origin");
    let mut ats = Vec::new();
    for level in 1..=3u8 {
        let span = CHUNK_EDGE << level;
        let c = [lake.center[0], lake.center[1], lake.level].map(|v| v.div_euclid(span));
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    ats.push(ClipCoord::new(level, [c[0] + dx, c[1] + dy, c[2] + dz]));
                }
            }
        }
    }
    let clip_hash = |at: ClipCoord| -> (u8, u64) {
        let mut out = Chunk::default();
        match source.coarse_chunk(at, MipRule::Half, &mut out) {
            ClipFill::Uniform(m) => (1, u64::from(m)),
            ClipFill::Cells => {
                let mut h = Fnv1a::default();
                for b in out.bricks() {
                    for i in 0..BRICK_VOXELS {
                        h.write(&b.get(i).to_le_bytes());
                    }
                }
                (2, h.finish())
            }
            ClipFill::Unsupported => panic!("{at:?}: unsupported"),
        }
    };
    let ascending: Vec<(u8, u64)> = ats.iter().map(|&at| clip_hash(at)).collect();
    let mut descending: Vec<(u8, u64)> = ats.iter().rev().map(|&at| clip_hash(at)).collect();
    descending.reverse();
    assert_eq!(ascending, descending);

    let threaded: Vec<(u8, u64)> = std::thread::scope(|s| {
        let runs: Vec<_> = ats
            .chunks(ats.len().div_ceil(4))
            .map(|run| {
                s.spawn(move || {
                    run.iter()
                        .rev()
                        .map(|&at| clip_hash(at))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        runs.into_iter()
            .flat_map(|r| {
                let mut v = r.join().expect("worker");
                v.reverse();
                v
            })
            .collect()
    });
    assert_eq!(ascending, threaded);
    assert!(
        ascending.iter().any(|&(kind, _)| kind == 2),
        "test exercises non-uniform clip chunks"
    );
}
