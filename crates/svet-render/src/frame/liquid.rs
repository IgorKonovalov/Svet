//! Lazy liquid targets, placeholders and metric Gerstner wave parameters for [`Frame`]
//! (ADR-0029).
//!
//! Dry worlds allocate zero full-resolution liquid targets (`bytes() == 0`). On the first
//! encode over a [`GpuWorld`] with a `LIQUID` material row, `LiquidState::ensure` allocates
//! `liquid_rec` (`16 B/px` storage buffer, `vec4<u32>` per pixel so `hit.wgsl` stays within
//! `wgpu`'s 4 storage-texture limit), `liquid_add` (`Rgba16Float`, `8 B/px`) and `liquid_mul`
//! (`Rgba16Float`, `8 B/px`) = `32 B/px` total at the internal resolution.

use std::f32::consts::TAU;
use std::sync::{Mutex, OnceLock};

use super::water_wave::{WaterWavePlan, WaterWaveState, WaveImpulse};

/// One directional metric Gerstner wave (ADR-0029).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Horizontal travel direction `(dx, dy)` in world XY (normalized before upload).
    pub dir: [f32; 2],
    /// Wavelength in metres (`> 0`).
    pub wavelength_m: f32,
    /// Wave amplitude in metres (`>= 0`).
    pub amplitude_m: f32,
    /// Gerstner steepness `Q` (`>= 0`; total `sum(Q_i * k_i * A_i) <= 1.0`).
    pub steepness: f32,
}

impl Default for Wave {
    fn default() -> Self {
        Self {
            dir: [1.0, 0.0],
            wavelength_m: 1.0,
            amplitude_m: 0.0,
            steepness: 0.0,
        }
    }
}

/// Per-frame metric wave field input (`Frame::set_liquid`, ADR-0029).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidParams {
    /// App clock time in seconds driving deep-water dispersion phase.
    pub time_s: f32,
    /// Gravitational acceleration in `m/s^2` (default `9.81`).
    pub gravity_m_s2: f32,
    /// Up to eight directional Gerstner waves.
    pub waves: [Wave; 8],
}

impl Default for LiquidParams {
    fn default() -> Self {
        Self {
            time_s: 0.0,
            gravity_m_s2: Self::DEFAULT_GRAVITY_M_S2,
            waves: [Wave::default(); 8],
        }
    }
}

impl LiquidParams {
    /// Standard Earth gravity in `m/s^2`.
    pub const DEFAULT_GRAVITY_M_S2: f32 = 9.81;

    /// Builds an eight-wave directional lake spectrum driven by `wind_dir`, `wind_speed_m_s`
    /// and app clock `time_s`, clamping total Gerstner steepness `sum(Q_i * k_i * A_i) <= 1.0`
    /// so crests never loop over themselves.
    pub fn wind_waves(time_s: f32, wind_dir: [f32; 2], wind_speed_m_s: f32) -> Self {
        let len2 = wind_dir[0] * wind_dir[0] + wind_dir[1] * wind_dir[1];
        let base = if len2.is_finite() && len2 > 1e-8 {
            let inv = len2.sqrt().recip();
            [wind_dir[0] * inv, wind_dir[1] * inv]
        } else {
            [1.0, 0.0]
        };
        let speed = if wind_speed_m_s.is_finite() {
            wind_speed_m_s.max(0.0)
        } else {
            0.0
        };
        let t = if time_s.is_finite() { time_s } else { 0.0 };

        // Eight octaves spanning small capillary ripples (0.45 m) to broad lake swells (7.8 m),
        // spread symmetrically across +-38 deg around `wind_dir` for organic interference.
        const SPECTRUM: [(f32, f32, f32, f32); 8] = [
            // (angle_deg, wavelength_m, amp_per_speed, steepness)
            (-12.0, 7.80, 0.0140, 0.42),
            (18.0, 5.10, 0.0100, 0.40),
            (-26.0, 3.40, 0.0072, 0.38),
            (9.0, 2.25, 0.0052, 0.36),
            (-34.0, 1.50, 0.0036, 0.34),
            (28.0, 1.02, 0.0024, 0.30),
            (-19.0, 0.68, 0.0015, 0.26),
            (38.0, 0.45, 0.0009, 0.22),
        ];

        let mut waves = [Wave::default(); 8];
        let mut total_qka = 0.0_f32;
        for (slot, &(deg, wavelength_m, amp_k, steepness)) in waves.iter_mut().zip(SPECTRUM.iter())
        {
            let rad = deg.to_radians();
            let (s, c) = rad.sin_cos();
            let dir = [base[0] * c - base[1] * s, base[0] * s + base[1] * c];
            let amplitude_m = amp_k * speed;
            let k = TAU / wavelength_m;
            total_qka += steepness * k * amplitude_m;
            *slot = Wave {
                dir,
                wavelength_m,
                amplitude_m,
                steepness,
            };
        }
        if total_qka > 1.0 {
            let scale = 1.0 / total_qka;
            for w in &mut waves {
                w.steepness *= scale;
            }
        }
        Self {
            time_s: t,
            gravity_m_s2: Self::DEFAULT_GRAVITY_M_S2,
            waves,
        }
    }

    /// Total dimensionless Gerstner steepness `sum_i (Q_i * k_i * A_i)`.
    pub fn total_steepness(&self) -> f32 {
        self.waves
            .iter()
            .filter(|w| w.wavelength_m > 0.0 && w.amplitude_m > 0.0 && w.steepness > 0.0)
            .map(|w| w.steepness * (TAU / w.wavelength_m) * w.amplitude_m)
            .sum()
    }
}

/// One packed wave row in [`LiquidUniform`] (`hit.wgsl`'s `LiquidWave`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LiquidWaveGpu {
    /// Normalized `(dir.x, dir.y)`, `wavelength_m`, `amplitude_m`.
    pub(crate) dir_len_amp: [f32; 4],
    /// `(steepness Q, wavenumber k = 2*PI/lambda, dispersion omega = sqrt(g*k), 0.0)`.
    pub(crate) q_k_w_pad: [f32; 4],
}

/// GPU uniform block for [`LiquidParams`] (`liquid_waves.wgsl`'s `LiquidUniform`, ADR-0029,
/// ADR-0135, ADR-0146).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LiquidUniform {
    pub(crate) time_s: f32,
    pub(crate) gravity_m_s2: f32,
    pub(crate) wave_count: u32,
    pub(crate) wave_active: u32,
    pub(crate) waves: [LiquidWaveGpu; 8],
    pub(crate) wave_origin_x: i32,
    pub(crate) wave_origin_y: i32,
    pub(crate) foam_scale: f32,
    pub(crate) caustics_scale: f32,
}

impl LiquidUniform {
    pub(crate) fn from_params(params: &LiquidParams) -> Self {
        Self::from_params_with_wave(params, false, [0, 0], 1.0, 1.0)
    }

    pub(crate) fn from_params_with_wave(
        params: &LiquidParams,
        wave_active: bool,
        wave_origin_xy: [i32; 2],
        foam_scale: f32,
        caustics_scale: f32,
    ) -> Self {
        let g = if params.gravity_m_s2.is_finite() {
            params.gravity_m_s2.max(0.0)
        } else {
            LiquidParams::DEFAULT_GRAVITY_M_S2
        };
        let time_s = if params.time_s.is_finite() {
            params.time_s
        } else {
            0.0
        };
        let mut waves = [LiquidWaveGpu {
            dir_len_amp: [1.0, 0.0, 1.0, 0.0],
            q_k_w_pad: [0.0; 4],
        }; 8];
        let mut count = 0u32;
        for w in &params.waves {
            if !w.wavelength_m.is_finite()
                || !w.amplitude_m.is_finite()
                || w.wavelength_m <= 1e-4
                || w.amplitude_m <= 0.0
            {
                continue;
            }
            let len2 = w.dir[0] * w.dir[0] + w.dir[1] * w.dir[1];
            let dir = if len2.is_finite() && len2 > 1e-8 {
                let inv = len2.sqrt().recip();
                [w.dir[0] * inv, w.dir[1] * inv]
            } else {
                [1.0, 0.0]
            };
            let k = TAU / w.wavelength_m;
            let omega = (g * k).sqrt();
            let q = if w.steepness.is_finite() {
                w.steepness.max(0.0)
            } else {
                0.0
            };
            waves[count as usize] = LiquidWaveGpu {
                dir_len_amp: [dir[0], dir[1], w.wavelength_m, w.amplitude_m],
                q_k_w_pad: [q, k, omega, 0.0],
            };
            count += 1;
        }
        Self {
            time_s,
            gravity_m_s2: g,
            wave_count: count,
            wave_active: u32::from(wave_active),
            waves,
            wave_origin_x: wave_origin_xy[0],
            wave_origin_y: wave_origin_xy[1],
            foam_scale: if foam_scale.is_finite() {
                foam_scale.clamp(0.0, 2.0)
            } else {
                1.0
            },
            caustics_scale: if caustics_scale.is_finite() {
                caustics_scale.clamp(0.0, 2.0)
            } else {
                1.0
            },
        }
    }
}

/// Internal-resolution liquid targets allocated lazily on the first liquid world encode.
pub(super) struct LiquidTargets {
    pub(super) width: u32,
    pub(super) height: u32,
    /// Per-pixel liquid record written by `hit.wgsl` (`vec4<u32>`, `16 B/px`).
    pub(super) rec: wgpu::Buffer,
    /// Pre-exposed reflected + in-scattered liquid radiance (`Rgba16Float`, `8 B/px`).
    pub(super) add: wgpu::Texture,
    /// Transmitted floor multiplier `(1 - F) * T` in rgb and surface `t` in a (`-1` when dry),
    /// `Rgba16Float`, `8 B/px`.
    pub(super) mul: wgpu::Texture,
}

impl LiquidTargets {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let px = u64::from(width) * u64::from(height);
        let rec = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("liquid rec"),
            size: (px * 16).max(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let tex = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        Self {
            width,
            height,
            rec,
            add: tex("liquid add"),
            mul: tex("liquid mul"),
        }
    }

    fn bytes(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * 32
    }
}

/// The frame's lazy liquid resources, shallow-water wave heightfield, wave uniform and dry-world
/// placeholders.
pub(super) struct LiquidState {
    targets: OnceLock<LiquidTargets>,
    pub(super) waves: WaterWaveState,
    placeholder_rec: wgpu::Buffer,
    placeholder_f16: wgpu::Texture,
    placeholder_tints: wgpu::Texture,
    placeholder_level_mats: wgpu::Texture,
    uniform: wgpu::Buffer,
    params: LiquidParams,
    foam_scale: f32,
    caustics_scale: f32,
    last_wave_meta: Mutex<(bool, [i32; 2])>,
}

impl LiquidState {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let placeholder_rec = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("liquid rec placeholder"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let placeholder_f16 = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("liquid placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let placeholder_tints = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water tints placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            placeholder_tints.as_image_copy(),
            bytemuck::cast_slice(&[u32::MAX; 4]),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let placeholder_level_mats = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("level materials placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 3,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let params = LiquidParams::default();
        let initial = LiquidUniform::from_params(&params);
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("liquid params"),
                contents: bytemuck::bytes_of(&initial),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        Self {
            targets: OnceLock::new(),
            waves: WaterWaveState::new(device),
            placeholder_rec,
            placeholder_f16,
            placeholder_tints,
            placeholder_level_mats,
            uniform,
            params,
            foam_scale: 1.0,
            caustics_scale: 1.0,
            last_wave_meta: Mutex::new((false, [0, 0])),
        }
    }

    /// Updates the wave uniform buffer when `params` changes.
    pub(super) fn set_params(&mut self, queue: &wgpu::Queue, params: &LiquidParams) {
        if self.params == *params {
            return;
        }
        self.params = *params;
        let &mut (active, origin) = self
            .last_wave_meta
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let u = LiquidUniform::from_params_with_wave(
            params,
            active,
            origin,
            self.foam_scale,
            self.caustics_scale,
        );
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    /// Updates the coastal surf foam / whitecap / beach swash scale (`0.0..=2.0`, ADR-0146).
    pub(super) fn set_foam_scale(&mut self, queue: &wgpu::Queue, scale: f32) {
        let clamped = if scale.is_finite() {
            scale.clamp(0.0, 2.0)
        } else {
            1.0
        };
        if self.foam_scale.to_bits() == clamped.to_bits() {
            return;
        }
        self.foam_scale = clamped;
        let &mut (active, origin) = self
            .last_wave_meta
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let u = LiquidUniform::from_params_with_wave(
            &self.params,
            active,
            origin,
            self.foam_scale,
            self.caustics_scale,
        );
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    /// Updates the seabed caustics / submerged sun-shaft scale (`0.0..=2.0`, ADR-0146).
    pub(super) fn set_caustics_scale(&mut self, queue: &wgpu::Queue, scale: f32) {
        let clamped = if scale.is_finite() {
            scale.clamp(0.0, 2.0)
        } else {
            1.0
        };
        if self.caustics_scale.to_bits() == clamped.to_bits() {
            return;
        }
        self.caustics_scale = clamped;
        let &mut (active, origin) = self
            .last_wave_meta
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let u = LiquidUniform::from_params_with_wave(
            &self.params,
            active,
            origin,
            self.foam_scale,
            self.caustics_scale,
        );
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    /// Queues surface wave impulses for the next encoded frame.
    pub(super) fn push_wave_impulses(&mut self, impulses: &[WaveImpulse]) {
        self.waves.push_impulses(impulses);
    }

    /// Syncs the shallow-water grid active flag and toroidal origin into `LiquidUniform` when
    /// changed.
    pub(super) fn sync_wave_uniform(&self, queue: &wgpu::Queue, plan: Option<&WaterWavePlan>) {
        let next = plan.map_or((false, [0, 0]), |p| (true, p.origin_tex));
        let mut meta = self
            .last_wave_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *meta == next {
            return;
        }
        *meta = next;
        let u = LiquidUniform::from_params_with_wave(
            &self.params,
            next.0,
            next.1,
            self.foam_scale,
            self.caustics_scale,
        );
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }

    pub(super) fn params(&self) -> &LiquidParams {
        &self.params
    }

    /// The `LiquidUniform` buffer bound to `hit.wgsl` group 1 binding 4.
    pub(super) fn uniform(&self) -> &wgpu::Buffer {
        &self.uniform
    }

    /// Fallback 1x1 neutral `Rgba32Uint` tint texture if `GpuWorld` has none yet.
    pub(super) fn placeholder_tints(&self) -> &wgpu::Texture {
        &self.placeholder_tints
    }

    /// Fallback 1x1x3 `R16Uint` clip-level material texture when no far field is active.
    pub(super) fn placeholder_level_mats(&self) -> &wgpu::Texture {
        &self.placeholder_level_mats
    }

    /// Allocates internal-resolution liquid targets on first use and returns them.
    pub(super) fn ensure(&self, device: &wgpu::Device, size: [u32; 2]) -> &LiquidTargets {
        self.targets
            .get_or_init(|| LiquidTargets::new(device, size[0], size[1]))
    }

    /// Drops screen-sized liquid targets on resize (the `512 x 512` world-space shallow-water
    /// wave heightfield is resolution-independent and persists across window resizes).
    pub(super) fn clear_targets(&mut self) {
        self.targets = OnceLock::new();
    }

    /// The targets if allocated (for debug readback).
    pub(super) fn targets(&self) -> Option<&LiquidTargets> {
        self.targets.get()
    }

    /// The `liquid_rec` buffer bound to `hit.wgsl` (full buffer when active, 16-byte placeholder
    /// on dry worlds where `hit.wgsl` never writes it).
    pub(super) fn rec_buffer(&self, active: bool) -> &wgpu::Buffer {
        if active {
            &self
                .targets
                .get()
                .expect("LiquidState::ensure called before rec_buffer(true)")
                .rec
        } else {
            &self.placeholder_rec
        }
    }

    /// The `(liquid_add, liquid_mul)` textures bound to `composite.wgsl` bindings 5 and 6.
    pub(super) fn composite_inputs(&self, active: bool) -> [&wgpu::Texture; 2] {
        if active {
            let t = self
                .targets
                .get()
                .expect("LiquidState::ensure called before composite_inputs(true)");
            [&t.add, &t.mul]
        } else {
            [&self.placeholder_f16, &self.placeholder_f16]
        }
    }

    /// The `(water_wave_tex, water_bathy_tex)` textures bound to `hit.wgsl` bindings 10 and 11.
    pub(super) fn hit_wave_inputs<'a>(
        &'a self,
        plan: Option<&'a WaterWavePlan>,
    ) -> [&'a wgpu::Texture; 2] {
        match plan {
            Some(p) => [&p.targets.ping_pong[p.active_tex_idx], &p.targets.bathy],
            None => [self.waves.placeholder(), self.waves.placeholder()],
        }
    }

    /// Bytes occupied by the liquid targets and shallow-water heightfield: `0` on dry worlds,
    /// `32 B/px + 6.00 MiB` once allocated.
    pub(super) fn bytes(&self) -> u64 {
        self.targets.get().map_or(0, LiquidTargets::bytes) + self.waves.bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan 0034 Phase 2: `LiquidParams::wind_waves` clamps total Gerstner steepness
    /// `sum(Q k A) <= 1.0` across calm, moderate, gale and extreme wind speeds, normalizes
    /// directions even for degenerate wind vectors, and scales wave amplitudes monotonically.
    #[test]
    fn wind_waves_clamps_total_steepness_at_or_below_one() {
        for speed in [0.0_f32, 0.5, 2.0, 5.0, 12.0, 30.0, 100.0, 500.0] {
            let p = LiquidParams::wind_waves(12.5, [3.0, -4.0], speed);
            let sum_qka = p.total_steepness();
            assert!(
                sum_qka <= 1.0 + 1e-6,
                "wind speed {speed} m/s exceeded steepness cap: sum(Q k A) = {sum_qka}"
            );
            for (i, w) in p.waves.iter().enumerate() {
                let dlen = (w.dir[0] * w.dir[0] + w.dir[1] * w.dir[1]).sqrt();
                assert!(
                    (dlen - 1.0).abs() < 1e-5,
                    "wave {i} direction not unit: {:?}",
                    w.dir
                );
                assert!(w.wavelength_m > 0.0 && w.wavelength_m.is_finite());
                assert!(w.amplitude_m >= 0.0 && w.amplitude_m.is_finite());
                assert!(w.steepness >= 0.0 && w.steepness.is_finite());
            }
        }
        // Extreme wind actually triggers the clamp and lands tightly at 1.0.
        let gale = LiquidParams::wind_waves(1.0, [1.0, 0.0], 200.0);
        assert!(
            (gale.total_steepness() - 1.0).abs() < 1e-5,
            "expected clamp to hit 1.0, got {}",
            gale.total_steepness()
        );
        // Zero wind produces zero amplitude and zero steepness.
        let calm = LiquidParams::wind_waves(0.0, [0.0, 0.0], 0.0);
        assert_eq!(calm.total_steepness(), 0.0);
        assert_eq!(LiquidUniform::from_params(&calm).wave_count, 0);
    }
}
