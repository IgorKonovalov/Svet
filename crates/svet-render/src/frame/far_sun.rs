//! Static prefiltered far-normal pass (ADR-0122, Plan 0156 Phase 3, `far_sun.wgsl`): each frame
//! computes the dirty clip-level (`1..=3`) tiles ([`crate::gpu_world::sun_term::SunTerms::due`],
//! at most `FAR_SUN_TILES`) into the `rg32uint` `level_store` texture array, followed by a mip
//! pass over level-3 tiles. Purely geometric and sun-invariant: never reads sky/sun uniforms and
//! never triggers dispatches when the sun moves.

use super::compose::{
    COMMON_WGSL, HITREC_WGSL, LOD_ORIGIN_CAMERA_WGSL, MIRROR_WGSL, SUN_TERM_WGSL, compose_for,
};
use super::*;
use crate::gpu_world::sun_term::{FAR_SUN_TILES, SunTile};

const FAR_SUN_WGSL: &str = include_str!("../shaders/far_sun.wgsl");

/// The modules the static far-normal pass composes after the prelude.
pub(super) const FAR_SUN_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    HITREC_WGSL,
    SUN_TERM_WGSL,
    FAR_SUN_WGSL,
];

/// The map cells of a tile along each axis over a workgroup's edge: a tile's workgroups along
/// x and y.
const GROUPS_PER_TILE: u32 = 32 / 8;

/// The pass's source as its pipeline composes it for `shader_f16`.
pub(super) fn far_sun_source_for(shader_f16: bool) -> String {
    compose_for(FAR_SUN_MODULES, shader_f16)
}

/// What the static far-normal pass wrote in the last frame that ran it, or in a drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunTermRun {
    /// Tiles written.
    pub tiles: u32,
    /// Map cells written: 1024 a tile.
    pub walks: u64,
}

/// The pass's pipelines, layouts and buffers. Both compute pipelines build lazily on the first
/// dispatch.
pub(crate) struct FarSun {
    pipeline: std::sync::OnceLock<wgpu::ComputePipeline>,
    layouts: [wgpu::BindGroupLayout; 2],
    /// The store's mips over level 3 (`far_sun_mips`) and its group 1's layout.
    mips: std::sync::OnceLock<wgpu::ComputePipeline>,
    mips_layout: wgpu::BindGroupLayout,
    /// The modules a reload swapped in, which lazy pipeline builds join.
    overrides: ModuleOverrides,
    tiles: wgpu::Buffer,
    params: wgpu::Buffer,
    far: wgpu::Buffer,
    /// The last frame's run (`crate::debug::sun_term_run`).
    pub(super) last: std::sync::Mutex<SunTermRun>,
}

impl FarSun {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let c = wgpu::ShaderStages::COMPUTE;
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tops = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Sint,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let store_out = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rg32Uint,
                view_dimension,
            },
            count: None,
        };
        let read = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let stored = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let d2 = wgpu::TextureViewDimension::D2;
        let arr = wgpu::TextureViewDimension::D2Array;
        let world = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far sun world"),
            entries: &[
                uniform(0),
                read(1),
                read(2),
                read(3),
                read(4),
                read(7),
                read(8),
                read(9),
                uniform(20),
                tops(21, arr),
            ],
        });
        let own = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far sun"),
            entries: &[read(0), store_out(2, arr)],
        });
        let mips_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far sun mips"),
            entries: &[read(0), stored(6, arr), store_out(7, d2), store_out(8, d2)],
        });
        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let u = wgpu::BufferUsages::UNIFORM;
        Self {
            pipeline: std::sync::OnceLock::new(),
            layouts: [world, own],
            mips: std::sync::OnceLock::new(),
            mips_layout,
            overrides: ModuleOverrides::new(),
            tiles: buffer(
                "far sun tiles",
                FAR_SUN_TILES * 16,
                wgpu::BufferUsages::STORAGE,
            ),
            params: buffer("far sun params", std::mem::size_of::<Params>(), u),
            far: buffer(
                "far sun far",
                std::mem::size_of::<far_field::FarUniform>(),
                u,
            ),
            last: std::sync::Mutex::default(),
        }
    }

    pub(super) fn main_built(&self) -> bool {
        self.pipeline.get().is_some()
    }

    pub(super) fn mips_built(&self) -> bool {
        self.mips.get().is_some()
    }

    pub(super) fn main_pipeline(&self, device: &wgpu::Device) -> &wgpu::ComputePipeline {
        self.pipeline.get_or_init(|| {
            pipeline_over(
                device,
                "far sun",
                FAR_SUN_MODULES,
                &self.overrides,
                &[Some(&self.layouts[0]), Some(&self.layouts[1])],
                "far_sun",
                &[],
            )
        })
    }

    pub(super) fn mips_pipeline(&self, device: &wgpu::Device) -> &wgpu::ComputePipeline {
        self.mips.get_or_init(|| {
            pipeline_over(
                device,
                "far sun mips",
                FAR_SUN_MODULES,
                &self.overrides,
                &[Some(&self.layouts[0]), Some(&self.mips_layout)],
                "far_sun_mips",
                &[],
            )
        })
    }

    /// Rebuilds the built far-normal pipelines under `overrides` inside a validation error scope
    /// when `changed` touches any of [`FAR_SUN_MODULES`].
    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<(Option<wgpu::ComputePipeline>, Option<wgpu::ComputePipeline>), String> {
        if !joins(FAR_SUN_MODULES, changed) {
            return Ok((None, None));
        }
        let composed = compose_over_for(FAR_SUN_MODULES, overrides, device_has_f16(device));
        let main = if self.pipeline.get().is_some() {
            Some(checked_pipeline(
                device,
                "far sun",
                &composed,
                &[Some(&self.layouts[0]), Some(&self.layouts[1])],
                "far_sun",
                &[],
            )?)
        } else {
            None
        };
        let mips = if self.mips.get().is_some() {
            Some(checked_pipeline(
                device,
                "far sun mips",
                &composed,
                &[Some(&self.layouts[0]), Some(&self.mips_layout)],
                "far_sun_mips",
                &[],
            )?)
        } else {
            None
        };
        Ok((main, mips))
    }

    /// Swaps in rebuilt far-normal pipelines and stores `overrides` for later lazy builds.
    pub(super) fn swap(
        &mut self,
        rebuilt: (Option<wgpu::ComputePipeline>, Option<wgpu::ComputePipeline>),
        overrides: &ModuleOverrides,
    ) {
        if let Some(p) = rebuilt.0 {
            self.pipeline = std::sync::OnceLock::from(p);
        }
        if let Some(p) = rebuilt.1 {
            self.mips = std::sync::OnceLock::from(p);
        }
        self.overrides.clone_from(overrides);
    }
}

impl Frame {
    /// Writes the pass's geometric uniforms for `world`; called only when at least one dirty
    /// clip-level tile is due to dispatch.
    fn write_far_sun_uniforms(&self, world: &GpuWorld) {
        let fs = &self.far_sun;
        let e = world.window();
        let params = Params {
            window_min: e.min.0,
            voxel_size: world.voxel_size(),
            window_size: e.size(),
            units_per_shard: world.shard_layout().units_per_shard,
            store_size: [0, 0, 0, world.shard_layout().shard_magic() as i32],
            forced_level: 1,
            ..bytemuck::Zeroable::zeroed()
        };
        let q = &self.queue;
        q.write_buffer(&fs.params, 0, bytemuck::bytes_of(&params));
        q.write_buffer(&fs.far, 0, bytemuck::bytes_of(&self.far.uniform_for(world)));
    }

    /// Records the pass over `tiles` (at most `FAR_SUN_TILES`) into `encoder`, then updates the
    /// two mips over level 3 for any level-3 tiles in the batch.
    fn dispatch_far_sun(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        tiles: &[SunTile],
    ) {
        let fs = &self.far_sun;
        let ids: Vec<[i32; 4]> = tiles
            .iter()
            .map(|t| [i32::from(t.layer), t.col[0], t.col[1], 0])
            .collect();
        self.queue
            .write_buffer(&fs.tiles, 0, bytemuck::cast_slice(&ids));
        let [level_store, store_mips] = world.sun_store();
        let view = |t: &wgpu::Texture, dimension| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let mip = |t: &wgpu::Texture, m| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_mip_level: m,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let arr = wgpu::TextureViewDimension::D2Array;
        let levels = view(world.level_columns(), arr);
        let level_store_v = view(level_store, arr);
        fn buf(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: b.as_entire_binding(),
            }
        }
        fn tex(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(v),
            }
        }
        let g0 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far sun world"),
            layout: &fs.layouts[0],
            entries: &[
                buf(0, &fs.params),
                buf(1, world.pool_shard(0)),
                buf(2, world.records()),
                buf(3, world.table()),
                buf(4, world.materials()),
                buf(7, world.pool_shard(1)),
                buf(8, world.pool_shard(2)),
                buf(9, world.pool_shard(3)),
                buf(20, &fs.far),
                tex(21, &levels),
            ],
        });
        let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far sun"),
            layout: &fs.layouts[1],
            entries: &[buf(0, &fs.tiles), tex(2, &level_store_v)],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("far sun"),
            timestamp_writes: None,
        });
        pass.set_pipeline(fs.main_pipeline(&self.device));
        pass.set_bind_group(0, &g0, &[]);
        pass.set_bind_group(1, &g1, &[]);
        pass.dispatch_workgroups(GROUPS_PER_TILE, GROUPS_PER_TILE, tiles.len() as u32);
        drop(pass);
        if !tiles
            .iter()
            .any(|t| t.layer == svet_world::lod::CLIP_LEVELS)
        {
            return;
        }
        let (m1, m2) = (mip(store_mips, 0), mip(store_mips, 1));
        let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far sun mips"),
            layout: &fs.mips_layout,
            entries: &[
                buf(0, &fs.tiles),
                tex(6, &level_store_v),
                tex(7, &m1),
                tex(8, &m2),
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("far sun mips"),
            timestamp_writes: None,
        });
        pass.set_pipeline(fs.mips_pipeline(&self.device));
        pass.set_bind_group(0, &g0, &[]);
        pass.set_bind_group(1, &g1, &[]);
        pass.dispatch_workgroups(GROUPS_PER_TILE / 2, GROUPS_PER_TILE / 2, tiles.len() as u32);
    }

    /// The frame's step of static far-normal tiles: dispatches at most `FAR_SUN_TILES` dirty
    /// clip-level tiles nearest `eye` (voxels). Sun-invariant: does not consult the sky or sun
    /// direction.
    pub(super) fn encode_far_sun(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        eye: [f32; 3],
    ) {
        profiling::scope!("far sun term");
        let eye = [f64::from(eye[0]), f64::from(eye[1])];
        let mut run = SunTermRun::default();
        if self.far.on && world.far().is_some() {
            let mut sun = world.sun_terms();
            let tiles = sun.due(eye);
            if !tiles.is_empty() {
                self.write_far_sun_uniforms(world);
                self.dispatch_far_sun(encoder, world, &tiles);
                sun.stamp(&tiles);
                run = SunTermRun {
                    tiles: tiles.len() as u32,
                    walks: tiles.len() as u64 * 1024,
                };
            }
        }
        *self
            .far_sun
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = run;
    }

    /// Runs the static far-normal pass until no dirty clip-level tile of `world` remains for an
    /// eye at `eye` (voxels). Sun-invariant: works even before any sky or sun is configured.
    /// Requires the far field to be enabled on this frame (`Frame::set_far_field(true, ...)`) and
    /// resident on `world`; returns `SunTermRun::default()` otherwise.
    pub fn drain_sun_terms(&self, world: &GpuWorld, eye: [f32; 3]) -> SunTermRun {
        profiling::scope!("far sun term: drain");
        if !self.far.on || world.far().is_none() {
            return SunTermRun::default();
        }
        self.write_far_sun_uniforms(world);
        let eye = [f64::from(eye[0]), f64::from(eye[1])];
        let n = world.sun_terms().drain(eye, |tiles| {
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("far sun drain"),
                });
            self.dispatch_far_sun(&mut enc, world, tiles);
            self.queue.submit([enc.finish()]);
        });
        SunTermRun {
            tiles: n as u32,
            walks: n as u64 * 1024,
        }
    }
}
