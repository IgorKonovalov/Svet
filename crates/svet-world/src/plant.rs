//! Planted content (ADR-0091): items (any prefab with an anchor), plantings that put them
//! down, and [`PlantedSource`], the source wrapper that writes them into each chunk.
//!
//! **An item** is an `Arc<Prefab>`, the local voxel its **anchor** names (the point that
//! stands on the planting's position: a trunk's base on the ground), and a weight for a
//! scatter's pick. It stores one prefab and one far copy per level: a plant's turn is a view
//! ([`Turned`]) read through the rotation, never a stored copy.
//!
//! **A planting** ([`Planting`]) lists the plants whose footprint meets a column box: the
//! item, the anchor's world voxel and a rotation. A [`Scatter`] with an item table per layer
//! is one ([`Scattered`]); a consumer's own list is another.
//!
//! **[`PlantedSource`]** generates the inner source's chunk, then writes every plant whose box
//! meets it through the stamp's masked write, in a fixed order: by the anchor's `(y, x, z)`,
//! then the item and the rotation's index, so where two plants overlap the later in that
//! order wins in every chunk alike. A plant's voxels are a function of the plant alone, so the
//! chunks come out the same in any order and on any thread, whatever box asked for them.

use std::sync::{Arc, OnceLock};

pub mod drape;
pub mod far;

pub use drape::{ColumnReader, Cut, DRAPE_WINDOW, Drape, DrapeProfile, FillColumn, Laid};
pub use far::FarCopy;

use crate::brick::Brick;
use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::{CHUNK_EDGE, ChunkCoord, VoxelCoord};
use crate::decorate::Halo;
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot, Turned};
use crate::scatter::{Candidate, PlantSurface, Scatter, ScatterError, ScatterLayer, ScatterMemo};
use crate::source::WorldSource;
use crate::stamp::{Voxels, blit_turned_into, blit_voxels_into};

/// `k` quarter turns about z.
pub fn z_turn(k: u8) -> Rot {
    (0..k % 4).fold(Rot::IDENTITY, |r, _| r.then(Rot::Z90))
}

/// Whether `rot` keeps the vertical: one of the four turns about z.
pub fn is_z_turn(rot: Rot) -> bool {
    rot.row(2) == (2, false)
}

/// The local voxel `a` of a prefab of `size` after `rot`, in the rotated prefab's frame
/// ([`Prefab::rotated`]'s: turned, then moved back to a minimum corner of zero).
pub fn rotate_local(rot: Rot, size: [u32; 3], a: [i32; 3]) -> [i32; 3] {
    let mut d = [0i32; 3];
    for (k, out) in d.iter_mut().enumerate() {
        let (axis, neg) = rot.row(k);
        let s = usize::from(axis);
        *out = if neg { size[s] as i32 - 1 - a[s] } else { a[s] };
    }
    d
}

/// A prefab a planting may put down.
#[derive(Clone, Debug)]
pub struct Item {
    /// The voxels the item writes.
    pub prefab: Arc<Prefab>,
    /// The local voxel stood on the plant's position.
    pub anchor: [i32; 3],
    /// A scatter picks an item of its layer with probability `weight / sum of weights`.
    pub weight: u16,
    /// Laid on the ground per plant ([`drape`]): roots. Set it through [`Item::with_drape`],
    /// which builds the cuts the lay is culled by; a drape put here after the item's first
    /// lay keeps the cuts of the one before.
    pub drape: Option<Drape>,
    /// The item rests on the ground: each of its columns is filled from the ground up to
    /// under it ([`drape::fill`]), so nothing of it hangs over air (a log).
    pub rest: bool,
    /// The item's footing: the columns whose lowest voxel lies under `anchor[2] + depth` are
    /// filled from the ground up to under it ([`drape::fill`]), so no trunk's foot hangs over
    /// a slope; the branches over it are left alone. When combined with [`Item::rest`], bounds
    /// resting support strictly to basal contact columns under `anchor[2] + depth`.
    pub footing: Option<u8>,
    /// Optional allow-list of basal materials (e.g. bark/wood/stone) permitted to extrude
    /// downward fill columns; when `Some`, overhanging foliage/needle columns are never extruded.
    fill_materials: Option<Arc<[MaterialId]>>,
    /// Row remaps a plant may wear: remap `k` (1 to the count) replaces each pair's first
    /// material with its second wherever the plant writes it, near and far; remap 0 is the
    /// item as built. A [`Scattered`] plant's pick hash chooses one ([`Plant::remap`]).
    pub remaps: Vec<Arc<[(MaterialId, MaterialId)]>>,
    /// Per clip level 1 to [`crate::clip::CLIP_LEVELS`], the far copy as built ([`far`]); none
    /// until [`Item::with_far`] or [`Item::with_far_copies`].
    far: [Option<FarCopy>; crate::clip::CLIP_LEVELS as usize],
    /// The columns the fill writes under, in the prefab's frame, built on first use.
    fill: OnceLock<Arc<[FillColumn]>>,
    /// The same for the level-1 far copy's cells.
    fill_far: OnceLock<Arc<[FillColumn]>>,
    /// The drape's cuts, built by [`Item::with_drape`] (or on first use).
    cuts: OnceLock<Arc<DrapeCuts>>,
}

/// A drape's [`Cut`], and its level-1 halved drape ([`far::level_one_drape`]) with that one's.
#[derive(Debug)]
struct DrapeCuts {
    near: Cut,
    half: Drape,
    far: Cut,
}

impl Item {
    /// An item of `prefab` anchored at local voxel `anchor`, picked by `weight`; no drape, rest,
    /// footing, remap or far copy.
    pub fn new(prefab: Arc<Prefab>, anchor: [i32; 3], weight: u16) -> Self {
        Self {
            prefab,
            anchor,
            weight,
            drape: None,
            rest: false,
            footing: None,
            fill_materials: None,
            remaps: Vec::new(),
            far: Default::default(),
            fill: OnceLock::new(),
            fill_far: OnceLock::new(),
            cuts: OnceLock::new(),
        }
    }

    /// This item with its far copies built from its prefab under `rule` (the far field's
    /// residency's): [`FarCopy::build`]. A cost at registration, on the caller's thread.
    pub fn with_far(self, rule: MipRule) -> Self {
        let copies = FarCopy::build(&self.prefab, self.anchor, rule);
        self.with_far_copies(copies)
    }

    /// This item with the far copies `copies` at levels 1 to [`crate::clip::CLIP_LEVELS`],
    /// supplied as given (a level of `None` writes nothing there).
    pub fn with_far_copies(
        mut self,
        copies: [Option<FarCopy>; crate::clip::CLIP_LEVELS as usize],
    ) -> Self {
        self.far = copies;
        self.fill_far = OnceLock::new();
        self
    }

    /// The far copy at clip level `level` (`1..=CLIP_LEVELS`) under `rot`, a view of the copy
    /// as built ([`FarCopy::turned`]), or `None`: none supplied or built, or a level the rule
    /// left empty.
    pub fn far_copy(&self, level: u8, rot: Rot) -> Option<FarCopy> {
        let c = self.far.get(usize::from(level).checked_sub(1)?)?.as_ref()?;
        Some(c.turned(level, rot))
    }

    /// Whether this item can write anything into clip level `level` (`1..=CLIP_LEVELS`): a
    /// level-1 drape, or a non-empty far copy at `level`.
    pub(crate) fn writes_at_level(&self, level: u8) -> bool {
        (level == 1 && self.drape.is_some())
            || usize::from(level)
                .checked_sub(1)
                .and_then(|i| self.far.get(i))
                .is_some_and(Option::is_some)
    }

    /// This item with `drape` laid per plant. Builds the drape's cuts ([`Cut`]), near and at
    /// level 1: a cost at registration, on the caller's thread.
    pub fn with_drape(mut self, drape: Drape) -> Self {
        self.drape = Some(drape);
        self.cuts = OnceLock::new();
        self.drape_cuts();
        self
    }

    /// The drape's cuts, `None` without a drape.
    fn drape_cuts(&self) -> Option<&DrapeCuts> {
        let d = self.drape.as_ref()?;
        Some(self.cuts.get_or_init(|| {
            let half = far::level_one_drape(d);
            Arc::new(DrapeCuts {
                near: Cut::new(d),
                far: Cut::new(&half),
                half,
            })
        }))
    }

    /// This item resting on the ground.
    pub fn resting(mut self) -> Self {
        self.rest = true;
        self.fill = OnceLock::new();
        self.fill_far = OnceLock::new();
        self
    }

    /// This item with a footing `depth` voxels deep ([`Item::footing`]).
    pub fn with_footing(mut self, depth: u8) -> Self {
        self.footing = Some(depth);
        self.fill = OnceLock::new();
        self.fill_far = OnceLock::new();
        self
    }

    /// Restricts downward resting/footing column extrusion strictly to columns whose lowest
    /// written voxel holds one of `materials` (e.g. basal bark/wood/stone, never foliage).
    pub fn with_fill_materials(mut self, materials: impl Into<Vec<MaterialId>>) -> Self {
        let v: Vec<MaterialId> = materials.into();
        self.fill_materials = (!v.is_empty()).then(|| v.into());
        self.fill = OnceLock::new();
        self.fill_far = OnceLock::new();
        self
    }

    /// Optional allow-list of basal materials permitted for resting/footing column extrusion.
    pub fn fill_materials(&self) -> Option<&[MaterialId]> {
        self.fill_materials.as_deref()
    }

    /// This item with `remaps` its plants may wear ([`Item::remaps`]).
    pub fn with_remaps(mut self, remaps: Vec<Vec<(MaterialId, MaterialId)>>) -> Self {
        self.remaps = remaps.into_iter().map(Into::into).collect();
        self
    }

    /// Remap `k`'s pairs: none for 0 or past the list.
    pub fn remap(&self, k: u8) -> &[(MaterialId, MaterialId)] {
        usize::from(k)
            .checked_sub(1)
            .and_then(|i| self.remaps.get(i))
            .map_or(&[], |r| r.as_ref())
    }

    /// The prefab and its anchor under `rot`: a view of the one stored prefab.
    pub fn turned(&self, rot: Rot) -> (Turned, [i32; 3]) {
        (
            Turned::new(Arc::clone(&self.prefab), rot),
            rotate_local(rot, self.prefab.size(), self.anchor),
        )
    }

    /// The columns filled under the item in its prefab's frame: every column under a resting
    /// item (bounded by `footing` when set), the footing's under an item with one, none otherwise.
    pub fn fill_columns(&self) -> Option<&[FillColumn]> {
        let limit = self.fill_limit(self.anchor[2])?;
        Some(self.fill.get_or_init(|| {
            drape::fill_columns_filtered(&self.prefab, limit, self.fill_materials.as_deref()).into()
        }))
    }

    /// The local z a filled column's lowest voxel lies under, for an anchor at local z `a`:
    /// none without a rest or a footing. When both `rest` and `footing` are set, the footing
    /// depth bounds resting support to basal ground-contact columns.
    fn fill_limit(&self, a: i32) -> Option<i32> {
        match (self.rest, self.footing) {
            (true, Some(d)) | (false, Some(d)) => Some(a + i32::from(d)),
            (true, None) => Some(i32::MAX),
            (false, None) => None,
        }
    }

    /// The footing's columns of the level-1 far copy, in its cells' frame (the depth halved,
    /// rounded up), or `None` without a footing or a level-1 copy.
    pub fn far_fill_columns(&self) -> Option<&[FillColumn]> {
        let d = self.footing?;
        let c = self.far[0].as_ref()?;
        Some(self.fill_far.get_or_init(|| {
            let limit = c.origin[2].div_euclid(2) + (i32::from(d) + 1) / 2;
            drape::fill_columns_filtered(&c.cells, limit, self.fill_materials.as_deref()).into()
        }))
    }

    /// The largest xy distance (per axis) from the anchor to the prefab's box or a drape
    /// node's column under any z turn: a plant's footprint lies within this of its column.
    pub fn reach(&self) -> i32 {
        let s = self.prefab.size().map(|v| v as i32);
        let a = self.anchor;
        let drape = self.drape.as_ref().map_or(0, Drape::reach);
        [a[0], s[0] - 1 - a[0], a[1], s[1] - 1 - a[1], drape]
            .into_iter()
            .max()
            .unwrap_or(0)
            .max(0)
    }
}

/// One plant: an item of the planting's table, the anchor's world voxel, a rotation, and the
/// item's row remap it wears ([`Item::remaps`]; 0 is none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plant {
    /// The item's index in the planting's table.
    pub item: u32,
    /// The anchor's world voxel.
    pub at: VoxelCoord,
    /// The rotation the item is planted with.
    pub rot: Rot,
    /// The row remap worn ([`Item::remaps`]); 0 is none.
    pub remap: u8,
}

/// `m` through `pairs`: the second of the first pair whose first is `m`, else `m`.
pub fn remapped(pairs: &[(MaterialId, MaterialId)], m: MaterialId) -> MaterialId {
    pairs.iter().find(|p| p.0 == m).map_or(m, |p| p.1)
}

/// A plant's voxels read through its remap.
struct Remapped<'a, V> {
    voxels: &'a V,
    pairs: &'a [(MaterialId, MaterialId)],
}

impl<V: Voxels> Voxels for Remapped<'_, V> {
    fn uniform_over(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
    ) -> Option<(MaterialId, bool)> {
        self.voxels
            .uniform_over(origin, lo, hi)
            .map(|(m, w)| (remapped(self.pairs, m), w))
    }

    fn each_written(
        &self,
        origin: [i64; 3],
        lo: [i64; 3],
        hi: [i64; 3],
        mut f: impl FnMut([i64; 3], MaterialId) -> bool,
    ) -> bool {
        self.voxels
            .each_written(origin, lo, hi, |v, m| f(v, remapped(self.pairs, m)))
    }
}

/// Every write of `writes` through `pairs`.
fn remap_writes(pairs: &[(MaterialId, MaterialId)], writes: &mut [([i32; 3], MaterialId)]) {
    if !pairs.is_empty() {
        for w in writes {
            w.1 = remapped(pairs, w.1);
        }
    }
}

impl Plant {
    /// The order [`PlantedSource`] writes plants in: the anchor's `(y, x, z)`, then the item and
    /// the rotation's index.
    pub fn order_key(&self) -> (i32, i32, i32, u32, u8) {
        let a = self.at.0;
        (a[1], a[0], a[2], self.item, self.rot.index())
    }
}

/// Lists plants: a scatter's survivors with their items ([`Scattered`]), or a consumer's own.
pub trait Planting: Sync {
    /// The item table [`Plant::item`] indexes.
    fn items(&self) -> &[Item];

    /// Appends to `out` every plant whose footprint (its prefab's xy box under its rotation,
    /// and its drape's columns) meets the column box `xy_min..xy_max` (half-open). May list a
    /// plant whose footprint misses it; must never leave one out. Pure in the box: a plant is
    /// listed alike whatever box meets it.
    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>);

    /// Like [`Planting::plants_near`], narrowed to plants whose item writes into clip `level`
    /// (`1..=CLIP_LEVELS`, via a level-1 drape or a far copy at `level`). Defaults to
    /// [`Planting::plants_near`].
    fn plants_near_level(
        &self,
        _level: u8,
        xy_min: [i32; 2],
        xy_max: [i32; 2],
        out: &mut Vec<Plant>,
    ) {
        self.plants_near(xy_min, xy_max, out);
    }

    /// Whether a drape or a resting item may rest on `m` (default: anything but air).
    fn is_ground(&self, m: MaterialId) -> bool {
        m != AIR
    }
}

/// A scatter layer with its item table.
#[derive(Clone, Debug)]
pub struct Layer {
    /// The cell's edge is `2^cell_log2` voxels ([`ScatterLayer::cell_log2`]).
    pub cell_log2: u8,
    /// No two survivors of the layer are closer than this, in voxels.
    pub radius: u16,
    /// `(earlier layer, cross radius)` pairs ([`ScatterLayer::cross`]).
    pub cross: Vec<(u8, u16)>,
    /// A survivor plants one of these, picked by weight; an empty table plants nothing (the
    /// layer still keeps later layers away through their cross radii).
    pub items: Vec<Item>,
    /// Weight vectors over `items` a survivor may pick under instead of the items' own
    /// weights (ADR-0101): the surface's [`PlantSurface::mix`] `k` names mix `k` (the last
    /// for any `k` past the list); an entry past a vector's end is that item's own weight.
    /// Empty: every survivor picks by the items' own weights.
    pub mixes: Vec<Vec<u16>>,
}

/// A [`Scatter`] with an item table per layer: the engine's [`Planting`]. A survivor of
/// layer `L` plants the item its pick hash's low 32 bits choose by weight, turned
/// `(pick >> 32) & 3` quarter turns about z (or as the surface's [`PlantSurface::turn`]
/// says), its anchor on `(xy, z)` of the survivor, wearing remap `(pick >> 40) % (n + 1)` of
/// the item's `n` remaps (0, none, for an item with none).
#[derive(Clone, Debug)]
pub struct Scattered<P> {
    scatter: Scatter<P>,
    items: Vec<Item>,
    /// Per layer: the first item's index in `items`, the count, the weights' sum, the reach.
    tables: Vec<(u32, u32, u64, i32)>,
    /// Per layer, its mixes ([`Layer::mixes`]), each expanded to one weight per item, with
    /// its sum.
    mixes: Vec<Vec<(Vec<u16>, u64)>>,
}

impl<P: PlantSurface> Scattered<P> {
    /// A planting of `layers` seeded by `seed` over `surface`; refused as [`Scatter::new`] refuses.
    pub fn new(seed: u64, layers: Vec<Layer>, surface: P) -> Result<Self, ScatterError> {
        let mut items = Vec::new();
        let mut tables = Vec::new();
        let mut mixes = Vec::new();
        let mut geometry = Vec::new();
        for l in layers {
            let first = items.len() as u32;
            let sum = l.items.iter().map(|i| u64::from(i.weight)).sum();
            let reach = l.items.iter().map(Item::reach).max().unwrap_or(0);
            tables.push((first, l.items.len() as u32, sum, reach));
            mixes.push(
                l.mixes
                    .iter()
                    .map(|m| {
                        let w: Vec<u16> = l
                            .items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| m.get(i).copied().unwrap_or(item.weight))
                            .collect();
                        let sum = w.iter().map(|&v| u64::from(v)).sum();
                        (w, sum)
                    })
                    .collect(),
            );
            items.extend(l.items);
            geometry.push(ScatterLayer {
                cell_log2: l.cell_log2,
                radius: l.radius,
                cross: l.cross,
            });
        }
        Ok(Self {
            scatter: Scatter::new(seed, geometry, surface)?,
            items,
            tables,
            mixes,
        })
    }

    /// The scatter that places the plants.
    pub fn scatter(&self) -> &Scatter<P> {
        &self.scatter
    }

    /// Whether layer `l` may plant anything: its items' weights or one of its mixes sum over
    /// zero.
    fn plants_any(&self, l: usize) -> bool {
        self.tables[l].2 > 0 || self.mixes[l].iter().any(|m| m.1 > 0)
    }

    /// The plant survivor `c` puts down, or `None` when the weights it picks under (its
    /// layer's items', or the mix [`PlantSurface::mix`] names) sum to zero or the surface's
    /// [`PlantSurface::turn`] refuses it.
    pub fn plant_of(&self, c: &Candidate) -> Option<Plant> {
        let l = usize::from(c.layer);
        let (first, n, own, _) = self.tables[l];
        let mixes = &self.mixes[l];
        let mix = if mixes.is_empty() {
            None
        } else {
            let k = usize::from(self.scatter.surface().mix(c.layer, c.xy));
            Some(&mixes[k.min(mixes.len() - 1)])
        };
        let sum = mix.map_or(own, |m| m.1);
        if sum == 0 {
            return None;
        }
        let mut t = (c.pick & 0xFFFF_FFFF) % sum;
        let mut pick = 0;
        for i in 0..n {
            let w = match mix {
                Some(m) => u64::from(m.0[i as usize]),
                None => u64::from(self.items[(first + i) as usize].weight),
            };
            if t < w {
                pick = i;
                break;
            }
            t -= w;
        }
        let at = [c.xy[0], c.xy[1], c.z];
        let k = self
            .scatter
            .surface()
            .turn(c.layer, at, ((c.pick >> 32) & 3) as u8)?;
        let n = self.items[(first + pick) as usize].remaps.len() as u64;
        let remap = if n == 0 {
            0
        } else {
            ((c.pick >> 40) % (n + 1)) as u8
        };
        Some(Plant {
            item: first + pick,
            at: VoxelCoord(at),
            rot: z_turn(k),
            remap,
        })
    }
}

/// The xy box (inclusive) of `plant`'s footprint: its prefab under its rotation, grown to
/// its drape's reach about the anchor.
fn xy_box(items: &[Item], plant: &Plant) -> [[i32; 2]; 2] {
    let item = &items[plant.item as usize];
    let (p, a) = item.turned(plant.rot);
    let s = p.size().map(|v| v as i32);
    let at = plant.at.0;
    let mut lo = [0, 1].map(|k| at[k] - a[k]);
    let mut hi = [0, 1].map(|k| lo[k] + s[k] - 1);
    if let Some(d) = &item.drape {
        let r = d.reach();
        lo = [0, 1].map(|k| lo[k].min(at[k] - r));
        hi = [0, 1].map(|k| hi[k].max(at[k] + r));
    }
    [lo, hi]
}

impl<P: PlantSurface> Planting for Scattered<P> {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        self.scatter.surface().is_ground(m)
    }

    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>) {
        let mut memo = ScatterMemo::default();
        let mut found = Vec::new();
        for (layer, &(_, _, _, reach)) in self.tables.iter().enumerate() {
            if !self.plants_any(layer) {
                continue;
            }
            found.clear();
            let lo = xy_min.map(|v| v.saturating_sub(reach));
            let hi = xy_max.map(|v| v.saturating_add(reach));
            self.scatter
                .survivors(layer as u8, lo, hi, &mut memo, &mut found);
            for c in &found {
                let Some(p) = self.plant_of(c) else { continue };
                let [blo, bhi] = xy_box(&self.items, &p);
                if (0..2).all(|k| blo[k] < xy_max[k] && bhi[k] >= xy_min[k]) {
                    out.push(p);
                }
            }
        }
    }

    fn plants_near_level(
        &self,
        level: u8,
        xy_min: [i32; 2],
        xy_max: [i32; 2],
        out: &mut Vec<Plant>,
    ) {
        let mut memo = ScatterMemo::default();
        let mut found = Vec::new();
        for (layer, &(first, n, _, reach)) in self.tables.iter().enumerate() {
            if !self.plants_any(layer) {
                continue;
            }
            let slice = &self.items[first as usize..(first + n) as usize];
            if !slice.iter().any(|item| item.writes_at_level(level)) {
                continue;
            }
            found.clear();
            let lo = xy_min.map(|v| v.saturating_sub(reach));
            let hi = xy_max.map(|v| v.saturating_add(reach));
            // `Scatter::survivors` lazily populates `memo` for any earlier cross-layer `j`, so
            // skipping layers whose items write nothing at `level` is bit-identical.
            self.scatter
                .survivors(layer as u8, lo, hi, &mut memo, &mut found);
            for c in &found {
                let Some(p) = self.plant_of(c) else { continue };
                if !self.items[p.item as usize].writes_at_level(level) {
                    continue;
                }
                let [blo, bhi] = xy_box(&self.items, &p);
                if (0..2).all(|k| blo[k] < xy_max[k] && bhi[k] >= xy_min[k]) {
                    out.push(p);
                }
            }
        }
    }
}

/// A source whose chunks are `inner`'s with a planting's plants written over them
/// (ADR-0091). Its coarse path is the inner source's with each plant's far copy written over
/// it ([`far`]), and at level 1 its drape laid on the inner source's cells.
#[derive(Clone, Debug)]
pub struct PlantedSource<S, P> {
    inner: S,
    planting: P,
}

impl<S, P: Planting> PlantedSource<S, P> {
    /// `inner` with `planting`'s plants written over it.
    pub fn new(inner: S, planting: P) -> Self {
        Self { inner, planting }
    }

    /// The source planted over.
    pub fn inner(&self) -> &S {
        &self.inner
    }

    /// The planting.
    pub fn planting(&self) -> &P {
        &self.planting
    }

    /// The plants whose box meets the column box `xy_min..xy_max` (half-open), in the order a
    /// chunk writes them ([`Plant::order_key`]), duplicates dropped.
    pub fn plants(&self, xy_min: [i32; 2], xy_max: [i32; 2]) -> Vec<Plant> {
        let mut out = Vec::new();
        self.planting.plants_near(xy_min, xy_max, &mut out);
        let items = self.planting.items();
        out.retain(|p| {
            let [lo, hi] = xy_box(items, p);
            (0..2).all(|k| lo[k] < xy_max[k] && hi[k] >= xy_min[k])
        });
        out.sort_unstable_by_key(Plant::order_key);
        out.dedup();
        out
    }

    /// Like [`PlantedSource::plants`], narrowed to plants that can write into clip `level`.
    fn plants_at_level(&self, level: u8, xy_min: [i32; 2], xy_max: [i32; 2]) -> Vec<Plant> {
        let mut out = Vec::new();
        self.planting
            .plants_near_level(level, xy_min, xy_max, &mut out);
        let items = self.planting.items();
        out.retain(|p| {
            items[p.item as usize].writes_at_level(level) && {
                let [lo, hi] = xy_box(items, p);
                (0..2).all(|k| lo[k] < xy_max[k] && hi[k] >= xy_min[k])
            }
        });
        out.sort_unstable_by_key(Plant::order_key);
        out.dedup();
        out
    }

    /// `plant`'s turned prefab (a view) and its inclusive voxel box, minimum corner first.
    pub fn placed(&self, plant: &Plant) -> (Turned, [i32; 3], [i32; 3]) {
        let (p, a) = self.planting.items()[plant.item as usize].turned(plant.rot);
        let s = p.size().map(|v| v as i32);
        let lo = [0, 1, 2].map(|k| plant.at.0[k] - a[k]);
        let hi = [0, 1, 2].map(|k| lo[k] + s[k] - 1);
        (p, lo, hi)
    }

    /// Writes every plant whose footprint meets the sink's box into it, in the plants'
    /// order: per plant its drape, then its prefab, then the fill under it when it rests or
    /// has a footing.
    fn plant_into<K: Sink>(&self, sink: &mut K, reader: &mut ColumnReader<'_, S>)
    where
        S: WorldSource,
    {
        let [lo, hi] = sink.bounds();
        let items = self.planting.items();
        let is_ground = |m| self.planting.is_ground(m);
        let mut writes = Vec::new();
        for plant in self.plants([lo[0], lo[1]], [hi[0] + 1, hi[1] + 1]) {
            let item = &items[plant.item as usize];
            let pairs = item.remap(plant.remap);
            let (p, plo, phi) = self.placed(&plant);
            if let Some(d) = &item.drape
                && let Some(cuts) = item.drape_cuts()
            {
                let [zlo, zhi] = cuts.near.z_band(plant.at.0[2]);
                if zhi >= lo[2] && zlo <= hi[2] {
                    writes.clear();
                    drape::lay_in(
                        d,
                        &cuts.near,
                        plant.at,
                        plant.rot,
                        [lo, hi],
                        reader,
                        &is_ground,
                    )
                    .voxels(d.material, &mut writes);
                    if !writes.is_empty() {
                        remap_writes(pairs, &mut writes);
                        sink.put(&mut writes);
                    }
                }
            }
            if (0..3).all(|k| phi[k] >= lo[k] && plo[k] <= hi[k]) {
                sink.blit(&p, pairs, plo, phi);
            }
            if let Some(cols) = item.fill_columns()
                && plo[2] - drape::REST_DEPTH <= hi[2]
                && phi[2] > lo[2]
            {
                writes.clear();
                if is_z_turn(plant.rot) {
                    drape::fill(cols, &p, plo, [lo, hi], reader, &is_ground, &mut writes);
                } else {
                    // A turn off the vertical moves the lowest voxel of a column: the columns
                    // are read from the turned prefab itself.
                    let a = rotate_local(plant.rot, item.prefab.size(), item.anchor);
                    let turned = p.materialize();
                    let limit = item.fill_limit(a[2]).unwrap_or(i32::MAX);
                    let own = drape::fill_columns_filtered(&turned, limit, item.fill_materials());
                    let view = Turned::new(Arc::new(turned), Rot::IDENTITY);
                    drape::fill(&own, &view, plo, [lo, hi], reader, &is_ground, &mut writes);
                }
                if !writes.is_empty() {
                    remap_writes(pairs, &mut writes);
                    sink.put(&mut writes);
                }
            }
        }
    }

    /// Writes the far copies of the plants near the sink's cell box (level `level`) into it,
    /// in the plants' order: per plant at level 1 its drape laid on the inner source's
    /// level-1 cells ([`far::level_one_drape`]), then its far copy, then at level 1 its
    /// footing's fill on those cells. Whether any plant wrote into the sink's box.
    fn plant_far_into<K: Sink>(&self, sink: &mut K, level: u8, rule: MipRule) -> bool
    where
        S: WorldSource,
    {
        let items = self.planting.items();
        if !items.iter().any(|item| item.writes_at_level(level)) {
            return false;
        }
        let [lo, hi] = sink.bounds();
        let e = 1i32 << level;
        // The voxel box of the cells, grown by a cell: a copy sits within a cell of its plant.
        let vlo = [lo[0], lo[1]].map(|v| (v - 1).saturating_mul(e));
        let vhi = [hi[0], hi[1]].map(|v| (v + 2).saturating_mul(e));
        let plants = self.plants_at_level(level, vlo, vhi);
        if plants.is_empty() {
            return false;
        }
        let is_ground = |m| self.planting.is_ground(m);
        let cells = far::LevelOne {
            inner: &self.inner,
            rule,
        };
        let mut reader = ColumnReader::new(&cells);
        let mut writes = Vec::new();
        let mut wrote = false;
        for plant in plants {
            let item = &items[plant.item as usize];
            let pairs = item.remap(plant.remap);
            let at = plant.at.0;
            if level == 1
                && let Some(c) = item.drape_cuts()
            {
                let half = &c.half;
                let cell = VoxelCoord(at.map(|v| v.div_euclid(2)));
                let [zlo, zhi] = c.far.z_band(cell.0[2]);
                if zhi >= lo[2] && zlo <= hi[2] {
                    writes.clear();
                    drape::lay_in(
                        half,
                        &c.far,
                        cell,
                        plant.rot,
                        [lo, hi],
                        &mut reader,
                        &is_ground,
                    )
                    .voxels(half.material, &mut writes);
                    writes.retain(|(v, _)| (0..3).all(|k| (lo[k]..=hi[k]).contains(&v[k])));
                    if !writes.is_empty() {
                        remap_writes(pairs, &mut writes);
                        wrote = true;
                        sink.put(&mut writes);
                    }
                }
            }
            if let Some(c) = item.far_copy(level, plant.rot) {
                let [clo, chi] = c.cell_box(level, at);
                if (0..3).all(|k| clo[k] <= hi[k] && chi[k] >= lo[k]) {
                    let view = c.view();
                    sink.blit(&view, pairs, clo, chi);
                    wrote = true;
                    if level == 1
                        && let Some(cols) = item.far_fill_columns()
                    {
                        writes.clear();
                        drape::fill(
                            cols,
                            &view,
                            clo,
                            [lo, hi],
                            &mut reader,
                            &is_ground,
                            &mut writes,
                        );
                        remap_writes(pairs, &mut writes);
                        wrote |= !writes.is_empty();
                        sink.put(&mut writes);
                    }
                }
            }
        }
        wrote
    }

    /// Writes the plants whose footprint meets chunk `coord` over `out`, their drapes and
    /// fills read from the inner source.
    pub fn plant_chunk(&self, coord: ChunkCoord, out: &mut Chunk)
    where
        S: WorldSource,
    {
        let mut reader = ColumnReader::new(&self.inner);
        self.plant_into(&mut ChunkSink { coord, chunk: out }, &mut reader);
    }
}

/// Where [`PlantedSource`] writes: a chunk or a halo.
trait Sink {
    /// The inclusive voxel box written.
    fn bounds(&self) -> [[i32; 3]; 2];
    /// Writes each `(voxel, material)` inside the box, in order (a later one wins); drains
    /// `writes`.
    fn put(&mut self, writes: &mut Vec<([i32; 3], MaterialId)>);
    /// Writes `prefab`'s masked voxels (through its turn and the remap `pairs`), its box
    /// `lo..=hi`, inside the sink's box.
    fn blit(
        &mut self,
        prefab: &Turned,
        pairs: &[(MaterialId, MaterialId)],
        lo: [i32; 3],
        hi: [i32; 3],
    );
}

struct ChunkSink<'a> {
    coord: ChunkCoord,
    chunk: &'a mut Chunk,
}

impl Sink for ChunkSink<'_> {
    fn bounds(&self) -> [[i32; 3]; 2] {
        let lo = self.coord.min_voxel().0;
        [lo, lo.map(|v| v + CHUNK_EDGE - 1)]
    }

    /// Grouped by brick, each brick decoded and encoded once; a stable sort keeps a later
    /// write to a voxel after an earlier one.
    fn put(&mut self, writes: &mut Vec<([i32; 3], MaterialId)>) {
        let [lo, hi] = self.bounds();
        writes.retain(|(v, _)| (0..3).all(|k| (lo[k]..=hi[k]).contains(&v[k])));
        let key = |v: [i32; 3]| VoxelCoord(v).brick_slot();
        writes.sort_by_key(|(v, _)| key(*v));
        let mut i = 0;
        while i < writes.len() {
            let slot = key(writes[i].0);
            let j = writes[i..]
                .iter()
                .position(|(v, _)| key(*v) != slot)
                .map_or(writes.len(), |n| i + n);
            let mut brick = self.chunk.brick(slot).clone();
            brick.modify(|b| {
                for (v, m) in &writes[i..j] {
                    b[VoxelCoord(*v).index_in_brick()] = *m;
                }
            });
            self.chunk.set_brick(slot, brick);
            i = j;
        }
        writes.clear();
    }

    fn blit(
        &mut self,
        prefab: &Turned,
        pairs: &[(MaterialId, MaterialId)],
        lo: [i32; 3],
        hi: [i32; 3],
    ) {
        let (lo, hi) = (lo.map(i64::from), hi.map(i64::from));
        if pairs.is_empty() {
            blit_turned_into(self.chunk, self.coord, prefab, lo, hi);
        } else {
            let voxels = Remapped {
                voxels: prefab,
                pairs,
            };
            blit_voxels_into(self.chunk, self.coord, &voxels, lo, hi);
        }
    }
}

impl Sink for Halo {
    fn bounds(&self) -> [[i32; 3]; 2] {
        let lo = self.min().0;
        let s = self.size();
        [lo, [0, 1, 2].map(|k| lo[k] + s[k] - 1)]
    }

    fn put(&mut self, writes: &mut Vec<([i32; 3], MaterialId)>) {
        let [lo, hi] = self.bounds();
        for (v, m) in writes.drain(..) {
            if (0..3).all(|k| (lo[k]..=hi[k]).contains(&v[k])) {
                self.set(VoxelCoord(v), m);
            }
        }
    }

    fn blit(
        &mut self,
        prefab: &Turned,
        pairs: &[(MaterialId, MaterialId)],
        plo: [i32; 3],
        phi: [i32; 3],
    ) {
        let [lo, hi] = self.bounds();
        let a = [0, 1, 2].map(|k| plo[k].max(lo[k]));
        let b = [0, 1, 2].map(|k| phi[k].min(hi[k]));
        for z in a[2]..=b[2] {
            for y in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    if let Some(m) = prefab.get([x - plo[0], y - plo[1], z - plo[2]]) {
                        self.set(VoxelCoord([x, y, z]), remapped(pairs, m));
                    }
                }
            }
        }
    }
}

impl<S: WorldSource, P: Planting> WorldSource for PlantedSource<S, P> {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.inner.water_tint(chunk_xy)
    }

    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<crate::source::MacroSurface> {
        self.inner.macro_surface(xy, cell_voxels)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.inner.chunk(coord, out);
        self.plant_chunk(coord, out);
    }

    /// The inner source's cells, then every plant's far copy near the clip chunk written over
    /// them ([`far`]; at level 1 its drape first). The copies are the ones the items were
    /// given, built under the rule of their registration: `rule` reaches the inner source and
    /// the level-1 ground of the drapes only.
    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let fill = self.inner.coarse_chunk(at, rule, out);
        if fill == ClipFill::Unsupported
            || !self
                .planting
                .items()
                .iter()
                .any(|item| item.writes_at_level(at.level))
        {
            return fill;
        }
        if let ClipFill::Uniform(m) = fill {
            *out = Chunk::uniform(m);
        }
        let mut sink = ChunkSink {
            coord: at.chunk,
            chunk: out,
        };
        if !self.plant_far_into(&mut sink, at.level, rule) {
            return fill;
        }
        if let ClipFill::Uniform(m) = fill
            && out.bricks().iter().all(|b| *b == Brick::Uniform(m))
        {
            return fill;
        }
        ClipFill::Cells
    }

    /// Direct: the inner source's halo, then every plant whose footprint meets the box
    /// written over it as the chunks write them, so every voxel is the chunk's.
    fn halo(&self, out: &mut Halo) {
        self.inner.halo(out);
        let mut reader = ColumnReader::new(&self.inner);
        self.plant_into(out, &mut reader);
    }

    /// Direct: the inner source's coarse halo, then the far copies written over it as
    /// [`PlantedSource`]'s `coarse_chunk` writes them, so every cell is the clip chunk's.
    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let fill = self.inner.coarse_halo(at, rule, out);
        if fill == ClipFill::Unsupported
            || !self
                .planting
                .items()
                .iter()
                .any(|item| item.writes_at_level(at.level))
        {
            return fill;
        }
        if let ClipFill::Uniform(m) = fill {
            out.fill(m);
        }
        if self.plant_far_into(out, at.level, rule) {
            ClipFill::Cells
        } else {
            fill
        }
    }
}

#[cfg(test)]
mod tests;
