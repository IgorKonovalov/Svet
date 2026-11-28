//! A scenario: the world it starts from and the steps it applies, all drawn from one seed.
//!
//! The world is the 8 chunks of [`EXTENT_MIN`]..[`EXTENT_MAX`] (voxels `[-64, 64)` on every
//! axis, `z` up), generated per voxel from two [`ValueNoise`] fields: a height field (rock
//! below it, air above; every rock voxel has rock under it down to the bottom face, so the
//! generated world holds no unsupported cell) and a vein of material 5 inside the rock, with
//! strata of 1, 3 and 2 by depth below the surface and a band of material 4 (indestructible in
//! [`svet_net::test_logic::test_table`]) at `z` in `[-40, -37)`.

use std::fmt;
use std::sync::Arc;

use svet_net::test_logic::SplitMix64;

use crate::report::Plant;
use svet_world::hash::{ValueNoise, hash3};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, MaterialId, Mode, Prefab,
    PrefabRegistry, Rot, World, centre_of_voxel,
};

/// The world's lowest chunk, inclusive.
pub const EXTENT_MIN: [i32; 3] = [-1, -1, -1];
/// The world's highest chunk, exclusive.
pub const EXTENT_MAX: [i32; 3] = [1, 1, 1];
/// The world's lowest voxel on every axis, inclusive.
pub const VOXEL_LO: i32 = -64;
/// The world's highest voxel on every axis, exclusive.
pub const VOXEL_HI: i32 = 64;
/// The source's version, written into a scenario's log file.
pub const SOURCE_VERSION: u32 = 1;
/// The prefabs a stamp step picks from.
pub const PREFABS: u8 = 4;

/// Salts that keep the generator's independent streams apart.
const VEIN_SALT: u64 = 0x5645_494e;
const PREFAB_SALT: u64 = 0x5052_4546;

/// What the world is generated from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldSpec {
    pub noise_seed: u64,
}

impl WorldSpec {
    pub fn extent(&self) -> ChunkExtent {
        ChunkExtent::new(EXTENT_MIN, EXTENT_MAX)
    }

    /// The surface height at column `(x, y)`: the lowest air voxel, in `-32..=16`.
    fn height(&self, x: i32, y: i32) -> i32 {
        let n = ValueNoise::new(self.noise_seed, 5).sample([x, y, 0]);
        -8 + ((n * 24) >> 15) as i32
    }

    /// The generated material of voxel `v`.
    pub fn material(&self, v: [i32; 3]) -> MaterialId {
        let h = self.height(v[0], v[1]);
        if v[2] >= h {
            return AIR;
        }
        if (-40..-37).contains(&v[2]) {
            return 4;
        }
        if ValueNoise::new(self.noise_seed ^ VEIN_SALT, 3).sample(v) > 16_000 {
            return 5;
        }
        match h - v[2] {
            ..=3 => 1,
            4..=12 => 3,
            _ => 2,
        }
    }

    /// The world, generated on one thread (the result does not depend on the count).
    pub fn build(&self) -> World {
        let spec = *self;
        World::generate_with_threads(
            self.extent(),
            &FnSource(move |v: [i32; 3]| spec.material(v)),
            &svet_net::test_logic::test_table(),
            1,
        )
    }

    /// The four prefabs a stamp picks from, in index order: boxes of 8 to 24 voxels a side of
    /// materials 1, 3, 5 and 2, with about one voxel in eight a hole. Prefabs 0 and 1 leave a
    /// hole unwritten; prefabs 2 and 3 write it as air, so their stamps carve.
    pub fn prefabs(&self) -> Vec<Arc<Prefab>> {
        let mut rng = SplitMix64(self.noise_seed ^ PREFAB_SALT);
        (0..PREFABS)
            .map(|k| {
                let size = [0; 3].map(|_| rng.range(8, 24) as u32);
                let salt = rng.next_u64();
                let m = [1, 3, 5, 2][usize::from(k)];
                Arc::new(Prefab::from_fn(size, |p| {
                    let hole = hash3(salt, p.map(|c| c as i32)).is_multiple_of(8);
                    match (hole, k < 2) {
                        (false, _) => Some(m),
                        (true, true) => None,
                        (true, false) => Some(AIR),
                    }
                }))
            })
            .collect()
    }

    /// The prefabs registered by content id, with the ids in index order.
    pub fn registry(&self) -> (PrefabRegistry, Vec<u64>) {
        let mut reg = PrefabRegistry::new();
        let ids = self
            .prefabs()
            .into_iter()
            .map(|p| reg.register(p).expect("four distinct prefabs"))
            .collect();
        (reg, ids)
    }
}

/// An edit's shape, in the voxel units the step line prints. Centres and capsule ends are
/// voxel centres; box corners are voxel corners (`min` inclusive, `max` exclusive); radii are
/// fixed point (1/256 voxel), drawn in eighths of a voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeSpec {
    Sphere {
        c: [i32; 3],
        r: i64,
    },
    Box {
        min: [i32; 3],
        max: [i32; 3],
    },
    Capsule {
        a: [i32; 3],
        b: [i32; 3],
        r: i64,
    },
    /// [`EditOp::tool_along_ray`] from the centre of `o` along `dir` (1/256 voxel per unit of
    /// `t`) up to `max_t`, resolved against the world when the step runs.
    Tool {
        o: [i32; 3],
        dir: [i64; 3],
        max_t: i64,
        r: i64,
    },
}

/// One step of a scenario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Edit {
        shape: ShapeSpec,
        mode: Mode,
    },
    /// Prefab `prefab` (an index into [`WorldSpec::prefabs`]) turned by `rot`, its minimum
    /// corner at `at`.
    Stamp {
        prefab: u8,
        rot: Rot,
        at: [i32; 3],
    },
    /// The support query over every cell changed since the last collapse, and each region it
    /// reports resolved by a drop, a drop through and a pile, or a removal, picked per region
    /// from this seed.
    Collapse(u64),
}

impl Step {
    /// The edit op this step applies, `None` for a stamp or a collapse.
    pub fn edit_op(&self, world: &World) -> Option<EditOp> {
        let Self::Edit { shape, mode } = *self else {
            return None;
        };
        let corner = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
        Some(match shape {
            ShapeSpec::Sphere { c, r } => EditOp::sphere(centre_of_voxel(c), r, mode),
            ShapeSpec::Box { min, max } => EditOp::box_(corner(min), corner(max), mode),
            ShapeSpec::Capsule { a, b, r } => {
                EditOp::capsule(centre_of_voxel(a), centre_of_voxel(b), r, mode)
            }
            ShapeSpec::Tool { o, dir, max_t, r } => {
                EditOp::tool_along_ray(world, centre_of_voxel(o), dir, max_t, r, mode)
            }
        })
    }
}

/// A seed's world and steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub seed: u64,
    pub world: WorldSpec,
    pub steps: Vec<Step>,
    /// A planted fault attached to the step at this index of `steps`: it fires at that step
    /// only, so it follows the step when a shrink removes others.
    pub plant: Option<(Plant, usize)>,
}

impl Scenario {
    /// `steps` steps drawn from `seed`. A collapse follows every carve, and any other edit or
    /// stamp with even odds, so the query also runs over the changes of several steps.
    pub fn generate(seed: u64, steps: usize) -> Self {
        let mut rng = SplitMix64(seed);
        let world = WorldSpec {
            noise_seed: rng.next_u64(),
        };
        let mut out = Vec::with_capacity(steps);
        while out.len() < steps {
            let step = draw_step(&mut rng);
            let carve = matches!(
                step,
                Step::Edit {
                    mode: Mode::Carve,
                    ..
                }
            );
            out.push(step);
            if out.len() < steps && (carve || rng.next_u64() & 1 == 0) {
                out.push(Step::Collapse(rng.next_u64()));
            }
        }
        Self {
            seed,
            world,
            steps: out,
            plant: None,
        }
    }
}

/// A voxel coordinate: inside the world with odds 7 in 8, else anywhere in the shell one chunk
/// past it on every axis, so refusals for chunks that are not resident occur.
fn draw_voxel(rng: &mut SplitMix64) -> [i32; 3] {
    let (lo, hi) = if rng.range(0, 7) == 0 {
        (VOXEL_LO - 64, VOXEL_HI + 63)
    } else {
        (VOXEL_LO, VOXEL_HI - 1)
    };
    [0; 3].map(|_| rng.range(i64::from(lo), i64::from(hi)) as i32)
}

/// A radius of `lo` to `hi` voxels in eighths of a voxel, in fixed point.
fn draw_radius(rng: &mut SplitMix64, lo: i64, hi: i64) -> i64 {
    rng.range(lo * 8, hi * 8) * (FIXED_ONE / 8)
}

fn draw_mode(rng: &mut SplitMix64) -> Mode {
    match rng.range(0, 8) {
        0..=4 => Mode::Carve,
        5..=6 => Mode::Fill(rng.range(1, 5) as MaterialId),
        _ => Mode::Replace {
            from: rng.range(1, 5) as MaterialId,
            to: rng.range(0, 5) as MaterialId,
        },
    }
}

fn draw_shape(rng: &mut SplitMix64) -> ShapeSpec {
    let c = draw_voxel(rng);
    match rng.range(0, 31) {
        // One edit in 32 spans more than the world's `edit_axis_max` (1 024 voxels), so the
        // `OutOfRange` refusal occurs.
        0 => ShapeSpec::Box {
            min: c.map(|v| v - 600),
            max: c.map(|v| v + 600),
        },
        1..=12 => ShapeSpec::Sphere {
            c,
            r: draw_radius(rng, 1, 12),
        },
        13..=20 => {
            let lo = [0; 3].map(|_| rng.range(1, 12) as i32);
            let hi = [0; 3].map(|_| rng.range(1, 12) as i32);
            ShapeSpec::Box {
                min: [0, 1, 2].map(|k| c[k] - lo[k]),
                max: [0, 1, 2].map(|k| c[k] + hi[k]),
            }
        }
        21..=26 => {
            let d = [0; 3].map(|_| rng.range(-12, 12) as i32);
            ShapeSpec::Capsule {
                a: c,
                b: [0, 1, 2].map(|k| c[k] + d[k]),
                r: draw_radius(rng, 1, 6),
            }
        }
        _ => {
            let mut dir = [0; 3].map(|_| rng.range(-256, 256));
            if dir == [0; 3] {
                dir[2] = -256;
            }
            // `|dir[k]| x max_t / 256 <= 24` voxels on every axis.
            ShapeSpec::Tool {
                o: c,
                dir,
                max_t: 24 * FIXED_ONE,
                r: draw_radius(rng, 1, 6),
            }
        }
    }
}

fn draw_step(rng: &mut SplitMix64) -> Step {
    if rng.range(0, 3) == 0 {
        let prefab = rng.range(0, i64::from(PREFABS) - 1) as u8;
        let rot = Rot::from_index(rng.range(0, 23) as u8).expect("24 rotations");
        let at = draw_voxel(rng).map(|v| v - 12);
        return Step::Stamp { prefab, rot, at };
    }
    let shape = draw_shape(rng);
    let mode = draw_mode(rng);
    Step::Edit { shape, mode }
}

/// A fixed-point length in voxels, as short as it is exact: `9`, `9.125`, `0.00390625`.
pub(crate) struct Voxels(pub i64);

impl fmt::Display for Voxels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let a = self.0.unsigned_abs();
        let one = FIXED_ONE.unsigned_abs();
        let (whole, frac) = (a / one, a % one);
        if frac == 0 {
            return write!(f, "{sign}{whole}");
        }
        // 256 divides 10^8, so eight decimals are exact.
        let digits = format!("{:08}", frac * 100_000_000 / one);
        write!(f, "{sign}{whole}.{}", digits.trim_end_matches('0'))
    }
}

pub(crate) struct V3(pub [i32; 3]);

impl fmt::Display for V3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.0[0], self.0[1], self.0[2])
    }
}

pub(crate) struct ModeText(pub Mode);

impl fmt::Display for ModeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Mode::Carve => f.write_str("carve"),
            Mode::Fill(m) => write!(f, "fill {m}"),
            Mode::Replace { from, to } => write!(f, "replace {from} {to}"),
        }
    }
}

/// The step in the scenario file's grammar (`scenario_text`), which the command's step lines
/// print too: `edit sphere X Y Z r R MODE`, `edit box X0 Y0 Z0 X1 Y1 Z1 MODE`,
/// `edit capsule AX AY AZ BX BY BZ r R MODE`, `edit tool OX OY OZ dir DX DY DZ t T r R MODE`
/// with `MODE` one of `carve`, `fill M`, `replace FROM TO`; `stamp P rot R at X Y Z`;
/// `collapse SEED`. Lengths are in voxels, exact to 1/256; a tool's direction is in 1/256
/// voxel per unit of `t`.
impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Edit { shape, mode } => {
                f.write_str("edit ")?;
                match shape {
                    ShapeSpec::Sphere { c, r } => write!(f, "sphere {} r {}", V3(c), Voxels(r)),
                    ShapeSpec::Box { min, max } => write!(f, "box {} {}", V3(min), V3(max)),
                    ShapeSpec::Capsule { a, b, r } => {
                        write!(f, "capsule {} {} r {}", V3(a), V3(b), Voxels(r))
                    }
                    ShapeSpec::Tool { o, dir, max_t, r } => write!(
                        f,
                        "tool {} dir {} {} {} t {} r {}",
                        V3(o),
                        dir[0],
                        dir[1],
                        dir[2],
                        Voxels(max_t),
                        Voxels(r)
                    ),
                }?;
                write!(f, " {}", ModeText(mode))
            }
            Self::Stamp { prefab, rot, at } => {
                write!(f, "stamp {prefab} rot {} at {}", rot.index(), V3(at))
            }
            Self::Collapse(s) => write!(f, "collapse {s:#018x}"),
        }
    }
}
