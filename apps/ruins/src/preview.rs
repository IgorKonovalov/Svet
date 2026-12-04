//! The authoring preview: a source drawn as three images without a GPU, one pixel per column
//! of a region. `height` is grey by the top voxel's z (water and ruins included) between
//! the shape's [`Canyon::z_low`] (black) and [`Canyon::z_high`] (white); `slope` grey by the surface's
//! height difference to the `+x` and `+y` neighbours, `|dx| + |dy|` voxels, capped at 255;
//! `slice` the material at one `z`, each row its albedo in sRGB and air black. Row `j` of an
//! image is column `y = Y + H - 1 - j`, so `+y` points up as on a map.

use std::path::{Path, PathBuf};

use crate::RuinsSource;
use crate::canyon::Canyon;
use svet_world::{AIR, MaterialId, MaterialTable};

/// The three images of one region: `width x height` pixels, the greys one byte a pixel, the
/// slice three.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub heights: Vec<u8>,
    pub slope: Vec<u8>,
    pub slice: Vec<u8>,
}

/// The grey of surface height `z` on `canyon`.
pub fn height_gray(canyon: &Canyon, z: i32) -> u8 {
    let (lo, hi) = (canyon.z_low(), canyon.z_high());
    let span = i64::from(hi - lo);
    let v = (i64::from(z) - i64::from(lo)).clamp(0, span);
    (v * 255 / span) as u8
}

/// The slice's colour of row `m` of `table`: its albedo encoded to sRGB, air black.
pub fn row_color(table: &MaterialTable, m: MaterialId) -> [u8; 3] {
    if m == AIR {
        return [0; 3];
    }
    let encode = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    table.get(m).map_or([255, 0, 255], |r| r.albedo.map(encode))
}

/// The preview of `source` over the columns `x..x + w`, `y..y + h` of `region` (`[x, y, w,
/// h]`), the slice at `z`, the colors from `table`.
pub fn draw(source: &RuinsSource, table: &MaterialTable, region: [i32; 4], z: i32) -> Preview {
    let [x0, y0, w, h] = region;
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let mut sites = source.sites();
    // The surface over one more column along +x and +y, for the slope.
    let mut surface = vec![0i32; (wu + 1) * (hu + 1)];
    let mut slice = vec![0u8; wu * hu * 3];
    for j in 0..=hu {
        for i in 0..=wu {
            let (x, y) = (x0 + i as i32, y0 + j as i32);
            surface[i + (wu + 1) * j] = sites.top(x, y);
            if i < wu && j < hu {
                let px = i + wu * (hu - 1 - j);
                let site = sites.site(x, y);
                let m = if site.ruin([x, y, z]) {
                    source.rows.stone
                } else {
                    site.column(&source.canyon, x, y).material(z, &source.rows)
                };
                slice[3 * px..3 * px + 3].copy_from_slice(&row_color(table, m));
            }
        }
    }
    let mut heights = vec![0u8; wu * hu];
    let mut slope = vec![0u8; wu * hu];
    for j in 0..hu {
        for i in 0..wu {
            let s = |i: usize, j: usize| surface[i + (wu + 1) * j];
            let px = i + wu * (hu - 1 - j);
            heights[px] = height_gray(&source.canyon, s(i, j));
            let d = (s(i + 1, j) - s(i, j)).abs() + (s(i, j + 1) - s(i, j)).abs();
            slope[px] = d.min(255) as u8;
        }
    }
    Preview {
        width: wu as u32,
        height: hu as u32,
        heights,
        slope,
        slice,
    }
}

/// `data` (`width x height`, grey or RGB by `color`) encoded as a PNG.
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
    /// The three PNGs, as `height.png`, `slope.png` and `slice.png`, in that order.
    pub fn pngs(&self) -> [(&'static str, Vec<u8>); 3] {
        let (w, h) = (self.width, self.height);
        [
            (
                "height.png",
                encode(w, h, &self.heights, png::ColorType::Grayscale),
            ),
            (
                "slope.png",
                encode(w, h, &self.slope, png::ColorType::Grayscale),
            ),
            ("slice.png", encode(w, h, &self.slice, png::ColorType::Rgb)),
        ]
    }

    /// Writes [`Preview::pngs`] into `dir`, made if missing; the paths written.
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
