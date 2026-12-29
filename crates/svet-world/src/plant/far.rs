//! Far copies (ADR-0091): what [`super::PlantedSource`] writes into the far field's clip chunks.
//!
//! **A far copy** of an item at clip level `n` is a prefab of cells, each `2^n` voxels on an
//! edge: built from the item's prefab under a [`MipRule`] ([`FarCopy::build`]), or supplied by
//! the consumer (a canopy's envelope as solid leaf). Its `origin` is the anchor's voxel in the
//! copy's voxel frame (cell `c` covers voxels `c * 2^n` on).
//!
//! **Placing.** A plant anchored at world voxel `a` puts the copy's cell `[0, 0, 0]` at the
//! world cell of voxel `a - origin`, rounded to the nearest cell in x and y and down in z: the
//! copy sits within half a cell of the plant in xy and sinks by less than a cell, never rises.
//! The copy is turned with the plant as a view ([`FarCopy::turned`]): one stored copy a level.
//!
//! **Drapes** are laid at level 1 only, on the inner source's level-1 cells: the skeleton
//! halved, each node's thickness halved (at least one cell). At levels 2 and 3 a drape is
//! thinner than a cell, and no drape cell is written.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::drape::{Drape, DrapeProfile};
use super::rotate_local;
use crate::chunk::Chunk;
use crate::clip::{CLIP_LEVELS, ClipCoord, ClipFill};
use crate::coords::ChunkCoord;
use crate::grow::{Skeleton, SparseBricks};
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot, Turned};
use crate::source::WorldSource;

/// One level's far copy of an item (module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FarCopy {
    /// The copy's cells as a prefab, `2^n` voxels on an edge at level `n`.
    pub cells: Arc<Prefab>,
    /// The anchor's voxel in the copy's voxel frame (turned with the copy).
    pub origin: [i32; 3],
    /// The turn the cells are read through ([`Rot::IDENTITY`] as built).
    pub rot: Rot,
}

impl FarCopy {
    /// Levels 1 to [`CLIP_LEVELS`] of `prefab` anchored at local voxel `anchor`, under `rule`
    /// ([`Prefab::levels`]); `None` where the rule leaves a level empty.
    ///
    /// Under [`MipRule::Porous`], levels `2..=CLIP_LEVELS` apply a deterministic crown-retention
    /// floor (ADR-0141, Plan 0199) so thin `1..=2`-voxel horizontal crowns and palm fronds keep
    /// `>= 1` solid crown cell where raw stochastic downsampling would drop them to zero.
    ///
    /// At clip levels `>= 4` (ADR-0150), a prefab whose largest voxel extent is below two coarse
    /// cells (`< 2 << level`: `< 32` voxels at L4, `< 64` voxels at L5) returns `None`, leaving
    /// levels `1..=3` untouched.
    pub fn build(
        prefab: &Prefab,
        anchor: [i32; 3],
        rule: MipRule,
    ) -> [Option<FarCopy>; CLIP_LEVELS as usize] {
        let mut copies = prefab
            .levels(anchor, rule)
            .map(|l| l.map(|(p, origin)| FarCopy::new(Arc::new(p), origin)));
        if rule == MipRule::Porous {
            retain_porous_crown(prefab, anchor, &mut copies);
        }
        let max_dim = prefab.size().into_iter().max().unwrap_or(0);
        for level in 4..=CLIP_LEVELS {
            if max_dim < (2u32 << level) {
                copies[usize::from(level - 1)] = None;
            }
        }
        copies
    }

    /// A copy of `cells` read as stored, the anchor at voxel `origin` of its frame.
    pub fn new(cells: Arc<Prefab>, origin: [i32; 3]) -> Self {
        Self {
            cells,
            origin,
            rot: Rot::IDENTITY,
        }
    }

    /// The cells' extent as read (turned).
    pub fn size(&self) -> [u32; 3] {
        self.rot.apply_size(self.cells.size())
    }

    /// The cells as read, a view of the stored copy.
    pub fn view(&self) -> Turned {
        Turned::new(Arc::clone(&self.cells), self.rot)
    }

    /// This level-`level` copy under `rot` as a view: the same stored cells read through the
    /// turn, its origin turned with them.
    pub fn turned(&self, level: u8, rot: Rot) -> FarCopy {
        let e = 1u32 << level;
        let size = self.size().map(|v| v * e);
        FarCopy {
            cells: Arc::clone(&self.cells),
            origin: rotate_local(rot, size, self.origin),
            rot: self.rot.then(rot),
        }
    }

    /// [`FarCopy::turned`] with its cells turned into a copy of their own: the reference the
    /// view equals.
    pub fn turned_copy(&self, level: u8, rot: Rot) -> FarCopy {
        let t = self.turned(level, rot);
        FarCopy::new(Arc::new(t.view().materialize()), t.origin)
    }

    /// The world cell (level `level`) of the copy's cell `[0, 0, 0]` for a plant anchored at
    /// world voxel `at`: rounded in x and y, down in z.
    pub fn base_cell(&self, level: u8, at: [i32; 3]) -> [i32; 3] {
        let e = 1i32 << level;
        let d = [0, 1, 2].map(|k| at[k] - self.origin[k]);
        [
            (d[0] + e / 2).div_euclid(e),
            (d[1] + e / 2).div_euclid(e),
            d[2].div_euclid(e),
        ]
    }

    /// The inclusive cell box the copy covers for a plant anchored at `at`.
    pub fn cell_box(&self, level: u8, at: [i32; 3]) -> [[i32; 3]; 2] {
        let lo = self.base_cell(level, at);
        let s = self.size().map(|v| v as i32);
        [lo, [0, 1, 2].map(|k| lo[k] + s[k] - 1)]
    }
}

/// `d` laid on level-1 cells: every node's position and radius halved, the sink halved
/// (rounded up), so a node keeps at least one cell of thickness.
pub fn level_one_drape(d: &Drape) -> Drape {
    let mut nodes = d.skeleton.nodes.clone();
    for n in &mut nodes {
        n.pos.0 = n.pos.0.map(|v| v.div_euclid(2));
        n.radius /= 2;
    }
    let profile = match d.profile {
        DrapeProfile::Round => DrapeProfile::Round,
        DrapeProfile::Dorsal {
            crest_extra,
            shoulder,
        } => DrapeProfile::Dorsal {
            crest_extra: crest_extra / 2,
            shoulder: shoulder / 2,
        },
    };
    Drape {
        skeleton: Skeleton {
            nodes,
            end: d.skeleton.end,
            rounds: d.skeleton.rounds,
        },
        material: d.material,
        sink: (d.sink + 1) / 2,
        profile,
    }
}

/// Deterministic crown-retention floor for [`MipRule::Porous`] at clip levels `2..=CLIP_LEVELS`
/// (ADR-0141, Plan 0199): leaves thick crowns that already survive untouched, and rescues
/// thin `1..=2`-voxel crowns/plates that stochastically downsampled to zero solid cells in the
/// upper half of the prefab's written Z span.
fn retain_porous_crown(
    prefab: &Prefab,
    anchor: [i32; 3],
    copies: &mut [Option<FarCopy>; CLIP_LEVELS as usize],
) {
    let approx_mid = (prefab.size()[2] as i32) / 2;
    if (2..=CLIP_LEVELS).all(|level| {
        copy_has_crown(
            copies[usize::from(level - 1)].as_ref(),
            anchor[2],
            level,
            approx_mid,
        )
    }) {
        return;
    }
    let mut z_lo = i32::MAX;
    let mut z_hi = i32::MIN;
    prefab.for_each_written(|l, m| {
        if m != AIR {
            let z = l[2] as i32;
            z_lo = z_lo.min(z);
            z_hi = z_hi.max(z);
        }
    });
    if z_lo > z_hi {
        return;
    }
    let crown_z_lo = z_lo + (z_hi - z_lo) / 2;

    for level in 2..=CLIP_LEVELS {
        // L2..L3 (40 cm / 80 cm) always apply the thin-crown rescue (Plan 0199); at L4..L5
        // (1.6 m / 3.2 m cells), only rescue canopies spanning >= 3 cells in height (>= 4.8 m at
        // L4, >= 9.6 m at L5) so small shrubs/pinyons neither inflate into 3.2 m blocks nor force
        // full-basin L5 scatter scans (Plan 0201).
        if level >= 4 && (z_hi - z_lo + 1) < (3 << level) {
            continue;
        }
        let slot = usize::from(level - 1);
        if copy_has_crown(copies[slot].as_ref(), anchor[2], level, crown_z_lo) {
            continue;
        }
        if let Some(rescued) =
            rescue_crown_level(prefab, anchor, level, crown_z_lo, copies[slot].as_ref())
        {
            copies[slot] = Some(rescued);
        }
    }
}

fn copy_has_crown(copy: Option<&FarCopy>, anchor_z: i32, level: u8, crown_z_lo: i32) -> bool {
    let Some(existing) = copy else {
        return false;
    };
    let mut has_crown = false;
    existing.cells.for_each_written(|l, m| {
        if !has_crown && m != AIR {
            let local_z_hi = (((l[2] as i32) + 1) << level) + anchor_z - existing.origin[2] - 1;
            if local_z_hi >= crown_z_lo {
                has_crown = true;
            }
        }
    });
    has_crown
}

fn majority_vec(mats: &mut [MaterialId]) -> MaterialId {
    mats.sort_unstable();
    let mut maj = mats[0];
    let mut maj_n = 0usize;
    let mut i = 0;
    while i < mats.len() {
        let m = mats[i];
        let mut j = i;
        while j < mats.len() && mats[j] == m {
            j += 1;
        }
        if j - i > maj_n {
            maj = m;
            maj_n = j - i;
        }
        i = j;
    }
    maj
}

fn rescue_crown_level(
    prefab: &Prefab,
    anchor: [i32; 3],
    level: u8,
    crown_z_lo: i32,
    existing: Option<&FarCopy>,
) -> Option<FarCopy> {
    let e = 1i32 << level;
    let align = e.max(8);
    let o = [
        (e / 2 - anchor[0]).rem_euclid(align),
        (e / 2 - anchor[1]).rem_euclid(align),
        (-anchor[2]).rem_euclid(align),
    ];
    let mut bins: BTreeMap<[i32; 3], Vec<MaterialId>> = BTreeMap::new();
    prefab.for_each_written(|l, m| {
        let z = l[2] as i32;
        if m != AIR && z >= crown_z_lo {
            let c = [
                (l[0] as i32 + o[0]).div_euclid(e),
                (l[1] as i32 + o[1]).div_euclid(e),
                (z + o[2]).div_euclid(e),
            ];
            bins.entry(c).or_default().push(m);
        }
    });
    if bins.is_empty() {
        return None;
    }
    let ax = (anchor[0] + o[0]).div_euclid(e);
    let ay = (anchor[1] + o[1]).div_euclid(e);
    let mut best: [Option<([i32; 3], usize, MaterialId)>; 4] = [None; 4];
    for (c, mut mats) in bins {
        let count = mats.len();
        let maj = majority_vec(&mut mats);
        let q = usize::from(c[0] >= ax) + 2 * usize::from(c[1] >= ay);
        let replace = match best[q] {
            None => true,
            Some((bc, bn, _)) => count > bn || (count == bn && c < bc),
        };
        if replace {
            best[q] = Some((c, count, maj));
        }
    }
    let mut merged: BTreeMap<[i32; 3], MaterialId> = BTreeMap::new();
    if let Some(ex) = existing {
        let lo_prev = [0, 1, 2].map(|k| (anchor[k] + o[k] - ex.origin[k]) >> level);
        ex.cells.for_each_written(|l, m| {
            if m != AIR {
                merged.insert([0, 1, 2].map(|k| lo_prev[k] + l[k] as i32), m);
            }
        });
    }
    for (c, _, m) in best.into_iter().flatten() {
        merged.entry(c).or_insert(m);
    }
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for &c in merged.keys() {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
    let mut sparse = SparseBricks::new(lo, size);
    for (c, m) in merged {
        sparse.set(c, m);
    }
    let p = sparse.prefab(lo, size);
    let origin = [0, 1, 2].map(|k| anchor[k] + o[k] - (lo[k] << level));
    Some(FarCopy::new(Arc::new(p), origin))
}

/// A source whose voxels are `inner`'s level-1 cells: its chunk `c` is clip chunk `(1, c)`
/// (a one-material answer written out; no coarse path, nothing). The far drapes read their
/// ground from it through a [`super::ColumnReader`].
pub struct LevelOne<'a, S> {
    /// The source whose level-1 cells are read.
    pub inner: &'a S,
    /// The mip rule the cells are built under.
    pub rule: MipRule,
}

impl<S: WorldSource> WorldSource for LevelOne<'_, S> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        if let ClipFill::Uniform(m) =
            self.inner
                .coarse_chunk(ClipCoord::new(1, coord), self.rule, out)
        {
            *out = Chunk::uniform(m);
        }
    }
}

#[cfg(test)]
mod tests;
