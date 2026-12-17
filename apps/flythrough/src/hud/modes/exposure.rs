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
        // The settled exposure from the meter's target: its pivot is on the CPU only with no
        // sky (`AutoExposure::pivot_log2(None)`); under a sky, at a strength under 1, the
        // sunlit ground's irradiance is the GPU's, and `settles` is not shown.
        (row.target_ev, row.ceiling, row.strength) = match self.lighting.exposure {
            svet_render::exposure::Exposure::Auto(a) => {
                let pivot = (a.strength == 1.0 || !self.sky).then(|| a.pivot_log2(None));
                (
                    scene
                        .zip(pivot)
                        .map(|(t, p)| a.exposure(a.target(f64::from(t), p)).log2() as f32),
                    Some(a.max.log2()),
                    (a.strength != 1.0).then_some(a.strength),
                )
            }
            svet_render::exposure::Exposure::Manual(_) => (None, None, None),
        };
    }
}
