//! The surface cells' bake (ADR-0114, `surface_bake.wgsl`): each frame the store's batch
//! ([`GpuWorld::surface_take`]) of at most [`SURFACE_BAKE_TILES`] stale tiles, one dispatch of
//! a workgroup a tile, then one dispatch that sets the baked bricks' index words and clears
//! the ones the store let go. A frame with an empty batch dispatches nothing. The pass binds
//! its own copy of the walk's parameters: no skips or masks, a LOD-only chunk at level 1, so
//! a tile's cells do not depend on the eye. Its world group holds what the walk's solid test
//! reaches: the parameters, the pool, the records, the table, the material rows and the
//! material styles (binding 11).

use super::compose::{COMMON_WGSL, HITREC_WGSL, MIRROR_WGSL, WALK_WGSL, compose};
use super::*;
use crate::gpu_world::surface::SurfaceBatch;

const SURFACE_BAKE_WGSL: &str = include_str!("../shaders/surface_bake.wgsl");

/// Stale tiles one frame bakes at most.
pub(crate) const SURFACE_BAKE_TILES: usize = 1024;

/// Index jobs one invocation group of `surface_index` takes.
const INDEX_GROUP: usize = 64;

/// The pass's source as its pipelines compose it.
pub(super) fn surface_bake_source() -> String {
    compose(&[
        COMMON_WGSL,
        MIRROR_WGSL,
        WALK_WGSL,
        HITREC_WGSL,
        SURFACE_BAKE_WGSL,
    ])
}

/// What the surface bake did in the last encoded frame, or in a drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceBakeRun {
    /// Compute dispatches recorded: the bake's and the index pass's.
    pub dispatches: u32,
    /// Tiles written.
    pub tiles: u32,
    /// Index words set or cleared.
    pub index_words: u32,
}

/// The pass: its pipelines, built at the first frame that finds a store, and its last run.
#[derive(Default)]
pub(crate) struct SurfaceBake {
    /// Built lazily: a world with no store (the default) costs no pipeline.
    pipes: std::sync::OnceLock<Pipes>,
    /// The last frame's run (`crate::debug::surface_bake_run`).
    pub(super) last: std::sync::Mutex<SurfaceBakeRun>,
}

/// The pass's pipelines, layouts and buffers.
struct Pipes {
    bake: wgpu::ComputePipeline,
    index: wgpu::ComputePipeline,
    /// The bake's world group and its own, then the index pass's two.
    layouts: [wgpu::BindGroupLayout; 4],
    params: wgpu::Buffer,
    jobs: wgpu::Buffer,
    /// The index jobs, grown to the largest batch; a dispatch covers the frame's jobs alone.
    index_jobs: std::sync::Mutex<wgpu::Buffer>,
}

fn index_buffer(device: &wgpu::Device, jobs: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("surface index jobs"),
        size: (jobs.max(INDEX_GROUP) * 8) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl SurfaceBake {
    /// The pipelines, built on the first call.
    fn pipes(&self, device: &wgpu::Device) -> &Pipes {
        self.pipes.get_or_init(|| Pipes::new(device))
    }
}

impl Pipes {
    fn new(device: &wgpu::Device) -> Self {
        let c = wgpu::ShaderStages::COMPUTE;
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uniform = |b| buffer(b, wgpu::BufferBindingType::Uniform);
        let read = |b| buffer(b, wgpu::BufferBindingType::Storage { read_only: true });
        let write = |b| buffer(b, wgpu::BufferBindingType::Storage { read_only: false });
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let world = layout(
            "surface bake world",
            &[
                uniform(0),
                read(1),
                read(2),
                read(3),
                read(4),
                read(7),
                read(8),
                read(9),
                read(11),
            ],
        );
        let own = layout(
            "surface bake",
            &[
                read(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: c,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Uint,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                    },
                    count: None,
                },
            ],
        );
        let index_params = layout("surface index params", &[uniform(0)]);
        let index_own = layout(
            "surface index",
            &[write(2), write(3), write(4), write(5), read(6)],
        );
        let bake = compute_pipeline(
            device,
            "surface bake",
            surface_bake_source(),
            &[Some(&world), Some(&own)],
            "surface_bake",
        );
        let index = compute_pipeline(
            device,
            "surface index",
            surface_bake_source(),
            &[Some(&index_params), Some(&index_own)],
            "surface_index",
        );
        let buf = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            bake,
            index,
            layouts: [world, own, index_params, index_own],
            params: buf(
                "surface bake params",
                std::mem::size_of::<Params>(),
                wgpu::BufferUsages::UNIFORM,
            ),
            jobs: buf(
                "surface bake jobs",
                SURFACE_BAKE_TILES * 16,
                wgpu::BufferUsages::STORAGE,
            ),
            index_jobs: std::sync::Mutex::new(index_buffer(device, 0)),
        }
    }
}

impl Frame {
    /// Records `batch` into `encoder`: the tiles' dispatch into `store`, then the index
    /// words'. Returns what it recorded.
    fn dispatch_surface(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        store: &wgpu::Texture,
        batch: &SurfaceBatch,
    ) -> SurfaceBakeRun {
        let sb = self.surface_bake.pipes(&self.device);
        let e = world.window();
        let params = Params {
            window_min: e.min.0,
            window_size: e.size(),
            units_per_shard: world.shard_layout().units_per_shard,
            forced_level: 1,
            ..bytemuck::Zeroable::zeroed()
        };
        self.queue
            .write_buffer(&sb.params, 0, bytemuck::bytes_of(&params));
        fn buf(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: b.as_entire_binding(),
            }
        }
        let mut run = SurfaceBakeRun::default();
        if !batch.bakes.is_empty() {
            self.queue
                .write_buffer(&sb.jobs, 0, bytemuck::cast_slice(&batch.bakes));
            let view = store.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            let g0 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface bake world"),
                layout: &sb.layouts[0],
                entries: &[
                    buf(0, &sb.params),
                    buf(1, world.pool_shard(0)),
                    buf(2, world.records()),
                    buf(3, world.table()),
                    buf(4, world.materials()),
                    buf(7, world.pool_shard(1)),
                    buf(8, world.pool_shard(2)),
                    buf(9, world.pool_shard(3)),
                    buf(11, &self.state.emission_scale),
                ],
            });
            let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface bake"),
                layout: &sb.layouts[1],
                entries: &[
                    buf(0, &sb.jobs),
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("surface bake"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&sb.bake);
            pass.set_bind_group(0, &g0, &[]);
            pass.set_bind_group(1, &g1, &[]);
            pass.dispatch_workgroups(batch.bakes.len() as u32, 1, 1);
            run.dispatches += 1;
            run.tiles = batch.bakes.len() as u32;
        }
        if !batch.index.is_empty() {
            let groups = batch.index.len().div_ceil(INDEX_GROUP);
            // A job past the batch's end names no unit.
            let mut jobs = batch.index.clone();
            jobs.resize(groups * INDEX_GROUP, [u32::MAX, 0]);
            let mut held = sb
                .index_jobs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if held.size() < (jobs.len() * 8) as u64 {
                *held = index_buffer(&self.device, jobs.len());
            }
            self.queue
                .write_buffer(&held, 0, bytemuck::cast_slice(&jobs));
            let g0 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface index params"),
                layout: &sb.layouts[2],
                entries: &[buf(0, &sb.params)],
            });
            let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface index"),
                layout: &sb.layouts[3],
                entries: &[
                    buf(2, world.pool_shard(0)),
                    buf(3, world.pool_shard(1)),
                    buf(4, world.pool_shard(2)),
                    buf(5, world.pool_shard(3)),
                    buf(6, &held),
                ],
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("surface index"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&sb.index);
            pass.set_bind_group(0, &g0, &[]);
            pass.set_bind_group(1, &g1, &[]);
            pass.dispatch_workgroups(groups as u32, 1, 1);
            run.dispatches += 1;
            run.index_words = batch.index.len() as u32;
        }
        run
    }

    /// The frame's step of the surface cells: the store's batch recorded into `encoder`.
    /// Nothing with no store or an empty batch.
    pub(super) fn encode_surface_bake(&self, encoder: &mut wgpu::CommandEncoder, world: &GpuWorld) {
        profiling::scope!("surface bake");
        let mut run = SurfaceBakeRun::default();
        if let Some(store) = world.surface_store() {
            let batch = world.surface_take(SURFACE_BAKE_TILES);
            run = self.dispatch_surface(encoder, world, store, &batch);
        }
        *self
            .surface_bake
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = run;
    }

    /// Runs the bake until no tile of `world` is stale, each batch in its own submission.
    pub(crate) fn drain_surface_bake(&self, world: &GpuWorld) -> SurfaceBakeRun {
        profiling::scope!("surface bake: drain");
        let mut total = SurfaceBakeRun::default();
        let Some(store) = world.surface_store() else {
            return total;
        };
        loop {
            let batch = world.surface_take(SURFACE_BAKE_TILES);
            if batch.bakes.is_empty() && batch.index.is_empty() {
                return total;
            }
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("surface bake drain"),
                });
            let run = self.dispatch_surface(&mut enc, world, store, &batch);
            self.queue.submit([enc.finish()]);
            total.dispatches += run.dispatches;
            total.tiles += run.tiles;
            total.index_words += run.index_words;
        }
    }
}
