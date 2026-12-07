//! The `streamed` example's `run` on the software adapter (lavapipe), through the device helper
//! the example's `main` opens it with.

use svet_render::{DeviceError, DevicePreference, test_support};

#[allow(
    dead_code,
    reason = "the example's `main` prints its end; the test calls its `run`"
)]
#[path = "../examples/streamed.rs"]
mod example;

/// The frames the example's `main` allows.
const MAX_FRAMES: u32 = 3000;

/// The streamed terraces on lavapipe: the loop ends before its frame cap with the camera's
/// chunk resident full and holding a block of baked light (`run` gives a frame only then).
#[test]
fn the_example_ends_with_the_cameras_chunk_resident_and_lit() {
    let (device, queue) = match svet_render::headless_device(DevicePreference::Software) {
        Ok(dq) => dq,
        Err(DeviceError::NoAdapter(_)) if !test_support::software_required() => {
            println!("skipped: no software adapter");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let lit_at = example::run(&device, &queue, MAX_FRAMES).expect("the terraces stream");
    println!("resident and lit at frame {lit_at:?}");
    assert!(
        lit_at.is_some_and(|f| f < MAX_FRAMES),
        "the camera's chunk was not resident and lit within {MAX_FRAMES} frames"
    );
}
