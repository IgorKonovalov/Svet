//! Profiler freeze, arming, snapshot/timing queries, thumbnail tap lifecycle, bundle export, and
//! viewport pose replay helpers on [`Run`] (ADR-0126, Plan 0186, Plan 0193).

use crate::path::Drive;
use crate::profiler::freeze;
use crate::run::Run;
use crate::run::keys::note;

impl Run {
    /// The debug page's `profiler dump` action: exports a timestamped bundle under
    /// `live/profiles/profile-<secs>/` and refreshes `live/profiles/latest/`.
    pub(crate) fn profiler_dump_action(&mut self) {
        let res = if crate::profiler::BUILT {
            self.export_profile_bundle(None, freeze::epoch_secs())
        } else {
            Err(crate::profiler::NOT_BUILT.to_owned())
        };
        match res {
            Ok(path) => self.say(format!("profiler: dump written to {}", path.display())),
            Err(why) => self.say(why),
        }
    }

    /// The readings page's `profiler page`: the profiler's page in place of the `perf` page's
    /// rows, the overlay on that page, or the stats rows again.
    pub(crate) fn flip_profiler_page(&mut self) {
        let on = !self.modes.diag.profiler_page;
        self.modes.diag.profiler_page = on;
        self.hud.profiler_page = on;
        if on {
            self.show_page(crate::hud::pages::Page::Perf);
        }
        self.say(if on {
            "profiler: page shown"
        } else {
            "profiler: the stats rows again"
        });
    }

    /// The profiler armed to freeze on the next frame over the frame's line, or disarmed.
    /// Arming shows the overlay and the profiler page, whose state row says so.
    pub(crate) fn arm_freeze(&mut self, on: bool) {
        self.hud.armed = on;
        if on {
            self.hud.profiler_capturing = true;
            self.reset_thumb_tap();
        } else {
            self.hud.profiler_arm_threshold_ms = None;
        }
        self.modes.diag.profiler_armed = on;
        if on {
            self.show_page(crate::hud::pages::Page::Perf);
            self.hud.profiler_page = true;
            self.modes.diag.profiler_page = true;
            self.hud.page_age = super::hud_feed::PAGE_EVERY;
        }
    }

    /// Idle-proof armed spike check: ignores warm-up transition frames after `ArmOverMs` and
    /// skips editor idle-sleep intervals (`wall_ms >= 80 ms` while active CPU/GPU work stayed
    /// under one 60 Hz frame) before forwarding to [`Self::freeze_if_over`].
    pub(crate) fn freeze_if_over_active(&mut self, wall_ms: f32, active_ms: f32) {
        if !self.hud.armed {
            return;
        }
        if self.hud.profiler_arm_warmup > 0 {
            self.hud.profiler_arm_warmup -= 1;
            return;
        }
        if wall_ms >= 80.0 && active_ms > 0.0 && active_ms < 16.7 {
            return;
        }
        self.freeze_if_over(wall_ms);
    }

    /// While armed, a frame of `ms` (the frame just closed) over the armed threshold freezes the
    /// profiler with the pick on the newest frame over the line.
    pub(crate) fn freeze_if_over(&mut self, ms: f32) {
        let line = self
            .hud
            .profiler_arm_threshold_ms
            .unwrap_or_else(|| crate::hud::profiler_page::frame_line_ms() as f32);
        if !self.hud.armed || ms <= line {
            return;
        }
        self.hud.profiler_capturing = false;
        self.drain_ready_thumbnails();
        self.reset_thumb_tap();
        if crate::profiler::BUILT {
            self.freeze_with(freeze::freeze());
            if let Some(f) = self.hud.frozen.as_mut() {
                f.pick_newest_over(line);
            }
        } else {
            self.hud.armed = false;
            self.hud.profiler_arm_threshold_ms = None;
            self.modes.diag.profiler_armed = false;
            self.hud.profiler_ring.pause(true);
        }
        let _ = self.write_latest_profile_bundle(None);
    }

    /// The profiler frozen on `frames` (the collector's ring, paused) with the pick on the
    /// newest frame, named in the banner; with `None`, or a ring without a frame, running
    /// again. Stops thumbnail capture and resets staging slots so `0` buffers stay mapped while
    /// frozen or idle.
    pub(crate) fn freeze_with(&mut self, frames: Option<crate::profiler::Dump>) {
        self.arm_freeze(false);
        self.hud.profiler_capturing = false;
        match frames.as_ref().and_then(freeze::Frozen::of) {
            Some(f) => {
                self.drain_ready_thumbnails();
                self.reset_thumb_tap();
                let at = f.at();
                self.hud.frozen = Some(f);
                self.hud.profiler_ring.pause(true);
                self.show_page(crate::hud::pages::Page::Perf);
                self.modes.diag.profiler_frozen = Some(at);
                // The profiler page's row names the freeze in the window; stdout keeps the
                // change, and no notice row repeats it.
                let mut words = String::new();
                freeze::write_banner(&mut words, at);
                note(&words);
                self.notice = None;
            }
            None => {
                self.reset_thumb_tap();
                freeze::resume();
                self.hud.profiler_ring.pause(false);
                let was = self.hud.frozen.take().is_some();
                self.modes.diag.profiler_frozen = None;
                self.say(match (crate::profiler::BUILT, was) {
                    (false, _) => crate::profiler::NOT_BUILT,
                    (true, true) => "profiler: running",
                    (true, false) => "profiler: no frames to freeze",
                });
            }
        }
    }

    /// Builds a typed in-process [`svet_runtime::profiler::ProfilerSnapshot`] from the active
    /// puffin ring (when compiled with `feature = "profiler"`) or the pre-allocated clock/GPU
    /// pass ring otherwise (ADR-0126).
    pub(crate) fn profiler_snapshot(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> svet_runtime::profiler::ProfilerSnapshot {
        let armed = self.hud.armed.then(|| {
            self.hud
                .profiler_arm_threshold_ms
                .unwrap_or_else(|| crate::hud::profiler_page::frame_line_ms() as f32)
        });
        let frozen = self.hud.frozen.is_some() || self.hud.profiler_ring.is_paused();
        let mut snap = match crate::profiler::snapshot_profiler(egui_gpu_ms, frozen, armed) {
            Some(snap) if !snap.frames.is_empty() => snap,
            _ => self.hud.profiler_ring.to_snapshot(egui_gpu_ms, armed),
        };
        for f in &mut snap.frames {
            f.pose = self.hud.pose_ring.get(f.index);
        }
        snap.thumbnails = if frozen {
            self.hud.thumb_ring.snapshot_all()
        } else {
            self.hud.thumb_ring.snapshot_latest()
        };
        snap.thumb_gpu_ms = self
            .gfx
            .as_ref()
            .and_then(|g| g.thumb_tap.as_ref()?.last_gpu_ms());
        snap
    }

    /// Single newest frame's lightweight timing sample (`CpuStages` + `FRAME_PASSES` + optional
    /// `"egui"` GPU ms), read from `ClockRing` in every build without cloning or folding the
    /// 240-frame puffin ring (Plan 0186).
    pub(crate) fn latest_timing(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> Option<svet_runtime::profiler::TimingSample> {
        self.hud.profiler_ring.latest_timing(egui_gpu_ms)
    }

    /// Applies one in-process [`svet_runtime::profiler::ProfilerControl`] command from an
    /// embedding editor without touching the ASCII protocol (ADR-0126).
    pub(crate) fn profiler_control(
        &mut self,
        cmd: svet_runtime::profiler::ProfilerControl,
    ) -> Result<Option<std::path::PathBuf>, String> {
        use svet_runtime::profiler::ProfilerControl;
        match cmd {
            ProfilerControl::Freeze => {
                let was_armed = self.hud.armed;
                self.hud.profiler_capturing = false;
                self.hud.armed = false;
                self.hud.profiler_arm_threshold_ms = None;
                self.hud.profiler_arm_warmup = 0;
                self.modes.diag.profiler_armed = false;
                self.hud.profiler_ring.pause(true);
                self.drain_ready_thumbnails();
                self.reset_thumb_tap();
                if crate::profiler::BUILT {
                    let dump = freeze::freeze();
                    if let Some(f) = dump.as_ref().and_then(freeze::Frozen::of) {
                        self.modes.diag.profiler_frozen = Some(f.at());
                        self.hud.frozen = Some(f);
                    }
                }
                if was_armed {
                    let _ = self.write_latest_profile_bundle(None);
                }
                Ok(None)
            }
            ProfilerControl::ArmOverMs(threshold_ms) => {
                let skip = u8::from(self.frame > 0);
                self.hud.profiler_capturing = true;
                self.reset_thumb_tap();
                self.hud.pose_ring.clear();
                self.hud.thumb_ring.clear();
                self.hud.armed = true;
                self.hud.profiler_arm_threshold_ms = Some(threshold_ms);
                self.hud.profiler_arm_warmup = if self.frame > 0 { 2 } else { 0 };
                self.modes.diag.profiler_armed = true;
                self.hud.profiler_ring.clear_and_skip(skip);
                self.hud.profiler_ring.pause(false);
                if crate::profiler::BUILT {
                    freeze::clear_and_skip(skip);
                    freeze::resume();
                    self.hud.frozen = None;
                    self.modes.diag.profiler_frozen = None;
                }
                Ok(None)
            }
            ProfilerControl::Disarm => {
                self.hud.armed = false;
                self.hud.profiler_arm_threshold_ms = None;
                self.hud.profiler_arm_warmup = 0;
                self.modes.diag.profiler_armed = false;
                Ok(None)
            }
            ProfilerControl::Resume => {
                let skip = u8::from(self.frame > 0);
                self.hud.profiler_capturing = true;
                self.reset_thumb_tap();
                self.hud.pose_ring.clear();
                self.hud.thumb_ring.clear();
                self.hud.armed = false;
                self.hud.profiler_arm_threshold_ms = None;
                self.hud.profiler_arm_warmup = 0;
                self.modes.diag.profiler_armed = false;
                self.hud.profiler_ring.clear_and_skip(skip);
                self.hud.profiler_ring.pause(false);
                if crate::profiler::BUILT {
                    freeze::clear_and_skip(skip);
                    freeze::resume();
                    self.hud.frozen = None;
                    self.modes.diag.profiler_frozen = None;
                }
                Ok(None)
            }
            ProfilerControl::ExportDump => {
                self.drain_ready_thumbnails();
                self.export_profile_bundle(None, freeze::epoch_secs())
                    .map(Some)
            }
            ProfilerControl::Clear => {
                self.hud.profiler_capturing = false;
                self.hud.armed = false;
                self.hud.profiler_arm_threshold_ms = None;
                self.hud.profiler_arm_warmup = 0;
                self.modes.diag.profiler_armed = false;
                self.hud.profiler_ring.clear_and_skip(0);
                self.hud.profiler_ring.pause(false);
                self.hud.pose_ring.clear();
                self.hud.thumb_ring.clear();
                if let Some(gfx) = self.gfx.as_mut() {
                    if let Some(tap) = gfx.thumb_tap.as_mut() {
                        tap.reset();
                    }
                    gfx.thumb_tap = None;
                }
                if crate::profiler::BUILT {
                    freeze::clear_and_skip(0);
                    freeze::resume();
                    self.hud.frozen = None;
                    self.modes.diag.profiler_frozen = None;
                }
                Ok(None)
            }
        }
    }

    /// Drains any completed async thumbnail maps without blocking the render thread.
    fn drain_ready_thumbnails(&mut self) {
        if let Some(gfx) = self.gfx.as_mut()
            && let Some(tap) = gfx.thumb_tap.as_mut()
        {
            let ring = &mut self.hud.thumb_ring;
            tap.drain_nonblocking(|idx, rgba| ring.push(idx, rgba));
        }
    }

    /// Resets any active thumbnail tap staging slots so `0` buffers remain mapped while idle and
    /// pre-session frames cannot leak into the next capture session.
    fn reset_thumb_tap(&mut self) {
        if let Some(gfx) = self.gfx.as_mut()
            && let Some(tap) = gfx.thumb_tap.as_mut()
        {
            tap.reset();
        }
    }

    /// Captures the current camera, time-of-day, simulation tick and op sequence as a
    /// [`svet_runtime::profiler::FramePose`] (Plan 0193).
    pub(crate) fn current_frame_pose(&self) -> svet_runtime::profiler::FramePose {
        let (entity_tick, op_seq) = self
            .net
            .as_ref()
            .map_or((0, 0), |n| (n.server.current_tick(), n.client.next_seq()));
        svet_runtime::profiler::FramePose {
            position: self.fly.camera.position.to_array(),
            yaw: self.fly.camera.yaw,
            pitch: self.fly.camera.pitch,
            vfov: self.fly.camera.vfov,
            time_of_day_s: (self.modes.clock.minutes * 60.0) as f32,
            entity_tick,
            op_seq,
        }
    }

    /// Snaps the live 3D camera and time of day to `pose` without modifying frozen profiler state
    /// (Plan 0193 Phase 3). Detaches walk mode and `--path` tour playback so the jumped pose is
    /// not overwritten on the next frame, and ignores non-finite positions or orientations.
    pub(crate) fn jump_viewport_to_pose(&mut self, pose: svet_runtime::profiler::FramePose) {
        if !pose.position.iter().all(|v| v.is_finite())
            || !pose.yaw.is_finite()
            || !pose.pitch.is_finite()
        {
            return;
        }
        self.walk = None;
        if let Some(p) = self.player.as_mut() {
            p.drive = Drive::Free;
        }
        self.fly.camera.position = svet_render::glam::Vec3::from_array(pose.position);
        self.fly.camera.yaw = pose.yaw;
        self.fly.camera.pitch = pose.pitch.clamp(-1.55, 1.55);
        if pose.vfov.is_finite() && pose.vfov > 0.1 && pose.vfov < std::f32::consts::PI {
            self.fly.camera.vfov = pose.vfov;
        }
        if pose.time_of_day_s.is_finite() {
            self.modes.clock.minutes = (f64::from(pose.time_of_day_s) / 60.0).rem_euclid(1440.0);
            self.modes.clock.fixed_sun = None;
        }
        self.still_frames = 0;
        self.bump_state_gen();
        self.say(format!(
            "profiler: jumped viewport to ({:.1}, {:.1}, {:.1}) {}",
            pose.position[0],
            pose.position[1],
            pose.position[2],
            pose.time_hh_mm()
        ));
    }

    fn resolved_profiles_root(
        &self,
        root_override: Option<&std::path::Path>,
    ) -> std::path::PathBuf {
        if let Some(root) = root_override {
            return root.to_path_buf();
        }
        if let Some(root) = &self.hud.profiles_root {
            return root.clone();
        }
        freeze::profiles_root(freeze::active_dump_root().as_deref())
    }

    fn build_profile_dump_and_meta(
        &self,
    ) -> (
        crate::profiler::Dump,
        crate::profiler::Export,
        u64,
        f32,
        Vec<String>,
        svet_runtime::profiler::FramePose,
    ) {
        let dump = crate::profiler::snapshot_dump()
            .filter(|d| !d.frames.is_empty())
            .unwrap_or_else(|| self.hud.profiler_ring.to_dump());
        let export = freeze::active_export();
        let (frame_index, wall_ms) = dump
            .frames
            .last()
            .map(|f| {
                (
                    f.index,
                    ((f.end_ns - f.start_ns).max(0) as f64 / 1e6) as f32,
                )
            })
            .unwrap_or((u64::from(self.frame), self.hud.stats.frame_ms.mean));
        let pose = self
            .hud
            .pose_ring
            .get(frame_index)
            .unwrap_or_else(|| self.current_frame_pose());
        let base_flags = self.args.argv.get(1..).unwrap_or(&[]);
        let include_time = self.modes.sky || self.args.mode.is_outdoor();
        let cli_flags = pose.repro_args(base_flags, include_time);
        (dump, export, frame_index, wall_ms, cli_flags, pose)
    }

    fn bundle_thumbnail_for(&self, frame_index: u64) -> Option<(&[u8], u32, u32)> {
        self.hud
            .thumb_ring
            .get(frame_index)
            .or_else(|| self.hud.thumb_ring.latest_at_or_before(frame_index))
            .or_else(|| self.hud.thumb_ring.latest())
            .map(|t| (t.rgb.as_slice(), t.width, t.height))
    }

    /// Atomically refreshes `<root>/latest/{trace.json, tree.txt, frame.png, pose.json}` without
    /// creating sibling `profile-*` directories (Plan 0193 Phase 1).
    pub(crate) fn write_latest_profile_bundle(
        &self,
        root_override: Option<&std::path::Path>,
    ) -> Result<std::path::PathBuf, String> {
        let root = self.resolved_profiles_root(root_override);
        let (dump, export, frame_index, wall_ms, cli_flags, pose) =
            self.build_profile_dump_and_meta();
        let source = self.args.mode.source_name().unwrap_or("level");
        let meta = freeze::BundleMeta {
            frame_index,
            wall_ms,
            source,
            pose,
            cli_flags: &cli_flags,
            thumb_rgb: self.bundle_thumbnail_for(frame_index),
        };
        freeze::write_latest_bundle(&root, &dump, export, &meta)
            .map_err(|e| format!("profiler: writing {}/latest: {e}", root.display()))
    }

    /// Writes a manual timestamped export under `<root>/profile-<secs>/` and atomically refreshes
    /// `<root>/latest/` (Plan 0193 Phase 1).
    pub(crate) fn export_profile_bundle(
        &self,
        root_override: Option<&std::path::Path>,
        secs: u64,
    ) -> Result<std::path::PathBuf, String> {
        let root = self.resolved_profiles_root(root_override);
        let dir = root.join(format!("profile-{secs}"));
        let (dump, export, frame_index, wall_ms, cli_flags, pose) =
            self.build_profile_dump_and_meta();
        let source = self.args.mode.source_name().unwrap_or("level");
        let meta = freeze::BundleMeta {
            frame_index,
            wall_ms,
            source,
            pose,
            cli_flags: &cli_flags,
            thumb_rgb: self.bundle_thumbnail_for(frame_index),
        };
        let trace = freeze::write_bundle(&dir, &dump, export, &meta)
            .map_err(|e| format!("profiler: writing {}: {e}", dir.display()))?;
        let _ = freeze::write_latest_bundle(&root, &dump, export, &meta);
        Ok(trace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fly::Walk;
    use crate::path::{PathMode, PathPlayer, RUINS_OVERLOOK};
    use crate::profiler::{Category, Dump, FrameRecord, ScopeRecord};
    use crate::test_support::{bare_run, carved_rock};
    use svet_runtime::profiler::FramePose;

    fn one_frame_dump() -> Dump {
        Dump {
            frames: vec![FrameRecord {
                index: 42,
                start_ns: 0,
                end_ns: 12_000_000,
                scopes: vec![ScopeRecord {
                    tid: 0,
                    name: "frame".into(),
                    cat: Category::Engine,
                    start_ns: 0,
                    end_ns: 12_000_000,
                    depth: 0,
                }],
                gpu_ms: None,
                bake_gpu_ms: None,
                allocs: None,
                counters: Vec::new(),
            }],
            threads: vec!["main".to_owned()],
            marks: Vec::new(),
        }
    }

    #[test]
    fn freeze_with_stops_profiler_capturing_on_freeze_and_unfreeze() {
        let mut run = bare_run(carved_rock());
        assert!(!run.hud.profiler_capturing);

        run.arm_freeze(true);
        assert!(run.hud.armed);
        assert!(run.hud.profiler_capturing);

        run.freeze_with(Some(one_frame_dump()));
        assert!(!run.hud.armed);
        assert!(run.hud.frozen.is_some());
        assert!(
            !run.hud.profiler_capturing,
            "freezing via F3/freeze_with must clear profiler_capturing"
        );

        run.freeze_with(None);
        assert!(run.hud.frozen.is_none());
        assert!(
            !run.hud.profiler_capturing,
            "unfreezing via F3/freeze_with(None) must keep profiler_capturing false until re-armed"
        );
    }

    #[test]
    fn jump_viewport_to_pose_detaches_walk_and_tour_and_rejects_non_finite() {
        let mut run = bare_run(
            svet_world::World::generate(
                svet_world::ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
                &svet_world::UniformSource(svet_world::AIR),
                &svet_world::MaterialTable::new(),
            )
            .into_writer()
            .0,
        );
        run.walk = Walk::at_camera(&run.world, &run.fly.camera);
        assert!(run.walk.is_some(), "walk mode active before jump");
        run.player = Some(PathPlayer::new(&RUINS_OVERLOOK, PathMode::Tour));
        assert!(
            matches!(
                run.player.as_ref().map(|p| p.drive),
                Some(Drive::Path { .. })
            ),
            "tour active before jump"
        );

        let before_pos = run.fly.camera.position;
        let before_yaw = run.fly.camera.yaw;
        let before_pitch = run.fly.camera.pitch;
        let before_min = run.modes.clock.minutes;

        // Non-finite position, yaw, or pitch must be rejected without touching camera or walk/tour.
        for bad in [
            FramePose {
                position: [f32::NAN, 1.0, 2.0],
                yaw: 0.5,
                pitch: 0.1,
                vfov: 1.0,
                time_of_day_s: 36_000.0,
                entity_tick: 0,
                op_seq: 0,
            },
            FramePose {
                position: [1.0, f32::INFINITY, 2.0],
                yaw: 0.5,
                pitch: 0.1,
                vfov: 1.0,
                time_of_day_s: 36_000.0,
                entity_tick: 0,
                op_seq: 0,
            },
            FramePose {
                position: [1.0, 2.0, 3.0],
                yaw: f32::NAN,
                pitch: 0.1,
                vfov: 1.0,
                time_of_day_s: 36_000.0,
                entity_tick: 0,
                op_seq: 0,
            },
            FramePose {
                position: [1.0, 2.0, 3.0],
                yaw: 0.5,
                pitch: f32::NEG_INFINITY,
                vfov: 1.0,
                time_of_day_s: 36_000.0,
                entity_tick: 0,
                op_seq: 0,
            },
        ] {
            run.jump_viewport_to_pose(bad);
            assert_eq!(run.fly.camera.position, before_pos);
            assert_eq!(run.fly.camera.yaw, before_yaw);
            assert_eq!(run.fly.camera.pitch, before_pitch);
            assert_eq!(run.modes.clock.minutes, before_min);
            assert!(run.walk.is_some());
            assert!(matches!(
                run.player.as_ref().map(|p| p.drive),
                Some(Drive::Path { .. })
            ));
        }

        // Valid pose snaps camera and time of day and detaches walk mode + path tour.
        let good = FramePose {
            position: [14.5, -6.25, 11.0],
            yaw: 1.1,
            pitch: -0.25,
            vfov: 1.05,
            time_of_day_s: 15.0 * 3600.0,
            entity_tick: 10,
            op_seq: 2,
        };
        run.jump_viewport_to_pose(good);
        assert_eq!(run.fly.camera.position.to_array(), good.position);
        assert_eq!(run.fly.camera.yaw, good.yaw);
        assert_eq!(run.fly.camera.pitch, good.pitch);
        assert_eq!(run.fly.camera.vfov, good.vfov);
        assert!((run.modes.clock.minutes - 900.0).abs() < 1e-3);
        assert!(
            run.walk.is_none(),
            "jump_viewport_to_pose must detach walk mode"
        );
        assert_eq!(
            run.player.as_ref().map(|p| p.drive),
            Some(Drive::Free),
            "jump_viewport_to_pose must switch --path tour to Drive::Free"
        );
    }

    #[test]
    fn timer_mode_coalesces_idle_editor_and_windowed_glance_and_splits_active_hud_or_profiler() {
        use crate::run::hud_state::Samples;

        let mut run = bare_run(carved_rock());

        // Standalone windowed default (`!embedded && !headless && !tester`, HUD closed):
        // 2-timestamp whole-frame mode (`Some(true)`).
        run.embedded = false;
        run.args.headless = false;
        run.args.tester = false;
        assert_eq!(run.timer_mode(false, false, false), Some(true));
        // Opening stats HUD (`hud == true`), capturing profiler, or `Enter` samples switches to
        // per-pass breakdown (`Some(false)`).
        assert_eq!(run.timer_mode(false, true, false), Some(false));
        assert_eq!(run.timer_mode(false, false, true), Some(false));
        run.samples = Some(Samples::default());
        assert_eq!(run.timer_mode(false, false, false), Some(false));
        run.samples = None;

        // Untimed `--headless` and `--tester` runs default to `None` (0 timestamps).
        run.args.headless = true;
        assert_eq!(run.timer_mode(false, false, false), None);
        run.args.headless = false;
        run.args.tester = true;
        assert_eq!(run.timer_mode(false, false, false), None);
        run.args.tester = false;

        // Embedded `svet-editor` runs untimed (`None`) while Timing HUD and Profiler capture are
        // closed, and switches to per-pass (`Some(false)`) on the first frame either opens.
        run.embedded = true;
        run.hud.want_pass_timings = false;
        assert_eq!(run.timer_mode(false, false, false), None);
        run.hud.want_pass_timings = true;
        assert_eq!(run.timer_mode(false, false, false), Some(false));
    }
}
