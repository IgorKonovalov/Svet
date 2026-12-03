//! The voxels' colour layers in words (ADR-0090): the HUD's look row and the menu's `voxel
//! colour`, `speckle amount`, `drift amount`, `drift octave` and `voxel grain` rows, the steps
//! those rows make, and the rows the frame draws ([`drawn_rows`]).

use std::fmt::Write as _;

use super::Modes;

/// The uniform speckle amplitudes the menu's `speckle amount` row steps through after the
/// rows' own picks, and back to the picks after the last.
pub const SPECKLE_STEPS: [f32; 4] = [0.05, 0.1, 0.2, 0.3];

/// The drift amounts the menu's `drift amount` row steps through, from the last back to the
/// first ([`crate::PRESET_DRIFT_AMOUNT`] among them).
pub const DRIFT_STEPS: [f32; 3] = [0.3, 0.5, 0.7];

/// The colour rows the frame draws: [`Modes::colour_rows`] with [`Modes::speckle`] (when set)
/// as every row's speckle, and the drift's two words scaled by [`Modes::drift_amount`] over
/// [`crate::PRESET_DRIFT_AMOUNT`] (the rows carry the preset's).
pub fn drawn_rows(
    m: &Modes,
) -> Vec<(
    svet_world::MaterialId,
    svet_render::settings::MaterialColour,
)> {
    let k = m.drift_amount / crate::PRESET_DRIFT_AMOUNT;
    m.colour_rows
        .iter()
        .map(|&(id, row)| {
            let mut r = row;
            if let Some(a) = m.speckle {
                r.speckle = a;
            }
            r.drift = row.drift.map(|w| w * k);
            (id, r)
        })
        .collect()
}

/// The menu's `voxel colour` row: the colour layers on, joined by ` + ` (`colour: speckle +
/// drift 48 m + ramp + grain`, the drift with its cell; the amounts, the octave and the grain's
/// band on their own rows, so the row holds within the menu's words at any setting), or
/// `colour: off`. The look row's words ([`write_colour_words`] with the amounts) name the same
/// layers.
pub fn colour_words(m: &Modes) -> String {
    let mut out = String::new();
    write_colour_words(&mut out, m, false);
    out
}

/// The colour words, appended to `out`: the look row's with `detail` (the speckle with its
/// amplitude, `speckle 0.05-0.1` for the rows' picks; the drift with its amount and cell,
/// `drift 0.5@48 m`, and `octave 6 m` after it while the second octave is on; the grain with
/// its cells a voxel and fade band, `grain 4@8-16px`), [`colour_words`] without. Writes in
/// place: the HUD allocates nothing after its first frame.
pub fn write_colour_words(out: &mut String, m: &Modes, detail: bool) {
    let c = m.colour;
    out.push_str("colour: ");
    let mut sep = "";
    if c.speckle {
        out.push_str("speckle");
        if detail {
            out.push(' ');
            write_speckle(out, m);
        }
        sep = " + ";
    }
    if c.drift {
        out.push_str(sep);
        if detail {
            let _ = write!(out, "drift {}@{} m", m.drift_amount, c.drift_cell_m);
        } else {
            let _ = write!(out, "drift {} m", c.drift_cell_m);
        }
        if detail && c.drift_octave {
            out.push_str(" + ");
            write_octave(out, c);
        }
        sep = " + ";
    }
    if c.ao_ramp {
        let _ = write!(out, "{sep}ramp");
        sep = " + ";
    }
    if c.grain {
        out.push_str(sep);
        if detail {
            write_grain(out, c);
        } else {
            out.push_str("grain");
        }
    } else if sep.is_empty() {
        out.push_str("off");
    }
}

/// The speckle's amplitude in words: [`Modes::speckle`] when set; else the rows' picks, their
/// least and greatest (`0.05-0.1`, one value when they agree), or `picked` with no row.
fn write_speckle(out: &mut String, m: &Modes) {
    if let Some(a) = m.speckle {
        let _ = write!(out, "{a}");
        return;
    }
    let picks = m.colour_rows.iter().map(|(_, r)| r.speckle);
    let lo = picks.clone().fold(f32::INFINITY, f32::min);
    let hi = picks.fold(f32::NEG_INFINITY, f32::max);
    if !lo.is_finite() {
        out.push_str("picked");
    } else if lo == hi {
        let _ = write!(out, "{lo}");
    } else {
        let _ = write!(out, "{lo}-{hi}");
    }
}

/// The drift's second octave in words: `octave 6 m`.
fn write_octave(out: &mut String, _c: svet_render::settings::ColourLayers) {
    let _ = write!(
        out,
        "octave {} m",
        svet_render::settings::DRIFT_OCTAVE_CELL_M
    );
}

/// The grain in words as the look row names it: `grain 4@8-16px`, its cells a voxel and its
/// fade band (`ColourLayers::grain_band`, the low end held at twice the cells).
fn write_grain(out: &mut String, c: svet_render::settings::ColourLayers) {
    let [lo, hi] = c.grain_band();
    let _ = write!(out, "grain {}@{lo}-{hi}px", c.grain_cells());
}

/// The menu's `voxel grain` row: `grain 4@8-16px` while the grain is on (the words the look
/// row names it by), `grain off` while it is off.
pub fn grain_words(c: svet_render::settings::ColourLayers) -> String {
    let mut out = String::new();
    if c.grain {
        write_grain(&mut out, c);
    } else {
        out.push_str("grain off");
    }
    out
}

/// The menu's `speckle amount` row: `speckle 0.1` for a uniform amplitude, `speckle 0.05-0.1`
/// for the rows' own picks (the look row's words).
pub fn speckle_words(m: &Modes) -> String {
    let mut out = String::from("speckle ");
    write_speckle(&mut out, m);
    out
}

/// The step after `a`: the rows' picks (none) go to the first of [`SPECKLE_STEPS`], each step
/// to the next, the last back to the picks.
pub fn next_speckle(a: Option<f32>) -> Option<f32> {
    match a {
        None => Some(SPECKLE_STEPS[0]),
        Some(a) => SPECKLE_STEPS.into_iter().find(|&s| s > a + 1e-3),
    }
}

/// The menu's `speckle amount` step: [`next_speckle`] on `m`'s amplitude, and the speckle on,
/// so the look row names the amplitude set.
pub fn step_speckle(m: &mut Modes) {
    m.speckle = next_speckle(m.speckle);
    m.colour.speckle = true;
}

/// The menu's `drift amount` row: `drift 0.5`, the drift's brightness amount (the look row
/// names it before the cell, `drift 0.5@48 m`).
pub fn drift_amount_words(m: &Modes) -> String {
    format!("drift {}", m.drift_amount)
}

/// The next of [`DRIFT_STEPS`] above `a`, from the last back to the first.
pub fn next_drift_amount(a: f32) -> f32 {
    DRIFT_STEPS
        .into_iter()
        .find(|&s| s > a + 1e-3)
        .unwrap_or(DRIFT_STEPS[0])
}

/// The menu's `drift amount` step: [`next_drift_amount`] on `m`'s amount, and the drift on.
pub fn step_drift_amount(m: &mut Modes) {
    m.drift_amount = next_drift_amount(m.drift_amount);
    m.colour.drift = true;
}

/// The menu's `drift octave` row: `octave 6 m` while the drift's second octave is on (the
/// look row's words), `octave off` while it is off.
pub fn octave_words(c: svet_render::settings::ColourLayers) -> String {
    let mut out = String::new();
    if c.drift_octave {
        write_octave(&mut out, c);
    } else {
        out.push_str("octave off");
    }
    out
}

/// The menu's `drift octave` step: the second octave on and off; turning it on turns the
/// drift on too, as the octave is the drift's.
pub fn step_octave(m: &mut Modes) {
    m.colour.drift_octave = !m.colour.drift_octave;
    if m.colour.drift_octave {
        m.colour.drift = true;
    }
}

/// The `voxel colour` row's next layers: off, speckle, drift, ramp, speckle + drift, speckle +
/// drift + ramp, then off again; a set off the cycle goes to off. The drift's cell and octave
/// and the grain (the `voxel grain` row's, `--colour-grain`, the profile's) are kept.
pub fn next_colour(c: svet_render::settings::ColourLayers) -> svet_render::settings::ColourLayers {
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
    svet_render::settings::ColourLayers {
        speckle: next.0,
        drift: next.1,
        ao_ramp: next.2,
        ..c
    }
}
