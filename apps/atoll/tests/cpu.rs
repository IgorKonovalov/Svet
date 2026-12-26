//! CPU unit and integration tests for `apps/atoll` (Plan 0183 Phase 1).

use atoll::{
    AtollSource, CORAL_ROWS, ROW_NAMES, Rows, SEA_LEVEL_Z, material_file, materials, preview,
};
use svet_world::decorate::{Halo, chunk_hash};
use svet_world::hash::Fnv1a;
use svet_world::layout::{CHUNK_BRICKS, Chunk, brick_of_slot, index_in_brick};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, MaterialFlags, VoxelCoord, World,
    WorldSource,
};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[test]
fn materials_define_tropical_carbonate_rows_and_clear_liquid_water() {
    assert_eq!(SEA_LEVEL_Z, 0);
    let file = material_file();
    assert_eq!(file.rows.len(), ROW_NAMES.len());
    let table = materials();
    let rows = Rows::from_table(&table).expect("every row resolves by name");

    // Dry coral sand is brighter and rougher than damp intertidal wet sand.
    let dry = table.get(rows.coral_sand).expect("coral-sand");
    let wet = table.get(rows.wet_sand).expect("wet-sand");
    assert!(
        dry.albedo[0] > wet.albedo[0] && dry.roughness > wet.roughness,
        "dry={dry:?}, wet={wet:?}"
    );

    // Clear tropical sea-water carries LIQUID | TRANSLUCENT and Beer-Lambert optics with
    // red absorption > green absorption > blue absorption.
    let water = table.get(rows.water).expect("water");
    assert!(water.flags.contains(MaterialFlags::LIQUID));
    assert!(water.flags.contains(MaterialFlags::TRANSLUCENT));
    let optics = water.liquid.expect("water carries LiquidOptics");
    assert!((optics.ior - 1.333).abs() < 1e-3);
    assert!(
        optics.absorption_m[0] > optics.absorption_m[1]
            && optics.absorption_m[1] > optics.absorption_m[2],
        "expected tropical red > green > blue absorption: {:?}",
        optics.absorption_m
    );
    assert!(optics.scattering_m > 0.0 && optics.scattering_m < 0.08);

    // Five muted-natural coral/sponge rows: distinct non-emissive carbonate albedos (no neon).
    assert_eq!(rows.coral.len(), CORAL_ROWS);
    for &cid in &rows.coral {
        let c = table.get(cid).expect("coral row");
        assert_eq!(c.emission, [0.0; 3], "{} must not glow neon", c.name);
        assert!(
            c.albedo.iter().all(|&ch| ch > 0.04 && ch < 0.75),
            "{} albedo {:?} must stay muted-natural",
            c.name,
            c.albedo
        );
    }
}

#[test]
fn bathymetry_has_sea_level_zero_shallow_lagoon_barrier_reef_and_1km_pelagic_horizons() {
    let src = AtollSource::standalone(1);
    let atoll = &src.atoll;

    // 1. Central lagoon basin: open-water columns lie in 10..=50 voxels depth (1-5 m),
    //    and emergent motu islands rise above SEA_LEVEL_Z = 0.
    let mut lagoon_open = 0usize;
    let mut emergent_motu = 0usize;
    for y in (-2_200..=2_200).step_by(40) {
        for x in (-2_200..=2_200).step_by(40) {
            let r2 = x * x + y * y;
            let col = atoll.column(x, y);
            if col.bed_z > SEA_LEVEL_Z {
                emergent_motu += 1;
            } else if r2 <= 1_350 * 1_350 && col.bed_z <= -10 {
                let depth = SEA_LEVEL_Z - col.bed_z;
                assert!(
                    (10..=50).contains(&depth),
                    "lagoon column ({x}, {y}) depth {depth} voxels outside 10..=50 (bed_z={})",
                    col.bed_z
                );
                lagoon_open += 1;
            }
        }
    }
    assert!(
        lagoon_open >= 200,
        "expected ample open lagoon columns in 10..=50 voxels, got {lagoon_open}"
    );
    assert!(
        emergent_motu >= 15,
        "expected emergent motu islands above SEA_LEVEL_Z, got {emergent_motu}"
    );

    // 2. Barrier-reef crest carries elevated reef_weight and drops steeply into the 200..=400
    //    pelagic shelf across all azimuths.
    let mut reef_crest_hits = 0usize;
    for ang in 0..64u8 {
        let d = atoll::bathymetry::dir_q12(ang);
        let mut saw_crest = false;
        for r in (2_400..=3_400).step_by(50) {
            let x = ((i64::from(d[0]) * i64::from(r)) >> 12) as i32;
            let y = ((i64::from(d[1]) * i64::from(r)) >> 12) as i32;
            if atoll.column(x, y).reef_weight >= 160 {
                saw_crest = true;
                break;
            }
        }
        reef_crest_hits += usize::from(saw_crest);
        let px = ((i64::from(d[0]) * 6_000) >> 12) as i32;
        let py = ((i64::from(d[1]) * 6_000) >> 12) as i32;
        let pcol = atoll.column(px, py);
        let pdepth = SEA_LEVEL_Z - pcol.bed_z;
        assert!(
            (200..=400).contains(&pdepth) && pcol.pelagic_q8 == 256,
            "pelagic ring at ({px}, {py}): depth={pdepth}, pelagic_q8={}",
            pcol.pelagic_q8
        );
    }
    assert!(
        reef_crest_hits >= 52,
        "barrier reef should encircle the lagoon (with reef-pass opening): {reef_crest_hits}/64"
    );

    // 3. All four outer 1 km (+/-10,000 voxel) horizons sit cleanly in 200..=400-voxel pelagic
    //    ocean water (20-40 m depth).
    for t in (-10_000..=10_000).step_by(125) {
        for [x, y] in [[-10_000, t], [10_000, t], [t, -10_000], [t, 10_000]] {
            let col = atoll.column(x, y);
            let depth = SEA_LEVEL_Z - col.bed_z;
            assert!(
                (200..=400).contains(&depth),
                "1 km horizon ({x}, {y}) depth {depth} outside 200..=400"
            );
            assert_eq!(
                col.pelagic_q8, 256,
                "1 km horizon ({x}, {y}) must be pelagic"
            );
            assert_eq!(col.surface(), SEA_LEVEL_Z);
        }
    }
}

#[test]
fn water_tint_agrees_across_shared_corners_over_1_64_km_and_grades_turquoise_to_cobalt() {
    let src = AtollSource::standalone(1);

    // Exhaustively check shared-corner u8 equality across a stepped 1.64 km (+-256 chunks)
    // lattice plus dense interior patches around chunk 0 and all four +-256 borders.
    for cy in (-256..=255).step_by(4).chain(-8..=8) {
        for cx in (-256..=255).step_by(4).chain(-8..=8) {
            let cur = src.water_tint([cx, cy]);
            let east = src.water_tint([cx + 1, cy]);
            let north = src.water_tint([cx, cy + 1]);
            let diag = src.water_tint([cx + 1, cy + 1]);
            assert_eq!(cur[1], east[0], "east-west corner mismatch at ({cx}, {cy})");
            assert_eq!(
                cur[3], east[2],
                "east-west north-corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(
                cur[2], north[0],
                "north-south corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(
                cur[3], north[1],
                "north-south east-corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(cur[3], diag[0], "diagonal corner mismatch at ({cx}, {cy})");
        }
    }

    // Shallow carbonate lagoon center `[0, 0]` is bright turquoise (high green & clarity) while
    // outer pelagic ocean `[200, 0]` is deep cobalt (blue >> green >> red, lower clarity).
    let lagoon_tint = src.water_tint([0, 0])[0];
    let pelagic_tint = src.water_tint([200, 0])[0];
    assert!(
        lagoon_tint[1] > 220 && lagoon_tint[2] > 210 && lagoon_tint[3] > 235,
        "expected turquoise high-clarity lagoon tint, got {lagoon_tint:?}"
    );
    assert!(
        pelagic_tint[2] > 190
            && pelagic_tint[2] > pelagic_tint[1] + 90
            && pelagic_tint[1] > pelagic_tint[0] + 40
            && pelagic_tint[3] < 140,
        "expected deep cobalt lower-clarity pelagic tint, got {pelagic_tint:?}"
    );
}

#[test]
fn chunk_column_and_halo_agree_voxel_for_voxel() {
    let src = AtollSource::standalone(1);
    let motu_xy = src.atoll.unwarped_xy(src.atoll.motus[0].b);
    let mc = [
        motu_xy[0].div_euclid(CHUNK_EDGE),
        motu_xy[1].div_euclid(CHUNK_EDGE),
    ];

    // Test a shoreline chunk (dry sand + wet sand + sea level + seabed), a central lagoon chunk,
    // and a deep pelagic water chunk.
    for coord in [
        ChunkCoord([mc[0], mc[1], 0]),
        ChunkCoord([mc[0], mc[1], -1]),
        ChunkCoord([0, 0, -1]),
        ChunkCoord([120, -120, -2]),
    ] {
        let mut ch = Chunk::default();
        src.chunk(coord, &mut ch);
        let base = coord.min_voxel().0;

        // Cross-check a 20 x 20 x 24 halo straddling brick boundaries inside and across the chunk.
        let h_min = [base[0] + 4, base[1] + 12, base[2] + 6];
        let h_size = [20, 20, 24];
        let mut halo = Halo::with_box(VoxelCoord(h_min), h_size);
        src.halo(&mut halo);

        let mut col_buf = [AIR; CHUNK_EDGE as usize];
        for dy in (0..CHUNK_EDGE).step_by(7) {
            for dx in (0..CHUNK_EDGE).step_by(7) {
                let (x, y) = (base[0] + dx, base[1] + dy);
                src.column([x, y], base[2]..base[2] + CHUNK_EDGE, &mut col_buf);
                for dz in 0..CHUNK_EDGE {
                    let b = [dx / BRICK_EDGE, dy / BRICK_EDGE, dz / BRICK_EDGE];
                    let l = [dx % BRICK_EDGE, dy % BRICK_EDGE, dz % BRICK_EDGE];
                    let slot = (b[0] + 8 * (b[1] + 8 * b[2])) as usize;
                    let from_chunk = ch.brick(slot).get(index_in_brick(l));
                    let from_col = col_buf[dz as usize];
                    let p = [x, y, base[2] + dz];
                    assert_eq!(from_chunk, from_col, "chunk vs column mismatch at {p:?}");
                    assert_eq!(
                        from_chunk,
                        src.material(p),
                        "chunk vs material mismatch at {p:?}"
                    );
                    if (0..3).all(|k| p[k] >= h_min[k] && p[k] < h_min[k] + h_size[k]) {
                        assert_eq!(
                            from_chunk,
                            halo.get(VoxelCoord(p)),
                            "chunk vs halo mismatch at {p:?}"
                        );
                    }
                }
            }
        }

        for hz in 0..h_size[2] {
            for hy in 0..h_size[1] {
                for hx in 0..h_size[0] {
                    let p = [h_min[0] + hx, h_min[1] + hy, h_min[2] + hz];
                    assert_eq!(halo.get(VoxelCoord(p)), src.material(p), "halo at {p:?}");
                }
            }
        }
    }
}

#[test]
fn coarse_chunk_calls_chunk_zero_times_and_exceeds_ninety_percent_uniform_on_pelagic() {
    let src = AtollSource::standalone(1);
    AtollSource::reset_chunk_calls();

    let mut out = Chunk::default();
    for level in 1..=3u8 {
        let span = CHUNK_EDGE << level;
        let pelagic_c = (8_192i32).div_euclid(span);
        let mut total = 0usize;
        let mut uniform = 0usize;

        // Sweep pelagic air and water clip stacks across all 4 horizons (`cz` from `-2..=19`:
        // pelagic water layers below `SEA_LEVEL_Z = 0`, surface layer `0`, and sky layers above).
        for [cx, cy] in [
            [pelagic_c, 0],
            [-pelagic_c - 1, 0],
            [0, pelagic_c],
            [0, -pelagic_c - 1],
        ] {
            for cz in -2..=19 {
                total += 1;
                let fill =
                    src.coarse_chunk(ClipCoord::new(level, [cx, cy, cz]), MipRule::Half, &mut out);
                if matches!(fill, ClipFill::Uniform(_)) {
                    uniform += 1;
                }
                if cz >= 1 {
                    assert_eq!(
                        fill,
                        ClipFill::Uniform(AIR),
                        "level {level} pelagic sky cz={cz}"
                    );
                }
                if level <= 2 && cz == -1 {
                    assert_eq!(
                        fill,
                        ClipFill::Uniform(src.rows.water),
                        "level {level} pelagic sub-surface water cz=-1"
                    );
                }
                if cz == 0 {
                    // Surface clip chunk `cz == 0`: bottom cell `z = 0` holds `water` and cells
                    // above `z >= 1` hold `AIR` across levels 1..3 (matching SEA_LEVEL_Z = 0).
                    assert_eq!(fill, ClipFill::Cells);
                    let bottom_brick = out.brick(0);
                    assert_eq!(bottom_brick.get(index_in_brick([0, 0, 0])), src.rows.water);
                    assert_eq!(bottom_brick.get(index_in_brick([0, 0, 1])), AIR);
                    for slot in 0..CHUNK_BRICKS {
                        if brick_of_slot(slot)[2] >= 1 {
                            assert_eq!(*out.brick(slot), svet_world::layout::Brick::Uniform(AIR));
                        }
                    }
                }
            }
        }
        assert!(
            uniform * 100 > total * 90,
            "level {level}: expected > 90% ClipFill::Uniform on pelagic air/water chunks, got {uniform}/{total}"
        );
    }

    assert_eq!(
        AtollSource::chunk_calls(),
        0,
        "coarse_chunk must evaluate bathymetry directly and call chunk 0 times"
    );
}

#[test]
fn preview_writes_non_empty_bathymetry_water_tint_and_slice_pngs() {
    let src = AtollSource::standalone(1);
    let table = materials();
    let prv = preview::draw_stepped(&src, &table, [-4_800, -4_800, 96, 96], 100, SEA_LEVEL_Z);
    assert_eq!((prv.width, prv.height), (96, 96));

    // Verify all three buffers carry non-uniform, non-empty data.
    assert!(prv.bathymetry.iter().min() < prv.bathymetry.iter().max());
    assert!(prv.water_tint.chunks_exact(3).any(|c| c[2] > c[0] + 60));
    assert!(prv.slice.chunks_exact(3).any(|c| c != [0, 0, 0]));

    let pngs = prv.pngs();
    assert_eq!(
        pngs.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        ["bathymetry.png", "water_tint.png", "slice.png"]
    );
    for (name, bytes) in &pngs {
        assert!(
            bytes.len() > 128 && bytes.starts_with(&PNG_MAGIC),
            "{name} is not a valid non-empty PNG ({} B)",
            bytes.len()
        );
    }

    let surf = preview::surface_png(&src, &table, [-4_800, -4_800, 64, 64], 150);
    assert!(surf.len() > 128 && surf.starts_with(&PNG_MAGIC));
}

#[test]
fn atoll_one_thread_matches_four_threads_and_pins_hash_vector() {
    let src = AtollSource::standalone(1);
    let table = materials();
    let motu_xy = src.atoll.unwarped_xy(src.atoll.motus[0].b);
    let c0 = [
        motu_xy[0].div_euclid(CHUNK_EDGE),
        motu_xy[1].div_euclid(CHUNK_EDGE),
        -1,
    ];
    let extent = ChunkExtent::new(c0, [c0[0] + 2, c0[1] + 2, 1]);
    let coords = extent.coords();
    assert_eq!(coords.len(), 8);

    // 1-thread sequential generation.
    let mut h_seq = Fnv1a::default();
    let seq_hashes: Vec<u64> = coords
        .iter()
        .map(|&cc| {
            let mut ch = Chunk::default();
            src.chunk(cc, &mut ch);
            let ch_h = chunk_hash(&ch);
            h_seq.write(&ch_h.to_le_bytes());
            ch_h
        })
        .collect();

    // 4-thread parallel generation in reverse order + World::generate.
    let par_hashes: Vec<u64> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4usize)
            .map(|t| {
                let coords = &coords;
                let src = &src;
                s.spawn(move || {
                    coords
                        .iter()
                        .enumerate()
                        .rev()
                        .skip(t)
                        .step_by(4)
                        .map(|(idx, &cc)| {
                            let mut ch = Chunk::default();
                            src.chunk(cc, &mut ch);
                            (idx, chunk_hash(&ch))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut out = vec![0u64; coords.len()];
        for w in workers {
            for (idx, h) in w.join().expect("worker") {
                out[idx] = h;
            }
        }
        out
    });
    assert_eq!(
        seq_hashes, par_hashes,
        "1-thread vs 4-thread chunk hashes differ"
    );

    let world = World::generate(extent, &src, &table);
    let world_hash = world.voxel_hash();
    h_seq.write(&world_hash.to_le_bytes());

    for level in 1..=3u8 {
        let at = ClipCoord::new(level, [0, 0, 0]);
        let mut clip = Chunk::default();
        match src.coarse_chunk(at, MipRule::Half, &mut clip) {
            ClipFill::Uniform(m) => {
                h_seq.write(&[1u8]);
                h_seq.write(&m.to_le_bytes());
            }
            ClipFill::Cells => {
                h_seq.write(&[2u8]);
                h_seq.write(&chunk_hash(&clip).to_le_bytes());
            }
            ClipFill::Unsupported => panic!("atoll coarse_chunk must be supported"),
        }
    }
    let digest = h_seq.finish();

    // Seed 2 produces a distinct world.
    let world2 = World::generate(extent, &AtollSource::standalone(2), &table);
    assert_ne!(world_hash, world2.voxel_hash(), "seeds 1 and 2 must differ");

    println!("atoll phase 1 vector: {digest:#018x}");
    assert_eq!(digest, ATOLL_PHASE1_VECTOR);
}

const ATOLL_PHASE1_VECTOR: u64 = 0x96b7_33bd_e2a6_231a;
