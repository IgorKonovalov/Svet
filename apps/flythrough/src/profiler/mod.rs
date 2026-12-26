//! The frame profiler (ADR-0077): the engine and the fly-through mark their work with the
//! `profiling` facade's scopes, which compile to nothing unless the `profiler` feature turns
//! puffin on as the collector. Under the feature a [`Collector`] keeps the last [`RING`] frames
//! puffin closed, as [`FrameRecord`]s, and `--profiler-dump DIR` writes them at exit as a
//! Chrome trace ([`chrome`], `DIR/trace.json`, which Perfetto opens) and as the engine view's
//! text tree ([`tree`], `DIR/tree.txt`); `run.json`'s `scopes_top` ([`report`]) reads the same
//! frames. The frame timer's pass durations and the bake's GPU time join each frame as the
//! `gpu` and `gpu bake` lanes ([`gpu`]). A budget scope ([`budget`]) counts its overruns in
//! every build and, with a collector, marks the trace with each ([`Mark`]). Under the feature
//! the fly-through counts each frame's allocations ([`alloc`]), filed on the frame record and
//! written as the trace's `allocs` counter. Under the feature a session always collects, so
//! the HUD can freeze the last frames and read one ([`freeze`]). Every name a view shows has a
//! row in [`names`]; the frame loop's counters ([`counters`]) ride each frame beside its scopes.
//! The trace leaves wgpu's own scopes out unless `--profiler-dump-wgpu` asks for them, and
//! folds a run of one scope's calls into one event unless `--profiler-dump-all` asks for every
//! call ([`chrome::trace_with`]). The `profiler-tracy` feature sends the same scopes to Tracy
//! instead ([`tracy`]), with the GPU lanes, a frame-time plot and the settings' changes.
//!
//! The data types and the writer compile in every build, so the exporter is testable on frames
//! built by hand; only the collector needs the feature.

pub mod alloc;
pub mod budget;
pub mod chrome;
pub mod counters;
pub mod freeze;
pub mod gpu;
pub mod names;
pub mod report;
pub mod snapshot;
pub mod tracy;
pub mod tree;

pub use snapshot::{ClockRing, ClockSample, dump_to_snapshot};

use std::path::{Path, PathBuf};

/// Whether this build collects scopes: the `profiler` feature.
pub const BUILT: bool = cfg!(feature = "profiler");

/// The frames a dump holds: the HUD's ring, so the two views cover the same frames.
pub const RING: usize = crate::hud::RING;

/// What `--profiler-dump` refuses with in a build without the feature.
pub const NOT_BUILT: &str = "profiler: built without the feature";

/// Where a scope came from, the Chrome trace's `cat`: the engine's crates, wgpu's, or the
/// fly-through's own; or a GPU span ([`gpu`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Engine,
    Wgpu,
    App,
    Gpu,
}

impl Category {
    /// The category of a scope declared in the source file `file`.
    pub fn of_file(file: &str) -> Self {
        if file.contains("wgpu") {
            Self::Wgpu
        } else if file.contains("svet-") || file.contains("svet_") {
            Self::Engine
        } else {
            Self::App
        }
    }

    /// The name the trace writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Engine => "engine",
            Self::Wgpu => "wgpu",
            Self::App => "app",
            Self::Gpu => "gpu",
        }
    }
}

/// One closed scope on one thread.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopeRecord {
    /// The thread's index in [`Dump::threads`].
    pub tid: u32,
    pub name: std::sync::Arc<str>,
    pub cat: Category,
    pub start_ns: i64,
    pub end_ns: i64,
    /// 0 for a thread's outermost scope.
    pub depth: u32,
}

/// One frame's closed scopes, every thread's, in stream order (a parent before its children).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRecord {
    /// The collector's frame counter (puffin's), from 0 at the collector's start.
    pub index: u64,
    pub start_ns: i64,
    pub end_ns: i64,
    pub scopes: Vec<ScopeRecord>,
    /// The frame timer's pass durations, `FRAME_PASSES` order, where a set read later was
    /// this frame's ([`gpu::hand_over`]).
    pub gpu_ms: Option<[f64; gpu::PASSES]>,
    /// The GPU time of the bake submits the live queue's step read back in this frame.
    pub bake_gpu_ms: Option<f64>,
    /// The frame's allocations, every thread's ([`alloc`]); `None` without a counter.
    pub allocs: Option<alloc::Allocs>,
    /// The counters filed for this frame ([`counters`]), in the order first filed.
    pub counters: Vec<counters::Counter>,
}

/// A budget scope's overrun ([`budget`]), the trace's instant event `over: <scope>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The thread's index in [`Dump::threads`].
    pub tid: u32,
    /// The budget's scope name.
    pub scope: &'static str,
    /// When the scope closed, on puffin's clock.
    pub at_ns: i64,
    pub ms: f64,
    pub line_ms: f64,
}

/// What `--profiler-dump` writes: the last frames, oldest first, the threads' names by index,
/// and the budget scopes' overruns in those frames, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dump {
    pub frames: Vec<FrameRecord>,
    pub threads: Vec<String>,
    pub marks: Vec<Mark>,
}

/// Name prefixes of the scopes [`Dump::engine_view`] folds into their callers, beside every
/// scope of [`Category::Wgpu`]: wgpu's own scopes, which light up with the collector.
pub const FOLD: [&str; 2] = ["wgpu_core::", "wgpu_hal::"];

/// What `--profiler-dump`'s trace keeps ([`Dump::write`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// `--profiler-dump-wgpu`: wgpu's own scopes.
    pub wgpu: bool,
    /// `--profiler-dump-all`: every call its own event, no run folded.
    pub all: bool,
}

impl Export {
    /// Every scope and every call: the dump as the collector read it.
    pub const EVERY: Self = Self {
        wgpu: true,
        all: true,
    };
}

impl ScopeRecord {
    /// Whether [`Dump::engine_view`] folds this scope: wgpu's (by its source file) or named
    /// under a [`FOLD`] prefix.
    pub fn folds(&self) -> bool {
        self.cat == Category::Wgpu || FOLD.iter().any(|p| self.name.starts_with(p))
    }
}

impl Dump {
    /// The dump as the tree and the HUD read it: every frame's scopes less those that
    /// [`ScopeRecord::folds`], whose time stays in the engine scope that called them (its
    /// total holds it, so with them gone its self time does). A kept scope under folded ones
    /// moves up by their count. The GPU sets become the lanes' scopes ([`gpu::into_lanes`]),
    /// after the CPU threads. The Chrome trace writes the dump itself, every scope.
    pub fn engine_view(&self) -> Self {
        gpu::into_lanes(self.folded())
    }

    /// The dump less the scopes that [`ScopeRecord::folds`], each kept scope moved up by the
    /// folded ones above it; the GPU sets stay sets.
    pub fn folded(&self) -> Self {
        let frames = self
            .frames
            .iter()
            .map(|f| {
                // The depths of the folded scopes on the path to the scope read; a thread's
                // scopes follow each other in pre-order, so each thread starts at depth 0 and
                // clears the path.
                let mut folded: Vec<u32> = Vec::new();
                let mut scopes = Vec::with_capacity(f.scopes.len());
                for s in &f.scopes {
                    while folded.last().is_some_and(|&d| d >= s.depth) {
                        folded.pop();
                    }
                    if s.folds() {
                        folded.push(s.depth);
                    } else {
                        scopes.push(ScopeRecord {
                            depth: s.depth - folded.len() as u32,
                            ..s.clone()
                        });
                    }
                }
                FrameRecord {
                    index: f.index,
                    start_ns: f.start_ns,
                    end_ns: f.end_ns,
                    scopes,
                    gpu_ms: f.gpu_ms,
                    bake_gpu_ms: f.bake_gpu_ms,
                    allocs: f.allocs,
                    counters: f.counters.clone(),
                }
            })
            .collect();
        Self {
            frames,
            threads: self.threads.clone(),
            marks: self.marks.clone(),
        }
    }

    /// Writes `dir/trace.json` and `dir/tree.txt` (the engine view's [`tree::Aggregate`]),
    /// creating `dir`, and gives the trace's path. The trace holds every scope with
    /// `export.wgpu` set, else the [`Dump::folded`] ones: wgpu's own scopes are nearly every
    /// event of a frame and make a streamed run's trace hundreds of MB. It folds each frame's
    /// runs ([`chrome::trace_with`]) unless `export.all` is set: one scope called about 1200
    /// times a frame under one parent made a streamed run's trace 52 MB.
    pub fn write(&self, dir: &Path, export: Export) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("trace.json");
        let pid = std::process::id();
        let fold = !export.all;
        let trace = if export.wgpu {
            chrome::trace_with(self, pid, fold)
        } else {
            chrome::trace_with(&self.folded(), pid, fold)
        };
        std::fs::write(&path, trace)?;
        let tree = tree::Aggregate::of(&self.engine_view());
        std::fs::write(dir.join("tree.txt"), tree.text())?;
        Ok(path)
    }
}

/// `scoped!("name", expr)`: `expr` inside a `profiling::scope!` of that name, which compiles to
/// `expr` alone without a collector. A macro, not a function, so each site keeps its own scope.
macro_rules! scoped {
    ($name:literal, $e:expr) => {{
        profiling::scope!($name);
        $e
    }};
}
pub(crate) use scoped;

/// `--profiler-dump DIR`'s row: refused in a build without the feature, so a script asking for
/// a dump fails loudly (exit 2) instead of finding none.
pub(crate) fn dump_flag() -> crate::cli::table::Flag<crate::cli::flags::Parsing> {
    crate::cli::table::Flag::value(
        &["--profiler-dump"],
        "DIR",
        "write the frame profiler's last frames to DIR/trace.json and DIR/tree.txt at exit (feature `profiler`)",
        |p: &mut crate::cli::flags::Parsing, v| {
            if !BUILT {
                return Err(NOT_BUILT.to_owned());
            }
            p.args.profiler_dump = Some(v.text.into());
            Ok(())
        },
    )
}

/// The profiler's flag rows, in `--help`'s order.
pub(crate) fn flags() -> [crate::cli::table::Flag<crate::cli::flags::Parsing>; 5] {
    [
        dump_flag(),
        dump_wgpu_flag(),
        dump_all_flag(),
        freeze_flag(),
        tracy::sampling_flag(),
    ]
}

/// `--profiler-freeze-at F`'s row: the profiler freezes at drawn frame `F` (counted from 0, as
/// `--dig-at` counts), as the menu's `profiler freeze` does, so a headless run's stills can show
/// the frozen frame; refused in a build without the feature.
pub(crate) fn freeze_flag() -> crate::cli::table::Flag<crate::cli::flags::Parsing> {
    crate::cli::table::Flag::value(
        &["--profiler-freeze-at"],
        "F",
        "freeze the frame profiler at drawn frame F, as the menu's `profiler freeze` does (feature `profiler`)",
        |p: &mut crate::cli::flags::Parsing, v| {
            if !BUILT {
                return Err(NOT_BUILT.to_owned());
            }
            p.args.profiler_freeze_at = Some(v.parse()?);
            Ok(())
        },
    )
}

/// `--profiler-dump-wgpu`'s row: the dump's trace keeps wgpu's own scopes; refused in a build
/// without the feature.
pub(crate) fn dump_wgpu_flag() -> crate::cli::table::Flag<crate::cli::flags::Parsing> {
    const NAMES: &[&str] = &["--profiler-dump-wgpu"];
    if !BUILT {
        return crate::cli::table::Flag::refused(NAMES, |_| NOT_BUILT.to_owned());
    }
    crate::cli::table::Flag::switch(
        NAMES,
        "keep wgpu's own scopes in --profiler-dump's trace.json (feature `profiler`)",
        |p: &mut crate::cli::flags::Parsing| p.args.profiler_dump_wgpu = true,
    )
}

/// `--profiler-dump-all`'s row: the dump's trace writes every call of a scope, no run folded;
/// refused in a build without the feature.
pub(crate) fn dump_all_flag() -> crate::cli::table::Flag<crate::cli::flags::Parsing> {
    const NAMES: &[&str] = &["--profiler-dump-all"];
    if !BUILT {
        return crate::cli::table::Flag::refused(NAMES, |_| NOT_BUILT.to_owned());
    }
    crate::cli::table::Flag::switch(
        NAMES,
        "write every call in --profiler-dump's trace.json; without it, more than 64 calls of a scope under one parent fold into one event (feature `profiler`)",
        |p: &mut crate::cli::flags::Parsing| p.args.profiler_dump_all = true,
    )
}

/// Files `value` as the counter `name` of the frame in flight ([`counters`]), while a collector
/// runs; a no-op otherwise. `name` has a row in [`names`].
pub fn counter(name: &'static str, value: f64) {
    #[cfg(feature = "profiler")]
    collect::counter(name, value);
    #[cfg(not(feature = "profiler"))]
    let _ = (name, value);
}

/// Marks the trace with a budget scope's overrun of `ms` over `line_ms`, on the calling
/// thread, while a collector runs; a no-op otherwise.
pub(crate) fn mark(scope: &'static str, ms: f64, line_ms: f64) {
    #[cfg(feature = "profiler")]
    collect::mark(scope, ms, line_ms);
    #[cfg(feature = "profiler-tracy")]
    tracy::message(&format!("over: {scope} {ms:.2} ms (line {line_ms} ms)"));
    #[cfg(not(any(feature = "profiler", feature = "profiler-tracy")))]
    let _ = (scope, ms, line_ms);
}

#[cfg(feature = "profiler")]
pub use collect::Collector;

#[cfg(feature = "profiler")]
mod collect {
    use super::gpu::{Feed, HandOver, Pending};
    use super::{Category, Dump, FrameRecord, Mark, RING, ScopeRecord};
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    /// Whether a [`Collector`] runs, so a hand-over without one files nothing.
    static COLLECTING: AtomicBool = AtomicBool::new(false);

    /// The frame loop's GPU hand-overs: the feed's count of frames and resolves, and the sets
    /// filed since the last frame closed, which the sink places when it closes.
    static FEED: Mutex<(Feed, Vec<Pending>)> = Mutex::new((Feed::new(), Vec::new()));

    fn feed() -> std::sync::MutexGuard<'static, (Feed, Vec<Pending>)> {
        FEED.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A budget's overrun before the frame it fell in closes: its thread's name for the tid.
    struct PendingMark {
        thread: String,
        mark: Mark,
    }

    /// The overruns since the last frame closed, which the sink files when it closes.
    static MARKS: Mutex<Vec<PendingMark>> = Mutex::new(Vec::new());

    fn marks() -> std::sync::MutexGuard<'static, Vec<PendingMark>> {
        MARKS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Files an overrun, timed now on puffin's clock, while a collector runs.
    pub(super) fn mark(scope: &'static str, ms: f64, line_ms: f64) {
        if COLLECTING.load(Ordering::Relaxed) {
            let thread = std::thread::current().name().unwrap_or_default().to_owned();
            marks().push(PendingMark {
                thread,
                mark: Mark {
                    tid: 0,
                    scope,
                    at_ns: puffin::now_ns(),
                    ms,
                    line_ms,
                },
            });
        }
    }

    /// The counters filed since the last frame closed, which the sink files when it closes.
    static COUNTERS: Mutex<Vec<super::counters::Counter>> = Mutex::new(Vec::new());

    fn counters() -> std::sync::MutexGuard<'static, Vec<super::counters::Counter>> {
        COUNTERS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Files a counter's value for the frame in flight, while a collector runs.
    pub(super) fn counter(name: &'static str, value: f64) {
        if COLLECTING.load(Ordering::Relaxed) {
            super::counters::set(&mut counters(), name, value);
        }
    }

    /// Files `h` for the frame in flight while a collector runs.
    pub(super) fn hand_over(h: HandOver<'_>) {
        if COLLECTING.load(Ordering::Relaxed) {
            let mut f = feed();
            let p = f.0.take(h);
            f.1.extend(p);
        }
    }

    /// puffin's sink: every frame puffin closes (at `profiling::finish_frame!`) is read into a
    /// [`FrameRecord`] and kept in a ring of the last [`RING`].
    pub struct Collector {
        ring: Arc<Mutex<Ring>>,
        sink: puffin::FrameSinkId,
    }

    #[derive(Default)]
    struct Ring {
        frames: VecDeque<FrameRecord>,
        /// Per-frame `(main_ns, bake_ns)` outermost durations cached on push so live editor
        /// snapshots avoid scanning older frames' raw scope vectors.
        summaries: VecDeque<(i64, i64)>,
        /// Interned puffin scope metadata (`ScopeId -> Arc<ScopeMeta>`), allocated once per
        /// unique scope instead of once per frame instance (Plan 0189 Phase 3).
        interner: svet_runtime::profiler::ScopeInterner,
        /// A thread's index is its place here, kept across frames.
        threads: Vec<puffin::ThreadInfo>,
        /// The overruns filed in the ring's frames, oldest first.
        marks: VecDeque<Mark>,
        /// Frames closed while paused are dropped, so the ring keeps the frames it froze.
        paused: bool,
        /// Number of incoming wake/transition frames to discard at the start of a fresh capture.
        skip_frames: u8,
        /// Most recent `puffin` frame index observed (even when paused/skipped), so the in-flight
        /// frame's index is `latest_index.map_or(0, |i| i + 1)` (Plan 0193 Phase 2).
        latest_index: Option<u64>,
    }

    impl Collector {
        /// Turns puffin's scopes on and starts keeping frames.
        pub fn start() -> Self {
            let ring = Arc::new(Mutex::new(Ring::default()));
            let into = Arc::clone(&ring);
            let mut global = puffin::GlobalProfiler::lock();
            let sink = global.add_sink(Box::new(move |frame| {
                into.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(&frame);
            }));
            // The scopes registered before the sink existed reach it with the next frame.
            global.emit_scope_snapshot();
            drop(global);
            *feed() = (Feed::new(), Vec::new());
            marks().clear();
            counters().clear();
            COLLECTING.store(true, Ordering::Relaxed);
            puffin::set_scopes_on(true);
            Self { ring, sink }
        }

        /// Closes the frame in flight (the scopes finished since the last
        /// `profiling::finish_frame!`) and gives the ring's frames, oldest first.
        pub fn dump(&self) -> Dump {
            // The frame in flight's allocations so far are the count it files.
            super::alloc::frame();
            // The global lock is taken and released before the ring's: the sink takes the
            // ring's under the global one.
            puffin::GlobalProfiler::lock().new_frame();
            let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
            Dump {
                frames: ring.frames.iter().cloned().collect(),
                threads: ring.threads.iter().map(|t| t.name.clone()).collect(),
                marks: ring.marks.iter().cloned().collect(),
            }
        }
    }

    impl Collector {
        /// Pauses the ring (the frames puffin closes are dropped, the scopes they register
        /// kept) or lets it keep frames again.
        pub fn pause(&self, paused: bool) {
            self.ring
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .paused = paused;
        }

        /// Clears buffered frames/marks while preserving registered scope definitions and thread
        /// names, and discards the next `skip_frames` closed frames (idle-wake transition).
        pub fn clear_and_skip(&self, skip_frames: u8) {
            let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
            ring.frames.clear();
            ring.summaries.clear();
            ring.marks.clear();
            ring.skip_frames = skip_frames;
        }

        /// Reads the ring's last frames into `page` in place, live (`shown` is live or armed).
        pub fn read_live(
            &self,
            page: &mut crate::hud::profiler_page::Page,
            shown: crate::hud::profiler_page::Shown,
        ) {
            let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
            let n = crate::hud::profiler_page::LIVE_FRAMES;
            page.read(
                ring.frames.iter().skip(ring.frames.len().saturating_sub(n)),
                ring.threads.iter().map(|t| t.name.as_str()),
                shown,
            );
        }

        /// Next puffin frame index that will be closed by `profiling::finish_frame!`.
        pub fn next_frame_index(&self) -> u64 {
            self.ring
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .latest_index
                .map_or(0, |i| i + 1)
        }

        /// The ring's frames as they stand, oldest first, without closing the frame in flight
        /// (so a snapshot mid-frame splits no frame).
        pub fn snapshot(&self) -> Dump {
            let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
            Dump {
                frames: ring.frames.iter().cloned().collect(),
                threads: ring.threads.iter().map(|t| t.name.clone()).collect(),
                marks: ring.marks.iter().cloned().collect(),
            }
        }

        /// Builds a typed [`svet_runtime::profiler::ProfilerSnapshot`] directly from the ring
        /// without cloning a full [`Dump`]: when live (`!frozen`), only the newest frame's scopes
        /// are folded and cloned so 240-frame polling stays well under `< 0.3 ms`; when frozen,
        /// every frame's scopes are folded for interactive `Left`/`Right` stepping.
        pub fn snapshot_profiler(
            &self,
            egui_gpu_ms: Option<f32>,
            frozen: bool,
            armed_threshold_ms: Option<f32>,
        ) -> svet_runtime::profiler::ProfilerSnapshot {
            let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
            let mut threads: Vec<String> = ring.threads.iter().map(|t| t.name.clone()).collect();
            let main_tid = threads
                .iter()
                .position(|t| t == crate::hud::profiler_page::MAIN_THREAD || t == "Main");
            let bake_tid = threads
                .iter()
                .position(|t| t == crate::hud::profiler_page::BAKE_THREAD);
            let has_gpu = egui_gpu_ms.is_some() || ring.frames.iter().any(|f| f.gpu_ms.is_some());
            let has_bake_gpu = ring.frames.iter().any(|f| f.bake_gpu_ms.is_some());
            let gpu_tid = has_gpu.then(|| {
                let tid = threads.len() as u32;
                threads.push(super::gpu::LANE.to_owned());
                tid
            });
            let bake_gpu_tid = has_bake_gpu.then(|| {
                let tid = threads.len() as u32;
                threads.push(super::gpu::BAKE_LANE.to_owned());
                tid
            });
            let last_idx = ring.frames.len().saturating_sub(1);
            let interner = &ring.interner;
            let mut location_of = |name: &str| interner.location_of(name);
            let frames = ring
                .frames
                .iter()
                .zip(&ring.summaries)
                .enumerate()
                .map(|(i, (f, &(main_ns, bake_ns)))| {
                    let include_scopes = frozen || i == last_idx;
                    super::snapshot::frame_to_snapshot_direct(
                        f,
                        main_tid,
                        bake_tid,
                        main_ns,
                        bake_ns,
                        gpu_tid,
                        bake_gpu_tid,
                        egui_gpu_ms,
                        include_scopes,
                        &mut location_of,
                    )
                })
                .collect();
            svet_runtime::profiler::ProfilerSnapshot {
                frames,
                threads,
                frozen,
                armed_threshold_ms,
                cpu_scopes_built: super::BUILT,
                thumbnails: Vec::new(),
                thumb_gpu_ms: None,
            }
        }
    }

    impl Drop for Collector {
        fn drop(&mut self) {
            COLLECTING.store(false, Ordering::Relaxed);
            puffin::set_scopes_on(false);
            puffin::GlobalProfiler::lock().remove_sink(self.sink);
        }
    }

    impl Ring {
        fn push(&mut self, frame: &puffin::FrameData) {
            self.latest_index = Some(frame.frame_index());
            if self.paused || self.skip_frames > 0 {
                if !self.paused {
                    self.skip_frames -= 1;
                }
                self.interner.ingest(frame);
                feed().1.clear();
                marks().clear();
                counters().clear();
                return;
            }
            let (start_ns, end_ns, raw) = svet_runtime::profiler::unpack_puffin_frame(
                &mut self.interner,
                &mut self.threads,
                frame,
            );
            let main_tid = self
                .threads
                .iter()
                .position(|t| t.name == crate::hud::profiler_page::MAIN_THREAD || t.name == "Main");
            let bake_tid = self
                .threads
                .iter()
                .position(|t| t.name == crate::hud::profiler_page::BAKE_THREAD);
            let (mut main_ns, mut bake_ns) = (0i64, 0i64);
            let scopes = raw
                .into_iter()
                .map(|s| {
                    if s.depth == 0 {
                        let dur = (s.end_ns - s.start_ns).max(0);
                        if main_tid == Some(s.tid as usize) {
                            main_ns += dur;
                        } else if bake_tid == Some(s.tid as usize) {
                            bake_ns += dur;
                        }
                    }
                    ScopeRecord {
                        tid: s.tid,
                        name: s.name,
                        cat: match s.cat {
                            svet_runtime::profiler::ScopeCategory::Engine => Category::Engine,
                            svet_runtime::profiler::ScopeCategory::Wgpu => Category::Wgpu,
                            svet_runtime::profiler::ScopeCategory::App => Category::App,
                            svet_runtime::profiler::ScopeCategory::Gpu => Category::Gpu,
                        },
                        start_ns: s.start_ns,
                        end_ns: s.end_ns,
                        depth: s.depth,
                    }
                })
                .collect();
            if self.frames.len() == RING {
                self.frames.pop_front();
                self.summaries.pop_front();
            }
            self.summaries.push_back((main_ns, bake_ns));
            self.frames.push_back(FrameRecord {
                index: frame.frame_index(),
                start_ns,
                end_ns,
                scopes,
                gpu_ms: None,
                bake_gpu_ms: None,
                // The frame loop closed this frame's count ([`super::alloc::frame`]) just
                // before puffin closed the frame.
                allocs: super::alloc::last(),
                counters: std::mem::take(&mut *counters()),
            });
            super::gpu::file(&mut self.frames, std::mem::take(&mut feed().1));
            for p in std::mem::take(&mut *marks()) {
                let tid = self.threads.iter().position(|t| t.name == p.thread);
                self.marks.push_back(Mark {
                    tid: tid.unwrap_or(0) as u32,
                    ..p.mark
                });
            }
            let first = self.frames.front().map_or(0, |f| f.start_ns);
            while self.marks.front().is_some_and(|m| m.at_ns < first) {
                self.marks.pop_front();
            }
        }
    }
}

/// The session's collector and where `--profiler-dump` asked it to write, if it did: one a
/// process, reachable from the report's writer, which takes the frames first, and from the
/// HUD's freeze ([`freeze`]).
#[cfg(feature = "profiler")]
struct Active {
    collector: Collector,
    dir: Option<PathBuf>,
    /// What the trace keeps (`--profiler-dump-wgpu`, `--profiler-dump-all`).
    export: Export,
    /// The frames taken for `run.json`'s `scopes_top`; the dump at exit writes these, so the
    /// trace, the tree and the report read the same frames.
    taken: Option<Dump>,
}

#[cfg(feature = "profiler")]
static ACTIVE: std::sync::Mutex<Option<Active>> = std::sync::Mutex::new(None);

#[cfg(feature = "profiler")]
fn active() -> std::sync::MutexGuard<'static, Option<Active>> {
    ACTIVE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `f` of the session, `None` without one.
#[cfg(feature = "profiler")]
fn with_active<T>(f: impl FnOnce(&Active) -> T) -> Option<T> {
    active().as_ref().map(f)
}

/// `f` of the session's frames, taken now and kept for the dump at exit; `None` without a
/// session that `--profiler-dump` asked for.
fn with_taken<T>(f: impl FnOnce(&Dump) -> Option<T>) -> Option<T> {
    #[cfg(feature = "profiler")]
    {
        let mut guard = active();
        let a = guard.as_mut().filter(|a| a.dir.is_some())?;
        f(a.taken.get_or_insert_with(|| a.collector.dump()))
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = f;
        None
    }
}

/// Reads the session's last [`crate::hud::profiler_page::LIVE_FRAMES`] frames into the
/// profiler page as `shown` (live or armed), without copying the ring; no frame without a
/// collector.
pub fn read_live(
    page: &mut crate::hud::profiler_page::Page,
    shown: crate::hud::profiler_page::Shown,
) {
    #[cfg(feature = "profiler")]
    let read = with_active(|a| a.collector.read_live(page, shown)).is_some();
    #[cfg(not(feature = "profiler"))]
    let read = false;
    if !read {
        page.read(std::iter::empty(), std::iter::empty(), shown);
    }
}

/// `run.json`'s `scopes_top`: the session's frames ranked by [`report::scopes_top`]; `None`
/// without a collecting session.
pub fn scopes_top() -> Option<Vec<report::ScopeTop>> {
    with_taken(|dump| {
        Some(report::scopes_top(&tree::Aggregate::of(
            &dump.engine_view(),
        )))
    })
}

/// `run.json`'s `allocs_per_frame_p50` and `_max`: the same frames' [`report::allocs_top`];
/// `None` without a collecting session or a counting allocator.
pub fn allocs_per_frame() -> Option<report::AllocsTop> {
    with_taken(report::allocs_top)
}

/// Snapshot of the active puffin collector's ring without closing the frame in flight; `None`
/// without `feature = "profiler"` or an active session.
pub fn snapshot_dump() -> Option<Dump> {
    #[cfg(feature = "profiler")]
    {
        with_active(|a| a.collector.snapshot())
    }
    #[cfg(not(feature = "profiler"))]
    None
}

/// Fast typed profiler snapshot directly from the active collector ring (folding scopes only for
/// the newest frame while live, and for every frame while frozen); `None` without an active
/// collector.
pub(crate) fn snapshot_profiler(
    egui_gpu_ms: Option<f32>,
    frozen: bool,
    armed_threshold_ms: Option<f32>,
) -> Option<svet_runtime::profiler::ProfilerSnapshot> {
    #[cfg(feature = "profiler")]
    {
        with_active(|a| {
            a.collector
                .snapshot_profiler(egui_gpu_ms, frozen, armed_threshold_ms)
        })
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = (egui_gpu_ms, frozen, armed_threshold_ms);
        None
    }
}

/// Profiler frame index for the frame currently being drawn, aligned with `PuffinCollector` when
/// active and falling back to `drawn_frame` otherwise (Plan 0193 Phase 2).
pub(crate) fn current_frame_index(drawn_frame: u32) -> u64 {
    #[cfg(feature = "profiler")]
    {
        with_active(|a| a.collector.next_frame_index()).unwrap_or_else(|| u64::from(drawn_frame))
    }
    #[cfg(not(feature = "profiler"))]
    {
        u64::from(drawn_frame)
    }
}

/// The session's profiler: a collector whenever the build has one, and the dump at exit when
/// `--profiler-dump` asked for one, which [`Session::finish`] writes. A no-op otherwise.
pub struct Session {
    _private: (),
}

impl Session {
    /// Starts collecting in a build with the feature, to write at exit when `dump` names a
    /// directory (the flag refuses a build without the feature, so there `dump` is `None`),
    /// the trace as `export` asks.
    pub fn start(dump: Option<&Path>, export: Export) -> Self {
        #[cfg(feature = "profiler")]
        {
            let collector = Collector::start();
            *active() = Some(Active {
                collector,
                dir: dump.map(Path::to_path_buf),
                export,
                taken: None,
            });
        }
        #[cfg(not(feature = "profiler"))]
        let _ = (dump, export);
        Self { _private: () }
    }

    /// Writes the dump, when one was asked for (the frames `run.json` read, when it read
    /// them), and prints where; a failed write is printed, not fatal.
    pub fn finish(self) {
        #[cfg(feature = "profiler")]
        if let Some(a) = active().take()
            && let Some(dir) = &a.dir
        {
            let dump = a.taken.unwrap_or_else(|| a.collector.dump());
            let allocs = match report::allocs_top(&dump) {
                Some(t) => format!(", allocs/frame p50 {} max {}", t.p50, t.max),
                None => String::new(),
            };
            let t = crate::now();
            let written = dump.write(dir, a.export);
            let write_ms = (crate::now() - t).as_secs_f64() * 1e3;
            match written {
                Ok(path) => {
                    println!(
                        "profiler: {} frames, {} threads{allocs} -> {} and tree.txt",
                        dump.frames.len(),
                        dump.threads.len(),
                        path.display()
                    );
                    let mut per: Vec<usize> = dump.frames.iter().map(|f| f.scopes.len()).collect();
                    per.sort_unstable();
                    println!(
                        "profiler: the dump written in {write_ms:.1} ms; scopes a frame p50 {} max {}",
                        per.get(per.len() / 2).copied().unwrap_or(0),
                        per.last().copied().unwrap_or(0)
                    );
                }
                Err(e) => eprintln!("profiler: writing {}: {e}", dir.display()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Category, Dump, FrameRecord, ScopeRecord};

    fn scope(tid: u32, name: &str, cat: Category, depth: u32) -> ScopeRecord {
        ScopeRecord {
            tid,
            name: name.into(),
            cat,
            start_ns: 0,
            end_ns: 1,
            depth,
        }
    }

    /// wgpu's scopes (by category or by a `wgpu_core::`/`wgpu_hal::` name) leave the engine
    /// view, an engine scope under one moves up to its depth, and the next thread's scopes
    /// keep theirs.
    #[test]
    fn the_engine_view_folds_wgpus_scopes_into_their_callers() {
        let (app, wgpu) = (Category::App, Category::Wgpu);
        let dump = Dump {
            frames: vec![FrameRecord {
                index: 0,
                start_ns: 0,
                end_ns: 1,
                scopes: vec![
                    scope(0, "frame", app, 0),
                    scope(0, "sync", Category::Engine, 1),
                    scope(0, "Queue::write_buffer", wgpu, 2),
                    scope(0, "copy", wgpu, 3),
                    scope(0, "wgpu_core::submit", app, 1),
                    scope(0, "wgpu_hal::submit", app, 2),
                    scope(0, "inside", app, 3),
                    scope(0, "present", app, 1),
                    scope(1, "bake step", Category::Engine, 0),
                    scope(1, "setup", Category::Engine, 1),
                ],
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }],
            threads: vec!["main".to_owned(), "svet bake".to_owned()],
            marks: Vec::new(),
        };
        let view = dump.engine_view();
        let kept: Vec<(u32, &str, u32)> = view.frames[0]
            .scopes
            .iter()
            .map(|s| (s.tid, s.name.as_ref(), s.depth))
            .collect();
        assert_eq!(
            kept,
            [
                (0, "frame", 0),
                (0, "sync", 1),
                (0, "inside", 1),
                (0, "present", 1),
                (1, "bake step", 0),
                (1, "setup", 1),
            ]
        );
        assert_eq!(view.threads, dump.threads);
        assert_eq!(
            dump.frames[0].scopes.len(),
            10,
            "the dump itself keeps them"
        );
    }
}
