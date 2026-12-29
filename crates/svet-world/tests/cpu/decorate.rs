//! The decoration pass: rules over a halo of inner voxels, pull-style, the same in any chunk
//! order.

use svet_world::decorate::{
    DecorateError, DecoratedSource, Decoration, Halo, Neighborhood, Reads, Turns,
};
use svet_world::decorate::{chunk_hash, order_check};
use svet_world::hash::ValueNoise;
use svet_world::layout::{BRICK_VOXELS, CHUNK_BRICKS, Chunk, brick_of_slot, index_in_brick};
use svet_world::lod::{ClipChunk, ClipCoord, ClipFill, MipRule, PlaneBoxSource, downsample_clip};
use svet_world::*;

const STONE: MaterialId = 1;
const MOSS: MaterialId = 2;
const LICHEN: MaterialId = 3;
const DAMP: MaterialId = 4;

/// Stone with air directly above becomes moss; everything else stays.
struct MossTop;

impl Decoration for MossTop {
    const REACH: u8 = 1;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if m == STONE && n.exposed(Face::PosZ) {
            MOSS
        } else {
            m
        }
    }
}

/// A rule that reads sideways, two voxels up and the seed: stone with air above becomes moss
/// unless its hash says bare; stone with air on a side becomes lichen; stone with air two
/// voxels up becomes damp.
struct Mixed;

impl Decoration for Mixed {
    const REACH: u8 = 2;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if m != STONE {
            return m;
        }
        if n.exposed(Face::PosZ) {
            if n.hash(7).is_multiple_of(8) {
                STONE
            } else {
                MOSS
            }
        } else if [Face::NegX, Face::PosX, Face::NegY, Face::PosY]
            .into_iter()
            .any(|f| n.exposed(f))
        {
            LICHEN
        } else if n.get([0, 0, n.cells(2)]) == AIR {
            DAMP
        } else {
            STONE
        }
    }
}

/// Every voxel of `chunk` (generated at `coord`) as (world coordinate, material).
fn voxels(coord: ChunkCoord, chunk: &Chunk) -> impl Iterator<Item = ([i32; 3], MaterialId)> + '_ {
    let base = coord.min_voxel().0;
    (0..CHUNK_BRICKS).flat_map(move |slot| {
        let b = brick_of_slot(slot);
        let brick = chunk.brick(slot);
        (0..BRICK_VOXELS as i32).map(move |i| {
            let l = [i % 8, (i / 8) % 8, i / 64];
            let v = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE + l[k]);
            (v, brick.get(index_in_brick(l)))
        })
    })
}

fn generate(source: &impl WorldSource, c: ChunkCoord) -> Chunk {
    let mut chunk = Chunk::default();
    source.chunk(c, &mut chunk);
    chunk
}

/// A heightfield of seeded value noise: stone below `64 + noise >> 10` (heights 32 to 95),
/// air above. The heights over `[lo, hi)` in x and y are tabulated once, so the per-voxel
/// function is a lookup; outside the table the noise is sampled directly.
fn noise_terrain(seed: u64, lo: i32, hi: i32) -> impl Fn([i32; 3]) -> MaterialId + Sync + Copy {
    let noise = ValueNoise::new(seed, 5);
    let height = move |x: i32, y: i32| 64 + (noise.sample([x, y, 0]) >> 10) as i32;
    let w = (hi - lo) as usize;
    let table: &'static [i32] = Vec::leak(
        (0..w * w)
            .map(|i| height(lo + (i % w) as i32, lo + (i / w) as i32))
            .collect(),
    );
    move |v: [i32; 3]| {
        let (x, y) = (v[0] - lo, v[1] - lo);
        let h = if (0..hi - lo).contains(&x) && (0..hi - lo).contains(&y) {
            table[x as usize + w * y as usize]
        } else {
            height(v[0], v[1])
        };
        if v[2] < h { STONE } else { AIR }
    }
}

/// The source with its `halo` hidden, so the trait's default (neighbour chunks) answers it.
struct DefaultHalo<S>(S);

impl<S: WorldSource> WorldSource for DefaultHalo<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }
}

#[test]
fn a_slab_under_sky_gains_a_moss_top_across_the_chunk_boundary() {
    let slab = FnSource(|v: [i32; 3]| if v[2] < 64 { STONE } else { AIR });
    let source = DecoratedSource::new(slab, MossTop, 1);
    let extent = ChunkExtent::new([0, 0, 0], [3, 3, 2]);
    let (mut moss, mut stone, mut air) = (0u64, 0u64, 0u64);
    for c in extent.coords() {
        let chunk = generate(&source, c);
        for (v, m) in voxels(c, &chunk) {
            match m {
                MOSS => {
                    assert_eq!(v[2], 63, "moss at {v:?}");
                    moss += 1;
                }
                STONE => {
                    assert!(v[2] < 63, "stone at {v:?}");
                    stone += 1;
                }
                AIR => {
                    assert!(v[2] >= 64, "air at {v:?}");
                    air += 1;
                }
                other => panic!("material {other} at {v:?}"),
            }
        }
    }
    assert_eq!(moss, 192 * 192, "exactly the z = 63 plane is moss");
    assert_eq!(stone, 192 * 192 * 63);
    assert_eq!(air, 192 * 192 * 64);
}

/// [`Mixed`], and a tuft anchored at one in 97 of the voxels it mosses, turned by the hash.
struct MixedTufts {
    tuft: u64,
}

impl Decoration for MixedTufts {
    const REACH: u8 = Mixed::REACH;

    fn decide(&self, n: &Neighborhood<'_>, v: VoxelCoord) -> MaterialId {
        Mixed.decide(n, v)
    }

    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        let top = n.material() == STONE && n.exposed(Face::PosZ);
        (top && n.hash(11).is_multiple_of(97))
            .then(|| (self.tuft, Rot::from_index((n.hash(12) % 24) as u8).unwrap()))
    }
}

/// A 3 x 2 x 5 prefab, a distinct material per cell from 10 up, with every third cell (by
/// `x + y + z`) masked out.
fn tuft() -> Prefab {
    Prefab::from_fn([3, 2, 5], |l| {
        ((l[0] + l[1] + l[2]) % 3 != 0).then(|| 10 + (l[0] + 3 * l[1] + 6 * l[2]) as MaterialId)
    })
}

#[test]
fn decoration_is_the_same_in_any_chunk_order() {
    // Chunks [0, 4) x [0, 4) x [0, 2): voxels 0..256 in x and y, 0..128 in z. Run without a
    // prefab table (the anchors are never asked) and with the tuft's.
    let reach = i32::from(MixedTufts::REACH);
    let e = 5;
    let f = noise_terrain(0x5EED, -reach - e, 256 + reach + e);
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 2]);
    let mut table = PrefabRegistry::new();
    let tuft_id = table.register(std::sync::Arc::new(tuft())).unwrap();
    let rule = || MixedTufts { tuft: tuft_id };
    let plain = DecoratedSource::new(FnSource(f), rule(), 42);
    let tufted = DecoratedSource::new(FnSource(f), rule(), 42)
        .with_prefabs(table.clone())
        .unwrap();
    assert_eq!(tufted.anchor_extents(), [[5; 3], [0; 3]]);
    // The anchor region reaches back 5 - 1 and the reach 2 more; forward only the reach.
    assert_eq!(
        tufted.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-6; 3]), [64 + 6 + 2; 3])
    );

    // The oracle: the whole extent and its halo in one array, decided voxel by voxel; then,
    // for the tufted source, each anchor from `-(e - 1)` on in ascending (z, y, x) stamps its
    // turned prefab's written voxels over the decided ones.
    let h = reach + e;
    let mut all = Halo::with_box(VoxelCoord([-h; 3]), [256 + 2 * h, 256 + 2 * h, 128 + 2 * h]);
    all.fill_with(f);
    let mut decided = Halo::with_box(VoxelCoord([0; 3]), [256, 256, 128]);
    decided.fill_with(|v| {
        let n = Neighborhood::new(&all, MixedTufts::REACH, 42, VoxelCoord(v));
        rule().decide(&n, VoxelCoord(v))
    });
    let mut stamped = decided.clone();
    let (mut anchors, mut crossing) = (0, 0);
    for z in -(e - 1)..128 {
        for y in -(e - 1)..256 {
            for x in -(e - 1)..256 {
                let n = Neighborhood::new(&all, MixedTufts::REACH, 42, VoxelCoord([x, y, z]));
                let Some((id, rot)) = rule().anchors(&n, VoxelCoord([x, y, z])) else {
                    continue;
                };
                let p = table.get(id).unwrap().rotated(rot);
                let s = p.size().map(|c| c as i32);
                anchors += 1;
                if (0..3).any(|k| {
                    [x, y, z][k].div_euclid(64) != ([x, y, z][k] + s[k] - 1).div_euclid(64)
                }) {
                    crossing += 1;
                }
                for lz in 0..s[2] {
                    for ly in 0..s[1] {
                        for lx in 0..s[0] {
                            let w = VoxelCoord([x + lx, y + ly, z + lz]);
                            if let (Some(m), true) = (p.get([lx, ly, lz]), stamped.contains(w)) {
                                stamped.set(w, m);
                            }
                        }
                    }
                }
            }
        }
    }
    println!("anchors {anchors}, of them crossing a chunk edge {crossing}");
    assert!(crossing > 0, "some tuft crosses a chunk edge");

    for (source, oracle) in [(&plain, &decided), (&tufted, &stamped)] {
        order_check(extent, source, 4).unwrap();
        let mut counts = [0u64; 6];
        for c in extent.coords() {
            let chunk = generate(source, c);
            for (v, m) in voxels(c, &chunk) {
                assert_eq!(m, oracle.get(VoxelCoord(v)), "voxel {v:?}");
                counts[usize::from(m).min(5)] += 1;
            }
        }
        println!("air, stone, moss, lichen, damp, tuft: {counts:?}");
        for (m, n) in counts.iter().take(5).enumerate() {
            assert!(*n > 0, "the terrain shows material {m}");
        }
        assert_eq!(counts[5] > 0, std::ptr::eq(oracle, &stamped));
    }
}

/// A lone marker voxel anchors the prefab whose id the rule holds; nothing else is touched.
const MARKER: MaterialId = 9;

struct AtMarker {
    prefab: u64,
}

impl Decoration for AtMarker {
    const REACH: u8 = 1;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }

    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        (n.material() == MARKER).then_some((self.prefab, Rot::IDENTITY))
    }
}

#[test]
fn an_anchored_prefab_crosses_a_chunk_edge_whole() {
    // A 5 x 5 x 5 prefab, cell (x, y, z) of material 10 + x + 5 y + 25 z, anchored at the
    // marker (62, 10, 20): two voxels from the x = 64 edge, so x = 62, 63 lie in chunk
    // (0, 0, 0) and x = 64..=66 in chunk (1, 0, 0), which finds the anchor through its halo.
    let block = Prefab::from_fn([5, 5, 5], |l| {
        Some(10 + (l[0] + 5 * l[1] + 25 * l[2]) as MaterialId)
    });
    let mut table = PrefabRegistry::new();
    let id = table.register(std::sync::Arc::new(block)).unwrap();
    let anchor = [62, 10, 20];
    let world = FnSource(move |v: [i32; 3]| if v == anchor { MARKER } else { AIR });
    let source = DecoratedSource::new(world, AtMarker { prefab: id }, 3)
        .with_prefabs(table)
        .unwrap();
    let (a, b) = (ChunkCoord([0, 0, 0]), ChunkCoord([1, 0, 0]));
    let forward = [(a, generate(&source, a)), (b, generate(&source, b))];
    let backward = [(b, generate(&source, b)), (a, generate(&source, a))];
    for (c, chunk) in &backward {
        let same = &forward.iter().find(|(f, _)| f == c).unwrap().1;
        assert_eq!(chunk_hash(chunk), chunk_hash(same), "chunk {:?}", c.0);
    }
    let mut written = [0u32; 2];
    for (i, (c, chunk)) in forward.iter().enumerate() {
        for (v, m) in voxels(*c, chunk) {
            let l = [0, 1, 2].map(|k| v[k] - anchor[k]);
            if l.iter().all(|c| (0..5).contains(c)) {
                assert_eq!(
                    m,
                    10 + (l[0] + 5 * l[1] + 25 * l[2]) as MaterialId,
                    "voxel {v:?}"
                );
                written[i] += 1;
            } else {
                assert_eq!(m, AIR, "voxel {v:?}");
            }
        }
    }
    assert_eq!(written, [2 * 25, 3 * 25]);
    assert_eq!(written[0] + written[1], 125);
}

/// Reads 16 voxels each way; keeps every voxel.
struct Wide;

impl Decoration for Wide {
    const REACH: u8 = 16;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }
}

#[test]
fn a_prefab_over_the_reach_is_refused() {
    let table = |size: [u32; 3]| {
        let mut t = PrefabRegistry::new();
        let id = t
            .register(std::sync::Arc::new(Prefab::uniform(size, STONE)))
            .unwrap();
        (t, id)
    };
    let (long, id) = table([3, 17, 2]);
    let refused = DecoratedSource::new(UniformSource(AIR), MossTop, 0).with_prefabs(long);
    assert_eq!(
        refused.err(),
        Some(DecorateError::ExtentOverReach {
            id,
            size: [3, 17, 2]
        })
    );

    // 16 on every axis is in reach; with a reach of 16 the box grows 15 + 16 = 31 on the
    // minus side, under the cap of 32.
    let (cube, _) = table([16, 16, 16]);
    let wide = DecoratedSource::new(UniformSource(AIR), Wide, 0)
        .with_prefabs(cube.clone())
        .unwrap();
    assert_eq!(
        wide.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-31; 3]), [64 + 31 + 16; 3])
    );
    // A second pass of reach 6 that anchors too: its region (back 15) and reach (6), then
    // the first pass's reach (16), 37 past the minus side.
    let over = DecoratedSource::new(UniformSource(AIR), Wide, 0)
        .then(StainBelowMoss)
        .with_prefabs(cube);
    assert_eq!(over.err(), Some(DecorateError::HaloOverCap { halo: 37 }));
}

#[test]
fn the_default_halo_agrees_with_the_direct_one() {
    let reach = i32::from(Mixed::REACH);
    let f = noise_terrain(0xD1CE, -64 - reach, 192 + reach);
    let direct = DecoratedSource::new(FnSource(f), Mixed, 9);
    let default = DecoratedSource::new(DefaultHalo(FnSource(f)), Mixed, 9);
    for c in ChunkExtent::new([0, 0, 0], [2, 2, 2]).coords() {
        let mut a = Halo::around(c, Mixed::REACH);
        let mut b = Halo::around(c, Mixed::REACH);
        FnSource(f).halo(&mut a);
        DefaultHalo(FnSource(f)).halo(&mut b);
        assert!(a == b, "the halos of chunk {:?} differ", c.0);
        assert_eq!(
            chunk_hash(&generate(&direct, c)),
            chunk_hash(&generate(&default, c)),
            "chunk {:?}",
            c.0
        );
    }
}

/// A hand-built neighbourhood box `[-10, 30)³`: a ledge of stone at `x` and `z` in `0..=10` and `0..=5`, air
/// elsewhere.
fn ledge_box() -> Halo {
    let mut h = Halo::with_box(VoxelCoord([-10, -10, -10]), [40, 40, 40]);
    h.fill_with(|v| {
        if (0..=10).contains(&v[0]) && (0..=5).contains(&v[2]) {
            STONE
        } else {
            AIR
        }
    });
    h
}

#[test]
fn the_helpers_read_the_neighborhood() {
    let h = ledge_box();
    let at = |v: [i32; 3]| Neighborhood::new(&h, 6, 3, VoxelCoord(v));

    // The ledge's last stone voxel toward +x, and one voxel back.
    assert!(at([10, 10, 5]).lip(Face::PosX));
    assert!(!at([9, 10, 5]).lip(Face::PosX), "its +x neighbour is stone");
    assert!(
        !at([10, 10, 5]).lip(Face::NegX),
        "its -x neighbour is stone"
    );
    assert!(!at([11, 10, 5]).lip(Face::PosX), "air is no lip");
    assert!(at([10, 10, 5]).exposed(Face::PosX));
    assert!(at([10, 10, 5]).exposed(Face::PosZ));
    assert!(!at([10, 10, 5]).exposed(Face::NegX));
    assert!(!at([10, 10, 4]).exposed(Face::PosZ));

    // The top at z = 5 has 6 voxels of air above it; one voxel down, stone is above.
    assert!(at([5, 10, 5]).sky_above(6));
    assert!(!at([5, 10, 4]).sky_above(1));

    // Above the ledge's top, the ground is 4 voxels down; beside it there is none in reach.
    assert_eq!(at([5, 10, 9]).below_solid(6), Some(4));
    assert_eq!(at([5, 10, 9]).below_solid(3), None);
    assert_eq!(at([5, 10, 6]).below_solid(1), Some(1));
    assert_eq!(at([13, 10, 9]).below_solid(6), None);

    let noise = svet_world::hash::ValueNoise::new(11, 3);
    assert_eq!(at([7, 8, 9]).noise(&noise), noise.sample([7, 8, 9]));
    assert_eq!(at([7, 8, 9]).hash(1), at([7, 8, 9]).hash(1));
    assert_ne!(at([7, 8, 9]).hash(1), at([7, 8, 9]).hash(2));
    assert_ne!(at([7, 8, 9]).hash(1), at([7, 8, 10]).hash(1));
    assert_ne!(
        at([7, 8, 9]).hash(1),
        Neighborhood::new(&h, 6, 4, VoxelCoord([7, 8, 9])).hash(1),
        "the seed moves the hash"
    );
}

const STAIN: MaterialId = 5;

/// Stone with an air face toward +x at most 6 voxels below a moss voxel of its column becomes
/// stain (on the coarse grid, the cells of 6 voxels).
struct StainBelowMoss;

impl Decoration for StainBelowMoss {
    const REACH: u8 = 6;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        let below_moss = (1..=n.cells(6)).any(|k| n.get([0, 0, k]) == MOSS);
        if m == STONE && n.exposed(Face::PosX) && below_moss {
            STAIN
        } else {
            m
        }
    }
}

#[test]
fn a_stain_runs_down_from_a_ledge() {
    // Ground below z = 58; a block at x in [40, 64), y in [20, 40), z in [58, 69) on it. The
    // block's +x face (x = 63) shows 11 stone voxels per column, z = 58..=68, and crosses the
    // z = 64 chunk boundary: the moss at z = 68 is in the upper chunks, stains down to z = 62
    // reach the lower ones.
    let world = FnSource(|v: [i32; 3]| {
        let block =
            (40..64).contains(&v[0]) && (20..40).contains(&v[1]) && (58..69).contains(&v[2]);
        if v[2] < 58 || block { STONE } else { AIR }
    });
    let source = DecoratedSource::new(world, MossTop, 5).then(StainBelowMoss);
    let mut stains = 0;
    for c in ChunkExtent::new([0, 0, 0], [2, 2, 2]).coords() {
        let chunk = generate(&source, c);
        for (v, m) in voxels(c, &chunk) {
            let face = v[0] == 63 && (20..40).contains(&v[1]);
            if m == STAIN {
                assert!(face && (62..=67).contains(&v[2]), "stain at {v:?}");
                stains += 1;
            }
            if face && (58..=61).contains(&v[2]) {
                assert_eq!(m, STONE, "under the stains at {v:?}");
            }
            if face && v[2] == 68 {
                assert_eq!(m, MOSS, "the top at {v:?}");
            }
        }
    }
    assert_eq!(stains, 20 * 6);
}

/// Counts its calls; otherwise every voxel keeps its material.
struct Counting(std::sync::atomic::AtomicU64);

impl Decoration for Counting {
    const REACH: u8 = 8;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        n.material()
    }
}

#[test]
fn a_uniform_neighborhood_is_never_visited() {
    // Stone over chunks [0, 2)³ but one air brick, voxels [56, 64)³: the last brick of chunk
    // (0, 0, 0), at the corner it shares with the seven others. A brick's box grown by the
    // reach of 8 meets the pocket exactly when the brick is the pocket or one of its 26
    // neighbours (a brick two away starts 9 voxels past the pocket), so 27 bricks of 512
    // voxels are decided, spread over all 8 chunks.
    let pocket = |v: [i32; 3]| v.iter().all(|c| (56..64).contains(c));
    let world = FnSource(move |v: [i32; 3]| if pocket(v) { AIR } else { STONE });
    let source = DecoratedSource::new(world, Counting(0.into()), 0);
    for c in ChunkExtent::new([0, 0, 0], [2, 2, 2]).coords() {
        let chunk = generate(&source, c);
        for (v, m) in voxels(c, &chunk) {
            assert_eq!(m, if pocket(v) { AIR } else { STONE }, "voxel {v:?}");
        }
    }
    let calls = source.rule().0.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(calls, 27 * 512);
}

/// The cells of clip chunk `at` from `source`'s coarse path, as a clip chunk.
fn coarse(source: &impl WorldSource, at: ClipCoord) -> ClipChunk {
    let mut out = Chunk::default();
    match source.coarse_chunk(at, MipRule::Half, &mut out) {
        ClipFill::Cells => ClipChunk::Cells(Box::new(out)),
        ClipFill::Uniform(m) => ClipChunk::Uniform(m),
        ClipFill::Unsupported => panic!("{at:?} has no coarse answer"),
    }
}

/// The `Half` downsample of `source`'s full detail over clip chunk `at`.
fn downsampled(source: &impl WorldSource, at: ClipCoord) -> ClipChunk {
    let mut out = Chunk::default();
    downsample_clip(at, MipRule::Half, source, &mut out);
    ClipChunk::Cells(Box::new(out))
}

#[test]
fn a_coarse_slab_has_a_moss_top() {
    // Stone below z = 60 under air, inside chunk z = 0 so the moss voxels (z = 59) are not on
    // a chunk face. As the level-1 clip chunk over chunks [0, 2)³: cell z is voxels 2 z and
    // 2 z + 1, centre-sampled at 2 z + 1, so cells z < 30 are stone and the moss rule (reach
    // 1, one cell) mosses the 64 x 64 cells at z = 29. The downsample of the decorated voxels
    // agrees: a cell at z = 29 holds stone at z = 58 (covered) and moss at z = 59 (exposed),
    // and the exposed majority is moss.
    let slab = FnSource(|v: [i32; 3]| if v[2] < 60 { STONE } else { AIR });
    let source = DecoratedSource::new(slab, MossTop, 1);
    let at = ClipCoord::new(1, [0, 0, 0]);
    for (half, clip) in [
        ("coarse", coarse(&source, at)),
        ("downsample", downsampled(&source, at)),
    ] {
        let mut moss = 0;
        for z in 0..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let want = match z {
                        29 => MOSS,
                        z if z < 29 => STONE,
                        _ => AIR,
                    };
                    let m = clip.cell([x, y, z]);
                    assert_eq!(m, want, "{half}: cell {:?}", [x, y, z]);
                    moss += u32::from(m == MOSS);
                }
            }
        }
        assert_eq!(moss, 64 * 64, "{half}");
    }
    // A clip chunk whose halo is all one material is answered as that material.
    let below = coarse(&source, ClipCoord::new(1, [0, 0, -1]));
    assert_eq!(below, ClipChunk::Uniform(STONE));
}

/// The level-1 grid's 2 x 2 x 1 clip chunks over the Phase 1 terrain's 4 x 4 x 2 chunks.
fn noise_region() -> [ClipCoord; 4] {
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]].map(|c| ClipCoord::new(1, c))
}

#[test]
fn coarse_decoration_sits_within_a_cell_of_the_downsample() {
    let reach = i32::from(Mixed::REACH);
    let f = noise_terrain(0x5EED, -reach, 256 + reach);
    let source = DecoratedSource::new(FnSource(f), Mixed, 42);
    // Both answers as one 128 x 128 x 64 array of cells.
    let (mut coarse_cells, mut down) = (
        Halo::with_box(VoxelCoord([0; 3]), [128, 128, 64]),
        Halo::with_box(VoxelCoord([0; 3]), [128, 128, 64]),
    );
    for at in noise_region() {
        let (c, d) = (coarse(&source, at), downsampled(&source, at));
        let base = at.chunk.0.map(|v| v * 64);
        for z in 0..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let v = VoxelCoord([base[0] + x, base[1] + y, base[2] + z]);
                    coarse_cells.set(v, c.cell([x, y, z]));
                    down.set(v, d.cell([x, y, z]));
                }
            }
        }
    }
    let inside = |v: [i32; 3]| down.contains(VoxelCoord(v));
    let around = |v: [i32; 3]| {
        (-1..=1).flat_map(move |dz| {
            (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| [v[0] + dx, v[1] + dy, v[2] + dz]))
        })
    };
    let solid = |v: [i32; 3]| down.get(VoxelCoord(v)) != AIR;
    // A cell where the downsample changes between solid and air: a 26-neighbour differs.
    let change = |v: [i32; 3]| around(v).any(|n| inside(n) && solid(n) != solid(v));
    let (mut differ, mut exposed, mut exposed_differ) = (0u64, 0u64, 0u64);
    for z in 0..64 {
        for y in 0..128 {
            for x in 0..128 {
                let v = [x, y, z];
                let (c, d) = (coarse_cells.get(VoxelCoord(v)), down.get(VoxelCoord(v)));
                let is_exposed = d != AIR
                    && [[1, 0, 0], [0, 1, 0], [0, 0, 1]].iter().any(|o| {
                        [-1, 1].iter().any(|s| {
                            let n = [0, 1, 2].map(|k| v[k] + s * o[k]);
                            inside(n) && !solid(n)
                        })
                    });
                exposed += u64::from(is_exposed);
                if c == d {
                    continue;
                }
                differ += 1;
                exposed_differ += u64::from(is_exposed);
                assert!(
                    around(v).any(|n| inside(n) && change(n)),
                    "cell {v:?}: coarse {c}, downsample {d}, no solid-air change within a cell"
                );
            }
        }
    }
    println!(
        "cells differing {differ}; exposed cells {exposed}, of them differing {exposed_differ} \
         ({:.1} %)",
        exposed_differ as f64 * 100.0 / exposed as f64
    );
    assert!(differ > 0 && exposed > 0);
}

#[test]
fn the_coarse_answer_is_the_same_in_any_order() {
    let reach = i32::from(Mixed::REACH);
    let f = noise_terrain(0x5EED, -reach, 256 + reach);
    let source = DecoratedSource::new(FnSource(f), Mixed, 42).then(StainBelowMoss);
    let hash = |at: ClipCoord| {
        let mut out = Chunk::default();
        assert_eq!(
            source.coarse_chunk(at, MipRule::Half, &mut out),
            ClipFill::Cells
        );
        (at, chunk_hash(&out))
    };
    let region = noise_region();
    let ascending: Vec<_> = region.iter().map(|&at| hash(at)).collect();
    let mut descending: Vec<_> = region.iter().rev().map(|&at| hash(at)).collect();
    descending.reverse();
    // One clip chunk a thread; the hashes are compared by coordinate.
    // determinism: results independent of thread order, asserted here
    let threaded: Vec<_> = std::thread::scope(|s| {
        let workers: Vec<_> = region.iter().map(|&at| s.spawn(move || hash(at))).collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    assert_eq!(ascending, descending);
    assert_eq!(ascending, threaded);
    let distinct: std::collections::BTreeSet<_> = ascending.iter().map(|(_, h)| h).collect();
    assert_eq!(distinct.len(), 4, "the four clip chunks differ");
}

#[test]
fn the_default_coarse_halo_reads_the_neighbors() {
    // PlaneBoxSource keeps the default: ground 3 below z = 0, a box of 5 straddling the faces
    // of the level-1 clip chunk at the origin, which spans voxels [0, 128).
    let s = PlaneBoxSource::new(3).with_box([120, 0, 0], [136, 16, 16], 5);
    let at = ClipCoord::new(1, [0, 0, 0]);
    let mut halo = Halo::around(at.chunk, 2);
    assert_eq!(s.coarse_halo(at, MipRule::Half, &mut halo), ClipFill::Cells);
    for (c, cells) in [([0, 0, 0], at), ([1, 0, 0], ClipCoord::new(1, [1, 0, 0]))] {
        let clip = coarse(&s, cells);
        for cell in [[60, 3, 3], [63, 7, 7], [0, 0, 0], [1, 5, 2], [10, 10, 10]] {
            let v = [0, 1, 2].map(|k| c[k] * 64 + cell[k]);
            if halo.contains(VoxelCoord(v)) {
                assert_eq!(halo.get(VoxelCoord(v)), clip.cell(cell), "cell {v:?}");
            }
        }
    }
    assert_eq!(
        halo.get(VoxelCoord([65, 3, 3])),
        5,
        "the box across the +x face"
    );
    assert_eq!(halo.get(VoxelCoord([65, 9, 3])), AIR, "past the box in y");
    assert_eq!(
        halo.get(VoxelCoord([3, 3, -1])),
        3,
        "the ground across the -z face"
    );
    let mut deep = Halo::around(ChunkCoord([0, 0, -3]), 2);
    let under = ClipCoord::new(1, [0, 0, -3]);
    assert_eq!(
        s.coarse_halo(under, MipRule::Half, &mut deep),
        ClipFill::Uniform(3)
    );
}

/// Keeps every voxel and reads the box a vine's anchor reads: one voxel below and beside, up
/// to 6 across and 16 up. Its anchors turn nothing. With `deep`, a stone voxel reads two below.
struct Hanging {
    deep: bool,
}

impl Decoration for Hanging {
    const REACH: u8 = 16;
    const READS: Reads = Reads::new([-1, -1, -1], [6, 6, 16]);
    const TURNS: Turns = Turns::None;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        if self.deep && n.material() == STONE {
            return n.get([0, 0, -2]);
        }
        n.material()
    }
}

/// A prefab of one material filling `size`, in a table of its own.
fn one_prefab(size: [u32; 3]) -> (PrefabRegistry, u64) {
    let mut t = PrefabRegistry::new();
    let id = t
        .register(std::sync::Arc::new(Prefab::uniform(size, MOSS)))
        .unwrap();
    (t, id)
}

#[test]
fn a_rule_reads_only_its_declared_box() {
    let (table, _) = one_prefab([6, 6, 16]);
    let s = DecoratedSource::new(UniformSource(AIR), Hanging { deep: false }, 0)
        .with_prefabs(table)
        .unwrap();
    assert_eq!(s.anchor_extents(), [[6, 6, 16], [0; 3]]);
    assert_eq!(
        s.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-6, -6, -16]), [76, 76, 96])
    );
    assert_eq!(s.second_input_box(ChunkCoord([0, 0, 0])), None);
}

/// Reads one voxel below and beside and up to 6 across and up, as moss over a top does; its
/// anchors turn nothing.
struct TopReader;

impl Decoration for TopReader {
    const REACH: u8 = 6;
    const READS: Reads = Reads::new([-1, -1, -1], [6, 6, 6]);
    const TURNS: Turns = Turns::None;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }
}

/// Reads its four sides and up to 10 above, as a stain does; anchors nothing.
struct SideReader;

impl Decoration for SideReader {
    const REACH: u8 = 10;
    const READS: Reads = Reads::new([-1, -1, 0], [1, 1, 10]);
    const ANCHORS: bool = false;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }
}

#[test]
fn a_second_pass_without_anchors_reads_only_its_box() {
    let (table, _) = one_prefab([7, 7, 4]);
    let s = DecoratedSource::new(UniformSource(AIR), TopReader, 0)
        .then(SideReader)
        .with_prefabs(table)
        .unwrap();
    assert_eq!(s.anchor_extents(), [[7, 7, 4], [0; 3]]);
    assert_eq!(
        s.inner_box(ChunkCoord([0, 0, 0])),
        (VoxelCoord([-7, -7, -4]), [78, 78, 84])
    );
    assert_eq!(
        s.second_input_box(ChunkCoord([0, 0, 0])),
        Some((VoxelCoord([-1, -1, 0]), [66, 66, 74]))
    );
}

/// Stone below `z = 4`, air above: a surface crossing chunk `(0, 0, 0)`.
fn floor(v: [i32; 3]) -> MaterialId {
    if v[2] < 4 { STONE } else { AIR }
}

#[test]
#[should_panic(expected = "outside the read box")]
fn a_read_past_the_box_panics() {
    let s = DecoratedSource::new(FnSource(floor), Hanging { deep: true }, 0);
    s.chunk(ChunkCoord([0, 0, 0]), &mut Chunk::default());
}

/// Anchors its prefab, a quarter turn about `z`, on every stone top, though it declares no
/// turns.
struct TurnsUndeclared {
    id: u64,
}

impl Decoration for TurnsUndeclared {
    const REACH: u8 = 1;
    const TURNS: Turns = Turns::None;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }

    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        (n.material() == STONE && n.exposed(Face::PosZ)).then_some((self.id, Rot::Z90))
    }
}

#[test]
#[should_panic(expected = "outside its rule's turns")]
fn an_undeclared_turn_panics() {
    let (table, id) = one_prefab([2, 2, 2]);
    let s = DecoratedSource::new(FnSource(floor), TurnsUndeclared { id }, 0)
        .with_prefabs(table)
        .unwrap();
    s.chunk(ChunkCoord([0, 0, 0]), &mut Chunk::default());
}

/// Hangs a column of moss `h` tall (2 to 5) under a marker at `(1, 1, h)` over the anchor,
/// across a 3 x 3 box of air under it; its sites are the markers, one offset per height.
struct UnderMarker {
    columns: [u64; 4],
}

impl UnderMarker {
    const TOPS: [[i8; 3]; 4] = [[1, 1, 2], [1, 1, 3], [1, 1, 4], [1, 1, 5]];
}

impl Decoration for UnderMarker {
    const REACH: u8 = 5;
    const READS: Reads = Reads::new([0, 0, 0], [2, 2, 5]);
    const TURNS: Turns = Turns::None;
    const SITE_OFFSETS: &'static [[i8; 3]] = &Self::TOPS;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        n.material()
    }

    fn site(&self, n: &Neighborhood<'_>) -> bool {
        n.material() == MARKER
    }

    fn anchors(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        (2..=5).find_map(|h| {
            let clear = (0..h).all(|z| (0..3).all(|y| (0..3).all(|x| n.get([x, y, z]) == AIR)));
            (n.get([1, 1, h]) == MARKER && clear)
                .then_some((self.columns[h as usize - 2], Rot::IDENTITY))
        })
    }
}

#[test]
fn sites_find_every_anchor() {
    let mut table = PrefabRegistry::new();
    let columns = [2, 3, 4, 5].map(|h| {
        let p = Prefab::from_fn([3, 3, h], |l| (l[0] == 1 && l[1] == 1).then_some(MOSS));
        table.register(std::sync::Arc::new(p)).unwrap()
    });
    // Stone under a seeded height, and markers at one in 127 voxels of the air over it.
    let ground = noise_terrain(5, -16, 144);
    let field = move |v: [i32; 3]| match ground(v) {
        AIR if svet_world::hash::hash3(77, v).is_multiple_of(127) => MARKER,
        m => m,
    };
    let rule = || UnderMarker { columns };
    let sites = DecoratedSource::new(FnSource(field), rule(), 4)
        .with_prefabs(table.clone())
        .unwrap();
    let every = DecoratedSource::new(FnSource(field), rule(), 4)
        .with_prefabs(table)
        .unwrap()
        .without_sites();
    let (mut found, mut calls, mut held) = (0, [0; 2], 0);
    for c in ChunkExtent::new([0, 0, 0], [2, 1, 2]).coords() {
        let (min, size) = sites.inner_box(c);
        let mut halo = Halo::with_box(min, size);
        sites.inner().halo(&mut halo);
        let (mut a, mut b) = (Chunk::default(), Chunk::default());
        let ka = sites.chunk_from_halo(c, &halo, &mut a).passes[0];
        let kb = every.chunk_from_halo(c, &halo, &mut b).passes[0];
        assert_eq!(chunk_hash(&a), chunk_hash(&b), "chunk {:?}", c.0);
        assert_eq!(ka.anchors, kb.anchors, "chunk {:?}", c.0);
        assert!(ka.anchor_calls <= 4 * ka.sites, "chunk {:?}: {ka:?}", c.0);
        found += ka.anchors;
        calls = [calls[0] + ka.anchor_calls, calls[1] + kb.anchor_calls];
        held += ka.sites;
    }
    println!("{found} anchors, {held} sites, anchor calls {calls:?}");
    assert!(found > 100, "{found} anchors");
    assert!(calls[0] * 10 < calls[1], "anchor calls {calls:?}");
}

/// Counting wrapper around an inner source that tracks `coarse_chunk` and `coarse_halo` calls.
struct CountingCoarse<S> {
    inner: S,
    coarse_chunks: std::sync::atomic::AtomicUsize,
    coarse_halos: std::sync::atomic::AtomicUsize,
}

impl<S: WorldSource> WorldSource for CountingCoarse<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.inner.chunk(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.coarse_chunks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.coarse_chunk(at, rule, out)
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.coarse_halos
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.coarse_halo(at, rule, out)
    }
}

/// Decoration capped at `MAX_COARSE_LEVEL = 3` that counts every `decide` call.
struct CappedRule(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Decoration for CappedRule {
    const REACH: u8 = 2;
    const MAX_COARSE_LEVEL: u8 = 3;
    const ANCHORS: bool = false;

    fn decide(&self, n: &Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n.material() == STONE && n.exposed(Face::PosZ) {
            MOSS
        } else {
            n.material()
        }
    }
}

/// ADR-0150 / Plan 0212 Phase 3: `DecoratedSource::{coarse_chunk, coarse_halo}` delegates
/// directly to `self.inner` without calling `decide` or allocating `Halo` buffers when
/// `at.level > MAX_COARSE_LEVEL`.
#[test]
fn max_coarse_level_delegates_without_halo_allocation() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let decides1 = Arc::new(AtomicUsize::new(0));
    let decides2 = Arc::new(AtomicUsize::new(0));
    let inner = CountingCoarse {
        inner: PlaneBoxSource::new(STONE).with_box([0, 0, 0], [32, 32, 32], STONE),
        coarse_chunks: AtomicUsize::new(0),
        coarse_halos: AtomicUsize::new(0),
    };
    let deco = DecoratedSource::new(inner, CappedRule(Arc::clone(&decides1)), 7)
        .then(CappedRule(Arc::clone(&decides2)));

    // At L3 (`<= MAX_COARSE_LEVEL`): `coarse_chunk` reads `inner.coarse_halo` and runs `decide`.
    let at3 = ClipCoord::new(3, [0, 0, 0]);
    let mut out3 = Chunk::default();
    assert_eq!(
        deco.coarse_chunk(at3, MipRule::Half, &mut out3),
        ClipFill::Cells
    );
    assert!(decides1.load(Ordering::Relaxed) > 0);
    assert!(decides2.load(Ordering::Relaxed) > 0);
    assert_eq!(deco.inner().coarse_halos.load(Ordering::Relaxed), 1);

    // At L4 and L5 (`> MAX_COARSE_LEVEL`): `coarse_chunk` delegates straight to
    // `inner.coarse_chunk` (0 `inner.coarse_halo` calls, 0 `decide` calls), and `coarse_halo`
    // delegates straight to `inner.coarse_halo` (0 `decide` calls).
    for level in 4..=svet_world::lod::CLIP_LEVELS {
        decides1.store(0, Ordering::Relaxed);
        decides2.store(0, Ordering::Relaxed);
        deco.inner().coarse_chunks.store(0, Ordering::Relaxed);
        deco.inner().coarse_halos.store(0, Ordering::Relaxed);
        let at = ClipCoord::new(level, [0, 0, 0]);
        let (mut got, mut want) = (Chunk::default(), Chunk::default());
        let fg = deco.coarse_chunk(at, MipRule::Half, &mut got);
        let fw = deco
            .inner()
            .inner
            .coarse_chunk(at, MipRule::Half, &mut want);
        assert_eq!(fg, fw, "L{level} fill matches inner");
        assert_eq!(got, want, "L{level} cells match inner");
        assert_eq!(
            decides1.load(Ordering::Relaxed),
            0,
            "L{level} pass1 skipped"
        );
        assert_eq!(
            decides2.load(Ordering::Relaxed),
            0,
            "L{level} pass2 skipped"
        );
        assert_eq!(
            deco.inner().coarse_chunks.load(Ordering::Relaxed),
            1,
            "L{level} direct chunk"
        );
        assert_eq!(
            deco.inner().coarse_halos.load(Ordering::Relaxed),
            0,
            "L{level} zero halo"
        );

        let mut got_h = Halo::around(at.chunk, 2);
        let mut want_h = Halo::around(at.chunk, 2);
        let fhg = deco.coarse_halo(at, MipRule::Half, &mut got_h);
        let fhw = deco
            .inner()
            .inner
            .coarse_halo(at, MipRule::Half, &mut want_h);
        assert_eq!(fhg, fhw, "L{level} halo fill matches inner");
        for z in 0..8 {
            for y in 0..8 {
                for x in 0..8 {
                    let v = VoxelCoord([x, y, z]);
                    assert_eq!(got_h.get(v), want_h.get(v), "L{level} halo cell {v:?}");
                }
            }
        }
        assert_eq!(
            decides1.load(Ordering::Relaxed),
            0,
            "L{level} halo pass1 skipped"
        );
        assert_eq!(
            decides2.load(Ordering::Relaxed),
            0,
            "L{level} halo pass2 skipped"
        );
        assert_eq!(
            deco.inner().coarse_halos.load(Ordering::Relaxed),
            1,
            "L{level} direct halo"
        );
    }
}
