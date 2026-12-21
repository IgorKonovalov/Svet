//! The editor (ADR-0115): one window, the fly-through's run rendered offscreen at the scene
//! panel's size and egui's panels drawn around it. [`app`] is the window; [`link`] carries a
//! panel's line to a protocol session (the run's, or a test's); [`line`] parses the replies,
//! [`tree`] keeps the entries they give and [`ui`] draws them. The source names no entry,
//! group or page of the fly-through: they arrive in the lines (`tests/source.rs`).

#![allow(
    missing_docs,
    reason = "an application beside the engine, not a library a consumer builds on"
)]

pub mod app;
pub mod chrome;
mod inspect_app;
pub mod line;
pub mod link;
pub mod tree;
pub mod ui;
