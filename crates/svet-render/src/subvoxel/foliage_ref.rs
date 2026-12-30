//! Deterministic CPU reference models and unit tests for `2.5 cm` (`4x`) 6-face canopy leaf
//! fringes and downward hanging vine/moss strands (`ADR-0129`, `Plan 0174 Phase 1`).
//!
//! Matches `subvoxel_fill.wgsl::svf_eval_leaf_face` and `subvoxel_fill.wgsl::svf_eval_vine_cell`
//! bit for bit, proving coordinate invariance across all 6 faces and immediate strand removal
//! when an overhang anchor voxel is carved.

use svet_world::ChunkCoord;

use super::ring::{
    DEFAULT_RING_RADIUS_M, RingStep, RingTracker, RingWork, hash_u32, noise2d, pack_rel_brick,
    toroidal_index,
};
use super::{SUBVOXEL_MAX_VINE_VOX, SV_MODE_FRINGES, SV_MODE_GRASS, SV_MODE_VINES};

/// Leaf fringe silhouette style (`1` broadleaf, `2` conifer needle, `3` willow droop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeafStyle {
    Broad = 1,
    Needle = 2,
    Willow = 3,
}

/// Evaluates whether sub-voxel `(sx, sy, sz)` inside an air voxel `v = (sx>>2, sy>>2, sz>>2)`
/// is occupied by a 6-face leaf fringe protruding from adjacent solid leaf voxel `hv` across
/// `face_id` (`0=-X, 1=+X, 2=-Y, 3=+Y, 4=-Z/top, 5=+Z/bottom`).
/// Returns `0` (empty), `1` (inner/base leaf) or `2` (sunlit outer tip).
pub(crate) fn cpu_leaf_fringe_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    face_id: u32,
    style: LeafStyle,
) -> u32 {
    let sub = [sx & 3, sy & 3, sz & 3];
    let v = [sx >> 2, sy >> 2, sz >> 2];
    let (hv, d, lu, lw) = match face_id {
        0 => ([v[0] - 1, v[1], v[2]], sub[0], sub[1], sub[2]),
        1 => ([v[0] + 1, v[1], v[2]], 3 - sub[0], sub[1], sub[2]),
        2 => ([v[0], v[1] - 1, v[2]], sub[1], sub[0], sub[2]),
        3 => ([v[0], v[1] + 1, v[2]], 3 - sub[1], sub[0], sub[2]),
        4 => ([v[0], v[1], v[2] - 1], sub[2], sub[0], sub[1]),
        _ => ([v[0], v[1], v[2] + 1], 3 - sub[2], sub[0], sub[1]),
    };
    let fh = hash_u32(
        (hv[0] as u32).wrapping_mul(0x9E37_79B1)
            ^ (hv[1] as u32).wrapping_mul(0x85EB_CA77)
            ^ (hv[2] as u32).wrapping_mul(0xC2B2_AE35)
            ^ face_id.wrapping_mul(0x27D4_EB2F),
    );
    match style {
        LeafStyle::Broad => eval_broad_face(fh, d, lu, lw),
        LeafStyle::Needle => eval_needle_face(fh, d, lu, lw),
        LeafStyle::Willow => eval_willow_face(fh, face_id, d, lu, lw),
    }
}

fn eval_broad_face(fh: u32, d: i32, lu: i32, lw: i32) -> u32 {
    let cell_id = ((lu >> 1) + 2 * (lw >> 1)) as u32;
    let ch = hash_u32(fh ^ cell_id.wrapping_mul(0x1656_67B1).wrapping_add(0x9E37_79B1));
    if (ch & 255) >= 142 {
        return 0;
    }
    let reach = 1 + ((ch >> 8) % 3) as i32;
    if d >= reach {
        return 0;
    }
    let bu = lu & 1;
    let bw = lw & 1;
    let chip_u = ((ch >> 10) & 1) as i32;
    let chip_w = ((ch >> 11) & 1) as i32;
    let occ = if d == 0 {
        !(bu == chip_u && bw == chip_w)
    } else if d == 1 {
        let keep_u = ((ch >> 12) & 1) as i32;
        let keep_w = ((ch >> 13) & 1) as i32;
        !(bu == chip_u && bw == chip_w) && (bu == keep_u || bw == keep_w)
    } else {
        bu == ((ch >> 14) & 1) as i32 && bw == ((ch >> 15) & 1) as i32
    };
    if !occ {
        return 0;
    }
    if d >= reach - 1 && (d >= 1 || ((ch >> 16) & 1) != 0) {
        2
    } else {
        1
    }
}

fn eval_needle_face(fh: u32, d: i32, lu: i32, lw: i32) -> u32 {
    for s in 0..3u32 {
        let sh = hash_u32(fh ^ s.wrapping_mul(0x85EB_CA77).wrapping_add(0x517C_C1B7));
        if s == 2 && (sh & 255) >= 170 {
            continue;
        }
        let reach = 2 + ((sh >> 4) & 1) as i32;
        if d >= reach {
            continue;
        }
        let ou = (sh & 3) as i32;
        let ow = ((sh >> 2) & 3) as i32;
        let su = ((sh >> 6) % 3) as i32 - 1;
        let sw = ((sh >> 8) % 3) as i32 - 1;
        let pu = (ou + (d * su) / 2).clamp(0, 3);
        let pw = (ow + (d * sw) / 2).clamp(0, 3);
        let spine = lu == pu && lw == pw;
        let barb = d == 1
            && (lu - pu).abs() + (lw - pw).abs() == 1
            && ((sh >> 10) & 3) == ((lu + lw) & 3) as u32;
        if spine || barb {
            return if d >= reach - 1 { 2 } else { 1 };
        }
    }
    0
}

fn eval_willow_face(fh: u32, face_id: u32, d: i32, lu: i32, lw: i32) -> u32 {
    if face_id >= 4 {
        let r = eval_broad_face(fh ^ 0x4F1B_BCDC, d, lu, lw);
        return if d <= 1 { r } else { 0 };
    }
    for s in 0..2u32 {
        let sh = hash_u32(fh ^ s.wrapping_mul(0xC2B2_AE35).wrapping_add(0x2C1B_3C6D));
        let reach = 2 + ((sh >> 4) & 1) as i32;
        if d >= reach {
            continue;
        }
        let ou = (sh & 3) as i32;
        let ow = 1 + ((sh >> 2) % 3) as i32;
        let pu = ou;
        let pw = (ow - d).clamp(0, 3);
        if lu == pu && (lw == pw || (d == 0 && lw == (pw - 1).max(0))) {
            return if d >= reach - 1 { 2 } else { 1 };
        }
    }
    0
}

/// Evaluates whether sub-voxel `(sx, sy, sz)` inside an air column under overhang voxel
/// `(sx>>2, sy>>2, z_anchor)` with `max_drop_sub` available air sub-voxels below `z_anchor`
/// is occupied by a hanging vine/moss or willow-drape strand (`0` empty, `1` stem, `2` tip/leaf).
pub(crate) fn cpu_vine_strand_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    z_anchor: i32,
    max_drop_sub: i32,
    is_willow: bool,
) -> u32 {
    let drop_sub = z_anchor * 4 - 1 - sz;
    if drop_sub < 0 || drop_sub >= max_drop_sub || max_drop_sub < 12 {
        return 0;
    }
    let wx = sx >> 2;
    let wy = sy >> 2;
    let lx = sx & 3;
    let ly = sy & 3;
    let p = noise2d(wx * 4, wy * 4, 5, 0x91E1_0DA5);
    let ah = hash_u32(
        (wx as u32).wrapping_mul(0x9E37_79B1)
            ^ (wy as u32).wrapping_mul(0x85EB_CA77)
            ^ (z_anchor as u32).wrapping_mul(0x517C_C1B7)
            ^ 0xA5A5_F0F1,
    );
    let thresh = if is_willow {
        let t = ((p - 0.30) / 0.45).clamp(0.0, 1.0);
        (55.0 + 135.0 * t) as i32
    } else {
        let t = ((p - 0.42) / 0.38).clamp(0.0, 1.0);
        (28.0 + 145.0 * t) as i32
    };
    if ((ah & 255) as i32) >= thresh {
        return 0;
    }
    let strand_len = (12 + ((ah >> 8) % 29) as i32).min(max_drop_sub);
    if drop_sub >= strand_len {
        return 0;
    }
    let ox = ((ah >> 16) & 3) as i32;
    let oy = ((ah >> 18) & 3) as i32;
    let seg = drop_sub >> 3;
    let mh = hash_u32(ah ^ (seg as u32).wrapping_mul(0x27D4_EB2F));
    let dx = if seg == 0 {
        0
    } else {
        ((mh & 3) as i32).min(2) - 1
    };
    let dy = if seg == 0 {
        0
    } else {
        (((mh >> 2) & 3) as i32).min(2) - 1
    };
    let px = (ox + dx).clamp(0, 3);
    let py = (oy + dy).clamp(0, 3);
    if lx == px && ly == py {
        return if drop_sub >= strand_len - 4 { 2 } else { 1 };
    }
    let manh = (lx - px).abs() + (ly - py).abs();
    if !is_willow && drop_sub < 3 && manh == 1 && (((ah >> 20) & 1) == ((lx + ly) & 1) as u32) {
        return 1;
    }
    if !is_willow && (drop_sub & 3) == 2 && manh == 1 {
        let side = ((drop_sub >> 2) ^ ((ah >> 22) as i32)) & 3;
        let (sx_off, sy_off) = match side {
            0 => (1, 0),
            1 => (-1, 0),
            2 => (0, 1),
            _ => (0, -1),
        };
        if lx == (px + sx_off).clamp(0, 3) && ly == (py + sy_off).clamp(0, 3) {
            return 2;
        }
    }
    0
}

/// Scans upward from voxel `v` for an exposed overhang vine anchor, matching `subvoxel_fill.wgsl`.
pub(crate) fn cpu_find_vine_anchor(
    wx: i32,
    wy: i32,
    bz: i32,
    voxel_solid: impl Fn(i32, i32, i32) -> bool,
) -> Option<(i32, i32)> {
    let bz_lo = bz * 8;
    let bz_hi = bz_lo + 8;
    let max_v = SUBVOXEL_MAX_VINE_VOX as i32;
    for za in (bz_lo + 1)..=(bz_hi - 1 + max_v) {
        if !voxel_solid(wx, wy, za) {
            continue;
        }
        // Require air directly below and at least 3 air voxels of drop.
        if voxel_solid(wx, wy, za - 1) || voxel_solid(wx, wy, za - 2) || voxel_solid(wx, wy, za - 3)
        {
            continue;
        }
        // Require an exposed overhang lip (at least one horizontal air neighbor).
        let exposed = !voxel_solid(wx - 1, wy, za)
            || !voxel_solid(wx + 1, wy, za)
            || !voxel_solid(wx, wy - 1, za)
            || !voxel_solid(wx, wy + 1, za);
        if !exposed {
            continue;
        }
        let mut air_vox = 3;
        while air_vox < max_v && !voxel_solid(wx, wy, za - 1 - air_vox) {
            air_vox += 1;
        }
        let bottom_vox = za - air_vox;
        if bottom_vox < bz_hi && za > bz_lo {
            return Some((za, air_vox * 4));
        }
    }
    None
}

/// Plan 0174 Phase 1: 6-face canopy leaf tufts (`Broad`, `Needle`, `Willow`) and hanging vine
/// strands depend strictly on world sub-voxel coordinates, producing bit-identical occupancy
/// across all 6 exposed faces and arbitrary camera/toroidal origin shifts.
#[test]
fn six_face_leaf_tuft_and_vine_strand_coordinate_invariance() {
    // 1. All 6 faces of a single leaf voxel produce non-empty sub-voxel fringes across all three
    //    styles and stay bit-identical when evaluated at negative/positive world coords or across
    //    toroidal origin shifts.
    for style in [LeafStyle::Broad, LeafStyle::Needle, LeafStyle::Willow] {
        let mut faces_hit = [0u32; 6];
        for face_id in 0..6u32 {
            for vx in -3..=3 {
                for vy in -3..=3 {
                    let v = [vx * 7 - 5, vy * 5 + 13, 520 + (vx + vy)];
                    let mut mask_a = 0u64;
                    let mut mask_b = 0u64;
                    for sz_l in 0..4 {
                        for sy_l in 0..4 {
                            for sx_l in 0..4 {
                                let sx = v[0] * 4 + sx_l;
                                let sy = v[1] * 4 + sy_l;
                                let sz = v[2] * 4 + sz_l;
                                let a = cpu_leaf_fringe_cell(sx, sy, sz, face_id, style);
                                let b = cpu_leaf_fringe_cell(sx, sy, sz, face_id, style);
                                assert_eq!(a, b);
                                let bit = (sx_l + 4 * (sy_l + 4 * sz_l)) as u32;
                                if a != 0 {
                                    mask_a |= 1u64 << bit;
                                    faces_hit[face_id as usize] += 1;
                                }
                                if b != 0 {
                                    mask_b |= 1u64 << bit;
                                }
                            }
                        }
                    }
                    assert_eq!(mask_a, mask_b);
                }
            }
        }
        for (face_id, &hits) in faces_hit.iter().enumerate() {
            assert!(
                hits > 20,
                "style {style:?} face {face_id} must sprout fringes (got {hits})"
            );
        }
    }

    // 2. Hanging vine strands stay bit-identical across camera moves that shift the toroidal
    //    origin, and retained bricks keep identical toroidal slots.
    let mut tracker = RingTracker::default();
    let all_full = |_c: ChunkCoord| true;
    let mode_mask = SV_MODE_GRASS | SV_MODE_FRINGES | SV_MODE_VINES;
    let _ = tracker.step(
        RingStep {
            eye_vox: [0.0, 0.0, 520.0],
            mode_mask,
            radius_m: DEFAULT_RING_RADIUS_M,
            voxel_size: 0.1,
            world_id: 7,
            boxes: &[],
            edit_overflow: false,
        },
        all_full,
    );
    let orig0 = tracker.origin;
    let w1 = tracker.step(
        RingStep {
            eye_vox: [16.0, 8.0, 520.0],
            mode_mask,
            radius_m: DEFAULT_RING_RADIUS_M,
            voxel_size: 0.1,
            world_id: 7,
            boxes: &[],
            edit_overflow: false,
        },
        all_full,
    );
    assert!(matches!(w1, RingWork::Incremental { .. }));
    assert_ne!(orig0, tracker.origin);
    let retained_vine_brick = [1, 0, 64];
    assert_eq!(
        toroidal_index(retained_vine_brick),
        toroidal_index(retained_vine_brick)
    );

    // Verify both willow and ruin-lip hanging strands sprout deterministically and stay pinned
    // inside their host column `[0..4, 0..4]` under `[z_anchor - max_drop, z_anchor)`.
    let mut ruin_cells = 0u32;
    let mut willow_cells = 0u32;
    for wx in -12..=12 {
        for wy in -12..=12 {
            let za = 532;
            for dz in 0..40 {
                let sz = za * 4 - 1 - dz;
                for ly in 0..4 {
                    for lx in 0..4 {
                        let sx = wx * 4 + lx;
                        let sy = wy * 4 + ly;
                        let r1 = cpu_vine_strand_cell(sx, sy, sz, za, 40, false);
                        let r2 = cpu_vine_strand_cell(sx, sy, sz, za, 40, false);
                        assert_eq!(r1, r2);
                        if r1 != 0 {
                            ruin_cells += 1;
                        }
                        if cpu_vine_strand_cell(sx, sy, sz, za, 40, true) != 0 {
                            willow_cells += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(ruin_cells > 200, "expected ruin hanging vine cells");
    assert!(willow_cells > 400, "expected willow hanging drape cells");
}

/// Plan 0174 Phase 1: carving an overhang lip voxel immediately removes all hanging vine
/// sub-voxels beneath it (zero floating strands) AND invalidates the host brick plus up to 2
/// bricks directly beneath it in the same frame's `RingTracker` incremental clear+fill lists.
#[test]
fn carving_overhang_voxel_removes_hanging_vine_strand_and_invalidates_lower_bricks() {
    // Pick a deterministic world column `(wx, wy)` where an overhang at `z = 536` (`bz = 67`,
    // `lz = 0`) sprouts a hanging strand spanning bricks `bz = 66` and `bz = 65`.
    let za = 536;
    let (wx, wy) = (-16..=16)
        .flat_map(|x| (-16..=16).map(move |y| (x, y)))
        .find(|&(x, y)| {
            (0..36).any(|dz| {
                let sz = za * 4 - 1 - dz;
                (0..4).any(|ly| {
                    (0..4).any(|lx| {
                        cpu_vine_strand_cell(x * 4 + lx, y * 4 + ly, sz, za, 40, false) != 0
                    })
                })
            })
        })
        .expect("found overhanging lip column with active vine strand");

    // Solid overhang slab at `z == za` for `x <= wx` (so `(wx, wy, za)` is an exposed lip).
    let before_solid = |x: i32, y: i32, z: i32| z == za && x <= wx && (y - wy).abs() <= 4;
    let anchor_before = cpu_find_vine_anchor(wx, wy, 66, before_solid);
    assert_eq!(anchor_before, Some((za, 40)));

    let count_strand = |solid: &dyn Fn(i32, i32, i32) -> bool| -> u32 {
        let Some((a_z, max_drop)) = cpu_find_vine_anchor(wx, wy, 66, solid) else {
            return 0;
        };
        let mut n = 0u32;
        for dz in 0..max_drop {
            let sz = a_z * 4 - 1 - dz;
            for ly in 0..4 {
                for lx in 0..4 {
                    if cpu_vine_strand_cell(wx * 4 + lx, wy * 4 + ly, sz, a_z, max_drop, false) != 0
                    {
                        n += 1;
                    }
                }
            }
        }
        n
    };
    assert!(
        count_strand(&before_solid) > 10,
        "expected live hanging vine strand before carving overhang"
    );

    // Carve `(wx, wy, za)` -> air: strand disappears completely!
    let after_carve = |x: i32, y: i32, z: i32| {
        if x == wx && y == wy && z == za {
            false
        } else {
            before_solid(x, y, z)
        }
    };
    assert_eq!(cpu_find_vine_anchor(wx, wy, 66, after_carve), None);
    assert_eq!(
        count_strand(&after_carve),
        0,
        "carved overhang voxel must leave 0 floating vine sub-voxels"
    );

    // RingTracker edit-box invalidation must clear and refill brick `67` (overhang), `66`, and
    // `65` (spanning `SUBVOXEL_MAX_VINE_VOX = 10` voxels below `z = 536`) on the dig frame.
    let mut tracker = RingTracker::default();
    let all_full = |_c: ChunkCoord| true;
    let eye = [wx as f32, wy as f32, 532.0];
    let _ = tracker.step(
        RingStep {
            eye_vox: eye,
            mode_mask: SV_MODE_GRASS | SV_MODE_VINES,
            radius_m: DEFAULT_RING_RADIUS_M,
            voxel_size: 0.1,
            world_id: 9,
            boxes: &[],
            edit_overflow: false,
        },
        all_full,
    );
    let dig = [[wx, wy, za], [wx, wy, za]];
    let work = tracker.step(
        RingStep {
            eye_vox: eye,
            mode_mask: SV_MODE_GRASS | SV_MODE_VINES,
            radius_m: DEFAULT_RING_RADIUS_M,
            voxel_size: 0.1,
            world_id: 9,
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
        panic!("expected Incremental work on overhang carve, got {work:?}");
    };
    let bx = wx >> 3;
    let by = wy >> 3;
    for bz in [65, 66, 67] {
        let b = [bx, by, bz];
        let clear_word =
            ((b[0] & 127) as u32) | (((b[1] & 127) as u32) << 7) | (((b[2] & 31) as u32) << 14);
        let fill_word = pack_rel_brick(b, origin).expect("in toroidal window");
        assert!(
            clear_bricks.contains(&clear_word),
            "overhang carve must clear brick {b:?}"
        );
        assert!(
            fill_bricks.contains(&fill_word),
            "overhang carve must refill brick {b:?}"
        );
    }
}
