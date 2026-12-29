//! The line protocol (ADR-0093, kept by ADR-0115): `--inspect [ADDR]` opens a loopback port
//! whose clients speak tab-separated lines whose words are the key table's (`hello`, `tree`,
//! `scene`, `files`, `open`, `get`, `flip`, `step`, `set`, `act`, `pause`, `play`, `watch`,
//! `rows`); the editor's panels speak the same lines in process ([`crate::app::Flythrough::inspect_line`]). A client line is the menu's own move on
//! an entry, taken in the frame that drains it ([`Run::inspect_step`], at the frame's input
//! step), so a `flip` is the menu's `Enter`.
//!
//! [`session`] answers one line at a time over a [`Host`] with no thread; `verbs` moves an
//! entry as the menu would; [`server`] holds the socket's threads; [`tree`] writes the rows
//! over `hud::menu::entries`.

pub mod files;
pub mod roles;
pub mod scene;
pub mod session;
pub mod tree;
mod verbs;

#[cfg(test)]
mod tests;

pub use session::Sink;
pub use svet_runtime::inspect::{
    DEFAULT_PORT, Glance, Host, Roles, Server, Session, default_addr, parse_addr, server,
};

use crate::cli::flags::Parsing;
use crate::cli::table::{Flag, Section};
use crate::hud::Modes;
use crate::hud::menu::{Activated, RunView};
use crate::hud::pages::Page;
use crate::run::Run;
use session::{MenuHost, impl_menu_host_as_inspect_host};
use std::net::SocketAddr;
use svet_render::hud::HudColor;

/// Why a `--tester` run refuses `--inspect`: the tester's build opens no port (ADR-0054,
/// ADR-0115).
pub const TESTER_REFUSAL: &str = "--tester opens no port; it does not take --inspect";

/// `--inspect`: the address to open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectArgs {
    pub addr: Option<SocketAddr>,
}

/// The inspector's rows of `--help`.
pub(crate) fn sections() -> Vec<Section<Parsing>> {
    vec![Section {
        title: "Inspector",
        flags: vec![Flag::optional(
            &["--inspect"],
            "ADDR",
            "open a loopback port for agents: tab-separated lines (hello, \
                 tree, scene, files, open, get, flip, step, set, act, pause, play, watch \
                 glance|notices, rows PAGE); port 0 takes a free one and prints it \
                 [127.0.0.1:8586]",
            |p: &mut Parsing, v| {
                p.args.inspect.addr = Some(match v {
                    Some(v) => parse_addr(v.text).map_err(|e| format!("{}: {e}", v.flag))?,
                    None => default_addr(),
                });
                Ok(())
            },
        )],
    }]
}

/// The run's server for `--inspect`: `None` without the flag, or with the reason printed
/// when the port does not open. Prints `inspector: listening on ADDR`.
pub(crate) fn open(args: &InspectArgs) -> Option<Server> {
    let addr = args.addr?;
    let server = match Server::bind(addr) {
        Ok(s) => s,
        Err(e) => {
            println!("inspector: {addr} did not open ({e})");
            return None;
        }
    };
    println!("inspector: listening on {}", server.addr());
    Some(server)
}

impl Run {
    /// The inspector's turn in the frame, after the menu's step: every client line answered
    /// over the run, then the watched streams with the last frame's figures (`dt` its wall).
    pub(crate) fn inspect_step(&mut self, dt: f32) {
        let Some(mut server) = self.inspect.take() else {
            return;
        };
        profiling::scope!("inspector serve");
        server.serve(self);
        let glance = self.glance(dt);
        let notice = self.notice.as_ref().map(|(t, at)| (t.as_str(), *at));
        server.frame(glance.as_ref(), notice);
        self.inspect = Some(server);
    }
}

impl Run {
    /// Bumps the monotonic host state generation so editors refresh `tree`/`scene` only when
    /// settings, hierarchy, or placements change (ADR-0124).
    pub(crate) fn bump_state_gen(&mut self) {
        self.state_gen = self.state_gen.wrapping_add(1).max(1);
    }

    /// The last frame's figures for a `glance` line, `dt` its wall time in seconds; `None` on
    /// the first frame, whose delta spans the start-up.
    pub(crate) fn glance(&self, dt: f32) -> Option<Glance> {
        (self.frame > 0).then(|| Glance {
            frame_ms: dt * 1e3,
            main_ms: self.hud.cpu_ms,
            bake_ms: self
                .args
                .bake_thread()
                .then_some(self.queue.line_step_p50 as f32),
            gpu_ms: self.hud.march_ms,
        })
    }
}

impl MenuHost for Run {
    fn modes(&self) -> &Modes {
        &self.modes
    }

    fn view(&self) -> RunView {
        self.run_view()
    }

    fn embedded(&self) -> bool {
        self.embedded
    }

    fn settings_layers(
        &self,
    ) -> Option<(svet_render::RenderSettings, &crate::settings_file::Layers)> {
        Some((self.live_settings(), &self.args.settings_layers))
    }

    /// The menu's activation, through [`Run::menu_act`]: what the menu's `Enter` does.
    fn activate(&mut self, a: Activated) {
        self.menu_act(a);
    }

    fn notice(&self) -> Option<&str> {
        let now = crate::app::ms_since(self.start);
        self.notice
            .as_ref()
            .filter(|(_, at)| now - at < crate::hud::BANNER_MS)
            .map(|(l, _)| l.as_str())
    }

    /// The notice row from now, unprinted: the menu's own line already printed the change. A
    /// toggle's reads as a key press's ([`Run::show_change`]).
    fn show(&mut self, label: &str, text: String) {
        self.show_change(label, text);
    }

    /// The page from the HUD's values: refreshed first while the stats overlay is hidden (a
    /// shown one refreshed them this frame); the `perf` page is the profiler's while that
    /// page shows, as in the window.
    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>) {
        if !self.hud.visible {
            let g = self
                .gfx
                .as_ref()
                .map(|g| crate::setup::GfxSample::of(g, None));
            self.refresh_hud_stats(g);
        }
        let h = &self.hud;
        let profiler = (h.frozen.is_some() || h.profiler_page).then_some(&h.page);
        crate::hud::pages::write(page, &h.stats, profiler, text, colors);
    }

    /// The run restarted on `kind`'s flag set to `value`, through the source switch: the
    /// run's own flags with that one replaced, parsed while preserving active `settings.toml`
    /// and in-window layers.
    fn open(&mut self, kind: files::Kind, value: &str) -> Result<(), String> {
        let argv = files::argv_with(&self.args.argv, kind, value);
        let args = crate::cli::parse_args_preserving(argv, &self.args)?;
        self.opened = Some(args);
        self.switch = true;
        self.bump_state_gen();
        Ok(())
    }

    /// The hold on the server's tick and the clock (`run::hold`); the tick a held run stops
    /// at counts the steps still to come.
    fn hold(&mut self, hold: session::Hold) -> (bool, u64) {
        let (paused, steps) = self.held.take(hold);
        let tick = self.net.as_ref().map_or(0, |n| n.server.current_tick());
        self.bump_state_gen();
        (paused, tick + u64::from(steps))
    }

    fn open_source(&mut self, name: &str) -> Result<(), String> {
        let mode = crate::cli::SOURCES
            .iter()
            .copied()
            .find(|m| m.source_name() == Some(name))
            .ok_or_else(|| format!("unknown source \"{name}\""))?;
        let argv = crate::run::switch::argv_for(&self.args.argv, mode);
        let mut args = crate::cli::parse_args_preserving(argv, &self.args)?;
        args.eye = None;
        self.opened = Some(args);
        self.switch = true;
        self.bump_state_gen();
        Ok(())
    }

    fn focus(&mut self, id: &str) -> Result<String, String> {
        let target = if let Some(rest) = id.strip_prefix("entity-") {
            let raw: u32 = rest
                .parse()
                .map_err(|_| format!("invalid entity node \"{id}\""))?;
            let placed = self
                .modes
                .walkers
                .placed
                .iter()
                .find(|p| p.id.0 == raw)
                .ok_or_else(|| format!("no placed entity \"{id}\""))?;
            self.modes.walkers.aimed = Some(placed.id);
            svet_render::glam::Vec3::from_array(placed.feet)
        } else if let Some(rest) = id.strip_prefix("light-") {
            let idx: usize = rest
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or_else(|| format!("invalid light node \"{id}\""))?;
            let l = self
                .modes
                .lights
                .lights
                .get(idx)
                .ok_or_else(|| format!("no light \"{id}\""))?;
            svet_render::glam::Vec3::from_array(l.light.pos)
        } else if let Some(rest) = id.strip_prefix("structure-") {
            let idx: usize = rest
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or_else(|| format!("invalid structure node \"{id}\""))?;
            let (_, corner) = self
                .modes
                .stamped_structures
                .get(idx)
                .ok_or_else(|| format!("no structure \"{id}\""))?;
            svet_render::glam::Vec3::new(corner[0] as f32, corner[1] as f32, corner[2] as f32)
        } else if let Some(rest) = id.strip_prefix("media-") {
            let vid: u32 = rest
                .parse()
                .map_err(|_| format!("invalid media node \"{id}\""))?;
            let vol = self
                .modes
                .lights
                .media
                .items
                .iter()
                .find(|v| v.id == vid)
                .ok_or_else(|| format!("no media volume \"{id}\""))?;
            let inv_vs = 1.0 / self.modes.voxel_size.max(1e-4);
            svet_render::glam::Vec3::from_array(vol.center_m.map(|c| c * inv_vs))
        } else {
            return Err(format!("node \"{id}\" has no 3D focus position"));
        };
        let to = target - self.fly.camera.position;
        let horiz = (to.x * to.x + to.y * to.y).sqrt();
        if horiz > 1e-3 || to.z.abs() > 1e-3 {
            self.fly.camera.yaw = to.y.atan2(to.x);
            self.fly.camera.pitch = to.z.atan2(horiz.max(1e-3)).clamp(-1.55, 1.55);
        }
        self.still_frames = 0;
        let msg = format!(
            "focused {id} at ({:.0}, {:.0}, {:.0})",
            target.x, target.y, target.z
        );
        self.say(msg.clone());
        Ok(msg)
    }

    fn state_generation(&self) -> u64 {
        self.state_gen
    }

    fn import_vox(&mut self, path: &str, copy: bool) -> Result<String, String> {
        Run::import_vox(self, path, copy)
    }

    fn belt_assign(&mut self, slot: u32, item: Option<&str>) -> Result<String, String> {
        self.fill_belt();
        let idx = (slot as usize).saturating_sub(1);
        match item {
            None | Some("none") | Some("-") => {
                self.modes.walkers.belt.clear_slot(idx);
                if !self.modes.walkers.belt.on {
                    self.clear_placement();
                }
                self.bump_state_gen();
                Ok("none".to_owned())
            }
            Some(tok) => {
                let resolved = if let Some(it) = session::resolve_belt_item(&self.modes, tok) {
                    it
                } else if std::path::Path::new(tok)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("vox"))
                {
                    let was_on = self.modes.walkers.belt.on;
                    let prev_sel = self.modes.walkers.belt.selected;
                    let _ = Run::import_vox(self, tok, false)?;
                    let it = session::resolve_belt_item(&self.modes, tok)
                        .ok_or_else(|| format!("imported {tok} missing from library"))?;
                    if !was_on {
                        self.end_placement("placement off");
                        self.modes.walkers.belt.selected = prev_sel;
                    }
                    it
                } else {
                    return Err(format!("unknown belt item \"{tok}\""));
                };
                self.modes.walkers.belt.assign(idx, resolved);
                self.bump_state_gen();
                Ok(session::belt_item_id(&self.modes, resolved))
            }
        }
    }

    fn belt_select(&mut self, slot: Option<u32>) -> Result<String, String> {
        self.fill_belt();
        match slot {
            None => {
                self.end_placement("placement off");
                self.bump_state_gen();
                Ok("off".to_owned())
            }
            Some(s) => {
                let idx = (s as usize).saturating_sub(1);
                let Some(item) = self.modes.walkers.belt.slots[idx] else {
                    return Err(format!("belt slot {s} is empty"));
                };
                self.modes
                    .walkers
                    .belt
                    .select(idx, crate::app::ms_since(self.start));
                self.belt_selected();
                self.bump_state_gen();
                Ok(session::belt_item_id(&self.modes, item))
            }
        }
    }

    fn belt_pick(&mut self) -> Result<String, String> {
        self.fill_belt();
        if let Some(item) = self.pick_eyedropper() {
            self.bump_state_gen();
            Ok(session::belt_item_id(&self.modes, item))
        } else {
            Err("eyedropper: nothing aimed".to_owned())
        }
    }

    fn prepare_belt(&mut self) {
        self.fill_belt();
    }

    fn specimen_load(&mut self, id: &str, out: &mut Vec<String>) {
        let Some(preset) = flora::preset_by_id(id) else {
            out.push(session::err(3, format!("unknown specimen \"{id}\"")));
            return;
        };
        let on_spec = self.args.mode.is_specimens();
        let stage = self
            .specimen_stage
            .get_or_insert_with(|| crate::specimens::SpecimenStage::new(on_spec));
        stage.preset_id = preset.id.to_owned();
        stage.params = preset.defaults;
        if stage.view == flora::StudioView::Gallery {
            stage.view = flora::StudioView::Single;
        }
        let pal = {
            let table = self.world.materials();
            crate::specimens::palette_from_table(&table)
        };
        let res = if let Some(net) = self.net.as_mut() {
            stage.restamp_server(&mut net.server, &pal)
        } else {
            stage.load_dry(id, &pal)
        };
        match res {
            Ok(()) => {
                if on_spec {
                    self.fly.camera = match stage.view {
                        flora::StudioView::Lifecycle => {
                            crate::specimens::lifecycle_camera(stage.last_span_x, stage.last_max_h)
                        }
                        _ => crate::specimens::stage_camera(stage.last_max_h),
                    };
                }
                self.still_frames = 0;
                out.push(format!(
                    "ok\tspecimen\tload\t{}\t{:016x}",
                    stage.preset_id, stage.last_prefab_id
                ));
                stage.write_knobs_and_stats(out);
                let label = preset.label;
                self.bump_state_gen();
                self.say(format!("specimen: {label}"));
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn specimen_set(&mut self, key: &str, val: &str, out: &mut Vec<String>) {
        let on_spec = self.args.mode.is_specimens();
        let stage = self
            .specimen_stage
            .get_or_insert_with(|| crate::specimens::SpecimenStage::new(on_spec));
        let mut next = stage.params;
        if let Err(why) = next.set_knob(key, val) {
            out.push(session::err(3, why));
            return;
        }
        stage.params = next;
        if stage.view == flora::StudioView::Gallery {
            stage.view = flora::StudioView::Single;
        }
        let pal = {
            let table = self.world.materials();
            crate::specimens::palette_from_table(&table)
        };
        let res = if let Some(net) = self.net.as_mut() {
            stage.restamp_server(&mut net.server, &pal)
        } else {
            stage.set_dry(key, val, &pal)
        };
        match res {
            Ok(()) => {
                self.still_frames = 0;
                out.push(format!("ok\tspecimen\tset\t{key}\t{val}"));
                stage.write_knobs_and_stats(out);
                self.bump_state_gen();
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn specimen_reset(&mut self, out: &mut Vec<String>) {
        let on_spec = self.args.mode.is_specimens();
        let stage = self
            .specimen_stage
            .get_or_insert_with(|| crate::specimens::SpecimenStage::new(on_spec));
        let Some(preset) = flora::preset_by_id(&stage.preset_id) else {
            out.push(session::err(2, "no active specimen"));
            return;
        };
        stage.params = preset.defaults;
        if stage.view == flora::StudioView::Gallery {
            stage.view = flora::StudioView::Single;
        }
        let pal = {
            let table = self.world.materials();
            crate::specimens::palette_from_table(&table)
        };
        let res = if let Some(net) = self.net.as_mut() {
            stage.restamp_server(&mut net.server, &pal)
        } else {
            stage.reset_dry(&pal)
        };
        match res {
            Ok(()) => {
                self.still_frames = 0;
                out.push(format!(
                    "ok\tspecimen\treset\t{}\t{:016x}",
                    stage.preset_id, stage.last_prefab_id
                ));
                stage.write_knobs_and_stats(out);
                self.bump_state_gen();
            }
            Err(why) => out.push(session::err(2, why)),
        }
    }

    fn specimen_view(&mut self, mode: &str, out: &mut Vec<String>) {
        let Some(view) = flora::StudioView::from_name(mode) else {
            out.push(session::err(
                3,
                format!("unknown specimen view \"{mode}\"; use single, lifecycle or gallery"),
            ));
            return;
        };
        let on_spec = self.args.mode.is_specimens();
        let stage = self
            .specimen_stage
            .get_or_insert_with(|| crate::specimens::SpecimenStage::new(on_spec));
        stage.view = view;
        let pal = {
            let table = self.world.materials();
            crate::specimens::palette_from_table(&table)
        };
        match view {
            flora::StudioView::Gallery => {
                if let Err(why) = stage.view_dry(view, &pal) {
                    out.push(session::err(3, why));
                    return;
                }
                if on_spec && self.args.specimens_shot == "stage" {
                    let mut args = self.args.clone();
                    args.specimens_shot = "all";
                    args.eye = None;
                    self.opened = Some(args);
                    self.switch = true;
                } else if on_spec && let Some(s) = flora::shot("all") {
                    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
                    self.fly.camera = crate::camera_looking_at(center(s.eye), center(s.target));
                }
                self.still_frames = 0;
                out.push(format!("ok\tspecimen\tlayout\t{}", view.name()));
                if let Some(st) = &self.specimen_stage {
                    st.write_knobs_and_stats(out);
                }
                self.bump_state_gen();
                self.say("specimens: showcase gallery".to_owned());
            }
            flora::StudioView::Single | flora::StudioView::Lifecycle => {
                let res = if let Some(net) = self.net.as_mut() {
                    stage.restamp_server(&mut net.server, &pal)
                } else {
                    stage.view_dry(view, &pal)
                };
                match res {
                    Ok(()) => {
                        if on_spec {
                            self.fly.camera = match view {
                                flora::StudioView::Lifecycle => crate::specimens::lifecycle_camera(
                                    stage.last_span_x,
                                    stage.last_max_h,
                                ),
                                _ => crate::specimens::stage_camera(stage.last_max_h),
                            };
                        }
                        self.still_frames = 0;
                        out.push(format!("ok\tspecimen\tlayout\t{}", view.name()));
                        stage.write_knobs_and_stats(out);
                        self.bump_state_gen();
                        self.say(format!("specimens: {}", view.name()));
                    }
                    Err(why) => out.push(session::err(3, why)),
                }
            }
        }
    }

    fn clear_placement(&mut self) {
        self.end_placement("placement off");
        self.bump_state_gen();
    }

    fn set_light_place(&mut self, kind: Option<crate::lights::LightPlaceKind>) {
        Run::set_light_place(self, kind);
    }

    fn set_media_place(&mut self, kind: Option<crate::lights::MediaPlaceKind>) {
        Run::set_media_place(self, kind);
    }

    fn media_add(&mut self, args: &[&str], out: &mut Vec<String>) {
        let fallback_pos = args
            .first()
            .copied()
            .and_then(crate::lights::MediaPlaceKind::parse)
            .map(|k| self.media_aim_pos_m(k))
            .unwrap_or([0.0; 3]);
        match session::apply_media_add(&mut self.modes.lights.media, args, |_| fallback_pos) {
            Ok(line) => {
                self.still_frames = 0;
                self.bump_state_gen();
                out.push(line);
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn media_move(&mut self, args: &[&str], out: &mut Vec<String>) {
        match session::apply_media_move(&mut self.modes.lights.media, args) {
            Ok(line) => {
                self.still_frames = 0;
                self.bump_state_gen();
                out.push(line);
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn media_set(&mut self, args: &[&str], out: &mut Vec<String>) {
        match session::apply_media_set(&mut self.modes.lights.media, args) {
            Ok(line) => {
                self.still_frames = 0;
                self.bump_state_gen();
                out.push(line);
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn media_remove(&mut self, id: &str, out: &mut Vec<String>) {
        match session::apply_media_remove(&mut self.modes.lights.media, id) {
            Ok(line) => {
                self.still_frames = 0;
                self.bump_state_gen();
                out.push(line);
            }
            Err(why) => out.push(session::err(3, why)),
        }
    }

    fn set_clip(&mut self, name: &str) -> Result<String, String> {
        self.bump_state_gen();
        self.modes.walkers.select_clip(name)
    }

    fn set_variant(&mut self, name: &str) -> Result<String, String> {
        self.bump_state_gen();
        self.modes.walkers.select_variant(name)
    }

    fn set_time_minutes(&mut self, minutes: f64) -> bool {
        self.modes.clock.minutes = minutes;
        self.still_frames = 0;
        self.bump_state_gen();
        true
    }

    fn dump_profile(&mut self, root: Option<&str>) -> Result<std::path::PathBuf, String> {
        let dir = self.write_latest_profile_bundle(root.map(std::path::Path::new))?;
        self.say(format!(
            "profiler: latest bundle written to {}",
            dir.display()
        ));
        Ok(dir)
    }

    /// Top-down elevation sample grid around the camera by casting vertical DDA rays through the
    /// loaded world (Plan 0164 Phase 3).
    fn contour(&self, size: u32, step: u32) -> Option<session::ElevationGrid> {
        let size = size.clamp(4, 128);
        let step = step.clamp(1, 64);
        let half = (i64::from(size) * i64::from(step)) / 2;
        let cx = self.fly.camera.position.x.floor() as i64;
        let cy = self.fly.camera.position.y.floor() as i64;
        let cz = self.fly.camera.position.z.floor() as i64;
        let x0 = cx - half;
        let y0 = cy - half;
        let z_top = (cz + 160).clamp(-4096, 4096);
        let max_t = 320 * svet_world::FIXED_ONE;
        let mut heights = Vec::with_capacity((size * size) as usize);
        let mut z_min = i32::MAX;
        let mut z_max = i32::MIN;
        for gy in 0..size {
            let wy = y0 + i64::from(gy) * i64::from(step);
            for gx in 0..size {
                let wx = x0 + i64::from(gx) * i64::from(step);
                let origin = svet_world::Fixed3([
                    wx * svet_world::FIXED_ONE + svet_world::FIXED_ONE / 2,
                    wy * svet_world::FIXED_ONE + svet_world::FIXED_ONE / 2,
                    z_top * svet_world::FIXED_ONE,
                ]);
                let hit = self
                    .world
                    .raycast(origin, [0, 0, -svet_world::FIXED_ONE], max_t)
                    .ok()
                    .flatten();
                let z = hit.map(|h| h.voxel.0[2]);
                if let Some(zv) = z {
                    z_min = z_min.min(zv);
                    z_max = z_max.max(zv);
                }
                heights.push(z);
            }
        }
        let range = if z_min <= z_max {
            [z_min, z_max]
        } else {
            [0, 0]
        };
        Some(session::ElevationGrid {
            size,
            step,
            origin: [x0 as i32, y0 as i32],
            range,
            heights,
        })
    }
}

impl_menu_host_as_inspect_host!(Run);

#[cfg(test)]
mod tester_tests {
    use crate::test_support::argv;

    /// Plan 0118 Phase 5: `--tester --inspect` is refused at parse with the reason (the
    /// binary exits 2 on a parse error); without `--tester` it parses. Plan 0138 Phase 1:
    /// `--inspector` is no flag.
    #[test]
    fn a_tester_run_opens_no_port() {
        let e = crate::cli::parse_args_from(argv(&["--path", "cave", "--tester", "--inspect"]))
            .err()
            .expect("refused");
        assert_eq!(e, super::TESTER_REFUSAL);
        assert!(e.contains("--tester opens no port"));
        let plain = crate::cli::parse_args_from(argv(&["--path", "cave", "--inspect"]));
        assert!(plain.is_ok(), "{:?}", plain.err());
        let gone = crate::cli::parse_args_from(argv(&["--path", "cave", "--inspector"]));
        assert!(gone.is_err(), "--inspector parses");
    }
}
