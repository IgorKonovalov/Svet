//! Static prefiltered far-normal tile tracking (ADR-0122, Plan 0156 Phase 3).
//!
//! Tracks clip-level (`1..=3`) column tiles whose prefiltered surface normals (`level_store` +
//! `level_store_mips`, `Rg32Uint`) need recomputing after chunk arrival or geometry edits. Purely
//! geometric and sun-invariant: moving the sun never stales or dispatches any tile.

use std::collections::BTreeSet;

use super::columns::COLUMN_NONE;

/// Tiles the far-normal pass computes at most per frame.
pub(crate) const FAR_SUN_TILES: usize = 128;

/// Clip levels tracked (`1..=5`, stored at indices `0..5`).
const LAYERS: usize = svet_world::lod::CLIP_LEVELS as usize;

/// One clip-level tile: `layer` in `1..=3` and its column in clip chunks of that layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SunTile {
    pub(crate) layer: u8,
    pub(crate) col: [i32; 2],
}

/// A tile's edge in voxels in `layer`: `64 << layer`.
pub(crate) fn tile_span(layer: u8) -> i32 {
    64 << layer
}

/// One clip layer's geometric tile state, one slot per tile of its wrapped window.
struct Layer {
    tiles: [i32; 2],
    min: Option<[i32; 2]>,
    computed: Vec<u64>,
    stale: Vec<u64>,
    highs: Vec<i32>,
    causes: Vec<u8>,
    versions: Vec<u64>,
}

impl Layer {
    fn new(tiles: [i32; 2]) -> Self {
        let n = (tiles[0].max(0) * tiles[1].max(0)) as usize;
        let words = n.div_ceil(64);
        Self {
            tiles,
            min: None,
            computed: vec![0; words],
            stale: vec![0; words],
            highs: vec![COLUMN_NONE; n],
            causes: vec![0; n],
            versions: vec![0; n],
        }
    }

    fn slot(&self, c: [i32; 2]) -> usize {
        let t = self.tiles;
        (c[0].rem_euclid(t[0]) + t[0] * c[1].rem_euclid(t[1])) as usize
    }

    fn col_at(&self, min: [i32; 2], i: usize) -> [i32; 2] {
        let t = self.tiles;
        let s = [i as i32 % t[0], i as i32 / t[0]];
        [0, 1].map(|a| min[a] + (s[a] - min[a]).rem_euclid(t[a]))
    }

    fn resident(&self, c: [i32; 2]) -> Option<usize> {
        let min = self.min?;
        (0..2)
            .all(|a| (0..self.tiles[a]).contains(&(c[a] - min[a])))
            .then(|| self.slot(c))
    }

    fn is_computed(&self, i: usize) -> bool {
        (self.computed[i / 64] >> (i % 64)) & 1 == 1
    }

    fn set_computed(&mut self, i: usize, on: bool) {
        let bit = 1u64 << (i % 64);
        if on {
            self.computed[i / 64] |= bit;
        } else {
            self.computed[i / 64] &= !bit;
        }
    }

    fn is_stale(&self, i: usize) -> bool {
        (self.stale[i / 64] >> (i % 64)) & 1 == 1
    }

    fn set_stale(&mut self, i: usize, on: bool) {
        let bit = 1u64 << (i % 64);
        if on {
            self.stale[i / 64] |= bit;
        } else {
            self.stale[i / 64] &= !bit;
        }
    }

    fn flag(&mut self, i: usize, cause: u8) {
        self.set_stale(i, true);
        self.causes[i] |= cause;
    }

    fn forget(&mut self, i: usize) {
        self.set_computed(i, false);
        self.set_stale(i, false);
        self.highs[i] = COLUMN_NONE;
        self.causes[i] = 0;
        self.versions[i] = 0;
    }
}

/// Counts of what caused far-normal tiles to compute over the mirror's life (`debug::sun_term_causes`).
/// Index 0 (legacy near layer) and `strip`/`turn` remain zero under ADR-0122.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SunTermCauses {
    /// Column-tile writes to the mirror per layer group (`[near, far]`).
    pub writes: [u64; 2],
    /// Column-tile writes whose heights were unchanged (`[near, far]`).
    pub writes_same: [u64; 2],
    /// Tiles computed for the first time (`[near, far]`).
    pub fresh: [u64; 2],
    /// Tiles recomputed because their own column tile changed (`[changed, unchanged]`).
    pub own: [[u64; 2]; 2],
    /// Legacy sun-strip recomputes (always zero under ADR-0122).
    pub strip: [[u64; 2]; 2],
    /// Legacy sun-turn recomputes (always zero under ADR-0122).
    pub turn: [u64; 2],
    /// Explicit full-invalidate recomputes (`[near, far]`).
    pub invalidate: [u64; 2],
}

/// A clip-level tile's state in the far-normal books (`debug::sun_term_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunTileState {
    /// Column tile is not resident in this clip layer.
    Absent,
    /// Resident tile has not been computed yet.
    NeverComputed,
    /// Resident tile was computed earlier and later dirtied by a geometry change.
    Stale,
    /// Resident tile is up to date.
    Computed,
}

const CAUSE_OWN: u8 = 1;
const CAUSE_INVALIDATE: u8 = 2;

/// Geometric dirty set over clip levels `1..=3` for static prefiltered far normals.
pub(crate) struct SunTerms {
    layers: [Layer; LAYERS],
    pending: BTreeSet<SunTile>,
    causes: SunTermCauses,
    held: bool,
}

impl SunTerms {
    /// Books for clip level windows of `level_edge` clip chunks an edge (0 with no far field).
    pub(crate) fn new(level_edge: i32) -> Self {
        let e = [level_edge; 2];
        Self {
            layers: std::array::from_fn(|_| Layer::new(e)),
            pending: BTreeSet::new(),
            causes: SunTermCauses::default(),
            held: false,
        }
    }

    fn layer_idx(layer: u8) -> Option<usize> {
        layer
            .checked_sub(1)
            .map(usize::from)
            .filter(|&i| i < LAYERS)
    }

    pub(crate) fn hold(&mut self, on: bool) {
        self.held = on;
    }

    /// Places clip `layer` (`1..=3`) at `min`, forgetting any slot that moved to a new column.
    pub(crate) fn place(&mut self, layer: u8, min: [i32; 2]) {
        let Some(idx) = Self::layer_idx(layer) else {
            return;
        };
        let l = &mut self.layers[idx];
        let old = l.min.replace(min);
        for i in 0..l.versions.len() {
            if old.is_none_or(|o| l.col_at(o, i) != l.col_at(min, i)) {
                l.forget(i);
            }
        }
    }

    /// Records a write of clip tile `tile`'s precomputed `(texels_version, high)` from
    /// [`super::columns::LevelColumnCache`]. Returns `true` when the tile's version changed so
    /// the caller clears its normal texels until recomputed.
    pub(crate) fn written_marked_version(
        &mut self,
        tile: SunTile,
        texels_version: u64,
        high: i32,
        marked: bool,
    ) -> bool {
        let Some(idx) = Self::layer_idx(tile.layer) else {
            return false;
        };
        let l = &mut self.layers[idx];
        let Some(i) = l.resident(tile.col) else {
            return false;
        };
        let v = if marked {
            (texels_version ^ 0x9E37_79B9_7F4A_7C15).max(1)
        } else {
            texels_version
        };
        self.causes.writes[1] += 1;
        if l.versions[i] == v {
            self.causes.writes_same[1] += 1;
            return false;
        }
        l.versions[i] = v;
        l.highs[i] = high;
        l.set_computed(i, false);
        l.set_stale(i, false);
        l.causes[i] = 0;
        self.pending.insert(tile);
        true
    }

    /// Marks the 3 x 3 neighbourhood of every written clip tile stale for gradient recomputation.
    fn mark(&mut self) {
        for tile in std::mem::take(&mut self.pending) {
            let Some(idx) = Self::layer_idx(tile.layer) else {
                continue;
            };
            let l = &mut self.layers[idx];
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(i) = l.resident([tile.col[0] + dx, tile.col[1] + dy]) {
                        l.flag(i, CAUSE_OWN);
                    }
                }
            }
        }
    }

    /// Resets clip-level books (`1..=3`) when `GpuWorld::set_far` drops or reallocates far storage.
    pub(crate) fn reset_far(&mut self, levels: u8) {
        for (idx, l) in self.layers.iter_mut().enumerate() {
            for i in 0..l.versions.len() {
                l.forget(i);
            }
            if idx + 1 > usize::from(levels) {
                l.min = None;
            }
        }
        self.pending.clear();
    }

    /// The clip tiles due for static far-normal generation, at most [`FAR_SUN_TILES`], nearest
    /// to `eye` first. Sun-invariant: independent of sun direction or elevation.
    pub(crate) fn due(&mut self, eye: [f64; 2]) -> Vec<SunTile> {
        self.mark();
        if self.held {
            return Vec::new();
        }
        let mut due: Vec<(bool, u64, SunTile)> = Vec::new();
        for (idx, l) in self.layers.iter().enumerate() {
            let Some(min) = l.min else {
                continue;
            };
            let layer = (idx + 1) as u8;
            let s = f64::from(tile_span(layer));
            let n = l.versions.len();
            for (w_idx, (&comp, &st)) in l.computed.iter().zip(&l.stale).enumerate() {
                let base = w_idx * 64;
                if base >= n {
                    break;
                }
                let rem = n - base;
                let valid_mask = if rem >= 64 {
                    u64::MAX
                } else {
                    (1u64 << rem) - 1
                };
                let mut dirty = (!comp | st) & valid_mask;
                while dirty != 0 {
                    let bit = dirty.trailing_zeros() as usize;
                    dirty &= dirty - 1;
                    let i = base + bit;
                    let fresh = (comp >> bit) & 1 == 0;
                    let col = l.col_at(min, i);
                    let d = [0, 1].map(|a| (f64::from(col[a]) + 0.5) * s - eye[a]);
                    let dist2 = d[0] * d[0] + d[1] * d[1];
                    due.push((!fresh, dist2.to_bits(), SunTile { layer, col }));
                }
            }
        }
        if due.len() > FAR_SUN_TILES {
            due.select_nth_unstable(FAR_SUN_TILES);
            due.truncate(FAR_SUN_TILES);
        }
        due.sort_unstable();
        due.into_iter().map(|d| d.2).collect()
    }

    /// Marks `tiles` as computed and clears their stale bits.
    pub(crate) fn stamp(&mut self, tiles: &[SunTile]) {
        let c = &mut self.causes;
        for t in tiles {
            let Some(idx) = Self::layer_idx(t.layer) else {
                continue;
            };
            let l = &mut self.layers[idx];
            if let Some(i) = l.resident(t.col) {
                let fresh = !l.is_computed(i);
                let bits = if fresh { 0 } else { l.causes[i] };
                c.fresh[1] += u64::from(fresh);
                c.own[1][1] += u64::from(bits & CAUSE_OWN != 0);
                c.invalidate[1] += u64::from(bits & CAUSE_INVALIDATE != 0);
                l.set_computed(i, true);
                l.set_stale(i, false);
                l.causes[i] = 0;
            }
        }
    }

    pub(crate) fn causes(&self) -> SunTermCauses {
        self.causes
    }

    /// Drains every due clip-level far-normal tile in batches of at most [`FAR_SUN_TILES`].
    pub(crate) fn drain(&mut self, eye: [f64; 2], mut compute: impl FnMut(&[SunTile])) -> usize {
        let mut n = 0;
        loop {
            let tiles = self.due(eye);
            if tiles.is_empty() {
                return n;
            }
            compute(&tiles);
            self.stamp(&tiles);
            n += tiles.len();
        }
    }

    pub(crate) fn stale(&self) -> Vec<SunTile> {
        let mut out = Vec::new();
        for (idx, l) in self.layers.iter().enumerate() {
            let Some(min) = l.min else {
                continue;
            };
            let layer = (idx + 1) as u8;
            let n = l.versions.len();
            for (w_idx, (&comp, &st)) in l.computed.iter().zip(&l.stale).enumerate() {
                let base = w_idx * 64;
                if base >= n {
                    break;
                }
                let rem = n - base;
                let valid_mask = if rem >= 64 {
                    u64::MAX
                } else {
                    (1u64 << rem) - 1
                };
                let mut mask = comp & st & valid_mask;
                while mask != 0 {
                    let bit = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    out.push(SunTile {
                        layer,
                        col: l.col_at(min, base + bit),
                    });
                }
            }
        }
        out
    }

    pub(crate) fn state(&self, tile: SunTile) -> (SunTileState, Option<i32>) {
        let Some(idx) = Self::layer_idx(tile.layer) else {
            return (SunTileState::Absent, None);
        };
        let l = &self.layers[idx];
        let Some(i) = l.resident(tile.col) else {
            return (SunTileState::Absent, None);
        };
        let state = if !l.is_computed(i) {
            SunTileState::NeverComputed
        } else if l.is_stale(i) {
            SunTileState::Stale
        } else {
            SunTileState::Computed
        };
        (state, (l.highs[i] != COLUMN_NONE).then_some(l.highs[i]))
    }

    pub(crate) fn window(&self, layer: u8) -> Option<([i32; 2], [i32; 2])> {
        let idx = Self::layer_idx(layer)?;
        let l = &self.layers[idx];
        l.min.map(|m| (m, l.tiles))
    }

    pub(crate) fn uncomputed(&self) -> usize {
        self.layers
            .iter()
            .filter(|l| l.min.is_some())
            .map(|l| (0..l.versions.len()).filter(|&i| !l.is_computed(i)).count())
            .sum()
    }

    pub(crate) fn bytes(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.computed.len() * 8 + l.stale.len() * 8 + l.highs.len() * 4)
            .sum()
    }
}
