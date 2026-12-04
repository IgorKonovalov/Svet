//! The flight's readings (`--flight-trace`, `--exit-after`, `--jump-at`): once a wall second
//! after the first world frame a `flight:` line with that second's frame p99 and max, the
//! mirror's pending chunks, the world's scans, the resident chunks and the streamer's queued
//! jobs; at the end a `flight summary:` line whose maxima say whether the backlog plateaus
//! under sustained flight (the second minute's against the last 60 s's). `--jump-at` moves the
//! camera once and reads the in-view landing again from the jump. `unread` and `pulled` are
//! the mirror's own reader of the world's changes (ADR-0106): its entries left after the
//! second's last sync and the entries its syncs pulled over the second. `in flight` (the
//! streamer's jobs queued or running, demotions included) bounds `unread` with the resident
//! chunks and the `Gone` cap; `rekey left` is the mirror's pending chunks still keyed to an
//! older focus after the second's last sync.

use super::Run;
use crate::cli::{FlightArgs, Jump};
use svet_app::Flow;
use svet_render::glam::Vec3;

/// `docs/nfr.md` section 2's frame lines: the RTX 3080 Laptop's and the RENOIR's, in ms.
pub(crate) const FRAME_LINES_MS: [f64; 2] = [16.6, 33.3];

/// The frames counted against [`FRAME_LINES_MS`] a second time from this many seconds after
/// the first world frame on: the run's first load is left out.
pub(crate) const SETTLED_FROM_S: f64 = 10.0;

/// A plateau holds when the last 60 s's maximum is within this share over the second minute's.
pub(crate) const PLATEAU_SHARE: f64 = 1.10;

/// One wall second of the flight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sample {
    /// The second, counted from the first world frame (1 is the first full second).
    pub(crate) t_s: u32,
    /// The second's frames' wall p99 and max in ms; `NaN` for a second with no frame.
    pub(crate) p99_ms: f64,
    pub(crate) max_ms: f64,
    /// Chunks waiting for the mirror's upload.
    pub(crate) pending: u64,
    /// The mirror's unread change feed entries after the second's last sync and the entries
    /// its syncs pulled over the second; `None` without a streamed mirror's sync.
    pub(crate) unread: Option<u64>,
    pub(crate) pulled: Option<u64>,
    /// `World::scans` at the second's end, over the run.
    pub(crate) scans: u64,
    /// Resident chunks at full detail and LOD-only (`None` on a world with no streamer).
    pub(crate) full: u64,
    pub(crate) lod: Option<u64>,
    /// The streamer's jobs queued and not yet taken, and its jobs queued or running
    /// (`StreamStats::in_flight`); `None` with no streamer.
    pub(crate) queued: Option<u64>,
    pub(crate) in_flight: Option<u64>,
    /// The mirror's `SyncStats::rekey_left` after the second's last sync; `None` before one.
    pub(crate) rekey_left: Option<u64>,
}

fn opt(v: Option<u64>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

impl Sample {
    /// `flight: t 12 s, frame p99 9.10 ms max 14.20 ms, pending 312, unread -, pulled -, scans 2,
    /// resident 17077 full 40700 lod, queued 815, in flight 1020, rekey left 0`.
    pub(crate) fn line(&self) -> String {
        format!(
            "flight: t {} s, frame p99 {:.2} ms max {:.2} ms, pending {}, unread {}, pulled {}, scans {}, resident {} full {} lod, queued {}, in flight {}, rekey left {}",
            self.t_s,
            self.p99_ms,
            self.max_ms,
            self.pending,
            opt(self.unread),
            opt(self.pulled),
            self.scans,
            self.full,
            opt(self.lod),
            opt(self.queued),
            opt(self.in_flight),
            opt(self.rekey_left),
        )
    }
}

/// A count's maxima over the second minute (seconds 61 to 120) and the last 60 s of a series;
/// `None` where the series has no sample in the span or no value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Plateau {
    pub(crate) second_minute: Option<u64>,
    pub(crate) last_60: Option<u64>,
}

impl Plateau {
    pub(crate) fn of(samples: &[Sample], value: impl Fn(&Sample) -> Option<u64>) -> Self {
        let last_t = samples.last().map_or(0, |s| s.t_s);
        let max_in = |keep: &dyn Fn(u32) -> bool| {
            samples
                .iter()
                .filter(|s| keep(s.t_s))
                .filter_map(&value)
                .max()
        };
        Self {
            second_minute: max_in(&|t| (61..=120).contains(&t)),
            last_60: max_in(&|t| t + 60 > last_t),
        }
    }

    /// The last 60 s's maximum over the second minute's; `None` without both (or with a
    /// second minute of 0, where any rise is unbounded).
    pub(crate) fn ratio(&self) -> Option<f64> {
        match (self.second_minute, self.last_60) {
            (Some(a), Some(b)) if a > 0 => Some(b as f64 / a as f64),
            (Some(0), Some(0)) => Some(1.0),
            _ => None,
        }
    }

    /// Whether the count plateaus: the last 60 s's maximum within [`PLATEAU_SHARE`] of the
    /// second minute's.
    pub(crate) fn holds(&self) -> Option<bool> {
        match (self.second_minute, self.last_60) {
            (Some(a), Some(b)) => Some(b as f64 <= a as f64 * PLATEAU_SHARE),
            _ => None,
        }
    }

    fn text(&self, what: &str) -> String {
        let ratio = self
            .ratio()
            .map_or_else(|| "-".to_owned(), |r| format!("{r:.2}"));
        let plateau = match self.holds() {
            Some(true) => "plateau",
            Some(false) => "rising",
            None => "-",
        };
        format!(
            "{what} max {} in the second minute, {} in the last 60 s ({ratio}, {plateau})",
            opt(self.second_minute),
            opt(self.last_60)
        )
    }
}

/// The run's flight in numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Summary {
    pub(crate) secs: u32,
    pub(crate) pending: Plateau,
    pub(crate) unread: Plateau,
    /// The per-second p99's maximum, ms.
    pub(crate) p99_max_ms: f64,
    /// Frames over each of [`FRAME_LINES_MS`], of `frames`.
    pub(crate) over: [u64; 2],
    pub(crate) frames: u64,
    /// The same from [`SETTLED_FROM_S`] on, and the frames counted there.
    pub(crate) settled: Counts,
    /// The most entries one sync pulled; `None` before a streamed sync.
    pub(crate) pull_max: Option<u64>,
}

/// Frames over each of [`FRAME_LINES_MS`] and the frames counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Counts {
    pub(crate) over: [u64; 2],
    pub(crate) frames: u64,
}

impl Counts {
    fn add(&mut self, dt_ms: f64) {
        self.frames += 1;
        for (n, line) in self.over.iter_mut().zip(FRAME_LINES_MS) {
            *n += u64::from(dt_ms > line);
        }
    }
}

impl Summary {
    pub(crate) fn of(
        samples: &[Sample],
        all: Counts,
        settled: Counts,
        pull_max: Option<u64>,
    ) -> Self {
        Self {
            secs: samples.last().map_or(0, |s| s.t_s),
            pending: Plateau::of(samples, |s| Some(s.pending)),
            unread: Plateau::of(samples, |s| s.unread),
            p99_max_ms: samples
                .iter()
                .map(|s| s.p99_ms)
                .filter(|v| !v.is_nan())
                .fold(f64::NAN, f64::max),
            over: all.over,
            frames: all.frames,
            settled,
            pull_max,
        }
    }

    /// `flight summary: 180 s, pending max 920 in the second minute, 920 in the last 60 s
    /// (1.00, plateau), unread max - ..., per-second p99 max 12.40 ms, frames over 16.6 ms 3, over 33.3
    /// ms 0, of 10800; from 10 s over 16.6 ms 1, over 33.3 ms 0, of 10200; largest pull 412`.
    pub(crate) fn line(&self) -> String {
        format!(
            "flight summary: {} s, {}, {}, per-second p99 max {:.2} ms, frames over {} ms {}, over {} ms {}, of {}; from {} s over {} ms {}, over {} ms {}, of {}; largest pull {}",
            self.secs,
            self.pending.text("pending"),
            self.unread.text("unread"),
            self.p99_max_ms,
            FRAME_LINES_MS[0],
            self.over[0],
            FRAME_LINES_MS[1],
            self.over[1],
            self.frames,
            SETTLED_FROM_S,
            FRAME_LINES_MS[0],
            self.settled.over[0],
            FRAME_LINES_MS[1],
            self.settled.over[1],
            self.settled.frames,
            opt(self.pull_max),
        )
    }
}

/// The p99 (nearest rank) and the max of `ms`; `NaN` when empty. Sorts `ms`.
fn p99_max(ms: &mut [f64]) -> (f64, f64) {
    let p99 = crate::report::percentile(ms, 99.0);
    (p99, ms.last().copied().unwrap_or(f64::NAN))
}

/// The in-view landing being read: armed at the first world frame and again at the jump, read
/// as landed at the first frame whose live queue step does not drain after one that did
/// (`QueueStats::draining`: a chunk in view waits for its tier's light).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landing {
    from_ms: f64,
    what: &'static str,
    drained: bool,
}

/// The flight's state over the run, fed once a drawn frame by [`Run::flight_frame`].
#[derive(Debug)]
pub(crate) struct FlightTrace {
    args: FlightArgs,
    /// The run's clock (ms since its start) at the end of the first world frame.
    origin_ms: Option<f64>,
    /// The next second a line is owed for.
    next_s: u32,
    /// This second's frames' wall ms.
    frames_ms: Vec<f64>,
    pub(crate) samples: Vec<Sample>,
    all: Counts,
    settled: Counts,
    jumped: bool,
    landing: Option<Landing>,
    /// The in-view landings read: what armed each and its seconds.
    pub(crate) landings: Vec<(&'static str, f64)>,
    /// Entries the mirror's syncs pulled since the last sample, and its unread entries after
    /// the last; `None` before a streamed sync.
    pulled: Option<u64>,
    unread: Option<u64>,
    /// The most entries one sync pulled, and the last sync's `rekey_left`.
    pull_max: Option<u64>,
    rekey_left: Option<u64>,
}

/// What a frame of the flight asks of the run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Due {
    /// A second ended: the run reads a [`Sample`] for it.
    pub(crate) second: Option<u32>,
    /// `--jump-at`'s time came: the camera moves by the offset.
    pub(crate) jump: Option<[i32; 3]>,
    /// `--exit-after`'s time came.
    pub(crate) exit: bool,
}

impl FlightTrace {
    pub(crate) fn new(args: FlightArgs) -> Self {
        Self {
            args,
            origin_ms: None,
            next_s: 1,
            frames_ms: Vec::new(),
            samples: Vec::new(),
            all: Counts::default(),
            settled: Counts::default(),
            jumped: false,
            landing: None,
            landings: Vec::new(),
            pulled: None,
            unread: None,
            pull_max: None,
            rekey_left: None,
        }
    }

    /// The first world frame ended at `now_ms`: the seconds count from here.
    pub(crate) fn start(&mut self, now_ms: f64) {
        self.origin_ms = Some(now_ms);
        self.landing = Some(Landing {
            from_ms: now_ms,
            what: "the first world frame",
            drained: false,
        });
    }

    /// A frame after the first ended at `now_ms`, `dt_ms` after the one before.
    pub(crate) fn frame(&mut self, now_ms: f64, dt_ms: f64) -> Due {
        let Some(origin) = self.origin_ms else {
            return Due::default();
        };
        self.frames_ms.push(dt_ms);
        let t_s = (now_ms - origin) / 1e3;
        self.all.add(dt_ms);
        if t_s >= SETTLED_FROM_S {
            self.settled.add(dt_ms);
        }
        let mut due = Due::default();
        if t_s >= f64::from(self.next_s) {
            // A hitch over a second owes one line, labelled with the second it ends in.
            let s = t_s.floor() as u32;
            due.second = Some(s);
            self.next_s = s + 1;
        }
        if let Some(Jump { at_s, by }) = self.args.jump
            && !self.jumped
            && t_s >= at_s
        {
            self.jumped = true;
            due.jump = Some(by);
            self.landing = Some(Landing {
                from_ms: now_ms,
                what: "the jump",
                drained: false,
            });
        }
        due.exit = self.args.exit_after_s.is_some_and(|s| t_s >= s);
        due
    }

    /// Files the second's sample, its frame times taken from the frames since the last; the
    /// line it prints under `--flight-trace`.
    pub(crate) fn push(&mut self, mut s: Sample) -> Option<String> {
        (s.p99_ms, s.max_ms) = p99_max(&mut self.frames_ms);
        self.frames_ms.clear();
        self.samples.push(s);
        self.args.trace.then(|| s.line())
    }

    /// The frame's live queue step drained (`Some(true)`), or did not; the landing's line once
    /// it lands.
    pub(crate) fn queue(&mut self, now_ms: f64, draining: Option<bool>) -> Option<String> {
        let l = self.landing.as_mut()?;
        match draining? {
            true => l.drained = true,
            false if l.drained => {
                let s = (now_ms - l.from_ms) / 1e3;
                let what = l.what;
                self.landing = None;
                self.landings.push((what, s));
                return Some(format!("flight: in view landed {s:.1} s after {what}"));
            }
            false => {}
        }
        None
    }

    pub(crate) fn summary(&self) -> Summary {
        Summary::of(&self.samples, self.all, self.settled, self.pull_max)
    }
}

impl Run {
    /// The flight's step after a drawn frame (`dt` its wall seconds): the first world frame
    /// starts the clock; later frames file their time, print a second's line when one ended,
    /// move the camera at `--jump-at`'s time and read the in-view landing. `Flow::Exit` at
    /// `--exit-after`'s time.
    pub(crate) fn flight_frame(&mut self, dt: f32) -> Flow {
        if !self.args.flight.any() {
            return Flow::Continue;
        }
        let now_ms = crate::app::ms_since(self.start);
        let trace = self
            .flight
            .get_or_insert_with(|| FlightTrace::new(self.args.flight));
        if let Some(s) = self.stream.as_ref().and_then(|s| s.last_sync) {
            *trace.pulled.get_or_insert(0) += s.pulled_changes;
            trace.unread = Some(s.unread_changes);
            trace.pull_max = trace.pull_max.max(Some(s.pulled_changes));
            trace.rekey_left = Some(s.rekey_left);
        }
        if self.frame == 1 {
            trace.start(now_ms);
            return Flow::Continue;
        }
        let due = trace.frame(now_ms, f64::from(dt) * 1e3);
        if let Some(by) = due.jump {
            self.fly.camera.position += Vec3::new(by[0] as f32, by[1] as f32, by[2] as f32);
            println!(
                "flight: jump at {:.1} s by {},{},{} voxels",
                (now_ms - trace.origin_ms.unwrap_or(now_ms)) / 1e3,
                by[0],
                by[1],
                by[2]
            );
        }
        if let Some(line) = trace.queue(now_ms, self.queue.stats.as_ref().map(|s| s.draining)) {
            println!("{line}");
        }
        if let Some(t_s) = due.second {
            let mut sample = self.flight_sample(t_s);
            if let Some(f) = self.flight.as_mut() {
                sample.unread = f.unread;
                sample.pulled = f.pulled.take();
                sample.rekey_left = f.rekey_left;
            }
            if let Some(line) = self.flight.as_mut().and_then(|f| f.push(sample)) {
                println!("{line}");
            }
        }
        if due.exit { Flow::Exit } else { Flow::Continue }
    }

    /// The second's counts: the mirror's pending chunks, the world's scans, the resident
    /// chunks and the queued jobs (the streamer's counters, no walk; a bounded world's store
    /// length).
    fn flight_sample(&self, t_s: u32) -> Sample {
        let pending = self
            .gfx
            .as_ref()
            .map_or(0, |g| g.mirror.pending_chunks() as u64);
        let (full, lod, queued, in_flight) = match &self.stream {
            Some(s) => {
                let st = s.streamer.stats();
                (
                    st.resident_full as u64,
                    Some(st.resident_lod as u64),
                    Some(st.queued as u64),
                    Some(st.in_flight as u64),
                )
            }
            None => (self.world.store().len() as u64, None, None, None),
        };
        Sample {
            t_s,
            pending,
            scans: self.world.scans(),
            full,
            lod,
            queued,
            in_flight,
            ..Sample::default()
        }
    }

    /// The `flight summary:` line and the landings, at the run's end.
    pub(crate) fn flight_lines(&self) -> Vec<String> {
        let Some(f) = &self.flight else {
            return Vec::new();
        };
        let mut out = vec![f.summary().line()];
        if f.landings.is_empty() {
            out.push("flight summary: in view landed: none read".to_owned());
        }
        for (what, s) in &f.landings {
            out.push(format!(
                "flight summary: in view landed {s:.1} s after {what}"
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(pending: impl Fn(u32) -> u64) -> Vec<Sample> {
        (1..=180)
            .map(|t_s| Sample {
                t_s,
                p99_ms: 10.0,
                max_ms: 12.0,
                pending: pending(t_s),
                ..Sample::default()
            })
            .collect()
    }

    /// A backlog that rises to 900 by second 60 and then holds 880 to 920 plateaus: the second
    /// minute's maximum and the last 60 s's are both 920.
    #[test]
    fn a_held_backlog_plateaus() {
        let s = series(|t| {
            if t <= 60 {
                15 * u64::from(t)
            } else {
                // 880, 900, 920, 900, 880, ...: inside 880 to 920.
                [880, 900, 920, 900][(t % 4) as usize]
            }
        });
        assert_eq!(s[59].pending, 900);
        let p = Summary::of(&s, Counts::default(), Counts::default(), None).pending;
        assert_eq!(p.second_minute, Some(920));
        assert_eq!(p.last_60, Some(920));
        assert_eq!(p.ratio(), Some(1.0));
        assert_eq!(p.holds(), Some(true));
    }

    /// A backlog still rising by 50 a second does not: the last 60 s's maximum is over 110 %
    /// of the second minute's.
    #[test]
    fn a_rising_backlog_does_not() {
        let s = series(|t| 50 * u64::from(t));
        let p = Summary::of(&s, Counts::default(), Counts::default(), None).pending;
        assert_eq!(p.second_minute, Some(6000));
        assert_eq!(p.last_60, Some(9000));
        assert!(p.ratio().unwrap() > PLATEAU_SHARE);
        assert_eq!(p.holds(), Some(false));
    }

    /// A run shorter than two minutes has no second minute; a count not read has no maxima.
    #[test]
    fn a_short_run_reads_no_second_minute() {
        let s: Vec<Sample> = series(u64::from).into_iter().take(60).collect();
        let sum = Summary::of(&s, Counts::default(), Counts::default(), None);
        assert_eq!(sum.pending.second_minute, None);
        assert_eq!(sum.pending.last_60, Some(60));
        assert_eq!(sum.pending.holds(), None);
        assert_eq!(sum.unread, Plateau::default());
        assert!(
            sum.line()
                .contains("unread max - in the second minute, - in the last 60 s (-, -)")
        );
    }

    /// The trace files a line a wall second from the first world frame, with that second's
    /// frame p99 and max, counts frames over each line, jumps once at its time and ends at
    /// `--exit-after`'s.
    #[test]
    fn the_trace_files_a_second_jumps_once_and_exits() {
        let mut f = FlightTrace::new(FlightArgs {
            trace: true,
            exit_after_s: Some(3.0),
            jump: Some(Jump {
                at_s: 1.5,
                by: [64, 0, 0],
            }),
            feed_max: None,
        });
        assert_eq!(
            f.frame(5.0, 99.0),
            Due::default(),
            "no clock before the start"
        );
        f.start(1000.0);
        let mut seconds = Vec::new();
        let mut jumps = Vec::new();
        let mut exit_at = None;
        // 10 ms frames, one of 40 ms at 1.2 s and one of 20 ms at 2.5 s.
        let mut t = 1000.0;
        while exit_at.is_none() {
            let dt = match t as u32 {
                2200 => 40.0,
                3500 => 20.0,
                _ => 10.0,
            };
            t += dt;
            let due = f.frame(t, dt);
            if let Some(s) = due.second {
                let line = f.push(Sample {
                    t_s: s,
                    ..Sample::default()
                });
                seconds.push((s, line.expect("--flight-trace prints")));
            }
            jumps.extend(due.jump);
            if due.exit {
                exit_at = Some(t);
            }
        }
        assert_eq!(exit_at, Some(4000.0));
        assert_eq!(jumps, vec![[64, 0, 0]]);
        let ts: Vec<u32> = seconds.iter().map(|(s, _)| *s).collect();
        assert_eq!(ts, vec![1, 2, 3]);
        assert!(
            seconds[1]
                .1
                .starts_with("flight: t 2 s, frame p99 40.00 ms max 40.00 ms, pending 0"),
            "{}",
            seconds[1].1
        );
        assert!(
            seconds[2].1.contains("frame p99 20.00 ms max 20.00 ms"),
            "{}",
            seconds[2].1
        );
        let sum = f.summary();
        assert_eq!(sum.over, [2, 1]);
        assert_eq!(sum.p99_max_ms, 40.0);
        assert_eq!(sum.secs, 3);
    }

    /// The frames from 10 s on are counted apart from the run's: a 40 ms frame at 5 s counts in
    /// the run's only, a 20 ms frame at 12 s in both; the summary names both and the largest
    /// pull.
    #[test]
    fn the_counts_from_ten_seconds_leave_the_first_load_out() {
        let mut f = FlightTrace::new(FlightArgs {
            trace: false,
            exit_after_s: None,
            jump: None,
            feed_max: None,
        });
        f.start(0.0);
        let mut t = 0.0;
        while t < 15_000.0 {
            let dt = match t as u32 {
                5000 => 40.0,
                12_000 => 20.0,
                _ => 10.0,
            };
            t += dt;
            f.frame(t, dt);
        }
        f.pull_max = Some(412);
        let sum = f.summary();
        assert_eq!(sum.over, [2, 1]);
        assert_eq!(sum.frames, 1496);
        assert_eq!(sum.settled.over, [1, 0]);
        assert_eq!(sum.settled.frames, 500);
        assert!(
            sum.line().ends_with(
                "of 1496; from 10 s over 16.6 ms 1, over 33.3 ms 0, of 500; largest pull 412"
            ),
            "{}",
            sum.line()
        );
    }

    /// The in-view landing is read once the queue stops draining after it drained, from the
    /// first world frame and again from the jump.
    #[test]
    fn the_landing_reads_from_the_start_and_from_the_jump() {
        let mut f = FlightTrace::new(FlightArgs {
            trace: false,
            exit_after_s: None,
            jump: Some(Jump {
                at_s: 10.0,
                by: [0, 0, 0],
            }),
            feed_max: None,
        });
        f.start(0.0);
        assert_eq!(f.queue(100.0, Some(false)), None, "not drained yet");
        assert_eq!(f.queue(200.0, None), None, "no queue");
        assert_eq!(f.queue(300.0, Some(true)), None);
        assert_eq!(
            f.queue(2500.0, Some(false)).as_deref(),
            Some("flight: in view landed 2.5 s after the first world frame")
        );
        assert_eq!(f.queue(2600.0, Some(true)), None, "disarmed until the jump");
        assert!(f.frame(10_000.0, 10.0).jump.is_some());
        f.queue(10_100.0, Some(true));
        assert_eq!(
            f.queue(14_000.0, Some(false)).as_deref(),
            Some("flight: in view landed 4.0 s after the jump")
        );
        assert_eq!(
            f.landings,
            vec![("the first world frame", 2.5), ("the jump", 4.0)]
        );
        assert_eq!(
            f.push(Sample::default()),
            None,
            "no line without --flight-trace"
        );
    }
}
