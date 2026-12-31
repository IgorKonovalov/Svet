//! GPU resources and per-frame dispatch preparation for the toroidal sub-voxel vegetation ring,
//! directional gust wind and decaying entity push-bending texture (`ADR-0129`, `Plan 0127`).

use std::sync::{Mutex, OnceLock};

use svet_world::MaterialId;

use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;
use crate::settings::{FoliageDetail, Grass, Wind};

use super::push::{EntityPushField, EntityPushGpu};
use super::ring::{DEFAULT_RING_RADIUS_M, RingTracker, RingWork, TAPER_SPAN_M};
use super::{
    SUBVOXEL_DATA_BYTES, SUBVOXEL_DIR_BASE, SUBVOXEL_DIR_LEN, SUBVOXEL_FOLIAGE_RADIUS_M,
    SUBVOXEL_FREE_STACK_BASE, SUBVOXEL_FREE_STACK_LEN, SUBVOXEL_MAT_MASK_BASE,
    SUBVOXEL_MAT_MASK_WORDS, SUBVOXEL_MAX_BLADE_VOX, SUBVOXEL_MAX_SLOTS, SUBVOXEL_SLOT_WORDS,
    SUBVOXEL_VINE_RADIUS_M, SUBVOXEL_WORK_BYTES, SV_MODE_DAPPLE, SV_MODE_FRINGES, SV_MODE_GRASS,
    SV_MODE_VINES, SV_ROLE_GRASS, SV_ROLE_LEAF_BROAD, SV_ROLE_LEAF_NEEDLE, SV_ROLE_LEAF_WILLOW,
    SV_ROLE_VINE_HOST, SubvoxelStats, SubvoxelUniform,
};

/// Lazily allocated fixed-budget GPU buffers for active sub-voxel vegetation (`<= 26 MiB`,
/// `ADR-0013` / `ADR-0129`), created once on the first frame `grass == Grass::On` with host
/// materials registered.
struct SubvoxelPoolGpu {
    data: wgpu::Buffer,
    work_clear: wgpu::Buffer,
    work_fill: wgpu::Buffer,
    clear_uniform: wgpu::Buffer,
    fill_uniform: wgpu::Buffer,
}

/// Inputs to [`SubvoxelState::prepare`].
pub(crate) struct SubvoxelPrepareArgs<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) fill_layout: &'a wgpu::BindGroupLayout,
    pub(crate) world: &'a GpuWorld,
    pub(crate) eye_vox: [f32; 3],
    pub(crate) dt_s: f32,
    pub(crate) boxes: &'a [[[i32; 3]; 2]],
    pub(crate) edit_overflow: bool,
}

/// GPU dispatches recorded right before `"hit"` when the ring shifted, streamed or took edits.
pub(crate) struct SubvoxelDispatchPlan {
    pub(crate) clear_bind: Option<(wgpu::BindGroup, u32)>,
    pub(crate) near_fill: Option<(wgpu::BindGroup, [u32; 3])>,
    pub(crate) fill_bind: wgpu::BindGroup,
    pub(crate) fill_workgroups: [u32; 3],
    pub(crate) need_clamp: bool,
}

#[derive(Default)]
struct WindAndPushSim {
    time_s: f64,
    prev_time_s: f64,
    push: EntityPushField,
}

/// Sub-voxel vegetation state owned by [`crate::Frame`].
pub(crate) struct SubvoxelState {
    pub(crate) grass: Grass,
    pub(crate) foliage_detail: FoliageDetail,
    pub(crate) wind: Wind,
    pub(crate) ring_radius_m: f32,
    /// Last material slices passed to `set_grass_materials` / `set_foliage_materials`.
    grass_materials: Vec<MaterialId>,
    broad_materials: Vec<MaterialId>,
    needle_materials: Vec<MaterialId>,
    willow_materials: Vec<MaterialId>,
    vine_host_materials: Vec<MaterialId>,
    /// Representative foliage material for shading hanging vine strands (`broad[0]` or fallback).
    vine_render_mat: MaterialId,
    /// `4`-bit-per-material host role table packed into `2,048` `u32` words (`16,384` ids).
    mat_mask: Vec<u32>,
    mat_mask_dirty: std::sync::atomic::AtomicBool,
    has_grass_materials: bool,
    has_fringe_materials: bool,
    has_vine_materials: bool,
    /// Uniform read by `hit.wgsl` (`subvoxel_walk.wgsl`) and `fsr2/input.wgsl` every frame.
    pub(crate) hit_uniform: wgpu::Buffer,
    /// `16`-byte sentinel bound by `hit.wgsl` while inactive (`0 B` pool VRAM).
    placeholder: wgpu::Buffer,
    /// Fixed `<= 26 MiB` pool allocated once on the first active frame.
    pool: OnceLock<SubvoxelPoolGpu>,
    /// Camera-centered `64 KiB` decaying entity push texture (lazily allocated with the pool).
    push_gpu: EntityPushGpu,
    tracker: Mutex<RingTracker>,
    sim: Mutex<WindAndPushSim>,
}

impl SubvoxelState {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let hit_uniform = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("subvoxel hit uniform"),
                contents: bytemuck::bytes_of(&SubvoxelUniform::default()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let placeholder = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("subvoxel placeholder"),
                contents: bytemuck::cast_slice(&[0u32; 4]),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        Self {
            grass: Grass::default(),
            foliage_detail: FoliageDetail::default(),
            wind: Wind::default(),
            ring_radius_m: DEFAULT_RING_RADIUS_M,
            grass_materials: Vec::new(),
            broad_materials: Vec::new(),
            needle_materials: Vec::new(),
            willow_materials: Vec::new(),
            vine_host_materials: Vec::new(),
            vine_render_mat: 0,
            mat_mask: vec![0u32; SUBVOXEL_MAT_MASK_WORDS as usize],
            mat_mask_dirty: std::sync::atomic::AtomicBool::new(false),
            has_grass_materials: false,
            has_fringe_materials: false,
            has_vine_materials: false,
            hit_uniform,
            placeholder,
            pool: OnceLock::new(),
            push_gpu: EntityPushGpu::new(device),
            tracker: Mutex::new(RingTracker::default()),
            sim: Mutex::new(WindAndPushSim::default()),
        }
    }

    pub(crate) fn set_grass(&mut self, grass: Grass) {
        if self.grass != grass {
            self.grass = grass;
            self.tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .mark_dirty();
        }
    }

    pub(crate) fn set_foliage_detail(&mut self, foliage: FoliageDetail) {
        if self.foliage_detail != foliage {
            let need_rebuild = self.foliage_detail.vines_enabled() != foliage.vines_enabled()
                || self.foliage_detail.fringes_enabled() != foliage.fringes_enabled();
            self.foliage_detail = foliage;
            if need_rebuild {
                self.tracker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .mark_dirty();
            }
        }
    }

    pub(crate) fn set_wind(&mut self, wind: Wind) {
        self.wind = wind.clamped();
    }

    pub(crate) fn set_ring_radius_m(&mut self, radius_m: f32) {
        let r = if radius_m.is_finite() {
            radius_m.clamp(4.0, 44.0)
        } else {
            DEFAULT_RING_RADIUS_M
        };
        if (self.ring_radius_m - r).abs() > 1e-4 {
            self.ring_radius_m = r;
            self.tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .mark_dirty();
        }
    }

    pub(crate) fn set_grass_materials(&mut self, materials: &[MaterialId]) {
        if self.grass_materials.as_slice() == materials {
            return;
        }
        self.grass_materials.clear();
        self.grass_materials.extend_from_slice(materials);
        self.rebuild_mat_mask();
    }

    pub(crate) fn set_foliage_materials(
        &mut self,
        broad: &[MaterialId],
        needle: &[MaterialId],
        willow: &[MaterialId],
        vine_hosts: &[MaterialId],
    ) {
        if self.broad_materials.as_slice() == broad
            && self.needle_materials.as_slice() == needle
            && self.willow_materials.as_slice() == willow
            && self.vine_host_materials.as_slice() == vine_hosts
        {
            return;
        }
        self.broad_materials.clear();
        self.broad_materials.extend_from_slice(broad);
        self.needle_materials.clear();
        self.needle_materials.extend_from_slice(needle);
        self.willow_materials.clear();
        self.willow_materials.extend_from_slice(willow);
        self.vine_host_materials.clear();
        self.vine_host_materials.extend_from_slice(vine_hosts);
        self.rebuild_mat_mask();
    }

    fn rebuild_mat_mask(&mut self) {
        let max_id = (SUBVOXEL_MAT_MASK_WORDS * 8) as usize;
        let mut next = vec![0u32; SUBVOXEL_MAT_MASK_WORDS as usize];
        let mut set_role = |m: MaterialId, role: u32, clear_leaf: bool| -> bool {
            let id = usize::from(m);
            if id == 0 || id >= max_id {
                return false;
            }
            let word = id >> 3;
            let shift = (id & 7) * 4;
            if clear_leaf {
                next[word] &= !(0x6u32 << shift);
            }
            next[word] |= (role & 0xFu32) << shift;
            true
        };
        let mut any_grass = false;
        for &m in &self.grass_materials {
            any_grass |= set_role(m, SV_ROLE_GRASS, false);
        }
        let mut any_fringe = false;
        let mut any_vine = false;
        for &m in &self.broad_materials {
            any_fringe |= set_role(m, SV_ROLE_LEAF_BROAD, true);
        }
        for &m in &self.needle_materials {
            any_fringe |= set_role(m, SV_ROLE_LEAF_NEEDLE, true);
        }
        for &m in &self.willow_materials {
            let ok = set_role(m, SV_ROLE_LEAF_WILLOW, true);
            any_fringe |= ok;
            any_vine |= ok;
        }
        for &m in &self.vine_host_materials {
            any_vine |= set_role(m, SV_ROLE_VINE_HOST, false);
        }
        let next_vine_mat = self
            .broad_materials
            .iter()
            .chain(self.willow_materials.iter())
            .chain(self.needle_materials.iter())
            .chain(self.vine_host_materials.iter())
            .copied()
            .find(|&m| m != 0)
            .unwrap_or(0);
        if next != self.mat_mask || next_vine_mat != self.vine_render_mat {
            self.mat_mask = next;
            self.has_grass_materials = any_grass;
            self.has_fringe_materials = any_fringe;
            self.has_vine_materials = any_vine;
            self.vine_render_mat = next_vine_mat;
            self.mat_mask_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .mark_dirty();
        }
    }

    /// Active mode bitmask written to `SubvoxelUniform::origin_mode[3]`.
    fn mode_mask(&self) -> i32 {
        let mut bits = 0;
        if self.grass.enabled() && self.has_grass_materials {
            bits |= SV_MODE_GRASS;
        }
        if self.foliage_detail.fringes_enabled() && self.has_fringe_materials {
            bits |= SV_MODE_FRINGES;
        }
        if self.foliage_detail.vines_enabled() && self.has_vine_materials {
            bits |= SV_MODE_VINES;
        }
        if self.foliage_detail.shadow_dapple() && (bits & (SV_MODE_FRINGES | SV_MODE_VINES)) != 0 {
            bits |= SV_MODE_DAPPLE;
        }
        bits
    }

    /// Fill-pass bitmask (ignores `SV_MODE_DAPPLE` so toggling shadow dapple alone needs no
    /// pool rebuild).
    fn fill_mode_mask(&self) -> i32 {
        self.mode_mask() & (SV_MODE_GRASS | SV_MODE_FRINGES | SV_MODE_VINES)
    }

    fn ensure_pool(&self, device: &wgpu::Device) -> &SubvoxelPoolGpu {
        self.pool.get_or_init(|| {
            let data = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("subvoxel data"),
                size: SUBVOXEL_DATA_BYTES,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let work_clear = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("subvoxel clear list"),
                size: SUBVOXEL_WORK_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let work_fill = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("subvoxel fill list"),
                size: SUBVOXEL_WORK_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mk_uni = |label| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: size_of::<SubvoxelUniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            self.mat_mask_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = self.push_gpu.ensure_texture(device);
            SubvoxelPoolGpu {
                data,
                work_clear,
                work_fill,
                clear_uniform: mk_uni("subvoxel clear uniform"),
                fill_uniform: mk_uni("subvoxel fill uniform"),
            }
        })
    }

    /// Storage buffer bound by `hit.wgsl`: the `25.66 MiB` pool when active, else `16 B` sentinel.
    pub(crate) fn hit_data_buffer(&self) -> &wgpu::Buffer {
        if self.fill_mode_mask() != 0
            && let Some(p) = self.pool.get()
        {
            return &p.data;
        }
        &self.placeholder
    }

    /// `128 x 128` `Rg16Float` entity push texture (`64 KiB`) when active, else `1x1` placeholder.
    pub(crate) fn hit_push_texture(&self) -> &wgpu::Texture {
        self.push_gpu.active_texture()
    }

    /// Fixed up-front VRAM bytes reserved for sub-voxel buffers + push texture (`<= 26 MiB`).
    pub(crate) fn reserved_bytes(&self) -> u64 {
        if self.pool.get().is_some() {
            SUBVOXEL_DATA_BYTES + 2 * SUBVOXEL_WORK_BYTES + self.push_gpu.reserved_bytes()
        } else {
            0
        }
    }

    /// Reads back the `16`-byte allocator header (`alloc_cursor`, `free_top`, `live_slots`,
    /// `overflow_count`) for instrumentation and readings.
    pub(crate) fn read_stats(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> SubvoxelStats {
        let reserved_bytes = self.reserved_bytes();
        let Some(pool) = self.pool.get() else {
            return SubvoxelStats {
                reserved_bytes,
                max_slots: SUBVOXEL_MAX_SLOTS,
                ..SubvoxelStats::default()
            };
        };
        let stage = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("subvoxel stats readback"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("subvoxel stats copy"),
        });
        enc.copy_buffer_to_buffer(&pool.data, 0, &stage, 0, 16);
        queue.submit(Some(enc.finish()));
        let slice = stage.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let mut header = [0u32; 4];
        if rx.recv().ok().and_then(Result::ok).is_some()
            && let Ok(view) = slice.get_mapped_range()
        {
            header.copy_from_slice(bytemuck::cast_slice(&view));
            drop(view);
            stage.unmap();
        }
        let live_slots = header[2];
        SubvoxelStats {
            reserved_bytes,
            live_slots,
            max_slots: SUBVOXEL_MAX_SLOTS,
            live_bytes: u64::from(live_slots) * u64::from(SUBVOXEL_SLOT_WORDS) * 4,
            alloc_cursor: header[0],
            free_top: header[1] as i32,
            overflow_count: header[3],
        }
    }

    /// Reads back the allocator header, `free_stack` (`SUBVOXEL_FREE_STACK_LEN` words) and
    /// toroidal `dir` (`SUBVOXEL_DIR_LEN` words) in one GPU copy for white-box pool audits.
    pub(crate) fn read_pool_audit(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> (SubvoxelStats, Vec<u32>, Vec<u32>) {
        let reserved_bytes = self.reserved_bytes();
        let Some(pool) = self.pool.get() else {
            return (
                SubvoxelStats {
                    reserved_bytes,
                    max_slots: SUBVOXEL_MAX_SLOTS,
                    ..SubvoxelStats::default()
                },
                Vec::new(),
                Vec::new(),
            );
        };
        let word_count = (SUBVOXEL_DIR_BASE + SUBVOXEL_DIR_LEN) as usize;
        let bytes =
            crate::readback::read_buffer(device, queue, &pool.data, 0, (word_count * 4) as u64);
        let words: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
        let live_slots = words[2];
        let stats = SubvoxelStats {
            reserved_bytes,
            live_slots,
            max_slots: SUBVOXEL_MAX_SLOTS,
            live_bytes: u64::from(live_slots) * u64::from(SUBVOXEL_SLOT_WORDS) * 4,
            alloc_cursor: words[0],
            free_top: words[1] as i32,
            overflow_count: words[3],
        };
        let fs_start = SUBVOXEL_FREE_STACK_BASE as usize;
        let fs_end = fs_start + SUBVOXEL_FREE_STACK_LEN as usize;
        let dir_start = SUBVOXEL_DIR_BASE as usize;
        let dir_end = dir_start + SUBVOXEL_DIR_LEN as usize;
        (
            stats,
            words[fs_start..fs_end].to_vec(),
            words[dir_start..dir_end].to_vec(),
        )
    }

    /// Seeds `sv_buf.free_top` in the pool header and returns the group-2 bind group for a
    /// standalone `subvoxel_clamp` test dispatch (`Plan 0218 Phase 1`).
    pub(crate) fn seed_free_top_for_clamp(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        binds: &BindCache,
        fill_layout: &wgpu::BindGroupLayout,
        seed_free_top: i32,
    ) -> wgpu::BindGroup {
        let pool = self.ensure_pool(device);
        queue.write_buffer(&pool.data, 4, &seed_free_top.to_le_bytes());
        binds.io(
            device,
            fill_layout,
            &[
                Res::Buf(&pool.clear_uniform),
                Res::Buf(&pool.data),
                Res::Buf(&pool.work_clear),
            ],
        )
    }

    /// Updates uniforms, steps wind time and the entity push texture, clears the directory on
    /// full rebuilds, and builds the GPU dispatch plan for the active frame.
    pub(crate) fn prepare(
        &self,
        args: SubvoxelPrepareArgs<'_>,
        entity_boxes: impl IntoIterator<Item = [[f32; 3]; 2]>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<SubvoxelDispatchPlan> {
        let SubvoxelPrepareArgs {
            device,
            queue,
            binds: _,
            fill_layout: _,
            world,
            eye_vox,
            dt_s,
            boxes,
            edit_overflow,
        } = args;
        let mode_mask = self.mode_mask();
        let fill_mask = self.fill_mode_mask();
        if fill_mask == 0 {
            queue.write_buffer(
                &self.hit_uniform,
                0,
                bytemuck::bytes_of(&SubvoxelUniform::default()),
            );
            return None;
        }

        let pool = self.ensure_pool(device);
        if self
            .mat_mask_dirty
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            queue.write_buffer(
                &pool.data,
                u64::from(SUBVOXEL_MAT_MASK_BASE) * 4,
                bytemuck::cast_slice(&self.mat_mask),
            );
        }

        let voxel_size = world.voxel_size();
        let radius_m = self.ring_radius_m;

        // Advance wind phase clock and entity push field.
        let (time_s, prev_time_s, push_origin, push_active) = {
            let mut sim = self
                .sim
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let dt = if dt_s.is_finite() {
                dt_s.clamp(0.0, 0.25)
            } else {
                0.0
            };
            sim.prev_time_s = sim.time_s;
            sim.time_s += f64::from(dt);
            sim.push.step(eye_vox, voxel_size, dt, entity_boxes);
            let mut push_origin = sim.push.uniform_origin(voxel_size);
            push_origin[3] = SUBVOXEL_VINE_RADIUS_M.min(radius_m);
            let push_active = sim.push.is_active();
            if let Some(bytes) = sim.push.take_upload_bytes() {
                self.push_gpu.upload(device, queue, bytes);
            }
            (
                sim.time_s as f32,
                sim.prev_time_s as f32,
                push_origin,
                push_active,
            )
        };

        let (work, origin, cam_brick, r_bricks) = {
            let mut tr = self
                .tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let work = tr.step(
                super::ring::RingStep {
                    eye_vox,
                    mode_mask: fill_mask,
                    radius_m,
                    voxel_size,
                    world_id: world.id(),
                    boxes,
                    edit_overflow,
                },
                |c| world.is_mirrored(c) && !world.is_lod(c),
            );
            (work, tr.origin, tr.cam_brick, tr.r_bricks)
        };

        let w = self.wind.clamped();
        let [wdx, wdy] = w.dir_xy();
        let wind_k = std::f32::consts::TAU / w.gust_scale_m.max(1.0);
        let base_uni = SubvoxelUniform {
            origin_mode: [origin[0], origin[1], origin[2], mode_mask],
            cam_radius: [eye_vox[0], eye_vox[1], eye_vox[2], radius_m],
            taper: [
                (radius_m - TAPER_SPAN_M).max(0.0),
                1.0 / TAPER_SPAN_M,
                SUBVOXEL_MAX_BLADE_VOX as f32,
                SUBVOXEL_FOLIAGE_RADIUS_M.min(radius_m),
            ],
            pool_info: [SUBVOXEL_SLOT_WORDS, SUBVOXEL_MAX_SLOTS, 4, 0],
            box_min: [0, 0, 0, r_bricks],
            cam_brick: [
                cam_brick[0],
                cam_brick[1],
                cam_brick[2],
                i32::from(self.vine_render_mat),
            ],
            wind_params: [wdx, wdy, w.strength, wind_k],
            wind_time: [
                w.gust_speed,
                time_s,
                prev_time_s,
                if push_active { 1.0 } else { 0.0 },
            ],
            push_origin,
        };
        queue.write_buffer(&self.hit_uniform, 0, bytemuck::bytes_of(&base_uni));
        self.build_dispatch_plan(&args, pool, encoder, work, base_uni)
    }

    fn build_dispatch_plan(
        &self,
        args: &SubvoxelPrepareArgs<'_>,
        pool: &SubvoxelPoolGpu,
        encoder: &mut wgpu::CommandEncoder,
        work: RingWork,
        mut base_uni: SubvoxelUniform,
    ) -> Option<SubvoxelDispatchPlan> {
        let (device, queue, binds, fill_layout) =
            (args.device, args.queue, args.binds, args.fill_layout);
        let r_bricks = base_uni.box_min[3];
        let mode_mask = self.mode_mask();
        match work {
            RingWork::Idle => None,
            RingWork::FullRebuild {
                origin,
                box_min,
                box_size,
            } => {
                encoder.clear_buffer(&pool.data, 0, Some(16 * 4));
                encoder.clear_buffer(
                    &pool.data,
                    u64::from(SUBVOXEL_DIR_BASE) * 4,
                    Some(u64::from(SUBVOXEL_DIR_LEN) * 4),
                );
                base_uni.origin_mode = [origin[0], origin[1], origin[2], mode_mask];
                base_uni.pool_info[3] = 0;
                // Wave 1 (near core <= max(R_foliage, R_vine)) runs before the full outer box
                // when foliage is enabled, guaranteeing near canopy, vines and foreground grass
                // allocate pool slots ahead of the outermost tapering grass ring (Plan 0174).
                let near_fill = if (mode_mask & (SV_MODE_FRINGES | SV_MODE_VINES)) != 0 {
                    let r_inner_m = SUBVOXEL_FOLIAGE_RADIUS_M.max(SUBVOXEL_VINE_RADIUS_M);
                    let r_in = ((r_inner_m / (8.0 * args.world.voxel_size().max(1e-4))).ceil()
                        as i32)
                        .clamp(1, r_bricks);
                    let cam_b = [
                        base_uni.cam_brick[0],
                        base_uni.cam_brick[1],
                        base_uni.cam_brick[2],
                    ];
                    let n_min = [
                        (cam_b[0] - r_in).max(box_min[0]),
                        (cam_b[1] - r_in).max(box_min[1]),
                        (cam_b[2] - r_in).max(box_min[2]),
                    ];
                    let n_max = [
                        (cam_b[0] + r_in + 1).min(box_min[0] + box_size[0] as i32),
                        (cam_b[1] + r_in + 1).min(box_min[1] + box_size[1] as i32),
                        (cam_b[2] + r_in + 1).min(box_min[2] + box_size[2] as i32),
                    ];
                    let n_size = [
                        (n_max[0] - n_min[0]).max(0) as u32,
                        (n_max[1] - n_min[1]).max(0) as u32,
                        (n_max[2] - n_min[2]).max(0) as u32,
                    ];
                    if n_size[0] > 0
                        && n_size[1] > 0
                        && n_size[2] > 0
                        && (n_min != box_min || n_size != box_size)
                    {
                        let mut n_uni = base_uni;
                        n_uni.box_min = [n_min[0], n_min[1], n_min[2], r_bricks];
                        queue.write_buffer(&pool.clear_uniform, 0, bytemuck::bytes_of(&n_uni));
                        let bind = binds.io(
                            device,
                            fill_layout,
                            &[
                                Res::Buf(&pool.clear_uniform),
                                Res::Buf(&pool.data),
                                Res::Buf(&pool.work_fill),
                            ],
                        );
                        Some((bind, n_size))
                    } else {
                        None
                    }
                } else {
                    None
                };
                base_uni.box_min = [box_min[0], box_min[1], box_min[2], r_bricks];
                queue.write_buffer(&pool.fill_uniform, 0, bytemuck::bytes_of(&base_uni));
                let fill_bind = binds.io(
                    device,
                    fill_layout,
                    &[
                        Res::Buf(&pool.fill_uniform),
                        Res::Buf(&pool.data),
                        Res::Buf(&pool.work_fill),
                    ],
                );
                Some(SubvoxelDispatchPlan {
                    clear_bind: None,
                    near_fill,
                    fill_bind,
                    fill_workgroups: box_size,
                    need_clamp: false,
                })
            }
            RingWork::Incremental {
                origin,
                clear_bricks,
                fill_bricks,
            } => {
                base_uni.origin_mode = [origin[0], origin[1], origin[2], mode_mask];
                let clear_bind = if !clear_bricks.is_empty() {
                    let count = clear_bricks.len() as u32;
                    let mut c_uni = base_uni;
                    c_uni.pool_info[3] = count;
                    queue.write_buffer(&pool.clear_uniform, 0, bytemuck::bytes_of(&c_uni));
                    queue.write_buffer(&pool.work_clear, 0, bytemuck::cast_slice(&clear_bricks));
                    let bind = binds.io(
                        device,
                        fill_layout,
                        &[
                            Res::Buf(&pool.clear_uniform),
                            Res::Buf(&pool.data),
                            Res::Buf(&pool.work_clear),
                        ],
                    );
                    Some((bind, count.div_ceil(64)))
                } else {
                    None
                };

                let fill_count = fill_bricks.len() as u32;
                let mut f_uni = base_uni;
                f_uni.pool_info[3] = fill_count;
                queue.write_buffer(&pool.fill_uniform, 0, bytemuck::bytes_of(&f_uni));
                if fill_count > 0 {
                    queue.write_buffer(&pool.work_fill, 0, bytemuck::cast_slice(&fill_bricks));
                }
                let fill_bind = binds.io(
                    device,
                    fill_layout,
                    &[
                        Res::Buf(&pool.fill_uniform),
                        Res::Buf(&pool.data),
                        Res::Buf(&pool.work_fill),
                    ],
                );
                Some(SubvoxelDispatchPlan {
                    need_clamp: clear_bind.is_some(),
                    clear_bind,
                    near_fill: None,
                    fill_bind,
                    fill_workgroups: [fill_count, 1, 1],
                })
            }
        }
    }
}
