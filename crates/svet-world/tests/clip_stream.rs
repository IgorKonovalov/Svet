//! The far field's clip levels on the streamer (ADR-0028): each level holds its ball of clip
//! chunks around the focus, steps incrementally, orders its jobs after the near ones (ring
//! before fallback), generates the same cells at any worker count, and stays empty for a
//! source with no coarse path.

mod support;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{
    ClipChunk, ClipCoord, ClipFill, ClipResidency, MipRule, PlaneBoxSource, downsample_clip,
};
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;
use svet_world::stream::{Tier, chunks_entering, chunks_in_ball};

use support::*;
use svet_world::hash::Fnv1a;
use svet_world::*;

const BEDROCK: MaterialId = 1;

/// Seeded integer hills with an exact coarse path: below `z = 0` bedrock; over each full
/// chunk's 64 x 64 footprint (a tile) a column of one material (2 or 3) up to a height that is
/// a multiple of 8 in `[8, 120]`; air above. Every level-1 to level-3 cell lies inside one tile
/// and wholly under or over its height and the plane, so its cell under either half rule is
/// the material of its voxels, which the coarse path writes directly.
#[derive(Clone, Copy)]
struct Hills {
    seed: u64,
}

impl Hills {
    /// The tile's height and material.
    fn tile(&self, tx: i32, ty: i32) -> (i32, MaterialId) {
        let mut h = Fnv1a::default();
        h.write(&self.seed.to_le_bytes());
        h.write(&tx.to_le_bytes());
        h.write(&ty.to_le_bytes());
        let v = h.finish();
        (8 + 8 * (v % 15) as i32, 2 + ((v >> 8) % 2) as MaterialId)
    }

    fn material(&self, v: [i32; 3]) -> MaterialId {
        let (h, m) = self.tile(v[0] >> 6, v[1] >> 6);
        if v[2] < 0 {
            BEDROCK
        } else if v[2] < h {
            m
        } else {
            AIR
        }
    }

    /// The brick whose cells are `e` voxels on an edge and whose minimum voxel is `lo`, all in
    /// tile `(tx, ty)`.
    fn brick(&self, lo: [i32; 3], e: i32) -> Brick {
        let (h, m) = self.tile(lo[0] >> 6, lo[1] >> 6);
        let top = lo[2] + 8 * e;
        if top <= 0 {
            Brick::Uniform(BEDROCK)
        } else if lo[2] >= 0 && top <= h {
            Brick::Uniform(m)
        } else if lo[2] >= h {
            Brick::Uniform(AIR)
        } else {
            Brick::from_fn(|l| self.material([lo[0], lo[1], lo[2] + l[2] * e]))
        }
    }
}

impl WorldSource for Hills {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            out.set_brick(slot, self.brick([0, 1, 2].map(|k| base[k] + b[k] * 8), 1));
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let lo = at.min_voxel();
        if lo[2] >= 128 {
            return ClipFill::Uniform(AIR);
        }
        if lo[2] + at.span() <= 0 {
            return ClipFill::Uniform(BEDROCK);
        }
        let e = at.cell_edge();
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let v = [0, 1, 2].map(|k| lo[k] as i32 + b[k] * 8 * e);
            out.set_brick(slot, self.brick(v, e));
        }
        ClipFill::Cells
    }
}

/// What a source was asked for, in call order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Chunk(ChunkCoord),
    Clip(ClipCoord),
}

/// `S`, recording its calls.
struct Recording<S> {
    inner: S,
    calls: Mutex<Vec<Call>>,
}

impl<S: WorldSource> WorldSource for Recording<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.calls.lock().unwrap().push(Call::Chunk(coord));
        self.inner.chunk(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.calls.lock().unwrap().push(Call::Clip(at));
        self.inner.coarse_chunk(at, rule, out)
    }
}

fn clip(levels: u8, r_clip: i32) -> ClipResidency {
    ClipResidency {
        levels,
        r_clip,
        hysteresis: 1,
        rule: MipRule::Half,
    }
}

fn config(r_full: i32, clip: Option<ClipResidency>, workers: usize) -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full,
            r_lod: r_full,
            hysteresis: 1,
            clip,
        },
        workers,
        persist: PersistConfig::default(),
    }
}

/// The level-`level` chunk of the focus voxel `v`.
fn focus_of(v: [i32; 3], level: u8) -> ChunkCoord {
    ChunkCoord(v.map(|c| c >> (6 + level)))
}

/// The resident clip chunks of `level`.
fn level_set(world: &World, level: u8) -> BTreeSet<ChunkCoord> {
    world
        .clip_coords()
        .into_iter()
        .filter(|at| at.level == level)
        .map(|at| at.chunk)
        .collect()
}

fn count(at: &[ClipCoord], level: u8) -> usize {
    at.iter().filter(|a| a.level == level).count()
}

/// Every cell of the resident clip chunk `at` equals `reference`'s.
fn assert_cells(world: &World, at: ClipCoord, reference: &ClipChunk) {
    let got = world.clip(at).expect("resident");
    for z in 0..64 {
        for y in 0..64 {
            for x in 0..64 {
                assert_eq!(
                    got.cell([x, y, z]),
                    reference.cell([x, y, z]),
                    "{at:?} [{x}, {y}, {z}]"
                );
            }
        }
    }
}

/// Plan 0033 Phase 3, bar 1: levels 1 to 3 at `r_clip` 6 and `h` 1 hold `chunks_in_ball(6)` =
/// 925 clip chunks each once settled; a one-chunk step of the focus at level 1 in +x queues
/// the 113 clip chunks of its entering disc at level 1 alone, until the focus crosses a
/// level-2 and then a level-3 boundary; evictions are exactly the residents past `(r_clip +
/// h)^2`. Under the plane-and-uniform sources and the hills, with the incremental queue and
/// sweep checked against a rebuild at every step.
#[test]
fn a_settled_level_holds_its_ball() {
    assert_eq!(chunks_in_ball(6), 925);
    assert_eq!(chunks_entering(6, [1, 0, 0]), 113);
    settle_and_step("uniform", Arc::new(UniformSource(3)), None);
    let plane = PlaneBoxSource::new(BEDROCK).with_box([0, 0, 0], [300, 40, 90], 2);
    settle_and_step("plane", Arc::new(plane), None);
    let hills = Hills { seed: 7 };
    settle_and_step("hills", Arc::new(hills), Some(&hills));
}

/// Bar 1 on one source; `hills` also checks a cells clip chunk per level against the exact
/// reduction.
fn settle_and_step<S: WorldSource + Send + Sync + 'static>(
    name: &str,
    source: Arc<S>,
    hills: Option<&Hills>,
) {
    {
        let (world, mut res) = resident(World::new(&test_table()));
        let mut s = Streamer::new(source.clone(), config(1, Some(clip(3, 6)), 4));
        s.set_incremental_oracle(true);
        let mut at = [64, 32, 32];
        s.update(&[VoxelCoord(at)]);
        let ev = s.wait_idle(&mut res);
        let st = s.stats();
        assert_eq!(st.resident_clip, [925; 3], "{name}");
        assert_eq!(ev.clip_loaded.len(), 3 * 925, "{name}");
        assert!(ev.clip_latency_ticks.iter().all(|&t| t == 0), "{name}");
        assert!(!st.far_field_unsupported, "{name}");
        assert_eq!((st.queued_clip, st.clip_in_flight), (0, 0), "{name}");
        for level in 1..=3 {
            let f = focus_of(at, level);
            let set = level_set(&world, level);
            assert_eq!(set.len(), 925, "{name} level {level}");
            assert!(
                set.iter().all(|c| c.distance2(f) <= 36),
                "{name} level {level}"
            );
        }

        // x 64 -> 192 -> 320 -> 448 -> 576: one level-1 chunk a step; level 2 crosses at 256
        // and 512, level 3 at 512.
        for (step, expect) in [[113, 0, 0], [113, 113, 0], [113, 0, 0], [113, 113, 113]]
            .into_iter()
            .enumerate()
        {
            let before: Vec<BTreeSet<ChunkCoord>> = (1..=3).map(|l| level_set(&world, l)).collect();
            at[0] += 128;
            s.update(&[VoxelCoord(at)]);
            let ev = s.wait_idle(&mut res);
            for level in 1..=3u8 {
                let i = usize::from(level - 1);
                let f = focus_of(at, level);
                let what = format!("{name} step {step} level {level}");
                let loaded: BTreeSet<ChunkCoord> = ev
                    .clip_loaded
                    .iter()
                    .filter(|a| a.level == level)
                    .map(|a| a.chunk)
                    .collect();
                assert_eq!(count(&ev.clip_loaded, level), expect[i], "{what}");
                assert_eq!(loaded.len(), expect[i], "{what}");
                assert!(
                    loaded
                        .iter()
                        .all(|c| c.distance2(f) <= 36 && !before[i].contains(c))
                );
                let evicted: BTreeSet<ChunkCoord> = ev
                    .clip_evicted
                    .iter()
                    .filter(|a| a.level == level)
                    .map(|a| a.chunk)
                    .collect();
                let past: BTreeSet<ChunkCoord> = before[i]
                    .iter()
                    .copied()
                    .filter(|c| c.distance2(f) > 49)
                    .collect();
                assert_eq!(evicted, past, "{what}");
                let now = level_set(&world, level);
                assert!(now.iter().all(|c| c.distance2(f) <= 49), "{what}");
                let ball = (-6..=6)
                    .flat_map(|x| (-6..=6).flat_map(move |y| (-6..=6).map(move |z| [x, y, z])))
                    .filter(|o: &[i32; 3]| o.iter().map(|v| v * v).sum::<i32>() <= 36)
                    .map(|o| ChunkCoord([0, 1, 2].map(|k| f.0[k] + o[k])));
                assert!(ball.into_iter().all(|c| now.contains(&c)), "{what}");
            }
            assert_eq!(
                ev.clip_latency_ticks.len(),
                ev.clip_loaded.len(),
                "{name} step {step}"
            );
        }
        let (queue, sweep) = s.clip_oracle_checks();
        assert!(
            queue >= 7 && sweep >= 7,
            "{name}: {queue} queue, {sweep} sweep checks"
        );

        // The hills' coarse path is the exact reduction of its full detail.
        if let Some(hills) = hills {
            for level in 1..=3u8 {
                let at = world
                    .clip_coords()
                    .into_iter()
                    .find(|a| {
                        a.level == level
                            && a.chunk.0[2] == 0
                            && matches!(*world.clip(*a).unwrap(), ClipChunk::Cells(_))
                    })
                    .expect("a cells clip chunk");
                let mut out = Chunk::default();
                downsample_clip(at, MipRule::Half, hills, &mut out);
                assert_cells(&world, at, &ClipChunk::Cells(Box::new(out)));
            }
        }
    }
}

/// Plan 0033 Phase 3, bar 2: the default radius's ball and its keep ball, and the clip chunks
/// a one-chunk step brings in at `r_clip` 22, counted without generation.
#[test]
fn the_default_ball_and_step_counts() {
    assert_eq!(ClipResidency::default().r_clip, 22);
    assert_eq!(chunks_in_ball(22), 44_473);
    assert_eq!(chunks_in_ball(23), 50_883);
    assert_eq!(chunks_entering(22, [1, 0, 0]), 1517);
}

/// The squared distance in voxels from `p` to the centre of `at`, and to its farthest corner.
fn distances(at: ClipCoord, p: [i64; 3]) -> (i64, i64) {
    let (lo, span) = (at.min_voxel(), at.span());
    let (mut d2, mut far2) = (0, 0);
    for k in 0..3 {
        let c = lo[k] + span / 2 - p[k];
        d2 += c * c;
        far2 += (lo[k] - p[k]).pow(2).max((lo[k] + span - p[k]).pow(2));
    }
    (d2, far2)
}

/// Plan 0033 Phase 3, bar 3: on one worker every full load runs before every coarse call,
/// every ring clip chunk (reaching past its finer level's switch distance) before every
/// fallback one, each nearer first; with `r_lod` equal to `r_full` no chunk is ever
/// LOD-only, nor after `set_radii(r_full - 1, r_full - 1)`, which leaves the clip levels
/// alone.
#[test]
fn jobs_order_full_then_ring_then_fallback() {
    let source = Arc::new(Recording {
        inner: Hills { seed: 3 },
        calls: Mutex::new(Vec::new()),
    });
    let (_, mut res) = resident(World::new(&test_table()));
    let (r_full, r_clip) = (5, 5);
    let mut s = Streamer::new(source.clone(), config(r_full, Some(clip(3, r_clip)), 1));
    let at = [32, 32, 32];
    s.update(&[VoxelCoord(at)]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.loaded.iter().all(|&(_, t)| t == Tier::Full));
    let calls = source.calls.lock().unwrap().clone();
    let first_clip = calls
        .iter()
        .position(|c| matches!(c, Call::Clip(_)))
        .expect("a coarse call");
    assert_eq!(first_clip as u64, chunks_in_ball(r_full));
    assert!(
        calls[first_clip..]
            .iter()
            .all(|c| matches!(c, Call::Clip(_)))
    );

    // s_1 = (5 - 2) x 64; s_k = (5 - 2) x 64 x 2^(k - 1) for k = 2, 3.
    let switch = |level: u8| -> i64 {
        let finer = if level == 1 { r_full } else { r_clip };
        (i64::from(finer - 2) * 64) << (level - 1)
    };
    let p = at.map(i64::from);
    let keyed: Vec<(bool, i64)> = calls[first_clip..]
        .iter()
        .map(|c| {
            let Call::Clip(a) = *c else { unreachable!() };
            let (d2, far2) = distances(a, p);
            (far2 <= switch(a.level).pow(2), d2)
        })
        .collect();
    let rings = keyed.iter().filter(|k| !k.0).count();
    assert!(
        rings > 0 && rings < keyed.len(),
        "{rings} ring of {}",
        keyed.len()
    );
    assert!(keyed[..rings].iter().all(|k| !k.0), "every ring job first");
    assert!(
        keyed
            .windows(2)
            .all(|w| w[0].0 != w[1].0 || w[0].1 <= w[1].1),
        "nearer first"
    );
    assert_eq!(keyed.len() as u64, 3 * chunks_in_ball(r_clip));

    let resident = s.stats().resident_clip;
    source.calls.lock().unwrap().clear();
    s.set_radii(r_full - 1, r_full - 1);
    let ev = s.wait_idle(&mut res);
    assert!(ev.loaded.iter().all(|&(_, t)| t == Tier::Full));
    assert!(ev.demoted.is_empty() && ev.clip_loaded.is_empty() && ev.clip_evicted.is_empty());
    assert_eq!(s.stats().resident_lod, 0);
    assert_eq!(s.stats().resident_clip, resident);
    assert!(source.calls.lock().unwrap().is_empty());
    for x in 1..=4 {
        s.update(&[VoxelCoord([32 + 64 * x, 32, 32])]);
        let ev = s.wait_idle(&mut res);
        assert!(ev.loaded.iter().all(|&(_, t)| t == Tier::Full));
        assert!(ev.demoted.is_empty());
        assert_eq!(s.stats().resident_lod, 0);
    }
}

/// FNV-1a over every resident clip chunk, ascending: the level byte, the coordinate as three
/// little-endian `i32`, then its 64³ cells in brick-slot order, voxels x-fastest, as runs of
/// (material as little-endian `u16`, length as little-endian `u32`), so a representation
/// (a uniform clip chunk, a uniform brick) never moves the hash.
fn clip_hash(world: &World) -> u64 {
    let mut h = Fnv1a::default();
    for at in world.clip_coords() {
        h.write(&[at.level]);
        for v in at.chunk.0 {
            h.write(&v.to_le_bytes());
        }
        let mut run: Option<(MaterialId, u32)> = None;
        let mut push = |m: MaterialId, n: u32, h: &mut Fnv1a| match &mut run {
            Some((rm, rn)) if *rm == m => *rn += n,
            _ => {
                if let Some((rm, rn)) = run {
                    h.write(&rm.to_le_bytes());
                    h.write(&rn.to_le_bytes());
                }
                run = Some((m, n));
            }
        };
        match &*world.clip(at).unwrap() {
            ClipChunk::Uniform(m) => push(*m, 64 * 64 * 64, &mut h),
            ClipChunk::Cells(chunk) => {
                for b in chunk.bricks() {
                    match b {
                        Brick::Uniform(m) => push(*m, 512, &mut h),
                        _ => {
                            for i in 0..512 {
                                push(b.get(i), 1, &mut h);
                            }
                        }
                    }
                }
            }
        }
        if let Some((rm, rn)) = run {
            h.write(&rm.to_le_bytes());
            h.write(&rn.to_le_bytes());
        }
    }
    h.finish()
}

/// Plan 0033 Phase 3, bar 4: the hills' clip chunks after `wait_idle` hash the same at 1 and
/// 7 workers, and the hash is pinned (blessed on Linux).
#[test]
fn the_hills_clip_hash_is_the_same_at_1_and_7_workers() {
    let hashes: Vec<u64> = [1, 7]
        .into_iter()
        .map(|workers| {
            let (world, mut res) = resident(World::new(&test_table()));
            let mut s = Streamer::new(
                Arc::new(Hills { seed: 11 }),
                config(1, Some(clip(3, 6)), workers),
            );
            s.update(&[VoxelCoord([-100, 200, 40])]);
            s.wait_idle(&mut res);
            assert_eq!(s.stats().resident_clip, [925; 3]);
            clip_hash(&world)
        })
        .collect();
    assert_eq!(hashes[0], hashes[1]);
    assert_eq!(
        hashes[0], 0xda0d_36fc_ed15_0277,
        "pinned hash {:#018x}",
        hashes[0]
    );
}

/// Plan 0033 Phase 3, bar 5: a source answering `Unsupported` leaves every clip level empty
/// and says so in one `StreamStats` flag; the near tier streams as before.
#[test]
fn an_unsupported_source_has_no_far_field() {
    let (world, mut res) = resident(World::new(&test_table()));
    let source = Arc::new(FnSource(|v: [i32; 3]| if v[2] < 0 { BEDROCK } else { AIR }));
    let mut s = Streamer::new(source, config(1, Some(clip(3, 3)), 2));
    s.update(&[VoxelCoord([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    s.update(&[VoxelCoord([64, 0, 0])]);
    let ev2 = s.wait_idle(&mut res);
    let st = s.stats();
    assert!(st.far_field_unsupported);
    assert_eq!(st.resident_clip, [0; 3]);
    assert_eq!((st.queued_clip, st.clip_in_flight), (0, 0));
    assert!(world.clip_coords().is_empty());
    assert!(ev2.clip_loaded.is_empty());
    assert!(ev.clip_loaded.is_empty() && ev.clip_evicted.is_empty());
    assert_eq!(ev.loaded.len() as u64, chunks_in_ball(1));
}

/// A hook whose clip result is the clip chunk itself, `Cells` only; its full chunks' result is
/// nothing the test reads.
struct ClipCopy;

impl svet_world::stream::ChunkPrep for ClipCopy {
    fn prepare(&self, _: ChunkCoord, _: &Chunk) -> svet_world::stream::Prepared {
        svet_world::stream::Prepared(Arc::new(()))
    }

    fn prepare_clip(
        &self,
        at: ClipCoord,
        chunk: &ClipChunk,
    ) -> Option<svet_world::stream::Prepared> {
        matches!(chunk, ClipChunk::Cells(_))
            .then(|| svet_world::stream::Prepared(Arc::new((at, chunk.clone()))))
    }
}

/// Plan 0033 brief 4a: the workers run the hook's `prepare_clip` on each clip chunk they
/// generate. On the hills settled at three levels, `clip_prepared` names every `Cells` clip
/// chunk of `clip_loaded` once, in its order, and no uniform one; each result is of its own
/// coordinate and equals the chunk the world holds.
#[test]
fn the_workers_prepare_each_cells_clip_chunk() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(Hills { seed: 3 }), config(2, Some(clip(3, 3)), 4));
    s.set_prep(Some(Arc::new(ClipCopy)));
    s.update(&[VoxelCoord([32, 32, 32])]);
    let ev = s.wait_idle(&mut res);
    let cells: Vec<ClipCoord> = ev
        .clip_loaded
        .iter()
        .copied()
        .filter(|&at| matches!(*world.clip(at).expect("loaded"), ClipChunk::Cells(_)))
        .collect();
    let named: Vec<ClipCoord> = ev.clip_prepared.iter().map(|(at, _)| *at).collect();
    assert!(!cells.is_empty() && cells.len() < ev.clip_loaded.len());
    assert_eq!(named, cells);
    for (at, p) in &ev.clip_prepared {
        let (got, chunk) =
            p.0.downcast_ref::<(ClipCoord, ClipChunk)>()
                .expect("the hook's result");
        assert_eq!(got, at);
        assert_eq!(chunk, &*world.clip(*at).expect("resident"));
    }
    println!(
        "{} clip chunks loaded, {} prepared",
        ev.clip_loaded.len(),
        named.len()
    );
}
