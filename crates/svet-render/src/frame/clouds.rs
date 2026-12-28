//! Frame-side GPU resources, lazy 3D noise bake, quarter-res temporal cumulus targets, `192 x 64`
//! `cloud_sky` LUT and `@group(1)` bind groups for the volumetric cloud pipeline (ADR-0030,
//! Plan 0187).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use super::*;
use crate::clouds::{
    BsmFrame, CLOUD_BASE_MIPS, CLOUD_BASE_RES, CLOUD_BSM_RES, CLOUD_DETAIL_MIPS, CLOUD_DETAIL_RES,
    CLOUD_FLAG_ACTIVE, CLOUD_FLAG_BSM, CLOUD_FLAG_CIRRUS, CLOUD_FLAG_CUMULUS,
    CLOUD_FLAG_EVERY_PIXEL, CLOUD_FLAG_SKY_LUT, CLOUD_SKY_SIZE, CloudQuality, CloudUniform, Clouds,
    compute_bsm_frame,
};

pub(crate) const CLOUDS_COMMON_WGSL: &str = include_str!("../shaders/clouds_common.wgsl");
pub(crate) const CLOUD_NOISE_WGSL: &str = include_str!("../shaders/cloud_noise.wgsl");
pub(crate) const CLOUD_MARCH_WGSL: &str = include_str!("../shaders/cloud_march.wgsl");
pub(crate) const CLOUD_RECONSTRUCT_WGSL: &str = include_str!("../shaders/cloud_reconstruct.wgsl");
pub(crate) const CLOUD_SKY_WGSL: &str = include_str!("../shaders/cloud_sky.wgsl");
pub(crate) const CLOUD_BSM_WGSL: &str = include_str!("../shaders/cloud_bsm.wgsl");

/// Compute workgroup edge for 3D noise bake passes (`@workgroup_size(4, 4, 4)`).
const NOISE_WG: u32 = 4;

/// Seeded 3D Perlin-Worley base (`128^3`, 8 mips) and Worley detail (`32^3`, 6 mips) volumes.
pub(super) struct CloudNoise {
    pub(super) seed: u32,
    pub(super) base: wgpu::Texture,
    pub(super) detail: wgpu::Texture,
    pub(super) baked: AtomicBool,
}

fn tex_3d_rgba8(device: &wgpu::Device, label: &str, edge: u32, mips: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: edge,
            height: edge,
            depth_or_array_layers: edge,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn tex_2d(
    device: &wgpu::Device,
    label: &str,
    [w, h]: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn mipped_3d_bytes(edge: u32, mips: u32) -> u64 {
    let mut total = 0u64;
    for m in 0..mips {
        let s = u64::from((edge >> m).max(1));
        total += s * s * s * 4;
    }
    total
}

impl CloudNoise {
    fn new(device: &wgpu::Device, seed: u32) -> Self {
        Self {
            seed,
            base: tex_3d_rgba8(device, "cloud noise base", CLOUD_BASE_RES, CLOUD_BASE_MIPS),
            detail: tex_3d_rgba8(
                device,
                "cloud noise detail",
                CLOUD_DETAIL_RES,
                CLOUD_DETAIL_MIPS,
            ),
            baked: AtomicBool::new(false),
        }
    }

    fn bytes(&self) -> u64 {
        mipped_3d_bytes(CLOUD_BASE_RES, CLOUD_BASE_MIPS)
            + mipped_3d_bytes(CLOUD_DETAIL_RES, CLOUD_DETAIL_MIPS)
    }
}

/// Quarter-res temporal cumulus targets, `192 x 64` `cloud_sky` hemisphere LUT and double-buffered
/// `512^2` Beer Shadow Maps, lazily allocated on the first active cloud frame.
pub(super) struct CloudTargets {
    pub(super) size: [u32; 2],
    pub(super) march_color: wgpu::Texture,
    pub(super) march_depth: wgpu::Texture,
    pub(super) hist_color: [wgpu::Texture; 2],
    pub(super) hist_depth: [wgpu::Texture; 2],
    pub(super) sky_lut: wgpu::Texture,
    pub(super) bsm: [wgpu::Texture; 2],
}

impl CloudTargets {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let r32 = wgpu::TextureFormat::R32Float;
        let bsm_size = [CLOUD_BSM_RES, CLOUD_BSM_RES];
        Self {
            size,
            march_color: tex_2d(device, "cloud march color", size, f16),
            march_depth: tex_2d(device, "cloud march depth", size, r32),
            hist_color: [
                tex_2d(device, "cloud hist color 0", size, f16),
                tex_2d(device, "cloud hist color 1", size, f16),
            ],
            hist_depth: [
                tex_2d(device, "cloud hist depth 0", size, r32),
                tex_2d(device, "cloud hist depth 1", size, r32),
            ],
            sky_lut: tex_2d(device, "cloud sky lut", CLOUD_SKY_SIZE, f16),
            bsm: [
                tex_2d(device, "cloud bsm 0", bsm_size, f16),
                tex_2d(device, "cloud bsm 1", bsm_size, f16),
            ],
        }
    }

    fn bytes(&self) -> u64 {
        let q = u64::from(self.size[0]) * u64::from(self.size[1]);
        let bsm = u64::from(CLOUD_BSM_RES) * u64::from(CLOUD_BSM_RES);
        // 3 x rgba16float + 3 x r32float + 192 x 64 rgba16float + 2 x 512^2 rgba16float
        q * (3 * 8 + 3 * 4)
            + u64::from(CLOUD_SKY_SIZE[0]) * u64::from(CLOUD_SKY_SIZE[1]) * 8
            + bsm * 2 * 8
    }
}

fn placeholder_2d_f16(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    texel: [u16; 4],
) -> wgpu::Texture {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        t.as_image_copy(),
        bytemuck::bytes_of(&texel),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        t.size(),
    );
    t
}

/// Per-frame volumetric cloud state owned by [`Frame`].
pub(super) struct CloudState {
    pub(super) quality: CloudQuality,
    pub(super) config: Option<Clouds>,
    pub(super) noise: OnceLock<CloudNoise>,
    pub(super) targets: OnceLock<CloudTargets>,
    pub(super) uniform: wgpu::Buffer,
    /// `1 x 1` identity cloud frame (`L = 0, T = 1.0`, `0x3C00` in f16).
    placeholder_frame: wgpu::Texture,
    /// `1 x 1 x 1` placeholder 3D texture for cirrus-only `cloud_sky` runs (`0 B` noise bake).
    placeholder_3d: wgpu::Texture,
    /// Whether `hist_color[prev]` holds valid reconstructed cumulus history.
    pub(super) history_ready: AtomicBool,
    /// Previous frame's Beer Shadow Map frame for `fsr2/input.wgsl` shadow-edge reactive mask.
    prev_bsm: Mutex<Option<BsmFrame>>,
    /// Test hook forcing `1x1` cloud march when enabled.
    pub(super) every_pixel: bool,
}

impl CloudState {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let placeholder_frame =
            placeholder_2d_f16(device, queue, "cloud frame placeholder", [0, 0, 0, 0x3C00]);
        let placeholder_3d = tex_3d_rgba8(device, "cloud noise placeholder 3d", 1, 1);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud uniform"),
            size: size_of::<CloudUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            // Starts at `Medium` (`RenderSettings::default`) with `config: None`, so bare
            // `Frame::new` holds `0 B` of cloud textures until `set_clouds(Some(..))` activates.
            quality: CloudQuality::Medium,
            config: None,
            noise: OnceLock::new(),
            targets: OnceLock::new(),
            uniform,
            placeholder_frame,
            placeholder_3d,
            history_ready: AtomicBool::new(false),
            prev_bsm: Mutex::new(None),
            every_pixel: false,
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.noise.get().map_or(0, CloudNoise::bytes)
            + self.targets.get().map_or(0, CloudTargets::bytes)
    }

    pub(super) fn ensure_noise(&self, device: &wgpu::Device, seed: u32) -> &CloudNoise {
        self.noise.get_or_init(|| CloudNoise::new(device, seed))
    }

    pub(super) fn ensure_targets(&self, device: &wgpu::Device, size: [u32; 2]) -> &CloudTargets {
        self.targets.get_or_init(|| CloudTargets::new(device, size))
    }

    pub(super) fn noise_base(&self) -> Option<&wgpu::Texture> {
        self.noise.get().map(|n| &n.base)
    }

    pub(super) fn noise_detail(&self) -> Option<&wgpu::Texture> {
        self.noise.get().map(|n| &n.detail)
    }

    pub(super) fn sky_lut(&self) -> Option<&wgpu::Texture> {
        self.targets.get().map(|t| &t.sky_lut)
    }

    pub(super) fn frame_tex(&self, cur: usize) -> Option<&wgpu::Texture> {
        self.targets.get().map(|t| &t.hist_color[cur])
    }

    pub(super) fn bsm_tex(&self, cur: usize) -> Option<&wgpu::Texture> {
        self.targets.get().map(|t| &t.bsm[cur])
    }

    pub(super) fn bsm_tex_or_placeholder(&self, cur: usize) -> &wgpu::Texture {
        self.bsm_tex(cur).unwrap_or(&self.placeholder_frame)
    }

    pub(super) fn reset_temporal(&self) {
        self.history_ready.store(false, Ordering::Relaxed);
        *self
            .prev_bsm
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    pub(super) fn clear_targets(&mut self) {
        self.targets = OnceLock::new();
        self.reset_temporal();
    }
}

/// Per-encode bind groups and grid sizes for the active cloud compute passes.
pub(super) struct CloudPassBinds {
    pub(super) uniform_bind: wgpu::BindGroup,
    pub(super) sky_bind: Option<wgpu::BindGroup>,
    pub(super) bsm_bind: Option<wgpu::BindGroup>,
    pub(super) march_bind: Option<wgpu::BindGroup>,
    pub(super) recon_bind: Option<wgpu::BindGroup>,
    pub(super) quarter_size: [u32; 2],
}

/// `@group(1)` layout for `composite`, `liquid` and `sky_irradiance`: `CloudUniform` plus
/// `cloud_frame` and `cloud_sky` (`2` sampled textures total so `composite` stays at `23 <= 24`,
/// ADR-0030).
pub(super) fn clouds_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    io_layout_at(
        device,
        "clouds",
        &[(0, Io::Uniform), (1, Io::Float), (2, Io::Float)],
    )
}

/// `@group(1)` layout for `sky_light`, `sky_aerial`, `froxel_scatter` and `fsr2/input`:
/// `CloudUniform` plus current and previous `512^2` Beer Shadow Maps (`2` sampled textures,
/// ADR-0030).
pub(super) fn clouds_bsm_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    io_layout_at(
        device,
        "clouds bsm",
        &[(0, Io::Uniform), (1, Io::Float), (2, Io::Float)],
    )
}

/// `@group(1)` layout for cloud producer passes (`cloud_noise`, `cloud_march`,
/// `cloud_reconstruct`, `cloud_sky`, `cloud_bsm`): `CloudUniform` only (`0` textures, avoiding
/// read/write texture aliasing against `@group(2)` storage targets).
pub(super) fn clouds_uniform_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    io_layout_at(device, "clouds uniform", &[(0, Io::Uniform)])
}

fn mip_view(tex: &wgpu::Texture, mip: u32) -> wgpu::TextureView {
    tex.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: mip,
        mip_level_count: Some(1),
        ..Default::default()
    })
}

impl Frame {
    /// Sets the per-frame volumetric cloud and cirrus configuration (`None` disables clouds;
    /// ADR-0030). Listed in [`crate::RenderSettings::NOT_SETTINGS`].
    pub fn set_clouds(&mut self, clouds: Option<Clouds>) {
        let next = clouds.map(Clouds::sanitize);
        let reset = match (self.clouds.config, next) {
            (Some(old), Some(new)) => {
                old.seed != new.seed
                    || (old.coverage - new.coverage).abs() > 0.08
                    || (old.base_m - new.base_m).abs() > 50.0
                    || (old.thickness_m - new.thickness_m).abs() > 50.0
            }
            (None, None) => false,
            _ => true,
        };
        if let Some(c) = next
            && self.clouds.noise.get().is_some_and(|n| n.seed != c.seed)
        {
            self.clouds.noise = OnceLock::new();
            self.binds.clear();
        }
        if reset {
            self.clouds.reset_temporal();
        }
        self.clouds.config = next;
    }

    /// Sets the volumetric cloud quality tier (`RenderSettings::clouds`, `ApplyClass::Live`).
    pub(crate) fn set_clouds_quality(&mut self, quality: CloudQuality) {
        if quality == self.clouds.quality {
            return;
        }
        self.clouds.quality = quality;
        self.clouds.reset_temporal();
        if quality == CloudQuality::Off {
            self.clouds.noise = OnceLock::new();
            self.clouds.targets = OnceLock::new();
            self.binds.clear();
        }
    }

    /// Whether the cloud system is active on this encode.
    pub(super) fn clouds_active(&self) -> bool {
        self.clouds.quality != CloudQuality::Off
            && self.clouds.config.is_some()
            && self.sky.sky.is_some()
            && self.state.look.view.shades()
            && !self.state.look.cutaway
    }

    /// Builds the `CloudUniform` payload for this encode and reports `(uniform, want_cumulus,
    /// want_sky_lut, want_bsm)`.
    fn build_cloud_uniform(
        &self,
        p: &Params,
        keep: Keep,
        qw: u32,
        qh: u32,
    ) -> (CloudUniform, bool, bool, bool) {
        if !self.clouds_active() {
            self.clouds.reset_temporal();
            return (CloudUniform::default(), false, false, false);
        }
        let Some(cfg) = self.clouds.config else {
            self.clouds.reset_temporal();
            return (CloudUniform::default(), false, false, false);
        };
        let has_cumulus = cfg.coverage > 0.0 && cfg.density > 0.0;
        let has_cirrus = cfg.cirrus_coverage > 0.0 && cfg.cirrus_optical_depth > 0.0;
        let want_sky_lut = has_cumulus || has_cirrus;

        let vox_m = p.voxel_size.max(1e-4);
        let alt_offset_m = self
            .sky
            .sky
            .as_ref()
            .map_or(0.0, |s| s.base_altitude_m - s.altitude_zero_z * vox_m);
        let cam_m = [
            p.views[0].origin[0] * vox_m,
            p.views[0].origin[1] * vox_m,
            p.views[0].origin[2] * vox_m + alt_offset_m,
        ];
        let eff_top = {
            let fair = cfg.base_m + cfg.thickness_m;
            let t = ((cfg.coverage - 0.55) / 0.35).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            fair + (cfg.anvil_top_m - fair) * s
        };
        let bsm_frame = if has_cumulus {
            self.sky
                .sky
                .as_ref()
                .and_then(|s| s.key_light())
                .and_then(|(_, body)| {
                    compute_bsm_frame(cam_m, body.direction, alt_offset_m, eff_top)
                })
        } else {
            None
        };
        let want_bsm = bsm_frame.is_some();

        let mut flags = CLOUD_FLAG_ACTIVE;
        if has_cumulus {
            flags |= CLOUD_FLAG_CUMULUS;
        }
        if has_cirrus {
            flags |= CLOUD_FLAG_CIRRUS;
        }
        if want_bsm {
            flags |= CLOUD_FLAG_BSM;
        }
        if want_sky_lut {
            flags |= CLOUD_FLAG_SKY_LUT;
        }
        if self.clouds.every_pixel {
            flags |= CLOUD_FLAG_EVERY_PIXEL;
        }

        let near_shell = cam_m[2] >= (cfg.base_m - 150.0) && cam_m[2] <= (eff_top + 150.0);
        let hist_valid = if keep == Keep::History && has_cumulus {
            let frame_ok = (p.history & 1) != 0 && (p.lighting & LIGHTING_SKY_CHANGED) == 0;
            let was_ready = self.clouds.history_ready.swap(true, Ordering::Relaxed);
            frame_ok && was_ready
        } else {
            self.clouds.reset_temporal();
            false
        };

        let mut prev_slot = self
            .clouds
            .prev_bsm
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev_bsm = if keep == Keep::History && (p.history & 1) != 0 {
            *prev_slot
        } else {
            None
        };
        *prev_slot = if keep == Keep::History {
            bsm_frame
        } else {
            None
        };
        drop(prev_slot);

        let grid_flags = u32::from(hist_valid) | (u32::from(near_shell) << 1);
        let (bsm_origin, bsm_right, bsm_up, bsm_dir) = match bsm_frame {
            Some(f) => (f.origin, f.right, f.up, f.dir),
            None => ([0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]),
        };
        let (bsm_prev_origin, bsm_prev_right, bsm_prev_up) = match prev_bsm {
            Some(f) => (
                [f.origin[0], f.origin[1], f.origin[2], 1.0],
                f.right,
                [f.up[0], f.up[1], f.up[2], 0.0],
            ),
            None => ([0.0; 4], [0.0; 4], [0.0; 4]),
        };
        let u = CloudUniform {
            info: [flags, self.clouds.quality as u32, 0, cfg.seed],
            shell: [cfg.coverage, cfg.density, cfg.base_m, cfg.thickness_m],
            upper: [
                cfg.anvil_top_m,
                cfg.cirrus_coverage,
                cfg.cirrus_optical_depth,
                cfg.time_s,
            ],
            wind: [
                cfg.wind_m_s[0],
                cfg.wind_m_s[1],
                self.clouds.quality.detail_weight(),
                self.clouds.quality.march_steps() as f32,
            ],
            grid: [qw, qh, self.state.frame, grid_flags],
            bsm_origin,
            bsm_right,
            bsm_up,
            bsm_dir,
            bsm_prev_origin,
            bsm_prev_right,
            bsm_prev_up,
        };
        (u, has_cumulus, want_sky_lut, want_bsm)
    }

    /// Writes `CloudUniform`, encodes the one-time lazy 3D noise bake when needed, and returns
    /// the `@group(1)` `Group::Clouds` and `Group::CloudsBsm` bind groups plus optional producer
    /// pass bind groups.
    pub(super) fn prepare_clouds(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        p: &Params,
        skirt_tex: &wgpu::Texture,
        keep: Keep,
    ) -> (wgpu::BindGroup, wgpu::BindGroup, Option<CloudPassBinds>) {
        let device = &self.device;
        let qw = self.targets.width.div_ceil(2);
        let qh = self.targets.height.div_ceil(2);
        let (u, want_cumulus, want_sky_lut, want_bsm) = self.build_cloud_uniform(p, keep, qw, qh);
        self.queue
            .write_buffer(&self.clouds.uniform, 0, bytemuck::bytes_of(&u));

        let mut base_noise_tex = &self.clouds.placeholder_3d;
        let mut detail_noise_tex = &self.clouds.placeholder_3d;
        if want_cumulus && let Some(cfg) = self.clouds.config {
            let noise = self.clouds.ensure_noise(device, cfg.seed);
            if !noise.baked.swap(true, Ordering::Relaxed) {
                self.encode_cloud_noise(encoder, noise);
            }
            base_noise_tex = &noise.base;
            detail_noise_tex = &noise.detail;
        }

        let (c, q) = (self.cur, self.cur ^ 1);
        let mut frame_tex = &self.clouds.placeholder_frame;
        let mut sky_tex = &self.clouds.placeholder_frame;
        let mut bsm_cur_tex = &self.clouds.placeholder_frame;
        let mut bsm_prev_tex = &self.clouds.placeholder_frame;
        let pass_binds = if want_sky_lut {
            let ct = self.clouds.ensure_targets(device, [qw, qh]);
            frame_tex = &ct.hist_color[c];
            sky_tex = &ct.sky_lut;
            if want_bsm {
                bsm_cur_tex = &ct.bsm[c];
                bsm_prev_tex = &ct.bsm[q];
            }
            let uniform_bind = self.binds.io_at(
                device,
                &self.pipes.clouds_uniform_layout,
                &[0],
                &[Res::Buf(&self.clouds.uniform)],
            );
            let sky_bind = Some(self.binds.io(
                device,
                self.pipes.layout(P_CLOUD_SKY),
                &[
                    Res::Tex(base_noise_tex),
                    Res::Tex(detail_noise_tex),
                    Res::Tex(&ct.sky_lut),
                ],
            ));
            let bsm_bind = want_bsm.then(|| {
                self.binds.io(
                    device,
                    self.pipes.layout(P_CLOUD_BSM),
                    &[
                        Res::Tex(base_noise_tex),
                        Res::Tex(detail_noise_tex),
                        Res::Tex(&ct.bsm[c]),
                    ],
                )
            });
            let (march_bind, recon_bind) = if want_cumulus {
                let m = self.binds.io(
                    device,
                    self.pipes.layout(P_CLOUD_MARCH),
                    &[
                        Res::Tex(base_noise_tex),
                        Res::Tex(detail_noise_tex),
                        Res::Buf(&self.sky.irradiance),
                        Res::Tex(&ct.march_color),
                        Res::Tex(&ct.march_depth),
                        Res::Tex(&self.targets.hit_pos[c]),
                        Res::Tex(skirt_tex),
                    ],
                );
                let r = self.binds.io(
                    device,
                    self.pipes.layout(P_CLOUD_RECONSTRUCT),
                    &[
                        Res::Tex(&ct.march_color),
                        Res::Tex(&ct.march_depth),
                        Res::Tex(&ct.hist_color[q]),
                        Res::Tex(&ct.hist_depth[q]),
                        Res::Tex(&ct.hist_color[c]),
                        Res::Tex(&ct.hist_depth[c]),
                        Res::Tex(&self.targets.hit_pos[c]),
                        Res::Tex(skirt_tex),
                    ],
                );
                (Some(m), Some(r))
            } else {
                (None, None)
            };
            Some(CloudPassBinds {
                uniform_bind,
                sky_bind,
                bsm_bind,
                march_bind,
                recon_bind,
                quarter_size: ct.size,
            })
        } else {
            None
        };

        let clouds_bind = self.binds.io_at(
            device,
            &self.pipes.clouds_layout,
            &[0, 1, 2],
            &[
                Res::Buf(&self.clouds.uniform),
                Res::Tex(frame_tex),
                Res::Tex(sky_tex),
            ],
        );
        let clouds_bsm_bind = self.binds.io_at(
            device,
            &self.pipes.clouds_bsm_layout,
            &[0, 1, 2],
            &[
                Res::Buf(&self.clouds.uniform),
                Res::Tex(bsm_cur_tex),
                Res::Tex(bsm_prev_tex),
            ],
        );
        (clouds_bind, clouds_bsm_bind, pass_binds)
    }

    /// Builds the dispatches for `cloud sky`, `cloud bsm`, `cloud march`, and `cloud reconstruct`.
    pub(super) fn cloud_dispatches<'a>(
        &'a self,
        world: &'a wgpu::BindGroup,
        binds: Option<&'a CloudPassBinds>,
    ) -> [Dispatches<'a>; 4] {
        let Some(cb) = binds else {
            return [Dispatches::default(); 4];
        };
        let device = &self.device;
        let sky_d = cb.sky_bind.as_ref().map_or_else(Dispatches::default, |b| {
            let wgs = CLOUD_SKY_SIZE.map(|n| n.div_ceil(WORKGROUP));
            Dispatches::one(Dispatch {
                pipeline: self.pipes.pipeline(device, P_CLOUD_SKY),
                groups: [Some(world), Some(&cb.uniform_bind), Some(b), None],
                workgroups: [wgs[0], wgs[1], 1],
                indirect: None,
            })
        });
        let bsm_d = cb.bsm_bind.as_ref().map_or_else(Dispatches::default, |b| {
            let wg = CLOUD_BSM_RES.div_ceil(WORKGROUP);
            Dispatches::one(Dispatch {
                pipeline: self.pipes.pipeline(device, P_CLOUD_BSM),
                groups: [Some(world), Some(&cb.uniform_bind), Some(b), None],
                workgroups: [wg, wg, 1],
                indirect: None,
            })
        });
        let q_wgs = cb.quarter_size.map(|n| n.div_ceil(WORKGROUP));
        let march_d = cb
            .march_bind
            .as_ref()
            .map_or_else(Dispatches::default, |b| {
                Dispatches::one(Dispatch {
                    pipeline: self.pipes.pipeline(device, P_CLOUD_MARCH),
                    groups: [Some(world), Some(&cb.uniform_bind), Some(b), None],
                    workgroups: [q_wgs[0], q_wgs[1], 1],
                    indirect: None,
                })
            });
        let recon_d = cb
            .recon_bind
            .as_ref()
            .map_or_else(Dispatches::default, |b| {
                Dispatches::one(Dispatch {
                    pipeline: self.pipes.pipeline(device, P_CLOUD_RECONSTRUCT),
                    groups: [Some(world), Some(&cb.uniform_bind), Some(b), None],
                    workgroups: [q_wgs[0], q_wgs[1], 1],
                    indirect: None,
                })
            });
        [sky_d, bsm_d, march_d, recon_d]
    }

    /// Records the one-time seeded 3D Perlin-Worley base (`128^3` + 7 mips) and Worley detail
    /// (`32^3` + 5 mips) compute passes into `encoder`.
    fn encode_cloud_noise(&self, encoder: &mut wgpu::CommandEncoder, noise: &CloudNoise) {
        let device = &self.device;
        let u_bind = self.binds.io_at(
            device,
            &self.pipes.clouds_uniform_layout,
            &[0],
            &[Res::Buf(&self.clouds.uniform)],
        );
        let base_view0 = mip_view(&noise.base, 0);
        let base_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud noise base"),
            layout: self.pipes.layout(P_CLOUD_NOISE_BASE),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&base_view0),
            }],
        });
        let detail_view0 = mip_view(&noise.detail, 0);
        let detail_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud noise detail"),
            layout: self.pipes.layout(P_CLOUD_NOISE_DETAIL),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&detail_view0),
            }],
        });

        let mip_layout = self.pipes.layout(P_CLOUD_NOISE_MIP);
        let make_mip_binds = |tex: &wgpu::Texture, edge: u32, mips: u32| {
            let mut out = Vec::with_capacity((mips - 1) as usize);
            for m in 1..mips {
                let src = mip_view(tex, m - 1);
                let dst = mip_view(tex, m);
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("cloud noise mip"),
                    layout: mip_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&src),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&dst),
                        },
                    ],
                });
                let dim = (edge >> m).max(1);
                out.push((bg, dim.div_ceil(NOISE_WG)));
            }
            out
        };
        let base_mips = make_mip_binds(&noise.base, CLOUD_BASE_RES, CLOUD_BASE_MIPS);
        let detail_mips = make_mip_binds(&noise.detail, CLOUD_DETAIL_RES, CLOUD_DETAIL_MIPS);

        let p_base = self.pipes.pipeline(device, P_CLOUD_NOISE_BASE);
        let p_detail = self.pipes.pipeline(device, P_CLOUD_NOISE_DETAIL);
        let p_mip = self.pipes.pipeline(device, P_CLOUD_NOISE_MIP);

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cloud noise"),
            timestamp_writes: None,
        });
        let b_wg = CLOUD_BASE_RES.div_ceil(NOISE_WG);
        pass.set_pipeline(p_base);
        pass.set_bind_group(1, &u_bind, &[]);
        pass.set_bind_group(2, &base_bind, &[]);
        pass.dispatch_workgroups(b_wg, b_wg, b_wg);

        let d_wg = CLOUD_DETAIL_RES.div_ceil(NOISE_WG);
        pass.set_pipeline(p_detail);
        pass.set_bind_group(1, &u_bind, &[]);
        pass.set_bind_group(2, &detail_bind, &[]);
        pass.dispatch_workgroups(d_wg, d_wg, d_wg);

        pass.set_pipeline(p_mip);
        for (bg, wg) in &base_mips {
            pass.set_bind_group(1, &u_bind, &[]);
            pass.set_bind_group(2, bg, &[]);
            pass.dispatch_workgroups(*wg, *wg, *wg);
        }
        for (bg, wg) in &detail_mips {
            pass.set_bind_group(1, &u_bind, &[]);
            pass.set_bind_group(2, bg, &[]);
            pass.dispatch_workgroups(*wg, *wg, *wg);
        }
    }
}
