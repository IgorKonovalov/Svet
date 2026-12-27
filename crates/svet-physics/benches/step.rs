//! Benchmarks for `svet-physics` (Plan 0172, `docs/nfr.md` §8):
//! - `64_active_colliding`: 64 active colliding `8^3` bodies stepped against world & peers
//!   (budget `<= 1.5 ms`).
//! - `128_sleeping`: 128 sleeping bodies stepped with zero active islands (budget `< 20 us`).

use std::sync::Arc;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use svet_physics::{
    BodyKind, BodyWorld, QUAT_Q30_IDENTITY, SolverSettings, quat_q30_from_axis_angle,
};
use svet_world::{
    AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, LiquidOptics, Material, MaterialTable, Prefab,
    World,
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

fn bench_step(c: &mut Criterion) {
    let (_table, world, prefab) = bench_world();
    let template_64 = setup_64_active(&world, &prefab);
    let mut sleeping_128 = setup_128_sleeping(&world, &prefab);
    let template_2_300 = setup_2_awake_300_sleeping(&world, &prefab);
    let (liq_world, wood_prefab) = liquid_bench_world();
    let template_64_buoyant = setup_64_active_buoyant(&liq_world, &wood_prefab);
    let mut sleeping_128_floating = setup_128_sleeping_floating(&liq_world, &wood_prefab);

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
}

criterion_group!(benches, bench_step);
criterion_main!(benches);
