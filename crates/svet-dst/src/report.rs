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
