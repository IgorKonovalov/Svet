//! Asset import: MagicaVoxel `.vox` files, the map from their palette to material rows, rig
//! files and voxels drawn as text.
//!
//! [`VoxFile::parse`] reads models, the palette and the scene graph's placements, and
//! [`encode`] writes a file back as bytes the parser reads to an equal file;
//! [`VoxMap::to_prefab`] turns a model into a `svet_world::Prefab` by mapping each palette
//! index to a material, to air, or to "leave the world alone". The mapping is explicit: an
//! index the map does not decide is an error, never a guess.
//!
//! [`Rig::parse`] reads a `.rig` text file (a model's parts, pivots, materials and clips) and
//! [`Rig::build`] turns it and its `.vox` into a `svet_entity::Model`, a rest pose and clips.
//! [`VoxText`] is voxels drawn as text, converted to and from a [`VoxFile`].
//!
//! [`PaletteRows`] turns every palette entry of a `.vox` into a material row by colour and
//! `MATL` material (ADR-0065), and [`MaterialFile`] reads and writes a material table as text in
//! the rig's line grammar. [`VoxScene`] loads a `.vox` scene for the world: hidden nodes and
//! layers left out, reflected frames as mirrored models, a whole scale.
//!
//! ```
//! use svet_assets::{Slot, VoxMap, VoxModel};
//!
//! let model = VoxModel { size: [2, 1, 1], voxels: vec![[0, 0, 0, 7]] };
//! let mut map = VoxMap::new();
//! map.set(7, Slot::Material(3));
//! let prefab = map.to_prefab(&model).unwrap();
//! assert_eq!(prefab.get([0, 0, 0]), Some(3));
//! assert_eq!(prefab.get([1, 0, 0]), Some(0), "index 0 maps to air");
//! ```
// A HashMap or HashSet iterates in a per-process random order; an iteration whose order
// reaches a result breaks determinism. Each allowed site sorts or folds order-free.
#![deny(clippy::iter_over_hash_type)]

mod map;
mod materials;
mod palette;
pub mod rig;
mod rows;
mod scene;
mod sines;
pub mod vox;
pub mod voxtext;
mod write;

pub use map::{Slot, Unmapped, VoxMap};
pub use materials::{MaterialFile, MaterialFileError};
pub use rig::{Rig, RigError};
pub use rows::{
    DEFAULT_EMISSION_FACTOR, PaletteRows, palette_row, resolve_existing, srgb_to_linear,
};
pub use scene::{SceneError, SceneOptions, Stage, VoxScene};
pub use vox::{VoxError, VoxFile, VoxModel};
pub use voxtext::{VoxText, VoxTextError};
pub use write::encode;
