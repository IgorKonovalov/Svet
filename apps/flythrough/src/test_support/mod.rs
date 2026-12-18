//! Shared test helpers for the fly-through: unit-test helpers under `#[cfg(test)]` (`unit`)
//! and integration-test / reading-example fixtures compiled once into `libflythrough.rlib`
//! under `feature = "test-support"` (Plan 0147 Phase 2).
#![allow(dead_code, reason = "shared across test binaries; each uses a subset")]

#[cfg(test)]
mod unit;
#[cfg(test)]
pub(crate) use unit::*;

#[cfg(feature = "test-support")]
use svet_render::{Camera, wgpu};
#[cfg(feature = "test-support")]
use svet_world::*;

#[cfg(feature = "test-support")]
mod shared;
#[cfg(feature = "test-support")]
pub use shared::*;

#[cfg(feature = "test-support")]
pub mod aliasing;
#[cfg(feature = "test-support")]
pub mod bake;
#[cfg(feature = "test-support")]
pub mod baked;
#[cfg(feature = "test-support")]
pub mod cover;
#[cfg(feature = "test-support")]
pub mod defects;
#[cfg(feature = "test-support")]
pub mod fixtures;
#[cfg(feature = "test-support")]
pub mod grown_set;
#[cfg(feature = "test-support")]
pub mod lights;
#[cfg(feature = "test-support")]
pub mod look;
#[cfg(feature = "test-support")]
pub mod media;
#[cfg(feature = "test-support")]
pub mod queue;
#[cfg(feature = "test-support")]
pub mod rigs;
#[cfg(feature = "test-support")]
pub mod rules;
#[cfg(feature = "test-support")]
pub mod settle;
#[cfg(feature = "test-support")]
pub mod showcase;
#[cfg(feature = "test-support")]
pub mod stillness;
#[cfg(feature = "test-support")]
pub mod streamed;
#[cfg(feature = "test-support")]
pub mod terms;
#[cfg(feature = "test-support")]
pub mod vectors;
#[cfg(feature = "test-support")]
pub mod wobble;
