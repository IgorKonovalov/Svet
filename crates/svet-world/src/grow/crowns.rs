//! Whole small crowns at a scaffold's tips ([`Tips::Crowns`]): a set of cluster variants grown
//! once, each stamped with its root voxel on a tip, one variant and one z turn per tip by the
//! tip's hash. The tip's radius is its cluster's root radius before the pipe model runs, so
//! a limb thickens through the joint as if the cluster had grown from it.

use std::sync::Arc;

use super::detail::PadStamp;
use super::{Grown, NeedlePads, PineTufts, Skeleton, TipBlobs, voxel_of};
use crate::fixed::{FIXED_ONE, isqrt};
use crate::hash::{hash3, mix64};
use crate::material::MaterialId;
use crate::plant::{rotate_local, z_turn};
use crate::prefab::{Prefab, Turned};

/// A cluster: a small grown crown and its root node's radius (fixed point).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// The grown crown.
    pub grown: Grown,
    /// Its root node's radius, in fixed point.
    pub radius: i64,
}

/// One cluster variant: its shared base prefab and its root voxel in the unrotated frame.
type Variant = (Arc<Prefab>, [i32; 3]);

/// Cluster variants for a scaffold's tips (module docs).
#[derive(Clone, Debug)]
pub struct Crowns {
    /// The seed a tip's hash picks its variant and z turn from.
    pub seed: u64,
    variants: Arc<[Variant]>,
    radii: Arc<[i64]>,
}

/// Where [`Crowns`] put a cluster: the tip's node, the variant, the z turn and the turned
/// prefab's minimum corner in the skeleton's voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrownStamp {
    /// The tip's node index.
    pub node: u32,
    /// The cluster variant stamped.
    pub variant: u32,
    /// Quarter turns about z, `0..=3`.
    pub turn: u8,
    /// The turned prefab's minimum corner, in the skeleton's voxels.
    pub at: [i32; 3],
}

const CROWN_SALT: u64 = 0xC209_0000_0000_0001;

impl Crowns {
    /// The variants `clusters`, held once and read through [`Turned`] views for each z turn.
    ///
    /// # Panics
    ///
    /// When `clusters` is empty.
    pub fn new(seed: u64, clusters: Vec<Cluster>) -> Self {
        assert!(!clusters.is_empty(), "crowns need a cluster");
        let radii = clusters.iter().map(|c| c.radius).collect();
        let variants = clusters
            .into_iter()
            .map(|c| (Arc::new(c.grown.prefab), c.grown.root))
            .collect();
        Self {
            seed,
            variants,
            radii,
        }
    }

    /// The variants held.
    pub fn len(&self) -> usize {
        self.radii.len()
    }

    /// Whether no variant is held.
    pub fn is_empty(&self) -> bool {
        self.radii.is_empty()
    }

    /// The variant and the z turn of node `i`'s cluster.
    pub fn pick(&self, i: u32) -> (u32, u8) {
        let h = hash3(mix64(self.seed ^ CROWN_SALT), [i as i32, 0, 0]);
        ((h % self.radii.len() as u64) as u32, ((h >> 32) & 3) as u8)
    }

    /// Node `i`'s tip radius: its cluster's root radius.
    pub fn radius(&self, i: u32) -> i64 {
        self.radii[self.pick(i).0 as usize]
    }

    /// Variant `v` under `turn`: a zero-copy [`Turned`] view and its root voxel.
    pub fn turned(&self, v: u32, turn: u8) -> (Turned, [i32; 3]) {
        let (base, root) = &self.variants[v as usize];
        let r = z_turn(turn & 3);
        (
            Turned::new(Arc::clone(base), r),
            rotate_local(r, base.size(), *root),
        )
    }

    /// Every tip of `skel` (a node with no child, other than the root) with its cluster
    /// placed root on the tip's voxel, by node index.
    pub fn stamps(&self, skel: &Skeleton) -> Vec<CrownStamp> {
        let kids = skel.children();
        (0..skel.nodes.len())
            .filter(|&i| kids[i] == 0 && skel.nodes[i].parent.is_some())
            .map(|i| {
                let (variant, turn) = self.pick(i as u32);
                let (_, root) = self.turned(variant, turn);
                let c = voxel_of(skel.nodes[i].pos);
                CrownStamp {
                    node: i as u32,
                    variant,
                    turn,
                    at: [0, 1, 2].map(|k| c[k] - root[k]),
                }
            })
            .collect()
    }
}

/// Flat horizontal layered broadleaf foliage plates stamped on outer scaffold tips
/// ([`Tips::Plates`]), preserving open shaded air windows beneath and between tiers
/// (ADR-0141, Plan 0199).
///
/// `palette` follows `[mid, sunlit_top, shaded_underside]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlateClusters {
    /// Seed mixed with each tip index for ruffled scalloped edge jitter and shade picks.
    pub seed: u64,
    /// Horizontal plate semi-radius, in voxels.
    pub radius_xy: u32,
    /// Vertical plate thickness, in voxels (`2..=5` typical; `0` counts as `1`).
    pub thickness_z: u32,
    /// Flatness in `0..=255` (`255` = level flat shelf, `0` = softly domed cushion).
    pub flatness_q8: u8,
    /// Scalloped outer rim roughness (`0..=255`).
    pub roughness: u8,
    /// Minimum local z above skeleton root that carries foliage (`i32::MIN` = all tips).
    pub min_z: i32,
    /// Three-shade leaf rows (`[mid, sunlit_top, shaded_underside]`).
    pub palette: [MaterialId; 3],
}

/// What [`super::rasterize_tips`] and [`super::rasterize_with`] put at a skeleton's tips.
#[derive(Clone, Debug, Default)]
pub enum Tips {
    /// Nothing at the tips.
    #[default]
    None,
    /// A seeded blob on every tip.
    Blobs(TipBlobs),
    /// A whole small crown on every tip.
    Crowns(Crowns),
    /// A directional feathery conifer needle spray on every tip and bough segment.
    Pads(NeedlePads),
    /// A billowing upturned pine-needle tuft cloud on every live scaffold tip.
    Tufts(PineTufts),
    /// Flat horizontal layered broadleaf foliage plates on live scaffold tips.
    Plates(PlateClusters),
}

const PLATE_NOISE_SALT: u64 = 0x91A7_E000_0000_0001;
const PLATE_SHADE_SALT: u64 = 0x91A7_E000_0000_0002;

/// Fast deterministic 2D bilinear integer noise in `[-256, 256]` on cell size `2`.
fn plate_noise_q8(seed: u64, x: i32, y: i32) -> i64 {
    let cx = x.div_euclid(2);
    let cy = y.div_euclid(2);
    let fx = i64::from(x.rem_euclid(2));
    let fy = i64::from(y.rem_euclid(2));
    let sample = |gx: i32, gy: i32| ((hash3(seed, [gx, gy, 0]) & 0x1FF) as i64) - 256;
    let a = sample(cx, cy) + (sample(cx + 1, cy) - sample(cx, cy)) * fx / 2;
    let b = sample(cx, cy + 1) + (sample(cx + 1, cy + 1) - sample(cx, cy + 1)) * fx / 2;
    a + (b - a) * fy / 2
}

/// Builds one 6-connected flat scalloped horizontal foliage plate centred on `tip` and gently
/// elongated along incoming branch direction `d` (fixed point).
fn build_plate_stamp(
    tip: [i32; 3],
    d: [i64; 3],
    tip_index: u32,
    plates: PlateClusters,
) -> PadStamp {
    let r_xy = i64::from(plates.radius_xy.max(2));
    let thick = i64::from(plates.thickness_z.max(1));
    let flat_w = i64::from(plates.flatness_q8);
    let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
    let (ux, uy) = if len_xy > 0 {
        (d[0] * FIXED_ONE / len_xy, d[1] * FIXED_ONE / len_xy)
    } else {
        (FIXED_ONE, 0)
    };
    let n_seed = mix64(plates.seed ^ PLATE_NOISE_SALT ^ u64::from(tip_index));
    let s_seed = mix64(plates.seed ^ PLATE_SHADE_SALT ^ u64::from(tip_index));
    let r_along = (r_xy * 112 / 100).max(r_xy);
    let r_across = (r_xy * 94 / 100).max(2);
    let pad_r = (r_along + 2) as i32;
    let sx = (2 * pad_r + 1) as usize;
    let mut cols: Vec<(i32, i32, bool)> = vec![(0, -1, false); sx * sx];
    let idx2 = |x: i32, y: i32| (x + pad_r) as usize + sx * (y + pad_r) as usize;

    for y in -pad_r..=pad_r {
        for x in -pad_r..=pad_r {
            let fx = i64::from(x) * FIXED_ONE;
            let fy = i64::from(y) * FIXED_ONE;
            let along = (fx * ux + fy * uy) / FIXED_ONE;
            let across = (-fx * uy + fy * ux) / FIXED_ONE;
            // Shift plate slightly forward along branch so wood leads cleanly into the plate.
            let sa = along - FIXED_ONE;
            let da_q8 = sa * 256 / (r_along * FIXED_ONE);
            let dc_q8 = across * 256 / (r_across * FIXED_ONE);
            let r2_q8 = (da_q8 * da_q8 + dc_q8 * dc_q8) / 256;
            let n = plate_noise_q8(n_seed, x, y);
            let edge_jit = n * i64::from(plates.roughness) / 512;
            let limit = 256 + edge_jit;
            if r2_q8 > limit {
                continue;
            }
            let inner_q8 = (limit - r2_q8).clamp(0, 256);
            // Dome crown vs level horizontal shelf profile.
            let dome_top = (thick * isqrt((inner_q8 * 256) as u128) as i64 / 256).max(1);
            let flat_top = if inner_q8 >= 64 {
                thick
            } else {
                (thick * inner_q8 / 64).max(1)
            };
            let h = ((dome_top * (256 - flat_w) + flat_top * flat_w) / 256).max(1);
            // Flat horizontal underside at `z_lo = 0` preserves crisp air windows below.
            let z_lo = 0i32;
            let z_hi = (h - 1).max(0) as i32;
            cols[idx2(x, y)] = (z_lo, z_hi, true);
        }
    }
    cols[idx2(0, 0)] = (0, (thick - 1).max(0) as i32, true);
    extrude_plate_bfs(tip, pad_r, sx, &cols, s_seed, plates.palette)
}

/// 2D interval-overlap BFS extracting the 6-connected plate component attached to `tip`.
fn extrude_plate_bfs(
    tip: [i32; 3],
    pad_r: i32,
    sx: usize,
    cols: &[(i32, i32, bool)],
    s_seed: u64,
    palette: [MaterialId; 3],
) -> PadStamp {
    let idx2 = |x: i32, y: i32| (x + pad_r) as usize + sx * (y + pad_r) as usize;
    let mut reach = vec![false; sx * sx];
    let mut q = std::collections::VecDeque::new();
    reach[idx2(0, 0)] = true;
    q.push_back([0i32, 0]);
    let mut voxels = Vec::with_capacity(sx * sx);
    let mut w_lo = [i32::MAX; 3];
    let mut w_hi = [i32::MIN; 3];
    while let Some([x, y]) = q.pop_front() {
        let (z_lo, z_hi, _) = cols[idx2(x, y)];
        let wx = tip[0] + x;
        let wy = tip[1] + y;
        w_lo[0] = w_lo[0].min(wx);
        w_hi[0] = w_hi[0].max(wx);
        w_lo[1] = w_lo[1].min(wy);
        w_hi[1] = w_hi[1].max(wy);
        w_lo[2] = w_lo[2].min(tip[2] + z_lo);
        w_hi[2] = w_hi[2].max(tip[2] + z_hi);
        for z in z_lo..=z_hi {
            let w = [wx, wy, tip[2] + z];
            let j = (hash3(s_seed, w) & 7) as i32;
            let mat = if z == z_hi && (z_hi > z_lo || j < 5) {
                palette[1]
            } else if z == z_lo && z_hi > z_lo && j < 6 {
                palette[2]
            } else if j == 0 {
                palette[1]
            } else if j == 7 {
                palette[2]
            } else {
                palette[0]
            };
            voxels.push((w, mat));
        }
        for [nx, ny] in [[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]] {
            if nx.abs() <= pad_r && ny.abs() <= pad_r {
                let ni = idx2(nx, ny);
                if !reach[ni] && cols[ni].2 && z_lo <= cols[ni].1 && cols[ni].0 <= z_hi {
                    reach[ni] = true;
                    q.push_back([nx, ny]);
                }
            }
        }
    }
    if voxels.is_empty() {
        return PadStamp {
            lo: tip,
            size: [0, 0, 0],
            voxels,
        };
    }
    PadStamp {
        lo: w_lo,
        size: [0, 1, 2].map(|k| (w_hi[k] - w_lo[k] + 1) as u32),
        voxels,
    }
}

/// Stamps flat horizontal [`PlateClusters`] at every live skeleton tip and outer sub-bough
/// node at or above `root_z + plates.min_z`, keeping lower trunks and primary leader Y-forks
/// visibly exposed while clothing outer shelves with lush layered foliage.
pub(super) fn stamp_plate_clusters(
    skel: &Skeleton,
    kids: &[u32],
    plates: PlateClusters,
    out: &mut Vec<PadStamp>,
) {
    let root_z = skel.nodes.first().map_or(0, |n| voxel_of(n.pos)[2]);
    let root_r = skel
        .nodes
        .first()
        .map_or(FIXED_ONE, |n| n.radius.max(FIXED_ONE));
    let min_world_z = if plates.min_z == i32::MIN {
        i32::MIN
    } else {
        root_z.saturating_add(plates.min_z)
    };
    let outer_plates = PlateClusters {
        radius_xy: (plates.radius_xy * 4 / 5).max(3),
        thickness_z: plates.thickness_z.clamp(2, 4),
        ..plates
    };
    for (i, (node, &k)) in skel.nodes.iter().zip(kids).enumerate() {
        let Some(p) = node.parent else {
            continue;
        };
        let tip = voxel_of(node.pos);
        if tip[2] < min_world_z {
            continue;
        }
        let parent = &skel.nodes[p as usize];
        let d = [0, 1, 2].map(|j| node.pos.0[j] - parent.pos.0[j]);
        if k == 0 {
            out.push(build_plate_stamp(tip, d, i as u32, plates));
            // Add a slightly offset secondary leaf lobe along long outer terminal shoots so
            // horizontal foliage shelves read lush and organic rather than isolated discs.
            let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
            if len_xy >= 6 * FIXED_ONE {
                let mid = [0, 1, 2]
                    .map(|j| ((parent.pos.0[j] + node.pos.0[j]) / 2).div_euclid(FIXED_ONE) as i32);
                if mid[2] >= min_world_z {
                    out.push(build_plate_stamp(
                        mid,
                        d,
                        (i as u32).wrapping_mul(3) ^ 0x51A7,
                        outer_plates,
                    ));
                }
            }
        } else if node.radius * 3 <= root_r {
            // Outer slender fork junction (`r <= root_r / 3`): bridge shelf wood with a compact
            // horizontal plate while keeping stout inner leaders and trunk forks clean.
            out.push(build_plate_stamp(
                tip,
                d,
                (i as u32).wrapping_mul(2) ^ 0x31A7,
                outer_plates,
            ));
        }
    }
}

impl Tips {
    /// The radius the pipe model gives tip node `i`: its cluster's under [`Tips::Crowns`],
    /// else `pipe`.
    pub fn tip_radius(&self, i: u32, pipe: i64) -> i64 {
        match self {
            Self::Crowns(c) => c.radius(i),
            _ => pipe,
        }
    }
}
