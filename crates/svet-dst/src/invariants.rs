//! The checks, each over a whole-world snapshot taken before and after an op, so nothing an op
//! changes can hide outside the box it reports.

use std::collections::{BTreeMap, VecDeque};
use std::sync::PoisonError;

use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, CellCoord, ChunkCoord, CoarseCell, CoarseGrid, MaterialId,
    MaterialTable, Mode, SupportSettings, VoxelCoord, layout::BRICK_VOXELS, layout::CHUNK_BRICKS,
    layout::CHUNK_EDGE_BRICKS, layout::brick_of_slot,
};

use crate::report::Invariant;
use crate::scenario::{EXTENT_MAX, EXTENT_MIN};

/// A failed check: the invariant and what differed.
pub type Check = Result<(), (Invariant, String)>;

/// Chunks per axis of the world.
const SIDE: i32 = EXTENT_MAX[0] - EXTENT_MIN[0];
/// Cells (bricks) per axis of the world.
const CELLS: i32 = SIDE * CHUNK_EDGE_BRICKS;
const CHUNK_VOXELS: usize = CHUNK_BRICKS * BRICK_VOXELS;

/// The world's chunks in snapshot order: x fastest, then y, then z.
pub fn chunks() -> impl Iterator<Item = ChunkCoord> {
    (0..SIDE.pow(3)).map(|i| {
        ChunkCoord([i % SIDE, i / SIDE % SIDE, i / (SIDE * SIDE)].map(|v| v + EXTENT_MIN[0]))
    })
}

/// Every voxel of the world: chunks in [`chunks`] order, bricks in slot order, voxels in
/// brick index order (x fastest).
#[derive(Clone, PartialEq, Eq)]
pub struct Snapshot {
    voxels: Vec<MaterialId>,
}

impl Snapshot {
    /// Every voxel of `world`, air for a chunk it lacks.
    pub fn take(world: &svet_world::World) -> Self {
        let mut voxels = vec![AIR; chunks().count() * CHUNK_VOXELS];
        let mut buf = [AIR; BRICK_VOXELS];
        for (ci, c) in chunks().enumerate() {
            let Some(chunk) = world.store().get(c) else {
                continue;
            };
            let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
            for (slot, brick) in chunk.bricks().iter().enumerate() {
                brick.decode(&mut buf);
                let at = ci * CHUNK_VOXELS + slot * BRICK_VOXELS;
                voxels[at..at + BRICK_VOXELS].copy_from_slice(&buf);
            }
        }
        Self { voxels }
    }

    /// The index of voxel `v`, `None` outside the world.
    fn index(v: [i32; 3]) -> Option<usize> {
        let c = v.map(|x| x.div_euclid(CHUNK_EDGE) - EXTENT_MIN[0]);
        if c.iter().any(|&x| !(0..SIDE).contains(&x)) {
            return None;
        }
        let l = v.map(|x| x.rem_euclid(CHUNK_EDGE));
        let ci = (c[0] + SIDE * (c[1] + SIDE * c[2])) as usize;
        let b = l.map(|x| x / BRICK_EDGE);
        let slot = (b[0] + CHUNK_EDGE_BRICKS * (b[1] + CHUNK_EDGE_BRICKS * b[2])) as usize;
        let i = l.map(|x| x % BRICK_EDGE);
        let i = (i[0] + BRICK_EDGE * (i[1] + BRICK_EDGE * i[2])) as usize;
        Some(ci * CHUNK_VOXELS + slot * BRICK_VOXELS + i)
    }

    /// The voxel at `v`, `None` outside the world.
    pub fn get(&self, v: [i32; 3]) -> Option<MaterialId> {
        Self::index(v).map(|i| self.voxels[i])
    }

    /// Writes `m` at `v` (inside the world): the planted locality fault.
    pub fn set(&mut self, v: [i32; 3], m: MaterialId) {
        if let Some(i) = Self::index(v) {
            self.voxels[i] = m;
        }
    }

    /// The position of the voxel at `index`.
    fn position(index: usize) -> [i32; 3] {
        let (ci, rest) = (index / CHUNK_VOXELS, index % CHUNK_VOXELS);
        let (slot, i) = (rest / BRICK_VOXELS, rest % BRICK_VOXELS);
        let c = chunks()
            .nth(ci)
            .expect("index inside the world")
            .min_voxel()
            .0;
        let b = brick_of_slot(slot);
        let l = [i % 8, i / 8 % 8, i / 64].map(|x| x as i32);
        [0, 1, 2].map(|k| c[k] + b[k] * BRICK_EDGE + l[k])
    }

    /// Solid voxels of the brick of cell `c`, by material.
    pub fn cell_counts(&self, c: CellCoord, into: &mut BTreeMap<MaterialId, i64>) {
        let Some(i) = Self::index(c.min_voxel().0) else {
            return;
        };
        for &m in &self.voxels[i..i + BRICK_VOXELS] {
            if m != AIR {
                *into.entry(m).or_default() += 1;
            }
        }
    }
}

/// One voxel an op changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// The voxel's coordinate.
    pub at: [i32; 3],
    /// Its material before the op.
    pub old: MaterialId,
    /// Its material after the op.
    pub new: MaterialId,
}

/// The voxels that differ between `before` and `after`, in snapshot order.
pub fn diff(before: &Snapshot, after: &Snapshot) -> Vec<Change> {
    let mut out = Vec::new();
    let pairs = before
        .voxels
        .chunks_exact(BRICK_VOXELS)
        .zip(after.voxels.chunks_exact(BRICK_VOXELS));
    for (b, (x, y)) in pairs.enumerate() {
        if x == y {
            continue;
        }
        for (i, (&old, &new)) in x.iter().zip(y).enumerate() {
            if old != new {
                let at = Snapshot::position(b * BRICK_VOXELS + i);
                out.push(Change { at, old, new });
            }
        }
    }
    out
}

pub(crate) fn v3(v: [i32; 3]) -> String {
    format!("({},{},{})", v[0], v[1], v[2])
}

fn fail(inv: Invariant, detail: String) -> Check {
    Err((inv, detail))
}

/// Every change inside `aabb` and in a chunk of `touched`, which is strictly ascending.
pub fn locality(
    diff: &[Change],
    touched: &[ChunkCoord],
    aabb: Option<(VoxelCoord, VoxelCoord)>,
) -> Check {
    if let Some(w) = touched.windows(2).find(|w| w[0] >= w[1]) {
        let (a, b) = (v3(w[0].0), v3(w[1].0));
        return fail(
            Invariant::Locality,
            format!("touched not ascending: {a} {b}"),
        );
    }
    for ch in diff {
        let what = format!("voxel {} changed {}->{}", v3(ch.at), ch.old, ch.new);
        let Some((lo, hi)) = aabb else {
            return fail(Invariant::Locality, format!("{what}, no bounds reported"));
        };
        if (0..3).any(|k| ch.at[k] < lo.0[k] || ch.at[k] > hi.0[k]) {
            let b = format!("{}..={}", v3(lo.0), v3(hi.0));
            return fail(
                Invariant::Locality,
                format!("{what} outside the bounds {b}"),
            );
        }
        let c = VoxelCoord(ch.at).chunk();
        if touched.binary_search(&c).is_err() {
            let c = v3(c.0);
            return fail(
                Invariant::Locality,
                format!("{what} in chunk {c}, not touched"),
            );
        }
    }
    Ok(())
}

/// A refused op changed nothing.
pub fn refusal(diff: &[Change], err: impl std::fmt::Display) -> Check {
    match diff.first() {
        None => Ok(()),
        Some(ch) => fail(
            Invariant::Locality,
            format!("refused ({err}) but voxel {} changed", v3(ch.at)),
        ),
    }
}

/// No voxel of an indestructible material changed.
pub fn indestructible(diff: &[Change], table: &MaterialTable) -> Check {
    match diff.iter().find(|ch| table.is_indestructible(ch.old)) {
        None => Ok(()),
        Some(ch) => fail(
            Invariant::Locality,
            format!(
                "voxel {} of indestructible material {} changed to {}",
                v3(ch.at),
                ch.old,
                ch.new
            ),
        ),
    }
}

/// The changed voxels counted by their old material.
pub fn by_old(diff: &[Change]) -> BTreeMap<MaterialId, i64> {
    let mut out = BTreeMap::new();
    for ch in diff {
        *out.entry(ch.old).or_default() += 1;
    }
    out
}

/// Per material, voxels after minus voxels before.
pub fn net(diff: &[Change]) -> BTreeMap<MaterialId, i64> {
    let mut out: BTreeMap<MaterialId, i64> = BTreeMap::new();
    for ch in diff {
        *out.entry(ch.old).or_default() -= 1;
        *out.entry(ch.new).or_default() += 1;
    }
    out.retain(|_, n| *n != 0);
    out
}

/// A result's counts list: strictly ascending by material, no zero count.
pub fn canonical(what: &str, counts: &[(MaterialId, u32)]) -> Check {
    if let Some(w) = counts.windows(2).find(|w| w[0].0 >= w[1].0) {
        let d = format!("{what} not ascending: {} then {}", w[0].0, w[1].0);
        return fail(Invariant::Counts, d);
    }
    if let Some((m, _)) = counts.iter().find(|(_, n)| *n == 0) {
        return fail(Invariant::Counts, format!("{what} holds material {m} at 0"));
    }
    Ok(())
}

/// `result` (a list of counts) equals `diff` (a map), material by material; the detail names
/// the first material that differs and both counts.
pub fn equal_counts(
    label: &str,
    result: &BTreeMap<MaterialId, i64>,
    diff: &BTreeMap<MaterialId, i64>,
) -> Check {
    let mut keys: Vec<MaterialId> = result.keys().chain(diff.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    for m in keys {
        let (r, d) = (
            result.get(&m).copied().unwrap_or(0),
            diff.get(&m).copied().unwrap_or(0),
        );
        if r != d {
            return fail(
                Invariant::Counts,
                format!("{label}material {m} result {r}, diff {d}"),
            );
        }
    }
    Ok(())
}

/// Per-material counts as a map, for signed arithmetic against a diff.
pub fn to_map(counts: &[(MaterialId, u32)]) -> BTreeMap<MaterialId, i64> {
    counts.iter().map(|&(m, n)| (m, i64::from(n))).collect()
}

/// Every voxel an edit of `mode` changed now holds the mode's material (a carve's air, a
/// fill's material, a replace's `to`), and a replace changed only its `from`.
pub fn targets(diff: &[Change], mode: Mode) -> Check {
    for ch in diff {
        let ok = match mode {
            Mode::Carve => ch.new == AIR,
            Mode::Fill(m) => ch.new == m,
            Mode::Replace { from, to } => ch.old == from && ch.new == to,
        };
        if !ok {
            let d = format!("voxel {} changed {}->{}", v3(ch.at), ch.old, ch.new);
            return fail(Invariant::Counts, d);
        }
    }
    Ok(())
}

/// The index of cell `c` in [`cells`]' order, `None` outside the world.
fn cell_index(c: CellCoord) -> Option<usize> {
    let lo = EXTENT_MIN[0] * CHUNK_EDGE_BRICKS;
    let l = c.0.map(|v| v - lo);
    l.iter()
        .all(|v| (0..CELLS).contains(v))
        .then(|| (l[0] + CELLS * (l[1] + CELLS * l[2])) as usize)
}

fn cell_of_index(i: usize) -> CellCoord {
    let i = i as i32;
    let lo = EXTENT_MIN[0] * CHUNK_EDGE_BRICKS;
    CellCoord([i % CELLS, i / CELLS % CELLS, i / (CELLS * CELLS)].map(|v| v + lo))
}

/// Every cell of the world from its voxels, in [`cell_index`] order.
pub fn cells(world: &svet_world::World) -> Vec<CoarseCell> {
    let mut out = vec![CoarseCell::default(); (CELLS as usize).pow(3)];
    for c in chunks() {
        let Some(chunk) = world.store().get(c) else {
            continue;
        };
        let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
        for (slot, brick) in chunk.bricks().iter().enumerate() {
            let i = cell_index(CellCoord::from(c, slot)).expect("a world chunk's cell");
            out[i] = CoarseCell::of(brick);
        }
    }
    out
}

/// The incremental grid equals the cells rebuilt from the voxels.
pub fn grid_matches(grid: &CoarseGrid, cells: &[CoarseCell]) -> Check {
    for (i, &want) in cells.iter().enumerate() {
        let c = cell_of_index(i);
        let got = grid.cell_at(c);
        if got != Some(want) {
            let d = format!("grid cell {} is {got:?}, the voxels give {want:?}", v3(c.0));
            return fail(Invariant::Support, d);
        }
    }
    Ok(())
}

/// The brute-force support oracle: every load-bearing cell not reached by a flood over
/// load-bearing 6-neighbours from every anchor (a load-bearing cell whose dominant material is
/// indestructible, or, with `boundary_anchors`, on the world's faces), ascending. Outside the
/// world is air.
pub fn unsupported(
    cells: &[CoarseCell],
    table: &MaterialTable,
    params: &SupportSettings,
) -> Vec<CellCoord> {
    let bearing = |i: usize| cells[i].solid >= params.solid_min;
    let mut reached = vec![false; cells.len()];
    let mut queue = VecDeque::new();
    for i in 0..cells.len() {
        let c = cell_of_index(i).0;
        let lo = EXTENT_MIN[0] * CHUNK_EDGE_BRICKS;
        let face = params.boundary_anchors && c.iter().any(|&v| v == lo || v == lo + CELLS - 1);
        if bearing(i) && (face || table.is_indestructible(cells[i].dominant)) {
            reached[i] = true;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let [x, y, z] = cell_of_index(i).0;
        let around = [
            [x - 1, y, z],
            [x + 1, y, z],
            [x, y - 1, z],
            [x, y + 1, z],
            [x, y, z - 1],
            [x, y, z + 1],
        ];
        for n in around {
            if let Some(j) = cell_index(CellCoord(n))
                && !reached[j]
                && bearing(j)
            {
                reached[j] = true;
                queue.push_back(j);
            }
        }
    }
    let mut out: Vec<CellCoord> = (0..cells.len())
        .filter(|&i| bearing(i) && !reached[i])
        .map(cell_of_index)
        .collect();
    // The index order is z-major; a cell list is ascending by (x, y, z).
    out.sort_unstable();
    out
}

/// The query's cells (ascending) equal the brute force's; the detail names the first cell in
/// one and not the other.
pub fn same_cells(query: &[CellCoord], brute: &[CellCoord]) -> Check {
    if let Some(c) = brute.iter().find(|c| query.binary_search(c).is_err()) {
        let d = format!(
            "cell {} unsupported by the brute force, not in the query's regions",
            v3(c.0)
        );
        return fail(Invariant::Support, d);
    }
    if let Some(c) = query.iter().find(|c| brute.binary_search(c).is_err()) {
        let d = format!(
            "cell {} in the query's regions, supported by the brute force",
            v3(c.0)
        );
        return fail(Invariant::Support, d);
    }
    Ok(())
}
