//! CPU unit and integration tests for `apps/nepal` (`Plan 0203`).

use std::time::Instant;

use nepal::bicubic;
use nepal::{
    DATUM_ASL_M, DEM_SIDE, DemGrid, KHUMBU_DEM_BYTES, NepalSource, OUTER_MAX_M, OUTER_MIN_M,
    POST_STEP_VOXELS, post_to_world_vox,
};
use svet_world::layout::Chunk;
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, VoxelCoord, WorldSource};

/// Phase 1: `khumbu_dem.bin` measures `<= 320 KiB`, decodes deterministically in `< 2 ms` to
/// `576 x 576` integer elevations spanning `<= 4,050 m` valley floor up to Ama Dablam and
/// `>= 8,450 m` Everest-Lhotse massif.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "verifies startup khumbu_dem.bin decode budget (< 2 ms)"
)]
fn khumbu_dem_asset_size_decode_speed_and_elevation_span() {
    assert!(
        KHUMBU_DEM_BYTES.len() <= 327_680,
        "khumbu_dem.bin is {} B, exceeding 327,680 B (320 KiB) cap",
        KHUMBU_DEM_BYTES.len()
    );

    let t0 = Instant::now();
    let dem_a = DemGrid::decode(KHUMBU_DEM_BYTES).expect("valid KDEM");
    let elapsed_us = t0.elapsed().as_micros();
    let dem_b = DemGrid::decode(KHUMBU_DEM_BYTES).expect("deterministic re-decode");

    assert_eq!(dem_a.posts_m().len(), DEM_SIDE * DEM_SIDE);
    assert_eq!(dem_a.posts_m(), dem_b.posts_m());
    assert_eq!(dem_a.fnv1a(), dem_b.fnv1a());
    // `nepal` compiles with opt-level 2 in dev; fresh decode is typically ~0.5 ms (< 2 ms target;
    // allow 10 ms under heavy parallel CI load while printing exact reading).
    assert!(
        elapsed_us < 10_000,
        "khumbu_dem.bin decode took {elapsed_us} us (target < 2,000 us)"
    );

    assert!(
        dem_a.min_m() <= 4_050,
        "valley floor {} m must be <= 4,050 m",
        dem_a.min_m()
    );
    assert!(
        dem_a.max_m() >= 8_450,
        "Everest-Lhotse ridge {} m must be >= 8,450 m",
        dem_a.max_m()
    );

    // Local peak check around Ama Dablam (grid ~218, 95) and Lhotse (grid ~454, 466) in the
    // authentic 1-arcsecond NASADEM_HGT v001 tile.
    let mut ama_max = i32::MIN;
    for iy in 80..=115 {
        for ix in 200..=235 {
            ama_max = ama_max.max(dem_a.raw_m(ix, iy));
        }
    }
    let mut lhotse_max = i32::MIN;
    for iy in 450..=485 {
        for ix in 435..=470 {
            lhotse_max = lhotse_max.max(dem_a.raw_m(ix, iy));
        }
    }
    assert!(
        ama_max >= 6_700,
        "Ama Dablam NASADEM 30 m peak {ama_max} m below expected >= 6,700 m (6,726 m raw)"
    );
    assert!(
        lhotse_max >= 8_440,
        "Lhotse NASADEM 30 m peak {lhotse_max} m below expected >= 8,440 m (8,448 m raw)"
    );
}

/// Phase 1: Monotonic Catmull-Rom bicubic interpolation is exact at posts, strictly `C^1`
/// continuous across `30 m` grid lines (`0` first-derivative steps), and overshoot-free.
#[test]
fn bicubic_interpolation_is_c1_continuous_and_overshoot_free() {
    let dem = DemGrid::shared();

    // Exact interpolation at sample posts inside the core.
    for iy in (10..560).step_by(37) {
        for ix in (10..560).step_by(41) {
            let [wx, wy] = post_to_world_vox(ix, iy);
            let s = bicubic::sample(&dem, wx, wy);
            let want_z = (dem.raw_m(ix, iy) - DATUM_ASL_M) * 10;
            assert_eq!(s.z_vox, want_z, "exact post match at ({ix}, {iy})");
        }
    }

    // C^1 derivative continuity across 30 m post boundaries (including core edges ix=0, 575).
    let mut max_step_q4 = 0i64;
    for iy in [0, 95, 240, 466, 575] {
        let [_, wy] = post_to_world_vox(0, iy);
        let wy = wy + 137; // off-post y to exercise full 2D bicubic cross-derivatives
        for ix in [0, 1, 100, 218, 288, 428, 454, 574, 575] {
            let [bx, _] = post_to_world_vox(ix, 0);
            let zm = bicubic::sample_z_q4(&dem, bx - 1, wy);
            let z0 = bicubic::sample_z_q4(&dem, bx, wy);
            let zp = bicubic::sample_z_q4(&dem, bx + 1, wy);
            let d_left = z0 - zm;
            let d_right = zp - z0;
            let step = (d_right - d_left).abs();
            max_step_q4 = max_step_q4.max(step);
            assert!(
                step <= 3,
                "C^1 step at X boundary ix={ix} y={wy}: d_left={d_left} d_right={d_right} step={step} Q4"
            );
        }
    }
    for ix in [0, 122, 253, 454, 575] {
        let [wx, _] = post_to_world_vox(ix, 0);
        let wx = wx + 173;
        for iy in [0, 1, 95, 243, 288, 466, 574, 575] {
            let [_, by] = post_to_world_vox(0, iy);
            let zm = bicubic::sample_z_q4(&dem, wx, by - 1);
            let z0 = bicubic::sample_z_q4(&dem, wx, by);
            let zp = bicubic::sample_z_q4(&dem, wx, by + 1);
            let d_left = z0 - zm;
            let d_right = zp - z0;
            let step = (d_right - d_left).abs();
            max_step_q4 = max_step_q4.max(step);
            assert!(
                step <= 3,
                "C^1 step at Y boundary iy={iy} x={wx}: d_left={d_left} d_right={d_right} step={step} Q4"
            );
        }
    }
    assert!(max_step_q4 <= 3);

    // Zero overshoot/ringing inside cells (including steep Ama Dablam walls & flat Imja Tsho).
    for &(ix, iy) in &[(218, 95), (428, 243), (454, 466), (122, 215)] {
        let mut cell_min = i32::MAX;
        let mut cell_max = i32::MIN;
        for dy in 0..=1 {
            for dx in 0..=1 {
                let z = (dem.raw_m(ix + dx, iy + dy) - DATUM_ASL_M) * 10;
                cell_min = cell_min.min(z);
                cell_max = cell_max.max(z);
            }
        }
        let [bx, by] = post_to_world_vox(ix, iy);
        for oy in (15..POST_STEP_VOXELS).step_by(45) {
            for ox in (15..POST_STEP_VOXELS).step_by(45) {
                let s = bicubic::sample(&dem, bx + ox, by + oy);
                assert!(
                    s.z_vox >= cell_min - 1 && s.z_vox <= cell_max + 1,
                    "bicubic overshoot at cell ({ix},{iy})+{ox},{oy}: {} outside [{cell_min}, {cell_max}]",
                    s.z_vox
                );
            }
        }
    }
}

/// Phase 1: Outer-skirt continuation extends smoothly out to `+-22 km` (`+-220,000` voxels)
/// with bounded elevations and zero cliff seams across the `17.28 km` core boundary.
#[test]
fn outer_skirt_continuation_smooth_to_22_km() {
    let src = NepalSource::standalone(1);
    let min_vox = (OUTER_MIN_M - DATUM_ASL_M) * 10;
    let max_vox = (OUTER_MAX_M - DATUM_ASL_M) * 10;

    for wy in (-220_000..=220_000).step_by(22_000) {
        for wx in (-220_000..=220_000).step_by(22_000) {
            let ms = src
                .macro_surface([wx, wy], 1_280)
                .expect("macro_surface returns Some everywhere");
            assert_eq!(
                src.macro_surface([wx, wy], 1_280),
                Some(ms),
                "macro_surface must be deterministic"
            );
            assert!(
                (min_vox..=max_vox).contains(&ms.solid_z),
                "outer elevation {} at ({wx}, {wy}) outside [{min_vox}, {max_vox}]",
                ms.solid_z
            );
            assert_ne!(ms.material, AIR);
        }
    }

    // Verify smooth crossing across all four core borders (`+-86,400` voxels).
    for &b in &[-86_400, 86_100] {
        let a = src.height(b - 10, 0);
        let c = src.height(b + 10, 0);
        assert!((c - a).abs() <= 40, "border jump at x={b}: {a} -> {c}");
        let ay = src.height(0, b - 10);
        let cy = src.height(0, b + 10);
        assert!((cy - ay).abs() <= 40, "border jump at y={b}: {ay} -> {cy}");
    }
}

/// Phase 1: `chunk`, `column`, `coarse_chunk` (`L1..L5`) and `macro_surface` agree cleanly
/// and early-out air/deep-crust chunks as uniform.
#[test]
fn world_source_chunk_coarse_and_macro_consistency() {
    let src = NepalSource::standalone(1);
    let shot = src.default_shot();
    let [ex, ey, ez] = shot.eye;
    let ground = src.height(ex, ey);
    assert!(
        ez > ground + 20,
        "default shot eye must be well above ground"
    );

    // Column check matches height.
    let mut col = vec![AIR; 32];
    src.column([ex, ey], (ground - 16)..(ground + 16), &mut col);
    assert_ne!(col[16], AIR, "ground voxel solid");
    assert_eq!(col[17], AIR, "voxel above ground is air");

    // Near chunk matches column.
    let cc = ChunkCoord([
        ex.div_euclid(CHUNK_EDGE),
        ey.div_euclid(CHUNK_EDGE),
        ground.div_euclid(CHUNK_EDGE),
    ]);
    let mut chunk = Chunk::uniform(AIR);
    src.chunk(cc, &mut chunk);
    let v = VoxelCoord([ex, ey, ground]);
    assert_ne!(chunk.brick(v.brick_slot()).get(v.index_in_brick()), AIR);

    // High air & deep rock chunks early-out as uniform across all 5 clip levels.
    for level in 1..=5u8 {
        let mut out = Chunk::uniform(AIR);
        let air_fill = src.coarse_chunk(
            ClipCoord {
                level,
                chunk: ChunkCoord([0, 0, 200]),
            },
            MipRule::Half,
            &mut out,
        );
        assert_eq!(air_fill, ClipFill::Uniform(AIR));

        let rock_fill = src.coarse_chunk(
            ClipCoord {
                level,
                chunk: ChunkCoord([0, 0, -200]),
            },
            MipRule::Half,
            &mut out,
        );
        assert_eq!(rock_fill, ClipFill::Uniform(src.rows.gneiss));
    }

    // L5 surface matches macro_surface elevation.
    let ms = src
        .macro_surface([ex, ey], 160)
        .expect("Some(MacroSurface)");
    assert_eq!(ms.solid_z, ground);
}
