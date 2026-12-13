//! The light page's exposure and sky rows, each a value the HUD prints through `Display`.

use std::fmt;

/// The exposure row: the mode in words, the exposure the next frame uses in EV (`log2 e`), the
/// metered scene in EV (log2 of its luminance; `None` before the first read-back or while the
/// meter holds), and in auto the exposure the meter settles at and the ceiling (`max`), in EV.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExposureRow {
    pub mode: String,
    pub ev: f32,
    pub scene_ev: Option<f32>,
    pub target_ev: Option<f32>,
    pub ceiling: Option<f32>,
    /// In auto, how far the eye compensates (`AutoExposure::strength`) while it is not 1;
    /// `None` hides it.
    pub strength: Option<f32>,
}

impl fmt::Display for ExposureRow {
    /// `exposure manual +0.00 EV  scene -7.9 EV`, with `  strength 0.50` after the EV in auto
    /// while it is not 1, and `  settles +5.53 EV  ceiling +4.00 EV` in auto.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "exposure {} {:+.2} EV", self.mode, self.ev)?;
        if let Some(k) = self.strength {
            write!(f, "  strength {k:.2}")?;
        }
        match self.scene_ev {
            Some(v) => write!(f, "  scene {v:+.1} EV")?,
            None => f.write_str("  scene n/a")?,
        }
        if let Some(t) = self.target_ev {
            write!(f, "  settles {t:+.2} EV")?;
        }
        if let Some(c) = self.ceiling {
            write!(f, "  ceiling {c:+.2} EV")?;
        }
        Ok(())
    }
}

/// The sky's row: the three sky passes' GPU time summed, the light pass's (which casts the sky
/// rays and the key light's shadow ray while a sky is set), the exposure in EV and the body
/// lighting the frame (`sun`, `moon` or `none` under the horizon):
/// `sky passes 0.12 ms  light 1.85 ms (sky on)  exposure -9.81 EV  body sun`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkyRow {
    pub sky_ms: f32,
    pub light_ms: f32,
    pub ev: f32,
    pub body: &'static str,
}

impl fmt::Display for SkyRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "sky passes {:.2} ms  light {:.2} ms (sky on)  exposure {:+.2} EV  body {}",
            self.sky_ms, self.light_ms, self.ev, self.body
        )
    }
}
