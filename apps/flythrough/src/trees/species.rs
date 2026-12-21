//! The species of the tall and giant classes (`--woods sizes`): rows of seeded ranges on the
//! grower's big-crown shapes (`svet_world::grow`'s `Revolved`, `Union`, `Shell`, tropism,
//! `cap_root` and crowns at the tips).
//!
//! **A row** names a form, ranges for the height, the crown's radius, the lobe or tier count,
//! the lean and the tropism, a palette of three leaf rows and a bark row, and the scaffold's
//! and the clusters' colonisation. **A variant** `v` draws each range from a hash of the seed,
//! the row and `v`, so two variants of one row differ in height, girth, lobes and lean.
//!
//! **The crown** is a scaffold (a colonisation with a long step in the crown's envelope)
//! carrying whole small crowns at its tips: a set of cluster variants grown once per row
//! ([`clusters`]), cluster `i` leaved in the palette's row `i % 3`, so each leaf mass wears one
//! of the three rows by its tip's hash. The trunk's radius is capped ([`Drawn::cap`]).
//!
//! Every number here is a first guess the owner's window picks among. Integer throughout: a
//! direction is read from a 16-step table, a lean from a small-angle product.

use std::sync::Arc;

use svet_world::grow::{
    Cluster, Crowns, Ellipsoid, Envelope, GrowSettings, Pipe, Revolved, Shell, Skeleton, TipBlobs,
    Tips, Union, colonize, rasterize, rasterize_tips,
};
use svet_world::hash::{hash3, mix64};
use svet_world::{FIXED_ONE, MaterialId, fixed::FIXED_HALF, plant::Item};

use super::CANOPY_RULE;
use crate::outdoor::{
    BARK, BARK_DARK, BARK_GRAY, BARK_PALE, BARK_RED, BIRCH_LEAVES, BLUE_SPRUCE_LEAVES,
    COLUMNAR_LEAVES, GIANT_BROAD_LEAVES, GIANT_CONIFER_LEAVES, OAK_LEAVES, PINE_LEAVES,
    SCRUB_PINE_LEAVES, SLIM_PINE_LEAVES, TALL_BROAD_LEAVES, TALL_CONIFER_LEAVES, WILLOW_LEAVES,
};

/// A crown's form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A `Union` of ellipsoid lobes in a `Shell`.
    Lobed,
    /// A `Revolved` profile of open tiers, wide at each tier's foot, in a `Shell`.
    Tiered,
    /// A full-bodied scalloped conical spruce / fir crown tapering to a pointed spire.
    Conical,
    /// A narrow `Revolved` spindle.
    Columnar,
}

/// A size class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Tall,
    Giant,
}

/// The colonisation of a row's scaffold or its clusters (lengths in voxels, the step in fixed
/// point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colonize {
    pub points: u32,
    pub influence: u32,
    pub kill: u32,
    pub step: i64,
    pub rounds: u32,
}

impl Colonize {
    fn params(self, tropism: [i64; 3]) -> GrowSettings {
        GrowSettings {
            root: [0, 0, 0],
            points: self.points,
            influence: self.influence,
            kill: self.kill,
            step: self.step,
            rounds: self.rounds,
            tropism,
        }
    }
}

/// A species row (module docs). Ranges are inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: &'static str,
    pub class: Class,
    pub form: Form,
    /// The top of the crown's envelope over the root, in voxels.
    pub height: (u32, u32),
    /// The crown's widest radius, in voxels.
    pub radius: (u32, u32),
    /// Lobes (a lobed crown) or tiers (a tiered one); unused by a columnar one.
    pub parts: (u32, u32),
    /// Where the crown starts, in 256ths of the height.
    pub crown_from: u32,
    /// The core a `Shell` leaves empty, in 256ths of the crown (0: none).
    pub core: u16,
    /// The largest lean of the crown's centre off the trunk's base, in degrees.
    pub lean: u32,
    /// The tropism's z, in 1024ths of a pull (negative bends down).
    pub tropism: (i32, i32),
    /// The trunk's largest radius at the root, in voxels.
    pub cap: (u32, u32),
    pub scaffold: Colonize,
    /// A cluster's crown: an ellipsoid of these radii over its root, its colonisation, and its
    /// tip blobs' radii.
    pub cluster: [u32; 3],
    pub cluster_grow: Colonize,
    pub blob: [u32; 3],
    /// Cluster variants grown per seed (each leaved in palette row `i % 3`).
    pub clusters: usize,
    pub leaves: [MaterialId; 3],
    pub bark: MaterialId,
    /// A root drape's radius range, or none.
    pub roots: Option<(u32, u32)>,
    /// The footing's depth ([`svet_world::plant::Item::with_footing`]).
    pub footing: u8,
    pub variants: usize,
    pub weight: u16,
}

/// A lobed broadleaf of 13 to 23 m.
pub const TALL_BROADLEAF: Row = Row {
    name: "tall broadleaf",
    class: Class::Tall,
    form: Form::Lobed,
    height: (130, 225),
    radius: (34, 58),
    parts: (2, 4),
    crown_from: 0,
    core: 150,
    lean: 8,
    tropism: (0, 160),
    cap: (5, 8),
    scaffold: Colonize {
        points: 500,
        influence: 24,
        kill: 8,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [8, 8, 6],
    cluster_grow: Colonize {
        points: 150,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [3, 3, 2],
    clusters: 6,
    leaves: TALL_BROAD_LEAVES,
    bark: BARK,
    roots: Some((36, 54)),
    footing: 12,
    variants: 6,
    weight: 3,
};

/// A lush conical Norway / balsam spruce of 15 to 23.5 m: low sweeping skirt close to the
/// ground, dense scalloped tiers tapering to a pointed spire in deep-pine green.
pub const TALL_CONIFER: Row = Row {
    name: "spruce",
    class: Class::Tall,
    form: Form::Conical,
    height: (150, 235),
    radius: (36, 56),
    parts: (6, 9),
    crown_from: 16,
    core: 0,
    lean: 2,
    tropism: (40, 120),
    cap: (4, 6),
    scaffold: Colonize {
        points: 2400,
        influence: 24,
        kill: 7,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [7, 7, 4],
    cluster_grow: Colonize {
        points: 130,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [4, 4, 2],
    clusters: 6,
    leaves: TALL_CONIFER_LEAVES,
    bark: BARK_DARK,
    roots: None,
    footing: 12,
    variants: 6,
    weight: 4,
};

/// A columnar tree of 14 to 22 m with pale bark.
pub const COLUMNAR: Row = Row {
    name: "columnar",
    class: Class::Tall,
    form: Form::Columnar,
    height: (140, 220),
    radius: (12, 19),
    parts: (0, 0),
    crown_from: 40,
    core: 0,
    lean: 3,
    tropism: (200, 360),
    cap: (4, 6),
    scaffold: Colonize {
        points: 360,
        influence: 14,
        kill: 5,
        step: 3 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [5, 5, 5],
    cluster_grow: Colonize {
        points: 90,
        influence: 5,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [2, 2, 2],
    clusters: 6,
    leaves: COLUMNAR_LEAVES,
    bark: BARK_PALE,
    roots: None,
    footing: 12,
    variants: 6,
    weight: 1,
};

/// A lobed giant broadleaf of 38 to 52 m with roots and a footing.
pub const GIANT_BROADLEAF: Row = Row {
    name: "giant broadleaf",
    class: Class::Giant,
    form: Form::Lobed,
    height: (380, 520),
    radius: (110, 150),
    parts: (3, 5),
    crown_from: 0,
    core: 160,
    lean: 6,
    tropism: (-60, 120),
    cap: (16, 25),
    scaffold: Colonize {
        points: 1500,
        influence: 36,
        kill: 12,
        step: 6 * FIXED_ONE,
        rounds: 300,
    },
    cluster: [8, 8, 6],
    cluster_grow: Colonize {
        points: 150,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [3, 3, 2],
    clusters: 6,
    leaves: GIANT_BROAD_LEAVES,
    bark: BARK_GRAY,
    roots: Some((80, 120)),
    footing: 24,
    variants: 4,
    weight: 1,
};

/// A giant conifer of 42 to 58 m: a clear trunk to about 60 % of its height under a narrow
/// tiered crown, red-brown bark and a footing.
pub const GIANT_CONIFER: Row = Row {
    name: "giant conifer",
    class: Class::Giant,
    form: Form::Tiered,
    height: (420, 575),
    radius: (52, 78),
    parts: (6, 9),
    crown_from: 154,
    core: 110,
    lean: 3,
    tropism: (200, 360),
    cap: (14, 22),
    scaffold: Colonize {
        points: 3000,
        influence: 28,
        kill: 9,
        step: 6 * FIXED_ONE,
        rounds: 300,
    },
    cluster: [8, 8, 5],
    cluster_grow: Colonize {
        points: 110,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [3, 3, 2],
    clusters: 6,
    leaves: GIANT_CONIFER_LEAVES,
    bark: BARK_RED,
    roots: None,
    footing: 24,
    variants: 4,
    weight: 1,
};

/// A Scots / umbrella pine of 13 to 19.5 m: high bare red-brown trunk carrying a wide flat
/// umbrella of horizontal needle pads.
pub const TALL_PINE: Row = Row {
    name: "scots pine",
    class: Class::Tall,
    form: Form::Lobed,
    height: (130, 195),
    radius: (34, 52),
    parts: (3, 5),
    crown_from: 164,
    core: 120,
    lean: 7,
    tropism: (40, 160),
    cap: (4, 7),
    scaffold: Colonize {
        points: 520,
        influence: 26,
        kill: 8,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [9, 9, 2],
    cluster_grow: Colonize {
        points: 110,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [4, 4, 1],
    clusters: 6,
    leaves: PINE_LEAVES,
    bark: BARK_RED,
    roots: None,
    footing: 12,
    variants: 4,
    weight: 3,
};

/// A lodgepole slim pine of 14 to 20.5 m: slender red-bark pole with narrow open whorls over
/// a clear lower trunk.
pub const SLIM_PINE: Row = Row {
    name: "lodgepole pine",
    class: Class::Tall,
    form: Form::Tiered,
    height: (140, 205),
    radius: (15, 23),
    parts: (5, 8),
    crown_from: 110,
    core: 120,
    lean: 4,
    tropism: (120, 240),
    cap: (3, 5),
    scaffold: Colonize {
        points: 1100,
        influence: 18,
        kill: 6,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [6, 6, 2],
    cluster_grow: Colonize {
        points: 90,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [3, 3, 1],
    clusters: 6,
    leaves: SLIM_PINE_LEAVES,
    bark: BARK_RED,
    roots: None,
    footing: 12,
    variants: 4,
    weight: 2,
};

/// A twisted scrub pine of 6.8 to 10.8 m: wind-swept leaning trunk, gnarled roots and flat
/// asymmetric sage-olive needle pads.
pub const SCRUB_PINE: Row = Row {
    name: "scrub pine",
    class: Class::Tall,
    form: Form::Lobed,
    height: (68, 108),
    radius: (28, 44),
    parts: (2, 4),
    crown_from: 80,
    core: 110,
    lean: 16,
    tropism: (-120, 40),
    cap: (4, 6),
    scaffold: Colonize {
        points: 360,
        influence: 20,
        kill: 7,
        step: 3 * FIXED_ONE,
        rounds: 180,
    },
    cluster: [7, 7, 2],
    cluster_grow: Colonize {
        points: 90,
        influence: 5,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 90,
    },
    blob: [3, 3, 1],
    clusters: 6,
    leaves: SCRUB_PINE_LEAVES,
    bark: BARK_DARK,
    roots: Some((22, 34)),
    footing: 10,
    variants: 4,
    weight: 1,
};

/// A silver birch of 13.5 to 21 m: slender pale-bark trunk and airy drooping fine-leaved crown.
pub const BIRCH: Row = Row {
    name: "silver birch",
    class: Class::Tall,
    form: Form::Lobed,
    height: (135, 210),
    radius: (22, 34),
    parts: (3, 5),
    crown_from: 96,
    core: 155,
    lean: 6,
    tropism: (-140, -40),
    cap: (3, 5),
    scaffold: Colonize {
        points: 420,
        influence: 20,
        kill: 7,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [6, 6, 5],
    cluster_grow: Colonize {
        points: 95,
        influence: 5,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 90,
    },
    blob: [2, 2, 2],
    clusters: 6,
    leaves: BIRCH_LEAVES,
    bark: BARK_PALE,
    roots: None,
    footing: 12,
    variants: 4,
    weight: 2,
};

/// A weeping willow of 12.5 to 18.5 m: wide arching grey-bark crown with strong downward
/// tropism and hanging curtain foliage cascading below the boughs.
pub const WILLOW: Row = Row {
    name: "weeping willow",
    class: Class::Tall,
    form: Form::Lobed,
    height: (125, 185),
    radius: (50, 72),
    parts: (4, 6),
    crown_from: 130,
    core: 145,
    lean: 6,
    tropism: (-340, -220),
    cap: (6, 9),
    scaffold: Colonize {
        points: 560,
        influence: 28,
        kill: 9,
        step: 4 * FIXED_ONE,
        rounds: 200,
    },
    cluster: [4, 4, 14],
    cluster_grow: Colonize {
        points: 110,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [2, 2, 4],
    clusters: 6,
    leaves: WILLOW_LEAVES,
    bark: BARK_GRAY,
    roots: Some((30, 46)),
    footing: 12,
    variants: 4,
    weight: 2,
};

/// A spreading buttressed ancient oak of 15.5 to 22.5 m: stout leaning trunk, heavy root
/// buttresses and a broad billowing crown.
pub const SPREADING_OAK: Row = Row {
    name: "spreading oak",
    class: Class::Tall,
    form: Form::Lobed,
    height: (155, 225),
    radius: (56, 82),
    parts: (4, 6),
    crown_from: 88,
    core: 155,
    lean: 10,
    tropism: (-40, 80),
    cap: (9, 13),
    scaffold: Colonize {
        points: 620,
        influence: 28,
        kill: 9,
        step: 4 * FIXED_ONE,
        rounds: 220,
    },
    cluster: [9, 9, 6],
    cluster_grow: Colonize {
        points: 140,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 100,
    },
    blob: [3, 3, 2],
    clusters: 6,
    leaves: OAK_LEAVES,
    bark: BARK_DARK,
    roots: Some((45, 68)),
    footing: 16,
    variants: 4,
    weight: 2,
};

/// A young-to-mid conical blue spruce / fir of 10.5 to 16.5 m: low sweeping skirt nearly
/// brushing the ground, dense feathery boughs and silvery blue-spruce needles.
pub const BLUE_SPRUCE: Row = Row {
    name: "blue spruce",
    class: Class::Tall,
    form: Form::Conical,
    height: (105, 165),
    radius: (28, 46),
    parts: (5, 8),
    crown_from: 14,
    core: 0,
    lean: 2,
    tropism: (40, 120),
    cap: (3, 5),
    scaffold: Colonize {
        points: 1800,
        influence: 20,
        kill: 6,
        step: 3 * FIXED_ONE,
        rounds: 180,
    },
    cluster: [6, 6, 3],
    cluster_grow: Colonize {
        points: 110,
        influence: 6,
        kill: 2,
        step: 3 * FIXED_HALF,
        rounds: 90,
    },
    blob: [3, 3, 2],
    clusters: 6,
    leaves: BLUE_SPRUCE_LEAVES,
    bark: BARK_DARK,
    roots: None,
    footing: 10,
    variants: 4,
    weight: 4,
};

/// Every row, by index: the original five rows (0..5), then the pine variants, broadleaf
/// species and blue spruce added by Plan 0159 (5..12).
pub const ROWS: [Row; 12] = [
    TALL_BROADLEAF,
    TALL_CONIFER,
    COLUMNAR,
    GIANT_BROADLEAF,
    GIANT_CONIFER,
    TALL_PINE,
    SLIM_PINE,
    SCRUB_PINE,
    BIRCH,
    WILLOW,
    SPREADING_OAK,
    BLUE_SPRUCE,
];

/// The rows of `class`, with their indices in [`ROWS`].
pub fn rows_of(class: Class) -> impl Iterator<Item = (usize, &'static Row)> {
    ROWS.iter()
        .enumerate()
        .filter(move |(_, r)| r.class == class)
}

const ROW_SALT: u64 = 0x5BEC_0000_0000_0001;
const CLUSTER_SALT: u64 = 0x5BEC_0000_0000_0002;
const ROOT_SALT: u64 = 0x5BEC_0000_0000_0003;

/// cos and sin of `k` sixteenths of a turn, in thousandths.
const COS16: [i32; 16] = [
    1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383, 707, 924,
];

fn dir16(k: u64) -> [i32; 2] {
    let k = (k % 16) as usize;
    [COS16[k], COS16[(k + 12) % 16]]
}

/// What a variant draws from its row's ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub height: u32,
    pub radius: u32,
    pub parts: u32,
    /// The crown's centre off the trunk's base, in voxels.
    pub lean: [i32; 2],
    /// The tropism's z (fixed point).
    pub tropism: i64,
    /// The trunk's cap (fixed point).
    pub cap: i64,
    pub roots: Option<u32>,
    /// The variant's own seed.
    pub seed: u64,
}

/// Variant `v` of row `index` for `seed`: each range drawn from its own hash.
pub fn draw(seed: u64, index: usize, v: usize) -> Drawn {
    let row = &ROWS[index];
    let s = mix64(seed ^ ROW_SALT ^ ((index as u64) << 32) ^ v as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, (lo, hi): (u32, u32)| lo + (h(k) % u64::from(hi - lo + 1)) as u32;
    let height = pick(0, row.height);
    let radius = pick(1, row.radius);
    let parts = pick(2, row.parts);
    let deg = pick(3, (0, row.lean));
    let crown_h = height * (256 - row.crown_from) / 256;
    // A small-angle lean: the offset is the crown's mid height times the angle in radians
    // (17.45 thousandths a degree).
    let off = ((height - crown_h / 2) * deg * 1745 / 100_000) as i32;
    let d = dir16(h(4));
    let lean = [d[0] * off / 1000, d[1] * off / 1000];
    let (tlo, thi) = row.tropism;
    let t = tlo + (h(5) % (thi - tlo + 1) as u64) as i32;
    let cap = i64::from(pick(6, row.cap)) * FIXED_ONE;
    let roots = row.roots.map(|r| pick(7, r));
    Drawn {
        height,
        radius,
        parts,
        lean,
        tropism: i64::from(t) * FIXED_ONE / 1024,
        cap,
        roots,
        seed: s,
    }
}

/// Whether `row` is a weeping species whose tip clusters hang downward from branch tips.
fn is_weeping(row: &Row) -> bool {
    row.tropism.1 <= -200
}

/// The crown envelope of `row` as `d` draws it: its top `d.height - row.cluster[2] * 2` over
/// the root (or `d.height - row.blob[2]` for weeping rows whose clusters hang below the tips),
/// so the clusters on its tips reach about the drawn height.
pub fn envelope(row: &Row, d: &Drawn) -> Box<dyn Envelope> {
    let top = if is_weeping(row) {
        d.height as i32 - row.blob[2] as i32
    } else {
        d.height as i32 - 2 * row.cluster[2] as i32
    };
    let from = (d.height * row.crown_from / 256) as i32;
    let r = d.radius as i32;
    let [ox, oy] = d.lean;
    match row.form {
        Form::Lobed => {
            // The crown's vertical radius three quarters of its horizontal one (or clamped to
            // `(top - from) / 2` when `crown_from > 0` lifts a high umbrella crown), its top at
            // `top`; lobes on a ring of three eighths the radius, each five eighths of the crown.
            let rz = if row.crown_from > 0 {
                ((top - from).max(8) / 2).min(r * 3 / 4).max(6)
            } else {
                r * 3 / 4
            };
            let cz = top - rz;
            let lobes: Vec<Box<dyn Envelope>> = (0..d.parts)
                .map(|i| {
                    let a = dir16(u64::from(i) * 16 / u64::from(d.parts) + (d.seed & 3));
                    let ring = r * 3 / 8;
                    let lz = hash3(d.seed, [i as i32, 1, 0]) % (rz as u64 / 3 + 1);
                    Box::new(Ellipsoid {
                        center: [
                            ox + a[0] * ring / 1000,
                            oy + a[1] * ring / 1000,
                            cz - rz / 6 + lz as i32,
                        ],
                        radii: [r * 5 / 8, r * 5 / 8, rz * 3 / 4].map(|v| v.max(4) as u32),
                    }) as Box<dyn Envelope>
                })
                .chain(std::iter::once(Box::new(Ellipsoid {
                    center: [ox, oy, cz],
                    radii: [r * 3 / 4, r * 3 / 4, rz].map(|v| v.max(4) as u32),
                }) as Box<dyn Envelope>))
                .collect();
            Box::new(Shell {
                outer: Union(lobes),
                core: row.core,
            })
        }
        Form::Tiered => {
            // Per tier, wide at its foot and narrowing to two fifths, each tier a little
            // narrower than the one under it; the last entry the tip.
            let n = d.parts.max(1) as i32;
            let mut radii = Vec::new();
            for t in 0..n {
                let w = r * (n - t + 1) / (n + 1);
                radii.extend([w, w * 2 / 5, w * 2 / 5]);
            }
            radii.push(0);
            Box::new(Shell {
                outer: Revolved {
                    base: [ox, oy, from],
                    height: (top - from).max(8) as u32,
                    radii: radii.into_iter().map(|v| v.max(0) as u16).collect(),
                },
                core: row.core,
            })
        }
        Form::Conical => {
            // Full-bodied spruce / fir cone: wide low skirt tapering smoothly with gentle
            // scalloped bough tiers to a crisp pointed leader spire.
            let n = d.parts.max(1) as i32;
            let mut radii = Vec::with_capacity((2 * n + 2) as usize);
            for t in 0..n {
                let w = r * (n - t) / n;
                radii.push(w);
                radii.push((w * 78 / 100).max(2));
            }
            radii.push(2);
            radii.push(0);
            Box::new(Shell {
                outer: Revolved {
                    base: [ox, oy, from],
                    height: (top - from).max(8) as u32,
                    radii: radii.into_iter().map(|v| v.max(0) as u16).collect(),
                },
                core: row.core,
            })
        }
        Form::Columnar => {
            let radii = [6, 10, 10, 9, 7, 3].map(|k| (r * k / 10) as u16).to_vec();
            Box::new(Revolved {
                base: [ox, oy, from],
                height: (top - from).max(8) as u32,
                radii,
            })
        }
    }
}

/// Row `index`'s cluster variants for `seed`: small crowns, cluster `i` leaved in the
/// palette's row `i % 3`, each with its root node's radius.
pub fn clusters(seed: u64, index: usize) -> Crowns {
    let row = &ROWS[index];
    let list = (0..row.clusters)
        .map(|i| {
            let s = mix64(seed ^ CLUSTER_SALT ^ ((index as u64) << 32) ^ i as u64);
            let [rx, ry, rz] = row.cluster;
            let (center_z, tropism) = if is_weeping(row) {
                (-(rz as i32 + 1), [0, 0, -FIXED_HALF])
            } else {
                (rz as i32 + 1, [0; 3])
            };
            let env = Ellipsoid {
                center: [0, 0, center_z],
                radii: [rx, ry, rz],
            };
            let mut skel = colonize(s, &env, row.cluster_grow.params(tropism));
            skel.radii(Pipe { tip: FIXED_HALF });
            let radius = skel.nodes[0].radius;
            let tips = TipBlobs {
                seed: s,
                radii: row.blob,
                roughness: 48,
                material: row.leaves[i % 3],
            };
            Cluster {
                grown: rasterize(&skel, row.bark, Some(tips)),
                radius,
            }
        })
        .collect();
    Crowns::new(mix64(seed ^ CLUSTER_SALT ^ index as u64), list)
}

/// Variant `v` of row `index`'s scaffold (radii set, the trunk capped) and its tips, the
/// clusters `crowns` ([`clusters`]) picked per tip by the variant's seed.
pub fn skeleton(seed: u64, index: usize, v: usize, crowns: &Crowns) -> (Skeleton, Tips) {
    let row = &ROWS[index];
    let d = draw(seed, index, v);
    let env = envelope(row, &d);
    let mut skel = colonize(d.seed, env.as_ref(), row.scaffold.params([0, 0, d.tropism]));
    let mut c = crowns.clone();
    c.seed = d.seed;
    let tips = Tips::Crowns(c);
    skel.radii_by(|i| tips.tip_radius(i, FIXED_HALF));
    skel.cap_root(d.cap);
    (skel, tips)
}

/// Seeded per-crown leaf-palette shade remaps for a species' `[l0, l1, l2]` palette (Plan 0159
/// Phase 2): cyclic and light/deep shade shifts strictly within the row's own leaf rows.
pub fn crown_remaps(leaves: [MaterialId; 3]) -> Vec<Vec<(MaterialId, MaterialId)>> {
    let [l0, l1, l2] = leaves;
    vec![
        vec![(l0, l1), (l1, l2), (l2, l0)],
        vec![(l0, l2), (l1, l0), (l2, l1)],
        vec![(l0, l1), (l2, l0)],
        vec![(l0, l2), (l1, l0)],
    ]
}

/// Variant `v` of row `index` for `seed` as an item: its far copies, its footing, its
/// seeded per-crown leaf-palette shade remaps (Plan 0159 Phase 2), and its roots when the row
/// has them.
pub fn grow(seed: u64, index: usize, v: usize, crowns: &Crowns) -> Item {
    let row = &ROWS[index];
    let (skel, tips) = skeleton(seed, index, v, crowns);
    let g = rasterize_tips(&skel, row.bark, &tips);
    let item = Item::new(Arc::new(g.prefab), g.root, row.weight)
        .with_far(CANOPY_RULE)
        .with_footing(row.footing)
        .with_remaps(crown_remaps(row.leaves));
    let d = draw(seed, index, v);
    match d.roots {
        // The roots' colonisation scaled with the drape, Plan 0116's broadleaf's at radius 20.
        Some(r) => item.with_drape(super::grown::roots(
            d.seed ^ ROOT_SALT,
            r,
            i64::from(r) * FIXED_ONE / 20,
            row.bark,
        )),
        None => item,
    }
}

/// [`grow`] with row `index`'s clusters grown here: one variant on its own.
pub fn grow_row(seed: u64, index: usize, v: usize) -> Item {
    grow(seed, index, v, &clusters(seed, index))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant draws inside its row's ranges, and two variants of a row differ.
    #[test]
    fn variants_draw_inside_their_ranges() {
        for (i, row) in ROWS.iter().enumerate() {
            let drawn: Vec<Drawn> = (0..row.variants).map(|v| draw(1, i, v)).collect();
            for d in &drawn {
                assert!((row.height.0..=row.height.1).contains(&d.height), "{d:?}");
                assert!((row.radius.0..=row.radius.1).contains(&d.radius), "{d:?}");
                assert!((row.parts.0..=row.parts.1).contains(&d.parts), "{d:?}");
                let cap = d.cap / FIXED_ONE;
                assert!((i64::from(row.cap.0)..=i64::from(row.cap.1)).contains(&cap));
                let off2 = i64::from(d.lean[0]).pow(2) + i64::from(d.lean[1]).pow(2);
                // Small-angle upper bound for the row's lean (`17.45 / 1000` rad/deg + rounding).
                let max_off = i64::from(d.height) * i64::from(row.lean) * 18 / 1000 + 2;
                assert!(off2 <= max_off * max_off, "{d:?}");
            }
            assert!(
                drawn
                    .windows(2)
                    .any(|w| (w[0].height, w[0].radius) != (w[1].height, w[1].radius)),
                "{}",
                row.name
            );
        }
    }

    /// A row's clusters are leaved in its palette, row `i % 3` for cluster `i`, on its bark.
    #[test]
    fn clusters_wear_the_palette() {
        for (i, row) in ROWS.iter().enumerate() {
            let c = clusters(1, i);
            for v in 0..c.len() as u32 {
                let (p, _) = c.turned(v, 0);
                let s = p.size().map(|x| x as i32);
                let mut seen = Vec::new();
                for z in 0..s[2] {
                    for y in 0..s[1] {
                        for x in 0..s[0] {
                            if let Some(m) = p.get([x, y, z])
                                && !seen.contains(&m)
                            {
                                seen.push(m);
                            }
                        }
                    }
                }
                seen.sort_unstable();
                let mut want = vec![row.bark, row.leaves[v as usize % 3]];
                want.sort_unstable();
                assert_eq!(seen, want, "{} cluster {v}", row.name);
            }
        }
    }

    /// Every species row's seeded per-crown leaf-palette shade remaps map strictly within its
    /// own leaf palette and never remap its bark, and `grow_row` attaches them to built items.
    #[test]
    fn crown_shade_remaps_stay_inside_species_leaf_palette() {
        for row in &ROWS {
            let remaps = crown_remaps(row.leaves);
            assert_eq!(remaps.len(), 4, "{} remaps", row.name);
            for (k, remap) in remaps.iter().enumerate() {
                assert!(!remap.is_empty(), "{} remap {k}", row.name);
                for &(from, to) in remap {
                    assert!(row.leaves.contains(&from), "{} from {from}", row.name);
                    assert!(row.leaves.contains(&to), "{} to {to}", row.name);
                    assert_ne!(from, row.bark);
                    assert_ne!(to, row.bark);
                    assert!(crate::outdoor::is_leaf(to));
                }
            }
        }
        for i in [5usize, 9] {
            let item = grow_row(1, i, 0);
            assert_eq!(item.remaps.len(), 4, "{} attached remaps", ROWS[i].name);
        }
    }
}
