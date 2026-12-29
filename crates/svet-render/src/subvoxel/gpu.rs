//! GPU resources and per-frame dispatch preparation for the toroidal sub-voxel vegetation ring
//! (`ADR-0129`, `Plan 0127 Phase 1`).

use std::sync::{Mutex, OnceLock};

use svet_world::MaterialId;

use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;
use crate::settings::Grass;

use super::ring::{DEFAULT_RING_RADIUS_M, RingTracker, RingWork, TAPER_SPAN_M};
use super::{
    SUBVOXEL_DATA_BYTES, SUBVOXEL_DIR_BASE, SUBVOXEL_DIR_LEN, SUBVOXEL_MAT_MASK_BASE,
    SUBVOXEL_MAT_MASK_WORDS, SUBVOXEL_MAX_BLADE_VOX, SUBVOXEL_MAX_SLOTS_2X, SUBVOXEL_MAX_SLOTS_4X,
    SUBVOXEL_SLOT_WORDS_2X, SUBVOXEL_SLOT_WORDS_4X, SUBVOXEL_WORK_BYTES, SubvoxelStats,
    SubvoxelUniform,
};

/// Lazily allocated fixed-budget GPU buffers for active sub-voxel vegetation (`<= 26 MiB`,
/// `ADR-0013` / `ADR-0129`), created once on the first frame `grass != Grass::Off`.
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
    pub(crate) boxes: &'a [[[i32; 3]; 2]],
    pub(crate) edit_overflow: bool,
}

/// GPU dispatches recorded right before `"hit"` when the ring shifted, streamed or took edits.
pub(crate) struct SubvoxelDispatchPlan {
    pub(crate) clear_bind: Option<(wgpu::BindGroup, u32)>,
    pub(crate) fill_bind: wgpu::BindGroup,
    pub(crate) fill_workgroups: [u32; 3],
    pub(crate) need_clamp: bool,
}

/// Sub-voxel vegetation state owned by [`crate::Frame`].
pub(crate) struct SubvoxelState {
    pub(crate) grass: Grass,
    pub(crate) ring_radius_m: f32,
    /// `65,536`-bit host-material mask packed into `2,048` `u32` words.
    mat_mask: Vec<u32>,
    mat_mask_dirty: std::sync::atomic::AtomicBool,
    has_grass_materials: bool,
    /// Uniform read by `hit.wgsl` (`subvoxel_walk.wgsl`) every frame.
    pub(crate) hit_uniform: wgpu::Buffer,
    /// `16`-byte sentinel bound by `hit.wgsl` while `grass == Grass::Off` (`0 B` pool VRAM).
    placeholder: wgpu::Buffer,
    /// Fixed `<= 26 MiB` pool allocated once on the first active frame.
    pool: OnceLock<SubvoxelPoolGpu>,
    tracker: Mutex<RingTracker>,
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
            grass: Grass::Off,
            ring_radius_m: DEFAULT_RING_RADIUS_M,
            mat_mask: vec![0u32; SUBVOXEL_MAT_MASK_WORDS as usize],
            mat_mask_dirty: std::sync::atomic::AtomicBool::new(false),
            has_grass_materials: false,
            hit_uniform,
            placeholder,
            pool: OnceLock::new(),
            tracker: Mutex::new(RingTracker::default()),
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

    pub(crate) fn set_ring_radius_m(&mut self, radius_m: f32) {
        let r = if radius_m.is_finite() {
            radius_m.clamp(4.0, 24.0)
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
        let mut next = vec![0u32; SUBVOXEL_MAT_MASK_WORDS as usize];
        let mut any = false;
        for &m in materials {
            if m != 0 {
                let idx = usize::from(m >> 5);
                next[idx] |= 1u32 << (m & 31);
                any = true;
            }
        }
        if next != self.mat_mask {
            self.mat_mask = next;
            self.has_grass_materials = any;
            self.mat_mask_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .mark_dirty();
        }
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
            SubvoxelPoolGpu {
                data,
                work_clear,
                work_fill,
                clear_uniform: mk_uni("subvoxel clear uniform"),
                fill_uniform: mk_uni("subvoxel fill uniform"),
            }
        })
    }

    /// Storage buffer bound by `hit.wgsl`: the `25.11 MiB` pool when active, else `16 B` sentinel.
    pub(crate) fn hit_data_buffer(&self) -> &wgpu::Buffer {
        if self.grass != Grass::Off
            && self.has_grass_materials
            && let Some(p) = self.pool.get()
        {
            return &p.data;
        }
        &self.placeholder
    }

    /// Fixed up-front VRAM bytes reserved for sub-voxel buffers (`0` while never activated).
    pub(crate) fn reserved_bytes(&self) -> u64 {
        if self.pool.get().is_some() {
            // `data` (`25.11 MiB`) + two `64 KiB` work lists (`128 KiB`).
            SUBVOXEL_DATA_BYTES + 2 * SUBVOXEL_WORK_BYTES
        } else {
            0
        }
    }

    /// Reads back the `16`-byte allocator header (`alloc_cursor`, `free_top`, `live_slots`,
    /// `overflow_count`) for instrumentation and Phase 1 readings.
    pub(crate) fn read_stats(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> SubvoxelStats {
        let (slot_words, max_slots) = slot_layout(self.grass);
        let reserved_bytes = self.reserved_bytes();
        let Some(pool) = self.pool.get() else {
            return SubvoxelStats {
                reserved_bytes,
                max_slots,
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
            max_slots,
            live_bytes: u64::from(live_slots) * u64::from(slot_words) * 4,
            alloc_cursor: header[0],
            overflow_count: header[3],
        }
    }

    /// Updates uniforms, clears the directory on full rebuilds, and builds the GPU dispatch plan
    /// for the active frame (returns `None` when disabled or idle).
    pub(crate) fn prepare(
        &self,
        args: SubvoxelPrepareArgs<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<SubvoxelDispatchPlan> {
        let SubvoxelPrepareArgs {
            device,
            queue,
            binds,
            fill_layout,
            world,
            eye_vox,
            boxes,
            edit_overflow,
        } = args;
        let active = self.grass != Grass::Off && self.has_grass_materials;
        if !active {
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
        let (slot_words, max_slots) = slot_layout(self.grass);
        let sub_per_voxel = self.grass.subdivisions();

        let (work, origin, cam_brick, r_bricks) = {
            let mut tr = self
                .tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let work = tr.step(
                super::ring::RingStep {
                    eye_vox,
                    mode: self.grass,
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

        let mut base_uni = SubvoxelUniform {
            origin_mode: [origin[0], origin[1], origin[2], self.grass.mode_code()],
            cam_radius: [eye_vox[0], eye_vox[1], eye_vox[2], radius_m],
            taper: [
                (radius_m - TAPER_SPAN_M).max(0.0),
                1.0 / TAPER_SPAN_M,
                SUBVOXEL_MAX_BLADE_VOX as f32,
                0.0,
            ],
            pool_info: [slot_words, max_slots, sub_per_voxel, 0],
            box_min: [0, 0, 0, r_bricks],
            cam_brick: [cam_brick[0], cam_brick[1], cam_brick[2], 0],
        };
        queue.write_buffer(&self.hit_uniform, 0, bytemuck::bytes_of(&base_uni));

        match work {
            RingWork::Idle => None,
            RingWork::FullRebuild {
                origin,
                box_min,
                box_size,
            } => {
                // Zero the 16-word allocator header (`0..64 B`) and the 1 MiB directory cleanly,
                // leaving `mat_mask` untouched.
                encoder.clear_buffer(&pool.data, 0, Some(16 * 4));
                encoder.clear_buffer(
                    &pool.data,
                    u64::from(SUBVOXEL_DIR_BASE) * 4,
                    Some(u64::from(SUBVOXEL_DIR_LEN) * 4),
                );
                base_uni.origin_mode = [origin[0], origin[1], origin[2], self.grass.mode_code()];
                base_uni.box_min = [box_min[0], box_min[1], box_min[2], r_bricks];
                base_uni.pool_info[3] = 0; // 0 => 3D full-box rebuild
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
                base_uni.origin_mode = [origin[0], origin[1], origin[2], self.grass.mode_code()];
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
                    fill_bind,
                    fill_workgroups: [fill_count, 1, 1],
                })
            }
        }
    }
}

#[inline]
const fn slot_layout(grass: Grass) -> (u32, u32) {
    match grass {
        Grass::Cm2_5 => (SUBVOXEL_SLOT_WORDS_4X, SUBVOXEL_MAX_SLOTS_4X),
        Grass::Off | Grass::Cm5 => (SUBVOXEL_SLOT_WORDS_2X, SUBVOXEL_MAX_SLOTS_2X),
    }
}
