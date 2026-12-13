//! The live queue's time budget, its slice constants and its price of a submit.

use std::collections::VecDeque;

use super::JobClass;

/// The live queue's slice a frame (ADR-0080 rule 3, ADR-0046's edit cap), three numbers in
/// milliseconds: `waiting_ms` while a chunk in view waits for its tier's record, `landed_ms`
/// once none does, and `dig_extra_ms` added to either while a dig's bricks wait or its jobs are
/// in the loop. A step's slice is `waiting_ms` or `landed_ms`; its submit's cap is priced on
/// that plus `dig_extra_ms` under a dig.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    /// Milliseconds of bake a frame while a chunk in view waits for its tier's record.
    pub waiting_ms: f64,
    /// Milliseconds of bake a frame once no chunk in view waits (the `docs/nfr.md` bake line).
    pub landed_ms: f64,
    /// Milliseconds a frame the slice grows by while a dig's bricks wait.
    pub dig_extra_ms: f64,
}

/// The floor profile's slice: 1.5 ms a frame while in-view work waits (a longer slice landed
/// the forest's view sooner but at a slower frame, Plan 0096 Phase 9's sweep), 1.0 once landed,
/// and 3.0 more while a dig waits.
pub(crate) const DEFAULT_SLICE: Slice = Slice {
    waiting_ms: 1.5,
    landed_ms: 1.0,
    dig_extra_ms: 3.0,
};

impl Default for Slice {
    fn default() -> Self {
        DEFAULT_SLICE
    }
}

impl Slice {
    /// The floor profile's slice ([`Slice::default`]).
    pub const DEFAULT: Slice = DEFAULT_SLICE;

    /// `ms` a frame whether or not a chunk in view waits, with the default dig extra.
    pub const fn flat(ms: f64) -> Self {
        Slice {
            waiting_ms: ms,
            landed_ms: ms,
            dig_extra_ms: DEFAULT_SLICE.dig_extra_ms,
        }
    }

    /// The step's slice in ms: `waiting_ms` with a chunk in view `waiting`, else `landed_ms`.
    pub fn step_ms(&self, waiting: bool) -> f64 {
        if waiting {
            self.waiting_ms
        } else {
            self.landed_ms
        }
    }

    /// The ms a submit's cap is priced on: the step's slice, plus `dig_extra_ms` under a `dig`.
    pub fn cap_ms(&self, waiting: bool, dig: bool) -> f64 {
        self.step_ms(waiting) + if dig { self.dig_extra_ms } else { 0.0 }
    }
}

/// A setting's text that did not parse ([`std::str::FromStr`] on [`Slice`],
/// [`crate::settings::MissingLight`] and [`crate::bake::ReachMode`]): the setting, the text, and what it
/// takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseSettingError {
    /// The setting, as a flag's help names it (`bake slice`).
    pub setting: &'static str,
    /// The text, or the part of it, that did not parse.
    pub text: String,
    /// What the setting takes there.
    pub expected: &'static str,
}

impl ParseSettingError {
    pub(crate) fn new(setting: &'static str, text: &str, expected: &'static str) -> Self {
        Self {
            setting,
            text: text.to_owned(),
            expected,
        }
    }
}

impl std::fmt::Display for ParseSettingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {:?} is not {}",
            self.setting, self.text, self.expected
        )
    }
}

impl std::error::Error for ParseSettingError {}

impl std::str::FromStr for Slice {
    type Err = ParseSettingError;

    /// Parses `WAITING,LANDED,DIG` in ms (the form [`std::fmt::Display`] writes): the first
    /// two 0.1 to 100, the third 0 to 100.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const SETTING: &str = "bake slice";
        let num = |v: &str, lo: f64, expected: &'static str| {
            v.trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && (lo..=100.0).contains(x))
                .ok_or_else(|| ParseSettingError::new(SETTING, v, expected))
        };
        let parts: Vec<&str> = s.split(',').collect();
        let [w, l, d] = parts[..] else {
            return Err(ParseSettingError::new(SETTING, s, "WAITING,LANDED,DIG"));
        };
        Ok(Slice {
            waiting_ms: num(w, 0.1, "0.1 to 100 ms")?,
            landed_ms: num(l, 0.1, "0.1 to 100 ms")?,
            dig_extra_ms: num(d, 0.0, "0 to 100 ms")?,
        })
    }
}

impl std::fmt::Display for Slice {
    /// `1.5,1,3`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{},{},{}",
            self.waiting_ms, self.landed_ms, self.dig_extra_ms
        )
    }
}

/// The live queue's ring-1 stretch: a dig's ring 1 planned whole in a submit up to one and a
/// half times the priced cap (the owner's pick, Plan 0099 question 7 (f), on the slow adapter's
/// drained readings of Phase 2e).
pub(crate) const RING1_STRETCH: f64 = 1.5;

/// Submits the live queue's steps hold unread at most on the bake thread (ADR-0083): a slot
/// turns once in two frames at best there, issued at a frame's take and read in a later
/// frame's message, so two slots cannot feed a submit every frame. The depth changes no record:
/// a face's samples are drawn in sample order and a round past its stop is discarded.
pub const THREAD_DEPTH: usize = 3;

/// The live queue's table slots on the bake thread (ADR-0083): 16, lockstep's count. A job's
/// rounds are all planned at its opening and it holds its slot three to four steps to its last
/// read-back, so at 16 a share of the plans run out of rounds with no slot free; more rows
/// (`--bake-slots`, up to the reserve of 64) take that away but not the feed, which is bounded
/// by the step's time against the frame, and they read a later ring 1 on a dig (Plan 0099
/// Phase 4c2). The count changes no record.
pub const THREAD_SLOTS: usize = 16;

/// The least submit the live queue's cap sends, in samples.
pub(crate) const CAP_FLOOR_SAMPLES: u64 = 16_384;

/// Read-backs the fit of [`SampleCost`] spans: about a second, so a dig's ring and the small
/// submits after it fall in one span.
const COST_FIT: usize = 64;

/// The spread of the dispatches' sizes in the fit's span (the largest over the smallest) from
/// which a fit is taken at all: submits of one size cannot tell a dispatch's fixed part from
/// its samples' cost.
const COST_SPREAD: f64 = 1.25;

/// The spread at which a fit replaces one taken over a wider span: the small submits under a
/// steady slice spread by up to about 2 with the estimate's noise, and their local slope is
/// not the cost of a grown slice; a slice's change (a dig, the drain's end) spreads them by 5
/// or more.
const COST_WIDE: f64 = 3.0;

/// The most a fit's slope may be off by its standard error, as a share of the slope.
const COST_SLOPE_ERROR: f64 = 0.1;

/// The decay a read-back of the sums the line's level is read from, as the mean's.
const COST_DECAY: f64 = 0.8;

/// The live queue's price of a submit on the GPU (Plan 0099 Phase 2b): a dispatch's fixed
/// milliseconds and the nanoseconds a sample, both from the submits read back. A cap sized by
/// the mean ns a sample alone prices a slice of another size by the old submits' share of the
/// fixed part: where that part is near the slice (a slow adapter under a 1 ms line), a slice
/// that grows (a dig's extra) buys a fraction of what it could, and one that shrinks (the
/// waiting value's end) overdraws. The steady state is the same under either.
///
/// The ns a sample is the slope of a least-squares line over the last [`COST_FIT`]
/// read-backs' dispatches, taken when their sizes have spread by [`COST_SPREAD`] (and by the
/// last taken fit's spread up to [`COST_WIDE`]) and its standard error is within
/// [`COST_SLOPE_ERROR`]; between such spreads it is kept. The fixed part is then where a line
/// of that slope through the recent read-backs (decayed [`COST_DECAY`] a read-back) meets no
/// samples: under a steady slice the cap draws what the mean draws, and the level the noisy
/// small submits read well is re-read every step. Where that level is under 0 the price is the
/// recent read-backs' ms over their samples, and with no slope yet it is the mean.
#[derive(Clone, Debug)]
pub(crate) struct SampleCost {
    /// The mean ns a sample of the read-backs, `0.8 * old + 0.2 * new`: the cap's price while
    /// no slope is known, and the queue's printed `ns a sample`.
    pub(crate) mean_ns: f64,
    /// The last taken fit's ns a sample and its span's spread.
    slope_ns: Option<f64>,
    spread: f64,
    /// The recent read-backs' dispatches, samples and ms, decayed [`COST_DECAY`] a read-back.
    recent: [f64; 3],
    /// The fit's span: a read-back's samples and ms a dispatch.
    fit: VecDeque<(f64, f64)>,
}

impl SampleCost {
    /// An estimate that prices a sample at `ns` until the first read-back.
    pub(crate) fn new(ns: f64) -> Self {
        Self {
            mean_ns: ns,
            slope_ns: None,
            spread: 0.0,
            recent: [0.0; 3],
            fit: VecDeque::with_capacity(COST_FIT + 1),
        }
    }

    /// One step's read-back: `dispatches` submits that drew `samples` in `ms` on the GPU.
    pub(crate) fn read(&mut self, dispatches: u64, samples: u64, ms: f64) {
        if dispatches == 0 || samples == 0 {
            return;
        }
        self.mean_ns = 0.8 * self.mean_ns + 0.2 * (ms * 1e6 / samples as f64);
        let n = dispatches as f64;
        let r = &mut self.recent;
        let d = COST_DECAY;
        *r = [d * r[0] + n, d * r[1] + samples as f64, d * r[2] + ms];
        self.fit.push_back((samples as f64 / n, ms / n));
        if self.fit.len() > COST_FIT {
            self.fit.pop_front();
        }
        let (lo, hi) = self
            .fit
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
        let spread = hi / lo;
        if self.fit.len() < 3 || spread < COST_SPREAD.max(self.spread.min(COST_WIDE)) {
            return;
        }
        let k = self.fit.len() as f64;
        let (mx, my) = self
            .fit
            .iter()
            .fold((0.0, 0.0), |(x, y), p| (x + p.0 / k, y + p.1 / k));
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        for &(x, y) in &self.fit {
            sxx += (x - mx) * (x - mx);
            sxy += (x - mx) * (y - my);
            syy += (y - my) * (y - my);
        }
        let slope = sxy / sxx;
        let residual = (syy - slope * sxy).max(0.0) / (k - 2.0);
        if slope <= 0.0 || (residual / sxx).sqrt() > COST_SLOPE_ERROR * slope {
            return;
        }
        self.slope_ns = Some(slope * 1e6);
        self.spread = spread;
    }

    /// The price a cap is sized by: a dispatch's fixed ms and the ns a sample beyond it.
    pub(crate) fn price(&self) -> (f64, f64) {
        let [n, s, ms] = self.recent;
        match self.slope_ns {
            Some(per) if s > 0.0 => {
                let fixed = (ms - per * 1e-6 * s) / n;
                if fixed > 0.0 {
                    (fixed, per)
                } else {
                    (0.0, ms * 1e6 / s)
                }
            }
            _ => (0.0, self.mean_ns),
        }
    }

    /// The samples a submit draws in `ms` of the GPU: `(ms - fixed) / ns a sample`, at least
    /// [`CAP_FLOOR_SAMPLES`] and at most [`crate::bake::SUBMIT_SAMPLES`].
    pub(crate) fn cap(&self, ms: f64) -> u64 {
        let (fixed, per) = self.price();
        (((ms - fixed).max(0.0) * 1e6 / per.max(0.1)) as u64)
            .clamp(CAP_FLOOR_SAMPLES, super::SUBMIT_SAMPLES)
    }
}

/// The share of a read-back's samples drawn that makes it one class's reading in [`DigCost`].
const DIG_SHARE: f64 = 0.9;

/// The weight a new reading of a [`DigCost`] figure takes.
const DIG_DECAY: f64 = 0.8;

/// The ns a sample all in (a dispatch's whole ms over the samples it drew) of ring-1 dig work
/// and of other dig work (Plan 0099 Phase 2d). A sample costs by whose it is (a ring-2 sample
/// about twice another job's on a slow adapter), so a dig's cap priced by the general
/// [`SampleCost`] draws by the work read last. All in, not net of a fixed part: a dig's submits
/// all go out under one grant, where a figure read at that grant gives a cap that costs it.
/// A read-back at least [`DIG_SHARE`] of one class's samples moves that class's figure, `0.8
/// old + 0.2 new`; the first sets it. Kept between digs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DigCost {
    pub(crate) ring1_ns: Option<f64>,
    pub(crate) dig_ns: Option<f64>,
}

impl DigCost {
    /// One step's read-backs: `drawn` samples in `ms`, `dig[0]` of them ring-1 dig jobs' and
    /// `dig[1]` other dig jobs'.
    pub(crate) fn read(&mut self, drawn: u64, dig: [u64; 2], ms: f64) {
        if drawn == 0 {
            return;
        }
        let n = drawn as f64;
        let figure = if dig[0] as f64 >= DIG_SHARE * n {
            &mut self.ring1_ns
        } else if (dig[0] + dig[1]) as f64 >= DIG_SHARE * n {
            &mut self.dig_ns
        } else {
            return;
        };
        let ns = ms * 1e6 / n;
        *figure = Some(figure.map_or(ns, |old| DIG_DECAY * old + (1.0 - DIG_DECAY) * ns));
    }

    /// The ns a sample a step whose first job is of `class` is priced by: its class's figure,
    /// else the other dig class's; `None` for a job that is not a dig's or no figure read.
    pub(crate) fn ns(&self, class: JobClass) -> Option<f64> {
        match class {
            JobClass::Ring1 => self.ring1_ns.or(self.dig_ns),
            JobClass::Dig => self.dig_ns.or(self.ring1_ns),
            JobClass::Other => None,
        }
    }

    /// The samples a submit whose first job is of `class` draws in `ms`: `ms` over the class's
    /// figure ([`DigCost::ns`]) under [`SampleCost::cap`]'s clamp, else `cost`'s cap.
    pub(crate) fn cap(&self, class: JobClass, cost: &SampleCost, ms: f64) -> u64 {
        match self.ns(class) {
            Some(ns) => ((ms.max(0.0) * 1e6 / ns.max(0.1)) as u64)
                .clamp(CAP_FLOOR_SAMPLES, super::SUBMIT_SAMPLES),
            None => cost.cap(ms),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The step's slice is `waiting_ms` while a chunk in view waits and `landed_ms` after; a
    /// dig adds `dig_extra_ms` to the cap's ms either way; `WAITING,LANDED,DIG` parses back.
    #[test]
    fn the_slice_reads_its_three_numbers() {
        let s = Slice {
            waiting_ms: 4.0,
            landed_ms: 1.0,
            dig_extra_ms: 3.0,
        };
        assert_eq!((s.step_ms(true), s.step_ms(false)), (4.0, 1.0));
        assert_eq!((s.cap_ms(true, true), s.cap_ms(false, true)), (7.0, 4.0));
        assert_eq!(DEFAULT_SLICE.to_string(), "1.5,1,3");
        assert_eq!("4,1,3".parse::<Slice>(), Ok(s));
        assert_eq!(
            "4,1".parse::<Slice>(),
            Err(ParseSettingError::new(
                "bake slice",
                "4,1",
                "WAITING,LANDED,DIG"
            ))
        );
        assert_eq!(
            "0,1,3".parse::<Slice>(),
            Err(ParseSettingError::new("bake slice", "0", "0.1 to 100 ms"))
        );
    }
}
