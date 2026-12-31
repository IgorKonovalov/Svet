//! The loading's pre-roll stage: the live queue started on an empty store with the near chunks
//! around the start camera listed, stepped until its chunks or its box end it, and its lines.
//! Then, when the run draws a far field, the far ground: the far field placed in the mirror
//! and the coarsest clip level in view waited for, generated and mirrored (ADR-0116).

use super::*;
use svet_world::lod::ClipCoord;

/// Syncs in a row that mirror none of the far ground's chunks, with no clip job left in the
/// streamer or the mirror's uploads deferred, after which the start goes on without them.
const FAR_IDLE_SYNCS: u32 = 64;

/// The far ground between steps: the coarsest level's clip chunks in view not yet mirrored
/// (`svet_runtime::startup::far_ground`), from the camera the pre-roll baked for.
pub(crate) struct FarGround {
    level: u8,
    waiting: Vec<ClipCoord>,
    of: usize,
    camera: Camera,
    began: Instant,
    syncs: u32,
    idle: u32,
    deferred: u64,
}

impl FarGround {
    /// The stage's count for the loading frame's row.
    pub(super) fn detail(&self) -> String {
        far_ground_detail(self.level, self.of - self.waiting.len(), self.of)
    }
}

/// The far ground's row: `7 652 / 7 902 clip chunks of level 3 in view`.
pub(super) fn far_ground_detail(level: u8, done: usize, of: usize) -> String {
    format!(
        "{} / {} clip chunks of level {level} in view",
        grouped(done),
        grouped(of)
    )
}

/// The `first frame light:` line: the candidates with no block and with a coarse one by where
/// they lie against the view (the `bake queue view:` line's counts), read at the first opening
/// after the pre-roll, at frame `frame`.
pub(crate) fn first_light_line(st: &svet_render::bake::QueueStats, frame: u32) -> String {
    let w = st.view_waiting;
    format!(
        "first frame light: waiting (blank/coarse) shell {}/{} in view {}/{} out {}/{}, read at frame {frame} (the first opening after the pre-roll)",
        w[0][0], w[0][1], w[1][0], w[1][1], w[2][0], w[2][1],
    )
}

/// Near chunks `PreRoll` waits for around `center`: the `(-near..=near)^3` cube clamped on
/// streamed worlds (`r_full: Some(rf)`) to the streamer's full sphere `d2 <= rf^2` — and, when
/// `reach_mode` is [`svet_render::bake::ReachMode::Full`] and `center`'s own reach fits inside
/// `rf` (leaving `ReachMode::Full` active on `Band::Near`), filtered to chunks whose light reach
/// at `lr` does not cross `rf` — so intermediate and small residencies never wait on chunks the
/// streamer or `ReachMode::Full` refuses at a still camera.
pub(super) fn pre_roll_near_chunks(
    center: ChunkCoord,
    near: i32,
    r_full: Option<i32>,
    lr: i32,
    reach_mode: svet_render::bake::ReachMode,
) -> Vec<ChunkCoord> {
    let near = near.max(0);
    let r = r_full.map_or(near, |rf| near.min(rf.max(0)));
    let r_full2 = r_full.map(|rf| {
        let rf = i64::from(rf.max(0));
        rf * rf
    });
    let filter_full_reach = r_full.filter(|&rf| rf > 0).filter(|&rf| {
        reach_mode == svet_render::bake::ReachMode::Full
            && !svet_render::bake::reach_crosses(center, center.0, lr, rf)
    });
    (-r..=r)
        .flat_map(|z| {
            (-r..=r).flat_map(move |y| {
                (-r..=r).filter_map(move |x| {
                    let d2 = i64::from(x) * i64::from(x)
                        + i64::from(y) * i64::from(y)
                        + i64::from(z) * i64::from(z);
                    let coord = ChunkCoord([center.0[0] + x, center.0[1] + y, center.0[2] + z]);
                    (r_full2.is_none_or(|cap| d2 <= cap)
                        && filter_full_reach.is_none_or(|rf| {
                            !svet_render::bake::reach_crosses(coord, center.0, lr, rf)
                        }))
                    .then_some(coord)
                })
            })
        })
        .collect()
}

impl Run {
    /// Starts the pre-roll: the live queue started on an empty store with the run's settings,
    /// and the near chunks around the start camera listed.
    pub(super) fn enter_pre_roll(&mut self, gfx: &mut Gfx, l: &mut Loading) -> Stage {
        // The pre-roll's syncs take no time budget: the loading screen is not frame-paced, and
        // the near chunks' light waits on the mirror filling around them, which a frame's
        // budget (`--sync-ms`) spreads over hundreds of steps on a CPU-bound adapter. The run's
        // own budget comes back where the pre-roll ends ([`Run::restore_sync_budget`]).
        gfx.mirror.set_sync_budget_time(None);
        // The pre-roll's bakes read the sky and the canopy's style as the frame loop sets them,
        // so a pre-rolled block holds its sky visibility and a column's finality marks it.
        let castle_stone = self
            .args
            .castle
            .then(|| crate::castle::stone_row(&self.world.materials()))
            .flatten();
        crate::run::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode,
            castle_stone,
            self.args.profile,
            self.fly.camera.position.to_array(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        let frame = &mut gfx.frame;
        let settings = svet_render::bake::queue_settings();
        frame
            .light_mut()
            .start_bake_queue(&gfx.mirror, settings, self.args.bake.slice);
        let a = &self.args.bake;
        let r_full = self.stream.as_ref().map(|s| s.rule.r_full());
        let full_first = r_full.map_or(a.near, |rf| a.near.min(rf.max(0)));
        let look = self.modes.look;
        let apply_look = self.args.loading.pre_roll_stepped || self.args.still.settled;
        crate::setup::apply_to(frame, |s| {
            // Apply the run's look before pre-roll on stepped/settled runs so the bake queue
            // has the real far-normal bands (otherwise outer chunks classify as Near and
            // reach-block stepped pre-roll), while leaving normal live/editor startups untouched.
            if apply_look {
                s.look = look;
            }
            let k = &mut s.bake;
            // The full-first radius follows `--near` (clamped to `r_full`) until the pre-roll ends.
            (k.slice, k.coarse_samples, k.near, k.full_first) =
                (a.slice, a.coarse, a.near, Some(full_first));
            (k.dig_reach, k.reach, k.tiers) = (a.dig_reach, a.reach, a.tiers);
        });
        frame.light_mut().share_bake_world(self.world.clone());
        let thread = self.args.bake_thread();
        crate::setup::apply_to(frame, |s| s.bake_thread = thread);
        frame
            .light_mut()
            .set_apply_cap(self.args.bake.apply_mib << 20);
        println!("{}", crate::hud::bake_apply_row(self.args.bake.apply_mib));
        println!("{}", frame.threads());
        if frame.light().bake_queue().is_some() {
            let (order, withdraw) = (self.args.queue_order(), self.args.bake.queue_withdraw);
            let census = self.args.bake.queue_census;
            frame.light_mut().set_bake_queue(move |q| {
                q.order = order;
                q.withdraw = withdraw;
                q.census_every_opening = census;
            });
            self.queue.listing_due = self.args.bake.queue_census;
        }
        println!("{}", self.queue_row());
        frame
            .light_mut()
            .take_prepared(&std::mem::take(&mut self.queue.prepared), &self.world);
        let camera = start_camera(&self.args, self.spawn);
        let center = voxel_of(camera.position).chunk();
        let mode = self.args.pre_roll();
        // `--pre-roll off` holds no near chunk: the near stage is over at the first step.
        let near = if mode == PreRollMode::Off {
            Vec::new()
        } else {
            pre_roll_near_chunks(
                center,
                self.args.bake.near,
                r_full,
                self.args.light.radius(),
                self.args.bake.reach,
            )
        };
        l.progress.enter(Startup::Near);
        l.progress.set(0, Some(near.len() as u64));
        let (box_ms, cap_ms) = pre_roll_limits(&self.args);
        Stage::PreRoll(Box::new(PreRollRun {
            pre: PreRoll::new(PreRollConfig {
                near,
                coarse: self.args.bake.coarse,
                box_ms,
                cap_ms,
                samples: PRE_ROLL_SAMPLES,
            }),
            camera,
            center,
            work_ms: 0.0,
            longest_ms: 0.0,
            reach_whole: false,
        }))
    }

    /// One step of the pre-roll: streaming on the streamed world, then [`PreRoll::step`]. A
    /// failed sync or step records the session's failure and ends loading.
    pub(super) fn pre_roll_stage(
        &mut self,
        gpu: &Gpu,
        gfx: &mut Gfx,
        mut p: Box<PreRollRun>,
        l: &mut Loading,
    ) -> Stage {
        // `--pre-roll-stepped`: every submit of the earlier steps has finished before this
        // step polls, so the step reads the same read-backs under either driver (the frame
        // loop's slices and `load_all`'s loop); outside the step's timed span.
        if self.args.loading.pre_roll_stepped {
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        let t = now();
        let camera = p.camera;
        let frame = &mut gfx.frame;
        let mirror = &mut gfx.mirror;
        let reach = (self.args.top_span(), self.live_switch()[5]);
        if let Some(stream) = self.stream.as_mut() {
            let view = crate::run::far::swept_view(
                &camera,
                frame,
                crate::run::far::VIEW_MARGIN_DEG,
                reach,
            );
            stream.streamer.set_view(Some(view));
            stream.streamer.update(&[voxel_of(camera.position)]);
            // Each tick's time, as the frame loop records it: `track` reads a chunk's wanted
            // tick through it.
            stream.push_tick_ms(ms_since(self.start));
            let ev = stream.poll();
            mirror.apply_events(&ev);
            frame.light_mut().take_prepared(&ev.prepared, &self.world);
            stream.track(&ev, mirror);
        }
        mirror.set_focus(voxel_of(camera.position));
        let stream = self.stream.as_ref();
        if let Some(s) = stream {
            frame.light_mut().sync_residency(&s.streamer);
        }
        let view = svet_render::bake::QueueView {
            samples: Some(PRE_ROLL_SAMPLES),
            ..svet_runtime::light::queue_view(
                &camera,
                frame.output_size(),
                stream.map(|s| svet_runtime::light::StreamedView {
                    streamer: &s.streamer,
                    r_full: s.rule.r_full(),
                    light_radius: self.args.light.radius(),
                }),
            )
        };
        let state = p.pre.step(
            frame,
            &gpu.device,
            &gpu.queue,
            mirror,
            &self.world,
            &view,
            p.work_ms,
        );
        if stream.is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let step_ms = ms_since(t);
        p.work_ms += step_ms;
        p.longest_ms = p.longest_ms.max(step_ms);
        let state = match state {
            Ok(s) => s,
            Err(e) => {
                self.failure.set(e.to_string());
                return Stage::Done;
            }
        };
        match state {
            PreRollState::Near {
                settled,
                of,
                reach_owed,
                reach_of,
            } => {
                if reach_owed == 0
                    && reach_of > 0
                    && !p.reach_whole
                    && let Some(st) = self.stream.as_ref().map(|s| s.streamer.stats())
                {
                    p.reach_whole = true;
                    println!(
                        "pre-roll reach: the near chunks' light reach ({reach_of} chunks) whole at step {}, {:.0} ms of steps, {settled} / {of} near chunks settled; {} chunks resident full, {} generated; reach first {}",
                        p.pre.steps(),
                        p.work_ms,
                        st.resident_full,
                        st.generated_chunks,
                        self.stream
                            .as_ref()
                            .and_then(|s| s.streamer.priority())
                            .map_or("off".to_owned(), |f| format!(
                                "on (near {}, reach {})",
                                f.half, f.reach
                            )),
                    );
                }
                l.progress.set(settled as u64, Some(of as u64));
                Stage::PreRoll(p)
            }
            PreRollState::Coarse { passed, of } => {
                l.progress.enter(Startup::Coarse);
                let box_ms = p.pre.config().box_ms;
                let by_box = p.pre.near_ms().map_or(0.0, |at| {
                    if box_ms > 0.0 {
                        ((p.work_ms - at) / box_ms).clamp(0.0, 1.0)
                    } else {
                        1.0
                    }
                });
                l.progress.set_coarse(passed, of, by_box);
                Stage::PreRoll(p)
            }
            PreRollState::Done(s) => {
                l.progress.enter(Startup::Coarse);
                l.progress.next();
                if let Some(level) = self.far_ground_level() {
                    // Unscreened runs keep no time budget through `Stage::Far`; under
                    // `--loading-screen on`, `enter_far_ground` time-slices syncs to `slice_ms`.
                    self.end_pre_roll(frame, &p, &s);
                    return self.enter_far_ground(gfx, level, p.camera, l);
                }
                self.restore_sync_budget(mirror);
                self.end_pre_roll(frame, &p, &s);
                self.place_far_after_pre_roll(gfx);
                self.after_the_stages()
            }
        }
    }

    /// The stage after the last weighted one: the settle under `--settled-start`, else the end.
    fn after_the_stages(&self) -> Stage {
        if self.args.still.settled {
            Stage::Settle(Box::default())
        } else {
            Stage::Finish
        }
    }

    /// The clip level a start waits for as its far ground: the coarsest one the run draws and
    /// streams, when it draws a far field over a streamed world and has not placed it yet.
    pub(super) fn far_ground_level(&self) -> Option<u8> {
        let clip = self.stream.as_ref()?.streamer.config().residency.clip?;
        let level = crate::run::far::far_levels(self.args.profile).min(clip.levels);
        (self.args.far_draw && !self.far_placed && level > 0).then_some(level)
    }

    /// Starts the far ground: the mirror takes the far field's levels (`Run::set_far`), so its
    /// syncs upload the clip chunks the stream has generated since the start, in view and
    /// coarsest first, and the chunks of `level` in view from `camera` are listed.
    fn enter_far_ground(
        &mut self,
        gfx: &mut Gfx,
        level: u8,
        camera: Camera,
        l: &mut Loading,
    ) -> Stage {
        // Under `--loading-screen on`, keep `Stage::Far` uploads time-sliced to `slice_ms` so
        // no single far-ground sync stalls the loading frame loop (`p95 <= 40 ms`, ADR-0150).
        if l.screen.is_some() {
            gfx.mirror
                .set_sync_budget_time(Some(Duration::from_secs_f64(l.slice_ms * 1e-3)));
        }
        self.set_far(gfx);
        let r_clip = self
            .stream
            .as_ref()
            .and_then(|s| s.streamer.config().residency.clip)
            .map_or(crate::run::far::R_CLIP, |c| c.radius_for(level));
        let view = crate::run::far::stream_view(
            &camera,
            gfx.frame.output_size(),
            crate::run::far::VIEW_MARGIN_DEG,
        );
        let waiting = startup::far_ground(level, r_clip, voxel_of(camera.position), &view);
        l.progress.set(0, Some(waiting.len() as u64));
        Stage::Far(Box::new(FarGround {
            level,
            of: waiting.len(),
            waiting,
            camera,
            began: now(),
            syncs: 0,
            idle: 0,
            deferred: 0,
        }))
    }

    /// One tick of the far ground: the stream updated toward the start's view, polled into
    /// the mirror, and the mirror synced (time-sliced to `slice_ms` under `--loading-screen on`,
    /// or with no time budget on unscreened runs); it ends once every listed clip
    /// chunk is mirrored. Then the run's own sync budget is back and the far field is placed
    /// (`Run::place_far`), so the first world frame draws the coarsest level wherever the
    /// full tier and the finer levels have not landed. A start whose chunks cannot arrive
    /// (the mirror's records or quad pool full, a source that stops answering) goes on after
    /// [`FAR_IDLE_SYNCS`] syncs without one, with a line.
    pub(super) fn far_ground_stage(
        &mut self,
        gpu: &Gpu,
        gfx: &mut Gfx,
        mut f: Box<FarGround>,
        l: &mut Loading,
    ) -> Stage {
        let camera = f.camera;
        let (frame, mirror) = (&mut gfx.frame, &mut gfx.mirror);
        let mut busy = false;
        let reach = (self.args.top_span(), self.live_switch()[5]);
        if let Some(stream) = self.stream.as_mut() {
            let view = crate::run::far::swept_view(
                &camera,
                frame,
                crate::run::far::VIEW_MARGIN_DEG,
                reach,
            );
            stream.streamer.set_view(Some(view));
            stream.streamer.update(&[voxel_of(camera.position)]);
            stream.push_tick_ms(ms_since(self.start));
            let ev = stream.poll();
            mirror.apply_events(&ev);
            frame.light_mut().take_prepared(&ev.prepared, &self.world);
            stream.track(&ev, mirror);
            let st = stream.streamer.stats();
            busy = st.queued_clip > 0 || st.clip_in_flight > 0;
        }
        mirror.set_focus(voxel_of(camera.position));
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let synced = mirror.sync(&self.world, &mut enc);
        gpu.queue.submit([enc.finish()]);
        if let Err(e) = synced {
            self.failure.set(format!("mirror sync failed: {e}"));
            return Stage::Done;
        }
        f.syncs += 1;
        let before = f.waiting.len();
        f.waiting.retain(|&at| !mirror.clip_mirrored(at));
        let left = f.waiting.len();
        let deferred = mirror.far_stats().map_or(0, |s| s.deferred_syncs);
        let stuck = left == before && (!busy || deferred > f.deferred);
        f.deferred = deferred;
        f.idle = if stuck { f.idle + 1 } else { 0 };
        l.progress.set((f.of - left) as u64, Some(f.of as u64));
        if left > 0 && f.idle < FAR_IDLE_SYNCS {
            std::thread::sleep(Duration::from_millis(1));
            return Stage::Far(f);
        }
        if left > 0 {
            println!(
                "far ground: {left} of {} clip chunks of level {} in view not mirrored after {} syncs without one; going on",
                f.of, f.level, f.idle
            );
        }
        println!(
            "far ground: {} of {} clip chunks of level {} in view generated and mirrored in {:.0} ms over {} syncs, {} pending in the mirror; {:.0} ms since the start",
            f.of - left,
            f.of,
            f.level,
            ms_since(f.began),
            f.syncs,
            mirror.far_pending(),
            ms_since(self.start)
        );
        self.restore_sync_budget(mirror);
        self.place_far(gfx);
        l.progress.enter(Startup::Far);
        l.progress.next();
        self.after_the_stages()
    }

    /// The far field placed as the pre-roll ends when the run draws one with no far ground
    /// to wait for ([`Run::far_ground_level`]): the mirror takes the levels (`Run::set_far`)
    /// and uploads what clip chunks it is given under the run's own sync budget.
    fn place_far_after_pre_roll(&mut self, gfx: &mut Gfx) {
        if self.args.far_draw && !self.far_placed {
            self.set_far(gfx);
            self.place_far(gfx);
        }
    }

    /// The run's own sync budget back on `mirror`, from the next sync on: the streamed
    /// mirror's `--sync-ms` (ADR-0089), none on the level's. The stages after the pre-roll
    /// (the settle, the world frames) sync under it.
    pub(super) fn restore_sync_budget(&self, mirror: &mut svet_render::GpuWorld) {
        mirror.set_sync_budget_time(if self.stream.is_some() {
            self.args.sync_time
        } else {
            None
        });
        mark(format_args!(
            "sync budget after the pre-roll: {}",
            mirror
                .sync_budget_time()
                .map_or("none".to_owned(), |d| format!("{} ms", d.as_millis()))
        ));
    }

    /// Prints the pre-roll's lines and hands the live queue its full-first radius.
    fn end_pre_roll(
        &mut self,
        frame: &mut svet_render::Frame,
        p: &PreRollRun,
        s: &svet_render::bake::PreRollSummary,
    ) {
        let st = frame
            .light()
            .bake_queue()
            .map(|q| q.stats())
            .unwrap_or_default();
        if s.capped {
            println!("bake queue: the pre-roll did not end in 120 s; going on");
        }
        println!(
            "bake queue: the camera's chunk {:?} and the {} within {} at 4096 by {:.0} ms ({} chunks, {:.3e} samples); the coarse pass at {} by {:.0} ms (+{:.0} ms, +{} chunks, +{:.3e} samples, {} coarse{}); {} listed from the workers; {:.0} ms since the start",
            p.center.0,
            p.pre.config().near.len(),
            self.args.bake.near,
            s.near_ms,
            s.near_baked,
            s.near_samples as f64,
            self.args.bake.coarse,
            p.work_ms,
            p.work_ms - s.near_ms,
            s.baked - s.near_baked,
            (s.samples - s.near_samples) as f64,
            st.coarse,
            if s.boxed {
                format!(
                    ", ended by its {:.0} s box with the rest of the {} chunks to the queue",
                    p.pre.config().box_ms / 1e3,
                    s.coarse_chunks
                )
            } else {
                String::new()
            },
            st.prepared,
            ms_since(self.start)
        );
        println!(
            "pre-roll: {} steps, {} chunks baked, {} samples, {:.0} ms of steps, the longest {:.1} ms, {} chunks left by a sync's time budget",
            s.steps, s.baked, s.samples, p.work_ms, p.longest_ms, s.time_deferred_chunks
        );
        if let Some(q) = frame.light().bake_queue() {
            let qs = q.stats();
            println!(
                "pre-roll: {} jobs opened provisional, {} catch-ups queued, {} marks cleared with no job, {} chunks provisional",
                qs.provisional_opened,
                qs.provisional_requeued,
                qs.provisional_cleared,
                qs.provisional
            );
        }
        // The pre-roll's near chunks take the full count under `--near`; the live queue's
        // full-first radius starts here.
        let full_first = self.args.full_first();
        crate::setup::apply_to(frame, |s| s.bake.full_first = full_first);
        // The `first frame light:` line reads the census of the first opening after the
        // pre-roll, asked for here.
        self.queue.first_light = Some(st.openings);
        frame
            .light_mut()
            .set_bake_queue(svet_render::bake::BakeQueue::request_census);
    }
}

#[cfg(test)]
mod tests {
    use super::pre_roll_near_chunks;
    use svet_render::bake::{ReachMode, reach_crosses};
    use svet_world::ChunkCoord;

    #[test]
    fn pre_roll_near_chunks_clamps_to_streamed_r_full_sphere() {
        let c = ChunkCoord([4, -3, 2]);
        assert_eq!(
            pre_roll_near_chunks(c, 2, None, 4, ReachMode::Full).len(),
            125
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(9), 4, ReachMode::Full).len(),
            125
        );
        // Intermediate `r_full = 6..=8` at `lr = 4`: `center`'s reach fits (`29 <= rf^2`), so
        // `ReachMode::Full` stays active on `Band::Near` and outer `(-2..=2)^3` chunks whose reach
        // crosses `rf` are filtered out; `ReachMode::Partial` keeps all 125.
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(8), 4, ReachMode::Full).len(),
            81
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(7), 4, ReachMode::Full).len(),
            25
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(6), 4, ReachMode::Full),
            vec![c]
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(6), 4, ReachMode::Partial).len(),
            125
        );
        for rf in 6..=8 {
            for got in pre_roll_near_chunks(c, 2, Some(rf), 4, ReachMode::Full) {
                assert!(
                    !reach_crosses(got, c.0, 4, rf),
                    "{got:?} crosses r_full={rf} under ReachMode::Full"
                );
            }
        }
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(4), 4, ReachMode::Full).len(),
            125
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(3), 4, ReachMode::Full).len(),
            117
        );
        assert_eq!(
            pre_roll_near_chunks(c, 2, Some(2), 4, ReachMode::Full).len(),
            33
        );
        assert_eq!(
            pre_roll_near_chunks(c, 1, Some(2), 4, ReachMode::Full).len(),
            27
        );
        assert_eq!(
            pre_roll_near_chunks(c, 1, Some(1), 4, ReachMode::Full).len(),
            7
        );
        for got in pre_roll_near_chunks(c, 2, Some(2), 4, ReachMode::Full) {
            let d2: i32 = [0, 1, 2]
                .into_iter()
                .map(|k| (got.0[k] - c.0[k]).pow(2))
                .sum();
            assert!(d2 <= 4, "{got:?} outside r_full=2 sphere (d2={d2})");
        }
    }
}
