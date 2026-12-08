//! The castle as a list of parts, each a castle-local box and an integer rule, and the shapes
//! the rules share: pointed arches, merlons, octagons and sixteenths of a turn.

use crate::{BOX_HI, BOX_LO, Fortress, PLINTH, TORCH};

/// The stage a part's voxels are built in: the `.vox` puts each tile's voxels of a stage in a
/// model on a layer named for it ([`Stage::name`]), layers in this order, so a staged reveal
/// raises the castle stage by stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// The stone the castle stands on.
    Plinth,
    /// The curtain walls, the church's walls and vault, and the dungeon's rooms.
    Walls,
    /// The towers, the gatehouse and the stair house.
    Towers,
    /// The roofs and spires.
    Roofs,
    /// The windows: their glass and tracery.
    Glass,
    /// What stands in the castle: doors, bars, the portcullis, torches.
    Fittings,
}

impl Stage {
    pub const ALL: [Self; 6] = [
        Self::Plinth,
        Self::Walls,
        Self::Towers,
        Self::Roofs,
        Self::Glass,
        Self::Fittings,
    ];

    /// The layer's name in the `.vox`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Plinth => "plinth",
            Self::Walls => "walls",
            Self::Towers => "towers",
            Self::Roofs => "roofs",
            Self::Glass => "glass",
            Self::Fittings => "fittings",
        }
    }

    /// The stage's layer id in the `.vox`: its place in [`Stage::ALL`].
    pub fn layer(self) -> i32 {
        self as i32
    }
}

/// The rule of a part: the index and the stage it gives the voxel at castle-local `(u, v, w)`,
/// or `None` to leave the voxel to earlier parts.
type Rule = Box<dyn Fn(i32, i32, i32) -> Option<(u8, Stage)> + Send + Sync>;

/// A part of the castle: a castle-local box (minimum inclusive, maximum exclusive), the
/// non-zero indices its rule can give, its rule over the voxels inside the box, and the
/// source file that made it ([`part_files`]). Index 0 is air above the floor and needs no
/// declaring.
pub(crate) struct Part {
    pub(crate) lo: [i32; 3],
    pub(crate) hi: [i32; 3],
    pub(crate) indices: Vec<u8>,
    pub(crate) rule: Rule,
    pub(crate) file: &'static str,
}

impl Part {
    #[track_caller]
    pub(crate) fn new(
        stage: Stage,
        indices: &[u8],
        lo: [i32; 3],
        hi: [i32; 3],
        rule: impl Fn(i32, i32, i32) -> Option<u8> + Send + Sync + 'static,
    ) -> Self {
        Self::staged(indices, lo, hi, move |u, v, w| {
            rule(u, v, w).map(|i| (i, stage))
        })
    }

    /// A part whose rule names each voxel's stage itself: one rule over a structure whose
    /// walls, glass and roofs are built in different stages.
    #[track_caller]
    pub(crate) fn staged(
        indices: &[u8],
        lo: [i32; 3],
        hi: [i32; 3],
        rule: impl Fn(i32, i32, i32) -> Option<(u8, Stage)> + Send + Sync + 'static,
    ) -> Self {
        Self {
            lo,
            hi,
            indices: indices.to_vec(),
            rule: Box::new(rule),
            file: std::panic::Location::caller().file(),
        }
    }

    /// A box filled with one index.
    #[track_caller]
    pub(crate) fn fill(stage: Stage, lo: [i32; 3], hi: [i32; 3], index: u8) -> Self {
        Self::new(stage, &[index], lo, hi, move |_, _, _| Some(index))
    }

    pub(crate) fn meets(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        (0..3).all(|k| self.lo[k] < hi[k] && lo[k] < self.hi[k])
    }
}

/// `a * a + b * b` in `i64`.
pub(crate) fn d2(a: i32, b: i32) -> i64 {
    let (a, b) = (i64::from(a), i64::from(b));
    a * a + b * b
}

/// A two-centred pointed arch standing on `h = 0` over the `2 * half` voxels `d` in
/// `-half..half` across its span: true inside the opening. Each side is an arc of radius `2 *
/// half` centered on the springing line at the opposite jamb, so the apex rises `half * sqrt(3)`
/// above the springing line, which sits that far below `height`. Evaluated at voxel centres in
/// doubled coordinates, so the opening is symmetric about the span's centre line.
pub(crate) fn pointed_arch(d: i32, h: i32, half: i32, height: i32) -> bool {
    let x = 2 * d + 1;
    if h < 0 || x.abs() >= 2 * half {
        return false;
    }
    let spring = height - half * 1732 / 1000;
    if h < spring {
        return true;
    }
    let y = 2 * (h - spring) + 1;
    let r2 = 16 * i64::from(half) * i64::from(half);
    d2(x + 2 * half, y) < r2 && d2(x - 2 * half, y) < r2
}

/// A merlon's pattern along a parapet: solid for the first 6 of every 12 voxels of `s`.
pub(crate) fn merlon(s: i32) -> bool {
    s.rem_euclid(12) < 6
}

/// A round tower's merlons: a checker of 6-voxel cells around the ring.
pub(crate) fn ring_merlon(du: i32, dv: i32) -> bool {
    (du.div_euclid(6) + dv.div_euclid(6)).rem_euclid(2) == 0
}

/// The octagon's distance from its centre, times 1000: the largest of `|a|`, `|b|` and
/// `(|a| + |b|) / sqrt(2)`, so `oct(a, b) <= 1000 r` is a regular octagon of inradius `r`.
pub(crate) fn oct(a: i32, b: i32) -> i64 {
    let (a, b) = (i64::from(a.abs()), i64::from(b.abs()));
    (1000 * a).max(1000 * b).max(707 * (a + b))
}

/// Which sixteenth of a turn `(du, dv)` lies in, counter-clockwise from `+u`: 0 to 15, sector
/// `s` spanning `[45 s / 2, 45 (s + 1) / 2)` degrees; 0 at the centre. Integer only: the
/// point is turned into the first quadrant and compared against the tangent of 45 / 2
/// degrees, `4142 / 10000`.
pub(crate) fn sector16(du: i32, dv: i32) -> i32 {
    let (q, x, y) = if du > 0 && dv >= 0 {
        (0, du, dv)
    } else if du <= 0 && dv > 0 {
        (1, dv, -du)
    } else if du < 0 && dv <= 0 {
        (2, -du, -dv)
    } else if du >= 0 && dv < 0 {
        (3, -dv, du)
    } else {
        return 0;
    };
    let (x, y) = (i64::from(x), i64::from(y));
    let sub = if y * 10_000 < x * 4142 {
        0
    } else if y < x {
        1
    } else if y * 4142 < x * 10_000 {
        2
    } else {
        3
    };
    4 * q + sub
}

/// The direction of `(x, y)` in 4096ths of a turn, counter-clockwise from `+x`: 0 to 4095,
/// 0 at the origin. Integer only: the arctangent in each octant is `pi / 4 t + 0.273 t (1 -
/// t)` radians at `t` the smaller coordinate over the larger, within 0.0038 radians (under
/// 3 of the 4096ths).
pub(crate) fn turn(x: i32, y: i32) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let (ax, ay) = (i64::from(x.abs()), i64::from(y.abs()));
    let octant = |small: i64, big: i64| {
        let t = small * 4096 / big;
        (512 * t + 178 * t * (4096 - t) / 4096) / 4096
    };
    let a = if ay <= ax {
        octant(ay, ax)
    } else {
        1024 - octant(ax, ay)
    } as i32;
    match (x >= 0, y >= 0) {
        (true, true) => a,
        (false, true) => 2048 - a,
        (false, false) => 2048 + a,
        (true, false) => (4096 - a) % 4096,
    }
}

/// A torch: a 2 x 2 x 3 block of torch material with its minimum corner at `lo`.
#[track_caller]
pub(crate) fn torch(lo: [i32; 3]) -> Part {
    Part::fill(
        Stage::Fittings,
        lo,
        [lo[0] + 2, lo[1] + 2, lo[2] + 3],
        TORCH,
    )
}

/// Every part of `fortress`'s castle, in evaluation order. The hall's: the plinth first, so
/// any later part's claim below the floor wins over it, its fortress and the church. The
/// crusader's: [`crate::fortress`]'s list, the church among it.
pub(crate) fn parts(fortress: Fortress) -> Vec<Part> {
    use crate::hall::{corner_tower, curtain_walls, dungeon, gatehouse, stair_house};
    if fortress == Fortress::Crusader {
        return crate::fortress::fortress_parts();
    }
    let mut p = vec![Part::fill(
        Stage::Plinth,
        BOX_LO,
        [BOX_HI[0], BOX_HI[1], 0],
        PLINTH,
    )];
    p.extend(curtain_walls());
    p.extend(corner_tower(60, 60, [1, 1]));
    p.extend(corner_tower(60, 540, [1, -1]));
    p.extend(corner_tower(540, 60, [-1, 1]));
    p.extend(corner_tower(540, 540, [-1, -1]));
    p.extend(gatehouse());
    p.extend(crate::church::church_parts());
    p.extend(stair_house());
    p.extend(dungeon());
    p
}

/// The source file of each of `fortress`'s parts, in evaluation order: where the part was
/// made (a helper such as a torch counts as its caller's).
pub fn part_files(fortress: Fortress) -> Vec<&'static str> {
    parts(fortress).iter().map(|p| p.file).collect()
}

/// The index at castle-local `(u, v, w)` from `parts`, the last claim winning, and the stage
/// of the part that claimed it (`None` when no part did).
pub(crate) fn index_at(parts: &[&Part], u: i32, v: i32, w: i32) -> (u8, Option<Stage>) {
    let mut out = (0, None);
    for p in parts {
        if (p.lo[2]..p.hi[2]).contains(&w)
            && let Some((i, stage)) = (p.rule)(u, v, w)
        {
            debug_assert!(
                i == 0 || p.indices.contains(&i),
                "a part's rule gave index {i}, which it does not declare"
            );
            out = (i, Some(stage));
        }
    }
    out
}

/// Every non-zero index some part of either fortress's list declares it can give, ascending:
/// the palette indices the castle can write.
pub fn declared_indices() -> Vec<u8> {
    let all: Vec<Part> = [Fortress::Hall, Fortress::Crusader]
        .into_iter()
        .flat_map(parts)
        .collect();
    declared_by(&all)
}

/// The non-zero indices `parts` declare, ascending.
pub(crate) fn declared_by(parts: &[Part]) -> Vec<u8> {
    let mut out: Vec<u8> = parts.iter().flat_map(|p| p.indices.clone()).collect();
    out.sort_unstable();
    out.dedup();
    out
}
