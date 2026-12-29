//! `--woods biomes`: the region map ([`svet_world::regions::Regions`], ADR-0101) read as six kinds of
//! place, each with its own densities per layer, its own species mix per layer and its own
//! ground rows.
//!
//! **The map** is a 3072-voxel (307.2 m) lattice with full jitter, warped by up to 384 voxels
//! over a 1024-voxel noise, its borders dithered over [`BAND`] voxels each side (the owner's
//! amendment of 2026-12-02: regions at Minecraft's size). **A site's kind** is drawn from its
//! hash by the kinds' weights. **A column's kind** is its blended site's ([`kind_at`]).
//!
//! **The layers** are `--woods sizes`' five ([`super::Woods::geometry`]). A kind's mix of a
//! layer weights the layer's species, each weight spread over that species' variants: the
//! giants (giant broadleaf, giant conifer), the tall trees (tall broadleaf, tall conifer,
//! columnar), Plan 0116's trees (broadleaf, conifer, bare); the shrubs and the logs keep their
//! own weights.
//!
//! **The kinds read as different places** (the owner's Phase 7 window, Plan 0122's 8a
//! amendment): the glade is open ground that reads as the plain hills, grass with a scattered
//! tree and a flower in 64 columns; each forest kind has its dominant species and ground; the
//! scrub is shrubs and bare trees over dry grass and soil.

use svet_world::hash::hash3;
use svet_world::{MaterialId, regions::RegionSample, regions::Regions};

use super::grown::{
    BRACKET_LOG_VARIANTS, BRACKET_SNAG_VARIANTS, GIANT_MUSHROOM_VARIANTS, LOG_VARIANTS,
    TALL_MUSHROOM_VARIANTS, TREES, UNDERGROWTH_GROUPS, UPROOTED_VARIANTS,
};
use super::species::{Class, rows_of};
use crate::outdoor::{
    DRY_GRASS, FLOWER_VIOLET, FLOWER_YELLOW, GRASS, MOSS, MYCELIUM, NEEDLES, SOIL,
};

/// A kind of place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    MixedWood,
    ConiferStand,
    GiantGrove,
    Glade,
    Scrub,
    /// Rare sixth biome (Plan 0200 Phase 3): `20–40 m` night-spotted giant mushrooms, glowing
    /// toadstool/coral/cup clusters, bracket-dressed snags & logs over spore-dusted mycelium.
    FungalGrove,
}

/// A kind's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindRow {
    pub kind: Kind,
    pub name: &'static str,
    /// The kind's weight in a site's draw.
    pub weight: u64,
    /// Per layer (giants, tall, small, shrubs, logs), the density (of 65535).
    pub densities: [u16; 5],
    /// Giant-layer weights: `[giant_broadleaf, giant_conifer, giant_mushroom]`.
    pub giants: [u16; 3],
    /// Tall-layer weights (`species::rows_of(Class::Tall)` + `tall_mushroom`).
    pub tall: [u16; 11],
    /// Small-tree layer weights: `[broadleaf, conifer, bare, bracket_snag]`.
    pub small: [u16; 4],
    /// Moisture- and shade-zoned undergrowth/boulder/fungi weights for layer 3:
    /// `[woody_bush, tussock, fern, cushion, mossy_boulder, bare_boulder, woodland_fungi, fungal_grove_glow]`.
    pub undergrowth: [u16; 8],
    /// Log-layer weights: `[normal_and_uprooted_logs, bracket_logs]`.
    pub logs: [u16; 2],
    /// The hills' top rows and their weights of 64 (summing to 64), one picked per column by
    /// the column's own hash ([`ground_at`]).
    pub ground: &'static [(MaterialId, u8)],
}

/// The kinds, in [`Kind`]'s order: a site's kind and a column's mix index.
pub const KINDS: [KindRow; 6] = [
    KindRow {
        kind: Kind::MixedWood,
        name: "mixed wood",
        weight: 4,
        densities: [0, 22000, 65535, 36000, 8192],
        giants: [0, 0, 0],
        tall: [2, 2, 1, 1, 0, 0, 3, 0, 3, 1, 0],
        small: [3, 3, 1, 0],
        undergrowth: [3, 2, 4, 0, 2, 0, 2, 0],
        logs: [1, 0],
        ground: &[(GRASS, 64)],
    },
    KindRow {
        kind: Kind::ConiferStand,
        name: "conifer stand",
        weight: 3,
        densities: [0, 65535, 32000, 24000, 8192],
        giants: [0, 0, 0],
        tall: [0, 6, 0, 3, 3, 0, 0, 0, 0, 4, 0],
        small: [0, 1, 0, 0],
        undergrowth: [1, 0, 5, 0, 3, 0, 3, 0],
        logs: [1, 0],
        ground: &[(NEEDLES, 64)],
    },
    KindRow {
        kind: Kind::GiantGrove,
        name: "giant grove",
        weight: 2,
        densities: [65535, 3000, 3500, 32000, 16384],
        giants: [1, 1, 0],
        tall: [2, 2, 0, 1, 0, 0, 0, 0, 1, 0, 0],
        small: [3, 1, 0, 0],
        undergrowth: [0, 0, 6, 0, 4, 0, 5, 0],
        logs: [1, 0],
        ground: &[(MOSS, 64)],
    },
    KindRow {
        kind: Kind::Glade,
        name: "glade",
        weight: 5,
        densities: [0, 1800, 300, 1000, 256],
        giants: [0, 0, 0],
        tall: [0, 0, 1, 0, 0, 0, 2, 4, 1, 0, 0],
        small: [2, 0, 1, 0],
        undergrowth: [4, 6, 0, 1, 0, 2, 0, 0],
        logs: [1, 0],
        ground: &[(GRASS, 62), (FLOWER_YELLOW, 1), (FLOWER_VIOLET, 1)],
    },
    KindRow {
        kind: Kind::Scrub,
        name: "scrub",
        weight: 2,
        densities: [0, 2500, 4000, 65535, 2048],
        giants: [0, 0, 0],
        tall: [0, 0, 0, 1, 0, 5, 0, 0, 0, 0, 0],
        small: [0, 0, 1, 0],
        undergrowth: [5, 5, 0, 3, 0, 2, 0, 0],
        logs: [1, 0],
        ground: &[(DRY_GRASS, 48), (SOIL, 16)],
    },
    KindRow {
        kind: Kind::FungalGrove,
        name: "fungal grove",
        weight: 2,
        // Plan 0200 Phase 5 (Vvardenfell retune + Session 4 Run 3 lower-foliage thinning): wide
        // monumental giant/tall mushroom spacing (`[24000, 11000]`) with halved snag, undergrowth
        // and log density (`[5500, 14000, 7000]`) so mossy ground and dark rock breathe cleanly.
        densities: [24000, 11000, 5500, 14000, 7000],
        giants: [0, 0, 1],
        tall: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        small: [0, 0, 0, 1],
        undergrowth: [0, 0, 1, 0, 2, 1, 1, 11],
        logs: [0, 1],
        ground: &[(MYCELIUM, 44), (MOSS, 20)],
    },
];

/// The lattice's cell, the warp's noise cell (a power of two) and amplitude, and the border's
/// half-width, in voxels.
pub const CELL: u32 = 3072;
pub const WARP_LOG2: u32 = 10;
pub const WARP: i32 = 384;
pub const BAND: u32 = 288;

const BLEND_SALT: u64 = 0xB10E_0000_0000_0001;
const GROUND_SALT: u64 = 0x6E0D_0000_0000_0002;

/// The region map of `seed`.
pub fn regions(seed: u64) -> Regions {
    Regions {
        seed,
        cell: CELL,
        jitter: 256,
        warp: Some((WARP_LOG2, WARP)),
    }
}

/// The kind a site's hash draws: the five-biome weighted draw, with rare `FungalGrove`
/// (`1/8` of non-glade sites => `11/128 ≈ 8.6 %` expected world share, drawn from upper hash
/// bits so open glades and existing biome spawns stay intact).
pub fn kind_of_hash(h: u64) -> Kind {
    let sum: u64 = KINDS[..5].iter().map(|k| k.weight).sum();
    let mut t = (h >> 16) % sum;
    let mut base = Kind::MixedWood;
    for k in &KINDS[..5] {
        if t < k.weight {
            base = k.kind;
            break;
        }
        t -= k.weight;
    }
    if base != Kind::Glade && (h >> 48).is_multiple_of(8) {
        return Kind::FungalGrove;
    }
    base
}

/// The row of `kind`.
pub fn row(kind: Kind) -> &'static KindRow {
    &KINDS[kind as usize]
}

/// Column `xy`'s kind under `map`: its blended site's (the border dithered by a hash of the
/// column).
pub fn kind_at(map: &Regions, xy: [i32; 2]) -> Kind {
    kind_in(map, &map.sample(xy), xy)
}

/// [`kind_at`] from a sample already taken.
pub fn kind_in(map: &Regions, s: &RegionSample, xy: [i32; 2]) -> Kind {
    let h = hash3(map.seed ^ BLEND_SALT, [xy[0], xy[1], 0]);
    kind_of_hash(s.blend(BAND, h).hash)
}

/// The kind every column of the square `[lo, lo + span)²` takes under `map` ([`kind_at`]),
/// when one site's region holds the whole square at least [`BAND`] from every border: the
/// square is then looked up once, not per column. `None` when the square may meet a band.
///
/// **Exact, not a guess.** Let `c` be the square's centre and `q(p)` a column's warped point
/// ([`Regions::warped`]). Every column `p` of the square lies within `s / 2` of `c` per axis,
/// and each warp field is bilinear over lattice values in `[-32768, 32767]` on cells of
/// `2^log2`, so it moves by at most `65535 / 2^log2` per voxel per axis, scaled by `amp /
/// 32768`, plus 1 for each of its two truncations: `|q(p) - q(c)|` is at most `r` below. A
/// point's signed distance to the bisector of two sites moves by at most the point's move, so
/// when every bisector between `q(c)`'s nearest site `S` and another site lies at least
/// `BAND + r` from `q(c)`, every `q(p)` has `S` strictly nearest and lies at least `BAND` from
/// the bisector with its second-nearest: its sample's `edge` (the bisector's distance
/// [`svet_world::regions::bisector`] rounds down with a floored `|s2 - s1|`, never under the
/// true distance's floor) is at least `BAND`, so [`RegionSample::blend`] keeps `S`. The
/// bisectors are bounded from below here with `|s2 - s1|` rounded up. Sites outside the 5 x 5
/// cells about `q(c)`'s cell lie at least 2 cells from it while `S` lies within `sqrt(2)`
/// cells (the module docs of [`svet_world::regions`]), so their bisectors are at least
/// `(2 - sqrt(2)) / 2` cells (900 voxels at [`CELL`]) away. A square whose `BAND + r` reaches
/// 0.29 cells is `None`, looked up per column.
pub fn block_kind(map: &Regions, lo: [i32; 2], span: i32) -> Option<Kind> {
    let half = i64::from(span / 2);
    let c = lo.map(|v| v + span / 2);
    let reach = match map.warp {
        None => half,
        Some((log2, amp)) => {
            // Per field: the slope bound over `|dx| + |dy| <= span`, then both truncations.
            let cell = 1i64 << log2;
            let field =
                (65535 * i64::from(span) * i64::from(amp) + 32768 * cell - 1) / (32768 * cell) + 2;
            half + field
        }
    };
    // |q(p) - q(c)| <= sqrt(2) * reach, rounded up.
    let r = i64::try_from(svet_world::fixed::isqrt((2 * reach * reach) as u128))
        .unwrap_or(i64::MAX)
        + 1;
    let need = i64::from(BAND) + r;
    if need >= i64::from(map.cell) * 29 / 100 {
        // Too wide for the 5 x 5 cells' bound: looked up per column.
        return None;
    }
    let q = map.warped(c);
    let cell = map.cell_of(q);
    let d2 = |s: [i32; 2]| -> i64 {
        (0..2)
            .map(|k| (i64::from(q[k]) - i64::from(s[k])).pow(2))
            .sum()
    };
    let mut sites = Vec::with_capacity(25);
    for dy in -2..=2 {
        for dx in -2..=2 {
            let s = map.site([cell[0] + dx, cell[1] + dy]);
            sites.push((d2(s.at), s));
        }
    }
    let &(d1, near) = sites.iter().min_by_key(|(d, _)| *d)?;
    for &(dj, s) in &sites {
        if s.cell == near.cell {
            continue;
        }
        let gap2 = (0..2)
            .map(|k| (i64::from(s.at[k]) - i64::from(near.at[k])).pow(2))
            .sum::<i64>();
        // |s - S| rounded up, so the quotient is under the true distance.
        let gap = i64::try_from(svet_world::fixed::isqrt(gap2 as u128)).unwrap_or(i64::MAX) + 1;
        if (dj - d1) < 2 * gap * need {
            return None;
        }
    }
    Some(kind_of_hash(near.hash))
}

/// Column `xy`'s top row in a region of `kind` under `map`: one of the kind's ground rows,
/// picked by a hash of the column under its own salt. It reads nothing but the kind and the
/// column, so a lookup of the kind per block of columns gives the same row.
pub fn ground_at(map: &Regions, kind: Kind, xy: [i32; 2]) -> MaterialId {
    let rows = row(kind).ground;
    let mut t = (hash3(map.seed ^ GROUND_SALT, [xy[0], xy[1], 0]) >> 16) % 64;
    for &(m, w) in rows {
        if t < u64::from(w) {
            return m;
        }
        t -= u64::from(w);
    }
    rows[0].0
}

/// The mixes of the giant, tall and small layers (one per kind, in [`KINDS`]' order) over the
/// tables `--woods sizes` builds: each species' weight spread over its variants, `extra`
/// items past Plan 0116's rows keeping their own weights. The shrubs and the logs have none.
pub fn mixes() -> [Vec<Vec<u16>>; 5] {
    let spread = |weights: &[u16], counts: &[usize]| -> Vec<u16> {
        weights
            .iter()
            .zip(counts)
            .flat_map(|(&w, &n)| std::iter::repeat_n(w, n))
            .collect()
    };
    let mut giants: Vec<usize> = rows_of(Class::Giant).map(|(_, r)| r.variants).collect();
    giants.push(GIANT_MUSHROOM_VARIANTS);
    let mut tall: Vec<usize> = rows_of(Class::Tall).map(|(_, r)| r.variants).collect();
    tall.push(TALL_MUSHROOM_VARIANTS);
    let mut small: Vec<usize> = TREES.iter().map(|r| r.variants).collect();
    small.push(BRACKET_SNAG_VARIANTS);
    let logs = [LOG_VARIANTS + UPROOTED_VARIANTS, BRACKET_LOG_VARIANTS];
    [
        KINDS.iter().map(|k| spread(&k.giants, &giants)).collect(),
        KINDS.iter().map(|k| spread(&k.tall, &tall)).collect(),
        KINDS.iter().map(|k| spread(&k.small, &small)).collect(),
        KINDS
            .iter()
            .map(|k| spread(&k.undergrowth, &UNDERGROWTH_GROUPS))
            .collect(),
        KINDS.iter().map(|k| spread(&k.logs, &logs)).collect(),
    ]
}

/// The site nearest `from` whose kind is `kind`, over the 9 x 9 cells about `from`'s cell.
pub fn nearest_site(
    map: &Regions,
    kind: Kind,
    from: [i32; 2],
) -> Option<svet_world::regions::Site> {
    let c = map.cell_of(from);
    let mut best: Option<(i64, svet_world::regions::Site)> = None;
    for dy in -4..=4 {
        for dx in -4..=4 {
            let s = map.site([c[0] + dx, c[1] + dy]);
            if kind_of_hash(s.hash) != kind {
                continue;
            }
            let d = (0..2)
                .map(|k| (i64::from(s.at[k]) - i64::from(from[k])).pow(2))
                .sum::<i64>();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, s));
            }
        }
    }
    best.map(|b| b.1)
}

/// The core column of the site of `kind` nearest `from`: the site sits in the warped plane,
/// so the first column on rings of 32 voxels about it (out to 64) whose nearest site is that
/// site and which lies at least [`BAND`] from its border.
pub fn core_column(map: &Regions, kind: Kind, from: [i32; 2]) -> Option<[i32; 2]> {
    let site = nearest_site(map, kind, from)?;
    ring_find(site.at, 32, 64, |xy| {
        let s = map.sample(xy);
        s.site.cell == site.cell && s.edge >= BAND as i32
    })
}

/// `--spawn grove`'s column: the core of the giant grove whose site is nearest `from`
/// ([`core_column`]).
pub fn grove_column(map: &Regions, from: [i32; 2]) -> Option<[i32; 2]> {
    core_column(map, Kind::GiantGrove, from)
}

/// `--spawn meadow`'s column: the core of the open grassy glade whose site is nearest `from`
/// ([`core_column`], `Plan 0127`).
pub fn meadow_column(map: &Regions, from: [i32; 2]) -> Option<[i32; 2]> {
    core_column(map, Kind::Glade, from)
}

/// `--spawn edge`'s column: the first column on square rings of 48 voxels about `from` (out
/// to 300 rings, 1.44 km) whose nearest two sites are a giant grove's and a glade's and which
/// lies within 24 voxels of their border. Groves and glades are rarer than the other kinds, so
/// the nearest such border may lie far out (833 m from the forest spawn at seed 1).
pub fn edge_column(map: &Regions, from: [i32; 2]) -> Option<[i32; 2]> {
    ring_find(from, 48, 300, |xy| {
        let s = map.sample(xy);
        let kinds = [kind_of_hash(s.site.hash), kind_of_hash(s.next.hash)];
        s.edge < 24 && kinds.contains(&Kind::GiantGrove) && kinds.contains(&Kind::Glade)
    })
}

/// The first column `ok` holds on square rings `step` voxels apart about `center`, out to
/// `rings`.
fn ring_find(
    center: [i32; 2],
    step: i32,
    rings: i32,
    ok: impl Fn([i32; 2]) -> bool,
) -> Option<[i32; 2]> {
    if ok(center) {
        return Some(center);
    }
    for r in 1..=rings {
        let d = r * step;
        for i in -r..=r {
            for p in [[i * step, -d], [i * step, d], [-d, i * step], [d, i * step]] {
                let xy = [center[0] + p[0], center[1] + p[1]];
                if ok(xy) {
                    return Some(xy);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind is drawn by some site near the origin, and a mix has one weight per item of
    /// its layer's table.
    #[test]
    fn the_kinds_and_mixes() {
        let map = regions(1);
        let mut seen = [0u32; KINDS.len()];
        for y in -8..8 {
            for x in -8..8 {
                seen[kind_of_hash(map.site([x, y]).hash) as usize] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
        let m = mixes();
        let giants_n: usize = rows_of(Class::Giant)
            .map(|(_, r)| r.variants)
            .sum::<usize>()
            + GIANT_MUSHROOM_VARIANTS;
        let tall_n: usize =
            rows_of(Class::Tall).map(|(_, r)| r.variants).sum::<usize>() + TALL_MUSHROOM_VARIANTS;
        assert_eq!(m[0][0].len(), giants_n);
        assert_eq!(m[1][0].len(), tall_n);
        assert_eq!(m[2][0].len(), 16 + BRACKET_SNAG_VARIANTS);
        assert_eq!(m[0].len(), KINDS.len());
        // Multi-species mixes for ConiferStand, MixedWood, Glade and Scrub.
        for kind in [
            Kind::ConiferStand,
            Kind::MixedWood,
            Kind::Glade,
            Kind::Scrub,
        ] {
            let active = row(kind).tall.iter().filter(|&&w| w > 0).count();
            assert!(active >= 2, "{kind:?} should mix >= 2 tall species");
        }
    }

    /// The block lookup is exact: at the near square (8) and the coarse ones (16, 32, 64), every
    /// square [`block_kind`] answers holds that kind at every column ([`kind_at`]); over squares
    /// hashed across 12 km at seed 1 it answers for most squares and declines near the borders.
    #[test]
    fn the_block_lookup_is_the_column_one() {
        let map = regions(1);
        for (span, n) in [(8, 1500u32), (16, 400), (32, 120), (64, 40)] {
            let (mut answered, mut declined) = (0, 0);
            for i in 0..n {
                let h = hash3(7, [i as i32, span, 0]);
                let lo = [h & 0xFFFF, (h >> 16) & 0xFFFF]
                    .map(|v| (v as i32 % 12_288 - 6_144).div_euclid(span) * span);
                match block_kind(&map, lo, span) {
                    None => declined += 1,
                    Some(k) => {
                        answered += 1;
                        for y in 0..span {
                            for x in 0..span {
                                let xy = [lo[0] + x, lo[1] + y];
                                assert_eq!(kind_at(&map, xy), k, "span {span} at {xy:?}");
                            }
                        }
                    }
                }
            }
            println!("span {span}: {answered} answered, {declined} declined");
            assert!(
                answered * 2 > n && declined > 0,
                "span {span}: {answered} of {n}"
            );
        }
    }

    /// The grove spawn's column is a giant grove's core, and the edge spawn's lies within 24
    /// voxels of a border between a grove and a glade.
    #[test]
    fn the_spawns_are_where_they_say() {
        let map = regions(1);
        let from = crate::outdoor::FOREST;
        let g = grove_column(&map, from).expect("a grove");
        let s = map.sample(g);
        assert!(s.edge >= BAND as i32);
        assert_eq!(kind_of_hash(s.site.hash), Kind::GiantGrove);
        let e = edge_column(&map, from).expect("an edge");
        let s = map.sample(e);
        let kinds = [kind_of_hash(s.site.hash), kind_of_hash(s.next.hash)];
        assert!(kinds.contains(&Kind::GiantGrove) && kinds.contains(&Kind::Glade));
        assert!(s.edge < 24);
    }
}
