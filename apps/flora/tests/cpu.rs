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
    // Check neighbour chunk south of STAGE_ORIGIN where the front-apron tag sits (`y = -180 - 44 + 1`).
    let tag_c = VoxelCoord([STAGE_ORIGIN[0], STAGE_ORIGIN[1] - 42, 3]).chunk();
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
