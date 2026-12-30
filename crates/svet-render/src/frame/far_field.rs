//! The far field's frame side (ADR-0028, ADR-0095): the far uniform the hit pass and the key
//! light's horizon read (group 0, binding 20), and the raster pass that draws the clip levels' quads into the plane
//! and record targets the hit pass adopts on a miss.

use super::*;
use crate::gpu_world::{DrawChunk, MeshPool};

/// The raster pass's modules after the prelude.
const FAR_RASTER_MODULES: &[&str] = &[FAR_RASTER_WGSL];

/// The raster pass's source: the precision prelude (`ABSENT`), then `far_raster.wgsl`.
pub(crate) fn raster_source_for(shader_f16: bool) -> String {
    super::compose::compose_for(FAR_RASTER_MODULES, shader_f16)
}

/// The raster pass's source under `alias hf = f32;`.
#[cfg(test)]
pub(crate) fn raster_source() -> String {
    raster_source_for(false)
}

/// Number of clip levels (`1..=CLIP_LEVELS`).
const N_LEVELS: usize = svet_world::lod::CLIP_LEVELS as usize;
/// Switch array length: one start per clip level plus the outer `far_limit` at index `5`.
const SWITCH_LEN: usize = N_LEVELS + 1;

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
    min: [[i32; 4]; N_LEVELS],
    switch_t0: [f32; 4],
    switch_t1: [f32; 4],
}

/// A raster pass's view and its ring's starts and ends ([`raster_switch`]).
pub(crate) type RasterView = (RasterUniform, ([f32; SWITCH_LEN], [f32; SWITCH_LEN]));

/// The raster uniform, as `far_raster.wgsl` declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct RasterUniform {
    row_x: [f32; 4],
    row_y: [f32; 4],
    row_w: [f32; 4],
    origin: [f32; 4],
    switch_t0: [f32; 4],
    switch_t1: [f32; 4],
    end_t0: [f32; 4],
    end_t1: [f32; 4],
    /// Near mirror window minimum in `64^3` level-0 chunks (`xyz`), for atomic parent-hold
    /// chunk-presence lookups inside `switch_t[0]` (Plan 0161 Phase 2).
    near_min: [i32; 4],
    /// Near mirror window size in `64^3` level-0 chunks (`xyz`).
    near_size: [i32; 4],
}

/// The raster pass's targets at the internal size, with cached attachment views so steady frames
/// allocate zero `TextureView`s.
struct RasterTargets {
    size: [u32; 2],
    plane: wgpu::Texture,
    record: wgpu::Texture,
    _depth: wgpu::Texture,
    plane_view: wgpu::TextureView,
    record_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

/// What the last raster pass drew: clip chunks and quads per level, the quads those of the
/// directions that can face the eye (`facing_runs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RasterDrawn {
    /// Clip chunks drawn, levels 1 to 5.
    pub chunks: [u32; N_LEVELS],
    /// Quads drawn, levels 1 to 5.
    pub quads: [u64; N_LEVELS],
    /// Fragments shaded under the steps view (`Frame::far_raster_reading`).
    pub fragments: u64,
}

/// The far field's frame state.
pub(crate) struct FarField {
    /// Whether the far field is drawn.
    pub(crate) on: bool,
    /// Where levels 1 to 5 start along a ray and the far limit (index 5), voxels.
    pub(crate) switch_t: [f32; SWITCH_LEN],
    pub(crate) uniform: wgpu::Buffer,
    raster_uniform: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    /// `[counting][ring_clip]` pipelines: `ring_clip = false` binds `fs` (no `discard`, no
    /// `frag_depth`, Early-Z on) for ring-interior chunks; `ring_clip = true` binds `fs_clip`
    /// for ring-boundary chunks (Plan 0149 Phase 1, Plan 0166).
    pipelines: [[std::sync::OnceLock<wgpu::RenderPipeline>; 2]; 2],
    /// The modules a reload swapped in, which lazy raster pipeline builds join.
    overrides: ModuleOverrides,
    pub(crate) counter: wgpu::Buffer,
    targets: Option<RasterTargets>,
    /// Attachment `TextureView`s created across [`FarField::fit`] calls (0 on steady frames).
    views_built: u64,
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

/// Width of the world-space cell-hash dissolve band between clip level `k` and `k + 1`
/// (`k = 1..=4` -> `1.5 * 2^(k - 1) * band`, capped at 25% of the inner ring span).
fn ring_dissolve_band(switch_t: [f32; SWITCH_LEN], band: f32, k: usize) -> f32 {
    if band <= 0.0 || k == 0 || k >= N_LEVELS {
        return 0.0;
    }
    let scale = 1.5 * (1u32 << (k - 1)) as f32;
    let span = (switch_t[k] - switch_t[k - 1]).max(0.0);
    (scale * band).min(0.25 * span)
}

/// The ring rule (ADR-0095, ADR-0142): where the raster draws each of `levels` levels along a
/// ray, from the hit pass's `switch_t`. Level `k` starts at its start less [`OVERLAP`] times
/// its cell in voxels (`2^(k - 1)`) and less its dissolve band (`band` for level 1,
/// [`ring_dissolve_band`] for levels `2..=5`), so its surface reaches in front of the finer
/// level's last fragments at a grazing angle and dissolves cleanly across `switch_t[1..5]`,
/// ending at the next level's start (the last level at the far limit). Returns the starts with
/// the far limit last, and the ends.
fn raster_switch(
    switch_t: [f32; SWITCH_LEN],
    band: f32,
    levels: u8,
) -> ([f32; SWITCH_LEN], [f32; SWITCH_LEN]) {
    let limit = switch_t[N_LEVELS];
    let mut starts = [limit; SWITCH_LEN];
    let mut ends = [limit; SWITCH_LEN];
    for k in 0..N_LEVELS {
        let b = if k == 0 {
            band
        } else if k < usize::from(levels) {
            ring_dissolve_band(switch_t, band, k)
        } else {
            0.0
        };
        starts[k] = switch_t[k] - OVERLAP * (1u32 << k) as f32 - b;
        ends[k] = if k + 1 < usize::from(levels) {
            switch_t[k + 1]
        } else {
            limit
        };
    }
    (starts, ends)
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

/// One rebuilt far-raster pipeline variant ([`FarField::rebuild`]).
pub(super) struct RebuiltRaster {
    counting: bool,
    ring_clip: bool,
    pub(super) label: &'static str,
    pipeline: wgpu::RenderPipeline,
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
            switch_t: [0.0; SWITCH_LEN],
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
            pipelines: std::array::from_fn(|_| {
                [std::sync::OnceLock::new(), std::sync::OnceLock::new()]
            }),
            overrides: ModuleOverrides::new(),
            counter: buffer(
                "far fragments",
                16,
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
            ),
            targets: None,
            views_built: 0,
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
        let plane = texture(device, "far plane", size, PLANE_FORMAT);
        let record = texture(device, "far record", size, RECORD_FORMAT);
        let depth = texture(device, "far depth", size, DEPTH_FORMAT);
        let plane_view = view(&plane);
        let record_view = view(&record);
        let depth_view = view(&depth);
        self.views_built += 3;
        self.targets = Some(RasterTargets {
            size,
            plane,
            record,
            _depth: depth,
            plane_view,
            record_view,
            depth_view,
        });
    }

    /// Attachment `TextureView`s created by [`FarField::fit`] so far.
    pub(crate) fn views_built(&self) -> u64 {
        self.views_built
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

    /// Writes the far uniform (`common.wgsl`'s `far`, group 0 binding 20) for `world`.
    pub(crate) fn write_uniform(&self, queue: &wgpu::Queue, world: &GpuWorld) {
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&self.uniform_for(world)),
        );
    }

    /// Writes the far uniform for `world` and the raster uniform for view `v` of a target
    /// `size` pixels.
    pub(crate) fn write(&self, queue: &wgpu::Queue, world: &GpuWorld, v: &View, size: [u32; 2]) {
        self.write_uniform(queue, world);
        if self.on {
            let ext = world.window();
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
                    self.seam[0],
                    ext.min.0,
                    ext.size(),
                )),
            );
        }
    }

    /// The far uniform for `world`: its levels and windows while the far field is drawn, no
    /// level otherwise, and the switch distances.
    pub(crate) fn uniform_for(&self, world: &GpuWorld) -> FarUniform {
        let mut u = FarUniform {
            switch_t0: [
                self.switch_t[0],
                self.switch_t[1],
                self.switch_t[2],
                self.switch_t[3],
            ],
            switch_t1: [self.switch_t[4], self.switch_t[5], 0.0, 0.0],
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
                let w = u.window.max(1);
                let mm = (m[0].rem_euclid(w) as u32)
                    | ((m[1].rem_euclid(w) as u32) << 10)
                    | ((m[2].rem_euclid(w) as u32) << 20);
                u.min[k] = [m[0], m[1], m[2], mm as i32];
            }
        }
        u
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
            self.switch_t[N_LEVELS],
        ]
    }

    /// Whether the last [`FarField::encode`] recorded the pass.
    pub(crate) fn recorded(&self) -> bool {
        self.recorded.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Records the raster pass over `world`'s quads for view `v`, timed as `timer`'s pass `i`
    /// when given; with `counting`, the pipeline that counts its fragments.
    #[allow(clippy::too_many_arguments, reason = "pass encoder takes frame caches")]
    pub(crate) fn encode(
        &self,
        device: &wgpu::Device,
        binds: &BindCache,
        encoder: &mut wgpu::CommandEncoder,
        world: &GpuWorld,
        v: &View,
        counting: bool,
        timer: Option<(&PassTimer, u32)>,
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
        let ext = world.window();
        let ru = raster_uniform(v, t.size, bounds, self.seam[0], ext.min.0, ext.size());
        let draws = visible(
            pool,
            &ru,
            bounds,
            self.switch_t,
            self.seam[0],
            far.levels,
            |k, c| world.finer_mirrored(k, c),
        );
        *self
            .last_view
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((ru, bounds));
        let bind = binds.io(
            device,
            &self.layout,
            &[
                Res::Buf(&self.raster_uniform),
                Res::Buf(&pool.quads),
                Res::Buf(&pool.chunks),
                Res::Buf(&self.counter),
                Res::Buf(world.table()),
                Res::Buf(&self.uniform),
            ],
        );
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
            color_attachments: &[clear(&t.plane_view), clear(&t.record_view)],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: timer.map(|(t, i)| {
                if t.whole_frame() {
                    t.begin_whole_frame_render()
                } else {
                    t.render_writes_at(i)
                }
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.set_index_buffer(pool.index.slice(..), wgpu::IndexFormat::Uint32);
        let mut drawn = RasterDrawn::default();
        let eye = [ru.origin[0], ru.origin[1], ru.origin[2]];
        let whole_under = if self.all_faces {
            u32::MAX
        } else {
            WHOLE_UNDER
        };
        let mut draw_list = |ring_clip: bool, list: &[DrawChunk]| {
            if list.is_empty() {
                return;
            }
            let pipeline = self.pipelines[usize::from(counting)][usize::from(ring_clip)]
                .get_or_init(|| {
                    raster_pipeline_over(device, &self.layout, counting, ring_clip, &self.overrides)
                });
            pass.set_pipeline(pipeline);
            for d in list {
                let l = usize::from(d.level) - 1;
                let before = drawn.quads[l];
                facing_runs(d, eye, whole_under, |from, to| {
                    let base = i32::try_from(4 * (d.first + from))
                        .expect("the pool holds its quads under i32::MAX / 4");
                    pass.draw_indexed(0..6 * (to - from), base, d.slot..d.slot + 1);
                    drawn.quads[l] += u64::from(to - from);
                });
                drawn.chunks[l] += u32::from(drawn.quads[l] > before);
            }
        };
        // Draw level 1 -> 2 -> 3 -> 4 -> 5 so exact depth ties in ring overlaps keep the finer
        // level; within each level draw strictly interior chunks front-to-back with
        // `RING_CLIP = false` (Early-Z on) before boundary chunks with `RING_CLIP = true`.
        for l in 0..N_LEVELS {
            draw_list(false, &draws.interior[l]);
            draw_list(true, &draws.boundary[l]);
        }
        drop(pass);
        self.recorded
            .store(true, std::sync::atomic::Ordering::Relaxed);
        *self
            .drawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = drawn;
    }

    pub(super) fn pipeline_built(&self, counting: bool, ring_clip: bool) -> bool {
        self.pipelines[usize::from(counting)][usize::from(ring_clip)]
            .get()
            .is_some()
    }

    pub(super) fn ensure_pipeline(
        &self,
        device: &wgpu::Device,
        counting: bool,
        ring_clip: bool,
    ) -> &wgpu::RenderPipeline {
        self.pipelines[usize::from(counting)][usize::from(ring_clip)].get_or_init(|| {
            raster_pipeline_over(device, &self.layout, counting, ring_clip, &self.overrides)
        })
    }

    /// Rebuilds every built far-raster pipeline variant under `overrides` inside a validation
    /// error scope when `changed` touches `far_raster.wgsl`.
    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Vec<RebuiltRaster>, String> {
        if !joins(FAR_RASTER_MODULES, changed) {
            return Ok(Vec::new());
        }
        let composed = compose_over_for(FAR_RASTER_MODULES, overrides, device_has_f16(device));
        let mut out = Vec::new();
        for counting in [false, true] {
            for ring_clip in [false, true] {
                if self.pipelines[usize::from(counting)][usize::from(ring_clip)]
                    .get()
                    .is_some()
                {
                    let label = raster_label(counting, ring_clip);
                    let pipeline = checked_raster_pipeline(
                        device,
                        &self.layout,
                        label,
                        &composed,
                        counting,
                        ring_clip,
                    )?;
                    out.push(RebuiltRaster {
                        counting,
                        ring_clip,
                        label,
                        pipeline,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Swaps in rebuilt far-raster pipelines and stores `overrides` for later lazy builds.
    pub(super) fn swap(&mut self, rebuilt: Vec<RebuiltRaster>, overrides: &ModuleOverrides) {
        for r in rebuilt {
            self.pipelines[usize::from(r.counting)][usize::from(r.ring_clip)] =
                std::sync::OnceLock::from(r.pipeline);
        }
        self.overrides.clone_from(overrides);
    }
}

pub(super) fn raster_label(counting: bool, ring_clip: bool) -> &'static str {
    match (counting, ring_clip) {
        (false, false) => "far raster",
        (false, true) => "far raster clip",
        (true, false) => "far raster counting",
        (true, true) => "far raster counting clip",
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
    raster_pipeline(device, &raster_layout(device), false, true)
}

/// The raster pass's pipeline built from `source` (`counting` override constant and `fs` vs
/// `fs_clip` fragment entry point for `ring_clip`).
fn raster_pipeline_from(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    source: &str,
    count: bool,
    ring_clip: bool,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let constants: &[(&str, f64)] = &[("COUNT_FRAGMENTS", if count { 1.0 } else { 0.0 })];
    let fs_entry = if ring_clip { "fs_clip" } else { "fs" };
    let target = |format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    };
    let cache = crate::gpu_util::pipeline_cache(device);
    crate::gpu_util::create_render_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some(label),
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
                entry_point: Some(fs_entry),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                targets: &[target(PLANE_FORMAT), target(RECORD_FORMAT)],
            }),
            multiview_mask: None,
            cache: cache.as_ref(),
        },
    )
}

fn raster_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    count: bool,
    ring_clip: bool,
) -> wgpu::RenderPipeline {
    raster_pipeline_from(
        device,
        layout,
        raster_label(count, ring_clip),
        &raster_source_for(device_has_f16(device)),
        count,
        ring_clip,
    )
}

fn checked_raster_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    composed: &Composed,
    count: bool,
    ring_clip: bool,
) -> Result<wgpu::RenderPipeline, String> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipe = raster_pipeline_from(device, layout, label, &composed.source, count, ring_clip);
    match pollster::block_on(scope.pop()) {
        None => Ok(pipe),
        Some(e) => Err(locate_message(composed, label, &e.to_string())),
    }
}

fn raster_pipeline_over(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    count: bool,
    ring_clip: bool,
    overrides: &ModuleOverrides,
) -> wgpu::RenderPipeline {
    if touches(FAR_RASTER_MODULES, overrides) {
        let composed = compose_over_for(FAR_RASTER_MODULES, overrides, device_has_f16(device));
        if let Ok(pipe) = checked_raster_pipeline(
            device,
            layout,
            raster_label(count, ring_clip),
            &composed,
            count,
            ring_clip,
        ) {
            return pipe;
        }
    }
    raster_pipeline(device, layout, count, ring_clip)
}

/// The clip transform of view `v` on a target `size` pixels: the inverse of `pixel_ray_offset`
/// (common.wgsl) under the view's jitter, so the fragment at a pixel's centre lies on the ray
/// the hit pass casts for it.
fn raster_uniform(
    v: &View,
    size: [u32; 2],
    (switch_t, end_t): ([f32; SWITCH_LEN], [f32; SWITCH_LEN]),
    dissolve_band: f32,
    near_min: [i32; 3],
    near_size: [i32; 3],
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
    let near_mod = (near_min[0].rem_euclid(near_size[0].max(1)) as u32)
        | ((near_min[1].rem_euclid(near_size[1].max(1)) as u32) << 10)
        | ((near_min[2].rem_euclid(near_size[2].max(1)) as u32) << 20);
    RasterUniform {
        row_x: row(ax, v.right, bx),
        row_y: row(ay, v.up, by),
        row_w: [v.fwd[0], v.fwd[1], v.fwd[2], 0.0],
        origin: [v.origin[0], v.origin[1], v.origin[2], dissolve_band],
        switch_t0: [switch_t[0], switch_t[1], switch_t[2], switch_t[3]],
        switch_t1: [switch_t[4], switch_t[5], 0.0, 0.0],
        end_t0: [end_t[0], end_t[1], end_t[2], end_t[3]],
        end_t1: [end_t[4], end_t[5], 0.0, 0.0],
        near_min: [near_min[0], near_min[1], near_min[2], near_mod as i32],
        near_size: [near_size[0], near_size[1], near_size[2], 0],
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

/// Visible clip chunks partitioned per level into strictly ring-interior chunks (Early-Z
/// `RING_CLIP = false`, sorted front-to-back by `near`) and ring-boundary chunks (`RING_CLIP =
/// true`, sorted front-to-back by `near`).
#[derive(Default)]
struct VisibleDraws {
    interior: [Vec<DrawChunk>; N_LEVELS],
    boundary: [Vec<DrawChunk>; N_LEVELS],
}

/// Partitions `chunks` into per-level interior and boundary lists sorted front-to-back by `near`.
fn partition_visible(
    chunks: impl Iterator<Item = DrawChunk>,
    u: &RasterUniform,
    (start, end): ([f32; SWITCH_LEN], [f32; SWITCH_LEN]),
    far_switch: [f32; SWITCH_LEN],
    band: f32,
    levels: u8,
    finer_mirrored: impl Fn(u8, [i32; 3]) -> bool,
) -> VisibleDraws {
    let mut interior: [Vec<(f32, DrawChunk)>; N_LEVELS] = Default::default();
    let mut boundary: [Vec<(f32, DrawChunk)>; N_LEVELS] = Default::default();
    let bands: [f32; N_LEVELS] = std::array::from_fn(|k| {
        if k > 0 && k < usize::from(levels) {
            ring_dissolve_band(far_switch, band, k)
        } else {
            0.0
        }
    });
    let inner_safe: [f32; N_LEVELS] = std::array::from_fn(|k| {
        if k > 0 && bands[k] > 0.0 {
            far_switch[k] + 16.0 * (1u32 << k) as f32
        } else {
            start[k]
        }
    });
    let outer_safe: [f32; N_LEVELS] = std::array::from_fn(|k| {
        if k + 1 < N_LEVELS && bands[k + 1] > 0.0 {
            end[k] - (bands[k + 1] + 16.0 * (1u32 << (k + 1)) as f32)
        } else {
            end[k]
        }
    });
    for d in chunks {
        let k = usize::from(d.level);
        let (near, far, inside) = box_in_view(u, d.min, d.max);
        if !inside
            || near >= end[k - 1]
            || !(far >= start[k - 1] || !finer_mirrored(d.level, d.chunk))
        {
            continue;
        }
        // Small relative margin keeps interpolation rounding from crossing either ring edge or
        // inter-level dissolve band (Early-Z `RING_CLIP = false` runs strictly inside safe bands).
        let eps = 1e-4 * far.max(1.0);
        if near > inner_safe[k - 1] + eps && far + eps < outer_safe[k - 1] {
            interior[k - 1].push((near, d));
        } else {
            boundary[k - 1].push((near, d));
        }
    }
    let sort_strip = |mut v: Vec<(f32, DrawChunk)>| -> Vec<DrawChunk> {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, d)| d).collect()
    };
    VisibleDraws {
        interior: interior.map(sort_strip),
        boundary: boundary.map(sort_strip),
    }
}

/// The chunks of `pool` the pass draws, partitioned per level into interior and boundary lists
/// sorted front-to-back by `near`: those inside the view's frustum whose faces' box comes nearer
/// than their level's end and reaches past its raster start ([`raster_switch`]), or lies inside
/// the start over a finer chunk not mirrored (`finer_mirrored` false: level 0 for level 1,
/// level `k - 1` for levels `2..=5`), which the chunk is drawn in place of (Plan 0161 Phase 2).
fn visible(
    pool: &MeshPool,
    u: &RasterUniform,
    bounds: ([f32; SWITCH_LEN], [f32; SWITCH_LEN]),
    far_switch: [f32; SWITCH_LEN],
    band: f32,
    levels: u8,
    finer_mirrored: impl Fn(u8, [i32; 3]) -> bool,
) -> VisibleDraws {
    partition_visible(
        pool.draws.values().copied(),
        u,
        bounds,
        far_switch,
        band,
        levels,
        finer_mirrored,
    )
}

/// The quads under which a chunk is drawn whole, in one draw ([`facing_runs`]): the vertex
/// work its far directions cost is under the main thread's cost of a second and third draw.
const WHOLE_UNDER: u32 = 4096;

/// Calls `draw` with each run of `d`'s quads to draw from `eye` (voxels), as `from..to` past
/// the chunk's first quad: the directions that can face the eye in sign-major run order
/// (`slot = 3 * dir + axis`, `[-X, -Y, -Z, +X, +Y, +Z]`), adjacent ones joined, averaging 1.75
/// runs across the 8 octants. A `+` direction is kept while the eye is past its lowest face
/// plane less one cell of the level, a `-` direction while it is short of its highest plus one,
/// so a face within rounding of edge-on is drawn; a direction skipped holds only faces the
/// pipeline's back-face cull drops. A chunk of fewer than `whole_under` quads keeps all six,
/// one run.
fn facing_runs(d: &DrawChunk, eye: [f32; 3], whole_under: u32, mut draw: impl FnMut(u32, u32)) {
    let all = d.ends[5] < whole_under;
    let cell = (1u32 << d.level) as f32;
    let (mut from, mut to) = (0, 0);
    for s in 0..6 {
        let start = if s == 0 { 0 } else { d.ends[s - 1] };
        let end = d.ends[s];
        let axis = s % 3;
        let kept = all
            || if s >= 3 {
                eye[axis] > d.plane[s] - cell
            } else {
                eye[axis] < d.plane[s] + cell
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
#[path = "far_field_tests.rs"]
mod tests;
