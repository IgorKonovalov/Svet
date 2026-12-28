//! Seeded 3D forked lightning channel generator (`ADR-0134`, `Plan 0182` Phase 2).
//!
//! Pure CPU geometry in Z-up world metres (zero `wgpu` types). Uses Kim & Lin (2007) recursive
//! 3D midpoint displacement (`amplitude *= 0.505`, uneven midpoint jitter `0.5 +- 0.095`) with
//! transverse excursion clamping to produce deterministic trunk + tapering fork polylines
//! (`<= MAX_CHANNEL_SEGMENTS = 1,500`) and exact-endpoint point-to-point [`DirectedStrike`] arcs.

use std::f32::consts::TAU;

use glam::Vec3;

/// Hard cap on generated 3D lightning polyline segments (`ADR-0134`, `<= 216 KiB` GPU buffer).
pub(crate) const MAX_CHANNEL_SEGMENTS: usize = 1_500;

/// Maximum primary side forks accepted on [`DirectedStrike::forks`].
const MAX_DIRECTED_FORKS: u8 = 12;

/// One world-space 3D lightning channel segment with normalized leader arrival times (`[0, 1]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChannelSegment {
    /// Segment start in Z-up world metres.
    pub(crate) a_m: [f32; 3],
    /// Segment end in Z-up world metres.
    pub(crate) b_m: [f32; 3],
    /// Branch hierarchy depth (`0` = trunk, `1..=3` = progressively finer side forks).
    pub(crate) level: u8,
    /// Relative radiance weight in `(0, 1]` tapering toward fork tips.
    pub(crate) power: f32,
    /// Normalized stepped-leader arrival time at `a_m` (`0.0 <= t0 < t1 <= 1.0`).
    pub(crate) t0: f32,
    /// Normalized stepped-leader arrival time at `b_m` (`0.0 <= t0 < t1 <= 1.0`).
    pub(crate) t1: f32,
}

/// Point-to-point seeded 3D lightning arc (`ADR-0134`, `Plan 0182` Phase 2).
///
/// Renders a deterministic recursive midpoint-displaced trunk starting strictly at `from_m` and
/// terminating strictly at `to_m` with `forks` tapering side branches, using the same 5-stage
/// temporal discharge as cloud-to-ground bolts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectedStrike {
    /// Simulation tick at which the arc completes leader contact (`age = 0.0 s`).
    pub tick: u64,
    /// World-metre arc origin `(x, y, z)` in Z-up.
    pub from_m: [f32; 3],
    /// World-metre arc target/contact `(x, y, z)` in Z-up.
    pub to_m: [f32; 3],
    /// Deterministic channel geometry seed.
    pub seed: u32,
    /// Peak discharge strength in `[0, 2]` (clamped).
    pub strength: f32,
    /// Number of primary side forks (`0..=12`, clamped).
    pub forks: u8,
}

impl DirectedStrike {
    /// Clamps non-finite coordinates and out-of-range fields.
    pub(crate) fn sanitize(self) -> Self {
        let fin3 = |v: [f32; 3]| {
            [
                if v[0].is_finite() { v[0] } else { 0.0 },
                if v[1].is_finite() { v[1] } else { 0.0 },
                if v[2].is_finite() { v[2] } else { 0.0 },
            ]
        };
        Self {
            tick: self.tick,
            from_m: fin3(self.from_m),
            to_m: fin3(self.to_m),
            seed: self.seed,
            strength: if self.strength.is_finite() {
                self.strength.clamp(0.0, 2.0)
            } else {
                0.0
            },
            forks: self.forks.min(MAX_DIRECTED_FORKS),
        }
    }
}

/// Private Mulberry32-style deterministic stream per strike so the same forks recur on every
/// return stroke regardless of frame rate or camera pose.
struct Rng(u32);

impl Rng {
    fn new(seed: u32, id: u32) -> Self {
        Self(seed ^ id.wrapping_add(1).wrapping_mul(0x9E37_79B1))
    }

    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut r = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        r ^= r.wrapping_add((r ^ (r >> 7)).wrapping_mul(61 | r));
        let u = r ^ (r >> 14);
        (u as f32) * (1.0 / 4_294_967_296.0)
    }
}

/// Recursive 3D midpoint displacement with uneven split (`0.5 +- 0.095`) and slow decay
/// (`amplitude *= 0.505`) preserving sharp elbows across trunk and forks.
fn subdivide(
    points: &mut [Vec3],
    i: usize,
    j: usize,
    amplitude: f32,
    z_scale: f32,
    floor_z: Option<f32>,
    rng: &mut Rng,
) {
    if j - i < 2 {
        return;
    }
    let k = (i + j) >> 1;
    let a = points[i];
    let b = points[j];
    let u = ((k - i) as f32 / (j - i) as f32 + 0.19 * (rng.next_f32() - 0.5)).clamp(0.15, 0.85);
    let mut mid = a.lerp(b, u);
    mid.x += (rng.next_f32() - 0.5) * amplitude;
    mid.y += (rng.next_f32() - 0.5) * amplitude;
    mid.z += (rng.next_f32() - 0.5) * amplitude * z_scale;
    if let Some(fz) = floor_z {
        mid.z = mid.z.max(fz);
    }
    points[k] = mid;
    subdivide(points, i, k, amplitude * 0.505, z_scale, floor_z, rng);
    subdivide(points, k, j, amplitude * 0.505, z_scale, floor_z, rng);
}

struct PathRecord {
    points: Vec<Vec3>,
    times: Vec<f32>,
    power: f32,
    span: f32,
    heading: f32,
}

#[allow(
    clippy::too_many_arguments,
    reason = "midpoint-displaced polyline emitter carries endpoints, depth, power, leader span, floor clamp, rng and output sink"
)]
fn emit_path(
    a: Vec3,
    b: Vec3,
    n: usize,
    level: u8,
    power: f32,
    t0: f32,
    t1: f32,
    sway_frac: f32,
    floor_z: Option<f32>,
    rng: &mut Rng,
    output: &mut Vec<ChannelSegment>,
) -> PathRecord {
    let n = n.max(2);
    let mut points = vec![Vec3::ZERO; n + 1];
    points[0] = a;
    points[n] = b;
    let delta = b - a;
    let span = delta.length().max(1e-3);
    let rough = if level == 0 { 0.36 } else { 0.32 };
    let z_scale = if level == 0 { 0.32 } else { 0.48 };
    subdivide(&mut points, 0, n, span * rough, z_scale, floor_z, rng);

    // Clamp transverse excursion about the straight chord `(a -> b)` while keeping endpoints exact.
    let chord = delta / span;
    let mut max_reach = 1e-5_f32;
    let mut offsets = vec![Vec3::ZERO; n + 1];
    for i in 1..n {
        let d = points[i] - a;
        let perp = d - chord * d.dot(chord);
        max_reach = max_reach.max(perp.length());
        offsets[i] = perp;
    }
    let limit = span * sway_frac;
    if level == 0 || max_reach > limit {
        let target = if level == 0 {
            limit
        } else {
            limit.min(max_reach)
        };
        let scale = target / max_reach - 1.0;
        for i in 1..n {
            points[i] += offsets[i] * scale;
            if let Some(fz) = floor_z {
                points[i].z = points[i].z.max(fz);
            }
        }
    }
    // Pin endpoints bit-identically.
    points[0] = a;
    points[n] = b;

    // Strictly monotonic arc-length leader arrival times in `[t0, t1]`.
    let mut arc = Vec::with_capacity(n + 1);
    arc.push(0.0_f32);
    for i in 1..=n {
        let seg_len = points[i - 1].distance(points[i]).max(1e-4);
        arc.push(arc[i - 1] + seg_len);
    }
    let total_arc = arc[n].max(1e-4);
    let mut times = Vec::with_capacity(n + 1);
    for (i, &dist) in arc.iter().enumerate().take(n + 1) {
        let frac = dist / total_arc;
        let t = if i == 0 {
            t0
        } else if i == n {
            t1
        } else {
            (t0 + (t1 - t0) * frac).clamp(t0, t1)
        };
        times.push(t);
    }
    // Enforce strict monotonicity `times[i] < times[i+1]` against float rounding.
    let eps = ((t1 - t0) / (n as f32 * 8.0)).max(1e-6);
    for i in 1..n {
        if times[i] <= times[i - 1] {
            times[i] = (times[i - 1] + eps).min(t1 - eps);
        }
    }
    times[n] = t1;

    for i in 0..n {
        if output.len() >= MAX_CHANNEL_SEGMENTS {
            break;
        }
        let u = i as f32 / n as f32;
        let taper = if level == 0 {
            1.0
        } else {
            (-u * u * 2.35).exp()
        };
        output.push(ChannelSegment {
            a_m: points[i].to_array(),
            b_m: points[i + 1].to_array(),
            level,
            power: (power * taper).clamp(0.02, 1.0),
            t0: times[i],
            t1: times[i + 1],
        });
    }

    let heading = (b.y - a.y).atan2(b.x - a.x);
    PathRecord {
        points,
        times,
        power,
        span,
        heading,
    }
}

/// Builds a seeded cloud-to-ground 3D forked lightning channel from `from_m` (cloud base) to
/// `to_m` (ground contact) in Z-up world metres (`<= MAX_CHANNEL_SEGMENTS = 1,500`).
pub(crate) fn build_channel(
    from_m: [f32; 3],
    to_m: [f32; 3],
    seed: u32,
    strike_id: u32,
) -> Vec<ChannelSegment> {
    let a = Vec3::from_array(from_m);
    let b = Vec3::from_array(to_m);
    let height = (a.z - b.z).abs().max(1.0);
    let floor_z = a.z.min(b.z);
    let mut rng = Rng::new(seed, strike_id);
    let mut output = Vec::with_capacity(640);
    let mut level1 = Vec::new();
    let mut level2 = Vec::new();

    let trunk_n = 148 + (rng.next_f32() * 48.0) as usize;
    let sway = 0.123 + 0.066 * rng.next_f32();
    let trunk = emit_path(
        a,
        b,
        trunk_n,
        0,
        1.0,
        0.0,
        1.0,
        sway,
        Some(floor_z),
        &mut rng,
        &mut output,
    );

    let axis = if (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3 {
        TAU * rng.next_f32()
    } else {
        trunk.heading
    };
    let side = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };

    // 4 major energetic primary forks spread over distinct heights.
    for i in 0..4 {
        let u = 0.082 + 0.145 * i as f32 + 0.103 * rng.next_f32();
        let heading =
            axis + if i % 2 == 0 {
                0.0
            } else {
                std::f32::consts::PI
            } + side * (rng.next_f32() - 0.5) * 1.48;
        let reach = height
            * if i < 2 {
                0.36 + 0.30 * rng.next_f32()
            } else {
                0.12 + 0.20 * rng.next_f32()
            };
        let drop = height
            * (1.0 - u)
            * if i == 0 {
                0.14 + 0.18 * rng.next_f32()
            } else {
                0.28 + 0.46 * rng.next_f32()
            };
        let pwr = 0.77 + 0.23 * rng.next_f32();
        if let Some(rec) = spawn_fork(
            &trunk,
            u,
            1,
            heading,
            reach,
            drop,
            pwr,
            height,
            floor_z,
            &mut rng,
            &mut output,
        ) {
            level1.push(rec);
        }
    }

    // 8 smaller primary twigs along the trunk.
    for _ in 0..8 {
        let u = 0.10 + 0.80 * rng.next_f32();
        let heading = rng.next_f32() * TAU;
        let reach = height * (0.03 + 0.13 * rng.next_f32());
        let drop = height * (1.0 - u) * (0.07 + 0.19 * rng.next_f32());
        let pwr = 0.36 + 0.44 * rng.next_f32();
        if let Some(rec) = spawn_fork(
            &trunk,
            u,
            1,
            heading,
            reach,
            drop,
            pwr,
            height,
            floor_z,
            &mut rng,
            &mut output,
        ) {
            level1.push(rec);
        }
    }

    // Level 2 and level 3 secondary/tertiary branches.
    spawn_sub_branches(
        &level1,
        2,
        4.5,
        0.25,
        0.28,
        0.50,
        0.12,
        height,
        floor_z,
        &mut rng,
        &mut output,
        Some(&mut level2),
    );
    spawn_sub_branches(
        &level2,
        3,
        3.0,
        0.22,
        0.24,
        0.48,
        0.15,
        height,
        floor_z,
        &mut rng,
        &mut output,
        None,
    );

    output.truncate(MAX_CHANNEL_SEGMENTS);
    output
}

#[allow(
    clippy::too_many_arguments,
    reason = "single-fork emitter threads parent record, placement, depth, geometry limits, rng and output sink"
)]
fn spawn_fork(
    parent: &PathRecord,
    u: f32,
    level: u8,
    heading: f32,
    reach: f32,
    drop: f32,
    power: f32,
    height: f32,
    floor_z: f32,
    rng: &mut Rng,
    out: &mut Vec<ChannelSegment>,
) -> Option<PathRecord> {
    if out.len() >= MAX_CHANNEL_SEGMENTS {
        return None;
    }
    let j = ((u.clamp(0.05, 0.92) * (parent.points.len() - 1) as f32).round() as usize)
        .clamp(1, parent.points.len() - 2);
    let p = parent.points[j];
    let t = parent.times[j];
    let tip = Vec3::new(
        p.x + reach * heading.cos(),
        p.y + reach * heading.sin(),
        (p.z - drop).max(floor_z + 0.04 * (p.z - floor_z).max(0.0)),
    );
    let span_frac = p.distance(tip) / height;
    let t_end = (t + (1.0 - t) * (span_frac * (0.88 + 0.67 * rng.next_f32())).min(0.94))
        .max(t + 0.01)
        .min(0.995);
    let segs = ((3.0 + span_frac * (110.0 + 44.0 * rng.next_f32())).ceil() as usize).clamp(3, 96);
    Some(emit_path(
        p,
        tip,
        segs,
        level,
        power,
        t,
        t_end,
        0.16,
        Some(floor_z),
        rng,
        out,
    ))
}

#[allow(
    clippy::too_many_arguments,
    reason = "recursive branch generator threads parent list, fork level, shape factors, height, floor, rng and sinks"
)]
fn spawn_sub_branches(
    parents: &[PathRecord],
    level: u8,
    density: f32,
    reach_span: f32,
    drop_span: f32,
    pwr_base: f32,
    u_min: f32,
    height: f32,
    floor_z: f32,
    rng: &mut Rng,
    output: &mut Vec<ChannelSegment>,
    mut children: Option<&mut Vec<PathRecord>>,
) {
    for parent in parents {
        let n = ((parent.span / height) * density + rng.next_f32()).floor() as usize;
        for _ in 0..n {
            if output.len() >= MAX_CHANNEL_SEGMENTS {
                return;
            }
            let dir_sign = if rng.next_f32() < 0.5 { -1.0 } else { 1.0 };
            let heading = parent.heading + dir_sign * (0.46 + rng.next_f32() * 1.14);
            let reach = parent.span * (0.07 + reach_span * rng.next_f32());
            let drop = parent.span * (0.07 + drop_span * rng.next_f32());
            let power = parent.power * (pwr_base + 0.30 * rng.next_f32());
            let u = u_min + 0.60 * rng.next_f32();
            let j = ((u.clamp(0.05, 0.92) * (parent.points.len() - 1) as f32).round() as usize)
                .clamp(1, parent.points.len() - 2);
            let p = parent.points[j];
            let t = parent.times[j];
            let tip = Vec3::new(
                p.x + reach * heading.cos(),
                p.y + reach * heading.sin(),
                (p.z - drop).max(floor_z + 0.04 * (p.z - floor_z).max(0.0)),
            );
            let span_frac = p.distance(tip) / height;
            let t_end = (t + (1.0 - t) * (span_frac * (0.88 + 0.67 * rng.next_f32())).min(0.94))
                .max(t + 0.01)
                .min(0.995);
            let segs =
                ((3.0 + span_frac * (110.0 + 44.0 * rng.next_f32())).ceil() as usize).clamp(3, 96);
            let rec = emit_path(
                p,
                tip,
                segs,
                level,
                power,
                t,
                t_end,
                0.16,
                Some(floor_z),
                rng,
                output,
            );
            if let Some(sink) = children.as_deref_mut() {
                sink.push(rec);
            }
        }
    }
}

/// Builds a deterministic point-to-point 3D lightning arc matching `strike.from_m` and
/// `strike.to_m` exactly, with `strike.forks` stratified golden-angle forks and twigs
/// (`<= MAX_CHANNEL_SEGMENTS = 1,500`).
pub(crate) fn build_directed(strike: &DirectedStrike) -> Vec<ChannelSegment> {
    let s = strike.sanitize();
    let a = Vec3::from_array(s.from_m);
    let b = Vec3::from_array(s.to_m);
    let span = a.distance(b);
    if span < 1e-3 || s.strength <= 0.0 {
        return Vec::new();
    }
    let mut rng = Rng::new(s.seed, 7919);
    let mut output = Vec::with_capacity(420);

    let trunk_n = if span > 250.0 {
        160
    } else if span > 40.0 {
        96
    } else {
        48
    };
    let sway = 0.075 * (0.85 + 0.30 * rng.next_f32());
    let trunk = emit_path(
        a,
        b,
        trunk_n,
        0,
        1.0,
        0.0,
        1.0,
        sway,
        None,
        &mut rng,
        &mut output,
    );

    let chord = (b - a) / span;
    let helper = if chord.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    };
    let side = chord.cross(helper).normalize();
    let other = chord.cross(side).normalize();

    let forks = usize::from(s.forks);
    let mut turn = rng.next_f32() * TAU;
    for i in 0..forks {
        if output.len() >= MAX_CHANNEL_SEGMENTS {
            break;
        }
        let u = 0.13 + 0.62 * (i as f32 + 0.2 + 0.6 * rng.next_f32()) / (forks.max(1) as f32);
        let j = ((u * (trunk.points.len() - 1) as f32).round() as usize)
            .clamp(1, trunk.points.len() - 2);
        let p = trunk.points[j];
        let t0 = trunk.times[j];
        let angle = 0.48 + 0.34 * rng.next_f32();
        let spread = side * turn.cos() + other * turn.sin();
        let dir = (chord * angle.cos() + spread * angle.sin()).normalize();
        let reach = span * (0.17 + 0.18 * rng.next_f32()) * (1.12 - 0.62 * u);
        let tip = p + dir * reach;
        let t1 = (t0 + (1.0 - t0) * (0.25 + 1.8 * reach / span).min(0.94))
            .max(t0 + 0.01)
            .min(0.995);
        let strong = 0.56 + 0.24 * rng.next_f32();
        let branch = emit_path(
            p,
            tip,
            32,
            1,
            strong,
            t0,
            t1,
            0.12,
            None,
            &mut rng,
            &mut output,
        );
        turn += 2.399_96 + 0.5 * (rng.next_f32() - 0.5);

        // Secondary twig off the branch.
        if output.len() < MAX_CHANNEL_SEGMENTS && branch.points.len() > 4 {
            let tu = 0.30 + 0.35 * rng.next_f32();
            let tj = ((tu * (branch.points.len() - 1) as f32).round() as usize)
                .clamp(1, branch.points.len() - 2);
            let tp = branch.points[tj];
            let tt0 = branch.times[tj];
            let ta = rng.next_f32() * TAU;
            let tdir = (dir * 0.72 + (side * ta.cos() + other * ta.sin()) * 0.69).normalize();
            let treach = reach * (0.24 + 0.22 * rng.next_f32());
            let ttip = tp + tdir * treach;
            let tt1 = (tt0 + (1.0 - tt0) * 0.55).max(tt0 + 0.01).min(0.995);
            let _ = emit_path(
                tp,
                ttip,
                14,
                2,
                strong * 0.60,
                tt0,
                tt1,
                0.12,
                None,
                &mut rng,
                &mut output,
            );
        }
    }

    output.truncate(MAX_CHANNEL_SEGMENTS);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_to_ground_channel_is_deterministic_capped_and_monotonic_to_one() {
        let from = [120.0, -40.0, 420.0];
        let to = [80.0, 15.0, 0.0];
        let a = build_channel(from, to, 42, 7);
        let b = build_channel(from, to, 42, 7);
        assert_eq!(a, b, "seeded channel must be bit-identical");
        assert!(!a.is_empty());
        assert!(
            a.len() <= MAX_CHANNEL_SEGMENTS,
            "channel exceeded 1500 segments: {}",
            a.len()
        );
        assert_eq!(a[0].a_m, from, "trunk must start at exact cloud anchor");

        let mut trunk_end = None;
        let mut max_level = 0u8;
        for seg in &a {
            assert!(
                seg.t0 >= 0.0 && seg.t0 < seg.t1 && seg.t1 <= 1.0,
                "invalid monotonic leader time range: t0={} t1={}",
                seg.t0,
                seg.t1
            );
            assert!(seg.power > 0.0 && seg.power <= 1.0);
            max_level = max_level.max(seg.level);
            if seg.level == 0 {
                trunk_end = Some(*seg);
            }
        }
        let last_trunk = trunk_end.expect("trunk segments present");
        assert_eq!(
            last_trunk.b_m, to,
            "trunk must terminate at exact ground contact"
        );
        assert!(
            (last_trunk.t1 - 1.0).abs() < 1e-6,
            "trunk leader time must reach 1.0 (got {})",
            last_trunk.t1
        );
        assert!(max_level >= 2, "channel must generate multi-level forks");
    }

    #[test]
    fn directed_strike_matches_exact_endpoints_and_monotonic_leader_times() {
        let strike = DirectedStrike {
            tick: 120,
            from_m: [10.0, 20.0, 58.0],
            to_m: [28.0, 14.0, 4.0],
            seed: 99,
            strength: 1.0,
            forks: 5,
        };
        let segs_a = build_directed(&strike);
        let segs_b = build_directed(&strike);
        assert_eq!(segs_a, segs_b);
        assert!(!segs_a.is_empty() && segs_a.len() <= MAX_CHANNEL_SEGMENTS);
        assert_eq!(segs_a[0].a_m, strike.from_m);

        let last_trunk = segs_a
            .iter()
            .rfind(|s| s.level == 0)
            .expect("trunk segment");
        assert_eq!(last_trunk.b_m, strike.to_m);
        assert!((last_trunk.t1 - 1.0).abs() < 1e-6);
        for seg in &segs_a {
            assert!(seg.t0 >= 0.0 && seg.t0 < seg.t1 && seg.t1 <= 1.0);
        }
        assert!(
            segs_a.iter().any(|s| s.level == 1),
            "directed strike with forks=5 must include side branches"
        );
    }
}
