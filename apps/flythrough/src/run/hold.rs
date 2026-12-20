//! The run's hold point (Plan 0138 Phase 4): `pause` holds the server's tick and the time of
//! day, `step` lets one tick (and its period of the day) through, `play` lets them go. The
//! frame keeps drawing, flying and baking light while held; only the world's tick and the
//! clock stop.

use crate::inspect::session::Hold;
use svet_runtime::tick::FixedStep;

/// Whether the run is held, and the ticks a `step` let through.
#[derive(Debug, Default)]
pub(crate) struct Held {
    paused: bool,
    /// Steps asked since the last frame's tick.
    steps: u32,
    /// The ticks this frame let through while held, for the clock.
    stepped: u32,
}

impl Held {
    /// Takes `hold`; gives whether the run is held and the ticks still to come.
    pub(crate) fn take(&mut self, hold: Hold) -> (bool, u32) {
        match hold {
            Hold::Pause => self.paused = true,
            Hold::Play => (self.paused, self.steps) = (false, 0),
            Hold::Step => (self.paused, self.steps) = (true, self.steps + 1),
        }
        (self.paused, self.steps)
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused
    }

    pub(crate) fn has_pending_steps(&self) -> bool {
        self.steps > 0
    }

    /// The frame's ticks: as many as `step` yields for `frame_us`, or while held the steps
    /// asked (the accumulator untouched, so `play` resumes with no burst).
    pub(crate) fn ticks(&mut self, step: &mut FixedStep, frame_us: u64) -> u32 {
        if self.paused {
            self.stepped = std::mem::take(&mut self.steps);
            self.stepped
        } else {
            self.stepped = 0;
            step.advance(frame_us)
        }
    }

    /// The seconds the clock moves this frame: the frame's `dt`, or while held the ticks let
    /// through at `period_us` each.
    pub(crate) fn clock_s(&self, dt: f32, period_us: u64) -> f32 {
        if self.paused {
            (f64::from(self.stepped) * period_us as f64 * 1e-6) as f32
        } else {
            dt
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{bare_run, carved_rock};

    fn server_tick(run: &crate::run::Run) -> u64 {
        run.net.as_ref().expect("a server").server.current_tick()
    }

    /// A frame's tick as `Run::tick` runs it, without the bench's GPU sync.
    fn frame(run: &mut crate::run::Run) {
        let period = run.tick_step.period_us();
        for _ in 0..run.held.ticks(&mut run.tick_step, period) {
            run.tick_server();
        }
    }

    /// Plan 0138 Phase 4: after `pause`, 10 frames leave the server's tick and the clock as
    /// they were; `step` adds one tick and one period to the clock; `play` ticks again.
    #[test]
    fn a_paused_run_keeps_its_tick() {
        let mut run = bare_run(carved_rock());
        frame(&mut run);
        let t0 = server_tick(&run);
        assert_eq!(run.held.take(Hold::Pause), (true, 0));
        let period = run.tick_step.period_us();
        for _ in 0..10 {
            frame(&mut run);
            assert_eq!(run.held.clock_s(1.0 / 60.0, period), 0.0);
        }
        assert_eq!(server_tick(&run), t0);
        assert_eq!(run.held.take(Hold::Step), (true, 1));
        frame(&mut run);
        assert_eq!(server_tick(&run), t0 + 1);
        let tick_s = (period as f64 * 1e-6) as f32;
        assert_eq!(run.held.clock_s(1.0 / 60.0, period), tick_s);
        frame(&mut run);
        assert_eq!(server_tick(&run), t0 + 1, "held again after the step");
        assert_eq!(run.held.take(Hold::Play), (false, 0));
        frame(&mut run);
        assert_eq!(server_tick(&run), t0 + 2);
        assert_eq!(run.held.clock_s(0.25, period), 0.25);
    }
}
