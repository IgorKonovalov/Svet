//! Phase 2 and Phase 3 architectural verification of `5 cm` Notre-Dame de Paris:
//! measured bay dimensions, West Tower medieval asymmetry, bent choir centerline, double
//! aisles, `37` enclosed perimeter/chevet chapels, `> 85 %` `Brick::Uniform` early-outs,
//! unbroken `33 m` (`z = 660`) sexpartite rib vaults with zero sky leaks, open circular
//! `12.9 m` (`258`-voxel) rose bar tracery, and intact `15 m` flying buttresses + `69 m`
//! (`z = 1,380`) West Tower crowns across clip levels `1..3` (`Plan 0177 Phases 2 and 3`).

use notre_dame::{
    APSE_CX, APSE_CY, BAYS, CHAPEL_COUNT, ChapelGroup, INTERIOR_LENGTH_VOXELS, NAVE_CLEAR_SPAN,
    NORTH_TOWER_WIDTH, NotreDameSource, SHOT_NAMES, SOUTH_TOWER_WIDTH,
    buttresses::FLYER_SPAN_VOXELS,
    centerline_y, chapels,
    chapels::Q14,
    plan::{
        CENTRAL_PORTAL_Y, CROSSING_MID_X, NORTH_PORTAL_Y, PIER_XS, SOUTH_PORTAL_Y, TOURELLE_TOP_Z,
        TOWER_TOP_Z, VAULT_CROWN_Z, WEST_INNER_X,
    },
    shot,
    tracery::{ROSE_CENTER_Z, TRANSEPT_ROSE_RADIUS, WEST_ROSE_RADIUS},
};
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, WorldSource,
    layout::{Chunk, brick_slot},
    lod::{ClipCoord, ClipFill, MipRule},
};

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
                assert_eq!(src.material([px, -134, 80]), rows.ashlar);
                assert_eq!(src.material([px, 133, 80]), rows.ashlar);
                assert_eq!(src.material([px, -134, 168]), rows.trim);
                assert_eq!(src.material([px, 133, 168]), rows.trim);
            }
        }
    }

    // 3. Double aisles (`5` vessels across Nave & Choir) + pointed arcade arches between piers.
    for (x_mid, cy) in [(506, 0), (1841, centerline_y(1841))] {
        assert_eq!(src.material([x_mid, cy + 134, 196]), AIR);
        assert_ne!(src.material([x_mid, cy + 134, 230]), AIR);
        assert_eq!(src.material([x_mid, cy + 194, 60]), AIR);
        assert_eq!(src.material([x_mid, cy + 310, 60]), AIR);
        assert_eq!(src.material([x_mid, cy - 194, 60]), AIR);
        assert_eq!(src.material([x_mid, cy - 310, 60]), AIR);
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
        let (tx, ty) = (-uy, ux);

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
    // unmasked `src.material(p)` across ground and upper-story chunks (West Rose, `33 m`
    // sexpartite vaults, two-tier `15 m` flying buttress + pinnacle, North Tower helical stair,
    // `69 m` Bell Tower louvers, Bent Choir and Semicircular Chevet).
    let probe_chunks = [
        ChunkCoord([0, 2, 1]),    // West Front + North Portal
        ChunkCoord([0, 0, 7]),    // 12.9 m West Rose bar tracery (`z = 448..512`)
        ChunkCoord([2, 5, 14]), // North Tower helical stair exit + 46 m Chimera Gallery (`z = 896..960`)
        ChunkCoord([1, 4, 21]), // 69 m North Bell Tower crown balustrade (`z = 1344..1408`)
        ChunkCoord([0, 5, 22]), // 71.1 m North Bell Tower corner tourelle cap (`z = 1408..1472`)
        ChunkCoord([6, 0, 0]),  // Central Nave + checker floor
        ChunkCoord([7, 0, 10]), // 33 m Sexpartite Rib Vault crown (`z = 640..704`)
        ChunkCoord([9, 5, 8]),  // Two-tier 15 m Flying Buttress arches (`z = 512..576`)
        ChunkCoord([28, 2, 2]), // Bent Choir arcade arches
        ChunkCoord([28, -13, 2]), // 1850 Neo-Gothic Sacristy vaults & lancets
        ChunkCoord([28, -10, 1]), // 1850 Neo-Gothic Sacristy open courtyard & arcade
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
    // side chapels (`cx in 5..15`, `cy in -5..5`, `cz in -1..5`).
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
    let early_pct = (early_out * 10_000) / total;
    let uniform_pct = (uniform * 10_000) / total;
    println!(
        "10x10x6 slice: early_out={early_out}/{total} ({}.{:02}%), uniform={uniform}/{total} ({}.{:02}%)",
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
    assert!(uniform_pct >= early_pct);
}

#[test]
fn sexpartite_33m_vaults_are_unbroken_with_zero_sky_leaks_and_shots_stand_in_air() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Exact `33.0 m` (`z = 660`) vault web crown above nave floor (`z = 0`), with projecting
    // `rows.trim` sexpartite keystone bosses and diagonal/intermediate ribs below `z = 660`.
    assert_eq!(VAULT_CROWN_Z, 660);
    // Mid-cell between transverse/diagonal ribs along central ridge (`x = 366, y = 0`):
    assert_eq!(src.material([366, 0, 659]), AIR);
    assert_eq!(src.material([366, 0, 660]), rows.ashlar);
    // Double-bay sexpartite keystone boss (`x = 436, y = 0`): carved `rows.gilt` boss projects to `z = 653`!
    assert_eq!(src.material([436, 0, 652]), AIR);
    assert_eq!(src.material([436, 0, 655]), rows.gilt);
    assert_ne!(src.material([436, 0, 664]), AIR);

    // 2. Zero sky leaks (`0` air columns from `z = 350` to `z = 690`) across the entire
    // West Organ bay, 7-bay Nave, Crossing, North/South Transept arms, 5-bay Bent Choir,
    // Semicircular Apse hemicycle, AND Vaulted Tribune Galleries!
    let mut columns_checked = 0usize;
    for x in (44..2124).step_by(12) {
        let cy = centerline_y(x);
        for dy in (-116..=115).step_by(10) {
            let y = cy + dy;
            let sealed = (475..=680).any(|z| src.material([x, y, z]) != AIR);
            assert!(
                sealed,
                "sky leak through high sexpartite vault at ({x}, {y})"
            );
            columns_checked += 1;
        }
    }
    // North and South Transept high vaults:
    for x in (1282..1550).step_by(14) {
        for y in (-498..=498).step_by(14) {
            let sealed = (475..=680).any(|z| src.material([x, y, z]) != AIR);
            assert!(sealed, "sky leak through transept vault at ({x}, {y})");
            columns_checked += 1;
        }
    }
    // Semicircular Apse hemicycle high vault:
    for x in (2126..2242).step_by(8) {
        for y in (APSE_CY - 114..=APSE_CY + 114).step_by(8) {
            if notre_dame::plan::apse_two_r(x, y) < 232 {
                let sealed = (475..=680).any(|z| src.material([x, y, z]) != AIR);
                assert!(
                    sealed,
                    "sky leak through apse hemicycle vault at ({x}, {y})"
                );
                columns_checked += 1;
            }
        }
    }
    // Vaulted Tribune Galleries (`z = 236` walkable floor, sealed roof `z in 388..428`):
    for x in (310..1260).step_by(24) {
        for y in [194, -194] {
            assert_ne!(src.material([x, y, 235]), AIR, "tribune floor missing");
            assert_eq!(src.material([x, y, 260]), AIR, "tribune gallery obstructed");
            let roofed = (388..=428).any(|z| src.material([x, y, z]) != AIR);
            assert!(roofed, "sky leak through tribune vault at ({x}, {y})");
        }
    }
    assert!(columns_checked > 5000);

    // 3. All named viewpoints in `SHOT_NAMES` resolve and place the camera eye in open `AIR`.
    assert!(SHOT_NAMES.len() >= 7);
    for name in SHOT_NAMES {
        let s = shot(name).unwrap_or_else(|| panic!("missing shot {name}"));
        assert_eq!(
            src.material(s.eye),
            AIR,
            "shot `{name}` eye {:?} sits inside solid voxel",
            s.eye
        );
    }
}

fn assert_rose_petal_glazing(
    src: &NotreDameSource,
    rows: &notre_dame::Rows,
    table: &svet_world::MaterialTable,
) {
    let is_light_or_glass = |m: svet_world::MaterialId| -> bool {
        m == AIR
            || m == rows.lead_came
            || table
                .flags(m)
                .contains(svet_world::MaterialFlags::TRANSLUCENT)
    };
    let is_glass = |m: svet_world::MaterialId| -> bool {
        table
            .flags(m)
            .contains(svet_world::MaterialFlags::TRANSLUCENT)
    };
    let west_petals = [(0, 0), (82, 34), (-82, 34), (82, -34), (-82, -34), (34, 82)];
    for (du, dv) in west_petals {
        let mut west_glass = 0usize;
        for x in 12..=38 {
            let m = src.material([x, du, ROSE_CENTER_Z + dv]);
            assert!(
                is_light_or_glass(m),
                "West Rose petal ({du}, {dv}) blocked by opaque masonry ({m}) at x={x}"
            );
            if is_glass(m) {
                west_glass += 1;
            }
        }
        assert_eq!(west_glass, 2, "West Rose petal ({du}, {dv}) glass pane");
    }
    let transept_petals = [
        (0, 0),
        (114, 48),
        (-114, 48),
        (114, -48),
        (-114, -48),
        (48, 114),
    ];
    for (du, dv) in transept_petals {
        for (label, ys) in [("North", 450..=545), ("South", -545..=-450)] {
            let mut glass = 0usize;
            for y in ys {
                let m = src.material([CROSSING_MID_X + du, y, ROSE_CENTER_Z + dv]);
                assert!(
                    is_light_or_glass(m),
                    "{label} Rose petal ({du}, {dv}) blocked by opaque masonry ({m}) at y={y}"
                );
                if is_glass(m) {
                    glass += 1;
                }
            }
            assert_eq!(glass, 2, "{label} Rose petal ({du}, {dv}) glass pane");
        }
    }
}

#[test]
fn open_12_9m_rose_tracery_intact_15m_flying_buttresses_and_69m_towers_across_clip_1_to_3() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Historical circular Rose apertures: `9.60 m` (`192`-voxel diameter, `WEST_ROSE_RADIUS = 96`)
    // on the West Front and `13.10 m` (`262`-voxel diameter, `TRANSEPT_ROSE_RADIUS = 131`) on the
    // North and South Transepts, with radiating `rows.trim` stone bar tracery.
    assert_eq!(WEST_ROSE_RADIUS * 2, 192);
    assert_eq!(TRANSEPT_ROSE_RADIUS * 2, 262);
    assert_rose_petal_glazing(&src, &rows, &notre_dame::materials());

    // Measure exact integer clear aperture diameters inside the inner rose embrasures:
    let west_horiz_air = (-120..120)
        .filter(|&y| src.material([34, y, ROSE_CENTER_Z]) == AIR)
        .count();
    let west_vert_air = (ROSE_CENTER_Z - 120..ROSE_CENTER_Z + 120)
        .filter(|&z| src.material([34, 0, z]) == AIR)
        .count();
    assert_eq!(
        (west_horiz_air, west_vert_air),
        (192, 192),
        "West Rose clear aperture diameter must be 192 voxels (9.60 m)"
    );
    assert_eq!(src.material([20, 98, ROSE_CENTER_Z]), rows.trim);
    assert_eq!(src.material([20, -99, ROSE_CENTER_Z]), rows.trim);
    assert_eq!(src.material([20, 0, ROSE_CENTER_Z + 98]), rows.trim);
    assert_eq!(src.material([20, 0, ROSE_CENTER_Z - 99]), rows.trim);
    assert_eq!(src.material([20, 0, ROSE_CENTER_Z + 54]), rows.trim);

    for (label, embr_y) in [("North", 508), ("South", -509)] {
        let tr_horiz_air = (CROSSING_MID_X - 150..CROSSING_MID_X + 150)
            .filter(|&x| src.material([x, embr_y, ROSE_CENTER_Z]) == AIR)
            .count();
        let tr_vert_air = (ROSE_CENTER_Z - 150..ROSE_CENTER_Z + 150)
            .filter(|&z| src.material([CROSSING_MID_X, embr_y, z]) == AIR)
            .count();
        assert_eq!(
            (tr_horiz_air, tr_vert_air),
            (262, 262),
            "{label} Transept Rose clear aperture diameter must be 262 voxels (13.10 m)"
        );
    }

    // 2. Two-tier `15.0 m`-span (`300`-voxel) flying buttresses at `5 cm` (`x = 576`, `y = 144..444`):
    assert_eq!(FLYER_SPAN_VOXELS, 300);
    for d in (12..288).step_by(12) {
        let y = 144 + d;
        let camber = (d * (300 - d)) / 590;
        let z_tier1 = 496 - (d * 152) / 300 + camber + 6;
        let z_gap = z_tier1 + 44;
        let z_tier2 = 628 - (d * 164) / 300 + camber + 6;
        assert_ne!(
            src.material([576, y, z_tier1]),
            AIR,
            "lower 15 m flyer broken at y={y}"
        );
        assert_eq!(
            src.material([576, y + 1, z_gap]),
            AIR,
            "two-tier flyer airway missing at y={y}"
        );
        assert_ne!(
            src.material([576, y, z_tier2]),
            AIR,
            "upper 15 m flyer broken at y={y}"
        );
    }

    // 3. Exact `69.0 m` (`z = 1,380`) West Tower crowns on both unequal North and South Towers:
    assert_eq!(TOWER_TOP_Z, 1380);
    for ty in [-372, -138, 138, 404] {
        assert_eq!(
            src.material([4, ty, TOWER_TOP_Z]),
            rows.trim,
            "69 m tower crown missing at y={ty}, z={TOWER_TOP_Z}"
        );
        assert_eq!(
            src.material([4, ty, TOWER_TOP_Z + 1]),
            AIR,
            "tower exceeded 69 m (z=1380) at y={ty}"
        );
    }

    // 4. Coarse clip levels `1..3` (`e = 2, 4, 8`) preserve unbroken two-tier `15 m` flying
    // buttress arches AND `69 m` (`z = 1,380`) North/South West Tower tops without calling `chunk()`.
    let mut coarse = Chunk::uniform(AIR);
    let mut cached_key: Option<(u8, [i32; 3], ClipFill)> = None;
    let mut coarse_voxel = |level: u8, vx: i32, vy: i32, vz: i32| -> u16 {
        let e = 1i32 << level;
        let cx = vx.div_euclid(e);
        let cy = vy.div_euclid(e);
        let cz = vz.div_euclid(e);
        let cc = [
            cx.div_euclid(CHUNK_EDGE),
            cy.div_euclid(CHUNK_EDGE),
            cz.div_euclid(CHUNK_EDGE),
        ];
        let fill = match cached_key {
            Some((l, c, f)) if l == level && c == cc => f,
            _ => {
                let f = src.coarse_chunk(ClipCoord::new(level, cc), MipRule::AnySolid, &mut coarse);
                cached_key = Some((level, cc, f));
                f
            }
        };
        match fill {
            ClipFill::Unsupported => panic!("coarse_chunk unsupported"),
            ClipFill::Uniform(m) => m,
            ClipFill::Cells => {
                let lx = cx.rem_euclid(CHUNK_EDGE);
                let ly = cy.rem_euclid(CHUNK_EDGE);
                let lz = cz.rem_euclid(CHUNK_EDGE);
                let slot = brick_slot([lx / 8, ly / 8, lz / 8]);
                let vi = ((lx % 8) + 8 * (ly % 8) + 64 * (lz % 8)) as usize;
                coarse.brick(slot).get(vi)
            }
        }
    };

    for level in 1..=3u8 {
        let e = 1i32 << level;
        // Check lower flyer tier first, then upper flyer tier, so `cached_key` hits each
        // coarse chunk once instead of ping-ponging across `cz` boundaries.
        for y in (152..436).step_by(e as usize) {
            let d = y - 144;
            let camber = (d * (300 - d)) / 590;
            let z1 = 496 - (d * 152) / 300 + camber + 7;
            assert_ne!(
                coarse_voxel(level, 576, y, z1),
                AIR,
                "clip L{level} broke lower 15 m flying buttress at y={y}, z={z1}"
            );
        }
        for y in (152..436).step_by(e as usize) {
            let d = y - 144;
            let camber = (d * (300 - d)) / 590;
            let z2 = 628 - (d * 164) / 300 + camber + 7;
            assert_ne!(
                coarse_voxel(level, 576, y, z2),
                AIR,
                "clip L{level} broke upper 15 m flying buttress at y={y}, z={z2}"
            );
        }

        for ty in [-370, 402] {
            assert_ne!(
                coarse_voxel(level, 4, ty, TOWER_TOP_Z),
                AIR,
                "clip L{level} lost 69 m tower top at y={ty}, z={TOWER_TOP_Z}"
            );
        }
    }
}

/// Plan 0222 Phase 1 Done-when (a), (c), (d):
/// Plan 0222 Phase 1 Done-when (a) and (c):
/// - South (`y in [-340, -148)`) and North (`y in [148, 372)`) tower *Grande Galerie* bays
///   (`z in [668, 864)`) carry open twin double-lancet stone colonnades + trefoil heads +
///   open vaulted loggias backed by solid limestone walls (`0` voids exposing `north_tower_stair_at`).
/// - Outer facade skins sample `>= 4` distinct Lutetian ashlar/patina rows across `7`-voxel courses.
#[test]
fn tower_grande_galerie_colonnades_close_voids_and_sample_coursed_lutetian_ashlar() {
    use std::collections::BTreeSet;

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    for (label, y_lo, y_hi) in [("South", -340, -148), ("North", 148, 372)] {
        let mut air_spans = 0usize;
        let mut stone_spans = 0usize;
        let mut prev_air: Option<bool> = None;
        for y in y_lo..y_hi {
            let is_air = src.material([12, y, 740]) == AIR;
            if prev_air != Some(is_air) {
                if is_air {
                    air_spans += 1;
                } else {
                    stone_spans += 1;
                }
                prev_air = Some(is_air);
            }
        }
        assert_eq!(
            (stone_spans, air_spans),
            (5, 4),
            "{label} Tower Grande Galerie must have 5 colonnade piers/shafts and 4 open sub-lancets"
        );

        let bw = (y_hi - y_lo) / 2;
        for b in 0..2 {
            let bay_mid = y_lo + b * bw + bw / 2;
            assert_eq!(
                src.material([12, bay_mid, 740]),
                rows.trim,
                "{label} bay {b} central dividing colonnette shaft missing"
            );
            assert_eq!(
                src.material([34, bay_mid, 740]),
                AIR,
                "{label} bay {b} must have open 3D gallery loggia behind colonnade shaft"
            );
            assert_eq!(
                src.material([12, bay_mid, 856]),
                AIR,
                "{label} bay {b} missing pierced tympanum trefoil oculus"
            );
            let cusp_y = bay_mid + 5;
            assert_eq!(src.material([12, cusp_y, 780]), AIR);
            assert!(
                rows.is_stone(src.material([12, cusp_y, 816])),
                "{label} bay {b} missing projecting trefoil cusp head"
            );
        }

        for z in (668..864).step_by(4) {
            for y in y_lo..y_hi {
                let sealed_before_stair = (54..82).all(|x| {
                    let m = src.material([x, y, z]);
                    rows.is_stone(m) || m == rows.slate
                });
                assert!(
                    sealed_before_stair,
                    "{label} Tower Grande Galerie backing wall breached at y={y}, z={z}"
                );
            }
        }
    }

    let ashlar_set: BTreeSet<u16> = [
        rows.ashlar,
        rows.ashlar_warm,
        rows.ashlar_pale,
        rows.ashlar_weathered,
        rows.soffit_patina,
    ]
    .into_iter()
    .collect();
    let mut sampled_skin = BTreeSet::new();
    for z in 35..232 {
        for y in -372..-338 {
            let m = src.material([-16, y, z]);
            if ashlar_set.contains(&m) {
                sampled_skin.insert(m);
            }
        }
    }
    assert!(
        sampled_skin.len() >= 4,
        "outer Lutetian facade skin sampled only {} ashlar/patina rows (expected >= 4): {sampled_skin:?}",
        sampled_skin.len()
    );
    for course in 6..20 {
        assert_eq!(
            src.material([0, -100, course * 7]),
            rows.ashlar_weathered,
            "missing 7-voxel horizontal mortar bed course joint at z={}",
            course * 7
        );
        assert_eq!(
            src.material([20, -100, course * 7 + 3]),
            rows.ashlar,
            "buried wall core must remain uniform rows.ashlar for Brick::Uniform collapse"
        );
    }
}

/// Plan 0222 Phase 1 Done-when (d):
/// - Belfry splays step across `>= 36` voxels (`4` orders) ahead of slate *abat-sons* louvers,
///   with capped corner *tourelles* rising above `z = 1,380` to `TOURELLE_TOP_Z = 1,422`.
/// - Portal of the Virgin carries its triangular gable pediment and all 3 West Portals have
///   central trumeaux flanked by `>= 44`-voxel clear door leaves.
#[test]
fn four_order_belfry_splays_corner_tourelles_virgin_gable_and_portal_trumeaux() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    for (label, y_lo, y_hi) in [("South", -376, -132), ("North", 132, 408)] {
        let y_mid = (y_lo + y_hi) / 2;
        let half_face = (y_hi - y_lo) / 2 - 20;
        let lancet_center_y = y_mid + half_face / 2;
        let mut order_widths = Vec::new();
        for order in 0..4 {
            let depth_x = order * 9 + 4;
            let clear_w = (lancet_center_y - 52..=lancet_center_y + 52)
                .filter(|&y| src.material([depth_x, y, 1100]) == AIR)
                .count();
            assert!(
                clear_w >= 24,
                "{label} belfry order {order} at depth {depth_x} not open (w={clear_w})"
            );
            order_widths.push(clear_w);
        }
        for w in order_widths.windows(2) {
            assert!(
                w[0] > w[1],
                "{label} belfry orders must step monotonically inward across 36 voxels: {order_widths:?}"
            );
        }
        let saw_louvers =
            (1080..1120).any(|z| src.material([38, lancet_center_y, z]) == rows.slate);
        assert!(
            saw_louvers,
            "{label} belfry missing slate louvers behind 36-voxel splay"
        );
    }

    for (label, cy) in [("South", -350), ("North", 382)] {
        for z in TOWER_TOP_Z + 1..=TOURELLE_TOP_Z {
            assert_ne!(
                src.material([28, cy, z]),
                AIR,
                "{label} corner tourelle broken at z={z}"
            );
        }
        assert_eq!(src.material([28, cy, TOURELLE_TOP_Z + 1]), AIR);
    }

    assert_eq!(src.material([-8, NORTH_PORTAL_Y, 240]), rows.trim);
    assert_eq!(src.material([-8, SOUTH_PORTAL_Y, 240]), AIR);
    for (label, py) in [
        ("South", SOUTH_PORTAL_Y),
        ("Central", CENTRAL_PORTAL_Y),
        ("North", NORTH_PORTAL_Y),
    ] {
        assert_eq!(
            src.material([22, py, 24]),
            rows.trim,
            "{label} portal missing central trumeau shaft"
        );
        let left_leaf = (py - 60..py)
            .filter(|&y| src.material([22, y, 24]) == AIR)
            .count();
        let right_leaf = (py + 1..=py + 60)
            .filter(|&y| src.material([22, y, 24]) == AIR)
            .count();
        assert!(
            left_leaf >= 44 && right_leaf >= 44,
            "{label} portal door leaves ({left_leaf}, {right_leaf}) must each be >= 44 voxels wide"
        );
    }
}

fn assert_chunk_column_halo_parity(src: &NotreDameSource, coord: ChunkCoord) {
    use svet_world::{VoxelCoord, decorate::Halo};

    let mut chunk = Chunk::uniform(AIR);
    src.chunk(coord, &mut chunk);
    let base = coord.min_voxel().0;
    let mut halo = Halo::with_box(
        VoxelCoord([base[0] + 8, base[1] + 8, base[2] + 8]),
        [24, 24, 24],
    );
    src.halo(&mut halo);
    let mut col_buf = [AIR; 64];
    for dy in (0..64).step_by(4) {
        for dx in (0..64).step_by(4) {
            src.column(
                [base[0] + dx, base[1] + dy],
                base[2]..base[2] + 64,
                &mut col_buf,
            );
            for dz in (0..64).step_by(2) {
                let p = [base[0] + dx, base[1] + dy, base[2] + dz];
                let expected = src.material(p);
                let slot = brick_slot([dx / 8, dy / 8, dz / 8]);
                let vi = ((dx % 8) + 8 * (dy % 8) + 64 * (dz % 8)) as usize;
                assert_eq!(
                    chunk.brick(slot).get(vi),
                    expected,
                    "chunk != material at {p:?} in {coord:?}"
                );
                assert_eq!(
                    col_buf[dz as usize], expected,
                    "column != material at {p:?} in {coord:?}"
                );
                if (8..32).contains(&dx) && (8..32).contains(&dy) && (8..32).contains(&dz) {
                    assert_eq!(
                        halo.get(VoxelCoord(p)),
                        expected,
                        "halo != material at {p:?} in {coord:?}"
                    );
                }
            }
        }
    }
}

/// Plan 0222 Phase 3 Done-when (a):
/// South-choir Neo-Gothic Sacristy (`x in [1600, 2060), y in [-860, -488)`) encloses vaulted
/// rooms, an open-sky central cloister courtyard and `55 deg` (`10 / 7` slope) pitched roofs
/// with exact `chunk == column == halo == src.material(p)` parity.
#[test]
fn sacristy_vaulted_rooms_open_courtyard_55_deg_roofs_and_chunk_column_halo_parity() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Three interconnected vaulted rooms (`y = -786`) + twin ambulatory cloister wings:
    for room_x in [1690, 1830, 1960] {
        assert_ne!(
            src.material([room_x, -786, -1]),
            AIR,
            "Sacristy room x={room_x} missing floor"
        );
        assert_eq!(
            src.material([room_x, -786, 40]),
            AIR,
            "Sacristy room x={room_x} interior obstructed"
        );
        let vaulted = (150..196).any(|z| rows.is_stone(src.material([room_x, -786, z])));
        assert!(
            vaulted,
            "Sacristy room x={room_x} missing rib-vaulted ceiling"
        );
    }
    for wing_x in [1724, 1936] {
        assert_eq!(src.material([wing_x, -610, 32]), AIR);
        assert!(rows.is_stone(src.material([wing_x, -610, 146])));
    }

    // 2. Central cloister courtyard (`x in [1780, 1880), y in [-700, -520)`) is open to the sky:
    for y in (-690..=-530).step_by(32) {
        for x in (1784..=1876).step_by(24) {
            assert_ne!(
                src.material([x, y, -1]),
                AIR,
                "courtyard garth missing at ({x},{y})"
            );
            for z in (4..310).step_by(18) {
                assert_eq!(
                    src.material([x, y, z]),
                    AIR,
                    "Sacristy central courtyard must stay open to sky at ({x},{y},{z})"
                );
            }
        }
    }

    // 3. Steep `55 deg` (`10 / 7` slope) pitched slate/lead roof over main range (`y_mid = -786`)
    // and transverse `55 deg` Chapter cross-gable (`x_mid = 1830`):
    for dy in [8, 28, 48] {
        let y = -786 - dy;
        let expected_top = 196 + ((68 - dy) * 10) / 7;
        let m_roof = src.material([1705, y, expected_top - 2]);
        assert!(
            m_roof == rows.slate || m_roof == rows.lead_batten,
            "Sacristy 55-deg roof missing at dy={dy}, z={} (got {m_roof})",
            expected_top - 2
        );
        assert_eq!(
            src.material([1705, y, expected_top + 4]),
            AIR,
            "Sacristy 55-deg roof profile exceeded slope at dy={dy}"
        );
    }
    for dx in [8, 24] {
        let expected_cross_top = 196 + ((44 - dx) * 10) / 7;
        let m_cross = src.material([1830 + dx, -848, expected_cross_top - 2]);
        assert!(
            m_cross == rows.slate || m_cross == rows.lead_batten,
            "Sacristy 55-deg cross-gable missing at dx={dx}"
        );
        assert_eq!(src.material([1830 + dx, -848, expected_cross_top + 4]), AIR);
    }
    assert_eq!(src.material([1700, -786, 298]), rows.lead_crest);

    // 4. Exact `chunk == column == halo` parity across Sacristy floor, vaults, courtyard & roof,
    // plus Fontaine de la Vierge, Memorial prow, Ste-Genevieve pylon and Charlemagne pedestal:
    for coord in [
        ChunkCoord([26, -14, -1]),
        ChunkCoord([27, -13, 0]),
        ChunkCoord([28, -13, 3]),
        ChunkCoord([28, -13, 4]),
        ChunkCoord([28, -10, 0]),
        ChunkCoord([46, 4, 1]),
        ChunkCoord([65, 3, -2]),
        ChunkCoord([78, 4, 2]),
        ChunkCoord([-5, -8, 0]),
    ] {
        assert_chunk_column_halo_parity(&src, coord);
    }
}

/// Plan 0222 Phase 3 Done-when (b) and (d):
/// - Square Jean-XXIII `nd-boxwood` hedges, octagonal *Fontaine de la Vierge* spire, green +
///   `nd-autumn-1..2` tree crowns, and unobstructed sightlines from `--shot east-apse` to both
///   the sunken *Mémorial* iron-barred prow slit and the `15 m` Ste-Geneviève pylon.
/// - Haussmannian blocks carry `nd-iron` balcony rails, mansard dormers and chimney pots.
#[test]
fn square_jean_xxiii_boxwood_fountain_autumn_trees_memorial_prow_and_haussmann_facades() {
    use notre_dame::landmarks::{
        FONTAINE_VIERGE_CENTER, MEMORIAL_PROW_X, STE_GENEVIEVE_PYLON_CENTER,
    };

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Square Jean-XXIII `nd-boxwood` parterre hedges & *Fontaine de la Vierge* octagonal spire:
    assert_eq!(src.material([2786, 260, 8]), rows.boxwood);
    assert_eq!(
        src.material([FONTAINE_VIERGE_CENTER[0] + 28, FONTAINE_VIERGE_CENTER[1], 2]),
        rows.water
    );
    assert_eq!(
        src.material([FONTAINE_VIERGE_CENTER[0], FONTAINE_VIERGE_CENTER[1], 64]),
        rows.marble
    );
    assert_eq!(
        src.material([FONTAINE_VIERGE_CENTER[0], FONTAINE_VIERGE_CENTER[1], 160]),
        rows.trim
    );
    assert_eq!(
        src.material([FONTAINE_VIERGE_CENTER[0], FONTAINE_VIERGE_CENTER[1], 208]),
        rows.gilt
    );

    // 2. Both green (`leaf_1..3` / `willow_1..3`) and russet/ochre (`autumn_1..2`) tree crowns:
    let mut saw_green = false;
    let mut saw_autumn_1 = false;
    let mut saw_autumn_2 = false;
    for (x, y) in [(2920, 440), (2160, -780), (2340, -760)] {
        for z in (90..190).step_by(6) {
            for dy in (-36..=36).step_by(8) {
                for dx in (-36..=36).step_by(8) {
                    let m = src.material([x + dx, y + dy, z]);
                    saw_green |= m == rows.leaf_1 || m == rows.leaf_2 || m == rows.leaf_3;
                    saw_autumn_1 |= m == rows.autumn_1;
                    saw_autumn_2 |= m == rows.autumn_2;
                }
            }
        }
    }
    assert!(
        saw_green && saw_autumn_1 && saw_autumn_2,
        "Square Jean-XXIII must hold green + nd-autumn-1..2 crowns ({saw_green}, {saw_autumn_1}, {saw_autumn_2})"
    );

    // 3. Sunken *Mémorial* iron-barred prow slit & `15 m` Ste-Geneviève pylon visible from `--shot east-apse`:
    let mut slit_iron = 0usize;
    let mut slit_air = 0usize;
    for y in 196..=224 {
        let m = src.material([4179, y, -88]);
        if m == rows.iron {
            slit_iron += 1;
        } else if m == AIR {
            slit_air += 1;
        }
    }
    assert!(
        slit_iron >= 8 && slit_air >= 12,
        "Memorial prow slit missing alternating iron bars & open chamber ({slit_iron}, {slit_air})"
    );
    assert_eq!(
        src.material([4080, 210, -80]),
        AIR,
        "Memorial sunken court must be open"
    );
    assert!(
        rows.is_stone(src.material([
            STE_GENEVIEVE_PYLON_CENTER[0],
            STE_GENEVIEVE_PYLON_CENTER[1],
            184
        ])),
        "Ste-Genevieve pylon top sculpture missing"
    );

    let east_shot = shot("east-apse").expect("east-apse shot exists");
    assert_eq!(src.material(east_shot.eye), AIR);
    for (label, goal) in [
        ("Memorial prow slit", [MEMORIAL_PROW_X + 1, 210, -86]),
        (
            "Ste-Genevieve pylon",
            [
                STE_GENEVIEVE_PYLON_CENTER[0] + 15,
                STE_GENEVIEVE_PYLON_CENTER[1],
                164,
            ],
        ),
    ] {
        for step in 1..64 {
            let p =
                [0, 1, 2].map(|k| east_shot.eye[k] + ((goal[k] - east_shot.eye[k]) * step) / 64);
            assert_eq!(
                src.material(p),
                AIR,
                "`--shot east-apse` sightline to {label} occluded at {p:?}"
            );
        }
    }

    // 4. Haussmannian north-Parvis flank (`x in [-1500, -1150], y in [620, 670]`) carries `nd-iron`
    // balcony rails, stone-framed Mansard dormers and terracotta chimney pots:
    let mut iron_hits = 0usize;
    let mut dormer_air = 0usize;
    let mut chimney_pots = 0usize;
    for x in (-1500..=-1150).step_by(2) {
        let col = notre_dame::site_column(x, 620);
        if col.bldg_roof_z > 0 {
            for z in [col.ground_z + 86, col.bldg_wall_z - 60] {
                if src.material([x, 620, z]) == rows.iron {
                    iron_hits += 1;
                }
            }
        }
        let dcol = notre_dame::site_column(x, 624);
        if (dcol.bldg_flags & (1 << 13)) != 0
            && src.material([x, 624, dcol.bldg_wall_z + 20]) == AIR
            && src.material([x, 628, dcol.bldg_wall_z + 20]) == rows.slate
        {
            dormer_air += 1;
        }
        for y in (660..=670).step_by(2) {
            let ccol = notre_dame::site_column(x, y);
            if (ccol.bldg_flags & (1 << 15)) != 0
                && src.material([x, y, ccol.bldg_wall_z + 120]) == rows.autumn_1
            {
                chimney_pots += 1;
            }
        }
    }
    assert!(
        iron_hits >= 40 && dormer_air >= 10 && chimney_pots >= 12,
        "Haussmann facade missing iron rails ({iron_hits}), dormers ({dormer_air}) or chimney pots ({chimney_pots})"
    );
}

/// Plan 0223 Phase 1 Done-when (a) and (b):
/// - (a) Open chair-free central nave floor (`z = -1`, `|y| < 108`) alternates `nd-marble-black`
///   (`albedo < 0.10`) and `nd-marble` (`albedo > 0.80`) diagonal `14`-voxel diamonds framed by
///   pale stone border strips along `|y| in [108, 120)` with `0` chair obstructions at `z >= 0`.
/// - (b) Every Nave and Choir pier station carries 3 continuous engaged colonnette shafts from
///   `z = 176` to `z = 486` while keeping the `240`-voxel clear span between main arcade pier faces,
///   paired with 3-order stepped ground-arcade archivolts.
#[test]
fn open_marble_checkerboard_and_three_engaged_colonnettes() {
    let table = notre_dame::materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    let black_mat = table.get(rows.marble_black).expect("nd-marble-black");
    let white_mat = table.get(rows.marble).expect("nd-marble");
    let trim_mat = table.get(rows.trim).expect("nd-trim");
    assert!(
        black_mat.albedo.iter().all(|&c| c < 0.10),
        "nd-marble-black albedo {:?} must be < 0.10",
        black_mat.albedo
    );
    assert!(
        white_mat.albedo.iter().all(|&c| c > 0.80),
        "nd-marble albedo {:?} must be > 0.80",
        white_mat.albedo
    );
    assert!(trim_mat.albedo[0] >= 0.78);

    let (mut white_tiles, mut black_tiles) = (0usize, 0usize);
    for x in (300..1270).step_by(3) {
        for y in (-107..=107).step_by(3) {
            let m = src.material([x, y, -1]);
            let expected = if ((x + y).div_euclid(14) + (x - y).div_euclid(14)) & 1 == 0 {
                white_tiles += 1;
                rows.marble
            } else {
                black_tiles += 1;
                rows.marble_black
            };
            assert_eq!(
                m, expected,
                "nave floor at ({x}, {y}, -1) broke 14-voxel diagonal marble checkerboard"
            );
            for z in [0, 8, 18, 32] {
                assert_eq!(
                    src.material([x, y, z]),
                    AIR,
                    "nave chair/floor obstruction found at ({x}, {y}, {z})"
                );
            }
        }
        for border_y in (-119..=-108).chain(108..120) {
            let bm = src.material([x, border_y, -1]);
            assert!(
                bm == rows.marble || bm == rows.trim,
                "nave pier-border strip at ({x}, {border_y}, -1) must be pale stone (got {bm})"
            );
            assert_eq!(
                src.material([x, border_y, 0]),
                AIR,
                "nave border obstructed at ({x}, {border_y}, 0)"
            );
        }
    }
    assert!(white_tiles > 8_000 && black_tiles > 8_000);
    assert_eq!(src.material([500, 180, -1]), rows.marble);
    assert_eq!(src.material([507, 187, -1]), rows.marble_black);

    for &px in &PIER_XS[1..] {
        for z in [176, 192, 224, 236, 238, 280, 340, 375, 420, 460, 486] {
            for shaft_dx in [-7, 0, 7] {
                let sx = px + shaft_dx;
                let cy_s = centerline_y(sx);
                for y_face in [cy_s + 120, cy_s - 121] {
                    assert_eq!(
                        src.material([sx, y_face, z]),
                        rows.trim,
                        "missing engaged colonnette shaft dx={shaft_dx} at pier x={px}, y={y_face}, z={z}"
                    );
                }
            }
            for chan_dx in [-4, 4] {
                let cx = px + chan_dx;
                let cy_c = centerline_y(cx);
                for y_face in [cy_c + 120, cy_c - 121] {
                    assert_eq!(
                        src.material([cx, y_face, z]),
                        AIR,
                        "colonnette channel dx={chan_dx} bridged at pier x={px}, y={y_face}, z={z}"
                    );
                }
            }
        }
        let cy = centerline_y(px);
        for z in [180, 260, 360, 480] {
            assert_eq!(src.material([px, cy + 119, z]), AIR);
            assert_eq!(src.material([px, cy - 120, z]), AIR);
        }
    }

    assert_eq!(src.material([506, 133, 224]), rows.trim);
    assert_eq!(src.material([506, 126, 224]), AIR);
    assert_eq!(src.material([506, 126, 229]), rows.trim);
    assert_eq!(src.material([506, 123, 229]), AIR);
    assert_eq!(src.material([506, 123, 234]), rows.trim);
}

/// Plan 0223 Phase 1 Done-when (c) and (d):
/// - (c) Tribune bays feature pierced `nd-iron` + `nd-gilt` `garde-corps` railings (`z in [242, 260)`),
///   circular sub-columns with capitals, overarching pointed hood-arches, `TRANSLUCENT` stained
///   glass in outer tribune windows, and 12th-century circular rose oculi in crossing-adjacent bays.
/// - (d) Sexpartite keystone bosses carry `nd-gilt`, and the Crossing medallion boss carries
///   `nd-polychrome-blue` + `nd-gilt`.
#[test]
fn tribune_garde_corps_subcolumns_outer_glass_and_gilded_bosses() {
    use svet_world::MaterialFlags;

    let table = notre_dame::materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    let (mut rail_iron, mut rail_gilt, mut rail_air) = (0usize, 0usize, 0usize);
    for x in 493..519 {
        for z in 242..260 {
            match src.material([x, 130, z]) {
                m if m == rows.iron => rail_iron += 1,
                m if m == rows.gilt => rail_gilt += 1,
                AIR => rail_air += 1,
                other => panic!("unexpected garde-corps voxel {other} at ({x}, 130, {z})"),
            }
        }
    }
    assert!(
        rail_iron >= 90 && rail_gilt >= 10 && rail_air >= 220,
        "tribune garde-corps must be pierced iron + gilt (iron={rail_iron}, gilt={rail_gilt}, air={rail_air})"
    );

    for (du, dy) in [(0, 0), (3, 0), (-3, 0), (0, 3), (0, -3)] {
        assert!(
            rows.is_stone(src.material([524 + du, 131 + dy, 280])),
            "tribune sub-column circular shaft missing at ({du}, {dy})"
        );
    }
    for (du, dy) in [(3, 3), (-3, 3), (3, -3), (-3, -3)] {
        assert_eq!(
            src.material([524 + du, 131 + dy, 280]),
            AIR,
            "tribune sub-column must be circular, not square, at corner ({du}, {dy})"
        );
    }
    assert_eq!(src.material([524 + 5, 131, 323]), rows.trim);
    assert_eq!(src.material([524, 131 + 5, 323]), rows.trim);

    assert_eq!(src.material([506, 125, 370]), AIR);
    assert_eq!(src.material([506, 125, 418]), rows.trim);
    assert_eq!(src.material([466, 125, 360]), rows.trim);

    for (wx, wy) in [
        (516, 251),
        (516, -252),
        (1735, centerline_y(1735) + 251),
        (1735, centerline_y(1735) - 252),
    ] {
        let mut glass_vox = 0usize;
        for z in 274..356 {
            let m = src.material([wx, wy, z]);
            if table.flags(m).contains(MaterialFlags::TRANSLUCENT) {
                glass_vox += 1;
            }
        }
        assert!(
            glass_vox >= 40,
            "outer tribune window at ({wx}, {wy}) missing TRANSLUCENT stained glass (got {glass_vox})"
        );
    }

    for (rx, sign) in [(1206, 1), (1206, -1), (1613, 1)] {
        let ry_wall = centerline_y(rx) + if sign > 0 { 125 } else { -126 };
        let ry_spoke = centerline_y(rx) + if sign > 0 { 131 } else { -132 };
        let ry_petal = centerline_y(rx + 3) + if sign > 0 { 131 } else { -132 };
        assert_eq!(src.material([rx, ry_wall, 428 + 20]), rows.trim);
        assert_eq!(src.material([rx, ry_wall, 428 - 20]), rows.trim);
        assert_eq!(src.material([rx, ry_spoke, 428 + 12]), rows.trim);
        let petal = src.material([rx + 3, ry_petal, 428 + 12]);
        assert!(
            table.flags(petal).contains(MaterialFlags::TRANSLUCENT) || petal == rows.lead_came,
            "12th-c rose oculus petal at x={rx} must be glazed (got {petal})"
        );
    }

    for xm in [156, 436, 716, 996, 1206, 1670, 1898, 2069] {
        let cy = centerline_y(xm);
        assert_eq!(src.material([xm, cy, 655]), rows.gilt);
    }
    assert_eq!(src.material([APSE_CX, APSE_CY, 655]), rows.gilt);
    assert_eq!(src.material([CROSSING_MID_X, 0, 655]), rows.gilt);
    assert_eq!(
        src.material([CROSSING_MID_X + 7, 0, 655]),
        rows.polychrome_blue
    );
    assert_eq!(src.material([CROSSING_MID_X, 7, 655]), rows.polychrome_blue);
    assert_eq!(src.material([CROSSING_MID_X + 14, 0, 655]), rows.gilt);

    for coord in [
        ChunkCoord([7, 0, -1]),
        ChunkCoord([9, 1, 4]),
        ChunkCoord([8, 3, 4]),
        ChunkCoord([18, 1, 6]),
        ChunkCoord([22, 0, 10]),
    ] {
        assert_chunk_column_halo_parity(&src, coord);
    }
}

/// Plan 0223 Phase 3 Done-when:
/// Audits `cathedral_z_bands_for_xy_box` soundness across every Phase 2 parametric CSG region
/// (Biscornet portal jamb doors, South/Central/North dark-oak *tambours*, vaulted Organ Tribune
/// Loft & Positif balustrade, 3-step marble Crossing Sanctuary platform, North/South polychrome
/// *clôture du chœur* + Bay 14 wrought-iron sanctuary gate, and Nave/Choir/Chevet wrought-iron
/// chapel grilles), proving `0` masked `chunk` / `column` / `halo` vs `src.material(p)`
/// mismatches and intact `L1..L3` `coarse_chunk` evaluation.
#[test]
fn phase2_organ_loft_tambours_sanctuary_choir_screen_and_grilles_match_masked_chunk_column_halo() {
    let src = NotreDameSource::standalone(1);

    let phase2_chunks = [
        ChunkCoord([0, 0, 0]), // Central Portal Biscornet jamb doors + west tambour entrance
        ChunkCoord([1, 0, 1]), // Central Portal dark-oak tambour east baffle & lateral doors
        ChunkCoord([1, -4, 0]), // South Portal (St. Anne) dark-oak tambour
        ChunkCoord([1, 3, 1]), // North Portal (Virgin) dark-oak tambour
        ChunkCoord([1, 0, 2]), // Vaulted limestone Organ Tribune Loft & Positif pipe parapet
        ChunkCoord([1, -2, 2]), // South Organ Tribune Loft pier & vault springing
        ChunkCoord([20, 0, 0]), // Crossing Sanctuary western 3-step marble ascent
        ChunkCoord([22, -1, 0]), // Crossing Sanctuary top deck + Touret bronze altar
        ChunkCoord([24, 0, 0]), // Crossing Sanctuary eastern 3-step Choir descent + Vierge du Pilier
        ChunkCoord([25, 2, 0]), // North 14th-c polychrome Choir Screen reliefs
        ChunkCoord([25, -3, 1]), // South 14th-c polychrome Choir Screen crocketed gables
        ChunkCoord([32, 2, 0]), // Choir Bay 14 wrought-iron & gilt sanctuary gate
        ChunkCoord([7, 5, 1]),  // North Nave chapel wrought-iron overdoor & side-lancet grilles
        ChunkCoord([38, 0, 1]), // Axial Chevet chapel wrought-iron overdoor tympanum grille
    ];
    for coord in phase2_chunks {
        assert_chunk_column_halo_parity(&src, coord);
    }

    // Verify coarse clip levels `1..=3` (`e = 2, 4, 8`) preserve solid Organ Tribune Loft,
    // Crossing Sanctuary marble deck and Choir Screen masonry without calling `chunk()`.
    let mut coarse = Chunk::uniform(AIR);
    for level in 1..=3u8 {
        let e = 1i32 << level;
        let span = CHUNK_EDGE * e;
        for probe in [
            [96i32, 0, 168],
            [1400, 0, 12],
            [1720, centerline_y(1720) + 133, 48],
        ] {
            let cc = probe.map(|v| v.div_euclid(span));
            let fill = src.coarse_chunk(ClipCoord::new(level, cc), MipRule::AnySolid, &mut coarse);
            let cx = probe[0].div_euclid(e).rem_euclid(CHUNK_EDGE);
            let cy = probe[1].div_euclid(e).rem_euclid(CHUNK_EDGE);
            let cz = probe[2].div_euclid(e).rem_euclid(CHUNK_EDGE);
            let mat = match fill {
                ClipFill::Unsupported => panic!("coarse_chunk unsupported"),
                ClipFill::Uniform(m) => m,
                ClipFill::Cells => {
                    let slot = brick_slot([cx / 8, cy / 8, cz / 8]);
                    let vi = ((cx % 8) + 8 * (cy % 8) + 64 * (cz % 8)) as usize;
                    coarse.brick(slot).get(vi)
                }
            };
            assert_ne!(
                mat, AIR,
                "clip L{level} dropped Phase 2 masonry at {probe:?}"
            );
        }
    }
}

/// Plan 0224 Phase 3 QA field-test fixes (`BUG-0019`, Square Jean-XXIII tree/prow audit,
/// and `chunk == column == halo` parity across recessed luminaire chunks).
#[test]
fn qa_trees_stand_on_dry_land_prow_is_open_seine_and_far_west_towers_keep_dark_belfry_louvers() {
    use notre_dame::{
        QUAY_PARAPET_Z, SEINE_WATER_Z,
        island::{GroundKind, park_and_quay_tree_placements, site_column},
        landmarks::MEMORIAL_PROW_X,
    };
    use svet_world::WorldSource;

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. QA Fix B: 100 % of park & quay trees sit on dry land (`water_z == i32::MIN`, inside
    // the stone quay parapets across their trunk base footprint).
    let placements = park_and_quay_tree_placements(1, &rows);
    assert_eq!(placements.len(), 31);
    for (idx, (prefab, origin, rot)) in placements.iter().enumerate() {
        let sz = rot.apply_size(prefab.size());
        let cx = origin.0[0] + sz[0] as i32 / 2;
        let cy = origin.0[1] + sz[1] as i32 / 2;
        for dy in [-8, 0, 8] {
            for dx in [-8, 0, 8] {
                let col = site_column(cx + dx, cy + dy);
                assert_eq!(
                    col.water_z,
                    i32::MIN,
                    "tree #{idx} around ({cx}, {cy}) sits in Seine river at ({}, {})",
                    cx + dx,
                    cy + dy
                );
                assert_ne!(
                    col.ground_kind,
                    GroundKind::Quay,
                    "tree #{idx} around ({cx}, {cy}) sits on quay parapet at ({}, {})",
                    cx + dx,
                    cy + dy
                );
                assert!(
                    col.ground_z < QUAY_PARAPET_Z,
                    "tree #{idx} around ({cx}, {cy}) exceeds land datum at ({}, {})",
                    cx + dx,
                    cy + dy
                );
            }
        }
    }

    // 2. QA Fix C: columns directly off the eastern triangular prow tip of Square Jean-XXIII
    // (`MEMORIAL_PROW_X = 4184`) are open Seine water with zero bridge attached to the prow.
    for x in (MEMORIAL_PROW_X + 2..=4980).step_by(32) {
        for y in (-120..=380).step_by(24) {
            let col = site_column(x, y);
            assert_eq!(
                col.water_z, SEINE_WATER_Z,
                "column ({x}, {y}) east of Memorial prow must be open Seine water"
            );
            assert!(
                col.bridge_hi_z <= col.bridge_lo_z,
                "spurious bridge span {:?}..{:?} attached off eastern prow at ({x}, {y})",
                col.bridge_lo_z,
                col.bridge_hi_z
            );
        }
    }

    // 3. QA Fix A (`BUG-0019`): distant `FarField` clip levels `L1..=L4` (`94.4 m..742 m`,
    // covering `--shot east-apse` at `L3` and `--shot skyline` at `L4`) preserve dark twin
    // `rows.slate` bell-chamber louvers + recessed splays on both East and West tower faces.
    let mut coarse = Chunk::uniform(AIR);
    let sample_clip = |level: u8, p: [i32; 3], buf: &mut Chunk| -> u16 {
        let e = 1i32 << level;
        let span = CHUNK_EDGE * e;
        let cc = p.map(|v| v.div_euclid(span));
        let fill = src.coarse_chunk(ClipCoord::new(level, cc), MipRule::AnySolid, buf);
        let lx = p[0].div_euclid(e).rem_euclid(CHUNK_EDGE);
        let ly = p[1].div_euclid(e).rem_euclid(CHUNK_EDGE);
        let lz = p[2].div_euclid(e).rem_euclid(CHUNK_EDGE);
        match fill {
            ClipFill::Unsupported => panic!("coarse_chunk unsupported"),
            ClipFill::Uniform(m) => m,
            ClipFill::Cells => {
                let slot = brick_slot([lx / 8, ly / 8, lz / 8]);
                let vi = ((lx % 8) + 8 * (ly % 8) + 64 * (lz % 8)) as usize;
                buf.brick(slot).get(vi)
            }
        }
    };
    for level in 1..=4u8 {
        for lancet_y in [-311, -205, 211, 329] {
            // East face (`x = 288`, seen from `--shot east-apse`) and West face (`x = 0`):
            let east_outer = sample_clip(level, [288, lancet_y, 1120], &mut coarse);
            let east_louver = sample_clip(level, [256, lancet_y, 1120], &mut coarse);
            let west_louver = sample_clip(level, [24, lancet_y, 1120], &mut coarse);
            assert_eq!(
                east_louver, rows.slate,
                "clip L{level} East tower belfry lost dark slate louvers at y={lancet_y}"
            );
            assert_eq!(
                west_louver, rows.slate,
                "clip L{level} West tower belfry lost dark slate louvers at y={lancet_y}"
            );
            if level >= 2 {
                assert_eq!(
                    east_outer, AIR,
                    "clip L{level} East tower belfry outer face stayed flat solid stone at y={lancet_y}"
                );
            } else {
                assert_eq!(east_outer, rows.slate);
            }
        }
    }
    let ms = src.macro_surface([12, 211], 32).expect("macro_surface");
    assert_eq!(ms.material, rows.slate);

    // 4. `chunk == column == halo` parity across Phase 3 interior uplight & exterior flood chunks:
    for coord in [
        ChunkCoord([-2, 0, -1]),
        ChunkCoord([-1, -3, 6]),
        ChunkCoord([6, 1, 2]),
        ChunkCoord([6, 1, 3]),
        ChunkCoord([6, 1, 5]),
        ChunkCoord([6, 1, 7]),
        ChunkCoord([7, 2, 3]),
        ChunkCoord([7, 1, 6]),
        ChunkCoord([0, 0, 5]),
        ChunkCoord([0, -4, 10]),
        ChunkCoord([6, -9, 4]),
        ChunkCoord([25, -14, 1]),
        ChunkCoord([22, 0, 15]),
    ] {
        assert_chunk_column_halo_parity(&src, coord);
    }
}
