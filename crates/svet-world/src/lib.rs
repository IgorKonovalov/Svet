//! Voxel world: storage, materials, edit operations, spatial queries and streaming.
//!
//! This crate is headless and deterministic. It links no GPU API, reads no wall clock and
//! owns no unseeded randomness. The same edit operation applied to the same world produces
//! identical voxels and identical edit results on every platform (CLAUDE.md, ADR-0001).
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
//! let r = world.apply(&EditOp::sphere(centre_of_voxel([0, 0, 0]), 2 * FIXED_ONE, Mode::Carve)).unwrap();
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
pub mod decorate;
mod edit;
mod fixed;
pub mod grow;
pub mod hash;
mod limits;
mod log;
mod material;
mod mips;
#[doc(hidden)]
pub mod packed;
mod persist;
pub mod plant;
pub mod prefab;
mod query;
mod raycast;
pub mod regions;
pub mod scatter;
mod shape;
mod source;
mod stamp;
mod store;
mod stream;
mod support;
mod tally;
mod walkable;
pub mod wire;

pub use brick::Brick;
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use brick::RawBrick;
pub use census::{BrickCensus, ClipCensus, WorldCensus, solid_mask, surface_mask};
pub use chunk::Chunk;
pub use clip::{
    CLIP_LEVELS, ClipChunk, ClipCoord, ClipFill, ClipResidency, PlaneBoxSource, downsample_clip,
    write_mips, write_uniform,
};
pub use coarse::{CellChange, CellCoord, CoarseCell, CoarseGrid};
pub use collapse::{DropResult, PileResult, RemoveResult};
pub use coords::{
    BRICK_EDGE, BRICK_VOXELS, CHUNK_BRICKS, CHUNK_EDGE, CHUNK_EDGE_BRICKS, ChunkCoord, ChunkExtent,
    VoxelCoord, brick_of_slot, brick_slot, brick_slot_of_local, index_in_brick,
};
pub use decorate::{
    DecorateError, DecoratedSource, Decoration, Halo, Neighbourhood, NoPass, PassCount, PassCounts,
    Present, Reads, Turns,
};
#[cfg(feature = "edit-stages")]
#[doc(hidden)]
pub use edit::EditStages;
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use edit::{CapturedBrickEdit, PlanarWriter, RowWriter, WriterResult};
pub use edit::{EditError, EditOp, EditResult, Mode};
pub use fixed::{FIXED_HALF, FIXED_ONE, Fixed3, centre_of_voxel};
pub use limits::{Field, WorldLimits};
pub use log::{
    InputEntry, InputLog, LOG_FORMAT, LOG_HEADER_BYTES, LOG_MAGIC, LogEntry, LogFile, Op, OpLog,
    OpResult,
};
pub use material::{AIR, Material, MaterialFlags, MaterialId, MaterialTable};
pub use mips::{ChunkMips, MIP_BRICKS, MIP_LEVELS, MipRule, cube_levels, majority};
pub use packed::PackedStats;
pub use persist::{
    PersistConfig, SPILL_VERSION, SpillError, SpillIo, StdIo, decode_spill, encode_spill, tmp_path,
    write_durable,
};
pub use plant::{FarCopy, Item, Plant, PlantedSource, Planting, Scattered};
pub use prefab::{PREFAB_BRICK_EDGE, Prefab, PrefabCollision, PrefabRegistry, Rot, Turned};
pub use query::QueryStats;
pub use raycast::{Face, Hit, Run};
pub use regions::{RegionSample, Regions};
pub use scatter::{PlantSurface, Scatter, ScatterError, ScatterLayer};
pub use shape::Shape;
pub use source::{FnSource, StampedSource, UniformSource, WorldSource};
pub use store::{ChunkStore, StoreWriteGuard, World, WorldStats};
pub use stream::{
    ChunkPrep, EVICT_PER_POLL, Prepared, Residency, StreamConfig, StreamError, StreamEvents,
    StreamStats, Streamer, Tier, UpdateCounts, UpdateKind, chunks_entering, chunks_in_ball,
};
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use stream::{ShiftBench, ShiftRun};
pub use support::{
    Anchors, Region, SupportSettings, find_unsupported, find_unsupported_with_stats,
};
pub use walkable::{WalkableMap, WalkableSettings, WalkableStats};
/// Renamed to [`SupportSettings`].
#[deprecated(since = "0.92.0", note = "renamed to `SupportSettings`")]
pub type SupportParams = SupportSettings;
/// Renamed to [`WalkableSettings`].
#[deprecated(since = "0.92.0", note = "renamed to `WalkableSettings`")]
pub type WalkableParams = WalkableSettings;
pub use wire::WireError;

#[cfg(test)]
mod old_names {
    /// Plan 0071 Phase 5's renames: each old name still resolves, for one minor, to the new
    /// one through a deprecated alias. Each old name is used once here.
    #[test]
    #[allow(deprecated)]
    fn the_old_names_are_the_new_ones() {
        use std::any::TypeId;
        assert_eq!(
            TypeId::of::<super::SupportParams>(),
            TypeId::of::<super::SupportSettings>()
        );
        assert_eq!(
            TypeId::of::<super::WalkableParams>(),
            TypeId::of::<super::WalkableSettings>()
        );
    }
}
