//! The net batch: seeds 0 to 3 of 64 ticks (a server running the harness's logic, two owned
//! clients, a shared one and a 64-move walk) pass every invariant, each with its hash pinned as
//! a cross-platform vector; a planted desync fails at its tick and shrinks to the input and the
//! tick that make it visible.

use svet_dst::{
    Invariant, Plant, Scenario, Start, Step, Summary, combined_hash, run_net, run_scenario,
    run_traced, scenario_text, shrink,
};

const TICKS: usize = 64;

/// Runs net seed `seed` and returns its summary with its count of move and tick lines.
fn pass(seed: u64, ticks: usize) -> (Summary, usize, usize) {
    let (mut moves, mut ticks_run) = (0, 0);
    let s = run_net(seed, ticks, None, &mut |l| {
        moves += usize::from(l.contains(" move "));
        ticks_run += usize::from(l.contains(" tick -> "));
    })
    .unwrap_or_else(|f| panic!("{f}"));
    (s, moves, ticks_run)
}

/// FNV-1a over the seed's final voxel hash and its log bytes (the server's op and input logs
/// and the walker's states), as the world batch's combined hash takes each seed. Blessed on
/// Linux; every path is integer, so the Windows arm must reproduce them.
macro_rules! seeds {
    ($($name:ident = $seed:expr => $hash:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let (s, moves, ticks) = pass($seed, TICKS);
                assert_eq!((moves, ticks), (TICKS, TICKS + 1));
                assert_eq!(combined_hash([&s]), $hash, "{:#018x}", combined_hash([&s]));
            }
        )*
    };
}

seeds!(
    net_seed_0 = 0 => 0x4fff_7e91_e522_8759,
    net_seed_1 = 1 => 0xb58a_6bd2_5574_6cb9,
    net_seed_2 = 2 => 0xcc03_fe3a_60d7_6393,
    net_seed_3 = 3 => 0xfd39_6c66_1ee2_a9b2,
);

#[test]
fn a_planted_desync_shrinks_to_its_input_and_tick() {
    let mut sc = Scenario::generate_net(0, TICKS);
    let start = Start::new(sc.world);
    let (r, fired) = run_traced(&start, &sc, Some(Plant::Desync), &mut |_| {});
    let f = r.expect_err("the plant fails the run");
    assert_eq!(f.invariant, Invariant::Clients, "{f}");
    assert!(f.detail.starts_with("client 0 desynced at seq "), "{f}");
    let input = fired.expect("the plant fired") - 1;
    assert!(
        matches!(sc.steps[input], Step::Input { act: Some(_), .. }),
        "{}",
        sc.steps[input]
    );
    // The failing step is the first tick after the planted input.
    let tick = (input..sc.steps.len())
        .find(|&i| sc.steps[i] == Step::Tick)
        .expect("a tick follows");
    assert_eq!(f.step, tick + 1, "{f}");
    sc.plant = Some((Plant::Desync, input));

    let s = shrink(&start, &sc, &f);
    let m = &s.minimal;
    assert_eq!(m.steps.len(), 2, "{}", scenario_text::format(m, None));
    assert!(
        matches!(m.steps[0], Step::Input { act: Some(_), .. }),
        "{}",
        m.steps[0]
    );
    assert_eq!(m.steps[1], Step::Tick);
    assert_eq!(m.plant, Some((Plant::Desync, 0)));
    assert!(m.net);
    assert_eq!(
        (s.failure.step, s.failure.invariant),
        (2, Invariant::Clients)
    );

    let back = scenario_text::parse(&scenario_text::format(m, Some(&s.failure))).unwrap();
    assert_eq!(&back, m);
    let again = run_scenario(&back, &mut |_| {}).expect_err("the file fails");
    assert_eq!(again, s.failure);
}

/// Seeds 4 to 203 of 512 ticks each, in four shards of 50 so each stays under the soak's kill:
/// about 18 s a seed alone on the dev reference, 3577 s for the 200 on one thread
/// (2026-12-16), so about 900 s a shard. The shard is in the test's name.
fn net_shard(first: u64) {
    for seed in first..first + 50 {
        pass(seed, 512);
    }
}

/// Seeds 4 to 53 of [`net_shard`].
#[test]
#[ignore = "soak"]
fn net_seeds_4_to_53_of_512_ticks_pass() {
    net_shard(4);
}

/// Seeds 54 to 103 of [`net_shard`].
#[test]
#[ignore = "soak"]
fn net_seeds_54_to_103_of_512_ticks_pass() {
    net_shard(54);
}

/// Seeds 104 to 153 of [`net_shard`].
#[test]
#[ignore = "soak"]
fn net_seeds_104_to_153_of_512_ticks_pass() {
    net_shard(104);
}

/// Seeds 154 to 203 of [`net_shard`].
#[test]
#[ignore = "soak"]
fn net_seeds_154_to_203_of_512_ticks_pass() {
    net_shard(154);
}
