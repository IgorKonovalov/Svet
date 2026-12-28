//! Umbrella facade crate for the Svet native Rust voxel engine (ADR-0145).
//!
//! Svet is a library workspace, not a framework: games pick the subsystems they need and own
//! their own loop and entity model. This crate re-exports the core `svet-*` crates as named
//! modules behind opt-out default features so `cargo add svet` works out of the box, while
//! headless or selective consumers can opt out with `default-features = false`.
//!
//! # Feature flags
//!
//! Enabled by default:
//!
//! - `world` -> [`world`] (`svet-world`): headless, deterministic brick-map storage, edits,
//!   queries and streaming.
//! - `sim` -> [`sim`] (`svet-sim`): deterministic cylinder/sphere sweeps, character controller
//!   and surface mover.
//! - `entity` -> [`entity`] (`svet-entity`): voxel-model entities, fixed-point poses and ray
//!   queries.
//! - `physics` -> [`physics`] (`svet-physics`): fixed-point rigid-body solver over bricks.
//! - `assets` -> [`assets`] (`svet-assets`): MagicaVoxel `.vox`, `.rig`, material files and
//!   `.voxtext`.
//! - `audio` -> [`audio`] (`svet-audio`): HRTF spatial mixer, occlusion, early reflections and
//!   FDN reverb.
//! - `net` -> [`net`] (`svet-net`): server-owned op/input logs, byte channel and `Logic`/`Host`
//!   boundary.
//! - `render` -> [`render`] (`svet-render`): `wgpu` GPU mirror, WGSL compute ray marching,
//!   baked light, volumetrics and FSR 2.
//! - `app` -> [`app`] (`svet-app`): optional `winit` shell for window, input and surface.
//! - `runtime` -> [`runtime`] (`svet-runtime`): composable streaming, light-queue, startup and
//!   fixed-step helpers.
//!
//! Opt-in (disabled by default):
//!
//! - `script-wasm` -> `script_wasm` (`svet-script-wasm` host): deterministic `wasmtime`
//!   component host for `Logic`.
//! - `profiler`: enables `svet-runtime/profiler` (puffin frame-profiler collection).
//!
//! # Quickstart
//!
//! Headless deterministic carve through the umbrella crate:
//!
//! ```
//! # #[cfg(feature = "world")]
//! # {
//! use svet::world::{AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material};
//! use svet::world::{MaterialTable, Mode, World};
//!
//! let mut table = MaterialTable::new();
//! let stone = table.push(Material::named("stone"));
//! let ground = FnSource(move |v: [i32; 3]| if v[2] < 32 { stone } else { AIR });
//! let world = World::generate(ChunkExtent::new([0; 3], [1; 3]), &ground, &table);
//! let (mut writer, _residency) = world.into_writer();
//!
//! let dug = writer
//!     .apply(&EditOp::sphere(
//!         Fixed3::voxels([32, 32, 24]),
//!         4 * FIXED_ONE,
//!         Mode::Carve,
//!     ))
//!     .unwrap();
//! assert_eq!(dug.changed_from, [(stone, 280)]);
//! # }
//! ```

/// Headless, deterministic voxel storage, materials, edit operations, queries and streaming.
#[cfg(feature = "world")]
pub use svet_world as world;

/// Headless, deterministic character collision, sweeps and surface movement.
#[cfg(feature = "sim")]
pub use svet_sim as sim;

/// Headless, deterministic voxel-model entities, poses, clips and ray queries.
#[cfg(feature = "entity")]
pub use svet_entity as entity;

/// Headless, deterministic fixed-point rigid-body solver over `svet-world` bricks.
#[cfg(feature = "physics")]
pub use svet_physics as physics;

/// MagicaVoxel `.vox`, palette-to-material maps, `.rig` files and `.voxtext`.
#[cfg(feature = "assets")]
pub use svet_assets as assets;

/// Spatial audio: HRTF mixer, material-probed occlusion, early reflections and FDN reverb.
#[cfg(feature = "audio")]
pub use svet_audio as audio;

/// Server-owned op log, byte channel, `Logic`/`Host` boundary and shared/owned clients.
#[cfg(feature = "net")]
pub use svet_net as net;

/// `wgpu` renderer: GPU mirror, WGSL compute ray marching, baked light and FSR 2.
#[cfg(feature = "render")]
pub use svet_render as render;

/// Optional `winit` shell: window, input, surface and frame loop.
#[cfg(feature = "app")]
pub use svet_app as app;

/// Composable runtime policy helpers: streaming, light queue, startup, entity pool and ticks.
#[cfg(feature = "runtime")]
pub use svet_runtime as runtime;

/// Deterministic WebAssembly component host for game logic (`wasmtime`).
#[cfg(feature = "script-wasm")]
pub use svet_script_wasm as script_wasm;
