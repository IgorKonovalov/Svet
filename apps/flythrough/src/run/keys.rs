//! The run's key and pad dispatch, and the cycles its keys step through.

use crate::app::ms_since;
use crate::cli::walk_allowed;
use crate::entities::belt;
use crate::fly::Walk;
use crate::hud::menu::{Activated, AudioView, RunView};
use crate::hud::{self};
use crate::logic::DigInput;
use crate::logic::REACH;
use crate::path::Drive;
use crate::profiler::freeze;
use crate::run::Run;
use crate::run::hud_feed::Samples;
use crate::setup::{castle_banner, castle_camera, castle_site};
use crate::toggles::{ACTIONS, Act, BELT_KEYS, KEY_CLIP_BACK, KEY_CLIP_ON, TOGGLES, press};
use svet_app::{Axis, Input, KeyCode, MouseButton, PadButton};
use svet_audio::{Command, PlaySettings};
use svet_render::Camera;
use svet_world::{FIXED_ONE, Face, Fixed3};

/// A trigger presses (`R2` digs, `L2` fills) once pulled past this, and lets go under
/// [`TRIGGER_RELEASE`], so a trigger resting near a threshold does not repeat.
pub(crate) const TRIGGER_PRESS: f32 = 0.5;

pub(crate) const TRIGGER_RELEASE: f32 = 0.3;

/// Whether a trigger at `pull` presses this frame, with `held` its state since the last.
pub(crate) fn trigger_pressed(held: &mut bool, pull: f32) -> bool {
    if *held {
        *held = pull >= TRIGGER_RELEASE;
        false
    } else {
        *held = pull >= TRIGGER_PRESS;
        *held
    }
}

/// The ore's emission scale `ms` milliseconds into the run while `M` pulses it: between 0.25
/// and 1.75, one cycle every 1.5 s, about [`ORE_PULSE_MEAN`].
pub(crate) fn ore_pulse(ms: f64) -> f32 {
    (f64::from(ORE_PULSE_MEAN) + 0.75 * (ms / 1500.0 * std::f64::consts::TAU).sin()) as f32
}

/// How far the crosshair looks for a placed entity with no world surface in the way, in
/// voxels: 50 m.
pub(crate) const AIM_RANGE: f32 = 500.0;

/// The ore pulse's time average, the scale the probe rays see the ore at, pulsing or not.
pub(crate) const ORE_PULSE_MEAN: f32 = 1.0;

/// Prints a key's or the menu's answer, and puts it on the profiler's timeline as a message
/// under `profiler-tracy` (`crate::profiler::tracy`), so a change shows beside the frames.
fn note(line: &str) {
    println!("{line}");
    crate::profiler::tracy::message(line);
}

impl Run {
    /// `G`: walk mode with the body under the camera, or back to flight.
    pub(crate) fn toggle_walk(&mut self) {
        if self.walk.take().is_some() {
            return self.say("fly mode");
        }
        if let Err(e) = walk_allowed(self.stream.is_some()) {
            return self.say(format!("walk: {e}; still flying"));
        }
        match Walk::at_camera(&self.world, &self.fly.camera) {
            Some(w) => {
                self.walk = Some(w);
                self.say("walk mode");
            }
            None => self.say("walk: no room for the body here; still flying"),
        }
    }

    /// Brings the run up to the modes after a toggle changed them from `before`: the
    /// upscaler and its sharpening at the next frame, the shadow ray, and the live queue's
    /// order, withdrawal, budget, full-first radius, missing light and reach, kept in `args`
    /// for the frame and the readings.
    pub(crate) fn apply_modes(&mut self, before: &hud::Modes) {
        self.bump_state_gen();
        // Record in-window setting edits into `Layer::Window` so `settings save` persists them.
        let before_settings = self.live_settings_with(before);
        // The badge counts the fields off the profile again on the next frame.
        self.hud.window.off_profile = None;
        // The bloom's settings: the frame takes them each frame; the notice names the change.
        if self.modes.bloom != before.bloom {
            self.args.look.bloom = self.modes.bloom;
            self.say(format!("render settings: {}", self.modes.bloom.words()));
        }
        let m = &self.modes;
        self.upscaler_changed |= m.upscaler.mode != before.upscaler.mode;
        if m.upscaler.sharpen != before.upscaler.sharpen {
            self.args.look.sharpen = m.upscaler.sharpen;
            self.sharpen_changed = true;
        }
        self.light.shadows = m.shadow_ray;
        let (q, b) = (m.queue, before.queue);
        let bake = &mut self.args.bake;
        (bake.queue_distance, bake.queue_tier) = (q.distance, q.tier);
        (bake.queue_angle, bake.queue_refine, bake.queue_withdraw) =
            (q.angle, q.refine, q.withdraw);
        bake.full_first = Some(q.full_first);
        bake.missing_light = q.missing_light;
        bake.reach = q.reach;
        let after_settings = self.live_settings();
        self.args.settings_layers.record_diff(
            crate::settings_file::Layer::Window,
            &before_settings,
            &after_settings,
        );
        // The workers' hook holds the one switch: the mirror drops the images it holds from it
        // at its next sync.
        if m.mirror_pack != before.mirror_pack
            && let Some(s) = &self.stream
        {
            s.images.set_packing(m.mirror_pack);
        }
        let Some(g) = self.gfx.as_mut() else { return };
        // Only the knobs the menu changed: the frame may hold others the run set.
        g.apply(|s| {
            if q.reach != b.reach {
                s.bake.reach = q.reach;
            }
            if q.full_first != b.full_first {
                s.bake.full_first = q.full_first;
            }
        });
        if (q.order(), q.withdraw) != (b.order(), b.withdraw) {
            let (order, withdraw) = (q.order(), q.withdraw);
            g.frame.light_mut().set_bake_queue(move |queue| {
                queue.order = order;
                queue.withdraw = withdraw;
            });
        }
    }

    /// The toggles' keys, through [`TOGGLES`]: each pressed one flips its mode and prints its
    /// HUD row; then the run takes the changes ([`Run::apply_modes`]).
    pub(crate) fn toggle_keys(&mut self, input: &Input) {
        let mut before = None;
        let now = ms_since(self.start);
        let placing = self.modes.walkers.belt.on;
        for t in TOGGLES.iter().filter(|t| t.pressed(input)) {
            // In placement mode `West` turns the ghost; the toggle it presses is the menu's.
            if placing
                && let crate::toggles::Press::Key(k, Some(PadButton::West)) = t.press
                && !input.pressed(k)
            {
                continue;
            }
            before.get_or_insert_with(|| self.modes.clone());
            let line = press(t, &mut self.modes, now);
            if t.name == crate::toggles::SNAP {
                self.say((t.get)(&self.modes));
            } else if let Some(why) = self.inert_now(t.name) {
                self.say(crate::inert::marked(&line, Some(why)));
            } else {
                note(&line);
                self.show_change(t.name, line);
            }
        }
        if let Some(before) = before {
            self.apply_modes(&before);
        }
    }

    /// What the menu hands the run: a toggle flipped as its key flips it (its row answers; a
    /// flip that leaves the row as it was says its line in the notice), a number stepped, an
    /// action run as its bind runs it, or an unavailable entry's reason said.
    pub(crate) fn menu_act(&mut self, a: Activated) {
        self.bump_state_gen();
        match a {
            Activated::Toggle(t) => {
                let before = self.modes.clone();
                let line = press(t, &mut self.modes, ms_since(self.start));
                if let Some(why) = self.inert_now(t.name) {
                    self.say(crate::inert::marked(&line, Some(why)));
                } else if (t.get)(&self.modes) == (t.get)(&before) {
                    self.say(line);
                } else {
                    note(&line);
                    self.show_change(t.name, line);
                }
                self.apply_modes(&before);
            }
            Activated::Step(t, d) => {
                let before = self.modes.clone();
                if let Some(n) = t.number {
                    (n.step)(&mut self.modes, d);
                }
                let line = self.modes.row(t.row);
                match self.inert_now(t.name) {
                    Some(why) => self.say(crate::inert::marked(&line, Some(why))),
                    None => {
                        note(&line);
                        self.show_change(t.name, line);
                    }
                }
                self.apply_modes(&before);
            }
            Activated::Action(act) => self.act(act),
            Activated::Refused(why) => self.say(why),
            Activated::Choose { item } => self.choose(item),
            Activated::Assign { item, slot } => {
                self.fill_belt();
                let belt = &mut self.modes.walkers.belt;
                let moved = belt.assign(slot, item);
                belt.point(slot, ms_since(self.start));
                self.belt_selected();
                let name = self.item_name(item);
                let n = slot + 1;
                let words = match moved {
                    None => format!("{name} in slot {n}"),
                    Some((old, Some(t))) => {
                        format!("slot {n} {name}, slot {} {}", t + 1, self.item_name(old))
                    }
                    Some((old, None)) => {
                        format!("slot {n} {name}; {} left the belt", self.item_name(old))
                    }
                };
                self.say(words);
            }
        }
    }

    /// Why the entry `label` changes nothing under the run's live settings, when the row it
    /// changes is inert there (`crate::inert`): its notice says so.
    fn inert_now(&self, label: &str) -> Option<&'static str> {
        crate::inert::Inert::of(&self.live_settings()).entry(label)
    }

    /// Prints `line` and shows it in the menu's notice row from now: what an action answers
    /// in the window.
    pub(crate) fn say(&mut self, line: impl Into<String>) {
        let line = line.into();
        note(&line);
        self.notice = Some((line, ms_since(self.start)));
    }

    /// The flags an action's mode reads beside the modes.
    pub(crate) fn run_view(&self) -> RunView {
        RunView {
            walking: self.walk.is_some(),
            audio: self.audio.as_ref().map(|a| {
                AudioView::of(
                    &a.mix,
                    a.acoustics.reflections_on(),
                    a.acoustics.reverb_on(),
                )
            }),
            path: self.player.is_some(),
            castle: self.castle_shot.is_some(),
            model: self.modes.walkers.viewer().is_some(),
            placed: !self.modes.walkers.placed.is_empty(),
            streaming: self.stream.is_some(),
            coarse: self.coarse.is_some(),
            far: self.modes.far.is_some(),
            inert: crate::inert::Inert::of(&self.live_settings()),
            stats: self.shown_page(),
        }
    }

    /// The keys, buttons and pad buttons of interactive flight; the autopilot takes none of
    /// them, so a stray click cannot change the world it measures. The toggles go through
    /// [`TOGGLES`] ([`Run::toggle_keys`]) and the actions through [`ACTIONS`] ([`Run::act`]);
    /// the wheel, the clicks and the triggers are read here. Out of placement mode the left
    /// click (or `R2`) digs, the right click (or `L2`) fills and the wheel enters the mode at
    /// the belt's selected slot. In the mode the wheel steps the slot (down the next), the
    /// left click, `R2` or `E` places the ghost, the right click, `L2` or the pad's `East` leaves,
    /// `West` turns the ghost and every digit selects its slot (`toggles::BELT_KEYS`); `1`,
    /// `4` and `6` drop, remove and fire nothing and `East` knocks nothing. No digit enters
    /// the mode.
    pub(crate) fn handle_input(&mut self, input: &Input) {
        let placing_light = self.modes.light_place;
        let placing = self.modes.walkers.belt.on || placing_light.is_some();
        self.toggle_keys(input);
        let now = ms_since(self.start);
        let lines = if input.button_held(MouseButton::Right) {
            0
        } else {
            self.scroll.add(input.scroll())
        };
        if lines != 0 {
            self.modes.light_place = None;
            self.fill_belt();
            let belt = &mut self.modes.walkers.belt;
            if belt.on {
                belt.step(-lines as i32, now);
            } else {
                belt.select(belt.selected, now);
            }
            self.belt_selected();
        }
        let r2 = trigger_pressed(&mut self.triggers[1], input.axis(Axis::TriggerR));
        let l2 = trigger_pressed(&mut self.triggers[0], input.axis(Axis::TriggerL));
        let (left, right) = (
            input.clicked(MouseButton::Left),
            !self.embedded && input.clicked(MouseButton::Right),
        );
        if let Some(kind) = placing_light {
            if left || r2 || input.pressed(KeyCode::KeyE) {
                self.place_light_wall(kind);
            }
            if right || l2 || input.pad_pressed(PadButton::East) {
                self.end_placement("light placement off");
            }
        } else if placing {
            for (s, &k) in BELT_KEYS.iter().enumerate() {
                if input.pressed(k) {
                    self.modes.walkers.belt.select(s, now);
                    self.belt_selected();
                }
            }
            if input.pad_pressed(PadButton::West) {
                self.act(Act::Turn);
            }
            if left || r2 || input.pressed(KeyCode::KeyE) {
                self.place_ghost();
            }
            if right || l2 || input.pad_pressed(PadButton::East) {
                self.end_placement("placement off");
            }
        } else {
            if left || r2 {
                self.dig();
            }
            if right || l2 {
                self.fill();
            }
        }
        // While the profiler is frozen, `Left` and `Right` move the ticker's pick, not the
        // clips.
        let frozen = self.hud.frozen.is_some();
        if let Some(f) = self.hud.frozen.as_mut() {
            f.step(i32::from(input.pressed(KEY_CLIP_ON)) - i32::from(input.pressed(KEY_CLIP_BACK)));
        }
        for a in ACTIONS.iter().filter(|a| a.pressed(input)) {
            let act = match a.act {
                Act::DropLight | Act::Remove | Act::FireLight | Act::Knock if placing => continue,
                Act::ClipBack | Act::ClipOn if frozen => continue,
                act => act,
            };
            self.act(act);
        }
        self.sync_ghost();
    }

    /// Runs `act`: the run's method an action's bind and its menu entry both call.
    pub(crate) fn act(&mut self, act: Act) {
        self.bump_state_gen();
        // An action may move a setting: the badge counts again on the next frame.
        self.hud.window.off_profile = None;
        match act {
            Act::Walk => self.toggle_walk(),
            Act::ResumePath => self.resume_path(),
            Act::CastleShot => self.next_castle_shot(),
            Act::Picker => {
                self.fill_belt();
                let w = &self.modes.walkers;
                let row = w
                    .belt
                    .entry()
                    .and_then(|i| w.library.order().iter().position(|&o| o == i));
                self.menu.open_entities(row.unwrap_or(0));
                self.sync_ghost();
                let n = self.modes.walkers.library.entries.len().max(1);
                self.say(format!("entities library: {n} entries"));
            }
            Act::StructurePicker => {
                self.fill_belt();
                let row = self
                    .modes
                    .walkers
                    .belt
                    .structure()
                    .and_then(|j| self.modes.structures.order().iter().position(|&o| o == j));
                self.menu.open_structures(row.unwrap_or(0));
                self.sync_ghost();
                let n = self.modes.structures.entries.len();
                self.say(format!("structures library: {n} entries"));
            }
            Act::BeltStep(d) => {
                self.fill_belt();
                let belt = &mut self.modes.walkers.belt;
                belt.step(i32::from(d), ms_since(self.start));
                self.menu.close();
                self.belt_selected();
            }
            Act::Turn => {
                let belt = &mut self.modes.walkers.belt;
                if belt.on {
                    belt.turn_step();
                    let deg = f32::from(belt.turn) * belt::TURN_STEP_DEG;
                    let what = if belt.structure().is_some() {
                        "structure"
                    } else {
                        "ghost"
                    };
                    self.say(format!("{what} turned {deg} degrees"));
                } else {
                    self.say("turn: in placement mode only");
                }
            }
            Act::LightPicker => self.cycle_light_place(),
            Act::DropLight
            | Act::Remove
            | Act::FireLight
            | Act::RemoveAimed
            | Act::WalkersWalk
            | Act::EyeLights
            | Act::ClipSelect
            | Act::ClipBack
            | Act::ClipOn
            | Act::ClipPause => {
                if let Some(words) = self.light_act(act) {
                    self.modes.show_lights(words.clone(), ms_since(self.start));
                    self.say(words);
                }
            }
            Act::Knock
            | Act::Pulse
            | Act::Hum
            | Act::Echoes
            | Act::Tail
            | Act::EchoTrim(_)
            | Act::TailTrim(_)
            | Act::PreDelay(_)
            | Act::Glide
            | Act::DirectDelay => self.audio_act(act),
            Act::StatsPage(page) => self.pick_page(page),
            Act::Readings => {
                self.samples = Some(Samples::default());
                self.say(format!(
                    "readings: sampling {} frames",
                    crate::run::hud_feed::SAMPLES
                ));
            }
            Act::Bench => {
                self.bench();
                self.say("bench: sent to the logic");
            }
            Act::Stamp => {
                self.stamp();
                self.say("stamp: sent to the logic");
            }
            Act::DropProp => self.drop_prop(),
            Act::Crumble => match self.coarse {
                Some(_) => {
                    self.send(DigInput::Crumble);
                    self.say("crumble: sent to the logic");
                }
                None => self.say("collapse: not kept while streaming"),
            },
            Act::CoarsePrint => self.say(self.coarse_line()),
            Act::Profile => self.cycle_profile(),
            Act::SettingsSave => self.settings_save(),
            Act::SettingsReset => self.settings_reset(),
            Act::RenderScale => self.cycle_scale(),
            Act::JitterPhases => self.cycle_jitter_phases(),
            Act::NextSource => {
                self.switch = true;
                self.say("switch: the next source, after this frame");
            }
            Act::ProfilerFreeze => {
                if self.hud.frozen.is_some() {
                    self.freeze_with(None);
                } else if self.hud.armed || !crate::profiler::BUILT {
                    self.freeze_with(freeze::freeze());
                } else {
                    self.arm_freeze(true);
                    self.say(format!(
                        "profiler: armed, freezes on the next frame over {:.1} ms",
                        crate::hud::profiler_page::frame_line_ms()
                    ));
                }
            }
            Act::ProfilerPage => self.flip_profiler_page(),
            Act::ProfilerDump => self.profiler_dump_action(),
            Act::ReloadShaders => {
                if let Some(w) = self.shaders.as_mut() {
                    w.force();
                }
                self.poll_shaders();
            }
            Act::Trees => {
                if self.args.mode.is_outdoor() {
                    self.retree = true;
                    self.say("switch: the next trees, after this frame");
                } else {
                    self.say("trees: needs --source outdoor");
                }
            }
        }
    }

    /// The debug page's `profiler dump` action: exports a timestamped bundle under
    /// `live/profiles/profile-<secs>/` and refreshes `live/profiles/latest/`.
    fn profiler_dump_action(&mut self) {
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
    fn flip_profiler_page(&mut self) {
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
    /// again.
    pub(crate) fn freeze_with(&mut self, frames: Option<crate::profiler::Dump>) {
        self.arm_freeze(false);
        match frames.as_ref().and_then(freeze::Frozen::of) {
            Some(f) => {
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
    /// (Plan 0193 Phase 3).
    pub(crate) fn jump_viewport_to_pose(&mut self, pose: svet_runtime::profiler::FramePose) {
        self.fly.camera.position = svet_render::glam::Vec3::from_array(pose.position);
        if pose.yaw.is_finite() {
            self.fly.camera.yaw = pose.yaw;
        }
        if pose.pitch.is_finite() {
            self.fly.camera.pitch = pose.pitch.clamp(-1.55, 1.55);
        }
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
            .map(|t| (t.rgba.as_slice(), t.width, t.height))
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
            thumb_rgba: self.bundle_thumbnail_for(frame_index),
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
            thumb_rgba: self.bundle_thumbnail_for(frame_index),
        };
        let trace = freeze::write_bundle(&dir, &dump, export, &meta)
            .map_err(|e| format!("profiler: writing {}: {e}", dir.display()))?;
        let _ = freeze::write_latest_bundle(&root, &dump, export, &meta);
        Ok(trace)
    }

    /// A tour in free flight resumes from the path's time nearest the camera, as `T` does in
    /// the path's own step.
    fn resume_path(&mut self) {
        let eye = self.fly.camera.position.to_array();
        let Some(p) = self.player.as_mut() else {
            return self.say("tour: no path in this run");
        };
        if p.drive != Drive::Free {
            return self.say("tour: already on the path");
        }
        let t_s = p.path.nearest_time(eye);
        p.drive = Drive::Path { t_s };
        self.say(format!("tour: resumed at {t_s:.1} s"));
    }

    /// The camera at the next castle shot, its banner shown.
    fn next_castle_shot(&mut self) {
        let fortress = castle_site(&self.args).fortress;
        let Some(shot) = self.castle_shot.map(|s| s.next_on(fortress)) else {
            return self.say("castle: no castle in this run");
        };
        self.castle_shot = Some(shot);
        self.fly.camera = Camera {
            vfov: self.fly.camera.vfov,
            ..castle_camera(&self.args, shot)
        };
        let line = castle_banner(shot);
        self.say(line.clone());
        self.scene = Some((line, ms_since(self.start)));
    }

    /// The camera ray's first surface within `max` voxels: its distance in voxels and the
    /// entered face's outward normal.
    fn surface_along_view(&self, max: f32) -> Option<(f32, [f32; 3])> {
        let (origin, dir) = self.camera_ray();
        let hit = self
            .world
            .raycast(origin, dir, (max * FIXED_ONE as f32) as i64)
            .ok()
            .flatten()?;
        let normal = match hit.face? {
            Face::NegX => [-1.0, 0.0, 0.0],
            Face::PosX => [1.0, 0.0, 0.0],
            Face::NegY => [0.0, -1.0, 0.0],
            Face::PosY => [0.0, 1.0, 0.0],
            Face::NegZ => [0.0, 0.0, -1.0],
            Face::PosZ => [0.0, 0.0, 1.0],
        };
        Some((hit.t as f32 / FIXED_ONE as f32, normal))
    }

    /// Reads the placed entity under the crosshair into the entities' `aimed`: the first along
    /// the camera's ray before the world's surface ([`svet_entity::EntitySet::raycast`] with
    /// the world hit's distance as its reach; [`AIM_RANGE`] voxels with no hit).
    pub(crate) fn aim_entities(&mut self) {
        let w = &mut self.modes.walkers;
        if w.placed.is_empty() {
            w.aimed = None;
            return;
        }
        let (origin, dir) = self.camera_ray();
        let reach = (AIM_RANGE * FIXED_ONE as f32) as i64;
        let max_t = self
            .world
            .raycast(origin, dir, reach)
            .ok()
            .flatten()
            .map_or(reach, |h| h.t);
        let w = &mut self.modes.walkers;
        let ghosts = [
            w.preview.as_ref().map(|p| p.id),
            w.frame.as_ref().map(|f| f.id),
            w.overlay.as_ref().map(|o| o.id),
        ];
        w.aimed = w
            .set
            .raycast(origin, dir, max_t)
            .map(|h| h.entity)
            .filter(|&id| !ghosts.contains(&Some(id)));
    }

    /// The world's first hit along the unit `dir` from `origin` within `max` voxels: its
    /// distance and the entered face's outward normal (no normal, distance 0, when `origin`
    /// is inside a solid voxel). [`belt::stand`]'s cast.
    pub(crate) fn cast_world(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max: f32,
    ) -> Option<(f32, [f32; 3])> {
        let one = FIXED_ONE as f32;
        let o = Fixed3(origin.map(|v| (v * one).floor() as i64));
        let d = dir.map(|v| (v * one).round() as i64);
        let hit = self
            .world
            .raycast(o, d, (max * one) as i64)
            .ok()
            .flatten()?;
        let normal = match hit.face {
            Some(Face::NegX) => [-1.0, 0.0, 0.0],
            Some(Face::PosX) => [1.0, 0.0, 0.0],
            Some(Face::NegY) => [0.0, -1.0, 0.0],
            Some(Face::PosY) => [0.0, 1.0, 0.0],
            Some(Face::NegZ) => [0.0, 0.0, -1.0],
            Some(Face::PosZ) => [0.0, 0.0, 1.0],
            None => [0.0; 3],
        };
        Some((hit.t as f32 / one, normal))
    }

    /// Where a model `extent` voxels across stands for the camera now by the rule `kind`
    /// ([`belt::stand`]), the up it stands on, and the eye it faces. The one place the ghost,
    /// and with it every placement of the belt, stands an entity.
    pub(crate) fn aim_feet(
        &self,
        extent: [f32; 3],
        kind: belt::Stand,
    ) -> ([f32; 3], [f32; 3], [f32; 3]) {
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let (feet, up) = belt::stand(eye, fwd, extent, kind, |o, d, max| {
            self.cast_world(o, d, max)
        });
        (feet, up, eye)
    }

    /// The lights' and walkers' actions: a drop at the looked-at surface, a walker placed
    /// there (the library's selected entry), the newest of the two removed, a light fired
    /// along the view ray, the walkers' walking and eye lights, and the aimed (else the
    /// newest) entity's clip cycled or paused. Gives the words the banner shows: the count, the clip or the
    /// pause. A drop or a shot into a full list gives [`lights::FULL_LINE`] and adds nothing.
    fn light_act(&mut self, act: Act) -> Option<String> {
        let lamp = self.modes.lighting.lamp;
        let c = &self.fly.camera;
        let eye = c.position.to_array();
        let fwd = c.basis().0.to_array();
        Some(match act {
            Act::DropLight => {
                let hit = self.surface_along_view(REACH as f32 / FIXED_ONE as f32);
                match self.modes.lights.drop_at(lamp, eye, fwd, hit) {
                    Ok(()) => {
                        self.modes.walkers.newest.push(false);
                        self.modes.lights.count_words(lamp, self.modes.light_cap)
                    }
                    Err(line) => line.to_owned(),
                }
            }
            Act::RemoveAimed => self.modes.walkers.remove_aimed(),
            Act::ClipSelect => self.modes.walkers.cycle_clip(1),
            Act::ClipBack | Act::ClipOn | Act::ClipPause
                if self.modes.walkers.belt.on && self.modes.walkers.preview.is_some() =>
            {
                let w = &mut self.modes.walkers;
                match act {
                    Act::ClipBack => w.ghost_clip(-1),
                    Act::ClipOn => w.ghost_clip(1),
                    _ => w.ghost_pause(),
                }
            }
            Act::ClipBack => self.modes.walkers.cycle_clip(-1),
            Act::ClipOn => self.modes.walkers.cycle_clip(1),
            Act::ClipPause => self.modes.walkers.toggle_pause(),
            Act::EyeLights => self.modes.walkers.toggle_eye_lights().to_owned(),
            Act::WalkersWalk => self.modes.walkers.toggle_walk().to_owned(),
            Act::Remove => {
                if self.modes.walkers.newest.pop() == Some(true) {
                    self.modes.walkers.remove_newest();
                    self.modes.walkers.count_words()
                } else {
                    self.modes.lights.remove_newest();
                    self.modes.lights.count_words(lamp, self.modes.light_cap)
                }
            }
            Act::FireLight => {
                let hit = self
                    .surface_along_view(self.modes.lights.shot_range())
                    .map(|(t, _)| t);
                match self.modes.lights.fire(lamp, eye, fwd, hit) {
                    Ok(()) => {
                        self.modes.walkers.newest.push(false);
                        format!(
                            "fire, {}",
                            self.modes.lights.count_words(lamp, self.modes.light_cap)
                        )
                    }
                    Err(line) => line.to_owned(),
                }
            }
            _ => return None,
        })
    }

    /// The audio's actions, when it runs: a knock, a looping pulse, a looping hum, the echoes
    /// and the tail on or off, and the mix's trims, pre-delay, glide and direct delay, each
    /// change sent to the output and printed.
    fn audio_act(&mut self, act: Act) {
        let Some(audio) = self.audio.as_mut() else {
            return self.say("needs --audio");
        };
        let mut mix = audio.mix;
        match act {
            Act::Knock => {
                let line = audio.play("knock", PlaySettings::at);
                return self.say(line);
            }
            Act::Pulse | Act::Hum => {
                let name = if act == Act::Hum { "hum" } else { "pulse" };
                let line = audio.play(name, |p| PlaySettings {
                    looping: true,
                    ..PlaySettings::at(p)
                });
                return self.say(line);
            }
            Act::Echoes => {
                let on = !audio.acoustics.reflections_on();
                audio.acoustics.set_reflections(on);
                return self.say(format!("echoes {}", if on { "on" } else { "off" }));
            }
            Act::Tail => {
                let on = !audio.acoustics.reverb_on();
                audio.acoustics.set_reverb(on);
                return self.say(format!("tail {}", if on { "on" } else { "off" }));
            }
            Act::EchoTrim(d) => mix = mix.step(3.0 * f32::from(d), 0.0, 0.0),
            Act::TailTrim(d) => mix = mix.step(0.0, 3.0 * f32::from(d), 0.0),
            Act::PreDelay(d) => mix = mix.step(0.0, 0.0, 10.0 * f32::from(d)),
            Act::Glide => mix.glide = !mix.glide,
            Act::DirectDelay => mix.direct_delay = !mix.direct_delay,
            _ => return,
        }
        audio.mix = mix;
        // A full channel drops it; the next key sends the whole balance again.
        if let Err(e) = audio.output.send(Command::SetMix(mix.settings())) {
            println!("mix: {e}");
        }
        self.say(mix.line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trigger_presses_past_half_and_lets_go_under_three_tenths() {
        let mut held = false;
        let pulls = [0.4, 0.5, 0.9, 0.35, 0.6, 0.25, 0.55];
        let presses = pulls.map(|p| trigger_pressed(&mut held, p));
        assert_eq!(presses, [false, true, false, false, false, false, true]);
    }
}
