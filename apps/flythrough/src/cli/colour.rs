//! `--colour-speckle off|on|A`, `--colour-drift on|off`, `--colour-drift-cell M` and
//! `--colour-ramp on|off`: the voxels' colour layers (ADR-0090) over the scene's preset rows
//! (`crate::colour_preset`).

use super::Args;
use super::flags::Parsing;
use super::table::Flag;

impl Args {
    /// The colour layers the flags turn on (`RenderSettings::colour`).
    pub(crate) fn colour_layers(&self) -> svet_render::ColourLayers {
        svet_render::ColourLayers {
            speckle: self.look.colour_speckle.is_some(),
            drift: self.look.colour_drift,
            drift_cell_m: self.look.colour_drift_cell,
            ao_ramp: self.look.colour_ramp,
        }
    }

    /// The scene's colour rows (`crate::colour_preset`), the ramp's colours from the scene's
    /// albedos; a material file that does not read leaves the table empty (the preset's
    /// grey), and the run's own load reports it.
    pub(crate) fn colour_rows(&self) -> Vec<(svet_world::MaterialId, svet_render::MaterialColour)> {
        let table = crate::materials::load(self.materials.as_deref())
            .and_then(|(file, _)| crate::materials::selection(self).compose(&file))
            .unwrap_or_default();
        crate::colour_preset(
            self.mode,
            self.look.colour_speckle.unwrap_or(crate::DEFAULT_SPECKLE),
            &table,
        )
    }
}

/// The colour layers' flags, after the look's.
pub(super) fn colour_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--colour-speckle"],
            "off|on|A",
            "the voxels' colour, layer 1: a fixed per-voxel speckle of four shades on the \
             scene's preset rows (the showcase's palette, the hills' grass and rock, the \
             cave's rock, ore and shell) at amplitude A, 0 to 0.3 (`on` is 0.2); the menu's `voxel colour` row names the layers on [off]",
            |p: &mut Parsing, v| {
                p.args.look.colour_speckle = match v.text {
                    "off" => None,
                    "on" => Some(crate::DEFAULT_SPECKLE),
                    t => {
                        let a: f32 = t.parse().map_err(|_| {
                            format!("--colour-speckle takes off, on or 0..0.3, not {t}")
                        })?;
                        if !(0.0..=0.3).contains(&a) {
                            return Err(format!("--colour-speckle {a} is outside 0..0.3"));
                        }
                        Some(a)
                    }
                };
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-drift"],
            "on|off",
            "the voxels' colour, layer 2: a world-space drift of hue and brightness over cells \
             of --colour-drift-cell metres on the scene's preset rows (the showcase's palette, \
             the hills' grass and rock, the cave's rock, ore and shell) [off]",
            |p: &mut Parsing, v| {
                p.args.look.colour_drift = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-drift-cell"],
            "M",
            "the drift's cell in metres, 16 to 64 [32]",
            |p: &mut Parsing, v| {
                let [lo, hi] = svet_render::DRIFT_CELL_RANGE_M;
                let m: f32 = v
                    .text
                    .parse()
                    .map_err(|_| format!("--colour-drift-cell takes {lo}..{hi}, not {}", v.text))?;
                if !(lo..=hi).contains(&m) {
                    return Err(format!("--colour-drift-cell {m} is outside {lo}..{hi}"));
                }
                p.args.look.colour_drift_cell = m;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-ramp"],
            "on|off",
            "the voxels' colour, layer 2's arm: the AO ramp, the preset rows' albedo picked \
             along a dark, mid and bright colour by the openness of the face's corners [off]",
            |p: &mut Parsing, v| {
                p.args.look.colour_ramp = v.on_off()?;
                Ok(())
            },
        ),
    ]
}
