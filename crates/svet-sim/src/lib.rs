//! Character collision against a `svet-world` brick map: a vertical cylinder swept by integer
//! conservative advancement and driven by a character controller (ADR-0005), and a sphere
//! attached to the surface it touches, driven by the surface mover (ADR-0062).
//!
//! Like `svet-world`, this crate is headless and deterministic: every position, distance and
//! velocity is an integer in fixed-point voxel units (1/256 voxel), nothing reads a clock, and
//! every tie is broken by a fixed key, so the same inputs give bit-identical results on every
//! platform.
//!
//! ```
//! use svet_sim::{Body, sweep};
//! use svet_world::*;
//!
//! let mut table = MaterialTable::new();
//! let rock = table.push(Material::named("rock"));
//! let world = World::generate(ChunkExtent::new([-1, -1, -1], [1, 1, 0]), &UniformSource(rock), &table);
//! // A body standing on the top face of the solid half-space z < 0, dropped from 1 voxel up.
//! let body = Body { foot: Fixed3([128, 128, 256]), radius: 64, height: 512 };
//! let s = sweep(&world, &body, Fixed3([0, 0, -1000]));
//! assert_eq!(s.moved, Fixed3([0, 0, -256]));
//! assert!(s.contact.unwrap().is_floor());
//! ```
// A HashMap or HashSet iterates in a per-process random order; an iteration whose order
// reaches a result breaks determinism. Each allowed site sorts or folds order-free.
#![deny(clippy::iter_over_hash_type)]

pub mod arc;
mod body;
mod controller;
mod scale;
mod surface;
mod sweep;

pub use body::{Body, Contact, Sphere};
pub use controller::{
    CharacterController, CharacterState, ControllerSettings, MAX_CONTACTS, MoveInput, MoveResult,
};
pub use surface::{
    Ahead, MAX_MOVE_SWEEPS, SLIDE_LIFT, SurfaceEvent, SurfaceInput, SurfaceMover, SurfaceResult,
    SurfaceSettings, SurfaceState, probe_ahead,
};
pub use sweep::{
    MAX_SWEEP_ITERATIONS, Occupancy, Sweep, distance2, distance2_with_stats, overlaps,
    overlaps_with_occupancy, sphere_overlaps, sweep, sweep_sphere, sweep_with_occupancy,
    sweep_with_stats,
};
