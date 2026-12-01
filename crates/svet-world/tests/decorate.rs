//! The decoration pass: rules over a halo of inner voxels, pull-style, the same in any chunk
//! order.

use svet_world::decorate::{chunk_hash, order_check};
use svet_world::hash::ValueNoise;
use svet_world::*;

const STONE: MaterialId = 1;
const MOSS: MaterialId = 2;
const LICHEN: MaterialId = 3;
const DAMP: MaterialId = 4;

/// Stone with air directly above becomes moss; everything else stays.
struct MossTop;

impl Decoration for MossTop {
    const REACH: u8 = 1;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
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

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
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
        } else if n.get([0, 0, 2]) == AIR {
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

#[test]
fn decoration_is_the_same_in_any_chunk_order() {
    // Chunks [0, 4) x [0, 4) x [0, 2): voxels 0..256 in x and y, 0..128 in z.
    let reach = i32::from(Mixed::REACH);
    let f = noise_terrain(0x5EED, -reach, 256 + reach);
    let extent = ChunkExtent::new([0, 0, 0], [4, 4, 2]);
    let source = DecoratedSource::new(FnSource(f), Mixed, 42);
    order_check(extent, &source, 4).unwrap();

    // The oracle: the whole extent and its reach in one array, decided voxel by voxel.
    let mut all = Halo::with_box(
        VoxelCoord([-reach; 3]),
        [256 + 2 * reach, 256 + 2 * reach, 128 + 2 * reach],
    );
    all.fill_with(f);
    let mut counts = [0u64; 5];
    for c in extent.coords() {
        let chunk = generate(&source, c);
        for (v, m) in voxels(c, &chunk) {
            let n = Neighbourhood::new(&all, Mixed::REACH, 42, VoxelCoord(v));
            assert_eq!(m, Mixed.decide(&n, VoxelCoord(v)), "voxel {v:?}");
            counts[m as usize] += 1;
        }
    }
    println!("air, stone, moss, lichen, damp: {counts:?}");
    for (m, n) in counts.iter().enumerate() {
        assert!(*n > 0, "the terrain shows material {m}");
    }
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
        FnSource(f).halo(c, Mixed::REACH, &mut a);
        DefaultHalo(FnSource(f)).halo(c, Mixed::REACH, &mut b);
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
fn the_helpers_read_the_neighbourhood() {
    let h = ledge_box();
    let at = |v: [i32; 3]| Neighbourhood::new(&h, 6, 3, VoxelCoord(v));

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
        Neighbourhood::new(&h, 6, 4, VoxelCoord([7, 8, 9])).hash(1),
        "the seed moves the hash"
    );
}

const STAIN: MaterialId = 5;

/// Stone with an air face toward +x at most 6 voxels below a moss voxel of its column becomes
/// stain.
struct StainBelowMoss;

impl Decoration for StainBelowMoss {
    const REACH: u8 = 6;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if m == STONE && n.exposed(Face::PosX) && (1..=6).any(|k| n.get([0, 0, k]) == MOSS) {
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

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        n.material()
    }
}

#[test]
fn a_uniform_neighbourhood_is_never_visited() {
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
