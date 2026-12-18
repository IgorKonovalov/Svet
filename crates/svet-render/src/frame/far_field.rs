//! The far field's frame side (ADR-0028, ADR-0095): the far uniform the hit pass and the key
//! light's horizon read (group 0, binding 20), and the raster pass that draws the clip levels' quads into the plane
//! and record targets the hit pass adopts on a miss.

use super::*;
use crate::gpu_world::{DrawChunk, MeshPool};

/// The raster pass's own source; [`raster_source`] puts the prelude before it.
const FAR_RASTER_WGSL: &str = include_str!("../shaders/far_raster.wgsl");

/// The raster pass's source: the prelude (`ABSENT`), then `far_raster.wgsl`.
pub(crate) fn raster_source() -> String {
    super::compose::compose(&[FAR_RASTER_WGSL])
}

/// The far uniform, as `common.wgsl` declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FarUniform {
    levels: u32,
    window: i32,
    table_base: u32,
    /// 1 while the coarsest level has an absent entry inside the far limit's ball
    /// (`GpuWorld::far_absent`): the hit pass's haze walk runs only then.
    absent: u32,
    min: [[i32; 4]; 3],
    switch_t: [f32; 4],
}

/// A raster pass's view and its ring's starts and ends ([`raster_switch`]).
pub(crate) type RasterView = (RasterUniform, ([f32; 4], [f32; 4]));

/// The raster uniform, as `far_raster.wgsl` declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct RasterUniform {
    row_x: [f32; 4],
    row_y: [f32; 4],
    row_w: [f32; 4],
    origin: [f32; 4],
    switch_t: [f32; 4],
    end_t: [f32; 4],
}

/// The raster pass's targets at the internal size.
struct RasterTargets {
    size: [u32; 2],
    plane: wgpu::Texture,
    record: wgpu::Texture,
    depth: wgpu::Texture,
}

/// What the last raster pass drew: clip chunks and quads per level, the quads those of the
/// directions that can face the eye (`facing_runs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RasterDrawn {
    /// Clip chunks drawn, levels 1 to 3.
    pub chunks: [u32; 3],
    /// Quads drawn, levels 1 to 3.
    pub quads: [u64; 3],
    /// Fragments shaded under the steps view (`Frame::far_raster_reading`).
    pub fragments: u64,
}

/// The far field's frame state.
pub(crate) struct FarField {
    /// Whether the far field is drawn.
    pub(crate) on: bool,
    /// Where levels 1 to 3 start along a ray and the far limit, voxels.
    pub(crate) switch_t: [f32; 4],
    pub(crate) uniform: wgpu::Buffer,
    raster_uniform: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pipelines: [std::sync::OnceLock<wgpu::RenderPipeline>; 2],
    pub(crate) counter: wgpu::Buffer,
    targets: Option<RasterTargets>,
    stub: [wgpu::Texture; 2],
    pub(crate) drawn: std::sync::Mutex<RasterDrawn>,
    /// The last raster pass's view and ring: what [`unmirrored_in_view`] reads.
    pub(crate) last_view: std::sync::Mutex<Option<RasterView>>,
    /// Whether the last [`FarField::encode`] recorded the pass, its timestamps with it.
    recorded: std::sync::atomic::AtomicBool,
    /// The band's and the ramp's widths, voxels ([`SEAM`]).
    pub(crate) seam: [f32; 2],
    /// The `levels` view: the composite tints each hit by its level ([`FLAG_FAR_LEVELS`]).
    pub(crate) levels_view: bool,
    /// Draws every direction of a chunk, facing the eye or not
    /// ([`crate::debug::set_far_raster_all_faces`]).
    pub(crate) all_faces: bool,
}

/// Voxels level 1's raster starts in front of its start along a ray: the near walk ends at the
/// start, and a level-1 cell (2 voxels) standing in front of the voxels there holds the pixel's
/// surface; the lead covers the cell along a ray at a grazing angle.
const OVERLAP: f32 = 16.0;

/// The dissolve's widths by default, voxels: the band before level 1's start where its cells
/// turn in for the voxels' by their hash (`hit.wgsl`'s `far_turns`), and the ramp past it over
/// which a far record's light goes from the store's to the far estimate's (`temporal.wgsl`).
pub(crate) const SEAM: [f32; 2] = [128.0, 128.0];

/// The ring rule (ADR-0095): where the raster draws each of `levels` levels along a ray, from
/// the hit pass's `switch_t`. Level `k` starts at its start less [`OVERLAP`] times its cell in
/// voxels (`2^(k - 1)`; level 1 also less the dissolve's band `band`), so its surface reaches
/// in front of the finer level's last fragments at a grazing angle, and ends at the next
/// level's start (the last level at the far limit): past it the coarser level, which holds its
/// whole ball, draws. Returns the starts with the far limit last, and the ends.
fn raster_switch(switch_t: [f32; 4], band: f32, levels: u8) -> ([f32; 4], [f32; 4]) {
    let limit = switch_t[3];
    let start = |k: usize| switch_t[k] - OVERLAP * (1u32 << k) as f32;
    let end = |k: usize| {
        if k + 1 < usize::from(levels) {
            switch_t[k + 1]
        } else {
            limit
        }
    };
    (
        [start(0) - band, start(1), start(2), limit],
        [end(0), end(1), end(2), limit],
    )
}

const PLANE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const RECORD_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

fn texture(
    device: &wgpu::Device,
    label: &str,
    size: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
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
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl FarField {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let uniform_usage = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        let layout = raster_layout(device);
        Self {
            on: false,
            switch_t: [0.0; 4],
            seam: SEAM,
            levels_view: false,
            all_faces: false,
            uniform: buffer(
                "far",
                std::mem::size_of::<FarUniform>() as u64,
                uniform_usage,
            ),
            raster_uniform: buffer(
                "far raster",
                std::mem::size_of::<RasterUniform>() as u64,
                uniform_usage,
            ),
            layout,
            pipelines: [std::sync::OnceLock::new(), std::sync::OnceLock::new()],
            counter: buffer(
                "far fragments",
                16,
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
            ),
            targets: None,
            stub: [
                texture(device, "far plane stub", [1, 1], PLANE_FORMAT),
                texture(device, "far record stub", [1, 1], RECORD_FORMAT),
            ],
            drawn: std::sync::Mutex::default(),
            last_view: std::sync::Mutex::default(),
            recorded: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Makes the raster targets at `size` while the far field is drawn, drops them otherwise.
    pub(crate) fn fit(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if !self.on {
            self.targets = None;
            return;
        }
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        self.targets = Some(RasterTargets {
            size,
            plane: texture(device, "far plane", size, PLANE_FORMAT),
            record: texture(device, "far record", size, RECORD_FORMAT),
            depth: texture(device, "far depth", size, DEPTH_FORMAT),
        });
    }

    /// The plane and record textures the hit pass binds: the raster targets, or 1 x 1 stubs.
    pub(crate) fn hit_inputs(&self) -> [&wgpu::Texture; 2] {
        match &self.targets {
            Some(t) => [&t.plane, &t.record],
            None => [&self.stub[0], &self.stub[1]],
        }
    }

    /// The raster record target, while the far field is drawn.
    pub(crate) fn record_target(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.record)
    }

    /// The raster plane target, while the far field is drawn.
    pub(crate) fn plane_target(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.plane)
    }

    /// Bytes of the raster targets.
    pub(crate) fn bytes(&self) -> u64 {
        self.targets
            .as_ref()
            .map_or(0, |t| u64::from(t.size[0]) * u64::from(t.size[1]) * 12)
    }

    /// Writes the far uniform for `world` and the raster uniform for view `v` of a target
    /// `size` pixels.
    pub(crate) fn write(&self, queue: &wgpu::Queue, world: &GpuWorld, v: &View, size: [u32; 2]) {
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&self.uniform_for(world)),
        );
        if self.on {
            queue.write_buffer(
                &self.raster_uniform,
                0,
                bytemuck::bytes_of(&raster_uniform(
                    v,
                    size,
                    raster_switch(
                        self.switch_t,
                        self.seam[0],
                        world.far().map_or(0, |f| f.levels),
                    ),
                )),
            );
        }
    }

    /// The far uniform for `world`: its levels and windows while the far field is drawn, no
    /// level otherwise, and the switch distances.
    pub(crate) fn uniform_for(&self, world: &GpuWorld) -> FarUniform {
        let mut u = FarUniform {
            switch_t: self.switch_t,
            ..FarUniform::default()
        };
        if let Some(f) = world.far()
            && self.on
        {
            u.levels = u32::from(f.levels);
            u.window = world.clip_window_edge();
            u.table_base = world.clip_table_base();
            u.absent = u32::from(world.far_absent());
            for (k, m) in f.min.iter().enumerate() {
                u.min[k] = [m[0], m[1], m[2], 0];
            }
        }
        u
    }

    /// The far uniform's levels and the far limit's bits, as [`FarField::uniform_for`] writes
    /// them: what the sun term's walks read of the far field.
    pub(crate) fn sun_reads(&self, world: &GpuWorld) -> (u32, u32) {
        let u = self.uniform_for(world);
        (u.levels, u.switch_t[3].to_bits())
    }

    /// The dissolve's words for `Params::far_seam`: level 1's start, the band and the ramp,
    /// and the far limit (the composite's haze, `composite.wgsl`), while a resident far field
    /// is drawn; all 0 (off) otherwise.
    pub(crate) fn seam_words(&self, world: &GpuWorld) -> [f32; 4] {
        if !self.on || world.far().is_none() {
            return [0.0; 4];
        }
        [
            self.switch_t[0],
            self.seam[0],
            self.seam[1],
            self.switch_t[3],
        ]
    }

    /// Whether the last [`FarField::encode`] recorded the pass.
    pub(crate) fn recorded(&self) -> bool {
        self.recorded.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Records the raster pass over `world`'s quads for view `v`, timed as `timer`'s pass `i`
    /// when given; with `counting`, the pipeline that counts its fragments.
    pub(crate) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        v: &View,
        counting: bool,
        writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        self.recorded
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let (Some(t), Some(far)) = (&self.targets, world.far()) else {
            return;
        };
        let Some(pool) = far.mesh.as_ref().filter(|_| self.on) else {
            return;
        };
        if counting {
            encoder.clear_buffer(&self.counter, 0, None);
        }
        let bounds = raster_switch(self.switch_t, self.seam[0], far.levels);
        let ru = raster_uniform(v, t.size, bounds);
        let draws = visible(pool, &ru, bounds, |k, c| world.finer_mirrored(k, c));
        *self
            .last_view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((ru, bounds));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("far raster"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.raster_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pool.quads.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: pool.chunks.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.counter.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: world.table().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.uniform.as_entire_binding(),
                },
            ],
        });
        let plane = view(&t.plane);
        let record = view(&t.record);
        let depth = view(&t.depth);
        let clear = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("far raster"),
            color_attachments: &[clear(&plane), clear(&record)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let pipeline = self.pipelines[usize::from(counting)]
            .get_or_init(|| raster_pipeline(device, &self.layout, counting));
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.set_index_buffer(pool.index.slice(..), wgpu::IndexFormat::Uint32);
        let mut drawn = RasterDrawn::default();
        let eye = [ru.origin[0], ru.origin[1], ru.origin[2]];
        for d in &draws {
            let l = usize::from(d.level) - 1;
            let before = drawn.quads[l];
            let whole_under = if self.all_faces {
                u32::MAX
            } else {
                WHOLE_UNDER
            };
            facing_runs(d, eye, whole_under, |from, to| {
                let base = i32::try_from(4 * (d.first + from))
                    .expect("the pool holds its quads under i32::MAX / 4");
                pass.draw_indexed(0..6 * (to - from), base, d.slot..d.slot + 1);
                drawn.quads[l] += u64::from(to - from);
            });
            drawn.chunks[l] += u32::from(drawn.quads[l] > before);
        }
        drop(pass);
        self.recorded
            .store(true, std::sync::atomic::Ordering::Relaxed);
        *self
            .drawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = drawn;
    }
}

/// The raster pass's bind group layout, as `far_raster.wgsl` declares group 0.
fn raster_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty, visibility| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let vs = wgpu::ShaderStages::VERTEX;
    let fs = wgpu::ShaderStages::FRAGMENT;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("far raster"),
        entries: &[
            entry(0, wgpu::BufferBindingType::Uniform, vs | fs),
            entry(1, wgpu::BufferBindingType::Storage { read_only: true }, vs),
            entry(2, wgpu::BufferBindingType::Storage { read_only: true }, vs),
            entry(3, wgpu::BufferBindingType::Storage { read_only: false }, fs),
            entry(
                4,
                wgpu::BufferBindingType::Storage { read_only: true },
                vs | fs,
            ),
            entry(5, wgpu::BufferBindingType::Uniform, vs | fs),
        ],
    })
}

/// The raster pass's render pipeline as the renderer builds it (its layout, targets, depth
/// and the fragment count off), for a pipeline-creation reading outside the frame.
pub fn far_raster_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    raster_pipeline(device, &raster_layout(device), false)
}

/// The raster pass's pipeline, counting its fragments with `count`.
fn raster_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    count: bool,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("far raster"),
        source: wgpu::ShaderSource::Wgsl(raster_source().into()),
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("far raster"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let constants: &[(&str, f64)] = &[("COUNT_FRAGMENTS", if count { 1.0 } else { 0.0 })];
    let target = |format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    };
    let cache = crate::gpu_util::pipeline_cache_for(device);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("far raster"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            buffers: &[],
        },
        // far_raster.wgsl winds every face counter-clockwise seen from outside.
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            targets: &[target(PLANE_FORMAT), target(RECORD_FORMAT)],
        }),
        multiview_mask: None,
        cache: cache.as_ref(),
    })
}

/// The clip transform of view `v` on a target `size` pixels: the inverse of `pixel_ray_offset`
/// (common.wgsl) under the view's jitter, so the fragment at a pixel's centre lies on the ray
/// the hit pass casts for it.
fn raster_uniform(
    v: &View,
    size: [u32; 2],
    (switch_t, end_t): ([f32; 4], [f32; 4]),
) -> RasterUniform {
    let [w, h] = size.map(|n| n.max(1) as f32);
    let rect = v.rect.map(|n| n as f32);
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let ax = 2.0 * rect[2] / (w * v.unit_scale * hv * v.aspect);
    let bx = (rect[0] - v.jitter[0] + rect[2] * v.unit_offset / v.unit_scale) * 2.0 / w - 1.0;
    let ay = rect[3] / (h * hv);
    let by = 1.0 - (rect[1] - v.jitter[1]) * 2.0 / h - rect[3] / h * (cv / hv + 1.0);
    let row = |a: f32, axis: [f32; 3], b: f32| {
        let r = [0, 1, 2].map(|k| a * axis[k] + b * v.fwd[k]);
        [r[0], r[1], r[2], 0.0]
    };
    RasterUniform {
        row_x: row(ax, v.right, bx),
        row_y: row(ay, v.up, by),
        row_w: [v.fwd[0], v.fwd[1], v.fwd[2], 0.0],
        origin: [v.origin[0], v.origin[1], v.origin[2], 0.0],
        switch_t,
        end_t,
    }
}

/// A box `[min, max]` of level `k` against the view `u` and the raster's `(start, end)`: its
/// nearest point from the eye and its farthest, and whether some corner lies inside the
/// frustum's planes (a box every corner of which lies past one plane is outside).
fn box_in_view(u: &RasterUniform, min: [f32; 3], max: [f32; 3]) -> (f32, f32, bool) {
    let o = [u.origin[0], u.origin[1], u.origin[2]];
    let dot = |r: &[f32; 4], p: [f32; 3]| r[0] * p[0] + r[1] * p[1] + r[2] * p[2];
    let near: f32 = (0..3)
        .map(|a| (min[a] - o[a]).max(o[a] - max[a]).max(0.0).powi(2))
        .sum::<f32>()
        .sqrt();
    let far: f32 = (0..3)
        .map(|a| (o[a] - min[a]).abs().max((o[a] - max[a]).abs()).powi(2))
        .sum::<f32>()
        .sqrt();
    let mut all = [true; 5];
    for c in 0..8 {
        let p = [0, 1, 2].map(|a| (if c >> a & 1 == 0 { min[a] } else { max[a] }) - o[a]);
        let (x, y, w) = (dot(&u.row_x, p), dot(&u.row_y, p), dot(&u.row_w, p));
        let out = [x < -w, x > w, y < -w, y > w, w < 1.0];
        for (a, b) in all.iter_mut().zip(out) {
            *a &= b;
        }
    }
    (near, far, !all.iter().any(|&b| b))
}

/// The chunks of `pool` the pass draws, in order: those inside the view's frustum whose faces'
/// box comes nearer than their level's end and reaches past its raster start
/// ([`raster_switch`]), or, at levels 2 and 3, lies inside the start over a finer clip chunk
/// not mirrored (`finer_mirrored` false), which the chunk is drawn in place of.
fn visible(
    pool: &MeshPool,
    u: &RasterUniform,
    (start, end): ([f32; 4], [f32; 4]),
    finer_mirrored: impl Fn(u8, [i32; 3]) -> bool,
) -> Vec<DrawChunk> {
    pool.draws
        .values()
        .filter(|d| {
            let k = usize::from(d.level);
            let (near, far, inside) = box_in_view(u, d.min, d.max);
            inside
                && near < end[k - 1]
                && (far >= start[k - 1] || k > 1 && !finer_mirrored(d.level, d.chunk))
        })
        .copied()
        .collect()
}

/// The quads under which a chunk is drawn whole, in one draw ([`facing_runs`]): the vertex
/// work its far directions cost is under the main thread's cost of a second and third draw.
const WHOLE_UNDER: u32 = 4096;

/// Calls `draw` with each run of `d`'s quads to draw from `eye` (voxels), as `from..to` past
/// the chunk's first quad: the directions that can face the eye, adjacent ones joined, at most
/// three runs. A `+` direction is kept while the eye is past its lowest face plane less one
/// cell of the level, a `-` direction while it is short of its highest plus one, so a face
/// within rounding of edge-on is drawn; a direction skipped holds only faces the pipeline's
/// back-face cull drops. A chunk of fewer than `whole_under` quads keeps all six, one run.
fn facing_runs(d: &DrawChunk, eye: [f32; 3], whole_under: u32, mut draw: impl FnMut(u32, u32)) {
    let all = d.ends[5] < whole_under;
    let cell = (1u32 << d.level) as f32;
    let (mut from, mut to) = (0, 0);
    for f in 0..6 {
        let start = if f == 0 { 0 } else { d.ends[f - 1] };
        let end = d.ends[f];
        let kept = all
            || if f % 2 == 1 {
                eye[f / 2] > d.plane[f] - cell
            } else {
                eye[f / 2] < d.plane[f] + cell
            };
        if start == end || !kept {
            continue;
        }
        if to != start {
            if to > from {
                draw(from, to);
            }
            from = start;
        }
        to = end;
    }
    if to > from {
        draw(from, to);
    }
}

/// Of `world`'s far field's clip chunks waiting for an upload (`gpu`'s pending set), those
/// the last raster pass's view and ring would draw: inside the frustum, reaching past their
/// level's raster start and nearer than its end, and not uniform air in `world` (a hole the
/// coarser level covers, or sky where none does). 0 before a raster pass.
pub(crate) fn unmirrored_in_view(
    last: Option<RasterView>,
    gpu: &GpuWorld,
    world: &svet_world::World,
) -> u32 {
    let Some((u, (start, end))) = last else {
        return 0;
    };
    let mut n = 0;
    gpu.for_each_pending_clip(|at| {
        let k = usize::from(at.level);
        let lo = at.min_voxel().map(|v| v as f32);
        let span = at.span() as f32;
        let (near, far, inside) = box_in_view(&u, lo, lo.map(|v| v + span));
        if !inside || near >= end[k - 1] || far < start[k - 1] {
            return;
        }
        if world.clip(at).is_some_and(
            |c| matches!(*c, svet_world::lod::ClipChunk::Uniform(m) if m == svet_world::AIR),
        ) {
            return;
        }
        n += 1;
    });
    n
}

/// `far_field.wgsl`'s `far_haze_walk`, step for step in `f32`: the ray `o + d t` walked over
/// the coarsest level `k`'s clip chunks (edge `64 << k` voxels) from the one holding `o`, in
/// the level's window of edge `w` from `min`, until `t_stop` (the far hit or the far limit) or
/// the window's edge; `entry` gives a chunk's table entry. Returns whether it met an absent
/// entry first, and the steps it took (at most `2 w`, the shader's cap).
pub fn haze_walk(
    o: [f32; 3],
    d: [f32; 3],
    t_stop: f32,
    (k, w, min): (u8, i32, [i32; 3]),
    entry: impl Fn([i32; 3]) -> u32,
) -> (bool, u32) {
    let span = (64u32 << k) as f32;
    let mut c = [0, 1, 2].map(|a| (o[a] / span).floor() as i32);
    let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
    let mut t_max = [0, 1, 2].map(|a| {
        if d[a] == 0.0 {
            f32::MAX
        } else {
            ((c[a] + i32::from(d[a] > 0.0)) as f32 * span - o[a]) / d[a]
        }
    });
    let t_delta = d.map(|v| if v == 0.0 { f32::MAX } else { span / v.abs() });
    for i in 0..2 * w as u32 {
        if (0..3).any(|a| c[a] < min[a] || c[a] >= min[a] + w) {
            return (false, i);
        }
        if entry(c) == crate::gpu_world::ABSENT {
            return (true, i);
        }
        let a = if t_max[0] < t_max[1] {
            if t_max[0] < t_max[2] { 0 } else { 2 }
        } else if t_max[1] < t_max[2] {
            1
        } else {
            2
        };
        if t_max[a] >= t_stop {
            return (false, i + 1);
        }
        c[a] += step[a];
        t_max[a] += t_delta[a];
    }
    (false, 2 * w as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The haze walk's bound: from any point of the focus chunk's coarsest clip chunk (the
    /// window's centre) along a seeded spread of directions, with every entry present and no
    /// stop, a walk leaves the window before its cap of twice the window's edge, and with the
    /// chunk it starts in absent it marks at step 0.
    #[test]
    fn the_haze_walk_leaves_the_window_inside_its_cap() {
        for (k, r) in [(1u8, 16), (3, 22), (3, 4)] {
            let w = 2 * r + 1;
            let span = (64u32 << k) as f32;
            let min = [-r; 3];
            let mut seed = 0x9e37_79b9_u64;
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 40) as f32 / (1u64 << 24) as f32
            };
            let mut most = 0;
            for _ in 0..20_000 {
                let o = [next(), next(), next()].map(|v| v * span);
                let d = [next(), next(), next()].map(|v| v * 2.0 - 1.0);
                let n = d.iter().map(|v| v * v).sum::<f32>().sqrt();
                if n < 1e-3 {
                    continue;
                }
                let d = d.map(|v| v / n);
                let (marked, steps) = haze_walk(o, d, f32::MAX, (k, w, min), |_| 0);
                assert!(!marked);
                assert!(steps < 2 * w as u32, "{steps} steps of {w} along {d:?}");
                most = most.max(steps);
                let all_absent = |_| crate::gpu_world::ABSENT;
                assert_eq!(
                    haze_walk(o, d, f32::MAX, (k, w, min), all_absent),
                    (true, 0)
                );
            }
            assert!(
                most > w as u32,
                "a diagonal crosses more than an edge: {most}"
            );
        }
    }

    /// A chunk at level 1 with `n` quads in each direction; on every axis its `+` faces' lowest
    /// plane is at 100 and its `-` faces' highest at 110.
    fn chunk_of(n: [u32; 6]) -> DrawChunk {
        let mut ends = n;
        for f in 1..6 {
            ends[f] += ends[f - 1];
        }
        DrawChunk {
            first: 40,
            ends,
            plane: [110.0, 100.0, 110.0, 100.0, 110.0, 100.0],
            slot: 0,
            level: 1,
            chunk: [0; 3],
            min: [100.0; 3],
            max: [110.0; 3],
        }
    }

    fn runs(d: &DrawChunk, eye: [f32; 3], all: bool) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        facing_runs(d, eye, if all { u32::MAX } else { 0 }, |a, b| {
            out.push((a, b))
        });
        out
    }

    /// The directions drawn from an eye: off a corner the three toward it, as separate runs
    /// or joined where adjacent; between the two planes of an axis both of its directions;
    /// a direction is kept to one cell (2 voxels at level 1) behind its plane and no further;
    /// an empty direction joins its neighbours; all six are one run, and so is a chunk of
    /// fewer quads than the count it is drawn whole under (the switch's arm: every chunk).
    #[test]
    fn the_runs_drawn_are_the_directions_toward_the_eye() {
        let d = chunk_of([1, 2, 3, 4, 5, 6]);
        assert_eq!(runs(&d, [0.0; 3], false), [(0, 1), (3, 6), (10, 15)]);
        assert_eq!(runs(&d, [200.0; 3], false), [(1, 3), (6, 10), (15, 21)]);
        assert_eq!(runs(&d, [200.0, 0.0, 0.0], false), [(1, 6), (10, 15)]);
        assert_eq!(runs(&d, [0.0, 105.0, 0.0], false), [(0, 1), (3, 15)]);
        assert_eq!(runs(&d, [105.0; 3], false), [(0, 21)]);
        assert_eq!(runs(&d, [0.0; 3], true), [(0, 21)]);
        // One cell behind a plane: `+x` at 100 is kept from past 98, `-x` at 110 to under 112.
        assert_eq!(runs(&d, [98.5, 0.0, 0.0], false), [(0, 6), (10, 15)]);
        assert_eq!(
            runs(&d, [98.0, 0.0, 0.0], false),
            [(0, 1), (3, 6), (10, 15)]
        );
        let past = [(1, 3), (6, 10), (15, 21)];
        assert_eq!(
            runs(&d, [111.5, 200.0, 200.0], false),
            [(0, 3), past[1], past[2]]
        );
        assert_eq!(runs(&d, [112.0, 200.0, 200.0], false), past);
        let gap = chunk_of([1, 0, 3, 0, 0, 6]);
        assert_eq!(runs(&gap, [0.0; 3], false), [(0, 4)]);
        assert_eq!(runs(&gap, [200.0; 3], false), [(4, 10)]);
        let mut whole = Vec::new();
        facing_runs(&gap, [200.0; 3], 11, |a, b| whole.push((a, b)));
        assert_eq!(whole, [(0, 10)]);
        assert_eq!(runs(&chunk_of([0; 6]), [0.0; 3], true), []);
    }

    /// The raster pass's source parses and validates under naga.
    #[test]
    fn the_raster_source_validates() {
        let module = wgpu::naga::front::wgsl::parse_str(&raster_source()).expect("parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .expect("validates");
    }
}
