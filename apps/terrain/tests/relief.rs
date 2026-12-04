//! The relief preview draws the hills: the PNG decodes at its size, and each gradient-noise
//! pixel is shaded by its column's analytic gradient, darker than a flat where the surface
//! faces away from the light. The example curve repeats by its rise, and plots.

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
        let (pixels, pw, ph) = decode(&relief::draw(noise, 1, REGION, None).png());
        assert_eq!((pw, ph), (w as u32, h as u32), "{noise:?}");
        assert_eq!(pixels.len(), (w * h) as usize, "{noise:?}");
    }

    let (pixels, ..) = decode(&relief::draw(Noise::Gradient, 1, REGION, None).png());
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

/// The example curve the relief's `--curve` takes.
const TERRACES: &str = include_str!("../assets/terraces.txt");

#[test]
fn a_repeating_curve_steps_by_its_rise() {
    let c = relief::parse_curve(TERRACES).expect("terraces.txt parses");
    let (p, r) = c.repeat().expect("terraces.txt repeats");
    let x0 = c.knots()[0].0;
    for x in x0 - p..x0 + 2 * p {
        assert_eq!(c.eval(x + p).0, c.eval(x).0 + r, "at {x}");
    }
}

#[test]
fn the_curve_plots() {
    let c = relief::parse_curve(TERRACES).expect("terraces.txt parses");
    let (pixels, w, h) = decode(&relief::plot(&c, 0, 48, 96, 64).png());
    assert_eq!((w, h), (96, 64));
    // Every column holds the curve, and the plot's corners are its range's: the bottom-left
    // pixel is the curve's at input 0 (output 0, the range's minimum), the top-right at 48.
    for i in 0..w as usize {
        assert!(
            (0..h as usize).any(|j| pixels[i + 96 * j] == 0),
            "column {i} is empty"
        );
    }
    assert_eq!(pixels[96 * 63], 0);
    assert_eq!(pixels[95], 0);
}
