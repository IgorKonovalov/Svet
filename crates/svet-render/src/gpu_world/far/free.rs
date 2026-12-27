//! The far field's free entries (ADR-0116): a uniform clip chunk that draws nothing as it
//! arrives never enters the upload queue. The sync that finds it writes its table entry,
//! outside the sync's byte and time budgets: no record, no quad, one word of the table's
//! next flush.

use super::*;

impl GpuWorld {
    /// Places the clip chunks queued since the last sync: one that costs no upload has its
    /// entry written here ([`GpuWorld::write_free`]), outside the upload byte budget, and
    /// leaves the queue; the others are pushed into `far.order` for lazy ring classification.
    /// Sliced every 256 chunks against `far_wall_spent` so large scrolls stay inside
    /// `sync_budget_time` (ADR-0143).
    pub(super) fn place_arrived(
        &mut self,
        far: &mut FarState,
        world: &World,
        from: std::time::Duration,
    ) {
        if far.arrived.is_empty() || self.far_wall_spent(from) {
            return;
        }
        profiling::scope!("mirror sync: far free entries");
        self.mats.sync_flags(&world.materials());
        const PLACE_BATCH: usize = 64;
        let mut processed = 0usize;
        while let Some(at) = far.arrived.pop() {
            if !far.pending_contains(at) {
                continue;
            }
            if !far.held_back.contains(&at) && self.write_free(far, world, at) {
                far.unpend(at);
            } else {
                far.order.push(at);
            }
            processed += 1;
            if processed.is_multiple_of(PLACE_BATCH) && self.far_wall_spent(from) {
                break;
            }
        }
    }

    /// Writes clip chunk `at`'s entry when it costs no upload: a uniform chunk that draws
    /// nothing now (air, a translucent material, or solid with no neighbour to show a side
    /// to), or one the mirror holds no entry for (outside its level's window, or gone from
    /// `world`). False, with nothing changed, for a chunk the queue uploads: `Cells`, or
    /// uniform solid with a draw. A uniform solid chunk written here gains its draw when a
    /// neighbour's entry changes ([`GpuWorld::draw_uniform_beside`]).
    fn write_free(&mut self, far: &mut FarState, world: &World, at: ClipCoord) -> bool {
        let w = clip_edge(&self.cfg);
        let l = usize::from(at.level) - 1;
        if at.level > far.levels || !in_window(at.chunk.0, far.min[l], w) {
            return true;
        }
        let Some(chunk) = world.clip(at) else {
            self.free_clip(far, at);
            return true;
        };
        let ClipChunk::Uniform(m) = &*chunk else {
            return false;
        };
        let entry = uniform_entry(world, *m);
        if !shows_a_side(entry) && uniform_drawn(far, at, w) {
            return false;
        }
        self.free_clip(far, at);
        self.hold_clip_entry(far, at, &chunk, entry, false, None);
        far.stats.free += 1;
        true
    }
}

/// A uniform clip chunk's table entry: [`EMPTY_BIT`] for air, [`CLIP_UNIFORM_BIT`] with the
/// material for a solid one, both bits for a translucent one.
pub(super) fn uniform_entry(world: &World, m: MaterialId) -> u32 {
    if m == AIR {
        EMPTY_BIT
    } else if world.materials().is_translucent(m) {
        CLIP_UNIFORM_BIT | EMPTY_BIT | u32::from(m)
    } else {
        CLIP_UNIFORM_BIT | u32::from(m)
    }
}
