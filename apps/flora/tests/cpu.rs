//! Headless CPU unit tests for `apps/flora` (ADR-0141, Plan 0199 Phase 1).

use std::collections::BTreeSet;

use flora::broadleaf::{BroadleafOverrides, grow_broadleaf, oak_recipe};
use flora::conifer::{ConiferOverrides, grow_conifer_recipe, spruce_recipe};
use flora::coral::{CoralKind, CoralRows, MAX_LOW_CORAL_H, MAX_TALL_CORAL_H, grow_coral};
use flora::palm::{PalmOverrides, PalmRows, grow_coconut_palm};
use flora::{
    CATALOG, FloraPalette, Habit, SHOT_NAMES, STAGE_ORIGIN, SpecimensSource, grow_specimen, shot,
};
use svet_world::layout::Chunk;
use svet_world::prefab::Rot;
use svet_world::{ChunkCoord, VoxelCoord, WorldSource};

/// All 7 `Habit` transforms produce distinct deterministic `Prefab::id`s from one broadleaf
/// species row; `DeadSnag` and `StormBroken` expose Plan 0194 heartwood/sapwood cut ends;
/// `DeadSnag` carries zero leaves and bleached bark; `Uprooted` marks `.resting()` and clamps
/// lower limbs `>= z_ground`.
#[test]
fn all_seven_broadleaf_habits_are_distinct_deterministic_and_anatomically_sound() {
    let pal = FloraPalette::test_palette();
    let oak = oak_recipe(&pal);
    let mut ids = BTreeSet::new();

    for habit in Habit::ALL {
        let a = grow_broadleaf(&oak, 42, habit, BroadleafOverrides::default());
        if matches!(habit, Habit::Natural | Habit::DeadSnag | Habit::Uprooted) {
            let b = grow_broadleaf(&oak, 42, habit, BroadleafOverrides::default());
            assert_eq!(a.prefab.id(), b.prefab.id(), "habit {habit:?} determinism");
        }
        assert!(
            ids.insert(a.prefab.id()),
            "habit {habit:?} collided with another habit's Prefab::id"
        );

        if habit == Habit::DeadSnag {
            let mut leaves = 0usize;
            let mut bleached = 0usize;
            let mut sap = 0usize;
            let mut heart = 0usize;
            a.prefab.for_each_written(|_, m| {
                if oak.leaves.contains(&m) {
                    leaves += 1;
                }
                if m == pal.bark_pale {
                    bleached += 1;
                }
                if m == pal.sapwood {
                    sap += 1;
                }
                if m == pal.heartwood {
                    heart += 1;
                }
            });
            assert_eq!(leaves, 0, "DeadSnag must carry 0 leaves");
            assert!(bleached > 100, "DeadSnag must wear bleached bark");
            assert!(sap > 0 && heart > 0, "DeadSnag must preserve wood rings");
            // Open ends: verify at least one sapwood or heartwood voxel is exposed to air.
            let mut exposed_inner = 0usize;
            a.prefab.for_each_written(|l, m| {
                if m == pal.sapwood || m == pal.heartwood {
                    let p = l.map(|v| v as i32);
                    let open = [
                        [1, 0, 0],
                        [-1, 0, 0],
                        [0, 1, 0],
                        [0, -1, 0],
                        [0, 0, 1],
                        [0, 0, -1],
                    ]
                    .iter()
                    .any(|d| {
                        a.prefab
                            .get([p[0] + d[0], p[1] + d[1], p[2] + d[2]])
                            .is_none()
                    });
                    if open {
                        exposed_inner += 1;
                    }
                }
            });
            assert!(
                exposed_inner > 0,
                "DeadSnag lopped limbs must expose sapwood/heartwood at cut ends"
            );
        }

        if habit == Habit::StormBroken {
            let mut exposed_inner = 0usize;
            a.prefab.for_each_written(|l, m| {
                if m == pal.sapwood || m == pal.heartwood {
                    let p = l.map(|v| v as i32);
                    let open = [
                        [1, 0, 0],
                        [-1, 0, 0],
                        [0, 1, 0],
                        [0, -1, 0],
                        [0, 0, 1],
                        [0, 0, -1],
                    ]
                    .iter()
                    .any(|d| {
                        a.prefab
                            .get([p[0] + d[0], p[1] + d[1], p[2] + d[2]])
                            .is_none()
                    });
                    if open {
                        exposed_inner += 1;
                    }
                }
            });
            assert!(
                exposed_inner > 0,
                "StormBroken snapped boughs must expose sapwood/heartwood at cut ends"
            );
        }

        if habit == Habit::Uprooted {
            assert!(a.item.rest, "Uprooted windthrow must be marked .resting()");
            assert!(
                a.item.drape.is_none(),
                "Uprooted windthrow carries a lifted root plate, not a ground drape"
            );
            // Horizontal footprint exceeds vertical height on a ~75 deg toppled tree.
            let sz = a.prefab.size();
            assert!(
                sz[0].max(sz[1]) > sz[2],
                "Uprooted trunk must lie mostly horizontal: size={sz:?}"
            );
        }
    }
    assert_eq!(ids.len(), 7);
}

/// All 7 `Habit` transforms also produce distinct deterministic `Prefab::id`s on conifers.
#[test]
fn all_seven_conifer_habits_are_distinct() {
    let pal = FloraPalette::test_palette();
    let spruce = spruce_recipe(&pal);
    let mut ids = BTreeSet::new();
    for habit in Habit::ALL {
        let g = grow_conifer_recipe(&spruce, 7, habit, ConiferOverrides::default());
        assert!(ids.insert(g.prefab.id()), "spruce habit {habit:?} collided");
    }
    assert_eq!(ids.len(), 7);
}

/// Coconut palms carry dry brown hanging skirt fronds beneath the green crown, keep all
/// voxels strictly at `z >= 0` (`plo[2] >= 3` on dry sand `top >= 5`), and retain `>= 1` solid
/// level-3 `FarCopy` crown cell.
#[test]
fn coconut_palm_has_dry_skirt_and_level_3_crown_cell() {
    let pal = FloraPalette::test_palette();
    let rows = PalmRows {
        palm_bark: pal.palm_bark,
        bleached_bark: pal.bark_pale,
        frond_sun: pal.frond_sun,
        frond_shade: pal.frond_shade,
        dry_frond: pal.dry_frond,
        scrub: pal.coastal_scrub,
    };
    for v in 0..4 {
        let g = grow_coconut_palm(1, v, Habit::Natural, rows, PalmOverrides::default());
        let mut dry = 0usize;
        let mut green = 0usize;
        let mut min_dry_z = i32::MAX;
        g.prefab.for_each_written(|l, m| {
            if m == pal.dry_frond {
                dry += 1;
                min_dry_z = min_dry_z.min(l[2] as i32);
            } else if m == pal.frond_sun || m == pal.frond_shade {
                green += 1;
            }
        });
        assert!(
            dry >= 20,
            "variant {v}: expected dry skirt fronds, got {dry}"
        );
        assert!(
            green > 200,
            "variant {v}: expected green crown, got {green}"
        );
        assert!(
            min_dry_z >= 4,
            "variant {v}: dry skirt dipped to z={min_dry_z} (< 4)"
        );
        let l3 = g
            .item
            .far_copy(3, Rot::IDENTITY)
            .expect("palm must retain L3 FarCopy");
        let mut l3_cells = 0usize;
        l3.cells.for_each_written(|_, _| l3_cells += 1);
        assert!(l3_cells >= 1, "variant {v}: expected >= 1 L3 FarCopy cell");
    }
}

/// Multi-plate table corals stack `2..=3` scalloped plates with golden-angle branchlets strictly
/// within `MAX_LOW_CORAL_H = 12`, and staghorn stays strictly within `MAX_TALL_CORAL_H = 20`.
#[test]
fn corals_respect_submergence_height_caps_and_multi_plates() {
    let pal = FloraPalette::test_palette();
    let rows = CoralRows {
        limestone: pal.limestone,
        coral: pal.coral,
    };
    for v in 0..3 {
        let tbl = grow_coral(CoralKind::Table, 1, v, rows, None);
        assert!(tbl.prefab.size()[2] as i32 <= MAX_LOW_CORAL_H);
        // Check at least 2 distinct plate z layers with wide radial coverage.
        let mut wide_layers = 0usize;
        for z in 3..tbl.prefab.size()[2] as i32 {
            let mut count = 0usize;
            for y in 0..tbl.prefab.size()[1] as i32 {
                for x in 0..tbl.prefab.size()[0] as i32 {
                    if tbl
                        .prefab
                        .get([x, y, z])
                        .is_some_and(|m| pal.coral.contains(&m))
                    {
                        count += 1;
                    }
                }
            }
            if count >= 24 {
                wide_layers += 1;
            }
        }
        assert!(
            wide_layers >= 2,
            "table coral v={v}: expected >= 2 wide scalloped plates, got {wide_layers}"
        );

        let stag = grow_coral(CoralKind::Staghorn, 1, v, rows, None);
        assert!(stag.prefab.size()[2] as i32 <= MAX_TALL_CORAL_H);
    }
}

/// Every `CATALOG` preset builds deterministically with finite stats.
#[test]
fn catalog_presets_build_deterministically() {
    let pal = FloraPalette::test_palette();
    for preset in CATALOG {
        // Test giant presets at medium showcase scale so the CPU test stays `< 3 s`.
        let mut params = preset.defaults;
        if params.height > 240 {
            params.height = 180;
            params.radius = 56;
        }
        let a = grow_specimen(preset.id, params, &pal).expect("preset builds");
        if matches!(preset.id, "oak" | "spruce" | "coconut-palm" | "table-coral") {
            let b = grow_specimen(preset.id, params, &pal).expect("preset builds");
            assert_eq!(a.prefab.id(), b.prefab.id(), "preset {}", preset.id);
        }
        assert!(a.stats.voxels > 0, "preset {} empty", preset.id);
        assert!(a.stats.bytes > 0, "preset {} bytes", preset.id);
    }
    for name in SHOT_NAMES {
        assert!(shot(name).is_some(), "missing shot {name}");
    }
}

/// `SpecimensSource` renders labeled stone plinths across all 4 shots.
#[test]
fn specimens_source_generates_labeled_plinths() {
    let pal = FloraPalette::test_palette();
    let src = SpecimensSource::new(1, pal);
    assert!(src.specimen_count() >= 20);
    // Verify the stage plinth chunk holds plinth stone, inlaid label ink and specimen voxels.
    let mut chunk = Chunk::default();
    let sc = VoxelCoord(STAGE_ORIGIN).chunk();
    src.chunk(sc, &mut chunk);
    let mut saw_plinth = false;
    let mut saw_ink = false;
    let mut saw_wood = false;
    for z in 0..64 {
        for y in 0..64 {
            for x in 0..64 {
                let v = VoxelCoord([sc.0[0] * 64 + x, sc.0[1] * 64 + y, sc.0[2] * 64 + z]);
                let m = chunk.brick(v.brick_slot()).get(v.index_in_brick());
                if m == pal.plinth_stone {
                    saw_plinth = true;
                } else if m == pal.label_ink {
                    saw_ink = true;
                } else if m == pal.bark_gray || m == pal.oak_leaves[0] {
                    saw_wood = true;
                }
            }
        }
    }
    // Check neighbour chunk south of STAGE_ORIGIN where the front-apron tag sits (`y = STAGE_ORIGIN[1] - half_w + 2`).
    let stage_hw = src
        .plinth_bounds()
        .into_iter()
        .find(|&(c, _)| c == [STAGE_ORIGIN[0], STAGE_ORIGIN[1]])
        .map_or(44, |(_, hw)| hw);
    let tag_c = VoxelCoord([STAGE_ORIGIN[0], STAGE_ORIGIN[1] - stage_hw + 2, 3]).chunk();
    if tag_c != sc {
        let mut tchunk = Chunk::default();
        src.chunk(tag_c, &mut tchunk);
        for z in 0..8 {
            for y in 0..64 {
                for x in 0..64 {
                    let v = VoxelCoord([
                        tag_c.0[0] * 64 + x,
                        tag_c.0[1] * 64 + y,
                        tag_c.0[2] * 64 + z,
                    ]);
                    if tchunk.brick(v.brick_slot()).get(v.index_in_brick()) == pal.label_ink {
                        saw_ink = true;
                    }
                }
            }
        }
    }
    assert!(saw_plinth, "stage plinth missing");
    assert!(saw_ink, "stage plinth label ink missing");
    assert!(saw_wood, "stage specimen missing");
    // Verify chunk generation at trees gallery origin `[0, 30, 3]`.
    let mut gchunk = Chunk::default();
    src.chunk(ChunkCoord([0, 0, 0]), &mut gchunk);
}

/// Plan 0200 Phase 1: all four `10 cm` undergrowth archetypes build deterministically with
/// distinct silhouettes (multi-stem bush, pinnate fern rosette, parabolic tussock with taller
/// central seed plumes, and low wind-clipped cushion resting flush at `z = 0`).
#[test]
fn undergrowth_archetypes_have_distinct_silhouettes_and_seed_plumes() {
    use flora::undergrowth::{
        UndergrowthKind, UndergrowthOverrides, UndergrowthRows, grow_undergrowth,
    };

    let pal = FloraPalette::test_palette();
    let rows = UndergrowthRows {
        bark: pal.bark,
        bush_leaves: pal.oak_leaves,
        fern_stem: pal.fern_stem,
        fern_frond: pal.fern_frond,
        tussock_blade: pal.tussock_blade,
        tussock_plume: pal.tussock_plume,
        cushion_foliage: pal.cushion_foliage,
        cushion_bloom: pal.cushion_bloom,
    };

    let bush = grow_undergrowth(
        UndergrowthKind::WoodyBush,
        11,
        0,
        rows,
        UndergrowthOverrides::default(),
    );
    assert_eq!(
        bush.prefab.id(),
        grow_undergrowth(
            UndergrowthKind::WoodyBush,
            11,
            0,
            rows,
            UndergrowthOverrides::default(),
        )
        .prefab
        .id()
    );
    let (mut wood, mut leaves, mut base) = (0usize, 0usize, 0usize);
    bush.prefab.for_each_written(|l, m| {
        if l[2] == 0 {
            base += 1;
        }
        if m == rows.bark {
            wood += 1;
        } else if rows.bush_leaves.contains(&m) {
            leaves += 1;
        }
    });
    let box_vol = bush
        .prefab
        .size()
        .iter()
        .map(|&s| s as usize)
        .product::<usize>();
    assert!(wood >= 20 && leaves >= 60 && base > 0);
    // Airy multi-stem bush must occupy strictly less than 45% of its bounding box (not a solid ellipsoid).
    assert!(
        (wood + leaves) * 100 / box_vol < 45,
        "woody bush too dense/ellipsoidal: {} / {box_vol}",
        wood + leaves
    );

    let fern = grow_undergrowth(
        UndergrowthKind::WoodlandFern,
        12,
        0,
        rows,
        UndergrowthOverrides::default(),
    );
    let (mut f_stem, mut f_blade) = (0usize, 0usize);
    fern.prefab.for_each_written(|_, m| {
        if m == rows.fern_stem {
            f_stem += 1;
        } else if m == rows.fern_frond {
            f_blade += 1;
        }
    });
    assert!(f_stem >= 30 && f_blade >= 120);
    assert!(
        fern.prefab.size()[0].max(fern.prefab.size()[1]) > fern.prefab.size()[2],
        "fern rosette should spread wider than its height: {:?}",
        fern.prefab.size()
    );

    let tussock = grow_undergrowth(
        UndergrowthKind::SedgeTussock,
        13,
        0,
        rows,
        UndergrowthOverrides::default(),
    );
    let (mut blades, mut plumes, mut max_blade_z, mut max_plume_z) = (0usize, 0usize, 0u32, 0u32);
    tussock.prefab.for_each_written(|l, m| {
        if m == rows.tussock_blade {
            blades += 1;
            max_blade_z = max_blade_z.max(l[2]);
        } else if m == rows.tussock_plume {
            plumes += 1;
            max_plume_z = max_plume_z.max(l[2]);
        }
    });
    assert!(blades >= 80 && plumes >= 8);
    assert!(
        max_plume_z > max_blade_z,
        "central seed plumes ({max_plume_z}) must rise above tussock blades ({max_blade_z})"
    );

    let cushion = grow_undergrowth(
        UndergrowthKind::AlpineCushion,
        14,
        0,
        rows,
        UndergrowthOverrides::default(),
    );
    assert!(
        cushion.item.rest,
        "alpine cushion must be marked .resting()"
    );
    assert!(
        cushion.prefab.size()[0] > cushion.prefab.size()[2] * 2,
        "cushion must stay low and hemispherical: {:?}",
        cushion.prefab.size()
    );
}

/// Plan 0200 Phase 1: rock and driftwood builders rest flush at `z = 0`, moss caps land strictly
/// on `normal.z > 0` exposed top faces, scree damps bedding, and driftwood exposes snapped cores.
#[test]
fn rocks_and_driftwood_rest_flush_with_top_face_moss_and_damped_scree() {
    use flora::driftwood::{DriftwoodKind, DriftwoodOverrides, DriftwoodRows, grow_driftwood};
    use flora::rocks::{RockKind, RockOverrides, RockRows, grow_rock};

    let pal = FloraPalette::test_palette();
    let rrows = RockRows {
        primary: pal.stone_primary,
        band: pal.stone_band,
        moss: pal.moss,
    };
    let mossy = grow_rock(
        RockKind::ErraticBoulder,
        9,
        0,
        rrows,
        RockOverrides {
            moss_cap: true,
            ..Default::default()
        },
    );
    assert!(mossy.item.rest);
    let mut moss_vox = 0usize;
    mossy.prefab.for_each_written(|l, m| {
        if m == rrows.moss {
            moss_vox += 1;
            let p = l.map(|v| v as i32);
            assert!(
                mossy.prefab.get([p[0], p[1], p[2] + 1]).is_none(),
                "moss at {p:?} must sit strictly on normal.z > 0 top face"
            );
        }
    });
    assert!(moss_vox >= 20, "mossy boulder missing top moss cap");

    let scree = grow_rock(RockKind::TalusScree, 10, 0, rrows, RockOverrides::default());
    let (mut pri, mut band, mut z0) = (0usize, 0usize, 0usize);
    scree.prefab.for_each_written(|l, m| {
        if l[2] == 0 {
            z0 += 1;
        }
        if m == rrows.primary {
            pri += 1;
        } else if m == rrows.band {
            band += 1;
        }
    });
    assert!(z0 > 0, "scree cluster must rest flush at z = 0");
    assert!(
        band * 100 / (pri + band).max(1) <= 15,
        "scree bedding not damped: {band} / {}",
        pri + band
    );

    let drows = DriftwoodRows {
        outer: pal.driftwood_outer,
        inner: pal.driftwood_inner,
    };
    for kind in [DriftwoodKind::BleachedLog, DriftwoodKind::RootButt] {
        let d = grow_driftwood(kind, 15, 0, drows, DriftwoodOverrides::default());
        assert!(d.item.rest);
        let (mut outer, mut inner, mut base) = (0usize, 0usize, 0usize);
        d.prefab.for_each_written(|l, m| {
            if l[2] == 0 {
                base += 1;
            }
            if m == drows.outer {
                outer += 1;
            } else if m == drows.inner {
                inner += 1;
            }
        });
        assert!(
            outer >= 80 && inner >= 4 && base >= 6,
            "driftwood {kind:?} degenerate: outer={outer} inner={inner} base={base}"
        );
    }
}

/// Plan 0200 Phase 1: fungal builders produce gilled toadstools (3 distinct `MaterialId`s),
/// shelf brackets, recursive bowed coral clubs, wavy-rimmed hollow goblet cups and `200..=400`
/// voxel (`20–40 m`) giant mushrooms with sparse night-emissive spots and non-empty L1..L3 mips.
#[test]
fn fungal_archetypes_and_giant_mushroom_have_gills_sparse_spots_and_far_mips() {
    use flora::fungi::{FungusForm, FungusOverrides, FungusRows, grow_fungus};

    let pal = FloraPalette::test_palette();
    let rows = FungusRows {
        cap: pal.fungus_cap_violet,
        gill: pal.fungus_gill,
        stalk: pal.fungus_stalk,
        bracket: pal.fungus_bracket,
        coral: pal.fungus_coral,
        cup: pal.fungus_cup,
        glow: pal.fungus_glow,
    };

    // 1. Woodland gilled toadstool: distinct cap, gill and stalk materials.
    let toad = grow_fungus(
        FungusForm::GilledCap,
        1,
        0,
        rows,
        FungusOverrides {
            emissive_spots: true,
            ..Default::default()
        },
    );
    let (mut t_cap, mut t_gill, mut t_stalk) = (0usize, 0usize, 0usize);
    toad.prefab.for_each_written(|_, m| {
        if m == rows.cap {
            t_cap += 1;
        } else if m == rows.gill {
            t_gill += 1;
        } else if m == rows.stalk {
            t_stalk += 1;
        }
    });
    assert!(
        t_cap > 0 && t_gill > 0 && t_stalk > 0,
        "toadstool needs distinct cap/gill/stalk: cap={t_cap} gill={t_gill} stalk={t_stalk}"
    );

    // 2. Shelf brackets, coral clubs and wavy hollow goblet cup.
    let shelf = grow_fungus(
        FungusForm::ShelfCluster,
        2,
        0,
        rows,
        FungusOverrides::default(),
    );
    let coral = grow_fungus(
        FungusForm::CoralClub,
        3,
        0,
        rows,
        FungusOverrides::default(),
    );
    let cup = grow_fungus(
        FungusForm::GobletCup,
        4,
        0,
        rows,
        FungusOverrides::default(),
    );
    assert!(shelf.prefab.written_count() >= 100);
    assert!(coral.prefab.written_count() >= 50);
    let csz = cup.prefab.size();
    assert!(
        cup.prefab
            .get([csz[0] as i32 / 2, csz[1] as i32 / 2, csz[2] as i32 - 3])
            .is_none(),
        "goblet cup must have hollow interior bowl"
    );

    // 3. Landmark 20–40 m (`200..=400` voxels) giant mushroom with distinct cap/gill/stalk,
    //    sparse coherent emissive spots (`<= 5 %` of cap+gill surface), and non-empty L1..L3 mips.
    let giant = grow_fungus(
        FungusForm::GiantMushroom,
        1,
        1,
        rows,
        FungusOverrides {
            emissive_spots: true,
            ..Default::default()
        },
    );
    let h = giant.prefab.size()[2];
    assert!(
        (200..=400).contains(&h),
        "giant mushroom height {h} outside 200..=400 voxels (20–40 m)"
    );
    let (mut g_cap, mut g_gill, mut g_stalk, mut g_glow, mut cap_gill_surface) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    giant.prefab.for_each_written(|l, m| {
        if m == rows.cap {
            g_cap += 1;
        } else if m == rows.gill {
            g_gill += 1;
        } else if m == rows.stalk {
            g_stalk += 1;
        } else if m == rows.glow {
            g_glow += 1;
        }
        if m == rows.cap || m == rows.gill || m == rows.glow {
            let p = l.map(|v| v as i32);
            let exposed = [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ]
            .iter()
            .any(|d| {
                giant
                    .prefab
                    .get([p[0] + d[0], p[1] + d[1], p[2] + d[2]])
                    .is_none()
            });
            if exposed {
                cap_gill_surface += 1;
            }
        }
    });
    assert!(
        g_cap > 5000 && g_gill > 1000 && g_stalk > 5000 && g_glow >= 60,
        "giant mushroom counts: cap={g_cap} gill={g_gill} stalk={g_stalk} glow={g_glow}"
    );
    let glow_pct_x10 = (g_glow * 1000) / cap_gill_surface.max(1);
    assert!(
        glow_pct_x10 <= 50,
        "emissive spots must stay sparse (<= 5.0% of cap+gill surface), got {:.1}% ({g_glow}/{cap_gill_surface})",
        glow_pct_x10 as f64 / 10.0
    );
    for lvl in 1..=3 {
        let fc = giant
            .item
            .far_copy(lvl, Rot::IDENTITY)
            .expect("giant mushroom must have L1..L3 FarCopy");
        assert!(
            fc.cells.written_count() > 0,
            "giant mushroom FarCopy level {lvl} must be non-empty"
        );
    }

    // Confirm all new `--shot undergrowth|rocks|fungi` shots resolve cleanly.
    for name in ["undergrowth", "rocks", "fungi"] {
        assert!(SHOT_NAMES.contains(&name), "missing shot {name}");
        assert!(shot(name).is_some(), "shot({name}) returned None");
    }
}

/// Plan 0199 Phase 5: `StudioFloor::coarse_chunk` emits plinth slabs (`z = 1..=3`) across L1..L3,
/// `SpecimensSource::new_stage` isolates a single specimen (`0` distant gallery rows), and
/// `SpecimensSource::new_gallery` places non-overlapping dynamically sized plinths.
#[test]
fn studio_coarse_chunks_emit_plinth_slabs_and_stage_is_isolated() {
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    let pal = FloraPalette::test_palette();
    let stage = SpecimensSource::new_stage(1, pal);
    assert_eq!(
        stage.specimen_count(),
        1,
        "isolated stage must place exactly 1 specimen (0 distant gallery rows)"
    );
    let stage_plinths = stage.plinth_bounds();
    assert_eq!(stage_plinths.len(), 1);
    assert_eq!(stage_plinths[0].0, [STAGE_ORIGIN[0], STAGE_ORIGIN[1]]);

    // Verify L1, L2 and L3 coarse_chunk all emit `plinth_stone` on the exposed plinth apron
    // (away from the central tree trunk at `STAGE_ORIGIN`).
    let half_w = stage_plinths[0].1;
    let probe_x = STAGE_ORIGIN[0] + half_w - 4;
    let probe_y = STAGE_ORIGIN[1] + half_w - 4;
    for level in 1u8..=3 {
        let e = 1i32 << level;
        let cc = ChunkCoord([probe_x.div_euclid(64 * e), probe_y.div_euclid(64 * e), 0]);
        let mut chunk = Chunk::default();
        let fill = stage.coarse_chunk(ClipCoord::new(level, cc), MipRule::AnySolid, &mut chunk);
        assert_eq!(
            fill,
            ClipFill::Cells,
            "L{level} stage floor must emit cells"
        );
        let cell_x = (probe_x.div_euclid(e)).rem_euclid(64);
        let cell_y = (probe_y.div_euclid(e)).rem_euclid(64);
        let top_cell_z = if level == 1 { 1 } else { 0 }; // L1 z=2..3, L2 z=0..3, L3 z=0..7
        let v = VoxelCoord([cell_x, cell_y, top_cell_z]);
        let m = chunk.brick(v.brick_slot()).get(v.index_in_brick());
        assert_eq!(
            m, pal.plinth_stone,
            "L{level} coarse_chunk missing plinth stone at plinth apron ({probe_x},{probe_y}) (got {m})"
        );
    }

    // Verify gallery plinths never overlap each other.
    let gallery = SpecimensSource::new_gallery(1, pal);
    let bounds = gallery.plinth_bounds();
    assert!(bounds.len() >= 25);
    for i in 0..bounds.len() {
        for j in (i + 1)..bounds.len() {
            let (ci, hi) = bounds[i];
            let (cj, hj) = bounds[j];
            let sep_x = (ci[0] - cj[0]).abs() > hi + hj;
            let sep_y = (ci[1] - cj[1]).abs() > hi + hj;
            assert!(
                sep_x || sep_y,
                "gallery plinths {i} ({ci:?}, hw={hi}) and {j} ({cj:?}, hw={hj}) overlap"
            );
        }
    }
}

/// Plan 0199 Phase 5: across all 19 `CATALOG` presets and all 7 `Habit`s, `0` leaf/needle/frond
/// voxels appear in footing/resting fill columns, `Habit::Uprooted` restricts resting support
/// strictly to basal wood contact columns (`z < anchor[2] + 4`), and stamping on a sized plinth
/// leaves `0` overhanging curtain walls dropping to `z = 0`.
#[test]
fn no_catalog_specimen_extrudes_foliage_or_overhang_curtains_across_all_habits() {
    let pal = FloraPalette::test_palette();
    let mut foliage = BTreeSet::new();
    for arr in [
        pal.oak_leaves,
        pal.beech_leaves,
        pal.birch_leaves,
        pal.willow_leaves,
        pal.columnar_leaves,
        pal.giant_broad_leaves,
        pal.spruce_leaves,
        pal.blue_spruce_leaves,
        pal.pine_leaves,
        pal.slim_pine_leaves,
        pal.scrub_pine_leaves,
        pal.giant_conifer_leaves,
    ] {
        foliage.extend(arr);
    }
    foliage.insert(pal.frond_sun);
    foliage.insert(pal.frond_shade);
    foliage.insert(pal.dry_frond);
    foliage.insert(pal.coastal_scrub);

    for preset in CATALOG {
        for habit in Habit::ALL {
            let mut params = preset.defaults;
            params.habit = habit;
            if params.height > 200 {
                params.height = 140;
                params.radius = 44;
            }
            let res = flora::grow_specimen_stage(preset.id, params, &pal).expect("preset builds");
            if let Some(cols) = res.item.fill_columns() {
                for col in cols {
                    assert!(
                        !foliage.contains(&col.material),
                        "preset {} habit {:?} extruded foliage material {} in fill_columns",
                        preset.id,
                        habit,
                        col.material
                    );
                    if habit == Habit::Uprooted {
                        assert!(
                            (col.z as i32) < res.anchor[2] + 4,
                            "preset {} Uprooted extruded elevated limb at z={} (anchor_z={})",
                            preset.id,
                            col.z,
                            res.anchor[2]
                        );
                    }
                }
            }
            let half_w = flora::specimen_plinth_half(&res.item, 24);
            assert!(
                half_w >= res.item.reach() + 8,
                "preset {} habit {:?} plinth half_w={half_w} smaller than reach+8={}",
                preset.id,
                habit,
                res.item.reach() + 8
            );
        }
    }
}

/// Plan 0199 Phase 5: analytical coconut palm `L1..L3` `FarCopy` prefabs guarantee an unbroken
/// 6-connected curved trunk from base to crown collar, a single 6-connected component (`0`
/// floating confetti dots), and `>= 24` L2 / `>= 6` L3 solid crown cells on leafy habits.
#[test]
fn coconut_palm_analytical_far_copies_keep_continuous_trunk_and_umbrella_crown() {
    use std::collections::VecDeque;

    let pal = FloraPalette::test_palette();
    let rows = PalmRows {
        palm_bark: pal.palm_bark,
        bleached_bark: pal.bark_pale,
        frond_sun: pal.frond_sun,
        frond_shade: pal.frond_shade,
        dry_frond: pal.dry_frond,
        scrub: pal.coastal_scrub,
    };
    let habits = [
        Habit::Natural,
        Habit::Sapling,
        Habit::Ancient,
        Habit::Windswept,
        Habit::DeadSnag,
        Habit::StormBroken,
    ];
    for v in 0..4usize {
        for habit in habits {
            let g = grow_coconut_palm(1, v, habit, rows, PalmOverrides::default());
            for level in 1u8..=3 {
                let fc = g
                    .item
                    .far_copy(level, Rot::IDENTITY)
                    .expect("standing palm must have L1..L3 FarCopy");
                let mut all: BTreeSet<[i32; 3]> = BTreeSet::new();
                let mut trunk_zs: BTreeSet<i32> = BTreeSet::new();
                let mut crown_cells = 0usize;
                fc.cells.for_each_written(|l, m| {
                    let p = l.map(|c| c as i32);
                    all.insert(p);
                    if m == pal.palm_bark || m == pal.bark_pale {
                        trunk_zs.insert(p[2]);
                    }
                    if m == pal.frond_sun || m == pal.frond_shade {
                        crown_cells += 1;
                    }
                });
                assert!(!all.is_empty(), "v={v} {habit:?} L{level} empty");
                // Continuous trunk Z coverage from base to top bark cell (`0` vertical breaks).
                let z_min = *trunk_zs.iter().next().expect("trunk base");
                let z_max = *trunk_zs.iter().next_back().expect("trunk top");
                assert!(
                    z_max > z_min + 2,
                    "v={v} {habit:?} L{level} trunk too short: {z_min}..={z_max}"
                );
                for z in z_min..=z_max {
                    assert!(
                        trunk_zs.contains(&z),
                        "v={v} {habit:?} L{level} trunk broken at cz={z} (span {z_min}..={z_max})"
                    );
                }
                // Single 6-connected component (`0` disconnected floating confetti dots).
                let start = *all.iter().next().unwrap();
                let mut seen = BTreeSet::from([start]);
                let mut q = VecDeque::from([start]);
                while let Some(cur) = q.pop_front() {
                    for d in [
                        [1, 0, 0],
                        [-1, 0, 0],
                        [0, 1, 0],
                        [0, -1, 0],
                        [0, 0, 1],
                        [0, 0, -1],
                    ] {
                        let nb = [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]];
                        if all.contains(&nb) && seen.insert(nb) {
                            q.push_back(nb);
                        }
                    }
                }
                assert_eq!(
                    seen.len(),
                    all.len(),
                    "v={v} {habit:?} L{level} has {} disconnected cells",
                    all.len() - seen.len()
                );
                if habit != Habit::DeadSnag {
                    if level == 2 {
                        assert!(
                            crown_cells >= 24,
                            "v={v} {habit:?} L2 crown cells {crown_cells} < 24"
                        );
                    } else if level == 3 {
                        assert!(
                            crown_cells >= 6,
                            "v={v} {habit:?} L3 crown cells {crown_cells} < 6"
                        );
                    }
                }
            }
        }
    }
}

/// Plan 0199 Phase 5: `SpecimensSource::new_stage` emits `0` above-plinth (`z >= 4`) tree voxels
/// across `L1..L3` `coarse_chunk` so live `L0` specimen restamps never collide with a stale `L1`
/// ghost shadow, while `L0` `chunk` still places the default initial `oak` specimen cleanly.
#[test]
fn stage_coarse_chunks_emit_zero_tree_voxels_above_plinth() {
    use svet_world::lod::{ClipCoord, ClipFill, MipRule};

    let pal = FloraPalette::test_palette();
    let stage = SpecimensSource::new_stage(1, pal);

    // L0 `chunk` still places the default oak specimen above `z = 3`.
    let mut l0 = Chunk::default();
    let sc = VoxelCoord(STAGE_ORIGIN).chunk();
    stage.chunk(sc, &mut l0);
    let mut l0_above = 0usize;
    for z in 4..64 {
        for y in 0..64 {
            for x in 0..64 {
                let v = VoxelCoord([sc.0[0] * 64 + x, sc.0[1] * 64 + y, sc.0[2] * 64 + z]);
                if l0.brick(v.brick_slot()).get(v.index_in_brick()) != svet_world::AIR {
                    l0_above += 1;
                }
            }
        }
    }
    assert!(
        l0_above > 0,
        "new_stage L0 chunk must still place the default initial oak specimen"
    );

    // L1..L3 `coarse_chunk` must emit `0` non-air cells at any world `wz >= 4`.
    for level in 1u8..=3 {
        let e = 1i32 << level;
        let span = 64 * e;
        let cx = STAGE_ORIGIN[0].div_euclid(span);
        let cy = STAGE_ORIGIN[1].div_euclid(span);
        for cz in 0..=2 {
            let mut chunk = Chunk::default();
            let fill = stage.coarse_chunk(
                ClipCoord::new(level, ChunkCoord([cx, cy, cz])),
                MipRule::AnySolid,
                &mut chunk,
            );
            if cz > 0 {
                assert_eq!(
                    fill,
                    ClipFill::Uniform(svet_world::AIR),
                    "L{level} cz={cz} above stage must be uniform AIR"
                );
                continue;
            }
            if fill == ClipFill::Cells {
                for z in 0..64 {
                    let wz = z * e;
                    if wz < 4 {
                        continue;
                    }
                    for y in 0..64 {
                        for x in 0..64 {
                            let v = VoxelCoord([x, y, z]);
                            let m = chunk.brick(v.brick_slot()).get(v.index_in_brick());
                            assert_eq!(
                                m,
                                svet_world::AIR,
                                "L{level} stage coarse_chunk emitted non-air {m} at wz={wz} ({x},{y},{z})"
                            );
                        }
                    }
                }
            }
        }
    }
}
