//! The set of placed entities, entity-to-part sockets (ADR-0123), and the ray query over it.

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_world::{Face, Fixed3, MaterialId};

use crate::model::Model;
use crate::pose::{PartFrame, PartPose, Pose, PoseError};
use crate::quat::rotate;
use crate::raycast::{Frac, box_span, in_dir_domain, in_origin_domain, part_raycast};

/// Maximum depth of a socket attachment chain (`child -> parent -> ...`).
const MAX_SOCKET_DEPTH: usize = 4;

/// An entity's handle in its [`EntitySet`]. Ids are handed out in ascending order and never
/// reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u32);

/// Fixed-point attachment of a child entity's root to a part of a parent entity (ADR-0123).
///
/// The child entity's root pivot sits at `local.t` from the parent part's pivot (measured along
/// the parent part's turned axes, in 1/256 world voxel) and turns by `local.q` after the parent
/// part's rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Socket {
    /// The parent entity to attach to.
    pub parent: EntityId,
    /// The part index in the parent entity's model.
    pub part: u8,
    /// The child root's pose relative to the parent part's frame.
    pub local: PartPose,
}

/// The first entity voxel along a ray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityHit {
    /// The entity hit.
    pub entity: EntityId,
    /// The index of the part hit in the entity's model.
    pub part: u8,
    /// The voxel in the part's volume.
    pub voxel: [u8; 3],
    /// The face of that voxel the ray entered through, in the part's space (`NegX` is the face
    /// at the voxel's minimum x). `None` when the ray starts inside the voxel.
    pub face: Option<Face>,
    /// The voxel's material.
    pub material: MaterialId,
    /// Ray parameter where the ray enters the voxel, rounded down.
    pub t: i64,
}

#[derive(Clone, Debug)]
struct Entry {
    model: Arc<Model>,
    pose: Pose,
    socket: Option<Socket>,
    frames: Vec<PartFrame>,
    /// Tight conservative box holding every part under the pose, in 1/256 world voxel, half-open.
    lo: [i64; 3],
    hi: [i64; 3],
}

impl Entry {
    fn new(model: Arc<Model>, pose: Pose, socket: Option<Socket>) -> Self {
        let mut entry = Self {
            model,
            pose,
            socket,
            frames: Vec::new(),
            lo: [i64::MAX; 3],
            hi: [i64::MIN; 3],
        };
        entry.recompose();
        entry
    }

    fn recompose(&mut self) {
        self.frames = self.pose.frames(&self.model);
        let mut lo = [i64::MAX; 3];
        let mut hi = [i64::MIN; 3];
        for f in &self.frames {
            for k in 0..3 {
                lo[k] = lo[k].min(f.lo[k]);
                hi[k] = hi[k].max(f.hi[k]);
            }
        }
        self.lo = lo;
        self.hi = hi;
    }
}

/// Sets `pose`'s world root from a parent part's composed `PartFrame` and a socket's local pose.
fn apply_socket_frame(pose: &mut Pose, pf: PartFrame, local: PartPose) {
    let t = rotate(&pf.m, local.t.map(i64::from));
    pose.root = Fixed3([0, 1, 2].map(|k| pf.pivot[k].saturating_add(t[k])));
    pose.root_q = pf.q * local.q;
}

/// Placed entities: a model each, its pose, and optional entity-to-part sockets.
#[derive(Clone, Debug, Default)]
pub struct EntitySet {
    entries: BTreeMap<EntityId, Entry>,
    next: u32,
    socket_count: usize,
}

impl EntitySet {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Places `model` at `pose`, refused when the pose does not fit the model.
    ///
    /// # Panics
    ///
    /// When `u32::MAX` entities have been inserted over the set's life.
    pub fn insert(&mut self, model: Arc<Model>, pose: Pose) -> Result<EntityId, PoseError> {
        pose.check(&model)?;
        let id = EntityId(self.next);
        self.next = self
            .next
            .checked_add(1)
            .expect("entity ids are never reused and u32::MAX of them are spent");
        self.entries.insert(id, Entry::new(model, pose, None));
        Ok(id)
    }

    /// Replaces an entity's pose. For a socketed entity, the root stays composed from its parent
    /// socket while its per-part poses update; any socketed descendants recompose automatically.
    pub fn set_pose(&mut self, entity: EntityId, mut pose: Pose) -> Result<(), PoseError> {
        let (model, socket) = {
            let e = self
                .entries
                .get(&entity)
                .ok_or(PoseError::UnknownEntity { entity })?;
            pose.check(&e.model)?;
            (e.model.clone(), e.socket)
        };
        if let Some(s) = socket {
            let pf = self.entries[&s.parent].frames[usize::from(s.part)];
            apply_socket_frame(&mut pose, pf, s.local);
        }
        self.entries.insert(entity, Entry::new(model, pose, socket));
        if self.socket_count > 0 {
            self.recompose_descendants(entity);
        }
        Ok(())
    }

    /// Attaches `entity` to a parent entity's part via `Some(socket)`, or detaches it via `None`
    /// (keeping its current world pose). Refused with [`PoseError::UnknownEntity`] when either
    /// entity is absent, [`PoseError::SocketCycle`] on a self-loop, cycle or chain depth over 4,
    /// or [`PoseError::PartCount`] when `socket.part` is past the parent model's end; the set is
    /// unchanged on refusal.
    pub fn set_socket(
        &mut self,
        entity: EntityId,
        socket: Option<Socket>,
    ) -> Result<(), PoseError> {
        if !self.entries.contains_key(&entity) {
            return Err(PoseError::UnknownEntity { entity });
        }
        let Some(s) = socket else {
            let e = self.entries.get_mut(&entity).expect("checked above");
            if e.socket.take().is_some() {
                self.socket_count -= 1;
            }
            return Ok(());
        };
        let Some(parent_entry) = self.entries.get(&s.parent) else {
            return Err(PoseError::UnknownEntity { entity: s.parent });
        };
        // Walk ancestors from `s.parent` to reject self-loops, cycles and depths > 4.
        let mut cur = s.parent;
        let mut parent_depth = 0usize;
        loop {
            if cur == entity {
                return Err(PoseError::SocketCycle);
            }
            match self.entries.get(&cur).and_then(|e| e.socket) {
                Some(up) => {
                    parent_depth += 1;
                    if parent_depth >= MAX_SOCKET_DEPTH {
                        return Err(PoseError::SocketCycle);
                    }
                    cur = up.parent;
                }
                None => break,
            }
        }
        let parent_parts = parent_entry.model.parts().len();
        if usize::from(s.part) >= parent_parts {
            return Err(PoseError::PartCount {
                expected: parent_parts,
                got: usize::from(s.part) + 1,
            });
        }
        let subtree_height = self.socket_subtree_height(entity);
        if parent_depth + 1 + subtree_height > MAX_SOCKET_DEPTH {
            return Err(PoseError::SocketCycle);
        }
        let pf = self.entries[&s.parent].frames[usize::from(s.part)];
        let e = self.entries.get_mut(&entity).expect("checked above");
        if e.socket.replace(s).is_none() {
            self.socket_count += 1;
        }
        apply_socket_frame(&mut e.pose, pf, s.local);
        e.recompose();
        self.recompose_descendants(entity);
        Ok(())
    }

    /// The socket `entity` is attached to, if any.
    pub fn socket(&self, entity: EntityId) -> Option<Socket> {
        self.entries.get(&entity).and_then(|e| e.socket)
    }

    /// Swaps an entity's model and pose under its id: a reloaded model keeps the entity, so a
    /// renderer keeping state per entity keeps it too. Refused when the entity is not in the
    /// set or the pose does not fit `model`; the entity is unchanged then. Any child attached to
    /// a part index past the new model's end is detached, keeping its last world pose.
    pub fn replace(
        &mut self,
        entity: EntityId,
        model: Arc<Model>,
        mut pose: Pose,
    ) -> Result<(), PoseError> {
        let socket = {
            let e = self
                .entries
                .get(&entity)
                .ok_or(PoseError::UnknownEntity { entity })?;
            pose.check(&model)?;
            e.socket
        };
        if let Some(s) = socket {
            let pf = self.entries[&s.parent].frames[usize::from(s.part)];
            apply_socket_frame(&mut pose, pf, s.local);
        }
        let part_count = model.parts().len();
        self.entries.insert(entity, Entry::new(model, pose, socket));
        if self.socket_count > 0 {
            let detach: Vec<EntityId> = self
                .entries
                .iter()
                .filter_map(|(&cid, ce)| {
                    ce.socket
                        .filter(|s| s.parent == entity && usize::from(s.part) >= part_count)
                        .map(|_| cid)
                })
                .collect();
            for cid in detach {
                if let Some(ce) = self.entries.get_mut(&cid) {
                    ce.socket = None;
                    self.socket_count -= 1;
                }
            }
            self.recompose_descendants(entity);
        }
        Ok(())
    }

    /// Takes an entity out, returning its model and pose. Any direct socketed children are
    /// detached, keeping their last world pose.
    pub fn remove(&mut self, entity: EntityId) -> Option<(Arc<Model>, Pose)> {
        let removed = self.entries.remove(&entity)?;
        if removed.socket.is_some() {
            self.socket_count -= 1;
        }
        if self.socket_count > 0 {
            for ce in self.entries.values_mut() {
                if ce.socket.is_some_and(|s| s.parent == entity) {
                    ce.socket = None;
                    self.socket_count -= 1;
                }
            }
        }
        Some((removed.model, removed.pose))
    }

    /// Longest directed socket path from `entity` down to any descendant (`0` if none).
    fn socket_subtree_height(&self, entity: EntityId) -> usize {
        if self.socket_count == 0 {
            return 0;
        }
        let mut best = 0usize;
        let mut stack = vec![(entity, 0usize)];
        while let Some((pid, depth)) = stack.pop() {
            best = best.max(depth);
            for (&cid, ce) in &self.entries {
                if ce.socket.is_some_and(|s| s.parent == pid) {
                    stack.push((cid, depth + 1));
                }
            }
        }
        best
    }

    /// Recomposes every socketed descendant of `root` in parent-first topological order.
    fn recompose_descendants(&mut self, root: EntityId) {
        let mut queue = vec![root];
        let mut head = 0;
        while head < queue.len() {
            let parent_id = queue[head];
            head += 1;
            let children: Vec<(EntityId, Socket)> = self
                .entries
                .iter()
                .filter_map(|(&cid, ce)| {
                    ce.socket
                        .filter(|s| s.parent == parent_id)
                        .map(|s| (cid, s))
                })
                .collect();
            for (cid, s) in children {
                let pf = self.entries[&parent_id].frames[usize::from(s.part)];
                let ce = self.entries.get_mut(&cid).expect("listed above");
                apply_socket_frame(&mut ce.pose, pf, s.local);
                ce.recompose();
                queue.push(cid);
            }
        }
    }

    /// An entity's model and resolved world pose, if it is in the set.
    pub fn get(&self, entity: EntityId) -> Option<(&Arc<Model>, &Pose)> {
        self.entries.get(&entity).map(|e| (&e.model, &e.pose))
    }

    /// An entity's conservative world-space AABB `(lo, hi)` in 1/256 world voxel, if present.
    pub fn bounds(&self, entity: EntityId) -> Option<(Fixed3, Fixed3)> {
        self.entries
            .get(&entity)
            .map(|e| (Fixed3(e.lo), Fixed3(e.hi)))
    }

    /// The entities in ascending id order.
    pub fn iter(&self) -> impl Iterator<Item = (EntityId, &Arc<Model>, &Pose)> {
        self.entries.iter().map(|(&id, e)| (id, &e.model, &e.pose))
    }

    /// The number of entities in the set.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the set holds no entity.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The first entity voxel the ray `origin + dir * t / 256`, `0 <= t <= max_t`, enters, with
    /// the argument conventions of `World::raycast` (with `|dir| == 256`, `t` is a distance in
    /// 1/256 voxel). Among hits at the same exact parameter the lower entity id wins, then the
    /// lower part. A voxel that is unwritten or air is empty.
    ///
    /// Integer arithmetic throughout: the same set and ray give the same hit on every platform,
    /// for origins in the `i32` voxel range and `dir` components below 2^40 in magnitude. Rays
    /// outside that domain return `None` without overflowing `i128`.
    pub fn raycast(&self, origin: Fixed3, dir: [i64; 3], max_t: i64) -> Option<EntityHit> {
        if max_t < 0 || !in_origin_domain(origin.0) || !in_dir_domain(dir) {
            return None;
        }
        let o = origin.0.map(i128::from);
        let d = dir.map(i128::from);
        let mut limit = Frac::int(max_t);
        let mut best: Option<(Frac, EntityHit)> = None;
        for (&entity, e) in &self.entries {
            if !in_origin_domain(e.lo) || !in_origin_domain(e.hi) {
                continue;
            }
            let Some((enter, _, _)) = box_span(o, d, e.lo.map(i128::from), e.hi.map(i128::from))
            else {
                continue;
            };
            if limit.lt(enter) {
                continue;
            }
            for (i, (part, frame)) in e.model.parts().iter().zip(&e.frames).enumerate() {
                let Some((part_enter, _, _)) =
                    box_span(o, d, frame.lo.map(i128::from), frame.hi.map(i128::from))
                else {
                    continue;
                };
                if limit.lt(part_enter) {
                    continue;
                }
                let Some(h) = part_raycast(part, frame, origin.0, dir, limit) else {
                    continue;
                };
                if best.as_ref().is_none_or(|(bt, _)| h.t.lt(*bt)) {
                    limit = h.t;
                    let hit = EntityHit {
                        entity,
                        part: i as u8,
                        voxel: h.voxel,
                        face: h.face,
                        material: h.material,
                        t: h.t.floor(),
                    };
                    best = Some((h.t, hit));
                }
            }
        }
        best.map(|(_, h)| h)
    }
}
