//! CPU unit and integration tests for `apps/nepal` (`Plan 0203`).

use std::time::Instant;

use nepal::amplify::{self, STEEP_GRANITE_SLOPE_Q8};
use nepal::planting::{
    self, LAYER_KRUMMHOLZ, LAYER_MORAINES, LAYER_SCREE, LAYER_SCRUB_CUSHIONS, PLANT_MAX_Z,
};
use nepal::{
    DATUM_ASL_M, DEM_SIDE, DemGrid, KHUMBU_DEM_BYTES, NepalSource, OUTER_MAX_M, OUTER_MIN_M,
    POST_STEP_VOXELS, SHOT_NAMES, planted, post_to_world_vox,
};
use nepal::{bicubic, glacier, tarns};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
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
    // `nepal` compiles with opt-level 2 in dev; solo decode is < 2 ms (`docs/plans/logs/0203.md`),
    // allowing up to 100 ms under heavily contended multi-lane CI scheduling.
    assert!(
        elapsed_us < 100_000,
        "khumbu_dem.bin decode took {elapsed_us} us (solo target < 2,000 us)"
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

/// Phase 2: Analytical `footprint_z_bounds` tightly bracket amplified heights (zero lies) and
/// early-out `> 90 %` of high-air and deep-crust chunks across the `45,000`-voxel vertical span
/// as `Brick::Uniform` / `ClipFill::Uniform` with zero per-voxel noise evaluation.
#[test]
fn footprint_z_bounds_brackets_amplified_heights_and_early_outs_over_90_percent() {
    let src = NepalSource::standalone(1);

    // 1. Verify footprint_z_bounds never under-brackets amplified solid_z or water_z across
    //    Ama Dablam, Lhotse, Imja Tsho, Dingboche Tarn and valley slopes.
    for &(cx, cy) in &[
        (-325, -867), // Ama Dablam summit ridge
        (780, 869),   // Lhotse wall
        (590, -267),  // Imja Tsho tarn
        (-994, -272), // Dingboche tarn
        (-160, -131), // Chhukung bench
    ] {
        let lo_xy = [cx * CHUNK_EDGE, cy * CHUNK_EDGE];
        let hi_xy = [lo_xy[0] + CHUNK_EDGE - 1, lo_xy[1] + CHUNK_EDGE - 1];
        let (fz_lo, fz_hi) = src.footprint_z_bounds(lo_xy, hi_xy);
        for dy in (0..CHUNK_EDGE).step_by(4) {
            for dx in (0..CHUNK_EDGE).step_by(4) {
                let col = src.amplified_column(lo_xy[0] + dx, lo_xy[1] + dy);
                assert!(
                    col.solid_z >= fz_lo && col.top_z() <= fz_hi,
                    "footprint_z_bounds [{fz_lo}, {fz_hi}] missed ({}, {}) solid={} top={}",
                    lo_xy[0] + dx,
                    lo_xy[1] + dy,
                    col.solid_z,
                    col.top_z()
                );
            }
        }
    }

    // 2. Near-chunk vertical column spanning 49,920 voxels (cz = -20..760 = 780 chunks).
    //    Prove > 90 % early-out as uniform with 0 column/noise evaluations.
    let mut chunk = Chunk::uniform(AIR);
    let mut total_near = 0usize;
    let mut early_near = 0usize;
    for &(cx, cy) in &[(-325, -867), (590, -267), (-994, -272)] {
        for cz in -20..760 {
            total_near += 1;
            let before = amplify::column_evals();
            src.chunk(ChunkCoord([cx, cy, cz]), &mut chunk);
            let evals = amplify::column_evals() - before;
            let all_uniform =
                (0..CHUNK_BRICKS).all(|slot| matches!(chunk.brick(slot), Brick::Uniform(_)));
            if evals == 0 && all_uniform {
                early_near += 1;
            }
        }
    }
    let near_pct = (early_near * 100) / total_near;
    assert!(
        near_pct > 90,
        "near chunk early-out {near_pct}% ({early_near}/{total_near}) must exceed 90%"
    );

    // 3. Clip levels L1..L5 across the 45,000-voxel vertical span also early-out > 90 % as
    //    ClipFill::Uniform with 0 column/noise evaluations.
    let mut total_clip = 0usize;
    let mut early_clip = 0usize;
    for level in 1..=5u8 {
        let span = CHUNK_EDGE << level;
        let cz_lo = (-4_000i32).div_euclid(span) - 1;
        let cz_hi = 48_000i32.div_euclid(span) + 2;
        for &(wx, wy) in &[(-20_800i32, -55_400i32), (37_800, -17_100)] {
            let cx = wx.div_euclid(span);
            let cy = wy.div_euclid(span);
            for cz in cz_lo..=cz_hi {
                total_clip += 1;
                let before = amplify::column_evals();
                let fill = src.coarse_chunk(
                    ClipCoord {
                        level,
                        chunk: ChunkCoord([cx, cy, cz]),
                    },
                    MipRule::Half,
                    &mut chunk,
                );
                let evals = amplify::column_evals() - before;
                if evals == 0 && matches!(fill, ClipFill::Uniform(_)) {
                    early_clip += 1;
                }
            }
        }
    }
    let clip_pct = (early_clip * 100) / total_clip;
    assert!(
        clip_pct > 90,
        "clip chunk early-out {clip_pct}% ({early_clip}/{total_clip}) must exceed 90%"
    );
}

/// Phase 2: Steep convex granite ridges (`slope > 50 deg`) expose fluted dark gneiss / pale
/// leucogranite strata while concave eroded chutes hold snow couloirs.
#[test]
fn steep_convex_granite_and_concave_snow_couloirs() {
    let src = NepalSource::standalone(1);
    let mut convex_gneiss = 0usize;
    let mut convex_granite = 0usize;
    let mut concave_snow_couloirs = 0usize;
    let mut steep_chute_columns = 0usize;

    // Sample Ama Dablam's steep upper walls (around wx -26000..-16000, wy -60000..-50000).
    for wy in (-60_000..=-50_000).step_by(120) {
        for wx in (-26_000..=-16_000).step_by(120) {
            let col = src.amplified_column(wx, wy);
            if col.slope_q8 <= STEEP_GRANITE_SLOPE_Q8 {
                continue;
            }
            let surf = src.material_at(&col, wx, wy, col.solid_z);
            if col.curv_q8 > 6 && col.erode_vox >= 0 {
                if surf == src.rows.gneiss {
                    convex_gneiss += 1;
                } else if surf == src.rows.granite {
                    convex_granite += 1;
                }
            } else if col.erode_vox <= -5 || col.curv_q8 <= -10 {
                steep_chute_columns += 1;
                if surf == src.rows.snow {
                    concave_snow_couloirs += 1;
                }
            }
        }
    }

    assert!(
        convex_gneiss > 20 && convex_granite > 20,
        "steep convex ridges (>50 deg) must expose both gneiss ({convex_gneiss}) and leucogranite ({convex_granite})"
    );
    assert!(
        steep_chute_columns > 20 && concave_snow_couloirs * 100 / steep_chute_columns >= 50,
        "concave steep chutes must hold snow couloirs ({concave_snow_couloirs}/{steep_chute_columns})"
    );
}

/// Phase 2: Convex glacial ice aprons (`z > 4,950 m`) carve `>= 60`-voxel (`6 m`) deep blue-ice
/// crevasse slots and `>= 30`-voxel (`3 m`) stepped serac blocks.
#[test]
fn convex_glacial_aprons_carve_deep_crevasses_and_serac_steps() {
    let src = NepalSource::standalone(1);
    let mut max_crevasse = 0i32;
    let mut deep_blue_crevasses = 0usize;
    let mut max_serac = 0i32;
    let mut tall_serac_blocks = 0usize;
    let mut exposed_ice_voxels = 0usize;

    // Scan high convex glacial ice aprons across Ama Dablam hanging glacier and Nuptse/Lhotse
    // south-west glacial shoulders (`z > 4,950 m` = `z_vox > 9,500`).
    let boxes = [
        (-28_000, -14_000, -60_000, -48_000),
        (10_000, 42_000, 20_000, 52_000),
    ];
    for &(x0, x1, y0, y1) in &boxes {
        for wy in (y0..=y1).step_by(64) {
            for wx in (x0..=x1).step_by(64) {
                let dem = src.dem_sample(wx, wy);
                if dem.z_vox <= glacier::GLACIER_MIN_Z || dem.curv_q8 <= 8 {
                    continue;
                }
                let col = src.amplified_column(wx, wy);
                max_crevasse = max_crevasse.max(col.glacier.crevasse_depth);
                max_serac = max_serac.max(col.glacier.serac_step);
                let surf = src.material_at(&col, wx, wy, col.solid_z);
                if col.glacier.crevasse_depth >= 60 && surf == src.rows.ice {
                    deep_blue_crevasses += 1;
                }
                if col.glacier.serac_step >= 30 {
                    tall_serac_blocks += 1;
                }
                if surf == src.rows.ice {
                    exposed_ice_voxels += 1;
                }
            }
        }
    }

    assert!(
        max_crevasse >= 60 && deep_blue_crevasses >= 5,
        "convex glacier aprons (>4,950 m) must carve >=60-voxel blue-ice crevasses (max={max_crevasse}, count={deep_blue_crevasses})"
    );
    assert!(
        max_serac >= 30 && tall_serac_blocks >= 20,
        "convex glacier aprons (>4,950 m) must form >=30-voxel stepped serac blocks (max={max_serac}, count={tall_serac_blocks})"
    );
    assert!(
        exposed_ice_voxels >= 20,
        "hanging glaciers must expose blue glacial ice ({exposed_ice_voxels})"
    );
}

/// Phase 2: Glacial tarn basins fill hydrostatically with `LIQUID` water, 4-corner `water_tint`
/// agrees identically at all shared chunk corners, and `chunk`, `column`, `coarse_chunk` `1..=5`
/// and `macro_surface` agree consistently.
#[test]
fn glacial_tarns_hydrostatic_liquid_water_tint_and_multi_tier_consistency() {
    let src = NepalSource::standalone(1);
    let table = nepal::materials();
    assert!(
        table.is_liquid(src.rows.water),
        "khumbu-water must carry LIQUID flag"
    );

    for tarn in &tarns::TARNS {
        let [cx_vox, cy_vox] = tarn.center;
        let col = src.amplified_column(cx_vox, cy_vox);
        assert!(
            col.water_z > col.solid_z + 20,
            "tarn {} center must hold >=2 m hydrostatic water (solid={} water={})",
            tarn.name,
            col.solid_z,
            col.water_z
        );
        assert_eq!(col.water_z, tarn.level_z);

        // `column` matches hydrostatic water between solid_z and water_z.
        let z0 = col.solid_z - 4;
        let z1 = col.water_z + 4;
        let mut buf = vec![AIR; (z1 - z0) as usize];
        src.column([cx_vox, cy_vox], z0..z1, &mut buf);
        assert_ne!(buf[4], AIR);
        assert_ne!(buf[4], src.rows.water);
        assert_eq!(buf[(col.water_z - z0) as usize], src.rows.water);
        assert_eq!(buf[(col.water_z + 1 - z0) as usize], AIR);

        // `chunk` at water surface matches `column`.
        let cc = ChunkCoord([
            cx_vox.div_euclid(CHUNK_EDGE),
            cy_vox.div_euclid(CHUNK_EDGE),
            col.water_z.div_euclid(CHUNK_EDGE),
        ]);
        let mut ch = Chunk::uniform(AIR);
        src.chunk(cc, &mut ch);
        let vw = VoxelCoord([cx_vox, cy_vox, col.water_z]);
        assert_eq!(
            ch.brick(vw.brick_slot()).get(vw.index_in_brick()),
            src.rows.water,
            "chunk water surface mismatch on {}",
            tarn.name
        );

        // `macro_surface` agrees on solid_z and liquid surface.
        let ms = src
            .macro_surface([cx_vox, cy_vox], 160)
            .expect("macro_surface Some");
        assert_eq!(ms.solid_z, col.solid_z);
        assert_eq!(ms.liquid, Some((col.water_z, src.rows.water)));

        // `coarse_chunk` L1..L5 at tarn center contains water at the water surface cell.
        for level in 1..=5u8 {
            let e = 1i32 << level;
            let half = e / 2 - 1;
            let cell_x = (cx_vox - half).div_euclid(e);
            let cell_y = (cy_vox - half).div_euclid(e);
            let tx = cell_x * e + half;
            let ty = cell_y * e + half;
            let tc = src.amplified_column(tx, ty);
            assert!(
                tc.water_z > tc.solid_z,
                "L{level} test column ({tx},{ty}) inside {} must be wet",
                tarn.name
            );
            let cell_z = (tc.water_z - half).div_euclid(e);
            let at = ClipCoord {
                level,
                chunk: ChunkCoord([
                    cell_x.div_euclid(CHUNK_EDGE),
                    cell_y.div_euclid(CHUNK_EDGE),
                    cell_z.div_euclid(CHUNK_EDGE),
                ]),
            };
            let mut clip = Chunk::uniform(AIR);
            let fill = src.coarse_chunk(at, MipRule::Half, &mut clip);
            let lx = cell_x.rem_euclid(CHUNK_EDGE);
            let ly = cell_y.rem_euclid(CHUNK_EDGE);
            let lz = cell_z.rem_euclid(CHUNK_EDGE);
            let got = match fill {
                ClipFill::Uniform(m) => m,
                ClipFill::Cells => {
                    let v = VoxelCoord([lx, ly, lz]);
                    clip.brick(v.brick_slot()).get(v.index_in_brick())
                }
                ClipFill::Unsupported => unreachable!(),
            };
            assert_eq!(
                got, src.rows.water,
                "coarse_chunk L{level} water mismatch on {} at ({tx},{ty})",
                tarn.name
            );
        }

        // 4-corner `water_tint` agrees identically at every shared chunk corner over a 5x5 grid.
        let base_cx = cx_vox.div_euclid(CHUNK_EDGE) - 2;
        let base_cy = cy_vox.div_euclid(CHUNK_EDGE) - 2;
        for dy in 0..4 {
            for dx in 0..4 {
                let c00 = src.water_tint([base_cx + dx, base_cy + dy]);
                let c10 = src.water_tint([base_cx + dx + 1, base_cy + dy]);
                let c01 = src.water_tint([base_cx + dx, base_cy + dy + 1]);
                let c11 = src.water_tint([base_cx + dx + 1, base_cy + dy + 1]);
                assert_eq!(c00[1], c10[0], "shared E corner mismatch");
                assert_eq!(c00[2], c01[0], "shared N corner mismatch");
                assert_eq!(c00[3], c11[0], "shared NE corner mismatch");
                assert_eq!(c10[2], c11[0], "shared E-N corner mismatch");
                assert_eq!(c10[3], c11[1], "shared E-NE corner mismatch");
                assert_eq!(c01[1], c11[0], "shared N-E corner mismatch");
                assert_eq!(c01[3], c11[2], "shared N-NE corner mismatch");
            }
        }
    }
}

/// Phase 3: `StoneField` angular granite moraine boulders and `0.22x` damped-bedding talus scree
/// plant along lateral/terminal moraine aprons and tarn shores with `0` floating voxels and
/// compact shared prefab RAM (`<= 8 MiB`).
#[test]
fn moraine_boulders_and_scree_plant_along_moraines_and_tarn_shores_with_zero_floating_voxels() {
    let base = NepalSource::standalone(1);
    let world = planted(base.clone());
    assert!(
        world.table_bytes() <= 8 << 20,
        "shared nepal prefab table {} B exceeds 8 MiB budget",
        world.table_bytes()
    );

    // Dingboche tarn shore & subalpine moraine apron + Chhukung moraine bench.
    let mut boulder_plants = 0usize;
    let mut scree_plants = 0usize;
    let mut floating_voxels = 0usize;

    let boxes = [
        ([-65_200, -18_200], [-63_400, -16_200]),
        ([-13_400, -11_200], [-12_000, -10_000]),
    ];
    for &(lo, hi) in &boxes {
        let plants = world.plants_in(lo, hi);
        for p in &plants {
            let layer = planting::layer_of_item(p.item);
            if layer == LAYER_MORAINES {
                boulder_plants += 1;
            } else if layer == LAYER_SCREE {
                scree_plants += 1;
            } else {
                continue;
            }
            let item = &world.items()[p.item as usize];
            let at = p.at.0;
            let anchor_col = base.amplified_column(at[0], at[1]);
            assert!(
                anchor_col.water_z <= anchor_col.solid_z,
                "moraine rock planted in tarn water at {at:?}"
            );

            if boulder_plants + scree_plants <= 16 {
                // Generate the covering chunk(s) around this rock and flood-fill 6-connected
                // support from solid terrain (z <= base.height) through all non-air voxels in
                // the rock's bounding box -> 0 floating voxels.
                let sz = item.prefab.size();
                let bx0 = at[0] - item.anchor[0] - 1;
                let by0 = at[1] - item.anchor[1] - 1;
                let bz0 = at[2] - item.anchor[2] - 8;
                let nx = (sz[0] as usize) + 2;
                let ny = (sz[1] as usize) + 2;
                let nz = (sz[2] as usize) + 10;
                let mut halo = svet_world::decorate::Halo::with_box(
                    VoxelCoord([bx0, by0, bz0]),
                    [nx as i32, ny as i32, nz as i32],
                );
                world.halo(&mut halo);
                let idx = |x: usize, y: usize, z: usize| x + nx * (y + ny * z);
                let mut grounded = vec![false; nx * ny * nz];
                let mut stack = Vec::new();
                for y in 0..ny {
                    for x in 0..nx {
                        let g = base.height(bx0 + x as i32, by0 + y as i32);
                        for z in 0..nz {
                            let wz = bz0 + z as i32;
                            if wz <= g {
                                let m = halo.get(VoxelCoord([bx0 + x as i32, by0 + y as i32, wz]));
                                if m != AIR && m != base.rows.water {
                                    let i = idx(x, y, z);
                                    grounded[i] = true;
                                    stack.push((x, y, z));
                                }
                            }
                        }
                    }
                }
                while let Some((x, y, z)) = stack.pop() {
                    let nbrs = [
                        (x.wrapping_sub(1), y, z),
                        (x + 1, y, z),
                        (x, y.wrapping_sub(1), z),
                        (x, y + 1, z),
                        (x, y, z.wrapping_sub(1)),
                        (x, y, z + 1),
                    ];
                    for (px, py, pz) in nbrs {
                        if px >= nx || py >= ny || pz >= nz {
                            continue;
                        }
                        let i = idx(px, py, pz);
                        if grounded[i] {
                            continue;
                        }
                        let m = halo.get(VoxelCoord([
                            bx0 + px as i32,
                            by0 + py as i32,
                            bz0 + pz as i32,
                        ]));
                        if m != AIR && m != base.rows.water {
                            grounded[i] = true;
                            stack.push((px, py, pz));
                        }
                    }
                }
                for z in 0..nz {
                    for y in 1..ny - 1 {
                        for x in 1..nx - 1 {
                            let m = halo.get(VoxelCoord([
                                bx0 + x as i32,
                                by0 + y as i32,
                                bz0 + z as i32,
                            ]));
                            if (m == base.rows.moraine
                                || m == base.rows.granite
                                || m == base.rows.scree)
                                && !grounded[idx(x, y, z)]
                            {
                                floating_voxels += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    assert!(
        boulder_plants >= 10,
        "expected >=10 moraine boulders around tarn shores/moraines, got {boulder_plants}"
    );
    assert!(
        scree_plants >= 10,
        "expected >=10 talus scree clusters around moraines, got {scree_plants}"
    );
    assert_eq!(
        floating_voxels, 0,
        "moraine boulders and scree must have 0 floating voxels"
    );
}

/// Phase 3: `apps/flora` `Habit::Windswept` krummholz juniper, dwarf rhododendron bushes and
/// alpine cushions plant strictly below the aspect-modulated `4,200-4,800 m` snowline (`0` on
/// glaciers, tarns or `> 4,850 m` rock walls) and upper chunks pay `0` scatter overhead via
/// `z`-band culling.
#[test]
fn subalpine_flora_respects_snowline_exclusions_and_upper_chunk_z_band_cull() {
    let base = NepalSource::standalone(1);
    let world = planted(base.clone());

    let valley_plants = world.plants_in([-65_200, -18_200], [-63_200, -16_000]);
    let mut junipers = 0usize;
    let mut scrub_cushions = 0usize;
    for p in &valley_plants {
        let at = p.at.0;
        let col = base.amplified_column(at[0], at[1]);
        assert!(
            col.solid_z <= PLANT_MAX_Z,
            "plant above 4,850 m ceiling at {at:?} (z={})",
            col.solid_z
        );
        assert!(
            col.water_z <= col.solid_z,
            "plant inside tarn water at {at:?}"
        );
        assert_eq!(col.glacier.ice_q8, 0, "plant on glacier at {at:?}");
        let layer = planting::layer_of_item(p.item);
        if layer == LAYER_KRUMMHOLZ {
            junipers += 1;
        } else if layer == LAYER_SCRUB_CUSHIONS {
            scrub_cushions += 1;
        }
    }
    assert!(
        junipers >= 8,
        "expected >=8 Habit::Windswept krummholz junipers in Dingboche valley, got {junipers}"
    );
    assert!(
        scrub_cushions >= 15,
        "expected >=15 dwarf rhododendron/alpine cushions in Dingboche valley, got {scrub_cushions}"
    );

    let high_boxes = [
        ([-22_000, -56_500], [-19_500, -54_000]), // Ama Dablam summit walls (> 6,000 m)
        ([-17_000, -33_500], [-14_500, -31_000]), // Ama Dablam hanging glacier (~5,200 m)
        ([36_000, -18_000], [39_500, -16_000]),   // Imja Tsho (5,004 m)
    ];
    for &(lo, hi) in &high_boxes {
        let p = world.plants_in(lo, hi);
        assert!(
            p.is_empty(),
            "high glacier/tarn/wall box {lo:?}..{hi:?} must hold 0 plants, found {}",
            p.len()
        );
    }

    let mut ch = Chunk::uniform(AIR);
    planting::reset_scatter_samples();
    for &(cx, cy, cz) in &[
        (-325, -867, 420), // Ama Dablam summit rock wall
        (-244, -506, 185), // Ama Dablam hanging glacier
        (780, 869, 680),   // Lhotse summit wall
        (-994, -272, 200), // high sky above Dingboche tarn
    ] {
        world.chunk(ChunkCoord([cx, cy, cz]), &mut ch);
    }
    for level in 1..=5u8 {
        let span = CHUNK_EDGE << level;
        let cz = 14_000i32.div_euclid(span);
        let cx = (-20_800i32).div_euclid(span);
        let cy = (-55_400i32).div_euclid(span);
        let _ = world.coarse_chunk(
            ClipCoord {
                level,
                chunk: ChunkCoord([cx, cy, cz]),
            },
            MipRule::Half,
            &mut ch,
        );
    }
    assert_eq!(
        planting::scatter_samples(),
        0,
        "upper chunks (>4,850 m) must pay 0 scatter overhead via z-band culling"
    );
}

/// Phase 3: All four named shots (`tarn`, `amadablam`, `glacier`, `summit`) place camera eyes
/// strictly in `AIR` (clear of terrain, water, boulders and flora) with unobstructed sightlines.
#[test]
fn all_four_named_shots_in_air_with_clear_sightlines() {
    let base = NepalSource::standalone(1);
    let world = planted(base.clone());

    for name in SHOT_NAMES {
        let shot = base
            .shot(name)
            .unwrap_or_else(|| panic!("shot `{name}` must resolve"));
        assert_eq!(shot.name, name);

        let [ex, ey, ez] = shot.eye;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let mut col = [AIR; 5];
                world.column([ex + dx, ey + dy], (ez - 2)..(ez + 3), &mut col);
                for (i, &m) in col.iter().enumerate() {
                    assert_eq!(
                        m,
                        AIR,
                        "shot `{name}` eye neighborhood ({},{},{}) occupied by material {m}",
                        ex + dx,
                        ey + dy,
                        ez - 2 + i as i32
                    );
                }
            }
        }

        let dx = i64::from(shot.target[0] - shot.eye[0]);
        let dy = i64::from(shot.target[1] - shot.eye[1]);
        let dz = i64::from(shot.target[2] - shot.eye[2]);
        for step in 1..=92i64 {
            let rx = shot.eye[0] + (dx * step / 100) as i32;
            let ry = shot.eye[1] + (dy * step / 100) as i32;
            let rz = shot.eye[2] + (dz * step / 100) as i32;
            let surf = base.surface_z(rx, ry);
            assert!(
                rz > surf,
                "shot `{name}` sightline blocked at {step}% ({rx},{ry}): ray_z={rz} <= surf_z={surf}"
            );
        }
    }
}
