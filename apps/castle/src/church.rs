//! The chapel keep: its nave, rib vault, buttresses, lancets, west door, rose window, roof,
//! torches and west tower.

use crate::parts::{Part, Stage, d2, merlon, oct, pointed_arch, torch};
use crate::{GLASS, SLATE, STONE, TRIM, WOOD};

/// The nave's walls, castle-local: `u` 260..500, `v` 220..380, 12 thick.
const NAVE_LO: [i32; 2] = [260, 220];
const NAVE_HI: [i32; 2] = [500, 380];
const NAVE_WALL: i32 = 12;
/// The eaves and the ridge of the nave's roof.
const EAVES: i32 = 200;
const RIDGE: i32 = 300;
/// Half the roof's span across `v`: the eaves overhang the walls by 6.
const ROOF_HALF: i32 = 86;
/// The nave's long axis, `v = 300`.
pub(crate) const NAVE_V: i32 = 300;
/// The vault's springing line and its apex.
const SPRING: i32 = 140;
const APEX: i32 = 190;
/// A vault bay's length along `u`; bays start at `u = 260 + 40 k`.
const BAY: i32 = 40;

/// The underside of the nave's roof at `v`: a straight pitch from the eaves to the ridge.
fn roof_h(v: i32) -> i32 {
    EAVES + (ROOF_HALF - (v - NAVE_V).abs()) * (RIDGE - EAVES) / ROOF_HALF
}

/// The vault's surface at bay position `t` (0 to 39 along `u`) and `dv` across the nave: a
/// groin of the nave's barrel across `v` (half span 68) and the bay's cross barrel across `u`
/// (half span 20), each a parabola from the springing line to the apex; the higher wins.
fn vault_h(t: i32, dv: i32) -> i32 {
    let du = t - BAY / 2;
    let rise = APEX - SPRING;
    let hu = APEX - rise * du * du / (20 * 20);
    let hv = APEX - rise * dv * dv / (68 * 68);
    hu.max(hv)
}

/// The lowest voxel of the nave's vault (its rib or its web's underside) over the nave's
/// column `(u, v)`, castle-local: every voxel from the floor to one under it is air.
pub fn vault_underside(u: i32, v: i32) -> i32 {
    vault_h((u - NAVE_LO[0]).rem_euclid(BAY), v - NAVE_V) - 3
}

/// Whether bay position `t`, `dv` lies on a rib: the transverse rib at the bay's boundary,
/// the ridge rib along the nave's axis, or a diagonal rib along a groin, each 3 voxels wide.
fn on_rib(t: i32, dv: i32) -> bool {
    let du = t - BAY / 2;
    t <= 1 || t == BAY - 1 || dv.abs() <= 1 || (du.abs() * 68 - dv.abs() * 20).abs() <= 102
}

/// The chapel keep: the nave's walls and gables, its quadripartite rib vault with wall
/// shafts, buttresses every bay on both long walls, a lancet per bay, the west door with its
/// leaves open, the rose window over it, the pitched slate roof, a torch per bay, and the
/// square west tower with its octagonal spire.
pub(crate) fn keep() -> Vec<Part> {
    let inner_lo = NAVE_LO.map(|c| c + NAVE_WALL);
    let inner_hi = NAVE_HI.map(|c| c - NAVE_WALL);
    let mut p = Vec::new();
    // Buttresses: 10 wide at each bay boundary, 24 out to 10 m and 14 out to 17 m.
    for k in 0..=6 {
        let c = NAVE_LO[0] + BAY * k;
        for (lo, hi) in [(196, 220), (380, 404)] {
            p.push(Part::new(
                Stage::Walls,
                &[STONE],
                [c - 5, lo, 0],
                [c + 5, hi, 170],
                move |_, v, w| {
                    let depth = if lo < NAVE_V { 220 - v } else { v - 379 };
                    (depth <= if w < 100 { 24 } else { 14 }).then_some(STONE)
                },
            ));
        }
    }
    p.push(Part::new(
        Stage::Walls,
        &[STONE, TRIM],
        [NAVE_LO[0], NAVE_LO[1], 0],
        [NAVE_HI[0], NAVE_HI[1], RIDGE + 4],
        move |u, v, w| {
            let inside =
                (inner_lo[0]..inner_hi[0]).contains(&u) && (inner_lo[1]..inner_hi[1]).contains(&v);
            if !inside {
                return (w < roof_h(v)).then_some(STONE);
            }
            let t = (u - NAVE_LO[0]).rem_euclid(BAY);
            let dv = v - NAVE_V;
            if w < SPRING {
                // Wall shafts: 3 x 3 trim columns under each transverse rib.
                let shaft =
                    (t <= 1 || t == BAY - 1) && (v < inner_lo[1] + 3 || v >= inner_hi[1] - 3);
                return Some(if shaft { TRIM } else { 0 });
            }
            let h = vault_h(t, dv);
            Some(if w < h - 3 {
                0
            } else if w < h {
                if on_rib(t, dv) { TRIM } else { 0 }
            } else if w < h + 4 {
                STONE
            } else {
                0
            })
        },
    ));
    // Lancets: 20 wide and 80 tall from 6 m, centred in each bay, glass at mid-wall behind a
    // 2-voxel trim mullion.
    for (wall, glass) in [(NAVE_LO[1], NAVE_LO[1] + 5), (inner_hi[1], inner_hi[1] + 5)] {
        p.push(Part::new(
            Stage::Glass,
            &[TRIM, GLASS],
            [270, wall, 60],
            [490, wall + NAVE_WALL, 140],
            move |u, v, w| {
                let center = NAVE_LO[0] + BAY / 2 + BAY * (u - NAVE_LO[0]).div_euclid(BAY);
                let d = u - center;
                if !pointed_arch(d, w - 60, 10, 80) {
                    return None;
                }
                Some(if d == -1 || d == 0 {
                    TRIM
                } else if (glass..glass + 2).contains(&v) {
                    GLASS
                } else {
                    0
                })
            },
        ));
    }
    // The west door, 30 x 50, its two wooden leaves standing open against the nave.
    p.push(Part::new(
        Stage::Walls,
        &[],
        [260, 285, 0],
        [272, 315, 50],
        |_, v, w| pointed_arch(v - NAVE_V, w, 15, 50).then_some(0),
    ));
    for v in [285, 313] {
        p.push(Part::fill(
            Stage::Fittings,
            [272, v, 0],
            [286, v + 2, 42],
            WOOD,
        ));
    }
    // The rose window: radius 30 at w = 150 on the west wall; an outer ring, a middle ring,
    // a hub and eight spokes of trim, glass between them at mid-wall.
    p.push(Part::new(
        Stage::Glass,
        &[TRIM, GLASS],
        [260, 270, 120],
        [272, 330, 180],
        |u, v, w| {
            let (dv, dw) = (v - NAVE_V, w - ROSE_W);
            let r2 = d2(dv, dw);
            if r2 >= 30 * 30 {
                return None;
            }
            let tracery = !(5 * 5..27 * 27).contains(&r2)
                || (15 * 15..17 * 17).contains(&r2)
                || dv.abs() <= 1
                || dw.abs() <= 1
                || (dv - dw).abs() <= 1
                || (dv + dw).abs() <= 1;
            Some(if tracery {
                TRIM
            } else if (265..267).contains(&u) {
                GLASS
            } else {
                0
            })
        },
    ));
    p.push(Part::new(
        Stage::Roofs,
        &[SLATE],
        [NAVE_LO[0] - 6, NAVE_V - ROOF_HALF, EAVES],
        [NAVE_HI[0] + 6, NAVE_V + ROOF_HALF + 1, RIDGE + 4],
        |_, v, w| {
            let h = roof_h(v);
            (w >= h && w < h + 4).then_some(SLATE)
        },
    ));
    for k in 0..6 {
        p.push(torch([NAVE_LO[0] + BAY / 2 + BAY * k - 1, inner_lo[1], 40]));
    }
    p.extend(west_tower());
    p
}

/// The west tower: 40 x 40 beside the west front, walls 6 thick, slits, a parapet of merlons
/// at 28 m, and an octagonal slate spire from there to 38 m with a trim finial.
fn west_tower() -> Vec<Part> {
    let mut p = Vec::new();
    p.push(Part::new(
        Stage::Towers,
        &[STONE, TRIM],
        [250, 180, 0],
        [290, 220, 288],
        |u, v, w| {
            if w >= 280 {
                let rim = !(253..287).contains(&u) || !(183..217).contains(&v);
                return (rim && merlon(u + v)).then_some(TRIM);
            }
            if (256..284).contains(&u) && (186..214).contains(&v) {
                return Some(0);
            }
            let slit = (120..140).contains(&w) || (200..220).contains(&w);
            if slit && ((u - 270).abs() <= 1 || (v - 200).abs() <= 1) {
                return Some(0);
            }
            Some(STONE)
        },
    ));
    p.push(Part::new(
        Stage::Roofs,
        &[SLATE, TRIM],
        [252, 182, 280],
        [288, 218, 388],
        |u, v, w| {
            let (a, b) = (u - 270, v - 200);
            if w >= 380 {
                return (a.abs() <= 1 && b.abs() <= 1).then_some(TRIM);
            }
            let r = 17 * (380 - w) / 100;
            let o = oct(a, b);
            (o <= 1000 * i64::from(r) && (r < 3 || o > 1000 * i64::from(r - 3))).then_some(SLATE)
        },
    ));
    p
}

/// The rose window's centre height.
pub const ROSE_W: i32 = 150;
