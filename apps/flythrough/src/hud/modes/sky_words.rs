//! The sky's light at a face in the banner's words: the key light's far source and the
//! no-record sky arm, each named where it is not the default.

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

    /// The no-record hold (`Lighting::no_record_hold`) where it is not the default: `no record
    /// hold seeded, `; empty for the default (the debug page's row names it always).
    pub fn write_no_record(&self, out: &mut String) {
        let (l, d) = (&self.lighting, svet_render::settings::Lighting::default());
        if l.no_record_hold != d.no_record_hold {
            let _ = write!(out, "{}, ", no_record_words(l));
        }
    }
}

/// The no-record hold in the flag's words, as the banner and the debug page's row name it:
/// `no record hold held`.
pub(crate) fn no_record_words(l: &svet_render::settings::Lighting) -> String {
    format!("no record hold {}", l.no_record_hold.name())
}
