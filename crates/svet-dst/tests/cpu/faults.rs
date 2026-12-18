//! The net batch over a simulated channel: seeds 0 to 3 of 64 ticks in mode R (an ordered,
//! lossless link with delays, holding partitions and duplicates) end with both owned clients
//! equal to the server, no `Lost` and at least one duplicate dropped; the same seeds in mode L
//! (5 % dropped; ordered for even seeds, unordered for odd) raise `Lost` at the first gap with
//! the seq the tap names, and no owned client diverges silently. Each pins its hash.

use svet_dst::{Mode, Summary, combined_hash, run_faults};

const TICKS: usize = 64;

fn pass(seed: u64, ticks: usize, mode: Mode) -> Summary {
    run_faults(seed, ticks, mode, &mut |_| {}).unwrap_or_else(|f| panic!("{f}"))
}

/// FNV-1a over the seed's final voxel hash and its log bytes, as `tests/net.rs` takes them; the
/// input log's order follows the net's draws, so the vector covers them. Blessed on Linux.
macro_rules! seeds {
    ($($name:ident = $seed:expr, $mode:ident => $hash:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let s = pass($seed, TICKS, Mode::$mode);
                let n = s.net;
                match Mode::$mode {
                    Mode::Reliable => {
                        assert_eq!((n.lost, n.dropped), (0, 0), "{n:?}");
                        assert!(n.duplicates >= 1, "{n:?}");
                    }
                    // At 5 % over a few hundred messages to each client, all three keep up
                    // with odds of about 2e-6 each.
                    Mode::Lossy => {
                        assert!(n.lost >= 1, "{n:?}");
                        assert!(n.dropped >= 1, "{n:?}");
                    }
                }
                assert_eq!(combined_hash([&s]), $hash, "{:#018x} ops {} {n:?}", combined_hash([&s]), s.ops);
            }
        )*
    };
}

seeds!(
    reliable_seed_0 = 0, Reliable => 0x7268_070b_5e61_0870,
    reliable_seed_1 = 1, Reliable => 0x8edd_71bc_1614_e0dd,
    reliable_seed_2 = 2, Reliable => 0x6eb2_44f1_2250_5875,
    reliable_seed_3 = 3, Reliable => 0xcb27_bc9b_ecf0_2e80,
    lossy_seed_0 = 0, Lossy => 0x8d07_865c_62e7_02c2,
    lossy_seed_1 = 1, Lossy => 0x52da_7fb6_ed2f_ba6e,
    lossy_seed_2 = 2, Lossy => 0xeede_4a1c_d542_20e6,
    lossy_seed_3 = 3, Lossy => 0x0b45_bc9a_54c1_2f7f,
);

/// Seeds 4 to 203 of 64 ticks in each mode.
#[test]
#[ignore = "soak"]
fn two_hundred_seeds_in_each_mode_pass() {
    for seed in 4..204 {
        let r = pass(seed, TICKS, Mode::Reliable).net;
        assert_eq!(r.lost, 0, "seed {seed}");
        let l = pass(seed, TICKS, Mode::Lossy).net;
        assert!(l.lost >= 1, "seed {seed}");
    }
}
