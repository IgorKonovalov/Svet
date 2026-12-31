//! `--settled-start` (headless only): a start-up stage after the light pre-roll that holds
//! frame 0 back until the world holds still under a still camera. It steps the stream
//! (update, poll, apply, sync) until full residency (nothing queued or in flight on the
//! streamer, nothing pending on the mirror), then the stream and the live queue in lockstep
//! until the queue reads idle (no job open or pending, no openable chunk left to bake or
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
use crate::report::TakeLine;
use crate::run::Run;
use crate::run::queue::PRE_ROLL_DRAIN_MS;
use std::time::{Duration, Instant};
use svet_app::Gpu;
use svet_render::wgpu;
use svet_runtime::startup::settle_progress_mark;
pub(crate) use svet_runtime::startup::{FAR_STALL_SYNCS, FarRead, SETTLE_STALL, Settle};
#[cfg(test)]
use svet_runtime::startup::{IDLE_STEPS, Watch, settled_after};

/// Queue steps before a quiet queue (`border_blocked_quiet`) with cached border blockers
/// (`QUEUE_RECHECK = 30`) counts as idle: past one full recheck cycle with zero openable work.
const BORDER_BLOCKED_STEPS: u64 = 32;

/// Whether the queue has no active, fading, dig, reach, key-rebake, unbaked, in-view-waiting
/// or submitted work this step (`st`), and no pending edit boxes: only chunks permanently
/// blocked on nonresident neighbors outside the residency sphere (or coarse records already at
/// their target tier) can remain.
fn border_blocked_quiet(
    st: &svet_render::bake::QueueStats,
    boxes_waiting: bool,
    pool_border_blocked: bool,
) -> bool {
    !boxes_waiting
        && st.jobs == 0
        && st.fading == 0
        && st.digs == 0
        && st.reach == 0
        && st.keys == 0
        && (st.unbaked == 0 || pool_border_blocked)
        && (st.drain_waiting == 0 || pool_border_blocked)
        && st.submitted == 0
        && st.samples == 0
}

/// Offline path take readings gathered across `--take DIR`'s frames (ADR-0120).
#[derive(Debug, Default)]
pub(crate) struct TakeRun {
    pub(crate) began: Option<Instant>,
    /// Settle steps taken before the frame about to be drawn (`Stage::Settle` for frame 0,
    /// `Run::settle_take_frame` for subsequent frames).
    pub(crate) pending_steps: u32,
    pub(crate) settle_steps: Vec<u32>,
    pub(crate) residency: Vec<String>,
}

impl TakeRun {
    pub(crate) fn line(&self) -> TakeLine {
        TakeLine {
            frames: self.settle_steps.len() as u32,
            wall_s: self.began.map_or(0.0, |b| ms_since(b) * 1e-3),
            settle_steps: self.settle_steps.clone(),
            residency: self.residency.clone(),
        }
    }
}

impl Run {
    /// Whether the streamed world is fully resident now (always on the bounded level, whose
    /// upload ended before the pre-roll); the far field counts under `--settle-far` unless
    /// `s.far_stalled.is_some()`.
    pub(crate) fn resident_now(&self, s: &Settle) -> bool {
        let (Some(stream), Some(gfx)) = (self.stream.as_ref(), self.gfx.as_ref()) else {
            return true;
        };
        s.resident_now(stream.stats, &gfx.mirror, self.args.settle_far)
    }

    /// The counters a step of the settle moves when it or the workers do work.
    fn progress_mark(&self) -> Vec<u64> {
        settle_progress_mark(
            self.stream.as_ref().and_then(|s| s.stats.as_ref()),
            self.gfx.as_ref().map(|g| &g.mirror),
            self.queue.stats.as_ref(),
        )
    }

    /// The far field as [`svet_runtime::startup::Watch::far_stalled`] reads it; `None` without
    /// `--settle-far` or a far field.
    fn far_read(&self) -> Option<FarRead> {
        if !self.args.settle_far {
            return None;
        }
        let st = self.stream.as_ref()?.stats?;
        let gfx = self.gfx.as_ref()?;
        FarRead::from_mirror(&st, &gfx.mirror)
    }

    /// `settled far: levels 2023 2023 2023 of 2023`, `unsettled, N deferred (pool full)` first
    /// when the far field stalled with `N` chunks pending, `unsettled` first when a level holds
    /// fewer clip chunks than its ball; `None` with no far field streamed.
    fn settled_far_line(&self, far_stalled: Option<u64>) -> Option<String> {
        let stream = self.stream.as_ref()?;
        let clip = stream.streamer.config().residency.clip?;
        let st = stream.streamer.stats();
        let balls: Vec<usize> = (1..=clip.levels)
            .map(|k| svet_world::stream::chunks_in_ball(clip.radius_for(k)) as usize)
            .collect();
        let resident = &st.resident_clip[..usize::from(clip.levels)];
        let short = resident.iter().zip(&balls).any(|(&n, &b)| n < b);
        let state = match far_stalled {
            Some(n) => format!("unsettled, {n} deferred (pool full), "),
            None if short => "unsettled, ".to_owned(),
            None => String::new(),
        };
        Some(format!(
            "settled far: {state}levels {resident:?} of {balls:?}, mirror {:?}",
            self.gfx
                .as_ref()
                .and_then(|g| g.mirror.far_stats())
                .map(|f| (f.cells, f.solid, f.air, f.quads, f.pool_quads))
        ))
    }

    /// One step of the settle; `true` once it has ended, settled (the `settled:` line printed)
    /// or failed (the failure recorded).
    pub(crate) fn settle_step(&mut self, gpu: &Gpu, s: &mut Settle) -> bool {
        self.settle_step_inner(gpu, s, None)
    }

    /// Runs the settle loop to completion before drawing frame `frame` (`frame >= 1`) of a
    /// `--take DIR` run (ADR-0120), recording the frame's step count in `self.take`.
    pub(crate) fn settle_take_frame(&mut self, gpu: &Gpu, frame: u32) {
        let mut clock = frame;
        let mut s = Settle::default();
        while !self.settle_step_inner(gpu, &mut s, Some(frame)) {
            // A block landing on step 1 of this frame's settle (when `ShaderFades::stalled`
            // was still false because the previous frame was just drawn) starts a shader fade
            // that cannot retire while `frame_index` stands still. Advance the shader clock
            // past the 31-frame fade mask so `ShaderFades::retire` ends it cleanly on the GPU.
            if self.queue.stats.is_some_and(|st| st.fading > 0)
                && let Some(gfx) = self.gfx.as_mut()
            {
                clock = clock.wrapping_add(32);
                gfx.frame.set_frame_index(clock);
            }
        }
        if clock != frame
            && let Some(gfx) = self.gfx.as_mut()
        {
            gfx.frame.set_frame_index(frame);
        }
    }

    /// Shared settle step for `--settled-start` (`take_frame: None`) and per-frame `--take`
    /// (`take_frame: Some(n)`).
    fn settle_step_inner(&mut self, gpu: &Gpu, s: &mut Settle, take_frame: Option<u32>) -> bool {
        let began = *s.began.get_or_insert_with(|| {
            if let Some(gfx) = self.gfx.as_mut() {
                let slice = svet_render::bake::Slice {
                    waiting_ms: PRE_ROLL_DRAIN_MS,
                    ..self.args.bake.slice
                };
                // Apply `modes.look` so the bake queue has the run's real far-normal bands
                // before `Stage::Settle` opens chunks (otherwise every chunk classifies as Near).
                let look = self.modes.look;
                gfx.apply(|s| {
                    s.look = look;
                    s.bake.slice = slice;
                });
            }
            self.queue.settling = true;
            now()
        });
        if s.watch.stuck(&self.progress_mark(), now()) {
            let prefix = match take_frame {
                Some(f) => format!("take frame {f}"),
                None => "settled start".to_owned(),
            };
            let line = format!(
                "{prefix}: not settled, nothing moved for {} s, after {} steps ({} to residency, {} of the queue), {:.0} ms: {}",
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
        if let Some(pending) = s.check_far_stall(self.far_read()) {
            let prefix = match take_frame {
                Some(f) => format!("take frame {f}: far unsettled"),
                None => "settled far: stalled".to_owned(),
            };
            println!(
                "{prefix} after {} steps, {pending} pending deferred on {FAR_STALL_SYNCS} syncs in a row with nothing uploaded (pool full); settling the rest",
                s.steps()
            );
        }
        if !self.resident_now(s) {
            gpu.queue.submit([enc.finish()]);
            s.note_residency_step();
            // The streamer's workers run meanwhile; the step yields to them as the near
            // residency's does.
            std::thread::sleep(Duration::from_millis(1));
            return false;
        }
        let enc = self.step_bake_queue(gpu, enc);
        gpu.queue.submit([enc.finish()]);
        if self.queue.failed {
            s.queue_steps += 1;
            let prefix = match take_frame {
                Some(f) => format!("take frame {f}"),
                None => "settled start".to_owned(),
            };
            self.failure.set(format!("{prefix}: the bake queue failed"));
            self.settle_end = Some("failed");
            return self.end_settle();
        }
        let idle = match self.gfx.as_ref().and_then(|g| g.frame.light().bake_queue()) {
            None => true,
            Some(q) => self.queue.stats.is_some_and(|st| {
                let all_border = q.pool_border_blocked();
                crate::run::frame::bake_queue_idle(&q, &st)
                    || (border_blocked_quiet(&st, q.boxes_waiting(), all_border)
                        && (all_border
                            || st.waiting_reach > 0
                            || st.waiting_lights > 0
                            || s.queue_steps >= BORDER_BLOCKED_STEPS))
            }),
        };
        if !s.note_queue_step(idle && self.resident_now(s)) {
            return false;
        }
        // The sun term (ADR-0112) run to empty again: the tops the residency wrote after the
        // far field's placement's drain staled tiles the pass would otherwise compute over the first frames.
        let p = self.fly.camera.position;
        let sun = self.gfx.as_mut().map_or(0, |g| {
            g.frame.drain_sun_terms(&g.mirror, [p.x, p.y, p.z]).tiles
        });
        if let Some(take) = self.take.as_mut() {
            take.pending_steps = s.steps().min(u64::from(u32::MAX)) as u32;
        }
        if take_frame.is_none() {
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
        }
        if s.far_stalled.is_some() {
            self.settle_end = Some("far unsettled");
        } else if self.settle_end.is_none() {
            self.settle_end = Some("settled");
        }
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
        let to_refine = self
            .gfx
            .as_ref()
            .and_then(|g| g.frame.light().bake_queue())
            .map_or(st.coarse, |q| q.to_refine());
        format!(
            "{full} full, {lod} lod chunks, {} jobs, {} to refine, {} provisional",
            st.jobs, to_refine, st.provisional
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

    /// A queue with zero active, fading, unbaked or in-view-waiting work is quiet when only
    /// cached border blockers remain, and stays non-quiet while any job, fade, submit or box
    /// is active.
    #[test]
    fn border_blocked_quiet_rejects_any_live_work() {
        let mut st = svet_render::bake::QueueStats {
            coarse: 5539,
            ..Default::default()
        };
        assert!(super::border_blocked_quiet(&st, false, false));
        assert!(!super::border_blocked_quiet(&st, true, true));
        let border_st = svet_render::bake::QueueStats {
            unbaked: 1,
            drain_waiting: 1,
            ..Default::default()
        };
        assert!(!super::border_blocked_quiet(&border_st, false, false));
        assert!(super::border_blocked_quiet(&border_st, false, true));
        for set in [
            |s: &mut svet_render::bake::QueueStats| s.jobs = 1,
            |s: &mut svet_render::bake::QueueStats| s.fading = 1,
            |s: &mut svet_render::bake::QueueStats| s.digs = 1,
            |s: &mut svet_render::bake::QueueStats| s.reach = 1,
            |s: &mut svet_render::bake::QueueStats| s.keys = 1,
            |s: &mut svet_render::bake::QueueStats| s.unbaked = 1,
            |s: &mut svet_render::bake::QueueStats| s.drain_waiting = 1,
            |s: &mut svet_render::bake::QueueStats| s.submitted = 64,
            |s: &mut svet_render::bake::QueueStats| s.samples = 64,
        ] {
            st = svet_render::bake::QueueStats::default();
            set(&mut st);
            assert!(!super::border_blocked_quiet(&st, false, false));
        }
        for set in [
            |s: &mut svet_render::bake::QueueStats| s.jobs = 1,
            |s: &mut svet_render::bake::QueueStats| s.fading = 1,
            |s: &mut svet_render::bake::QueueStats| s.digs = 1,
            |s: &mut svet_render::bake::QueueStats| s.reach = 1,
            |s: &mut svet_render::bake::QueueStats| s.keys = 1,
            |s: &mut svet_render::bake::QueueStats| s.submitted = 64,
            |s: &mut svet_render::bake::QueueStats| s.samples = 64,
        ] {
            st = border_st;
            set(&mut st);
            assert!(!super::border_blocked_quiet(&st, false, true));
        }
    }
}
