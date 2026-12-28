//! The run's edits: digs, fills, stamps and the bench, sent through the server tick, and the
//! save.

use crate::app::ms_since;
use crate::autopilot::Leg;
use crate::cave::{ROCK, vault};
use crate::edits::{
    BenchSum, FILL_RADIUS, edit_record, removed_line, unsupported_line, wedged_terminal_line,
};
use crate::hud::EditLine;
use crate::logic::{
    BENCH_CARVES, BENCH_VERB, BODY_STEP_VERB, CARVE_BODY_VERB, DETACH_VERB, DIG_VERB, DROP_VERB,
    DigEvent, DigInput, PILE_VERB, REACH, SETTLE_VERB, SPAWN_BODY_VERB, UnmatchedOp, pair_op,
};
use crate::now;
use crate::run::Run;
use svet_app::Gpu;
use svet_net::Event;
use svet_render::wgpu;
use svet_world::{EditError, EditResult, FIXED_ONE, Fixed3, LogFile, OpResult};

/// The fly-through's server tick rate, whatever the frame rate.
const TICK_HZ: u32 = 60;
/// The most ticks one frame runs; a longer stall drops its excess (`FixedStep`).
const TICK_CAP: u32 = 4;

/// The server tick's accumulator at `TICK_HZ`, capped at `TICK_CAP` a frame.
pub(crate) fn tick_step() -> svet_runtime::tick::FixedStep {
    svet_runtime::tick::FixedStep::new(TICK_HZ, TICK_CAP)
}

impl Run {
    /// Prints the edit's line and keeps it for the HUD.
    pub(crate) fn record_edit(&mut self, verb: &'static str, r: &EditResult, ms: f64) {
        println!("{}", self.note_edit(verb, r, ms));
    }

    /// Keeps the edit for the HUD's last-edit row without printing it, for an edit whose
    /// printed line has another form (the collapse's drops and removals); returns the record.
    pub(crate) fn note_edit(&mut self, verb: &'static str, r: &EditResult, ms: f64) -> &EditLine {
        self.hud
            .stats
            .last_edit
            .insert(edit_record(verb, r, &self.world.materials(), ms))
    }

    /// Keeps the coarse grid, walkable map, streamer clip overlay and frame history current with
    /// `r` (`svet_runtime::edit::note_edit`).
    pub(crate) fn edited(&mut self, r: &EditResult) {
        let t = now();
        let (coarse, walkable) = match self.coarse.as_mut() {
            Some(c) => (Some(&mut c.grid), Some(&mut c.map)),
            None => (None, None),
        };
        let notes = svet_runtime::edit::note_edit(
            &self.world,
            r,
            svet_runtime::edit::EditTargets {
                coarse,
                walkable,
                streamer: self.stream.as_mut().map(|s| &mut s.streamer),
                frame: self.gfx.as_mut().map(|g| &mut g.frame),
            },
        );
        if let Some(c) = self.coarse.as_mut() {
            c.last = Some((notes.coarse_changes.len(), ms_since(t) * 1e3));
        }
        self.record_edit_wave_impulse(r);
    }

    /// Stamps a settled rubble talus prefab into air via the server tick so `GpuWorld` and
    /// `bake::Store` immediately recalculate surface lighting and shadows over the rubble.
    pub(crate) fn submit_talus_stamp(
        &mut self,
        origin: svet_world::VoxelCoord,
        prefab: svet_world::Prefab,
    ) {
        let Some(net) = self.net.as_mut() else {
            return;
        };
        if let Ok(op) = net.register_into_air_stamp(std::sync::Arc::new(prefab), origin) {
            self.submit_direct(op);
        }
    }

    /// Emits dialed-down `5 cm` Tier 3 GPU micro-rubble chips for world carves, erase stamps, and
    /// off-grid rigid-body carves, mapping each material through `Material::debris`, and settles a
    /// modest surface rubble layer onto the terrain below when `settle_surface` is true
    /// (ADR-0138, Plan 0196).
    fn record_applied_rubble(
        &mut self,
        op: &svet_world::Op,
        result: &OpResult,
        settle_surface: bool,
    ) {
        let seed = self.modes.walkers.bodies.next_rubble_seed() ^ (self.args.seed as u32);
        let mut talus = None;
        let spawns = match (op, result) {
            (svet_world::Op::Edit(edit), OpResult::Edit(r))
                if matches!(edit.mode, svet_world::Mode::Carve) =>
            {
                self.modes.walkers.bodies.note_rubble_wake();
                let mats = self.world.materials();
                if settle_surface {
                    talus = crate::rubble::talus_from_edit(&self.world, r, &mats, seed);
                }
                crate::rubble::spawns_from_edit(r, &mats, seed, crate::rubble::RUBBLE_FRAME_CAP)
            }
            (
                svet_world::Op::Stamp {
                    policy: svet_world::StampPolicy::Erase,
                    ..
                },
                OpResult::Edit(r),
            ) => {
                self.modes.walkers.bodies.note_rubble_wake();
                let mats = self.world.materials();
                if settle_surface {
                    talus = crate::rubble::talus_from_edit(&self.world, r, &mats, seed);
                }
                crate::rubble::spawns_from_edit(r, &mats, seed, crate::rubble::RUBBLE_FRAME_CAP)
            }
            (_, OpResult::CarveBody(cb)) => crate::rubble::spawns_from_carve_body(
                cb,
                &self.world.materials(),
                seed,
                crate::rubble::RUBBLE_FRAME_CAP,
            ),
            _ => return,
        };
        if let Some((origin, prefab)) = talus {
            self.submit_talus_stamp(origin, prefab);
        }
        self.modes.walkers.bodies.push_rubble_spawns(spawns);
    }

    /// Emits a shallow-water [`svet_render::WaveImpulse`] when a `Mode::Fill` displaces `LIQUID`
    /// voxels or a shoreline `Mode::Carve` floods/disturbs an adjacent water surface
    /// (ADR-0135, Plan 0184 Phase 3).
    fn record_edit_wave_impulse(&mut self, r: &EditResult) {
        let Some((lo, hi)) = r.aabb else {
            return;
        };
        let mats = self.world.materials();
        if !mats.has_liquid() {
            return;
        }
        let displaced_liq: u32 = r
            .changed_from
            .iter()
            .filter(|&&(m, _)| mats.is_liquid(m))
            .map(|&(_, n)| n)
            .sum();
        let mid = [0, 1, 2].map(|k| (lo.0[k] + hi.0[k]) / 2);
        let xs = [lo.0[0] - 1, mid[0], hi.0[0] + 1];
        let ys = [lo.0[1] - 1, mid[1], hi.0[1] + 1];
        let z_lo = lo.0[2].saturating_sub(1);
        let z_hi = hi.0[2].saturating_add(2);
        let mut best_surf_z: Option<i32> = None;
        let mut liq_samples = 0u32;
        for y in ys {
            for x in xs {
                for z in (z_lo..=z_hi).rev() {
                    let Some(m) = self.world.material_at(svet_world::VoxelCoord([x, y, z])) else {
                        continue;
                    };
                    if mats.is_liquid(m) {
                        liq_samples += 1;
                        let above = self
                            .world
                            .material_at(svet_world::VoxelCoord([x, y, z + 1]))
                            .unwrap_or(svet_world::AIR);
                        if !mats.is_liquid(above) {
                            let top = z + 1;
                            best_surf_z = Some(best_surf_z.map_or(top, |cur| cur.max(top)));
                            break;
                        }
                    }
                }
            }
        }
        if displaced_liq == 0 && liq_samples == 0 {
            return;
        }
        let vs = self.world.voxel_size();
        let z_surf_vox = best_surf_z.unwrap_or(hi.0[2] + 1);
        let cx_m = 0.5 * (lo.0[0] as f32 + hi.0[0] as f32 + 1.0) * vs;
        let cy_m = 0.5 * (lo.0[1] as f32 + hi.0[1] as f32 + 1.0) * vs;
        let span_x = (hi.0[0] - lo.0[0] + 1).max(1) as f32;
        let span_y = (hi.0[1] - lo.0[1] + 1).max(1) as f32;
        let radius_m = (0.35 * span_x.hypot(span_y) * vs).clamp(0.25, 2.5);
        let changed_total: u32 = r.changed_from.iter().map(|&(_, n)| n).sum();
        let vol_m3 = if displaced_liq > 0 {
            (displaced_liq as f32 * vs * vs * vs * 2.2).clamp(0.06, 0.75)
        } else {
            -((changed_total.max(8) as f32) * vs * vs * vs * 0.85).clamp(0.06, 0.55)
        };
        self.modes
            .walkers
            .bodies
            .push_wave_impulse(svet_render::WaveImpulse {
                pos_xy_m: [cx_m, cy_m],
                z_surf_m: z_surf_vox as f32 * vs,
                radius_m,
                dv_dt_m3_s: vol_m3 * (TICK_HZ as f32),
                vel_xy_m_s: [0.0, 0.0],
                _pad: 0.0,
            });
    }

    pub(crate) fn coarse_line(&self) -> String {
        match &self.coarse {
            None => "coarse: not kept while streaming".to_owned(),
            Some(c) => c.line(),
        }
    }

    pub(crate) fn camera_ray(&self) -> (Fixed3, [i64; 3]) {
        let c = &self.fly.camera;
        let origin = c
            .position
            .to_array()
            .map(|v| (v * FIXED_ONE as f32).floor() as i64);
        let dir = c
            .basis()
            .0
            .to_array()
            .map(|v| (v * FIXED_ONE as f32).round() as i64);
        (Fixed3(origin), dir)
    }

    pub(crate) fn send(&self, input: DigInput) {
        if let Some(net) = &self.net {
            net.client.send_input(input.encode());
        }
    }

    /// Left click: a dig along the camera ray.
    pub(crate) fn dig(&mut self) {
        let (origin, dir) = self.camera_ray();
        if let Some(audio) = self.audio.as_mut() {
            let t = self
                .world
                .raycast(origin, dir, REACH)
                .ok()
                .flatten()
                .map_or(REACH, |h| h.t);
            audio.dig_point = Some(
                [0, 1, 2].map(|k| (origin.0[k] + dir[k] * t / FIXED_ONE) as f32 / FIXED_ONE as f32),
            );
        }
        self.send(DigInput::Dig {
            origin,
            dir,
            radius: self.modes.dig_radius,
        });
    }

    /// `P`: a stamp input, the vault (registered on the server by its content id) at the
    /// first solid voxel the camera ray enters.
    pub(crate) fn stamp(&mut self) {
        let (origin, dir) = self.camera_ray();
        self.send(DigInput::Stamp {
            origin,
            dir,
            prefab: vault().id(),
        });
    }

    /// `P`: drop an interactive rigid-body prop (`wooden crate` `600 kg/m^3`, `wooden plank`
    /// `550 kg/m^3`, or `stone boulder` `2600 kg/m^3`) in front of the camera (ADR-0127, ADR-0135).
    /// Planks spawn tilted at `~40 deg` with gentle horizontal drift to showcase metacentric
    /// self-righting and bow wakes; boulders toss forward and sink under Morison drag.
    pub(crate) fn drop_prop(&mut self) {
        if self.net.is_none() {
            return;
        }
        let idx = self.modes.walkers.bodies.next_prop % crate::entities::bodies::PROP_COUNT;
        self.modes.walkers.bodies.next_prop = self.modes.walkers.bodies.next_prop.wrapping_add(1);
        self.drop_prop_kind(idx);
    }

    /// Drops built-in rigid-body prop `prop_idx` (`0 = crate`, `1 = plank`, `2 = boulder`) in
    /// front of the camera (used by both `KeyP` and `BeltItem::Prop` placement, Plan 0184 &
    /// Plan 0198 Phase 1).
    pub(crate) fn drop_prop_kind(&mut self, prop_idx: usize) {
        let props = {
            let Some(net) = self.net.as_mut() else {
                return;
            };
            match net.ensure_props() {
                Ok(res) => res,
                Err(e) => return self.say(e),
            }
        };
        let (spec, prefab) = props[prop_idx % props.len()];
        let (mut origin, dir) = self.camera_ray();
        // When dropping from air toward a water surface within the 3.0 m drop reach, lift `origin`
        // so the prop always spawns ~1.0 m above the water surface and produces an aerial splash.
        if dir[2] < 0 && self.world.materials().has_liquid() {
            let mats = self.world.materials();
            let cam_v = crate::edits::voxel_of(self.fly.camera.position);
            let cam_in_liq = self
                .world
                .material_at(cam_v)
                .is_some_and(|m| mats.is_liquid(m));
            if !cam_in_liq
                && let Ok(runs) =
                    self.world
                        .trace_materials(origin, dir, crate::logic::PROP_DROP_DEFAULT)
                && let Some(first_liq) = runs.into_iter().find(|run| mats.is_liquid(run.material))
            {
                let below = ((crate::logic::PROP_DROP_DEFAULT - first_liq.t0).max(0) * (-dir[2]))
                    / FIXED_ONE;
                origin.0[2] = origin.0[2].saturating_add(below + 10 * FIXED_ONE);
            }
        }
        let (rot_q30, lin_vel, ang_vel) = match spec.slug {
            "plank" => (
                svet_physics::quat_q30_from_axis_angle([1, 0, 0], 46_000),
                Fixed3([dir[0] / 3, dir[1] / 3, 0]),
                [1200, 350, 0],
            ),
            "boulder" => (
                svet_physics::QUAT_Q30_IDENTITY,
                Fixed3(dir.map(|c| c / 2)),
                [900, 600, 0],
            ),
            _ => (
                svet_physics::QUAT_Q30_IDENTITY,
                Fixed3([dir[0] / 3, dir[1] / 3, 0]),
                [300, 150, 0],
            ),
        };
        let next_total = self.modes.walkers.bodies.total + 1;
        self.send(DigInput::DropProp {
            origin,
            dir,
            prefab,
            rot_q30,
            lin_vel,
            ang_vel,
        });
        let words = format!("dropped {} ({next_total} bodies)", spec.hud_label);
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
    }

    /// Right click: a fill where the camera ray hits.
    pub(crate) fn fill(&mut self) {
        let (origin, dir) = self.camera_ray();
        self.send(DigInput::Fill {
            origin,
            dir,
            radius: FILL_RADIUS,
            material: ROCK,
        });
    }

    /// `B`: a bench input, its carves seeded from `--seed` and the count of benches so far,
    /// centred on the camera's voxel.
    pub(crate) fn bench(&mut self) {
        let origin = self
            .fly
            .camera
            .position
            .to_array()
            .map(|v| v.floor() as i64);
        let seed = self.args.seed ^ self.bench_runs.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.bench_runs += 1;
        self.send(DigInput::Bench { origin, seed });
    }

    /// The frame's server ticks, as many as `tick_step` yields for the frame (a window feeds it
    /// `dt`, a headless run one period, so a headless run and its vectors and goldens tick
    /// once a frame), each followed by the client's events (`tick_server`). A tick that
    /// finished a bench syncs the mirror at once and prints the bench line.
    pub(crate) fn tick(&mut self, gpu: &Gpu, dt: f32) {
        let frame_us = if self.args.headless {
            self.tick_step.period_us()
        } else {
            (f64::from(dt.max(0.0)) * 1e6) as u64
        };
        for _ in 0..self.held.ticks(&mut self.tick_step, frame_us) {
            let (benches, refused, ms) = self.tick_server();
            if benches > 0 {
                self.bench_sync(gpu, benches * BENCH_CARVES, refused, ms);
            }
        }
    }

    /// The autopilot's dig: an applied or refused op of sequence `seq` that is the autopilot's
    /// carve goes back to it as its result. An applied one still reaches `edited` as an op no
    /// logic line names.
    fn pilot_carved(&mut self, seq: u32, event: &Event) {
        if let Some(p) = self.pilot.as_mut()
            && p.leg == Leg::Carve(seq)
        {
            p.carved = Some(match event {
                Event::Applied { result, .. } => Ok(result.edit_result()),
                Event::Refused { error, .. } => Err(*error),
                _ => unreachable!("matched as applied or refused"),
            });
        }
    }

    /// Submits an op directly to the server (bypassing `DigLogic`) and records its `seq` so
    /// [`Run::tick_server`] routes its result separately from `DigLogic`'s `pair_op` indices.
    pub(crate) fn submit_direct(&mut self, op: impl Into<svet_world::Op>) -> Option<u32> {
        let seq = self.net.as_ref().map(|n| n.server.submit(op))?;
        self.direct_seqs.insert(seq);
        Some(seq)
    }

    /// Bakes the aimed (else newest) placed entity via [`svet_entity::bake_pose`] and submits
    /// an `IntoAir` world stamp (wire kind `11`, Plan 0192 Phase 2, ADR-0069), holding the GPU
    /// entity visual frozen until `GpuWorld::sync` finishes uploading the dirty chunks.
    pub(crate) fn entity_into_world(&mut self) {
        let t0 = now();
        let (k, label, baked) = match self.modes.walkers.prepare_world_stamp() {
            Ok(v) => v,
            Err(why) => {
                self.say(why);
                return;
            }
        };
        let bake_ms = ms_since(t0);
        let written = baked.prefab.written_count();
        let prefab = std::sync::Arc::new(baked.prefab);
        let op = match self.net.as_mut() {
            Some(net) => match net.register_into_air_stamp(prefab, baked.origin) {
                Ok(op) => op,
                Err(e) => {
                    self.say(format!("into the world: {e}"));
                    return;
                }
            },
            None => {
                self.say("into the world: read-only replay");
                return;
            }
        };
        let Some(seq) = self.submit_direct(op) else {
            return;
        };
        self.modes.walkers.commit_world_stamp(k, seq);
        let words = format!("{label} into the world: {written} voxels ({bake_ms:.2} ms)");
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
    }

    /// Pops one slab batch from `staged_queue` (if any) and steps detached debris bodies.
    fn drain_staged_queue(&mut self) {
        if self.net.is_none() {
            return;
        }
        if let Some(batch) = self.staged_queue.pop_front() {
            for op in batch {
                self.submit_direct(op);
            }
        }
        if self.staged_body_steps {
            let awake = self.net.as_ref().map_or(0, |net| {
                net.bodies
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .awake_count()
            });
            if awake > 0 {
                self.submit_direct(svet_world::Op::BodyStep { ticks: 1 });
            } else {
                self.staged_body_steps = false;
            }
        }
    }

    /// Unions all `demolish` `Erase` AABBs from this tick, queries `find_unsupported` once, and
    /// detaches undercut regions.
    fn collapse_erased_aabbs(
        &mut self,
        erase_aabbs: &[(svet_world::VoxelCoord, svet_world::VoxelCoord)],
    ) {
        if erase_aabbs.is_empty() {
            return;
        }
        let collapse = {
            let Some(net) = self.net.as_ref() else {
                return;
            };
            crate::structures::collapse_after_erases(
                &self.world,
                net.server.coarse(),
                erase_aabbs,
                true,
                crate::logic::RUBBLE,
            )
        };
        if !collapse.is_empty() {
            let mut has_detach = false;
            for op in collapse {
                if matches!(op, svet_world::Op::Detach { .. }) {
                    has_detach = true;
                }
                self.submit_direct(op);
            }
            if has_detach {
                self.staged_body_steps = true;
            }
        }
    }

    /// One server tick and the client's events: says the logic's lines (`Run::say`), keeps the coarse
    /// grid and the frame's history current with every applied op (those a logic line names
    /// and those none does, such as the ops a logic applied in a tick it then failed), and
    /// returns the benches completed, their refused carves and the tick's milliseconds.
    pub(crate) fn tick_server(&mut self) -> (usize, usize, f64) {
        self.drain_staged_queue();
        if self.net.is_none() {
            return (0, 0, 0.0);
        }
        // `--vox-op`'s ops go in on the first tick: a stamp past residency finishes as the
        // chunks arrive (ADR-0066).
        if let Some(v) = self.vox_ops.take() {
            println!("vox op: {} ops submitted", v.ops.len());
            for op in v.ops {
                self.submit_direct(op);
            }
        }
        let Some(net) = self.net.as_mut() else {
            return (0, 0, 0.0);
        };
        let t = now();
        let report = crate::profiler::scoped!("net: server tick", net.server.tick());
        let ms = ms_since(t);
        let failures: Vec<String> = [report.restart, report.logic_error]
            .into_iter()
            .flatten()
            .filter_map(|e| net.logic_failure(&e))
            .collect();
        let events = net.client.poll();
        let placed = self
            .structure_placed
            .take()
            .map(|p| (placed_tally(&events, &p.seqs), p.words));
        for line in failures {
            self.say(line);
        }

        // The tick's logic ops in the order they arrived, each taken when the logic's event
        // names it, and each one's tick; direct `Run` submissions (`direct_seqs`) are routed
        // separately so they never shift `pair_op` indices.
        let mut ops: Vec<Option<Event>> = Vec::new();
        let mut ticks: Vec<u64> = Vec::new();
        let mut direct_events: Vec<Event> = Vec::new();
        let mut bench = BenchSum::default();
        let mut benches = (0, 0);
        for event in events {
            let (tick, bytes) = match event {
                Event::Logic { tick, bytes } => (tick, bytes),
                Event::Applied { tick, seq, .. } | Event::Refused { tick, seq, .. } => {
                    self.pilot_carved(seq, &event);
                    if self.direct_seqs.remove(&seq) {
                        direct_events.push(event);
                        continue;
                    }
                    ticks.push(tick);
                    ops.push(Some(event));
                    continue;
                }
                // `Desync`, `Lost` and what a later `Event` adds: no op, no logic line.
                _ => continue,
            };
            for line in String::from_utf8_lossy(&bytes).lines() {
                let DigEvent::Op { index, verb } = DigEvent::decode(line) else {
                    let unsup = unsupported_line(&self.world.materials(), line);
                    match unsup {
                        Some(l) => {
                            if let Some(c) = self.coarse.as_mut() {
                                c.query = Some(c.query.map_or(1, |n| n + 1));
                            }
                            self.say(l);
                        }
                        None => {
                            let wedged = wedged_terminal_line(&self.world.materials(), line);
                            match wedged {
                                Some(l) => self.say(l),
                                None => self.say(line),
                            }
                        }
                    }
                    continue;
                };
                let op = pair_op(&ticks, tick, index, verb)
                    .ok()
                    .and_then(|i| ops[i].take())
                    .ok_or(UnmatchedOp {
                        tick,
                        index,
                        verb,
                        ops: ticks.iter().filter(|&&t| t == tick).count(),
                    });
                let (applied_op, result) = match op {
                    Ok(Event::Applied { op, result, .. }) => (Some(op), Ok(result)),
                    Ok(Event::Refused { error, .. }) => (None, Err(error)),
                    Ok(_) => continue,
                    Err(e) => {
                        println!("logic: {e}");
                        continue;
                    }
                };
                let verb = verb.name();
                if let Ok(r) = &result {
                    self.edited(&r.edit_result());
                    if let Some(op_ref) = &applied_op {
                        self.record_applied_rubble(op_ref, r, verb != BENCH_VERB);
                    }
                }
                if verb == DIG_VERB
                    && result.is_ok()
                    && let Some(c) = self.coarse.as_mut()
                {
                    // The region lines that follow this dig's are what its query found.
                    c.query = Some(0);
                }
                if verb != BENCH_VERB {
                    self.record_logic_op(verb, result, ms);
                    continue;
                }
                let result = result.map(|r| r.edit_result());
                match result {
                    Ok(r) => {
                        for (m, n) in r.changed_from {
                            *bench.counts.entry(m).or_default() += n;
                        }
                        bench.touched.extend(r.touched);
                    }
                    Err(_) => bench.refused += 1,
                }
                bench.carves += 1;
                if bench.carves == BENCH_CARVES {
                    let done = std::mem::take(&mut bench);
                    let total = EditResult {
                        changed_from: done.counts.into_iter().collect(),
                        touched: done.touched.into_iter().collect(),
                        aabb: None,
                        skipped: 0,
                    };
                    self.record_edit("carved", &total, ms);
                    benches = (benches.0 + 1, benches.1 + done.refused);
                }
            }
        }
        let chunks = self
            .finish_unmatched_events(direct_events.into_iter().chain(ops.into_iter().flatten()));
        if let Some((tally, words)) = placed {
            self.placed_notice(&tally, &words, chunks);
        }
        (benches.0, benches.1, ms)
    }

    /// Processes applied ops submitted directly by `Run` (staged reveals, demolitions, structure
    /// placements, autopilot carves) or left unmatched by logic: updates coarse/frame state,
    /// triggers support collapse on `Erase` stamps, settles debris bodies evicted by direct
    /// `Op::BodyStep`, and returns the distinct chunk count for placement notices.
    fn finish_unmatched_events(&mut self, events: impl IntoIterator<Item = Event>) -> usize {
        let mut chunks = std::collections::BTreeSet::new();
        let mut erase_aabbs = Vec::new();
        let mut pending_settles = Vec::new();
        for event in events {
            match event {
                Event::Applied {
                    seq, op, result, ..
                } => {
                    let r = result.edit_result();
                    if self
                        .modes
                        .walkers
                        .note_stamp_applied(seq, r.touched.clone())
                    {
                        self.note_edit("stamped", &r, 0.0);
                    }
                    chunks.extend(r.touched.iter().copied());
                    if matches!(
                        op,
                        svet_world::Op::Stamp {
                            policy: svet_world::StampPolicy::Erase,
                            ..
                        }
                    ) && r
                        .changed_from
                        .iter()
                        .any(|&(m, n)| m != svet_world::AIR && n > 0)
                        && let Some(aabb) = r.aabb
                    {
                        erase_aabbs.push(aabb);
                    }
                    if let OpResult::BodyStep(s) = &result {
                        pending_settles.extend(s.pending_settle.iter().copied());
                    }
                    self.edited(&r);
                    self.record_applied_rubble(&op, &result, true);
                }
                Event::Refused { seq, .. } => {
                    self.modes.walkers.note_stamp_refused(seq);
                }
                _ => {}
            }
        }
        self.collapse_erased_aabbs(&erase_aabbs);
        for body_id in pending_settles {
            self.submit_direct(svet_world::Op::Settle { body_id });
        }
        chunks.len()
    }

    fn record_logic_op(
        &mut self,
        verb: &'static str,
        result: Result<OpResult, EditError>,
        ms: f64,
    ) {
        match result {
            // A drop happens every tick a region falls, and a pile ends a fall the logic's
            // line reports: kept for the HUD only.
            Ok(r) if verb == DROP_VERB || verb == PILE_VERB => {
                if r.aabb().is_some() {
                    self.note_edit(verb, &r.edit_result(), ms);
                }
            }
            // Physics steps and prop spawns run cleanly without per-tick spam.
            Ok(_) if verb == BODY_STEP_VERB || verb == SPAWN_BODY_VERB => {}
            Ok(OpResult::Detach(d)) => {
                println!(
                    "detached: body #{}, {} ({} chunks, {ms:.2} ms)",
                    d.body_id,
                    crate::edits::counts_line(&self.world.materials(), &d.detached),
                    d.touched.len()
                );
                self.note_edit(verb, &OpResult::Detach(d).edit_result(), ms);
            }
            Ok(OpResult::Settle(s)) => {
                if s.aabb.is_some() {
                    self.note_edit(verb, &OpResult::Settle(s).edit_result(), ms);
                }
            }
            Ok(OpResult::CarveBody(cb)) => {
                if !cb.removed.is_empty() {
                    println!(
                        "carved body #{}: {} (spawned {}, survived {}, {ms:.2} ms)",
                        cb.body_id,
                        crate::edits::counts_line(&self.world.materials(), &cb.removed),
                        cb.spawned.len(),
                        cb.survived
                    );
                    let r = EditResult {
                        changed_from: cb.removed,
                        touched: Vec::new(),
                        aabb: None,
                        skipped: 0,
                    };
                    self.note_edit(verb, &r, ms);
                }
            }
            // The logic's refused line reports these.
            Err(_)
                if verb == DROP_VERB
                    || verb == PILE_VERB
                    || verb == DETACH_VERB
                    || verb == SPAWN_BODY_VERB
                    || verb == BODY_STEP_VERB
                    || verb == SETTLE_VERB
                    || verb == CARVE_BODY_VERB => {}
            Ok(OpResult::Remove(r)) => {
                println!("{}", removed_line(&self.world.materials(), &r));
                self.note_edit(verb, &r.edit_result(), ms);
            }
            Ok(r) => self.record_edit(verb, &r.edit_result(), ms),
            Err(e) => println!("{verb}: refused, {e}"),
        }
    }

    /// The placed notice of a structure's click: what the tick applied and refused of its ops,
    /// the chunks they touched and the placements still pending, on the HUD and in the log.
    fn placed_notice(&mut self, tally: &PlacedTally, words: &str, chunks: usize) {
        let pending = self.world.store().pending_placements();
        let mut words = format!(
            "{words}: {} ops, {chunks} chunks now, {pending} pending",
            tally.applied
        );
        if let Some(why) = &tally.first_refusal {
            words.push_str(&format!(", {} refused ({why})", tally.refused));
        }
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
    }

    /// The mirror sync after a bench, timed, with the bench line; with the field's band slots,
    /// the field pass over the carves timed alone.
    pub(crate) fn bench_sync(&mut self, gpu: &Gpu, carves: usize, refused: usize, edits_ms: f64) {
        let Some(gfx) = self.gfx.as_mut() else { return };
        let t = now();
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let synced = gfx.mirror.sync(&self.world, &mut enc);
        let sync_ms = ms_since(t);
        gpu.queue.submit([enc.finish()]);
        match synced {
            Ok(s) => println!(
                "bench: {carves} carves of radius 1 m within 10 m ({refused} refused): \
                 edits {edits_ms:.2} ms CPU; sync uploaded {} B ({} bricks, \
                 {} chunks, {} visited, {} writes) in {:.2} ms",
                s.bytes, s.bricks, s.chunks, s.chunks_visited, s.writes, sync_ms
            ),
            Err(e) => println!("bench: sync failed, {e}"),
        }
    }

    /// Pages sleeping `Prop`s out when host chunks leave `Tier::Full` (`demoted` / `evicted`),
    /// queues sleeping `Debris` for settle, and restores paged `Prop`s when chunks enter
    /// `Tier::Full` (ADR-0137).
    pub(crate) fn sync_paged_props(&mut self, events: &svet_world::StreamEvents) {
        let Some(net) = self.net.as_mut() else {
            return;
        };
        let mut settle_ids = Vec::new();
        {
            let mut bw = net
                .bodies
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for &coord in events.demoted.iter().chain(&events.evicted) {
                match bw.page_out_chunk(coord, &mut net.paged_props) {
                    Ok((_, debris)) => settle_ids.extend(debris),
                    Err(e) => eprintln!("props: page-out {:?} failed: {e}", coord.0),
                }
            }
            let materials = self.world.materials();
            for &(coord, tier) in &events.loaded {
                if tier == svet_world::stream::Tier::Full
                    && let Err(e) = bw.page_in_chunk(coord, &materials, &mut net.paged_props)
                {
                    eprintln!("props: page-in {:?} failed: {e}", coord.0);
                }
            }
        }
        for id in settle_ids {
            self.submit_direct(svet_world::Op::Settle { body_id: id.0 });
        }
    }

    /// `--save`: the session's log file, and the world's hash.
    pub(crate) fn save(&self) {
        let (Some(path), Some(net)) = (&self.args.save, &self.net) else {
            return;
        };
        let file = LogFile {
            seed: self.args.seed,
            source_version: crate::setup::ore_kinds(&self.args, &self.world.materials()).version(),
            extent: self.world.extent(),
            ops: net.server.ops().clone(),
            inputs: net.server.inputs().clone(),
            prefabs: net.server.prefabs().subset(net.server.ops().prefab_ids()),
            materials: self.world.appended_materials(),
        };
        println!("world hash 0x{:016x}", self.world.voxel_hash());
        let written = crate::write_log_file(path, &file);
        match written {
            Ok(()) => println!(
                "saved {} inputs, {} ops to {}",
                file.inputs.len(),
                file.ops.len(),
                path.display()
            ),
            Err(e) => eprintln!("save to {} failed: {e}", path.display()),
        }
    }
}

/// A placement's ops among a tick's events ([`crate::run::PlacedNotice::seqs`]): how many the
/// server applied and refused, and the first refusal's reason.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PlacedTally {
    pub(crate) applied: usize,
    pub(crate) refused: usize,
    pub(crate) first_refusal: Option<String>,
}

/// [`PlacedTally`] of the ops `seqs` names in `events`.
pub(crate) fn placed_tally(events: &[Event], seqs: &[u32]) -> PlacedTally {
    let mut t = PlacedTally::default();
    for e in events {
        match e {
            Event::Applied { seq, .. } if seqs.contains(seq) => t.applied += 1,
            Event::Refused { seq, error, .. } if seqs.contains(seq) => {
                t.refused += 1;
                t.first_refusal.get_or_insert_with(|| error.to_string());
            }
            _ => {}
        }
    }
    t
}
