//! The fly-through's server logic: digs, fills, stamps, the bench and the collapse that follows
//! a dig, as inputs applied through the host (ADR-0010). Every edit it makes is an op the
//! server logs, so a saved session replays all of it. It depends on `svet-net`'s traits and `svet-world` alone, nothing GPU, so
//! the same crate builds natively (the fly-through links it) and, with the `component`
//! feature for `wasm32-wasip2`, as a logic component that exports [`DigLogic`]
//! (`scripts/build-guests.sh` places it at `target/guests/flythrough-logic.wasm`).
//!
//! An input is a tag `u8` then little-endian fields, `Fixed3` as 3 × `i64`:
//!
//! | input      | tag | fields                                                                        | bytes |
//! |------------|-----|-------------------------------------------------------------------------------|-------|
//! | `Dig`      | 1   | origin `Fixed3`, dir 3 × `i64`, radius `i64`                                  | 57    |
//! | `Fill`     | 2   | origin `Fixed3`, dir 3 × `i64`, radius `i64`, material `u16`                  | 59    |
//! | `Bench`    | 3   | origin voxel 3 × `i64`, seed `u64`                                            | 33    |
//! | `Stamp`    | 4   | origin `Fixed3`, dir 3 × `i64`, prefab id `u64`                               | 57    |
//! | `Crumble`  | 5   | none                                                                          | 1     |
//! | `DropProp` | 6   | origin `Fixed3`, dir 3 × `i64`, prefab id `u64`, rot 4 × `i32`, lin_vel `Fixed3`, ang 3 × `i32` | 109   |
//! | `SeaLevel` | 7   | z `i32`, water `u16`                                                          | 7     |
//!
//! After every applied dig the logic asks the host which regions lost their support (over the
//! cells of the dig's aabb, [`svet_net::cells_in`]). By default each unsupported region
//! detaches as a dynamic `Debris` rigid body (`Op::Detach`, ADR-0127), stepped each tick by
//! `Op::BodyStep` and settled back into world voxels by `Op::Settle` once evicted from the
//! sleeping-debris LRU; `DropProp` spawns a persistent `Prop` rigid body (`Op::SpawnBody`). In
//! crumble mode (`Crumble` toggles it) the region is removed at once, a [`RUBBLE_FRACTION`] of
//! it piled as [`RUBBLE`]. A region whose detach or removal is refused is remembered (at most
//! [`STUCK_MAX`] of them, the oldest forgotten first) and not reported again until a dig
//! changes its voxels. A tick steps active rigid bodies first, then processes its inputs in
//! order.
//!
//! The broadcast is UTF-8 lines joined by `\n`, each a [`DigEvent`]. A line `op <index>
//! <verb>` ([`DigEvent::Op`]) names the tick's op number `index` (from 0, in the order the
//! logic asked the host to apply them, which is the order the client receives their
//! announcements), applied or refused, and its kind ([`OpVerb`]: `carved` for a dig, `filled`
//! for a fill, `bench` for each of a bench's [`BENCH_CARVES`] carves, `stamped`, `dropped`,
//! `piled`, `removed`, `detached`, `spawned`, `stepped`, `settled`); [`pair_op`] finds the
//! announcement it names, and an index that names none is an error. A line `region <cells>
//! <material>:<voxels> ...` reports one unsupported region the query found after the dig
//! before it ([`region_line`], [`parse_region_line`]); a line `wedged <cells>
//! <material>:<voxels> ...` reports a region that cannot fall ([`wedged_line`],
//! [`parse_wedged_line`]). A fall ends with `landed after N ticks, fell M voxels` or `drop
//! refused: <error>, after N ticks, fell M voxels`, followed, when it crushed `K` voxels, by
//! `, crushed K voxels, P rubble` (`P` the pile's placed voxels) or `, crushed K voxels, pile
//! refused: <error>`. Any other line is a message to print as it is.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

use std::collections::VecDeque;

mod partition;
use partition::partition_detach_cells;

use svet_net::{ClientInput, Host, Logic, TickOutput, cells_in};
use svet_world::hash::mix64;
use svet_world::wire::{Reader, WireError, put_fixed3};
use svet_world::{
    BRICK_EDGE, CellCoord, EditOp, FIXED_ONE, Fixed3, MaterialId, Mode, Op, OpResult, Region, Rot,
    Shape, VoxelCoord, WorldLimits,
};

/// Reach of the dig and fill rays: 10 m.
pub const REACH: i64 = 100 * FIXED_ONE;
/// The bench: this many radius-1 m carves, centred within 10 m (100 voxels) of its origin.
pub const BENCH_CARVES: usize = 100;
pub const BENCH_RADIUS: i64 = 10 * FIXED_ONE;
pub const BENCH_SPREAD: i64 = 100;

/// The verb of a dig's `op` line.
pub const DIG_VERB: &str = "carved";
/// The verb of a fill's `op` line.
pub const FILL_VERB: &str = "filled";
/// The verb of a bench carve's `op` line.
pub const BENCH_VERB: &str = "bench";
/// The verb of a stamp's `op` line.
pub const STAMP_VERB: &str = "stamped";
/// The verb of a falling region's drop's `op` line.
pub const DROP_VERB: &str = "dropped";
/// The verb of a crumbling region's removal's `op` line.
pub const REMOVE_VERB: &str = "removed";
/// The verb of the rubble pile's `op` line at the end of a fall that crushed voxels.
pub const PILE_VERB: &str = "piled";
/// The verb of a collapsed region detached as a rigid body (ADR-0127).
pub const DETACH_VERB: &str = "detached";
/// The verb of an interactive prop rigid-body spawn (ADR-0127).
pub const SPAWN_BODY_VERB: &str = "spawned";
/// The verb of a rigid-body dynamics tick step (ADR-0127).
pub const BODY_STEP_VERB: &str = "stepped";
/// The verb of a sleeping debris body settled back into world voxels (ADR-0127).
pub const SETTLE_VERB: &str = "settled";
/// The verb of an off-grid rigid-body carve (ADR-0137).
pub const CARVE_BODY_VERB: &str = "carved_body";

/// The kind of op an `op` event names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpVerb {
    Carved,
    Filled,
    Bench,
    Stamped,
    Dropped,
    Removed,
    Piled,
    Detached,
    Spawned,
    Stepped,
    Settled,
    CarvedBody,
}

impl OpVerb {
    pub const ALL: [Self; 12] = [
        Self::Carved,
        Self::Filled,
        Self::Bench,
        Self::Stamped,
        Self::Dropped,
        Self::Removed,
        Self::Piled,
        Self::Detached,
        Self::Spawned,
        Self::Stepped,
        Self::Settled,
        Self::CarvedBody,
    ];

    /// The verb as the event writes it: [`DIG_VERB`], [`FILL_VERB`] and the others.
    pub fn name(self) -> &'static str {
        match self {
            Self::Carved => DIG_VERB,
            Self::Filled => FILL_VERB,
            Self::Bench => BENCH_VERB,
            Self::Stamped => STAMP_VERB,
            Self::Dropped => DROP_VERB,
            Self::Removed => REMOVE_VERB,
            Self::Piled => PILE_VERB,
            Self::Detached => DETACH_VERB,
            Self::Spawned => SPAWN_BODY_VERB,
            Self::Stepped => BODY_STEP_VERB,
            Self::Settled => SETTLE_VERB,
            Self::CarvedBody => CARVE_BODY_VERB,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

/// One line of the logic's broadcast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DigEvent {
    /// The tick's op number `index`, from 0 in the order the logic asked the host to apply
    /// them, applied or refused, is of kind `verb`.
    Op { index: u32, verb: OpVerb },
    /// Any other line: a region ([`region_line`]), a wedged region ([`wedged_line`]), a
    /// fall's end ([`landed_line`], [`refused_line`]) or a message to print as it is.
    Line(String),
}

impl DigEvent {
    /// The event as its broadcast line: `op <index> <verb>`, or the line itself.
    pub fn encode(&self) -> String {
        match self {
            Self::Op { index, verb } => format!("op {index} {}", verb.name()),
            Self::Line(line) => line.clone(),
        }
    }

    /// The event a broadcast line holds: an `op <index> <verb>` line with a known verb is an
    /// [`DigEvent::Op`], any other line a [`DigEvent::Line`].
    pub fn decode(line: &str) -> Self {
        let op = line.strip_prefix("op ").and_then(|rest| {
            let (index, verb) = rest.split_once(' ')?;
            Some(Self::Op {
                index: index.parse().ok()?,
                verb: OpVerb::from_name(verb)?,
            })
        });
        op.unwrap_or_else(|| Self::Line(line.to_owned()))
    }
}

/// An `op` event whose index names none of the ops the client received for its tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnmatchedOp {
    pub tick: u64,
    pub index: u32,
    pub verb: OpVerb,
    /// The ops the client received for the tick.
    pub ops: usize,
}

impl std::fmt::Display for UnmatchedOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the logic's event `op {} {}` of tick {} names none of its {} ops",
            self.index,
            self.verb.name(),
            self.tick,
            self.ops
        )
    }
}

impl std::error::Error for UnmatchedOp {}

/// The position, among the ops the client received (`ticks` holds each one's tick in arrival
/// order), of `tick`'s op number `index`, which the event `op <index> <verb>` of `tick` names;
/// [`UnmatchedOp`] when the tick has no such op.
pub fn pair_op(ticks: &[u64], tick: u64, index: u32, verb: OpVerb) -> Result<usize, UnmatchedOp> {
    let mut of_tick = ticks
        .iter()
        .enumerate()
        .filter(|&(_, &t)| t == tick)
        .map(|(i, _)| i);
    of_tick.nth(index as usize).ok_or(UnmatchedOp {
        tick,
        index,
        verb,
        ops: ticks.iter().filter(|&&t| t == tick).count(),
    })
}

/// Voxels a falling region drops per tick: one cell, so it stays on the cell lattice.
pub const FALL_STEP: i32 = BRICK_EDGE;
/// A falling region passes through, and crushes, the voxels of cells holding fewer solid
/// voxels than this: the support query's own threshold, so a cell the query calls load-free
/// does not stop the fall. The fly-through sets `SupportSettings::DEFAULT` on its server.
pub const YIELD_BELOW: u16 = svet_world::SupportSettings::DEFAULT.solid_min;
/// The wedged or refused regions the logic remembers, so as not to report them again.
pub const STUCK_MAX: usize = 64;
/// The material a removed region's rubble is made of (the fly-through's table row 4).
pub const RUBBLE: MaterialId = 4;
/// Maximum coarse (`8^3`) cell count detached as a single dynamic rigid body (`3072` sparse
/// bricks = up to `1,572,864` voxels) so every `15–60 m` felled tree and Gothic belfry spire
/// topples intact as one continuous rigid body instead of slicing into falling stone blocks
/// (ADR-0139). Regions above `MAX_DETACH_CELLS` up to [`MAX_PARTITION_CELLS`] partition
/// deterministically hinge-last into bounded sub-bodies; mega-regions above
/// [`MAX_PARTITION_CELLS`] fall back to `Op::Remove`.
pub const MAX_DETACH_CELLS: usize = 3072;
/// Maximum coherent rigid sub-bodies emitted when partitioning one mega-structure.
pub const MAX_PARTITION_BODIES: usize = 4;
/// Maximum total coarse cells partitioned into rigid sub-bodies before `Op::Remove` fallback.
pub const MAX_PARTITION_CELLS: usize = MAX_DETACH_CELLS * MAX_PARTITION_BODIES;
/// Maximum per-axis coarse-cell span of one detached rigid body (`90` cells = `720` voxels =
/// `72.0 m`, matching `svet-physics`'s sparse `MAX_BODY_AXIS = 720`).
pub(crate) const MAX_PART_CELL_SPAN: i32 = 90;
/// A removed region's rubble: a quarter of each column's volume, on ground within 6.4 m.
pub const RUBBLE_FRACTION: (u32, u32) = (1, 4);
pub const RUBBLE_DEPTH: i32 = 64;

/// Input tags.
pub const INPUT_DIG: u8 = 1;
pub const INPUT_FILL: u8 = 2;
pub const INPUT_BENCH: u8 = 3;
pub const INPUT_STAMP: u8 = 4;
pub const INPUT_CRUMBLE: u8 = 5;
pub const INPUT_DROP_PROP: u8 = 6;
pub const INPUT_SEA_LEVEL: u8 = 7;

/// Raycast distance used when dropping a rigid-body prop in front of the camera (4 m).
pub const PROP_DROP_REACH: i64 = 40 * FIXED_ONE;
/// Default air-drop distance when no surface lies within [`PROP_DROP_REACH`] (3 m).
pub const PROP_DROP_DEFAULT: i64 = 30 * FIXED_ONE;
/// Minimum clearance in front of the camera origin for a dropped prop (0.8 m).
pub const PROP_DROP_MIN: i64 = 8 * FIXED_ONE;
/// Stand-off from a hit surface so an `8^3`–`10^3` prop starts clear of solid rock (0.8 m).
pub const PROP_DROP_BACKOFF: i64 = 8 * FIXED_ONE;
/// Q30 identity quaternion `[1 << 30, 0, 0, 0]`.
pub const QUAT_Q30_IDENTITY: [i32; 4] = [1 << 30, 0, 0, 0];

/// One input to [`DigLogic`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DigInput {
    /// Carve a capsule of `radius` from `origin` to where the ray `origin + dir * t / 256`
    /// first hits, or to its end at [`REACH`].
    Dig {
        origin: Fixed3,
        dir: [i64; 3],
        radius: i64,
    },
    /// Fill a sphere of `radius` with `material` where the ray first hits, if it hits within
    /// [`REACH`].
    Fill {
        origin: Fixed3,
        dir: [i64; 3],
        radius: i64,
        material: MaterialId,
    },
    /// [`BENCH_CARVES`] carves at positions drawn from `seed` within [`BENCH_SPREAD`] voxels
    /// of the voxel `origin`.
    Bench { origin: [i64; 3], seed: u64 },
    /// Stamp the prefab with content id `prefab` (registered on the server) unrotated, its
    /// minimum corner at the first solid voxel the ray enters within [`REACH`].
    Stamp {
        origin: Fixed3,
        dir: [i64; 3],
        prefab: u64,
    },
    /// Flip between detaching unsupported regions as rigid bodies and removing them with rubble.
    Crumble,
    /// Spawn a persistent rigid-body `Prop` (`kind = 0`) of registered `prefab` in front of
    /// `origin` along `dir` with initial `rot_q30` and `(lin_vel, ang_vel)` (ADR-0127, ADR-0135).
    DropProp {
        origin: Fixed3,
        dir: [i64; 3],
        prefab: u64,
        rot_q30: [i32; 4],
        lin_vel: Fixed3,
        ang_vel: [i32; 3],
    },
    /// Configure hydrostatic sea-level flooding for beach worlds (Plan 0183 Phase 3): any
    /// carved air left at `voxel.z <= z` after a dig fills with `water` (`AIR` disables it).
    SeaLevel { z: i32, water: MaterialId },
}

impl DigInput {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(112);
        match *self {
            Self::Dig {
                origin,
                dir,
                radius,
            } => {
                out.push(INPUT_DIG);
                put_fixed3(&mut out, origin);
                put_fixed3(&mut out, Fixed3(dir));
                out.extend_from_slice(&radius.to_le_bytes());
            }
            Self::Fill {
                origin,
                dir,
                radius,
                material,
            } => {
                out.push(INPUT_FILL);
                put_fixed3(&mut out, origin);
                put_fixed3(&mut out, Fixed3(dir));
                out.extend_from_slice(&radius.to_le_bytes());
                out.extend_from_slice(&material.to_le_bytes());
            }
            Self::Bench { origin, seed } => {
                out.push(INPUT_BENCH);
                put_fixed3(&mut out, Fixed3(origin));
                out.extend_from_slice(&seed.to_le_bytes());
            }
            Self::Stamp {
                origin,
                dir,
                prefab,
            } => {
                out.push(INPUT_STAMP);
                put_fixed3(&mut out, origin);
                put_fixed3(&mut out, Fixed3(dir));
                out.extend_from_slice(&prefab.to_le_bytes());
            }
            Self::Crumble => out.push(INPUT_CRUMBLE),
            Self::DropProp {
                origin,
                dir,
                prefab,
                rot_q30,
                lin_vel,
                ang_vel,
            } => {
                out.push(INPUT_DROP_PROP);
                put_fixed3(&mut out, origin);
                put_fixed3(&mut out, Fixed3(dir));
                out.extend_from_slice(&prefab.to_le_bytes());
                for q in rot_q30 {
                    out.extend_from_slice(&q.to_le_bytes());
                }
                put_fixed3(&mut out, lin_vel);
                for a in ang_vel {
                    out.extend_from_slice(&a.to_le_bytes());
                }
            }
            Self::SeaLevel { z, water } => {
                out.push(INPUT_SEA_LEVEL);
                out.extend_from_slice(&z.to_le_bytes());
                out.extend_from_slice(&water.to_le_bytes());
            }
        }
        out
    }

    /// Decodes one input; bytes after it are [`WireError::Trailing`].
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(bytes);
        let input = match r.u8()? {
            INPUT_DIG => Self::Dig {
                origin: r.fixed3()?,
                dir: r.fixed3()?.0,
                radius: r.i64()?,
            },
            INPUT_FILL => Self::Fill {
                origin: r.fixed3()?,
                dir: r.fixed3()?.0,
                radius: r.i64()?,
                material: r.u16()?,
            },
            INPUT_BENCH => Self::Bench {
                origin: r.fixed3()?.0,
                seed: r.u64()?,
            },
            INPUT_STAMP => Self::Stamp {
                origin: r.fixed3()?,
                dir: r.fixed3()?.0,
                prefab: r.u64()?,
            },
            INPUT_CRUMBLE => Self::Crumble,
            INPUT_DROP_PROP => Self::DropProp {
                origin: r.fixed3()?,
                dir: r.fixed3()?.0,
                prefab: r.u64()?,
                rot_q30: [r.i32()?, r.i32()?, r.i32()?, r.i32()?],
                lin_vel: r.fixed3()?,
                ang_vel: r.i32x3()?,
            },
            INPUT_SEA_LEVEL => Self::SeaLevel {
                z: r.i32()?,
                water: r.u16()?,
            },
            k => return Err(WireError::UnknownKind(k)),
        };
        if !r.is_empty() {
            return Err(WireError::Trailing { at: r.pos() });
        }
        Ok(input)
    }
}

/// The bench's carves: centres drawn from `mix64(seed)` within [`BENCH_SPREAD`] voxels of
/// the voxel `origin` (a ball, by rejection), each at its voxel's centre.
pub fn bench_ops(origin: [i64; 3], seed: u64) -> Vec<EditOp> {
    let mut state = mix64(seed);
    let mut next = || {
        state = mix64(state.wrapping_add(1));
        (state % (2 * BENCH_SPREAD as u64 + 1)) as i64 - BENCH_SPREAD
    };
    let mut ops = Vec::with_capacity(BENCH_CARVES);
    while ops.len() < BENCH_CARVES {
        let d = [next(), next(), next()];
        if d.iter().map(|v| v * v).sum::<i64>() <= BENCH_SPREAD * BENCH_SPREAD {
            // The origin is an input's, so any `i64` a save or a client wrote: saturated, a
            // centre out of the world's range is one the world refuses.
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

/// The point `origin + dir * t / 256`.
fn along(origin: Fixed3, dir: [i64; 3], t: i64) -> Fixed3 {
    Fixed3([0, 1, 2].map(|k| origin.0[k] + dir[k] * t / FIXED_ONE))
}

/// Deterministic non-zero ragged boundary seed for a surface dig hitting `voxel` on `tick`.
fn ragged_dig_seed(tick: u64, voxel: VoxelCoord) -> u32 {
    let mut h = mix64(tick ^ 0xD165_0194_0000_0001);
    for c in voxel.0 {
        h = mix64(h ^ u64::from(c as u32));
    }
    (h as u32).max(1)
}

/// `<verb> <cells>`, then `<material>:<voxels>` per material, ascending by material.
fn cells_line(verb: &str, cells: usize, counts: &[(MaterialId, u32)]) -> String {
    let mut line = format!("{verb} {cells}");
    for (m, n) in counts {
        line.push_str(&format!(" {m}:{n}"));
    }
    line
}

/// The line reporting an unsupported region: `region <cells>`, then `<material>:<voxels>` per
/// material, ascending by material.
pub fn region_line(region: &Region) -> String {
    cells_line("region", region.cells.len(), &region.counts)
}

/// The cell count and the per-material counts of a [`region_line`]; `None` for any other
/// line.
pub fn parse_region_line(line: &str) -> Option<(usize, Vec<(MaterialId, u32)>)> {
    parse_cells_line("region ", line)
}

/// The line reporting a region that cannot fall: [`region_line`]'s grammar with the verb
/// `wedged`.
pub fn wedged_line(cells: usize, counts: &[(MaterialId, u32)]) -> String {
    cells_line("wedged", cells, counts)
}

/// The cell count and the per-material counts of a [`wedged_line`]; `None` for any other
/// line.
pub fn parse_wedged_line(line: &str) -> Option<(usize, Vec<(MaterialId, u32)>)> {
    parse_cells_line("wedged ", line)
}

fn parse_cells_line(prefix: &str, line: &str) -> Option<(usize, Vec<(MaterialId, u32)>)> {
    let mut words = line.strip_prefix(prefix)?.split(' ');
    let cells = words.next()?.parse().ok()?;
    let counts = words
        .map(|w| {
            let (m, n) = w.split_once(':')?;
            Some((m.parse().ok()?, n.parse().ok()?))
        })
        .collect::<Option<_>>()?;
    Some((cells, counts))
}

/// The line after a falling region's last drop.
pub fn landed_line(ticks: u32, fell: i32) -> String {
    format!("landed after {ticks} ticks, fell {fell} voxels")
}

/// The line after a [`DigInput::Crumble`].
pub fn crumble_line(crumble: bool) -> &'static str {
    if crumble {
        "collapse: remove unsupported regions with rubble"
    } else {
        "collapse: detach unsupported regions as rigid bodies"
    }
}

/// The line that ends a refused fall: `drop refused: <error>, after N ticks, fell M voxels`.
pub fn refused_line(error: &impl std::fmt::Display, ticks: u32, fell: i32) -> String {
    format!("drop refused: {error}, after {ticks} ticks, fell {fell} voxels")
}

/// The refusal text for a host that answered an op of kind `want` with `got`, another
/// kind's result: `the host answered a drop with a pile result`.
fn not_the_result(want: &str, got: &OpResult) -> String {
    let kind = match got {
        OpResult::Edit(_) => "an edit",
        OpResult::Drop(_) => "a drop",
        OpResult::Remove(_) => "a remove",
        OpResult::Pile(_) => "a pile",
        OpResult::SpawnBody(_) => "a body spawn",
        OpResult::Detach(_) => "a detach",
        OpResult::BodyStep(_) => "a body step",
        OpResult::Settle(_) => "a settle",
        OpResult::CarveBody(_) => "a body carve",
    };
    format!("the host answered a {want} with {kind} result")
}

/// The key a stuck region is remembered by: `mix64` folded over its cells and counts. A dig
/// that changes the region's voxels changes its counts, and so its key.
fn stuck_key(cells: &[CellCoord], counts: &[(MaterialId, u32)]) -> u64 {
    let mut k = 0u64;
    let mut add = |v: u64| k = mix64(k ^ v);
    add(cells.len() as u64);
    for c in cells {
        for v in c.0 {
            add(u64::from(v as u32));
        }
    }
    add(counts.len() as u64);
    for &(m, n) in counts {
        add(u64::from(m));
        add(u64::from(n));
    }
    k
}

/// The fly-through's logic: each input is one [`DigInput`]; undecodable inputs are ignored.
/// Its state is the collapse mode, live body count and remembered refused regions, a function
/// of its inputs and the world's answers, so re-simulation needs only the inputs and the
/// submitted ops.
#[derive(Clone, Debug, Default)]
pub struct DigLogic {
    /// Remove unsupported regions with rubble instead of detaching them as rigid bodies.
    crumble: bool,
    /// Keys ([`stuck_key`]) of the regions whose detach was refused, oldest first, at most
    /// [`STUCK_MAX`].
    stuck: VecDeque<u64>,
    /// Live rigid bodies currently managed by the host's `Dynamics` handler (`Prop` + `Debris`).
    bodies_live: u32,
    /// Whether the next tick should advance rigid bodies via `Op::BodyStep`. Cleared once all
    /// bodies sleep and set again on any body spawn, detach, or world edit while bodies exist.
    step_needed: bool,
    /// Optional hydrostatic sea-level cap `(sea_z, water)` for beach digs (Plan 0183 Phase 3).
    sea_level: Option<(i32, MaterialId)>,
    /// The ops this tick has asked of the host so far: the next `op` event's index.
    ops: u32,
}

impl DigLogic {
    /// Creates [`DigLogic`] pre-configured to flood carved air at `voxel.z <= z` with `water`.
    pub fn with_sea_level(z: i32, water: MaterialId) -> Self {
        Self {
            sea_level: (water != svet_world::AIR).then_some((z, water)),
            ..Self::default()
        }
    }

    /// Floods any carved `AIR` remaining at `voxel.z <= sea_z` inside `aabb` with `water`
    /// when [`Self::sea_level`] is active (covering inland water-table pits that did not touch
    /// an adjacent resident `LIQUID` column during `Mode::Carve`).
    fn flood_sea_level(
        &mut self,
        host: &mut dyn Host,
        aabb: Option<(VoxelCoord, VoxelCoord)>,
        lines: &mut Vec<String>,
    ) {
        let Some((sea_z, water)) = self.sea_level else {
            return;
        };
        let Some((lo, hi)) = aabb else {
            return;
        };
        if lo.0[2] > sea_z {
            return;
        }
        let top_z = hi.0[2].min(sea_z);
        let below_hi = VoxelCoord([hi.0[0], hi.0[1], top_z]);
        let has_air = host
            .count_in_box(lo, below_hi)
            .iter()
            .any(|&(m, n)| m == svet_world::AIR && n > 0);
        if !has_air {
            return;
        }
        let min_fp = Fixed3(lo.0.map(|c| i64::from(c) * FIXED_ONE));
        let max_fp = Fixed3([
            (i64::from(hi.0[0]) + 1) * FIXED_ONE,
            (i64::from(hi.0[1]) + 1) * FIXED_ONE,
            (i64::from(top_z) + 1) * FIXED_ONE,
        ]);
        let _ = host.apply(Op::Edit(EditOp::box_(
            min_fp,
            max_fp,
            Mode::Replace {
                from: svet_world::AIR,
                to: water,
            },
        )));
        self.announce(OpVerb::Filled, lines);
    }
    /// Announces the op just asked of the host: the event `op <index> <verb>`, the tick's next
    /// index.
    fn announce(&mut self, verb: OpVerb, lines: &mut Vec<String>) {
        lines.push(
            DigEvent::Op {
                index: self.ops,
                verb,
            }
            .encode(),
        );
        self.ops += 1;
    }

    /// Advances active rigid bodies by one fixed-point physics tick and settles any sleeping
    /// `Debris` bodies evicted from the 128-body LRU ring (ADR-0127).
    fn step_bodies(&mut self, host: &mut dyn Host, lines: &mut Vec<String>) {
        if !self.step_needed || self.bodies_live == 0 {
            return;
        }
        let r = host.apply(Op::BodyStep { ticks: 1 });
        self.announce(OpVerb::Stepped, lines);
        let step = match r {
            Ok(OpResult::BodyStep(s)) => s,
            Ok(other) => {
                lines.push(format!(
                    "body step refused: {}",
                    not_the_result("body step", &other)
                ));
                self.step_needed = false;
                return;
            }
            Err(e) => {
                lines.push(format!("body step refused: {e}"));
                self.step_needed = false;
                return;
            }
        };
        for body_id in step.pending_settle {
            let sr = host.apply(Op::Settle { body_id });
            self.announce(OpVerb::Settled, lines);
            match sr {
                Ok(OpResult::Settle(_)) => {
                    self.bodies_live = self.bodies_live.saturating_sub(1);
                }
                Ok(other) => lines.push(format!(
                    "settle refused: {}",
                    not_the_result("settle", &other)
                )),
                Err(e) => lines.push(format!("settle refused: {e}")),
            }
        }
        // Cascading secondary collapse when a heavy falling body crushed static terrain voxels
        // (`TickHost::apply_seq` already updated `CoarseGrid` from `BodyStepResult::edit_result`;
        // ADR-0139).
        if step.aabb.is_some() {
            self.collapse(host, step.aabb, lines);
        }
        if step.active_bodies == 0 && step.aabb.is_none() {
            self.step_needed = false;
        }
    }

    /// Remembers `region` as stuck, forgetting the oldest past [`STUCK_MAX`].
    fn remember_region(&mut self, cells: &[CellCoord], counts: &[(MaterialId, u32)]) {
        self.stuck.push_back(stuck_key(cells, counts));
        if self.stuck.len() > STUCK_MAX {
            self.stuck.pop_front();
        }
    }

    /// Emits `Op::Remove` in chunks of at most [`WorldLimits::DEFAULT.region_cells_max`] (`4096`)
    /// cells so mega-structure fallbacks never exceed `World::remove_region`'s per-op cell cap.
    /// Appends removed chunks with non-empty `aabb` to `sweep_seeds` so upper fringes/parapets
    /// above a removed tower are checked in the same collapse cascade.
    fn emit_chunked_remove(
        &mut self,
        host: &mut dyn Host,
        cells: &[CellCoord],
        lines: &mut Vec<String>,
        sweep_seeds: &mut Vec<CellCoord>,
    ) {
        let max_cells = WorldLimits::DEFAULT.region_cells_max as usize;
        for chunk in cells.chunks(max_cells) {
            let r = host.apply(Op::Remove {
                cells: chunk.to_vec(),
                rubble: RUBBLE,
                fraction: RUBBLE_FRACTION,
                max_depth: RUBBLE_DEPTH,
            });
            self.announce(OpVerb::Removed, lines);
            if !self.crumble
                && let Ok(OpResult::Remove(rem)) = r
                && rem.aabb.is_some()
            {
                sweep_seeds.extend_from_slice(chunk);
            }
        }
    }

    /// Detaches `cells` as one intact rigid body (up to [`MAX_DETACH_CELLS`] /
    /// [`MAX_PART_CELL_SPAN`], or hinge-last bounded sub-bodies up to [`MAX_PARTITION_CELLS`] /
    /// [`MAX_PARTITION_BODIES`]), falling back to chunked `Op::Remove` in crumble mode or past
    /// the mega-structure cap (ADR-0139). Appends detached cells with non-empty `aabb` to
    /// `sweep_seeds` so `collapse` can sweep any residual `< 64`-voxel fringe, floating island,
    /// or newly cantilevered upper parapet in the same tick.
    #[allow(
        clippy::too_many_arguments,
        reason = "helper coordinates region cells, counts, hinge boundary, kind, broadcast and sweep seeds"
    )]
    fn detach_or_remove(
        &mut self,
        host: &mut dyn Host,
        cells: Vec<CellCoord>,
        counts: &[(MaterialId, u32)],
        hinge_cells: &[CellCoord],
        kind: u8,
        lines: &mut Vec<String>,
        sweep_seeds: &mut Vec<CellCoord>,
    ) {
        if self.crumble || cells.len() > MAX_PARTITION_CELLS {
            self.emit_chunked_remove(host, &cells, lines, sweep_seeds);
            return;
        }
        let parts = partition_detach_cells(&cells, hinge_cells);
        if parts.len() > MAX_PARTITION_BODIES {
            self.emit_chunked_remove(host, &cells, lines, sweep_seeds);
            return;
        }
        let mut any_refused = false;
        for part in parts {
            let r = host.apply(Op::Detach {
                cells: part.clone(),
                kind,
            });
            self.announce(OpVerb::Detached, lines);
            match r {
                Ok(OpResult::Detach(d)) => {
                    if d.body_id != 0 {
                        self.bodies_live = self.bodies_live.saturating_add(1);
                        self.step_needed = true;
                        if d.aabb.is_some() {
                            sweep_seeds.extend(part);
                        }
                    }
                }
                Ok(other) => {
                    lines.push(format!(
                        "detach refused: {}",
                        not_the_result("detach", &other)
                    ));
                    any_refused = true;
                }
                Err(e) => {
                    lines.push(format!("detach refused: {e}"));
                    any_refused = true;
                }
            }
        }
        if any_refused && !counts.is_empty() {
            self.remember_region(&cells, counts);
        }
    }

    /// Returns the outer boundary cells of a sorted, deduplicated cell set (cells that have at
    /// least one 6-neighbor outside `cells`), avoiding wasted sweeps over interior cleared cells
    /// of a large detached tower.
    fn boundary_cells(cells: &[CellCoord]) -> Vec<CellCoord> {
        const DIRS: [[i32; 3]; 6] = [
            [-1, 0, 0],
            [1, 0, 0],
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
        ];
        cells
            .iter()
            .copied()
            .filter(|&c| {
                DIRS.iter().any(|&[dx, dy, dz]| {
                    let nb = CellCoord([
                        c.0[0].saturating_add(dx),
                        c.0[1].saturating_add(dy),
                        c.0[2].saturating_add(dz),
                    ]);
                    cells.binary_search(&nb).is_err()
                })
            })
            .collect()
    }

    /// After a dig or terrain crush that changed the voxels in `aabb`: detaches newly
    /// unsupported regions (`Host::unsupported`), checks edit-triggered structural cantilevers
    /// and voxel hinges (`Host::overstressed`), snaps each overloaded seam and detaches its
    /// region, then runs a same-tick `Host::unsupported` + `Host::overstressed` sweep across the
    /// detached cells' outer boundary so `0` floating leaf/filigree fringe, `< 64`-voxel
    /// islands, or cantilevered upper tower parapets remain (ADR-0139, ADR-0144).
    fn collapse(
        &mut self,
        host: &mut dyn Host,
        aabb: Option<(VoxelCoord, VoxelCoord)>,
        lines: &mut Vec<String>,
    ) {
        let changed = cells_in(aabb);
        if changed.is_empty() {
            return;
        }
        let mut sweep_seeds: Vec<CellCoord> = Vec::new();
        for region in host.unsupported(&changed) {
            if self
                .stuck
                .contains(&stuck_key(&region.cells, &region.counts))
            {
                continue;
            }
            lines.push(region_line(&region));
            self.detach_or_remove(
                host,
                region.cells,
                &region.counts,
                &changed,
                1,
                lines,
                &mut sweep_seeds,
            );
        }
        if self.crumble {
            return;
        }
        for failure in host.overstressed(&changed) {
            let seam_res = host.apply(Op::Edit(failure.seam));
            self.announce(OpVerb::Carved, lines);
            if let Ok(sr) = seam_res {
                let seam_cells = cells_in(sr.aabb());
                let hinge = if seam_cells.is_empty() {
                    &changed
                } else {
                    &seam_cells
                };
                let kind = u8::from(!failure.wood_prop);
                self.detach_or_remove(
                    host,
                    failure.cells,
                    &[],
                    hinge,
                    kind,
                    lines,
                    &mut sweep_seeds,
                );
            }
        }
        if !sweep_seeds.is_empty() {
            sweep_seeds.sort_unstable();
            sweep_seeds.dedup();
            let boundary = Self::boundary_cells(&sweep_seeds);
            if !boundary.is_empty() && boundary.len() <= MAX_PARTITION_CELLS {
                let mut secondary = Vec::new();
                for region in host.unsupported(&boundary) {
                    if self
                        .stuck
                        .contains(&stuck_key(&region.cells, &region.counts))
                    {
                        continue;
                    }
                    lines.push(region_line(&region));
                    self.detach_or_remove(
                        host,
                        region.cells,
                        &region.counts,
                        &boundary,
                        1,
                        lines,
                        &mut secondary,
                    );
                }
                let stress_seeds = if secondary.is_empty() {
                    boundary
                } else {
                    let mut merged = boundary;
                    merged.extend(secondary);
                    merged.sort_unstable();
                    merged.dedup();
                    Self::boundary_cells(&merged)
                };
                if !stress_seeds.is_empty() && stress_seeds.len() <= MAX_PARTITION_CELLS {
                    let mut ignored = Vec::new();
                    for failure in host.overstressed(&stress_seeds) {
                        let seam_res = host.apply(Op::Edit(failure.seam));
                        self.announce(OpVerb::Carved, lines);
                        if let Ok(sr) = seam_res {
                            let seam_cells = cells_in(sr.aabb());
                            let hinge = if seam_cells.is_empty() {
                                &stress_seeds
                            } else {
                                &seam_cells
                            };
                            let kind = u8::from(!failure.wood_prop);
                            self.detach_or_remove(
                                host,
                                failure.cells,
                                &[],
                                hinge,
                                kind,
                                lines,
                                &mut ignored,
                            );
                        }
                    }
                }
            }
        }
    }
    /// Unified world-vs-body digging: compares `Host::raycast` against `Host::raycast_body`
    /// and applies `Op::CarveBody` when an off-grid rigid body is closer than terrain, or
    /// `Op::Edit(Carve)` + collapse otherwise (ADR-0137).
    fn handle_dig(
        &mut self,
        host: &mut dyn Host,
        tick: u64,
        origin: Fixed3,
        dir: [i64; 3],
        radius: i64,
        lines: &mut Vec<String>,
    ) {
        let world_hit = host.raycast(origin, dir, REACH);
        let body_hit = host.raycast_body(origin, dir, REACH);
        let hit_body_first = match (world_hit, body_hit) {
            (Some(wh), Some(bh)) => bh.t_fixed <= wh.t,
            (None, Some(_)) => true,
            _ => false,
        };
        if hit_body_first && let Some(bh) = body_hit {
            let start = along(origin, dir, bh.t_fixed);
            let end = along(origin, dir, (bh.t_fixed + radius).min(REACH));
            let shape = Shape::Capsule {
                a: start,
                b: end,
                r: radius,
            };
            let ragged_seed = if radius >= 3 * FIXED_ONE {
                ragged_dig_seed(tick, VoxelCoord(bh.local_voxel))
            } else {
                0
            };
            let r = host.apply(Op::CarveBody {
                body_id: bh.body_id,
                shape,
                ragged_seed,
            });
            self.announce(OpVerb::CarvedBody, lines);
            if let Ok(OpResult::CarveBody(cb)) = r {
                if !cb.survived {
                    self.bodies_live = self.bodies_live.saturating_sub(1);
                }
                self.bodies_live = self.bodies_live.saturating_add(cb.spawned.len() as u32);
                self.step_needed = true;
            }
            return;
        }
        let t = world_hit.map_or(REACH, |h| h.t);
        let end = along(origin, dir, t);
        let mut op = EditOp::capsule(origin, end, radius, Mode::Carve);
        if let Some(h) = world_hit
            && h.t > 0
            && radius >= 3 * FIXED_ONE
        {
            op = op.with_ragged(ragged_dig_seed(tick, h.voxel));
        }
        let r = host.apply(Op::Edit(op));
        self.announce(OpVerb::Carved, lines);
        if let Ok(r) = r {
            let aabb = r.aabb();
            self.flood_sea_level(host, aabb, lines);
            if self.bodies_live > 0 {
                self.step_needed = true;
            }
            self.collapse(host, aabb, lines);
        }
    }
}

impl Logic for DigLogic {
    fn init(&mut self, _host: &mut dyn Host, _seed: u64) {
        *self = Self::default();
    }

    fn tick(&mut self, host: &mut dyn Host, tick: u64, inputs: &[ClientInput]) -> TickOutput {
        let mut lines: Vec<String> = Vec::new();
        self.ops = 0;
        self.step_bodies(host, &mut lines);
        for input in inputs {
            match DigInput::decode(&input.bytes) {
                Ok(DigInput::Dig {
                    origin,
                    dir,
                    radius,
                }) => {
                    self.handle_dig(host, tick, origin, dir, radius, &mut lines);
                }
                Ok(DigInput::Fill {
                    origin,
                    dir,
                    radius,
                    material,
                }) => match host.raycast(origin, dir, REACH) {
                    Some(hit) => {
                        let at = along(origin, dir, hit.t);
                        let _ =
                            host.apply(Op::Edit(EditOp::sphere(at, radius, Mode::Fill(material))));
                        self.announce(OpVerb::Filled, &mut lines);
                        if self.bodies_live > 0 {
                            self.step_needed = true;
                        }
                    }
                    None => lines.push("filled: no surface within 10 m".to_owned()),
                },
                Ok(DigInput::Bench { origin, seed }) => {
                    for op in bench_ops(origin, seed) {
                        let r = host.apply(Op::Edit(op));
                        self.announce(OpVerb::Bench, &mut lines);
                        if let Ok(r) = r {
                            self.flood_sea_level(host, r.aabb(), &mut lines);
                        }
                    }
                    if self.bodies_live > 0 {
                        self.step_needed = true;
                    }
                }
                Ok(DigInput::Stamp {
                    origin,
                    dir,
                    prefab,
                }) => match host.raycast(origin, dir, REACH) {
                    Some(hit) => {
                        let _ = host.apply(Op::Stamp {
                            prefab,
                            origin: hit.voxel,
                            rot: Rot::IDENTITY,
                            policy: svet_world::StampPolicy::Overwrite,
                            region: None,
                        });
                        self.announce(OpVerb::Stamped, &mut lines);
                        if self.bodies_live > 0 {
                            self.step_needed = true;
                        }
                    }
                    None => lines.push("stamped: no surface within 10 m".to_owned()),
                },
                Ok(DigInput::Crumble) => {
                    self.crumble = !self.crumble;
                    lines.push(crumble_line(self.crumble).to_owned());
                }
                Ok(DigInput::DropProp {
                    origin,
                    dir,
                    prefab,
                    rot_q30,
                    lin_vel,
                    ang_vel,
                }) => {
                    let t = host
                        .raycast(origin, dir, PROP_DROP_REACH)
                        .map_or(PROP_DROP_DEFAULT, |h| {
                            (h.t - PROP_DROP_BACKOFF).max(PROP_DROP_MIN)
                        });
                    let pos = along(origin, dir, t);
                    let r = host.apply(Op::SpawnBody {
                        prefab,
                        kind: 0,
                        pos,
                        rot_q30,
                        lin_vel,
                        ang_vel,
                    });
                    self.announce(OpVerb::Spawned, &mut lines);
                    match r {
                        Ok(OpResult::SpawnBody(_)) => {
                            self.bodies_live = self.bodies_live.saturating_add(1);
                            self.step_needed = true;
                        }
                        Ok(other) => lines.push(format!(
                            "spawn refused: {}",
                            not_the_result("body spawn", &other)
                        )),
                        Err(e) => lines.push(format!("spawn refused: {e}")),
                    }
                }
                Ok(DigInput::SeaLevel { z, water }) => {
                    self.sea_level = (water != svet_world::AIR).then_some((z, water));
                }
                Err(_) => {}
            }
        }
        TickOutput {
            broadcast: lines.join("\n").into_bytes(),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(feature = "component")]
svet_script_wasm::export_logic!(DigLogic);
