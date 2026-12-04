//! Terrain recipes built on the engine's noise (ADR-0102): the consumer side of the line, where
//! the engine supplies [`svet_world::noise::GradientNoise`] and this crate composes it.
//!
//! [`fbm`] sums octaves into a height and its gradient, optionally slope-damped; [`warp`] moves
//! the column a height reads; [`erosion`] cuts gullies into a height by its gradient;
//! [`bound`] brackets a chunk's column heights from one column; [`relief`] draws a height field
//! as a hillshade image without a GPU, optionally warped, eroded and remapped through a
//! [`svet_world::curve::Curve`]. Everything a vector pins is integer; the hillshade's shading
//! is float, since it writes an image.

pub mod bound;
pub mod erosion;
pub mod fbm;
pub mod relief;
pub mod warp;

pub use bound::ColumnBound;
pub use erosion::{Eroder, Erosion, ErosionOctave, Pivots};
pub use fbm::{
    CANYON, CANYON_ROTATED, HILLS, HILLS_SHIFT, Height2, Octave, fbm2, fbm2_damped, hills_seed,
    value_fbm2,
};
pub use relief::{Noise, Relief, Shape, parse_curve, plot};
pub use warp::Warp;
