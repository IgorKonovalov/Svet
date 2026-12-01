//! The GPU lanes: the frame's pass durations, as `Frame`'s `PassTimer` hands them over without
//! waiting, and the bake's submits' GPU time from the live queue's step, as spans on two
//! lanes after the CPU threads, `gpu` and `gpu bake`. No timestamps of their own: a set is
//! filed under the frame that drew it ([`hand_over`]), and [`spans`] places its passes end to
//! end from that frame's `submit` scope's start, in `FRAME_PASSES` order, each `gpu:<pass>`.
//! The placement is on the CPU's clock, not the GPU's (wgpu has no calibration), so the trace
//! marks it [`PLACEMENT`].

use super::{Category, Dump, FrameRecord, ScopeRecord};
use svet_render::FRAME_PASSES;

/// The passes a frame's set holds, `FRAME_PASSES`' count.
pub const PASSES: usize = FRAME_PASSES.len();

/// The lanes' thread names, after the dump's CPU threads.
pub const LANE: &str = "gpu";
pub const BAKE_LANE: &str = "gpu bake";

/// The bake lane's one span a frame: the submits the queue's step read back.
pub const BAKE_SPAN: &str = "gpu:bake";

/// The Chrome trace's `args.placement` on every GPU span.
pub const PLACEMENT: &str = "approximate: at the frame's submit";

/// The CPU scope a frame's GPU spans start at.
pub const SUBMIT: &str = "frame submit";

/// One GPU span: its scope, on a lane's `tid`, and its duration as handed over.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub scope: ScopeRecord,
    pub ms: f64,
}

/// Where a frame's spans start: its first `submit` scope's start, or the frame's start in a
/// frame without one.
fn origin(f: &FrameRecord) -> i64 {
    f.scopes
        .iter()
        .find(|s| s.name == SUBMIT)
        .map_or(f.start_ns, |s| s.start_ns)
}

fn ns(ms: f64) -> i64 {
    (ms * 1e6).round() as i64
}

/// The lanes `dump` carries: `gpu` where any frame has a pass set, `gpu bake` where any has a
/// bake reading, each with its `tid` after the CPU threads.
pub fn lanes(dump: &Dump) -> (Option<u32>, Option<u32>) {
    let mut next = dump.threads.len() as u32;
    let mut take = |any: bool| {
        any.then(|| {
            next += 1;
            next - 1
        })
    };
    let gpu = take(dump.frames.iter().any(|f| f.gpu_ms.is_some()));
    let bake = take(dump.frames.iter().any(|f| f.bake_gpu_ms.is_some()));
    (gpu, bake)
}

/// The names [`lanes`] adds to the dump's threads, in `tid` order.
pub fn lane_names(dump: &Dump) -> Vec<String> {
    let (gpu, bake) = lanes(dump);
    gpu.map(|_| LANE)
        .into_iter()
        .chain(bake.map(|_| BAKE_LANE))
        .map(str::to_owned)
        .collect()
}

/// Frame `f`'s GPU spans on the lanes' `tid`s: the passes end to end from the frame's
/// [`SUBMIT`], then the bake's span from the same start. A pass's end is the start plus the
/// running sum of the durations, rounded to the nanosecond, so the spans are contiguous and
/// their nanoseconds sum to the set's total's.
pub fn spans(f: &FrameRecord, (gpu, bake): (Option<u32>, Option<u32>)) -> Vec<Span> {
    let t0 = origin(f);
    let mut out = Vec::new();
    if let (Some(tid), Some(set)) = (gpu, &f.gpu_ms) {
        let mut sum = 0.0;
        let mut start = t0;
        for (name, &ms) in FRAME_PASSES.iter().zip(set) {
            sum += ms;
            let end = t0 + ns(sum);
            out.push(Span {
                scope: ScopeRecord {
                    tid,
                    name: format!("gpu:{name}"),
                    cat: Category::Gpu,
                    start_ns: start,
                    end_ns: end,
                    depth: 0,
                },
                ms,
            });
            start = end;
        }
    }
    if let (Some(tid), Some(ms)) = (bake, f.bake_gpu_ms) {
        out.push(Span {
            scope: ScopeRecord {
                tid,
                name: BAKE_SPAN.to_owned(),
                cat: Category::Gpu,
                start_ns: t0,
                end_ns: t0 + ns(ms),
                depth: 0,
            },
            ms,
        });
    }
    out
}

/// `dump` with its GPU sets as scopes on the lanes ([`spans`]), the lanes' names after its
/// threads, and the sets themselves taken off the frames.
pub fn into_lanes(mut dump: Dump) -> Dump {
    let l = lanes(&dump);
    let names = lane_names(&dump);
    dump.threads.extend(names);
    for f in &mut dump.frames {
        let s = spans(f, l);
        f.scopes.extend(s.into_iter().map(|s| s.scope));
        (f.gpu_ms, f.bake_gpu_ms) = (None, None);
    }
    dump
}

/// What the frame loop hands over each frame: whether it resolved the frame timer, the set it
/// read (with its age in resolves), and the live queue's last step.
#[derive(Clone, Copy, Debug, Default)]
pub struct HandOver<'a> {
    pub resolved: bool,
    pub set: Option<(&'a [f64], u64)>,
    /// The queue's step count, the submits it read back with a GPU time, and that time.
    pub bake: Option<(u64, u64, f64)>,
}

/// A set waiting for its frame to close: `ago` frames before the frame in flight.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Passes { ago: u64, ms: [f64; PASSES] },
    Bake { ms: f64 },
}

/// The frame loop's side of the lanes: the frames that resolved, and the queue's last step
/// seen, so a set goes to the frame that drew it and a step's bake time is filed once.
#[derive(Debug)]
pub struct Feed {
    /// The hand-overs so far; the frame in flight is number `calls`.
    calls: u64,
    /// The numbers of the last hand-overs that resolved, oldest first.
    resolved: std::collections::VecDeque<u64>,
    last_step: Option<u64>,
}

/// Resolves the feed remembers: more than the readback ring holds.
const KEEP: usize = 16;

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}

impl Feed {
    /// A feed before any frame.
    pub const fn new() -> Self {
        Self {
            calls: 0,
            resolved: std::collections::VecDeque::new(),
            last_step: None,
        }
    }

    /// One frame's hand-over, as the sets it files.
    pub fn take(&mut self, h: HandOver<'_>) -> Vec<Pending> {
        self.calls += 1;
        if h.resolved {
            if self.resolved.len() == KEEP {
                self.resolved.pop_front();
            }
            self.resolved.push_back(self.calls);
        }
        let mut out = Vec::new();
        if let Some((set, age)) = h.set
            && let Ok(ms) = <[f64; PASSES]>::try_from(set)
            && let Some(&at) = (self.resolved.len() as u64)
                .checked_sub(age + 1)
                .and_then(|i| self.resolved.get(i as usize))
        {
            out.push(Pending::Passes {
                ago: self.calls - at,
                ms,
            });
        }
        if let Some((step, read, ms)) = h.bake
            && self.last_step != Some(step)
        {
            self.last_step = Some(step);
            if read > 0 {
                out.push(Pending::Bake { ms });
            }
        }
        out
    }
}

/// Files `pending` (handed over in the frame `frames`' last one closed) into `frames`: a set
/// `ago` frames back goes to the frame whose index is that many below the last's.
pub fn file(frames: &mut std::collections::VecDeque<FrameRecord>, pending: Vec<Pending>) {
    let Some(last) = frames.back().map(|f| f.index) else {
        return;
    };
    for p in pending {
        let ago = match p {
            Pending::Passes { ago, .. } => ago,
            Pending::Bake { .. } => 0,
        };
        let Some(f) = last
            .checked_sub(ago)
            .and_then(|index| frames.iter_mut().rev().find(|f| f.index == index))
        else {
            continue;
        };
        match p {
            Pending::Passes { ms, .. } => f.gpu_ms = Some(ms),
            Pending::Bake { ms } => f.bake_gpu_ms = Some(ms),
        }
    }
}

/// Whether a live server runs ([`super::serve`]), so [`report_live`] sends the sets.
#[cfg(feature = "profiler")]
static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns [`report_live`] on while a server runs.
#[cfg(feature = "profiler")]
pub(super) fn serving(on: bool) {
    SERVING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The lanes' scope ids in puffin, registered once: the passes', `FRAME_PASSES` order, and
/// [`BAKE_SPAN`]'s.
#[cfg(feature = "profiler")]
fn live_ids() -> &'static (Vec<puffin::ScopeId>, puffin::ScopeId) {
    static IDS: std::sync::OnceLock<(Vec<puffin::ScopeId>, puffin::ScopeId)> =
        std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let details: Vec<puffin::ScopeDetails> = FRAME_PASSES
            .iter()
            .map(|p| format!("gpu:{p}"))
            .chain([BAKE_SPAN.to_owned()])
            .map(|n| puffin::ScopeDetails::from_scope_name(n).with_file("gpu timer"))
            .collect();
        let mut ids = puffin::GlobalProfiler::lock().register_user_scopes(&details);
        let bake = ids.pop().expect("one id a scope");
        (ids, bake)
    })
}

/// One lane's spans for the live stream: each `(id, ms)` end to end from `t0`, at depth 0,
/// with `data` on each.
#[cfg(feature = "profiler")]
fn live_stream(
    t0: i64,
    spans: impl Iterator<Item = (puffin::ScopeId, f64)>,
    data: &str,
) -> puffin::StreamInfo {
    let mut info = puffin::StreamInfo::default();
    let mut sum = 0.0;
    for (id, ms) in spans {
        let start = t0 + ns(sum);
        sum += ms;
        let (offset, _) = info.stream.begin_scope(|| start, id, data);
        info.stream.end_scope(offset, t0 + ns(sum));
        info.num_scopes += 1;
    }
    info.depth = usize::from(info.num_scopes > 0);
    info.range_ns = (t0, t0 + ns(sum));
    info
}

/// Sends `pending`'s sets to the live server's frame in flight, as the threads [`LANE`] and
/// [`BAKE_LANE`] through puffin's user scopes: a set's passes end to end from now, each
/// carrying how many frames back it was drawn; the bake's span from now too. Placed on the
/// CPU's clock at the hand-over, as approximate as the dump's lanes. Nothing without a server.
#[cfg(feature = "profiler")]
pub(super) fn report_live(pending: &[Pending]) {
    if pending.is_empty() || !SERVING.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (ids, bake) = live_ids();
    let now = puffin::now_ns();
    let lane = |name: &str| puffin::ThreadInfo {
        start_time_ns: None,
        name: name.to_owned(),
    };
    for p in pending {
        let (thread, info) = match p {
            Pending::Passes { ago, ms } => {
                let data = format!("drawn {ago} frames back");
                let spans = ids.iter().copied().zip(ms.iter().copied());
                (LANE, live_stream(now, spans, &data))
            }
            Pending::Bake { ms } => (
                BAKE_LANE,
                live_stream(now, std::iter::once((*bake, *ms)), ""),
            ),
        };
        puffin::GlobalProfiler::lock().report_user_scopes(lane(thread), &info.as_stream_into_ref());
    }
}

/// The frame loop's hand-over: filed for the frame in flight when a collector runs, or sent to
/// Tracy's GPU contexts under `profiler-tracy`; nothing otherwise.
pub fn hand_over(h: HandOver<'_>) {
    #[cfg(feature = "profiler")]
    super::collect::hand_over(h);
    #[cfg(feature = "profiler-tracy")]
    super::tracy::hand_over(h);
    #[cfg(not(any(feature = "profiler", feature = "profiler-tracy")))]
    let _ = h;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(k: f64) -> Vec<f64> {
        (0..PASSES).map(|i| k + i as f64 * 0.01).collect()
    }

    fn frame(index: u64) -> FrameRecord {
        FrameRecord {
            index,
            start_ns: 0,
            end_ns: 1,
            scopes: Vec::new(),
            gpu_ms: None,
            bake_gpu_ms: None,
            allocs: None,
            counters: Vec::new(),
        }
    }

    /// A set read two resolves after its own goes two frames back; a frame that did not
    /// resolve is skipped in the count; a step's bake time is filed once, and only when it
    /// read a timed submit.
    #[test]
    fn a_set_goes_to_the_frame_that_resolved_it() {
        let mut feed = Feed::default();
        let s = set(0.5);
        let h = |resolved, set, bake| HandOver {
            resolved,
            set,
            bake,
        };
        assert_eq!(feed.take(h(true, None, Some((1, 0, 9.0)))), []);
        assert_eq!(feed.take(h(false, None, Some((1, 0, 9.0)))), []);
        assert_eq!(feed.take(h(true, None, None)), []);
        let got = feed.take(h(true, Some((&s, 2)), Some((2, 3, 4.0))));
        let ms: [f64; PASSES] = s.as_slice().try_into().unwrap();
        // Resolves at hand-overs 1, 3, 4: age 2 is hand-over 1, three frames back.
        assert_eq!(
            got,
            [Pending::Passes { ago: 3, ms }, Pending::Bake { ms: 4.0 }]
        );
        assert_eq!(
            feed.take(h(true, Some((&s[..3], 0)), Some((2, 3, 4.0)))),
            []
        );

        let mut frames: std::collections::VecDeque<_> = (10..14).map(frame).collect();
        file(&mut frames, got);
        assert_eq!(frames[0].gpu_ms, Some(ms), "frame 10, three before 13");
        assert_eq!(frames[3].bake_gpu_ms, Some(4.0));
        assert!(frames[1].gpu_ms.is_none() && frames[3].gpu_ms.is_none());
    }

    /// The passes run end to end from the frame's `submit`, in `FRAME_PASSES` order, their
    /// nanoseconds summing to the total's; the bake span starts there too, on its own lane.
    #[test]
    fn spans_run_end_to_end_from_the_submit() {
        let s = set(0.123_456_7);
        let mut f = frame(0);
        f.scopes.push(ScopeRecord {
            tid: 0,
            name: SUBMIT.to_owned(),
            cat: Category::App,
            start_ns: 5_000,
            end_ns: 6_000,
            depth: 1,
        });
        f.gpu_ms = Some(s.as_slice().try_into().unwrap());
        f.bake_gpu_ms = Some(2.5);
        let v = spans(&f, (Some(1), Some(2)));
        assert_eq!(v.len(), PASSES + 1);
        assert_eq!(v[0].scope.start_ns, 5_000);
        for (i, w) in v[..PASSES].windows(2).enumerate() {
            assert_eq!(w[0].scope.end_ns, w[1].scope.start_ns, "pass {i}");
        }
        let names: Vec<String> = v[..PASSES].iter().map(|s| s.scope.name.clone()).collect();
        let want: Vec<String> = FRAME_PASSES.iter().map(|p| format!("gpu:{p}")).collect();
        assert_eq!(names, want);
        let total: f64 = s.iter().sum();
        assert_eq!(v[PASSES - 1].scope.end_ns - 5_000, ns(total));
        assert_eq!(v[PASSES].scope.tid, 2);
        assert_eq!(
            (v[PASSES].scope.start_ns, v[PASSES].scope.end_ns),
            (5_000, 2_505_000)
        );
    }
}
