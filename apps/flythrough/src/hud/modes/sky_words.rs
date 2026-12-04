//! The sky's light at a face in the banner's words: the key light's far source and the
//! no-record sky arm, each named where it is not the default.

use super::*;

impl Modes {
    /// The key light's far source in words, as the banner names it where it is not the
    /// default (`key far baked, key far mix blend`): `key far ray, `, `key far column, `, or
    /// `key far baked, key far mix step, `; empty for the default.
    pub fn write_key_far(&self, out: &mut String) {
        let l = &self.lighting;
        let d = svet_render::settings::Lighting::default();
        if (l.key_far, l.key_far_mix) == (d.key_far, d.key_far_mix) {
            return;
        }
        let _ = write!(out, "key far {}, ", l.key_far.name());
        if l.key_far_mix != d.key_far_mix {
            let _ = write!(out, "key far mix {}, ", l.key_far_mix.name());
        }
    }

    /// The no-record sky arm and its hold (`Lighting::no_record_sky`, `no_record_hold`) where
    /// either is not the default: `sky n/r chain held, `; empty for the default.
    pub fn write_no_record(&self, out: &mut String) {
        let l = &self.lighting;
        let d = svet_render::settings::Lighting::default();
        if (l.no_record_sky, l.no_record_hold) != (d.no_record_sky, d.no_record_hold) {
            let _ = write!(
                out,
                "sky n/r {} {}, ",
                l.no_record_sky.name(),
                l.no_record_hold.name()
            );
        }
    }
}
