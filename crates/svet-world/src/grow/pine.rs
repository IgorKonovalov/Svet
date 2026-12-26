//! Deterministic fixed-point gnarled pine scaffold generator ([`grow_pine_scaffold`], Plan 0188).
//!
//! Models mature Ponderosa / Scots pines, old-growth giant conifers and windswept bristlecone /
//! pinyon pines in pure integer / fixed-point math (`i64`/`i128`, zero floats): sinuous leaning
//! lower/mid trunks that divide into `2..=3` diverging crooked ascending crown leaders, snapped
//! bare lower dead bark stubs, fewer strongly ascending asymmetric scaffold boughs and upturned
//! candelabra shoots.

use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3};
use crate::grow::{Node, Skeleton};
use crate::hash::{hash3, mix64};

use super::conifer::{
    TRIG_ONE, ang_diff256, angle256, dir256, eval_profile, finish_skeleton, pick_range,
};

const PINE_SALT: u64 = 0xC041_FE20_0000_0002;

/// Parameters for [`grow_pine_scaffold`]: gnarled mature Ponderosa / Scots pines, old-growth
/// giant conifers and windswept bristlecone / pinyon pines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PineScaffoldSettings {
    /// Root voxel whose centre the trunk starts from.
    pub root: [i32; 3],
    /// Total crown top height in voxels.
    pub height: u32,
    /// Height above `root[2]` where the lowest live foliage limb attaches, in voxels.
    pub crown_start: u32,
    /// Widest outer scaffold limb reach, in voxels.
    pub base_radius: u32,
    /// Number of major primary gnarled scaffold limbs along the live crown.
    pub limbs: u32,
    /// Number of snapped bare lower dead bark stubs below `crown_start` (`0` = none).
    pub dead_stubs: u8,
    /// Lateral organic crookedness / sinuosity amplitude of the main trunk, in voxels.
    pub trunk_crook: u8,
    /// Total XY lean vector from root to crown apex, in voxels.
    pub lean: [i32; 2],
    /// Leeward wind-shear bias in `0..=256` (`0` = balanced crown, `160..=220` = windswept
    /// alpine krummholz sweeping strongly toward `lean`).
    pub wind_bias_q8: u16,
    /// Primary limb vertical slope at `crown_start` in `1/256`ths (`> 0` ascends, `< 0` sweeps
    /// gently down before curling up at the outer tips).
    pub base_pitch_q8: i32,
    /// Primary limb vertical slope near the upper crown in `1/256`ths (`> 0` sweeps skyward).
    pub top_pitch_q8: i32,
    /// Crown width profile exponent in `1/256`ths (`96..=180` = broad irregular pine dome/cone).
    pub profile_exp_q8: u16,
    /// Crooked secondary sub-limb fork pairs per primary scaffold limb (`1..=3`).
    pub forks: u8,
    /// Whether the trunk splits into diverging crooked ascending crown leaders.
    pub fork_leader: bool,
    /// Minimum vertical height above `root[2]` that stays strictly straight/clean for ground
    /// footing columns, in voxels.
    pub base_straight: u32,
    /// Maximum root radius in fixed point (`0` = uncapped).
    pub trunk_cap: i64,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
}

/// Evaluates the sinuous, wind-leaning lower/mid trunk offset `[dx_fp, dy_fp]` at height `lz`
/// over `fork_z`, holding `[0, 0]` cleanly through `base_straight` (bark-only footing) and
/// ramping smoothly into a 3D helical S-crook with strong curvature along both horizontal axes
/// so the trunk never projects as a ruler-straight pole from any 360-degree viewing angle.
fn pine_trunk_offset_fp(
    lz: i64,
    h: i64,
    fork_z: i64,
    base_straight: i64,
    lean: [i32; 2],
    crook_amp_fp: i64,
    crook_dir: [i64; 2],
) -> [i64; 2] {
    if lz <= base_straight || h <= base_straight {
        return [0, 0];
    }
    let span_h = (h - base_straight).max(1);
    let th_q8 = ((lz - base_straight) * 256 / span_h).clamp(0, 256);
    let lf_q8 = (th_q8 * 56 + (th_q8 * th_q8 / 256) * 200) / 256;

    // Normalize crook phase over `base_straight..=fork_z` so full 3D helical bend develops
    // before the mid-crown leader division while leaving `base_straight` with zero slope.
    let span_f = (fork_z - base_straight).max(8);
    let tf_q8 = ((lz - base_straight) * 256 / span_f).clamp(0, 256);
    let ramp_q8 = (tf_q8 * tf_q8 / 64).min(256);
    // 90-degree phase-shifted helical waves so X and Y projections both curve visibly.
    let wave1 = dir256((tf_q8 * 11 / 16) as i32)[1];
    let wave2 = dir256((tf_q8 * 15 / 16 + 36) as i32)[1] - dir256(36)[1] * (256 - tf_q8) / 256;
    let perp = [-crook_dir[1], crook_dir[0]];
    let c1 = (crook_amp_fp * ramp_q8 / 256) * wave1 / TRIG_ONE;
    let c2 = (crook_amp_fp * 7 / 8 * ramp_q8 / 256) * wave2 / TRIG_ONE;
    [
        i64::from(lean[0]) * FIXED_ONE * lf_q8 / 256
            + (crook_dir[0] * c1 + perp[0] * c2) / TRIG_ONE,
        i64::from(lean[1]) * FIXED_ONE * lf_q8 / 256
            + (crook_dir[1] * c1 + perp[1] * c2) / TRIG_ONE,
    ]
}

/// Appends an upturned 2..=3 shoot 3D candelabra foliage spray at the end of a pine limb or
/// leader: staggers shoots across distinct elevations (one steep dorsal candle climbing skyward,
/// flanking shoots stepping at different Z heights) so puffs merge into a plump 3D cloud rather
/// than a wide horizontal shelf.
fn grow_candelabra(s: u64, tag: i32, tip_idx: u32, az: i32, shoot_len: i64, nodes: &mut Vec<Node>) {
    let base = nodes[tip_idx as usize].pos.0;
    let len = shoot_len.clamp(2, 9);
    let len_fp = len * FIXED_ONE;
    let count = if len >= 4 { 3i32 } else { 2i32 };
    for c in 0..count {
        let hc = hash3(s, [tag, c, 31]);
        let (spread, horiz_pct, lift_q8) = if count == 3 {
            match c {
                // Dorsal crest candle: reaches outward-and-upward (`+28..+35 deg`)
                1 => (
                    pick_range(hc, -14, 14) as i32,
                    pick_range(hc >> 8, 58, 82),
                    pick_range(hc >> 16, 128, 172),
                ),
                // Mid-upper flanking candle
                0 => (
                    -30 + pick_range(hc, -7, 6) as i32,
                    pick_range(hc >> 8, 76, 104),
                    pick_range(hc >> 16, 84, 128),
                ),
                // Lower-outer reaching candle
                _ => (
                    30 + pick_range(hc, -6, 7) as i32,
                    pick_range(hc >> 8, 84, 112),
                    pick_range(hc >> 16, 40, 80),
                ),
            }
        } else if c == 0 {
            (
                -24 + pick_range(hc, -6, 6) as i32,
                pick_range(hc >> 8, 68, 94),
                pick_range(hc >> 16, 108, 156),
            )
        } else {
            (
                24 + pick_range(hc, -6, 6) as i32,
                pick_range(hc >> 8, 80, 108),
                pick_range(hc >> 16, 48, 92),
            )
        };
        let d = dir256(az + spread);
        let h_run = (len_fp * horiz_pct / 100).max(FIXED_ONE * 3 / 2);
        let lift = (len_fp * lift_q8 / 256).max(FIXED_ONE);
        let pos = [
            base[0] + d[0] * h_run / TRIG_ONE,
            base[1] + d[1] * h_run / TRIG_ONE,
            base[2] + lift,
        ];
        nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(tip_idx),
            radius: 0,
        });
    }
}

struct PineLimbSpec {
    tag: i32,
    attach_idx: u32,
    az: i32,
    limb_len: i64,
    pitch_q8: i32,
    forks: u8,
    min_z_fp: i64,
}

/// Appends one crooked Ponderosa-arch pine scaffold limb (`ref-2`): thrusts diagonally upward
/// from the trunk (`+25..+44 deg` inner arch), arches outward across a crooked 3D knee to reach
/// full crown width without piling all foliage into the apex, and curls skyward at staggered
/// outer secondary forks and candelabra tips.
fn grow_pine_limb(s: u64, spec: PineLimbSpec, nodes: &mut Vec<Node>) {
    let PineLimbSpec {
        tag,
        attach_idx,
        az,
        limb_len,
        pitch_q8,
        forks,
        min_z_fp,
    } = spec;
    let attach_pos = nodes[attach_idx as usize].pos.0;
    let dir = dir256(az);
    let perp = [-dir[1], dir[0]];
    let len_fp = limb_len * FIXED_ONE;
    let segs = if limb_len < 9 {
        2usize
    } else {
        (limb_len / 6).clamp(3, 7) as usize
    };
    let hl = hash3(s, [tag, 1, 21]);
    let elbow_sign = if (hl & 1) == 0 { 1i64 } else { -1i64 };
    let elbow_amp_fp = elbow_sign * (len_fp * pick_range(hl >> 2, 14, 26) / 100);
    // Convex inner arch (`sin(pi * t)`): adds steep `+20..+30 deg` upward departure from the
    // trunk while returning to `0` at `t = 1` so outer boughs still spread wide horizontally.
    let arch_z_fp = len_fp * pick_range(hl >> 18, 12, 22) / 100;
    let upturn_q8 = pick_range(hl >> 10, 24, 52);

    let mut limb_nodes = Vec::with_capacity(segs);
    let mut parent = attach_idx;
    for k in 1..=segs {
        let t_q8 = (k as i64) * 256 / (segs as i64);
        let dist_fp = len_fp * t_q8 / 256;
        let elbow_wave = dir256((t_q8 * 3 / 4) as i32)[1];
        let lat_fp = elbow_amp_fp * elbow_wave / TRIG_ONE;
        let arch_dz = arch_z_fp * dir256((t_q8 / 2) as i32)[1] / TRIG_ONE;
        let base_dz = (i128::from(pitch_q8) * i128::from(dist_fp) / 256) as i64;
        let curl_f = if t_q8 <= 160 {
            0
        } else {
            (t_q8 - 160) * (t_q8 - 160) / 96
        };
        let up_dz =
            (i128::from(upturn_q8) * i128::from(len_fp) * i128::from(curl_f) / (256 * 256)) as i64;
        let z = (attach_pos[2] + base_dz + arch_dz + up_dz).max(min_z_fp);
        let pos = [
            attach_pos[0] + (dir[0] * dist_fp + perp[0] * lat_fp) / TRIG_ONE,
            attach_pos[1] + (dir[1] * dist_fp + perp[1] * lat_fp) / TRIG_ONE,
            z,
        ];
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(parent),
            radius: 0,
        });
        limb_nodes.push(idx);
        parent = idx;
    }

    let tip_shoot = (limb_len / 5).clamp(2, 9);
    if limb_len >= 6 {
        grow_candelabra(s, tag * 16 + 15, parent, az, tip_shoot, nodes);
    }

    if forks == 0 || limb_len < 7 || segs < 2 {
        return;
    }
    let n_forks = usize::from(forks).min(segs - 1).max(1);
    let lo_s = (segs / 3).max(1).min(segs - 2);
    let hi_s = segs - 2;
    for f in 0..n_forks {
        let base_slot = if n_forks == 1 {
            hi_s
        } else {
            lo_s + f * (hi_s - lo_s) / (n_forks - 1)
        };
        for (s_idx, side) in [-1i32, 1i32].into_iter().enumerate() {
            let hf = hash3(s, [tag, (f as i32) * 4 + side, 23]);
            // Skip ~12% of one side on outer forks so boughs branch asymmetrically without
            // leaving long bare drumstick sticks.
            if n_forks >= 2 && f > 0 && (hf & 7) == 0 {
                continue;
            }
            // Stagger opposite sub-limbs along different segments and pitches so they spread a
            // wide 3D foliage lobe rather than a flat horizontal V-shelf.
            let slot = if s_idx == 1 && base_slot > lo_s {
                base_slot - 1
            } else if s_idx == 1 && base_slot < hi_s {
                base_slot + 1
            } else {
                base_slot
            };
            let f_attach = limb_nodes[slot];
            let f_pos = nodes[f_attach as usize].pos.0;
            let sub_pct = pick_range(hf >> 20, 42, 62) - (f as i64) * 6;
            let sub_len = (limb_len * sub_pct.max(30) / 100).clamp(3, (limb_len * 3 / 5).max(3));
            let sub_len_fp = sub_len * FIXED_ONE;

            // `s_idx == 0` climbs moderately upward-and-outward (`+16..+28 deg`) while
            // `s_idx == 1` sweeps wide outward (`+5..+15 deg`), building a broad, billowing 3D
            // Ponderosa bough lobe rather than a narrow vertical plume or flat V-shelf.
            let ang = if s_idx == 0 {
                az + side * (16 + pick_range(hf >> 3, 0, 16) as i32)
            } else {
                az + side * (26 + pick_range(hf >> 3, 0, 20) as i32)
            };
            let sdir = dir256(ang);
            let s_pitch = if s_idx == 0 {
                pick_range(hf >> 10, 76, 132)
            } else {
                pick_range(hf >> 10, 22, 64)
            };
            let sub_segs = if sub_len >= 10 { 2usize } else { 1usize };
            let mut sp = f_attach;
            for sk in 1..=sub_segs {
                let ft = (sk as i64) * 256 / (sub_segs as i64);
                let d_fp = sub_len_fp * ft / 256;
                let dz_fp = (s_pitch * d_fp / 256) + (sub_len_fp * ft * ft / (256 * 256 * 4));
                let pos = [
                    f_pos[0] + sdir[0] * d_fp / TRIG_ONE,
                    f_pos[1] + sdir[1] * d_fp / TRIG_ONE,
                    (f_pos[2] + dz_fp).max(min_z_fp),
                ];
                let idx = nodes.len() as u32;
                nodes.push(Node {
                    pos: Fixed3(pos),
                    parent: Some(sp),
                    radius: 0,
                });
                sp = idx;
            }
            if sub_len >= 6 {
                grow_candelabra(
                    s,
                    tag * 16 + (f as i32) * 3 + s_idx as i32,
                    sp,
                    ang,
                    (sub_len * 2 / 5).clamp(2, 9),
                    nodes,
                );
            }
        }
    }
}

/// Appends `count` short snapped bare lower dead bark stubs strictly between `stub_lo` and
/// `crown_start - 2` along the main trunk (for mature Ponderosa / Scots / windswept pines).
fn grow_dead_stubs(
    s: u64,
    settings: PineScaffoldSettings,
    trunk_nodes: &[(i64, u32)],
    crown_start: i64,
    base_straight: i64,
    nodes: &mut Vec<Node>,
) {
    if settings.dead_stubs == 0 || crown_start <= base_straight + 4 {
        return;
    }
    let stub_lo = (base_straight + 3).max(crown_start * 55 / 100);
    let stub_hi = (crown_start - 2).max(stub_lo);
    let base_r = i64::from(settings.base_radius);
    let min_z_fp = nodes[0].pos.0[2] + (base_straight + 2) * FIXED_ONE;
    for k in 0..i32::from(settings.dead_stubs) {
        let hs = hash3(s, [k, 9, 41]);
        let target_z = if settings.dead_stubs == 1 {
            (stub_lo + stub_hi) / 2
        } else {
            let base_z = stub_lo
                + (stub_hi - stub_lo) * i64::from(k) / i64::from(settings.dead_stubs - 1).max(1);
            (base_z + pick_range(hs, -2, 2)).clamp(stub_lo, stub_hi)
        };
        let Some(&(_, attach_idx)) = trunk_nodes
            .iter()
            .min_by_key(|&&(z, _)| (z - target_z).abs())
        else {
            continue;
        };
        let attach_z = nodes[attach_idx as usize].pos.0[2];
        if attach_z >= nodes[0].pos.0[2] + (crown_start - 1) * FIXED_ONE {
            continue;
        }
        let attach_pos = nodes[attach_idx as usize].pos.0;
        let az = ((hs >> 8) as i32 + k * 98).rem_euclid(256);
        let dir = dir256(az);
        let len = (base_r * pick_range(hs >> 16, 16, 32) / 100).clamp(3, 18);
        let len_fp = len * FIXED_ONE;
        let mut p = attach_idx;
        for seg in 1..=2i64 {
            let d_fp = len_fp * seg / 2;
            let crook_ang = az
                + if seg == 2 {
                    pick_range(hs >> 24, -22, 22) as i32
                } else {
                    0
                };
            let sdir = dir256(crook_ang);
            let dz = -pick_range(hs >> 32, 0, 3) * FIXED_ONE * seg / 2;
            let pos = [
                attach_pos[0] + (dir[0] * (len_fp / 2) + sdir[0] * (d_fp - len_fp / 2)) / TRIG_ONE,
                attach_pos[1] + (dir[1] * (len_fp / 2) + sdir[1] * (d_fp - len_fp / 2)) / TRIG_ONE,
                (attach_pos[2] + dz)
                    .max(min_z_fp)
                    .min(nodes[0].pos.0[2] + (crown_start - 2) * FIXED_ONE),
            ];
            let idx = nodes.len() as u32;
            nodes.push(Node {
                pos: Fixed3(pos),
                parent: Some(p),
                radius: 0,
            });
            p = idx;
        }
    }
}

struct CrownLeader {
    az: i32,
    nodes: Vec<(i64, u32)>,
}

/// Appends one crooked ascending crown leader (`+46..+72 deg`) from `(start_z, start_idx)` up to
/// `top_z`, terminating in an upturned candelabra spray and upper-crown veil shoots.
#[allow(
    clippy::too_many_arguments,
    reason = "internal integer leader builder passes fixed-point geometry parameters directly"
)]
fn grow_ascending_leader(
    s: u64,
    tag: i32,
    root_z_fp: i64,
    start_z: i64,
    start_idx: u32,
    top_z: i64,
    az: i32,
    reach_fp: i64,
    base_r: i64,
    veil_z: i64,
    nodes: &mut Vec<Node>,
) -> CrownLeader {
    let base_pos = nodes[start_idx as usize].pos.0;
    let dir = dir256(az);
    let perp = [-dir[1], dir[0]];
    let span_z = (top_z - start_z).max(4);
    let max_reach_fp = span_z * FIXED_ONE * 84 / 100;
    let eff_reach_fp = reach_fp.min(max_reach_fp);
    let segs = (span_z / 8).clamp(3, 8) as usize;
    let hl = hash3(s, [tag, 5, 51]);
    let crook_sign = if (hl & 1) == 0 { 1i64 } else { -1i64 };
    let crook_fp = crook_sign * (eff_reach_fp * pick_range(hl >> 2, 16, 30) / 100);

    let mut chain = Vec::with_capacity(segs);
    let mut prev = start_idx;
    for k in 1..=segs {
        let t_q8 = (k as i64) * 256 / (segs as i64);
        let out_q8 = eval_profile(t_q8, 152);
        let dist_fp = eff_reach_fp * out_q8 / 256;
        let lat_fp = crook_fp * dir256((t_q8 * 3 / 4) as i32)[1] / TRIG_ONE;
        let lz = start_z + span_z * (k as i64) / (segs as i64);
        let pos = [
            base_pos[0] + (dir[0] * dist_fp + perp[0] * lat_fp) / TRIG_ONE,
            base_pos[1] + (dir[1] * dist_fp + perp[1] * lat_fp) / TRIG_ONE,
            root_z_fp + lz * FIXED_ONE,
        ];
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(prev),
            radius: 0,
        });
        chain.push((lz, idx));
        prev = idx;

        // Short ascending crown shoots in the upper third completely envelop the leader in tufts.
        if lz >= veil_z && k < segs {
            let hs = hash3(s, [tag, k as i32, 53]);
            let s_az = (az + (k as i32) * 104 + pick_range(hs, -28, 28) as i32).rem_euclid(256);
            let s_len = (base_r * pick_range(hs >> 8, 16, 26) / 100).clamp(3, 13);
            let sd = dir256(s_az);
            let sl_fp = s_len * FIXED_ONE;
            let sp = nodes[idx as usize].pos.0;
            let tip = nodes.len() as u32;
            nodes.push(Node {
                pos: Fixed3([
                    sp[0] + sd[0] * sl_fp / TRIG_ONE,
                    sp[1] + sd[1] * sl_fp / TRIG_ONE,
                    sp[2] + sl_fp * pick_range(hs >> 16, 128, 204) / 256,
                ]),
                parent: Some(idx),
                radius: 0,
            });
            if s_len >= 6 {
                grow_candelabra(
                    s,
                    tag * 32 + k as i32,
                    tip,
                    s_az,
                    (s_len / 2).clamp(2, 6),
                    nodes,
                );
            }
        }
    }
    grow_candelabra(s, tag * 32 + 31, prev, az, (base_r / 5).clamp(2, 10), nodes);
    CrownLeader { az, nodes: chain }
}

/// Grows the sinuous lower/mid trunk up to `fork_z` (around `48..56%` height when
/// `settings.fork_leader` holds, else `h`) and divides it into `2..=3` diverging crooked
/// ascending crown leaders (`+48..+70 deg`, `ref-2`) so no straight central flagpole pierces
/// the upper crown.
fn grow_pine_leaders(
    s: u64,
    settings: PineScaffoldSettings,
    root_fp: [i64; 3],
    crown_start: i64,
    base_straight: i64,
    wind_az: Option<i32>,
    nodes: &mut Vec<Node>,
) -> (Vec<(i64, u32)>, Vec<CrownLeader>, i64) {
    let h = i64::from(settings.height);
    let crown_span = (h - crown_start).max(1);
    let can_fork = settings.fork_leader && crown_span >= 12 && h >= base_straight + 12;
    let fork_z = if can_fork {
        (crown_start + crown_span * pick_range(hash3(s, [1, 2, 3]), 20, 34) / 100)
            .clamp(base_straight + 4, (h - 7).max(base_straight + 4))
    } else {
        h
    };

    let crook_az = (hash3(s, [0, 0, 1]) & 0xFF) as i32;
    let crook_dir = dir256(crook_az);
    let crook_amp_fp = i64::from(settings.trunk_crook) * FIXED_ONE;
    let step_z = (h / 20).clamp(3, 10);
    let mut trunk_zs = Vec::new();
    let mut z = step_z;
    while z < fork_z {
        trunk_zs.push(z);
        z += step_z;
    }
    trunk_zs.push(base_straight);
    if crown_start <= fork_z {
        trunk_zs.push(crown_start);
    }
    trunk_zs.push(fork_z);
    trunk_zs.retain(|&v| v > 0 && v <= fork_z);
    trunk_zs.sort_unstable();
    trunk_zs.dedup();

    let mut trunk_nodes: Vec<(i64, u32)> = Vec::with_capacity(trunk_zs.len() + 1);
    trunk_nodes.push((0, 0));
    let mut prev = 0u32;
    for &lz in &trunk_zs {
        let [dx, dy] = pine_trunk_offset_fp(
            lz,
            h,
            fork_z,
            base_straight,
            settings.lean,
            crook_amp_fp,
            crook_dir,
        );
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3([
                root_fp[0] + dx,
                root_fp[1] + dy,
                root_fp[2] + lz * FIXED_ONE,
            ]),
            parent: Some(prev),
            radius: 0,
        });
        trunk_nodes.push((lz, idx));
        prev = idx;
    }

    let base_r = i64::from(settings.base_radius);
    let veil_z = crown_start + crown_span * 42 / 100;
    if !can_fork {
        grow_candelabra(
            s,
            999,
            prev,
            wind_az.unwrap_or(crook_az),
            (base_r / 5).clamp(2, 9),
            nodes,
        );
        return (trunk_nodes, Vec::new(), fork_z);
    }

    let hf = hash3(s, [1, 2, 5]);
    let side = if (hf & 1) == 0 { 1i32 } else { -1i32 };
    let az_a = match wind_az {
        Some(waz) => (waz + pick_range(hf >> 2, -20, 20) as i32).rem_euclid(256),
        None => (crook_az + side * pick_range(hf >> 2, 48, 96) as i32).rem_euclid(256),
    };
    let span_a = (h - fork_z).max(6);
    let reach_a = (span_a * pick_range(hash3(s, [1, 2, 6]), 24, 34) / 100)
        .min(base_r * 36 / 100)
        .max(3);
    let leader_a = grow_ascending_leader(
        s,
        10,
        root_fp[2],
        fork_z,
        prev,
        h,
        az_a,
        reach_a * FIXED_ONE,
        base_r,
        veil_z,
        nodes,
    );

    // Spread co-dominant ascending crown leaders ~120 deg apart around 360 deg at `+54..+68 deg`
    // ascending angles (`reach` capped within `36..46%` of `base_r`) so the trunk divides into
    // crooked ascending crown leaders while tapering cleanly into a pyramidal peak (`ref-2`).
    let az_b = match wind_az {
        Some(waz) => (waz + side * pick_range(hf >> 12, 42, 74) as i32).rem_euclid(256),
        None => (az_a + side * pick_range(hf >> 12, 78, 102) as i32).rem_euclid(256),
    };
    let top_b = (fork_z + (h - fork_z) * pick_range(hash3(s, [1, 2, 4]), 82, 92) / 100)
        .clamp(fork_z + 5, (h - 2).max(fork_z + 5));
    let span_b = (top_b - fork_z).max(5);
    let reach_b = (span_b * pick_range(hash3(s, [1, 2, 7]), 32, 44) / 100)
        .min(base_r * 46 / 100)
        .max(4);
    let leader_b = grow_ascending_leader(
        s,
        20,
        root_fp[2],
        fork_z,
        prev,
        top_b,
        az_b,
        reach_b * FIXED_ONE,
        base_r,
        veil_z,
        nodes,
    );

    let mut leaders = vec![leader_a, leader_b];
    if crown_span >= 20 && leaders[0].nodes.len() >= 2 {
        let &(cz, c_idx) = &leaders[0].nodes[0];
        if h - cz >= 8 {
            let az_c = match wind_az {
                Some(waz) => (waz - side * pick_range(hf >> 22, 38, 70) as i32).rem_euclid(256),
                None => (az_a - side * pick_range(hf >> 22, 78, 102) as i32).rem_euclid(256),
            };
            let top_c = (cz + (h - cz) * pick_range(hash3(s, [1, 2, 8]), 72, 86) / 100)
                .clamp(cz + 4, (h - 3).max(cz + 4));
            let span_c = (top_c - cz).max(4);
            let reach_c = (span_c * pick_range(hash3(s, [1, 2, 9]), 32, 44) / 100)
                .min(base_r * 42 / 100)
                .max(3);
            leaders.push(grow_ascending_leader(
                s,
                30,
                root_fp[2],
                cz,
                c_idx,
                top_c,
                az_c,
                reach_c * FIXED_ONE,
                base_r,
                veil_z,
                nodes,
            ));
        }
    }

    (trunk_nodes, leaders, fork_z)
}

/// Grows a deterministic gnarled pine scaffold [`Skeleton`] (mature Ponderosa / Scots pine,
/// old-growth giant conifer or windswept bristlecone / pinyon pine) from `seed` and `settings`.
pub fn grow_pine_scaffold(seed: u64, settings: PineScaffoldSettings) -> Skeleton {
    let root_fp = settings.root.map(|v| i64::from(v) * FIXED_ONE + FIXED_HALF);
    let mut nodes = vec![Node {
        pos: Fixed3(root_fp),
        parent: None,
        radius: 0,
    }];
    if settings.height == 0 {
        return finish_skeleton(nodes, 0, settings.pipe_tip, settings.trunk_cap);
    }

    let s = mix64(seed ^ PINE_SALT);
    let h = i64::from(settings.height);
    let crown_start = i64::from(settings.crown_start).clamp(2, (h - 2).max(2));
    let crown_span = (h - crown_start).max(1);
    let base_straight = i64::from(settings.base_straight).clamp(1, (crown_start - 1).max(1));
    let min_z_fp = root_fp[2] + (base_straight + 2) * FIXED_ONE;
    let wind_az = angle256(i64::from(settings.lean[0]), i64::from(settings.lean[1]));
    let has_wind = settings.wind_bias_q8 > 0 && (settings.lean[0] != 0 || settings.lean[1] != 0);

    let (trunk_nodes, leaders, fork_z) = grow_pine_leaders(
        s,
        settings,
        root_fp,
        crown_start,
        base_straight,
        has_wind.then_some(wind_az),
        &mut nodes,
    );
    grow_dead_stubs(
        s,
        settings,
        &trunk_nodes,
        crown_start,
        base_straight,
        &mut nodes,
    );

    if settings.limbs == 0 {
        return finish_skeleton(nodes, 0, settings.pipe_tip, settings.trunk_cap);
    }
    let max_limbs = ((crown_span as u32).saturating_mul(4)).clamp(8, 4096);
    let n_limbs = settings.limbs.min(max_limbs);
    let base_az = (hash3(s, [0, 3, 1]) & 0xFF) as i32;
    let base_r = i64::from(settings.base_radius);
    let apical_gap = (crown_span / 16).clamp(2, 7);
    let limb_top = (h - apical_gap).max(crown_start);

    for i in 0..n_limbs {
        let hi = hash3(s, [i as i32, 4, 11]);
        let frac_q8 = if n_limbs <= 1 {
            128i64
        } else {
            i64::from(i) * 256 / i64::from(n_limbs - 1)
        };
        let z_jit = if i == 0 || i + 1 == n_limbs {
            0
        } else {
            let step = (limb_top - crown_start) / i64::from(n_limbs).max(1);
            pick_range(hi, -(step * 3 / 5).max(1), (step * 3 / 5).max(1))
        };
        let target_z = (crown_start + (limb_top - crown_start) * frac_q8 / 256 + z_jit)
            .clamp(crown_start, limb_top);

        // Twisted 3-sector staggered spiral (`120 deg` + `39/256` turn twist + jitter):
        // guarantees all 360-degree sides carry sweeping boughs (no bald flank) while avoiding
        // 180-degree symmetric left-right ladder rungs from every 2D viewing angle.
        let sector = (i as i32 % 3) * 85 + (i as i32 / 3) * 39;
        let az_raw = (base_az + sector + pick_range(hi >> 8, -22, 22) as i32).rem_euclid(256);
        let az = if has_wind {
            let d = ang_diff256(az_raw, wind_az);
            (az_raw + d * i32::from(settings.wind_bias_q8) / 360).rem_euclid(256)
        } else {
            az_raw
        };

        let (attach_idx, on_leader) = if !leaders.is_empty() && target_z > fork_z {
            let chosen = leaders
                .iter()
                .filter(|l| l.nodes.last().is_some_and(|&(lz, _)| lz + 6 >= target_z))
                .min_by_key(|l| ang_diff256(l.az, az).abs())
                .unwrap_or(&leaders[0]);
            let (_, idx) = chosen
                .nodes
                .iter()
                .copied()
                .min_by_key(|&(lz, _)| (lz - target_z).abs())
                .unwrap_or_else(|| *trunk_nodes.last().unwrap_or(&(0, 0)));
            (idx, true)
        } else {
            let idx = trunk_nodes
                .iter()
                .min_by_key(|&&(lz, _)| (lz - target_z).abs())
                .map_or(0, |&(_, idx)| idx);
            (idx, false)
        };

        let attach_pos = nodes[attach_idx as usize].pos.0;
        let attach_z = (attach_pos[2] - root_fp[2]) / FIXED_ONE;
        let u_q8 = ((h - attach_z) * 256 / crown_span).clamp(20, 256);
        let prof_q8 = eval_profile(u_q8, settings.profile_exp_q8).max(44);
        let wind_scale = if has_wind {
            let align = dir256(ang_diff256(az, wind_az))[0];
            100 + (align * i64::from(settings.wind_bias_q8) * 34 / (TRIG_ONE * 256))
        } else {
            100
        };
        // Asymmetric Ponderosa bough reaches (`ref-2`): wide lower/mid boughs tapering cleanly
        // to a pyramidal crown peak (subtracting outward leader displacement so upper limbs
        // never overshoot into a top-heavy club).
        let mut len_jit = if i == 0 {
            pick_range(hi >> 16, 82, 106)
        } else if i == 1 {
            pick_range(hi >> 16, 90, 108)
        } else {
            pick_range(hi >> 16, 74, 128)
        };
        if !has_wind && i >= 2 && (hi >> 28) & 7 == 0 {
            len_jit = len_jit * 68 / 100;
        }
        let env_len = (base_r * prof_q8 / 256) * len_jit / 100 * wind_scale / 100;
        let mut limb_len = if on_leader {
            let fork_pos = trunk_nodes
                .last()
                .map_or(root_fp, |&(_, idx)| nodes[idx as usize].pos.0);
            let bdir = dir256(az);
            let out_vox = ((attach_pos[0] - fork_pos[0]) * bdir[0]
                + (attach_pos[1] - fork_pos[1]) * bdir[1])
                / (TRIG_ONE * FIXED_ONE);
            (env_len - out_vox.max(0) * 3 / 5).max(env_len * 45 / 100)
        } else {
            env_len
        };
        limb_len = limb_len.max(4);

        let up_q8 = 256 - u_q8;
        let pitch_base = i64::from(settings.base_pitch_q8)
            + (i64::from(settings.top_pitch_q8) - i64::from(settings.base_pitch_q8)) * up_q8 / 256;
        let pitch_q8 = (pitch_base + pick_range(hi >> 24, -18, 22)) as i32;

        grow_pine_limb(
            s,
            PineLimbSpec {
                tag: i as i32 + 1,
                attach_idx,
                az,
                limb_len,
                pitch_q8,
                forks: settings.forks,
                min_z_fp,
            },
            &mut nodes,
        );
    }

    finish_skeleton(nodes, n_limbs, settings.pipe_tip, settings.trunk_cap)
}
