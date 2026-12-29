//! Post-FSR 2 zero-buffer instanced precipitation and surface contacts (`precip.wgsl`,
//! `ADR-0031`, `Plan 0036` Phase 3 / Phase 5).
//!
//! Draws camera-wrapped rain streaks (Atlas terminal speeds, shutter stretch, sub-pixel width
//! compensation), fluttering snowflakes (distance/sub-pixel softened; settling silently into
//! `snow_cover` with zero ground flashes), and world-hashed rain contacts (upward splash jets on
//! open non-snow solid ground and shoreline-checked concentric ripple rings strictly on
//! `MaterialFlags::LIQUID` hits) directly onto `Targets::output` (`Rgba8Unorm`) AFTER FSR 2 and
//! BEFORE HUD, with `+0 B` vertex/particle buffers and zero startup pipelines when clear.

use std::sync::OnceLock;

use crate::fall_map::{FALL_CELL_M, FALL_MAP_RES, FALL_SPAN_M, FallMapPlan};
use crate::frame::{
    ModuleOverrides, NO_OVERRIDES, Params, TONE_MAP_WGSL, compose_over, joins, locate_message,
    touches,
};
use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;
use crate::weather::{Weather, WeatherQuality, WeatherZone, WeatherZoneKind};

/// WGSL source of the post-FSR 2 precipitation render pass.
pub(crate) const PRECIP_WGSL: &str = include_str!("shaders/precip.wgsl");

/// Flag bit in `PrecipUniform::mirror_info[3]`: `liquid_mul` holds live water-surface depths.
pub(crate) const PRECIP_FLAG_LIQUID_ACTIVE: u32 = 1 << 0;
/// Flag bit in `PrecipUniform::mirror_info[3]`: identity tone map (skip ACES curve).
pub(crate) const PRECIP_FLAG_IDENTITY_TONE: u32 = 1 << 1;
/// Flag bit in `PrecipUniform::mirror_info[3]`: `FallMap` is active (else unoccluded fallback).
pub(crate) const PRECIP_FLAG_FALL_MAP: u32 = 1 << 2;
/// Flag bit in `PrecipUniform::mirror_info[3]`: hue-keeping luminance-shoulder tone map (Plan 0167).
pub(crate) const PRECIP_FLAG_HUE_KEEPING: u32 = 1 << 3;

/// Composed WGSL source (`prelude` + `tone_map.wgsl` + `precip.wgsl`) for `shader_sources()` and portability checks.
pub(crate) fn precip_source() -> String {
    compose_over(&[TONE_MAP_WGSL, PRECIP_WGSL], &NO_OVERRIDES).source
}

/// Uniform block uploaded to `precip.wgsl` (`@group(0) @binding(0)`).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PrecipUniform {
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
    /// `[internal_h, exposure, time_s, particle_scale]`
    pub(crate) cam_misc2: [f32; 4],
    /// `[rain, snow, wetness, snow_cover]`
    pub(crate) weather_rates: [f32; 4],
    /// `[wind_x_m_s, wind_y_m_s, advect_x_m, advect_y_m]`
    pub(crate) wind_advect: [f32; 4],
    /// `[fall_origin_x_m, fall_origin_y_m, cell_m (0.2), map_res (1024.0)]`
    pub(crate) fall_origin: [f32; 4],
    /// `[slant_x, slant_y, ceiling_z_m, inv_span_m]`
    pub(crate) fall_slant: [f32; 4],
    /// `[lit_r, lit_g, lit_b, flash_luma]`
    pub(crate) sky_lit: [f32; 4],
    /// `[rain_count, snow_count, contact_count, seed_lo]`
    pub(crate) counts: [u32; 4],
    /// `[spore_count, drip_zone_only, snow_zone_only, zone_count]` (`ADR-0134`)
    pub(crate) zone_counts: [u32; 4],
    /// `[window_min_x, y, z, window_min_mod]`
    pub(crate) window_min: [i32; 4],
    /// `[window_size_x, y, z, units_per_shard]`
    pub(crate) window_size: [i32; 4],
    /// `[shard_magic, tick_lo, contact_grid_edge, flags]`
    pub(crate) mirror_info: [u32; 4],
}

/// Prepared draw call for one frame's `"precip"` render pass (`+0 B` vertex/particle buffers).
pub(crate) struct PrecipPlan {
    pub(crate) bind: wgpu::BindGroup,
    pub(crate) total_instances: u32,
}

/// Arguments for [`PrecipState::prepare`].
pub(crate) struct PrecipPrepare<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) world: &'a GpuWorld,
    pub(crate) params: &'a Params,
    pub(crate) weather: &'a Weather,
    pub(crate) weather_uniform: &'a wgpu::Buffer,
    pub(crate) zones: &'a [WeatherZone],
    pub(crate) quality: WeatherQuality,
    pub(crate) fall_map: Option<&'a FallMapPlan>,
    pub(crate) fall_sentinel: &'a wgpu::Texture,
    pub(crate) hit_pos: &'a wgpu::Texture,
    pub(crate) liquid_mul: &'a wgpu::Texture,
    pub(crate) liquid_active: bool,
    pub(crate) sky_ambient: [f32; 3],
    pub(crate) output_size: [u32; 2],
    pub(crate) internal_size: [u32; 2],
    pub(crate) active: bool,
}

/// Lazy post-FSR 2 precipitation render pipeline and uniform buffer owned by `WeatherStateGpu`.
pub(crate) struct PrecipState {
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    pipeline: OnceLock<wgpu::RenderPipeline>,
    overrides: ModuleOverrides,
}

fn precip_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let tex_f = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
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
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("precip"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex_f(1),
            tex_f(2),
            tex_f(3),
            storage(4),
            storage(5),
            storage(6),
            storage(7),
            storage(8),
            storage(9),
            storage(10),
            wgpu::BindGroupLayoutEntry {
                binding: 11,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn build_precip_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("precip"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("precip"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let cache = crate::gpu_util::pipeline_cache(device);
    crate::gpu_util::create_render_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("precip"),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_precip"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_precip"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: cache.as_ref(),
        },
    )
}

/// The precipitation pass's render pipeline as the renderer builds it (its layout, targets and
/// no depth), for a pipeline-creation reading outside the frame.
pub(crate) fn precip_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    build_precip_pipeline(device, &precip_layout(device), &precip_source())
}

/// Peak intensities for active `(Drip, Snow, Spores)` weather zones.
fn zone_precip_peaks(zones: &[WeatherZone]) -> (f32, f32, f32) {
    let (mut drip, mut snow, mut spores) = (0.0_f32, 0.0_f32, 0.0_f32);
    for z in zones {
        if !z.is_active() {
            continue;
        }
        match z.kind {
            WeatherZoneKind::Drip => drip = drip.max(z.intensity),
            WeatherZoneKind::Snow => snow = snow.max(z.intensity),
            WeatherZoneKind::Spores => spores = spores.max(z.intensity),
            WeatherZoneKind::Arcs => {}
        }
    }
    (drip, snow, spores)
}

/// Computes `(rain_count, snow_count, contact_edge)` for one frame's precipitation pass.
/// Ground contact instances (splashes and `LIQUID` rings) are dispatched strictly during rain;
/// pure snowfall emits `0` ground contact particles.
pub(crate) fn precip_instance_counts(
    quality: WeatherQuality,
    rain: f32,
    snow: f32,
) -> (u32, u32, u32) {
    let scale = quality.particle_scale();
    let rain_count = if rain > 0.0 && scale > 0.0 {
        ((rain * 5600.0 * scale).round() as u32).clamp(256, 9600)
    } else {
        0
    };
    let snow_count = if snow > 0.0 && scale > 0.0 {
        ((snow * 3600.0 * scale).round() as u32).clamp(256, 6400)
    } else {
        0
    };
    let contact_edge: u32 = if rain > 0.0 {
        match quality {
            WeatherQuality::Off => 0,
            WeatherQuality::Low => 32,
            WeatherQuality::Medium => 44,
            WeatherQuality::High => 56,
        }
    } else {
        0
    };
    (rain_count, snow_count, contact_edge)
}

impl PrecipState {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = precip_layout(device);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("precip uniform"),
            size: size_of::<PrecipUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            layout,
            uniform,
            pipeline: OnceLock::new(),
            overrides: ModuleOverrides::new(),
        }
    }

    pub(crate) fn pipeline_built(&self) -> bool {
        self.pipeline.get().is_some()
    }

    pub(crate) fn pipeline(&self, device: &wgpu::Device) -> &wgpu::RenderPipeline {
        self.pipeline.get_or_init(|| {
            let src = if touches(&[TONE_MAP_WGSL, PRECIP_WGSL], &self.overrides) {
                compose_over(&[TONE_MAP_WGSL, PRECIP_WGSL], &self.overrides).source
            } else {
                precip_source()
            };
            build_precip_pipeline(device, &self.layout, &src)
        })
    }

    /// Rebuilds the precipitation render pipeline during `Frame::reload_shaders` if already built.
    pub(crate) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Option<wgpu::RenderPipeline>, String> {
        if self.pipeline.get().is_none() || !joins(&[TONE_MAP_WGSL, PRECIP_WGSL], changed) {
            return Ok(None);
        }
        let composed = compose_over(&[TONE_MAP_WGSL, PRECIP_WGSL], overrides);
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipe = build_precip_pipeline(device, &self.layout, &composed.source);
        match pollster::block_on(scope.pop()) {
            None => Ok(Some(pipe)),
            Some(e) => Err(locate_message(&composed, "precip", &e.to_string())),
        }
    }

    pub(crate) fn swap(&mut self, pipe: Option<wgpu::RenderPipeline>, overrides: &ModuleOverrides) {
        self.overrides = overrides.clone();
        if let Some(p) = pipe {
            let cell = OnceLock::new();
            let _ = cell.set(p);
            self.pipeline = cell;
        }
    }

    /// Prepares the post-FSR 2 precipitation draw call (`None` when clear, dry, or non-shaded).
    pub(crate) fn prepare(&self, args: PrecipPrepare<'_>) -> Option<PrecipPlan> {
        if !args.active {
            return None;
        }
        let st = args.weather.state();
        let (zone_drip, zone_snow, zone_spores) = zone_precip_peaks(args.zones);
        let eff_rain = st.rain.max(zone_drip);
        let eff_snow = st.snow.max(zone_snow);
        if eff_rain <= 0.0 && eff_snow <= 0.0 && zone_spores <= 0.0 {
            return None;
        }
        let scale = args.quality.particle_scale();
        let (rain_count, snow_count, contact_edge) =
            precip_instance_counts(args.quality, eff_rain, eff_snow);
        let spore_count = if zone_spores > 0.0 {
            ((6_000.0 * scale * zone_spores).round() as u32).clamp(128, 12_000)
        } else {
            0
        };
        let contact_count = contact_edge * contact_edge;
        let total_instances = rain_count + snow_count + contact_count + spore_count;
        if total_instances == 0 {
            return None;
        }

        let v = &args.params.views[0];
        let vox_m = args.world.voxel_size();
        let m = args.weather.moisture();
        let adv = args.weather.wind_advect_m();
        let flash = args.weather.flash_radiance();
        let flash_luma = 0.2126 * flash[0] + 0.7152 * flash[1] + 0.0722 * flash[2];
        let (fall_tex, fall_origin_m, fall_slant, ceiling_z_m, has_fall) = match args.fall_map {
            Some(f) => (
                &f.gpu.maps[f.active_idx],
                f.active_origin_m,
                f.active_slant,
                f.ceiling_z_m,
                true,
            ),
            None => (args.fall_sentinel, [0.0, 0.0], [0.0, 0.0], 64.0, false),
        };
        let mut flags = 0u32;
        if args.liquid_active {
            flags |= PRECIP_FLAG_LIQUID_ACTIVE;
        }
        if (args.params.lighting & crate::frame::LIGHTING_IDENTITY_TONE_MAP) != 0 {
            flags |= PRECIP_FLAG_IDENTITY_TONE;
        }
        if (args.params.lighting & crate::frame::LIGHTING_HUE_TONE) != 0 {
            flags |= PRECIP_FLAG_HUE_KEEPING;
        }
        if has_fall {
            flags |= PRECIP_FLAG_FALL_MAP;
        }
        let u = PrecipUniform {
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
                args.params.exposure.max(1e-4),
                args.weather.time_s(),
                scale,
            ],
            weather_rates: [
                eff_rain,
                eff_snow,
                m.wetness.max(zone_drip),
                m.snow_cover.max(zone_snow),
            ],
            wind_advect: [st.wind_m_s[0], st.wind_m_s[1], adv[0], adv[1]],
            fall_origin: [
                fall_origin_m[0],
                fall_origin_m[1],
                FALL_CELL_M,
                FALL_MAP_RES as f32,
            ],
            fall_slant: [fall_slant[0], fall_slant[1], ceiling_z_m, 1.0 / FALL_SPAN_M],
            sky_lit: [
                (args.sky_ambient[0] + flash[0]).max(0.28),
                (args.sky_ambient[1] + flash[1]).max(0.30),
                (args.sky_ambient[2] + flash[2]).max(0.34),
                flash_luma,
            ],
            counts: [
                rain_count,
                snow_count,
                contact_count,
                args.weather.seed() as u32,
            ],
            zone_counts: [
                spore_count,
                u32::from(zone_drip > 0.0 && st.rain <= 0.0),
                u32::from(zone_snow > 0.0 && st.snow <= 0.0),
                args.zones.len() as u32,
            ],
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
            mirror_info: [
                args.params.store_size[3] as u32,
                args.weather.tick() as u32,
                contact_edge,
                flags,
            ],
        };
        args.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));

        let bind = args.binds.io_at(
            args.device,
            &self.layout,
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            &[
                Res::Buf(&self.uniform),
                Res::Tex(fall_tex),
                Res::Tex(args.hit_pos),
                Res::Tex(args.liquid_mul),
                Res::Buf(args.world.table()),
                Res::Buf(args.world.records()),
                Res::Buf(args.world.materials()),
                Res::Buf(args.world.pool_shard(0)),
                Res::Buf(args.world.pool_shard(1)),
                Res::Buf(args.world.pool_shard(2)),
                Res::Buf(args.world.pool_shard(3)),
                Res::Buf(args.weather_uniform),
            ],
        );
        Some(PrecipPlan {
            bind,
            total_instances,
        })
    }

    /// Records the post-FSR 2 instanced precipitation render pass onto `output_view`.
    pub(crate) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        plan: &PrecipPlan,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let pipe = self.pipeline(device);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("precip"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &plan.bind, &[]);
        pass.draw(0..6, 0..plan.total_instances);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_snow_dispatches_zero_ground_contacts_while_rain_dispatches_contacts() {
        let (r, s, c_edge) = precip_instance_counts(WeatherQuality::High, 0.0, 1.0);
        assert_eq!(r, 0);
        assert!(s > 0);
        assert_eq!(
            c_edge, 0,
            "pure snowfall must dispatch 0 ground contact particles"
        );
        let (r2, s2, c_edge2) = precip_instance_counts(WeatherQuality::High, 1.0, 0.0);
        assert!(r2 > 0);
        assert_eq!(s2, 0);
        assert_eq!(c_edge2, 56);
        assert!(
            !PRECIP_WGSL.contains("KIND_PUFF"),
            "precip.wgsl must not retain retired KIND_PUFF snow-ground contact dots"
        );
    }
}
