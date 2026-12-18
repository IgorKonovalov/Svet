//! The simulated network and the client's seq rule over it: the fates of one seed's messages
//! pinned as a vector, duplicates dropped and counted, a missing seq raised as `Lost` with the
//! owned client applying nothing after, the tick boundary and a late attach announced so no
//! gap is false.

use crate::support;

use std::sync::Arc;

use support::*;
use svet_net::message::*;
use svet_net::sim::{Fate, Faults, LinkId, SimNet};
use svet_net::*;
use svet_world::*;

/// One message per tick for 32 ticks into a link with every fault on, its draws seeded by
/// 0x5eed: which tick each is delivered at, dropped or duplicated. Blessed on Linux; the draws
/// are integer `SplitMix64`, so the Windows arm must reproduce them.
#[test]
fn the_fates_of_32_messages_on_one_seed_are_pinned() {
    let net = SimNet::new(0x5eed);
    let (a, b) = net.pair();
    net.set_faults(
        a.outgoing(),
        Faults {
            delay: (0, 8),
            drop_ppm: 100_000,
            dup_ppm: 200_000,
            partition: Some((8, 2)),
            clog: 1,
            ordered: false,
        },
    );
    let mut got = Vec::new();
    for t in 0..48u64 {
        net.advance(t);
        if t < 32 {
            a.send(Arc::from(u8::try_from(t).unwrap().to_le_bytes()));
        }
        while let Some(m) = b.try_recv() {
            got.push((t, m[0]));
        }
    }
    use Fate::*;
    let fates = net.fates(a.outgoing());
    assert_eq!(fates, PINNED, "{fates:?}");
    // What was received is what the fates say, in delivery order.
    let mut want: Vec<(u64, u64, u8)> = Vec::new();
    for (i, f) in fates.iter().enumerate() {
        let i = i as u8;
        match *f {
            Dropped => {}
            Delivered(t) => want.push((t, 0, i)),
            Duplicated(t, u) => want.extend([(t, 0, i), (u, 1, i)]),
        }
    }
    want.sort_by_key(|&(t, copy, i)| (t, u64::from(i) * 2 + copy));
    let want: Vec<(u64, u8)> = want.into_iter().map(|(t, _, i)| (t, i)).collect();
    assert_eq!(got, want);
    let stats = net.stats(a.outgoing());
    let dropped = fates.iter().filter(|f| **f == Dropped).count() as u64;
    let dups = fates.iter().filter(|f| matches!(f, Duplicated(..))).count() as u64;
    assert_eq!(
        (stats.sent, stats.dropped, stats.duplicated, stats.received),
        (32, dropped, dups, got.len() as u64)
    );
}

/// Ticks 8, 9, 16, 17, 24 and 25 are partitioned, and the link is unordered, so what is
/// sent into them is dropped; the other drops are rolls.
const PINNED: [Fate; 32] = {
    use Fate::*;
    [
        Dropped,
        Duplicated(8, 8),
        Delivered(8),
        Delivered(8),
        Delivered(11),
        Delivered(11),
        Duplicated(15, 11),
        Delivered(8),
        Dropped,
        Dropped,
        Dropped,
        Delivered(14),
        Delivered(14),
        Delivered(14),
        Delivered(23),
        Delivered(17),
        Dropped,
        Dropped,
        Delivered(23),
        Delivered(22),
        Delivered(24),
        Duplicated(27, 26),
        Delivered(25),
        Delivered(25),
        Dropped,
        Dropped,
        Dropped,
        Delivered(35),
        Delivered(30),
        Delivered(31),
        Delivered(37),
        Delivered(36),
    ]
};

const DOWN: LinkId = LinkId(1);

/// A server with `EchoLogic` on `solid3_world()`, and one client over a `SimNet` pair whose
/// server-to-client link has `down` faults.
/// The link is `net`'s second (`LinkId(1)`), the server end's outgoing one.
fn session(owned: bool, down: Faults) -> (Server, Client, SimNet) {
    let (writer, _) = solid3_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(EchoLogic), 0);
    let net = SimNet::new(7);
    let (near, far) = net.pair();
    assert_eq!(far.outgoing(), DOWN);
    net.set_faults(DOWN, down);
    server.attach(far);
    let client = if owned {
        Client::owned(solid3_world(), near)
    } else {
        Client::shared(world, near)
    };
    (server, client, net)
}

/// One tick: `ops` sent as inputs, the net at the server's tick, the tick, the poll.
fn tick(server: &mut Server, client: &mut Client, net: &SimNet, ops: &[EditOp]) -> Vec<Event> {
    for op in ops {
        client.send_input(op_bytes(*op));
    }
    net.advance(server.current_tick());
    server.tick();
    client.poll()
}

#[test]
fn every_duplicate_is_dropped_and_counted_and_the_events_are_a_mem_channels() {
    let carves = seeded_carves(0x0D0E, 30);
    let always = Faults {
        dup_ppm: 1_000_000,
        ..Faults::NONE
    };
    let run = |faults| {
        let (mut server, mut client, net) = session(true, faults);
        let events: Vec<Event> = carves
            .chunks(10)
            .flat_map(|c| tick(&mut server, &mut client, &net, c))
            .collect();
        assert!(!client.desynced());
        assert_eq!(client.world().voxel_hash(), server.world().voxel_hash());
        (events, client.duplicates(), client.next_seq())
    };
    let (clean, none, next) = run(Faults::NONE);
    let (doubled, dups, next2) = run(always);
    assert_eq!((none, next), (0, 30));
    assert_eq!(doubled, clean);
    // 30 applied and 3 logic broadcasts, each delivered twice.
    assert_eq!((dups, next2), (33, 30));
}

/// Tick 1's messages are all dropped; tick 2's carve reveals the gap.
fn lossy_ticks(owned: bool) -> (Server, Client, Vec<Vec<Event>>) {
    let carves = seeded_carves(0x0A0B, 4);
    let (mut server, mut client, net) = session(owned, Faults::NONE);
    let mut out = vec![tick(&mut server, &mut client, &net, &carves[0..1])];
    let all = Faults {
        drop_ppm: 1_000_000,
        ..Faults::NONE
    };
    net.set_faults(DOWN, all);
    out.push(tick(&mut server, &mut client, &net, &carves[1..2]));
    net.set_faults(DOWN, Faults::NONE);
    out.push(tick(&mut server, &mut client, &net, &carves[2..3]));
    out.push(tick(&mut server, &mut client, &net, &carves[3..4]));
    (server, client, out)
}

#[test]
fn a_missing_seq_raises_lost_and_the_owned_client_applies_nothing_after() {
    let (server, client, events) = lossy_ticks(true);
    assert!(matches!(
        &events[0][..],
        [Event::Applied { seq: 0, .. }, Event::Logic { tick: 0, .. }]
    ));
    assert!(events[1].is_empty(), "{:?}", events[1]);
    assert!(
        matches!(
            &events[2][..],
            [
                Event::Lost {
                    expected: 1,
                    got: 2
                },
                Event::Applied { seq: 2, .. },
                Event::Logic { tick: 2, .. }
            ]
        ),
        "{:?}",
        events[2]
    );
    assert!(matches!(
        &events[3][..],
        [Event::Applied { seq: 3, .. }, Event::Logic { tick: 3, .. }]
    ));
    assert!(client.desynced());
    // The client's world is the server's after seq 0 only.
    let (mut replayed_writer, _residency) = solid3_world().into_writer();
    let replayed = std::sync::Arc::clone(replayed_writer.world());
    let first: OpLog = {
        let mut log = OpLog::new();
        let e = &server.ops().entries()[0];
        log.record(e.tick(), e.seq(), e.op().expect("an op").clone());
        log
    };
    let _ = replayed_writer.replay(&first, &PrefabRegistry::new());
    assert_eq!(client.world().voxel_hash(), replayed.voxel_hash());
    assert_ne!(client.world().voxel_hash(), server.world().voxel_hash());
}

#[test]
fn a_shared_client_reports_the_gap_and_keeps_reading() {
    let (_server, client, events) = lossy_ticks(false);
    assert!(matches!(
        &events[2][..],
        [
            Event::Lost {
                expected: 1,
                got: 2
            },
            Event::Applied { seq: 2, .. },
            Event::Logic { tick: 2, .. }
        ]
    ));
    assert!(matches!(
        &events[3][..],
        [Event::Applied { seq: 3, .. }, Event::Logic { tick: 3, .. }]
    ));
    assert!(!client.desynced());
    assert_eq!(client.next_seq(), 4);
}

#[test]
fn a_tick_boundary_is_announced_so_it_is_no_gap() {
    let carves = seeded_carves(0x0C0D, 3);
    let (mut server, mut client, net) = session(true, Faults::NONE);
    server.submit(carves[0]);
    server.submit(carves[1]);
    let events = tick(&mut server, &mut client, &net, &carves[2..3]);
    // Seqs 0 and 1 submitted, 2 the boundary, 3 the logic's.
    assert!(matches!(
        &events[..],
        [
            Event::Applied { seq: 0, .. },
            Event::Applied { seq: 1, .. },
            Event::Applied { seq: 3, .. },
            Event::Logic { .. }
        ]
    ));
    assert_eq!(client.next_seq(), 4);
    assert!(!client.desynced());
    assert_eq!(client.world().voxel_hash(), server.world().voxel_hash());
}

#[test]
fn a_client_attached_after_seqs_were_used_starts_at_the_first_it_has_not_missed() {
    let carves = seeded_carves(0x0E0F, 4);
    let (writer, _) = solid3_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(EchoLogic), 0);
    server.submit(carves[0]);
    server.tick();
    // Seq 0 applied and seq 1 its boundary; seq 2 is queued when the client attaches.
    server.submit(carves[1]);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut client = Client::shared(world, near);
    server.tick();
    let events = client.poll();
    assert!(
        matches!(&events[..], [Event::Applied { seq: 2, .. }]),
        "{events:?}"
    );
    assert_eq!(client.next_seq(), 4);
    for (m, tag) in [
        (Message::Boundary { tick: 7, seq: 9 }, MSG_BOUNDARY),
        (Message::Start { seq: u32::MAX }, MSG_START),
    ] {
        let bytes = m.encode();
        assert_eq!(
            (bytes[0], bytes.len()),
            (tag, if tag == MSG_START { 5 } else { 13 })
        );
        assert_eq!(Message::decode(&bytes), Ok(m));
    }
}
