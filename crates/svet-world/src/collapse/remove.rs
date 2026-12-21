//! The removal: the region carved, and a share of it piled as rubble.

use std::collections::BTreeSet;

use super::compose::{Compose, Composed};
use super::rubble::RubbleStage;
use super::snapshot::Snapshot;
use super::{BE, RemoveResult, counts_under, local_bounds, wide};
use crate::brick::Brick;
#[cfg(feature = "bench-internals")]
use crate::brick::RawBrick;
use crate::coarse::CellCoord;
use crate::edit::EditError;
use crate::material::{AIR, MaterialId};
use crate::store::{ChunkReader, World, read};
use crate::tally::Tally;

impl World {
    /// The body of [`WorldWriter::remove_region`](crate::WorldWriter::remove_region).
    pub(crate) fn remove_region(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.remove_region_with::<Brick>(cells, rubble, fraction, max_depth)
    }

    /// [`WorldWriter::remove_region`](crate::WorldWriter::remove_region) composed over decoded voxels, written id by id: the reference
    /// the native path is tested against. Feature `bench-internals`.
    #[cfg(feature = "bench-internals")]
    pub(crate) fn remove_region_decoded(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.remove_region_with::<RawBrick>(cells, rubble, fraction, max_depth)
    }

    fn remove_region_with<B: Composed>(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        fraction: (u32, u32),
        max_depth: i32,
    ) -> Result<RemoveResult, EditError> {
        self.limits().check_region_cells(cells)?;
        let map = read(&self.store.chunks);
        let snap = Snapshot::take(&map, cells)?;
        let columns = snap.columns();
        if columns.is_empty() {
            return Ok(RemoveResult::default());
        }
        let mats = read(&self.materials);
        let has_liquid = mats.has_liquid();
        let is_liquid = |m: MaterialId| has_liquid && mats.is_liquid(m);
        let spare = |m: MaterialId| mats.is_indestructible(m) || is_liquid(m);
        let carved = |m: MaterialId| m != AIR && !spare(m);

        // Scan every column first, so a non-resident chunk fails the op before any write.
        let mut reader = ChunkReader::new(&map);
        let mut stage = RubbleStage::new(rubble, fraction, max_depth);
        for (xy, parts) in &columns {
            let mut n: u64 = 0;
            let mut lowest: Option<i32> = None;
            for (cz, col) in parts {
                for (lz, &m) in col.iter().enumerate() {
                    if carved(m) {
                        n += 1;
                        lowest.get_or_insert(cz * BE + lz as i32);
                    }
                }
            }
            let Some(lowest) = lowest else { continue };
            stage.column(&snap, &mut reader, *xy, n, lowest, &spare, &is_liquid)?;
        }

        let mut compose = Compose::<B>::new(&snap, &spare);
        // `removed` also holds the bounds of the carved and the rubble voxels.
        let mut removed = Tally::new(mats.len());
        let mut touched = BTreeSet::new();
        for (&[cx, cy], zs) in &snap.stacks {
            for &cz in zs {
                let c = CellCoord([cx, cy, cz]);
                let min = c.min_voxel().0;
                let (lo, hi) = match snap.brick(c) {
                    Brick::Uniform(m) if !carved(*m) => continue,
                    Brick::Uniform(m) => {
                        removed.count(*m, 512);
                        ([0; 3], [BE - 1; 3])
                    }
                    full @ Brick::Full(_) => {
                        // The carved voxels: the solid ones less those the carve spares.
                        let mut kept = full.clone();
                        kept.keep_only(spare);
                        let kept = kept.solid_bits();
                        let mut sel = full.solid_bits();
                        for (w, k) in sel.iter_mut().zip(kept) {
                            *w &= !k;
                        }
                        counts_under(full, &sel, &mut |m, n| removed.count(m, n));
                        let Some(b) = local_bounds(&sel) else {
                            continue;
                        };
                        b
                    }
                };
                removed.bound(
                    wide([0, 1, 2].map(|k| min[k] + lo[k])),
                    wide([0, 1, 2].map(|k| min[k] + hi[k])),
                );
                touched.insert(c.split().0);
            }
        }
        let placed = stage.write(
            &snap,
            &mats,
            &mut reader,
            &mut compose,
            &spare,
            &is_liquid,
            &mut touched,
            &mut removed,
        );
        drop(reader);
        compose.commit(self, &map);
        drop(map);
        let aabb = removed.aabb();
        Ok(RemoveResult {
            removed: removed.changed_from(),
            placed,
            touched: touched.into_iter().collect(),
            aabb,
        })
    }
}
