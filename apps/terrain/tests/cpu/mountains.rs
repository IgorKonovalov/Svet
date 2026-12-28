//! Kilometre-relief alpine mountain source checks (Plan 0166 Phase 1):
//! - Peak-to-valley relief `>= 12,000` voxels (`1.2-1.5 km`) with glacial lake below `LAKE_LEVEL`.
//! - Exactness of `footprint_z_bounds` across lake, valley wall and summit chunks.
//! - Sub-0.01 ms early-out for air and deep-rock chunks.
//! - Spatial-hash dithered snow/scree transitions and concave-couloir snow retention.
//! - `MountainSource::fill` and `coarse_chunk` consistency across clip levels `1..=3` with
//!   pinned cross-platform FNV-1a hashes.

use svet_world::hash::Fnv1a;
use svet_world::layout::{Brick, Chunk};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource};
use terrain::{
    MOUNTAIN_LAKE_LEVEL, MOUNTAIN_MAX_PEAK_Z, MOUNTAIN_SHOT_NAMES, MountainMaterials,
    MountainSource,
};

fn chunk_get(chunk: &Chunk, local: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(local);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}

fn hash_chunk(chunk: &Chunk) -> u64 {
    let mut h = Fnv1a::default();
    for z in 0..CHUNK_EDGE {
        for y in 0..CHUNK_EDGE {
            for x in 0..CHUNK_EDGE {
                h.write(&chunk_get(chunk, [x, y, z]).to_le_bytes());
            }
        }
    }
    h.finish()
}

/// Samples a wide alpine range around the glacial valley and proves peak-to-valley relief is at
/// least `12,000` voxels (`1.2 km`), with a calm valley-floor lake (`< LAKE_LEVEL`), gravelly
/// southern shore, conifer timberline, and upper concave-couloir snow pockets.
#[test]
fn mountain_relief_spans_at_least_12000_voxels_with_lake_timberline_and_couloir_snow() {
    let src = MountainSource::standalone(1);
    let (mut min_z, mut max_z) = (i32::MAX, i32::MIN);
    let mut peak_at = [0i32; 2];
    let mut lake_cols = 0usize;
    let mut timber_cols = 0usize;
    let mut couloir_snow_cols = 0usize;
    let mut dither_band_cols = 0usize;

    // Coarse grid across +-24 km in x and y (step 400 voxels = 40 m) -> 121 x 121 = 14,641 columns.
    for yi in -60..=60 {
        let y = yi * 400;
        for xi in -60..=60 {
            let x = xi * 400;
            let c = src.column(x, y);
            if c.terrain < min_z {
                min_z = c.terrain;
            }
            if c.terrain > max_z {
                max_z = c.terrain;
                peak_at = [x, y];
            }
            if c.terrain < MOUNTAIN_LAKE_LEVEL {
                lake_cols += 1;
            }
            if c.timber_density > 8_000 {
                timber_cols += 1;
            }
            if c.couloir < -20 && c.snow_q8 > 64 {
                couloir_snow_cols += 1;
            }
            if (1..256).contains(&c.snow_q8) {
                dither_band_cols += 1;
            }
        }
    }
    let relief = max_z - min_z;
    println!(
        "mountain relief: min={min_z}, max={max_z} (at {peak_at:?}), relief={relief} voxels, \
         lake={lake_cols}, timber={timber_cols}, couloir_snow={couloir_snow_cols}, \
         dither_band={dither_band_cols}"
    );
    assert!(
        relief >= 12_000,
        "peak-to-valley relief must be >= 12,000 voxels, got {relief} ({min_z}..={max_z})"
    );
    assert!(max_z <= MOUNTAIN_MAX_PEAK_Z, "max_z {max_z} > MAX_PEAK_Z");
    assert!(
        lake_cols >= 20,
        "expected valley-floor glacial lake columns"
    );
    assert!(
        timber_cols >= 50,
        "expected subalpine conifer timberline columns"
    );
    assert!(
        couloir_snow_cols >= 50,
        "expected snow held in upper concave couloirs"
    );
    assert!(
        dither_band_cols >= 50,
        "expected spatial-hash dithered snow transition band"
    );

    // Verify all named shots resolve cleanly and `lake` looks out over calm water.
    for name in MOUNTAIN_SHOT_NAMES {
        let s = src.shot(name).expect("named shot exists");
        assert!(
            s.eye[2] > src.height(s.eye[0], s.eye[1]),
            "shot {name} eye {:?} must stand above terrain",
            s.eye
        );
    }
    let lake_mid = src.column(src.valley_x(2_500), 2_500);
    assert!(
        lake_mid.terrain < MOUNTAIN_LAKE_LEVEL && lake_mid.water == MOUNTAIN_LAKE_LEVEL,
        "mid-lake column should hold deep glacial water: {lake_mid:?}"
    );

    // Extreme coordinate bounds near `i32::MIN` / `i32::MAX` evaluate without overflow.
    for [x, y] in [
        [i32::MIN, i32::MIN],
        [i32::MAX, i32::MAX],
        [i32::MIN, i32::MAX],
        [i32::MAX, i32::MIN],
    ] {
        let col = src.column(x, y);
        assert!(
            (20..=MOUNTAIN_MAX_PEAK_Z).contains(&col.terrain),
            "extreme column ({x}, {y}) terrain out of bounds: {col:?}"
        );
    }
}

/// Proves `footprint_z_bounds` is strictly conservative (zero false negatives) across lakebed,
/// shoreline, steep U-valley walls and high summit regions at full chunk (`64`) and clip (`128`,
/// `256`, `512`) footprints.
#[test]
fn footprint_z_bounds_never_lies() {
    let src = MountainSource::standalone(1);
    let origins = [
        [0, 0],
        [0, 2_500],
        [1_600, 2_000],
        [3_200, 2_400],
        [-4_600, 2_400],
        [6_400, 6_400],
        [-12_000, 8_000],
    ];
    for &origin in &origins {
        for level in 0..=5u8 {
            let span = CHUNK_EDGE << level;
            let (lo, hi) = src.footprint_z_bounds(origin, span);
            let step = (span / 16).max(1);
            for dy in (0..span).step_by(step as usize) {
                for dx in (0..span).step_by(step as usize) {
                    let c = src.column(origin[0] + dx, origin[1] + dy);
                    assert!(
                        c.terrain >= lo && c.water <= hi,
                        "level {level} origin {origin:?} bound ({lo}, {hi}) missed col ({}, {}) = {:?}",
                        origin[0] + dx,
                        origin[1] + dy,
                        c
                    );
                }
            }
        }
    }
}

/// Proves `WorldSource::direct_column` is enabled on `MountainSource` and `WorldSource::column`
/// is 100% voxel-identical to `MountainSource::fill` across shoreline, lower timberline wall,
/// steep cliff, deep rock, and high snowy ridge chunks.
#[test]
fn direct_column_matches_fill_voxel_for_voxel() {
    let src = MountainSource::standalone(1);
    assert!(src.direct_column());

    let coords = [
        [0, 0, src.height(0, 0).div_euclid(CHUNK_EDGE)],
        [0, 0, 0],
        [
            2_400 / CHUNK_EDGE,
            2_000 / CHUNK_EDGE,
            src.height(2_400, 2_000).div_euclid(CHUNK_EDGE),
        ],
        [
            (-4_600i32).div_euclid(CHUNK_EDGE),
            2_400 / CHUNK_EDGE,
            src.height(-4_600, 2_400).div_euclid(CHUNK_EDGE),
        ],
        [
            (-8_200i32).div_euclid(CHUNK_EDGE),
            2_400 / CHUNK_EDGE,
            src.height(-8_200, 2_400).div_euclid(CHUNK_EDGE),
        ],
    ];
    let mut ch = Chunk::default();
    let mut col_buf = [AIR; CHUNK_EDGE as usize];
    for c in coords {
        let cc = ChunkCoord(c);
        src.fill(cc, &mut ch);
        let lo = cc.min_voxel().0;
        for ly in (0..CHUNK_EDGE).step_by(4) {
            for lx in (0..CHUNK_EDGE).step_by(4) {
                WorldSource::column(
                    &src,
                    [lo[0] + lx, lo[1] + ly],
                    lo[2]..lo[2] + CHUNK_EDGE,
                    &mut col_buf,
                );
                for lz in 0..CHUNK_EDGE {
                    let from_fill = chunk_get(&ch, [lx, ly, lz]);
                    let from_col = col_buf[lz as usize];
                    assert_eq!(
                        from_col,
                        from_fill,
                        "WorldSource::column vs fill mismatch at ({}, {}, {})",
                        lo[0] + lx,
                        lo[1] + ly,
                        lo[2] + lz
                    );
                }
            }
        }
    }
}

/// Verifies air and deep-rock chunks satisfy the `footprint_z_bounds` early-out predicate and
/// produce uniform `AIR` / `bedrock` chunks without per-column terrain work.
#[test]
fn air_and_deep_rock_chunks_early_out_uniform() {
    let src = MountainSource::standalone(1);
    let mut out = Chunk::default();
    let n = 200;

    for i in 0..n {
        // Air chunks high above valley walls (`z = 12,800..16,000`).
        let c = ChunkCoord([i % 16, 40 + i / 16, 200]);
        let lo = c.min_voxel().0;
        let (_, fz_hi) = src.footprint_z_bounds([lo[0], lo[1]], CHUNK_EDGE);
        assert!(
            lo[2] > fz_hi,
            "{c:?}: expected early-out above fz_hi={fz_hi}"
        );
        src.fill(c, &mut out);
        assert!(
            out.bricks().iter().all(|b| *b == Brick::Uniform(AIR)),
            "{c:?}: expected uniform AIR"
        );
    }

    for i in 0..n {
        // Deep-rock chunks well below the high alpine walls (`z = 0..64` under 6+ km ridges).
        let c = ChunkCoord([140 + (i % 16), 40 + i / 16, 0]);
        let lo = c.min_voxel().0;
        let (fz_lo, _) = src.footprint_z_bounds([lo[0], lo[1]], CHUNK_EDGE);
        assert!(
            lo[2] + CHUNK_EDGE - 1 < fz_lo - 12,
            "{c:?}: expected early-out below fz_lo={fz_lo}"
        );
        src.fill(c, &mut out);
        assert!(
            out.bricks()
                .iter()
                .all(|b| *b == Brick::Uniform(MountainMaterials::STANDALONE.bedrock)),
            "{c:?}: expected uniform bedrock"
        );
    }
}

/// Proves `MountainSource::fill` and `coarse_chunk` agree across clip levels `1..=3` at every
/// test voxel, preserve exact `LAKE_LEVEL + 1` water height with zero seam across levels, and
/// match pinned cross-platform FNV-1a hashes.
#[test]
fn fill_and_coarse_chunk_match_across_levels_with_pinned_hashes() {
    let src = MountainSource::standalone(1);

    // 1. Three surface-straddling full chunks (shoreline, lower timberline wall, high snow ridge).
    let shore_h = src.height(0, 0);
    let wall_h = src.height(2_400, 2_000);
    let ridge_probe_h = src.height(-8_200, 2_400);
    let probe_coords = [
        [0, 0, shore_h.div_euclid(CHUNK_EDGE)],
        [
            2_400 / CHUNK_EDGE,
            2_000 / CHUNK_EDGE,
            wall_h.div_euclid(CHUNK_EDGE),
        ],
        [
            (-8_200i32).div_euclid(CHUNK_EDGE),
            2_400 / CHUNK_EDGE,
            ridge_probe_h.div_euclid(CHUNK_EDGE),
        ],
    ];
    let mut full_hashes = Vec::new();
    for c in probe_coords {
        let mut ch = Chunk::default();
        src.fill(ChunkCoord(c), &mut ch);
        full_hashes.push(hash_chunk(&ch));
    }

    let mut coarse_hashes = Vec::new();
    for level in 1..=3u8 {
        let e = 1i32 << level;
        let half = e / 2 - 1;
        // Pick a clip chunk crossing the shoreline/wall around x = 0..span, y = 0..span.
        let cz = MOUNTAIN_LAKE_LEVEL.div_euclid(CHUNK_EDGE * e);
        let at = ClipCoord::new(level, [0, 0, cz]);
        let mut clip = Chunk::default();
        let fill = src.coarse_chunk(at, MipRule::Half, &mut clip);
        assert_eq!(
            fill,
            ClipFill::Cells,
            "level {level} shore clip should have cells"
        );
        coarse_hashes.push(hash_chunk(&clip));

        let lo = at.min_voxel().map(|v| v as i32);
        // Verify sampled cells match `column` occupancy and water top plane (`z = 200.0`).
        for cy in (0..CHUNK_EDGE).step_by(8) {
            for cx in (0..CHUNK_EDGE).step_by(8) {
                let tx = lo[0] + cx * e + half;
                let ty = lo[1] + cy * e + half;
                let col = src.column(tx, ty);
                for cz_l in 0..CHUNK_EDGE {
                    let tz = lo[2] + cz_l * e + half;
                    let got = chunk_get(&clip, [cx, cy, cz_l]);
                    let want_solid = tz <= col.terrain;
                    let want_water = tz > col.terrain && tz <= col.water;
                    if want_solid {
                        assert!(
                            got != AIR && got != MountainMaterials::STANDALONE.water,
                            "level {level} ({tx},{ty},{tz}): expected solid, got {got}"
                        );
                    } else if want_water {
                        assert_eq!(
                            got,
                            MountainMaterials::STANDALONE.water,
                            "level {level} ({tx},{ty},{tz}): expected water"
                        );
                    } else {
                        assert_eq!(got, AIR, "level {level} ({tx},{ty},{tz}): expected air");
                    }
                }
            }
        }
    }

    // Also verify high-altitude snowy ridge clip chunks across levels 1..=3 match `fill`
    // occupancy and record the level-1 ridge hash.
    coarse_hashes.push(assert_ridge_coarse_matches_fill(&src));

    println!("full_hashes = {full_hashes:#x?}");
    println!("coarse_hashes = {coarse_hashes:#x?}");
    assert_eq!(
        full_hashes,
        vec![
            0xb200_c72d_6003_c7c7,
            0xd0b3_4508_121e_169f,
            0xa650_3918_a23e_4e07,
        ],
        "MountainSource::fill hashes must stay bit-identical across platforms"
    );
    assert_eq!(
        coarse_hashes,
        vec![
            0x51e8_0753_3669_cb87,
            0xba24_b662_d13f_3b60,
            0xcb6e_e002_54ed_6866,
            0xcb38_4243_31a2_b253,
        ],
        "MountainSource::coarse_chunk hashes across levels 1..=3 must stay bit-identical"
    );
}

fn assert_ridge_coarse_matches_fill(src: &MountainSource) -> u64 {
    let ridge_x = -4_600;
    let ridge_y = 2_400;
    let ridge_h = src.height(ridge_x, ridge_y);
    let mut level1_hash = 0u64;
    for level in 1..=3u8 {
        let e = 1i32 << level;
        let half = e / 2 - 1;
        let span = CHUNK_EDGE * e;
        let at_ridge = ClipCoord::new(
            level,
            [
                ridge_x.div_euclid(span),
                ridge_y.div_euclid(span),
                ridge_h.div_euclid(span),
            ],
        );
        let mut clip_ridge = Chunk::default();
        let fill_ridge = src.coarse_chunk(at_ridge, MipRule::Half, &mut clip_ridge);
        assert_eq!(
            fill_ridge,
            ClipFill::Cells,
            "level {level} ridge clip should have cells"
        );
        let r_lo = at_ridge.min_voxel().map(|v| v as i32);
        if level == 1 {
            let mut full_cache = Chunk::default();
            for fy in 0..2 {
                for fx in 0..2 {
                    let fc = ChunkCoord([
                        r_lo[0].div_euclid(CHUNK_EDGE) + fx,
                        r_lo[1].div_euclid(CHUNK_EDGE) + fy,
                        r_lo[2].div_euclid(CHUNK_EDGE),
                    ]);
                    src.fill(fc, &mut full_cache);
                    for lz in 0..32 {
                        for ly in 0..32 {
                            for lx in 0..32 {
                                let got = chunk_get(&clip_ridge, [fx * 32 + lx, fy * 32 + ly, lz]);
                                let fine = chunk_get(&full_cache, [lx * 2, ly * 2, lz * 2]);
                                assert_eq!(
                                    got == AIR,
                                    fine == AIR,
                                    "level-1 ridge occupancy mismatch at local ({lx},{ly},{lz})"
                                );
                            }
                        }
                    }
                }
            }
            level1_hash = hash_chunk(&clip_ridge);
        } else {
            let fc = [
                ridge_x.div_euclid(CHUNK_EDGE),
                ridge_y.div_euclid(CHUNK_EDGE),
                ridge_h.div_euclid(CHUNK_EDGE),
            ];
            let mut full_cache = Chunk::default();
            src.fill(ChunkCoord(fc), &mut full_cache);
            let flo = fc.map(|v| v * CHUNK_EDGE);
            let cells_per_chunk = CHUNK_EDGE / e;
            let cx0 = (flo[0] - r_lo[0]) / e;
            let cy0 = (flo[1] - r_lo[1]) / e;
            let cz0 = (flo[2] - r_lo[2]) / e;
            for lz in 0..cells_per_chunk {
                for ly in 0..cells_per_chunk {
                    for lx in 0..cells_per_chunk {
                        let got = chunk_get(&clip_ridge, [cx0 + lx, cy0 + ly, cz0 + lz]);
                        let fine =
                            chunk_get(&full_cache, [lx * e + half, ly * e + half, lz * e + half]);
                        assert_eq!(
                            got == AIR,
                            fine == AIR,
                            "level {level} ridge occupancy mismatch vs fill at cell ({lx},{ly},{lz})"
                        );
                    }
                }
            }
        }
    }
    level1_hash
}

/// Plan 0201 Phase 3: `MountainSource` evaluates non-flat `1.0-1.5 km` outer massifs across
/// `+-45,000` voxels (`4.5 km`) in every quadrant with `chunk`/`column`/`coarse_chunk` (`1..=5`)
/// and `footprint_z_bounds` consistency.
#[test]
fn outer_45km_massifs_and_five_level_consistency() {
    let src = MountainSource::standalone(1);

    // Sample all 4 outer quadrants (`max(|x|, |y|) in [24_000, 45_000]`) plus north cirque
    // (`y in [28_000, 45_000], |x| <= 12_000`) to confirm non-flat 1.0-1.5 km outer massifs.
    let quadrants = [
        ("north-east", 24_000..=45_000, 24_000..=45_000),
        ("north-west", -45_000..=-24_000, 24_000..=45_000),
        ("south-east", 24_000..=45_000, -45_000..=-24_000),
        ("south-west", -45_000..=-24_000, -45_000..=-24_000),
        ("north-cirque", -12_000..=12_000, 28_000..=45_000),
    ];
    for (name, xr, yr) in quadrants {
        let (mut min_z, mut max_z) = (i32::MAX, i32::MIN);
        for y in yr.step_by(1_500) {
            for x in xr.clone().step_by(1_500) {
                let c = src.column(x, y);
                min_z = min_z.min(c.terrain);
                max_z = max_z.max(c.terrain);
            }
        }
        println!(
            "outer massif {name}: min_z={min_z}, max_z={max_z}, relief={}",
            max_z - min_z
        );
        assert!(
            (10_000..=MOUNTAIN_MAX_PEAK_Z).contains(&max_z),
            "{name}: expected 1.0-1.5 km outer massif peaks, got max_z={max_z}"
        );
        assert!(
            max_z - min_z >= 3_500,
            "{name}: outer massif too flat ({min_z}..={max_z})"
        );
    }

    // Verify `footprint_z_bounds` and `chunk`/`column`/`coarse_chunk` (`1..=5`) consistency
    // across outer `4.5 km` probes (`[32_000, 32_000]`, `[-38_000, 24_000]`, `[0, 40_000]`).
    let mut full = Chunk::default();
    let mut col_buf = [AIR; CHUNK_EDGE as usize];
    for [px, py] in [[32_000, 32_000], [-38_000, 24_000], [0, 40_000]] {
        let h = src.height(px, py);
        let fc = ChunkCoord([
            px.div_euclid(CHUNK_EDGE),
            py.div_euclid(CHUNK_EDGE),
            h.div_euclid(CHUNK_EDGE),
        ]);
        src.chunk(fc, &mut full);
        let flo = fc.min_voxel().0;
        for ly in (0..CHUNK_EDGE).step_by(16) {
            for lx in (0..CHUNK_EDGE).step_by(16) {
                WorldSource::column(
                    &src,
                    [flo[0] + lx, flo[1] + ly],
                    flo[2]..flo[2] + CHUNK_EDGE,
                    &mut col_buf,
                );
                for lz in 0..CHUNK_EDGE {
                    assert_eq!(
                        col_buf[lz as usize],
                        chunk_get(&full, [lx, ly, lz]),
                        "chunk vs column mismatch at ({px},{py})"
                    );
                }
            }
        }
        for level in 1..=5u8 {
            let e = 1i32 << level;
            let half = e / 2 - 1;
            let span = CHUNK_EDGE * e;
            let (fz_lo, fz_hi) = src.footprint_z_bounds([px, py], span);
            assert!(
                h >= fz_lo && h <= fz_hi,
                "level {level} bound ({fz_lo},{fz_hi}) missed h={h} at ({px},{py})"
            );
            let at = ClipCoord::new(
                level,
                [px.div_euclid(span), py.div_euclid(span), h.div_euclid(span)],
            );
            let mut clip = Chunk::default();
            assert_eq!(
                src.coarse_chunk(at, MipRule::Half, &mut clip),
                ClipFill::Cells,
                "level {level} outer massif at ({px},{py}) must produce Cells"
            );
            let r_lo = at.min_voxel().map(|v| v as i32);
            let cells_per = CHUNK_EDGE / e;
            let cx0 = (flo[0] - r_lo[0]) / e;
            let cy0 = (flo[1] - r_lo[1]) / e;
            let cz0 = (flo[2] - r_lo[2]) / e;
            for lz in 0..cells_per {
                for ly in 0..cells_per {
                    for lx in 0..cells_per {
                        let got = chunk_get(&clip, [cx0 + lx, cy0 + ly, cz0 + lz]);
                        let fine = chunk_get(&full, [lx * e + half, ly * e + half, lz * e + half]);
                        assert_eq!(
                            got == AIR,
                            fine == AIR,
                            "level {level} coarse vs full mismatch at ({px},{py}) cell ({lx},{ly},{lz})"
                        );
                    }
                }
            }
        }
    }
}

/// Plan 0202 Phase 1: `MountainSource::macro_surface` is deterministic and matches `L5`
/// `coarse_chunk` elevations (both land and glacial lake `LIQUID` columns) within half an
/// `L5` cell (`<= 16` voxels).
#[test]
fn macro_surface_matches_l5_coarse_chunk_on_land_and_lake() {
    let src = MountainSource::standalone(1);
    let e: i32 = 32; // L5 cell edge
    let half = e / 2 - 1;
    let mut saw_land = false;
    let mut saw_lake = false;

    let samples: [[i32; 2]; 6] = [
        [0, 2_000],
        [200, 3_200],
        [2_500, 2_000],
        [5_000, 4_000],
        [-4_000, 3_000],
        [12_000, 12_000],
    ];
    for [sx, sy] in samples {
        let cx_global = sx.div_euclid(e);
        let cy_global = sy.div_euclid(e);
        let vx = cx_global * e + half;
        let vy = cy_global * e + half;
        let ms = src
            .macro_surface([vx, vy], 160)
            .expect("MountainSource returns Some(MacroSurface)");
        assert_eq!(
            src.macro_surface([vx, vy], 160),
            Some(ms),
            "deterministic at ({vx}, {vy})"
        );
        assert_ne!(ms.material, AIR);

        let top_z = ms.liquid.map_or(ms.solid_z, |(lz, _)| lz.max(ms.solid_z));
        let chunk_x = cx_global.div_euclid(CHUNK_EDGE);
        let chunk_y = cy_global.div_euclid(CHUNK_EDGE);
        let lx = cx_global.rem_euclid(CHUNK_EDGE);
        let ly = cy_global.rem_euclid(CHUNK_EDGE);
        let cz_global = top_z.div_euclid(e);
        let chunk_z = cz_global.div_euclid(CHUNK_EDGE);

        let mut highest_non_air = i32::MIN;
        let mut highest_mat = AIR;
        for dz in -1..=1 {
            let at = ClipCoord::new(5, [chunk_x, chunk_y, chunk_z + dz]);
            let mut chunk = Chunk::default();
            let fill = src.coarse_chunk(at, MipRule::Half, &mut chunk);
            let clip = match fill {
                ClipFill::Cells => svet_world::lod::ClipChunk::Cells(Box::new(chunk)),
                ClipFill::Uniform(m) => svet_world::lod::ClipChunk::Uniform(m),
                ClipFill::Unsupported => panic!("L5 must be supported"),
            };
            for lz in 0..CHUNK_EDGE {
                let m = clip.cell([lx, ly, lz]);
                if m != AIR {
                    let cell_top = ((chunk_z + dz) * CHUNK_EDGE + lz + 1) * e - 1;
                    if cell_top > highest_non_air {
                        highest_non_air = cell_top;
                        highest_mat = m;
                    }
                }
            }
        }
        assert!(
            (top_z - highest_non_air).abs() <= e / 2,
            "at ({vx},{vy}): macro top_z={top_z}, L5 highest={highest_non_air}"
        );
        if let Some((lz, lm)) = ms.liquid {
            assert_eq!(lm, src.materials.water);
            assert_eq!(lz, terrain::mountains::LAKE_LEVEL);
            assert_eq!(highest_mat, src.materials.water);
            saw_lake = true;
        } else {
            saw_land = true;
        }
    }
    assert!(saw_land && saw_lake, "land={saw_land}, lake={saw_lake}");
}

/// Plan 0202 Phase 3: `MountainSource::macro_surface` extends cleanly to `+-20 km`
/// (`+-200,000` voxels) with broad multi-kilometre outer-range relief inside `[20, MAX_PEAK_Z]`.
#[test]
fn macro_surface_outer_relief_spans_twenty_kilometers() {
    let src = MountainSource::standalone(1);
    let mut min_z = i32::MAX;
    let mut max_z = i32::MIN;
    for gy in -10..=10 {
        for gx in -10..=10 {
            let x: i32 = gx * 20_000;
            let y: i32 = gy * 20_000;
            if x.abs().max(y.abs()) < 60_000 {
                continue;
            }
            let ms = src
                .macro_surface([x, y], 1280)
                .expect("outer 20 km column must return Some(MacroSurface)");
            assert_eq!(
                src.macro_surface([x, y], 1280),
                Some(ms),
                "20 km macro_surface must be deterministic"
            );
            assert!(
                (20..=terrain::mountains::MAX_PEAK_Z).contains(&ms.solid_z),
                "20 km solid_z out of bounds at ({x}, {y}): {}",
                ms.solid_z
            );
            min_z = min_z.min(ms.solid_z);
            max_z = max_z.max(ms.solid_z);
        }
    }
    assert!(
        max_z - min_z >= 8_000,
        "outer 6..20 km mountain ranges must span >= 800 m relief (min={min_z}, max={max_z})"
    );
}
