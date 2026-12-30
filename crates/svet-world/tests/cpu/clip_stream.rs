//! The far field's clip levels on the streamer (ADR-0028): each level holds its ball of clip
//! chunks around the focus, steps incrementally, orders its jobs among the near ones
//! (ADR-0116: the coarsest level first, in view first), generates the same cells at any
//! worker count and under any view, and stays empty for a source with no coarse path.

use crate::support;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{
    ClipChunk, ClipCoord, ClipFill, ClipResidency, MipRule, PlaneBoxSource, downsample_clip,
};
use svet_world::persist::PersistConfig;
use svet_world::stream::{Footprint, Residency, StreamView};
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
        r_clip_inner: None,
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
        assert_eq!(st.resident_clip, [925, 925, 925, 0, 0], "{name}");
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

/// Plan 0033 Phase 3, bar 3, in ADR-0116's order: on one worker every full load runs before
/// every coarse call (no footprint is set), the coarse calls run the coarsest level first,
/// in a finer level every ring clip chunk (reaching past its finer level's switch distance)
/// before every fallback one, each nearer first, and the coarsest level nearer first with no
/// fallback term; with `r_lod` equal to `r_full` no chunk is ever LOD-only, nor after
/// `set_radii(r_full - 1, r_full - 1)`, which leaves the clip levels alone.
#[test]
fn jobs_order_full_then_coarsest_then_ring_then_fallback() {
    let source = Arc::new(Recording {
        inner: Hills { seed: 3 },
        calls: Mutex::new(Vec::new()),
    });
    let (_, mut res) = resident(World::new(&test_table()));
    let (r_full, r_clip) = (5, 6);
    let mut s = Streamer::new(source.clone(), config(r_full, Some(clip(3, r_clip)), 1));
    // The focus chunk's centre is 32 voxels off its level 1 and level 3 chunks' and 96 off
    // its level 2 chunk's, so each lies wholly inside its level's switch distance.
    let at = [224, 224, 224];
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

    // s_1 = (5 - 2) x 64; s_k = (6 - 2) x 64 x 2^(k - 1) for k = 2, 3.
    let p = at.map(i64::from);
    let keyed: Vec<(u8, bool, i64)> = calls[first_clip..]
        .iter()
        .map(|c| {
            let Call::Clip(a) = *c else { unreachable!() };
            let (d2, far2) = distances(a, p);
            (a.level, far2 <= switch(a.level, r_full, r_clip).pow(2), d2)
        })
        .collect();
    assert_eq!(keyed.len() as u64, 3 * chunks_in_ball(r_clip));
    let ball = chunks_in_ball(r_clip) as usize;
    for (i, level) in [3u8, 2, 1].into_iter().enumerate() {
        let part = &keyed[i * ball..(i + 1) * ball];
        assert!(part.iter().all(|k| k.0 == level), "level {level} in turn");
        let inside = part.iter().filter(|k| k.1).count();
        assert!(
            inside > 0 && inside < ball,
            "level {level}: {inside} inside"
        );
        if level == 3 {
            assert!(
                part[0].1,
                "the coarsest level's nearest is inside its switch"
            );
            assert!(part.windows(2).all(|w| w[0].2 <= w[1].2), "nearer first");
            continue;
        }
        let rings = ball - inside;
        assert!(part[..rings].iter().all(|k| !k.1), "every ring job first");
        assert!(
            part.windows(2)
                .all(|w| w[0].1 != w[1].1 || w[0].2 <= w[1].2),
            "level {level}: nearer first"
        );
    }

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
        s.update(&[VoxelCoord([at[0] + 64 * x, at[1], at[2]])]);
        let ev = s.wait_idle(&mut res);
        assert!(ev.loaded.iter().all(|&(_, t)| t == Tier::Full));
        assert!(ev.demoted.is_empty());
        assert_eq!(s.stats().resident_lod, 0);
    }
}

/// Where `level` takes over from its finer level, voxels: `(r - 2) x 64 x 2^(level - 1)`
/// with `r` the finer level's radius.
fn switch(level: u8, r_full: i32, r_clip: i32) -> i64 {
    let finer = if level == 1 { r_full } else { r_clip };
    (i64::from(finer - 2) * 64) << (level - 1)
}

/// The view along `yaw` and `pitch` (degrees) with a cone of half angle `half` degrees.
fn view(yaw: f64, pitch: f64, half: f64) -> StreamView {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    let q = |v: f64| (v * 16384.0).round() as i32;
    StreamView::new(
        [q(p.cos() * y.cos()), q(p.cos() * y.sin()), q(p.sin())],
        q(half.to_radians().cos()),
    )
}

/// The radii the order tests stream: full 4, LOD-only to 5, three clip levels of radius 5.
const ORDER_R: (i32, i32, i32) = (4, 5, 5);

/// A streamer over the recording hills at [`ORDER_R`] on one worker under lockstep.
fn order_streamer(seed: u64) -> (Arc<Recording<Hills>>, Streamer) {
    let source = Arc::new(Recording {
        inner: Hills { seed },
        calls: Mutex::new(Vec::new()),
    });
    let mut cfg = config(ORDER_R.0, Some(clip(3, ORDER_R.2)), 1);
    cfg.residency.r_lod = ORDER_R.1;
    let mut s = Streamer::new(source.clone(), cfg);
    s.set_lockstep(true);
    (source, s)
}

/// A call's class in ADR-0116's order from the focus voxel `at`, read from the geometry
/// alone: 0 a full load inside the footprint (every full load with none), 1 a clip chunk of
/// the coarsest level in view (every clip chunk is in view with no view), 2 a full load
/// outside the footprint, 3 a finer clip chunk in view, 4 a LOD-only load, 5 a clip chunk
/// out of view.
fn class(call: Call, at: [i32; 3], view: Option<StreamView>, footprint: Option<Footprint>) -> u8 {
    let focus = VoxelCoord(at).chunk();
    match call {
        Call::Chunk(c) if c.distance2(focus) > i64::from(ORDER_R.0).pow(2) => 4,
        Call::Chunk(c) => {
            let o = [0, 1, 2].map(|k| c.0[k] - focus.0[k]);
            2 * u8::from(footprint.is_some_and(|f| !f.contains(o)))
        }
        Call::Clip(a) if view.is_some_and(|v| !v.holds_clip(focus, a)) => 5,
        Call::Clip(a) => 1 + 2 * u8::from(a.level != 3),
    }
}

/// What ADR-0116's order asks of the calls of a first fill, taken in this order: no call of
/// a class while one of an earlier class is still to come (the classes of [`class`]), inside
/// classes 3 and 5 no clip chunk while one of a coarser level is still to come, and class 1
/// nearest first, whether or not a chunk lies inside the coarsest level's switch distance.
/// Returns the calls per class.
fn assert_fill_order(
    calls: &[Call],
    at: [i32; 3],
    view: Option<StreamView>,
    footprint: Option<Footprint>,
    what: &str,
) -> [usize; 6] {
    const NAMES: [&str; 6] = [
        "a full job inside the footprint",
        "a clip job of the coarsest level in view",
        "a full job outside the footprint",
        "a clip job of a finer level in view",
        "a LOD-only job",
        "a clip job out of view",
    ];
    let classes: Vec<u8> = calls
        .iter()
        .map(|&c| class(c, at, view, footprint))
        .collect();
    let mut counts = [0; 6];
    // The lowest class, and per class the coarsest clip level, among the calls still to come.
    let (mut queued, mut coarsest) = (u8::MAX, [0u8; 6]);
    let mut d2_after = i64::MAX;
    for (i, (&call, &k)) in calls.iter().zip(&classes).enumerate().rev() {
        counts[usize::from(k)] += 1;
        assert!(
            k <= queued,
            "{what}: call {i} is {} while {} is queued",
            NAMES[usize::from(k)],
            NAMES[usize::from(queued.min(5))]
        );
        queued = k;
        let Call::Clip(a) = call else { continue };
        assert!(
            k == 1 || a.level >= coarsest[usize::from(k)],
            "{what}: call {i} is {} of level {} while one of level {} is queued",
            NAMES[usize::from(k)],
            a.level,
            coarsest[usize::from(k)]
        );
        coarsest[usize::from(k)] = a.level;
        if k == 1 {
            let d2 = distances(a, VoxelCoord(at).chunk().0.map(|c| i64::from(c) * 64 + 32)).0;
            assert!(
                d2 <= d2_after,
                "{what}: call {i}, the coarsest in view, nearer first"
            );
            d2_after = d2;
        }
    }
    counts
}

/// Plan 0139 Phase 3: under lockstep on one worker, a view and a footprint set, every take
/// of the first fill follows ADR-0116's order ([`assert_fill_order`]), over seeded poses,
/// views and footprints; every class has calls, and the coarsest level in view holds chunks
/// inside its switch distance and past it (so "whatever their fallback flags" is read on
/// both). At the first pose, with no footprint set no clip job is taken while a full job is
/// queued, and with no view no clip job is out of view.
#[test]
fn the_first_fill_is_taken_in_one_order() {
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |n: u64| {
        rng = rng
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (rng >> 33) % n
    };
    for case in 0..4 {
        // A focus chunk whose centre is 32 voxels off its level 3 chunk's.
        let at = [0, 1, 2].map(|_| 224 + 512 * (next(5) as i32 - 2));
        let v = view(
            next(360) as f64,
            next(120) as f64 - 60.0,
            25.0 + next(50) as f64,
        );
        let footprint = Footprint {
            half: next(2) as i32,
            reach: 1 + next(2) as i32,
        };
        let what = format!("case {case}: at {at:?}, {v:?}, {footprint:?}");
        let fill = |view: Option<StreamView>, footprint: Option<Footprint>| {
            let (source, mut s) = order_streamer(case);
            let (_, mut res) = resident(World::new(&test_table()));
            s.set_view(view);
            s.set_priority(footprint);
            s.update(&[VoxelCoord(at)]);
            let ev = s.wait_idle(&mut res);
            assert_eq!(ev.view, view, "{what}");
            let calls = source.calls.lock().unwrap().clone();
            let (full, lod) = (chunks_in_ball(ORDER_R.0), chunks_in_ball(ORDER_R.1));
            assert_eq!(calls.len() as u64, lod + 3 * chunks_in_ball(ORDER_R.2));
            (calls, full as usize)
        };

        let (calls, _) = fill(Some(v), Some(footprint));
        let counts = assert_fill_order(&calls, at, Some(v), Some(footprint), &what);
        assert!(counts.iter().all(|&n| n > 0), "{what}: {counts:?} a class");
        let p = VoxelCoord(at).chunk().0.map(|c| i64::from(c) * 64 + 32);
        let inside = calls
            .iter()
            .filter(|&&c| class(c, at, Some(v), Some(footprint)) == 1)
            .filter(|&&c| {
                let Call::Clip(a) = c else { unreachable!() };
                distances(a, p).1 <= switch(3, ORDER_R.0, ORDER_R.2).pow(2)
            })
            .count();
        assert!(inside > 0 && inside < counts[1], "{what}: {inside} inside");

        if case > 0 {
            continue;
        }
        let (calls, full) = fill(Some(v), None);
        let counts = assert_fill_order(&calls, at, Some(v), None, &what);
        assert_eq!((counts[0], counts[2]), (full, 0), "{what}");
        assert!(
            calls[..full].iter().all(|c| matches!(c, Call::Chunk(_))),
            "{what}: no clip job while a full job is queued"
        );

        let (calls, _) = fill(None, Some(footprint));
        let counts = assert_fill_order(&calls, at, None, Some(footprint), &what);
        assert!(counts[1] > 0 && counts[3] > 0 && counts[5] == 0, "{what}");
    }
}

/// FNV-1a over a fill's calls in order: a tag byte (0 a chunk, the level a clip chunk), then
/// the coordinate as three little-endian `i32`.
fn calls_hash(calls: &[Call]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    for call in calls {
        let (tag, c) = match call {
            Call::Chunk(c) => (0, c.0),
            Call::Clip(a) => (a.level, a.chunk.0),
        };
        eat(tag);
        c.iter().flat_map(|v| v.to_le_bytes()).for_each(&mut eat);
    }
    h
}

/// Plan 0145 Phase 3 (updated Plan 0161 Phase 1 for view/sibling `Tier::Full` ordering):
/// with a view and no sweep the first fill order is deterministic call for call (pinned hash);
/// a sweep set on the same view moves the order.
#[test]
fn with_no_sweep_the_fill_order_is_the_views() {
    let at = [224, 224, 224];
    let v = view(40.0, -10.0, 50.0);
    let fill = |view: StreamView| {
        let (source, mut s) = order_streamer(3);
        let (_, mut res) = resident(World::new(&test_table()));
        s.set_view(Some(view));
        s.set_priority(Some(Footprint { half: 0, reach: 1 }));
        s.update(&[VoxelCoord(at)]);
        s.wait_idle(&mut res);
        calls_hash(&source.calls.lock().unwrap())
    };
    let h = fill(v);
    assert_eq!(
        h, 0xa3fe_c48c_4718_05af,
        "the view's order moved ({h:#018x})"
    );
    assert_eq!(fill(v), h, "deterministic across repeated fills");
    assert_ne!(fill(v.with_sweep(toward(220.0, 20.0), 1500)), h);
}

/// A unit vector in Q14 along `yaw` and `pitch` degrees.
fn toward(yaw: f64, pitch: f64) -> [i32; 3] {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    [p.cos() * y.cos(), p.cos() * y.sin(), p.sin()].map(|v| (v * 16384.0).round() as i32)
}

/// Plan 0145 Phase 3 (ADR-0119): with a view and a sweep set, the first fill under lockstep
/// on one worker takes every clip chunk of the coarsest level in view, then every one of the
/// coarsest level out of view and in the sweep (the casters), before the first finer clip
/// chunk in view; each kind read from the geometry ([`StreamView::holds_clip`],
/// [`StreamView::sweeps_clip`]), and each has chunks. A coarsest chunk out of view and out
/// of the sweep comes after every finer chunk in view.
#[test]
fn a_sweep_takes_the_coarsest_casters_before_the_finer_levels() {
    let at = [224, 224, 224];
    let focus = VoxelCoord(at).chunk();
    for (v, sun, reach) in [
        (view(40.0, -10.0, 50.0), toward(220.0, 20.0), 1500),
        (view(300.0, -30.0, 35.0), toward(100.0, 45.0), 600),
    ] {
        let swept = v.with_sweep(sun, reach);
        let (source, mut s) = order_streamer(7);
        let (_, mut res) = resident(World::new(&test_table()));
        s.set_view(Some(swept));
        s.update(&[VoxelCoord(at)]);
        assert_eq!(s.wait_idle(&mut res).view, Some(swept));
        let calls = source.calls.lock().unwrap().clone();
        // Per kind the first and last place in the fill and the count: the coarsest in view,
        // the casters, the finer in view, the coarsest out of both.
        let mut kinds = [(usize::MAX, 0usize, 0usize); 4];
        for (i, call) in calls.iter().enumerate() {
            let Call::Clip(a) = *call else { continue };
            let kind = match (a.level == 3, swept.holds_clip(focus, a)) {
                (true, true) => 0,
                (true, false) if swept.sweeps_clip(focus, a) => 1,
                (false, true) => 2,
                (true, false) => 3,
                (false, false) => continue,
            };
            let k = &mut kinds[kind];
            *k = (k.0.min(i), i, k.2 + 1);
        }
        let what = format!("{swept:?}: {kinds:?}");
        assert!(kinds.iter().all(|k| k.2 > 0), "{what}: a kind has no chunk");
        assert!(
            kinds[0].1 < kinds[1].0,
            "{what}: a caster before the view's"
        );
        assert!(
            kinds[1].1 < kinds[2].0,
            "{what}: a finer chunk before a caster"
        );
        assert!(
            kinds[2].1 < kinds[3].0,
            "{what}: an unseen chunk before a finer"
        );
    }
}

/// Plan 0145 Phase 3: `StreamView::sweeps_clip` against the geometry in floats. The cone is
/// moved along the sweep in steps of 8 voxels up to the reach: a clip chunk whose bounding
/// sphere, grown by the focus chunk's, meets the cone at some step is in the sweep; one whose
/// sphere, grown by the test's own quarter span, is at every step 3 degrees clear of the cone
/// and farther from its apex than twice the cone's set-back is not; both kinds occur at
/// every level; and a view with no sweep sweeps nothing.
#[test]
fn a_sweep_holds_the_clip_chunks_its_moved_cone_meets() {
    let focus = ChunkCoord([3, -2, 1]);
    let eye = focus.0.map(|c| f64::from(c) * 64.0 + 32.0);
    let cases: [([f64; 3], [f64; 2], u32); 3] = [
        ([0.0, 0.0, 30.0], [180.0, 30.0], 2000),
        ([327.0, -15.0, 50.0], [90.0, 10.0], 900),
        ([110.0, 20.0, 25.0], [250.0, 60.0], 300),
    ];
    for ([yaw, pitch, half], [sun_yaw, sun_pitch], reach) in cases {
        let v = view(yaw, pitch, half).with_sweep(toward(sun_yaw, sun_pitch), reach);
        let dir = |yaw: f64, pitch: f64| {
            let (y, p) = (yaw.to_radians(), pitch.to_radians());
            [p.cos() * y.cos(), p.cos() * y.sin(), p.sin()]
        };
        let (f, u) = (dir(yaw, pitch), dir(sun_yaw, sun_pitch));
        for level in 1..=3u8 {
            let (mut held, mut clear) = (0, 0);
            let base = focus.0.map(|c| c >> level);
            for o in (0..19 * 19 * 19).map(|i| [i % 19 - 9, i / 19 % 19 - 9, i / 361 - 9]) {
                let at = ClipCoord::new(level, [0, 1, 2].map(|k| base[k] + o[k]));
                let (lo, span) = (at.min_voxel(), at.span() as f64);
                let radius = (span + 64.0) * 3f64.sqrt() / 2.0;
                let grown = radius + span / 4.0 + 2.0;
                let (mut meets, mut all_clear) = (false, true);
                for t in (0..=reach).step_by(8).map(f64::from) {
                    let d = [0, 1, 2].map(|k| lo[k] as f64 + span / 2.0 - eye[k] - t * u[k]);
                    let len = d.iter().map(|x| x * x).sum::<f64>().sqrt();
                    let dot: f64 = (0..3).map(|k| d[k] * f[k]).sum();
                    let angle = (dot / len.max(1e-9)).clamp(-1.0, 1.0).acos().to_degrees();
                    let within = |r: f64| (r / len.max(r)).asin().to_degrees();
                    meets |= len <= radius || angle <= half + within(radius);
                    all_clear &= angle > half + within(grown) + 3.0
                        && len > 2.0 * grown / half.to_radians().sin();
                }
                if meets {
                    assert!(
                        v.sweeps_clip(focus, at),
                        "{v:?} {at:?}: meets the moved cone"
                    );
                    held += 1;
                } else if all_clear {
                    assert!(
                        !v.sweeps_clip(focus, at),
                        "{v:?} {at:?}: clear of the sweep"
                    );
                    clear += 1;
                }
            }
            assert!(held > 0 && clear > 0, "{v:?} level {level}: {held} {clear}");
        }
    }
    let plain = view(0.0, 0.0, 30.0);
    assert!(!plain.sweeps_clip(focus, ClipCoord::new(3, [0, 0, 0])));
}

/// Plan 0139 Phase 3: the order follows a turn of the view only past the fixed step of 8
/// degrees. The queue keyed for a view keeps it through a turn of 5 degrees and takes a view
/// 20 degrees off, read as a mirror reads it ([`StreamEvents::view`]) from a streamer whose
/// first fill has ended, so a poll runs no job. On a second streamer the same turns come
/// before the fill, which is then taken in the last view's order, not the first view's.
#[test]
fn a_turn_rekeys_only_past_the_step() {
    let at = [224, 224, 224];
    let (a, b, c) = (
        view(40.0, -10.0, 50.0),
        view(45.0, -10.0, 50.0),
        view(60.0, -10.0, 50.0),
    );
    let (_, mut s) = order_streamer(5);
    let (_, mut res) = resident(World::new(&test_table()));
    s.update(&[VoxelCoord(at)]);
    assert_eq!(s.wait_idle(&mut res).view, None);
    s.set_view(Some(a));
    assert_eq!(s.poll(&mut res).view, None, "taken by the next update");
    s.update(&[VoxelCoord(at)]);
    assert_eq!(s.poll(&mut res).view, Some(a));
    s.set_view(Some(b));
    s.update(&[VoxelCoord(at)]);
    assert_eq!(s.poll(&mut res).view, Some(a), "5 degrees: under the step");
    s.set_view(Some(c));
    s.update(&[VoxelCoord(at)]);
    assert_eq!(s.poll(&mut res).view, Some(c), "20 degrees: past the step");
    // A step of the focus takes the view as it is, whatever the turn.
    s.set_view(Some(b));
    s.update(&[VoxelCoord([at[0] + 64, at[1], at[2]])]);
    assert_eq!(s.wait_idle(&mut res).view, Some(b));
    s.set_view(None);
    s.update(&[VoxelCoord([at[0] + 64, at[1], at[2]])]);
    assert_eq!(s.poll(&mut res).view, None);

    let (source, mut s) = order_streamer(5);
    let (_, mut res) = resident(World::new(&test_table()));
    s.update(&[VoxelCoord(at)]);
    for v in [a, b, c] {
        s.set_view(Some(v));
        s.update(&[VoxelCoord(at)]);
    }
    assert_eq!(s.wait_idle(&mut res).view, Some(c));
    let calls = source.calls.lock().unwrap().clone();
    assert_fill_order(&calls, at, Some(c), None, "the view taken");
    let classes: Vec<u8> = calls.iter().map(|&k| class(k, at, Some(a), None)).collect();
    assert!(
        classes.windows(2).any(|w| w[0] > w[1]),
        "the first view's order is another"
    );
}

/// Plan 0139 Phase 3: `StreamView::holds_clip` against the geometry in floats. Every clip
/// chunk whose bounding sphere, grown by the focus chunk's, meets the cone is in view; a
/// chunk whose sphere is 3 degrees clear of the cone and farther from the focus than twice
/// the cone's set-back (the radius over the half angle's sine) is not; and both kinds occur
/// at every level under every view; a cone of 180 degrees holds every chunk.
#[test]
fn a_view_holds_the_clip_chunks_its_cone_meets() {
    let focus = ChunkCoord([3, -2, 1]);
    let eye = focus.0.map(|c| f64::from(c) * 64.0 + 32.0);
    let views: [[f64; 3]; 5] = [
        [0.0, 0.0, 30.0],
        [327.0, -15.0, 65.0],
        [110.0, 40.0, 20.0],
        [200.0, -70.0, 89.0],
        [75.0, 5.0, 120.0],
    ];
    for [yaw, pitch, half] in views {
        let v = view(yaw, pitch, half);
        let (y, p) = (yaw.to_radians(), pitch.to_radians());
        let f = [p.cos() * y.cos(), p.cos() * y.sin(), p.sin()];
        for level in 1..=3u8 {
            let (mut held, mut clear) = (0, 0);
            let base = focus.0.map(|c| c >> level);
            for o in (0..19 * 19 * 19).map(|i| [i % 19 - 9, i / 19 % 19 - 9, i / 361 - 9]) {
                let at = ClipCoord::new(level, [0, 1, 2].map(|k| base[k] + o[k]));
                let (lo, span) = (at.min_voxel(), at.span() as f64);
                let d = [0, 1, 2].map(|k| lo[k] as f64 + span / 2.0 - eye[k]);
                let len = d.iter().map(|x| x * x).sum::<f64>().sqrt();
                let radius = (span + 64.0) * 3f64.sqrt() / 2.0;
                let dot: f64 = (0..3).map(|k| d[k] * f[k]).sum();
                let angle = (dot / len.max(1e-9)).clamp(-1.0, 1.0).acos().to_degrees();
                let reach = (radius / len.max(radius)).asin().to_degrees();
                let what = format!("{v:?} {at:?}: {angle:.1} off the axis, sphere {reach:.1}");
                if len <= radius || angle <= half + reach {
                    assert!(v.holds_clip(focus, at), "{what}: meets the cone");
                    held += 1;
                } else if angle > half + reach + 3.0 && len > 2.0 * radius / half.to_radians().sin()
                {
                    assert!(!v.holds_clip(focus, at), "{what}: clear of the cone");
                    clear += 1;
                }
            }
            assert!(held > 0, "{v:?} level {level}");
            assert!(clear > 0, "{v:?} level {level}");
        }
    }
    let all = StreamView::new([16384, 0, 0], -16384);
    assert!(all.holds_clip(focus, ClipCoord::new(2, [-40, 3, 9])));
}

/// Plan 0139 Phase 3: the view moves the arrival order and nothing else. The hills streamed
/// on 7 workers with a view set and turned at every step, the incremental queue and sweep
/// checked against a rebuild, hold the same full chunks and clip chunks (the world's content
/// hash and [`clip_hash`]) as with no view, after the first fill and after each of four
/// focus steps; and the same again with a sweep set on each view (Plan 0145 Phase 3).
#[test]
fn the_world_after_a_fill_is_the_same_with_and_without_a_view() {
    let run = |with_view: bool, sweep: bool| -> Vec<(u64, u64)> {
        let (world, mut res) = resident(World::new(&test_table()));
        let mut cfg = config(2, Some(clip(3, 6)), 7);
        cfg.residency.r_lod = 3;
        let mut s = Streamer::new(Arc::new(Hills { seed: 11 }), cfg);
        s.set_incremental_oracle(true);
        s.set_priority(Some(Footprint { half: 0, reach: 1 }));
        let mut at = [-100, 200, 40];
        (0..5)
            .map(|step| {
                at[0] += 128 * i32::from(step > 0);
                if with_view {
                    let v = view(70.0 * f64::from(step), -15.0, 55.0);
                    let sun = toward(200.0 + 30.0 * f64::from(step), 25.0);
                    s.set_view(Some(if sweep { v.with_sweep(sun, 1200) } else { v }));
                }
                s.update(&[VoxelCoord(at)]);
                let ev = s.wait_idle(&mut res);
                assert_eq!(ev.view.is_some(), with_view);
                assert!(s.stats().resident_clip[0] >= 925);
                (world_hash(&world), clip_hash(&world))
            })
            .collect()
    };
    let (plain, viewed) = (run(false, false), run(true, false));
    assert_eq!(plain, viewed);
    assert_eq!(
        plain,
        run(true, true),
        "a sweep moves no chunk's content (ADR-0119)"
    );
    assert_ne!(plain[0], plain[4], "the steps moved the world");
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
            ClipChunk::Uploaded { .. } => unreachable!("headless streamer without release"),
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
            assert_eq!(s.stats().resident_clip, [925, 925, 925, 0, 0]);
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
    assert_eq!(st.resident_clip, [0; 5]);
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

/// Builds a 16:9 camera frustum view along `(yaw, pitch)` degrees with vertical FOV `vfov_deg`
/// and `margin_deg` turn margin on its enclosing cone.
fn frustum_view(yaw: f64, pitch: f64, vfov_deg: f64, aspect: f64, margin_deg: f64) -> StreamView {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    let f = [p.cos() * y.cos(), p.cos() * y.sin(), p.sin()];
    // World up = +Z; right = normalize(f x up); up = right x f.
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let norm = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-12);
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let right = norm(cross(f, [0.0, 0.0, 1.0]));
    let up = norm(cross(right, f));
    let ty = (vfov_deg.to_radians() / 2.0).tan();
    let tx = ty * aspect;
    let half = tx.hypot(ty).atan() + margin_deg.to_radians();
    let q = |v: f64| (v * 16384.0).round() as i32;
    let add =
        |a: [f64; 3], s: f64, b: [f64; 3]| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]];
    let planes = [
        norm(add(f.map(|c| c * tx), 1.0, right)),
        norm(add(f.map(|c| c * tx), -1.0, right)),
        norm(add(f.map(|c| c * ty), 1.0, up)),
        norm(add(f.map(|c| c * ty), -1.0, up)),
    ]
    .map(|n| n.map(q));
    StreamView::new(f.map(q), q(half.cos())).with_frustum(planes)
}

/// Plan 0161 Phase 1: after a 2 km focus jump (`+20_000` voxels), 100 % of coarsest clip
/// chunks inside the exact camera frustum are popped strictly before any turn-margin chunk,
/// and the final resident clip and world sets match a viewless control bit for bit.
#[test]
fn after_a_2km_jump_coarsest_frustum_chunks_pop_before_margin_chunks() {
    let v = frustum_view(20.0, -10.0, 60.0, 16.0 / 9.0, 10.0);
    let footprint = Footprint { half: 0, reach: 1 };
    let start = VoxelCoord([0, 0, 128]);
    let dest = VoxelCoord([20_000, 0, 128]);
    let dest_chunk = dest.chunk();

    let run = |view: Option<StreamView>| {
        let source = Arc::new(Recording {
            inner: Hills { seed: 17 },
            calls: Mutex::new(Vec::new()),
        });
        let (world, mut res) = resident(World::new(&test_table()));
        let mut s = Streamer::new(source.clone(), config(2, Some(clip(3, 5)), 1));
        s.set_lockstep(true);
        s.set_priority(Some(footprint));
        s.set_view(view);
        s.update(&[start]);
        s.wait_idle(&mut res);
        source.calls.lock().unwrap().clear();

        s.update(&[dest]);
        let ev = s.wait_idle(&mut res);
        assert_eq!(ev.view, view);
        let calls = source.calls.lock().unwrap().clone();
        (
            calls,
            world_hash(&world),
            clip_hash(&world),
            world.store().coords(),
        )
    };

    let (calls, wh, ch, coords) = run(Some(v));
    let (_, ctrl_wh, ctrl_ch, ctrl_coords) = run(None);
    assert_eq!(coords, ctrl_coords, "resident full set must match control");
    assert_eq!(wh, ctrl_wh, "world hash must match control");
    assert_eq!(ch, ctrl_ch, "clip hash must match control");

    let mut frustum_last = 0usize;
    let mut frustum_count = 0usize;
    let mut margin_first = usize::MAX;
    let mut margin_count = 0usize;
    for (i, &call) in calls.iter().enumerate() {
        let Call::Clip(at) = call else { continue };
        if at.level != 3 {
            continue;
        }
        if v.frustum_holds_clip(dest_chunk, at) {
            frustum_last = frustum_last.max(i);
            frustum_count += 1;
        } else if v.holds_clip(dest_chunk, at) {
            margin_first = margin_first.min(i);
            margin_count += 1;
        }
    }
    assert!(
        frustum_count > 0 && margin_count > 0,
        "expected both frustum ({frustum_count}) and margin ({margin_count}) coarsest chunks"
    );
    assert!(
        frustum_last < margin_first,
        "100% of coarsest frustum chunks (last at {frustum_last}) must pop before first margin chunk ({margin_first})"
    );
}

/// Plan 0161 Phase 1: after a 2 km focus jump (`+20_000` voxels), in-frustum surface-adjacent
/// `Tier::Full` chunks drain ahead of behind-camera and deep-underground chunks (both with
/// and without clip levels) while final resident sets and content hashes remain identical.
#[test]
fn after_a_2km_jump_in_frustum_surface_full_chunks_drain_ahead_of_behind_and_deep() {
    let v = frustum_view(0.0, -5.0, 60.0, 16.0 / 9.0, 10.0);
    let footprint = Footprint { half: 0, reach: 1 };
    let start = VoxelCoord([0, 0, 32]);
    let dest = VoxelCoord([20_000, 0, 32]);
    let dest_chunk = dest.chunk();

    for with_clip in [false, true] {
        let clip_cfg = with_clip.then(|| clip(3, 3));
        let run = |view: Option<StreamView>| {
            let source = Arc::new(Recording {
                inner: Hills { seed: 11 },
                calls: Mutex::new(Vec::new()),
            });
            let (world, mut res) = resident(World::new(&test_table()));
            let mut s = Streamer::new(source.clone(), config(4, clip_cfg, 1));
            s.set_lockstep(true);
            s.set_incremental_oracle(true);
            s.set_priority(Some(footprint));
            s.set_view(view);
            s.update(&[start]);
            s.wait_idle(&mut res);
            source.calls.lock().unwrap().clear();

            s.update(&[dest]);
            s.wait_idle(&mut res);
            let calls = source.calls.lock().unwrap().clone();
            (
                calls,
                world_hash(&world),
                clip_hash(&world),
                world.store().coords(),
            )
        };

        let (calls, wh, ch, coords) = run(Some(v));
        let (_, ctrl_wh, ctrl_ch, ctrl_coords) = run(None);
        assert_eq!(coords, ctrl_coords, "with_clip={with_clip}: full set");
        assert_eq!(wh, ctrl_wh, "with_clip={with_clip}: world hash");
        assert_eq!(ch, ctrl_ch, "with_clip={with_clip}: clip hash");

        // Inspect outside-footprint Tier::Full calls in pop order.
        let mut surface_in_frustum = Vec::new();
        let mut deep_in_frustum = Vec::new();
        let mut behind_camera = Vec::new();
        for (i, &call) in calls.iter().enumerate() {
            let Call::Chunk(c) = call else { continue };
            let o = [0, 1, 2].map(|k| c.0[k] - dest_chunk.0[k]);
            if footprint.contains(o) {
                continue;
            }
            let in_frustum = v.frustum_holds_chunk(dest_chunk, c);
            let in_cone = v.holds_chunk(dest_chunk, c);
            if !in_cone {
                behind_camera.push(i);
            } else if in_frustum {
                // In `Hills`, terrain surface lives in z in 0..=1 (non-uniform); z <= -2 is
                // uniform deep bedrock with no adjacent surface chunk (z = -1 borders z = 0).
                if c.0[2] == 0 {
                    surface_in_frustum.push(i);
                } else if c.0[2] <= -2 {
                    deep_in_frustum.push(i);
                }
            }
        }
        assert!(
            !surface_in_frustum.is_empty()
                && !deep_in_frustum.is_empty()
                && !behind_camera.is_empty(),
            "with_clip={with_clip}: surface={}, deep={}, behind={}",
            surface_in_frustum.len(),
            deep_in_frustum.len(),
            behind_camera.len()
        );
        let last_surface = *surface_in_frustum.last().unwrap();
        let first_deep = *deep_in_frustum.first().unwrap();
        let first_behind = *behind_camera.first().unwrap();
        assert!(
            last_surface < first_behind,
            "with_clip={with_clip}: in-frustum surface (last {last_surface}) must drain before behind-camera (first {first_behind})"
        );
        assert!(
            last_surface < first_deep,
            "with_clip={with_clip}: in-frustum surface (last {last_surface}) must drain before deep underground (first {first_deep})"
        );
    }
}

/// Plan 0204 Phase 2 (ADR-0143): `Streamer::turn_view` publishes `ViewEpoch` in `O(1)` without
/// locking or sorting queues on the render thread; sub-chunk sweep reach jitter (`< 64` voxels)
/// does not bump the epoch; workers observe the advanced epoch and lazily re-bucket on the
/// worker thread so fill order still matches the turned view exactly.
#[test]
fn turn_view_publishes_view_epoch_in_o1_and_workers_rebucket_lazily() {
    let at = [224, 224, 224];
    let a = view(40.0, -10.0, 50.0);
    let b = view(65.0, -10.0, 50.0);
    let (source, mut s) = order_streamer(9);
    let (_, mut res) = resident(World::new(&test_table()));

    s.set_view(Some(a));
    s.update(&[VoxelCoord(at)]);
    let (pub0, q0) = s.view_epochs_for_test();
    assert_eq!(pub0, q0, "refocus syncs queue epoch");

    // Sub-chunk reach jitter on a sweep (< 64 voxels) must not bump view_epoch.
    let s1 = a.with_sweep(toward(200.0, 30.0), 32);
    let s2 = a.with_sweep(toward(200.0, 30.0), 48);
    s.set_view(Some(s1));
    s.update(&[VoxelCoord(at)]);
    let (pub_s1, q_s1) = s.view_epochs_for_test();
    assert_eq!(pub_s1, pub0 + 1, "setting sweep bumps view_epoch");
    assert_eq!(q_s1, q0, "turn_view does not sort queue on render thread");
    s.set_view(Some(s2));
    s.update(&[VoxelCoord(at)]);
    assert_eq!(
        s.view_epochs_for_test().0,
        pub_s1,
        "sub-chunk sweep reach jitter (< 64 voxels) keeps view_epoch unchanged"
    );

    // Turning past 8 degrees bumps view_epoch in O(1) while leaving q.view_epoch untouched
    // until workers run.
    s.set_view(Some(b));
    s.update(&[VoxelCoord(at)]);
    let (pub1, q1) = s.view_epochs_for_test();
    assert_eq!(pub1, pub_s1 + 1, "turn_view bumps published view_epoch");
    assert_eq!(
        q1, q0,
        "render thread did not lock/re-sort worker queues during turn_view"
    );

    // Releasing workers lazily re-buckets on the worker thread and executes in view `b`'s order.
    assert_eq!(s.wait_idle(&mut res).view, Some(b));
    let (pub2, q2) = s.view_epochs_for_test();
    assert_eq!(q2, pub2, "worker adopted published view_epoch");
    let calls = source.calls.lock().unwrap().clone();
    assert_fill_order(&calls, at, Some(b), None, "worker lazily re-bucketed for b");
}

/// Plan 0204 (ADR-0143): when a worker skips a clip job via `SharedFocus` (`Done::ClipSkipped`)
/// and the live focus bounces back before `poll` commits it, `commit_clips` re-inserts the clip
/// chunk into `in_flight` and `q.clip` so no far-field hole is left behind.
#[test]
fn clip_skipped_requeues_when_focus_bounces_back() {
    let source = Arc::new(Recording {
        inner: Hills { seed: 11 },
        calls: Mutex::new(Vec::new()),
    });
    let mut cfg = config(0, Some(clip(1, 2)), 1);
    cfg.residency.r_lod = 0;
    cfg.residency.hysteresis = 0;
    if let Some(c) = cfg.residency.clip.as_mut() {
        c.hysteresis = 0;
    }
    let mut s = Streamer::new(Arc::clone(&source), cfg);
    s.set_lockstep(true);
    let (world, mut res) = resident(World::new(&test_table()));

    let origin = VoxelCoord([0, 0, 0]);
    let far = VoxelCoord([64 * 100, 0, 0]);
    s.update(&[origin]);

    // Move only atomic SharedFocus far away while live plan.focus stays at origin: lockstep
    // pops the near chunk and then skips clip jobs as Done::ClipSkipped, and commit_clips must
    // re-queue each skipped clip chunk because it is still wanted at live focus `origin`.
    s.advance_shared_focus_for_test(far);
    for _ in 0..4 {
        s.poll(&mut res);
    }
    assert_eq!(
        source.calls.lock().unwrap().len(),
        0,
        "out-of-ball SharedFocus skipped popped jobs without calling WorldSource"
    );

    // Bounce SharedFocus back to origin and drain: every clip chunk in r_clip = 2 must load.
    s.advance_shared_focus_for_test(origin);
    s.wait_idle(&mut res);
    let expected_clips = chunks_in_ball(2);
    let mut loaded = 0u64;
    for dx in -2..=2 {
        for dy in -2..=2 {
            for dz in -2..=2 {
                if dx * dx + dy * dy + dz * dz <= 4 {
                    let at = ClipCoord {
                        level: 1,
                        chunk: ChunkCoord([dx, dy, dz]),
                    };
                    assert!(
                        world.clip(at).is_some(),
                        "bounced-back skipped clip chunk {at:?} must be re-queued and resident"
                    );
                    loaded += 1;
                }
            }
        }
    }
    assert_eq!(loaded, expected_clips);
}

/// Plan 0204 (ADR-0143): `Streamer::rebuild_queue` (via `set_priority` / `set_radii`) rekeys
/// pending `q.clip` jobs before advancing `q.view_epoch` when a `turn_view` epoch is pending.
#[test]
fn rebuild_queue_rekeys_pending_clip_jobs_before_advancing_view_epoch() {
    let at = [224, 224, 224];
    let a = view(40.0, -10.0, 50.0);
    let b = view(160.0, -10.0, 50.0);
    let (source, mut s) = order_streamer(10);
    let (_, mut res) = resident(World::new(&test_table()));

    s.set_view(Some(a));
    s.update(&[VoxelCoord(at)]);
    // Turn the view in O(1) (leaves q.view_epoch behind published view_epoch), then call
    // `set_priority` which invokes `rebuild_queue` before workers pop anything.
    s.set_view(Some(b));
    s.update(&[VoxelCoord(at)]);
    let (pub1, q1) = s.view_epochs_for_test();
    assert_ne!(pub1, q1, "turn_view left q.view_epoch pending");

    let fp = Footprint { half: 0, reach: 1 };
    s.set_priority(Some(fp));
    let (pub2, q2) = s.view_epochs_for_test();
    assert_eq!(pub2, q2, "rebuild_queue synced q.view_epoch");

    s.wait_idle(&mut res);
    let calls = source.calls.lock().unwrap().clone();
    assert_fill_order(
        &calls,
        at,
        Some(b),
        Some(fp),
        "rebuild_queue rekeyed clip jobs for turned view b",
    );
}

/// Plan 0201 Phase 2: split inner (`r_clip_inner`) vs outer (`r_clip`) clip residency sizes
/// inner rings `L1..L4` smaller than coarsest `L5`, totals `< 130,000` clip chunks at
/// `(17, 22)`, and maintains exact per-level ball residency across focus steps.
#[test]
fn split_inner_and_outer_clip_residency_sizes_rings_independently() {
    let default_clip = ClipResidency::default();
    assert_eq!(default_clip.levels, 5);
    assert_eq!(default_clip.inner_r_clip(), 17);
    assert_eq!(default_clip.r_clip, 22);
    assert_eq!(default_clip.radius_for(1), 17);
    assert_eq!(default_clip.radius_for(4), 17);
    assert_eq!(default_clip.radius_for(5), 22);
    let total = default_clip.total_ball_chunks();
    assert!(
        total < 130_000 && total < 3 * chunks_in_ball(22),
        "expected 5-level split residency < 130,000, got {total}"
    );

    let (world, mut res) = resident(World::new(&test_table()));
    let cfg = config(
        1,
        Some(ClipResidency {
            levels: 5,
            r_clip: 3,
            r_clip_inner: Some(1),
            hysteresis: 1,
            rule: MipRule::Half,
        }),
        4,
    );
    let mut s = Streamer::new(Arc::new(PlaneBoxSource::new(3)), cfg);
    s.update(&[VoxelCoord([0, 0, 0])]);
    s.wait_idle(&mut res);
    let inner_ball = chunks_in_ball(1) as usize;
    let outer_ball = chunks_in_ball(3) as usize;
    assert_eq!(
        s.stats().resident_clip,
        [inner_ball, inner_ball, inner_ball, inner_ball, outer_ball],
        "L1..L4 use r_clip_inner=1, L5 uses r_clip=3"
    );
    assert_eq!(world.clip_coords().len(), 4 * inner_ball + outer_ball);

    // Stepping focus shifts each ring cleanly under its own radius.
    s.update(&[VoxelCoord([128, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert_eq!(ev.clip_ball, Some(3));
    assert_eq!(ev.clip_ball_inner, Some(1));
    assert!(s.stats().resident_clip[0] >= inner_ball);
    assert_eq!(s.stats().resident_clip[4], outer_ball);
}

/// ADR-0150 / Plan 0212 Phase 4: with a `10 deg` turn-margin frustum view and sun sweep,
/// lockstep 1-worker ordering separates all seven worker classes strictly:
/// `0` footprint `Tier::Full` < `1` exact-frustum `L5` < `2` other `Tier::Full`
/// < `3` `PLACE_CASTER` then exact-frustum `L1..L4` < `4` `margin == true` `L5` then `L1..L4`
/// < `5` `Tier::LodOnly` < `6` outside clip.
#[test]
fn frustum_first_clip_priority_demotes_turn_margin_behind_full_and_visible_finer() {
    let v = frustum_view(0.0, -5.0, 60.0, 16.0 / 9.0, 10.0).with_sweep(toward(135.0, 25.0), 16_000);
    let footprint = Footprint { half: 0, reach: 1 };
    let at = VoxelCoord([224, 224, 224]);
    let focus_chunk = at.chunk();
    let r_full = 2i32;
    let r_full2 = i64::from(r_full * r_full);

    let source = Arc::new(Recording {
        inner: Hills { seed: 11 },
        calls: Mutex::new(Vec::new()),
    });
    let (world, mut res) = resident(World::new(&test_table()));
    let mut cfg = config(
        r_full,
        Some(ClipResidency {
            levels: 5,
            r_clip: 3,
            r_clip_inner: Some(2),
            hysteresis: 1,
            rule: MipRule::Half,
        }),
        1,
    );
    cfg.residency.r_lod = 3;
    let mut s = Streamer::new(source.clone(), cfg);
    s.set_lockstep(true);
    s.set_priority(Some(footprint));
    s.set_view(Some(v));
    s.update(&[at]);
    s.wait_idle(&mut res);

    // Steady view on a subsequent update with identical view must trigger 0 view_epoch bumps.
    let (pub_before, q_before) = s.view_epochs_for_test();
    s.set_view(Some(v));
    s.update(&[at]);
    assert_eq!(
        s.view_epochs_for_test(),
        (pub_before, q_before),
        "steady view must trigger 0 view_epoch bumps"
    );
    let _ = world.store().coords();

    let calls = source.calls.lock().unwrap().clone();
    let mut footprint_full = Vec::new();
    let mut frustum_l5 = Vec::new();
    let mut other_full = Vec::new();
    let mut in_frustum_full = Vec::new();
    let mut caster_l5 = Vec::new();
    let mut frustum_finer = Vec::new();
    let mut margin_l5 = Vec::new();
    let mut margin_finer = Vec::new();
    let mut lod_only = Vec::new();
    let mut outside_clip = Vec::new();

    for (i, &call) in calls.iter().enumerate() {
        match call {
            Call::Chunk(c) => {
                if c.distance2(focus_chunk) > r_full2 {
                    lod_only.push(i);
                } else {
                    let o = [0, 1, 2].map(|k| c.0[k] - focus_chunk.0[k]);
                    if footprint.contains(o) {
                        footprint_full.push(i);
                    } else {
                        other_full.push(i);
                        if v.frustum_holds_chunk(focus_chunk, c) {
                            in_frustum_full.push(i);
                        }
                    }
                }
            }
            Call::Clip(clip_at) => {
                let in_frustum = v.frustum_holds_clip(focus_chunk, clip_at);
                let in_cone = in_frustum || v.holds_clip(focus_chunk, clip_at);
                if in_frustum {
                    if clip_at.level == 5 {
                        frustum_l5.push(i);
                    } else {
                        frustum_finer.push(i);
                    }
                } else if in_cone {
                    if clip_at.level == 5 {
                        margin_l5.push(i);
                    } else {
                        margin_finer.push(i);
                    }
                } else if clip_at.level == 5 && v.sweeps_clip(focus_chunk, clip_at) {
                    caster_l5.push(i);
                } else {
                    outside_clip.push(i);
                }
            }
        }
    }

    for (name, bucket) in [
        ("footprint_full", &footprint_full),
        ("frustum_l5", &frustum_l5),
        ("other_full", &other_full),
        ("in_frustum_full", &in_frustum_full),
        ("caster_l5", &caster_l5),
        ("frustum_finer", &frustum_finer),
        ("margin_l5", &margin_l5),
        ("margin_finer", &margin_finer),
        ("lod_only", &lod_only),
        ("outside_clip", &outside_clip),
    ] {
        assert!(!bucket.is_empty(), "bucket {name} must be non-empty");
    }

    let check_before = |a_name: &str, a: &[usize], b_name: &str, b: &[usize]| {
        let last_a = *a.last().unwrap();
        let first_b = *b.first().unwrap();
        assert!(
            last_a < first_b,
            "100% of {a_name} (last at {last_a}) must pop before {b_name} (first at {first_b})"
        );
    };

    check_before("footprint_full", &footprint_full, "frustum_l5", &frustum_l5);
    check_before("frustum_l5", &frustum_l5, "other_full", &other_full);
    check_before("other_full", &other_full, "caster_l5", &caster_l5);
    check_before(
        "in_frustum_full",
        &in_frustum_full,
        "frustum_finer",
        &frustum_finer,
    );
    check_before("in_frustum_full", &in_frustum_full, "margin_l5", &margin_l5);
    check_before(
        "in_frustum_full",
        &in_frustum_full,
        "margin_finer",
        &margin_finer,
    );
    check_before("caster_l5", &caster_l5, "frustum_finer", &frustum_finer);
    check_before("frustum_finer", &frustum_finer, "margin_l5", &margin_l5);
    check_before(
        "frustum_finer",
        &frustum_finer,
        "margin_finer",
        &margin_finer,
    );
    check_before("margin_l5", &margin_l5, "margin_finer", &margin_finer);
    check_before("margin_finer", &margin_finer, "lod_only", &lod_only);
    check_before("lod_only", &lod_only, "outside_clip", &outside_clip);
}
