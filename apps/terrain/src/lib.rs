//! Terrain recipes built on the engine's noise (ADR-0102): the consumer side of the line, where
//! the engine supplies [`svet_world::noise::GradientNoise`] and this crate composes it.
//!
//! [`fbm`] sums octaves into a height and its gradient, optionally slope-damped; [`warp`] moves
//! the column a height reads; [`erosion`] cuts gullies into a height by its gradient;
//! [`basin`] erodes a bounded square once from the seed for columns to sample (ADR-0110);
//! [`mountains`] composes ridged alpine relief, a glacial lake valley and erosion couloirs up to
//! 1.5 km (Plan 0166); `relief` draws a height field as a hillshade image without a GPU,
//! optionally warped, eroded and remapped through a [`svet_world::curve::Curve`]. Everything a
//! vector pins is integer; the hillshade's shading is float, since it writes an image.

pub mod basin;
pub mod erosion;
pub mod fbm;
pub mod mountains;
#[cfg(any(test, feature = "test-support"))]
pub mod relief;
pub mod warp;

pub use basin::{Basin, BasinSpec, Bed, Beds};
pub use erosion::{Eroder, Erosion, ErosionOctave, Pivots};
pub use fbm::{
    CANYON, CANYON_ROTATED, HILLS, HILLS_SHIFT, Height2, Octave, fbm2, fbm2_damped, hills_seed,
};
pub use mountains::planting::{
    ALPINE_CUSHION_MAX_Z, ALPINE_CUSHION_MIN_Z, AlpineGroundZone, LAKE_SHORE_MAX_Z,
    LAKE_SHORE_MIN_Z, SCREE_MAX_Z, SCREE_MIN_Z, TIMBERLINE_MIX_COUNT, TimberHabit, TimberZone,
    alpine_ground_sample, glacial_shore_density, timber_zone, timberline_mix_index,
    timberline_mixes,
};
pub use mountains::{
    LAKE_LEVEL as MOUNTAIN_LAKE_LEVEL, MAX_PEAK_Z as MOUNTAIN_MAX_PEAK_Z, MOUNTAIN_SHOT_NAMES,
    MountainColumn, MountainMaterials, MountainShot, MountainSource,
    SNOWLINE_BASE_Z as MOUNTAIN_SNOWLINE_Z, TIMBERLINE_BASE_Z as MOUNTAIN_TIMBERLINE_Z,
    TIMBERLINE_MAX_Z as MOUNTAIN_TIMBERLINE_MAX_Z,
};
#[cfg(any(test, feature = "test-support"))]
pub use relief::{Relief, Shape, parse_curve, plot};
pub use warp::Warp;
