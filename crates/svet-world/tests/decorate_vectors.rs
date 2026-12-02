//! The decoration pass's fixed vectors: a seeded terrain, two passes that use every
//! neighbourhood helper and an anchored prefab, and the expected per-chunk hashes at full
//! detail and at level 1. The whole path is integer (the terrain, the rules, the hash, FNV-1a
//! over little-endian bytes), so the same constants hold on every platform; CI asserts them on
//! its Linux and Windows arms.

use svet_world::decorate::chunk_hash;
use svet_world::hash::ValueNoise;
use svet_world::*;

const STONE: MaterialId = 1;
const MOSS: MaterialId = 2;
const LICHEN: MaterialId = 3;
const SPILL: MaterialId = 4;
const STAIN: MaterialId = 5;
const SPROUT: MaterialId = 6;

const SEED: u64 = 0x0113_DEC0;

/// A heightfield of seeded value noise: stone below `64 + noise >> 10` (heights 32 to 95),
/// air above, so the surface crosses the `z = 64` chunk face. Heights over `[lo, hi)` in x and
/// y are tabulated once; outside the table the noise is sampled directly.
fn terrain(lo: i32, hi: i32) -> impl Fn([i32; 3]) -> MaterialId + Sync + Copy {
    let noise = ValueNoise::new(SEED, 4);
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

const SIDES: [Face; 4] = [Face::NegX, Face::PosX, Face::NegY, Face::PosY];

/// Pass 1 (reach 3): a stone top under open sky becomes moss unless its hash says bare; a
/// ledge's lip becomes spill, another exposed side lichen; air two voxels over the ground
/// sprouts where the noise is positive; a tuft is anchored on one in 61 mossed tops.
struct Growth {
    noise: ValueNoise,
    tuft: u64,
}

impl Growth {
    fn mossed(n: &Neighbourhood<'_>) -> bool {
        n.material() == STONE && n.sky_above(3) && !n.hash(1).is_multiple_of(8)
    }
}

impl Decoration for Growth {
    const REACH: u8 = 3;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if m == STONE {
            if Self::mossed(n) {
                MOSS
            } else if SIDES.into_iter().any(|f| n.lip(f)) {
                SPILL
            } else if SIDES.into_iter().any(|f| n.exposed(f)) {
                LICHEN
            } else {
                m
            }
        } else if m == AIR && n.below_solid(3) == Some(n.cells(2) as u8) && n.noise(&self.noise) > 0
        {
            SPROUT
        } else {
            m
        }
    }

    fn anchors(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> Option<(u64, Rot)> {
        (Self::mossed(n) && n.hash(2).is_multiple_of(61))
            .then(|| (self.tuft, Rot::from_index((n.hash(3) % 24) as u8).unwrap()))
    }
}

/// Pass 2 (reach 4): lichen or stone with an exposed side, at most 4 voxels below moss in its
/// column, becomes stain.
struct Stain;

impl Decoration for Stain {
    const REACH: u8 = 4;

    fn decide(&self, n: &Neighbourhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        let below_moss = (1..=n.cells(4)).any(|k| n.get([0, 0, k]) == MOSS);
        if (m == STONE || m == LICHEN) && SIDES.into_iter().any(|f| n.exposed(f)) && below_moss {
            STAIN
        } else {
            m
        }
    }
}

/// A 2 x 2 x 4 prefab, a material per cell from 10 up, the cells with `x == y` below the top
/// masked out.
fn tuft() -> Prefab {
    Prefab::from_fn([2, 2, 4], |l| {
        (l[0] != l[1] || l[2] == 3).then(|| 10 + (l[0] + 2 * l[1] + 4 * l[2]) as MaterialId)
    })
}

fn source()
-> DecoratedSource<FnSource<impl Fn([i32; 3]) -> MaterialId + Sync + Copy>, Growth, Stain> {
    let margin = 3 + 4 + 4;
    let f = terrain(-64 - margin, 128 + 64 + margin);
    let mut table = PrefabRegistry::new();
    let tuft = table.register(std::sync::Arc::new(tuft())).unwrap();
    let growth = Growth {
        noise: ValueNoise::new(SEED ^ 1, 3),
        tuft,
    };
    DecoratedSource::new(FnSource(f), growth, SEED)
        .then(Stain)
        .with_prefabs(table)
        .unwrap()
}

/// The full-detail chunks `[0, 2)³`, ascending `(z, y, x)`, and their [`chunk_hash`]es
/// (blessed on Linux).
const CHUNKS: [([i32; 3], u64); 8] = [
    ([0, 0, 0], 0x91327ca43416b66d),
    ([1, 0, 0], 0x336e204a7a3fec29),
    ([0, 1, 0], 0x408b4e2b1f6a5173),
    ([1, 1, 0], 0x0e93130d0290fb8f),
    ([0, 0, 1], 0x3e630eb359da21cc),
    ([1, 0, 1], 0x68c4edec794fd62c),
    ([0, 1, 1], 0xc85e80d7f1c9cb60),
    ([1, 1, 1], 0x1f40279e7c1b1db0),
];

/// Level-1 clip chunks: two over the surface and one under it (answered uniform). A uniform
/// answer hashes as its material id.
const CLIPS: [([i32; 3], u64); 3] = [
    ([0, 0, 0], 0x799d9428bfcb3622),
    ([-1, 0, 0], 0x581a8586c91e21ff),
    ([0, 0, -1], STONE as u64),
];

#[test]
fn the_decorated_hashes_match_the_vector() {
    let source = source();
    let mut got_chunks = Vec::new();
    let mut counts = std::collections::BTreeMap::<MaterialId, u64>::new();
    for (c, _) in CHUNKS {
        let mut out = Chunk::default();
        source.chunk(ChunkCoord(c), &mut out);
        got_chunks.push((c, chunk_hash(&out)));
        for b in out.bricks() {
            for i in 0..BRICK_VOXELS {
                *counts.entry(b.get(i)).or_default() += 1;
            }
        }
    }
    // The vector exercises every rule: each decoration material and the tuft's cells occur.
    println!("voxels by material: {counts:?}");
    for m in [MOSS, LICHEN, SPILL, STAIN, SPROUT] {
        assert!(counts.get(&m).is_some_and(|&k| k > 0), "no voxel of {m}");
    }
    assert!(counts.keys().any(|&m| m >= 10), "no tuft voxel");
    let mut got_clips = Vec::new();
    for (c, _) in CLIPS {
        let mut out = Chunk::default();
        let h = match source.coarse_chunk(ClipCoord::new(1, c), MipRule::Half, &mut out) {
            ClipFill::Cells => chunk_hash(&out),
            ClipFill::Uniform(m) => u64::from(m),
            ClipFill::Unsupported => panic!("{c:?} has no coarse answer"),
        };
        got_clips.push((c, h));
    }
    let show = |v: &[([i32; 3], u64)]| {
        v.iter()
            .map(|(c, h)| format!("    ({c:?}, {h:#018x}),\n"))
            .collect::<String>()
    };
    println!("chunks:\n{}clips:\n{}", show(&got_chunks), show(&got_clips));
    assert_eq!(got_chunks, CHUNKS);
    assert_eq!(got_clips, CLIPS);
}

/// [`DecoratedSource::chunk_from_halo`] over a halo the inner source built for
/// [`DecoratedSource::inner_box`] is [`WorldSource::chunk`]'s chunk, and its count of changed
/// voxels is the voxels whose material differs from the inner source's chunk.
#[test]
fn chunk_from_halo_is_chunk() {
    let source = source();
    let mut decided = [0u64; 2];
    for (c, _) in CHUNKS {
        let coord = ChunkCoord(c);
        let (min, size) = source.inner_box(coord);
        // Pass 2's anchor region (extent 4, back 3) grown by its reach 4, then pass 1's 3:
        // 10 voxels on the minus side, 4 + 3 on the plus side.
        assert_eq!(min.0, coord.min_voxel().0.map(|c| c - 10), "chunk {c:?}");
        assert_eq!(size, [64 + 10 + 7; 3], "chunk {c:?}");
        let mut halo = Halo::with_box(min, size);
        source.inner().halo(&mut halo);
        let mut from_halo = Chunk::default();
        let counts = source.chunk_from_halo(coord, &halo, &mut from_halo);
        let mut whole = Chunk::default();
        source.chunk(coord, &mut whole);
        assert_eq!(chunk_hash(&from_halo), chunk_hash(&whole), "chunk {c:?}");
        let mut plain = Chunk::default();
        source.inner().chunk(coord, &mut plain);
        let differ: u64 = (0..CHUNK_BRICKS)
            .map(|s| {
                (0..BRICK_VOXELS)
                    .filter(|&i| plain.brick(s).get(i) != whole.brick(s).get(i))
                    .count() as u64
            })
            .sum();
        assert_eq!(counts.changed, differ, "chunk {c:?}");
        // Pass 2 decides whole bricks of the chunk; pass 1 the tiles of pass 2's input, whose
        // edge tiles the box clips.
        let [p1, p2] = counts.passes;
        assert_eq!(p2.decides, p2.tiles_decided * BRICK_VOXELS as u64, "pass 2");
        assert!(
            p1.decides <= p1.tiles_decided * BRICK_VOXELS as u64,
            "pass 1"
        );
        for (k, p) in counts.passes.iter().enumerate() {
            decided[k] += p.decides;
        }
    }
    assert!(
        decided.iter().all(|&d| d > 0),
        "both passes decide: {decided:?}"
    );
}
