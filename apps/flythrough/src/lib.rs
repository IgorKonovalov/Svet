//! The fly-through's reusable parts: the cave world source its binary, tests and examples
//! share, its server logic (the `flythrough-logic` crate, as [`logic`]) and the choice of its
//! native or hosted build, save replay, the streaming defaults, and the small measurement
//! helpers its readings use. The engine ships no terrain; this cave is the testbed's own.
//! The binary's run lives here too: [`cli`] parses its flags, [`setup`] builds its world and
//! [`app`] runs it.

#![allow(
    missing_docs,
    reason = "an application of the engine, not a library a consumer builds on"
)]

pub mod app;
pub mod assets;
pub(crate) mod atoll;
mod audio;
mod autopilot;
pub mod beacons;
mod brick_halo;
pub use castle;
pub mod cave;
mod census;
pub mod cli;
pub mod crystals;
pub mod daylight;
pub(crate) mod edits;
pub mod entities;
mod fly;
pub mod hud;
pub mod inert;
pub mod inspect;
pub mod lights;
mod look;
pub mod materials;
pub mod mountains;
pub(crate) mod nepal;
pub mod night;
pub mod notre_dame;
pub mod outdoor;
mod pad;
pub mod path;
pub mod pipeline_cache;
pub mod profiler;
// The `profiling` facade takes one collector: its puffin and Tracy macros cannot both expand.
#[cfg(all(feature = "profiler", feature = "profiler-tracy"))]
compile_error!("the features `profiler` and `profiler-tracy` exclude each other");
mod replay;
pub mod report;
pub mod rubble;
mod run;
mod scene;
pub mod settings_file;
pub mod setup;
pub mod shaders;
pub mod showcase;
pub mod specimens;
mod streaming;
pub mod structures;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod toggles;
pub mod trees;
pub mod viewer;
pub use flythrough_logic as logic;

pub use census::*;
pub use crystals::palette::crystals_materials;
pub use edits::{ScrollSteps, digs_whole_text};
pub use look::*;
pub use replay::*;
pub use report::{now, percentile};
pub use scene::*;

/// The rubble a collapsing region leaves when `R` has the fly-through's logic remove
/// unsupported regions instead of dropping them. The cave never generates it.
pub use logic::RUBBLE;
