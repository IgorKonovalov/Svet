//! Planted content (ADR-0091): items (any prefab with an anchor), plantings that put them
//! down, and [`PlantedSource`], the source wrapper that writes them into each chunk.
//!
//! **An item** is an `Arc<Prefab>`, the local voxel its **anchor** names (the point that
//! stands on the planting's position: a trunk's base on the ground), and a weight for a
//! scatter's pick. Its four turns about z are built once, at [`Item::new`].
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

use std::sync::Arc;

pub mod drape;

pub use drape::{ColumnReader, DRAPE_WINDOW, Drape, Laid};

use crate::chunk::Chunk;
use crate::clip::{ClipCoord, ClipFill};
use crate::coords::{CHUNK_EDGE, ChunkCoord, VoxelCoord};
use crate::decorate::Halo;
use crate::material::{AIR, MaterialId};
use crate::mips::MipRule;
use crate::prefab::{Prefab, Rot};
use crate::scatter::{Candidate, PlantSurface, Scatter, ScatterError, ScatterLayer, ScatterMemo};
use crate::source::WorldSource;
use crate::stamp::blit_into;

/// `k` quarter turns about z.
pub fn z_turn(k: u8) -> Rot {
    (0..k % 4).fold(Rot::IDENTITY, |r, _| r.then(Rot::Z90))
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
    pub prefab: Arc<Prefab>,
    /// The local voxel stood on the plant's position.
    pub anchor: [i32; 3],
    /// A scatter picks an item of its layer with probability `weight / sum of weights`.
    pub weight: u16,
    /// Laid on the ground per plant ([`drape`]): roots.
    pub drape: Option<Drape>,
    /// The item rests on the ground: each of its columns is filled from the ground up to
    /// under it ([`drape::rest`]), so nothing of it hangs over air (a log).
    pub rest: bool,
    /// The prefab and the anchor under each of the four z turns.
    turned: [(Arc<Prefab>, [i32; 3]); 4],
}

impl Item {
    pub fn new(prefab: Arc<Prefab>, anchor: [i32; 3], weight: u16) -> Self {
        let size = prefab.size();
        let turned = [0u8, 1, 2, 3].map(|k| {
            let r = z_turn(k);
            let p = if k == 0 {
                Arc::clone(&prefab)
            } else {
                Arc::new(prefab.rotated(r))
            };
            (p, rotate_local(r, size, anchor))
        });
        Self {
            prefab,
            anchor,
            weight,
            drape: None,
            rest: false,
            turned,
        }
    }

    /// This item with `drape` laid per plant.
    pub fn with_drape(mut self, drape: Drape) -> Self {
        self.drape = Some(drape);
        self
    }

    /// This item resting on the ground.
    pub fn resting(mut self) -> Self {
        self.rest = true;
        self
    }

    /// The prefab and its anchor under `rot`: one of the four z turns as built, any other
    /// rotation turned now (a consumer planting's; correct, and a prefab copy each call).
    pub fn turned(&self, rot: Rot) -> (Arc<Prefab>, [i32; 3]) {
        match (0..4u8).find(|&k| z_turn(k) == rot) {
            Some(k) => self.turned[usize::from(k)].clone(),
            None => (
                Arc::new(self.prefab.rotated(rot)),
                rotate_local(rot, self.prefab.size(), self.anchor),
            ),
        }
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

/// One plant: an item of the planting's table, the anchor's world voxel, and a rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plant {
    pub item: u32,
    pub at: VoxelCoord,
    pub rot: Rot,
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

    /// Whether a drape or a resting item may rest on `m` (default: anything but air).
    fn is_ground(&self, m: MaterialId) -> bool {
        m != AIR
    }
}

/// A scatter layer with its item table.
#[derive(Clone, Debug)]
pub struct Layer {
    pub cell_log2: u8,
    pub radius: u16,
    pub cross: Vec<(u8, u16)>,
    /// A survivor plants one of these, picked by weight; an empty table plants nothing (the
    /// layer still keeps later layers away through their cross radii).
    pub items: Vec<Item>,
}

/// A [`Scatter`] with an item table per layer: the engine's [`Planting`]. A survivor of
/// layer `L` plants the item its pick hash's low 32 bits choose by weight, turned
/// `(pick >> 32) & 3` quarter turns about z (or as the surface's [`PlantSurface::turn`]
/// says), its anchor on `(xy, z)` of the survivor.
#[derive(Clone, Debug)]
pub struct Scattered<P> {
    scatter: Scatter<P>,
    items: Vec<Item>,
    /// Per layer: the first item's index in `items`, the count, the weights' sum, the reach.
    tables: Vec<(u32, u32, u64, i32)>,
}

impl<P: PlantSurface> Scattered<P> {
    pub fn new(seed: u64, layers: Vec<Layer>, surface: P) -> Result<Self, ScatterError> {
        let mut items = Vec::new();
        let mut tables = Vec::new();
        let mut geometry = Vec::new();
        for l in layers {
            let first = items.len() as u32;
            let sum = l.items.iter().map(|i| u64::from(i.weight)).sum();
            let reach = l.items.iter().map(Item::reach).max().unwrap_or(0);
            tables.push((first, l.items.len() as u32, sum, reach));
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
        })
    }

    pub fn scatter(&self) -> &Scatter<P> {
        &self.scatter
    }

    /// The plant survivor `c` puts down, or `None` when its layer's weights sum to zero or the
    /// surface's [`PlantSurface::turn`] refuses it.
    pub fn plant_of(&self, c: &Candidate) -> Option<Plant> {
        let (first, n, sum, _) = self.tables[usize::from(c.layer)];
        if sum == 0 {
            return None;
        }
        let mut t = (c.pick & 0xFFFF_FFFF) % sum;
        let mut pick = 0;
        for i in 0..n {
            let w = u64::from(self.items[(first + i) as usize].weight);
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
        Some(Plant {
            item: first + pick,
            at: VoxelCoord(at),
            rot: z_turn(k),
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
        for (layer, &(_, _, sum, reach)) in self.tables.iter().enumerate() {
            if sum == 0 {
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
}

/// A source whose chunks are `inner`'s with a planting's plants written over them
/// (ADR-0091). The far field's coarse path is the inner source's: plants are absent from the
/// clip levels.
#[derive(Clone, Debug)]
pub struct PlantedSource<S, P> {
    inner: S,
    planting: P,
}

impl<S, P: Planting> PlantedSource<S, P> {
    pub fn new(inner: S, planting: P) -> Self {
        Self { inner, planting }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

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

    /// `plant`'s turned prefab and its inclusive voxel box, minimum corner first.
    pub fn placed(&self, plant: &Plant) -> (Arc<Prefab>, [i32; 3], [i32; 3]) {
        let (p, a) = self.planting.items()[plant.item as usize].turned(plant.rot);
        let s = p.size().map(|v| v as i32);
        let lo = [0, 1, 2].map(|k| plant.at.0[k] - a[k]);
        let hi = [0, 1, 2].map(|k| lo[k] + s[k] - 1);
        (p, lo, hi)
    }

    /// Writes every plant whose footprint meets the sink's box into it, in the plants'
    /// order: per plant its drape, then its prefab, then the fill under it when it rests.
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
            let (p, plo, phi) = self.placed(&plant);
            if let Some(d) = &item.drape {
                writes.clear();
                drape::lay(d, plant.at, plant.rot, reader, &is_ground)
                    .voxels(d.material, &mut writes);
                sink.put(&mut writes);
            }
            sink.blit(&p, plo, phi);
            if item.rest {
                writes.clear();
                drape::rest(&p, plo, reader, &is_ground, &mut writes);
                sink.put(&mut writes);
            }
        }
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
    /// Writes `prefab`'s masked voxels, its box `lo..=hi`, inside the sink's box.
    fn blit(&mut self, prefab: &Prefab, lo: [i32; 3], hi: [i32; 3]);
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

    fn blit(&mut self, prefab: &Prefab, lo: [i32; 3], hi: [i32; 3]) {
        blit_into(
            self.chunk,
            self.coord,
            prefab,
            lo.map(i64::from),
            hi.map(i64::from),
        );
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

    fn blit(&mut self, prefab: &Prefab, plo: [i32; 3], phi: [i32; 3]) {
        let [lo, hi] = self.bounds();
        let a = [0, 1, 2].map(|k| plo[k].max(lo[k]));
        let b = [0, 1, 2].map(|k| phi[k].min(hi[k]));
        for z in a[2]..=b[2] {
            for y in a[1]..=b[1] {
                for x in a[0]..=b[0] {
                    if let Some(m) = prefab.get([x - plo[0], y - plo[1], z - plo[2]]) {
                        self.set(VoxelCoord([x, y, z]), m);
                    }
                }
            }
        }
    }
}

impl<S: WorldSource, P: Planting> WorldSource for PlantedSource<S, P> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.inner.chunk(coord, out);
        self.plant_chunk(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.inner.coarse_chunk(at, rule, out)
    }

    /// Direct: the inner source's halo, then every plant whose footprint meets the box
    /// written over it as the chunks write them, so every voxel is the chunk's.
    fn halo(&self, coord: ChunkCoord, margin: u8, out: &mut Halo) {
        self.inner.halo(coord, margin, out);
        let mut reader = ColumnReader::new(&self.inner);
        self.plant_into(out, &mut reader);
    }

    fn coarse_halo(&self, at: ClipCoord, margin: u8, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.inner.coarse_halo(at, margin, rule, out)
    }
}

#[cfg(test)]
mod tests;
