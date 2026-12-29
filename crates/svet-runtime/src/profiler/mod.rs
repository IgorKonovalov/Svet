//! Frame profiler data shapes, collector and allocation counter (ADR-0077, ADR-0126):
//! [`ProfilerFrame`], [`ProfilerSnapshot`], [`GpuPassSample`], [`CpuStages`], [`TimingSample`],
//! [`ProfilerControl`] and [`Allocs`] compile in every build so an editor or inspector can read
//! typed frame timings and GPU pass breakdowns without serializing ASCII rows; `Counting` and
//! `PuffinCollector` compile under `feature = "profiler"`.

pub mod alloc;
pub mod replay;
pub mod retention;

pub use alloc::Allocs;
#[cfg(feature = "profiler")]
pub use alloc::Counting;
pub use replay::{
    FramePoseEntry, FramePoseRing, FrameThumbnail, POSE_RING_CAP, THUMB_HEIGHT, THUMB_RGB_BYTES,
    THUMB_RGBA_BYTES, THUMB_RING_CAP, THUMB_TIER1_FRAMES, THUMB_TIER2_STRIDE, THUMB_WIDTH,
    THUMB_WINDOW_FRAMES, ThumbnailRing,
};
pub use retention::{
    BYTES_PER_MB, DEFAULT_PROFILES_ROOT, FramePose, LATEST_PROFILE_DIR, PINNED_MARKER_FILE,
    PROFILE_DIR_PREFIX, ProfilesUsage, PurgeReport, RETENTION_KEEP_NEWEST, RETENTION_MAX_AGE_DAYS,
    RETENTION_MAX_AGE_SECS, RETENTION_MAX_BYTES, dir_size_bytes, purge_old_profiles,
    scan_profiles_dir, unix_now_secs, write_latest_bundle_atomic,
};

use std::borrow::Cow;
#[cfg(feature = "profiler")]
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(feature = "profiler")]
use std::sync::{Mutex, PoisonError};

/// Where a scope came from (`trace.json`'s `cat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeCategory {
    /// Engine crate (`svet-*`).
    Engine,
    /// `wgpu` internals.
    Wgpu,
    /// Application or game code.
    App,
    /// GPU pass or bake lane span.
    Gpu,
}

impl ScopeCategory {
    /// Classifies a puffin scope by its source file path without allocating.
    pub fn of_file(file: &str) -> Self {
        if file.contains("wgpu") {
            Self::Wgpu
        } else if file.contains("svet-") || file.contains("svet_") {
            Self::Engine
        } else {
            Self::App
        }
    }

    /// Category string written in Chrome Trace Event JSON.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Engine => "engine",
            Self::Wgpu => "wgpu",
            Self::App => "app",
            Self::Gpu => "gpu",
        }
    }
}

/// Interned metadata for one puffin `ScopeId`, allocated once when the scope is first seen
/// and shared across frames via [`Arc`] clones (Plan 0189 Phase 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeMeta {
    /// Scope display name.
    pub name: Arc<str>,
    /// Source location (`file:line`), omitted for `wgpu` internals or empty file paths.
    pub location: Option<Arc<str>>,
    /// Scope source category classified from `file_path`.
    pub cat: ScopeCategory,
}

/// Interner mapping `puffin::ScopeId` to shared [`ScopeMeta`] so repeated frames perform zero
/// per-scope `String` allocations.
#[cfg(feature = "profiler")]
#[derive(Default)]
pub struct ScopeInterner {
    defs: puffin::ScopeCollection,
    by_id: HashMap<puffin::ScopeId, Arc<ScopeMeta>>,
    by_name: HashMap<Arc<str>, Option<Arc<str>>>,
}

#[cfg(feature = "profiler")]
impl ScopeInterner {
    /// Registers any newly defined scopes in `frame.scope_delta` into the backing collection.
    pub fn ingest(&mut self, frame: &puffin::FrameData) {
        for s in &frame.scope_delta {
            self.defs.insert(Arc::clone(s));
        }
    }

    /// Returns the interned [`ScopeMeta`] for `id`, allocating only on first observation.
    pub fn resolve(&mut self, id: puffin::ScopeId) -> Arc<ScopeMeta> {
        if let Some(meta) = self.by_id.get(&id) {
            return Arc::clone(meta);
        }
        if let Some(details) = self.defs.fetch_by_id(&id).cloned() {
            return self.intern_details(id, &details);
        }
        let meta = Arc::new(ScopeMeta {
            name: Arc::from(format!("scope {}", id.0)),
            location: None,
            cat: ScopeCategory::App,
        });
        self.by_id.insert(id, Arc::clone(&meta));
        meta
    }

    /// Returns the interned `file:line` location for a registered scope `name` without allocating.
    pub fn location_of(&self, name: &str) -> Option<Arc<str>> {
        self.by_name
            .get(name)
            .and_then(Option::as_ref)
            .map(Arc::clone)
    }

    /// Number of unique `ScopeId`s currently interned.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether no scopes have been interned yet.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    fn intern_details(&mut self, id: puffin::ScopeId, d: &puffin::ScopeDetails) -> Arc<ScopeMeta> {
        let cat = ScopeCategory::of_file(&d.file_path);
        let name: Arc<str> = Arc::from(d.name().as_ref());
        let location: Option<Arc<str>> = (cat != ScopeCategory::Wgpu)
            .then(|| PuffinScope::format_location(&d.file_path, d.line_nr))
            .flatten()
            .map(Arc::from);
        self.by_name
            .entry(Arc::clone(&name))
            .or_insert_with(|| location.as_ref().map(Arc::clone));
        let meta = Arc::new(ScopeMeta {
            name,
            location,
            cat,
        });
        self.by_id.insert(id, Arc::clone(&meta));
        meta
    }
}

/// Raw or folded scope unpacked from a profiler thread or GPU lane stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuffinScope {
    /// Thread or lane index into the snapshot's `threads` list.
    pub tid: u32,
    /// Scope display name (interned across frames).
    pub name: Arc<str>,
    /// Source location (`file:line`) from puffin's `ScopeDetails`, if available.
    pub location: Option<Arc<str>>,
    /// Scope source category classified from puffin's `file_path` or GPU lane.
    pub cat: ScopeCategory,
    /// Scope start timestamp in nanoseconds on puffin's clock.
    pub start_ns: i64,
    /// Scope end timestamp in nanoseconds on puffin's clock.
    pub end_ns: i64,
    /// Nesting depth (`0` for outermost scope on a thread).
    pub depth: u32,
}

impl PuffinScope {
    /// Formats a `file:line` source location from puffin scope metadata (`None` when file is
    /// empty).
    pub fn format_location(file: &str, line: u32) -> Option<String> {
        if file.is_empty() {
            None
        } else if line > 0 {
            Some(format!("{file}:{line}"))
        } else {
            Some(file.to_owned())
        }
    }

    /// Duration of this scope in milliseconds (clamped at `0.0`).
    pub fn duration_ms(&self) -> f32 {
        ((self.end_ns - self.start_ns).max(0) as f64 / 1e6) as f32
    }

    /// Whether this scope belongs to `wgpu` internals and folds into its caller in the engine
    /// view.
    pub fn is_wgpu(&self) -> bool {
        self.cat == ScopeCategory::Wgpu
            || self.name.starts_with("wgpu_core::")
            || self.name.starts_with("wgpu_hal::")
    }
}

/// One timed GPU pass duration in milliseconds for a single frame (ADR-0126).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuPassSample {
    /// Pass name in encode order (for example a `FRAME_PASSES` entry or `"egui"`).
    pub name: Cow<'static, str>,
    /// Pass duration in milliseconds.
    pub ms: f32,
}

impl GpuPassSample {
    /// Constructs a GPU pass timing sample from a static or owned pass name.
    pub fn new(name: impl Into<Cow<'static, str>>, ms: f32) -> Self {
        Self {
            name: name.into(),
            ms,
        }
    }
}

/// Coarse visual stage group for a named GPU pass (Plan 0186).
///
/// Classifies any `FRAME_PASSES` entry (plus `"egui"` and future passes) by resilient
/// prefix/name rules so a HUD's `Frame` total always equals the sum of its visible groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GpuPassGroup {
    /// Sky LUTs, aerial perspective, clouds, froxels and weather passes.
    SkyAtmosphere,
    /// Far field raster, primary ray march, water waves, subvoxel and liquid passes.
    MarchFar,
    /// Direct/indirect lighting, temporal accumulation, a-trous denoising, probes and composite.
    LightingGi,
    /// FSR 2 temporal upscaling, sharpening and tone mapping passes.
    Fsr2,
    /// Bloom, auto-exposure and `egui` UI compositing.
    PostUi,
    /// Any future or custom pass name not matched by an explicit group.
    Other,
}

impl GpuPassGroup {
    /// Explicit pass groups in card display order (excluding conditional [`Self::Other`]).
    pub const EXPLICIT: [Self; 5] = [
        Self::SkyAtmosphere,
        Self::MarchFar,
        Self::LightingGi,
        Self::Fsr2,
        Self::PostUi,
    ];

    /// All pass groups in card display order.
    pub const ALL: [Self; 6] = [
        Self::SkyAtmosphere,
        Self::MarchFar,
        Self::LightingGi,
        Self::Fsr2,
        Self::PostUi,
        Self::Other,
    ];

    /// Human-readable group title.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SkyAtmosphere => "Sky & Atmosphere",
            Self::MarchFar => "March & Far",
            Self::LightingGi => "Lighting & GI",
            Self::Fsr2 => "FSR 2",
            Self::PostUi => "Post & UI",
            Self::Other => "Other",
        }
    }

    /// Classifies a GPU pass name into its [`GpuPassGroup`].
    pub fn of_pass(name: &str) -> Self {
        if name.starts_with("sky ")
            || name.starts_with("cloud ")
            || name.starts_with("froxel ")
            || matches!(name, "fall map" | "precip" | "lightning" | "thermal draw")
        {
            Self::SkyAtmosphere
        } else if name.starts_with("subvoxel ")
            || name.starts_with("rubble ")
            || matches!(
                name,
                "far raster" | "far skirt" | "hit" | "water wave" | "liquid"
            )
        {
            Self::MarchFar
        } else if matches!(
            name,
            "light" | "temporal" | "atrous" | "probes" | "gather" | "composite"
        ) {
            Self::LightingGi
        } else if name.starts_with("fsr2 ") {
            Self::Fsr2
        } else if name.starts_with("bloom ") || matches!(name, "exposure" | "egui") {
            Self::PostUi
        } else {
            Self::Other
        }
    }
}

/// Per-frame render-thread CPU stage breakdown in milliseconds (Plan 0186).
///
/// Populated unconditionally on every frame without heap allocations or `--features profiler`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuStages {
    /// Streamer update (`Streamer::update`).
    pub update_ms: f32,
    /// Streamer poll (`Streamer::poll`).
    pub poll_ms: f32,
    /// Applying stream events to the GPU mirror and frame.
    pub events_ms: f32,
    /// GPU mirror sync (`GpuWorld::sync`).
    pub sync_ms: f32,
    /// Live light bake queue step on the render thread.
    pub bake_queue_ms: f32,
    /// Pre-encode preparation (input, tick, HUD, settings, entities).
    pub prepare_ms: f32,
    /// Encoding frame compute/render passes and finishing the command buffer.
    pub encode_ms: f32,
    /// Submitting command buffers to `wgpu::Queue`.
    pub submit_ms: f32,
    /// Post-submit readbacks, bookkeeping and stills.
    pub after_ms: f32,
    /// `(wall_ms - main_ms).max(0.0)`: surface acquire, present and pacing sleep.
    pub waiting_ms: f32,
}

impl CpuStages {
    /// Returns `self` with [`Self::waiting_ms`] set to `(wall_ms - main_ms).max(0.0)`.
    pub fn with_waiting(mut self, wall_ms: f32, main_ms: f32) -> Self {
        self.waiting_ms = (wall_ms - main_ms).max(0.0);
        self
    }

    /// Total `Stream & Sync` duration (`update + poll + events + sync`) in milliseconds.
    pub fn stream_sync_ms(&self) -> f32 {
        self.update_ms + self.poll_ms + self.events_ms + self.sync_ms
    }

    /// Total `Submit & Readback` duration (`submit + after`) in milliseconds.
    pub fn submit_readback_ms(&self) -> f32 {
        self.submit_ms + self.after_ms
    }
}

/// Single newest frame's live timing sample for lightweight floating HUDs without cloning or
/// folding the 240-frame profiler ring (Plan 0186).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimingSample {
    /// Monotonic frame index.
    pub index: u64,
    /// Frame wall time in milliseconds.
    pub wall_ms: f32,
    /// Main-thread active CPU time in milliseconds.
    pub main_ms: f32,
    /// Background bake thread step time in milliseconds, if active.
    pub bake_ms: Option<f32>,
    /// Render-thread CPU stage breakdown in milliseconds.
    pub cpu: CpuStages,
    /// Named GPU pass durations in encode order (`FRAME_PASSES` + optional `"egui"`).
    pub gpu_passes: Vec<GpuPassSample>,
    /// GPU bake submit duration in milliseconds, if timed.
    pub bake_gpu_ms: Option<f32>,
}

impl TimingSample {
    /// Sum of all timed GPU pass durations in [`Self::gpu_passes`], in milliseconds.
    pub fn gpu_total_ms(&self) -> f32 {
        self.gpu_passes.iter().map(|p| p.ms).sum()
    }

    /// Duration in milliseconds of the named GPU pass, if present in [`Self::gpu_passes`].
    pub fn gpu_pass_ms(&self, name: &str) -> Option<f32> {
        self.gpu_passes
            .iter()
            .find(|p| p.name.as_ref() == name)
            .map(|p| p.ms)
    }
}

/// One frame's typed profiler data for an in-process inspector or editor tab (ADR-0126).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilerFrame {
    /// Monotonic frame index.
    pub index: u64,
    /// Earliest scope timestamp in nanoseconds (`0` when CPU scopes are unavailable).
    pub start_ns: i64,
    /// Latest scope timestamp in nanoseconds (`0` when CPU scopes are unavailable).
    pub end_ns: i64,
    /// Frame wall time in milliseconds.
    pub wall_ms: f32,
    /// Main-thread CPU time in milliseconds.
    pub main_ms: f32,
    /// Background bake thread time in milliseconds, if active.
    pub bake_ms: Option<f32>,
    /// Named GPU pass durations in encode order (may include `"egui"`).
    pub gpu_passes: Vec<GpuPassSample>,
    /// GPU bake submit duration in milliseconds, if timed.
    pub bake_gpu_ms: Option<f32>,
    /// Process-wide heap allocations for this frame, when counted.
    pub allocs: Option<Allocs>,
    /// Folded engine/app/GPU scope spans across all threads in pre-order.
    pub scopes: Vec<PuffinScope>,
    /// Camera, time-of-day and simulation pose recorded for this frame (Plan 0193).
    pub pose: Option<FramePose>,
}

impl ProfilerFrame {
    /// Sum of all timed GPU pass durations in [`Self::gpu_passes`], in milliseconds.
    pub fn gpu_total_ms(&self) -> f32 {
        self.gpu_passes.iter().map(|p| p.ms).sum()
    }

    /// Duration in milliseconds of the named GPU pass, if present in [`Self::gpu_passes`].
    pub fn gpu_pass_ms(&self, name: &str) -> Option<f32> {
        self.gpu_passes
            .iter()
            .find(|p| p.name.as_ref() == name)
            .map(|p| p.ms)
    }
}

/// Typed in-process snapshot of the profiler's bounded frame ring (ADR-0126).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilerSnapshot {
    /// Captured frames, oldest first (up to 240 frames).
    pub frames: Vec<ProfilerFrame>,
    /// Thread and GPU lane names indexed by [`PuffinScope::tid`].
    pub threads: Vec<String>,
    /// Whether collection is currently frozen on a captured ring.
    pub frozen: bool,
    /// Auto-freeze threshold in milliseconds when armed (for example `Some(16.7)`).
    pub armed_threshold_ms: Option<f32>,
    /// Whether the host was built with CPU scope collection (`feature = "profiler"`).
    pub cpu_scopes_built: bool,
    /// Captured `320x180` RGBA8 thumbnails (up to `480` frames, shared cheaply via `Arc`,
    /// Plan 0193 Phase 2).
    pub thumbnails: Vec<FrameThumbnail>,
    /// Most recent non-blocking GPU duration of the `320x180` thumbnail downsample pass
    /// (`gpu:thumb`), in milliseconds, when `TIMESTAMP_QUERY` is available.
    pub thumb_gpu_ms: Option<f32>,
}

/// Control command sent from an editor profiler panel to the hosted application (ADR-0126).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProfilerControl {
    /// Pause collection immediately on the current frame ring.
    Freeze,
    /// Arm auto-freeze on the next frame whose wall time exceeds `threshold_ms`.
    ArmOverMs(f32),
    /// Disarm any pending spike auto-freeze without resuming a frozen ring.
    Disarm,
    /// Resume live collection (clearing freeze and armed state).
    Resume,
    /// Export the current (or frozen) ring as `trace.json` and `tree.txt`.
    ExportDump,
    /// Clear captured frames, poses, and thumbnails and free thumbnail ring RAM (Plan 0193).
    Clear,
}

/// One unpacked puffin frame with its time range, scopes and allocation delta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuffinFrame {
    /// Puffin frame index.
    pub index: u64,
    /// Earliest scope timestamp in nanoseconds.
    pub start_ns: i64,
    /// Latest scope timestamp in nanoseconds.
    pub end_ns: i64,
    /// Closed scopes across all threads, in stream order.
    pub scopes: Vec<PuffinScope>,
    /// Process-wide allocations recorded for this frame, if allocation counting ran.
    pub allocs: Option<Allocs>,
}

/// Unpacks one `puffin::FrameData`, updating `interner` and `threads` in place and returning
/// `(start_ns, end_ns, scopes)`. Repeated `ScopeId`s share interned [`Arc<str>`] names and
/// locations with zero per-scope `String` allocations.
#[cfg(feature = "profiler")]
pub fn unpack_puffin_frame(
    interner: &mut ScopeInterner,
    threads: &mut Vec<puffin::ThreadInfo>,
    frame: &puffin::FrameData,
) -> (i64, i64, Vec<PuffinScope>) {
    interner.ingest(frame);
    let Ok(data) = frame.unpacked();
    let (start_ns, end_ns) = data.range_ns();
    let mut scopes = Vec::new();
    for (info, stream) in &data.thread_streams {
        let tid = match threads.iter().position(|t| t == info) {
            Some(i) => i,
            None => {
                threads.push(info.clone());
                threads.len() - 1
            }
        };
        let reader = puffin::Reader::from_start(&stream.stream);
        read_stream(interner, &stream.stream, reader, tid as u32, 0, &mut scopes);
    }
    (start_ns, end_ns, scopes)
}

#[cfg(feature = "profiler")]
fn read_stream(
    interner: &mut ScopeInterner,
    stream: &puffin::Stream,
    reader: puffin::Reader<'_>,
    tid: u32,
    depth: u32,
    out: &mut Vec<PuffinScope>,
) {
    for scope in reader {
        let Ok(scope) = scope else {
            return;
        };
        let meta = interner.resolve(scope.id);
        out.push(PuffinScope {
            tid,
            name: Arc::clone(&meta.name),
            location: meta.location.as_ref().map(Arc::clone),
            cat: meta.cat,
            start_ns: scope.record.start_ns,
            end_ns: scope.record.stop_ns(),
            depth,
        });
        if let Ok(children) = puffin::Reader::with_offset(stream, scope.child_begin_position) {
            read_stream(interner, stream, children, tid, depth + 1, out);
        }
    }
}

/// Snapshot of collected puffin frames and thread names ready to export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PuffinDump {
    /// Captured frames, oldest first.
    pub frames: Vec<PuffinFrame>,
    /// Thread names indexed by [`PuffinScope::tid`].
    pub threads: Vec<String>,
}

impl PuffinDump {
    /// Formats a Chrome Trace Event JSON array (readable by Perfetto and `chrome://tracing`).
    pub fn chrome_trace(&self, pid: u32) -> String {
        let origin = self.frames.iter().map(|f| f.start_ns).min().unwrap_or(0);
        let mut out = String::from("[\n");
        let mut first = true;
        let mut sep = |buf: &mut String| {
            if !first {
                buf.push_str(",\n");
            }
            first = false;
        };
        for (tid, name) in self.threads.iter().enumerate() {
            sep(&mut out);
            let _ = write!(
                out,
                r#"  {{"ph":"M","pid":{pid},"tid":{tid},"name":"thread_name","args":{{"name":"#
            );
            write_json_str(&mut out, name);
            out.push_str("}}");
        }
        for frame in &self.frames {
            for s in &frame.scopes {
                sep(&mut out);
                let ts = (s.start_ns - origin) as f64 / 1e3;
                let dur = (s.end_ns - s.start_ns).max(0) as f64 / 1e3;
                let cat = s.cat.name();
                out.push_str(r#"  {"ph":"X","name":"#);
                write_json_str(&mut out, &s.name);
                let _ = write!(
                    out,
                    r#","cat":"{cat}","pid":{pid},"tid":{},"ts":{ts:.3},"dur":{dur:.3}}}"#,
                    s.tid
                );
            }
        }
        out.push_str("\n]\n");
        out
    }

    /// Writes `dir/trace.json`, creating `dir` if needed, and returns its path.
    ///
    /// # Errors
    /// Returns any filesystem error creating `dir` or writing `trace.json`.
    pub fn write_trace(&self, dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("trace.json");
        std::fs::write(&path, self.chrome_trace(std::process::id()))?;
        Ok(path)
    }
}

/// Standalone puffin frame collector keeping a bounded ring of the latest frames.
#[cfg(feature = "profiler")]
pub struct PuffinCollector {
    ring: Arc<Mutex<Ring>>,
    sink: puffin::FrameSinkId,
}

#[cfg(feature = "profiler")]
struct Ring {
    cap: usize,
    frames: VecDeque<PuffinFrame>,
    interner: ScopeInterner,
    threads: Vec<puffin::ThreadInfo>,
    paused: bool,
}

#[cfg(feature = "profiler")]
impl PuffinCollector {
    /// Starts collecting puffin frames, keeping the last `ring_cap` frames (minimum 1).
    pub fn start(ring_cap: usize) -> Self {
        let ring = Arc::new(Mutex::new(Ring {
            cap: ring_cap.max(1),
            frames: VecDeque::new(),
            interner: ScopeInterner::default(),
            threads: Vec::new(),
            paused: false,
        }));
        let into = Arc::clone(&ring);
        let mut global = puffin::GlobalProfiler::lock();
        let sink = global.add_sink(Box::new(move |frame| {
            let mut guard = into.lock().unwrap_or_else(PoisonError::into_inner);
            let r = &mut *guard;
            let (start_ns, end_ns, scopes) =
                unpack_puffin_frame(&mut r.interner, &mut r.threads, &frame);
            if r.paused {
                return;
            }
            if r.frames.len() == r.cap {
                r.frames.pop_front();
            }
            r.frames.push_back(PuffinFrame {
                index: frame.frame_index(),
                start_ns,
                end_ns,
                scopes,
                allocs: alloc::last(),
            });
        }));
        global.emit_scope_snapshot();
        drop(global);
        puffin::set_scopes_on(true);
        Self { ring, sink }
    }

    /// Pauses or resumes frame capture without dropping existing buffered frames.
    pub fn pause(&self, paused: bool) {
        self.ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .paused = paused;
    }

    /// Closes the in-flight frame and returns a [`PuffinDump`] of all buffered frames.
    pub fn dump(&self) -> PuffinDump {
        alloc::frame();
        puffin::GlobalProfiler::lock().new_frame();
        self.snapshot()
    }

    /// Returns a [`PuffinDump`] of currently buffered frames without closing the in-flight frame.
    pub fn snapshot(&self) -> PuffinDump {
        let r = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        PuffinDump {
            frames: r.frames.iter().cloned().collect(),
            threads: r.threads.iter().map(|t| t.name.clone()).collect(),
        }
    }
}

#[cfg(feature = "profiler")]
impl Drop for PuffinCollector {
    fn drop(&mut self) {
        puffin::set_scopes_on(false);
        puffin::GlobalProfiler::lock().remove_sink(self.sink);
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocs_display_and_since() {
        let a = Allocs {
            count: 10,
            bytes: 2048,
        };
        let b = Allocs {
            count: 14,
            bytes: 3072,
        };
        assert_eq!(a.to_string(), "allocs/frame 10 (2048 B)");
        assert_eq!(
            b.since(a),
            Allocs {
                count: 4,
                bytes: 1024
            }
        );
    }

    #[test]
    fn profiler_frame_gpu_pass_helpers() {
        let frame = ProfilerFrame {
            index: 42,
            wall_ms: 12.5,
            main_ms: 4.0,
            bake_ms: Some(1.5),
            gpu_passes: vec![
                GpuPassSample::new("hit", 3.25),
                GpuPassSample::new("light", 2.75),
                GpuPassSample::new("egui", 0.5),
            ],
            ..ProfilerFrame::default()
        };
        assert!((frame.gpu_total_ms() - 6.5).abs() < 1e-6);
        assert_eq!(frame.gpu_pass_ms("egui"), Some(0.5));
        assert_eq!(frame.gpu_pass_ms("missing"), None);
    }

    #[test]
    fn cpu_stages_and_timing_sample_helpers() {
        let cpu = CpuStages {
            update_ms: 0.2,
            poll_ms: 0.3,
            events_ms: 0.1,
            sync_ms: 0.4,
            bake_queue_ms: 0.5,
            prepare_ms: 0.6,
            encode_ms: 0.7,
            submit_ms: 0.15,
            after_ms: 0.05,
            waiting_ms: 0.0,
        }
        .with_waiting(16.5, 3.0);
        assert!((cpu.stream_sync_ms() - 1.0).abs() < 1e-6);
        assert!((cpu.submit_readback_ms() - 0.2).abs() < 1e-6);
        assert!((cpu.waiting_ms - 13.5).abs() < 1e-6);
        assert_eq!(cpu.with_waiting(2.0, 5.0).waiting_ms, 0.0);

        let sample = TimingSample {
            index: 9,
            wall_ms: 16.5,
            main_ms: 3.0,
            bake_ms: Some(0.8),
            cpu,
            gpu_passes: vec![
                GpuPassSample::new("hit", 4.0),
                GpuPassSample::new("egui", 0.3),
            ],
            bake_gpu_ms: Some(0.4),
        };
        assert!((sample.gpu_total_ms() - 4.3).abs() < 1e-6);
        assert_eq!(sample.gpu_pass_ms("egui"), Some(0.3));
        assert_eq!(sample.gpu_pass_ms("missing"), None);
    }

    #[cfg(feature = "profiler")]
    static PUFFIN_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[cfg(feature = "profiler")]
    #[test]
    fn puffin_collector_captures_scope_and_formats_chrome_trace() {
        let _guard = PUFFIN_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let collector = PuffinCollector::start(8);
        {
            profiling::scope!("stream: request chunks");
            std::hint::black_box(42);
        }
        let dump = collector.dump();
        assert!(
            dump.frames.iter().any(|f| {
                f.scopes.iter().any(|s| {
                    s.name.as_ref() == "stream: request chunks"
                        && s.location
                            .as_deref()
                            .is_some_and(|l| l.contains("svet-runtime") && l.contains("mod.rs:"))
                })
            }),
            "captured scope with source location in dump: {:?}",
            dump.frames
        );
        let json = dump.chrome_trace(1);
        assert!(json.contains("stream: request chunks"));
        assert!(json.starts_with('[') && json.trim_end().ends_with(']'));
    }

    #[cfg(feature = "profiler")]
    #[test]
    fn scope_interner_reuses_arc_str_across_repeated_frames_without_reallocating() {
        let _guard = PUFFIN_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let collector = PuffinCollector::start(8);
        for _ in 0..3 {
            {
                profiling::scope!("stream: request chunks");
                std::hint::black_box(7);
            }
            puffin::GlobalProfiler::lock().new_frame();
        }
        let dump = collector.dump();
        let hits: Vec<&PuffinScope> = dump
            .frames
            .iter()
            .flat_map(|f| f.scopes.iter())
            .filter(|s| s.name.as_ref() == "stream: request chunks")
            .collect();
        assert!(
            hits.len() >= 3,
            "expected repeated scope across 3 frames, got {}",
            hits.len()
        );
        let first = hits[0];
        let first_loc = first.location.as_ref().expect("location interned");
        for later in &hits[1..] {
            assert!(
                Arc::ptr_eq(&first.name, &later.name),
                "repeated ScopeId must share the same Arc<str> name allocation"
            );
            let later_loc = later.location.as_ref().expect("location interned");
            assert!(
                Arc::ptr_eq(first_loc, later_loc),
                "repeated ScopeId must share the same Arc<str> location allocation"
            );
        }
    }
}
