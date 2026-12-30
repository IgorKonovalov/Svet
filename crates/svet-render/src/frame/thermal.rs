//! Post-FSR 2 stateless instanced 3D voxel flame and rising ember/spark render pass
//! (`thermal_draw.wgsl`, `ADR-0133`, `Plan 0181` Phase 5).
//!
//! Draws animated 3-tier `5 cm` voxel flames + glowing base embers and deterministic rising
//! `2–3.5 cm` ember/spark cubes directly onto `Targets::output` (`Rgba8Unorm`) bound with the
//! shared lazy `Depth16Unorm` reverse-Z z-buffer, after `"fsr2 tone"` and before `"exposure"`.
//! Allocates `+0 B` vertex/particle buffers and records `0` draws when no active thermal fire
//! plume (`SHAPE_PLUME | THERMAL_BLACKBODY` with `peak_temp_k > 900.0`) exists.

use std::sync::OnceLock;

use super::*;
use crate::media::{MAX_MEDIA_VOLUMES, MediaVolume};

/// WGSL source of the post-FSR 2 `"thermal draw"` render pass.
pub(crate) const THERMAL_DRAW_WGSL: &str = include_str!("../shaders/thermal_draw.wgsl");

/// Total instanced cubes per active fire emitter (`7 x 7 x 14 = 686` flame cells + `64` sparks).
const INSTANCES_PER_EMITTER: u32 = 7 * 7 * 14 + 64;

pub(crate) const TD_AUTO_EXPOSURE: u32 = 1 << 0;
pub(crate) const TD_IDENTITY_TONE: u32 = 1 << 1;

/// Reverse-Z near plane in voxels (`2.5 cm` at `0.10 m`).
const THERMAL_NEAR_Z: f32 = 0.25;
/// Maximum draw distance in voxels (`96 m` at `0.10 m`, matching `FROXEL_FAR_M`).
const THERMAL_MAX_DRAW_DIST: f32 = 960.0;

/// Composed WGSL source (`prelude` + `tone_map.wgsl` + `thermal_draw.wgsl`) for `shader_sources_for`
/// and portability.
pub(crate) fn thermal_draw_source_for(shader_f16: bool) -> String {
    compose_over_for(
        &[TONE_MAP_WGSL, THERMAL_DRAW_WGSL],
        &NO_OVERRIDES,
        shader_f16,
    )
    .source
}

/// One active `SHAPE_PLUME | THERMAL_BLACKBODY` emitter packed for `thermal_draw.wgsl` (`48 B`).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ThermalEmitterGpu {
    /// `[base_x_m, base_y_m, base_z_m, radius_m]`
    pub(crate) base_r: [f32; 4],
    /// `[height_m, peak_temp_k, smoke_ratio, buoyancy_m_s]`
    pub(crate) params: [f32; 4],
    /// `[wind_x_m_s, wind_y_m_s, noise_amp, seed_bits]`
    pub(crate) wind_seed: [f32; 4],
}

/// Uniform block uploaded to `thermal_draw.wgsl` (`@group(0) @binding(0)`, `1696 B`).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ThermalDrawUniform {
    pub(crate) cam_origin: [f32; 4],
    pub(crate) cam_right: [f32; 4],
    pub(crate) cam_up: [f32; 4],
    pub(crate) cam_fwd: [f32; 4],
    pub(crate) cam_misc: [f32; 4],
    pub(crate) cam_misc2: [f32; 4],
    pub(crate) time_info: [f32; 4],
    pub(crate) window_min: [i32; 4],
    pub(crate) window_size: [i32; 4],
    pub(crate) draw_info: [u32; 4],
    pub(crate) emitters: [ThermalEmitterGpu; MAX_MEDIA_VOLUMES],
}

const _: () = assert!(size_of::<ThermalEmitterGpu>() == 48);
const _: () = assert!(size_of::<ThermalDrawUniform>() == 1696);
const _: () = assert!(size_of::<ThermalDrawUniform>().is_multiple_of(16));

/// Prepared draw call for one frame's `"thermal draw"` render pass.
pub(crate) struct ThermalDrawPlan {
    pub(crate) bind: wgpu::BindGroup,
    pub(crate) depth_view: wgpu::TextureView,
    pub(crate) instances: u32,
}

fn thermal_draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
    let tex = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("thermal draw"),
        entries: &[
            uniform(0),
            uniform(1),
            storage(2),
            storage(3),
            storage(4),
            storage(5),
            storage(6),
            storage(7),
            tex(8),
        ],
    })
}

fn build_thermal_draw_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("thermal draw"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("thermal draw"),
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
            "thermal depth seed",
            "vs_depth_seed",
            "fs_depth_seed",
            wgpu::ColorWrites::empty(),
            wgpu::CompareFunction::Always,
        ),
        make(
            "thermal draw",
            "vs_thermal",
            "fs_thermal",
            wgpu::ColorWrites::ALL,
            wgpu::CompareFunction::Greater,
        ),
    )
}

/// Builds the standalone `"thermal draw"` render pipeline (`internals::render_pipeline`).
pub(crate) fn thermal_draw_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    build_thermal_draw_pipelines(
        device,
        &thermal_draw_layout(device),
        &thermal_draw_source_for(device_has_f16(device)),
    )
    .1
}

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// Position-stable deterministic seed for a thermal emitter so camera distance re-sorting never
/// jumps a brazier's flame or spark phase (`ADR-0076`).
fn emitter_seed(base_m: [f32; 3]) -> u32 {
    let qx = (base_m[0] * 100.0).round() as i32 as u32;
    let qy = (base_m[1] * 100.0).round() as i32 as u32;
    let qz = (base_m[2] * 100.0).round() as i32 as u32;
    hash_u32(
        qx.wrapping_mul(73_856_093)
            ^ qy.wrapping_mul(19_349_663)
            ^ qz.wrapping_mul(83_492_791)
            ^ 0xA5A5_5A5A,
    )
}

/// Lazy post-FSR 2 `"thermal draw"` render pipeline and uniform state owned by [`MediaState`].
pub(super) struct ThermalState {
    layout: wgpu::BindGroupLayout,
    pipelines: OnceLock<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    uniform: OnceLock<wgpu::Buffer>,
    overrides: ModuleOverrides,
}

impl ThermalState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        Self {
            layout: thermal_draw_layout(device),
            pipelines: OnceLock::new(),
            uniform: OnceLock::new(),
            overrides: ModuleOverrides::new(),
        }
    }

    fn pipelines(&self, device: &wgpu::Device) -> &(wgpu::RenderPipeline, wgpu::RenderPipeline) {
        self.pipelines.get_or_init(|| {
            let f16 = device_has_f16(device);
            let src = if touches(&[TONE_MAP_WGSL, THERMAL_DRAW_WGSL], &self.overrides) {
                compose_over_for(&[TONE_MAP_WGSL, THERMAL_DRAW_WGSL], &self.overrides, f16).source
            } else {
                thermal_draw_source_for(f16)
            };
            build_thermal_draw_pipelines(device, &self.layout, &src)
        })
    }

    fn uniform(&self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.uniform.get_or_init(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("thermal draw uniform"),
                size: size_of::<ThermalDrawUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>, String> {
        if self.pipelines.get().is_none() || !joins(&[TONE_MAP_WGSL, THERMAL_DRAW_WGSL], changed) {
            return Ok(None);
        }
        let composed = compose_over_for(
            &[TONE_MAP_WGSL, THERMAL_DRAW_WGSL],
            overrides,
            device_has_f16(device),
        );
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipes = build_thermal_draw_pipelines(device, &self.layout, &composed.source);
        match pollster::block_on(scope.pop()) {
            None => Ok(Some(pipes)),
            Some(e) => Err(locate_message(&composed, "thermal draw", &e.to_string())),
        }
    }

    pub(super) fn swap(
        &mut self,
        pipes: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
        overrides: &ModuleOverrides,
    ) {
        self.overrides = overrides.clone();
        if let Some(p) = pipes {
            let cell = OnceLock::new();
            let _ = cell.set(p);
            self.pipelines = cell;
        }
    }
}

impl Frame {
    /// Packs active `SHAPE_PLUME | THERMAL_BLACKBODY` fire emitters (`peak_temp_k > 900.0`) and
    /// prepares the post-FSR 2 `"thermal draw"` render pass (`None` when zero active fire plumes
    /// exist or the view is non-shaded/cutaway).
    pub(super) fn prepare_thermal_draw(
        &self,
        world: &GpuWorld,
        p: &Params,
        keep: Keep,
    ) -> Option<ThermalDrawPlan> {
        if !self.state.look.view.shades()
            || self.state.look.cutaway
            || self.media.quality == crate::VolumetricQuality::Off
        {
            return None;
        }
        let mut emitters = [ThermalEmitterGpu::default(); MAX_MEDIA_VOLUMES];
        let mut count = 0usize;
        for vol in &self.media.volumes[..self.media.volume_count] {
            let is_fire = (vol.flags & MediaVolume::SHAPE_MASK) == MediaVolume::SHAPE_PLUME
                && (vol.flags & MediaVolume::THERMAL_BLACKBODY) != 0
                && vol.params[0] > 900.0
                && vol.half_extents_m[2] > 0.0;
            if !is_fire {
                continue;
            }
            let base_m = [
                vol.center_m[0],
                vol.center_m[1],
                vol.center_m[2] - vol.half_extents_m[2],
            ];
            let radius_m = vol.half_extents_m[0].max(vol.half_extents_m[1]).max(0.05);
            let height_m = (2.0 * vol.half_extents_m[2]).max(0.10);
            let buoyancy = vol.params[2].max(vol.velocity_m_s[2]).max(0.0);
            emitters[count] = ThermalEmitterGpu {
                base_r: [base_m[0], base_m[1], base_m[2], radius_m],
                params: [height_m, vol.params[0], vol.params[1], buoyancy],
                wind_seed: [
                    vol.velocity_m_s[0],
                    vol.velocity_m_s[1],
                    vol.noise_amp,
                    f32::from_bits(emitter_seed(base_m)),
                ],
            };
            count += 1;
        }
        if count == 0 {
            return None;
        }

        let t = &self.targets;
        let output_size = [t.output.width(), t.output.height()];
        let depth_view = self.rubble.ensure_depth(&self.device, output_size);
        let v = &p.views[0];
        let vox_m = world.voxel_size();
        let mut flags = 0u32;
        if (p.lighting & LIGHTING_AUTO_EXPOSURE) != 0 {
            flags |= TD_AUTO_EXPOSURE;
        }
        if (p.lighting & LIGHTING_IDENTITY_TONE_MAP) != 0 {
            flags |= TD_IDENTITY_TONE;
        }
        let time_s = self.media.peek_time_s(self.dt, keep);
        let u = ThermalDrawUniform {
            cam_origin: [v.origin[0], v.origin[1], v.origin[2], vox_m],
            cam_right: [v.right[0], v.right[1], v.right[2], v.tan_left],
            cam_up: [v.up[0], v.up[1], v.up[2], v.tan_right],
            cam_fwd: [v.fwd[0], v.fwd[1], v.fwd[2], v.tan_up],
            cam_misc: [
                v.tan_down,
                output_size[0] as f32,
                output_size[1] as f32,
                t.width as f32,
            ],
            cam_misc2: [
                t.height as f32,
                p.exposure.max(1e-6),
                THERMAL_NEAR_Z,
                THERMAL_MAX_DRAW_DIST,
            ],
            time_info: [time_s, 0.0, 0.0, 0.0],
            window_min: [
                p.window_min[0],
                p.window_min[1],
                p.window_min[2],
                p.window_min_mod as i32,
            ],
            window_size: [
                p.window_size[0],
                p.window_size[1],
                p.window_size[2],
                p.units_per_shard as i32,
            ],
            draw_info: [flags, count as u32, p.store_size[3] as u32, p.frame],
            emitters,
        };
        let uniform_buf = self.media.thermal.uniform(&self.device);
        self.queue
            .write_buffer(uniform_buf, 0, bytemuck::bytes_of(&u));

        let bind = self.binds.io_at(
            &self.device,
            &self.media.thermal.layout,
            &[0, 1, 2, 3, 4, 5, 6, 7, 8],
            &[
                Res::Buf(uniform_buf),
                Res::Buf(self.exposure.state_uniform()),
                Res::Buf(world.table()),
                Res::Buf(world.records()),
                Res::Buf(world.pool_shard(0)),
                Res::Buf(world.pool_shard(1)),
                Res::Buf(world.pool_shard(2)),
                Res::Buf(world.pool_shard(3)),
                Res::Tex(&t.hit_pos[self.cur]),
            ],
        );
        Some(ThermalDrawPlan {
            bind,
            depth_view,
            instances: count as u32 * INSTANCES_PER_EMITTER,
        })
    }

    /// Records the post-FSR 2 depth-buffered `"thermal draw"` render pass onto `Targets::output`.
    pub(super) fn encode_thermal_draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        plan: &ThermalDrawPlan,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let (depth_seed_pipe, draw_pipe) = self.media.thermal.pipelines(&self.device);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("thermal draw"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.targets.output_view,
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
        pass.set_pipeline(depth_seed_pipe);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(draw_pipe);
        pass.draw(0..36, 0..plan.instances);
    }
}
