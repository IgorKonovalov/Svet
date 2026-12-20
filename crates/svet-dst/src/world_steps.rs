//! The runner for world steps: each op goes through [`Op::apply`], into the op log, and
//! through the checks against a snapshot of the whole world before and after it.

use std::collections::BTreeMap;
use std::mem;

use svet_world::hash::mix64;
use svet_world::{
    AIR, Anchors, BRICK_EDGE, CellChange, CellCoord, ChunkCoord, CoarseGrid, EditError, InputLog,
    LogFile, MaterialId, Op, OpLog, OpResult, PrefabRegistry, Region, SupportSettings, VoxelCoord,
    World, WorldSource, WorldWriter, find_unsupported, layout::Chunk,
};

use crate::invariants::{
    self, Change, Check, Snapshot, by_old, canonical, diff, equal_counts, indestructible, locality,
    net, refusal, same_cells, targets, to_map, unsupported, v3,
};
use crate::report::{Invariant, Plant};
use crate::scenario::{SOURCE_VERSION, Step, VOXEL_HI, VOXEL_LO, WorldSpec};

/// The support query's parameters: the cap is above the world's 4 096 cells, so no flood
/// gives up.
pub const PARAMS: SupportSettings = SupportSettings {
    solid_min: 64,
    max_region: 8192,
    boundary_anchors: true,
};

/// Rounds of query and resolution per collapse step; the last one removes what is left.
const ROUNDS: u64 = 6;
/// The rubble material of piles and removals.
const RUBBLE: MaterialId = 2;

/// A spec's generated world, kept so each run (and each shrink trial) starts from a copy
/// instead of generating it again; with the grid, the snapshot and the start check over it.
pub struct Start {
    /// The spec the world was generated from.
    pub spec: WorldSpec,
    chunks: Vec<(ChunkCoord, Chunk)>,
    grid: CoarseGrid,
    snap: Snapshot,
    check: Check,
    prefabs: PrefabRegistry,
    ids: Vec<u64>,
}

/// A source that hands out copies of generated chunks.
struct Copies<'a>(&'a [(ChunkCoord, Chunk)]);

impl WorldSource for Copies<'_> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        if let Some((_, c)) = self.0.iter().find(|(at, _)| *at == coord) {
            out.clone_from(c);
        }
    }
}

impl Start {
    /// Generates `spec`'s world and checks its grid and support.
    pub fn new(spec: WorldSpec) -> Self {
        let world = spec.build();
        let chunks = world
            .store()
            .coords()
            .into_iter()
            .filter_map(|c| {
                let chunk = world.store().get(c)?;
                let chunk = chunk
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                Some((c, chunk.clone()))
            })
            .collect();
        let grid = CoarseGrid::build(&world);
        let snap = Snapshot::take(&world);
        let cells = invariants::cells(&world);
        let check = invariants::grid_matches(&grid, &cells).and_then(|()| {
            let brute = unsupported(&cells, &world.materials(), &PARAMS);
            same_cells(&[], &brute)
        });
        let (prefabs, ids) = spec.registry();
        Self {
            spec,
            chunks,
            grid,
            snap,
            check,
            prefabs,
            ids,
        }
    }

    /// The generated world's grid and support, before any step.
    pub fn check(&self) -> Check {
        self.check.clone()
    }

    /// The scenario's prefabs registered by content id, and the ids in index order.
    pub fn registry(&self) -> (&PrefabRegistry, &[u64]) {
        (&self.prefabs, &self.ids)
    }

    /// The scenario's prefabs, in index order.
    pub fn prefabs(&self) -> Vec<std::sync::Arc<svet_world::Prefab>> {
        self.spec.prefabs()
    }

    /// A fresh copy of the generated world, voxel for voxel.
    pub fn world(&self) -> World {
        World::generate_with_threads(
            self.spec.extent(),
            &Copies(&self.chunks),
            &svet_net::test_logic::test_table(),
            1,
        )
    }
}

/// When a planted fault fires: at the first step from `From`'s on where its check has input
/// (a seed's run), or only at step `At` (a scenario carrying the plant on one of its steps,
/// so the plant follows that step through a shrink). Steps count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// Fires at the first step from this one on where the check has input.
    From(Plant, usize),
    /// Fires at this step only.
    At(Plant, usize),
}

/// A world, its grid and log, and the state of the checks.
pub struct Runner {
    /// The spec the world was generated from.
    pub spec: WorldSpec,
    /// The writer of the world the steps run on.
    writer: WorldWriter,
    grid: CoarseGrid,
    prefabs: PrefabRegistry,
    ids: Vec<u64>,
    /// Every op run, refused ones included, by step.
    pub log: OpLog,
    /// Each op's result, in log order.
    pub results: Vec<Result<OpResult, EditError>>,
    snap: Snapshot,
    /// Cells the grid reported changed since the last collapse step.
    pending: Vec<CellChange>,
    /// The planted fault until it fires once.
    plant: Option<Arm>,
    /// The step the plant fired at.
    pub fired: Option<usize>,
    /// The step being run, from 1; 0 before the first.
    pub step: usize,
}

impl Runner {
    /// The world the steps run on.
    pub fn world(&self) -> &World {
        self.writer.world()
    }

    /// A runner on a copy of `start`'s world, with `plant` armed.
    pub fn new(start: &Start, plant: Option<Arm>) -> Self {
        Self {
            spec: start.spec,
            writer: start.world().into_writer().0,
            grid: start.grid.clone(),
            prefabs: start.prefabs.clone(),
            ids: start.ids.clone(),
            log: OpLog::new(),
            results: Vec::new(),
            snap: start.snap.clone(),
            pending: Vec::new(),
            plant,
            fired: None,
            step: 0,
        }
    }

    /// Whether `plant` fires now; it fires once.
    fn fire(&mut self, plant: Plant) -> bool {
        let armed = match self.plant {
            Some(Arm::From(p, from)) => p == plant && self.step >= from,
            Some(Arm::At(p, at)) => p == plant && self.step == at,
            None => false,
        };
        if armed {
            self.plant = None;
            self.fired = Some(self.step);
        }
        armed
    }

    /// Runs step `self.step` and returns its line's summary.
    pub fn run(&mut self, step: &Step) -> Result<String, (Invariant, String)> {
        match *step {
            Step::Edit { .. } => {
                let op = step.edit_op(self.writer.world()).expect("an edit step");
                let r = self.apply(Op::Edit(op))?;
                Ok(summary(&r))
            }
            Step::Stamp { prefab, rot, at } => {
                let op = Op::Stamp {
                    prefab: self.ids[usize::from(prefab)],
                    origin: VoxelCoord(at),
                    rot,
                };
                let r = self.apply(op)?;
                Ok(summary(&r))
            }
            Step::Collapse(choice) => self.collapse(choice),
            Step::Input { .. } | Step::Submit(_) | Step::Tick | Step::Move(_) | Step::Fault(_) => {
                panic!("a net step ({step}) in a world scenario")
            }
        }
    }

    /// Applies `op`, logs it and its result, and checks it.
    fn apply(&mut self, op: Op) -> Result<Result<OpResult, EditError>, (Invariant, String)> {
        let r = op.apply(&mut self.writer, &self.prefabs);
        self.log.push(self.step as u64, op.clone());
        self.results.push(r.clone());
        let after = Snapshot::take(self.writer.world());
        let before = mem::replace(&mut self.snap, after);
        let mut d = diff(&before, &self.snap);
        match &r {
            Err(e) => refusal(&d, e)?,
            Ok(res) => {
                let er = res.edit_result();
                if let Some((lo, hi)) = er.aabb
                    && self.fire(Plant::Locality)
                {
                    d.push(outside(&before, lo.0, hi.0));
                }
                locality(&d, &er.touched, er.aabb)?;
                self.check_op(&op, res, &d, &before)?;
                let changes = self.grid.update(self.writer.world(), &er);
                self.pending.extend(changes);
            }
        }
        Ok(r)
    }

    /// The counts each kind of op owes, against the diff.
    fn check_op(&mut self, op: &Op, res: &OpResult, d: &[Change], before: &Snapshot) -> Check {
        let table = self.writer.world().materials().clone();
        match (op, res) {
            (Op::Edit(e), OpResult::Edit(r)) => {
                canonical("changed_from", &r.changed_from)?;
                let mut counts = to_map(&r.changed_from);
                if let Some(n) = counts.values_mut().next()
                    && self.fire(Plant::Counts)
                {
                    *n += 1;
                }
                equal_counts("", &counts, &by_old(d))?;
                targets(d, e.mode)?;
                if e.mode == svet_world::Mode::Carve {
                    indestructible(d, &table)?;
                }
                Ok(())
            }
            (Op::Stamp { .. }, OpResult::Edit(r)) => {
                canonical("changed_from", &r.changed_from)?;
                equal_counts("", &to_map(&r.changed_from), &by_old(d))
            }
            (Op::Drop { cells, .. }, OpResult::Drop(r)) => {
                canonical("moved", &r.moved)?;
                canonical("crushed", &r.crushed)?;
                if let Some((m, _)) = r.crushed.iter().find(|(m, _)| table.is_indestructible(*m)) {
                    let d = format!("a drop crushed indestructible material {m}");
                    return Err((Invariant::Locality, d));
                }
                if r.dropped > 0 {
                    let held = held(before, cells, |_| true);
                    equal_counts("moved ", &to_map(&r.moved), &held)?;
                }
                let lost = to_map(&r.crushed).into_iter().map(|(m, n)| (m, -n));
                equal_counts("net ", &solid(lost.collect()), &solid(net(d)))
            }
            (Op::Remove { cells, rubble, .. }, OpResult::Remove(r)) => {
                canonical("removed", &r.removed)?;
                indestructible(d, &table)?;
                let held = held(before, cells, |m| !table.is_indestructible(m));
                equal_counts("removed ", &to_map(&r.removed), &held)?;
                let mut want: BTreeMap<MaterialId, i64> = to_map(&r.removed)
                    .into_iter()
                    .map(|(m, n)| (m, -n))
                    .collect();
                *want.entry(*rubble).or_default() += i64::from(r.placed);
                equal_counts("net ", &solid(want), &solid(net(d)))
            }
            (Op::Pile { rubble, .. }, OpResult::Pile(r)) => {
                let want = [(AIR, i64::from(r.placed))].into_iter().filter(|p| p.1 > 0);
                equal_counts("", &want.collect(), &by_old(d))?;
                targets(d, svet_world::Mode::Fill(*rubble))
            }
            _ => Err((Invariant::Counts, format!("op {op:?} gave {res:?}"))),
        }
    }

    /// The support query over the pending changes, compared with the brute force, and each
    /// region resolved, for up to [`ROUNDS`] rounds; then no unsupported cell may be left.
    fn collapse(&mut self, choice: u64) -> Result<String, (Invariant, String)> {
        let (mut n_regions, ops) = (0, self.log.len());
        for round in 0..ROUNDS {
            let cells = invariants::cells(self.writer.world());
            invariants::grid_matches(&self.grid, &cells)?;
            let changes = mem::take(&mut self.pending);
            let regions = find_unsupported(
                self.writer.world(),
                &self.grid,
                &PARAMS,
                &Anchors::default(),
                &changes.iter().map(|c| c.cell()).collect::<Vec<_>>(),
            );
            let mut q: Vec<CellCoord> = regions.iter().flat_map(|r| r.cells.clone()).collect();
            q.sort_unstable();
            if !q.is_empty() && self.fire(Plant::Support) {
                q.pop();
            }
            let brute = unsupported(&cells, &self.writer.world().materials(), &PARAMS);
            same_cells(&q, &brute)?;
            if regions.is_empty() {
                break;
            }
            n_regions += regions.len();
            // The query only floods from changed cells: a region an op left in place (a drop
            // blocked by load-free solid under it, a refusal) changed nothing, so its cells are
            // candidates again next round.
            self.pending
                .extend(regions.iter().flat_map(|r| &r.cells).map(|&c| {
                    let (chunk, slot) = c.split();
                    let cell = self.grid.cell_at(c).unwrap_or_default();
                    CellChange {
                        chunk,
                        slot: slot as u16,
                        before: cell,
                        after: cell,
                    }
                }));
            for (i, region) in regions.iter().enumerate() {
                let pick = mix64(choice ^ mix64((round << 32) | i as u64)) % 3;
                match (round + 1 == ROUNDS, pick) {
                    (true, _) => self.remove(region, (0, 1), 0)?,
                    (false, 0) => self.drop_steps(region)?,
                    (false, 1) => self.drop_through(region)?,
                    (false, _) => self.remove(region, (1, 4), 16)?,
                }
            }
        }
        let cells = invariants::cells(self.writer.world());
        let left = unsupported(&cells, &self.writer.world().materials(), &PARAMS);
        if let Some(c) = left.first() {
            let d = format!("cell {} still unsupported after the collapse", v3(c.0));
            return Err((Invariant::Support, d));
        }
        Ok(format!(
            "regions {n_regions} ops {}",
            self.log.len().saturating_sub(ops)
        ))
    }

    /// Drops of one cell layer, repeated on the cells moved down while the drop is whole.
    fn drop_steps(&mut self, region: &Region) -> Check {
        let mut cells = region.cells.clone();
        for _ in 0..(VOXEL_HI - VOXEL_LO) / BRICK_EDGE {
            let op = Op::Drop {
                cells: cells.clone(),
                max_drop: BRICK_EDGE,
                yield_below: 0,
            };
            match self.apply(op)? {
                Ok(OpResult::Drop(d)) if d.dropped == BRICK_EDGE => {
                    for c in &mut cells {
                        c.0[2] -= 1;
                    }
                }
                _ => break,
            }
        }
        Ok(())
    }

    /// One drop through what yields, as far as the world's floor, then the crushed volume
    /// piled as rubble over the region's columns.
    fn drop_through(&mut self, region: &Region) -> Check {
        let max_drop = (region.aabb.0.0[2] - VOXEL_LO).max(0);
        let op = Op::Drop {
            cells: region.cells.clone(),
            max_drop,
            yield_below: PARAMS.solid_min,
        };
        let Ok(OpResult::Drop(d)) = self.apply(op)? else {
            return Ok(());
        };
        let count: u32 = d.crushed.iter().map(|(_, n)| n).sum();
        if count > 0 {
            let top = region.cells.iter().map(|c| c.0[2]).max().unwrap_or(0) * BRICK_EDGE + 7;
            // A refused pile is checked to change nothing; the next round's query sees the rest.
            let _ = self.apply(Op::Pile {
                cells: region.cells.clone(),
                rubble: RUBBLE,
                count,
                max_depth: top - VOXEL_LO,
            })?;
        }
        Ok(())
    }

    /// A refused removal is checked to change nothing; the next round's query sees the region.
    fn remove(&mut self, region: &Region, fraction: (u32, u32), max_depth: i32) -> Check {
        let _ = self.apply(Op::Remove {
            cells: region.cells.clone(),
            rubble: RUBBLE,
            fraction,
            max_depth,
        })?;
        Ok(())
    }

    /// The log round-trips as a log file, and replays on a fresh copy of the generated world
    /// to the live world's hash and every op's result.
    pub fn check_replay(&self, start: &Start) -> Check {
        let file = LogFile {
            seed: self.spec.noise_seed,
            source_version: SOURCE_VERSION,
            extent: self.spec.extent(),
            ops: self.log.clone(),
            inputs: InputLog::new(),
            prefabs: self.prefabs.subset(self.log.prefab_ids()),
            materials: self.writer.world().appended_materials(),
        };
        let back = LogFile::decode(&file.encode()).map_err(|e| {
            (
                Invariant::Replay,
                format!("the log file does not decode: {e}"),
            )
        })?;
        if back != file {
            let d = "the log file decodes to a different file".to_string();
            return Err((Invariant::Replay, d));
        }
        if back.seed != start.spec.noise_seed {
            let d = format!("the log file names noise seed {:#x}", back.seed);
            return Err((Invariant::Replay, d));
        }
        let (mut fresh, _) = start.world().into_writer();
        let results = fresh.replay(&back.ops, &back.prefabs);
        let fresh = fresh.world();
        if let Some(i) = (0..results.len().max(self.results.len()))
            .find(|&i| results.get(i) != self.results.get(i))
        {
            let d = format!(
                "op {i} replays to {:?}, live {:?}",
                results.get(i),
                self.results.get(i)
            );
            return Err((Invariant::Replay, d));
        }
        let (h, live) = (fresh.voxel_hash(), self.writer.world().voxel_hash());
        if h != live {
            let d = format!("replayed hash {h:#018x}, live {live:#018x}");
            return Err((Invariant::Replay, d));
        }
        Ok(())
    }
}

/// The solid voxels of `cells`' bricks in `snap` whose material passes `keep`, by material.
fn held(
    snap: &Snapshot,
    cells: &[CellCoord],
    keep: impl Fn(MaterialId) -> bool,
) -> BTreeMap<MaterialId, i64> {
    let mut out = BTreeMap::new();
    for &c in cells {
        snap.cell_counts(c, &mut out);
    }
    out.retain(|m, n| keep(*m) && *n != 0);
    out
}

/// `counts` without air, for net comparisons: air's count is the negated sum of the rest.
fn solid(mut counts: BTreeMap<MaterialId, i64>) -> BTreeMap<MaterialId, i64> {
    counts.remove(&AIR);
    counts.retain(|_, n| *n != 0);
    counts
}

/// The planted locality fault: a change at a world voxel just outside `lo..=hi`.
fn outside(snap: &Snapshot, lo: [i32; 3], hi: [i32; 3]) -> Change {
    let candidates = (0..3).flat_map(|k| {
        let mut above = hi;
        above[k] += 1;
        let mut below = lo;
        below[k] -= 1;
        [above, below]
    });
    for at in candidates {
        if let Some(old) = snap.get(at) {
            return Change {
                at,
                old,
                new: if old == AIR { 1 } else { AIR },
            };
        }
    }
    // Bounds spanning the whole world: a voxel outside it still lies outside the bounds.
    let at = [hi[0] + 1, hi[1], hi[2]];
    Change {
        at,
        old: AIR,
        new: 1,
    }
}

/// A result as the step line prints it: the counts per old material, or the refusal.
fn summary(r: &Result<OpResult, EditError>) -> String {
    match r {
        Err(e) => format!("refused: {e}"),
        Ok(res) => {
            let parts: Vec<String> = res
                .edit_result()
                .changed_from
                .iter()
                .map(|(m, n)| format!("{m}: {n}"))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}
