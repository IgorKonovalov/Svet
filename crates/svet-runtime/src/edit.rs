//! Post-edit invalidation across engine subsystems (ADR-0107): keeps a [`CoarseGrid`], a
//! [`WalkableMap`], a [`Streamer`]'s far-field clip overlay and a [`Frame`]'s temporal history
//! and bake inbox current with an applied [`EditResult`].
//!
//! Each target is optional and borrowed for the call: a game passes only the subsystems it
//! runs.

use svet_render::Frame;
use svet_world::{CellChange, ChunkCoord, CoarseGrid, EditResult, Streamer, WalkableMap, World};

/// Borrowed engine subsystems to keep current with an applied [`EditResult`].
#[derive(Default)]
pub struct EditTargets<'a> {
    /// Coarse brick-level occupancy grid, updated first so [`Self::walkable`] reads it.
    pub coarse: Option<&'a mut CoarseGrid>,
    /// Walkable surface map, updated from [`Self::coarse`]'s changed cells when both are set.
    pub walkable: Option<&'a mut WalkableMap>,
    /// Streamer whose far-field clip overlay refreshes over `result.touched` (ADR-0028).
    pub streamer: Option<&'a mut Streamer>,
    /// Renderer frame whose temporal history and light-store dig inbox invalidate over
    /// `result.aabb`.
    pub frame: Option<&'a mut Frame>,
}

/// Notifications returned by [`note_edit`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditNotes {
    /// Coarse-grid cells changed by the edit (empty when [`EditTargets::coarse`] is `None`).
    pub coarse_changes: Vec<CellChange>,
    /// Walkable cells changed by the edit (empty when `coarse` or `walkable` is `None`).
    pub walkable_changes: Vec<(ChunkCoord, u16)>,
}

/// Updates every supplied subsystem in `targets` for `result` applied to `world`.
///
/// Order: `coarse` -> `walkable` (from `coarse`'s changed cells) -> `streamer` clip overlay ->
/// `frame` history and light-store invalidation.
pub fn note_edit(world: &World, result: &EditResult, targets: EditTargets<'_>) -> EditNotes {
    let mut notes = EditNotes::default();
    if let Some(coarse) = targets.coarse {
        notes.coarse_changes = coarse.update(world, result);
        if let Some(walkable) = targets.walkable {
            notes.walkable_changes = walkable.update(coarse, &notes.coarse_changes);
        }
    }
    if let Some(streamer) = targets.streamer {
        streamer.note_edits(world, &result.touched);
    }
    if let (Some(frame), Some((min, max))) = (targets.frame, result.aabb) {
        frame.invalidate(min.0, max.0);
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use svet_world::lod::{ClipCoord, ClipResidency, PlaneBoxSource};
    use svet_world::stream::Residency;
    use svet_world::{
        AIR, EditOp, Fixed3, Material, MaterialTable, Mode, StreamConfig, VoxelCoord,
        WalkableSettings,
    };

    /// `note_edit` updates `CoarseGrid`, `WalkableMap` and `Streamer`'s level-1 clip overlay
    /// together when an edit carves through a streamed surface.
    #[test]
    fn note_edit_updates_coarse_walkable_and_clip_overlay() {
        let mut table = MaterialTable::new();
        let rock = table.push(Material::named("rock"));
        let source = Arc::new(PlaneBoxSource::new(rock).with_box([0, 0, 0], [64, 64, 32], rock));
        let (mut writer, mut residency) = World::new(&table).into_writer();
        let world = Arc::clone(writer.world());
        let mut streamer = Streamer::new(
            source,
            StreamConfig {
                residency: Residency {
                    r_full: 2,
                    r_lod: 2,
                    hysteresis: 0,
                    clip: Some(ClipResidency {
                        levels: 1,
                        r_clip: 2,
                        ..Default::default()
                    }),
                },
                workers: 2,
                persist: Default::default(),
            },
        );
        let focus = VoxelCoord([32, 32, 32]);
        streamer.update(&[focus]);
        streamer.wait_idle(&mut residency);

        let clip_at = ClipCoord::new(1, [0, 0, 0]);
        assert!(
            world.clip(clip_at).is_some(),
            "level-1 clip chunk over origin is resident"
        );
        assert_eq!(
            world.clip(clip_at).unwrap().cell([16, 16, 15]),
            rock,
            "clip cell below the surface starts as rock"
        );

        let walkable_cfg = WalkableSettings::default();
        let mut coarse = CoarseGrid::build(&world);
        let mut walkable = WalkableMap::build(&coarse, walkable_cfg);
        let walkable_before = walkable.cells();

        let carved = writer
            .apply(&EditOp::box_(
                Fixed3::voxels([16, 16, 16]),
                Fixed3::voxels([48, 48, 32]),
                Mode::Carve,
            ))
            .expect("carve inside resident chunk");
        assert!(!carved.changed_from.is_empty());

        let notes = note_edit(
            &world,
            &carved,
            EditTargets {
                coarse: Some(&mut coarse),
                walkable: Some(&mut walkable),
                streamer: Some(&mut streamer),
                frame: None,
            },
        );
        assert!(!notes.coarse_changes.is_empty());
        assert!(!notes.walkable_changes.is_empty());

        let expected_coarse = CoarseGrid::build(&world);
        let expected_walkable = WalkableMap::build(&expected_coarse, walkable_cfg);
        assert_eq!(
            coarse.chunk(ChunkCoord([0, 0, 0])),
            expected_coarse.chunk(ChunkCoord([0, 0, 0]))
        );
        assert_eq!(walkable.cells(), expected_walkable.cells());
        assert_ne!(walkable.cells(), walkable_before);

        // Drive one poll so the clip overlay rebuild finishes and lands in `world`.
        streamer.update(&[focus]);
        streamer.wait_idle(&mut residency);
        assert_eq!(
            world.clip(clip_at).unwrap().cell([16, 16, 15]),
            AIR,
            "level-1 clip cell over the carved volume updated to AIR"
        );
    }
}
