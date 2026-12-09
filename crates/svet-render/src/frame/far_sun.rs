//! The sun term's pass (ADR-0112, `far_sun.wgsl`): each frame the stale set's due tiles
//! ([`crate::gpu_world::sun_term::SunTerms::due`], at most `FAR_SUN_TILES`) under the sky's key
//! light, the step of `look.far_sun_step` and the far limit, their ids uploaded, one dispatch
//! over them and their stamps. The loader's far stage runs the queue to empty
//! ([`Frame::drain_sun_terms`]). The pass binds its own copies of the frame's parameters, the
//! sky's uniform and the far uniform, written from the world and the frame's state at each
//! dispatch, so it runs before a frame has written them.

use super::compose::{COMMON_WGSL, HITREC_WGSL, MIRROR_WGSL, SUN_TERM_WGSL, WALK_WGSL, compose};
use super::*;
use crate::gpu_world::sun_term::{FAR_SUN_TILES, SunKey, SunTile};
use crate::sky::SkyUniform;

const FAR_SUN_WGSL: &str = include_str!("../shaders/far_sun.wgsl");

/// The map cells of a tile along each axis over a workgroup's edge: a tile's workgroups along
/// x and y.
const GROUPS_PER_TILE: u32 = 32 / 8;

/// The pass's source as its pipeline composes it.
pub(super) fn far_sun_source() -> String {
    compose(&[
        COMMON_WGSL,
        MIRROR_WGSL,
        WALK_WGSL,
        HITREC_WGSL,
        SKY_ATMOSPHERE_WGSL,
        SKY_WGSL,
        SUN_TERM_WGSL,
        KEY_HORIZON_WGSL,
        FAR_SUN_WGSL,
    ])
}

/// What the sun term's pass wrote in the last frame that ran it, or in a drain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunTermRun {
    /// Tiles written.
    pub tiles: u32,
    /// Map cells walked: 1024 a tile.
    pub walks: u64,
}

/// The pass's pipeline, layouts and buffers.
pub(crate) struct FarSun {
    pipeline: wgpu::ComputePipeline,
    layouts: [wgpu::BindGroupLayout; 2],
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
        let out = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: c,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::R32Uint,
                view_dimension,
            },
            count: None,
        };
        let world = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("far sun world"),
            entries: &[
                uniform(0),
                uniform(16),
                tops(19, wgpu::TextureViewDimension::D2),
                uniform(20),
                tops(21, wgpu::TextureViewDimension::D2Array),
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
                out(1, wgpu::TextureViewDimension::D2Array),
                out(2, wgpu::TextureViewDimension::D2),
            ],
        });
        let pipeline = compute_pipeline(
            device,
            "far sun",
            far_sun_source(),
            &[Some(&world), Some(&own)],
            "far_sun",
        );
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
            pipeline,
            layouts: [world, own],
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
}

impl Frame {
    /// The key light the sun term is computed under: the sky's key light's direction, the
    /// step of `look.far_sun_step` (`Lighting::key_step`, or the disc's radius in degrees) and
    /// the far limit, with the disc's radius in radians; `None` with no key light.
    fn sun_key(&self) -> Option<(SunKey, f32)> {
        let (_, body) = self.sky.sky.as_ref()?.key_light()?;
        let step_deg = match self.state.look.far_sun_step {
            FarSunStep::Key => self.state.lighting.key_step,
            FarSunStep::Disc => body.angular_radius.to_degrees(),
        };
        let key = SunKey {
            dir: body.direction,
            step_deg,
            far_limit: f64::from(self.far.switch_t[3]),
        };
        Some((key, body.angular_radius))
    }

    /// Writes the pass's uniforms for `world` under the key light at `dir` of disc radius
    /// `radius` (radians); stales every stamped tile when the far field's levels or far limit
    /// changed since the last write.
    fn write_far_sun(&self, world: &GpuWorld, dir: [f32; 3], radius: f32) {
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
        let e = world.window();
        let params = Params {
            window_min: e.min.0,
            window_size: e.size(),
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
    /// written to the queue.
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
        let view = |t: &wgpu::Texture, dimension| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        let d2 = wgpu::TextureViewDimension::D2;
        let arr = wgpu::TextureViewDimension::D2Array;
        let (columns, levels) = (
            view(world.column_map(), d2),
            view(world.level_columns(), arr),
        );
        let near_mip0 = world.near_term().create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(d2),
            ..Default::default()
        });
        let level_terms = view(world.level_terms(), arr);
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
                buf(16, &fs.sky),
                tex(19, &columns),
                buf(20, &fs.far),
                tex(21, &levels),
            ],
        });
        let g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far sun"),
            layout: &fs.layouts[1],
            entries: &[buf(0, &fs.tiles), tex(1, &level_terms), tex(2, &near_mip0)],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("far sun"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&fs.pipeline);
        pass.set_bind_group(0, &g0, &[]);
        pass.set_bind_group(1, &g1, &[]);
        pass.dispatch_workgroups(GROUPS_PER_TILE, GROUPS_PER_TILE, tiles.len() as u32);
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
            self.write_far_sun(world, k.dir, radius);
            let mut sun = world.sun_terms();
            let tiles = sun.due(Some(&k), eye);
            if !tiles.is_empty() {
                self.dispatch_far_sun(encoder, world, &tiles);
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
    /// each frame's worth of tiles in its own submission. The loader's far stage calls it once
    /// the far field is placed and drawn, so the first frame reads every tile computed. Returns
    /// the tiles written; 0 with no key light or the key at or below the horizon.
    pub fn drain_sun_terms(&self, world: &GpuWorld, eye: [f32; 3]) -> SunTermRun {
        profiling::scope!("far sun term: drain");
        let Some((k, radius)) = self.sun_key() else {
            return SunTermRun::default();
        };
        self.write_far_sun(world, k.dir, radius);
        let eye = [f64::from(eye[0]), f64::from(eye[1])];
        let n = world.sun_terms().drain(Some(&k), eye, |tiles| {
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
