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
}

impl Invariant {
    pub fn name(self) -> &'static str {
        match self {
            Self::Counts => "counts",
            Self::Locality => "locality",
            Self::Support => "support",
            Self::Replay => "replay",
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
    pub seed: u64,
    pub step: usize,
    pub invariant: Invariant,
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
}

impl Plant {
    pub fn invariant(self) -> Invariant {
        match self {
            Self::Counts => Invariant::Counts,
            Self::Locality => Invariant::Locality,
            Self::Support => Invariant::Support,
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
            _ => Err(format!(
                "unknown plant {s:?}: expected counts, locality or support"
            )),
        }
    }
}

/// A run that passed every check: its final voxel hash and its op log's bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub steps: usize,
    pub ops: usize,
    pub voxel_hash: u64,
    pub log_bytes: Vec<u8>,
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
