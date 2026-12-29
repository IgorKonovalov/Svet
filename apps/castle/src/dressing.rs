//! What the hills' castle carries beyond its walls (the creative pass, Plan 0120): the
//! church's two west towers with their belfries and bells under openwork spires and gilded
//! crosses, the skyline the fortress is read by from the hill; banners on the towers that face
//! out; the gates' arches in striped voussoirs; the wards' ground, packed earth with a paved
//! processional way from the outer gate to the church's portal between two rows of cypresses;
//! bougainvillea hanging over the inner wall's west face and the loggia's roof, and a garden
//! on that roof.
//!
//! The church's coordinates are [`crate::church`]'s, so the towers stand on its west bay; the
//! parts are the crusader's only (the hall's box ends at `w` 450 and the cave's church has no
//! west towers).

use crate::church::{AISLE_OUT, HALF, NAVE_V, WALL, WEST, fold};
use crate::fortress::{GATE_V, INNER_T, OUTER_T, hash3, ramp_at};
use crate::parts::{Part, Stage, d2, merlon, oct, pointed_arch, turn};
use crate::{
    BASALT, BLOOM, CLOTH_RED, CLOTH_WHITE, CYPRESS, EARTH, GOLD, INNER, IRON, LIMESTONE,
    LIMESTONE_OCHRE, LIMESTONE_PALE, OUTER, PALM_BARK, PALM_FROND, RUBBLE_CORE, SPRING, STONE,
    TORCH, TRIM, WOOD, ramp_top,
};

/// The west towers' square body: `u` from the west front's outer face, 48 square, over the
/// aisle's first bay at folded `a` 40..88 from the nave's axis; doubled offsets from its
/// centre run -47..47, the interior -31..31.
const TOWER_U: i32 = WEST + 24;
const TOWER_A: i32 = HALF + 24;
/// The belfry stage's floor over the tower's top, the spire's base, its tip and the cross's
/// top.
const TOWER_TOP: i32 = 360;
const SPIRE_TOP: i32 = 600;
const CROSS_TOP: i32 = 624;

/// The west towers' rule at castle-local `(u, v, w)`: the square body from the aisles' roofs
/// (stone, string courses of trim, a blind lancet on each outer face, the belfry's two open
/// lancets a face), clasping buttresses stepping in twice, a bell on a beam, a parapet of
/// merlons and four corner pinnacles, and the openwork spire: an octagon 2 voxels thick
/// narrowing to its tip, pierced between its edges in bands, crockets on the edges, a gilded
/// ball and cross on top.
fn west_tower(u: i32, v: i32, w: i32) -> Option<(u8, Stage)> {
    let towers = |i: u8| Some((i, Stage::Towers));
    let a = fold(v, NAVE_V);
    let (x, y) = (2 * (u - TOWER_U) + 1, 2 * (a - TOWER_A) + 1);
    let (ax, ay) = (x.abs(), y.abs());
    if w >= TOWER_TOP {
        return spire(x, y, w).map(|i| (i, Stage::Roofs));
    }
    let out = if w < 250 {
        16
    } else if w < 330 {
        8
    } else {
        0
    };
    let body = ax.max(ay) <= 47;
    let buttress = ax.max(ay) <= 47 + out && ax.min(ay) >= 33 && !(x > 0 && y < 0);
    if !body {
        return buttress.then_some((STONE, Stage::Towers));
    }
    if ax.max(ay) <= 31 {
        // The interior: the belfry's floor, the bell's beam and the bell.
        if (TOWER_TOP - 4..TOWER_TOP).contains(&w) {
            return towers(STONE);
        }
        if (336..340).contains(&w) && ay <= 3 {
            return towers(WOOD);
        }
        if (304..336).contains(&w) {
            let rb = 8 + (336 - w) * 12 / 32 + if w < 308 { 2 } else { 0 };
            let r2 = d2(x, y);
            let hollow = w < 328 && r2 < i64::from((rb - 4) * (rb - 4));
            return (r2 <= i64::from(rb * rb) && !hollow).then_some((GOLD, Stage::Fittings));
        }
        return None;
    }
    // The face toward the nave leaves the church's elevation under the vault's springing.
    let inner = ay >= ax && y < 0;
    if inner && w < SPRING {
        return None;
    }
    if (196..200).contains(&w) || (266..270).contains(&w) || (352..356).contains(&w) {
        return towers(TRIM);
    }
    let along = if ax >= ay { a - TOWER_A } else { u - TOWER_U };
    let belfry =
        pointed_arch(along + 10, w - 272, 6, 70) || pointed_arch(along - 10, w - 272, 6, 70);
    if belfry && !buttress {
        return Some((0, Stage::Towers));
    }
    if !inner && ax.max(ay) >= 44 && pointed_arch(along, w - 204, 8, 56) {
        return Some((0, Stage::Towers));
    }
    let near_inner_open = w < SPRING + 2 && y < 0 && ay >= ax - 4;
    if !inner && !near_inner_open && (104..194).contains(&w) && (35..=43).contains(&ax.max(ay)) {
        return towers(RUBBLE_CORE);
    }
    towers(STONE)
}

/// The spire's index at doubled offsets `(x, y)` from the tower's axis at height `w`: the
/// parapet and pinnacles at its foot, the openwork octagon, its crockets and the cross.
fn spire(x: i32, y: i32, w: i32) -> Option<u8> {
    let (ax, ay) = (x.abs(), y.abs());
    if ax <= 1 && ay <= 1 && (580..CROSS_TOP).contains(&w) {
        return Some(GOLD);
    }
    if (598..606).contains(&w) && ax <= 5 && ay <= 5 {
        return Some(GOLD);
    }
    if (612..616).contains(&w) && ((ax <= 9 && ay <= 1) || (ay <= 9 && ax <= 1)) {
        return Some(GOLD);
    }
    if w < TOWER_TOP + 8 && (41..=47).contains(&ax.max(ay)) {
        let along = if ax >= ay { y } else { x };
        return merlon(along / 2 + 100).then_some(TRIM);
    }
    let pr = 12 * (424 - w) / 64;
    if pr > 0 && oct(ax - 39, ay - 39) <= 1000 * i64::from(pr) {
        return Some(TRIM);
    }
    let rd = 40 * (SPIRE_TOP - w) / (SPIRE_TOP - TOWER_TOP);
    if rd <= 0 {
        return None;
    }
    let o = oct(x, y);
    let s = turn(x, y) * 32 / 4096;
    let edge = (s + 1).rem_euclid(4) >= 2;
    let band = (w - TOWER_TOP).rem_euclid(16);
    if o <= 1000 * i64::from(rd) {
        if o <= 1000 * i64::from(rd - 4) && rd >= 6 {
            return None;
        }
        let hole = !edge && (5..13).contains(&(w - TOWER_TOP).rem_euclid(20)) && rd >= 10;
        return (!hole).then_some(STONE);
    }
    (edge && band < 3 && rd >= 4 && o <= 1000 * i64::from(rd + 3)).then_some(TRIM)
}

/// The two west towers over the church's west bay, each side of the nave.
fn west_towers() -> Part {
    let reach = AISLE_OUT + WALL + 8;
    Part::staged(
        &[STONE, TRIM, WOOD, GOLD, RUBBLE_CORE],
        [WEST - 8, NAVE_V - reach, 100],
        [WEST + 56, NAVE_V + reach, CROSS_TOP],
        west_tower,
    )
}

/// A banner hung from a pole out of the parapet of the round tower at `(cu, cv)` (radius
/// `r`, terrace at `top`), facing `dir` (a unit step): a cloth 14 wide and `len` long, 2
/// thick, falling in vertical folds and a slow ripple, its field `field` and a cross of
/// `cross`, its foot cut in a swallowtail.
fn banner(c: [i32; 2], r: i32, top: i32, dir: [i32; 2], len: i32, hues: [u8; 2]) -> Part {
    let [cu, cv] = c;
    let [field, cross] = hues;
    let reach = r + 3;
    let ext = reach + 8;
    Part::new(
        Stage::Fittings,
        &[WOOD, field, cross],
        [cu - ext, cv - ext, top - len],
        [cu + ext + 1, cv + ext + 1, top + 5],
        move |u, v, w| {
            let (du, dv) = (u - cu, v - cv);
            let n = du * dir[0] + dv * dir[1];
            let s = dv * dir[0] - du * dir[1];
            if (reach - 3..reach + 5).contains(&n) && (-1..1).contains(&s) && w >= top + 3 {
                return Some(WOOD);
            }
            let t = top + 2 - w;
            if !(0..len).contains(&t) || !(-7..7).contains(&s) {
                return None;
            }
            let rip = if t < 2 {
                0
            } else {
                (s + 7) / 4 % 2 + i32::from((t / 6) % 3 == 1)
            };
            if !(reach + 2 + rip..reach + 4 + rip).contains(&n) {
                return None;
            }
            if t >= len - 10 && (2 * s + 1).abs() <= t - (len - 10) {
                return None;
            }
            let on_cross = (-2..2).contains(&s) || (12..16).contains(&t);
            Some(if on_cross { cross } else { field })
        },
    )
}

/// The banners: red with a white cross on the outer wall's towers that face out (the gate's
/// pair, and the middle of each other side), white with a red cross on the inner wall's.
fn banners() -> Vec<Part> {
    let c = OUTER[0] + OUTER_T / 2;
    let e = OUTER[1] - OUTER_T / 2;
    let i = INNER[0] + INNER_T / 2;
    let j = INNER[1] - INNER_T / 2;
    let red = [CLOTH_RED, CLOTH_WHITE];
    let white = [CLOTH_WHITE, CLOTH_RED];
    vec![
        banner([c, GATE_V - 50], 30, 130, [-1, 0], 56, red),
        banner([c, GATE_V + 50], 30, 130, [-1, 0], 56, red),
        banner([300, c], 30, 130, [0, -1], 56, red),
        banner([300, e], 30, 130, [0, 1], 56, red),
        banner([e, 300], 30, 130, [1, 0], 56, red),
        banner([i, GATE_V - 50], 26, 180, [-1, 0], 64, white),
        banner([i, GATE_V + 50], 26, 180, [-1, 0], 64, white),
        banner([300, i], 36, 190, [0, -1], 64, white),
        banner([300, j], 36, 190, [0, 1], 64, white),
    ]
}

/// The striped voussoirs of a gate's arch through the wall whose faces run `u` in `face`: a
/// ring 6 voxels deep round the 30-wide pointed arch, alternating basalt and pale limestone
/// every 1/48 of a turn about the springing line's centre.
fn voussoirs(face: [i32; 2]) -> Part {
    Part::new(
        Stage::Walls,
        &[BASALT, LIMESTONE_PALE],
        [face[0], GATE_V - 21, 0],
        [face[1], GATE_V + 21, 61],
        |_, v, w| {
            let d = v - GATE_V;
            let ring = pointed_arch(d, w, 21, 60) && !pointed_arch(d, w, 15, 50);
            if !ring || w < 24 {
                return None;
            }
            let k = turn(2 * d + 1, 2 * (w - 24) + 1) * 48 / 4096;
            Some(if k % 2 == 0 { BASALT } else { LIMESTONE_PALE })
        },
    )
}

/// The processional way's half width, centred on the gates' axis.
const WAY: i32 = 30;

/// The wards' ground, the top course of the fill inside the outer wall's inner faces (`w`
/// -1; the gate's passage keeps the fill's stone): packed earth, and the processional way
/// from the outer gate to the church's portal, slabs of pale limestone and limestone in
/// staggered rows between kerbs of basalt; inside the inner wall the whole ward is paved.
fn ground() -> Part {
    let lo = OUTER[0] + OUTER_T;
    let hi = OUTER[1] - OUTER_T;
    Part::new(
        Stage::Plinth,
        &[EARTH, BASALT, LIMESTONE, LIMESTONE_PALE, LIMESTONE_OCHRE],
        [lo, lo, -1],
        [hi, hi, 0],
        move |u, v, _| {
            let way = (GATE_V - WAY..GATE_V + WAY).contains(&v) && u < WEST;
            let inner = (INNER[0]..INNER[1]).contains(&u) && (INNER[0]..INNER[1]).contains(&v);
            if !way && !inner {
                let speck = hash3(u, v, 1) % 16;
                return Some(if speck == 0 { LIMESTONE_OCHRE } else { EARTH });
            }
            if way && (v - (GATE_V - WAY) < 2 || GATE_V + WAY - v <= 2) {
                return Some(BASALT);
            }
            let row = u.div_euclid(8);
            let slab = (v + 5 * row.rem_euclid(2)).div_euclid(10);
            Some(if hash3(row, slab, 2).is_multiple_of(3) {
                LIMESTONE
            } else {
                LIMESTONE_PALE
            })
        },
    )
}

/// A cypress at `(cu, cv)`: a trunk 2 x 2 to 1 m, then a narrow flame of foliage widest at a
/// third of its height (radius 5) and tapering to a point at its top, 9 to 12 m by its
/// column's hash, its edge broken by a hash per voxel.
fn cypress(cu: i32, cv: i32) -> Part {
    let top = 90 + (hash3(cu, cv, 3) % 30) as i32;
    let widest = top / 3;
    Part::new(
        Stage::Fittings,
        &[PALM_BARK, CYPRESS],
        [cu - 7, cv - 7, 0],
        [cu + 7, cv + 7, top],
        move |u, v, w| {
            let (x, y) = (2 * (u - cu) + 1, 2 * (v - cv) + 1);
            if w < 10 {
                return (x.abs() <= 1 && y.abs() <= 1).then_some(PALM_BARK);
            }
            // The radius in tenths of a voxel.
            let r = if w < widest {
                12 + (w - 10) * 38 / (widest - 10)
            } else {
                10 + (top - w) * 40 / (top - widest)
            };
            let within = |x: i32, y: i32, r: i32| d2(10 * x, 10 * y) <= i64::from(2 * r).pow(2);
            if within(x, y, r) {
                return Some(CYPRESS);
            }
            // A tuft one voxel out where the voxel inward along the larger axis is foliage.
            let (ix, iy) = if x.abs() >= y.abs() {
                (x - 2 * x.signum(), y)
            } else {
                (x, y - 2 * y.signum())
            };
            let tuft =
                hash3(u, v, w).is_multiple_of(3) && within(ix, iy, r) && within(x, y, r + 10);
            tuft.then_some(CYPRESS)
        },
    )
}

/// The cypresses: a row each side of the processional way in the outer ward.
fn cypresses() -> Vec<Part> {
    (0..6)
        .flat_map(|k| {
            let u = -116 + 28 * k;
            [cypress(u, GATE_V - WAY - 10), cypress(u, GATE_V + WAY + 10)]
        })
        .collect()
}

/// A curtain of bougainvillea hanging down a wall's face from `top`: per column (`along`) a
/// length by the hash of its clump (16 columns) and its own, voxels thinning toward the foot;
/// flowers in patches among the leaves. `out` is the voxel's depth off the face (0 touching
/// it, 1 the outer layer, which hangs only where the inner one does). Over an open face
/// (`backed` false) the inner layer hangs unbroken from the top, so each strand is held.
fn vine(along: i32, out: i32, w: i32, top: i32, backed: bool) -> Option<u8> {
    let clump = along.div_euclid(16);
    let len = 12 + (hash3(clump, 0, 4) % 60) as i32 + (hash3(along, 0, 5) % 10) as i32;
    let t = top - w;
    if !(0..len).contains(&t) {
        return None;
    }
    let dense = if 3 * t < 2 * len { 7 } else { 4 };
    let here = |o: i32| hash3(along, w, 6 + o) % 8 < dense;
    if (backed && !here(0)) || (out == 1 && !here(1)) {
        return None;
    }
    let flower = !hash3(along.div_euclid(3), w.div_euclid(3), 8).is_multiple_of(3);
    Some(if flower { BLOOM } else { PALM_FROND })
}

/// The bougainvillea: down the inner wall's west face either side of the inner gate's towers
/// (from its wall walk), and over the front of the loggia's roof.
fn bougainvillea() -> Vec<Part> {
    let face = INNER[0];
    let top = 149;
    let spans = [(110, 222), (378, 490)];
    let mut p: Vec<Part> = spans
        .iter()
        .map(|&(v0, v1)| {
            Part::new(
                Stage::Fittings,
                &[BLOOM, PALM_FROND],
                [face - 2, v0, 0],
                [face, v1, top + 1],
                move |u, v, w| vine(v, face - 1 - u, w, top, true),
            )
        })
        .collect();
    // The loggia's roof slab's front face, `v` -26, from `w` 55 down over its arches.
    p.push(Part::new(
        Stage::Fittings,
        &[BLOOM, PALM_FROND],
        [164, -26, 30],
        [436, -24, 56],
        |u, v, w| vine(u, v + 26, w, 55, false),
    ));
    p
}

/// The garden on the loggia's roof terrace: a bed of earth 2 deep along it, `v` -48..-32, with
/// shrubs of leaves and flowers 2 to 9 voxels tall by each 3 x 3 clump's hash.
fn roof_garden() -> Part {
    Part::new(
        Stage::Fittings,
        &[EARTH, PALM_FROND, BLOOM],
        [168, -48, 56],
        [432, -32, 67],
        |u, v, w| {
            if w < 58 {
                return Some(EARTH);
            }
            let h = 2 + (hash3(u.div_euclid(3), v.div_euclid(3), 9) % 8) as i32;
            if w - 58 >= h {
                return None;
            }
            let flower = hash3(u.div_euclid(2), v.div_euclid(2), w).is_multiple_of(4);
            Some(if flower { BLOOM } else { PALM_FROND })
        },
    )
}

/// The torches that lead the eye up the ramp at dusk: one on the parapet every 36 voxels of
/// the run, a 2 x 2 x 3 flame standing on the parapet's top.
fn ramp_torches() -> Part {
    Part::new(
        Stage::Fittings,
        &[TORCH],
        [-300, 80, -60],
        [-160, 320, 12],
        |u, v, w| {
            let (s, edge) = ramp_at(u, v)?;
            let top = ramp_top(s) + 8;
            (edge && (10..12).contains(&s.rem_euclid(36)) && (top + 1..top + 4).contains(&w))
                .then_some(TORCH)
        },
    )
}

/// Standing iron braziers between the cypresses each side of the processional way: a 2 x 2
/// iron post to 1.3 m topped by a 4 x 4 x 2 hollow iron brazier bowl (`w` 13..15); live
/// volumetric fire plumes sit in the open bowl (`brazier_anchors`, Plan 0181 Phase 2) in place
/// of static torch voxel placeholders.
fn way_lanterns() -> Vec<Part> {
    let mut p = Vec::new();
    for k in 0..5 {
        let u = -102 + 28 * k;
        for v in [GATE_V - WAY - 4, GATE_V + WAY + 2] {
            p.push(Part::fill(
                Stage::Fittings,
                [u, v, 0],
                [u + 2, v + 2, 13],
                IRON,
            ));
            p.push(Part::new(
                Stage::Fittings,
                &[IRON],
                [u - 1, v - 1, 13],
                [u + 3, v + 3, 15],
                move |pu, pv, pw| {
                    let rim = pu == u - 1 || pu == u + 2 || pv == v - 1 || pv == v + 2;
                    (pw == 13 || rim).then_some(IRON)
                },
            ));
        }
    }
    p
}

/// Kind of volumetric thermal anchor placed in a castle fortress (integer only, Plan 0181).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrazierKind {
    /// Standing iron brazier flanking the crusader courtyard processional way.
    CourtyardBrazier,
    /// Wall-mounted gate torch flanking an entrance arch.
    GateTorch,
}

/// Pure-integer castle-local anchor for a live volumetric fire emitter (Plan 0181 Phase 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrazierAnchor {
    pub local: [i32; 3],
    pub kind: BrazierKind,
    pub seed: u32,
}

/// Castle-local integer voxel anchors for live volumetric fire plumes in `fortress`
/// (Plan 0181 Phase 2): the 10 processional-way iron braziers and 4 gate torches on
/// [`crate::Fortress::Crusader`], or the 2 hall gate torches on [`crate::Fortress::Hall`].
pub fn brazier_anchors(fortress: crate::Fortress) -> Vec<BrazierAnchor> {
    let mut anchors = Vec::new();
    match fortress {
        crate::Fortress::Crusader => {
            let mut seed = 101u32;
            for k in 0..5 {
                let u = -102 + 28 * k;
                for v in [GATE_V - WAY - 4, GATE_V + WAY + 2] {
                    anchors.push(BrazierAnchor {
                        local: [u + 1, v + 1, 15],
                        kind: BrazierKind::CourtyardBrazier,
                        seed,
                    });
                    seed += 1;
                }
            }
            for v in [GATE_V - 17, GATE_V + 15] {
                anchors.push(BrazierAnchor {
                    local: [OUTER[0] - 1, v + 1, 43],
                    kind: BrazierKind::GateTorch,
                    seed,
                });
                seed += 1;
                anchors.push(BrazierAnchor {
                    local: [INNER[0] - 1, v + 1, 43],
                    kind: BrazierKind::GateTorch,
                    seed,
                });
                seed += 1;
            }
        }
        crate::Fortress::Hall => {
            for (idx, v) in crate::GATE_TORCH_V.into_iter().enumerate() {
                anchors.push(BrazierAnchor {
                    local: [44, v + 1, 43],
                    kind: BrazierKind::GateTorch,
                    seed: 201 + idx as u32,
                });
            }
        }
    }
    anchors
}

/// Torches inside the great hall (`u` 160..440, `v` -120..-50, its walls 6 thick), on its
/// north and south walls between the windows, so at dusk the mashrabiya glow from within.
fn hall_torches() -> Vec<Part> {
    (0..7)
        .flat_map(|k| {
            let u = 160 + 30 + 40 * k;
            [
                crate::parts::torch([u, -114, 26]),
                crate::parts::torch([u, -58, 26]),
            ]
        })
        .collect()
}

/// The great hall's domes: four on its flat roof (`w` 76 over a roof 2 thick at 74), each a
/// drum of radius 14 and 8 tall pierced by eight small arched windows, a whitewashed
/// hemisphere 2 thick over it, and a gilded finial.
fn hall_domes() -> Vec<Part> {
    const BASE: i32 = 76;
    const DRUM: i32 = 84;
    const R: i32 = 14;
    [205, 265, 335, 395]
        .into_iter()
        .map(|cu| {
            let cv = -85;
            Part::new(
                Stage::Roofs,
                &[LIMESTONE, LIMESTONE_PALE, LIMESTONE_OCHRE, BASALT, GOLD],
                [cu - R, cv - R, BASE],
                [cu + R, cv + R, DRUM + R + 8],
                move |u, v, w| {
                    let (x, y) = (2 * (u - cu) + 1, 2 * (v - cv) + 1);
                    let r2 = d2(x, y);
                    if x.abs() <= 1 && y.abs() <= 1 && w >= DRUM + R - 2 {
                        return Some(GOLD);
                    }
                    if w < DRUM {
                        let shell =
                            r2 < i64::from(4 * R * R) && r2 >= i64::from(4 * (R - 2) * (R - 2));
                        let window = (2..7).contains(&(w - BASE))
                            && (turn(x, y) * 16 / 4096) % 2 == 0
                            && x.abs().min(y.abs()) <= 3;
                        return (shell && !window).then(|| crate::fortress::ablaq(u, v, w));
                    }
                    // The hemisphere: radius R over the drum, 2 thick.
                    let h = 2 * (w - DRUM) + 1;
                    let d = r2 + i64::from(h * h);
                    let (o, i) = (i64::from(4 * R * R), i64::from(4 * (R - 2) * (R - 2)));
                    (d < o && d >= i).then_some(LIMESTONE_PALE)
                },
            )
        })
        .collect()
}

/// The dressing's parts that stand before the fortress's (the ground, under everything).
pub(crate) fn ground_parts() -> Vec<Part> {
    vec![ground()]
}

/// The dressing's parts after the fortress's: the west towers, the voussoirs of both gates,
/// the banners, the cypresses, the bougainvillea and the roof garden.
pub(crate) fn dressing_parts() -> Vec<Part> {
    let mut p = vec![west_towers()];
    p.push(voussoirs([OUTER[0], OUTER[0] + OUTER_T]));
    p.push(voussoirs([INNER[0], INNER[0] + INNER_T]));
    p.extend(banners());
    p.extend(cypresses());
    p.extend(bougainvillea());
    p.push(roof_garden());
    p.push(ramp_torches());
    p.extend(way_lanterns());
    p.extend(hall_torches());
    p.extend(hall_domes());
    p
}
