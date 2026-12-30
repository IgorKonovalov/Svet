//! `--color-speckle off|on|A`, `--color-drift on|off`, `--color-drift-cell M`,
//! `--color-drift-octave on|off` and `--color-ramp on|off`, `--color-grain on|off`, `--color-grain-px LO,HI` and
//! `--color-grain-cells C`: the voxels' colour layers (ADR-0090) over the scene's preset rows
//! (`crate::color_preset`).

use super::Args;
use super::flags::Parsing;
use super::table::Flag;

/// The voxels' colour flags on the scene's preset rows (`crate::color_preset`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColorArgs {
    /// The layers, the profile's: `--color-speckle off|on|A`, `--color-drift on|off`,
    /// `--color-drift-cell M` (16 to 64), `--color-drift-octave on|off`, `--color-ramp
    /// on|off`, `--color-grain on|off` (off in every profile), `--color-grain-px LO,HI`,
    /// `--color-grain-cells C`.
    pub(crate) layers: svet_render::settings::ColorLayers,
    /// `--color-speckle A`: the speckle's amplitude on every preset row; none for each row's
    /// own pick.
    pub(crate) speckle_amount: Option<f32>,
}

impl Args {
    /// The HUD's colour modes at the start: the layers, the scene's rows and the amounts; and
    /// the bloom's, the look row's other render settings.
    pub(crate) fn color_modes(&self, m: &mut crate::hud::Modes) {
        m.bloom = self.look.bloom;
        m.aerial = self.look.aerial;
        m.water_reflection = self.look.water_reflection;
        m.water_foam = self.look.water_foam;
        m.water_foam_default = self.mode.default_water_foam();
        m.water_caustics = self.look.water_caustics;
        m.volumetrics = self.look.volumetrics;
        m.clouds = self.look.clouds;
        if m.clouds != svet_render::CloudQuality::Off
            && (self.look.clouds_given || self.mode.open_sky())
        {
            m.cloud_modes.enabled = true;
        }
        m.weather = self.look.weather;
        m.weather_modes =
            crate::hud::WeatherModes::from_preset(self.seed, self.look.weather_preset);
        m.grass = self.look.grass;
        m.foliage_detail = self.look.foliage_detail;
        m.wind = self.look.wind;
        m.color = self.color_layers();
        m.color_rows = self.color_rows();
        m.speckle = self.look.color.speckle_amount;
    }

    /// The colour layers the flags turn on (`RenderSettings::color`).
    pub(crate) fn color_layers(&self) -> svet_render::settings::ColorLayers {
        self.look.color.layers
    }

    /// Sets the colour layers' flags to `c`'s (a profile's seed; the profile cycle's step).
    pub(crate) fn set_color_layers(&mut self, c: svet_render::settings::ColorLayers) {
        self.look.color.layers = c;
    }

    /// The scene's colour rows at the owner's picks (`crate::color_preset`), the ramp's colours from the scene's
    /// albedos; a material file that does not read leaves the table empty (the preset's
    /// grey), and the run's own load reports it.
    pub(crate) fn color_rows(
        &self,
    ) -> Vec<(svet_world::MaterialId, svet_render::settings::MaterialColor)> {
        let table = if self.mode.is_mountains() {
            crate::mountain_materials().0
        } else if self.mode.is_nepal() {
            crate::setup::materials(self).unwrap_or_default()
        } else {
            crate::materials::load(self.materials.as_deref())
                .and_then(|(file, _)| crate::materials::selection(self).compose(&file))
                .unwrap_or_default()
        };
        crate::color_preset(self.mode, &table)
    }
}

/// The colour layers' flags, after the look's.
pub(super) fn color_flags() -> Vec<Flag<Parsing>> {
    vec![
        Flag::value(
            &["--color-speckle"],
            "off|on|A",
            "the voxels' colour, layer 1: a fixed per-voxel speckle of four shades on the \
             scene's preset rows (the showcase's palette, the hills' grass, soil and rock, the \
             cave's rock, ore and shell); `on` at each row's pick (0.05 on grass and soil, 0.1 \
             on the rest), A at amplitude A on every row, 0 to 0.3; the menu's `voxel color` \
             row names the layers on, its `speckle amount` row steps A [the profile's: on]",
            |p: &mut Parsing, v| {
                let k = &mut p.args.look;
                (k.color.layers.speckle, k.color.speckle_amount) = match v.text {
                    "off" => (false, None),
                    "on" => (true, None),
                    t => {
                        let a: f32 = t.parse().map_err(|_| {
                            format!("--color-speckle takes off, on or 0..0.3, not {t}")
                        })?;
                        if !(0.0..=0.3).contains(&a) {
                            return Err(format!("--color-speckle {a} is outside 0..0.3"));
                        }
                        (true, Some(a))
                    }
                };
                Ok(())
            },
        ),
        Flag::value(
            &["--color-drift"],
            "on|off",
            "the voxels' colour, layer 2: a world-space drift of hue and brightness over cells \
             of --color-drift-cell metres on the scene's preset rows (the showcase's palette, \
             the hills' grass, soil and rock, the cave's rock, ore and shell): brightness by \
             the menu's `drift amount`, the brighter half's hue turned toward a dry yellow \
             [the profile's: on]",
            |p: &mut Parsing, v| {
                p.args.look.color.layers.drift = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--color-drift-cell"],
            "M",
            "the drift's cell in metres, 16 to 64 [48]",
            |p: &mut Parsing, v| {
                let [lo, hi] = svet_render::settings::DRIFT_CELL_RANGE_M;
                let m: f32 = v
                    .text
                    .parse()
                    .map_err(|_| format!("--color-drift-cell takes {lo}..{hi}, not {}", v.text))?;
                if !(lo..=hi).contains(&m) {
                    return Err(format!("--color-drift-cell {m} is outside {lo}..{hi}"));
                }
                p.args.look.color.layers.drift_cell_m = m;
                Ok(())
            },
        ),
        Flag::value(
            &["--color-drift-octave"],
            "on|off",
            "the drift's second octave: a noise over 6 m cells at half the weight added to the \
             first; the menu's `drift octave` row turns it [the profile's: off]",
            |p: &mut Parsing, v| {
                p.args.look.color.layers.drift_octave = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--color-ramp"],
            "on|off",
            "the voxels' colour, layer 2's arm: the AO ramp, the preset rows' albedo picked \
             along a dark, mid and bright colour by the openness of the face's corners [the \
             profile's: on at rich, else off]",
            |p: &mut Parsing, v| {
                p.args.look.color.layers.ao_ramp = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--color-grain"],
            "on|off",
            "the voxels' colour, layer 3: a value noise in each face's plane at \
             --color-grain-cells cells a voxel on the preset rows, faded in over \
             --color-grain-px output pixels a voxel; the menu's `voxel grain` row turns it [off]",
            |p: &mut Parsing, v| {
                p.args.look.color.layers.grain = v.on_off()?;
                Ok(())
            },
        ),
        Flag::value(
            &["--color-grain-px"],
            "LO,HI",
            "the grain's fade band in output pixels a voxel: none at LO and under, all at HI \
             and over; LO is raised to 2 x the cells [8,16]",
            |p: &mut Parsing, v| {
                let err = || {
                    format!(
                        "--color-grain-px takes LO,HI with 0 <= LO <= HI, not {}",
                        v.text
                    )
                };
                let (lo, hi) = v.text.split_once(',').ok_or_else(err)?;
                let lo: f32 = lo.trim().parse().map_err(|_| err())?;
                let hi: f32 = hi.trim().parse().map_err(|_| err())?;
                if !(lo >= 0.0 && lo <= hi && hi.is_finite()) {
                    return Err(err());
                }
                p.args.look.color.layers.grain_px = [lo, hi];
                Ok(())
            },
        ),
        Flag::value(
            &["--color-grain-cells"],
            "C",
            "the grain's cells a voxel on each of a face's axes, 4 to 8 [4]",
            |p: &mut Parsing, v| {
                let [lo, hi] = svet_render::settings::GRAIN_CELLS_RANGE;
                let c: u32 = v.parse()?;
                if !(lo..=hi).contains(&c) {
                    return Err(format!("--color-grain-cells {c} is outside {lo}..{hi}"));
                }
                p.args.look.color.layers.grain_cells = c;
                Ok(())
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn mountains_color_rows_resolve_mountain_and_conifer_albedos() {
        let args = crate::cli::parse_args_from(crate::test_support::argv(&[
            "--source",
            "mountains",
            "--profile",
            "rich",
        ]))
        .expect("mountains rich parses");
        let (table, mats) = crate::mountain_materials();
        let rows = args.color_rows();
        assert!(!rows.is_empty());
        for (id, color) in &rows {
            let want = table
                .get(*id)
                .expect("mountain table has preset row")
                .albedo;
            assert_eq!(
                color.ramp[2], want,
                "material {id} ramp bright must match albedo"
            );
            assert_ne!(
                want, [0.5; 3],
                "material {id} must not fall back to grey 0.5"
            );
        }
        assert!(rows.iter().any(|(id, _)| *id == mats.scree));
        assert!(rows.iter().any(|(id, _)| *id == mats.meadow));
    }
}
