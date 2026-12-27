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
        ChunkCoord([7, -2, 11]), // South dormer lucarne + batten roof (`x = 448..512`, `z = 704..768`)
        ChunkCoord([7, 0, 13]),  // Ridge cresting (*faitage*, `z = 832..896`)
        ChunkCoord([8, 2, 10]),  // North parapet gutter + eave (`z = 640..704`)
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
