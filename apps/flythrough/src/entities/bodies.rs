//! Rigid-body prop shapes, `SharedDynamics` adapter, and GPU visual cache for `svet-physics`
//! bodies inside the fly-through testbed (ADR-0127, Plan 0172 Phase 4).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

use svet_entity::{EntityId, MAX_EDGE, MAX_PARTS, Model, Part, Pose};
use svet_physics::{BodyId, BodyWorld};
use svet_render::ModelHandle;
use svet_world::{
    AIR, BodyStepResult, CellCoord, DetachResult, Dynamics, EditError, Fixed3, MaterialTable,
    Prefab, PrefabRegistry, SettleResult, SpawnBodyResult, VoxelCoord, WorldWriter,
};

/// Number of built-in interactive rigid-body props registered on the server (`crate`, `boulder`).
pub const PROP_COUNT: usize = 2;

/// High-bit tag separating physics-body `EntityId`s from `Walkers::set` entities.
const BODY_ENTITY_BIT: u32 = 0x8000_0000;

/// Maps a rigid body's [`BodyId`] to a disjoint [`EntityId`] for [`svet_render::EntityMirror`].
pub fn body_entity_id(id: BodyId) -> EntityId {
    EntityId(BODY_ENTITY_BIT | id.0)
}

/// Built-in rigid-body prop prefabs registered on `Server` and `Client`:
/// - `crate` (`8^3` framed wooden/stone crate with high-contrast corner/edge bands so rotation
///   and stacking alignment read clearly)
/// - `boulder` (`10^3` rounded stone boulder with banded speckles for slope rolling)
pub fn prop_prefabs(table: &MaterialTable) -> [(&'static str, Arc<Prefab>); PROP_COUNT] {
    let base = 1u16;
    let trim = if table.len() > 2 { 2u16 } else { 1u16 };

    let crate_prefab = Arc::new(Prefab::from_fn([8, 8, 8], |[x, y, z]| {
        let on_x = x == 0 || x == 7;
        let on_y = y == 0 || y == 7;
        let on_z = z == 0 || z == 7;
        let edge_count = u8::from(on_x) + u8::from(on_y) + u8::from(on_z);
        if edge_count >= 2 {
            Some(trim)
        } else {
            Some(base)
        }
    }));

    let boulder_prefab = Arc::new(Prefab::from_fn([10, 10, 10], |[x, y, z]| {
        // Centered at (4.5, 4.5, 4.5) in half-voxel integers: r^2 <= 85 (~4.6 voxel radius).
        let dx = x as i32 * 2 - 9;
        let dy = y as i32 * 2 - 9;
        let dz = z as i32 * 2 - 9;
        let r2 = dx * dx + dy * dy + dz * dz;
        if r2 > 85 {
            None
        } else if (x + y + z).is_multiple_of(5) {
            Some(trim)
        } else {
            Some(base)
        }
    }));

    [("crate", crate_prefab), ("boulder", boulder_prefab)]
}

/// Adapter letting `Server` drive a `BodyWorld` through [`Dynamics`] while the fly-through's
/// render loop reads live body poses without duplicating simulation state.
pub struct SharedDynamics(pub Arc<Mutex<BodyWorld>>);

impl SharedDynamics {
    fn lock(&self) -> std::sync::MutexGuard<'_, BodyWorld> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Dynamics for SharedDynamics {
    fn on_world_edit(&mut self, aabb: (VoxelCoord, VoxelCoord)) {
        self.lock().on_world_edit(aabb);
    }

    fn spawn_body(
        &mut self,
        writer: &mut WorldWriter,
        prefabs: &PrefabRegistry,
        prefab: u64,
        kind: u8,
        pose: (Fixed3, [i32; 4]),
        vel: (Fixed3, [i32; 3]),
    ) -> Result<SpawnBodyResult, EditError> {
        self.lock()
            .spawn_body(writer, prefabs, prefab, kind, pose, vel)
    }

    fn detach(
        &mut self,
        writer: &mut WorldWriter,
        cells: &[CellCoord],
        kind: u8,
    ) -> Result<DetachResult, EditError> {
        self.lock().detach(writer, cells, kind)
    }

    fn body_step(
        &mut self,
        writer: &mut WorldWriter,
        ticks: u16,
    ) -> Result<BodyStepResult, EditError> {
        self.lock().body_step(writer, ticks)
    }

    fn settle(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
    ) -> Result<SettleResult, EditError> {
        self.lock().settle(writer, body_id)
    }
}

/// Converts a rigid body's prefab and `com_local` into a `svet_entity::Model` (tiling volumes
/// wider than `MAX_EDGE = 64` into `<= 64^3` parts up to `MAX_PARTS = 32` so large detached
/// arches render seamlessly).
pub fn model_from_prefab(prefab: &Arc<Prefab>, com_local: [i64; 3]) -> Option<Arc<Model>> {
    let size = prefab.size();
    if size.iter().all(|&s| s <= MAX_EDGE) {
        let part = Part {
            volume: Arc::clone(prefab),
            parent: None,
            pivot: [
                com_local[0] as i32,
                com_local[1] as i32,
                com_local[2] as i32,
            ],
            detail: 1,
            coarse: 1,
        };
        return Model::new(vec![part]).ok().map(Arc::new);
    }
    let tiles = size.map(|s| s.div_ceil(MAX_EDGE));
    let mut parts = Vec::new();
    for tz in 0..tiles[2] {
        for ty in 0..tiles[1] {
            for tx in 0..tiles[0] {
                if parts.len() == MAX_PARTS {
                    break;
                }
                let origin = [tx * MAX_EDGE, ty * MAX_EDGE, tz * MAX_EDGE];
                let tsize = [0, 1, 2].map(|k| (size[k] - origin[k]).min(MAX_EDGE));
                let mut any = false;
                let sub = Prefab::from_fn(tsize, |[lx, ly, lz]| {
                    let m = prefab
                        .get([
                            (origin[0] + lx) as i32,
                            (origin[1] + ly) as i32,
                            (origin[2] + lz) as i32,
                        ])
                        .unwrap_or(AIR);
                    if m != AIR {
                        any = true;
                        Some(m)
                    } else {
                        None
                    }
                });
                if !any {
                    continue;
                }
                let pivot = [0, 1, 2].map(|k| (com_local[k] - i64::from(origin[k]) * 256) as i32);
                parts.push(Part {
                    volume: Arc::new(sub),
                    parent: None,
                    pivot,
                    detail: 1,
                    coarse: 1,
                });
            }
        }
    }
    if parts.is_empty() {
        return None;
    }
    Model::new(parts).ok().map(Arc::new)
}

/// One rigid body's cached GPU model, pose, pool handle and settle-grace flag.
#[derive(Clone, Debug)]
pub struct BodyVisual {
    pub entity_id: EntityId,
    pub prefab_id: u64,
    pub model: Arc<Model>,
    pub pose: Pose,
    pub handle: Option<ModelHandle>,
    /// True once the body has been removed (settled via `Op::Settle`); kept alive in
    /// `EntityMirror` until `GpuWorld::sync` finishes uploading the dirty chunks so no 1-frame
    /// air blink appears (Plan 0172 Phase 4).
    pub settling: bool,
}

/// GPU visual cache for live and settling rigid bodies from `BodyWorld`.
#[derive(Clone, Debug, Default)]
pub struct BodyVisuals {
    pub entries: BTreeMap<u32, BodyVisual>,
    pub(crate) stale: Vec<ModelHandle>,
    /// Live rigid bodies count in `BodyWorld`.
    pub total: usize,
    /// Awake rigid bodies count in `BodyWorld`.
    pub awake: usize,
    /// Sleeping `Debris` bodies count in the 128-body LRU ring.
    pub sleeping_debris: usize,
    /// Index of the next built-in prop to drop (`crate` / `boulder` cycle).
    pub next_prop: usize,
}

impl BodyVisuals {
    /// Whether no live or settling rigid body visuals exist.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Refreshes cached visuals from `world`. Any body removed by `Op::Settle` stays alive as a
    /// `settling` visual until `mirror_synced` (`GpuWorld::pending_chunks() == 0`) confirms its
    /// stamped chunks have uploaded to the GPU mirror.
    pub fn sync_from(&mut self, world: &BodyWorld, mirror_synced: bool) {
        self.total = world.bodies().len();
        self.awake = world.awake_count();
        self.sleeping_debris = world.sleeping_debris_count();

        let mut seen = BTreeMap::new();
        for b in world.bodies() {
            seen.insert(b.id.0, ());
            if let Some(vis) = self.entries.get_mut(&b.id.0)
                && vis.prefab_id == b.prefab_id
            {
                vis.settling = false;
                vis.pose.root = b.pos;
                vis.pose.root_q = b.quat_q14();
                continue;
            }
            let Some(prefab) = world.prefab_of(b.id) else {
                continue;
            };
            let Some(model) = model_from_prefab(prefab, b.com_local) else {
                continue;
            };
            let pose = Pose {
                root: b.pos,
                root_q: b.quat_q14(),
                ..Pose::rest(&model)
            };
            if let Some(old) = self.entries.insert(
                b.id.0,
                BodyVisual {
                    entity_id: body_entity_id(b.id),
                    prefab_id: b.prefab_id,
                    model,
                    pose,
                    handle: None,
                    settling: false,
                },
            ) && let Some(h) = old.handle
            {
                self.stale.push(h);
            }
        }

        // Bodies removed from `BodyWorld` (e.g. `Op::Settle`) stay alive until `mirror_synced`.
        let mut drop_ids = Vec::new();
        for (&id, vis) in &mut self.entries {
            if !seen.contains_key(&id) {
                if mirror_synced {
                    drop_ids.push(id);
                } else {
                    vis.settling = true;
                }
            }
        }
        for id in drop_ids {
            if let Some(old) = self.entries.remove(&id)
                && let Some(h) = old.handle
            {
                self.stale.push(h);
            }
        }
    }

    /// Appends rigid-body summary to the entities HUD row when any body is live.
    pub fn write_hud_suffix(&self, out: &mut String) {
        if self.total > 0 {
            let _ = write!(
                out,
                " bodies {} ({} awake, {} debris)",
                self.total, self.awake, self.sleeping_debris
            );
        }
    }
}
