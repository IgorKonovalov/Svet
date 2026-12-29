//! Belt selection, entity ghost preview and structure placement for [`Run`].

#[path = "media_place.rs"]
mod media_place;

use crate::app::ms_since;
use crate::entities::Pick;
use crate::entities::belt;
use crate::entities::mover::Stance;
use crate::entities::picker::full_words;
use crate::run::Run;

impl Run {
    /// Fills the belt once from entities (`belt::entity_order`), structures, built-in lights,
    /// and rigid-body props (ADR-0140).
    pub(crate) fn fill_belt(&mut self) {
        if self.modes.walkers.belt.filled() {
            return;
        }
        let structures = self.modes.structures.order();
        let w = &mut self.modes.walkers;
        let order = belt::entity_order(&w.library);
        let lights = [
            crate::lights::LightPlaceKind::Analytic,
            crate::lights::LightPlaceKind::VoxelLamp,
        ];
        w.belt.fill_unified(
            &order,
            &structures,
            &lights,
            crate::entities::bodies::PROP_COUNT,
        );
    }

    /// An item's display name: entity, structure, light kind, or rigid-body prop.
    pub(super) fn item_name(&self, item: belt::Item) -> String {
        let lib = &self.modes.walkers.library;
        match item {
            belt::Item::Entity(i) => lib
                .entries
                .get(i)
                .map_or("", |e| e.name.as_str())
                .to_owned(),
            belt::Item::Structure(j) => self
                .modes
                .structures
                .entries
                .get(j)
                .map_or_else(String::new, |e| e.name.clone()),
            belt::Item::Light(kind) => kind.name().to_owned(),
            belt::Item::Prop(p) => belt::prop_name(p).to_owned(),
            belt::Item::Media(kind) => kind.name().to_owned(),
        }
    }

    /// Active light placement kind, whether armed via a `BeltItem::Light` slot or legacy
    /// `Modes::light_place`.
    pub(crate) fn active_light_place(&self) -> Option<crate::lights::LightPlaceKind> {
        self.modes.light_place.or_else(|| {
            self.modes
                .walkers
                .belt
                .light()
                .filter(|_| self.modes.walkers.belt.on)
        })
    }

    /// After the belt's selection changed: the library's selection follows the slot's entity,
    /// and the ghost stands anew.
    pub(crate) fn belt_selected(&mut self) {
        self.bump_state_gen();
        let w = &mut self.modes.walkers;
        if let Some(i) = w.belt.entry().filter(|&i| i < w.library.entries.len()) {
            w.library.selected = i;
        }
        self.sync_ghost();
    }

    /// A chooser's `Enter` on `item`: the slot that holds it selected, else it goes into the
    /// selected slot; the menu closes and placement mode starts there.
    pub(super) fn choose(&mut self, item: belt::Item) {
        self.modes.light_place = None;
        self.modes.lights.media.placing = None;
        self.fill_belt();
        let now = ms_since(self.start);
        let belt = &mut self.modes.walkers.belt;
        let s = match belt.slot_of(item) {
            Some(s) => s,
            None => {
                belt.assign(belt.selected, item);
                belt.selected
            }
        };
        belt.select(s, now);
        self.menu.close();
        self.belt_selected();
    }

    /// Ends placement mode (entity, structure, or light preview): the ghost removed, the turn
    /// reset; says `words`.
    pub(crate) fn end_placement(&mut self, words: &str) {
        self.bump_state_gen();
        self.modes.walkers.belt.end();
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        self.modes.walkers.clear_overlay();
        self.modes.light_place = None;
        self.modes.lights.media.placing = None;
        self.say(words);
    }

    /// Enters or exits live 3D wall/surface light placement preview (Plan 0170 Phase 2).
    pub(crate) fn set_light_place(&mut self, kind: Option<crate::lights::LightPlaceKind>) {
        self.bump_state_gen();
        self.modes.walkers.belt.end();
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        self.modes.walkers.clear_overlay();
        self.modes.lights.media.placing = None;
        if let Some(k) = kind {
            self.modes.light_kind = k;
            self.menu.close();
            self.say(format!("place light: {}", k.name()));
        } else {
            self.say("light placement off");
        }
        self.modes.light_place = kind;
        self.sync_ghost();
    }

    /// Live zero-reload `.vox` import (`import\t<path>[\tcopy]`, ADR-0125, Plan 0170 Phase 2):
    /// parses the `.vox`, appends only missing palette/`MATL` rows via `WorldWriter`, optionally
    /// copies the file into `assets/structures/<name>/<name>.vox`, registers it in the live
    /// structures library, refreshes icons, and activates 3D ghost placement.
    pub(crate) fn import_vox(&mut self, path_str: &str, copy: bool) -> Result<String, String> {
        let path = std::path::Path::new(path_str);
        if !path.is_file() {
            return Err(format!("no file {path_str}"));
        }
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("vox"))
        {
            return Err(format!("{path_str}: expected a .vox file"));
        }
        let file = crate::structures::read(path)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("imported");
        let name: String = stem
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let new_rows = {
            let table = self.world.materials();
            crate::structures::missing_rows(&file, &table)
        };
        let added_rows = new_rows.len();
        if !new_rows.is_empty() {
            let Some(net) = self.net.as_mut() else {
                return Err("import: no server in this run".to_owned());
            };
            net.server
                .append_materials(&new_rows)
                .map_err(|e| format!("import {name}: {e}"))?;
        }
        if copy {
            let dst_dir = crate::structures::dir_of(&self.args).join(&name);
            std::fs::create_dir_all(&dst_dir)
                .map_err(|e| format!("copy to {}: {e}", dst_dir.display()))?;
            let dst = dst_dir.join(format!("{name}.vox"));
            let same = dst.exists()
                && std::fs::canonicalize(&dst)
                    .ok()
                    .zip(std::fs::canonicalize(path).ok())
                    .is_some_and(|(a, b)| a == b);
            if !same {
                std::fs::copy(path, &dst).map_err(|e| format!("copy to {}: {e}", dst.display()))?;
            }
        }
        let idx = {
            let table = self.world.materials();
            self.modes
                .structures
                .import_entry(name.clone(), file, &table, added_rows)?
        };
        {
            let table = self.world.materials();
            crate::structures::refresh_icons(&mut self.modes, &table);
        }
        self.choose(belt::Item::Structure(idx));
        self.bump_state_gen();
        let words = format!("imported {name} (+{added_rows} materials)");
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
        Ok(format!(
            "{}\t{}\t+{}",
            crate::inspect::tree::field(&name),
            idx,
            added_rows
        ))
    }

    /// Cycles wall light placement mode: off -> last kind -> alternate kind -> off.
    pub(crate) fn cycle_light_place(&mut self) {
        let next = match self.modes.light_place {
            None => Some(self.modes.light_kind),
            Some(crate::lights::LightPlaceKind::Analytic) => {
                Some(crate::lights::LightPlaceKind::VoxelLamp)
            }
            Some(crate::lights::LightPlaceKind::VoxelLamp) => None,
        };
        self.set_light_place(next);
    }

    /// Temporary analytic point light positioned at the aimed wall/surface while Analytic light
    /// placement preview is active, so the surrounding wall illuminates live (Plan 0170 Phase 2).
    pub(crate) fn light_preview_point(&self) -> Option<svet_render::Light> {
        if self.active_light_place() != Some(crate::lights::LightPlaceKind::Analytic) {
            return None;
        }
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let hit = self.cast_world(eye, fwd, reach);
        let (pos, _) = crate::lights::aim_surface_at(
            eye,
            fwd,
            hit,
            self.modes.lights.surface_gap(),
            self.modes.lights.miss_drop(),
        );
        Some(svet_render::Light {
            color: self.modes.lights.picked().1,
            ..svet_render::Light::point(pos, self.modes.lights.drop_intensity())
        })
    }

    /// Commits the aimed wall/surface light on Left-Click: either an analytic `TestLight`
    /// (selectable in Scene Hierarchy) or a stamped 3x3x3 emissive voxel lamp entering
    /// `bake::Store` (Plan 0170 Phase 2).
    pub(super) fn place_light_wall(&mut self, kind: crate::lights::LightPlaceKind) {
        self.bump_state_gen();
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let hit = self.cast_world(eye, fwd, reach);
        let words = match kind {
            crate::lights::LightPlaceKind::Analytic => {
                let lamp = self.modes.lighting.lamp;
                match self.modes.lights.drop_at(lamp, eye, fwd, hit) {
                    Ok(()) => {
                        self.modes.walkers.newest.push(false);
                        self.modes.lights.count_words(lamp, self.modes.light_cap)
                    }
                    Err(line) => line.to_owned(),
                }
            }
            crate::lights::LightPlaceKind::VoxelLamp => {
                let (color_name, rgb) = self.modes.lights.picked();
                let mat_name = format!("voxel_lamp_{color_name}");
                let existing = {
                    let table = self.world.materials();
                    (1..table.len())
                        .map(|i| i as svet_world::MaterialId)
                        .find(|&id| table.get(id).is_some_and(|m| m.name == mat_name))
                };
                let mat_id = match existing {
                    Some(id) => Ok(id),
                    None => match self.net.as_mut() {
                        Some(net) => net
                            .server
                            .append_materials(&[crate::lights::lamp_material(color_name, rgb)])
                            .map(|ids| ids[0])
                            .map_err(|e| format!("voxel lamp: {e}")),
                        None => Err("voxel lamp: no server in this run".to_owned()),
                    },
                };
                match mat_id {
                    Ok(mat) => {
                        let (pos, _) = crate::lights::aim_surface_at(
                            eye,
                            fwd,
                            hit,
                            self.modes.lights.surface_gap(),
                            self.modes.lights.miss_drop(),
                        );
                        let corner = pos.map(|v| v.round() as i32 - 1);
                        let prefab = std::sync::Arc::new(crate::lights::lamp_prefab(mat));
                        let Some(net) = self.net.as_mut() else {
                            return self.refuse("voxel lamp: no server in this run".to_owned());
                        };
                        let reg = net
                            .server
                            .register_prefab(prefab.clone())
                            .and_then(|_| net.client.register_prefab(prefab.clone()));
                        if let Err(e) = reg {
                            return self.refuse(format!("voxel lamp: {e}"));
                        }
                        let seq = net.server.submit(svet_world::Op::Stamp {
                            prefab: prefab.id(),
                            origin: svet_world::VoxelCoord(corner),
                            rot: svet_world::Rot::IDENTITY,
                            policy: svet_world::StampPolicy::Overwrite,
                            region: None,
                        });
                        self.direct_seqs.insert(seq);
                        let label = format!("voxel lamp ({color_name})");
                        self.modes.stamped_structures.push((label.clone(), corner));
                        self.structure_placed = Some(crate::run::PlacedNotice {
                            words: format!("placed {label}"),
                            seqs: vec![seq],
                        });
                        format!("placed {label}")
                    }
                    Err(e) => e,
                }
            }
        };
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
        self.sync_ghost();
    }

    /// Positions the translucent light preview overlay at the aimed surface.
    fn sync_light_overlay(&mut self) {
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let hit = self.cast_world(eye, fwd, reach);
        let (pos, _) = crate::lights::aim_surface_at(
            eye,
            fwd,
            hit,
            self.modes.lights.surface_gap(),
            self.modes.lights.miss_drop(),
        );
        let corner = pos.map(|v| v.round() as i32 - 2);
        let mat = if self.world.materials().len() > 1 {
            1
        } else {
            0
        };
        let (_, rgb) = self.modes.lights.picked();
        let rgba = [
            (rgb[0] * 0.4 + 0.6).min(1.0),
            (rgb[1] * 0.4 + 0.6).min(1.0),
            (rgb[2] * 0.4 + 0.6).min(1.0),
            0.72,
        ];
        self.modes.walkers.show_overlay(
            crate::entities::OverlayKey::LightWall(mat),
            || crate::lights::lamp_ghost_model(mat, mat),
            corner,
            rgba,
        );
    }

    /// Positions the translucent rigid-body prop preview overlay at the aimed surface.
    fn sync_prop_overlay(&mut self, prop_idx: usize) {
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let hit = self.cast_world(eye, fwd, reach);
        let (pos, _) = crate::lights::aim_surface_at(eye, fwd, hit, 5.0, 25.0);
        let table = self.world.materials();
        let prefabs = crate::entities::bodies::prop_preview_prefabs(&table);
        let prefab = prefabs[prop_idx % prefabs.len()].1.clone();
        let half = prefab.size().map(|s| (s / 2) as i32);
        let corner = [0, 1, 2].map(|k| pos[k].round() as i32 - half[k]);
        if let Some(model) = crate::entities::bodies::model_from_prefab(&prefab, [0; 3]) {
            self.modes.walkers.show_overlay(
                crate::entities::OverlayKey::Prop(prop_idx % prefabs.len()),
                move || (*model).clone(),
                corner,
                [1.0, 0.85, 0.35, 0.58],
            );
        }
    }

    /// The ghost kept in step with the mode: in placement mode with the menu closed the
    /// selected slot's entry stands at [`Run::aim_feet`] (a surface body's on the aimed face)
    /// facing the camera, turned by the belt's turn; anywhere else, and for an empty slot, there is none (opening the menu ends
    /// the mode). A refusal (an entry in error, a full set) says its words once.
    pub(crate) fn sync_ghost(&mut self) {
        if let Some(words) = self.modes.structures.poll() {
            self.say(words);
        }
        let w = &mut self.modes.walkers;
        if self.menu.is_open() {
            if w.belt.on {
                w.belt.end();
            }
            self.modes.light_place = None;
            self.modes.lights.media.placing = None;
        }
        if self.active_light_place().is_some() {
            return self.sync_light_overlay();
        }
        if let Some(kind) = self.active_media_place() {
            return self.sync_media_overlay(kind);
        }
        if let Some(prop_idx) = self
            .modes
            .walkers
            .belt
            .prop()
            .filter(|_| self.modes.walkers.belt.on)
        {
            return self.sync_prop_overlay(prop_idx);
        }
        if let Some(j) = self
            .modes
            .walkers
            .belt
            .structure()
            .filter(|_| self.modes.walkers.belt.on)
        {
            self.modes.walkers.clear_preview();
            self.modes.walkers.clear_overlay();
            return self.sync_frame(j);
        }
        self.modes.walkers.clear_frame();
        let Some(i) = self
            .modes
            .walkers
            .belt
            .entry()
            .filter(|_| self.modes.walkers.belt.on)
        else {
            self.modes.walkers.clear_preview();
            if self.modes.walkers.belt.on {
                self.modes.walkers.clear_overlay();
            } else {
                self.sync_carve_ghost();
            }
            return;
        };
        let entry = match self.modes.walkers.pick_at(i) {
            Pick::Rig(i) => i,
            Pick::Refused(why) => {
                self.modes.walkers.clear_preview();
                self.modes.walkers.clear_overlay();
                return self.say_once(why);
            }
        };
        let extent = {
            let table = self.world.materials();
            self.modes.walkers.extent_of(entry, &table)
        };
        let w = &self.modes.walkers;
        let body = w.library.entries.get(entry).and_then(|e| e.viewer()?.body);
        let kind = match body {
            Some(svet_assets::rig::RigBody::Surface { .. }) => belt::Stand::Surface,
            _ => belt::Stand::Floor,
        };
        let (point, up, eye) = self.aim_feet(extent, kind);
        let cam_up = self.fly.camera.basis().2.to_array();
        let turn = self.modes.walkers.belt.turn_rad();
        let stance = Stance::facing(point, up, eye, cam_up, turn);
        let shown = {
            let table = self.world.materials();
            self.modes.walkers.show_preview(&table, entry, stance)
        };
        if let Err(words) = shown {
            self.modes.walkers.clear_overlay();
            self.say_once(words);
            return;
        }
        // Translucent white wireframe bounding box around the semi-transparent entity ghost.
        if let Some(preview) = &self.modes.walkers.preview
            && let Some((lo, hi)) = self.modes.walkers.set.bounds(preview.id)
        {
            let corner = [0, 1, 2].map(|k| (lo.0[k] as f32 / 256.0).floor() as i32);
            let size = [0, 1, 2]
                .map(|k| (((hi.0[k] as f32 / 256.0).ceil() as i32 - corner[k]).max(1)) as u32);
            let mat = if self.world.materials().len() > 1 {
                1
            } else {
                0
            };
            if mat > 0 {
                self.modes.walkers.show_overlay(
                    crate::entities::OverlayKey::EntityWire(size),
                    || crate::structures::frame_model(size, mat),
                    corner,
                    [0.92, 0.96, 1.0, 0.68],
                );
            }
        }
    }

    /// Semi-transparent dark-red carve silhouette at the aimed solid surface when flying in
    /// interactive carve mode (not placing, menu closed, no tour/autopilot; Plan 0170 Phase 2).
    fn sync_carve_ghost(&mut self) {
        let interactive = !self.menu.is_open()
            && self.player.is_none()
            && self.pilot.is_none()
            && self.args.path.is_none();
        if !interactive {
            self.modes.walkers.clear_overlay();
            return;
        }
        let mat = if self.world.materials().len() > 1 {
            1
        } else {
            0
        };
        if mat == 0 {
            self.modes.walkers.clear_overlay();
            return;
        }
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let Some((t, _)) = self.cast_world(eye, fwd, reach) else {
            self.modes.walkers.clear_overlay();
            return;
        };
        let hit = [0, 1, 2].map(|k| eye[k] + fwd[k] * t);
        let radius = self.modes.dig_radius;
        let r = ((radius.max(svet_world::FIXED_ONE) + svet_world::FIXED_ONE / 2)
            / svet_world::FIXED_ONE)
            .clamp(1, 20) as i32;
        let corner = hit.map(|v| v.floor() as i32 - r);
        self.modes.walkers.show_overlay(
            crate::entities::OverlayKey::CarveSphere(r),
            || crate::lights::carve_ghost_model(radius, mat).0,
            corner,
            [0.78, 0.06, 0.06, 0.55],
        );
    }

    /// A structure's ghost kept in step: entry `j`'s coarse copy in its box's frame
    /// (`structures::ghost_model`, the body made once per scale, a large one on a worker with
    /// the frame alone until it arrives) with its minimum corner at [`Run::aim_corner`], at the
    /// modes' scale and the belt's quarter turns. The castle's
    /// build starts on its first selection and there is no ghost until it arrives; an entry in
    /// error says why once.
    fn sync_frame(&mut self, j: usize) {
        self.modes.edit_axis_max = self.world.limits().edit_axis_max;
        {
            let table = self.world.materials();
            self.modes.structures.build_castle(j, &table);
        }
        let (scale, q) = (
            self.modes.structure_scale,
            self.modes.walkers.belt.quarters(),
        );
        let Some(e) = self.modes.structures.entries.get(j) else {
            return self.modes.walkers.clear_frame();
        };
        if let Some(err) = e.error() {
            let words = format!("{}: {err}", e.name);
            self.modes.walkers.clear_frame();
            return self.say_once(words);
        }
        let (Some(size), Some(scene)) = (e.size(scale, q), e.scene().cloned()) else {
            return self.modes.walkers.clear_frame();
        };
        let corner = self.aim_corner(size);
        // A scale the entry has no scene at (the castle's over 1) stands the frame alone.
        let shown = {
            let table = self.world.materials();
            let body = self
                .modes
                .structures
                .body_at(j, scale, &table)
                .ok()
                .flatten();
            let make = || {
                let row = crate::structures::frame_row(&scene, &table);
                crate::structures::ghost_model(body.as_ref(), q, size, row)
            };
            // A body that arrives from its worker remakes the ghost.
            let key = (j, scale, q, body.is_some());
            self.modes.walkers.show_frame(key, make, corner)
        };
        if let Err(words) = shown {
            self.say_once(words);
        }
    }

    /// Where a box `size` voxels across stands for the camera now by the modes' snap
    /// ([`belt::stand_box`]): its minimum corner, to the voxel. The one place a structure's
    /// ghost and its placement stand.
    pub(crate) fn aim_corner(&self, size: [u32; 3]) -> [i32; 3] {
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let size = size.map(|v| v as f32);
        let corner = belt::stand_box(eye, fwd, size, self.modes.snap, |o, d, max| {
            self.cast_world(o, d, max)
        });
        // A corner on a voxel's face, read in floats, may land a hair under it.
        corner.map(|v| (v + 1e-3).floor() as i32)
    }

    /// Placement mode's click on structure `j`: its scene at the modes' scale, turned by the
    /// belt's quarter turns, with its box's minimum corner at [`Run::aim_corner`], submitted
    /// to the server as ops (`structures::ops`: the air box's stamp when `clear box` is on,
    /// then a stamp per placement), its prefabs registered first. The tick that applies them
    /// says the notice (`placed chapel 4.8 x 3.2 x 4.0 m: 5 ops, 4 chunks now, 0 pending`, the
    /// ops it applied, and `, 1 refused (<why>)` when the server refused any); a prefab whose
    /// registration collides refuses the placement;
    /// the mode stays and the ghost stands anew. A box the scale refuses
    /// (`structures::words::refusal`) places nothing and says why ([`Run::refuse`]).
    fn place_structure(&mut self, j: usize) {
        let (scale, q) = (
            self.modes.structure_scale,
            self.modes.walkers.belt.quarters(),
        );
        self.modes.edit_axis_max = self.world.limits().edit_axis_max;
        if let Some(words) = crate::structures::words::refusal(&self.modes, j) {
            return self.refuse(words);
        }
        let scene_res = {
            let table = self.world.materials();
            self.modes.structures.scene_at(j, scale, &table)
        };
        let scene = match scene_res {
            Ok(s) => s,
            Err(words) => return self.refuse(words),
        };
        let name = self.item_name(belt::Item::Structure(j));
        let s = scene.size();
        let size = if q % 2 == 1 { [s[1], s[0], s[2]] } else { s };
        let corner = self.aim_corner(size);
        if self.modes.place_as == crate::hud::PlaceAs::EntityProp {
            let model = match crate::structures::prop_model(&scene, q) {
                Ok(m) => std::sync::Arc::new(m),
                Err(why) => return self.refuse(why),
            };
            match self.modes.walkers.place_prop(name.clone(), model, corner) {
                Ok(id) => {
                    let words = format!("placed prop {name} #{}", id.0);
                    self.modes.show_lights(words.clone(), ms_since(self.start));
                    self.say(words);
                    self.sync_ghost();
                }
                Err(why) => self.refuse(why),
            }
            return;
        }
        let lo = scene.bounds.0;
        let offset = [0, 1, 2].map(|k| corner[k] - lo[k]);
        let foundation = if self.modes.foundation {
            let fallback = if self.world.materials().len() > 1 {
                1
            } else {
                0
            };
            crate::structures::foundation_op(&self.world, &scene, offset, q, fallback)
        } else {
            None
        };
        let foundation_record = foundation.as_ref().and_then(|(p, op)| match op {
            svet_world::Op::Stamp { origin, .. } => Some((p.clone(), *origin)),
            _ => None,
        });
        let staged_mode = self.modes.build_in_stages && !scene.stages.is_empty();
        let (mut prefabs, mut ops, staged_entry, words) = if staged_mode {
            let mut prefabs = Vec::new();
            let mut ops = Vec::new();
            if self.modes.clear_box
                && let Some((clo, chi)) = crate::structures::clear_box(&scene, offset, q)
            {
                let csize = [0, 1, 2].map(|k| (chi[k] - clo[k] + 1) as u32);
                let air = std::sync::Arc::new(svet_world::Prefab::uniform(csize, svet_world::AIR));
                ops.push(svet_world::Op::Stamp {
                    prefab: air.id(),
                    origin: svet_world::VoxelCoord(clo),
                    rot: svet_world::Rot::IDENTITY,
                    policy: svet_world::StampPolicy::Overwrite,
                    region: None,
                });
                prefabs.push(air);
            }
            if let Some((fp, fop)) = foundation {
                prefabs.push(fp);
                ops.push(fop);
            }
            prefabs.extend(scene.prefabs.iter().cloned());
            let mut staged = crate::structures::StagedStructure {
                name: name.clone(),
                scene: scene.clone(),
                offset,
                quarters: q,
                built_stages: 0,
                foundation: foundation_record,
            };
            let stage_label = if let Some((idx, sname, sops)) = staged.next_stage_ops() {
                ops.extend(sops);
                format!(
                    "placed {name} stage {}/{}: {sname}",
                    idx + 1,
                    staged.total_stages()
                )
            } else {
                format!("placed {name}")
            };
            (prefabs, ops, staged, stage_label)
        } else {
            let v = crate::structures::ops(&scene, offset, q, self.modes.clear_box);
            let mut prefabs = v.prefabs;
            let mut ops = Vec::new();
            let mut iter = v.ops.into_iter();
            if self.modes.clear_box
                && let Some(clear_op) = iter.next()
            {
                ops.push(clear_op);
            }
            if let Some((fp, fop)) = foundation {
                prefabs.push(fp);
                ops.push(fop);
            }
            ops.extend(iter);
            let mut words = format!("placed {name} ");
            crate::structures::words::meters(size, &mut words);
            let staged = crate::structures::StagedStructure {
                name: name.clone(),
                scene: scene.clone(),
                offset,
                quarters: q,
                built_stages: scene.stages.len(),
                foundation: foundation_record,
            };
            (prefabs, ops, staged, words)
        };
        let Some(net) = self.net.as_mut() else {
            return self.refuse("structure: no server in this run".to_owned());
        };
        // A prefab named twice registers once; a collision (a 64-bit accident) would stamp
        // another prefab's voxels, so it refuses the placement before any op goes in.
        let collision = prefabs.iter().find_map(|p| {
            net.server
                .register_prefab(p.clone())
                .and_then(|_| net.client.register_prefab(p.clone()))
                .err()
        });
        if let Some(e) = collision {
            return self.refuse(format!("{name}: {e}"));
        }
        prefabs.clear();
        let seqs: Vec<u32> = ops.drain(..).map(|op| net.server.submit(op)).collect();
        self.direct_seqs.extend(seqs.iter().copied());
        self.modes.staged_status = Some(staged_entry.status_words());
        self.staged_structures.push(staged_entry);
        self.modes.stamped_structures.push((name, corner));
        self.structure_placed = Some(crate::run::PlacedNotice { words, seqs });
        self.sync_ghost();
    }

    /// Menu action `next stage`: stamps the next unbuilt stage of the most recently placed
    /// staged structure using `StampPolicy::IntoAir`.
    pub(crate) fn next_stage(&mut self) {
        let Some(staged) = self.staged_structures.last_mut() else {
            return self.refuse("next stage: no placed structure".to_owned());
        };
        let Some((idx, stage_name, ops)) = staged.next_stage_ops() else {
            let msg = format!(
                "{}: all {} stages built",
                staged.name,
                staged.total_stages()
            );
            return self.say(msg);
        };
        let words = format!(
            "{} stage {}/{}: {stage_name}",
            staged.name,
            idx + 1,
            staged.total_stages()
        );
        let status = staged.status_words();
        let Some(net) = self.net.as_mut() else {
            return self.refuse("next stage: no server in this run".to_owned());
        };
        let seqs: Vec<u32> = ops.into_iter().map(|op| net.server.submit(op)).collect();
        self.direct_seqs.extend(seqs.iter().copied());
        self.modes.staged_status = Some(status);
        self.structure_placed = Some(crate::run::PlacedNotice { words, seqs });
    }

    /// Menu action `reveal`: queues slab-by-slab `reveal(..., Axis::Z, IntoAir)` ops for the
    /// next unbuilt stage of the most recently placed staged structure.
    pub(crate) fn reveal_stage(&mut self) {
        let Some(staged) = self.staged_structures.last_mut() else {
            return self.refuse("reveal: no placed structure".to_owned());
        };
        let Some((idx, stage_name, batches)) =
            staged.reveal_next_stage_ops(crate::structures::REVEAL_SLAB)
        else {
            let msg = format!(
                "{}: all {} stages built",
                staged.name,
                staged.total_stages()
            );
            return self.say(msg);
        };
        let slabs = batches.len();
        let msg = format!(
            "revealing {} stage {}/{}: {stage_name} ({slabs} slabs)",
            staged.name,
            idx + 1,
            staged.total_stages()
        );
        self.modes.staged_status = Some(staged.status_words());
        self.staged_queue.extend(batches);
        self.modes.show_lights(msg.clone(), ms_since(self.start));
        self.say(msg);
    }

    /// Menu action `demolish`: queues unified top-down (`z_max -> z_min`) slab-by-slab `Erase`
    /// ops across all built stages and any foundation (foundation last), triggering
    /// `find_unsupported` collapse/detach on any overhanging or player-built blocks left behind.
    pub(crate) fn demolish_structure(&mut self) {
        let Some(staged) = self.staged_structures.last_mut() else {
            return self.refuse("demolish: no placed structure".to_owned());
        };
        let batches = staged.demolish_ops(crate::structures::REVEAL_SLAB);
        if batches.is_empty() {
            let msg = format!("{}: nothing built to demolish", staged.name);
            return self.say(msg);
        }
        let slabs = batches.len();
        let msg = format!("demolishing {} ({slabs} slabs)", staged.name);
        self.modes.staged_status = Some(staged.status_words());
        self.staged_queue.clear();
        self.staged_queue.extend(batches);
        self.modes.show_lights(msg.clone(), ms_since(self.start));
        self.say(msg);
    }

    /// A refused placement's `words`: printed, in the menu's notice row, and in the banner's
    /// row over the view, so the window says why nothing was placed.
    fn refuse(&mut self, words: String) {
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
    }

    /// [`Run::say`] unless the notice already reads `words`.
    fn say_once(&mut self, words: String) {
        if self.notice.as_ref().is_none_or(|(l, _)| *l != words) {
            self.modes.show_lights(words.clone(), ms_since(self.start));
            self.say(words);
        }
    }

    /// Middle-Click (`MMB`) world eyedropper (ADR-0140): picks the aimed placed entity,
    /// rigid-body prop, stamped structure, voxel lamp, or analytic light onto the belt and
    /// arms placement on its slot. Returns the picked item when one was found.
    pub(crate) fn pick_eyedropper(&mut self) -> Option<belt::Item> {
        let (origin, dir) = self.camera_ray();
        let reach = (crate::run::keys::AIM_RANGE * svet_world::FIXED_ONE as f32) as i64;
        let world_hit = self.world.raycast(origin, dir, reach).ok().flatten();
        let max_t = world_hit.map_or(reach, |h| h.t);

        let w = &self.modes.walkers;
        let ghosts = [
            w.preview.as_ref().map(|p| p.id),
            w.frame.as_ref().map(|f| f.id),
            w.overlay.as_ref().map(|o| o.id),
        ];

        // 1. Closest placed entity along the ray before the world hit.
        let mut best_t = max_t as f32 / svet_world::FIXED_ONE as f32;
        let mut picked: Option<belt::Item> = None;
        if let Some(ehit) = w
            .set
            .raycast(origin, dir, max_t)
            .filter(|h| !ghosts.contains(&Some(h.entity)))
            && let Some(p) = w.placed.iter().find(|p| p.id == ehit.entity)
        {
            best_t = ehit.t as f32 / svet_world::FIXED_ONE as f32;
            picked = Some(belt::Item::Entity(p.entry));
        }

        // 2. Closest live rigid-body prop (`crate` / `boulder`) along the ray.
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        if let Some(net) = &self.net {
            let mut body_candidates: Vec<(u64, [f32; 3], f32)> = Vec::new();
            for vis in self.modes.walkers.bodies.entries.values() {
                let pos = vis
                    .pose
                    .root
                    .0
                    .map(|v| v as f32 / svet_world::FIXED_ONE as f32);
                let half = vis.model.parts().first().map_or(5.0, |p| {
                    let s = p.volume.size();
                    (s[0].max(s[1]).max(s[2]) as f32) * 0.5 + 0.5
                });
                body_candidates.push((vis.prefab_id, pos, half));
            }
            if body_candidates.is_empty() {
                let bw = net
                    .bodies
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for b in bw.bodies() {
                    let pos = b.pos.0.map(|v| v as f32 / svet_world::FIXED_ONE as f32);
                    body_candidates.push((b.prefab_id, pos, 5.5));
                }
            }
            if let Some(prop_prefabs) = net.prop_prefabs {
                for (prefab_id, center, half) in body_candidates {
                    if let Some(prop_idx) = prop_prefabs.iter().position(|&(_, id)| id == prefab_id)
                        && let Some(t) = ray_aabb_hit(eye, fwd, center, half, best_t)
                    {
                        best_t = t;
                        picked = Some(belt::Item::Prop(prop_idx));
                    }
                }
            }
        }

        // 3. Closest analytic point light near the ray before any entity/prop/world hit.
        for l in &self.modes.lights.lights {
            if let Some(t) = ray_aabb_hit(eye, fwd, l.light.pos, 3.0, best_t) {
                best_t = t;
                picked = Some(belt::Item::Light(crate::lights::LightPlaceKind::Analytic));
            }
        }

        // 4. Stamped structure or voxel lamp containing the aimed world voxel.
        if picked.is_none()
            && let Some(hit) = world_hit
        {
            let v = hit.voxel.0;
            for staged in self.staged_structures.iter().rev() {
                let s = staged.scene.size();
                let size = if staged.quarters % 2 == 1 {
                    [s[1], s[0], s[2]]
                } else {
                    s
                };
                let lo = [0, 1, 2].map(|k| staged.offset[k] + staged.scene.bounds.0[k]);
                let inside = (0..3).all(|k| v[k] >= lo[k] && v[k] < lo[k] + size[k] as i32);
                if inside
                    && let Some(j) = self
                        .modes
                        .structures
                        .entries
                        .iter()
                        .position(|e| e.name == staged.name)
                {
                    picked = Some(belt::Item::Structure(j));
                    break;
                }
            }
            if picked.is_none() {
                for (label, corner) in self.modes.stamped_structures.iter().rev() {
                    if label.starts_with("voxel lamp") {
                        let inside = (0..3).all(|k| v[k] >= corner[k] && v[k] < corner[k] + 3);
                        if inside {
                            picked =
                                Some(belt::Item::Light(crate::lights::LightPlaceKind::VoxelLamp));
                            break;
                        }
                    } else if let Some(j) = self
                        .modes
                        .structures
                        .entries
                        .iter()
                        .position(|e| e.name == *label)
                        && let Some(size) =
                            self.modes.structures.entries[j].size(self.modes.structure_scale, 0)
                    {
                        let inside =
                            (0..3).all(|k| v[k] >= corner[k] && v[k] < corner[k] + size[k] as i32);
                        if inside {
                            picked = Some(belt::Item::Structure(j));
                            break;
                        }
                    }
                }
            }
        }

        let Some(item) = picked else {
            self.say("eyedropper: nothing to pick");
            return None;
        };
        self.modes.light_place = None;
        self.fill_belt();
        let now = ms_since(self.start);
        let belt = &mut self.modes.walkers.belt;
        let slot = match belt.slot_of(item) {
            Some(s) => s,
            None => {
                let s = belt.selected;
                belt.assign(s, item);
                s
            }
        };
        belt.select(slot, now);
        self.belt_selected();
        let name = self.item_name(item);
        self.say(format!("picked {name} (slot {})", slot + 1));
        Some(item)
    }

    /// Placement mode's click: places the armed belt item (entity, structure, light, or prop)
    /// and keeps placement mode active for rapid repeated placement.
    pub(super) fn place_ghost(&mut self) {
        self.bump_state_gen();
        self.sync_ghost();
        if let Some(kind) = self.active_light_place() {
            return self.place_light_wall(kind);
        }
        if let Some(kind) = self.active_media_place() {
            return self.place_media_aimed(kind);
        }
        if let Some(prop_idx) = self.modes.walkers.belt.prop() {
            return self.drop_prop_kind(prop_idx);
        }
        if let Some(j) = self.modes.walkers.belt.structure() {
            return self.place_structure(j);
        }
        let w = &mut self.modes.walkers;
        let Some(i) = w.belt.entry() else {
            let words = format!("slot {} empty", w.belt.selected + 1);
            return self.say(words);
        };
        let words = match w.pick_at(i) {
            Pick::Refused(why) => why,
            _ if w.placed.len() >= svet_render::entities::MAX_ENTITIES => full_words(),
            _ => match w.place_preview() {
                Some(_) => {
                    w.newest.push(true);
                    let p = w.placed.last().expect("just placed");
                    let e = w.library.entries.get(p.entry);
                    let name = e.map_or("", |e| e.name.as_str());
                    let clip = e
                        .and_then(|e| e.viewer())
                        .and_then(|v| p.play.clip_name(v.loaded.as_ref()?));
                    let n = w.placed.len();
                    match clip {
                        Some(c) => format!("placed {name} #{n} ({c})"),
                        None => format!("placed {name} #{n}"),
                    }
                }
                None => "nothing placed".to_owned(),
            },
        };
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
        self.sync_ghost();
    }
}

/// Ray-vs-axis-aligned cube test centered at `center` with half-extent `half` within `[0, max_t]`.
fn ray_aabb_hit(
    origin: [f32; 3],
    dir: [f32; 3],
    center: [f32; 3],
    half: f32,
    max_t: f32,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = max_t;
    for k in 0..3 {
        let lo = center[k] - half;
        let hi = center[k] + half;
        if dir[k].abs() < 1e-6 {
            if origin[k] < lo || origin[k] > hi {
                return None;
            }
        } else {
            let inv = 1.0 / dir[k];
            let mut t0 = (lo - origin[k]) * inv;
            let mut t1 = (hi - origin[k]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    (tmax >= 0.0 && tmin <= max_t).then_some(tmin)
}
