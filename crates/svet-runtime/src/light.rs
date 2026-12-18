//! The live light queue's per-frame step: the view a frame steps it under ([`queue_view`]),
//! the interval between steps, and the drain that holds the camera while the queue bakes the
//! view at a larger slice ([`QueueStep`], [`Drain`]). The step itself is
//! `svet_render::LightStore::bake_queue_step`; this part decides around it and returns what it
//! decided ([`StepBegin`], [`StepOutcome`]) for the game to act on and print.

use svet_render::Camera;
use svet_render::bake::{QueueStats, QueueView, ResidentFn};
use svet_world::Streamer;

/// Samples a step of the pre-roll draws: about one chunk's brick level at 4096, so the jobs it
/// opens stay near the camera.
pub const PRE_ROLL_SAMPLES: u64 = 2_000_000;

/// Milliseconds the pre-roll's coarse pass runs at most past the near chunks: a streamed world's
/// mirror holds about 17 000 full chunks within its full radius, which the live queue then takes
/// coarse first; a bounded level's 3168 take about 4 s on the RTX 3080 Laptop.
pub const COARSE_PRE_ROLL_MS: f64 = 5000.0;

/// The queue's slice a frame while in-view work waits and the drain runs, in milliseconds.
pub const PRE_ROLL_DRAIN_MS: f64 = 40.0;

/// Milliseconds the queue must stay idle ([`drain_idle`]) before the drain calls the view
/// landed.
pub const DRAIN_LANDED_HOLD_MS: f64 = 1500.0;

/// Whether the live queue has nothing left it can bake while the camera stands: no job open or
/// pending and no coarse block waiting for its refinement. The chunks still without a block are
/// those it cannot take (their reach crosses the streamer's full radius, or they are not
/// resident full).
pub fn drain_idle(st: &QueueStats) -> bool {
    st.jobs == 0 && st.coarse == 0
}

/// A streamed world's part of the queue's view: the streamer (which chunks are resident full,
/// and its LOD radius), the full radius the radius rule holds, and the light radius in chunks.
#[derive(Clone, Copy)]
pub struct StreamedView<'a> {
    /// The streamer the world is resident through.
    pub streamer: &'a Streamer,
    /// The full radius in chunks (`streaming::RadiusRule::r_full`).
    pub r_full: i32,
    /// The light radius in chunks: the samples' ranges are held a chunk past it.
    pub light_radius: i32,
}

/// The view a frame steps the queue under: `camera` drawn at `size` output pixels and, on a
/// streamed world, delta-fed full residency ([`ResidentFn::tracked`], kept current by
/// `svet_render::LightStoreMut::sync_residency`), the samples' ranges held to the full radius plus
/// the light radius and a chunk, and the streamer's full and LOD radii. The samples are the
/// caller's (`QueueView::samples`).
pub fn queue_view(camera: &Camera, size: [u32; 2], stream: Option<StreamedView<'_>>) -> QueueView {
    let base = QueueView::from_camera(camera, size);
    let Some(s) = stream else {
        return base;
    };
    let r = s.streamer.config().residency;
    QueueView {
        resident: Some(ResidentFn::tracked()),
        hold: Some(s.r_full + s.light_radius + 1),
        full_radius: Some(s.r_full),
        lod_radius: Some(r.r_lod.max(r.r_full)),
        ..base
    }
}

/// The drain's state: not started, draining since a millisecond (with the millisecond the queue
/// first read idle), or ended at a millisecond after its seconds, landed or timed out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Drain {
    /// Not started, or no drain asked.
    #[default]
    Off,
    /// Draining since `from_ms`; `clear_ms` is when the queue last started reading idle.
    Draining {
        /// When the drain began.
        from_ms: f64,
        /// When the queue started reading idle, `None` while it does not.
        clear_ms: Option<f64>,
    },
    /// Ended at `at_ms`, `secs` after it began: `landed` when the queue held idle, else timed
    /// out.
    Done {
        /// When the drain ended.
        at_ms: f64,
        /// Seconds from the drain's start to its end.
        secs: f64,
        /// Whether the queue held idle for [`DRAIN_LANDED_HOLD_MS`] (else the limit ran out).
        landed: bool,
    },
}

/// What [`QueueStep::begin`] decided for this frame's step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepBegin {
    /// Milliseconds since the last step began, `None` on the first.
    pub interval_ms: Option<f64>,
    /// Whether the drain began with this step: the game sets the queue's slice to
    /// [`PRE_ROLL_DRAIN_MS`] a frame and holds the camera.
    pub drain_began: bool,
}

/// What [`QueueStep::end`] decided after this frame's step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepOutcome {
    /// The drain's end when it ended with this step: the game returns the queue's slice and
    /// frees the camera.
    pub drain_ended: Option<DrainEnd>,
}

/// How a drain ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrainEnd {
    /// Seconds from the drain's start.
    pub secs: f64,
    /// Whether the queue held idle (else the limit ran out).
    pub landed: bool,
}

/// The queue's per-frame step policy: the interval between steps and, when asked for, the
/// drain. The drain begins at the first step and ends once the queue has read idle
/// ([`drain_idle`], with an opening made) for [`DRAIN_LANDED_HOLD_MS`], or at its limit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QueueStep {
    drain_s: Option<f64>,
    drain: Drain,
    last_ms: Option<f64>,
}

impl QueueStep {
    /// The drain's state.
    pub fn drain(&self) -> Drain {
        self.drain
    }

    /// Whether the drain holds the camera now.
    pub fn draining(&self) -> bool {
        matches!(self.drain, Drain::Draining { .. })
    }

    /// Begins this frame's step at `now_ms`: a drain of at most `drain_s` seconds, when one is
    /// asked for, begins at the first step; the interval since the last step is returned.
    pub fn begin(&mut self, now_ms: f64, drain_s: Option<f64>) -> StepBegin {
        let drain_began = drain_s.is_some() && self.drain == Drain::Off;
        if drain_began {
            self.drain_s = drain_s;
            self.drain = Drain::Draining {
                from_ms: now_ms,
                clear_ms: None,
            };
        }
        StepBegin {
            interval_ms: self.last_ms.replace(now_ms).map(|at| now_ms - at),
            drain_began,
        }
    }

    /// Ends this frame's step at `now_ms` with the queue's newest stats `stats` (the last
    /// step's that returned some): while draining, the queue reading idle with an opening made
    /// starts (or keeps) the idle clock, and a read that is not idle stops it; the drain lands
    /// once the clock has run [`DRAIN_LANDED_HOLD_MS`] and times out at its limit.
    pub fn end(&mut self, stats: Option<&QueueStats>, now_ms: f64) -> StepOutcome {
        let (Drain::Draining { from_ms, clear_ms }, Some(st)) = (self.drain, stats) else {
            return StepOutcome::default();
        };
        let limit = self.drain_s.unwrap_or_default();
        let clear_ms = (drain_idle(st) && st.openings > 0).then(|| clear_ms.unwrap_or(now_ms));
        let landed = clear_ms.is_some_and(|c| now_ms - c >= DRAIN_LANDED_HOLD_MS);
        let secs = (now_ms - from_ms) / 1e3;
        if !landed && secs < limit {
            self.drain = Drain::Draining { from_ms, clear_ms };
            return StepOutcome::default();
        }
        self.drain = Drain::Done {
            at_ms: now_ms,
            secs,
            landed,
        };
        StepOutcome {
            drain_ended: Some(DrainEnd { secs, landed }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The queue's stats with `jobs` open, `coarse` chunks to refine and `openings` made.
    fn stats(jobs: u64, coarse: u64, openings: u64) -> QueueStats {
        QueueStats {
            jobs,
            coarse,
            openings,
            ..Default::default()
        }
    }

    /// Steps `script` (frame `k` at `1000 + 16 k` ms, its stats `script(k)`) under a drain of
    /// `drain_s` seconds; returns the frame the drain began at, and the frame and end it ended
    /// at.
    fn run(
        drain_s: f64,
        script: impl Fn(u32) -> Option<QueueStats>,
    ) -> (Option<u32>, Option<(u32, DrainEnd)>) {
        let mut q = QueueStep::default();
        let (mut began, mut ended) = (None, None);
        let mut last = None;
        for k in 0..1000u32 {
            let t = 1000.0 + 16.0 * f64::from(k);
            let b = q.begin(t, Some(drain_s));
            assert_eq!(b.interval_ms, (k > 0).then_some(16.0));
            if b.drain_began {
                assert!(began.is_none(), "the drain begins once");
                began = Some(k);
            }
            if let Some(st) = script(k) {
                last = Some(st);
            }
            if let Some(end) = q.end(last.as_ref(), t).drain_ended {
                assert!(ended.is_none(), "the drain ends once");
                ended = Some((k, end));
            }
            assert_eq!(q.draining(), began.is_some() && ended.is_none());
        }
        (began, ended)
    }

    /// The drain's begin and end frames, pinned from the fly-through's rule before the move
    /// (`Run::drain_begin` and `Run::drain_check`): frames 16 ms apart from 1000 ms. The queue
    /// busy to frame 9, idle with no opening yet to 19 (no clock), idle with openings from
    /// frame 20 (the clock starts at 1320 ms), busy again at frame 30 (the clock stops), idle
    /// from frame 31 (1496 ms): landed at the first frame 1500 ms on, frame 125 (3000 ms), 2.0 s
    /// after the drain began at frame 0. No stats for the first three frames: no end is read.
    #[test]
    fn the_drain_begins_at_the_first_step_and_lands_after_its_idle_hold() {
        let script = |k: u32| match k {
            0..=2 => None,
            3..=9 => Some(stats(5, 3, 0)),
            10..=19 => Some(stats(0, 0, 0)),
            20..=29 => Some(stats(0, 0, 4)),
            30 => Some(stats(1, 0, 5)),
            _ => Some(stats(0, 0, 5)),
        };
        let (began, ended) = run(10.0, script);
        assert_eq!(began, Some(0));
        assert_eq!(
            ended,
            Some((
                125,
                DrainEnd {
                    secs: 2.0,
                    landed: true
                }
            ))
        );
    }

    /// A queue never idle times the drain out at its limit: 1 s from frame 0 is frame 63
    /// (1008 ms after it), not landed.
    #[test]
    fn a_queue_never_idle_times_the_drain_out() {
        let (began, ended) = run(1.0, |_| Some(stats(2, 0, 9)));
        assert_eq!(began, Some(0));
        assert_eq!(
            ended,
            Some((
                63,
                DrainEnd {
                    secs: 1.008,
                    landed: false
                }
            ))
        );
    }

    /// With no drain asked, the step never drains and returns only the interval.
    #[test]
    fn no_drain_asked_steps_without_one() {
        let mut q = QueueStep::default();
        for k in 0..100 {
            let t = f64::from(k) * 10.0;
            let b = q.begin(t, None);
            assert!(!b.drain_began);
            assert_eq!(q.end(Some(&stats(0, 0, 1)), t), StepOutcome::default());
            assert_eq!(q.drain(), Drain::Off);
        }
    }
}
