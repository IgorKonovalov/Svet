//! Streaming residency: which chunks a `Streamer` loads and evicts around a focus, that a
//! streamed chunk equals the generated one, and that edits and evictions exclude each other.

use crate::support;

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, mpsc};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk};
use svet_world::lod::ChunkMips;
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;
use svet_world::stream::{
    ChunkPrep, DEFAULT_KEEP_CAP_BYTES, EVICT_PER_POLL, Prepared, Tier, UpdateCounts, UpdateKind,
    chunks_entering, chunks_in_ball,
};
use svet_world::stream::{Footprint, QueuePlan};

use support::*;
use svet_world::*;

fn config(r_full: i32, r_lod: i32, hysteresis: i32, workers: usize) -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full,
            r_lod,
            hysteresis,
            clip: None,
        },
        workers,
        persist: PersistConfig::default(),
    }
}

fn solid3_streamer(workers: usize) -> (Arc<World>, svet_world::Residency, Streamer) {
    let (world, res) = resident(World::new(&test_table()));
    (
        world,
        res,
        Streamer::new(Arc::new(UniformSource(3)), config(2, 2, 1, workers)),
    )
}

/// Counts of each coordinate in `loaded`.
fn tally(loaded: &[(ChunkCoord, Tier)], into: &mut BTreeMap<ChunkCoord, u32>) {
    for &(c, tier) in loaded {
        assert_eq!(tier, Tier::Full);
        *into.entry(c).or_default() += 1;
    }
}

#[test]
fn a_radius_2_residency_loads_33_chunks_then_keeps_42_after_a_move() {
    let (world, mut res, mut s) = solid3_streamer(4);
    let mut loads = BTreeMap::new();

    s.update(&[VoxelCoord([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    let first = ball([0, 0, 0], 4);
    assert_eq!(first.len(), 33);
    assert_eq!(world.store().coords(), first);
    assert!(ev.evicted.is_empty());
    tally(&ev.loaded, &mut loads);

    s.update(&[VoxelCoord([192, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    tally(&ev.loaded, &mut loads);

    let near = ball([3, 0, 0], 4);
    let kept: Vec<ChunkCoord> = first
        .iter()
        .copied()
        .filter(|c| !near.contains(c) && ball([3, 0, 0], 9).contains(c))
        .collect();
    assert_eq!(near.len(), 33);
    assert_eq!(kept.len(), 9);
    let mut expect: Vec<ChunkCoord> = near.iter().chain(&kept).copied().collect();
    expect.sort_unstable();
    assert_eq!(world.store().coords(), expect);
    assert_eq!(world.store().len(), 42);

    let mut evicted = ev.evicted.clone();
    evicted.sort_unstable();
    let far: Vec<ChunkCoord> = first
        .iter()
        .copied()
        .filter(|c| !ball([3, 0, 0], 9).contains(c))
        .collect();
    assert_eq!(far.len(), 22);
    assert_eq!(evicted, far);

    // Every chunk resident now was loaded exactly once over both steps; so was every evicted
    // one, and nothing else was loaded.
    for c in &expect {
        assert_eq!(loads.get(c), Some(&1), "{c:?}");
    }
    for c in &far {
        assert_eq!(loads.get(c), Some(&1), "{c:?}");
    }
    assert_eq!(loads.len(), 42 + 22);
    assert_eq!(s.stats().resident_full, 42);
    assert_eq!(s.stats().in_flight, 0);
}

/// A hook that hands back the chunk's coordinate and its first brick's material.
struct FirstBrick;

impl ChunkPrep for FirstBrick {
    fn prepare(&self, coord: ChunkCoord, chunk: &Chunk) -> Prepared {
        let first = match chunk.brick(0) {
            Brick::Uniform(m) => *m,
            Brick::Full(_) => MaterialId::MAX,
        };
        Prepared(Arc::new((coord, first)))
    }
}

#[test]
fn the_workers_hand_back_the_hooks_result_for_each_full_load() {
    let (_, mut res, mut s) = solid3_streamer(2);
    s.set_prep(Some(Arc::new(FirstBrick)));
    s.update(&[VoxelCoord([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    let full: Vec<ChunkCoord> = ev
        .loaded
        .iter()
        .filter(|(_, t)| *t == Tier::Full)
        .map(|(c, _)| *c)
        .collect();
    assert_eq!(full.len(), 33);
    let got: Vec<ChunkCoord> = ev.prepared.iter().map(|(c, _)| *c).collect();
    assert_eq!(got, full, "one result a full load, in the same order");
    for (c, p) in &ev.prepared {
        let v = p.0.clone().downcast::<(ChunkCoord, MaterialId)>().unwrap();
        assert_eq!(*v, (*c, 3), "the hook saw the loaded chunk");
    }
    // Without the hook, a load carries none.
    s.set_prep(None);
    s.update(&[VoxelCoord([192, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.loaded.iter().any(|(_, t)| *t == Tier::Full));
    assert!(ev.prepared.is_empty());
}

#[test]
fn streamed_chunks_equal_generated_chunks() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(cave_like_source()), config(1, 1, 0, 4));
    s.update(&[VoxelCoord([10, 20, 30])]);
    s.wait_idle(&mut res);
    let coords = world.store().coords();
    assert_eq!(coords, ball([0, 0, 0], 1));

    let reference = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 2]),
        &cave_like_source(),
        &test_table(),
    );
    let mut mixed = 0;
    for &c in &coords {
        assert_eq!(
            chunks_hash(&world, &[c]),
            chunks_hash(&reference, &[c]),
            "{c:?}"
        );
        let chunk = world.store().get(c).unwrap();
        let chunk = chunk.read().unwrap();
        mixed += usize::from(chunk.bricks().iter().any(Brick::is_full));
    }
    // The source is not trivially uniform: most chunks hold Full bricks.
    assert!(mixed >= 4, "{mixed} chunks with Full bricks");
}

#[test]
fn residency_hash_does_not_depend_on_worker_count() {
    let hash = |workers| {
        let (world, mut res) = resident(World::new(&test_table()));
        let mut s = Streamer::new(Arc::new(cave_like_source()), config(2, 2, 1, workers));
        s.update(&[VoxelCoord([0, 0, 0])]);
        s.wait_idle(&mut res);
        assert_eq!(world.store().len(), 33);
        world_hash(&world)
    };
    assert_eq!(hash(1), hash(8));
}

/// Under lockstep the workers take nothing outside a poll, and a poll runs every queued load
/// to its end before it applies: one poll after the update leaves nothing queued or in
/// flight and the 33 full chunks resident, as a free-running `wait_idle` does.
#[test]
fn a_lockstep_poll_runs_every_queued_load_and_applies_it() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(cave_like_source()), config(2, 2, 1, 2));
    s.set_lockstep(true);
    s.update(&[VoxelCoord([0, 0, 0])]);
    assert!(s.stats().queued > 0);
    s.poll(&mut res);
    let st = s.stats();
    assert_eq!((st.queued, st.in_flight), (0, 0), "{st:?}");
    assert_eq!(world.store().len(), 33);
}

#[test]
fn a_carve_on_an_evicted_chunk_is_refused_and_changes_nothing() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 2, 1, 2));
    s.update(&[VoxelCoord([0, 0, 0])]);
    s.wait_idle(&mut res);
    s.update(&[VoxelCoord([192, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    let gone = ChunkCoord([-2, 0, 0]);
    assert!(ev.evicted.contains(&gone));

    let before = world_hash(&world);
    let op = EditOp::sphere(center_of_voxel([-96, 32, 32]), 4 * FIXED_ONE, Mode::Carve);
    assert_eq!(writer.apply(&op), Err(EditError::NotResident(gone)));
    assert_eq!(world_hash(&world), before);
}

fn at_chunk(c: [i32; 3]) -> VoxelCoord {
    VoxelCoord(c.map(|v| v * CHUNK_EDGE))
}

/// Air cells of level `n` of `mips`.
fn air_cells(mips: &ChunkMips, n: usize) -> usize {
    let e = 64 >> n;
    (0..e * e * e)
        .filter(|&i| mips.cell(n, [i % e, i / e % e, i / (e * e)]) == AIR)
        .count()
}

#[test]
fn a_lod_ring_holds_26_mip_only_chunks_that_edits_and_queries_cannot_see() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(1, 2, 0, 4));
    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    let full = ball([0, 0, 0], 1);
    let ring: Vec<ChunkCoord> = ball([0, 0, 0], 4)
        .into_iter()
        .filter(|c| !full.contains(c))
        .collect();
    assert_eq!((full.len(), ring.len()), (7, 26));
    assert_eq!(world.store().coords(), full);
    assert_eq!(world.lod_coords(), ring);
    let lods = ev
        .loaded
        .iter()
        .filter(|(_, t)| *t == Tier::LodOnly)
        .count();
    assert_eq!(lods, 26);
    assert_eq!((s.stats().resident_full, s.stats().resident_lod), (7, 26));

    for &c in &ring {
        assert_eq!(s.tier(c), Some(Tier::LodOnly));
        let v = c.min_voxel().0.map(|v| v + 5);
        assert_eq!(world.material_at(v), None, "{c:?}");
        let op = EditOp::sphere(center_of_voxel(v), 2 * FIXED_ONE, Mode::Carve);
        assert_eq!(writer.apply(&op), Err(EditError::NotResident(c)));
        assert!(world.count_in_box(v, v).unwrap().is_empty());
    }
}

#[test]
fn a_carved_chunk_demotes_to_its_mips_and_promotes_back_from_persistence() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(1, 2, 0, 4));
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    let carved = ChunkCoord([1, 0, 0]);
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([96, 32, 32]),
            10 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 4169)]);
    assert_eq!(r.touched, [carved]);
    let after_carve = chunks_hash(&world, &[carved]);

    // Squared distance 4 from [-1, 0, 0]: past r_full = 1, within r_lod = 2.
    s.update(&[at_chunk([-1, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.demoted.contains(&carved), "{:?}", ev.demoted);
    assert_eq!(s.tier(carved), Some(Tier::LodOnly));
    assert!(!world.store().contains(carved));
    assert!(s.is_persisted(carved));
    let mips = world.lod(carved).expect("demoted to its mips");
    assert_eq!(
        (
            air_cells(&mips, 1),
            air_cells(&mips, 2),
            air_cells(&mips, 3)
        ),
        (410, 32, 0)
    );

    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.loaded.contains(&(carved, Tier::Full)));
    assert_eq!(s.tier(carved), Some(Tier::Full));
    assert!(world.lod(carved).is_none());
    assert!(!s.is_persisted(carved));
    assert_eq!(chunks_hash(&world, &[carved]), after_carve);
}

/// `Full` bricks over the resident chunks.
fn full_bricks(world: &World) -> usize {
    world.stats().full_bricks
}

/// A streamer of the cave-like source with the 7 chunks within distance 1 of the origin
/// resident (no LOD band).
fn cave_residency() -> (Arc<World>, svet_world::Residency, Streamer) {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(cave_like_source()), config(1, 1, 0, 2));
    s.update(&[VoxelCoord([0, 0, 0])]);
    s.wait_idle(&mut res);
    assert_eq!(world.store().coords(), ball([0, 0, 0], 1));
    (world, res, s)
}

/// Moves the focus 16 chunks away, so every chunk of [`cave_residency`] is evicted, and
/// returns the evicted coordinates.
fn move_away(res: &mut svet_world::Residency, s: &mut Streamer) -> Vec<ChunkCoord> {
    s.update(&[VoxelCoord([16 * 64, 0, 0])]);
    let mut evicted = s.wait_idle(res).evicted;
    evicted.sort_unstable();
    evicted
}

/// An evicted chunk still held elsewhere keeps its bricks for its holder.
#[test]
fn an_evicted_chunk_held_elsewhere_keeps_its_bricks() {
    let (world, mut res, mut s) = cave_residency();
    let held: Vec<_> = world
        .store()
        .coords()
        .into_iter()
        .map(|c| (c, world.store().get(c).unwrap()))
        .collect();
    let f = full_bricks(&world);
    move_away(&mut res, &mut s);
    let mut still_full = 0;
    for (c, chunk) in &held {
        assert!(!world.store().contains(*c), "{c:?} still resident");
        assert_eq!(Arc::strong_count(chunk), 1, "{c:?}");
        still_full += chunk
            .read()
            .unwrap()
            .bricks()
            .iter()
            .filter(|b| b.is_full())
            .count();
    }
    assert_eq!(still_full, f);
}

/// Lowering `r_full` by one demotes the chunks at the old full edge to LOD-only within the
/// next polls, at the same focus; raising it back promotes them, and an edited one among them
/// comes back from persistence with the hash it had before the round trip.
#[test]
fn set_radii_demotes_the_full_edge_and_promotes_it_back() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 3, 0, 4));
    let focus = VoxelCoord([0, 0, 0]);
    s.update(&[focus]);
    s.wait_idle(&mut res);
    let full = ball([0, 0, 0], 4);
    assert_eq!(world.store().coords(), full);
    // The old edge: full at r_full 2, past r_full 1.
    let edge: Vec<ChunkCoord> = full
        .iter()
        .copied()
        .filter(|c| !ball([0, 0, 0], 1).contains(c))
        .collect();
    assert_eq!(edge.len(), 26);
    let edited = ChunkCoord([2, 0, 0]);
    assert!(edge.contains(&edited));
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([160, 32, 32]),
            10 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.touched, [edited]);
    let before: Vec<u64> = edge.iter().map(|&c| chunks_hash(&world, &[c])).collect();

    s.set_radii(1, 3);
    assert_eq!(s.config().residency.r_full, 1);
    // The focus has not moved: the polls alone demote.
    let ev = settle(&mut s, &mut res, chunks_in_ball(3), |_, _| {});
    assert!(ev.evicted.is_empty());
    let mut demoted = ev.demoted;
    demoted.sort_unstable();
    assert_eq!(demoted, edge);
    assert_eq!(world.store().coords(), ball([0, 0, 0], 1));
    for &c in &edge {
        assert_eq!(s.tier(c), Some(Tier::LodOnly), "{c:?}");
        assert!(world.lod(c).is_some(), "{c:?}");
    }
    assert!(s.is_persisted(edited));

    s.set_radii(2, 3);
    s.update(&[focus]);
    let ev = settle(&mut s, &mut res, chunks_in_ball(3), |_, _| {});
    let mut promoted: Vec<ChunkCoord> = ev
        .loaded
        .iter()
        .filter(|(_, t)| *t == Tier::Full)
        .map(|&(c, _)| c)
        .collect();
    promoted.sort_unstable();
    assert_eq!(promoted, edge);
    assert_eq!(world.store().coords(), full);
    assert!(!s.is_persisted(edited));
    let after: Vec<u64> = edge.iter().map(|&c| chunks_hash(&world, &[c])).collect();
    assert_eq!(after, before);
    assert_eq!(world.material_at([160, 32, 32]), Some(AIR));
}

/// Polls until no job is queued or running, asserting after every poll that the resident
/// chunks, full and LOD-only, number at most `bound`, and running `each` on the streamer and
/// the world; returns the polls' events.
fn settle(
    s: &mut Streamer,
    res: &mut svet_world::Residency,
    bound: u64,
    mut each: impl FnMut(&Streamer, &World),
) -> StreamEvents {
    let mut all = StreamEvents::default();
    loop {
        let ev = s.poll(res);
        each(s, res.world());
        let world = res.world();
        let resident = world.store().len() + world.lod_coords().len();
        assert!(
            resident as u64 <= bound,
            "{resident} resident, bound {bound}"
        );
        all.loaded.extend(ev.loaded);
        all.demoted.extend(ev.demoted);
        all.evicted.extend(ev.evicted);
        all.errors.extend(ev.errors);
        let st = s.stats();
        if st.in_flight == 0 && st.queued == 0 {
            return all;
        }
        std::thread::yield_now();
    }
}

/// The lattice balls the streamed mirror's record count is sized from.
#[test]
fn chunks_in_ball_counts_the_lattice_points() {
    assert_eq!(chunks_in_ball(0), 1);
    assert_eq!(chunks_in_ball(1), 7);
    assert_eq!(chunks_in_ball(2), 33);
    assert_eq!(chunks_in_ball(24), 57_777);
    assert_eq!(chunks_in_ball(25), 65_267);
    assert_eq!(chunks_in_ball(-1), 0);
}

/// A seeded 300-step walk of one focus: unit steps in all 26 directions, a 10-chunk jump
/// every 60 steps, and new radii at step 150. With the incremental oracle on, every
/// incremental queue update is compared, job for job with its in-flight and wanted-since
/// state, with a full rebuild from the same state, and every incremental sweep's evictions
/// and demotions with a full scan of residency; a difference panics.
#[test]
fn the_incremental_queue_and_sweep_equal_the_full_rebuild_over_a_walk() {
    let (_, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(3, 5, 1, 2));
    s.set_incremental_oracle(true);
    let mut rng = SplitMix64(0x0023_0004);
    let steps: Vec<[i32; 3]> = (0..27)
        .map(|i| [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1])
        .filter(|d| *d != [0; 3])
        .collect();
    assert_eq!(steps.len(), 26);
    let mut at = [0i32; 3];
    let mut unit = 0;
    let mut seen = HashSet::new();
    for step in 0..300 {
        if step > 0 && step % 60 == 0 {
            at[0] += 10;
        } else if step > 0 {
            let d = steps[rng.range(0, 25) as usize];
            seen.insert(d);
            at = [0, 1, 2].map(|k| at[k] + d[k]);
            unit += 1;
        }
        if step == 150 {
            s.set_radii(2, 4);
        }
        s.update(&[VoxelCoord(at.map(|v| v * 64 + 5))]);
        s.poll(&mut res);
        if step % 7 == 0 {
            s.wait_idle(&mut res);
        }
    }
    s.wait_idle(&mut res);
    let (queues, sweeps) = s.oracle_checks();
    println!(
        "{unit} unit steps, {} directions; {queues} queue and {sweeps} sweep checks",
        seen.len()
    );
    assert_eq!(seen.len(), 26);
    assert_eq!(queues, unit);
    assert!(sweeps > 100, "{sweeps} incremental sweeps");
}

/// A uniform source of material 3 whose first `chunk` call reports its coordinate and blocks
/// until released; its second call reports that it started (`next`); every later call returns
/// at once. With one worker the second call is that worker's next job, so the first job's
/// result is already sent when `next` is.
struct GateSource {
    entered: Mutex<Option<mpsc::Sender<ChunkCoord>>>,
    release: Mutex<mpsc::Receiver<()>>,
    next: Mutex<Option<mpsc::Sender<()>>>,
}

impl WorldSource for GateSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        if let Some(tx) = self.entered.lock().unwrap().take() {
            tx.send(coord).unwrap();
            self.release.lock().unwrap().recv().unwrap();
        } else if let Some(tx) = self.next.lock().unwrap().take() {
            tx.send(()).unwrap();
        }
        UniformSource(3).chunk(coord, out);
    }
}

/// A full chunk whose focus jumps away while it loads lands past the full band (inside the
/// LOD band) and is inserted anyway; the next poll, with the focus still, sweeps it out of the
/// full tier, and its demotion completes as a `demoted` event. One worker: the poll that lands
/// the chunk runs once the worker has started its next job, so the chunk's result is sent.
#[test]
fn a_full_chunk_landing_outside_its_band_is_demoted_by_the_next_poll() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (next_tx, next_rx) = mpsc::channel();
    let source = GateSource {
        entered: Mutex::new(Some(entered_tx)),
        release: Mutex::new(release_rx),
        next: Mutex::new(Some(next_tx)),
    };
    let (world, mut res) = resident(World::new(&test_table()));
    // keep_full2 = 1, keep_lod2 = 9.
    let mut s = Streamer::new(Arc::new(source), config(1, 3, 0, 1));
    s.set_incremental_oracle(true);
    s.update(&[VoxelCoord([5, 5, 5])]);
    let held = entered_rx.recv().unwrap();
    // Two chunks along x from the held chunk: past the full band, inside the LOD band.
    let focus = ChunkCoord([held.0[0] + 2, held.0[1], held.0[2]]);
    s.update(&[VoxelCoord(focus.0.map(|c| c * 64 + 5))]);
    release_tx.send(()).unwrap();
    // The LOD band around the new focus holds jobs, so the worker starts another.
    next_rx.recv().unwrap();

    let ev = s.poll(&mut res);
    let landed = ev.loaded.contains(&(held, Tier::Full));
    assert!(landed, "{held:?} never landed");
    assert_eq!(s.tier(held), Some(Tier::Full));
    assert!(world.store().contains(held));

    // The first further poll sweeps it: it leaves the store and the full tier, its demotion
    // queued.
    let ev = s.poll(&mut res);
    assert!(!ev.loaded.contains(&(held, Tier::Full)));
    assert_ne!(s.tier(held), Some(Tier::Full));
    assert!(!world.store().contains(held));
    // The second further poll applies the demotion's result once the worker returns it.
    let ev = s.wait_idle(&mut res);
    assert!(
        ev.demoted.contains(&held) || ev.evicted.contains(&held),
        "{held:?} neither demoted nor evicted: {ev:?}"
    );
    assert_eq!(s.tier(held), Some(Tier::LodOnly));
}

/// The resident tiers counted by walking every chunk within `reach` chunks of the origin on
/// each axis: `(full, LOD-only)`.
fn walk_counts(s: &Streamer, reach: i32) -> (usize, usize) {
    let mut counts = (0, 0);
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                match s.tier(ChunkCoord([x, y, z])) {
                    Some(Tier::Full) => counts.0 += 1,
                    Some(Tier::LodOnly) => counts.1 += 1,
                    None => {}
                }
            }
        }
    }
    counts
}

/// A seeded flight of 200 steps over a uniform world (radii 2 and 4, hysteresis 1, two
/// workers): each step moves the focus up to two chunks on one axis inside a 6-chunk cube, and
/// every 25th changes the full radius between 1 and 2 (demoting the full edge, then promoting
/// it); every 10th step waits for the workers, the rest poll once, so loads, demotions and
/// evictions land part-way. After every step `stats()`'s `resident_full` and `resident_lod`
/// equal a walk over every chunk the residency can reach (the cube plus the LOD radius and the
/// hysteresis).
#[test]
fn stats_counts_match_a_walk() {
    let (_, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 4, 1, 2));
    let mut seed: u64 = 0x5eed_0064;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as i32
    };
    let mut focus = [0i32; 3];
    let reach = 6 + 4 + 1 + 1;
    let (mut demotions, mut evictions) = (0, 0);
    for step in 0..200 {
        let axis = (next() % 3) as usize;
        focus[axis] = (focus[axis] + next() % 5 - 2).clamp(-6, 6);
        if step % 25 == 24 {
            let r_full = if s.config().residency.r_full == 2 {
                1
            } else {
                2
            };
            s.set_radii(r_full, 4);
        }
        s.update(&[VoxelCoord(focus.map(|c| c * CHUNK_EDGE))]);
        let ev = if step % 10 == 9 {
            s.wait_idle(&mut res)
        } else {
            s.poll(&mut res)
        };
        demotions += ev.demoted.len();
        evictions += ev.evicted.len();
        let st = s.stats();
        assert_eq!(
            (st.resident_full, st.resident_lod),
            walk_counts(&s, reach),
            "step {step}, focus {focus:?}"
        );
        assert_eq!(st.ticks, s.ticks());
    }
    println!("{demotions} demotions, {evictions} evictions over the flight");
    assert!(
        demotions > 0 && evictions > 0,
        "the flight demoted and evicted"
    );
}

/// A 192 x 10 x 10 prefab of material 2, a third of its voxels unwritten, so a stamp at x 128
/// meets chunks 2, 3 and 4 along x.
fn wide_prefab() -> Prefab {
    Prefab::from_fn([192, 10, 10], |[x, y, z]| {
        ((x + y + z) % 3 != 0).then_some(2)
    })
}

/// Plan 0083 Phase 5 done-when 1: the 3-chunk-wide prefab stamped with its middle chunk not
/// resident (two foci keep chunks 2 and 4 and leave 3 out) returns `Ok` with the two resident
/// chunks' counts and one pending placement; once the streamer makes the middle chunk resident,
/// the world's voxel hash equals a world where every chunk was resident at the stamp, and no
/// placement is pending.
#[test]
fn a_stamp_past_residency_finishes_when_the_chunk_arrives() {
    let ends = [VoxelCoord([0, 0, 0]), VoxelCoord([6 * 64, 0, 0])];
    let all = [ends[0], VoxelCoord([3 * 64, 0, 0]), ends[1]];
    let p = wide_prefab();
    let origin = [128, 3, 3];

    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 2, 1, 2));
    s.update(&ends);
    s.wait_idle(&mut res);
    let middle = ChunkCoord([3, 0, 0]);
    assert!(world.store().contains(ChunkCoord([2, 0, 0])));
    assert!(world.store().contains(ChunkCoord([4, 0, 0])));
    assert!(!world.store().contains(middle));
    let r = writer.stamp(&p, origin, Rot::IDENTITY).unwrap();
    assert_eq!(r.touched, [ChunkCoord([2, 0, 0]), ChunkCoord([4, 0, 0])]);
    // Every written voxel of the two end chunks changes rock (3) into material 2.
    let written_in = |cx: i32| {
        let mut n = 0u32;
        for x in 0..192 {
            if (origin[0] + x).div_euclid(64) != cx {
                continue;
            }
            for y in 0..10 {
                for z in 0..10 {
                    n += u32::from(p.get([x, y, z]).is_some());
                }
            }
        }
        n
    };
    assert_eq!(r.changed_from, [(3, written_in(2) + written_in(4))]);
    assert_eq!(world.store().pending_placements(), 1);

    s.update(&all);
    s.wait_idle(&mut res);
    assert!(world.store().contains(middle));
    assert_eq!(world.store().pending_placements(), 0);
    assert_eq!(world.store().placement_writes(), 1);

    let (mut whole_writer, mut whole_res) = resident_writer(World::new(&test_table()));
    let whole = Arc::clone(whole_writer.world());
    let mut t = Streamer::new(Arc::new(UniformSource(3)), config(2, 2, 1, 2));
    t.update(&all);
    t.wait_idle(&mut whole_res);
    whole_writer.stamp(&p, origin, Rot::IDENTITY).unwrap();
    assert_eq!(whole.store().pending_placements(), 0);
    assert_eq!(world.store().coords(), whole.store().coords());
    assert_eq!(world.voxel_hash(), whole.voxel_hash());
}

/// A focus jump that puts every resident chunk past the LOD ball: radii 2 and 7 with
/// hysteresis 1 leave `chunks_in_ball(7)` resident (at least 1 000), and a jump of 100 chunks
/// along x puts all of them past `r_lod + h`. Poll `k` after the jump evicts
/// `min(EVICT_PER_POLL, n - k * EVICT_PER_POLL)` of them and defers the rest, so all are gone
/// within `ceil(n / EVICT_PER_POLL)` polls; the evictions, joined in poll order, are the sorted
/// list the uncapped sweep gives; an evicted chunk leaves residency, a deferred one stays
/// resident. The incremental oracle is on, so every sweep after the jump's full scan is
/// compared with a full scan of residency, uncapped, at that poll.
#[test]
fn a_focus_jump_evicts_at_most_the_cap_a_poll_in_the_sweeps_order() {
    let (_, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 7, 1, 4));
    s.set_incremental_oracle(true);
    s.update(&[VoxelCoord([5, 5, 5])]);
    s.wait_idle(&mut res);
    let old = ball([0, 0, 0], 49);
    let n = old.len();
    assert_eq!(n as u64, chunks_in_ball(7));
    assert!(n >= 1_000, "{n} resident");
    assert_eq!(s.deferred_removals(), 0);
    for &c in &old {
        assert!(s.tier(c).is_some(), "{c:?} resident before the jump");
    }

    s.update(&[VoxelCoord([100 * CHUNK_EDGE + 5, 5, 5])]);
    let polls = n.div_ceil(EVICT_PER_POLL);
    assert_eq!(polls, 6, "{n} chunks at {EVICT_PER_POLL} a poll");
    let (_, sweeps_before) = s.oracle_checks();
    let mut evicted = Vec::new();
    for k in 0..polls {
        let ev = s.poll(&mut res);
        let want = EVICT_PER_POLL.min(n - k * EVICT_PER_POLL);
        assert_eq!(ev.evicted.len(), want, "poll {k}");
        evicted.extend(ev.evicted);
        assert_eq!(s.deferred_removals(), n - evicted.len(), "poll {k}");
        for (i, &c) in old.iter().enumerate() {
            assert_eq!(s.tier(c).is_some(), i >= evicted.len(), "poll {k}, {c:?}");
        }
    }
    assert_eq!(evicted, old, "the sweep's order");
    let (_, sweeps) = s.oracle_checks();
    assert_eq!(
        sweeps - sweeps_before,
        polls as u64 - 1,
        "every poll after the jump's full scan is checked"
    );
    let ev = s.wait_idle(&mut res);
    assert!(ev.evicted.is_empty(), "{:?}", ev.evicted);
    assert_eq!(s.deferred_removals(), 0);
}

/// `Streamer::last_update` names what the last update did: the first is a jump that evaluates
/// no shell, a one-chunk move a step that evaluates some, an unchanged focus nothing.
#[test]
fn the_last_update_counts_its_refocus() {
    let (_world, _res, mut s) = solid3_streamer(1);
    assert_eq!(s.last_update(), UpdateCounts::default());
    s.update(&[at_chunk([0, 0, 0])]);
    let first = s.last_update();
    assert_eq!(first.kind, UpdateKind::Jump);
    assert_eq!((first.drained, first.eval, first.clip_queued), (0, 0, 0));
    s.update(&[at_chunk([1, 0, 0])]);
    let step = s.last_update();
    assert_eq!(step.kind, UpdateKind::Step);
    assert!(step.eval > 0, "{step:?}");
    s.update(&[at_chunk([1, 0, 0])]);
    assert_eq!(s.last_update(), UpdateCounts::default());
}

/// The full-tier queue of a fresh plan at `r_full` 16 (no LOD band) around the origin's chunk,
/// in the order the workers pop it, with `priority` set.
fn fresh_order(priority: Option<Footprint>) -> Vec<ChunkCoord> {
    let mut q = QueuePlan::new(Residency {
        r_full: 16,
        r_lod: 16,
        hysteresis: 1,
        clip: None,
    });
    q.set_priority(priority);
    q.update(&[VoxelCoord([0, 0, 0])]);
    let order = q.order();
    assert!(order.iter().all(|&(_, t)| t == Tier::Full));
    order.into_iter().map(|(c, _)| c).collect()
}

/// The positions (1-based) of the last footprint job in a fresh queue, and the first job
/// outside it.
fn footprint_bounds(order: &[ChunkCoord], f: Footprint) -> (usize, usize) {
    let inside: Vec<bool> = order.iter().map(|c| f.contains(c.0)).collect();
    let last = inside.iter().rposition(|&i| i).expect("a footprint job") + 1;
    let first_out = inside.iter().position(|&i| !i).expect("a job outside") + 1;
    (last, first_out)
}

/// ADR-0104: with the footprint `{ half: 2, reach: 4 }` (2 033 chunks) a fresh queue lists its
/// chunks as its first 2 033 full jobs and its 2 034th outside; with none, the last footprint
/// job sits among the d2 = 77 shell: after the 2 801 chunks under it, by the 2 897th. With
/// `{ half: 1, reach: 4 }` (1 191 chunks, the farthest at d2 50): 1 191 first; with none, the
/// last between 1 420 and 1 503 (1 419 under d2 50, 84 at it).
#[test]
fn the_footprint_is_the_queues_first_full_jobs() {
    let none = fresh_order(None);
    for (half, count, after_lo, after_hi) in [(2, 2033, 2802, 2897), (1, 1191, 1420, 1503)] {
        let f = Footprint { half, reach: 4 };
        let n = (-7..=7)
            .flat_map(|x| (-7..=7).flat_map(move |y| (-7..=7).map(move |z| [x, y, z])))
            .filter(|&o| f.contains(o))
            .count();
        assert_eq!(n, count, "{f:?}");
        let with = fresh_order(Some(f));
        assert_eq!(with.len(), none.len());
        let (last, first_out) = footprint_bounds(&with, f);
        assert_eq!((last, first_out), (count, count + 1), "{f:?}");
        let (last, _) = footprint_bounds(&none, f);
        assert!(
            (after_lo..=after_hi).contains(&last),
            "{f:?}: the last footprint job at {last} with none"
        );
    }
}

/// A focus step of +1 in x with the footprint set: every queued full job inside the new
/// footprint sorts before every one outside it, no chunk already resident is queued again, and
/// the shift equals the rebuild (the oracle).
#[test]
fn a_focus_step_keeps_the_footprint_first_and_queues_no_resident_chunk() {
    let f = Footprint { half: 2, reach: 4 };
    let mut q = QueuePlan::new(Residency {
        r_full: 16,
        r_lod: 16,
        hysteresis: 1,
        clip: None,
    });
    q.set_priority(Some(f));
    q.update(&[VoxelCoord([0, 0, 0])]);
    let loaded: HashSet<ChunkCoord> = q.load(1500).into_iter().map(|(c, _)| c).collect();
    assert_eq!(loaded.len(), 1500);
    q.update(&[VoxelCoord([64, 0, 0])]);
    assert_eq!(q.oracle_checks(), 1, "the step was a shift, checked");
    let order = q.order();
    let inside: Vec<bool> = order
        .iter()
        .map(|(c, _)| f.contains([c.0[0] - 1, c.0[1], c.0[2]]))
        .collect();
    let first_out = inside.iter().position(|&i| !i).expect("a job outside");
    assert!(
        inside[first_out..].iter().all(|&i| !i),
        "a footprint job after an outside one"
    );
    // 2 033 in the new footprint, less those already resident.
    let fresh_inside = order[..first_out].len();
    let resident_inside = loaded
        .iter()
        .filter(|c| f.contains([c.0[0] - 1, c.0[1], c.0[2]]))
        .count();
    assert_eq!(fresh_inside, 2033 - resident_inside);
    assert!(order.iter().all(|(c, _)| !loaded.contains(c)));
}

/// With no footprint set the queue is ADR-0003's job for job: (tier, d2, coordinate), from a
/// fresh plan and from one whose footprint was set and then cleared.
#[test]
fn no_footprint_keeps_the_nearest_first_order() {
    let mut expect: Vec<(i64, [i32; 3])> = Vec::new();
    for x in -16..=16 {
        for y in -16..=16 {
            for z in -16..=16i32 {
                let d2 = i64::from(x * x + y * y + z * z);
                if d2 <= 256 {
                    expect.push((d2, [x, y, z]));
                }
            }
        }
    }
    expect.sort_unstable();
    let expect: Vec<ChunkCoord> = expect.into_iter().map(|(_, c)| ChunkCoord(c)).collect();
    assert_eq!(fresh_order(None), expect);
    let mut q = QueuePlan::new(Residency {
        r_full: 16,
        r_lod: 16,
        hysteresis: 1,
        clip: None,
    });
    q.update(&[VoxelCoord([0, 0, 0])]);
    q.set_priority(Some(Footprint { half: 2, reach: 4 }));
    q.set_priority(None);
    let cleared: Vec<ChunkCoord> = q.order().into_iter().map(|(c, _)| c).collect();
    assert_eq!(cleared, expect);
}

/// A live streamer with the footprint set walks one chunk at a time with the oracle on: every
/// shift equals the rebuild, and it settles to the same residency as with none.
#[test]
fn a_streamer_with_a_footprint_walks_to_the_same_residency() {
    let (world_none, mut res_none) = resident(World::new(&test_table()));
    let (world_with, mut res_with) = resident(World::new(&test_table()));
    let mut none = Streamer::new(Arc::new(UniformSource(3)), config(3, 5, 1, 2));
    let mut with = Streamer::new(Arc::new(UniformSource(3)), config(3, 5, 1, 2));
    with.set_priority(Some(Footprint { half: 1, reach: 1 }));
    assert_eq!(with.priority(), Some(Footprint { half: 1, reach: 1 }));
    for s in [&mut none, &mut with] {
        s.set_incremental_oracle(true);
    }
    for x in 0..4 {
        let focus = [VoxelCoord([x * 64, 0, 0])];
        none.update(&focus);
        with.update(&focus);
        none.wait_idle(&mut res_none);
        with.wait_idle(&mut res_with);
    }
    assert_eq!(with.oracle_checks().0, 3);
    assert_eq!(world_with.store().coords(), world_none.store().coords());
}

/// The take order on a fresh queue with the footprint set: the workers number each full job
/// as they take it, so the footprint's 2 033 loads carry ordinals 1 to 2 033 and every load
/// outside it a later one, whatever order the four workers finish them in. The full ball
/// (r_full 9, d2 up to 81) holds the whole footprint (d2 up to 76).
#[test]
fn a_fresh_queues_footprint_loads_are_taken_first() {
    let f = Footprint { half: 2, reach: 4 };
    let (_, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(9, 9, 1, 4));
    s.set_priority(Some(f));
    s.update(&[VoxelCoord([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    let full: Vec<ChunkCoord> = ev
        .loaded
        .iter()
        .filter(|(_, t)| *t == Tier::Full)
        .map(|(c, _)| *c)
        .collect();
    assert_eq!(full.len(), ev.taken.len());
    assert_eq!(full.len() as u64, chunks_in_ball(9));
    let mut all = ev.taken.clone();
    all.sort_unstable();
    assert!(
        all.iter().copied().eq(1..=full.len() as u64),
        "ordinals 1..=n once each"
    );
    let mut inside: Vec<u64> = full
        .iter()
        .zip(&ev.taken)
        .filter(|(c, _)| f.contains(c.0))
        .map(|(_, &t)| t)
        .collect();
    inside.sort_unstable();
    assert!(
        inside.iter().copied().eq(1..=2033),
        "the footprint taken first"
    );
}

/// A source that counts its chunk generations: each brick uniform, of a material drawn by a
/// hash of the chunk and the brick's slot, so every chunk differs and mips build cheaply.
struct Counting(Arc<std::sync::atomic::AtomicU64>);

impl WorldSource for Counting {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        for slot in 0..CHUNK_BRICKS {
            let [x, y, z] = coord.0;
            let h = svet_world::hash::hash3(0x6EE9, [x, y, z ^ ((slot as i32) << 8)]);
            out.set_brick(slot, Brick::Uniform((h % 4) as MaterialId));
        }
    }
}

/// One update's events, each list sorted, by its name.
type StepEvents = BTreeMap<String, Vec<ChunkCoord>>;

/// One focus at chunk 0, then 8 one-chunk steps along +x, `wait_idle` after each update, with
/// `r_full` 2, `r_lod` 4, hysteresis 1 and the keep's cap `keep_cap`. Returns the source's
/// generations, the world's hash and LOD-only chunks after the flight, and each update's
/// events as sets.
fn keep_flight(keep_cap: u64) -> (u64, u64, Vec<ChunkCoord>, Vec<StepEvents>) {
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let source = Counting(calls.clone());
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(source), config(2, 4, 1, 4));
    assert_eq!(s.keep_cap_bytes(), DEFAULT_KEEP_CAP_BYTES);
    s.set_keep_cap_bytes(keep_cap);
    let mut steps = Vec::new();
    for x in 0..=8 {
        s.update(&[at_chunk([x, 0, 0])]);
        let ev = s.wait_idle(&mut res);
        let mut set = BTreeMap::new();
        let sorted = |mut v: Vec<ChunkCoord>| {
            v.sort_unstable();
            v
        };
        for tier in [Tier::Full, Tier::LodOnly] {
            let l = ev
                .loaded
                .iter()
                .filter(|(_, t)| *t == tier)
                .map(|(c, _)| *c);
            set.insert(format!("loaded {tier:?}"), sorted(l.collect()));
        }
        set.insert("demoted".into(), sorted(ev.demoted.clone()));
        set.insert("evicted".into(), sorted(ev.evicted.clone()));
        steps.push(set);
    }
    let n = calls.load(std::sync::atomic::Ordering::Relaxed);
    let st = s.stats();
    assert_eq!(st.generated_chunks, n);
    let promoted = if keep_cap == 0 { 0 } else { 8 * 13 };
    assert_eq!(st.promoted_from_keep, promoted);
    (n, world_hash(&world), world.lod_coords(), steps)
}

/// 257 chunks in the ball of radius 4, then 49 entering it a step: each generated once with
/// the keep on, and the 13 promotions a step generated again with it off (today's count).
#[test]
fn the_keep_generates_each_chunk_of_a_flight_once() {
    assert_eq!(chunks_in_ball(4), 257);
    assert_eq!(chunks_entering(4, [1, 0, 0]), 49);
    assert_eq!(chunks_entering(2, [1, 0, 0]), 13);
    let on = keep_flight(DEFAULT_KEEP_CAP_BYTES);
    let off = keep_flight(0);
    assert_eq!(on.0, 257 + 8 * 49);
    assert_eq!(on.0, 649);
    assert_eq!(off.0, 257 + 8 * 49 + 8 * 13);
    assert_eq!(off.0, 753);
    assert_eq!(on.1, off.1, "the world's hash");
    assert_eq!(on.2, off.2, "the LOD-only chunks");
    assert_eq!(on.3, off.3, "each step's events");
}

/// A keep capped below the ring's 224 LOD-only chunks, polled while one focus loads: after
/// every poll its bytes are within the cap and no chunk it dropped is nearer than one it holds.
#[test]
fn a_capped_keep_drops_the_farthest_chunks_first() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 4, 1, 4));
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    let st = s.stats();
    assert_eq!((st.kept_chunks, st.resident_lod), (224, 224));
    let each = st.kept_bytes / 224;
    assert_eq!(st.kept_bytes, 224 * each, "a uniform chunk's bytes");

    let (world2, mut res2) = resident(World::new(&test_table()));
    drop(world);
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(2, 4, 1, 4));
    let cap = 100 * each + each / 2;
    s.set_keep_cap_bytes(cap);
    s.update(&[at_chunk([0, 0, 0])]);
    let d2 = |c: &ChunkCoord| c.0.iter().map(|v| i64::from(*v).pow(2)).sum::<i64>();
    settle(&mut s, &mut res2, chunks_in_ball(5), |s, world| {
        let st = s.stats();
        assert!(st.kept_bytes <= cap, "{} over {cap}", st.kept_bytes);
        let kept = s.kept();
        assert_eq!(kept.len(), st.kept_chunks);
        let left: Vec<ChunkCoord> = world
            .lod_coords()
            .into_iter()
            .filter(|c| kept.binary_search(c).is_err())
            .collect();
        let far = kept.iter().map(d2).max().unwrap_or(0);
        let near = left.iter().map(d2).min().unwrap_or(i64::MAX);
        assert!(far <= near, "kept to d2 {far}, dropped from d2 {near}");
    });
    assert_eq!(s.stats().kept_chunks, 100);
    assert_eq!(world2.lod_coords().len(), 224);
}

/// After a flight out and back, the keep holds only LOD-only resident chunks, none of them
/// persisted: the carved full chunk demotes to persistence and is not kept.
#[test]
fn the_keep_holds_only_lod_only_chunks_without_a_persisted_copy() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(1, 3, 0, 4));
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    let op = EditOp::sphere(center_of_voxel([32, 32, 32]), 4 * FIXED_ONE, Mode::Carve);
    writer.apply(&op).unwrap();
    let carved = ChunkCoord([0, 0, 0]);
    let mut persisted_lod = 0;
    let path: Vec<i32> = (1..=6).chain((0..6).rev()).collect();
    for x in path {
        s.update(&[at_chunk([x, 0, 0])]);
        s.wait_idle(&mut res);
        let kept = s.kept();
        assert!(!kept.is_empty());
        assert_eq!(kept.len(), s.stats().kept_chunks);
        for c in &kept {
            assert_eq!(s.tier(*c), Some(Tier::LodOnly), "{c:?} at x {x}");
            assert!(!s.is_persisted(*c), "{c:?} at x {x}");
        }
        let lod = world.lod_coords();
        assert!(kept.iter().all(|c| lod.binary_search(c).is_ok()));
        if s.tier(carved) == Some(Tier::LodOnly) {
            assert!(s.is_persisted(carved));
            assert!(kept.binary_search(&carved).is_err());
            persisted_lod += 1;
        }
    }
    // Demoted on the way out, then loaded LOD-only from persistence on the way back.
    assert!(persisted_lod >= 4, "{persisted_lod}");
}

/// Plan 0084 Phase 1: a pending stamp carrying `StampPolicy::IntoAir` and a rotated `region`
/// applies identically when the unloaded chunk streams in as when stamped after residency.
#[test]
fn pending_stamp_preserves_policy_and_region_on_stream_in() {
    let prefab = Arc::new(Prefab::from_fn([12, 10, 14], |[x, y, z]| {
        if x == 0 || y == 0 || z == 0 || z == 13 {
            Some(4)
        } else {
            Some(2)
        }
    }));
    let origin = VoxelCoord([10, 10, 4]);
    let rot = Rot::Z90;
    let region = Some(([0, 0, 2], [9, 11, 7]));
    // Terrain: z < 8 is rock (3), z >= 8 is AIR.
    let src = Arc::new(FnSource(|[_, _, z]: [i32; 3]| if z < 8 { 3 } else { AIR }));

    // Path A: stamp before chunk [0, 0, 0] streams in.
    let (mut w_a, mut res_a) = resident_writer(World::new(&test_table()));
    let world_a = Arc::clone(w_a.world());
    let r = w_a
        .stamp_with(&prefab, origin, rot, StampPolicy::IntoAir, region)
        .unwrap();
    assert!(r.touched.is_empty());
    assert_eq!(world_a.store().pending_placements(), 1);
    let mut s_a = Streamer::new(Arc::clone(&src), config(1, 1, 0, 2));
    s_a.update(&[VoxelCoord([0, 0, 0])]);
    s_a.wait_idle(&mut res_a);
    assert_eq!(world_a.store().pending_placements(), 0);
    assert_eq!(world_a.store().placement_writes(), 1);

    // Path B: stream chunk [0, 0, 0] in first, then apply the exact same stamp.
    let (mut w_b, mut res_b) = resident_writer(World::new(&test_table()));
    let world_b = Arc::clone(w_b.world());
    let mut s_b = Streamer::new(src, config(1, 1, 0, 2));
    s_b.update(&[VoxelCoord([0, 0, 0])]);
    s_b.wait_idle(&mut res_b);
    w_b.stamp_with(&prefab, origin, rot, StampPolicy::IntoAir, region)
        .unwrap();

    assert_eq!(world_a.voxel_hash(), world_b.voxel_hash());
    // Rock below z=8 preserved (`IntoAir`), air at z=8..=11 written, outside region untouched.
    assert_eq!(world_a.material_at([10, 10, 6]), Some(3));
    assert_eq!(world_a.material_at([10, 10, 8]), Some(4));
    assert_eq!(world_a.material_at([10, 10, 12]), Some(AIR));
}

/// Plan 0204 Phase 1 (ADR-0143): sweeping focus 120 steps at 30 chunks/step (`96 m/s` at 5 cm)
/// scales `Streamer::poll` eviction batches to keep pace with departures so resident chunks
/// stay bounded by `chunks_in_ball(r_lod + h)`, `deferred_removals` drains cleanly, and a
/// change-feed reader pulling up to `2048` entries per step observes `removals_lost == 0`.
#[test]
fn a_120_step_30_chunk_sweep_scales_evictions_with_zero_removals_lost() {
    use svet_world::layout::ChangeCursor;
    let (world, mut res) = resident(World::new(&test_table()));
    let (r_full, r_lod, h) = (2, 5, 1);
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(r_full, r_lod, h, 4));
    s.set_lockstep(true);
    let cap = chunks_in_ball(r_lod + h);
    let mut cursor = ChangeCursor::new();
    let mut removals_lost = 0u64;
    let mut max_evicted_in_poll = 0usize;
    let mut total_evicted = 0usize;

    // Seed initial residency at x = 0.
    s.update(&[at_chunk([0, 0, 0])]);
    let _ = s.poll(&mut res);
    let _ = world.changes(&mut cursor, 2048);
    assert!(s.stats().resident_full + s.stats().resident_lod > EVICT_PER_POLL);

    for step in 1..=120i32 {
        s.update(&[at_chunk([step * 30, 0, 0])]);
        let ev = s.poll(&mut res);
        max_evicted_in_poll = max_evicted_in_poll.max(ev.evicted.len());
        total_evicted += ev.evicted.len();
        let ch = world.changes(&mut cursor, 2048);
        if ch.removals_lost {
            removals_lost += 1;
        }
        // After pace boost kicks in on step 2, every poll clears all departing chunks at once.
        if step >= 2 {
            assert_eq!(
                s.deferred_removals(),
                0,
                "step {step}: pace-matched eviction keeps deferred_removals == 0"
            );
            let resident = (world.store().len() + world.lod_coords().len()) as u64;
            assert!(
                resident <= cap,
                "step {step}: resident {resident} exceeds ball cap {cap}"
            );
        }
    }
    assert_eq!(removals_lost, 0, "zero FeedCaps::gone overflows");
    assert!(
        max_evicted_in_poll > EVICT_PER_POLL,
        "eviction batch scaled past base cap ({max_evicted_in_poll} <= {EVICT_PER_POLL})"
    );
    assert!(total_evicted > 120 * EVICT_PER_POLL);
}

/// Plan 0204 Phase 2 (ADR-0143): advancing atomic `SharedFocus` past `4,096` queued load jobs
/// skips `100%` of popped out-of-ball unedited jobs (`0` `source.chunk` calls and `0`
/// `ChunkPrep::prepare` calls) while dirty/edited chunks still persist through RAM/spill and
/// restore bit-identically when the focus returns.
#[test]
fn shared_focus_skips_4096_popped_stale_jobs_and_persists_dirty_chunks() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use svet_world::persist::{PersistConfig, SpillIo};
    use svet_world::stream::{ChunkPrep, Prepared};

    struct CountingSource {
        calls: AtomicUsize,
    }
    impl WorldSource for CountingSource {
        fn chunk(&self, _coord: ChunkCoord, out: &mut Chunk) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            *out = Chunk::uniform(3);
        }
    }

    struct CountingPrep {
        calls: AtomicUsize,
    }
    impl ChunkPrep for CountingPrep {
        fn prepare(&self, _coord: ChunkCoord, _chunk: &Chunk) -> Prepared {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Prepared(Arc::new(()))
        }
    }

    #[derive(Default)]
    struct MemSpill(std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Vec<u8>>>);
    impl SpillIo for MemSpill {
        fn write(
            &self,
            path: &std::path::Path,
            bytes: &[u8],
        ) -> Result<(), svet_world::persist::SpillError> {
            self.0
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), bytes.to_vec());
            Ok(())
        }
        fn read(&self, path: &std::path::Path) -> Result<Vec<u8>, svet_world::persist::SpillError> {
            self.0
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or(svet_world::persist::SpillError::Io)
        }
        fn remove(&self, path: &std::path::Path) {
            self.0.lock().unwrap().remove(path);
        }
    }

    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let src = Arc::new(CountingSource {
        calls: AtomicUsize::new(0),
    });
    let prep = Arc::new(CountingPrep {
        calls: AtomicUsize::new(0),
    });
    let spill = Arc::new(MemSpill::default());
    let mut cfg = config(0, 0, 0, 4);
    cfg.persist = PersistConfig {
        ram_cap_bytes: 0,
        spill_dir: Some(std::path::PathBuf::from("mem-spill")),
        world_key: 0x0204_0002,
    };
    let mut s = Streamer::new(Arc::clone(&src), cfg);
    s.set_prep(Some(Arc::clone(&prep) as Arc<dyn ChunkPrep>));
    s.set_spill_io(Arc::clone(&spill) as Arc<dyn SpillIo>);
    s.set_lockstep(true);

    // 1. Settle and edit chunk [0, 0, 0].
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    writer
        .apply(&EditOp::box_(
            center_of_voxel([4, 4, 4]),
            center_of_voxel([12, 12, 12]),
            Mode::Carve,
        ))
        .expect("edit chunk [0, 0, 0]");
    assert_eq!(world.material_at([8, 8, 8]), Some(AIR));

    // 2. Move focus to [100, 0, 0] with r_full = 10 (`chunks_in_ball(10) = 4,169 > 4,096`),
    // keeping workers paused under lockstep so all 4,169 jobs remain queued while we evict and
    // spill the edited chunk [0, 0, 0].
    s.set_radii(10, 10);
    s.update(&[at_chunk([100, 0, 0])]);
    let queued = s.stats().queued;
    assert!(
        queued > 4096,
        "expected > 4,096 queued jobs at r_full = 10, got {queued}"
    );
    // Reset source & prep counters right before advancing SharedFocus past all 4,169 queued jobs.
    src.calls.store(0, Ordering::Relaxed);
    prep.calls.store(0, Ordering::Relaxed);
    s.advance_shared_focus_for_test(at_chunk([500, 0, 0]));

    // Release workers under lockstep: every single one of the 4,169 queued jobs is popped by
    // workers and skipped before `source.chunk` / `ChunkPrep::prepare`, while the edited chunk
    // [0, 0, 0] is still evicted and spilled to persistence.
    let ev = s.wait_idle(&mut res);
    assert!(ev.errors.is_empty(), "spill errors: {:?}", ev.errors);
    assert_eq!(
        src.calls.load(Ordering::Relaxed),
        0,
        "100% of {queued} popped out-of-ball unedited jobs must skip source.chunk"
    );
    assert_eq!(
        prep.calls.load(Ordering::Relaxed),
        0,
        "100% of {queued} popped out-of-ball unedited jobs must skip ChunkPrep::prepare"
    );
    assert_eq!(
        s.stats().spilled_chunks,
        1,
        "dirty edited chunk [0, 0, 0] must still spill to persistence"
    );

    // 3. Return focus to [0, 0, 0] at r_full = 0 and verify the edited chunk restores intact.
    s.set_radii(0, 0);
    s.update(&[at_chunk([0, 0, 0])]);
    let ev_back = s.wait_idle(&mut res);
    assert!(ev_back.errors.is_empty());
    assert_eq!(
        world.material_at([8, 8, 8]),
        Some(AIR),
        "edited voxel restored bit-identically from spill"
    );
    assert_eq!(
        src.calls.load(Ordering::Relaxed),
        0,
        "restored from spill without regenerating from source"
    );
}
