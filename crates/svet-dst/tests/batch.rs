//! The gate batch: seeds 0 to 7 of 256 steps each pass every invariant, their combined hash is
//! a cross-platform vector, and each planted fault fails its check at the planted step.

use svet_dst::{Failure, Invariant, Plant, Summary, combined_hash, plant_step, run};

const STEPS: usize = 256;

fn pass(seed: u64, steps: usize) -> Summary {
    run(seed, steps, None, &mut |_| {}).unwrap_or_else(|f| panic!("{f}"))
}

macro_rules! seeds {
    ($($name:ident = $seed:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let s = pass($seed, STEPS);
                assert_eq!(s.steps, STEPS);
            }
        )*
    };
}

seeds!(
    seed_0 = 0,
    seed_1 = 1,
    seed_2 = 2,
    seed_3 = 3,
    seed_4 = 4,
    seed_5 = 5,
    seed_6 = 6,
    seed_7 = 7,
);

/// FNV-1a over seeds 0 to 7 in order, each its final voxel hash and op log bytes; blessed on
/// Linux. Every path the scenario runs is integer, so the Windows arm must reproduce it.
#[test]
fn the_batch_combined_hash_is_pinned() {
    let all: Vec<Summary> = (0..8).map(|s| pass(s, STEPS)).collect();
    assert_eq!(combined_hash(&all), 0xf0a2_3a0c_6a37_7ebc);
}

fn planted(plant: Plant) -> Failure {
    match run(0, STEPS, Some(plant), &mut |_| {}) {
        Ok(_) => panic!("{plant:?} planted on seed 0 did not fail"),
        Err(f) => f,
    }
}

#[test]
fn a_planted_count_fails_naming_the_material_and_both_counts() {
    let f = planted(Plant::Counts);
    assert_eq!(f.invariant, Invariant::Counts);
    assert!(f.step >= plant_step(0, STEPS), "{f}");
    let (m, r, d) = parse_counts(&f.detail).unwrap_or_else(|| panic!("{f}"));
    assert_eq!(r, d + 1, "{f}");
    assert!(m <= 5, "{f}");
    assert!(f.to_string().starts_with("seed 0x0 step "), "{f}");
}

/// `material M result R, diff D`.
fn parse_counts(s: &str) -> Option<(u16, i64, i64)> {
    let rest = s.strip_prefix("material ")?;
    let (m, rest) = rest.split_once(" result ")?;
    let (r, d) = rest.split_once(", diff ")?;
    Some((m.parse().ok()?, r.parse().ok()?, d.parse().ok()?))
}

#[test]
fn a_planted_stray_voxel_fails_naming_the_voxel() {
    let f = planted(Plant::Locality);
    assert_eq!(f.invariant, Invariant::Locality);
    assert!(f.step >= plant_step(0, STEPS), "{f}");
    assert!(f.detail.starts_with("voxel ("), "{f}");
    assert!(f.detail.contains("outside the bounds"), "{f}");
}

#[test]
fn a_dropped_region_cell_fails_naming_the_cell() {
    let f = planted(Plant::Support);
    assert_eq!(f.invariant, Invariant::Support);
    assert!(f.step >= plant_step(0, STEPS), "{f}");
    assert!(f.detail.starts_with("cell ("), "{f}");
    assert!(
        f.detail
            .ends_with("unsupported by the brute force, not in the query's regions"),
        "{f}"
    );
}

/// Seeds 8 to 1007 of 1 024 steps each, in four shards of 250 so each stays under the soak's
/// kill: about 2.2 s a seed alone on the dev reference, 2205 s for the 1 000 on one thread
/// (2026-12-16), so about 550 s a shard. The shard is in the test's name.
fn batch_shard(first: u64) {
    for seed in first..first + 250 {
        pass(seed, 1024);
    }
}

/// Seeds 8 to 257 of [`batch_shard`].
#[test]
#[ignore = "soak"]
fn seeds_8_to_257_of_1024_steps_pass() {
    batch_shard(8);
}

/// Seeds 258 to 507 of [`batch_shard`].
#[test]
#[ignore = "soak"]
fn seeds_258_to_507_of_1024_steps_pass() {
    batch_shard(258);
}

/// Seeds 508 to 757 of [`batch_shard`].
#[test]
#[ignore = "soak"]
fn seeds_508_to_757_of_1024_steps_pass() {
    batch_shard(508);
}

/// Seeds 758 to 1007 of [`batch_shard`].
#[test]
#[ignore = "soak"]
fn seeds_758_to_1007_of_1024_steps_pass() {
    batch_shard(758);
}
