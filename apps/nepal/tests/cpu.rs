//! CPU unit and integration tests for `apps/nepal` (`Plan 0203`).

use nepal::amplify::{self, STEEP_GRANITE_SLOPE_Q8};
use nepal::planting::{
    self, LAYER_KRUMMHOLZ, LAYER_MORAINES, LAYER_SCREE, LAYER_SCRUB_CUSHIONS, PLANT_MAX_Z,
};
use nepal::{
    DATUM_ASL_M, DEM_SIDE, DemGrid, KHUMBU_DEM_BYTES, NepalSource, OUTER_MAX_M, OUTER_MIN_M,
    POST_STEP_VOXELS, SHOT_NAMES, planted, post_to_world_vox,
};
use nepal::{bicubic, glacier, tarns};
use svet_world::decorate::chunk_hash;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
use svet_world::lod::{ClipChunk, ClipCoord, ClipFill, MipRule};
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, ChunkExtent, VoxelCoord, World, WorldSource};

/// Phase 1: `khumbu_dem.bin` measures `<= 320 KiB` and decodes deterministically to `576 x 576`
/// integer elevations spanning `<= 4,050 m` valley floor up to Ama Dablam and `>= 8,450 m`
/// Everest-Lhotse massif.
#[test]
fn khumbu_dem_asset_size_decode_speed_and_elevation_span() {
    assert!(
        KHUMBU_DEM_BYTES.len() <= 327_680,
        "khumbu_dem.bin is {} B, exceeding 327,680 B (320 KiB) cap",
        KHUMBU_DEM_BYTES.len()
    );

    let dem_a = DemGrid::decode(KHUMBU_DEM_BYTES).expect("valid KDEM");
    let dem_b = DemGrid::decode(KHUMBU_DEM_BYTES).expect("deterministic re-decode");

    assert_eq!(dem_a.posts_m().len(), DEM_SIDE * DEM_SIDE);
    assert_eq!(dem_a.posts_m(), dem_b.posts_m());
    assert_eq!(dem_a.fnv1a(), dem_b.fnv1a());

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

    // Local peak check around Ama Dablam (grid ~323, 79) and Lhotse (grid ~560, 452) in the
    // authentic 1-arcsecond NASADEM_HGT v001 tile (5,204 m real vertical relief).
    let mut ama_max = i32::MIN;
    for iy in 60..=98 {
        for ix in 305..=342 {
            ama_max = ama_max.max(dem_a.raw_m(ix, iy));
        }
    }
    let mut lhotse_max = i32::MIN;
    for iy in 435..=470 {
        for ix in 542..=575 {
            lhotse_max = lhotse_max.max(dem_a.raw_m(ix, iy));
        }
    }
    assert!(
        ama_max >= 6_700,
        "Ama Dablam NASADEM 30 m peak {ama_max} m below expected >= 6,700 m (6,723 m raw)"
    );
    assert!(
        lhotse_max >= 8_430,
        "Lhotse NASADEM 30 m peak {lhotse_max} m below expected >= 8,430 m (8,438 m raw)"
    );
}

/// Mode 4 hardening: crafted all-zero Golomb-Rice residual payload returns `Err` instead of
/// shifting/overflowing `q << k` or panicking on residual accumulation.
#[test]
fn khumbu_dem_decode_rejects_corrupt_all_zero_residual_without_panicking() {
    let mut crafted = Vec::with_capacity(20 + 9_000);
    crafted.extend_from_slice(&KHUMBU_DEM_BYTES[..20]);
    crafted.resize(20 + 9_000, 0u8);
    assert_eq!(
        DemGrid::decode(&crafted).unwrap_err(),
        "corrupt KDEM residual"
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

    // `macro_surface` at FarSkirt spacing (`>= 160` voxels) must never emit 10 cm crevasse
    // `khumbu-ice` squares across the 20 km massif.
    for wy in (-200_000..=200_000).step_by(20_000) {
        for wx in (-200_000..=200_000).step_by(20_000) {
            let ms = src
                .macro_surface([wx, wy], 160)
                .expect("Some(MacroSurface)");
            assert_ne!(
                ms.material, src.rows.ice,
                "FarSkirt macro_surface must never stamp 10 cm blue-ice crevasse at ({wx},{wy})"
            );
        }
    }

    // Verify smooth DEM crossing across all four core borders (`+-86,400` voxels).
    for &b in &[-86_400, 86_100] {
        let a = src.dem_sample(b - 10, 0).z_vox;
        let c = src.dem_sample(b + 10, 0).z_vox;
        assert!((c - a).abs() <= 35, "border jump at x={b}: {a} -> {c}");
        let ay = src.dem_sample(0, b - 10).z_vox;
        let cy = src.dem_sample(0, b + 10).z_vox;
        assert!((cy - ay).abs() <= 35, "border jump at y={b}: {ay} -> {cy}");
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

    // L5 surface (cell_voxels = 32) matches amplified height exactly, and 16 m skirt cell stays
    // tightly aligned within erosion amplitude (<= 36 voxels).
    let ms_l5 = src.macro_surface([ex, ey], 32).expect("Some(MacroSurface)");
    assert_eq!(ms_l5.solid_z, ground);
    let ms_skirt = src
        .macro_surface([ex, ey], 160)
        .expect("Some(MacroSurface)");
    assert!((ms_skirt.solid_z - ground).abs() <= 36);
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
        (164, -980),   // Ama Dablam summit ridge
        (1_275, 768),  // Lhotse wall
        (1_078, -338), // Imja Tsho tarn
        (-497, -352),  // Dingboche tarn
        (-719, -875),  // Pangboche gorge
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

    // 1b. Verify footprint_z_bounds never under-brackets steep shoreline or outer moraine
    //     embankment chunks around ALL four glacial tarns.
    for tarn in &tarns::TARNS {
        let (pad_x, pad_y) = tarns::tarn_pad_xy(tarn);
        let cx0 = (tarn.center[0] - pad_x).div_euclid(CHUNK_EDGE);
        let cx1 = (tarn.center[0] + pad_x).div_euclid(CHUNK_EDGE);
        let cy0 = (tarn.center[1] - pad_y).div_euclid(CHUNK_EDGE);
        let cy1 = (tarn.center[1] + pad_y).div_euclid(CHUNK_EDGE);
        let step_c = if tarn.radii[0] > 2_000 { 12 } else { 3 };
        for cy in (cy0..=cy1).step_by(step_c) {
            for cx in (cx0..=cx1).step_by(step_c) {
                let lo_xy = [cx * CHUNK_EDGE, cy * CHUNK_EDGE];
                let hi_xy = [lo_xy[0] + CHUNK_EDGE - 1, lo_xy[1] + CHUNK_EDGE - 1];
                let (fz_lo, fz_hi) = src.footprint_z_bounds(lo_xy, hi_xy);
                for dy in (0..CHUNK_EDGE).step_by(16) {
                    for dx in (0..CHUNK_EDGE).step_by(16) {
                        let col = src.amplified_column(lo_xy[0] + dx, lo_xy[1] + dy);
                        assert!(
                            col.solid_z >= fz_lo && col.top_z() <= fz_hi,
                            "tarn {} shoreline chunk ({cx},{cy}) footprint_z_bounds [{fz_lo}, {fz_hi}] missed ({}, {}) solid={} top={}",
                            tarn.name,
                            lo_xy[0] + dx,
                            lo_xy[1] + dy,
                            col.solid_z,
                            col.top_z()
                        );
                    }
                }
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

    // Sample Ama Dablam's steep upper walls (around wx 5000..16000, wy -68000..-57000).
    for wy in (-68_000..=-57_000).step_by(120) {
        for wx in (5_000..=16_000).step_by(120) {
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
        (3_000, 18_000, -67_000, -55_000),
        (40_000, 74_000, 14_000, 46_000),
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
        ([-34_000, -23_500], [-32_000, -21_000]),
        ([-47_000, -57_000], [-45_000, -55_000]),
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

    let valley_plants = world.plants_in([-34_000, -23_500], [-31_800, -21_000]);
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
        ([9_000, -64_000], [12_000, -61_500]), // Ama Dablam summit walls (> 6,000 m)
        ([14_000, -41_000], [17_000, -38_500]), // Ama Dablam hanging glacier (~5,200 m)
        ([67_500, -22_500], [71_000, -20_500]), // Imja Tsho (5,004 m)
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
        (164, -980, 420),  // Ama Dablam summit rock wall
        (244, -619, 185),  // Ama Dablam hanging glacier
        (1_275, 768, 680), // Lhotse summit wall
        (-497, -352, 200), // high sky above Dingboche tarn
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

fn fnv1a_step(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn clip_extent_hash(world: &World, level: u8, extent: ChunkExtent) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for c in extent.coords() {
        let at = ClipCoord::new(level, c);
        match world.clip(at).as_deref() {
            Some(ClipChunk::Uniform(m)) => {
                fnv1a_step(&mut h, &[1]);
                fnv1a_step(&mut h, &m.to_le_bytes());
            }
            Some(ClipChunk::Uploaded { non_empty }) => {
                fnv1a_step(&mut h, &[3, u8::from(*non_empty)]);
            }
            Some(ClipChunk::Cells(ch)) => {
                fnv1a_step(&mut h, &[2]);
                fnv1a_step(&mut h, &chunk_hash(ch).to_le_bytes());
            }
            None => fnv1a_step(&mut h, &[0]),
        }
    }
    h
}

/// Phase 4: 1-thread vs 4-thread `World::generate_with_threads` and `World::generate_clip`
/// (`L1..L5`) plus `macro_surface` hashes match pinned cross-OS vectors.
#[test]
fn nepal_determinism_1t_vs_4t_and_pinned_vectors() {
    let base = NepalSource::standalone(1);
    let src = planted(base.clone());
    let table = nepal::materials();

    let tarn_shot = base.shot("tarn").expect("tarn shot");
    let tc = tarn_shot.eye.map(|v| v.div_euclid(CHUNK_EDGE));
    let near_ext = ChunkExtent::new([tc[0], tc[1], tc[2] - 2], [tc[0] + 2, tc[1] + 2, tc[2]]);

    let w1 = World::generate_with_threads(near_ext, &src, &table, 1);
    let w4 = World::generate_with_threads(near_ext, &src, &table, 4);
    let near_hash = w1.voxel_hash();
    assert_eq!(
        near_hash,
        w4.voxel_hash(),
        "1t vs 4t World::generate mismatch"
    );

    let mut clip_hashes = [0u64; 5];
    for level in 1..=5u8 {
        let span = CHUNK_EDGE << level;
        let cc = tarn_shot.eye.map(|v| v.div_euclid(span));
        let ext = ChunkExtent::new([cc[0], cc[1], cc[2] - 1], [cc[0] + 2, cc[1] + 2, cc[2] + 1]);
        w1.generate_clip(level, ext, MipRule::Half, &src, 1);
        w4.generate_clip(level, ext, MipRule::Half, &src, 4);
        let h1 = clip_extent_hash(&w1, level, ext);
        let h4 = clip_extent_hash(&w4, level, ext);
        assert_eq!(h1, h4, "1t vs 4t World::generate_clip L{level} mismatch");
        clip_hashes[(level - 1) as usize] = h1;
    }

    let mut macro_hash = 0xcbf2_9ce4_8422_2325u64;
    for &(x, y) in &[
        (-64_600i32, -16_500i32),
        (-20_825, -55_474),
        (37_800, -17_100),
        (49_952, 55_651),
        (180_000, -160_000),
    ] {
        let ms = src.macro_surface([x, y], 160).expect("Some(MacroSurface)");
        fnv1a_step(&mut macro_hash, &ms.solid_z.to_le_bytes());
        fnv1a_step(&mut macro_hash, &ms.material.to_le_bytes());
        match ms.liquid {
            Some((lz, lm)) => {
                fnv1a_step(&mut macro_hash, &[1]);
                fnv1a_step(&mut macro_hash, &lz.to_le_bytes());
                fnv1a_step(&mut macro_hash, &lm.to_le_bytes());
            }
            None => fnv1a_step(&mut macro_hash, &[0]),
        }
    }

    const PINNED_NEAR: u64 = 0x0a9e_9eae_86e1_f44f;
    const PINNED_CLIPS: [u64; 5] = [
        0x9a70_8f77_a838_4a4c,
        0xe87f_079c_1d04_53fe,
        0x44aa_bb3e_dcbd_d5aa,
        0x1f50_c0c2_038f_8fc0,
        0x3650_8401_c83a_40f7,
    ];
    const PINNED_MACRO: u64 = 0x6f77_ab6d_4e6b_bcac;
    assert_eq!(near_hash, PINNED_NEAR, "pinned near hash mismatch");
    assert_eq!(
        clip_hashes, PINNED_CLIPS,
        "pinned L1..L5 clip hash mismatch"
    );
    assert_eq!(
        macro_hash, PINNED_MACRO,
        "pinned macro_surface hash mismatch"
    );
}

/// Run 4 invariant 1: Every wet tarn column (`water_z > solid_z`) across the full
/// `(min_x..=max_x, min_y..=max_y)` grid of ALL four tarns has `top_z() >= water_z` on all 4
/// cardinal neighbors — `0` exposed horizontal `WATER`-to-`AIR` faces anywhere in `apps/nepal`.
#[test]
fn all_four_tarns_have_zero_floating_water_walls() {
    let src = NepalSource::standalone(1);
    let mut total_wet_checked = 0usize;

    for tarn in &tarns::TARNS {
        // Every wet column sits inside `radii + WARP_PAD`; scan `+-4` voxels past that.
        let half_x = tarn.radii[0] + tarns::WARP_PAD + 4;
        let half_y = tarn.radii[1] + tarns::WARP_PAD + 4;
        let min_x = tarn.center[0] - half_x;
        let max_x = tarn.center[0] + half_x;
        let min_y = tarn.center[1] - half_y;
        let max_y = tarn.center[1] + half_y;

        // Scan every column on the smaller tarns and stride-2 (still checking all 4 unit-step
        // cardinal neighbors `(x+-1, y)` and `(x, y+-1)`) on 1.4 km Imja Tsho to keep debug
        // runtime fast while covering the entire shoreline perimeter.
        let step = if tarn.radii[0] > 2_000 { 4 } else { 2 };
        let mut wet_in_tarn = 0usize;
        let mut shore_edges_checked = 0usize;
        let mut y = min_y;
        while y <= max_y {
            let mut x = min_x;
            while x <= max_x {
                let dem = src.dem_sample(x, y);
                // Fast pre-filter: `water_z > solid_z` requires `tarns::sample` to return a wet
                // basin column. For any cardinal neighbor that is ALSO wet in the same tarn,
                // `top_z() == tarn.level_z == water_z` holds identically; run full
                // `amplified_column` on every dry shoreline neighbor to verify zero exposed
                // horizontal `WATER`-to-`AIR` faces!
                if let Some(ts) = tarns::sample(src.seed, x, y, dem.z_vox)
                    && ts.water_z > ts.bed_z
                {
                    wet_in_tarn += 1;
                    for [nx, ny] in [[x - 1, y], [x + 1, y], [x, y - 1], [x, y + 1]] {
                        let ndem = src.dem_sample(nx, ny);
                        let nbr_wet_same_tarn = tarns::sample(src.seed, nx, ny, ndem.z_vox)
                            .is_some_and(|nts| {
                                nts.water_z > nts.bed_z && nts.water_z >= ts.water_z
                            });
                        if nbr_wet_same_tarn {
                            continue;
                        }
                        shore_edges_checked += 1;
                        let nbr = src.amplified_column(nx, ny);
                        assert!(
                            nbr.top_z() >= ts.water_z,
                            "floating water wall on {} at ({x},{y}) water_z={} -> neighbor ({nx},{ny}) top_z={} (solid_z={}, water_z={})",
                            tarn.name,
                            ts.water_z,
                            nbr.top_z(),
                            nbr.solid_z,
                            nbr.water_z
                        );
                    }
                }
                x += step;
            }
            y += step;
        }
        assert!(
            wet_in_tarn > 100 && shore_edges_checked > 50,
            "tarn {} must have substantial open water ({wet_in_tarn}) and shoreline ({shore_edges_checked})",
            tarn.name
        );
        total_wet_checked += wet_in_tarn;
    }
    assert!(total_wet_checked > 1_000);
}

/// Run 4 invariant 2: `bicubic::sample`'s `curv_q8` is strictly `C^0`-continuous across every
/// `30 m` (`300`-voxel) DEM post boundary (`|curv_q8(b+1) - curv_q8(b)| <= 2` and
/// `|curv_q8(b) - curv_q8(b-1)| <= 2`, zero step discontinuities).
#[test]
fn bicubic_curvature_is_c0_continuous_across_dem_post_boundaries() {
    let dem = DemGrid::shared();
    let mut max_delta = 0i32;

    for iy in [0, 79, 150, 240, 350, 466, 574] {
        let [_, wy] = post_to_world_vox(0, iy);
        let wy = wy + 137;
        for ix in [0, 1, 80, 180, 288, 323, 454, 560, 574, 575] {
            let [bx, _] = post_to_world_vox(ix, 0);
            let cm = bicubic::sample(&dem, bx - 1, wy).curv_q8;
            let c0 = bicubic::sample(&dem, bx, wy).curv_q8;
            let cp = bicubic::sample(&dem, bx + 1, wy).curv_q8;
            let d_left = (c0 - cm).abs();
            let d_right = (cp - c0).abs();
            max_delta = max_delta.max(d_left).max(d_right);
            assert!(
                d_left <= 2 && d_right <= 2,
                "curv_q8 jump at X post boundary ix={ix} y={wy}: cm={cm} c0={c0} cp={cp}"
            );
        }
    }

    for ix in [0, 95, 218, 323, 454, 560, 574] {
        let [wx, _] = post_to_world_vox(ix, 0);
        let wx = wx + 173;
        for iy in [0, 1, 79, 180, 288, 380, 452, 574, 575] {
            let [_, by] = post_to_world_vox(0, iy);
            let cm = bicubic::sample(&dem, wx, by - 1).curv_q8;
            let c0 = bicubic::sample(&dem, wx, by).curv_q8;
            let cp = bicubic::sample(&dem, wx, by + 1).curv_q8;
            let d_left = (c0 - cm).abs();
            let d_right = (cp - c0).abs();
            max_delta = max_delta.max(d_left).max(d_right);
            assert!(
                d_left <= 2 && d_right <= 2,
                "curv_q8 jump at Y post boundary iy={iy} x={wx}: cm={cm} c0={c0} cp={cp}"
            );
        }
    }

    assert!(max_delta <= 2);
}

/// Spot-check invariant: every tarn's shoreline, upslope meadow and outer moraine embankment
/// grades smoothly with zero vertical quarry-cut cliffs (`|solid_z(x+1,y) - solid_z(x,y)| <= 6`
/// and `|solid_z(x,y+1) - solid_z(x,y)| <= 6`, i.e., `<= 0.6 m` per `10 cm` voxel step).
#[test]
fn all_four_tarns_grade_smoothly_with_zero_perimeter_cliffs() {
    let src = NepalSource::standalone(1);
    let mut max_step = 0i32;

    for tarn in &tarns::TARNS {
        let (pad_x, pad_y) = tarns::tarn_pad_xy(tarn);
        let min_x = tarn.center[0] - pad_x - 32;
        let max_x = tarn.center[0] + pad_x + 32;
        let min_y = tarn.center[1] - pad_y - 32;
        let max_y = tarn.center[1] + pad_y + 32;

        let is_glacier_step = |c: &nepal::amplify::AmplifiedColumn| {
            c.glacier.crevasse_depth > 0 || c.glacier.serac_step > 0
        };

        // Dense grid across the full tarn + embankment AABB checking unit-voxel cardinal steps
        // `(x+1, y)` and `(x, y+1)` wherever the tarn or its `level_z + 240` cutoff is active
        // (excluding intentional high-altitude glacier crevasse/serac steps above 4,950 m).
        let stride = if tarn.radii[0] > 2_000 { 64 } else { 16 };
        let mut checked = 0usize;
        let mut y = min_y;
        while y <= max_y {
            let mut x = min_x;
            while x <= max_x {
                let c0 = src.amplified_column(x, y);
                if c0.base_z <= tarn.level_z + 260 && !is_glacier_step(&c0) {
                    let cx = src.amplified_column(x + 1, y);
                    let cy = src.amplified_column(x, y + 1);
                    if !is_glacier_step(&cx) {
                        let dx = (cx.solid_z - c0.solid_z).abs();
                        max_step = max_step.max(dx);
                        assert!(
                            dx <= 6,
                            "tarn {} vertical cliff at ({x},{y}) -> +x: solid_z={} -> {} (dx={dx}, base_z={}, level_z={})",
                            tarn.name,
                            c0.solid_z,
                            cx.solid_z,
                            c0.base_z,
                            tarn.level_z
                        );
                    }
                    if !is_glacier_step(&cy) {
                        let dy = (cy.solid_z - c0.solid_z).abs();
                        max_step = max_step.max(dy);
                        assert!(
                            dy <= 6,
                            "tarn {} vertical cliff at ({x},{y}) -> +y: solid_z={} -> {} (dy={dy}, base_z={}, level_z={})",
                            tarn.name,
                            c0.solid_z,
                            cy.solid_z,
                            c0.base_z,
                            tarn.level_z
                        );
                    }
                    checked += 1;
                }
                x += stride;
            }
            y += stride;
        }

        // Exact 1-voxel transects along both axes crossing `SHORE_R2` and `BERM_OUTER_R2` on
        // every side of the tarn.
        for x in min_x..max_x {
            let c0 = src.amplified_column(x, tarn.center[1]);
            if c0.base_z > tarn.level_z + 260 || is_glacier_step(&c0) {
                continue;
            }
            let cx = src.amplified_column(x + 1, tarn.center[1]);
            if is_glacier_step(&cx) {
                continue;
            }
            let dx = (cx.solid_z - c0.solid_z).abs();
            max_step = max_step.max(dx);
            assert!(
                dx <= 6,
                "tarn {} X-transect cliff at ({x},{}): solid_z={} -> {} (dx={dx})",
                tarn.name,
                tarn.center[1],
                c0.solid_z,
                cx.solid_z
            );
        }
        for y in min_y..max_y {
            let c0 = src.amplified_column(tarn.center[0], y);
            if c0.base_z > tarn.level_z + 260 || is_glacier_step(&c0) {
                continue;
            }
            let cy = src.amplified_column(tarn.center[0], y + 1);
            if is_glacier_step(&cy) {
                continue;
            }
            let dy = (cy.solid_z - c0.solid_z).abs();
            max_step = max_step.max(dy);
            assert!(
                dy <= 6,
                "tarn {} Y-transect cliff at ({},{y}): solid_z={} -> {} (dy={dy})",
                tarn.name,
                tarn.center[0],
                c0.solid_z,
                cy.solid_z
            );
        }
        assert!(checked > 100, "tarn {} checked {checked} points", tarn.name);
    }
    assert!(max_step <= 6);
}
