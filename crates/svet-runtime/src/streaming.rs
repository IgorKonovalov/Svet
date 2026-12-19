//! The streamed world's answer to the mirror's pressure (ADR-0013): the full radius a
//! [`RadiusRule`] holds between a floor and the configured radius, the [`Deferrals`] a game
//! counts from its syncs, one frame's [`step_world`] update/poll/apply/sync/pressure pass, and
//! the fill order's sweep toward the key light ([`key_light_sweep`], ADR-0119).

use std::time::Instant;
use svet_render::{Frame, GpuWorld, GpuWorldError, SyncStats, wgpu};
use svet_world::stream::{Residency, StreamView, chunks_in_ball};
use svet_world::{StreamEvents, Streamer, VoxelCoord, World};

/// Pressure above which the full radius falls by a chunk once it has held for
/// [`PRESSURE_HIGH_FRAMES`] frames.
pub const PRESSURE_HIGH: f32 = 0.9;

/// Frames over [`PRESSURE_HIGH`] before the full radius falls a chunk.
pub const PRESSURE_HIGH_FRAMES: u32 = 30;

/// Pressure under which the full radius returns a chunk once it has held for
/// [`PRESSURE_LOW_FRAMES`] frames. A streamed mirror's records are sized so their occupancy
/// stays under it.
pub const PRESSURE_LOW: f32 = 0.7;

/// Frames under [`PRESSURE_LOW`] before the full radius rises a chunk.
pub const PRESSURE_LOW_FRAMES: u32 = 300;

/// The full radius the rule never lowers below, in chunks.
pub const R_FULL_FLOOR: i32 = 6;

/// The two terms of the mirror's pressure (`GpuWorld::pressure` is the larger): the pool
/// units in use over those reserved, and the records in use over those reserved, with the
/// records the mirror reserves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PressureTerms {
    /// `live_units() / reserved_units()`.
    pub pool: f64,
    /// `mirrored_chunks() / reserved_records()`.
    pub record: f64,
    /// `reserved_records()`.
    pub reserved_records: u64,
}

impl PressureTerms {
    /// The terms of `mirror` now.
    pub fn of(mirror: &GpuWorld) -> Self {
        let reserved_records = mirror.reserved_records();
        Self {
            pool: mirror.live_units() as f64 / f64::from(mirror.reserved_units().max(1)),
            record: mirror.mirrored_chunks() as f64 / f64::from(reserved_records.max(1)),
            reserved_records: u64::from(reserved_records),
        }
    }

    /// The larger term, as `GpuWorld::pressure` reads it.
    pub fn pressure(&self) -> f32 {
        self.pool.max(self.record) as f32
    }
}

/// The records a residency of full radius `r_full` holds at most: one focus's ball,
/// `chunks_in_ball(max(r_lod, r_full) + hysteresis)`.
pub fn records_for(residency: Residency, r_full: i32) -> u64 {
    chunks_in_ball(residency.r_lod.max(r_full) + residency.hysteresis)
}

/// The full radius under the mirror's pressure, between a floor and the configured radius: a
/// chunk down after [`PRESSURE_HIGH_FRAMES`] frames of pressure a smaller radius lowers, a
/// chunk up after [`PRESSURE_LOW_FRAMES`] frames below [`PRESSURE_LOW`]. A change restarts
/// both counts.
///
/// A frame counts toward the fall when the pool term is over [`PRESSURE_HIGH`], or when the
/// record term is, the reservation does not hold the records of the current radius, and the
/// radius a chunk smaller holds fewer. A record term no smaller radius lowers (the LOD ball
/// sets the records while it is wider than the full one, and a demoted chunk keeps its
/// record) leaves the radius where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadiusRule {
    r_full: i32,
    residency: Residency,
    above: u32,
    below: u32,
}

impl RadiusRule {
    /// The rule at the configured radius `residency.r_full`, which is also its ceiling.
    pub fn new(residency: Residency) -> Self {
        Self {
            r_full: residency.r_full,
            residency,
            above: 0,
            below: 0,
        }
    }

    /// The full radius the rule holds, in chunks.
    pub fn r_full(&self) -> i32 {
        self.r_full
    }

    /// The configured radius, the rule's ceiling.
    pub fn max(&self) -> i32 {
        self.residency.r_full
    }

    /// The floor: [`R_FULL_FLOOR`], or the configured radius when that is smaller.
    pub fn floor(&self) -> i32 {
        R_FULL_FLOOR.min(self.max())
    }

    /// Whether a radius a chunk smaller lowers the pressure `terms` read: the pool term over
    /// [`PRESSURE_HIGH`], or the record term over it with the reservation short of the
    /// current radius's records and the smaller radius needing fewer.
    fn lowers(&self, terms: PressureTerms) -> bool {
        if terms.pool as f32 > PRESSURE_HIGH {
            return true;
        }
        if terms.record as f32 <= PRESSURE_HIGH {
            return false;
        }
        let now = records_for(self.residency, self.r_full);
        now > terms.reserved_records && records_for(self.residency, self.r_full - 1) < now
    }

    /// Takes one frame's pressure `terms`; returns the new full radius when it changes.
    pub fn step(&mut self, terms: PressureTerms) -> Option<i32> {
        self.above = if self.lowers(terms) {
            self.above + 1
        } else {
            0
        };
        self.below = if terms.pressure() < PRESSURE_LOW {
            self.below + 1
        } else {
            0
        };
        let r = if self.above >= PRESSURE_HIGH_FRAMES && self.r_full > self.floor() {
            self.r_full - 1
        } else if self.below >= PRESSURE_LOW_FRAMES && self.r_full < self.max() {
            self.r_full + 1
        } else {
            return None;
        };
        self.r_full = r;
        self.above = 0;
        self.below = 0;
        Some(r)
    }
}

/// The mirror's deferrals (ADR-0013): a sync that defers a chunk, or an empty sync that
/// uploads none, extends a deferral streak; a sync that defers nothing ends it. Keeps the
/// deferred-chunk total (a chunk deferred in five syncs counts five), the syncs with a
/// deferral and the empty ones among them, the lowest and highest pressure and terms at a
/// deferral, and the current and longest streak in syncs, an open streak included.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Deferrals {
    /// Chunks deferred, summed over the syncs.
    pub chunks: u64,
    /// Syncs that deferred a chunk or uploaded none.
    pub syncs: u64,
    /// Syncs that uploaded none.
    pub empty: u64,
    /// Lowest at a deferral: pressure, pool term, record term.
    pub low: [f64; 3],
    /// Highest at a deferral: pressure, pool term, record term.
    pub high: [f64; 3],
    /// The open streak, in syncs.
    pub streak: u64,
    /// The longest streak, in syncs, the open one included.
    pub longest: u64,
}

impl Deferrals {
    /// Notes one sync's `deferred` chunks, `empty` when it uploaded none, with the mirror's
    /// pressure and terms `v`. Returns the length of a streak this sync ends.
    pub fn note(&mut self, deferred: u64, empty: bool, v: [f64; 3]) -> Option<u64> {
        if deferred == 0 && !empty {
            let ended = (self.streak > 0).then_some(self.streak);
            self.streak = 0;
            return ended;
        }
        if self.syncs == 0 {
            (self.low, self.high) = (v, v);
        }
        self.low = [0, 1, 2].map(|k| self.low[k].min(v[k]));
        self.high = [0, 1, 2].map(|k| self.high[k].max(v[k]));
        self.chunks += deferred;
        self.syncs += 1;
        self.empty += u64::from(empty);
        self.streak += 1;
        self.longest = self.longest.max(self.streak);
        None
    }
}

/// `view` with its sweep toward the key light (ADR-0119), for [`Streamer::set_view`]: the
/// coarsest far level's chunks that can shadow what the view holds fill before the finer
/// levels. `toward` is the unit direction to the key light, `None` while none is up;
/// `top_span` the voxels between the world's lowest ground and its highest top, the tallest
/// shadow's caster; `far_limit` the far field's limit in voxels. The reach is the shadow's
/// length on the ground, `top_span` over the tangent of the light's elevation, at most
/// `far_limit`. With no light, a light at or under the horizon, or no reach, `view` as it is.
///
/// [`Streamer::set_view`]: svet_world::stream::Streamer::set_view
pub fn key_light_sweep(
    view: StreamView,
    toward: Option<[f32; 3]>,
    top_span: f32,
    far_limit: f32,
) -> StreamView {
    let Some([x, y, z]) = toward else {
        return view;
    };
    let reach = (top_span * x.hypot(y) / z.max(1.0e-6)).min(far_limit);
    if z <= 0.0 || reach.is_nan() || reach < 1.0 {
        return view;
    }
    let q = |v: f32| (v * 16384.0).round() as i32;
    view.with_sweep([x, y, z].map(q), reach as u32)
}

/// The `(r_full, r_lod)` pair a pressure step to `r_full` sets on a streamer at `r`: under the
/// far field (`r.clip.is_some()`) the LOD-only ring stays empty (`r_lod == r_full` so level 1
/// starts right at the full edge), else `r.r_lod`.
pub fn pressure_radii(r: Residency, r_full: i32) -> (i32, i32) {
    let r_lod = if r.clip.is_some() { r_full } else { r.r_lod };
    (r_full, r_lod)
}

/// A full-radius adjustment applied by [`step_world`] when [`RadiusRule::step`] triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadiusChange {
    /// The streamer's full radius before the change, in chunks.
    pub prev_r_full: i32,
    /// The new full radius applied to the streamer, in chunks.
    pub r_full: i32,
    /// The LOD radius paired with `r_full` via [`pressure_radii`], in chunks.
    pub r_lod: i32,
}

/// Borrowed subsystems stepped together by [`step_world`] (ADR-0107): nothing here owns the
/// world, streamer, mirror, frame or loop.
pub struct WorldStep<'a> {
    /// The world whose chunks `streamer` populates and `mirror` reads.
    pub world: &'a World,
    /// The chunk streamer updated around `focus` and polled this frame.
    pub streamer: &'a mut Streamer,
    /// The world's residency writer capability handed to `Streamer::poll`.
    pub residency: &'a mut svet_world::Residency,
    /// The GPU mirror receiving stream events, focus updates and sync commands.
    pub mirror: &'a mut GpuWorld,
    /// When set, receives `StreamEvents::prepared` light-prep work via `take_prepared`.
    pub frame: Option<&'a mut Frame>,
    /// When set, stepped on the post-sync mirror pressure and applied via `Streamer::set_radii`.
    pub rule: Option<&'a mut RadiusRule>,
    /// When set, notes this sync's deferred chunks and streak length.
    pub deferrals: Option<&'a mut Deferrals>,
}

/// Result of one [`step_world`] call: the stream events, the mirror sync result, per-stage
/// CPU times (`[update, poll, apply_events, sync]` in ms), and the mirror-pressure readings.
pub struct WorldStepResult {
    /// Events returned by `Streamer::poll`.
    pub events: StreamEvents,
    /// Result of `GpuWorld::sync`.
    pub sync: Result<SyncStats, GpuWorldError>,
    /// CPU milliseconds for `[update, poll, apply_events, sync]`.
    pub stages_ms: [f64; 4],
    /// Wall CPU milliseconds from `update` start through `sync` end.
    pub total_ms: f64,
    /// Post-sync mirror pressure terms (`PressureTerms::of(mirror)`).
    pub terms: PressureTerms,
    /// Post-sync `mirror.pressure()`.
    pub pressure: f32,
    /// True when this sync deferred chunks (or failed empty) and `deferrals` had `syncs == 0`.
    pub first_deferral: bool,
    /// The radius rule's `r_full` before stepping it this frame, when `rule` was supplied.
    pub prev_r_full: Option<i32>,
    /// Streak length ended by a clean sync when `deferrals` was supplied.
    pub ended_streak: Option<u64>,
    /// Set when `rule` changed the streamer's radius this frame.
    pub radius_change: Option<RadiusChange>,
}

#[allow(
    clippy::disallowed_methods,
    reason = "svet-runtime is render/frame telemetry, not deterministic simulation; no sim reads stage timings"
)]
fn stage_now() -> Instant {
    Instant::now()
}

#[allow(
    clippy::disallowed_methods,
    reason = "svet-runtime is render/frame telemetry, not deterministic simulation; no sim reads stage timings"
)]
fn stage_ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// Runs one frame's streamed world update in order: optional `Streamer::set_view`,
/// `Streamer::update`, `Streamer::poll`, `GpuWorld::apply_events`, optional
/// `LightStoreMut::take_prepared`, `GpuWorld::set_focus`, `GpuWorld::sync`, optional
/// [`Deferrals::note`] and optional [`RadiusRule::step`] -> `Streamer::set_radii`.
///
/// The caller owns and submits `encoder` and handles any presentation, logging or HUD updates.
pub fn step_world(
    step: WorldStep<'_>,
    focus: VoxelCoord,
    view: Option<StreamView>,
    encoder: &mut wgpu::CommandEncoder,
) -> WorldStepResult {
    let WorldStep {
        world,
        streamer,
        residency,
        mirror,
        frame,
        rule,
        deferrals,
    } = step;
    if let Some(v) = view {
        streamer.set_view(Some(v));
    }
    let t0 = stage_now();
    {
        profiling::scope!("stream: request chunks");
        streamer.update(&[focus]);
    }
    let update_ms = stage_ms_since(t0);
    let tp = stage_now();
    let events = {
        profiling::scope!("stream: take arrivals");
        streamer.poll(residency)
    };
    let poll_ms = stage_ms_since(tp);
    let ta = stage_now();
    mirror.apply_events(&events);
    if let Some(frame) = frame {
        frame.light_mut().take_prepared(&events.prepared, world);
    }
    mirror.set_focus(focus);
    let apply_ms = stage_ms_since(ta);
    let ts = stage_now();
    let sync = mirror.sync(world, encoder);
    let sync_ms = stage_ms_since(ts);
    let total_ms = stage_ms_since(t0);

    let (deferred, empty) = match &sync {
        Ok(s) => (s.deferred_chunks, false),
        Err(_) => (mirror.pending_chunks() as u64, true),
    };
    let terms = PressureTerms::of(mirror);
    let pressure = mirror.pressure();
    let prev_r_full = rule.as_ref().map(|r| r.r_full());
    let first_deferral =
        (deferred > 0 || empty) && deferrals.as_ref().is_some_and(|d| d.syncs == 0);
    let ended_streak = deferrals.and_then(|d| {
        d.note(
            deferred,
            empty,
            [f64::from(pressure), terms.pool, terms.record],
        )
    });
    let radius_change = rule.and_then(|r| {
        let next = r.step(terms)?;
        let cur = streamer.config().residency;
        let (r_full, r_lod) = pressure_radii(cur, next);
        streamer.set_radii(r_full, r_lod);
        Some(RadiusChange {
            prev_r_full: cur.r_full,
            r_full,
            r_lod,
        })
    });

    WorldStepResult {
        events,
        sync,
        stages_ms: [update_ms, poll_ms, apply_ms, sync_ms],
        total_ms,
        terms,
        pressure,
        first_deferral,
        prev_r_full,
        ended_streak,
        radius_change,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sweep's reach is the top span over the light's tangent, capped at the far limit;
    /// no light, a light under the horizon and a light overhead leave the view as it is.
    #[test]
    fn the_sweep_reaches_a_shadow_s_length_up_to_the_far_limit() {
        let view = StreamView::new([16384, 0, 0], 8192);
        let at = |deg: f32| {
            let e = deg.to_radians();
            Some([-e.cos(), 0.0, e.sin()])
        };
        let q = |deg: f32| at(deg).map(|d| d.map(|v| (v * 16384.0).round() as i32));
        let swept = |deg: f32, reach| view.with_sweep(q(deg).expect("a light"), reach);
        assert_eq!(
            key_light_sweep(view, at(45.0), 400.0, 3000.0),
            swept(45.0, 400)
        );
        assert_eq!(
            key_light_sweep(view, at(30.0), 400.0, 3000.0),
            swept(30.0, 692)
        );
        assert_eq!(
            key_light_sweep(view, at(5.0), 400.0, 3000.0),
            swept(5.0, 3000)
        );
        assert_eq!(key_light_sweep(view, None, 400.0, 3000.0), view);
        assert_eq!(key_light_sweep(view, at(-10.0), 400.0, 3000.0), view);
        assert_eq!(
            key_light_sweep(view, Some([0.0, 0.0, 1.0]), 400.0, 3000.0),
            view
        );
        assert_eq!(key_light_sweep(view, at(45.0), 0.0, 3000.0), view);
    }

    /// The fly-through's residency: full detail to 16 chunks, mips to 24, one of hysteresis.
    const DEFAULTS: Residency = Residency {
        r_full: 16,
        r_lod: 24,
        hysteresis: 1,
        clip: None,
    };

    /// Terms with only the pool term set, the records reserved to spare.
    fn pool(p: f64) -> PressureTerms {
        PressureTerms {
            pool: p,
            record: p,
            reserved_records: u64::MAX,
        }
    }

    /// The lavapipe outdoor's reading: 63 550 records reserved, 57 777 held (0.909), the pool at
    /// 0.3. The LOD ball sets the records, so a smaller full radius cannot lower them: 300 frames
    /// leave the radius where it started. The pool term at 0.95 lowers it by one after 30
    /// frames, as before.
    #[test]
    fn a_record_term_a_smaller_radius_cannot_lower_keeps_the_radius() {
        let mut r = RadiusRule::new(DEFAULTS);
        let record = PressureTerms {
            pool: 0.3,
            record: 57_777.0 / 63_550.0,
            reserved_records: 63_550,
        };
        assert!(record.record > 0.909 && record.record < 0.91);
        for _ in 0..300 {
            assert_eq!(r.step(record), None);
        }
        assert_eq!(r.r_full(), 16);
        let full = PressureTerms {
            pool: 0.95,
            record: 0.5,
            reserved_records: 63_550,
        };
        for _ in 0..29 {
            assert_eq!(r.step(full), None);
        }
        assert_eq!(r.step(full), Some(15));
    }

    /// A full radius past the LOD radius sets the records: there the record term over the line
    /// with a reservation short of the ball lowers the radius after 30 frames, and a reservation
    /// that holds the ball does not.
    #[test]
    fn a_record_term_a_smaller_radius_lowers_lowers_it() {
        let wide = Residency {
            r_full: 20,
            r_lod: 12,
            hysteresis: 1,
            clip: None,
        };
        let need = records_for(wide, 20);
        assert!(records_for(wide, 19) < need);
        let short = PressureTerms {
            pool: 0.3,
            record: 0.95,
            reserved_records: need - 1,
        };
        let mut r = RadiusRule::new(wide);
        for _ in 0..29 {
            assert_eq!(r.step(short), None);
        }
        assert_eq!(r.step(short), Some(19));
        let held = PressureTerms {
            reserved_records: need,
            ..short
        };
        let mut r = RadiusRule::new(wide);
        for _ in 0..300 {
            assert_eq!(r.step(held), None);
        }
    }

    /// The radius falls a chunk after 30 frames above 0.9, not before, and not below the
    /// floor; it rises a chunk after 300 frames below 0.7, not past the configured radius; a
    /// frame between the lines restarts both counts.
    #[test]
    fn the_radius_follows_the_pressure_between_its_floor_and_the_configured_radius() {
        let mut r = RadiusRule::new(Residency {
            r_full: 8,
            ..DEFAULTS
        });
        for _ in 0..29 {
            assert_eq!(r.step(pool(0.95)), None);
        }
        assert_eq!(r.step(pool(0.95)), Some(7));
        assert_eq!(
            r.step(pool(0.95)),
            None,
            "the count restarts after a change"
        );
        for _ in 0..28 {
            assert_eq!(r.step(pool(0.95)), None);
        }
        assert_eq!(r.step(pool(0.95)), Some(6));
        for _ in 0..100 {
            assert_eq!(r.step(pool(1.0)), None, "6 is the floor");
        }
        for _ in 0..299 {
            assert_eq!(r.step(pool(0.5)), None);
        }
        assert_eq!(
            r.step(pool(0.8)),
            None,
            "a frame between the lines restarts the count"
        );
        for _ in 0..299 {
            assert_eq!(r.step(pool(0.5)), None);
        }
        assert_eq!(r.step(pool(0.5)), Some(7));
        for _ in 0..299 {
            assert_eq!(r.step(pool(0.5)), None);
        }
        assert_eq!(r.step(pool(0.5)), Some(8));
        for _ in 0..1000 {
            assert_eq!(r.step(pool(0.0)), None, "8 is the configured radius");
        }
        // A configured radius under the floor is its own floor.
        let mut small = RadiusRule::new(Residency {
            r_full: 4,
            ..DEFAULTS
        });
        for _ in 0..100 {
            assert_eq!(small.step(pool(1.0)), None);
        }
    }

    /// A deferral extends a streak, an empty sync counts, a sync with none ends it, and a
    /// streak open at the end counts toward the longest.
    #[test]
    fn deferral_streaks_count_empty_syncs_and_an_open_end() {
        let mut d = Deferrals::default();
        assert_eq!(d.note(3, false, [0.91, 0.91, 0.6]), None);
        assert_eq!(d.note(5, true, [0.95, 0.95, 0.5]), None);
        assert_eq!(d.note(0, false, [0.8, 0.8, 0.5]), Some(2));
        assert_eq!(d.note(0, false, [0.8, 0.8, 0.5]), None);
        for _ in 0..3 {
            d.note(1, false, [0.92, 0.92, 0.7]);
        }
        assert_eq!((d.chunks, d.syncs, d.empty), (11, 5, 1));
        assert_eq!(d.low, [0.91, 0.91, 0.5]);
        assert_eq!(d.high, [0.95, 0.95, 0.7]);
        assert_eq!(
            (d.streak, d.longest),
            (3, 3),
            "the open streak is the longest"
        );
    }
}
