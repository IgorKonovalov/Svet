//! A spaced scatter (ADR-0091): candidates on a lattice of cells, one per cell per layer, kept
//! apart by a radius within their layer and a cross radius to the layers before them.
//!
//! **A candidate.** Layer `L`'s cells are `2^cell_log2` voxels on an edge. Cell `(cx, cy)`
//! holds one candidate, jittered inside the cell by `hash3(seed ^ salt(L), [cx, cy, 0])`.
//! The consumer's [`PlantSurface::sample`] at the jittered column gives its ground z and its
//! density, or `None` (no candidate). It **passes** when the low 16 bits of
//! `hash3(seed ^ salt(L), [cx, cy, 1])` are under the density (65535 passes every one); its
//! priority is that hash's upper 48 bits.
//!
//! **Survival.** A passing candidate survives when no other passing candidate of its layer
//! lies closer than the layer's `radius` (squared distance under `radius^2`) with a higher
//! priority (ties to the lower `(cy, cx)`), and no survivor of an earlier layer `j` named in
//! its `cross` list lies closer than that cross radius. The same-layer rule compares passing
//! candidates, not survivors, so it does not recurse: a survivor's neighbourhood is the cells
//! within its radius, and the cross rule adds the earlier layers' cells within each cross
//! radius, each judged by its own layer's rule. No two survivors of a layer are closer than
//! its radius. Every value is an integer function of the seed, the layer and the cell (and
//! the consumer's `sample`), so any box, in any order, on any thread, gives the same
//! survivors.

use std::collections::HashMap;

use crate::hash::{hash3, mix64};
use crate::material::{AIR, MaterialId};

/// The consumer's ground and density, per layer and column.
pub trait PlantSurface: Sync {
    /// Ground z and density (`0..=65535`, the share of candidates that pass, 65535 every one)
    /// for `layer` at column `xy`, or `None`: no candidate there. Must be a pure function of
    /// `layer` and `xy`: the scatter samples a column as often as a box's neighbourhood
    /// reaches it.
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)>;

    /// Whether a drape or a log may rest on `m` (default: anything but air).
    fn is_ground(&self, m: MaterialId) -> bool {
        m != AIR
    }

    /// The quarter turns about z (`0..=3`) a survivor of `layer` with its anchor at `at` is
    /// planted with, given the turn its pick hash chose, or `None`: it plants nothing (and
    /// still keeps its neighbours away, as any survivor does). Default: the picked turn. Must
    /// be a pure function of its arguments, as [`Self::sample`] is: a log laid along the
    /// flattest way of its ground is the consumer's call.
    fn turn(&self, layer: u8, at: [i32; 3], picked: u8) -> Option<u8> {
        let _ = (layer, at);
        Some(picked)
    }

    /// Which of `layer`'s item mixes (`plant::Layer::mixes`, ADR-0101) a survivor at column
    /// `xy` picks its item under. Default: 0. Must be a pure function of its arguments, as
    /// [`Self::sample`] is; it changes the pick, never the spacing.
    fn mix(&self, layer: u8, xy: [i32; 2]) -> u8 {
        let _ = (layer, xy);
        0
    }
}

/// A closure of `(layer, xy)` is a surface whose ground is anything but air.
impl<F: Fn(u8, [i32; 2]) -> Option<(i32, u16)> + Sync> PlantSurface for F {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        self(layer, xy)
    }
}

/// A layer's lattice and spacing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScatterLayer {
    /// The cell's edge is `2^cell_log2` voxels (at most [`MAX_CELL_LOG2`]).
    pub cell_log2: u8,
    /// No two survivors of the layer are closer than this, in voxels.
    pub radius: u16,
    /// `(earlier layer, cross radius)`: no survivor of this layer lies closer than the cross
    /// radius to a survivor of that layer. Every named layer comes before this one.
    pub cross: Vec<(u8, u16)>,
}

/// The largest `cell_log2`: a cell of 4096 voxels.
pub const MAX_CELL_LOG2: u8 = 12;

/// Why a scatter's layers were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScatterError {
    /// Layer `layer`'s cell is over [`MAX_CELL_LOG2`].
    CellTooLarge {
        /// The layer's index.
        layer: u8,
    },
    /// Layer `layer`'s cross list names `other`, which is not an earlier layer.
    CrossNotEarlier {
        /// The layer's index.
        layer: u8,
        /// The layer its cross list names.
        other: u8,
    },
    /// More than 256 layers.
    TooManyLayers,
}

impl std::fmt::Display for ScatterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CellTooLarge { layer } => {
                write!(f, "layer {layer}: cell_log2 over {MAX_CELL_LOG2}")
            }
            Self::CrossNotEarlier { layer, other } => {
                write!(
                    f,
                    "layer {layer}: cross radius to layer {other}, not an earlier one"
                )
            }
            Self::TooManyLayers => write!(f, "more than 256 layers"),
        }
    }
}

impl std::error::Error for ScatterError {}

/// A passing candidate: its layer, cell, column and ground, its priority, and a hash the
/// caller draws its own choices from (an item, a turn).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Candidate {
    /// The candidate's layer.
    pub layer: u8,
    /// Its lattice cell `(cx, cy)`.
    pub cell: [i32; 2],
    /// Its jittered column, in voxels.
    pub xy: [i32; 2],
    /// Its ground z, from [`PlantSurface::sample`].
    pub z: i32,
    /// Its priority: the pass hash's upper 48 bits.
    pub priority: u64,
    /// `hash3(seed ^ salt(layer), [cx, cy, 2])`.
    pub pick: u64,
}

impl Candidate {
    /// Whether `self` wins against `other` of the same layer: a higher priority, ties to the
    /// lower `(cy, cx)`.
    pub fn beats(&self, other: &Candidate) -> bool {
        (self.priority, other.cell[1], other.cell[0]) > (other.priority, self.cell[1], self.cell[0])
    }

    /// The squared xy distance to `other`.
    pub fn dist2(&self, other: &Candidate) -> i64 {
        (0..2)
            .map(|k| (i64::from(self.xy[k]) - i64::from(other.xy[k])).pow(2))
            .sum()
    }
}

/// The layers, the seed and the consumer's surface.
#[derive(Clone, Debug)]
pub struct Scatter<P> {
    seed: u64,
    layers: Vec<ScatterLayer>,
    surface: P,
}

/// The candidates and verdicts one query has computed, so each cell is sampled once a call.
#[derive(Default)]
pub struct ScatterMemo {
    passing: HashMap<(u8, [i32; 2]), Option<Candidate>>,
    survives: HashMap<(u8, [i32; 2]), bool>,
}

const LAYER_SALT: u64 = 0x5CA7_7E40_0000_0001;

impl<P: PlantSurface> Scatter<P> {
    /// A scatter of `layers` seeded by `seed` over `surface`; refuses more than 256 layers, a cell
    /// over [`MAX_CELL_LOG2`] and a cross list naming a layer not before its own.
    pub fn new(seed: u64, layers: Vec<ScatterLayer>, surface: P) -> Result<Self, ScatterError> {
        if layers.len() > 256 {
            return Err(ScatterError::TooManyLayers);
        }
        for (i, l) in layers.iter().enumerate() {
            let layer = i as u8;
            if l.cell_log2 > MAX_CELL_LOG2 {
                return Err(ScatterError::CellTooLarge { layer });
            }
            if let Some(&(other, _)) = l.cross.iter().find(|(j, _)| usize::from(*j) >= i) {
                return Err(ScatterError::CrossNotEarlier { layer, other });
            }
        }
        Ok(Self {
            seed,
            layers,
            surface,
        })
    }

    /// The layers, in order.
    pub fn layers(&self) -> &[ScatterLayer] {
        &self.layers
    }

    /// The consumer's surface.
    pub fn surface(&self) -> &P {
        &self.surface
    }

    /// The scatter's seed.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    fn salt(&self, layer: u8) -> u64 {
        self.seed ^ mix64(LAYER_SALT.wrapping_add(u64::from(layer)))
    }

    fn cell_edge(&self, layer: u8) -> i32 {
        1 << self.layers[usize::from(layer)].cell_log2
    }

    /// The candidate of `layer` in `cell` when it passes its density test, else `None`.
    /// Computed afresh; [`Scatter::survivors`] memoises it for a call.
    pub fn candidate(&self, layer: u8, cell: [i32; 2]) -> Option<Candidate> {
        let s = self.salt(layer);
        let e = self.cell_edge(layer);
        let mask = (e - 1) as u64;
        let h0 = hash3(s, [cell[0], cell[1], 0]);
        let xy = [
            cell[0].wrapping_mul(e).wrapping_add((h0 & mask) as i32),
            cell[1]
                .wrapping_mul(e)
                .wrapping_add(((h0 >> 32) & mask) as i32),
        ];
        let (z, density) = self.surface.sample(layer, xy)?;
        let h1 = hash3(s, [cell[0], cell[1], 1]);
        if density != u16::MAX && (h1 & 0xFFFF) >= u64::from(density) {
            return None;
        }
        Some(Candidate {
            layer,
            cell,
            xy,
            z,
            priority: h1 >> 16,
            pick: hash3(s, [cell[0], cell[1], 2]),
        })
    }

    fn passing(&self, layer: u8, cell: [i32; 2], memo: &mut ScatterMemo) -> Option<Candidate> {
        *memo
            .passing
            .entry((layer, cell))
            .or_insert_with(|| self.candidate(layer, cell))
    }

    /// The cells of `layer` whose candidates may lie within `r` voxels of column `xy`, as an
    /// inclusive range per axis.
    fn cells_near(&self, layer: u8, xy: [i32; 2], r: i32) -> [[i32; 2]; 2] {
        let log2 = u32::from(self.layers[usize::from(layer)].cell_log2);
        [
            [0, 1].map(|k| xy[k].saturating_sub(r) >> log2),
            [0, 1].map(|k| xy[k].saturating_add(r) >> log2),
        ]
    }

    /// Whether `c`, a passing candidate of its layer, survives.
    fn survives(&self, c: &Candidate, memo: &mut ScatterMemo) -> bool {
        if let Some(&v) = memo.survives.get(&(c.layer, c.cell)) {
            return v;
        }
        let v = self.judge(c, memo);
        memo.survives.insert((c.layer, c.cell), v);
        v
    }

    fn judge(&self, c: &Candidate, memo: &mut ScatterMemo) -> bool {
        let layer = &self.layers[usize::from(c.layer)];
        let r = i32::from(layer.radius);
        let r2 = i64::from(r).pow(2);
        let [lo, hi] = self.cells_near(c.layer, c.xy, r);
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                if [cx, cy] == c.cell {
                    continue;
                }
                if let Some(o) = self.passing(c.layer, [cx, cy], memo)
                    && o.dist2(c) < r2
                    && o.beats(c)
                {
                    return false;
                }
            }
        }
        for &(j, cr) in &layer.cross {
            let cr = i32::from(cr);
            let cr2 = i64::from(cr).pow(2);
            let [lo, hi] = self.cells_near(j, c.xy, cr);
            for cy in lo[1]..=hi[1] {
                for cx in lo[0]..=hi[0] {
                    if let Some(o) = self.passing(j, [cx, cy], memo)
                        && o.dist2(c) < cr2
                        && self.survives(&o, memo)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// The survivors of `layer` whose column lies in `xy_min..xy_max` (half-open on each
    /// axis), in cell order (`cy`, then `cx`, ascending), appended to `out`.
    pub fn survivors(
        &self,
        layer: u8,
        xy_min: [i32; 2],
        xy_max: [i32; 2],
        memo: &mut ScatterMemo,
        out: &mut Vec<Candidate>,
    ) {
        if (0..2).any(|k| xy_min[k] >= xy_max[k]) {
            return;
        }
        let log2 = u32::from(self.layers[usize::from(layer)].cell_log2);
        let lo = xy_min.map(|v| v >> log2);
        let hi = xy_max.map(|v| (v - 1) >> log2);
        for cy in lo[1]..=hi[1] {
            for cx in lo[0]..=hi[0] {
                let Some(c) = self.passing(layer, [cx, cy], memo) else {
                    continue;
                };
                if (0..2).all(|k| (xy_min[k]..xy_max[k]).contains(&c.xy[k]))
                    && self.survives(&c, memo)
                {
                    out.push(c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
