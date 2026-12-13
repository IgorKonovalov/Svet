//! The loading's pre-roll stage: the live queue started on an empty store with the near chunks
//! around the start camera listed, stepped until its chunks or its box end it, and its lines.

use super::*;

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
        crate::run::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode.is_outdoor(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        let frame = &mut gfx.frame;
        let settings = svet_render::bake::queue_settings();
        frame.light_mut().start_bake_queue(
            &gfx.mirror,
            settings,
            svet_render::bake::Budget::DEFAULT_BAKE_SLICE_MS,
        );
        let a = &self.args.bake;
        crate::setup::apply_to(frame, |s| {
            let k = &mut s.bake;
            // The full-first radius follows `--near` until the pre-roll ends.
            (k.budget, k.coarse_samples, k.near, k.full_first) =
                (a.budget, a.coarse, a.near, Some(a.near));
            (k.edit_ms, k.dig_reach, k.ring1_stretch) = (a.edit_ms, a.dig_reach, a.ring1_stretch);
            (k.reach, k.tiers, k.drain) = (a.reach, a.tiers, a.drain);
        });
        frame.light_mut().share_bake_world(self.world.clone());
        let thread = self.args.bake_thread();
        crate::setup::apply_to(frame, |s| s.bake_thread = thread);
        frame.light_mut().set_bake_depth(self.args.bake.depth);
        frame
            .light_mut()
            .set_apply_cap(self.args.bake.apply_mib << 20);
        println!("{}", crate::hud::bake_apply_row(self.args.bake.apply_mib));
        frame.light_mut().set_bake_slots(self.args.bake.slots);
        println!("{}", frame.threads());
        if frame.light().bake_queue().is_some() {
            let (order, withdraw) = (self.args.queue_order(), self.args.bake.queue_withdraw);
            let (census, rule, audit) = (
                self.args.bake.queue_census,
                self.args.bake.queue_rule_reading,
                self.args.bake.queue_rule_audit,
            );
            frame.light_mut().set_bake_queue(move |q| {
                q.order = order;
                q.withdraw = withdraw;
                q.census_every_opening = census;
                q.rule_reading = rule;
                q.rule_audit = audit;
            });
            self.queue.listing_due = self.args.bake.queue_census;
        }
        println!("{}", self.queue_row());
        frame
            .light_mut()
            .take_prepared(&std::mem::take(&mut self.queue.prepared), &self.world);
        let camera = start_camera(&self.args, self.spawn);
        let center = ChunkCoord(
            camera
                .position
                .to_array()
                .map(|v| (v / 64.0).floor() as i32),
        );
        let r = self.args.bake.near;
        let mode = self.args.pre_roll();
        let mut near: Vec<ChunkCoord> = (-r..=r)
            .flat_map(|z| {
                (-r..=r).flat_map(move |y| {
                    (-r..=r).map(move |x| {
                        ChunkCoord([center.0[0] + x, center.0[1] + y, center.0[2] + z])
                    })
                })
            })
            .collect();
        // `--pre-roll off` holds no near chunk: the near stage is over at the first step.
        if mode == PreRollMode::Off {
            near.clear();
        }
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
        if let Some(stream) = self.stream.as_mut() {
            let view = crate::run::far::stream_view(&camera, frame.output_size());
            stream.streamer.set_view(Some(view));
            stream.streamer.update(&[voxel_of(camera.position)]);
            // Each tick's time, as the frame loop records it: `track` reads a chunk's wanted
            // tick through it.
            stream.tick_ms.push(ms_since(self.start));
            let ev = stream.poll();
            mirror.apply_events(&ev);
            frame.light_mut().take_prepared(&ev.prepared, &self.world);
            stream.track(&ev, mirror);
        }
        mirror.set_focus(voxel_of(camera.position));
        let stream = self.stream.as_ref();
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
                self.restore_sync_budget(mirror);
                self.end_pre_roll(frame, &p, &s);
                self.place_far_after_pre_roll(gfx);
                l.progress.enter(Startup::Coarse);
                l.progress.next();
                if self.args.still.settled {
                    Stage::Settle(Box::default())
                } else {
                    Stage::Field
                }
            }
        }
    }

    /// The far field placed when the run draws one (`--far-field on`), as the pre-roll ends
    /// and the run's own sync budget is back: the mirror takes the levels (`Run::set_far`)
    /// and the stream's clip chunks from the next sync on, and uploads them under that budget
    /// behind the first frame, coarsest level first; the raster shows a coarser level where a
    /// finer clip chunk has not arrived. The pre-roll's syncs, with no budget, never see them.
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
                "pre-roll: column wait {}, {} jobs opened provisional, {} catch-ups queued, {} marks cleared with no job, {} chunks provisional",
                if frame.settings().lighting.column_wait {
                    "on"
                } else {
                    "off"
                },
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
