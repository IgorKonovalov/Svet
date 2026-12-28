//! CPU top-down elevation and hillshade PNG preview helpers for `apps/nepal` (`Plan 0203`).

use std::path::Path;

use crate::NepalSource;

/// Renders a shaded top-down overview PNG covering `half_extent_vox` around `center_xy`.
pub fn write_overview_png(
    source: &NepalSource,
    center_xy: [i32; 2],
    half_extent_vox: i32,
    size: u32,
    path: &Path,
) -> Result<(), String> {
    let w = size as usize;
    let mut rgb = vec![0u8; w * w * 3];
    let step = (2 * half_extent_vox).max(1) as f32 / (w.max(1) as f32);
    for py in 0..w {
        let wy = center_xy[1] + half_extent_vox - ((py as f32 + 0.5) * step) as i32;
        for px in 0..w {
            let wx = center_xy[0] - half_extent_vox + ((px as f32 + 0.5) * step) as i32;
            let s = source.dem_sample(wx, wy);
            let gx = s.grad_q8[0] as f32 / 256.0;
            let gy = s.grad_q8[1] as f32 / 256.0;
            let inv = 1.0 / (gx * gx + gy * gy + 1.0).sqrt();
            // Sun from south-east at ~35 deg elevation.
            let ndotl = ((-gx * 0.57 - gy * 0.57 + 0.59) * inv).clamp(0.18, 1.0);
            let elev_m = (crate::DATUM_ASL_M as f32) + (s.z_vox as f32) * 0.1;
            let base = if elev_m >= 5_400.0 {
                [230.0, 236.0, 244.0]
            } else if elev_m >= 4_600.0 {
                [142.0, 140.0, 134.0]
            } else {
                [108.0, 114.0, 82.0]
            };
            let idx = (py * w + px) * 3;
            for c in 0..3 {
                rgb[idx + c] = (base[c] * ndotl).clamp(0.0, 255.0) as u8;
            }
        }
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size, size);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())
}
