//! The streamed world's answer to the mirror's pressure (ADR-0013): the full radius a
//! [`RadiusRule`] holds between a floor and the configured radius, and the [`Deferrals`] a
//! game counts from its syncs.

use svet_render::GpuWorld;
use svet_world::stream::{Residency, chunks_in_ball};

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

#[cfg(test)]
mod tests {
    use super::*;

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
