//! Deterministic fixed-point conifer skeleton generators (Plan 0188).
//!
//! Provides two pure integer / fixed-point architectures (`i64`/`i128` + [`isqrt`], zero
//! floating point, bit-identical across platforms):
//! - [`grow_conifer`]: monopodial spruces, firs and slender alpine conifers with dense
//!   irregularly staggered whorls, catenary lower/mid bough droop with upturned tips, sharply
//!   upward-angled apical spire shoots, forward-angled V-chevron herringbone lateral branchlets
//!   and pipe-model radii.
//! - [`grow_pine_scaffold`]: gnarled mature Ponderosa / Scots pines, old-growth giant conifers
//!   and windswept bristlecone / pinyon pines with sinuous leaning trunks, optional co-dominant
//!   forked leaders, bare snapped lower dead bark stubs, asymmetric crooked ascending scaffold
//!   limbs and upturned candelabra sub-boughs.

use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3, isqrt};
use crate::grow::{GrowEnd, Node, Pipe, Skeleton};
use crate::hash::{hash3, mix64};

const CONIFER_SALT: u64 = 0xC041_FE20_0000_0001;
const PINE_SALT: u64 = 0xC041_FE20_0000_0002;
const TRIG_ONE: i64 = 4096;

/// First-quadrant cosine table for `256` angular steps (`0..=64` = `0..=90 deg`), scaled by
/// [`TRIG_ONE`] (`4096`).
const COS_Q12: [i32; 65] = [
    4096, 4095, 4091, 4085, 4076, 4065, 4052, 4036, 4017, 3996, 3973, 3948, 3920, 3889, 3857, 3822,
    3784, 3745, 3703, 3659, 3612, 3564, 3513, 3461, 3406, 3349, 3290, 3229, 3166, 3102, 3035, 2967,
    2896, 2824, 2751, 2675, 2598, 2520, 2440, 2359, 2276, 2191, 2106, 2019, 1931, 1842, 1751, 1660,
    1567, 1474, 1380, 1285, 1189, 1092, 995, 897, 799, 700, 601, 501, 401, 301, 201, 101, 0,
];

/// `(cos, sin)` in `[-4096, 4096]` for `angle` in `1/256`ths of a full turn.
pub(crate) fn dir256(angle: i32) -> [i64; 2] {
    let a = angle.rem_euclid(256) as usize;
    let cos = match a {
        0..=64 => COS_Q12[a],
        65..=128 => -COS_Q12[128 - a],
        129..=192 => -COS_Q12[a - 128],
        _ => COS_Q12[256 - a],
    };
    let s = (a + 192) & 255;
    let sin = match s {
        0..=64 => COS_Q12[s],
        65..=128 => -COS_Q12[128 - s],
        129..=192 => -COS_Q12[s - 128],
        _ => COS_Q12[256 - s],
    };
    [i64::from(cos), i64::from(sin)]
}

/// Nearest `angle` in `0..256` (`1/256`ths of a full turn) to horizontal vector `[dx, dy]`.
fn angle256(dx: i64, dy: i64) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let mut best_a = 0i32;
    let mut best_dot = i64::MIN;
    for a in 0..256i32 {
        let [c, s] = dir256(a);
        let d = dx * c + dy * s;
        if d > best_dot {
            best_dot = d;
            best_a = a;
        }
    }
    best_a
}

/// Shortest signed angular delta `b - a` in `[-128, 127]` (`1/256`ths of a turn).
fn ang_diff256(a: i32, b: i32) -> i32 {
    let d = (b - a).rem_euclid(256);
    if d >= 128 { d - 256 } else { d }
}

/// Parameters for [`grow_conifer`], lengths in voxels except fixed-point fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConiferSettings {
    /// Root voxel whose centre the leader starts from.
    pub root: [i32; 3],
    /// Total leader height in voxels.
    pub height: u32,
    /// Lowest whorl height above `root[2]`, in voxels.
    pub crown_start: u32,
    /// Widest outer bough reach, in voxels.
    pub base_radius: u32,
    /// Number of radial branch tiers along the crown.
    pub whorls: u32,
    /// Inclusive branch count range per whorl (e.g. `(5, 7)`).
    pub branches_per_whorl: (u8, u8),
    /// Mid-bough downward sweep in `1/256`ths of bough length (positive droops down).
    pub droop_q8: i32,
    /// Outer-tip upward curl in `1/256`ths of bough length (positive curls up).
    pub upturn_q8: i32,
    /// Crown taper exponent in `1/256`ths (`256` = linear cone, `< 200` = broad/flat-topped pine,
    /// `> 280` = narrow alpine spire).
    pub profile_exp_q8: u16,
    /// Total XY leader drift from root to apex, in voxels (wind-bent conifers).
    pub leader_lean: [i32; 2],
    /// Lateral herringbone sub-bough pairs per primary bough.
    pub twig_pairs: u8,
    /// Maximum root radius in fixed point (`0` = uncapped).
    pub trunk_cap: i64,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
}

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
    /// Whether the trunk splits into a stout co-dominant crooked secondary leader.
    pub fork_leader: bool,
    /// Minimum vertical height above `root[2]` that stays strictly straight/clean for ground
    /// footing columns, in voxels.
    pub base_straight: u32,
    /// Maximum root radius in fixed point (`0` = uncapped).
    pub trunk_cap: i64,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
}

/// Integer crown taper `f(u)` in `0..=256` for normalized distance from apex `u` in `0..=256`
/// and exponent `exp_q8` in `1/256`ths (`64` ≈ `u^0.25`, `128` ≈ `u^0.5`, `256` = `u`,
/// `512` = `u^2`), piecewise-linear between exact integer roots and squares.
fn eval_profile(u_q8: i64, exp_q8: u16) -> i64 {
    let u = u_q8.clamp(0, 256) as u128;
    let p050 = isqrt(u * 256) as i64;
    let p025 = isqrt((p050 as u128) * 256) as i64;
    let p100 = u as i64;
    let p200 = ((u * u) / 256) as i64;
    let e = i64::from(exp_q8);
    let val = if e <= 64 {
        p025 + (256 - p025) * (64 - e) / 64
    } else if e <= 128 {
        p025 + (p050 - p025) * (e - 64) / 64
    } else if e <= 256 {
        p050 + (p100 - p050) * (e - 128) / 128
    } else if e <= 512 {
        p100 + (p200 - p100) * (e - 256) / 256
    } else {
        let p400 = (i128::from(p200) * i128::from(p200) / 256) as i64;
        let t = (e - 512).min(512);
        p200 + (p400 - p200) * t / 512
    };
    val.clamp(0, 256)
}

/// Vertical offset along a primary bough of fixed-point length `len_fp` at parameter `t_q8` in
/// `0..=256`: continuously blends downward mid-bough droop (`droop_q8 > 0`) through horizontal
/// (`0`) into upward apical shoot climb (`droop_q8 < 0`), plus outer-tip upward curl
/// (`upturn_q8`). Continuous across `droop_q8 == 0` so upper conifer crowns never pinch.
fn bough_dz_fp(len_fp: i64, t_q8: i64, droop_q8: i32, upturn_q8: i32) -> i64 {
    let f_droop = t_q8 * (384 - t_q8) / 256;
    let f_climb = t_q8 * (224 + t_q8 / 8) / 256;
    let f_up = if t_q8 <= 128 {
        0
    } else {
        (t_q8 - 128) * (t_q8 - 128) / 128
    };
    let droop_term = -i128::from(droop_q8.max(0)) * i128::from(len_fp) * i128::from(f_droop);
    let lift_q8 = (-droop_q8).max(0);
    let climb_term = i128::from(lift_q8) * i128::from(len_fp) * i128::from(f_climb);
    // Keep outer-tip upturn continuous at `droop_q8 == 0`, tapering it down smoothly as steep
    // apical shoots climb (`lift_q8 -> 256`).
    let eff_up = i128::from(upturn_q8) * i128::from((256 - lift_q8 * 3 / 4).max(64)) / 256;
    let up_term = eff_up * i128::from(len_fp) * i128::from(f_up);
    ((droop_term + climb_term + up_term) / (256 * 256)) as i64
}

fn pick_range(h: u64, lo: i64, hi: i64) -> i64 {
    if hi <= lo {
        return lo;
    }
    lo + (h % (hi - lo + 1) as u64) as i64
}

fn finish_skeleton(nodes: Vec<Node>, rounds: u32, pipe_tip: i64, trunk_cap: i64) -> Skeleton {
    let mut skel = Skeleton {
        nodes,
        end: GrowEnd::Exhausted,
        rounds,
    };
    skel.radii(Pipe {
        tip: pipe_tip.max(1),
    });
    if trunk_cap > 0 {
        skel.cap_root(trunk_cap);
    }
    skel
}

/// Appends the monopodial / wind-bent leader chain from root to apex and returns `(whorl_zs,
/// whorl_leader_nodes)` in ascending height order, with slight natural vertical jitter on
/// interior whorls so tiers never read as evenly spaced ruler lines.
fn grow_leader(
    s: u64,
    settings: ConiferSettings,
    root_fp: [i64; 3],
    crown_start: i64,
    crown_span: i64,
    nodes: &mut Vec<Node>,
) -> (Vec<i64>, Vec<u32>) {
    let h = i64::from(settings.height);
    let max_span_whorls = (h - crown_start + 1).max(1);
    let raw_whorls = i64::from(settings.whorls).min(max_span_whorls);
    // Keep only 1..=3 voxels of needle-clad spire above the top shoot whorl so the crown never
    // ends in a bare vertical pole.
    let apical_margin = if raw_whorls == 0 {
        0
    } else {
        (crown_span / (raw_whorls * 2 + 4))
            .clamp(1, 3)
            .min(crown_span / 2)
    };
    let crown_top = (h - apical_margin).max(crown_start);
    let eff_whorls = raw_whorls.min((crown_top - crown_start + 1).max(0)) as u32;

    let mut whorl_zs: Vec<i64> = Vec::with_capacity(eff_whorls as usize);
    if eff_whorls == 1 {
        whorl_zs.push((crown_start + crown_top) / 2);
    } else if eff_whorls > 1 {
        let span = crown_top - crown_start;
        let step = span / i64::from(eff_whorls - 1);
        let max_jit = (step / 4).min(2);
        for w in 0..eff_whorls {
            let base_z = crown_start + span * i64::from(w) / i64::from(eff_whorls - 1);
            let jit = if w == 0 || w + 1 == eff_whorls || max_jit == 0 {
                0
            } else {
                pick_range(hash3(s, [w as i32, 0, 9]), -max_jit, max_jit)
            };
            whorl_zs.push((base_z + jit).clamp(crown_start, crown_top));
        }
    }
    whorl_zs.sort_unstable();
    whorl_zs.dedup();

    let leader_step = (h / 24).clamp(4, 10);
    let mut leader_zs: Vec<i64> = Vec::new();
    let mut z = leader_step;
    while z < h {
        leader_zs.push(z);
        z += leader_step;
    }
    leader_zs.extend_from_slice(&whorl_zs);
    leader_zs.push(h);
    leader_zs.retain(|&v| v > 0 && v <= h);
    leader_zs.sort_unstable();
    leader_zs.dedup();

    let sway_dir = dir256((hash3(s, [0, 0, 1]) & 0xFF) as i32);
    let sway_amp_fp = if h >= 40 {
        pick_range(hash3(s, [0, 0, 2]), 0, 2 * FIXED_ONE)
    } else {
        0
    };

    let mut whorl_leader_nodes: Vec<u32> = Vec::with_capacity(whorl_zs.len());
    let mut next_whorl = 0usize;
    let mut prev_leader = 0u32;
    for &lz in &leader_zs {
        let t_q8 = lz * 256 / h;
        // Blend linear + quadratic lean so the base leaves the ground nearly vertical (clean
        // footing) and leans smoothly into the crown.
        let lf_q8 = (t_q8 * 96 + (t_q8 * t_q8 / 256) * 160) / 256;
        let arch_q8 = 4 * t_q8 * (256 - t_q8) / 256;
        let sway = sway_amp_fp * arch_q8 / 256;
        let x = root_fp[0]
            + i64::from(settings.leader_lean[0]) * FIXED_ONE * lf_q8 / 256
            + sway_dir[0] * sway / TRIG_ONE;
        let y = root_fp[1]
            + i64::from(settings.leader_lean[1]) * FIXED_ONE * lf_q8 / 256
            + sway_dir[1] * sway / TRIG_ONE;
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3([x, y, root_fp[2] + lz * FIXED_ONE]),
            parent: Some(prev_leader),
            radius: 0,
        });
        prev_leader = idx;
        while next_whorl < whorl_zs.len() && whorl_zs[next_whorl] == lz {
            whorl_leader_nodes.push(idx);
            next_whorl += 1;
        }
    }
    (whorl_zs, whorl_leader_nodes)
}

struct BoughSpec {
    whorl: usize,
    branch: u32,
    attach_idx: u32,
    az: i32,
    branch_len: i64,
    eff_droop: i32,
    hb: u64,
}

/// Appends one primary bough (drooping mid-bough + upturned outer tip, or sharply ascending
/// apical shoot) and its forward-angled V-chevron herringbone lateral branchlets.
fn grow_bough(s: u64, settings: ConiferSettings, spec: BoughSpec, nodes: &mut Vec<Node>) {
    let BoughSpec {
        whorl: w,
        branch: b,
        attach_idx,
        az,
        branch_len,
        eff_droop,
        hb,
    } = spec;
    let attach_pos = nodes[attach_idx as usize].pos.0;
    let dir = dir256(az);
    let perp = [-dir[1], dir[0]];
    let branch_len_fp = branch_len * FIXED_ONE;
    let segs = if branch_len < 10 {
        2usize
    } else {
        (branch_len / 5).clamp(3, 8) as usize
    };
    let sway_sign = if (hb >> 16) & 1 == 0 { 1i64 } else { -1i64 };
    let bough_sway_fp = if branch_len >= 12 {
        sway_sign * pick_range(hash3(s, [w as i32, b as i32, 5]), 0, FIXED_ONE * 3 / 2)
    } else {
        0
    };

    let mut bough_nodes: Vec<u32> = Vec::with_capacity(segs);
    let mut parent = attach_idx;
    for k in 1..=segs {
        let t_q8 = (k as i64) * 256 / (segs as i64);
        let dist_fp = branch_len_fp * t_q8 / 256;
        let dz_fp = bough_dz_fp(branch_len_fp, t_q8, eff_droop, settings.upturn_q8);
        let lat_fp = bough_sway_fp * (4 * t_q8 * (256 - t_q8) / 256) / 256;
        let pos = [
            attach_pos[0] + (dir[0] * dist_fp + perp[0] * lat_fp) / TRIG_ONE,
            attach_pos[1] + (dir[1] * dist_fp + perp[1] * lat_fp) / TRIG_ONE,
            attach_pos[2] + dz_fp,
        ];
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(parent),
            radius: 0,
        });
        bough_nodes.push(idx);
        parent = idx;
    }

    if settings.twig_pairs == 0 || branch_len < 5 || segs < 2 {
        return;
    }
    let pairs = usize::from(settings.twig_pairs)
        .min((branch_len as usize) / 4)
        .min(segs - 1)
        .max(1);
    for p in 0..pairs {
        let slot = if pairs == 1 {
            (segs - 1) / 2
        } else {
            let lo_s = usize::from(segs >= 5);
            let hi_s = segs - 2;
            lo_s + p * (hi_s - lo_s) / (pairs - 1)
        };
        let t_attach = bough_nodes[slot];
        let t_pos = nodes[t_attach as usize].pos.0;
        let frac_q8 = if pairs <= 1 {
            128i64
        } else {
            (p as i64) * 256 / ((pairs - 1) as i64)
        };
        // Taper lateral branchlets from broad inner/mid chevron fronds (`44%`) to a fine
        // pointed tip (`20%`) so every bough forms a feathery triangle.
        let twig_pct = 44 - frac_q8 * 24 / 256;
        let twig_len = (branch_len * twig_pct / 100).clamp(2, (branch_len * 9 / 20).max(2));
        let twig_len_fp = twig_len * FIXED_ONE;

        for side in [-1i32, 1i32] {
            let ht = hash3(s, [w as i32, (b as i32) * 16 + (p as i32) * 2 + side, 6]);
            // Forward-swept V-chevron angle (`±28..±36` steps ≈ `39..51 deg`).
            let ang_off = side * (31 + pick_range(ht, -4, 5) as i32);
            let t_dir = dir256(az + ang_off);
            let t_dz_fp = if eff_droop < 0 {
                // Upward apical lateral shoots also climb skyward.
                (-i64::from(eff_droop) * twig_len_fp / 256).clamp(FIXED_HALF, 3 * FIXED_ONE)
            } else {
                (i64::from(settings.upturn_q8) * twig_len_fp / (256 * 3))
                    .clamp(-FIXED_ONE, 2 * FIXED_ONE)
            };
            let t_segs = if twig_len >= 10 { 2usize } else { 1usize };
            let mut tp = t_attach;
            for ts in 1..=t_segs {
                let ft = (ts as i64) * 256 / (t_segs as i64);
                let d_fp = twig_len_fp * ft / 256;
                let pos = [
                    t_pos[0] + t_dir[0] * d_fp / TRIG_ONE,
                    t_pos[1] + t_dir[1] * d_fp / TRIG_ONE,
                    t_pos[2] + t_dz_fp * ft / 256,
                ];
                let idx = nodes.len() as u32;
                nodes.push(Node {
                    pos: Fixed3(pos),
                    parent: Some(tp),
                    radius: 0,
                });
                tp = idx;
            }
        }
    }
}

/// Grows a deterministic whorled conifer [`Skeleton`] from `seed` and `settings`, with pipe
/// radii already computed and capped at `settings.trunk_cap`.
pub fn grow_conifer(seed: u64, settings: ConiferSettings) -> Skeleton {
    let root_fp = settings.root.map(|v| i64::from(v) * FIXED_ONE + FIXED_HALF);
    let mut nodes = vec![Node {
        pos: Fixed3(root_fp),
        parent: None,
        radius: 0,
    }];
    if settings.height == 0 {
        return finish_skeleton(nodes, 0, settings.pipe_tip, settings.trunk_cap);
    }

    let s = mix64(seed ^ CONIFER_SALT);
    let h = i64::from(settings.height);
    let crown_start = i64::from(settings.crown_start).clamp(1, (h - 1).max(1));
    let crown_span = (h - crown_start).max(1);
    let (whorl_zs, whorl_leader_nodes) =
        grow_leader(s, settings, root_fp, crown_start, crown_span, &mut nodes);

    let whorls = whorl_zs.len() as u32;
    let base_az = (hash3(s, [0, 1, 0]) & 0xFF) as i32;
    let b_lo = settings.branches_per_whorl.0.max(1);
    let b_hi = settings.branches_per_whorl.1.max(b_lo);
    let base_r = i64::from(settings.base_radius);

    for (w, &attach_idx) in whorl_leader_nodes.iter().enumerate() {
        let wz = whorl_zs[w];
        let u_q8 = ((h - wz) * 256 / crown_span).clamp(1, 256);
        let prof_q8 = eval_profile(u_q8, settings.profile_exp_q8);
        let whorl_r = (base_r * prof_q8 / 256).max(2);

        let raw_count =
            pick_range(hash3(s, [w as i32, 2, 0]), i64::from(b_lo), i64::from(b_hi)) as u32;
        let n_branches = if whorl_r <= 4 {
            raw_count.min(4).max(u32::from(b_lo.min(3)))
        } else if whorl_r <= 8 {
            raw_count.min(5).max(u32::from(b_lo.min(4)))
        } else {
            raw_count
        };

        // Smoothly transition bough pitch from catenary droop in the lower/mid crown through
        // horizontal around ~70% height (`u_q8 = 76`) up to steeply ascending apical spire
        // shoots (`+42 deg`) at the apex, avoiding any pinched neck discontinuity.
        let base_droop = if settings.droop_q8 > 0 {
            if u_q8 >= 76 {
                let t = (u_q8 - 76) * 256 / 180;
                (i64::from(settings.droop_q8) * (48 + 208 * t / 256) / 256) as i32
            } else {
                let top_edge = i64::from(settings.droop_q8) * 48 / 256;
                let s_t = (76 - u_q8) * 256 / 76;
                (top_edge - (top_edge + 224) * s_t / 256) as i32
            }
        } else {
            let low_q8 = if whorls <= 1 {
                256i64
            } else {
                i64::from(whorls - 1 - w as u32) * 256 / i64::from(whorls - 1)
            };
            (i64::from(settings.droop_q8) * (112 + 144 * low_q8 / 256) / 256) as i32
        };
        // Golden-angle phyllotaxis stagger between consecutive whorls (`98 / 256` ≈ `137.8 deg`).
        let whorl_az = base_az + (w as i32) * 98;
        let max_jitter = (256 / (n_branches as i32 * 4)).max(1);
        // Occasionally skip one azimuth on wide lower/mid whorls (`w > 0`, `whorl_r >= 14`)
        // to open organic shaded air notches without pinching the narrow upper spire.
        let skip_slot = if w > 0 && n_branches >= 5 && whorl_r >= 14 {
            let hs = hash3(s, [w as i32, 7, 1]);
            if (hs & 7) < 2 {
                Some(((hs >> 3) % u64::from(n_branches)) as u32)
            } else {
                None
            }
        } else {
            None
        };

        for b in 0..n_branches {
            if skip_slot == Some(b) {
                continue;
            }
            let hb = hash3(s, [w as i32, b as i32, 3]);
            let jitter = pick_range(hb, -i64::from(max_jitter), i64::from(max_jitter)) as i32;
            let az = (whorl_az + (b as i32) * 256 / (n_branches as i32) + jitter).rem_euclid(256);
            // Keep whorl 0 strictly within `<= 108%` of `base_radius` so footing-floor bounds
            // remain exact; upper whorls get wide natural length asymmetry (`70..=122%`).
            let len_pct = if w == 0 {
                pick_range(hash3(s, [w as i32, b as i32, 4]), 82, 108)
            } else {
                let raw = pick_range(hash3(s, [w as i32, b as i32, 4]), 70, 122);
                if (hb >> 24) & 7 == 0 && whorl_r >= 10 {
                    raw * 72 / 100
                } else {
                    raw
                }
            };
            let branch_len = (whorl_r * len_pct / 100).max(2);
            // Subtle per-branch vertical pitch variation on upper/mid whorls so adjacent boughs
            // step organically instead of forming a flat disc.
            let pitch_jit = if w == 0 || base_droop <= 0 {
                0
            } else {
                pick_range(hash3(s, [w as i32, b as i32, 8]), -18, 18) as i32
            };
            let eff_droop = if base_droop > 0 {
                (base_droop + pitch_jit).max((settings.droop_q8 / 3).max(8))
            } else {
                base_droop
            };
            grow_bough(
                s,
                settings,
                BoughSpec {
                    whorl: w,
                    branch: b,
                    attach_idx,
                    az,
                    branch_len,
                    eff_droop,
                    hb,
                },
                &mut nodes,
            );
        }
    }

    finish_skeleton(nodes, whorls, settings.pipe_tip, settings.trunk_cap)
}

/// Evaluates the sinuous, wind-leaning trunk offset `[dx_fp, dy_fp]` at height `lz` over `h`,
/// holding `[0, 0]` cleanly through `base_straight` so footing columns stay pure vertical bark.
fn pine_trunk_offset_fp(
    lz: i64,
    h: i64,
    base_straight: i64,
    lean: [i32; 2],
    crook_amp_fp: i64,
    crook_dir: [i64; 2],
) -> [i64; 2] {
    if lz <= base_straight || h <= base_straight {
        return [0, 0];
    }
    let span = (h - base_straight).max(1);
    let t_q8 = ((lz - base_straight) * 256 / span).clamp(0, 256);
    // Smooth ramp from 0 slope at `base_straight` into full lean in the crown.
    let lf_q8 = (t_q8 * 64 + (t_q8 * t_q8 / 256) * 192) / 256;
    let arch1 = dir256((t_q8 / 2) as i32)[1]; // sin(pi * t) in [0, 4096]
    let arch2 = dir256(t_q8 as i32)[1]; // sin(2*pi * t) in [-4096, 4096]
    let perp = [-crook_dir[1], crook_dir[0]];
    let c1 = crook_amp_fp * arch1 / TRIG_ONE;
    let c2 = (crook_amp_fp * 5 / 8) * arch2 / TRIG_ONE;
    [
        i64::from(lean[0]) * FIXED_ONE * lf_q8 / 256
            + (crook_dir[0] * c1 + perp[0] * c2) / TRIG_ONE,
        i64::from(lean[1]) * FIXED_ONE * lf_q8 / 256
            + (crook_dir[1] * c1 + perp[1] * c2) / TRIG_ONE,
    ]
}

/// Appends an upturned 2..=3 shoot candelabra foliage spray at the end of a pine limb/sub-limb.
fn grow_candelabra(s: u64, tag: i32, tip_idx: u32, az: i32, shoot_len: i64, nodes: &mut Vec<Node>) {
    let base = nodes[tip_idx as usize].pos.0;
    let len = shoot_len.clamp(2, 7);
    let len_fp = len * FIXED_ONE;
    let count = if len >= 4 { 3i32 } else { 2i32 };
    for c in 0..count {
        let hc = hash3(s, [tag, c, 31]);
        let spread = if count == 3 {
            (c - 1) * 34 + pick_range(hc, -6, 6) as i32
        } else {
            (if c == 0 { -26 } else { 26 }) + pick_range(hc, -6, 6) as i32
        };
        let d = dir256(az + spread);
        let sl = (len_fp * pick_range(hc >> 8, 78, 112) / 100).max(2 * FIXED_ONE);
        let lift = sl * pick_range(hc >> 16, 45, 115) / 256;
        let pos = [
            base[0] + d[0] * sl / TRIG_ONE,
            base[1] + d[1] * sl / TRIG_ONE,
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

/// Appends one crooked gnarled pine scaffold limb with organic elbow bends, upturned outer
/// sweep, forked ascending secondary sub-limbs and upturned candelabra terminal shoots.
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
    let segs = if limb_len < 10 {
        2usize
    } else {
        (limb_len / 7).clamp(3, 6) as usize
    };
    let hl = hash3(s, [tag, 1, 21]);
    let elbow_sign = if (hl & 1) == 0 { 1i64 } else { -1i64 };
    let elbow_amp_fp = elbow_sign * (len_fp * pick_range(hl >> 2, 10, 22) / 100);
    // Outer half always curls skyward (`+48..+110` Q8) like Ponderosa / bristlecone limbs.
    let upturn_q8 = pick_range(hl >> 10, 56, 112);

    let mut limb_nodes = Vec::with_capacity(segs);
    let mut parent = attach_idx;
    for k in 1..=segs {
        let t_q8 = (k as i64) * 256 / (segs as i64);
        let dist_fp = len_fp * t_q8 / 256;
        // S-shaped horizontal elbow bend along the crooked limb.
        let elbow_wave = dir256((t_q8 * 3 / 4) as i32)[1];
        let lat_fp = elbow_amp_fp * elbow_wave / TRIG_ONE;
        let base_dz = i128::from(pitch_q8) * i128::from(dist_fp) / 256;
        let curl_f = if t_q8 <= 96 {
            0
        } else {
            (t_q8 - 96) * (t_q8 - 96) / 160
        };
        let up_dz = i128::from(upturn_q8) * i128::from(len_fp) * i128::from(curl_f) / (256 * 256);
        let z = (attach_pos[2] + (base_dz + up_dz) as i64).max(min_z_fp);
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

    // Upturned candelabra shoots at the primary limb tip.
    let tip_shoot = (limb_len / 6).clamp(2, 6);
    if limb_len >= 7 {
        grow_candelabra(s, tag * 16 + 15, parent, az, tip_shoot, nodes);
    }

    if forks == 0 || limb_len < 8 || segs < 2 {
        return;
    }
    let n_forks = usize::from(forks).min(segs - 1).max(1);
    for f in 0..n_forks {
        // Attach secondary forks on the outer 60% of the limb so the inner crooked red-bark
        // scaffold remains cleanly visible underneath the billowing needle clouds.
        let lo_s = (segs / 3).min(segs - 2);
        let hi_s = segs - 2;
        let slot = if n_forks == 1 {
            hi_s
        } else {
            lo_s + f * (hi_s - lo_s) / (n_forks - 1)
        };
        let f_attach = limb_nodes[slot];
        let f_pos = nodes[f_attach as usize].pos.0;
        let sub_pct = 54 - (f as i64) * 10;
        let sub_len = (limb_len * sub_pct / 100).clamp(3, (limb_len * 3 / 5).max(3));
        let sub_len_fp = sub_len * FIXED_ONE;

        for side in [-1i32, 1i32] {
            let hf = hash3(s, [tag, (f as i32) * 4 + side, 23]);
            // Skip ~12% of one side on multi-fork limbs for natural gnarled asymmetry.
            if n_forks >= 2 && (hf & 7) == 0 {
                continue;
            }
            let ang = az + side * (26 + pick_range(hf >> 3, 0, 18) as i32);
            let sdir = dir256(ang);
            let s_pitch = pick_range(hf >> 10, 48, 128);
            let sub_segs = if sub_len >= 12 { 2usize } else { 1usize };
            let mut sp = f_attach;
            for sk in 1..=sub_segs {
                let ft = (sk as i64) * 256 / (sub_segs as i64);
                let d_fp = sub_len_fp * ft / 256;
                let dz_fp = (s_pitch * d_fp / 256) + (sub_len_fp * ft * ft / (256 * 256 * 5));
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
            if sub_len >= 7 {
                grow_candelabra(
                    s,
                    tag * 16 + (f as i32) * 3 + usize::from(side > 0) as i32,
                    sp,
                    ang,
                    (sub_len / 3).clamp(2, 6),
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

/// Appends the main sinuous trunk chain from root to `h`, returning `(lz, node_idx)` pairs.
fn grow_pine_trunk(
    s: u64,
    settings: PineScaffoldSettings,
    root_fp: [i64; 3],
    crown_start: i64,
    base_straight: i64,
    nodes: &mut Vec<Node>,
) -> Vec<(i64, u32)> {
    let h = i64::from(settings.height);
    let crook_dir = dir256((hash3(s, [0, 0, 1]) & 0xFF) as i32);
    let crook_amp_fp = i64::from(settings.trunk_crook) * FIXED_ONE;
    let step_z = (h / 20).clamp(3, 10);
    let mut trunk_zs = Vec::new();
    let mut z = step_z;
    while z < h {
        trunk_zs.push(z);
        z += step_z;
    }
    trunk_zs.push(base_straight);
    trunk_zs.push(crown_start);
    trunk_zs.push(h);
    trunk_zs.retain(|&v| v > 0 && v <= h);
    trunk_zs.sort_unstable();
    trunk_zs.dedup();

    let mut trunk_nodes: Vec<(i64, u32)> = Vec::with_capacity(trunk_zs.len() + 1);
    trunk_nodes.push((0, 0));
    let mut prev = 0u32;
    for &lz in &trunk_zs {
        let [dx, dy] =
            pine_trunk_offset_fp(lz, h, base_straight, settings.lean, crook_amp_fp, crook_dir);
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
    trunk_nodes
}

/// Appends the optional co-dominant crooked secondary leader when `settings.fork_leader` holds,
/// returning its `(lz, node_idx)` pairs.
fn grow_pine_fork(
    s: u64,
    settings: PineScaffoldSettings,
    root_fp: [i64; 3],
    trunk_nodes: &[(i64, u32)],
    wind_az: Option<i32>,
    nodes: &mut Vec<Node>,
) -> Vec<(i64, u32)> {
    let mut fork_nodes: Vec<(i64, u32)> = Vec::new();
    let h = i64::from(settings.height);
    let crown_start = i64::from(settings.crown_start).clamp(2, (h - 2).max(2));
    let crown_span = (h - crown_start).max(1);
    if !settings.fork_leader || crown_span < 14 {
        return fork_nodes;
    }
    let fork_frac = pick_range(hash3(s, [1, 2, 3]), 18, 38);
    let fork_target_z = crown_start + crown_span * fork_frac / 100;
    let Some(&(fz, f_idx)) = trunk_nodes
        .iter()
        .min_by_key(|&&(lz, _)| (lz - fork_target_z).abs())
    else {
        return fork_nodes;
    };
    let fork_top_z = (h * pick_range(hash3(s, [1, 2, 4]), 82, 95) / 100).max(fz + 6);
    let base_f_az = (hash3(s, [1, 2, 5]) & 0xFF) as i32;
    let f_az = if let Some(waz) = wind_az {
        let d = ang_diff256(base_f_az, waz);
        (base_f_az + d * i32::from(settings.wind_bias_q8) / 256).rem_euclid(256)
    } else {
        base_f_az
    };
    let fdir = dir256(f_az);
    let f_reach_fp =
        i64::from(settings.base_radius) * pick_range(hash3(s, [1, 2, 6]), 30, 50) * FIXED_ONE / 100;
    let f_segs = ((fork_top_z - fz) / 8).clamp(3, 7) as usize;
    let f_base = nodes[f_idx as usize].pos.0;
    let mut fp = f_idx;
    for k in 1..=f_segs {
        let t = (k as i64) * 256 / (f_segs as i64);
        let out_q8 = eval_profile(t, 140);
        let lz = fz + (fork_top_z - fz) * (k as i64) / (f_segs as i64);
        let pos = [
            f_base[0] + fdir[0] * (f_reach_fp * out_q8 / 256) / TRIG_ONE,
            f_base[1] + fdir[1] * (f_reach_fp * out_q8 / 256) / TRIG_ONE,
            root_fp[2] + lz * FIXED_ONE,
        ];
        let idx = nodes.len() as u32;
        nodes.push(Node {
            pos: Fixed3(pos),
            parent: Some(fp),
            radius: 0,
        });
        fork_nodes.push((lz, idx));
        fp = idx;
    }
    grow_candelabra(
        s,
        777,
        fp,
        f_az,
        (i64::from(settings.base_radius) / 6).clamp(2, 6),
        nodes,
    );
    fork_nodes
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

    let trunk_nodes = grow_pine_trunk(s, settings, root_fp, crown_start, base_straight, &mut nodes);
    grow_dead_stubs(
        s,
        settings,
        &trunk_nodes,
        crown_start,
        base_straight,
        &mut nodes,
    );
    let fork_nodes = grow_pine_fork(
        s,
        settings,
        root_fp,
        &trunk_nodes,
        has_wind.then_some(wind_az),
        &mut nodes,
    );

    let n_limbs = settings.limbs.max(1);
    let base_az = (hash3(s, [0, 3, 1]) & 0xFF) as i32;
    let base_r = i64::from(settings.base_radius);
    let apical_gap = (crown_span / 16).clamp(1, 5);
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
            pick_range(hi, -(step / 3).max(1), (step / 3).max(1))
        };
        let target_z = (crown_start + (limb_top - crown_start) * frac_q8 / 256 + z_jit)
            .clamp(crown_start, limb_top);

        let use_fork = !fork_nodes.is_empty() && i > n_limbs / 3 && (hi & 3) == 0;
        let attach_idx = if use_fork {
            fork_nodes
                .iter()
                .min_by_key(|&&(lz, _)| (lz - target_z).abs())
                .map(|&(_, idx)| idx)
                .unwrap_or(0)
        } else {
            trunk_nodes
                .iter()
                .min_by_key(|&&(lz, _)| (lz - target_z).abs())
                .map(|&(_, idx)| idx)
                .unwrap_or(0)
        };
        let az_raw =
            (base_az + (i as i32) * 98 + pick_range(hi >> 8, -16, 16) as i32).rem_euclid(256);
        let az = if has_wind {
            let d = ang_diff256(az_raw, wind_az);
            (az_raw + d * i32::from(settings.wind_bias_q8) / 384).rem_euclid(256)
        } else {
            az_raw
        };

        let attach_z = (nodes[attach_idx as usize].pos.0[2] - root_fp[2]) / FIXED_ONE;
        let u_q8 = ((h - attach_z) * 256 / crown_span).clamp(16, 256);
        let prof_q8 = eval_profile(u_q8, settings.profile_exp_q8).max(56);
        let wind_scale = if has_wind {
            let align = dir256(ang_diff256(az, wind_az))[0];
            100 + (align * i64::from(settings.wind_bias_q8) * 32 / (TRIG_ONE * 256))
        } else {
            100
        };
        let len_jit = if i < 2 {
            pick_range(hi >> 16, 82, 108)
        } else {
            pick_range(hi >> 16, 68, 126)
        };
        let mut limb_len = (base_r * prof_q8 / 256) * len_jit / 100 * wind_scale / 100;
        if use_fork {
            limb_len = limb_len * 72 / 100;
        }
        limb_len = limb_len.max(4);

        let up_q8 = 256 - u_q8;
        let pitch_base = i64::from(settings.base_pitch_q8)
            + (i64::from(settings.top_pitch_q8) - i64::from(settings.base_pitch_q8)) * up_q8 / 256;
        let pitch_q8 = (pitch_base + pick_range(hi >> 24, -28, 28)) as i32;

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

    let apex_idx = trunk_nodes.last().map_or(0, |&(_, idx)| idx);
    grow_candelabra(
        s,
        999,
        apex_idx,
        if has_wind { wind_az } else { base_az },
        (base_r / 7).clamp(2, 6),
        &mut nodes,
    );

    finish_skeleton(nodes, n_limbs, settings.pipe_tip, settings.trunk_cap)
}
