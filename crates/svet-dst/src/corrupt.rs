//! The corrupt-bytes scenario: the save of a net scenario's session and each of the
//! scenario's prefab records, damaged one seeded change at a time, go back through the
//! decoders and, when they still decode, through replay and re-simulation.
//!
//! A damaged file must be refused with a typed error or decode to a file that replays one
//! result per op and re-simulates (or is refused by [`Server::resimulate`]) within the ticks
//! the real session ran: the bound passed is the session's own last tick, so a tick the
//! damage wrote cannot ask for more. A cut file is always [`WireError::Truncated`]. Nothing
//! may panic; a panic is caught and reported as a [`Failure`] naming the seed and the case.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use svet_net::{ResimError, Server};
use svet_world::hash::SplitMix64;
use svet_world::wire::{Reader, WireError};
use svet_world::{LogFile, Prefab};

use crate::net_steps::{DstLogic, NetRunner};
use crate::report::{Failure, Invariant};
use crate::scenario::Scenario;
use crate::world_steps::Start;

/// Keeps the damage's stream apart from the scenario's.
const CORRUPT_SALT: u64 = 0x0043_4f52_5255_5054;

/// One change to a byte string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// One bit flipped.
    Flip {
        /// The byte's offset.
        at: usize,
        /// The bit, 0 to 7.
        bit: u8,
    },
    /// One byte replaced by another value.
    Set {
        /// The byte's offset.
        at: usize,
        /// The new value, never the old one.
        to: u8,
    },
    /// Up to eight bytes from `at` set to `0xff`: a count, a tick or a size at its largest.
    Max {
        /// The first byte's offset.
        at: usize,
        /// Bytes overwritten, 1 to 8.
        len: usize,
    },
    /// The bytes cut to their first `len`, fewer than there were.
    Cut {
        /// Bytes kept.
        len: usize,
    },
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Flip { at, bit } => write!(f, "bit {bit} of byte {at} flipped"),
            Self::Set { at, to } => write!(f, "byte {at} set to {to:#04x}"),
            Self::Max { at, len } => write!(f, "{len} bytes at {at} set to 0xff"),
            Self::Cut { len } => write!(f, "cut to {len} bytes"),
        }
    }
}

impl Damage {
    /// A change to `bytes` (not empty) drawn from `rng`, each kind one time in four.
    pub fn draw(rng: &mut SplitMix64, bytes: &[u8]) -> Self {
        let n = bytes.len() as i64;
        let at = rng.range(0, n - 1) as usize;
        match rng.range(0, 3) {
            0 => Self::Flip {
                at,
                bit: rng.range(0, 7) as u8,
            },
            1 => Self::Set {
                at,
                to: bytes[at].wrapping_add(rng.range(1, 255) as u8),
            },
            2 => Self::Max {
                at,
                len: rng.range(1, 8) as usize,
            },
            _ => Self::Cut { len: at },
        }
    }

    /// The same change `by` bytes further on: one drawn over a tail of the bytes.
    pub fn shifted(self, by: usize) -> Self {
        match self {
            Self::Flip { at, bit } => Self::Flip { at: at + by, bit },
            Self::Set { at, to } => Self::Set { at: at + by, to },
            Self::Max { at, len } => Self::Max { at: at + by, len },
            Self::Cut { len } => Self::Cut { len: len + by },
        }
    }

    /// `bytes` with the change made.
    pub fn apply(self, bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        match self {
            Self::Flip { at, bit } => out[at] ^= 1 << bit,
            Self::Set { at, to } => out[at] = to,
            Self::Max { at, len } => {
                let end = (at + len).min(out.len());
                out[at..end].fill(0xff);
            }
            Self::Cut { len } => out.truncate(len),
        }
        out
    }
}

/// What a run's cases came to. Every count follows from the seed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CorruptReading {
    /// Bytes of the session's save.
    pub file_bytes: usize,
    /// Damaged saves the decoder refused.
    pub refused: usize,
    /// Damaged saves that decoded and whose re-simulation was refused, by reason: ticks that
    /// descend, a last tick past the session's, a boundary below the seq the re-run reached,
    /// the seqs spent.
    pub resim_refused: [usize; 4],
    /// Damaged saves that decoded and re-simulated to an op log.
    pub resim_ran: usize,
    /// Damaged prefab records the decoder refused.
    pub prefabs_refused: usize,
    /// Damaged prefab records that decoded.
    pub prefabs_decoded: usize,
}

/// Runs seed `seed`'s net scenario of `ticks` ticks, then `cases` damaged copies of its save
/// (every second one damaged among its entries) and `cases` damaged prefab records (the scenario's prefabs in turn). The first case that
/// breaks the module's rule is the failure, its step the case's number from 1 (prefab cases
/// follow the save's).
pub fn run_corrupt(seed: u64, ticks: usize, cases: usize) -> Result<CorruptReading, Failure> {
    let fail = |step: usize, invariant: Invariant, detail: String| Failure {
        seed,
        step,
        invariant,
        detail,
    };
    let scenario = Scenario::generate_net(seed, ticks);
    let start = Start::new(scenario.world);
    let mut runner = NetRunner::new(&start, seed, None);
    for (i, step) in scenario.steps.iter().enumerate() {
        runner.step = i + 1;
        runner.run(step).map_err(|(v, d)| fail(i + 1, v, d))?;
    }
    let file = runner.log_file();
    // Where the entries start. The prefab table before them is most of a save's bytes, and
    // damage there is all caught by one check (the content id), so every other case is drawn
    // over the entries alone.
    let entries = file.header_len();
    let file = file.encode();
    // The last tick the session ran, the bound every re-simulation below is held to.
    let last = runner.current_tick().saturating_sub(1);
    drop(runner);

    let mut rng = SplitMix64(seed ^ CORRUPT_SALT);
    let mut reading = CorruptReading {
        file_bytes: file.len(),
        ..CorruptReading::default()
    };
    for case in 1..=cases {
        let damage = if case % 2 == 0 && entries < file.len() {
            Damage::draw(&mut rng, &file[entries..]).shifted(entries)
        } else {
            Damage::draw(&mut rng, &file)
        };
        let bad = damage.apply(&file);
        let cut = matches!(damage, Damage::Cut { .. });
        guarded(|| check_file(&start, seed, last, &bad, cut, &mut reading))
            .map_err(|d| fail(case, Invariant::Corrupt, format!("the save, {damage}: {d}")))?;
    }
    let prefabs = start.prefabs();
    for case in 1..=cases {
        let k = (case - 1) % prefabs.len();
        let mut record = Vec::new();
        prefabs[k].encode(&mut record);
        let damage = Damage::draw(&mut rng, &record);
        let bad = damage.apply(&record);
        let cut = matches!(damage, Damage::Cut { .. });
        guarded(|| check_prefab(&bad, cut, &mut reading)).map_err(|d| {
            fail(
                cases + case,
                Invariant::Corrupt,
                format!("prefab {k}, {damage}: {d}"),
            )
        })?;
    }
    Ok(reading)
}

/// Runs `check`, turning a panic in it into the check's failure.
pub fn guarded(check: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(check)).unwrap_or_else(|payload| {
        let what = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("a payload that is not a string");
        Err(format!("panicked: {what}"))
    })
}

/// One damaged save: refused (a cut one as truncated), or replayed and re-simulated on fresh
/// copies of the start world within `last` ticks.
fn check_file(
    start: &Start,
    logic_seed: u64,
    last: u64,
    bad: &[u8],
    cut: bool,
    reading: &mut CorruptReading,
) -> Result<(), String> {
    let f = match LogFile::decode(bad) {
        Err(WireError::Truncated { .. }) if cut => {
            reading.refused += 1;
            return Ok(());
        }
        Err(e) if cut => return Err(format!("refused as `{e}`, not as truncated")),
        Err(_) => {
            reading.refused += 1;
            return Ok(());
        }
        Ok(_) if cut => return Err("a cut save decodes".into()),
        Ok(f) => f,
    };
    let results = start.world().into_writer().0.replay(&f.ops, &f.prefabs);
    if results.len() != f.ops.len() {
        return Err(format!(
            "replay gives {} results for {} ops",
            results.len(),
            f.ops.len()
        ));
    }
    let again = Server::resimulate(
        start.world().into_writer().0,
        Box::new(DstLogic::default()),
        logic_seed,
        &f.prefabs,
        &f.ops,
        &f.inputs,
        last,
    );
    match again {
        Err(e) => {
            let reason = match e {
                ResimError::TickOrder { .. } => 0,
                ResimError::TickLimit { .. } => 1,
                ResimError::Differs { .. } => 2,
                ResimError::SeqSpace { .. } => 3,
                e => return Err(format!("re-simulation refused with an unlisted `{e}`")),
            };
            reading.resim_refused[reason] += 1;
        }
        Ok(log) => {
            if let Some(e) = log.entries().iter().find(|e| e.tick() > last) {
                return Err(format!(
                    "re-simulation logged tick {}, past the session's last, {last}",
                    e.tick()
                ));
            }
            reading.resim_ran += 1;
        }
    }
    Ok(())
}

/// One damaged prefab record: refused (a cut one as truncated), or a prefab with a size in
/// range whose content id can be taken.
fn check_prefab(bad: &[u8], cut: bool, reading: &mut CorruptReading) -> Result<(), String> {
    match Prefab::decode(&mut Reader::new(bad)) {
        Err(WireError::Truncated { .. }) if cut => reading.prefabs_refused += 1,
        Err(e) if cut => return Err(format!("refused as `{e}`, not as truncated")),
        Err(_) => reading.prefabs_refused += 1,
        Ok(_) if cut => return Err("a cut record decodes".into()),
        Ok(p) => {
            if p.size().iter().any(|&s| s == 0 || s > bad.len() as u32 * 8) {
                return Err(format!("decodes to size {:?}", p.size()));
            }
            // The id walks every brick row: the allocation a hostile size once reached.
            let _ = p.id();
            reading.prefabs_decoded += 1;
        }
    }
    Ok(())
}

/// Runs `cases` seeded byte-damage mutations of `samples` through `decode`, asserting every
/// case returns a typed error or decodes without panicking. Returns `(refused, decoded)`.
pub fn run_corrupt_bytes(
    seed: u64,
    salt: u64,
    label: &str,
    samples: &[&[u8]],
    cases: usize,
    mut decode: impl FnMut(&[u8]) -> Result<bool, String>,
) -> Result<(usize, usize), Failure> {
    let mut rng = SplitMix64(seed ^ CORRUPT_SALT ^ salt);
    let (mut refused, mut decoded) = (0usize, 0usize);
    for case in 1..=cases {
        let src = samples[(case - 1) % samples.len()];
        let dmg = Damage::draw(&mut rng, src);
        let bad = dmg.apply(src);
        let mut ok_flag = false;
        guarded(|| {
            ok_flag = decode(&bad)?;
            Ok(())
        })
        .map_err(|d| Failure {
            seed,
            step: case,
            invariant: Invariant::Corrupt,
            detail: format!("{label}, {dmg}: {d}"),
        })?;
        if ok_flag {
            decoded += 1;
        } else {
            refused += 1;
        }
    }
    Ok((refused, decoded))
}

/// Runs `cases` seeded byte-damage mutations against all six [`svet_net::message::Message`]
/// variants. Returns `(refused, decoded)`.
pub fn run_corrupt_messages(seed: u64, cases: usize) -> Result<(usize, usize), Failure> {
    use svet_net::message::Message;
    use svet_world::{EditError, EditOp, EditResult, Field, Fixed3, Mode, Op, OpResult};

    let op = Op::Edit(EditOp::sphere(Fixed3([0; 3]), 256, Mode::Carve));
    let samples = [
        Message::Applied {
            tick: 3,
            seq: 1,
            op: op.clone(),
            result: OpResult::Edit(EditResult::default()),
        }
        .encode(),
        Message::Refused {
            tick: 4,
            seq: 2,
            op,
            error: EditError::OutOfRange {
                what: Field::Radius,
            },
        }
        .encode(),
        Message::Event {
            tick: 5,
            bytes: vec![1, 2, 3, 4],
        }
        .encode(),
        Message::Input {
            bytes: vec![9, 8, 7],
        }
        .encode(),
        Message::Boundary { tick: 6, seq: 3 }.encode(),
        Message::Start { seq: 10 }.encode(),
    ];
    for m in &samples {
        assert!(Message::decode(m).is_ok());
    }
    let refs: Vec<&[u8]> = samples.iter().map(Vec::as_slice).collect();
    run_corrupt_bytes(seed, 0x0000_0006, "Message::decode", &refs, cases, |bad| {
        Ok(Message::decode(bad).is_ok())
    })
}
