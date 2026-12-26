//! Deterministic integer resampling of a posed [`Model`] onto the world voxel grid (ADR-0069).
//!
//! Each visible part in the chosen variant maps world sub-centers into its active volume with
//! the same exact fixed-point transform [`crate::EntitySet::raycast`] walks (ADR-0064):
//! `local_k = pivot_k * 64 * coarse * s_k + detail * (M^T (world - part_pivot))_k`, in units of
//! `16384 * coarse * s_k` per model voxel. World voxels inside each part's conservative world
//! box take `detail^3` samples (`1` at detail 1, `8` at detail 2, `64` at detail 4), apply
//! [`Coverage`], pick the majority solid material (ties to the lowest [`MaterialId`]) after the
//! variant's material remap, and resolve part overlaps in ascending part order (`part 0` wins,
//! matching [`crate::EntitySet::raycast`]).

use std::collections::BTreeMap;

use svet_world::{AIR, MaterialId, Prefab, VoxelCoord};

use crate::model::Model;
use crate::pose::{PartFrame, Pose, PoseError, SCALE_ONE};
use crate::quat::{Q14_ONE, rotate_back_q14};
use crate::raycast::in_origin_domain;

/// `Q14_ONE / SCALE_ONE` (`16384 / 256 = 64`).
const Q14_OVER_SCALE: i128 = Q14_ONE as i128 / SCALE_ONE as i128;

/// Maximum baked [`Prefab`] edge along any world axis, in world voxels.
const MAX_BAKE_EDGE: i64 = 256;

/// Conservative union span up to which [`Canvas`] uses a flat contiguous `Vec<MaterialId>`
/// instead of sparse `8^3` bricks (`256` plus conservative `part_aabb_of` rounding margin).
const DENSE_SPAN_CAP: i64 = 288;

/// Sub-voxel occupancy threshold for resampling a posed entity part onto a world voxel
/// (ADR-0069).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Coverage {
    /// Solid when at least half of the part's `detail^3` sub-centers in the world voxel hit
    /// solid model voxels (`1/1` at detail 1, `>= 4/8` at detail 2, `>= 32/64` at detail 4).
    #[default]
    Half,
    /// Solid when at least one of the part's `detail^3` sub-centers hits a solid model voxel.
    Any,
}

/// A posed entity resampled onto the world voxel grid by [`bake_pose`] (ADR-0069).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baked {
    /// Masked world-grid prefab trimmed to the posed entity's solid voxels.
    pub prefab: Prefab,
    /// World voxel coordinate where `prefab` local `(0, 0, 0)` lands.
    pub origin: VoxelCoord,
}

/// Why [`bake_pose`] refused to resample a posed entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntityBakeError {
    /// The pose or variant index does not fit the model.
    Pose(PoseError),
    /// A visible part's world placement lies outside the `i32` world-voxel domain.
    OutOfBounds,
    /// The baked solid voxels span more than `256` world voxels along at least one axis.
    TooLarge,
    /// No world voxel met the [`Coverage`] rule (every part hidden, empty, or sub-threshold).
    Empty,
}

impl From<PoseError> for EntityBakeError {
    fn from(err: PoseError) -> Self {
        Self::Pose(err)
    }
}

impl std::fmt::Display for EntityBakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Pose(e) => e.fmt(f),
            Self::OutOfBounds => write!(f, "posed entity lies outside the i32 world-voxel domain"),
            Self::TooLarge => write!(
                f,
                "baked entity exceeds {MAX_BAKE_EDGE} world voxels along an axis"
            ),
            Self::Empty => write!(f, "baked entity holds no solid world voxels"),
        }
    }
}

impl std::error::Error for EntityBakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Pose(e) => Some(e),
            _ => None,
        }
    }
}

/// Scratch accumulator over world voxels, storing `AIR` (`0`) for unwritten cells and the
/// winning part's remapped non-zero [`MaterialId`] for solid cells.
enum Backing {
    Dense {
        lo: [i32; 3],
        size: [usize; 3],
        cells: Vec<MaterialId>,
    },
    Sparse {
        bricks: BTreeMap<[i32; 3], Box<[MaterialId; 512]>>,
    },
}

struct Canvas {
    backing: Backing,
    any_solid: bool,
    solid_min: [i32; 3],
    solid_max: [i32; 3],
}

impl Canvas {
    fn new(union_lo: [i32; 3], union_hi: [i32; 3]) -> Self {
        let spans = [0, 1, 2].map(|k| i64::from(union_hi[k]) - i64::from(union_lo[k]) + 1);
        let backing = if spans.iter().all(|&s| s <= DENSE_SPAN_CAP) {
            let size = spans.map(|s| s as usize);
            Backing::Dense {
                lo: union_lo,
                size,
                cells: vec![AIR; size[0] * size[1] * size[2]],
            }
        } else {
            Backing::Sparse {
                bricks: BTreeMap::new(),
            }
        };
        Self {
            backing,
            any_solid: false,
            solid_min: [0; 3],
            solid_max: [0; 3],
        }
    }

    #[inline]
    fn get(&self, w: [i32; 3]) -> MaterialId {
        match &self.backing {
            Backing::Dense { lo, size, cells } => {
                let x = (w[0] - lo[0]) as usize;
                let y = (w[1] - lo[1]) as usize;
                let z = (w[2] - lo[2]) as usize;
                cells[x + size[0] * (y + size[1] * z)]
            }
            Backing::Sparse { bricks } => {
                let b = w.map(|c| c.div_euclid(8));
                let Some(brick) = bricks.get(&b) else {
                    return AIR;
                };
                let lx = w[0].rem_euclid(8) as usize;
                let ly = w[1].rem_euclid(8) as usize;
                let lz = w[2].rem_euclid(8) as usize;
                brick[lx + 8 * (ly + 8 * lz)]
            }
        }
    }

    #[inline]
    fn is_filled(&self, w: [i32; 3]) -> bool {
        self.get(w) != AIR
    }

    #[inline]
    fn set_solid(&mut self, w: [i32; 3], mat: MaterialId) -> Result<(), EntityBakeError> {
        debug_assert_ne!(mat, AIR);
        if !self.any_solid {
            self.solid_min = w;
            self.solid_max = w;
            self.any_solid = true;
        } else {
            for ((s_min, s_max), wc) in self.solid_min.iter_mut().zip(&mut self.solid_max).zip(w) {
                let lo = (*s_min).min(wc);
                let hi = (*s_max).max(wc);
                if i64::from(hi) - i64::from(lo) + 1 > MAX_BAKE_EDGE {
                    return Err(EntityBakeError::TooLarge);
                }
                *s_min = lo;
                *s_max = hi;
            }
        }
        match &mut self.backing {
            Backing::Dense { lo, size, cells } => {
                let x = (w[0] - lo[0]) as usize;
                let y = (w[1] - lo[1]) as usize;
                let z = (w[2] - lo[2]) as usize;
                cells[x + size[0] * (y + size[1] * z)] = mat;
            }
            Backing::Sparse { bricks } => {
                let b = w.map(|c| c.div_euclid(8));
                let brick = bricks.entry(b).or_insert_with(|| Box::new([AIR; 512]));
                let lx = w[0].rem_euclid(8) as usize;
                let ly = w[1].rem_euclid(8) as usize;
                let lz = w[2].rem_euclid(8) as usize;
                brick[lx + 8 * (ly + 8 * lz)] = mat;
            }
        }
        Ok(())
    }
}

/// Resamples `model` at `pose` under `variant` and `rule` onto a world-grid [`Prefab`]
/// (ADR-0069).
///
/// Pure integer arithmetic throughout: produces the exact same [`Prefab`] (and [`Prefab::id`])
/// on every platform. Hidden parts in `variant` are omitted, alternate volumes and local pivots
/// are substituted per [`Variant::volume`](crate::Variant::volume), solid materials pass through
/// [`Model::remap_material`], and overlapping parts resolve in ascending part index order (`0`
/// first, matching [`crate::EntitySet::raycast`]).
pub fn bake_pose(
    model: &Model,
    pose: &Pose,
    variant: u8,
    rule: Coverage,
) -> Result<Baked, EntityBakeError> {
    pose.check(model)?;
    let count = model.variant_count();
    if usize::from(variant) >= count {
        return Err(EntityBakeError::Pose(PoseError::UnknownVariant {
            variant,
            count,
        }));
    }

    let mut frames = Vec::with_capacity(model.parts().len());
    pose.frames_into_variant(model, variant, &mut frames);

    let mut part_boxes: Vec<(usize, [i32; 3], [i32; 3])> = Vec::with_capacity(frames.len());
    let mut union_lo = [i32::MAX; 3];
    let mut union_hi = [i32::MIN; 3];

    for (i, frame) in frames.iter().enumerate() {
        if model.part_hidden(i, variant) {
            continue;
        }
        if !in_origin_domain(frame.pivot)
            || !in_origin_domain(frame.lo)
            || !in_origin_domain(frame.hi)
        {
            return Err(EntityBakeError::OutOfBounds);
        }
        if (0..3).any(|k| frame.lo[k] >= frame.hi[k]) {
            continue;
        }
        let v_lo = frame.lo.map(|c| c.div_euclid(256) as i32);
        let v_hi = frame.hi.map(|c| (c - 1).div_euclid(256) as i32);
        union_lo = [0, 1, 2].map(|k| union_lo[k].min(v_lo[k]));
        union_hi = [0, 1, 2].map(|k| union_hi[k].max(v_hi[k]));
        part_boxes.push((i, v_lo, v_hi));
    }

    if part_boxes.is_empty() {
        return Err(EntityBakeError::Empty);
    }

    let mut canvas = Canvas::new(union_lo, union_hi);
    let mut vox_scratch = Vec::new();
    for &(i, v_lo, v_hi) in &part_boxes {
        sample_part(
            model,
            variant,
            rule,
            i,
            &frames[i],
            v_lo,
            v_hi,
            &mut vox_scratch,
            &mut canvas,
        )?;
    }

    if !canvas.any_solid {
        return Err(EntityBakeError::Empty);
    }

    let origin = VoxelCoord(canvas.solid_min);
    let out_size = [0, 1, 2].map(|k| (canvas.solid_max[k] - canvas.solid_min[k] + 1) as u32);
    let prefab = Prefab::from_fn(out_size, |[lx, ly, lz]| {
        let w = [
            origin.0[0] + lx as i32,
            origin.0[1] + ly as i32,
            origin.0[2] + lz as i32,
        ];
        let m = canvas.get(w);
        (m != AIR).then_some(m)
    });

    Ok(Baked { prefab, origin })
}

#[allow(
    clippy::too_many_arguments,
    reason = "internal per-part resampling kernel taking precomputed bounds and scratch buffers"
)]
fn sample_part(
    model: &Model,
    variant: u8,
    rule: Coverage,
    part_idx: usize,
    frame: &PartFrame,
    v_lo: [i32; 3],
    v_hi: [i32; 3],
    vox: &mut Vec<MaterialId>,
    canvas: &mut Canvas,
) -> Result<(), EntityBakeError> {
    let part = &model.parts()[part_idx];
    let volume = model.part_volume(part_idx, variant);
    let local_pivot = model.part_pivot(part_idx, variant);
    let size = volume.size();
    let sx = size[0] as usize;
    let sy = size[1] as usize;
    let sz = size[2] as usize;

    vox.clear();
    vox.resize(sx * sy * sz, AIR);
    let mut has_solid = false;
    volume.for_each_written(|[x, y, z], m| {
        if m != AIR {
            vox[x as usize + sx * (y as usize + sy * z as usize)] =
                model.remap_material(variant, m);
            has_solid = true;
        }
    });
    if !has_solid {
        return Ok(());
    }

    let sub = usize::from(part.detail);
    let total_sub = sub * sub * sub;
    let threshold = match rule {
        Coverage::Half => total_sub.div_ceil(2),
        Coverage::Any => 1,
    };
    let sub_step = 256 / i64::from(part.detail);
    let first_off = sub_step / 2;

    let detail = i128::from(part.detail);
    let coarse = i128::from(part.coarse);
    let scale = frame.s.map(i128::from);
    let one_u64 = [0, 1, 2].map(|k| (i128::from(Q14_ONE) * coarse * scale[k]) as u64);
    let hi_i128 = [0, 1, 2].map(|k| i128::from(size[k]) * i128::from(one_u64[k]));
    let piv_term =
        [0, 1, 2].map(|k| i128::from(local_pivot[k]) * Q14_OVER_SCALE * coarse * scale[k]);

    let step_world =
        [0, 1, 2].map(|axis| [0, 1, 2].map(|k| detail * i128::from(frame.m[axis][k]) * 256));
    let step_sub = [0, 1, 2].map(|axis| {
        [0, 1, 2].map(|k| detail * i128::from(frame.m[axis][k]) * i128::from(sub_step))
    });

    let span_steps = (sub - 1) as i128;
    let min_delta = [0, 1, 2].map(|k| {
        span_steps * (step_sub[0][k].min(0) + step_sub[1][k].min(0) + step_sub[2][k].min(0))
    });
    let max_delta = [0, 1, 2].map(|k| {
        span_steps * (step_sub[0][k].max(0) + step_sub[1][k].max(0) + step_sub[2][k].max(0))
    });

    let w0 = [0, 1, 2].map(|axis| i64::from(v_lo[axis]) * 256 + first_off);
    let rel0 = [0, 1, 2].map(|axis| i128::from(w0[axis]) - i128::from(frame.pivot[axis]));
    let back0 = rotate_back_q14(&frame.m, rel0);
    let base0 = [0, 1, 2].map(|k| piv_term[k] + detail * back0[k]);

    let mut lz_w = base0;
    for wz in v_lo[2]..=v_hi[2] {
        let mut ly_w = lz_w;
        for wy in v_lo[1]..=v_hi[1] {
            let mut lx_w = ly_w;
            for wx in v_lo[0]..=v_hi[0] {
                let w = [wx, wy, wz];
                if !canvas.is_filled(w)
                    && (0..3)
                        .all(|k| lx_w[k] + max_delta[k] >= 0 && lx_w[k] + min_delta[k] < hi_i128[k])
                {
                    let mat = if sub == 1 {
                        lookup_one(lx_w, one_u64, hi_i128, sx, sy, vox)
                    } else {
                        sample_subgrid(
                            lx_w, &step_sub, sub, threshold, one_u64, hi_i128, sx, sy, vox,
                        )
                    };
                    if mat != AIR {
                        canvas.set_solid(w, mat)?;
                    }
                }
                lx_w = add3(lx_w, step_world[0]);
            }
            ly_w = add3(ly_w, step_world[1]);
        }
        lz_w = add3(lz_w, step_world[2]);
    }
    Ok(())
}

#[inline]
fn add3(a: [i128; 3], b: [i128; 3]) -> [i128; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn lookup_one(
    l: [i128; 3],
    one_u64: [u64; 3],
    hi_i128: [i128; 3],
    sx: usize,
    sy: usize,
    vox: &[MaterialId],
) -> MaterialId {
    if l[0] < 0
        || l[0] >= hi_i128[0]
        || l[1] < 0
        || l[1] >= hi_i128[1]
        || l[2] < 0
        || l[2] >= hi_i128[2]
    {
        return AIR;
    }
    let vx = (l[0] as u64 / one_u64[0]) as usize;
    let vy = (l[1] as u64 / one_u64[1]) as usize;
    let vz = (l[2] as u64 / one_u64[2]) as usize;
    vox[vx + sx * (vy + sy * vz)]
}

#[allow(
    clippy::too_many_arguments,
    reason = "inner sub-voxel sampling loop taking precomputed fixed-point step vectors and extents"
)]
fn sample_subgrid(
    base: [i128; 3],
    step_sub: &[[i128; 3]; 3],
    sub: usize,
    threshold: usize,
    one_u64: [u64; 3],
    hi_i128: [i128; 3],
    sx: usize,
    sy: usize,
    vox: &[MaterialId],
) -> MaterialId {
    let mut samples = [AIR; 64];
    let mut count = 0usize;
    let mut lz = base;
    for _ in 0..sub {
        let mut ly = lz;
        for _ in 0..sub {
            let mut lx = ly;
            for _ in 0..sub {
                let m = lookup_one(lx, one_u64, hi_i128, sx, sy, vox);
                if m != AIR {
                    samples[count] = m;
                    count += 1;
                }
                lx = add3(lx, step_sub[0]);
            }
            ly = add3(ly, step_sub[1]);
        }
        lz = add3(lz, step_sub[2]);
    }
    if count < threshold {
        return AIR;
    }
    majority_material(&mut samples[..count])
}

/// Most frequent material in a non-empty solid slice, ties broken toward the lowest
/// [`MaterialId`].
fn majority_material(samples: &mut [MaterialId]) -> MaterialId {
    let first = samples[0];
    if samples.len() == 1 || samples[1..].iter().all(|&m| m == first) {
        return first;
    }
    samples.sort_unstable();
    let mut best = samples[0];
    let mut best_n = 0usize;
    let mut i = 0usize;
    while i < samples.len() {
        let m = samples[i];
        let mut j = i + 1;
        while j < samples.len() && samples[j] == m {
            j += 1;
        }
        if j - i > best_n {
            best = m;
            best_n = j - i;
        }
        i = j;
    }
    best
}
