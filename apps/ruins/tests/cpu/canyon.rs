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
    ([20, 22, -10], 0x29ace5d85fe6d691),
    ([21, 19, -10], 0xc706c1e409ca5dc9),
    ([21, 21, -10], 0xf25ef05057a62761),
    ([22, 20, -10], 0x3db12592a09ffc59),
    ([22, 22, -10], 0x6910d49753e6a325),
    ([23, 19, -10], 0x22358256cc49365c),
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

/// Full-detail `WorldSource::chunk` (`fill`) and coarse `WorldSource::coarse_chunk`
/// (`fill_clip`) agree on every bed, dip, sub-lamination, talus and sand material at the
/// coarse cell's test voxel across clip levels 1..=3.
#[test]
fn fill_and_coarse_clip_agree_on_bed_materials() {
    use std::collections::{BTreeSet, HashMap};
    use svet_world::BRICK_EDGE;
    use svet_world::layout::{brick_slot, index_in_brick};
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    let mut source = RuinsSource::standalone(1);
    source.canyon.cells = CELLS;
    source.ruins = false;
    let lake = source.canyon.first_lake().expect("seed 1 has a lake");
    // Columns spanning canyon floor, south mid-wall, and upper caprock rim (where Coconino
    // cream-buff caprock sits over z = 340..640) so all six rock strata, dip, sub-lamination,
    // talus and deep stone are verified between `chunk` and `coarse_chunk`.
    let cols_xy = [
        (
            lake.center[0].div_euclid(CHUNK_EDGE),
            (lake.center[1] - 600).div_euclid(CHUNK_EDGE),
        ),
        (
            (lake.center[0] + 1000).div_euclid(CHUNK_EDGE),
            (lake.center[1] + 1400).div_euclid(CHUNK_EDGE),
        ),
    ];
    let cz_range = -11..=11;
    let mut full: HashMap<ChunkCoord, Chunk> = HashMap::new();
    let mut get_full = |p: [i32; 3]| -> svet_world::MaterialId {
        let cc = ChunkCoord(p.map(|v| v.div_euclid(CHUNK_EDGE)));
        let ch = full.entry(cc).or_insert_with(|| {
            let mut c = Chunk::default();
            source.chunk(cc, &mut c);
            c
        });
        let l = p.map(|v| v.rem_euclid(CHUNK_EDGE));
        ch.brick(brick_slot(l.map(|v| v / BRICK_EDGE)))
            .get(index_in_brick(l.map(|v| v % BRICK_EDGE)))
    };

    let mut seen = BTreeSet::new();
    let mut compared = 0usize;
    let mut talus_seen = 0usize;
    for level in 1..=3u8 {
        let e = 1i32 << level;
        let span = CHUNK_EDGE << level;
        let z0 = (cz_range.start() * CHUNK_EDGE).div_euclid(span);
        let z1 = (cz_range.end() * CHUNK_EDGE).div_euclid(span);
        for &(cx0, cy0) in &cols_xy {
            let x_clip = (cx0 * CHUNK_EDGE).div_euclid(span);
            let y_clip = (cy0 * CHUNK_EDGE).div_euclid(span);
            for z_clip in z0..=z1 {
                let at = ClipCoord::new(level, [x_clip, y_clip, z_clip]);
                let mut out = Chunk::default();
                let fill = source.coarse_chunk(at, MipRule::Half, &mut out);
                for lz in (0..CHUNK_EDGE).step_by(2) {
                    for ly in (0..CHUNK_EDGE).step_by(8) {
                        for lx in (0..CHUNK_EDGE).step_by(8) {
                            let got = match fill {
                                ClipFill::Uniform(m) => m,
                                ClipFill::Cells => out
                                    .brick(brick_slot([lx / 8, ly / 8, lz / 8]))
                                    .get(index_in_brick([lx % 8, ly % 8, lz % 8])),
                                ClipFill::Unsupported => panic!("{at:?}: unsupported"),
                            };
                            let cmin = at.chunk.0.map(|v| v * CHUNK_EDGE);
                            let tx = (cmin[0] + lx) * e + e / 2 - 1;
                            let ty = (cmin[1] + ly) * e + e / 2 - 1;
                            let zl = (cmin[2] + lz) * e;
                            let col = source.canyon.column(tx, ty);
                            let tz = col.coarse_z(zl, e);
                            let want = get_full([tx, ty, tz]);
                            assert_eq!(
                                got, want,
                                "level {level} {at:?} local [{lx},{ly},{lz}] test [{tx},{ty},{tz}]: \
                                 coarse={got} full={want}"
                            );
                            seen.insert(got);
                            talus_seen += usize::from(
                                col.talus
                                    && tz <= col.ground
                                    && tz > col.ground - ruins::canyon::TALUS_DEPTH,
                            );
                            compared += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "agreed on {compared} cells across levels 1..=3, materials {seen:?}, talus {talus_seen}"
    );
    assert!(compared > 10_000);
    assert!(talus_seen > 0, "canyon wall exercises soft-slope talus");
    for (i, &r) in source.rows.rock.iter().enumerate() {
        assert!(
            seen.contains(&r),
            "rock row {i} ({}) must appear in the canyon wall",
            ruins::ROW_NAMES[6 + i]
        );
    }
    assert!(seen.contains(&source.rows.stone), "deep stone appears");
}

/// Cross-seed determinism hashes of full-detail chunks and clip chunks across seeds 1 and 2,
/// verifying both exact reproducibility and distinct geometry/strata per seed.
#[test]
fn cross_seed_ruins_hashes_are_pinned() {
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    let mut hashes = Vec::new();
    for seed in [1u64, 2] {
        let mut src = RuinsSource::standalone(seed);
        src.canyon.cells = CELLS;
        let lake = src.canyon.first_lake().expect("seed has a lake");
        let c = [lake.center[0], lake.center[1] - 400, lake.level + 128]
            .map(|v| v.div_euclid(CHUNK_EDGE));
        let mut h = Fnv1a::default();
        for dz in -1..=1 {
            for dy in 0..=1 {
                for dx in 0..=1 {
                    let ch = chunk_hash(&src, ChunkCoord([c[0] + dx, c[1] + dy, c[2] + dz]));
                    h.write(&ch.to_le_bytes());
                }
            }
        }
        for level in 1..=3u8 {
            let span = CHUNK_EDGE << level;
            let cc = [lake.center[0], lake.center[1] - 400, lake.level + 128]
                .map(|v| v.div_euclid(span));
            let at = ClipCoord::new(level, cc);
            let mut out = Chunk::default();
            match src.coarse_chunk(at, MipRule::Half, &mut out) {
                ClipFill::Uniform(m) => {
                    h.write(&[1u8]);
                    h.write(&m.to_le_bytes());
                }
                ClipFill::Cells => {
                    h.write(&[2u8]);
                    for b in out.bricks() {
                        for i in 0..BRICK_VOXELS {
                            h.write(&b.get(i).to_le_bytes());
                        }
                    }
                }
                ClipFill::Unsupported => panic!("{at:?}: unsupported"),
            }
        }
        hashes.push(h.finish());
    }
    println!(
        "cross_seed_ruins: seed 1 = {:#018x}, seed 2 = {:#018x}",
        hashes[0], hashes[1]
    );
    assert_ne!(
        hashes[0], hashes[1],
        "distinct seeds produce distinct worlds"
    );
    assert_eq!(hashes[0], 0x2a23_f2bb_6748_57e4, "seed 1 ruins hash");
    assert_eq!(hashes[1], 0x4f25_0213_2b34_4d36, "seed 2 ruins hash");
}

#[test]
fn preview_section_and_surface_encode_clean_pngs() {
    let source = source();
    let table = materials();
    let lake = source.canyon.first_lake().expect("a lake");
    let [cx, cy] = lake.center;
    let sec = preview::section_png(&source, &table, [cx, cy - 600, -700], 200, 150, 6, true);
    let (px, ch, w) = decode(&sec);
    assert_eq!((w, ch), (200, 3));
    assert_eq!(px.len(), 200 * 150 * 3);
    // Top row is sky blue, bottom row is stratified rock (not all black or one flat color).
    assert_eq!(&px[0..3], &[172, 206, 232]);
    let distinct: std::collections::BTreeSet<[u8; 3]> =
        px.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    assert!(
        distinct.len() >= 5,
        "section shows sky + multiple rock strata, got {} colors",
        distinct.len()
    );

    let surf = preview::surface_png(&source, &table, [cx - 600, cy - 600, 150, 150], 8);
    let (spx, sch, sw) = decode(&surf);
    assert_eq!((sw, sch), (150, 3));
    assert_eq!(spx.len(), 150 * 150 * 3);
}

mod reading {
    use super::*;

    /// Renders CPU slice, vertical cross-section and top-down surface PNGs into
    /// `live/p2-preview/` and prints wall-clock render time (`< 2 s` budget, no GPU).
    #[test]
    #[ignore = "a reading: render Phase 2 CPU preview slices to live/p2-preview/"]
    #[allow(
        clippy::disallowed_methods,
        reason = "a reading times CPU preview generation and writes inspection PNGs"
    )]
    fn render_p2_previews() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../live/p2-preview");
        std::fs::create_dir_all(&dir).expect("create live/p2-preview");
        let source = RuinsSource::standalone(1);
        let table = materials();
        // Pre-build the shared 1024-cell basin before timing the slice render.
        let _ = source.canyon.basin();
        let lake = source.canyon.first_lake().expect("seed 1 lake");
        let [cx, cy] = lake.center;

        let t = std::time::Instant::now();
        // Horizontal slice cutting through the lower canyon walls and lake shoreline.
        let region = [cx - 256, cy - 256, 512, 512];
        let p = preview::draw(&source, &table, region, lake.level - 2);
        p.write(&dir).expect("write preview pngs");
        let draw_ms = t.elapsed().as_secs_f64() * 1e3;

        let t2 = std::time::Instant::now();
        // Full-canyon N-S cross-section spanning south plateau rim -> canyon walls -> lake ->
        // north rim (4,800 voxels wide, 1,600 voxels tall, step 4 -> 1200 x 400 px).
        let sec_ns =
            preview::section_png(&source, &table, [cx, cy - 2400, -760], 1200, 400, 4, true);
        std::fs::write(dir.join("section_ns.png"), &sec_ns).expect("write section_ns");
        // E-W cross-section along the south canyon wall showing gentle stratigraphic dip (~2 deg).
        let sec_ew = preview::section_png(
            &source,
            &table,
            [cx - 2400, cy - 1600, -760],
            1200,
            400,
            4,
            false,
        );
        std::fs::write(dir.join("section_ew.png"), &sec_ew).expect("write section_ew");
        // Top-down shaded surface maps covering 1.6 km and 400 m around the lake & canyon walls.
        let surf = preview::surface_png(&source, &table, [cx - 8000, cy - 8000, 512, 512], 32);
        std::fs::write(dir.join("surface_wide.png"), &surf).expect("write surface_wide");
        let surf_near = preview::surface_png(&source, &table, [cx - 2048, cy - 2048, 512, 512], 8);
        std::fs::write(dir.join("surface_near.png"), &surf_near).expect("write surface_near");
        let extra_ms = t2.elapsed().as_secs_f64() * 1e3;
        println!(
            "p2-preview: draw (512x512) = {draw_ms:.1} ms, sections + surfaces = {extra_ms:.1} ms \
             (total {:.1} ms)",
            draw_ms + extra_ms
        );
    }
}
