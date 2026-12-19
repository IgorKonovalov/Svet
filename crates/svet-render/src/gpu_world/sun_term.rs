//! The sun term's stale set (ADR-0112): which tiles of the stored key light term a compute pass
//! writes next. Pure CPU books; the term itself lives on the GPU only.
//!
//! A *tile* is a column map tile: in layer [`NEAR`] a chunk column of 64 voxels, addressed like
//! the near column map (its column wrapped by the window's size in chunks); in layer `k` of
//! 1..=3 a clip chunk column of level `k`, `64 2^k` voxels, wrapped by the level windows' edge
//! `W`. Per tile slot the books hold a stamp (the [`pack_direction`] of the key light the tile
//! was computed under, 0 for never computed), a stale bit, and the highest top last written to
//! it.
//!
//! A computed tile is stale when the key has turned from its stamp by [`key_turned`] at the
//! caller's step, or when a tops tile that can shadow it was written: the written tile, its 8
//! neighbours in its layer (the normal's 3 x 3 Sobel reads them), and every resident tile under
//! the written tile's box swept down-sun (along `-u`, `u` the key's horizontal direction) by
//! `min(far limit, (its highest top - the lowest top held) / tan e)`. The highest top is the
//! larger of the tile's tops before and after the write, so a lowered tile clears the shadow
//! it cast. A level tile's strip reaches every level and the near window (a near cell walks
//! the levels past its footprint); a near tile's reaches the near window alone (a level cell
//! never reads the near map). The lowest top held is tracked here: the lowest top of any tile
//! written, which never rises, so a strip is never shorter than the rule's.
//!
//! A slot whose window scrolled it onto another column is never computed. With the key light at
//! or below the horizon nothing is marked or queued; writes wait for the sun.

use std::collections::{BTreeMap, HashMap};

use super::columns::{COLUMN_NONE, SHEET_CELLS};
use crate::bake::queue::key_turned;
use crate::bake::record::pack_direction;

/// Tiles the sun term's pass computes at most a frame (a guess: 131 072 walks of one cell, a
/// quarter of the walks the lighting grid at 2000 x 1098 holds).
pub(crate) const FAR_SUN_TILES: usize = 128;

/// The near column map's layer; layer `k` of 1..=3 is clip level `k`'s.
pub(crate) const NEAR: u8 = 0;

/// The layers: the near map and three clip levels.
const LAYERS: usize = 4;

/// One tile of the term: its layer ([`NEAR`] or a clip level) and its column, in chunks of
/// that layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SunTile {
    pub(crate) layer: u8,
    pub(crate) col: [i32; 2],
}

/// A tile's edge in voxels in `layer`: 64 near, `64 2^k` at level `k`.
pub(crate) fn tile_span(layer: u8) -> i32 {
    64 << layer
}

/// The key light as the stale set reads it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SunKey {
    /// Unit direction toward the key light.
    pub(crate) dir: [f32; 3],
    /// Degrees the key turns before a tile is stale: `Lighting::key_step`.
    pub(crate) step_deg: f32,
    /// The far limit in voxels: no strip reaches further.
    pub(crate) far_limit: f64,
}

impl SunKey {
    /// Whether the key light is above the horizon.
    fn up(&self) -> bool {
        self.dir[2] > 0.0
    }
}

/// One layer's books, a slot a tile of its window.
struct Layer {
    /// The window's size in tiles along x and y.
    tiles: [i32; 2],
    /// The window's first column; `None` before it is placed (no tile resident).
    min: Option<[i32; 2]>,
    /// Per slot, the packed key the tile was computed under; 0 never computed.
    stamps: Vec<u32>,
    /// Per slot, the highest top last written to the tile, [`COLUMN_NONE`] for none.
    highs: Vec<i32>,
    /// Per slot, a stale bit.
    stale: Vec<u64>,
    /// Per slot, the [`SunTermCauses`] bits that staled it since its last stamp.
    causes: Vec<u8>,
    /// Per slot, the hash of the texels last written (`columns::texels_version`), 0 for none.
    versions: Vec<u64>,
}

impl Layer {
    fn new(tiles: [i32; 2]) -> Self {
        let n = (tiles[0].max(0) * tiles[1].max(0)) as usize;
        Self {
            tiles,
            min: None,
            stamps: vec![0; n],
            highs: vec![COLUMN_NONE; n],
            stale: vec![0; n.div_ceil(64)],
            causes: vec![0; n],
            versions: vec![0; n],
        }
    }

    /// Stales slot `i` for the [`SunTermCauses`] bit `cause`.
    fn flag(&mut self, i: usize, cause: u8) {
        self.set_stale(i, true);
        self.causes[i] |= cause;
    }

    fn slot(&self, c: [i32; 2]) -> usize {
        let t = self.tiles;
        (c[0].rem_euclid(t[0]) + t[0] * c[1].rem_euclid(t[1])) as usize
    }

    /// The column slot `i` holds in the window starting at `min`.
    fn col_at(&self, min: [i32; 2], i: usize) -> [i32; 2] {
        let t = self.tiles;
        let s = [i as i32 % t[0], i as i32 / t[0]];
        [0, 1].map(|a| min[a] + (s[a] - min[a]).rem_euclid(t[a]))
    }

    /// Slot of `c` when the window holds it.
    fn resident(&self, c: [i32; 2]) -> Option<usize> {
        let min = self.min?;
        (0..2)
            .all(|a| (0..self.tiles[a]).contains(&(c[a] - min[a])))
            .then(|| self.slot(c))
    }

    fn is_stale(&self, i: usize) -> bool {
        self.stale[i / 64] >> (i % 64) & 1 == 1
    }

    fn set_stale(&mut self, i: usize, on: bool) {
        let bit = 1u64 << (i % 64);
        if on {
            self.stale[i / 64] |= bit;
        } else {
            self.stale[i / 64] &= !bit;
        }
    }

    fn forget(&mut self, i: usize) {
        self.stamps[i] = 0;
        self.highs[i] = COLUMN_NONE;
        self.set_stale(i, false);
        self.causes[i] = 0;
        self.versions[i] = 0;
    }
}

/// What staled the tiles the pass computed, summed over the books' life (a reading of
/// ADR-0112's stale set). Index 0 counts the near layer, 1 the clip levels; a tile staled by
/// several causes counts under each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunTermCauses {
    /// Tops writes recorded in a resident tile.
    pub writes: [u64; 2],
    /// Of them, writes whose texels equal the tile's last write.
    pub writes_same: [u64; 2],
    /// Tiles computed with no stamp: never computed, or their slot moved to another column.
    /// The other causes count stamped tiles only.
    pub fresh: [u64; 2],
    /// Tiles computed as the written tile or its 8 neighbours, by the writer's layer.
    pub own: [[u64; 2]; 2],
    /// Tiles computed as in a written tile's shadow strip, by the writer's layer.
    pub strip: [[u64; 2]; 2],
    /// Tiles computed because the key turned from their stamp.
    pub turn: [u64; 2],
    /// Tiles computed because the walks' reads changed whole (`SunTerms::invalidate`).
    pub invalidate: [u64; 2],
}

/// A tile's state in the stale set's books (a reading, `debug::sun_term_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunTileState {
    /// Its layer is not placed, or the layer's window does not hold its column.
    Absent,
    /// Resident and never computed: no stamp, or its slot moved to another column.
    NeverComputed,
    /// Computed and marked stale: the pass has not written it since.
    Stale,
    /// Computed under its stamp's key light, not stale.
    Computed,
}

const CAUSE_OWN: u8 = 1;
const CAUSE_STRIP: u8 = 4;
const CAUSE_TURN: u8 = 16;
const CAUSE_INVALIDATE: u8 = 32;

/// The sun term's stale set over the near map and the clip levels.
pub(crate) struct SunTerms {
    layers: [Layer; LAYERS],
    /// Writes not yet marked, each with the highest top its strip sweeps from.
    pending: BTreeMap<SunTile, i32>,
    /// The lowest top of any tile written, [`COLUMN_NONE`] before one held a top.
    lowest: i32,
    /// The packed key and the step's bits at the last turn scan.
    scanned: Option<(u32, u32)>,
    /// The causes of the tiles stamped so far.
    causes: SunTermCauses,
    /// While set, no tile is due: the pass computes none (`debug::hold_sun_term`).
    held: bool,
}

impl SunTerms {
    /// Books for a near window of `near_tiles` chunks along x and y and clip level windows of
    /// `level_edge` clip chunks an edge (0 with no far field); nothing placed.
    pub(crate) fn new(near_tiles: [i32; 2], level_edge: i32) -> Self {
        let e = [level_edge; 2];
        Self {
            layers: [
                Layer::new(near_tiles),
                Layer::new(e),
                Layer::new(e),
                Layer::new(e),
            ],
            pending: BTreeMap::new(),
            lowest: COLUMN_NONE,
            scanned: None,
            causes: SunTermCauses::default(),
            held: false,
        }
    }

    /// Holds the pass (`on`): no tile is due until released (`debug::hold_sun_term`).
    pub(crate) fn hold(&mut self, on: bool) {
        self.held = on;
    }

    /// Places `layer`'s window at column `min` (the near map's chunk minimum, or a level
    /// window's clip chunk minimum, x and y): every slot that now holds another column is never
    /// computed and holds no top.
    pub(crate) fn place(&mut self, layer: u8, min: [i32; 2]) {
        let l = &mut self.layers[usize::from(layer)];
        let old = l.min.replace(min);
        for i in 0..l.stamps.len() {
            if old.is_none_or(|o| l.col_at(o, i) != l.col_at(min, i)) {
                l.forget(i);
            }
        }
    }

    /// Records a write of `tile`'s tops texels ([`COLUMN_NONE`] for an empty cell), a chunk
    /// column's upload or drop; the next [`SunTerms::mark`] with the sun up stales its strip.
    /// A tile outside its layer's window is not resident and is ignored, and a write of the
    /// texels the tile last held (by [`super::columns::texels_version`]) marks nothing: the
    /// pass would store the same bytes. A tile whose texels changed is not computed from the
    /// write on (Plan 0145 Phase 5): no pixel reads its last walk against the new tops, and
    /// the pass serves it among the never computed. Whether the texels changed (the caller
    /// clears the tile's store).
    pub(crate) fn written(&mut self, tile: SunTile, texels: &[i32; SHEET_CELLS]) -> bool {
        self.written_marked(tile, texels, false)
    }

    /// [`SunTerms::written`] of a level tile with its absent mark (`GpuWorld::column_marked`):
    /// the mark is part of the version compared, so a mark's change resets the tile and stales
    /// its strip as a tops write does (the horizon walk reads a coarser level over a marked
    /// tile).
    pub(crate) fn written_marked(
        &mut self,
        tile: SunTile,
        texels: &[i32; SHEET_CELLS],
        marked: bool,
    ) -> bool {
        let tops = texels
            .iter()
            .filter(|&&t| t != COLUMN_NONE)
            .fold(None, |a: Option<[i32; 2]>, &t| {
                Some(a.map_or([t, t], |[lo, hi]| [lo.min(t), hi.max(t)]))
            });
        let l = &mut self.layers[usize::from(tile.layer)];
        let Some(i) = l.resident(tile.col) else {
            return false;
        };
        let v = super::columns::texels_version(texels);
        let v = if marked {
            (v ^ 0x9E37_79B9_7F4A_7C15).max(1)
        } else {
            v
        };
        let k = usize::from(tile.layer != NEAR);
        self.causes.writes[k] += 1;
        if l.versions[i] == v {
            self.causes.writes_same[k] += 1;
            return false;
        }
        l.versions[i] = v;
        l.stamps[i] = 0;
        l.set_stale(i, false);
        l.causes[i] = 0;
        self.written_tops(tile, tops);
        true
    }

    /// [`SunTerms::written`] from the tile's lowest and highest top, `None` for no top.
    pub(crate) fn written_tops(&mut self, tile: SunTile, tops: Option<[i32; 2]>) {
        let l = &mut self.layers[usize::from(tile.layer)];
        let Some(i) = l.resident(tile.col) else {
            return;
        };
        let high = tops.map_or(COLUMN_NONE, |t| t[1]);
        let sweep_from = l.highs[i].max(high);
        l.highs[i] = high;
        if let Some([lo, _]) = tops {
            self.lowest = if self.lowest == COLUMN_NONE {
                lo
            } else {
                self.lowest.min(lo)
            };
        }
        let p = self.pending.entry(tile).or_insert(COLUMN_NONE);
        *p = (*p).max(sweep_from);
    }

    /// The lowest top held, the strips' floor; `None` before a tile held a top.
    #[cfg(test)]
    pub(crate) fn lowest_held(&self) -> Option<i32> {
        (self.lowest != COLUMN_NONE).then_some(self.lowest)
    }

    /// Marks the stale tiles under `key`: the strips of the writes since the last mark, and
    /// every computed tile the key has turned from. With no key or the key at or below the
    /// horizon nothing is marked and the writes wait.
    pub(crate) fn mark(&mut self, key: Option<&SunKey>) {
        let Some(key) = key.filter(|k| k.up()) else {
            return;
        };
        for (tile, high) in std::mem::take(&mut self.pending) {
            self.mark_write(tile, high, key);
        }
        let scan = (pack_direction(key.dir), key.step_deg.to_bits());
        if self.scanned == Some(scan) {
            return;
        }
        self.scanned = Some(scan);
        let step = key.step_deg.max(0.0).to_radians();
        let mut turned: HashMap<u32, bool> = HashMap::new();
        for l in &mut self.layers {
            if l.min.is_none() {
                continue;
            }
            for i in 0..l.stamps.len() {
                let s = l.stamps[i];
                if s != 0
                    && *turned
                        .entry(s)
                        .or_insert_with(|| key_turned(s, key.dir, 0.0, step))
                {
                    l.flag(i, CAUSE_TURN);
                }
            }
        }
    }

    /// Stales every computed tile: what the walks read changed whole (the far field drawn or
    /// not, the far limit).
    pub(crate) fn invalidate(&mut self) {
        for l in &mut self.layers {
            for i in 0..l.stamps.len() {
                if l.stamps[i] != 0 {
                    l.flag(i, CAUSE_INVALIDATE);
                }
            }
        }
    }

    /// Resets clip-level books (`1..=3`) when `GpuWorld::set_far` drops or reallocates
    /// `level_columns` and `level_store` (Plan 0153 Phase 4b): forgets every far slot's stamp,
    /// version hash, top, stale bit and cause so `any_never_computed()` holds for active placed
    /// layers and `written_marked()` never skips staling re-uploaded identical tops; unplaces
    /// inactive layers (`> levels`), drops queued far writes, and invalidates stamped near tiles.
    pub(crate) fn reset_far(&mut self, levels: u8) {
        for k in 1..LAYERS {
            let l = &mut self.layers[k];
            for i in 0..l.stamps.len() {
                l.forget(i);
            }
            if k > usize::from(levels) {
                l.min = None;
            }
        }
        self.pending.retain(|t, _| t.layer == NEAR);
        self.invalidate();
    }

    /// Stales the tiles a write of `tile` reaches, its strip swept from top `high`.
    fn mark_write(&mut self, tile: SunTile, high: i32, key: &SunKey) {
        let from_level = u8::from(tile.layer != NEAR);
        let src = &mut self.layers[usize::from(tile.layer)];
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(i) = src.resident([tile.col[0] + dx, tile.col[1] + dy]) {
                    src.flag(i, CAUSE_OWN << from_level);
                }
            }
        }
        let [x, y, z] = key.dir.map(f64::from);
        let horiz = x.hypot(y);
        let len = if high == COLUMN_NONE || self.lowest == COLUMN_NONE || horiz <= 0.0 {
            0.0
        } else {
            let tan_e = z / horiz;
            (f64::from(high - self.lowest).max(0.0) / tan_e).min(key.far_limit.max(0.0))
        };
        let down = if horiz > 0.0 {
            [-x / horiz, -y / horiz]
        } else {
            [0.0; 2]
        };
        let s = f64::from(tile_span(tile.layer));
        let lo = [0, 1].map(|a| f64::from(tile.col[a]) * s);
        let swept = Swept {
            lo,
            hi: lo.map(|v| v + s),
            down,
            len,
        };
        let reach = if tile.layer == NEAR {
            NEAR..=NEAR
        } else {
            NEAR..=(LAYERS - 1) as u8
        };
        for layer in reach {
            let l = &mut self.layers[usize::from(layer)];
            let Some(min) = l.min else {
                continue;
            };
            let ts = f64::from(tile_span(layer));
            let [blo, bhi] = swept.bounds();
            let first = [0, 1].map(|a| ((blo[a] / ts).floor() as i32).max(min[a]));
            let last = [0, 1].map(|a| ((bhi[a] / ts).floor() as i32).min(min[a] + l.tiles[a] - 1));
            for cy in first[1]..=last[1] {
                for cx in first[0]..=last[0] {
                    let t0 = [f64::from(cx) * ts, f64::from(cy) * ts];
                    if swept.overlaps(t0, [t0[0] + ts, t0[1] + ts]) {
                        let i = l.slot([cx, cy]);
                        l.flag(i, CAUSE_STRIP << from_level);
                    }
                }
            }
        }
    }

    /// The tiles due under `key`, at most [`FAR_SUN_TILES`]: the never computed first, then
    /// the stale, each nearest first by its centre's distance from `eye` (x, y in voxels).
    /// Empty with the key at or below the horizon, or held. Call [`SunTerms::mark`] first.
    pub(crate) fn queue(&self, key: Option<&SunKey>, eye: [f64; 2]) -> Vec<SunTile> {
        if self.held || !key.is_some_and(SunKey::up) {
            return Vec::new();
        }
        let mut due: Vec<(bool, u64, SunTile)> = Vec::new();
        for (layer, l) in self.layers.iter().enumerate() {
            let Some(min) = l.min else {
                continue;
            };
            let s = f64::from(tile_span(layer as u8));
            for i in 0..l.stamps.len() {
                let fresh = l.stamps[i] == 0;
                if !fresh && !l.is_stale(i) {
                    continue;
                }
                let col = l.col_at(min, i);
                let d = [0, 1].map(|a| (f64::from(col[a]) + 0.5) * s - eye[a]);
                let dist2 = d[0] * d[0] + d[1] * d[1];
                let tile = SunTile {
                    layer: layer as u8,
                    col,
                };
                // A non-negative f64's bits order as its value.
                due.push((!fresh, dist2.to_bits(), tile));
            }
        }
        if due.len() > FAR_SUN_TILES {
            due.select_nth_unstable(FAR_SUN_TILES);
            due.truncate(FAR_SUN_TILES);
        }
        due.sort_unstable();
        due.into_iter().map(|d| d.2).collect()
    }

    /// [`SunTerms::mark`] then [`SunTerms::queue`]: the frame's tiles for the pass.
    pub(crate) fn due(&mut self, key: Option<&SunKey>, eye: [f64; 2]) -> Vec<SunTile> {
        self.mark(key);
        self.queue(key, eye)
    }

    /// Stamps `tiles` as computed under the key light at `dir` and clears their stale bits.
    pub(crate) fn stamp(&mut self, tiles: &[SunTile], dir: [f32; 3]) {
        let packed = pack_direction(dir);
        let c = &mut self.causes;
        for t in tiles {
            let l = &mut self.layers[usize::from(t.layer)];
            if let Some(i) = l.resident(t.col) {
                let k = usize::from(t.layer != NEAR);
                let fresh = l.stamps[i] == 0;
                let bits = if fresh { 0 } else { l.causes[i] };
                c.fresh[k] += u64::from(fresh);
                for w in 0..2 {
                    c.own[w][k] += u64::from(bits & (CAUSE_OWN << w) != 0);
                    c.strip[w][k] += u64::from(bits & (CAUSE_STRIP << w) != 0);
                }
                c.turn[k] += u64::from(bits & CAUSE_TURN != 0);
                c.invalidate[k] += u64::from(bits & CAUSE_INVALIDATE != 0);
                l.stamps[i] = packed;
                l.set_stale(i, false);
                l.causes[i] = 0;
            }
        }
    }

    /// Per tile of `tiles`, whether the pass keeps its store's geometry (the normals and the
    /// areas, ADR-0112) and rewrites only the visible fraction and the shadow line: a computed
    /// tile staled by a turn or a strip alone, as its first texel in its layer's texture. A
    /// tile never computed, or written itself or beside a write (its 3 x 3), or staled whole,
    /// has its geometry baked again: `None`.
    pub(crate) fn keeps_geometry(&self, tiles: &[SunTile]) -> Vec<Option<[u32; 2]>> {
        tiles
            .iter()
            .map(|t| {
                let l = &self.layers[usize::from(t.layer)];
                let i = l.resident(t.col)?;
                let keep = l.stamps[i] != 0
                    && l.causes[i] & (CAUSE_OWN | CAUSE_OWN << 1 | CAUSE_INVALIDATE) == 0;
                keep.then(|| {
                    [0, 1].map(|a| {
                        (t.col[a].rem_euclid(l.tiles[a]) * super::columns::COLUMN_CELLS) as u32
                    })
                })
            })
            .collect()
    }

    /// The causes of the tiles stamped so far.
    pub(crate) fn causes(&self) -> SunTermCauses {
        self.causes
    }

    /// Runs the queue to empty (the fly-through's `Run::place_far` at the pre-roll's end): hands
    /// `compute` each frame's worth of tiles with [`SunTerms::keeps_geometry`]'s flags and stamps
    /// them with `key`'s direction. Returns the tiles computed; 0 with the key at or below the
    /// horizon.
    pub(crate) fn drain(
        &mut self,
        key: Option<&SunKey>,
        eye: [f64; 2],
        mut compute: impl FnMut(&[SunTile], &[Option<[u32; 2]>]),
    ) -> usize {
        let mut n = 0;
        loop {
            let tiles = self.due(key, eye);
            let Some(k) = key.filter(|_| !tiles.is_empty()) else {
                return n;
            };
            compute(&tiles, &self.keeps_geometry(&tiles));
            self.stamp(&tiles, k.dir);
            n += tiles.len();
        }
    }

    /// The computed tiles marked stale, in order of layer and slot.
    pub(crate) fn stale(&self) -> Vec<SunTile> {
        let mut out = Vec::new();
        for (layer, l) in self.layers.iter().enumerate() {
            let Some(min) = l.min else {
                continue;
            };
            for i in 0..l.stamps.len() {
                if l.stamps[i] != 0 && l.is_stale(i) {
                    out.push(SunTile {
                        layer: layer as u8,
                        col: l.col_at(min, i),
                    });
                }
            }
        }
        out
    }

    /// `tile`'s state in the books and the highest top last written to it (`None` for no
    /// top, or an absent tile).
    pub(crate) fn state(&self, tile: SunTile) -> (SunTileState, Option<i32>) {
        let l = &self.layers[usize::from(tile.layer)];
        let Some(i) = l.resident(tile.col) else {
            return (SunTileState::Absent, None);
        };
        let state = if l.stamps[i] == 0 {
            SunTileState::NeverComputed
        } else if l.is_stale(i) {
            SunTileState::Stale
        } else {
            SunTileState::Computed
        };
        (state, (l.highs[i] != COLUMN_NONE).then_some(l.highs[i]))
    }

    /// `layer`'s window: its first column and its size in tiles, x and y; `None` before it is
    /// placed.
    pub(crate) fn window(&self, layer: u8) -> Option<([i32; 2], [i32; 2])> {
        let l = &self.layers[usize::from(layer)];
        l.min.map(|m| (m, l.tiles))
    }

    /// Resident tiles never computed.
    pub(crate) fn uncomputed(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| l.min.is_some())
            .map(|l| l.stamps.iter().filter(|&&s| s == 0).count())
            .sum()
    }

    /// Whether a slot of a placed layer is never computed (stamped 0), held or not and
    /// whatever the key: the frame's hit pass takes its walk arm while it holds.
    pub(crate) fn any_never_computed(&self) -> bool {
        self.layers
            .iter()
            .any(|l| l.min.is_some() && l.stamps.contains(&0))
    }

    /// The books' bytes: per slot a stamp, a top and a stale bit.
    pub(crate) fn bytes(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.stamps.len() * 4 + l.highs.len() * 4 + l.stale.len() * 8)
            .sum()
    }
}

/// A tile's box `[lo, hi)` swept along the unit `down` by `len` voxels.
struct Swept {
    lo: [f64; 2],
    hi: [f64; 2],
    down: [f64; 2],
    len: f64,
}

impl Swept {
    /// The swept box's bounds.
    fn bounds(&self) -> [[f64; 2]; 2] {
        let end = |v: [f64; 2]| [0, 1].map(|a| v[a] + self.down[a] * self.len);
        let (a, b) = (end(self.lo), end(self.hi));
        [
            [0, 1].map(|i| self.lo[i].min(a[i])),
            [0, 1].map(|i| self.hi[i].max(b[i])),
        ]
    }

    /// Whether the box `[t0, t1)` shares area with the swept box: the segment `t down`, `t` in
    /// `[0, len]`, enters the open box `(t0 - hi, t1 - lo)` (a slab test).
    fn overlaps(&self, t0: [f64; 2], t1: [f64; 2]) -> bool {
        let (mut enter, mut leave) = (f64::NEG_INFINITY, f64::INFINITY);
        for a in 0..2 {
            let (lo, hi) = (t0[a] - self.hi[a], t1[a] - self.lo[a]);
            let d = self.down[a];
            if d.abs() < 1e-9 {
                if !(lo < 0.0 && 0.0 < hi) {
                    return false;
                }
                continue;
            }
            let (p, q) = (lo / d, hi / d);
            enter = enter.max(p.min(q));
            leave = leave.min(p.max(q));
        }
        enter < leave && enter < self.len && leave > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key toward `+x` at `tan e` 0.5, turned by `deg` degrees about `y`.
    fn key(deg: f32) -> SunKey {
        let e = 0.5f32.atan() + deg.to_radians();
        SunKey {
            dir: [e.cos(), 0.0, e.sin()],
            step_deg: 3.0,
            far_limit: 10_240.0,
        }
    }

    fn tops(low: i32, high: i32) -> [i32; SHEET_CELLS] {
        let mut t = [low; SHEET_CELLS];
        t[0] = high;
        t
    }

    fn tiles(layer: u8, xs: std::ops::RangeInclusive<i32>, y: i32) -> Vec<SunTile> {
        xs.map(|x| SunTile { layer, col: [x, y] }).collect()
    }

    fn sorted(mut v: Vec<SunTile>) -> Vec<SunTile> {
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Plan 0033 Phase 7 bar 2. Level windows of edge 47 around the origin; the near window
    /// (51 chunks a side) is left unplaced in the level case, so no near tile is resident there,
    /// and placed around the origin for the near case.
    #[test]
    fn a_written_tile_marks_its_shadow_strip() {
        let k = key(0.0);
        let eye = [0.0; 2];
        let mut t = SunTerms::new([51, 51], 47);
        for layer in 1..=3 {
            t.place(layer, [-23, -23]);
        }
        assert_eq!(t.uncomputed(), 3 * 2209);
        assert!(t.bytes() < 80 * 1024, "{} B", t.bytes());
        assert_eq!(t.drain(Some(&k), eye, |_, _| {}), 3 * 2209);
        assert!(t.stale().is_empty());

        // Level 1's tile (10, 5) rises to 1000 over a lowest top of 0: the sweep is 2000
        // voxels, x in [-720, 1408). The written tile itself is not computed from the write on
        // (Plan 0145 Phase 5), so it is not among the stale.
        let written = SunTile {
            layer: 1,
            col: [10, 5],
        };
        assert!(t.written(written, &tops(0, 1000)));
        assert_eq!(t.lowest_held(), Some(0));
        t.mark(Some(&k));
        let mut want = tiles(1, -6..=10, 5);
        want.extend(tiles(1, 9..=11, 4));
        want.extend(tiles(1, 9..=11, 6));
        want.push(SunTile {
            layer: 1,
            col: [11, 5],
        });
        want.extend(tiles(2, -3..=5, 2));
        want.extend(tiles(3, -2..=2, 1));
        want.retain(|w| *w != written);
        let want = sorted(want);
        assert_eq!(want.len(), 37);
        assert_eq!(sorted(t.stale()), want);
        assert_eq!(t.state(written).0, SunTileState::NeverComputed);

        // The turn: every tile stamped, step 3 degrees.
        let mut t = SunTerms::new([51, 51], 47);
        for layer in 1..=3 {
            t.place(layer, [-23, -23]);
        }
        t.drain(Some(&k), eye, |_, _| {});
        t.mark(Some(&key(2.9)));
        assert!(t.stale().is_empty());
        assert!(t.queue(Some(&key(2.9)), eye).is_empty());
        t.mark(Some(&key(3.1)));
        assert_eq!(t.stale().len(), 3 * 2209);
        // A turn alone keeps every tile's geometry (brief 7e's store).
        assert!(t.keeps_geometry(&t.stale()).iter().all(Option::is_some));
        // Level 3's window scrolls one column toward +x: its far column is never computed and
        // goes ahead of every stale tile, nearer ones included.
        t.place(3, [-22, -23]);
        let q = t.queue(Some(&key(3.1)), eye);
        assert_eq!(q.len(), FAR_SUN_TILES);
        assert!(q[..47].iter().all(|s| s.layer == 3 && s.col[0] == 24));
        assert!(q[47..].iter().all(|s| s.col[0] != 24 || s.layer != 3));
        // Sun down: nothing queued.
        let mut down = key(0.0);
        down.dir[2] = -0.1;
        assert!(t.due(Some(&down), eye).is_empty());

        // A near tile written at x in [1280, 1344), row 10 (y in [640, 704)), same top:
        // 33 near tiles x -12 to 20 and its 7 others; no level tile. The written tile itself
        // is not computed from the write on (Plan 0145 Phase 5), so it is not among the stale.
        let mut t = SunTerms::new([51, 51], 47);
        t.place(NEAR, [-25, -25]);
        for layer in 1..=3 {
            t.place(layer, [-23, -23]);
        }
        t.drain(Some(&k), eye, |_, _| {});
        t.written(
            SunTile {
                layer: NEAR,
                col: [20, 10],
            },
            &tops(0, 1000),
        );
        t.mark(Some(&k));
        let mut want = tiles(NEAR, -12..=20, 10);
        want.extend(tiles(NEAR, 19..=21, 9));
        want.extend(tiles(NEAR, 19..=21, 11));
        want.push(SunTile {
            layer: NEAR,
            col: [21, 10],
        });
        let written = SunTile {
            layer: NEAR,
            col: [20, 10],
        };
        want.retain(|w| *w != written);
        let want = sorted(want);
        assert_eq!(want.len(), 39);
        assert_eq!(sorted(t.stale()), want);
        assert_eq!(t.state(written).0, SunTileState::NeverComputed);
        // The written tile's 3 x 3 bake their geometry again; its strip keeps it.
        let keeps = t.keeps_geometry(&want);
        for (tile, keep) in want.iter().zip(&keeps) {
            let own = (19..=21).contains(&tile.col[0]) && (9..=11).contains(&tile.col[1]);
            assert_eq!(keep.is_some(), !own, "{tile:?}");
        }
    }

    /// Plan 0033 brief 7c bar 2: a near tile written again with the texels it holds marks
    /// nothing; one top raised by 1 marks its 8 neighbours and its strip, as the first write did,
    /// and the tile itself is not computed from the write on (Plan 0145 Phase 5).
    #[test]
    fn a_write_of_equal_tops_marks_nothing() {
        let k = key(0.0);
        let eye = [0.0; 2];
        let mut t = SunTerms::new([51, 51], 47);
        t.place(NEAR, [-25, -25]);
        for layer in 1..=3 {
            t.place(layer, [-23, -23]);
        }
        let tile = SunTile {
            layer: NEAR,
            col: [20, 10],
        };
        let held = tops(0, 1000);
        t.written(tile, &held);
        t.drain(Some(&k), eye, |_, _| {});
        assert!(t.stale().is_empty());
        assert_eq!(t.uncomputed(), 0);

        t.written(tile, &held);
        t.mark(Some(&k));
        assert!(t.stale().is_empty());
        assert!(t.queue(Some(&k), eye).is_empty());
        let c = t.causes();
        assert_eq!((c.writes[0], c.writes_same[0]), (2, 1));

        let mut raised = held;
        raised[1] += 1;
        t.written(tile, &raised);
        t.mark(Some(&k));
        let mut want = tiles(NEAR, -12..=20, 10);
        want.extend(tiles(NEAR, 19..=21, 9));
        want.extend(tiles(NEAR, 19..=21, 11));
        want.push(SunTile {
            layer: NEAR,
            col: [21, 10],
        });
        want.retain(|w| *w != tile);
        let want = sorted(want);
        assert_eq!(want.len(), 39);
        assert_eq!(sorted(t.stale()), want);
        assert_eq!(t.state(tile).0, SunTileState::NeverComputed);

        // A level tile's absent mark is part of its version: equal tops and mark leave it
        // computed; clearing the mark alone resets it to never computed.
        t.drain(Some(&k), eye, |_, _| {});
        let level_tile = SunTile {
            layer: 1,
            col: [10, 5],
        };
        assert!(t.written_marked(level_tile, &held, true));
        t.drain(Some(&k), eye, |_, _| {});
        assert!(!t.written_marked(level_tile, &held, true));
        t.mark(Some(&k));
        assert!(t.stale().is_empty());
        assert_eq!(t.state(level_tile).0, SunTileState::Computed);
        assert!(t.written_marked(level_tile, &held, false));
        t.mark(Some(&k));
        assert_eq!(t.state(level_tile).0, SunTileState::NeverComputed);
        assert!(!t.stale().contains(&level_tile));
        let c = t.causes();
        assert_eq!((c.writes[1], c.writes_same[1]), (3, 1));
    }

    /// Plan 0141 Phase 2: the hit pass's walk flag. Unplaced books hold none; placed, every
    /// slot is never computed; drained, none is, and the stale tiles of a turn keep it clear. A
    /// placement that scrolls level 3 one column sets it again, held or not, until a drain
    /// stamps the scrolled column.
    #[test]
    fn the_walk_flag_holds_while_a_slot_is_never_computed() {
        let k = key(0.0);
        let eye = [0.0; 2];
        let mut t = SunTerms::new([51, 51], 47);
        assert!(!t.any_never_computed(), "nothing placed");
        t.place(NEAR, [-25, -25]);
        for layer in 1..=3 {
            t.place(layer, [-23, -23]);
        }
        assert!(t.any_never_computed());
        t.drain(Some(&k), eye, |_, _| {});
        assert!(!t.any_never_computed(), "every slot stamped");
        t.mark(Some(&key(3.1)));
        assert_eq!(t.stale().len(), 51 * 51 + 3 * 2209);
        assert!(!t.any_never_computed(), "stale is not never computed");

        t.hold(true);
        t.place(3, [-22, -23]);
        assert!(t.any_never_computed(), "the scrolled column, held");
        assert_eq!(
            t.drain(Some(&k), eye, |_, _| {}),
            0,
            "held: nothing computed"
        );
        assert!(t.any_never_computed(), "still held");
        let mut down = key(0.0);
        down.dir[2] = -0.1;
        t.hold(false);
        assert_eq!(t.drain(Some(&down), eye, |_, _| {}), 0, "the sun down");
        assert!(t.any_never_computed(), "whatever the key");
        t.drain(Some(&k), eye, |_, _| {});
        assert!(!t.any_never_computed(), "the scrolled column stamped");
    }

    /// Plan 0153 Phase 4b: `reset_far` clears stamps, versions and stale bits across clip layers
    /// `1..=3` so `any_never_computed()` becomes true immediately, `written_marked()` returns
    /// `true` for re-uploaded identical tops and stales down-sun near tiles, and dropping to 0
    /// levels unplaces all far layers while invalidating near tiles.
    #[test]
    fn reset_far_clears_far_layers_and_forces_rewrite_on_identical_tops() {
        let k = key(0.0);
        let eye = [0.0; 2];
        let mut t = SunTerms::new([7, 7], 5);
        t.place(NEAR, [-3, -3]);
        for layer in 1..=3 {
            t.place(layer, [-2, -2]);
        }
        let tile = SunTile {
            layer: 1,
            col: [1, 0],
        };
        let held = tops(0, 500);
        assert!(t.written_marked(tile, &held, false));
        t.drain(Some(&k), eye, |_, _| {});
        assert!(!t.any_never_computed());
        assert!(t.stale().is_empty());
        assert!(!t.written_marked(tile, &held, false));

        // 3 -> 2 transition: layers 1..=2 stay placed and uncomputed, layer 3 unplaced, near stale.
        t.reset_far(2);
        assert!(t.any_never_computed(), "active placed layers uncomputed");
        assert_eq!(t.uncomputed(), 2 * 25);
        assert_eq!(t.window(3), None, "inactive level 3 unplaced");
        assert_eq!(t.state(tile).0, SunTileState::NeverComputed);
        assert_eq!(t.stale().len(), 49, "all near tiles invalidated");
        assert!(
            t.written_marked(tile, &held, false),
            "re-uploaded identical tops must not be skipped after reset_far"
        );
        t.drain(Some(&k), eye, |_, _| {});
        assert!(!t.any_never_computed());

        // 2 -> 0 transition: all far layers unplaced, no far tiles left uncomputed, near stale.
        t.reset_far(0);
        assert!(!t.any_never_computed());
        assert_eq!(t.uncomputed(), 0);
        for layer in 1..=3 {
            assert_eq!(t.window(layer), None);
        }
        assert_eq!(t.stale().len(), 49);
    }
}
