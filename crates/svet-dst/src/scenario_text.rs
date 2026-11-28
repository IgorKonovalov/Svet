//! The scenario file: a header and one step per line, in the grammar the command's step lines
//! print ([`Step`]'s `Display`), so a person edits it and an agent writes it.
//!
//! ```text
//! # comment
//! seed 0x0
//! world noise seed 0xe220a8397b1dcdaf
//! extent -1 -1 -1 1 1 1
//! plant counts step 1
//! edit sphere 12 -40 7 r 9.125 carve
//! stamp 2 rot 3 at 0 8 0
//! collapse 0x00000000000000ff
//! ```
//!
//! `seed` is the scenario's seed (what a failure names; 0 when absent), `world noise seed` the
//! world's generator seed, `extent` must be the harness's world, and `plant P step N` attaches
//! a planted fault to step `N` (counting from 1). A `net` line makes it a net scenario, whose
//! steps are `input`, `submit`, `tick` and `move` lines only:
//!
//! ```text
//! net
//! input 0 edit sphere 3 -4 0 r 2 carve
//! input 2 seeded
//! submit stamp 1 rot 0 at 0 0 0
//! move 128 -40 jump
//! tick
//! ```
//!
//! Blank lines and `#` lines are skipped.

use std::fmt::Write as _;

use svet_net::sim::Faults;
use svet_sim::MoveInput;
use svet_world::{FIXED_ONE, MaterialId, Mode, Rot};

use crate::report::{Failure, Plant};
use crate::scenario::{
    Act, CLIENTS, EXTENT_MAX, EXTENT_MIN, PREFABS, Scenario, ShapeSpec, Step, WorldSpec,
};

/// The file's text for `scenario`; `note`, when given, goes in a comment line before the steps
/// (the failure the scenario reproduces).
pub fn format(scenario: &Scenario, note: Option<&Failure>) -> String {
    let mut out = String::from("# svet-dst scenario\n");
    let _ = writeln!(out, "seed {:#x}", scenario.seed);
    let _ = writeln!(out, "world noise seed {:#018x}", scenario.world.noise_seed);
    let [a, b, c] = EXTENT_MIN;
    let [d, e, f] = EXTENT_MAX;
    let _ = writeln!(out, "extent {a} {b} {c} {d} {e} {f}");
    if scenario.net {
        out.push_str("net\n");
    }
    if let Some((p, i)) = scenario.plant {
        let _ = writeln!(out, "plant {} step {}", p.name(), i + 1);
    }
    if let Some(fail) = note {
        let _ = writeln!(
            out,
            "# fails: step {} {}: {}",
            fail.step, fail.invariant, fail.detail
        );
    }
    for step in &scenario.steps {
        let _ = writeln!(out, "{step}");
    }
    out
}

/// Parses a scenario file. The error names the line.
pub fn parse(text: &str) -> Result<Scenario, String> {
    let (mut seed, mut noise, mut plant, mut steps) = (0, None, None, Vec::new());
    let mut net = false;
    // The line of each step, for the check that a file does not mix world and net steps.
    let mut lines = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |e: String| format!("line {}: {e}: {line:?}", n + 1);
        let mut t = Tokens(line.split_whitespace());
        match t.peek() {
            Some("seed") => {
                t.word("seed").map_err(at)?;
                seed = t.u64().map_err(at)?;
            }
            Some("world") => {
                t.words(&["world", "noise", "seed"]).map_err(at)?;
                noise = Some(t.u64().map_err(at)?);
            }
            Some("extent") => {
                t.word("extent").map_err(at)?;
                let lo = t.v3().map_err(at)?;
                let hi = t.v3().map_err(at)?;
                if (lo, hi) != (EXTENT_MIN, EXTENT_MAX) {
                    return Err(at("the harness's world is extent -1 -1 -1 1 1 1".into()));
                }
            }
            Some("net") => {
                t.word("net").map_err(at)?;
                net = true;
            }
            Some("plant") => {
                t.word("plant").map_err(at)?;
                let p: Plant = t.next().map_err(at)?.parse().map_err(at)?;
                t.word("step").map_err(at)?;
                let i = t.int::<usize>().map_err(at)?;
                if i == 0 {
                    return Err(at("steps count from 1".into()));
                }
                plant = Some((p, i - 1));
            }
            _ => {
                steps.push(parse_step(&mut t).map_err(at)?);
                lines.push(n + 1);
            }
        }
        t.end().map_err(at)?;
    }
    if let Some((s, n)) = steps.iter().zip(&lines).find(|(s, _)| s.is_net() != net) {
        let kind = if net { "a net" } else { "a world" };
        return Err(format!(
            "line {n}: {s:?} is not a step of {kind} scenario (a `net` line makes a net scenario)",
            s = s.to_string()
        ));
    }
    let noise_seed = noise.ok_or("no `world noise seed` line")?;
    if let Some((_, i)) = plant
        && i >= steps.len()
    {
        return Err(format!(
            "the plant names step {}, the file has {}",
            i + 1,
            steps.len()
        ));
    }
    Ok(Scenario {
        seed,
        world: WorldSpec { noise_seed },
        steps,
        plant,
        net,
    })
}

/// Parses one step line (without the header keywords).
pub fn parse_step_line(line: &str) -> Result<Step, String> {
    let mut t = Tokens(line.split_whitespace());
    let s = parse_step(&mut t)?;
    t.end()?;
    Ok(s)
}

fn parse_step(t: &mut Tokens<'_>) -> Result<Step, String> {
    match t.next()? {
        "edit" => {
            let shape = match t.next()? {
                "sphere" => {
                    let c = t.v3()?;
                    t.word("r")?;
                    ShapeSpec::Sphere { c, r: t.fixed()? }
                }
                "box" => ShapeSpec::Box {
                    min: t.v3()?,
                    max: t.v3()?,
                },
                "capsule" => {
                    let (a, b) = (t.v3()?, t.v3()?);
                    t.word("r")?;
                    ShapeSpec::Capsule {
                        a,
                        b,
                        r: t.fixed()?,
                    }
                }
                "tool" => {
                    let o = t.v3()?;
                    t.word("dir")?;
                    let dir = [t.int()?, t.int()?, t.int()?];
                    t.word("t")?;
                    let max_t = t.fixed()?;
                    t.word("r")?;
                    ShapeSpec::Tool {
                        o,
                        dir,
                        max_t,
                        r: t.fixed()?,
                    }
                }
                s => return Err(format!("unknown shape {s:?}")),
            };
            let mode = match t.next()? {
                "carve" => Mode::Carve,
                "fill" => Mode::Fill(t.int::<MaterialId>()?),
                "replace" => Mode::Replace {
                    from: t.int()?,
                    to: t.int()?,
                },
                m => return Err(format!("unknown mode {m:?}")),
            };
            Ok(Step::Edit { shape, mode })
        }
        "stamp" => {
            let prefab = t.int::<u8>()?;
            if prefab >= PREFABS {
                return Err(format!("prefab {prefab}: the harness has {PREFABS}"));
            }
            t.word("rot")?;
            let r = t.int::<u8>()?;
            let rot = Rot::from_index(r).ok_or(format!("rotation {r}: there are 24"))?;
            t.word("at")?;
            Ok(Step::Stamp {
                prefab,
                rot,
                at: t.v3()?,
            })
        }
        "collapse" => Ok(Step::Collapse(t.u64()?)),
        "input" => {
            let client = t.int::<u8>()?;
            if client >= CLIENTS {
                return Err(format!("client {client}: the harness has {CLIENTS}"));
            }
            if t.peek() == Some("seeded") {
                t.word("seeded")?;
                return Ok(Step::Input { client, act: None });
            }
            Ok(Step::Input {
                client,
                act: Some(parse_act(t)?),
            })
        }
        "submit" => Ok(Step::Submit(parse_act(t)?)),
        "tick" => Ok(Step::Tick),
        "fault" => {
            t.word("delay")?;
            let delay = (t.int()?, t.int()?);
            t.word("drop")?;
            let drop_ppm = t.int()?;
            t.word("dup")?;
            let dup_ppm = t.int()?;
            t.word("partition")?;
            let partition = if t.peek() == Some("none") {
                t.word("none")?;
                None
            } else {
                Some((t.int()?, t.int()?))
            };
            t.word("clog")?;
            let clog = t.int()?;
            let ordered = match t.next()? {
                "ordered" => true,
                "unordered" => false,
                w => return Err(format!("expected ordered or unordered, found {w:?}")),
            };
            crate::fault_steps::validate(Faults {
                delay,
                drop_ppm,
                dup_ppm,
                partition,
                clog,
                ordered,
            })
            .map(Step::Fault)
        }
        "move" => {
            let wish = [t.int()?, t.int()?];
            let (mut jump, mut climb) = (false, false);
            if t.peek() == Some("jump") {
                t.word("jump")?;
                jump = true;
            }
            if t.peek() == Some("climb") {
                t.word("climb")?;
                climb = true;
            }
            Ok(Step::Move(MoveInput { wish, jump, climb }))
        }
        s => Err(format!("unknown step {s:?}")),
    }
}

/// An `edit` or `stamp` step's words, as the op of a net step.
fn parse_act(t: &mut Tokens<'_>) -> Result<Act, String> {
    match t.peek() {
        Some("edit" | "stamp") => Ok(Act::of(parse_step(t)?).expect("an edit or a stamp")),
        Some(w) => Err(format!("expected an edit or a stamp, found {w:?}")),
        None => Err("the line ends early".into()),
    }
}

struct Tokens<'a>(std::str::SplitWhitespace<'a>);

impl<'a> Tokens<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.0.clone().next()
    }

    fn next(&mut self) -> Result<&'a str, String> {
        self.0
            .next()
            .ok_or_else(|| "the line ends early".to_string())
    }

    fn word(&mut self, w: &str) -> Result<(), String> {
        match self.next()? {
            got if got == w => Ok(()),
            got => Err(format!("expected {w:?}, found {got:?}")),
        }
    }

    fn words(&mut self, ws: &[&str]) -> Result<(), String> {
        ws.iter().try_for_each(|w| self.word(w))
    }

    fn end(&mut self) -> Result<(), String> {
        match self.0.next() {
            None => Ok(()),
            Some(extra) => Err(format!("unexpected {extra:?}")),
        }
    }

    fn int<T: std::str::FromStr>(&mut self) -> Result<T, String> {
        let s = self.next()?;
        s.parse().map_err(|_| format!("bad integer {s:?}"))
    }

    fn v3(&mut self) -> Result<[i32; 3], String> {
        Ok([self.int()?, self.int()?, self.int()?])
    }

    fn u64(&mut self) -> Result<u64, String> {
        let s = self.next()?;
        match s.strip_prefix("0x") {
            Some(h) => u64::from_str_radix(h, 16),
            None => s.parse(),
        }
        .map_err(|_| format!("bad number {s:?}"))
    }

    /// A length in voxels, `9` or `9.125`, exact in 1/256 voxel.
    fn fixed(&mut self) -> Result<i64, String> {
        let s = self.next()?;
        parse_voxels(s).ok_or_else(|| format!("bad length {s:?} (voxels, exact in 1/256)"))
    }
}

/// `9`, `-2.5` or `0.00390625` voxels in fixed point; `None` unless exact in 1/256.
fn parse_voxels(s: &str) -> Option<i64> {
    let (neg, body) = match s.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, s),
    };
    let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 8 {
        return None;
    }
    if !frac.bytes().all(|b| b.is_ascii_digit()) || (body.contains('.') && frac.is_empty()) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let scale = 10_i64.pow(frac.len() as u32);
    let frac_num: i64 = if frac.is_empty() {
        0
    } else {
        frac.parse().ok()?
    };
    if (frac_num * FIXED_ONE) % scale != 0 {
        return None;
    }
    let v = whole.checked_mul(FIXED_ONE)? + frac_num * FIXED_ONE / scale;
    Some(if neg { -v } else { v })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_print_and_parse_exactly() {
        for v in [0, 1, 32, 256, 2336, 6144, -96, 257] {
            let s = crate::scenario::Voxels(v).to_string();
            assert_eq!(parse_voxels(&s), Some(v), "{s}");
        }
        assert_eq!(crate::scenario::Voxels(2336).to_string(), "9.125");
        assert_eq!(crate::scenario::Voxels(1).to_string(), "0.00390625");
        assert_eq!(parse_voxels("0.1"), None);
        assert_eq!(parse_voxels("1."), None);
        assert_eq!(parse_voxels("x"), None);
    }

    #[test]
    fn a_generated_scenario_round_trips_through_its_text() {
        let mut s = Scenario::generate(5, 200);
        s.plant = Some((Plant::Support, 17));
        let text = format(&s, None);
        assert_eq!(parse(&text), Ok(s));
    }

    #[test]
    fn a_generated_net_scenario_round_trips_through_its_text() {
        let mut s = Scenario::generate_net(2, 40);
        s.plant = Some((Plant::Desync, 9));
        let text = format(&s, None);
        assert!(text.contains("\nnet\n"), "{text}");
        assert!(text.contains("\ntick\n"), "{text}");
        assert_eq!(parse(&text), Ok(s));
        let m = parse_step_line("move -3 7 jump climb").unwrap();
        assert_eq!(m.to_string(), "move -3 7 jump climb");
        assert_eq!(
            parse_step_line("input 1 seeded").unwrap(),
            Step::Input {
                client: 1,
                act: None
            }
        );
        assert!(parse_step_line("input 3 seeded").is_err());
        assert!(parse_step_line("submit collapse 0x1").is_err());
    }

    #[test]
    fn a_file_does_not_mix_world_and_net_steps() {
        let e = parse("world noise seed 1\nnet\ntick\nedit box 0 0 0 1 1 1 carve\n").unwrap_err();
        assert!(e.starts_with("line 4: "), "{e}");
        let e = parse("world noise seed 1\ntick\n").unwrap_err();
        assert!(e.starts_with("line 2: "), "{e}");
    }

    #[test]
    fn a_bad_line_is_named() {
        let e = parse("world noise seed 1\nedit sphere 1 2 r 3 carve\n").unwrap_err();
        assert!(e.starts_with("line 2: "), "{e}");
        let e = parse("world noise seed 1\nextent 0 0 0 1 1 1\n").unwrap_err();
        assert!(e.starts_with("line 2: "), "{e}");
        assert!(parse("edit box 0 0 0 1 1 1 carve\n").is_err());
    }
}
