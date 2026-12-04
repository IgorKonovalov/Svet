//! The outdoor media's words (ADR-0030): the aerial perspective and the far fit, on the
//! lighting row while a sky is on, and each menu entry's banner word.

use svet_render::settings::AerialSettings;

/// A media entry's banner word: `aerial on`, `far fit off`.
pub fn media_word(name: &str, on: bool) -> String {
    format!("{name} {}", if on { "on" } else { "off" })
}

/// Appends the lighting row's media words for those off: `aerial off, `, `far fit off, `.
/// On writes nothing (the profiles' default, Rich's far fit aside): the banner has
/// no row to spare, and the menu entries name both states.
pub fn write_media_words(out: &mut String, a: AerialSettings) {
    for (name, on) in [("aerial", a.on), ("far fit", a.far_fit)] {
        if !on {
            out.push_str(&media_word(name, false));
            out.push_str(", ");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::parse_args_from;
    use crate::hud::HudRow;
    use crate::test_support::argv;

    /// With a sky (the outdoor source), the lighting row names neither by
    /// default; the menu's `aerial` and `far fit` entries flip each, their banner words
    /// following (`aerial off`, `far fit off`, then back on); `--aerial off --far-fit off` start
    /// both off, and the rich profile starts the far fit off; `--far-fit 0.3` turns it on starting at
    /// 0.3 of the reach, and 0.99 is refused.
    #[test]
    fn the_media_entries_name_their_mode() {
        let modes = |a: &[&str]| {
            let mut v = vec!["--source", "outdoor"];
            v.extend_from_slice(a);
            parse_args_from(argv(&v)).expect("parses").start_modes(0.0)
        };
        let mut m = modes(&[]);
        let row = m.row(HudRow::Lighting);
        assert!(!row.contains("aerial") && !row.contains("far fit"), "{row}");
        for (name, off, word) in [
            ("aerial", "aerial off", "aerial off, "),
            ("far fit", "far fit off", "far fit off, "),
        ] {
            let entry = crate::toggles::TOGGLES
                .iter()
                .find(|t| t.name == name)
                .expect("the entry");
            assert_eq!((entry.get)(&m), format!("{name} on"));
            (entry.flip)(&mut m, 0.0);
            assert_eq!((entry.get)(&m), off);
            assert!(
                m.row(HudRow::Lighting).contains(word),
                "{}",
                m.row(HudRow::Lighting)
            );
            (entry.flip)(&mut m, 0.0);
            assert_eq!((entry.get)(&m), format!("{name} on"));
        }
        let row = modes(&["--aerial", "off", "--far-fit", "off"]).row(HudRow::Lighting);
        assert!(row.contains("aerial off, far fit off, "), "{row}");
        let row = modes(&["--profile", "rich"]).row(HudRow::Lighting);
        assert!(
            row.contains("far fit off, ") && !row.contains("aerial"),
            "{row}"
        );
        let a = parse_args_from(argv(&["--far-fit", "0.3"])).expect("parses");
        let s = a.render_settings().aerial;
        assert_eq!((s.far_fit, s.far_fit_start), (true, 0.3));
        assert!(parse_args_from(argv(&["--far-fit", "0.99"])).is_err());
    }
}
