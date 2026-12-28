//! The column map (ADR-0070's amendment of 2026-11-18): for each column of `COLUMN_CELL` x
//! `COLUMN_CELL` voxels over the window's footprint, the highest opaque voxel's `z` among the
//! resident chunks of the window, or [`COLUMN_NONE`] where the column holds none. The lighting
//! rays read it to decide whether a ray that ended without a hit reached the sky.
//!
//! Each mirrored chunk keeps a *sheet*: per cell of its 64 x 64 footprint, the highest opaque
//! voxel's local `z` (0..64), or `SHEET_NONE`. A full chunk's sheet is its voxels' exactly; a
//! LOD-only chunk's comes from its level-1 mips, a mip cell of two voxels counting as its top
//! voxel, so it is at most one voxel high. A chunk's upload or drop marks its column dirty, and
//! [`ColumnMap::flush`] writes each dirty column's tile, the max over the sheets of the
//! window's chunks in that column, into an `r32sint` texture of `(W_x 32) x (W_y 32)` texels.
//! The texture is addressed like the chunk table: a column's tile sits at its chunk coordinate
//! wrapped by the window size, so a moving window reuses the tiles of the columns it leaves;
//! a tile whose wrapped slot now names another column is written again at the next flush.
//!
//! On the CPU the map keeps the window's highest top (the largest top of each tile).
//!
//! Each tile carries [`COLUMN_MIPS`] mips of maxima, mip `m`'s texel the highest top over
//! `2^m` map cells an edge, down to one texel a chunk column: the key light's horizon reads a
//! long step's span through them (`key_horizon.wgsl`). The clip levels keep tiles of the same
//! form from their clip chunks' cells ([`level_tiles`]), a map cell two level cells an edge.

use std::collections::{HashMap, HashSet};

use svet_world::{ChunkCoord, layout::Brick};

/// A map cell's edge in voxels.
pub const COLUMN_CELL: i32 = 2;
/// A chunk's footprint in map cells, per axis.
pub const COLUMN_CELLS: i32 = 64 / COLUMN_CELL;
/// A map texel of a column that holds no opaque voxel among the resident chunks.
pub const COLUMN_NONE: i32 = i32::MIN;
/// The mips of a tile: 32 x 32 texels down to one.
pub(crate) const COLUMN_MIPS: u32 = 6;

pub(super) const SHEET_CELLS: usize = (COLUMN_CELLS * COLUMN_CELLS) as usize;
const SHEET_NONE: u8 = 0xFF;

/// A chunk's sheet: per cell, x fastest, the highest opaque voxel's local `z`.
pub(super) type Sheet = Box<[u8; SHEET_CELLS]>;

pub(super) struct ColumnMap {
    texture: wgpu::Texture,
    sheets: ColumnSheets,
}

/// The column map's CPU state: the sheets, the dirty columns and the tiles as written.
pub(super) struct ColumnSheets {
    /// Per tile slot, the tile's lowest top as written: [`ColumnSheets::lowest_top`]'s answer
    /// for the column the slot holds while it is not dirty.
    slot_lows: Vec<i32>,
    /// Per tile slot, a hash of the tile's texels as written ([`texels_version`]):
    /// [`ColumnSheets::version`]'s answer for the column the slot holds while it is not dirty.
    slot_versions: Vec<u64>,
    /// The window's size in chunks along x and y: the tiles per axis.
    tiles: [i32; 2],
    /// The sheets of the mirrored chunks that hold an opaque voxel.
    sheets: HashMap<ChunkCoord, Sheet>,
    /// Columns (chunk x, y) whose tile is written again at the next flush.
    dirty: HashSet<[i32; 2]>,
    /// Per tile slot, the column its texels hold.
    held: Vec<Option<[i32; 2]>>,
    /// The window `[min_x, min_y]` of the last flush, so unchanged or 1-slab moves skip
    /// scanning the full `W_x * W_y` grid.
    last_min: Option<[i32; 2]>,
}

impl ColumnMap {
    pub(super) fn new(device: &wgpu::Device, window_size: [i32; 3]) -> Self {
        let tiles = [window_size[0].max(1), window_size[1].max(1)];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("column map"),
            size: wgpu::Extent3d {
                width: (tiles[0] * COLUMN_CELLS) as u32,
                height: (tiles[1] * COLUMN_CELLS) as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: COLUMN_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Sint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Self {
            texture,
            sheets: ColumnSheets::new(tiles),
        }
    }

    pub(super) fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// The texture's bytes, its mips with it.
    pub(super) fn bytes(&self) -> u64 {
        mip_bytes(self.texture.width(), self.texture.height())
    }

    /// Writes the tiles of the dirty columns inside the window, and of every tile slot that
    /// now names another column. Returns the tiles written.
    pub(super) fn flush(&mut self, queue: &wgpu::Queue, min: [i32; 3], size: [i32; 3]) -> usize {
        let texture = &self.texture;
        self.sheets
            .flush_with(min, size, |tile, _col, _fresh, texels| {
                write_tile(queue, texture, tile, 0, texels);
            })
    }
}

impl std::ops::Deref for ColumnMap {
    type Target = ColumnSheets;

    fn deref(&self) -> &ColumnSheets {
        &self.sheets
    }
}

impl std::ops::DerefMut for ColumnMap {
    fn deref_mut(&mut self) -> &mut ColumnSheets {
        &mut self.sheets
    }
}

impl ColumnSheets {
    /// No sheet, over a window of `tiles` chunks along x and y.
    pub(super) fn new(tiles: [i32; 2]) -> Self {
        let n = (tiles[0] * tiles[1]) as usize;
        Self {
            slot_lows: vec![COLUMN_NONE; n],
            slot_versions: vec![0; n],
            tiles,
            sheets: HashMap::new(),
            dirty: HashSet::new(),
            held: vec![None; n],
            last_min: None,
        }
    }

    /// The window's size in chunks along x and y.
    pub(super) fn tiles(&self) -> [i32; 2] {
        self.tiles
    }

    /// Sets `coord`'s sheet from its bricks: `bricks(i)` is brick `i` (x + 8 y + 64 z) of a
    /// full chunk, or with `mips` mip-brick `i` (x + 4 y + 16 z) of its level 1.
    pub(super) fn set_sheet<'a>(
        &mut self,
        coord: ChunkCoord,
        mips: bool,
        bricks: impl Fn(usize) -> &'a Brick,
        flags: &super::slot::MaterialFlags,
    ) {
        let sheet = if mips {
            sheet_of(4, 2, bricks, flags)
        } else {
            sheet_of(8, 1, bricks, flags)
        };
        self.put_sheet(coord, sheet);
    }

    /// Sets `coord`'s sheet to `sheet`, made off the mirror ([`full_sheet`]); `None` for a
    /// chunk with no opaque voxel.
    pub(super) fn put_sheet(&mut self, coord: ChunkCoord, sheet: Option<Sheet>) {
        let old = match sheet {
            Some(s) => self.sheets.insert(coord, s),
            None => self.sheets.remove(&coord),
        };
        if old.as_deref() != self.sheets.get(&coord).map(|s| &**s) {
            self.dirty.insert([coord.0[0], coord.0[1]]);
        }
    }

    /// Forgets `coord`'s sheet.
    pub(super) fn remove(&mut self, coord: ChunkCoord) {
        if self.sheets.remove(&coord).is_some() {
            self.dirty.insert([coord.0[0], coord.0[1]]);
        }
    }

    /// The top opaque voxel `z` at local map cell `local` inside chunk column `col` over
    /// `z_range`, or [`COLUMN_NONE`] when empty. Matches `column_map` texel `(col, local)`.
    pub(super) fn cell_top(
        &self,
        col: [i32; 2],
        local: [i32; 2],
        z_range: std::ops::Range<i32>,
    ) -> i32 {
        let idx = (local[0] + COLUMN_CELLS * local[1]) as usize;
        for z in z_range.rev() {
            if let Some(sheet) = self.sheets.get(&ChunkCoord([col[0], col[1], z])) {
                let t = sheet[idx];
                if t != SHEET_NONE {
                    return z * 64 + i32::from(t);
                }
            }
        }
        COLUMN_NONE
    }

    /// The sheets held for chunks outside the window `min`, `size` (in chunks).
    pub(super) fn sheets_outside(&self, min: [i32; 3], size: [i32; 3]) -> usize {
        self.sheets
            .keys()
            .filter(|c| (0..3).any(|a| c.0[a] < min[a] || c.0[a] >= min[a] + size[a]))
            .count()
    }

    /// The lowest top over chunk column `col`'s 64 x 64 footprint as the map holds it once
    /// flushed, over the window's chunks `z_range`: [`COLUMN_NONE`] when a cell of it holds no
    /// opaque voxel.
    ///
    /// A column whose tile slot holds it and that is not dirty answers the lowest top its
    /// flush wrote, which the sheets still give: every sheet change marks its column dirty, and
    /// a window move drops (and so dirties) each leaving chunk's sheet, so the column's sheets
    /// lie inside both the flushed and the current `z_range`. Any other column reads its sheets.
    pub(super) fn lowest_top(&self, col: [i32; 2], z_range: std::ops::Range<i32>) -> i32 {
        let s = self.slot(col);
        if self.held[s] == Some(col) && !self.dirty.contains(&col) {
            #[cfg(debug_assertions)]
            assert_eq!(
                self.slot_lows[s],
                self.lowest_of(col, z_range),
                "column {col:?}: the flushed lowest top"
            );
            return self.slot_lows[s];
        }
        self.lowest_of(col, z_range)
    }

    /// The version of chunk column `col`'s tops as the map last wrote them: a hash of the
    /// tile's texels ([`texels_version`]), so two writes of the same tops give the same
    /// version and a write that moves any texel gives another (but for a 64-bit collision).
    /// 0, unknown, for a column whose texels the texture may not hold yet: one that is dirty
    /// (a sheet changed since the flush) or whose tile slot holds another column. A bake that
    /// read the column's tops through the texture is stamped with these versions (ADR-0103's
    /// amendment of 2026-12-04): an unknown one never matches a later version, so the stamp
    /// errs toward the catch-up.
    pub(super) fn version(&self, col: [i32; 2]) -> u64 {
        let s = self.slot(col);
        if self.held[s] == Some(col) && !self.dirty.contains(&col) {
            self.slot_versions[s]
        } else {
            0
        }
    }

    /// The lowest top over chunk column `col`'s footprint, read from the sheets.
    fn lowest_of(&self, col: [i32; 2], z_range: std::ops::Range<i32>) -> i32 {
        let mut texels = [COLUMN_NONE; SHEET_CELLS];
        tile_of(&self.sheets, col, z_range, &mut texels);
        texels.into_iter().min().unwrap_or(COLUMN_NONE)
    }

    /// The tiles of the dirty columns inside the window, and of every tile slot that now names
    /// another column, each handed to `write` with its texel origin, its column, whether its
    /// slot held another column (or none) before, and its texels. Returns the tiles written.
    fn flush_with(
        &mut self,
        min: [i32; 3],
        size: [i32; 3],
        mut write: impl FnMut([u32; 2], [i32; 2], bool, &[i32; SHEET_CELLS]),
    ) -> usize {
        let t = self.tiles;
        let cur_min = [min[0], min[1]];
        if self.last_min != Some(cur_min) {
            let full_scan = self.last_min.is_none_or(|old| {
                (cur_min[0] - old[0]).abs() >= t[0] || (cur_min[1] - old[1]).abs() >= t[1]
            });
            if full_scan {
                for y in cur_min[1]..cur_min[1] + t[1] {
                    for x in cur_min[0]..cur_min[0] + t[0] {
                        let s = self.slot([x, y]);
                        if self.held[s] != Some([x, y]) {
                            self.dirty.insert([x, y]);
                        }
                    }
                }
            } else {
                let old = self.last_min.expect("checked above");
                let dx = cur_min[0] - old[0];
                let dy = cur_min[1] - old[1];
                if dx != 0 {
                    let xr = if dx > 0 {
                        (old[0] + t[0])..(cur_min[0] + t[0])
                    } else {
                        cur_min[0]..old[0]
                    };
                    for y in cur_min[1]..cur_min[1] + t[1] {
                        for x in xr.clone() {
                            let s = self.slot([x, y]);
                            if self.held[s] != Some([x, y]) {
                                self.dirty.insert([x, y]);
                            }
                        }
                    }
                }
                if dy != 0 {
                    let yr = if dy > 0 {
                        (old[1] + t[1])..(cur_min[1] + t[1])
                    } else {
                        cur_min[1]..old[1]
                    };
                    for y in yr {
                        for x in cur_min[0]..cur_min[0] + t[0] {
                            let s = self.slot([x, y]);
                            if self.held[s] != Some([x, y]) {
                                self.dirty.insert([x, y]);
                            }
                        }
                    }
                }
            }
            self.last_min = Some(cur_min);
        }
        if self.dirty.is_empty() {
            return 0;
        }
        let z_range = min[2]..min[2] + size[2].max(1);
        let mut texels = [COLUMN_NONE; SHEET_CELLS];
        let mut n = 0;
        let dirty: Vec<[i32; 2]> = self.dirty.drain().collect();
        for c in dirty {
            if (0..2).any(|k| c[k] < min[k] || c[k] >= min[k] + t[k]) {
                continue;
            }
            tile_of(&self.sheets, c, z_range.clone(), &mut texels);
            let s = self.slot(c);
            let fresh = self.held[s] != Some(c);
            self.held[s] = Some(c);
            let tile = [0, 1].map(|k| (c[k].rem_euclid(t[k]) * COLUMN_CELLS) as u32);
            self.slot_lows[s] = texels.iter().copied().min().unwrap_or(COLUMN_NONE);
            self.slot_versions[s] = texels_version(&texels);
            write(tile, c, fresh, &texels);
            n += 1;
        }
        #[cfg(debug_assertions)]
        for y in cur_min[1]..cur_min[1] + t[1] {
            for x in cur_min[0]..cur_min[0] + t[0] {
                debug_assert_eq!(self.held[self.slot([x, y])], Some([x, y]));
            }
        }
        n
    }

    fn slot(&self, c: [i32; 2]) -> usize {
        let t = self.tiles;
        (c[0].rem_euclid(t[0]) + t[0] * c[1].rem_euclid(t[1])) as usize
    }
}

/// The clip levels' column tiles (Plan 0033 Phase 6): an `r32sint` array texture of three
/// layers, level `k`'s in layer `k - 1`, each `W 32` texels an edge (`W` the level windows'
/// edge in clip chunks) with [`COLUMN_MIPS`] mips. A texel is the highest opaque level cell's
/// top voxel's z over a map cell of two level-`k` cells an edge, [`COLUMN_NONE`] for none; a
/// clip chunk column's tile sits at its coordinate wrapped by `W`, as the level's table entries
/// do. With no far field placed it is one texel a layer, never read.
pub(super) fn level_texture(device: &wgpu::Device, edge: u32) -> wgpu::Texture {
    let side = if edge > 0 {
        edge * COLUMN_CELLS as u32
    } else {
        1
    };
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("level column tiles"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: u32::from(svet_world::lod::CLIP_LEVELS),
        },
        mip_level_count: if edge > 0 { COLUMN_MIPS } else { 1 },
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Sint,
        // COPY_SRC: `debug::far_column_texels` reads the tiles back.
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// The bytes of a texture of four bytes a texel (`r32uint`, `r32sint`), eight bytes (`rg32uint`),
/// or sixteen (`rgba32uint`), its mips with it.
pub(super) fn texture_bytes(t: &wgpu::Texture) -> u64 {
    let texel = match t.format() {
        wgpu::TextureFormat::Rgba32Uint => 16,
        wgpu::TextureFormat::Rg32Uint => 8,
        _ => 4,
    };
    (0..t.mip_level_count())
        .map(|m| u64::from((t.width() >> m).max(1)) * u64::from((t.height() >> m).max(1)) * texel)
        .sum::<u64>()
        * u64::from(t.depth_or_array_layers())
}

/// A static prefiltered far-normal store texture (ADR-0122, Plan 0156 Phase 3): `rg32uint`
/// (8 bytes/texel), `side` texels, `layers` layers, `mips` mips, written by `far_sun.wgsl` and
/// read by `sun_term.wgsl`; 0, as created, is not computed.
pub(super) fn store_texture(
    device: &wgpu::Device,
    label: &str,
    side: [u32; 2],
    layers: u32,
    mips: u32,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: side[0].max(1),
            height: side[1].max(1),
            depth_or_array_layers: layers,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg32Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The clip levels' static normal store ([`store_texture`]): `CLIP_LEVELS` layers of
/// [`level_texture`]'s mip 0's size and addressing, and the two mips over the coarsest level.
pub(super) fn level_store_textures(device: &wgpu::Device, edge: u32) -> [wgpu::Texture; 2] {
    let side = if edge > 0 {
        edge * COLUMN_CELLS as u32
    } else {
        4
    };
    [
        store_texture(
            device,
            "level normal store",
            [side, side],
            u32::from(svet_world::lod::CLIP_LEVELS),
            1,
        ),
        store_texture(
            device,
            "level normal store mips",
            [side / 2, side / 2],
            1,
            2,
        ),
    ]
}

/// Clears `per` x `per` store texels (`per` at most [`COLUMN_CELLS`]) at texel `origin` of
/// `mip` in `store`'s layer `layer` to not computed.
fn clear_store_rect(
    queue: &wgpu::Queue,
    store: &wgpu::Texture,
    origin: [u32; 2],
    layer: u32,
    mip: u32,
    per: u32,
) {
    const ZEROS: [u8; SHEET_CELLS * 8] = [0u8; SHEET_CELLS * 8];
    let bytes = (per * per * 8) as usize;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: store,
            mip_level: mip,
            origin: wgpu::Origin3d {
                x: origin[0],
                y: origin[1],
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &ZEROS[..bytes],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(per * 8),
            rows_per_image: Some(per),
        },
        wgpu::Extent3d {
            width: per,
            height: per,
            depth_or_array_layers: 1,
        },
    );
}

/// Clears a tile's store texels at texel `origin` of `store`'s layer `layer` to not computed.
fn clear_store_tile(queue: &wgpu::Queue, store: &wgpu::Texture, origin: [u32; 2], layer: u32) {
    clear_store_rect(queue, store, origin, layer, 0, COLUMN_CELLS as u32);
}

/// Clears a level tile's store texels at column `col`'s wrapped place in layer `layer` of
/// [`level_store_textures`] of edge `edge`, and for the coarsest level (`layer` 4) its two
/// store mips, to not computed.
pub(super) fn clear_level_store_tile(
    queue: &wgpu::Queue,
    store: &[wgpu::Texture; 2],
    edge: i32,
    layer: u32,
    col: [i32; 2],
) {
    let origin = col.map(|c| (c.rem_euclid(edge) * COLUMN_CELLS) as u32);
    clear_store_tile(queue, &store[0], origin, layer);
    if layer == u32::from(svet_world::lod::CLIP_LEVELS) - 1 {
        let per = COLUMN_CELLS as u32;
        for m in 1..=2u32 {
            clear_store_rect(queue, &store[1], origin.map(|v| v >> m), 0, m - 1, per >> m);
        }
    }
}

/// One clip chunk's column sheet: a uniform opaque clip chunk stores a single top voxel height
/// and material id with zero heap allocation; a `Cells` clip chunk holds a 32 x 32 top-height
/// sheet plus (on liquid worlds only) that opaque cell's `MaterialId`.
#[derive(Clone)]
pub(super) enum ClipSheet {
    Uniform(i32, u16),
    Cells(Box<[i32; SHEET_CELLS]>, Option<Box<[u16; SHEET_CELLS]>>),
}

/// A clip chunk of level `k` at chunk height `z`: per map cell (two level cells an edge, x
/// fastest) the highest opaque cell's top voxel's z, absolute, and (when `flags.has_liquid`)
/// that cell's material id; `None` when no cell is opaque.
pub(super) fn clip_sheet(
    k: u8,
    z: i32,
    chunk: &svet_world::lod::ClipChunk,
    flags: &super::slot::MaterialFlags,
) -> Option<ClipSheet> {
    let cell = 1i32 << k;
    let base = z * 64 * cell;
    match chunk {
        svet_world::lod::ClipChunk::Uniform(m) => {
            flags.opaque[usize::from(*m)].then_some(ClipSheet::Uniform(base + 64 * cell - 1, *m))
        }
        svet_world::lod::ClipChunk::Cells(ch) => {
            let (s, mat) = if flags.has_liquid {
                let (s, m) = full_sheet_with_mat(ch.bricks(), flags)?;
                (s, Some(m))
            } else {
                (full_sheet(ch.bricks(), flags)?, None)
            };
            let mut out = Box::new([COLUMN_NONE; SHEET_CELLS]);
            for (o, &t) in out.iter_mut().zip(s.iter()) {
                if t != SHEET_NONE {
                    *o = base + (i32::from(t) + 1) * cell - 1;
                }
            }
            Some(ClipSheet::Cells(out, mat))
        }
    }
}

/// Cached [`texels_version`] of an all-[`COLUMN_NONE`] tile so empty columns skip hashing.
fn empty_tile_version() -> u64 {
    static VER: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *VER.get_or_init(|| texels_version(&[COLUMN_NONE; SHEET_CELLS]))
}

/// Hash of both height and top-material tiles on liquid worlds so material-only changes flush
/// `level_materials` too.
fn texels_and_mats_version(texels: &[i32; SHEET_CELLS], mats: &[u16; SHEET_CELLS]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    texels.hash(&mut h);
    mats.hash(&mut h);
    h.finish().max(1)
}

/// Merges a clip column's sheets (ordered by ascending chunk height `z`) into `tile`, top-down
/// with early-out once every cell is covered: returns `(texels_version, max_top)`. Because each
/// higher chunk's non-[`COLUMN_NONE`] texel strictly exceeds any lower chunk's, top-down fill
/// is bit-identical to taking the maximum across all sheets. On liquid worlds (`mat_tile` is
/// `Some`), fills the matching top opaque material ids alongside `tile`.
pub(super) fn merge_level_tile<'a>(
    sheets: impl DoubleEndedIterator<Item = &'a ClipSheet>,
    tile: &mut [i32; SHEET_CELLS],
    mut mat_tile: Option<&mut [u16; SHEET_CELLS]>,
) -> (u64, i32) {
    let mut any = false;
    let mut open = SHEET_CELLS;
    let mut high = COLUMN_NONE;
    tile.fill(COLUMN_NONE);
    if let Some(m) = mat_tile.as_deref_mut() {
        m.fill(0);
    }
    for sheet in sheets.rev() {
        if open == 0 {
            break;
        }
        match sheet {
            ClipSheet::Uniform(top, mat) => {
                if !any {
                    tile.fill(*top);
                    if let Some(m) = mat_tile.as_deref_mut() {
                        m.fill(*mat);
                    }
                    let ver = match mat_tile.as_deref() {
                        Some(m) => texels_and_mats_version(tile, m),
                        None => texels_version(tile),
                    };
                    return (ver, *top);
                }
                if let Some(m) = mat_tile.as_deref_mut() {
                    for (t, mt) in tile.iter_mut().zip(m.iter_mut()) {
                        if *t == COLUMN_NONE {
                            *t = *top;
                            *mt = *mat;
                        }
                    }
                } else {
                    for t in tile.iter_mut() {
                        if *t == COLUMN_NONE {
                            *t = *top;
                        }
                    }
                }
                high = high.max(*top);
                any = true;
                break;
            }
            ClipSheet::Cells(s, sm) => {
                if let (Some(m), Some(sm)) = (mat_tile.as_deref_mut(), sm.as_deref()) {
                    for ((t, mt), (&v, &mv)) in tile
                        .iter_mut()
                        .zip(m.iter_mut())
                        .zip(s.iter().zip(sm.iter()))
                    {
                        if *t == COLUMN_NONE && v != COLUMN_NONE {
                            *t = v;
                            *mt = mv;
                            high = high.max(v);
                            open -= 1;
                            any = true;
                        }
                    }
                } else {
                    for (t, &v) in tile.iter_mut().zip(s.iter()) {
                        if *t == COLUMN_NONE && v != COLUMN_NONE {
                            *t = v;
                            high = high.max(v);
                            open -= 1;
                            any = true;
                        }
                    }
                }
            }
        }
    }
    if !any {
        (empty_tile_version(), COLUMN_NONE)
    } else {
        let ver = match mat_tile.as_deref() {
            Some(m) => texels_and_mats_version(tile, m),
            None => texels_version(tile),
        };
        (ver, high)
    }
}

/// Outcome of [`LevelColumnCache::flush_column`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LevelColumnFlush {
    /// Whether `level_columns` received a GPU tile upload (texels changed or first write).
    pub(super) wrote_tile: bool,
    /// Whether `SunTerms` must be updated (column moved in slot, tile changed, or mark changed).
    pub(super) notify_sun: bool,
    /// Merged tile version (`texels_version`, never 0).
    pub(super) version: u64,
    /// Highest opaque voxel in the tile (`COLUMN_NONE` if empty).
    pub(super) high: i32,
}

/// Per-slot CPU cache of `level_columns` (Plan 0161 Phase 3): remembers the last tile version
/// uploaded to each wrapped GPU slot across all three clip levels, which in-window column last
/// synchronized that slot, and whether that column's sheets changed since the last flush.
pub(super) struct LevelColumnCache {
    edge: i32,
    slot_version: Vec<u64>,
    slot_high: Vec<i32>,
    slot_col: Vec<Option<[i32; 2]>>,
    slot_sheets_dirty: Vec<bool>,
}

impl LevelColumnCache {
    pub(super) fn new(edge: i32) -> Self {
        let e = edge.max(0) as usize;
        let n = usize::from(svet_world::lod::CLIP_LEVELS) * e * e;
        Self {
            edge,
            slot_version: vec![0; n],
            slot_high: vec![COLUMN_NONE; n],
            slot_col: vec![None; n],
            slot_sheets_dirty: vec![false; n],
        }
    }

    fn slot(&self, level: u8, col: [i32; 2]) -> usize {
        let w = self.edge;
        let wr = col.map(|c| c.rem_euclid(w));
        (usize::from(level) - 1) * (w * w) as usize + (wr[0] + w * wr[1]) as usize
    }

    /// Invalidates column identity for wrapped slots of `level` whose previous column left the
    /// window `[min[0]..min[0]+edge, min[1]..min[1]+edge]`; keeps `slot_version` because the GPU
    /// `level_columns` texture still holds those texels.
    pub(super) fn place(&mut self, level: u8, min: [i32; 2]) {
        let w = self.edge;
        let square = (w * w) as usize;
        let base = (usize::from(level) - 1) * square;
        for i in 0..square {
            let idx = base + i;
            if self.slot_col[idx].is_some_and(|c| {
                !(min[0]..min[0] + w).contains(&c[0]) || !(min[1]..min[1] + w).contains(&c[1])
            }) {
                self.slot_col[idx] = None;
                self.slot_sheets_dirty[idx] = false;
            }
        }
    }

    /// Marks `col` of `level` as having modified sheets when that column owns its wrapped slot.
    pub(super) fn note_sheets_changed(&mut self, level: u8, col: [i32; 2]) {
        if self.edge <= 0 {
            return;
        }
        let idx = self.slot(level, col);
        if self.slot_col[idx] == Some(col) {
            self.slot_sheets_dirty[idx] = true;
        }
    }

    /// Flushes `col` of `level`, calling `write_tile` only when the merged top texels (and, on
    /// liquid worlds when `track_mats` is set, top materials) differ from what the GPU already
    /// holds at `col`'s wrapped slot.
    pub(super) fn flush_column<'a>(
        &mut self,
        level: u8,
        col: [i32; 2],
        mark_changed: bool,
        track_mats: bool,
        sheets: impl DoubleEndedIterator<Item = &'a ClipSheet>,
        mut write_tile: impl FnMut(&[i32; SHEET_CELLS], Option<&[u16; SHEET_CELLS]>),
    ) -> LevelColumnFlush {
        let idx = self.slot(level, col);
        let same_col = self.slot_col[idx] == Some(col);
        let written_before = self.slot_version[idx] != 0;
        if same_col && written_before && !self.slot_sheets_dirty[idx] {
            return LevelColumnFlush {
                wrote_tile: false,
                notify_sun: mark_changed,
                version: self.slot_version[idx],
                high: self.slot_high[idx],
            };
        }
        let mut tile = [COLUMN_NONE; SHEET_CELLS];
        let mut mat_tile = [0u16; SHEET_CELLS];
        let (version, high) =
            merge_level_tile(sheets, &mut tile, track_mats.then_some(&mut mat_tile));
        self.slot_col[idx] = Some(col);
        self.slot_sheets_dirty[idx] = false;
        let wrote_tile = self.slot_version[idx] != version;
        if wrote_tile {
            write_tile(&tile, track_mats.then_some(&mat_tile));
            self.slot_version[idx] = version;
        }
        self.slot_high[idx] = high;
        LevelColumnFlush {
            wrote_tile,
            notify_sun: !same_col || wrote_tile || mark_changed,
            version,
            high,
        }
    }
}

/// Writes a level's tile: column `col`'s texels, the largest over its clip chunks' sheets, at
/// its wrapped place in layer `layer` of [`level_texture`] of edge `edge`, with its mips.
pub(super) fn write_level_tile(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    edge: i32,
    layer: u32,
    col: [i32; 2],
    texels: &[i32; SHEET_CELLS],
) {
    let origin = col.map(|c| (c.rem_euclid(edge) * COLUMN_CELLS) as u32);
    write_tile(queue, texture, origin, layer, texels);
}

/// A tile's version ([`ColumnSheets::version`]): a hash of its texels, never 0 (unknown).
pub(super) fn texels_version(texels: &[i32; SHEET_CELLS]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    texels.hash(&mut h);
    h.finish().max(1)
}

/// The bytes of an `r32sint` texture of `w` x `h` texels and its [`COLUMN_MIPS`] mips.
pub(super) fn mip_bytes(w: u32, h: u32) -> u64 {
    (0..COLUMN_MIPS)
        .map(|m| u64::from((w >> m).max(1)) * u64::from((h >> m).max(1)) * 4)
        .sum()
}

/// Total texels across mips `1..COLUMN_MIPS` of a 32 x 32 column tile: 256 + 64 + 16 + 4 + 1.
pub(super) const TILE_MIP_TEXELS: usize = 341;

/// Slice bounds into `[i32; TILE_MIP_TEXELS]` for mips `1..COLUMN_MIPS`: mip `m` (1-based)
/// occupies `TILE_MIP_OFFSETS[m - 1]..TILE_MIP_OFFSETS[m]`.
pub(super) const TILE_MIP_OFFSETS: [usize; COLUMN_MIPS as usize] = [0, 256, 320, 336, 340, 341];

/// A tile's mips of maxima packed on the stack with zero heap allocations: mip `m` (1 to
/// [`COLUMN_MIPS`] - 1) of `32 >> m` texels an edge lies at
/// `TILE_MIP_OFFSETS[m - 1]..TILE_MIP_OFFSETS[m]`, each texel the largest of its four texels of
/// mip `m - 1`, x fastest.
pub(super) fn tile_mips(texels: &[i32; SHEET_CELLS]) -> [i32; TILE_MIP_TEXELS] {
    let mut out = [COLUMN_NONE; TILE_MIP_TEXELS];
    {
        let e = COLUMN_CELLS as usize;
        let h = e / 2;
        for y in 0..h {
            for x in 0..h {
                let (ax, ay) = (2 * x, 2 * y);
                out[x + h * y] = texels[ax + e * ay]
                    .max(texels[ax + 1 + e * ay])
                    .max(texels[ax + e * (ay + 1)])
                    .max(texels[ax + 1 + e * (ay + 1)]);
            }
        }
    }
    for m in 2..COLUMN_MIPS as usize {
        let e = (COLUMN_CELLS as usize) >> (m - 1);
        let h = e / 2;
        let prev_off = TILE_MIP_OFFSETS[m - 2];
        let next_off = TILE_MIP_OFFSETS[m - 1];
        for y in 0..h {
            for x in 0..h {
                let (ax, ay) = (2 * x, 2 * y);
                out[next_off + x + h * y] = out[prev_off + ax + e * ay]
                    .max(out[prev_off + ax + 1 + e * ay])
                    .max(out[prev_off + ax + e * (ay + 1)])
                    .max(out[prev_off + ax + 1 + e * (ay + 1)]);
            }
        }
    }
    out
}

/// Writes a tile's texels at texel `origin` of mip 0 of `texture`'s layer `layer`, and its
/// mips ([`tile_mips`]) at the origin shifted to each.
fn write_tile(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    origin: [u32; 2],
    layer: u32,
    texels: &[i32; SHEET_CELLS],
) {
    let per = COLUMN_CELLS as u32;
    write_texels(queue, texture, origin, layer, 0, [per, per], texels);
    let mips = tile_mips(texels);
    for m in 1..COLUMN_MIPS {
        let idx = m as usize - 1;
        let mip = &mips[TILE_MIP_OFFSETS[idx]..TILE_MIP_OFFSETS[idx + 1]];
        let o = origin.map(|v| v >> m);
        write_texels(queue, texture, o, layer, m, [per >> m, per >> m], mip);
    }
}

/// Writes `texels` (`size` texels, x fastest) at texel `origin` of mip `mip` of `texture`'s
/// layer `layer`.
fn write_texels(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    origin: [u32; 2],
    layer: u32,
    mip: u32,
    size: [u32; 2],
    texels: &[i32],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d {
                x: origin[0],
                y: origin[1],
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size[0] * 4),
            rows_per_image: Some(size[1]),
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
}

impl super::GpuWorld {
    /// The version of chunk column `(cx, cy)`'s tops in the column map: a hash of its texels
    /// as last written, 0 (unknown) while a change waits for the next sync's write.
    pub(crate) fn column_version(&self, cx: i32, cy: i32) -> u64 {
        self.columns.version([cx, cy])
    }

    /// Sets `coord`'s column sheet from what its upload wrote: `chunk`'s bricks for a full
    /// chunk, else the level-1 mips of `src`.
    /// `sheet`, when given, is the full chunk's sheet made with its slot image
    /// ([`full_sheet`]), taken in place of reading `chunk`'s bricks.
    pub(super) fn note_columns(
        &mut self,
        coord: ChunkCoord,
        src: &super::window::Src,
        chunk: Option<&svet_world::layout::Chunk>,
        sheet: Option<Option<Sheet>>,
    ) {
        if let (Some(sheet), Some(_ch)) = (sheet, chunk) {
            #[cfg(debug_assertions)]
            assert_eq!(
                sheet,
                full_sheet(_ch.bricks(), &self.mats),
                "{coord:?}: the image's column sheet"
            );
            self.columns.put_sheet(coord, sheet);
            return;
        }
        match (src, chunk) {
            (_, Some(ch)) => {
                let bricks = ch.bricks();
                self.columns
                    .set_sheet(coord, false, |i| &bricks[i], &self.mats);
            }
            (super::window::Src::Lod(mips), None) => {
                let l1 = mips.level(1);
                self.columns.set_sheet(coord, true, |i| &l1[i], &self.mats);
            }
            (super::window::Src::Full(_), None) => {}
        }
    }
}

#[cfg(test)]
/// Cell `i` of column `col`'s top over the chunks `z_range`: the highest chunk's sheet that
/// holds an opaque voxel in the cell, else [`COLUMN_NONE`].
fn top_of(
    sheets: &HashMap<ChunkCoord, Sheet>,
    col: [i32; 2],
    i: usize,
    z_range: std::ops::Range<i32>,
) -> i32 {
    z_range
        .rev()
        .find_map(|z| {
            let t = sheets.get(&ChunkCoord([col[0], col[1], z]))?[i];
            (t != SHEET_NONE).then(|| z * 64 + i32::from(t))
        })
        .unwrap_or(COLUMN_NONE)
}

/// Column `col`'s tile over the chunks `z_range`, every cell's [`top_of`] (x fastest): one
/// sheet lookup per chunk of the column, top down, stopping once every cell is topped. A
/// lookup per cell and chunk instead costs the window's first flush `(W_x W_y) 1024 W_z`
/// hash lookups (about 190 million at the streamed defaults).
fn tile_of(
    sheets: &HashMap<ChunkCoord, Sheet>,
    col: [i32; 2],
    z_range: std::ops::Range<i32>,
    texels: &mut [i32; SHEET_CELLS],
) {
    tile_by(|c| sheets.get(&c), col, z_range, texels);
}

/// [`tile_of`] over a sheet lookup `get`, called once per chunk of the column it reads.
fn tile_by<'a>(
    mut get: impl FnMut(ChunkCoord) -> Option<&'a Sheet>,
    col: [i32; 2],
    z_range: std::ops::Range<i32>,
    texels: &mut [i32; SHEET_CELLS],
) {
    texels.fill(COLUMN_NONE);
    let mut open = SHEET_CELLS;
    for z in z_range.rev() {
        if open == 0 {
            break;
        }
        let Some(s) = get(ChunkCoord([col[0], col[1], z])) else {
            continue;
        };
        for (t, &h) in texels.iter_mut().zip(s.iter()) {
            if *t == COLUMN_NONE && h != SHEET_NONE {
                *t = z * 64 + i32::from(h);
                open -= 1;
            }
        }
    }
}

/// Whether chunk column `(cx, cy)` over the window's chunks `z` is final: no chunk of it is
/// `pending` upload, and each one `wanted` names is `mirrored`.
pub(crate) fn column_is_final(
    cx: i32,
    cy: i32,
    z: std::ops::Range<i32>,
    pending: impl Fn(ChunkCoord) -> bool,
    mirrored: impl Fn(ChunkCoord) -> bool,
    wanted: Option<&dyn Fn(ChunkCoord) -> bool>,
) -> bool {
    column_unfinal_at(cx, cy, z, pending, mirrored, wanted).is_none()
}

/// [`column_is_final`]'s reading form: the lowest chunk of the column that holds it from final
/// (pending upload, or wanted and not mirrored), `None` when the column is final.
pub(crate) fn column_unfinal_at(
    cx: i32,
    cy: i32,
    z: std::ops::Range<i32>,
    pending: impl Fn(ChunkCoord) -> bool,
    mirrored: impl Fn(ChunkCoord) -> bool,
    wanted: Option<&dyn Fn(ChunkCoord) -> bool>,
) -> Option<ChunkCoord> {
    z.into_iter()
        .map(|z| ChunkCoord([cx, cy, z]))
        .find(|&c| pending(c) || wanted.is_some_and(|w| w(c) && !mirrored(c)))
}

/// A chunk's sheet from `e`^3 bricks of `cell`-voxel cells (`e` 8 and `cell` 1 for a full
/// chunk, 4 and 2 for level 1's mips), each brick's opaque layers from `layers`; `None` when
/// no voxel is opaque. A cell of `cell` voxels counts as solid up to its top voxel.
/// A full chunk's sheet from its 512 bricks under the opaque and translucent flags, as
/// [`ColumnMap::set_sheet`] makes it at the upload; `None` when no voxel is opaque.
pub(super) fn full_sheet(bricks: &[Brick], flags: &super::slot::MaterialFlags) -> Option<Sheet> {
    sheet_of(8, 1, |i| &bricks[i], flags)
}

/// Like [`full_sheet`], also recording the `MaterialId` of the highest opaque cell per map
/// cell (used on liquid worlds for far-field lakebed and cliff-reflection material lookups).
fn full_sheet_with_mat(
    bricks: &[Brick],
    flags: &super::slot::MaterialFlags,
) -> Option<(Sheet, Box<[u16; SHEET_CELLS]>)> {
    let mut out: Option<(Sheet, Box<[u16; SHEET_CELLS]>)> = None;
    for by in 0..8usize {
        for bx in 0..8usize {
            let mut covered = 0u64;
            for bz in (0..8usize).rev() {
                if covered == u64::MAX {
                    break;
                }
                let b = &bricks[bx + 8 * (by + 8 * bz)];
                if let Brick::Uniform(m) = b {
                    if !flags.opaque[usize::from(*m)] {
                        continue;
                    }
                    let (sheet, mats) = out.get_or_insert_with(|| {
                        (
                            Box::new([SHEET_NONE; SHEET_CELLS]),
                            Box::new([0u16; SHEET_CELLS]),
                        )
                    });
                    let t = (bz * 8 + 7) as u8;
                    for dy in 0..4usize {
                        let row = (by * 4 + dy) * COLUMN_CELLS as usize + bx * 4;
                        for dx in 0..4usize {
                            let k = row + dx;
                            if sheet[k] == SHEET_NONE || sheet[k] < t {
                                sheet[k] = t;
                                mats[k] = *m;
                            }
                        }
                    }
                    break;
                }
                let l = opaque_layers(b, &flags.opaque, |p| flags.glass_of(p));
                for z in (0..8usize).rev() {
                    let mut new = l[z] & !covered;
                    if new == 0 {
                        continue;
                    }
                    covered |= new;
                    let (sheet, mats) = out.get_or_insert_with(|| {
                        (
                            Box::new([SHEET_NONE; SHEET_CELLS]),
                            Box::new([0u16; SHEET_CELLS]),
                        )
                    });
                    let t = (bz * 8 + z) as u8;
                    while new != 0 {
                        let bit = new.trailing_zeros() as usize;
                        new &= new - 1;
                        let (x, y) = (bx * 8 + bit % 8, by * 8 + bit / 8);
                        let (mx, my) = (x as i32 / COLUMN_CELL, y as i32 / COLUMN_CELL);
                        let k = (mx + COLUMN_CELLS * my) as usize;
                        if sheet[k] == SHEET_NONE || sheet[k] < t {
                            sheet[k] = t;
                            mats[k] = b.get(bit + 64 * z);
                        }
                    }
                }
            }
        }
    }
    out
}

fn sheet_of<'a>(
    e: usize,
    cell: i32,
    bricks: impl Fn(usize) -> &'a Brick,
    flags: &super::slot::MaterialFlags,
) -> Option<Sheet> {
    let mut sheet: Option<Sheet> = None;
    let span = (8 * cell / COLUMN_CELL) as usize;
    for by in 0..e {
        for bx in 0..e {
            // The brick column's cells already topped, bit x + 8 y.
            let mut covered = 0u64;
            for bz in (0..e).rev() {
                if covered == u64::MAX {
                    break;
                }
                let b = bricks(bx + e * (by + e * bz));
                if let Brick::Uniform(m) = b {
                    if !flags.opaque[usize::from(*m)] {
                        continue;
                    }
                    let s = sheet.get_or_insert_with(|| Box::new([SHEET_NONE; SHEET_CELLS]));
                    let t = (((bz * 8 + 7) as i32 + 1) * cell - 1) as u8;
                    for dy in 0..span {
                        let row = (by * span + dy) * COLUMN_CELLS as usize + bx * span;
                        for dx in 0..span {
                            let k = row + dx;
                            if s[k] == SHEET_NONE || s[k] < t {
                                s[k] = t;
                            }
                        }
                    }
                    break;
                }
                let l = opaque_layers(b, &flags.opaque, |p| flags.glass_of(p));
                for z in (0..8).rev() {
                    let mut new = l[z] & !covered;
                    if new == 0 {
                        continue;
                    }
                    covered |= new;
                    let s = sheet.get_or_insert_with(|| Box::new([SHEET_NONE; SHEET_CELLS]));
                    let top = (((bz * 8 + z) as i32 + 1) * cell - 1) as u8;
                    while new != 0 {
                        let bit = new.trailing_zeros() as usize;
                        new &= new - 1;
                        let (x, y) = (bx * 8 + bit % 8, by * 8 + bit / 8);
                        // Brick cell x spans voxels x cell..(x + 1) cell, inside one map cell.
                        let (mx, my) =
                            (x as i32 * cell / COLUMN_CELL, y as i32 * cell / COLUMN_CELL);
                        let k = (mx + COLUMN_CELLS * my) as usize;
                        if s[k] == SHEET_NONE || s[k] < top {
                            s[k] = top;
                        }
                    }
                }
            }
        }
    }
    sheet
}

/// A brick's opaque layers: a uniform brick's whole or nothing by `opaque`, a full brick's
/// packed mask less its translucent voxels (`glass`).
pub(super) fn opaque_layers(
    b: &Brick,
    opaque: &[bool],
    glass: impl Fn(&svet_world::packed::Packed) -> [u64; 8],
) -> [u64; 8] {
    match b {
        Brick::Uniform(m) => {
            if opaque[usize::from(*m)] {
                [u64::MAX; 8]
            } else {
                [0; 8]
            }
        }
        Brick::Full(p) => {
            let g = glass(p);
            let m = p.mask();
            [0, 1, 2, 3, 4, 5, 6, 7].map(|z| m[z] & !g[z])
        }
    }
}

#[cfg(test)]
#[path = "columns_tests.rs"]
mod tests;
