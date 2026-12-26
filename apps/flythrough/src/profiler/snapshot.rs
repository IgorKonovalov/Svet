//! Typed in-process profiler snapshots for an embedding editor (`svet-editor`, ADR-0126):
//! [`ClockSample`], [`ClockRing`] (zero-alloc per-frame fallback without `feature = "profiler"`),
//! [`dump_to_snapshot`], and the single-pass direct builder used by `Collector::snapshot_profiler`.

use super::{BUILT, Category, Dump, FrameRecord, RING, gpu};

/// One frame's lightweight wall/CPU/bake/GPU clock sample stored in [`ClockRing`] across all
/// builds (including builds without `feature = "profiler"`, ADR-0126, Plan 0186).
#[derive(Clone, Copy, Debug)]
pub struct ClockSample {
    pub index: u64,
    pub wall_ms: f32,
    pub main_ms: f32,
    pub bake_ms: Option<f32>,
    pub cpu: svet_runtime::profiler::CpuStages,
    pub gpu_ms: Option<[f32; gpu::PASSES]>,
    pub bake_gpu_ms: Option<f32>,
}

/// Bounded 240-frame ring of [`ClockSample`]s with pre-allocated storage (zero heap allocation
/// per pushed frame) so the in-editor `Profiler` tab and floating Timing HUD display frame
/// clocks, CPU stages and GPU pass bars even in builds without `feature = "profiler"` (ADR-0126).
#[derive(Clone, Debug)]
pub struct ClockRing {
    frames: std::collections::VecDeque<ClockSample>,
    latest: Option<ClockSample>,
    paused: bool,
    skip_frames: u8,
}

impl Default for ClockRing {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockRing {
    /// Creates a pre-allocated ring with capacity [`RING`].
    pub fn new() -> Self {
        Self {
            frames: std::collections::VecDeque::with_capacity(RING),
            latest: None,
            paused: false,
            skip_frames: 0,
        }
    }

    /// Pre-allocated ring capacity (stays constant across `push` calls so pushing never
    /// reallocates).
    pub fn capacity(&self) -> usize {
        self.frames.capacity()
    }

    /// Pauses or resumes recording without dropping buffered frames.
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Clears buffered samples and skips the next `skip_frames` pushes (used on fresh capture
    /// start to discard pre-record and idle-wake transition frames).
    pub fn clear_and_skip(&mut self, skip_frames: u8) {
        self.frames.clear();
        self.skip_frames = skip_frames;
    }

    /// Whether recording is currently paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Records `sample` as the newest live sample and (unless paused or skipping wake transition
    /// frames) appends it to the bounded ring, evicting the oldest frame at capacity [`RING`].
    pub fn push(&mut self, sample: ClockSample) {
        self.latest = Some(sample);
        if self.paused {
            return;
        }
        if self.skip_frames > 0 {
            self.skip_frames -= 1;
            return;
        }
        if self.frames.len() == RING {
            self.frames.pop_front();
        }
        self.frames.push_back(sample);
    }

    /// Returns a single-frame [`svet_runtime::profiler::TimingSample`] for the newest pushed
    /// frame (with optional `"egui"` GPU pass appended), never cloning the 240-frame ring
    /// (Plan 0186).
    pub fn latest_timing(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> Option<svet_runtime::profiler::TimingSample> {
        use svet_runtime::profiler::{GpuPassSample, TimingSample};
        let s = self.latest?;
        let mut gpu_passes = Vec::with_capacity(
            usize::from(s.gpu_ms.is_some()) * gpu::PASSES + usize::from(egui_gpu_ms.is_some()),
        );
        if let Some(passes) = s.gpu_ms {
            for (&name, ms) in svet_render::FRAME_PASSES.iter().zip(passes) {
                gpu_passes.push(GpuPassSample::new(name, ms));
            }
        }
        if let Some(egui_ms) = egui_gpu_ms {
            gpu_passes.push(GpuPassSample::new("egui", egui_ms));
        }
        Some(TimingSample {
            index: s.index,
            wall_ms: s.wall_ms,
            main_ms: s.main_ms,
            bake_ms: s.bake_ms,
            cpu: s.cpu,
            gpu_passes,
            bake_gpu_ms: s.bake_gpu_ms,
        })
    }

    /// Converts the ring into a typed [`svet_runtime::profiler::ProfilerSnapshot`], appending
    /// `"egui"` when `egui_gpu_ms` is present.
    pub fn to_snapshot(
        &self,
        egui_gpu_ms: Option<f32>,
        armed_threshold_ms: Option<f32>,
    ) -> svet_runtime::profiler::ProfilerSnapshot {
        use svet_runtime::profiler::{GpuPassSample, ProfilerFrame, ProfilerSnapshot};
        let frames = self
            .frames
            .iter()
            .map(|s| {
                let mut gpu_passes = Vec::with_capacity(
                    usize::from(s.gpu_ms.is_some()) * gpu::PASSES
                        + usize::from(egui_gpu_ms.is_some()),
                );
                if let Some(passes) = s.gpu_ms {
                    for (&name, ms) in svet_render::FRAME_PASSES.iter().zip(passes) {
                        gpu_passes.push(GpuPassSample::new(name, ms));
                    }
                }
                if let Some(egui_ms) = egui_gpu_ms {
                    gpu_passes.push(GpuPassSample::new("egui", egui_ms));
                }
                ProfilerFrame {
                    index: s.index,
                    start_ns: 0,
                    end_ns: (f64::from(s.wall_ms.max(0.0)) * 1e6).round() as i64,
                    wall_ms: s.wall_ms,
                    main_ms: s.main_ms,
                    bake_ms: s.bake_ms,
                    gpu_passes,
                    bake_gpu_ms: s.bake_gpu_ms,
                    allocs: None,
                    scopes: Vec::new(),
                    pose: None,
                }
            })
            .collect();
        ProfilerSnapshot {
            frames,
            threads: Vec::new(),
            frozen: self.paused,
            armed_threshold_ms,
            cpu_scopes_built: BUILT,
            thumbnails: Vec::new(),
            thumb_gpu_ms: None,
        }
    }

    /// Converts buffered clock/GPU samples into a [`Dump`] fallback so `trace.json` and
    /// `tree.txt` can still be written when the puffin collector is absent or empty (Plan 0193).
    pub fn to_dump(&self) -> Dump {
        use super::{Category, FrameRecord, ScopeRecord};
        let mut cursor_ns = 0i64;
        let mut frames = Vec::with_capacity(self.frames.len());
        for s in &self.frames {
            let wall_ns = (f64::from(s.wall_ms.max(0.001)) * 1e6).round() as i64;
            let main_ns = (f64::from(s.main_ms.max(0.0)) * 1e6)
                .round()
                .min(wall_ns as f64) as i64;
            let start_ns = cursor_ns;
            let end_ns = start_ns + wall_ns;
            cursor_ns = end_ns;
            let mut scopes = vec![ScopeRecord {
                tid: 0,
                name: std::sync::Arc::from("frame"),
                cat: Category::App,
                start_ns,
                end_ns: start_ns + main_ns.max(1),
                depth: 0,
            }];
            if let Some(bake_ms) = s.bake_ms
                && bake_ms > 0.0
            {
                let bake_ns = (f64::from(bake_ms) * 1e6).round() as i64;
                scopes.push(ScopeRecord {
                    tid: 1,
                    name: std::sync::Arc::from("bake thread: step"),
                    cat: Category::Engine,
                    start_ns,
                    end_ns: start_ns + bake_ns.max(1),
                    depth: 0,
                });
            }
            frames.push(FrameRecord {
                index: s.index,
                start_ns,
                end_ns,
                scopes,
                gpu_ms: s.gpu_ms.map(|a| a.map(f64::from)),
                bake_gpu_ms: s.bake_gpu_ms.map(f64::from),
                allocs: None,
                counters: Vec::new(),
            });
        }
        let has_bake = self
            .frames
            .iter()
            .any(|s| s.bake_ms.is_some_and(|v| v > 0.0));
        let mut threads = vec![crate::hud::profiler_page::MAIN_THREAD.to_owned()];
        if has_bake {
            threads.push(crate::hud::profiler_page::BAKE_THREAD.to_owned());
        }
        Dump {
            frames,
            threads,
            marks: Vec::new(),
        }
    }
}

/// Converts a collected [`Dump`] into a typed [`svet_runtime::profiler::ProfilerSnapshot`] with
/// wgpu scopes folded into their calling engine scopes, exact `FRAME_PASSES` + optional
/// `"egui"` GPU pass durations, `allocs/frame`, and `gpu` / `gpu bake` timeline lanes
/// (ADR-0126).
pub fn dump_to_snapshot(
    dump: &Dump,
    egui_gpu_ms: Option<f32>,
    frozen: bool,
    armed_threshold_ms: Option<f32>,
) -> svet_runtime::profiler::ProfilerSnapshot {
    let folded = dump.folded();
    let main_tid = folded
        .threads
        .iter()
        .position(|t| t == crate::hud::profiler_page::MAIN_THREAD || t == "Main");
    let bake_tid = folded
        .threads
        .iter()
        .position(|t| t == crate::hud::profiler_page::BAKE_THREAD);

    let mut threads = folded.threads.clone();
    let has_gpu = egui_gpu_ms.is_some() || folded.frames.iter().any(|f| f.gpu_ms.is_some());
    let has_bake_gpu = folded.frames.iter().any(|f| f.bake_gpu_ms.is_some());
    let gpu_tid = has_gpu.then(|| {
        let tid = threads.len() as u32;
        threads.push(gpu::LANE.to_owned());
        tid
    });
    let bake_gpu_tid = has_bake_gpu.then(|| {
        let tid = threads.len() as u32;
        threads.push(gpu::BAKE_LANE.to_owned());
        tid
    });

    let frames = folded
        .frames
        .iter()
        .map(|f| {
            let (mut main_ns, mut bake_ns) = (0i64, 0i64);
            for s in &f.scopes {
                if s.depth == 0 {
                    let dur = (s.end_ns - s.start_ns).max(0);
                    if main_tid == Some(s.tid as usize) {
                        main_ns += dur;
                    } else if bake_tid == Some(s.tid as usize) {
                        bake_ns += dur;
                    }
                }
            }
            frame_to_snapshot_direct(
                f,
                main_tid,
                bake_tid,
                main_ns,
                bake_ns,
                gpu_tid,
                bake_gpu_tid,
                egui_gpu_ms,
                true,
                &mut |_| None,
            )
        })
        .collect();

    svet_runtime::profiler::ProfilerSnapshot {
        frames,
        threads,
        frozen,
        armed_threshold_ms,
        cpu_scopes_built: BUILT,
        thumbnails: Vec::new(),
        thumb_gpu_ms: None,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal single-pass snapshot builder from Collector::ring without intermediate Dump clones"
)]
pub(super) fn frame_to_snapshot_direct(
    f: &FrameRecord,
    main_tid: Option<usize>,
    bake_tid: Option<usize>,
    main_ns: i64,
    bake_ns: i64,
    gpu_tid: Option<u32>,
    bake_gpu_tid: Option<u32>,
    egui_gpu_ms: Option<f32>,
    include_scopes: bool,
    location_of: &mut impl FnMut(&str) -> Option<std::sync::Arc<str>>,
) -> svet_runtime::profiler::ProfilerFrame {
    use svet_runtime::profiler::{GpuPassSample, ProfilerFrame, PuffinScope, ScopeCategory};

    let mut gpu_passes = Vec::with_capacity(
        usize::from(f.gpu_ms.is_some()) * gpu::PASSES + usize::from(egui_gpu_ms.is_some()),
    );
    if let Some(set) = &f.gpu_ms {
        for (&name, &ms) in svet_render::FRAME_PASSES.iter().zip(set) {
            gpu_passes.push(GpuPassSample::new(name, ms as f32));
        }
    }
    if let Some(egui_ms) = egui_gpu_ms {
        gpu_passes.push(GpuPassSample::new("egui", egui_ms));
    }

    let mut scopes = Vec::new();
    if include_scopes {
        let mut folded_depths: Vec<u32> = Vec::new();
        let mut t0 = f.start_ns;
        let mut found_submit = false;
        scopes.reserve(f.scopes.len().min(512) + gpu_passes.len() + 1);
        for s in &f.scopes {
            if !found_submit && s.name.as_ref() == gpu::SUBMIT {
                t0 = s.start_ns;
                found_submit = true;
            }
            while folded_depths.last().is_some_and(|&d| d >= s.depth) {
                folded_depths.pop();
            }
            if s.folds() {
                folded_depths.push(s.depth);
            } else {
                scopes.push(PuffinScope {
                    tid: s.tid,
                    name: std::sync::Arc::clone(&s.name),
                    location: location_of(&s.name),
                    cat: match s.cat {
                        Category::Engine => ScopeCategory::Engine,
                        Category::Wgpu => ScopeCategory::Wgpu,
                        Category::App => ScopeCategory::App,
                        Category::Gpu => ScopeCategory::Gpu,
                    },
                    start_ns: s.start_ns,
                    end_ns: s.end_ns,
                    depth: s.depth - folded_depths.len() as u32,
                });
            }
        }
        if let Some(tid) = gpu_tid
            && !gpu_passes.is_empty()
        {
            let mut sum = 0.0f64;
            let mut start = t0;
            for p in &gpu_passes {
                sum += f64::from(p.ms.max(0.0));
                let end = t0 + (sum * 1e6).round() as i64;
                scopes.push(PuffinScope {
                    tid,
                    name: format!("gpu:{}", p.name).into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: start,
                    end_ns: end,
                    depth: 0,
                });
                start = end;
            }
        }
        if let (Some(tid), Some(ms)) = (bake_gpu_tid, f.bake_gpu_ms) {
            scopes.push(PuffinScope {
                tid,
                name: gpu::BAKE_SPAN.into(),
                location: None,
                cat: ScopeCategory::Gpu,
                start_ns: t0,
                end_ns: t0 + (ms.max(0.0) * 1e6).round() as i64,
                depth: 0,
            });
        }
    }

    let wall_ms = ((f.end_ns - f.start_ns).max(0) as f64 / 1e6) as f32;
    let main_ms = if main_tid.is_some() {
        (main_ns as f64 / 1e6) as f32
    } else {
        wall_ms
    };
    let bake_ms = bake_tid.map(|_| (bake_ns as f64 / 1e6) as f32);

    ProfilerFrame {
        index: f.index,
        start_ns: f.start_ns,
        end_ns: f.end_ns,
        wall_ms,
        main_ms,
        bake_ms,
        gpu_passes,
        bake_gpu_ms: f.bake_gpu_ms.map(|v| v as f32),
        allocs: f.allocs,
        scopes,
        pose: None,
    }
}
