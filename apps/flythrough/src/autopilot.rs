//! The autopilot's flight: its legs, the near ring it waits on and the settle clock.

use crate::edits::{Failure, ball};
use std::time::Instant;
use svet_app::Flow;
use svet_render::glam::Vec3;
use svet_world::{CHUNK_EDGE, ChunkCoord, FIXED_ONE, lod::ClipCoord};

/// Autopilot: dig reach (30 m) and radius (1 m), flight speed (10 m/s) and leg length at 10 cm.
pub(crate) const PILOT_REACH: i64 = 300 * FIXED_ONE;

pub(crate) const PILOT_RADIUS: i64 = 10 * FIXED_ONE;

pub(crate) const PILOT_SPEED: f32 = 100.0;

pub(crate) const PILOT_LEG_SECS: f64 = 30.0;

/// Outdoors the legs fly this far over the spawn (30 m at 10 cm).
pub(crate) const PILOT_LIFT: f32 = 300.0;

fn pilot_scale(voxel_size: f32) -> f32 {
    svet_world::World::DEFAULT_VOXEL_SIZE / voxel_size
}

/// Autopilot flight speed in voxels/s for `voxel_size`-metre voxels (`10 m/s`).
pub(crate) fn pilot_speed(voxel_size: f32) -> f32 {
    PILOT_SPEED * pilot_scale(voxel_size)
}

/// Autopilot outdoor lift in voxels for `voxel_size`-metre voxels (`30 m`).
pub(crate) fn pilot_lift(voxel_size: f32) -> f32 {
    PILOT_LIFT * pilot_scale(voxel_size)
}

/// Autopilot dig reach in fixed units for `voxel_size`-metre voxels (`30 m`).
pub(crate) fn pilot_reach(voxel_size: f32) -> i64 {
    ((PILOT_REACH as f64 * f64::from(pilot_scale(voxel_size))).round() as i64).max(1)
}

/// Autopilot dig radius in fixed units for `voxel_size`-metre voxels (`1 m`).
pub(crate) fn pilot_radius(voxel_size: f32) -> i64 {
    ((PILOT_RADIUS as f64 * f64::from(pilot_scale(voxel_size))).round() as i64).max(1)
}

/// The autopilot's legs (`--autopilot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leg {
    /// Waiting for full residency, then submitting the dig to the server.
    Settle,
    /// Waiting for the server's tick to apply the dig of this seq.
    Carve(u32),
    Out,
    Back,
    /// Waiting for the dug chunks to be full and mirrored again.
    Return,
}

/// `--autopilot`: waits for full residency, carves 1 m through the server (logged as any op) at the first solid voxel within 30 m
/// along +x (outdoors, with none there, at the ground straight below) and records the touched
/// chunks' hash, flies +x at 10 m/s for 30 s (beyond the eviction radius; outdoors
/// [`PILOT_LIFT`] over the spawn) and back, waits for the touched chunks to be full again, and compares the hash.
/// Over the flight it counts unready-near frames (a chunk wanted full within `r_full - 2`
/// chunks of the camera's not yet resident and mirrored full), and samples streaming CPU,
/// latency, memory and march-pass GPU time.
pub(crate) struct Autopilot {
    pub(crate) leg: Leg,
    pub(crate) leg_start: Instant,
    /// The frames spent in `Leg::Settle` so far, bounded.
    pub(crate) settle: SettleClock,
    pub(crate) origin: Vec3,
    pub(crate) touched: Vec<ChunkCoord>,
    /// The dig's outcome, as the server's tick reported it to the client.
    pub(crate) carved: Option<Result<svet_world::EditResult, svet_world::EditError>>,
    pub(crate) hash: u64,
    pub(crate) near: NearRing,
    pub(crate) flight_frames: u64,
    /// The first and last flight frame's time, in milliseconds since the start.
    pub(crate) flight_span_ms: Option<(f64, f64)>,
    pub(crate) unready_frames: u64,
    pub(crate) gpu_ms: Vec<f64>,
    pub(crate) cpu_ms: Vec<f64>,
    /// The streaming CPU's stages per flight frame: `update`, `poll`, `apply_events`, `sync`.
    pub(crate) stages_ms: [Vec<f64>; 4],
    /// The mirror sync's stages per flight frame that synced.
    pub(crate) sync: crate::report::SyncSeries,
    /// The live queue's step on the CPU per flight frame.
    pub(crate) queue_ms: Vec<f64>,
    /// The light extraction inside `sync`, per flight frame; the flight's peak of light
    /// samples in the mirror, its ranges evicted and refused, and the longest wait of a chunk
    /// inside the light radius, in milliseconds.
    pub(crate) light_ms: Vec<f64>,
    /// Each frame pass's GPU time per flight frame, `FRAME_PASSES` in order.
    pub(crate) pass_ms: Vec<Vec<f64>>,
    pub(crate) peak_light: u64,
    pub(crate) light_evicted: u64,
    pub(crate) light_refused: u64,
    pub(crate) light_wait_ms: f64,
    pub(crate) latency_from: usize,
    pub(crate) peak_mirror: u64,
    pub(crate) peak_allocated: u64,
    /// The highest mirror pressure over the flight, and of each of its terms: pool-slot
    /// and record occupancy.
    pub(crate) peak_pressure: f32,
    pub(crate) peak_terms: [f64; 2],
    pub(crate) peak_resident: u64,
    pub(crate) peak_persisted: u64,
    /// The most staging-belt chunks the mirror held over the flight.
    pub(crate) peak_belt: usize,
    pub(crate) generated_at_takeoff: u64,
    /// The far field over the flight: per level the clip chunks' wanted-to-inserted and
    /// wanted-to-mirrored latencies in milliseconds, all and the ring's ([`past_switch`], at
    /// the mirroring); the least resident clip chunks per level; the peak of the mirror's far
    /// bytes live and of its far pending count; the clip chunks generated at takeoff.
    pub(crate) clip_ms: [[Vec<f64>; 2]; svet_world::lod::CLIP_LEVELS as usize],
    pub(crate) ring_ms: [[Vec<f64>; 2]; svet_world::lod::CLIP_LEVELS as usize],
    pub(crate) far_least: [usize; svet_world::lod::CLIP_LEVELS as usize],
    pub(crate) far_peak_live: u64,
    pub(crate) far_peak_pending: u64,
    pub(crate) clip_at_takeoff: u64,
    /// The mirror's far pending count at each flight frame.
    pub(crate) far_pending: Vec<f64>,
    /// Per flight frame: the far field's clip chunks the frame's view would draw that wait
    /// for an upload (`GpuWorld::far_unmirrored_in_view`).
    pub(crate) far_holes: Vec<f64>,
}

impl Autopilot {
    /// An autopilot starting at `start` from `origin`, settling first, with its near ring over
    /// `r_full` and every reading empty.
    pub(crate) fn new(start: Instant, origin: Vec3, r_full: i32) -> Self {
        Autopilot {
            leg: Leg::Settle,
            leg_start: start,
            settle: SettleClock::default(),
            origin,
            touched: Vec::new(),
            carved: None,
            hash: 0,
            near: NearRing::new(r_full),
            flight_frames: 0,
            flight_span_ms: None,
            unready_frames: 0,
            peak_belt: 0,
            gpu_ms: Vec::new(),
            cpu_ms: Vec::new(),
            stages_ms: Default::default(),
            sync: crate::report::SyncSeries::with_capacity(1 << 16),
            queue_ms: Vec::new(),
            light_ms: Vec::new(),
            pass_ms: Vec::new(),
            peak_light: 0,
            light_evicted: 0,
            light_refused: 0,
            light_wait_ms: 0.0,
            latency_from: 0,
            peak_mirror: 0,
            peak_allocated: 0,
            peak_pressure: 0.0,
            peak_terms: [0.0; 2],
            peak_resident: 0,
            peak_persisted: 0,
            generated_at_takeoff: 0,
            clip_ms: Default::default(),
            ring_ms: Default::default(),
            far_least: [usize::MAX; svet_world::lod::CLIP_LEVELS as usize],
            far_peak_live: 0,
            far_peak_pending: 0,
            clip_at_takeoff: 0,
            far_pending: Vec::new(),
            far_holes: Vec::new(),
        }
    }
}

/// Whether clip chunk `at`'s farthest corner lies past its level's switch distance from the
/// centre of the eye's chunk `eye`: `s_1 = (r_full - 2) x 64` voxels, `s_k = (r_clip - 2) x 64
/// x 2^(k-1)`. Such a chunk is drawn at its arrival (the ring), not only held under a finer one.
pub(crate) fn past_switch(at: ClipCoord, eye: ChunkCoord, r_full: i32, r_clip: i32) -> bool {
    let finer = if at.level == 1 { r_full } else { r_clip };
    let edge = i64::from(CHUNK_EDGE);
    let switch = ((i64::from(finer) - 2).max(0) * edge) << (at.level - 1);
    let (lo, span) = (at.min_voxel(), at.span());
    let far2: i64 = (0..3)
        .map(|a| {
            let p = i64::from(eye.0[a]) * edge + edge / 2;
            (lo[a] - p).pow(2).max((lo[a] + span - p).pow(2))
        })
        .sum();
    far2 > switch * switch
}

/// The chunk offsets the unready-near count checks: every offset within `r_full - 2` chunks,
/// recomputed when the streamer's `r_full` changes (the pressure rule's `set_radii`).
pub(crate) struct NearRing {
    pub(crate) r_full: i32,
    pub(crate) offsets: Vec<[i32; 3]>,
    pub(crate) recomputes: u32,
}

impl NearRing {
    pub(crate) fn new(r_full: i32) -> Self {
        Self {
            r_full,
            offsets: ball((r_full - 2).max(0).pow(2)),
            recomputes: 0,
        }
    }

    /// Recomputes the offsets when `r_full` differs from the ring's.
    pub(crate) fn follow(&mut self, r_full: i32) {
        if r_full != self.r_full {
            let recomputes = self.recomputes + 1;
            *self = Self::new(r_full);
            self.recomputes = recomputes;
        }
    }

    /// Whether any chunk of the ring around `cam` is not `ready`.
    pub(crate) fn unready(&self, cam: ChunkCoord, ready: impl Fn(ChunkCoord) -> bool) -> bool {
        self.offsets
            .iter()
            .any(|o| !ready(ChunkCoord([0, 1, 2].map(|k| cam.0[k] + o[k]))))
    }
}

/// Frames the autopilot waits in `Leg::Settle` for full residency before it gives up: 10
/// minutes at 60 frames a second, far past any settle the testbed has read.
pub(crate) const SETTLE_FRAMES_MAX: u64 = 36_000;

/// The autopilot's wait for full residency, counted in frames.
#[derive(Default)]
pub(crate) struct SettleClock {
    pub(crate) frames: u64,
}

impl SettleClock {
    /// One settle frame: `Continue` once residency is full or while under
    /// [`SETTLE_FRAMES_MAX`] frames; at the bound, prints the timeout line with the `pending`
    /// chunks (streamed or mirrored), records it in `failure` and returns `Exit`.
    pub(crate) fn step(&mut self, full_residency: bool, pending: u64, failure: &Failure) -> Flow {
        if full_residency {
            return Flow::Continue;
        }
        self.frames += 1;
        if self.frames < SETTLE_FRAMES_MAX {
            return Flow::Continue;
        }
        let line = format!(
            "autopilot: settle timed out at tick {}, pending {pending}",
            self.frames
        );
        println!("{line}");
        failure.set(line);
        Flow::Exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use svet_app::Flow;

    use crate::edits::Failure;

    /// The autopilot's settle step continues while full residency is under way and below the
    /// bound, and at the bound prints, records the failure and exits.
    #[test]
    fn the_settle_step_times_out_at_its_bound() {
        let failure = Failure::default();
        let mut clock = SettleClock::default();
        assert_eq!(clock.step(true, 0, &failure), Flow::Continue);
        for _ in 1..SETTLE_FRAMES_MAX {
            assert_eq!(clock.step(false, 7, &failure), Flow::Continue);
        }
        assert!(!failure.is_some());
        assert_eq!(clock.step(false, 7, &failure), Flow::Exit);
        assert_eq!(
            failure.take().as_deref(),
            Some("autopilot: settle timed out at tick 36000, pending 7")
        );
    }

    /// At `r_full` 16 and `r_clip` 22, `s_1` is 896 voxels and `s_2` 2560: from the eye's chunk
    /// at the origin (centre 32), the level-1 chunk 6 along x (768 to 896) reaches 864 and is
    /// not past `s_1`, the one at 7 reaches 992 and is; at level 2 (256-voxel chunks) the chunk
    /// at 8 (2048 to 2304) is not past `s_2` and the one at 10 (2560 to 2816) is.
    #[test]
    fn a_clip_chunk_is_in_the_ring_past_its_levels_switch() {
        let eye = ChunkCoord([0, 0, 0]);
        let at = |level, x| ClipCoord::new(level, [x, 0, 0]);
        assert!(!past_switch(at(1, 6), eye, 16, 22));
        assert!(past_switch(at(1, 7), eye, 16, 22));
        assert!(!past_switch(at(2, 8), eye, 16, 22));
        assert!(past_switch(at(2, 10), eye, 16, 22));
    }
}
