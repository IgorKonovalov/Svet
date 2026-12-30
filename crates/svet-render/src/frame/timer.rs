//! The pass timer: timestamp pairs a frame's passes write, resolved and read back.

use super::*;

/// Bytes one resolved timestamp occupies: a `u64` tick count.
pub(super) const QUERY_BYTES: u64 = 8;

/// GPU durations of one or more passes through a query set of two timestamps per pass: pass
/// `i` writes its start and end into timestamps `2 i` and `2 i + 1`, [`PassTimer::resolve`]
/// copies them out after the passes into a `ReadbackRing`, [`PassTimer::try_read_all_ms`]
/// hands over the newest set that has finished without waiting, and
/// [`PassTimer::read_all_ms`] waits for the last.
///
/// The resolve buffer (`QUERY_RESOLVE | COPY_SRC`) and the ring's buffers (`COPY_DST |
/// MAP_READ`) are separate because wgpu forbids one buffer carrying both usages. One query set
/// and one resolve buffer serve every frame: the queue runs a frame's resolve and copy before
/// the next frame's passes write the queries again. The timestamp period is read off the queue
/// once, at construction, and the timer keeps the device it was made on for its reads
/// (ADR-0105).
pub struct PassTimer {
    pub(super) device: wgpu::Device,
    pub(super) queries: wgpu::QuerySet,
    pub(super) resolve: wgpu::Buffer,
    pub(super) ring: ReadbackRing,
    /// The newest copy [`PassTimer::try_read_all_ms`] handed over, plus one; 0 before any.
    pub(super) handed: std::sync::atomic::AtomicU64,
    /// Nanoseconds per timestamp tick.
    pub(super) period_ns: f32,
    pub(super) passes: u32,
    /// Bit `i` set when pass `i` took timestamp writes since the last [`PassTimer::resolve`];
    /// [`PassTimer::resolve`] copies only contiguous written runs so unwritten queries are never
    /// passed to `resolve_query_set` (`VUID-vkCmdCopyQueryPoolResults-None-08752`, Plan 0151 Phase 5).
    pub(super) written: std::sync::atomic::AtomicU64,
    /// When `true`, [`Frame::encode`] runs coalesced `record_passes_untimed` and stamps only query
    /// `0` at the first recorded pass start and query `1` at the final recorded pass end
    /// (`Plan 0218` Phase 3).
    pub(super) whole_frame: std::sync::atomic::AtomicBool,
    /// Tracks whether query `0` has been stamped during the current whole-frame encode.
    pub(super) whole_frame_open: std::sync::atomic::AtomicBool,
    /// Bit `(copy_idx & 63)` records whether resolved copy `copy_idx` ran in `whole_frame` mode so
    /// in-flight `ReadbackRing` sets stay tagged across `F2`/`F3` mode toggles.
    pub(super) whole_history: std::sync::atomic::AtomicU64,
    /// Reads that waited on the GPU so far ([`PassTimer::read_all_ms`]).
    pub(super) blocking_reads: std::sync::atomic::AtomicU64,
}

impl PassTimer {
    /// A timer of one pass, or `None` when the device lacks `Features::TIMESTAMP_QUERY` (the
    /// software adapter among them), so a caller there gets no timer rather than a validation
    /// error.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        Self::with_passes(device, queue, 1)
    }

    /// A timer of `passes` passes (`<= 64`), such as [`Frame::encode`]'s [`FRAME_PASSES`]; `None`
    /// as [`PassTimer::new`].
    pub fn with_passes(device: &wgpu::Device, queue: &wgpu::Queue, passes: u32) -> Option<Self> {
        assert!(
            passes <= 64,
            "PassTimer supports at most 64 passes, got {passes}"
        );
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let ring_bytes = 2 * QUERY_BYTES * u64::from(passes);
        // Each contiguous written run `[start..end)` resolves at 256-byte aligned offset
        // `start * QUERY_RESOLVE_BUFFER_ALIGNMENT` so disjoint runs never collide and satisfy wgpu
        // resolve alignment.
        let resolve_bytes = u64::from(passes).max(1) * wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;
        Some(Self {
            device: device.clone(),
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass timer"),
                ty: wgpu::QueryType::Timestamp,
                count: 2 * passes,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass timer resolve"),
                size: resolve_bytes,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            ring: ReadbackRing::new(device, "pass timer readback", ring_bytes),
            handed: std::sync::atomic::AtomicU64::new(0),
            period_ns: queue.get_timestamp_period(),
            passes,
            written: std::sync::atomic::AtomicU64::new(0),
            whole_frame: std::sync::atomic::AtomicBool::new(false),
            whole_frame_open: std::sync::atomic::AtomicBool::new(false),
            whole_history: std::sync::atomic::AtomicU64::new(0),
            blocking_reads: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Toggles whole-frame 2-timestamp mode (query 0 at first pass start, query 1 at final pass
    /// end around coalesced `record_passes_untimed`) vs per-pass timestamp pairs.
    pub fn set_whole_frame(&self, whole_frame: bool) {
        self.whole_frame
            .store(whole_frame, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether this timer records a 2-timestamp whole-frame bracket in slot `0`.
    pub fn whole_frame(&self) -> bool {
        self.whole_frame.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether the resolved set `age` copies behind the newest recorded copy ran in
    /// [`Self::whole_frame`] mode.
    pub fn copy_was_whole_frame(&self, age: u64) -> bool {
        let copies = self.ring.lock().copies;
        if copies <= age {
            return false;
        }
        let at = copies - 1 - age;
        (self
            .whole_history
            .load(std::sync::atomic::Ordering::Relaxed)
            >> (at & 63))
            & 1
            != 0
    }

    pub(super) fn begin_whole_frame_render(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        assert!(self.passes > 0, "whole-frame timer needs at least 1 pass");
        self.whole_frame_open
            .store(true, std::sync::atomic::Ordering::Relaxed);
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: None,
        }
    }

    pub(super) fn compute_whole_frame(
        &self,
        is_last: bool,
    ) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        assert!(self.passes > 0, "whole-frame timer needs at least 1 pass");
        let is_first = !self
            .whole_frame_open
            .swap(true, std::sync::atomic::Ordering::Relaxed);
        if !is_first && !is_last {
            return None;
        }
        if is_last
            && self
                .whole_frame_open
                .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            self.written
                .fetch_or(1u64 << 0, std::sync::atomic::Ordering::Relaxed);
        }
        Some(wgpu::ComputePassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: is_first.then_some(0),
            end_of_pass_write_index: is_last.then_some(1),
        })
    }

    pub(super) fn end_whole_frame_render(&self) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        if !self
            .whole_frame_open
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return None;
        }
        self.written
            .fetch_or(1u64 << 0, std::sync::atomic::Ordering::Relaxed);
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: None,
            end_of_pass_write_index: Some(1),
        })
    }

    /// The passes the timer brackets.
    pub fn passes(&self) -> u32 {
        self.passes
    }

    /// How many reads waited on the GPU so far: [`PassTimer::read_all_ms`] and
    /// [`PassTimer::read_ms`] each count one.
    pub fn blocking_reads(&self) -> u64 {
        self.blocking_reads
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The timestamp writes for a compute pass timed as pass 0.
    pub fn writes(&self) -> wgpu::ComputePassTimestampWrites<'_> {
        self.writes_at(0)
    }

    /// The timestamp writes for a compute pass timed as pass `i`.
    pub fn writes_at(&self, i: u32) -> wgpu::ComputePassTimestampWrites<'_> {
        assert!(i < self.passes, "pass {i} of {}", self.passes);
        self.written
            .fetch_or(1u64 << i, std::sync::atomic::Ordering::Relaxed);
        wgpu::ComputePassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(2 * i),
            end_of_pass_write_index: Some(2 * i + 1),
        }
    }

    /// The timestamp writes for a render pass timed as pass `i`.
    pub fn render_writes_at(&self, i: u32) -> wgpu::RenderPassTimestampWrites<'_> {
        assert!(i < self.passes, "pass {i} of {}", self.passes);
        self.written
            .fetch_or(1u64 << i, std::sync::atomic::Ordering::Relaxed);
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(2 * i),
            end_of_pass_write_index: Some(2 * i + 1),
        }
    }

    /// The timestamp writes for a render pass timed as pass 0, such as the HUD overlay's.
    pub fn render_writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        self.render_writes_at(0)
    }

    /// Records the resolve of every written timestamp run and their copy into the ring; unwritten
    /// slots read back as `0.0 ms` without resolving unwritten queries. Call after the timed
    /// passes, in the same or a later encoder, and submit it before the next read.
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        self.whole_frame_open
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let was_whole = self.whole_frame();
        let mask = self.written.swap(0, std::sync::atomic::Ordering::Relaxed);
        let mut runs = [(0u32, 0u32); 64];
        let mut n_runs = 0usize;
        let mut i = 0u32;
        while i < self.passes {
            if mask & (1u64 << i) == 0 {
                i += 1;
                continue;
            }
            let start = i;
            while i < self.passes && mask & (1u64 << i) != 0 {
                i += 1;
            }
            let dst = u64::from(start) * wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;
            encoder.resolve_query_set(&self.queries, (2 * start)..(2 * i), &self.resolve, dst);
            runs[n_runs] = (start, i);
            n_runs += 1;
        }
        let all_mask = if self.passes == 64 {
            u64::MAX
        } else {
            (1u64 << self.passes) - 1
        };
        if let Some(at) = self.ring.copy_with(encoder, |enc, dst_buf| {
            if mask != all_mask {
                enc.clear_buffer(dst_buf, 0, None);
            }
            for &(start, end) in &runs[..n_runs] {
                let src_off = u64::from(start) * wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;
                let dst_off = u64::from(2 * start) * QUERY_BYTES;
                let len = u64::from(2 * (end - start)) * QUERY_BYTES;
                enc.copy_buffer_to_buffer(&self.resolve, src_off, dst_buf, dst_off, len);
            }
        }) {
            let bit = 1u64 << (at & 63);
            if was_whole {
                self.whole_history
                    .fetch_or(bit, std::sync::atomic::Ordering::Relaxed);
            } else {
                self.whole_history
                    .fetch_and(!bit, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    fn collect_all_ms_aged(&self) -> Option<(Vec<f64>, u64)> {
        let (ms, age) = self.ring.collect_with(|b| self.to_ms(b))?;
        let next = self.ring.lock().copies - age;
        let handed = self
            .handed
            .fetch_max(next, std::sync::atomic::Ordering::Relaxed);
        (next > handed).then_some((ms, age))
    }

    fn collect_ms(&self) -> Option<f64> {
        self.collect_all_ms_aged().map(|(ms, _)| ms[0])
    }

    /// Milliseconds of pass 0 of the last resolve, waiting; see [`PassTimer::read_all_ms`].
    pub fn read_ms(&self) -> f64 {
        self.read_all_ms()[0]
    }

    /// Milliseconds of pass 0 of the newest finished resolve, without waiting; see
    /// [`PassTimer::try_read_all_ms`].
    pub fn try_read_ms(&self) -> Option<f64> {
        self.try_read_all_ms().map(|ms| ms[0])
    }

    /// Milliseconds between each pass's two timestamps of the last resolve, by pass; zero
    /// when they are out of order, and every pass zero before any resolve. Blocks until the
    /// GPU has finished the submission that resolved them, and counts in
    /// [`PassTimer::blocking_reads`].
    pub fn read_all_ms(&self) -> Vec<f64> {
        self.blocking_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.ring
            .read(&self.device, |b| self.to_ms(b))
            .map_or_else(|| vec![0.0; self.passes as usize], |(ms, _)| ms)
    }

    /// As [`PassTimer::read_all_ms`] for the newest resolve that has finished on the GPU,
    /// without waiting: a non-blocking poll, then the set if it is newer than the last this
    /// call handed over, else `None` (none finished yet, or none new since). With the GPU
    /// keeping up the set is one or two frames old.
    pub fn try_read_all_ms(&self) -> Option<Vec<f64>> {
        self.try_read_all_ms_aged().map(|(ms, _)| ms)
    }

    /// As [`PassTimer::try_read_all_ms`], with the set's age in resolves: 0 for the last
    /// [`PassTimer::resolve`] recorded, 1 for the one before it.
    pub fn try_read_all_ms_aged(&self) -> Option<(Vec<f64>, u64)> {
        let (ms, age) = self.ring.try_read(&self.device, |b| self.to_ms(b))?;
        let next = self.ring.lock().copies - age;
        let handed = self
            .handed
            .fetch_max(next, std::sync::atomic::Ordering::Relaxed);
        (next > handed).then_some((ms, age))
    }

    /// Milliseconds by pass from a resolve's timestamp bytes.
    pub(super) fn to_ms(&self, bytes: &[u8]) -> Vec<f64> {
        let t: &[u64] = bytemuck::cast_slice(bytes);
        t.chunks(2)
            .map(|p| p[1].saturating_sub(p[0]) as f64 * f64::from(self.period_ns) / 1.0e6)
            .collect()
    }

    /// Coalesces `frame`'s exposure readback and the optional frame and HUD pass timers behind
    /// one non-blocking `device.poll(PollType::Poll)` (Plan 0151 Phase 5). When `exact_frame` is
    /// true, waits for `frame_timer`'s newest resolve instead. Returns `(exposure, pass_ms,
    /// pass_age, hud_ms)`.
    pub fn poll_readbacks(
        frame: &Frame,
        frame_timer: Option<&PassTimer>,
        hud_timer: Option<&PassTimer>,
        exact_frame: bool,
    ) -> (Option<ExposureReadout>, Option<Vec<f64>>, u64, Option<f64>) {
        frame.exposure.request_readout_maps();
        if !exact_frame && let Some(t) = frame_timer {
            t.ring.request_maps();
        }
        if let Some(t) = hud_timer {
            t.ring.request_maps();
        }
        let _ = frame.device.poll(wgpu::PollType::Poll);
        let exposure = frame.exposure.collect_readout();
        let (passes, age) = match frame_timer.and_then(|t| {
            if exact_frame {
                Some((t.read_all_ms(), 0))
            } else {
                t.collect_all_ms_aged()
            }
        }) {
            Some((ms, age)) => (Some(ms), age),
            None => (None, 0),
        };
        let hud_ms = hud_timer.and_then(PassTimer::collect_ms);
        (exposure, passes, age, hud_ms)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_mask_handles_up_to_64_passes() {
        let mask_of = |passes: u32| -> u64 {
            if passes == 64 {
                u64::MAX
            } else {
                (1u64 << passes) - 1
            }
        };
        assert_eq!(mask_of(0), 0);
        assert_eq!(mask_of(1), 1);
        assert_eq!(mask_of(32), u64::from(u32::MAX));
        assert_eq!(mask_of(63), (1u64 << 63) - 1);
        assert_eq!(mask_of(64), u64::MAX);
    }
}
