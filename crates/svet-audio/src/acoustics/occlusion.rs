//! Occlusion and transmission through the material table, probed on the caller's thread
//! (ADR-0006).
//!
//! # The occlusion model
//!
//! Seven probe rays leave the listener: one to the source and six to the points 0.5 m from the
//! source along each world axis. Each ray crosses runs of material ([`World::trace_materials`]);
//! its gain is the product over its solid runs of `T(m) * (1 - A(m)) ^ (L / 1 m)`, with `L` the
//! run's length in metres. The source's gain multiplier is the mean of the seven gains, and its
//! cutoff is `20 000 Hz / (1 + 10 * thickness)`, with `thickness` the summed solid length in
//! metres along the direct ray. The mixer applies both (see `mixer.rs`).

use svet_world::{AIR, FIXED_ONE, Fixed3, MaterialTable, Run, World};

use super::fixed_ray;
use crate::voice::OPEN_CUTOFF_HZ;
use crate::{length, sub};

/// Offset of the six side probes from the source, in metres.
const SIDE_PROBE_METERS: f32 = 0.5;

/// The occlusion of one source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occlusion {
    /// Mean of the seven probe gains.
    pub gain: f32,
    /// Summed solid length along the direct ray, metres.
    pub thickness_m: f32,
    /// `20 000 Hz / (1 + 10 * thickness_m)`.
    pub cutoff_hz: f32,
}

/// The gain of one ray from `from` to `to` (voxel units) and the solid length it crosses in
/// metres, combining world material runs with any extra solid runs supplied by `extra_runs`.
fn ray<F>(
    world: &World,
    table: &MaterialTable,
    from: [f32; 3],
    to: [f32; 3],
    meters_per_voxel: f32,
    extra_runs: &mut F,
) -> (f32, f32)
where
    F: FnMut(Fixed3, [i64; 3], i64, &mut Vec<Run>),
{
    let span = sub(to, from);
    let len = length(span);
    if len < 1e-6 {
        return (1.0, 0.0);
    }
    let one = FIXED_ONE as f32;
    // |dir| close to 256, so t counts fixed units (1/256 voxel) of distance.
    let (origin, dir, dir_len) = fixed_ray(from, span.map(|c| c / len));
    let max_t = (len * one * one / dir_len).round() as i64;
    // Metres per unit of t: position moves |dir| * t / 256 fixed units.
    let meters_per_t = dir_len / one / one * meters_per_voxel;
    let mut gain = 1.0f32;
    let mut thickness = 0.0f32;
    // A ray the world's limits refuse (an origin or a reach past them) traces nothing: the
    // path counts as open air.
    let mut runs: Vec<Run> = world
        .trace_materials(origin, dir, max_t)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.material != AIR && r.t1 > r.t0)
        .collect();
    let prev_len = runs.len();
    extra_runs(origin, dir, max_t, &mut runs);
    if runs.len() > prev_len {
        runs.retain(|r| r.material != AIR && r.t1 > r.t0);
        runs.sort_unstable_by_key(|r| (r.t0, r.t1));
    }
    let mut cursor = 0i64;
    for run in runs {
        let t0 = run.t0.max(cursor);
        let t1 = run.t1.min(max_t);
        if t1 <= t0 {
            continue;
        }
        cursor = t1;
        let l = (t1 - t0) as f32 * meters_per_t;
        let [a, t, _] = table.get(run.material).map_or([0.0; 3], |m| m.acoustic);
        gain *= t * (1.0 - a).max(0.0).powf(l);
        thickness += l;
    }
    (gain, thickness)
}

/// The occlusion of a source at `source` heard at `listener` (voxel units), probed through
/// `world` with the acoustic triples of `table`, at the world's [`World::voxel_size`].
///
/// `table` is separate from `world.materials()` because a game may probe with an acoustic table of
/// its own (its rows' `acoustic` triples tuned for sound, the rest of the world's table kept);
/// pass `world.materials()` to probe with the world's.
pub fn occlusion(
    world: &World,
    table: &MaterialTable,
    listener: [f32; 3],
    source: [f32; 3],
) -> Occlusion {
    occlusion_with(world, table, listener, source, &mut |_, _, _, _| {})
}

/// [`occlusion`] with extra solid material runs along each probe ray (such as sleeping
/// off-grid rigid-body props, ADR-0127).
pub fn occlusion_with<F>(
    world: &World,
    table: &MaterialTable,
    listener: [f32; 3],
    source: [f32; 3],
    extra_runs: &mut F,
) -> Occlusion
where
    F: FnMut(Fixed3, [i64; 3], i64, &mut Vec<Run>),
{
    let meters_per_voxel = world.voxel_size();
    let (direct, thickness_m) = ray(world, table, listener, source, meters_per_voxel, extra_runs);
    let side = SIDE_PROBE_METERS / meters_per_voxel;
    let mut sum = direct;
    for axis in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut p = source;
            p[axis] += sign * side;
            sum += ray(world, table, listener, p, meters_per_voxel, extra_runs).0;
        }
    }
    Occlusion {
        gain: sum / 7.0,
        thickness_m,
        cutoff_hz: OPEN_CUTOFF_HZ / (1.0 + 10.0 * thickness_m),
    }
}
