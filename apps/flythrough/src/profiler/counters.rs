//! Counters beside the timings (ADR-0092): one value a frame per name, read from what the
//! frame loop already holds (the stream's events, the sync's stats, the queue's stats, the
//! light list, the entities). [`super::counter`] files a value for the frame in flight; the
//! collector keeps it on that frame's [`super::FrameRecord`], so the counters ride the same
//! ring as the scopes, and the Chrome trace writes each as a `C` event. The frame's
//! allocations ([`super::alloc`]) read as two more counters, [`ALLOCATIONS`] and
//! [`ALLOCATED_BYTES`], from the record's own count. Every name has a row in
//! [`super::names`].

use super::{Dump, FrameRecord};

/// Chunks the streamer delivered this frame.
pub const CHUNKS_IN: &str = "stream: chunks in";
/// Chunks the streamer evicted this frame.
pub const CHUNKS_OUT: &str = "stream: chunks out";
/// Chunks whose record the frame's sync wrote.
pub const CHUNKS_UPLOADED: &str = "mirror sync: chunks uploaded";
/// Full bricks the frame's sync wrote.
pub const BRICKS_UPLOADED: &str = "mirror sync: bricks uploaded";
/// Bytes the frame's sync copied into the mirror.
pub const BYTES_UPLOADED: &str = "mirror sync: bytes uploaded";
/// The live light queue's depth.
pub const QUEUE_DEPTH: &str = "light queue: depth";
/// Lights in the frame's light list.
pub const LIGHTS: &str = "frame lights";
/// Entities placed in the world.
pub const ENTITIES: &str = "entities";
/// The frame's allocations, from [`FrameRecord::allocs`].
pub const ALLOCATIONS: &str = "allocations";
/// The bytes those allocations asked for.
pub const ALLOCATED_BYTES: &str = "allocated bytes";

/// One counter's value in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Counter {
    pub name: &'static str,
    pub value: f64,
}

/// A counter over a dump's frames: its value in the newest frame that has it, and the most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub name: &'static str,
    pub last: f64,
    pub max: f64,
}

/// Files `value` as the frame in flight's `name`; a second value in the same frame replaces
/// the first.
pub fn set(frame: &mut Vec<Counter>, name: &'static str, value: f64) {
    match frame.iter_mut().find(|c| c.name == name) {
        Some(c) => c.value = value,
        None => frame.push(Counter { name, value }),
    }
}

/// The frame's counters: those filed for it, then its allocations when it has a count.
pub fn of(frame: &FrameRecord) -> impl Iterator<Item = Counter> + '_ {
    let allocs = frame.allocs.into_iter().flat_map(|a| {
        [
            Counter {
                name: ALLOCATIONS,
                value: a.count as f64,
            },
            Counter {
                name: ALLOCATED_BYTES,
                value: a.bytes as f64,
            },
        ]
    });
    frame.counters.iter().copied().chain(allocs)
}

/// Each counter in `dump`'s frames, in the order first seen: its newest value and its most.
pub fn readings(dump: &Dump) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    for f in &dump.frames {
        for c in of(f) {
            match out.iter_mut().find(|r| r.name == c.name) {
                Some(r) => {
                    r.last = c.value;
                    r.max = r.max.max(c.value);
                }
                None => out.push(Reading {
                    name: c.name,
                    last: c.value,
                    max: c.value,
                }),
            }
        }
    }
    out
}

/// The stream's counters for the frame: the chunks its poll delivered and evicted.
pub fn stream(loaded: usize, evicted: usize) {
    super::counter(CHUNKS_IN, loaded as f64);
    super::counter(CHUNKS_OUT, evicted as f64);
}

/// The frame's counters after its sync and its queue step: the sync's uploads, the queue's
/// depth (when a live queue has stats) and the entities placed.
pub fn frame(
    sync: &svet_render::SyncStats,
    queue: Option<&svet_render::bake::QueueStats>,
    entities: usize,
) {
    super::counter(CHUNKS_UPLOADED, sync.chunks as f64);
    super::counter(BRICKS_UPLOADED, sync.bricks as f64);
    super::counter(BYTES_UPLOADED, sync.bytes as f64);
    if let Some(q) = queue {
        super::counter(QUEUE_DEPTH, q.depth as f64);
    }
    super::counter(ENTITIES, entities as f64);
}

/// The names [`stream`], [`frame`], the light list's call and [`of`] file, for the table's test.
pub const ALL: [&str; 10] = [
    CHUNKS_IN,
    CHUNKS_OUT,
    CHUNKS_UPLOADED,
    BRICKS_UPLOADED,
    BYTES_UPLOADED,
    QUEUE_DEPTH,
    LIGHTS,
    ENTITIES,
    ALLOCATIONS,
    ALLOCATED_BYTES,
];

#[cfg(test)]
mod tests {
    use super::{ALL, Counter, readings, set};
    use crate::profiler::alloc::Allocs;
    use crate::profiler::names::{Kind, lookup};
    use crate::profiler::{Dump, FrameRecord};

    #[test]
    fn every_counter_has_a_counter_row() {
        for n in ALL {
            assert_eq!(lookup(n).map(|r| r.kind), Some(Kind::Counter), "{n}");
        }
    }

    #[test]
    fn a_second_value_in_a_frame_replaces_the_first() {
        let mut f = Vec::new();
        set(&mut f, "a", 1.0);
        set(&mut f, "b", 2.0);
        set(&mut f, "a", 3.0);
        assert_eq!(
            f,
            [
                Counter {
                    name: "a",
                    value: 3.0
                },
                Counter {
                    name: "b",
                    value: 2.0
                }
            ]
        );
    }

    /// The allocations read as counters from the record's count; a frame without one has none.
    #[test]
    fn the_allocations_read_as_two_counters() {
        let frame = |allocs| FrameRecord {
            index: 0,
            start_ns: 0,
            end_ns: 1,
            scopes: Vec::new(),
            gpu_ms: None,
            bake_gpu_ms: None,
            allocs,
            counters: Vec::new(),
        };
        let dump = Dump {
            frames: vec![
                frame(Some(Allocs {
                    count: 9,
                    bytes: 900,
                })),
                frame(Some(Allocs {
                    count: 4,
                    bytes: 64,
                })),
                frame(None),
            ],
            ..Dump::default()
        };
        let r: Vec<(&str, f64, f64)> = readings(&dump)
            .iter()
            .map(|r| (r.name, r.last, r.max))
            .collect();
        assert_eq!(
            r,
            [("allocations", 4.0, 9.0), ("allocated bytes", 64.0, 900.0)]
        );
    }
}
