//! The column map's horizon on the CPU: `key_horizon.wgsl`'s walk (`column_horizon_tan`), its far
//! steps' span walk (`span_tan`, Plan 0033 Phase 6) and `pair.wgsl`'s graded sky visibility over
//! it (`horizon_sky`, ADR-0103), as pure functions of a column height or box lookup, with the
//! shaders' constants (`layout_tests` checks the values match). Compiled for the tests alone,
//! which read the form on hand-built maps.

use crate::gpu_world::COLUMN_CELL;

/// How far the horizon lifts a hit along its face normal, in voxels: past the column map's
/// cell, so the point is not read in the wall's own cell.
pub(crate) const SEED_LIFT: f32 = COLUMN_CELL as f32 + 0.5;
/// The coarse march's distances: this many, geometric from [`COLUMN_KEY_D0`] to
/// [`COLUMN_KEY_D1`] voxels.
pub(crate) const COLUMN_KEY_STEPS: u32 = 12;
pub(crate) const COLUMN_KEY_D0: f32 = 4.0;
pub(crate) const COLUMN_KEY_D1: f32 = 512.0;
/// The most cells the refinement walks inside one interval of the march.
pub(crate) const COLUMN_KEY_REFINE: u32 = 8;
/// The key light's march past [`COLUMN_KEY_D1`]: this many more distances of the series.
pub(crate) const COLUMN_KEY_FAR_STEPS: u32 = 7;
/// A far step's span is walked in boxes of its length over this, rounded down to a power of two.
pub(crate) const COLUMN_SPAN_PARTS: f32 = 4.0;
/// The most boxes a far step's span walk reads.
pub(crate) const COLUMN_SPAN_BOXES: u32 = 32;
/// The most boxes each level of a far step's descent reads.
pub(crate) const COLUMN_DESCENT_BOXES: u32 = 4;

/// A square of columns a top was read over: its lowest corner and edge in voxels, and its
/// height (a top plus 1; -1e9 for none; over 1e38 where no map holds it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ColumnBox {
    pub(super) lo: [i32; 2],
    pub(super) size: i32,
    pub(super) h: f32,
}

/// `ray_rect`: the parameters at which a horizontal ray from `q` along `u` enters and leaves the
/// rectangle `[lo, hi)`.
fn ray_rect(q: [f32; 2], u: [f32; 2], lo: [f32; 2], hi: [f32; 2]) -> [f32; 2] {
    let t = |k: usize, enter: bool| {
        if u[k].abs() <= 1.0e-6 {
            return if enter { -3.0e38 } else { 3.0e38 };
        }
        let plane = if (u[k] > 0.0) == enter { lo[k] } else { hi[k] };
        (plane - q[k]) / u[k]
    };
    [t(0, true).max(t(1, true)), t(0, false).min(t(1, false))]
}

fn box_span(q: [f32; 2], u: [f32; 2], b: ColumnBox) -> [f32; 2] {
    let lo = b.lo.map(|v| v as f32);
    ray_rect(q, u, lo, lo.map(|v| v + b.size as f32))
}

fn column_at(q: [f32; 2], u: [f32; 2], t: f32) -> [i32; 2] {
    [0, 1].map(|k| (q[k] + u[k] * (t + 0.01)).floor() as i32)
}

/// `span_size`: a far step's box edge for a span of `len` voxels.
pub(super) fn span_size(len: f32) -> i32 {
    let s = (len / COLUMN_SPAN_PARTS).max(COLUMN_CELL as f32) as u32;
    1 << (31 - s.leading_zeros())
}

/// `span_tan`: the tangent from `q` along `u` of the tallest box (the nearer of equal ones)
/// `boxes(x, size)` gives over parameters `[a, b]`, at the distance the ray enters the map cell
/// its descent ends in; with whether a point lay in no map (the levels part's end). -3e38 where
/// none was read.
pub(super) fn span_tan(
    boxes: &impl Fn([i32; 2], i32) -> ColumnBox,
    q: [f32; 3],
    u: [f32; 2],
    [a, b]: [f32; 2],
    len: f32,
) -> (f32, bool) {
    if a >= b {
        return (-3.0e38, false);
    }
    let q2 = [q[0], q[1]];
    let mut best: Option<ColumnBox> = None;
    let mut ended = false;
    let mut t = a;
    for _ in 0..COLUMN_SPAN_BOXES {
        if t >= b {
            break;
        }
        let bx = boxes(column_at(q2, u, t), span_size(len));
        if bx.h > 1.0e38 {
            ended = true;
            break;
        }
        if best.is_none_or(|x| bx.h > x.h) {
            best = Some(bx);
        }
        t = box_span(q2, u, bx)[1].max(t + 0.01);
    }
    let Some(mut bx) = best else {
        return (-3.0e38, ended);
    };
    for _ in 0..8 {
        let s = bx.size / 2;
        if s < COLUMN_CELL {
            break;
        }
        let r = box_span(q2, u, bx);
        let mut sub: Option<ColumnBox> = None;
        let mut t = r[0].max(0.0);
        for _ in 0..COLUMN_DESCENT_BOXES {
            if t >= r[1] {
                break;
            }
            let c = boxes(column_at(q2, u, t), s);
            if c.h < 1.0e38 && c.size < bx.size && sub.is_none_or(|x| c.h > x.h) {
                sub = Some(c);
            }
            t = box_span(q2, u, c)[1].max(t + 0.01);
        }
        match sub {
            Some(c) => bx = c,
            None => break,
        }
    }
    let entry = box_span(q2, u, bx)[0].max(0.5);
    ((bx.h - q[2]) / entry, ended)
}

/// `key_near_tan`'s far steps: [`span_tan`] over each span past [`COLUMN_KEY_D1`] clipped to
/// the footprint's parameters `foot` along the ray.
pub(super) fn far_steps_tan(
    boxes: &impl Fn([i32; 2], i32) -> ColumnBox,
    q: [f32; 3],
    u: [f32; 2],
    foot: [f32; 2],
) -> f32 {
    let ratio = (COLUMN_KEY_D1 / COLUMN_KEY_D0).powf(1.0 / (COLUMN_KEY_STEPS - 1) as f32);
    let mut tan_h = -3.0e38_f32;
    let mut d_prev = COLUMN_KEY_D1;
    for _ in 0..COLUMN_KEY_FAR_STEPS {
        let d = d_prev * ratio;
        if d_prev >= foot[1] {
            break;
        }
        let span = [d_prev.max(foot[0]), d.min(foot[1])];
        tan_h = tan_h.max(span_tan(boxes, q, u, span, d - d_prev).0);
        d_prev = d;
    }
    tan_h
}

/// The ray parameter at which a horizontal ray from `q` along unit `u` enters map cell `c`.
fn cell_entry(q: [f32; 2], u: [f32; 2], c: [i32; 2]) -> f32 {
    let t = |k: usize| {
        let lo = (c[k] * COLUMN_CELL) as f32;
        let near = if u[k] > 0.0 {
            lo
        } else {
            lo + COLUMN_CELL as f32
        };
        if u[k].abs() > 1.0e-6 {
            (near - q[k]) / u[k]
        } else {
            -3.0e38
        }
    };
    t(0).max(t(1))
}

/// The map cell holding horizontal point `x`.
fn cell_of(x: [f32; 2]) -> [i32; 2] {
    x.map(|v| (v / COLUMN_CELL as f32).floor() as i32)
}

/// `column_horizon_tan`: the largest `(height - q.z) / t` along `u` from `q`, over the coarse
/// march's cells then the refinement's; `height(c)` is the column's top plus 1, -1e9 for an
/// empty column, over 1e38 outside the window (the march's end). -3e38 where no cell was read.
pub(super) fn horizon_tan(height: &impl Fn([i32; 2]) -> f32, q: [f32; 3], u: [f32; 2]) -> f32 {
    let at = |d: f32| [q[0] + u[0] * d, q[1] + u[1] * d];
    let mut tan_h = -3.0e38_f32;
    let ratio = (COLUMN_KEY_D1 / COLUMN_KEY_D0).powf(1.0 / (COLUMN_KEY_STEPS - 1) as f32);
    let (mut d, mut d_prev, mut best) = (COLUMN_KEY_D0, COLUMN_CELL as f32, -3.0e38_f32);
    let mut seg = [0.0_f32, -1.0];
    for _ in 0..COLUMN_KEY_STEPS {
        let c = cell_of(at(d));
        let h = height(c);
        if h > 1.0e38 {
            break;
        }
        let t = cell_entry([q[0], q[1]], u, c).max(0.5);
        tan_h = tan_h.max((h - q[2]) / t);
        let score = (h - q[2]) / d_prev;
        if score > best {
            best = score;
            seg = [d_prev, d];
        }
        d_prev = d;
        d *= ratio;
    }
    if seg[1] > seg[0] {
        let mut c = cell_of(at(seg[0]));
        let s = u.map(|v| v.signum() as i32 * i32::from(v != 0.0));
        for _ in 0..COLUMN_KEY_REFINE {
            let t = cell_entry([q[0], q[1]], u, c);
            if t >= seg[1] {
                break;
            }
            let h = height(c);
            if h > 1.0e38 {
                break;
            }
            if t > 0.5 {
                tan_h = tan_h.max((h - q[2]) / t);
            }
            let far = [0, 1].map(|k| {
                (c[k] * COLUMN_CELL) as f32 + if u[k] > 0.0 { COLUMN_CELL as f32 } else { 0.0 }
            });
            let tx = [0, 1].map(|k| {
                if u[k].abs() > 1.0e-6 {
                    (far[k] - q[k]) / u[k]
                } else {
                    3.0e38
                }
            });
            if tx[0] <= tx[1] {
                c[0] += s[0];
            } else {
                c[1] += s[1];
            }
        }
    }
    tan_h
}

/// One azimuth's term of the graded horizon for a vertical face: its sector's weight `w` (the
/// integral of `max(0, cos)` of the azimuth from the normal over the sector) times the
/// cosine-weighted share above elevation `t`, `pi / 4 - t / 2 - sin(2 t) / 4`, over `pi`.
pub(super) fn vertical_term(w: f32, t: f32) -> f32 {
    use std::f32::consts::PI;
    w * (0.25 * PI - 0.5 * t - 0.25 * (2.0 * t).sin()) / PI
}

/// The sector weight of azimuth `phi` for a face whose normal's azimuth is `phi_n`, sectors of
/// width `2 pi / n`.
pub(super) fn sector_weight(phi: f32, phi_n: f32, n: u32) -> f32 {
    use std::f32::consts::PI;
    let half = PI / n as f32;
    let d = phi - phi_n - 2.0 * PI * ((phi - phi_n) / (2.0 * PI)).round();
    (d + half).clamp(-0.5 * PI, 0.5 * PI).sin() - (d - half).clamp(-0.5 * PI, 0.5 * PI).sin()
}

/// `horizon_sky`: the cosine-weighted share about face normal `nf` (axis-aligned) of the
/// directions above the horizontal and the column map's horizon, over `n` azimuths, from hit `p`
/// lifted [`SEED_LIFT`] along `nf`. Gives the visibility and each azimuth's elevation (0 for an
/// azimuth not walked).
pub(super) fn horizon_sky(
    height: &impl Fn([i32; 2]) -> f32,
    p: [f32; 3],
    nf: [f32; 3],
    n: u32,
) -> (f32, Vec<f32>) {
    use std::f32::consts::PI;
    let mut ts = vec![0.0; n as usize];
    if nf[2] < -0.5 {
        return (0.0, ts);
    }
    let q = [0, 1, 2].map(|k| p[k] + nf[k] * SEED_LIFT);
    let own = height(cell_of([q[0], q[1]]));
    if own < 1.0e38 && own > q[2] {
        return (0.0, ts);
    }
    let up = nf[2] > 0.5;
    let phi_n = nf[1].atan2(nf[0]);
    let mut sum = 0.0;
    for (k, tk) in ts.iter_mut().enumerate() {
        let phi = 2.0 * PI * k as f32 / n as f32;
        let w = if up {
            2.0 * PI / n as f32
        } else {
            sector_weight(phi, phi_n, n)
        };
        if !up && w <= 1.0e-6 {
            continue;
        }
        let t = horizon_tan(height, q, [phi.cos(), phi.sin()])
            .atan()
            .max(0.0);
        *tk = t;
        sum += if up {
            w * t.cos() * t.cos() / (2.0 * PI)
        } else {
            vertical_term(w, t)
        };
    }
    (sum.clamp(0.0, 1.0), ts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::HORIZON_AZIMUTHS;

    const N: u32 = HORIZON_AZIMUTHS;

    /// A map of flat ground whose column tops are at `z` (height `z + 1`).
    fn flat(z: f32) -> impl Fn([i32; 2]) -> f32 {
        move |_| z + 1.0
    }

    /// The face's hit on the ground at the origin cell's centre, 1 voxel over the top.
    const P: [f32; 3] = [1.0, 1.0, 0.0];

    /// ADR-0103's form, the bake's estimator (Plan 0124's amendment of 2026-12-04): an up face
    /// on open flat ground reads 1, a vertical one 0.5; the sector weights of a vertical face sum
    /// to 2 (the integral of `max(0, cos)` over the circle).
    #[test]
    fn open_ground_reads_one_up_and_one_half_vertical() {
        let up = horizon_sky(&flat(0.0), P, [0.0, 0.0, 1.0], N).0;
        assert!((up - 1.0).abs() < 1e-5, "up {up}");
        for nf in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            let v = horizon_sky(&flat(-10.0), [1.0, 1.0, 0.5], nf, N).0;
            assert!((v - 0.5).abs() < 1e-5, "{nf:?}: {v}");
        }
        let w: f32 = (0..N)
            .map(|k| sector_weight(2.0 * std::f32::consts::PI * k as f32 / N as f32, 0.0, N))
            .sum();
        assert!((w - 2.0).abs() < 1e-5, "{w}");
        let down = horizon_sky(&flat(-10.0), [1.0, 1.0, 0.5], [0.0, 0.0, -1.0], N).0;
        assert_eq!(down, 0.0);
    }

    /// A vertical face facing +x 8 voxels from an infinite wall (every column from there on
    /// 1e6 high): each azimuth whose sector faces the wall reads an elevation within a
    /// thousandth of a right angle, so its term is under 1e-3 (0 on that half). The two
    /// azimuths along the wall's face are not under it; their sectors keep `2 x 0.0761 / 4`.
    #[test]
    fn a_face_toward_an_infinite_wall_reads_zero_on_that_half() {
        let wall = |c: [i32; 2]| {
            if c[0] * COLUMN_CELL >= 9 {
                1.0e6
            } else {
                -10.0
            }
        };
        let (v, ts) = horizon_sky(&wall, P, [1.0, 0.0, 0.0], N);
        for (k, &t) in ts.iter().enumerate() {
            let phi = 2.0 * std::f32::consts::PI * k as f32 / N as f32;
            if phi.cos() > 1e-3 {
                let term = vertical_term(sector_weight(phi, 0.0, N), t);
                assert!(term < 1e-3, "azimuth {k}: t {t}, term {term}");
            }
        }
        let along = 2.0 * vertical_term(sector_weight(0.5 * std::f32::consts::PI, 0.0, N), 0.0);
        assert!((v - along).abs() < 2e-3, "{v} against {along}");
    }

    /// An up face under a uniform horizon at 45 degrees (every column whose nearest point is `d`
    /// from the lifted point stands `d` above it) reads `cos^2 45` = 0.5; ADR-0103's trunk (a vertical
    /// face 50 voxels up, a crown's top 350 over the ground from 130 voxels out on every
    /// azimuth) reads `1/2 - t/pi - sin(2t)/(2 pi)` at `t = atan(300 / 130)`, 0.014, within 0.01.
    #[test]
    fn a_uniform_horizon_and_the_trunk_under_a_crown() {
        let q = [P[0], P[1], P[2] + SEED_LIFT];
        // The cell's nearest point to the lifted point: the distance the walk enters it at.
        let cone = |c: [i32; 2]| {
            let near = |k: usize| {
                let lo = (c[k] * COLUMN_CELL) as f32;
                (lo - q[k]).max(q[k] - lo - COLUMN_CELL as f32).max(0.0)
            };
            let d = near(0).hypot(near(1));
            if d < 3.0 { -10.0 } else { q[2] + d }
        };
        let v = horizon_sky(&cone, P, [0.0, 0.0, 1.0], N).0;
        assert!((v - 0.5).abs() < 0.005, "45 degrees: {v}");
        let p = [1.0, 1.0, 50.0];
        let crown = |c: [i32; 2]| {
            let x = (c[0] * COLUMN_CELL) as f32 + 1.0 - (p[0] + SEED_LIFT);
            let y = (c[1] * COLUMN_CELL) as f32 + 1.0 - p[1];
            if (x * x + y * y).sqrt() >= 130.0 {
                350.0
            } else {
                1.0
            }
        };
        let t = (300.0_f32 / 130.0).atan();
        let want = 0.5 - t / std::f32::consts::PI - (2.0 * t).sin() / (2.0 * std::f32::consts::PI);
        assert!((want - 0.014).abs() < 5e-4, "{want}");
        let v = horizon_sky(&crown, p, [1.0, 0.0, 0.0], N).0;
        assert!((v - want).abs() < 0.01, "trunk {v} against {want}");
    }

    /// A box lookup over a height per map cell `h`: the box of `size` (a power of two, at least
    /// `cell`) holding `x`, its height the largest of its cells'; `None` from `h` past `reach`.
    fn boxes(
        h: impl Fn([i32; 2]) -> f32,
        cell: i32,
        reach: i32,
    ) -> impl Fn([i32; 2], i32) -> ColumnBox {
        move |x, size| {
            let s = size.max(cell);
            let lo = x.map(|v| v.div_euclid(s) * s);
            if x[0].abs() >= reach {
                return ColumnBox {
                    lo,
                    size: s,
                    h: 3.0e38,
                };
            }
            let mut top = -1.0e9_f32;
            for cy in (lo[1]..lo[1] + s).step_by(cell as usize) {
                for cx in (lo[0]..lo[0] + s).step_by(cell as usize) {
                    top = top.max(h([cx, cy]));
                }
            }
            ColumnBox {
                lo,
                size: s,
                h: top,
            }
        }
    }

    /// Plan 0033 Phase 6's clause: a far step holds its span's tallest top at the distance the
    /// ray enters that top's map cell. A wall at x 576..640, 640 high, on flat ground, seen from
    /// points over the ground at x 0 to 59 lifted 2.5: the tangent is `637.5 / (576 - x)`, 1.107
    /// to 1.236, where the coarse march to 512 voxels reads none of it and the step's own
    /// distance (796) would read 0.80.
    #[test]
    fn a_far_step_holds_its_spans_tallest_top_at_its_cells_entry() {
        let wall = |c: [i32; 2]| {
            if (576..640).contains(&c[0]) {
                640.0
            } else {
                0.0
            }
        };
        let near = boxes(wall, COLUMN_CELL, 1 << 20);
        for x in [0.0_f32, 30.0, 59.0] {
            let q = [x + 1.0, 0.5, 2.5];
            let coarse = horizon_tan(
                &|c| wall([c[0] * COLUMN_CELL, c[1] * COLUMN_CELL]),
                q,
                [1.0, 0.0],
            );
            assert!(coarse < 0.01, "x {x}: the coarse march reads {coarse}");
            let t = far_steps_tan(&near, q, [1.0, 0.0], [-3.0e38, 3.0e38]);
            let want = 637.5 / (576.0 - q[0]);
            assert!((t - want).abs() < 1e-4, "x {x}: {t} against {want}");
        }
    }

    /// A wall 200 voxels thick at x 4000..4200, 1000 high, on a level of 8-voxel map cells: the
    /// far steps catch it at its near face from every point of x 0..500 (the spans there are a
    /// thousand voxels and more); past the level's reach the walk ends.
    #[test]
    fn a_thin_far_wall_is_held_and_the_level_ends() {
        let wall = |c: [i32; 2]| {
            if (4000..4200).contains(&c[0]) {
                1000.0
            } else {
                0.0
            }
        };
        let level = boxes(wall, 8, 6000);
        for x in [0.0_f32, 250.0, 499.0] {
            let q = [x, 0.5, 2.5];
            let t = far_steps_tan(&level, q, [1.0, 0.0], [-3.0e38, 3.0e38]);
            let want = 997.5 / (4000.0 - x);
            assert!((t - want).abs() < 1e-4, "x {x}: {t} against {want}");
        }
        let (_, ended) = span_tan(
            &level,
            [0.0, 0.5, 2.5],
            [1.0, 0.0],
            [5000.0, 7000.0],
            2000.0,
        );
        assert!(ended, "past the level's reach the walk ends");
    }
}
