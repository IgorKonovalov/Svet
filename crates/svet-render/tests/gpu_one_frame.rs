//! The `one_frame` example's `render` on the software adapter (lavapipe), the adapter its
//! hash is pinned on, through the device helper the example's `main` opens it with.

use svet_render::{DeviceError, DevicePreference, test_support};

#[allow(
    dead_code,
    reason = "the example's `main` writes a file; the test calls its `render`"
)]
#[path = "../examples/one_frame.rs"]
mod example;

/// The seed the example's `main` renders with.
const SEED: u64 = 7;

/// FNV-1a over the image's bytes: [`IMAGE_HASH`] is pinned on lavapipe.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The image of seed [`SEED`] on lavapipe (Plan 0153 close fix: still-camera temporal/FSR 2
/// accumulation with restored 1:1 variance box, mean luma 138.16/255, centre `[86, 71, 53, 255]`).
const IMAGE_HASH: u64 = 0x4a76_36f7_21b6_e166;

/// The room under its panel at 320 x 180 on lavapipe: the image's mean luma (Rec. 709 weights
/// over the stored bytes) is over 8 of 255, its centre pixel is not black (the colour a ray
/// that hits nothing gets with no sky; the room is closed), and its bytes hash to
/// [`IMAGE_HASH`].
#[test]
fn the_example_renders_a_lit_box() {
    let (device, queue) = match svet_render::headless_device(DevicePreference::Software) {
        Ok(dq) => dq,
        Err(DeviceError::NoAdapter(_)) if !test_support::software_required() => {
            println!("skipped: no software adapter");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let image = example::render(&device, &queue, SEED).expect("the room fits");
    let [w, h] = example::SIZE.map(|c| c as usize);
    assert_eq!(image.len(), w * h * 4);
    let luma =
        |p: &[u8]| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
    let mean = image.chunks(4).map(luma).sum::<f64>() / (w * h) as f64;
    let center = &image[(h / 2 * w + w / 2) * 4..][..4];
    let hash = fnv(&image);
    println!("mean luma {mean:.2} of 255, centre {center:?}, hash {hash:#018x}");
    assert!(mean > 8.0, "mean luma {mean:.2}");
    assert_ne!(center[..3], [0, 0, 0], "the centre pixel is black");
    assert_eq!(hash, IMAGE_HASH, "the image's hash on lavapipe");
}
