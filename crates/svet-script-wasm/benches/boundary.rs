//! The component boundary's overhead (`nfr.md` §4), two figures:
//!
//! - **Per host call:** one tick of 100 inputs, each a wire-encoded radius-1 m carve, through
//!   native `EchoLogic` and through the echo component, both on a host straight on the world.
//!   Each input is one `Host::apply`; the component's is the `apply` import (the op's wire
//!   bytes out, the tagged answer back). The difference over 100 is the cost per host call,
//!   the tick's own entry (fuel, clocks, the inputs lowered) included; the empty component
//!   tick reads that entry alone.
//! - **The bench tick:** one `BenchInput` (100 radius-1 m carves) through native `BenchLogic`
//!   and through the standalone `bench` component, as a ratio.
//!
//! Each iteration starts from a fresh `solid3_world()`, built untimed. Needs the components
//! `scripts/build-guests.sh` builds.

#[path = "../guests/bench/src/logic.rs"]
mod bench_logic;
#[path = "../tests/support/mod.rs"]
mod support;

use std::time::Duration;

use bench_logic::{BENCH_CARVES, BenchInput, BenchLogic};
use criterion::{Criterion, criterion_group, criterion_main};
use support::guest;
use svet_net::test_logic::*;
use svet_net::*;
use svet_script_wasm::{WasmConfig, WasmLogic};
use svet_world::World;

#[path = "../../svet-world/benches/support/clock.rs"]
#[allow(dead_code, reason = "the shared clock file also holds `timed`")]
mod clock;
use clock::now;

#[allow(
    clippy::disallowed_methods,
    reason = "the bench times the tick alone, between untimed world builds"
)]
/// The component `name`, loaded under the default configuration and initialised.
fn component(name: &str) -> WasmLogic {
    let mut logic =
        WasmLogic::load(&guest(name), &WasmConfig::default()).expect("the component loads");
    let (mut world_w, _) = solid3_world().into_writer();
    logic
        .try_init(&mut WorldHost::new(&mut world_w), 0)
        .expect("the component's init returns");
    logic
}

/// `iters` ticks of `logic` on `inputs`, each on a fresh `solid3_world()`, timing the tick
/// alone; `check` sees each tick's world and broadcast.
fn time_ticks(
    iters: u64,
    logic: &mut dyn Logic,
    tick: &mut u64,
    inputs: &[ClientInput],
    check: impl Fn(&World, &TickOutput),
) -> Duration {
    let mut total = Duration::ZERO;
    for _ in 0..iters {
        let (mut world_w, _) = solid3_world().into_writer();
        let world = std::sync::Arc::clone(world_w.world());
        let mut host = WorldHost::new(&mut world_w);
        let t = now();
        let out = logic.tick(&mut host, *tick, inputs);
        total += now() - t;
        assert_eq!(logic.take_error(), None);
        check(&world, &out);
        *tick += 1;
    }
    total
}

fn boundary(c: &mut Criterion) {
    let carves: Vec<ClientInput> = seeded_carves(0xB0DA, 100)
        .into_iter()
        .map(|op| ClientInput {
            client: 0,
            bytes: op_bytes(op),
        })
        .collect();
    let all_applied = |_: &World, out: &TickOutput| {
        assert_eq!(out.broadcast, [ECHO_APPLIED; 100]);
    };

    let mut group = c.benchmark_group("boundary");
    group.bench_function("100 apply: native EchoLogic tick", |b| {
        let mut tick = 0;
        b.iter_custom(|iters| time_ticks(iters, &mut EchoLogic, &mut tick, &carves, all_applied));
    });
    let mut echo = component("echo");
    let mut echo_tick = 0;
    group.bench_function("100 apply: echo component tick", |b| {
        b.iter_custom(|iters| time_ticks(iters, &mut echo, &mut echo_tick, &carves, all_applied));
    });
    group.bench_function("empty tick: echo component", |b| {
        b.iter_custom(|iters| {
            time_ticks(iters, &mut echo, &mut echo_tick, &[], |_, out| {
                assert!(out.broadcast.is_empty());
            })
        });
    });

    let bench = [ClientInput {
        client: 0,
        bytes: BenchInput {
            origin: [0, 0, 0],
            seed: 9,
        }
        .encode(),
    }];
    let bench_ran = |_: &World, out: &TickOutput| {
        let text = std::str::from_utf8(&out.broadcast).expect("UTF-8 lines");
        assert_eq!(
            text.lines().filter(|l| l.ends_with(" bench")).count(),
            BENCH_CARVES
        );
    };
    group.bench_function("bench tick: native BenchLogic", |b| {
        let mut tick = 0;
        b.iter_custom(|iters| time_ticks(iters, &mut BenchLogic, &mut tick, &bench, bench_ran));
    });
    let mut dig = component("bench");
    let mut dig_tick = 0;
    group.bench_function("bench tick: bench component", |b| {
        b.iter_custom(|iters| time_ticks(iters, &mut dig, &mut dig_tick, &bench, bench_ran));
    });
    group.finish();
}

criterion_group!(benches, boundary);
criterion_main!(benches);
