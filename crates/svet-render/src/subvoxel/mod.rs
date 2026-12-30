//! Cosmetic near-camera toroidal sub-voxel vegetation ring (`ADR-0129`, `Plan 0127`).
//!
//! A fixed-reservation GPU buffer (`<= 26 MiB`, `ADR-0013`) holds a flattened `128 x 128 x 32`
//! brick (`102.4 m x 102.4 m x 25.6 m`) toroidal directory (`2 MiB`), a `65,536`-bit host-material
//! mask (`8 KiB`), a slot free-stack (`24 KiB`) and a `23.625 MiB` `2.5 cm` (`4x`) sub-brick pool
//! (`5,630` `4,400 B` slots storing a `4^3` macro-occupancy mask, per-column anchor heights,
//! `32^3` 1-bit occupancy and `32^2` 2-bit column tags). Completely invisible to `svet-world`,
//! `svet-sim`, `svet-audio` and `svet-net`.

#[cfg(test)]
mod foliage_ref;
mod gpu;
pub(crate) mod push;
pub(crate) mod ring;

pub(crate) use self::gpu::{SubvoxelDispatchPlan, SubvoxelPrepareArgs, SubvoxelState};

/// Horizontal edge of the camera-centered toroidal brick directory (`128` bricks = `102.4 m`).
pub(crate) const SUBVOXEL_DIR_XY: u32 = 128;
/// Vertical edge of the camera-centered toroidal brick directory (`32` bricks = `25.6 m`).
pub(crate) const SUBVOXEL_DIR_Z: u32 = 32;
/// Total `u32` words in the `128 x 128 x 32` toroidal directory (`524,288` words = `2 MiB`).
pub(crate) const SUBVOXEL_DIR_LEN: u32 = SUBVOXEL_DIR_XY * SUBVOXEL_DIR_XY * SUBVOXEL_DIR_Z;
/// Non-allocating directory sentinel marking a brick evaluated as empty (`0` pool slots used).
pub(crate) const SUBVOXEL_DIR_EMPTY: u32 = 0xFFFF_FFFF;
/// Non-allocating directory sentinel marking a mid-range `(R_foliage, R]` canopy brick that
/// takes `10 cm` crown wind shear with `0` sub-brick pool slots (`Plan 0174 Phase 2`).
#[allow(dead_code, reason = "used by WGSL mid-range crown sentinel and tests")]
pub(crate) const SUBVOXEL_DIR_CROWN_MID: u32 = 0xFFFF_FFFE;
/// Word offset of the `4`-bit-per-material host role table (`2,048` words = `8 KiB`, covering
/// `16,384` material ids across grass, broadleaf/needle/willow foliage and vine overhangs).
pub(crate) const SUBVOXEL_MAT_MASK_BASE: u32 = 16;
/// `u32` words in the host-material bitmask (covers all `65,536` `MaterialId`s).
pub(crate) const SUBVOXEL_MAT_MASK_WORDS: u32 = 2048;
/// Word offset of the GPU slot free-stack (`6,144` `u32` entries = `24 KiB`).
pub(crate) const SUBVOXEL_FREE_STACK_BASE: u32 = SUBVOXEL_MAT_MASK_BASE + SUBVOXEL_MAT_MASK_WORDS;
/// Capacity of the GPU slot free-stack (`>= SUBVOXEL_MAX_SLOTS`).
pub(crate) const SUBVOXEL_FREE_STACK_LEN: u32 = 6_144;
/// Word offset of the `128 x 128 x 32` toroidal directory (`8,256` words, 256-byte aligned).
pub(crate) const SUBVOXEL_DIR_BASE: u32 = 8_256;
/// Word offset of the fixed `23.625 MiB` sub-brick pool (`532,544` words).
pub(crate) const SUBVOXEL_POOL_BASE: u32 = SUBVOXEL_DIR_BASE + SUBVOXEL_DIR_LEN;
/// `u32` words in the fixed `23.625 MiB` sub-brick pool (`6,193,152` words = `24,772,608` B).
pub(crate) const SUBVOXEL_POOL_WORDS: u32 = ((23 * 1024 + 640) * 1024) / 4;
/// Total `u32` words in the unified `subvoxel_data` GPU storage buffer (`~25.66 MiB`).
pub(crate) const SUBVOXEL_TOTAL_WORDS: u32 = SUBVOXEL_POOL_BASE + SUBVOXEL_POOL_WORDS;
/// Total bytes reserved for `subvoxel_data` when active (`26,902,784` B = `25.66 MiB`).
pub(crate) const SUBVOXEL_DATA_BYTES: u64 = SUBVOXEL_TOTAL_WORDS as u64 * 4;

/// Words in each sub-brick slot header: `macro_lo`, `macro_hi`, `host_mat`, `meta`, plus
/// `8` words packing `64` 4-bit `z_base_local + 7` column anchor heights.
pub(crate) const SUBVOXEL_SLOT_HEADER_WORDS: u32 = 12;
/// `u32` words per `2.5 cm` (`4x`, `32^3` 1-bit occupancy + `32^2` 2-bit column tags)
/// sub-brick slot (`4,400` B).
pub(crate) const SUBVOXEL_SLOT_WORDS: u32 = SUBVOXEL_SLOT_HEADER_WORDS + 1024 + 64;
/// Maximum `2.5 cm` (`4x`) slots in the fixed `23.625 MiB` pool (`5,630`).
pub(crate) const SUBVOXEL_MAX_SLOTS: u32 = SUBVOXEL_POOL_WORDS / SUBVOXEL_SLOT_WORDS;
/// Maximum incremental dirty bricks queued per frame before falling back to a full rebuild
/// (`16,384` `u32` words = `64 KiB`).
pub(crate) const SUBVOXEL_WORK_CAP: u32 = 16_384;
/// Bytes reserved for one incremental dirty-brick work buffer (`64 KiB`).
pub(crate) const SUBVOXEL_WORK_BYTES: u64 = SUBVOXEL_WORK_CAP as u64 * 4;
/// Reserved bytes for Phase 4's camera-centered `128 x 128` entity push texture (`64 KiB`).
pub(crate) const SUBVOXEL_PUSH_TEX_BYTES: u64 = 128 * 128 * 4;
/// Maximum height of grass blades and wildflower stalks above their host top face in world
/// voxels (`6` = `60 cm` = `24` sub-voxels at `2.5 cm`).
pub(crate) const SUBVOXEL_MAX_BLADE_VOX: u32 = 6;
/// Maximum downward drop of hanging vine/moss and willow strands below their overhang anchor
/// in world voxels (`10` = `1.0 m` = `40` sub-voxels at `2.5 cm`, `Plan 0174`).
pub(crate) const SUBVOXEL_MAX_VINE_VOX: u32 = 10;
/// Outer spherical radius in metres for `2.5 cm` 6-face canopy leaf fringes (`[11 m, 15 m]`
/// monotonic taper; past `15 m` a `2.5 cm` sub-voxel is sub-pixel at 1080p and outer crowns
/// transition seamlessly to `10 cm` mid-range wind shear).
pub(crate) const SUBVOXEL_FOLIAGE_RADIUS_M: f32 = 15.0;
/// Outer spherical radius in metres for `2.5 cm` hanging vine/moss and willow strands
/// (`[15 m, 19 m]` monotonic taper so canyon ruin facades at `15..19 m` keep full drapes).
pub(crate) const SUBVOXEL_VINE_RADIUS_M: f32 = 19.0;

/// Per-material 4-bit role nibble flags packed into `mat_mask` (`8` materials per `u32`).
pub(crate) const SV_ROLE_GRASS: u32 = 1;
pub(crate) const SV_ROLE_LEAF_BROAD: u32 = 1 << 1;
pub(crate) const SV_ROLE_LEAF_NEEDLE: u32 = 2 << 1;
pub(crate) const SV_ROLE_LEAF_WILLOW: u32 = 3 << 1;
pub(crate) const SV_ROLE_VINE_HOST: u32 = 1 << 3;

/// Mode bitmask carried in [`SubvoxelUniform::origin_mode`]`[3]`.
pub(crate) const SV_MODE_GRASS: i32 = 1;
pub(crate) const SV_MODE_FOLIAGE: i32 = 2;
pub(crate) const SV_MODE_DAPPLE: i32 = 4;

const _: () = assert!(SUBVOXEL_FREE_STACK_BASE + SUBVOXEL_FREE_STACK_LEN <= SUBVOXEL_DIR_BASE);
const _: () = assert!(SUBVOXEL_MAX_SLOTS <= SUBVOXEL_FREE_STACK_LEN);
const _: () = assert!(
    SUBVOXEL_DATA_BYTES + 2 * SUBVOXEL_WORK_BYTES + SUBVOXEL_PUSH_TEX_BYTES <= 26 * 1024 * 1024
);

/// Uniform block read by `subvoxel_fill.wgsl` and `subvoxel_walk.wgsl`, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SubvoxelUniform {
    /// Toroidal directory origin in world bricks (`xyz`), plus active mode in `w` (`0` off,
    /// `1` active `2.5 cm` `4x`).
    pub(crate) origin_mode: [i32; 4],
    /// Camera eye in world voxels (`xyz`) and outer ring radius `R` in metres (`w`).
    pub(crate) cam_radius: [f32; 4],
    /// `x`: taper start `R - 6.0` (m), `y`: inverse taper span `1.0 / 6.0` (`m^-1`),
    /// `z`: max blade height in world voxels, `w`: reserved.
    pub(crate) taper: [f32; 4],
    /// `x`: slot stride in `u32` words, `y`: `max_slots`, `z`: `sub_per_voxel` (`4`),
    /// `w`: active `clear_count` or `fill_count` (`0` = 3D full-box rebuild in `fill`).
    pub(crate) pool_info: [u32; 4],
    /// Full-rebuild box minimum in world bricks (`xyz`), plus `r_bricks` in `w`.
    pub(crate) box_min: [i32; 4],
    /// Camera brick coordinate (`xyz`), plus `fill_count` in `w` (for incremental batching).
    pub(crate) cam_brick: [i32; 4],
    /// `x`: `cos(dir)`, `y`: `sin(dir)`, `z`: `strength`, `w`: `TAU / gust_scale_m`.
    pub(crate) wind_params: [f32; 4],
    /// `x`: `gust_speed`, `y`: `time_s`, `z`: `prev_time_s`, `w`: `push_active` (`0` or `1`).
    pub(crate) wind_time: [f32; 4],
    /// `x`: push grid origin x (vox), `y`: origin y (vox), `z`: `inv_cell_vox`, `w`: reserved.
    pub(crate) push_origin: [f32; 4],
}

const _: () = assert!(size_of::<SubvoxelUniform>() == 144);

/// Pool residency and reservation readout (`docs/nfr.md` §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubvoxelStats {
    /// Total fixed up-front VRAM reserved for sub-voxel directory + pool + work buffers (bytes).
    pub reserved_bytes: u64,
    /// Pool slots currently occupied by non-empty sub-bricks.
    pub live_slots: u32,
    /// Maximum slots supported at `2.5 cm` (`5,630`).
    pub max_slots: u32,
    /// Bytes of the pool currently occupied (`live_slots * slot_words * 4`).
    pub live_bytes: u64,
    /// High-water mark of allocated slots since the last rebuild.
    pub alloc_cursor: u32,
    /// Bricks dropped because the fixed pool reached capacity (`0` under normal budgets).
    pub overflow_count: u32,
}

/// WGSL modules for the sub-voxel fill/clear pass and inline primary-ray walk.
pub(crate) const SUBVOXEL_FILL_WGSL: &str = include_str!("../shaders/subvoxel_fill.wgsl");
pub(crate) const SUBVOXEL_WALK_WGSL: &str = include_str!("../shaders/subvoxel_walk.wgsl");
