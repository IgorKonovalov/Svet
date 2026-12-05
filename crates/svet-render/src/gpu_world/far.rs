//! The far field in the mirror (ADR-0028, ADR-0095): the clip levels' static tables, records
//! and slots the march walks, and the pool of quads the raster pass draws. Both are placed once
//! around a focus from the clip chunks the world holds; nothing scrolls, streams or patches.
//!
//! The chunk table holds, past the near window's entries, one window of `W^3` entries a level,
//! `W = 2 clip_window + 1` clip chunks on an edge around the focus's clip chunk of that level,
//! indexed by the coordinate modulo `W` per axis (`far_walk.wgsl`). An entry is `ABSENT`,
//! `EMPTY_BIT` alone for uniform air, `CLIP_UNIFORM_BIT` with the material for a uniform solid
//! clip chunk (no record), or the record of a `Cells` clip chunk, written as a full chunk's from
//! the clip chunk's bricks, with `EMPTY_BIT` when no brick holds a solid cell. Clip records come
//! from the records the mirror reserves, [`GpuWorldConfig::clip_records`] of them past the near
//! window's, and their slots from the shared bins.

use super::*;
use crate::far_mesh::{FarMesh, mesh_clips};

/// The table entry bit of a uniform solid clip chunk; its material is under [`MATERIAL_MASK`].
pub(crate) const CLIP_UNIFORM_BIT: u32 = 1 << 31;

/// How the far field is drawn (ADR-0095's spike): not, marched over the clip records, or
/// rasterised from the clip chunks' quads before the march.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FarDraw {
    /// No far field.
    #[default]
    Off,
    /// The march walks the clip levels' tables, records and slots.
    March,
    /// A raster pass draws the levels' quads; the march adopts its record.
    Raster,
}

impl FarDraw {
    /// Every draw, in the menu's order.
    pub const ALL: [Self; 3] = [Self::Off, Self::March, Self::Raster];

    /// The draw's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::March => "march",
            Self::Raster => "raster",
        }
    }

    /// The draw named `s`.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == s)
    }

    /// The draw after this one in [`FarDraw::ALL`], cyclically.
    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.word() as usize + 1) % Self::ALL.len()]
    }

    /// The far uniform's draw word.
    pub(crate) fn word(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::March => 1,
            Self::Raster => 2,
        }
    }
}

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
    /// Per level: `Cells` clip chunks (a record each under the march).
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
    /// Quads per level (the raster draw).
    pub quads: [u64; 3],
    /// Bytes of the quad pool.
    pub mesh_bytes: u64,
    /// Wall milliseconds of the whole upload, the meshing included.
    pub upload_ms: f64,
    /// Wall milliseconds of the meshing.
    pub mesh_ms: f64,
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

    /// Places the far field once around `focus` from the clip chunks `world` holds at levels 1
    /// to `levels`: with `march`, the level tables, clip records and slots; with `mesh`, the quads
    /// meshed on `threads` threads. Writes the tables at once and records the slot and record
    /// copies into `enc`, which the caller submits before a frame reads them. A second call
    /// does nothing and returns the first's figures zeroed but for `levels`.
    pub fn upload_far(
        &mut self,
        world: &World,
        focus: VoxelCoord,
        levels: u8,
        (march, mesh): (bool, bool),
        threads: usize,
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
        let r = self.cfg.clip_window;
        let w = clip_edge(&self.cfg);
        let cube = (w * w * w) as usize;
        let mut min = [[0; 3]; 3];
        let mut coords = Vec::new();
        let mut st = SyncStats::default();
        for k in 1..=levels.min(svet_world::lod::CLIP_LEVELS) {
            let li = usize::from(k) - 1;
            let span = 64i64 << k;
            let center = focus.0.map(|v| i64::from(v).div_euclid(span) as i32);
            min[li] = center.map(|c| c - r);
            let mut table = vec![ABSENT; cube];
            for at in world.clip_coords().into_iter().filter(|c| c.level == k) {
                let rel = [0, 1, 2].map(|a| at.chunk.0[a] - min[li][a]);
                if rel.iter().any(|&v| !(0..w).contains(&v)) {
                    continue;
                }
                coords.push(at);
                let Some(chunk) = world.clip(at) else {
                    continue;
                };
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
                    svet_world::lod::ClipChunk::Cells(ch) if march => {
                        out.cells[li] += 1;
                        self.upload_clip_record(ch, enc, &mut st)?
                    }
                    svet_world::lod::ClipChunk::Cells(_) => {
                        out.cells[li] += 1;
                        ABSENT
                    }
                };
            }
            if march {
                let at = (u64::from(self.clip_table_base()) + li as u64 * cube as u64) * 4;
                self.queue
                    .write_buffer(&self.up.table, at, bytemuck::cast_slice(&table));
                out.table_bytes += cube as u64 * 4;
            }
        }
        for k in 0..BIN_COUNT {
            self.flush_stage(k, enc, &mut st);
        }
        self.flush_records(enc, &mut st);
        self.up.belt.finish(enc);
        out.record_bytes = (out.cells.iter().sum::<u32>() as u64) * RECORD_BYTES * u64::from(march);
        out.slot_bytes = st.bytes.saturating_sub(out.record_bytes);
        let pool = if mesh {
            let t = now();
            let table = world.materials();
            let m = mesh_clips(
                world,
                &coords,
                |id| id != AIR && !table.is_translucent(id),
                threads,
            );
            out.mesh_ms = ms_since(t);
            out.quads = m.quads_per_level();
            out.mesh_bytes = m.bytes();
            Some(self.mesh_pool(&m))
        } else {
            None
        };
        self.far = Some(FarState {
            levels,
            min,
            mesh: pool,
        });
        out.upload_ms = ms_since(start);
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
