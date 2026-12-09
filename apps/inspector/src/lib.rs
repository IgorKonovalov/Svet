//! The fly-through's inspector (ADR-0093): a window of the run's settings and readings beside
//! the fly-through, over the loopback line protocol its `--inspect` port speaks. [`client`]
//! reads the lines, [`tree`] keeps the entries they give, [`ui`] draws them. The source names
//! no entry, group or page of the fly-through: they arrive in the lines (`tests/source.rs`).

#![allow(
    missing_docs,
    reason = "an application beside the engine, not a library a consumer builds on"
)]

pub mod client;
pub mod tree;
pub mod ui;
