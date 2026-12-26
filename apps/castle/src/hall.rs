//! The cave's fortress, the hall's list beside the church: the curtain walls, the corner
//! towers, the gatehouse, the stair house and the dungeon under the ward.

use crate::parts::{Part, Stage, d2, merlon, pointed_arch, ring_merlon, sector16, torch};
use crate::{EXPLICIT_AIR, IRON, RUBBLE_CORE, SLATE, STONE, TRIM, WOOD};

/// One straight 20-voxel-thick curtain run: 2-voxel dressed ashlar faces over a mortar-bound
/// rubble core with embedded interior timber lacing beams (Plan 0194).
fn curtain_run(lo: [i32; 3], hi: [i32; 3], west_gate: bool) -> Part {
    Part::new(
        Stage::Walls,
        &[STONE, RUBBLE_CORE, WOOD],
        lo,
        hi,
        move |u, v, w| {
            let deep = (lo[0] + 2..hi[0] - 2).contains(&u)
                && (lo[1] + 2..hi[1] - 2).contains(&v)
                && (lo[2] + 2..hi[2] - 2).contains(&w);
            let near_gate = west_gate && (276..324).contains(&v) && w < 64;
            if deep && !near_gate {
                let deep3 =
                    (lo[0] + 3..hi[0] - 3).contains(&u) && (lo[1] + 3..hi[1] - 3).contains(&v);
                if deep3 && (58..60).contains(&w) && ((u + v).rem_euclid(16) < 2) {
                    return Some(WOOD);
                }
                return Some(RUBBLE_CORE);
            }
            Some(STONE)
        },
    )
}

/// The four curtain walls: outer faces 60 in from the box on every side, 20 thick, 12 m tall,
/// merlons on their outer 4 voxels with a wall walk behind them.
pub(crate) fn curtain_walls() -> Vec<Part> {
    let merlons = |lo: [i32; 3], hi: [i32; 3], along_u: bool| {
        Part::new(Stage::Walls, &[TRIM], lo, hi, move |u, v, _| {
            merlon(if along_u { u } else { v } - 60).then_some(TRIM)
        })
    };
    vec![
        curtain_run([60, 60, 0], [80, 540, 120], true),
        curtain_run([520, 60, 0], [540, 540, 120], false),
        curtain_run([60, 60, 0], [540, 80, 120], false),
        curtain_run([60, 520, 0], [540, 540, 120], false),
        merlons([60, 60, 120], [64, 540, 128], false),
        merlons([536, 60, 120], [540, 540, 128], false),
        merlons([60, 60, 120], [540, 64, 128], true),
        merlons([60, 536, 120], [540, 540, 128], true),
    ]
}

/// A corner tower centred at `(cu, cv)`: radius 50, walls 15 thick, 20 m tall, four arrow
/// slits at two heights, a doorway toward the courtyard (`toward` is the courtyard's
/// direction on each axis), a trim cornice and a conical slate roof to `w = 280`.
pub(crate) fn corner_tower(cu: i32, cv: i32, toward: [i32; 2]) -> Vec<Part> {
    const R: i32 = 50;
    const INNER: i32 = 35;
    const TOP: i32 = 200;
    const ROOF_R: i32 = 56;
    const ROOF_TOP: i32 = 280;
    let lo = [cu - ROOF_R, cv - ROOF_R, 0];
    let hi = [cu + ROOF_R + 1, cv + ROOF_R + 1, ROOF_TOP];
    vec![
        Part::new(
            Stage::Towers,
            &[STONE, RUBBLE_CORE],
            [cu - R, cv - R, 0],
            [cu + R, cv + R, TOP],
            move |u, v, w| {
                let (du, dv) = (u - cu, v - cv);
                let r2 = d2(du, dv);
                if r2 >= i64::from(R * R) {
                    return None;
                }
                if r2 < i64::from(INNER * INNER) {
                    return Some(0);
                }
                let slit = (60..80).contains(&w) || (130..150).contains(&w);
                if slit && (du.abs() <= 1 || dv.abs() <= 1) {
                    return Some(0);
                }
                // The doorway: on the courtyard's diagonal, 12 wide and 3 m tall.
                let (a, b) = (du * toward[0], dv * toward[1]);
                if a > 0 && b > 0 && (a - b).abs() < 9 && w < 30 {
                    return Some(0);
                }
                let near_slit = ((58..82).contains(&w) || (128..152).contains(&w))
                    && (du.abs() <= 3 || dv.abs() <= 3);
                let near_door = a > 0 && b > 0 && (a - b).abs() < 12 && w < 33;
                if (2..TOP - 2).contains(&w)
                    && r2 >= i64::from((INNER + 2) * (INNER + 2))
                    && r2 < i64::from((R - 2) * (R - 2))
                    && !near_slit
                    && !near_door
                {
                    return Some(RUBBLE_CORE);
                }
                Some(STONE)
            },
        ),
        Part::new(
            Stage::Towers,
            &[TRIM],
            lo,
            [hi[0], hi[1], TOP],
            move |u, v, w| {
                let r2 = d2(u - cu, v - cv);
                (w >= TOP - 4 && r2 >= i64::from(R * R) && r2 < 53 * 53).then_some(TRIM)
            },
        ),
        Part::new(
            Stage::Roofs,
            &[SLATE],
            [lo[0], lo[1], TOP],
            hi,
            move |u, v, w| {
                let r = ROOF_R * (ROOF_TOP - w) / (ROOF_TOP - TOP);
                let r2 = d2(u - cu, v - cv);
                let inner = (r - 4).max(0);
                (r2 <= i64::from(r * r) && (r < 4 || r2 >= i64::from(inner * inner)))
                    .then_some(SLATE)
            },
        ),
    ]
}

/// The gatehouse on the `u = 60` face at `v = 300`: a block over the passage, two flanking
/// towers of radius 35 and 16 m centred 60 to each side, merlons on both, a pointed arch 40
/// wide and 60 tall through the block and the wall, an iron portcullis half raised, and a
/// torch on each side of the arch.
pub(crate) fn gatehouse() -> Vec<Part> {
    const CV: i32 = 300;
    let mut parts = vec![
        Part::new(
            Stage::Towers,
            &[STONE, RUBBLE_CORE],
            [45, 260, 0],
            [95, 340, 150],
            |u, v, w| {
                let deep =
                    (47..93).contains(&u) && (262..338).contains(&v) && (2..148).contains(&w);
                let near_arch = (277..323).contains(&v) && w < 63;
                Some(if deep && !near_arch {
                    RUBBLE_CORE
                } else {
                    STONE
                })
            },
        ),
        Part::new(
            Stage::Towers,
            &[TRIM],
            [45, 260, 150],
            [95, 340, 158],
            |u, v, _| {
                let rim = !(49..91).contains(&u) || !(264..336).contains(&v);
                (rim && merlon(u + v)).then_some(TRIM)
            },
        ),
    ];
    for cv in [CV - 60, CV + 60] {
        let cu = 60;
        parts.push(Part::new(
            Stage::Towers,
            &[STONE, TRIM, RUBBLE_CORE],
            [cu - 35, cv - 35, 0],
            [cu + 35, cv + 35, 168],
            move |u, v, w| {
                let (du, dv) = (u - cu, v - cv);
                let r2 = d2(du, dv);
                if r2 >= 35 * 35 {
                    return None;
                }
                if w >= 160 {
                    return (r2 >= 30 * 30 && ring_merlon(du, dv)).then_some(TRIM);
                }
                if (80..100).contains(&w) && dv.abs() <= 1 && du < 0 {
                    return Some(0);
                }
                let near_slit = (78..102).contains(&w) && dv.abs() <= 3 && du < 2;
                let near_arch = (277..323).contains(&v) && w < 63;
                if (2..158).contains(&w) && r2 < 33 * 33 && !near_slit && !near_arch {
                    return Some(RUBBLE_CORE);
                }
                Some(STONE)
            },
        ));
    }
    // The passage through the block and the wall.
    parts.push(Part::new(
        Stage::Walls,
        &[],
        [40, 280, 0],
        [100, 320, 60],
        |_, v, w| pointed_arch(v - CV, w, 20, 60).then_some(0),
    ));
    // The portcullis: 2-voxel iron bars on a 6-voxel grid, raised to half the arch.
    parts.push(Part::new(
        Stage::Fittings,
        &[IRON],
        [47, 280, 30],
        [49, 320, 60],
        |_, v, w| {
            let bar = (v - 280).rem_euclid(6) < 2 || w.rem_euclid(8) < 2;
            (pointed_arch(v - CV, w, 20, 60) && bar).then_some(IRON)
        },
    ));
    for v in GATE_TORCH_V {
        parts.push(torch([43, v, 40]));
    }
    parts
}

/// The `v` of each gate torch's lower corner; the torches stand at `u` 43..45, `w` 40..43,
/// against the gatehouse's face.
pub const GATE_TORCH_V: [i32; 2] = [275, 323];

/// The spiral stair's axis.
pub const STAIR: [i32; 2] = [200, 450];
/// The dungeon's floor: 4 voxels above the dungeon tiles' bottom, so the lining fits under it.
pub const FLOOR: i32 = -96;
/// The cells' lower `u` corners; each cell is 30 x 30 x 30, one on each side of the corridor.
pub const CELLS: [i32; 4] = [245, 280, 405, 440];
/// The `v` of the bars in front of the cells south and north of the corridor.
pub const BARS_V: [i32; 2] = [437, 462];

/// Inside a barrel-vaulted passage 20 wide and 30 tall at `d` across it (`-10..10`) and `w`:
/// walls to 2 m, then a half circle of radius 10.
fn barrel(d: i32, w: i32) -> bool {
    w < FLOOR + 20 || d2(2 * d + 1, 2 * (w - FLOOR - 20) + 1) < 400
}

/// The crypt's groin vault over its 30-voxel bays: the higher of two parabolas across `u` and
/// across `v` from the springing line at about `w = -66` to the apex at `w = -46`.
fn crypt_h(u: i32, v: i32) -> i32 {
    let h = |c: i32| {
        let x = 2 * c.rem_euclid(30) - 29;
        -46 - 20 * x * x / 900
    };
    h(u - 300).max(h(v - 240))
}

/// The dungeon, all below the floor: a 4-voxel stone lining around every room, then the rooms'
/// air, then what stands in them. The stair shaft of radius 25 under the stair house; 48
/// steps, a 2-voxel rise per sixteenth of a turn, three turns around an open well of radius 6;
/// the barrel-vaulted corridor from the stair's foot along `u` and a cross corridor along `v`
/// to the crypt; eight barred cells; the crypt, `u` 300..420 and `v` 240..360, 5 m tall, its
/// groin vault on nine pillars; and a torch every 80 voxels.
pub(crate) fn dungeon() -> Vec<Part> {
    const TOP: i32 = FLOOR + 30;
    const L: i32 = 4;
    let [su, sv] = STAIR;
    let mut p = vec![
        Part::new(
            Stage::Walls,
            &[STONE],
            [su - 29, sv - 29, FLOOR - L],
            [su + 29, sv + 29, 0],
            move |u, v, _| (d2(u - su, v - sv) < 29 * 29).then_some(STONE),
        ),
        Part::fill(
            Stage::Walls,
            [200 - L, 440 - L, FLOOR - L],
            [520 + L, 460 + L, TOP + L],
            STONE,
        ),
        Part::fill(
            Stage::Walls,
            [350 - L, 350 - L, FLOOR - L],
            [370 + L, 540 + L, TOP + L],
            STONE,
        ),
        Part::fill(
            Stage::Walls,
            [300 - L, 240 - L, FLOOR - L],
            [420 + L, 360 + L, -46 + L],
            STONE,
        ),
    ];
    for u0 in CELLS {
        for v0 in [410, 460] {
            p.push(Part::fill(
                Stage::Walls,
                [u0 - L, v0 - L, FLOOR - L],
                [u0 + 30 + L, v0 + 30 + L, TOP + L],
                STONE,
            ));
        }
    }
    p.push(Part::new(
        Stage::Walls,
        &[EXPLICIT_AIR],
        [su - 25, sv - 25, FLOOR],
        [su + 25, sv + 25, 0],
        move |u, v, _| (d2(u - su, v - sv) < 25 * 25).then_some(EXPLICIT_AIR),
    ));
    p.push(Part::new(
        Stage::Walls,
        &[EXPLICIT_AIR],
        [200, 440, FLOOR],
        [520, 460, TOP],
        |_, v, w| barrel(v - 450, w).then_some(EXPLICIT_AIR),
    ));
    p.push(Part::new(
        Stage::Walls,
        &[EXPLICIT_AIR],
        [350, 350, FLOOR],
        [370, 540, TOP],
        |u, _, w| barrel(u - 360, w).then_some(EXPLICIT_AIR),
    ));
    for u0 in CELLS {
        for v0 in [410, 460] {
            p.push(Part::fill(
                Stage::Walls,
                [u0, v0, FLOOR],
                [u0 + 30, v0 + 30, TOP],
                EXPLICIT_AIR,
            ));
        }
    }
    p.push(Part::new(
        Stage::Walls,
        &[EXPLICIT_AIR],
        [300, 240, FLOOR],
        [420, 360, -46],
        |u, v, w| (w < crypt_h(u, v)).then_some(EXPLICIT_AIR),
    ));
    // The steps: step k (0 to 47) fills its sixteenth of a turn from radius 6 to 25, 6 deep
    // under its tread at w = -2 k.
    p.push(Part::new(
        Stage::Walls,
        &[STONE],
        [su - 25, sv - 25, FLOOR - L],
        [su + 25, sv + 25, 0],
        move |u, v, w| {
            let (du, dv) = (u - su, v - sv);
            let r2 = d2(du, dv);
            if !(36..625).contains(&r2) {
                return None;
            }
            let s = sector16(du, dv);
            (s..48)
                .step_by(16)
                .any(|k| (-2 * k - 6..-2 * k).contains(&w))
                .then_some(STONE)
        },
    ));
    for pu in [330, 360, 390] {
        for pv in [270, 300, 330] {
            p.push(Part::new(
                Stage::Walls,
                &[TRIM, STONE],
                [pu - 8, pv - 8, FLOOR],
                [pu + 8, pv + 8, -46],
                move |u, v, w| {
                    let r2 = d2(u - pu, v - pv);
                    if (-70..-66).contains(&w) && r2 < 64 {
                        Some(TRIM)
                    } else {
                        (r2 < 36).then_some(STONE)
                    }
                },
            ));
        }
    }
    // Bars 1 voxel thick at a 3-voxel pitch and two cross bars, a 6-voxel door gap in each.
    for u0 in CELLS {
        for v in BARS_V {
            p.push(Part::new(
                Stage::Fittings,
                &[IRON],
                [u0, v, FLOOR],
                [u0 + 30, v + 1, TOP],
                move |u, _, w| {
                    let x = u - u0;
                    if (12..18).contains(&x) {
                        return None;
                    }
                    (x % 3 == 1 || w == FLOOR + 16 || w == FLOOR + 26).then_some(IRON)
                },
            ));
        }
    }
    for u in [240, 320, 400, 480] {
        p.push(torch([u - 1, 440, FLOOR + 16]));
    }
    p.push(torch([350, 500, FLOOR + 16]));
    for lo in [
        [300, 299, FLOOR + 16],
        [418, 299, FLOOR + 16],
        [359, 240, FLOOR + 16],
    ] {
        p.push(torch(lo));
    }
    p
}

/// The stair house over the shaft: a round wall of radius 31 and 4 m, 6 thick, a doorway
/// facing the gate, and a conical slate roof to 64 voxels.
pub(crate) fn stair_house() -> Vec<Part> {
    let [su, sv] = STAIR;
    vec![Part::new(
        Stage::Towers,
        &[STONE, SLATE, RUBBLE_CORE],
        [su - 34, sv - 34, 0],
        [su + 35, sv + 35, 64],
        move |u, v, w| {
            let (du, dv) = (u - su, v - sv);
            let r2 = d2(du, dv);
            if w >= 40 {
                let r = 34 * (64 - w) / 24;
                let inner = (r - 3).max(0);
                return (r2 <= i64::from(r * r) && (r < 3 || r2 >= i64::from(inner * inner)))
                    .then_some(SLATE);
            }
            if r2 >= 31 * 31 {
                return None;
            }
            if r2 < 25 * 25 || (du < 0 && dv.abs() < 7 && w < 25) {
                return Some(0);
            }
            let near_door = du < 2 && dv.abs() < 10 && w < 28;
            if (2..38).contains(&w) && (27 * 27..29 * 29).contains(&r2) && !near_door {
                return Some(RUBBLE_CORE);
            }
            Some(STONE)
        },
    )]
}
