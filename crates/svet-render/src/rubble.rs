//! Tier 3 GPU micro-rubble simulation and instanced rendering (`ADR-0138`, `Plan 0196`).
//!
//! Holds the lazy profile-sized GPU chip ring (`65,536` chips = `4.00 MiB` on `Floor`/`Rich`,
//! `16,384` = `1.00 MiB` on `Portable`, `+0 B` idle until the first non-empty
//! [`crate::Frame::push_rubble`]), stepped in compute by `rubble_step.wgsl` against `mirror.wgsl`
//! 64-byte brick occupancy bitmasks with floor sleeping (`CHIP_SLEEPING`) and dirty-edit AABB
//! wake-up.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;

/// WGSL source of the `"rubble step"` compute pass (`ADR-0138`).
pub(crate) const RUBBLE_STEP_WGSL: &str = include_str!("shaders/rubble_step.wgsl");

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

/// Prepared dispatch for one frame's `"rubble step"` compute pass.
pub(crate) struct RubbleStepPlan {
    pub(crate) bind: wgpu::BindGroup,
    pub(crate) workgroups: u32,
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

struct RubbleGpu {
    chips: wgpu::Buffer,
    step_uniform: wgpu::Buffer,
    capacity: u32,
}

struct RubbleInner {
    pending: Vec<GpuRubbleSpawn>,
    gpu: Option<RubbleGpu>,
    capacity: u32,
    cursor: u32,
    populated: u32,
}

/// Lazy GPU micro-rubble ring state owned by [`crate::Frame`].
///
/// Allocates `0 B` and records `0` dispatches until the first non-empty
/// [`crate::Frame::push_rubble`] call.
pub(crate) struct RubbleState {
    inner: Mutex<RubbleInner>,
    last_step_dispatches: AtomicU32,
}

impl RubbleState {
    pub(crate) fn new() -> Self {
        Self {
            inner: Mutex::new(RubbleInner {
                pending: Vec::new(),
                gpu: None,
                capacity: RUBBLE_CAPACITY_FULL,
                cursor: 0,
                populated: 0,
            }),
            last_step_dispatches: AtomicU32::new(0),
        }
    }

    /// Queues micro-rubble spawns to be ingested on the next encoded frame.
    pub(crate) fn push(&mut self, spawns: &[GpuRubbleSpawn]) {
        if spawns.is_empty() {
            return;
        }
        let inner = self
            .inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.pending.extend_from_slice(spawns);
    }

    /// Updates the profile-derived chip ring capacity; drops any existing ring whose capacity
    /// differs so the next spawn allocates at the new profile's budget.
    pub(crate) fn sync_capacity(&mut self, capacity: u32) {
        let inner = self
            .inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.capacity == capacity {
            return;
        }
        inner.capacity = capacity;
        if inner.gpu.as_ref().is_some_and(|g| g.capacity != capacity) {
            inner.gpu = None;
            inner.cursor = 0;
            inner.populated = 0;
        }
    }

    /// Drops the lazy GPU ring and clears pending spawns (`Frame::restart_as_new`).
    #[cfg(feature = "test-support")]
    pub(crate) fn reset(&mut self) {
        let inner = self
            .inner
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.pending.clear();
        inner.gpu = None;
        inner.cursor = 0;
        inner.populated = 0;
        self.last_step_dispatches.store(0, Ordering::Relaxed);
    }

    /// Bytes occupied by allocated micro-rubble GPU buffers (`0` while idle).
    pub(crate) fn bytes(&self) -> u64 {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .gpu
            .as_ref()
            .map_or(0, |g| g.chips.size() + g.step_uniform.size())
    }

    /// Active ring capacity (slots) derived from the frame's profile.
    pub(crate) fn capacity(&self) -> u32 {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .capacity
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
        if inner.pending.is_empty() && inner.populated == 0 {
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
            inner.gpu = Some(RubbleGpu {
                chips,
                step_uniform,
                capacity,
            });
        }

        if !inner.pending.is_empty() {
            let drained = std::mem::take(&mut inner.pending);
            let selected = cap_spawns_proportionally(drained, RUBBLE_MAX_SPAWNS_PER_FRAME);
            let start = inner.cursor;
            let mut staged = Vec::with_capacity(selected.len());
            for (i, s) in selected.iter().enumerate() {
                let slot = (start + i as u32) % capacity;
                let mat_id = (s.material_id & 0xFFFF) as u16;
                let (restitution, friction) = world.material_physics(mat_id);
                staged.push(build_chip(*s, slot, restitution, friction));
            }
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
fn build_chip(s: GpuRubbleSpawn, slot: u32, restitution: u8, friction: u8) -> RubbleChip {
    let mat_id = s.material_id & 0xFFFF;
    let seed = s.material_id >> 16;
    let h0 = hash_u32(seed ^ mat_id.wrapping_mul(0x9E37_79B9) ^ slot.wrapping_mul(0x85EB_CA6B));
    let h1 = hash_u32(h0 ^ 0xA24B_AED4);
    let h2 = hash_u32(h1 ^ 0x9FB2_1C65);
    let h3 = hash_u32(h2 ^ 0x27D4_EB2D);

    // Uniform-ish random initial orientation from seed/slot.
    let u1 = hash_unit(h0);
    let u2 = hash_unit(h1) * std::f32::consts::TAU;
    let u3 = hash_unit(h2) * std::f32::consts::TAU;
    let r1 = (1.0 - u1).max(0.0).sqrt();
    let r2 = u1.max(0.0).sqrt();
    let rot_q = [r1 * u2.sin(), r1 * u2.cos(), r2 * u3.sin(), r2 * u3.cos()];

    // Deterministic angular velocity scaled mildly by launch speed.
    let speed = (s.vel_voxels_s[0] * s.vel_voxels_s[0]
        + s.vel_voxels_s[1] * s.vel_voxels_s[1]
        + s.vel_voxels_s[2] * s.vel_voxels_s[2])
        .sqrt();
    let spin_amp = (speed * 0.25).clamp(1.5, 9.0);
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
    RubbleChip {
        pos: s.pos_voxels,
        half,
        vel: s.vel_voxels_s,
        flags,
        rot_q,
        ang_vel,
        mat_and_age: mat_id,
    }
}

/// Caps `spawns` to `cap` entries while preserving proportional representation across materials.
fn cap_spawns_proportionally(spawns: Vec<GpuRubbleSpawn>, cap: usize) -> Vec<GpuRubbleSpawn> {
    if spawns.len() <= cap {
        return spawns;
    }
    if cap == 0 {
        return Vec::new();
    }
    let total = spawns.len();
    let mut out = Vec::with_capacity(cap);
    for i in 0..cap {
        let idx = (i * total) / cap;
        out.push(spawns[idx]);
    }
    out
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
        );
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
}
