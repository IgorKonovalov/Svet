//! What a run reports: the invariant that failed, where, and why; and the planted faults that
//! show each check is not a tautology.

use std::fmt;
use std::str::FromStr;

/// A checked property.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Invariant {
    /// An op's per-material counts equal the voxels it changed.
    Counts,
    /// Every changed voxel lies inside the op's bounds and touched chunks; a refusal changes
    /// nothing; an indestructible voxel survives a carve, a drop through and a removal.
    Locality,
    /// The support query's regions equal a brute-force flood over the whole grid, and no
    /// unsupported cell is left after a collapse.
    Support,
    /// The op log round-trips as a log file and replays to the same hash and results.
    Replay,
    /// After every tick both owned clients' worlds hash as the server's and neither raised a
    /// desync; the shared client's applied and refused events are the tick's report and its
    /// op log entries, and the owned clients saw the same events.
    Clients,
    /// The server's op and input logs round-trip as a log file, re-simulate from the logic's
    /// seed to a byte-equal op log, and replay to the server's hash.
    Resim,
    /// After every move the walker overlaps solid exactly when the move reports it embedded,
    /// and a replay of the same moves over the same ops on a fresh world reaches the same
    /// state at every move.
    Walker,
    /// A damaged log file or prefab record is refused with a typed error or decodes to a
    /// value that replays and re-simulates in bounded steps; nothing panics.
    Corrupt,
}

impl Invariant {
    /// The invariant's name in reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Counts => "counts",
            Self::Locality => "locality",
            Self::Support => "support",
            Self::Replay => "replay",
            Self::Clients => "clients",
            Self::Resim => "resim",
            Self::Walker => "walker",
            Self::Corrupt => "corrupt",
        }
    }
}

impl fmt::Display for Invariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A failed check: the scenario's seed, the step it failed at (0 before the first step, the
/// step count for the end-of-run replay), the invariant and what differed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The scenario's seed.
    pub seed: u64,
    /// The step the check failed at.
    pub step: usize,
    /// The invariant that broke.
    pub invariant: Invariant,
    /// What differed.
    pub detail: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "seed {:#x} step {} {}: {}",
            self.seed, self.step, self.invariant, self.detail
        )
    }
}

impl std::error::Error for Failure {}

/// A fault planted in one check's input at a seeded step, so the check is seen to fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Plant {
    /// One count of an edit's result raised by one.
    Counts,
    /// One changed voxel added just outside an op's bounds.
    Locality,
    /// One cell dropped from the support query's regions.
    Support,
    /// One owned client sent an input's applied edit with the wrong mode (a net scenario).
    Desync,
}

impl Plant {
    /// The plant's name in the command and the scenario file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Counts => "counts",
            Self::Locality => "locality",
            Self::Support => "support",
            Self::Desync => "desync",
        }
    }

    /// The invariant the plant is planted against.
    pub fn invariant(self) -> Invariant {
        match self {
            Self::Counts => Invariant::Counts,
            Self::Locality => Invariant::Locality,
            Self::Support => Invariant::Support,
            Self::Desync => Invariant::Clients,
        }
    }
}

impl FromStr for Plant {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "counts" => Ok(Self::Counts),
            "locality" => Ok(Self::Locality),
            "support" => Ok(Self::Support),
            "desync" => Ok(Self::Desync),
            _ => Err(format!(
                "unknown plant {s:?}: expected counts, locality, support or desync"
            )),
        }
    }
}

/// A run that passed every check: its final voxel hash and its op log's bytes (a net run's:
/// the server's op log, its input log and the walker's state after every move).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Steps run.
    pub steps: usize,
    /// Entries in the op log.
    pub ops: usize,
    /// The final world's voxel hash.
    pub voxel_hash: u64,
    /// The encoded logs.
    pub log_bytes: Vec<u8>,
    /// A net run's channel counts; zero for a world run.
    pub net: NetReading,
}

/// What a net run's clients and links saw, summed over the clients.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetReading {
    /// Clients that raised `Lost`.
    pub lost: u32,
    /// Messages the clients dropped as duplicates.
    pub duplicates: u64,
    /// Messages the links dropped, both directions.
    pub dropped: u64,
    /// Messages sent into the links, both directions.
    pub sent: u64,
}

/// The JSON line for a shrunk failure written to `file`: the original seed, step, invariant
/// and detail, the original and minimal step counts, the minimal scenario's failing step and
/// detail, the trial count and the file.
pub fn json_line(s: &crate::Shrunk, file: &std::path::Path) -> String {
    let o = &s.original;
    format!(
        "{{\"seed\":{},\"step\":{},\"invariant\":{},\"detail\":{},\"steps\":{},\"minimal\":{},\
         \"minimal_step\":{},\"minimal_detail\":{},\"trials\":{},\"file\":{}}}",
        json_str(&format!("{:#x}", o.seed)),
        o.step,
        json_str(o.invariant.name()),
        json_str(&o.detail),
        s.original_steps,
        s.minimal.steps.len(),
        s.failure.step,
        json_str(&s.failure.detail),
        s.trials,
        json_str(&file.to_string_lossy()),
    )
}

/// `s` as a JSON string literal.
fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Writes the minimal scenario of `s` to `dir/name`, creating `dir`, with the failure it
/// reproduces as a comment; returns the path.
pub fn write_scenario(
    dir: &std::path::Path,
    name: &str,
    s: &crate::Shrunk,
) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(name);
    let text = crate::scenario_text::format(&s.minimal, Some(&s.failure));
    std::fs::write(&path, text)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn strings_escape() {
        assert_eq!(
            super::json_str("a\"b\\c\n\u{1}"),
            "\"a\\\"b\\\\c\\n\\u0001\""
        );
    }
}
