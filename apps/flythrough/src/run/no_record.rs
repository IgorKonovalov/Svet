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
//! The five figures ([`Figures::of`]) are printed over the landed pairs, and the run exits.
//! The drained read waits for a frame at `F`'s jitter phase, so the hit test checks the face.
//!
//! `--read-no-record-arms` draws frame `F`'s lighting once per arm of [`ARMS`] before the frame's
//! own encode, the queue and the stream not stepped between them, and keeps each arm's `e` at the
//! rows: every arm is read on the same pixels against the same records.
//! `--read-no-record-steps` reads the rows every frame of the drain ([`Steps`]).

use crate::run::Run;
use crate::run::queue::PRE_ROLL_DRAIN_MS;
use svet_app::Gpu;
use svet_render::settings::{NoRecordHold, NoRecordSky};
use svet_render::wgpu;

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
const SOURCE_NEIGHBORS: u8 = 7;
const SOURCE_LEVEL1: u8 = 8;
const SOURCE_LEVEL2: u8 = 9;
const SOURCE_HORIZON: u8 = 10;
const SOURCE_FLOOR: u8 = 11;

/// The arms `--read-no-record-arms` draws: today's (binary seeded), then the four held arms.
const ARMS: [(NoRecordSky, NoRecordHold); 5] = [
    (NoRecordSky::Binary, NoRecordHold::Seeded),
    (NoRecordSky::Chain, NoRecordHold::Held),
    (NoRecordSky::Parents, NoRecordHold::Held),
    (NoRecordSky::Horizon, NoRecordHold::Held),
    (NoRecordSky::Floor, NoRecordHold::Held),
];

/// A source word's name on the rows and the lines.
fn source_name(word: u8) -> &'static str {
    match word {
        SOURCE_RECORD => "record",
        SOURCE_RECORD_STALE => "record stale (ray)",
        SOURCE_OWN_SUMMARY => "own summary",
        SOURCE_COLUMN => "column",
        SOURCE_NO_VALUE => "ray (no value)",
        SOURCE_MISMATCH => "prior under a ray",
        SOURCE_NEIGHBORS => "neighbours",
        SOURCE_LEVEL1 => "level 1",
        SOURCE_LEVEL2 => "level 2",
        SOURCE_HORIZON => "horizon",
        SOURCE_FLOOR => "floor",
        _ => "none",
    }
}

/// The source word in a moments texel's w: the kind (0, 1 or 2) plus the word over 32.
fn source_word(w: f32) -> u8 {
    ((w - w.floor()) * 32.0).round() as u8
}

/// Whether source word `w` names no record (the rows' test).
fn no_record_word(w: u8) -> bool {
    (SOURCE_OWN_SUMMARY..=SOURCE_FLOOR).contains(&w)
}

/// The five figures over `(e, r)` pairs: `e` the sky visibility a frame showed at a pixel with
/// no record, `r` the record it read after the drain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Figures {
    /// The pairs.
    pub(crate) n: usize,
    /// The share with `e < 0.05` and `r >= 0.15`: black where lit.
    pub(crate) black_where_lit: f64,
    /// The share with `e > r + 0.25`: bright where dark.
    pub(crate) bright_where_dark: f64,
    /// The share with `r >= 0.05` and `e < r / 2`: dark where lit.
    pub(crate) dark_where_lit: f64,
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
            dark_where_lit: share(&|e, r| r >= 0.05 && e < r / 2.0),
            mean_abs: d.iter().sum::<f64>() / n as f64,
            p95_abs: d[rank.clamp(1, n) - 1],
        }
    }

    fn text(&self) -> String {
        format!(
            "black where lit {:.4}, bright where dark {:.4}, dark where lit {:.4}, mean |e - r| {:.4}, p95 |e - r| {:.4} over {} pixels",
            self.black_where_lit,
            self.bright_where_dark,
            self.dark_where_lit,
            self.mean_abs,
            self.p95_abs,
            self.n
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

/// One arm's read of frame `F`: the shown visibility and the source word at every pixel.
#[derive(Debug)]
pub(crate) struct ArmRead {
    e: Vec<f32>,
    words: Vec<u8>,
}

/// `--read-no-record`'s state.
#[derive(Debug, Default)]
pub(crate) enum NoRecordRead {
    #[default]
    Waiting,
    /// Frame `F`'s arms read, in [`ARMS`]' order.
    Armed(Vec<ArmRead>),
    Draining {
        rows: Vec<Row>,
        /// The arms' reads of frame `F`, empty without `--read-no-record-arms`.
        arms: Vec<ArmRead>,
        /// The frame read.
        at: u32,
        idle: u32,
        /// The drain's per-frame reads, with `--read-no-record-steps`.
        steps: Option<Vec<Steps>>,
    },
    Done,
}

/// One row's reads over the drain (`--read-no-record-steps`): the frame before's hit, shown
/// visibility and word; the largest one-frame change while it stays no-record, and from its
/// landing (the first frame its word is a fresh record) over [`LANDING_FRAMES`] frames with the
/// value it showed the frame before. A change counts only where the hit moved at most
/// [`HIT_MOVE_MAX`] voxels since the frame before.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Steps {
    prev: Option<([f32; 3], f32, u8)>,
    unbaked_max: f32,
    unbaked_over: bool,
    landed: Option<Landing>,
}

/// A row's landing: the frame, the value shown the frame before, the largest one-frame change
/// since.
#[derive(Clone, Copy, Debug)]
struct Landing {
    frame: u32,
    before: f32,
    max: f32,
    /// The frame of the largest change.
    max_at: u32,
}

/// Frames after a landing its one-frame changes are read over: a fade's 16 and two more.
const LANDING_FRAMES: u32 = 18;

/// A one-frame change over this while a row stays unbaked is counted (the amendment's 0.1).
const UNBAKED_STEP: f32 = 0.1;

impl Steps {
    /// The row's next frame `frame`: hit `h`, shown `e`, word `w`.
    fn push(&mut self, frame: u32, h: [f32; 3], e: f32, w: u8) {
        if let Some((ph, pe, pw)) = self.prev {
            let moved = (0..3).map(|k| (h[k] - ph[k]).powi(2)).sum::<f32>().sqrt();
            let d = (e - pe).abs();
            if moved <= HIT_MOVE_MAX {
                if no_record_word(pw) && no_record_word(w) {
                    self.unbaked_max = self.unbaked_max.max(d);
                    self.unbaked_over |= d > UNBAKED_STEP;
                }
                if let Some(l) = self
                    .landed
                    .as_mut()
                    .filter(|l| frame <= l.frame + LANDING_FRAMES && d > l.max)
                {
                    (l.max, l.max_at) = (d, frame);
                }
            }
            if self.landed.is_none() && no_record_word(pw) && w == SOURCE_RECORD {
                self.landed = Some(Landing {
                    frame,
                    before: pe,
                    max: if moved <= HIT_MOVE_MAX { d } else { 0.0 },
                    max_at: frame,
                });
            }
        }
        self.prev = Some((h, e, w));
    }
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
                no_record_word(source).then(|| Row {
                    px,
                    hit: [h[0], h[1], h[2]],
                    e: self.pair[px][0],
                    source,
                })
            })
            .collect()
    }

    /// This read as an arm's: every pixel's shown visibility and word.
    fn arm(&self) -> ArmRead {
        ArmRead {
            e: self.pair.iter().map(|p| p[0]).collect(),
            words: (0..self.pair.len()).map(|px| self.word(px)).collect(),
        }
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
    /// `--read-no-record-arms`' draws, before frame `F`'s own encode: the lighting under each
    /// arm of [`ARMS`] in turn, each encoded and submitted alone with the frame's parameters
    /// (no advance, so the same jitter and targets) and read back; the run's lighting is put
    /// back for the frame's own encode.
    pub(crate) fn no_record_arms(&mut self, gpu: &Gpu) {
        let (Some(f), true) = (
            self.args.outdoor.read_no_record,
            self.args.outdoor.read_no_record_arms,
        ) else {
            return;
        };
        if self.frame != f || !matches!(self.no_record, NoRecordRead::Waiting) {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let own = gfx.frame.settings().lighting;
        let mut reads = Vec::new();
        for (sky, hold) in ARMS {
            gfx.apply(|s| (s.lighting.no_record_sky, s.lighting.no_record_hold) = (sky, hold));
            let params = gfx.frame.params(&gfx.mirror, &self.fly.camera, &self.light);
            let mut enc = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            gfx.frame.encode(&mut enc, &gfx.mirror, &params, None);
            gpu.queue.submit([enc.finish()]);
            reads.push(Grid::read(gpu, &gfx.frame).arm());
        }
        gfx.apply(|s| s.lighting = own);
        self.no_record = NoRecordRead::Armed(reads);
    }

    /// `--read-no-record`'s step after a frame's submit, with `self.frame` the frame just drawn:
    /// the rows a frame after `F` (whose submit leaves `F`'s copy of the targets current), the
    /// drain's count (and with `--read-no-record-steps` every frame's read of the rows), then
    /// the drained read at a frame of `F`'s jitter phase, its lines and the run's end (`true`).
    pub(crate) fn no_record_step(&mut self, gpu: &Gpu) -> bool {
        let Some(f) = self.args.outdoor.read_no_record else {
            return false;
        };
        let st = self.queue.stats;
        let resident = self.resident_now();
        let eye = self.fly.camera.position.to_array();
        let steps_on = self.args.outdoor.read_no_record_steps;
        let Some(gfx) = self.gfx.as_mut() else {
            return false;
        };
        let s = gfx.frame.settings();
        let phases = s
            .fsr2
            .phases(gfx.frame.internal_size()[0], gfx.frame.output_size()[0])
            .max(1);
        match &mut self.no_record {
            NoRecordRead::Waiting | NoRecordRead::Armed(_) if self.frame == f + 1 => {
                let grid = Grid::read(gpu, &gfx.frame);
                let rows = grid.rows();
                println!(
                    "no record: frame {f}, eye x {:.1} y {:.1} z {:.1}, {} of {} lit pixels ({} in the grid) with no sky record; {}; {}; the run's arm {} {}, jitter phases {phases}",
                    eye[0],
                    eye[1],
                    eye[2],
                    rows.len(),
                    grid.lit().count(),
                    grid.hits.len(),
                    queue_text(st),
                    source_counts(&rows),
                    s.lighting.no_record_sky.name(),
                    s.lighting.no_record_hold.name(),
                );
                let arms = match std::mem::take(&mut self.no_record) {
                    NoRecordRead::Armed(a) => a,
                    _ => Vec::new(),
                };
                for ((sky, hold), a) in ARMS.iter().zip(&arms) {
                    let n = grid
                        .lit()
                        .filter(|&(px, _)| no_record_word(a.words[px]))
                        .count();
                    println!(
                        "no record: frame {f}, arm {} {}: {n} no-record pixels; {}",
                        sky.name(),
                        hold.name(),
                        arm_source_counts(&rows, a)
                    );
                }
                gfx.apply(|s| {
                    s.bake.budget = svet_render::bake::Budget::PerFrame {
                        ms: PRE_ROLL_DRAIN_MS,
                    }
                });
                let steps = steps_on.then(|| vec![Steps::default(); rows.len()]);
                self.no_record = NoRecordRead::Draining {
                    rows,
                    arms,
                    at: f,
                    idle: 0,
                    steps,
                };
                false
            }
            NoRecordRead::Draining {
                rows,
                arms,
                at,
                idle,
                steps,
            } => {
                if let Some(steps) = steps.as_mut() {
                    let grid = Grid::read(gpu, &gfx.frame);
                    for (r, st) in rows.iter().zip(steps.iter_mut()) {
                        let h = grid.hits.get(r.px).copied().unwrap_or([0.0; 4]);
                        let e = grid.pair.get(r.px).map_or(0.0, |p| p[0]);
                        st.push(self.frame - 1, [h[0], h[1], h[2]], e, grid.word(r.px));
                    }
                }
                // Idle here leaves the coarse blocks out of `drain_idle`: a coarse chunk whose
                // refinement the queue does not take under a still camera reads its coarse
                // answer at the drained read as at any later frame.
                let quiet = resident && st.is_some_and(|s| s.jobs == 0 && s.depth == 0);
                *idle = if quiet { *idle + 1 } else { 0 };
                let landed = *idle >= IDLE_FRAMES;
                let timed_out = self.frame >= *at + 1 + DRAIN_FRAMES_MAX;
                // The read frame is `self.frame - 1`: it waits for one at F's jitter phase.
                let in_phase = (self.frame - 1 - *at).is_multiple_of(phases);
                if !(landed || timed_out) || !in_phase {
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
                for l in arm_lines(&grid, &rows, arms, *at) {
                    println!("{l}");
                }
                if let Some(steps) = steps.as_ref() {
                    for l in step_lines(&grid, &rows, steps) {
                        println!("{l}");
                    }
                }
                if let Some(path) = &self.args.read_no_record_rows
                    && let Err(e) = write_rows(path, &grid, &rows, arms)
                {
                    println!("no record: rows not written to {}: {e}", path.display());
                }
                if let (Some(path), Some(steps)) = (&self.args.read_no_record_rows, steps.as_ref())
                    && let Err(e) =
                        write_steps(&path.with_extension("steps.tsv"), &grid, &rows, steps)
                {
                    println!("no record: steps not written: {e}");
                }
                self.no_record = NoRecordRead::Done;
                true
            }
            _ => false,
        }
    }
}

/// The rows' count by arm `a`'s source word.
fn arm_source_counts(rows: &[Row], a: &ArmRead) -> String {
    let then: Vec<Row> = rows
        .iter()
        .map(|r| Row {
            source: a.words.get(r.px).copied().unwrap_or(0),
            ..*r
        })
        .collect();
    source_counts(&then)
}

/// Each arm's five figures over the rows that landed, its `e` the arm's read of frame `at`.
fn arm_lines(grid: &Grid, rows: &[Row], arms: &[ArmRead], at: u32) -> Vec<String> {
    ARMS.iter()
        .zip(arms)
        .map(|((sky, hold), a)| {
            let pairs: Vec<(f32, f32)> = rows
                .iter()
                .filter_map(|r| Some((*a.e.get(r.px)?, grid.record_of(r)?)))
                .collect();
            format!(
                "no record: frame {at}, arm {} {}: {}",
                sky.name(),
                hold.name(),
                Figures::of(&pairs).text()
            )
        })
        .collect()
}

/// `--read-no-record-steps`' lines: over every row, the largest one-frame change while it was
/// no-record (before its landing) and the share over [`UNBAKED_STEP`]; over the rows that landed
/// with a record at the drained read, the largest one-frame change from the landing against
/// `|before - r| / 16 + 2 / 255`, the rows over it and the largest excess.
fn step_lines(grid: &Grid, rows: &[Row], steps: &[Steps]) -> Vec<String> {
    let (mut n_un, mut max_un, mut over_un) = (0usize, 0.0f32, 0usize);
    let (mut n_l, mut max_l, mut over_l, mut excess) = (0usize, 0.0f32, 0usize, f32::MIN);
    for (r, s) in rows.iter().zip(steps) {
        if s.prev.is_some() {
            n_un += 1;
            max_un = max_un.max(s.unbaked_max);
            over_un += usize::from(s.unbaked_over);
        }
        if let (Some(l), Some(rec)) = (s.landed, grid.record_of(r)) {
            n_l += 1;
            max_l = max_l.max(l.max);
            let bar = (l.before - rec).abs() / 16.0 + 2.0 / 255.0;
            over_l += usize::from(l.max > bar);
            excess = excess.max(l.max - bar);
        }
    }
    vec![
        format!(
            "no record: steps, while unbaked (to each row's landing): {n_un} rows, largest one-frame change {max_un:.4}, {over_un} rows ({:.4}) over {UNBAKED_STEP}",
            over_un as f64 / n_un.max(1) as f64
        ),
        format!(
            "no record: steps, at the landing: {n_l} rows, largest one-frame change {max_l:.4}, {over_l} rows over |before - r| / 16 + 2 / 255, largest excess {excess:.4}"
        ),
    ]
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
fn write_rows(
    path: &std::path::Path,
    grid: &Grid,
    rows: &[Row],
    arms: &[ArmRead],
) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(w, "px\tx\ty\tz\te\tsource\tr\tdrained source")?;
    for (sky, _) in ARMS.iter().take(arms.len()) {
        write!(w, "\te {0}\tsource {0}", sky.name())?;
    }
    writeln!(w)?;
    for r in rows {
        let rec = grid
            .record_of(r)
            .map_or(String::new(), |v| format!("{v:.4}"));
        write!(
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
        for a in arms {
            let (e, src) = (a.e.get(r.px).copied(), a.words.get(r.px).copied());
            write!(
                w,
                "\t{:.4}\t{}",
                e.unwrap_or(-1.0),
                source_name(src.unwrap_or(0))
            )?;
        }
        writeln!(w)?;
    }
    w.flush()
}

/// `--read-no-record-steps` beside `--read-no-record-rows`: one line per landed row: the pixel,
/// its landing frame, the value before, its record, the largest one-frame change and its frame.
fn write_steps(
    path: &std::path::Path,
    grid: &Grid,
    rows: &[Row],
    steps: &[Steps],
) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(w, "px\tlanded\tbefore\tr\tmax\tmax at")?;
    for (r, s) in rows.iter().zip(steps) {
        if let (Some(l), Some(rec)) = (s.landed, grid.record_of(r)) {
            writeln!(
                w,
                "{}\t{}\t{:.4}\t{rec:.4}\t{:.4}\t{}",
                r.px, l.frame, l.before, l.max, l.max_at
            )?;
        }
    }
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first four figures over 8 pairs, by hand: black where lit `(0, 0.5)`, `(0.02, 0.15)`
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

    /// The source word rides the moments' w over any kind: 1 + 4 / 32 is the column, 2 + 11 /
    /// 32 the floor (the largest word, under the kind's 0.5).
    #[test]
    fn source_word_reads_over_the_kind() {
        assert_eq!(source_word(1.0 + 4.0 / 32.0), SOURCE_COLUMN);
        assert_eq!(source_word(2.0 + 1.0 / 32.0), SOURCE_RECORD);
        assert_eq!(source_word(2.0 + 11.0 / 32.0), SOURCE_FLOOR);
        assert_eq!(source_word(0.0), 0);
    }

    /// Dark where lit by hand: `(0.1, 0.3)` and `(0, 0.05)` (r at least 0.05, e under r / 2);
    /// `(0.2, 0.3)` is not (e over r / 2), `(0, 0.04)` not (r under 0.05).
    #[test]
    fn dark_where_lit_by_hand() {
        let f = Figures::of(&[(0.1, 0.3), (0.0, 0.05), (0.2, 0.3), (0.0, 0.04)]);
        assert_eq!(f.dark_where_lit, 0.5);
    }

    /// A row's steps: a held value's change while unbaked, its landing's frame and the value
    /// before, the changes over the fade; a frame whose hit moved past the limit is not read.
    #[test]
    fn steps_read_the_unbaked_changes_and_the_landing() {
        let mut s = Steps::default();
        let h = [0.0; 3];
        s.push(1, h, 0.2, SOURCE_NEIGHBORS);
        s.push(2, h, 0.35, SOURCE_LEVEL1);
        s.push(3, [5.0, 0.0, 0.0], 0.9, SOURCE_LEVEL1);
        s.push(4, [5.0, 0.0, 0.0], 0.3, SOURCE_LEVEL1);
        s.push(5, [5.0, 0.0, 0.0], 0.32, SOURCE_RECORD);
        s.push(6, [5.0, 0.0, 0.0], 0.36, SOURCE_RECORD);
        assert!((s.unbaked_max - 0.6).abs() < 1e-6, "{}", s.unbaked_max);
        assert!(s.unbaked_over);
        let l = s.landed.expect("landed");
        assert_eq!(l.frame, 5);
        assert!((l.before - 0.3).abs() < 1e-6);
        assert!((l.max - 0.04).abs() < 1e-6, "{}", l.max);
    }
}
