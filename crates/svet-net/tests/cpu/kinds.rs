//! Every op kind through the server: a stamp, a carve, four drops and a removal, applied,
//! logged and announced with their full results, kept in step on an owned client, replayed
//! from the log, and the server's coarse grid kept current.

use crate::support;

use std::sync::Arc;

use support::*;
use svet_net::*;
use svet_world::*;

const ROCK: MaterialId = SLAB_ROCK;
const RUBBLE: MaterialId = SLAB_RUBBLE;

fn vault() -> Arc<Prefab> {
    slab_vault()
}

fn session(vault_id: u64) -> Vec<Op> {
    slab_session(vault_id)
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one case per op kind, applied and replayed in one session so the replay covers them all"
)]
fn every_kind_applies_through_the_server_and_replays() {
    let (writer, _) = slab_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(NoLogic), 0);
    let id = server.register_prefab(vault()).unwrap();
    let (near, far) = mem_pair();
    server.attach(far);
    let mut shared = Client::shared(world.clone(), near);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut owned = Client::owned(slab_world(), near);
    assert_eq!(owned.register_prefab(vault()), Ok(id));

    // The same ops as direct `World` calls, for the expected results.
    let (mut direct_writer, _residency) = slab_world().into_writer();
    let direct = std::sync::Arc::clone(direct_writer.world());
    let ops = session(id);
    let expected: Vec<OpResult> = ops
        .iter()
        .map(|op| match op {
            Op::Edit(e) => OpResult::Edit(direct_writer.apply(e).unwrap()),
            Op::Stamp { origin, rot, .. } => {
                OpResult::Edit(direct_writer.stamp(&vault(), *origin, *rot).unwrap())
            }
            Op::Drop {
                cells,
                max_drop,
                yield_below,
            } => OpResult::Drop(
                direct_writer
                    .drop_region_through(cells, *max_drop, *yield_below)
                    .unwrap(),
            ),
            Op::Remove {
                cells,
                rubble,
                fraction,
                max_depth,
            } => OpResult::Remove(
                direct_writer
                    .remove_region(cells, *rubble, *fraction, *max_depth)
                    .unwrap(),
            ),
            Op::Pile {
                cells,
                rubble,
                count,
                max_depth,
            } => OpResult::Pile(
                direct_writer
                    .pile_rubble(cells, *rubble, *count, *max_depth)
                    .unwrap(),
            ),
            Op::SpawnBody { .. }
            | Op::Detach { .. }
            | Op::BodyStep { .. }
            | Op::Settle { .. }
            | Op::CarveBody { .. } => {
                unreachable!("slab_session emits world ops only")
            }
        })
        .collect();

    let mut announced = Vec::new();
    for (tick, op) in ops.iter().enumerate() {
        let seq = server.submit(op.clone());
        let report = server.tick();
        assert_eq!((report.applied, report.refused), (1, 0), "tick {tick}");
        let events = shared.poll();
        let [Event::Applied { seq: s, result, .. }] = &events[..] else {
            panic!("tick {tick}: {events:?}");
        };
        assert_eq!(*s, seq);
        announced.push(result.clone());
        let events = owned.poll();
        assert!(
            matches!(&events[..], [Event::Applied { .. }]),
            "tick {tick}: {events:?}"
        );
        assert_eq!(
            owned.world().voxel_hash(),
            server.world().voxel_hash(),
            "tick {tick}"
        );
    }
    assert_eq!(announced, expected);
    assert_eq!(world.voxel_hash(), direct.voxel_hash());

    // The four drops each moved the slab 8 voxels, and the removal piled a quarter of it.
    let drops: Vec<(i32, Vec<(MaterialId, u32)>)> = announced
        .iter()
        .filter_map(|r| match r {
            OpResult::Drop(d) => Some((d.dropped, d.moved.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(drops, vec![(8, vec![(ROCK, 4608)]); 4]);
    let OpResult::Remove(removed) = &announced[7] else {
        panic!("{:?}", announced[7]);
    };
    assert_eq!(
        (removed.removed.as_slice(), removed.placed),
        (&[(ROCK, 4608)][..], 1152)
    );
    assert_eq!(
        world.count_in_box([64, 16, 8], [87, 39, 15]).unwrap(),
        [(ROCK, 4608)]
    );
    assert_eq!(
        world.count_in_box([64, 80, 8], [87, 103, 9]).unwrap(),
        [(RUBBLE, 1152)]
    );
    let OpResult::Edit(stamped) = &announced[0] else {
        panic!("{:?}", announced[0]);
    };
    assert_eq!(stamped.changed_from, [(AIR, 16 * 16 * 16 - 14 * 14 * 14)]);

    // A stamp of an id nobody registered: refused, not logged, no desync.
    let unknown = id ^ 1;
    let logged = server.ops().len();
    let seq = server.submit(Op::Stamp {
        prefab: unknown,
        origin: VoxelCoord([0, 0, 64]),
        rot: Rot::IDENTITY,
        policy: StampPolicy::Overwrite,
        region: None,
    });
    let report = server.tick();
    assert_eq!((report.applied, report.refused), (0, 1));
    assert_eq!(server.ops().len(), logged);
    for client in [&mut shared, &mut owned] {
        let events = client.poll();
        assert!(
            matches!(
                &events[..],
                [Event::Refused { seq: s, error: EditError::UnknownPrefab(u), .. }]
                    if *s == seq && *u == unknown
            ),
            "{events:?}"
        );
    }
    assert!(!owned.desynced());
    assert_eq!(owned.world().voxel_hash(), server.world().voxel_hash());

    // The server's grid is the grid of its world.
    assert_eq!(*server.coarse(), CoarseGrid::build(server.world()));

    // The drops, with no yield threshold, are logged as kind 3 at 21 + 12n bytes.
    let drops: Vec<(u8, usize)> = server
        .ops()
        .entries()
        .iter()
        .filter(|e| matches!(e.op(), Some(Op::Drop { .. })))
        .map(|e| {
            let mut out = Vec::new();
            e.encode(&mut out);
            (out[12], out.len())
        })
        .collect();
    assert_eq!(drops, [(3, 21 + 12 * 9); 4]);

    // The log, through a save's bytes with its prefab table, replays to the same world.
    let file = LogFile {
        seed: 0,
        source_version: 1,
        extent: world.extent(),
        ops: server.ops().clone(),
        inputs: server.inputs().clone(),
        prefabs: server.prefabs().subset(server.ops().prefab_ids()),
        materials: Vec::new(),
    };
    let file = LogFile::decode(&file.encode()).unwrap();
    assert_eq!(file.prefabs.len(), 1);
    let (mut replayed_writer, _residency) = slab_world().into_writer();
    let replayed = std::sync::Arc::clone(replayed_writer.world());
    let results = replayed_writer.replay(&file.ops, &file.prefabs);
    assert_eq!(
        results.into_iter().collect::<Result<Vec<_>, _>>(),
        Ok(expected)
    );
    assert_eq!(replayed.voxel_hash(), world.voxel_hash());
    // And re-simulated from the seed with the save's table.
    let (fresh_writer, _) = slab_world().into_writer();
    let fresh = Arc::clone(fresh_writer.world());
    let resim = Server::resimulate(
        fresh_writer,
        Box::new(NoLogic),
        0,
        &file.prefabs,
        &file.ops,
        &file.inputs,
        u64::MAX,
    )
    .unwrap();
    assert_eq!(resim.encode(), server.ops().encode());
    assert_eq!(fresh.voxel_hash(), world.voxel_hash());

    println!("kinds hash {:#018x}", world.voxel_hash());
    assert_eq!(world.voxel_hash(), SLAB_SESSION_HASH);
}

/// One chunk of air holding a floor `[0, 0, 0]..[64, 64, 8]`, a 32-voxel sliver
/// `[32, 32, 39]..[36, 40, 40]` and a 3 x 3-cell slab `[24, 24, 40]..[48, 48, 48]`, all of
/// [`SLAB_FLOOR`]: the slab rests on a cell holding half of 64 solid voxels.
fn sliver_world() -> World {
    // Generated, not edited: the boxes are disjoint and fill air, so the voxels are the ones
    // three box fills would write, and the world needs no writer before a client owns it.
    const BOXES: [([i32; 3], [i32; 3]); 3] = [
        ([0, 0, 0], [64, 64, 8]),
        ([32, 32, 39], [36, 40, 40]),
        ([24, 24, 40], [48, 48, 48]),
    ];
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            let inside =
                |(lo, hi): &([i32; 3], [i32; 3])| (0..3).all(|a| lo[a] <= v[a] && v[a] < hi[a]);
            if BOXES.iter().any(inside) {
                SLAB_FLOOR
            } else {
                AIR
            }
        }),
        &test_table(),
    )
}

/// The 3 x 3 slab cells at cell height `z`.
fn sliver_slab_cells(z: i32) -> Vec<CellCoord> {
    let mut v = Vec::new();
    for x in 3..=5 {
        for y in 3..=5 {
            v.push(CellCoord([x, y, z]));
        }
    }
    v
}

/// A kind-5 drop through the sliver and a kind-6 pile on the landed slab, through the server:
/// both announced with their results, logged under their kinds, kept in step on an owned
/// client, and replayed from the log to the live world; the server's grid follows.
#[test]
fn a_drop_through_a_sliver_and_its_pile_go_through_the_server() {
    let (writer, _) = sliver_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut server = Server::new(writer, Box::new(NoLogic), 0);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut shared = Client::shared(world.clone(), near);
    let (near, far) = mem_pair();
    server.attach(far);
    let mut owned = Client::owned(sliver_world(), near);

    server.submit(Op::Drop {
        cells: sliver_slab_cells(5),
        max_drop: 32,
        yield_below: 64,
    });
    assert_eq!(server.tick().applied, 1);
    let events = shared.poll();
    let [
        Event::Applied {
            result: OpResult::Drop(d),
            ..
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(
        (d.dropped, d.moved.as_slice(), d.crushed.as_slice()),
        (32, &[(SLAB_FLOOR, 4608)][..], &[(SLAB_FLOOR, 32)][..])
    );

    server.submit(Op::Pile {
        cells: sliver_slab_cells(1),
        rubble: SLAB_RUBBLE,
        count: 32,
        max_depth: 64,
    });
    assert_eq!(server.tick().applied, 1);
    let events = shared.poll();
    let [
        Event::Applied {
            result: OpResult::Pile(p),
            ..
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(p.placed, 32);
    assert_eq!(
        p.aabb,
        Some((VoxelCoord([25, 24, 16]), VoxelCoord([47, 47, 16])))
    );
    assert_eq!(
        world.count_in_box([24, 24, 16], [47, 47, 16]).unwrap(),
        [(AIR, 544), (SLAB_RUBBLE, 32)]
    );

    let events = owned.poll();
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(!owned.desynced(), "{events:?}");
    assert_eq!(owned.world().voxel_hash(), world.voxel_hash());

    // Logged under kinds 5 and 6, at 23 + 12n and 27 + 12n bytes for the 9 cells.
    let sizes: Vec<(u8, usize)> = server
        .ops()
        .entries()
        .iter()
        .filter(|e| e.op().is_some())
        .map(|e| {
            let mut out = Vec::new();
            e.encode(&mut out);
            (out[12], out.len())
        })
        .collect();
    assert_eq!(sizes, [(5, 131), (6, 135)]);
    let bytes = server.ops().encode();
    let (mut replayed_writer, _residency) = sliver_world().into_writer();
    let replayed = std::sync::Arc::clone(replayed_writer.world());
    let results = replayed_writer.replay(&OpLog::decode(&bytes).unwrap(), &PrefabRegistry::new());
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(replayed.voxel_hash(), world.voxel_hash());
    assert_eq!(*server.coarse(), CoarseGrid::build(&world));
}

/// A client registry that lacks the stamp's prefab refuses the op on its side: a desync.
#[test]
fn an_owned_client_without_the_prefab_desyncs() {
    let mut server = Server::new(slab_world().into_writer().0, Box::new(NoLogic), 0);
    let id = server.register_prefab(vault()).unwrap();
    let (near, far) = mem_pair();
    server.attach(far);
    let mut owned = Client::owned(slab_world(), near);
    server.submit(session(id).remove(0));
    server.tick();
    let events = owned.poll();
    assert!(
        matches!(
            &events[..],
            [Event::Desync {
                seq: 0,
                ours: None,
                ..
            }]
        ),
        "{events:?}"
    );
}

/// Registering an equal prefab again is a no-op under the same id, while a colliding id with
/// different content is refused on both `Server::register_prefab` and `Client::register_prefab`.
#[test]
fn registering_the_same_prefab_twice_keeps_one() {
    use svet_world::prefab::PrefabCollision;

    let mut server = Server::new(slab_world().into_writer().0, Box::new(NoLogic), 0);
    let id = server.register_prefab(vault()).unwrap();
    assert_eq!(server.register_prefab(vault()), Ok(id));
    assert_eq!(server.prefabs().len(), 1);
    assert_eq!(server.prefabs().get(id).map(|p| p.id()), Some(id));

    let a = Arc::new(Prefab::uniform([4, 4, 4], 2).with_id_for_test(0xC011_1DE0));
    let b = Arc::new(Prefab::uniform([4, 4, 4], 3).with_id_for_test(0xC011_1DE0));
    assert_eq!(server.register_prefab(a.clone()), Ok(0xC011_1DE0));
    assert_eq!(
        server.register_prefab(b.clone()),
        Err(PrefabCollision { id: 0xC011_1DE0 })
    );
    assert_eq!(
        server.prefabs().get(0xC011_1DE0).map(|p| p.as_ref()),
        Some(a.as_ref())
    );

    let (near, _far) = mem_pair();
    let mut owned = Client::owned(slab_world(), near);
    assert_eq!(owned.register_prefab(a), Ok(0xC011_1DE0));
    assert_eq!(
        owned.register_prefab(b),
        Err(PrefabCollision { id: 0xC011_1DE0 })
    );
}

/// Idle ticks incrementally drain streamed chunks into `Server::coarse` in bounded batches,
/// and an active tick (carrying an op) finishes draining any remaining backlog immediately.
#[test]
fn idle_ticks_amortize_streamed_coarse_sync() {
    let mut table = MaterialTable::new();
    let stone = table.push(Material::named("stone"));
    let (writer, mut residency) = World::new(&table).into_writer();
    let mut server = Server::new(writer, Box::new(NoLogic), 0);
    assert!(server.coarse().is_empty());

    let cfg = StreamConfig {
        residency: stream::Residency {
            r_full: 3,
            r_lod: 3,
            hysteresis: 1,
            clip: None,
        },
        workers: 2,
        persist: persist::PersistConfig::default(),
    };
    let mut streamer = Streamer::new(Arc::new(UniformSource(stone)), cfg);
    streamer.update(&[VoxelCoord([0, 0, 0])]);
    streamer.wait_idle(&mut residency);

    let total = server.world().store().len();
    assert!(
        total > 100,
        "expected > 100 streamed chunks to exceed one idle batch, got {total}"
    );

    // One idle tick drains at most one bounded batch (<= 64) rather than stalling for all chunks.
    server.tick();
    let after_one = server.coarse().chunks().len();
    assert!(
        after_one > 0 && after_one <= 64,
        "expected bounded idle batch in 1..=64, got {after_one}"
    );

    // A second idle tick makes forward progress on the backlog.
    server.tick();
    let after_two = server.coarse().chunks().len();
    assert!(
        after_two > after_one && after_two <= 128,
        "expected second idle batch to advance coarse grid ({after_one} -> {after_two})"
    );

    // An active tick drains any remaining backlog completely before running the op.
    server.submit(Op::Edit(EditOp::box_(
        Fixed3([0, 0, 0]),
        Fixed3([FIXED_ONE, FIXED_ONE, FIXED_ONE]),
        Mode::Carve,
    )));
    server.tick();
    assert_eq!(*server.coarse(), CoarseGrid::build(server.world()));
}

/// Plan 0191 Phase 4: a diagonal capsule carve on `Server` updates only touched chunks via
/// `CoarseGrid::update(&r.edit_result())` (keeping `Server::coarse()` exact), and
/// `Server::resimulate_with_support` preserves custom `SupportSettings` and anchors.
#[test]
fn diagonal_capsule_updates_coarse_and_resimulate_preserves_support() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let extent = ChunkExtent::new([0, 0, 0], [3, 3, 3]);
    let make_world = || World::generate(extent, &UniformSource(rock), &table);
    let (writer, _r) = make_world().into_writer();
    let mut server = Server::new(writer, Box::new(NoLogic), 7);

    // Diagonal capsule spanning 3 chunks along X, Y, Z.
    let cap = EditOp::capsule(
        Fixed3([8 * FIXED_ONE, 8 * FIXED_ONE, 8 * FIXED_ONE]),
        Fixed3([180 * FIXED_ONE, 180 * FIXED_ONE, 180 * FIXED_ONE]),
        2 * FIXED_ONE,
        Mode::Carve,
    );
    server.submit(Op::Edit(cap));
    let report = server.tick();
    assert_eq!(report.applied, 1);
    assert_eq!(*server.coarse(), CoarseGrid::build(server.world()));

    // Verify `resimulate_with_support` passes custom `SupportSettings` and explicit anchors to
    // logic during replay.
    struct SupportCheckLogic;
    impl Logic for SupportCheckLogic {
        fn init(&mut self, _host: &mut dyn Host, _seed: u64) {}

        fn tick(&mut self, host: &mut dyn Host, tick: u64, _inputs: &[ClientInput]) -> TickOutput {
            if tick == 0 {
                // Anchor [0, 0, 0] keeps the carved neighbor anchored; query unsupported on [1,1,1].
                let regions = host.unsupported(&[CellCoord([1, 1, 1])]);
                if regions.is_empty() {
                    let _ = host.apply(Op::Edit(EditOp::box_(
                        Fixed3([0, 0, 0]),
                        Fixed3([FIXED_ONE, FIXED_ONE, FIXED_ONE]),
                        Mode::Carve,
                    )));
                }
            }
            TickOutput::default()
        }
    }

    let custom_support = SupportSettings {
        solid_min: 1,
        ..SupportSettings::default()
    };
    let anchor = [CellCoord([1, 1, 1])];
    let (w_live, _r1) = make_world().into_writer();
    let mut live_srv = Server::new(w_live, Box::new(SupportCheckLogic), 11);
    live_srv.set_support(custom_support, &anchor);
    live_srv.tick();
    assert_eq!(live_srv.ops().len(), 1);

    let (w_resim, _r2) = make_world().into_writer();
    let resim_ops = Server::resimulate_with_support(
        w_resim,
        Box::new(SupportCheckLogic),
        11,
        &PrefabRegistry::new(),
        live_srv.ops(),
        live_srv.inputs(),
        10,
        (custom_support, &anchor),
        None,
    )
    .expect("resimulate_with_support succeeds");
    assert_eq!(resim_ops, *live_srv.ops());
}
