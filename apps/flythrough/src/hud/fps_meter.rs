//! The frame meter a window always shows in its top-right corner, whatever the overlay:
//! `62 fps  max 21.4 ms  avg 58 fps`, the frames per second over the last second, the longest
//! frame over the last 5 s and the frames per second over the last 30 s. It reads the run's
//! wall frame times (present to present), newest first; it holds no clock and no ring of its
//! own. A headless run draws no meter.

use std::fmt::Write as _;

use svet_render::hud::HudColor;

/// The window the meter's fps reads, in milliseconds.
pub const FPS_WINDOW_MS: f64 = 1_000.0;
/// The window the meter's longest frame reads, in milliseconds.
pub const MAX_WINDOW_MS: f64 = 5_000.0;
/// The window the meter's average fps reads, in milliseconds.
pub const AVG_WINDOW_MS: f64 = 30_000.0;
/// How often the meter's words are remade, in milliseconds of wall time: a figure that
/// changed every frame could not be read.
pub const METER_EVERY_MS: f64 = 250.0;
/// Blank cells kept between a row's text and the meter on its row.
const GAP: usize = 2;

/// The meter's three figures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    /// Frames per second over the last [`FPS_WINDOW_MS`].
    pub fps: f64,
    /// The longest frame over the last [`MAX_WINDOW_MS`], in milliseconds.
    pub max_ms: f64,
    /// Frames per second over the last [`AVG_WINDOW_MS`].
    pub avg_fps: f64,
}

impl Meter {
    /// The figures over frame times in milliseconds, newest first. A window holds the newest
    /// frames until their sum reaches its span, the frame that reaches it included, so a
    /// window always holds at least one frame once one is recorded; fewer frames than a span
    /// read over what there is. All zero with no frame.
    pub fn of(newest_first: impl IntoIterator<Item = f64>) -> Self {
        let mut m = Self::default();
        let (mut sum, mut n_fps, mut sum_fps, mut n) = (0.0, 0u32, 0.0, 0u32);
        for ms in newest_first {
            if sum >= AVG_WINDOW_MS {
                break;
            }
            if sum < FPS_WINDOW_MS {
                n_fps += 1;
                sum_fps += ms;
            }
            if sum < MAX_WINDOW_MS {
                m.max_ms = m.max_ms.max(ms);
            }
            sum += ms;
            n += 1;
        }
        let per_s = |n: u32, ms: f64| {
            if ms > 0.0 {
                f64::from(n) * 1e3 / ms
            } else {
                0.0
            }
        };
        m.fps = per_s(n_fps, sum_fps);
        m.avg_fps = per_s(n, sum);
        m
    }

    /// Writes the meter's words into `out`, which it clears: `62 fps  max 21.4 ms  avg 58 fps`.
    pub fn write(&self, out: &mut String) {
        out.clear();
        let _ = write!(
            out,
            "{:.0} fps  max {:.1} ms  avg {:.0} fps",
            self.fps, self.max_ms, self.avg_fps
        );
    }
}

/// The window's meter: its words, empty until first stepped (so a headless run, which never
/// steps it, places nothing), the wall time since they were made, and the buffer an
/// overlay's rows are rebuilt through.
#[derive(Debug, Default)]
pub struct CornerMeter {
    words: String,
    age_ms: f64,
    scratch: String,
}

impl CornerMeter {
    /// Steps the meter by a frame of `dt_ms`, remaking its words from the frame times
    /// `newest_first` (in milliseconds) every [`METER_EVERY_MS`].
    pub fn tick(&mut self, dt_ms: f64, newest_first: impl IntoIterator<Item = f64>) {
        self.age_ms += dt_ms;
        if self.words.is_empty() || self.age_ms >= METER_EVERY_MS {
            self.age_ms = 0.0;
            Meter::of(newest_first).write(&mut self.words);
        }
    }

    /// Places the words on `text`'s rows ([`place`]) for a grid `cols` cells wide.
    pub fn place(&mut self, text: &mut String, colors: &mut Vec<HudColor>, cols: u32) {
        place(text, &mut self.scratch, colors, &self.words, cols as usize);
    }
}

/// Places `meter` at the right edge of a grid `cols` cells wide, on the first row of `text`
/// whose own text ends at least two cells before it (on a new row past the last when none
/// does), rebuilding `text` through the reused `scratch`. The meter takes its row's colour in
/// `colors`; a new row past them is white. An empty meter or one wider than the grid places
/// nothing.
pub fn place(
    text: &mut String,
    scratch: &mut String,
    colors: &mut Vec<HudColor>,
    meter: &str,
    cols: usize,
) {
    if meter.is_empty() || meter.len() + GAP > cols {
        return;
    }
    let at = cols - meter.len();
    let fits = |l: &str| l.len() + GAP <= at;
    let rows = text.lines().count();
    let target = text.lines().position(fits).unwrap_or(rows);
    scratch.clear();
    for (i, line) in text
        .lines()
        .chain((target == rows).then_some(""))
        .enumerate()
    {
        scratch.push_str(line);
        if i == target {
            scratch.extend(std::iter::repeat_n(' ', at - line.len()));
            scratch.push_str(meter);
        }
        scratch.push('\n');
    }
    if colors.len() <= target {
        colors.resize(target + 1, HudColor::White);
    }
    std::mem::swap(text, scratch);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frame times newest first: `secs` seconds of `ms` frames.
    fn frames(ms: f64, secs: f64) -> impl Iterator<Item = f64> {
        std::iter::repeat_n(ms, (secs * 1e3 / ms).round() as usize)
    }

    #[test]
    fn each_figure_reads_its_own_window() {
        // Newest first: 2 s at 10 ms (100 fps), one 40 ms hitch 4 s back, one 80 ms hitch
        // 10 s back, then 50 ms frames (20 fps) to 40 s back.
        let seq: Vec<f64> = frames(10.0, 2.0)
            .chain(frames(20.0, 2.0))
            .chain([40.0])
            .chain(frames(20.0, 6.0))
            .chain([80.0])
            .chain(frames(50.0, 30.0))
            .collect();
        let m = Meter::of(seq.iter().copied());
        assert_eq!(m.fps, 100.0, "the newest second is all 10 ms frames");
        assert_eq!(m.max_ms, 40.0, "the 80 ms frame is past the 5 s window");
        // The 30 s window: 200 frames over 2 s, 100 over 2 s, the 40 ms one, 300 over 6 s,
        // the 80 ms one (10.12 s so far), then 50 ms frames until the sum reaches 30 s: 398
        // of them (the one reaching 30 000 ms included), 30.02 s in all.
        let n = 200 + 100 + 1 + 300 + 1 + 398;
        assert_eq!(m.avg_fps, f64::from(n) * 1e3 / 30_020.0);
    }

    #[test]
    fn a_short_run_reads_what_there_is() {
        assert_eq!(Meter::of([]), Meter::default());
        let m = Meter::of([25.0, 15.0]);
        assert_eq!(m.fps, 50.0);
        assert_eq!(m.max_ms, 25.0);
        assert_eq!(m.avg_fps, 50.0);
    }

    #[test]
    fn the_words() {
        let mut s = String::from("stale");
        Meter {
            fps: 61.6,
            max_ms: 21.44,
            avg_fps: 58.2,
        }
        .write(&mut s);
        assert_eq!(s, "62 fps  max 21.4 ms  avg 58 fps");
    }

    #[test]
    fn place_takes_the_first_row_with_room() {
        let (mut scratch, mut colors) = (String::new(), vec![HudColor::Red, HudColor::Yellow]);
        let mut text = String::from("a long first row\nshort\n");
        place(&mut text, &mut scratch, &mut colors, "M 1", 20);
        assert_eq!(text, "a long first row\nshort            M 1\n");
        assert_eq!(colors, [HudColor::Red, HudColor::Yellow]);
    }

    #[test]
    fn place_adds_a_row_when_none_has_room() {
        let (mut scratch, mut colors) = (String::new(), vec![HudColor::Red]);
        let mut text = String::from("xxxxxxxx");
        place(&mut text, &mut scratch, &mut colors, "M 1", 10);
        assert_eq!(text, "xxxxxxxx\n       M 1\n");
        assert_eq!(colors, [HudColor::Red, HudColor::White]);
        let mut empty = String::new();
        place(&mut empty, &mut scratch, &mut colors, "M 1", 10);
        assert_eq!(empty, "       M 1\n");
    }

    #[test]
    fn the_corner_meter_remakes_its_words_four_times_a_second() {
        let (mut text, mut colors) = (String::new(), Vec::new());
        let mut c = CornerMeter::default();
        c.place(&mut text, &mut colors, 40);
        assert_eq!(text, "", "never stepped, it places nothing");
        c.tick(20.0, [20.0]);
        c.tick(20.0, [10.0, 20.0]);
        c.place(&mut text, &mut colors, 40);
        assert_eq!(text.trim(), "50 fps  max 20.0 ms  avg 50 fps");
        for _ in 0..12 {
            c.tick(20.0, [10.0]);
        }
        text.clear();
        c.place(&mut text, &mut colors, 40);
        assert_eq!(text.trim(), "100 fps  max 10.0 ms  avg 100 fps");
    }

    #[test]
    fn place_skips_an_empty_or_too_wide_meter() {
        let (mut scratch, mut colors) = (String::new(), Vec::new());
        let mut text = String::from("row");
        place(&mut text, &mut scratch, &mut colors, "", 40);
        place(&mut text, &mut scratch, &mut colors, "0123456789", 11);
        assert_eq!(text, "row");
        assert!(colors.is_empty());
    }
}
