//! Constitutive tributary load-path DAG, opposing-arch thrust equilibrium, compressive pier and
//! keystone-neck crushing, cavern-roof shoring relief, and timber vs masonry cantilever / sliver
//! failure (ADR-0144, Plan 0205 Phase 1).

use std::sync::Arc;

use svet_world::*;

fn box_op(lo: [i32; 3], hi: [i32; 3], mode: Mode) -> EditOp {
    let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
    EditOp::box_(f(lo), f(hi), mode)
}

struct Mats {
    table: MaterialTable,
    ashlar: MaterialId,
    limestone: MaterialId,
    iron: MaterialId,
    oak: MaterialId,
    bedrock: MaterialId,
}

fn constitutive_table() -> Mats {
    let mut table = MaterialTable::new();
    let ashlar = table.push(Material {
        hardness: 600,
        density: 2450,
        friction: 184,
        restitution: 8,
        compressive_strength: 2600,
        tensile_strength: 190,
        ..Material::named("ashlar")
    });
    let limestone = table.push(Material {
        hardness: 550,
        density: 2400,
        friction: 186,
        restitution: 8,
        compressive_strength: 2500,
        tensile_strength: 180,
        ..Material::named("limestone")
    });
    let iron = table.push(Material {
        hardness: 1100,
        density: 7850,
        friction: 120,
        restitution: 44,
        compressive_strength: 6500,
        tensile_strength: 6000,
        ..Material::named("wrought iron")
    });
    let oak = table.push(Material {
        hardness: 210,
        density: 720,
        friction: 160,
        restitution: 24,
        compressive_strength: 1300,
        tensile_strength: 1800,
        ..Material::named("oak")
    });
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        hardness: 1500,
        density: 3000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    Mats {
        table,
        ashlar,
        limestone,
        iron,
        oak,
        bedrock,
    }
}

/// Builds a 4-pier belfry (`3 x 3` cells, `18` cells tall above `4` `1x1` piers at `cz = 1..=3`
/// standing on a ground slab `cz = 0`) with configurable pier material (`pier_mat`).
fn build_belfry(mats: &Mats, pier_mat: MaterialId) -> (WorldWriter, Arc<World>, CoarseGrid) {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    let world = Arc::clone(writer.world());

    // Ground slab z = 0..8 (cz = 0).
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 8], Mode::Fill(mats.bedrock)))
        .unwrap();
    // Four 1x1-cell piers at corners (2,2), (4,2), (2,4), (4,4), z = 8..32 (cz = 1..=3).
    for &(px, py) in &[(16, 16), (32, 16), (16, 32), (32, 32)] {
        writer
            .apply(&box_op(
                [px, py, 8],
                [px + 8, py + 8, 32],
                Mode::Fill(pier_mat),
            ))
            .unwrap();
    }
    // Belfry superstructure: 3 x 3 cells (x = 16..40, y = 16..40), z = 32..176 (cz = 4..=21,
    // 18 cells tall -> intact H_eff ~ 348 vox/pier; lone pier H_eff ~ 1320 vox -> crushes ashlar
    // while wrought iron holds with > 2x margin).
    writer
        .apply(&box_op(
            [16, 16, 32],
            [40, 40, 176],
            Mode::Fill(mats.ashlar),
        ))
        .unwrap();

    let grid = CoarseGrid::build(&world);
    (writer, world, grid)
}

/// Done-when (1): An intact 4-pier ashlar belfry conserves tributary dead weight across its 4
/// piers to the single unit (`sum(anchor_loads) == total_weight`) with `0` failures, alongside
/// untouched `apps/castle` and `apps/notre-dame`-proportioned vaults and buttresses.
#[test]
fn intact_four_pier_belfry_conserves_weight_and_cathedral_vaults_hold() {
    let mats = constitutive_table();
    let (_writer, world, grid) = build_belfry(&mats, mats.ashlar);
    let settings = StressSettings::DEFAULT;
    let seed = [CellCoord([2, 2, 1])];

    let graph = compute_load_graph(&world, &grid, &settings, &Anchors::default(), &seed);
    assert!(!graph.cells.is_empty());
    let total_weight: u64 = graph.cells.iter().map(|c| c.self_weight).sum();
    let anchor_sum: u64 = graph.anchor_loads.iter().map(|&(_, w)| w).sum();
    assert_eq!(
        anchor_sum, total_weight,
        "tributary dead weight must conserve to the exact single unit"
    );
    assert_eq!(
        graph.anchor_loads.len(),
        4,
        "load must deliver cleanly into all 4 pier anchors: {:?}",
        graph.anchor_loads
    );
    for &(anchor, load) in &graph.anchor_loads {
        assert!(
            load * 5 >= total_weight && load * 3 <= total_weight,
            "pier anchor {anchor:?} load {load} should be ~25% of {total_weight}"
        );
    }
    assert!(
        graph.cells.iter().all(|c| c.utilization_permille < 500),
        "intact 4-pier belfry must hold comfortable compressive safety margin"
    );
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &seed),
        [],
        "intact 4-pier ashlar belfry must report 0 failures"
    );

    // Untouched Notre-Dame-proportioned 5 cm nave bay (28-vox piers, 140-vox bay, 240-vox clear
    // span, pointed vault rising from z = 280 to z = 360 and double-tier flying buttresses) ->
    // 0 false failures.
    let nd_extent = ChunkExtent::new([0, 0, 0], [3, 6, 6]);
    let ashlar = mats.ashlar;
    let oak = mats.oak;
    let nd_source = FnSource(move |[x, y, z]: [i32; 3]| {
        if z < 8 {
            return ashlar;
        }
        let ay = (y - 192).abs();
        let bx = x - 24;
        if !(0..=140).contains(&bx) || ay > 176 {
            return AIR;
        }
        let on_pier = !(28..=112).contains(&bx);
        // Outer buttress piers (ay = 148..172) up to z = 296.
        if (148..172).contains(&ay) && (z < 120 || (on_pier && z < 296)) {
            return ashlar;
        }
        // Main nave arcade piers (ay = 120..144), pointed Gothic arcade arch (spring z = 112 ->
        // crown z = 160 across clear span bx = 28..112), and clerestory walls up to z = 368.
        if (120..144).contains(&ay) && z < 368 {
            let arcade_z = if on_pier {
                0
            } else {
                let du = (bx - 70).abs();
                160 - (48 * du * du) / (42 * 42)
            };
            if z >= arcade_z {
                return ashlar;
            }
        }
        // Flying buttresses on pier lines sloping from (ay=148, z=216) up to (ay=120, z=244).
        if !(24..=116).contains(&bx) && (120..148).contains(&ay) {
            let h = 216 + (148 - ay);
            if (h..h + 10).contains(&z) {
                return ashlar;
            }
        }
        // Pointed Gothic nave vault over clear half-span 120 (z = 260 at spring -> z = 360 crown).
        if ay < 120 && bx < 140 {
            let h = 360 - (100 * ay * ay) / (120 * 120);
            if (h..h + 8).contains(&z) {
                return ashlar;
            }
        }
        // La Foret oak roof truss beam spanning above the vault at z = 368..376.
        if on_pier && ay <= 120 && (368..376).contains(&z) {
            return oak;
        }
        AIR
    });
    let nd_world = World::generate_with_threads(nd_extent, &nd_source, &mats.table, 1);
    let nd_grid = CoarseGrid::build(&nd_world);
    let nd_probe = [
        CellCoord([4, 24, 45]),
        CellCoord([4, 16, 20]),
        CellCoord([4, 19, 30]),
    ];
    assert_eq!(
        find_overstressed(
            &nd_world,
            &nd_grid,
            &settings,
            &Anchors::default(),
            &nd_probe
        ),
        [],
        "untouched Notre-Dame-proportioned nave piers, vaults and buttresses must report 0 failures"
    );
}

/// Done-when (2): Carving out 3 of the 4 piers redirects `> 90 %` of belfry `tributary_weight`
/// onto the lone ashlar pier and emits a compressive pier-crush `ShearFailure` (`wood_prop ==
/// false`), whereas an identical lone wrought-iron pier (`sigma_c = 6500`) holds (`0` failures).
#[test]
fn three_of_four_pier_undercut_crushes_ashlar_pier_but_wrought_iron_holds() {
    let mats = constitutive_table();
    let settings = StressSettings::DEFAULT;

    // Case A: Ashlar lone pier crushes.
    let (mut writer, world, mut grid) = build_belfry(&mats, mats.ashlar);
    let mut changed = Vec::new();
    for &(px, py) in &[(32, 16), (16, 32), (32, 32)] {
        let res = writer
            .apply(&box_op([px, py, 8], [px + 8, py + 8, 32], Mode::Carve))
            .unwrap();
        changed.extend(grid.update(&world, &res).iter().map(|c| c.cell()));
    }
    let graph = compute_load_graph(&world, &grid, &settings, &Anchors::default(), &changed);
    let total_weight: u64 = graph.cells.iter().map(|c| c.self_weight).sum();
    let lone_pier = graph
        .cells
        .iter()
        .find(|c| c.cell == CellCoord([2, 2, 1]))
        .expect("lone pier in load graph");
    assert!(
        lone_pier.tributary_weight * 10 > total_weight * 9,
        "lone pier must carry > 90% of belfry dead weight: {} vs {}",
        lone_pier.tributary_weight,
        total_weight
    );
    assert!(
        lone_pier.utilization_permille >= 1000,
        "lone ashlar pier must exceed compressive capacity, got {} permille",
        lone_pier.utilization_permille
    );
    let failures = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(
        failures.len(),
        1,
        "overloaded lone ashlar pier must emit 1 compressive pier-crush ShearFailure"
    );
    assert!(
        !failures[0].wood_prop,
        "ashlar pier crush must set wood_prop = false"
    );
    assert!(failures[0].cells.contains(&CellCoord([2, 2, 4])));

    // Case B: Identical lone wrought-iron pier (`sigma_c = 6500`) holds (`0` failures).
    let (mut writer_fe, world_fe, mut grid_fe) = build_belfry(&mats, mats.iron);
    let mut changed_fe = Vec::new();
    for &(px, py) in &[(32, 16), (16, 32), (32, 32)] {
        let res = writer_fe
            .apply(&box_op([px, py, 8], [px + 8, py + 8, 32], Mode::Carve))
            .unwrap();
        changed_fe.extend(grid_fe.update(&world_fe, &res).iter().map(|c| c.cell()));
    }
    let graph_fe = compute_load_graph(
        &world_fe,
        &grid_fe,
        &settings,
        &Anchors::default(),
        &changed_fe,
    );
    let iron_pier = graph_fe
        .cells
        .iter()
        .find(|c| c.cell == CellCoord([2, 2, 1]))
        .expect("lone iron pier in load graph");
    assert!(
        iron_pier.utilization_permille < 1000,
        "lone wrought-iron pier must hold below 1000 permille, got {}",
        iron_pier.utilization_permille
    );
    assert_eq!(
        find_overstressed(
            &world_fe,
            &grid_fe,
            &settings,
            &Anchors::default(),
            &changed_fe
        ),
        [],
        "identical lone wrought-iron pier must hold with 0 failures"
    );
}

/// Builds a `32 m` (`320`-voxel) shallow stone arch bridge (`rise = 64` voxels, slope `< 45 deg`
/// across the central `160` voxels) spanning `x = 32..352` between grounded bank abutments.
fn build_32m_arch_bridge(mats: &Mats) -> (WorldWriter, Arc<World>, CoarseGrid) {
    let extent = ChunkExtent::new([0, 0, 0], [6, 1, 2]);
    let ashlar = mats.ashlar;
    let bedrock = mats.bedrock;
    // Span x = 32..352 (320 voxels, center cx = 192, half-span = 160).
    // Parabolic intrados: z_bot(x) = 16 + 64 * (1 - ((x - 192) / 160)^2), rising from z = 16 at
    // springers (x = 32, 352) to z = 80 at crown (x = 192): rise = 64 voxels, slope |dz/dx| <=
    // 0.4 across central 160 voxels (x = 112..272) and <= 0.8 everywhere!
    // Crown ring thickness = 16 voxels (z = 80..96); deck top = z = 96; parapets on y = 16..18
    // and y = 46..48 at z = 96..106.
    let source = FnSource(move |[x, y, z]: [i32; 3]| {
        if z < 8 {
            return bedrock;
        }
        if !(16..48).contains(&y) {
            return AIR;
        }
        // Solid bank abutments at x < 32 and x >= 352 up to deck height z = 96.
        if !(32..352).contains(&x) && z < 96 {
            return bedrock;
        }
        if (32..352).contains(&x) {
            let dx = x - 192;
            let z_bot = 16 + 64 - (64 * dx * dx) / (160 * 160);
            if z >= z_bot && z < 96 {
                return ashlar;
            }
            if (96..106).contains(&z) && !(19..45).contains(&y) {
                return ashlar;
            }
        }
        AIR
    });
    let (writer, _res) =
        World::generate_with_threads(extent, &source, &mats.table, 1).into_writer();
    let world = Arc::clone(writer.world());
    let grid = CoarseGrid::build(&world);
    (writer, world, grid)
}

fn assert_keystone_cut_collapses_both_halves(
    mats: &Mats,
    settings: &StressSettings,
    label: &str,
    x0: i32,
    x1: i32,
) {
    let (mut writer, world, mut grid) = build_32m_arch_bridge(mats);
    let res = writer
        .apply(&box_op([x0, 16, 76], [x1, 48, 108], Mode::Carve))
        .unwrap();
    let changed: Vec<CellCoord> = grid.update(&world, &res).iter().map(|c| c.cell()).collect();
    let graph = compute_load_graph(&world, &grid, settings, &Anchors::default(), &changed);
    assert!(
        graph.cells.iter().all(|c| c.lateral_thrust == [0, 0]),
        "{label} keystone cut must drop lateral_thrust to [0, 0]"
    );
    let failures = find_overstressed(&world, &grid, settings, &Anchors::default(), &changed);
    assert_eq!(
        failures.len(),
        2,
        "{label} keystone cut must collapse both half-spans, got {}",
        failures.len()
    );
    assert!(
        failures.iter().any(|f| f.cells.iter().any(|c| c.0[0] < 20))
            && failures.iter().any(|f| f.cells.iter().any(|c| c.0[0] > 28)),
        "{label} keystone cut failures must cover both left and right half-bridges"
    );
}

/// Done-when (3): A `32 m` (`320`-voxel) shallow stone arch bridge (`rise = 64` voxels, slope
/// `< 45 deg` across central `160` voxels) stands with `0` failures intact or with a `20`-voxel
/// parapet hole above the deck, crushes its crown keystone neck when thinned by `80 %` (`|H| >
/// sigma_c * area`), and collapses both half-spans (`0` floating half-bridges) when either the
/// keystone or one bank's springer abutment is severed.
#[test]
fn shallow_32m_stone_arch_bridge_parapet_safe_keystone_thinning_and_breach_collapse() {
    let mats = constitutive_table();
    let settings = StressSettings::DEFAULT;

    // 3a. Intact bridge -> 0 failures and positive opposing horizontal thrust at crown.
    let (mut writer, world, mut grid) = build_32m_arch_bridge(&mats);
    let crown_probe = [CellCoord([24, 3, 10]), CellCoord([24, 3, 11])];
    let graph_intact =
        compute_load_graph(&world, &grid, &settings, &Anchors::default(), &crown_probe);
    let crown_cell = graph_intact
        .cells
        .iter()
        .find(|c| c.cell == CellCoord([24, 3, 11]))
        .expect("crown cell in load graph");
    assert_ne!(crown_cell.lateral_thrust[0], 0);
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &crown_probe),
        []
    );

    // 3b. Carve a 20-voxel parapet hole above the deck (x = 182..202, y = 16..19, z = 96..106) ->
    // 0 failures.
    let para_res = writer
        .apply(&box_op([182, 16, 96], [202, 19, 106], Mode::Carve))
        .unwrap();
    let para_cells: Vec<CellCoord> = grid
        .update(&world, &para_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &para_cells),
        []
    );

    // 3c. Thin crown keystone by ~81% (leave 3 vertical voxels z = 93..96 at x = 188..196) ->
    // crushes under concentrated thrust; applying the emitted 2-voxel crush seam (`x = 191..193`)
    // then collapses BOTH half-spans on the follow-up cascade (`0` floating half-bridges).
    let (mut writer_thin, world_thin, mut grid_thin) = build_32m_arch_bridge(&mats);
    let thin_res = writer_thin
        .apply(&box_op([188, 16, 80], [196, 48, 93], Mode::Carve))
        .unwrap();
    let thin_cells: Vec<CellCoord> = grid_thin
        .update(&world_thin, &thin_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let graph_thin = compute_load_graph(
        &world_thin,
        &grid_thin,
        &settings,
        &Anchors::default(),
        &thin_cells,
    );
    let thin_crown_util = graph_thin
        .cells
        .iter()
        .filter(|c| c.cell.0[0] == 23 || c.cell.0[0] == 24)
        .map(|c| c.utilization_permille)
        .max()
        .unwrap_or(0);
    assert!(
        thin_crown_util >= 1000,
        "80%-thinned crown keystone util {thin_crown_util}"
    );
    let thin_failures = find_overstressed(
        &world_thin,
        &grid_thin,
        &settings,
        &Anchors::default(),
        &thin_cells,
    );
    assert!(!thin_failures.is_empty() && !thin_failures[0].wood_prop);

    let seam_res = writer_thin.apply(&thin_failures[0].seam).unwrap();
    let seam_cells: Vec<CellCoord> = grid_thin
        .update(&world_thin, &seam_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let graph_cascade = compute_load_graph(
        &world_thin,
        &grid_thin,
        &settings,
        &Anchors::default(),
        &seam_cells,
    );
    assert!(
        graph_cascade
            .cells
            .iter()
            .all(|c| c.lateral_thrust == [0, 0])
    );
    let cascade_failures = find_overstressed(
        &world_thin,
        &grid_thin,
        &settings,
        &Anchors::default(),
        &seam_cells,
    );
    assert_eq!(cascade_failures.len(), 2);
    assert!(
        cascade_failures
            .iter()
            .any(|f| f.cells.iter().any(|c| c.0[0] < 20))
            && cascade_failures
                .iter()
                .any(|f| f.cells.iter().any(|c| c.0[0] > 28))
    );

    // 3d. Full-brick (`184..200`), 4-voxel straddling (`190..194`), and 4-voxel interior
    // (`194..198`) vertical keystone cuts all drop counter-thrust to 0 and collapse BOTH halves.
    assert_keystone_cut_collapses_both_halves(&mats, &settings, "full-brick", 184, 200);
    assert_keystone_cut_collapses_both_halves(&mats, &settings, "4-vox straddling", 190, 194);
    assert_keystone_cut_collapses_both_halves(&mats, &settings, "4-vox interior", 194, 198);

    // 3e. Sever right bank's springer abutment -> counter-thrust drops to 0 and full span collapses.
    let (mut writer_abut, world_abut, mut grid_abut) = build_32m_arch_bridge(&mats);
    let abut_res = writer_abut
        .apply(&box_op([344, 16, 8], [352, 48, 108], Mode::Carve))
        .unwrap();
    let abut_cells: Vec<CellCoord> = grid_abut
        .update(&world_abut, &abut_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let graph_abut = compute_load_graph(
        &world_abut,
        &grid_abut,
        &settings,
        &Anchors::default(),
        &abut_cells,
    );
    assert!(graph_abut.cells.iter().all(|c| c.lateral_thrust == [0, 0]));
    let abut_failures = find_overstressed(
        &world_abut,
        &grid_abut,
        &settings,
        &Anchors::default(),
        &abut_cells,
    );
    assert_eq!(abut_failures.len(), 1);
    assert!(
        abut_failures[0].cells.iter().any(|c| c.0[0] <= 8)
            && abut_failures[0].cells.iter().any(|c| c.0[0] >= 36)
    );
}

/// Done-when (4): Mining a cavern roof to near-limit (`utilization_permille` in `750..999`, `0`
/// failures yet), stamping a vertical timber shoring post beneath the crown reroutes tributary
/// load into the post and drops roof `utilization_permille` by `>= 40 %`, and chopping out that
/// shoring post + one more pillar notch crosses `>= 1000` into cave-in.
#[test]
fn cavern_roof_near_limit_timber_shoring_relief_and_removal_cave_in() {
    let mats = constitutive_table();
    let settings = StressSettings::DEFAULT;
    // Solid rock massif 16 x 16 x 6 cells (128 x 128 x 48 voxels) with mined-out cavern cavity
    // x = 32..88 (7 cells = 56 voxels wide), y = 32..88 (7 cells = 56 voxels deep), z = 8..32
    // (3 cells high), leaving a 1-cell (8-voxel) flat ashlar roof at z = 32..40 (cz = 4).
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 1]);
    let ashlar = mats.ashlar;
    let bedrock = mats.bedrock;
    let source = FnSource(move |[x, y, z]: [i32; 3]| {
        if z < 8 {
            return bedrock;
        }
        if z >= 40 {
            return AIR;
        }
        if (32..88).contains(&x) && (32..88).contains(&y) && (8..32).contains(&z) {
            return AIR;
        }
        ashlar
    });
    let (mut writer, _res) =
        World::generate_with_threads(extent, &source, &mats.table, 1).into_writer();
    let world = Arc::clone(writer.world());
    let mut grid = CoarseGrid::build(&world);

    let crown = CellCoord([7, 7, 4]); // center of 4..=10 x 4..=10 cavern roof
    let graph_unshored =
        compute_load_graph(&world, &grid, &settings, &Anchors::default(), &[crown]);
    let crown_util_before = graph_unshored
        .cells
        .iter()
        .find(|c| c.cell == crown)
        .expect("cavern roof crown in load graph")
        .utilization_permille;
    assert!(
        (750..=999).contains(&crown_util_before),
        "near-limit cavern roof must sit in 750..999 permille warning band, got {crown_util_before}"
    );
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &[crown]),
        [],
        "near-limit cavern roof (< 1000 permille) must report 0 failures yet"
    );

    // Stamp a vertical 1x1-cell timber shoring post beneath the crown (x = 56..64, y = 56..64,
    // z = 8..32 -> cells (7, 7, 1..=3)).
    let post_res = writer
        .apply(&box_op([56, 56, 8], [64, 64, 32], Mode::Fill(mats.oak)))
        .unwrap();
    let post_cells: Vec<CellCoord> = grid
        .update(&world, &post_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let graph_shored =
        compute_load_graph(&world, &grid, &settings, &Anchors::default(), &post_cells);
    let post_base = graph_shored
        .cells
        .iter()
        .find(|c| c.cell == CellCoord([7, 7, 1]))
        .expect("timber shoring post base in load graph");
    assert!(
        post_base.tributary_weight > post_base.self_weight * 3,
        "timber shoring post must absorb redirected roof load: trib={} self={}",
        post_base.tributary_weight,
        post_base.self_weight
    );
    let roof_util_after = graph_shored
        .cells
        .iter()
        .filter(|c| c.cell.0[2] == 4)
        .map(|c| c.utilization_permille)
        .max()
        .unwrap_or(u16::MAX);
    assert!(
        u32::from(roof_util_after) * 100 <= u32::from(crown_util_before) * 60,
        "shoring post must drop cavern roof utilization by >= 40%: before={crown_util_before} after={roof_util_after}"
    );
    assert_eq!(
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &post_cells),
        []
    );

    // Chop out the timber shoring post + carve one more pillar notch widening the cavern span
    // along X from 7 cells (56 vox) to 8 cells (64 vox) -> crosses >= 1000 into cave-in!
    let chop_res = writer
        .apply(&box_op([56, 56, 8], [64, 64, 32], Mode::Carve))
        .unwrap();
    let mut changed: Vec<CellCoord> = grid
        .update(&world, &chop_res)
        .iter()
        .map(|c| c.cell())
        .collect();
    let notch_res = writer
        .apply(&box_op([88, 32, 8], [96, 88, 32], Mode::Carve))
        .unwrap();
    changed.extend(grid.update(&world, &notch_res).iter().map(|c| c.cell()));
    // Extend cavern cavity along Y by 1 cell too so both axes widen past limit (8 x 8 cells).
    let notch_y = writer
        .apply(&box_op([32, 88, 8], [96, 96, 32], Mode::Carve))
        .unwrap();
    changed.extend(grid.update(&world, &notch_y).iter().map(|c| c.cell()));

    let graph_fail = compute_load_graph(&world, &grid, &settings, &Anchors::default(), &changed);
    let roof_util_fail = graph_fail
        .cells
        .iter()
        .filter(|c| c.cell.0[2] == 4)
        .map(|c| c.utilization_permille)
        .max()
        .unwrap_or(0);
    assert!(
        roof_util_fail >= 1000,
        "post removal + widened cavern must cross >= 1000 permille, got {roof_util_fail}"
    );
    let cave_in = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert!(
        !cave_in.is_empty(),
        "over-widened unshored cavern roof must trigger cave-in ShearFailure"
    );
}

/// Done-when (5): A `24`-voxel horizontal oak cantilever (`density = 720, sigma_t = 1800`) holds
/// while an identical limestone cantilever (`density = 2400, sigma_t = 180`) or an unbraced
/// `24`-voxel-tall, `3 x 3`-voxel blast-edge stone sliver snaps cleanly (`0` standing needles).
#[test]
fn oak_cantilever_holds_while_limestone_cantilever_and_blast_edge_sliver_snap() {
    let mats = constitutive_table();
    let settings = StressSettings::DEFAULT;

    let run_cantilever = |beam_mat: MaterialId| {
        let extent = ChunkExtent::new([0, 0, 0], [2, 1, 1]);
        let (mut writer, _res) =
            World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
        let world = Arc::clone(writer.world());
        // Ground floor + solid wall x = 0..32 (4 x 8 cells massif), z = 8..48.
        writer
            .apply(&box_op([0, 0, 0], [128, 64, 8], Mode::Fill(mats.bedrock)))
            .unwrap();
        writer
            .apply(&box_op([0, 0, 8], [32, 64, 48], Mode::Fill(mats.bedrock)))
            .unwrap();
        // 24-voxel (3-cell) horizontal cantilever sticking out from wall x = 32..56,
        // y = 24..32 (1 cell wide), z = 24..32 (1 cell deep).
        let res = writer
            .apply(&box_op([32, 24, 24], [56, 32, 32], Mode::Fill(beam_mat)))
            .unwrap();
        let mut grid = CoarseGrid::build(&world);
        let changed: Vec<CellCoord> = grid.update(&world, &res).iter().map(|c| c.cell()).collect();
        let seed = if changed.is_empty() {
            vec![
                CellCoord([4, 3, 3]),
                CellCoord([5, 3, 3]),
                CellCoord([6, 3, 3]),
            ]
        } else {
            changed
        };
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &seed)
    };

    assert_eq!(
        run_cantilever(mats.oak),
        [],
        "24-voxel horizontal oak cantilever must hold with 0 failures"
    );
    let lime_failures = run_cantilever(mats.limestone);
    assert_eq!(
        lime_failures.len(),
        1,
        "24-voxel horizontal limestone cantilever must snap cleanly"
    );
    assert!(!lime_failures[0].wood_prop);
    assert!(lime_failures[0].cells.contains(&CellCoord([6, 3, 3])));

    // Unbraced 24-voxel-tall, 3 x 3-voxel blast-edge stone sliver standing at x = 25..28,
    // y = 25..28, z = 8..32 after a blast carves away the rest of the wall around it.
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    let world = Arc::clone(writer.world());
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 8], Mode::Fill(mats.bedrock)))
        .unwrap();
    writer
        .apply(&box_op(
            [24, 24, 8],
            [48, 40, 32],
            Mode::Fill(mats.limestone),
        ))
        .unwrap();
    let mut grid = CoarseGrid::build(&world);
    // Blast away everything except the 3 x 3 x 24 stone sliver at x = 25..28, y = 25..28, z = 8..32.
    let mut changed = Vec::new();
    for (lo, hi) in [
        ([24, 24, 8], [25, 40, 32]),
        ([28, 24, 8], [48, 40, 32]),
        ([25, 24, 8], [28, 25, 32]),
        ([25, 28, 8], [28, 40, 32]),
    ] {
        let r = writer.apply(&box_op(lo, hi, Mode::Carve)).unwrap();
        changed.extend(grid.update(&world, &r).iter().map(|c| c.cell()));
    }
    let sliver_failures =
        find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(
        sliver_failures.len(),
        1,
        "unbraced 24-voxel-tall 3x3 blast-edge stone sliver must snap cleanly"
    );
    assert!(!sliver_failures[0].wood_prop);
    // Apply seam + detach cells above seam -> 0 standing needle voxels remain above z = 8!
    let f = &sliver_failures[0];
    let (slo, _) = f.seam.shape.voxel_bounds().expect("sliver seam bounds");
    writer.apply(&f.seam).unwrap();
    for &c in &f.cells {
        let bmin = c.min_voxel().0;
        let lo = [bmin[0], bmin[1], bmin[2].max(slo[2] as i32)];
        let hi = [bmin[0] + 8, bmin[1] + 8, bmin[2] + 8];
        if lo[2] < hi[2] {
            writer.apply(&box_op(lo, hi, Mode::Carve)).unwrap();
        }
    }
    let rem = world.count_in_box([24, 24, 9], [47, 39, 32]).unwrap();
    assert_eq!(
        rem.iter().filter(|&&(m, _)| m != AIR).count(),
        0,
        "0 standing needle voxels may remain after sliver snap: {rem:?}"
    );
}

#[test]
fn thin_hanging_upper_breach_cross_lip_snaps_cleanly() {
    let mats = constitutive_table();
    let settings = StressSettings::default();
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    let world = Arc::clone(writer.world());
    // Solid bedrock floor + thick tower wall (`x = 16..32, y = 16..48, z = 8..48`).
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 8], Mode::Fill(mats.bedrock)))
        .unwrap();
    writer
        .apply(&box_op([16, 16, 8], [32, 48, 48], Mode::Fill(mats.ashlar)))
        .unwrap();
    // Add an upper-breach thin (`2`-voxel thick) cross-shaped stone tooth sticking out and
    // hanging down from the tower upper rim (`x = 34..36, y = 30..32, z = 24..40` with a
    // crossbar at `x = 34..36, y = 27..35, z = 32..34`, attached to an upper overhang at
    // `x = 32..36, y = 28..36, z = 40..48`), matching Run 5's `05b` hanging breach lip.
    writer
        .apply(&box_op([32, 28, 40], [36, 36, 48], Mode::Fill(mats.ashlar)))
        .unwrap();
    writer
        .apply(&box_op([34, 30, 24], [36, 32, 40], Mode::Fill(mats.ashlar)))
        .unwrap();
    writer
        .apply(&box_op([34, 27, 32], [36, 35, 34], Mode::Fill(mats.ashlar)))
        .unwrap();
    let mut grid = CoarseGrid::build(&world);
    // Carve the breach cavity right below and around the hanging cross-lip.
    let res = writer
        .apply(&box_op([32, 24, 8], [44, 40, 24], Mode::Carve))
        .unwrap();
    let mut changed: Vec<CellCoord> = grid.update(&world, &res).iter().map(|c| c.cell()).collect();
    // Seed with the adjacent breach cells touching the hanging lip (`x = 32..40, z = 24..40`).
    changed.push(CellCoord([4, 3, 3]));
    changed.push(CellCoord([4, 3, 4]));
    let failures = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert!(
        !failures.is_empty(),
        "thin hanging upper breach cross-lip must emit a ShearFailure"
    );
    assert!(failures.iter().all(|f| !f.wood_prop));
    for f in &failures {
        writer.apply(&f.seam).unwrap();
        for &c in &f.cells {
            let bmin = c.min_voxel().0;
            writer
                .apply(&box_op(bmin, bmin.map(|v| v + 8), Mode::Carve))
                .unwrap();
        }
    }
    let rem = world.count_in_box([32, 26, 24], [36, 36, 39]).unwrap();
    assert_eq!(
        rem.iter().filter(|&&(m, _)| m != AIR).count(),
        0,
        "0 hanging cross-lip voxels may remain after snapping: {rem:?}"
    );
}

#[test]
fn zero_support_floating_sub_brick_island_detaches_cleanly() {
    let mats = constitutive_table();
    let settings = StressSettings::default();
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    let world = Arc::clone(writer.world());
    // Ground floor + adjacent solid wall at `x = 16..24, y = 16..48, z = 8..48`.
    writer
        .apply(&box_op([0, 0, 0], [64, 64, 8], Mode::Fill(mats.bedrock)))
        .unwrap();
    writer
        .apply(&box_op([16, 16, 8], [24, 48, 48], Mode::Fill(mats.ashlar)))
        .unwrap();
    // 24-voxel (`2 x 3 x 4`) stone island floating in brick `(3, 3, 3)` (`x = 26..28, y = 26..29,
    // z = 26..30`) with a 2-voxel air gap from the wall at `x = 24`: `find_unsupported` ignores
    // it because brick `(2, 3, 3)` is `>= solid_min`, so `lip.rs` must detach it!
    writer
        .apply(&box_op([26, 26, 26], [28, 29, 30], Mode::Fill(mats.ashlar)))
        .unwrap();
    let grid = CoarseGrid::build(&world);
    let changed = [CellCoord([3, 3, 2]), CellCoord([3, 3, 3])];
    let failures = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(
        failures.len(),
        1,
        "0-support floating 24-voxel stone island must emit 1 ShearFailure: {failures:?}"
    );
    assert!(!failures[0].wood_prop);
    assert!(failures[0].cells.contains(&CellCoord([3, 3, 3])));
}

#[test]
fn cantilevered_curved_crenellated_parapet_ring_snaps_without_clipping_curtain_wall() {
    let mats = constitutive_table();
    let settings = StressSettings::default();
    let extent = ChunkExtent::new([0, 0, 0], [2, 2, 1]);
    let (mut writer, _res) =
        World::generate(extent, &UniformSource(AIR), &mats.table).into_writer();
    let world = Arc::clone(writer.world());
    // Ground floor + grounded curtain wall at `x = 16..32, y = 32..96, z = 8..48` (solid bricks).
    writer
        .apply(&box_op([0, 0, 0], [128, 128, 8], Mode::Fill(mats.bedrock)))
        .unwrap();
    writer
        .apply(&box_op([16, 32, 8], [32, 96, 48], Mode::Fill(mats.ashlar)))
        .unwrap();
    // Curved 20-brick horizontal crenellated stone parapet ring (~40 voxels per brick, `< 64`)
    // projecting eastward (`+X`) from the curtain wall at `z = 40..48` (`cz = 5`) after the
    // supporting tower at `z = 8..40` collapsed!
    // Ring perimeter cells around `(cx = 4..=10, cy = 5..=10)` at `cz = 5` (20 cells, 1-end attach
    // at `(4, 5, 5)` touching curtain wall `(3, 5, 5)` only).
    let mut ring_cells = Vec::new();
    for cx in 4..=10 {
        ring_cells.push(CellCoord([cx, 5, 5]));
    }
    for cy in 6..=10 {
        ring_cells.push(CellCoord([10, cy, 5]));
    }
    for cx in (5..=9).rev() {
        ring_cells.push(CellCoord([cx, 10, 5]));
    }
    for cy in (7..=9).rev() {
        ring_cells.push(CellCoord([5, cy, 5]));
    }
    assert_eq!(ring_cells.len(), 20);
    // Fill a thin crenellated parapet band (`5` voxels tall x `8` voxels long x `1` voxel thick =
    // `40` voxels/brick, touching across brick faces) along the ring.
    for &c in &ring_cells {
        let lo = c.min_voxel().0;
        writer
            .apply(&box_op(
                [lo[0], lo[1], lo[2]],
                [lo[0] + 8, lo[1] + 8, lo[2] + 1],
                Mode::Fill(mats.ashlar),
            ))
            .unwrap();
        // Carve 24 interior voxels so each brick has exactly `40` solid voxels (`< solid_min = 64`)
        // while keeping full 1-voxel-thick face connectivity around its perimeter.
        writer
            .apply(&box_op(
                [lo[0] + 2, lo[1] + 2, lo[2]],
                [lo[0] + 6, lo[1] + 8, lo[2] + 1],
                Mode::Carve,
            ))
            .unwrap();
    }
    let grid = CoarseGrid::build(&world);
    let wall_before = world.count_in_box([16, 32, 8], [31, 95, 47]).unwrap();
    // Seed with the collapsed tower's upper boundary cell `(4, 5, 4)` directly below the parapet.
    let changed = [CellCoord([4, 5, 4])];
    let failures = find_overstressed(&world, &grid, &settings, &Anchors::default(), &changed);
    assert_eq!(
        failures.len(),
        1,
        "20-brick curved cantilevered stone parapet ring must emit 1 ShearFailure: {failures:?}"
    );
    assert!(!failures[0].wood_prop);
    assert_eq!(
        failures[0].cells.len(),
        20,
        "all 20 parapet ring bricks must detach together"
    );
    // Applying `seam` must NOT clip any voxel of the intact curtain wall!
    writer.apply(&failures[0].seam).unwrap();
    let wall_after = world.count_in_box([16, 32, 8], [31, 95, 47]).unwrap();
    assert_eq!(
        wall_after, wall_before,
        "parapet snap seam must not carve into the intact curtain wall"
    );
}
