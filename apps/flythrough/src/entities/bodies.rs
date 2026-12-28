//! Rigid-body prop shapes, `SharedDynamics` adapter, `WaterImpulse -> WaveImpulse` conversion,
//! and GPU visual cache for `svet-physics` bodies inside the fly-through testbed (ADR-0127,
//! ADR-0135, Plan 0172 Phase 4, Plan 0184 Phase 3).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

use svet_entity::{EntityId, MAX_EDGE, MAX_PARTS, Model, Part, Pose};
use svet_physics::{BodyId, BodyWorld, WaterImpulse};
use svet_render::{GpuRubbleSpawn, MAX_WATER_IMPULSES, ModelHandle, WaveImpulse};
use svet_world::{
    AIR, BodyStepResult, CellCoord, DetachResult, Dynamics, EditError, FIXED_ONE, Fixed3, Material,
    MaterialId, MaterialTable, Prefab, PrefabRegistry, SettleResult, SpawnBodyResult, VoxelCoord,
    WorldWriter,
};

/// Number of built-in interactive rigid-body props cycled by `KeyP`:
/// wooden crate (`600 kg/m^3`), wooden plank (`550 kg/m^3`), and stone boulder (`2600 kg/m^3`).
pub const PROP_COUNT: usize = 3;

/// Descriptor for one built-in rigid-body prop archetype (Plan 0184 Phase 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropSpec {
    pub slug: &'static str,
    pub hud_label: &'static str,
    pub density_kg_m3: u16,
}

/// Built-in prop cycle in `KeyP` drop order.
pub const PROP_SPECS: [PropSpec; PROP_COUNT] = [
    PropSpec {
        slug: "crate",
        hud_label: "wooden crate (600 kg/m^3)",
        density_kg_m3: 600,
    },
    PropSpec {
        slug: "plank",
        hud_label: "wooden plank (550 kg/m^3)",
        density_kg_m3: 550,
    },
    PropSpec {
        slug: "boulder",
        hud_label: "stone boulder (2600 kg/m^3)",
        density_kg_m3: 2600,
    },
];

/// Returns the [`PropSpec`] for `next_prop` modulo [`PROP_COUNT`].
pub fn next_prop_spec(next_prop: usize) -> PropSpec {
    PROP_SPECS[next_prop % PROP_COUNT]
}

/// High-bit tag separating physics-body `EntityId`s from `Walkers::set` entities.
const BODY_ENTITY_BIT: u32 = 0x8000_0000;

/// Visual coupling gain on displaced-volume entry/exit splashes so realistic `0.14..0.52 m^3`
/// body plunges raise bold, unmistakable concentric wave crests without clipping `WW_MAX_ETA_M`.
const BODY_SPLASH_GAIN: f32 = 2.2;

/// Visual coupling gain on lateral waterplane motion for drifting bow wakes.
const BODY_WAKE_GAIN: f32 = 2.0;

/// Maps a rigid body's [`BodyId`] to a disjoint [`EntityId`] for [`svet_render::EntityMirror`].
pub fn body_entity_id(id: BodyId) -> EntityId {
    EntityId(BODY_ENTITY_BIT | id.0)
}

/// Converts one fixed-point [`svet_physics::WaterImpulse`] (`1/256`-voxel coordinates and per-tick
/// volume/velocity at `tick_hz`) into a metric [`svet_render::WaveImpulse`] integrated over frame
/// interval `step_s` (ADR-0135, Plan 0184 Phase 3).
pub fn water_impulse_to_wave(
    imp: &WaterImpulse,
    voxel_size: f32,
    tick_hz: f32,
    step_s: f32,
) -> WaveImpulse {
    let vs = if voxel_size.is_finite() && voxel_size > 0.0 {
        voxel_size
    } else {
        0.10
    };
    let m_per_fixed = vs / (FIXED_ONE as f32);
    let dt = step_s.max(1.0 / 240.0);
    let dv_m3 = (imp.dv_sub as f32) * m_per_fixed * m_per_fixed * m_per_fixed;
    WaveImpulse {
        pos_xy_m: [
            imp.pos_xy[0] as f32 * m_per_fixed,
            imp.pos_xy[1] as f32 * m_per_fixed,
        ],
        z_surf_m: imp.z_surf as f32 * m_per_fixed,
        radius_m: (imp.radius as f32 * m_per_fixed).max(0.15),
        dv_dt_m3_s: (dv_m3 * BODY_SPLASH_GAIN) / dt,
        vel_xy_m_s: [
            imp.vel_xy[0] as f32 * m_per_fixed * tick_hz * BODY_WAKE_GAIN,
            imp.vel_xy[1] as f32 * m_per_fixed * tick_hz * BODY_WAKE_GAIN,
        ],
        _pad: 0.0,
    }
}

/// Six dedicated material rows (`2` per prop archetype: base + trim/grain/speckle) carrying exact
/// physical densities (`600`, `550`, `2600 kg/m^3`) so buoyant wooden crates (`60 %` draft),
/// metacentric wooden planks (`55 %` draft) and sinking stone boulders (`2.6x` water density)
/// behave identically across every world source.
pub fn prop_material_rows() -> [Material; 6] {
    [
        Material {
            albedo: [0.46, 0.30, 0.15],
            roughness: 0.78,
            density: 600,
            friction: 145,
            restitution: 25,
            ..Material::named("prop_crate_oak")
        },
        Material {
            albedo: [0.22, 0.14, 0.08],
            roughness: 0.72,
            density: 600,
            friction: 145,
            restitution: 25,
            ..Material::named("prop_crate_trim")
        },
        Material {
            albedo: [0.58, 0.41, 0.22],
            roughness: 0.76,
            density: 550,
            friction: 140,
            restitution: 22,
            ..Material::named("prop_plank_pine")
        },
        Material {
            albedo: [0.36, 0.24, 0.12],
            roughness: 0.76,
            density: 550,
            friction: 140,
            restitution: 22,
            ..Material::named("prop_plank_grain")
        },
        Material {
            albedo: [0.38, 0.39, 0.41],
            roughness: 0.85,
            density: 2600,
            friction: 165,
            restitution: 20,
            ..Material::named("prop_boulder_granite")
        },
        Material {
            albedo: [0.23, 0.24, 0.26],
            roughness: 0.82,
            density: 2600,
            friction: 165,
            restitution: 20,
            ..Material::named("prop_boulder_speckle")
        },
    ]
}

/// Finds an existing material row in `table` by exact `name`.
pub fn find_material_by_name(table: &MaterialTable, name: &str) -> Option<MaterialId> {
    (1..table.len() as MaterialId).find(|&id| table.get(id).is_some_and(|m| m.name == name))
}

/// Builds the three interactive prop prefabs from their 6 resolved material IDs:
/// - `wooden crate` (`8 x 8 x 8` framed oak crate, `600 kg/m^3`)
/// - `wooden plank` (`16 x 8 x 2` pine board with lengthwise grain bands, `550 kg/m^3`)
/// - `stone boulder` (`10 x 10 x 10` rounded granite boulder, `2600 kg/m^3`)
pub fn prop_prefabs_from_ids(ids: [MaterialId; 6]) -> [(PropSpec, Arc<Prefab>); PROP_COUNT] {
    let [
        crate_oak,
        crate_trim,
        plank_pine,
        plank_grain,
        boulder_base,
        boulder_speck,
    ] = ids;

    let crate_prefab = Arc::new(Prefab::from_fn([8, 8, 8], |[x, y, z]| {
        let on_x = x == 0 || x == 7;
        let on_y = y == 0 || y == 7;
        let on_z = z == 0 || z == 7;
        let edge_count = u8::from(on_x) + u8::from(on_y) + u8::from(on_z);
        if edge_count >= 2 {
            Some(crate_trim)
        } else {
            Some(crate_oak)
        }
    }));

    let plank_prefab = Arc::new(Prefab::from_fn([16, 8, 2], |[x, y, _z]| {
        let border = x == 0 || x == 15 || y == 0 || y == 7;
        if border || y == 3 {
            Some(plank_grain)
        } else {
            Some(plank_pine)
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
            Some(boulder_speck)
        } else {
            Some(boulder_base)
        }
    }));

    [
        (PROP_SPECS[0], crate_prefab),
        (PROP_SPECS[1], plank_prefab),
        (PROP_SPECS[2], boulder_prefab),
    ]
}

/// Builds the three interactive prop prefabs using existing named material rows in `table` if
/// present, or falling back to `[1, trim]` for lightweight preview/ghost rendering before any
/// prop has been spawned into the world (so previewing appends zero materials to `LogFile`).
pub fn prop_preview_prefabs(table: &MaterialTable) -> [(PropSpec, Arc<Prefab>); PROP_COUNT] {
    let fallback_trim = if table.len() > 2 { 2u16 } else { 1u16 };
    let wanted = prop_material_rows();
    let ids = std::array::from_fn(|i| {
        find_material_by_name(table, &wanted[i].name).unwrap_or(if i % 2 == 0 {
            1
        } else {
            fallback_trim
        })
    });
    prop_prefabs_from_ids(ids)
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

    fn carve_body(
        &mut self,
        writer: &mut WorldWriter,
        body_id: u32,
        shape: svet_world::Shape,
        ragged_seed: u32,
    ) -> Result<svet_world::CarveBodyResult, EditError> {
        self.lock().carve_body(writer, body_id, shape, ragged_seed)
    }

    fn raycast_body(
        &self,
        origin: Fixed3,
        dir: [i64; 3],
        max: i64,
    ) -> (Option<svet_world::log::BodyHit>, u64) {
        self.lock().raycast_with_steps(origin, dir, max)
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
    /// Index of the next built-in prop to drop (`wooden crate` / `wooden plank` / `stone boulder`).
    pub next_prop: usize,
    /// Client-side surface wave impulses queued this frame from rigid bodies, character wading /
    /// swimming, and shoreline carve/fill edits (Plan 0184 Phase 3).
    pub wave_impulses: Vec<WaveImpulse>,
    /// Tier 3 GPU micro-rubble chips queued this frame from world carves, off-grid body carves,
    /// and `BodyWorld::drain_rubble_bursts` (ADR-0138, Plan 0196 Phase 3).
    pub rubble_spawns: Vec<GpuRubbleSpawn>,
    /// Cumulative micro-rubble chips submitted to the GPU ring in this session.
    pub rubble_submitted: u64,
    /// Frames remaining before newly spawned or woken chips settle (keeps `svet-editor`
    /// redrawing smoothly while rubble is airborne/bouncing, then releases to `IDLE_HEARTBEAT`).
    pub rubble_active_frames: u16,
    /// Deterministic scatter counter for client-side carve chip bursts.
    pub rubble_seed: u32,
}

impl BodyVisuals {
    /// Queues one [`WaveImpulse`] for the current frame, bounded by [`MAX_WATER_IMPULSES`].
    pub fn push_wave_impulse(&mut self, impulse: WaveImpulse) {
        if self.wave_impulses.len() < MAX_WATER_IMPULSES {
            self.wave_impulses.push(impulse);
        }
    }

    /// Queues micro-rubble spawns for the current frame, keeping `rubble_active_frames` awake.
    pub fn push_rubble_spawns(&mut self, spawns: impl IntoIterator<Item = GpuRubbleSpawn>) {
        let before = self.rubble_spawns.len();
        self.rubble_spawns.extend(spawns);
        if self.rubble_spawns.len() > before {
            self.rubble_active_frames = crate::rubble::RUBBLE_ACTIVE_FRAMES;
        }
    }

    /// Marks resting micro-rubble as woken by a nearby world carve so `svet-editor` keeps
    /// stepping frames until undermined chips cascade and resettle.
    pub fn note_rubble_wake(&mut self) {
        if self.rubble_submitted > 0 {
            self.rubble_active_frames = crate::rubble::RUBBLE_ACTIVE_FRAMES;
        }
    }

    /// Proportionally caps queued micro-rubble spawns to [`crate::rubble::RUBBLE_FRAME_CAP`],
    /// updates `rubble_submitted`, and returns the frame's batch.
    pub fn take_rubble_spawns(&mut self) -> Vec<GpuRubbleSpawn> {
        if self.rubble_spawns.is_empty() {
            return Vec::new();
        }
        crate::rubble::cap_rubble_spawns(&mut self.rubble_spawns, crate::rubble::RUBBLE_FRAME_CAP);
        let batch = std::mem::take(&mut self.rubble_spawns);
        self.rubble_submitted = self.rubble_submitted.saturating_add(batch.len() as u64);
        self.rubble_active_frames = crate::rubble::RUBBLE_ACTIVE_FRAMES;
        batch
    }

    /// Advances the active-rubble countdown by one rendered unpaused frame.
    pub fn step_rubble_active(&mut self) {
        self.rubble_active_frames = self.rubble_active_frames.saturating_sub(1);
    }

    /// Next deterministic scatter seed for client-side carve chip bursts.
    pub fn next_rubble_seed(&mut self) -> u32 {
        let s = self.rubble_seed;
        self.rubble_seed = self.rubble_seed.wrapping_add(1);
        s
    }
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

    /// Appends rigid-body and micro-rubble summary to the entities HUD row when active.
    pub fn write_hud_suffix(&self, out: &mut String) {
        if self.total > 0 {
            let next = next_prop_spec(self.next_prop).hud_label;
            let _ = write!(
                out,
                " bodies {} ({} awake, {} debris, next {next})",
                self.total, self.awake, self.sleeping_debris
            );
        }
        if self.rubble_submitted > 0 {
            let _ = write!(out, " rubble {}", self.rubble_submitted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svet_physics::BodyKind;

    #[test]
    fn prop_cycle_exposes_hud_labeled_crate_plank_and_boulder_densities() {
        assert_eq!(PROP_COUNT, 3);
        assert_eq!(
            PROP_SPECS.map(|s| (s.hud_label, s.density_kg_m3)),
            [
                ("wooden crate (600 kg/m^3)", 600),
                ("wooden plank (550 kg/m^3)", 550),
                ("stone boulder (2600 kg/m^3)", 2600),
            ]
        );
        assert_eq!(next_prop_spec(3), PROP_SPECS[0]);

        let mut table = MaterialTable::new();
        let rows = prop_material_rows();
        let ids = rows.map(|m| table.push(m));
        let prefabs = prop_prefabs_from_ids(ids);
        let mut bw = BodyWorld::default();
        for (spec, prefab) in prefabs {
            let id = bw
                .spawn(
                    BodyKind::Prop,
                    Arc::clone(&prefab),
                    &table,
                    Fixed3([0, 0, 0]),
                    svet_physics::QUAT_Q30_IDENTITY,
                )
                .expect("spawned prop id");
            let body = bw.get(id).expect("spawned prop");
            let [sx, sy, sz] = prefab.size();
            let mut voxels = 0i64;
            for z in 0..(sz as i32) {
                for y in 0..(sy as i32) {
                    for x in 0..(sx as i32) {
                        if prefab.get([x, y, z]).unwrap_or(AIR) != AIR {
                            voxels += 1;
                        }
                    }
                }
            }
            let expected_mass = voxels * i64::from(spec.density_kg_m3);
            assert_eq!(
                body.mass, expected_mass,
                "{}: mass must match {} kg/m^3 across {voxels} voxels",
                spec.hud_label, spec.density_kg_m3
            );
        }
    }

    #[test]
    fn water_impulse_converts_fixed_point_splash_and_wake_to_meters() {
        let imp = WaterImpulse {
            body_id: BodyId(1),
            pos_xy: [10 * FIXED_ONE, -20 * FIXED_ONE],
            z_surf: 40 * FIXED_ONE,
            radius: 5 * FIXED_ONE,
            dv_sub: 64 * FIXED_ONE * FIXED_ONE * FIXED_ONE,
            vel_xy: [128, -64],
        };
        let wave = water_impulse_to_wave(&imp, 0.10, 60.0, 1.0 / 60.0);
        assert!((wave.pos_xy_m[0] - 1.0).abs() < 1e-5);
        assert!((wave.pos_xy_m[1] + 2.0).abs() < 1e-5);
        assert!((wave.z_surf_m - 4.0).abs() < 1e-5);
        assert!((wave.radius_m - 0.5).abs() < 1e-5);
        // 64 voxels at 0.10 m = 0.064 m^3 over 1/60 s * 1.35 gain = 5.184 m^3/s.
        assert!((wave.dv_dt_m3_s - 0.064 * 60.0 * BODY_SPLASH_GAIN).abs() < 1e-3);
        // 128 fixed/tick = 0.5 vox/tick = 3.0 m/s * 1.5 gain = 4.5 m/s.
        assert!((wave.vel_xy_m_s[0] - 3.0 * BODY_WAKE_GAIN).abs() < 1e-4);
        assert!((wave.vel_xy_m_s[1] + 1.5 * BODY_WAKE_GAIN).abs() < 1e-4);
    }
}
