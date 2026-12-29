//! The fly-through's list of analytic lights (`svet_render::Light`, ADR-0044): `1` drops one at
//! the looked-at point, `2` carries the newest in front of the camera, `3` cycles the picked
//! colour and recolours the newest, `6` fires one along the view ray, `4` removes the newest,
//! `5` flips the newest's bounce flag;
//! drops and shots take the picked colour; `--lights N` starts with a ring; `--beacon-lights N`
//! puts the `N` nearest beacon veins' lights (`crate::beacons`) ahead of them. The run hands
//! [`TestLights::list`] to the frame every frame (`Frame::set_lights`). Not the mirror's light
//! samples (`--light-radius`, the emissive voxels' candidates).

use std::fmt::Write as _;
use std::sync::Arc;
use svet_entity::{Model, Part};
use svet_render::{Light, MAX_LIGHTS};
use svet_world::{FIXED_ONE, Material, MaterialId, Prefab};

/// Participating-media volume kind placeable from the belt, `svet-editor`, or `media`
/// protocol verb (`ADR-0133`, `Plan 0181` Phase 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPlaceKind {
    /// Axis-aligned volumetric fog box (`SHAPE_BOX`).
    FogBox,
    /// Rising buoyant smoke plume without flame emission (`peak_temp_k = 0`).
    SmokePlume,
    /// Planck blackbody fire plume with rising dark smoke and optional coupled light.
    FirePlume,
}

impl MediaPlaceKind {
    /// All placeable media kinds in picker order.
    pub const ALL: [Self; 3] = [Self::FogBox, Self::SmokePlume, Self::FirePlume];

    /// Human-readable label shown in menus, belt and editor placement strip.
    pub const fn name(self) -> &'static str {
        match self {
            Self::FogBox => "Fog Box",
            Self::SmokePlume => "Smoke Plume",
            Self::FirePlume => "Fire Plume",
        }
    }

    /// Compact protocol kind token used by `media\tadd` and `media\tlist`.
    pub const fn protocol_kind(self) -> &'static str {
        match self {
            Self::FogBox => "fog",
            Self::SmokePlume => "smoke",
            Self::FirePlume => "fire",
        }
    }

    /// Parses protocol or display text (`fog`, `Fog Box`, `smoke`, `Smoke Plume`, `fire`,
    /// `Fire Plume`).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "fog" | "fog box" | "fog_box" | "fogbox" => Some(Self::FogBox),
            "smoke" | "smoke plume" | "smoke_plume" | "smokeplume" => Some(Self::SmokePlume),
            "fire" | "fire plume" | "fire_plume" | "fireplume" => Some(Self::FirePlume),
            _ => None,
        }
    }
}

/// One live user/editor-placed volumetric media volume (`ADR-0133`, `Plan 0181` Phase 3).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedMedia {
    pub id: u32,
    pub kind: MediaPlaceKind,
    /// Physical-metre anchor: box center for `FogBox`, plume base center for `SmokePlume` /
    /// `FirePlume`.
    pub center_m: [f32; 3],
    pub density: f32,
    pub albedo: [f32; 3],
    pub peak_temp_k: f32,
    pub buoyancy: f32,
    pub radius: f32,
    pub height: f32,
    pub coupled_light: f32,
}

impl PlacedMedia {
    /// Default physical parameters for placing `kind` at `center_m`.
    pub fn new(id: u32, kind: MediaPlaceKind, center_m: [f32; 3]) -> Self {
        let center_m = center_m.map(|c| if c.is_finite() { c } else { 0.0 });
        match kind {
            MediaPlaceKind::FogBox => Self {
                id,
                kind,
                center_m,
                density: 0.28,
                albedo: [0.85, 0.88, 0.92],
                peak_temp_k: 0.0,
                buoyancy: 0.0,
                radius: 1.5,
                height: 2.0,
                coupled_light: 0.0,
            },
            MediaPlaceKind::SmokePlume => Self {
                id,
                kind,
                center_m,
                density: 1.15,
                albedo: [0.06, 0.06, 0.065],
                peak_temp_k: 0.0,
                buoyancy: 1.40,
                radius: 0.40,
                height: 4.0,
                coupled_light: 0.0,
            },
            MediaPlaceKind::FirePlume => Self {
                id,
                kind,
                center_m,
                density: 1.25,
                albedo: [0.05, 0.05, 0.055],
                peak_temp_k: 2900.0,
                buoyancy: 1.65,
                radius: 0.36,
                height: 4.4,
                coupled_light: 180.0,
            },
        }
    }

    /// Samples this volume (and optional coupled light) at `t_s` for `voxel_size`.
    pub fn sample(&self, t_s: f32, voxel_size: f32) -> (svet_render::MediaVolume, Option<Light>) {
        let vs = if voxel_size.is_finite() && voxel_size > 0.0 {
            voxel_size
        } else {
            svet_world::World::DEFAULT_VOXEL_SIZE
        };
        match self.kind {
            MediaPlaceKind::FogBox => {
                let mut vol = svet_render::MediaVolume::box_volume(
                    self.center_m,
                    [self.radius, self.radius, 0.5 * self.height],
                    self.density,
                );
                vol.albedo = self.albedo;
                vol.noise_amp = 0.35;
                vol.noise_scale_m = (self.radius * 1.1).clamp(0.4, 4.0);
                vol.velocity_m_s = [0.0, 0.0, self.buoyancy];
                let light = (self.coupled_light > 0.0).then(|| {
                    let s = svet_world::World::DEFAULT_VOXEL_SIZE / vs;
                    Light {
                        color: self.albedo,
                        flags: Light::ON | Light::SHADOWS | Light::BOUNCE,
                        ..Light::point(self.center_m.map(|c| c / vs), self.coupled_light * s * s)
                    }
                });
                (vol, light)
            }
            MediaPlaceKind::SmokePlume | MediaPlaceKind::FirePlume => {
                let emitter = svet_runtime::media::ThermalEmitter {
                    seed: self.id.wrapping_mul(2_654_435_761) ^ 0x51A7,
                    base_m: self.center_m,
                    radius_m: self.radius,
                    height_m: self.height,
                    peak_temp_k: self.peak_temp_k,
                    smoke_density: self.density,
                    buoyancy_m_s: self.buoyancy,
                    wind_m_s: [0.35, 0.14, 0.0],
                    light_intensity: self.coupled_light,
                    light_bounce: true,
                };
                let mut s = emitter.sample_for(t_s, vs);
                s.volume.albedo = self.albedo;
                (s.volume, s.light)
            }
        }
    }

    /// Encodes this volume as one `media` protocol line (`media\t<id>\t<kind>\t...`).
    pub fn protocol_row(&self) -> String {
        format!(
            "media\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3},{:.3},{:.3}\t{:.1}\t{:.3}\t{:.3}\t{:.3}\t{:.1}",
            self.id,
            self.kind.protocol_kind(),
            self.center_m[0],
            self.center_m[1],
            self.center_m[2],
            self.density,
            self.albedo[0],
            self.albedo[1],
            self.albedo[2],
            self.peak_temp_k,
            self.buoyancy,
            self.radius,
            self.height,
            self.coupled_light,
        )
    }
}

/// Live list of user/editor-placed media volumes capped at `MAX_MEDIA_VOLUMES` (`32`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedMediaList {
    pub items: Vec<PlacedMedia>,
    pub next_id: u32,
    pub placing: Option<MediaPlaceKind>,
}

impl Default for PlacedMediaList {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            placing: None,
        }
    }
}

impl PlacedMediaList {
    /// Adds a new live media volume of `kind` at `pos_m`, refusing past `MAX_MEDIA_VOLUMES`.
    pub fn add(
        &mut self,
        kind: MediaPlaceKind,
        pos_m: [f32; 3],
    ) -> Result<&mut PlacedMedia, String> {
        if self.items.len() >= svet_render::MAX_MEDIA_VOLUMES {
            return Err(format!(
                "media: limit of {} volumes reached",
                svet_render::MAX_MEDIA_VOLUMES
            ));
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.items.push(PlacedMedia::new(id, kind, pos_m));
        Ok(self.items.last_mut().expect("just pushed"))
    }

    /// Moves live volume `id` to `pos_m` (metres).
    pub fn move_id(&mut self, id: u32, pos_m: [f32; 3]) -> Result<&PlacedMedia, String> {
        let item = self
            .items
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or_else(|| format!("no media volume \"{id}\""))?;
        item.center_m = pos_m.map(|c| if c.is_finite() { c } else { 0.0 });
        Ok(item)
    }

    /// Mutates one parameter (`density`, `albedo`, `peak_temp_k`, `buoyancy`, `radius`, `height`,
    /// `coupled_light`, `kind`) on live volume `id`.
    pub fn set_field(&mut self, id: u32, key: &str, val: &str) -> Result<&PlacedMedia, String> {
        let item = self
            .items
            .iter_mut()
            .find(|v| v.id == id)
            .ok_or_else(|| format!("no media volume \"{id}\""))?;
        let parse_f32 = |s: &str| {
            s.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("invalid number \"{s}\" for {key}"))
        };
        match key.trim().to_ascii_lowercase().as_str() {
            "density" => item.density = parse_f32(val)?.clamp(0.0, 20.0),
            "albedo" => {
                let parts: Vec<&str> = val.split(',').collect();
                if parts.len() == 3 {
                    item.albedo = [
                        parse_f32(parts[0])?.clamp(0.0, 1.0),
                        parse_f32(parts[1])?.clamp(0.0, 1.0),
                        parse_f32(parts[2])?.clamp(0.0, 1.0),
                    ];
                } else if parts.len() == 1 {
                    let g = parse_f32(parts[0])?.clamp(0.0, 1.0);
                    item.albedo = [g, g, g];
                } else {
                    return Err(format!(
                        "invalid albedo \"{val}\"; expected r,g,b or scalar"
                    ));
                }
            }
            "peak_temp_k" | "temp" | "temperature" => {
                item.peak_temp_k = parse_f32(val)?.clamp(0.0, svet_render::MediaVolume::MAX_TEMP_K);
            }
            "buoyancy" | "buoyancy_m_s" => {
                item.buoyancy =
                    parse_f32(val)?.clamp(0.0, svet_render::MediaVolume::MAX_BUOYANCY_M_S);
            }
            "radius" | "radius_m" => item.radius = parse_f32(val)?.clamp(0.05, 64.0),
            "height" | "height_m" => item.height = parse_f32(val)?.clamp(0.10, 64.0),
            "coupled_light" | "light" => {
                item.coupled_light = match val.trim().to_ascii_lowercase().as_str() {
                    "off" | "false" => 0.0,
                    "on" | "true" => 180.0,
                    _ => parse_f32(val)?.clamp(0.0, 5000.0),
                };
            }
            "kind" => {
                let kind = MediaPlaceKind::parse(val)
                    .ok_or_else(|| format!("unknown media kind \"{val}\""))?;
                item.kind = kind;
            }
            other => {
                return Err(format!(
                    "unknown media field \"{other}\"; use density, albedo, peak_temp_k, buoyancy, radius, height, coupled_light"
                ));
            }
        }
        Ok(item)
    }

    /// Removes live volume `id`.
    pub fn remove(&mut self, id: u32) -> Result<PlacedMedia, String> {
        let pos = self
            .items
            .iter()
            .position(|v| v.id == id)
            .ok_or_else(|| format!("no media volume \"{id}\""))?;
        Ok(self.items.remove(pos))
    }

    /// Samples all live volumes and their coupled lights at `t_s` for `voxel_size`.
    pub fn sample_all(
        &self,
        t_s: f32,
        voxel_size: f32,
    ) -> (Vec<svet_render::MediaVolume>, Vec<Light>) {
        let mut volumes = Vec::with_capacity(self.items.len());
        let mut lights = Vec::new();
        for item in &self.items {
            let (v, l) = item.sample(t_s, voxel_size);
            volumes.push(v);
            if let Some(light) = l {
                lights.push(light);
            }
        }
        (volumes, lights)
    }
}

/// Which kind of light wall/surface placement creates (Plan 0170 Phase 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightPlaceKind {
    /// Dynamic analytic `svet_render::Light` (editable/selectable in Scene Hierarchy).
    #[default]
    Analytic,
    /// Stamped compact emissive voxel lamp entering `bake::Store` immediately on the wall.
    VoxelLamp,
}

impl LightPlaceKind {
    /// Human-readable label shown in menus and inspector dropdowns.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Analytic => "analytic point light",
            Self::VoxelLamp => "emissive voxel lamp",
        }
    }

    /// Parses user/protocol text (`analytic`, `analytic point light`, `voxel lamp`, etc.).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "analytic" | "analytic point light" | "point" | "point light" => Some(Self::Analytic),
            "voxel" | "voxel lamp" | "emissive" | "emissive voxel lamp" | "lamp" => {
                Some(Self::VoxelLamp)
            }
            _ => None,
        }
    }
}

/// Computes the aimed placement point and outward normal on a hit surface (or [`MISS_DROP`]
/// ahead when the ray misses).
pub fn aim_surface(
    eye: [f32; 3],
    fwd: [f32; 3],
    hit: Option<(f32, [f32; 3])>,
    gap: f32,
) -> ([f32; 3], [f32; 3]) {
    aim_surface_at(eye, fwd, hit, gap, MISS_DROP)
}

/// As [`aim_surface`], placing a miss `miss_drop` voxels ahead.
pub fn aim_surface_at(
    eye: [f32; 3],
    fwd: [f32; 3],
    hit: Option<(f32, [f32; 3])>,
    gap: f32,
    miss_drop: f32,
) -> ([f32; 3], [f32; 3]) {
    match hit {
        Some((t, n)) => (add(add(eye, fwd, t), n, gap), n),
        None => (add(eye, fwd, miss_drop), [-fwd[0], -fwd[1], -fwd[2]]),
    }
}

/// Material row for a stamped emissive voxel lamp in `color_name` / `rgb`.
pub fn lamp_material(color_name: &str, rgb: [f32; 3]) -> Material {
    Material {
        albedo: rgb,
        roughness: 0.2,
        emission: rgb.map(|c| c * 6.0),
        ..Material::named(format!("voxel_lamp_{color_name}"))
    }
}

/// Compact 3x3x3 chamfered emissive voxel lamp prefab (27 - 8 corners = 19 solid voxels).
pub fn lamp_prefab(mat: MaterialId) -> Prefab {
    Prefab::from_fn([3, 3, 3], |[x, y, z]| {
        let edges = usize::from(x != 1) + usize::from(y != 1) + usize::from(z != 1);
        (edges < 3).then_some(mat)
    })
}

/// Glowing 3x3x3 chamfered voxel lamp core centered inside a 5x5x5 wireframe bounding box
/// (root at box minimum corner `center - [2, 2, 2]`, Plan 0170 Phase 2).
pub fn lamp_ghost_model(core_mat: MaterialId, wire_mat: MaterialId) -> Model {
    let core = Part {
        volume: Arc::new(lamp_prefab(core_mat)),
        parent: None,
        pivot: [-256, -256, -256],
        detail: 1,
        coarse: 1,
    };
    let mut parts = vec![core];
    parts.extend(
        crate::structures::frame_model([5, 5, 5], wire_mat)
            .parts()
            .iter()
            .cloned(),
    );
    Model::new(parts).expect("lamp ghost fits a model")
}

/// Voxel sphere ghost matching the carve brush radius (`dig_radius` in fixed point, capped to
/// entity `MAX_EDGE`) for the semi-transparent red carve silhouette (Plan 0170 Phase 2).
pub fn carve_ghost_model(radius_fixed: i64, mat: MaterialId) -> (Model, i32) {
    let r = ((radius_fixed.max(FIXED_ONE) + FIXED_ONE / 2) / FIXED_ONE).clamp(1, 20) as i32;
    let side = (2 * r + 1) as u32;
    let r2 = r * r;
    let vol = Prefab::from_fn([side; 3], |[x, y, z]| {
        let dx = x as i32 - r;
        let dy = y as i32 - r;
        let dz = z as i32 - r;
        (dx * dx + dy * dy + dz * dz <= r2).then_some(mat)
    });
    let model = Model::new(vec![Part {
        volume: Arc::new(vol),
        parent: None,
        pivot: [0; 3],
        detail: 1,
        coarse: 1,
    }])
    .expect("carve ghost fits a model");
    (model, r)
}

/// Converts `site`'s integer castle brazier/torch anchors into physical-metre
/// [`svet_runtime::media::ThermalEmitter`] entries (`ADR-0133`, `Plan 0181` Phase 2).
pub fn castle_thermal_emitters(
    site: &crate::castle::Site,
    voxel_size: f32,
) -> Vec<svet_runtime::media::ThermalEmitter> {
    let vs = if voxel_size.is_finite() && voxel_size > 0.0 {
        voxel_size
    } else {
        svet_world::World::DEFAULT_VOXEL_SIZE
    };
    site.brazier_world_anchors()
        .into_iter()
        .map(|(world_vox, kind, seed)| {
            let base_m = world_vox.map(|v| v as f32 * vs);
            match kind {
                crate::castle::BrazierKind::CourtyardBrazier => {
                    svet_runtime::media::ThermalEmitter {
                        seed,
                        base_m,
                        radius_m: 0.34,
                        height_m: 4.6,
                        peak_temp_k: 2950.0,
                        smoke_density: 1.35,
                        buoyancy_m_s: 1.65,
                        wind_m_s: [0.24, 0.09, 0.0],
                        light_intensity: 180.0,
                        light_bounce: true,
                    }
                }
                crate::castle::BrazierKind::GateTorch => svet_runtime::media::ThermalEmitter {
                    seed,
                    base_m,
                    radius_m: 0.20,
                    height_m: 2.6,
                    peak_temp_k: 2750.0,
                    smoke_density: 0.90,
                    buoyancy_m_s: 1.40,
                    wind_m_s: [0.20, 0.08, 0.0],
                    light_intensity: 115.0,
                    light_bounce: false,
                },
            }
        })
        .collect()
}

/// Default scene thermal emitters for `mode` and optional `--castle` site: castle courtyard
/// braziers/torches when `castle_site` is set, or a glowing cave vent in the spawn cavern
/// pocket under `--source cave` (`Plan 0181` Phase 2).
pub fn scene_thermal_emitters(
    mode: crate::cli::RunMode,
    castle_site: Option<&crate::castle::Site>,
    voxel_size: f32,
) -> Vec<svet_runtime::media::ThermalEmitter> {
    if let Some(site) = castle_site {
        return castle_thermal_emitters(site, voxel_size);
    }
    if mode == crate::cli::RunMode::Cave {
        let vs = if voxel_size.is_finite() && voxel_size > 0.0 {
            voxel_size
        } else {
            svet_world::World::DEFAULT_VOXEL_SIZE
        };
        let s = crate::cave::UNBOUNDED_SPAWN.0;
        return vec![svet_runtime::media::ThermalEmitter {
            seed: 301,
            base_m: [
                (s[0] as f32 + 20.0) * vs,
                s[1] as f32 * vs,
                (s[2] as f32 - 18.0) * vs,
            ],
            radius_m: 0.36,
            height_m: 3.8,
            peak_temp_k: 2800.0,
            smoke_density: 1.15,
            buoyancy_m_s: 1.55,
            wind_m_s: [0.10, 0.06, 0.0],
            light_intensity: 165.0,
            light_bounce: true,
        }];
    }
    Vec::new()
}

/// A dropped or fired light's intensity (owner, 2026-11-14: half the headlamp's 1200), reaching
/// 77.5 voxels at the default light floor.
pub const DROP_INTENSITY: f32 = 600.0;

/// `--lights N`'s ring lights' intensity.
pub const RING_INTENSITY: f32 = 600.0;

/// `--lights N`'s ring radius in voxels (3 m).
pub const RING_RADIUS: f32 = 30.0;

/// A dropped light sits this many voxels off the surface along its normal, and a shot stops
/// this short of the first surface on its ray.
pub const SURFACE_GAP: f32 = 2.0;

/// A drop whose ray hits nothing within reach lands this many voxels ahead.
pub const MISS_DROP: f32 = 20.0;

/// A shot's speed in voxels a second (20 m/s).
pub const SHOT_SPEED: f32 = 200.0;

/// A shot that hits nothing stops after this many voxels.
pub const SHOT_RANGE: f32 = 400.0;

/// The carried light sits this far ahead of the eye (2 m) and this far below it (0.3 m).
pub const CARRY_AHEAD: f32 = 20.0;
pub const CARRY_DOWN: f32 = 3.0;

/// The line a drop or a shot into a full list prints.
pub const FULL_LINE: &str =
    "lights: the list is full (Plan 0058: 16 slots, the headlamp's among them while it is on)";

/// The colours `3` cycles through, in order, with their names: white first.
pub const COLORS: [(&str, [f32; 3]); 5] = [
    ("white", [1.0, 1.0, 1.0]),
    ("warm", [1.0, 0.7, 0.4]),
    ("red", [1.0, 0.0, 0.0]),
    ("green", [0.0, 1.0, 0.0]),
    ("blue", [0.0, 0.0, 1.0]),
];

/// A shot's flight: its unit direction and the voxels it has left to travel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub dir: [f32; 3],
    pub left: f32,
}

/// One light of the testbed's list, and its flight while it flies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestLight {
    pub light: Light,
    pub flight: Option<Flight>,
}

/// The testbed's lights, oldest first, whether the newest is carried, and the picked colour
/// (an index into [`COLORS`]) that drops and shots take; the beacon scan whose lights go
/// first while `--beacon-lights` asks for them. Distances and inverse-square intensities scale
/// with `voxel_size` (`0.10 m` default, Plan 0176).
#[derive(Clone, Debug, PartialEq)]
pub struct TestLights {
    pub lights: Vec<TestLight>,
    pub carry: bool,
    pub color: usize,
    pub beacons: Option<crate::beacons::Beacons>,
    pub voxel_size: f32,
    /// Live user/editor-placed participating-media volumes (`media` protocol verb, Plan 0181).
    pub media: PlacedMediaList,
}

impl Default for TestLights {
    fn default() -> Self {
        Self {
            lights: Vec::new(),
            carry: false,
            color: 0,
            beacons: None,
            voxel_size: svet_world::World::DEFAULT_VOXEL_SIZE,
            media: PlacedMediaList::default(),
        }
    }
}

fn add(a: [f32; 3], b: [f32; 3], s: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + b[k] * s)
}

fn scale_for(voxel_size: f32) -> f32 {
    let v = if voxel_size.is_finite() && voxel_size > 0.0 {
        voxel_size
    } else {
        svet_world::World::DEFAULT_VOXEL_SIZE
    };
    svet_world::World::DEFAULT_VOXEL_SIZE / v
}

impl TestLights {
    /// `n` white lights of [`RING_INTENSITY`] on a horizontal ring of [`RING_RADIUS`] around
    /// `center` (the spawn's eye) at `0.10 m` voxels.
    pub fn ring(n: u32, center: [f32; 3]) -> Self {
        Self::ring_for(n, center, svet_world::World::DEFAULT_VOXEL_SIZE)
    }

    /// As [`Self::ring`], scaled for a world whose voxels are `voxel_size` metres on an edge:
    /// ring radius scales by `0.10 / voxel_size` and intensity by `(0.10 / voxel_size)^2`.
    pub fn ring_for(n: u32, center: [f32; 3], voxel_size: f32) -> Self {
        let s = scale_for(voxel_size);
        let radius = RING_RADIUS * s;
        let intensity = RING_INTENSITY * s * s;
        let lights = (0..n)
            .map(|i| {
                let a = std::f32::consts::TAU * i as f32 / n as f32;
                let pos = [
                    center[0] + radius * a.cos(),
                    center[1] + radius * a.sin(),
                    center[2],
                ];
                TestLight {
                    light: Light::point(pos, intensity),
                    flight: None,
                }
            })
            .collect();
        Self {
            lights,
            carry: false,
            color: 0,
            beacons: None,
            voxel_size: if voxel_size.is_finite() && voxel_size > 0.0 {
                voxel_size
            } else {
                svet_world::World::DEFAULT_VOXEL_SIZE
            },
            media: PlacedMediaList::default(),
        }
    }

    /// Sets the world's voxel edge in metres for future drops, shots and carry offsets.
    pub fn with_voxel_size(mut self, voxel_size: f32) -> Self {
        if voxel_size.is_finite() && voxel_size > 0.0 {
            self.voxel_size = voxel_size;
        }
        self
    }

    fn scale(&self) -> f32 {
        scale_for(self.voxel_size)
    }

    /// Dropped/fired light intensity in voxel-squared units (`DROP_INTENSITY * (0.10 / voxel_size)^2`).
    pub fn drop_intensity(&self) -> f32 {
        let s = self.scale();
        DROP_INTENSITY * s * s
    }

    /// Surface stand-off gap in voxels (`0.2 m`).
    pub fn surface_gap(&self) -> f32 {
        SURFACE_GAP * self.scale()
    }

    /// Miss drop distance ahead of eye in voxels (`2.0 m`).
    pub fn miss_drop(&self) -> f32 {
        MISS_DROP * self.scale()
    }

    /// Fired light speed in voxels per second (`20 m/s`).
    pub fn shot_speed(&self) -> f32 {
        SHOT_SPEED * self.scale()
    }

    /// Fired light maximum travel distance in voxels (`40 m`).
    pub fn shot_range(&self) -> f32 {
        SHOT_RANGE * self.scale()
    }

    /// The picked colour's name and value.
    pub fn picked(&self) -> (&'static str, [f32; 3]) {
        COLORS[self.color % COLORS.len()]
    }

    /// `3`: the next colour of [`COLORS`] is picked, and the newest light (in flight or
    /// still) takes it. Returns its name.
    pub fn cycle_color(&mut self) -> &'static str {
        self.color = (self.color + 1) % COLORS.len();
        let (name, c) = self.picked();
        if let Some(l) = self.lights.last_mut() {
            l.light.color = c;
        }
        name
    }

    /// A point light of the picked colour at `pos` of [`Self::drop_intensity`].
    fn colored(&self, pos: [f32; 3]) -> Light {
        Light {
            color: self.picked().1,
            ..Light::point(pos, self.drop_intensity())
        }
    }

    /// The lights the frame shades beside the headlamp: fifteen while it is on, sixteen while
    /// off.
    pub fn cap(lamp: bool) -> usize {
        MAX_LIGHTS - usize::from(lamp)
    }

    /// The beacons' lights in the list now.
    pub fn beacon_count(&self) -> usize {
        self.beacons.as_ref().map_or(0, |b| b.list.len())
    }

    /// The lights in flight.
    pub fn in_flight(&self) -> usize {
        self.lights.iter().filter(|l| l.flight.is_some()).count()
    }

    fn push(&mut self, lamp: bool, l: TestLight) -> Result<(), &'static str> {
        if self.lights.len() + self.beacon_count() >= Self::cap(lamp) {
            return Err(FULL_LINE);
        }
        self.lights.push(l);
        Ok(())
    }

    /// `1`: a point light of the picked colour and [`DROP_INTENSITY`] at the looked-at hit, `hit` its distance
    /// along `fwd` from `eye` in voxels and its surface normal, [`SURFACE_GAP`] off the
    /// surface; [`MISS_DROP`] ahead with no hit. Refused when the list is full.
    pub fn drop_at(
        &mut self,
        lamp: bool,
        eye: [f32; 3],
        fwd: [f32; 3],
        hit: Option<(f32, [f32; 3])>,
    ) -> Result<(), &'static str> {
        let pos = match hit {
            Some((t, n)) => add(add(eye, fwd, t), n, self.surface_gap()),
            None => add(eye, fwd, self.miss_drop()),
        };
        let light = self.colored(pos);
        self.push(
            lamp,
            TestLight {
                light,
                flight: None,
            },
        )
    }

    /// `6`: a point light of the picked colour and [`Self::drop_intensity`] leaving `eye` along
    /// `fwd` at [`Self::shot_speed`], to stop [`Self::surface_gap`] short of the first surface,
    /// `hit_t` voxels along the ray (cast once, now), or after [`Self::shot_range`]. Its bounce
    /// flag is clear. Refused when the list is full.
    pub fn fire(
        &mut self,
        lamp: bool,
        eye: [f32; 3],
        fwd: [f32; 3],
        hit_t: Option<f32>,
    ) -> Result<(), &'static str> {
        let gap = self.surface_gap();
        let left = hit_t.map_or(self.shot_range(), |t| (t - gap).max(0.0));
        let light = self.colored(eye);
        self.push(
            lamp,
            TestLight {
                light,
                flight: Some(Flight { dir: fwd, left }),
            },
        )
    }

    /// `2`: carry the newest light (ending its flight), or set it down where it is. Carry
    /// switched on over an empty list takes the next light added.
    pub fn toggle_carry(&mut self) {
        self.carry = !self.carry;
        if self.carry
            && let Some(l) = self.lights.last_mut()
        {
            l.flight = None;
        }
    }

    /// `5`: flips the newest light's [`Light::BOUNCE`] flag (in flight or still), so it feeds
    /// the probe channel while the lamp's bounce is on. Returns the flag, `None` over an
    /// empty list.
    pub fn toggle_bounce(&mut self) -> Option<bool> {
        let l = self.lights.last_mut()?;
        l.light.flags ^= Light::BOUNCE;
        Some(l.light.flags & Light::BOUNCE != 0)
    }

    /// The lights with [`Light::BOUNCE`] set.
    pub fn bouncing(&self) -> usize {
        self.lights
            .iter()
            .filter(|l| l.light.flags & Light::BOUNCE != 0)
            .count()
    }

    /// `4`: removes the newest light; carry ends with it.
    pub fn remove_newest(&mut self) {
        self.lights.pop();
        self.carry = false;
    }

    /// One frame of `dt` seconds: each flight advances by [`SHOT_SPEED`] `dt` up to its stop;
    /// a carried light sits [`CARRY_AHEAD`] along `fwd` and [`CARRY_DOWN`] along `-up` from
    /// `eye`.
    pub fn step(&mut self, dt: f32, eye: [f32; 3], fwd: [f32; 3], up: [f32; 3]) {
        let shot_speed = self.shot_speed();
        let carry_ahead = CARRY_AHEAD * self.scale();
        let carry_down = CARRY_DOWN * self.scale();
        for l in &mut self.lights {
            if let Some(f) = l.flight.as_mut() {
                let go = (shot_speed * dt).min(f.left);
                l.light.pos = add(l.light.pos, f.dir, go);
                f.left -= go;
                if f.left <= 0.0 {
                    l.flight = None;
                }
            }
        }
        if self.carry
            && let Some(l) = self.lights.last_mut()
        {
            l.light.pos = add(add(eye, fwd, carry_ahead), up, -carry_down);
        }
    }

    /// The lights as the frame takes them: the beacons' nearest first, then the testbed's
    /// oldest first.
    pub fn list(&self) -> Vec<Light> {
        let mut out = self
            .beacons
            .as_ref()
            .map(crate::beacons::Beacons::lights)
            .unwrap_or_default();
        out.extend(self.lights.iter().map(|l| l.light));
        out
    }

    /// The list lights the frame shades beside the headlamp under its light cap of `slots`
    /// slots, the headlamp's included (`svet_render::Frame::set_light_cap`): at most
    /// [`TestLights::cap`].
    pub fn shaded_cap(lamp: bool, slots: u32) -> usize {
        Self::cap(lamp).min((slots as usize).saturating_sub(usize::from(lamp)))
    }

    /// The `lights` row: `lights <n>/<slots> [bounce *..] [carry] [fly <m>] over <k> colour
    /// <name>`, `n` the lights shaded with the headlamp counted while it is on, `slots` the
    /// frame's light cap, one `*` for each list light flagged to bounce, `m` those in flight,
    /// `k` those past the cap, `name` the picked colour.
    pub fn write_row(&self, lamp: bool, slots: u32, out: &mut String) {
        let cap = Self::shaded_cap(lamp, slots);
        let n = self.lights.len() + self.beacon_count();
        let shaded = n.min(cap) + usize::from(lamp);
        let _ = write!(out, "lights {shaded}/{slots}");
        let b = self.bouncing();
        if b > 0 {
            let _ = write!(out, " bounce {}", "*".repeat(b));
        }
        if self.carry {
            out.push_str(" carry");
        }
        let fly = self.in_flight();
        if fly > 0 {
            let _ = write!(out, " fly {fly}");
        }
        let _ = write!(
            out,
            " over {} colour {}",
            n.saturating_sub(cap),
            self.picked().0
        );
    }

    /// The banner's count, `lights <n>/<slots>`, as [`TestLights::write_row`] counts it.
    pub fn count_words(&self, lamp: bool, slots: u32) -> String {
        let n = self.lights.len() + self.beacon_count();
        let shaded = n.min(Self::shaded_cap(lamp, slots)) + usize::from(lamp);
        format!("lights {shaded}/{slots}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_sits_off_the_surface_and_a_miss_lands_ahead() {
        let mut l = TestLights::default();
        l.drop_at(
            false,
            [0.0; 3],
            [1.0, 0.0, 0.0],
            Some((10.0, [-1.0, 0.0, 0.0])),
        )
        .unwrap();
        assert_eq!(l.lights[0].light.pos, [8.0, 0.0, 0.0]);
        l.drop_at(false, [0.0; 3], [0.0, 1.0, 0.0], None).unwrap();
        assert_eq!(l.lights[1].light.pos, [0.0, MISS_DROP, 0.0]);
        assert_eq!(l.lights[1].light.intensity, DROP_INTENSITY);
        assert_eq!(l.lights[1].light.flags & Light::BOUNCE, 0);
    }

    /// Owner, 2026-11-14: drops and shots at 600, the ring's intensity.
    #[test]
    fn a_drop_and_a_shot_take_intensity_600() {
        let mut l = TestLights::default();
        l.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.lights[0].light.intensity, 600.0);
        assert_eq!(l.lights[1].light.intensity, 600.0);
    }

    #[test]
    fn a_full_list_refuses_a_drop_and_a_shot() {
        let mut l = TestLights::default();
        for _ in 0..15 {
            l.drop_at(true, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        }
        assert_eq!(
            l.drop_at(true, [0.0; 3], [1.0, 0.0, 0.0], None),
            Err(FULL_LINE)
        );
        assert_eq!(
            l.fire(true, [0.0; 3], [1.0, 0.0, 0.0], None),
            Err(FULL_LINE)
        );
        assert!(FULL_LINE.contains("0058"));
        // With the lamp off a sixteenth fits, and a seventeenth is refused.
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.lights.len(), 16);
        assert_eq!(
            l.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None),
            Err(FULL_LINE)
        );
    }

    #[test]
    fn a_shot_flies_at_its_speed_and_stops_short_of_the_surface() {
        let mut l = TestLights::default();
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], Some(12.0))
            .unwrap();
        l.step(0.025, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(l.lights[0].light.pos, [5.0, 0.0, 0.0]);
        assert_eq!(l.in_flight(), 1);
        l.step(0.1, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(l.lights[0].light.pos, [10.0, 0.0, 0.0]);
        assert_eq!(l.in_flight(), 0);
        // A miss flies SHOT_RANGE.
        l.fire(false, [0.0; 3], [0.0, 1.0, 0.0], None).unwrap();
        for _ in 0..200 {
            l.step(1.0 / 60.0, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        }
        assert!((l.lights[1].light.pos[1] - SHOT_RANGE).abs() < 1e-3);
    }

    #[test]
    fn carry_holds_the_newest_ahead_and_ends_its_flight() {
        let mut l = TestLights::default();
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l.toggle_carry();
        assert!(l.carry);
        assert_eq!(l.in_flight(), 0);
        l.step(
            1.0 / 60.0,
            [1.0, 2.0, 3.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        assert_eq!(l.lights[0].light.pos, [1.0, 22.0, 0.0]);
        l.toggle_carry();
        l.step(1.0 / 60.0, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(l.lights[0].light.pos, [1.0, 22.0, 0.0]);
        l.remove_newest();
        assert!(l.lights.is_empty());
    }

    #[test]
    fn a_shot_takes_the_picked_color() {
        let mut l = TestLights::default();
        assert_eq!(l.picked().0, "white");
        l.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.cycle_color(), "warm");
        assert_eq!(l.lights[0].light.color, [1.0, 0.7, 0.4]);
        assert_eq!(l.cycle_color(), "red");
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.lights[1].light.color, [1.0, 0.0, 0.0]);
        assert_eq!(l.lights[2].light.color, [1.0, 0.0, 0.0]);
        // A light in flight takes a recolour too.
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.cycle_color(), "green");
        assert!(l.lights[3].flight.is_some());
        assert_eq!(l.lights[3].light.color, [0.0, 1.0, 0.0]);
        assert_eq!(l.lights[2].light.color, [1.0, 0.0, 0.0]);
        assert_eq!(l.cycle_color(), "blue");
        assert_eq!(l.cycle_color(), "white");
        let mut row = String::new();
        l.write_row(false, MAX_LIGHTS as u32, &mut row);
        assert_eq!(row, "lights 4/16 fly 2 over 0 colour white");
    }

    #[test]
    fn five_flips_the_newest_lights_bounce_flag() {
        let mut l = TestLights::default();
        assert_eq!(l.toggle_bounce(), None);
        l.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        assert_eq!(l.toggle_bounce(), Some(true));
        assert_eq!(l.lights[1].light.flags & Light::BOUNCE, Light::BOUNCE);
        assert_eq!(l.lights[0].light.flags & Light::BOUNCE, 0);
        let mut row = String::new();
        l.write_row(false, MAX_LIGHTS as u32, &mut row);
        assert_eq!(row, "lights 2/16 bounce * fly 1 over 0 colour white");
        assert_eq!(l.toggle_bounce(), Some(false));
        assert_eq!(l.bouncing(), 0);
    }

    #[test]
    fn the_ring_holds_n_lights_at_its_radius() {
        let r = TestLights::ring(4, [10.0, 10.0, 5.0]);
        assert_eq!(r.lights.len(), 4);
        for l in &r.lights {
            let p = l.light.pos;
            let d = ((p[0] - 10.0).powi(2) + (p[1] - 10.0).powi(2)).sqrt();
            assert!((d - RING_RADIUS).abs() < 1e-3);
            assert_eq!(p[2], 5.0);
            assert_eq!(l.light.intensity, RING_INTENSITY);
        }
    }

    #[test]
    fn metric_lights_match_physical_meters_at_5cm_and_10cm() {
        let mut l10 = TestLights::ring_for(4, [0.0; 3], 0.10);
        let mut l5 = TestLights::ring_for(4, [0.0; 3], 0.05);
        // Ring radius in metres: 3.0 m at both scales.
        let r10 = (l10.lights[0].light.pos[0].hypot(l10.lights[0].light.pos[1])) * 0.10;
        let r5 = (l5.lights[0].light.pos[0].hypot(l5.lights[0].light.pos[1])) * 0.05;
        assert!(
            (r10 - 3.0).abs() < 1e-4 && (r5 - r10).abs() < 1e-4,
            "{r10} vs {r5}"
        );
        // Inverse-square intensity quadruples at 0.05 m so physical reach in metres matches.
        assert_eq!(
            l5.lights[0].light.intensity,
            l10.lights[0].light.intensity * 4.0
        );
        assert!(
            (l10.lights[0].light.reach(0.1) * 0.10 - l5.lights[0].light.reach(0.1) * 0.05).abs()
                < 1e-4
        );
        // Miss drop lands 2.0 m ahead at both scales.
        l10.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l5.drop_at(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        let d10 = l10.lights.last().unwrap().light.pos[0] * 0.10;
        let d5 = l5.lights.last().unwrap().light.pos[0] * 0.05;
        assert!(
            (d10 - 2.0).abs() < 1e-5 && (d5 - d10).abs() < 1e-5,
            "{d10} vs {d5}"
        );
        // Fired light travels 20 m/s in both worlds.
        l10.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l5.fire(false, [0.0; 3], [1.0, 0.0, 0.0], None).unwrap();
        l10.step(0.1, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        l5.step(0.1, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let s10 = l10.lights.last().unwrap().light.pos[0] * 0.10;
        let s5 = l5.lights.last().unwrap().light.pos[0] * 0.05;
        assert!(
            (s10 - 2.0).abs() < 1e-5 && (s5 - s10).abs() < 1e-5,
            "{s10} vs {s5}"
        );
    }
}
