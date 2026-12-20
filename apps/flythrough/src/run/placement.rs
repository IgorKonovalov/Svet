//! Belt selection, entity ghost preview and structure placement for [`Run`].

use crate::app::ms_since;
use crate::entities::Pick;
use crate::entities::belt;
use crate::entities::mover::Stance;
use crate::entities::picker::full_words;
use crate::run::Run;

impl Run {
    /// Fills the belt from the entities in the belt's order (`belt::entity_order`: the walker
    /// first) and then the structures', once (`belt::Belt::fill`).
    pub(crate) fn fill_belt(&mut self) {
        if self.modes.walkers.belt.filled() {
            return;
        }
        let structures = self.modes.structures.order();
        let w = &mut self.modes.walkers;
        let order = belt::entity_order(&w.library);
        w.belt.fill(&order, &structures);
    }

    /// An item's name: an entity's or a structure's.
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
        }
    }

    /// After the belt's selection changed: the library's selection follows the slot's entity,
    /// and the ghost stands anew.
    pub(super) fn belt_selected(&mut self) {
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

    /// Ends placement mode: the ghost removed, the turn reset; says `words`.
    pub(crate) fn end_placement(&mut self, words: &str) {
        self.bump_state_gen();
        self.modes.walkers.belt.end();
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        self.say(words);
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
        if self.menu.is_open() && w.belt.on {
            w.belt.end();
        }
        if let Some(j) = w.belt.structure().filter(|_| w.belt.on) {
            w.clear_preview();
            return self.sync_frame(j);
        }
        w.clear_frame();
        let Some(i) = w.belt.entry().filter(|_| w.belt.on) else {
            return w.clear_preview();
        };
        let entry = match w.pick_at(i) {
            Pick::Rig(i) => i,
            Pick::Refused(why) => {
                w.clear_preview();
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
            self.say_once(words);
        }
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
        let lo = scene.bounds.0;
        let offset = [0, 1, 2].map(|k| corner[k] - lo[k]);
        let v = crate::structures::ops(&scene, offset, q, self.modes.clear_box);
        let Some(net) = self.net.as_mut() else {
            return self.refuse("structure: no server in this run".to_owned());
        };
        // A prefab named twice registers once; a collision (a 64-bit accident) would stamp
        // another prefab's voxels, so it refuses the placement before any op goes in.
        let collision = v.prefabs.iter().find_map(|p| {
            net.server
                .register_prefab(p.clone())
                .and_then(|_| net.client.register_prefab(p.clone()))
                .err()
        });
        if let Some(e) = collision {
            return self.refuse(format!("{name}: {e}"));
        }
        let seqs = v
            .ops
            .iter()
            .map(|op| net.server.submit(op.clone()))
            .collect();
        let mut words = format!("placed {name} ");
        crate::structures::words::meters(size, &mut words);
        self.modes.stamped_structures.push((name, corner));
        self.structure_placed = Some(crate::run::PlacedNotice { words, seqs });
        self.sync_ghost();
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

    /// Placement mode's click: the ghost placed where it stands under its own id, on its clip
    /// and turn, and the notice names it (`placed spider #3 (rear)`); the mode stays and a new
    /// ghost stands at the aim.
    pub(super) fn place_ghost(&mut self) {
        self.bump_state_gen();
        self.sync_ghost();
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
