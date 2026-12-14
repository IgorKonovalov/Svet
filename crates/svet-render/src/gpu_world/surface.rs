//! The surface cells (ADR-0114, Plan 0137 Phase 2): a sparse store of the mean normal of each
//! 2 x 2 x 2 cell of a brick, with the mean's length kept.
//!
//! A *tile* is one brick's 64 cells: 4 x 4 texels of an `rgba16uint` array texture, the texel
//! at `(cy, cz)` holding cells `cx` 0 to 3 in its four channels, 2 B a cell (`r16uint` is no
//! storage format without a feature, so four cells share a texel). Layers are
//! [`LAYER_TILES`] tiles, [`TILES_ROW`] a row. A cell's 16 bits:
//!
//! ```text
//! bits 0..6, 6..12   the mean normal's octahedral code, two's complement values in -31..=31
//!                    over 31
//! bits 12..16        round(15 * the mean's length), at least 1 with a surface voxel; a cell
//!                    with none is 0, no tap
//! ```
//!
//! A surface voxel is an opaque voxel with a face neighbour that is not opaque; a cell's mean
//! is over its surface voxels' normals (`walk.wgsl` `gradient27_normal`, written by
//! `surface_bake.wgsl`).
//!
//! **Which bricks hold a tile** is decided here, on the CPU, from the bricks the mirror wrote
//! (the feed's changed bricks) and the world, with no readback: a brick of a full chunk inside
//! the store's radius of the focus chunk that takes a mirror slot and whose opaque mask is
//! mixed (two parts of a brick's lattice always touch, so it holds a surface voxel), or is
//! full with a face neighbour whose facing layer is not. A neighbour in a chunk
//! the store does not track (absent, LOD-only, or past the radius) counts as not opaque, so
//! the rule allots a superset at the tracked region's rim. Uniform bricks, mip bricks and
//! buried bricks hold none.
//!
//! **Which tiles are stale.** A written brick is stale itself, and so is each of its 26
//! neighbours whose 3 x 3 x 3 gradients read a voxel of it that changed: the store keeps each
//! tracked brick's six face layers, so the faces, edges and corners that changed are known
//! exactly. A chunk that arrives stales by its faces against air (an absent chunk is air to
//! the walk); a LOD-only chunk that arrives, changes or leaves stales every tile beside it.
//!
//! **The index** is word [`SURFACE_INDEX_WORD`] of the brick's slot (a header word the mirror
//! holds at 0): the tile's number plus one, set by the bake's index pass in the frame the tile
//! is written, 0 after the brick's upload and cleared when a tile leaves a brick that keeps
//! its slot. A tile freed that way is handed out again only after its clear is taken.

use super::*;
use svet_world::CHUNK_EDGE;

/// Tiles in a row of a layer.
pub const TILES_ROW: u32 = 512;
/// Tiles a layer holds: 2048 x 2048 texels, 32 MiB.
pub const LAYER_TILES: u32 = TILES_ROW * TILES_ROW;
/// Texels on a tile's edge.
pub(crate) const TILE_TEXELS: u32 = 4;
/// Bytes a tile takes: 64 cells of 2 B.
pub const TILE_BYTES: u64 = 128;
/// The slot word that holds a brick's tile number plus one (the header's word 10).
pub(crate) const SURFACE_INDEX_WORD: u32 = UNIT_WORDS as u32 + 10;
/// Whole chunks the store reads from the world in one sync, nearest the focus first.
const SCAN_CHUNKS: usize = 128;

const NO_TILE: u32 = u32::MAX;
const ONES: [u64; 6] = [u64::MAX; 6];

/// One tracked brick that holds an opaque voxel and a mirror slot.
#[derive(Clone, Copy, Debug)]
struct BrickCells {
    slot: u16,
    /// The brick's tile, or [`NO_TILE`].
    tile: u32,
    /// The brick wants a tile (the rule above); without one the store was full.
    wants: bool,
    /// The index word names `tile`.
    written: bool,
    /// The opaque mask is full: the brick's surface voxels, if any, are on its faces.
    full: bool,
    /// The opaque mask's face layers: -x, +x (bit `y + 8 z`), -y, +y (bit `x + 8 z`), -z, +z
    /// (bit `x + 8 y`).
    faces: [u64; 6],
}

/// One tracked chunk.
#[derive(Default)]
struct ChunkCells {
    /// Bricks that are opaque throughout and take no slot (uniform solid), a bit a slot.
    solid: [u64; 8],
    /// The slotted bricks holding an opaque voxel, ascending by slot.
    bricks: Vec<BrickCells>,
}

impl ChunkCells {
    fn at(&self, slot: usize) -> Option<usize> {
        self.bricks
            .binary_search_by_key(&(slot as u16), |b| b.slot)
            .ok()
    }

    /// The face layers of brick `slot`: a slotted brick's, all set for a uniform solid one,
    /// else clear.
    fn faces(&self, slot: usize) -> [u64; 6] {
        match self.at(slot) {
            Some(i) => self.bricks[i].faces,
            None if self.solid[slot / 64] >> (slot % 64) & 1 != 0 => ONES,
            None => [0; 6],
        }
    }
}

/// What a sync asks the store to read of a chunk.
#[derive(Clone, Copy)]
struct Pending {
    mask: [u64; 8],
    /// The mirror wrote the bricks (their index words are 0); false for a chunk the radius
    /// reached, whose bricks the mirror already held.
    written: bool,
}

/// The store's counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceStats {
    /// Tiles the store can hold.
    pub capacity: u32,
    /// Tiles bricks hold.
    pub tiles: u32,
    /// Tiles handed out at the most.
    pub high_water: u32,
    /// Bricks that want a tile and hold none: the store was full.
    pub without: u32,
    /// Tiles waiting for a bake.
    pub stale: u32,
    /// Chunks the store tracks.
    pub chunks: u32,
    /// Chunks waiting to be read.
    pub pending: u32,
    /// Tiles baked since creation.
    pub baked: u64,
    /// Bytes of the texture, reserved at creation.
    pub reserved_bytes: u64,
    /// Bytes of the store's CPU state.
    pub cpu_bytes: u64,
}

/// A frame's work for the bake: tiles to write and index words to set.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SurfaceBatch {
    /// Per tile: the brick's first voxel, then the tile.
    pub(crate) bakes: Vec<[i32; 4]>,
    /// Per index word: the slot's first unit and the word's value (a tile plus one, or 0).
    pub(crate) index: Vec<[u32; 2]>,
}

/// The six face layers of an opaque mask (layer `z` is word `z`, bit `x + 8 y`).
pub(crate) fn faces_of(m: &[u64; 8]) -> [u64; 6] {
    let mut f = [0u64; 6];
    for (z, &w) in m.iter().enumerate() {
        for y in 0..8 {
            let row = w >> (8 * y) & 0xFF;
            f[0] |= (row & 1) << (y + 8 * z);
            f[1] |= (row >> 7) << (y + 8 * z);
        }
        f[2] |= (w & 0xFF) << (8 * z);
        f[3] |= (w >> 56) << (8 * z);
    }
    f[4] = m[0];
    f[5] = m[7];
    f
}

/// Whether the voxels of a brick that the neighbour at `d` (each -1, 0 or 1, not all 0) reads
/// differ between face layers `a` and `b`: the face, edge or corner toward `d`.
fn region_differs(a: &[u64; 6], b: &[u64; 6], d: [i32; 3]) -> bool {
    const COL: u64 = 0x0101_0101_0101_0101;
    let k = (0..3).find(|&k| d[k] != 0).expect("a neighbour");
    let f = 2 * k + usize::from(d[k] > 0);
    let mut mask = u64::MAX;
    // The face's bit is `u + 8 v`, `u` and `v` the two other axes ascending.
    let others = [0, 1, 2].into_iter().filter(|&a| a != k);
    for (i, a) in others.enumerate() {
        if d[a] != 0 {
            let c = if d[a] > 0 { 7 } else { 0 };
            mask &= if i == 0 { COL << c } else { 0xFF << (8 * c) };
        }
    }
    (a[f] ^ b[f]) & mask != 0
}

/// The store's CPU state: which brick holds which tile, the free tiles and the stale set.
pub(crate) struct SurfaceCells {
    capacity: u32,
    /// Chunks within `radius` (chunk distance) of the focus are tracked, released past
    /// `radius + 1`; `None` tracks every full chunk.
    radius: Option<i64>,
    focus: Option<ChunkCoord>,
    next: u32,
    free: Vec<u32>,
    /// Tiles freed from bricks whose index word still names them, free after the next take.
    quarantine: Vec<u32>,
    /// Index words to clear: the brick's chunk and slot.
    clears: Vec<(ChunkCoord, u16)>,
    chunks: HashMap<ChunkCoord, ChunkCells>,
    pending: BTreeMap<ChunkCoord, Pending>,
    stale: BTreeSet<(ChunkCoord, u16)>,
    tiles: u32,
    without: u32,
    baked: u64,
}

impl SurfaceCells {
    /// A store of `capacity` tiles tracking chunks within `radius` chunks of the focus
    /// (`None`: every full chunk). A capacity of 0 is no store: nothing is tracked.
    pub(crate) fn new(capacity: u32, radius: Option<u32>) -> Self {
        Self {
            capacity,
            radius: radius.map(i64::from),
            focus: None,
            next: 0,
            free: Vec::new(),
            quarantine: Vec::new(),
            clears: Vec::new(),
            chunks: HashMap::new(),
            pending: BTreeMap::new(),
            stale: BTreeSet::new(),
            tiles: 0,
            without: 0,
            baked: 0,
        }
    }

    fn within(&self, c: ChunkCoord, slack: i64) -> bool {
        match (self.radius, self.focus) {
            (Some(r), Some(f)) => c.distance2(f) <= (r + slack) * (r + slack),
            _ => true,
        }
    }

    /// The mirror wrote `mask`'s bricks of full chunk `c` (every brick of a new record).
    pub(crate) fn note_written(&mut self, c: ChunkCoord, mask: [u64; 8]) {
        if self.capacity == 0 {
            return;
        }
        let p = self.pending.entry(c).or_insert(Pending {
            mask: [0; 8],
            written: true,
        });
        p.written = true;
        for (a, b) in p.mask.iter_mut().zip(mask) {
            *a |= b;
        }
    }

    /// The mirror wrote, rewrote or dropped the LOD record of `c`: every tile beside the chunk
    /// is stale (the walk reads its mips).
    pub(crate) fn note_lod(&mut self, c: ChunkCoord) {
        if self.capacity == 0 {
            return;
        }
        let e = CHUNK_EDGE_BRICKS;
        for d in neighbors() {
            let n = ChunkCoord([0, 1, 2].map(|k| c.0[k] + d[k]));
            let Some(cells) = self.chunks.get(&n) else {
                continue;
            };
            // The bricks of `n` on its side toward `c`.
            let toward =
                |b: [i32; 3]| (0..3).all(|k| d[k] == 0 || b[k] == if d[k] > 0 { 0 } else { e - 1 });
            for b in &cells.bricks {
                if b.tile != NO_TILE && toward(brick_of_slot(usize::from(b.slot))) {
                    self.stale.insert((n, b.slot));
                }
            }
        }
    }

    /// The mirror dropped full chunk `c`'s record: its tiles are free at once (its slots are
    /// gone) and the tiles beside its opaque faces are stale.
    pub(crate) fn note_dropped(&mut self, c: ChunkCoord) {
        if self.capacity == 0 {
            return;
        }
        self.pending.remove(&c);
        let Some(cells) = self.chunks.get(&c) else {
            return;
        };
        let faces: Vec<(usize, [u64; 6])> = (0..CHUNK_BRICKS)
            .map(|slot| (slot, cells.faces(slot)))
            .filter(|(_, f)| *f != [0; 6])
            .collect();
        let mut around = Vec::new();
        for (slot, f) in faces {
            self.stale_around(c, slot, &f, &[0; 6], &mut around);
        }
        self.forget(c, false);
        for (n, s) in around {
            self.redecide(n, usize::from(s));
        }
    }

    /// Stops tracking `c`: its tiles go to the free list, or with `keeps_slots` (the chunk
    /// stays mirrored) to the quarantine behind a clear of each written index word.
    fn forget(&mut self, c: ChunkCoord, keeps_slots: bool) {
        self.pending.remove(&c);
        let Some(cells) = self.chunks.remove(&c) else {
            return;
        };
        for b in cells.bricks {
            self.stale.remove(&(c, b.slot));
            self.without -= u32::from(b.wants && b.tile == NO_TILE);
            if b.tile != NO_TILE {
                self.tiles -= 1;
                if keeps_slots {
                    self.quarantine.push(b.tile);
                    self.clears.push((c, b.slot));
                } else {
                    self.free.push(b.tile);
                }
            }
        }
    }

    /// The focus chunk is `focus`: tracked chunks past the radius plus one are released, and
    /// each chunk of `full` (the mirror's full chunks) inside the radius that is not tracked
    /// waits to be read. Does nothing while the focus stands.
    pub(crate) fn refocus(&mut self, focus: ChunkCoord, full: impl Iterator<Item = ChunkCoord>) {
        if self.capacity == 0 || self.focus == Some(focus) {
            return;
        }
        self.focus = Some(focus);
        if self.radius.is_none() {
            return;
        }
        let mut out: Vec<ChunkCoord> = self
            .chunks
            .keys()
            .copied()
            .filter(|&c| !self.within(c, 1))
            .collect();
        out.sort_unstable();
        for c in out {
            self.forget(c, true);
        }
        for c in full {
            if self.within(c, 0) && !self.chunks.contains_key(&c) {
                self.pending.entry(c).or_insert(Pending {
                    mask: feed::WHOLE,
                    written: false,
                });
            }
        }
    }

    fn alloc(&mut self) -> Option<u32> {
        self.free.pop().or_else(|| {
            (self.next < self.capacity).then(|| {
                self.next += 1;
                self.next - 1
            })
        })
    }

    /// Marks stale each tile-holding neighbour of brick `slot` of `c` whose gradients read a
    /// voxel that differs between `old` and `new`; `around` takes the six face neighbours
    /// whose facing layer changed.
    fn stale_around(
        &mut self,
        c: ChunkCoord,
        slot: usize,
        old: &[u64; 6],
        new: &[u64; 6],
        around: &mut Vec<(ChunkCoord, u16)>,
    ) {
        let b = brick_of_slot(slot);
        let e = CHUNK_EDGE_BRICKS;
        for d in neighbors() {
            if !region_differs(old, new, d) {
                continue;
            }
            let nb = [0, 1, 2].map(|k| b[k] + d[k]);
            let nc = ChunkCoord([0, 1, 2].map(|k| c.0[k] + nb[k].div_euclid(e)));
            let ns = brick_slot(nb.map(|v| v.rem_euclid(e)));
            let Some(cells) = self.chunks.get(&nc) else {
                continue;
            };
            if let Some(i) = cells.at(ns) {
                if cells.bricks[i].tile != NO_TILE {
                    self.stale.insert((nc, ns as u16));
                }
                if d.iter().filter(|&&v| v != 0).count() == 1 {
                    around.push((nc, ns as u16));
                }
            }
        }
    }

    /// Whether a face neighbour of brick `slot` of `c` shows it a layer that is not opaque
    /// throughout (an untracked chunk's is not).
    fn exposed(&self, c: ChunkCoord, slot: usize) -> bool {
        let b = brick_of_slot(slot);
        let e = CHUNK_EDGE_BRICKS;
        (0..6).any(|f| {
            let mut nb = b;
            nb[f / 2] += if f % 2 == 1 { 1 } else { -1 };
            let nc = ChunkCoord([0, 1, 2].map(|k| c.0[k] + nb[k].div_euclid(e)));
            let ns = brick_slot(nb.map(|v| v.rem_euclid(e)));
            self.chunks
                .get(&nc)
                .is_none_or(|cells| cells.faces(ns)[f ^ 1] != u64::MAX)
        })
    }

    /// Decides tracked brick `slot` of `c` again: a tile it wants and lacks is allotted and
    /// stale, one it holds and does not want leaves behind a clear.
    fn redecide(&mut self, c: ChunkCoord, slot: usize) {
        let Some(i) = self.chunks.get(&c).and_then(|cells| cells.at(slot)) else {
            return;
        };
        let b = self.chunks[&c].bricks[i];
        let wants = !b.full || self.exposed(c, slot);
        let mut tile = b.tile;
        let mut written = b.written;
        if wants && tile == NO_TILE {
            if let Some(t) = self.alloc() {
                tile = t;
                written = false;
                self.tiles += 1;
                self.stale.insert((c, b.slot));
            }
        } else if !wants && tile != NO_TILE {
            self.tiles -= 1;
            self.stale.remove(&(c, b.slot));
            self.quarantine.push(tile);
            self.clears.push((c, b.slot));
            tile = NO_TILE;
            written = false;
        }
        self.without -= u32::from(b.wants && b.tile == NO_TILE);
        self.without += u32::from(wants && tile == NO_TILE);
        let cells = self.chunks.get_mut(&c).expect("found above");
        cells.bricks[i] = BrickCells {
            tile,
            wants,
            written,
            ..b
        };
    }

    /// Reads brick `slot` of tracked chunk `c`: `mask` its opaque mask when it takes a slot,
    /// `solid` whether a slotless brick is opaque throughout. Its face layers replace the ones
    /// held (`fresh`: the chunk held none, read as air). When the mirror `wrote` the brick its
    /// tile is stale and so are the tiles beside what changed; `around` takes the bricks to
    /// decide again.
    fn read_brick(
        &mut self,
        (c, slot): (ChunkCoord, usize),
        mask: Option<[u64; 8]>,
        solid: bool,
        (wrote, fresh): (bool, bool),
        around: &mut Vec<(ChunkCoord, u16)>,
    ) {
        let cells = self.chunks.get_mut(&c).expect("tracked");
        let old = if fresh { [0; 6] } else { cells.faces(slot) };
        let faces = match mask {
            Some(m) => faces_of(&m),
            None if solid => ONES,
            None => [0; 6],
        };
        let held = cells.at(slot);
        let bit = 1u64 << (slot % 64);
        cells.solid[slot / 64] &= !bit;
        if mask.is_none() && solid {
            cells.solid[slot / 64] |= bit;
        }
        // A slotted brick with no opaque voxel holds no cells and no entry.
        let keeps = mask.is_some_and(|m| m != [0; 8]);
        match (held, keeps) {
            (Some(i), true) => {
                let b = &mut cells.bricks[i];
                b.faces = faces;
                b.full = mask == Some([u64::MAX; 8]);
                b.written &= !wrote;
                if b.tile != NO_TILE && wrote {
                    self.stale.insert((c, slot as u16));
                }
            }
            (Some(i), false) => {
                // The brick's slot is gone or was rewritten: its index word is 0.
                let b = cells.bricks.remove(i);
                self.stale.remove(&(c, b.slot));
                self.without -= u32::from(b.wants && b.tile == NO_TILE);
                if b.tile != NO_TILE {
                    self.tiles -= 1;
                    self.free.push(b.tile);
                }
            }
            (None, true) => {
                let at = cells.bricks.partition_point(|b| usize::from(b.slot) < slot);
                cells.bricks.insert(
                    at,
                    BrickCells {
                        slot: slot as u16,
                        tile: NO_TILE,
                        wants: false,
                        written: false,
                        full: mask == Some([u64::MAX; 8]),
                        faces,
                    },
                );
            }
            (None, false) => {}
        }
        if keeps {
            around.push((c, slot as u16));
        }
        if wrote {
            self.stale_around(c, slot, &old, &faces, around);
            return;
        }
        // The mirror held these voxels already, so nothing beside goes stale; a full brick
        // across the chunk's face that this chunk now shows an opaque layer is decided again.
        let b = brick_of_slot(slot);
        let e = CHUNK_EDGE_BRICKS;
        for f in (0..6).filter(|&f| faces[f] == u64::MAX) {
            let mut nb = b;
            nb[f / 2] += if f % 2 == 1 { 1 } else { -1 };
            if (0..e).contains(&nb[f / 2]) {
                continue;
            }
            let nc = ChunkCoord([0, 1, 2].map(|k| c.0[k] + nb[k].div_euclid(e)));
            around.push((nc, brick_slot(nb.map(|v| v.rem_euclid(e))) as u16));
        }
    }

    /// Reads what waits: every chunk with changed bricks, and at most [`SCAN_CHUNKS`] whole
    /// chunks, nearest the focus first. `full` says whether the mirror holds a chunk's full
    /// record; `mats` gives the opaque materials.
    pub(super) fn refresh(
        &mut self,
        world: &World,
        mats: &MaterialFlags,
        full: impl Fn(ChunkCoord) -> bool,
    ) {
        if self.pending.is_empty() {
            return;
        }
        let mut order: Vec<ChunkCoord> = self.pending.keys().copied().collect();
        if order.len() > SCAN_CHUNKS
            && let Some(f) = self.focus
        {
            order.sort_unstable_by_key(|c| (c.distance2(f), c.0));
        }
        let mut whole = 0;
        for c in order {
            let p = self.pending[&c];
            if p.mask == feed::WHOLE || !self.chunks.contains_key(&c) {
                if whole == SCAN_CHUNKS {
                    continue;
                }
                whole += 1;
            }
            self.pending.remove(&c);
            if full(c) {
                self.read_chunk(world, mats, c, p);
            }
        }
    }

    fn read_chunk(&mut self, world: &World, mats: &MaterialFlags, c: ChunkCoord, p: Pending) {
        let fresh = !self.chunks.contains_key(&c);
        if fresh && !self.within(c, 0) {
            return;
        }
        let Some(arc) = world.store().get(c) else {
            return;
        };
        let chunk = arc.read().unwrap_or_else(PoisonError::into_inner);
        let mask = if fresh { feed::WHOLE } else { p.mask };
        self.chunks.entry(c).or_default();
        let mut around = Vec::new();
        for slot in (0..CHUNK_BRICKS).filter(|s| mask[s / 64] >> (s % 64) & 1 != 0) {
            let (m, solid) = match chunk.brick(slot) {
                Brick::Uniform(m) => (None, mats.opaque[usize::from(*m)]),
                Brick::Full(pk) => {
                    let (all, glass) = (pk.mask(), mats.glass_of(pk));
                    (Some(std::array::from_fn(|z| all[z] & !glass[z])), false)
                }
            };
            if fresh && m.is_none() && !solid {
                continue;
            }
            self.read_brick((c, slot), m, solid, (p.written, fresh), &mut around);
        }
        drop(chunk);
        around.sort_unstable();
        around.dedup();
        for (n, s) in around {
            self.redecide(n, usize::from(s));
        }
    }

    /// The frame's batch: every index word to clear, then at most `max` stale tiles, each
    /// with its index word. `unit` gives the first unit of a brick's slot in the mirror (`None`:
    /// it holds none now). The tiles the clears freed are free from here on.
    pub(crate) fn take(
        &mut self,
        max: usize,
        unit: impl Fn(ChunkCoord, usize) -> Option<u32>,
    ) -> SurfaceBatch {
        let mut index = BTreeMap::new();
        for (c, slot) in self.clears.drain(..) {
            if let Some(u) = unit(c, usize::from(slot)) {
                index.insert(u, 0);
            }
        }
        // Highest first, so the tiles are handed out again in ascending order.
        self.quarantine.sort_unstable_by(|a, b| b.cmp(a));
        self.free.append(&mut self.quarantine);
        let mut bakes = Vec::new();
        while bakes.len() < max {
            let Some((c, slot)) = self.stale.pop_first() else {
                break;
            };
            let Some(u) = unit(c, usize::from(slot)) else {
                continue;
            };
            let Some(cells) = self.chunks.get_mut(&c) else {
                continue;
            };
            let Some(i) = cells.at(usize::from(slot)) else {
                continue;
            };
            let b = &mut cells.bricks[i];
            if b.tile == NO_TILE {
                continue;
            }
            b.written = true;
            let at = brick_of_slot(usize::from(slot));
            let v = [0, 1, 2].map(|k| c.0[k] * CHUNK_EDGE + at[k] * BRICK_EDGE);
            bakes.push([v[0], v[1], v[2], b.tile as i32]);
            index.insert(u, b.tile + 1);
        }
        self.baked += bakes.len() as u64;
        SurfaceBatch {
            bakes,
            index: index.into_iter().map(|(u, v)| [u, v]).collect(),
        }
    }

    /// The tile brick `slot` of `c` holds, once its index word names it.
    pub(crate) fn tile(&self, c: ChunkCoord, slot: usize) -> Option<u32> {
        let cells = self.chunks.get(&c)?;
        let b = &cells.bricks[cells.at(slot)?];
        (b.tile != NO_TILE && b.written).then_some(b.tile)
    }

    pub(crate) fn stats(&self) -> SurfaceStats {
        let cpu: usize = self
            .chunks
            .values()
            .map(|c| {
                std::mem::size_of::<(ChunkCoord, ChunkCells)>()
                    + c.bricks.capacity() * std::mem::size_of::<BrickCells>()
            })
            .sum();
        SurfaceStats {
            capacity: self.capacity,
            tiles: self.tiles,
            high_water: self.next,
            without: self.without,
            stale: self.stale.len() as u32,
            chunks: self.chunks.len() as u32,
            pending: self.pending.len() as u32,
            baked: self.baked,
            reserved_bytes: texture_size(self.capacity).map_or(0, |[w, h, l]| {
                8 * u64::from(w) * u64::from(h) * u64::from(l)
            }),
            cpu_bytes: cpu as u64,
        }
    }
}

/// The 26 neighbour offsets.
fn neighbors() -> impl Iterator<Item = [i32; 3]> {
    (0..27)
        .map(|i| [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1])
        .filter(|d| *d != [0; 3])
}

/// The texture of a store of `capacity` tiles: its width, height and layers in texels; `None`
/// for no store. One layer is as tall as its tiles need; more are whole layers.
pub(crate) fn texture_size(capacity: u32) -> Option<[u32; 3]> {
    if capacity == 0 {
        return None;
    }
    let layers = capacity.div_ceil(LAYER_TILES);
    let rows = if layers == 1 {
        capacity.div_ceil(TILES_ROW)
    } else {
        TILES_ROW
    };
    Some([TILES_ROW * TILE_TEXELS, rows * TILE_TEXELS, layers])
}

/// The store's texture (`rgba16uint`, an array), written by the bake and read by `textureLoad`.
pub(crate) fn texture(device: &wgpu::Device, capacity: u32) -> Option<wgpu::Texture> {
    let [width, height, layers] = texture_size(capacity)?;
    Some(device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface cells"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Uint,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }))
}

/// What the hit pass binds where the mirror holds no store: one texel of one layer, never read
/// (no brick's index word names a tile).
pub(crate) fn placeholder(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface cells: none"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// The texel of cell row `(cy, cz)` of tile `tile`: x, y and the layer. The texel's channel
/// `cx` is the cell.
pub fn tile_texel(tile: u32, cy: u32, cz: u32) -> [u32; 3] {
    let r = tile % LAYER_TILES;
    [
        (r % TILES_ROW) * TILE_TEXELS + cy,
        (r / TILES_ROW) * TILE_TEXELS + cz,
        tile / LAYER_TILES,
    ]
}

/// A cell's mean normal and its length in fifteenths; `None` for a cell with no surface voxel.
pub fn decode_cell(cell: u16) -> Option<([f32; 3], u8)> {
    let len = (cell >> 12) as u8;
    if len == 0 {
        return None;
    }
    // Six bits, two's complement.
    let s = |v: u16| f32::from(((v & 63) as i8) << 2 >> 2) / 31.0;
    let (x, y) = (s(cell), s(cell >> 6));
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let n = [x - t.copysign(x), y - t.copysign(y), z];
    let l = n.iter().map(|v| v * v).sum::<f32>().sqrt();
    Some((n.map(|v| v / l), len))
}

impl GpuWorld {
    /// The surface cells' texture; `None` with no store ([`GpuWorldConfig::surface_tiles`] 0).
    pub(crate) fn surface_store(&self) -> Option<&wgpu::Texture> {
        self.surface_store.as_ref()
    }

    /// The store, or its placeholder where there is none: the hit pass's binding.
    pub(crate) fn surface_bound(&self) -> &wgpu::Texture {
        &self.surface_bound
    }

    pub(crate) fn surface(&self) -> std::sync::MutexGuard<'_, SurfaceCells> {
        self.surface.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first unit of the slot of brick `slot` of full chunk `c`.
    pub(super) fn surface_unit(&self, c: ChunkCoord, slot: usize) -> Option<u32> {
        let m = self.recs.mirrored.get(&c).filter(|m| !m.lod)?;
        let e = self.recs.entries[m.record as usize * RECORD_WORDS + ENTRY_WORD + slot];
        (e & FULL_BIT != 0).then_some(e & UNIT_MASK)
    }

    /// The frame's batch of at most `max` tiles ([`SurfaceCells::take`]).
    pub(crate) fn surface_take(&self, max: usize) -> SurfaceBatch {
        self.surface()
            .take(max, |c, slot| self.surface_unit(c, slot))
    }

    /// The sync's step of the store: the focus, then the chunks that wait.
    pub(super) fn sync_surface(&mut self, world: &World) {
        let s = self
            .surface
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let recs = &self.recs;
        let full = || {
            recs.mirrored
                .iter()
                .filter(|(_, m)| !m.lod)
                .map(|(c, _)| *c)
        };
        s.refocus(self.window.focus, full());
        s.refresh(world, &self.mats, |c| {
            recs.mirrored.get(&c).is_some_and(|m| !m.lod)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_1_SQRT_2;
    use svet_world::layout::{ChangeCursor, ChunkState};
    use svet_world::{EditOp, Fixed3, FnSource, Material, Mode};

    const ROCK: MaterialId = 1;
    const DIRT: MaterialId = 2;

    fn table() -> MaterialTable {
        [Material::named("rock"), Material::named("dirt")]
            .into_iter()
            .collect()
    }

    fn hash(p: [i32; 3]) -> u64 {
        let w = |v: i32| u64::from(v as u32 & 0xFFFF);
        svet_world::hash::mix64(w(p[0]) | w(p[1]) << 16 | w(p[2]) << 32)
    }

    /// The store fed as the mirror feeds it: the world's change feed through `cursor`, then the
    /// sync's step about `focus`.
    struct Fed {
        cells: SurfaceCells,
        cursor: ChangeCursor,
        mats: MaterialFlags,
        lod: HashSet<ChunkCoord>,
    }

    impl Fed {
        fn new(capacity: u32, radius: Option<u32>) -> Self {
            let mut mats = MaterialFlags::new();
            mats.read(&table());
            Self {
                cells: SurfaceCells::new(capacity, radius),
                cursor: ChangeCursor::new(),
                mats,
                lod: HashSet::new(),
            }
        }

        fn sync(&mut self, world: &World, focus: [i32; 3]) {
            for e in &world.changes(&mut self.cursor, usize::MAX).entries {
                match (e.state, e.bricks) {
                    (ChunkState::Full, svet_world::layout::Bricks::Union(u)) => {
                        self.cells.note_written(e.chunk, u);
                    }
                    (ChunkState::Full, _) => self.cells.note_written(e.chunk, feed::WHOLE),
                    (ChunkState::Lod, _) => self.cells.note_lod(e.chunk),
                    (ChunkState::Gone, _) => self.cells.note_dropped(e.chunk),
                }
            }
            let full: Vec<ChunkCoord> = world
                .store()
                .coords()
                .into_iter()
                .filter(|c| !self.lod.contains(c))
                .collect();
            self.cells.refocus(ChunkCoord(focus), full.iter().copied());
            let lod = &self.lod;
            for _ in 0..full.len().div_ceil(SCAN_CHUNKS).max(1) {
                self.cells.refresh(world, &self.mats, |c| {
                    world.store().contains(c) && !lod.contains(&c)
                });
            }
        }

        /// Bakes everything stale: the bricks baked.
        fn bake(&mut self) -> Vec<(ChunkCoord, [i32; 3])> {
            let b = self.cells.take(usize::MAX, |_, s| Some(s as u32));
            b.bakes
                .iter()
                .map(|j| {
                    let v = [j[0], j[1], j[2]];
                    (
                        ChunkCoord(v.map(|x| x.div_euclid(CHUNK_EDGE))),
                        v.map(|x| x.rem_euclid(CHUNK_EDGE) / BRICK_EDGE),
                    )
                })
                .collect()
        }

        /// The tiles of chunk `c`'s bricks, by slot.
        fn tiles(&self, c: [i32; 3]) -> Vec<(usize, u32)> {
            self.cells
                .chunks
                .get(&ChunkCoord(c))
                .map(|x| {
                    x.bricks
                        .iter()
                        .filter(|b| b.tile != NO_TILE)
                        .map(|b| (usize::from(b.slot), b.tile))
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    /// Rock kept at three voxels of four by a hash over `chunks`, so every brick's opaque mask
    /// is mixed; `forced` voxels are rock.
    fn speckled(chunks: [i32; 3], forced: &'static [[i32; 3]]) -> World {
        let f = move |p: [i32; 3]| {
            let l = p.map(|v| v.rem_euclid(CHUNK_EDGE));
            if forced.contains(&p) || !hash(l).is_multiple_of(4) {
                ROCK
            } else {
                AIR
            }
        };
        World::generate(ChunkExtent::new([0; 3], chunks), &FnSource(f), &table())
    }

    fn carve(writer: &mut svet_world::WorldWriter, v: [i32; 3]) {
        let lo = v.map(i64::from);
        let hi = v.map(|x| i64::from(x) + 1);
        let r = writer
            .apply(&EditOp::box_(
                Fixed3::voxels(lo),
                Fixed3::voxels(hi),
                Mode::Carve,
            ))
            .expect("resident");
        assert!(r.aabb.is_some(), "one voxel carved at {v:?}");
    }

    /// A one-voxel edit at a brick's local (0, 0, 0) stales the 8 bricks about that corner; at
    /// local (2, 2, 2) the brick alone; a still world stales none.
    #[test]
    fn a_one_voxel_edit_stales_the_bricks_whose_gradients_read_it() {
        const FORCED: &[[i32; 3]] = &[[8, 8, 8], [26, 26, 26]];
        let (mut writer, _residency) = speckled([1, 1, 1], FORCED).into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let mut fed = Fed::new(4096, None);
        fed.sync(&world, [0; 3]);
        assert_eq!(fed.cells.stats().tiles, 512, "every brick is mixed");
        assert_eq!(fed.bake().len(), 512);
        fed.sync(&world, [0; 3]);
        assert_eq!(fed.cells.stats().stale, 0, "a still world stales none");
        assert_eq!(fed.bake(), []);

        carve(&mut writer, [8, 8, 8]);
        fed.sync(&world, [0; 3]);
        let mut want: Vec<_> = (0..8)
            .map(|i| (ChunkCoord([0; 3]), [i & 1, i >> 1 & 1, i >> 2]))
            .collect();
        want.sort_unstable_by_key(|(_, b)| brick_slot(*b));
        assert_eq!(fed.bake(), want, "local (0, 0, 0) of brick (1, 1, 1)");

        carve(&mut writer, [26, 26, 26]);
        fed.sync(&world, [0; 3]);
        assert_eq!(
            fed.bake(),
            [(ChunkCoord([0; 3]), [3, 3, 3])],
            "local (2, 2, 2) of brick (3, 3, 3)"
        );
        fed.sync(&world, [0; 3]);
        assert_eq!(fed.bake(), []);
    }

    /// A slab of two materials, solid below z = 20 over 3 x 3 x 1 chunks: in the middle chunk
    /// the bricks of z 16..24 (mixed) hold one tile each, the bricks of z 8..16 (buried, with
    /// slots) none, a uniform solid brick none though its top shows, and the air above none.
    /// A chunk that turns LOD-only holds none.
    #[test]
    fn a_slabs_surface_bricks_hold_a_tile_each_and_the_rest_none() {
        // Brick (5, 5, 2) of the middle chunk is rock throughout; brick (3, 3, 1) too.
        let lone =
            |p: [i32; 3], b: [i32; 3]| (0..3).all(|k| (p[k] - 64 * (k < 2) as i32) >> 3 == b[k]);
        let f = move |p: [i32; 3]| {
            if lone(p, [5, 5, 2]) || lone(p, [3, 3, 1]) {
                ROCK
            } else if p[2] >= 20 {
                AIR
            } else if hash(p).is_multiple_of(2) {
                ROCK
            } else {
                DIRT
            }
        };
        let world = World::generate(ChunkExtent::new([0; 3], [3, 3, 1]), &FnSource(f), &table());
        let mut fed = Fed::new(1 << 16, None);
        fed.sync(&world, [1, 1, 0]);
        let tiles = fed.tiles([1, 1, 0]);
        let held: BTreeSet<usize> = tiles.iter().map(|t| t.0).collect();
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            // The bottom layer shows its underside to the absent chunk below: air to the walk.
            let want = match b[2] {
                0 => true,
                2 => b != [5, 5, 2],
                _ => false,
            };
            assert_eq!(held.contains(&slot), want, "brick {b:?}");
        }
        let ids: BTreeSet<u32> = tiles.iter().map(|t| t.1).collect();
        assert_eq!(ids.len(), tiles.len(), "one tile a brick");
        assert_eq!(fed.cells.stats().without, 0);

        // The chunk beside turns LOD-only: no tile of its own, and the middle chunk's tiles
        // on that side are stale.
        fed.bake();
        fed.lod.insert(ChunkCoord([2, 1, 0]));
        fed.cells.note_dropped(ChunkCoord([2, 1, 0]));
        fed.cells.note_lod(ChunkCoord([2, 1, 0]));
        fed.sync(&world, [1, 1, 0]);
        assert_eq!(fed.tiles([2, 1, 0]), []);
        let stale = fed.bake();
        assert!(
            stale.contains(&(ChunkCoord([1, 1, 0]), [7, 4, 2])),
            "the brick beside the LOD chunk"
        );
        assert!(
            stale
                .iter()
                .all(|(c, b)| *c != ChunkCoord([1, 1, 0]) || b[0] == 7),
            "{stale:?}"
        );
    }

    /// Six chunks in a row, every brick mixed, radius 1: the chunks past the radius plus one
    /// free their tiles behind a clear of each index word, and after the take that carries
    /// the clears the free list hands the same tiles out again.
    #[test]
    fn a_chunk_past_the_seam_frees_its_tiles_and_they_are_handed_out_again() {
        let world = speckled([6, 1, 1], &[]);
        let mut fed = Fed::new(1 << 16, Some(1));
        fed.sync(&world, [0; 3]);
        let first: BTreeSet<u32> = [[0, 0, 0], [1, 0, 0]]
            .into_iter()
            .flat_map(|c| fed.tiles(c))
            .map(|t| t.1)
            .collect();
        assert_eq!(first, (0..1024).collect());
        assert_eq!(fed.tiles([2, 0, 0]), [], "past the radius");
        assert_eq!(fed.bake().len(), 1024);

        fed.sync(&world, [5, 0, 0]);
        assert_eq!(fed.tiles([0, 0, 0]), []);
        assert_eq!(fed.tiles([1, 0, 0]), []);
        assert_eq!(
            fed.cells.stats().high_water,
            2048,
            "a freed tile waits for its clear"
        );
        let batch = fed
            .cells
            .take(usize::MAX, |c, s| Some((c.0[0] as u32) << 9 | s as u32));
        assert_eq!(batch.bakes.len(), 1024);
        let clears: Vec<u32> = batch
            .index
            .iter()
            .filter(|j| j[1] == 0)
            .map(|j| j[0])
            .collect();
        assert_eq!(
            clears,
            (0..1024).collect::<Vec<u32>>(),
            "chunks 0 and 1's index words"
        );

        // Chunk 4 stays (one past the radius), chunk 5 leaves, chunks 1 to 3 enter.
        fed.sync(&world, [2, 0, 0]);
        assert_eq!(fed.tiles([5, 0, 0]), []);
        assert_eq!(fed.tiles([4, 0, 0]).len(), 512);
        let again: BTreeSet<u32> = [[1, 0, 0], [2, 0, 0], [3, 0, 0]]
            .into_iter()
            .flat_map(|c| fed.tiles(c))
            .map(|t| t.1)
            .collect();
        assert!(again.is_superset(&first), "the freed tiles are held again");
        assert_eq!(fed.cells.stats().high_water, 2560);
        assert_eq!(fed.cells.stats().tiles, 2048);
    }

    /// A store of 500 tiles under 512 bricks that want one: 12 are left without, counted.
    #[test]
    fn a_full_store_leaves_bricks_without_a_tile_and_counts_them() {
        let world = speckled([1, 1, 1], &[]);
        let mut fed = Fed::new(500, None);
        fed.sync(&world, [0; 3]);
        let st = fed.cells.stats();
        assert_eq!((st.tiles, st.without, st.high_water), (500, 12, 500));
        assert_eq!(fed.bake().len(), 500);
    }

    /// The default configuration holds no store, and a store of 0 tiles fed a slab (its
    /// chunks written, one turned LOD-only, the focus moved, a voxel carved) tracks no brick,
    /// allots no tile, queues no bake and reserves no texture.
    #[test]
    fn a_store_of_no_tiles_tracks_allots_and_queues_nothing() {
        assert_eq!(crate::GpuWorldConfig::default().surface_tiles, 0);
        assert_eq!(texture_size(0), None);
        let slab = |p: [i32; 3]| if p[2] < 20 { ROCK } else { AIR };
        let world = World::generate(
            ChunkExtent::new([0; 3], [3, 3, 1]),
            &FnSource(slab),
            &table(),
        );
        let (mut writer, _residency) = world.into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let none = SurfaceStats::default();
        let mut fed = Fed::new(0, Some(1));
        fed.sync(&world, [1, 1, 0]);
        assert_eq!(fed.cells.stats(), none);
        fed.cells.note_lod(ChunkCoord([2, 1, 0]));
        carve(&mut writer, [70, 70, 19]);
        fed.sync(&world, [0, 0, 0]);
        assert_eq!(fed.cells.stats(), none);
        assert!(fed.cells.chunks.is_empty() && fed.cells.pending.is_empty());
        assert_eq!(
            fed.cells.take(usize::MAX, |_, s| Some(s as u32)),
            SurfaceBatch::default()
        );
        assert_eq!(fed.cells.stats(), none);
    }

    /// The face layers of a mask, and the face, edge and corner regions a neighbour reads.
    #[test]
    fn the_faces_and_the_regions_a_neighbor_reads() {
        let mut m = [0u64; 8];
        m[0] = 1; // voxel (0, 0, 0)
        let f = faces_of(&m);
        assert_eq!(f, [1, 0, 1, 0, 1, 0]);
        let z = [0u64; 6];
        for d in neighbors() {
            let reads = d.iter().all(|&v| v <= 0);
            assert_eq!(region_differs(&z, &f, d), reads, "{d:?}");
        }
        m = [0; 8];
        m[3] = 1 << (7 + 8 * 5); // voxel (7, 5, 3)
        let f = faces_of(&m);
        assert_eq!(f, [0, 1 << (5 + 8 * 3), 0, 0, 0, 0]);
        for d in neighbors() {
            assert_eq!(region_differs(&z, &f, d), d == [1, 0, 0], "{d:?}");
        }
    }

    /// A cell's code decodes to its normal and length; 0 is no tap.
    #[test]
    fn a_cell_decodes_to_its_normal_and_length() {
        assert_eq!(decode_cell(0), None);
        assert_eq!(decode_cell(0xF000), Some(([0.0, 0.0, 1.0], 15)));
        // (-16, 0) over 31: the stair's (-0.7071, 0, 0.7071) within the code's step.
        let (n, len) = decode_cell(0x1000 | (48 & 63)).expect("a tap");
        assert_eq!(len, 1);
        assert!(
            (n[0] + FRAC_1_SQRT_2).abs() < 0.04
                && n[1] == 0.0
                && (n[2] - FRAC_1_SQRT_2).abs() < 0.04
        );
        // The lower hemisphere folds outward: (31, 31) is straight down.
        let (n, _) = decode_cell(0xF000 | 31 | 31 << 6).expect("a tap");
        assert!((n[2] + 1.0).abs() < 1e-6, "{n:?}");
    }
}
