//! A run's report (`--report DIR` writes `DIR/run.json`): what the run was, on which adapter,
//! and its frame times as nearest-rank percentiles, the warm-up apart; with streaming, the
//! mirror sync's stages per frame (`streaming`). Written with `std` only (no serialization
//! crate); [`json`] is the minimal reader the tester build's launcher reads it back with.
//!
//! The recorder's series are allocated once, for the path's length at 240 frames a second;
//! past that (a tour left running) each series keeps its newest frames as a ring, so the frame
//! path never allocates.

use std::fmt::Write as _;

use svet_render::SyncStats;

use crate::path::WARMUP_S;

mod queue;
mod take;
pub use queue::{QueueDrain, drain_words, rule_hash_text};
pub use take::{TakeLine, residency_hash};

/// The `schema` field: bumped when a field changes meaning or goes away.
pub const SCHEMA: u32 = 3;

/// Frames a second the recorder's series are sized for.
pub const SIZED_FPS: f32 = 240.0;

/// A wall frame over this is a hitch the report counts (`over_33ms`): under 30 frames a
/// second.
pub const OVER_33_MS: f64 = 33.3;
/// A wall frame over this is a stall the report counts (`over_100ms`).
pub const OVER_100_MS: f64 = 100.0;

/// The commit the binary was built from: `SVET_COMMIT` at build time, `unknown` without it.
pub const COMMIT: &str = match option_env!("SVET_COMMIT") {
    Some(c) => c,
    None => "unknown",
};

/// Nearest-rank percentiles of one series, in milliseconds unless its name says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Percentiles {
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

/// The `p`-th percentile (0 to 100] of `sorted` (ascending, not empty) by nearest rank: the
/// value at rank `ceil(p / 100 * n)`, counted from 1. The fly-through's one rank statistic:
/// the report's, the exit lines' ([`percentile`]), the readings line's (`Enter`) median and the HUD's frame
/// row read it.
pub fn nearest_rank<T: Copy>(sorted: &[T], p: f64) -> T {
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

impl Percentiles {
    /// The percentiles of `v`, sorted in place; `None` when it is empty.
    pub fn of(v: &mut [f64]) -> Option<Self> {
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(Self {
            p50: nearest_rank(v, 50.0),
            p95: nearest_rank(v, 95.0),
            p99: nearest_rank(v, 99.0),
            max: nearest_rank(v, 100.0),
        })
    }
}

/// The adapter a run drew on, as `wgpu` names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AdapterLine {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
    pub backend: String,
}

/// The surface a run presented to, as `wgpu` names it: the format (`Bgra8Unorm`) and the
/// colour space it was configured with (`Srgb`, `Auto`); `None` colour space headless.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceLine {
    pub format: String,
    pub color_space: Option<String>,
}

/// One run's report, the contents of `run.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct RunReport {
    pub version: &'static str,
    pub commit: &'static str,
    pub scene: &'static str,
    pub path: &'static str,
    pub mode: &'static str,
    pub output: [u32; 2],
    pub internal: [u32; 2],
    pub internal_scale: &'static str,
    pub upscaler: &'static str,
    /// The headlamp at the run's start (`--lamp`; off in a benchmark), written `on` or `off`.
    /// A tour without `--tester` can switch it with `F7`; a benchmark cannot.
    pub lamp: bool,
    /// The cave's ore kinds (`--ore-kinds`), `one` or `three`, and the dim and beacon shares of
    /// veins out of 65536 (`[0, 0]` for one).
    pub ore_kinds: &'static str,
    pub ore_shares: [u16; 2],
    pub adapter: Option<AdapterLine>,
    /// The surface the run presented to; `None` before the device exists.
    pub surface: Option<SurfaceLine>,
    /// The path's length in seconds.
    pub path_s: f32,
    /// Frames measured: the run's frames after the warm-up.
    pub frames: u32,
    pub warmup_frames: u32,
    pub warmup_s: f32,
    pub wall_ms: Option<Percentiles>,
    pub cpu_ms: Option<Percentiles>,
    /// `None` without the adapter's timestamp queries.
    pub gpu_ms: Option<Percentiles>,
    pub over_33ms: u32,
    pub over_100ms: u32,
    pub peak_rss_bytes: Option<u64>,
    /// The frame profiler's top scopes by self p50; `None` without a collector (feature
    /// `profiler` and `--profiler-dump`).
    pub scopes_top: Option<Vec<crate::profiler::report::ScopeTop>>,
    /// The same frames' allocations per frame, p50 and max; `None` without a collector or a
    /// counting allocator.
    pub allocs_per_frame: Option<crate::profiler::report::AllocsTop>,
    /// The budget scopes' totals (`profiler::budget`), every budget, feature or not.
    pub budget_overruns: Vec<crate::profiler::budget::Overrun>,
    /// The mirror sync's stages over the measured frames that ran one; `None` without
    /// streaming.
    pub streaming: Option<SyncPercentiles>,
    /// Device ready to the first world frame, in ms (schema 2); `None` when the run ended
    /// before its first world frame.
    pub load_ms: Option<f64>,
    /// The loading stages in order and the step time each took, in ms (schema 2).
    pub load_stages: Vec<(&'static str, f64)>,
    /// A tester benchmark's wait for the far field ahead of its flight (schema 3); `None`
    /// (`null`) for a run that waited for none.
    pub far_fill: Option<FarFill>,
    /// The live queue's in-view drain at the run's end; `None` without the live queue.
    pub queue: Option<QueueDrain>,
    /// `completed` or `aborted`; `failed` when the session ended on an error.
    pub ended: &'static str,
    /// How `--settled-start` ended: `settled`, `far unsettled` (`--settle-far` stopped waiting
    /// for a far field whose uploads stalled) or `failed`; `None` (`null`) without a settle.
    pub settle: Option<&'static str>,
    /// Offline path take readings (`--take DIR`, ADR-0120); `None` (`null`) without `--take`.
    pub take: Option<TakeLine>,
}

/// The fields of [`SyncSeries`], in order: the sync's wall on the stage clock (the seven stages'
/// sum), its seven stages in microseconds ([`SyncStats`]'s `*_us`), the slots it packed, the
/// chunk locks' wait (a part of `select_us` and `alloc_us`), `light_us`'s two parts, the
/// rescan set's inserts, the stage clock's reads, and the light counters ([`SyncStats`]'s
/// `light_*` counts: bricks scanned, those decoded, fresh emitting records, chunks and samples
/// written, evictions, refusals, the placement's search steps and the free ranges after), and
/// the staging belt's slices allocated, the chunks written, those the time budget deferred and
/// those still pending after the sync, and the light placement's churn counts (the chunks
/// written by what they were, the free samples and longest free range, the refusals with the
/// samples free, the samples the placed and the waiting wanted chunks would take), and the
/// change feed's entries the sync pulled and those it left unread (ADR-0106), and the pending
/// chunks still keyed to an older focus after it.
pub const SYNC_FIELDS: [&str; SYNC_N] = [
    "sync_us",
    "select_us",
    "size_us",
    "light_us",
    "copy_us",
    "alloc_us",
    "far_us",
    "packed_bricks",
    "lock_us",
    "light_place_us",
    "light_note_us",
    "rescan_inserts",
    "clock_reads",
    "light_bricks",
    "light_emitter_bricks",
    "light_fresh_records",
    "light_chunks_written",
    "light_samples",
    "light_evicted",
    "light_refused",
    "light_fit_steps",
    "light_victim_steps",
    "light_free_ranges",
    "belt_copies",
    "chunks",
    "time_deferred_chunks",
    "pending_chunks",
    "light_replaced",
    "light_rewritten",
    "light_first",
    "light_free_samples",
    "light_longest_free",
    "light_refused_free",
    "light_demand",
    "pulled_changes",
    "unread_changes",
];

/// Entries of [`SYNC_FIELDS`].
pub const SYNC_N: usize = 36;

/// The first of [`SYNC_FIELDS`]' light counters, and their short names on the `sync:` line.
const LIGHT_FIELDS: usize = 13;
const LIGHT_NAMES: [&str; 10] = [
    "bricks",
    "emitter bricks",
    "fresh records",
    "chunks written",
    "samples",
    "evicted",
    "refused",
    "fit steps",
    "victim steps",
    "free ranges",
];

/// One value per [`SYNC_FIELDS`] entry of a sync.
pub fn sync_values(s: &SyncStats) -> [f64; SYNC_N] {
    let stages = [
        s.select_us,
        s.size_us,
        s.light_us,
        s.copy_us,
        s.alloc_us,
        s.far_us,
    ];
    let mut v = [0.0; SYNC_N];
    v[0] = stages.iter().sum::<u64>() as f64;
    for (k, &x) in stages.iter().enumerate() {
        v[k + 1] = x as f64;
    }
    v[7] = s.packed_bricks as f64;
    v[8] = s.lock_us as f64;
    v[9] = s.light_place_us as f64;
    v[10] = s.light_note_us as f64;
    v[11] = s.rescan_inserts as f64;
    v[12] = s.clock_reads as f64;
    for (k, x) in [
        s.light_bricks,
        s.light_emitter_bricks,
        s.light_fresh_records,
        s.light_chunks_written,
        s.light_samples,
        s.light_evicted,
        s.light_refused,
        s.light_fit_steps,
        s.light_victim_steps,
        s.light_free_ranges,
    ]
    .into_iter()
    .enumerate()
    {
        v[LIGHT_FIELDS + k] = x as f64;
    }
    let tail = [
        s.belt_copies,
        s.chunks,
        s.time_deferred_chunks,
        s.pending_chunks,
        s.light_replaced,
        s.light_rewritten,
        s.light_first,
        s.light_free_samples,
        s.light_longest_free,
        s.light_refused_free,
        s.light_demand,
        s.pulled_changes,
        s.unread_changes,
    ];
    for (k, x) in tail.into_iter().enumerate() {
        v[LIGHT_FIELDS + LIGHT_NAMES.len() + k] = x as f64;
    }
    v
}

/// Nearest-rank percentiles of each [`SYNC_FIELDS`] series, over `frames` syncs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncPercentiles {
    pub frames: u32,
    pub fields: [Percentiles; SYNC_N],
}

impl SyncPercentiles {
    /// The percentiles of the field named `name` in [`SYNC_FIELDS`].
    pub fn get(&self, name: &str) -> Option<Percentiles> {
        SYNC_FIELDS
            .iter()
            .position(|&n| n == name)
            .map(|k| self.fields[k])
    }
}

/// The sync's stages, one [`Series`] per [`SYNC_FIELDS`] entry, a value per sync: the
/// per-second `sync:` line's, the `frames:` exit line's, the autopilot's and `run.json`'s.
/// Beside them, the values of the slowest sync pushed since the last clear (by `sync_us`, the
/// first pushed on a tie), kept past the ring.
#[derive(Clone, Debug)]
pub struct SyncSeries {
    series: [Series; SYNC_N],
    frames: u32,
    slowest: Option<[f64; SYNC_N]>,
}

impl Default for SyncSeries {
    fn default() -> Self {
        Self {
            series: std::array::from_fn(|_| Series::default()),
            frames: 0,
            slowest: None,
        }
    }
}

impl SyncSeries {
    /// Series of at most `n` syncs each, kept as a ring past that.
    pub fn with_capacity(n: usize) -> Self {
        Self {
            series: std::array::from_fn(|_| Series::with_capacity(n)),
            frames: 0,
            slowest: None,
        }
    }

    pub fn push(&mut self, s: &SyncStats) {
        let v = sync_values(s);
        for (series, x) in self.series.iter_mut().zip(v) {
            series.push(x);
        }
        if self.slowest.is_none_or(|w| v[0] > w[0]) {
            self.slowest = Some(v);
        }
        self.frames = self.frames.saturating_add(1);
    }

    /// The slowest sync's values, in [`SYNC_FIELDS`] order; `None` before the first.
    pub fn slowest(&self) -> Option<[f64; SYNC_N]> {
        self.slowest
    }

    /// Empties every series, keeping its buffer.
    pub fn clear(&mut self) {
        for s in &mut self.series {
            s.clear();
        }
        self.frames = 0;
        self.slowest = None;
    }

    /// The percentiles of each series; `None` before the first sync.
    pub fn percentiles(&self) -> Option<SyncPercentiles> {
        let mut fields = [Percentiles::default(); SYNC_N];
        for (f, s) in fields.iter_mut().zip(&self.series) {
            *f = Percentiles::of(&mut s.v.clone())?;
        }
        Some(SyncPercentiles {
            frames: self.frames,
            fields,
        })
    }

    /// `sync p50/p99 A/B us: select A/B, size A/B, ...; light place A/B, note A/B; packed
    /// bricks A/B; lock wait A/B; rescan inserts A/B; clock reads A/B; light counters p50/p99:
    /// bricks A/B, ...; belt copies A/B, chunks A/B, time deferred chunks A/B, pending chunks
    /// A/B, light replaced A/B, ...; slowest W us: select S, ...; light place P, note N; packed bricks B;
    /// lock wait L; rescan inserts R; light bricks C, ...` over the syncs held, `None` before
    /// the first. The slowest sync's part names one sync: its wall, its stages and its light
    /// counters.
    pub fn line(&self) -> Option<String> {
        let p = self.percentiles()?;
        let mut out = String::new();
        let f = p.fields;
        let _ = write!(
            out,
            "sync p50/p99 {:.0}/{:.0} us over {} syncs:",
            f[0].p50, f[0].p99, p.frames
        );
        for k in 1..7 {
            let name = SYNC_FIELDS[k].trim_end_matches("_us");
            let _ = write!(out, " {name} {:.0}/{:.0}", f[k].p50, f[k].p99);
            out.push(if k < 6 { ',' } else { ';' });
        }
        let _ = write!(
            out,
            " light place {:.0}/{:.0}, note {:.0}/{:.0}; packed bricks {:.0}/{:.0}; lock wait \
             {:.0}/{:.0}; rescan inserts {:.0}/{:.0}; clock reads {:.0}/{:.0}",
            f[9].p50,
            f[9].p99,
            f[10].p50,
            f[10].p99,
            f[7].p50,
            f[7].p99,
            f[8].p50,
            f[8].p99,
            f[11].p50,
            f[11].p99,
            f[12].p50,
            f[12].p99
        );
        out.push_str("; light counters p50/p99:");
        for (k, name) in LIGHT_NAMES.iter().enumerate() {
            let p = f[LIGHT_FIELDS + k];
            let sep = if k == 0 { "" } else { "," };
            let _ = write!(out, "{sep} {name} {:.0}/{:.0}", p.p50, p.p99);
        }
        out.push(';');
        for k in LIGHT_FIELDS + LIGHT_NAMES.len()..SYNC_N {
            let sep = if k + 1 < SYNC_N { "," } else { "" };
            let (name, p) = (SYNC_FIELDS[k].replace('_', " "), f[k]);
            let _ = write!(out, " {name} {:.0}/{:.0}{sep}", p.p50, p.p99);
        }
        if let Some(w) = self.slowest {
            let _ = write!(out, "; slowest {:.0} us:", w[0]);
            for k in 1..7 {
                let name = SYNC_FIELDS[k].trim_end_matches("_us");
                let _ = write!(out, " {name} {:.0}", w[k]);
                out.push(if k < 6 { ',' } else { ';' });
            }
            let _ = write!(
                out,
                " light place {:.0}, note {:.0}; packed bricks {:.0}; lock wait {:.0}; rescan \
                 inserts {:.0}; light",
                w[9], w[10], w[7], w[8], w[11]
            );
            for (k, name) in LIGHT_NAMES.iter().enumerate() {
                let sep = if k == 0 { "" } else { "," };
                let _ = write!(out, "{sep} {name} {:.0}", w[LIGHT_FIELDS + k]);
            }
        }
        Some(out)
    }
}

/// Appends `s` to `out` as a JSON string, quoted, with `"`, `\` and control characters
/// escaped.
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A JSON number for `v`: three decimals, `null` when not finite.
fn write_ms(out: &mut String, v: f64) {
    if v.is_finite() {
        let _ = write!(out, "{v:.3}");
    } else {
        out.push_str("null");
    }
}

fn write_percentiles(out: &mut String, p: Option<Percentiles>) {
    match p {
        None => out.push_str("null"),
        Some(p) => {
            out.push_str("{\"p50\": ");
            write_ms(out, p.p50);
            out.push_str(", \"p95\": ");
            write_ms(out, p.p95);
            out.push_str(", \"p99\": ");
            write_ms(out, p.p99);
            out.push_str(", \"max\": ");
            write_ms(out, p.max);
            out.push('}');
        }
    }
}

impl RunReport {
    /// The report as a JSON object, one field a line.
    pub fn to_json(&self) -> String {
        let mut o = String::new();
        let field = |o: &mut String, name: &str| {
            if o.len() > 2 {
                o.push_str(",\n");
            }
            o.push_str("  ");
            write_json_string(o, name);
            o.push_str(": ");
        };
        o.push_str("{\n");
        field(&mut o, "schema");
        let _ = write!(o, "{SCHEMA}");
        for (name, v) in [
            ("version", self.version),
            ("commit", self.commit),
            ("scene", self.scene),
            ("path", self.path),
            ("mode", self.mode),
        ] {
            field(&mut o, name);
            write_json_string(&mut o, v);
        }
        field(&mut o, "output");
        let _ = write!(o, "[{}, {}]", self.output[0], self.output[1]);
        field(&mut o, "internal");
        let _ = write!(o, "[{}, {}]", self.internal[0], self.internal[1]);
        field(&mut o, "internal_scale");
        write_json_string(&mut o, self.internal_scale);
        field(&mut o, "upscaler");
        write_json_string(&mut o, self.upscaler);
        field(&mut o, "lamp");
        write_json_string(&mut o, if self.lamp { "on" } else { "off" });
        field(&mut o, "ore_kinds");
        write_json_string(&mut o, self.ore_kinds);
        field(&mut o, "ore_shares");
        let _ = write!(o, "[{}, {}]", self.ore_shares[0], self.ore_shares[1]);
        field(&mut o, "adapter");
        match &self.adapter {
            None => o.push_str("null"),
            Some(a) => {
                o.push_str("{\"name\": ");
                write_json_string(&mut o, &a.name);
                let _ = write!(o, ", \"vendor\": {}, \"device\": {}", a.vendor, a.device);
                for (name, v) in [
                    ("device_type", &a.device_type),
                    ("driver", &a.driver),
                    ("driver_info", &a.driver_info),
                    ("backend", &a.backend),
                ] {
                    o.push_str(", ");
                    write_json_string(&mut o, name);
                    o.push_str(": ");
                    write_json_string(&mut o, v);
                }
                o.push('}');
            }
        }
        field(&mut o, "surface");
        match &self.surface {
            None => o.push_str("null"),
            Some(s) => {
                o.push_str("{\"format\": ");
                write_json_string(&mut o, &s.format);
                o.push_str(", \"color_space\": ");
                match &s.color_space {
                    None => o.push_str("null"),
                    Some(c) => write_json_string(&mut o, c),
                }
                o.push('}');
            }
        }
        field(&mut o, "path_s");
        write_ms(&mut o, f64::from(self.path_s));
        field(&mut o, "frames");
        let _ = write!(o, "{}", self.frames);
        field(&mut o, "warmup_frames");
        let _ = write!(o, "{}", self.warmup_frames);
        field(&mut o, "warmup_s");
        write_ms(&mut o, f64::from(self.warmup_s));
        for (name, p) in [
            ("wall_ms", self.wall_ms),
            ("cpu_ms", self.cpu_ms),
            ("gpu_ms", self.gpu_ms),
        ] {
            field(&mut o, name);
            write_percentiles(&mut o, p);
        }
        field(&mut o, "over_33ms");
        let _ = write!(o, "{}", self.over_33ms);
        field(&mut o, "over_100ms");
        let _ = write!(o, "{}", self.over_100ms);
        field(&mut o, "peak_rss_bytes");
        match self.peak_rss_bytes {
            Some(b) => {
                let _ = write!(o, "{b}");
            }
            None => o.push_str("null"),
        }
        field(&mut o, "scopes_top");
        crate::profiler::report::write_json(&mut o, self.scopes_top.as_deref());
        let allocs = self.allocs_per_frame;
        field(&mut o, "allocs_per_frame_p50");
        crate::profiler::report::write_count(&mut o, allocs.map(|a| a.p50));
        field(&mut o, "allocs_per_frame_max");
        crate::profiler::report::write_count(&mut o, allocs.map(|a| a.max));
        field(&mut o, "budget_overruns");
        crate::profiler::budget::write_json(&mut o, &self.budget_overruns);
        field(&mut o, "streaming");
        match &self.streaming {
            None => o.push_str("null"),
            Some(p) => {
                let _ = write!(o, "{{\"frames\": {}", p.frames);
                for (name, f) in SYNC_FIELDS.iter().zip(p.fields) {
                    o.push_str(", ");
                    write_json_string(&mut o, name);
                    o.push_str(": ");
                    write_percentiles(&mut o, Some(f));
                }
                o.push('}');
            }
        }
        field(&mut o, "load_ms");
        write_or_null(&mut o, self.load_ms, write_ms);
        field(&mut o, "load_stages");
        o.push('[');
        for (i, (name, ms)) in self.load_stages.iter().enumerate() {
            if i > 0 {
                o.push_str(", ");
            }
            o.push_str("{\"name\": ");
            write_json_string(&mut o, name);
            o.push_str(", \"ms\": ");
            write_ms(&mut o, *ms);
            o.push('}');
        }
        o.push(']');
        field(&mut o, "far_fill");
        write_or_null(&mut o, self.far_fill, |o, f| f.write_json(o));
        field(&mut o, "queue");
        write_or_null(&mut o, self.queue.as_ref(), |o, q| q.write_json(o));
        field(&mut o, "ended");
        write_json_string(&mut o, self.ended);
        field(&mut o, "settle");
        write_or_null(&mut o, self.settle, write_json_string);
        field(&mut o, "take");
        write_or_null(&mut o, self.take.as_ref(), |o, t| t.write_json(o));
        o.push_str("\n}\n");
        o
    }
}

/// A tester benchmark's wait for the far field (`Run::far_wait_step`): the flight and its
/// clock start when the wait ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarFill {
    /// The first world frame to the wait's end, in ms.
    pub ms: f64,
    /// The wait ended at [`crate::path::FAR_WAIT_MAX_S`] with the far field not whole.
    pub timed_out: bool,
    /// The mirror's far field bytes live at the wait's end: its quads, level tables and
    /// column tiles.
    pub bytes: u64,
}

impl FarFill {
    /// The wait as `{"ms": .., "timed_out": .., "bytes": ..}`.
    fn write_json(self, o: &mut String) {
        o.push_str("{\"ms\": ");
        write_ms(o, self.ms);
        let _ = write!(
            o,
            ", \"timed_out\": {}, \"bytes\": {}}}",
            self.timed_out, self.bytes
        );
    }
}

/// `v` written by `write`, or `null`.
fn write_or_null<T>(o: &mut String, v: Option<T>, write: impl FnOnce(&mut String, T)) {
    match v {
        Some(v) => write(o, v),
        None => o.push_str("null"),
    }
}

/// A series kept in a buffer allocated once: appended to until full, then a ring over its
/// newest values.
#[derive(Clone, Debug, Default)]
pub(crate) struct Series {
    v: Vec<f64>,
    next: usize,
}

impl Series {
    pub(crate) fn with_capacity(n: usize) -> Self {
        Self {
            v: Vec::with_capacity(n.max(1)),
            next: 0,
        }
    }

    pub(crate) fn push(&mut self, x: f64) {
        if self.v.len() < self.v.capacity() {
            self.v.push(x);
        } else {
            self.v[self.next] = x;
            self.next = (self.next + 1) % self.v.len();
        }
    }

    /// The values kept, in no order once the ring has wrapped.
    pub(crate) fn values(&self) -> &[f64] {
        &self.v
    }

    /// The values kept, newest first.
    pub(crate) fn newest_first(&self) -> impl Iterator<Item = f64> + '_ {
        let (wrapped, oldest) = self.v.split_at(self.next);
        wrapped.iter().rev().chain(oldest.iter().rev()).copied()
    }

    /// Empties the series, keeping its buffer.
    pub(crate) fn clear(&mut self) {
        self.v.clear();
        self.next = 0;
    }
}

/// The frame times of a path run, the warm-up apart.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    wall: Series,
    cpu: Series,
    gpu: Series,
    sync: SyncSeries,
    /// Every measured frame's count of hitches, including those the ring dropped.
    frames: u32,
    over_33: u32,
    over_100: u32,
    warmup_frames: u32,
    warmup_s: f32,
    /// Ms since the start at device ready, set by the run's init.
    pub device_ms: Option<f64>,
    /// Device ready to the first world frame, in ms.
    pub load_ms: Option<f64>,
    /// The loading stages and their step time, in ms.
    pub load_stages: Vec<(&'static str, f64)>,
    /// The wait for the far field, once it ended ([`RunReport::far_fill`]).
    pub far_fill: Option<FarFill>,
}

impl Recorder {
    /// A recorder sized for a path of `path_s` seconds at [`SIZED_FPS`].
    pub fn for_path(path_s: f32) -> Self {
        let n = ((path_s.max(1.0) + 1.0) * SIZED_FPS) as usize;
        Self {
            wall: Series::with_capacity(n),
            cpu: Series::with_capacity(n),
            gpu: Series::with_capacity(n),
            sync: SyncSeries::with_capacity(n),
            ..Self::default()
        }
    }

    /// Records a frame that ended `clock_s` seconds into the run: its wall time since the frame
    /// before, its render-thread CPU time and, when a timer read one, its GPU time. A frame
    /// whose clock is inside [`WARMUP_S`] counts toward the warm-up only.
    pub fn push(&mut self, clock_s: f32, wall_ms: f64, cpu_ms: f64, gpu_ms: Option<f64>) {
        if clock_s < WARMUP_S {
            self.warmup_frames += 1;
            self.warmup_s = clock_s;
            return;
        }
        self.frames += 1;
        self.wall.push(wall_ms);
        self.cpu.push(cpu_ms);
        if let Some(g) = gpu_ms {
            self.gpu.push(g);
        }
        self.over_33 += u32::from(wall_ms > OVER_33_MS);
        self.over_100 += u32::from(wall_ms > OVER_100_MS);
    }

    /// Records the mirror sync of a frame that ended `clock_s` seconds into the run, outside
    /// the warm-up ([`Recorder::push`]'s rule).
    pub fn push_sync(&mut self, clock_s: f32, s: &SyncStats) {
        if clock_s >= WARMUP_S {
            self.sync.push(s);
        }
    }

    /// Fills `r`'s frame fields from the recorded frames.
    pub fn fill(&self, r: &mut RunReport) {
        r.frames = self.frames;
        r.warmup_frames = self.warmup_frames;
        r.warmup_s = self.warmup_s;
        r.wall_ms = Percentiles::of(&mut self.wall.v.clone());
        r.cpu_ms = Percentiles::of(&mut self.cpu.v.clone());
        r.gpu_ms = Percentiles::of(&mut self.gpu.v.clone());
        r.over_33ms = self.over_33;
        r.over_100ms = self.over_100;
        r.streaming = self.sync.percentiles();
        r.load_ms = self.load_ms;
        r.load_stages.clone_from(&self.load_stages);
        r.far_fill = self.far_fill;
    }
}

/// A minimal JSON reader: enough for `run.json` and `system.json` (objects, arrays, strings
/// with the escapes [`write_json_string`] writes plus `\uXXXX`, numbers, `true`, `false`,
/// `null`).
pub mod json {
    /// A parsed JSON value; an object keeps its fields in order.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Num(f64),
        Str(String),
        Arr(Vec<Value>),
        Obj(Vec<(String, Value)>),
    }

    impl Value {
        /// Field `key` of an object.
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Obj(f) => f.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn as_f64(&self) -> Option<f64> {
            match self {
                Value::Num(n) => Some(*n),
                _ => None,
            }
        }

        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::Str(s) => Some(s),
                _ => None,
            }
        }

        pub fn as_array(&self) -> Option<&[Value]> {
            match self {
                Value::Arr(a) => Some(a),
                _ => None,
            }
        }
    }

    /// Parses one JSON value filling all of `s` but whitespace.
    pub fn parse(s: &str) -> Result<Value, String> {
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        let v = p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(v)
    }

    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl Parser<'_> {
        fn ws(&mut self) {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }

        fn peek(&mut self) -> Option<u8> {
            self.ws();
            self.b.get(self.i).copied()
        }

        fn expect(&mut self, c: u8) -> Result<(), String> {
            if self.peek() == Some(c) {
                self.i += 1;
                Ok(())
            } else {
                Err(format!("expected {:?} at {}", c as char, self.i))
            }
        }

        fn word(&mut self, w: &str, v: Value) -> Result<Value, String> {
            if self.b[self.i..].starts_with(w.as_bytes()) {
                self.i += w.len();
                Ok(v)
            } else {
                Err(format!("bad literal at {}", self.i))
            }
        }

        fn value(&mut self) -> Result<Value, String> {
            match self.peek() {
                Some(b'{') => {
                    self.i += 1;
                    let mut fields = Vec::new();
                    if self.peek() == Some(b'}') {
                        self.i += 1;
                        return Ok(Value::Obj(fields));
                    }
                    loop {
                        let k = self.string()?;
                        self.expect(b':')?;
                        fields.push((k, self.value()?));
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(Value::Obj(fields));
                            }
                            _ => return Err(format!("expected , or }} at {}", self.i)),
                        }
                    }
                }
                Some(b'[') => {
                    self.i += 1;
                    let mut items = Vec::new();
                    if self.peek() == Some(b']') {
                        self.i += 1;
                        return Ok(Value::Arr(items));
                    }
                    loop {
                        items.push(self.value()?);
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                return Ok(Value::Arr(items));
                            }
                            _ => return Err(format!("expected , or ] at {}", self.i)),
                        }
                    }
                }
                Some(b'"') => Ok(Value::Str(self.string()?)),
                Some(b't') => self.word("true", Value::Bool(true)),
                Some(b'f') => self.word("false", Value::Bool(false)),
                Some(b'n') => self.word("null", Value::Null),
                Some(c) if c == b'-' || c.is_ascii_digit() => {
                    let from = self.i;
                    while self.i < self.b.len()
                        && matches!(
                            self.b[self.i],
                            b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                        )
                    {
                        self.i += 1;
                    }
                    let text =
                        std::str::from_utf8(&self.b[from..self.i]).map_err(|e| e.to_string())?;
                    text.parse()
                        .map(Value::Num)
                        .map_err(|e| format!("number {text:?}: {e}"))
                }
                _ => Err(format!("unexpected byte at {}", self.i)),
            }
        }

        fn string(&mut self) -> Result<String, String> {
            self.expect(b'"')?;
            let mut out: Vec<u8> = Vec::new();
            loop {
                let Some(&c) = self.b.get(self.i) else {
                    return Err("unterminated string".to_owned());
                };
                self.i += 1;
                match c {
                    b'"' => break,
                    b'\\' => {
                        let Some(&e) = self.b.get(self.i) else {
                            return Err("unterminated escape".to_owned());
                        };
                        self.i += 1;
                        match e {
                            b'"' => out.push(b'"'),
                            b'\\' => out.push(b'\\'),
                            b'/' => out.push(b'/'),
                            b'n' => out.push(b'\n'),
                            b'r' => out.push(b'\r'),
                            b't' => out.push(b'\t'),
                            b'b' => out.push(8),
                            b'f' => out.push(12),
                            b'u' => {
                                let hex = self
                                    .b
                                    .get(self.i..self.i + 4)
                                    .and_then(|h| std::str::from_utf8(h).ok())
                                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                                    .ok_or("bad \\u escape")?;
                                self.i += 4;
                                let ch = char::from_u32(hex).unwrap_or('\u{fffd}');
                                let mut buf = [0; 4];
                                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                            _ => return Err(format!("bad escape at {}", self.i)),
                        }
                    }
                    c => out.push(c),
                }
            }
            String::from_utf8(out).map_err(|e| e.to_string())
        }
    }
}

/// The wall clock now: the fly-through's one clock read, for its printed timings (startup,
/// edits, frames) and its examples'. The engine crates it drives read no clock.
#[allow(
    clippy::disallowed_methods,
    reason = "the fly-through times startup, edits and frames for its printed readings"
)]
pub fn now() -> std::time::Instant {
    std::time::Instant::now()
}

/// The `p`-th percentile (0 to 100) of `v` by [`nearest_rank`]; `NaN` when empty. Sorts `v`.
pub fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    nearest_rank(v, p)
}

#[cfg(test)]
mod tests;
