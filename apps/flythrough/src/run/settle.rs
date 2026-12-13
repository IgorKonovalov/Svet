//! `--settled-start` (headless only): a start-up stage after the light pre-roll that holds
//! frame 0 back until the world holds still under a still camera. It steps the stream
//! (update, poll, apply, sync) until full residency (nothing queued or in flight on the
//! streamer, nothing pending on the mirror), then the stream and the live queue in lockstep
//! until the queue reads idle ([`drain_idle`]: no job open or pending, no coarse block left to
//! refine) on [`IDLE_STEPS`] steps in a row with residency still full, then computes the sun
//! term's stale tiles, so frame 0's pass has none. It ends by that state, however many steps
//! it takes; when no counter of the work moves ([`Run::progress_mark`]: the streamer's, the
//! mirror's, the far field's and the queue's) for [`SETTLE_STALL`] of wall time it records
//! the session's failure, so the run exits non-zero and no unsettled frame is drawn. The
//! bound is on wall time, not steps, because a step spins in about a millisecond whatever the
//! machine's load while the workers' generation slows with it. The queue bakes at the drain's
//! [`PRE_ROLL_DRAIN_MS`] a step while it settles, then the run's budget returns.
//!
//! Under `--settle-far` full residency also waits for the far field: no clip job queued or in
//! flight on the streamer and no clip chunk pending on the mirror. When the far field's quad
//! pool or record list is full, its pending chunks are deferred on every sync and never land:
//! with the streamer and the near mirror idle, a sync deferred and nothing uploaded on
//! [`FAR_STALL_SYNCS`] steps in a row ([`Watch::far_stalled`]), the settle stops waiting for
//! the far field and settles the rest. It then prints `settled far:` with each level's
//! resident clip chunks against its ball, `unsettled, N deferred (pool full)` first after
//! that stall and `unsettled` when a level is short of its ball; the run report's `settle`
//! reads `settled`, `far unsettled` or `failed`.

use crate::app::ms_since;
use crate::edits::voxel_of;
use crate::now;
use crate::run::Run;
use crate::run::queue::{PRE_ROLL_DRAIN_MS, drain_idle};
use std::time::{Duration, Instant};
use svet_app::Gpu;
use svet_render::wgpu;

/// Wall time the settle goes on with no counter of the work moving before it fails: a bound on
/// a stage that waits for something that never comes, not a reading of how long a settle
/// takes (the ruins at High take about 76 s of steps to residency on the RTX 3080 Laptop,
/// each moving).
pub(crate) const SETTLE_STALL: Duration = Duration::from_secs(30);

/// Steps in a row, with the streamer and the near mirror idle, whose sync deferred the far
/// field's uploads and uploaded none, before the settle stops waiting for the far field: a
/// step's sync retries the deferred chunks, so a pool with room clears a stall in one.
pub(crate) const FAR_STALL_SYNCS: u32 = 64;

/// Queue steps in a row that must read idle, residency full on each: a step that opens no job
/// may be followed by one that lists a chunk the last sync made ready.
pub(crate) const IDLE_STEPS: u32 = 3;

/// The settle between steps.
#[derive(Debug, Default)]
pub(crate) struct Settle {
    /// Steps while residency was not full, and steps of the queue after it was.
    residency_steps: u64,
    queue_steps: u64,
    /// Queue steps in a row read idle.
    idle_run: u32,
    began: Option<Instant>,
    watch: Watch,
    /// The far field's pending chunks when it stalled; residency then leaves it out.
    far_stalled: Option<u64>,
}

impl Settle {
    fn steps(&self) -> u64 {
        self.residency_steps + self.queue_steps
    }
}

/// The far field after a step's sync, as [`Watch::far_stalled`] reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FarRead {
    /// Nothing queued or in flight on the streamer, near or clip, and no near chunk pending on
    /// the mirror.
    pub(crate) idle: bool,
    /// Clip chunks, remeshes and column tiles waiting on the mirror.
    pub(crate) pending: u64,
    /// Clip chunks uploaded since the mirror started.
    pub(crate) uploaded: u64,
    /// Syncs whose clip uploads stopped at a full record list or quad pool.
    pub(crate) deferred_syncs: u64,
}

/// What the settle has seen move: the last progress mark and when it changed, and the far
/// field's last read with its run of stalled steps.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    mark: Vec<u64>,
    moved_at: Option<Instant>,
    far: Option<FarRead>,
    far_run: u32,
}

impl Watch {
    /// Whether nothing has moved for [`SETTLE_STALL`] at `now`, given the step's `mark`: any
    /// change of it from the last step's is progress and starts the wait again.
    pub(crate) fn stuck(&mut self, mark: &[u64], now: Instant) -> bool {
        if self.moved_at.is_none() || self.mark != mark {
            self.mark.clear();
            self.mark.extend_from_slice(mark);
            self.moved_at = Some(now);
            return false;
        }
        self.moved_at
            .is_some_and(|at| now.saturating_duration_since(at) >= SETTLE_STALL)
    }

    /// Whether the far field has stalled after the step that read `r`: the streamer and the
    /// near mirror idle, chunks pending, the sync deferred (its count up since the last step)
    /// and nothing uploaded, on [`FAR_STALL_SYNCS`] steps in a row.
    pub(crate) fn far_stalled(&mut self, r: FarRead) -> bool {
        let stalled = self.far.is_some_and(|last| {
            r.idle
                && r.pending > 0
                && r.deferred_syncs > last.deferred_syncs
                && r.uploaded == last.uploaded
        });
        self.far = Some(r);
        self.far_run = if stalled { self.far_run + 1 } else { 0 };
        self.far_run >= FAR_STALL_SYNCS
    }
}

/// Whether the settle ends after a queue step: `idle` (the step's queue read idle, or the run
/// has no queue) on [`IDLE_STEPS`] steps in a row, counted in `run`.
pub(crate) fn settled_after(run: &mut u32, idle: bool) -> bool {
    *run = if idle { *run + 1 } else { 0 };
    *run >= IDLE_STEPS
}

impl Run {
    /// Whether the streamed world is fully resident now (always on the bounded level, whose
    /// upload ended before the pre-roll); the far field counts under `--settle-far` unless
    /// `far_stalled`.
    pub(crate) fn resident_now(&self, far_stalled: bool) -> bool {
        let (Some(stream), Some(gfx)) = (self.stream.as_ref(), self.gfx.as_ref()) else {
            return true;
        };
        let far_idle = |st: &svet_world::stream::StreamStats| {
            !self.args.settle_far
                || far_stalled
                || (st.queued_clip == 0
                    && st.clip_in_flight == 0
                    && svet_render::debug::far_stats(&gfx.mirror).is_none_or(|f| f.pending == 0))
        };
        stream
            .stats
            .is_some_and(|st| st.in_flight == 0 && st.queued == 0 && far_idle(&st))
            && gfx.mirror.pending_chunks() == 0
    }

    /// The counters a step of the settle moves when it or the workers do work: the streamer's
    /// generations, residents and queues, the mirror's pending chunks, the far field's pending
    /// and written counts, and the queue's baked chunks, samples and open work.
    fn progress_mark(&self) -> Vec<u64> {
        let mut m = Vec::with_capacity(24);
        if let Some(st) = self.stream.as_ref().and_then(|s| s.stats) {
            m.extend([
                st.generated_chunks,
                st.restored_chunks,
                st.generated_clip,
                st.resident_full as u64,
                st.resident_lod as u64,
                st.queued as u64,
                st.in_flight as u64,
                st.queued_clip as u64,
                st.clip_in_flight as u64,
            ]);
            m.extend(st.resident_clip.iter().map(|&n| n as u64));
        }
        if let Some(gfx) = self.gfx.as_ref() {
            m.push(gfx.mirror.pending_chunks() as u64);
            if let Some(f) = svet_render::debug::far_stats(&gfx.mirror) {
                m.extend([f.pending, f.uploaded, f.meshed, f.columns_written]);
            }
        }
        if let Some(q) = self.queue.stats {
            m.extend([
                q.baked,
                q.total_samples,
                q.jobs,
                q.coarse,
                q.provisional,
                q.depth,
            ]);
        }
        m
    }

    /// The far field as [`Watch::far_stalled`] reads it; `None` without `--settle-far` or a
    /// far field.
    fn far_read(&self) -> Option<FarRead> {
        if !self.args.settle_far {
            return None;
        }
        let st = self.stream.as_ref()?.stats?;
        let gfx = self.gfx.as_ref()?;
        let f = svet_render::debug::far_stats(&gfx.mirror)?;
        Some(FarRead {
            idle: st.queued == 0
                && st.in_flight == 0
                && st.queued_clip == 0
                && st.clip_in_flight == 0
                && gfx.mirror.pending_chunks() == 0,
            pending: f.pending,
            uploaded: f.uploaded,
            deferred_syncs: f.deferred_syncs,
        })
    }

    /// `settled far: levels 2023 2023 2023 of 2023`, `unsettled, N deferred (pool full)` first
    /// when the far field stalled with `N` chunks pending ([`Watch::far_stalled`]),
    /// `unsettled` first when a level holds fewer clip chunks than its ball; `None` with no far
    /// field streamed.
    fn settled_far_line(&self, far_stalled: Option<u64>) -> Option<String> {
        let stream = self.stream.as_ref()?;
        let clip = stream.streamer.config().residency.clip?;
        let st = stream.streamer.stats();
        let ball = svet_world::stream::chunks_in_ball(clip.r_clip) as usize;
        let resident = &st.resident_clip[..usize::from(clip.levels)];
        let short = resident.iter().any(|&n| n < ball);
        let state = match far_stalled {
            Some(n) => format!("unsettled, {n} deferred (pool full), "),
            None if short => "unsettled, ".to_owned(),
            None => String::new(),
        };
        Some(format!(
            "settled far: {state}levels {resident:?} of {ball}, mirror {:?}",
            self.gfx
                .as_ref()
                .and_then(|g| svet_render::debug::far_stats(&g.mirror))
                .map(|f| (f.cells, f.solid, f.air, f.quads, f.pool_quads))
        ))
    }

    /// One step of the settle; `true` once it has ended, settled (the `settled:` line printed)
    /// or failed (the failure recorded).
    pub(crate) fn settle_step(&mut self, gpu: &Gpu, s: &mut Settle) -> bool {
        let began = *s.began.get_or_insert_with(|| {
            if let Some(gfx) = self.gfx.as_mut() {
                let slice = svet_render::bake::Slice {
                    waiting_ms: PRE_ROLL_DRAIN_MS,
                    ..self.args.bake.slice
                };
                gfx.apply(|s| s.bake.slice = slice);
            }
            self.queue.settling = true;
            now()
        });
        if s.watch.stuck(&self.progress_mark(), now()) {
            let line = format!(
                "settled start: not settled, nothing moved for {} s, after {} steps ({} to residency, {} of the queue), {:.0} ms: {}",
                SETTLE_STALL.as_secs(),
                s.steps(),
                s.residency_steps,
                s.queue_steps,
                ms_since(began),
                self.settle_counts()
            );
            println!("{line}");
            self.failure.set(line);
            self.settle_end = Some("failed");
            return self.end_settle();
        }
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        if self.stream.is_some() {
            if let Err(e) = self.stream_step(&mut enc) {
                self.failure.set(format!("mirror sync failed: {e}"));
                self.settle_end = Some("failed");
                return self.end_settle();
            }
        } else if let Some(gfx) = self.gfx.as_mut() {
            gfx.mirror.set_focus(voxel_of(self.fly.camera.position));
            if let Err(e) = gfx.mirror.sync(&self.world, &mut enc) {
                self.failure.set(format!("mirror sync failed: {e}"));
                self.settle_end = Some("failed");
                return self.end_settle();
            }
        }
        if s.far_stalled.is_none()
            && let Some(r) = self.far_read()
            && s.watch.far_stalled(r)
        {
            println!(
                "settled far: stalled after {} steps, {} pending deferred on {FAR_STALL_SYNCS} syncs in a row with nothing uploaded (pool full); settling the rest",
                s.steps(),
                r.pending
            );
            s.far_stalled = Some(r.pending);
        }
        let far_stalled = s.far_stalled.is_some();
        if !self.resident_now(far_stalled) {
            gpu.queue.submit([enc.finish()]);
            s.residency_steps += 1;
            s.idle_run = 0;
            // The streamer's workers run meanwhile; the step yields to them as the near
            // residency's does.
            std::thread::sleep(Duration::from_millis(1));
            return false;
        }
        let enc = self.step_bake_queue(gpu, enc);
        gpu.queue.submit([enc.finish()]);
        s.queue_steps += 1;
        if self.queue.failed {
            self.failure
                .set("settled start: the bake queue failed".to_owned());
            self.settle_end = Some("failed");
            return self.end_settle();
        }
        let has_queue = self
            .gfx
            .as_ref()
            .is_some_and(|g| g.frame.light().bake_queue().is_some());
        let idle = !has_queue || self.queue.stats.is_some_and(|st| drain_idle(&st));
        if !settled_after(&mut s.idle_run, idle && self.resident_now(far_stalled)) {
            return false;
        }
        // The sun term (ADR-0112) run to empty again: the tops the residency wrote after the
        // far field's placement's drain staled tiles the pass would otherwise compute over the first frames.
        let p = self.fly.camera.position;
        let sun = self.gfx.as_mut().map_or(0, |g| {
            g.frame.drain_sun_terms(&g.mirror, [p.x, p.y, p.z]).tiles
        });
        println!(
            "settled: {} after {} steps ({} to residency, {} of the queue), {:.0} ms; the sun term drained {sun} tiles",
            self.settle_counts(),
            s.steps(),
            s.residency_steps,
            s.queue_steps,
            ms_since(began)
        );
        if self.args.settle_far
            && let Some(line) = self.settled_far_line(s.far_stalled)
        {
            println!("{line}");
        }
        // The far field's uploads a step (Plan 0139 Phase 1's reading).
        #[cfg(feature = "far-read")]
        if let Some(f) = self
            .gfx
            .as_ref()
            .and_then(|g| svet_render::debug::far_stats(&g.mirror))
        {
            println!(
                "far read settle: {} steps, uploads {} ({:.2} a step), meshed on the render thread {}, columns {}, syncs stopped [time, bytes] {:?}, deferred {}",
                s.steps(),
                f.uploaded,
                f.uploaded as f64 / s.steps().max(1) as f64,
                f.meshed,
                f.columns_written,
                f.stopped,
                f.deferred_syncs
            );
        }
        self.settle_end = Some(if far_stalled {
            "far unsettled"
        } else {
            "settled"
        });
        self.end_settle()
    }

    /// The settle's counts: the streamer's full and LOD-only chunks (the bounded level's
    /// mirrored chunks), the queue's jobs, chunks to refine and provisional chunks.
    fn settle_counts(&self) -> String {
        let (full, lod) = match (self.stream.as_ref(), self.gfx.as_ref()) {
            (Some(stream), _) => stream
                .stats
                .map_or((0, 0), |st| (st.resident_full, st.resident_lod)),
            (None, _) => (self.world.stats().chunks, 0),
        };
        let st = self.queue.stats.unwrap_or_default();
        format!(
            "{full} full, {lod} lod chunks, {} jobs, {} to refine, {} provisional",
            st.jobs, st.coarse, st.provisional
        )
    }

    /// The run's own bake slice back and the queue's lines on; `true` (the settle has ended).
    fn end_settle(&mut self) -> bool {
        if let Some(gfx) = self.gfx.as_mut() {
            let slice = self.args.bake.slice;
            gfx.apply(|s| s.bake.slice = slice);
        }
        self.queue.settling = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{FAR_STALL_SYNCS, FarRead, IDLE_STEPS, SETTLE_STALL, Watch, settled_after};
    use std::time::Duration;

    /// The settle ends on the third idle step in a row; a busy step starts the count again.
    #[test]
    fn the_settle_ends_after_idle_steps_in_a_row() {
        assert_eq!(IDLE_STEPS, 3);
        let mut run = 0;
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, false));
        assert_eq!(run, 0);
        assert!(!settled_after(&mut run, true));
        assert!(!settled_after(&mut run, true));
        assert!(settled_after(&mut run, true));
    }

    /// A step's time on the ruins at High: about 1.8 ms on the RTX 3080 Laptop.
    const STEP: Duration = Duration::from_micros(1800);

    /// Residency that keeps moving goes on past 50 000 steps (the ruins at High
    /// take about 42 000 to residency alone), whatever the wall time: 60 000 steps, a chunk
    /// generated every third, about 108 s.
    #[test]
    fn progress_keeps_the_settle_going_past_fifty_thousand_steps() {
        let t0 = crate::now();
        let mut w = Watch::default();
        for i in 0..60_000_u64 {
            let mark = [i / 3, 17_077, 0];
            assert!(!w.stuck(&mark, t0 + STEP * i as u32), "step {i}");
        }
    }

    /// With no counter moving the settle fails once [`SETTLE_STALL`] has passed since the last
    /// move, not before; a move starts the wait again.
    #[test]
    fn a_settle_with_nothing_moving_fails_after_its_stall_time() {
        assert_eq!(SETTLE_STALL, Duration::from_secs(30));
        let t0 = crate::now();
        let mut w = Watch::default();
        let mark = [5, 17_077, 40_700];
        assert!(!w.stuck(&mark, t0));
        assert!(!w.stuck(&mark, t0 + SETTLE_STALL - STEP));
        assert!(!w.stuck(&[6, 17_077, 40_700], t0 + SETTLE_STALL));
        assert!(!w.stuck(&[6, 17_077, 40_700], t0 + 2 * SETTLE_STALL - STEP));
        assert!(w.stuck(&[6, 17_077, 40_700], t0 + 2 * SETTLE_STALL));
    }

    /// A far field whose pool is full: the streamer idle, 5406 chunks pending (the ruins at
    /// High), each sync deferred and nothing uploaded. It stalls on the
    /// [`FAR_STALL_SYNCS`]th such step after the first read, not before.
    #[test]
    fn a_far_field_deferred_on_every_sync_stalls() {
        assert_eq!(FAR_STALL_SYNCS, 64);
        let mut w = Watch::default();
        let read = |k: u64| FarRead {
            idle: true,
            pending: 5406,
            uploaded: 131_000,
            deferred_syncs: 2241 + k,
        };
        assert!(!w.far_stalled(read(0)));
        for k in 1..u64::from(FAR_STALL_SYNCS) {
            assert!(!w.far_stalled(read(k)), "step {k}");
        }
        assert!(w.far_stalled(read(u64::from(FAR_STALL_SYNCS))));
    }

    /// Deferred syncs while the streamer is busy, or with uploads still landing, are no stall:
    /// either starts the run again.
    #[test]
    fn a_busy_streamer_or_a_landing_upload_is_no_far_stall() {
        let mut w = Watch::default();
        let mut r = FarRead {
            idle: true,
            pending: 900,
            uploaded: 100,
            deferred_syncs: 0,
        };
        assert!(!w.far_stalled(r));
        for k in 1..=10 * u64::from(FAR_STALL_SYNCS) {
            r.deferred_syncs += 1;
            // Every tenth step the streamer has a job in flight, or an upload lands.
            match k % 10 {
                0 => r.idle = false,
                5 => r.uploaded += 1,
                _ => r.idle = true,
            }
            assert!(!w.far_stalled(r), "step {k}");
        }
    }

    /// A clean drain: uploads land with each sync until nothing is pending, then the syncs
    /// defer nothing. It never stalls, the far field and the general wait alike, and the
    /// queue's idle steps end the settle.
    #[test]
    fn a_far_field_that_drains_settles() {
        let t0 = crate::now();
        let mut w = Watch::default();
        let mut r = FarRead {
            idle: true,
            pending: 2000,
            uploaded: 0,
            deferred_syncs: 0,
        };
        let mut step = 0_u32;
        while r.pending > 0 {
            r.pending -= 10;
            r.uploaded += 10;
            assert!(!w.far_stalled(r));
            assert!(!w.stuck(&[r.pending, r.uploaded], t0 + STEP * step));
            step += 1;
        }
        let mut idle_run = 0;
        let mut ended = false;
        for _ in 0..IDLE_STEPS {
            assert!(!w.far_stalled(r));
            assert!(!w.stuck(&[r.pending, r.uploaded], t0 + STEP * step));
            ended = settled_after(&mut idle_run, true);
            step += 1;
        }
        assert!(ended);
    }
}
