use super::*;
use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::coords::{
    BRICK_EDGE, CHUNK_BRICKS, VoxelCoord, brick_of_slot, brick_slot, index_in_brick,
};
use crate::decorate::Halo;
use crate::material::{AIR, MaterialId};
use crate::plant::drape::tests::{grounds, roots};
use crate::plant::{Item, Plant, PlantedSource, Planting, z_turn};
use crate::source::FnSource;

const ROCK: MaterialId = 1;
const ROOT: MaterialId = 2;
const WOOD: MaterialId = 4;
const LEAF: MaterialId = 5;

/// A source of `ROCK` under ground `g` whose coarse path is the point sample at each cell's
/// test voxel (`lo + e / 2 - 1`), as the hills' is.
#[derive(Clone, Copy)]
struct Sampled<'a>(&'a (dyn Fn(i32, i32) -> i32 + Sync));

impl Sampled<'_> {
    fn at(&self, v: [i32; 3]) -> MaterialId {
        if v[2] <= (self.0)(v[0], v[1]) {
            ROCK
        } else {
            AIR
        }
    }
}

impl WorldSource for Sampled<'_> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        FnSource(|v| self.at(v)).chunk(coord, out);
    }

    /// Column by column: each test column's ground read once.
    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let lo = at.min_voxel().map(|v| v as i32);
        let t = |k: usize, c: i32| lo[k] + c * e + e / 2 - 1;
        let g: Vec<i32> = (0..64 * 64)
            .map(|i| (self.0)(t(0, i % 64), t(1, i / 64)))
            .collect();
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            out.set_brick(
                slot,
                Brick::from_fn(|l| {
                    let c = [0, 1, 2].map(|k| b[k] + l[k]);
                    if t(2, c[2]) <= g[(c[0] + 64 * c[1]) as usize] {
                        ROCK
                    } else {
                        AIR
                    }
                }),
            );
        }
        ClipFill::Cells
    }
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

/// The cell `c` (world cell coordinates) of clip chunk `at`'s answer.
fn cell(chunk: &Chunk, at: ClipCoord, c: [i32; 3]) -> MaterialId {
    let l = [0, 1, 2].map(|k| c[k] - at.chunk.0[k] * 64);
    chunk
        .brick(brick_slot(l.map(|v| v / BRICK_EDGE)))
        .get(index_in_brick(l.map(|v| v % BRICK_EDGE)))
}

fn coarse(s: &impl WorldSource, at: ClipCoord) -> Chunk {
    let mut out = Chunk::default();
    if let ClipFill::Uniform(m) = s.coarse_chunk(at, MipRule::Half, &mut out) {
        out = Chunk::uniform(m);
    }
    out
}

/// One wood voxel at the anchor: an item whose far copies are none, so every far cell it
/// writes is its drape's.
fn rooted(seed: u64) -> Item {
    let p = Prefab::from_fn([1, 1, 1], |_| Some(WOOD));
    Item::new(Arc::new(p), [0, 0, 0], 1).with_drape(roots(seed))
}

/// On the six grounds under 8 seeds each, every drape cell of a level-1 clip chunk sits on
/// the inner source's coarse ground: under it, down to the first cell that is not the drape's,
/// that cell is the inner's solid, and it lies at most the halved drape's thickest fill over
/// the column's top inner solid. Zero exceptions. At levels 2 and 3 no drape cell is written.
#[test]
fn far_drapes_never_float() {
    let (mut violations, mut cells) = (0u64, 0u64);
    for (name, g) in grounds() {
        let inner = Sampled(g.as_ref());
        for seed in 0..8u64 {
            let h = crate::hash::hash3(seed, [7, 7, 7]);
            let xy = [(h % 31) as i32 - 15, ((h >> 8) % 31) as i32 - 15];
            let plant = Plant {
                item: 0,
                at: VoxelCoord([xy[0], xy[1], g(xy[0], xy[1])]),
                rot: z_turn((h >> 16) as u8),
                remap: 0,
            };
            let item = rooted(seed);
            let t_max = level_one_drape(item.drape.as_ref().expect("roots")).max_thickness();
            let source = PlantedSource::new(inner, Listed(vec![item], vec![plant]));
            let cz = plant.at.0[2].div_euclid(128);
            for at in [[-1, -1], [-1, 0], [0, -1], [0, 0]] {
                let at = ClipCoord::new(1, [at[0], at[1], cz]);
                let out = coarse(&source, at);
                let lo = at.chunk.0.map(|v| v * 64);
                for y in lo[1]..lo[1] + 64 {
                    for x in lo[0]..lo[0] + 64 {
                        // The inner's top solid cell: its test voxel `2c` lies under the ground.
                        let top = g(2 * x, 2 * y).div_euclid(2);
                        for z in lo[2]..lo[2] + 64 {
                            if cell(&out, at, [x, y, z]) != ROOT {
                                continue;
                            }
                            cells += 1;
                            let under = (lo[2]..z)
                                .rev()
                                .find(|&zz| cell(&out, at, [x, y, zz]) != ROOT);
                            let held = under.is_none_or(|zz| cell(&out, at, [x, y, zz]) == ROCK);
                            let low = z < top + t_max;
                            if !held || !low {
                                violations += 1;
                                eprintln!("{name} seed {seed}: cell {:?} top {top}", [x, y, z]);
                            }
                        }
                    }
                }
            }
            for level in [2, 3] {
                for at in [[-1, -1], [-1, 0], [0, -1], [0, 0]] {
                    let z = plant.at.0[2].div_euclid(64 << level);
                    let at = ClipCoord::new(level, [at[0], at[1], z]);
                    assert_eq!(coarse(&source, at), coarse(&inner, at), "{name} {at:?}");
                }
            }
        }
    }
    assert!(cells > 2_000, "{cells} drape cells");
    assert_eq!(violations, 0);
}

/// A supplied far copy is written as given at its placed cells; a built one is the prefab's
/// level under the rule. Both turn with the plant, and the coarse halo is the clip chunks'.
#[test]
fn a_supplied_far_copy_is_written_as_given() {
    let g = |_x: i32, _y: i32| 9;
    let inner = Sampled(&g);
    let cells = Prefab::from_fn([2, 3, 4], |l| Some(if l[2] == 0 { WOOD } else { LEAF }));
    let supplied = FarCopy::new(Arc::new(cells.clone()), [1, 2, 0]);
    let trunk = Prefab::from_fn([4, 4, 16], |_| Some(WOOD));
    let item = Item::new(Arc::new(trunk), [0, 0, 0], 1).with_far_copies([
        None,
        Some(supplied.clone()),
        None,
        None,
        None,
    ]);
    for k in 0..4u8 {
        let plant = Plant {
            item: 0,
            at: VoxelCoord([37, -21, 10]),
            rot: z_turn(k),
            remap: 0,
        };
        let source = PlantedSource::new(inner, Listed(vec![item.clone()], vec![plant]));
        let turned = supplied.turned(2, plant.rot);
        assert_eq!(item.far_copy(2, plant.rot).as_ref(), Some(&turned));
        let [clo, chi] = turned.cell_box(2, plant.at.0);
        let at = ClipCoord::of_chunk(2, VoxelCoord(plant.at.0).chunk());
        let out = coarse(&source, at);
        let bare = coarse(&inner, at);
        for z in clo[2] - 1..=chi[2] + 1 {
            for y in clo[1] - 1..=chi[1] + 1 {
                for x in clo[0] - 1..=chi[0] + 1 {
                    let c = [x, y, z];
                    let want = turned
                        .view()
                        .get([0, 1, 2].map(|i| c[i] - clo[i]))
                        .unwrap_or_else(|| cell(&bare, at, c));
                    assert_eq!(cell(&out, at, c), want, "turn {k} cell {c:?}");
                }
            }
        }
        // Levels 1 and 3 hold no copy: the inner source's cells.
        for level in [1, 3] {
            let at = ClipCoord::of_chunk(level, VoxelCoord(plant.at.0).chunk());
            assert_eq!(coarse(&source, at), coarse(&inner, at));
        }
        // The halo of the clip chunk holds the same cells.
        let mut halo = Halo::around(at.chunk, 4);
        assert_eq!(
            source.coarse_halo(at, MipRule::Half, &mut halo),
            ClipFill::Cells
        );
        for z in clo[2]..=chi[2] {
            let c = [clo[0], clo[1], z];
            assert_eq!(halo.get(VoxelCoord(c)), cell(&out, at, c));
        }
    }
    // Built: anchored at its middle column, the 4 x 4 trunk's level 2 is one column of wood
    // cells, 4 tall, the anchor in the middle of the copy's first cell in x and y.
    let built = Item::new(item.prefab.clone(), [2, 2, 0], 1).with_far(MipRule::Half);
    let c = built.far_copy(2, Rot::IDENTITY).expect("a level-2 copy");
    assert_eq!(c.cells.size(), [1, 1, 4]);
    assert_eq!(c.origin, [2, 2, 0]);
    assert!((0..4).all(|z| c.cells.get([0, 0, z]) == Some(WOOD)));
}

/// Plan 0199 Phase 1: `FarCopy` L3 crown retention keeps `>= 1` solid crown cell on a thin
/// `1`-voxel horizontal palm/plate prefab where raw `MipRule::Porous` drops to `0`.
#[test]
fn far_copy_retains_thin_one_voxel_crown_at_level_3() {
    // A 1-voxel-thick horizontal plate (`12 x 12 x 1`) — find a placement/anchor where raw
    // `Prefab::levels(..., MipRule::Porous)` drops level 3 completely to `None`.
    let plate = Prefab::from_fn([12, 12, 1], |[x, y, _]| {
        (((x as i32 - 6).abs() + (y as i32 - 6).abs()) <= 4).then_some(LEAF)
    });
    let mut found_raw_drop = false;
    for ax in 0..8 {
        for ay in 0..8 {
            let anchor = [ax, ay, 0];
            let raw = plate.levels(anchor, MipRule::Porous);
            let built = FarCopy::build(&plate, anchor, MipRule::Porous);
            let l3 = built[2]
                .as_ref()
                .expect("FarCopy::build must retain >= 1 solid crown cell at level 3");
            let mut solid_l3 = 0usize;
            l3.cells.for_each_written(|_, m| {
                if m == LEAF {
                    solid_l3 += 1;
                }
            });
            assert!(
                solid_l3 >= 1,
                "anchor {anchor:?}: expected >= 1 LEAF cell at L3"
            );
            if raw[2].is_none() {
                found_raw_drop = true;
            }
        }
    }
    assert!(
        found_raw_drop,
        "expected raw MipRule::Porous to drop level 3 to None for at least one anchor"
    );
}

/// ADR-0150 / Plan 0212 Phase 3: `FarCopy::build` drops levels `>= 4` when `max_dim < (2 << level)`
/// (`< 32` voxels at L4, `< 64` voxels at L5) across `Half`, `Porous`, and `AnySolid` while
/// keeping `L1..=L3` untouched and retaining L4/L5 for large prefabs.
#[test]
fn far_copy_cell_scale_cutoff_at_l4_and_l5() {
    let small = Prefab::uniform([24, 24, 31], LEAF);
    let mid = Prefab::uniform([32, 32, 48], LEAF);
    let tall = Prefab::uniform([64, 64, 64], LEAF);
    for rule in [MipRule::Half, MipRule::Porous, MipRule::AnySolid] {
        let s = FarCopy::build(&small, [12, 12, 0], rule);
        assert!(
            s[0].is_some() && s[1].is_some() && s[2].is_some(),
            "{rule:?}: small keeps L1..L3"
        );
        assert!(s[3].is_none(), "{rule:?}: < 32 voxels drops L4");
        assert!(s[4].is_none(), "{rule:?}: < 64 voxels drops L5");

        let m = FarCopy::build(&mid, [16, 16, 0], rule);
        assert!(
            m[0].is_some() && m[1].is_some() && m[2].is_some(),
            "{rule:?}: mid keeps L1..L3"
        );
        assert!(m[3].is_some(), "{rule:?}: >= 32 voxels keeps L4");
        assert!(m[4].is_none(), "{rule:?}: < 64 voxels drops L5");

        let t = FarCopy::build(&tall, [32, 32, 0], rule);
        assert!(t[3].is_some(), "{rule:?}: >= 32 voxels keeps L4");
        assert!(t[4].is_some(), "{rule:?}: >= 64 voxels keeps L5");
    }
}
