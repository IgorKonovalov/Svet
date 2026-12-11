//! The streamed world's frame budget: the radius rule over the mirror's pressure, the
//! deferral streaks and the streamer with its readings.

use std::collections::HashMap;
use svet_render::GpuWorld;
use svet_runtime::streaming::{Deferrals, RadiusRule};

use crate::report::SyncSeries;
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
    /// Milliseconds since start at each `update` call, `tick_ms[t - 1]` for tick `t`; the
    /// ticks before the stream was made read 0.
    pub(crate) tick_ms: Vec<f64>,
    /// Chunks loaded full and not yet mirrored, with the tick that first wanted them.
    pub(crate) awaiting: HashMap<ChunkCoord, u64>,
    /// Wanted-to-mirrored latency of each chunk mirrored full, in milliseconds.
    pub(crate) latency_ms: Vec<f64>,
    /// While `Some` (the autopilot's flight sets it): the clip chunks inserted and not yet
    /// mirrored, each with its wanted tick and its wanted-to-inserted latency in milliseconds.
    pub(crate) clip_awaiting: Option<HashMap<ClipCoord, (u64, f64)>>,
    /// The clip chunks mirrored while [`Stream::clip_awaiting`] is set, in order: each with
    /// its wanted-to-inserted and wanted-to-mirrored latency in milliseconds.
    pub(crate) clip_latency_ms: Vec<(ClipCoord, f64, f64)>,
    /// Render-thread CPU of `update + poll + sync`, per frame.
    pub(crate) cpu_ms: Vec<f64>,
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
/// and the syncs' slot-image counters summed (used, edited, other flags, field).
#[derive(Debug, Default)]
pub(crate) struct ExitTally {
    pub(crate) first_ms: Option<f64>,
    pub(crate) latency_from: usize,
    pub(crate) fill: [Option<[u64; 2]>; 2],
    pub(crate) images: [u64; 4],
}

impl ExitTally {
    pub(crate) fn note_sync(&mut self, s: &svet_render::SyncStats) {
        let add = [
            s.images_used,
            s.images_edited,
            s.images_other_flags,
            s.images_field,
        ];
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
        let [used, edited, flags, field] = self.images;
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
            "streaming: mirror images ({packing}): made {}, used {used}, refused by the cap {}, dropped as edited {edited}, other flags {flags}, field {field}; held peak {} B of the cap {cap} B (now {} B); the workers a chunk: image mean {:.1} us over {} images, {masks}",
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
        Stream {
            residency,
            rule: RadiusRule::new(streamer.config().residency),
            radius_changes: 0,
            deferrals: Deferrals::default(),
            tick_ms: vec![0.0; streamer.ticks() as usize],
            streamer,
            awaiting: HashMap::new(),
            latency_ms: Vec::new(),
            clip_awaiting: None,
            clip_latency_ms: Vec::new(),
            cpu_ms: Vec::new(),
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

    /// The streamer's poll: every finished chunk inserted, demotions and evictions done.
    pub(crate) fn poll(&mut self) -> svet_world::StreamEvents {
        self.streamer.poll(&mut self.residency)
    }

    /// Records every chunk `loaded` full with its wanted tick, and moves the ones the mirror
    /// now holds full into `latency_ms`.
    pub(crate) fn track(&mut self, ev: &svet_world::StreamEvents, mirror: &GpuWorld) {
        let tick = self.streamer.ticks();
        let now_ms = self.tick_ms.last().copied().unwrap_or(0.0);
        let full = ev.loaded.iter().filter(|(_, t)| *t == Tier::Full);
        for (&(c, _), &lat) in full.zip(&ev.latency_ticks) {
            self.awaiting.insert(c, tick.saturating_sub(u64::from(lat)));
        }
        let tick_ms = &self.tick_ms;
        let at_tick = |t: u64| {
            tick_ms
                .get(t.max(1) as usize - 1)
                .copied()
                .unwrap_or(now_ms)
        };
        if let Some(clip) = self.clip_awaiting.as_mut() {
            for (&at, &lat) in ev.clip_loaded.iter().zip(&ev.clip_latency_ticks) {
                let wanted = tick.saturating_sub(u64::from(lat));
                clip.insert(at, (wanted, now_ms - at_tick(wanted)));
            }
            for at in &ev.clip_evicted {
                clip.remove(at);
            }
            // Polled every `CLIP_POLL_TICKS` ticks: a poll walks every chunk still waiting.
            let done = &mut self.clip_latency_ms;
            clip.retain(|&at, &mut (wanted, inserted)| {
                if !tick.is_multiple_of(CLIP_POLL_TICKS) {
                    return true;
                }
                let mirrored = svet_render::debug::clip_mirrored(mirror, at);
                if mirrored {
                    done.push((at, inserted, now_ms - at_tick(wanted)));
                }
                !mirrored
            });
        }
        let latency = &mut self.latency_ms;
        self.awaiting.retain(|&c, &mut wanted| {
            if mirror.is_mirrored(c) && !mirror.is_lod(c) {
                latency.push(now_ms - at_tick(wanted));
                false
            } else {
                true
            }
        });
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

    /// `--walk` and `G` refuse walk mode alike while streaming; the bounded level allows it.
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
                images_field: 0,
                ..Default::default()
            });
        }
        assert_eq!(t.images, [11, 2, 1, 0]);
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
            "streaming: mirror images (workers): made 4, used 11, refused by the cap 3, dropped as edited 2, other flags 1, field 0; held peak 4096 B of the cap 65536 B (now 0 B); the workers a chunk: image mean 2.0 us over 4 images, masks mean 100.0 us, verdict mean 5.0 us over 10 chunks"
        );
        assert!(
            t.images_line(svet_render::Packing::Inline, hook, 1, None)
                .contains("(inline)")
        );
    }
}
