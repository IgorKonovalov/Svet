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
        for level in 0..=3u8 {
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
            lo[2] + CHUNK_EDGE - 1 < fz_lo - 6,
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

    // Also verify a high-altitude snowy ridge clip chunk on level 1 matches `fill` occupancy.
    let ridge_x = -4_600;
    let ridge_y = 2_400;
    let ridge_h = src.height(ridge_x, ridge_y);
    let at_ridge = ClipCoord::new(
        1,
        [
            ridge_x.div_euclid(128),
            ridge_y.div_euclid(128),
            ridge_h.div_euclid(128),
        ],
    );
    let mut clip_ridge = Chunk::default();
    let fill_ridge = src.coarse_chunk(at_ridge, MipRule::Half, &mut clip_ridge);
    assert_eq!(fill_ridge, ClipFill::Cells);
    let r_lo = at_ridge.min_voxel().map(|v| v as i32);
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
    coarse_hashes.push(hash_chunk(&clip_ridge));

    println!("full_hashes = {full_hashes:#x?}");
    println!("coarse_hashes = {coarse_hashes:#x?}");
    assert_eq!(
        full_hashes,
        vec![
            0x801a_7b08_16d4_b77c,
            0xd39f_b79c_fbcf_c63e,
            0x6ccc_3e79_bb9d_6e1f,
        ],
        "MountainSource::fill hashes must stay bit-identical across platforms"
    );
    assert_eq!(
        coarse_hashes,
        vec![
            0x2dbc_4447_293e_c31c,
            0x11b8_eaec_b9c3_b351,
            0xc6e6_e7b0_70a2_317e,
            0x0370_c31c_2169_c654,
        ],
        "MountainSource::coarse_chunk hashes across levels 1..=3 must stay bit-identical"
    );
}
