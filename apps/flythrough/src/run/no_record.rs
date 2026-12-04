//! `--read-no-record F` (headless): the sky visibility a frame showed at the lighting pixels
//! whose face holds no sky record, against the record those pixels read once the live queue
//! has drained under a still camera.
//!
//! At frame `F` the temporal pass's visibility pair (its r: the sky visibility the frame shows,
//! the no-ray value's fade or the rays' running mean) and its moments' source word
//! (`SOURCE_*` in `pair.wgsl`, written while the store's reads are counted) are read back with
//! the hit positions. Every pixel whose word names no record (own summary, column, no value or
//! a prior where the ray was cast) is a row. The queue then bakes at the drain's budget a frame
//! until it holds no job and no full chunk without a block, residency full, on [`IDLE_FRAMES`]
//! frames in a row, or for [`DRAIN_FRAMES_MAX`] frames; the same pixels are read again, and a pixel whose word is now a
//! fresh record, its hit within [`HIT_MOVE_MAX`] voxels of the first, gives its record `r`.
//! The four figures ([`Figures::of`]) are printed over the landed pairs, and the run exits.

use crate::run::Run;
use crate::run::queue::PRE_ROLL_DRAIN_MS;
use svet_app::Gpu;

/// Frames in a row the queue must read idle, residency full, before the drained read.
const IDLE_FRAMES: u32 = 30;

/// Frames past `F` the drain runs at most before the read takes the pixels that landed.
pub(crate) const DRAIN_FRAMES_MAX: u32 = 30_000;

/// Voxels a pixel's hit may move between the two reads (the lighting grid's jitter) and still
/// count as the same face.
const HIT_MOVE_MAX: f32 = 1.5;

/// The source words (`pair.wgsl`'s `SOURCE_*`) as the moments' w carries them.
const SOURCE_RECORD: u8 = 1;
const SOURCE_RECORD_STALE: u8 = 2;
const SOURCE_OWN_SUMMARY: u8 = 3;
const SOURCE_COLUMN: u8 = 4;
const SOURCE_NO_VALUE: u8 = 5;
const SOURCE_MISMATCH: u8 = 6;

/// A source word's name on the rows and the lines.
fn source_name(word: u8) -> &'static str {
    match word {
        SOURCE_RECORD => "record",
        SOURCE_RECORD_STALE => "record stale (ray)",
        SOURCE_OWN_SUMMARY => "own summary",
        SOURCE_COLUMN => "column",
        SOURCE_NO_VALUE => "ray (no value)",
        SOURCE_MISMATCH => "prior under a ray",
        _ => "none",
    }
}

/// The source word in a moments texel's w: the kind (0, 1 or 2) plus the word over 16.
fn source_word(w: f32) -> u8 {
    ((w - w.floor()) * 16.0).round() as u8
}

/// The four figures over `(e, r)` pairs: `e` the sky visibility a frame showed at a pixel with
/// no record, `r` the record it read after the drain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Figures {
    /// The pairs.
    pub(crate) n: usize,
    /// The share with `e < 0.05` and `r >= 0.15`: black where lit.
    pub(crate) black_where_lit: f64,
    /// The share with `e > r + 0.25`: bright where dark.
    pub(crate) bright_where_dark: f64,
    /// The mean of `|e - r|`.
    pub(crate) mean_abs: f64,
    /// The 95th percentile of `|e - r|`, nearest rank.
    pub(crate) p95_abs: f64,
}

impl Figures {
    pub(crate) fn of(pairs: &[(f32, f32)]) -> Self {
        let n = pairs.len();
        if n == 0 {
            return Self::default();
        }
        let share = |f: &dyn Fn(f32, f32) -> bool| {
            pairs.iter().filter(|&&(e, r)| f(e, r)).count() as f64 / n as f64
        };
        let mut d: Vec<f64> = pairs
            .iter()
            .map(|&(e, r)| f64::from((e - r).abs()))
            .collect();
        d.sort_by(f64::total_cmp);
        let rank = (0.95 * n as f64).ceil() as usize;
        Self {
            n,
            black_where_lit: share(&|e, r| e < 0.05 && r >= 0.15),
            bright_where_dark: share(&|e, r| e > r + 0.25),
            mean_abs: d.iter().sum::<f64>() / n as f64,
            p95_abs: d[rank.clamp(1, n) - 1],
        }
    }

    fn text(&self) -> String {
        format!(
            "black where lit {:.4}, bright where dark {:.4}, mean |e - r| {:.4}, p95 |e - r| {:.4} over {} pixels",
            self.black_where_lit, self.bright_where_dark, self.mean_abs, self.p95_abs, self.n
        )
    }
}

/// One no-record pixel at frame `F`: its index in the lighting grid, its hit, the visibility
/// shown and its source word.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    px: usize,
    hit: [f32; 3],
    e: f32,
    source: u8,
}

/// `--read-no-record`'s state.
#[derive(Debug, Default)]
pub(crate) enum NoRecordRead {
    #[default]
    Waiting,
    Draining {
        rows: Vec<Row>,
        /// The frame read.
        at: u32,
        idle: u32,
    },
    Done,
}

/// The lighting grid's hits, visibility pairs and moments the last finished encode wrote.
struct Grid {
    hits: Vec<[f32; 4]>,
    pair: Vec<[f32; 4]>,
    moments: Vec<[f32; 4]>,
}

impl Grid {
    fn read(gpu: &Gpu, frame: &svet_render::Frame) -> Self {
        let (d, q) = (&gpu.device, &gpu.queue);
        let debug = svet_render::debug::read_rgba16f;
        Self {
            hits: svet_render::debug::read_rgba32f(
                d,
                q,
                svet_render::debug::light_hit_positions(frame),
            ),
            pair: debug(d, q, svet_render::debug::visibility_pair(frame)),
            moments: debug(d, q, svet_render::debug::moments(frame)),
        }
    }

    /// The source word at pixel `px`, 0 outside the grid.
    fn word(&self, px: usize) -> u8 {
        self.moments.get(px).map_or(0, |m| source_word(m[3]))
    }

    /// The pixels with a hit.
    fn lit(&self) -> impl Iterator<Item = (usize, &[f32; 4])> {
        self.hits
            .iter()
            .enumerate()
            .filter(|(_, h)| h[3].is_finite() && h[3] < 1.0e30)
    }

    /// The rows: the lit pixels whose source word names no record.
    fn rows(&self) -> Vec<Row> {
        self.lit()
            .filter_map(|(px, h)| {
                let source = self.word(px);
                (SOURCE_OWN_SUMMARY..=SOURCE_MISMATCH)
                    .contains(&source)
                    .then(|| Row {
                        px,
                        hit: [h[0], h[1], h[2]],
                        e: self.pair[px][0],
                        source,
                    })
            })
            .collect()
    }

    /// Row `r`'s record after the drain: the pair's r where the pixel's word is a fresh record
    /// and its hit moved at most [`HIT_MOVE_MAX`] voxels; `None` where it did not land.
    fn record_of(&self, r: &Row) -> Option<f32> {
        let (h, p) = (self.hits.get(r.px)?, self.pair.get(r.px)?);
        let moved: f32 = (0..3)
            .map(|k| (h[k] - r.hit[k]).powi(2))
            .sum::<f32>()
            .sqrt();
        (self.word(r.px) == SOURCE_RECORD && moved <= HIT_MOVE_MAX).then_some(p[0])
    }
}

/// The queue's depth, jobs and coarse chunks as the lines name them.
fn queue_text(st: Option<svet_render::bake::QueueStats>) -> String {
    format!(
        "queue depth {}, jobs {}, coarse {}",
        st.map_or(0, |s| s.depth),
        st.map_or(0, |s| s.jobs),
        st.map_or(0, |s| s.coarse),
    )
}

impl Run {
    /// `--read-no-record`'s step after a frame's submit, with `self.frame` the frame just drawn:
    /// the rows a frame after `F` (whose submit leaves `F`'s copy of the targets current), the
    /// drain's count, then the drained read, its lines and the run's end (`true`).
    pub(crate) fn no_record_step(&mut self, gpu: &Gpu) -> bool {
        let Some(f) = self.args.outdoor.read_no_record else {
            return false;
        };
        let st = self.queue.stats;
        let resident = self.resident_now();
        let eye = self.fly.camera.position.to_array();
        let Some(gfx) = self.gfx.as_mut() else {
            return false;
        };
        match &mut self.no_record {
            NoRecordRead::Waiting if self.frame == f + 1 => {
                let grid = Grid::read(gpu, &gfx.frame);
                let rows = grid.rows();
                println!(
                    "no record: frame {f}, eye x {:.1} y {:.1} z {:.1}, {} of {} lit pixels ({} in the grid) with no sky record; {}; {}",
                    eye[0],
                    eye[1],
                    eye[2],
                    rows.len(),
                    grid.lit().count(),
                    grid.hits.len(),
                    queue_text(st),
                    source_counts(&rows),
                );
                gfx.apply(|s| {
                    s.bake.budget = svet_render::bake::Budget::PerFrame {
                        ms: PRE_ROLL_DRAIN_MS,
                    }
                });
                self.no_record = NoRecordRead::Draining {
                    rows,
                    at: f,
                    idle: 0,
                };
                false
            }
            NoRecordRead::Draining { rows, at, idle } => {
                // Idle here leaves the coarse blocks out of `drain_idle`: a coarse chunk whose
                // refinement the queue does not take under a still camera reads its coarse
                // answer at the drained read as at any later frame.
                let quiet = resident && st.is_some_and(|s| s.jobs == 0 && s.depth == 0);
                *idle = if quiet { *idle + 1 } else { 0 };
                let landed = *idle >= IDLE_FRAMES;
                if !landed && self.frame < *at + 1 + DRAIN_FRAMES_MAX {
                    return false;
                }
                let grid = Grid::read(gpu, &gfx.frame);
                let rows = std::mem::take(rows);
                let head = format!(
                    "no record: drained read at frame {} ({}; {})",
                    self.frame - 1,
                    if landed {
                        "the queue idle with residency full"
                    } else {
                        "timed out"
                    },
                    queue_text(st),
                );
                for l in drained_lines(&grid, &rows, *at, head) {
                    println!("{l}");
                }
                if let Some(path) = &self.args.read_no_record_rows
                    && let Err(e) = write_rows(path, &grid, &rows)
                {
                    println!("no record: rows not written to {}: {e}", path.display());
                }
                self.no_record = NoRecordRead::Done;
                true
            }
            _ => false,
        }
    }
}

/// The rows' count by source word.
fn source_counts(rows: &[Row]) -> String {
    let mut by = std::collections::BTreeMap::<u8, usize>::new();
    for r in rows {
        *by.entry(r.source).or_default() += 1;
    }
    by.iter()
        .map(|(w, n)| format!("{} {n}", source_name(*w)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The drained read's lines: `head` with the rows that landed, the rows' sources then, the
/// four figures over the landed pairs and per source word at frame `at`.
fn drained_lines(grid: &Grid, rows: &[Row], at: u32, head: String) -> Vec<String> {
    let mut all = Vec::new();
    let mut any = Vec::new();
    let mut by = std::collections::BTreeMap::<u8, Vec<(f32, f32)>>::new();
    for r in rows {
        if let Some(rec) = grid.record_of(r) {
            all.push((r.e, rec));
            by.entry(r.source).or_default().push((r.e, rec));
        }
        if grid.word(r.px) == SOURCE_RECORD {
            any.push((r.e, grid.pair[r.px][0]));
        }
    }
    let then: Vec<Row> = rows
        .iter()
        .map(|r| Row {
            source: grid.word(r.px),
            ..*r
        })
        .collect();
    let mut out = vec![
        format!(
            "{head}: {} of the {} rows of frame {at} read a fresh record",
            all.len(),
            rows.len()
        ),
        format!(
            "no record: the rows' sources at the drained read: {}",
            source_counts(&then)
        ),
        format!("no record: frame {at}: {}", Figures::of(&all).text()),
        format!(
            "no record: frame {at}, every row at a fresh record whatever its hit's move: {}",
            Figures::of(&any).text()
        ),
    ];
    for (w, pairs) in by {
        out.push(format!(
            "no record: frame {at}, source {}: {}",
            source_name(w),
            Figures::of(&pairs).text()
        ));
    }
    out
}

/// `--read-no-record-rows`: one tab-separated line per row: the pixel, its hit, `e`, its
/// source, `r` (empty where it did not land) and its source at the drained read.
fn write_rows(path: &std::path::Path, grid: &Grid, rows: &[Row]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(w, "px\tx\ty\tz\te\tsource\tr\tdrained source")?;
    for r in rows {
        let rec = grid
            .record_of(r)
            .map_or(String::new(), |v| format!("{v:.4}"));
        writeln!(
            w,
            "{}\t{:.2}\t{:.2}\t{:.2}\t{:.4}\t{}\t{rec}\t{}",
            r.px,
            r.hit[0],
            r.hit[1],
            r.hit[2],
            r.e,
            source_name(r.source),
            source_name(grid.word(r.px))
        )?;
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four figures over 8 pairs, by hand: black where lit `(0, 0.5)`, `(0.02, 0.15)`
    /// (2 of 8); bright where dark `(0.6, 0.2)`, `(1, 0.5)` (2 of 8); `(0.04, 0.1)` is neither
    /// (r under 0.15), `(0.4, 0.2)` neither (e under r + 0.25).
    #[test]
    fn figures_by_hand() {
        let pairs = [
            (0.0, 0.5),
            (0.02, 0.15),
            (0.6, 0.2),
            (1.0, 0.5),
            (0.04, 0.1),
            (0.4, 0.2),
            (0.3, 0.3),
            (0.8, 0.9),
        ];
        let f = Figures::of(&pairs);
        assert_eq!(f.n, 8);
        assert_eq!(f.black_where_lit, 0.25);
        assert_eq!(f.bright_where_dark, 0.25);
        // |e - r|: 0.5, 0.13, 0.4, 0.5, 0.06, 0.2, 0, 0.1; sum 1.89.
        assert!((f.mean_abs - 1.89 / 8.0).abs() < 1e-6, "{}", f.mean_abs);
        // Nearest rank: ceil(0.95 * 8) = 8, the largest.
        assert!((f.p95_abs - 0.5).abs() < 1e-6, "{}", f.p95_abs);
        assert_eq!(Figures::of(&[]), Figures::default());
    }

    /// The source word rides the moments' w over any kind: 1 + 4 / 16 is the column.
    #[test]
    fn source_word_reads_over_the_kind() {
        assert_eq!(source_word(1.0 + 4.0 / 16.0), SOURCE_COLUMN);
        assert_eq!(source_word(2.0 + 1.0 / 16.0), SOURCE_RECORD);
        assert_eq!(source_word(0.0), 0);
    }
}
