//! The stats HUD's state structs, run-time series and formatting helpers.

use crate::hud::{self, Cadence, FrameStats, HudStats, WorldSample};
use crate::now;
use crate::percentile;
use crate::report::{Series, SyncSeries};
use svet_render::{SyncStats, hud::HudColor, settings::NormalMode};

/// Frames the readings (`Enter`) average over.
pub(crate) const SAMPLES: usize = 30;

/// The stats HUD's glyph scale: an 8 x 8 glyph covers 16 x 16 pixels.
pub(crate) const HUD_SCALE: u32 = 2;

/// Visible frames between two samples of the world's counts; see [`Cadence`]. One sample per
/// frame-time window, because one `World::stats` call on the streamed cave at full residency
/// costs more than the 1 ms streaming line (measured by the ignored test
/// `world_stats_call_on_the_streamed_world_at_full_residency`), so its frame reaches at most
/// the window's max and not its p99.
pub(crate) const HUD_STATS_EVERY: u32 = 240;

/// While the exposure moves by more than 0.01 EV per half second, prints the exposure row every
/// half second: `last` is when it was last checked (ms since the start) and its EV.
pub(crate) fn print_moving_exposure(
    last: &mut Option<(f64, f32)>,
    modes: &hud::Modes,
    readout: Option<svet_render::exposure::ExposureReadout>,
    now_ms: f64,
) {
    let Some(r) = readout else { return };
    let ev = r.exposure.log2();
    match *last {
        Some((at, _)) if now_ms - at < 500.0 => {}
        Some((_, was)) => {
            if (ev - was).abs() > 0.01 {
                println!("{}", modes.exposure_row());
            }
            *last = Some((now_ms, ev));
        }
        None => *last = Some((now_ms, ev)),
    }
}

#[derive(Default)]
pub(crate) struct Samples {
    pub(crate) cpu_ms: Vec<f64>,
    /// The frame's GPU time: the sum of its passes.
    pub(crate) gpu_ms: Vec<f64>,
    /// Each pass's GPU time, `FRAME_PASSES` in order.
    pub(crate) pass_ms: Vec<Vec<f64>>,
    /// The HUD pass's GPU time, on frames that draw it.
    pub(crate) hud_ms: Vec<f64>,
}

/// Every frame's wall time since the frame before, its render-thread CPU, its `update + poll + sync` (the sync alone without
/// streaming) and, on frames the march timer is on, the march's GPU time: the `frames:` line
/// printed at exit. Each series keeps the newest [`RUN_SERIES_FRAMES`] values in a buffer
/// allocated once (`report::Series`); the counts are of the whole run.
pub(crate) struct RunTimes {
    /// The wall time between frame starts, from the second frame on.
    pub(crate) wall_ms: Series,
    pub(crate) cpu_ms: Series,
    pub(crate) stream_ms: Series,
    /// The streamer's `poll` alone (the finished chunks moved into the world), per streaming
    /// frame: a part of `stream_ms`.
    pub(crate) poll_ms: Series,
    pub(crate) gpu_ms: Series,
    /// Frames pushed, and of them those with a GPU time, over the whole run.
    pub(crate) frames: u64,
    pub(crate) gpu_frames: u64,
    /// Reads on the frame path that waited on the GPU over the run: the pass timers' and the
    /// store's counters'; `None` without the GPU's passes.
    pub(crate) blocking_reads: Option<u64>,
    /// The mirror sync's stages per streaming frame.
    pub(crate) sync: SyncSeries,
    /// Unconditional zero-alloc render-thread CPU stage timings for the frame in progress
    /// (Plan 0186).
    pub(crate) cpu_stages: svet_runtime::profiler::CpuStages,
    /// Each frame's stages, for the `slow frame:` block at exit.
    #[cfg(feature = "flight-trace")]
    pub(crate) slow: crate::run::slow_frames::SlowFrames,
}

/// The frames each of [`RunTimes`]' series keeps: about 18 minutes at 60 frames a second, 512
/// KiB a series.
pub(crate) const RUN_SERIES_FRAMES: usize = 1 << 16;

impl Default for RunTimes {
    fn default() -> Self {
        let series = || Series::with_capacity(RUN_SERIES_FRAMES);
        Self {
            wall_ms: series(),
            cpu_ms: series(),
            stream_ms: series(),
            poll_ms: series(),
            gpu_ms: series(),
            frames: 0,
            gpu_frames: 0,
            blocking_reads: None,
            sync: SyncSeries::with_capacity(RUN_SERIES_FRAMES),
            cpu_stages: svet_runtime::profiler::CpuStages::default(),
            #[cfg(feature = "flight-trace")]
            slow: crate::run::slow_frames::SlowFrames::default(),
        }
    }
}

impl RunTimes {
    pub(crate) fn push(&mut self, cpu_ms: f64, stream_ms: Option<f64>, gpu_ms: Option<f64>) {
        self.frames += 1;
        self.cpu_ms.push(cpu_ms);
        if let Some(s) = stream_ms {
            self.stream_ms.push(s);
        }
        if let Some(g) = gpu_ms {
            self.gpu_ms.push(g);
            self.gpu_frames += 1;
        }
    }

    /// p50, p99 and max of each series, `None` before the first frame.
    pub(crate) fn line(&self) -> Option<String> {
        if self.frames == 0 {
            return None;
        }
        let stats = |v: &Series| {
            let mut v = v.values().to_vec();
            format!(
                "p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms",
                percentile(&mut v, 50.0),
                percentile(&mut v, 99.0),
                percentile(&mut v, 100.0)
            )
        };
        let gpu = if self.gpu_frames == 0 {
            "n/a (timer off)".to_owned()
        } else {
            format!(
                "{} over {} timed frames",
                stats(&self.gpu_ms),
                self.gpu_frames
            )
        };
        let wall = if self.wall_ms.values().is_empty() {
            "n/a".to_owned()
        } else {
            stats(&self.wall_ms)
        };
        let blocking = self
            .blocking_reads
            .map_or_else(|| "n/a".to_owned(), |n| n.to_string());
        let sync = self
            .sync
            .line()
            .map_or_else(String::new, |l| format!("; {l}"));
        let poll = if self.poll_ms.values().is_empty() {
            String::new()
        } else {
            format!(" (poll {})", stats(&self.poll_ms))
        };
        Some(format!(
            "frames: {} frames; wall {wall}; frame CPU {}; update + poll + sync {}{poll}; march GPU {gpu}; blocking reads {blocking}{sync}",
            self.frames,
            stats(&self.cpu_ms),
            stats(&self.stream_ms)
        ))
    }
}

/// The stats HUD's state. The frame-time ring and the last sync and edit are kept on every
/// frame; the world's counts are sampled at the cadence, and the rows formatted, only while
/// the HUD is shown.
pub(crate) struct Hud {
    pub(crate) visible: bool,
    pub(crate) frames: FrameStats,
    pub(crate) cadence: Cadence,
    pub(crate) world: WorldSample,
    /// The process's RSS, read with the world sample: reading `/proc/self/statm` costs a
    /// tenth of a millisecond or more in this process, too much for every frame.
    pub(crate) rss_bytes: Option<u64>,
    /// The last mirror sync and its render-thread time in milliseconds.
    pub(crate) sync: (SyncStats, f64),
    /// The rows' values, refreshed in place on every shown frame. Its `last_edit` is the only
    /// copy of the last edit, so a frame clones nothing.
    pub(crate) stats: HudStats,
    /// Last frame's pass readings, shown on the next frame's rows: the frame's total and
    /// each pass's, `FRAME_PASSES` in order.
    pub(crate) march_ms: Option<f32>,
    pub(crate) pass_ms: Option<Vec<f64>>,
    pub(crate) hud_ms: Option<f32>,
    pub(crate) cpu_ms: f32,
    /// The probe volume's live probes at the last world sample, with the lamp's bounce on.
    pub(crate) live_probes: Option<u32>,
    /// The store's counts at the last sample.
    pub(crate) store: Option<svet_render::bake::StoreStats>,
    /// The last frame's steps view, read back while that view and the HUD are on.
    pub(crate) steps: Option<hud::StepsSample>,
    /// The exposure state as last read back (`Frame::exposure_readout`), a few frames late.
    pub(crate) exposure: Option<svet_render::exposure::ExposureReadout>,
    pub(crate) format_us: u32,
    pub(crate) page_bytes: u64,
    /// Reused buffers: the rows' text, their colours, the strip's samples and the banner's
    /// rows.
    pub(crate) text: String,
    pub(crate) colors: Vec<HudColor>,
    pub(crate) strip: Vec<f32>,
    pub(crate) banner: String,
    /// Reused buffers: the open menu placed in the window (its rows from `text` and
    /// `colors`, moved to the panel, the readout on the top row) and the readout's words.
    pub(crate) overlay: String,
    pub(crate) overlay_colors: Vec<HudColor>,
    pub(crate) readout: String,
    /// Reused buffers: the spans and the icons' tiles laid over the belt's or the chooser's
    /// rows.
    pub(crate) paint: crate::entities::belt::Paint,
    /// The far normal's words and the live queue's order and withdrawal in words, remade
    /// only when what they name changes.
    pub(crate) far_normal_words: Cached<(NormalMode, [f32; 2])>,
    pub(crate) queue_words: Cached<(svet_render::bake::QueueOrder, bool)>,
    /// The whole run's frame times, shown or not.
    pub(crate) run: RunTimes,
    /// The profiler's frozen ring while `profiler freeze` holds it, and the ticker's pick.
    pub(crate) frozen: Option<crate::profiler::freeze::Frozen>,
    pub(crate) pick: Option<usize>,
    /// The overlay shows the profiler's page (`profiler page`) in place of the stats' rows;
    /// it shows while frozen too.
    pub(crate) profiler_page: bool,
    /// The profiler freezes on the next frame over the frame's line (`profiler freeze`).
    pub(crate) armed: bool,
    /// Optional custom auto-freeze threshold in ms set by an editor (`ArmOverMs`, ADR-0126).
    pub(crate) profiler_arm_threshold_ms: Option<f32>,
    /// Wake/click transition frames ignored after `ArmOverMs` so idle wake never false-triggers.
    pub(crate) profiler_arm_warmup: u8,
    /// Pre-allocated 240-frame clock and GPU-pass ring for non-puffin builds (ADR-0126).
    pub(crate) profiler_ring: crate::profiler::ClockRing,
    /// Whether `Profiler` capture (`Record` or `Arm`) is actively recording thumbnails and poses
    /// (`false` while idle or frozen so idle frames run `0` thumbnail blits, Plan 0193 Phase 2).
    pub(crate) profiler_capturing: bool,
    /// Whether an embedding editor currently requests per-pass GPU timings (Plan 0218 Phase 3).
    pub(crate) want_pass_timings: bool,
    /// Lazy `3,600`-frame `FramePose` ring populated strictly while capturing (Plan 0193 Phase 2).
    pub(crate) pose_ring: svet_runtime::profiler::FramePoseRing,
    /// Lazy `480`-frame `320x180` RGBA8 thumbnail ring populated strictly while capturing
    /// (`<= 105.5 MiB`, freed on `Clear`, Plan 0193 Phase 2).
    pub(crate) thumb_ring: svet_runtime::profiler::ThumbnailRing,
    /// Optional profiles directory override for tests (defaults to `--profiler-dump` or `live/profiles`).
    pub(crate) profiles_root: Option<std::path::PathBuf>,
    /// The page's model and the shown frames since it last read the live ring.
    pub(crate) page: hud::profiler_page::Page,
    pub(crate) page_age: u32,
    /// The corner meter, never stepped in a headless run.
    pub(crate) meter: hud::fps_meter::CornerMeter,
    /// The default screen's state: the page `F2` shows, the glance row, the badge's count.
    pub(crate) window: hud::notice::Window,
}

/// The shown frames between two reads of the live ring by the profiler page: a quarter of a
/// second at 60 fps.
pub(crate) const PAGE_EVERY: u32 = 15;

/// The start banner's row naming the menu's keys, shown for `hud::BANNER_MS` outside
/// `--tester`.
pub(crate) const KEYS_BANNER: &str = "Tab menu, F1 keys";

/// What the overlay draws this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// The stats HUD's rows and strip.
    Stats,
    /// The menu's page alone.
    Menu,
    /// The banner alone (under `--tester`, the path's row and its help panel).
    Banner,
}

impl Overlay {
    /// The overlay for a run under `--tester` or not, with the menu open or closed and the
    /// stats HUD shown or hidden: the menu over everything outside `--tester` (which has
    /// none), else the stats or the banner.
    pub(crate) fn of(tester: bool, menu_open: bool, stats: bool) -> Self {
        match (tester, menu_open, stats) {
            (false, true, _) => Self::Menu,
            (_, _, true) => Self::Stats,
            _ => Self::Banner,
        }
    }
}

/// A string kept with the key it was made from, remade only when the key changes: a row's
/// words that change on a key press, not every frame.
#[derive(Debug, Default)]
pub(crate) struct Cached<K> {
    pub(crate) key: Option<K>,
    pub(crate) text: String,
}

impl<K: PartialEq + Copy> Cached<K> {
    /// The text for `key`, made by `make` when the key differs from the last one's.
    pub(crate) fn get(&mut self, key: K, make: impl FnOnce() -> String) -> &str {
        if self.key != Some(key) {
            self.text = make();
            self.key = Some(key);
        }
        &self.text
    }
}

impl Hud {
    pub(crate) fn new(visible: bool) -> Self {
        Self {
            visible,
            frames: FrameStats::new(),
            cadence: Cadence::new(HUD_STATS_EVERY),
            world: WorldSample::default(),
            rss_bytes: None,
            sync: (SyncStats::default(), 0.0),
            stats: HudStats::default(),
            march_ms: None,
            pass_ms: None,
            hud_ms: None,
            cpu_ms: 0.0,
            live_probes: None,
            store: None,
            steps: None,
            exposure: None,
            format_us: 0,
            page_bytes: hud::page_bytes(),
            text: String::new(),
            colors: Vec::new(),
            strip: Vec::with_capacity(hud::RING),
            banner: String::new(),
            overlay: String::new(),
            overlay_colors: Vec::new(),
            paint: Default::default(),
            readout: String::new(),
            far_normal_words: Cached::default(),
            queue_words: Cached::default(),
            run: RunTimes::default(),
            frozen: None,
            pick: None,
            profiler_page: false,
            armed: false,
            profiler_arm_threshold_ms: None,
            profiler_arm_warmup: 0,
            profiler_ring: crate::profiler::ClockRing::new(),
            profiler_capturing: false,
            want_pass_timings: false,
            pose_ring: svet_runtime::profiler::FramePoseRing::new(),
            thumb_ring: svet_runtime::profiler::ThumbnailRing::new(),
            profiles_root: None,
            page: hud::profiler_page::Page::default(),
            page_age: PAGE_EVERY,
            meter: Default::default(),
            window: Default::default(),
        }
    }

    pub(crate) fn with_want_pass_timings(mut self, want: bool) -> Self {
        self.want_pass_timings = want;
        self
    }

    /// Formats the page `window.page` of `stats` into the reused row and colour buffers,
    /// timing it: on `perf` the profiler's page while it shows (or while frozen), and the
    /// ticker's bars into the reused strip, which the other pages leave empty. Live, the page
    /// reads the ring's last frames every [`PAGE_EVERY`] shown frames; frozen, the picked
    /// frame every time.
    pub(crate) fn format_rows(&mut self) {
        let t = now();
        let perf = self.window.page == hud::pages::Page::Perf;
        let profiler = perf && (self.frozen.is_some() || self.profiler_page);
        if let Some(f) = self.frozen.as_ref().filter(|_| perf) {
            f.read_page(&mut self.page);
            self.page_age = PAGE_EVERY;
        } else if profiler {
            if self.page_age >= PAGE_EVERY {
                let shown = if self.armed {
                    hud::profiler_page::Shown::Armed
                } else {
                    hud::profiler_page::Shown::Live
                };
                crate::profiler::read_live(&mut self.page, shown);
                self.page_age = 0;
            }
            self.page_age += 1;
        }
        let page = profiler.then_some(&self.page);
        let (text, colors) = (&mut self.text, &mut self.colors);
        hud::pages::write(self.window.page, &self.stats, page, text, colors);
        self.format_us = ((now() - t).as_secs_f64() * 1e6) as u32;
        if perf {
            self.pick = hud::write_ticker(
                &self.frames,
                self.frozen.as_ref(),
                self.profiler_page,
                &mut self.strip,
            );
        } else {
            self.strip.clear();
            self.pick = None;
        }
    }
}

/// The mirror's far field bytes live: its quads (8 B each), level tables and column tiles.
pub(crate) fn far_live_bytes(f: &svet_render::FarStats) -> u64 {
    f.pool_quads[0] * 8 + f.table_bytes + f.column_bytes
}
