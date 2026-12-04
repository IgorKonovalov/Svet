//! Terrain recipes built on the engine's noise (ADR-0102): the consumer side of the line, where
//! the engine supplies [`svet_world::noise::GradientNoise`] and this crate composes it.
//!
//! [`fbm`] sums octaves into a height and its gradient; [`relief`] draws a height field as a
//! hillshade image without a GPU, optionally remapped through a
//! [`svet_world::curve::Curve`]. Everything a vector pins is integer; the hillshade's shading
//! is float, since it writes an image.

pub mod fbm;
pub mod relief;

pub use fbm::{HILLS, HILLS_SHIFT, Height2, Octave, fbm2, hills_seed, value_fbm2};
pub use relief::{Noise, Relief, parse_curve, plot};
