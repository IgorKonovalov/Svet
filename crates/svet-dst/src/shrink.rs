//! The shrink: a failing scenario becomes a minimal one that fails the same way.
//!
//! A failure is kept while a trial fails the same invariant at a step of the same kind (an
//! edit, a stamp, a collapse, an input, a submission, a tick or a move; any step for the
//! end-of-run replay and re-simulation). The steps after the
//! failing one never ran, so they go first; then `ddmin` (Zeller and Hildebrandt's delta
//! debugging) removes halves, quarters and so on of what is left; then each surviving step's
//! parameters move toward smaller (a radius or a box halved, a centre halved toward the origin,
//! a prefab to the smallest, a rotation to the identity, an input's client to 0, a move's wish
//! halved and its jump and climb released) while the failure holds. Every trial
//! starts from a copy of one generated world ([`Start`]), and the whole shrink is bounded at
//! [`MAX_TRIALS`] trials. A planted fault rides on its step ([`Scenario::plant`]), so it fires
//! in a trial exactly when that step is kept.

use svet_world::{FIXED_ONE, Rot};

use crate::report::{Failure, Invariant};
use crate::run_from;
use crate::scenario::{Act, Scenario, ShapeSpec, Step};
use crate::world_steps::Start;

/// The most trials one shrink runs.
pub const MAX_TRIALS: usize = 2000;

/// A shrunk failure: the original, the minimal scenario and how it fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shrunk {
    /// The original scenario's failure.
    pub original: Failure,
    /// The original scenario's step count.
    pub original_steps: usize,
    /// The smallest scenario found that still fails.
    pub minimal: Scenario,
    /// The minimal scenario's failure, which a rerun of it reproduces.
    pub failure: Failure,
    /// The trials the shrink ran.
    pub trials: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Edit,
    Stamp,
    Collapse,
    Input,
    Submit,
    Tick,
    Move,
    Fault,
}

fn kind(s: &Step) -> Kind {
    match s {
        Step::Edit { .. } => Kind::Edit,
        Step::Stamp { .. } => Kind::Stamp,
        Step::Collapse(_) => Kind::Collapse,
        Step::Input { .. } => Kind::Input,
        Step::Submit(_) => Kind::Submit,
        Step::Tick => Kind::Tick,
        Step::Move(_) => Kind::Move,
        Step::Fault(_) => Kind::Fault,
    }
}

/// What makes two failures the same: the invariant and the kind of the failing step.
fn key(f: &Failure, s: &Scenario) -> (Invariant, Option<Kind>) {
    let at = match f.invariant {
        Invariant::Replay | Invariant::Resim | Invariant::Corrupt => None,
        _ => f.step.checked_sub(1).and_then(|i| s.steps.get(i)).map(kind),
    };
    (f.invariant, at)
}

struct Trials<'a> {
    start: &'a Start,
    want: (Invariant, Option<Kind>),
    n: usize,
}

impl Trials<'_> {
    /// Runs `s`; its failure when it fails the wanted way and the budget lasts.
    fn fails(&mut self, s: &Scenario) -> Option<Failure> {
        if self.n >= MAX_TRIALS {
            return None;
        }
        self.n += 1;
        match run_from(self.start, s, &mut |_| {}) {
            Err(f) if key(&f, s) == self.want => Some(f),
            _ => None,
        }
    }
}

/// `base` kept to the steps at `keep` (ascending indices), its plant following its step.
fn subset(base: &Scenario, keep: &[usize]) -> Scenario {
    Scenario {
        seed: base.seed,
        world: base.world,
        steps: keep.iter().map(|&i| base.steps[i]).collect(),
        plant: base
            .plant
            .and_then(|(p, at)| keep.iter().position(|&i| i == at).map(|j| (p, j))),
        net: base.net,
    }
}

/// Shrinks `scenario`, which fails with `failure` from `start` (its world's), to a minimal
/// scenario failing the same way.
pub fn shrink(start: &Start, scenario: &Scenario, failure: &Failure) -> Shrunk {
    let mut t = Trials {
        start,
        want: key(failure, scenario),
        n: 0,
    };
    // The steps after the failing one never ran.
    let mut base = scenario.clone();
    let mut fail = failure.clone();
    let end_of_run = matches!(failure.invariant, Invariant::Replay | Invariant::Resim);
    if !end_of_run && failure.step < base.steps.len() {
        let cut = subset(&base, &(0..failure.step).collect::<Vec<_>>());
        if let Some(f) = t.fails(&cut) {
            (base, fail) = (cut, f);
        }
    }
    let (keep, f) = ddmin(&mut t, &base, fail);
    let (minimal, failure_min) = smaller_params(&mut t, subset(&base, &keep), f);
    Shrunk {
        original: failure.clone(),
        original_steps: scenario.steps.len(),
        minimal,
        failure: failure_min,
        trials: t.n,
    }
}

/// Delta debugging over `base`'s step indices: a part, else a complement, that still fails
/// replaces the set; otherwise the parts get finer, until they are single steps.
fn ddmin(t: &mut Trials<'_>, base: &Scenario, mut fail: Failure) -> (Vec<usize>, Failure) {
    let mut cur: Vec<usize> = (0..base.steps.len()).collect();
    if !cur.is_empty()
        && let Some(f) = t.fails(&subset(base, &[]))
    {
        return (Vec::new(), f);
    }
    let mut n = 2;
    while cur.len() >= 2 {
        let parts = split(&cur, n);
        let mut next = None;
        for p in &parts {
            if let Some(f) = t.fails(&subset(base, p)) {
                next = Some((p.clone(), f, 2));
                break;
            }
        }
        // With two parts each complement is the other part, already tried.
        if next.is_none() && n > 2 {
            for k in 0..parts.len() {
                let comp: Vec<usize> = parts
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != k)
                    .flat_map(|(_, p)| p.iter().copied())
                    .collect();
                if let Some(f) = t.fails(&subset(base, &comp)) {
                    next = Some((comp, f, (n - 1).max(2)));
                    break;
                }
            }
        }
        match next {
            Some((keep, f, n2)) => (cur, fail, n) = (keep, f, n2),
            None if n >= cur.len() || t.n >= MAX_TRIALS => break,
            None => n = (n * 2).min(cur.len()),
        }
    }
    (cur, fail)
}

/// `v` cut into `n` contiguous parts of near-equal length.
fn split(v: &[usize], n: usize) -> Vec<Vec<usize>> {
    let (len, n) = (v.len(), n.min(v.len()));
    (0..n)
        .map(|k| v[k * len / n..(k + 1) * len / n].to_vec())
        .collect()
}

/// Each step's parameters moved toward smaller, one candidate at a time, while it fails.
fn smaller_params(t: &mut Trials<'_>, mut s: Scenario, mut fail: Failure) -> (Scenario, Failure) {
    let volumes: Vec<u64> = s
        .world
        .prefabs()
        .iter()
        .map(|p| p.size().iter().map(|&v| u64::from(v)).product())
        .collect();
    for i in 0..s.steps.len() {
        'step: while t.n < MAX_TRIALS {
            for c in candidates(&s.steps[i], &volumes) {
                let mut trial = s.clone();
                trial.steps[i] = c;
                if let Some(f) = t.fails(&trial) {
                    (s, fail) = (trial, f);
                    continue 'step;
                }
            }
            break;
        }
    }
    (s, fail)
}

/// Halved toward zero.
fn half3(v: [i32; 3]) -> [i32; 3] {
    v.map(|x| x / 2)
}

/// A radius halved, in eighths of a voxel and at least one eighth; `None` at the floor.
fn half_radius(r: i64) -> Option<i64> {
    let eighth = FIXED_ONE / 8;
    let h = (r / 2) / eighth * eighth;
    (h >= eighth && h < r).then_some(h)
}

/// The smaller variants of one step, the size first, then the place.
fn candidates(step: &Step, volumes: &[u64]) -> Vec<Step> {
    let mut out = Vec::new();
    match *step {
        Step::Edit { shape, mode } => {
            let mut push = |shape| out.push(Step::Edit { shape, mode });
            match shape {
                ShapeSpec::Sphere { c, r } => {
                    if let Some(r) = half_radius(r) {
                        push(ShapeSpec::Sphere { c, r });
                    }
                    push(ShapeSpec::Sphere { c: half3(c), r });
                }
                ShapeSpec::Box { min, max } => {
                    let size = [0, 1, 2].map(|k| max[k] - min[k]);
                    let small = size.map(|v| (v / 2).max(1));
                    let lo = [0, 1, 2].map(|k| min[k] + (size[k] - small[k]) / 2);
                    push(ShapeSpec::Box {
                        min: lo,
                        max: [0, 1, 2].map(|k| lo[k] + small[k]),
                    });
                    let c = [0, 1, 2].map(|k| (min[k] + max[k]).div_euclid(2));
                    let d = [0, 1, 2].map(|k| c[k] / 2 - c[k]);
                    push(ShapeSpec::Box {
                        min: [0, 1, 2].map(|k| min[k] + d[k]),
                        max: [0, 1, 2].map(|k| max[k] + d[k]),
                    });
                }
                ShapeSpec::Capsule { a, b, r } => {
                    if let Some(r) = half_radius(r) {
                        push(ShapeSpec::Capsule { a, b, r });
                    }
                    let b2 = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) / 2);
                    push(ShapeSpec::Capsule { a, b: b2, r });
                    let d = [0, 1, 2].map(|k| a[k] / 2 - a[k]);
                    push(ShapeSpec::Capsule {
                        a: [0, 1, 2].map(|k| a[k] + d[k]),
                        b: [0, 1, 2].map(|k| b[k] + d[k]),
                        r,
                    });
                }
                ShapeSpec::Tool { o, dir, max_t, r } => {
                    if let Some(r) = half_radius(r) {
                        push(ShapeSpec::Tool { o, dir, max_t, r });
                    }
                    let t2 = (max_t / 2) / FIXED_ONE * FIXED_ONE;
                    if t2 >= FIXED_ONE {
                        push(ShapeSpec::Tool {
                            o,
                            dir,
                            max_t: t2,
                            r,
                        });
                    }
                    push(ShapeSpec::Tool {
                        o: half3(o),
                        dir,
                        max_t,
                        r,
                    });
                }
            }
        }
        Step::Stamp { prefab, rot, at } => {
            let smallest = (0..volumes.len())
                .min_by_key(|&k| (volumes[k], k))
                .map_or(prefab, |k| k as u8);
            if volumes[usize::from(smallest)] < volumes[usize::from(prefab)] {
                out.push(Step::Stamp {
                    prefab: smallest,
                    rot,
                    at,
                });
            }
            if rot != Rot::IDENTITY {
                out.push(Step::Stamp {
                    prefab,
                    rot: Rot::IDENTITY,
                    at,
                });
            }
            out.push(Step::Stamp {
                prefab,
                rot,
                at: half3(at),
            });
        }
        Step::Collapse(_) | Step::Tick | Step::Fault(_) => {}
        Step::Input { client, act } => {
            if client > 0 {
                out.push(Step::Input { client: 0, act });
            }
            if let Some(a) = act {
                out.extend(smaller_acts(a, volumes).map(|a| Step::Input {
                    client,
                    act: Some(a),
                }));
            }
        }
        Step::Submit(a) => out.extend(smaller_acts(a, volumes).map(Step::Submit)),
        Step::Move(m) => {
            if m.jump || m.climb {
                out.push(Step::Move(svet_sim::MoveInput {
                    jump: false,
                    climb: false,
                    ..m
                }));
            }
            if m.wish != [0; 2] {
                out.push(Step::Move(svet_sim::MoveInput {
                    wish: m.wish.map(|w| w / 2),
                    ..m
                }));
            }
        }
    }
    out.retain(|c| c != step);
    out
}

/// The smaller variants of a net step's op, as those of the world step with the same op.
fn smaller_acts(a: Act, volumes: &[u64]) -> impl Iterator<Item = Act> {
    candidates(&a.step(), volumes)
        .into_iter()
        .filter_map(Act::of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_the_set_in_order() {
        let v: Vec<usize> = (0..7).collect();
        let parts = split(&v, 3);
        assert_eq!(parts, vec![vec![0, 1], vec![2, 3], vec![4, 5, 6]]);
        assert_eq!(split(&v, 9).len(), 7);
    }

    #[test]
    fn candidates_shrink_and_end() {
        let mut s = Step::Edit {
            shape: ShapeSpec::Sphere {
                c: [-9, 5, 1],
                r: 9 * FIXED_ONE + 32,
            },
            mode: svet_world::Mode::Carve,
        };
        let mut n = 0;
        while let Some(&c) = candidates(&s, &[1]).first() {
            s = c;
            n += 1;
            assert!(n < 64, "{s}");
        }
        assert_eq!(
            s,
            Step::Edit {
                shape: ShapeSpec::Sphere {
                    c: [0, 0, 0],
                    r: FIXED_ONE / 8
                },
                mode: svet_world::Mode::Carve,
            }
        );
    }

    #[test]
    fn a_kept_plant_follows_its_step() {
        let mut s = Scenario::generate(1, 10);
        s.plant = Some((crate::Plant::Counts, 6));
        let sub = subset(&s, &[2, 6, 9]);
        assert_eq!(sub.plant, Some((crate::Plant::Counts, 1)));
        assert_eq!(sub.steps[1], s.steps[6]);
        assert_eq!(subset(&s, &[2, 9]).plant, None);
    }
}
