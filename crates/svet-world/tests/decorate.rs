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
