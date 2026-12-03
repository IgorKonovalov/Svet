//! The mirror's readings and test hooks: the light walks, the slot and table indices, the
//! column map's counters, as free functions over a [`GpuWorld`], re-exported by
//! [`crate::debug`]. For tools and tests that measure the mirror.

use super::*;

/// Each chunk's light lists, by chunk and then brick slot: a test's view of what the
/// mirror scanned or took from slot images.
pub fn emitter_lists(gpu: &GpuWorld) -> Vec<(ChunkCoord, u16, Vec<LightSample>)> {
    let mut out: Vec<_> = gpu
        .lights
        .chunks
        .iter()
        .flat_map(|(c, l)| l.bricks.iter().map(|(s, v)| (*c, *s, v.clone())))
        .collect();
    out.sort_by_key(|(c, s, _)| (c.0, *s));
    out
}

/// The syncs whose `place_lights` walked the chunks' lists.
pub fn light_walks(gpu: &GpuWorld) -> u64 {
    gpu.lights.walks
}

/// Walks the light ranges in full at every sync, as with every input changed: a test's
/// reference for the walks that skip.
pub fn force_light_walks(gpu: &mut GpuWorld, on: bool) {
    gpu.lights.force_walks = on;
}

/// [`GpuWorld::lights_ready_near`] walked in full, for tests that compare the two.
pub fn lights_ready_near_uncached(gpu: &GpuWorld, coord: ChunkCoord, r: i32) -> bool {
    let rr = i64::from(r).pow(2);
    gpu.lights.chunks.iter().all(|(c, l)| {
        let gap2: i64 = (0..3)
            .map(|k| i64::from(((c.0[k] - coord.0[k]).abs() - 1).max(0)).pow(2))
            .sum();
        gap2 >= rr || (l.placed && !gpu.lights.dirty.contains(c))
    })
}

/// Bytes written to the GPU over the mirror's life.
pub fn bytes_written(gpu: &GpuWorld) -> u64 {
    gpu.up.bytes_written
}

/// The bin of the page holding unit `u`, `None` for a free or never-issued page.
pub fn bin_of_unit(gpu: &GpuWorld, u: u32) -> Option<usize> {
    gpu.pool.bin_of_unit(u)
}

/// The column map's bytes on the GPU.
pub fn column_map_bytes(gpu: &GpuWorld) -> u64 {
    gpu.columns.bytes()
}

/// The column map's sheets held for chunks outside the window: 0 once a sync has moved
/// the window, because the move drops every leaving chunk with its sheet. The bake's
/// shadow reads a column's lowest top as a delta of the noted chunks on that invariant.
pub fn column_sheets_outside_window(gpu: &GpuWorld) -> usize {
    gpu.columns.sheets_outside(gpu.window.min, gpu.window.size)
}

/// The window's size in chunks along x and y: the column map's tiles per axis.
pub fn column_tiles(gpu: &GpuWorld) -> [i32; 2] {
    gpu.columns.tiles()
}

/// The window's highest column top as the map holds it (the largest top of its tiles), or
/// [`COLUMN_NONE`].
pub fn column_top_max(gpu: &GpuWorld) -> i32 {
    gpu.columns.top_max()
}

/// Images waiting for their chunks' uploads.
pub fn held_images(gpu: &GpuWorld) -> usize {
    gpu.images.held.len()
}

/// The free slots of bin `k`, in the order they will be reused last-first.
pub fn free_slots(gpu: &GpuWorld, k: usize) -> &[u32] {
    &gpu.pool.bins[k].free
}

/// Record index of `coord`, if it is mirrored.
pub fn record_index(gpu: &GpuWorld, coord: ChunkCoord) -> Option<u32> {
    gpu.recs.mirrored.get(&coord).map(|m| m.record)
}

/// Index of `coord` in the chunk table: the coordinate wrapped into the window size.
pub fn table_index(gpu: &GpuWorld, c: ChunkCoord) -> u32 {
    let w = gpu.window.size.map(|v| v.max(1));
    let wr = [0, 1, 2].map(|k| c.0[k].rem_euclid(w[k]) as u32);
    let w = w.map(|v| v as u32);
    wr[0] + w[0] * (wr[1] + w[1] * wr[2])
}

/// The samples from 0 to the buffer's high-water mark; freeing the top range lowers it.
pub fn light_span(gpu: &GpuWorld) -> u32 {
    gpu.lights.ranges.high()
}

impl GpuWorld {
    /// Moved to [`crate::debug::emitter_lists`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::emitter_lists`")]
    pub fn emitter_lists(&self) -> Vec<(ChunkCoord, u16, Vec<LightSample>)> {
        crate::debug::emitter_lists(self)
    }

    /// Moved to [`crate::debug::light_walks`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::light_walks`")]
    pub fn light_walks(&self) -> u64 {
        crate::debug::light_walks(self)
    }

    /// Moved to [`crate::debug::force_light_walks`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::force_light_walks`")]
    pub fn force_light_walks(&mut self, on: bool) {
        crate::debug::force_light_walks(self, on)
    }

    /// Moved to [`crate::debug::lights_ready_near_uncached`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::lights_ready_near_uncached`"
    )]
    pub fn lights_ready_near_uncached(&self, coord: ChunkCoord, r: i32) -> bool {
        crate::debug::lights_ready_near_uncached(self, coord, r)
    }

    /// Moved to [`crate::debug::bytes_written`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::bytes_written`")]
    pub fn bytes_written(&self) -> u64 {
        crate::debug::bytes_written(self)
    }

    /// Moved to [`crate::debug::bin_of_unit`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::bin_of_unit`")]
    pub fn bin_of_unit(&self, u: u32) -> Option<usize> {
        crate::debug::bin_of_unit(self, u)
    }

    /// Moved to [`crate::debug::column_map_bytes`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::column_map_bytes`")]
    pub fn column_map_bytes(&self) -> u64 {
        crate::debug::column_map_bytes(self)
    }

    /// Moved to [`crate::debug::column_sheets_outside_window`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::column_sheets_outside_window`"
    )]
    pub fn column_sheets_outside_window(&self) -> usize {
        crate::debug::column_sheets_outside_window(self)
    }

    /// Moved to [`crate::debug::column_tiles`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::column_tiles`")]
    pub fn column_tiles(&self) -> [i32; 2] {
        crate::debug::column_tiles(self)
    }

    /// Moved to [`crate::debug::column_top_max`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::column_top_max`")]
    pub fn column_top_max(&self) -> i32 {
        crate::debug::column_top_max(self)
    }

    /// Moved to [`crate::debug::held_images`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::held_images`")]
    pub fn held_images(&self) -> usize {
        crate::debug::held_images(self)
    }

    /// Moved to [`crate::debug::free_slots`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::free_slots`")]
    pub fn free_slots(&self, k: usize) -> &[u32] {
        crate::debug::free_slots(self, k)
    }

    /// Moved to [`crate::debug::record_index`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::record_index`")]
    pub fn record_index(&self, coord: ChunkCoord) -> Option<u32> {
        crate::debug::record_index(self, coord)
    }

    /// Moved to [`crate::debug::table_index`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::table_index`")]
    pub fn table_index(&self, c: ChunkCoord) -> u32 {
        crate::debug::table_index(self, c)
    }

    /// Moved to [`crate::debug::light_span`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::light_span`")]
    pub fn light_span(&self) -> u32 {
        crate::debug::light_span(self)
    }
}
