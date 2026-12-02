//! The grown trees (ADR-0091): species rows for `svet_world::grow`, built per seed into item
//! tables on the fly-through's own threads, and the three layers the hills plant them in.
//!
//! **A species** is an envelope, the colonisation's parameters, the tip blobs (or none) and a
//! root drape (or none). Broadleaf is an ellipsoid crown with tip blobs and roots; conifer a
//! cone with small blobs; shrub a small ellipsoid near the ground; bare the broadleaf's crown
//! with no blobs, with roots. A log is grown in a capsule along x, rests on the ground and has
//! no blobs. Every row's numbers are a first guess the owner's window picks among.
//!
//! **The layers**: 0 the trees (broadleaf, conifer, bare), 1 the shrubs (the shrub rows and
//! Plan 0115's clump and patch, [`crate::outdoor::vines::items`]) kept off the trees by a
//! cross radius, 2 the logs kept off both. A variant `v` of a species is grown from
//! `mix64(seed ^ salt ^ v)`, its tips in [`leaf_row`] of `v` and the row's index.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use svet_world::grow::{
    Capsule, Cone, Disc, Ellipsoid, Envelope, GrowParams, Pipe, TipBlobs, colonise, rasterise,
};
use svet_world::hash::mix64;
use svet_world::plant::{Drape, Layer};
use svet_world::{FIXED_HALF, FIXED_ONE, Item, Prefab};

use super::{FAR_RULE, leaf_row};
use crate::outdoor::BARK;

/// A species' crown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crown {
    /// An ellipsoid of `radii` about `(0, 0, z)` over the root.
    Ellipsoid { z: i32, radii: [u32; 3] },
    /// An upright cone of `radius` from `z` over the root, `height` tall.
    Cone { z: i32, radius: u32, height: u32 },
}

/// A species row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Species {
    pub name: &'static str,
    pub crown: Crown,
    /// Attraction points tried, influence and kill radii (voxels), the step (fixed point).
    pub points: u32,
    pub influence: u32,
    pub kill: u32,
    pub step: i64,
    /// Tip blob radii and roughness, or no blobs.
    pub tips: Option<([u32; 3], u8)>,
    /// A root drape grown in a disc of this radius, or none.
    pub roots: Option<u32>,
    /// Variants built per seed, and each one's weight in its layer.
    pub variants: usize,
    pub weight: u16,
}

/// The tree layer's species.
pub const TREES: [Species; 3] = [
    Species {
        name: "broadleaf",
        crown: Crown::Ellipsoid {
            z: 56,
            radii: [22, 22, 16],
        },
        points: 600,
        influence: 14,
        kill: 4,
        step: 2 * FIXED_ONE,
        tips: Some(([4, 4, 3], 48)),
        roots: Some(20),
        variants: 8,
        weight: 3,
    },
    Species {
        name: "conifer",
        crown: Crown::Cone {
            z: 14,
            radius: 14,
            height: 64,
        },
        points: 500,
        influence: 12,
        kill: 3,
        step: 2 * FIXED_ONE,
        tips: Some(([2, 2, 2], 32)),
        roots: None,
        variants: 4,
        weight: 2,
    },
    Species {
        name: "bare",
        crown: Crown::Ellipsoid {
            z: 50,
            radii: [20, 20, 14],
        },
        points: 400,
        influence: 14,
        kill: 4,
        step: 2 * FIXED_ONE,
        tips: None,
        roots: Some(18),
        variants: 4,
        weight: 1,
    },
];

/// The shrub layer's grown species.
pub const SHRUB: Species = Species {
    name: "shrub",
    crown: Crown::Ellipsoid {
        z: 7,
        radii: [8, 8, 6],
    },
    points: 150,
    influence: 6,
    kill: 2,
    step: 3 * FIXED_HALF,
    tips: Some(([3, 3, 2], 48)),
    roots: None,
    variants: 6,
    weight: 2,
};

/// Log variants per seed: grown in a capsule [`LOG_LENGTH`] voxels along x of radius 2.
pub const LOG_VARIANTS: usize = 4;

/// A log's length along its axis (local `+x` from its root), in voxels.
pub const LOG_LENGTH: i32 = 32;

const SPECIES_SALT: u64 = 0x6705_0000_0000_0001;
const ROOT_SALT: u64 = 0x6705_0000_0000_0002;
const LOG_SALT: u64 = 0x6705_0000_0000_0003;

/// The roots of a tree: a disc of `radius` grown from the root node, in [`BARK`].
fn roots(seed: u64, radius: u32) -> Drape {
    let disc = Disc {
        centre: [0, 0, 0],
        radius,
        thickness: 1,
    };
    let p = GrowParams {
        root: [0, 0, 0],
        points: 120,
        influence: 8,
        kill: 3,
        step: 2 * FIXED_ONE,
        rounds: 60,
    };
    let mut s = colonise(seed, &disc, p);
    s.radii(Pipe { tip: FIXED_HALF });
    Drape {
        skeleton: s,
        material: BARK,
        sink: 2,
    }
}

/// Variant `v` of species row `index` (its place in [`TREES`], or 3 for [`SHRUB`]) for `seed`.
pub fn grow_species(seed: u64, sp: &Species, index: usize, v: usize) -> Item {
    let s = mix64(seed ^ SPECIES_SALT ^ ((index as u64) << 32) ^ v as u64);
    let env: Box<dyn Envelope> = match sp.crown {
        Crown::Ellipsoid { z, radii } => Box::new(Ellipsoid {
            centre: [0, 0, z],
            radii,
        }),
        Crown::Cone { z, radius, height } => Box::new(Cone {
            base: [0, 0, z],
            radius,
            height,
        }),
    };
    let params = GrowParams {
        root: [0, 0, 0],
        points: sp.points,
        influence: sp.influence,
        kill: sp.kill,
        step: sp.step,
        rounds: 200,
    };
    let mut skel = colonise(s, env.as_ref(), params);
    skel.radii(Pipe { tip: FIXED_HALF });
    let tips = sp.tips.map(|(radii, roughness)| TipBlobs {
        seed: s,
        radii,
        roughness,
        material: leaf_row(seed, v + 16 * index),
    });
    let g = rasterise(&skel, BARK, tips);
    let item = Item::new(Arc::new(g.prefab), g.root, sp.weight).with_far(FAR_RULE);
    match sp.roots {
        Some(r) => item.with_drape(roots(s ^ ROOT_SALT, r)),
        None => item,
    }
}

/// Log variant `v` for `seed`: anchored one voxel under its lowest voxel over the root's
/// column, so it lies on the ground there; it rests.
pub fn grow_log(seed: u64, v: usize) -> Item {
    let s = mix64(seed ^ LOG_SALT ^ v as u64);
    let env = Capsule {
        a: [0, 0, 0],
        b: [LOG_LENGTH, 0, 0],
        radius: 2,
    };
    let params = GrowParams {
        root: [0, 0, 0],
        points: 120,
        influence: 6,
        kill: 2,
        step: 2 * FIXED_ONE,
        rounds: 100,
    };
    let mut skel = colonise(s, &env, params);
    skel.radii(Pipe { tip: FIXED_ONE });
    let g = rasterise(&skel, BARK, None);
    let lowest = lowest_z(&g.prefab);
    Item::new(Arc::new(g.prefab), [g.root[0], g.root[1], lowest - 1], 1)
        .resting()
        .with_far(FAR_RULE)
}

/// The lowest written z of `p`.
fn lowest_z(p: &Prefab) -> i32 {
    let s = p.size().map(|v| v as i32);
    (0..s[2])
        .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| p.get([x, y, z]).is_some())))
        .unwrap_or(0)
}

/// One build job: a tree row's variant, a shrub variant, or a log variant, its far copies
/// built with it.
#[derive(Clone, Copy)]
enum Job {
    Tree(usize, usize),
    Shrub(usize),
    Log(usize),
}

/// The grown items of every row for `seed`, built on up to `threads` threads (the result does
/// not depend on the count): the trees by row then variant, the shrubs, the logs.
pub fn build(seed: u64, threads: usize) -> (Vec<Item>, Vec<Item>, Vec<Item>) {
    let mut jobs = Vec::new();
    for (i, sp) in TREES.iter().enumerate() {
        jobs.extend((0..sp.variants).map(|v| Job::Tree(i, v)));
    }
    jobs.extend((0..SHRUB.variants).map(Job::Shrub));
    jobs.extend((0..LOG_VARIANTS).map(Job::Log));
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<Item>> = vec![None; jobs.len()];
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads.clamp(1, jobs.len()))
            .map(|k| {
                let (jobs, next) = (&jobs, &next);
                svet_render::spawn_scoped_named(s, format!("grow {k}"), move || {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&job) = jobs.get(i) else { break };
                        let item = match job {
                            Job::Tree(r, v) => grow_species(seed, &TREES[r], r, v),
                            Job::Shrub(v) => grow_species(seed, &SHRUB, 3, v),
                            Job::Log(v) => grow_log(seed, v),
                        };
                        out.push((i, item));
                    }
                    out
                })
            })
            .collect();
        for w in workers {
            for (i, item) in w.join().expect("a grow worker panicked") {
                built[i] = Some(item);
            }
        }
    });
    let mut items = built.into_iter().map(|i| i.expect("every job built"));
    let n_trees: usize = TREES.iter().map(|s| s.variants).sum();
    let trees = items.by_ref().take(n_trees).collect();
    let shrubs = items.by_ref().take(SHRUB.variants).collect();
    let logs = items.collect();
    (trees, shrubs, logs)
}

/// The hills' three layers over the built items, `extra` joining the shrub layer (the clump
/// and the patch, or a consumer's own prefab).
pub fn layers(
    trees: Vec<Item>,
    mut shrubs: Vec<Item>,
    logs: Vec<Item>,
    extra: Vec<Item>,
) -> Vec<Layer> {
    shrubs.extend(extra);
    vec![
        Layer {
            cell_log2: super::TREE_CELL_LOG2,
            radius: super::TREE_RADIUS,
            cross: vec![],
            items: trees,
        },
        Layer {
            cell_log2: 4,
            radius: 10,
            cross: vec![(0, 14)],
            items: shrubs,
        },
        Layer {
            cell_log2: 6,
            radius: 48,
            cross: vec![(0, 28), (1, 10)],
            items: logs,
        },
    ]
}

/// The clump and the patch of [`crate::outdoor::vines::items`] as items: the clump sunk one
/// voxel into the ground, the patch one voxel over it.
pub fn growth_items(seed: u64) -> Vec<Item> {
    let [clump, patch] = crate::outdoor::vines::items(seed);
    let c = clump.size().map(|v| v as i32);
    let p = patch.size().map(|v| v as i32);
    vec![
        Item::new(clump, [c[0] / 2, c[1] / 2, 1], 2).with_far(FAR_RULE),
        Item::new(patch, [p[0] / 2, p[1] / 2, -1], 2).with_far(FAR_RULE),
    ]
}
