//! The corrupt-bytes batch: seeds 0 to 3, each a 24-tick session whose save and prefab
//! records are damaged 96 times each. Every case is refused with a typed error or runs in
//! bounded steps (`svet_dst::corrupt`); the counts per outcome are pinned, every path being
//! integer and seeded: the save's bytes; its cases refused by the decoder, refused by
//! re-simulation (ticks that descend, a last tick past the session's, a differing boundary,
//! the seqs spent) and re-simulated; the prefab records refused and decoded.
//!
//! Byte damage reaches re-simulation's two tick refusals (seed 1 has the hostile last tick).
//! Its two seq refusals need a boundary moved against the ops around it, which the op log's
//! ascending seqs rarely let one byte do; `svet-net`'s `tests/logic.rs` builds those logs.

use svet_dst::corrupt::{CorruptReading, Damage, run_corrupt};
use svet_world::hash::SplitMix64;

const TICKS: usize = 24;
const CASES: usize = 96;

fn reading(seed: u64) -> CorruptReading {
    let r = run_corrupt(seed, TICKS, CASES).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(
        r.refused + r.resim_refused.iter().sum::<usize>() + r.resim_ran,
        CASES,
        "{r:?}"
    );
    assert_eq!(r.prefabs_refused + r.prefabs_decoded, CASES, "{r:?}");
    r
}

macro_rules! seeds {
    ($($name:ident = $seed:expr => $want:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let r = reading($seed);
                let got = (
                    r.file_bytes,
                    (r.refused, r.resim_refused, r.resim_ran),
                    [r.prefabs_refused, r.prefabs_decoded],
                );
                assert_eq!(got, $want);
            }
        )*
    };
}

seeds!(
    corrupt_seed_0 = 0 => (76_466, (48, [8, 0, 0, 0], 40), [27, 69]),
    corrupt_seed_1 = 1 => (76_344, (41, [8, 1, 0, 0], 46), [33, 63]),
    corrupt_seed_2 = 2 => (72_464, (59, [7, 0, 0, 0], 30), [24, 72]),
    corrupt_seed_3 = 3 => (46_827, (49, [9, 0, 0, 0], 38), [27, 69]),
);

/// Each kind of damage changes the bytes as its line says, and a cut is always shorter.
#[test]
fn damage_changes_the_bytes_it_names() {
    let bytes: Vec<u8> = (0..40).collect();
    assert_eq!(Damage::Flip { at: 3, bit: 7 }.apply(&bytes)[3], 0x83);
    assert_eq!(Damage::Set { at: 5, to: 9 }.apply(&bytes)[5], 9);
    let maxed = Damage::Max { at: 36, len: 8 }.apply(&bytes);
    assert_eq!(maxed.len(), 40);
    assert_eq!(maxed[35..], [35, 0xff, 0xff, 0xff, 0xff]);
    assert_eq!(Damage::Cut { len: 12 }.apply(&bytes), bytes[..12]);
    let mut rng = SplitMix64(7);
    for _ in 0..1000 {
        let d = Damage::draw(&mut rng, &bytes);
        let bad = d.apply(&bytes);
        match d {
            Damage::Cut { len } => assert!(len < 40 && bad.len() == len),
            Damage::Max { .. } => assert_eq!(bad.len(), 40),
            Damage::Flip { .. } | Damage::Set { .. } => assert_ne!(bad, bytes, "{d}"),
        }
    }
}

/// Sixty-four more seeds of 256 cases each run clean.
#[test]
#[ignore = "soak"]
fn sixty_four_seeds_of_256_cases_pass() {
    for seed in 4..68 {
        let r = run_corrupt(seed, TICKS, 256).unwrap_or_else(|f| panic!("{f}"));
        assert_eq!(
            r.refused + r.resim_refused.iter().sum::<usize>() + r.resim_ran,
            256,
            "{r:?}"
        );
        assert_eq!(r.prefabs_refused + r.prefabs_decoded, 256, "{r:?}");
    }
}
