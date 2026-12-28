use super::*;
use crate::coords::ChunkExtent;
use crate::material::{AIR, MaterialId};
use crate::source::FnSource;

const ROCK: MaterialId = 1;
const WOOD: MaterialId = 2;
const LEAF: MaterialId = 3;

/// Hills of rock: ground z of column `(x, y)`.
fn ground(x: i32, y: i32) -> i32 {
    20 + ((x * 7 + y * 3).rem_euclid(23) - 11) / 4
}

fn hills() -> FnSource<impl Fn([i32; 3]) -> MaterialId + Copy> {
    FnSource(|v: [i32; 3]| {
        if v[2] <= ground(v[0], v[1]) {
            ROCK
        } else {
            AIR
        }
    })
}

/// A small asymmetric "tree": a trunk of wood 3 tall on its anchor, a leaf arm toward +x.
fn sapling() -> Item {
    let p = Prefab::from_fn([7, 3, 6], |l| {
        let [x, y, z] = l.map(|v| v as i32);
        if x == 1 && y == 1 && z <= 3 {
            Some(WOOD)
        } else if z >= 3 && (1..7).contains(&x) && y >= 0 && z <= 4 {
            Some(LEAF)
        } else {
            None
        }
    });
    Item::new(Arc::new(p), [1, 1, 1], 1)
}

fn planted(density: u16) -> PlantedSource<impl WorldSource + Copy, Scattered<impl PlantSurface>> {
    let surface = move |_l: u8, xy: [i32; 2]| Some((ground(xy[0], xy[1]), density));
    let layer = Layer {
        cell_log2: 3,
        radius: 6,
        cross: vec![],
        items: vec![sapling()],
        mixes: Vec::new(),
    };
    PlantedSource::new(
        hills(),
        Scattered::new(5, vec![layer], surface).expect("layers"),
    )
}

/// A turned anchor is where [`Prefab::rotated`] moves the anchor's voxel, for every rotation.
#[test]
fn a_turned_anchor_follows_its_voxel() {
    let item = sapling();
    let size = item.prefab.size();
    for rot in Rot::all() {
        let r = item.prefab.rotated(rot);
        for l in [[0, 0, 0], [1, 1, 1], [6, 2, 5], [3, 0, 4]] {
            let d = rotate_local(rot, size, l);
            assert_eq!(r.get(d), item.prefab.get(l), "{rot:?} {l:?}");
        }
        let (p, a) = item.turned(rot);
        assert_eq!(p.materialize(), r);
        assert_eq!(p.size(), r.size());
        let s = r.size().map(|v| v as i32);
        for z in -1..=s[2] {
            for y in -1..=s[1] {
                for x in -1..=s[0] {
                    assert_eq!(p.get([x, y, z]), r.get([x, y, z]), "{rot:?}");
                }
            }
        }
        assert_eq!(a, rotate_local(rot, size, item.anchor));
    }
}

/// Density 0 everywhere gives the inner source's bytes exactly.
#[test]
fn density_zero_is_the_inner_source() {
    let source = planted(0);
    for c in ChunkExtent::new([-1, -1, 0], [1, 1, 1]).coords() {
        let (mut a, mut b) = (Chunk::default(), Chunk::default());
        source.chunk(c, &mut a);
        hills().chunk(c, &mut b);
        assert_eq!(a, b, "chunk {c:?}");
    }
    assert!(source.plants([-64, -64], [64, 64]).is_empty());
}

/// A surface's `turn` sets each survivor's turn or drops it: with turns forced to 1 every
/// plant is turned once and the survivors stand where the picked turns put them; refusing
/// the columns with odd x drops exactly those plants.
#[test]
fn the_surface_turns_or_refuses_a_plant() {
    struct Turned(i32);
    impl PlantSurface for Turned {
        fn sample(&self, _l: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
            Some((ground(xy[0], xy[1]), u16::MAX))
        }
        fn turn(&self, _l: u8, at: [i32; 3], _picked: u8) -> Option<u8> {
            match self.0 {
                0 => Some(1),
                _ => (at[0].rem_euclid(2) == 0).then_some(1),
            }
        }
    }
    let layer = || Layer {
        cell_log2: 3,
        radius: 6,
        cross: vec![],
        items: vec![sapling()],
        mixes: Vec::new(),
    };
    let picked = planted(u16::MAX).plants([-64, -64], [64, 64]);
    let all = PlantedSource::new(
        hills(),
        Scattered::new(5, vec![layer()], Turned(0)).expect("layers"),
    )
    .plants([-64, -64], [64, 64]);
    let even = PlantedSource::new(
        hills(),
        Scattered::new(5, vec![layer()], Turned(1)).expect("layers"),
    )
    .plants([-64, -64], [64, 64]);
    assert!(all.len() > 20, "{} plants", all.len());
    assert!(all.iter().all(|p| p.rot == z_turn(1)));
    let at = |v: &[Plant]| v.iter().map(|p| p.at).collect::<Vec<_>>();
    // The footprint box may differ under the turn at the query's edge; compare inside it.
    let inner = |v: &[Plant]| {
        v.iter()
            .filter(|p| (0..2).all(|k| (-40..40).contains(&p.at.0[k])))
            .map(|p| p.at)
            .collect::<Vec<_>>()
    };
    assert_eq!(inner(&all), inner(&picked));
    assert!(at(&even).iter().all(|a| a.0[0].rem_euclid(2) == 0));
    let kept: Vec<_> = at(&all)
        .into_iter()
        .filter(|a| a.0[0].rem_euclid(2) == 0)
        .collect();
    assert_eq!(at(&even), kept);
    assert!(kept.len() < all.len(), "some refused");
}

/// Every chunk equals a brute-force stamp of every plant into one array, whatever chunk asked
/// for the plants, and a plant's anchor stands on its ground with its trunk's wood there.
#[test]
fn a_chunk_is_the_brute_force_stamp() {
    let source = planted(u16::MAX);
    let ext = ChunkExtent::new([-1, -1, 0], [1, 1, 1]);
    let (lo, hi) = ([-64, -64, 0], [64, 64, 64]);
    let plants = source.plants([lo[0], lo[1]], [hi[0], hi[1]]);
    assert!(plants.len() > 100, "{} plants", plants.len());
    let n =
        |v: [i32; 3]| ((v[0] - lo[0]) + 128 * (v[1] - lo[1]) + 128 * 128 * (v[2] - lo[2])) as usize;
    let mut want = vec![AIR; 128 * 128 * 64];
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            for x in lo[0]..hi[0] {
                want[n([x, y, z])] = hills().0([x, y, z]);
            }
        }
    }
    for plant in &plants {
        assert_eq!(plant.at.0[2], ground(plant.at.0[0], plant.at.0[1]));
        let (p, plo, phi) = source.placed(plant);
        for z in plo[2]..=phi[2] {
            for y in plo[1]..=phi[1] {
                for x in plo[0]..=phi[0] {
                    let v = [x, y, z];
                    if (0..3).all(|k| (lo[k]..hi[k]).contains(&v[k]))
                        && let Some(m) = p.get([x - plo[0], y - plo[1], z - plo[2]])
                    {
                        want[n(v)] = m;
                    }
                }
            }
        }
    }
    for c in ext.coords() {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        let base = c.min_voxel().0;
        for z in 0..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let v = [base[0] + x, base[1] + y, base[2] + z];
                    assert_eq!(at(&chunk, v), want[n(v)], "voxel {v:?}");
                }
            }
        }
    }
}

/// The halo answers what the chunks hold.
#[test]
fn the_halo_is_the_chunks() {
    let source = planted(u16::MAX);
    let coord = ChunkCoord([0, 0, 0]);
    let mut direct = Halo::around(coord, 6);
    source.halo(&mut direct);
    let mut by_chunks = Halo::around(coord, 6);
    for c in ChunkExtent::new([-1, -1, -1], [2, 2, 2]).coords() {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        by_chunks.copy_chunk(c, &chunk);
    }
    assert!(direct == by_chunks);
}

/// A decoration rule reading an uneven box: 3 voxels down and 1 up, 2 toward -x, none in y.
struct Uneven;

impl crate::decorate::Decoration for Uneven {
    const REACH: u8 = 3;
    const READS: crate::decorate::Reads = crate::decorate::Reads::new([-2, 0, -3], [0, 0, 1]);
    const ANCHORS: bool = false;

    fn decide(&self, n: &crate::decorate::Neighborhood<'_>, _v: VoxelCoord) -> MaterialId {
        let m = n.material();
        if m == AIR && n.get([-2, 0, -3]) == LEAF {
            ROCK
        } else {
            m
        }
    }
}

/// Under a decoration pass the planted source answers the pass's shaped box
/// ([`crate::decorate::DecoratedSource::inner_box`], not a cube) directly: the halo equals the
/// chunks it meets copied over that box, and the chunk decorated from it is the decorated
/// source's chunk.
#[test]
fn the_shaped_halo_is_the_chunks() {
    let source = crate::decorate::DecoratedSource::new(planted(u16::MAX), Uneven, 3);
    let mut leaves = 0;
    for coord in [ChunkCoord([0, 0, 0]), ChunkCoord([1, -1, 0])] {
        let (min, size) = source.inner_box(coord);
        assert!(
            size[0] != size[1] || size[1] != size[2],
            "{size:?} is a cube"
        );
        let mut direct = Halo::with_box(min, size);
        source.inner().halo(&mut direct);
        let mut by_chunks = Halo::with_box(min, size);
        let lo = min.chunk().0;
        let hi = VoxelCoord([0, 1, 2].map(|k| min.0[k] + size[k] - 1))
            .chunk()
            .0;
        for c in ChunkExtent::new(lo, [0, 1, 2].map(|k| hi[k] + 1)).coords() {
            let mut chunk = Chunk::default();
            source.inner().chunk(c, &mut chunk);
            by_chunks.copy_chunk(c, &chunk);
        }
        assert!(direct == by_chunks, "chunk {coord:?}");
        leaves += (0..size[2])
            .flat_map(|z| (0..size[1]).flat_map(move |y| (0..size[0]).map(move |x| [x, y, z])))
            .filter(|l| direct.get(VoxelCoord([0, 1, 2].map(|k| min.0[k] + l[k]))) == LEAF)
            .count();
        let mut from_halo = Chunk::default();
        source.chunk_from_halo(coord, &direct, &mut from_halo);
        let mut whole = Chunk::default();
        source.chunk(coord, &mut whole);
        assert!(from_halo == whole, "chunk {coord:?}");
    }
    assert!(
        leaves > 100,
        "{leaves} leaf voxels: the plants reach the boxes"
    );
}

/// The material of world voxel `v` in `chunk` (which holds it).
fn at(chunk: &Chunk, v: [i32; 3]) -> MaterialId {
    let v = VoxelCoord(v);
    chunk.brick(v.brick_slot()).get(v.index_in_brick())
}

/// A source answering its chunks only: [`WorldSource::column`] is the default, through chunks.
struct Chunked<S>(S);

impl<S: WorldSource> WorldSource for Chunked<S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.0.chunk(coord, out);
    }
}

/// The sapling with a root drape grown in a disc of radius 12.
fn rooted(seed: u64) -> Item {
    use crate::fixed::{FIXED_HALF, FIXED_ONE};
    use crate::grow::{Disc, GrowSettings, Pipe, colonize};
    let disc = Disc {
        center: [0, 0, 0],
        radius: 12,
        thickness: 1,
    };
    let p = GrowSettings {
        root: [0, 0, 0],
        points: 60,
        influence: 6,
        kill: 2,
        step: 2 * FIXED_ONE,
        rounds: 60,
        tropism: [0, 0, 0],
    };
    let mut s = colonize(seed, &disc, p);
    s.radii(Pipe { tip: FIXED_HALF });
    sapling().with_drape(Drape {
        skeleton: s,
        material: 9,
        sink: 2,
        profile: DrapeProfile::Round,
    })
}

fn rooted_layer() -> Vec<Layer> {
    vec![Layer {
        cell_log2: 4,
        radius: 14,
        cross: vec![],
        items: vec![rooted(1), rooted(2)],
        mixes: Vec::new(),
    }]
}

/// With drapes, the chunks are equal ascending, descending, and over a source whose columns
/// are read through its chunks (the default `column`) rather than directly; the halo is the
/// chunks'.
#[test]
fn planting_is_the_same_with_drapes() {
    let surface = |_l: u8, xy: [i32; 2]| Some((ground(xy[0], xy[1]), u16::MAX));
    let direct = PlantedSource::new(
        hills(),
        Scattered::new(5, rooted_layer(), surface).expect("layers"),
    );
    let chunked = PlantedSource::new(
        Chunked(hills()),
        Scattered::new(5, rooted_layer(), surface).expect("layers"),
    );
    let coords = ChunkExtent::new([-1, -1, 0], [1, 1, 1]).coords();
    let build = |s: &dyn WorldSource, cs: &[ChunkCoord]| -> Vec<(ChunkCoord, Chunk)> {
        let mut v: Vec<_> = cs
            .iter()
            .map(|&c| {
                let mut chunk = Chunk::default();
                s.chunk(c, &mut chunk);
                (c, chunk)
            })
            .collect();
        v.sort_by_key(|(c, _)| *c);
        v
    };
    let up = build(&direct, &coords);
    let mut rev = coords.clone();
    rev.reverse();
    assert!(build(&direct, &rev) == up, "descending");
    assert!(build(&chunked, &coords) == up, "through the chunks");
    let roots: usize = up
        .iter()
        .map(|(c, chunk)| {
            let b = c.min_voxel().0;
            (0..64 * 64 * 64)
                .filter(|i| at(chunk, [b[0] + i % 64, b[1] + i / 64 % 64, b[2] + i / 4096]) == 9)
                .count()
        })
        .sum();
    assert!(roots > 500, "{roots} root voxels");
    let coord = ChunkCoord([0, 0, 0]);
    let mut halo = Halo::around(coord, 4);
    direct.halo(&mut halo);
    let mut by_chunks = Halo::around(coord, 4);
    for c in ChunkExtent::new([-1, -1, -1], [2, 2, 2]).coords() {
        let mut chunk = Chunk::default();
        direct.chunk(c, &mut chunk);
        by_chunks.copy_chunk(c, &chunk);
    }
    assert!(halo == by_chunks, "the halo with drapes");
}

/// A consumer's own planting: these plants of these items, listed for every box.
struct Listed(Vec<Item>, Vec<Plant>);

impl Planting for Listed {
    fn items(&self) -> &[Item] {
        &self.0
    }

    fn plants_near(&self, _lo: [i32; 2], _hi: [i32; 2], out: &mut Vec<Plant>) {
        out.extend_from_slice(&self.1);
    }
}

/// Every voxel of `b` is `a`'s through `expect`; the count of `a`'s non-air voxels.
fn remapped_of(a: &Chunk, b: &Chunk, expect: impl Fn(MaterialId) -> MaterialId) -> u64 {
    let mut n = 0;
    for slot in 0..crate::coords::CHUNK_BRICKS {
        for i in 0..crate::coords::BRICK_VOXELS {
            let (m, w) = (a.brick(slot).get(i), b.brick(slot).get(i));
            assert_eq!(w, expect(m), "slot {slot}, voxel {i}");
            n += u64::from(m != AIR);
        }
    }
    n
}

/// A plant stamped with remap `k` equals the unremapped stamp at every voxel, except the
/// voxels of a remap's `from` row, which hold its `to` row; under each of the four z turns, in
/// the chunks of its box and in its far copies' clip chunks at levels 1 to 3. A remap past
/// the list is none, and a scatter's plants wear every remap their item has, and only those.
#[test]
fn a_remap_changes_only_its_rows() {
    use crate::clip::{ClipCoord, ClipFill};
    use crate::mips::MipRule;
    use crate::source::UniformSource;
    const RED: MaterialId = 7;
    const BROWN: MaterialId = 8;
    let remaps = vec![vec![(LEAF, RED)], vec![(LEAF, BROWN), (WOOD, RED)]];
    // A tree large enough that its far copies keep cells at level 3.
    let p = Prefab::from_fn([24, 10, 20], |l| {
        let [x, y, z] = l.map(|v| v as i32);
        if (3..6).contains(&x) && (3..6).contains(&y) {
            Some(WOOD)
        } else if z >= 8 && (2..23).contains(&x) && y >= 1 {
            Some(LEAF)
        } else {
            None
        }
    });
    let item = Item::new(Arc::new(p), [4, 4, 0], 1)
        .with_far(MipRule::Half)
        .with_remaps(remaps.clone());
    assert_eq!(item.remap(0), &[]);
    assert_eq!(item.remap(3), &[]);
    let inner = UniformSource(AIR);
    let (mut near, mut far) = (0u64, 0u64);
    for k in 0..4u8 {
        let source = |remap: u8| {
            let plant = Plant {
                item: 0,
                at: VoxelCoord([37, -21, 60]),
                rot: z_turn(k),
                remap,
            };
            PlantedSource::new(inner, Listed(vec![item.clone()], vec![plant]))
        };
        let base = source(0);
        let (_, lo, hi) = base.placed(&base.planting().1[0]);
        for r in 1..=remaps.len() as u8 {
            let pairs = &remaps[usize::from(r) - 1];
            let worn = source(r);
            let top = VoxelCoord(hi).chunk().0.map(|v| v + 1);
            for c in ChunkExtent::new(VoxelCoord(lo).chunk(), top).coords() {
                let (mut a, mut b) = (Chunk::default(), Chunk::default());
                base.chunk(c, &mut a);
                worn.chunk(c, &mut b);
                near += remapped_of(&a, &b, |m| remapped(pairs, m));
            }
            for level in 1..=3u8 {
                let e = 64 << level;
                let cl = [0, 1, 2].map(|k| lo[k].div_euclid(e) - 1);
                let ch = [0, 1, 2].map(|k| hi[k].div_euclid(e) + 1);
                for z in cl[2]..=ch[2] {
                    for y in cl[1]..=ch[1] {
                        for x in cl[0]..=ch[0] {
                            let at = ClipCoord::new(level, [x, y, z]);
                            let (mut a, mut b) = (Chunk::default(), Chunk::default());
                            let fa = base.coarse_chunk(at, MipRule::Half, &mut a);
                            let fb = worn.coarse_chunk(at, MipRule::Half, &mut b);
                            assert_eq!(fa, fb, "level {level}, turn {k}, remap {r}");
                            if fa == ClipFill::Cells {
                                far += remapped_of(&a, &b, |m| remapped(pairs, m));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(near > 0 && far > 0, "near {near}, far {far}");
    let surface = |_l: u8, xy: [i32; 2]| Some((ground(xy[0], xy[1]), u16::MAX));
    let layer = |items| Layer {
        cell_log2: 3,
        radius: 6,
        cross: vec![],
        items,
        mixes: Vec::new(),
    };
    let worn = Scattered::new(5, vec![layer(vec![sapling().with_remaps(remaps)])], surface)
        .expect("layers");
    let bare = Scattered::new(5, vec![layer(vec![sapling()])], surface).expect("layers");
    let (mut a, mut b) = (Vec::new(), Vec::new());
    worn.plants_near([-200, -200], [200, 200], &mut a);
    bare.plants_near([-200, -200], [200, 200], &mut b);
    assert_eq!(a.len(), b.len());
    let mut seen = [0u32; 3];
    for (p, q) in a.iter().zip(&b) {
        assert_eq!((p.item, p.at, p.rot, q.remap), (q.item, q.at, q.rot, 0));
        seen[usize::from(p.remap)] += 1;
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
}

/// A flat surface at full density whose mix splits the plane at x = 0.
struct Split;

impl PlantSurface for Split {
    fn sample(&self, _layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        Some((ground(xy[0], xy[1]), u16::MAX))
    }

    fn mix(&self, _layer: u8, xy: [i32; 2]) -> u8 {
        u8::from(xy[0] >= 0)
    }
}

/// A layer of two items with two mixes and a `mix` hook that splits the plane at x = 0 has the
/// same survivors as the one-mix layer, with the same turns. Its plants at x < 0 come only
/// from mix 0's non-zero weights (item 0), and at x >= 0 only from mix 1's (item 1); the
/// one-mix layer plants both on each side.
#[test]
fn a_mix_changes_the_pick_not_the_spacing() {
    let layer = |mixes: Vec<Vec<u16>>| Layer {
        cell_log2: 3,
        radius: 6,
        cross: vec![],
        items: vec![sapling(), sapling()],
        mixes,
    };
    let two = Scattered::new(5, vec![layer(vec![vec![1, 0], vec![0, 1]])], Split).expect("one");
    let one = Scattered::new(5, vec![layer(vec![vec![1, 1]])], Split).expect("one");
    let (mut a, mut b) = (Vec::new(), Vec::new());
    two.plants_near([-256, -256], [256, 256], &mut a);
    one.plants_near([-256, -256], [256, 256], &mut b);
    assert_eq!(a.len(), b.len());
    assert!(a.len() > 500, "{} plants", a.len());
    let mut sides = [[0u32; 2]; 2];
    for (p, q) in a.iter().zip(&b) {
        assert_eq!((p.at, p.rot), (q.at, q.rot));
        let side = usize::from(p.at.0[0] >= 0);
        assert_eq!(p.item as usize, side, "{p:?}");
        sides[side][q.item as usize] += 1;
    }
    assert!(sides.iter().flatten().all(|&n| n > 0), "{sides:?}");
}

/// Counting `PlantSurface` that tracks `sample` calls per scatter layer.
struct CountingSurface {
    calls: std::sync::Arc<[std::sync::atomic::AtomicUsize; 2]>,
}

impl PlantSurface for CountingSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        self.calls[usize::from(layer)].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some((ground(xy[0], xy[1]), u16::MAX))
    }
}

/// Wrapper delegating only `plants_near` (no `plants_near_level` override) to serve as the
/// full-layer bit-identity oracle.
struct AllLayers<P>(P);

impl<P: Planting> Planting for AllLayers<P> {
    fn items(&self) -> &[Item] {
        self.0.items()
    }

    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>) {
        self.0.plants_near(xy_min, xy_max, out);
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        self.0.is_ground(m)
    }
}

/// Plan 0201: `PlantedSource::coarse_chunk` at `level = 1..=5` must be bit-identical to querying
/// every scatter layer while making `0` `PlantSurface::sample` calls on undergrowth layers whose
/// items have `far_copy(level) == None` (and `0` calls on all layers once no item writes at
/// `level`).
#[test]
fn coarse_chunk_skips_empty_far_layers_bit_identically() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    // Layer 0: tall 8x8x16 solid canopy (produces L1..L3 far copies under MipRule::Half,
    // None at L4..L5). Layer 1: tiny 2x2x2 shrub (produces L1 only, None at L2..L5), with a
    // cross-radius against layer 0 to verify lazy memo dependency preservation.
    let tall = Prefab::from_fn([8, 8, 16], |_| Some(LEAF));
    let shrub = Prefab::from_fn([2, 2, 2], |_| Some(WOOD));
    let tall_item = Item::new(Arc::new(tall), [4, 4, 0], 1).with_far(MipRule::Half);
    let shrub_item = Item::new(Arc::new(shrub), [1, 1, 0], 1).with_far(MipRule::Half);
    assert!(tall_item.far_copy(1, Rot::IDENTITY).is_some());
    assert!(tall_item.far_copy(2, Rot::IDENTITY).is_some());
    assert!(tall_item.far_copy(3, Rot::IDENTITY).is_some());
    assert!(tall_item.far_copy(4, Rot::IDENTITY).is_none());
    assert!(tall_item.far_copy(5, Rot::IDENTITY).is_none());
    assert!(shrub_item.far_copy(1, Rot::IDENTITY).is_some());
    assert!(shrub_item.far_copy(2, Rot::IDENTITY).is_none());

    let make_layers = || {
        vec![
            Layer {
                cell_log2: 5,
                radius: 20,
                cross: vec![],
                items: vec![tall_item.clone()],
                mixes: vec![],
            },
            Layer {
                cell_log2: 4,
                radius: 8,
                cross: vec![(0, 12)],
                items: vec![shrub_item.clone()],
                mixes: vec![],
            },
        ]
    };
    let fast_calls = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let ref_calls = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let fast_sc = Scattered::new(
        7,
        make_layers(),
        CountingSurface {
            calls: Arc::clone(&fast_calls),
        },
    )
    .expect("fast scatter");
    let ref_sc = Scattered::new(
        7,
        make_layers(),
        CountingSurface {
            calls: Arc::clone(&ref_calls),
        },
    )
    .expect("ref scatter");
    let fast = PlantedSource::new(hills(), fast_sc);
    let reference = PlantedSource::new(hills(), AllLayers(ref_sc));

    for level in 1..=crate::clip::CLIP_LEVELS {
        fast_calls[0].store(0, Ordering::Relaxed);
        fast_calls[1].store(0, Ordering::Relaxed);
        let at = ClipCoord::new(level, ChunkCoord([0, 0, 0]));
        let (mut a, mut b) = (Chunk::default(), Chunk::default());
        let fa = fast.coarse_chunk(at, MipRule::Half, &mut a);
        let fb = reference.coarse_chunk(at, MipRule::Half, &mut b);
        assert_eq!(fa, fb, "fill mismatch at level {level}");
        assert_eq!(a, b, "chunk mismatch at level {level}");
        let c0 = fast_calls[0].load(Ordering::Relaxed);
        let c1 = fast_calls[1].load(Ordering::Relaxed);
        if level >= 2 {
            assert_eq!(c1, 0, "shrub layer sampled at level {level}");
        }
        if level >= 4 {
            assert_eq!(
                c0, 0,
                "tall layer sampled at level {level} with no far copy"
            );
        }
    }
}
