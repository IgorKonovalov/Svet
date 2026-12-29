//! Coupled volumetric participating-media emitters and synchronized flickering lights
//! (`ADR-0133`, `Plan 0181`).
//!
//! Game-agnostic runtime policy: turns a list of [`ThermalEmitter`] descriptors into bounded
//! [`svet_render::MediaVolume`] and [`svet_render::Light`] slices driven by explicit time `t_s`
//! and deterministic per-emitter seeds, prioritized by distance to the camera.

use svet_render::{Light, MAX_LIGHTS, MAX_MEDIA_VOLUMES, MediaVolume};
use svet_world::World;

/// One game-agnostic volumetric thermal/smoke emitter with an optional synchronized analytic
/// light (`ADR-0133`, `Plan 0181`).
///
/// Static fog or smoke emitters (`peak_temp_k <= 900.0` or zero buoyancy and wind) hold strictly
/// constant radiance across time (`ADR-0076`). Active thermal plumes modulate light intensity
/// smoothly within `[0.75, 1.25]` of `light_intensity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalEmitter {
    /// Deterministic seed separating flicker phases across emitters.
    pub seed: u32,
    /// World-space base (bottom center) in physical metres.
    pub base_m: [f32; 3],
    /// Nominal horizontal plume radius in metres.
    pub radius_m: f32,
    /// Total plume column height in metres.
    pub height_m: f32,
    /// Peak flame-core blackbody temperature in Kelvin (e.g. `2800.0`; `<= 900.0` emits pure
    /// rising smoke without flame glow).
    pub peak_temp_k: f32,
    /// Extinction coefficient (`m^-1`) in the cooling smoke column.
    pub smoke_density: f32,
    /// Upward plume advection speed in `m/s`.
    pub buoyancy_m_s: f32,
    /// Lateral/ambient drift velocity in `m/s`.
    pub wind_m_s: [f32; 3],
    /// Coupled analytic point-light intensity at `0.10 m` voxels (`0.0` = uncoupled plume).
    pub light_intensity: f32,
    /// Sets [`Light::BOUNCE`] on the coupled light so adjacent surfaces pick up warm bounce.
    pub light_bounce: bool,
}

impl Default for ThermalEmitter {
    fn default() -> Self {
        Self {
            seed: 1,
            base_m: [0.0; 3],
            radius_m: 0.36,
            height_m: 4.2,
            peak_temp_k: 2800.0,
            smoke_density: 1.2,
            buoyancy_m_s: 1.65,
            wind_m_s: [0.0; 3],
            light_intensity: 180.0,
            light_bounce: true,
        }
    }
}

/// Output of sampling one [`ThermalEmitter`] at a point in time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalSample {
    /// Participating-media volume ready for [`svet_render::Frame::set_media`].
    pub volume: MediaVolume,
    /// Synchronized flickering point light, or `None` when `light_intensity <= 0.0`.
    pub light: Option<Light>,
}

/// Distance-prioritized batch of volumes and coupled lights ready for a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampledMedia {
    /// Nearest volumes, bounded to `MAX_MEDIA_VOLUMES`.
    pub volumes: Vec<MediaVolume>,
    /// Nearest coupled lights, bounded to `MAX_LIGHTS`.
    pub lights: Vec<Light>,
}

fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// Smooth, deterministic flicker multiplier in `[0.75, 1.25]` for `(seed, t_s)`.
fn flicker_factor(seed: u32, t_s: f32) -> f32 {
    if !t_s.is_finite() {
        return 1.0;
    }
    let phase =
        |salt: u32| (hash_u32(seed ^ salt) as f32 / u32::MAX as f32) * std::f32::consts::TAU;
    let t = t_s.rem_euclid(3600.0);
    let wave = 0.50 * (t * 2.8 + phase(0x9E37_79B9)).sin()
        + 0.32 * (t * 5.3 + phase(0x85EB_CA6B)).sin()
        + 0.18 * (t * 8.7 + phase(0xC2B2_AE35)).sin();
    (1.0 + 0.25 * wave).clamp(0.75, 1.25)
}

/// Normalized linear sRGB Planck blackbody tint for a coupled thermal light (`R = 1.0`).
pub fn blackbody_tint(temp_k: f32) -> [f32; 3] {
    let t = finite(temp_k).clamp(1100.0, MediaVolume::MAX_TEMP_K);
    let c2 = [22135.0_f32, 26160.0, 31973.0];
    let inv_lam5 = [8.6185_f32, 19.8696, 54.1926];
    let spec = [0, 1, 2].map(|k| inv_lam5[k] / (c2[k] / t).exp_m1().max(1e-4));
    let peak = spec[0].max(1e-8);
    spec.map(|v| (v / peak).clamp(0.0, 1.0))
}

impl ThermalEmitter {
    /// Whether this emitter represents an active buoyant thermal flame rather than a static
    /// fog or smoke emitter (`ADR-0076`).
    pub fn is_animated_thermal(&self) -> bool {
        let temp = finite(self.peak_temp_k);
        let buoy = finite(self.buoyancy_m_s);
        let has_wind = self.wind_m_s.iter().any(|&w| finite(w) != 0.0);
        temp > 900.0 && (buoy > 0.0 || has_wind)
    }

    /// Samples the emitter at explicit time `t_s` (seconds) assuming the default `0.10 m` voxel
    /// edge ([`World::DEFAULT_VOXEL_SIZE`]).
    pub fn sample(&self, t_s: f32) -> ThermalSample {
        self.sample_for(t_s, World::DEFAULT_VOXEL_SIZE)
    }

    /// Samples the emitter at explicit time `t_s` (seconds) for a world with `voxel_size` metres
    /// per voxel edge.
    pub fn sample_for(&self, t_s: f32, voxel_size: f32) -> ThermalSample {
        let vs = if voxel_size.is_finite() && voxel_size > 0.0 {
            voxel_size
        } else {
            World::DEFAULT_VOXEL_SIZE
        };
        let base_m = self.base_m.map(finite);
        let radius_m = finite(self.radius_m).clamp(0.05, 64.0);
        let height_m = finite(self.height_m).clamp(0.10, 64.0);
        let density = finite(self.smoke_density).max(0.0);
        let peak_temp_k = finite(self.peak_temp_k).clamp(0.0, MediaVolume::MAX_TEMP_K);
        let buoyancy = finite(self.buoyancy_m_s).clamp(0.0, MediaVolume::MAX_BUOYANCY_M_S);
        let wind = self.wind_m_s.map(finite);

        let animated = self.is_animated_thermal();
        let flicker = if animated {
            flicker_factor(self.seed, t_s)
        } else {
            1.0
        };
        let smoke_ratio = if peak_temp_k > 900.0 { 0.68 } else { 1.0 };
        // Modulate flame temperature gently (+-6%) in phase with light flicker so froxel temporal
        // history blends smoothly without strobing.
        let mod_temp_k = if animated {
            (peak_temp_k * (1.0 + 0.24 * (flicker - 1.0))).clamp(900.0, MediaVolume::MAX_TEMP_K)
        } else {
            peak_temp_k
        };
        let mut volume = MediaVolume::thermal_plume(
            base_m,
            radius_m,
            height_m,
            density,
            mod_temp_k,
            smoke_ratio,
            buoyancy,
        );
        volume.velocity_m_s = [wind[0], wind[1], wind[2] + buoyancy];

        let raw_intensity = finite(self.light_intensity).max(0.0);
        let light = (raw_intensity > 0.0).then(|| {
            let scale = World::DEFAULT_VOXEL_SIZE / vs;
            let core_z_m = base_m[2] + (0.15 * height_m).clamp(0.45, 0.65);
            let pos = [base_m[0] / vs, base_m[1] / vs, core_z_m / vs];
            let mut flags = Light::ON | Light::SHADOWS;
            if self.light_bounce {
                flags |= Light::BOUNCE;
            }
            let color = if peak_temp_k > 900.0 {
                // Rich warm yellow-orange / amber-red firelight (~2050-2120 K with strong blue
                // attenuation -> ~[1.0, 0.35, 0.016]) so courtyard stone and cave rock glow warm
                // golden-orange without bleaching white or shifting salmon-pink at night.
                let mut c = blackbody_tint((mod_temp_k * 0.72).max(1600.0));
                c[2] *= 0.25;
                c
            } else {
                [1.0, 1.0, 1.0]
            };
            Light {
                color,
                flags,
                ..Light::point(pos, raw_intensity * flicker * scale * scale)
            }
        });
        ThermalSample { volume, light }
    }
}

/// Samples `emitters` at explicit time `t_s`, prioritizing emitters nearest `camera_m` so at
/// most `max_volumes` (`<= MAX_MEDIA_VOLUMES`) volumes and `max_lights` (`<= MAX_LIGHTS`)
/// coupled lights are emitted in ascending distance order (`ADR-0133`, `Plan 0181`).
pub fn sample_prioritized(
    emitters: &[ThermalEmitter],
    t_s: f32,
    camera_m: [f32; 3],
    voxel_size: f32,
    max_volumes: usize,
    max_lights: usize,
) -> SampledMedia {
    let cam = camera_m.map(finite);
    let vol_cap = max_volumes.min(MAX_MEDIA_VOLUMES);
    let light_cap = max_lights.min(MAX_LIGHTS);
    let mut order: Vec<(usize, f32)> = emitters
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let b = e.base_m.map(finite);
            let dx = b[0] - cam[0];
            let dy = b[1] - cam[1];
            let dz = b[2] - cam[2];
            (i, dx * dx + dy * dy + dz * dz)
        })
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    let mut out = SampledMedia {
        volumes: Vec::with_capacity(vol_cap.min(order.len())),
        lights: Vec::with_capacity(light_cap.min(order.len())),
    };
    for (idx, _) in order {
        let need_vol = out.volumes.len() < vol_cap;
        let need_light = out.lights.len() < light_cap;
        if !need_vol && !need_light {
            break;
        }
        let s = emitters[idx].sample_for(t_s, voxel_size);
        if need_vol {
            out.volumes.push(s.volume);
        }
        if need_light && let Some(l) = s.light {
            out.lights.push(l);
        }
    }
    out
}
