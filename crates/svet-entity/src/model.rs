//! A model: up to [`MAX_PARTS`] rigid parts, each a voxel volume with a parent, a pivot and a
//! grain (a detail or a coarse factor), plus optional [`Alternate`] volumes and [`Variant`]
//! recipes (ADR-0068).

use std::sync::Arc;

use svet_world::fixed::isqrt;
use svet_world::hash::Fnv1a;
use svet_world::{AIR, MaterialId, Prefab};

/// Parts a model holds at most.
pub const MAX_PARTS: usize = 32;
/// A part volume's largest edge, in model voxels.
pub const MAX_EDGE: u32 = 64;
/// A part's largest [`Part::coarse`]: 16 x [`MAX_EDGE`] is 1024 world voxels a side.
pub const MAX_COARSE: u8 = 16;
/// Alternate volumes a model holds at most (ADR-0068).
pub const MAX_ALTERNATES: usize = 16;
/// Variants a model holds at most, including base variant `0` (ADR-0068).
pub const MAX_VARIANTS: usize = 16;

/// One rigid part of a [`Model`].
///
/// The part's own space is its volume's voxel grid: voxel `(i, j, k)` spans `[i, i + 1)` model
/// voxels on each axis, and a model voxel is `coarse / detail` world voxels: `1 / detail` for a
/// fine part, `coarse` for a coarse one (a part is one or the other). The pivot is the point the
/// part turns about and the point its pose places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The voxels; at most [`MAX_EDGE`] a side. A voxel that is unwritten or [`svet_world::AIR`]
    /// is empty.
    pub volume: Arc<Prefab>,
    /// The part this one hangs from: an earlier part. `None` hangs it from the entity's root.
    pub parent: Option<u8>,
    /// The pivot in the part's space, in 1/256 model voxel.
    pub pivot: [i32; 3],
    /// Model voxels per world voxel along an axis: 1, 2 or 4.
    pub detail: u8,
    /// World voxels per model voxel along an axis: 1 to [`MAX_COARSE`]. Over 1 only with
    /// `detail` 1.
    pub coarse: u8,
}

/// An alternate volume a [`Variant`] can substitute for a [`Part`]'s own volume (ADR-0068).
///
/// It inherits the substituted part's parent, `detail` and `coarse`, and carries its own voxel
/// volume and local `pivot` in 1/256 model voxel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternate {
    /// The voxels; at most [`MAX_EDGE`] a side.
    pub volume: Arc<Prefab>,
    /// The pivot in the alternate's space, in 1/256 model voxel.
    pub pivot: [i32; 3],
}

/// One visual and raycast variant recipe of a [`Model`] (ADR-0068).
///
/// Variant `0` is always the base model; a model holds up to `MAX_VARIANTS - 1` (`15`) non-base
/// variants (`1..=15`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variant {
    /// Bit `i` hides part `i` (`0..MAX_PARTS`) while keeping its index, pose and GPU slot.
    pub hidden: u32,
    /// Per-part volume override: `0` uses the part's own volume, `k` (`1..=alternates.len()`)
    /// uses `alternates[k - 1]`.
    pub volume: [u8; MAX_PARTS],
    /// Material remaps `(from, to)` applied to every solid voxel of every part. Strictly sorted
    /// ascending by `from`; neither `from` nor `to` may be [`AIR`].
    pub remap: Vec<(MaterialId, MaterialId)>,
}

/// Why [`Model::new`] or [`Model::with_variants`] refused its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelError {
    /// No parts at all.
    NoParts,
    /// More than [`MAX_PARTS`] parts.
    TooManyParts {
        /// The number of parts given.
        count: usize,
    },
    /// A parent that is not an earlier part: itself, a later part or one past the end. Only such
    /// a parent can close a cycle, so every parent chain ends at the root.
    ParentCycle {
        /// The offending part's index.
        part: u8,
        /// The parent it names.
        parent: u8,
    },
    /// A volume with an edge longer than [`MAX_EDGE`].
    OversizedVolume {
        /// The offending part's index.
        part: u8,
        /// The volume's size, in model voxels.
        size: [u32; 3],
    },
    /// A detail other than 1, 2 or 4.
    BadDetail {
        /// The offending part's index.
        part: u8,
        /// The detail given.
        detail: u8,
    },
    /// A coarse factor outside 1 to [`MAX_COARSE`], or over 1 on a part whose detail is not 1.
    BadCoarse {
        /// The offending part's index.
        part: u8,
        /// The coarse factor given.
        coarse: u8,
        /// The part's detail.
        detail: u8,
    },
    /// More than [`MAX_ALTERNATES`] alternate volumes.
    TooManyAlternates {
        /// The number of alternates given.
        count: usize,
    },
    /// An alternate volume with an edge longer than [`MAX_EDGE`].
    OversizedAlternate {
        /// The offending alternate's 0-based index.
        alternate: u8,
        /// The volume's size, in model voxels.
        size: [u32; 3],
    },
    /// More than `MAX_VARIANTS - 1` non-base variants.
    TooManyVariants {
        /// The number of non-base variants given.
        count: usize,
    },
    /// A variant hides or swaps a part index past the model's end.
    VariantUnknownPart {
        /// The offending variant's 1-based index.
        variant: u8,
        /// The out-of-range part index.
        part: u8,
    },
    /// A variant swaps a part to an alternate index past the alternates list.
    VariantUnknownAlternate {
        /// The offending variant's 1-based index.
        variant: u8,
        /// The part index.
        part: u8,
        /// The 1-based alternate index given.
        alternate: u8,
    },
    /// A variant's remap list is not strictly sorted ascending by `from`.
    UnsortedRemap {
        /// The offending variant's 1-based index.
        variant: u8,
    },
    /// A variant remaps from or to [`AIR`].
    AirRemap {
        /// The offending variant's 1-based index.
        variant: u8,
    },
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::NoParts => write!(f, "a model needs at least one part"),
            Self::TooManyParts { count } => {
                write!(f, "{count} parts, a model holds at most {MAX_PARTS}")
            }
            Self::ParentCycle { part, parent } => {
                write!(
                    f,
                    "part {part} names part {parent} as its parent, not an earlier part"
                )
            }
            Self::OversizedVolume { part, size } => {
                write!(
                    f,
                    "part {part} is {size:?} voxels, at most {MAX_EDGE} a side"
                )
            }
            Self::BadDetail { part, detail } => {
                write!(f, "part {part} has detail {detail}, not 1, 2 or 4")
            }
            Self::BadCoarse {
                part,
                coarse,
                detail,
            } => {
                write!(
                    f,
                    "part {part} has coarse {coarse} at detail {detail}: coarse is 1 to \
                     {MAX_COARSE}, and over 1 only at detail 1"
                )
            }
            Self::TooManyAlternates { count } => {
                write!(
                    f,
                    "{count} alternates, a model holds at most {MAX_ALTERNATES}"
                )
            }
            Self::OversizedAlternate { alternate, size } => {
                write!(
                    f,
                    "alternate {alternate} is {size:?} voxels, at most {MAX_EDGE} a side"
                )
            }
            Self::TooManyVariants { count } => {
                write!(
                    f,
                    "{count} non-base variants, a model holds at most {} ({MAX_VARIANTS} including base)",
                    MAX_VARIANTS - 1
                )
            }
            Self::VariantUnknownPart { variant, part } => {
                write!(
                    f,
                    "variant {variant} references part {part}, past the model's end"
                )
            }
            Self::VariantUnknownAlternate {
                variant,
                part,
                alternate,
            } => {
                write!(
                    f,
                    "variant {variant} swaps part {part} to unknown alternate {alternate}"
                )
            }
            Self::UnsortedRemap { variant } => {
                write!(
                    f,
                    "variant {variant}'s material remaps are not strictly sorted by source material"
                )
            }
            Self::AirRemap { variant } => {
                write!(f, "variant {variant} remaps from or to air")
            }
        }
    }
}

impl std::error::Error for ModelError {}

/// A validated set of parts, with optional alternates and variants, shared between entities
/// through `Arc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    parts: Vec<Part>,
    alternates: Vec<Alternate>,
    /// Non-base variants (`1..=variants.len()`); variant `0` is always the base model.
    variants: Vec<Variant>,
    /// Per part, a radius about the pivot that holds the whole volume (including any swapped
    /// alternate) under any rotation, in 1/256 world voxel, with a margin of one world voxel
    /// for the rounding of a pose.
    reach: Vec<i64>,
    id: u64,
}

impl Model {
    /// A model of `parts`, refused with a typed error when it is empty, holds more than
    /// [`MAX_PARTS`], names a parent that is not an earlier part, carries a volume over
    /// [`MAX_EDGE`] a side, a detail other than 1, 2 or 4, or a coarse factor outside 1 to
    /// [`MAX_COARSE`] or over 1 beside a detail over 1.
    pub fn new(parts: Vec<Part>) -> Result<Self, ModelError> {
        if parts.is_empty() {
            return Err(ModelError::NoParts);
        }
        if parts.len() > MAX_PARTS {
            return Err(ModelError::TooManyParts { count: parts.len() });
        }
        for (i, p) in parts.iter().enumerate() {
            let part = i as u8;
            if let Some(parent) = p.parent
                && usize::from(parent) >= i
            {
                return Err(ModelError::ParentCycle { part, parent });
            }
            let size = p.volume.size();
            if size.iter().any(|&s| s > MAX_EDGE) {
                return Err(ModelError::OversizedVolume { part, size });
            }
            if !matches!(p.detail, 1 | 2 | 4) {
                return Err(ModelError::BadDetail {
                    part,
                    detail: p.detail,
                });
            }
            if p.coarse == 0 || p.coarse > MAX_COARSE || (p.coarse > 1 && p.detail != 1) {
                return Err(ModelError::BadCoarse {
                    part,
                    coarse: p.coarse,
                    detail: p.detail,
                });
            }
        }
        let reach = parts.iter().map(part_reach).collect();
        let id = model_id(&parts, &[], &[]);
        Ok(Self {
            parts,
            alternates: Vec::new(),
            variants: Vec::new(),
            reach,
            id,
        })
    }

    /// Attaches `alternates` and non-base `variants` (`1..=variants.len()`) to this model
    /// (ADR-0068). Variant `0` is always the base model. Refused when caps are exceeded, an
    /// alternate is oversized, a variant names a missing part or alternate, or a remap list is
    /// unsorted, duplicates a source material, or names [`AIR`].
    pub fn with_variants(
        mut self,
        alternates: Vec<Alternate>,
        variants: Vec<Variant>,
    ) -> Result<Self, ModelError> {
        if alternates.len() > MAX_ALTERNATES {
            return Err(ModelError::TooManyAlternates {
                count: alternates.len(),
            });
        }
        for (i, alt) in alternates.iter().enumerate() {
            let size = alt.volume.size();
            if size.iter().any(|&s| s > MAX_EDGE) {
                return Err(ModelError::OversizedAlternate {
                    alternate: i as u8,
                    size,
                });
            }
        }
        if variants.len() >= MAX_VARIANTS {
            return Err(ModelError::TooManyVariants {
                count: variants.len(),
            });
        }
        let part_count = self.parts.len();
        let valid_mask = if part_count == MAX_PARTS {
            u32::MAX
        } else {
            (1u32 << part_count) - 1
        };
        for (vi, var) in variants.iter().enumerate() {
            let variant = (vi + 1) as u8;
            let extra = var.hidden & !valid_mask;
            if extra != 0 {
                return Err(ModelError::VariantUnknownPart {
                    variant,
                    part: extra.trailing_zeros() as u8,
                });
            }
            for (p, &alt) in var.volume.iter().enumerate() {
                if alt == 0 {
                    continue;
                }
                if p >= part_count {
                    return Err(ModelError::VariantUnknownPart {
                        variant,
                        part: p as u8,
                    });
                }
                if usize::from(alt) > alternates.len() {
                    return Err(ModelError::VariantUnknownAlternate {
                        variant,
                        part: p as u8,
                        alternate: alt,
                    });
                }
            }
            if var.remap.iter().any(|&(from, to)| from == AIR || to == AIR) {
                return Err(ModelError::AirRemap { variant });
            }
            if var.remap.windows(2).any(|w| w[1].0 <= w[0].0) {
                return Err(ModelError::UnsortedRemap { variant });
            }
        }
        let mut reach: Vec<i64> = self.parts.iter().map(part_reach).collect();
        for var in &variants {
            for (p, &alt) in var.volume.iter().enumerate().take(part_count) {
                if alt == 0 {
                    continue;
                }
                let a = &alternates[usize::from(alt - 1)];
                let r = volume_reach(
                    a.volume.size(),
                    a.pivot,
                    self.parts[p].detail,
                    self.parts[p].coarse,
                );
                reach[p] = reach[p].max(r);
            }
        }
        self.id = model_id(&self.parts, &alternates, &variants);
        self.alternates = alternates;
        self.variants = variants;
        self.reach = reach;
        Ok(self)
    }

    /// The parts, in index order; each parent comes before its children.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Alternate volumes declared on the model (1-indexed in [`Variant::volume`]).
    pub fn alternates(&self) -> &[Alternate] {
        &self.alternates
    }

    /// Non-base variants declared on the model (`variants()[i]` is variant index `(i + 1) as u8`).
    pub fn variants(&self) -> &[Variant] {
        &self.variants
    }

    /// Total number of valid variant indices, including base variant `0` (`1..=MAX_VARIANTS`).
    pub fn variant_count(&self) -> usize {
        1 + self.variants.len()
    }

    /// Non-base variant recipe for `index` (`1..=variants().len()`), or `None` for base variant
    /// `0` or an out-of-range index.
    pub fn variant(&self, index: u8) -> Option<&Variant> {
        index
            .checked_sub(1)
            .and_then(|i| self.variants.get(usize::from(i)))
    }

    /// Whether `part` is hidden in `variant` (always `false` for base variant `0`).
    pub fn part_hidden(&self, part: usize, variant: u8) -> bool {
        part < MAX_PARTS
            && self
                .variant(variant)
                .is_some_and(|v| (v.hidden & (1u32 << part)) != 0)
    }

    /// The 1-based alternate index active for `part` in `variant`, or `None` when `part` uses
    /// its own base volume.
    pub fn part_alternate(&self, part: usize, variant: u8) -> Option<u8> {
        let alt = *self.variant(variant)?.volume.get(part)?;
        (alt != 0).then_some(alt)
    }

    /// The active voxel volume for `part` under `variant`. Panics past the last part.
    pub fn part_volume(&self, part: usize, variant: u8) -> &Arc<Prefab> {
        match self.part_alternate(part, variant) {
            Some(alt) => &self.alternates[usize::from(alt - 1)].volume,
            None => &self.parts[part].volume,
        }
    }

    /// The active local pivot (in 1/256 model voxel) for `part` under `variant`. Panics past
    /// the last part.
    pub fn part_pivot(&self, part: usize, variant: u8) -> [i32; 3] {
        match self.part_alternate(part, variant) {
            Some(alt) => self.alternates[usize::from(alt - 1)].pivot,
            None => self.parts[part].pivot,
        }
    }

    /// Applies `variant`'s material remap to `material` (identity for base variant `0` or
    /// unremapped materials).
    pub fn remap_material(&self, variant: u8, material: MaterialId) -> MaterialId {
        let Some(v) = self.variant(variant) else {
            return material;
        };
        v.remap
            .binary_search_by_key(&material, |&(from, _)| from)
            .map_or(material, |i| v.remap[i].1)
    }

    /// FNV-1a 64 over the part count (`u32`), then per part its volume's
    /// [`Prefab::id`] (`u64`), its parent (`u8`, 255 for none), its pivot (three `i32`), its
    /// detail (`u8`) and its coarse factor (`u8`), all little-endian. When alternates or variants
    /// are present, hashes them after the base parts; a model with none hashes bit-identically
    /// to a base-only model.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Part `part`'s reach: a radius about its pivot that holds its whole volume (and any
    /// swapped alternate) under any rotation, in 1/256 world voxel, with a margin of one world
    /// voxel. This is the `SCALE_ONE` rest reach; scaled callers should use
    /// [`crate::ComposedPose::part_aabb`]. Panics past the last part.
    pub fn reach(&self, part: usize) -> i64 {
        self.reach[part]
    }
}

fn model_id(parts: &[Part], alternates: &[Alternate], variants: &[Variant]) -> u64 {
    let mut h = Fnv1a::default();
    h.write(&(parts.len() as u32).to_le_bytes());
    for p in parts {
        h.write(&p.volume.id().to_le_bytes());
        h.write(&[p.parent.unwrap_or(u8::MAX)]);
        for c in p.pivot {
            h.write(&c.to_le_bytes());
        }
        h.write(&[p.detail]);
        h.write(&[p.coarse]);
    }
    if !alternates.is_empty() || !variants.is_empty() {
        h.write(&(alternates.len() as u32).to_le_bytes());
        for a in alternates {
            h.write(&a.volume.id().to_le_bytes());
            for c in a.pivot {
                h.write(&c.to_le_bytes());
            }
        }
        h.write(&(variants.len() as u32).to_le_bytes());
        for v in variants {
            h.write(&v.hidden.to_le_bytes());
            h.write(&v.volume[..parts.len()]);
            h.write(&(v.remap.len() as u32).to_le_bytes());
            for &(from, to) in &v.remap {
                h.write(&from.to_le_bytes());
                h.write(&to.to_le_bytes());
            }
        }
    }
    h.finish()
}

/// The distance from the pivot to the volume's farthest corner, rounded up, in 1/256 world
/// voxel (a model voxel is `coarse / detail` world voxels), plus one world voxel.
fn part_reach(p: &Part) -> i64 {
    volume_reach(p.volume.size(), p.pivot, p.detail, p.coarse)
}

fn volume_reach(size: [u32; 3], pivot: [i32; 3], detail: u8, coarse: u8) -> i64 {
    let d2: u128 = (0..3)
        .map(|k| {
            let lo = -i128::from(pivot[k]);
            let hi = i128::from(size[k]) * 256 - i128::from(pivot[k]);
            let m = lo.abs().max(hi.abs()).cast_unsigned();
            m * m
        })
        .sum();
    let r = isqrt(d2) + 1;
    let detail = u128::from(detail);
    ((r * u128::from(coarse)).div_ceil(detail) + 256) as i64
}
