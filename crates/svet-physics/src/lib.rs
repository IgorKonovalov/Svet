//! Deterministic fixed-point rigid-body solver over `svet-world` bricks (ADR-0127).
//!
//! This crate is headless and deterministic: no GPU API, no wall clock, no unseeded randomness
//! and no floating-point arithmetic. Bodies decompose into greedy `8^3` brick-boxes, generate
//! persistent 4-point fixed-point SAT contact manifolds against `svet-world` bricks and peer
//! bodies, and step with warm-started Sequential Impulses (`Fixed3`, `Q30` quaternions) and
//! split-impulse stabilization.
// A HashMap or HashSet iterates in a per-process random order; an iteration whose order
// reaches a result breaks determinism. Each allowed site sorts or folds order-free.
#![deny(clippy::iter_over_hash_type)]

mod broadphase;
mod buckle;
mod carve;
mod crush;
mod dynamics;
mod fracture;
mod hydro;
mod island;
mod manifold;
mod paging;
mod proxy;
mod raycast;
mod shape;
mod solver;
mod world;

pub use carve::RubbleBurst;
pub use fracture::ContactEvent;
pub use hydro::{DEFAULT_LIQUID_DENSITY, WaterImpulse};
pub use manifold::{ContactPoint, Manifold};
pub use paging::PagedProps;
pub use proxy::PropProxy;
pub use shape::{
    ANG_ONE, BodyShape, LocalBox, Mat3Q30, Q30_ONE, QUAT_Q30_IDENTITY, Tensor3, integrate_quat_q30,
    quat_q14_to_q30, quat_q30_from_axis_angle, quat_q30_matrix, quat_q30_to_q14, rotate_q30,
};
pub use solver::{RigidBody, SolverSettings, SolverStats, step_world_bodies};
pub use svet_world::log::BodyHit;
pub use world::{BodyWorld, MAX_SLEEPING_DEBRIS};

/// Identifier of one rigid body in a physics world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct BodyId(pub u32);

/// Lifecycle policy of a rigid body (ADR-0127).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BodyKind {
    /// Sleeps off-grid permanently at zero solver cost, keeping exact pose and identity.
    Prop,
    /// Enters a bounded `128`-body sleeping LRU ring before baking back into `svet-world`.
    Debris,
}
