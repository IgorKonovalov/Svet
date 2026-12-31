//! Standalone deterministic 100-carve benchmark logic shared between native `benches/boundary.rs`
//! and the `bench` WebAssembly component (`Plan 0220` Phase 3).

use svet_net::{ClientInput, Host, Logic, TickOutput};
use svet_world::hash::mix64;
use svet_world::wire::{Reader, WireError, put_fixed3};
use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode, Op};

/// Number of radius-1 m carves issued by one [`BenchInput`].
pub const BENCH_CARVES: usize = 100;
const BENCH_RADIUS: i64 = 10 * FIXED_ONE;
const BENCH_SPREAD: i64 = 100;
const INPUT_BENCH: u8 = 3;

/// Wire payload requesting [`BENCH_CARVES`] deterministic sphere carves around `origin`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BenchInput {
    /// Centre voxel around which sphere carves are rejection-sampled.
    pub origin: [i64; 3],
    /// Deterministic PRNG seed.
    pub seed: u64,
}

impl BenchInput {
    /// Encodes `self` into wire bytes (`tag = 3`, `origin: Fixed3`, `seed: u64`).
    pub fn encode(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(33);
        out.push(INPUT_BENCH);
        put_fixed3(&mut out, Fixed3(self.origin));
        out.extend_from_slice(&self.seed.to_le_bytes());
        out
    }

    /// Decodes one [`BenchInput`] from `bytes`.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(bytes);
        let tag = r.u8()?;
        if tag != INPUT_BENCH {
            return Err(WireError::UnknownKind(tag));
        }
        let origin = r.fixed3()?.0;
        let seed = r.u64()?;
        if !r.is_empty() {
            return Err(WireError::Trailing { at: r.pos() });
        }
        Ok(Self { origin, seed })
    }
}

fn bench_ops(origin: [i64; 3], seed: u64) -> Vec<EditOp> {
    let mut state = mix64(seed);
    let mut next = || {
        state = mix64(state.wrapping_add(1));
        (state % (2 * BENCH_SPREAD as u64 + 1)) as i64 - BENCH_SPREAD
    };
    let mut ops = Vec::with_capacity(BENCH_CARVES);
    while ops.len() < BENCH_CARVES {
        let d = [next(), next(), next()];
        if d.iter().map(|v| v * v).sum::<i64>() <= BENCH_SPREAD * BENCH_SPREAD {
            let c = [0, 1, 2].map(|k| {
                origin[k]
                    .saturating_add(d[k])
                    .saturating_mul(FIXED_ONE)
                    .saturating_add(FIXED_ONE / 2)
            });
            ops.push(EditOp::sphere(Fixed3(c), BENCH_RADIUS, Mode::Carve));
        }
    }
    ops
}

/// Deterministic 100-carve benchmark logic with zero `apps/*` coupling.
#[derive(Default)]
pub struct BenchLogic;

impl Logic for BenchLogic {
    fn init(&mut self, _host: &mut dyn Host, _seed: u64) {}

    fn tick(&mut self, host: &mut dyn Host, _tick: u64, inputs: &[ClientInput]) -> TickOutput {
        let mut lines = Vec::new();
        let mut index = 0u32;
        for input in inputs {
            if let Ok(b) = BenchInput::decode(&input.bytes) {
                for op in bench_ops(b.origin, b.seed) {
                    let _ = host.apply(Op::Edit(op));
                    lines.push(format!("op {index} bench"));
                    index += 1;
                }
            }
        }
        TickOutput {
            broadcast: lines.join("\n").into_bytes(),
        }
    }
}
