//! The runner for world steps: each op goes through [`Op::apply`], into the op log, and
//! through the checks against a snapshot of the whole world before and after it.

pub mod physics;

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
                    policy: svet_world::StampPolicy::Overwrite,
                    region: None,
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

/// Summary of one deterministic physics DST run (Plan 0172 Phase 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhysicsRun {
    /// Seed that generated the op sequence.
    pub seed: u64,
    /// Number of ops executed.
    pub ops: usize,
    /// Final world voxel hash.
    pub voxel_hash: u64,
    /// Final [`svet_physics::BodyWorld::state_hash`].
    pub body_hash: u64,
    /// Combined FNV-1a hash of `(voxel_hash, body_hash, log_bytes)`.
    pub combined_hash: u64,
    /// Number of `Settle` ops applied during the run.
    pub settles: usize,
    /// Number of `Detach` ops applied during the run.
    pub detaches: usize,
    /// Number of `SpawnBody` ops applied during the run.
    pub spawns: usize,
}

/// Builds the deterministic 2x2x1 chunk test arena and registered physics prefabs for a seed.
pub fn physics_arena(
    seed: u64,
) -> (
    svet_world::ChunkExtent,
    svet_world::MaterialTable,
    svet_world::PrefabRegistry,
    Vec<u64>,
) {
    use svet_world::{Material, MaterialTable, Prefab};
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2000,
        friction: 140,
        restitution: 20,
        ..Material::named("stone")
    });
    let wood = table.push(Material {
        density: 800,
        friction: 150,
        restitution: 30,
        ..Material::named("wood")
    });
    let _ = seed;
    let mut prefabs = PrefabRegistry::new();
    let p_cube = std::sync::Arc::new(Prefab::new([4, 4, 4], vec![wood; 64], None));
    let p_slab = std::sync::Arc::new(Prefab::new([8, 4, 4], vec![stone; 128], None));
    let p_l = std::sync::Arc::new(Prefab::from_fn([6, 6, 4], |[x, y, _z]| {
        if x < 3 || y < 3 {
            Some(wood)
        } else {
            Some(AIR)
        }
    }));
    let ids = vec![
        prefabs.register(p_cube).unwrap(),
        prefabs.register(p_slab).unwrap(),
        prefabs.register(p_l).unwrap(),
    ];
    let extent = svet_world::ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    (extent, table, prefabs, ids)
}

/// Generates the seeded flat-floor + detachable-pillars world for physics DST runs.
pub fn build_physics_world(
    seed: u64,
    extent: svet_world::ChunkExtent,
    table: &svet_world::MaterialTable,
) -> World {
    use svet_world::FnSource;
    let mut rng = svet_world::hash::SplitMix64(seed ^ 0x5048_5953_0001);
    let pillar_shift = rng.range(0, 2) as i32 * 8;
    World::generate_with_threads(
        extent,
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < 8 {
                1
            } else if z < 16
                && ((x >= 8 + pillar_shift && x < 16 + pillar_shift && (8..16).contains(&y))
                    || ((40..48).contains(&x) && (40..48).contains(&y)))
            {
                2
            } else {
                AIR
            }
        }),
        table,
        1,
    )
}

/// Generates a seeded `ticks`-tick sequence of `SpawnBody`, `Detach`, `BodyStep` and `Settle`
/// ops exercising both `Prop` and `Debris` lifecycles.
pub fn generate_physics_ops(seed: u64, ticks: usize, prefab_ids: &[u64]) -> Vec<Op> {
    use svet_physics::quat_q30_from_axis_angle;
    use svet_world::{FIXED_ONE, Fixed3};

    let mut rng = svet_world::hash::SplitMix64(seed ^ 0x5048_5953_0002);
    let mut ops = Vec::with_capacity(ticks * 2);
    let mut next_body_id = 1u32;
    let mut live_ids: Vec<u32> = Vec::new();
    let detach_cells = [
        CellCoord([1, 1, 1]),
        CellCoord([2, 1, 1]),
        CellCoord([5, 5, 1]),
    ];
    let mut detach_idx = 0usize;

    for tick in 0..ticks {
        if tick == 0 || (tick % 16 == 0 && live_ids.len() < 8) {
            let pid = prefab_ids[(rng.next_u64() as usize) % prefab_ids.len()];
            let kind = (rng.next_u64() & 1) as u8;
            let x = rng.range(16, 48) * FIXED_ONE;
            let y = rng.range(16, 48) * FIXED_ONE;
            let z = rng.range(18, 34) * FIXED_ONE;
            let angle = rng.range(-18_000, 18_000) as i32;
            let axis_pick = (rng.next_u64() % 3) as usize;
            let mut axis = [0i64; 3];
            axis[axis_pick] = 1;
            let rot_q30 = quat_q30_from_axis_angle(axis, angle);
            let vx = rng.range(-16, 16);
            let vy = rng.range(-16, 16);
            ops.push(Op::SpawnBody {
                prefab: pid,
                kind,
                pos: Fixed3([x, y, z]),
                rot_q30,
                lin_vel: Fixed3([vx, vy, 0]),
                ang_vel: [0, 0, 0],
            });
            live_ids.push(next_body_id);
            next_body_id += 1;
        }
        if (tick == 10 || tick == 42 || tick == 74) && detach_idx < detach_cells.len() {
            ops.push(Op::Detach {
                cells: vec![detach_cells[detach_idx]],
                kind: 1,
            });
            detach_idx += 1;
            live_ids.push(next_body_id);
            next_body_id += 1;
        }
        ops.push(Op::BodyStep { ticks: 1 });
        if tick > 30 && tick % 24 == 0 && !live_ids.is_empty() {
            let idx = (rng.next_u64() as usize) % live_ids.len();
            let bid = live_ids.remove(idx);
            ops.push(Op::Settle { body_id: bid });
        }
    }
    ops
}

fn verify_physics_replay_and_net(
    seed: u64,
    extent: svet_world::ChunkExtent,
    prefabs: &PrefabRegistry,
    ops: &[Op],
    op_log: OpLog,
    hashes: (u64, u64),
    make_world: &impl Fn() -> World,
) -> Result<Vec<u8>, String> {
    use svet_net::{Client, Event, NoLogic, Server, mem_pair};
    use svet_physics::{BodyWorld, SolverSettings};

    let (direct_voxel_hash, direct_body_hash) = hashes;
    let file = LogFile {
        seed,
        source_version: SOURCE_VERSION,
        extent,
        prefabs: prefabs.subset(op_log.prefab_ids()),
        ops: op_log,
        inputs: InputLog::new(),
        materials: Vec::new(),
    };
    let encoded = file.encode();
    let decoded = LogFile::decode(&encoded).map_err(|e| format!("LogFile::decode: {e}"))?;
    let (mut replay_writer, _r2) = make_world().into_writer();
    let mut replay_bw = BodyWorld::new(SolverSettings::default());
    for r in decoded.replay(&mut replay_writer, Some(&mut replay_bw)) {
        r.map_err(|e| format!("LogFile::replay op failed: {e}"))?;
    }
    if replay_writer.world().voxel_hash() != direct_voxel_hash {
        return Err("LogFile replay voxel hash mismatch".into());
    }
    if replay_bw.state_hash() != direct_body_hash {
        return Err("LogFile replay BodyWorld state_hash mismatch".into());
    }

    let (srv_writer, _r3) = make_world().into_writer();
    let mut server = Server::with_prefabs(srv_writer, prefabs.clone(), Box::new(NoLogic), seed)
        .with_dynamics(Box::new(BodyWorld::new(SolverSettings::default())));
    let (s_own, c_own) = mem_pair();
    let (s_shr, c_shr) = mem_pair();
    server.attach(s_own);
    server.attach(s_shr);
    let mut owned = Client::owned(make_world(), c_own)
        .with_dynamics(Box::new(BodyWorld::new(SolverSettings::default())));
    for (_, p) in prefabs.iter() {
        owned
            .register_prefab(std::sync::Arc::clone(p))
            .map_err(|e| format!("register_prefab: {e}"))?;
    }
    let mut shared = Client::shared(std::sync::Arc::clone(server.world()), c_shr);

    for op in ops {
        server.submit(op.clone());
        server.tick();
        for ev in owned.poll() {
            if let Event::Desync { seq, ours, theirs } = ev {
                return Err(format!(
                    "OwnedClient Desync at seq {seq}: ours={ours:?} theirs={theirs:?}"
                ));
            }
        }
        let _ = shared.poll();
    }
    if owned.desynced() {
        return Err("OwnedClient ended desynced".into());
    }
    if server.world().voxel_hash() != direct_voxel_hash
        || owned.world().voxel_hash() != direct_voxel_hash
    {
        return Err("svet-net voxel hash mismatch against direct run".into());
    }
    Ok(encoded)
}

fn execute_physics_scenario(
    seed: u64,
    extent: svet_world::ChunkExtent,
    prefabs: &PrefabRegistry,
    ops: &[Op],
    drain_impulses: bool,
    make_world: impl Fn() -> World,
) -> Result<(PhysicsRun, usize), String> {
    use svet_physics::{BodyWorld, SolverSettings};
    use svet_world::hash::Fnv1a;

    let (mut direct_writer, _res) = make_world().into_writer();
    let mut direct_bw = BodyWorld::new(SolverSettings::default());
    let mut op_log = OpLog::new();
    let mut spawns = 0usize;
    let mut detaches = 0usize;
    let mut settles = 0usize;
    let mut water_impulses = 0usize;

    for (i, op) in ops.iter().enumerate() {
        let before_world = invariants::world_voxel_census(direct_writer.world());
        let before_bodies = direct_bw.voxel_census();
        let res = op.apply_with_dynamics(&mut direct_writer, prefabs, Some(&mut direct_bw));
        let Ok(ok_res) = res else {
            continue;
        };
        op_log.push(i as u64, op.clone());
        if drain_impulses {
            water_impulses += direct_bw.drain_water_impulses().len();
            invariants::physics_bodies_bounded(&direct_bw, direct_writer.world())?;
        }
        let after_world = invariants::world_voxel_census(direct_writer.world());
        let after_bodies = direct_bw.voxel_census();
        match &ok_res {
            OpResult::SpawnBody(r) => {
                spawns += 1;
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &r.voxels,
                    &[],
                )?;
            }
            OpResult::Detach(_) => {
                detaches += 1;
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &[],
                    &[],
                )?;
            }
            OpResult::BodyStep(_) => {
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &[],
                    &[],
                )?;
            }
            OpResult::Settle(r) => {
                settles += 1;
                invariants::physics_census_conserved(
                    &before_world,
                    &before_bodies,
                    &after_world,
                    &after_bodies,
                    &r.gained,
                    &r.lost,
                )?;
            }
            _ => {}
        }
    }

    let direct_voxel_hash = direct_writer.world().voxel_hash();
    let direct_body_hash = direct_bw.state_hash();
    let encoded = verify_physics_replay_and_net(
        seed,
        extent,
        prefabs,
        ops,
        op_log,
        (direct_voxel_hash, direct_body_hash),
        &make_world,
    )?;

    let mut h = Fnv1a::default();
    h.write(&direct_voxel_hash.to_le_bytes());
    h.write(&direct_body_hash.to_le_bytes());
    h.write(&encoded);
    Ok((
        PhysicsRun {
            seed,
            ops: ops.len(),
            voxel_hash: direct_voxel_hash,
            body_hash: direct_body_hash,
            combined_hash: h.finish(),
            settles,
            detaches,
            spawns,
        },
        water_impulses,
    ))
}

/// Runs `ops` through `Server` + `OwnedClient` + `SharedClient` over `svet_net::mem_pair()`,
/// checks voxel census conservation after every op up to `SettleResult::{gained, lost}`,
/// verifies `0` `Desync` errors on `OwnedClient`, and replays from encoded `LogFile` bytes
/// asserting bit-identical world and `BodyWorld` hashes.
pub fn run_physics_ops(seed: u64, ops: &[Op]) -> Result<PhysicsRun, String> {
    let (extent, table, prefabs, _) = physics_arena(seed);
    execute_physics_scenario(seed, extent, &prefabs, ops, false, || {
        build_physics_world(seed, extent, &table)
    })
    .map(|(run, _)| run)
}

/// Runs a seeded `ticks`-tick physics DST scenario (generation + conservation + replay + net).
pub fn run_physics_seed(seed: u64, ticks: usize) -> Result<PhysicsRun, String> {
    let (_, _, _, ids) = physics_arena(seed);
    let ops = generate_physics_ops(seed, ticks, &ids);
    run_physics_ops(seed, &ops)
}

/// Summary of one deterministic liquid-buoyancy physics DST run (Plan 0184 Phase 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiquidPhysicsRun {
    /// Seed that generated the op sequence.
    pub seed: u64,
    /// Number of ops executed.
    pub ops: usize,
    /// Final world voxel hash.
    pub voxel_hash: u64,
    /// Final [`svet_physics::BodyWorld::state_hash`].
    pub body_hash: u64,
    /// Combined FNV-1a hash of `(voxel_hash, body_hash, log_bytes)`.
    pub combined_hash: u64,
    /// Total non-authoritative `WaterImpulse` events emitted on the direct run (`+0` wire bytes).
    pub water_impulses: usize,
    /// Number of `SpawnBody` ops applied.
    pub spawns: usize,
    /// Number of `Detach` ops applied.
    pub detaches: usize,
    /// Number of `Settle` ops applied.
    pub settles: usize,
}

/// Builds the deterministic 1x1x1 chunk liquid basin arena and registered prefabs (wooden crate,
/// wooden plank, stone boulder) for `seed` (Plan 0184 Phase 1).
pub fn liquid_physics_arena(
    seed: u64,
) -> (
    svet_world::ChunkExtent,
    svet_world::MaterialTable,
    svet_world::PrefabRegistry,
    Vec<u64>,
) {
    use svet_world::{LiquidOptics, Material, MaterialTable, Prefab};
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        density: 2600,
        friction: 145,
        restitution: 20,
        ..Material::named("stone")
    });
    let wood = table.push(Material {
        density: 600,
        friction: 140,
        restitution: 25,
        ..Material::named("wood")
    });
    let _water = table.push(Material::liquid("water", LiquidOptics::default()));
    let _ = seed;

    let mut prefabs = PrefabRegistry::new();
    let p_crate = std::sync::Arc::new(Prefab::new([6, 6, 6], vec![wood; 216], None));
    let p_plank = std::sync::Arc::new(Prefab::new([10, 6, 2], vec![wood; 120], None));
    let p_boulder = std::sync::Arc::new(Prefab::new([4, 4, 4], vec![stone; 64], None));
    let ids = vec![
        prefabs.register(p_crate).unwrap(),
        prefabs.register(p_plank).unwrap(),
        prefabs.register(p_boulder).unwrap(),
    ];
    let extent = svet_world::ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    (extent, table, prefabs, ids)
}

/// Generates a seeded stone basin filled with water (`z in 6..18`), an adjacent dry shelf for
/// shoreline `Mode::Carve` hydrostatic flooding, and detachable pillars overhanging the water.
pub fn build_liquid_physics_world(
    seed: u64,
    extent: svet_world::ChunkExtent,
    table: &svet_world::MaterialTable,
) -> World {
    use svet_world::FnSource;
    let mut rng = svet_world::hash::SplitMix64(seed ^ 0x4859_4452_0001);
    let shift = rng.range(0, 2) as i32 * 8;
    World::generate_with_threads(
        extent,
        &FnSource(|[x, y, z]: [i32; 3]| {
            if z < 6 || !(4..60).contains(&x) || !(4..60).contains(&y) {
                if z < 24 { 1 } else { AIR }
            } else if x >= 46 && z < 18 {
                1
            } else if (18..26).contains(&z)
                && ((x >= 16 + shift && x < 24 + shift && (16..24).contains(&y))
                    || ((32..40).contains(&x) && (32..40).contains(&y)))
            {
                2
            } else if z < 18 {
                3
            } else {
                AIR
            }
        }),
        table,
        1,
    )
}

/// Generates a seeded `ticks`-tick sequence of `SpawnBody`, `Detach`, shoreline `Mode::Carve`
/// flood edits, `BodyStep` and `Settle` ops over a liquid basin.
pub fn generate_liquid_physics_ops(seed: u64, ticks: usize, prefab_ids: &[u64]) -> Vec<Op> {
    use svet_physics::quat_q30_from_axis_angle;
    use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode};

    let mut world_rng = svet_world::hash::SplitMix64(seed ^ 0x4859_4452_0001);
    let first_x = 2 + (world_rng.range(0, 2) as i32);
    let mut rng = svet_world::hash::SplitMix64(seed ^ 0x4859_4452_0002);
    let mut ops = Vec::with_capacity(ticks * 2);
    let mut next_body_id = 1u32;
    let mut live_ids: Vec<u32> = Vec::new();
    let detach_cells = [CellCoord([first_x, 2, 2]), CellCoord([4, 4, 2])];
    let mut detach_idx = 0usize;

    for tick in 0..ticks {
        if tick == 0 || (tick % 18 == 0 && live_ids.len() < 7) {
            let pid = prefab_ids[(rng.next_u64() as usize) % prefab_ids.len()];
            let kind = (rng.next_u64() & 1) as u8;
            let x = rng.range(12, 42) * FIXED_ONE;
            let y = rng.range(12, 44) * FIXED_ONE;
            let z = rng.range(20, 34) * FIXED_ONE;
            let angle = rng.range(-28_000, 28_000) as i32;
            let axis_pick = (rng.next_u64() % 3) as usize;
            let mut axis = [0i64; 3];
            axis[axis_pick] = 1;
            let rot_q30 = quat_q30_from_axis_angle(axis, angle);
            let vx = rng.range(-24, 24);
            let vy = rng.range(-24, 24);
            ops.push(Op::SpawnBody {
                prefab: pid,
                kind,
                pos: Fixed3([x, y, z]),
                rot_q30,
                lin_vel: Fixed3([vx, vy, 0]),
                ang_vel: [0, 0, 0],
            });
            live_ids.push(next_body_id);
            next_body_id += 1;
        }
        if (tick == 12 || tick == 48 || tick == 84) && detach_idx < detach_cells.len() {
            ops.push(Op::Detach {
                cells: vec![detach_cells[detach_idx]],
                kind: 1,
            });
            detach_idx += 1;
            live_ids.push(next_body_id);
            next_body_id += 1;
        }
        if tick == 64 {
            ops.push(Op::Edit(EditOp::box_(
                Fixed3([45 * FIXED_ONE, 20 * FIXED_ONE, 12 * FIXED_ONE]),
                Fixed3([52 * FIXED_ONE, 36 * FIXED_ONE, 19 * FIXED_ONE]),
                Mode::Carve,
            )));
        }
        ops.push(Op::BodyStep { ticks: 1 });
        if tick > 36 && tick % 28 == 0 && !live_ids.is_empty() {
            let idx = (rng.next_u64() as usize) % live_ids.len();
            let bid = live_ids.remove(idx);
            ops.push(Op::Settle { body_id: bid });
        }
    }
    ops
}

/// Executes `ops` on the liquid physics arena, checking per-step body bounds, solid-material
/// voxel conservation across physics ops, `WaterImpulse` emission at `+0` wire bytes, bit-exact
/// `LogFile` byte replay (without draining impulses), and `svet_net::mem_pair()` lockstep
/// replication (`Server` + `OwnedClient` + `SharedClient`) with `0` `Desync` errors.
pub fn run_liquid_physics_seed(seed: u64, ticks: usize) -> Result<LiquidPhysicsRun, String> {
    let (extent, table, prefabs, ids) = liquid_physics_arena(seed);
    let ops = generate_liquid_physics_ops(seed, ticks, &ids);
    let (run, water_impulses) =
        execute_physics_scenario(seed, extent, &prefabs, &ops, true, || {
            build_liquid_physics_world(seed, extent, &table)
        })?;
    Ok(LiquidPhysicsRun {
        seed: run.seed,
        ops: run.ops,
        voxel_hash: run.voxel_hash,
        body_hash: run.body_hash,
        combined_hash: run.combined_hash,
        water_impulses,
        spawns: run.spawns,
        detaches: run.detaches,
        settles: run.settles,
    })
}

/// Delta-debugging (ddmin) shrinker over a failing physics op sequence: returns a 1-minimal
/// subsequence for which `fails(sub)` still returns `true`.
pub fn shrink_physics_ops(ops: &[Op], mut fails: impl FnMut(&[Op]) -> bool) -> Vec<Op> {
    let mut cur = ops.to_vec();
    if cur.is_empty() || !fails(&cur) {
        return cur;
    }
    let mut n = 2usize;
    while cur.len() >= 2 {
        let chunk = cur.len().div_ceil(n);
        let mut reduced = false;
        // Try removing each chunk.
        let mut start = 0usize;
        while start < cur.len() {
            let end = (start + chunk).min(cur.len());
            let mut cand = Vec::with_capacity(cur.len() - (end - start));
            cand.extend_from_slice(&cur[..start]);
            cand.extend_from_slice(&cur[end..]);
            if !cand.is_empty() && fails(&cand) {
                cur = cand;
                n = (n - 1).max(2);
                reduced = true;
                break;
            }
            start = end;
        }
        if !reduced {
            if n >= cur.len() {
                break;
            }
            n = (n * 2).min(cur.len());
        }
    }
    cur
}
