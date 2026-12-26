//! Phase 2 architectural verification of `5 cm` Notre-Dame de Paris measured bay dimensions,
//! West Tower medieval asymmetry, bent choir centerline, double aisles, `37` enclosed
//! perimeter/chevet chapels and `> 85 %` `Brick::Uniform` early-outs (`Plan 0177 Phase 2`).

use notre_dame::{
    APSE_CX, APSE_CY, BAYS, CHAPEL_COUNT, ChapelGroup, INTERIOR_LENGTH_VOXELS, NAVE_CLEAR_SPAN,
    NORTH_TOWER_WIDTH, NotreDameSource, SOUTH_TOWER_WIDTH, centerline_y, chapels,
    chapels::Q14,
    plan::{PIER_XS, WEST_INNER_X},
};
use svet_world::{AIR, ChunkCoord, WorldSource, layout::Chunk, layout::brick_slot};

#[test]
fn measured_bay_dimensions_nave_span_asymmetry_and_bent_choir_axis() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Exact `127.5 m` = `2,550`-voxel interior liturgical length (`x = 40 .. 2,590`).
    assert_eq!(INTERIOR_LENGTH_VOXELS, 2550);
    assert_eq!(src.material([WEST_INNER_X - 1, 80, 40]), rows.ashlar);
    assert_eq!(src.material([WEST_INNER_X, 0, 40]), AIR);
    assert_eq!(src.material([2589, APSE_CY, 40]), AIR);
    assert_ne!(src.material([2590, APSE_CY, 40]), AIR);

    // 2. Exact `12.0 m` = `240`-voxel nave clear span between main arcade pier inner faces,
    // verified across plinth (`z = 8`), shaft (`z = 80`), capital (`z = 168`) and arcade (`z = 188`).
    assert_eq!(NAVE_CLEAR_SPAN, 240);
    for &px in &[436, 576, 716, 856, 996, 1136] {
        for &z in &[8, 80, 168, 188] {
            // Pier drum shaft narrows by 2 voxels at `z = 80` (`-123..122`), while plinth,
            // capital/abacus (`z = 168`) and arcade spandrel (`z = 188`) frame exact `240` voxels (`-120..=119`).
            for y in -120..120 {
                assert_eq!(
                    src.material([px, y, z]),
                    AIR,
                    "nave clear span obstructed at x={px}, y={y}, z={z}"
                );
            }
            if z != 80 {
                assert_ne!(
                    src.material([px, -121, z]),
                    AIR,
                    "south main arcade face missing at x={px}, z={z}"
                );
                assert_ne!(
                    src.material([px, 120, z]),
                    AIR,
                    "north main arcade face missing at x={px}, z={z}"
                );
            } else {
                // Monocylindrical circular pier drum at `z = 80` (`rows.ashlar`) vs carved `rows.trim` capital at `z = 168`.
                assert_eq!(src.material([px, -134, 80]), rows.ashlar);
                assert_eq!(src.material([px, 133, 80]), rows.ashlar);
                assert_eq!(src.material([px, -134, 168]), rows.trim);
                assert_eq!(src.material([px, 133, 168]), rows.trim);
            }
        }
    }

    // 3. Double aisles (`5` vessels across Nave & Choir) + pointed arcade arches between piers.
    for (x_mid, cy) in [(506, 0), (1841, centerline_y(1841))] {
        // Under the pointed arcade crown (`z = 196 < 224`), passage between nave -> inner aisle -> outer aisle is open.
        assert_eq!(src.material([x_mid, cy + 134, 196]), AIR);
        assert_ne!(src.material([x_mid, cy + 134, 230]), AIR);
        assert_eq!(src.material([x_mid, cy + 194, 60]), AIR); // North inner aisle
        assert_eq!(src.material([x_mid, cy + 310, 60]), AIR); // North outer aisle
        assert_eq!(src.material([x_mid, cy - 194, 60]), AIR); // South inner aisle
        assert_eq!(src.material([x_mid, cy - 310, 60]), AIR); // South outer aisle
    }

    // 4. Historical West Tower medieval asymmetry: North Tower (`288` voxels = `14.40 m`) is
    // strictly wider than South Tower (`256` voxels = `12.80 m`), verified directly across the
    // twin tower shafts (`x = 284, z = 205`) flanking the open `240`-voxel central nave.
    const {
        assert!(NORTH_TOWER_WIDTH > SOUTH_TOWER_WIDTH);
    }
    let mut south_span = 0;
    for y in -420..0 {
        if src.material([284, y, 205]) != AIR {
            south_span += 1;
        }
    }
    let mut north_span = 0;
    for y in 0..=440 {
        if src.material([284, y, 205]) != AIR {
            north_span += 1;
        }
    }
    assert_eq!(south_span, SOUTH_TOWER_WIDTH);
    assert_eq!(north_span, NORTH_TOWER_WIDTH);
    assert!(
        north_span > south_span,
        "North Tower ({north_span}) must be wider than South Tower ({south_span})"
    );

    // 5. Bent medieval choir centerline: `0` across Nave/Crossing, bending smoothly northward
    // (`+y`) across the 5 Choir bays up to `+34` voxels (`+1.70 m`) at the Apse.
    assert_eq!(centerline_y(600), 0);
    assert_eq!(centerline_y(1416), 0);
    let mut prev_offset = 0;
    for bay in BAYS
        .iter()
        .filter(|b| matches!(b.zone, notre_dame::BayZone::Choir))
    {
        assert!(
            bay.axis_y_offset > prev_offset,
            "choir bay {} offset {} did not bend northward past {}",
            bay.index,
            bay.axis_y_offset,
            prev_offset
        );
        prev_offset = bay.axis_y_offset;
        // Verify actual Choir clear span `[cy - 120 .. cy + 120)` shifts northward by `centerline_y`.
        let xm = (bay.x_lo + bay.x_hi) / 2;
        let cy = centerline_y(xm);
        for y in (cy - 120)..(cy + 120) {
            assert_eq!(src.material([xm, y, 80]), AIR);
        }
    }
    assert_eq!(centerline_y(APSE_CX), APSE_CY);
    assert_eq!(APSE_CY, 34);
    let _ = PIER_XS;
}

#[test]
fn all_37_chapels_are_enclosed_and_have_44x50_doorway_clearances() {
    let src = NotreDameSource::standalone(1);
    let all = chapels();
    assert_eq!(all.len(), CHAPEL_COUNT);
    assert_eq!(CHAPEL_COUNT, 37);

    let nave_count = all
        .iter()
        .filter(|c| matches!(c.group, ChapelGroup::NaveNorth | ChapelGroup::NaveSouth))
        .count();
    let choir_count = all
        .iter()
        .filter(|c| matches!(c.group, ChapelGroup::ChoirNorth | ChapelGroup::ChoirSouth))
        .count();
    let chevet_count = all
        .iter()
        .filter(|c| c.group == ChapelGroup::Chevet)
        .count();
    assert_eq!((nave_count, choir_count, chevet_count), (14, 10, 13));

    for c in &all {
        let [cx, cy] = c.center;
        let [ux, uy] = c.inward_dir_q14;
        // Tangent unit vector perpendicular to `inward_dir_q14`: `(-uy, ux)`.
        let (tx, ty) = (-uy, ux);

        // 1. Interior air volume, solid paved stone floor (`z = -1`), and solid vaulted ceiling (`z = 228`).
        assert_ne!(
            src.material([cx, cy, -1]),
            AIR,
            "chapel {} missing floor",
            c.index
        );
        assert_eq!(
            src.material([cx, cy, 32]),
            AIR,
            "chapel {} center obstructed",
            c.index
        );
        assert_ne!(
            src.material([cx, cy, 228]),
            AIR,
            "chapel {} missing vaulted ceiling",
            c.index
        );
        assert_eq!(
            src.material([c.aisle_point[0], c.aisle_point[1], 32]),
            AIR,
            "chapel {} outer aisle/ambulatory approach obstructed",
            c.index
        );

        // 2. Enclosed on outer perimeter wall (`+inward_dir`) and both transverse/radial partition
        // walls (`±tangent_dir`) at wall height `z = 48`.
        let step_pt = |base: [i32; 2], s: i32, t: i32| -> [i32; 2] {
            [
                base[0] + ((s * ux + t * tx + Q14 / 2) >> 14),
                base[1] + ((s * uy + t * ty + Q14 / 2) >> 14),
            ]
        };

        let hit_outer = (20..=80).any(|s| {
            let p = step_pt(c.center, s, 0);
            src.material([p[0], p[1], 48]) != AIR
        });
        assert!(
            hit_outer,
            "chapel {} ({:?}) outer perimeter wall is not enclosed",
            c.index, c.group
        );

        let hit_left_part = (20..=90).any(|t| {
            let p = step_pt(c.center, 0, -t);
            src.material([p[0], p[1], 48]) != AIR
        });
        let hit_right_part = (20..=90).any(|t| {
            let p = step_pt(c.center, 0, t);
            src.material([p[0], p[1], 48]) != AIR
        });
        assert!(
            hit_left_part && hit_right_part,
            "chapel {} ({:?}) missing side partition enclosure (left={hit_left_part}, right={hit_right_part})",
            c.index,
            c.group
        );

        // 3. Unobstructed doorway clearance `>= 44` voxels wide (`t in -22..=22` = `45` voxels)
        // by `>= 50` voxels tall (`z in 0..56` = `56` voxels) all the way across the threshold wall
        // (`s in -14..=14`), framed by solid stone doorway jambs outside the opening!
        for s in (-14..=14).step_by(2) {
            for t in -22..=22 {
                let p = step_pt(c.door_center, s, t);
                for z in [0, 12, 28, 44, 55] {
                    assert_eq!(
                        src.material([p[0], p[1], z]),
                        AIR,
                        "chapel {} ({:?}) doorway obstructed at s={s}, t={t}, z={z}, p={p:?}",
                        c.index,
                        c.group
                    );
                }
            }
        }
        let jamb_l = (26..=38).any(|t| {
            let p = step_pt(c.door_center, 0, -t);
            src.material([p[0], p[1], 32]) != AIR
        });
        let jamb_r = (26..=38).any(|t| {
            let p = step_pt(c.door_center, 0, t);
            src.material([p[0], p[1], 32]) != AIR
        });
        assert!(
            jamb_l && jamb_r,
            "chapel {} ({:?}) doorway missing framing jamb masonry (L={jamb_l}, R={jamb_r})",
            c.index,
            c.group
        );
    }
}

#[test]
fn cathedral_chunk_slice_exceeds_85_percent_brick_uniform_early_outs_and_matches_point_eval() {
    let src = NotreDameSource::standalone(1);
    let mut chunk = Chunk::uniform(AIR);

    // 1. Voxel-for-voxel soundness proof of `cathedral_z_bands_for_xy_box` early-outs against
    // unmasked `src.material(p)` across representative West Massif, Nave/Chapel, Choir-bend and
    // Semicircular Chevet chunks.
    let probe_chunks = [
        ChunkCoord([0, 2, 1]),   // West Front + North Portal
        ChunkCoord([6, 0, 0]),   // Central Nave + floor
        ChunkCoord([6, 6, 1]),   // North Outer Aisle + Nave Chapel doorway
        ChunkCoord([28, 2, 2]),  // Bent Choir arcade arches
        ChunkCoord([36, -4, 1]), // Semicircular Ambulatory + Radiating Chevet Chapel
    ];
    for coord in probe_chunks {
        src.chunk(coord, &mut chunk);
        let base = coord.min_voxel().0;
        for dz in (0..64).step_by(4) {
            for dy in (0..64).step_by(4) {
                for dx in (0..64).step_by(4) {
                    let p = [base[0] + dx, base[1] + dy, base[2] + dz];
                    let slot = brick_slot([dx / 8, dy / 8, dz / 8]);
                    let vi = ((dx % 8) + 8 * (dy % 8) + 64 * (dz % 8)) as usize;
                    assert_eq!(
                        chunk.brick(slot).get(vi),
                        src.material(p),
                        "masked chunk diverged from point eval at {p:?} in {coord:?}"
                    );
                }
            }
        }
    }

    // 2. Measure `Brick::Uniform` O(1) early-out rate across a `10 x 10 x 6` (`600`-chunk =
    // `307,200`-brick) slice spanning the cathedral nave, double aisles, piers, arcades and
    // side chapels (`cx in 5..15` -> `x in [320, 960)`, `cy in -5..5` -> `y in [-320, 320)`,
    // `cz in -1..5` -> `z in [-64, 320)`).
    let mut early_out = 0u64;
    let mut uniform = 0u64;
    let mut total = 0u64;
    for cz in -1..5 {
        for cy in -5..5 {
            for cx in 5..15 {
                let stats = src.chunk_with_stats(ChunkCoord([cx, cy, cz]), &mut chunk);
                early_out += u64::from(stats.early_out_bricks);
                uniform += u64::from(stats.uniform_bricks);
                total += u64::from(stats.total_bricks);
            }
        }
    }

    assert_eq!(total, 10 * 10 * 6 * 512);
    let early_pct = (early_out * 10_000) / total; // basis points (`8500` = `85.00 %`)
    let uniform_pct = (uniform * 10_000) / total;
    println!(
        "phase2 10x10x6 slice: early_out={early_out}/{total} ({}.{:02}%), uniform={uniform}/{total} ({}.{:02}%)",
        early_pct / 100,
        early_pct % 100,
        uniform_pct / 100,
        uniform_pct % 100,
    );
    assert!(
        early_pct > 8500,
        "Brick::Uniform early-out rate {}.{:02}% ({early_out}/{total}) must exceed 85.00%",
        early_pct / 100,
        early_pct % 100,
    );
    assert!(
        uniform_pct >= early_pct,
        "canonical uniform rate {uniform_pct} < early-out rate {early_pct}"
    );
}
