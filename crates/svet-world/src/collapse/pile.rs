//! The pile: rubble spread over the region's columns with nothing carved.

use std::collections::BTreeSet;

use super::compose::{Compose, Composed};
use super::rubble::RubbleStage;
use super::snapshot::Snapshot;
use super::{BE, PileResult};
use crate::brick::Brick;
#[cfg(feature = "bench-internals")]
use crate::brick::RawBrick;
use crate::coarse::CellCoord;
use crate::edit::EditError;
use crate::material::{AIR, MaterialId};
use crate::store::{ChunkReader, World, read};
use crate::tally::Tally;

impl World {
    /// The body of [`WorldWriter::pile_rubble`](crate::WorldWriter::pile_rubble).
    pub(crate) fn pile_rubble(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.pile_rubble_with::<Brick>(cells, rubble, count, max_depth)
    }

    /// [`WorldWriter::pile_rubble`](crate::WorldWriter::pile_rubble) composed over decoded voxels, written id by id: the reference
    /// the native path is tested against. Feature `bench-internals`.
    #[cfg(feature = "bench-internals")]
    pub(crate) fn pile_rubble_decoded(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.pile_rubble_with::<RawBrick>(cells, rubble, count, max_depth)
    }

    fn pile_rubble_with<B: Composed>(
        &self,
        cells: &[CellCoord],
        rubble: MaterialId,
        count: u32,
        max_depth: i32,
    ) -> Result<PileResult, EditError> {
        self.limits().check_region_cells(cells)?;
        let map = read(&self.store.chunks);
        let snap = Snapshot::take(&map, cells)?;
        let columns = snap.columns();
        if columns.is_empty() || count == 0 || rubble == AIR {
            return Ok(PileResult::default());
        }
        let mats = read(&self.materials);
        let has_liquid = mats.has_liquid();
        let is_liquid = |m: MaterialId| has_liquid && mats.is_liquid(m);
        // Nothing is carved: every solid voxel of the named cells stays.
        let spare = |m: MaterialId| m != AIR;
        let c = u32::try_from(columns.len()).expect("at most region_cells_max * 64 columns");

        let mut reader = ChunkReader::new(&map);
        let mut stage = RubbleStage::new(rubble, (count, c), max_depth);
        for (xy, parts) in &columns {
            let (top_cell, _) = parts.last().expect("a column crosses a named cell");
            stage.column(
                &snap,
                &mut reader,
                *xy,
                1,
                (top_cell + 1) * BE,
                &spare,
                &is_liquid,
            )?;
        }

        let mut compose = Compose::<B>::new(&snap, &spare);
        let mut bounds = Tally::new(0);
        let mut touched = BTreeSet::new();
        let placed = stage.write(
            &snap,
            &mats,
            &mut reader,
            &mut compose,
            &spare,
            &is_liquid,
            &mut touched,
            &mut bounds,
        );
        drop(reader);
        compose.commit(self, &map);
        drop(map);
        Ok(PileResult {
            placed,
            touched: touched.into_iter().collect(),
            aabb: bounds.aabb(),
        })
    }
}
