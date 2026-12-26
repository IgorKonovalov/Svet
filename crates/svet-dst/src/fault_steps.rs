//! Channel faults in a net scenario: the two modes, the `fault` step's text, and the oracle the
//! `Clients` checks under faults read.
//!
//! A [`Step::Fault`] sets every link of the run's [`svet_net::sim::SimNet`] (both directions of each client)
//! from that step on. **Mode R** (reliable): an ordered link without drops, with delays,
//! partitions that hold and duplicates; every owned client ends equal to the server, no client
//! raises `Lost`. **Mode L** (lossy): 5 % of messages dropped, on an ordered link for an even
//! seed and an unordered one (partitions drop, delays reorder) for an odd seed; the first gap
//! each client's messages show must raise `Lost` at that step with the seq the oracle names, and
//! an owned client's world must stay the server's log replayed below it.
//!
//! The oracle is the harness's tap on each client's link ([`Tap`]): the set of seqs the client
//! was handed, in delivery order, and the first message that arrived while a lower seq was
//! still missing. It is a set, not the client's counter, so it checks the counter.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use svet_net::message::Message;
use svet_net::sim::Faults;
use svet_world::{OpLog, PrefabRegistry, World};

use crate::scenario::{Scenario, Step};

/// Keeps the net's draws apart from the scenario's.
pub const NET_SALT: u64 = 0x4e45_5453_494d;

/// The ticks of `advance` and `poll` after the last server tick, past every delay a mode R link
/// gives (delay 8 plus a 4-tick partition hold).
pub const DRAIN: u64 = 16;

/// A fault mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Mode R: ordered, no drops; delays, partitions that hold and duplicates.
    Reliable,
    /// Mode L: 5 % drops, ordered for an even seed and unordered for an odd one.
    Lossy,
}

/// Mode `mode`'s faults for seed `seed`: see the module documentation.
pub fn faults(mode: Mode, seed: u64) -> Faults {
    let r = Faults {
        delay: (0, 8),
        drop_ppm: 0,
        dup_ppm: 20_000,
        partition: Some((16, 4)),
        clog: 0,
        ordered: true,
    };
    match mode {
        Mode::Reliable => r,
        Mode::Lossy => Faults {
            drop_ppm: 50_000,
            ordered: seed & 1 == 0,
            ..r
        },
    }
}

/// Seed `seed`'s net scenario of `ticks` ticks ([`Scenario::generate_net`]) with mode `mode`'s
/// faults set by a first step.
pub fn generate(seed: u64, ticks: usize, mode: Mode) -> Scenario {
    let mut s = Scenario::generate_net(seed, ticks);
    s.steps.insert(0, Step::Fault(faults(mode, seed)));
    s
}

/// A `fault` step's words: `fault delay LO HI drop PPM dup PPM partition (EVERY HOLD | none)
/// clog TICKS (ordered | unordered)`.
pub struct FaultText(pub Faults);

impl fmt::Display for FaultText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let x = self.0;
        write!(
            f,
            "fault delay {} {} drop {} dup {} partition ",
            x.delay.0, x.delay.1, x.drop_ppm, x.dup_ppm
        )?;
        match x.partition {
            Some((every, hold)) => write!(f, "{every} {hold}")?,
            None => f.write_str("none")?,
        }
        let order = if x.ordered { "ordered" } else { "unordered" };
        write!(f, " clog {} {order}", x.clog)
    }
}

/// `f` when a link can take it: the delay's low end at most its high end, each chance at
/// most 1 000 000 ppm, a partition's period above 0.
pub fn validate(f: Faults) -> Result<Faults, String> {
    if f.delay.0 > f.delay.1 {
        return Err(format!(
            "delay {} {}: the low end is above the high",
            f.delay.0, f.delay.1
        ));
    }
    if f.drop_ppm > 1_000_000 || f.dup_ppm > 1_000_000 {
        return Err("a chance is over 1 000 000 ppm".into());
    }
    if f.partition.is_some_and(|(every, _)| every == 0) {
        return Err("a partition every 0 ticks".into());
    }
    Ok(f)
}

/// The first message a client was handed while a lower seq was still missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The step (a tick, or the end of the run for the drain) it was handed at.
    pub step: usize,
    /// The lowest seq not yet handed then.
    pub expected: u32,
    /// The message's seq.
    pub got: u32,
}

/// The harness's record of one client's link: the seqs handed to the client so far.
#[derive(Debug, Default)]
pub struct Tap {
    handed: BTreeSet<u32>,
    /// The first gap, once one showed.
    pub gap: Option<Gap>,
}

impl Tap {
    /// Records the message `bytes` handed to the client at step `step`.
    pub fn hand(&mut self, bytes: &[u8], step: usize) {
        let seq = match Message::decode(bytes) {
            Ok(
                Message::Applied { seq, .. }
                | Message::Refused { seq, .. }
                | Message::Boundary { seq, .. },
            ) => seq,
            _ => return,
        };
        if self.gap.is_none() {
            let lowest_missing = (0..seq).find(|s| !self.handed.contains(s));
            if let Some(expected) = lowest_missing.filter(|_| !self.handed.contains(&seq)) {
                self.gap = Some(Gap {
                    step,
                    expected,
                    got: seq,
                });
            }
        }
        self.handed.insert(seq);
    }
}

/// `start` with the entries of `log` below seq `below` replayed: what a client that applied
/// every seq before `below` and nothing after holds.
pub fn replayed_below(
    start: World,
    log: &OpLog,
    prefabs: &PrefabRegistry,
    below: u32,
) -> Arc<World> {
    let mut part = OpLog::new();
    for e in log.entries().iter().filter(|e| e.seq() < below) {
        match e.op() {
            Some(op) => part.record(e.tick(), e.seq(), op.clone()),
            None => part.record_boundary(e.tick(), e.seq()),
        }
    }
    let (mut writer, _) = start.into_writer();
    let _ = writer.replay(&part, prefabs);
    Arc::clone(writer.world())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_line_round_trips() {
        for f in [
            faults(Mode::Reliable, 0),
            faults(Mode::Lossy, 1),
            Faults::NONE,
        ] {
            let text = FaultText(f).to_string();
            let back = crate::scenario_text::parse_step_line(&text).unwrap();
            assert_eq!(back, Step::Fault(f), "{text}");
        }
        assert!(
            crate::scenario_text::parse_step_line(
                "fault delay 3 2 drop 0 dup 0 partition none clog 0 ordered"
            )
            .is_err()
        );
    }

    #[test]
    fn the_tap_names_the_first_gap_and_only_it() {
        let m = |seq| Message::Boundary { tick: 0, seq }.encode();
        let mut t = Tap::default();
        for (seq, step) in [(0, 1), (1, 1), (1, 2), (3, 2), (2, 3), (5, 3)] {
            t.hand(&m(seq), step);
        }
        assert_eq!(
            t.gap,
            Some(Gap {
                step: 2,
                expected: 2,
                got: 3
            })
        );
    }
}
