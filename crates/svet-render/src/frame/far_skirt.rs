//! Frame-side lazy GPU resources and dispatch planning for the Tier 2 toroidal heightfield far
//! skirt (`ADR-0142`, `Plan 0202`). Allocates `0 B` of full-resolution skirt output and records
//! `0` `"far skirt"` dispatches whenever `GpuWorld::far_skirt` is `None` (caves, bounded rooms,
//! indoor worlds).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::gpu_world::far::skirt::SKIRT_RINGS;

pub(crate) const FAR_SKIRT_WGSL: &str = include_str!("../shaders/far_skirt.wgsl");

/// Overlap band width in metres between `L5`'s `far_limit` and Tier 2 skirt handoff (`256 m`).
pub(crate) const SKIRT_OVERLAP_M: f32 = 256.0;

/// Uniform payload matching `FarSkirtUniform` in `far_skirt.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FarSkirtUniform {
    pub(crate) rings: [[i32; 4]; SKIRT_RINGS],
    pub(crate) range: [f32; 4],
    pub(crate) bounds: [f32; 4],
    pub(crate) flags: [u32; 4],
}

fn skirt_target_tex(device: &wgpu::Device, label: &str, size: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0].max(1),
            height: size[1].max(1),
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
}

fn skirt_sentinel_tex(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("far skirt sentinel"),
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
    let zero: [u16; 4] = [0; 4];
    queue.write_texture(
        t.as_image_copy(),
        bytemuck::bytes_of(&zero),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        t.size(),
    );
    t
}

/// Frame-side state for the Tier 2 toroidal heightfield far skirt (`ADR-0142`).
pub(super) struct FarSkirtState {
    uniform: wgpu::Buffer,
    target: OnceLock<wgpu::Texture>,
    sentinel: wgpu::Texture,
    dispatches: AtomicU32,
}

impl FarSkirtState {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("far skirt uniform"),
            size: size_of::<FarSkirtUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sentinel = skirt_sentinel_tex(device, queue);
        Self {
            uniform,
            target: OnceLock::new(),
            sentinel,
            dispatches: AtomicU32::new(0),
        }
    }

    pub(super) fn ensure_target(&self, device: &wgpu::Device, size: [u32; 2]) -> &wgpu::Texture {
        self.target
            .get_or_init(|| skirt_target_tex(device, "far skirt output", size))
    }

    pub(super) fn clear_target(&mut self) {
        self.target = OnceLock::new();
    }

    pub(super) fn bound_tex(&self, active: bool) -> &wgpu::Texture {
        if active {
            self.target.get().unwrap_or(&self.sentinel)
        } else {
            &self.sentinel
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.target.get().map_or(0, |t| {
            let s = t.size();
            u64::from(s.width) * u64::from(s.height) * 8
        })
    }

    pub(super) fn dispatches(&self) -> u32 {
        self.dispatches.load(Ordering::Relaxed)
    }

    pub(super) fn set_dispatches(&self, n: u32) {
        self.dispatches.store(n, Ordering::Relaxed);
    }
}

impl Frame {
    /// Prepares the `@group(2)` bind group for `"far skirt"` when `far` is on, the world has a
    /// live toroidal heightfield skirt, and the frame is in a shaded non-cutaway view.
    /// Returns `(Some(bind), skirt_tex)` when active, or `(None, sentinel)` when inactive (`0 B`
    /// allocated, `0` dispatches recorded).
    pub(super) fn prepare_far_skirt<'a>(
        &'a self,
        world: &GpuWorld,
    ) -> (Option<wgpu::BindGroup>, &'a wgpu::Texture) {
        let Some(skirt) = world.far_skirt() else {
            self.far_skirt.set_dispatches(0);
            return (None, self.far_skirt.bound_tex(false));
        };
        if !self.far.on || !self.state.look.view.shades() || self.state.look.cutaway {
            self.far_skirt.set_dispatches(0);
            return (None, self.far_skirt.bound_tex(false));
        }

        let t = &self.targets;
        let c = self.cur;
        let out_tex = self
            .far_skirt
            .ensure_target(&self.device, [t.width, t.height]);
        let vox_m = world.voxel_size().max(1.0e-4);
        let far_limit = self.far.switch_t[5].max(16.0);
        let overlap_vox = (SKIRT_OVERLAP_M / vox_m).min(far_limit * 0.5);
        let max_dist_vox = skirt.max_radius_voxels();
        let [min_z, max_z] = skirt.bounds_z();
        let u = FarSkirtUniform {
            rings: skirt.meta(),
            range: [far_limit, overlap_vox, max_dist_vox, vox_m],
            bounds: [max_z as f32, min_z as f32, 0.0, 0.0],
            flags: [1, 0, 0, 0],
        };
        self.queue
            .write_buffer(&self.far_skirt.uniform, 0, bytemuck::bytes_of(&u));

        let tints = world
            .water_tints()
            .unwrap_or_else(|| self.liquid.placeholder_tints());
        let bind = self.binds.io(
            &self.device,
            self.pipes.layout(P_FAR_SKIRT),
            &[
                Res::Tex(skirt.texture()),
                Res::Buf(&self.far_skirt.uniform),
                Res::Tex(&t.hit_pos[c]),
                Res::Tex(&t.hit_info[c]),
                Res::Tex(self.sky.bound_aerial()),
                Res::Buf(&self.sky.irradiance),
                Res::Tex(out_tex),
                Res::Tex(tints),
            ],
        );
        self.far_skirt.set_dispatches(1);
        (Some(bind), out_tex)
    }

    pub(super) fn far_skirt_dispatches<'a>(
        &'a self,
        world: &'a wgpu::BindGroup,
        clouds_bsm: &'a wgpu::BindGroup,
        bind: Option<&'a wgpu::BindGroup>,
        full: [u32; 2],
    ) -> Dispatches<'a> {
        let Some(b) = bind else {
            return Dispatches::default();
        };
        Dispatches::one(Dispatch {
            pipeline: self.pipes.pipeline(&self.device, P_FAR_SKIRT),
            groups: [Some(world), Some(clouds_bsm), Some(b), None],
            workgroups: [full[0], full[1], 1],
            indirect: None,
        })
    }
}
