//! Phase 1, 2 and 3 verification of *"La Foret"* 13th-century oak trusses, vault extrados
//! clearance, `60 m` `0.05 m` `CharacterController` catwalk walkability, batten-seamed
//! `metallic` weathered-lead roof enclosure with ridge cresting and dormer lucarnes, and
//! Viollet-le-Duc's `96 m` (`z = 1,920`) 1859 crossing *fleche* with unbroken `coarse_chunk`
//! preservation across clip levels `1..3` (`Plan 0178 Phases 1-3`).

use std::collections::VecDeque;

use notre_dame::{
    NotreDameSource,
    carpentry::{
        CATWALK_DECK_Z, CATWALK_DY_CENTER, LOWER_COLLAR_Z, PRIMARY_SPACING, ROOF_HALF_SPAN,
        ROOF_RIDGE_Z, SECONDARY_SPACING, TRUSS_X0, UPPER_COLLAR_Z, WALL_PLATE_Z,
        nave_and_choir_trusses, roof_slope_z,
    },
    centerline_y,
    fleche::{FLECHE_BASE_Z, FLECHE_TOP_Z},
    materials,
    plan::{APSE_CX, APSE_CY, CROSSING_MID_X, VAULT_CROWN_Z},
    roof::{DORMER_FACE_V, DORMER_SILL_Z, DORMER_XS, ROOF_CREST_TOP_Z, in_dormer_aperture},
    shot,
};
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput, overlaps};
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, ChunkExtent, FIXED_ONE, Fixed3, World, WorldSource,
    layout::{Chunk, brick_slot},
    lod::{ClipCoord, ClipFill, MipRule},
};

fn is_oak(src: &NotreDameSource, m: u16) -> bool {
    m == src.rows.oak_beam || m == src.rows.oak_timber || m == src.rows.oak_plank
}

fn is_stone(src: &NotreDameSource, m: u16) -> bool {
    m == src.rows.ashlar || m == src.rows.trim || m == src.rows.plinth
}

#[test]
fn la_foret_truss_spacing_timbers_and_vault_extrados_clearance() {
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Primary trusses every `4.0-4.5 m` (`80-90` voxels, `85` = `4.25 m`) and secondary
    // trusses every `~0.85 m` (`17` voxels exact) across the Nave and Choir.
    assert!((80..=90).contains(&PRIMARY_SPACING));
    assert_eq!(SECONDARY_SPACING, 17);
    let trusses = nave_and_choir_trusses();
    let primaries: Vec<_> = trusses.iter().filter(|t| t.primary).collect();
    assert!(primaries.len() >= 18, "expected >= 18 primary trusses");

    // Verify exact consecutive primary spacing inside the Nave (`x < 1276`):
    let nave_primaries: Vec<i32> = primaries
        .iter()
        .filter(|t| t.x_center < 1276)
        .map(|t| t.x_center)
        .collect();
    for pair in nave_primaries.windows(2) {
        assert_eq!(pair[1] - pair[0], PRIMARY_SPACING);
    }

    // Verify secondary trusses sit every `17` voxels (`0.85 m`) between consecutive primaries:
    let p0 = TRUSS_X0 + 2 * PRIMARY_SPACING; // x = 350 (Nave primary)
    let p1 = p0 + PRIMARY_SPACING; // x = 435 (next Nave primary)
    for k in 1..5 {
        let sx = p0 + k * SECONDARY_SPACING;
        let rafter_z = roof_slope_z(60) - 3;
        assert_eq!(
            src.material([sx, 60, rafter_z]),
            rows.oak_timber,
            "missing secondary rafter at x={sx}"
        );
        // Thickness along `x` of secondary rafter is `3` voxels (`15 cm`, in `2..=6` range):
        let thick_x = (-4..=4)
            .filter(|&dx| src.material([sx + dx, 60, rafter_z]) == rows.oak_timber)
            .count();
        assert!(
            (2..=6).contains(&thick_x),
            "secondary rafter x-thickness {thick_x} outside 2..=6 voxels"
        );
    }

    // 2. Verify primary truss timber members (`2-6` voxels = `10-30 cm`) directly in `material()`:
    // Tie-beam (`6` voxels tall x `6` voxels wide), king-post (`4 x 4`), principal rafters (`5`),
    // collar beams, queen-posts, Saint-Andrew wind braces and wall plates.
    let tie_h = (WALL_PLATE_Z..=690)
        .filter(|&z| src.material([p0, -30, z]) == rows.oak_beam)
        .count();
    let tie_w = (-5..=5)
        .filter(|&dx| src.material([p0 + dx, -30, 680]) == rows.oak_beam)
        .count();
    assert!((2..=6).contains(&tie_h), "tie-beam height {tie_h}");
    assert!((2..=6).contains(&tie_w), "tie-beam width {tie_w}");

    let king_w = (-5..=5)
        .filter(|&dy| src.material([p0, dy, 720]) == rows.oak_beam)
        .count();
    assert!((2..=6).contains(&king_w), "king-post width {king_w}");
    assert_eq!(src.material([p0, 16, LOWER_COLLAR_Z + 2]), rows.oak_beam);
    assert_eq!(src.material([p0, 16, UPPER_COLLAR_Z + 1]), rows.oak_timber);
    assert_eq!(src.material([p0, -64, 710]), rows.oak_beam); // queen-post
    assert_eq!(src.material([p0, 122, WALL_PLATE_Z + 2]), rows.oak_beam); // wall plate

    // Saint-Andrew wind brace crossing midpoint between `p0` and `p1` (`x = p0 + 42`, `z ~ 805`):
    let brace_mid_x = (p0 + p1) / 2;
    let saw_brace = (795..=816).any(|z| src.material([brace_mid_x, 0, z]) == rows.oak_timber);
    assert!(saw_brace, "missing central Saint-Andrew wind brace");

    // 3. Zero intersection between oak carpentry and stone vault extrados across Nave,
    // Crossing, Transept arms, Bent Choir and Apse hemicycle (`max_stone_z < min_oak_z`).
    let mut columns_checked = 0usize;
    for x in (180..2120).step_by(17) {
        let cy = centerline_y(x);
        for dy in (-112..=112).step_by(14) {
            let y = cy + dy;
            let mut max_stone_z = None;
            let mut min_oak_z = None;
            for z in VAULT_CROWN_Z - 40..ROOF_RIDGE_Z {
                let m = src.material([x, y, z]);
                if is_stone(&src, m) {
                    max_stone_z = Some(z);
                } else if is_oak(&src, m) && min_oak_z.is_none() {
                    min_oak_z = Some(z);
                }
            }
            if let (Some(sz), Some(oz)) = (max_stone_z, min_oak_z) {
                assert!(
                    sz < oz,
                    "oak carpentry (z={oz}) intersected stone vault extrados (z={sz}) at ({x}, {y})"
                );
                // Over the central nave vault crown (`|dy| < 112`), oak tie-beams clear `z = 675`:
                assert!(
                    oz >= WALL_PLATE_Z,
                    "oak voxel below wall plate at ({x}, {y}, {oz})"
                );
            }
            columns_checked += 1;
        }
    }
    // Transept arms & Apse vault extrados clearance:
    for y in (-480..=-160).step_by(17).chain((160..=480).step_by(17)) {
        for ux in (-110..=110).step_by(22) {
            let x = CROSSING_MID_X + ux;
            let max_stone = (600..WALL_PLATE_Z + 8)
                .filter(|&z| is_stone(&src, src.material([x, y, z])))
                .max();
            let min_oak = (600..ROOF_RIDGE_Z).find(|&z| is_oak(&src, src.material([x, y, z])));
            if let (Some(sz), Some(oz)) = (max_stone, min_oak) {
                assert!(
                    sz < oz,
                    "transept oak (z={oz}) intersected vault extrados (z={sz}) at ({x}, {y})"
                );
            }
            columns_checked += 1;
        }
    }
    // Apse king-post sits cleanly above Apse vault crown (`z = 675`):
    assert!(is_stone(&src, src.material([APSE_CX, APSE_CY, 675])));
    assert_eq!(src.material([APSE_CX, APSE_CY, 676]), AIR);
    assert_eq!(src.material([APSE_CX, APSE_CY, 678]), rows.oak_beam);
    assert!(columns_checked > 1800);

    // 4. Soundness of `cathedral_z_bands_for_xy_box` on attic chunks (chunk == point eval):
    let mut chunk = Chunk::uniform(AIR);
    for coord in [
        ChunkCoord([6, 0, 10]),  // Nave catwalk & tie-beams (`z = 640..704`)
        ChunkCoord([6, 0, 12]),  // Nave rafters, collars & Saint-Andrew braces (`z = 768..832`)
        ChunkCoord([22, 0, 11]), // Crossing carpentry (`z = 704..768`)
        ChunkCoord([22, 4, 11]), // North Transept trusses
        ChunkCoord([33, 0, 11]), // Apse radial half-trusses
    ] {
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
                        "attic chunk diverged from point eval at {p:?} in {coord:?}"
                    );
                }
            }
        }
    }

    // 5. `--shot forest` resolves and places the camera eye in open `AIR` above the oak catwalk.
    let f = shot("forest").expect("forest shot exists");
    assert_eq!(src.material(f.eye), AIR, "forest shot eye sits in solid");
    assert_eq!(
        src.material([f.eye[0], f.eye[1], CATWALK_DECK_Z - 1]),
        rows.oak_plank,
        "forest shot must stand over the oak inspection catwalk"
    );
}

#[test]
fn five_cm_body_walks_60m_along_la_foret_catwalk_from_west_nave_to_crossing() {
    let src = NotreDameSource::standalone(1);
    // Compact `198`-chunk attic corridor (`x in [192, 1600)`, `y in [-64, 128)`, `z in [640, 832)`)
    // covering West Nave through the Crossing along the longitudinal inspection catwalk.
    let world = World::generate(
        ChunkExtent::new([3, -1, 10], [25, 2, 13]),
        &src,
        &materials(),
    )
    .with_voxel_size(0.05);

    let ctrl = CharacterController::new(ControllerSettings::for_voxel_size(0.05));
    let start_x = 240;
    let end_x = 1480; // 1,240 voxels = 62.0 m > 60.0 m (West Nave to Crossing)
    assert!(end_x - start_x >= 1200, "walk must span at least 60.0 m");

    let start_foot = [
        i64::from(start_x) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(CATWALK_DY_CENTER) * FIXED_ONE + FIXED_ONE / 2,
        i64::from(CATWALK_DECK_Z) * FIXED_ONE,
    ];
    assert!(
        !overlaps(&world, &ctrl.body(start_foot)),
        "catwalk spawn at West Nave overlaps solid"
    );

    let mut state = CharacterState::new(Fixed3(start_foot));
    let goal_x = i64::from(end_x) * FIXED_ONE + FIXED_ONE / 2;
    let goal_y = i64::from(CATWALK_DY_CENTER) * FIXED_ONE + FIXED_ONE / 2;

    let mut reached = false;
    for tick in 0..1600 {
        let dx = goal_x - state.foot.0[0];
        let dy = goal_y - state.foot.0[1];
        if dx.abs() <= FIXED_ONE / 2 && dy.abs() <= FIXED_ONE / 2 {
            for _ in 0..8 {
                let r = ctrl.tick(&world, &mut state, &MoveInput::default());
                assert!(!r.embedded, "catwalk settle embedded");
                assert!(!overlaps(&world, &ctrl.body(state.foot.0)));
            }
            reached = true;
            break;
        }
        let step = FIXED_ONE;
        let r = ctrl.tick(
            &world,
            &mut state,
            &MoveInput {
                wish: [dx.clamp(-step, step), dy.clamp(-step, step)],
                jump: false,
                climb: false,
            },
        );
        assert!(
            !r.embedded,
            "La Foret catwalk walk embedded at tick {tick}, foot={:?}",
            state.foot.0.map(|v| v / FIXED_ONE)
        );
        assert!(
            !overlaps(&world, &ctrl.body(state.foot.0)),
            "La Foret catwalk walk overlapped solid at tick {tick}, foot={:?}",
            state.foot.0.map(|v| v / FIXED_ONE)
        );
    }

    assert!(
        reached,
        "did not reach Crossing catwalk end x={end_x} (stopped at {:?})",
        state.foot.0.map(|v| v / FIXED_ONE)
    );
    assert!(state.grounded, "body not grounded at end of catwalk walk");
    assert_eq!(
        state.foot.0[2],
        i64::from(CATWALK_DECK_Z) * FIXED_ONE,
        "catwalk walk must stay level on z = {CATWALK_DECK_Z}"
    );
}

fn is_lead(src: &NotreDameSource, m: u16) -> bool {
    m == src.rows.lead_plate || m == src.rows.lead_batten || m == src.rows.lead_crest
}

#[test]
fn metallic_lead_roof_batten_seams_cresting_and_watertight_enclosure_outside_dormers() {
    let table = materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Lead roof material rows carry nonzero `Material::metallic` (`Plan 0173`) and distinct
    // roughness tiers (`batten < plate < crest` to curb sub-pixel shimmer on cresting).
    let plate = table.get(rows.lead_plate).expect("nd-lead-plate row");
    let batten = table.get(rows.lead_batten).expect("nd-lead-batten row");
    let crest = table.get(rows.lead_crest).expect("nd-lead-crest row");
    assert!(
        plate.metallic > 0.5,
        "lead plate metallic={}",
        plate.metallic
    );
    assert!(
        batten.metallic > 0.5,
        "lead batten metallic={}",
        batten.metallic
    );
    assert!(
        crest.metallic > 0.5,
        "lead crest metallic={}",
        crest.metallic
    );
    assert!(
        batten.roughness < plate.roughness && plate.roughness < crest.roughness,
        "expected distinct lead roughness tiers: batten={}, plate={}, crest={}",
        batten.roughness,
        plate.roughness,
        crest.roughness
    );

    // 2. Batten-seamed `55 deg` roof slope (`10 / 7`), raised batten seams every `17` voxels
    // (`0.85 m`), ornate ridge cresting (`faitage`) up to `ROOF_CREST_TOP_Z`, and parapet gutters.
    let v_mid = 60;
    let z_mid = roof_slope_z(v_mid);
    let x_batten = 340; // 340 % 17 == 0 (raised batten seam)
    let x_plate = 348; // mid-table flat lead sheet
    assert_eq!(src.material([x_batten, v_mid, z_mid + 4]), rows.lead_batten);
    assert_eq!(src.material([x_plate, v_mid, z_mid + 1]), rows.lead_plate);
    assert_eq!(src.material([x_plate, v_mid, z_mid + 4]), AIR);
    // Ridge cresting above `ROOF_RIDGE_Z` along Nave (`x = 510`, `u = 510 % 12 = 6` -> stem):
    assert_eq!(src.material([510, 0, ROOF_RIDGE_Z + 2]), rows.lead_batten);
    assert_eq!(src.material([510, 0, ROOF_CREST_TOP_Z]), rows.lead_crest);
    assert_eq!(src.material([510, 0, ROOF_CREST_TOP_Z + 1]), AIR);
    // Lead-lined parapet gutter & stone parapet kerb along Nave eave (`v = 136`, `v = 141`):
    assert_eq!(src.material([510, 136, WALL_PLATE_Z + 1]), rows.lead_batten);
    assert_eq!(src.material([510, 141, WALL_PLATE_Z + 12]), rows.trim);

    // 3. Watertight vertical enclosure across the entire Nave, Crossing, Transept arms,
    // Bent Choir and Apse hemicycle (even directly above every dormer hood: 0 vertical leaks!).
    let mut columns_checked = 0usize;
    for x in (166..2124).step_by(11) {
        let cy = centerline_y(x);
        for dy in (-128..=128).step_by(9) {
            let y = cy + dy;
            let sealed = (WALL_PLATE_Z..=ROOF_CREST_TOP_Z).any(|z| {
                let m = src.material([x, y, z]);
                is_lead(&src, m) || m == rows.ashlar || m == rows.trim
            });
            assert!(sealed, "vertical roof leak at ({x}, {y})");
            columns_checked += 1;
        }
    }
    // North & South Transept roof arms:
    for y in (-516..=-134).step_by(13).chain((134..=516).step_by(13)) {
        for ux in (-144..=144).step_by(12) {
            let x = CROSSING_MID_X + ux;
            let sealed = (WALL_PLATE_Z..=ROOF_CREST_TOP_Z).any(|z| {
                let m = src.material([x, y, z]);
                is_lead(&src, m) || m == rows.ashlar || m == rows.trim
            });
            assert!(sealed, "vertical transept roof leak at ({x}, {y})");
            columns_checked += 1;
        }
    }
    // Semicircular Apse conical hipped roof:
    for x in (APSE_CX..APSE_CX + ROOF_HALF_SPAN - 2).step_by(7) {
        for y in (APSE_CY - ROOF_HALF_SPAN + 2..=APSE_CY + ROOF_HALF_SPAN - 2).step_by(7) {
            if notre_dame::plan::apse_two_r(x, y) <= (ROOF_HALF_SPAN - 2) * 2 {
                let sealed = (WALL_PLATE_Z..=ROOF_CREST_TOP_Z)
                    .any(|z| is_lead(&src, src.material([x, y, z])));
                assert!(sealed, "vertical apse roof leak at ({x}, {y})");
                columns_checked += 1;
            }
        }
    }
    assert!(columns_checked > 6000);

    // 4. Watertight diagonal enclosure everywhere outside dormer lucarne apertures, while
    // every dormer lucarne in `DORMER_XS` opens an unobstructed daylight channel into La Foret.
    for x in (320..1240).step_by(19) {
        for z_test in [700, 742, 785, 825] {
            if in_dormer_aperture(x, DORMER_FACE_V, z_test) {
                continue;
            }
            // Horizontal ray from attic centerline outward through South roof slope (`y = 0 -> -140`):
            let hit_south = (0..=140).any(|d| {
                let m = src.material([x, -d, z_test]);
                is_lead(&src, m)
            });
            assert!(
                hit_south,
                "horizontal south enclosure leak outside dormers at x={x}, z={z_test}"
            );
        }
    }
    for &xd in &DORMER_XS {
        let cy = centerline_y(xd);
        let z_mid_win = DORMER_SILL_Z + 18; // z = 744 (center of dormer window)
        // Unobstructed south dormer daylight ray from outside (`v = 112`) into attic (`v = 68`):
        for v in 68..=112 {
            assert_eq!(
                src.material([xd, cy - v, z_mid_win]),
                AIR,
                "south dormer lucarne at x={xd} blocked at v={v}, z={z_mid_win}"
            );
        }
        // Solid lead dormer hood directly overhead (`z = 776..=779`) blocks vertical sky rain:
        let hood_sealed = (774..=782).any(|z| is_lead(&src, src.material([xd, cy - 88, z])));
        assert!(hood_sealed, "dormer hood missing overhead at x={xd}");
    }

    // 5. Chunk-vs-point soundness across roof, ridge cresting, dormer and gutter chunks:
    let mut chunk = Chunk::uniform(AIR);
    for coord in [
        ChunkCoord([2, 0, 11]), // West Nave Gable recessed quatrefoil oculus (`z = 704..768`)
        ChunkCoord([2, 0, 14]), // West Nave Gable standing ridge-apex statue (`z = 896..960`)
        ChunkCoord([7, -2, 11]), // South dormer lucarne + batten roof (`x = 448..512`, `z = 704..768`)
        ChunkCoord([7, 0, 13]),  // Ridge cresting (*faitage*, `z = 832..896`)
        ChunkCoord([8, 2, 10]),  // North parapet gutter + eave (`z = 640..704`)
        ChunkCoord([9, 8, 8]),   // North flying-buttress 40-voxel gargoyle spout + tabernacle
        ChunkCoord([22, 0, 13]), // Crossing cruciform valley & ridge cresting
    ] {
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
                        "roof chunk diverged from point eval at {p:?} in {coord:?}"
                    );
                }
            }
        }
    }
}

fn assert_coarse_fleche_connected(src: &NotreDameSource, level: u8) {
    let e = 1i32 << level;
    let cx0 = CROSSING_MID_X.div_euclid(e);
    let cy0 = 0;
    let cz_base = (FLECHE_BASE_Z + 16).div_euclid(e);
    let cz_top = FLECHE_TOP_Z.div_euclid(e);
    let r_cells = (88 + e - 1) / e;

    let sx = (2 * r_cells + 1) as usize;
    let sy = sx;
    let sz = (cz_top + 3 - cz_base) as usize;
    let idx = |ix: usize, iy: usize, iz: usize| (iz * sy + iy) * sx + ix;
    let mut solid = vec![false; sx * sy * sz];
    let mut total_solid = 0usize;

    let ccx_lo = (cx0 - r_cells).div_euclid(CHUNK_EDGE);
    let ccx_hi = (cx0 + r_cells).div_euclid(CHUNK_EDGE);
    let ccy_lo = (cy0 - r_cells).div_euclid(CHUNK_EDGE);
    let ccy_hi = (cy0 + r_cells).div_euclid(CHUNK_EDGE);
    let ccz_lo = cz_base.div_euclid(CHUNK_EDGE);
    let ccz_hi = (cz_top + 2).div_euclid(CHUNK_EDGE);
    let mut coarse = Chunk::uniform(AIR);

    for ccz in ccz_lo..=ccz_hi {
        for ccy in ccy_lo..=ccy_hi {
            for ccx in ccx_lo..=ccx_hi {
                let fill = src.coarse_chunk(
                    ClipCoord::new(level, [ccx, ccy, ccz]),
                    MipRule::AnySolid,
                    &mut coarse,
                );
                if matches!(fill, ClipFill::Uniform(m) if m == AIR) {
                    continue;
                }
                assert!(
                    !matches!(fill, ClipFill::Unsupported),
                    "coarse_chunk unsupported"
                );
                let gx0 = (ccx * CHUNK_EDGE).max(cx0 - r_cells);
                let gx1 = (ccx * CHUNK_EDGE + CHUNK_EDGE - 1).min(cx0 + r_cells);
                let gy0 = (ccy * CHUNK_EDGE).max(cy0 - r_cells);
                let gy1 = (ccy * CHUNK_EDGE + CHUNK_EDGE - 1).min(cy0 + r_cells);
                let gz0 = (ccz * CHUNK_EDGE).max(cz_base);
                let gz1 = (ccz * CHUNK_EDGE + CHUNK_EDGE - 1).min(cz_top + 2);
                for cz in gz0..=gz1 {
                    let lz = cz.rem_euclid(CHUNK_EDGE);
                    let iz = (cz - cz_base) as usize;
                    for cy in gy0..=gy1 {
                        let ly = cy.rem_euclid(CHUNK_EDGE);
                        let iy = (cy - (cy0 - r_cells)) as usize;
                        for cx in gx0..=gx1 {
                            let m = match fill {
                                ClipFill::Uniform(m) => m,
                                ClipFill::Cells => {
                                    let lx = cx.rem_euclid(CHUNK_EDGE);
                                    let slot = brick_slot([lx / 8, ly / 8, lz / 8]);
                                    let vi = ((lx % 8) + 8 * (ly % 8) + 64 * (lz % 8)) as usize;
                                    coarse.brick(slot).get(vi)
                                }
                                ClipFill::Unsupported => unreachable!(),
                            };
                            if m != AIR {
                                let ix = (cx - (cx0 - r_cells)) as usize;
                                solid[idx(ix, iy, iz)] = true;
                                total_solid += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let mid_ix = r_cells as usize;
    let mid_iy = r_cells as usize;
    for cz in cz_base..=cz_top {
        let iz = (cz - cz_base) as usize;
        assert!(
            solid[idx(mid_ix, mid_iy, iz)],
            "clip L{level} broke 96 m fleche column at cz={cz} (z={})",
            cz * e
        );
    }

    let mut visited = vec![false; sx * sy * sz];
    let mut q = VecDeque::new();
    for iy in 0..sy {
        for ix in 0..sx {
            let id = idx(ix, iy, 0);
            if solid[id] {
                visited[id] = true;
                q.push_back((ix, iy, 0usize));
            }
        }
    }
    let mut reached = 0usize;
    while let Some((ix, iy, iz)) = q.pop_front() {
        reached += 1;
        let nbrs = [
            (ix.wrapping_sub(1), iy, iz),
            (ix + 1, iy, iz),
            (ix, iy.wrapping_sub(1), iz),
            (ix, iy + 1, iz),
            (ix, iy, iz.wrapping_sub(1)),
            (ix, iy, iz + 1),
        ];
        for (nx, ny, nz) in nbrs {
            if nx < sx && ny < sy && nz < sz {
                let nid = idx(nx, ny, nz);
                if solid[nid] && !visited[nid] {
                    visited[nid] = true;
                    q.push_back((nx, ny, nz));
                }
            }
        }
    }
    assert!(total_solid > 20, "clip L{level} spire has too few cells");
    assert_eq!(
        reached,
        total_solid,
        "clip L{level} has {} detached floating mip island cell(s) above the crossing roof",
        total_solid - reached
    );
}

#[test]
fn fleche_96m_spire_is_continuous_and_unbroken_across_clip_levels_1_to_3() {
    let table = materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // 1. Gilded copper row (`nd-gilt`) carries high metallic specular for finial cross & rooster.
    let gilt = table.get(rows.gilt).expect("nd-gilt row");
    assert!(gilt.metallic > 0.9, "gilt metallic={}", gilt.metallic);

    // 2. Continuous unbroken solid spire column along `(CROSSING_MID_X, 0)` from the crossing
    // roof ridge (`z = 866`) all the way to the exact `96.0 m` (`z = 1,920`) gilded rooster apex!
    assert_eq!(FLECHE_TOP_Z, 1920);
    for z in FLECHE_BASE_Z..=FLECHE_TOP_Z {
        let m = src.material([CROSSING_MID_X, 0, z]);
        assert_ne!(
            m,
            AIR,
            "96 m fleche central column broken at z={z} ({:.2} m)",
            z as f32 * 0.05
        );
    }
    assert_eq!(src.material([CROSSING_MID_X, 0, FLECHE_TOP_Z]), rows.gilt);
    assert_eq!(src.material([CROSSING_MID_X, 0, FLECHE_TOP_Z + 1]), AIR);

    // Verify open-work Gothic lancets on both octagonal lantern tiers (east face `dy = 0`):
    assert_eq!(
        src.material([CROSSING_MID_X + 36, 0, 1060]),
        rows.lead_batten,
        "tier 1 lancet central mullion"
    );
    assert_eq!(
        src.material([CROSSING_MID_X + 36, 4, 1060]),
        AIR,
        "tier 1 lancet opening must be open air"
    );
    assert_eq!(
        src.material([CROSSING_MID_X + 25, 2, 1230]),
        AIR,
        "tier 2 lancet opening must be open air"
    );
    // Verify gilded cross arms (`z = 1,882`) and radial oak crossing base stool (`z = 800`):
    assert_eq!(src.material([CROSSING_MID_X + 8, 0, 1882]), rows.gilt);
    assert_eq!(src.material([CROSSING_MID_X, 0, 800]), rows.oak_beam);

    // 3. `--shot fleche` resolves and stands in open `AIR`.
    let fl = shot("fleche").expect("fleche shot exists");
    assert_eq!(src.material(fl.eye), AIR, "fleche shot eye sits in solid");

    // 4. Chunk-vs-point soundness on upper *fleche* chunks (lanterns, needle spire, rooster):
    let mut chunk = Chunk::uniform(AIR);
    for coord in [
        ChunkCoord([22, 0, 16]), // Tier 1 open-work octagonal lantern (`z = 1024..1088`)
        ChunkCoord([22, 0, 22]), // Crocketed tapered needle spire (`z = 1408..1472`)
        ChunkCoord([22, 0, 29]), // Upper needle & gilded cross (`z = 1856..1920`)
        ChunkCoord([22, 0, 30]), // Exact `z = 1,920` gilded rooster apex (`z = 1920..1984`)
    ] {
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
                        "fleche chunk diverged from point eval at {p:?} in {coord:?}"
                    );
                }
            }
        }
    }

    // 5. Analytical `coarse_chunk` spire preservation across clip levels `1`, `2` and `3`:
    for level in 1..=3u8 {
        assert_coarse_fleche_connected(&src, level);
    }
}

/// Samples a coarse clip level `level` (`1..=3`) across a 3D cell box `[cx0..=cx1, cy0..=cy1, cz0..=cz1]`
/// using `NotreDameSource::coarse_chunk` only (caching each touched coarse chunk once).
fn sample_coarse_box(
    src: &NotreDameSource,
    level: u8,
    min: [i32; 3],
    max: [i32; 3],
) -> (Vec<svet_world::MaterialId>, [usize; 3]) {
    let sx = (max[0] - min[0] + 1) as usize;
    let sy = (max[1] - min[1] + 1) as usize;
    let sz = (max[2] - min[2] + 1) as usize;
    let mut grid = vec![AIR; sx * sy * sz];
    let idx = |ix: usize, iy: usize, iz: usize| ix + sx * (iy + sy * iz);
    let cmin = min.map(|v| v.div_euclid(CHUNK_EDGE));
    let cmax = max.map(|v| v.div_euclid(CHUNK_EDGE));
    let mut chunk = Chunk::uniform(AIR);

    for ccz in cmin[2]..=cmax[2] {
        for ccy in cmin[1]..=cmax[1] {
            for ccx in cmin[0]..=cmax[0] {
                let fill = src.coarse_chunk(
                    ClipCoord::new(level, [ccx, ccy, ccz]),
                    MipRule::AnySolid,
                    &mut chunk,
                );
                assert!(
                    !matches!(fill, ClipFill::Unsupported),
                    "coarse_chunk unsupported at L{level} [{ccx}, {ccy}, {ccz}]"
                );
                if matches!(fill, ClipFill::Uniform(m) if m == AIR) {
                    continue;
                }
                let gx0 = (ccx * CHUNK_EDGE).max(min[0]);
                let gx1 = (ccx * CHUNK_EDGE + CHUNK_EDGE - 1).min(max[0]);
                let gy0 = (ccy * CHUNK_EDGE).max(min[1]);
                let gy1 = (ccy * CHUNK_EDGE + CHUNK_EDGE - 1).min(max[1]);
                let gz0 = (ccz * CHUNK_EDGE).max(min[2]);
                let gz1 = (ccz * CHUNK_EDGE + CHUNK_EDGE - 1).min(max[2]);
                for cz in gz0..=gz1 {
                    let lz = cz.rem_euclid(CHUNK_EDGE);
                    let iz = (cz - min[2]) as usize;
                    for cy in gy0..=gy1 {
                        let ly = cy.rem_euclid(CHUNK_EDGE);
                        let iy = (cy - min[1]) as usize;
                        for cx in gx0..=gx1 {
                            let m = match fill {
                                ClipFill::Uniform(m) => m,
                                ClipFill::Cells => {
                                    let lx = cx.rem_euclid(CHUNK_EDGE);
                                    let slot = brick_slot([lx / 8, ly / 8, lz / 8]);
                                    let vi = ((lx % 8) + 8 * (ly % 8) + 64 * (lz % 8)) as usize;
                                    chunk.brick(slot).get(vi)
                                }
                                ClipFill::Unsupported => unreachable!(),
                            };
                            if m != AIR {
                                grid[idx((cx - min[0]) as usize, iy, iz)] = m;
                            }
                        }
                    }
                }
            }
        }
    }
    (grid, [sx, sy, sz])
}

fn assert_coarse_roof_sealed(src: &NotreDameSource, level: u8) {
    use notre_dame::carpentry::{ATTIC_X_START, TRANSEPT_HALF_SPAN};
    use notre_dame::plan::{
        APSE_CX, CHOIR_END_X, CROSSING_MID_X, TRANSEPT_INNER_Y, WEST_MASSIF_END_X, apse_two_r,
        two_dy,
    };
    use notre_dame::roof::{ROOF_CREST_TOP_Z, ROOF_PARAPET_HALF_W};

    let rows = src.rows;
    let is_lead_or_gilt =
        |m| m == rows.lead_plate || m == rows.lead_batten || m == rows.lead_crest || m == rows.gilt;
    let is_stone = |m| m == rows.ashlar || m == rows.trim || m == rows.plinth || m == rows.slate;
    let e = 1i32 << level;
    let pad = e / 2;
    let off = e / 2 - 1;
    let cell_of = |v: i32| v.div_euclid(e);

    let nave_min = [
        cell_of(ATTIC_X_START),
        cell_of(-ROOF_PARAPET_HALF_W - 4),
        cell_of(WALL_PLATE_Z - 4),
    ];
    let nave_max = [
        cell_of(APSE_CX + ROOF_HALF_SPAN),
        cell_of(ROOF_PARAPET_HALF_W + 40),
        cell_of(ROOF_CREST_TOP_Z + 8),
    ];
    let (roof_grid, [rsx, rsy, rsz]) = sample_coarse_box(src, level, nave_min, nave_max);
    let ridx = |ix: usize, iy: usize, iz: usize| ix + rsx * (iy + rsy * iz);

    let mut roof_cols_checked = 0usize;
    let mut roof_holes = 0usize;
    for cy in nave_min[1]..=nave_max[1] {
        let vy = cy * e + off;
        let iy = (cy - nave_min[1]) as usize;
        for cx in nave_min[0]..=nave_max[0] {
            let vx = cx * e + off;
            let ix = (cx - nave_min[0]) as usize;
            let in_straight = (ATTIC_X_START..CHOIR_END_X).contains(&vx)
                && two_dy(vx, vy).abs() / 2 <= ROOF_HALF_SPAN;
            let in_apse = vx >= APSE_CX && apse_two_r(vx, vy) / 2 <= ROOF_HALF_SPAN;
            if !(in_straight || in_apse) {
                continue;
            }
            roof_cols_checked += 1;
            let inside_west_tower_wall = vx < WEST_MASSIF_END_X - 8 + pad && vy.abs() >= 124 - pad;
            let sealed = (0..rsz).any(|iz| {
                let m = roof_grid[ridx(ix, iy, iz)];
                is_lead_or_gilt(m) || (inside_west_tower_wall && is_stone(m))
            });
            if !sealed {
                roof_holes += 1;
            }
        }
    }

    let tr_min = [
        cell_of(CROSSING_MID_X - TRANSEPT_HALF_SPAN),
        cell_of(-TRANSEPT_INNER_Y),
        cell_of(WALL_PLATE_Z - 4),
    ];
    let tr_max = [
        cell_of(CROSSING_MID_X + TRANSEPT_HALF_SPAN),
        cell_of(TRANSEPT_INNER_Y),
        cell_of(ROOF_CREST_TOP_Z + 8),
    ];
    let (tr_grid, [trsx, trsy, trsz]) = sample_coarse_box(src, level, tr_min, tr_max);
    let tridx = |ix: usize, iy: usize, iz: usize| ix + trsx * (iy + trsy * iz);
    for cy in tr_min[1]..=tr_max[1] {
        let vy = cy * e + off;
        if vy.abs() >= TRANSEPT_INNER_Y {
            continue;
        }
        let iy = (cy - tr_min[1]) as usize;
        let on_transept_gable = vy.abs() >= TRANSEPT_INNER_Y - pad;
        for cx in tr_min[0]..=tr_max[0] {
            let vx = cx * e + off;
            if (vx - CROSSING_MID_X).abs() > TRANSEPT_HALF_SPAN {
                continue;
            }
            let ix = (cx - tr_min[0]) as usize;
            roof_cols_checked += 1;
            let sealed = (0..trsz).any(|iz| {
                let m = tr_grid[tridx(ix, iy, iz)];
                is_lead_or_gilt(m) || (on_transept_gable && is_stone(m))
            });
            if !sealed {
                roof_holes += 1;
            }
        }
    }
    assert!(
        roof_cols_checked > 500,
        "L{level} checked too few roof columns ({roof_cols_checked})"
    );
    assert_eq!(
        roof_holes, 0,
        "coarse_chunk L{level} left {roof_holes} vertical sky-leak hole(s) across {roof_cols_checked} roof columns"
    );

    if level == 1 {
        assert_coarse_l1_crest_and_parapets(src, nave_min, &roof_grid, [rsx, rsy, rsz]);
    }
}

fn assert_coarse_l1_crest_and_parapets(
    src: &NotreDameSource,
    nave_min: [i32; 3],
    roof_grid: &[svet_world::MaterialId],
    [rsx, rsy, _rsz]: [usize; 3],
) {
    use notre_dame::roof::{ROOF_CREST_TOP_Z, ROOF_PARAPET_HALF_W};

    let rows = src.rows;
    let is_stone = |m| m == rows.ashlar || m == rows.trim || m == rows.plinth || m == rows.slate;
    let cell_of = |v: i32| v.div_euclid(2);
    let ridx = |ix: usize, iy: usize, iz: usize| ix + rsx * (iy + rsy * iz);

    let mut crest_missing = 0usize;
    for vx in (200..1240).step_by(2).chain((1600..2100).step_by(2)) {
        let ix = (cell_of(vx) - nave_min[0]) as usize;
        let iy = (cell_of(notre_dame::centerline_y(vx)) - nave_min[1]) as usize;
        let cz_lo = (cell_of(ROOF_RIDGE_Z) - nave_min[2]) as usize;
        let cz_hi = (cell_of(ROOF_CREST_TOP_Z) - nave_min[2]) as usize;
        let has_crest = (cz_lo..=cz_hi).any(|iz| {
            let m = roof_grid[ridx(ix, iy, iz)];
            m == rows.lead_crest || m == rows.lead_batten
        });
        if !has_crest {
            crest_missing += 1;
        }
    }
    assert_eq!(
        crest_missing, 0,
        "coarse_chunk L1 dropped {crest_missing} ridge cresting station(s)"
    );

    let mut parapet_missing = 0usize;
    for vx in (320..1200).step_by(4).chain((1620..2100).step_by(4)) {
        let cy_c = notre_dame::centerline_y(vx);
        for sign in [-1, 1] {
            let vy = cy_c + sign * (ROOF_PARAPET_HALF_W - 3);
            let ix = (cell_of(vx) - nave_min[0]) as usize;
            let iy = (cell_of(vy) - nave_min[1]) as usize;
            let cz_lo = (cell_of(WALL_PLATE_Z) - nave_min[2]) as usize;
            let cz_hi = (cell_of(WALL_PLATE_Z + 14) - nave_min[2]) as usize;
            if !(cz_lo..=cz_hi).any(|iz| is_stone(roof_grid[ridx(ix, iy, iz)])) {
                parapet_missing += 1;
            }
        }
    }
    assert_eq!(
        parapet_missing, 0,
        "coarse_chunk L1 dropped {parapet_missing} eave parapet column(s)"
    );
}

fn assert_coarse_west_towers_sealed(src: &NotreDameSource, level: u8) {
    use notre_dame::plan::{
        CHIMERA_GALLERY_Z, NORTH_TOWER_Y_HI, SOUTH_TOWER_Y_LO, TOWER_TOP_Z, WEST_MASSIF_END_X,
        WEST_OUTER_X,
    };

    let rows = src.rows;
    let is_stone = |m| m == rows.ashlar || m == rows.trim || m == rows.plinth || m == rows.slate;
    let e = 1i32 << level;
    let off = e / 2 - 1;
    let cell_of = |v: i32| v.div_euclid(e);
    let tower_x_hi = WEST_MASSIF_END_X - 8;

    let mut tower_cols_checked = 0usize;
    let mut tower_roof_holes = 0usize;
    let mut tower_wall_holes = 0usize;
    for (y_lo, y_hi) in [(SOUTH_TOWER_Y_LO, -132), (132, NORTH_TOWER_Y_HI)] {
        let t_min = [
            cell_of(WEST_OUTER_X),
            cell_of(y_lo),
            cell_of(if level == 1 { CHIMERA_GALLERY_Z } else { 1328 }),
        ];
        let t_max = [
            cell_of(tower_x_hi - 1),
            cell_of(y_hi - 1),
            cell_of(TOWER_TOP_Z),
        ];
        let (t_grid, [tsx, tsy, tsz]) = sample_coarse_box(src, level, t_min, t_max);
        let tidx = |ix: usize, iy: usize, iz: usize| ix + tsx * (iy + tsy * iz);
        let cz_slab_lo = (cell_of(1332) - t_min[2]).max(0) as usize;
        let cz_slab_hi = (cell_of(1352) - t_min[2]).min(tsz as i32 - 1) as usize;
        for cy in t_min[1]..=t_max[1] {
            let vy = cy * e + off;
            if !(y_lo..y_hi).contains(&vy) {
                continue;
            }
            let iy = (cy - t_min[1]) as usize;
            for cx in t_min[0]..=t_max[0] {
                let vx = cx * e + off;
                if !(WEST_OUTER_X..tower_x_hi).contains(&vx) {
                    continue;
                }
                let ix = (cx - t_min[0]) as usize;
                tower_cols_checked += 1;
                if !(cz_slab_lo..=cz_slab_hi).any(|iz| is_stone(t_grid[tidx(ix, iy, iz)])) {
                    tower_roof_holes += 1;
                }
                if level == 1 {
                    let edge_d = (vx - WEST_OUTER_X)
                        .min((tower_x_hi - 1) - vx)
                        .min(vy - y_lo)
                        .min((y_hi - 1) - vy);
                    if edge_d < 20 {
                        for cz in cell_of(CHIMERA_GALLERY_Z + 8)..cell_of(1332) {
                            let iz = (cz - t_min[2]) as usize;
                            if !is_stone(t_grid[tidx(ix, iy, iz)]) {
                                tower_wall_holes += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(
        tower_cols_checked > 400,
        "L{level} checked too few West Tower columns ({tower_cols_checked})"
    );
    assert_eq!(
        tower_roof_holes, 0,
        "coarse_chunk L{level} left {tower_roof_holes} vertical sky-leak hole(s) on West Tower roofs"
    );
    assert_eq!(
        tower_wall_holes, 0,
        "coarse_chunk L{level} left {tower_wall_holes} perimeter wall hole(s) on West Towers"
    );
}

fn assert_coarse_l1_flyers_sealed(src: &NotreDameSource) {
    use notre_dame::buttresses::{FLYER_INNER_Y, FLYER_OUTER_Y};
    use notre_dame::plan::PIER_XS;

    let rows = src.rows;
    let is_stone = |m| m == rows.ashlar || m == rows.trim || m == rows.plinth || m == rows.slate;
    let cell_of = |v: i32| v.div_euclid(2);

    for px in [PIER_XS[3], PIER_XS[11]] {
        let cy_c = notre_dame::centerline_y(px);
        let f_min = [
            cell_of(px - 2),
            cell_of(cy_c + FLYER_INNER_Y + 20),
            cell_of(340),
        ];
        let f_max = [
            cell_of(px + 2),
            cell_of(cy_c + FLYER_OUTER_Y - 20),
            cell_of(660),
        ];
        let (f_grid, [fsx, fsy, fsz]) = sample_coarse_box(src, 1, f_min, f_max);
        let fidx = |ix: usize, iy: usize, iz: usize| ix + fsx * (iy + fsy * iz);
        let ix = (cell_of(px) - f_min[0]) as usize;
        let mut flyer_gaps = 0usize;
        for iy in 0..fsy {
            let hits = (0..fsz)
                .filter(|&iz| is_stone(f_grid[fidx(ix, iy, iz)]))
                .count();
            if hits < 2 {
                flyer_gaps += 1;
            }
        }
        assert_eq!(
            flyer_gaps, 0,
            "coarse_chunk L1 flying buttress at px={px} has {flyer_gaps} broken column(s)"
        );
    }
}

/// Phase 6 Done-when: `coarse_chunk` at clip levels `1`, `2` and `3` (`10 cm`, `20 cm`, `40 cm`)
/// emits a completely watertight pitched lead roof across Nave, Crossing, Transepts, Choir and
/// Apse (`x = 164..2258`), unbroken `L1` ridge cresting, parapets and flying buttresses, and
/// watertight West Tower roof slabs + upper bell-chamber walls with `0` vertical sky-leak holes.
#[test]
fn coarse_chunk_l1_to_l3_roof_parapets_buttresses_and_west_towers_have_zero_gaps() {
    let src = NotreDameSource::standalone(1);
    for level in 1..=3u8 {
        assert_coarse_roof_sealed(&src, level);
        assert_coarse_west_towers_sealed(&src, level);
    }
    assert_coarse_l1_flyers_sealed(&src);
}

/// Plan 0222 Phase 2 Done-when (a) and (d):
/// - West Nave Gable (`x in [156, 166)`) carries a 4-lobed recessed quatrefoil oculus and a
///   standing stone statue crowning its ridge apex (`z > ROOF_RIDGE_Z`) without roof leaks.
/// - Flying-buttress uprights carry open 4-post pinnacle tabernacle arches, a central statue,
///   and `40`-voxel (`>= 36`-voxel) projecting gargoyle waterspouts at `pad == 0`.
/// - North Choir flank carries the gabled crimson-and-gilt *Porte Rouge*.
#[test]
fn west_gable_quatrefoil_oculus_apex_statue_buttress_tabernacles_gargoyles_and_porte_rouge() {
    use notre_dame::buttresses::{FLYER_INNER_Y, GARGOYLE_SPOUT_LEN};
    use notre_dame::roof::{WEST_GABLE_OCULUS_Z, WEST_GABLE_STATUE_TOP_Z};

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;

    // (a) West Nave Gable (`x in [156, 166)`): 8-voxel recessed 4-lobed quatrefoil oculus
    // centered at `(y = 0, z = 762)` backed by weather slate at `x in 164..166`, with 4 diagonal
    // projecting stone cusps at `(±11, 762 ± 11)`.
    for &(ly, lz) in &[
        (0, WEST_GABLE_OCULUS_Z),
        (0, WEST_GABLE_OCULUS_Z + 16),
        (0, WEST_GABLE_OCULUS_Z - 16),
        (16, WEST_GABLE_OCULUS_Z),
        (-16, WEST_GABLE_OCULUS_Z),
    ] {
        for x in 156..162 {
            assert_eq!(
                src.material([x, ly, lz]),
                AIR,
                "West Gable quatrefoil oculus lobe ({ly}, {lz}) not recessed at x={x}"
            );
        }
        assert_eq!(
            src.material([163, ly, lz]),
            rows.slate,
            "West Gable quatrefoil oculus must carry watertight slate backing at x=163"
        );
    }
    for &(cy, cz) in &[
        (11, WEST_GABLE_OCULUS_Z + 11),
        (-11, WEST_GABLE_OCULUS_Z + 11),
        (11, WEST_GABLE_OCULUS_Z - 11),
        (-11, WEST_GABLE_OCULUS_Z - 11),
    ] {
        assert!(
            rows.is_stone(src.material([158, cy, cz])),
            "West Gable quatrefoil diagonal cusp missing at ({cy}, {cz})"
        );
    }

    // Standing stone statue crowning the West Nave Gable peak (`z = 867..=910 > ROOF_RIDGE_Z`):
    const {
        assert!(WEST_GABLE_STATUE_TOP_Z > ROOF_RIDGE_Z + 30);
    }
    for z in ROOF_RIDGE_Z + 1..=WEST_GABLE_STATUE_TOP_Z {
        assert!(
            rows.is_stone(src.material([160, 0, z])),
            "West Gable ridge-apex statue broken at z={z}"
        );
    }
    assert_eq!(src.material([160, 0, WEST_GABLE_STATUE_TOP_Z + 1]), AIR);

    // North & South Transept gables also carry recessed quatrefoil oculi and apex statues:
    for sign in [-1, 1] {
        assert_eq!(src.material([CROSSING_MID_X, sign * 530, 702]), AIR);
        assert_eq!(src.material([CROSSING_MID_X, sign * 525, 770]), rows.trim);
    }

    // (d) Flying-buttress open pinnacle tabernacles (`z = 564`) and `40`-voxel (`>= 36`)
    // projecting gargoyle waterspouts (`d = 365..=404`, `z = 534`):
    const {
        assert!(GARGOYLE_SPOUT_LEN >= 36);
    }
    for &(px, sign) in &[(576, 1), (576, -1), (1784, 1)] {
        let cy = centerline_y(px);
        let tab_y = cy + sign * (FLYER_INNER_Y + 332);
        // Central saint statue inside open tabernacle + 4 corner posts + open arches on all 4 sides:
        assert_eq!(src.material([px, tab_y, 564]), rows.trim);
        assert_eq!(src.material([px + 6, tab_y, 564]), AIR);
        assert_eq!(src.material([px - 6, tab_y, 564]), AIR);
        assert_eq!(src.material([px, tab_y + sign * 8, 564]), AIR);
        assert_eq!(src.material([px, tab_y - sign * 8, 564]), AIR);
        assert_eq!(src.material([px + 9, tab_y + sign * 12, 564]), rows.trim);

        // Projecting gargoyle waterspout jutting `40` voxels beyond `d = 364`:
        let mut spout_len = 0;
        for d in 365..=404 {
            let gy = cy + sign * (FLYER_INNER_Y + d);
            if src.material([px, gy, 534]) != AIR {
                spout_len += 1;
            }
        }
        assert!(
            spout_len >= 36,
            "buttress at x={px} sign={sign} gargoyle spout projected only {spout_len} voxels (< 36)"
        );
        // Open rainwater gutter groove along top of spout (`z = 537`):
        assert_eq!(
            src.material([px, cy + sign * (FLYER_INNER_Y + 385), 537]),
            AIR
        );
    }

    // North Choir *Porte Rouge* (`x = 1841`, `tdy > 0`): crocketed gable + closed crimson/gilt doors:
    let cy_pr = centerline_y(1841);
    assert_eq!(src.material([1841, cy_pr + 495, 174]), rows.trim);
    assert_eq!(src.material([1841, cy_pr + 476, 40]), rows.gilt);
    assert_eq!(src.material([1845, cy_pr + 476, 40]), rows.velvet);
}
