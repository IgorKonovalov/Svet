//! The relief preview draws the hills: the PNG decodes at its size, and each gradient-noise
//! pixel is shaded by its column's analytic gradient, darker than a flat where the surface
//! faces away from the light.

use terrain::relief::{self, LIGHT, Noise};

const REGION: [i32; 4] = [-128, -128, 256, 256];

/// Decodes an 8-bit grayscale PNG into its pixels, width and height.
fn decode(bytes: &[u8]) -> (Vec<u8>, u32, u32) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("png info");
    let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut buf).expect("png frame");
    buf.truncate(info.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (buf, info.width, info.height)
}

#[test]
fn the_relief_draws_the_hills() {
    let [x0, y0, w, h] = REGION;
    for noise in [Noise::Value, Noise::Gradient] {
        let (pixels, pw, ph) = decode(&relief::draw(noise, 1, REGION).png());
        assert_eq!((pw, ph), (w as u32, h as u32), "{noise:?}");
        assert_eq!(pixels.len(), (w * h) as usize, "{noise:?}");
    }

    let (pixels, ..) = decode(&relief::draw(Noise::Gradient, 1, REGION).png());
    let flat = relief::shade([0.0, 0.0]);
    assert_eq!(flat, 180);
    // The oracle: the gradient's component along the light's horizontal direction. Uphill
    // toward the light, the surface faces away from it, and its cosine is under the flat's
    // whatever the slope. A margin of 0.01 voxels per voxel keeps the u8 rounding from tying
    // with the flat. A surface leaning toward the light reads brighter only when it leans
    // enough to beat the tilt, so the other side is counted, not asserted per column.
    let (mut away, mut brighter) = (0, 0);
    for j in 0..h {
        for i in 0..w {
            let p = [x0 + i, y0 + j];
            let g = relief::hills_gradient(1, p);
            let px = pixels[(i + w * (h - 1 - j)) as usize];
            let along = g[0] * LIGHT[0] + g[1] * LIGHT[1];
            if along > 0.01 {
                assert!(
                    px < flat,
                    "column {p:?} faces away (gradient {g:?}) but reads {px}"
                );
                away += 1;
            } else if px > flat {
                brighter += 1;
            }
        }
    }
    println!(
        "relief: {away} columns face away from the light, {brighter} read brighter than a flat"
    );
    assert!(
        away >= 1000 && brighter >= 1000,
        "away {away}, brighter {brighter}"
    );
}
