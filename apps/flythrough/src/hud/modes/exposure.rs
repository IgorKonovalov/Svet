//! The exposure's words on the HUD: the mode the banner and the exposure row name, and the
//! exposure row itself.

use super::*;

impl Modes {
    /// The exposure's mode in words, as the banner and the exposure row name it: `auto eye`,
    /// `auto symmetric`, `auto instant` or `manual`.
    pub fn exposure_mode(&self) -> String {
        let mut out = String::new();
        self.write_exposure_mode(&mut out);
        out
    }

    /// Appends [`Modes::exposure_mode`]'s words to `out`.
    pub fn write_exposure_mode(&self, out: &mut String) {
        match self.lighting.exposure {
            svet_render::exposure::Exposure::Manual(_) => out.push_str("manual"),
            svet_render::exposure::Exposure::Auto(a) if a == self.auto.1 => {
                out.push_str("auto ");
                out.push_str(self.auto.0.name());
            }
            svet_render::exposure::Exposure::Auto(_) => out.push_str("auto symmetric"),
        }
    }

    /// The exposure row: the mode, the exposure in EV, the metered scene, and in auto the
    /// exposure the meter settles at.
    pub fn exposure_row(&self) -> ExposureRow {
        let mut row = ExposureRow::default();
        self.fill_exposure_row(&mut row);
        row
    }

    /// Writes [`Modes::exposure_row`] into `row` in place, reusing its mode's string.
    pub fn fill_exposure_row(&self, row: &mut ExposureRow) {
        let scene = self.readout.filter(|r| !r.held).map(|r| r.metered_log2);
        row.mode.clear();
        self.write_exposure_mode(&mut row.mode);
        row.ev = self.exposure_ev();
        row.scene_ev = scene;
        let ceiling = self.readout.map(|r| r.ceiling).filter(|&c| c > 0.0);
        // The settled exposure from the meter's target: its pivot is on the CPU only with no
        // sky (`AutoExposure::pivot_log2(None)`); under a sky, at a strength under 1, the
        // sunlit ground's irradiance is the GPU's, and `settles` is not shown.
        (row.target_ev, row.ceiling, row.strength) = match self.lighting.exposure {
            svet_render::exposure::Exposure::Auto(a) => {
                let c = ceiling.unwrap_or(a.max);
                let anchor = a.sky_anchor_ev.filter(|_| self.sky);
                let pivot = (a.strength == 1.0 || !self.sky).then(|| a.pivot_log2(None));
                (
                    scene
                        .zip(pivot)
                        .map(|(t, p)| a.exposure_under(a.target(f64::from(t), p), c).log2() as f32),
                    Some((c.log2(), anchor)),
                    (a.strength != 1.0).then_some(a.strength),
                )
            }
            svet_render::exposure::Exposure::Manual(_) => (None, None, None),
        };
        (row.sky_share, row.floor_share) = match row.ceiling {
            Some((_, Some(_))) => self
                .readout
                .filter(|r| r.ceiling > 0.0)
                .map_or((None, None), |r| (Some(r.sky_share), Some(r.sky_floor))),
            _ => (None, None),
        };
        row.lift = match (row.ceiling, self.lighting.exposure) {
            (Some((_, Some(_))), svet_render::exposure::Exposure::Auto(a)) => {
                Some(a.sky_anchor_lift)
            }
            _ => None,
        };
        row.highlight = match self.lighting.exposure {
            svet_render::exposure::Exposure::Auto(a) if a.highlight_percentile > 0.0 => {
                self.readout.and_then(|r| r.highlight).map(f32::log2)
            }
            _ => None,
        };
    }
}
