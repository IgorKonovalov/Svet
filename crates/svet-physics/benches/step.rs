//! Benchmarks for `svet-physics` (Plans 0172, 0184, 0195; `docs/nfr.md` §4 & §8):
//! - `step_64_active_colliding`: 64 active colliding `8^3` bodies stepped against world & peers
//!   (budget `<= 1.50 ms`).
//! - `step_128_sleeping`: 128 sleeping bodies stepped with zero active islands (budget `< 20 us`).
//! - `carve_body_16_split`: single `16^3` `Op::CarveBody` split into two child `Prop`s (`< 150 us`).
//! - `fracture_16_impact`: single `16^3` brittle masonry impact fracture (`< 250 us`).
//! - `raycast_body_128_sleeping`: `BodyWorld::raycast` over 128 sleeping `Prop`s (`< 15 us`).
//! - `step_world_crush_16`: single heavy `16^3` stone tower block smashing through a `2`-voxel
//!   wooden roof via `Dynamics::body_step` (ADR-0139).

use std::hint::black_box;
use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use svet_physics::{
    BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::{
    AIR, ChunkExtent, Dynamics, EditOp, FIXED_ONE, Fixed3, FnSource, LiquidOptics, Material,
    MaterialFlags, MaterialTable, Mode, Op, OpResult, Prefab, PrefabRegistry, Shape, World,
    WorldWriter,
};

fn bench_world() -> (MaterialTable, World, Arc<Prefab>) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        density: 2000,
        friction: 140,
        restitution: 25,
        ..Material::named("rock")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [3, 3, 1]),
        &FnSource(|[_x, _y, z]: [i32; 3]| if z < 8 { rock } else { AIR }),
        &table,
    );
    let crate_prefab = Arc::new(Prefab::new([8, 8, 8], vec![rock; 512], None));
    (table, world, crate_prefab)
}

fn setup_64_active(world: &World, prefab: &Arc<Prefab>) -> BodyWorld {
    let mut bw = BodyWorld::new(SolverSettings::default());
    // 4x4x4 = 64 colliding 8^3 bodies in a tight 4-layer cluster slightly tilted so every body
    // has active floor or neighbor contacts on the measured tick.
    for layer in 0..4i64 {
        for gy in 0..4i64 {
            for gx in 0..4i64 {
                let x = (24 + gx * 8) * FIXED_ONE;
                let y = (24 + gy * 8) * FIXED_ONE;
                let z = (12 + layer * 8) * FIXED_ONE + 2;
                let rot = if (gx + gy + layer) % 2 == 0 {
                    QUAT_Q30_IDENTITY
                } else {
                    quat_q30_from_axis_angle([0, 1, 0], 1500)
                };
                bw.spawn(
                    BodyKind::Debris,
                    Arc::clone(prefab),
                    &world.materials(),
                    Fixed3([x, y, z]),
                    rot,
                );
            }
        }
    }
    // Step 4 ticks so contacts and warm-start manifolds are fully engaged while all 64 remain awake.
    for _ in 0..4 {
        bw.step(world);
    }
    assert_eq!(bw.awake_count(), 64);
    bw
}

fn setup_128_sleeping(world: &World, prefab: &Arc<Prefab>) -> BodyWorld {
    let settings = SolverSettings {
        sleep_ticks: 6,
        ..SolverSettings::default()
    };
    let mut bw = BodyWorld::new(settings);
    for k in 0..128i64 {
        let gx = k % 16;
        let gy = k / 16;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(prefab),
            &world.materials(),
            Fixed3([
                (12 + gx * 10) * FIXED_ONE,
                (12 + gy * 10) * FIXED_ONE,
                12 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
    }
    for _ in 0..40 {
        bw.step(world);
    }
    assert_eq!(bw.awake_count(), 0);
    bw
}

fn setup_2_awake_300_sleeping(world: &World, prefab: &Arc<Prefab>) -> BodyWorld {
    let settings = SolverSettings {
        sleep_ticks: 6,
        ..SolverSettings::default()
    };
    let mut bw = BodyWorld::new(settings);
    for k in 0..300i64 {
        let gx = k % 20;
        let gy = k / 20;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(prefab),
            &world.materials(),
            Fixed3([
                (10 + gx * 9) * FIXED_ONE,
                (10 + gy * 9) * FIXED_ONE,
                12 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
    }
    for _ in 0..40 {
        bw.step(world);
    }
    assert_eq!(bw.awake_count(), 0);
    // Drop 2 awake props near the floor so contacts and solver engage while 300 props sleep.
    for a in 0..2i64 {
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(prefab),
            &world.materials(),
            Fixed3([
                (10 + a * 12) * FIXED_ONE,
                (10 + 16 * 9) * FIXED_ONE,
                13 * FIXED_ONE,
            ]),
            quat_q30_from_axis_angle([0, 1, 0], 1500),
        );
    }
    for _ in 0..3 {
        bw.step(world);
    }
    assert_eq!(bw.awake_count(), 2);
    bw
}

fn setup_1_wake_512_sleeping(table: &MaterialTable) -> (World, BodyWorld, svet_physics::BodyId) {
    let rock = 1;
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [29, 3, 1]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| if z < 8 { rock } else { AIR }),
        table,
    );
    let prop = Arc::new(Prefab::new([4, 4, 4], vec![rock; 64], None));
    let mut bw = BodyWorld::new(SolverSettings {
        sleep_ticks: 6,
        ..SolverSettings::default()
    });
    for k in 0..512i64 {
        let col = k / 2;
        let row = k % 2;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(&prop),
            table,
            Fixed3([
                (12 + col * 7) * FIXED_ONE,
                (20 + row * 120) * FIXED_ONE,
                10 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
    }
    let target = bw
        .spawn(
            BodyKind::Prop,
            prop,
            table,
            Fixed3([640 * FIXED_ONE, 80 * FIXED_ONE, 10 * FIXED_ONE]),
            QUAT_Q30_IDENTITY,
        )
        .expect("wake target spawns");
    for _ in 0..40 {
        bw.step(&world);
    }
    assert_eq!(bw.awake_count(), 0);
    (world, bw, target)
}

fn liquid_bench_world() -> (World, Arc<Prefab>) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        density: 2000,
        friction: 140,
        restitution: 25,
        ..Material::named("rock")
    });
    let water = table.push(Material::liquid("water", LiquidOptics::default()));
    let wood = table.push(Material {
        density: 600,
        friction: 145,
        restitution: 25,
        ..Material::named("oak")
    });
    // 2.4 m deep basin (`floor z < 8`, `water z in 8..32` across `4 x 4` chunks).
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [4, 4, 1]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| {
            if z < 8 {
                rock
            } else if z < 32 {
                water
            } else {
                AIR
            }
        }),
        &table,
    );
    let crate_prefab = Arc::new(Prefab::new([8, 8, 8], vec![wood; 512], None));
    (world, crate_prefab)
}

fn setup_64_active_buoyant(world: &World, prefab: &Arc<Prefab>) -> BodyWorld {
    let mut bw = BodyWorld::new(SolverSettings::default());
    // 8 x 8 = 64 active colliding `8^3` wooden crates (`600 kg/m^3`) straddling the `z = 32`
    // waterplane with slight tilts and peer contacts so sub-octant buoyancy, Morison drag, and
    // contact manifolds all run on the measured tick (`docs/nfr.md` §8: `<= 1.75 ms`).
    for gy in 0..8i64 {
        for gx in 0..8i64 {
            let x = (24 + gx * 8) * FIXED_ONE;
            let y = (24 + gy * 8) * FIXED_ONE;
            let z = (31 + ((gx + gy) % 2)) * FIXED_ONE;
            let rot = if (gx + gy) % 2 == 0 {
                quat_q30_from_axis_angle([1, 0, 0], 3500)
            } else {
                quat_q30_from_axis_angle([0, 1, 0], -3500)
            };
            bw.spawn(
                BodyKind::Prop,
                Arc::clone(prefab),
                &world.materials(),
                Fixed3([x, y, z]),
                rot,
            );
        }
    }
    for _ in 0..6 {
        bw.step(world);
    }
    let _ = bw.drain_water_impulses();
    assert_eq!(bw.awake_count(), 64);
    bw
}

fn setup_128_sleeping_floating(world: &World, prefab: &Arc<Prefab>) -> BodyWorld {
    let mut bw = BodyWorld::new(SolverSettings::default());
    // 16 x 8 = 128 free-floating `8^3` wooden crates (`600 kg/m^3`) settled into hydrostatic
    // equilibrium sleep on the `z = 32` water surface (`docs/nfr.md` §8: `< 25 us`).
    for k in 0..128i64 {
        let gx = k % 16;
        let gy = k / 16;
        bw.spawn(
            BodyKind::Prop,
            Arc::clone(prefab),
            &world.materials(),
            Fixed3([
                (16 + gx * 14) * FIXED_ONE,
                (16 + gy * 14) * FIXED_ONE,
                32 * FIXED_ONE,
            ]),
            QUAT_Q30_IDENTITY,
        );
    }
    // Allow initial simultaneous 128-body splash wave packets (`220`-tick TTL) to decay and all
    // 128 floating crates to settle into hydrostatic equilibrium sleep.
    for _ in 0..600 {
        bw.step(world);
        if bw.awake_count() == 0 {
            break;
        }
    }
    let _ = bw.drain_water_impulses();
    assert_eq!(bw.awake_count(), 0);
    bw
}

fn setup_carve_16_split() -> (svet_world::WorldWriter, BodyWorld, Op) {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let bark = table.push(Material {
        density: 700,
        friction: 150,
        restitution: 25,
        compressive_strength: 2_400,
        tensile_strength: 2_800,
        ..Material::named("bark")
    });
    let heart = table.push(Material {
        density: 850,
        friction: 150,
        restitution: 25,
        compressive_strength: 2_400,
        tensile_strength: 2_800,
        ..Material::named("heartwood")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 1]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| if z < 8 { bedrock } else { AIR }),
        &table,
    );
    let block = Arc::new(Prefab::from_fn([16, 16, 16], |[x, y, z]| {
        let shell = x == 0 || x == 15 || y == 0 || y == 15 || z == 0 || z == 15;
        Some(if shell { bark } else { heart })
    }));
    let mut bw = BodyWorld::new(SolverSettings::default());
    let pos = Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, 20 * FIXED_ONE]);
    let rot = quat_q30_from_axis_angle([0, 0, 1], 40_035);
    let bid = bw
        .spawn(BodyKind::Prop, block, &world.materials(), pos, rot)
        .expect("16^3 prop spawns");
    let op = Op::CarveBody {
        body_id: bid.0,
        shape: Shape::Box_ {
            min: Fixed3([
                pos.0[0] - FIXED_ONE,
                pos.0[1] - 16 * FIXED_ONE,
                pos.0[2] - 16 * FIXED_ONE,
            ]),
            max: Fixed3([
                pos.0[0] + FIXED_ONE,
                pos.0[1] + 16 * FIXED_ONE,
                pos.0[2] + 16 * FIXED_ONE,
            ]),
        },
        ragged_seed: 0,
    };
    let (mut writer, _res) = world.into_writer();
    let prefabs = PrefabRegistry::new();
    let mut probe = bw.clone();
    let OpResult::CarveBody(res) = op
        .apply_with_dynamics(&mut writer, &prefabs, Some(&mut probe))
        .expect("carve_body probe succeeds")
    else {
        panic!("expected CarveBody result");
    };
    assert!(res.survived, "primary half must survive");
    assert!(
        !res.spawned.is_empty(),
        "16^3 carve must split into >= 2 bodies"
    );
    assert!(!res.removed.is_empty(), "carve must remove voxels");
    (writer, bw, op)
}

fn setup_fracture_16_impact() -> (World, BodyWorld) {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let rubble = table.push(Material {
        density: 1800,
        friction: 160,
        restitution: 15,
        compressive_strength: 250,
        tensile_strength: 80,
        ..Material::named("rubble_core")
    });
    let ashlar = table.push(Material {
        density: 2200,
        friction: 160,
        restitution: 20,
        compressive_strength: 250,
        tensile_strength: 100,
        debris: rubble,
        ..Material::named("ashlar")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 2]),
        &FnSource(move |[_x, _y, z]: [i32; 3]| if z < 8 { bedrock } else { AIR }),
        &table,
    );
    let block = Arc::new(Prefab::from_fn([16, 16, 16], |[x, y, z]| {
        let shell = !(2..14).contains(&x) || !(2..14).contains(&y) || !(2..14).contains(&z);
        Some(if shell { ashlar } else { rubble })
    }));
    let mut bw = BodyWorld::new(SolverSettings::default());
    // Drop brittle 16^3 masonry from 8 m above z = 8 bedrock floor.
    bw.spawn(
        BodyKind::Prop,
        block,
        &world.materials(),
        Fixed3([40 * FIXED_ONE, 40 * FIXED_ONE, (8 + 80 + 8) * FIXED_ONE]),
        QUAT_Q30_IDENTITY,
    )
    .expect("16^3 masonry spawns");

    // Advance until the exact tick immediately preceding impact fracture.
    for _ in 0..200 {
        let mut next = bw.clone();
        next.step(&world);
        let fractured = next.drain_contact_events().iter().any(|e| e.fractured);
        if fractured {
            assert!(
                next.bodies().len() >= 2,
                "16^3 impact must split into >= 2 bodies, got {}",
                next.bodies().len()
            );
            assert!(
                !next.drain_rubble_bursts().is_empty(),
                "16^3 impact fracture must emit RubbleBursts"
            );
            return (world, bw);
        }
        bw = next;
        let _ = bw.drain_rubble_bursts();
    }
    panic!("16^3 brittle masonry block did not fracture within 200 ticks");
}

fn setup_world_crush_16() -> (MaterialTable, BodyWorld) {
    let mut table = MaterialTable::new();
    let bedrock = table.push(Material {
        flags: MaterialFlags::INDESTRUCTIBLE,
        density: 3_000,
        compressive_strength: u16::MAX,
        tensile_strength: u16::MAX,
        ..Material::named("bedrock")
    });
    let tower_stone = table.push(Material {
        density: 2_600,
        friction: 170,
        restitution: 20,
        compressive_strength: 1_800,
        tensile_strength: 180,
        ..Material::named("tower stone")
    });
    let roof_wood = table.push(Material {
        density: 650,
        friction: 150,
        restitution: 25,
        compressive_strength: 220,
        tensile_strength: 300,
        ..Material::named("roof wood")
    });
    let make_writer = |t: &MaterialTable| -> WorldWriter {
        let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
        let (mut writer, _res) = World::generate(extent, &FnSource(|_| AIR), t).into_writer();
        let box_op = |lo: [i32; 3], hi: [i32; 3], m| {
            EditOp::box_(
                Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
                Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
                Mode::Fill(m),
            )
        };
        writer
            .apply(&box_op([0, 0, 0], [64, 64, 4], bedrock))
            .unwrap();
        writer
            .apply(&box_op([8, 8, 24], [56, 56, 26], roof_wood))
            .unwrap();
        writer
    };

    let block = Arc::new(Prefab::from_fn([16, 16, 16], |_| Some(tower_stone)));
    let mut bw = BodyWorld::new(SolverSettings::default());
    bw.spawn(
        BodyKind::Debris,
        block,
        &table,
        Fixed3([32 * FIXED_ONE, 32 * FIXED_ONE, (26 + 100 + 8) * FIXED_ONE]),
        QUAT_Q30_IDENTITY,
    )
    .expect("16^3 tower block spawns");

    let mut probe_writer = make_writer(&table);
    for _ in 0..120 {
        let mut next = bw.clone();
        let step = next.body_step(&mut probe_writer, 1).unwrap();
        if !step.crushed.is_empty() {
            return (table, bw);
        }
        bw = next;
    }
    panic!("16^3 tower block did not crush roof within 120 ticks");
}

fn make_crush_writer(table: &MaterialTable) -> WorldWriter {
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 3]);
    let (mut writer, _res) = World::generate(extent, &FnSource(|_| AIR), table).into_writer();
    let box_op = |lo: [i32; 3], hi: [i32; 3], m| {
        EditOp::box_(
            Fixed3(lo.map(|v| i64::from(v) * FIXED_ONE)),
            Fixed3(hi.map(|v| i64::from(v) * FIXED_ONE)),
            Mode::Fill(m),
        )
    };
    writer.apply(&box_op([0, 0, 0], [64, 64, 4], 1)).unwrap();
    writer.apply(&box_op([8, 8, 24], [56, 56, 26], 3)).unwrap();
    writer
}

fn bench_step(c: &mut Criterion) {
    let (table, world, prefab) = bench_world();
    let template_64 = setup_64_active(&world, &prefab);
    let mut sleeping_128 = setup_128_sleeping(&world, &prefab);
    let template_2_300 = setup_2_awake_300_sleeping(&world, &prefab);
    let (wake_512_world, template_wake_512, wake_target_512) = setup_1_wake_512_sleeping(&table);
    let (liq_world, wood_prefab) = liquid_bench_world();
    let template_64_buoyant = setup_64_active_buoyant(&liq_world, &wood_prefab);
    let mut sleeping_128_floating = setup_128_sleeping_floating(&liq_world, &wood_prefab);
    let (mut carve_writer, template_carve_16, carve_op) = setup_carve_16_split();
    let empty_prefabs = PrefabRegistry::new();
    let (frac_world, template_frac_16) = setup_fracture_16_impact();
    let (crush_table, template_crush_16) = setup_world_crush_16();

    let ray_origin = Fixed3([0, 12 * FIXED_ONE, 12 * FIXED_ONE]);
    let ray_dir = [240i64, 88, 0];
    let ray_max_t = 256 * FIXED_ONE;
    assert!(
        sleeping_128
            .raycast(ray_origin, ray_dir, ray_max_t)
            .is_some(),
        "raycast bench over 128 sleeping Props must hit a body"
    );

    c.bench_function("step_64_active_colliding", |b| {
        b.iter_batched(
            || template_64.clone(),
            |mut bw| bw.step(&world),
            BatchSize::SmallInput,
        );
    });

    c.bench_function("step_64_active_buoyant", |b| {
        b.iter_batched(
            || template_64_buoyant.clone(),
            |mut bw| bw.step(&liq_world),
            BatchSize::SmallInput,
        );
    });

    c.bench_function("step_128_sleeping", |b| {
        b.iter(|| sleeping_128.step(&world));
    });

    c.bench_function("step_128_sleeping_floating", |b| {
        b.iter(|| sleeping_128_floating.step(&liq_world));
    });

    c.bench_function("step_2_awake_300_sleeping", |b| {
        b.iter_batched(
            || template_2_300.clone(),
            |mut bw| bw.step(&world),
            BatchSize::SmallInput,
        );
    });

    c.bench_function("step_1_wake_512_sleeping", |b| {
        b.iter_batched(
            || template_wake_512.clone(),
            |mut bw| {
                bw.wake_body(wake_target_512);
                black_box(bw.step(&wake_512_world))
            },
            BatchSize::SmallInput,
        );
    });

    c.bench_function("carve_body_16_split", |b| {
        b.iter_batched(
            || template_carve_16.clone(),
            |mut bw| {
                black_box(
                    carve_op
                        .apply_with_dynamics(&mut carve_writer, &empty_prefabs, Some(&mut bw))
                        .unwrap(),
                )
            },
            BatchSize::SmallInput,
        );
    });

    c.bench_function("fracture_16_impact", |b| {
        b.iter_batched(
            || template_frac_16.clone(),
            |mut bw| black_box(bw.step(&frac_world)),
            BatchSize::SmallInput,
        );
    });

    c.bench_function("raycast_body_128_sleeping", |b| {
        b.iter(|| black_box(sleeping_128.raycast(ray_origin, ray_dir, ray_max_t)));
    });

    c.bench_function("step_world_crush_16", |b| {
        b.iter_batched(
            || (make_crush_writer(&crush_table), template_crush_16.clone()),
            |(mut w, mut bw)| black_box(bw.body_step(&mut w, 1).unwrap()),
            BatchSize::SmallInput,
        );
    });
}

criterion_group!(benches, bench_step);
criterion_main!(benches);
