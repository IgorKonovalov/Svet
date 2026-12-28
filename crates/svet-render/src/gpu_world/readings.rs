//! The mirror's readings and test hooks: the light walks, the slot and table indices, the
//! column map's counters, as free functions over a [`GpuWorld`], re-exported by
//! [`crate::debug`]. For tools and tests that measure the mirror.

use super::*;

impl GpuWorld {
    /// Whether any mirrored liquid chunk (near or far) intersects any view frustum in `views`
    /// (Plan 0190 Phase 2): dry views of liquid-capable worlds skip `LIGHTING2_LIQUID` and the
    /// full-screen `liquid` pass completely.
    pub(crate) fn liquid_visible_in(&self, views: &[crate::View]) -> bool {
        if !self.mats.has_liquid {
            return false;
        }
        let far_empty = self.far.as_ref().is_none_or(|f| f.liquid_chunks.is_empty());
        if self.liquid_near.is_empty() && far_empty {
            return false;
        }
        let aabb_in_view = |v: &crate::View, bmin: [f32; 3], bmax: [f32; 3]| -> bool {
            let dot_p = |n: [f32; 3]| -> f32 {
                let px = if n[0] >= 0.0 { bmax[0] } else { bmin[0] };
                let py = if n[1] >= 0.0 { bmax[1] } else { bmin[1] };
                let pz = if n[2] >= 0.0 { bmax[2] } else { bmin[2] };
                (px - v.origin[0]) * n[0] + (py - v.origin[1]) * n[1] + (pz - v.origin[2]) * n[2]
            };
            let fwd = v.fwd;
            if dot_p(fwd) < -2.0 {
                return false;
            }
            let n_left = [
                fwd[0] * v.tan_left + v.right[0],
                fwd[1] * v.tan_left + v.right[1],
                fwd[2] * v.tan_left + v.right[2],
            ];
            let n_right = [
                fwd[0] * v.tan_right - v.right[0],
                fwd[1] * v.tan_right - v.right[1],
                fwd[2] * v.tan_right - v.right[2],
            ];
            let n_top = [
                fwd[0] * v.tan_up - v.up[0],
                fwd[1] * v.tan_up - v.up[1],
                fwd[2] * v.tan_up - v.up[2],
            ];
            let n_bot = [
                fwd[0] * v.tan_down + v.up[0],
                fwd[1] * v.tan_down + v.up[1],
                fwd[2] * v.tan_down + v.up[2],
            ];
            dot_p(n_left) >= 0.0
                && dot_p(n_right) >= 0.0
                && dot_p(n_top) >= 0.0
                && dot_p(n_bot) >= 0.0
        };
        let margin = 2.0_f32;
        for &c in &self.liquid_near {
            let bmin = [
                (c.0[0] * 64) as f32 - margin,
                (c.0[1] * 64) as f32 - margin,
                (c.0[2] * 64) as f32 - margin,
            ];
            let bmax = [
                ((c.0[0] + 1) * 64) as f32 + margin,
                ((c.0[1] + 1) * 64) as f32 + margin,
                ((c.0[2] + 1) * 64) as f32 + margin,
            ];
            if views.iter().any(|v| aabb_in_view(v, bmin, bmax)) {
                return true;
            }
        }
        if let Some(far) = &self.far {
            for &at in &far.liquid_chunks {
                let lo = at.min_voxel();
                let span = at.span() as f32;
                let m = (1u32 << at.level) as f32 + margin;
                let bmin = [lo[0] as f32 - m, lo[1] as f32 - m, lo[2] as f32 - m];
                let bmax = [
                    lo[0] as f32 + span + m,
                    lo[1] as f32 + span + m,
                    lo[2] as f32 + span + m,
                ];
                if views.iter().any(|v| aabb_in_view(v, bmin, bmax)) {
                    return true;
                }
            }
        }
        false
    }

    /// CPU evaluation of `mirror.wgsl::column_top(p)` (with `far_levels` active clip levels),
    /// bit-identical to the GPU `column_map` / `level_columns` query.
    fn column_top_cpu(&self, p: [f32; 3], far_levels: u32) -> i32 {
        let min = self.window.min;
        let size = self.window.size;
        let lo = [min[0] * 64, min[1] * 64];
        let hi = [(min[0] + size[0]) * 64 - 1, (min[1] + size[1]) * 64 - 1];
        let raw = [p[0].floor() as i32, p[1].floor() as i32];
        if (raw[0] < lo[0] || raw[0] > hi[0] || raw[1] < lo[1] || raw[1] > hi[1]) && far_levels > 0
        {
            return self.far.as_ref().map_or(COLUMN_NONE, |f| {
                f.level_cell_top(raw, far_levels, far::clip_edge(&self.cfg))
            });
        }
        let x = [raw[0].clamp(lo[0], hi[0]), raw[1].clamp(lo[1], hi[1])];
        let c = [x[0] >> 6, x[1] >> 6];
        let local = [
            (x[0] - c[0] * 64) / COLUMN_CELL,
            (x[1] - c[1] * 64) / COLUMN_CELL,
        ];
        let z_range = min[2]..min[2] + size[2].max(1);
        let near_top = self.columns.cell_top(c, local, z_range);
        if far_levels > 0 {
            let far_top = self.far.as_ref().map_or(COLUMN_NONE, |f| {
                f.level_cell_top(x, far_levels, far::clip_edge(&self.cfg))
            });
            return near_top.max(far_top);
        }
        near_top
    }

    /// Precomputes `composite.wgsl`'s 16-tap `open_cam` fraction for `eye` once per view on
    /// the CPU (Plan 0190 Phase 2), matching the WGSL 16-tap ring bit-identically.
    pub(crate) fn open_cam_for(&self, eye: [f32; 3], far_levels: u32) -> f32 {
        let mut open = 0.0_f32;
        for i in 0..16u32 {
            let a = (i % 8) as f32 * (std::f32::consts::PI / 4.0)
                + (i / 8) as f32 * (std::f32::consts::PI / 8.0);
            let r = if i >= 8 { 32.0 } else { 16.0 };
            let q = [eye[0] + a.cos() * r, eye[1] + a.sin() * r, eye[2]];
            let top = self.column_top_cpu(q, far_levels);
            if q[2] >= top.wrapping_add(1) as f32 {
                open += 1.0;
            }
        }
        open / 16.0
    }
}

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

/// The static prefiltered far-normal store's textures (ADR-0122): the clip levels' (three
/// layers) and the two mips over level 3 (one texture of two mips), `rg32uint`, readable by
/// copy (`sun_term.wgsl`'s `Store`).
pub fn sun_store_textures(gpu: &GpuWorld) -> [&wgpu::Texture; 2] {
    gpu.sun_store()
}

/// The sun term's books (ADR-0112): the computed tiles marked stale, the resident tiles never
/// computed, and the books' CPU bytes.
pub fn sun_term_books(gpu: &GpuWorld) -> [usize; 3] {
    let s = gpu.sun_terms();
    [s.stale().len(), s.uncomputed(), s.bytes()]
}

/// What staled the sun term's tiles the pass computed, summed since the mirror's start.
pub fn sun_term_causes(gpu: &GpuWorld) -> sun_term::SunTermCauses {
    gpu.sun_terms().causes()
}

/// The sun term's tile of world column `x` in `layer` (0 the near map, `k` clip level `k`) as
/// the stale set's books hold it, and the highest top last written to it (`None` for a tile
/// with no top, or an absent one).
pub fn sun_term_state(
    gpu: &GpuWorld,
    layer: u8,
    x: [i32; 2],
) -> (sun_term::SunTileState, Option<i32>) {
    let span = sun_term::tile_span(layer);
    let col = x.map(|v| v.div_euclid(span));
    gpu.sun_terms().state(sun_term::SunTile { layer, col })
}

/// The store's texel of world column `x` in `layer` (0 the near map, `k` clip level `k`):
/// its texel in that layer's texture (`sun_store_textures`; a level's in its array layer
/// `k - 1`), `None` where the layer's window does not hold the column.
pub fn sun_term_texel(gpu: &GpuWorld, layer: u8, x: [i32; 2]) -> Option<[u32; 2]> {
    let (min, tiles) = gpu.sun_terms().window(layer)?;
    let span = sun_term::tile_span(layer);
    let col = x.map(|v| v.div_euclid(span));
    if (0..2).any(|a| !(0..tiles[a]).contains(&(col[a] - min[a]))) {
        return None;
    }
    let cell = super::columns::COLUMN_CELL << layer;
    Some([0, 1].map(|a| {
        (col[a].rem_euclid(tiles[a]) * super::columns::COLUMN_CELLS + (x[a] - col[a] * span) / cell)
            as u32
    }))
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

/// Images waiting for their chunks' uploads.
pub fn held_images(gpu: &GpuWorld) -> usize {
    gpu.images.held.values().filter(|h| h.is_live()).count()
}

/// Render-thread brick liquid scans performed by `upload_record` over the mirror's life
/// (0 on worker-packed `SlotImage` uploads, ADR-0143).
pub fn liquid_brick_scans(gpu: &GpuWorld) -> u64 {
    gpu.liquid_brick_scans
}

/// Mirrored near-window chunks recorded as holding at least one `LIQUID` voxel, sorted.
pub fn liquid_near_chunks(gpu: &GpuWorld) -> Vec<ChunkCoord> {
    let mut out: Vec<ChunkCoord> = gpu.liquid_near.iter().copied().collect();
    out.sort_unstable();
    out
}

/// The freed slots of bin `k` (`slot < hwm`, in pages still owned by bin `k`), ascending.
pub fn free_slots(gpu: &GpuWorld, k: usize) -> Vec<u32> {
    gpu.pool.free_slots(k)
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

/// The bricks `coord` waits to upload (bit `s` of word `s / 64` is slot `s`): the union of what
/// the change feed named since its last upload, every brick for a chunk queued whole; none
/// when it is not pending.
pub fn queued_bricks(gpu: &GpuWorld, coord: ChunkCoord) -> [u64; 8] {
    gpu.queued_bricks(coord)
}

/// The mirror's change feed backlog: entries left past its cursor, chunks of the window's
/// entering slabs not yet looked up, and chunks the held-set check has left (ADR-0106).
pub fn feed_backlog(gpu: &GpuWorld, world: &World) -> (usize, usize, usize) {
    (
        world.unread(&gpu.feed.cursor),
        gpu.feed.entering.len(),
        gpu.feed.held.left(),
    )
}

/// The pool's and the staging belt's counters.
impl GpuWorld {
    /// Pages ever handed out from the reservation, free ones included: the pool's high-water
    /// mark in pages.
    pub fn pages_issued(&self) -> u32 {
        self.pool.next_page
    }

    /// Pages handed out whose live slots fell to zero, ascending: free for any bin.
    pub fn free_pages(&self) -> Vec<u32> {
        self.pool.free_pages.iter().collect()
    }

    /// The staging belt's chunks, active, closed, in flight and free, each
    /// [`BELT_CHUNK_BYTES`] (or one run's size, past it): host memory held mapped for the
    /// mirror's uploads.
    pub fn belt_chunks(&self) -> usize {
        self.up.belt.chunks.len()
    }

    /// Times a sync left the belt holding more than [`BELT_KEEP_CHUNKS`] chunks and replaced
    /// it.
    pub fn belt_trims(&self) -> u64 {
        self.up.belt.trims
    }
}

/// The bake half's whole copy of the mirror's state as one frame's notes would hand it
/// (`ShadowNotes` read whole), printed: what `Shadow` would hold after taking them. Plan 0033
/// Phase 1 bar 7 compares it with the far field on and off.
pub fn shadow_notes(gpu: &GpuWorld) -> String {
    let mut n = crate::bake::queue::notes(gpu, None, None, None);
    // The notes list the mirror's maps in their iteration order: sorted, two mirrors holding
    // the same state print the same.
    let mut chunks: Vec<_> = n.chunks.into_iter().collect();
    chunks.sort_unstable_by_key(|(c, _)| *c);
    let mut columns: Vec<_> = n.columns.into_iter().collect();
    columns.sort_unstable_by_key(|(c, _)| *c);
    if let Some(l) = n.lights.as_mut() {
        l.sort_unstable_by_key(|(c, _)| *c);
    }
    format!(
        "ShadowNotes {{ window: {:?}, from_window: {:?}, light_radius: {}, changed: {:?}, chunks: {:?}, columns: {:?}, lights: {:?}, lights_whole: {}, whole: {} }}",
        n.window,
        n.from_window,
        n.light_radius,
        n.changed,
        chunks,
        columns,
        n.lights,
        n.lights_whole,
        n.whole
    )
}

/// The chunk table's first level entry: the far field's level windows follow the near
/// window's entries.
pub fn clip_table_base(gpu: &GpuWorld) -> u32 {
    gpu.clip_table_base()
}

/// Pending far-field clip uploads plus dirty far-field column tiles, in O(1).
pub fn far_pending(gpu: &GpuWorld) -> u64 {
    gpu.far_pending()
}

/// The far field's counts (`GpuWorld::set_far`): what it holds, waits on and has moved; none
/// with no far field set.
pub fn far_stats(gpu: &GpuWorld) -> Option<FarStats> {
    gpu.far_stats()
}

/// The level tiles whose absent mark the GPU holds set after the last sync (a clip chunk
/// of the column that the level holds at rest is not mirrored; the horizon walk reads the
/// next coarser level there): per level 1 to 5, the marked columns in clip chunks of that
/// level, ascending. Empty with no far field set.
pub fn far_marked_tiles(gpu: &GpuWorld) -> [Vec<[i32; 2]>; svet_world::lod::CLIP_LEVELS as usize] {
    gpu.far_marked_tiles()
}

/// Whether clip chunk `at` is mirrored: held by the far field with no upload of it pending;
/// false with no far field set.
pub fn clip_mirrored(gpu: &GpuWorld, at: svet_world::lod::ClipCoord) -> bool {
    gpu.clip_mirrored(at)
}

/// Holds clip chunk `at` out of the mirror (`on`): freed at once, its table entry written
/// absent at the next sync, and kept pending without an upload until released (`!on`); a
/// test's stand-in for a clip chunk that has not arrived. Nothing with no far field set.
pub fn hold_clip(gpu: &mut GpuWorld, at: svet_world::lod::ClipCoord, on: bool) {
    gpu.hold_clip(at, on);
}

/// Holds the sun term's pass (`on`): no tile is computed until released (`!on`), so every
/// column reads as never computed; a test's stand-in for a sun term still queued.
pub fn hold_sun_term(gpu: &GpuWorld, on: bool) {
    gpu.sun_terms().hold(on);
}

/// The far field's column tiles of level `level` (1 to 3) as the GPU holds them, mip 0, rows
/// top to bottom: each level window's columns at their coordinates modulo the window's edge.
pub fn far_column_texels(gpu: &GpuWorld, level: u8) -> Vec<i32> {
    let t = &gpu.level_columns;
    let (w, h) = (t.width(), t.height());
    let row = 4 * w;
    let padded = row.div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("far column texels"),
        size: u64::from(padded * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: t,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: u32::from(level) - 1,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let bytes = crate::readback::read_buffer(&gpu.device, &gpu.queue, &buffer, 0, buffer.size());
    bytes
        .chunks(padded as usize)
        .flat_map(|r| r[..row as usize].chunks(4))
        .map(|b| i32::from_le_bytes(b.try_into().expect("four bytes")))
        .collect()
}

/// Per level, the `Cells` clip chunks the far field holds, their quads meshed alone as the
/// stream workers mesh them (and as the pool draws them), and their quads meshed against their
/// neighbours as `world` holds them. A reading: it meshes every chunk twice on the caller's
/// thread.
pub fn far_mesh_alone_cost(
    gpu: &GpuWorld,
    world: &svet_world::World,
) -> [[u64; 3]; svet_world::lod::CLIP_LEVELS as usize] {
    gpu.far_mesh_alone_cost(world)
}

/// The quads the far field draws for clip chunk `at` as `world` holds it, with no mirror: a
/// `Cells` clip chunk meshed alone as the stream workers mesh it, a uniform one against its
/// neighbours (absent is air); none when `world` holds no `at`.
pub fn far_clip_quads(world: &svet_world::World, at: svet_world::lod::ClipCoord) -> Option<usize> {
    far::clip_quads(world, at)
}

/// [`far_clip_quads`]' quads as the pool holds them, two words each (`far_raster.wgsl`'s
/// layout: the face in bits 18..21 of the first), in face order.
pub fn far_clip_quad_words(
    world: &svet_world::World,
    at: svet_world::lod::ClipCoord,
) -> Option<Vec<[u32; 2]>> {
    far::clip_quad_words(world, at)
}

/// The far field's clip chunks waiting for an upload by the pool's range each would take: per
/// bin with one, its range in quads and the chunks. A reading: it meshes on the caller's thread
/// each pending `Cells` chunk no worker meshed.
pub fn far_pending_need(gpu: &GpuWorld, world: &svet_world::World) -> Vec<[u64; 2]> {
    gpu.far_pending_need(world)
}

/// The quads the far field's pool takes for a mesh of `n` quads (its bin's range); none past
/// the largest bin.
pub fn far_range_quads(n: u32) -> Option<u32> {
    far::range_quads(n)
}
