//! The streamed world's frame budget: the radius rule over the mirror's pressure, the
//! deferral streaks and the streamer with its readings.

use std::collections::{HashMap, VecDeque};
use svet_render::GpuWorld;
use svet_runtime::streaming::{Deferrals, RadiusRule};

use crate::report::SyncSeries;
use crate::run::hud_state::RUN_SERIES_FRAMES;
use svet_world::{ChunkCoord, Streamer, lod::ClipCoord, stream::Tier};

/// The pool size a streaming device's limits are requested for; capped at the adapter.
pub(crate) const STREAM_POOL_BYTES: u64 = 2 << 30;

/// Default mirror upload budget per frame.
pub(crate) const SYNC_BUDGET_MIB: u64 = 2;

/// Default mirror sync time per frame on a streamed world, in milliseconds (`--sync-ms`;
/// ADR-0089): selection and upload stop between chunks once it is spent, the rest pending
/// nearest first.
pub(crate) const SYNC_MS: u64 = 6;

/// Syncs the per-second `sync:` line keeps: past this, its newest.
pub(crate) const SYNC_LINE_SYNCS: usize = 4096;

/// The ticks between two reads of which awaited clip chunks the mirror holds
/// ([`Stream::clip_awaiting`]): a wanted-to-mirrored latency is late by up to this many ticks.
pub(crate) const CLIP_POLL_TICKS: u64 = 8;

/// The streaming state of the default mode.
pub(crate) struct Stream {
    pub(crate) streamer: Streamer,
    /// The world's residency handle: the streamer writes residency only through it.
    pub(crate) residency: svet_world::Residency,
    /// The full radius under mirror pressure, and the changes it made.
    pub(crate) rule: RadiusRule,
    pub(crate) radius_changes: u32,
    /// Chunks the mirror deferred for space, and the streaks of syncs that deferred.
    pub(crate) deferrals: Deferrals,
    /// Bounded (`<= RUN_SERIES_FRAMES`) ring of milliseconds since start at each `update` call;
    /// `tick_ms_base` is the 0-based index of `tick_ms[0]` (`tick_ms_at(t)` looks up tick `t`).
    pub(crate) tick_ms: VecDeque<f64>,
    pub(crate) tick_ms_base: u64,
    /// Chunks loaded full and not yet mirrored, with the tick that first wanted them.
    pub(crate) awaiting: HashMap<ChunkCoord, u64>,
    /// Bounded (`<= RUN_SERIES_FRAMES`) wanted-to-mirrored latency of each chunk mirrored full,
    /// in milliseconds, and total older items evicted from the front.
    pub(crate) latency_ms: VecDeque<f64>,
    pub(crate) latency_dropped: usize,
    /// While `Some` (the autopilot's flight sets it): the clip chunks inserted and not yet
    /// mirrored, each with its wanted tick and its wanted-to-inserted latency in milliseconds.
    pub(crate) clip_awaiting: Option<HashMap<ClipCoord, (u64, f64)>>,
    /// Bounded (`<= RUN_SERIES_FRAMES`) clip chunks mirrored while [`Stream::clip_awaiting`] is
    /// set, in order: each with its wanted-to-inserted and wanted-to-mirrored latency in ms.
    pub(crate) clip_latency_ms: VecDeque<(ClipCoord, f64, f64)>,
    /// Bounded (`<= RUN_SERIES_FRAMES`) render-thread CPU of `update + poll + sync`, per frame.
    pub(crate) cpu_ms: VecDeque<f64>,
    /// The last frame's `update`, `poll`, `apply_events` and `sync` CPU in milliseconds.
    pub(crate) stages_ms: [f64; 4],
    /// The last frame's light extraction inside `sync` (`SyncStats::light_us`), in
    /// milliseconds, its ranges evicted and refused, and how long the oldest chunk inside the
    /// light radius has waited for its range, in milliseconds.
    pub(crate) light_ms: f64,
    pub(crate) light_evicted: u64,
    pub(crate) light_refused: u64,
    pub(crate) light_wait_ms: f64,
    /// The last frame's sync, `None` when it failed.
    pub(crate) last_sync: Option<svet_render::SyncStats>,
    /// The syncs since the last `sync:` line ([`SYNC_LINE_SYNCS`] kept), and that line's time in
    /// milliseconds since start and frame.
    pub(crate) sync_line: SyncSeries,
    pub(crate) sync_line_ms: f64,
    pub(crate) sync_line_frame: u32,
    pub(crate) full_residency: bool,
    pub(crate) workers: usize,
    /// The workers' slot images for the mirror (ADR-0056): `--mirror-pack`'s switch, which
    /// its key flips with the mirror's.
    pub(crate) images: svet_render::ImageHook,
    /// The streamer's counters as `stream_step` last read them, once a frame: what the
    /// autopilot and the HUD read after it (and the autopilot's settle, before it, a frame
    /// late). `None` before the first step.
    pub(crate) stats: Option<svet_world::stream::StreamStats>,
    /// The exit's `streaming:` lines' readings.
    pub(crate) tally: ExitTally,
}

/// The seconds after the first world frame at which [`ExitTally`] reads the fill.
pub(crate) const FILL_AT_S: [f64; 2] = [5.0, 15.0];

/// What the exit's `streaming:` lines read beyond the `frames:` line: when the first world
/// frame ran (milliseconds since start) and how many latencies `Stream::latency_ms` held
/// then, the chunks resident full in the world and mirrored full at [`FILL_AT_S`] after it,
/// and the syncs' slot-image counters summed (used, edited, other flags).
#[derive(Debug, Default)]
pub(crate) struct ExitTally {
    pub(crate) first_ms: Option<f64>,
    pub(crate) latency_from: usize,
    pub(crate) fill: [Option<[u64; 2]>; 2],
    pub(crate) images: [u64; 3],
}

impl ExitTally {
    pub(crate) fn note_sync(&mut self, s: &svet_render::SyncStats) {
        let add = [s.images_used, s.images_edited, s.images_other_flags];
        for (t, a) in self.images.iter_mut().zip(add) {
            *t += a;
        }
    }

    /// The fill sample due at `now_ms` (the first unread of [`FILL_AT_S`] whose time has
    /// come), `None` before the first frame or with none due.
    pub(crate) fn fill_due(&self, now_ms: f64) -> Option<usize> {
        let first = self.first_ms?;
        (0..FILL_AT_S.len())
            .find(|&k| self.fill[k].is_none() && now_ms - first >= FILL_AT_S[k] * 1e3)
    }

    /// The residency line: the wanted-to-mirrored latency of the chunks mirrored full after
    /// the first frame and since the start (p95 and max), and the fill at [`FILL_AT_S`].
    pub(crate) fn residency_line(&self, latency_ms: &[f64]) -> String {
        let lat = |v: &[f64]| {
            if v.is_empty() {
                return "n/a over 0 chunks".to_owned();
            }
            let mut v = v.to_vec();
            format!(
                "p95 {:.0} ms, max {:.0} ms over {} chunks",
                crate::percentile(&mut v, 95.0),
                crate::percentile(&mut v, 100.0),
                v.len()
            )
        };
        let after = latency_ms.get(self.latency_from..).unwrap_or(&[]);
        let fill = FILL_AT_S
            .iter()
            .zip(self.fill)
            .map(|(s, f)| match f {
                Some([full, mirrored]) => format!("at {s:.0} s {full} full, {mirrored} mirrored"),
                None => format!("at {s:.0} s n/a"),
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "streaming: residency latency wanted to mirrored after the first frame {}, since the start {}; fill after the first frame {fill}",
            lat(after),
            lat(latency_ms)
        )
    }

    /// The slot-image line: the packing, the hook's counters `hook` against its `cap`, the
    /// syncs' summed counters, and the stream workers' time a chunk for the image (over the
    /// images made) and, from the live queue's `queue` counters, for the masks and the verdict.
    pub(crate) fn images_line(
        &self,
        packing: svet_render::Packing,
        hook: svet_render::ImageHookStats,
        cap: usize,
        queue: Option<&svet_render::bake::QueueStats>,
    ) -> String {
        let [used, edited, flags] = self.images;
        let mean = |ns: u64, n: u64| ns as f64 / n.max(1) as f64 / 1e3;
        let masks = queue.map_or_else(
            || "masks n/a".to_owned(),
            |q| {
                format!(
                    "masks mean {:.1} us, verdict mean {:.1} us over {} chunks",
                    mean(q.hook_ns, q.hook_chunks),
                    mean(q.seal_ns, q.hook_chunks),
                    q.hook_chunks
                )
            },
        );
        let packing = match packing {
            svet_render::Packing::Inline => "inline",
            svet_render::Packing::Workers => "workers",
        };
        format!(
            "streaming: mirror images ({packing}): made {}, used {used}, refused by the cap {}, dropped as edited {edited}, other flags {flags}; held peak {} B of the cap {cap} B (now {} B); the workers a chunk: image mean {:.1} us over {} images, {masks}",
            hook.made,
            hook.refused,
            hook.peak_bytes,
            hook.held_bytes,
            mean(hook.ns, hook.made),
            hook.made
        )
    }
}

impl Stream {
    /// A stream over `streamer`, writing residency through `residency`, with `workers`
    /// generation workers and the workers' `images`: the radius rule at its configured
    /// `r_full`, and every reading empty.
    pub(crate) fn new(
        streamer: Streamer,
        residency: svet_world::Residency,
        workers: usize,
        images: svet_render::ImageHook,
    ) -> Self {
        let init_ticks = streamer.ticks();
        let kept_ticks = (init_ticks as usize).min(RUN_SERIES_FRAMES);
        Stream {
            residency,
            rule: RadiusRule::new(streamer.config().residency),
            radius_changes: 0,
            deferrals: Deferrals::default(),
            tick_ms: VecDeque::from(vec![0.0; kept_ticks]),
            tick_ms_base: init_ticks - kept_ticks as u64,
            streamer,
            awaiting: HashMap::new(),
            latency_ms: VecDeque::new(),
            latency_dropped: 0,
            clip_awaiting: None,
            clip_latency_ms: VecDeque::new(),
            cpu_ms: VecDeque::new(),
            stages_ms: [0.0; 4],
            light_ms: 0.0,
            light_evicted: 0,
            light_refused: 0,
            light_wait_ms: 0.0,
            last_sync: None,
            sync_line: SyncSeries::with_capacity(SYNC_LINE_SYNCS),
            sync_line_ms: 0.0,
            sync_line_frame: 0,
            full_residency: false,
            workers,
            images,
            stats: None,
            tally: ExitTally::default(),
        }
    }

    /// Appends one `update` tick timestamp in ms, keeping at most [`RUN_SERIES_FRAMES`] newest.
    pub(crate) fn push_tick_ms(&mut self, ms: f64) {
        if self.tick_ms.len() >= RUN_SERIES_FRAMES {
            self.tick_ms.pop_front();
            self.tick_ms_base += 1;
        }
        self.tick_ms.push_back(ms);
    }

    /// Timestamp in ms of 1-based tick `t` (`tick_ms[t - 1]`), or `None` if evicted or in future.
    pub(crate) fn tick_ms_at(&self, t: u64) -> Option<f64> {
        let idx = t.max(1) - 1;
        let off = usize::try_from(idx.checked_sub(self.tick_ms_base)?).ok()?;
        self.tick_ms.get(off).copied()
    }

    /// Latest recorded tick timestamp in ms, if any.
    pub(crate) fn last_tick_ms(&self) -> Option<f64> {
        self.tick_ms.back().copied()
    }

    /// Time in ms since `oldest_wait` sync ticks ago (`0.0` when `oldest_wait == 0` or beyond
    /// the retained [`RUN_SERIES_FRAMES`] window).
    pub(crate) fn light_wait_for(&self, oldest_wait: usize) -> f64 {
        let n = self.tick_ms.len();
        if oldest_wait > 0 && oldest_wait < n {
            self.tick_ms[n - 1] - self.tick_ms[n - 1 - oldest_wait]
        } else {
            0.0
        }
    }

    /// Appends one frame's streaming CPU time in ms, keeping at most [`RUN_SERIES_FRAMES`] newest.
    pub(crate) fn push_cpu_ms(&mut self, ms: f64) {
        if self.cpu_ms.len() >= RUN_SERIES_FRAMES {
            self.cpu_ms.pop_front();
        }
        self.cpu_ms.push_back(ms);
    }

    /// Latest frame's streaming CPU time in ms, if any.
    pub(crate) fn last_cpu_ms(&self) -> Option<f64> {
        self.cpu_ms.back().copied()
    }

    /// Appends one wanted-to-mirrored full-chunk latency in ms, keeping at most
    /// [`RUN_SERIES_FRAMES`] newest and shifting `tally.latency_from` on front eviction.
    pub(crate) fn push_latency_ms(&mut self, ms: f64) {
        if self.latency_ms.len() >= RUN_SERIES_FRAMES {
            self.latency_ms.pop_front();
            self.latency_dropped += 1;
            self.tally.latency_from = self.tally.latency_from.saturating_sub(1);
        }
        self.latency_ms.push_back(ms);
    }

    /// Cumulative latencies pushed since stream start (`latency_dropped + latency_ms.len()`).
    pub(crate) fn total_latencies(&self) -> usize {
        self.latency_dropped + self.latency_ms.len()
    }

    /// Retained latencies pushed after cumulative count `from`.
    pub(crate) fn latencies_since(&self, from: usize) -> Vec<f64> {
        let start = from
            .saturating_sub(self.latency_dropped)
            .min(self.latency_ms.len());
        self.latency_ms.range(start..).copied().collect()
    }

    /// Formats [`ExitTally::residency_line`] over the retained [`RUN_SERIES_FRAMES`] latency ring.
    pub(crate) fn residency_line(&self) -> String {
        let all: Vec<f64> = self.latency_ms.iter().copied().collect();
        self.tally.residency_line(&all)
    }

    /// Appends one clip-chunk latency tuple, keeping at most [`RUN_SERIES_FRAMES`] newest.
    pub(crate) fn push_clip_latency(&mut self, item: (ClipCoord, f64, f64)) {
        if self.clip_latency_ms.len() >= RUN_SERIES_FRAMES {
            self.clip_latency_ms.pop_front();
        }
        self.clip_latency_ms.push_back(item);
    }

    /// The streamer's poll: every finished chunk inserted, demotions and evictions done.
    pub(crate) fn poll(&mut self) -> svet_world::StreamEvents {
        self.streamer.poll(&mut self.residency)
    }

    /// Records every chunk `loaded` full with its wanted tick, and moves the ones the mirror
    /// now holds full into `latency_ms`.
    pub(crate) fn track(&mut self, ev: &svet_world::StreamEvents, mirror: &GpuWorld) {
        let tick = self.streamer.ticks();
        let now_ms = self.last_tick_ms().unwrap_or(0.0);
        let full = ev.loaded.iter().filter(|(_, t)| *t == Tier::Full);
        for (&(c, _), &lat) in full.zip(&ev.latency_ticks) {
            self.awaiting.insert(c, tick.saturating_sub(u64::from(lat)));
        }
        let tick_ms = &self.tick_ms;
        let tick_base = self.tick_ms_base;
        let at_tick = |t: u64| {
            t.max(1)
                .checked_sub(1 + tick_base)
                .and_then(|off| usize::try_from(off).ok())
                .and_then(|off| tick_ms.get(off).copied())
                .unwrap_or(now_ms)
        };
        let mut new_clips = Vec::new();
        if let Some(clip) = self.clip_awaiting.as_mut() {
            for (&at, &lat) in ev.clip_loaded.iter().zip(&ev.clip_latency_ticks) {
                let wanted = tick.saturating_sub(u64::from(lat));
                clip.insert(at, (wanted, now_ms - at_tick(wanted)));
            }
            for at in &ev.clip_evicted {
                clip.remove(at);
            }
            // Polled every `CLIP_POLL_TICKS` ticks: a poll walks every chunk still waiting.
            clip.retain(|&at, &mut (wanted, inserted)| {
                if !tick.is_multiple_of(CLIP_POLL_TICKS) {
                    return true;
                }
                let mirrored = mirror.clip_mirrored(at);
                if mirrored {
                    new_clips.push((at, inserted, now_ms - at_tick(wanted)));
                }
                !mirrored
            });
        }
        let mut new_latencies = Vec::new();
        self.awaiting.retain(|&c, &mut wanted| {
            if mirror.is_mirrored(c) && !mirror.is_lod(c) {
                new_latencies.push(now_ms - at_tick(wanted));
                false
            } else {
                true
            }
        });
        for item in new_clips {
            self.push_clip_latency(item);
        }
        for ms in new_latencies {
            self.push_latency_ms(ms);
        }
    }

    /// Marks the first world frame drawn at `at_ms` since start: the fill's clock starts there
    /// and the latencies held so far are the start's.
    pub(crate) fn mark_first_frame(&mut self, at_ms: f64) {
        self.tally.first_ms = Some(at_ms);
        self.tally.latency_from = self.latency_ms.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use crate::cave::CaveSource;

    use crate::RESIDENCY;

    use svet_world::{ChunkCoord, StreamConfig, Streamer, persist::PersistConfig};

    use crate::autopilot::NearRing;
    use crate::edits::ball;

    /// The unready-near ring follows the streamer's `r_full`: with chunks within 10 of the
    /// camera ready, the ring at the default 16 (offsets within 14) finds one unready; after the
    /// pressure rule's `set_radii` lowers `r_full` to 12, the recomputed ring (within 10) finds
    /// none, and a repeated radius recomputes nothing.
    #[test]
    fn the_unready_ring_is_recomputed_on_set_radii() {
        let mut streamer = Streamer::new(
            Arc::new(CaveSource::unbounded(1)),
            StreamConfig {
                residency: RESIDENCY,
                workers: 1,
                persist: PersistConfig::default(),
            },
        );
        let mut ring = NearRing::new(streamer.config().residency.r_full);
        assert_eq!(ring.offsets, ball(14 * 14));
        let cam = ChunkCoord([3, -2, 5]);
        let ready = |c: ChunkCoord| {
            (0..3)
                .map(|k| i64::from(c.0[k] - cam.0[k]).pow(2))
                .sum::<i64>()
                <= 100
        };
        assert!(ring.unready(cam, ready));
        streamer.set_radii(12, RESIDENCY.r_lod);
        ring.follow(streamer.config().residency.r_full);
        assert_eq!(ring.recomputes, 1);
        assert_eq!(ring.r_full, 12);
        assert_eq!(ring.offsets, ball(10 * 10));
        assert!(!ring.unready(cam, ready));
        ring.follow(streamer.config().residency.r_full);
        assert_eq!(ring.recomputes, 1);
    }

    /// The exit's `streaming:` lines: no fill is due before the first frame; after it at
    /// 1000 ms the 5 s sample falls due at 6000 ms and not before, the 15 s one at 16000 ms;
    /// the latency splits at the first frame's index; the syncs' image counters sum; the
    /// workers' means divide by the images made and the hook's chunks.
    #[test]
    fn the_streaming_lines_name_the_fill_latency_and_the_image_counters() {
        let mut t = ExitTally::default();
        assert_eq!(t.fill_due(1e6), None, "no fill before the first frame");
        t.first_ms = Some(1000.0);
        t.latency_from = 2;
        assert_eq!(t.fill_due(5999.0), None);
        assert_eq!(t.fill_due(6000.0), Some(0));
        t.fill[0] = Some([120, 100]);
        assert_eq!(t.fill_due(15_999.0), None);
        assert_eq!(t.fill_due(16_000.0), Some(1));
        let line = t.residency_line(&[900.0, 800.0, 10.0, 30.0, 20.0]);
        assert_eq!(
            line,
            "streaming: residency latency wanted to mirrored after the first frame p95 30 ms, max 30 ms over 3 chunks, since the start p95 900 ms, max 900 ms over 5 chunks; fill after the first frame at 5 s 120 full, 100 mirrored, at 15 s n/a"
        );
        for k in 0..2u64 {
            t.note_sync(&svet_render::SyncStats {
                images_used: 5 + k,
                images_edited: 1,
                images_other_flags: k,
                ..Default::default()
            });
        }
        assert_eq!(t.images, [11, 2, 1]);
        let hook = svet_render::ImageHookStats {
            made: 4,
            refused: 3,
            held_bytes: 0,
            peak_bytes: 4096,
            ns: 8_000,
        };
        let queue = svet_render::bake::QueueStats {
            hook_chunks: 10,
            hook_ns: 1_000_000,
            seal_ns: 50_000,
            ..Default::default()
        };
        assert_eq!(
            t.images_line(svet_render::Packing::Workers, hook, 65_536, Some(&queue)),
            "streaming: mirror images (workers): made 4, used 11, refused by the cap 3, dropped as edited 2, other flags 1; held peak 4096 B of the cap 65536 B (now 0 B); the workers a chunk: image mean 2.0 us over 4 images, masks mean 100.0 us, verdict mean 5.0 us over 10 chunks"
        );
        assert!(
            t.images_line(svet_render::Packing::Inline, hook, 1, None)
                .contains("(inline)")
        );
    }

    /// Plan 0218 Phase 4: feeding `100_000` frames into `Stream` keeps `tick_ms`, `latency_ms`,
    /// `clip_latency_ms` and `cpu_ms` bounded to `<= RUN_SERIES_FRAMES` (`65_536`) while
    /// retaining the newest entries and accurate tick-index lookup.
    #[test]
    fn stream_telemetry_rings_stay_bounded_at_run_series_frames_after_100k_frames() {
        let table = svet_world::MaterialTable::new();
        let world = svet_world::World::new(&table);
        let (_writer, residency) = world.into_writer();
        let streamer = Streamer::new(
            Arc::new(CaveSource::unbounded(1)),
            StreamConfig {
                residency: RESIDENCY,
                workers: 1,
                persist: PersistConfig::default(),
            },
        );
        let mut stream = Stream::new(
            streamer,
            residency,
            1,
            svet_render::ImageHook::new(&table, svet_render::Packing::Inline, 1 << 16),
        );
        stream.mark_first_frame(0.0);
        let clip_coord = ClipCoord::new(1, [0, 0, 0]);
        for i in 0..100_000usize {
            let v = i as f64;
            stream.push_tick_ms(v);
            stream.push_cpu_ms(v * 0.1);
            stream.push_latency_ms(v + 1.0);
            stream.push_clip_latency((clip_coord, v, v + 2.0));
            if i == 50_000 {
                stream.mark_first_frame(v);
            }
        }
        assert_eq!(stream.tick_ms.len(), RUN_SERIES_FRAMES);
        assert_eq!(stream.cpu_ms.len(), RUN_SERIES_FRAMES);
        assert_eq!(stream.latency_ms.len(), RUN_SERIES_FRAMES);
        assert_eq!(stream.clip_latency_ms.len(), RUN_SERIES_FRAMES);
        assert_eq!(stream.last_tick_ms(), Some(99_999.0));
        assert_eq!(stream.tick_ms_at(100_000), Some(99_999.0));
        assert_eq!(
            stream.tick_ms_at((100_000 - RUN_SERIES_FRAMES + 1) as u64),
            Some((100_000 - RUN_SERIES_FRAMES) as f64)
        );
        assert_eq!(
            stream.tick_ms_at((100_000 - RUN_SERIES_FRAMES) as u64),
            None
        );
        assert_eq!(stream.total_latencies(), 100_000);
        assert_eq!(stream.latencies_since(99_990).len(), 10);
        assert!(stream.residency_line().contains("over 65536 chunks"));
    }
}
