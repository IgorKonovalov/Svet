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
        assert_eq!(p.materialise(), r);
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
    source.halo(coord, 6, &mut direct);
    let mut by_chunks = Halo::around(coord, 6);
    for c in ChunkExtent::new([-1, -1, -1], [2, 2, 2]).coords() {
        let mut chunk = Chunk::default();
        source.chunk(c, &mut chunk);
        by_chunks.copy_chunk(c, &chunk);
    }
    assert!(direct == by_chunks);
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
    use crate::grow::{Disc, GrowParams, Pipe, colonise};
    let disc = Disc {
        centre: [0, 0, 0],
        radius: 12,
        thickness: 1,
    };
    let p = GrowParams {
        root: [0, 0, 0],
        points: 60,
        influence: 6,
        kill: 2,
        step: 2 * FIXED_ONE,
        rounds: 60,
        tropism: [0, 0, 0],
    };
    let mut s = colonise(seed, &disc, p);
    s.radii(Pipe { tip: FIXED_HALF });
    sapling().with_drape(Drape {
        skeleton: s,
        material: 9,
        sink: 2,
    })
}

fn rooted_layer() -> Vec<Layer> {
    vec![Layer {
        cell_log2: 4,
        radius: 14,
        cross: vec![],
        items: vec![rooted(1), rooted(2)],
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
    direct.halo(coord, 4, &mut halo);
    let mut by_chunks = Halo::around(coord, 4);
    for c in ChunkExtent::new([-1, -1, -1], [2, 2, 2]).coords() {
        let mut chunk = Chunk::default();
        direct.chunk(c, &mut chunk);
        by_chunks.copy_chunk(c, &chunk);
    }
    assert!(halo == by_chunks, "the halo with drapes");
}

mod reading {
    //! Run by hand under the perf lock: `cargo nextest run -p svet-world --run-ignored only
    //! -E 'test(=plant::tests::reading::drape_cost)' --no-capture`.

    use super::*;

    #[allow(
        clippy::disallowed_methods,
        reason = "a timing reading run by hand under the perf lock"
    )]
    /// The median, in milliseconds with three decimals (integer arithmetic: no float in this
    /// crate).
    fn median_ms(s: &dyn WorldSource, coords: &[ChunkCoord]) -> String {
        let mut t: Vec<u128> = coords
            .iter()
            .map(|&c| {
                let mut chunk = Chunk::default();
                let start = std::time::Instant::now();
                s.chunk(c, &mut chunk);
                start.elapsed().as_nanos()
            })
            .collect();
        t.sort_unstable();
        let m = t[t.len() / 2] / 1000;
        format!("{}.{:03}", m / 1000, m % 1000)
    }

    /// Chunk generation (median of 64 ground chunks) with and without drapes, on a source
    /// answering `column` directly and on one answering it through its chunks.
    #[test]
    #[ignore = "reading"]
    fn drape_cost() {
        let surface = |_l: u8, xy: [i32; 2]| Some((ground(xy[0], xy[1]), u16::MAX));
        let bare = |items: Vec<Item>| {
            vec![Layer {
                cell_log2: 4,
                radius: 14,
                cross: vec![],
                items,
            }]
        };
        let coords: Vec<ChunkCoord> = (0..64).map(|i| ChunkCoord([i % 8, i / 8, 0])).collect();
        let plain = PlantedSource::new(
            hills(),
            Scattered::new(5, bare(vec![sapling()]), surface).expect("layers"),
        );
        let direct = PlantedSource::new(
            hills(),
            Scattered::new(5, rooted_layer(), surface).expect("layers"),
        );
        let chunked = PlantedSource::new(
            Chunked(hills()),
            Scattered::new(5, rooted_layer(), surface).expect("layers"),
        );
        let _ = median_ms(&plain, &coords[..4]);
        println!(
            "median ms over 64 chunks: inner {}, plants without drapes {}, with drapes (direct column) {}, with drapes (column through chunks) {}",
            median_ms(&hills(), &coords),
            median_ms(&plain, &coords),
            median_ms(&direct, &coords),
            median_ms(&chunked, &coords)
        );
    }
}
