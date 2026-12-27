//! A drape laid on the ground (ADR-0091): a flat skeleton per item that
//! [`super::PlantedSource`] lays per plant on the ground it reads from the inner source's
//! voxels, and the fill under a resting item.
//!
//! **The ground** of a column, for a plant based at `z0`, is its top non-air voxel within
//! [`DRAPE_WINDOW`] voxels of `z0` (the window `z0 - DRAPE_WINDOW ..= z0 + DRAPE_WINDOW`),
//! when the planting's `is_ground` accepts it. A column has no ground when its window holds no
//! solid voxel, when its top one is refused (water), or when the window's top voxel is solid
//! (the ground rises past the window).
//!
//! **Laying.** Each node's column is its skeleton position (x and y of the node's voxel, turned
//! with the plant about the anchor) over the plant's column. The root's column is laid when it
//! has ground. Each edge from a laid parent to a child walks the columns between them,
//! 4-connected (one axis a step, the next crossing first, ties to x); a walk that meets a
//! column with no ground ends there, and the child and every node under it are not laid. A
//! laid column of thickness `t` (a walked column takes the child's: its radius in voxels,
//! rounded, at least one) is filled from `g - sink` up to `g + t - 1`. Where two neighbouring
//! columns of a walk have different ground, the higher is also filled down to the lower one's
//! ground, so the drape hugs a step's face.
//!
//! **Resting and footing.** A resting item's columns (those its turned prefab writes), or a
//! footing item's columns whose lowest voxel lies within its footing's depth over the anchor,
//! are each filled from the ground (the top non-air voxel within [`REST_DEPTH`] under the
//! item's lowest voxel there, when accepted) up to under that voxel, in its material, so
//! nothing of it hangs over air; a column with no ground is left as it is.
//!
//! Every value is a function of the plant, the item and the inner source's voxels, so a
//! drape or a fill is the same whichever chunk lays it.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use crate::chunk::Chunk;
use crate::coords::{ChunkCoord, VoxelCoord};
use crate::fixed::{FIXED_HALF, FIXED_ONE, Fixed3};
use crate::grow::conifer::{TRIG_ONE, dir256, finish_skeleton, pick_range};
use crate::grow::{Node, Skeleton};
use crate::hash::{hash3, mix64};
use crate::material::{AIR, MaterialId};
use crate::prefab::{Prefab, Rot, Turned};
use crate::source::WorldSource;

/// Voxels above and below a plant's base a drape's ground is searched in.
pub const DRAPE_WINDOW: i32 = 32;

/// Cross-section profile of a [`Drape`] laid on the ground (ADR-0141, Plan 0199).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrapeProfile {
    /// Uniform cylindrical column thickness along each node.
    #[default]
    Round,
    /// Dorsal-ridged surface root: flat ground-hugging underside with a raised central crest
    /// tapering vertically by `1 - (d / L)^2` from collar to tip and lower flanking shoulders.
    Dorsal {
        /// Extra central crest height at the root collar (`d = 0`), in voxels.
        crest_extra: u8,
        /// Horizontal flanking shoulder width per side at the collar (`0..=3` voxels).
        shoulder: u8,
    },
}

/// A drape: a flat skeleton (node positions relative to the anchor voxel's centre, in fixed
/// point; z is not read), laid in `material`, `sink` voxels into the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drape {
    /// The flat skeleton, about the anchor voxel's centre in fixed point.
    pub skeleton: Skeleton,
    /// The material laid.
    pub material: MaterialId,
    /// Voxels the drape sinks into the ground.
    pub sink: i32,
    /// Cross-section profile (round tube or dorsal-ridged buttress root).
    pub profile: DrapeProfile,
}

const DORSAL_ROOT_SALT: u64 = 0xD045_A100_0000_0001;

impl Drape {
    /// Builds a buttress-aligned dorsal-ridged surface root [`Drape`]: `spokes` major roots
    /// radiating from the collar out to `radius`, forking mid-run on major roots, with dorsal
    /// crest tapering vertically by `1 - (d / L)^2`.
    pub fn dorsal_roots(
        seed: u64,
        radius: u32,
        spokes: u8,
        material: MaterialId,
        crest_extra: u8,
        shoulder: u8,
        sink: i32,
    ) -> Self {
        let s = mix64(seed ^ DORSAL_ROOT_SALT);
        let spokes = usize::from(spokes.clamp(3, 8));
        let r_fp = i64::from(radius.max(4)) * FIXED_ONE;
        let root_fp = [FIXED_HALF, FIXED_HALF, FIXED_HALF];
        let mut nodes = vec![Node {
            pos: Fixed3(root_fp),
            parent: None,
            radius: 0,
        }];
        let phase = (hash3(s, [0, 0, 1]) & 0xFF) as i32;
        for k in 0..spokes {
            let hk = hash3(s, [k as i32, 0, 2]);
            let az = (phase + (k as i32) * 256 / (spokes as i32) + pick_range(hk, -10, 10) as i32)
                .rem_euclid(256);
            let run_fp = r_fp * (76 + pick_range(hk >> 8, 0, 28)) / 100;
            let [dx, dy] = dir256(az);
            let [px, py] = [-dy, dx];
            let bend_sign = if (hk >> 16) & 1 == 0 { 1i64 } else { -1i64 };
            let bend_fp = bend_sign * (run_fp * pick_range(hk >> 20, 4, 14) / 100);
            let segs = 4usize;
            let mut parent = 0u32;
            let mut fork_node = 0u32;
            for seg in 1..=segs {
                let t_q8 = (seg as i64) * 256 / (segs as i64);
                let arch = 4 * t_q8 * (256 - t_q8) / 256;
                let dist = run_fp * t_q8 / 256;
                let lat = bend_fp * arch / 256;
                let x = root_fp[0] + (dx * dist + px * lat) / TRIG_ONE;
                let y = root_fp[1] + (dy * dist + py * lat) / TRIG_ONE;
                let idx = nodes.len() as u32;
                nodes.push(Node {
                    pos: Fixed3([x, y, FIXED_HALF]),
                    parent: Some(parent),
                    radius: 0,
                });
                if seg == 2 {
                    fork_node = idx;
                }
                parent = idx;
            }
            // Mid-run lateral fork (`23..47%` length at `25..58 deg`) on every major root.
            if fork_node != 0 && radius >= 6 {
                let hf = hash3(s, [k as i32, 1, 3]);
                let f_side = if (hf & 1) == 0 { 1i32 } else { -1i32 };
                let f_ang = f_side * (18 + pick_range(hf >> 4, 0, 22) as i32);
                let [fx, fy] = dir256(az + f_ang);
                let f_len = (run_fp * (24 + pick_range(hf >> 12, 0, 22)) / 100).max(2 * FIXED_ONE);
                let f_from = nodes[fork_node as usize].pos.0;
                let mid_idx = nodes.len() as u32;
                nodes.push(Node {
                    pos: Fixed3([
                        f_from[0] + fx * (f_len / 2) / TRIG_ONE,
                        f_from[1] + fy * (f_len / 2) / TRIG_ONE,
                        FIXED_HALF,
                    ]),
                    parent: Some(fork_node),
                    radius: 0,
                });
                nodes.push(Node {
                    pos: Fixed3([
                        f_from[0] + fx * f_len / TRIG_ONE,
                        f_from[1] + fy * f_len / TRIG_ONE,
                        FIXED_HALF,
                    ]),
                    parent: Some(mid_idx),
                    radius: 0,
                });
            }
        }
        let tip = (FIXED_HALF * i64::from(radius.clamp(8, 64)) / 16).max(FIXED_HALF);
        let cap = (i64::from(crest_extra.max(1)) + 2) * FIXED_ONE;
        let skeleton = finish_skeleton(nodes, spokes as u32, tip, cap);
        Self {
            skeleton,
            material,
            sink: sink.max(1),
            profile: DrapeProfile::Dorsal {
                crest_extra,
                shoulder: shoulder.min(3),
            },
        }
    }

    fn shoulder_pad(&self) -> i32 {
        match self.profile {
            DrapeProfile::Round => 0,
            DrapeProfile::Dorsal { shoulder, .. } => i32::from(shoulder),
        }
    }

    fn crest_extra(&self) -> i32 {
        match self.profile {
            DrapeProfile::Round => 0,
            DrapeProfile::Dorsal { crest_extra, .. } => i32::from(crest_extra),
        }
    }

    /// A node's voxel offset from the anchor in xy, before the plant's turn.
    fn offset(&self, i: usize) -> [i32; 2] {
        let p = self.skeleton.nodes[i].pos.0;
        [0, 1].map(|k| p[k].div_euclid(FIXED_ONE) as i32)
    }

    /// The largest xy distance (per axis) from the anchor to a node's column.
    pub fn reach(&self) -> i32 {
        (0..self.skeleton.nodes.len())
            .flat_map(|i| self.offset(i))
            .map(i32::abs)
            .max()
            .unwrap_or(0)
            + self.shoulder_pad()
    }

    /// Maximum squared radial distance from the anchor to any skeleton node, in voxels².
    fn max_dist2(&self) -> i64 {
        (0..self.skeleton.nodes.len())
            .map(|i| {
                let o = self.offset(i);
                i64::from(o[0]) * i64::from(o[0]) + i64::from(o[1]) * i64::from(o[1])
            })
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// The thickest column's fill over the ground, in voxels.
    pub fn max_thickness(&self) -> i32 {
        (0..self.skeleton.nodes.len())
            .map(|i| self.thickness(i))
            .max()
            .unwrap_or(1)
            + self.crest_extra()
    }

    fn thickness(&self, i: usize) -> i32 {
        ((self.skeleton.nodes[i].radius + FIXED_ONE / 2) / FIXED_ONE).max(1) as i32
    }

    /// Dorsal vertical thickness over ground at column `c` relative to anchor `at` (exact
    /// `1 - (d / L)^2` integer taper) and active lateral shoulder half-width.
    fn dorsal_at(&self, base_t: i32, c: [i32; 2], anchor: [i32; 2], max_r2: i64) -> (i32, i32) {
        match self.profile {
            DrapeProfile::Round => (base_t, 0),
            DrapeProfile::Dorsal {
                crest_extra,
                shoulder,
            } => {
                let dx = i64::from(c[0] - anchor[0]);
                let dy = i64::from(c[1] - anchor[1]);
                let d2 = dx * dx + dy * dy;
                let taper_q8 = ((max_r2 - d2).max(0) * 256 / max_r2) as i32;
                let peak = (base_t - 1 + i32::from(crest_extra)).max(0);
                let h = 1 + (peak * taper_q8 + 128) / 256;
                let sw = (i32::from(shoulder) * taper_q8) / 256;
                (h, sw)
            }
        }
    }
}

/// An inclusive xy box, `[lo, hi]`.
pub type XyBox = [[i32; 2]; 2];

fn meets(a: XyBox, b: XyBox) -> bool {
    (0..2).all(|k| a[0][k] <= b[1][k] && a[1][k] >= b[0][k])
}

/// What [`lay_in`] culls a drape's lay by, built once per drape: the z reach of its fill
/// about the base, and per node the xy box (about the anchor, before the plant's turn) of
/// every column the node's edge and every edge under it can fill.
///
/// An edge's walk is monotone in x and in y, so its columns, and the step faces it fills
/// (in a walked column or the parent's), lie in the box of its two ends: a node's box is
/// its parent's column, its own and its children's boxes. A turn about z, or any axis
/// permutation with signs, maps a box to the box of its turned corners.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Voxels under the base the fill can reach: the window and the sink.
    below: i32,
    /// Voxels over the base the fill can reach: the window and the thickest column.
    above: i32,
    /// Per node, its subtree's xy box.
    boxes: Vec<XyBox>,
}

impl Cut {
    /// The cut of `drape`.
    pub fn new(drape: &Drape) -> Self {
        let nodes = &drape.skeleton.nodes;
        let pad = drape.shoulder_pad();
        let mut boxes: Vec<XyBox> = (0..nodes.len())
            .map(|i| {
                let o = drape.offset(i);
                let p = nodes[i].parent.map_or(o, |p| drape.offset(p as usize));
                [
                    [0, 1].map(|k| o[k].min(p[k]) - pad),
                    [0, 1].map(|k| o[k].max(p[k]) + pad),
                ]
            })
            .collect();
        // A parent's index is lower than its children's: walking down, every child's box is
        // complete before it joins its parent's.
        for i in (0..nodes.len()).rev() {
            if let Some(p) = nodes[i].parent {
                let b = boxes[i];
                let pb = &mut boxes[p as usize];
                pb[0] = [0, 1].map(|k| pb[0][k].min(b[0][k]));
                pb[1] = [0, 1].map(|k| pb[1][k].max(b[1][k]));
            }
        }
        // A ground lies in the window, and its top voxel is never the window's top.
        Self {
            below: DRAPE_WINDOW + drape.sink.max(0),
            above: DRAPE_WINDOW - 1 + drape.max_thickness() - 1,
            boxes,
        }
    }

    /// The inclusive z range a drape based at `base` can fill.
    pub fn z_band(&self, base: i32) -> [i32; 2] {
        [base - self.below, base + self.above]
    }

    /// Node `i`'s subtree box for a plant at `at` turned by `rot`, in world columns.
    fn turned(&self, i: usize, at: [i32; 2], rot: Rot) -> XyBox {
        let [lo, hi] = self.boxes[i];
        let mut out = [[i32::MAX; 2], [i32::MIN; 2]];
        for c in [lo, [lo[0], hi[1]], [hi[0], lo[1]], hi] {
            let r = rot.apply([c[0], c[1], 0]);
            for k in 0..2 {
                out[0][k] = out[0][k].min(at[k] + r[k]);
                out[1][k] = out[1][k].max(at[k] + r[k]);
            }
        }
        out
    }
}

/// Reads columns of a source: through [`WorldSource::column`] when the source answers it
/// directly ([`WorldSource::direct_column`]), else from whole chunks generated once each for
/// the reader's life.
pub struct ColumnReader<'a, S> {
    source: &'a S,
    chunks: HashMap<ChunkCoord, Chunk>,
}

impl<'a, S: WorldSource> ColumnReader<'a, S> {
    /// A reader of `source` holding no chunk yet.
    pub fn new(source: &'a S) -> Self {
        Self {
            source,
            chunks: HashMap::new(),
        }
    }

    /// The materials of column `xy` over `z`, lowest first, into `out` (`z.len()` long).
    pub fn read(&mut self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        if self.source.direct_column() {
            self.source.column(xy, z, out);
            return;
        }
        for (o, zz) in out.iter_mut().zip(z) {
            let v = VoxelCoord([xy[0], xy[1], zz]);
            let c = v.chunk();
            let source = self.source;
            let chunk = self.chunks.entry(c).or_insert_with(|| {
                let mut chunk = Chunk::default();
                source.chunk(c, &mut chunk);
                chunk
            });
            *o = chunk.brick(v.brick_slot()).get(v.index_in_brick());
        }
    }
}

/// The ground of column `xy` for a plant based at `base` (module docs), `is_ground` the
/// planting's.
pub fn ground_of<S: WorldSource>(
    reader: &mut ColumnReader<'_, S>,
    is_ground: &dyn Fn(MaterialId) -> bool,
    xy: [i32; 2],
    base: i32,
) -> Option<i32> {
    let lo = base - DRAPE_WINDOW;
    let n = (2 * DRAPE_WINDOW + 1) as usize;
    let mut buf = [AIR; (2 * DRAPE_WINDOW + 1) as usize];
    reader.read(xy, lo..lo + n as i32, &mut buf);
    let top = buf.iter().rposition(|&m| m != AIR)?;
    if top == n - 1 || !is_ground(buf[top]) {
        return None;
    }
    Some(lo + top as i32)
}

/// A laid drape: per column, its ground and the fill's inclusive z range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Laid {
    /// Per column xy: its ground z, then the fill's lowest and highest z.
    pub columns: BTreeMap<[i32; 2], (i32, i32, i32)>,
}

impl Laid {
    fn fill(&mut self, c: [i32; 2], g: i32, lo: i32, hi: i32) {
        let e = self.columns.entry(c).or_insert((g, lo, hi));
        e.1 = e.1.min(lo);
        e.2 = e.2.max(hi);
    }

    /// Every filled voxel with `material`, appended to `out`.
    pub fn voxels(&self, material: MaterialId, out: &mut Vec<([i32; 3], MaterialId)>) {
        for (&[x, y], &(_, lo, hi)) in &self.columns {
            out.extend((lo..=hi).map(|z| ([x, y, z], material)));
        }
    }
}

/// The columns from `a` to `b`, 4-connected, `a` excluded and `b` included: a step along the
/// axis whose next cell boundary the straight line crosses first, ties to x.
pub fn walk(a: [i32; 2], b: [i32; 2]) -> Vec<[i32; 2]> {
    let n = [0, 1].map(|k| i64::from((b[k] - a[k]).abs()));
    let s = [0, 1].map(|k| (b[k] - a[k]).signum());
    let mut out = Vec::with_capacity((n[0] + n[1]) as usize);
    let mut p = a;
    let (mut i, mut j) = (0i64, 0i64);
    while i < n[0] || j < n[1] {
        // Crossing x's next boundary at (2i + 1) / (2 nx) of the way, y's at (2j + 1) / (2 ny).
        let x_first = j >= n[1] || (i < n[0] && (2 * i + 1) * n[1] <= (2 * j + 1) * n[0]);
        if x_first {
            p[0] += s[0];
            i += 1;
        } else {
            p[1] += s[1];
            j += 1;
        }
        out.push(p);
    }
    out
}

/// Lays `drape` for a plant whose anchor is at `at`, turned by `rot` (module docs): the
/// whole drape, every column read. [`lay_in`] lays only what can reach a box.
pub fn lay<S: WorldSource>(
    drape: &Drape,
    at: VoxelCoord,
    rot: Rot,
    reader: &mut ColumnReader<'_, S>,
    is_ground: &dyn Fn(MaterialId) -> bool,
) -> Laid {
    lay_cut(drape, None, at, rot, reader, is_ground)
}

/// The part of [`lay`]'s drape that can reach the inclusive voxel box `bounds`, `cut` being
/// [`Cut::new`] of `drape`: nothing when the box misses the drape's [`Cut::z_band`], and
/// otherwise no node whose subtree box misses the box's columns, nor any node under it.
/// Inside `bounds` its voxels equal [`lay`]'s: a node left out fills no column in the box,
/// and every node kept is laid on the same ancestors and the same grounds.
#[allow(
    clippy::too_many_arguments,
    reason = "clipped drape placement takes cut, pose, bounds, reader and ground predicate"
)]
pub fn lay_in<S: WorldSource>(
    drape: &Drape,
    cut: &Cut,
    at: VoxelCoord,
    rot: Rot,
    bounds: [[i32; 3]; 2],
    reader: &mut ColumnReader<'_, S>,
    is_ground: &dyn Fn(MaterialId) -> bool,
) -> Laid {
    let [zlo, zhi] = cut.z_band(at.0[2]);
    let [lo, hi] = bounds;
    if zhi < lo[2] || zlo > hi[2] {
        return Laid::default();
    }
    let xy = [[lo[0], lo[1]], [hi[0], hi[1]]];
    lay_cut(drape, Some((cut, xy)), at, rot, reader, is_ground)
}

fn lay_cut<S: WorldSource>(
    drape: &Drape,
    within: Option<(&Cut, XyBox)>,
    at: VoxelCoord,
    rot: Rot,
    reader: &mut ColumnReader<'_, S>,
    is_ground: &dyn Fn(MaterialId) -> bool,
) -> Laid {
    let nodes = &drape.skeleton.nodes;
    let base = at.0[2];
    let mut grounds: HashMap<[i32; 2], Option<i32>> = HashMap::new();
    let mut ground = |c: [i32; 2], reader: &mut ColumnReader<'_, S>| -> Option<i32> {
        *grounds
            .entry(c)
            .or_insert_with(|| ground_of(reader, is_ground, c, base))
    };
    let column = |i: usize| -> [i32; 2] {
        let o = drape.offset(i);
        let r = rot.apply([o[0], o[1], 0]);
        [at.0[0] + r[0], at.0[1] + r[1]]
    };
    let sink = drape.sink;
    let anchor_xy = [at.0[0], at.0[1]];
    let max_r2 = drape.max_dist2();
    let mut laid = Laid::default();
    // Each node's laid column and ground, `None` when it is not laid.
    let mut placed: Vec<Option<([i32; 2], i32)>> = vec![None; nodes.len()];
    // A node left out by the cut, or not laid, leaves every node under it unplaced.
    let left_out = |i: usize| {
        within.is_some_and(|(cut, xy)| !meets(cut.turned(i, [at.0[0], at.0[1]], rot), xy))
    };
    for i in 0..nodes.len() {
        let c = column(i);
        let t = drape.thickness(i);
        let Some(parent) = nodes[i].parent else {
            if !left_out(i)
                && let Some(g) = ground(c, reader)
            {
                let (h, _) = drape.dorsal_at(t, c, anchor_xy, max_r2);
                placed[i] = Some((c, g));
                laid.fill(c, g, g - sink, g + h - 1);
            }
            continue;
        };
        let Some(mut prev) = placed[parent as usize] else {
            continue;
        };
        if left_out(i) {
            continue;
        }
        let mut ok = true;
        for step in walk(prev.0, c) {
            let Some(g) = ground(step, reader) else {
                ok = false;
                break;
            };
            let (h, sw) = drape.dorsal_at(t, step, anchor_xy, max_r2);
            laid.fill(step, g, g - sink, g + h - 1);
            if g < prev.1 {
                laid.fill(prev.0, prev.1, g, prev.1);
            } else if g > prev.1 {
                laid.fill(step, g, prev.1, g);
            }
            if sw > 0 {
                let perp = if (step[0] - prev.0[0]).abs() >= (step[1] - prev.0[1]).abs() {
                    [0, 1]
                } else {
                    [1, 0]
                };
                for s in 1..=sw {
                    let sh = (h - s).max(1);
                    for side in [-1, 1] {
                        let sc = [step[0] + perp[0] * side * s, step[1] + perp[1] * side * s];
                        if let Some(sg) = ground(sc, reader) {
                            laid.fill(sc, sg, sg - sink, sg + sh - 1);
                            if sg < g {
                                laid.fill(step, g, sg, g);
                            } else if sg > g {
                                laid.fill(sc, sg, g, sg);
                            }
                        }
                    }
                }
            }
            prev = (step, g);
        }
        if ok {
            placed[i] = Some(prev);
        }
    }
    laid
}

/// How far under a resting item's lowest voxel in a column its ground is searched.
pub const REST_DEPTH: i32 = 64;

/// A column a fill writes under, in a prefab's frame: its xy, its lowest written voxel's z
/// and that voxel's material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillColumn {
    /// The column's xy in the prefab's frame.
    pub xy: [u32; 2],
    /// Its lowest written voxel's z.
    pub z: u32,
    /// That voxel's material.
    pub material: MaterialId,
}

/// The columns of `prefab` whose lowest written voxel lies under local z `limit`, y then x
/// ascending: every column for a resting item, the foot's for a footing.
pub fn fill_columns(prefab: &Prefab, limit: i32) -> Vec<FillColumn> {
    fill_columns_filtered(prefab, limit, None)
}

/// Like [`fill_columns`], additionally restricting emitted columns to those whose lowest written
/// voxel holds one of `allowed` when `Some` (e.g. basal bark/wood/stone, never overhanging
/// foliage or needle crowns).
pub fn fill_columns_filtered(
    prefab: &Prefab,
    limit: i32,
    allowed: Option<&[MaterialId]>,
) -> Vec<FillColumn> {
    let s = prefab.size().map(|v| v as i32);
    let top = s[2].min(limit.max(0));
    let mut out = Vec::new();
    for y in 0..s[1] {
        for x in 0..s[0] {
            if let Some((z, m)) = (0..top).find_map(|z| prefab.get([x, y, z]).map(|m| (z, m)))
                && allowed.is_none_or(|mats| mats.contains(&m))
            {
                out.push(FillColumn {
                    xy: [x as u32, y as u32],
                    z: z as u32,
                    material: m,
                });
            }
        }
    }
    out
}

/// The fill under the columns `cols` (in `view`'s stored frame, a turn about z) of a prefab
/// placed through `view` with its minimum corner at `lo` (module docs), appended to `out`:
/// per column, the top non-air voxel within [`REST_DEPTH`] under its lowest voxel is the
/// ground, when `is_ground` accepts it, and the voxels over it up to under the lowest one take
/// that voxel's material. A column whose fill cannot meet `bounds` (an inclusive voxel box) is
/// passed over without a read.
pub fn fill<S: WorldSource>(
    cols: &[FillColumn],
    view: &Turned,
    lo: [i32; 3],
    bounds: [[i32; 3]; 2],
    reader: &mut ColumnReader<'_, S>,
    is_ground: &dyn Fn(MaterialId) -> bool,
    out: &mut Vec<([i32; 3], MaterialId)>,
) {
    let [blo, bhi] = bounds;
    let mut buf = [AIR; REST_DEPTH as usize];
    for col in cols {
        let d = view.dest([col.xy[0], col.xy[1], col.z]).map(|v| v as i32);
        let c = [lo[0] + d[0], lo[1] + d[1]];
        let bottom = lo[2] + d[2];
        if (0..2).any(|k| c[k] < blo[k] || c[k] > bhi[k])
            || bottom - REST_DEPTH > bhi[2]
            || bottom <= blo[2]
        {
            continue;
        }
        reader.read(c, bottom - REST_DEPTH..bottom, &mut buf);
        let Some(top) = buf.iter().rposition(|&v| v != AIR) else {
            continue;
        };
        if !is_ground(buf[top]) {
            continue;
        }
        let g = bottom - REST_DEPTH + top as i32;
        out.extend((g + 1..bottom).map(|zz| ([c[0], c[1], zz], col.material)));
    }
}

#[cfg(test)]
pub(crate) mod tests;
