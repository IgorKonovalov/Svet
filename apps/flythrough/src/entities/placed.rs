//! The placed entities: the set the frame draws, each placement's model and playback, the
//! walkers' eye lights, and the HUD row and banner words they give.

use std::fmt::Write as _;
use std::sync::Arc;

use svet_entity::{EntityId, EntitySet, Model, Pose, Q14_ONE, Quat};

use crate::viewer::{Loaded, Play, Viewer, placed};
use svet_render::{
    ModelHandle,
    entities::{MAX_ENTITIES, MAX_ENTITY_PARTS},
};
use svet_world::MaterialTable;

use super::library::{Library, WALKER_NAME};
use super::mover::{Mover, Stance};

/// A walker's eye light: warm, intensity 150, casting shadows, not bouncing.
pub const EYE_LIGHT_COLOR: [f32; 3] = [1.0, 0.7, 0.4];
pub const EYE_LIGHT_INTENSITY: f32 = 150.0;
/// Where the eye light sits in the head's space, in 1/256 model voxel: between the eyes'
/// centres in x and z, one model voxel in front of the face (a light inside the head would be
/// shadowed by it).
pub const EYE_LIGHT_AT: [i32; 3] = [3 * 256, -256, 896];
/// The ring `--entities` places entities on: 3 m around the spawn.
pub const RING_RADIUS: f32 = 30.0;
/// How far down from the ring's points an entity looks for the floor, in voxels.
pub(crate) const FLOOR_SEARCH: i64 = 200;

/// A turn of `angle` radians about axis `axis` (0 x, 1 y, 2 z) in Q14.
pub fn turn(axis: usize, angle: f32) -> Quat {
    let (s, c) = (0.5 * angle).sin_cos();
    let mut q = [(c * Q14_ONE as f32).round() as i16, 0, 0, 0];
    q[1 + axis] = (s * Q14_ONE as f32).round() as i16;
    Quat(q)
}

/// The yaw that turns a model at `at` to face `eye` (its front is -y at yaw 0).
pub fn facing(at: [f32; 3], eye: [f32; 3]) -> f32 {
    let (dx, dy) = (eye[0] - at[0], eye[1] - at[1]);
    // -y turned by yaw about z is (sin yaw, -cos yaw).
    dx.atan2(-dy)
}

/// How far the ghost's shaded colour mixes toward the ghost colour (ADR-0074).
pub const GHOST_TINT: f32 = 0.35;

/// One placed entity: its id, where it stands and which way it faces when placed, its library
/// entry, its own playback of that entry's clips, and its mover when the entry's rig has a
/// body (its pose then follows the mover's state; `feet` and `yaw` stay the placement's
/// record).
#[derive(Clone, Debug)]
pub struct Placed {
    pub id: EntityId,
    pub feet: [f32; 3],
    pub yaw: f32,
    pub entry: usize,
    pub play: Play,
    pub mover: Option<Mover>,
    /// Active model variant index (`0` = base, ADR-0068).
    pub variant: u8,
}

impl PartialEq for Placed {
    fn eq(&self, o: &Self) -> bool {
        (self.id, self.feet, self.yaw, self.entry, self.variant)
            == (o.id, o.feet, o.yaw, o.entry, o.variant)
            && (self.play.clip, self.play.paused, self.play.ticks)
                == (o.play.clip, o.play.paused, o.play.ticks)
            && self.mover == o.mover
    }
}

/// A structure's ghost: its coarse copy inside the frame of its box
/// (`crate::structures::ghost_model`) as one entity at the box's minimum corner, the
/// structure, scale and quarter turns it was made for and whether it holds its body, and its
/// handle in the pool once uploaded.
#[derive(Clone, Debug)]
pub struct FrameGhost {
    pub id: EntityId,
    pub key: (usize, u32, u8, bool),
    pub model: Arc<Model>,
    pub handle: Option<ModelHandle>,
    pub corner: [i32; 3],
}

/// Key identifying the geometry cached in [`OverlayGhost`] (Plan 0170 Phase 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKey {
    /// Translucent wireframe bounding box around an entity placement ghost.
    EntityWire([u32; 3]),
    /// Glowing lamp core + 5x5x5 wireframe bounding box for wall light placement.
    LightWall(u16),
    /// Semi-transparent red voxel sphere silhouette for carving.
    CarveSphere(i32),
}

/// Secondary translucent 3D preview ghost (entity wireframe box, light wall preview, or red carve
/// silhouette) kept independently of [`Walkers::set`], [`Walkers::preview`] and [`Walkers::frame`]
/// so overlays never pollute entity ray-picking.
#[derive(Clone, Debug)]
pub struct OverlayGhost {
    pub id: EntityId,
    pub key: OverlayKey,
    pub model: Arc<Model>,
    pub pose: Pose,
    pub handle: Option<ModelHandle>,
    pub corner: [i32; 3],
    pub rgba: [f32; 4],
}

/// What a placement takes: a library entry's rig, or why the selected entry cannot be placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Rig(usize),
    Refused(String),
}

/// The testbed's entities: the set the frame draws, the placements in order, the library
/// they are placed from, the entity under the crosshair, and the counts the frame drew last.
/// Two are equal when they place the same entities alike (the set follows from the
/// placements).
#[derive(Clone, Debug, Default)]
pub struct Walkers {
    pub set: EntitySet,
    pub placed: Vec<Placed>,
    /// `--entities N`'s ring, placed on the first frame that has the world.
    pub ring: u32,
    /// What `4` removes, newest last: `true` an entity, `false` a light.
    pub newest: Vec<bool>,
    pub drawn: usize,
    pub parts: usize,
    pub over: usize,
    /// The entity pool's bytes in use and its size, as the last [`super::sync_models`] read
    /// them; 0 and 0 before.
    pub pool_used: u64,
    pub pool_total: u64,
    /// Whether placed walker rigs carry their eye lights (on by default).
    pub eye_lights_off: bool,
    /// Whether the wander is on (off by default): every body wanders.
    pub walking: bool,
    /// The movers' tick ([`super::tick`]).
    pub ticker: super::tick::Ticker,
    /// The run's seed and the placements made so far: each mover's wander stream.
    pub seed: u64,
    placements: u64,
    /// The entities library; an empty library refuses placements with a diagnostic notice.
    pub library: Library,
    /// Each entry's still icon, made off the frame thread (`super::icon`).
    pub icons: super::icon::Icons,
    /// The placed entity under the crosshair, as the frame last read it: the clip keys act on
    /// it, else on the newest.
    pub aimed: Option<EntityId>,
    /// The ghost: placement mode's selected entry standing at the aim, in the set and drawn
    /// as any placement but not one of [`Walkers::placed`] (`super::picker`).
    pub preview: Option<Placed>,
    /// The belt's slots and placement mode (`super::belt`).
    pub belt: super::belt::Belt,
    /// A structure's ghost in placement mode: its coarse copy in its box's frame
    /// (`super::picker`).
    pub frame: Option<FrameGhost>,
    /// The handles of frames replaced since the last sync, which it frees.
    pub(crate) frame_stale: Vec<ModelHandle>,
    /// Secondary translucent preview overlay (entity wireframe box, light wall preview, or red
    /// carve silhouette; Plan 0170 Phase 2).
    pub overlay: Option<OverlayGhost>,
    /// The handles of overlay ghosts replaced since the last sync, which it frees.
    pub(crate) overlay_stale: Vec<ModelHandle>,
    /// The frame's drawn parts, kept across frames ([`Walkers::refresh_displays`]): the first
    /// `shown` are this frame's, the rest storage kept for later frames.
    displays: Vec<(EntityId, ModelHandle, svet_render::DisplayPose)>,
    shown: usize,
    /// The ghost's mark colour, the frame's first mark colour as the last
    /// [`super::feed`] read it; `None` before, [`svet_render::entities::MARK_COLORS`]' first.
    pub ghost_color: Option<[f32; 3]>,
    /// The marks [`Walkers::refresh_displays`] last refreshed: the ghost's, when there is
    /// one, kept across frames.
    marks: Vec<(EntityId, svet_render::Mark)>,
    /// Semi-transparent ghost styles (`[r, g, b, alpha]`) refreshed alongside `marks` and fed
    /// to `EntityMirror::set_ghosts` (Plan 0170 Phase 2).
    ghosts: Vec<(EntityId, [f32; 4])>,
    /// Non-base variant indices refreshed alongside `marks` and fed to
    /// `EntityMirror::set_variants` (ADR-0068).
    variant_buf: Vec<(EntityId, u8)>,
    /// A rig instance's two poses placed, reused instance to instance.
    rig_scratch: Option<(Pose, Pose)>,
    /// Rigid-body prop and detached-debris GPU visual cache (`svet-physics`, ADR-0127).
    pub bodies: super::bodies::BodyVisuals,
}

impl PartialEq for Walkers {
    fn eq(&self, o: &Self) -> bool {
        (self.placed == o.placed)
            && (self.ring, &self.newest) == (o.ring, &o.newest)
            && (self.drawn, self.parts, self.over) == (o.drawn, o.parts, o.over)
            && (self.pool_used, self.pool_total) == (o.pool_used, o.pool_total)
            && self.eye_lights_off == o.eye_lights_off
            && self.walking == o.walking
            && (self.library.selected, self.aimed) == (o.library.selected, o.aimed)
            && self.belt == o.belt
    }
}

impl Walkers {
    /// No entity yet; `ring` placed on the ring once the world is there.
    pub fn with_ring(ring: u32) -> Self {
        Self {
            ring,
            ..Self::default()
        }
    }

    /// No entity yet; `ring` placed on the ring once the world is there, wandering from the
    /// first frame when `walking` (`--entities-walk`).
    pub fn with_ring_walking(ring: u32, walking: bool) -> Self {
        Self {
            walking,
            ..Self::with_ring(ring)
        }
    }

    /// These entities wandering on `seed`'s streams.
    pub fn with_seed(self, seed: u64) -> Self {
        Self { seed, ..self }
    }

    /// These entities placed from `library`.
    pub fn with_library(self, library: Library) -> Self {
        Self { library, ..self }
    }

    /// These entities with `--model`'s viewer as the library's one entry, selected.
    pub fn with_viewer(self, viewer: Option<Viewer>) -> Self {
        match viewer {
            Some(v) => self.with_library(Library::default().with_model(v)),
            None => self,
        }
    }

    /// `--model`'s viewer, when there is one.
    pub fn viewer(&self) -> Option<&Viewer> {
        self.library.flagged()
    }

    pub fn viewer_mut(&mut self) -> Option<&mut Viewer> {
        self.library.flagged_mut()
    }

    /// What a placement of the selected entry takes, or a diagnostic refusal when the library
    /// has no usable entry.
    pub fn pick(&self) -> Pick {
        self.pick_at(self.library.selected)
    }

    /// What a placement of library entry `i` takes, or a diagnostic refusal past the entries.
    pub fn pick_at(&self, i: usize) -> Pick {
        let Some(e) = self.library.entries.get(i) else {
            let why = self.library.notes.first().cloned().unwrap_or_else(|| {
                "entities library has no entries; pass --library-dir or --model".to_owned()
            });
            return Pick::Refused(why);
        };
        if let Some(err) = e.error() {
            return Pick::Refused(format!("{}: {err}", e.name));
        }
        Pick::Rig(i)
    }

    /// Places the selected entry with its feet at `feet`, facing `eye`; whether it placed.
    pub fn place(&mut self, table: &MaterialTable, feet: [f32; 3], eye: [f32; 3]) -> bool {
        self.place_selected(table, feet, eye).is_ok()
    }

    /// [`Walkers::place`] giving the new entity's id, or why nothing was placed. The library's
    /// rigs not built yet are built against `table` first.
    pub fn place_selected(
        &mut self,
        table: &MaterialTable,
        feet: [f32; 3],
        eye: [f32; 3],
    ) -> Result<EntityId, String> {
        for e in self.library.build(table) {
            println!("{e}");
        }
        let entry = match self.pick() {
            Pick::Rig(i) => i,
            Pick::Refused(why) => return Err(why),
        };
        self.place_entry(table, entry, feet, facing(feet, eye))
    }

    /// Places `entry` standing on the floor at `feet`, turned `yaw` ([`Walkers::place_at`]).
    pub fn place_entry(
        &mut self,
        table: &MaterialTable,
        entry: usize,
        feet: [f32; 3],
        yaw: f32,
    ) -> Result<EntityId, String> {
        self.place_at(table, entry, Stance::floor(feet, yaw))
    }

    /// Places library entry `entry` at `stance`: its rig at its entry's selected clip's tick
    /// 0, on a playback of its own, with a mover standing there when the rig has a body
    /// ([`Mover::new`]), else stood at the point turned the yaw.
    pub fn place_at(
        &mut self,
        _table: &MaterialTable,
        entry: usize,
        stance: Stance,
    ) -> Result<EntityId, String> {
        let (feet, yaw) = (stance.point, stance.yaw);
        let index = self.placements;
        let e = self.library.entries.get(entry).ok_or("no such entry")?;
        let v = e.viewer().ok_or_else(|| format!("{}: not a rig", e.name))?;
        let Some(l) = &v.loaded else {
            return Err(format!("model {}: not built", e.name));
        };
        let play = Play::start(l, v.play.clip);
        let now = play.poses(l).0;
        let (model, pose, mover) = match v.body {
            Some(body) => {
                let (up, fwd) = (stance.up, stance.forward);
                let m = Mover::new(body, feet, up, fwd, (self.seed, index), now);
                (l.model.clone(), m.now.clone(), Some(m))
            }
            None => (l.model.clone(), placed(&now, feet, yaw), None),
        };
        let id = self.set.insert(model, pose).map_err(|e| e.to_string())?;
        self.placements += 1;
        self.placed.push(Placed {
            id,
            feet,
            yaw,
            entry,
            play,
            mover,
            variant: 0,
        });
        Ok(id)
    }

    /// Each rig's first build and its reload once a second (`now` in seconds;
    /// [`crate::viewer::Viewer::poll`]): on a new model every placed instance of that entry,
    /// and of no other, takes it under its own id ([`svet_entity::EntitySet::replace`]), its
    /// clip kept by name. The banner's words when anything was tried: `--model`'s as its
    /// viewer gives them, another entry's after its name.
    pub fn poll_viewer(&mut self, now: f64, table: &MaterialTable) -> Option<String> {
        let mut words = None;
        let mut changed = Vec::new();
        for (i, e) in self.library.entries.iter_mut().enumerate() {
            let (name, flagged) = (&e.name, e.flagged);
            let Ok(crate::entities::library::Source::Rig(v)) = &mut e.source else {
                continue;
            };
            let w = v.build_pending(table).or_else(|| v.poll(now, table));
            if let Some(w) = w {
                let w = if flagged { w } else { format!("{name}: {w}") };
                if words.is_some() {
                    println!("{w}");
                } else {
                    words = Some(w);
                }
            }
            // Only a reload replaces a model: nothing is cloned on the frames between.
            if let Some(old) = v.take_replaced() {
                changed.push((i, old));
            }
        }
        // A failed first build moves the selection off the entry.
        self.library.build(table);
        for (i, old) in changed {
            let Some(l) = self.library.entries[i]
                .viewer()
                .and_then(|v| v.loaded.as_ref())
            else {
                continue;
            };
            for p in
                (self.placed.iter_mut().chain(self.preview.iter_mut())).filter(|p| p.entry == i)
            {
                let name = p.play.clip_name(&old).map(str::to_owned);
                p.play.rebind(name.as_deref(), l);
                let parts = p.play.poses(l).0;
                let pose = match &mut p.mover {
                    Some(m) => {
                        m.rebase(parts);
                        m.now.clone()
                    }
                    None => placed(&parts, p.feet, p.yaw),
                };
                // The pose is the new model's, so it fits; the entity keeps its id, and with
                // it the mirror's slots and the pixels' history.
                let prev_variant = old.variant_name(p.variant).to_owned();
                p.variant = l.variant_index(&prev_variant).unwrap_or(0);
                let _ = self.set.replace(p.id, l.model.clone(), pose);
                let _ = self.set.set_variant(p.id, p.variant);
            }
        }
        words
    }

    /// Removes the newest placed entity.
    pub fn remove_newest(&mut self) {
        if let Some(p) = self.placed.pop() {
            self.set.remove(p.id);
        }
    }

    /// Removes placement `i`; its id, when there was one.
    pub fn remove_at(&mut self, i: usize) -> Option<EntityId> {
        if i >= self.placed.len() {
            return None;
        }
        let p = self.placed.remove(i);
        self.set.remove(p.id);
        Some(p.id)
    }

    /// The placements and then the preview, when there is one.
    pub fn all(&self) -> impl Iterator<Item = &Placed> {
        self.placed.iter().chain(self.preview.iter())
    }

    /// The uploaded handle placement `p` is drawn under.
    fn handle_of(&self, p: &Placed) -> Option<ModelHandle> {
        self.library.entries.get(p.entry)?.viewer()?.handle
    }

    /// The frame's list: every placed entity under its model's uploaded handle, those whose
    /// model is not uploaded left out.
    pub fn list(&self) -> Vec<(EntityId, ModelHandle)> {
        self.all()
            .filter_map(|p| Some((p.id, self.handle_of(p)?)))
            .collect()
    }

    /// Refreshes each listed entity's drawn parts ([`Walkers::displays`]): a body between its
    /// mover's last two ticks at the tick's fraction ([`super::tick::Ticker::alpha`]), any
    /// other rig instance between its own clip's two ticks around now
    /// ([`svet_render::DisplayPose::between_into`]). The list and each entry's storage are
    /// kept across frames.
    pub fn refresh_displays(&mut self) {
        let mut n = 0;
        let alpha = self.ticker.alpha();
        let total = self.placed.len() + usize::from(self.preview.is_some());
        for k in 0..total {
            let p = self
                .placed
                .get(k)
                .or(self.preview.as_ref())
                .expect("k < total");
            let Some((model, _pose)) = self.set.get(p.id) else {
                continue;
            };
            let Some(handle) = self.handle_of(p) else {
                continue;
            };
            if n == self.displays.len() {
                self.displays
                    .push((p.id, handle, svet_render::DisplayPose::default()));
            }
            let slot = &mut self.displays[n];
            (slot.0, slot.1) = (p.id, handle);
            let fits = match &p.mover {
                Some(m) => slot.2.between_into(model, &m.prev, &m.now, alpha),
                None => {
                    let Some(l) = self.library.entries[p.entry]
                        .viewer()
                        .and_then(|v| v.loaded.as_ref())
                    else {
                        continue;
                    };
                    let (a, b, alpha) = p.play.poses(l);
                    let (sa, sb) = self
                        .rig_scratch
                        .get_or_insert_with(|| (a.clone(), b.clone()));
                    crate::viewer::place_into(sa, &a, p.feet, p.yaw);
                    crate::viewer::place_into(sb, &b, p.feet, p.yaw);
                    slot.2.between_into(model, sa, sb, alpha)
                }
            };
            n += usize::from(fits);
        }
        if let Some(f) = &self.frame
            && let (Some(h), Some((model, pose))) = (f.handle, self.set.get(f.id))
        {
            if n == self.displays.len() {
                self.displays
                    .push((f.id, h, svet_render::DisplayPose::default()));
            }
            let slot = &mut self.displays[n];
            (slot.0, slot.1) = (f.id, h);
            n += usize::from(slot.2.of_into(model, pose));
        }
        if let Some(ov) = &self.overlay
            && let Some(h) = ov.handle
        {
            if n == self.displays.len() {
                self.displays
                    .push((ov.id, h, svet_render::DisplayPose::default()));
            }
            let slot = &mut self.displays[n];
            (slot.0, slot.1) = (ov.id, h);
            n += usize::from(slot.2.of_into(&ov.model, &ov.pose));
        }
        for b in self.bodies.entries.values() {
            let Some(h) = b.handle else { continue };
            if n == self.displays.len() {
                self.displays
                    .push((b.entity_id, h, svet_render::DisplayPose::default()));
            }
            let slot = &mut self.displays[n];
            (slot.0, slot.1) = (b.entity_id, h);
            n += usize::from(slot.2.of_into(&b.model, &b.pose));
        }
        self.shown = n;
        self.marks.clear();
        self.ghosts.clear();
        self.variant_buf.clear();
        for p in self.placed.iter().chain(self.preview.iter()) {
            if p.variant != 0 {
                self.variant_buf.push((p.id, p.variant));
            }
        }
        let color = self
            .ghost_color
            .unwrap_or(svet_render::entities::MARK_COLORS[0]);
        let ghosts = self.preview.as_ref().map(|p| p.id);
        for id in ghosts.into_iter().chain(self.frame.as_ref().map(|f| f.id)) {
            self.marks.push((
                id,
                svet_render::Mark {
                    color,
                    outline: true,
                    tint: GHOST_TINT,
                },
            ));
            self.ghosts.push((id, [color[0], color[1], color[2], 0.48]));
        }
        if let Some(ov) = &self.overlay {
            self.ghosts.push((ov.id, ov.rgba));
        }
    }

    /// The marks [`Walkers::refresh_displays`] last refreshed: the ghost's, outlined and
    /// tinted ([`GHOST_TINT`]) in the ghost colour, or none.
    pub fn marks(&self) -> &[(EntityId, svet_render::Mark)] {
        &self.marks
    }

    /// Semi-transparent ghost styles (`[r, g, b, alpha]`) refreshed by
    /// [`Walkers::refresh_displays`] for `EntityMirror::set_ghosts` (Plan 0170 Phase 2).
    pub fn ghosts(&self) -> &[(EntityId, [f32; 4])] {
        &self.ghosts
    }

    /// Non-base active variant indices refreshed by [`Walkers::refresh_displays`] for
    /// `EntityMirror::set_variants` (ADR-0068).
    pub fn variants(&self) -> &[(EntityId, u8)] {
        &self.variant_buf
    }

    /// Registers a static runtime prop model (e.g. an imported `.vox` placed in Entity Prop mode,
    /// Plan 0170 Phase 2) as an entity library entry and places one ray-pickable instance at
    /// `corner`. Returns the spawned [`EntityId`].
    pub fn place_prop(
        &mut self,
        name: String,
        model: Arc<Model>,
        corner: [i32; 3],
    ) -> Result<EntityId, String> {
        if self.placed.len() >= MAX_ENTITIES {
            return Err(super::picker::full_words());
        }
        let entry = self.library.entries.len();
        self.library.entries.push(super::library::Entry {
            name: name.clone(),
            source: Ok(super::library::Source::Rig(Box::new(Viewer::from_model(
                name,
                model.clone(),
            )))),
            flagged: false,
        });
        let root = svet_world::Fixed3(corner.map(|v| i64::from(v) * 256));
        let pose = Pose {
            root,
            ..Pose::rest(&model)
        };
        let id = self.set.insert(model, pose).map_err(|e| e.to_string())?;
        self.placed.push(Placed {
            id,
            feet: corner.map(|v| v as f32),
            yaw: 0.0,
            entry,
            play: Play::default(),
            mover: None,
            variant: 0,
        });
        self.newest.push(true);
        Ok(id)
    }

    /// The drawn parts [`Walkers::refresh_displays`] last refreshed, in placement order.
    pub fn displays(&self) -> &[(EntityId, ModelHandle, svet_render::DisplayPose)] {
        &self.displays[..self.shown]
    }

    /// Each placed walker rig's eye light, in placement order, while they are on: the frame
    /// takes those that fit the list's free slots.
    pub fn eye_lights(&self) -> Vec<svet_render::Light> {
        if self.eye_lights_off {
            return Vec::new();
        }
        self.placed
            .iter()
            .filter(|p| {
                self.library
                    .entries
                    .get(p.entry)
                    .is_some_and(|e| e.name == WALKER_NAME)
            })
            .filter_map(|p| {
                let (model, pose) = self.set.get(p.id)?;
                let at = pose.part_point(model, 1, EYE_LIGHT_AT)?;
                let mut l =
                    svet_render::Light::point(at.0.map(|v| v as f32 / 256.0), EYE_LIGHT_INTENSITY);
                l.color = EYE_LIGHT_COLOR;
                l.flags = svet_render::Light::ON | svet_render::Light::SHADOWS;
                Some(l)
            })
            .collect()
    }

    /// The menu's `eye lights`: flips them; the banner's words.
    pub fn toggle_eye_lights(&mut self) -> &'static str {
        self.eye_lights_off = !self.eye_lights_off;
        if self.eye_lights_off {
            "eye lights off"
        } else {
            "eye lights on"
        }
    }

    /// The menu's `wander`: the wander on or off; the banner's words.
    pub fn toggle_walk(&mut self) -> &'static str {
        self.walking = !self.walking;
        if self.walking {
            "wander on"
        } else {
            "wander off"
        }
    }

    /// Advances by `dt` seconds: each rig's own clip (the viewer's row and the next
    /// placement's) and every rig instance's, posing it at its clip's tick now (a body's
    /// pose is its mover's, set at the movers' tick, [`Walkers::tick_movers`]; the ghost's
    /// mover never ticks and holds its state on this clip).
    pub fn step(&mut self, dt: f32) {
        for e in &mut self.library.entries {
            if let Some(v) = e.viewer_mut() {
                v.advance(dt);
            }
        }
        let ghost_at = self.placed.len();
        let all = self.placed.iter_mut().chain(self.preview.iter_mut());
        for (k, p) in all.enumerate() {
            let Some(l) = self
                .library
                .entries
                .get(p.entry)
                .and_then(|e| e.viewer())
                .and_then(|v| v.loaded.as_ref())
            else {
                continue;
            };
            p.play.advance(dt, l.rate);
            if p.mover.is_some() && k != ghost_at {
                continue;
            }
            let now = p.play.poses(l).0;
            let pose = match &mut p.mover {
                None => placed(&now, p.feet, p.yaw),
                Some(m) => {
                    m.hold(now);
                    m.now.clone()
                }
            };
            let _ = self.set.set_pose(p.id, pose);
        }
    }

    /// The placement the clip keys act on: the aimed entity's, else the newest.
    pub fn target(&self) -> Option<usize> {
        self.aimed
            .and_then(|id| self.placed.iter().position(|p| p.id == id))
            .or_else(|| self.placed.len().checked_sub(1))
    }

    /// The target's entry name and built rig, when it is a rig's instance.
    fn target_rig(&self) -> Option<(usize, &str, &Loaded)> {
        let k = self.target()?;
        let e = self.library.entries.get(self.placed[k].entry)?;
        Some((k, e.name.as_str(), e.viewer()?.loaded.as_ref()?))
    }

    /// `step` clips on from the target's playing clip, faded into ([`Play::cycle`]): the
    /// banner's words.
    pub fn cycle_clip(&mut self, step: i32) -> String {
        let Some((k, name, l)) = self.target_rig() else {
            return "no clip: no rig placed".to_owned();
        };
        let (name, l) = (name.to_owned(), l.clone());
        let p = &mut self.placed[k];
        if p.play.cycle(&l, step) {
            format!(
                "{name} #{} clip {}",
                k + 1,
                p.play.clip_name(&l).unwrap_or("")
            )
        } else {
            format!("{name}: no clip")
        }
    }

    /// Selects the clip named `clip_name` on the active ghost, aimed entity, or newest placed
    /// entity (Plan 0170 Phase 3 / 0169 UX tweak).
    pub fn select_clip(&mut self, clip_name: &str) -> Result<String, String> {
        if let Some(entry_idx) = self.preview.as_ref().map(|p| p.entry) {
            let loaded = self
                .library
                .entries
                .get(entry_idx)
                .and_then(|e| e.viewer()?.loaded.clone())
                .ok_or_else(|| "no clip: rig not loaded".to_owned())?;
            let idx = loaded
                .clips
                .iter()
                .position(|(n, _)| n == clip_name)
                .ok_or_else(|| format!("no clip \"{clip_name}\""))?;
            let p = self.preview.as_mut().expect("checked");
            p.play.select(&loaded, idx);
            if let Some(v) = self
                .library
                .entries
                .get_mut(entry_idx)
                .and_then(|e| e.viewer_mut())
            {
                v.play.select(&loaded, idx);
            }
            return Ok(clip_name.to_owned());
        }
        let Some((k, _, loaded)) = self.target_rig() else {
            return Err("no clip: no rig placed".to_owned());
        };
        let loaded = loaded.clone();
        let idx = loaded
            .clips
            .iter()
            .position(|(n, _)| n == clip_name)
            .ok_or_else(|| format!("no clip \"{clip_name}\""))?;
        self.placed[k].play.select(&loaded, idx);
        Ok(clip_name.to_owned())
    }

    /// Active entity's current variant name (preview, aimed, or newest placed).
    pub fn active_variant_name(&self) -> Option<&str> {
        let p = self
            .preview
            .as_ref()
            .or_else(|| self.target().and_then(|k| self.placed.get(k)))?;
        let loaded = self
            .library
            .entries
            .get(p.entry)?
            .viewer()?
            .loaded
            .as_ref()?;
        Some(loaded.variant_name(p.variant))
    }

    /// Available variant choices (`["base", ...]`) for the active entity (empty if none or only
    /// base).
    pub fn active_variant_choices(&self) -> Vec<String> {
        let Some(p) = self
            .preview
            .as_ref()
            .or_else(|| self.target().and_then(|k| self.placed.get(k)))
        else {
            return Vec::new();
        };
        self.library
            .entries
            .get(p.entry)
            .and_then(|e| e.viewer()?.loaded.as_ref())
            .map(Loaded::variant_choices)
            .unwrap_or_default()
    }

    /// Mutable active entity (`preview`, aimed, or newest placed) with its display label and
    /// loaded rig.
    fn active_variant_target(&mut self) -> Option<(&mut Placed, String, Arc<Loaded>)> {
        let (is_preview, target_idx) = if self.preview.is_some() {
            (true, 0)
        } else {
            (false, self.target()?)
        };
        let entry = if is_preview {
            self.preview.as_ref()?.entry
        } else {
            self.placed[target_idx].entry
        };
        let e = self.library.entries.get(entry)?;
        let loaded = Arc::new(e.viewer()?.loaded.clone()?);
        let label = if is_preview {
            format!("{} ghost", e.name)
        } else {
            format!("{} #{}", e.name, target_idx + 1)
        };
        let p = if is_preview {
            self.preview.as_mut()?
        } else {
            &mut self.placed[target_idx]
        };
        Some((p, label, loaded))
    }

    /// Cycles the active entity's variant by `step` (preview, aimed, or newest placed): returns
    /// banner words.
    pub fn cycle_variant(&mut self, step: i32) -> String {
        let Some((p, label, loaded)) = self.active_variant_target() else {
            return "no variant: no rig placed".to_owned();
        };
        let count = loaded.model.variant_count();
        if count <= 1 {
            return format!("{label}: no variants");
        }
        let next = (i32::from(p.variant) + step).rem_euclid(count as i32) as u8;
        p.variant = next;
        let id = p.id;
        let vname = loaded.variant_name(next).to_owned();
        let _ = self.set.set_variant(id, next);
        format!("{label} variant {vname}")
    }

    /// Selects the named variant on the active entity (preview, aimed, or newest placed).
    pub fn select_variant(&mut self, variant_name: &str) -> Result<String, String> {
        let Some((p, _, loaded)) = self.active_variant_target() else {
            return Err("no variant: no rig placed".to_owned());
        };
        let idx = loaded.variant_index(variant_name).ok_or_else(|| {
            format!(
                "no variant \"{variant_name}\"; available: {}",
                loaded.variant_choices().join(", ")
            )
        })?;
        p.variant = idx;
        let id = p.id;
        let _ = self.set.set_variant(id, idx);
        Ok(variant_name.to_owned())
    }

    /// Pauses or plays the target's clip: the banner's words.
    pub fn toggle_pause(&mut self) -> String {
        let Some((k, name, _)) = self.target_rig() else {
            return "no clip: no rig placed".to_owned();
        };
        let name = name.to_owned();
        format!("{name} #{} {}", k + 1, self.placed[k].play.toggle_pause())
    }

    /// The HUD's target row, `<entry> #<n> <clip> <tick>/<length>` (then ` paused`), for the
    /// aimed (else the newest) placement when it is a rig's instance; nothing otherwise.
    pub fn write_target(&self, out: &mut String) -> bool {
        let Some((k, name, l)) = self.target_rig() else {
            return false;
        };
        let p = &self.placed[k];
        let _ = write!(out, "{name} #{}", k + 1);
        match (p.play.clip_name(l), p.play.clip_tick(l)) {
            (Some(c), Some((t, len))) => {
                let _ = write!(out, " {c} {t}/{len}");
            }
            _ => out.push_str(" no clip"),
        }
        if p.play.paused {
            out.push_str(" paused");
        }
        if p.variant != 0 {
            let _ = write!(out, " variant {}", l.variant_name(p.variant));
        }
        true
    }

    /// The HUD row, `entities <n>/64 parts <m>/512 over <k>`, then, once the pool is read,
    /// ` pool <used>/<total> KB` (rounded up to whole KB), then ` tick <us>` (the movers' CPU a
    /// tick, the median over the last second) once a mover has ticked, then ` wander` while
    /// the wander is on.
    pub fn write_row(&self, out: &mut String) {
        let _ = write!(
            out,
            "entities {}/{MAX_ENTITIES} parts {}/{MAX_ENTITY_PARTS} over {}",
            self.drawn, self.parts, self.over
        );
        if self.pool_total > 0 {
            let _ = write!(
                out,
                " pool {}/{} KB",
                self.pool_used.div_ceil(1024),
                self.pool_total.div_ceil(1024)
            );
        }
        if let Some(us) = self.ticker.p50_us() {
            let _ = write!(out, " tick {us:.0}");
        }
        if self.walking {
            out.push_str(" wander");
        }
        self.bodies.write_hud_suffix(out);
    }

    /// The banner's count, `entities <n>/64`.
    pub fn count_words(&self) -> String {
        format!(
            "entities {}/{MAX_ENTITIES}",
            self.placed.len().min(MAX_ENTITIES)
        )
    }

    /// The ring's points: `n` on a horizontal circle of [`RING_RADIUS`] around `center`.
    pub fn ring_points(n: u32, center: [f32; 3]) -> Vec<[f32; 3]> {
        (0..n)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / n as f32;
                [
                    center[0] + RING_RADIUS * a.cos(),
                    center[1] + RING_RADIUS * a.sin(),
                    center[2],
                ]
            })
            .collect()
    }

    /// Places the pending ring of the selected entry around `center`, each on the first floor
    /// below its point (`floor_below` gives the drop in voxels), facing the centre.
    pub fn place_ring(
        &mut self,
        table: &MaterialTable,
        center: [f32; 3],
        floor_below: impl Fn([f32; 3], i64) -> Option<f32>,
    ) {
        let n = std::mem::take(&mut self.ring);
        for p in Self::ring_points(n, center) {
            let drop = floor_below(p, FLOOR_SEARCH).unwrap_or(0.0);
            let feet = [p[0], p[1], p[2] - drop];
            if let Err(e) = self.place_selected(table, feet, center) {
                println!("{e}");
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::library::{self, load_walker, walker_rig_path, with_entity_materials};
    use super::super::sync_models;
    use super::*;

    fn walker_walkers(table: &MaterialTable) -> Walkers {
        let mut viewer = Viewer::open(&walker_rig_path(), Some("walk".into())).expect("opens");
        assert_eq!(viewer.build_pending(table), None);
        Walkers::default().with_viewer(Some(viewer))
    }

    #[test]
    fn a_walker_faces_the_eye() {
        // At yaw 0 the front is -y: an eye at -y gives yaw 0, one at +x a quarter turn.
        assert!(facing([0.0; 3], [0.0, -5.0, 0.0]).abs() < 1e-6);
        let q = facing([0.0; 3], [5.0, 0.0, 0.0]);
        assert!((q - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "{q}");
    }

    #[test]
    fn missing_library_returns_clean_diagnostic_without_panicking() {
        let table = with_entity_materials(&MaterialTable::new());
        let missing = std::path::Path::new("/nonexistent/svet-no-such-library-0168");
        let lib = library::scan(missing);
        assert!(lib.entries.is_empty());
        assert_eq!(lib.notes.len(), 1);
        assert!(
            lib.notes[0].contains("svet-no-such-library-0168"),
            "{:?}",
            lib.notes
        );

        let mut w = Walkers::with_ring(4).with_library(lib);
        let err = w
            .place_selected(&table, [0.0; 3], [0.0, -9.0, 0.0])
            .expect_err("missing library refuses placement");
        assert!(err.contains("svet-no-such-library-0168"), "{err}");

        // `--entities 4` ring placement reports cleanly and places zero entities.
        w.place_ring(&table, [0.0; 3], |_, _| Some(0.0));
        assert!(w.placed.is_empty());
        assert_eq!(w.ring, 0);
    }

    #[test]
    fn the_hud_row_and_the_banner_count_the_walkers() {
        let table = with_entity_materials(&MaterialTable::new());
        let mut w = walker_walkers(&table);
        assert!(w.place(&table, [0.0; 3], [0.0, -9.0, 0.0]));
        assert!(w.place(&table, [9.0, 0.0, 0.0], [0.0, -9.0, 0.0]));
        (w.drawn, w.parts, w.over) = (2, 12, 0);
        let mut row = String::new();
        w.write_row(&mut row);
        assert_eq!(row, "entities 2/512 parts 12/2048 over 0");
        assert_eq!(w.count_words(), "entities 2/512");
        w.remove_newest();
        assert_eq!(w.placed.len(), 1);
        assert_eq!(w.set.len(), 1);
    }

    /// Plan 0078 Phase 3 done-when 4: the instance table's write over 64 walkers
    /// allocates nothing after the first of 101 writes (the walkers' display poses refreshed in
    /// place between them; the mirror's `set_entity_displays` is this write and two
    /// `write_buffer` calls).
    #[test]
    fn write_allocates_nothing_after_warm_up() {
        use super::super::Bookkeeping;
        use crate::test_support::counting;
        use svet_render::internals::EntityInstances;

        let table = with_entity_materials(&crate::cave_materials());
        let mut w = walker_walkers(&table);
        for i in 0..64 {
            let feet = [(i % 8) as f32 * 20.0, (i / 8) as f32 * 20.0, 2.0];
            assert!(w.place(&table, feet, [0.0, -9.0, 2.0]));
        }
        let mut pool =
            Bookkeeping::new(svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
        assert_eq!(sync_models(&mut w, &mut pool, &table), None);
        w.toggle_walk();
        let mut inst = EntityInstances::new();
        let mut bytes = Vec::with_capacity(101);
        for _ in 0..101 {
            w.step(1.0 / 60.0);
            w.refresh_displays();
            let before = counting::bytes();
            inst.write(
                &pool.0,
                w.displays().iter().map(|(id, h, d)| (*id, *h, Some(d))),
            );
            bytes.push(counting::bytes() - before);
        }
        assert!(bytes[0] > 0, "the first write grows the scratch");
        assert_eq!(bytes[1..], [0; 100]);
        assert_eq!((inst.entities_drawn(), inst.parts_drawn()), (64, 384));
    }

    /// Plan 0078 Phase 2 done-when 2: with the walker uploaded the row shows the pool bytes
    /// rounded up to KB, and `pool 0/8192 KB` once the pool is cleared and read again.
    #[test]
    fn the_hud_row_shows_the_pool() {
        use super::super::Bookkeeping;

        let table = with_entity_materials(&MaterialTable::new());
        let (model, _) = load_walker(&table);
        let want_bytes = library::pool_bytes(&model);
        let want_kb = want_bytes.div_ceil(1024);
        let mut w = walker_walkers(&table);
        assert!(w.place(&table, [0.0; 3], [0.0, -9.0, 0.0]));
        (w.drawn, w.parts, w.over) = (1, 6, 0);
        let mut pool =
            Bookkeeping::new(svet_render::settings::BuildSettings::DEFAULT_ENTITY_POOL_BYTES);
        assert_eq!(sync_models(&mut w, &mut pool, &table), None);
        assert_eq!(pool.0.used_bytes(), want_bytes);
        let row = |w: &Walkers| {
            let mut row = String::new();
            w.write_row(&mut row);
            row
        };
        assert_eq!(
            row(&w),
            format!("entities 1/512 parts 6/2048 over 0 pool {want_kb}/32768 KB")
        );
        pool.0.clear();
        assert_eq!(sync_models(&mut w, &mut pool, &table), None);
        assert_eq!(
            row(&w),
            "entities 1/512 parts 6/2048 over 0 pool 0/32768 KB"
        );
    }

    /// `` ` `` shows the count in the banner (`run::keys` passes it to `show_lights`), and the HUD's
    /// mode block gains the walkers' row once one is placed.
    #[test]
    fn the_banner_names_the_walkers_after_the_key() {
        let table = with_entity_materials(&MaterialTable::new());
        let mut m = crate::hud::Modes::new(svet_render::settings::Lighting::default(), 0.0)
            .with_walkers(walker_walkers(&table));
        let mut rows = String::new();
        m.write_rows(&mut rows);
        assert!(!rows.contains("entities"), "no walker, no row");
        assert_eq!(crate::toggles::KEY_WALKER, svet_app::KeyCode::Backquote);
        for x in [0.0, 9.0] {
            assert!(m.walkers.place(&table, [x, 0.0, 0.0], [0.0, -9.0, 0.0]));
        }
        m.show_lights(m.walkers.count_words(), 10.0);
        assert!(
            m.banner(10.0)
                .unwrap()
                .lines()
                .any(|l| l == "entities 2/512")
        );
        (m.walkers.drawn, m.walkers.parts) = (2, 12);
        let mut rows = String::new();
        m.write_rows(&mut rows);
        assert!(
            rows.lines()
                .any(|l| l == "entities 2/512 parts 12/2048 over 0"),
            "{rows}"
        );
    }

    /// `F12` flips the eye lights and names the mode in the banner; on, each walker carries one
    /// warm shadowing light in front of its eyes, none bouncing.
    #[test]
    fn the_eye_light_key_names_its_mode() {
        let table = with_entity_materials(&MaterialTable::new());
        let mut m = crate::hud::Modes::new(svet_render::settings::Lighting::default(), 0.0)
            .with_walkers(walker_walkers(&table));
        // Facing -y: the eye at -y of the feet.
        assert!(m.walkers.place(&table, [10.0, 20.0, 2.0], [10.0, 0.0, 8.0]));
        let lights = m.walkers.eye_lights();
        assert_eq!(lights.len(), 1);
        let l = lights[0];
        assert_eq!(
            (l.color, l.intensity),
            (EYE_LIGHT_COLOR, EYE_LIGHT_INTENSITY)
        );
        assert_eq!(
            l.flags,
            svet_render::Light::ON | svet_render::Light::SHADOWS
        );
        // Legs 6, torso 6 and 1.75 up the head in world voxels over the feet (walker.rig);
        // the face is 1.5 voxels in front of the feet's centre, the light half a voxel past it.
        assert_eq!(l.pos, [10.0, 18.0, 15.75]);
        let words = m.walkers.toggle_eye_lights();
        m.show_lights(words.to_owned(), 5.0);
        assert!(
            m.banner(5.0)
                .unwrap()
                .lines()
                .any(|l| l == "eye lights off")
        );
        assert!(m.walkers.eye_lights().is_empty());
        assert_eq!(m.walkers.toggle_eye_lights(), "eye lights on");
    }

    /// Refreshing the drawn parts allocates nothing per entity once its storage has grown:
    /// the library walker's instances, each with a body, draw between their movers' two poses
    /// and allocate nothing, one instance or four.
    #[test]
    fn refreshing_the_displays_allocates_nothing_per_entity() {
        use crate::test_support::counting;

        let table = with_entity_materials(&crate::cave_materials());
        let (model, _) = load_walker(&table);
        let mut pool = svet_render::internals::VolumePool::new(1 << 20);
        let h1 = pool.upload(&model, &table).unwrap().handle;
        let mut viewer = Viewer::open(&walker_rig_path(), Some("walk".into())).expect("opens");
        assert_eq!(viewer.build_pending(&table), None);
        viewer.handle = Some(h1);
        let mut w = Walkers::default().with_viewer(Some(viewer));
        let refresh = |w: &mut Walkers| {
            let before = counting::bytes();
            w.step(1.0 / 45.0);
            w.refresh_displays();
            counting::bytes() - before
        };
        assert!(w.place(&table, [0.0, 0.0, 2.0], [0.0, -9.0, 2.0]));
        refresh(&mut w);
        let one = refresh(&mut w);
        for i in 1..4 {
            assert!(w.place(&table, [i as f32 * 20.0, 0.0, 2.0], [0.0, -9.0, 2.0]));
        }
        refresh(&mut w);
        let four = refresh(&mut w);
        assert_eq!(w.displays().len(), 4);
        assert!(w.placed.iter().all(|p| p.mover.is_some()));
        assert_eq!(
            (one, four),
            (0, 0),
            "the movers' poses are drawn as they are"
        );
    }
}
