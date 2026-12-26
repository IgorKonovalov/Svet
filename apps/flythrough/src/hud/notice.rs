//! The window's default screen (ADR-0093): the crosshair, one glance row (`frame 16.8  main
//! 9.1  bake -  gpu 7.2 ms`, coloured by its worst figure against the budget table), a
//! one-row notice naming only what changed (`shadows: off (profile: on)`) for
//! [`super::BANNER_MS`], and a badge at the glance row's right end, `2 off profile`, while
//! any setting is off its profile or a debug hook is on. `F2` cycles the stats pages (`off`,
//! [`Page::ALL`], `off`).
//!
//! Text only: the run feeds the figures and the counts ([`crate::run::window`]).

use super::pages::Page;
use super::profiler_page::{GLANCE, glance_color, glance_line, worse};
use std::fmt::Write as _;
use svet_render::hud::HudColor;

/// The frames between two re-takes of the glance row's means: a quarter of a second at 60
/// fps, so a figure is read, not watched flicker.
pub const GLANCE_EVERY: u32 = 15;

/// The glance row's figures (`frame`, `main`, `bake`, `gpu` in ms, [`GLANCE`]'s order): the
/// means of the frames fed since the last re-take, re-taken every [`GLANCE_EVERY`] frames
/// (and on the first frame fed). A figure no fed frame had is `-`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlanceRow {
    sums: [(f64, u32); 4],
    frames: u32,
    shown: Option<[Option<f64>; 4]>,
}

impl GlanceRow {
    /// Feeds one frame's figures.
    pub fn push(&mut self, figures: [Option<f64>; 4]) {
        for (s, f) in self.sums.iter_mut().zip(figures) {
            if let Some(ms) = f {
                s.0 += ms;
                s.1 += 1;
            }
        }
        self.frames += 1;
        if self.shown.is_none() || self.frames >= GLANCE_EVERY {
            self.shown = Some(
                self.sums
                    .map(|(sum, n)| (n > 0).then(|| sum / f64::from(n))),
            );
            self.sums = [(0.0, 0); 4];
            self.frames = 0;
        }
    }

    /// The figures the row shows; all `-` before the first frame.
    pub fn figures(&self) -> [Option<f64>; 4] {
        self.shown.unwrap_or([None; 4])
    }
}

/// Appends the glance row (no line break) to `out`, each figure to `decimals` places or `-`:
/// `frame 16.8  main 9.1  bake -  gpu 7.2 ms`. Gives the row's colour, its worst figure's
/// against its line ([`glance_color`]). The profiler page's first row is this row at two
/// places.
pub fn write_glance(figures: [Option<f64>; 4], decimals: usize, out: &mut String) -> HudColor {
    let mut worst = HudColor::White;
    for (k, (label, f)) in GLANCE.iter().zip(figures).enumerate() {
        if k > 0 {
            out.push_str("  ");
        }
        match f {
            Some(ms) => {
                let _ = write!(out, "{label} {ms:.decimals$}");
                worst = worse(worst, glance_color(ms, glance_line(k)));
            }
            None => {
                let _ = write!(out, "{label} -");
            }
        }
    }
    out.push_str(" ms");
    worst
}

/// Appends the badge to `out`: `2 off profile` with two fields off the profile, `, diag`
/// after it while a debug hook is on (`diag` alone with no field off); nothing when neither.
pub fn write_badge(off_profile: usize, diag: bool, out: &mut String) {
    if off_profile > 0 {
        let _ = write!(out, "{off_profile} off profile");
    }
    if diag {
        out.push_str(if off_profile > 0 { ", diag" } else { "diag" });
    }
}

/// Ends the row that starts at `out[row_start..]` with the badge ([`write_badge`]) at the
/// right end of a window of `cols` cells: spaces to its last whole column, at least two after
/// the row's text. Nothing with no badge. Allocates nothing once `out` has grown.
pub fn place_badge(
    out: &mut String,
    row_start: usize,
    off_profile: usize,
    diag: bool,
    cols: usize,
) {
    const SPACES: &str = "                                                                ";
    let end = out.len();
    write_badge(off_profile, diag, out);
    let badge = out.len() - end;
    if badge == 0 {
        return;
    }
    let used = out[row_start..end].chars().count();
    let mut pad = cols.saturating_sub(used + badge).max(2);
    while pad > 0 {
        let n = pad.min(SPACES.len());
        out.insert_str(end, &SPACES[..n]);
        pad -= n;
    }
}

/// The value part of an entry's `words`: the words after the label (`lamp off` gives `off`
/// for `lamp`), else the words whole (`store normal` for `store read`).
pub fn value_of<'a>(label: &str, words: &'a str) -> &'a str {
    words
        .strip_prefix(label)
        .and_then(|rest| rest.strip_prefix(' ').or(rest.strip_prefix(": ")))
        .unwrap_or(words)
}

/// The notice for an entry changed to `words`: `<label>: <value>` when the entry writes a
/// profile field (`profile` its words under the profile), with ` (profile: <value>)` while
/// the value is off the profile's; the words alone for an entry that writes none.
pub fn change_words(label: &str, words: &str, profile: Option<&str>) -> String {
    let Some(p) = profile else {
        return words.to_owned();
    };
    let (v, pv) = (value_of(label, words), value_of(label, p));
    if v == pv {
        format!("{label}: {v}")
    } else {
        format!("{label}: {v} (profile: {pv})")
    }
}

/// The page `F2` moves to from `shown` (`None` the overlay off): `off`, then [`Page::ALL`]
/// in order, then `off`.
pub fn next_page(shown: Option<Page>) -> Option<Page> {
    match shown {
        None => Some(Page::ALL[0]),
        Some(p) => {
            let i = Page::ALL.iter().position(|&q| q == p).unwrap_or(0);
            Page::ALL.get(i + 1).copied()
        }
    }
}

/// The cells across a 1280-pixel window at the HUD's scale of 2.
pub const DEFAULT_COLS: usize = 80;

/// The default screen's state the run keeps across frames.
#[derive(Debug)]
pub struct Window {
    /// The stats page the overlay shows while it is on; `--hud` starts on `perf`.
    pub page: Page,
    pub glance: GlanceRow,
    /// The fields off the profile, `None` until counted again after a change.
    pub off_profile: Option<usize>,
    /// The fields the profile cycled to waits for a restart for: not counted as edits.
    pub pending: Vec<&'static str>,
    /// The glance row's index among the banner's rows this frame, and its colour.
    pub glance_row: Option<(usize, HudColor)>,
    /// The window's width in the overlay's cells: the badge's right end.
    pub cols: usize,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            page: Page::Perf,
            glance: GlanceRow::default(),
            off_profile: None,
            pending: Vec::new(),
            glance_row: None,
            cols: DEFAULT_COLS,
        }
    }
}

/// A readings entry that picks the stats page `$page` by name (`perf page`): its row reads
/// `on` while that page shows, `off` otherwise.
macro_rules! page_entry {
    ($label:literal, $page:expr) => {
        crate::toggles::Action {
            binds: &[],
            label: $label,
            group: crate::hud::menu::Group::Readings,
            mode: Some(|_, v| if v.stats == Some($page) { "on" } else { "off" }.to_owned()),
            act: crate::toggles::Act::StatsPage($page),
            needs: None,
            range: None,
        }
    };
}

/// Formats every `settings.toml` warning for stderr (`<path> line N: key: message`).
pub fn config_warnings_stderr(
    path_label: &str,
    warnings: &[crate::settings_file::LoadWarning],
) -> Vec<String> {
    warnings
        .iter()
        .map(|w| w.display_with(path_label))
        .collect()
}

/// Formats `settings.toml` warnings as a single-row HUD notice; `None` when there are none.
pub fn format_config_warnings(
    path_label: &str,
    warnings: &[crate::settings_file::LoadWarning],
) -> Option<String> {
    let first = warnings.first()?;
    if warnings.len() == 1 {
        Some(first.display_with(path_label))
    } else {
        Some(format!(
            "{path_label}: {} warnings (first: {first})",
            warnings.len()
        ))
    }
}

/// The readings page's entries, one per stats page ([`Page::ALL`]'s order).
pub const PLACE_PAGE: crate::toggles::Action = page_entry!("place page", Page::Place);
pub const PERF_PAGE: crate::toggles::Action = page_entry!("perf page", Page::Perf);
pub const LIGHT_PAGE: crate::toggles::Action = page_entry!("light page", Page::Light);
pub const MEMORY_PAGE: crate::toggles::Action = page_entry!("memory page", Page::Memory);

#[cfg(test)]
mod tests {
    use super::*;

    /// The glance row takes its first frame at once, then holds its means for
    /// [`GLANCE_EVERY`] frames; a figure no frame had reads `-`.
    #[test]
    fn the_glance_row_holds_its_means_between_re_takes() {
        let mut g = GlanceRow::default();
        assert_eq!(g.figures(), [None; 4]);
        g.push([Some(10.0), Some(5.0), None, Some(2.0)]);
        assert_eq!(g.figures(), [Some(10.0), Some(5.0), None, Some(2.0)]);
        for _ in 0..GLANCE_EVERY - 1 {
            g.push([Some(20.0), Some(5.0), None, None]);
        }
        assert_eq!(g.figures()[0], Some(10.0), "held");
        g.push([Some(20.0), Some(5.0), None, None]);
        assert_eq!(g.figures(), [Some(20.0), Some(5.0), None, None]);
        let mut row = String::new();
        let c = write_glance(g.figures(), 1, &mut row);
        assert_eq!(row, "frame 20.0  main 5.0  bake -  gpu - ms");
        assert_eq!(c, HudColor::Yellow, "20 ms is over the 16.7 ms line");
    }

    /// The badge counts the fields and names the debug hooks; the right end of an 80-column
    /// row holds it.
    #[test]
    fn the_badge_sits_at_the_rows_right_end() {
        let mut b = String::new();
        write_badge(2, false, &mut b);
        assert_eq!(b, "2 off profile");
        b.clear();
        write_badge(1, true, &mut b);
        assert_eq!(b, "1 off profile, diag");
        b.clear();
        write_badge(0, true, &mut b);
        assert_eq!(b, "diag");
        b.clear();
        write_badge(0, false, &mut b);
        assert_eq!(b, "");
        let mut row = String::from("x\nframe 1.0 ms");
        place_badge(&mut row, 2, 2, false, 80);
        let last = row.lines().nth(1).unwrap();
        assert_eq!(last.len(), 80);
        assert!(last.ends_with("  2 off profile"));
    }

    /// The value part strips the label; a profile field's notice names the profile's value
    /// while off it.
    #[test]
    fn a_change_names_the_profiles_value_while_off_it() {
        assert_eq!(value_of("lamp", "lamp off"), "off");
        assert_eq!(value_of("store read", "store normal"), "store normal");
        assert_eq!(
            change_words("shadows", "shadows off", Some("shadows on")),
            "shadows: off (profile: on)"
        );
        assert_eq!(
            change_words("shadows", "shadows on", Some("shadows on")),
            "shadows: on"
        );
        assert_eq!(
            change_words("dig radius", "dig radius 0.6 m", None),
            "dig radius 0.6 m"
        );
    }
}
