//! GPU-free authoring preview for the tropical atoll: renders a rectangular XY region into
//! `bathymetry.png` (seabed/motu elevation grey), `water_tint.png` (bilinearly interpolated
//! 4-corner turquoise-to-cobalt water tint with dry sand/limestone islands overlaid) and
//! `slice.png` (sRGB material albedo slice at fixed `z`, `AIR` black). Row `j` corresponds to
//! `y = y0 + (h - 1 - j) * step` so `+y` points north/up.

use std::path::{Path, PathBuf};

use svet_world::{AIR, CHUNK_EDGE, MaterialId, MaterialTable, WorldSource};

use crate::{Atoll, AtollSource, SEA_LEVEL_Z};

/// Three GPU-free authoring preview images over a sampled XY region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub width: u32,
    pub height: u32,
    /// `1 B/px` greyscale seabed and island elevation (`Atoll::z_range`).
    pub bathymetry: Vec<u8>,
    /// `3 B/px` RGB bilinear 4-corner `water_tint` grading (dry islands shown in surface albedo).
    pub water_tint: Vec<u8>,
    /// `3 B/px` RGB material slice at fixed `z` (`AIR` black).
    pub slice: Vec<u8>,
}

/// Normalizes elevation `z` across `atoll.z_range()` into `0..=255`.
pub fn bathymetry_gray(atoll: &Atoll, z: i32) -> u8 {
    let (lo, hi) = atoll.z_range();
    let span = i64::from(hi - lo).max(1);
    let v = (i64::from(z) - i64::from(lo)).clamp(0, span);
    (v * 255 / span) as u8
}

/// Encodes `table` row `m`'s linear albedo into sRGB `[u8; 3]`, with [`AIR`] black.
pub fn row_color(table: &MaterialTable, m: MaterialId) -> [u8; 3] {
    if m == AIR {
        return [0; 3];
    }
    let encode_ch = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    table
        .get(m)
        .map_or([255, 0, 255], |r| r.albedo.map(encode_ch))
}

/// Bilinearly samples `source.water_tint` at world voxel `(x, y)` as `[r, g, b]` (`u8`).
pub fn sample_water_tint_rgb(source: &impl WorldSource, x: i32, y: i32) -> [u8; 3] {
    let cx = x.div_euclid(CHUNK_EDGE);
    let cy = y.div_euclid(CHUNK_EDGE);
    let fx = i32::from(x.rem_euclid(CHUNK_EDGE) as u16);
    let fy = i32::from(y.rem_euclid(CHUNK_EDGE) as u16);
    let corners = source.water_tint([cx, cy]);
    std::array::from_fn(|k| {
        let c00 = i32::from(corners[0][k]);
        let c10 = i32::from(corners[1][k]);
        let c01 = i32::from(corners[2][k]);
        let c11 = i32::from(corners[3][k]);
        let top = c00 * (CHUNK_EDGE - fx) + c10 * fx;
        let bot = c01 * (CHUNK_EDGE - fx) + c11 * fx;
        ((top * (CHUNK_EDGE - fy) + bot * fy + 2048) / (CHUNK_EDGE * CHUNK_EDGE)) as u8
    })
}

/// Draws [`Preview`] over `region = [x0, y0, width, height]` sampled every `step` voxels, with
/// `slice` taken at world `z`.
pub fn draw_stepped(
    source: &AtollSource,
    table: &MaterialTable,
    region: [i32; 4],
    step: i32,
    z: i32,
) -> Preview {
    let [x0, y0, w, h] = region;
    let (wu, hu, step) = (w.max(0) as usize, h.max(0) as usize, step.max(1));
    let mut bathymetry = vec![0u8; wu * hu];
    let mut water_tint = vec![0u8; wu * hu * 3];
    let mut slice = vec![0u8; wu * hu * 3];

    for j in 0..hu {
        let y = y0 + (j as i32) * step;
        let row = hu - 1 - j;
        for i in 0..wu {
            let x = x0 + (i as i32) * step;
            let px = i + wu * row;
            let col = source.atoll.column(x, y);
            bathymetry[px] = bathymetry_gray(&source.atoll, col.bed_z);

            let tint_rgb = if col.bed_z > SEA_LEVEL_Z {
                row_color(table, col.material(col.bed_z, &source.rows))
            } else {
                sample_water_tint_rgb(source, x, y)
            };
            water_tint[3 * px..3 * px + 3].copy_from_slice(&tint_rgb);

            let m = source.material([x, y, z]);
            slice[3 * px..3 * px + 3].copy_from_slice(&row_color(table, m));
        }
    }

    Preview {
        width: wu as u32,
        height: hu as u32,
        bathymetry,
        water_tint,
        slice,
    }
}

/// Draws a 1-voxel-per-pixel [`Preview`] over `region = [x0, y0, width, height]` at slice `z`.
pub fn draw(source: &AtollSource, table: &MaterialTable, region: [i32; 4], z: i32) -> Preview {
    draw_stepped(source, table, region, 1, z)
}

/// Top-down hill-shaded RGB PNG over `region = [x0, y0, w, h]` sampled every `step` voxels.
pub fn surface_png(
    source: &AtollSource,
    table: &MaterialTable,
    region: [i32; 4],
    step: i32,
) -> Vec<u8> {
    let [x0, y0, w, h] = region;
    let (wu, hu, step) = (w.max(0) as usize, h.max(0) as usize, step.max(1));
    let mut beds = vec![0i32; (wu + 1) * (hu + 1)];
    for j in 0..=hu {
        for i in 0..=wu {
            let (x, y) = (x0 + i as i32 * step, y0 + j as i32 * step);
            beds[i + (wu + 1) * j] = source.atoll.column(x, y).bed_z;
        }
    }
    let mut rgb = vec![0u8; wu * hu * 3];
    for j in 0..hu {
        for i in 0..wu {
            let (x, y) = (x0 + i as i32 * step, y0 + j as i32 * step);
            let col = source.atoll.column(x, y);
            let base = if col.bed_z > SEA_LEVEL_Z {
                row_color(table, col.material(col.bed_z, &source.rows))
            } else {
                sample_water_tint_rgb(source, x, y)
            };
            let b = |a: usize, c: usize| beds[a + (wu + 1) * c] as f32;
            let dx = (b(i + 1, j) - b(i, j)) / step as f32;
            let dy = (b(i, j + 1) - b(i, j)) / step as f32;
            let inv = 1.0 / (dx * dx + dy * dy + 1.0).sqrt();
            let ndotl = (-dx * 0.52 + dy * 0.52 + 0.68) * inv;
            let lit = if ndotl > 0.0 { ndotl } else { 0.0 };
            let shade = (0.42 + 0.68 * lit).clamp(0.35, 1.12);
            let px = 3 * (i + wu * (hu - 1 - j));
            for k in 0..3 {
                rgb[px + k] = (f32::from(base[k]) * shade).clamp(0.0, 255.0) as u8;
            }
        }
    }
    encode(wu as u32, hu as u32, &rgb, png::ColorType::Rgb)
}

/// Encodes `width x height` raw pixels (`Grayscale` or `Rgb`) as an 8-bit PNG.
pub fn encode(width: u32, height: u32, data: &[u8], color: png::ColorType) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut wr| wr.write_image_data(data))
        .unwrap_or_else(|e| panic!("png: {e}"));
    out
}

impl Preview {
    /// Encodes `bathymetry.png`, `water_tint.png` and `slice.png`.
    pub fn pngs(&self) -> [(&'static str, Vec<u8>); 3] {
        let (w, h) = (self.width, self.height);
        [
            (
                "bathymetry.png",
                encode(w, h, &self.bathymetry, png::ColorType::Grayscale),
            ),
            (
                "water_tint.png",
                encode(w, h, &self.water_tint, png::ColorType::Rgb),
            ),
            ("slice.png", encode(w, h, &self.slice, png::ColorType::Rgb)),
        ]
    }

    /// Writes [`Preview::pngs`] into `dir` (creating `dir` if needed).
    pub fn write(&self, dir: &Path) -> std::io::Result<Vec<PathBuf>> {
        std::fs::create_dir_all(dir)?;
        self.pngs()
            .into_iter()
            .map(|(name, bytes)| {
                let p = dir.join(name);
                std::fs::write(&p, bytes).map(|()| p)
            })
            .collect()
    }
}
