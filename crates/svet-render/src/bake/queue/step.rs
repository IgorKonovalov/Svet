//! The queue's step: one frame's run over every stage.

use super::fade_clock::ShaderFades;
use super::lister::POOLED_LEVEL;
use super::rule::zero_block;
use super::*;
use crate::bake::job_loop::JobCtx;

impl BakeQueue {
    /// One frame's step: follow the window, free the blocks of chunks the mirror dropped, open
    /// jobs while the open ones hold less than two slices, and one submit within the slice. `None` from the submit when nothing was dispatched. `t0` is when the
    /// frame's call began: the time to here is the step's setup stage ([`StepStages`]).
    ///
    /// The bake half's writes go into write lists ([`ListMaker`]), which the render half
    /// (`render`, ADR-0083) applies at the step's end, in lockstep the same frame.
    ///
    /// The step reads nothing of the frame but `msg` (ADR-0083): its arrivals and settings go
    /// into the books first, then its mirror notes into the bake half's `shadow`.
    pub(crate) fn step(
        &mut self,
        shadow: &mut Shadow,
        world: &World,
        store: &mut Store,
        msg: FrameMessage,
        half: &mut dyn RenderHalf,
    ) -> Result<QueueStats, BakeError> {
        let FrameMessage {
            frame,
            start: t0,
            view,
            notes,
            sky,
            settings,
            arrivals,
            landed,
        } = msg;
        // Each stage's code runs inside a profiler scope named for its `STEP_STAGES` stage, so a
        // profile's scopes split the step as the laps do; a stage whose time a lap moves to
        // another (the placement, the summaries) is a scope nested where that time is spent.
        {
            profiling::scope!("light queue: setup");
            let next_eye = view.eye.map(|v| (v / 64.0).floor() as i32);
            let want_ring = self.active_radius_override.unwrap_or_else(|| {
                (view.full_radius.is_some() || view.resident.is_some())
                    .then_some(ACTIVE_BAKE_RADIUS)
            });
            if want_ring != self.active_radius {
                self.active_radius = want_ring;
                self.pool_stale = true;
            }
            for stamp in landed {
                self.shader_fades.stamped(store, stamp);
            }
            self.take_message(frame, settings, arrivals, &world.materials(), next_eye);
            // A light key changed: the candidates the lights refused are checked at the next
            // opening.
            if notes.lights.is_some() && self.blocked.lights_changed() > 0 {
                self.quiet_until = self.steps;
            }
            shadow.take(&notes);
            self.changes_in = notes.changed;
        }
        let run = &BakeRun {
            mirror: shadow,
            world,
            sky,
        };
        let view = &view;
        self.laps = Laps::new(t0);
        // Summary time spent outside a step (a one-shot bake, a dig's ring) is not this step's.
        store.take_summary_ms();
        store.out = Some(ListMaker::new(half.cap(), self.frame));
        self.shader_fades.retire(store, self.shader_frame);
        let books = self.step_books(run, half, store, view, t0);
        let lists = {
            profiling::scope!("light queue: apply lists");
            store.out.take().map(|mut m| m.finish()).unwrap_or_default()
        };
        self.apply_lists(half, store, lists, t0);
        books.map(|()| self.stats)
    }

    /// The render half's apply (lockstep): the step's lists into the pool, a fading block's
    /// stamp the shader frame's, and the store's copy told what was written.
    fn apply_lists(
        &mut self,
        half: &mut dyn RenderHalf,
        store: &mut Store,
        lists: Vec<WriteList>,
        t0: StepStart,
    ) {
        {
            profiling::scope!("light queue: apply lists");
            for stamp in half.apply(lists, u64::from(self.shader_frame)) {
                self.shader_fades.stamped(store, stamp);
            }
            // After the stamps: in lockstep a dig's block is applied in its own step.
            self.stats.digs_unapplied = self.shader_fades.digs_unapplied();
        }
        self.laps.lap(S_APPLY);
        self.stats.stages.ms = self.laps.ms;
        self.stats.stages.render_ms = self.laps.render_ms();
        self.stats.stages.bytes = self.laps.bytes();
        // The step's span ends at the apply's lap, so the stages sum to it.
        self.stats.stages.total_ms = self.laps.at.duration_since(t0.at).as_secs_f64() * 1e3;
    }

    /// The bake half of [`BakeQueue::step`]: every stage but the apply.
    fn step_books(
        &mut self,
        run: &BakeRun<'_>,
        half: &mut dyn RenderHalf,
        store: &mut Store,
        view: &QueueView,
        t0: StepStart,
    ) -> Result<(), BakeError> {
        self.laps.lap(S_SETUP);
        let (changes, unheld, eye_changed) = self.follow_window(run, store, view);
        let changed = changes.as_ref().is_none_or(|c| !c.is_empty());
        {
            profiling::scope!("light queue: forget unheld");
            // The column tops are read again this step, after the mirror's sync: the memo of
            // the last step's opening would answer the rule from before an edit (a dig to the
            // sky).
            self.columns_lowest.clear();
            {
                profiling::scope!("light queue: relist zeroed");
                self.relist_zeroed(run.mirror, store, changes.as_deref());
            }
            profiling::scope!("light queue: prune sealed");
            let world = run.world.store();
            let ring_cap = if self.active_radius.is_some() {
                SEALED_CAP_ENTRIES
            } else {
                2 * run.mirror.mirrored_chunks() + 8192
            };
            let mirror = run.mirror;
            let eye = self.eye;
            let bake_r = self.active_radius;
            let evict_r = bake_r.map(|r| r + ACTIVE_BAKE_HYSTERESIS);
            let touched = &mut self.touched;
            self.sealed.prune_capped(
                ring_cap,
                SHELLS_CAP_BYTES,
                bake_r.is_some() && eye_changed,
                |c| {
                    let cc = ChunkCoord(c);
                    (world.contains(cc) || (mirror.is_mirrored(cc) && !mirror.is_lod(cc)))
                        && Self::in_ring_at(eye, evict_r, c)
                },
                |c| {
                    if Self::in_ring_at(eye, bake_r, c) {
                        touched.insert(c);
                    }
                },
            );
        }
        self.forget_unheld(run.mirror, changes, &unheld);
        {
            profiling::scope!("light queue: catch up edits");
            self.catch_up(run, view, changed);
        }
        self.laps.lap(S_TOUCHED);
        {
            profiling::scope!("light queue: edit boxes");
            // An edit's writes are one list, never carried (ADR-0083).
            if let Some(m) = store.out.as_mut() {
                m.editing = true;
            }
            let boxes = self.take_boxes(run, store);
            if let Some(m) = store.out.as_mut() {
                m.editing = false;
            }
            boxes?;
        }
        self.laps.lap(S_BOXES);
        let (cap, opened_step) = self.open_step(run, store, view)?;
        {
            profiling::scope!("light queue: refresh tables");
            half.refresh_tables(&self.lp.open_tables());
            half.write_params();
        }
        self.laps.lap(S_REFRESH);
        self.submit(run, half, store, view, cap);
        self.close_step(run, store, view, t0, opened_step);
        Ok(())
    }

    /// The step's window stages: the eye's cell, the store's window, and the blocks of the chunks
    /// the mirror does not hold full. Returns the mirror's changes since the last step, each
    /// chunk once (`None` untracked, the first step), and those of them the mirror does not
    /// hold full, read in the same walk (the forget stage's keys).
    fn follow_window(
        &mut self,
        run: &BakeRun<'_>,
        store: &mut Store,
        view: &QueueView,
    ) -> (Option<Vec<ChunkCoord>>, Vec<[i32; 3]>, bool) {
        let gpu = run.mirror;
        let (window, eye_changed) = {
            profiling::scope!("light queue: follow window");
            self.steps += 1;
            // A job that joins the loop in this step is stamped with the newest message's
            // frame.
            self.lp.stamp = self.frame;
            let prev_eye = self.eye;
            let eye = view.eye.map(|v| (v / 64.0).floor() as i32);
            let eye_changed = eye != self.eye;
            if eye_changed {
                self.eye_moves += 1;
            }
            self.eye = eye;
            if let Some(r_bake) = self.active_radius
                && (eye_changed || self.steps == 1)
            {
                self.evict_outside_active_ring(gpu, store, prev_eye, eye, r_bake, eye_changed);
            }
            store.evict_words_to_cap(self.eye, STORE_WORDS_CAP_BYTES, |c| {
                self.digs.contains_key(c) || self.dig_open.contains_key(c)
            });
            self.retier(store, view, eye);
            self.stats.scanned = 0;
            self.stats.reach_checks = 0;
            self.stats.rebuilt = 0;
            let window = gpu.window();
            let dropped = store.rewindow(window);
            self.rewindowed(dropped);
            (window, eye_changed)
        };
        self.laps.lap(S_REWINDOW);
        profiling::scope!("light queue: mirror changes");
        let seen = (Some(window), gpu.mirrored_chunks());
        let moved = seen != self.mirror_seen;
        self.mirror_seen = seen;
        store.piece = Some(window);
        // The mirror's changes since the last step; untracked (the first step), everything is
        // read again.
        // The list repeats a chunk once per event (queued, uploaded, dropped); everything below
        // reads each changed chunk once.
        // The frame's message carries the mirror's change list (`BakeQueue::changes_in`).
        let changes = self.changes_in.take().map(|mut ch| {
            self.stats.scanned += ch.len() as u64;
            let mut seen = ChunkSet::with_capacity_and_hasher(ch.len(), Default::default());
            ch.retain(|c| seen.insert(c.0));
            self.stats.mirror_changes += ch.len() as u64;
            ch
        });
        let unheld = |c: &[i32; 3]| !gpu.is_mirrored(ChunkCoord(*c)) || gpu.is_lod(ChunkCoord(*c));
        // A chunk the mirror does not hold full (evicted, or LOD-only) frees its block. Every
        // such chunk is among the mirror's changes since the step that last read them.
        // In coordinate order, so the freed places return to the free list in the same order
        // run to run.
        // One walk of the changes reads which the mirror does not hold full, for this stage and
        // the forget stage's.
        let unheld_changes: Vec<[i32; 3]> = changes
            .iter()
            .flatten()
            .map(|c| c.0)
            .filter(unheld)
            .collect();
        let gone: Vec<[i32; 3]> = match &changes {
            Some(_) => {
                let mut g: Vec<[i32; 3]> = unheld_changes
                    .iter()
                    .copied()
                    .filter(|c| store.blocks.contains_key(c))
                    .collect();
                g.sort_unstable();
                g
            }
            None => {
                self.stats.scanned += store.blocks.len() as u64;
                store.blocks.keys().copied().filter(unheld).collect()
            }
        };
        if moved || !gone.is_empty() {
            // The mirror moved, gained or lost chunks: the depth is counted again this step.
            self.counted_idle = false;
            self.quiet_until = self.steps;
        }
        for c in gone {
            store.remove(ChunkCoord(c));
            self.zeroed.remove(&c);
            self.block_count.remove(&c);
        }
        self.laps.lap(S_GONE);
        (changes, unheld_changes, eye_changed)
    }

    /// The step's forget, reach-drop and touched stages over the mirror's changes.
    fn forget_unheld(
        &mut self,
        gpu: &Shadow,
        changes: Option<Vec<ChunkCoord>>,
        unheld: &[[i32; 3]],
    ) {
        profiling::scope!("light queue: forget unheld");
        self.columns_final.clear();
        // What the queue knows of a chunk the mirror does not hold full goes with it, block or
        // none (a faceless or blocked chunk has none): the chunk is listed afresh if it returns.
        // A job in flight for it ends in the sink, which drops its block.
        let held = |c: &[i32; 3]| gpu.is_mirrored(ChunkCoord(*c)) && !gpu.is_lod(ChunkCoord(*c));
        // The sets hold only held chunks, and only a changed chunk can have stopped being held,
        // so removing the changed unheld chunks and keeping the held entries leave the same sets.
        // A key costs two lookups and six removals, an entry two lookups: the cheaper goes. In a
        // flight the changes a step outnumber the sets' entries.
        let entries = self.faceless.len()
            + self.blocked.len()
            + self.digs.len()
            + self.reach.len()
            + self.listed.len()
            + self.partial.len()
            + self.partial_due.len()
            + self.provisional.len()
            + self.provisional_due.len();
        let by_keys = changes.as_ref().is_some_and(|ch| 4 * ch.len() < entries);
        if !by_keys {
            profiling::scope!("light queue: forget sets");
            self.faceless.retain(held);
            self.blocked.retain(held);
            self.digs.retain(|c, _| held(c));
            self.reach.retain(held);
            self.listed.retain(|c, _| held(c));
            self.partial.retain(held);
            self.partial_due.retain(held);
            self.provisional.retain(held);
            self.provisional_due.retain(held);
        }
        match changes {
            Some(ch) => {
                if by_keys {
                    profiling::scope!("light queue: forget sets");
                    for &c in unheld {
                        self.faceless.remove(&c);
                        self.blocked.remove(&c);
                        self.digs.remove(&c);
                        self.reach.remove(&c);
                        self.listed.remove(&c);
                        // Empty unless a partial reach baked (`ReachMode::Partial`).
                        if !self.partial.is_empty() || !self.partial_due.is_empty() {
                            self.partial.remove(&c);
                            self.partial_due.remove(&c);
                        }
                        if !self.provisional.is_empty() {
                            self.provisional.remove(&c);
                            self.provisional_due.remove(&c);
                        }
                    }
                }
                // A candidate whose blocker changed is checked at the next opening, not
                // QUEUE_RECHECK steps after its refusal.
                if self.blocked.changed(&ch) > 0 {
                    self.quiet_until = self.steps;
                }
                self.laps.lap(S_FORGET);
                {
                    profiling::scope!("light queue: drop reach");
                    self.drop_reach(&ch, gpu.light_radius());
                }
                self.laps.lap(S_DROP_REACH);
                profiling::scope!("light queue: catch up edits");
                for c in &ch {
                    if self.in_bake_ring(c.0) || self.pool.contains_key(&c.0) {
                        self.touched.insert(c.0);
                    }
                }
                self.requeue_partial(gpu, Some(ch.as_slice()));
            }
            None => {
                if self.blocked.untracked() > 0 {
                    self.quiet_until = self.steps;
                }
                self.laps.lap(S_FORGET);
                {
                    profiling::scope!("light queue: drop reach");
                    self.reach_cache.clear();
                }
                self.laps.lap(S_DROP_REACH);
                profiling::scope!("light queue: catch up edits");
                self.pool_stale = true;
                self.requeue_partial(gpu, None);
            }
        }
    }

    /// The step's withdrawal, digs and listing stages: the submit's sample cap, and whether jobs
    /// were opened this step.
    fn open_step(
        &mut self,
        run: &BakeRun<'_>,
        store: &mut Store,
        view: &QueueView,
    ) -> Result<(u64, bool), BakeError> {
        let cap = {
            profiling::scope!("light queue: withdraw passed");
            self.refresh_waiting(run.mirror, store, view, false);
            let cap = view.samples.unwrap_or_else(|| {
                let slice = self.step_slice();
                self.stats.slice_ms = slice;
                self.priced_cap(slice)
            });
            self.withdraw_passed(run, store, view);
            cap
        };
        self.laps.lap(S_WITHDRAW);
        {
            profiling::scope!("light queue: open digs");
            self.open_digs(run, store, cap)?;
        }
        self.laps.lap(S_DIGS);
        {
            profiling::scope!("light queue: list faces");
            // With the bake thread on, what the listing pool finished is pushed every step,
            // ahead of the gate that reads it ([`BakeQueue::take_listed`]).
            self.take_listed(
                run.mirror,
                store,
                view.eye.map(|v| (v / 64.0).floor() as i32),
            )?;
        }
        self.laps.lap(S_LIST);
        let pooled = view.samples.is_none() && self.lists_off_the_loop();
        let level = if pooled { POOLED_LEVEL * cap } else { 2 * cap };
        let mut opened_step = false;
        // The projection walks every open face; the laps charge it to the candidates when the
        // step opens (the opening's first lap closes it), else to the refresh.
        let opens = {
            profiling::scope!("light queue: score candidates");
            self.projection() < level && self.steps >= self.quiet_until
        };
        if opens {
            opened_step = true;
            self.stats.openings += 1;
            let (opened, sent) = (self.lp.chunks().count(), self.listing_seq);
            self.open(run, store, view, cap)?;
            // An opening that sent to the listing pool, or a pool that holds a candidate, is
            // not quiet: its jobs join the loop at a later step's take.
            let pool_busy = self.listing_seq != sent || !self.listing.is_empty();
            if self.lp.chunks().count() == opened && self.lp.idle() && !pool_busy {
                // Nothing was ready: the candidates are sorted again a few frames on.
                self.quiet_until = self.steps + QUEUE_QUIET;
            }
            self.laps.lap(S_LIST);
        }
        self.stats.visited = self.ordered.take_visited();
        self.stats.visited_total += self.stats.visited;
        Ok((cap, opened_step))
    }

    /// The submit's sample cap for `slice`: grown by the slice's dig extra while a dig waits or
    /// its jobs are in the loop, and priced by the class of the job the submit plans first. A
    /// ring-1 dig waiting or in a job prices it by ring 1's figure, else a dig job by the
    /// dig's ([`DigCost::cap`]), else the general price ([`SampleCost::cap`]).
    pub(super) fn priced_cap(&self, slice: f64) -> u64 {
        let ms = self.cap_ms(slice);
        let class = if self
            .digs
            .values()
            .chain(self.dig_open.values())
            .any(|d| d.near)
        {
            JobClass::Ring1
        } else if !self.dig_open.is_empty() {
            JobClass::Dig
        } else {
            JobClass::Other
        };
        self.dig_cost.cap(class, &self.cost, ms)
    }

    /// The ms a submit's cap is priced on for a step's `slice`: the slice, plus its dig extra
    /// ([`Slice::dig_extra_ms`]) while a dig waits or its jobs are in the loop.
    pub(super) fn cap_ms(&self, slice: f64) -> f64 {
        let dig = !self.digs.is_empty() || !self.dig_open.is_empty();
        slice + if dig { self.slice.dig_extra_ms } else { 0.0 }
    }

    /// The chunks of the ring-1 dig jobs in the loop ([`BakeQueue::open_digs`]).
    pub(super) fn ring1_chunks(&self) -> ChunkSet {
        self.dig_open
            .iter()
            .filter(|(_, d)| d.near)
            .map(|(c, _)| *c)
            .collect()
    }

    /// The step's poll, collect, place and submit stages, and the stats they read: the submits
    /// read back go to the sink, and one new submit goes out within `cap` samples.
    fn submit(
        &mut self,
        run: &BakeRun<'_>,
        half: &mut dyn RenderHalf,
        store: &mut Store,
        view: &QueueView,
        cap: u64,
    ) {
        // Nothing waits on the GPU in a sliced step: the submits read back are those whose
        // results are mapped by now, and a new one goes out while fewer than the bound are
        // unread ([`BakeQueue::in_flight_bound`]). A step without a slice (the pre-roll) waits
        // for its oldest submit once the bound is out, so the CPU lists and plans while the GPU
        // draws.
        let bound = self.in_flight_bound();
        let unread = bound - usize::from(view.samples.is_some());
        let pooled = view.samples.is_none() && self.lists_off_the_loop();
        {
            profiling::scope!("light queue: poll submits");
            half.poll();
        }
        self.laps.lap(S_POLL);
        // The sink's own time, the blocks' placement, taken out of the collect's and the
        // submit's laps.
        let place_ms = std::cell::Cell::new(0.0f64);
        // Of it, the `wgpu` calls' (the store's writes).
        let place_render = std::cell::Cell::new(0.0f64);
        let ruled = std::mem::take(&mut self.ruled);
        // The ring-1 dig jobs ([`BakeQueue::open_digs`]): opened into the slots the read back
        // frees, and planned ahead of every other job.
        let ring1 = self.ring1_chunks();
        let (cell, clamp) = (self.settings.cell, self.settings.clamp);
        let sky = run.sky & BAKE_SKY_ON != 0;
        // Refresh live in-view flags on open/pending jobs and preempt farthest out-of-view
        // non-dig open jobs when in-view pending jobs need table slots (ADR-0143).
        self.preempt_out_of_view(store, view);
        self.hold_third_links();
        let mut placement = Placement {
            gpu: run.mirror,
            stale: &mut self.stale,
            fade_links: &mut self.fade_links,
            shader_fades: &mut self.shader_fades,
            shader_frame: self.shader_frame,
            stats: &mut self.stats,
            job_coarse: &mut self.job_coarse,
            job_count: &mut self.job_count,
            block_count: &mut self.block_count,
            job_eye: &mut self.job_eye,
            digs: &self.digs,
            dig_open: &mut self.dig_open,
            reach: &mut self.reach,
            partial: &mut self.partial,
            job_partial: &mut self.job_partial,
            provisional: &mut self.provisional,
            job_provisional: &mut self.job_provisional,
            touched: &mut self.touched,
            entered: &mut self.entered,
            ages_first: &mut self.ages_first,
            ages_full: &mut self.ages_full,
            steps: self.steps,
            frame: self.frame,
            record: record_words(self.settings.cell),
            dig_store_hold: self.dig_store_hold,
        };
        let mut sink =
            |store: &mut Store, coord: ChunkCoord, first: u64, block: Vec<u32>, stamp| {
                profiling::scope!("light queue: place");
                let (t, c) = (stopwatch(), calls().ms);
                placement.place(store, coord, first, block, stamp);
                place_ms.set(place_ms.get() + seconds_since(t) * 1e3);
                place_render.set(place_render.get() + calls().ms - c);
            };
        let (mut d, settings) = {
            profiling::scope!("light queue: collect samples");
            // The rule's zero records land through the same placement as a job's block.
            let now = self.lp.stamp;
            for (coord, first, faces, tier) in ruled {
                sink(
                    store,
                    coord,
                    first,
                    zero_block(coord, &faces, cell, clamp, sky, tier),
                    now,
                );
            }
            let settings = BakeSettings {
                round: if view.samples.is_some() {
                    UNSLICED_ROUND
                } else {
                    self.settings.round
                },
                ..self.settings.clone()
            };
            let d = self
                .lp
                .collect(run, half, store, &settings, &mut sink, &mut |_| {}, bound);
            (d, settings)
        };
        // Each lap's placement moves from its stage to the placement's, its `wgpu` calls with
        // it.
        let (mut placed, mut placed_render) = (0.0, 0.0);
        let mut lap = |laps: &mut Laps, stage: usize| {
            laps.lap(stage);
            let p = place_ms.get() - placed;
            let r = place_render.get() - placed_render;
            placed = place_ms.get();
            placed_render = place_render.get();
            // The placement ran inside the lap; the clamp only absorbs rounding.
            laps.shift(stage, S_PLACE, p, r);
        };
        lap(&mut self.laps, S_COLLECT);
        let (cap, stretched, projected, in_flight_full, sent) = {
            profiling::scope!("light queue: submit");
            if !ring1.is_empty() {
                let ctx = JobCtx {
                    run,
                    settings: &settings,
                    round: settings.round.max(1),
                    rounds_cap: 0,
                };
                while let Some(k) = self
                    .lp
                    .pending
                    .iter()
                    .position(|j| ring1.contains(&j.coord.0))
                {
                    let Some(slot) = self.lp.free.pop() else {
                        break;
                    };
                    let job = self.lp.pending.remove(k).expect("found above");
                    let job_id = self.lp.alloc_job_id();
                    self.lp.new_tables.push((slot, job.coord));
                    self.lp.open.push(ctx.open(job, slot, job_id));
                }
                self.lp.promote(|c| ring1.contains(&c.0));
                // A ring-1 job opened with no live face (every brick it re-bakes left faceless by
                // the edit) has nothing to submit, so no read back would close it: it ends here,
                // its block to the sink, as a pending job with nothing to draw ends at its opening.
                self.lp.close_ended(run, store, &settings, &mut sink);
            }
            let (cap, stretched) = ring1_cap(&self.lp, RING1_STRETCH, cap, &ring1);
            // The projection the draw meets ([`BakeQueue::projection`]), for the pooled opening's
            // reading.
            let projected = pooled.then(|| {
                self.lp.samples_left() + super::lister::estimate_of(&self.listing, &self.fill)
            });
            let room = self.lp.in_flight() < bound;
            let in_flight_full = !room && !self.lp.idle();
            let sent = room
                && self
                    .lp
                    .dispatch(run, half, store, &settings, cap, &mut sink, &mut |_| {});
            (cap, stretched, projected, in_flight_full, sent)
        };
        lap(&mut self.laps, S_SUBMIT);
        let submitted = if sent { self.lp.last_samples } else { 0 };
        if unread < bound {
            // With nothing left to send, the pre-roll waits out what is in flight.
            let left = if sent { unread } else { 0 };
            let w = {
                profiling::scope!("light queue: collect samples");
                self.lp
                    .collect(run, half, store, &settings, &mut sink, &mut |_| {}, left)
            };
            d.add(&w);
            lap(&mut self.laps, S_COLLECT);
        }
        // To the function's end, then again in `close_step` to its lap.
        profiling::scope!("light queue: close");
        self.read_stats(&d, cap, submitted, in_flight_full);
        self.stats.submits = u64::from(sent);
        // A step that sent nothing with a submit slot free: out of rounds, every table slot
        // held, or nothing to do.
        self.stats.idle_steps += u64::from(!sent && !in_flight_full);
        self.stats.open_at_draw = if sent { self.lp.open_jobs() as u64 } else { 0 };
        self.stats.stretched = stretched;
        self.stats.projected = projected
            .filter(|_| sent)
            .map_or(0.0, |p| p as f64 / cap.max(1) as f64);
    }

    /// The submit stage's stats, and the price of a submit fed with what was read back: the
    /// samples drawn, kept or not, against the dispatches' time.
    pub(super) fn read_stats(
        &mut self,
        d: &SubmitDone,
        cap: u64,
        submitted: u64,
        in_flight_full: bool,
    ) {
        // The slice is sized by the GPU's own time for the submits read back, a frame or two
        // late; without timestamps it stays at the first guess, a fixed count.
        self.stats.cap = cap;
        self.stats.submitted = submitted;
        self.stats.plan_stops = self.lp.plan_stops;
        self.stats.slotless_stops = self.lp.slotless_stops;
        self.stats.steps = self.steps;
        self.stats.read_back = [self.lp.report.samples, self.lp.report.wasted];
        self.stats.in_flight_full += u64::from(in_flight_full);
        self.stats.samples = d.samples;
        self.stats.ms = d.gpu_ms.unwrap_or(d.seconds * 1e3);
        self.stats.read_submits = d.timed;
        self.stats.total_samples += d.samples;
        let st = &mut self.stats;
        st.class_samples = [0, 1].map(|k| st.class_samples[k] + d.class_samples[k]);
        st.class_ms = [0, 1].map(|k| st.class_ms[k] + d.class_ms[k]);
        self.stats.drawn = d.drawn;
        self.stats.ray_len = if d.rays > 0 {
            d.ray_len / d.rays as f64
        } else {
            0.0
        };
        if let Some(ms) = d.gpu_ms
            && d.drawn >= 4096
        {
            self.cost.read(d.timed, d.drawn, ms);
            self.dig_cost.read(d.drawn, d.dig_drawn, ms);
            self.stats.ns_per_sample = self.cost.mean_ns;
            (self.stats.fixed_ms, self.stats.cost_ns) = self.cost.price();
            self.stats.ring1_ns = self.dig_cost.ring1_ns.unwrap_or(0.0);
            self.stats.dig_ns = self.dig_cost.dig_ns.unwrap_or(0.0);
        }
    }

    /// The step's close and summaries stages, and its stats: the ended jobs' samples by where
    /// their chunk lies, the counts, and the stage times.
    fn close_step(
        &mut self,
        run: &BakeRun<'_>,
        store: &mut Store,
        view: &QueueView,
        t0: StepStart,
        opened_step: bool,
    ) {
        {
            profiling::scope!("light queue: close");
            // The ended jobs' samples by where their chunk lies now.
            let ended = self
                .lp
                .ended
                .as_mut()
                .map(std::mem::take)
                .unwrap_or_default();
            for (c, drawn) in ended {
                let class = self.view_class(c.0, self.eye, view);
                self.stats.view_samples[class] += drawn;
                let center = [0, 1, 2].map(|k| (c.0[k] * 64 + 32) as f32 - view.eye[k]);
                let cos: f32 = (0..3).map(|k| center[k] * view.forward[k]).sum();
                if class == VIEW_OUT && cos < 0.0 {
                    self.stats.passed_samples += drawn;
                }
            }
            let used = store.capacity() - 4 * store.free_words();
            self.stats.pool_high = self.stats.pool_high.max(used);
            let held = self
                .fade_links
                .held(self.frame, |c| store.blocks.contains_key(c));
            self.stats.from_bytes += held;
            self.stats.from_bytes_max = self.stats.from_bytes_max.max(held);
            self.land_waiting(run.mirror, store);
            self.pool_border_blocked = !self.pool_stale
                && !self.pool.is_empty()
                && self
                    .pool
                    .keys()
                    .all(|&c| self.is_border_blocked(run.mirror, c));
            if self.stats.rule_missed.landed_at.is_none() {
                if !self.view_waiting.is_empty() {
                    self.waiting_armed = true;
                } else if self.waiting_armed {
                    self.stats.rule_missed.landed_at = Some(self.steps);
                }
            }
            self.stats.jobs = self.lp.chunks().count() as u64;
            self.stats.fading = self.shader_fades.len() as u64;
            self.stats.digs_unapplied = self.shader_fades.digs_unapplied();
            self.stats.fade_held = self.lp.held_count;
            self.stats.coarse = store.coarse.len() as u64;
            self.stats.digs = (self.digs.len() + self.dig_open.len()) as u64;
            self.stats.reach = self.reach.len() as u64;
            self.stats.partial = self.partial.len() as u64;
            self.stats.provisional = self.provisional.len() as u64;
        }
        self.laps.lap(S_CLOSE);
        // The summaries' and parents' time ran inside the placement, the evictions
        // and the window's move: it moves to its own stage, from those in that order.
        let (mut summaries, mut summaries_render) = store.take_summary_ms();
        for stage in [S_PLACE, S_GONE, S_REWINDOW] {
            let (m, r) = self
                .laps
                .shift(stage, S_SUMMARIES, summaries, summaries_render);
            summaries -= m;
            summaries_render -= r;
        }
        self.stats.stages = StepStages {
            ms: self.laps.ms,
            render_ms: self.laps.render_ms(),
            bytes: self.laps.bytes(),
            // The span to the last lap's own read: the stages sum to it.
            total_ms: self.laps.at.duration_since(t0.at).as_secs_f64() * 1e3,
            opened: opened_step,
        };
    }
}

/// What the step's sink writes of the queue while the job loop is borrowed: a read-back block's
/// placement in the store, its fade, and the queue's books on its chunk.
struct Placement<'a> {
    gpu: &'a Shadow,
    /// [`BakeQueue::stale`].
    stale: &'a mut ChunkMap<u64>,
    fade_links: &'a mut super::fade_clock::FadeLinks,
    /// [`BakeQueue::shader_fades`].
    shader_fades: &'a mut ShaderFades,
    /// [`BakeQueue::shader_frame`].
    shader_frame: u32,
    stats: &'a mut QueueStats,
    job_coarse: &'a mut ChunkMap<bool>,
    job_count: &'a mut ChunkMap<u32>,
    block_count: &'a mut super::books::BlockCounts,
    job_eye: &'a mut ChunkMap<u64>,
    digs: &'a BTreeMap<[i32; 3], DigChunk>,
    dig_open: &'a mut ChunkMap<DigChunk>,
    reach: &'a mut std::collections::BTreeSet<[i32; 3]>,
    partial: &'a mut ChunkSet,
    job_partial: &'a mut ChunkSet,
    provisional: &'a mut ChunkSet,
    job_provisional: &'a mut ChunkSet,
    /// [`BakeQueue::touched`]: a chunk whose job's block is thrown away is a candidate again.
    touched: &'a mut ChunkSet,
    entered: &'a mut ChunkMap<(u64, bool)>,
    ages_first: &'a mut Vec<u32>,
    ages_full: &'a mut Vec<u32>,
    steps: u64,
    /// [`BakeQueue::frame`]: the clock of the fade counts ([`BakeQueue::fade_links`]).
    frame: u64,
    record: usize,
    /// [`BakeQueue::dig_store_hold`]: a dig's landing fades its sky visibilities too, from the
    /// held record.
    dig_store_hold: bool,
}

impl Placement<'_> {
    /// Places chunk `coord`'s block read back at `first`, or releases it when the chunk went
    /// stale after its job's `stamp` (a change in a later frame message) or left the mirror.
    fn place(
        &mut self,
        store: &mut Store,
        coord: ChunkCoord,
        first: u64,
        block: Vec<u32>,
        stamp: u64,
    ) {
        let coarse = self.job_coarse.remove(&coord.0).unwrap_or(false);
        let count = self.job_count.remove(&coord.0);
        self.job_eye.remove(&coord.0);
        let from_partial = self.job_partial.remove(&coord.0);
        let from_provisional = self.job_provisional.remove(&coord.0);
        let dug = self.dig_open.remove(&coord.0);
        let stale = self.stale.remove(&coord.0).is_some_and(|at| at > stamp);
        if stale || !self.gpu.is_mirrored(coord) {
            store.release(first, block.len() as u64);
            // The pool reads its candidacy again: a job opened and ended between two of its
            // reads is in neither job set it compares, and a chunk with no block is a
            // candidate once its job is gone.
            self.touched.insert(coord.0);
            // A dig job's bricks went back to the waiting digs at the edit; a whole chunk's
            // job that would have replaced a full block re-bakes whole.
            if dug.is_none()
                && self.gpu.is_mirrored(coord)
                && store.blocks.contains_key(&coord.0)
                && !store.is_coarse(coord)
            {
                self.reach.insert(coord.0);
            }
            return;
        }
        // The job's block lands: a whole dig's summary is made from its baked cells again once
        // its remaining unbaked bricks have landed too ([`Store::held_whole`]).
        if !self
            .digs
            .get(&coord.0)
            .is_some_and(|d| d.whole || d.whole_rest)
        {
            store.held_whole.remove(&coord.0);
        }
        if let Some(e) = self.entered.get_mut(&coord.0) {
            let age = u32::try_from(self.steps - e.0).unwrap_or(u32::MAX);
            if !e.1 {
                e.1 = true;
                self.ages_first.push(age);
            }
            if !coarse {
                self.ages_full.push(age);
                self.entered.remove(&coord.0);
            }
        }
        if let Some(d) = &dug {
            self.stats.digs_baked += 1;
            self.stats.dig_bricks += d.slots.len() as u64;
        }
        // A whole chunk's block carries its job's reach; a dig's keeps the rest of the
        // block's, and with it the flag.
        if dug.is_none() {
            if from_partial {
                self.partial.insert(coord.0);
            } else {
                self.partial.remove(&coord.0);
            }
            if from_provisional {
                self.provisional.insert(coord.0);
            } else {
                self.provisional.remove(&coord.0);
            }
        }
        let dug = dug.is_some();
        self.stats.baked += 1;
        // The table word's flag follows at the put below.
        store.mark_coarse(coord, coarse);
        if let Some(n) = count {
            self.block_count.insert(coord.0, n);
        }
        let old = store.blocks.get(&coord.0).map(|&(f, old_words)| {
            let same = store.words.get(&coord.0).is_some_and(|w| {
                w.len() == block.len() && w[..CHUNK_BRICKS] == block[..CHUNK_BRICKS]
            });
            (f, old_words, same)
        });
        match old {
            Some((f, _, true)) => {
                self.refade(store, coord, (first, f), block, dug);
            }
            Some((f, old_words, false)) => {
                self.stats.landings[LANDED_UNFADED] += 1;
                store.release(f, old_words);
                self.fade_links.clear(&coord.0);
                store.put(coord, first, block);
            }
            None => match store.light.chain(coord.0, store.missing) {
                // A first block under a fallback mode fades from the chain's value, read
                // before the block's own summary joins the chain (ADR-0053).
                Some(chain) => {
                    self.stats.landings[LANDED_FALLBACK] += 1;
                    count_chain_landing(&mut self.stats.landing_cells, &chain, &block, self.record);
                    self.first_fading(store, coord, first, block, chain);
                }
                None => {
                    self.stats.landings[LANDED_BARE] += 1;
                    store.put(coord, first, block);
                }
            },
        }
    }

    /// A first block over the missing-light chain (ADR-0108), `chain` the chain's record: one
    /// write, the light pass fading it from the record in its head. The parents take the
    /// block's summary at once. With the frame standing since the last step no frame showed
    /// the chain's value here, and the block is put with no fade.
    fn first_fading(
        &mut self,
        store: &mut Store,
        coord: ChunkCoord,
        first: u64,
        block: Vec<u32>,
        chain: [u32; 11],
    ) {
        if self.shader_fades.stalled() {
            store.put(coord, first, block);
            return;
        }
        let shape = FADE;
        store.put_fading(
            coord,
            first,
            block,
            shape,
            FadeFrom::Chain { record: chain },
        );
        self.shader_fades.start(coord.0, first, (shape, false, 1));
        self.fade_links.clear(&coord.0);
        self.fade_links.land(coord.0, self.frame, FADE, 0);
    }

    /// The same layout (ADR-0108): the block is written once at its job's place `first` and
    /// the light pass fades it from the old block, which stays at its place `f` until the fade
    /// ends. `dug`: a dig job's landing, over [`DIG_FADE`] frames.
    fn refade(
        &mut self,
        store: &mut Store,
        coord: ChunkCoord,
        (first, f): (u64, u64),
        block: Vec<u32>,
        dug: bool,
    ) {
        self.stats.landings[LANDED_REFADED] += 1;
        let frames = if dug { DIG_FADE } else { FADE };
        let old_words = {
            let from = store
                .words
                .get(&coord.0)
                .expect("checked in Placement::place");
            count_landing(&mut self.stats.landing_cells, from, &block, self.record);
            from.len() as u64
        };
        let beneath = self
            .fade_links
            .land(coord.0, self.frame, frames, 4 * old_words);
        if beneath > 0 {
            self.stats.fade_links[beneath.min(3) - 1][usize::from(dug)] += 1;
        }
        let vis = dug && self.dig_store_hold;
        let fades = &mut *self.shader_fades;
        if fades.stalled() {
            // No frame was shown since the last step: the block is put as it is.
            fades.forget(&coord.0);
            store.release(f, old_words);
            store.put(coord, first, block);
            return;
        }
        let shape = frames | if vis { FADE_VIS } else { 0 };
        let running = fades.links(&coord.0, f);
        store.begin_unit();
        let words = if running >= 2 {
            // A third link (a dig's job, which never waits; a refinement or a key re-bake
            // waits in the loop, `JobLoop::hold`): what the two links show is written once
            // as a block with no fade, and the new block fades from that.
            self.stats.fade_flattened += 1;
            let shown =
                super::fade_clock::shown_now(store, &coord.0, self.shader_frame, self.record);
            let mut shown = shown.unwrap_or_else(|| {
                store
                    .take_words(&coord.0)
                    .expect("checked in Placement::place")
            });
            store.flatten(coord, &mut shown);
            shown
        } else {
            store
                .take_words(&coord.0)
                .expect("checked in Placement::place")
        };
        let linked = running == 1;
        let from = FadeFrom::Block { words, linked };
        store.put_fading(coord, first, block, shape, from);
        store.end_unit();
        fades.start(coord.0, first, (shape, dug, 1 + u8::from(linked)));
    }
}

/// The submit's cap with the step's ring-1 dig jobs (`ring1`) open and ahead in `lp`: the
/// samples those open jobs have left to plan where they are over `cap` and at most `stretch`
/// ([`RING1_STRETCH`] in the queue) times it, so ring 1 is planned whole and no other job takes a
/// round; else `cap`. True where it stretched.
pub(super) fn ring1_cap(lp: &JobLoop, stretch: f64, cap: u64, ring1: &ChunkSet) -> (u64, bool) {
    if ring1.is_empty() {
        return (cap, false);
    }
    let left = lp.open_samples_left(|c| ring1.contains(c));
    let bound = (cap as f64 * stretch).floor() as u64;
    if left > cap && left <= bound {
        (left, true)
    } else {
        (cap, false)
    }
}

/// Allocation-free [`count_landing`] for a first block landing over the missing-light chain
/// (`vis == false`): only the 6 direction words can differ from `chain`'s masked values.
pub(super) fn count_chain_landing(
    cells: &mut [u64; 7],
    chain: &[u32; BRICK_WORDS],
    to: &[u32],
    record: usize,
) {
    let mask = chain[6] >> 16;
    let from_dir: [u32; 6] =
        std::array::from_fn(|f| if mask & (1 << f) != 0 { chain[f] } else { 0 });
    for &dir in &to[..CHUNK_BRICKS] {
        if dir == 0 {
            continue;
        }
        let run = (dir >> 11) as usize;
        for cell in (run - record..run).step_by(BRICK_WORDS) {
            cells[LANDING_DIRECTIONS] += u64::from(from_dir != to[cell..cell + 6]);
            cells[LANDING_RECORDS] += 1;
        }
    }
}

/// Counts into `cells` ([`QueueStats::landing_cells`]) the cells of a landing block `to` whose
/// words differ from `from`, what the pool shows as the fade starts, by read.
pub(super) fn count_landing(cells: &mut [u64; 7], from: &[u32], to: &[u32], record: usize) {
    for &dir in &to[..CHUNK_BRICKS] {
        if dir == 0 {
            continue;
        }
        let run = (dir >> 11) as usize;
        for cell in (run - record..run).step_by(BRICK_WORDS) {
            let (a, b) = (
                &from[cell..cell + BRICK_WORDS],
                &to[cell..cell + BRICK_WORDS],
            );
            let (v, tw) = (VIS_WORD, TINT_WORD);
            let flags = |w: u32| w & !0xFFFF;
            cells[LANDING_DIRECTIONS] += u64::from(a[..6] != b[..6]);
            if flags(a[v + 1]) != flags(b[v + 1]) {
                cells[LANDING_VIS_FLAG] += 1;
            } else if a[v..v + 2] != b[v..v + 2] {
                cells[LANDING_VIS] += 1;
            }
            let tinted = a[tw + 1] & SKY_TINT_BAKED != 0 && b[tw + 1] & SKY_TINT_BAKED != 0;
            if a[tw..tw + 2] != b[tw..tw + 2] {
                cells[if tinted {
                    LANDING_KEY
                } else {
                    LANDING_KEY_FLAG
                }] += 1;
            }
            cells[LANDING_TAIL] += u64::from(a[6] != b[6]);
            cells[LANDING_RECORDS] += 1;
        }
    }
}
