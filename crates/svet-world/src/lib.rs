//! Voxel world: storage, materials, edit operations, spatial queries and streaming.
//!
//! This crate is headless and deterministic. It links no GPU API, reads no wall clock and
//! owns no unseeded randomness. The same edit operation applied to the same world produces
//! identical voxels and identical edit results on every platform (ADR-0001).
//!
//! Storage is a brick map (ADR-0002): `u16` voxels in 8³ bricks that are `Uniform` or `Full`
//! (a `Full` brick a packed occupancy mask, palette and bit planes, ADR-0012), 64³ chunks behind
//! per-chunk locks, edits applied in place in ascending chunk order.
//!
//! ```
//! use svet_world::*;
//!
//! let mut table = MaterialTable::new();
//! let rock = table.push(Material::named("rock"));
//! let world = World::generate(ChunkExtent::new([-1, -1, -1], [1, 1, 1]), &UniformSource(rock), &table);
//! // Every edit goes through the world's one writer; readers share `writer.world()`.
//! let (mut writer, _residency) = world.into_writer();
//! let r = writer.apply(&EditOp::sphere(center_of_voxel([0, 0, 0]), 2 * FIXED_ONE, Mode::Carve)).unwrap();
//! assert_eq!(r.changed_from, [(rock, 33)]);
//! ```
// A HashMap or HashSet iterates in a per-process random order; an iteration whose order
// reaches a result breaks determinism. Each allowed site sorts or folds order-free.
#![deny(clippy::iter_over_hash_type)]

/// The repository README, compiled as this crate's doctests: its `rust` fences build and run
/// against this API, so a renamed item or a changed edit count turns `cargo test --doc` red.
/// Fences that need more than this crate carry `ignore`.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
pub struct ReadmeDoctests;

mod brick;
mod census;
mod chunk;
mod clip;
mod coarse;
mod collapse;
mod coords;
pub mod curve;
pub mod decorate;
mod edit;
mod edit_rows;
pub mod fixed;
mod flood;
pub mod grow;
pub mod hash;
mod limits;
pub mod log;
mod material;
mod mips;
pub mod noise;
#[doc(hidden)]
pub mod packed;
pub mod persist;
pub mod plant;
pub mod prefab;
mod query;
mod raycast;
pub mod regions;
pub mod scatter;
pub mod shape;
mod source;
pub mod stamp;
mod store;
pub mod stream;
mod stress;
mod support;
mod tally;
mod walkable;
pub mod wire;
mod writer;

/// The storage layout (ADR-0002): bricks and chunks, the chunk store and its write guard, the
/// slot and in-brick index functions, the brick census, and the change feed's types
/// (ADR-0106, [`World::changes`]). For tools, sources and tests that build or read chunks
/// directly.
pub mod layout {
    pub use crate::brick::Brick;
    pub use crate::census::{BrickCensus, WorldCensus, solid_mask, surface_mask};
    pub use crate::chunk::Chunk;
    pub use crate::coords::{
        BRICK_VOXELS, CHUNK_BRICKS, CHUNK_EDGE_BRICKS, brick_of_slot, brick_slot,
        brick_slot_of_local, index_in_brick,
    };
    #[cfg(feature = "test-support")]
    pub use crate::store::StoreWriteGuard;
    pub use crate::store::{
        Bricks, Change, ChangeCursor, Changes, ChunkState, FeedCaps, FeedStats,
    };
    pub use crate::store::{ChunkHandle, ChunkStore};
}

/// The level of detail: a chunk's mips (ADR-0003) and the far field's clip chunks (ADR-0028).
pub mod lod {
    pub use crate::census::ClipCensus;
    pub use crate::clip::{
        CLIP_LEVELS, ClipChunk, ClipCoord, ClipFill, ClipResidency, PlaneBoxSource, R_CLIP_INNER,
        R_CLIP_OUTER, downsample_clip, write_mips, write_uniform,
    };
    pub use crate::mips::{ChunkMips, MIP_BRICKS, MIP_LEVELS, MipRule, cube_levels, majority};
}

#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use brick::RawBrick;
pub use coarse::{CellChange, CellCoord, CoarseCell, CoarseGrid};
pub use collapse::{DropResult, PileResult, RemoveResult};
pub use coords::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, VoxelCoord};
#[cfg(feature = "edit-stages")]
#[doc(hidden)]
pub use edit::EditStages;
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use edit::{CapturedBrickEdit, PlanarWriter, RowWriter, WriterResult};
pub use edit::{EditError, EditOp, EditResult, Mode};
pub use fixed::{FIXED_ONE, Fixed3, center_of_voxel};
pub use flood::MAX_HYDROSTATIC_FLOOD;
pub use limits::{Field, WorldLimits};
pub use log::{
    BodyStepResult, CarveBodyResult, DetachResult, Dynamics, InputLog, LogFile, Op, OpLog,
    OpResult, SettleResult, SpawnBodyResult,
};
pub use material::{
    AIR, LiquidOptics, MAX_MATERIALS, Material, MaterialFlags, MaterialId, MaterialTable,
};
pub use prefab::{Prefab, PrefabRegistry, Rot};
pub use query::QueryStats;
pub use raycast::{Face, Hit, Run};
pub use shape::Shape;
pub use source::{FnSource, MacroSurface, StampedSource, UniformSource, WorldSource};
pub use stamp::{StampPolicy, demolish, reveal};
pub use store::{ChunkHandle, World, WorldStats};
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use stream::{ShiftBench, ShiftRun};
pub use stream::{StreamConfig, StreamError, StreamEvents, Streamer};
pub use stress::{
    LoadCell, LoadGraph, ShearFailure, StressSettings, compute_load_graph, find_overstressed,
    find_overstressed_with_stats,
};
pub use support::{
    Anchors, Region, SupportSettings, find_unsupported, find_unsupported_with_stats,
};
pub use walkable::{WalkableMap, WalkableSettings, WalkableStats};
pub use writer::{Residency, WorldWriter};
