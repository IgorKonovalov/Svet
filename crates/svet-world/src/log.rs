//! The op log, the input log and the log file: the world's history as bytes (ADR-0007).
//!
//! An op entry is `tick: u64`, `seq: u32`, then the op as `wire` encodes it. The collapse
//! kinds' entries, for `n` cells:
//!
//! | kind | op                                | entry bytes |
//! |------|-----------------------------------|-------------|
//! | 3    | drop (yield threshold 0)          | `21 + 12n`  |
//! | 4    | remove with rubble                | `31 + 12n`  |
//! | 5    | drop through a yield threshold    | `23 + 12n`  |
//! | 6    | rubble pile                       | `27 + 12n`  |
//!
//! A build that predates kinds 5 and 6 refuses an entry of either with
//! [`WireError::UnknownKind`] at that entry, not at the header. A boundary entry
//! is `tick: u64`, `seq: u32`, then the kind [`KIND_BOUNDARY`]: 13 bytes. An input entry
//! is `tick: u64`, `client: u32`, `len: u16`, then `len` opaque bytes. A log encodes as its
//! entries back to back with no count; the log file's header carries the counts.
//!
//! A log file is a header, then the op entries, then the input entries. The header is 60
//! fixed bytes, then (from format 2) the prefab table:
//!
//! | bytes | field                                   |
//! |-------|-----------------------------------------|
//! | 4     | magic `VXEL`                            |
//! | 4     | format `u32`, [`LOG_FORMAT`]            |
//! | 8     | seed `u64`                              |
//! | 4     | source version `u32`                    |
//! | 24    | extent min then max, 6 × `i32`          |
//! | 8     | op log entry count `u64`, boundaries in |
//! | 8     | input entry count `u64`                 |
//! | 4     | prefab count `u32` (format 2)           |
//! | ...   | per prefab: id `u64`, then its bytes as [`Prefab::encode`] writes them |
//!
//! The table holds the prefabs the log's stamps name (ADR-0014); decoding re-hashes each one
//! and refuses a file whose content does not hash to its id. A format-1 file has no table. A
//! format-2 file holds each prefab dense (size, voxels, mask; [`Prefab::decode_dense`]), a
//! format-3 file as bricks ([`Prefab::encode`], ADR-0066); the ids are the same.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::sync::Arc;

use crate::coarse::CellCoord;
use crate::collapse::{DropResult, PileResult, RemoveResult};
use crate::coords::{ChunkCoord, ChunkExtent, VoxelCoord};
use crate::edit::{EditError, EditOp, EditResult};
use crate::fixed::Fixed3;
use crate::limits::Field;
use crate::material::{MAX_MATERIALS, Material, MaterialId};
use crate::prefab::{Prefab, PrefabRegistry, Rot};
use crate::shape::Shape;
use crate::stamp::StampPolicy;
use crate::store::World;
use crate::wire::{KIND_BOUNDARY, Reader, WireError, Writer, decode_op, encode_op};
use crate::writer::WorldWriter;

/// Magic at the start of a log file.
pub const LOG_MAGIC: [u8; 4] = *b"VXEL";
/// The log file format this build writes. It also reads format 1 (no prefab table), format 2
/// (dense prefabs), format 3 (brick prefabs, no appended material rows), format 4 (appended
/// material rows without the physics/metallic/constitutive tails), format 5 (with physics tail,
/// without `metallic` or `tensile_strength`), and format 6 (with `metallic`, without integer
/// `hardness` or `tensile_strength`). Format 7 stores integer `Material::hardness` (`u16`) and
/// splits `compressive_strength` and `tensile_strength` on every appended material row
/// (ADR-0125, ADR-0127, ADR-0128, ADR-0144).
pub const LOG_FORMAT: u32 = 7;
/// Bytes in a log file header's fixed part; from format 2 the prefab table follows it.
pub const LOG_HEADER_BYTES: usize = 60;

/// One change to the world, as logged and announced.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// A shape edit ([`WorldWriter::apply`](crate::WorldWriter::apply)).
    Edit(EditOp),
    /// The prefab with content id `prefab`, turned by `rot`, its minimum corner at `origin`,
    /// written under `policy` within optional rotated-local inclusive box `region`
    /// ([`WorldWriter::stamp_with`](crate::WorldWriter::stamp_with), ADR-0067). Wire kind 2
    /// when `policy == StampPolicy::Overwrite` and `region.is_none()`, kind 11 otherwise.
    Stamp {
        /// The prefab's content id.
        prefab: u64,
        /// The turned prefab's minimum corner.
        origin: VoxelCoord,
        /// The rotation applied to the prefab.
        rot: Rot,
        /// How masked prefab voxels interact with existing world voxels.
        policy: StampPolicy,
        /// Optional inclusive voxel box `(min, max)` in the prefab's rotated local frame.
        region: Option<([i32; 3], [i32; 3])>,
    },
    /// A rigid drop of the cells' solid voxels by at most `max_drop`, through the voxels of
    /// cells holding fewer than `yield_below` solid voxels ([`WorldWriter::drop_region_through`](crate::WorldWriter::drop_region_through);
    /// `yield_below == 0` is [`WorldWriter::drop_region`](crate::WorldWriter::drop_region)). Wire kind 3 when `yield_below == 0`,
    /// kind 5 otherwise.
    Drop {
        /// The cells whose solid voxels drop.
        cells: Vec<CellCoord>,
        /// The most voxels the cells drop.
        max_drop: i32,
        /// Cells with fewer solid voxels than this yield; 0 yields none.
        yield_below: u16,
    },
    /// The cells' voxels carved, with `fraction` of them piled as `rubble` on the ground
    /// within `max_depth` below ([`WorldWriter::remove_region`](crate::WorldWriter::remove_region)).
    Remove {
        /// The cells carved.
        cells: Vec<CellCoord>,
        /// The rubble's material.
        rubble: MaterialId,
        /// The share of carved voxels piled, `(numerator, denominator)`.
        fraction: (u32, u32),
        /// How far below a column the ground is searched, in voxels.
        max_depth: i32,
    },
    /// `count` voxels of `rubble` spread over the cells' footprint columns, on the ground
    /// within `max_depth` below the top of each ([`WorldWriter::pile_rubble`](crate::WorldWriter::pile_rubble)). Wire kind 6.
    Pile {
        /// The cells whose footprint columns take the rubble.
        cells: Vec<CellCoord>,
        /// The rubble's material.
        rubble: MaterialId,
        /// Rubble voxels to place.
        count: u32,
        /// How far below a column's top the ground is searched, in voxels.
        max_depth: i32,
    },
    /// Spawns a rigid body from registered `prefab` at world COM `pos` and `Q30` quaternion
    /// `rot_q30` with initial velocities (`kind`: `0 = Prop`, `1 = Debris`). Wire kind 7.
    SpawnBody {
        /// Prefab content id resolved in the [`PrefabRegistry`].
        prefab: u64,
        /// Lifecycle tag (`0 = Prop`, `1 = Debris`).
        kind: u8,
        /// World-space center of mass in `1/256` voxel.
        pos: Fixed3,
        /// Initial orientation quaternion in `Q30` (`[w, x, y, z]`).
        rot_q30: [i32; 4],
        /// Initial linear velocity in `1/256` voxel per tick.
        lin_vel: Fixed3,
        /// Initial angular velocity in `Q16` radians per tick.
        ang_vel: [i32; 3],
    },
    /// Carves the detachable solid voxels of `cells` out of the world and spawns them as one
    /// rigid body (`kind`: `0 = Prop`, `1 = Debris`). Wire kind 8.
    Detach {
        /// The coarse cells whose solid voxels detach into a rigid body.
        cells: Vec<CellCoord>,
        /// Lifecycle tag (`0 = Prop`, `1 = Debris`).
        kind: u8,
    },
    /// Advances rigid-body dynamics by `ticks` fixed-point ticks (`>= 1`). Wire kind 9.
    BodyStep {
        /// Number of physics ticks to step (`>= 1`).
        ticks: u16,
    },
    /// Bakes rigid body `body_id` back into the world clipped to air (ADR-0069) and removes it
    /// from the body pool. Wire kind 10.
    Settle {
        /// Identifier of the body to settle.
        body_id: u32,
    },
    /// Carves solid voxels of rigid body `body_id` matching world-space `shape`, splitting
    /// disconnected `> 4`-voxel components into child bodies and routing `1..=4`-voxel crumbs to
    /// client-side rubble bursts (ADR-0137). Wire kind 13.
    CarveBody {
        /// Identifier of the target rigid body.
        body_id: u32,
        /// World-space carve shape (evaluated against posed body voxel centres).
        shape: Shape,
        /// `0` = smooth shape, `> 0` = deterministic staggered boundary teeth.
        ragged_seed: u32,
    },
}

/// Closest hit of a ray against an off-grid rigid body (ADR-0137).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyHit {
    /// Identifier of the struck rigid body.
    pub body_id: u32,
    /// Ray parameter `t` in `1/256` units along `origin + dir * t / 256` where the ray enters
    /// the body (`0 <= t_fixed <= max`, directly comparable to [`crate::Hit::t`]).
    pub t_fixed: i64,
    /// Struck voxel coordinate inside the body's local prefab frame.
    pub local_voxel: [i32; 3],
    /// Outward world-space surface normal at the struck voxel face, in `Q30` (`2^30 = 1`).
    pub normal: [i64; 3],
    /// Material of the struck solid voxel.
    pub material: MaterialId,
}

/// Pluggable deterministic rigid-body dynamics handler (ADR-0127), implemented by
/// `svet-physics::BodyWorld`.
pub trait Dynamics: Send {
    /// Notifies dynamics that a voxel edit/stamp/collapse changed `aabb`, waking any resting
    /// bodies whose bounds touch it.
    fn on_world_edit(&mut self, aabb: (VoxelCoord, VoxelCoord));

    /// Applies [`Op::SpawnBody`].
    fn spawn_body(
        &mut self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError>;

    /// Applies [`Op::Detach`].
    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        kind: u8,
    ) -> Result<DetachResult, EditError>;

    /// Applies [`Op::BodyStep`].
    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        ticks: u16,
    ) -> Result<BodyStepResult, EditError>;

    /// Applies [`Op::Settle`].
    fn settle(&mut self, writer: &mut WorldWriter, body_id: u32)
    -> Result<SettleResult, EditError>;

    /// Applies [`Op::CarveBody`] (ADR-0137).
    fn carve_body(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
        shape: Shape,
        ragged_seed: u32,
    ) -> Result<CarveBodyResult, EditError>;

    /// Raycasts all off-grid rigid bodies along `origin + dir * t / 256`, `0 <= t <= max`,
    /// returning the closest [`BodyHit`] and the deterministic integer step count (ADR-0137).
    fn raycast_body(&self, _origin: Fixed3, _dir: [i64; 3], _max: i64) -> (Option<BodyHit>, u64) {
        (None, 0)
    }
}

impl Op {
    /// Applies the op through `writer`, resolving a stamp's prefab in `prefabs`; a stamp of an
    /// id not there is refused with [`EditError::UnknownPrefab`] and changes nothing. Physics
    /// ops require [`Op::apply_with_dynamics`] and return [`EditError::NoDynamics`] here.
    pub fn apply(
        &self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
    ) -> Result<OpResult, EditError> {
        self.apply_with_dynamics(writer, prefabs, None)
    }

    /// Applies the op through `writer`, delegating rigid-body ops (`SpawnBody`, `Detach`,
    /// `BodyStep`, `Settle`) to `dynamics` and waking resting bodies on world edits.
    pub fn apply_with_dynamics<'d>(
        &self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        dynamics: Option<&mut (dyn Dynamics + 'd)>,
    ) -> Result<OpResult, EditError> {
        match self {
            Self::SpawnBody {
                prefab,
                kind,
                pos,
                rot_q30,
                lin_vel,
                ang_vel,
            } => {
                let dyn_h = dynamics.ok_or(EditError::NoDynamics)?;
                dyn_h
                    .spawn_body(
                        writer,
                        prefabs,
                        *prefab,
                        *kind,
                        (*pos, *rot_q30),
                        (*lin_vel, *ang_vel),
                    )
                    .map(OpResult::SpawnBody)
            }
            Self::Detach { cells, kind } => {
                let dyn_h = dynamics.ok_or(EditError::NoDynamics)?;
                dyn_h.detach(writer, cells, *kind).map(OpResult::Detach)
            }
            Self::BodyStep { ticks } => {
                if *ticks > 64 {
                    return Err(EditError::OutOfRange { what: Field::Coord });
                }
                let dyn_h = dynamics.ok_or(EditError::NoDynamics)?;
                dyn_h.body_step(writer, *ticks).map(OpResult::BodyStep)
            }
            Self::Settle { body_id } => {
                let dyn_h = dynamics.ok_or(EditError::NoDynamics)?;
                dyn_h.settle(writer, *body_id).map(OpResult::Settle)
            }
            Self::CarveBody {
                body_id,
                shape,
                ragged_seed,
            } => {
                let dyn_h = dynamics.ok_or(EditError::NoDynamics)?;
                dyn_h
                    .carve_body(writer, *body_id, *shape, *ragged_seed)
                    .map(OpResult::CarveBody)
            }
            _ => {
                let res = self.apply_to(writer.world(), prefabs)?;
                if let (Some(aabb), Some(dyn_h)) = (res.aabb(), dynamics) {
                    dyn_h.on_world_edit(aabb);
                }
                Ok(res)
            }
        }
    }

    /// [`Op::apply`] on `world` itself, for the writer's own entry points.
    pub(crate) fn apply_to(
        &self,
        world: &World,
        prefabs: &PrefabRegistry,
    ) -> Result<OpResult, EditError> {
        match self {
            Self::Edit(e) => world.apply(e).map(OpResult::Edit),
            Self::Stamp {
                prefab,
                origin,
                rot,
                policy,
                region,
            } => {
                let p = prefabs
                    .get(*prefab)
                    .ok_or(EditError::UnknownPrefab(*prefab))?;
                world
                    .stamp_shared_with(p, *origin, *rot, *policy, *region)
                    .map(OpResult::Edit)
            }
            Self::Drop {
                cells,
                max_drop,
                yield_below,
            } => world
                .drop_region_through(cells, *max_drop, *yield_below)
                .map(OpResult::Drop),
            Self::Remove {
                cells,
                rubble,
                fraction,
                max_depth,
            } => world
                .remove_region(cells, *rubble, *fraction, *max_depth)
                .map(OpResult::Remove),
            Self::Pile {
                cells,
                rubble,
                count,
                max_depth,
            } => world
                .pile_rubble(cells, *rubble, *count, *max_depth)
                .map(OpResult::Pile),
            Self::SpawnBody { .. }
            | Self::Detach { .. }
            | Self::BodyStep { .. }
            | Self::Settle { .. }
            | Self::CarveBody { .. } => Err(EditError::NoDynamics),
        }
    }
}

/// What [`Op::SpawnBody`] spawned.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SpawnBodyResult {
    /// Assigned rigid-body identifier.
    pub body_id: u32,
    /// Solid voxels carried by the spawned body, ascending by material.
    pub voxels: Vec<(MaterialId, u32)>,
}

/// What [`Op::Detach`] detached from the world into a rigid body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DetachResult {
    /// Assigned rigid-body identifier (`0` when `cells` held no detachable solid voxels).
    pub body_id: u32,
    /// Voxels carved from the world and moved into the body, ascending by material.
    pub detached: Vec<(MaterialId, u32)>,
    /// Chunks touched by carving `cells`, ascending.
    pub touched: Vec<ChunkCoord>,
    /// Inclusive voxel bounds carved from the world; `None` when nothing detached.
    pub aabb: Option<(VoxelCoord, VoxelCoord)>,
}

/// What [`Op::BodyStep`] stepped.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BodyStepResult {
    /// Active (awake) bodies stepped on the final tick.
    pub active_bodies: u32,
    /// Active islands solved on the final tick.
    pub active_islands: u32,
    /// Contact points solved on the final tick.
    pub contacts_solved: u32,
    /// Deterministic hash of the dynamics world after stepping.
    pub state_hash: u64,
    /// Sleeping `Debris` ids queued for `Settle` by the LRU ring.
    pub pending_settle: Vec<u32>,
    /// Static world voxels smashed by high-momentum rigid-body impacts, ascending by material
    /// (ADR-0139).
    pub crushed: Vec<(MaterialId, u32)>,
    /// Chunks touched by world impact crushing, ascending.
    pub touched: Vec<ChunkCoord>,
    /// Inclusive voxel bounds modified by world impact crushing; `None` when nothing was crushed.
    pub aabb: Option<(VoxelCoord, VoxelCoord)>,
}

/// What [`Op::Settle`] wrote back into the world and its resampling accounting.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SettleResult {
    /// Settled rigid-body identifier.
    pub body_id: u32,
    /// Solid voxels written into world air, ascending by material.
    pub placed: Vec<(MaterialId, u32)>,
    /// Extra voxels gained by rotated resampling relative to the body's original count,
    /// ascending by material.
    pub gained: Vec<(MaterialId, u32)>,
    /// Body voxels clipped against solid voxels or lost to resampling relative to the body's
    /// original count, ascending by material.
    pub lost: Vec<(MaterialId, u32)>,
    /// Chunks touched by stamping the settled body, ascending.
    pub touched: Vec<ChunkCoord>,
    /// Inclusive voxel bounds written in the world; `None` when nothing was written.
    pub aabb: Option<(VoxelCoord, VoxelCoord)>,
}

/// What [`Op::CarveBody`] carved from a rigid body (ADR-0137).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CarveBodyResult {
    /// Target rigid-body identifier.
    pub body_id: u32,
    /// Solid voxels removed directly by the carve shape, ascending by material.
    pub removed: Vec<(MaterialId, u32)>,
    /// Child body identifiers spawned for disconnected `> 4`-voxel components, ascending.
    pub spawned: Vec<u32>,
    /// `false` when the target shrunk to `<= 4` solid voxels (routed to rubble) or emptied.
    pub survived: bool,
    /// Inclusive world-space voxel bounds affected by the carve.
    pub world_aabb: ([i32; 3], [i32; 3]),
}

/// What an applied op changed: an edit's or a stamp's [`EditResult`], a collapse op's result,
/// or a rigid-body physics op's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpResult {
    /// An edit's or a stamp's result.
    Edit(EditResult),
    /// A drop's result.
    Drop(DropResult),
    /// A remove's result.
    Remove(RemoveResult),
    /// A pile's result.
    Pile(PileResult),
    /// A rigid-body spawn result.
    SpawnBody(SpawnBodyResult),
    /// A rigid-body detach result.
    Detach(DetachResult),
    /// A rigid-body step result.
    BodyStep(BodyStepResult),
    /// A rigid-body settle result.
    Settle(SettleResult),
    /// A rigid-body carve result.
    CarveBody(CarveBodyResult),
}

impl OpResult {
    /// The result in the edit-result vocabulary (per-material counts, touched chunks,
    /// aabb), for [`crate::CoarseGrid::update`] and anything else that reads only those.
    pub fn edit_result(&self) -> EditResult {
        match self {
            Self::Edit(e) => e.clone(),
            Self::Drop(d) => d.edit_result(),
            Self::Remove(r) => r.edit_result(),
            Self::Pile(p) => p.edit_result(),
            Self::SpawnBody(_) | Self::CarveBody(_) => EditResult::default(),
            Self::BodyStep(b) => EditResult {
                changed_from: b.crushed.clone(),
                touched: b.touched.clone(),
                aabb: b.aabb,
                skipped: 0,
            },
            Self::Detach(d) => EditResult {
                changed_from: d.detached.clone(),
                touched: d.touched.clone(),
                aabb: d.aabb,
                skipped: 0,
            },
            Self::Settle(s) => {
                let total: u32 = s
                    .placed
                    .iter()
                    .map(|&(_, n)| n)
                    .fold(0u32, u32::saturating_add);
                EditResult {
                    changed_from: if total > 0 && s.aabb.is_some() {
                        vec![(crate::material::AIR, total)]
                    } else {
                        Vec::new()
                    },
                    touched: s.touched.clone(),
                    aabb: s.aabb,
                    skipped: 0,
                }
            }
        }
    }

    /// Inclusive bounds of the changed voxels; `None` when nothing changed.
    pub fn aabb(&self) -> Option<(VoxelCoord, VoxelCoord)> {
        match self {
            Self::Edit(e) => e.aabb,
            Self::Drop(d) => d.aabb,
            Self::Remove(r) => r.aabb,
            Self::Pile(p) => p.aabb,
            Self::SpawnBody(_) | Self::CarveBody(_) => None,
            Self::BodyStep(b) => b.aabb,
            Self::Detach(d) => d.aabb,
            Self::Settle(s) => s.aabb,
        }
    }

    /// The edit result of an edit or a stamp.
    pub fn as_edit(&self) -> Option<&EditResult> {
        match self {
            Self::Edit(e) => Some(e),
            _ => None,
        }
    }
}

impl From<EditResult> for OpResult {
    fn from(r: EditResult) -> Self {
        Self::Edit(r)
    }
}

impl From<EditOp> for Op {
    fn from(e: EditOp) -> Self {
        Self::Edit(e)
    }
}

/// One op log entry: an applied op, or the boundary a server logs after the directly
/// submitted ops of a tick. A boundary's seq is the first one left to the logic in that tick;
/// re-simulation applies the tick's op entries below it before running the logic.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LogEntry {
    /// An applied op.
    Op {
        /// The tick the op applied in.
        tick: u64,
        /// The op's sequence number.
        seq: u32,
        /// The op.
        op: Op,
    },
    /// The end of a tick's directly submitted ops.
    Boundary {
        /// The tick.
        tick: u64,
        /// The first seq left to the logic in that tick.
        seq: u32,
    },
}

impl LogEntry {
    /// The entry's tick.
    pub fn tick(&self) -> u64 {
        match *self {
            Self::Op { tick, .. } | Self::Boundary { tick, .. } => tick,
        }
    }

    /// The entry's seq.
    pub fn seq(&self) -> u32 {
        match *self {
            Self::Op { seq, .. } | Self::Boundary { seq, .. } => seq,
        }
    }

    /// The op of an op entry; `None` for a boundary.
    pub fn op(&self) -> Option<&Op> {
        match self {
            Self::Op { op, .. } => Some(op),
            Self::Boundary { .. } => None,
        }
    }

    /// Appends the entry's bytes: tick, seq, then the op (whose first byte is its kind) or the
    /// boundary kind [`KIND_BOUNDARY`] alone.
    pub fn encode(&self, out: &mut Vec<u8>) {
        let mut w = Writer::new(out);
        w.u64(self.tick());
        w.u32(self.seq());
        match self {
            Self::Op { op, .. } => encode_op(out, op),
            Self::Boundary { .. } => w.u8(KIND_BOUNDARY),
        }
    }

    /// Reads one entry; a short read reports the entry's start offset.
    pub fn decode(r: &mut Reader<'_>) -> Result<Self, WireError> {
        r.begin();
        let tick = r.u64()?;
        let seq = r.u32()?;
        if r.peek_u8()? == KIND_BOUNDARY {
            r.u8()?;
            return Ok(Self::Boundary { tick, seq });
        }
        Ok(Self::Op {
            tick,
            seq,
            op: decode_op(r)?,
        })
    }
}

/// Applied ops and boundaries in ascending `seq`. Seqs may have gaps: a server assigns a seq
/// to every op it is asked to apply and logs only the ones that applied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpLog {
    entries: Vec<LogEntry>,
    /// Op entries among `entries`, boundaries excluded.
    ops: usize,
}

impl OpLog {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `op` at `tick` with the seq after the last entry's (0 for an empty log), and
    /// returns that seq. Panics when the last entry's seq is `u32::MAX` (a decoded log may
    /// end there): seqs never wrap, so the log is full.
    pub fn push(&mut self, tick: u64, op: impl Into<Op>) -> u32 {
        let seq = self.entries.last().map_or(0, |e| {
            e.seq()
                .checked_add(1)
                .expect("the op log's seqs are spent: the last entry's is u32::MAX")
        });
        self.record(tick, seq, op);
        seq
    }

    /// Appends an op entry with a seq the caller assigned. Panics when `seq` does not exceed
    /// the last entry's: the log's order is the order of truth and is never rewritten.
    pub fn record(&mut self, tick: u64, seq: u32, op: impl Into<Op>) {
        self.append(LogEntry::Op {
            tick,
            seq,
            op: op.into(),
        });
        self.ops += 1;
    }

    /// Appends a boundary with a seq the caller assigned; panics like [`OpLog::record`].
    pub fn record_boundary(&mut self, tick: u64, seq: u32) {
        self.append(LogEntry::Boundary { tick, seq });
    }

    fn append(&mut self, e: LogEntry) {
        if let Some(last) = self.entries.last() {
            assert!(
                e.seq() > last.seq(),
                "op log seqs ascend: {} after {}",
                e.seq(),
                last.seq()
            );
        }
        self.entries.push(e);
    }

    /// Every entry, boundaries included.
    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    /// Op entries, boundaries excluded.
    pub fn len(&self) -> usize {
        self.ops
    }

    /// True when the log holds no op entry (it may hold boundaries).
    pub fn is_empty(&self) -> bool {
        self.ops == 0
    }

    /// The entries' bytes, back to back.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for e in &self.entries {
            e.encode(&mut out);
        }
        out
    }

    /// The prefab ids the log's stamps and rigid-body spawns name, ascending.
    pub fn prefab_ids(&self) -> BTreeSet<u64> {
        self.entries
            .iter()
            .filter_map(|e| match e.op() {
                Some(Op::Stamp { prefab, .. } | Op::SpawnBody { prefab, .. }) => Some(*prefab),
                _ => None,
            })
            .collect()
    }

    /// Reads entries until the bytes end. Seqs must strictly ascend across ops and
    /// boundaries, as [`OpLog::record`] enforces; otherwise [`WireError::OutOfOrder`].
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(bytes);
        let mut log = Self::new();
        while !r.is_empty() {
            log.decode_entry(&mut r)?;
        }
        Ok(log)
    }

    fn decode_n(r: &mut Reader<'_>, n: u64) -> Result<Self, WireError> {
        let mut log = Self::new();
        for _ in 0..n {
            log.decode_entry(r)?;
        }
        Ok(log)
    }

    /// Decodes one entry and appends it, refusing a seq that does not exceed the last one.
    fn decode_entry(&mut self, r: &mut Reader<'_>) -> Result<(), WireError> {
        let at = r.pos();
        let e = LogEntry::decode(r)?;
        if self
            .entries
            .last()
            .is_some_and(|last| e.seq() <= last.seq())
        {
            return Err(WireError::OutOfOrder { at });
        }
        if e.op().is_some() {
            self.ops += 1;
        }
        self.entries.push(e);
        Ok(())
    }
}

/// One client input, opaque to the engine, and the tick it was consumed in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InputEntry {
    /// The tick the input was consumed in.
    pub tick: u64,
    /// The client that sent it.
    pub client: u32,
    /// The input, opaque to the engine.
    pub bytes: Vec<u8>,
}

impl InputEntry {
    /// Appends the entry's bytes. Panics when the payload exceeds `u16::MAX` bytes; the
    /// server's input message carries a `u16` length, so no consumed input can.
    pub fn encode(&self, out: &mut Vec<u8>) {
        let len = u16::try_from(self.bytes.len()).expect("input payloads fit u16");
        let mut w = Writer::new(out);
        w.u64(self.tick);
        w.u32(self.client);
        w.u16(len);
        w.bytes(&self.bytes);
    }

    /// Reads one entry; a short read, including a `len` past the end, reports the entry's
    /// start offset.
    pub fn decode(r: &mut Reader<'_>) -> Result<Self, WireError> {
        r.begin();
        let tick = r.u64()?;
        let client = r.u32()?;
        let len = r.u16()?;
        Ok(Self {
            tick,
            client,
            bytes: r.take(usize::from(len))?.to_vec(),
        })
    }
}

/// Consumed client inputs in the order the server consumed them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputLog {
    entries: Vec<InputEntry>,
}

impl InputLog {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an input consumed at `tick` from `client`. Panics when `bytes` exceeds
    /// `u16::MAX` bytes (see [`InputEntry::encode`]).
    pub fn push(&mut self, tick: u64, client: u32, bytes: Vec<u8>) {
        assert!(
            bytes.len() <= usize::from(u16::MAX),
            "input payloads fit u16"
        );
        self.entries.push(InputEntry {
            tick,
            client,
            bytes,
        });
    }

    /// The entries, in the order consumed.
    pub fn entries(&self) -> &[InputEntry] {
        &self.entries
    }

    /// Entries held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the log holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entries' bytes, back to back.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for e in &self.entries {
            e.encode(&mut out);
        }
        out
    }

    /// Reads entries until the bytes end.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(bytes);
        let mut entries = Vec::new();
        while !r.is_empty() {
            entries.push(InputEntry::decode(&mut r)?);
        }
        Ok(Self { entries })
    }

    fn decode_n(r: &mut Reader<'_>, n: u64) -> Result<Self, WireError> {
        let mut entries = Vec::new();
        for _ in 0..n {
            entries.push(InputEntry::decode(r)?);
        }
        Ok(Self { entries })
    }
}

/// A save: what to regenerate the world from, and the history to replay onto it.
#[derive(Clone, Debug, PartialEq)]
pub struct LogFile {
    /// The seed of the world source and of the logic.
    pub seed: u64,
    /// The world source's own version; a different source makes the log meaningless.
    pub source_version: u32,
    /// The world's chunk extent.
    pub extent: ChunkExtent,
    /// The applied ops and tick boundaries.
    pub ops: OpLog,
    /// The consumed client inputs.
    pub inputs: InputLog,
    /// The prefab table: the prefabs the op log's stamps name, so a replay resolves them
    /// without the application's assets ([`OpLog::prefab_ids`], [`PrefabRegistry::subset`]).
    pub prefabs: PrefabRegistry,
    /// Runtime material rows appended via
    /// [`WorldWriter::append_materials`](crate::WorldWriter::append_materials) in their assigned
    /// order, replayed before `ops` so stamped prefabs resolve identical `MaterialId`s
    /// (ADR-0125).
    pub materials: Vec<Material>,
}

impl LogFile {
    /// Bytes of the header: the fixed part, the prefab table and the appended material rows.
    pub fn header_len(&self) -> usize {
        LOG_HEADER_BYTES
            + 4
            + self
                .prefabs
                .iter()
                .map(|(_, p)| 8 + p.encoded_len())
                .sum::<usize>()
            + 4
            + self
                .materials
                .iter()
                .map(Material::encoded_len)
                .sum::<usize>()
    }

    /// The file's bytes: header, op entries, input entries.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.header_len());
        let mut w = Writer::new(&mut out);
        w.bytes(&LOG_MAGIC);
        w.u32(LOG_FORMAT);
        w.u64(self.seed);
        w.u32(self.source_version);
        w.i32x3(self.extent.min.0);
        w.i32x3(self.extent.max.0);
        // Every entry, boundaries included: the decoder reads this many.
        w.u64(self.ops.entries().len() as u64);
        w.u64(self.inputs.len() as u64);
        debug_assert_eq!(out.len(), LOG_HEADER_BYTES);
        let n = u32::try_from(self.prefabs.len()).expect("prefab table counts fit u32");
        Writer::new(&mut out).u32(n);
        for (id, p) in self.prefabs.iter() {
            Writer::new(&mut out).u64(id);
            p.encode(&mut out);
        }
        let nm = u32::try_from(self.materials.len()).expect("material table counts fit u32");
        Writer::new(&mut out).u32(nm);
        for m in &self.materials {
            m.encode(&mut out);
        }
        debug_assert_eq!(out.len(), self.header_len());
        for e in self.ops.entries() {
            e.encode(&mut out);
        }
        for e in self.inputs.entries() {
            e.encode(&mut out);
        }
        out
    }

    /// Reads a whole file's bytes, of format 1, 2, 3 or [`LOG_FORMAT`]. Bytes after the last
    /// counted entry are an error; a table entry whose content does not hash to its id is
    /// [`WireError::PrefabMismatch`].
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(bytes);
        if r.take(4)? != LOG_MAGIC {
            return Err(WireError::BadMagic);
        }
        let format = r.u32()?;
        if !(1..=LOG_FORMAT).contains(&format) {
            return Err(WireError::UnsupportedFormat(format));
        }
        let seed = r.u64()?;
        let source_version = r.u32()?;
        let extent = ChunkExtent::new(ChunkCoord(r.i32x3()?), ChunkCoord(r.i32x3()?));
        let n_ops = r.u64()?;
        let n_inputs = r.u64()?;
        let mut prefabs = PrefabRegistry::new();
        if format >= 2 {
            for _ in 0..r.u32()? {
                let id = r.u64()?;
                let p = if format == 2 {
                    Prefab::decode_dense(&mut r)?
                } else {
                    Prefab::decode(&mut r)?
                };
                if p.id() != id {
                    return Err(WireError::PrefabMismatch { id });
                }
                prefabs
                    .register(Arc::new(p))
                    .map_err(|e| WireError::PrefabMismatch { id: e.id })?;
            }
        }
        let mut materials = Vec::new();
        if format >= 4 {
            r.begin();
            let at = r.entry();
            let count = r.u32()? as usize;
            if count > MAX_MATERIALS {
                return Err(WireError::InvalidMaterial { at });
            }
            let min_row = if format >= 7 {
                Material::ENCODED_FIXED_BYTES
            } else if format >= 6 {
                Material::ENCODED_FIXED_BYTES_V6
            } else if format >= 5 {
                Material::ENCODED_FIXED_BYTES_V5
            } else {
                Material::ENCODED_FIXED_BYTES_V4
            };
            materials.reserve(count.min(r.remaining() / min_row));
            for _ in 0..count {
                materials.push(Material::decode_format(&mut r, format)?);
            }
        }
        let ops = OpLog::decode_n(&mut r, n_ops)?;
        let inputs = InputLog::decode_n(&mut r, n_inputs)?;
        if !r.is_empty() {
            return Err(WireError::Trailing { at: r.pos() });
        }
        Ok(Self {
            seed,
            source_version,
            extent,
            ops,
            inputs,
            prefabs,
            materials,
        })
    }

    /// Writes the file's bytes ([`LogFile::encode`]) to `w`.
    pub fn write_to(&self, w: &mut impl Write) -> std::io::Result<()> {
        w.write_all(&self.encode())
    }

    /// Reads the stream to its end and decodes it as one file.
    pub fn read_from(r: &mut impl Read) -> Result<Self, WireError> {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes)?;
        Self::decode(&bytes)
    }

    /// Appends `self.materials` (when non-empty) and replays this file's op log onto `writer`
    /// in ascending `seq` order using the file's embedded prefab table and optional [`Dynamics`]
    /// handler. If appending materials exceeds [`MAX_MATERIALS`], returns that error before
    /// applying any op.
    pub fn replay<'d>(
        &self,
        writer: &mut WorldWriter,
        mut dynamics: Option<&mut (dyn Dynamics + 'd)>,
    ) -> Vec<Result<OpResult, EditError>> {
        if !self.materials.is_empty()
            && let Err(e) = writer.append_materials(&self.materials)
        {
            return vec![Err(e)];
        }
        let mut entries: Vec<(u32, &Op)> = self
            .ops
            .entries()
            .iter()
            .filter_map(|e| e.op().map(|op| (e.seq(), op)))
            .collect();
        entries.sort_by_key(|(seq, _)| *seq);
        let mut results = Vec::with_capacity(entries.len());
        for (_, op) in entries {
            let dyn_ref = dynamics.as_deref_mut();
            results.push(op.apply_with_dynamics(writer, &self.prefabs, dyn_ref));
        }
        results
    }
}

impl World {
    /// The body of [`WorldWriter::replay`](crate::WorldWriter::replay).
    pub(crate) fn replay(
        &self,
        log: &OpLog,
        prefabs: &PrefabRegistry,
    ) -> Vec<Result<OpResult, EditError>> {
        let mut entries: Vec<(u32, &Op)> = log
            .entries()
            .iter()
            .filter_map(|e| e.op().map(|op| (e.seq(), op)))
            .collect();
        entries.sort_by_key(|(seq, _)| *seq);
        entries
            .iter()
            .map(|(_, op)| op.apply_to(self, prefabs))
            .collect()
    }
}
