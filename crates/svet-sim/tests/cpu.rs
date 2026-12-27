//! Consolidated CPU integration tests for `svet-sim`.

mod support;

#[path = "cpu/controller.rs"]
mod controller;
#[path = "cpu/course.rs"]
mod course;
#[path = "cpu/liquid.rs"]
mod liquid;
#[path = "cpu/surface.rs"]
mod surface;
#[path = "cpu/sweep.rs"]
mod sweep;
