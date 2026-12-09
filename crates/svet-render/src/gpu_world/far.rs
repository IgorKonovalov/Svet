//! The far field in the mirror (ADR-0028, ADR-0095): the pool of quads the raster pass draws,
//! the clip levels' static tables, records and slots, and their column tiles with the sun term
//! beside them (ADR-0112). All are placed once around a focus from the clip chunks the world
//! holds; nothing scrolls, streams or patches.
//!
//! The chunk table holds, past the near window's entries, one window of `W^3` entries a level,
//! `W = 2 clip_window + 1` clip chunks on an edge around the focus's clip chunk of that level,
//! indexed by the coordinate modulo `W` per axis (`far_field.wgsl`). An entry is `ABSENT`,
//! `EMPTY_BIT` alone for uniform air, `CLIP_UNIFORM_BIT` with the material for a uniform solid
//! clip chunk (no record), or the record of a `Cells` clip chunk, written as a full chunk's from
//! the clip chunk's bricks, with `EMPTY_BIT` when no brick holds a solid cell. Clip records come
//! from the records the mirror reserves, [`GpuWorldConfig::clip_records`] of them past the near
//! window's, and their slots from the shared bins.

use super::columns::{self, SHEET_CELLS};
use super::*;
use crate::far_mesh::{FarMesh, MeshedChunk, mesh_clips};
use svet_world::lod::ClipCoord;

/// The table entry bit of a uniform solid clip chunk; its material is under [`MATERIAL_MASK`].
pub(crate) const CLIP_UNIFORM_BIT: u32 = 1 << 31;

/// A meshed chunk as the raster pass draws it: its quads, its index in the chunk buffer, its
/// level and its box in voxels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawChunk {
    pub(crate) first: u32,
    pub(crate) quads: u32,
    pub(crate) level: u8,
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
}

/// The quads on the GPU.
pub(crate) struct MeshPool {
    pub(crate) quads: wgpu::Buffer,
    pub(crate) chunks: wgpu::Buffer,
    pub(crate) draws: Vec<DrawChunk>,
}

/// The far field the mirror holds.
pub(crate) struct FarState {
    pub(crate) levels: u8,
    /// Each level's window minimum, in that level's clip chunks.
    pub(crate) min: [[i32; 3]; 3],
    pub(crate) mesh: Option<MeshPool>,
}

/// What [`GpuWorld::upload_far`] placed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FarUpload {
    /// Clip levels placed.
    pub levels: u8,
    /// Per level: `Cells` clip chunks (a record each).
    pub cells: [u32; 3],
    /// Per level: uniform solid clip chunks.
    pub solid: [u32; 3],
    /// Per level: uniform air clip chunks.
    pub air: [u32; 3],
    /// Bytes of the clip records.
    pub record_bytes: u64,
    /// Bytes of the clip bricks' slots.
    pub slot_bytes: u64,
    /// Bytes of the level tables.
    pub table_bytes: u64,
    /// Per level: clip chunk columns whose column tile holds an opaque top.
    pub column_tiles: [u32; 3],
    /// Bytes of the levels' column tiles, their mips with them ([`GpuWorld::level_columns`]),
    /// and of their sun term ([`GpuWorld::level_terms`]).
    pub column_bytes: u64,
    /// Quads per level (the raster draw).
    pub quads: [u64; 3],
    /// Bytes of the quad pool.
    pub mesh_bytes: u64,
    /// Wall milliseconds of the whole upload, the meshing included.
    pub upload_ms: f64,
    /// Wall milliseconds of the meshing.
    pub mesh_ms: f64,
}

/// The far field's quads meshed in steps over the clip chunks [`GpuWorld::upload_far`] places,
/// in their order: stepped in batches it holds the quads one whole step meshes, so a loading
/// screen can draw between steps.
pub struct FarMeshing {
    coords: Vec<ClipCoord>,
    next: usize,
    mesh: FarMesh,
    ms: f64,
}

impl FarMeshing {
    /// Nothing meshed yet of the clip chunks `world` holds in `mirror`'s level windows around
    /// `focus` at levels 1 to `levels`.
    pub fn around(mirror: &GpuWorld, world: &World, focus: VoxelCoord, levels: u8) -> Self {
        let coords = (1..=levels.min(svet_world::lod::CLIP_LEVELS))
            .flat_map(|k| {
                let min = mirror.clip_window_min(focus, k);
                world
                    .clip_coords()
                    .into_iter()
                    .filter(move |at| at.level == k && mirror.in_clip_window(at.chunk.0, min))
            })
            .collect();
        Self::over(coords)
    }

    /// Every clip chunk meshed on `threads` threads.
    #[must_use]
    pub fn whole(mut self, world: &World, threads: usize) -> Self {
        self.step(world, usize::MAX, threads);
        self
    }

    /// Nothing meshed yet of `coords`.
    pub(crate) fn over(coords: Vec<ClipCoord>) -> Self {
        Self {
            coords,
            next: 0,
            mesh: FarMesh::default(),
            ms: 0.0,
        }
    }

    /// The quads meshed so far.
    #[cfg(test)]
    pub(crate) fn mesh(&self) -> &FarMesh {
        &self.mesh
    }

    /// The clip chunks to mesh.
    pub fn len(&self) -> usize {
        self.coords.len()
    }

    /// Whether there is no clip chunk to mesh.
    pub fn is_empty(&self) -> bool {
        self.coords.is_empty()
    }

    /// The clip chunks meshed so far.
    pub fn meshed(&self) -> usize {
        self.next
    }

    /// Meshes the next `batch` clip chunks on `threads` threads; returns the chunks it meshed.
    pub fn step(&mut self, world: &World, batch: usize, threads: usize) -> usize {
        let t = now();
        let end = self.next.saturating_add(batch).min(self.coords.len());
        let table = world.materials();
        let part = mesh_clips(
            world,
            &self.coords[self.next..end],
            |id| id != AIR && !table.is_translucent(id),
            threads,
        );
        let base = self.mesh.quads.len() as u32;
        self.mesh
            .chunks
            .extend(part.chunks.into_iter().map(|c| MeshedChunk {
                first: c.first + base,
                ..c
            }));
        self.mesh.quads.extend(part.quads);
        let n = end - self.next;
        self.next = end;
        self.ms += ms_since(t);
        n
    }
}

/// The level windows' edge.
pub(crate) fn clip_edge(cfg: &GpuWorldConfig) -> i32 {
    2 * cfg.clip_window + 1
}

#[allow(
    clippy::disallowed_methods,
    reason = "the far field's one-off upload reports its wall time, a reading"
)]
fn now() -> std::time::Instant {
    std::time::Instant::now()
}

#[allow(
    clippy::disallowed_methods,
    reason = "the far field's one-off upload reports its wall time, a reading"
)]
fn ms_since(t: std::time::Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

impl GpuWorld {
    /// The table's first level entry: the near window's entries come first.
    pub(crate) fn clip_table_base(&self) -> u32 {
        self.window.table.len() as u32
    }

    /// The level windows' edge `W` in clip chunks.
    pub(crate) fn clip_window_edge(&self) -> i32 {
        clip_edge(&self.cfg)
    }

    /// The far field placed, if any: its levels and windows, for the far uniform.
    pub(crate) fn far(&self) -> Option<&FarState> {
        self.far.as_ref()
    }

    /// Level `k`'s window minimum around `focus`, in its clip chunks.
    pub(crate) fn clip_window_min(&self, focus: VoxelCoord, k: u8) -> [i32; 3] {
        let span = 64i64 << k;
        focus
            .0
            .map(|v| i64::from(v).div_euclid(span) as i32 - self.cfg.clip_window)
    }

    /// Whether the clip chunk at `c` lies in the level window starting at `min`.
    pub(crate) fn in_clip_window(&self, c: [i32; 3], min: [i32; 3]) -> bool {
        let w = clip_edge(&self.cfg);
        (0..3).all(|a| (0..w).contains(&(c[a] - min[a])))
    }

    /// Places the far field once around `focus` from the clip chunks `world` holds at levels 1
    /// to `levels`: the level tables, clip records and slots, and the quads of `meshing`
    /// ([`FarMeshing::around`] the same focus and levels, meshed to its end) when given. Writes
    /// the tables at once and records the slot and record copies into `enc`, which the caller
    /// submits before a frame reads them. A second call does nothing and returns the first's
    /// figures zeroed but for `levels`.
    pub fn upload_far(
        &mut self,
        world: &World,
        focus: VoxelCoord,
        levels: u8,
        meshing: Option<FarMeshing>,
        enc: &mut wgpu::CommandEncoder,
    ) -> Result<FarUpload, GpuWorldError> {
        let mut out = FarUpload {
            levels,
            ..FarUpload::default()
        };
        if self.far.is_some() || levels == 0 || self.cfg.clip_window == 0 {
            return Ok(out);
        }
        let start = now();
        if !self.mats.written {
            self.mats.read(world.materials());
        }
        let w = clip_edge(&self.cfg);
        let cube = (w * w * w) as usize;
        let mut min = [[0; 3]; 3];
        let mut st = SyncStats::default();
        self.level_columns = columns::level_texture(&self.device, w as u32);
        self.level_terms = columns::level_term_texture(&self.device, w as u32);
        self.level_store = columns::level_store_textures(&self.device, w as u32);
        for k in 1..=levels.min(svet_world::lod::CLIP_LEVELS) {
            let li = usize::from(k) - 1;
            min[li] = self.clip_window_min(focus, k);
            self.sun_terms().place(k, [min[li][0], min[li][1]]);
            let mut table = vec![ABSENT; cube];
            // Per clip chunk column (x, y) of the window, its tile: the largest top over its
            // clip chunks' sheets.
            let mut tiles: std::collections::BTreeMap<[i32; 2], Box<[i32; SHEET_CELLS]>> =
                std::collections::BTreeMap::new();
            for at in world.clip_coords().into_iter().filter(|c| c.level == k) {
                if !self.in_clip_window(at.chunk.0, min[li]) {
                    continue;
                }
                let Some(chunk) = world.clip(at) else {
                    continue;
                };
                if let Some(sheet) = columns::clip_sheet(k, at.chunk.0[2], &chunk, &self.mats) {
                    let tile = tiles
                        .entry([at.chunk.0[0], at.chunk.0[1]])
                        .or_insert_with(|| Box::new([COLUMN_NONE; SHEET_CELLS]));
                    for (t, s) in tile.iter_mut().zip(sheet.iter()) {
                        *t = (*t).max(*s);
                    }
                }
                let wr = at.chunk.0.map(|c| c.rem_euclid(w));
                let i = (wr[0] + w * (wr[1] + w * wr[2])) as usize;
                table[i] = match &*chunk {
                    svet_world::lod::ClipChunk::Uniform(m) if *m == AIR => {
                        out.air[li] += 1;
                        EMPTY_BIT
                    }
                    svet_world::lod::ClipChunk::Uniform(m) => {
                        out.solid[li] += 1;
                        CLIP_UNIFORM_BIT | u32::from(*m)
                    }
                    svet_world::lod::ClipChunk::Cells(ch) => {
                        out.cells[li] += 1;
                        self.upload_clip_record(ch, enc, &mut st)?
                    }
                };
            }
            let at = (u64::from(self.clip_table_base()) + li as u64 * cube as u64) * 4;
            self.queue
                .write_buffer(&self.up.table, at, bytemuck::cast_slice(&table));
            out.table_bytes += cube as u64 * 4;
            // Every column of the window is written, an empty one as COLUMN_NONE.
            let none = [COLUMN_NONE; SHEET_CELLS];
            for y in min[li][1]..min[li][1] + w {
                for x in min[li][0]..min[li][0] + w {
                    let texels = tiles.get(&[x, y]).map_or(&none, |t| &**t);
                    columns::write_level_tile(
                        &self.queue,
                        &self.level_columns,
                        w,
                        li as u32,
                        [x, y],
                        texels,
                    );
                    self.sun_terms().written(
                        super::sun_term::SunTile {
                            layer: k,
                            col: [x, y],
                        },
                        texels,
                    );
                }
            }
            out.column_tiles[li] = tiles.len() as u32;
        }
        out.column_bytes =
            columns::mip_bytes(self.level_columns.width(), self.level_columns.height()) * 3
                + columns::texture_bytes(&self.level_terms)
                + self
                    .level_store
                    .iter()
                    .map(columns::texture_bytes)
                    .sum::<u64>();
        for k in 0..BIN_COUNT {
            self.flush_stage(k, enc, &mut st);
        }
        self.flush_records(enc, &mut st);
        self.up.belt.finish(enc);
        out.record_bytes = (out.cells.iter().sum::<u32>() as u64) * RECORD_BYTES;
        out.slot_bytes = st.bytes.saturating_sub(out.record_bytes);
        let pool = meshing.map(|m| {
            out.mesh_ms = m.ms;
            out.quads = m.mesh.quads_per_level();
            out.mesh_bytes = m.mesh.bytes();
            self.mesh_pool(&m.mesh)
        });
        self.far = Some(FarState {
            levels,
            min,
            mesh: pool,
        });
        out.upload_ms = ms_since(start) + out.mesh_ms;
        Ok(out)
    }

    /// One `Cells` clip chunk's record and slots, as a full chunk's with no band; returns its
    /// table entry.
    fn upload_clip_record(
        &mut self,
        ch: &svet_world::layout::Chunk,
        enc: &mut wgpu::CommandEncoder,
        st: &mut SyncStats,
    ) -> Result<u32, GpuWorldError> {
        let rec = self.recs.alloc(self.pool.layout.reserved_records)?;
        let base = rec as usize * RECORD_WORDS;
        self.recs.entries[base..base + RECORD_WORDS].fill(0);
        for i in 0..CHUNK_BRICKS {
            self.upload_brick(
                ChunkCoord([0; 3]),
                i,
                base + ENTRY_WORD + i,
                ch.brick(i),
                None,
                enc,
                st,
            )?;
        }
        let empty = self.recs.write_bits(base);
        self.stage_record(rec, enc, st);
        st.bytes += RECORD_BYTES;
        Ok(rec | if empty { EMPTY_BIT } else { 0 })
    }

    /// The quads of `m` and their chunk entries as GPU buffers, with each chunk's box.
    fn mesh_pool(&self, m: &FarMesh) -> MeshPool {
        let quads: &[u32] = if m.quads.is_empty() {
            &[0, 0]
        } else {
            bytemuck::cast_slice(&m.quads)
        };
        let mut chunk_words: Vec<[i32; 4]> = Vec::with_capacity(m.chunks.len().max(1));
        let mut draws = Vec::with_capacity(m.chunks.len());
        for c in &m.chunks {
            let lo = c.at.min_voxel();
            let span = c.at.span();
            chunk_words.push([
                lo[0] as i32,
                lo[1] as i32,
                lo[2] as i32,
                i32::from(c.at.level),
            ]);
            draws.push(DrawChunk {
                first: c.first,
                quads: c.quads,
                level: c.at.level,
                min: lo.map(|v| v as f32),
                max: lo.map(|v| (v + span) as f32),
            });
        }
        if chunk_words.is_empty() {
            chunk_words.push([0; 4]);
        }
        let buffer = |label, bytes: &[u8]| {
            wgpu::util::DeviceExt::create_buffer_init(
                &self.device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )
        };
        MeshPool {
            quads: buffer("far quads", bytemuck::cast_slice(quads)),
            chunks: buffer("far chunks", bytemuck::cast_slice(&chunk_words)),
            draws,
        }
    }
}
