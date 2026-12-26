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

pub use super::pine::{PineScaffoldSettings, grow_pine_scaffold};

const CONIFER_SALT: u64 = 0xC041_FE20_0000_0001;
pub(super) const TRIG_ONE: i64 = 4096;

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
pub(super) fn angle256(dx: i64, dy: i64) -> i32 {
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
pub(super) fn ang_diff256(a: i32, b: i32) -> i32 {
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

/// Integer crown taper `f(u)` in `0..=256` for normalized distance from apex `u` in `0..=256`
/// and exponent `exp_q8` in `1/256`ths (`64` ≈ `u^0.25`, `128` ≈ `u^0.5`, `256` = `u`,
/// `512` = `u^2`), piecewise-linear between exact integer roots and squares.
pub(super) fn eval_profile(u_q8: i64, exp_q8: u16) -> i64 {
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

pub(super) fn pick_range(h: u64, lo: i64, hi: i64) -> i64 {
    if hi <= lo {
        return lo;
    }
    lo + (h % (hi - lo + 1) as u64) as i64
}

pub(super) fn finish_skeleton(
    nodes: Vec<Node>,
    rounds: u32,
    pipe_tip: i64,
    trunk_cap: i64,
) -> Skeleton {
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
