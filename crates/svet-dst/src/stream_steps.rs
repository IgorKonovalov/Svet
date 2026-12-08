//! A streamed schedule: the world of [`WorldSpec`] generated chunk by chunk by a streamer's
//! workers ([`NoiseSource`]) around a focus that moves one chunk at a time, edited near the
//! focus, with the streamer polled and the GPU mirror synced at seeded steps. The renderer's
//! mirror oracle drives it; this crate links no GPU API, so the steps here only say what to
//! do, and the caller does it.
//!
//! The focus starts at chunk `(0, 0, 0)` and stays in chunk layers `z` in [`FOCUS_Z`], where
//! the generated surface lies, so the edits drawn around it reach rock and air.

use std::fmt;

use svet_net::test_logic::SplitMix64;
use svet_world::{
    CHUNK_EDGE, ChunkCoord, EditOp, FIXED_ONE, FnSource, MaterialId, MaterialTable, Mode,
    VoxelCoord, World, WorldSource, layout::Chunk,
};

use crate::scenario::{ShapeSpec, Step, WorldSpec};

/// The chunk layers the focus moves between, inclusive.
pub const FOCUS_Z: (i32, i32) = (-1, 0);

/// Keeps the schedule's stream apart from the world's noise seed.
const SCHEDULE_SALT: u64 = 0x5354_5245_414d;

/// [`WorldSpec::material`] as a source the streamer's workers generate chunks from, over every
/// chunk coordinate (the bounded scenarios' extent does not apply).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoiseSource(pub WorldSpec);

impl WorldSource for NoiseSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let spec = self.0;
        FnSource(move |v: [i32; 3]| spec.material(v)).chunk(coord, out);
    }
}

/// The material table the generated materials are rows of.
pub fn table() -> MaterialTable {
    svet_net::test_logic::test_table()
}

/// One step of a streamed schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamStep {
    /// An edit applied to the world; refused when it reaches a chunk that is not resident.
    Edit {
        /// The edit's shape.
        shape: ShapeSpec,
        /// The edit's mode.
        mode: Mode,
    },
    /// The focus moves by this many chunks (one axis, one chunk): the streamer and the
    /// mirror take the new focus.
    Focus([i32; 3]),
    /// The streamer's finished chunks are inserted and its evictions run; the mirror takes
    /// the events.
    Poll,
    /// The streamer runs until idle (every chunk the focus wants is resident at its tier)
    /// and the mirror takes the events. A schedule's steps take microseconds and a chunk's
    /// generation milliseconds, so without it a poll rarely finds a finished chunk.
    Settle,
    /// One mirror sync under its budget.
    Sync,
}

impl StreamStep {
    /// The edit op of an edit step.
    pub fn edit_op(&self, world: &World) -> Option<EditOp> {
        let Self::Edit { shape, mode } = *self else {
            return None;
        };
        Step::Edit { shape, mode }.edit_op(world)
    }
}

/// `edit ...` as the scenario grammar prints it, `focus DX DY DZ`, `poll`, `settle`, `sync`.
impl fmt::Display for StreamStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Edit { shape, mode } => write!(f, "{}", Step::Edit { shape, mode }),
            Self::Focus(d) => write!(f, "focus {} {} {}", d[0], d[1], d[2]),
            Self::Poll => f.write_str("poll"),
            Self::Settle => f.write_str("settle"),
            Self::Sync => f.write_str("sync"),
        }
    }
}

/// A seed's world and streamed steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// The seed the schedule was drawn from.
    pub seed: u64,
    /// The world it streams.
    pub world: WorldSpec,
    /// Its steps, in order.
    pub steps: Vec<StreamStep>,
}

impl Schedule {
    /// `steps` steps drawn from `seed`: edits with odds 3 in 8, focus moves, polls and settles
    /// 1 in 8 each, syncs 2 in 8. An edit is centred in the focus chunk; it may cross a chunk face,
    /// or reach a chunk that is not resident yet and be refused.
    pub fn generate(seed: u64, steps: usize) -> Self {
        let mut rng = SplitMix64(seed ^ SCHEDULE_SALT);
        let world = WorldSpec {
            noise_seed: rng.next_u64(),
        };
        let mut focus = [0i32; 3];
        let steps = (0..steps)
            .map(|_| match rng.range(0, 7) {
                0..=2 => draw_edit(&mut rng, focus),
                3 => {
                    let d = draw_move(&mut rng, focus);
                    focus = [0, 1, 2].map(|k| focus[k] + d[k]);
                    StreamStep::Focus(d)
                }
                4 => StreamStep::Poll,
                5 => StreamStep::Settle,
                _ => StreamStep::Sync,
            })
            .collect();
        Self { seed, world, steps }
    }

    /// The focus chunk after each step: the start, `(0, 0, 0)`, moved by every focus step.
    pub fn focus_after(&self, step: usize) -> ChunkCoord {
        let mut f = [0i32; 3];
        for s in &self.steps[..=step] {
            if let StreamStep::Focus(d) = s {
                f = [0, 1, 2].map(|k| f[k] + d[k]);
            }
        }
        ChunkCoord(f)
    }
}

/// The voxel the streamer and the mirror take as the focus of chunk `c`: its centre.
pub fn focus_voxel(c: ChunkCoord) -> VoxelCoord {
    VoxelCoord(c.0.map(|v| v * CHUNK_EDGE + CHUNK_EDGE / 2))
}

/// A one-chunk move along one axis: `x` or `y` with odds 3 in 8 each, else `z`, turned back
/// where it would leave [`FOCUS_Z`].
pub(crate) fn draw_move(rng: &mut SplitMix64, focus: [i32; 3]) -> [i32; 3] {
    let axis = match rng.range(0, 7) {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    };
    let mut step = if rng.next_u64() & 1 == 0 { 1 } else { -1 };
    if axis == 2 && !(FOCUS_Z.0..=FOCUS_Z.1).contains(&(focus[2] + step)) {
        step = -step;
    }
    let mut d = [0; 3];
    d[axis] = step;
    d
}

/// An edit centred anywhere in the focus chunk (the full chunks are the focus chunk and its
/// face neighbours at `r_full` 1, so a shape that reaches an edge or corner neighbour is
/// refused): a sphere, a box or a capsule of 1 to 12 voxels, carving with odds 5 in 8, else a fill or a replace of a
/// generated material.
pub(crate) fn draw_edit(rng: &mut SplitMix64, focus: [i32; 3]) -> StreamStep {
    let c = focus.map(|f| {
        let lo = f * CHUNK_EDGE;
        rng.range(i64::from(lo), i64::from(lo + CHUNK_EDGE - 1)) as i32
    });
    let r = |rng: &mut SplitMix64, hi: i64| rng.range(8, hi * 8) * (FIXED_ONE / 8);
    let shape = match rng.range(0, 2) {
        0 => ShapeSpec::Sphere { c, r: r(rng, 12) },
        1 => {
            let lo = [0; 3].map(|_| rng.range(1, 12) as i32);
            let hi = [0; 3].map(|_| rng.range(1, 12) as i32);
            ShapeSpec::Box {
                min: [0, 1, 2].map(|k| c[k] - lo[k]),
                max: [0, 1, 2].map(|k| c[k] + hi[k]),
            }
        }
        _ => {
            let d = [0; 3].map(|_| rng.range(-12, 12) as i32);
            ShapeSpec::Capsule {
                a: c,
                b: [0, 1, 2].map(|k| c[k] + d[k]),
                r: r(rng, 6),
            }
        }
    };
    let mode = match rng.range(0, 7) {
        0..=4 => Mode::Carve,
        5 | 6 => Mode::Fill(rng.range(1, 5) as MaterialId),
        _ => Mode::Replace {
            from: rng.range(1, 5) as MaterialId,
            to: rng.range(0, 5) as MaterialId,
        },
    };
    StreamStep::Edit { shape, mode }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schedule follows from its seed, holds every kind of step at 64 steps on the gate's
    /// seeds, and keeps the focus in its layers.
    #[test]
    fn a_schedule_follows_its_seed() {
        assert_eq!(Schedule::generate(9, 64), Schedule::generate(9, 64));
        assert_ne!(Schedule::generate(9, 64), Schedule::generate(10, 64));
        for seed in 0..3 {
            let s = Schedule::generate(seed, 64);
            let count = |f: fn(&StreamStep) -> bool| s.steps.iter().filter(|x| f(x)).count();
            assert!(
                count(|x| matches!(x, StreamStep::Edit { .. })) > 0,
                "{seed}"
            );
            assert!(count(|x| matches!(x, StreamStep::Focus(_))) > 0, "{seed}");
            assert!(count(|x| matches!(x, StreamStep::Poll)) > 0, "{seed}");
            assert!(count(|x| matches!(x, StreamStep::Settle)) > 0, "{seed}");
            assert!(count(|x| matches!(x, StreamStep::Sync)) > 0, "{seed}");
            for i in 0..s.steps.len() {
                let z = s.focus_after(i).0[2];
                assert!((FOCUS_Z.0..=FOCUS_Z.1).contains(&z), "{seed} step {i}");
            }
        }
    }

    /// The source writes the bounded scenarios' generated materials, past their extent too.
    #[test]
    fn the_noise_source_is_the_spec_material() {
        let spec = WorldSpec { noise_seed: 77 };
        let mut chunk = Chunk::default();
        let c = ChunkCoord([3, -2, -1]);
        NoiseSource(spec).chunk(c, &mut chunk);
        let base = c.min_voxel().0;
        let edge = svet_world::BRICK_EDGE;
        for v in [[0, 0, 0], [5, 63, 40], [63, 63, 63], [17, 2, 31]] {
            let w = [0, 1, 2].map(|k| base[k] + v[k]);
            let brick = chunk.brick(svet_world::layout::brick_slot(v.map(|x| x / edge)));
            let l = v.map(|x| (x % edge) as usize);
            let i = l[0] + 8 * l[1] + 64 * l[2];
            assert_eq!(brick.get(i), spec.material(w), "{w:?}");
        }
    }
}
