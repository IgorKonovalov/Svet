//! The relief preview: a height field drawn as a hillshade, one gray pixel per column, without
//! a GPU. Row `j` of an image is column `y = Y + H - 1 - j`, so `+y` (north) points up as on a
//! map, and the light comes from the north-west at 45 degrees over the horizon.
//!
//! [`Noise::Gradient`] shades each column from its analytic gradient ([`crate::fbm2`]);
//! [`Noise::Value`] from the central difference of the value-noise height
//! ([`crate::value_fbm2`]), at Q16 voxels so the voxel steps do not show. The shading is
//! float: it writes an image, not a vector.
//!
//! A [`Shape`] warps the gradient-noise hills, erodes them and remaps the height in voxels
//! through a [`Curve`], in that order; the gradient follows by the chain rule. [`parse_curve`]
//! reads a curve from text, and [`plot`] draws one.

use svet_world::curve::{Curve, CurveKind};

use crate::erosion::Erosion;
use crate::fbm::{HILLS, HILLS_SHIFT, Height2, Octave, fbm2, hills_seed, value_fbm2};
use crate::warp::Warp;

/// What happens to the hills' height before it is shaded. The warp and the erosion apply to
/// [`Noise::Gradient`] only: value noise has no gradient to carry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shape<'a> {
    /// The octaves drawn, all of the hills' seed and shift; `None` is [`HILLS`].
    pub octaves: Option<&'a [Octave]>,
    /// The domain warp of the octaves' columns.
    pub warp: Option<Warp>,
    /// The erosion filter on the warped height.
    pub erosion: Option<&'a Erosion>,
    /// The remap of the eroded height, voxels in and out.
    pub curve: Option<&'a Curve>,
}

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

/// A Q16 height in voxels through `curve`: the output at the floored voxel input, Q16, and the
/// Q16 slope there.
fn remap(curve: Option<&Curve>, height: i64) -> (i64, i64) {
    match curve {
        Some(c) => {
            let (v, slope) = c.eval((height >> 16) as i32);
            (i64::from(v) << 16, slope)
        }
        None => (height, 1 << 16),
    }
}

/// The hillshade of the hills of `seed` drawn with `noise`, over the columns `x..x + w`,
/// `y..y + h` of `region` (`[x, y, w, h]`), the height remapped through `curve` if given.
pub fn draw(noise: Noise, seed: u64, region: [i32; 4], curve: Option<&Curve>) -> Relief {
    let shape = Shape {
        curve,
        ..Shape::default()
    };
    draw_shaped(noise, seed, region, &shape)
}

/// The hills' height at column `p` for a [`Shape`]'s warp, before the erosion and the curve.
pub fn hills_height(seed: u64, warp: Option<Warp>, p: [i32; 2]) -> Height2 {
    octaves_height(seed, &HILLS, warp, p)
}

/// [`hills_height`] with `octaves` in place of the hills'.
fn octaves_height(seed: u64, octaves: &[Octave], warp: Option<Warp>, p: [i32; 2]) -> Height2 {
    let fbm = |q| fbm2(hills_seed(seed), octaves, HILLS_SHIFT, q);
    warp.map_or_else(|| fbm(p), |w| w.height(p, fbm))
}

/// [`draw`] with the hills shaped by `shape`.
pub fn draw_shaped(noise: Noise, seed: u64, region: [i32; 4], shape: &Shape<'_>) -> Relief {
    let [x0, y0, w, h] = region;
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let mut pixels = vec![0u8; wu * hu];
    let curve = shape.curve;
    let octaves = shape.octaves.unwrap_or(&HILLS);
    match noise {
        Noise::Gradient => {
            let base = |p| octaves_height(seed, octaves, shape.warp, p);
            let mut eroder = shape.erosion.map(|e| e.over(base));
            for j in 0..hu {
                for i in 0..wu {
                    let p = [x0 + i as i32, y0 + j as i32];
                    let h = eroder.as_mut().map_or_else(|| base(p), |e| e.eroded(p));
                    let slope = remap(curve, h.height).1 as f64 / 65536.0;
                    let grad = h.grad.map(|g| g as f64 / 65536.0 * slope);
                    pixels[i + wu * (hu - 1 - j)] = shade(grad);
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
                    z[i + stride * j] = remap(curve, value_fbm2(s, octaves, HILLS_SHIFT, p)).0;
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

/// A curve from text: one `in out` knot a line, a `linear` or `smooth` line (smooth if
/// neither), an optional `repeat P R` line; `#` starts a comment.
///
/// # Errors
/// A line that does not parse, or a curve [`Curve::new`] refuses.
pub fn parse_curve(text: &str) -> Result<Curve, String> {
    let (mut knots, mut kind, mut repeat) = (Vec::new(), CurveKind::Smooth, None);
    for (n, line) in text.lines().enumerate() {
        let words: Vec<&str> = line
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let int = |w: &str| {
            w.parse::<i32>()
                .map_err(|e| format!("line {}: {w}: {e}", n + 1))
        };
        match words.as_slice() {
            [] => {}
            ["linear"] => kind = CurveKind::Linear,
            ["smooth"] => kind = CurveKind::Smooth,
            ["repeat", p, r] => repeat = Some((int(p)?, int(r)?)),
            [x, y] => knots.push((int(x)?, int(y)?)),
            _ => {
                return Err(format!(
                    "line {}: expected `in out`, `linear`, `smooth` or `repeat P R`",
                    n + 1
                ));
            }
        }
    }
    Curve::new(knots, kind, repeat).map_err(|e| e.to_string())
}

/// `curve` drawn as a `w x h` plot: black on white, inputs left to right over `lo..=hi`, the
/// outputs' range over them bottom to top, a vertical run joining each column to the last so
/// a riser stays connected, and each knot inside as a 3 x 3 gray square.
pub fn plot(curve: &Curve, lo: i32, hi: i32, w: u32, h: u32) -> Relief {
    let (wu, hu) = (w.max(2) as usize, h.max(2) as usize);
    let (min, max) = curve.range(lo, hi);
    let span = |a: i32, b: i32| (f64::from(b) - f64::from(a)).max(1.0);
    let row = |v: i32| {
        hu - 1 - ((f64::from(v - min) / span(min, max) * (hu - 1) as f64) as usize).min(hu - 1)
    };
    let col = |x: i32| (f64::from(x - lo) / span(lo, hi) * (wu - 1) as f64).round() as usize;
    let at = |i: usize| lo + (i as f64 / (wu - 1) as f64 * f64::from(hi - lo)).round() as i32;
    let mut pixels = vec![255u8; wu * hu];
    for &(kx, ky) in curve.knots() {
        if (lo..=hi).contains(&kx) {
            let (c, r) = (col(kx), row(ky));
            for (cc, rr) in (0..9).map(|k| (c + k % 3, r + k / 3)) {
                if (1..=wu).contains(&cc) && (1..=hu).contains(&rr) {
                    pixels[cc - 1 + wu * (rr - 1)] = 160;
                }
            }
        }
    }
    let mut last = row(curve.eval(lo).0);
    for i in 0..wu {
        let r = row(curve.eval(at(i)).0);
        for rr in r.min(last)..=r.max(last) {
            pixels[i + wu * rr] = 0;
        }
        last = r;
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
