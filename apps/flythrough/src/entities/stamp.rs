//! World-stamp handoff for placed entities (`entity: into the world`, Plan 0192 Phase 2,
//! ADR-0069): resamples the target entity onto a world [`svet_world::Prefab`] via
//! [`svet_entity::bake_pose`] and holds its GPU visual frozen at the baked pose and variant
//! until `GpuWorld::sync` finishes uploading the stamp's dirty chunks, preventing both a
//! 1-frame vanish and a 1-frame double-draw.

use std::sync::Arc;

use svet_entity::{Baked, Coverage, EntityId, Model, Pose, bake_pose};
use svet_world::ChunkCoord;

use super::Walkers;

/// A placed entity frozen at its baked pose and variant while its `Op::Stamp`
/// (`StampPolicy::IntoAir`) travels through the server tick and `GpuWorld::sync`.
#[derive(Clone, Debug)]
pub struct StampingEntity {
    pub id: EntityId,
    pub entry: usize,
    pub model: Arc<Model>,
    pub pose: Pose,
    pub display: Option<svet_render::DisplayPose>,
    pub variant: u8,
    /// Server sequence number of the submitted `Op::Stamp`.
    pub seq: u32,
    /// Touched chunks reported once the server applies `seq`; `None` until applied.
    pub touched: Option<Vec<ChunkCoord>>,
}

impl Walkers {
    /// Bakes the active target entity (aimed, else newest placed) onto a masked world-grid
    /// [`svet_world::Prefab`] under [`Coverage::Half`] without mutating [`Walkers`] yet.
    /// Returns `(target_index, display_label, baked)`.
    pub fn prepare_world_stamp(&self) -> Result<(usize, String, Baked), String> {
        let k = self
            .target()
            .ok_or_else(|| "into the world: no entity placed".to_owned())?;
        let p = &self.placed[k];
        let name = self
            .library
            .entries
            .get(p.entry)
            .map_or("entity", |e| e.name.as_str());
        let label = format!("{name} #{}", k + 1);
        let (model, pose) = self
            .set
            .get(p.id)
            .ok_or_else(|| "into the world: entity missing from set".to_owned())?;
        let baked = bake_pose(model, pose, p.variant, Coverage::Half)
            .map_err(|e| format!("into the world: {e}"))?;
        Ok((k, label, baked))
    }

    /// Transitions `placed[k]` into [`Walkers::stamping`] under server op sequence `seq`:
    /// removes it from [`Walkers::placed`] and `4`'s `newest` stack immediately (freezing its
    /// exact GPU [`svet_render::DisplayPose`], authoritative pose, and variant), while keeping
    /// its [`EntityId`] in [`Walkers::set`] until `seq` applies on the server tick and keeping
    /// its GPU display alive until chunk sync completes.
    pub fn commit_world_stamp(&mut self, k: usize, seq: u32) -> Option<EntityId> {
        if k >= self.placed.len() {
            return None;
        }
        let p = self.placed.remove(k);
        if self.aimed == Some(p.id) {
            self.aimed = None;
        }
        if let Some(j) = self
            .newest
            .iter()
            .enumerate()
            .filter(|(_, e)| **e)
            .nth(k)
            .map(|(j, _)| j)
        {
            self.newest.remove(j);
        }
        let (model, pose) = match self.set.get(p.id) {
            Some((m, pose)) => (Arc::clone(m), pose.clone()),
            None => return None,
        };
        let ticker_alpha = self.ticker.alpha();
        let display = match &p.mover {
            Some(m) => svet_render::DisplayPose::between(&model, &m.prev, &m.now, ticker_alpha),
            None => self
                .library
                .entries
                .get(p.entry)
                .and_then(|e| e.viewer()?.loaded.as_ref())
                .and_then(|l| {
                    let (a, b, alpha) = p.play.poses(l);
                    let sa = crate::viewer::placed(&a, p.feet, p.yaw);
                    let sb = crate::viewer::placed(&b, p.feet, p.yaw);
                    svet_render::DisplayPose::between(&model, &sa, &sb, alpha)
                })
                .or_else(|| svet_render::DisplayPose::of(&model, &pose)),
        };
        self.stamping.push(StampingEntity {
            id: p.id,
            entry: p.entry,
            model,
            pose,
            display,
            variant: p.variant,
            seq,
            touched: None,
        });
        Some(p.id)
    }

    /// Records that the server applied `seq`, touching `touched` chunks: removes the entity
    /// from the authoritative CPU [`Walkers::set`] in the same tick while keeping its frozen
    /// GPU visual in [`Walkers::stamping`] until `GpuWorld::sync` commits `touched`.
    pub fn note_stamp_applied(&mut self, seq: u32, touched: Vec<ChunkCoord>) -> bool {
        let Some(s) = self.stamping.iter_mut().find(|s| s.seq == seq) else {
            return false;
        };
        self.set.remove(s.id);
        s.touched = Some(touched);
        true
    }

    /// Cleans up a pending [`StampingEntity`] if the server refused `seq`.
    pub fn note_stamp_refused(&mut self, seq: u32) -> bool {
        let Some(pos) = self.stamping.iter().position(|s| s.seq == seq) else {
            return false;
        };
        let s = self.stamping.remove(pos);
        self.set.remove(s.id);
        true
    }

    /// Retires every applied [`StampingEntity`] whose touched chunks have all been uploaded by
    /// `GpuWorld::sync` (`!is_pending(c)` for every `c` in `touched`), called right after
    /// `GpuWorld::sync` and right before `entities::feed` so the entity disappears in the exact
    /// submission that commits its world bricks.
    pub fn retire_synced_stamps(
        &mut self,
        mut is_pending: impl FnMut(ChunkCoord) -> bool,
    ) -> usize {
        let before = self.stamping.len();
        let set = &mut self.set;
        self.stamping.retain(|s| {
            let Some(chunks) = &s.touched else {
                return true;
            };
            let waiting = chunks.iter().copied().any(&mut is_pending);
            if !waiting {
                set.remove(s.id);
            }
            waiting
        });
        before - self.stamping.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_entity::Part;
    use svet_world::Prefab;

    fn push_stamping(w: &mut Walkers, seq: u32) -> EntityId {
        let model = Arc::new(
            Model::new(vec![Part {
                volume: Arc::new(Prefab::uniform([2, 2, 2], 1)),
                parent: None,
                pivot: [0; 3],
                detail: 1,
                coarse: 1,
            }])
            .unwrap(),
        );
        let pose = Pose::rest(&model);
        let id = w.set.insert(Arc::clone(&model), pose.clone()).unwrap();
        let display = svet_render::DisplayPose::of(&model, &pose);
        w.stamping.push(StampingEntity {
            id,
            entry: 0,
            model,
            pose,
            display,
            variant: 0,
            seq,
            touched: None,
        });
        id
    }

    #[test]
    fn retire_synced_stamps_holds_touched_while_unread_and_retires_empty_touched() {
        let mut w = Walkers::default();
        let c = ChunkCoord([2, -1, 0]);
        let _unapplied = push_stamping(&mut w, 1);
        let dirty_id = push_stamping(&mut w, 2);
        let empty_id = push_stamping(&mut w, 3);

        assert!(w.note_stamp_applied(2, vec![c]));
        assert!(w.note_stamp_applied(3, Vec::new()));
        assert!(w.set.get(dirty_id).is_none());
        assert!(w.set.get(empty_id).is_none());

        // Streamed sync with unread change-feed backlog (`unread == true`) before `c` enters
        // `mirror.pending`: non-empty `touched` stays alive, while an all-skipped
        // `touched == Some(vec![])` stamp retires immediately without invoking the closure.
        let mut unread = true;
        let mut pending_chunk = None;
        assert_eq!(
            w.retire_synced_stamps(|k| unread || pending_chunk == Some(k)),
            1
        );
        assert_eq!(
            w.stamping.iter().map(|s| s.seq).collect::<Vec<_>>(),
            vec![1, 2]
        );

        // Backlog drained (`unread == false`), `c` now pending in mirror -> still held.
        unread = false;
        pending_chunk = Some(c);
        assert_eq!(
            w.retire_synced_stamps(|k| unread || pending_chunk == Some(k)),
            0
        );
        assert_eq!(w.stamping.len(), 2);

        // Mirror upload complete (`unread == false`, `!is_pending(c)`) -> `seq == 2` retires,
        // leaving unapplied `seq == 1` waiting for its server tick.
        pending_chunk = None;
        assert_eq!(
            w.retire_synced_stamps(|k| unread || pending_chunk == Some(k)),
            1
        );
        assert_eq!(
            w.stamping.iter().map(|s| s.seq).collect::<Vec<_>>(),
            vec![1]
        );
    }
}
