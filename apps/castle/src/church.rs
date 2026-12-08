//! The church: a Gothic basilica whose west front faces the gate. A nave of four bays between
//! two aisles, a transept whose crossing carries a lantern tower open to the sky through an
//! oculus, a choir bay, and an apse of five bays inside an ambulatory. The central vessel
//! stands in three storeys (arcade, triforium, clerestory) under lierne vaults with bosses;
//! flying buttresses with pinnacles carry the nave's clerestory over the aisles' lean-to roofs;
//! roses light the west front and the transept's ends.
//!
//! The church is one rule over its box ([`church`]): each column is placed (the lantern, a
//! transept arm, the nave or the choir, the apse) and each voxel takes its index and its stage
//! from that place's section. Distances across an axis are folded (`a`, `b`: 0 at the two
//! voxels either side of the axis) and doubled where a shape must be symmetric about it.

use crate::parts::{Part, Stage, d2, merlon, oct, pointed_arch, torch, turn};
use crate::{GLASS, SLATE, STONE, TRIM, WOOD};

/// The church's long axis: the central vessel's interior is `v` 260..340.
pub(crate) const NAVE_V: i32 = 300;
/// The west front's outer face; the nave starts a wall's thickness in.
const WEST: i32 = 142;
/// The thickness of every wall of the church.
const WALL: i32 = 8;
/// The nave's first bay; bays are [`BAY`] long along `u`.
const NAVE_U0: i32 = WEST + WALL;
const BAY: i32 = 40;
/// The transept's west wall's outer face, after the nave's four bays.
const CROSS_U0: i32 = NAVE_U0 + 4 * BAY;
/// The transept's axis: its interior is `u` 318..382.
const TRANSEPT_U: i32 = CROSS_U0 + 40;
/// The transept's east wall's outer face; the choir's bay follows.
const CROSS_U1: i32 = CROSS_U0 + 80;
/// The apse's centre line: the choir ends and the apse's half circle begins here.
const APSE_U: i32 = CROSS_U1 + BAY;
/// The central vessel's half width, the aisles' outer walls' inner face, and the church's
/// half width over the aisles' walls, from the axis.
const HALF: i32 = 40;
const AISLE_OUT: i32 = 80;
const OUTER: i32 = AISLE_OUT + WALL;
/// The transept's half width, and the inner face of its end walls from the nave's axis.
const T_HALF: i32 = 32;
const ARM_END: i32 = 128;

/// The elevation of the central vessel's walls: the arcade under 100, a course, the triforium
/// 106..136, a course, the clerestory 142..212, a course, then the vault springs at 218.
pub const ARCADE: i32 = 100;
pub const TRIFORIUM: [i32; 2] = [106, 136];
pub const CLERESTORY: [i32; 2] = [142, 212];
pub const SPRING: i32 = 218;
const APEX: i32 = 270;
/// The main roofs: their eaves over the vessel's walls and their ridge, over a half span of 52.
const EAVES: i32 = 278;
const RIDGE: i32 = 330;
const ROOF_HALF: i32 = 52;
/// The aisles' vaults and the top of their outer walls, where the lean-to roofs start.
const AISLE_SPRING: i32 = 70;
const AISLE_APEX: i32 = 96;
const AISLE_TOP: i32 = 110;
/// The lantern's walls end at 400 under a flat roof with an oculus of this radius.
const LANTERN_TOP: i32 = 400;
const OCULUS: i32 = 20;
/// The rose windows' centre height on the west front, and the transept's.
pub const ROSE_W: i32 = 170;
const TRANSEPT_ROSE_W: i32 = 160;
/// The bay boundaries along the nave whose piers carry flying buttresses.
const FLYERS: [i32; 3] = [NAVE_U0 + BAY, NAVE_U0 + 2 * BAY, NAVE_U0 + 3 * BAY];

/// The nave's floor, castle-local: its four bays between the arcades (maximum exclusive).
pub const NAVE_LO: [i32; 2] = [NAVE_U0, NAVE_V - HALF];
pub const NAVE_HI: [i32; 2] = [CROSS_U0, NAVE_V + HALF];

/// The church's box, castle-local (maximum exclusive).
pub const CHURCH_LO: [i32; 3] = [WEST - 14, NAVE_V - 140, 0];
pub const CHURCH_HI: [i32; 3] = [APSE_U + OUTER + 4, NAVE_V + 140, 441];

/// A voxel's index and stage, or `None` to leave it.
type Cell = Option<(u8, Stage)>;

const fn wall(i: u8) -> Cell {
    Some((i, Stage::Walls))
}

const AIR: Cell = wall(0);

/// The distance of `c` from an axis between `axis - 1` and `axis`: 0 on both sides of it.
fn fold(c: i32, axis: i32) -> i32 {
    if c < axis { axis - 1 - c } else { c - axis }
}

/// The underside of the main roofs at folded distance `d` from their ridge's axis.
fn main_roof(d: i32) -> i32 {
    EAVES + (ROOF_HALF - d) * (RIDGE - EAVES) / ROOF_HALF
}

/// The underside of a lean-to roof at folded distance `d` from the vessel's axis: from the
/// aisle's outer wall at [`AISLE_TOP`] up to the triforium's top at the vessel's wall.
fn lean_to(d: i32) -> i32 {
    AISLE_TOP + (OUTER - d) * (TRIFORIUM[1] - AISLE_TOP) / (OUTER - HALF - WALL)
}

/// A 4-voxel roof slab whose underside is `h`.
fn slab(w: i32, h: i32) -> bool {
    (h..h + 4).contains(&w)
}

/// A groin vault's surface at bay position `t` (0..40 along the bays) and doubled distance
/// `y` across the vessel from its axis (odd, `-2 half..2 half`): the higher of the vessel's
/// barrel and the bay's cross barrel, each a parabola from `spring` to `apex`.
fn groin(t: i32, y: i32, half: i32, spring: i32, apex: i32) -> i32 {
    let x = 2 * t - (BAY - 1);
    let rise = apex - spring;
    let hu = apex - rise * x * x / (BAY * BAY);
    let hv = apex - rise * y * y / (4 * half * half);
    hu.max(hv)
}

/// A lierne vault's ribs at bay position `t` and doubled distance `y` across: the transverse
/// rib at the bay's ends, the ridge rib on the axis, the diagonal ribs along the groins, and
/// the lierne ring halfway between the boss and the corners.
fn rib(t: i32, y: i32, half: i32) -> bool {
    let x = 2 * t - (BAY - 1);
    let (bh, x, y) = (BAY / 2, i64::from(x.abs()), i64::from(y.abs()));
    let (h, b) = (i64::from(half), i64::from(bh));
    let q = x * x * h * h + y * y * b * b;
    let full = 4 * b * b * h * h;
    t <= 1
        || t >= BAY - 2
        || y <= 3
        || (x * h - y * b).abs() <= 3 * h.max(b)
        || (5 * q >= full && 10 * q <= 3 * full)
}

/// The vault's cell at `w` over a column whose vault surface is `h`: air under it, a rib's
/// 3 voxels of trim (7 under a boss), a 4-voxel stone web, then nothing.
fn vault(h: i32, rib: bool, boss: bool, w: i32) -> Cell {
    let low = vault_low(h, rib, boss);
    if w < low {
        AIR
    } else if w < h {
        wall(TRIM)
    } else if w < h + 4 {
        wall(STONE)
    } else {
        None
    }
}

fn vault_low(h: i32, rib: bool, boss: bool) -> i32 {
    if boss {
        h - 7
    } else if rib {
        h - 3
    } else {
        h
    }
}

/// The central vessel's vault at bay position `t` and folded distance `a` from the axis: its
/// surface, whether a rib runs there, and whether the bay's boss hangs there.
fn nave_vault(t: i32, a: i32) -> (i32, bool, bool) {
    let y = 2 * a + 1;
    let x = 2 * t - (BAY - 1);
    (
        groin(t, y, HALF, SPRING, APEX),
        rib(t, y, HALF),
        x.abs() <= 3 && y <= 3,
    )
}

/// The lowest voxel of the nave's vault (a rib, a boss or the web's underside) over the
/// nave's column `(u, v)`, castle-local: every voxel from the floor to one under it is air.
pub fn vault_underside(u: i32, v: i32) -> i32 {
    let (h, rib, boss) = nave_vault((u - NAVE_U0).rem_euclid(BAY), fold(v, NAVE_V));
    vault_low(h, rib, boss)
}

/// A lancet of two lights at bay position `t` (centred in the bay), `h` over its sill,
/// `half` wide and `height` tall, in a wall at `depth` from its inner face: the trim mullion
/// on the centre line, glass in the outer two voxels, air between; stone around the opening.
fn lancet(t: i32, h: i32, depth: i32, half: i32, height: i32) -> Cell {
    let d = t - BAY / 2;
    if !pointed_arch(d, h, half, height) {
        return wall(STONE);
    }
    if d == -1 || d == 0 {
        Some((TRIM, Stage::Glass))
    } else if depth >= WALL - 2 {
        Some((GLASS, Stage::Glass))
    } else {
        AIR
    }
}

/// The central vessel's wall at bay position `t`, `depth` from its inner face, under its top
/// `top`: the arcade's pointed arch between piers, the triforium's four arches, the
/// clerestory's lancet, trim courses between, and a trim vault shaft on the piers' inner face.
fn elevation(t: i32, w: i32, depth: i32, top: i32) -> Cell {
    if w >= top {
        return None;
    }
    if depth == 0 && !(2..BAY - 2).contains(&t) && w < SPRING {
        return wall(TRIM);
    }
    let [tri, tri_top] = TRIFORIUM;
    let [cle, cle_top] = CLERESTORY;
    if w < ARCADE {
        return if pointed_arch(t - BAY / 2, w, 16, ARCADE) {
            AIR
        } else {
            wall(STONE)
        };
    }
    if w < tri || (tri_top..cle).contains(&w) || (cle_top..SPRING).contains(&w) {
        return wall(TRIM);
    }
    if w < tri_top {
        let open = [8, 16, 24, 32]
            .iter()
            .any(|&c| pointed_arch(t - c, w - tri, 3, 24));
        return if open { AIR } else { wall(STONE) };
    }
    if w < cle_top {
        return lancet(t, w - cle, depth, 12, cle_top - cle);
    }
    wall(STONE)
}

/// The aisle's outer wall at bay position `t`, `depth` from its inner face, under `top`: a
/// lancet per bay from 2 m.
fn aisle_wall(t: i32, w: i32, depth: i32, top: i32) -> Cell {
    if w >= top {
        return None;
    }
    lancet(t, w - 20, depth, 8, 60)
}

/// The section across the nave, the choir or the apse at bay position `t` and folded
/// distance `a` from the axis (the radius in the apse, whose central vault is a dome).
fn section(t: i32, a: i32, w: i32, dome: bool) -> Cell {
    if a < HALF {
        let (h, rib, boss) = if dome {
            let y = 2 * a + 1;
            let h = APEX - (APEX - SPRING) * y * y / (4 * HALF * HALF);
            (h, t <= 1 || t >= BAY - 2 || rib(BAY / 2, y, HALF), a <= 1)
        } else {
            nave_vault(t, a)
        };
        return vault(h, rib, boss, w);
    }
    if a < HALF + WALL {
        return elevation(t, w, a - HALF, main_roof(a));
    }
    if a < AISLE_OUT {
        let y = 2 * (a - (HALF + WALL + AISLE_OUT) / 2) + 1;
        let h = groin(t, y, 16, AISLE_SPRING, AISLE_APEX);
        return vault(h, rib(t, y, 16), false, w);
    }
    aisle_wall(t, w, a - AISLE_OUT, lean_to(a))
}

/// The west front at signed `dv` and folded `a` from the axis, `u` in its thickness: the
/// portal, the rose over it, a lancet at each aisle's end, up to the roofs' undersides.
fn west_front(u: i32, dv: i32, a: i32, w: i32) -> Cell {
    if a >= HALF + WALL {
        if w >= lean_to(a) {
            return None;
        }
        let t = a - (HALF + WALL + AISLE_OUT) / 2 + BAY / 2;
        return lancet(t, w - 30, NAVE_U0 - 1 - u, 8, 60);
    }
    if w >= main_roof(a) {
        return None;
    }
    if pointed_arch(dv, w, 15, 60) {
        return AIR;
    }
    if let Some(c) = rose(dv, w - ROSE_W, 32, u < WEST + 2) {
        return Some(c);
    }
    wall(STONE)
}

/// A rose window of radius `r` at signed offsets `(d, h)` from its centre: a hub, a middle
/// ring, an outer ring and sixteen spokes of trim, glass between them where `outer` (the
/// wall's outer two voxels), air elsewhere in the opening; `None` outside it.
fn rose(d: i32, h: i32, r: i32, outer: bool) -> Cell {
    let (x, y) = (2 * d + 1, 2 * h + 1);
    let r2 = d2(x, y);
    let ring = |k: i32| i64::from(2 * r * k / 32).pow(2);
    if r2 >= ring(32) {
        return None;
    }
    let spoke = x.abs() <= 2
        || y.abs() <= 2
        || (x - y).abs() <= 3
        || (x + y).abs() <= 3
        || (x.abs() * 1000 - y.abs() * 414).abs() <= 2 * 1000
        || (y.abs() * 1000 - x.abs() * 414).abs() <= 2 * 1000;
    let tracery = r2 < ring(6) || r2 >= ring(29) || (ring(17)..ring(19)).contains(&r2) || spoke;
    Some(if tracery {
        (TRIM, Stage::Glass)
    } else if outer {
        (GLASS, Stage::Glass)
    } else {
        (0, Stage::Walls)
    })
}

/// A transept arm's column at signed `du` (folded `b`) from the transept's axis and folded
/// `a` (48 or more) from the nave's: the arm's vault, its side walls (an arch where each
/// aisle meets them, a clerestory lancet per bay), and its end wall with a portal and a rose.
fn transept(du: i32, b: i32, a: i32, w: i32) -> Cell {
    if a >= ARM_END {
        if w >= main_roof(b) {
            return None;
        }
        if pointed_arch(du, w, 14, 56) {
            return AIR;
        }
        if let Some(c) = rose(du, w - TRANSEPT_ROSE_W, 28, a >= ARM_END + WALL - 2) {
            return Some(c);
        }
        return wall(STONE);
    }
    let t = (a - (HALF + WALL)).rem_euclid(BAY);
    if b < T_HALF {
        let y = 2 * b + 1;
        let h = groin(t, y, T_HALF, SPRING, APEX);
        let x = 2 * t - (BAY - 1);
        return vault(h, rib(t, y, T_HALF), x.abs() <= 3 && y <= 3, w);
    }
    if w >= main_roof(b) {
        return None;
    }
    if a < AISLE_OUT && pointed_arch(a - (HALF + WALL + AISLE_OUT) / 2, w, 16, AISLE_APEX) {
        return AIR;
    }
    let [cle, cle_top] = CLERESTORY;
    if (cle..cle_top).contains(&w) {
        return lancet(t, w - cle, b - T_HALF, 12, cle_top - cle);
    }
    if (cle - 6..cle).contains(&w) || (cle_top..SPRING).contains(&w) {
        return wall(TRIM);
    }
    wall(STONE)
}

/// The lantern over the crossing at signed `(du, dv)` (folded `(b, a)`): four crossing arches
/// on corner piers, the tower's walls with two lancets a face from 34 m, a flat stone roof at
/// 40 m with an oculus open to the sky, a parapet of merlons and a pinnacle on each corner.
fn lantern(du: i32, dv: i32, b: i32, a: i32, w: i32) -> Cell {
    let towers = |i: u8| Some((i, Stage::Towers));
    let glass = |outer: bool| {
        if outer {
            Some((GLASS, Stage::Glass))
        } else {
            AIR
        }
    };
    let interior = b < T_HALF && a < HALF;
    if w >= LANTERN_TOP {
        if w < LANTERN_TOP + 6 {
            let open = d2(2 * du + 1, 2 * dv + 1) < i64::from(2 * OCULUS).pow(2);
            return if open { AIR } else { towers(STONE) };
        }
        if w < LANTERN_TOP + 14 && (b >= T_HALF + WALL - 3 || a >= HALF + WALL - 3) {
            return merlon(du + dv + 200).then_some((TRIM, Stage::Towers));
        }
        if b >= T_HALF && a >= HALF {
            let r = 5 * (LANTERN_TOP + 40 - w) / 34;
            let o = oct(2 * (b - 36) + 1, 2 * (a - 44) + 1);
            return (o <= 2000 * i64::from(r)).then_some((TRIM, Stage::Towers));
        }
        return None;
    }
    if interior {
        return AIR;
    }
    let lights = |d: i32, h: i32| pointed_arch(d + 16, h, 8, 50) || pointed_arch(d - 16, h, 8, 50);
    if b >= T_HALF && a < HALF {
        if pointed_arch(dv, w, HALF, 260) {
            return AIR;
        }
        if lights(dv, w - 340) {
            return glass(b >= T_HALF + WALL - 2);
        }
    } else if a >= HALF && b < T_HALF {
        if pointed_arch(du, w, T_HALF, 250) {
            return AIR;
        }
        if lights(du, w - 340) {
            return glass(a >= HALF + WALL - 2);
        }
    }
    towers(STONE)
}

/// A flying buttress at the nave's bay boundary `c`: a pier outside the aisle's wall to 16 m
/// with a pinnacle to 20 m, and a flyer from the pier over the lean-to roof to the
/// clerestory's wall, each column at `u` and folded `a`.
fn buttress(u: i32, a: i32, w: i32) -> Cell {
    for c in FLYERS {
        let du = u - c;
        if (-5..5).contains(&du) && (OUTER..OUTER + 20).contains(&a) {
            if w < 160 {
                return wall(STONE);
            }
            let r = 10 * (200 - w) / 40;
            let o = oct(2 * du + 1, 2 * (a - OUTER - 10) + 1);
            return (w < 200 && o <= 1000 * i64::from(r)).then_some((TRIM, Stage::Towers));
        }
        if (-3..3).contains(&du) && (HALF + WALL..OUTER).contains(&a) {
            let f = 150 + (OUTER - a) * 50 / (OUTER - HALF - WALL);
            return (f..f + 6).contains(&w).then_some((STONE, Stage::Walls));
        }
    }
    None
}

/// The slate of the roofs over a column at `u`, folded `a` from the nave's axis and `b` from
/// the transept's, and radius `r` from the apse's centre: the nave's and the choir's pitched
/// roofs, the transept's, the apse's cone, and the lean-to roofs over the aisles and the
/// ambulatory.
fn roofs(u: i32, a: i32, b: i32, r: Option<i32>, w: i32) -> bool {
    let long = (WEST - 4..CROSS_U0).contains(&u) || (CROSS_U1..APSE_U).contains(&u);
    let main = if let Some(r) = r {
        r < ROOF_HALF && slab(w, main_roof(r))
            || (HALF + WALL..OUTER + 4).contains(&r) && slab(w, lean_to(r))
    } else {
        long && (a < ROOF_HALF && slab(w, main_roof(a))
            || (HALF + WALL..OUTER + 4).contains(&a) && slab(w, lean_to(a)))
    };
    main || b < ROOF_HALF && a < ARM_END + WALL + 4 && slab(w, main_roof(b))
}

/// The church's index and stage at castle-local `(u, v, w)`.
fn church(u: i32, v: i32, w: i32) -> Cell {
    let (dv, a) = (v - NAVE_V, fold(v, NAVE_V));
    let (du, b) = (u - TRANSEPT_U, fold(u, TRANSEPT_U));
    if b < T_HALF + WALL && a < HALF + WALL {
        return lantern(du, dv, b, a, w);
    }
    if let Some(c) = buttress(u, a, w) {
        return Some(c);
    }
    let apse = (u >= APSE_U).then(|| {
        let x = 2 * (u - APSE_U) + 1;
        let y = 2 * dv + 1;
        (i64::from(x * x + y * y).isqrt() as i32 / 2, x, y)
    });
    if roofs(u, a, b, apse.map(|p| p.0), w) {
        return Some((SLATE, Stage::Roofs));
    }
    if b < T_HALF + WALL && a < ARM_END + WALL {
        return transept(du, b, a, w);
    }
    if let Some((r, x, y)) = apse {
        if r >= OUTER {
            return None;
        }
        // Five bays over the half turn from +v through +u to -v.
        let th = (1024 - turn(x, y)).rem_euclid(4096);
        let t = (th * 5).rem_euclid(2048) * BAY / 2048;
        return section(t, r, w, true);
    }
    if a >= OUTER || u < WEST {
        return None;
    }
    if u < NAVE_U0 {
        return west_front(u, dv, a, w);
    }
    let t = if u < CROSS_U0 {
        (u - NAVE_U0).rem_euclid(BAY)
    } else {
        (u - CROSS_U1).rem_euclid(BAY)
    };
    section(t, a, w, false)
}

/// The church's parts: the church's rule over its box, the west portal's two wooden leaves
/// standing open outward, and a torch in each aisle bay against the outer wall.
pub(crate) fn church_parts() -> Vec<Part> {
    let mut p = vec![Part::staged(
        &[STONE, TRIM, SLATE, GLASS],
        CHURCH_LO,
        CHURCH_HI,
        church,
    )];
    for v in [NAVE_V - 17, NAVE_V + 15] {
        p.push(Part::fill(
            Stage::Fittings,
            [WEST - 14, v, 0],
            [WEST, v + 2, 54],
            WOOD,
        ));
    }
    for k in 0..4 {
        let u = NAVE_U0 + BAY / 2 + BAY * k - 1;
        p.push(torch([u, NAVE_V - AISLE_OUT, 40]));
        p.push(torch([u, NAVE_V + AISLE_OUT - 2, 40]));
    }
    p
}
