//! The voxels' colour layers in words (ADR-0090): the HUD's look row and the menu's `voxel
//! colour`, `voxel grain` and `speckle amount` rows, and the steps those rows make.

use std::fmt::Write as _;

/// The speckle amplitudes the menu's `speckle amount` row steps through.
pub const SPECKLE_STEPS: [f32; 3] = [0.1, 0.2, 0.3];

/// The menu's `voxel colour` row: the colour layers on, joined by ` + ` (`colour: speckle 0.2
/// + drift 32 m + ramp + grain`, the speckle with its amplitude `speckle`, the drift with its
/// cell; the grain bare, its cells and band on the `voxel grain` row, so the row holds within
/// the menu's words at any setting), or `colour: off`. The look row's words
/// ([`write_colour_words`] with the band) start with these.
pub fn colour_words(c: svet_render::ColourLayers, speckle: f32) -> String {
    let mut out = String::new();
    write_colour_words(&mut out, c, speckle, false);
    out
}

/// The colour words, appended to `out`: the look row's with `band` (the grain with its cells
/// a voxel and fade band, `grain 4@8-16px`), [`colour_words`] without (the grain bare).
pub fn write_colour_words(
    out: &mut String,
    c: svet_render::ColourLayers,
    speckle: f32,
    band: bool,
) {
    out.push_str("colour: ");
    let mut sep = "";
    if c.speckle {
        let _ = write!(out, "speckle {speckle}");
        sep = " + ";
    }
    if c.drift {
        let _ = write!(out, "{sep}drift {} m", c.drift_cell_m);
        sep = " + ";
    }
    if c.ao_ramp {
        let _ = write!(out, "{sep}ramp");
        sep = " + ";
    }
    if c.grain {
        out.push_str(sep);
        if band {
            write_grain(out, c);
        } else {
            out.push_str("grain");
        }
    } else if sep.is_empty() {
        out.push_str("off");
    }
}

/// The grain in words as the look row names it: `grain 4@8-16px`, its cells a voxel and its
/// fade band (`ColourLayers::grain_band`, the low end held at twice the cells).
fn write_grain(out: &mut String, c: svet_render::ColourLayers) {
    let [lo, hi] = c.grain_band();
    let _ = write!(out, "grain {}@{lo}-{hi}px", c.grain_cells());
}

/// The menu's `voxel grain` row: `grain 4@8-16px` while the grain is on (the words the look
/// row names it by), `grain off` while it is off.
pub fn grain_words(c: svet_render::ColourLayers) -> String {
    let mut out = String::new();
    if c.grain {
        write_grain(&mut out, c);
    } else {
        out.push_str("grain off");
    }
    out
}

/// The menu's `speckle amount` row: `speckle 0.2`, the amplitude on the scene's preset rows.
pub fn speckle_words(speckle: f32) -> String {
    format!("speckle {speckle}")
}

/// The next of [`SPECKLE_STEPS`] above `a`, from the last back to the first.
pub fn next_speckle(a: f32) -> f32 {
    SPECKLE_STEPS
        .into_iter()
        .find(|&s| s > a + 1e-3)
        .unwrap_or(SPECKLE_STEPS[0])
}

/// The menu's `speckle amount` step: the next of [`SPECKLE_STEPS`] on `m`'s amplitude and
/// every one of its colour rows, and the speckle on, so the look row names the amplitude set.
pub fn step_speckle(m: &mut super::Modes) {
    m.speckle = next_speckle(m.speckle);
    for (_, row) in &mut m.colour_rows {
        row.speckle = m.speckle;
    }
    m.colour.speckle = true;
}

/// The `voxel colour` row's next layers: off, speckle, drift, ramp, speckle + drift, speckle +
/// drift + ramp, then off again; a set off the cycle goes to off. The drift's cell and the
/// grain (the `voxel grain` row's, `--colour-grain`, the profile's) are kept.
pub fn next_colour(c: svet_render::ColourLayers) -> svet_render::ColourLayers {
    const CYCLE: [(bool, bool, bool); 6] = [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
        (true, true, true),
    ];
    let now = (c.speckle, c.drift, c.ao_ramp);
    let next = CYCLE
        .iter()
        .position(|&s| s == now)
        .map_or(CYCLE[0], |i| CYCLE[(i + 1) % CYCLE.len()]);
    svet_render::ColourLayers {
        speckle: next.0,
        drift: next.1,
        ao_ramp: next.2,
        ..c
    }
}
