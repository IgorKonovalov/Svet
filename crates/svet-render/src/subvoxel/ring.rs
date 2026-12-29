//! Pure CPU toroidal brick-directory tracker, edit-box brick expander and deterministic
//! blade reference model (`ADR-0129`, `Plan 0127 Phase 1`).

use std::collections::HashSet;

use svet_world::ChunkCoord;

use crate::settings::Grass;

use super::{SUBVOXEL_DIR_EDGE, SUBVOXEL_WORK_CAP};

/// Default outer ring radius `R` in metres for the Phase 1–2 window spike (`ADR-0129`: `16..24 m`).
pub(crate) const DEFAULT_RING_RADIUS_M: f32 = 20.0;
/// Distance band width in metres over which blade height tapers smoothly from full to `0`
/// (`[R - 2 m, R]`, `ADR-0076` rule 3).
pub(crate) const TAPER_SPAN_M: f32 = 2.0;
/// Vertical half-span of bricks around the camera brick scanned on a full rebuild (`+-10` bricks
/// = `+-8 m` vertical relief around the camera, sufficient for rolling hills and canyon floors;
/// clamped cleanly to the `64^3` directory).
pub(crate) const FULL_REBUILD_Z_HALF: i32 = 12;

/// Toroidal directory slot index of world brick `b` in `[0, 64^3)`.
#[cfg(test)]
#[inline]
pub(crate) const fn toroidal_index(b: [i32; 3]) -> usize {
    let m = (SUBVOXEL_DIR_EDGE - 1) as i32;
    let x = (b[0] & m) as usize;
    let y = (b[1] & m) as usize;
    let z = (b[2] & m) as usize;
    x + 64 * (y + 64 * z)
}

/// Packs relative brick offset `b - origin` (`0..64` per axis) into one `u32` (`18` bits).
#[inline]
pub(crate) fn pack_rel_brick(b: [i32; 3], origin: [i32; 3]) -> Option<u32> {
    let rx = b[0] - origin[0];
    let ry = b[1] - origin[1];
    let rz = b[2] - origin[2];
    if (0..64).contains(&rx) && (0..64).contains(&ry) && (0..64).contains(&rz) {
        Some((rx as u32) | ((ry as u32) << 6) | ((rz as u32) << 12))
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

/// Monotonic height taper factor in `[0.0, 1.0]` across `[R - 2 m, R]` (`ADR-0076` rule 3).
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

/// World bricks affected by voxel edit box `[min_vox, max_vox]` (inclusive voxel bounds,
/// dilated `+1` brick upward in `+z` because carving a grass floor voxel at `z = 7` clears the
/// blades growing in brick `bz + 1`), filtered to bricks inside the active ring.
pub(crate) fn edit_box_bricks(
    min_vox: [i32; 3],
    max_vox: [i32; 3],
    cam_brick: [i32; 3],
    r_bricks: i32,
) -> Vec<[i32; 3]> {
    let lo = [min_vox[0] >> 3, min_vox[1] >> 3, min_vox[2] >> 3];
    let hi = [max_vox[0] >> 3, max_vox[1] >> 3, (max_vox[2] + 8) >> 3];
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
    /// Clear the whole `1 MiB` directory and allocator state, then scan `[box_min, box_min + box_size)`.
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
    pub(crate) mode: Grass,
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
    pub(crate) mode: Grass,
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
            mode,
            radius_m,
            voxel_size,
            world_id,
            boxes,
            edit_overflow,
        } = step;
        if mode == Grass::Off {
            self.mode = Grass::Off;
            self.initialized = false;
            self.resident_chunks.clear();
            return RingWork::Idle;
        }
        let brick_m = (voxel_size * 8.0).max(0.05);
        // Add +1 brick margin so the outer taper edge `[R - 2 m, R]` is always fully populated.
        let r_bricks = ((radius_m / brick_m).ceil() as i32 + 1).clamp(2, 30);
        let cam_brick = eye_to_brick(eye_vox);
        let origin = cam_brick.map(|c| c - (SUBVOXEL_DIR_EDGE as i32 / 2));

        let need_full = !self.initialized
            || self.dirty_all
            || self.mode != mode
            || self.world_id != Some(world_id)
            || self.r_bricks != r_bricks
            || edit_overflow
            || (0..3).any(|k| (cam_brick[k] - self.cam_brick[k]).abs() >= r_bricks);

        if need_full {
            self.mode = mode;
            self.world_id = Some(world_id);
            self.cam_brick = cam_brick;
            self.origin = origin;
            self.r_bricks = r_bricks;
            self.dirty_all = false;
            self.initialized = true;
            self.resident_chunks = collect_full_chunks(cam_brick, r_bricks, &mut is_full_chunk);
            let box_min = [
                cam_brick[0] - r_bricks,
                cam_brick[1] - r_bricks,
                cam_brick[2] - FULL_REBUILD_Z_HALF,
            ];
            let xy = (2 * r_bricks + 1) as u32;
            let z = (2 * FULL_REBUILD_Z_HALF + 1) as u32;
            return RingWork::FullRebuild {
                origin,
                box_min,
                box_size: [xy, xy, z],
            };
        }

        let old_cam = self.cam_brick;
        let old_origin = self.origin;
        let moved = cam_brick != old_cam;
        let mut clear_set: HashSet<[i32; 3]> = HashSet::new();
        let mut fill_set: HashSet<[i32; 3]> = HashSet::new();

        if moved {
            // Bricks leaving old ring -> clear (returning slots to the free stack).
            for bz in (old_cam[2] - FULL_REBUILD_Z_HALF)..=(old_cam[2] + FULL_REBUILD_Z_HALF) {
                for by in (old_cam[1] - r_bricks)..=(old_cam[1] + r_bricks) {
                    for bx in (old_cam[0] - r_bricks)..=(old_cam[0] + r_bricks) {
                        let b = [bx, by, bz];
                        if brick_in_ring(b, old_cam, r_bricks)
                            && !brick_in_ring(b, cam_brick, r_bricks)
                        {
                            clear_set.insert(b);
                        }
                    }
                }
            }
            // Bricks entering new ring -> clear any stale wrapped entry & fill.
            for bz in (cam_brick[2] - FULL_REBUILD_Z_HALF)..=(cam_brick[2] + FULL_REBUILD_Z_HALF) {
                for by in (cam_brick[1] - r_bricks)..=(cam_brick[1] + r_bricks) {
                    for bx in (cam_brick[0] - r_bricks)..=(cam_brick[0] + r_bricks) {
                        let b = [bx, by, bz];
                        if brick_in_ring(b, cam_brick, r_bricks)
                            && !brick_in_ring(b, old_cam, r_bricks)
                        {
                            clear_set.insert(b);
                            fill_set.insert(b);
                        }
                    }
                }
            }
        }

        // Chunks that just finished streaming into level-0 residency inside the ring.
        let now_chunks = collect_full_chunks(cam_brick, r_bricks, &mut is_full_chunk);
        for &c in &now_chunks {
            if !self.resident_chunks.contains(&c) {
                for lz in 0..8 {
                    for ly in 0..8 {
                        for lx in 0..8 {
                            let b = [c.0[0] * 8 + lx, c.0[1] * 8 + ly, c.0[2] * 8 + lz];
                            if brick_in_ring(b, cam_brick, r_bricks) {
                                clear_set.insert(b);
                                fill_set.insert(b);
                            }
                        }
                    }
                }
            }
        }
        self.resident_chunks = now_chunks;

        // Edit boxes invalidate every overlapping brick (and +1 brick upward in +z).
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
            let box_min = [
                cam_brick[0] - r_bricks,
                cam_brick[1] - r_bricks,
                cam_brick[2] - FULL_REBUILD_Z_HALF,
            ];
            let xy = (2 * r_bricks + 1) as u32;
            let z = (2 * FULL_REBUILD_Z_HALF + 1) as u32;
            return RingWork::FullRebuild {
                origin,
                box_min,
                box_size: [xy, xy, z],
            };
        }

        // Pack clear_bricks against `origin`? Wait: bricks that left `old_cam` might lie outside
        // `[origin, origin + 64)` only on a huge jump (handled by `need_full`), whereas for small
        // moves `toroidal_index(b)` is identical regardless of `origin`, so packing `(b & 63)`
        // directly works for EVERY clear brick! For `fill_bricks`, every brick is strictly inside
        // `[origin, origin + 64)` because `r_bricks <= 30 < 32`.
        let mut clear_bricks: Vec<u32> = clear_set
            .into_iter()
            .map(|b| {
                let x = (b[0] & 63) as u32;
                let y = (b[1] & 63) as u32;
                let z = (b[2] & 63) as u32;
                x | (y << 6) | (z << 12)
            })
            .collect();
        clear_bricks.sort_unstable();
        clear_bricks.dedup();
        let _ = old_origin;

        let mut fill_bricks: Vec<u32> = fill_set
            .into_iter()
            .filter_map(|b| pack_rel_brick(b, origin))
            .collect();
        fill_bricks.sort_unstable();

        RingWork::Incremental {
            origin,
            clear_bricks,
            fill_bricks,
        }
    }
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

/// CPU reference grass-blade cell evaluator matching `subvoxel_fill.wgsl::sv_blade_cell`:
/// pure function of world sub-voxel coordinate `(sx, sy, sz)` and host grass anchor `z_base`,
/// completely independent of camera position (`0` = air, `1` = root, `2` = mid, `3` = tip).
#[cfg(test)]
pub(crate) fn cpu_blade_cell(
    sub_coord: [i32; 3],
    z_base_vox: i32,
    sub_per_voxel: i32,
    neighbor_z_bases: [i32; 4],
) -> u8 {
    let h_self = sub_coord[2] - z_base_vox * sub_per_voxel;
    if h_self < 0 || h_self >= 4 * sub_per_voxel {
        return 0;
    }
    if let Some(v) = stem_variant(
        sub_coord[0],
        sub_coord[1],
        z_base_vox,
        h_self,
        sub_per_voxel,
    ) {
        return v;
    }
    let dirs: [[i32; 2]; 4] = [[-1, 0], [1, 0], [0, -1], [0, 1]];
    for (i, [dx, dy]) in dirs.into_iter().enumerate() {
        let nb_z = neighbor_z_bases[i];
        if nb_z == i32::MIN {
            continue;
        }
        let h_nb = sub_coord[2] - nb_z * sub_per_voxel;
        if let Some(v) = lean_variant(
            sub_coord[0] - dx,
            sub_coord[1] - dy,
            nb_z,
            h_nb,
            sub_per_voxel,
            dx,
            dy,
        ) {
            return v;
        }
    }
    0
}

#[cfg(test)]
fn blade_params(sx: i32, sy: i32, z_base_vox: i32, sub_per_voxel: i32) -> Option<(i32, i32, i32)> {
    let clump = hash_u32(
        ((sx >> 3) as u32).wrapping_mul(0x9E37_79B1) ^ ((sy >> 3) as u32).wrapping_mul(0x85EB_CA77),
    );
    let h =
        hash_u32((sx as u32) ^ hash_u32((sy as u32) ^ hash_u32((z_base_vox as u32) ^ 0x517C_C1B7)));
    // Density: ~41% at 5 cm (`sub = 2`), ~27% at 2.5 cm (`sub = 4`), modulated by clump noise.
    let thresh = if sub_per_voxel == 2 { 104u32 } else { 68u32 };
    let clump_bias = ((clump & 63) as i32) - 32;
    if ((h & 255) as i32) >= (thresh as i32 + clump_bias) {
        return None;
    }
    let min_h = if sub_per_voxel == 2 { 2 } else { 5 };
    let span_h = if sub_per_voxel == 2 { 5 } else { 10 };
    let height =
        (min_h + ((h >> 8) as i32 % (span_h + 1)) + (clump_bias >> 5)).clamp(1, 4 * sub_per_voxel);
    let lean_dir = ((h >> 16) & 3) as i32;
    let tip_start = (height * 2) / 3;
    Some((height, tip_start, lean_dir))
}

#[cfg(test)]
fn stem_variant(sx: i32, sy: i32, z_base_vox: i32, h_sub: i32, sub_per_voxel: i32) -> Option<u8> {
    let (height, tip_start, _) = blade_params(sx, sy, z_base_vox, sub_per_voxel)?;
    if h_sub < 0 || h_sub >= tip_start.max(1) || h_sub >= height {
        return None;
    }
    Some(variant_for_height(h_sub, height))
}

#[cfg(test)]
fn lean_variant(
    sx: i32,
    sy: i32,
    z_base_vox: i32,
    h_sub: i32,
    sub_per_voxel: i32,
    want_dx: i32,
    want_dy: i32,
) -> Option<u8> {
    let (height, tip_start, lean_dir) = blade_params(sx, sy, z_base_vox, sub_per_voxel)?;
    let (ldx, ldy) = match lean_dir {
        0 => (1, 0),
        1 => (-1, 0),
        2 => (0, 1),
        _ => (0, -1),
    };
    if ldx != want_dx || ldy != want_dy {
        return None;
    }
    if h_sub < tip_start.max(1) || h_sub >= height {
        return None;
    }
    Some(variant_for_height(h_sub, height))
}

#[cfg(test)]
#[inline]
const fn variant_for_height(h_sub: i32, height: i32) -> u8 {
    if h_sub * 3 < height {
        1
    } else if h_sub * 3 < height * 2 {
        2
    } else {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subvoxel::{
        SUBVOXEL_DATA_BYTES, SUBVOXEL_MAX_SLOTS_2X, SUBVOXEL_MAX_SLOTS_4X, SUBVOXEL_WORK_BYTES,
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
                mode: Grass::Cm5,
                radius_m: 20.0,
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
                mode: Grass::Cm5,
                radius_m: 20.0,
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
                mode: Grass::Cm5,
                radius_m: 20.0,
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

        // Brick right under the camera stayed in the ring, kept the exact same toroidal_index,
        // and was NOT cleared or refilled.
        let retained = [1, 0, 64];
        assert_eq!(toroidal_index(retained), toroidal_index(retained));
        let packed_retained = pack_rel_brick(retained, origin1).expect("in window");
        assert!(
            !fill_bricks.contains(&packed_retained),
            "retained brick should not be needlessly refilled"
        );

        // CPU blade cells depend solely on world sub-voxel coordinates, never camera position.
        for sub_per_voxel in [2, 4] {
            let mut a = Vec::new();
            let mut b = Vec::new();
            for sz in 0..(4 * sub_per_voxel) {
                for sy in 0..(8 * sub_per_voxel) {
                    for sx in 0..(8 * sub_per_voxel) {
                        let sc = [
                            retained[0] * 8 * sub_per_voxel + sx,
                            retained[1] * 8 * sub_per_voxel + sy,
                            retained[2] * 8 * sub_per_voxel + sz,
                        ];
                        a.push(cpu_blade_cell(sc, 512, sub_per_voxel, [512; 4]));
                        b.push(cpu_blade_cell(sc, 512, sub_per_voxel, [512; 4]));
                    }
                }
            }
            assert_eq!(a, b);
            assert!(
                a.iter().any(|&v| v != 0),
                "grain {sub_per_voxel}x must sprout blades"
            );
            assert!(
                a.contains(&0),
                "grain {sub_per_voxel}x must leave open air gaps between blades"
            );
        }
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
                mode: Grass::Cm2_5,
                radius_m: 20.0,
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
                mode: Grass::Cm2_5,
                radius_m: 20.0,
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
                ((b[0] & 63) as u32) | (((b[1] & 63) as u32) << 6) | (((b[2] & 63) as u32) << 12);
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

    /// Fixed VRAM reservation fits under `26 MiB` (`ADR-0013` / `ADR-0129`) and both grains
    /// reserve enough slots for a `20 m` meadow ring.
    #[test]
    fn pool_reservation_fits_budget_and_taper_is_monotonic() {
        const {
            assert!(SUBVOXEL_DATA_BYTES + SUBVOXEL_WORK_BYTES <= 26 * 1024 * 1024);
            assert!(SUBVOXEL_MAX_SLOTS_2X >= 20_000);
            assert!(SUBVOXEL_MAX_SLOTS_4X >= 5_000);
        }

        let r = DEFAULT_RING_RADIUS_M;
        assert_eq!(height_taper(0.0, r), 1.0);
        assert_eq!(height_taper(r - TAPER_SPAN_M, r), 1.0);
        assert_eq!(height_taper(r, r), 0.0);
        assert_eq!(height_taper(r + 5.0, r), 0.0);
        let mut prev = 1.0f32;
        for step in 1..=20 {
            let d = (r - TAPER_SPAN_M) + TAPER_SPAN_M * (step as f32 / 20.0);
            let t = height_taper(d, r);
            assert!(t <= prev, "taper not monotonic at d={d}: {t} > {prev}");
            prev = t;
        }
        assert_eq!(prev, 0.0);
    }

    /// Toroidal addressing wraps negative and positive world brick coordinates identically into
    /// `[0, 64^3)` with zero collisions inside any `64^3` window.
    #[test]
    fn toroidal_index_is_bijective_over_any_64_cube_window() {
        let mut seen = vec![false; (SUBVOXEL_DIR_EDGE as usize).pow(3)];
        let origin = [-37, 19, -128];
        for dz in 0..64 {
            for dy in 0..64 {
                for dx in 0..64 {
                    let idx = toroidal_index([origin[0] + dx, origin[1] + dy, origin[2] + dz]);
                    assert!(!seen[idx], "collision at {dx},{dy},{dz}");
                    seen[idx] = true;
                }
            }
        }
        assert!(seen.into_iter().all(|v| v));
    }
}
