//! The loaded light's store and its bake (ADR-0046): every surface brick of a chunk holds its
//! emissive irradiance at unit emission, a value a direction for each cell of [`BRICK_CELL`] (or
//! 4) voxels, in one pool, computed ahead of the frames that read it.
//!
//! **The list.** `list_chunk_faces` is a pure function of a chunk's voxels, its six neighbours'
//! and each material's class ([`face_classes`]): each surface brick's sorted face keys, an opaque
//! voxel's faces toward a voxel that is not opaque and a translucent voxel's faces toward air
//! (ADR-0047: a pane's two sides), the latter listed in [`ChunkFaces::glass`] and baked as the
//! opaque ones are: a pane's entry face reads its brick's record (`hit.wgsl`'s
//! `glass_reflected`).
//!
//! **The pool** ([`Store`]), in `u32` words: words 0 to 2 unused (the frame's read counters,
//! no value, brick reads and coarse reads, are a buffer of their own that only the
//! counting temporal pass writes), the mirror window's origin (word 4) and size (word 8) in
//! chunks, the flags (`STORE_FLAGS`), then from word `STORE_TABLE` one word per window chunk
//! naming its block's first word (0 none), bit 31 (`TABLE_COARSE`) set on the live queue's
//! coarse blocks and bit 30 (`TABLE_FADING`) on a block whose landing fade runs, then the two levels of the [`ParentTable`] (ADR-0053). A block is 512 directory
//! words, a brick's `offset from the block's start << 11` just past its record (0 no surface),
//! then at [`SUMMARY_AT`], just past the directory, the block's light summary (one record in the
//! cell's format: each direction the mean over the cells that have it), then each surface
//! brick's record ([`BRICK_WORDS`] a cell, `record_words`). A record's direction is the mean of the cell's faces of that direction,
//! opaque and translucent, each face drawing its share of [`BakeSettings::brick_samples`].
//!
//! **The job** ([`crate::LightStoreMut::bake_until`](crate::LightStoreMut::bake_until)): a chunk's faces, its own
//! candidate table (`job_table`) and its frame parameters, staged once in a slot when the job
//! opens. A submit holds the live faces of up to `OPEN_JOBS` open jobs, at most
//! `SUBMIT_SAMPLES` samples, in one dispatch whose entries name their jobs' slots, so every face
//! samples its own job's table. A one-off bake waits on each submit; the live queue reads a submit
//! back frames later, once mapped, with at most `IN_FLIGHT` unread, and a face's next round
//! starts after the samples it has in flight. An entry of the working buffer is one round of one
//! face, its samples spread over a workgroup's `BAKE_LANES` lanes: a
//! face takes the rounds that cannot end it (those up to `n_min`) at once, one round past that,
//! and, when the submit still has room and no job is left to open, further rounds speculatively.
//! `bake.wgsl` returns each entry's sums; the running sums are kept here in `f64` and added round
//! by round in order, the stop is read after each round, and a round past a face's stop is thrown
//! away ([`BakeReport::wasted`]). A face's samples are a function of its key and the sample's
//! index alone, so its rounds, its stop and its record depend neither on the batching, nor on the
//! rounds a submit, nor on which jobs share a submit, nor on the jobs' order.
//!
//! The stop (`se_levels`): a face ends when the standard error of its mean luminance, through the
//! display transform at `BAKE_EXPOSURE`, is at most `BAKE_SE` levels, not before `n_min` samples
//! and not after `n_max`. A face's `n_min` and `n_max` are both its share of its brick direction's
//! samples, so it ends at that share.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use svet_world::{
    AIR, ChunkCoord, ChunkExtent, MaterialTable, World, layout::BRICK_VOXELS, layout::Brick,
    layout::CHUNK_BRICKS, layout::Chunk, layout::brick_of_slot, layout::brick_slot,
};

use crate::frame::{LIGHT_TABLE_ENTRIES, LightTableUniform, Params};
use crate::gpu_util::{Io, compute_pipeline_with, io_layout};
use crate::gpu_world::{CHANGES_MAX, GpuWorld};

/// A set of chunk coordinates under [`svet_world::hash::ChunkHasher`].
pub(crate) type ChunkSet = std::collections::HashSet<[i32; 3], svet_world::hash::ChunkBuildHasher>;

/// A map from chunk coordinates under [`svet_world::hash::ChunkHasher`].
pub(crate) type ChunkMap<V> =
    std::collections::HashMap<[i32; 3], V, svet_world::hash::ChunkBuildHasher>;

mod budget;
pub(crate) mod faces;
mod footprint;
pub(crate) mod held;
mod issue;
pub(crate) mod job;
mod job_loop;
mod link;
pub(crate) mod order;
pub(crate) mod pipeline;
mod pre_roll;
pub(crate) mod queue;
pub(crate) mod record;
mod seal;
mod smooth;
pub(crate) mod stages;
mod store;
pub(crate) mod summary;
mod thread;
mod writes;

pub(crate) use self::budget::*;
pub(crate) use self::faces::*;
pub(crate) use self::footprint::*;
pub(crate) use self::held::HeldPart;
pub(crate) use self::issue::*;
pub(crate) use self::job::*;
pub(crate) use self::job_loop::*;
pub(crate) use self::link::*;
pub(crate) use self::order::*;
pub(crate) use self::pipeline::*;
pub(crate) use self::queue::*;
pub(crate) use self::record::*;
pub(crate) use self::seal::{SharedShells, Shell, Verdict};
use self::smooth::smooth_block_sky;
pub(crate) use self::stages::*;
pub(crate) use self::store::*;
pub(crate) use self::summary::*;
pub(crate) use self::writes::*;

// The bake's public surface: the store, the live queue, its budget and order, the pre-roll,
// the dig trace. The rest of the module is the crate's.
pub use self::budget::{ParseSettingError, Slice, THREAD_DEPTH, THREAD_SLOTS};
pub use self::faces::ChunkWork;
pub use self::job::DigReport;
pub use self::link::DEFAULT_APPLY_CAP;
pub use self::order::{QUEUE_ANGLE_WEIGHT, QUEUE_REFINE_WEIGHT, QueueOrder, Refine};
#[cfg(feature = "test-support")]
pub use self::pipeline::BakeProbe;
pub use self::pipeline::BakeSettings;
pub use self::pre_roll::{PreRoll, PreRollConfig, PreRollError, PreRollState, PreRollSummary};
pub use self::queue::{
    BakeQueue, BakeRoundTrip, Band, Bands, CycleLine, DigTrace, DigTraceJob, InViewWaiting,
    ListingCensus, QUEUE_BRICK_SAMPLES, QueueFed, QueueRead, QueueStats, QueueView, ResidentFn,
    RuleHashes, RuleMissed, finality_blockers, in_view_census, queue_settings, reach_crosses,
};
pub use self::store::{Store, StoreStats};
pub use self::summary::ReachMode;
pub use self::writes::ListsApplied;

/// One face after its bake.
#[derive(Clone, Debug)]
pub struct FaceOutcome {
    /// The face's voxel, in world voxels.
    pub voxel: [i32; 3],
    /// The face's direction (`2 axis + 1` toward `+axis`).
    pub face: u8,
    /// The samples the face kept.
    pub samples: u32,
    /// The mean irradiance, unclamped and clamped.
    pub mean: [[f32; 3]; 2],
    /// The stop's standard error in levels at the end.
    pub se: f32,
    /// The dominant material.
    pub material: u16,
    /// `(samples, mean unclamped, mean clamped)` at each of `BakeProbe::snapshots` reached.
    pub snapshots: Vec<(u32, [f32; 3], [f32; 3])>,
}

/// What a bake did.
#[derive(Clone, Debug, Default)]
pub struct BakeReport {
    /// Chunks baked.
    pub chunks: u64,
    /// Faces baked.
    pub faces: u64,
    /// Samples kept: the rounds up to each face's stop.
    pub samples: u64,
    /// Samples of rounds drawn past a face's stop in the same submit, thrown away.
    pub wasted: u64,
    /// Submits sent.
    pub submits: u64,
    /// The most jobs one submit held.
    pub max_jobs_in_submit: u64,
    /// The most rounds one face took in one submit.
    pub max_rounds_in_submit: u32,
    /// Seconds from each submit to its readback, over the bake.
    pub gpu_seconds: f64,
    /// Seconds of the dispatches on the GPU's timestamps, under [`BakeSettings::timer`].
    pub dispatch_seconds: f64,
    /// Faces that stopped at the least sample count.
    pub faces_at_min: u64,
    /// Faces that stopped at the most sample count.
    pub faces_at_max: u64,
    /// Rays the kept samples traced.
    pub rays: u64,
    /// Those rays' lengths summed, in voxels.
    pub ray_len: f64,
    /// Sky rays the kept samples drew (ADR-0070).
    pub sky_rays: u64,
    /// Key light rays the kept samples drew (ADR-0079).
    pub key_rays: u64,
    /// Every face, under `BakeProbe::keep_faces` (the `test-support` feature).
    pub outcomes: Vec<FaceOutcome>,
}

/// The bake's progress, after a submit.
#[derive(Clone, Copy, Debug, Default)]
pub struct BakeProgress {
    /// Chunks baked so far.
    pub chunks_done: u64,
    /// Chunks the bake covers.
    pub chunks: u64,
    /// Faces baked so far.
    pub faces_done: u64,
    /// Faces the bake covers.
    pub faces: u64,
    /// Samples kept so far.
    pub samples: u64,
    /// Seconds from each submit to its readback so far.
    pub gpu_seconds: f64,
}

/// Why a bake did not run.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BakeError {
    /// The pool cannot hold the extent's blocks.
    PoolFull {
        /// The bytes the extent's blocks need.
        needed: u64,
        /// The bytes the pool holds.
        capacity: u64,
    },
    /// The light-sample buffer refused a chunk in the bake's reach.
    LightsRefused(u64),
    /// The bake thread ended by a panic (ADR-0083): its message. The live queue ends with it.
    Thread(String),
    /// The device failed the poll a read-back waited on: its message. The submits in flight
    /// stay unread.
    Device(String),
}

impl std::fmt::Display for BakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PoolFull { needed, capacity } => {
                write!(f, "the bake pool needs {needed} B and holds {capacity} B")
            }
            Self::LightsRefused(n) => {
                write!(f, "the light-sample buffer refused {n} chunks in reach")
            }
            Self::Thread(m) => write!(f, "the bake thread panicked: {m}"),
            Self::Device(m) => write!(f, "the device failed the bake's poll: {m}"),
        }
    }
}

impl std::error::Error for BakeError {}
