//! Tier 3 GPU micro-rubble simulation and instanced rendering (`ADR-0138`, `Plan 0196`).
//!
//! Holds the lazy profile-sized GPU chip ring (`65,536` chips = `4.00 MiB` on `Floor`/`Rich`,
//! `16,384` = `1.00 MiB` on `Portable`, `+0 B` idle until the first non-empty
//! [`crate::Frame::push_rubble`]), stepped in compute by `rubble_step.wgsl` against `mirror.wgsl`
//! 64-byte brick occupancy bitmasks with floor sleeping (`CHIP_SLEEPING`) and dirty-edit AABB
//! wake-up, and rendered post-FSR 2 by `rubble_draw.wgsl` as hardware-depth-buffered
//! (`Depth16Unorm`) instanced 3D oriented boxes onto `Targets::output`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::frame::{
    FLAG_SHADOWS, LIGHTING_AUTO_EXPOSURE, LIGHTING_IDENTITY_TONE_MAP, LIGHTING_LAMP,
    ModuleOverrides, NO_OVERRIDES, Params, TONE_MAP_WGSL, compose_over_for, joins, locate_message,
    touches,
};
use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;

/// WGSL source of the `"rubble step"` compute pass (`ADR-0138`).
pub(crate) const RUBBLE_STEP_WGSL: &str = include_str!("shaders/rubble_step.wgsl");
/// WGSL source of the post-FSR 2 `"rubble draw"` instanced 3D-box render pass (`ADR-0138`).
pub(crate) const RUBBLE_DRAW_WGSL: &str = include_str!("shaders/rubble_draw.wgsl");

/// Composed WGSL source (`prelude` + `tone_map.wgsl` + `rubble_draw.wgsl`) for `shader_sources()` and portability.
pub(crate) fn rubble_draw_source_for(shader_f16: bool) -> String {
    compose_over_for(
        &[TONE_MAP_WGSL, RUBBLE_DRAW_WGSL],
        &NO_OVERRIDES,
        shader_f16,
    )
    .source
}

/// Chip flag bit 0: slot holds a live chip.
pub const CHIP_ALIVE: u32 = 1 << 0;
/// Chip flag bit 1: chip is resting on solid ground and skips brick-mask reads until woken.
pub const CHIP_SLEEPING: u32 = 1 << 1;

/// Chip ring capacity on `Floor`, `Performance`, `High` and `Rich` (`65,536 * 64 B = 4.00 MiB`).
pub const RUBBLE_CAPACITY_FULL: u32 = 65_536;
/// Chip ring capacity on `Portable` (`16,384 * 64 B = 1.00 MiB`).
pub const RUBBLE_CAPACITY_PORTABLE: u32 = 16_384;
/// Maximum micro-rubble chips ingested in a single frame.
pub(crate) const RUBBLE_MAX_SPAWNS_PER_FRAME: usize = 4_096;
/// Maximum dirty-edit AABBs checked per frame to wake resting chips.
pub(crate) const RUBBLE_MAX_WAKE_BOXES: usize = 16;
/// Compute workgroup size of `rubble_step.wgsl`.
pub(crate) const RUBBLE_WORKGROUP: u32 = 64;

/// Flag bits packed into `RubbleDrawUniform::draw_info[0]`.
pub(crate) const RD_AUTO_EXPOSURE: u32 = 1 << 0;
pub(crate) const RD_IDENTITY_TONE: u32 = 1 << 1;
pub(crate) const RD_LAMP_ON: u32 = 1 << 2;
pub(crate) const RD_SHADOWS: u32 = 1 << 3;

/// Reverse-Z near plane for `rubble_draw.wgsl` in voxels (`2.5 cm` at `0.10 m` scale).
const RUBBLE_NEAR_Z: f32 = 0.25;
/// Maximum draw distance for `rubble_draw.wgsl` in voxels (`40 m` at `0.10 m` scale).
const RUBBLE_MAX_DRAW_DIST: f32 = 400.0;

/// One GPU micro-rubble spawn submitted via [`crate::Frame::push_rubble`] (`ADR-0138`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuRubbleSpawn {
    /// World voxel-space spawn position.
    pub pos_voxels: [f32; 3],
    /// Half-extent in voxels (`0.25` for a 5 cm carve chip or `0.50` for a 10 cm fracture brick
    /// at `0.10 m` voxel scale).
    pub half_voxels: f32,
    /// Initial linear velocity in voxels per second.
    pub vel_voxels_s: [f32; 3],
    /// Low 16 bits: `MaterialId`; high 16 bits: deterministic spin seed.
    pub material_id: u32,
}

/// One `64 B` GPU chip slot in the micro-rubble LRU storage ring (`ADR-0138`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RubbleChip {
    /// World voxel-space centre.
    pub pos: [f32; 3],
    /// Half-extent in voxels (`0.25` or `0.50` at `0.10 m`).
    pub half: f32,
    /// Linear velocity in voxels per second.
    pub vel: [f32; 3],
    /// Bit 0: `CHIP_ALIVE`; bit 1: `CHIP_SLEEPING`; bits 8..16: `restitution` (`1/256`);
    /// bits 16..24: `friction` (`1/256`); bits 24..32: consecutive quiet supported frames.
    pub flags: u32,
    /// Unit orientation quaternion `(x, y, z, w)`.
    pub rot_q: [f32; 4],
    /// Angular velocity in radians per second.
    pub ang_vel: [f32; 3],
    /// Low 16 bits: `MaterialId`; high 16 bits: saturating age in frames.
    pub mat_and_age: u32,
}

const _: () = assert!(size_of::<RubbleChip>() == 64);

/// Uniform block uploaded to `rubble_step.wgsl` (`@group(2) @binding(0)`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct RubbleStepUniform {
    /// `[dt_s, gravity_voxels_s2, air_drag_per_s, voxel_size_m]`
    pub(crate) sim: [f32; 4],
    /// `[capacity, populated, _pad0, _pad1]`
    pub(crate) ring: [u32; 4],
    /// `[wake_count, frame, wake_all, _pad]`
    pub(crate) wake_meta: [u32; 4],
    /// Up to [`RUBBLE_MAX_WAKE_BOXES`] world-voxel inclusive `[min, max]` wake AABBs.
    pub(crate) wake_boxes: [[i32; 4]; 2 * RUBBLE_MAX_WAKE_BOXES],
}

const _: () = assert!(size_of::<RubbleStepUniform>().is_multiple_of(16));

/// Uniform block uploaded to `rubble_draw.wgsl` (`@group(0) @binding(0)`).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct RubbleDrawUniform {
    /// `[cam_origin_x, y, z (voxels), voxel_size_m]`
    pub(crate) cam_origin: [f32; 4],
    /// `[cam_right_x, y, z, tan_left]`
    pub(crate) cam_right: [f32; 4],
    /// `[cam_up_x, y, z, tan_right]`
    pub(crate) cam_up: [f32; 4],
    /// `[cam_fwd_x, y, z, tan_up]`
    pub(crate) cam_fwd: [f32; 4],
    /// `[tan_down, output_w, output_h, internal_w]`
    pub(crate) cam_misc: [f32; 4],
    /// `[internal_h, manual_exposure, near_z, max_dist]`
    pub(crate) cam_misc2: [f32; 4],
    /// `[key_dir_x, y, z, has_key]`
    pub(crate) key_dir: [f32; 4],
    /// `[key_e_r, g, b (surface-attenuated), sky_on]`
    pub(crate) key_e: [f32; 4],
    /// `[lamp_pos_x, y, z, lamp_intensity]`
    pub(crate) lamp_pos: [f32; 4],
    /// `[lamp_dir_x, y, z, lamp_cos_inner]`
    pub(crate) lamp_dir: [f32; 4],
    /// `[lamp_col_r, g, b, lamp_cos_outer]`
    pub(crate) lamp_col: [f32; 4],
    /// `[window_min_x, y, z, window_min_mod]`
    pub(crate) window_min: [i32; 4],
    /// `[window_size_x, y, z, units_per_shard]`
    pub(crate) window_size: [i32; 4],
    /// `[store_origin_x, y, z, store_shift]`
    pub(crate) store_origin: [i32; 4],
    /// `[store_size_x, y, z, shard_magic]`
    pub(crate) store_size: [i32; 4],
    /// `[flags, frame, populated, sun_steps]`
    pub(crate) draw_info: [u32; 4],
}

const _: () = assert!(size_of::<RubbleDrawUniform>().is_multiple_of(16));

/// Prepared dispatch for one frame's `"rubble step"` compute pass.
pub(crate) struct RubbleStepPlan {
    pub(crate) bind: wgpu::BindGroup,
    pub(crate) workgroups: u32,
}

/// Static 36-index `u16` list for 6 quad faces sharing 4 vertices per face (`24` vertices total)
/// so both triangles `(0, 1, 2)` and `(0, 2, 3)` share provoking vertex `0` for flat face shading.
const CUBE_INDICES: [u16; 36] = [
    0, 1, 2, 0, 2, 3, // +X
    4, 5, 6, 4, 6, 7, // -X
    8, 9, 10, 8, 10, 11, // +Y
    12, 13, 14, 12, 14, 15, // -Y
    16, 17, 18, 16, 18, 19, // +Z
    20, 21, 22, 20, 22, 23, // -Z
];

/// Prepared draw call for one frame's post-FSR 2 `"rubble draw"` render pass.
pub(crate) struct RubbleDrawPlan {
    pub(crate) bind: wgpu::BindGroup,
    pub(crate) indices: wgpu::Buffer,
    pub(crate) depth_view: wgpu::TextureView,
    pub(crate) instances: u32,
}

/// Arguments for [`RubbleState::prepare_step`].
pub(crate) struct RubbleStepArgs<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) step_layout: &'a wgpu::BindGroupLayout,
    pub(crate) world: &'a GpuWorld,
    pub(crate) dt: f32,
    pub(crate) frame: u32,
    pub(crate) wake_boxes: &'a [[[i32; 3]; 2]],
    pub(crate) wake_overflow: bool,
}

/// Arguments for [`RubbleState::prepare_draw`].
pub(crate) struct RubbleDrawArgs<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) world: &'a GpuWorld,
    pub(crate) params: &'a Params,
    pub(crate) sky: Option<&'a crate::sky::Sky>,
    pub(crate) exposure_state: &'a wgpu::Buffer,
    pub(crate) emission_scale: &'a wgpu::Buffer,
    pub(crate) store_pool: &'a wgpu::Buffer,
    pub(crate) hit_pos: &'a wgpu::Texture,
    pub(crate) sky_e: &'a wgpu::Buffer,
    pub(crate) output_size: [u32; 2],
    pub(crate) internal_size: [u32; 2],
    pub(crate) active: bool,
}

struct RubbleDepth {
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    size: [u32; 2],
}

impl RubbleDepth {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rubble depth"),
            size: wgpu::Extent3d {
                width: size[0].max(1),
                height: size[1].max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth16Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            _tex: tex,
            view,
            size,
        }
    }

    fn bytes(&self) -> u64 {
        u64::from(self.size[0]) * u64::from(self.size[1]) * 2
    }
}

struct RubbleGpu {
    chips: wgpu::Buffer,
    step_uniform: wgpu::Buffer,
    draw_uniform: wgpu::Buffer,
    indices: wgpu::Buffer,
    capacity: u32,
}

struct RubbleInner {
    pending: Vec<GpuRubbleSpawn>,
    gpu: Option<RubbleGpu>,
    depth: Option<RubbleDepth>,
    capacity: u32,
    cursor: u32,
    populated: u32,
}

fn rubble_draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let uniform = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rubble draw"),
        entries: &[
            uniform(0),
            uniform(1),
            storage(2),
            storage(3),
            storage(4),
            storage(5),
            storage(6),
            storage(7),
            storage(8),
            storage(9),
            storage(10),
            storage(11),
            tex(12, wgpu::TextureSampleType::Float { filterable: false }),
            tex(13, wgpu::TextureSampleType::Sint),
            uniform(14),
        ],
    })
}

fn build_rubble_draw_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rubble draw"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rubble draw"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let cache = crate::gpu_util::pipeline_cache(device);
    let make = |label, vs, fs, write_mask, depth_compare| {
        crate::gpu_util::create_render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth16Unorm,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: cache.as_ref(),
            },
        )
    };
    (
        make(
            "rubble depth seed",
            "vs_depth_seed",
            "fs_depth_seed",
            wgpu::ColorWrites::empty(),
            wgpu::CompareFunction::Always,
        ),
        make(
            "rubble draw",
            "vs_rubble",
            "fs_rubble",
            wgpu::ColorWrites::ALL,
            wgpu::CompareFunction::Greater,
        ),
    )
}

/// Builds the `"rubble draw"` render pipeline (`examples/pipeline_times.rs`).
pub(crate) fn rubble_draw_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    build_rubble_draw_pipelines(
        device,
        &rubble_draw_layout(device),
        &rubble_draw_source_for(crate::frame::device_has_f16(device)),
    )
    .1
}

/// Evaluates Hillaire 2020 atmospheric transmittance along zenith cosine `mu` from `alt_km`
/// above the planet surface so `rubble_draw.wgsl` matches `sky.wgsl::key_light_at`.
fn sky_sun_transmittance(sky: &crate::sky::Sky, cam_z: f32, voxel_size: f32, mu: f32) -> [f32; 3] {
    if mu <= 0.0 {
        return [0.0; 3];
    }
    let a = &sky.atmosphere;
    let alt_km = ((cam_z - sky.altitude_zero_z) * voxel_size + sky.base_altitude_m).max(0.0) * 1e-3;
    let r0 = a.bottom_radius_km + alt_km;
    let disc = (r0 * r0 * (mu * mu - 1.0) + a.top_radius_km * a.top_radius_km).max(0.0);
    let t_top = (-r0 * mu + disc.sqrt()).max(0.0);
    let steps = 16usize;
    let dt = t_top / steps as f32;
    let mut od = [0.0f32; 3];
    for s in 0..steps {
        let t = (s as f32 + 0.5) * dt;
        let h = ((r0 * r0 + t * t + 2.0 * r0 * t * mu).sqrt() - a.bottom_radius_km).max(0.0);
        let dr = (-h / a.rayleigh_scale_height_km.max(1e-3)).exp();
        let dm = (-h / a.mie_scale_height_km.max(1e-3)).exp();
        let doz = (1.0 - (h - 25.0).abs() / 15.0).max(0.0);
        for (c, slot) in od.iter_mut().enumerate() {
            let ext = a.rayleigh_scattering[c] * 1000.0 * dr
                + a.mie_extinction[c] * 1000.0 * dm
                + a.ozone_absorption[c] * 1000.0 * doz;
            *slot += ext * dt;
        }
    }
    od.map(|d| (-d).exp())
}

/// Lazy GPU micro-rubble ring and draw pipeline state owned by [`crate::Frame`].
///
/// Allocates `0 B` and records `0` dispatches/draws until the first non-empty
/// [`crate::Frame::push_rubble`] call.
pub(crate) struct RubbleState {
    inner: Mutex<RubbleInner>,
    draw_layout: wgpu::BindGroupLayout,
    draw_pipelines: OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    overrides: ModuleOverrides,
    last_step_dispatches: AtomicU32,
}

impl RubbleState {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            inner: Mutex::new(RubbleInner {
                pending: Vec::new(),
                gpu: None,
                depth: None,
                capacity: RUBBLE_CAPACITY_FULL,
                cursor: 0,
                populated: 0,
            }),
            draw_layout: rubble_draw_layout(device),
            draw_pipelines: OnceLock::new(),
            overrides: ModuleOverrides::new(),
            last_step_dispatches: AtomicU32::new(0),
        }
    }

    fn draw_pipelines(
        &self,
        device: &wgpu::Device,
    ) -> &(wgpu::RenderPipeline, wgpu::RenderPipeline) {
        self.draw_pipelines.get_or_init(|| {
            let f16 = crate::frame::device_has_f16(device);
            let src = if touches(&[TONE_MAP_WGSL, RUBBLE_DRAW_WGSL], &self.overrides) {
                compose_over_for(&[TONE_MAP_WGSL, RUBBLE_DRAW_WGSL], &self.overrides, f16).source
            } else {
                rubble_draw_source_for(f16)
            };
            build_rubble_draw_pipelines(device, &self.draw_layout, &src)
        })
    }

    /// Rebuilds the `"rubble draw"` render pipelines during `Frame::reload_shaders` if already built.
    pub(crate) fn rebuild_draw(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>, String> {
        if self.draw_pipelines.get().is_none()
            || !joins(&[TONE_MAP_WGSL, RUBBLE_DRAW_WGSL], changed)
        {
            return Ok(None);
        }
        let composed = compose_over_for(
            &[TONE_MAP_WGSL, RUBBLE_DRAW_WGSL],
            overrides,
            crate::frame::device_has_f16(device),
        );
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipes = build_rubble_draw_pipelines(device, &self.draw_layout, &composed.source);
        match pollster::block_on(scope.pop()) {
            None => Ok(Some(pipes)),
            Some(e) => Err(locate_message(&composed, "rubble draw", &e.to_string())),
        }
    }

    pub(crate) fn swap_draw(
        &mut self,
        pipes: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
        overrides: &ModuleOverrides,
    ) {
        self.overrides = overrides.clone();
        if let Some(p) = pipes {
            let cell = OnceLock::new();
            let _ = cell.set(p);
            self.draw_pipelines = cell;
        }
    }

    fn inner_mut(&mut self) -> &mut RubbleInner {
        self.inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RubbleInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Queues micro-rubble spawns to be ingested on the next encoded frame.
    pub(crate) fn push(&mut self, spawns: &[GpuRubbleSpawn]) {
        if !spawns.is_empty() {
            self.inner_mut().pending.extend_from_slice(spawns);
        }
    }

    /// Ensures the shared lazy output-sized `Depth16Unorm` z-buffer exists and returns its view.
    pub(crate) fn ensure_depth(
        &self,
        device: &wgpu::Device,
        output_size: [u32; 2],
    ) -> wgpu::TextureView {
        Self::depth_view_locked(&mut self.lock(), device, output_size)
    }

    fn depth_view_locked(
        inner: &mut RubbleInner,
        device: &wgpu::Device,
        output_size: [u32; 2],
    ) -> wgpu::TextureView {
        if inner.depth.as_ref().is_none_or(|d| d.size != output_size) {
            inner.depth = Some(RubbleDepth::new(device, output_size));
        }
        inner.depth.as_ref().expect("depth allocated").view.clone()
    }

    /// Releases the lazy `Depth16Unorm` texture on resize so the next active draw recreates it.
    pub(crate) fn clear_depth(&mut self) {
        self.inner_mut().depth = None;
    }

    /// Updates the profile-derived chip ring capacity; drops any existing ring whose capacity
    /// differs so the next spawn allocates at the new profile's budget.
    pub(crate) fn sync_capacity(&mut self, capacity: u32) {
        let inner = self.inner_mut();
        if inner.capacity == capacity {
            return;
        }
        inner.capacity = capacity;
        if inner.gpu.as_ref().is_some_and(|g| g.capacity != capacity) {
            inner.gpu = None;
            inner.depth = None;
            inner.cursor = 0;
            inner.populated = 0;
        }
    }

    /// Drops the lazy GPU ring and clears pending spawns (`Frame::restart_as_new`).
    #[cfg(feature = "test-support")]
    pub(crate) fn reset(&mut self) {
        let inner = self.inner_mut();
        inner.pending.clear();
        inner.gpu = None;
        inner.depth = None;
        inner.cursor = 0;
        inner.populated = 0;
        self.last_step_dispatches.store(0, Ordering::Relaxed);
    }

    /// Bytes occupied by allocated micro-rubble GPU buffers and lazy depth target (`0` while idle).
    pub(crate) fn bytes(&self) -> u64 {
        let inner = self.lock();
        let depth_bytes = inner.depth.as_ref().map_or(0, RubbleDepth::bytes);
        depth_bytes
            + inner.gpu.as_ref().map_or(0, |g| {
                g.chips.size() + g.step_uniform.size() + g.draw_uniform.size() + g.indices.size()
            })
    }

    /// Active ring capacity (slots) derived from the frame's profile.
    pub(crate) fn capacity(&self) -> u32 {
        self.lock().capacity
    }

    /// Number of compute dispatches recorded in `"rubble step"` on the last encode (`0` while idle).
    pub(crate) fn last_step_dispatches(&self) -> u32 {
        self.last_step_dispatches.load(Ordering::Relaxed)
    }

    /// Reads back the populated slots `[0..populated]` of the GPU chip ring for tests.
    pub(crate) fn read_chips(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<RubbleChip> {
        let (buf, populated) = {
            let inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match (&inner.gpu, inner.populated) {
                (Some(g), n) if n > 0 => (g.chips.clone(), n),
                _ => return Vec::new(),
            }
        };
        let bytes = crate::readback::read_buffer(
            device,
            queue,
            &buf,
            0,
            u64::from(populated) * size_of::<RubbleChip>() as u64,
        );
        bytemuck::pod_collect_to_vec(&bytes)
    }

    /// Lazily allocates the chip ring on the first spawn, uploads any queued spawns directly into
    /// the circular ring, writes `RubbleStepUniform` with wake AABBs, and returns the step
    /// dispatch plan (`None` while idle).
    pub(crate) fn prepare_step(&self, args: RubbleStepArgs<'_>) -> Option<RubbleStepPlan> {
        let RubbleStepArgs {
            device,
            queue,
            binds,
            step_layout,
            world,
            dt,
            frame,
            wake_boxes,
            wake_overflow,
        } = args;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let drained: Vec<GpuRubbleSpawn> = if inner.pending.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut inner.pending)
                .into_iter()
                .filter(|s| s.pos_voxels.iter().all(|c| c.is_finite()))
                .collect()
        };
        if drained.is_empty() && inner.populated == 0 {
            self.last_step_dispatches.store(0, Ordering::Relaxed);
            return None;
        }
        let capacity = inner.capacity;
        if inner.gpu.is_none() {
            let chip_bytes = u64::from(capacity) * size_of::<RubbleChip>() as u64;
            let chips = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rubble chips"),
                size: chip_bytes,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let step_uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rubble step uniform"),
                size: size_of::<RubbleStepUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let draw_uniform = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rubble draw uniform"),
                size: size_of::<RubbleDrawUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let indices = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rubble cube indices"),
                size: size_of_val(&CUBE_INDICES) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&indices, 0, bytemuck::bytes_of(&CUBE_INDICES));
            inner.gpu = Some(RubbleGpu {
                chips,
                step_uniform,
                draw_uniform,
                indices,
                capacity,
            });
        }

        if !drained.is_empty() {
            let selected = cap_spawns_proportionally(drained, RUBBLE_MAX_SPAWNS_PER_FRAME);
            let start = inner.cursor;
            let mut staged = Vec::with_capacity(selected.len());
            for s in selected {
                let slot = (start + staged.len() as u32) % capacity;
                let mat_id = (s.material_id & 0xFFFF) as u16;
                let (restitution, friction) = world.material_physics(mat_id);
                if let Some(chip) = build_chip(s, slot, restitution, friction) {
                    staged.push(chip);
                }
            }
            if !staged.is_empty() {
                let gpu = inner.gpu.as_ref().expect("allocated above");
                let count = staged.len() as u32;
                let first = count.min(capacity - start) as usize;
                let stride = size_of::<RubbleChip>() as u64;
                queue.write_buffer(
                    &gpu.chips,
                    u64::from(start) * stride,
                    bytemuck::cast_slice(&staged[..first]),
                );
                if first < staged.len() {
                    queue.write_buffer(&gpu.chips, 0, bytemuck::cast_slice(&staged[first..]));
                }
                inner.cursor = (start + count) % capacity;
                inner.populated = inner.populated.saturating_add(count).min(capacity);
            }
        }

        let populated = inner.populated;
        if populated == 0 {
            self.last_step_dispatches.store(0, Ordering::Relaxed);
            return None;
        }

        let gpu = inner.gpu.as_ref().expect("allocated above");
        let voxel_size = world.voxel_size().max(1e-3);
        let dt_clamped = if dt.is_finite() {
            dt.clamp(0.0, 0.05)
        } else {
            0.0
        };
        let wake_all = u32::from(wake_overflow || wake_boxes.len() > RUBBLE_MAX_WAKE_BOXES);
        let wake_count = if wake_all != 0 {
            0
        } else {
            wake_boxes.len() as u32
        };
        let mut boxes_gpu = [[0i32; 4]; 2 * RUBBLE_MAX_WAKE_BOXES];
        for (i, &[min, max]) in wake_boxes.iter().take(wake_count as usize).enumerate() {
            boxes_gpu[2 * i] = [min[0], min[1], min[2], 0];
            boxes_gpu[2 * i + 1] = [max[0], max[1], max[2], 0];
        }
        let u = RubbleStepUniform {
            sim: [dt_clamped, 9.81 / voxel_size, 0.15, voxel_size],
            ring: [capacity, populated, 0, 0],
            wake_meta: [wake_count, frame, wake_all, 0],
            wake_boxes: boxes_gpu,
        };
        queue.write_buffer(&gpu.step_uniform, 0, bytemuck::bytes_of(&u));

        let bind = binds.io(
            device,
            step_layout,
            &[Res::Buf(&gpu.step_uniform), Res::Buf(&gpu.chips)],
        );
        self.last_step_dispatches.store(1, Ordering::Relaxed);
        Some(RubbleStepPlan {
            bind,
            workgroups: populated.div_ceil(RUBBLE_WORKGROUP),
        })
    }

    /// Prepares the post-FSR 2 `"rubble draw"` render pass (`None` when idle or non-shaded).
    pub(crate) fn prepare_draw(&self, args: RubbleDrawArgs<'_>) -> Option<RubbleDrawPlan> {
        if !args.active {
            return None;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let populated = inner.populated;
        if populated == 0 || inner.gpu.is_none() {
            return None;
        }
        let depth_view = Self::depth_view_locked(&mut inner, args.device, args.output_size);
        let gpu = inner.gpu.as_ref().expect("checked above");

        let v = &args.params.views[0];
        let vox_m = args.world.voxel_size();
        let (key_dir, key_e) = match args.sky {
            Some(s) => match s.key_light() {
                Some((_, b)) => {
                    let tr = sky_sun_transmittance(s, v.origin[2], vox_m, b.direction[2]);
                    (
                        [b.direction[0], b.direction[1], b.direction[2], 1.0],
                        [
                            b.illuminance[0] * tr[0],
                            b.illuminance[1] * tr[1],
                            b.illuminance[2] * tr[2],
                            1.0,
                        ],
                    )
                }
                None => ([0.0; 4], [0.0, 0.0, 0.0, 1.0]),
            },
            None => ([0.0; 4], [0.0; 4]),
        };
        let mut flags = 0u32;
        if (args.params.lighting & LIGHTING_AUTO_EXPOSURE) != 0 {
            flags |= RD_AUTO_EXPOSURE;
        }
        if (args.params.lighting & LIGHTING_IDENTITY_TONE_MAP) != 0 {
            flags |= RD_IDENTITY_TONE;
        }
        if (args.params.lighting & LIGHTING_LAMP) != 0 {
            flags |= RD_LAMP_ON;
        }
        if (args.params.flags & FLAG_SHADOWS) != 0 {
            flags |= RD_SHADOWS;
        }
        let lamp = &args.params.lamp;
        let u = RubbleDrawUniform {
            cam_origin: [v.origin[0], v.origin[1], v.origin[2], vox_m],
            cam_right: [v.right[0], v.right[1], v.right[2], v.tan_left],
            cam_up: [v.up[0], v.up[1], v.up[2], v.tan_right],
            cam_fwd: [v.fwd[0], v.fwd[1], v.fwd[2], v.tan_up],
            cam_misc: [
                v.tan_down,
                args.output_size[0] as f32,
                args.output_size[1] as f32,
                args.internal_size[0] as f32,
            ],
            cam_misc2: [
                args.internal_size[1] as f32,
                args.params.exposure.max(1e-6),
                RUBBLE_NEAR_Z,
                RUBBLE_MAX_DRAW_DIST,
            ],
            key_dir,
            key_e,
            lamp_pos: [lamp.pos[0], lamp.pos[1], lamp.pos[2], lamp.intensity],
            lamp_dir: [lamp.dir[0], lamp.dir[1], lamp.dir[2], lamp.cos_inner],
            lamp_col: [lamp.color[0], lamp.color[1], lamp.color[2], lamp.cos_outer],
            window_min: [
                args.params.window_min[0],
                args.params.window_min[1],
                args.params.window_min[2],
                args.params.window_min_mod as i32,
            ],
            window_size: [
                args.params.window_size[0],
                args.params.window_size[1],
                args.params.window_size[2],
                args.params.units_per_shard as i32,
            ],
            store_origin: args.params.store_origin,
            store_size: args.params.store_size,
            draw_info: [flags, args.params.frame, populated, 24],
        };
        args.queue
            .write_buffer(&gpu.draw_uniform, 0, bytemuck::bytes_of(&u));

        let bind = args.binds.io_at(
            args.device,
            &self.draw_layout,
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
            &[
                Res::Buf(&gpu.draw_uniform),
                Res::Buf(args.exposure_state),
                Res::Buf(&gpu.chips),
                Res::Buf(args.world.materials()),
                Res::Buf(args.emission_scale),
                Res::Buf(args.store_pool),
                Res::Buf(args.world.table()),
                Res::Buf(args.world.records()),
                Res::Buf(args.world.pool_shard(0)),
                Res::Buf(args.world.pool_shard(1)),
                Res::Buf(args.world.pool_shard(2)),
                Res::Buf(args.world.pool_shard(3)),
                Res::Tex(args.hit_pos),
                Res::Tex(args.world.column_map()),
                Res::Buf(args.sky_e),
            ],
        );
        Some(RubbleDrawPlan {
            bind,
            indices: gpu.indices.clone(),
            depth_view,
            instances: populated,
        })
    }

    /// Records the post-FSR 2 depth-buffered instanced 3D-box micro-rubble render pass onto
    /// `output_view`.
    pub(crate) fn encode_draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        plan: &RubbleDrawPlan,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let (depth_seed_pipe, draw_pipe) = self.draw_pipelines(device);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rubble draw"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &plan.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &plan.bind, &[]);
        // Seed `Depth16Unorm` with conservative world `hit_pos.w` logarithmic reverse-Z so
        // `fs_rubble` needs no `discard` and runs with full hardware Early-Z / Hi-Z rejection.
        pass.set_pipeline(depth_seed_pipe);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(draw_pipe);
        pass.set_index_buffer(plan.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..36, 0, 0..plan.instances);
    }
}

/// Low-bias 32-bit hash matching `common.wgsl::hash_u32`.
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn hash_unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Converts a [`GpuRubbleSpawn`] + material `(restitution, friction)` into a `64 B` GPU chip.
/// Returns `None` if `pos_voxels` has any non-finite component, and zeros any non-finite
/// `vel_voxels_s` component so `NaN` never enters `vel`, `spin_amp` or `ang_vel`.
fn build_chip(s: GpuRubbleSpawn, slot: u32, restitution: u8, friction: u8) -> Option<RubbleChip> {
    if !s.pos_voxels.iter().all(|c| c.is_finite()) {
        return None;
    }
    let vel = s.vel_voxels_s.map(|c| if c.is_finite() { c } else { 0.0 });
    let mat_id = s.material_id & 0xFFFF;
    let seed = s.material_id >> 16;
    let h0 = hash_u32(seed ^ mat_id.wrapping_mul(0x9E37_79B9) ^ slot.wrapping_mul(0x85EB_CA6B));
    let h1 = hash_u32(h0 ^ 0xA24B_AED4);
    let h2 = hash_u32(h1 ^ 0x9FB2_1C65);
    let h3 = hash_u32(h2 ^ 0x27D4_EB2D);

    let rot_q = if seed == 0 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        let u1 = hash_unit(h0);
        let u2 = hash_unit(h1) * std::f32::consts::TAU;
        let u3 = hash_unit(h2) * std::f32::consts::TAU;
        let r1 = (1.0 - u1).max(0.0).sqrt();
        let r2 = u1.max(0.0).sqrt();
        [r1 * u2.sin(), r1 * u2.cos(), r2 * u3.sin(), r2 * u3.cos()]
    };

    let speed = (f64::from(vel[0]).powi(2) + f64::from(vel[1]).powi(2) + f64::from(vel[2]).powi(2))
        .sqrt() as f32;
    let spin_amp = if seed == 0 && speed == 0.0 {
        0.0
    } else if speed.is_finite() {
        (speed * 0.25).clamp(1.5, 9.0)
    } else {
        9.0
    };
    let ang_vel = [
        (hash_unit(h3) * 2.0 - 1.0) * spin_amp,
        (hash_unit(hash_u32(h3 ^ 1)) * 2.0 - 1.0) * spin_amp,
        (hash_unit(hash_u32(h3 ^ 2)) * 2.0 - 1.0) * spin_amp,
    ];

    let half = if s.half_voxels.is_finite() {
        s.half_voxels.clamp(0.05, 1.0)
    } else {
        0.25
    };
    let flags = CHIP_ALIVE | (u32::from(restitution) << 8) | (u32::from(friction) << 16);
    Some(RubbleChip {
        pos: s.pos_voxels,
        half,
        vel,
        flags,
        rot_q,
        ang_vel,
        mat_and_age: mat_id,
    })
}

/// Caps `spawns` to `cap` entries while preserving proportional representation across materials
/// and keeping a `>= 1` floor per present `MaterialId` (up to `cap` distinct materials) via
/// largest-remainder rounding, matching `apps/flythrough/src/rubble.rs`.
fn cap_spawns_proportionally(spawns: Vec<GpuRubbleSpawn>, cap: usize) -> Vec<GpuRubbleSpawn> {
    if spawns.len() <= cap {
        return spawns;
    }
    if cap == 0 {
        return Vec::new();
    }
    let mut by_mat: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (idx, s) in spawns.iter().enumerate() {
        by_mat
            .entry((s.material_id & 0xFFFF) as u16)
            .or_default()
            .push(idx);
    }
    let mut active: Vec<(u16, usize)> = by_mat
        .iter()
        .map(|(&mat, idxs)| (mat, idxs.len()))
        .collect();
    let scaled: Vec<(u16, usize)> = if active.len() >= cap {
        active.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        active.truncate(cap);
        active.sort_by_key(|&(m, _)| m);
        active.into_iter().map(|(m, _)| (m, 1)).collect()
    } else {
        let k = active.len();
        let rem = (cap - k) as u128;
        let total_excess: u128 = active.iter().map(|&(_, n)| (n - 1) as u128).sum();
        let mut alloc = Vec::with_capacity(k);
        let mut remainders = Vec::with_capacity(k);
        let mut used = k;
        for (idx, &(mat, count)) in active.iter().enumerate() {
            let excess = (count - 1) as u128;
            let num = rem * excess;
            let extra = (num / total_excess) as usize;
            let frac = num % total_excess;
            let a = 1 + extra;
            alloc.push(a);
            used += extra;
            if a < count {
                remainders.push((frac, count, mat, idx));
            }
        }
        let mut leftover = cap.saturating_sub(used);
        remainders.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for &(_, _, _, idx) in &remainders {
            if leftover == 0 {
                break;
            }
            alloc[idx] += 1;
            leftover -= 1;
        }
        active
            .into_iter()
            .zip(alloc)
            .map(|((m, _), n)| (m, n))
            .collect()
    };

    let mut keep_indices = Vec::with_capacity(cap);
    for (mat, want) in scaled {
        let idxs = &by_mat[&mat];
        let have = idxs.len();
        if want >= have {
            keep_indices.extend_from_slice(idxs);
        } else {
            for i in 0..want {
                keep_indices.push(idxs[(i * have) / want]);
            }
        }
    }
    keep_indices.sort_unstable();
    keep_indices.into_iter().map(|i| spawns[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_layout_matches_64_byte_contract() {
        assert_eq!(size_of::<RubbleChip>(), 64);
        assert_eq!(size_of::<GpuRubbleSpawn>(), 32);
        assert_eq!(
            u64::from(RUBBLE_CAPACITY_FULL) * size_of::<RubbleChip>() as u64,
            4 << 20
        );
        assert_eq!(
            u64::from(RUBBLE_CAPACITY_PORTABLE) * size_of::<RubbleChip>() as u64,
            1 << 20
        );
    }

    #[test]
    fn build_chip_packs_flags_and_unit_quaternion() {
        let c = build_chip(
            GpuRubbleSpawn {
                pos_voxels: [10.0, 12.0, 20.0],
                half_voxels: 0.25,
                vel_voxels_s: [5.0, -3.0, 8.0],
                material_id: 7 | (42 << 16),
            },
            3,
            120,
            180,
        )
        .expect("finite spawn builds chip");
        assert_eq!(c.flags & CHIP_ALIVE, CHIP_ALIVE);
        assert_eq!(c.flags & CHIP_SLEEPING, 0);
        assert_eq!((c.flags >> 8) & 0xFF, 120);
        assert_eq!((c.flags >> 16) & 0xFF, 180);
        assert_eq!(c.mat_and_age & 0xFFFF, 7);
        let qlen =
            (c.rot_q[0].powi(2) + c.rot_q[1].powi(2) + c.rot_q[2].powi(2) + c.rot_q[3].powi(2))
                .sqrt();
        assert!((qlen - 1.0).abs() < 1e-5, "unit quaternion: {qlen}");
    }

    #[test]
    fn build_chip_skips_non_finite_pos_and_sanitizes_velocity() {
        let bad_pos = GpuRubbleSpawn {
            pos_voxels: [1.0, f32::NAN, 3.0],
            half_voxels: 0.25,
            vel_voxels_s: [1.0, 2.0, 3.0],
            material_id: 1,
        };
        assert!(build_chip(bad_pos, 0, 50, 100).is_none());

        let inf_pos = GpuRubbleSpawn {
            pos_voxels: [f32::INFINITY, 0.0, 0.0],
            ..bad_pos
        };
        assert!(build_chip(inf_pos, 0, 50, 100).is_none());

        let bad_vel = GpuRubbleSpawn {
            pos_voxels: [1.0, 2.0, 3.0],
            half_voxels: f32::NAN,
            vel_voxels_s: [f32::NAN, f32::NEG_INFINITY, 4.0],
            material_id: 2 | (9 << 16),
        };
        let chip = build_chip(bad_vel, 1, 50, 100).expect("finite pos builds chip");
        assert_eq!(chip.vel, [0.0, 0.0, 4.0]);
        assert_eq!(chip.half, 0.25);
        assert!(chip.ang_vel.iter().all(|c| c.is_finite()));
        assert!(chip.rot_q.iter().all(|c| c.is_finite()));
    }

    #[test]
    fn cap_spawns_proportionally_preserves_minority_materials() {
        let mut spawns = Vec::new();
        for i in 0..5000u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [i as f32, 0.0, 0.0],
                half_voxels: 0.25,
                vel_voxels_s: [0.0; 3],
                material_id: 1,
            });
        }
        spawns.push(GpuRubbleSpawn {
            pos_voxels: [1.0, 1.0, 1.0],
            half_voxels: 0.25,
            vel_voxels_s: [0.0; 3],
            material_id: 2,
        });
        for i in 0..3u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [2.0, i as f32, 2.0],
                half_voxels: 0.25,
                vel_voxels_s: [0.0; 3],
                material_id: 3,
            });
        }
        let capped = cap_spawns_proportionally(spawns, 64);
        assert_eq!(capped.len(), 64);
        let c1 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 1)
            .count();
        let c2 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 2)
            .count();
        let c3 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 3)
            .count();
        assert_eq!(c2, 1, "single-chip minority material must be preserved");
        assert!(c3 >= 1, "small minority material must be preserved");
        assert_eq!(c1 + c2 + c3, 64);
    }
}
