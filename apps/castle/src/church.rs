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

use crate::parts::{Part, Stage, d2, merlon, oct, pointed_arch, turn};
use crate::{
    CANDLE, FLOOR_GREEN, FLOOR_RED, FLOOR_WHITE, FLOORS, GLASS, GLASS_AMBER, GLASS_RED, GLASSES,
    GOLD, IRON, MOSAIC_BLUE, MOSAIC_RED, MOSAICS, RUBBLE_CORE, SLATE, STONE, TRIM, WOOD,
};

/// The church's long axis: the central vessel's interior is `v` 260..340.
pub(crate) const NAVE_V: i32 = 300;
/// The west front's outer face; the nave starts a wall's thickness in.
pub(crate) const WEST: i32 = 142;
/// The thickness of every wall of the church.
pub(crate) const WALL: i32 = 8;
/// The nave's first bay; bays are [`BAY`] long along `u`.
const NAVE_U0: i32 = WEST + WALL;
const BAY: i32 = 40;
/// The transept's west wall's outer face, after the nave's four bays.
const CROSS_U0: i32 = NAVE_U0 + 4 * BAY;
/// The transept's axis: its interior is `u` 318..382.
const TRANSEPT_U: i32 = CROSS_U0 + 40;
/// The transept's east wall's outer face; the choir's bay follows.
pub(crate) const CROSS_U1: i32 = CROSS_U0 + 80;
/// The apse's centre line: the choir ends and the apse's half circle begins here.
pub(crate) const APSE_U: i32 = CROSS_U1 + BAY;
/// The central vessel's half width, the aisles' outer walls' inner face, and the church's
/// half width over the aisles' walls, from the axis.
pub(crate) const HALF: i32 = 40;
pub(crate) const AISLE_OUT: i32 = 80;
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
pub(crate) const APEX: i32 = 270;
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
pub(crate) fn fold(c: i32, axis: i32) -> i32 {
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

/// The apse's half dome (its conch) at bay position `t` and radius `r` from its centre: its
/// surface, a parabola from the springing line at the wall to the apex over the centre; ribs
/// at the bays' ends and the lierne ring; the boss at the centre.
fn conch(t: i32, r: i32) -> (i32, bool, bool) {
    let y = 2 * r + 1;
    let h = APEX - (APEX - SPRING) * y * y / (4 * HALF * HALF);
    (h, t <= 1 || t >= BAY - 2 || rib(BAY / 2, y, HALF), r <= 1)
}

/// The lowest voxel of the nave's vault (a rib, a boss or the web's underside) over the
/// nave's column `(u, v)`, castle-local: every voxel from the floor to one under it is air.
pub fn vault_underside(u: i32, v: i32) -> i32 {
    let (h, rib, boss) = nave_vault((u - NAVE_U0).rem_euclid(BAY), fold(v, NAVE_V));
    vault_low(h, rib, boss)
}

/// A lancet of two lights at bay position `t` (centred in the bay), `h` over its sill,
/// `half` wide and `height` tall, in a wall at `depth` from its inner face: the trim mullion
/// on the centre line, stained glass ([`stained`]) in the outer two voxels, air between; stone
/// around the opening.
fn lancet(t: i32, h: i32, depth: i32, half: i32, height: i32) -> Cell {
    let d = t - BAY / 2;
    if !pointed_arch(d, h, half, height) {
        let near_open = pointed_arch(d, h, half + 4, height + 4)
            || pointed_arch(d, h - 2, half + 4, height + 4)
            || pointed_arch(d, h + 2, half + 4, height + 4);
        let in_core = (2..=WALL - 3).contains(&depth) && (3..BAY - 3).contains(&t) && !near_open;
        return wall(if in_core { RUBBLE_CORE } else { STONE });
    }
    if d == -1 || d == 0 {
        Some((TRIM, Stage::Glass))
    } else if depth >= WALL - 2 {
        Some((stained(d, h, half, height), Stage::Glass))
    } else {
        AIR
    }
}

/// Whether the apse's clerestory lancet at bay position `t` is open at `w` (`Some(true)`) or
/// its trim tracery (`Some(false)`): a border 2 voxels deep round the opening and the
/// mullion; `None` outside the opening. The apse's
/// clerestory is unglazed, so the sun reaches the gold.
fn apse_light(t: i32, w: i32) -> Option<bool> {
    let [cle, cle_top] = CLERESTORY;
    let (d, h, height) = (t - BAY / 2, w - cle, cle_top - cle);
    if !pointed_arch(d, h, 12, height) {
        return None;
    }
    Some(pointed_arch(d, h - 2, 10, height - 4) && d != -1 && d != 0)
}

/// The stained glass of a two-light lancet at `d` across its centre line and `h` over its sill
/// (`half` wide, `height` tall): a red border 2 voxels deep round the opening; in each light a
/// column of round medallions 18 voxels apart, each in one of the six hues by its place, inside
/// an amber ring; and between them a ground of blue and red diamonds 8 voxels across.
pub(crate) fn stained(d: i32, h: i32, half: i32, height: i32) -> u8 {
    if !pointed_arch(d, h - 2, half - 2, height - 4) {
        return GLASS_RED;
    }
    // Doubled offsets from the light's centre line and from the medallion's centre.
    let x = if d >= 0 {
        2 * d + 1 - half
    } else {
        2 * d + 1 + half
    };
    let k = (h - 4).div_euclid(18);
    let y = 2 * (h - 4).rem_euclid(18) + 1 - 18;
    let r = 2 * (half / 2 - 1);
    let r2 = x * x + y * y;
    if r2 < r * r {
        let side = if d >= 0 { 3 } else { 0 };
        return GLASSES[(k + side + height).rem_euclid(6) as usize];
    }
    if r2 < (r + 2) * (r + 2) {
        return GLASS_AMBER;
    }
    if ((d + h).rem_euclid(8) < 4) == ((d - h).rem_euclid(8) < 4) {
        GLASS
    } else {
        GLASS_RED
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
    let in_depth = (2..=WALL - 3).contains(&depth);
    let [tri, tri_top] = TRIFORIUM;
    let [cle, cle_top] = CLERESTORY;
    if w < ARCADE {
        return if pointed_arch(t - BAY / 2, w, 16, ARCADE) {
            AIR
        } else if in_depth
            && (2..ARCADE - 3).contains(&w)
            && !pointed_arch(t - BAY / 2, w, 20, ARCADE + 4)
            && !pointed_arch(t - BAY / 2, (w - 2).max(0), 20, ARCADE + 4)
        {
            wall(RUBBLE_CORE)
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
    wall(if in_depth && w < top - 3 {
        RUBBLE_CORE
    } else {
        STONE
    })
}

/// The aisle's outer wall at bay position `t`, `depth` from its inner face, under `top`: a
/// lancet per bay from 2 m.
fn aisle_wall(t: i32, w: i32, depth: i32, top: i32) -> Cell {
    if w >= top {
        return None;
    }
    let c = lancet(t, w - 20, depth, 8, 60);
    if c == wall(RUBBLE_CORE) && !(2..top - 3).contains(&w) {
        return wall(STONE);
    }
    c
}

/// The section across the nave, the choir or the apse at bay position `t` and folded
/// distance `a` from the axis (the radius in the apse, whose central vault is a dome).
fn section(t: i32, a: i32, w: i32, dome: bool) -> Cell {
    if a < HALF {
        let (h, rib, boss) = if dome { conch(t, a) } else { nave_vault(t, a) };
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
        let c = lancet(t, w - 30, NAVE_U0 - 1 - u, 8, 60);
        if c == wall(RUBBLE_CORE) && !(2..lean_to(a) - 3).contains(&w) {
            return wall(STONE);
        }
        return c;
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
    let in_core = (WEST + 2..NAVE_U0 - 2).contains(&u)
        && (2..main_roof(a) - 3).contains(&w)
        && a < HALF - 2
        && !pointed_arch(dv, w, 17, 63)
        && d2(2 * dv + 1, 2 * (w - ROSE_W) + 1) >= i64::from(2 * 35).pow(2);
    wall(if in_core { RUBBLE_CORE } else { STONE })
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
        (rose_glass(x, y, r2 >= ring(19)), Stage::Glass)
    } else {
        (0, Stage::Walls)
    })
}

/// The rose's glass at doubled offsets `(x, y)` from its centre: by the sixteenth of a turn it
/// lies in, the inner ring alternating blue and red, the outer ring through the six hues.
fn rose_glass(x: i32, y: i32, outer: bool) -> u8 {
    let sector = turn(x, y) * 16 / 4096;
    if outer {
        GLASSES[(sector / 2 + 2).rem_euclid(6) as usize]
    } else if sector % 2 == 0 {
        GLASS
    } else {
        GLASS_RED
    }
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
        let in_core = (ARM_END + 2..ARM_END + WALL - 2).contains(&a)
            && (2..main_roof(b) - 3).contains(&w)
            && b < T_HALF - 2
            && !pointed_arch(du, w, 16, 59)
            && d2(2 * du + 1, 2 * (w - TRANSEPT_ROSE_W) + 1) >= i64::from(2 * 31).pow(2);
        return wall(if in_core { RUBBLE_CORE } else { STONE });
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
/// on corner piers, the tower's walls with two open lancets a face from 34 m (the light from
/// above comes in unglazed), a flat stone roof at
/// 40 m with an oculus open to the sky, a parapet of merlons and a pinnacle on each corner.
fn lantern(du: i32, dv: i32, b: i32, a: i32, w: i32) -> Cell {
    let towers = |i: u8| Some((i, Stage::Towers));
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
            return AIR;
        }
    } else if a >= HALF && b < T_HALF {
        if pointed_arch(du, w, T_HALF, 250) {
            return AIR;
        }
        if lights(du, w - 340) {
            return AIR;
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
                let in_core = (-3..3).contains(&du)
                    && (OUTER + 2..OUTER + 18).contains(&a)
                    && (2..158).contains(&w);
                return wall(if in_core { RUBBLE_CORE } else { STONE });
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

/// The light well over the altar: an oculus of radius [`WELL_R`] through the conch at
/// [`WELL_U`] on the axis, under a stone tube 2 thick up through the apse's roof, so the sky
/// over it lights the altar and the gold round it. `None` outside the tube.
const WELL_U: i32 = APSE_U + 18;
const WELL_R: i32 = 8;

fn in_well(u: i32, v: i32, r: i32) -> bool {
    d2(2 * (u - WELL_U) + 1, 2 * (v - NAVE_V) + 1) < i64::from(4 * r * r)
}

fn light_well(u: i32, v: i32, w: i32) -> Cell {
    if w >= RIDGE || !in_well(u, v, WELL_R + 2) {
        return None;
    }
    let r = (i64::from(2 * (u - APSE_U) + 1).pow(2) + i64::from(2 * (v - NAVE_V) + 1).pow(2))
        .isqrt() as i32
        / 2;
    let (h, _, _) = conch(0, r);
    if in_well(u, v, WELL_R) {
        return (w >= h - 7).then_some((0, Stage::Roofs));
    }
    // The tube from the conch's web to the roof's slab.
    (h..main_roof(r) + 4)
        .contains(&w)
        .then_some((STONE, Stage::Roofs))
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
    if let Some(c) = light_well(u, v, w) {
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
        let cell = section(t, r, w, true);
        // The mosaic: the conch's underside where no rib runs, and the wall's face over the
        // arcade, between the courses.
        let (h, rib, boss) = conch(t, r);
        let face = r == HALF && (TRIFORIUM[0]..TRIFORIUM[1]).contains(&w);
        let underside = r < HALF && w == h && !rib && !boss;
        if (face && cell == wall(STONE)) || underside {
            return wall(mosaic(t, r, u, v));
        }
        // The clerestory is open tracery: the sun through the south lancets falls on the
        // gold across the apse.
        let glass = matches!(cell, Some((g, Stage::Glass)) if GLASSES.contains(&g));
        if glass
            && (HALF..HALF + WALL).contains(&r)
            && let Some(open) = apse_light(t, w)
        {
            return Some((if open { 0 } else { TRIM }, Stage::Glass));
        }
        return cell;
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
/// standing open outward, a candle stand in each aisle bay, and the altar with its candles.
pub(crate) fn church_parts() -> Vec<Part> {
    let mut p = vec![Part::staged(
        &[
            STONE,
            TRIM,
            SLATE,
            RUBBLE_CORE,
            GLASSES[0],
            GLASSES[1],
            GLASSES[2],
            GLASSES[3],
            GLASSES[4],
            GLASSES[5],
            MOSAICS[0],
            MOSAICS[1],
            MOSAICS[2],
        ],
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
    // A candle stand in each aisle bay against the outer wall: an iron shaft to 1 m and a
    // 2 x 2 x 3 candle on it.
    for k in 0..4 {
        let u = NAVE_U0 + BAY / 2 + BAY * k - 1;
        for v in [NAVE_V - AISLE_OUT, NAVE_V + AISLE_OUT - 2] {
            p.push(Part::fill(
                Stage::Fittings,
                [u, v, 0],
                [u + 2, v + 2, 10],
                IRON,
            ));
            p.push(Part::fill(
                Stage::Fittings,
                [u, v, 10],
                [u + 2, v + 2, 13],
                CANDLE,
            ));
        }
    }
    // The Cosmatesque floor: the top course of the plinth under the nave and the crossing.
    p.push(Part::new(
        Stage::Walls,
        &FLOORS,
        [NAVE_U0, NAVE_V - HALF, -1],
        [TRANSEPT_U + T_HALF, NAVE_V + HALF, 0],
        |u, v, _| Some(cosmati(u, v)),
    ));
    // The altar under the apse's dome, 2 x 3 m and 1 m tall, with five candles along it.
    let (au, av) = (APSE_U + 10, NAVE_V - 15);
    p.push(Part::fill(
        Stage::Fittings,
        [au, av, 0],
        [au + 20, av + 30, 10],
        STONE,
    ));
    for k in 0..5 {
        let v = av + 3 + 6 * k;
        p.push(Part::fill(
            Stage::Fittings,
            [au + 10, v, 10],
            [au + 11, v + 1, 14],
            CANDLE,
        ));
    }
    p.push(corona());
    p
}

/// The corona's rim height over the floor, its radius (voxels) and the top of its chains.
const CORONA_W: i32 = 100;
const CORONA_R: i32 = 32;
const CORONA_CHAINS: i32 = 170;

/// A wheel chandelier hung from the conch's boss over the altar: a gilded rim 3 m across with
/// eight spokes to a hub, twenty-four candles on the rim, four chains from the rim to the
/// central chain, and the central chain up to the boss.
fn corona() -> Part {
    let r = CORONA_R;
    Part::new(
        Stage::Fittings,
        &[GOLD, IRON, CANDLE],
        [APSE_U - r - 2, NAVE_V - r - 2, CORONA_W],
        [APSE_U + r + 2, NAVE_V + r + 2, APEX],
        move |u, v, w| {
            let (x, y) = (2 * (u - APSE_U) + 1, 2 * (v - NAVE_V) + 1);
            let (ax, ay) = (x.abs(), y.abs());
            let r2 = d2(x, y);
            let ring = |lo: i32, hi: i32| (i64::from(lo * lo)..i64::from(hi * hi)).contains(&r2);
            if ax <= 1 && ay <= 1 && w >= CORONA_W + 6 {
                return Some(IRON);
            }
            let h = w - CORONA_W;
            if h < 3 {
                let spoke = ax <= 1 || ay <= 1 || (ax - ay).abs() <= 2;
                if ring(2 * r - 6, 2 * r) || (r2 < i64::from(4 * r * r) && spoke) || ring(0, 8) {
                    return Some(GOLD);
                }
                return None;
            }
            if h < 6 {
                if ring(0, 8) {
                    return Some(GOLD);
                }
                let candle = (turn(x, y) * 48 / 4096) % 2 == 0;
                return (ring(2 * r - 5, 2 * r - 1) && candle).then_some(CANDLE);
            }
            // Four chains from the rim, rising inward to the central chain.
            let along = 2 * r - (w - CORONA_W) * 2 * r / (CORONA_CHAINS - CORONA_W);
            let chain = |a: i32, b: i32| b <= 1 && (a - along).abs() <= 2;
            (w < CORONA_CHAINS && (chain(ax, ay) || chain(ay, ax))).then_some(IRON)
        },
    )
}

/// A cell of a window opening and what fills it: glass (a glass row or trim tracery) or open
/// air (the lantern's lights and the oculus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Glass,
    Open,
}

/// Every cell of every window opening of the church, castle-local, from the openings' shapes
/// alone: the glass plane (a wall's outer two voxels) of each lancet, rose and the apse's and
/// ambulatory's lancets, and the full depth of the lantern's lights and its oculus.
pub fn window_cells() -> Vec<([i32; 3], Pane)> {
    let mut out = Vec::new();
    let mut both = |u: i32, a: i32, w: i32, pane: Pane| {
        for v in [NAVE_V + a, NAVE_V - 1 - a] {
            out.push(([u, v, w], pane));
        }
    };
    let [cle, cle_top] = CLERESTORY;
    let bays = (NAVE_U0..CROSS_U0).chain(CROSS_U1..APSE_U);
    for u in bays {
        let t = if u < CROSS_U0 {
            u - NAVE_U0
        } else {
            u - CROSS_U1
        }
        .rem_euclid(BAY);
        for depth in WALL - 2..WALL {
            for w in cle..cle_top {
                if pointed_arch(t - BAY / 2, w - cle, 12, cle_top - cle) {
                    both(u, HALF + depth, w, Pane::Glass);
                }
            }
            for w in 20..80 {
                if pointed_arch(t - BAY / 2, w - 20, 8, 60) {
                    both(u, AISLE_OUT + depth, w, Pane::Glass);
                }
            }
        }
    }
    // The transept's clerestory lancets, its side walls' outer two voxels.
    for b in T_HALF + WALL - 2..T_HALF + WALL {
        for u in [TRANSEPT_U + b, TRANSEPT_U - 1 - b] {
            for a in HALF + WALL..ARM_END {
                let t = (a - (HALF + WALL)).rem_euclid(BAY);
                for w in cle..cle_top {
                    if pointed_arch(t - BAY / 2, w - cle, 12, cle_top - cle) {
                        both(u, a, w, Pane::Glass);
                    }
                }
            }
        }
    }
    // The roses: the west front's outer two voxels and the transept ends'.
    for u in WEST..WEST + 2 {
        for dv in -32..32 {
            for w in ROSE_W - 32..ROSE_W + 32 {
                if rose(dv, w - ROSE_W, 32, true).is_some() {
                    out.push(([u, NAVE_V + dv, w], Pane::Glass));
                }
            }
        }
        // The west ends of the aisles.
        for a in HALF + WALL..OUTER {
            for w in 30..90 {
                if pointed_arch(a - (HALF + WALL + AISLE_OUT) / 2, w - 30, 8, 60) {
                    for v in [NAVE_V + a, NAVE_V - 1 - a] {
                        out.push(([u, v, w], Pane::Glass));
                    }
                }
            }
        }
    }
    for a in ARM_END + WALL - 2..ARM_END + WALL {
        for du in -28..28 {
            for w in TRANSEPT_ROSE_W - 28..TRANSEPT_ROSE_W + 28 {
                if rose(du, w - TRANSEPT_ROSE_W, 28, true).is_some() {
                    for v in [NAVE_V + a, NAVE_V - 1 - a] {
                        out.push(([TRANSEPT_U + du, v, w], Pane::Glass));
                    }
                }
            }
        }
    }
    // The apse's and the ambulatory's lancets, by the bay position the apse's rule reads.
    for u in APSE_U..APSE_U + OUTER {
        for v in NAVE_V - OUTER..NAVE_V + OUTER {
            let (x, y) = (2 * (u - APSE_U) + 1, 2 * (v - NAVE_V) + 1);
            let r = i64::from(x * x + y * y).isqrt() as i32 / 2;
            let th = (1024 - turn(x, y)).rem_euclid(4096);
            let t = (th * 5).rem_euclid(2048) * BAY / 2048;
            for w in 0..cle_top {
                let clerestory = (HALF + WALL - 2..HALF + WALL).contains(&r);
                let glass = if clerestory {
                    (cle..cle_top).contains(&w)
                        && pointed_arch(t - BAY / 2, w - cle, 12, cle_top - cle)
                } else if (OUTER - 2..OUTER).contains(&r) {
                    pointed_arch(t - BAY / 2, w - 20, 8, 60)
                } else {
                    false
                };
                let open = clerestory && apse_light(t, w) == Some(true);
                if glass {
                    out.push(([u, v, w], if open { Pane::Open } else { Pane::Glass }));
                }
            }
        }
    }
    // The lantern's lights, through the wall, and the oculus.
    for w in 340..390 {
        for d in -40..40 {
            let light =
                pointed_arch(d + 16, w - 340, 8, 50) || pointed_arch(d - 16, w - 340, 8, 50);
            if !light {
                continue;
            }
            for depth in 0..WALL {
                if (-HALF..HALF).contains(&d) {
                    for u in [TRANSEPT_U + T_HALF + depth, TRANSEPT_U - 1 - T_HALF - depth] {
                        out.push(([u, NAVE_V + d, w], Pane::Open));
                    }
                }
                if (-T_HALF..T_HALF).contains(&d) {
                    for v in [NAVE_V + HALF + depth, NAVE_V - 1 - HALF - depth] {
                        out.push(([TRANSEPT_U + d, v, w], Pane::Open));
                    }
                }
            }
        }
    }
    for w in LANTERN_TOP..LANTERN_TOP + 6 {
        for dv in -OCULUS..OCULUS {
            for du in -OCULUS..OCULUS {
                if d2(2 * du + 1, 2 * dv + 1) < i64::from(2 * OCULUS).pow(2) {
                    out.push(([TRANSEPT_U + du, NAVE_V + dv, w], Pane::Open));
                }
            }
        }
    }
    out
}

/// The Cosmatesque floor's row at castle-local column `(u, v)` of the nave or the crossing: a
/// quincunx in each nave bay and a larger one under the lantern (a disc of red porphyry in a
/// guilloche of green and white rings, four small green discs at its corners), on a white
/// ground crossed by red diagonal bands every 12 voxels and green ones the other way.
fn cosmati(u: i32, v: i32) -> u8 {
    let dv = 2 * (v - NAVE_V) + 1;
    let (du, big) = if u < CROSS_U0 {
        let t = (u - NAVE_U0).rem_euclid(BAY);
        (2 * t - (BAY - 1), 12)
    } else {
        (2 * (u - TRANSEPT_U) + 1, 20)
    };
    let r2 = du * du + dv * dv;
    let ring = |k: i32| (2 * k) * (2 * k);
    if r2 < ring(big) {
        return FLOOR_RED;
    }
    if r2 < ring(big + 4) {
        let band =
            (i64::from(r2).isqrt() as i32 / 2 - big + turn(du, dv) * 16 / 4096).rem_euclid(2);
        return if band == 0 { FLOOR_GREEN } else { FLOOR_WHITE };
    }
    let off = big + big / 2;
    let corner = d2(du.abs() - 2 * off, dv.abs() - 2 * (off + 6));
    if corner < i64::from(ring(big / 2)) {
        return FLOOR_GREEN;
    }
    if (u + v).rem_euclid(12) < 3 {
        FLOOR_RED
    } else if (u - v).rem_euclid(12) < 2 {
        FLOOR_GREEN
    } else {
        FLOOR_WHITE
    }
}

/// The apse's mosaic at bay position `t` and radius `r` (from its centre, along the conch's
/// underside or the wall's face): a gold ground set in a tessera grid (a red tessera at every
/// fourth row and column), and in each of the five bays a standing figure, a blue robe from
/// `r` 14 to 32 under a red halo from 8 to 13.
fn mosaic(t: i32, r: i32, u: i32, v: i32) -> u8 {
    let x = (2 * t - (BAY - 1)).abs();
    if (8..14).contains(&r) && x < 9 {
        return MOSAIC_RED;
    }
    if (14..32).contains(&r) && x < 11 - (r - 14) / 6 {
        return MOSAIC_BLUE;
    }
    if u.rem_euclid(4) == 0 && v.rem_euclid(4) == 0 {
        MOSAIC_RED
    } else {
        GOLD
    }
}

/// The conch's mosaic cells, castle-local: per column of the apse inside its wall, the dome's
/// underside where no rib or boss runs and the light well does not pierce it.
pub fn conch_cells() -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for u in APSE_U..APSE_U + HALF {
        for v in NAVE_V - HALF..NAVE_V + HALF {
            let (x, y) = (2 * (u - APSE_U) + 1, 2 * (v - NAVE_V) + 1);
            let r = i64::from(x * x + y * y).isqrt() as i32 / 2;
            if r >= HALF {
                continue;
            }
            let th = (1024 - turn(x, y)).rem_euclid(4096);
            let t = (th * 5).rem_euclid(2048) * BAY / 2048;
            let (h, rib, boss) = conch(t, r);
            if !rib && !boss && !in_well(u, v, WELL_R + 2) {
                out.push([u, v, h]);
            }
        }
    }
    out
}
