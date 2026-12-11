//! The autopilot's steps in the run: the flight, its samples and the report.

use crate::app::{ms_since, peak_rss_bytes};
use crate::autopilot::{
    Autopilot, Leg, PILOT_LEG_SECS, PILOT_LIFT, PILOT_RADIUS, PILOT_REACH, PILOT_SPEED, past_switch,
};
use crate::edits::{center_fixed, edit_line, voxel_of};
use crate::now;
use crate::run::Run;
use crate::run::hud_feed::far_live_bytes;
use crate::run::hud_lines::{belt_line, probe_bytes_line};
use crate::setup::Gfx;
use crate::{chunks_hash, percentile};
use svet_app::Flow;
use svet_render::FRAME_PASSES;
use svet_render::glam::Vec3;
use svet_runtime::streaming::PressureTerms;
use svet_world::{CHUNK_EDGE, EditOp, FIXED_ONE, Mode, stream::Tier};

impl Run {
    /// Moves the camera along the autopilot's legs; returns `Flow::Exit` once it has printed
    /// its readings.
    pub(crate) fn pilot_step(&mut self) -> Flow {
        let (Some(p), Some(stream), Some(gfx)) =
            (self.pilot.as_mut(), self.stream.as_ref(), self.gfx.as_ref())
        else {
            return Flow::Continue;
        };
        let elapsed = (now() - p.leg_start).as_secs_f64();
        match p.leg {
            Leg::Settle => {
                if !stream.full_residency {
                    let st = stream.stats.unwrap_or_else(|| stream.streamer.stats());
                    let pending =
                        (st.in_flight + st.queued) as u64 + gfx.mirror.pending_chunks() as u64;
                    return p.settle.step(false, pending, &self.failure);
                }
                let o = center_fixed(self.fly.camera.position);
                // Outdoors the +x ray may find only sky: the dig then goes straight down to
                // the ground under the spawn.
                let outdoor = self.args.mode.is_outdoor();
                let dir = if outdoor
                    && matches!(
                        self.world.raycast(o, [FIXED_ONE, 0, 0], PILOT_REACH),
                        Ok(None)
                    ) {
                    [0, 0, -FIXED_ONE]
                } else {
                    [FIXED_ONE, 0, 0]
                };
                let op = EditOp::tool_along_ray(
                    &self.world,
                    o,
                    dir,
                    PILOT_REACH,
                    PILOT_RADIUS,
                    Mode::Carve,
                );
                // The dig goes through the server like any op, so the op log holds it; the
                // next tick applies it and `tick_server` hands its result back by seq.
                let Some(net) = self.net.as_ref() else {
                    println!("autopilot: no server in this run; no dig, no return check");
                    p.leg = Leg::Carve(u32::MAX);
                    p.carved = Some(Ok(svet_world::EditResult::default()));
                    return Flow::Continue;
                };
                p.leg = Leg::Carve(net.server.submit(op));
            }
            Leg::Carve(seq) => {
                let Some(carved) = p.carved.take() else {
                    return Flow::Continue;
                };
                let outdoor = self.args.mode.is_outdoor();
                if let Some(net) = self.net.as_ref() {
                    let logged = net
                        .server
                        .ops()
                        .entries()
                        .iter()
                        .any(|e| e.seq() == seq && e.op().is_some());
                    println!("autopilot: op seq {seq} in the server's op log: {logged}");
                }
                match carved {
                    Ok(r) => {
                        println!(
                            "autopilot: {}",
                            edit_line("carved", &r, self.world.materials(), 0.0)
                        );
                        p.touched = r.touched;
                    }
                    Err(e) => println!("autopilot: carve refused, {e}"),
                }
                if p.touched.is_empty() {
                    println!("autopilot: nothing carved within 30 m; no return check");
                }
                p.hash = chunks_hash(&self.world, &p.touched).unwrap_or(0);
                // Outdoors the legs fly 30 m over the spawn, clear of the hills.
                p.origin =
                    self.fly.camera.position + Vec3::Z * if outdoor { PILOT_LIFT } else { 0.0 };
                p.leg = Leg::Out;
                p.leg_start = now();
                p.latency_from = stream.latency_ms.len();
                let st = stream.stats.unwrap_or_else(|| stream.streamer.stats());
                p.generated_at_takeoff = st.generated_chunks;
                p.clip_at_takeoff = st.generated_clip;
                println!("autopilot: flying +x at 10 m/s for 30 s");
            }
            Leg::Out | Leg::Back => {
                let s = elapsed.min(PILOT_LEG_SECS) as f32;
                let along = if p.leg == Leg::Out {
                    s
                } else {
                    PILOT_LEG_SECS as f32 - s
                };
                self.fly.camera.position = p.origin + Vec3::X * (PILOT_SPEED * along);
                self.fly.camera.yaw = if p.leg == Leg::Out {
                    0.0
                } else {
                    std::f32::consts::PI
                };
                self.fly.camera.pitch = 0.0;
                if elapsed >= PILOT_LEG_SECS {
                    if p.leg == Leg::Out {
                        p.leg = Leg::Back;
                        println!("autopilot: flying back for 30 s");
                    } else {
                        self.fly.camera.yaw = 0.0;
                        p.leg = Leg::Return;
                        println!("autopilot: back at the dig; waiting for its chunks");
                    }
                    p.leg_start = now();
                }
            }
            Leg::Return => {
                let back = p.touched.iter().all(|&c| {
                    stream.streamer.tier(c) == Some(Tier::Full)
                        && gfx.mirror.is_mirrored(c)
                        && !gfx.mirror.is_lod(c)
                });
                if back {
                    let hash = chunks_hash(&self.world, &p.touched);
                    let verdict = if hash == Some(p.hash) {
                        "hash match"
                    } else {
                        "hash MISMATCH"
                    };
                    println!("return: {} chunks, {verdict}", p.touched.len());
                    self.pilot_report();
                    return Flow::Exit;
                }
            }
        }
        Flow::Continue
    }

    /// Per-frame flight readings: unready-near count, streaming CPU, memory peaks.
    pub(crate) fn pilot_sample(&mut self) {
        let in_flight = self
            .pilot
            .as_ref()
            .is_some_and(|p| matches!(p.leg, Leg::Out | Leg::Back));
        if !in_flight {
            return;
        }
        let resident = if self.frame.is_multiple_of(60) {
            Some(self.resident_ram())
        } else {
            None
        };
        let now_ms = ms_since(self.start);
        let queue_ms = self.queue.last_step_cpu;
        let eye = voxel_of(self.fly.camera.position).chunk();
        if let (Some(p), Some(stream)) = (self.pilot.as_mut(), self.stream.as_mut()) {
            let res = stream.streamer.config().residency;
            let r_clip = res.clip.map_or(0, |c| c.r_clip);
            stream.clip_awaiting.get_or_insert_with(Default::default);
            for (at, inserted, mirrored) in stream.clip_latency_ms.drain(..) {
                let k = usize::from(at.level - 1);
                let ring = past_switch(at, eye, res.r_full, r_clip);
                for (j, ms) in [inserted, mirrored].into_iter().enumerate() {
                    p.clip_ms[k][j].push(ms);
                    if ring {
                        p.ring_ms[k][j].push(ms);
                    }
                }
            }
        }
        let (Some(p), Some(stream), Some(gfx)) =
            (self.pilot.as_mut(), self.stream.as_ref(), self.gfx.as_ref())
        else {
            return;
        };
        p.flight_frames += 1;
        p.flight_span_ms = Some(
            p.flight_span_ms
                .map_or((now_ms, now_ms), |(a, _)| (a, now_ms)),
        );
        let cam = voxel_of(self.fly.camera.position).chunk();
        p.near.follow(stream.streamer.config().residency.r_full);
        let unready = p.near.unready(cam, |c| {
            stream.streamer.tier(c) == Some(Tier::Full)
                && gfx.mirror.is_mirrored(c)
                && !gfx.mirror.is_lod(c)
        });
        p.unready_frames += u64::from(unready);
        if let Some(&cpu) = stream.cpu_ms.last() {
            p.cpu_ms.push(cpu);
            for (v, &ms) in p.stages_ms.iter_mut().zip(&stream.stages_ms) {
                v.push(ms);
            }
            p.light_ms.push(stream.light_ms);
            if let Some(s) = &stream.last_sync {
                p.sync.push(s);
            }
            p.queue_ms.push(queue_ms);
            p.light_evicted += stream.light_evicted;
            p.light_refused += stream.light_refused;
            p.light_wait_ms = p.light_wait_ms.max(stream.light_wait_ms);
            p.peak_light = p.peak_light.max(gfx.mirror.light_samples());
        }
        if let Some(clip) = stream.streamer.config().residency.clip {
            let st = stream.stats.unwrap_or_else(|| stream.streamer.stats());
            for k in 0..usize::from(clip.levels) {
                p.far_least[k] = p.far_least[k].min(st.resident_clip[k]);
            }
        }
        if let Some(f) = svet_render::debug::far_stats(&gfx.mirror) {
            p.far_peak_live = p.far_peak_live.max(far_live_bytes(&f));
            p.far_peak_pending = p.far_peak_pending.max(f.pending);
            p.far_pending.push(f.pending as f64);
            p.far_holes
                .push(f64::from(svet_render::debug::far_unmirrored_in_view(
                    &gfx.frame,
                    &gfx.mirror,
                    &self.world,
                )));
        }
        p.peak_mirror = p.peak_mirror.max(gfx.mirror.mirror_bytes());
        p.peak_allocated = p.peak_allocated.max(gfx.mirror.allocated_bytes());
        p.peak_pressure = p.peak_pressure.max(gfx.mirror.pressure());
        p.peak_belt = p.peak_belt.max(gfx.mirror.belt_chunks());
        let terms = PressureTerms::of(&gfx.mirror);
        p.peak_terms = [0, 1].map(|k| p.peak_terms[k].max([terms.pool, terms.record][k]));
        p.peak_persisted = p.peak_persisted.max(
            stream
                .stats
                .unwrap_or_else(|| stream.streamer.stats())
                .persisted_ram_bytes,
        );
        if let Some(r) = resident {
            p.peak_resident = p.peak_resident.max(r);
        }
    }

    pub(crate) fn pilot_report(&mut self) {
        let resident = self.resident_ram();
        let eye = voxel_of(self.fly.camera.position).chunk();
        let (Some(p), Some(stream), Some(gfx)) =
            (self.pilot.as_mut(), self.stream.as_mut(), self.gfx.as_ref())
        else {
            return;
        };
        let r = self.args.residency;
        // The frame bar's credit: the flight's frames had the field pass's GPU time not
        // been spent, `F_d* = F_d T / (T - G)`, `T` the first to last flight frame and `G` the
        // pass's GPU milliseconds over the same frames.
        let t = p.flight_span_ms.map_or(0.0, |(a, b)| b - a);
        let g: f64 = p.field.gpu_ms.iter().sum();
        let f = p.flight_frames as f64;
        let credited = if t > g { f * t / (t - g) } else { f };
        println!(
            "autopilot: frame bar: T {t:.1} ms, G {g:.1} ms, F_d {} frames, F_d* {credited:.1}",
            p.flight_frames
        );
        println!(
            "autopilot: unready-near frames {} of {} (chunks wanted full within r_full - 2 of the camera's, {} at the end; {} ring recomputes)",
            p.unready_frames,
            p.flight_frames,
            p.near.r_full - 2,
            p.near.recomputes
        );
        let mut cpu = p.cpu_ms.clone();
        println!(
            "autopilot: streaming CPU per frame (update + poll + sync): p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms over {} frames (line 1.0 ms)",
            percentile(&mut cpu, 50.0),
            percentile(&mut cpu, 99.0),
            percentile(&mut cpu, 100.0),
            cpu.len()
        );
        for (name, v) in ["update", "poll", "apply_events", "sync"]
            .iter()
            .zip(&mut p.stages_ms)
        {
            println!(
                "autopilot: streaming stage {name}: p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms",
                percentile(v, 50.0),
                percentile(v, 99.0),
                percentile(v, 100.0)
            );
        }
        if let Some(line) = p.sync.line() {
            println!("autopilot: sync stages per frame (p50/p99, us): {line}");
        }
        println!(
            "autopilot: light extraction in sync: p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms over {} frames; light samples peak {}, now {}; ranges evicted {}, refused {}; longest wait for a range inside the radius {:.0} ms",
            percentile(&mut p.light_ms, 50.0),
            percentile(&mut p.light_ms, 99.0),
            percentile(&mut p.light_ms, 100.0),
            p.light_ms.len(),
            p.peak_light,
            gfx.mirror.light_samples(),
            p.light_evicted,
            p.light_refused,
            p.light_wait_ms
        );
        println!(
            "autopilot: bake queue step CPU per frame: p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms over {} frames",
            percentile(&mut p.queue_ms, 50.0),
            percentile(&mut p.queue_ms, 99.0),
            percentile(&mut p.queue_ms, 100.0),
            p.queue_ms.len()
        );
        if let Some(st) = self.queue.stats {
            println!(
                "autopilot: the workers' face masks per chunk: mean {:.1} us, max {:.1} us over {} chunks since the start; the no-face verdict per chunk: mean {:.1} us, max {:.1} us",
                st.hook_ns as f64 / st.hook_chunks.max(1) as f64 / 1e3,
                st.hook_max_ns as f64 / 1e3,
                st.hook_chunks,
                st.seal_ns as f64 / st.hook_chunks.max(1) as f64 / 1e3,
                st.seal_max_ns as f64 / 1e3,
            );
        }
        let mut lat = stream.latency_ms[p.latency_from..].to_vec();
        println!(
            "autopilot: residency latency wanted to mirrored: p95 {:.0} ms, max {:.0} ms over {} chunks (proposal 500 ms)",
            percentile(&mut lat, 95.0),
            percentile(&mut lat, 100.0),
            lat.len()
        );
        println!(
            "autopilot: {}; peak {} chunks over the flight",
            belt_line(&gfx.mirror),
            p.peak_belt
        );
        let st = stream.streamer.stats();
        println!(
            "autopilot: peak mirror {} B live, {} B allocated, resident RAM peak {} B (now {} B), process peak RSS {} (dev reference), persisted RAM peak {} B",
            p.peak_mirror,
            p.peak_allocated,
            p.peak_resident.max(resident),
            resident,
            peak_rss_bytes().map_or_else(|| "n/a".to_owned(), |b| format!("{b} B")),
            p.peak_persisted.max(st.persisted_ram_bytes)
        );
        println!(
            "autopilot: mirror budget {} B ({} units, {} records), peak live / budget {:.4}, peak pressure {:.4} (units {:.4}, records {:.4}), {} radius changes (r_full {} of {}), {} syncs with a deferral",
            gfx.mirror.allocated_bytes(),
            gfx.mirror.reserved_units(),
            gfx.mirror.reserved_records(),
            p.peak_mirror as f64 / gfx.mirror.allocated_bytes() as f64,
            p.peak_pressure,
            p.peak_terms[0],
            p.peak_terms[1],
            stream.radius_changes,
            stream.rule.r_full(),
            r.r_full,
            stream.deferrals.syncs
        );
        if stream.deferrals.syncs > 0 {
            let f = stream.deferrals;
            println!(
                "autopilot: deferrals: {} chunks over {} syncs, {} of them empty; pressure {:.4} to {:.4} (slots {:.4} to {:.4}, records {:.4} to {:.4}); longest streak {} syncs ({} open at the end)",
                f.chunks,
                f.syncs,
                f.empty,
                f.low[0],
                f.high[0],
                f.low[1],
                f.high[1],
                f.low[2],
                f.high[2],
                f.longest,
                f.streak
            );
        }
        pilot_gpu_lines(p, gfx);
        let generated = st.generated_chunks - p.generated_at_takeoff;
        let secs = 2.0 * PILOT_LEG_SECS + (now() - p.leg_start).as_secs_f64();
        println!(
            "autopilot: generated {generated} chunks in about {secs:.1} s on {} workers: {:.3e} voxels/s/worker",
            stream.workers,
            generated as f64 * 262_144.0 / secs / stream.workers as f64
        );
        far_lines(p, stream, &st, secs, gfx, eye);
    }
}

/// Prints the autopilot's far field readings over the flight, with the far field streamed:
/// each level's resident clip chunks against its ball at the end and the flight's least, the
/// mirror's far bytes live and pending at their peak, the clip chunks generated per worker
/// (64^3 cells each), and per level the wanted-to-inserted latency of all its clip chunks and
/// of the ring's against one of the level's own chunk steps at the flight's speed.
fn far_lines(
    p: &mut Autopilot,
    stream: &crate::streaming::Stream,
    st: &svet_world::stream::StreamStats,
    secs: f64,
    gfx: &Gfx,
    eye: svet_world::ChunkCoord,
) {
    let r_full = stream.streamer.config().residency.r_full;
    let Some(clip) = stream.streamer.config().residency.clip else {
        return;
    };
    let n = usize::from(clip.levels);
    let ball = svet_world::stream::chunks_in_ball(clip.r_clip);
    let far = svet_render::debug::far_stats(&gfx.mirror).unwrap_or_default();
    println!(
        "autopilot: far levels resident {:?} of {ball} at the end, least {:?} over the flight; far live peak {} B (now {} B); far pending p50 {:.0}, p95 {:.0}, peak {} over the flight (now {})",
        &st.resident_clip[..n],
        &p.far_least[..n],
        p.far_peak_live,
        far_live_bytes(&far),
        percentile(&mut p.far_pending, 50.0),
        percentile(&mut p.far_pending, 95.0),
        p.far_peak_pending,
        far.pending
    );
    let with = p.far_holes.iter().filter(|&&n| n > 0.0).count();
    println!(
        "autopilot: far unmirrored in view (clip chunks the frame's view and ring would draw, waiting for an upload): p50 {:.0}, p99 {:.0}, max {:.0} over {} frames; {with} frames with any",
        percentile(&mut p.far_holes, 50.0),
        percentile(&mut p.far_holes, 99.0),
        percentile(&mut p.far_holes, 100.0),
        p.far_holes.len()
    );
    let generated = st.generated_clip - p.clip_at_takeoff;
    let per = generated as f64 / secs / stream.workers as f64;
    println!(
        "autopilot: far generated {generated} clip chunks in about {secs:.1} s on {} workers: {per:.2} chunks/s/worker, {:.3e} cells/s/worker",
        stream.workers,
        per * 262_144.0
    );
    // The clip chunks still waiting for the mirror join its latencies at their age now.
    let mut waiting = [0usize; 3];
    let now_ms = stream.tick_ms.last().copied().unwrap_or(0.0);
    for (&at, &(wanted, _)) in stream.clip_awaiting.iter().flatten() {
        let k = usize::from(at.level - 1);
        let from = stream
            .tick_ms
            .get(wanted.max(1) as usize - 1)
            .copied()
            .unwrap_or(now_ms);
        waiting[k] += 1;
        p.clip_ms[k][1].push(now_ms - from);
        if past_switch(at, eye, r_full, clip.r_clip) {
            p.ring_ms[k][1].push(now_ms - from);
        }
    }
    for (k, &wait) in waiting.iter().enumerate().take(n) {
        let step_s = f64::from(CHUNK_EDGE << (k + 1)) / f64::from(PILOT_SPEED);
        for (j, what) in ["inserted", "mirrored"].into_iter().enumerate() {
            let (all, ring) = (&mut p.clip_ms[k][j], &mut p.ring_ms[k][j]);
            println!(
                "autopilot: far level {} latency wanted to {what}: p50 {:.0} ms, p95 {:.0} ms, max {:.0} ms over {} chunks; ring p95 {:.0} ms, max {:.0} ms over {} chunks (one step {step_s:.2} s)",
                k + 1,
                percentile(all, 50.0),
                percentile(all, 95.0),
                percentile(all, 100.0),
                all.len(),
                percentile(ring, 95.0),
                percentile(ring, 100.0),
                ring.len()
            );
        }
        println!(
            "autopilot: far level {} inserted, not yet mirrored at the end: {} (in the mirrored line at their age then, a lower bound)",
            k + 1,
            wait
        );
    }
}

/// Prints the autopilot's GPU readings over the flight: the march's time, each pass's, the
/// frame targets' bytes and the probe volume's line, and the field pass's lines when it ran.
fn pilot_gpu_lines(p: &mut Autopilot, gfx: &Gfx) {
    if p.gpu_ms.is_empty() {
        println!("autopilot: march GPU n/a (no TIMESTAMP_QUERY)");
    } else {
        let [w, h] = [gfx.frame.target().width(), gfx.frame.target().height()];
        println!(
            "autopilot: march GPU at {w}x{h} over the flight: p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms over {} frames",
            percentile(&mut p.gpu_ms, 50.0),
            percentile(&mut p.gpu_ms, 99.0),
            percentile(&mut p.gpu_ms, 100.0),
            p.gpu_ms.len()
        );
        for (name, v) in FRAME_PASSES.iter().zip(&mut p.pass_ms) {
            println!(
                "autopilot: pass {name}: p50 {:.3} ms, p99 {:.3} ms",
                percentile(v, 50.0),
                percentile(v, 99.0)
            );
        }
    }
    let [iw, ih] = gfx.frame.internal_size();
    println!(
        "autopilot: frame targets {} B at {}x{} from {iw}x{ih} ({} lighting)",
        gfx.frame.frame_bytes(),
        gfx.frame.target().width(),
        gfx.frame.target().height(),
        gfx.frame.settings().lighting_resolution.name()
    );
    println!("autopilot: {}", probe_bytes_line(gfx.frame.probes()));
    if !p.field.items.is_empty() {
        for line in p.field.lines() {
            println!("{line}");
        }
    }
}
