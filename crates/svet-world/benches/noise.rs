//! The two noises per sample (ADR-0102): `ValueNoise::sample` at `z = 0` and
//! `GradientNoise::sample2`, each over the 32 x 32 columns of one cell `2^5`, with the cell's
//! corners hashed per sample (`sample`) and once for the cell (`interpolate` from `corners`).
//! Criterion reports the time per column (`Throughput::Elements`).

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use std::hint::black_box;
use svet_world::hash::ValueNoise;
use svet_world::noise::GradientNoise;

const CELL_LOG2: u32 = 5;
/// The cell's origin, away from zero so no coordinate is trivial.
const ORIGIN: [i32; 2] = [37 << CELL_LOG2, -11 << CELL_LOG2];

fn columns() -> impl Iterator<Item = [i32; 2]> {
    let cell = 1 << CELL_LOG2;
    (0..cell).flat_map(move |y| (0..cell).map(move |x| [ORIGIN[0] + x, ORIGIN[1] + y]))
}

fn noise(c: &mut Criterion) {
    let mut g = c.benchmark_group("noise per column");
    g.throughput(Throughput::Elements(1 << (2 * CELL_LOG2)));
    let value = ValueNoise::new(0x5EED, CELL_LOG2);
    let gradient = GradientNoise::new(0x5EED, CELL_LOG2);
    g.bench_function("ValueNoise::sample, z 0", |b| {
        b.iter(|| {
            columns()
                .map(|[x, y]| value.sample(black_box([x, y, 0])))
                .fold(0i64, i64::wrapping_add)
        })
    });
    g.bench_function("ValueNoise::interpolate, corners once", |b| {
        b.iter(|| {
            let corners = value.corners(value.cell_of([ORIGIN[0], ORIGIN[1], 0]));
            columns()
                .map(|[x, y]| value.interpolate(&corners, black_box([x, y, 0])))
                .fold(0i64, i64::wrapping_add)
        })
    });
    g.bench_function("GradientNoise::sample2", |b| {
        b.iter(|| {
            columns()
                .map(|p| gradient.sample2(black_box(p)))
                .fold(0i64, |a, s| {
                    a.wrapping_add(i64::from(s.value) ^ s.grad[0] ^ s.grad[1])
                })
        })
    });
    g.bench_function("GradientNoise::interpolate2, corners once", |b| {
        b.iter(|| {
            let corners = gradient.corners2(gradient.cell_of2(ORIGIN));
            columns()
                .map(|p| gradient.interpolate2(&corners, black_box(p)))
                .fold(0i64, |a, s| {
                    a.wrapping_add(i64::from(s.value) ^ s.grad[0] ^ s.grad[1])
                })
        })
    });
    g.finish();
}

criterion_group!(benches, noise);
criterion_main!(benches);
