use super::*;
use crate::coords::{CHUNK_EDGE, ChunkExtent};
use crate::fixed::{FIXED_HALF, Fixed3};
use crate::grow::{Disc, GrowEnd, GrowSettings, Node, Pipe, colonize};
use crate::hash::{ValueNoise, hash3};
use crate::plant::{Item, Plant, PlantedSource, Planting};
use crate::source::FnSource;

const ROCK: MaterialId = 1;
const ROOT: MaterialId = 2;
const WATER: MaterialId = 3;
const WOOD: MaterialId = 4;

/// A test ground: the ground z of column `(x, y)`.
pub(crate) type Ground = Box<dyn Fn(i32, i32) -> i32 + Sync>;

/// The six test grounds.
pub(crate) fn grounds() -> Vec<(&'static str, Ground)> {
    let noise = ValueNoise::new(0x116, 4);
    vec![
        ("flat", Box::new(|_, _| 20)),
        ("slope 1 in 2", Box::new(|x, _| 20 + x.div_euclid(2))),
        ("slope 2 in 1", Box::new(|x, _| 20 + 2 * x)),
        ("step 10", Box::new(|x, _| if x < 0 { 30 } else { 20 })),
        (
            "dome 40",
            Box::new(|x, y| {
                let d2 = i64::from(x).pow(2) + i64::from(y).pow(2);
                if d2 >= 1600 {
                    0
                } else {
                    (crate::fixed::isqrt((1600 - d2) as u128) as i32) - 20
                }
            }),
        ),
        (
            "hills",
            Box::new(move |x, y| 20 + ((noise.sample([x, y, 0]) * 12) >> 15) as i32),
        ),
    ]
}

/// A solid source of `ROCK` under ground `g`.
fn solid<'a>(
    g: &'a (dyn Fn(i32, i32) -> i32 + Sync),
) -> FnSource<impl Fn([i32; 3]) -> MaterialId + 'a> {
    FnSource(move |v: [i32; 3]| if v[2] <= g(v[0], v[1]) { ROCK } else { AIR })
}

/// A root drape grown in a flat disc of radius 24 from the anchor, for `seed`.
pub(crate) fn roots(seed: u64) -> Drape {
    let disc = Disc {
        center: [0, 0, 0],
        radius: 24,
        thickness: 1,
    };
    let p = GrowSettings {
        root: [0, 0, 0],
        points: 160,
        influence: 10,
        kill: 3,
        step: 2 * FIXED_ONE,
        rounds: 100,
        tropism: [0, 0, 0],
    };
    let mut s = colonize(seed, &disc, p);
    s.radii(Pipe { tip: FIXED_HALF });
    Drape {
        skeleton: s,
        material: ROOT,
        sink: 2,
        profile: DrapeProfile::Round,
    }
}

/// A straight line of nodes along +x from `x0` to `x1` (voxels from the anchor), thickness 1.
fn line(x0: i32, x1: i32) -> Drape {
    let nodes = (x0..=x1)
        .step_by(2)
        .enumerate()
        .map(|(i, x)| Node {
            pos: Fixed3([
                i64::from(x) * FIXED_ONE + FIXED_HALF,
                FIXED_HALF,
                FIXED_HALF,
            ]),
            parent: i.checked_sub(1).map(|p| p as u32),
            radius: FIXED_HALF,
        })
        .collect();
    Drape {
        skeleton: Skeleton {
            nodes,
            end: GrowEnd::Exhausted,
            rounds: 0,
        },
        material: ROOT,
        sink: 2,
        profile: DrapeProfile::Round,
    }
}

fn any(m: MaterialId) -> bool {
    m != AIR
}

/// The ground of a column of `src` for a plant based at `base`, read independently of the
/// reader: the top non-air voxel within the window, refused when `ok` refuses it or when the
/// window's top is solid.
fn top(
    src: &impl WorldSource,
    ok: impl Fn(MaterialId) -> bool,
    c: [i32; 2],
    base: i32,
) -> Option<i32> {
    let lo = base - DRAPE_WINDOW;
    let hi = base + DRAPE_WINDOW;
    let mut col = vec![AIR; (hi - lo + 1) as usize];
    src.column(c, lo..hi + 1, &mut col);
    let t = col.iter().rposition(|&m| m != AIR)?;
    (t + 1 < col.len() && ok(col[t])).then_some(lo + t as i32)
}

/// On six grounds under 64 seeds each, for every drape voxel at `(x, y, z)`, every voxel of
/// its column from the ground up to `z` is drape or inner solid, and `z <= g + t_max`. Zero
/// exceptions.
#[test]
fn drapes_never_float() {
    let mut violations = 0u64;
    let mut voxels = 0u64;
    for (name, g) in grounds() {
        let src = solid(g.as_ref());
        for seed in 0..64u64 {
            let d = roots(seed);
            let h = hash3(seed, [7, 7, 7]);
            let xy = [(h % 31) as i32 - 15, ((h >> 8) % 31) as i32 - 15];
            let at = VoxelCoord([xy[0], xy[1], g(xy[0], xy[1])]);
            let rot = crate::plant::z_turn((h >> 16) as u8);
            let mut reader = ColumnReader::new(&src);
            let laid = lay(&d, at, rot, &mut reader, &any);
            let t_max = d.max_thickness();
            for (&c, &(_, _lo, hi)) in &laid.columns {
                let Some(gc) = top(&src, any, c, at.0[2]) else {
                    violations += 1;
                    continue;
                };
                voxels += 1;
                // The fill holds every voxel from the ground up to its top; nothing above
                // the thickest node's fill over the ground.
                let (_, lo, _) = laid.columns[&c];
                if lo > gc || hi > gc + t_max - 1 {
                    violations += 1;
                    eprintln!("{name} seed {seed}: column {c:?} ground {gc} fill {lo}..={hi}");
                }
            }
        }
    }
    assert!(voxels > 10_000, "{voxels} columns laid");
    assert_eq!(violations, 0);
}

/// A drape crossing the 10-voxel step stays 6-connected from the upper ground to the lower
/// ground, and every voxel it adds under its column's ground (the face) has inner solid
/// beside it.
#[test]
fn a_drape_hugs_a_cliff() {
    let g = |x: i32, _y: i32| if x < 0 { 30 } else { 20 };
    let src = solid(&g);
    let d = line(0, 20);
    let at = VoxelCoord([-10, 0, 30]);
    let mut reader = ColumnReader::new(&src);
    let laid = lay(&d, at, Rot::IDENTITY, &mut reader, &any);
    assert!(
        laid.columns.contains_key(&[10, 0]),
        "the drape reaches the lower ground"
    );
    let mut set = std::collections::BTreeSet::new();
    for (&[x, y], &(_, lo, hi)) in &laid.columns {
        for z in lo..=hi {
            set.insert([x, y, z]);
        }
    }
    // Connected: a flood from the upper end reaches the lower end.
    let start = [-10, 0, 30];
    let end = [10, 0, 20];
    assert!(set.contains(&start) && set.contains(&end));
    let mut seen = std::collections::BTreeSet::from([start]);
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        for k in 0..3 {
            for s in [-1, 1] {
                let mut n = v;
                n[k] += s;
                if set.contains(&n) && seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
    }
    assert!(seen.contains(&end), "the drape breaks at the step");
    assert_eq!(seen.len(), set.len());
    for &v in &set {
        if v[2] < g(v[0], v[1]) - d.sink {
            let beside = (0..3).any(|k| {
                [-1, 1].iter().any(|s| {
                    let mut n = v;
                    n[k] += s;
                    src.0(n) == ROCK && !set.contains(&n)
                })
            });
            assert!(beside, "{v:?} on the face has no inner solid beside it");
        }
    }
}

/// Over a pit deeper than the window, no drape voxel lies over the pit, and no node beyond the
/// pit's edge is laid.
#[test]
fn a_drape_stops_at_the_window() {
    let g = |x: i32, _y: i32| {
        if (-3..=3).contains(&x) {
            20 - 2 * DRAPE_WINDOW - 10
        } else {
            20
        }
    };
    let src = solid(&g);
    let at = VoxelCoord([-20, 0, 20]);
    let mut reader = ColumnReader::new(&src);
    let laid = lay(&line(0, 40), at, Rot::IDENTITY, &mut reader, &any);
    assert!(laid.columns.contains_key(&[-4, 0]));
    assert!(
        laid.columns.keys().all(|c| c[0] < -3),
        "{:?}",
        laid.columns.keys().last()
    );
}

/// With `is_ground` refusing water, a drape reaching a lake ends at the shore: no drape voxel
/// lies on or in the water.
#[test]
fn a_drape_refuses_water() {
    let src = FnSource(|v: [i32; 3]| {
        if v[0] < 0 {
            if v[2] <= 20 { ROCK } else { AIR }
        } else if v[2] <= 10 {
            ROCK
        } else if v[2] <= 20 {
            WATER
        } else {
            AIR
        }
    });
    let at = VoxelCoord([-20, 0, 20]);
    let mut reader = ColumnReader::new(&src);
    let laid = lay(&line(0, 40), at, Rot::IDENTITY, &mut reader, &|m| m == ROCK);
    assert!(
        laid.columns.contains_key(&[-1, 0]),
        "the drape reaches the shore"
    );
    assert!(laid.columns.keys().all(|c| c[0] < 0));
}

/// A planting of fixed plants (a consumer's own).
struct Fixed {
    items: Vec<Item>,
    plants: Vec<Plant>,
    ok: fn(MaterialId) -> bool,
}

impl Planting for Fixed {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn plants_near(&self, _lo: [i32; 2], _hi: [i32; 2], out: &mut Vec<Plant>) {
        out.extend_from_slice(&self.plants);
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        (self.ok)(m)
    }
}

/// A log: 24 voxels along x, 3 square, of wood.
fn log() -> Item {
    let p = Prefab::from_fn([24, 3, 3], |_| Some(WOOD));
    Item::new(std::sync::Arc::new(p), [12, 1, 0], 1).resting()
}

/// Over the six grounds, every log voxel's column holds no air between the log's lowest voxel
/// and the ground.
#[test]
fn logs_never_float() {
    let mut gaps = 0u64;
    let mut columns = 0u64;
    for (name, g) in grounds() {
        for (i, xy) in [[0, 0], [-9, 5], [7, -11], [20, 3]].into_iter().enumerate() {
            let src = solid(g.as_ref());
            // The log's base on the highest ground under its footprint, so it lies on top.
            let base = (-12..12).map(|dx| g(xy[0] + dx, xy[1])).max().unwrap_or(0) + 1;
            let plant = Plant {
                item: 0,
                at: VoxelCoord([xy[0], xy[1], base]),
                rot: crate::plant::z_turn(i as u8),
                remap: 0,
            };
            let source = PlantedSource::new(
                src,
                Fixed {
                    items: vec![log()],
                    plants: vec![plant],
                    ok: |m| m != AIR,
                },
            );
            let (p, lo, hi) = source.placed(&plant);
            let chunks = ChunkExtent::new(
                VoxelCoord([lo[0], lo[1], lo[2] - REST_DEPTH]).chunk(),
                VoxelCoord(hi).chunk().0.map(|c| c + 1),
            );
            let mut world: HashMap<ChunkCoord, Chunk> = HashMap::new();
            for c in chunks.coords() {
                let mut chunk = Chunk::default();
                source.chunk(c, &mut chunk);
                world.insert(c, chunk);
            }
            let at = |v: [i32; 3]| {
                let v = VoxelCoord(v);
                world[&v.chunk()]
                    .brick(v.brick_slot())
                    .get(v.index_in_brick())
            };
            let s = p.size().map(|v| v as i32);
            for y in 0..s[1] {
                for x in 0..s[0] {
                    let Some(z0) = (0..s[2]).find(|&z| p.get([x, y, z]).is_some()) else {
                        continue;
                    };
                    let (cx, cy) = (lo[0] + x, lo[1] + y);
                    columns += 1;
                    let gz = g(cx, cy);
                    for z in gz + 1..lo[2] + z0 {
                        if at([cx, cy, z]) == AIR {
                            gaps += 1;
                            eprintln!("{name} log {i}: air at {:?}", [cx, cy, z]);
                        }
                    }
                }
            }
        }
    }
    assert!(columns > 1000, "{columns} log columns");
    assert_eq!(gaps, 0);
}

/// A footing item: a trunk of radius 25 and 60 tall about the anchor's column, and a limb
/// slab at z 30 to 33 reaching 45 voxels along +x (over the footing's depth, so never filled
/// under), of wood; footing 16.
fn trunk() -> Item {
    let p = Prefab::from_fn([96, 51, 60], |l| {
        let d = [l[0] as i32 - 25, l[1] as i32 - 25];
        let trunk = d[0] * d[0] + d[1] * d[1] <= 25 * 25;
        let limb = (30..34).contains(&l[2]) && d[0] > 0 && d[1].abs() <= 3;
        (trunk || limb).then_some(WOOD)
    });
    Item::new(std::sync::Arc::new(p), [25, 25, 0], 1).with_footing(16)
}

/// On the six grounds, under 16 seeds of a footing item with a trunk of radius 25 anchored on
/// its column's ground, every column of the footing (its lowest voxel within 16 over the
/// anchor), turned with the plant, holds item or inner solid from the column's ground up to
/// the item's lowest voxel there. Zero exceptions; the limb's columns past the trunk are left
/// as the ground was.
#[test]
fn trunks_never_float() {
    let item = trunk();
    let cols = item.fill_columns().expect("a footing").to_vec();
    let (mut violations, mut columns, mut filled) = (0u64, 0u64, 0u64);
    for (name, g) in grounds() {
        for seed in 0..16u64 {
            let h = hash3(seed, [3, 1, 4]);
            let xy = [(h % 31) as i32 - 15, ((h >> 8) % 31) as i32 - 15];
            let at = VoxelCoord([xy[0], xy[1], g(xy[0], xy[1])]);
            let rot = crate::plant::z_turn((h >> 16) as u8);
            let plant = Plant {
                item: 0,
                at,
                rot,
                remap: 0,
            };
            let source = PlantedSource::new(
                solid(g.as_ref()),
                Fixed {
                    items: vec![item.clone()],
                    plants: vec![plant],
                    ok: |m| m != AIR,
                },
            );
            let (view, lo, _) = source.placed(&plant);
            let world: Vec<([i32; 2], i32)> = cols
                .iter()
                .map(|c| {
                    let d = view.dest([c.xy[0], c.xy[1], c.z]).map(|v| v as i32);
                    ([lo[0] + d[0], lo[1] + d[1]], lo[2] + d[2])
                })
                .collect();
            let zmin = world.iter().map(|w| w.1).min().unwrap_or(0) - REST_DEPTH;
            let zmax = world.iter().map(|w| w.1).max().unwrap_or(0);
            let (cxy0, cxy1) = (
                [0, 1].map(|k| world.iter().map(|w| w.0[k]).min().unwrap_or(0)),
                [0, 1].map(|k| world.iter().map(|w| w.0[k]).max().unwrap_or(0)),
            );
            let chunks = ChunkExtent::new(
                VoxelCoord([cxy0[0], cxy0[1], zmin]).chunk(),
                VoxelCoord([cxy1[0], cxy1[1], zmax])
                    .chunk()
                    .0
                    .map(|c| c + 1),
            );
            let mut got: HashMap<ChunkCoord, Chunk> = HashMap::new();
            for c in chunks.coords() {
                let mut chunk = Chunk::default();
                source.chunk(c, &mut chunk);
                got.insert(c, chunk);
            }
            let at_v = |v: [i32; 3]| {
                let v = VoxelCoord(v);
                got[&v.chunk()]
                    .brick(v.brick_slot())
                    .get(v.index_in_brick())
            };
            for (c, bottom) in &world {
                columns += 1;
                let gz = g(c[0], c[1]);
                filled += (bottom - gz - 1).max(0) as u64;
                for z in gz + 1..*bottom {
                    if at_v([c[0], c[1], z]) == AIR {
                        violations += 1;
                        eprintln!("{name} seed {seed}: air at {:?}", [c[0], c[1], z]);
                    }
                }
            }
        }
    }
    assert!(columns > 10_000, "{columns} footing columns");
    assert!(filled > 1_000, "{filled} voxels under the footing");
    assert_eq!(violations, 0);
}

/// A solid source of `ROCK` under the heights of `g`, those of the columns in `x, y` from
/// `-ROOM` to `64 + ROOM` (half-open) tabled once.
struct Heights<'a> {
    g: &'a (dyn Fn(i32, i32) -> i32 + Sync),
    table: Vec<i32>,
}

/// How far past chunk (0, 0)'s columns [`Heights`] tables its heights.
const ROOM: i32 = 128;

impl<'a> Heights<'a> {
    fn new(g: &'a (dyn Fn(i32, i32) -> i32 + Sync)) -> Self {
        let n = CHUNK_EDGE + 2 * ROOM;
        let table = (0..n * n).map(|i| g(i % n - ROOM, i / n - ROOM)).collect();
        Self { g, table }
    }

    fn height(&self, x: i32, y: i32) -> i32 {
        let n = CHUNK_EDGE + 2 * ROOM;
        let [i, j] = [x + ROOM, y + ROOM];
        if (0..n).contains(&i) && (0..n).contains(&j) {
            self.table[(j * n + i) as usize]
        } else {
            (self.g)(x, y)
        }
    }
}

impl WorldSource for Heights<'_> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        solid(self.g).chunk(coord, out);
    }

    fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        let g = self.height(xy[0], xy[1]);
        for (o, zz) in out.iter_mut().zip(z) {
            *o = if zz <= g { ROCK } else { AIR };
        }
    }

    fn direct_column(&self) -> bool {
        true
    }
}

/// A root drape grown in a flat disc of radius 72 from the anchor, the colonisation's lengths
/// and the tips four times the small roots' (a giant's), for `seed`.
fn wide_roots(seed: u64) -> Drape {
    let disc = Disc {
        center: [0, 0, 0],
        radius: 72,
        thickness: 1,
    };
    let p = GrowSettings {
        root: [0, 0, 0],
        points: 120,
        influence: 32,
        kill: 12,
        step: 8 * FIXED_ONE,
        rounds: 60,
        tropism: [0, 0, 0],
    };
    let mut s = colonize(seed, &disc, p);
    s.radii(Pipe { tip: 2 * FIXED_ONE });
    Drape {
        skeleton: s,
        material: ROOT,
        sink: 2,
        profile: DrapeProfile::Round,
    }
}

/// The fill of `laid` inside the inclusive box `b`, per column in it: its xy and its z range
/// clipped to the box, columns left empty by the clip dropped. Two lays' are equal exactly
/// when their voxels in the box are.
fn clipped(laid: &Laid, b: [[i32; 3]; 2]) -> Vec<([i32; 2], i32, i32)> {
    laid.columns
        .range([b[0][0], i32::MIN]..=[b[1][0], i32::MAX])
        .filter(|(c, _)| (b[0][1]..=b[1][1]).contains(&c[1]))
        .map(|(&c, &(_, lo, hi))| (c, lo.max(b[0][2]), hi.min(b[1][2])))
        .filter(|&(_, lo, hi)| lo <= hi)
        .collect()
}

/// [`a_pruned_lay_equals_the_whole`] on ground `g` (`name`): its mismatches, boxes, boxes
/// pruned, voxels compared and flat drapes under 3 by 3 chunks.
fn pruned_against_whole(name: &str, g: &Ground, drapes: &[(Drape, Cut)]) -> [u64; 5] {
    let (mut mismatches, mut boxes, mut pruned, mut voxels) = (0u64, 0u64, 0u64, 0u64);
    let mut narrow = 0u64;
    let src = Heights::new(g.as_ref());
    for (seed, (d, cut)) in drapes.iter().enumerate() {
        let h = hash3(seed as u64, [3, 1, 16]);
        let xy = [24 + (h % 16) as i32, 24 + ((h >> 8) % 16) as i32];
        let at = VoxelCoord([xy[0], xy[1], g(xy[0], xy[1])]);
        let r = d.reach();
        let [zlo, zhi] = cut.z_band(at.0[2]);
        let cx = (at.0[0] - r).div_euclid(CHUNK_EDGE)..=(at.0[0] + r).div_euclid(CHUNK_EDGE);
        let cy = (at.0[1] - r).div_euclid(CHUNK_EDGE)..=(at.0[1] + r).div_euclid(CHUNK_EDGE);
        let cz = zlo.div_euclid(CHUNK_EDGE) - 1..=zhi.div_euclid(CHUNK_EDGE) + 1;
        for k in 0..4u8 {
            let rot = crate::plant::z_turn(k);
            let mut reader = ColumnReader::new(&src);
            let whole = lay(d, at, rot, &mut reader, &any);
            if name == "flat" {
                let span = |a: usize| {
                    let (lo, hi) = whole
                        .columns
                        .keys()
                        .fold((i32::MAX, i32::MIN), |m, c| (m.0.min(c[a]), m.1.max(c[a])));
                    hi.div_euclid(CHUNK_EDGE) - lo.div_euclid(CHUNK_EDGE) + 1
                };
                narrow += u64::from(span(0) < 3 || span(1) < 3);
            }
            for x in cx.clone() {
                for y in cy.clone() {
                    for z in cz.clone() {
                        let lo = ChunkCoord([x, y, z]).min_voxel().0;
                        for m in [0, 8] {
                            let b = [lo.map(|v| v - m), lo.map(|v| v + CHUNK_EDGE - 1 + m)];
                            let part = lay_in(d, cut, at, rot, b, &mut reader, &any);
                            let (want, got) = (clipped(&whole, b), clipped(&part, b));
                            boxes += 1;
                            voxels += want
                                .iter()
                                .map(|&(_, lo, hi)| u64::from((hi - lo + 1) as u32))
                                .sum::<u64>();
                            pruned += u64::from(part.columns.len() < whole.columns.len());
                            if want != got {
                                mismatches += 1;
                                eprintln!(
                                    "{name} seed {seed} turn {k}: box {b:?} {} != {}",
                                    got.len(),
                                    want.len()
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    [mismatches, boxes, pruned, voxels, narrow]
}

/// Plan 0116 Phase 3b: on six grounds under 64 seeds each and the four turns about z, a
/// drape of radius 72 anchored in chunk (0, 0)'s middle 16 columns (its reach meets 3 by 3
/// chunks) and laid by [`lay_in`] into every chunk whose
/// columns meet its reach (in every chunk layer of its z band and one over and under it),
/// and into the halo of each grown by 8 voxels (the decoration pass's), writes [`lay`]'s
/// voxels clipped to that box, voxel for voxel. Zero mismatches; the flat ground's drapes
/// span 3 by 3 chunks, and the prune leaves nodes out of most boxes.
#[test]
fn a_pruned_lay_equals_the_whole() {
    let drapes: Vec<(Drape, Cut)> = (0..64)
        .map(|s| {
            let d = wide_roots(s);
            let c = Cut::new(&d);
            (d, c)
        })
        .collect();
    let grounds = grounds();
    // Each ground on its own thread; the counts are summed.
    // determinism: results independent of thread order, asserted by
    // src/plant/drape/tests.rs::a_pruned_lay_equals_the_whole
    let counts: Vec<[u64; 5]> = std::thread::scope(|s| {
        let runs: Vec<_> = grounds
            .iter()
            .map(|(name, g)| s.spawn(|| pruned_against_whole(name, g, &drapes)))
            .collect();
        runs.into_iter()
            .map(|r| r.join().expect("a ground's run"))
            .collect()
    });
    let [mismatches, boxes, pruned, voxels, narrow] = counts
        .iter()
        .fold([0u64; 5], |a, c| [0, 1, 2, 3, 4].map(|k| a[k] + c[k]));
    eprintln!("{boxes} boxes, {pruned} pruned, {voxels} voxels, {narrow} narrow flat drapes");
    assert!(voxels > 1_000_000, "{voxels} voxels compared");
    assert_eq!(narrow, 0, "flat drapes under 3 by 3 chunks");
    assert!(pruned * 10 > boxes * 9, "{pruned} of {boxes} boxes pruned");
    assert_eq!(mismatches, 0);
}

/// Plan 0199 Phase 1: dorsal `Drape` roots taper vertically by `1 - (d/L)^2`, fork mid-run on
/// major roots, leave `0` air voxels beneath any root column on sloped terrain, and match
/// `lay_in` pruning voxel for voxel.
#[test]
fn dorsal_roots_taper_fork_and_hug_sloped_terrain() {
    let drape = Drape::dorsal_roots(11, 24, 5, ROOT, 4, 2, 2);
    let kids = drape.skeleton.children();
    // Root node has 5 major spokes, and major roots fork mid-run (`>= 5` internal forks).
    assert_eq!(kids[0], 5);
    assert!(
        kids[1..].iter().filter(|&&k| k >= 2).count() >= 5,
        "expected every major root to fork mid-run"
    );

    // Check `1 - (d/L)^2` taper on flat ground: inner crest strictly thicker than outer tips.
    let flat_g = |_: i32, _: i32| 10;
    let flat_src = solid(&flat_g);
    let mut reader = ColumnReader::new(&flat_src);
    let at = VoxelCoord([0, 0, 10]);
    let flat_laid = lay(&drape, at, Rot::IDENTITY, &mut reader, &any);
    let inner_max = flat_laid
        .columns
        .iter()
        .filter(|&(c, _)| c[0] * c[0] + c[1] * c[1] <= 9)
        .map(|(_, &(g, _, hi))| hi - g + 1)
        .max()
        .unwrap_or(0);
    let outer_max = flat_laid
        .columns
        .iter()
        .filter(|&(c, _)| c[0] * c[0] + c[1] * c[1] >= 18 * 18)
        .map(|(_, &(g, _, hi))| hi - g + 1)
        .max()
        .unwrap_or(0);
    assert!(
        inner_max >= outer_max + 3,
        "expected dorsal root crest to taper by 1-(d/L)^2 (inner {inner_max} vs outer {outer_max})"
    );

    // On steep sloped terrain, every laid root column fills down to `g - sink` leaving `0` air
    // voxels beneath any root column, and `lay_in` matches `lay` exactly.
    let slope_g = |x: i32, y: i32| 20 + (x + y) / 2;
    let slope_src = solid(&slope_g);
    let mut sreader = ColumnReader::new(&slope_src);
    let sat = VoxelCoord([0, 0, 20]);
    let slaid = lay(&drape, sat, crate::plant::z_turn(1), &mut sreader, &any);
    assert!(slaid.columns.len() > 80);
    for (&[x, y], &(g, lo, hi)) in &slaid.columns {
        assert_eq!(g, slope_g(x, y));
        assert!(
            lo <= g,
            "root column [{x},{y}] floats above ground {g}: lo={lo}"
        );
        assert!(hi >= g, "root column [{x},{y}] below ground {g}: hi={hi}");
    }
    let cut = Cut::new(&drape);
    let box_b = [[-12, -12, 0], [12, 12, 48]];
    let mut preader = ColumnReader::new(&slope_src);
    let pruned = lay_in(
        &drape,
        &cut,
        sat,
        crate::plant::z_turn(1),
        box_b,
        &mut preader,
        &any,
    );
    assert_eq!(clipped(&pruned, box_b), clipped(&slaid, box_b));
}
