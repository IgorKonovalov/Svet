//! The sun term's pass (ADR-0112, `far_sun.wgsl`): each frame the stale set's due tiles
//! ([`crate::gpu_world::sun_term::SunTerms::due`], at most `FAR_SUN_TILES`) under the sky's key
//! light, the key's step (`Lighting::key_step`) and the far limit, their ids uploaded, one dispatch
//! over them and their stamps. The fly-through runs the queue to empty
//! ([`Frame::drain_sun_terms`]) from `Run::place_far` at the pre-roll's end. The pass binds its
//! own copies of the frame's parameters, the sky's uniform and the far uniform, written from the
//! world and the frame's state at each dispatch, so it runs before a frame has written them.
//!
//! The pass writes the prefiltered store (ADR-0112 as revised): a tile the
//! stale set lets keep its geometry ([`crate::gpu_world::sun_term::SunTerms::keeps_geometry`])
//! is copied first into a scratch texture the pass reads it back from; a second dispatch writes
//! the two mips over level 3 of the batch's level-3 tiles.

use super::compose::{
    COMMON_WGSL, HITREC_WGSL, LOD_ORIGIN_CAMERA_WGSL, MIRROR_WGSL, SUN_TERM_WGSL, WALK_WGSL,
    compose,
};
use super::*;
use crate::gpu_world::sun_term::{FAR_SUN_TILES, SunKey, SunTile};
use crate::sky::SkyUniform;

const FAR_SUN_WGSL: &str = include_str!("../shaders/far_sun.wgsl");

/// The modules the far sun term passes compose after the prelude.
pub(super) const FAR_SUN_MODULES: &[&str] = &[
    COMMON_WGSL,
    MIRROR_WGSL,
    LOD_ORIGIN_CAMERA_WGSL,
    WALK_WGSL,
    HITREC_WGSL,
    SKY_ATMOSPHERE_WGSL,
    SKY_WGSL,
    SUN_TERM_WGSL,
    KEY_HORIZON_WGSL,
    FAR_SUN_WGSL,
];

/// The map cells of a tile along each axis over a workgroup's edge: a tile's workgroups along
/// x and y.
const GROUPS_PER_TILE: u32 = 32 / 8;

/// The scratch texture's tiles along x (`far_sun.wgsl`'s `store_kept`: 16 a row).
const KEPT_ROW: u32 = 16;

/// The pass's source as its pipeline composes it.
pub(super) fn far_sun_source() -> String {
    compose(FAR_SUN_MODULES)
}

/// What the sun term's pass wrote in the last frame that ran it, or in a drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunTermRun {
    /// Tiles written.
    pub tiles: u32,
    /// Map cells walked: 1024 a tile.
    pub walks: u64,
}

/// The pass's pipelines, layouts and buffers. Both compute pipelines and the scratch `kept`
/// texture build lazily on the first dispatch.
pub(crate) struct FarSun {
    pipeline: std::sync::OnceLock<wgpu::ComputePipeline>,
    layouts: [wgpu::BindGroupLayout; 2],
    /// The store's mips over level 3 (`far_sun_mips`) and its group 1's layout.
    mips: std::sync::OnceLock<wgpu::ComputePipeline>,
    mips_layout: wgpu::BindGroupLayout,
    /// The modules a reload swapped in, which lazy pipeline builds join.
    overrides: ModuleOverrides,
    /// The kept tiles' store as last written, a 32 x 32 block a batch slot.
    kept: std::sync::OnceLock<wgpu::Texture>,
    tiles: wgpu::Buffer,
    params: wgpu::Buffer,
    sky: wgpu::Buffer,
    far: wgpu::Buffer,
    /// The last frame's run (`crate::debug::sun_term_run`).
    pub(super) last: std::sync::Mutex<SunTermRun>,
    /// The far uniform's levels and far limit the stamped tiles were walked under.
    seen: std::sync::Mutex<Option<(u32, u32)>>,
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
                format: wgpu::TextureFormat::Rgba32Uint,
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
                uniform(16),
                tops(19, d2),
                uniform(20),
                tops(21, arr),
            ],
        });
        let own = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far sun"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: c,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                store_out(1, d2),
                store_out(2, arr),
                stored(3, d2),
            ],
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
            kept: std::sync::OnceLock::new(),
            tiles: buffer(
                "far sun tiles",
                FAR_SUN_TILES * 16,
                wgpu::BufferUsages::STORAGE,
            ),
            params: buffer("far sun params", std::mem::size_of::<Params>(), u),
            sky: buffer("far sun sky", std::mem::size_of::<SkyUniform>(), u),
            far: buffer(
                "far sun far",
                std::mem::size_of::<far_field::FarUniform>(),
                u,
            ),
            last: std::sync::Mutex::default(),
            seen: std::sync::Mutex::default(),
        }
    }

    fn main_pipeline(&self, device: &wgpu::Device) -> &wgpu::ComputePipeline {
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

    fn mips_pipeline(&self, device: &wgpu::Device) -> &wgpu::ComputePipeline {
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

    /// Rebuilds the built far-sun pipelines under `overrides` inside a validation error scope when
    /// `changed` touches any of [`FAR_SUN_MODULES`].
    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<(Option<wgpu::ComputePipeline>, Option<wgpu::ComputePipeline>), String> {
        if !joins(FAR_SUN_MODULES, changed) {
            return Ok((None, None));
        }
        let composed = compose_over(FAR_SUN_MODULES, overrides);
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

    /// Swaps in rebuilt far-sun pipelines and stores `overrides` for later lazy builds.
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

    fn kept(&self, device: &wgpu::Device) -> &wgpu::Texture {
        self.kept.get_or_init(|| kept_texture(device))
    }
}

/// The scratch texture the kept tiles' store is copied to: a 32 x 32 block a batch slot,
/// [`KEPT_ROW`] a row.
fn kept_texture(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("far sun kept"),
        size: wgpu::Extent3d {
            width: 32 * KEPT_ROW,
            height: 32 * (FAR_SUN_TILES as u32).div_ceil(KEPT_ROW),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

impl Frame {
    /// The key light the sun term is computed under: the sky's key light's direction, the
    /// step that stales a cell (`Lighting::key_step`, the live bake's rule for a block's key
    /// visibility) and the far limit, with the disc's radius in radians; `None` with no key
    /// light.
    fn sun_key(&self) -> Option<(SunKey, f32)> {
        let (_, body) = self.sky.sky.as_ref()?.key_light()?;
        let key = SunKey {
            dir: body.direction,
            step_deg: self.state.lighting.key_step,
            far_limit: f64::from(self.far.switch_t[3]),
        };
        Some((key, body.angular_radius))
    }

    /// Invalidates stamped sun-term tiles when the far field's levels or far limit changed since
    /// the last check.
    fn sync_far_sun_reads(&self, world: &GpuWorld) {
        let fs = &self.far_sun;
        let reads = self.far.sun_reads(world);
        let mut seen = fs
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if seen.is_some_and(|s| s != reads) {
            world.sun_terms().invalidate();
        }
        *seen = Some(reads);
    }

    /// Writes the pass's uniforms for `world` under the key light at `dir` of disc radius
    /// `radius` (radians); called only when at least one sun-term tile is due to dispatch.
    fn write_far_sun_uniforms(&self, world: &GpuWorld, dir: [f32; 3], radius: f32) {
        let fs = &self.far_sun;
        let e = world.window();
        // The store's normals read the mirror (`layer_solid`): no skips or masks, a LOD-only
        // chunk at level 1.
        let params = Params {
            window_min: e.min.0,
            window_size: e.size(),
            units_per_shard: world.shard_layout().units_per_shard,
            store_size: [0, 0, 0, world.shard_layout().shard_magic() as i32],
            forced_level: 1,
            ..bytemuck::Zeroable::zeroed()
        };
        let sky = SkyUniform {
            key_dir: dir,
            key_radius: radius,
            ..bytemuck::Zeroable::zeroed()
        };
        let q = &self.queue;
        q.write_buffer(&fs.params, 0, bytemuck::bytes_of(&params));
        q.write_buffer(&fs.sky, 0, bytemuck::bytes_of(&sky));
        q.write_buffer(&fs.far, 0, bytemuck::bytes_of(&self.far.uniform_for(world)));
    }

    /// Records the pass over `tiles` (at most `FAR_SUN_TILES`) into `encoder`, their ids
    /// written to the queue, each tile's `w` 1 where `keep` holds its store's geometry: those
    /// are copied to the scratch texture first. Then the store's mips over the batch's level-3
    /// tiles.
    fn dispatch_far_sun(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        tiles: &[SunTile],
        keep: &[Option<[u32; 2]>],
    ) {
        let fs = &self.far_sun;
        let ids: Vec<[i32; 4]> = tiles
            .iter()
            .zip(keep)
            .map(|(t, k)| {
                [
                    i32::from(t.layer),
                    t.col[0],
                    t.col[1],
                    i32::from(k.is_some()),
                ]
            })
            .collect();
        self.queue
            .write_buffer(&fs.tiles, 0, bytemuck::cast_slice(&ids));
        let kept_tex = fs.kept(&self.device);
        let [near_store, level_store, store_mips] = world.sun_store();
        for (i, (t, at)) in tiles.iter().zip(keep).enumerate() {
            if let Some(at) = at {
                let (src, z) = if t.layer == 0 {
                    (near_store, 0)
                } else {
                    (level_store, u32::from(t.layer) - 1)
                };
                let i = i as u32;
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: src,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: at[0],
                            y: at[1],
                            z,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: kept_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: (i % KEPT_ROW) * 32,
                            y: (i / KEPT_ROW) * 32,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: 32,
                        height: 32,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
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
        let d2 = wgpu::TextureViewDimension::D2;
        let arr = wgpu::TextureViewDimension::D2Array;
        let (columns, levels) = (
            view(world.column_map(), d2),
            view(world.level_columns(), arr),
        );
        let (near_store, level_store_v) = (view(near_store, d2), view(level_store, arr));
        let kept = view(kept_tex, d2);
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
                buf(16, &fs.sky),
                tex(19, &columns),
                buf(20, &fs.far),
                tex(21, &levels),
            ],
        });
        let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far sun"),
            layout: &fs.layouts[1],
            entries: &[
                buf(0, &fs.tiles),
                tex(1, &near_store),
                tex(2, &level_store_v),
                tex(3, &kept),
            ],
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
        if !tiles.iter().any(|t| t.layer == 3) {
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

    /// The frame's step of the sun term: the stale set's due tiles for the eye at `eye`
    /// (voxels), at most `FAR_SUN_TILES`, written by the pass recorded into `encoder` and
    /// stamped. None with no key light or the key at or below the horizon.
    pub(super) fn encode_far_sun(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        eye: [f32; 3],
    ) {
        profiling::scope!("far sun term");
        let key = self.sun_key();
        let eye = [f64::from(eye[0]), f64::from(eye[1])];
        let mut run = SunTermRun::default();
        if let Some((k, radius)) = key {
            self.sync_far_sun_reads(world);
            let mut sun = world.sun_terms();
            let tiles = sun.due(Some(&k), eye);
            if !tiles.is_empty() {
                self.write_far_sun_uniforms(world, k.dir, radius);
                let keep = sun.keeps_geometry(&tiles);
                self.dispatch_far_sun(encoder, world, &tiles, &keep);
                sun.stamp(&tiles, k.dir);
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

    /// Runs the sun term's pass until no tile of `world` is due for an eye at `eye` (voxels):
    /// each frame's worth of tiles in its own submission. The fly-through calls it from
    /// `Run::place_far` at the pre-roll's end, once the far field is placed and drawn, so the
    /// first frame reads every tile computed. Returns the tiles written; 0 with no key light or
    /// the key at or below the horizon.
    pub fn drain_sun_terms(&self, world: &GpuWorld, eye: [f32; 3]) -> SunTermRun {
        profiling::scope!("far sun term: drain");
        let Some((k, radius)) = self.sun_key() else {
            return SunTermRun::default();
        };
        self.sync_far_sun_reads(world);
        self.write_far_sun_uniforms(world, k.dir, radius);
        let eye = [f64::from(eye[0]), f64::from(eye[1])];
        let n = world.sun_terms().drain(Some(&k), eye, |tiles, keep| {
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("far sun drain"),
                });
            self.dispatch_far_sun(&mut enc, world, tiles, keep);
            self.queue.submit([enc.finish()]);
        });
        SunTermRun {
            tiles: n as u32,
            walks: n as u64 * 1024,
        }
    }
}
