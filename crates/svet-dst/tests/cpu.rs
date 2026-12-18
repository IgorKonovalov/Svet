//! Consolidated CPU integration tests for `svet-dst`.

#[path = "cpu/batch.rs"]
mod batch;
#[path = "cpu/corrupt.rs"]
mod corrupt;
#[path = "cpu/disk.rs"]
mod disk;
#[path = "cpu/faults.rs"]
mod faults;
#[path = "cpu/net.rs"]
mod net;
#[path = "cpu/shrink.rs"]
mod shrink;
#[path = "cpu/storm.rs"]
mod storm;
#[path = "cpu/walker.rs"]
mod walker;
