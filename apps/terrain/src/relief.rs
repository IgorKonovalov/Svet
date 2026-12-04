//! The relief preview: a height field drawn as a hillshade, one gray pixel per column, without
//! a GPU. Row `j` of an image is column `y = Y + H - 1 - j`, so `+y` (north) points up as on a
//! map, and the light comes from the north-west at 45 degrees over the horizon.
//!
//! [`Noise::Gradient`] shades each column from its analytic gradient ([`crate::fbm2`]);
//! [`Noise::Value`] from the central difference of the value-noise height
//! ([`crate::value_fbm2`]), at Q16 voxels so the voxel steps do not show. The shading is
//! float: it writes an image, not a vector.

use crate::fbm::{HILLS, HILLS_SHIFT, fbm2, hills_seed, value_fbm2};

/// Which noise draws the hills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    /// `ValueNoise`, as the fly-through draws its hills.
    Value,
    /// `GradientNoise` at the same cells, amplitudes and shift.
    Gradient,
}

impl std::str::FromStr for Noise {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "value" => Ok(Self::Value),
            "gradient" => Ok(Self::Gradient),
            other => Err(format!("--noise takes value or gradient, not {other}")),
        }
    }
}

impl Noise {
    /// The name the example's flag takes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Gradient => "gradient",
        }
    }
}

/// The light's direction, toward the light: north-west (`-x`, `+y`) at 45 degrees over the
/// horizon, unit length.
pub const LIGHT: [f64; 3] = [-0.5, 0.5, std::f64::consts::FRAC_1_SQRT_2];

/// The gray of a column whose height has gradient `grad` (voxels per voxel): the light's
/// cosine on the surface's normal at its true slope, clamped at 0, times 255. A flat column is
/// `255 * LIGHT[2]`, 180.
pub fn shade(grad: [f64; 2]) -> u8 {
    let n = [-grad[0], -grad[1], 1.0];
    let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
    let cos = (n[0] * LIGHT[0] + n[1] * LIGHT[1] + n[2] * LIGHT[2]) / len;
    (cos.max(0.0) * 255.0).round() as u8
}

/// The hills' gradient at a column, voxels per voxel, from [`fbm2`]'s analytic Q16 gradient.
pub fn hills_gradient(seed: u64, p: [i32; 2]) -> [f64; 2] {
    fbm2(hills_seed(seed), &HILLS, HILLS_SHIFT, p)
        .grad
        .map(|g| g as f64 / 65536.0)
}

/// A hillshade: `width x height` gray pixels, one byte each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relief {
    /// Pixels a row: the region's width in columns.
    pub width: u32,
    /// Rows: the region's height in columns.
    pub height: u32,
    /// The grays, row by row from the region's north edge.
    pub pixels: Vec<u8>,
}

/// The hillshade of the hills of `seed` drawn with `noise`, over the columns `x..x + w`,
/// `y..y + h` of `region` (`[x, y, w, h]`).
pub fn draw(noise: Noise, seed: u64, region: [i32; 4]) -> Relief {
    let [x0, y0, w, h] = region;
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let mut pixels = vec![0u8; wu * hu];
    match noise {
        Noise::Gradient => {
            for j in 0..hu {
                for i in 0..wu {
                    let p = [x0 + i as i32, y0 + j as i32];
                    pixels[i + wu * (hu - 1 - j)] = shade(hills_gradient(seed, p));
                }
            }
        }
        Noise::Value => {
            // The heights over a one-column border, for the central differences.
            let s = hills_seed(seed);
            let stride = wu + 2;
            let mut z = vec![0i64; stride * (hu + 2)];
            for j in 0..hu + 2 {
                for i in 0..stride {
                    let p = [x0 + i as i32 - 1, y0 + j as i32 - 1];
                    z[i + stride * j] = value_fbm2(s, &HILLS, HILLS_SHIFT, p);
                }
            }
            for j in 0..hu {
                for i in 0..wu {
                    let at = |di: usize, dj: usize| z[i + di + stride * (j + dj)] as f64;
                    let grad = [
                        (at(2, 1) - at(0, 1)) / 2.0 / 65536.0,
                        (at(1, 2) - at(1, 0)) / 2.0 / 65536.0,
                    ];
                    pixels[i + wu * (hu - 1 - j)] = shade(grad);
                }
            }
        }
    }
    Relief {
        width: wu as u32,
        height: hu as u32,
        pixels,
    }
}

impl Relief {
    /// The hillshade encoded as an 8-bit grayscale PNG.
    pub fn png(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, self.width, self.height);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .and_then(|mut wr| wr.write_image_data(&self.pixels))
            .unwrap_or_else(|e| panic!("png: {e}"));
        out
    }
}
