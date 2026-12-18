//! Consolidated CPU integration tests for `svet-net`.

mod support;

#[path = "cpu/kinds.rs"]
mod kinds;
#[path = "cpu/logic.rs"]
mod logic;
#[path = "cpu/owned.rs"]
mod owned;
#[path = "cpu/placement.rs"]
mod placement;
#[path = "cpu/shared.rs"]
mod shared;
#[path = "cpu/sim.rs"]
mod sim;
