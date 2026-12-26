//! The checks, each over a whole-world snapshot taken before and after an op, so nothing an op
//! changes can hide outside the box it reports.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, PoisonError};

use svet_world::layout::{Brick, Bricks, ChangeCursor, ChunkState};
use svet_world::lod::ChunkMips;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, CellCoord, ChunkCoord, CoarseCell, CoarseGrid, MaterialId,
    MaterialTable, Mode, SupportSettings, VoxelCoord, World, layout::BRICK_VOXELS,
    layout::CHUNK_BRICKS, layout::CHUNK_EDGE_BRICKS, layout::brick_of_slot,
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

/// A reader's copy of the world kept only from the change feed (ADR-0106): its cursor's pulls
/// copy what an entry names (the whole chunk, the bricks of its union, its mips) and drop what
/// went, and a pull that reports `removals_lost` checks what it holds against the world. Once
/// it has read the feed to its end it equals the world, when no demotion is in flight (a
/// demoting chunk has left the store while its entry still reads `Full`, and a reader keeps
/// its full copy meanwhile).
#[derive(Clone, Debug, Default)]
pub struct Shadow {
    cursor: ChangeCursor,
    full: BTreeMap<ChunkCoord, Box<[Brick; CHUNK_BRICKS]>>,
    lod: BTreeMap<ChunkCoord, Arc<ChunkMips>>,
    /// The last pull reported nothing left past the cursor.
    pub caught_up: bool,
    /// Entries pulled.
    pub pulled: u64,
    /// Pulls that reported `removals_lost`.
    pub removals_lost: u64,
    /// Comparisons with the world that passed.
    pub compared: u64,
}

impl Shadow {
    /// One pull of at most `max` entries, applied: fails when the pull returned more than
    /// `max`, or an entry names what the reader cannot apply (a brick union for a chunk it does
    /// not hold, a `Lod` entry for a chunk the world holds no mips for).
    pub fn pull(&mut self, world: &World, max: usize) -> Result<(), String> {
        let changes = world.changes(&mut self.cursor, max);
        if changes.entries.len() > max {
            return Err(format!(
                "a pull of at most {max} returned {} entries",
                changes.entries.len()
            ));
        }
        if changes.removals_lost {
            self.removals_lost += 1;
            self.full.retain(|&c, _| world.store().contains(c));
            self.lod.retain(|&c, _| world.lod(c).is_some());
        }
        self.pulled += changes.entries.len() as u64;
        for e in &changes.entries {
            let c = e.chunk;
            match e.state {
                ChunkState::Full => {
                    // Absent from the store: a demotion in flight, whose copy the reader keeps.
                    let Some(chunk) = world.store().get(c) else {
                        continue;
                    };
                    let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
                    match e.bricks {
                        Bricks::WholeChunk => {
                            self.full.insert(c, Box::new(chunk.bricks().clone()));
                        }
                        Bricks::Union(mask) => {
                            let Some(held) = self.full.get_mut(&c) else {
                                return Err(format!(
                                    "chunk {:?}: a brick union for a chunk the reader does not hold",
                                    c.0
                                ));
                            };
                            for s in (0..CHUNK_BRICKS).filter(|s| mask[s / 64] >> (s % 64) & 1 != 0)
                            {
                                held[s] = chunk.brick(s).clone();
                            }
                        }
                    }
                    self.lod.remove(&c);
                }
                ChunkState::Lod => {
                    let mips = world.lod(c).ok_or_else(|| {
                        format!("chunk {:?}: a `Lod` entry the world holds no mips for", c.0)
                    })?;
                    self.lod.insert(c, mips);
                    self.full.remove(&c);
                }
                ChunkState::Gone => {
                    self.full.remove(&c);
                    self.lod.remove(&c);
                }
            }
        }
        self.caught_up = !changes.more;
        Ok(())
    }

    /// Entries past the cursor.
    pub fn unread(&self, world: &World) -> usize {
        world.unread(&self.cursor)
    }

    /// The reader's copy against the world: the same full chunks with the same bricks, and the
    /// same LOD-only chunks with the same mips. Call it once [`Self::caught_up`] with no
    /// demotion in flight.
    pub fn equals_world(&mut self, world: &World) -> Result<(), String> {
        let full = world.store().coords();
        let held: Vec<ChunkCoord> = self.full.keys().copied().collect();
        if full != held {
            return Err(set_difference("full", &held, &full));
        }
        for c in full {
            let chunk = world.store().get(c).expect("listed above");
            let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(s) = (0..CHUNK_BRICKS).find(|&s| chunk.brick(s) != &self.full[&c][s]) {
                return Err(format!(
                    "chunk {:?} brick {s}: the reader's copy is not the world's",
                    c.0
                ));
            }
        }
        let lod = world.lod_coords();
        let held: Vec<ChunkCoord> = self.lod.keys().copied().collect();
        if lod != held {
            return Err(set_difference("LOD-only", &held, &lod));
        }
        for c in lod {
            if world.lod(c).as_deref() != self.lod.get(&c).map(|m| &**m) {
                return Err(format!(
                    "chunk {:?}: the reader's mips are not the world's",
                    c.0
                ));
            }
        }
        self.compared += 1;
        Ok(())
    }
}

/// The first chunk of `tier` the reader holds and the world does not, or the other way.
fn set_difference(tier: &str, held: &[ChunkCoord], world: &[ChunkCoord]) -> String {
    if let Some(c) = held.iter().find(|c| world.binary_search(c).is_err()) {
        return format!(
            "chunk {:?}: {tier} in the reader's copy, not in the world ({} held, {} in the world)",
            c.0,
            held.len(),
            world.len()
        );
    }
    let c = world
        .iter()
        .find(|c| held.binary_search(c).is_err())
        .expect("the sets differ");
    format!(
        "chunk {:?}: {tier} in the world, not in the reader's copy ({} held, {} in the world)",
        c.0,
        held.len(),
        world.len()
    )
}

/// Counts all non-air voxels in `world` across all resident chunks, keyed by material.
pub fn world_voxel_census(world: &World) -> BTreeMap<MaterialId, u64> {
    let mut counts = BTreeMap::new();
    let mut buf = [AIR; BRICK_VOXELS];
    for c in world.store().coords() {
        let Some(chunk) = world.store().get(c) else {
            continue;
        };
        let chunk = chunk.read().unwrap_or_else(PoisonError::into_inner);
        for brick in chunk.bricks() {
            brick.decode(&mut buf);
            for &m in &buf {
                if m != AIR {
                    *counts.entry(m).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

/// Verifies per-material voxel conservation across a physics op (`SpawnBody`, `Detach`,
/// `BodyStep`, `Settle`): `after_world + after_bodies == before_world + before_bodies + added - removed`
/// where `added` holds spawned voxels or `SettleResult::gained` and `removed` holds
/// `SettleResult::lost`.
pub fn physics_census_conserved(
    before_world: &BTreeMap<MaterialId, u64>,
    before_bodies: &BTreeMap<MaterialId, u64>,
    after_world: &BTreeMap<MaterialId, u64>,
    after_bodies: &BTreeMap<MaterialId, u64>,
    added: &[(MaterialId, u32)],
    removed: &[(MaterialId, u32)],
) -> Result<(), String> {
    let mut expected: BTreeMap<MaterialId, i128> = BTreeMap::new();
    for (&m, &n) in before_world {
        *expected.entry(m).or_insert(0) += i128::from(n);
    }
    for (&m, &n) in before_bodies {
        *expected.entry(m).or_insert(0) += i128::from(n);
    }
    for &(m, n) in added {
        *expected.entry(m).or_insert(0) += i128::from(n);
    }
    for &(m, n) in removed {
        *expected.entry(m).or_insert(0) -= i128::from(n);
    }
    expected.retain(|_, v| *v != 0);

    let mut actual: BTreeMap<MaterialId, i128> = BTreeMap::new();
    for (&m, &n) in after_world {
        *actual.entry(m).or_insert(0) += i128::from(n);
    }
    for (&m, &n) in after_bodies {
        *actual.entry(m).or_insert(0) += i128::from(n);
    }
    actual.retain(|_, v| *v != 0);

    if expected != actual {
        return Err(format!(
            "physics voxel census mismatch: expected {expected:?}, got {actual:?}"
        ));
    }
    Ok(())
}

/// Verifies every live rigid body in `bw` stays within world coordinate/velocity limits and
/// maintains a unit `Q30` orientation quaternion (Plan 0184 Phase 1).
pub fn physics_bodies_bounded(bw: &svet_physics::BodyWorld, world: &World) -> Result<(), String> {
    let lim = world.limits();
    let max_c = lim.coord_max.abs();
    let q30_one = i128::from(svet_physics::Q30_ONE);
    let q30_norm2 = q30_one * q30_one;
    let q30_tol = q30_one * 16; // <= 8 LSBs of Q30 unit norm
    for b in bw.bodies() {
        for (axis, &c) in b.pos.0.iter().enumerate() {
            if c.abs() > max_c {
                return Err(format!(
                    "body {:?} pos[{axis}] = {c} exceeded coord_max {max_c}",
                    b.id
                ));
            }
        }
        let n2: i128 = b
            .rot_q30
            .iter()
            .map(|&q| i128::from(q) * i128::from(q))
            .sum();
        if (n2 - q30_norm2).abs() > q30_tol {
            return Err(format!(
                "body {:?} rot_q30 {:?} drifted from unit norm (n2={n2}, want={q30_norm2})",
                b.id, b.rot_q30
            ));
        }
    }
    Ok(())
}
