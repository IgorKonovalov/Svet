//! The engine's run-time policy as parts a game calls from its own loop (ADR-0107): post-edit
//! invalidation (`edit`), how far to stream for the mirror's pressure and one frame's world
//! step (`streaming`), how the live light queue steps each frame and drains (`light`), start-up
//! as stages (`startup`) and the entity pool's recovery (`entity_pool`). No part owns the loop,
//! a window or an input; each takes what it reads by reference and returns what it decided, so
//! a game with its own rule for one part keeps the others.
//!
//! Unlike `svet-world`, this crate is not deterministic: it reads the GPU mirror's occupancy,
//! which follows the adapter's reservation.
//!
//! ```
//! use svet_runtime::streaming::{PressureTerms, RadiusRule};
//! use svet_world::stream::Residency;
//!
//! let residency = Residency { r_full: 16, r_lod: 24, hysteresis: 1, clip: None };
//! let mut rule = RadiusRule::new(residency);
//! // The pool full for 30 frames: the full radius falls a chunk.
//! let full = PressureTerms { pool: 0.95, record: 0.5, reserved_records: 1 << 20 };
//! let changes: Vec<_> = (0..30).filter_map(|_| rule.step(full)).collect();
//! assert_eq!(changes, [15]);
//! ```

pub mod edit;
pub mod entity_pool;
pub mod far;
pub mod inspect;
pub mod light;
pub mod media;
pub mod profiler;
pub mod startup;
pub mod streaming;
pub mod tester;
pub mod tick;
