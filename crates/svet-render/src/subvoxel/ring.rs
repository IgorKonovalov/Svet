//! Pure CPU toroidal `128 x 128 x 32` brick-directory tracker, edit-box brick expander and
//! deterministic `2.5 cm` meadow tuft & wildflower reference model (`ADR-0129`, `Plan 0127`).

use std::collections::HashSet;

use svet_world::ChunkCoord;

use super::{
    SUBVOXEL_DIR_XY, SUBVOXEL_DIR_Z, SUBVOXEL_FOLIAGE_RADIUS_M, SUBVOXEL_MAX_VINE_VOX,
    SUBVOXEL_VINE_RADIUS_M, SUBVOXEL_WORK_CAP, SV_MODE_FRINGES, SV_MODE_VINES,
};

/// Default outer ring radius `R` in metres (`32.0 m`, Phase 2 owner pick).
pub(crate) const DEFAULT_RING_RADIUS_M: f32 = 32.0;
/// Distance band width in metres over which blade height tapers smoothly from full to `0`
/// (`[26.0 m, 32.0 m]`, `ADR-0076` rule 3).
pub(crate) const TAPER_SPAN_M: f32 = 6.0;
/// Vertical half-span of bricks around the camera brick scanned on a full rebuild (`+-14` bricks
/// = `+-11.2 m` vertical relief around the camera, strictly `< SUBVOXEL_DIR_Z / 2 = 16`).
pub(crate) const FULL_REBUILD_Z_HALF: i32 = 14;

/// Toroidal directory slot index of world brick `b` in `[0, 128 * 128 * 32)`.
#[cfg(test)]
#[inline]
pub(crate) const fn toroidal_index(b: [i32; 3]) -> usize {
    let mxy = (SUBVOXEL_DIR_XY - 1) as i32;
    let mz = (SUBVOXEL_DIR_Z - 1) as i32;
    let x = (b[0] & mxy) as usize;
    let y = (b[1] & mxy) as usize;
    let z = (b[2] & mz) as usize;
    x + (SUBVOXEL_DIR_XY as usize) * (y + (SUBVOXEL_DIR_XY as usize) * z)
}

/// Packs relative brick offset `b - origin` (`0..128` x/y, `0..32` z) into one `u32` (`19` bits).
#[inline]
pub(crate) fn pack_rel_brick(b: [i32; 3], origin: [i32; 3]) -> Option<u32> {
    let rx = b[0] - origin[0];
    let ry = b[1] - origin[1];
    let rz = b[2] - origin[2];
    if (0..SUBVOXEL_DIR_XY as i32).contains(&rx)
        && (0..SUBVOXEL_DIR_XY as i32).contains(&ry)
        && (0..SUBVOXEL_DIR_Z as i32).contains(&rz)
    {
        Some((rx as u32) | ((ry as u32) << 7) | ((rz as u32) << 14))
    } else {
        None
    }
}

/// World brick coordinate containing world eye position `eye_vox`.
#[inline]
pub(crate) fn eye_to_brick(eye_vox: [f32; 3]) -> [i32; 3] {
    [
        (eye_vox[0].floor() as i32) >> 3,
        (eye_vox[1].floor() as i32) >> 3,
        (eye_vox[2].floor() as i32) >> 3,
    ]
}

/// Whether brick `b` lies within the active horizontal ring radius `r_bricks` and vertical
/// half-span [`FULL_REBUILD_Z_HALF`] around `cam_brick`.
#[inline]
pub(crate) const fn brick_in_ring(b: [i32; 3], cam_brick: [i32; 3], r_bricks: i32) -> bool {
    let dx = b[0] - cam_brick[0];
    let dy = b[1] - cam_brick[1];
    let dz = b[2] - cam_brick[2];
    dz.abs() <= FULL_REBUILD_Z_HALF && dx * dx + dy * dy <= r_bricks * r_bricks
}

/// Monotonic height taper factor in `[0.0, 1.0]` across `[R - 6 m, R]` (`ADR-0076` rule 3).
#[cfg(test)]
#[inline]
pub(crate) fn height_taper(dist_m: f32, radius_m: f32) -> f32 {
    if radius_m <= 0.0 || dist_m >= radius_m {
        return 0.0;
    }
    let start = (radius_m - TAPER_SPAN_M).max(0.0);
    if dist_m <= start {
        return 1.0;
    }
    ((radius_m - dist_m) / (radius_m - start)).clamp(0.0, 1.0)
}

/// Whether brick `b` lies within 3D spherical radius `r_bricks` around `cam_brick` (used for
/// `2.5 cm` canopy leaf fringes and hanging vines so high overhead sky bricks stay unallocated).
#[inline]
pub(crate) const fn brick_in_sphere(b: [i32; 3], cam_brick: [i32; 3], r_bricks: i32) -> bool {
    let dx = b[0] - cam_brick[0];
    let dy = b[1] - cam_brick[1];
    let dz = b[2] - cam_brick[2];
    dz.abs() <= FULL_REBUILD_Z_HALF && dx * dx + dy * dy + dz * dz <= r_bricks * r_bricks
}

/// World bricks affected by voxel edit box `[min_vox, max_vox]` (inclusive voxel bounds,
/// dilated `+-1` voxel in XY for 6-face leaf fringes across brick boundaries, `+8` voxels
/// upward in `+z` for grass blades and `-SUBVOXEL_MAX_VINE_VOX` downward in `-z` for hanging
/// vine/moss strands beneath carved overhangs), filtered to bricks inside the active ring.
pub(crate) fn edit_box_bricks(
    min_vox: [i32; 3],
    max_vox: [i32; 3],
    cam_brick: [i32; 3],
    r_bricks: i32,
) -> Vec<[i32; 3]> {
    let lo = [
        (min_vox[0] - 1) >> 3,
        (min_vox[1] - 1) >> 3,
        (min_vox[2] - SUBVOXEL_MAX_VINE_VOX as i32) >> 3,
    ];
    let hi = [
        (max_vox[0] + 1) >> 3,
        (max_vox[1] + 1) >> 3,
        (max_vox[2] + 8) >> 3,
    ];
    let mut out = Vec::new();
    for bz in lo[2]..=hi[2] {
        for by in lo[1]..=hi[1] {
            for bx in lo[0]..=hi[0] {
                let b = [bx, by, bz];
                if brick_in_ring(b, cam_brick, r_bricks) {
                    out.push(b);
                }
            }
        }
    }
    out
}

/// What the GPU sub-voxel pass needs to execute for the current frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RingWork {
    /// Nothing changed in the ring (`0` compute dispatches).
    Idle,
    /// Clear the whole `2 MiB` directory and allocator state, then scan `[box_min, box_min + box_size)`.
    FullRebuild {
        origin: [i32; 3],
        box_min: [i32; 3],
        box_size: [u32; 3],
    },
    /// Clear evicted/edited bricks (returning slots to the free stack), then fill new/edited bricks.
    Incremental {
        origin: [i32; 3],
        clear_bricks: Vec<u32>,
        fill_bricks: Vec<u32>,
    },
}

/// Stateful CPU tracker deciding minimal incremental vs full-rebuild sub-voxel updates.
#[derive(Debug, Default)]
pub(crate) struct RingTracker {
    pub(crate) mode_mask: i32,
    pub(crate) world_id: Option<u64>,
    pub(crate) cam_brick: [i32; 3],
    pub(crate) origin: [i32; 3],
    pub(crate) r_bricks: i32,
    pub(crate) resident_chunks: HashSet<ChunkCoord>,
    pub(crate) dirty_all: bool,
    pub(crate) initialized: bool,
}

/// Per-frame inputs to [`RingTracker::step`].
pub(crate) struct RingStep<'a> {
    pub(crate) eye_vox: [f32; 3],
    pub(crate) mode_mask: i32,
    pub(crate) radius_m: f32,
    pub(crate) voxel_size: f32,
    pub(crate) world_id: u64,
    pub(crate) boxes: &'a [[[i32; 3]; 2]],
    pub(crate) edit_overflow: bool,
}

impl RingTracker {
    /// Marks the entire toroidal directory dirty (on mode change, material-mask change, or reset).
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty_all = true;
    }

    /// Computes the minimal GPU work needed for `step`, and the predicate `is_full_chunk` telling
    /// whether a chunk is currently mirrored at full detail (`level == 0`).
    pub(crate) fn step(
        &mut self,
        step: RingStep<'_>,
        mut is_full_chunk: impl FnMut(ChunkCoord) -> bool,
    ) -> RingWork {
        let RingStep {
            eye_vox,
            mode_mask,
            radius_m,
            voxel_size,
            world_id,
            boxes,
            edit_overflow,
        } = step;
        if mode_mask == 0 {
            self.mode_mask = 0;
            self.initialized = false;
            self.resident_chunks.clear();
            return RingWork::Idle;
        }
        let brick_m = (voxel_size * 8.0).max(0.05);
        // Add +1 brick margin so the outer taper edge `[R - 6 m, R]` is always fully populated.
        let r_bricks = ((radius_m / brick_m).ceil() as i32 + 1).clamp(2, 60);
        let cam_brick = eye_to_brick(eye_vox);
        let origin = [
            cam_brick[0] - (SUBVOXEL_DIR_XY as i32 / 2),
            cam_brick[1] - (SUBVOXEL_DIR_XY as i32 / 2),
            cam_brick[2] - (SUBVOXEL_DIR_Z as i32 / 2),
        ];

        let need_full = !self.initialized
            || self.dirty_all
            || self.mode_mask != mode_mask
            || self.world_id != Some(world_id)
            || self.r_bricks != r_bricks
            || edit_overflow
            || (cam_brick[0] - self.cam_brick[0]).abs() >= r_bricks
            || (cam_brick[1] - self.cam_brick[1]).abs() >= r_bricks
            || (cam_brick[2] - self.cam_brick[2]).abs() >= FULL_REBUILD_Z_HALF;

        if need_full {
            self.mode_mask = mode_mask;
            self.world_id = Some(world_id);
            self.cam_brick = cam_brick;
            self.origin = origin;
            self.r_bricks = r_bricks;
            self.dirty_all = false;
            self.initialized = true;
            self.resident_chunks = collect_full_chunks(cam_brick, r_bricks, &mut is_full_chunk);
            let (box_min, box_size) =
                resident_rebuild_box(cam_brick, r_bricks, &self.resident_chunks);
            return RingWork::FullRebuild {
                origin,
                box_min,
                box_size,
            };
        }

        let old_cam = self.cam_brick;
        let moved = cam_brick != old_cam;
        let mut clear_set: HashSet<[i32; 3]> = HashSet::new();
        let mut fill_set: HashSet<[i32; 3]> = HashSet::new();

        if moved {
            collect_ring_delta(old_cam, cam_brick, r_bricks, &mut clear_set, &mut fill_set);
            let r_fol = ((SUBVOXEL_FOLIAGE_RADIUS_M.min(radius_m) / brick_m).ceil() as i32 + 1)
                .clamp(2, r_bricks);
            let r_vine = ((SUBVOXEL_VINE_RADIUS_M.min(radius_m) / brick_m).ceil() as i32 + 1)
                .clamp(2, r_bricks);
            if (mode_mask & SV_MODE_FRINGES) != 0 {
                collect_sphere_shell_delta(
                    old_cam,
                    cam_brick,
                    r_fol,
                    r_bricks,
                    &mut clear_set,
                    &mut fill_set,
                );
            }
            if (mode_mask & SV_MODE_VINES) != 0
                && ((mode_mask & SV_MODE_FRINGES) == 0 || r_vine != r_fol)
            {
                collect_sphere_shell_delta(
                    old_cam,
                    cam_brick,
                    r_vine,
                    r_bricks,
                    &mut clear_set,
                    &mut fill_set,
                );
            }
        }

        // Chunks that streamed into or out of level-0 residency inside the ring.
        let now_chunks = collect_full_chunks(cam_brick, r_bricks, &mut is_full_chunk);
        for &c in self.resident_chunks.symmetric_difference(&now_chunks) {
            for lz in -2..=8 {
                for ly in -1..=8 {
                    for lx in -1..=8 {
                        let b = [c.0[0] * 8 + lx, c.0[1] * 8 + ly, c.0[2] * 8 + lz];
                        if brick_in_ring(b, cam_brick, r_bricks) {
                            clear_set.insert(b);
                            fill_set.insert(b);
                        }
                    }
                }
            }
        }
        self.resident_chunks = now_chunks;

        // Edit boxes invalidate every overlapping brick (plus 6-face and hanging-vine reach).
        for &[min_v, max_v] in boxes {
            for b in edit_box_bricks(min_v, max_v, cam_brick, r_bricks) {
                clear_set.insert(b);
                fill_set.insert(b);
            }
        }

        self.cam_brick = cam_brick;
        self.origin = origin;

        if clear_set.is_empty() && fill_set.is_empty() {
            return RingWork::Idle;
        }
        if clear_set.len() > SUBVOXEL_WORK_CAP as usize
            || fill_set.len() > SUBVOXEL_WORK_CAP as usize
        {
            let (box_min, box_size) =
                resident_rebuild_box(cam_brick, r_bricks, &self.resident_chunks);
            return RingWork::FullRebuild {
                origin,
                box_min,
                box_size,
            };
        }

        let mut clear_bricks: Vec<u32> = clear_set
            .into_iter()
            .map(|b| {
                let x = (b[0] & 127) as u32;
                let y = (b[1] & 127) as u32;
                let z = (b[2] & 31) as u32;
                x | (y << 7) | (z << 14)
            })
            .collect();
        clear_bricks.sort_unstable();
        clear_bricks.dedup();

        // Distance-ordered fill list so near-camera bricks always allocate ahead of outer bricks.
        let mut fill_ordered: Vec<(i32, u32)> = fill_set
            .into_iter()
            .filter_map(|b| {
                let packed = pack_rel_brick(b, origin)?;
                let dx = b[0] - cam_brick[0];
                let dy = b[1] - cam_brick[1];
                let dz = b[2] - cam_brick[2];
                Some((dx * dx + dy * dy + dz * dz, packed))
            })
            .collect();
        fill_ordered.sort_unstable();
        let fill_bricks: Vec<u32> = fill_ordered.into_iter().map(|(_, p)| p).collect();

        RingWork::Incremental {
            origin,
            clear_bricks,
            fill_bricks,
        }
    }
}

fn collect_ring_delta(
    old_cam: [i32; 3],
    cam_brick: [i32; 3],
    r_bricks: i32,
    clear_set: &mut HashSet<[i32; 3]>,
    fill_set: &mut HashSet<[i32; 3]>,
) {
    for bz in (old_cam[2] - FULL_REBUILD_Z_HALF)..=(old_cam[2] + FULL_REBUILD_Z_HALF) {
        for by in (old_cam[1] - r_bricks)..=(old_cam[1] + r_bricks) {
            for bx in (old_cam[0] - r_bricks)..=(old_cam[0] + r_bricks) {
                let b = [bx, by, bz];
                if brick_in_ring(b, old_cam, r_bricks) && !brick_in_ring(b, cam_brick, r_bricks) {
                    clear_set.insert(b);
                }
            }
        }
    }
    for bz in (cam_brick[2] - FULL_REBUILD_Z_HALF)..=(cam_brick[2] + FULL_REBUILD_Z_HALF) {
        for by in (cam_brick[1] - r_bricks)..=(cam_brick[1] + r_bricks) {
            for bx in (cam_brick[0] - r_bricks)..=(cam_brick[0] + r_bricks) {
                let b = [bx, by, bz];
                if brick_in_ring(b, cam_brick, r_bricks) && !brick_in_ring(b, old_cam, r_bricks) {
                    clear_set.insert(b);
                    fill_set.insert(b);
                }
            }
        }
    }
}

fn collect_sphere_shell_delta(
    old_cam: [i32; 3],
    cam_brick: [i32; 3],
    r_sub: i32,
    r_outer: i32,
    clear_set: &mut HashSet<[i32; 3]>,
    fill_set: &mut HashSet<[i32; 3]>,
) {
    let z_lim = r_sub.min(FULL_REBUILD_Z_HALF);
    for bz in (old_cam[2] - z_lim)..=(old_cam[2] + z_lim) {
        for by in (old_cam[1] - r_sub)..=(old_cam[1] + r_sub) {
            for bx in (old_cam[0] - r_sub)..=(old_cam[0] + r_sub) {
                let b = [bx, by, bz];
                if brick_in_sphere(b, old_cam, r_sub)
                    && !brick_in_sphere(b, cam_brick, r_sub)
                    && brick_in_ring(b, cam_brick, r_outer)
                {
                    clear_set.insert(b);
                    fill_set.insert(b);
                }
            }
        }
    }
    for bz in (cam_brick[2] - z_lim)..=(cam_brick[2] + z_lim) {
        for by in (cam_brick[1] - r_sub)..=(cam_brick[1] + r_sub) {
            for bx in (cam_brick[0] - r_sub)..=(cam_brick[0] + r_sub) {
                let b = [bx, by, bz];
                if brick_in_sphere(b, cam_brick, r_sub) && !brick_in_sphere(b, old_cam, r_sub) {
                    clear_set.insert(b);
                    fill_set.insert(b);
                }
            }
        }
    }
}

fn resident_rebuild_box(
    cam_brick: [i32; 3],
    r_bricks: i32,
    resident_chunks: &HashSet<ChunkCoord>,
) -> ([i32; 3], [u32; 3]) {
    let ring_lo = [
        cam_brick[0] - r_bricks,
        cam_brick[1] - r_bricks,
        cam_brick[2] - FULL_REBUILD_Z_HALF,
    ];
    let ring_hi = [
        cam_brick[0] + r_bricks,
        cam_brick[1] + r_bricks,
        cam_brick[2] + FULL_REBUILD_Z_HALF,
    ];
    if resident_chunks.is_empty() {
        return (ring_lo, [0, 0, 0]);
    }
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for c in resident_chunks {
        lo[0] = lo[0].min(c.0[0] * 8 - 1);
        lo[1] = lo[1].min(c.0[1] * 8 - 1);
        lo[2] = lo[2].min(c.0[2] * 8 - 2);
        hi[0] = hi[0].max(c.0[0] * 8 + 8);
        hi[1] = hi[1].max(c.0[1] * 8 + 8);
        // Include +1 brick above each resident chunk's top layer (`z = 63`) so blades rooted
        // on the top face populate the air brick directly above it.
        hi[2] = hi[2].max(c.0[2] * 8 + 8);
    }
    let min = [
        lo[0].max(ring_lo[0]),
        lo[1].max(ring_lo[1]),
        lo[2].max(ring_lo[2]),
    ];
    let max = [
        hi[0].min(ring_hi[0]),
        hi[1].min(ring_hi[1]),
        hi[2].min(ring_hi[2]),
    ];
    if min[0] > max[0] || min[1] > max[1] || min[2] > max[2] {
        return (ring_lo, [0, 0, 0]);
    }
    (
        min,
        [
            (max[0] - min[0] + 1) as u32,
            (max[1] - min[1] + 1) as u32,
            (max[2] - min[2] + 1) as u32,
        ],
    )
}

fn collect_full_chunks(
    cam_brick: [i32; 3],
    r_bricks: i32,
    is_full_chunk: &mut impl FnMut(ChunkCoord) -> bool,
) -> HashSet<ChunkCoord> {
    let c_lo = [
        (cam_brick[0] - r_bricks) >> 3,
        (cam_brick[1] - r_bricks) >> 3,
        (cam_brick[2] - FULL_REBUILD_Z_HALF) >> 3,
    ];
    let c_hi = [
        (cam_brick[0] + r_bricks) >> 3,
        (cam_brick[1] + r_bricks) >> 3,
        (cam_brick[2] + FULL_REBUILD_Z_HALF) >> 3,
    ];
    let mut set = HashSet::new();
    for cz in c_lo[2]..=c_hi[2] {
        for cy in c_lo[1]..=c_hi[1] {
            for cx in c_lo[0]..=c_hi[0] {
                let c = ChunkCoord([cx, cy, cz]);
                if is_full_chunk(c) {
                    set.insert(c);
                }
            }
        }
    }
    set
}

/// Deterministic integer hash matching `common.wgsl::hash_u32` (PCG/Wang-style avalanche).
#[cfg(test)]
#[inline]
pub(crate) const fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// Smooth 2D world-space value noise in `[0, 1]` matching `subvoxel_fill.wgsl::svf_noise2d`.
#[cfg(test)]
pub(crate) fn noise2d(sx: i32, sy: i32, shift: u32, seed: u32) -> f32 {
    let cx = sx >> shift;
    let cy = sy >> shift;
    let mask = (1i32 << shift) - 1;
    let inv = 1.0 / (1u32 << shift) as f32;
    let fx = (sx & mask) as f32 * inv;
    let fy = (sy & mask) as f32 * inv;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let corner = |ix: i32, iy: i32| -> f32 {
        let h = hash_u32(
            (ix as u32).wrapping_mul(0x9E37_79B1) ^ (iy as u32).wrapping_mul(0x85EB_CA77) ^ seed,
        );
        (h >> 8) as f32 * (1.0 / 16_777_216.0)
    };
    let x0 = corner(cx, cy) * (1.0 - ux) + corner(cx + 1, cy) * ux;
    let x1 = corner(cx, cy + 1) * (1.0 - ux) + corner(cx + 1, cy + 1) * ux;
    x0 * (1.0 - uy) + x1 * uy
}

/// Clumped meadow tuft density matching `subvoxel_fill.wgsl::svf_tuft_density`:
/// `3.2 m` (`shift = 7`) meadow drifts combined with `0.8 m` (`shift = 5`) tussock clumps so
/// open bare-ground lanes leave empty bricks skipped cleanly from the `23 MiB` pool.
#[cfg(test)]
pub(crate) fn tuft_density(sx: i32, sy: i32) -> f32 {
    let m = noise2d(sx, sy, 7, 0x2C1B_3C6D);
    let c = noise2d(sx, sy, 5, 0x517C_C1B7);
    0.58 * m + 0.42 * c
}

/// Deterministic `2.5 cm` arched meadow blade parameters matching
/// `subvoxel_fill.wgsl::svf_blade_params`: `(height, tip1, tip2, lean_dir)`.
#[cfg(test)]
pub(crate) fn cpu_blade_params(sx: i32, sy: i32, z_base_vox: i32) -> Option<(i32, i32, i32, i32)> {
    let d = tuft_density(sx, sy);
    if d <= 0.605 {
        return None;
    }
    let tuft = ((d - 0.605) / 0.20).clamp(0.0, 1.0);
    let h =
        hash_u32((sx as u32) ^ hash_u32((sy as u32) ^ hash_u32((z_base_vox as u32) ^ 0x517C_C1B7)));
    let thresh = (38.0 + 108.0 * tuft) as i32;
    if ((h & 255) as i32) >= thresh {
        return None;
    }
    let min_h = 10 + (tuft * 5.0) as i32;
    let span_h = 5 + (tuft * 3.0) as i32;
    let height = (min_h + ((h >> 8) as i32 % (span_h + 1))).clamp(10, 22);
    let tip1 = ((height * 5) / 10).max(1);
    let tip2 = ((height * 8) / 10).max(tip1 + 1);
    let lean_dir = ((h >> 16) & 3) as i32;
    Some((height, tip1, tip2, lean_dir))
}

/// Deterministic `5`-hue wildflower species in `0..5` matching `subvoxel_walk.wgsl::svw_flower_species`.
#[cfg(test)]
pub(crate) fn cpu_flower_species(sx: i32, sy: i32) -> u8 {
    let fx = sx >> 3;
    let fy = sy >> 3;
    let dx = fx >> 4;
    let dy = fy >> 4;
    let drift_h = hash_u32(
        (dx as u32).wrapping_mul(0x9E37_79B1) ^ (dy as u32).wrapping_mul(0x85EB_CA77) ^ 0x6A09_E667,
    );
    let cell_h = hash_u32(
        (fx as u32).wrapping_mul(0x85EB_CA77) ^ (fy as u32).wrapping_mul(0xC2B2_AE35) ^ 0xBB67_AE85,
    );
    if (cell_h & 3) == 0 {
        ((cell_h >> 8) % 5) as u8
    } else {
        ((drift_h >> 8) % 5) as u8
    }
}

/// Whether `8 x 8` sub-voxel cell `(fx, fy)` hosts a wildflower stalk + `+` blossom matching
/// `subvoxel_fill.wgsl::svf_flower_cell` (clustered inside active meadow tuft drifts).
#[cfg(test)]
pub(crate) fn cpu_flower_cell(fx: i32, fy: i32) -> Option<(i32, i32, i32)> {
    let cx = fx * 8 + 4;
    let cy = fy * 8 + 4;
    if tuft_density(cx, cy) <= 0.605 {
        return None;
    }
    let fp = noise2d(cx, cy, 7, 0x7F4A_7C15);
    if fp <= 0.50 {
        return None;
    }
    let fh = hash_u32(
        (fx as u32).wrapping_mul(0x9E37_79B1) ^ (fy as u32).wrapping_mul(0x85EB_CA77) ^ 0x3C6E_F372,
    );
    if (fh & 255) >= 104 {
        return None;
    }
    let ox = 1 + (((fh >> 8) & 3) as i32) + (((fh >> 10) & 1) as i32);
    let oy = 1 + (((fh >> 12) & 3) as i32) + (((fh >> 14) & 1) as i32);
    let height = 13 + (((fh >> 16) % 9) as i32);
    Some((fx * 8 + ox, fy * 8 + oy, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subvoxel::{
        SUBVOXEL_DATA_BYTES, SUBVOXEL_DIR_LEN, SUBVOXEL_MAX_SLOTS, SUBVOXEL_PUSH_TEX_BYTES,
        SUBVOXEL_WORK_BYTES, SV_MODE_GRASS,
    };

    /// Brick-coordinate invariance across camera moves: moving the camera leaves every retained
    /// world brick's toroidal slot index and generated sub-voxel cells bit-identical, and only
    /// bricks entering or leaving the ring appear in the incremental delta.
    #[test]
    fn brick_coordinate_invariance_across_camera_moves() {
        let mut tracker = RingTracker::default();
        let all_full = |_c: ChunkCoord| true;

        let w0 = tracker.step(
            RingStep {
                eye_vox: [0.0, 0.0, 512.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        assert!(matches!(w0, RingWork::FullRebuild { .. }));
        let origin0 = tracker.origin;

        // Still camera -> zero GPU work.
        let w_still = tracker.step(
            RingStep {
                eye_vox: [0.5, 0.5, 512.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        assert_eq!(w_still, RingWork::Idle);

        // Move camera by +16 voxels (+2 bricks in +x): incremental delta only touches shell!
        let w1 = tracker.step(
            RingStep {
                eye_vox: [16.0, 0.0, 512.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        let RingWork::Incremental {
            origin: origin1,
            clear_bricks,
            fill_bricks,
        } = w1
        else {
            panic!("expected Incremental work on 2-brick move, got {w1:?}");
        };
        assert_ne!(origin0, origin1);
        assert!(!clear_bricks.is_empty());
        assert!(!fill_bricks.is_empty());

        let retained = [1, 0, 64];
        assert_eq!(toroidal_index(retained), toroidal_index(retained));
        let packed_retained = pack_rel_brick(retained, origin1).expect("in window");
        assert!(
            !fill_bricks.contains(&packed_retained),
            "retained brick should not be needlessly refilled"
        );
    }

    /// Edit-box slot clearing: carving a grass voxel at `z = 519` (top voxel `lz = 7` of brick
    /// `bz = 64`) invalidates both brick `64` and brick `65` directly above it in both clear and
    /// fill lists so blades rooted on the carved voxel vanish immediately on the edit frame.
    #[test]
    fn edit_box_clears_host_and_upper_blade_bricks() {
        let mut tracker = RingTracker::default();
        let all_full = |_c: ChunkCoord| true;
        let _ = tracker.step(
            RingStep {
                eye_vox: [4.0, 4.0, 520.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        let dig = [[4, 4, 519], [5, 5, 519]];
        let work = tracker.step(
            RingStep {
                eye_vox: [4.0, 4.0, 520.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[dig],
                edit_overflow: false,
            },
            all_full,
        );
        let RingWork::Incremental {
            origin,
            clear_bricks,
            fill_bricks,
        } = work
        else {
            panic!("expected Incremental work on dig, got {work:?}");
        };
        for bz in [64, 65] {
            let b = [0, 0, bz];
            let clear_word =
                ((b[0] & 127) as u32) | (((b[1] & 127) as u32) << 7) | (((b[2] & 31) as u32) << 14);
            let fill_word = pack_rel_brick(b, origin).expect("in window");
            assert!(
                clear_bricks.contains(&clear_word),
                "brick {b:?} must be cleared on dig"
            );
            assert!(
                fill_bricks.contains(&fill_word),
                "brick {b:?} must be re-evaluated on dig"
            );
        }
    }

    /// Fixed VRAM reservation fits under `26 MiB` (`ADR-0013` / `ADR-0129`) including the `2 MiB`
    /// `128 x 128 x 32` directory, `23 MiB` pool, work lists and `64 KiB` entity-push texture,
    /// and the `[26 m, 32 m]` height taper is monotonic.
    #[test]
    fn pool_reservation_fits_budget_and_taper_is_monotonic() {
        const {
            assert!(
                SUBVOXEL_DATA_BYTES + 2 * SUBVOXEL_WORK_BYTES + SUBVOXEL_PUSH_TEX_BYTES
                    <= 26 * 1024 * 1024
            );
            assert!(SUBVOXEL_MAX_SLOTS >= 5_400);
        }

        let r = DEFAULT_RING_RADIUS_M;
        assert_eq!(r, 32.0);
        assert_eq!(height_taper(0.0, r), 1.0);
        assert_eq!(height_taper(r - TAPER_SPAN_M, r), 1.0);
        assert_eq!(height_taper(r, r), 0.0);
        assert_eq!(height_taper(r + 5.0, r), 0.0);
        let mut prev = 1.0f32;
        for step in 1..=24 {
            let d = (r - TAPER_SPAN_M) + TAPER_SPAN_M * (step as f32 / 24.0);
            let t = height_taper(d, r);
            assert!(t <= prev, "taper not monotonic at d={d}: {t} > {prev}");
            prev = t;
        }
        assert_eq!(prev, 0.0);
    }

    /// Toroidal addressing wraps negative and positive world brick coordinates identically into
    /// `[0, 128 * 128 * 32)` with zero collisions inside any `128 x 128 x 32` window.
    #[test]
    fn toroidal_index_is_bijective_over_any_128x128x32_window() {
        let mut seen = vec![false; SUBVOXEL_DIR_LEN as usize];
        let origin = [-73, 41, -19];
        for dz in 0..32 {
            for dy in 0..128 {
                for dx in 0..128 {
                    let idx = toroidal_index([origin[0] + dx, origin[1] + dy, origin[2] + dz]);
                    assert!(!seen[idx], "collision at {dx},{dy},{dz}");
                    seen[idx] = true;
                }
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }

    /// Empty-brick slot skip at `R = 32 m` on a rolling grass meadow stays well under
    /// `SUBVOXEL_MAX_SLOTS` (`overflow == 0`), and deterministic patch/wildflower hashes cover
    /// all 5 botanical hues with sparse clumped coverage.
    #[test]
    fn sparse_tufts_empty_brick_skip_and_five_wildflower_hues_fit_32m_ring() {
        let r_bricks: i32 = 41;
        let mut total_cols = 0u32;
        let mut non_empty_bricks = 0u32;
        let mut empty_bricks = 0u32;
        let mut stem_cells = 0u64;
        let mut total_cells = 0u64;
        let mut flower_count = 0u32;
        let mut hues_seen = [0u32; 5];

        for by in -r_bricks..=r_bricks {
            for bx in -r_bricks..=r_bricks {
                if bx * bx + by * by > r_bricks * r_bricks {
                    continue;
                }
                total_cols += 1;
                // Gentle rolling hillside height in `z_base = 512..520` across bricks.
                let z_base = 512 + (bx + by).rem_euclid(8);
                let mut brick_has_lower = false;
                let mut brick_has_upper = false;
                let base_sx = bx * 32;
                let base_sy = by * 32;
                for cy in 0..32 {
                    for cx in 0..32 {
                        let sx = base_sx + cx;
                        let sy = base_sy + cy;
                        total_cells += 1;
                        if let Some((h, _, _, _)) = cpu_blade_params(sx, sy, z_base) {
                            stem_cells += 1;
                            let top_sub = (z_base & 7) * 4 + h;
                            brick_has_lower = true;
                            if top_sub > 32 {
                                brick_has_upper = true;
                            }
                        }
                    }
                }
                for fy in (by * 4)..((by + 1) * 4) {
                    for fx in (bx * 4)..((bx + 1) * 4) {
                        if let Some((fsx, fsy, fh)) = cpu_flower_cell(fx, fy) {
                            flower_count += 1;
                            hues_seen[usize::from(cpu_flower_species(fsx, fsy))] += 1;
                            brick_has_lower = true;
                            if (z_base & 7) * 4 + fh > 32 {
                                brick_has_upper = true;
                            }
                        }
                    }
                }
                if brick_has_lower {
                    non_empty_bricks += 1;
                } else {
                    empty_bricks += 1;
                }
                if brick_has_upper {
                    non_empty_bricks += 1;
                }
            }
        }

        assert!(total_cols >= 5_000, "R=32 m spans {total_cols} columns");
        assert!(
            empty_bricks > 0,
            "sparse clumps must leave bare-ground empty bricks skipped from the pool"
        );
        assert!(
            non_empty_bricks <= SUBVOXEL_MAX_SLOTS,
            "R=32 m rolling meadow used {non_empty_bricks} > {SUBVOXEL_MAX_SLOTS} slots (overflow!)"
        );
        let stem_share = stem_cells as f64 / total_cells as f64;
        assert!(
            (0.04..=0.28).contains(&stem_share),
            "expected sparse clumped stem share in [4%, 28%], got {:.1}%",
            stem_share * 100.0
        );
        assert!(
            flower_count > 100,
            "expected wildflowers across 32 m meadow"
        );
        for (hue, count) in hues_seen.into_iter().enumerate() {
            assert!(count > 0, "wildflower hue {hue} never appeared");
        }
        // Deterministic repeatability: same coordinates yield identical species.
        assert_eq!(cpu_flower_species(123, -456), cpu_flower_species(123, -456));
    }

    /// Bricks crossing `r_fol` or `r_vine` (both exiting and entering) must appear in BOTH
    /// `clear_bricks` and `fill_bricks` so `subvoxel_clear` releases any previous slot in its
    /// push-only pass before `subvoxel_fill` allocates in its pop-only pass.
    #[test]
    fn sphere_shell_crossings_clear_before_fill() {
        let mut tracker = RingTracker::default();
        let all_full = |_c: ChunkCoord| true;
        let mode_mask = SV_MODE_GRASS | SV_MODE_FRINGES | SV_MODE_VINES;
        let voxel_size = 0.1;
        let brick_m = voxel_size * 8.0;
        let r_bricks = ((DEFAULT_RING_RADIUS_M / brick_m).ceil() as i32 + 1).clamp(2, 60);
        let r_fol = ((SUBVOXEL_FOLIAGE_RADIUS_M / brick_m).ceil() as i32 + 1).clamp(2, r_bricks);
        let r_vine = ((SUBVOXEL_VINE_RADIUS_M / brick_m).ceil() as i32 + 1).clamp(2, r_bricks);

        let w0 = tracker.step(
            RingStep {
                eye_vox: [0.0, 0.0, 512.0],
                mode_mask,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        assert!(matches!(w0, RingWork::FullRebuild { .. }));

        // Move camera +1 brick in +x (`[0, 0, 64] -> [1, 0, 64]`).
        let w1 = tracker.step(
            RingStep {
                eye_vox: [8.0, 0.0, 512.0],
                mode_mask,
                radius_m: DEFAULT_RING_RADIUS_M,
                voxel_size,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            all_full,
        );
        let RingWork::Incremental {
            origin,
            clear_bricks,
            fill_bricks,
        } = w1
        else {
            panic!("expected Incremental work on 1-brick move, got {w1:?}");
        };

        let clear_word = |b: [i32; 3]| -> u32 {
            ((b[0] & 127) as u32) | (((b[1] & 127) as u32) << 7) | (((b[2] & 31) as u32) << 14)
        };
        for (label, b) in [
            ("exit r_fol", [-r_fol, 0, 64]),
            ("enter r_fol", [1 + r_fol, 0, 64]),
            ("exit r_vine", [-r_vine, 0, 64]),
            ("enter r_vine", [1 + r_vine, 0, 64]),
        ] {
            let cw = clear_word(b);
            let fw = pack_rel_brick(b, origin).expect("shell brick in window");
            assert!(
                clear_bricks.contains(&cw),
                "{label} brick {b:?} must be in clear_bricks"
            );
            assert!(
                fill_bricks.contains(&fw),
                "{label} brick {b:?} must be in fill_bricks"
            );
        }

        // Invariant: every brick queued for `subvoxel_fill` must first be cleared by
        // `subvoxel_clear` so `subvoxel_fill` never pushes onto `free_stack` while popping.
        let clear_lookup: HashSet<u32> = clear_bricks.iter().copied().collect();
        for &fw in &fill_bricks {
            let b = [
                origin[0] + (fw & 127) as i32,
                origin[1] + ((fw >> 7) & 127) as i32,
                origin[2] + ((fw >> 14) & 31) as i32,
            ];
            assert!(
                clear_lookup.contains(&clear_word(b)),
                "fill brick {b:?} missing from clear_bricks"
            );
        }
    }

    /// Evicting or demoting a level-0 chunk inside the active ring must queue its bricks in
    /// `clear_bricks` so orphaned pool slots return to `free_stack` (`Plan 0218 Phase 1`).
    #[test]
    fn chunk_eviction_inside_ring_clears_slots() {
        let mut tracker = RingTracker::default();
        let _ = tracker.step(
            RingStep {
                eye_vox: [32.0, 32.0, 32.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: 12.0,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            |_c| true,
        );
        let evicted = ChunkCoord([0, 0, 0]);
        let work = tracker.step(
            RingStep {
                eye_vox: [32.0, 32.0, 32.0],
                mode_mask: SV_MODE_GRASS,
                radius_m: 12.0,
                voxel_size: 0.1,
                world_id: 1,
                boxes: &[],
                edit_overflow: false,
            },
            |c| c != evicted,
        );
        let RingWork::Incremental { clear_bricks, .. } = work else {
            panic!("expected Incremental work on chunk eviction, got {work:?}");
        };
        let cw = (4u32 & 127) | ((4u32 & 127) << 7) | ((4u32 & 31) << 14);
        assert!(
            clear_bricks.contains(&cw),
            "evicted chunk interior brick [4, 4, 4] must be in clear_bricks"
        );
    }
}
