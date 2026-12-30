//! Structural cantilever shear, `45 deg` corbel-cone arch/vault safety, partial-brick voxel-hinge
//! tree felling, and `< 64`-voxel fringe sweeping (ADR-0139, Plan 0197 Phase 1).

use std::sync::Arc;

use svet_world::*;

fn box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
    EditOp::box_(f(lo), f(hi), mode)
}

fn castle_material_table() -> (
    MaterialTable,
    MaterialId,
    MaterialId,
    MaterialId,
    MaterialId,
) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        hardness: 600,
        density: 2450,
        compressive_strength: 2600,
        tensile_strength: 190,
        ..Material::named("castle stone")
    });
    let trim = table.push(Material {
        hardness: 650,
        density: 2500,
        compressive_strength: 2800,
        tensile_strength: 210,
        ..Material::named("castle trim")
    });
    let wood = table.push(Material {
        hardness: 220,
        density: 720,
        compressive_strength: 1300,
        tensile_strength: 1800,
        ..Material::named("wood heartwood")
    });
    let leaf = table.push(Material {
        hardness: 40,
        density: 320,
        compressive_strength: 200,
        tensile_strength: 150,
        ..Material::named("oak leaf 1")
    });
    (table, stone, trim, wood, leaf)
}

/// Scenario 1: Two-pier stone bridge + right-hand tower (`40` voxels tall) connected sideways to
/// a left cliff castle. Nearby non-structural edits report `0` shear failures; carving out the
/// right tower's base pier snaps the left bridge abutment and detaches the bridge + tower once
/// `seam` applies, leaving the left cliff castle intact.
#[test]
fn bridge_tower_stands_intact_until_right_pier_carved_then_snaps_left_abutment() {
    let (table, stone, _, _, _) = castle_material_table();
    let extent = ChunkExtent::new([0, 0, 0], [3, 1, 2]);
    let (mut writer, _res) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
    let world = Arc::clone(writer.world());

    // Ground floor z = 0..8 across the arena.
    writer
        .apply(&box_op([0, 0, 0], [192, 64, 8], Mode::Fill(stone)))
        .unwrap();
    // Left cliff castle: x = 0..48 (cells 0..=5), y = 16..48, z = 8..80.
    writer
        .apply(&box_op([0, 16, 8], [48, 48, 80], Mode::Fill(stone)))
        .unwrap();
    // Horizontal stone bridge: x = 48..96 (cells 6..=11), y = 24..40 (2 cells wide), z = 32..40.
    writer
        .apply(&box_op([48, 24, 32], [96, 40, 40], Mode::Fill(stone)))
        .unwrap();
    // Right tower: x = 96..120 (cells 12..=14), y = 16..48, z = 16..56 (40 voxels tall!)
    // standing on its base pier z = 8..16.
    writer
        .apply(&box_op([96, 16, 8], [120, 48, 56], Mode::Fill(stone)))
        .unwrap();

    let mut grid = CoarseGrid::build(&world);
    let settings = StressSettings::DEFAULT;

    // Nearby non-structural chip on the left cliff wall and right tower top -> 0 failures.
    let chip = writer
        .apply(&box_op([40, 24, 64], [44, 28, 68], Mode::Carve))
        .unwrap();
    let chip_cells: Vec<CellCoord> = grid
        .update(&world, &chip)
        .iter()
        .map(|c| c.cell())
        .collect();
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &chip_cells),
        [],
        "non-structural cliff edit must trigger 0 shear failures"
    );

    let chip2 = writer
        .apply(&box_op([112, 24, 48], [116, 28, 52], Mode::Carve))
        .unwrap();
    let chip2_cells: Vec<CellCoord> = grid
        .update(&world, &chip2)
        .iter()
        .map(|c| c.cell())
        .collect();
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &chip2_cells),
        [],
        "non-structural tower edit while base pier stands must trigger 0 shear failures"
    );

    // Carve out the right tower's base pier (z = 8..16).
    let pier_carve = writer
        .apply(&box_op([96, 16, 8], [120, 48, 16], Mode::Carve))
        .unwrap();
    let changed: Vec<CellCoord> = grid
        .update(&world, &pier_carve)
        .iter()
        .map(|c| c.cell())
        .collect();

    // Still 6-connected via the bridge, so pure connectivity finds nothing.
    assert_eq!(
        find_unsupported(
            &world,
            &grid,
            &settings.support,
            &Anchors::default(),
            &changed
        ),
        []
    );

    // Cantilever shear snaps the left bridge abutment!
    let (failures, steps) =
        find_overstressed_with_stats(&world, &grid, &settings, &Anchors::default(), &changed);
    assert!(steps > 0);
    assert_eq!(failures.len(), 1, "expected one abutment shear failure");
    let f = &failures[0];
    assert!(!f.wood_prop, "stone bridge should not be marked wood_prop");

    // Seam lies right at the left bridge abutment (x = 48..50).
    let (slo, shi) = f.seam.shape.voxel_bounds().expect("non-empty seam");
    assert_eq!(slo[0], 48, "seam must cut at left abutment x = 48");
    assert_eq!(shi[0], 49, "seam must be 2 voxels thick at abutment");
    assert!(f.cells.contains(&CellCoord([6, 3, 4])));
    assert!(f.cells.contains(&CellCoord([12, 3, 5])));
    assert!(
        f.cells.iter().all(|c| c.0[0] >= 6),
        "left cliff castle cells (x <= 5) must stay untouched"
    );

    // Determinism check before applying seam.
    let (failures_again, steps_again) =
        find_overstressed_with_stats(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(failures, failures_again);
    assert_eq!(steps, steps_again);

    // Applying the seam cleanly severs 6-connectivity so the bridge + tower detach as one piece.
    let seam_res = writer.apply(&f.seam).unwrap();
    assert!(!seam_res.changed_from.is_empty());
    let seam_cells: Vec<CellCoord> = grid
        .update(&world, &seam_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let (detached_regions, _) = settings
        .support
        .find_unsupported_or_disconnected_with_stats(
            &world,
            &grid,
            &Anchors::default(),
            &seam_cells,
        );
    assert_eq!(detached_regions.len(), 1);
    assert_eq!(detached_regions[0].cells, f.cells);
}

/// Scenario 2a: Two-pier `45 deg` Gothic arch/vault (`24`-voxel span) reports `0` false shear
/// failures when queried across all its bricks or on nearby non-structural edits.
#[test]
fn two_pier_45_deg_gothic_arch_vault_has_zero_false_shear_failures() {
    let (table, stone, trim, _, _) = castle_material_table();
    let extent = ChunkExtent::new([0, 0, 0], [2, 1, 2]);
    let (mut writer, _res) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
    let world = Arc::clone(writer.world());

    // Ground floor z = 0..8.
    writer
        .apply(&box_op([0, 0, 0], [128, 64, 8], Mode::Fill(stone)))
        .unwrap();
    // Two piers separated by a 24-voxel clear span: left x = 16..24, right x = 48..56,
    // y = 16..48, rising to spring height z = 40.
    writer
        .apply(&box_op([16, 16, 8], [24, 48, 40], Mode::Fill(stone)))
        .unwrap();
    writer
        .apply(&box_op([48, 16, 8], [56, 48, 40], Mode::Fill(stone)))
        .unwrap();
    // 45-degree pointed Gothic vault over the 24-voxel span (x = 24..48, half-span = 12):
    // rises 1:1 from z = 40 at x = 24 / 47 up to z = 52 at the crown x = 35..36, 4 voxels thick.
    for x in 24..48i32 {
        let dist_from_pier = (x - 24).min(47 - x);
        let z0 = 40 + dist_from_pier;
        writer
            .apply(&box_op([x, 16, z0], [x + 1, 48, z0 + 6], Mode::Fill(trim)))
            .unwrap();
    }

    let mut grid = CoarseGrid::build(&world);
    let settings = StressSettings::DEFAULT;

    // Query every occupied brick of the arch/vault.
    let mut all_cells = Vec::new();
    for x in 2..=7 {
        for y in 2..=5 {
            for z in 1..=8 {
                let c = CellCoord([x, y, z]);
                if grid.cell_at(c).is_some_and(|cc| cc.solid > 0) {
                    all_cells.push(c);
                }
            }
        }
    }
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &all_cells),
        [],
        "intact 24-voxel 45-deg Gothic arch must report 0 shear failures"
    );

    // Chip a non-structural cosmetic voxel on a pier and on the arch haunch -> still 0 failures.
    let chip = writer
        .apply(&box_op([16, 16, 20], [18, 18, 22], Mode::Carve))
        .unwrap();
    let changed: Vec<CellCoord> = grid
        .update(&world, &chip)
        .iter()
        .map(|c| c.cell())
        .collect();
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed),
        []
    );
}

/// Scenario 2b: Untouched `apps/castle`-proportioned Gothic church nave bay (arcade piers,
/// clerestory walls, parabolic lierne groin vault over `HALF = 40` / `SPRING = 218` / `APEX = 270`,
/// lean-to aisle roof, and `45 deg` flying buttresses) reports `0` false shear failures.
#[test]
fn castle_church_rib_vault_and_flying_buttress_chunk_reports_zero_false_shear_failures() {
    let (table, stone, trim, _, _) = castle_material_table();
    // 2 x 4 x 5 chunks = 128 x 256 x 320 voxels covering one full Gothic nave bay + both aisles
    // + flying buttresses + groin vault from floor to roof ridge.
    let extent = ChunkExtent::new([0, 0, 0], [2, 4, 5]);
    let source = FnSource(|[x, y, z]: [i32; 3]| {
        if z < 8 {
            return stone;
        }
        // Centre the nave axis at y = 128; bay spans x = 24..64 (BAY = 40).
        let ay = (y - 128).abs();
        let bx = x - 24;
        if !(0..=40).contains(&bx) || ay > 92 {
            return AIR;
        }
        // Outer aisle walls & buttress piers at ay = 80..88, up to z = 110 (piers up to z = 190).
        if (80..88).contains(&ay) {
            let on_pier = !(8..=32).contains(&bx);
            if z < 110 || (on_pier && z < 190) {
                return stone;
            }
        }
        // Nave arcade piers (z < 100) and triforium/clerestory walls (z = 100..278 EAVES) at
        // ay = 40..48, matching `apps/castle/src/church.rs`.
        if (40..48).contains(&ay) {
            let on_pier = !(8..=32).contains(&bx);
            if z < 278 && (on_pier || z >= 88) {
                return stone;
            }
        }
        // Flying buttresses on pier lines (bx < 6 or bx > 34) sloping 1:1 from (ay=80, z=140)
        // up to clerestory (ay=48, z=172), 6 voxels thick.
        if !(6..=34).contains(&bx) && (48..80).contains(&ay) {
            let h = 140 + (80 - ay);
            if (h..h + 6).contains(&z) {
                return trim;
            }
        }
        // Lean-to aisle roof from (ay=80, z=110) up to (ay=48, z=136), 4 voxels thick.
        if (48..80).contains(&ay) {
            let h = 110 + (80 - ay) * 26 / 32;
            if (h..h + 4).contains(&z) {
                return stone;
            }
        }
        // Parabolic nave groin vault (`apps/castle/src/church.rs` formula: SPRING=218, APEX=270,
        // HALF=40, BAY=40), 4 voxels thick.
        if ay < 40 && bx < 40 {
            let rx = 2 * bx - 39;
            let ry = 2 * ay;
            let hu = 270 - 52 * rx * rx / (40 * 40);
            let hv = 270 - 52 * ry * ry / (4 * 40 * 40);
            let h = hu.max(hv);
            if (h..h + 4).contains(&z) {
                return trim;
            }
        }
        AIR
    });

    let world = World::generate_with_threads(extent, &source, &table, 1);
    let grid = CoarseGrid::build(&world);
    let settings = StressSettings::DEFAULT;

    // Sample cells across vault spring, vault apex, flying buttresses, lean-to roof and piers.
    let mut query_cells = Vec::new();
    for cx in 3..=8 {
        for cy in 5..=26 {
            for cz in 12..=34 {
                let c = CellCoord([cx, cy, cz]);
                if grid.cell_at(c).is_some_and(|cc| cc.solid > 0) {
                    query_cells.push(c);
                }
            }
        }
    }
    assert!(query_cells.len() > 100);
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &query_cells),
        [],
        "untouched Gothic church rib vaults and flying buttresses must report 0 shear failures"
    );
}

/// Scenario 3: Carving a `2/3`-diameter felling wedge at `z = 4..6` in a `6`-voxel-radius
/// `30 m` (`300`-voxel tall) tree trunk with sparse `< 64`-voxel outer foliage/twig bricks snaps
/// ONLY the `z = 5` wood hinge, includes `100 %` of attached `< 64`-voxel canopy/spire fringe
/// bricks (`0` floating voxels left above `z = 6`), and leaves the rooted stump `z = 0..4` and
/// ground bricks `100 %` untouched after `seam + Detach`.
#[test]
fn tree_felling_wedge_snaps_z5_hinge_sweeps_all_fringe_and_spares_stump() {
    let (table, stone, _, wood, leaf) = castle_material_table();
    // 2 x 2 x 6 chunks = 128 x 128 x 384 voxels (38.4 m tall).
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 6]);
    let cx = 64i32;
    let cy = 64i32;

    // Build ground z = 0..2, 6-voxel-radius 30 m trunk z = 2..302, solid canopy z = 240..308,
    // and sparse `< 64`-voxel outer foliage/twig fringe bricks sticking out around the canopy
    // and spire tip (z = 308..324).
    let source = FnSource(move |[x, y, z]: [i32; 3]| {
        if z < 2 {
            return stone;
        }
        let dx = x - cx;
        let dy = y - cy;
        let r2 = dx * dx + dy * dy;
        // 6-voxel-radius trunk from z = 2..302.
        if (2..302).contains(&z) && r2 <= 36 {
            return wood;
        }
        // Dense canopy core z = 248..296, radius 20.
        if (248..296).contains(&z) && r2 <= 20 * 20 {
            return leaf;
        }
        // Sparse outer `< 64`-voxel leaf/twig fringe bricks protruding around x = cx + 20..28,
        // x = cx - 28..cx - 20 (3x3x3 = 27 voxels per brick < 64) and a thin 2x2 spire twig
        // rising above the crown z = 302..318 (32 voxels per brick < 64).
        if (264..267).contains(&z)
            && (cy - 1..cy + 2).contains(&y)
            && ((cx + 20..cx + 30).contains(&x) || (cx - 29..cx - 19).contains(&x))
        {
            return leaf;
        }
        if (302..318).contains(&z) && (cx..cx + 2).contains(&x) && (cy..cy + 2).contains(&y) {
            return leaf;
        }
        AIR
    });

    let (mut writer, _res) = World::generate_with_threads(extent, &source, &table, 1).into_writer();
    let world = Arc::clone(writer.world());
    let mut grid = CoarseGrid::build(&world);
    let settings = StressSettings::DEFAULT;

    // Confirm the outer twig bricks genuinely hold 1..=63 voxels (< solid_min = 64).
    let east_fringe = CellCoord([(cx + 24) / 8, cy / 8, 264 / 8]);
    let top_fringe = CellCoord([cx / 8, cy / 8, 312 / 8]);
    let east_solid = grid.cell_at(east_fringe).unwrap().solid;
    let top_solid = grid.cell_at(top_fringe).unwrap().solid;
    assert!((1..64).contains(&east_solid), "east fringe {east_solid}");
    assert!((1..64).contains(&top_solid), "top fringe {top_solid}");

    // Minor bark graze (1 voxel deep) must NOT fell the 30 m tree.
    let graze = writer
        .apply(&box_op(
            [cx - 6, cy - 2, 16],
            [cx - 5, cy + 2, 18],
            Mode::Carve,
        ))
        .unwrap();
    let graze_cells: Vec<CellCoord> = grid
        .update(&world, &graze)
        .iter()
        .map(|c| c.cell())
        .collect();
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &graze_cells),
        [],
        "minor bark graze must not fell the tree"
    );

    // Record exact stump z = 0..4 (ground z = 0..2 + trunk stump z = 2..4) before felling wedge.
    let stump_before = world
        .count_in_box([cx - 8, cy - 8, 0], [cx + 8, cy + 8, 3])
        .unwrap();

    // Carve a 2/3-diameter felling wedge at z = 4..6 (removes x in cx-6..cx+2, leaving hinge x in
    // cx+2..=cx+6 of thickness 4 voxels at z = 4..6; narrowest hinge is at z = 5).
    let wedge = writer
        .apply(&box_op(
            [cx - 6, cy - 6, 4],
            [cx + 2, cy + 7, 7],
            Mode::Carve,
        ))
        .unwrap();
    let changed: Vec<CellCoord> = grid
        .update(&world, &wedge)
        .iter()
        .map(|c| c.cell())
        .collect();

    let failures = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(
        failures.len(),
        1,
        "expected exactly one hinge shear failure"
    );
    let f = &failures[0];
    assert!(f.wood_prop, "tree trunk hinge must set wood_prop = true");

    // Seam snaps ONLY z = 5!
    let (slo, shi) = f.seam.shape.voxel_bounds().expect("non-empty hinge seam");
    assert_eq!(slo[2], 5, "hinge seam must start at z = 5");
    assert_eq!(shi[2], 5, "hinge seam must end at z = 5 (1 voxel thick)");

    // Swept fringe cells (`< 64` voxels) must be 100% included!
    assert!(
        f.cells.contains(&east_fringe),
        "east <64-voxel leaf fringe must be swept into failure cells"
    );
    assert!(
        f.cells.contains(&top_fringe),
        "top <64-voxel spire twig fringe must be swept into failure cells"
    );

    // Apply seam, then simulate split-brick detach of every voxel in `f.cells` with z >= 6.
    let seam_res = writer.apply(&f.seam).unwrap();
    assert!(!seam_res.changed_from.is_empty());
    grid.update(&world, &seam_res);

    // Verify z = 5 across the trunk is now 100% air (completely severed from stump z = 0..4).
    assert_eq!(
        world
            .count_in_box([cx - 6, cy - 6, 5], [cx + 6, cy + 6, 5])
            .unwrap(),
        [(AIR, 13 * 13)]
    );
    // Verify rooted stump z = 0..4 and ground bricks are 100% untouched!
    assert_eq!(
        world
            .count_in_box([cx - 8, cy - 8, 0], [cx + 8, cy + 8, 3])
            .unwrap(),
        stump_before,
        "rooted stump z = 0..4 and ground bricks must remain 100% untouched"
    );

    // Carve all voxels at z >= 6 inside `f.cells` (matching split-brick `Op::Detach`) and assert
    // ZERO floating voxels remain anywhere above z = 6!
    for &c in &f.cells {
        let bmin = c.min_voxel().0;
        let lo = [bmin[0], bmin[1], bmin[2].max(6)];
        let hi = [bmin[0] + 8, bmin[1] + 8, bmin[2] + 8];
        if lo[2] < hi[2] {
            writer.apply(&box_op(lo, hi, Mode::Carve)).unwrap();
        }
    }
    let remaining_above = world.count_in_box([0, 0, 6], [127, 127, 383]).unwrap();
    assert_eq!(
        remaining_above.iter().filter(|&&(m, _)| m != AIR).count(),
        0,
        "0 floating voxels may remain above z = 6 after seam + detach: {remaining_above:?}"
    );
    assert_eq!(
        world
            .count_in_box([cx - 8, cy - 8, 0], [cx + 8, cy + 8, 3])
            .unwrap(),
        stump_before,
        "stump and ground bricks must still be 100% untouched after detach"
    );
}

/// Fringe sweep on `SupportSettings::find_unsupported_or_disconnected_with_stats`:
/// (1) an undercut tree sweeps `100 %` of attached `< 64`-voxel outer leaf bricks (`0` Swiss-cheese
/// remnants), and (2) a `2`-voxel leaf touch to a neighboring grounded tree NEVER anchors the
/// undercut tree (while keeping the neighbor-touching fringe brick attached to the neighbor).
#[test]
fn unsupported_sweeps_fringe_bricks_and_two_voxel_leaf_touch_never_anchors_neighbor() {
    let (table, stone, _, wood, leaf) = castle_material_table();
    let extent = ChunkExtent::new([0, 0, 0], [2, 1, 1]);
    let (mut writer, _res) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
    let world = Arc::clone(writer.world());

    // Floor z = 0..8.
    writer
        .apply(&box_op([0, 0, 0], [128, 64, 8], Mode::Fill(stone)))
        .unwrap();
    // Tree A (left): trunk cell (2, 3, 1..=2), dense crown cell (2, 3, 3) (512 voxels).
    writer
        .apply(&box_op([16, 24, 8], [24, 32, 32], Mode::Fill(wood)))
        .unwrap();
    // Outer <64-voxel fringe leaf brick on Tree A's west side: cell (1, 3, 3) with 27 voxels.
    writer
        .apply(&box_op([13, 25, 25], [16, 28, 28], Mode::Fill(leaf)))
        .unwrap();
    // Outer <64-voxel fringe leaf brick on Tree A's top: cell (2, 3, 4) with 16 voxels.
    writer
        .apply(&box_op([18, 26, 32], [20, 28, 36], Mode::Fill(leaf)))
        .unwrap();
    // Tree B (right, grounded): trunk + crown cells (4, 3, 1..=3).
    writer
        .apply(&box_op([32, 24, 8], [40, 32, 32], Mode::Fill(wood)))
        .unwrap();
    // Bridge cell (3, 3, 3) between Tree A and Tree B holds ONLY 2 leaf voxels (< 64), touching
    // both crowns!
    writer
        .apply(&box_op([24, 26, 26], [25, 27, 27], Mode::Fill(leaf)))
        .unwrap();
    writer
        .apply(&box_op([31, 26, 26], [32, 27, 27], Mode::Fill(leaf)))
        .unwrap();

    let mut grid = CoarseGrid::build(&world);
    let params = SupportSettings::DEFAULT;
    assert_eq!(grid.cell_at(CellCoord([1, 3, 3])).unwrap().solid, 27);
    assert_eq!(grid.cell_at(CellCoord([2, 3, 4])).unwrap().solid, 16);
    assert_eq!(grid.cell_at(CellCoord([3, 3, 3])).unwrap().solid, 2);

    // Undercut Tree A's trunk at cell (2, 3, 1).
    let cut = writer
        .apply(&box_op([16, 24, 8], [24, 32, 16], Mode::Carve))
        .unwrap();
    let changed: Vec<CellCoord> = grid.update(&world, &cut).iter().map(|c| c.cell()).collect();

    let (regions, _) = params.find_unsupported_or_disconnected_with_stats(
        &world,
        &grid,
        &Anchors::default(),
        &changed,
    );
    assert_eq!(
        regions.len(),
        1,
        "2-voxel leaf touch must NOT anchor undercut Tree A to grounded Tree B"
    );
    let r = &regions[0];
    // Core cells (2, 3, 2) + (2, 3, 3) PLUS both isolated <64 fringe bricks (1, 3, 3) and (2, 3, 4).
    assert!(r.cells.contains(&CellCoord([2, 3, 2])));
    assert!(r.cells.contains(&CellCoord([2, 3, 3])));
    assert!(r.cells.contains(&CellCoord([1, 3, 3])));
    assert!(r.cells.contains(&CellCoord([2, 3, 4])));
    // Cell (3, 3, 3) touches grounded Tree B at distance 1 (same as Tree A), so it stays with
    // grounded Tree B instead of detaching Tree B or leaving a floating brick.
    assert!(!r.cells.contains(&CellCoord([3, 3, 3])));
    assert!(!r.cells.contains(&CellCoord([4, 3, 3])));
    let total_voxels: u32 = r.counts.iter().map(|&(_, n)| n).sum();
    assert_eq!(total_voxels, 512 + 512 + 27 + 16);
}

#[test]
fn duplicate_changed_cells_dedup_before_candidate_expansion_in_support_and_stress() {
    let (table, stone, _, _, _) = castle_material_table();
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) = World::generate(extent, &UniformSource(AIR), &table).into_writer();
    let world = Arc::clone(writer.world());
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 8], Mode::Fill(stone)))
        .unwrap();
    writer
        .apply(&box_op([16, 16, 16], [24, 24, 24], Mode::Fill(stone)))
        .unwrap();
    let grid = CoarseGrid::build(&world);
    let single = [CellCoord([2, 2, 2])];
    let dup = vec![CellCoord([2, 2, 2]); 25_000];

    let sup_one = find_unsupported_with_stats(
        &world,
        &grid,
        &SupportSettings::DEFAULT,
        &Anchors::default(),
        &single,
    );
    let sup_dup = find_unsupported_with_stats(
        &world,
        &grid,
        &SupportSettings::DEFAULT,
        &Anchors::default(),
        &dup,
    );
    assert_eq!(sup_dup, sup_one);
    assert_eq!(sup_dup.0.len(), 1);

    let str_one = find_overstressed_with_stats(
        &world,
        &grid,
        &StressSettings::DEFAULT,
        &Anchors::default(),
        &single,
    );
    let str_dup = find_overstressed_with_stats(
        &world,
        &grid,
        &StressSettings::DEFAULT,
        &Anchors::default(),
        &dup,
    );
    assert_eq!(str_dup, str_one);
}
