//! Silent: every item the reader leaves out, and every form of name it reads.

#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
pub struct ReadmeDoctests;

mod edit;
mod store;
pub mod hash;
#[doc(hidden)]
pub mod packed;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use edit::{
    EditOp as Op, EditResult,
    shape::{self, Sphere},
};
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use edit::RawWriter;
#[doc(hidden)]
pub use store::Guard;
pub use store::World;

/// A constant.
pub const FIXED_ONE: i64 = 1 << 16;

/// A const fn.
pub const fn centre() -> i64 {
    0
}

pub(crate) fn private() {}

/// Its body is indented, so nothing in it is at the root.
pub mod debug {
    pub fn census() {}
    pub use super::store::Guard as Inner;
}

#[macro_export]
macro_rules! voxel {
    () => {};
}

macro_rules! local {
    () => {};
}
