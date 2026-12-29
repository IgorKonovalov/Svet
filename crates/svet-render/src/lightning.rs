//! Post-FSR 2 depth-tested 3D forked lightning render pass (`lightning.wgsl`, `ADR-0134`,
//! `Plan 0182` Phase 2).
//!
//! Draws seeded 5-stage cloud-to-ground forked channels, point-to-point [`crate::DirectedStrike`]
//! arcs, and subterranean `WeatherZoneKind::Arcs` vault discharges onto `Targets::output`
//! (`Rgba8Unorm`) right after `"fsr2 tone"` and before `"precip"`/`"exposure"`.
//!
//! Allocates `+0 B` GPU storage while idle; on the first active bolt, lazily allocates a single
//! `72,000 B` (`70.3 KiB <= 216 KiB`) storage buffer holding up to `1,500` 3D channel segments,
//! expanded in the vertex shader into depth-tested view-aligned core filament + wide ionised-air
//! halo ribbons with additive blending.

use std::sync::{Arc, Mutex, OnceLock};

use crate::frame::{
    ModuleOverrides, Params, ShaderError, TONE_MAP_WGSL, compose_over, joins, locate_message,
};
use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;
use crate::weather::channel::{
    ChannelSegment, MAX_CHANNEL_SEGMENTS, build_channel, build_directed,
};
use crate::weather::lightning::{ActiveStrike, StrikeKind};

/// WGSL source of the post-FSR 2 3D forked lightning render pass.
pub(crate) const LIGHTNING_WGSL: &str = include_str!("shaders/lightning.wgsl");

/// Bytes of the lazy `1,500`-segment GPU storage buffer (`72,000 B = 70.3 KiB <= 216 KiB`).
pub(crate) const LIGHTNING_SEGMENTS_BYTES: u64 =
    (MAX_CHANNEL_SEGMENTS as u64) * (size_of::<LightningSegmentGpu>() as u64);

/// `LightningUniform::counts[1]` bit: optical liquid `liquid_mul` holds valid water depths.
const LIGHTNING_FLAG_LIQUID_ACTIVE: u32 = 1 << 0;
/// `LightningUniform::counts[1]` bit: frame uses `ToneMap::Identity` rather than ACES.
const LIGHTNING_FLAG_IDENTITY_TONE: u32 = 1 << 1;
/// `LightningUniform::counts[1]` bit: frame uses `Exposure::Auto` (`exposure_state.current`).
const LIGHTNING_FLAG_AUTO_EXPOSURE: u32 = 1 << 2;
/// `LightningUniform::counts[1]` bit: hue-keeping luminance-shoulder tone map (Plan 0167).
const LIGHTNING_FLAG_HUE_KEEPING: u32 = 1 << 3;

/// One 3D lightning channel segment uploaded to `lightning.wgsl` (`48 B`, `Pod`, `Zeroable`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LightningSegmentGpu {
    /// `[a_x_m, a_y_m, a_z_m, t0]`.
    pub(crate) a_t0: [f32; 4],
    /// `[b_x_m, b_y_m, b_z_m, t1]`.
    pub(crate) b_t1: [f32; 4],
    /// `[half_width_m, power, level_f, energy]`.
    pub(crate) style: [f32; 4],
}

const _: () = assert!(size_of::<LightningSegmentGpu>() == 48);
const _: () = assert!(align_of::<LightningSegmentGpu>() == 4);
const _: () = assert!(LIGHTNING_SEGMENTS_BYTES <= 216 * 1024);

/// Per-frame uniform uploaded to `lightning.wgsl` (`@group(0) @binding(0)`, `128 B`, `Pod`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LightningUniform {
    /// `[origin.x, origin.y, origin.z, voxel_size_m]`.
    pub(crate) cam_origin: [f32; 4],
    /// `[right.x, right.y, right.z, tan_left]`.
    pub(crate) cam_right: [f32; 4],
    /// `[up.x, up.y, up.z, tan_right]`.
    pub(crate) cam_up: [f32; 4],
    /// `[fwd.x, fwd.y, fwd.z, tan_up]`.
    pub(crate) cam_fwd: [f32; 4],
    /// `[tan_down, out_w, out_h, int_w]`.
    pub(crate) cam_misc: [f32; 4],
    /// `[int_h, exposure, age_s, leader]`.
    pub(crate) cam_misc2: [f32; 4],
    /// `[bolt, return_stroke, impact, branch_fade]`.
    pub(crate) stage: [f32; 4],
    /// `[segment_count, flags, 0, 0]`.
    pub(crate) counts: [u32; 4],
}

const _: () = assert!(size_of::<LightningUniform>() == 128);
const _: () = assert!(align_of::<LightningUniform>() == 4);

/// Composed WGSL source for `lightning.wgsl` (prelude + tone_map + module).
pub(crate) fn lightning_source() -> String {
    compose_over(&[TONE_MAP_WGSL, LIGHTNING_WGSL], &ModuleOverrides::new()).source
}

fn lightning_bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
    let storage_ro = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let tex_2d = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("lightning"),
        entries: &[uniform(0), storage_ro(1), tex_2d(2), tex_2d(3), uniform(4)],
    })
}

fn build_lightning_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    overrides: &ModuleOverrides,
) -> Result<wgpu::RenderPipeline, String> {
    let composed = compose_over(&[TONE_MAP_WGSL, LIGHTNING_WGSL], overrides);
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("lightning"),
        source: wgpu::ShaderSource::Wgsl(composed.source.as_str().into()),
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("lightning"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let cache = crate::gpu_util::pipeline_cache(device);
    let pipe = crate::gpu_util::create_render_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("lightning"),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_lightning"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_lightning"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: cache.as_ref(),
        },
    );
    match pollster::block_on(scope.pop()) {
        None => Ok(pipe),
        Some(err) => Err(locate_message(&composed, "lightning", &err.to_string())),
    }
}

/// Builds the standalone `"lightning"` render pipeline for `internals::render_pipeline` and
/// `examples/pipeline_times.rs`.
pub(crate) fn lightning_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let layout = lightning_bind_layout(device);
    build_lightning_pipeline(device, &layout, &ModuleOverrides::new())
        .expect("built-in lightning.wgsl validates")
}

/// Cache key identifying the currently uploaded 3D bolt channel geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChannelKey {
    kind: StrikeKind,
    seed: u32,
    index: u32,
    forks: u8,
    from_bits: [u32; 3],
    to_bits: [u32; 3],
}

impl ChannelKey {
    fn of(s: &ActiveStrike) -> Self {
        Self {
            kind: s.kind,
            seed: s.seed,
            index: s.index,
            forks: s.forks,
            from_bits: s.from_m.map(f32::to_bits),
            to_bits: s.to_m.map(f32::to_bits),
        }
    }
}

struct UploadedChannel {
    key: ChannelKey,
    count: u32,
}

/// Prepared per-frame lightning draw call recorded after `"fsr2 tone"` and before `"precip"`.
pub(crate) struct LightningPlan {
    bind: wgpu::BindGroup,
    instance_count: u32,
}

/// Inputs required by [`LightningState::prepare`].
pub(crate) struct LightningPrepare<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) world: &'a GpuWorld,
    pub(crate) params: &'a Params,
    pub(crate) strike: Option<ActiveStrike>,
    pub(crate) hit_pos: &'a wgpu::Texture,
    pub(crate) liquid_mul: &'a wgpu::Texture,
    pub(crate) exposure_state: &'a wgpu::Buffer,
    pub(crate) liquid_active: bool,
    pub(crate) sky_scale: f32,
    pub(crate) output_size: [u32; 2],
    pub(crate) internal_size: [u32; 2],
    pub(crate) active: bool,
}

/// Lazy GPU pipeline, uniform and `<= 72 KiB` segment buffer for 3D forked lightning.
pub(crate) struct LightningState {
    layout: wgpu::BindGroupLayout,
    pipeline: OnceLock<wgpu::RenderPipeline>,
    uniform: wgpu::Buffer,
    segments_buf: Mutex<Option<Arc<wgpu::Buffer>>>,
    uploaded: Mutex<Option<UploadedChannel>>,
    overrides: ModuleOverrides,
}

impl LightningState {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = lightning_bind_layout(device);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lightning uniform"),
            size: size_of::<LightningUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            layout,
            pipeline: OnceLock::new(),
            uniform,
            segments_buf: Mutex::new(None),
            uploaded: Mutex::new(None),
            overrides: ModuleOverrides::new(),
        }
    }

    pub(crate) fn pipeline_built(&self) -> bool {
        self.pipeline.get().is_some()
    }

    pub(crate) fn pipeline(&self, device: &wgpu::Device) -> &wgpu::RenderPipeline {
        self.pipeline.get_or_init(|| {
            build_lightning_pipeline(device, &self.layout, &self.overrides)
                .expect("lightning.wgsl pipeline builds")
        })
    }

    /// Bytes currently allocated for the lazy lightning segment buffer (`0 B` until first bolt).
    pub(crate) fn bytes(&self) -> u64 {
        let guard = self
            .segments_buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_some() {
            LIGHTNING_SEGMENTS_BYTES
        } else {
            0
        }
    }

    /// Releases the lazy segment buffer (`WeatherQuality::Off`).
    pub(crate) fn release(&self) {
        *self
            .segments_buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self
            .uploaded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Rebuilds the lightning pipeline when `lightning.wgsl` changed during live reload.
    pub(crate) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Option<wgpu::RenderPipeline>, ShaderError> {
        if self.pipeline.get().is_none() || !joins(&[TONE_MAP_WGSL, LIGHTNING_WGSL], changed) {
            return Ok(None);
        }
        build_lightning_pipeline(device, &self.layout, overrides)
            .map(Some)
            .map_err(|message| ShaderError {
                modules: changed.iter().map(|s| (*s).to_string()).collect(),
                message,
            })
    }

    /// Swaps in a rebuilt lightning pipeline and records the latest overrides.
    pub(crate) fn swap(&mut self, pipe: Option<wgpu::RenderPipeline>, overrides: &ModuleOverrides) {
        self.overrides = overrides.clone();
        if let Some(p) = pipe {
            let cell = OnceLock::new();
            let _ = cell.set(p);
            self.pipeline = cell;
        }
    }

    /// Prepares the post-FSR 2 3D lightning draw call (`None` when idle or sheet-only).
    pub(crate) fn prepare(&self, args: LightningPrepare<'_>) -> Option<LightningPlan> {
        if !args.active {
            return None;
        }
        let strike = args.strike?;
        // Pure intra-cloud sheet lightning illuminates only Schneider's cloud pocket (0 ribbons).
        if strike.kind == StrikeKind::Sheet {
            return None;
        }
        let st = strike.stage;
        if st.bolt <= 1e-4 && st.return_stroke <= 1e-4 {
            return None;
        }

        let v = &args.params.views[0];
        let vox_m = args.world.voxel_size();
        let cam_m = glam::Vec3::from_array(v.origin) * vox_m;
        let mid_m =
            (glam::Vec3::from_array(strike.from_m) + glam::Vec3::from_array(strike.to_m)) * 0.5;
        let dist_m = cam_m.distance(mid_m);
        let span_m = glam::Vec3::from_array(strike.from_m)
            .distance(glam::Vec3::from_array(strike.to_m))
            .max(1.0);

        let buf = {
            let mut slot = self
                .segments_buf
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(slot.get_or_insert_with(|| {
                Arc::new(args.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("lightning segments"),
                    size: LIGHTNING_SEGMENTS_BYTES,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }))
            }))
        };

        let key = ChannelKey::of(&strike);
        let seg_count = {
            let mut up = self
                .uploaded
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(prev) = up.as_ref()
                && prev.key == key
            {
                prev.count
            } else {
                let raw = match strike.kind {
                    StrikeKind::CloudToGround => {
                        build_channel(strike.from_m, strike.to_m, strike.seed, strike.index)
                    }
                    StrikeKind::Directed => build_directed(&crate::weather::DirectedStrike {
                        tick: 0,
                        from_m: strike.from_m,
                        to_m: strike.to_m,
                        seed: strike.seed,
                        strength: 1.0,
                        forks: strike.forks,
                    }),
                    StrikeKind::Sheet => Vec::new(),
                };
                let gpu_segs = pack_segments(&raw, span_m, dist_m, strike.kind);
                let count = gpu_segs.len().min(MAX_CHANNEL_SEGMENTS) as u32;
                if count > 0 {
                    args.queue.write_buffer(
                        &buf,
                        0,
                        bytemuck::cast_slice(&gpu_segs[..count as usize]),
                    );
                }
                *up = Some(UploadedChannel { key, count });
                count
            }
        };
        if seg_count == 0 {
            return None;
        }

        let mut flags = 0u32;
        if args.liquid_active {
            flags |= LIGHTNING_FLAG_LIQUID_ACTIVE;
        }
        if (args.params.lighting & crate::frame::LIGHTING_IDENTITY_TONE_MAP) != 0 {
            flags |= LIGHTNING_FLAG_IDENTITY_TONE;
        }
        if (args.params.lighting & crate::frame::LIGHTING_HUE_TONE) != 0 {
            flags |= LIGHTNING_FLAG_HUE_KEEPING;
        }
        if (args.params.lighting & crate::frame::LIGHTING_AUTO_EXPOSURE) != 0 {
            flags |= LIGHTNING_FLAG_AUTO_EXPOSURE;
        }
        let branch_fade = 0.14 + 0.86 * (-st.age_s.max(0.0) * 7.5).exp();
        let u = LightningUniform {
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
                st.age_s,
                st.leader,
            ],
            stage: [
                st.bolt,
                st.return_stroke,
                args.sky_scale.max(1.0),
                branch_fade,
            ],
            counts: [seg_count, flags, 0, 0],
        };
        args.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));

        let bind = args.binds.io(
            args.device,
            &self.layout,
            &[
                Res::Buf(&self.uniform),
                Res::Buf(&buf),
                Res::Tex(args.hit_pos),
                Res::Tex(args.liquid_mul),
                Res::Buf(args.exposure_state),
            ],
        );
        // 2 instanced ribbons per segment: even = hot core filament, odd = wide ionised halo.
        Some(LightningPlan {
            bind,
            instance_count: seg_count * 2,
        })
    }

    /// Records the `"lightning"` render pass onto `output_view`.
    pub(crate) fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        output_view: &wgpu::TextureView,
        plan: &LightningPlan,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let pipe = self.pipeline(device);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("lightning"),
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
        pass.draw(0..6, 0..plan.instance_count);
    }
}

fn pack_segments(
    raw: &[ChannelSegment],
    span_m: f32,
    dist_m: f32,
    kind: StrikeKind,
) -> Vec<LightningSegmentGpu> {
    let base_w = if kind == StrikeKind::Directed && span_m < 120.0 {
        (span_m * 0.0032).clamp(0.05, 0.24)
    } else {
        (dist_m * 0.0014).clamp(0.38, 1.85)
    };
    raw.iter()
        .take(MAX_CHANNEL_SEGMENTS)
        .map(|s| {
            let level_scale = match s.level {
                0 => 1.35,
                1 => 0.55 + 0.38 * s.power,
                2 => 0.36 + 0.25 * s.power,
                _ => 0.24 + 0.18 * s.power,
            };
            let energy = s.power
                * match s.level {
                    0 => 1.0,
                    1 => 0.52,
                    2 => 0.32,
                    _ => 0.18,
                };
            LightningSegmentGpu {
                a_t0: [s.a_m[0], s.a_m[1], s.a_m[2], s.t0],
                b_t1: [s.b_m[0], s.b_m[1], s.b_m[2], s.t1],
                style: [base_w * level_scale, s.power, f32::from(s.level), energy],
            }
        })
        .collect()
}
