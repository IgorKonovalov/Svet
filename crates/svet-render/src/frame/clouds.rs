//! Frame-side GPU resources, lazy 3D noise bake and `@group(1)` bind groups for the volumetric
//! cloud pipeline (ADR-0030, Plan 0187).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::clouds::{
    CLOUD_BASE_MIPS, CLOUD_BASE_RES, CLOUD_DETAIL_MIPS, CLOUD_DETAIL_RES, CLOUD_FLAG_ACTIVE,
    CLOUD_FLAG_CIRRUS, CLOUD_FLAG_EVERY_PIXEL, CloudQuality, CloudUniform, Clouds,
};

pub(crate) const CLOUDS_COMMON_WGSL: &str = include_str!("../shaders/clouds_common.wgsl");
pub(crate) const CLOUD_NOISE_WGSL: &str = include_str!("../shaders/cloud_noise.wgsl");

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
    pub(super) uniform: wgpu::Buffer,
    /// `1 x 1` identity cloud frame (`L = 0, T = 1.0`, `0x3C00` in f16).
    placeholder_frame: wgpu::Texture,
    /// Test hook forcing `1x1` cloud march when enabled (Phase 2).
    pub(super) every_pixel: bool,
}

impl CloudState {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let placeholder_frame =
            placeholder_2d_f16(device, queue, "cloud frame placeholder", [0, 0, 0, 0x3C00]);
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
            uniform,
            placeholder_frame,
            every_pixel: false,
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.noise.get().map_or(0, CloudNoise::bytes)
    }

    pub(super) fn ensure_noise(&self, device: &wgpu::Device, seed: u32) -> &CloudNoise {
        self.noise.get_or_init(|| CloudNoise::new(device, seed))
    }

    pub(super) fn noise_base(&self) -> Option<&wgpu::Texture> {
        self.noise.get().map(|n| &n.base)
    }

    pub(super) fn noise_detail(&self) -> Option<&wgpu::Texture> {
        self.noise.get().map(|n| &n.detail)
    }

    pub(super) fn bound_frame(&self) -> &wgpu::Texture {
        &self.placeholder_frame
    }

    pub(super) fn bound_sky(&self) -> &wgpu::Texture {
        &self.placeholder_frame
    }
}

/// `@group(1)` layout for `composite` and `liquid`: `CloudUniform` plus `cloud_frame` and
/// `cloud_sky` (`2` sampled textures total so `composite` stays at `23 <= 24`, ADR-0030).
pub(super) fn clouds_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    io_layout_at(
        device,
        "clouds",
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
        if let Some(c) = next
            && self.clouds.noise.get().is_some_and(|n| n.seed != c.seed)
        {
            self.clouds.noise = OnceLock::new();
            self.binds.clear();
        }
        self.clouds.config = next;
    }

    /// Sets the volumetric cloud quality tier (`RenderSettings::clouds`, `ApplyClass::Live`).
    pub(crate) fn set_clouds_quality(&mut self, quality: CloudQuality) {
        if quality == self.clouds.quality {
            return;
        }
        self.clouds.quality = quality;
        if quality == CloudQuality::Off {
            self.clouds.noise = OnceLock::new();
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

    /// Writes `CloudUniform`, encodes the one-time lazy 3D noise bake when needed, and returns
    /// the `@group(1)` `Group::Clouds` bind group for `composite` and `liquid`.
    pub(super) fn prepare_clouds(&self, encoder: &mut wgpu::CommandEncoder) -> wgpu::BindGroup {
        let device = &self.device;
        let active = self.clouds_active();
        let mut u = CloudUniform::default();
        if active && let Some(cfg) = self.clouds.config {
            let mut flags = CLOUD_FLAG_ACTIVE;
            if cfg.cirrus_coverage > 0.0 && cfg.cirrus_optical_depth > 0.0 {
                flags |= CLOUD_FLAG_CIRRUS;
            }
            if self.clouds.every_pixel {
                flags |= CLOUD_FLAG_EVERY_PIXEL;
            }
            let qw = self.targets.width.div_ceil(2);
            let qh = self.targets.height.div_ceil(2);
            u = CloudUniform {
                info: [
                    flags,
                    self.clouds.quality as u32,
                    cfg.style as u32,
                    cfg.seed,
                ],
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
                grid: [qw, qh, self.state.frame, 0],
                ..CloudUniform::default()
            };
        }
        self.queue
            .write_buffer(&self.clouds.uniform, 0, bytemuck::bytes_of(&u));

        if active
            && let Some(cfg) = self.clouds.config
            && cfg.coverage > 0.0
            && cfg.density > 0.0
        {
            let noise = self.clouds.ensure_noise(device, cfg.seed);
            if !noise.baked.swap(true, Ordering::Relaxed) {
                self.encode_cloud_noise(encoder, noise);
            }
        }

        self.binds.io_at(
            device,
            &self.pipes.clouds_layout,
            &[0, 1, 2],
            &[
                Res::Buf(&self.clouds.uniform),
                Res::Tex(self.clouds.bound_frame()),
                Res::Tex(self.clouds.bound_sky()),
            ],
        )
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
