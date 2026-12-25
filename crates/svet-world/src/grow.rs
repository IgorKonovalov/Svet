//! A seeded grower (ADR-0091): space colonisation (Runions, Lane and Prusinkiewicz 2007) inside
//! an envelope, branch radii by the pipe model, and a rasteriser to a prefab with blobs at the
//! tips. It names no plant: a consumer picks an envelope and the parameters.
//!
//! **Fixed point.** Every position is in 1/256 voxel ([`FIXED_ONE`]), every length an `i64`
//! of those units, every comparison of distances squared in integers, and every
//! normalisation an integer root ([`isqrt`]). The same seed and parameters give the same
//! skeleton, and the same [`Prefab::id`], on every platform.
//!
//! **Colonisation** ([`colonize`]). [`GrowSettings::points`] attraction points are hashed inside
//! the envelope's bounds and kept where [`Envelope::contains`] holds. The skeleton starts as
//! one node at the root. Each round, every point pulls its nearest node within the influence
//! radius (found through a uniform grid of the influence radius's cells, ties to the lower
//! node index); every pulled node grows one child one step along the normalised sum of its
//! pulls' unit vectors, nodes in index order. A round in which no point pulls a node grows the
//! newest node one step toward the envelope's bounds' centre while that node lies outside the
//! bounds (the trunk), and otherwise ends the growth ([`GrowEnd::NoPointInReach`]). A step
//! that lands within half a step of a node already grown is dropped, and a round that grows
//! nothing ends the growth ([`GrowEnd::Stalled`]). Points within the kill radius of a node are
//! removed after each round's growth. Growth ends too when every point is gone
//! ([`GrowEnd::Exhausted`]) or at the round cap ([`GrowEnd::Capped`]), which the skeleton
//! reports.
//!
//! **Radii** ([`Skeleton::radii`]): a node with no child takes the tip radius; a node's
//! squared radius is the sum of its children's (the pipe model, a parent's area the sum of
//! its children's), its radius the integer root, floor of the sum's root.
//!
//! **Rasterising** ([`rasterize`]): each edge is a round cone from the parent's radius to the
//! child's, at least [`FIXED_ONE`] (one voxel) wide; a voxel is wood when its centre lies
//! within the radius interpolated at its nearest point of the edge. A tip blob
//! ([`crate::prefab::build::blob`]) is centred on every node with no child, then the wood is
//! written over it. The writes land in a [`SparseBricks`], so a build holds the bricks it
//! wrote rather than its box ([`rasterize_dense`] is the dense reference, equal byte for
//! byte).

use std::collections::{HashMap, VecDeque};

use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3, isqrt};
use crate::hash::{Fnv1a, ValueNoise, hash3, mix64};
use crate::material::MaterialId;
use crate::prefab::Prefab;
use crate::prefab::build::blob;

pub mod conifer;
pub mod crowns;
pub mod envelopes;
pub mod sparse;

pub use conifer::ConiferSettings;
pub use crowns::{Cluster, CrownStamp, Crowns, Tips};
pub use envelopes::{Revolved, Shell, Union};
pub use sparse::SparseBricks;

fn dot(a: [i64; 3], b: [i64; 3]) -> i128 {
    (0..3).map(|k| i128::from(a[k]) * i128::from(b[k])).sum()
}

fn len(v: [i64; 3]) -> i64 {
    isqrt(dot(v, v) as u128) as i64
}

/// A region a skeleton grows inside.
pub trait Envelope: Sync {
    /// The inclusive voxel box holding every point the envelope contains.
    fn bounds(&self) -> ([i32; 3], [i32; 3]);
    /// Whether fixed-point position `p` lies inside.
    fn contains(&self, p: Fixed3) -> bool;
}

/// `p` relative to voxel `c`'s centre, in fixed point.
fn rel(p: Fixed3, c: [i32; 3]) -> [i64; 3] {
    [0, 1, 2].map(|k| p.0[k] - (i64::from(c[k]) * FIXED_ONE + FIXED_HALF))
}

/// An ellipsoid about voxel `center`'s centre with `radii` in voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ellipsoid {
    /// The voxel whose centre is the ellipsoid's.
    pub center: [i32; 3],
    /// The semi-axes along x, y and z, in voxels.
    pub radii: [u32; 3],
}

impl Envelope for Ellipsoid {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let r = self.radii.map(|v| v as i32);
        (
            [0, 1, 2].map(|k| self.center[k] - r[k]),
            [0, 1, 2].map(|k| self.center[k] + r[k]),
        )
    }

    /// `sum_k d_k^2 / r_k^2 <= 1`, exact in `i128` with the denominators multiplied out.
    fn contains(&self, p: Fixed3) -> bool {
        let d = rel(p, self.center).map(i128::from);
        let r = self.radii.map(|v| i128::from(v) * i128::from(FIXED_ONE));
        let r2 = r.map(|v| v * v);
        if r2.contains(&0) {
            return false;
        }
        // Scaled by r2[0] r2[1] r2[2], which reaches 2^93 at a radius of 4096 voxels.
        let lhs =
            d[0] * d[0] * r2[1] * r2[2] + d[1] * d[1] * r2[0] * r2[2] + d[2] * d[2] * r2[0] * r2[1];
        lhs <= r2[0] * r2[1] * r2[2]
    }
}

/// An upright cone: its base a disc of `radius` voxels about voxel `base`'s centre, its apex
/// `height` voxels over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cone {
    /// The voxel whose centre is the base disc's.
    pub base: [i32; 3],
    /// The base disc's radius, in voxels.
    pub radius: u32,
    /// Base to apex, in voxels.
    pub height: u32,
}

impl Envelope for Cone {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let r = self.radius as i32;
        (
            [self.base[0] - r, self.base[1] - r, self.base[2]],
            [
                self.base[0] + r,
                self.base[1] + r,
                self.base[2] + self.height as i32,
            ],
        )
    }

    /// Over the base, under the apex, and within `radius * (height - z) / height` of the axis.
    fn contains(&self, p: Fixed3) -> bool {
        let d = rel(p, self.base);
        let h = i64::from(self.height) * FIXED_ONE;
        if d[2] < 0 || d[2] > h || h == 0 {
            return false;
        }
        // |xy| <= r (h - z) / h, squared and multiplied by h^2.
        let r = i128::from(self.radius) * i128::from(FIXED_ONE);
        let xy = i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2);
        xy * i128::from(h).pow(2) <= (r * i128::from(h - d[2])).pow(2)
    }
}

/// A flat disc: `radius` voxels about voxel `center`'s centre, `thickness` voxels tall from
/// that centre up (a drape's region, grown from its centre).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disc {
    /// The voxel whose centre is the disc's.
    pub center: [i32; 3],
    /// The radius, in voxels.
    pub radius: u32,
    /// Voxels tall from the centre up; 0 counts as 1.
    pub thickness: u32,
}

impl Envelope for Disc {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let r = self.radius as i32;
        (
            [self.center[0] - r, self.center[1] - r, self.center[2]],
            [
                self.center[0] + r,
                self.center[1] + r,
                self.center[2] + self.thickness.saturating_sub(1) as i32,
            ],
        )
    }

    fn contains(&self, p: Fixed3) -> bool {
        let d = rel(p, self.center);
        let r = i64::from(self.radius) * FIXED_ONE;
        let t = i64::from(self.thickness.max(1)) * FIXED_ONE;
        (-FIXED_HALF..t - FIXED_HALF).contains(&d[2])
            && i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2) <= i128::from(r).pow(2)
    }
}

/// A capsule: the points within `radius` voxels of the segment between voxels `a` and `b`'s
/// centres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capsule {
    /// The voxel at one end of the segment, through its centre.
    pub a: [i32; 3],
    /// The voxel at the other end.
    pub b: [i32; 3],
    /// The distance from the segment, in voxels.
    pub radius: u32,
}

impl Envelope for Capsule {
    fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let r = self.radius as i32;
        (
            [0, 1, 2].map(|k| self.a[k].min(self.b[k]) - r),
            [0, 1, 2].map(|k| self.a[k].max(self.b[k]) + r),
        )
    }

    fn contains(&self, p: Fixed3) -> bool {
        let a = rel(p, self.a);
        let d = [0, 1, 2].map(|k| i64::from(self.b[k] - self.a[k]) * FIXED_ONE);
        let r = i128::from(i64::from(self.radius) * FIXED_ONE);
        seg_dist2_within(a, d, r * r)
    }
}

/// Whether the point at `w` from a segment's start lies within squared distance `r2` of the
/// segment along `d`, exact in `i128`.
fn seg_dist2_within(w: [i64; 3], d: [i64; 3], r2: i128) -> bool {
    let dd = dot(d, d);
    let wd = dot(w, d);
    let ww = dot(w, w);
    if wd <= 0 || dd == 0 {
        ww <= r2
    } else if wd >= dd {
        let e = [0, 1, 2].map(|k| w[k] - d[k]);
        dot(e, e) <= r2
    } else {
        ww * dd - wd * wd <= r2 * dd
    }
}

/// Space colonisation's parameters, lengths in voxels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrowSettings {
    /// The root node: the voxel whose centre the skeleton starts from.
    pub root: [i32; 3],
    /// Attraction points tried (hashed in the envelope's bounds, kept inside it).
    pub points: u32,
    /// A point pulls the nearest node within this.
    pub influence: u32,
    /// A point within this of a node is removed.
    pub kill: u32,
    /// A child lies this far from its parent, in fixed point.
    pub step: i64,
    /// Growth ends after this many rounds.
    pub rounds: u32,
    /// Added to each pulled node's sum of unit pulls before the sum is normalised, in fixed
    /// point ([`FIXED_ONE`] is one pull's length): a bend toward light (up) or under weight
    /// (down). Zero bends nothing.
    pub tropism: [i64; 3],
}

/// `v` times the fixed-point scale `s` ([`FIXED_ONE`] is one), rounded to the nearest.
fn scale_by(v: i64, s: i64) -> i64 {
    (i128::from(v) * i128::from(s) + i128::from(FIXED_HALF)).div_euclid(i128::from(FIXED_ONE))
        as i64
}

impl GrowSettings {
    /// These parameters for a plant `s` times the size (`s` in fixed point, [`FIXED_ONE`] is
    /// one): the step, the influence and the kill radii scaled and rounded to the nearest
    /// (radii at least one voxel). The points, the rounds and the root stay: the envelope is
    /// the caller's to scale, and the same point count in a scaled envelope grows the same
    /// number of nodes.
    pub fn scaled(self, s: i64) -> Self {
        let r = |v: u32| scale_by(i64::from(v), s).clamp(1, i64::from(u32::MAX)) as u32;
        Self {
            influence: r(self.influence),
            kill: r(self.kill),
            step: scale_by(self.step, s).max(1),
            ..self
        }
    }
}

/// Why [`colonize`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GrowEnd {
    /// Every attraction point was removed.
    Exhausted,
    /// Points remain, and none lies within the influence radius of any node, the trunk inside
    /// the envelope's bounds.
    NoPointInReach,
    /// Points still pull, and every step they ask for lands within half a step of a node
    /// already grown (pulls that cancel, or a point no step can reach).
    Stalled,
    /// The round cap was reached with points still pulling.
    Capped,
}

/// One node of a skeleton.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Node {
    /// The node's position, in fixed point.
    pub pos: Fixed3,
    /// The parent's index, `None` for the root; a parent's index is always lower.
    pub parent: Option<u32>,
    /// The radius in fixed point ([`Skeleton::radii`]), 0 until set.
    pub radius: i64,
}

/// A tree of nodes from a root, grown or built by hand.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Skeleton {
    /// The nodes, the root first; a parent precedes its children.
    pub nodes: Vec<Node>,
    /// How growth ended.
    pub end: GrowEnd,
    /// The rounds run.
    pub rounds: u32,
}

/// The pipe model's tip radius, in fixed point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pipe {
    /// The radius a tip node gets, in fixed point.
    pub tip: i64,
}

impl Skeleton {
    /// Each node's child count.
    pub fn children(&self) -> Vec<u32> {
        let mut n = vec![0u32; self.nodes.len()];
        for node in &self.nodes {
            if let Some(p) = node.parent {
                n[p as usize] += 1;
            }
        }
        n
    }

    /// Sets every node's radius by the pipe model: a node with no child takes `pipe.tip`, any
    /// other the integer root of the sum of its children's squared radii.
    pub fn radii(&mut self, pipe: Pipe) {
        self.radii_by(|_| pipe.tip);
    }

    /// [`Skeleton::radii`] with node `i`'s tip radius `tip(i)` for every node with no child
    /// (a crown's cluster's root radius, [`Tips::tip_radius`]).
    pub fn radii_by(&mut self, tip: impl Fn(u32) -> i64) {
        let kids = self.children();
        let mut sum = vec![0i128; self.nodes.len()];
        for i in (0..self.nodes.len()).rev() {
            let r = if kids[i] == 0 {
                tip(i as u32)
            } else {
                isqrt(sum[i] as u128) as i64
            };
            self.nodes[i].radius = r;
            if let Some(p) = self.nodes[i].parent {
                sum[p as usize] += i128::from(r) * i128::from(r);
            }
        }
    }

    /// Caps the root's radius at `r` (fixed point): when the root's radius is over `r`, every
    /// node's radius is scaled by `r / root`, floored, at least [`FIXED_ONE`]; otherwise the
    /// skeleton is left as it is. A scaffold with hundreds of tips keeps a believable trunk
    /// and its limbs keep their ratios.
    pub fn cap_root(&mut self, r: i64) {
        let Some(root) = self.nodes.first().map(|n| n.radius) else {
            return;
        };
        if root <= r || root <= 0 {
            return;
        }
        for n in &mut self.nodes {
            let v = (i128::from(n.radius) * i128::from(r) / i128::from(root)) as i64;
            n.radius = v.max(FIXED_ONE);
        }
    }

    /// A hash of the nodes' positions, parents and radii and the end.
    pub fn hash(&self) -> u64 {
        let mut h = Fnv1a::default();
        for n in &self.nodes {
            for v in n.pos.0 {
                h.write(&v.to_le_bytes());
            }
            h.write(&n.parent.map_or(u32::MAX, |p| p).to_le_bytes());
            h.write(&n.radius.to_le_bytes());
        }
        h.write(&[self.end as u8]);
        h.finish()
    }

    /// The inclusive voxel box of every node's centre.
    pub fn node_bounds(&self) -> ([i32; 3], [i32; 3]) {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for n in &self.nodes {
            let v = n.pos.0.map(|c| c.div_euclid(FIXED_ONE) as i32);
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        (lo, hi)
    }
}

const GROW_SALT: u64 = 0x6E0F_0000_0000_0001;

/// The attraction points: `params.points` tries hashed over the envelope's bounds in fixed
/// point, kept where the envelope contains them, in try order.
fn attraction_points(seed: u64, env: &dyn Envelope, params: &GrowSettings) -> Vec<[i64; 3]> {
    let (lo, hi) = env.bounds();
    let s = mix64(seed ^ GROW_SALT);
    let span = [0, 1, 2].map(|k| (i64::from(hi[k]) - i64::from(lo[k]) + 1) * FIXED_ONE);
    let mut out = Vec::new();
    for i in 0..params.points {
        let h = [0, 1, 2].map(|k| hash3(s, [i as i32, k, 0]));
        let p = [0, 1, 2].map(|k| i64::from(lo[k]) * FIXED_ONE + (h[k] % span[k] as u64) as i64);
        if env.contains(Fixed3(p)) {
            out.push(p);
        }
    }
    out
}

/// A uniform grid over node positions, cells of `cell` fixed units.
struct Grid {
    cell: i64,
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl Grid {
    fn key(&self, p: [i64; 3]) -> [i64; 3] {
        p.map(|v| v.div_euclid(self.cell))
    }

    fn insert(&mut self, p: [i64; 3], i: u32) {
        let k = self.key(p);
        self.cells.entry(k).or_default().push(i);
    }

    /// The nearest node to `p` within squared distance `r2` (`r2 <= cell^2`), ties to the
    /// lower index.
    fn nearest(&self, p: [i64; 3], r2: i128, nodes: &[Node]) -> Option<u32> {
        let c = self.key(p);
        let mut best: Option<(i128, u32)> = None;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let k = [c[0] + dx, c[1] + dy, c[2] + dz];
                    for &i in self.cells.get(&k).into_iter().flatten() {
                        let d = [0, 1, 2].map(|j| p[j] - nodes[i as usize].pos.0[j]);
                        let d2 = dot(d, d);
                        if d2 <= r2 && best.is_none_or(|b| (d2, i) < b) {
                            best = Some((d2, i));
                        }
                    }
                }
            }
        }
        best.map(|(_, i)| i)
    }
}

/// Grows a skeleton inside `env` from `params.root` (module docs).
pub fn colonize(seed: u64, env: &dyn Envelope, params: GrowSettings) -> Skeleton {
    let mut points = attraction_points(seed, env, &params);
    let root = params.root.map(|v| i64::from(v) * FIXED_ONE + FIXED_HALF);
    let mut nodes = vec![Node {
        pos: Fixed3(root),
        parent: None,
        radius: 0,
    }];
    let influence = i64::from(params.influence.max(1)) * FIXED_ONE;
    let r2 = i128::from(influence).pow(2);
    let k2 = i128::from(i64::from(params.kill) * FIXED_ONE).pow(2);
    let mut grid = Grid {
        cell: influence,
        cells: HashMap::new(),
    };
    grid.insert(root, 0);
    let (blo, bhi) = env.bounds();
    let center =
        [0, 1, 2].map(|k| (i64::from(blo[k]) + i64::from(bhi[k])) * FIXED_ONE / 2 + FIXED_HALF);
    let inside_bounds = |p: [i64; 3]| {
        (0..3).all(|k| {
            (i64::from(blo[k]) * FIXED_ONE..(i64::from(bhi[k]) + 1) * FIXED_ONE).contains(&p[k])
        })
    };
    let step = params.step.max(1);
    let near2 = i128::from(step / 2).pow(2).min(r2);
    let mut rounds = 0;
    let end = loop {
        if points.is_empty() {
            break GrowEnd::Exhausted;
        }
        if rounds >= params.rounds {
            break GrowEnd::Capped;
        }
        rounds += 1;
        // Each node's summed unit pulls, by node index.
        let mut pull: Vec<Option<[i64; 3]>> = vec![None; nodes.len()];
        for p in &points {
            if let Some(i) = grid.nearest(*p, r2, &nodes) {
                let d = [0, 1, 2].map(|k| p[k] - nodes[i as usize].pos.0[k]);
                let l = len(d);
                if l == 0 {
                    continue;
                }
                let u = d.map(|v| v * FIXED_ONE / l);
                let s = pull[i as usize].get_or_insert([0; 3]);
                for k in 0..3 {
                    s[k] += u[k];
                }
            }
        }
        let mut grew = Vec::new();
        for (i, s) in pull.iter().enumerate() {
            let Some(s) = s else { continue };
            let s = [0, 1, 2].map(|k| s[k] + params.tropism[k]);
            let l = len(s);
            if l == 0 {
                continue;
            }
            let from = nodes[i].pos.0;
            grew.push((i as u32, [0, 1, 2].map(|k| from[k] + s[k] * step / l)));
        }
        let pulled = !grew.is_empty();
        if !pulled {
            let last = nodes.len() - 1;
            let from = nodes[last].pos.0;
            if inside_bounds(from) {
                break GrowEnd::NoPointInReach;
            }
            let d = [0, 1, 2].map(|k| center[k] - from[k]);
            let l = len(d);
            if l == 0 {
                break GrowEnd::NoPointInReach;
            }
            grew.push((
                last as u32,
                [0, 1, 2].map(|k| from[k] + d[k] * step.min(l) / l),
            ));
        }
        let mut added = 0;
        for (parent, pos) in grew {
            // A step landing within half a step of a node already grown adds nothing: pulls
            // that cancel would otherwise grow the same child every round.
            if grid.nearest(pos, near2, &nodes).is_some() {
                continue;
            }
            let i = nodes.len() as u32;
            nodes.push(Node {
                pos: Fixed3(pos),
                parent: Some(parent),
                radius: 0,
            });
            grid.insert(pos, i);
            added += 1;
            points.retain(|p| {
                let d = [0, 1, 2].map(|k| p[k] - pos[k]);
                dot(d, d) > k2
            });
        }
        if added == 0 {
            break if pulled {
                GrowEnd::Stalled
            } else {
                GrowEnd::NoPointInReach
            };
        }
    };
    Skeleton { nodes, end, rounds }
}

/// The blobs [`rasterize`] centres on a skeleton's tips: [`blob`] of `radii`, `roughness` and
/// `material`, its seed `seed` mixed with the tip's node index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipBlobs {
    /// The blobs' seed, mixed with each tip's node index.
    pub seed: u64,
    /// A blob's radii along x, y and z, in voxels.
    pub radii: [u32; 3],
    /// A blob's roughness, as [`blob`] reads it.
    pub roughness: u8,
    /// The blobs' material.
    pub material: MaterialId,
}

impl TipBlobs {
    /// These blobs for a plant `s` times the size ([`GrowSettings::scaled`]): the radii scaled
    /// and rounded to the nearest, at least one voxel.
    pub fn scaled(self, s: i64) -> Self {
        Self {
            radii: self
                .radii
                .map(|v| scale_by(i64::from(v), s).clamp(1, i64::from(u32::MAX)) as u32),
            ..self
        }
    }
}

/// Flat/terraced conifer needle-pad sprays stamped at every skeleton tip ([`Tips::Pads`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeedlePads {
    /// Seed mixed with each tip's node index for tufted silhouette jitter and shade picks.
    pub seed: u64,
    /// Horizontal spray reach, in voxels.
    pub radius_xy: u32,
    /// Flat shelf height, in voxels (`1..=3` typical; `0` counts as `1`).
    pub thickness_z: u32,
    /// Edge feather drop at the outer rim, in voxels (positive drops down).
    pub droop_outer: i8,
    /// Deterministic tufted needle silhouette jitter (`0..=255`).
    pub roughness: u8,
    /// Three-shade leaf rows picked per bough/pad hash.
    pub palette: [MaterialId; 3],
}

/// Optional bark detail for [`rasterize_with`]: branch-collar junction flares and deterministic
/// bark-scar / birch-eye accents on exposed outer trunk faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WoodDetail {
    /// Branch-junction radius boost in `1/256`ths (`0` = off, e.g. `96` = `+37.5%`).
    pub collar_flare_q8: u16,
    /// Distance along the child limb over which the collar tapers out, in voxels.
    pub collar_span: u8,
    /// Optional bark-scar / birch-eye accent material written on exposed outer trunk faces.
    pub scar_material: Option<MaterialId>,
    /// Exposed outer trunk face scar frequency in `1/256`ths (`0` = off).
    pub scar_density_q8: u8,
    /// Seed for deterministic outer trunk scars.
    pub seed: u64,
}

/// A skeleton rasterised: the prefab, and the local voxel holding the root node's centre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grown {
    /// The rasterised voxels.
    pub prefab: Prefab,
    /// The local voxel holding the root node's centre.
    pub root: [i32; 3],
}

/// The box [`rasterize`] covers, minimum corner and size: the nodes' box grown by the widest
/// radius and two voxels, and every tip stamp's box.
fn raster_box(skel: &Skeleton, stamps: &Stamps, detail: WoodDetail) -> ([i32; 3], [u32; 3]) {
    let mut rmax = skel
        .nodes
        .iter()
        .map(|n| n.radius.max(FIXED_ONE))
        .max()
        .unwrap_or(FIXED_ONE);
    if detail.collar_flare_q8 > 0 && detail.collar_span > 0 {
        rmax += rmax * i64::from(detail.collar_flare_q8) / 256 + FIXED_ONE;
    }
    let pad = (rmax / FIXED_ONE + 2) as i32;
    let (mut lo, mut hi) = skel.node_bounds();
    lo = lo.map(|v| v - pad);
    hi = hi.map(|v| v + pad);
    for (o, size) in stamps.boxes() {
        let s = size.map(|v| v as i32);
        for k in 0..3 {
            lo[k] = lo[k].min(o[k]);
            hi[k] = hi[k].max(o[k] + s[k] - 1);
        }
    }
    (lo, [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32))
}

fn voxel_of(p: Fixed3) -> [i32; 3] {
    p.0.map(|c| c.div_euclid(FIXED_ONE) as i32)
}

/// One flat/terraced needle pad built for a single skeleton tip.
struct PadStamp {
    lo: [i32; 3],
    size: [u32; 3],
    material: MaterialId,
    voxels: Vec<[i32; 3]>,
}

/// What a skeleton's tips stamp before the wood: each stamp's prefab (or turned view) and its
/// minimum corner, or flat needle pads.
struct Stamps {
    owned: Vec<([i32; 3], Prefab)>,
    turned: Vec<([i32; 3], crate::prefab::Turned)>,
    pads: Vec<PadStamp>,
}

impl Stamps {
    fn boxes(&self) -> impl Iterator<Item = ([i32; 3], [u32; 3])> + '_ {
        self.owned
            .iter()
            .map(|(o, p)| (*o, p.size()))
            .chain(self.turned.iter().map(|(o, t)| (*o, t.size())))
            .chain(self.pads.iter().map(|p| (p.lo, p.size)))
    }
}

const PAD_NOISE_SALT: u64 = 0x9AD5_0000_0000_0001;
const PAD_MAT_SALT: u64 = 0x9AD5_0000_0000_0002;
const SCAR_SALT: u64 = 0x5CA2_0000_0000_0001;

/// Reusable scratch buffers for [`build_needle_pad`] so building hundreds of conifer needle
/// pads performs zero per-pad heap allocations.
#[derive(Default)]
struct PadScratch {
    raw2d: Vec<bool>,
    frac2d: Vec<i32>,
    reach2d: Vec<bool>,
    q2: VecDeque<[i32; 2]>,
    cols: Vec<(i32, i32, i32)>,
    col_spans: Vec<(i32, i32, i32, i32)>,
    grid3: Vec<bool>,
    reach3: Vec<bool>,
    q3: VecDeque<[i32; 3]>,
}

/// Builds a 6-connected flat/terraced needle pad centred on `tip` and oriented along the
/// incoming branch direction `d` (fixed point). Vertical apical leader tips receive a compact
/// symmetrical spire tuft so conifer crowns taper cleanly to a point.
fn build_needle_pad(
    tip: [i32; 3],
    d: [i64; 3],
    tip_index: u32,
    pads: NeedlePads,
    sc: &mut PadScratch,
) -> PadStamp {
    let len_xy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
    let apical = len_xy == 0 || d[2].abs() > 2 * len_xy;
    let base_r = pads.radius_xy.max(1);
    let r_xy = if apical {
        (base_r / 2).clamp(1, base_r) as i64
    } else {
        i64::from(base_r)
    };
    let (ux, uy) = if apical {
        (FIXED_ONE, 0)
    } else {
        (d[0] * FIXED_ONE / len_xy, d[1] * FIXED_ONE / len_xy)
    };
    let shift = if apical { 0i32 } else { (r_xy / 4) as i32 };
    let cx = (ux * i64::from(shift) / FIXED_ONE) as i32;
    let cy = (uy * i64::from(shift) / FIXED_ONE) as i32;

    let r_along = r_xy;
    let r_across = if apical {
        r_xy
    } else {
        (r_xy * 85 / 100).max(1)
    };
    let rough = i128::from(pads.roughness);
    let max_r = r_xy + (r_xy * i64::from(pads.roughness) / 256) + 2;
    let half_xy = (max_r + i64::from(shift)) as i32;
    let dim_xy = (2 * half_xy + 1) as usize;
    let area2d = dim_xy * dim_xy;

    let cell_log2 = (r_xy as u32).ilog2().saturating_sub(1).clamp(1, 3);
    let noise = ValueNoise::new(
        mix64(pads.seed ^ PAD_NOISE_SALT ^ u64::from(tip_index)),
        cell_log2,
    );
    let ra2 = i128::from(r_along * FIXED_ONE).pow(2);
    let rb2 = i128::from(r_across * FIXED_ONE).pow(2);
    let prod = ra2 * rb2;
    let max_lhs = (256 + rough) * prod;
    let min_lhs = (256 - rough) * prod;

    // 2D organic tufted horizontal footprint, then 4-connected BFS from `(0, 0)`.
    sc.raw2d.clear();
    sc.raw2d.resize(area2d, false);
    sc.frac2d.clear();
    sc.frac2d.resize(area2d, 0);
    let idx2 = |x: i32, y: i32| (x + half_xy) as usize + dim_xy * (y + half_xy) as usize;
    for dy in -half_xy..=half_xy {
        for dx in -half_xy..=half_xy {
            let rx = i64::from(dx - cx);
            let ry = i64::from(dy - cy);
            let along = i128::from(rx * ux + ry * uy);
            let across = i128::from(-rx * uy + ry * ux);
            let lhs = 256 * (along * along * rb2 + across * across * ra2);
            let origin = dx == 0 && dy == 0;
            if !origin && lhs > max_lhs {
                continue;
            }
            let inside = if origin || lhs <= min_lhs {
                true
            } else {
                let n = (i128::from(noise.sample([dx, dy, 0])) * rough) >> 15;
                lhs <= (256 + n) * prod
            };
            if inside {
                let i = idx2(dx, dy);
                sc.raw2d[i] = true;
                let ratio2 = (lhs * 256 / prod.max(1)) as u128;
                sc.frac2d[i] = (isqrt(ratio2) as i32).clamp(0, 256);
            }
        }
    }

    sc.reach2d.clear();
    sc.reach2d.resize(area2d, false);
    sc.q2.clear();
    sc.q2.push_back([0i32, 0i32]);
    sc.reach2d[idx2(0, 0)] = true;
    sc.cols.clear();
    while let Some([x, y]) = sc.q2.pop_front() {
        sc.cols.push((x, y, sc.frac2d[idx2(x, y)]));
        for [nx, ny] in [[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]] {
            if nx.abs() <= half_xy && ny.abs() <= half_xy {
                let ni = idx2(nx, ny);
                if sc.raw2d[ni] && !sc.reach2d[ni] {
                    sc.reach2d[ni] = true;
                    sc.q2.push_back([nx, ny]);
                }
            }
        }
    }

    extrude_pad_3d(tip, apical, tip_index, pads, sc)
}

/// Extrudes the 4-connected 2D footprint in `sc.cols` into a flat/terraced 6-connected 3D
/// needle pad rooted at `tip`.
fn extrude_pad_3d(
    tip: [i32; 3],
    apical: bool,
    tip_index: u32,
    pads: NeedlePads,
    sc: &mut PadScratch,
) -> PadStamp {
    let thick = pads.thickness_z.max(1) as i32;
    let mut b_lo = [0i32; 3];
    let mut b_hi = [0i32; 3];
    sc.col_spans.clear();
    for &(x, y, frac) in &sc.cols {
        let drop = if apical {
            0
        } else {
            (i32::from(pads.droop_outer) * frac) / 256
        };
        let col_thick = if frac > 196 && thick > 1 {
            thick - 1
        } else {
            thick
        };
        let mut z_hi = (thick - 1) - drop;
        let mut z_lo = z_hi - (col_thick - 1);
        if x == 0 && y == 0 {
            z_lo = z_lo.min(0);
            z_hi = z_hi.max(0);
        }
        b_lo = [b_lo[0].min(x), b_lo[1].min(y), b_lo[2].min(z_lo)];
        b_hi = [b_hi[0].max(x), b_hi[1].max(y), b_hi[2].max(z_hi)];
        sc.col_spans.push((x, y, z_lo, z_hi));
    }

    let sz = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as usize);
    let vol3 = sz[0] * sz[1] * sz[2];
    let idx3 = |x: i32, y: i32, z: i32| {
        (x - b_lo[0]) as usize + sz[0] * ((y - b_lo[1]) as usize + sz[1] * (z - b_lo[2]) as usize)
    };
    sc.grid3.clear();
    sc.grid3.resize(vol3, false);
    for &(x, y, z_lo, z_hi) in &sc.col_spans {
        for z in z_lo..=z_hi {
            sc.grid3[idx3(x, y, z)] = true;
        }
    }
    sc.reach3.clear();
    sc.reach3.resize(vol3, false);
    sc.q3.clear();
    sc.q3.push_back([0i32, 0, 0]);
    sc.reach3[idx3(0, 0, 0)] = true;
    let mut voxels = Vec::with_capacity(sc.cols.len() * thick as usize);
    let mut w_lo = [i32::MAX; 3];
    let mut w_hi = [i32::MIN; 3];
    while let Some([x, y, z]) = sc.q3.pop_front() {
        let w = [tip[0] + x, tip[1] + y, tip[2] + z];
        for k in 0..3 {
            w_lo[k] = w_lo[k].min(w[k]);
            w_hi[k] = w_hi[k].max(w[k]);
        }
        voxels.push(w);
        for [nx, ny, nz] in [
            [x + 1, y, z],
            [x - 1, y, z],
            [x, y + 1, z],
            [x, y - 1, z],
            [x, y, z + 1],
            [x, y, z - 1],
        ] {
            if (b_lo[0]..=b_hi[0]).contains(&nx)
                && (b_lo[1]..=b_hi[1]).contains(&ny)
                && (b_lo[2]..=b_hi[2]).contains(&nz)
            {
                let ni = idx3(nx, ny, nz);
                if sc.grid3[ni] && !sc.reach3[ni] {
                    sc.reach3[ni] = true;
                    sc.q3.push_back([nx, ny, nz]);
                }
            }
        }
    }

    let mat = pads.palette
        [(hash3(mix64(pads.seed ^ PAD_MAT_SALT), [tip_index as i32, 0, 0]) % 3) as usize];
    PadStamp {
        lo: w_lo,
        size: [0, 1, 2].map(|k| (w_hi[k] - w_lo[k] + 1) as u32),
        material: mat,
        voxels,
    }
}

/// The stamps of `skel`'s tips under `tips`, by node index: a blob centred on each tip, a
/// cluster's turned view with its root on each tip, or a directional flat needle pad.
fn tip_stamps(skel: &Skeleton, tips: &Tips) -> Stamps {
    let kids = skel.children();
    let mut out = Stamps {
        owned: Vec::new(),
        turned: Vec::new(),
        pads: Vec::new(),
    };
    match tips {
        Tips::None => {}
        Tips::Blobs(t) => {
            for (i, (node, &k)) in skel.nodes.iter().zip(&kids).enumerate() {
                if k != 0 || node.parent.is_none() {
                    continue;
                }
                let b = blob(mix64(t.seed ^ i as u64), t.radii, t.roughness, t.material);
                let c = voxel_of(node.pos);
                let s = b.size().map(|v| v as i32);
                out.owned.push(([0, 1, 2].map(|k| c[k] - s[k] / 2), b));
            }
        }
        Tips::Crowns(c) => {
            for st in c.stamps(skel) {
                let (t, _) = c.turned(st.variant, st.turn);
                out.turned.push((st.at, t));
            }
        }
        Tips::Pads(pads) => {
            let mut sc = PadScratch::default();
            for (i, (node, &k)) in skel.nodes.iter().zip(&kids).enumerate() {
                let Some(p) = node.parent else {
                    continue;
                };
                if k != 0 {
                    continue;
                }
                let parent = &skel.nodes[p as usize];
                let d = [0, 1, 2].map(|j| node.pos.0[j] - parent.pos.0[j]);
                out.pads.push(build_needle_pad(
                    voxel_of(node.pos),
                    d,
                    i as u32,
                    *pads,
                    &mut sc,
                ));
            }
        }
    }
    out
}

/// Whether the branching angle between incoming parent edge `dp` and outgoing child edge `dc`
/// strictly exceeds `30 deg` (`cos^2(30 deg) = 3 / 4`, exact in `i128`).
fn angle_gt_30_deg(dp: [i64; 3], dc: [i64; 3]) -> bool {
    let dp2 = dot(dp, dp);
    let dc2 = dot(dc, dc);
    if dp2 == 0 || dc2 == 0 {
        return false;
    }
    let dp_dc = dot(dp, dc);
    dp_dc <= 0 || 4 * dp_dc * dp_dc < 3 * dp2 * dc2
}

/// Per-node trunk classification for exposed outer trunk scars: root and any stout, mostly
/// vertical continuation from a trunk node (`radius >= root_radius / 2`, `|dz| * 2 >= |dxy|`).
fn trunk_nodes(skel: &Skeleton) -> Vec<bool> {
    let mut is_trunk = vec![false; skel.nodes.len()];
    if skel.nodes.is_empty() {
        return is_trunk;
    }
    is_trunk[0] = true;
    let root_r = skel.nodes[0].radius.max(FIXED_ONE);
    for i in 1..skel.nodes.len() {
        let Some(p) = skel.nodes[i].parent else {
            continue;
        };
        if !is_trunk[p as usize] {
            continue;
        }
        let d = [0, 1, 2].map(|k| skel.nodes[i].pos.0[k] - skel.nodes[p as usize].pos.0[k]);
        let dxy = isqrt((i128::from(d[0]).pow(2) + i128::from(d[1]).pow(2)) as u128) as i64;
        if d[2] > 0 && d[2] * 2 >= dxy && skel.nodes[i].radius.max(FIXED_ONE) * 2 >= root_r {
            is_trunk[i] = true;
        }
    }
    is_trunk
}

/// Every write of [`rasterize`] / [`rasterize_with`] in its order (tip stamps, then the wood
/// edge by edge with optional branch collars, a later write winning): `put(voxel, material)`
/// in world voxels. When `trunk_out` is `Some`, also records trunk-edge wood voxels (excluding
/// the root anchor and `z <= root_z + 1`) for the exposed-face scar pass.
fn raster_writes(
    skel: &Skeleton,
    wood: MaterialId,
    stamps: &Stamps,
    detail: WoodDetail,
    mut trunk_out: Option<&mut Vec<[i32; 3]>>,
    mut put: impl FnMut([i32; 3], MaterialId),
) {
    for (o, b) in &stamps.owned {
        b.for_each_written(|l, m| {
            put(
                [o[0] + l[0] as i32, o[1] + l[1] as i32, o[2] + l[2] as i32],
                m,
            );
        });
    }
    for (o, t) in &stamps.turned {
        t.for_each_written(|l, m| {
            put(
                [o[0] + l[0] as i32, o[1] + l[1] as i32, o[2] + l[2] as i32],
                m,
            );
        });
    }
    for p in &stamps.pads {
        for &v in &p.voxels {
            put(v, p.material);
        }
    }

    let collars_on = detail.collar_flare_q8 > 0 && detail.collar_span > 0;
    let is_trunk = if trunk_out.is_some() {
        trunk_nodes(skel)
    } else {
        Vec::new()
    };
    let root_vox = skel.nodes.first().map_or([0; 3], |n| voxel_of(n.pos));

    for (i, node) in skel.nodes.iter().enumerate() {
        let Some(p) = node.parent else {
            continue;
        };
        let parent = &skel.nodes[p as usize];
        let (a, b) = (parent.pos.0, node.pos.0);
        let (ra, rb) = (parent.radius.max(FIXED_ONE), node.radius.max(FIXED_ONE));
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let dd = dot(d, d);
        let edge_trunk = !is_trunk.is_empty() && is_trunk[i];

        let collar = if collars_on {
            let dp = match parent.parent {
                Some(gp) => {
                    let gpos = skel.nodes[gp as usize].pos.0;
                    [0, 1, 2].map(|k| a[k] - gpos[k])
                }
                None => [0, 0, FIXED_ONE],
            };
            angle_gt_30_deg(dp, d)
        } else {
            false
        };

        let edge_len = if collar { len(d).max(1) } else { 1 };
        let span_fp = i64::from(detail.collar_span) * FIXED_ONE;
        let s0 = if collar {
            ((ra - rb).max(0) * 2 / 3).min(edge_len / 2)
        } else {
            0
        };
        let s_end = if collar {
            (s0 + span_fp).min(edge_len)
        } else {
            0
        };

        let max_boost = if collar && s_end > s0 {
            let peak = ((s_end - s0) / 2).max(1);
            (rb * i64::from(detail.collar_flare_q8) / 256).min(peak * 2 / 3)
        } else {
            0
        };
        // Precompute dot-product thresholds so the inner loop skips collar division for every
        // voxel outside `(s0, s_end)` and uses `i64` division when inside.
        let s0_wd = i128::from(s0) * i128::from(edge_len);
        let s_end_wd = i128::from(s_end) * i128::from(edge_len);
        let rel_len = (s_end - s0).max(1);
        let peak = (rel_len / 2).max(1);
        let fall_len = (rel_len - peak).max(1);
        let r = ra.max(rb) + max_boost;
        let vlo = [0, 1, 2].map(|k| ((a[k].min(b[k]) - r).div_euclid(FIXED_ONE)) as i32);
        let vhi = [0, 1, 2].map(|k| ((a[k].max(b[k]) + r).div_euclid(FIXED_ONE)) as i32);
        for z in vlo[2]..=vhi[2] {
            for y in vlo[1]..=vhi[1] {
                for x in vlo[0]..=vhi[0] {
                    let c = [x, y, z].map(|v| i64::from(v) * FIXED_ONE + FIXED_HALF);
                    let w = [0, 1, 2].map(|k| c[k] - a[k]);
                    let wd_raw = dot(w, d);
                    // The nearest point's parameter t = wd / dd in [0, 1], the radius there
                    // ra + (rb - ra) t, compared squared with dd^2 multiplied through.
                    let wd = wd_raw.clamp(0, dd.max(1));
                    let (num, den) = if dd == 0 { (0, 1) } else { (wd, dd) };
                    // (w - d t) * den.
                    let near = [0, 1, 2].map(|k| i128::from(w[k]) * den - i128::from(d[k]) * num);
                    let mut rad = i128::from(ra) * den + i128::from(rb - ra) * num; // r(t) * den
                    if max_boost > 0 && wd_raw > s0_wd && wd_raw < s_end_wd {
                        let s = if wd_raw <= i128::from(i64::MAX) {
                            (wd_raw as i64) / edge_len
                        } else {
                            (wd_raw / i128::from(edge_len)) as i64
                        };
                        if s > s0 && s < s_end {
                            let rel_s = s - s0;
                            let tent_q8 = if rel_s <= peak {
                                rel_s * 256 / peak
                            } else {
                                (rel_len - rel_s) * 256 / fall_len
                            };
                            // Scale flare by child limb girth and cap peak slope (`<= 2/3`) so
                            // diagonal collars stay 6-connected with zero thin flange rims.
                            rad += i128::from(max_boost) * den * i128::from(tent_q8) / 256;
                        }
                    }
                    let d2: i128 = near.iter().map(|v| v * v).sum();
                    if d2 <= rad * rad {
                        let v = [x, y, z];
                        put(v, wood);
                        if edge_trunk
                            && v != root_vox
                            && v[2] > root_vox[2] + 1
                            && let Some(out) = trunk_out.as_deref_mut()
                        {
                            out.push(v);
                        }
                    }
                }
            }
        }
    }
    // The root alone (a skeleton of one node) is one wood voxel.
    if skel.nodes.len() == 1 {
        put(voxel_of(skel.nodes[0].pos), wood);
    }
}

/// Writes deterministic bark scars / birch eyes strictly onto exposed outer horizontal trunk
/// faces in `cells`.
fn apply_trunk_scars(
    cells: &mut SparseBricks,
    wood: MaterialId,
    trunk_voxels: &mut Vec<[i32; 3]>,
    detail: WoodDetail,
) {
    let Some(scar_mat) = detail.scar_material else {
        return;
    };
    if detail.scar_density_q8 == 0 || trunk_voxels.is_empty() {
        return;
    }
    trunk_voxels.sort_unstable();
    trunk_voxels.dedup();
    let is_exposed = |cells: &SparseBricks, v: [i32; 3]| -> bool {
        cells.get(v) == Some(wood)
            && [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]]
                .iter()
                .any(|d| cells.get([v[0] + d[0], v[1] + d[1], v[2] + d[2]]).is_none())
    };
    let s = mix64(detail.seed ^ SCAR_SALT);
    let mut writes: Vec<[i32; 3]> = Vec::new();
    for &v in trunk_voxels.iter() {
        if !is_exposed(cells, v) {
            continue;
        }
        let h = hash3(s, v);
        if (h & 0xFF) < u64::from(detail.scar_density_q8) {
            writes.push(v);
            // Horizontal birch-eye lenticel: extend one voxel along the exposed tangent on half
            // of scars, only when that tangent voxel is also an exposed outer trunk face.
            if ((h >> 8) & 1) == 1 {
                let x_open = cells.get([v[0] + 1, v[1], v[2]]).is_none()
                    || cells.get([v[0] - 1, v[1], v[2]]).is_none();
                let cand = if x_open {
                    [v[0], v[1] + 1, v[2]]
                } else {
                    [v[0] + 1, v[1], v[2]]
                };
                if trunk_voxels.binary_search(&cand).is_ok() && is_exposed(cells, cand) {
                    writes.push(cand);
                }
            }
        }
    }
    for v in writes {
        cells.set(v, scar_mat);
    }
}

/// Rasterises `skel` (radii set) to a prefab of `wood`, with `tips` centred on every node
/// with no child (module docs). Voxels neither covers are left unwritten. The writes go to a
/// [`SparseBricks`] over the box, so the build holds the bricks written, not the box.
pub fn rasterize(skel: &Skeleton, wood: MaterialId, tips: Option<TipBlobs>) -> Grown {
    rasterize_tips(skel, wood, &tips.map_or(Tips::None, Tips::Blobs))
}

/// [`rasterize`] with any [`Tips`]: blobs, flat needle pads, or whole crowns stamped root on
/// tip ([`crowns`]). The stamps are written first, by node index, then the wood.
pub fn rasterize_tips(skel: &Skeleton, wood: MaterialId, tips: &Tips) -> Grown {
    rasterize_with(skel, wood, tips, WoodDetail::default())
}

/// [`rasterize_tips`] with optional branch-collar flares and exposed outer trunk bark scars /
/// birch eyes ([`WoodDetail`]). With [`WoodDetail::default`], the output is byte-identical to
/// [`rasterize_tips`].
pub fn rasterize_with(skel: &Skeleton, wood: MaterialId, tips: &Tips, detail: WoodDetail) -> Grown {
    let stamps = tip_stamps(skel, tips);
    let (lo, size) = raster_box(skel, &stamps, detail);
    let mut cells = SparseBricks::new(lo, size);
    let want_scars = detail.scar_material.is_some() && detail.scar_density_q8 > 0;
    let mut trunk_voxels = Vec::new();
    raster_writes(
        skel,
        wood,
        &stamps,
        detail,
        want_scars.then_some(&mut trunk_voxels),
        |v, m| cells.set(v, m),
    );
    if want_scars {
        apply_trunk_scars(&mut cells, wood, &mut trunk_voxels, detail);
    }
    let prefab = cells.prefab(lo, size);
    let root = [0, 1, 2].map(|k| voxel_of(skel.nodes[0].pos)[k] - lo[k]);
    Grown { prefab, root }
}

/// [`rasterize`] through one dense array over the box (4 bytes a voxel): the reference the
/// sparse build equals, byte for byte.
pub fn rasterize_dense(skel: &Skeleton, wood: MaterialId, tips: Option<TipBlobs>) -> Grown {
    let tips = tips.map_or(Tips::None, Tips::Blobs);
    let stamps = tip_stamps(skel, &tips);
    let (lo, size) = raster_box(skel, &stamps, WoodDetail::default());
    let n = size.iter().map(|&s| s as usize).product::<usize>();
    let mut cells: Vec<Option<MaterialId>> = vec![None; n];
    let idx = |v: [i32; 3]| -> usize {
        let l = [0, 1, 2].map(|k| (v[k] - lo[k]) as usize);
        l[0] + size[0] as usize * (l[1] + size[1] as usize * l[2])
    };
    raster_writes(skel, wood, &stamps, WoodDetail::default(), None, |v, m| {
        cells[idx(v)] = Some(m);
    });
    let prefab = Prefab::from_fn(size, |l| {
        cells[l[0] as usize + size[0] as usize * (l[1] as usize + size[1] as usize * l[2] as usize)]
    });
    let root = [0, 1, 2].map(|k| voxel_of(skel.nodes[0].pos)[k] - lo[k]);
    Grown { prefab, root }
}

#[cfg(test)]
mod tests;
