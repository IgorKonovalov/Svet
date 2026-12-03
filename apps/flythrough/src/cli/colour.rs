//! `--colour-speckle off|on|A`, `--colour-drift on|off`, `--colour-drift-cell M`,
//! `--colour-drift-octave on|off`, `--colour-drift-amount A` and `--colour-ramp on|off`, `--colour-grain on|off`, `--colour-grain-px LO,HI` and
//! `--colour-grain-cells C`: the voxels' colour layers (ADR-0090) over the scene's preset rows
//! (`crate::colour_preset`).

use super::Args;
use super::flags::Parsing;
use super::table::Flag;

/// The voxels' colour flags on the scene's preset rows (`crate::colour_preset`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColourArgs {
    /// The layers, the profile's: `--colour-speckle off|on|A`, `--colour-drift on|off`,
    /// `--colour-drift-cell M` (16 to 64), `--colour-drift-octave on|off`, `--colour-ramp
    /// on|off`, `--colour-grain on|off` (off in every profile), `--colour-grain-px LO,HI`,
    /// `--colour-grain-cells C`.
    pub(crate) layers: svet_render::settings::ColourLayers,
    /// `--colour-speckle A`: the speckle's amplitude on every preset row; none for each row's
    /// own pick.
    pub(crate) speckle_amount: Option<f32>,
    /// `--colour-drift-amount A`: the drift's brightness amount on every preset row.
    pub(crate) drift_amount: f32,
}

impl Args {
    /// The HUD's colour modes at the start: the layers, the scene's rows and the amounts; and
    /// the bloom's, the look row's other render settings.
    pub(crate) fn colour_modes(&self, m: &mut crate::hud::Modes) {
        m.bloom = self.look.bloom;
        m.colour = self.colour_layers();
        m.colour_rows = self.colour_rows();
        m.speckle = self.look.colour.speckle_amount;
        m.drift_amount = self.look.colour.drift_amount;
    }

    /// The colour layers the flags turn on (`RenderSettings::colour`).
    pub(crate) fn colour_layers(&self) -> svet_render::settings::ColourLayers {
        self.look.colour.layers
    }

    /// Sets the colour layers' flags to `c`'s (a profile's seed; the profile cycle's step).
    pub(crate) fn set_colour_layers(&mut self, c: svet_render::settings::ColourLayers) {
        self.look.colour.layers = c;
    }

    /// The scene's colour rows at the owner's picks (`crate::colour_preset`), the ramp's colours from the scene's
    /// albedos; a material file that does not read leaves the table empty (the preset's
    /// grey), and the run's own load reports it.
    pub(crate) fn colour_rows(
        &self,
    ) -> Vec<(
        svet_world::MaterialId,
        svet_render::settings::MaterialColour,
    )> {
        let table = crate::materials::load(self.materials.as_deref())
            .and_then(|(file, _)| crate::materials::selection(self).compose(&file))
            .unwrap_or_default();
        crate::colour_preset(self.mode, &table)
    }
}

/// The colour layers' flags, after the look's.
pub(super) fn colour_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--colour-speckle"],
            "off|on|A",
            "the voxels' colour, layer 1: a fixed per-voxel speckle of four shades on the \
             scene's preset rows (the showcase's palette, the hills' grass, soil and rock, the \
             cave's rock, ore and shell); `on` at each row's pick (0.05 on grass and soil, 0.1 \
             on the rest), A at amplitude A on every row, 0 to 0.3; the menu's `voxel colour` \
             row names the layers on, its `speckle amount` row steps A [the profile's: on]",
            |p: &mut Parsing, v| {
                let k = &mut p.args.look;
                (k.colour.layers.speckle, k.colour.speckle_amount) = match v.text {
                    "off" => (false, None),
                    "on" => (true, None),
                    t => {
                        let a: f32 = t.parse().map_err(|_| {
                            format!("--colour-speckle takes off, on or 0..0.3, not {t}")
                        })?;
                        if !(0.0..=0.3).contains(&a) {
                            return Err(format!("--colour-speckle {a} is outside 0..0.3"));
                        }
                        (true, Some(a))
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
             the hills' grass, soil and rock, the cave's rock, ore and shell): brightness by \
             --colour-drift-amount, the brighter half's hue turned toward a dry yellow \
             [the profile's: on]",
            |p: &mut Parsing, v| {
                p.args.look.colour.layers.drift = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-drift-cell"],
            "M",
            "the drift's cell in metres, 16 to 64 [48]",
            |p: &mut Parsing, v| {
                let [lo, hi] = svet_render::settings::DRIFT_CELL_RANGE_M;
                let m: f32 = v
                    .text
                    .parse()
                    .map_err(|_| format!("--colour-drift-cell takes {lo}..{hi}, not {}", v.text))?;
                if !(lo..=hi).contains(&m) {
                    return Err(format!("--colour-drift-cell {m} is outside {lo}..{hi}"));
                }
                p.args.look.colour.layers.drift_cell_m = m;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-drift-octave"],
            "on|off",
            "the drift's second octave: a noise over 6 m cells at half the weight added to the \
             first; the menu's `drift octave` row turns it [the profile's: off]",
            |p: &mut Parsing, v| {
                p.args.look.colour.layers.drift_octave = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-drift-amount"],
            "A",
            "the drift's brightness amount on every preset row, 0 to 1: the factor 1 + A n, n \
             the noise (within +-0.31 over 90 % of the ground), the hue's turn scaled with it; \
             the menu's `drift amount` row steps it [0.5]",
            |p: &mut Parsing, v| {
                let a: f32 = v
                    .text
                    .parse()
                    .map_err(|_| format!("--colour-drift-amount takes 0..1, not {}", v.text))?;
                if !(0.0..=1.0).contains(&a) {
                    return Err(format!("--colour-drift-amount {a} is outside 0..1"));
                }
                p.args.look.colour.drift_amount = a;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-ramp"],
            "on|off",
            "the voxels' colour, layer 2's arm: the AO ramp, the preset rows' albedo picked \
             along a dark, mid and bright colour by the openness of the face's corners [the \
             profile's: on at rich, else off]",
            |p: &mut Parsing, v| {
                p.args.look.colour.layers.ao_ramp = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-grain"],
            "on|off",
            "the voxels' colour, layer 3: a value noise in each face's plane at \
             --colour-grain-cells cells a voxel on the preset rows, faded in over \
             --colour-grain-px output pixels a voxel; the menu's `voxel grain` row turns it [off]",
            |p: &mut Parsing, v| {
                p.args.look.colour.layers.grain = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-grain-px"],
            "LO,HI",
            "the grain's fade band in output pixels a voxel: none at LO and under, all at HI \
             and over; LO is raised to 2 x the cells [8,16]",
            |p: &mut Parsing, v| {
                let err = || {
                    format!(
                        "--colour-grain-px takes LO,HI with 0 <= LO <= HI, not {}",
                        v.text
                    )
                };
                let (lo, hi) = v.text.split_once(',').ok_or_else(err)?;
                let lo: f32 = lo.trim().parse().map_err(|_| err())?;
                let hi: f32 = hi.trim().parse().map_err(|_| err())?;
                if !(lo >= 0.0 && lo <= hi && hi.is_finite()) {
                    return Err(err());
                }
                p.args.look.colour.layers.grain_px = [lo, hi];
                Ok(())
            },
        ),
        Flag::value(
            &["--colour-grain-cells"],
            "C",
            "the grain's cells a voxel on each of a face's axes, 4 to 8 [4]",
            |p: &mut Parsing, v| {
                let [lo, hi] = svet_render::settings::GRAIN_CELLS_RANGE;
                let c: u32 = v.parse()?;
                if !(lo..=hi).contains(&c) {
                    return Err(format!("--colour-grain-cells {c} is outside {lo}..{hi}"));
                }
                p.args.look.colour.layers.grain_cells = c;
                Ok(())
            },
        ),
    ]
}
