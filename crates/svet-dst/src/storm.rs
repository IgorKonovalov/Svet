//! The streaming storm: a streamed world whose focus moves fast enough to load and evict past
//! the change feed's `Gone` cap, read by two readers that keep a copy of the world only from
//! the feed ([`Shadow`], ADR-0106). One pulls every step; the other is paused over the
//! storm's paused steps, so the cap trims removals it has not read (`removals_lost`), then
//! catches up at the pull's `max` a step.
//!
//! After every step: no pull returned more than [`MAX_PULL`]; each reader's unread entries
//! are at most the resident chunks, the demotions and loads in flight and the `Gone` cap (and,
//! after a settle, at most the resident chunks and the cap); and a reader that has read the
//! feed to its end, with nothing in flight, holds what the world holds. At the end the
//! streamer settles and both readers catch up and compare.
//!
//! A failing storm shrinks ([`shrink`]) by dropping the steps after the failing one and then
//! `ddmin` over the rest, and writes as a `.dst` text ([`format`], [`parse`]).

use std::fmt;
use std::sync::Arc;

use svet_net::test_logic::SplitMix64;
use svet_world::layout::FeedCaps;
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;
use svet_world::{ChunkCoord, StreamConfig, Streamer, World};

use crate::invariants::Shadow;
use crate::scenario::{Step, WorldSpec};
use crate::scenario_text::parse_step_line;
use crate::stream_steps::{NoiseSource, StreamStep, draw_edit, draw_move, focus_voxel, table};

/// Entries a reader pulls a step at most.
pub const MAX_PULL: usize = 16;

/// The feed's caps in a storm: few enough `Gone` entries that the paused reader falls behind
/// a trim, and a ring a few edits long.
pub const CAPS: FeedCaps = FeedCaps { gone: 8, ring: 16 };

/// The most trials one [`shrink`] runs.
pub const MAX_TRIALS: usize = 400;

/// Keeps the storm's stream apart from the world's noise seed.
const STORM_SALT: u64 = 0x0053_544f_524d;

/// The streamer of a storm: full radius 1, LOD radius 2, no hysteresis, one worker, chunks
/// kept in RAM. [`run`] drives it in lockstep ([`Streamer::set_lockstep`]): a focus step
/// queues loads and no worker takes them; a poll runs the worker until the queue is empty and
/// applies every result, in the queue's order. A storm, and the `.dst` file it shrinks to,
/// then fail the same way on every run, whatever the threads' timing.
pub fn config() -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full: 1,
            r_lod: 2,
            hysteresis: 0,
            clip: None,
        },
        workers: 1,
        persist: PersistConfig::default(),
    }
}

/// One step of a storm, and whether the second reader is paused over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StormStep {
    /// What the step does.
    pub step: StreamStep,
    /// The second reader does not pull at this step.
    pub paused: bool,
}

/// A seed's world and storm steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Storm {
    /// The seed the storm was drawn from.
    pub seed: u64,
    /// The world it streams.
    pub world: WorldSpec,
    /// Its steps, in order.
    pub steps: Vec<StormStep>,
}

impl Storm {
    /// `steps` steps drawn from `seed`: a settle, then a paused run of half the steps whose
    /// focus moves with odds 4 in 8 (a settle 2 in 8, a poll and an edit 1 in 8 each), then
    /// steps with even odds of an edit, a move, a poll and a settle. A move is one chunk
    /// along `x` or `y`, or along `z` within [`crate::stream_steps::FOCUS_Z`].
    pub fn generate(seed: u64, steps: usize) -> Self {
        let mut rng = SplitMix64(seed ^ STORM_SALT);
        let world = WorldSpec {
            noise_seed: rng.next_u64(),
        };
        let start = 1 + rng.range(0, (steps / 8) as i64) as usize;
        let paused = start..start + steps / 2;
        let mut focus = [0i32; 3];
        let mut out = vec![StormStep {
            step: StreamStep::Settle,
            paused: false,
        }];
        while out.len() < steps {
            let storm = paused.contains(&out.len());
            let pick = rng.range(0, 7);
            let step = match (storm, pick) {
                (true, 0..=3) | (false, 2 | 3) => {
                    let d = draw_move(&mut rng, focus);
                    focus = [0, 1, 2].map(|k| focus[k] + d[k]);
                    StreamStep::Focus(d)
                }
                (true, 4 | 5) | (false, 6 | 7) => StreamStep::Settle,
                (true, 6) | (false, 4 | 5) => StreamStep::Poll,
                _ => draw_edit(&mut rng, focus),
            };
            out.push(StormStep {
                step,
                paused: storm,
            });
        }
        Self {
            seed,
            world,
            steps: out,
        }
    }
}

/// A storm's failure: the step it failed at (the step count for the end-of-run catch-up),
/// the check and what differed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StormFailure {
    /// The storm's seed.
    pub seed: u64,
    /// The step the check failed at, from 1; the step count for the end-of-run catch-up.
    pub step: usize,
    /// `pull` (a pull's size or an entry the reader could not apply), `unread` (the bound) or
    /// `shadow` (a caught-up reader's copy against the world).
    pub check: &'static str,
    /// The reader, `first` or `second`, and what differed.
    pub detail: String,
}

impl fmt::Display for StormFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "seed {:#x} step {} {}: {}",
            self.seed, self.step, self.check, self.detail
        )
    }
}

/// What a storm saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StormSummary {
    /// Steps run.
    pub steps: usize,
    /// Edits the world applied.
    pub edits_applied: u64,
    /// Entries each reader pulled: the first, the second.
    pub pulled: [u64; 2],
    /// Pulls that reported `removals_lost`, per reader.
    pub removals_lost: [u64; 2],
    /// Comparisons with the world that passed, per reader.
    pub compared: [u64; 2],
    /// The largest unread count either reader had after a step.
    pub max_unread: usize,
}

/// Runs `storm`. `setup` sees the world before the first step (the mutant test plants its
/// fault there).
pub fn run(storm: &Storm, setup: &dyn Fn(&World)) -> Result<StormSummary, StormFailure> {
    let seed = storm.seed;
    let (mut writer, mut res) = World::new(&table()).with_feed_caps(CAPS).into_writer();
    let world = Arc::clone(writer.world());
    setup(&world);
    let mut streamer = Streamer::new(Arc::new(NoiseSource(storm.world)), config());
    streamer.set_lockstep(true);
    // A seeded view (ADR-0116): it may move a far field's arrival order and nothing the
    // checks read. This scenario streams no clip level, so here it is only taken.
    streamer.set_view(Some(svet_world::stream::StreamView::new(
        [[16384, 0, 0], [0, -16384, 0], [0, 0, 16384]][(seed % 3) as usize],
        4096 + (seed >> 8) as i32 % 8192,
    )));
    let mut focus = ChunkCoord([0; 3]);
    streamer.update(&[focus_voxel(focus)]);
    let mut readers = [Shadow::default(), Shadow::default()];
    let mut sum = StormSummary::default();
    let n = storm.steps.len();
    for (i, s) in storm.steps.iter().enumerate() {
        let fail = |check, reader: usize, detail: String| StormFailure {
            seed,
            step: i + 1,
            check,
            detail: format!("{} reader: {detail}", ["first", "second"][reader]),
        };
        let settled = match s.step {
            StreamStep::Edit { .. } => {
                let op = s.step.edit_op(&world).expect("an edit step");
                if writer.apply(&op).is_ok() {
                    sum.edits_applied += 1;
                }
                false
            }
            StreamStep::Focus(d) => {
                focus = ChunkCoord([0, 1, 2].map(|k| focus.0[k] + d[k]));
                streamer.update(&[focus_voxel(focus)]);
                false
            }
            StreamStep::Poll => {
                streamer.poll(&mut res);
                false
            }
            StreamStep::Settle => {
                streamer.wait_idle(&mut res);
                true
            }
            StreamStep::Sync => false,
        };
        for (r, shadow) in readers.iter_mut().enumerate() {
            if r == 1 && s.paused {
                continue;
            }
            shadow
                .pull(&world, MAX_PULL)
                .map_err(|e| fail("pull", r, e))?;
        }
        let st = streamer.stats();
        let resident = st.resident_full + st.resident_lod;
        for (r, shadow) in readers.iter_mut().enumerate() {
            let unread = shadow.unread(&world);
            sum.max_unread = sum.max_unread.max(unread);
            let bound = resident + st.in_flight + CAPS.gone;
            if unread > bound {
                return Err(fail(
                    "unread",
                    r,
                    format!(
                        "{unread} unread, past {resident} resident + {} in flight + {} cap",
                        st.in_flight, CAPS.gone
                    ),
                ));
            }
            if settled && unread > resident + CAPS.gone {
                return Err(fail(
                    "unread",
                    r,
                    format!(
                        "{unread} unread after a settle, past {resident} resident + {} cap",
                        CAPS.gone
                    ),
                ));
            }
            // A paused reader's `caught_up` is its last pull's, before the steps it skipped.
            let pulled = r == 0 || !s.paused;
            if pulled && shadow.caught_up && st.in_flight == 0 {
                shadow
                    .equals_world(&world)
                    .map_err(|e| fail("shadow", r, e))?;
            }
        }
    }
    streamer.wait_idle(&mut res);
    for (r, shadow) in readers.iter_mut().enumerate() {
        let fail = |check, detail: String| StormFailure {
            seed,
            step: n,
            check,
            detail: format!("{} reader: {detail}", ["first", "second"][r]),
        };
        // The catch-up's pulls are bounded by what is unread now, at `MAX_PULL` a pull.
        let pulls = shadow.unread(&world).div_ceil(MAX_PULL) + 1;
        for _ in 0..pulls {
            shadow.pull(&world, MAX_PULL).map_err(|e| fail("pull", e))?;
        }
        if !shadow.caught_up {
            return Err(fail("pull", format!("not caught up after {pulls} pulls")));
        }
        shadow.equals_world(&world).map_err(|e| fail("shadow", e))?;
        sum.pulled[r] = shadow.pulled;
        sum.removals_lost[r] = shadow.removals_lost;
        sum.compared[r] = shadow.compared;
    }
    sum.steps = n;
    Ok(sum)
}

/// A shrunk storm failure: the minimal storm, its failure and the trials run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StormShrunk {
    /// The smallest storm found that still fails the same check.
    pub minimal: Storm,
    /// Its failure.
    pub failure: StormFailure,
    /// The trials the shrink ran.
    pub trials: usize,
}

/// Shrinks `storm`, which fails with `failure` under `setup`: the steps after the failing
/// one go, then `ddmin` removes halves, quarters and so on while the run still fails the same
/// check, within [`MAX_TRIALS`] trials. The first step (the settle that loads the start) stays.
pub fn shrink(storm: &Storm, setup: &dyn Fn(&World), failure: &StormFailure) -> StormShrunk {
    let mut trials = 0;
    let mut best = storm.clone();
    best.steps.truncate(failure.step.min(storm.steps.len()));
    let mut best_failure = failure.clone();
    let fails = |steps: &[StormStep], trials: &mut usize| -> Option<StormFailure> {
        *trials += 1;
        let trial = Storm {
            steps: steps.to_vec(),
            ..storm.clone()
        };
        run(&trial, setup)
            .err()
            .filter(|f| f.check == failure.check)
    };
    if let Some(f) = fails(&best.steps, &mut trials) {
        best_failure = f;
    }
    let mut parts = 2;
    while best.steps.len() > 2 && trials < MAX_TRIALS {
        let len = best.steps.len() - 1;
        let size = len.div_ceil(parts);
        let mut reduced = None;
        for k in 0..parts {
            let (lo, hi) = (1 + k * size, (1 + (k + 1) * size).min(len + 1));
            if lo >= hi || trials >= MAX_TRIALS {
                continue;
            }
            let rest: Vec<StormStep> = best.steps[..lo]
                .iter()
                .chain(&best.steps[hi..])
                .copied()
                .collect();
            if let Some(f) = fails(&rest, &mut trials) {
                reduced = Some((rest, f));
                break;
            }
        }
        if let Some((rest, f)) = reduced {
            best.steps = rest;
            best_failure = f;
            parts = (parts - 1).max(2);
            continue;
        }
        if parts >= len {
            break;
        }
        parts = (parts * 2).min(len);
    }
    StormShrunk {
        minimal: best,
        failure: best_failure,
        trials,
    }
}

/// `storm` as text: `storm seed`, `world noise seed`, then one step a line (the streamed
/// schedules' grammar), `paused ` before a step the second reader skips; `note` as a comment.
pub fn format(storm: &Storm, note: Option<&StormFailure>) -> String {
    let mut out = String::from("# svet-dst storm\n");
    if let Some(f) = note {
        out.push_str(&format!("# fails: {f}\n"));
    }
    out.push_str(&format!("storm seed {:#x}\n", storm.seed));
    out.push_str(&format!("world noise seed {:#x}\n", storm.world.noise_seed));
    for s in &storm.steps {
        let paused = if s.paused { "paused " } else { "" };
        out.push_str(&format!("{paused}{}\n", s.step));
    }
    out
}

/// Parses [`format`]'s text; blank lines and `#` comments are skipped.
pub fn parse(text: &str) -> Result<Storm, String> {
    let mut seed = None;
    let mut noise = None;
    let mut steps = Vec::new();
    let hex =
        |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|e| e.to_string());
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |e: String| format!("line {}: {e}", n + 1);
        if let Some(v) = line.strip_prefix("storm seed ") {
            seed = Some(hex(v).map_err(at)?);
            continue;
        }
        if let Some(v) = line.strip_prefix("world noise seed ") {
            noise = Some(hex(v).map_err(at)?);
            continue;
        }
        let (paused, body) = match line.strip_prefix("paused ") {
            Some(b) => (true, b),
            None => (false, line),
        };
        let step = parse_stream_step(body).map_err(at)?;
        steps.push(StormStep { step, paused });
    }
    Ok(Storm {
        seed: seed.ok_or("no `storm seed` line")?,
        world: WorldSpec {
            noise_seed: noise.ok_or("no `world noise seed` line")?,
        },
        steps,
    })
}

/// One streamed step as [`StreamStep`]'s `Display` prints it.
fn parse_stream_step(s: &str) -> Result<StreamStep, String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    match words.as_slice() {
        ["poll"] => Ok(StreamStep::Poll),
        ["settle"] => Ok(StreamStep::Settle),
        ["sync"] => Ok(StreamStep::Sync),
        ["focus", d @ ..] if d.len() == 3 => {
            let mut v = [0; 3];
            for (k, w) in d.iter().enumerate() {
                v[k] = w.parse().map_err(|e| format!("{w:?}: {e}"))?;
            }
            Ok(StreamStep::Focus(v))
        }
        ["edit", ..] => match parse_step_line(s)? {
            Step::Edit { shape, mode } => Ok(StreamStep::Edit { shape, mode }),
            other => Err(format!("not an edit: {other}")),
        },
        _ => Err(format!("unknown step {s:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The storm follows its seed, pauses the second reader over a run of focus moves, and
    /// its text reads back as itself.
    #[test]
    fn a_storm_follows_its_seed_and_reads_back() {
        let s = Storm::generate(4, 48);
        assert_eq!(s, Storm::generate(4, 48));
        assert_ne!(s, Storm::generate(5, 48));
        assert_eq!(s.steps.len(), 48);
        let paused: Vec<_> = s.steps.iter().filter(|x| x.paused).collect();
        assert_eq!(paused.len(), 24);
        let moves = paused
            .iter()
            .filter(|x| matches!(x.step, StreamStep::Focus(_)))
            .count();
        assert!(moves >= 6, "{moves} moves in the pause");
        assert_eq!(parse(&format(&s, None)).unwrap(), s);
    }
}
