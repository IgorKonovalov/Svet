//! Participating-media volume placement, 3D wireframe bounds preview, and `media` protocol
//! operations for [`Run`] (split from `placement.rs`, ADR-0133, Plan 0181 Phase 3).

use crate::app::ms_since;
use crate::lights::{MediaPlaceKind, PlacedMedia};
use crate::run::Run;

impl Run {
    /// Active media placement kind, whether armed via `place media` picker or a `BeltItem::Media`
    /// belt slot.
    pub(crate) fn active_media_place(&self) -> Option<MediaPlaceKind> {
        self.modes.lights.media.placing.or_else(|| {
            self.modes
                .walkers
                .belt
                .media()
                .filter(|_| self.modes.walkers.belt.on)
        })
    }

    /// Enters or exits live 3D media bounds placement preview (`Fog Box`, `Smoke Plume`,
    /// `Fire Plume`).
    pub(crate) fn set_media_place(&mut self, kind: Option<MediaPlaceKind>) {
        self.bump_state_gen();
        self.modes.walkers.belt.end();
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        self.modes.walkers.clear_overlay();
        self.modes.light_place = None;
        self.modes.lights.media.placing = kind;
        if let Some(k) = kind {
            self.menu.close();
            self.say(format!("place media: {}", k.name()));
        } else {
            self.say("media placement off");
        }
        self.sync_ghost();
    }

    /// Cycles media placement mode: off -> Fog Box -> Smoke Plume -> Fire Plume -> off.
    pub(crate) fn cycle_media_place(&mut self) {
        let next = match self.modes.lights.media.placing {
            None => Some(MediaPlaceKind::FogBox),
            Some(MediaPlaceKind::FogBox) => Some(MediaPlaceKind::SmokePlume),
            Some(MediaPlaceKind::SmokePlume) => Some(MediaPlaceKind::FirePlume),
            Some(MediaPlaceKind::FirePlume) => None,
        };
        self.set_media_place(next);
    }

    /// Computes the aimed physical-metre anchor for placing `kind` ahead of the camera.
    pub(crate) fn media_aim_pos_m(&self, kind: MediaPlaceKind) -> [f32; 3] {
        let c = &self.fly.camera;
        let (eye, fwd) = (c.position.to_array(), c.basis().0.to_array());
        let vs = self.modes.voxel_size;
        let reach = crate::logic::REACH as f32 / svet_world::FIXED_ONE as f32;
        let hit = self.cast_world(eye, fwd, reach);
        let (pos_vox, _) = crate::lights::aim_surface_at(
            eye,
            fwd,
            hit,
            self.modes.lights.surface_gap(),
            self.modes.lights.miss_drop() * 1.5,
        );
        let mut pos_m = pos_vox.map(|v| v * vs);
        if kind == MediaPlaceKind::FogBox {
            pos_m[2] += 0.5;
        }
        pos_m
    }

    /// Positions the 3D wireframe bounds preview matching `kind` at the aimed world point.
    pub(super) fn sync_media_overlay(&mut self, kind: MediaPlaceKind) {
        self.modes.walkers.clear_preview();
        self.modes.walkers.clear_frame();
        let mat = if self.world.materials().len() > 1 {
            1
        } else {
            0
        };
        if mat == 0 {
            self.modes.walkers.clear_overlay();
            return;
        }
        let sample = PlacedMedia::new(0, kind, self.media_aim_pos_m(kind));
        let inv_vs = 1.0 / self.modes.voxel_size.max(1e-4);
        let rx = (sample.radius * inv_vs).round().clamp(2.0, 24.0) as u32;
        let h = (sample.height * inv_vs).round().clamp(4.0, 32.0) as u32;
        let size = [rx * 2, rx * 2, h];
        let cx = (sample.center_m[0] * inv_vs).round() as i32;
        let cy = (sample.center_m[1] * inv_vs).round() as i32;
        let cz = (sample.center_m[2] * inv_vs).round() as i32;
        let z0 = if kind == MediaPlaceKind::FogBox {
            cz - (h / 2) as i32
        } else {
            cz
        };
        let corner = [cx - rx as i32, cy - rx as i32, z0];
        let rgba = match kind {
            MediaPlaceKind::FogBox => [0.68, 0.86, 1.0, 0.65],
            MediaPlaceKind::SmokePlume => [0.76, 0.78, 0.84, 0.68],
            MediaPlaceKind::FirePlume => [1.0, 0.55, 0.16, 0.76],
        };
        self.modes.walkers.show_overlay(
            crate::entities::OverlayKey::EntityWire(size),
            || crate::structures::frame_model(size, mat),
            corner,
            rgba,
        );
    }

    /// Commits a live media volume of `kind` at the aimed world point on Left-Click.
    pub(crate) fn place_media_aimed(&mut self, kind: MediaPlaceKind) {
        self.bump_state_gen();
        let pos_m = self.media_aim_pos_m(kind);
        let words = match self.modes.lights.media.add(kind, pos_m) {
            Ok(vol) => format!("placed {} #{}", vol.kind.name(), vol.id),
            Err(why) => why,
        };
        self.still_frames = 0;
        self.modes.show_lights(words.clone(), ms_since(self.start));
        self.say(words);
        self.sync_ghost();
    }
}
