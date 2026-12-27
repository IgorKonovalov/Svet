//! Deterministic fixed-point multi-leader branching scaffolds and uproot transforms
//! (ADR-0141, Plan 0199).
//!
//! Pure integer / fixed-point math (`i64`/`i128` + [`crate::fixed::isqrt`], zero floating point, bit-identical
//! across platforms). Names no plant: a consumer supplies [`ScaffoldSettings`] to grow a primary
//! bole that splits at staggered heights into `2..=5` ascending secondary leaders with alternating
//! lateral boughs, recursive sub-forks, optional level shelving (`plate_flat_q8`) and optional
//! directional or stochastic limb lopping (`lop_mask_q8`, `storm_dir_q8`).
//!
//! Each organ (bole, leader, bough, fork) derives its own salted hash stream so varying outer
//! foliage stamps or wood-detail settings never perturbs [`Skeleton::hash`].

use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3};
use crate::grow::conifer::{TRIG_ONE, dir256, pick_range};
use crate::grow::{GrowEnd, Node, Skeleton};
use crate::hash::{hash3, mix64};

const SCAFFOLD_SALT: u64 = 0x5CA5_F01D_0000_0001;
const LEADER_SALT: u64 = 0x5CA5_F01D_0000_0002;
const BOUGH_SALT: u64 = 0x5CA5_F01D_0000_0003;
const FORK_SALT: u64 = 0x5CA5_F01D_0000_0004;
const UPROOT_SALT: u64 = 0x5CA5_F01D_0000_0005;

/// Parameters for [`grow_scaffold`], lengths in voxels except fixed-point radii and Q8 ratios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaffoldSettings {
    /// Root voxel whose centre the primary bole starts from.
    pub root: [i32; 3],
    /// Total crown height above `root[2]`, in voxels.
    pub height: u32,
    /// Maximum horizontal crown reach, in voxels.
    pub radius: u32,
    /// Height fraction (`1/256`ths) where the primary bole begins dividing into leaders.
    pub split_from_q8: u8,
    /// Number of secondary ascending leaders (`2..=5` typical; `0` counts as `1`).
    pub leaders: u8,
    /// Alternating lateral boughs grown along each leader.
    pub boughs_per_leader: u8,
    /// Recursive sub-fork depth (`0..=3`).
    pub fork_depth: u8,
    /// Upward branch pitch bias in `1/256`ths (negative droops downward).
    pub lift_q8: i16,
    /// Horizontal shelving flatness (`0` = billowing dome, `255` = level flat shelves).
    pub plate_flat_q8: u8,
    /// Total XY crown drift from root to upper crown, in voxels.
    pub lean: [i32; 2],
    /// Deterministic outer limb lopping strength (`0` = intact, `255` = heavy snapped stubs).
    pub lop_mask_q8: u8,
    /// Optional prevailing wind azimuth (`0..=255` = `0..360 deg`) biasing lean and windward
    /// limb lopping.
    pub storm_dir_q8: Option<u8>,
    /// Maximum root radius in fixed point (`0` = uncapped).
    pub trunk_cap: i64,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
}

/// Metadata tracking whether a node is a snapped lopped stub tip so pipe radii preserve thicker
/// cut-limb cross-sections for open-end concentric wood anatomy.
struct BuildState {
    nodes: Vec<Node>,
    snapped: Vec<bool>,
}

impl BuildState {
    fn new(root_fp: [i64; 3]) -> Self {
        Self {
            nodes: vec![Node {
                pos: Fixed3(root_fp),
                parent: None,
                radius: 0,
            }],
            snapped: vec![false],
        }
    }

    fn push(&mut self, pos: [i64; 3], parent: u32, snapped: bool) -> u32 {
        let idx = self.nodes.len() as u32;
        self.nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(parent),
            radius: 0,
        });
        self.snapped.push(snapped);
        idx
    }
}

/// Whether an limb at azimuth `az` (`0..256`) and hash `h` is lopped into a snapped stub.
fn is_lopped(cfg: ScaffoldSettings, az: i32, h: u64, outer_rank_q8: i64) -> bool {
    if cfg.lop_mask_q8 == 0 {
        return false;
    }
    let roll = (h & 0xFF) as i64;
    let mut thresh = i64::from(cfg.lop_mask_q8);
    if let Some(sdir) = cfg.storm_dir_q8 {
        let [lx, ly] = dir256(az);
        let [sx, sy] = dir256(i32::from(sdir));
        // `cos(az - storm_dir)` in `[-256, 256]`.
        let cos_q8 = (lx * sx + ly * sy) * 256 / (TRIG_ONE * TRIG_ONE);
        if cos_q8 > 56 {
            // Windward side (`cos > 0.22`): strongly biased to snap.
            thresh = (thresh + 96).min(248);
        } else if cos_q8 < -64 {
            // Sheltered leeward side: spared more often unless full snag.
            thresh = (thresh * 2 / 3).max(0);
        }
    }
    if outer_rank_q8 > 232 {
        thresh = (thresh + 48).min(248);
    }
    roll < thresh
}

/// Grows the primary bole from root to the highest leader split height and returns the
/// `(split_z_voxels, node_index)` attachment points for each leader.
fn grow_bole(
    s: u64,
    cfg: ScaffoldSettings,
    root_fp: [i64; 3],
    leaders: usize,
    st: &mut BuildState,
) -> Vec<(i64, u32)> {
    let h = i64::from(cfg.height.max(8));
    let split_lo = (h * i64::from(cfg.split_from_q8) / 256).clamp(3, h - 3);
    let split_hi = (split_lo + (h - split_lo) * 64 / 100).clamp(split_lo, h - 2);

    let mut attach_zs: Vec<i64> = Vec::with_capacity(leaders);
    for k in 0..leaders {
        let frac = if leaders <= 1 {
            0
        } else {
            (k as i64) * 256 / ((leaders - 1) as i64)
        };
        let z = split_lo + (split_hi - split_lo) * frac / 256;
        attach_zs.push(z);
    }

    let step = (split_hi / 6).clamp(3, 12);
    let mut bole_zs: Vec<i64> = Vec::new();
    let mut z = step;
    while z < split_hi {
        bole_zs.push(z);
        z += step;
    }
    bole_zs.extend_from_slice(&attach_zs);
    bole_zs.retain(|&v| v > 0 && v <= split_hi);
    bole_zs.sort_unstable();
    bole_zs.dedup();

    let sway_dir = dir256((hash3(s, [0, 0, 1]) & 0xFF) as i32);
    let sway_amp = if h >= 48 {
        pick_range(hash3(s, [0, 0, 2]), 0, 2 * FIXED_ONE)
    } else {
        0
    };

    let mut out = Vec::with_capacity(leaders);
    let mut next_a = 0usize;
    let mut prev = 0u32;
    for &bz in &bole_zs {
        let t_q8 = bz * 256 / h;
        let lf_q8 = (t_q8 * 80 + (t_q8 * t_q8 / 256) * 176) / 256;
        let arch_q8 = 4 * t_q8 * (256 - t_q8) / 256;
        let sway = sway_amp * arch_q8 / 256;
        let pos = [
            root_fp[0]
                + i64::from(cfg.lean[0]) * FIXED_ONE * lf_q8 / 256
                + sway_dir[0] * sway / TRIG_ONE,
            root_fp[1]
                + i64::from(cfg.lean[1]) * FIXED_ONE * lf_q8 / 256
                + sway_dir[1] * sway / TRIG_ONE,
            root_fp[2] + bz * FIXED_ONE,
        ];
        prev = st.push(pos, prev, false);
        while next_a < attach_zs.len() && attach_zs[next_a] == bz {
            out.push((bz, prev));
            next_a += 1;
        }
    }
    if out.is_empty() {
        out.push((split_lo, prev));
    }
    out
}

struct ForkSpec {
    seed: u64,
    parent: u32,
    az: i32,
    len_fp: i64,
    depth: u8,
    side_sign: i32,
    z_floor_fp: i64,
    z_ceil_fp: i64,
}

/// Recursively appends alternating forked sub-boughs from `spec.parent`, clamping vertical steps
/// near horizontal when `cfg.plate_flat_q8` is high to leave crisp open air windows between tiers.
fn grow_forks(cfg: ScaffoldSettings, spec: ForkSpec, st: &mut BuildState) {
    if spec.depth == 0 || spec.len_fp < 2 * FIXED_ONE {
        return;
    }
    let from = st.nodes[spec.parent as usize].pos.0;
    let branches = 2usize;
    for b in 0..branches {
        let sign = if b == 0 {
            spec.side_sign
        } else {
            -spec.side_sign
        };
        let sf = mix64(spec.seed ^ FORK_SALT ^ ((u64::from(spec.depth) << 8) | b as u64));
        let hf = hash3(sf, [spec.parent as i32, b as i32, i32::from(spec.depth)]);
        let ang_spread = 22 + pick_range(hf, -4, 10) as i32; // ~25..45 deg
        let az = (spec.az + sign * ang_spread).rem_euclid(256);

        let lopped = is_lopped(cfg, az, hf >> 16, 200);
        let sub_len = if lopped {
            (spec.len_fp * 45 / 100).max(2 * FIXED_ONE)
        } else {
            (spec.len_fp * (62 + pick_range(hf >> 8, 0, 18)) / 100).max(2 * FIXED_ONE)
        };
        let d = dir256(az);
        // Flat plate shelving clamps vertical rise to ~0.12..0.28 of horizontal extension.
        let dome_pitch = i64::from(cfg.lift_q8);
        let flat_pitch = if cfg.lift_q8 < -64 {
            i64::from(cfg.lift_q8) / 2
        } else {
            36 + pick_range(hf >> 24, -14, 22)
        };
        let flat_w = i64::from(cfg.plate_flat_q8);
        let pitch_q8 = (dome_pitch * (256 - flat_w) + flat_pitch * flat_w) / 256;
        let dz = (sub_len * pitch_q8 / 256).clamp(-sub_len / 2, sub_len * 3 / 4);
        let next_z = (from[2] + dz).clamp(spec.z_floor_fp, spec.z_ceil_fp);
        let pos = [
            from[0] + d[0] * sub_len / TRIG_ONE,
            from[1] + d[1] * sub_len / TRIG_ONE,
            next_z,
        ];
        let idx = st.push(pos, spec.parent, lopped);
        if !lopped && spec.depth > 1 {
            grow_forks(
                cfg,
                ForkSpec {
                    seed: sf,
                    parent: idx,
                    az,
                    len_fp: sub_len,
                    depth: spec.depth - 1,
                    side_sign: -sign,
                    z_floor_fp: spec.z_floor_fp,
                    z_ceil_fp: spec.z_ceil_fp,
                },
                st,
            );
        }
    }
}

/// Grows one ascending secondary leader and its alternating lateral boughs + sub-forks.
#[allow(
    clippy::too_many_arguments,
    reason = "leader growth carries root origin, rank, phase, bounds and build state"
)]
fn grow_leader_branch(
    seed: u64,
    cfg: ScaffoldSettings,
    root_fp: [i64; 3],
    rank: usize,
    leaders: usize,
    attach_z: i64,
    attach_node: u32,
    phase: i32,
    st: &mut BuildState,
) {
    let sl = mix64(seed ^ LEADER_SALT ^ (rank as u64));
    let hl = hash3(sl, [rank as i32, 0, 1]);
    let jit = pick_range(hl, -12, 12) as i32;
    let mut az = (phase + (rank as i32) * 256 / (leaders.max(1) as i32) + jit).rem_euclid(256);

    // Optional windward deflection toward leeward axis.
    let mut wind_reach_q8 = 256i64;
    if let Some(sdir) = cfg.storm_dir_q8 {
        let lee = (i32::from(sdir) + 128) & 255;
        let [lx, ly] = dir256(az);
        let [sx, sy] = dir256(i32::from(sdir));
        let cos_q8 = (lx * sx + ly * sy) * 256 / (TRIG_ONE * TRIG_ONE);
        if cos_q8 > 40 {
            wind_reach_q8 = 160;
        } else if cos_q8 < -40 {
            wind_reach_q8 = 320;
        }
        // Gently pull leader azimuth 25% toward leeward.
        let mut diff = (lee - az).rem_euclid(256);
        if diff >= 128 {
            diff -= 256;
        }
        az = (az + diff / 4).rem_euclid(256);
    }

    let h = i64::from(cfg.height.max(8));
    let r = i64::from(cfg.radius.max(4));
    // Lowest leaders reach furthest outward (`1.09 - 0.29 * rank_frac` in Q8).
    let rank_q8 = if leaders <= 1 {
        0
    } else {
        (rank as i64) * 256 / ((leaders - 1) as i64)
    };
    let reach_q8 = (279 - 74 * rank_q8 / 256) * wind_reach_q8 / 256;
    let leader_reach_fp = (r * FIXED_ONE * reach_q8 / 256 * 72 / 100).max(3 * FIXED_ONE);
    let top_z = (h - 2 - (leaders - 1 - rank) as i64 * ((h / 18).clamp(1, 5))).max(attach_z + 4);
    let rise_fp = ((top_z - attach_z).max(4)) * FIXED_ONE;

    let attach_pos = st.nodes[attach_node as usize].pos.0;
    let dir = dir256(az);
    let perp = [-dir[1], dir[0]];
    let segs = if cfg.boughs_per_leader >= 3 {
        4usize
    } else {
        3usize
    };
    let leader_lopped = is_lopped(cfg, az, hl >> 20, 240);
    let eff_segs = if leader_lopped {
        (segs / 2).max(1)
    } else {
        segs
    };

    let mut leader_nodes: Vec<u32> = Vec::with_capacity(eff_segs);
    let mut parent = attach_node;
    let crook_sign = if (hl >> 10) & 1 == 0 { 1i64 } else { -1i64 };
    let crook_fp = crook_sign * pick_range(hl >> 12, 0, (r * FIXED_ONE / 12).max(FIXED_ONE));
    let lean_rem_x = i64::from(cfg.lean[0]) * FIXED_ONE * (h - attach_z) / h;
    let lean_rem_y = i64::from(cfg.lean[1]) * FIXED_ONE * (h - attach_z) / h;

    for s_i in 1..=eff_segs {
        let t_q8 = (s_i as i64) * 256 / (segs as i64);
        // Splay smoothly outward while climbing.
        let r_curve = (t_q8 * 144 + (t_q8 * t_q8 / 256) * 112) / 256;
        let z_curve = t_q8;
        let arch = 4 * t_q8 * (256 - t_q8) / 256;
        let lat = crook_fp * arch / 256;
        let x = attach_pos[0]
            + (dir[0] * (leader_reach_fp * r_curve / 256) + perp[0] * lat) / TRIG_ONE
            + lean_rem_x * t_q8 / 256;
        let y = attach_pos[1]
            + (dir[1] * (leader_reach_fp * r_curve / 256) + perp[1] * lat) / TRIG_ONE
            + lean_rem_y * t_q8 / 256;
        let z = attach_pos[2] + rise_fp * z_curve / 256;
        let snap_end = leader_lopped && s_i == eff_segs;
        parent = st.push([x, y, z], parent, snap_end);
        leader_nodes.push(parent);
    }

    let z_floor_fp = root_fp[2] + (attach_z.max(4) - 2).max(2) * FIXED_ONE;
    let z_ceil_fp = root_fp[2] + (h + 2) * FIXED_ONE;
    let boughs = usize::from(cfg.boughs_per_leader).min(6);
    for slot in 0..boughs {
        if leader_nodes.is_empty() {
            break;
        }
        let n_idx = (slot * leader_nodes.len() / boughs.max(1)).min(leader_nodes.len() - 1);
        let b_parent = leader_nodes[n_idx];
        let b_from = st.nodes[b_parent as usize].pos.0;
        let sb = mix64(seed ^ BOUGH_SALT ^ ((rank as u64) << 16) ^ (slot as u64));
        let hb = hash3(sb, [rank as i32, slot as i32, 3]);

        // Alternating left/right lateral boughs off the leader leave open sky windows.
        let side = if (rank + slot).is_multiple_of(2) {
            1i32
        } else {
            -1i32
        };
        let b_ang = 30 + pick_range(hb, -8, 14) as i32; // ~31..62 deg off leader
        let b_az = (az + side * b_ang).rem_euclid(256);
        let b_lopped = is_lopped(
            cfg,
            b_az,
            hb >> 16,
            (slot as i64) * 256 / boughs.max(1) as i64,
        );

        let slot_taper = 256 - (slot as i64) * 72 / boughs.max(1) as i64;
        let raw_len = (r * FIXED_ONE * 46 / 100 * slot_taper / 256).max(3 * FIXED_ONE);
        let b_len = if b_lopped {
            (raw_len * 42 / 100).max(2 * FIXED_ONE)
        } else {
            raw_len
        };
        let bd = dir256(b_az);
        let flat_w = i64::from(cfg.plate_flat_q8);
        let dome_pitch = i64::from(cfg.lift_q8);
        let flat_pitch = if cfg.lift_q8 < -64 {
            i64::from(cfg.lift_q8) / 2
        } else {
            42 + pick_range(hb >> 8, -16, 20)
        };
        let pitch_q8 = (dome_pitch * (256 - flat_w) + flat_pitch * flat_w) / 256;
        let b_dz = (b_len * pitch_q8 / 256).clamp(-b_len / 2, b_len * 3 / 4);
        let b_pos = [
            b_from[0] + bd[0] * b_len / TRIG_ONE,
            b_from[1] + bd[1] * b_len / TRIG_ONE,
            (b_from[2] + b_dz).clamp(z_floor_fp, z_ceil_fp),
        ];
        let b_idx = st.push(b_pos, b_parent, b_lopped);
        if !b_lopped && cfg.fork_depth > 0 {
            grow_forks(
                cfg,
                ForkSpec {
                    seed: sb,
                    parent: b_idx,
                    az: b_az,
                    len_fp: b_len,
                    depth: cfg.fork_depth.min(3),
                    side_sign: -side,
                    z_floor_fp,
                    z_ceil_fp,
                },
                st,
            );
        }
    }
}

/// Grows a multi-leader broadleaf scaffold skeleton from `settings` and `seed` (module docs).
pub fn grow_scaffold(seed: u64, settings: ScaffoldSettings) -> Skeleton {
    let s = mix64(seed ^ SCAFFOLD_SALT);
    let root_fp = settings.root.map(|v| i64::from(v) * FIXED_ONE + FIXED_HALF);
    let mut st = BuildState::new(root_fp);
    let leaders = usize::from(settings.leaders.clamp(1, 6));
    let attaches = grow_bole(s, settings, root_fp, leaders, &mut st);
    let phase = (hash3(s, [0, 0, 11]) & 0xFF) as i32;

    for (rank, &(az_z, attach_node)) in attaches.iter().enumerate() {
        grow_leader_branch(
            seed,
            settings,
            root_fp,
            rank,
            leaders,
            az_z,
            attach_node,
            phase,
            &mut st,
        );
    }

    let snapped = st.snapped;
    let mut skel = Skeleton {
        nodes: st.nodes,
        end: GrowEnd::Exhausted,
        rounds: leaders as u32,
    };
    let base_tip = settings.pipe_tip.max(1);
    // Snapped lopped limb stubs keep a wider cross-section (`>= 2.5` voxels) so `WoodDetail`
    // with `open_ends: true` exposes clear concentric heartwood/sapwood rings at cut ends.
    let snap_tip = (5 * FIXED_ONE / 2).max(base_tip * 2);
    skel.radii_by(|i| {
        if snapped[i as usize] {
            snap_tip
        } else {
            base_tip
        }
    });
    if settings.trunk_cap > 0 {
        let cur = skel.nodes[0].radius.max(FIXED_ONE);
        if cur < settings.trunk_cap {
            let extra = i128::from(settings.trunk_cap - cur);
            let cur128 = i128::from(cur);
            for (i, n) in skel.nodes.iter_mut().enumerate() {
                // Quadratic taper `r + (trunk_cap - cur) * (r / cur)^2`: keeps the primary
                // bole monumental at `trunk_cap` and main leaders stout while outer sub-boughs
                // and twigs stay slender and fast to rasterise.
                let r128 = i128::from(n.radius);
                let boost = extra * r128 * r128 / (cur128 * cur128);
                let scaled = (r128 + boost) as i64;
                n.radius = if snapped[i] {
                    scaled.max(snap_tip).min(settings.trunk_cap)
                } else {
                    scaled.min(settings.trunk_cap)
                };
            }
        } else {
            skel.cap_root(settings.trunk_cap);
        }
    }
    skel
}

/// Tilts `skel` about its root fulcrum by `tilt_steps` (`1/256`ths of a turn, e.g. `53` ≈ `75 deg`)
/// toward azimuth `dir_q8`, clamps all limb nodes strictly at or above `ground_z`, and attaches a
/// 17-spoke radial basal root-plate disc at the lifted fulcrum (Plan 0199 `Habit::Uprooted`).
pub fn uproot_skeleton(
    skel: &Skeleton,
    seed: u64,
    dir_q8: u8,
    tilt_steps: i32,
    ground_z: i32,
    plate_radius: u32,
) -> Skeleton {
    if skel.nodes.is_empty() {
        return skel.clone();
    }
    let s = mix64(seed ^ UPROOT_SALT);
    let root0 = skel.nodes[0].pos.0;
    let [dx, dy] = dir256(i32::from(dir_q8));
    // Perpendicular horizontal axis `p = (-dy, dx)` around which the trunk topples.
    let [cos_t, sin_t] = dir256(tilt_steps.clamp(16, 64));
    let g_fp = i64::from(ground_z) * FIXED_ONE + FIXED_HALF;
    let lift_fp = i64::from(plate_radius.clamp(3, 14) / 2) * FIXED_ONE;

    let mut nodes: Vec<Node> = Vec::with_capacity(skel.nodes.len() + 34);
    for (i, n) in skel.nodes.iter().enumerate() {
        let rx = n.pos.0[0] - root0[0];
        let ry = n.pos.0[1] - root0[1];
        let rz = n.pos.0[2] - root0[2];
        // Decompose horizontal offset into along-fall `u` and transverse `v`.
        let u = (rx * dx + ry * dy) / TRIG_ONE;
        let v = (-rx * dy + ry * dx) / TRIG_ONE;
        // Rotate `(u, rz)` by `tilt_steps`: `+z` tilts toward `+u` (fall direction).
        let u2 = (u * cos_t + rz * sin_t) / TRIG_ONE;
        let z2 = (-u * sin_t + rz * cos_t) / TRIG_ONE;
        let wx = root0[0] + (u2 * dx - v * dy) / TRIG_ONE;
        let wy = root0[1] + (u2 * dy + v * dx) / TRIG_ONE;
        let min_z = g_fp + n.radius.max(FIXED_ONE);
        let wz = if i == 0 {
            (root0[2] + lift_fp).max(min_z)
        } else {
            (root0[2] + lift_fp + z2).max(min_z)
        };
        nodes.push(Node {
            pos: Fixed3([wx, wy, wz]),
            parent: n.parent,
            radius: n.radius,
        });
    }

    // Attach a 17-spoke radial root-plate disc perpendicular to the tilted trunk axis at node 0.
    let base_pos = nodes[0].pos.0;
    let base_r = nodes[0].radius.max(2 * FIXED_ONE);
    let pr_fp = i64::from(plate_radius.clamp(4, 24)) * FIXED_ONE;
    let spokes = 17i32;
    for k in 0..spokes {
        let hk = hash3(s, [k, 0, 7]);
        let ang = (k * 256 / spokes + pick_range(hk, -4, 4) as i32).rem_euclid(256);
        let [ca, sa] = dir256(ang);
        let spoke_len = pr_fp * (72 + pick_range(hk >> 8, 0, 36)) / 100;
        // Disc plane: spanned by transverse `(-dy, dx, 0)` and tilted-up `(-cos_t*dx, -cos_t*dy, sin_t)`.
        // Slightly behind the fulcrum (`-u` side) so the root plate sits cleanly behind the butt.
        let back = -FIXED_ONE;
        let in_v = spoke_len * ca / TRIG_ONE;
        let in_w = spoke_len * sa / TRIG_ONE;
        let u_off = back - in_w * cos_t / TRIG_ONE;
        let z_off = in_w * sin_t / TRIG_ONE;
        let mid_r = (base_r * 55 / 100).max(FIXED_ONE);
        let tip_r = (base_r * 30 / 100).max(FIXED_ONE);
        let mut parent = 0u32;
        for (step, rad) in [(128i64, mid_r), (256i64, tip_r)] {
            let su = u_off * step / 256;
            let sv = in_v * step / 256;
            let sz = z_off * step / 256;
            let sx = base_pos[0] + (su * dx - sv * dy) / TRIG_ONE;
            let sy = base_pos[1] + (su * dy + sv * dx) / TRIG_ONE;
            let wz = (base_pos[2] + sz).max(g_fp + rad);
            let idx = nodes.len() as u32;
            nodes.push(Node {
                pos: Fixed3([sx, sy, wz]),
                parent: Some(parent),
                radius: rad,
            });
            parent = idx;
        }
    }

    Skeleton {
        nodes,
        end: skel.end,
        rounds: skel.rounds,
    }
}
