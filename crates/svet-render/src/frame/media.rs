//! Frame-side GPU targets, uniform state and dispatches for the 3D froxel participating-media
//! pipeline (ADR-0133, Plan 0180).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::*;
use crate::media::{
    FROXEL_FAR_M, FROXEL_NEAR_M, MAX_MEDIA_VOLUMES, MediaVolume, VolumetricQuality,
    froxel_log_ratio, sanitize_volume,
};

pub(crate) const FROXEL_INTEGRATE_WGSL: &str = include_str!("../shaders/froxel_integrate.wgsl");
pub(crate) const FROXEL_COMMON_WGSL: &str = include_str!("../shaders/froxel_common.wgsl");
pub(crate) const FROXEL_WGSL: &str = include_str!("../shaders/froxel.wgsl");

/// Froxel compute workgroup edge along X, Y and Z for `froxel_scatter`.
const SCATTER_WG: u32 = 4;

/// GPU uniform block bound by `froxel_depth`, `froxel_scatter` and `froxel_integrate` (`3136 B`).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FroxelUniform {
    pub(crate) grid_count: [u32; 4],
    pub(crate) slice_params: [f32; 4],
    pub(crate) env_params: [f32; 4],
    pub(crate) tune_params: [f32; 4],
    pub(crate) volumes: [MediaVolume; MAX_MEDIA_VOLUMES],
}

const _: () = assert!(size_of::<FroxelUniform>() == 3136);
const _: () = assert!(size_of::<FroxelUniform>().is_multiple_of(16));

/// Allocated 2D depth-bounds and 3D `Rgba16Float` froxel textures for an active
/// [`VolumetricQuality`] tier (`Low`, `Medium` or `High`).
pub(super) struct FroxelTargets {
    pub(super) grid: [u32; 3],
    pub(super) depth: wgpu::Texture,
    pub(super) scatter_hist: [wgpu::Texture; 2],
    pub(super) acc: wgpu::Texture,
}

fn tex_3d(device: &wgpu::Device, label: &str, [w, h, d]: [u32; 3]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: d,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn tex_depth(device: &wgpu::Device, [w, h]: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("froxel depth"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg32Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl FroxelTargets {
    fn new(device: &wgpu::Device, grid: [u32; 3]) -> Self {
        Self {
            grid,
            depth: tex_depth(device, [grid[0], grid[1]]),
            scatter_hist: [
                tex_3d(device, "froxel scatter hist 0", grid),
                tex_3d(device, "froxel scatter hist 1", grid),
            ],
            acc: tex_3d(device, "froxel acc", grid),
        }
    }

    fn bytes(&self) -> u64 {
        let [w, h, d] = self.grid.map(u64::from);
        let tex3d_bytes = 3 * w * h * d * 8;
        let depth_bytes = w * h * 8;
        tex3d_bytes + depth_bytes + size_of::<FroxelUniform>() as u64
    }
}

/// Per-frame participating-media state owned by [`Frame`].
pub(super) struct MediaState {
    pub(super) quality: VolumetricQuality,
    pub(super) volumes: [MediaVolume; MAX_MEDIA_VOLUMES],
    pub(super) volume_count: usize,
    pub(super) targets: OnceLock<FroxelTargets>,
    pub(super) uniform: wgpu::Buffer,
    pub(super) thermal: super::thermal::ThermalState,
    placeholder_3d: wgpu::Texture,
    time_bits: AtomicU32,
    pub(super) history_ready: AtomicBool,
    pub(super) volumes_changed: AtomicBool,
    pub(super) lights_changed: AtomicBool,
    pub(super) still_frames: AtomicU32,
    pub(super) dust_scale: f32,
    pub(super) valley_scale: f32,
    pub(super) rayleigh_mie_mix: f32,
    pub(super) hollow_depth_m: f32,
}

impl MediaState {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let placeholder_3d = tex_3d(device, "froxel placeholder 3d", [1, 1, 1]);
        // Identity (L_in = 0, T = 1.0 in IEEE 754 binary16 = 0x3C00).
        let identity_f16: [u16; 4] = [0, 0, 0, 0x3C00];
        queue.write_texture(
            placeholder_3d.as_image_copy(),
            bytemuck::bytes_of(&identity_f16),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            placeholder_3d.size(),
        );
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("froxel uniform"),
            size: size_of::<FroxelUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            // Starts at `Medium` (`RenderSettings::default`), lazily allocating 3D targets on the
            // first active encode so bare `Frame::new` holds 0 froxel bytes until media is active.
            quality: VolumetricQuality::Medium,
            volumes: [MediaVolume::default(); MAX_MEDIA_VOLUMES],
            volume_count: 0,
            targets: OnceLock::new(),
            uniform,
            thermal: super::thermal::ThermalState::new(device),
            placeholder_3d,
            time_bits: AtomicU32::new(0.0f32.to_bits()),
            history_ready: AtomicBool::new(false),
            volumes_changed: AtomicBool::new(false),
            lights_changed: AtomicBool::new(false),
            still_frames: AtomicU32::new(0),
            dust_scale: 1.0,
            valley_scale: 1.0,
            rayleigh_mie_mix: 0.25,
            hollow_depth_m: 14.0,
        }
    }

    pub(super) fn has_volumes(&self) -> bool {
        self.volume_count > 0
    }

    pub(super) fn bytes(&self) -> u64 {
        self.targets.get().map_or(0, FroxelTargets::bytes)
    }

    pub(super) fn ensure(&self, device: &wgpu::Device) -> Option<&FroxelTargets> {
        let grid = self.quality.grid()?;
        Some(
            self.targets
                .get_or_init(|| FroxelTargets::new(device, grid)),
        )
    }

    /// Texture bound at group 2 binding 16 of `composite.wgsl`.
    pub(super) fn bound_acc(&self) -> &wgpu::Texture {
        self.targets.get().map_or(&self.placeholder_3d, |t| &t.acc)
    }

    pub(super) fn peek_time_s(&self, dt: f32, keep: Keep) -> f32 {
        let prev = f32::from_bits(self.time_bits.load(Ordering::Relaxed));
        let dt_s = if keep == Keep::History { dt } else { 0.0 };
        (prev + dt_s) % 3600.0
    }

    pub(super) fn reset_temporal(&self) {
        self.history_ready.store(false, Ordering::Relaxed);
        self.still_frames.store(0, Ordering::Relaxed);
    }

    #[cfg(feature = "test-support")]
    pub(super) fn restore_initial(&self) {
        self.reset_temporal();
        self.time_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
    }
}

/// Cached bind groups for one frame's three froxel passes.
pub(super) struct FroxelBinds {
    pub(super) grid: [u32; 3],
    pub(super) depth: wgpu::BindGroup,
    pub(super) scatter: wgpu::BindGroup,
    pub(super) integrate: wgpu::BindGroup,
}

/// Returns `true` when replacing `prev` with `next` analytic lights should invalidate froxel
/// temporal history; smooth coupled firelight flicker (`<= 15%` intensity and `<= 0.15` RGB
/// change on identical light positions, directions, cones and flags) blends temporally instead of
/// resetting the 8-stratum IGN quadrature every frame (`Plan 0181`).
pub(super) fn lights_history_jump(prev: &[Light], next: &[Light]) -> bool {
    if prev.len() != next.len() {
        return true;
    }
    for (a, b) in prev.iter().zip(next) {
        if a.pos != b.pos
            || a.dir != b.dir
            || a.cos_inner != b.cos_inner
            || a.cos_outer != b.cos_outer
            || a.flags != b.flags
        {
            return true;
        }
        let base_i = a.intensity.max(b.intensity).max(1e-4);
        if (a.intensity - b.intensity).abs() > 0.15 * base_i {
            return true;
        }
        if (0..3).any(|k| (a.color[k] - b.color[k]).abs() > 0.15) {
            return true;
        }
    }
    false
}

/// Returns `true` when replacing `prev` with `next` should invalidate froxel temporal history;
/// small smooth thermal flicker (`<= 15%` peak-temperature modulation on an otherwise unchanged
/// `THERMAL_BLACKBODY` plume) blends temporally instead of strobing the whole froxel volume.
fn volume_history_jump(prev: &MediaVolume, next: &MediaVolume) -> bool {
    if prev == next {
        return false;
    }
    let thermal = (prev.flags & MediaVolume::THERMAL_BLACKBODY) != 0
        && prev.flags == next.flags
        && prev.center_m == next.center_m
        && prev.half_extents_m == next.half_extents_m
        && prev.density == next.density
        && prev.albedo == next.albedo
        && prev.phase_g == next.phase_g
        && prev.falloff_m == next.falloff_m
        && prev.emission == next.emission
        && prev.noise_amp == next.noise_amp
        && prev.velocity_m_s == next.velocity_m_s
        && prev.noise_scale_m == next.noise_scale_m
        && prev.params[1] == next.params[1]
        && prev.params[2] == next.params[2];
    if thermal {
        let base = prev.params[0].max(next.params[0]).max(1.0);
        return (prev.params[0] - next.params[0]).abs() > 0.15 * base;
    }
    true
}

impl Frame {
    /// Sets the per-frame list of bounded local participating-media emitters (up to
    /// [`MAX_MEDIA_VOLUMES`], excess truncated; ADR-0133). Passing `&[]` clears all local volumes.
    pub fn set_media(&mut self, volumes: &[MediaVolume]) {
        let cap = volumes.len().min(MAX_MEDIA_VOLUMES);
        let mut reset_hist = cap != self.media.volume_count;
        for (dst, &src) in self.media.volumes[..cap].iter_mut().zip(&volumes[..cap]) {
            let clean = sanitize_volume(src);
            if *dst != clean {
                if volume_history_jump(dst, &clean) {
                    reset_hist = true;
                }
                *dst = clean;
            }
        }
        if cap < self.media.volume_count {
            self.media.volumes[cap..self.media.volume_count].fill(MediaVolume::default());
        }
        self.media.volume_count = cap;
        if reset_hist {
            self.media.volumes_changed.store(true, Ordering::Relaxed);
        }
    }

    /// Sets the froxel volumetrics quality tier (`RenderSettings::volumetrics`, `ApplyClass::Settle`).
    pub(crate) fn set_volumetrics(&mut self, quality: VolumetricQuality) {
        if quality == self.media.quality {
            return;
        }
        self.media.quality = quality;
        self.media.targets = OnceLock::new();
        self.media.reset_temporal();
        self.binds.clear();
        self.reset_history();
    }

    /// Whether the froxel pipeline runs on this encode.
    pub(super) fn froxel_active(&self) -> bool {
        self.media.quality != VolumetricQuality::Off
            && self.state.look.view.shades()
            && !self.state.look.cutaway
            && (self.media.has_volumes()
                || self.weather.has_haze()
                || (self.sky.sky.is_some() && self.sky.aerial && self.sky.brute.is_none()))
    }

    /// Builds the bind groups of `froxel_depth`, `froxel_scatter` and `froxel_integrate` when
    /// active (`None` when [`VolumetricQuality::Off`] or no sky/local media is active).
    pub(super) fn froxel_binds(&self) -> Option<FroxelBinds> {
        if !self.froxel_active() {
            return None;
        }
        let ft = self.media.ensure(&self.device)?;
        let device = &self.device;
        let t = &self.targets;
        let (c, q) = (self.cur, self.cur ^ 1);
        let ms_lut = self
            .sky
            .luts
            .as_ref()
            .map_or(self.sky.bound()[0], |l| &l.multiscatter);
        let depth = self.binds.io_at(
            device,
            self.pipes.layout(P_FROXEL_DEPTH),
            &[0, 1, 2, 3],
            &[
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_pos[q]),
                Res::Tex(&ft.depth),
                Res::Buf(&self.media.uniform),
            ],
        );
        let scatter = self.binds.io_at(
            device,
            self.pipes.layout(P_FROXEL_SCATTER),
            &[3, 4, 5, 6, 7, 8],
            &[
                Res::Buf(&self.media.uniform),
                Res::Buf(&self.sky.irradiance),
                Res::Tex(ms_lut),
                Res::Tex(&ft.depth),
                Res::Tex(&ft.scatter_hist[q]),
                Res::Tex(&ft.scatter_hist[c]),
            ],
        );
        let integrate = self.binds.io_at(
            device,
            self.pipes.layout(P_FROXEL_INTEGRATE),
            &[3, 9, 10],
            &[
                Res::Buf(&self.media.uniform),
                Res::Tex(&ft.scatter_hist[c]),
                Res::Tex(&ft.acc),
            ],
        );
        Some(FroxelBinds {
            grid: ft.grid,
            depth,
            scatter,
            integrate,
        })
    }

    /// Writes `FroxelUniform` and returns the dispatches for `froxel_depth`, `froxel_scatter` and
    /// `froxel_integrate`.
    pub(super) fn froxel_dispatches<'a>(
        &'a self,
        world: &'a wgpu::BindGroup,
        clouds_bsm_bind: &'a wgpu::BindGroup,
        binds: Option<&'a FroxelBinds>,
        p: &Params,
        edits_landed: bool,
        keep: Keep,
    ) -> [Dispatches<'a>; 3] {
        let Some(fb) = binds else {
            self.media.reset_temporal();
            return [Dispatches::default(); 3];
        };
        let log_r = froxel_log_ratio();
        let prev_time = f32::from_bits(self.media.time_bits.load(Ordering::Relaxed));
        let dt_s = if keep == Keep::History { self.dt } else { 0.0 };
        let time_s = (prev_time + dt_s) % 3600.0;
        if keep == Keep::History {
            self.media
                .time_bits
                .store(time_s.to_bits(), Ordering::Relaxed);
        }

        let (hist_valid, still) = if keep == Keep::History {
            let vol_changed = self.media.volumes_changed.swap(false, Ordering::Relaxed);
            let light_jump = self.media.lights_changed.swap(false, Ordering::Relaxed)
                || self.state.lamp_changed.load(Ordering::Relaxed);
            let frame_hist_ok = (p.history & 1) != 0
                && (p.lighting & LIGHTING_SKY_CHANGED) == 0
                && !light_jump
                && !vol_changed
                && !edits_landed;
            let was_ready = self.media.history_ready.load(Ordering::Relaxed);
            let valid = frame_hist_ok && was_ready;
            let s = if valid && (p.history >> HISTORY_STILL_SHIFT) > 0 {
                self.media
                    .still_frames
                    .fetch_add(1, Ordering::Relaxed)
                    .saturating_add(1)
                    .min(64)
            } else {
                self.media.still_frames.store(0, Ordering::Relaxed);
                0
            };
            self.media.history_ready.store(true, Ordering::Relaxed);
            (valid, s)
        } else {
            // `Keep::Alone` still writes `scatter_hist[cur]` without advancing history, so
            // invalidate temporal history rather than letting the next frame read it.
            self.media.reset_temporal();
            (false, 0)
        };

        let u = FroxelUniform {
            grid_count: [
                fb.grid[0],
                fb.grid[1],
                fb.grid[2],
                self.media.volume_count as u32,
            ],
            slice_params: [FROXEL_NEAR_M, FROXEL_FAR_M, log_r, 1.0 / log_r],
            env_params: [time_s, dt_s, self.media.dust_scale, self.media.valley_scale],
            tune_params: [
                self.media.rayleigh_mie_mix,
                self.media.hollow_depth_m,
                if hist_valid { 1.0 } else { 0.0 },
                still as f32,
            ],
            volumes: self.media.volumes,
        };
        self.queue
            .write_buffer(&self.media.uniform, 0, bytemuck::bytes_of(&u));

        let xy_wg = [
            fb.grid[0].div_ceil(WORKGROUP),
            fb.grid[1].div_ceil(WORKGROUP),
        ];
        let xyz_wg = fb.grid.map(|n| n.div_ceil(SCATTER_WG));
        let device = &self.device;
        [
            Dispatches::one(frame_pass(
                world,
                self.pipes.pipeline(device, P_FROXEL_DEPTH),
                &fb.depth,
                2,
                xy_wg,
            )),
            Dispatches::one(Dispatch {
                pipeline: self.pipes.pipeline(device, P_FROXEL_SCATTER),
                groups: [Some(world), Some(clouds_bsm_bind), Some(&fb.scatter), None],
                workgroups: xyz_wg,
                indirect: None,
            }),
            Dispatches::one(frame_pass(
                world,
                self.pipes.pipeline(device, P_FROXEL_INTEGRATE),
                &fb.integrate,
                2,
                xy_wg,
            )),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_thermal_light_flicker_preserves_froxel_history() {
        let base = Light {
            color: [1.0, 0.27, 0.03],
            ..Light::point([10.0, 20.0, 15.0], 155.0)
        };
        let gently_flickered = Light {
            intensity: 158.0,
            color: [1.0, 0.28, 0.035],
            ..base
        };
        assert!(!lights_history_jump(&[base], &[gently_flickered]));

        let jumped = Light {
            intensity: 260.0,
            ..base
        };
        let moved = Light {
            pos: [11.0, 20.0, 15.0],
            ..base
        };
        assert!(lights_history_jump(&[base], &[jumped]));
        assert!(lights_history_jump(&[base], &[moved]));
        assert!(lights_history_jump(&[base], &[]));
    }
}
