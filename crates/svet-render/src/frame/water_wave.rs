//! Lazy toroidal 2D shallow-water heightfield, bathymetry cache and [`WaveImpulse`] queue
//! (`water_wave.wgsl`, ADR-0135, Plan 0184 Phase 2).
//!
//! Dry worlds allocate zero shallow-water textures (`bytes() == 0`) and record zero dispatches.
//! On the first encode over a [`crate::GpuWorld`] with a `LIQUID` material row,
//! [`WaterWaveState::prepare`] allocates `wave_ping_pong` (`2 x 2.00 MiB` `Rg32Float` `(eta, v_z)`)
//! and `wave_bathy` (`2.00 MiB` `Rg32Float` `(z_surf_m, depth_H_m)`), `6.00 MiB` total.

use std::sync::{Arc, Mutex, atomic::AtomicU32};

use super::liquid::LiquidParams;
use crate::gpu_util::{BindCache, Res};

/// Edge resolution of the toroidal shallow-water wave heightfield (`512 x 512`).
pub const WATER_WAVE_RES: u32 = 512;

/// Physical texel pitch of the shallow-water heightfield in metres (`76.8 m x 76.8 m` span).
pub const WATER_WAVE_TEXEL_M: f32 = 0.15;

/// Maximum [`WaveImpulse`]s uploaded per encoded frame (`2 KiB` upload slice).
pub const MAX_WATER_IMPULSES: usize = 64;

/// Maximum clamped frame `dt` stepped by the shallow-water PDE (`50 ms`).
const MAX_WAVE_DT_S: f32 = 0.05;

/// Maximum substeps per encoded frame (`CFL <= 0.60 < 1 / sqrt(2)` at `H_max = 3.0 m`).
const MAX_WAVE_SUBSTEPS: u32 = 4;

/// Deep-water phase-speed depth cap in metres (`c_max = sqrt(g * 3.0) = 5.425 m/s`).
const WAVE_H_MAX_M: f32 = 3.0;

/// Target maximum 2D Courant number per substep (`< 1 / sqrt(2) = 0.7071`).
const WAVE_CFL_CAP: f32 = 0.60;

/// Snap step for the toroidal camera window in texels (`4 * 0.15 m = 0.60 m`) so sub-decimetre
/// camera sway issues zero scroll dispatches.
const ORIGIN_SNAP_TEXELS: i32 = 4;

/// Bytes occupied by the three `512 x 512` `Rg32Float` textures (`6.00 MiB`).
pub(crate) const WATER_WAVE_BYTES: u64 = 3 * (WATER_WAVE_RES as u64) * (WATER_WAVE_RES as u64) * 8;

/// One client-side surface disturbance injected into the toroidal shallow-water heightfield
/// (`Frame::push_wave_impulses`, ADR-0135).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WaveImpulse {
    /// World XY impact or bow-wake center in metres.
    pub pos_xy_m: [f32; 2],
    /// Local liquid surface elevation in metres.
    pub z_surf_m: f32,
    /// Disturbed footprint radius in metres.
    pub radius_m: f32,
    /// Signed displaced volume rate in `m^3/s` (`+` entry splash, `-` exit trough).
    pub dv_dt_m3_s: f32,
    /// Lateral wake velocity in `m/s`.
    pub vel_xy_m_s: [f32; 2],
    /// Explicit 16-byte struct alignment padding.
    pub _pad: f32,
}

/// GPU uniform block bound to `water_wave.wgsl` group 2 binding 3.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WaterWaveUniform {
    pub(crate) origins: [i32; 4],
    pub(crate) step_params: [f32; 4],
    pub(crate) counts: [u32; 4],
    pub(crate) dirty_boxes: [[i32; 4]; 16],
    pub(crate) impulses: [WaveImpulse; MAX_WATER_IMPULSES],
}

/// Lazily allocated `512 x 512` `Rg32Float` ping-pong heightfield and bathymetry cache (`6.00 MiB`).
pub(super) struct WaterWaveTargets {
    pub(super) ping_pong: [wgpu::Texture; 2],
    pub(super) bathy: wgpu::Texture,
}

impl WaterWaveTargets {
    fn new(device: &wgpu::Device) -> Self {
        let tex = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: WATER_WAVE_RES,
                    height: WATER_WAVE_RES,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        Self {
            ping_pong: [tex("water wave 0"), tex("water wave 1")],
            bathy: tex("water bathy"),
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        let _ = (&self.ping_pong, &self.bathy);
        WATER_WAVE_BYTES
    }
}

#[derive(Default)]
struct WaterWaveInner {
    targets: Option<Arc<WaterWaveTargets>>,
    initialized: bool,
    world_id: u64,
    chunk_xy_seq: u64,
    voxel_size_bits: u32,
    origin_tex: [i32; 2],
    cur: usize,
    queued: Vec<WaveImpulse>,
}

/// Prepared bind groups for one frame's `"water wave"` slot.
pub(super) struct WaterWavePlan {
    pub(super) targets: Arc<WaterWaveTargets>,
    pub(super) bathy_bind: Option<wgpu::BindGroup>,
    pub(super) step_binds: Vec<wgpu::BindGroup>,
    pub(super) active_tex_idx: usize,
    pub(super) origin_tex: [i32; 2],
}

/// Lazy shallow-water heightfield state owned by [`super::LiquidState`].
pub(super) struct WaterWaveState {
    placeholder: wgpu::Texture,
    uniform: wgpu::Buffer,
    inner: Mutex<WaterWaveInner>,
    last_dispatches: AtomicU32,
}

impl WaterWaveState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let placeholder = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water wave placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water wave uniform"),
            size: std::mem::size_of::<WaterWaveUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            placeholder,
            uniform,
            inner: Mutex::new(WaterWaveInner::default()),
            last_dispatches: AtomicU32::new(0),
        }
    }

    pub(super) fn push_impulses(&mut self, impulses: &[WaveImpulse]) {
        if impulses.is_empty() {
            return;
        }
        let inner = self
            .inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for &imp in impulses {
            if !imp.pos_xy_m[0].is_finite()
                || !imp.pos_xy_m[1].is_finite()
                || !imp.z_surf_m.is_finite()
                || !imp.radius_m.is_finite()
                || !imp.dv_dt_m3_s.is_finite()
                || !imp.vel_xy_m_s[0].is_finite()
                || !imp.vel_xy_m_s[1].is_finite()
            {
                continue;
            }
            if inner.queued.len() < MAX_WATER_IMPULSES {
                inner.queued.push(imp);
            } else {
                // Coalesce overflow into the nearest queued impulse within 1.0 m so big
                // multi-body splashes conserve displaced volume without exceeding 2 KiB.
                let mut best = None;
                let mut best_d2 = 1.0_f32;
                for (i, q) in inner.queued.iter().enumerate() {
                    let dx = q.pos_xy_m[0] - imp.pos_xy_m[0];
                    let dy = q.pos_xy_m[1] - imp.pos_xy_m[1];
                    let d2 = dx * dx + dy * dy;
                    if d2 <= best_d2 && (q.z_surf_m - imp.z_surf_m).abs() < 0.5 {
                        best_d2 = d2;
                        best = Some(i);
                    }
                }
                if let Some(i) = best {
                    inner.queued[i].dv_dt_m3_s += imp.dv_dt_m3_s;
                    inner.queued[i].radius_m = inner.queued[i].radius_m.max(imp.radius_m);
                }
            }
        }
    }

    #[cfg(feature = "test-support")]
    pub(super) fn reset_state(&mut self) {
        let inner = self
            .inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *inner = WaterWaveInner::default();
        self.last_dispatches
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn bytes(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .targets
            .as_ref()
            .map_or(0, |t| t.bytes())
    }

    pub(super) fn placeholder(&self) -> &wgpu::Texture {
        &self.placeholder
    }

    pub(super) fn bathy_texture(&self) -> Option<wgpu::Texture> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .targets
            .as_ref()
            .map(|t| t.bathy.clone())
    }

    pub(super) fn active_height_texture(&self) -> Option<wgpu::Texture> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .targets
            .as_ref()
            .map(|t| t.ping_pong[inner.cur].clone())
    }

    pub(super) fn last_dispatches(&self) -> u32 {
        self.last_dispatches
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(super) fn origin_tex(&self) -> [i32; 2] {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .origin_tex
    }

    /// Prepares the per-frame bathymetry refresh and CFL-clamped shallow-water PDE substeps on
    /// liquid worlds (`world.has_liquid() == true`), or records `0` dispatches and `+0 B` on dry
    /// worlds.
    #[allow(
        clippy::too_many_arguments,
        reason = "passes borrowed GPU device, queue, bind cache, layouts and step timing directly"
    )]
    pub(super) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        binds: &BindCache,
        bathy_layout: &wgpu::BindGroupLayout,
        step_layout: &wgpu::BindGroupLayout,
        world: &crate::GpuWorld,
        cam_origin_vox: [f32; 3],
        boxes: &[[[i32; 3]; 2]],
        dt_s: f32,
        liquid_params: &LiquidParams,
    ) -> Option<WaterWavePlan> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !world.has_liquid() {
            inner.targets = None;
            inner.initialized = false;
            inner.queued.clear();
            self.last_dispatches
                .store(0, std::sync::atomic::Ordering::Relaxed);
            return None;
        }
        let targets = Arc::clone(
            inner
                .targets
                .get_or_insert_with(|| Arc::new(WaterWaveTargets::new(device))),
        );
        let vox_m = world.voxel_size().max(1e-4);
        let cam_xy_m = [cam_origin_vox[0] * vox_m, cam_origin_vox[1] * vox_m];
        let snap_xy = cam_xy_m.map(|m| {
            let t = (m / WATER_WAVE_TEXEL_M).floor() as i32;
            t.div_euclid(ORIGIN_SNAP_TEXELS) * ORIGIN_SNAP_TEXELS
        });
        let half = (WATER_WAVE_RES as i32) / 2;
        let origin_now = [snap_xy[0] - half, snap_xy[1] - half];
        let world_id = world.id();
        let (chunk_xy_seq, uploaded_cols) = world.chunk_xy_uploads_since(inner.chunk_xy_seq);
        let vox_bits = vox_m.to_bits();

        let dx = origin_now[0].saturating_sub(inner.origin_tex[0]).abs();
        let dy = origin_now[1].saturating_sub(inner.origin_tex[1]).abs();
        let res_i = WATER_WAVE_RES as i32;
        let full_reset = !inner.initialized
            || inner.world_id != world_id
            || inner.voxel_size_bits != vox_bits
            || dx >= res_i
            || dy >= res_i;
        let scrolled = !full_reset && (dx > 0 || dy > 0);

        let (dirty_boxes, dirty_count, dirty_overflow) = if full_reset {
            ([[0i32; 4]; 16], 0, false)
        } else {
            collect_bathy_dirty_rects(origin_now, vox_m, boxes, uploaded_cols)
        };

        let bathy_mode = if full_reset {
            1u32
        } else if dirty_overflow {
            2u32
        } else if scrolled || dirty_count > 0 {
            3u32
        } else {
            0u32
        };

        let g = if liquid_params.gravity_m_s2.is_finite() {
            liquid_params.gravity_m_s2.max(0.0)
        } else {
            LiquidParams::DEFAULT_GRAVITY_M_S2
        };
        let dt_clamped = if dt_s.is_finite() {
            dt_s.clamp(0.0, MAX_WAVE_DT_S)
        } else {
            0.0
        };
        let c_max = (g * WAVE_H_MAX_M).sqrt().max(1e-3);
        let dt_cfl = (WAVE_CFL_CAP * WATER_WAVE_TEXEL_M / c_max).max(1e-4);
        let substeps = if dt_clamped <= 0.0 {
            1u32
        } else {
            ((dt_clamped / dt_cfl).ceil() as u32).clamp(1, MAX_WAVE_SUBSTEPS)
        };
        let dt_sub = if dt_clamped <= 0.0 {
            0.0
        } else {
            dt_clamped / (substeps as f32)
        };

        let mut impulses = [WaveImpulse::default(); MAX_WATER_IMPULSES];
        let imp_count = inner.queued.len().min(MAX_WATER_IMPULSES);
        impulses[..imp_count].copy_from_slice(&inner.queued[..imp_count]);
        inner.queued.clear();

        let prev_origin = if full_reset {
            origin_now
        } else {
            inner.origin_tex
        };
        let uni = WaterWaveUniform {
            origins: [origin_now[0], origin_now[1], prev_origin[0], prev_origin[1]],
            step_params: [dt_sub, g, 1.0, 0.0],
            counts: [bathy_mode, dirty_count as u32, imp_count as u32, 0],
            dirty_boxes,
            impulses,
        };
        let header_bytes = std::mem::offset_of!(WaterWaveUniform, impulses);
        let upload_bytes = header_bytes + imp_count * std::mem::size_of::<WaveImpulse>();
        queue.write_buffer(&self.uniform, 0, &bytemuck::bytes_of(&uni)[..upload_bytes]);

        let mut cur = inner.cur;
        let bathy_bind = (bathy_mode != 0).then(|| {
            let dst = cur ^ 1;
            let b = binds.io_at(
                device,
                bathy_layout,
                &[0, 1, 2, 3],
                &[
                    Res::Tex(&targets.bathy),
                    Res::Tex(&targets.ping_pong[cur]),
                    Res::Tex(&targets.ping_pong[dst]),
                    Res::Buf(&self.uniform),
                ],
            );
            cur = dst;
            b
        });

        let mut step_binds = Vec::with_capacity(substeps as usize);
        for _ in 0..substeps {
            let dst = cur ^ 1;
            step_binds.push(binds.io_at(
                device,
                step_layout,
                &[1, 2, 3, 5],
                &[
                    Res::Tex(&targets.ping_pong[cur]),
                    Res::Tex(&targets.ping_pong[dst]),
                    Res::Buf(&self.uniform),
                    Res::Tex(&targets.bathy),
                ],
            ));
            cur = dst;
        }

        inner.initialized = true;
        inner.world_id = world_id;
        inner.chunk_xy_seq = chunk_xy_seq;
        inner.voxel_size_bits = vox_bits;
        inner.origin_tex = origin_now;
        inner.cur = cur;

        let total_dispatches = u32::from(bathy_bind.is_some()) + substeps;
        self.last_dispatches
            .store(total_dispatches, std::sync::atomic::Ordering::Relaxed);

        Some(WaterWavePlan {
            targets,
            bathy_bind,
            step_binds,
            active_tex_idx: cur,
            origin_tex: origin_now,
        })
    }
}

fn collect_bathy_dirty_rects(
    origin_now: [i32; 2],
    vox_m: f32,
    boxes: &[[[i32; 3]; 2]],
    uploaded_cols: Option<Vec<[i32; 2]>>,
) -> ([[i32; 4]; 16], usize, bool) {
    let mut dirty_boxes = [[0i32; 4]; 16];
    let mut dirty_count = 0usize;
    let mut dirty_overflow = false;
    let res_i = WATER_WAVE_RES as i32;
    let ring_max = [origin_now[0] + res_i, origin_now[1] + res_i];
    let mut push_rect = |rect: [i32; 4]| {
        if rect[2] < origin_now[0]
            || rect[0] >= ring_max[0]
            || rect[3] < origin_now[1]
            || rect[1] >= ring_max[1]
        {
            return;
        }
        if dirty_boxes[..dirty_count].contains(&rect) {
            return;
        }
        if dirty_count == 16 {
            dirty_overflow = true;
        } else {
            dirty_boxes[dirty_count] = rect;
            dirty_count += 1;
        }
    };
    for &[bmin, bmax] in boxes {
        let min_x = (((bmin[0] as f32) * vox_m) / WATER_WAVE_TEXEL_M).floor() as i32 - 1;
        let min_y = (((bmin[1] as f32) * vox_m) / WATER_WAVE_TEXEL_M).floor() as i32 - 1;
        let max_x = ((((bmax[0] + 1) as f32) * vox_m) / WATER_WAVE_TEXEL_M).ceil() as i32 + 1;
        let max_y = ((((bmax[1] + 1) as f32) * vox_m) / WATER_WAVE_TEXEL_M).ceil() as i32 + 1;
        push_rect([min_x, min_y, max_x, max_y]);
    }
    match uploaded_cols {
        None => dirty_overflow = true,
        Some(cols) => {
            let chunk_m = (svet_world::CHUNK_EDGE as f32) * vox_m;
            for [cx, cy] in cols {
                let min_x = ((cx as f32) * chunk_m / WATER_WAVE_TEXEL_M).floor() as i32 - 1;
                let min_y = ((cy as f32) * chunk_m / WATER_WAVE_TEXEL_M).floor() as i32 - 1;
                let max_x = (((cx + 1) as f32) * chunk_m / WATER_WAVE_TEXEL_M).ceil() as i32 + 1;
                let max_y = (((cy + 1) as f32) * chunk_m / WATER_WAVE_TEXEL_M).ceil() as i32 + 1;
                push_rect([min_x, min_y, max_x, max_y]);
            }
        }
    }
    (dirty_boxes, dirty_count, dirty_overflow)
}
