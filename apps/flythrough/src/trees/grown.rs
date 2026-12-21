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
    Capsule, Cone, Crowns, Disc, Ellipsoid, Envelope, GrowSettings, Pipe, Skeleton, TipBlobs,
    colonize, rasterize,
};
use svet_world::hash::mix64;
use svet_world::plant::{Drape, Layer};
use svet_world::{FIXED_ONE, MaterialId, Prefab, fixed::FIXED_HALF, plant::Item};

use super::species::{self, Class};
use super::{CANOPY_RULE, FAR_RULE, leaf_row};
use crate::outdoor::{
    BARK, BIRCH_LEAVES, BLUE_SPRUCE_LEAVES, COLUMNAR_LEAVES, GIANT_CONIFER_LEAVES, OAK_LEAVES,
    PINE_LEAVES, SCRUB_PINE_LEAVES, SLIM_PINE_LEAVES, TALL_BROAD_LEAVES, TALL_CONIFER_LEAVES,
    WILLOW_LEAVES,
};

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
    /// The size against Plan 0116's rows in fixed point ([`FIXED_ONE`] is one): the
    /// colonisation's lengths, the tip blobs and the roots' parameters scale by it
    /// ([`GrowSettings::scaled`]); the crown above is given at its size.
    pub scale: i64,
    /// The pipe model's tip radius (fixed point).
    pub pipe: i64,
    /// The footing's depth ([`svet_world::plant::Item::with_footing`]), or none.
    pub footing: Option<u8>,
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
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
    },
    Species {
        name: "conifer",
        crown: Crown::Cone {
            z: 5,
            radius: 18,
            height: 62,
        },
        points: 1200,
        influence: 14,
        kill: 3,
        step: 2 * FIXED_ONE,
        tips: Some(([4, 4, 2], 44)),
        roots: None,
        variants: 4,
        weight: 4,
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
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
        scale: FIXED_ONE,
        pipe: FIXED_HALF,
        footing: None,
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
    scale: FIXED_ONE,
    pipe: FIXED_HALF,
    footing: None,
};

/// Log variants per seed: grown in a capsule [`LOG_LENGTH`] voxels along x of radius 2.
pub const LOG_VARIANTS: usize = 4;

/// A log's length along its axis (local `+x` from its root), in voxels.
pub const LOG_LENGTH: i32 = 32;

const SPECIES_SALT: u64 = 0x6705_0000_0000_0001;
const ROOT_SALT: u64 = 0x6705_0000_0000_0002;
const LOG_SALT: u64 = 0x6705_0000_0000_0003;

/// `v` times the fixed-point `scale`, rounded to the nearest.
fn times(v: i64, scale: i64) -> i64 {
    (v * scale + FIXED_HALF).div_euclid(FIXED_ONE)
}

/// The roots of a tree: a disc of `radius` grown from the root node, in `material`, the
/// colonisation's lengths and the pipe's tip `scale` times Plan 0116's.
pub fn roots(seed: u64, radius: u32, scale: i64, material: MaterialId) -> Drape {
    let disc = Disc {
        center: [0, 0, 0],
        radius,
        thickness: 1,
    };
    let p = GrowSettings {
        root: [0, 0, 0],
        points: 120,
        influence: 8,
        kill: 3,
        step: 2 * FIXED_ONE,
        rounds: 60,
        tropism: [0, 0, 0],
    }
    .scaled(scale);
    let mut s = colonize(seed, &disc, p);
    s.radii(Pipe {
        tip: times(FIXED_HALF, scale),
    });
    Drape {
        skeleton: s,
        material,
        sink: 2,
    }
}

/// The skeleton (radii set) and the tip blobs of variant `v` of species row `index` (its place
/// in [`TREES`], or 3 for [`SHRUB`]) for `seed`.
pub fn species_skeleton(
    seed: u64,
    sp: &Species,
    index: usize,
    v: usize,
) -> (Skeleton, Option<TipBlobs>) {
    let s = variant_seed(seed, index, v);
    let env: Box<dyn Envelope> = match sp.crown {
        Crown::Ellipsoid { z, radii } => Box::new(Ellipsoid {
            center: [0, 0, z],
            radii,
        }),
        Crown::Cone { z, radius, height } => Box::new(Cone {
            base: [0, 0, z],
            radius,
            height,
        }),
    };
    let params = GrowSettings {
        root: [0, 0, 0],
        points: sp.points,
        influence: sp.influence,
        kill: sp.kill,
        step: sp.step,
        rounds: 200,
        tropism: [0, 0, 0],
    }
    .scaled(sp.scale);
    let mut skel = colonize(s, env.as_ref(), params);
    skel.radii(Pipe { tip: sp.pipe });
    let tips = sp.tips.map(|(radii, roughness)| {
        TipBlobs {
            seed: s,
            radii,
            roughness,
            material: leaf_row(seed, v + 16 * index),
        }
        .scaled(sp.scale)
    });
    (skel, tips)
}

fn variant_seed(seed: u64, index: usize, v: usize) -> u64 {
    mix64(seed ^ SPECIES_SALT ^ ((index as u64) << 32) ^ v as u64)
}

/// Variant `v` of species row `index` ([`species_skeleton`]) for `seed`, as an item.
pub fn grow_species(seed: u64, sp: &Species, index: usize, v: usize) -> Item {
    let (skel, tips) = species_skeleton(seed, sp, index, v);
    let g = rasterize(&skel, BARK, tips);
    let mut item = Item::new(Arc::new(g.prefab), g.root, sp.weight).with_far(CANOPY_RULE);
    if let Some(d) = sp.footing {
        item = item.with_footing(d);
    }
    match sp.roots {
        Some(r) => item.with_drape(roots(
            variant_seed(seed, index, v) ^ ROOT_SALT,
            r,
            sp.scale,
            BARK,
        )),
        None => item,
    }
}

/// Log variant `v` for `seed`: anchored one voxel under its lowest voxel over the root's
/// column, so it lies on the ground there; it rests.
pub fn grow_log(seed: u64, v: usize) -> Item {
    let skel = log_skeleton(seed, v);
    let g = rasterize(&skel, BARK, None);
    let lowest = lowest_z(&g.prefab);
    Item::new(Arc::new(g.prefab), [g.root[0], g.root[1], lowest - 1], 1)
        .resting()
        .with_far(CANOPY_RULE)
}

/// Log variant `v`'s skeleton (radii set) for `seed`.
pub fn log_skeleton(seed: u64, v: usize) -> Skeleton {
    let s = mix64(seed ^ LOG_SALT ^ v as u64);
    let env = Capsule {
        a: [0, 0, 0],
        b: [LOG_LENGTH, 0, 0],
        radius: 2,
    };
    let params = GrowSettings {
        root: [0, 0, 0],
        points: 120,
        influence: 6,
        kill: 2,
        step: 2 * FIXED_ONE,
        rounds: 100,
        tropism: [0, 0, 0],
    };
    let mut skel = colonize(s, &env, params);
    skel.radii(Pipe { tip: FIXED_ONE });
    skel
}

/// The lowest written z of `p`.
fn lowest_z(p: &Prefab) -> i32 {
    let s = p.size().map(|v| v as i32);
    (0..s[2])
        .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| p.get([x, y, z]).is_some())))
        .unwrap_or(0)
}

/// One build job: a tree row's variant, a shrub variant, a log variant, or a variant of a
/// tall or giant row of [`species::ROWS`] (its index, the variant), its far copies built
/// with it.
#[derive(Clone, Copy)]
enum Job {
    Tree(usize, usize),
    Shrub(usize),
    Log(usize),
    Class(usize, usize),
}

/// The grown items of a build, by class.
#[derive(Clone, Debug, Default)]
pub struct Built {
    /// Plan 0116's tree rows, by row then variant.
    pub trees: Vec<Item>,
    pub shrubs: Vec<Item>,
    pub logs: Vec<Item>,
    /// The tall and giant classes' variants, by row of [`species::ROWS`] then variant; empty
    /// unless asked for.
    pub tall: Vec<Item>,
    pub giants: Vec<Item>,
}

/// The grown items of every row for `seed`, built on up to `threads` threads (the result does
/// not depend on the count): the trees by row then variant, the shrubs, the logs.
pub fn build(seed: u64, threads: usize) -> (Vec<Item>, Vec<Item>, Vec<Item>) {
    let b = build_classes(seed, threads, false);
    (b.trees, b.shrubs, b.logs)
}

/// [`build`], and with `classes` the tall and giant rows' variants ([`species`]) too. The
/// distinct species crown clusters are pre-built in parallel before the variant jobs start so
/// no worker stalls waiting for another row's clusters; the giants are queued first so the
/// longest jobs start first.
pub fn build_classes(seed: u64, threads: usize, classes: bool) -> Built {
    let mut jobs = Vec::new();
    let crowns = if classes {
        for class in [Class::Giant, Class::Tall] {
            for (i, row) in species::rows_of(class) {
                jobs.extend((0..row.variants).map(|v| Job::Class(i, v)));
            }
        }
        build_crowns(seed, threads)
    } else {
        Vec::new()
    };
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
                let (jobs, next, crowns) = (&jobs, &next, &crowns);
                svet_render::threads::spawn_scoped_named(s, format!("grow {k}"), move || {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&job) = jobs.get(i) else { break };
                        out.push((i, grow_job(seed, job, crowns)));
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
    let mut out = Built::default();
    for (job, item) in jobs.iter().zip(built) {
        let item = item.expect("every job built");
        match job {
            Job::Tree(..) => out.trees.push(item),
            Job::Shrub(_) => out.shrubs.push(item),
            Job::Log(_) => out.logs.push(item),
            Job::Class(r, _) => match species::ROWS[*r].class {
                Class::Tall => out.tall.push(item),
                Class::Giant => out.giants.push(item),
            },
        }
    }
    out
}

/// Builds every row's crown cluster table in parallel on up to `threads` threads.
fn build_crowns(seed: u64, threads: usize) -> Vec<Crowns> {
    let count = species::ROWS.len();
    let next = AtomicUsize::new(0);
    let mut built: Vec<Option<Crowns>> = vec![None; count];
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads.clamp(1, count))
            .map(|k| {
                let next = &next;
                svet_render::threads::spawn_scoped_named(s, format!("grow crowns {k}"), move || {
                    let mut out = Vec::new();
                    loop {
                        let r = next.fetch_add(1, Ordering::Relaxed);
                        if r >= count {
                            break;
                        }
                        out.push((r, species::clusters(seed, r)));
                    }
                    out
                })
            })
            .collect();
        for w in workers {
            for (r, c) in w.join().expect("a grow crown worker panicked") {
                built[r] = Some(c);
            }
        }
    });
    built
        .into_iter()
        .map(|c| c.expect("every species crown built"))
        .collect()
}

fn grow_job(seed: u64, job: Job, crowns: &[Crowns]) -> Item {
    match job {
        Job::Tree(r, v) => grow_species(seed, &TREES[r], r, v),
        Job::Shrub(v) => grow_species(seed, &SHRUB, 3, v),
        Job::Log(v) => grow_log(seed, v),
        Job::Class(r, v) => species::grow(seed, r, v, &crowns[r]),
    }
}

/// The palettes a small tree of row `r` of [`TREES`] may wear in place of its own: its
/// family's ([`FAMILY_PALETTES`]).
pub const FAMILY_PALETTES: [&[[MaterialId; 3]]; 3] = [
    // The broadleaf: tall broadleaf, columnar, birch, willow and spreading oak.
    &[
        TALL_BROAD_LEAVES,
        COLUMNAR_LEAVES,
        BIRCH_LEAVES,
        WILLOW_LEAVES,
        OAK_LEAVES,
    ],
    // The conifer: spruce, blue spruce, giant conifer, Scots pine, lodgepole pine and scrub pine.
    &[
        TALL_CONIFER_LEAVES,
        BLUE_SPRUCE_LEAVES,
        GIANT_CONIFER_LEAVES,
        PINE_LEAVES,
        SLIM_PINE_LEAVES,
        SCRUB_PINE_LEAVES,
    ],
    // The bare tree has no leaves to remap.
    &[],
];

/// Plan 0116's tree items (`trees`, by row of [`TREES`] then variant, as [`build`] gives
/// them) with remaps to their family's palettes ([`FAMILY_PALETTES`]): a leaved variant `v`
/// may wear, in place of its own leaf row, row `v % 3` of each palette of its family, so a
/// small broadleaf never wears a conifer's colour; a bare row has no leaves to remap.
pub fn remap_small(seed: u64, trees: Vec<Item>) -> Vec<Item> {
    let mut rows = TREES
        .iter()
        .enumerate()
        .flat_map(|(r, sp)| (0..sp.variants).map(move |v| (r, v)));
    trees
        .into_iter()
        .map(|item| {
            let Some((r, v)) = rows.next() else {
                return item;
            };
            if TREES[r].tips.is_none() || FAMILY_PALETTES[r].is_empty() {
                return item;
            }
            let own = leaf_row(seed, v + 16 * r);
            let remaps = FAMILY_PALETTES[r]
                .iter()
                .map(|palette| vec![(own, palette[v % 3])])
                .collect();
            item.with_remaps(remaps)
        })
        .collect()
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
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 4,
            radius: 10,
            cross: vec![(0, 14)],
            items: shrubs,
            mixes: Vec::new(),
        },
        Layer {
            cell_log2: 6,
            radius: 48,
            cross: vec![(0, 28), (1, 10)],
            items: logs,
            mixes: Vec::new(),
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
