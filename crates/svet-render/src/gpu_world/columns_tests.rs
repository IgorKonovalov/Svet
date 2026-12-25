//! Unit tests for `gpu_world::columns`: tile mips, sheets, lowest-top cache and coalesced
//! `level_columns` tile uploads (Plan 0161 Phase 3).

use super::*;

/// A tile's mips are maxima: mip 1's texel is the largest of its four, and the last mip's
/// one texel the tile's largest; an all-none quad stays none.
#[test]
fn a_tiles_mips_are_its_maxima() {
    let mut t = [COLUMN_NONE; SHEET_CELLS];
    t[0] = 5;
    t[1 + COLUMN_CELLS as usize] = 9;
    t[SHEET_CELLS - 1] = 3;
    let mips = tile_mips(&t);
    assert_eq!(mips.len(), TILE_MIP_TEXELS);
    let mip1 = &mips[TILE_MIP_OFFSETS[0]..TILE_MIP_OFFSETS[1]];
    assert_eq!(mip1.len(), 16 * 16);
    assert_eq!(mip1[0], 9, "texels 0, 1, 32 and 33");
    assert_eq!(mip1[1], COLUMN_NONE);
    assert_eq!(mip1[16 * 16 - 1], 3);
    let last = &mips[TILE_MIP_OFFSETS[4]..TILE_MIP_OFFSETS[5]];
    assert_eq!(last, &[9]);
}

/// `tile_mips` produces the exact 2x2-maximum pyramid over all 5 mip levels (`341` texels)
/// into a fixed stack array (`[i32; 341]`, zero heap allocations) for seeded tiles mixing
/// `COLUMN_NONE`, negative heights and positive heights.
#[test]
fn tile_mips_stack_matches_reference_maxima() {
    let mut h = 0x517c_c1b7_2722_0a95u64;
    let mut next = || {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        h
    };
    let mut base = [COLUMN_NONE; SHEET_CELLS];
    for t in &mut base {
        let r = next();
        if r % 4 != 0 {
            *t = (r % 2000) as i32 - 1000;
        }
    }
    let mips: [i32; TILE_MIP_TEXELS] = tile_mips(&base);
    let mut prev: &[i32] = &base;
    let mut prev_side = COLUMN_CELLS as usize;
    for m in 0..5 {
        let side = prev_side / 2;
        let got = &mips[TILE_MIP_OFFSETS[m]..TILE_MIP_OFFSETS[m + 1]];
        assert_eq!(got.len(), side * side, "mip {}", m + 1);
        for y in 0..side {
            for x in 0..side {
                let i = |dx, dy| (2 * y + dy) * prev_side + (2 * x + dx);
                let want = prev[i(0, 0)]
                    .max(prev[i(1, 0)])
                    .max(prev[i(0, 1)])
                    .max(prev[i(1, 1)]);
                assert_eq!(got[y * side + x], want, "mip {} at ({x}, {y})", m + 1);
            }
        }
        prev = got;
        prev_side = side;
    }
}

/// A uniform solid clip chunk's every texel is its top voxel's z, absolute: level 2 at chunk
/// height -1 spans z -256..0, so -1. Uniform air, or a material not opaque, has no sheet.
#[test]
fn a_uniform_clip_chunks_sheet_is_its_top() {
    let mut flags = super::super::slot::MaterialFlags::new();
    flags.opaque[1] = true;
    let solid = svet_world::lod::ClipChunk::Uniform(1);
    let s = clip_sheet(2, -1, &solid, &flags).expect("solid");
    assert!(matches!(s, ClipSheet::Uniform(-1, 1)));
    let s = clip_sheet(3, 2, &solid, &flags).expect("solid");
    assert!(matches!(s, ClipSheet::Uniform(v, 1) if v == 3 * 512 - 1));
    for m in [0, 2] {
        let c = svet_world::lod::ClipChunk::Uniform(m);
        assert!(clip_sheet(1, 0, &c, &flags).is_none(), "material {m}");
    }
}

/// Plan 0161 Phase 3: unchanged level-column arrivals (air chunks, mark-only flips,
/// underground solid chunks beneath an opaque surface, and empty slots reused on scroll)
/// issue `0` redundant `level_columns` GPU tile uploads, while genuinely changed top texels
/// issue `1` upload and mark/scroll changes still notify `SunTerms`.
#[test]
fn unchanged_level_column_arrivals_issue_zero_redundant_uploads() {
    use std::collections::BTreeMap;
    let mut cache = LevelColumnCache::new(5);
    let col = [1, 2];
    let mut sheets: BTreeMap<i32, ClipSheet> = BTreeMap::new();
    let mut uploads = 0usize;

    // First flush of an empty column initializes the GPU texture slot (`COLUMN_NONE`).
    let r0 = cache.flush_column(1, col, false, false, sheets.values(), |tile, _| {
        assert!(tile.iter().all(|&v| v == COLUMN_NONE));
        uploads += 1;
    });
    assert!(r0.wrote_tile && r0.notify_sun);
    assert_eq!(uploads, 1);

    // Air arrival: sheets untouched, mark unchanged -> 0 uploads, no SunTerms update.
    let r1 = cache.flush_column(1, col, false, false, sheets.values(), |_, _| uploads += 1);
    assert!(!r1.wrote_tile && !r1.notify_sun);
    assert_eq!(uploads, 1);

    // Last absent air chunk flips the mark: 0 GPU tile uploads, SunTerms still notified.
    let r2 = cache.flush_column(1, col, true, false, sheets.values(), |_, _| uploads += 1);
    assert!(!r2.wrote_tile && r2.notify_sun);
    assert_eq!(uploads, 1);

    // Surface chunk at z = 0 covers every cell -> 1 GPU upload.
    let mut surface = Box::new([25i32; SHEET_CELLS]);
    surface[17] = 63;
    sheets.insert(0, ClipSheet::Cells(surface, None));
    cache.note_sheets_changed(1, col);
    let r3 = cache.flush_column(1, col, false, false, sheets.values(), |tile, _| {
        assert_eq!(tile[0], 25);
        assert_eq!(tile[17], 63);
        uploads += 1;
    });
    assert!(r3.wrote_tile && r3.notify_sun);
    assert_eq!(r3.high, 63);
    assert_eq!(uploads, 2);

    // Underground uniform solid chunks below z = 0 do not change any top texel -> 0 uploads.
    for z in [-1, -2, -3] {
        sheets.insert(z, ClipSheet::Uniform((z + 1) * 128 - 1, 1));
        cache.note_sheets_changed(1, col);
        let r = cache.flush_column(1, col, false, false, sheets.values(), |_, _| uploads += 1);
        assert!(
            !r.wrote_tile && !r.notify_sun,
            "underground z={z} must not upload or dirty SunTerms"
        );
    }
    assert_eq!(uploads, 2);

    // A higher partial chunk at z = 1 raises cell 5 -> 1 GPU upload.
    let mut cap = Box::new([COLUMN_NONE; SHEET_CELLS]);
    cap[5] = 190;
    sheets.insert(1, ClipSheet::Cells(cap, None));
    cache.note_sheets_changed(1, col);
    let r4 = cache.flush_column(1, col, false, false, sheets.values(), |tile, _| {
        assert_eq!(tile[5], 190);
        assert_eq!(tile[17], 63);
        assert_eq!(tile[0], 25);
        uploads += 1;
    });
    assert!(r4.wrote_tile && r4.notify_sun);
    assert_eq!(r4.high, 190);
    assert_eq!(uploads, 3);

    // Scrolling an empty slot `[0, 0]` to `[5, 0]` (same wrapped slot, both empty):
    // 0 redundant GPU tile uploads, still notifies SunTerms because the column moved.
    let empty: BTreeMap<i32, ClipSheet> = BTreeMap::new();
    let e0 = cache.flush_column(2, [0, 0], false, false, empty.values(), |_, _| uploads += 1);
    assert!(e0.wrote_tile);
    assert_eq!(uploads, 4);
    cache.place(2, [1, 0]);
    let e1 = cache.flush_column(2, [5, 0], false, false, empty.values(), |_, _| uploads += 1);
    assert!(!e1.wrote_tile && e1.notify_sun);
    assert_eq!(uploads, 4);
}

/// Plan 0161 Phase 3: multiple arrivals in the same column during one sync coalesce through
/// the dirty/urgent column sets into exactly `1` GPU tile upload whose merged top texels
/// match a naive element-wise maximum over all chunk heights.
#[test]
fn multiple_level_column_arrivals_in_one_sync_coalesce_to_one_upload() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut cache = LevelColumnCache::new(5);
    let mut sheets: BTreeMap<i32, ClipSheet> = BTreeMap::new();
    let mut dirty: BTreeSet<(u8, [i32; 2])> = BTreeSet::new();
    let mut urgent: HashSet<(u8, [i32; 2])> = HashSet::new();
    let col = [2, 3];

    // Four arrivals in one sync: underground solid, partial mid, partial top, and air.
    let mut mid = Box::new([COLUMN_NONE; SHEET_CELLS]);
    for i in (0..SHEET_CELLS).step_by(2) {
        mid[i] = 10 + (i % 50) as i32;
    }
    let mut top = Box::new([COLUMN_NONE; SHEET_CELLS]);
    for i in (0..SHEET_CELLS).step_by(4) {
        top[i] = 140 + (i % 60) as i32;
    }
    sheets.insert(-1, ClipSheet::Uniform(-1, 1));
    cache.note_sheets_changed(1, col);
    dirty.insert((1, col));
    sheets.insert(0, ClipSheet::Cells(mid.clone(), None));
    cache.note_sheets_changed(1, col);
    dirty.insert((1, col));
    urgent.insert((1, col));
    sheets.insert(1, ClipSheet::Cells(top.clone(), None));
    cache.note_sheets_changed(1, col);
    dirty.insert((1, col));
    urgent.insert((1, col));
    // Air arrival in same sync.
    dirty.insert((1, col));

    // Coalesced flush: urgent drains first and removes from dirty.
    let mut uploads = 0usize;
    let mut written = [COLUMN_NONE; SHEET_CELLS];
    for (k, c) in urgent.drain() {
        dirty.remove(&(k, c));
        let r = cache.flush_column(k, c, false, false, sheets.values(), |tile, _| {
            written = *tile;
            uploads += 1;
        });
        assert!(r.wrote_tile);
    }
    while let Some((k, c)) = dirty.pop_first() {
        cache.flush_column(k, c, false, false, sheets.values(), |_, _| uploads += 1);
    }
    assert_eq!(
        uploads, 1,
        "multiple arrivals in one sync coalesce to 1 upload"
    );

    // Compare element-wise against naive max across all three sheets.
    let mut want = [-1i32; SHEET_CELLS];
    for i in 0..SHEET_CELLS {
        want[i] = want[i].max(mid[i]).max(top[i]);
    }
    assert_eq!(written, want);
}

/// A full chunk's sheet is the highest opaque voxel per two-voxel cell; a level-1 mip
/// cell counts to its top voxel.
#[test]
fn a_sheet_is_the_top_of_its_opaque_voxels() {
    let solid = Brick::Uniform(1);
    let air = Brick::Uniform(0);
    let mut flags = super::super::slot::MaterialFlags::new();
    flags.opaque[1] = true;
    // Bricks below z 3 solid, and one voxel column (x 5, y 9) up to local z 40.
    let tall = Brick::from_fn(|p| if p[0] == 5 && p[1] == 1 { 1 } else { 0 });
    let bricks: Vec<Brick> = (0..512)
        .map(|i| {
            let (bx, by, bz) = (i % 8, (i / 8) % 8, i / 64);
            if bz < 3 {
                solid.clone()
            } else if bx == 0 && by == 1 && bz <= 4 {
                tall.clone()
            } else {
                air.clone()
            }
        })
        .collect();
    let s = sheet_of(8, 1, |i| &bricks[i], &flags).expect("solid");
    assert_eq!(s[0], 23);
    assert_eq!(s[(5 / 2 + COLUMN_CELLS * (9 / 2)) as usize], 39);
    assert_eq!(
        s[(4 / 2 + COLUMN_CELLS * (9 / 2)) as usize],
        39,
        "x 4 and 5 share a cell"
    );
    assert_eq!(s[(6 / 2 + COLUMN_CELLS * (9 / 2)) as usize], 23);
    let (sm, mats) = full_sheet_with_mat(&bricks, &flags).expect("solid with mat");
    assert_eq!(sm, s);
    assert!(mats.iter().all(|&m| m == 1));
    let mips: Vec<Brick> = (0..64)
        .map(|i| {
            if i / 16 == 0 {
                solid.clone()
            } else {
                air.clone()
            }
        })
        .collect();
    let m = sheet_of(4, 2, |i| &mips[i], &flags).expect("solid");
    assert!(
        m.iter().all(|&t| t == 15),
        "level 1 mip cells 0..8 reach voxel 15"
    );
    assert!(sheet_of(8, 1, |_| &air, &flags).is_none());
    let all_air = vec![air.clone(); 512];
    assert!(full_sheet_with_mat(&all_air, &flags).is_none());
}

/// Sheets over a window of `side` x `side` columns and `wz` chunks: in each column the
/// chunks at z 2 and 3 hold a seeded height per cell (some cells empty), the rest none.
fn window_sheets(side: i32, wz: i32) -> HashMap<ChunkCoord, Sheet> {
    let mut h = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        h
    };
    let mut sheets = HashMap::new();
    for y in 0..side {
        for x in 0..side {
            for z in [2, 3].into_iter().filter(|&z| z < wz) {
                let mut s: Sheet = Box::new([SHEET_NONE; SHEET_CELLS]);
                for t in s.iter_mut() {
                    let r = next();
                    if r % 5 != 0 {
                        *t = (r % 64) as u8;
                    }
                }
                sheets.insert(ChunkCoord([x - side / 2, y - side / 2, z]), s);
            }
        }
    }
    sheets
}

/// A column's tile holds each cell's top as the per-cell lookup finds it: the highest
/// chunk whose sheet tops the cell, `COLUMN_NONE` in a column with no sheet.
#[test]
fn a_tile_is_every_cells_top() {
    let sheets = window_sheets(4, 6);
    let mut texels = [0; SHEET_CELLS];
    for c in [[-2, -2], [0, 1], [1, 1], [7, 7]] {
        tile_of(&sheets, c, 0..6, &mut texels);
        for (i, &t) in texels.iter().enumerate() {
            assert_eq!(t, top_of(&sheets, c, i, 0..6), "column {c:?} cell {i}");
        }
    }
    tile_of(&sheets, [0, 0], 0..6, &mut texels);
    assert!(
        texels.iter().any(|&t| t >= 3 * 64),
        "chunk 3's sheet tops cells"
    );
    assert!(
        texels.iter().any(|&t| (2 * 64..3 * 64).contains(&t)),
        "chunk 2's shows under chunk 3's empty cells"
    );
    tile_of(&sheets, [7, 7], 0..6, &mut texels);
    assert!(texels.iter().all(|&t| t == COLUMN_NONE));
}

/// Over a seeded sequence of sheets set and removed, window moves (each leaving chunk's
/// sheet dropped, as the mirror drops it) and flushes, every window column's lowest top
/// equals the one read from the sheets at every step, and after each flush every window
/// column answers from its flushed tile.
#[test]
fn the_flushed_lowest_top_is_the_sheets_one() {
    let (tiles, wz) = ([4, 3], 4);
    let mut map = ColumnSheets::new(tiles);
    let mut min = [0, 0, 0];
    let mut h = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: u64| {
        h ^= h << 13;
        h ^= h >> 7;
        h ^= h << 17;
        (h % n) as i32
    };
    let size = [tiles[0], tiles[1], wz];
    let (mut flushes, mut cached) = (0, 0);
    for step in 0..1_000 {
        let op = next(10);
        match op {
            0..=4 => {
                let c = ChunkCoord([0, 1, 2].map(|a| min[a] + next(size[a] as u64)));
                let sheet = (next(4) != 0).then(|| {
                    let mut s: Sheet = Box::new([SHEET_NONE; SHEET_CELLS]);
                    let fill = next(4);
                    for t in s.iter_mut() {
                        if next(4) < fill {
                            *t = next(64) as u8;
                        }
                    }
                    s
                });
                map.put_sheet(c, sheet);
            }
            5 => {
                let c = ChunkCoord([0, 1, 2].map(|a| min[a] + next(size[a] as u64)));
                map.remove(c);
            }
            6 => {
                min[next(3) as usize] += next(3) - 1;
                let leaving: Vec<ChunkCoord> = map
                    .sheets
                    .keys()
                    .filter(|c| (0..3).any(|a| c.0[a] < min[a] || c.0[a] >= min[a] + size[a]))
                    .copied()
                    .collect();
                for c in leaving {
                    map.remove(c);
                }
            }
            _ => {
                map.flush_with(min, size, |_, _, _, _| {});
                flushes += 1;
            }
        }
        let z = min[2]..min[2] + wz;
        for y in min[1]..min[1] + tiles[1] {
            for x in min[0]..min[0] + tiles[0] {
                let col = [x, y];
                let held = map.held[map.slot(col)] == Some(col) && !map.dirty.contains(&col);
                cached += usize::from(held);
                assert_eq!(
                    map.lowest_top(col, z.clone()),
                    map.lowest_of(col, z.clone()),
                    "step {step}: column {col:?}"
                );
                if op >= 7 {
                    assert!(held, "step {step}: column {col:?} answers from its tile");
                }
            }
        }
    }
    assert!(flushes > 100, "{flushes} flushes");
    assert!(cached > 4_000, "{cached} answers from a flushed tile");
}

/// The streamed window's first flush computes every column's tile (the defaults' side is
/// 57 chunks); a tile costs at most a lookup per chunk of its column, not one per cell and
/// chunk (the per-cell lookup took 48 s of the outdoor start's first sync on lavapipe's
/// debug run): the lookups are counted, the wall time only printed.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test prints the tiles' wall time"
)]
fn the_first_flush_of_the_streamed_window_is_cheap() {
    let (side, wz) = (57, 57);
    let sheets = window_sheets(side, wz);
    let mut texels = [0; SHEET_CELLS];
    let mut topped = 0usize;
    let mut lookups = 0usize;
    let t = std::time::Instant::now();
    for y in 0..side {
        for x in 0..side {
            let get = |c: ChunkCoord| {
                lookups += 1;
                sheets.get(&c)
            };
            tile_by(get, [x - side / 2, y - side / 2], 0..wz, &mut texels);
            topped += texels.iter().filter(|&&v| v != COLUMN_NONE).count();
        }
    }
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let chunks = (side * side * wz) as usize;
    println!(
        "{} tiles in {ms:.1} ms, {topped} cells topped, {lookups} lookups of {chunks} chunks",
        side * side
    );
    assert!(topped > 0);
    assert!(
        lookups <= chunks,
        "the window's tiles took {lookups} lookups, over one per chunk ({chunks}; one per \
         cell and chunk would be {})",
        chunks * SHEET_CELLS
    );
}
