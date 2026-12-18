//! Consolidated CPU integration tests for `svet-script-wasm`.

mod support;

#[path = "cpu/determinism.rs"]
mod determinism;
#[path = "cpu/equality.rs"]
mod equality;
#[path = "cpu/package.rs"]
mod package;
