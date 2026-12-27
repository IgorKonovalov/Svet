//! The crusader fortress the hills' castle stands in: two concentric curtain walls around the
//! church's ward, the outer one on a talus glacis, round towers with machicolations and arrow
//! slits, a bent ramp from the hill up to the outer gate, ablaq bands of basalt in the
//! limestone, flat terraces behind parapets, and in the outer ward a great hall with a loggia,
//! a cistern court, stables, a windmill on a tower, palms and mashrabiya screens.
//!
//! Its box is `u` and `v` in `-300..900` ([`crate::Fortress::Crusader`]), the church at the
//! same local coordinates as in the hall's list. Below the floor inside the outer wall's
//! footprint the site fills the ground with stone ([`crate::Site::fill_box`]); the parts list
//! only what stands outside that footprint (the glacis and the ramp) or is cut into it (the
//! cistern).

use crate::parts::{Part, Stage, d2, merlon, pointed_arch, ring_merlon, torch, turn};
use crate::{
    BASALT, EXPLICIT_AIR, IRON, LIMESTONE, LIMESTONE_OCHRE, LIMESTONE_PALE, PALM_BARK, PALM_FROND,
    RUBBLE_CORE, SLATE, WATER, WOOD,
};

/// The rows [`ablaq`] gives.
const STONES: [u8; 4] = [LIMESTONE, LIMESTONE_PALE, LIMESTONE_OCHRE, BASALT];
/// Dressed ashlar plus mortar rubble core for thick fortress masonry (Plan 0194).
const CORE_STONES: [u8; 5] = [
    LIMESTONE,
    LIMESTONE_PALE,
    LIMESTONE_OCHRE,
    BASALT,
    RUBBLE_CORE,
];
/// Dressed ashlar, mortar rubble core and interior timber lacing joists.
const WALL_MATS: [u8; 6] = [
    LIMESTONE,
    LIMESTONE_PALE,
    LIMESTONE_OCHRE,
    BASALT,
    RUBBLE_CORE,
    WOOD,
];
/// The outer wall's outer faces on `u` and on `v` (minimum inclusive, maximum exclusive).
pub const OUTER: [i32; 2] = [-160, 760];
pub(crate) const OUTER_T: i32 = 16;
const OUTER_TOP: i32 = 100;
/// The inner wall's outer faces on `u` and on `v`, around the church's ward.
pub const INNER: [i32; 2] = [60, 540];
pub(crate) const INNER_T: i32 = 20;
const INNER_TOP: i32 = 150;
/// The gates' axis: both gates face west, on `v` 300.
pub(crate) const GATE_V: i32 = 300;
/// The outer gate's passage, `u` and `v` (minimum inclusive, maximum exclusive): the one
/// opening of the outer wall at the ward's floor.
pub const OUTER_GATE: ([i32; 2], [i32; 2]) = ([-180, -140], [GATE_V - 15, GATE_V + 15]);
/// The ramp's rise from its foot on the hill to the outer gate's threshold.
pub const RAMP_RISE: i32 = 56;
/// The ramp's centre line, from its foot at the box's edge through its two turns to the outer
/// gate's threshold: castle-local columns.
pub const RAMP: [[i32; 2]; 4] = [[-296, 100], [-244, 100], [-244, GATE_V], [-160, GATE_V]];
/// Half the ramp's width.
const RAMP_HALF: i32 = 12;
/// The ramp's run along its centre line, foot to gate.
const RAMP_RUN: i32 = 289;

/// The stone of a fortress wall at `(u, v, w)`: a course of basalt 5 voxels tall every 30
/// (the ablaq), and between them ashlar of limestone in courses 5 tall, blocks 12 long with
/// the joints staggered course to course, each block one of three tints by its hash; the
/// lowest 2 m weathered toward ochre, as soil splash and damp stain a wall's foot.
pub(crate) fn ablaq(u: i32, v: i32, w: i32) -> u8 {
    if w.rem_euclid(30) < 5 {
        return BASALT;
    }
    let course = w.div_euclid(5);
    let s = 6 * course.rem_euclid(2);
    let h = hash3((u + s).div_euclid(12), (v + s).div_euclid(12), course) % 16;
    let ochre = if w < 20 { 6 } else { 2 };
    if h < ochre {
        LIMESTONE_OCHRE
    } else if h < ochre + 4 {
        LIMESTONE_PALE
    } else {
        LIMESTONE
    }
}

/// The mortar-bound rubble-core fill inside a thick masonry mass, where no untouched face
/// shows it: one uniform material so deep bricks stay `Brick::Uniform` (Plan 0194).
const fn core() -> u8 {
    RUBBLE_CORE
}

/// A hash of three integers to 0..2^16: a seeded mix, the same on every platform.
pub(crate) fn hash3(a: i32, b: i32, c: i32) -> u32 {
    let mut x = (a as u32).wrapping_mul(0x9e37_79b1)
        ^ (b as u32).wrapping_mul(0x85eb_ca77)
        ^ (c as u32).wrapping_mul(0xc2b2_ae3d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    x & 0xffff
}

/// How far column `(u, v)` lies outside the outer wall's faces, the larger of the four axis
/// distances; zero or less inside.
fn outside(u: i32, v: i32) -> i32 {
    (OUTER[0] - u)
        .max(u - OUTER[1] + 1)
        .max(OUTER[0] - v)
        .max(v - OUTER[1] + 1)
}

/// Whether column `(u, v)` lies in the band of a square ring wall whose outer faces are `f`
/// on both axes and whose thickness is `t`.
fn ring(u: i32, v: i32, f: [i32; 2], t: i32) -> bool {
    let inside = |a: i32, lo: i32, hi: i32| (lo..hi).contains(&a);
    inside(u, f[0], f[1])
        && inside(v, f[0], f[1])
        && !(inside(u, f[0] + t, f[1] - t) && inside(v, f[0] + t, f[1] - t))
}

/// Whether column `(u, v)` lies in the inner wall's band.
pub fn inner_wall(u: i32, v: i32) -> bool {
    ring(u, v, INNER, INNER_T)
}

/// Whether column `(u, v)` lies inside the outer wall's inner faces: the outer ward and all
/// it holds.
pub fn inside_outer_wall(u: i32, v: i32) -> bool {
    let r = OUTER[0] + OUTER_T..OUTER[1] - OUTER_T;
    r.contains(&u) && r.contains(&v)
}

/// The ramp's walking surface at run `s` from its foot: the top solid voxel, from
/// `-RAMP_RISE - 1` at the foot to `-1` at the gate (the ward's floor), rising at most one
/// voxel per two along the run.
pub fn ramp_top(s: i32) -> i32 {
    -RAMP_RISE - 1 + s.clamp(0, RAMP_RUN) * RAMP_RISE / RAMP_RUN
}

/// The run from the ramp's foot of column `(u, v)` and the parapets' sides there: `None` off
/// the ramp. The legs run +u, +v, +u along [`RAMP`]; each turn is a flat landing.
pub(crate) fn ramp_at(u: i32, v: i32) -> Option<(i32, bool)> {
    let [a, b, c, d] = RAMP;
    let h = RAMP_HALF;
    let near = |x: i32, lo: i32, hi: i32| x < lo + 2 || x >= hi - 2;
    let across = |x: i32, c: i32| (c - h..c + h).contains(&x);
    let along = |x: i32, lo: i32, hi: i32| (lo..hi).contains(&x);
    // The first landing's run, and the second's.
    let l1 = b[0] - h - a[0];
    let l2 = l1 + (c[1] - h) - (b[1] + h) + 1;
    if across(v, a[1]) && along(u, -300, b[0] - h) {
        return Some(((u - a[0]).max(0), near(v, a[1] - h, a[1] + h)));
    }
    if across(u, b[0]) && across(v, b[1]) {
        return Some((l1, v < b[1] - h + 2 || u >= b[0] + h - 2));
    }
    if across(u, b[0]) && along(v, b[1] + h, c[1] - h) {
        return Some((l1 + (v - b[1] - h) + 1, near(u, b[0] - h, b[0] + h)));
    }
    if across(u, c[0]) && across(v, c[1]) {
        return Some((l2, u < c[0] - h + 2 || v >= c[1] + h - 2));
    }
    if across(v, c[1]) && along(u, c[0] + h, d[0]) {
        return Some((l2 + (u - c[0] - h) + 1, near(v, c[1] - h, c[1] + h)));
    }
    None
}

/// The talus glacis outside the outer wall: below the floor a slope of stone falling two
/// voxels for each one out, to the box's bottom; over the floor a battered foot 24 tall and
/// 12 out at its base.
fn glacis() -> Part {
    Part::new(
        Stage::Plinth,
        &CORE_STONES,
        [-300, -300, -100],
        [900, 900, 24],
        |u, v, w| {
            let d = outside(u, v);
            if d <= 0 {
                return None;
            }
            let solid = if w < 0 { 2 * d <= -w } else { 2 * d <= 24 - w };
            let deep = w < -2 && 2 * d <= -w - 6 && ramp_at(u, v).is_none();
            solid.then(|| if deep { core() } else { ablaq(u, v, w) })
        },
    )
}

/// The ramp: an embankment of stone from the box's bottom to its walking surface, the cut
/// above it written as air to the floor (through any hill), and a parapet 8 tall on each side
/// the ramp does not continue.
fn ramp() -> Part {
    Part::new(
        Stage::Plinth,
        &[
            LIMESTONE,
            LIMESTONE_PALE,
            LIMESTONE_OCHRE,
            BASALT,
            EXPLICIT_AIR,
        ],
        [-300, 80, -100],
        [-160, 320, 8],
        |u, v, w| {
            let (s, edge) = ramp_at(u, v)?;
            let top = ramp_top(s);
            if w <= top {
                return Some(ablaq(u, v, w));
            }
            if edge && w <= top + 8 {
                return Some(LIMESTONE);
            }
            (w < 0).then_some(EXPLICIT_AIR)
        },
    )
}

/// Round-tower `(cu, cv, r, top, toward)` geometry shared by [`towers`] and [`curtain`] so
/// curtain walls keep dressed ashlar around intersecting tower chambers and arrow slits.
fn tower_specs() -> [(i32, i32, i32, i32, [i32; 2]); 17] {
    let c = OUTER[0] + OUTER_T / 2;
    let e = OUTER[1] - OUTER_T / 2;
    let (i, j) = (INNER[0] + INNER_T / 2, INNER[1] - INNER_T / 2);
    [
        (c, c, 30, 130, [1, 1]),
        (e, c, 30, 130, [-1, 1]),
        (c, e, 30, 130, [1, -1]),
        (e, e, 30, 130, [-1, -1]),
        (300, c, 30, 130, [0, 1]),
        (300, e, 30, 130, [0, -1]),
        (e, 300, 30, 130, [-1, 0]),
        (c, GATE_V - 50, 30, 130, [1, 0]),
        (c, GATE_V + 50, 30, 130, [1, 0]),
        (i, i, 36, 190, [-1, -1]),
        (j, i, 36, 190, [1, -1]),
        (i, j, 36, 190, [-1, 1]),
        (j, j, 36, 190, [1, 1]),
        (300, i, 36, 190, [0, -1]),
        (300, j, 36, 190, [0, 1]),
        (i, GATE_V - 50, 26, 180, [-1, 0]),
        (i, GATE_V + 50, 26, 180, [-1, 0]),
    ]
}

/// A square ring wall with outer faces `f`, `t` thick and `top` tall, in ablaq over a
/// mortar-bound rubble core with interior timber lacing joists, its outer 4 voxels carrying
/// merlons 8 tall over a wall walk.
fn curtain(f: [i32; 2], t: i32, top: i32) -> Part {
    let specs = tower_specs();
    Part::new(
        Stage::Walls,
        &WALL_MATS,
        [f[0], f[0], 0],
        [f[1], f[1], top + 8],
        move |u, v, w| {
            if !ring(u, v, f, t) {
                return None;
            }
            if w < top {
                let near_gate =
                    u < f[0] + t + 2 && (GATE_V - 18..GATE_V + 18).contains(&v) && w < 54;
                let near_tower = specs
                    .iter()
                    .any(|&(cu, cv, r, _, _)| d2(u - cu, v - cv) < i64::from((r + 3) * (r + 3)));
                let deep = (2..top - 2).contains(&w)
                    && !near_gate
                    && !near_tower
                    && ring(u, v, [f[0] + 2, f[1] - 2], t - 4);
                if deep {
                    // Embedded interior timber tie-beams (`chainage`) strictly inside the core.
                    let joist_w = w % 40 >= 38;
                    let deep3 = ring(u, v, [f[0] + 3, f[1] - 3], t - 6);
                    if joist_w && deep3 && ((u + v).rem_euclid(16) < 2) {
                        return Some(WOOD);
                    }
                    return Some(core());
                }
                return Some(ablaq(u, v, w));
            }
            let rim = ring(u, v, f, 4);
            (rim && merlon(u + v)).then_some(LIMESTONE)
        },
    )
}

/// A round tower centred at `(cu, cv)` of radius `r` and `top` tall: hollow to `r - 10` under
/// a terrace 2 thick, its door at the foot toward `toward` (the ward, a unit or diagonal
/// step), two rows of arrow slits, and at the top a gallery corbelled out 3 voxels (a corbel
/// in every other thirty-second of the turn, one voxel out for each two up) whose floor is
/// open between the corbels (the machicolations), under a parapet with merlons.
fn round_tower(cu: i32, cv: i32, r: i32, top: i32, toward: [i32; 2]) -> Part {
    let reach = r + 4;
    Part::new(
        Stage::Towers,
        &CORE_STONES,
        [cu - reach, cv - reach, 0],
        [cu + reach, cv + reach, top + 10],
        move |u, v, w| {
            let (du, dv) = (u - cu, v - cv);
            let r2 = d2(du, dv);
            let within = |k: i32| r2 < i64::from(k * k);
            let corbel = (turn(du, dv) * 32 / 4096) % 2 == 0;
            if within(r) {
                if w >= top {
                    return None;
                }
                if w >= top - 2 {
                    return Some(ablaq(u, v, w));
                }
                if within(r - 10) {
                    return Some(0);
                }
                let slit = (40..56).contains(&w) || (80..96).contains(&w);
                if slit && (du.abs() <= 1 || dv.abs() <= 1) {
                    return Some(0);
                }
                let (a, b) = (
                    du * toward[0] + dv * toward[1],
                    du * toward[1] - dv * toward[0],
                );
                let diagonal = toward[0] != 0 && toward[1] != 0;
                let off = if diagonal {
                    b.abs() * 707 / 1000
                } else {
                    b.abs()
                };
                if a > 0 && off < 6 && w < 24 {
                    return Some(0);
                }
                let near_slit = ((38..58).contains(&w) || (78..98).contains(&w))
                    && (du.abs() <= 3 || dv.abs() <= 3);
                let near_door = a >= -2 && off < 9 && w < 27;
                if w >= 2 && within(r - 2) && !within(r - 8) && !near_slit && !near_door {
                    return Some(core());
                }
                return Some(ablaq(u, v, w));
            }
            if !within(r + 3) {
                return None;
            }
            if (top - 8..top - 2).contains(&w) {
                let out = (w - (top - 8)) / 2 + 1;
                return (corbel && within(r + out)).then(|| ablaq(u, v, w));
            }
            if (top - 2..top).contains(&w) {
                return corbel.then(|| ablaq(u, v, w));
            }
            if w >= top && !within(r + 1) {
                return (w < top + 6 || ring_merlon(du, dv)).then_some(LIMESTONE);
            }
            None
        },
    )
}

/// The outer wall's towers (each corner, three sides' middles, a pair flanking the gate) and
/// the inner wall's (each corner, the north and south middles, a pair flanking its gate; none
/// on its east side, where the apse stands close).
fn towers() -> Vec<Part> {
    tower_specs()
        .into_iter()
        .map(|(cu, cv, r, top, toward)| round_tower(cu, cv, r, top, toward))
        .collect()
}

/// The two gates' passages (a pointed arch 30 wide, 5 m tall, through the wall and the
/// glacis' foot), the outer gate's portcullis half raised, and a torch on each side of each
/// gate's outer face.
fn gates() -> Vec<Part> {
    let ([u0, u1], [v0, v1]) = OUTER_GATE;
    let arch = |_: i32, v: i32, w: i32| pointed_arch(v - GATE_V, w, 15, 50).then_some(0);
    let mut p = vec![
        Part::new(Stage::Walls, &[], [u0, v0, 0], [u1, v1, 50], arch),
        Part::new(
            Stage::Walls,
            &[],
            [INNER[0] - 4, v0, 0],
            [INNER[0] + INNER_T + 4, v1, 50],
            arch,
        ),
        Part::new(
            Stage::Fittings,
            &[IRON],
            [-150, v0, 25],
            [-148, v1, 50],
            |_, v, w| {
                let bar = (v - GATE_V).rem_euclid(6) < 2 || w.rem_euclid(8) < 2;
                (pointed_arch(v - GATE_V, w, 15, 50) && bar).then_some(IRON)
            },
        ),
    ];
    for v in [GATE_V - 17, GATE_V + 15] {
        p.push(torch([OUTER[0] - 2, v, 40]));
        p.push(torch([INNER[0] - 2, v, 40]));
    }
    p
}

/// The great hall in the north of the outer ward, `u` 160..440 and `v` -120..-50, 8 m to a
/// flat roof behind merlons; its windows are pointed and filled with mashrabiya (a wooden
/// lattice of diagonals 2 thick every 6 voxels, each a stair of faces). Before its south face
/// the loggia: an arcade of pointed arches on piers every 30 under a roof terrace at 5 m. The
/// hall's door opens into the loggia, a torch on each side.
fn great_hall() -> Vec<Part> {
    const LO: [i32; 2] = [160, -120];
    const HI: [i32; 2] = [440, -50];
    const T: i32 = 6;
    const ROOF: i32 = 74;
    const FRONT: i32 = -26;
    let lattice = |a: i32, w: i32| (a + w).rem_euclid(6) < 2 || (a - w).rem_euclid(6) < 2;
    let window = |u: i32, w: i32, lo: i32, tall: i32| {
        let t = (u - LO[0]).rem_euclid(40);
        (14..26).contains(&t) && pointed_arch(t - 20, w - lo, 6, tall)
    };
    let mut p = vec![Part::staged(
        &WALL_MATS,
        [LO[0], LO[1], 0],
        [HI[0], FRONT, ROOF + 8],
        move |u, v, w| {
            if v >= HI[1] {
                // The loggia.
                if (ROOF - 24..ROOF - 18).contains(&w) {
                    return Some((ablaq(u, v, w), Stage::Roofs));
                }
                if w >= ROOF - 18 {
                    let rim = v >= FRONT - 4 && merlon(u);
                    return (rim && w < ROOF - 10).then_some((LIMESTONE, Stage::Roofs));
                }
                let end = u < LO[0] + 4 || u >= HI[0] - 4;
                let front = v >= FRONT - 4;
                let pier = !pointed_arch((u - LO[0]).rem_euclid(30) - 15, w, 12, 44);
                return ((end || front) && (end || pier)).then(|| (ablaq(u, v, w), Stage::Walls));
            }
            if w >= ROOF + 2 {
                let rim =
                    !((LO[0] + 3..HI[0] - 3).contains(&u) && (LO[1] + 3..HI[1] - 3).contains(&v));
                return (rim && merlon(u + v)).then_some((LIMESTONE, Stage::Roofs));
            }
            if w >= ROOF {
                return Some((ablaq(u, v, w), Stage::Roofs));
            }
            let shell = u < LO[0] + T || u >= HI[0] - T || v < LO[1] + T || v >= HI[1] - T;
            if !shell {
                return Some((0, Stage::Walls));
            }
            if v >= HI[1] - T && pointed_arch(u - 300, w, 10, 40) {
                return Some((0, Stage::Walls));
            }
            let north = v < LO[1] + T && window(u, w, 20, 30);
            let south = v >= HI[1] - T && window(u, w, ROOF - 18, 16);
            if north || south {
                return Some(if lattice(u, w) {
                    (WOOD, Stage::Glass)
                } else {
                    (0, Stage::Glass)
                });
            }
            // Middle 2 voxels of the 6-voxel great hall walls: mortar rubble core with
            // embedded timber wall-plate joists away from doors and windows.
            let mid_u =
                (LO[0] + 2..LO[0] + T - 2).contains(&u) || (HI[0] - T + 2..HI[0] - 2).contains(&u);
            let mid_v =
                (LO[1] + 2..LO[1] + T - 2).contains(&v) || (HI[1] - T + 2..HI[1] - 2).contains(&v);
            let in_u_body = (LO[0] + 2..HI[0] - 2).contains(&u);
            let in_v_body = (LO[1] + 2..HI[1] - 2).contains(&v);
            let near_door = v >= HI[1] - T && (u - 300).abs() <= 13 && w < 43;
            let wt = (u - LO[0]).rem_euclid(40);
            let near_north_win = v < LO[1] + T && (11..29).contains(&wt) && (17..53).contains(&w);
            let near_south_win =
                v >= HI[1] - T && (11..29).contains(&wt) && (ROOF - 21..ROOF + 1).contains(&w);
            if (2..ROOF - 2).contains(&w)
                && ((mid_u && in_v_body) || (mid_v && in_u_body))
                && !near_door
                && !near_north_win
                && !near_south_win
            {
                let mat = if (36..38).contains(&w) { WOOD } else { core() };
                return Some((mat, Stage::Walls));
            }
            Some((ablaq(u, v, w), Stage::Walls))
        },
    )];
    p.push(torch([286, HI[1], 26]));
    p.push(torch([312, HI[1], 26]));
    p
}

/// The cistern court in the south of the outer ward: a basin 24 deep cut into the ground,
/// `u` 210..390 and `v` 610..690, a ramp of steps down its north side into its water (16
/// deep), a parapet around its rim open at the steps, and a well head in its middle standing
/// out of the water.
fn cistern() -> Part {
    const LO: [i32; 2] = [210, 610];
    const HI: [i32; 2] = [390, 690];
    const DEPTH: i32 = 24;
    Part::new(
        Stage::Walls,
        &[
            LIMESTONE,
            LIMESTONE_PALE,
            LIMESTONE_OCHRE,
            BASALT,
            EXPLICIT_AIR,
            WATER,
        ],
        [LO[0] - 2, LO[1] - 2, -DEPTH],
        [HI[0] + 2, HI[1] + 2, 8],
        |u, v, w| {
            let basin = (LO[0]..HI[0]).contains(&u) && (LO[1]..HI[1]).contains(&v);
            let steps = (290..310).contains(&u);
            if !basin {
                return (w >= 0 && !(steps && v < LO[1])).then_some(LIMESTONE);
            }
            if w >= 0 {
                return None;
            }
            let r2 = d2(u - 300, v - 650);
            if (25..64).contains(&r2) && w < -4 {
                return Some(ablaq(u, v, w));
            }
            let floor = if steps {
                -(v - LO[1]).min(DEPTH)
            } else {
                -DEPTH
            };
            if w < floor {
                return None;
            }
            Some(if w < -8 { WATER } else { EXPLICIT_AIR })
        },
    )
}

/// The stables in the east of the outer ward, `u` 600..700 and `v` 160..440: walls 4 m tall,
/// a timber roof, arched stall openings every 40 on the ward's side and wooden partitions
/// between the stalls.
fn stables() -> Part {
    const LO: [i32; 2] = [600, 160];
    const HI: [i32; 2] = [700, 440];
    const T: i32 = 6;
    const ROOF: i32 = 40;
    Part::staged(
        &WALL_MATS,
        [LO[0], LO[1], 0],
        [HI[0], HI[1], ROOF + 4],
        |u, v, w| {
            if w >= ROOF {
                return Some((WOOD, Stage::Roofs));
            }
            let shell = u < LO[0] + T || u >= HI[0] - T || v < LO[1] + T || v >= HI[1] - T;
            if !shell {
                let stall = (v - LO[1]).rem_euclid(40) < 2 && u >= LO[0] + 20 && w < 16;
                return Some(if stall {
                    (WOOD, Stage::Fittings)
                } else {
                    (0, Stage::Walls)
                });
            }
            let t = (v - LO[1]).rem_euclid(40);
            let open = u < LO[0] + T && (4..36).contains(&t) && pointed_arch(t - 20, w, 12, 32);
            if open {
                return Some((0, Stage::Walls));
            }
            let mid_u =
                (LO[0] + 2..LO[0] + T - 2).contains(&u) || (HI[0] - T + 2..HI[0] - 2).contains(&u);
            let mid_v =
                (LO[1] + 2..LO[1] + T - 2).contains(&v) || (HI[1] - T + 2..HI[1] - 2).contains(&v);
            let in_u_body = (LO[0] + 2..HI[0] - 2).contains(&u);
            let in_v_body = (LO[1] + 2..HI[1] - 2).contains(&v);
            let near_arch = u < LO[0] + T && (2..38).contains(&t) && w < 35;
            if (2..ROOF - 2).contains(&w)
                && ((mid_u && in_v_body) || (mid_v && in_u_body))
                && !near_arch
            {
                return Some((core(), Stage::Walls));
            }
            Some((ablaq(u, v, w), Stage::Walls))
        },
    )
}

/// A tower mill on the outer wall's south-east tower's terrace: a round body of radius 12
/// to `w` 186 under a slate cone, an axle out toward +u, and four sails, each a spar with a
/// lattice of wood on one side.
fn windmill() -> Vec<Part> {
    let c = OUTER[1] - OUTER_T / 2;
    let (cu, cv) = (c, c);
    const BASE: i32 = 130;
    const TOP: i32 = 186;
    const HUB: i32 = 172;
    const SAIL_U: i32 = 36;
    vec![
        Part::new(
            Stage::Towers,
            &STONES,
            [cu - 12, cv - 12, BASE],
            [cu + 12, cv + 12, TOP],
            move |u, v, w| {
                let r2 = d2(u - cu, v - cv);
                (r2 < 144).then(|| if r2 < 64 { 0 } else { ablaq(u, v, w) })
            },
        ),
        Part::new(
            Stage::Roofs,
            &[SLATE],
            [cu - 14, cv - 14, TOP],
            [cu + 14, cv + 14, TOP + 12],
            move |u, v, w| {
                let r = 13 * (TOP + 12 - w) / 12;
                (d2(u - cu, v - cv) <= i64::from(r * r)).then_some(SLATE)
            },
        ),
        Part::new(
            Stage::Fittings,
            &[WOOD],
            [cu + 11, cv - 34, HUB - 34],
            [cu + SAIL_U + 2, cv + 35, HUB + 35],
            move |u, v, w| {
                let (dv, dw) = (v - cv, w - HUB);
                if u < cu + SAIL_U {
                    return (dv.abs() <= 1 && dw.abs() <= 1).then_some(WOOD);
                }
                let spar = (dv.abs() <= 1 && dw.abs() <= 34) || (dw.abs() <= 1 && dv.abs() <= 34);
                // Each sail on the side its arm turns toward.
                let sail = |along: i32, side: i32| {
                    (4..=34).contains(&along)
                        && (2..=8).contains(&side)
                        && (side % 3 == 2 || along % 6 == 0)
                };
                let sails = sail(dv, dw) || sail(-dv, -dw) || sail(dw, -dv) || sail(-dw, dv);
                (spar || sails).then_some(WOOD)
            },
        ),
    ]
}

/// A palm at `(cu, cv)`: a trunk of radius 2 leaning along `lean` (a unit step), its height
/// from its column, and a crown of eight drooping fronds, each 3 thick and 28 long.
fn palm(cu: i32, cv: i32, lean: [i32; 2]) -> Part {
    let top = 60 + (cu * 7 + cv * 13).rem_euclid(20);
    let off = move |w: i32| w * w / 800;
    let tip = off(top);
    let (tu, tv) = (cu + lean[0] * tip, cv + lean[1] * tip);
    const DIRS: [[i32; 2]; 8] = [
        [1000, 0],
        [707, 707],
        [0, 1000],
        [-707, 707],
        [-1000, 0],
        [-707, -707],
        [0, -1000],
        [707, -707],
    ];
    Part::new(
        Stage::Fittings,
        &[PALM_BARK, PALM_FROND],
        [cu - 40, cv - 40, 0],
        [cu + 41, cv + 41, top + 4],
        move |u, v, w| {
            if w < top {
                let o = off(w);
                let (du, dv) = (u - cu - lean[0] * o, v - cv - lean[1] * o);
                if d2(du, dv) < 6 {
                    return Some(PALM_BARK);
                }
            }
            let (du, dv) = (u - tu, v - tv);
            if d2(du, dv) <= 9 && (top - 2..top + 3).contains(&w) {
                return Some(PALM_FROND);
            }
            for [cx, cy] in DIRS {
                let along = (du * cx + dv * cy) / 1000;
                let across = (du * cy - dv * cx).abs() / 1000;
                if (1..=28).contains(&along) && across <= 1 {
                    let h = top - along * along / 48;
                    if (h - 1..=h + 1).contains(&w) {
                        return Some(PALM_FROND);
                    }
                }
            }
            None
        },
    )
}

/// The palms of the outer ward: two pairs in the west by the gate's road and four at the
/// cistern court's corners.
fn palms() -> Vec<Part> {
    vec![
        palm(-100, 150, [1, 0]),
        palm(-40, 200, [0, -1]),
        palm(-100, 450, [1, 0]),
        palm(-40, 400, [0, 1]),
        palm(180, 620, [-1, 0]),
        palm(420, 620, [1, 0]),
        palm(180, 680, [-1, 0]),
        palm(420, 680, [1, 0]),
    ]
}

/// The crusader fortress's parts, the church's between its walls and its ward's buildings.
pub(crate) fn fortress_parts() -> Vec<Part> {
    let mut p = vec![glacis()];
    p.extend(crate::dressing::ground_parts());
    p.push(curtain(OUTER, OUTER_T, OUTER_TOP));
    p.push(curtain(INNER, INNER_T, INNER_TOP));
    p.extend(towers());
    p.extend(gates());
    p.extend(crate::church::church_parts());
    p.extend(great_hall());
    p.push(cistern());
    p.push(stables());
    p.extend(windmill());
    p.extend(palms());
    p.push(ramp());
    p.extend(crate::dressing::dressing_parts());
    p
}
