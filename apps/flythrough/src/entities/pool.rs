//! The models the placed entities need, kept in an entity pool: the frame's mirror
//! ([`MirrorPool`]) or a test's pool with no device, with the free, retry and reset path of
//! a full or fragmented pool ([`sync_models`]), and one frame's feed ([`feed`]).

use svet_render::EntityUploadError;
use svet_runtime::entity_pool::{ModelSet, upload_or_free_stale};
use svet_world::{Fixed3, MaterialTable};

use super::Walkers;

pub use svet_runtime::entity_pool::{MirrorPool, ModelPool};

/// The pool's bookkeeping alone, for the unit tests: no device.
#[cfg(test)]
pub(crate) struct Bookkeeping(pub(crate) svet_render::internals::VolumePool);

#[cfg(test)]
impl Bookkeeping {
    pub(crate) fn new(bytes: u64) -> Self {
        Self(svet_render::internals::VolumePool::new(bytes))
    }
}

#[cfg(test)]
impl ModelPool for Bookkeeping {
    fn upload(
        &mut self,
        model: &svet_entity::Model,
        table: &MaterialTable,
    ) -> Result<svet_render::ModelHandle, EntityUploadError> {
        self.0.upload(model, table).map(|u| u.handle)
    }

    fn free(&mut self, handle: svet_render::ModelHandle) {
        let _ = self.0.free_model(handle);
    }

    fn clear(&mut self) {
        self.0.clear();
    }

    fn used_bytes(&self) -> u64 {
        self.0.used_bytes()
    }

    fn total_bytes(&self) -> u64 {
        self.0.total_bytes()
    }
}

/// The banner's words for a pool [`sync_models`] cleared and filled again.
pub const POOL_RESET: &str = "entity pool reset";

/// The walkers as the recovery's [`ModelSet`]. A pass of [`sync_models`]: each entry's rig
/// while an instance of it is placed (`--model`'s once built, placed or not), uploaded when
/// not yet; then each replaced model freed once its entry's new one is in. The first refusal
/// and its entry index.
impl ModelSet for Walkers {
    type Owner = usize;

    fn upload_needed(
        &mut self,
        pool: &mut impl ModelPool,
        table: &MaterialTable,
    ) -> Result<(), (usize, EntityUploadError)> {
        for i in 0..self.library.entries.len() {
            let e = &self.library.entries[i];
            let Some(v) = e.viewer() else { continue };
            let used = e.flagged
                || self.all().any(|p| p.entry == i)
                || self.stamping.iter().any(|s| s.entry == i);
            let Some(l) = v.loaded.as_ref().filter(|_| v.handle.is_none() && used) else {
                continue;
            };
            let model = l.model.clone();
            let h = upload_or_free_stale(self, pool, &model, table).map_err(|e| (i, e))?;
            if let Some(v) = self.library.entries[i].viewer_mut() {
                v.handle = Some(h);
            }
        }
        for e in &mut self.library.entries {
            if let Some(v) = e.viewer_mut()
                && v.handle.is_some()
                && let Some(s) = v.stale.take()
            {
                pool.free(s);
            }
        }
        for h in self.frame_stale.drain(..) {
            pool.free(h);
        }
        for h in self.overlay_stale.drain(..) {
            pool.free(h);
        }
        for h in self.bodies.stale.drain(..) {
            pool.free(h);
        }
        let body_uploads: Vec<(u32, std::sync::Arc<svet_entity::Model>)> = self
            .bodies
            .entries
            .iter()
            .filter(|(_, b)| b.handle.is_none())
            .map(|(&id, b)| (id, b.model.clone()))
            .collect();
        for (id, model) in body_uploads {
            match upload_or_free_stale(self, pool, &model, table) {
                Ok(h) => {
                    if let Some(b) = self.bodies.entries.get_mut(&id) {
                        b.handle = Some(h);
                    }
                }
                Err(e) => println!("rigid body #{id}: {e}"),
            }
        }
        if let Some(model) = self
            .frame
            .as_ref()
            .filter(|f| f.handle.is_none())
            .map(|f| f.model.clone())
        {
            match upload_or_free_stale(self, pool, &model, table) {
                Ok(h) => {
                    if let Some(f) = self.frame.as_mut() {
                        f.handle = Some(h);
                    }
                }
                // A frame the pool refuses is not drawn; the structure still places.
                Err(e) => println!("structure frame: {e}"),
            }
        }
        if let Some(model) = self
            .overlay
            .as_ref()
            .filter(|o| o.handle.is_none())
            .map(|o| o.model.clone())
        {
            match upload_or_free_stale(self, pool, &model, table) {
                Ok(h) => {
                    if let Some(o) = self.overlay.as_mut() {
                        o.handle = Some(h);
                    }
                }
                Err(e) => println!("overlay ghost: {e}"),
            }
        }
        Ok(())
    }

    /// Frees one rig's replaced model (its `stale` handle), when one is held.
    fn free_a_stale(&mut self, pool: &mut impl ModelPool) -> bool {
        for e in &mut self.library.entries {
            if let Some(v) = e.viewer_mut()
                && let Some(s) = v.stale.take()
            {
                pool.free(s);
                return true;
            }
        }
        false
    }

    fn forget_handles(&mut self) {
        self.frame_stale.clear();
        self.overlay_stale.clear();
        self.bodies.stale.clear();
        if let Some(f) = self.frame.as_mut() {
            f.handle = None;
        }
        if let Some(o) = self.overlay.as_mut() {
            o.handle = None;
        }
        for b in self.bodies.entries.values_mut() {
            b.handle = None;
        }
        for e in &mut self.library.entries {
            if let Some(v) = e.viewer_mut() {
                (v.handle, v.stale) = (None, None);
            }
        }
    }
}

/// The models the placed entities need, in `pool`: the built-in walker's on first need, each
/// entry's after a build or a reload, then each replaced model freed. A `PoolFull` first frees
/// a replaced model and retries; one that stands with the free bytes enough and no hole large
/// enough clears the pool and uploads every model still placed again (the banner's
/// [`POOL_RESET`]). A refusal after that: `--model`'s keeps its error on screen, another
/// entry's instances that have no model in the pool are removed and the banner names the
/// entry (`spider: entity pool full ...`), and the built-in walker's is printed. The pool's
/// figures are read for the HUD row. The banner's words when there are any.
pub fn sync_models(
    walkers: &mut Walkers,
    pool: &mut impl ModelPool,
    table: &MaterialTable,
) -> Option<String> {
    let synced = svet_runtime::entity_pool::sync_models(walkers, pool, table);
    let mut words = synced.reset.then(|| POOL_RESET.to_owned());
    match synced.refused {
        None => {}
        Some((i, e)) => {
            let entry = &mut walkers.library.entries[i];
            let (name, flagged) = (entry.name.clone(), entry.flagged);
            if flagged {
                if let Some(v) = entry.viewer_mut() {
                    // Tried with no model: the next try follows a reload.
                    v.loaded = None;
                    v.error = Some(e.to_string());
                }
                words = Some(format!("model {name}: {e}"));
            } else {
                refuse_entry(walkers, i);
                words = Some(format!("{name}: {e}"));
            }
        }
    }
    (walkers.pool_used, walkers.pool_total) = (synced.used_bytes, synced.total_bytes);
    words
}

/// Removes entry `i`'s placed instances, which the pool refused: the set is as it was before
/// they were placed, and `4`'s list loses as many entities from its newest end.
fn refuse_entry(walkers: &mut Walkers, i: usize) {
    if walkers.preview.as_ref().is_some_and(|p| p.entry == i) {
        walkers.clear_preview();
    }
    let mut gone = 0;
    while let Some(k) = walkers.placed.iter().rposition(|p| p.entry == i) {
        walkers.remove_at(k);
        gone += 1;
    }
    while gone > 0 {
        match walkers.newest.iter().rposition(|&e| e) {
            Some(k) => {
                walkers.newest.remove(k);
                gone -= 1;
            }
            None => break,
        }
    }
}

/// One frame's walkers into `frame`: the pending ring placed around `eye` on `world`'s floor,
/// the models synced ([`sync_models`]), and the frame's entities set while any walker is
/// placed, was drawn the frame before, or the mirror still walks a ghost leaf; the drawn counts copied back for the HUD. The
/// banner's words from the sync, when there are any.
pub fn feed(
    walkers: &mut Walkers,
    world: &svet_world::World,
    eye: [f32; 3],
    frame: &mut svet_render::Frame,
) -> Option<String> {
    if walkers.ring > 0 {
        let floor_below = |p: [f32; 3], search: i64| {
            let o = Fixed3(p.map(|v| (v * 256.0).round() as i64));
            let hit = world
                .raycast(o, [0, 0, -256], search * 256)
                .ok()
                .flatten()?;
            Some(hit.t as f32 / 256.0)
        };
        walkers.place_ring(&world.materials(), eye, floor_below);
    }
    // A removal leaves a ghost leaf until the next write, so the frames keep writing while the
    // mirror still walks one.
    if walkers.placed.is_empty()
        && walkers.stamping.is_empty()
        && walkers.preview.is_none()
        && walkers.frame.is_none()
        && walkers.overlay.is_none()
        && walkers.bodies.is_empty()
        && walkers.drawn == 0
        && walkers.over == 0
        && !frame.entity_mirror().walks_entities()
    {
        return None;
    }
    let words = sync_models(
        walkers,
        &mut MirrorPool::new(frame.entity_mirror_mut()),
        &world.materials(),
    );
    walkers
        .ghost_color
        .get_or_insert(svet_render::entities::MARK_COLORS[0]);
    walkers.refresh_displays();
    frame.entity_mirror_mut().set_marks(walkers.marks());
    frame.entity_mirror_mut().set_ghosts(walkers.ghosts());
    frame.entity_mirror_mut().set_variants(walkers.variants());
    frame.set_entity_displays(walkers.displays().iter().map(|(id, h, d)| (*id, *h, d)));
    let m = frame.entity_mirror();
    (walkers.drawn, walkers.parts, walkers.over) =
        (m.entities_drawn(), m.parts_drawn(), m.entities_over_cap());
    words
}
