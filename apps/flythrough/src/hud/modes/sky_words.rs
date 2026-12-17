//! The sky's light at a face in the banner's words: the key light's far source,
//! named where it is not the default.

use super::*;

impl Modes {
    /// The key light's far source in words, as the banner names it where it is not the
    /// default (`key far baked, key far mix blend`): `key far column, ` or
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
}
