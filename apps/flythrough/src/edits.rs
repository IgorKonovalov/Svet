//! The edits the fly-through sends and the lines it prints for them: the dig radius, the
//! simulation split's client and server ([`Net`]), the bench's sum, the session's failure, and
//! the bounded level's coarse grid.

use crate::app::ms_since;
use crate::cave::vault;
use crate::hud::EditLine;
use crate::logic::{parse_region_line, parse_wedged_line};
use crate::now;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use svet_net::{Client, Logic, LogicError, Server, mem_pair};
use svet_render::glam::Vec3;
use svet_world::{
    ChunkCoord, CoarseGrid, EditResult, FIXED_ONE, Fixed3, MaterialId, MaterialTable, VoxelCoord,
    WalkableMap, WalkableSettings, World, WorldWriter,
};

/// Dig radius at start (0.5 m), its scroll step (0.1 m) and its range.
pub(crate) const DIG_RADIUS: i64 = 5 * FIXED_ONE;

pub(crate) const DIG_STEP: i64 = FIXED_ONE;

pub(crate) const DIG_RANGE: (i64, i64) = (FIXED_ONE, 30 * FIXED_ONE);

/// Radius of the right-click fill: 0.3 m.
pub(crate) const FILL_RADIUS: i64 = 3 * FIXED_ONE;

/// Walkable cells: at most 64 solid voxels, on a floor cell of at least 448, under two open
/// cells (1.6 m).
pub(crate) const WALKABLE: WalkableSettings = WalkableSettings {
    max_solid: 64,
    min_floor: 448,
    clearance: 2,
};

/// One printed line per edit: `carved: rock 1234, ore 12 (3 chunks, 0.21 ms)`.
pub(crate) fn edit_line(
    verb: &'static str,
    r: &EditResult,
    table: &MaterialTable,
    ms: f64,
) -> String {
    edit_record(verb, r, table, ms).to_string()
}

/// The edit as the HUD's last-edit row holds it.
pub(crate) fn edit_record(
    verb: &'static str,
    r: &EditResult,
    table: &MaterialTable,
    ms: f64,
) -> EditLine {
    EditLine {
        verb,
        counts: r
            .changed_from
            .iter()
            .map(|&(m, n)| (material_name(table, m), n))
            .collect(),
        chunks: r.touched.len() as u32,
        ms: ms as f32,
    }
}

/// The `dig settled: rings 1 and 2` line's `digs whole N`: the chunks the dig's box reached
/// that held no light block (ADR-0070's whole digs), counted by the queue from the watch's start
/// (`from`) to `st`; a dig that joined the watch before its rings settled is counted in the same
/// line. The count is the queue's at the step that read the box, so with the bake thread on it
/// is known only once that step's books are taken, a frame or more after the edit's line
/// (`carved: ...`), which therefore cannot carry it; the frame never waits for it.
pub fn digs_whole_text(
    from: &svet_render::bake::QueueStats,
    st: &svet_render::bake::QueueStats,
) -> String {
    format!("digs whole {}", st.digs_whole - from.digs_whole)
}

pub(crate) fn material_name(table: &MaterialTable, m: MaterialId) -> String {
    table
        .get(m)
        .map_or_else(|| format!("#{m}"), |row| row.name.clone())
}

pub(crate) fn voxel_of(p: Vec3) -> VoxelCoord {
    VoxelCoord(p.to_array().map(|v| v.floor() as i32))
}

/// Chunk offsets within squared distance `r2`.
pub(crate) fn ball(r2: i32) -> Vec<[i32; 3]> {
    let r = (0..).find(|r| r * r > r2).unwrap_or(1);
    let mut v = Vec::new();
    for x in -r..=r {
        for y in -r..=r {
            for z in -r..=r {
                if x * x + y * y + z * z <= r2 {
                    v.push([x, y, z]);
                }
            }
        }
    }
    v
}

/// The bounded level's coarse grid and walkable map, updated from every edit the client is
/// told of, and what the last dig's support query found.
pub(crate) struct Coarse {
    pub(crate) grid: CoarseGrid,
    pub(crate) map: WalkableMap,
    /// Cells the last edit changed, and the grid plus walkable update time in microseconds.
    pub(crate) last: Option<(usize, f64)>,
    /// Regions the logic reported after the last applied dig.
    pub(crate) query: Option<usize>,
}

impl Coarse {
    pub(crate) fn build(world: &World) -> Self {
        let t = now();
        let grid = CoarseGrid::build(world);
        let map = WalkableMap::build(&grid, WALKABLE);
        println!(
            "coarse: {} chunks, {} bytes, {} walkable cells, built in {:.0} ms",
            grid.len(),
            grid.bytes(),
            map.count(),
            ms_since(t)
        );
        Self {
            grid,
            map,
            last: None,
            query: None,
        }
    }

    /// The `K` line.
    pub(crate) fn line(&self) -> String {
        match self.last {
            Some((m, us)) => format!(
                "coarse: {} walkable cells, last edit changed {m} cells in {us:.0} us",
                self.map.count()
            ),
            None => format!("coarse: {} walkable cells, no edit yet", self.map.count()),
        }
    }

    /// The readings' (`Enter`) collapse line.
    pub(crate) fn query_line(&self) -> String {
        match self.query {
            Some(n) => format!("collapse: last dig's query found {n} regions"),
            None => "collapse: no query yet".to_owned(),
        }
    }
}

/// The line for a logic's `region` line: `unsupported: 9 cells, {rock: 4608}`; `None` for any
/// other line.
pub(crate) fn unsupported_line(table: &MaterialTable, line: &str) -> Option<String> {
    let (cells, counts) = parse_region_line(line)?;
    Some(format!(
        "unsupported: {cells} cells, {{{}}}",
        counts_line(table, &counts)
    ))
}

/// The line for a logic's `wedged` line: `wedged: 9 cells, {rock: 4608}, cannot fall`; `None`
/// for any other line. A `drop refused` line is already prose and prints as it is.
pub(crate) fn wedged_terminal_line(table: &MaterialTable, line: &str) -> Option<String> {
    let (cells, counts) = parse_wedged_line(line)?;
    Some(format!(
        "wedged: {cells} cells, {{{}}}, cannot fall",
        counts_line(table, &counts)
    ))
}

/// The line for an applied removal: `removed: {rock: 4608}, 1152 rubble`.
pub(crate) fn removed_line(table: &MaterialTable, r: &svet_world::RemoveResult) -> String {
    format!(
        "removed: {{{}}}, {} rubble",
        counts_line(table, &r.removed),
        r.placed
    )
}

/// `rock: 4608, ore: 12`: per-material counts by name.
pub(crate) fn counts_line(table: &MaterialTable, counts: &[(MaterialId, u32)]) -> String {
    counts
        .iter()
        .map(|&(m, n)| format!("{}: {n}", material_name(table, m)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The simulation split around the world: the server running the fly-through's logic
/// (`--logic`) and the shared client every edit goes through.
pub(crate) struct Net {
    pub(crate) server: Server,
    pub(crate) client: Client,
    /// Shared rigid-body dynamics world driven by `server` and read by `Run` for `EntityMirror`
    /// rendering (ADR-0127).
    pub(crate) bodies: Arc<Mutex<svet_physics::BodyWorld>>,
    /// Sidecar paged-prop store retaining sleeping `Prop`s across `Tier::Full` chunk leave/enter
    /// transitions (ADR-0137).
    pub(crate) paged_props: svet_physics::PagedProps,
    /// Lazily registered interactive prop prefabs (`(spec, prefab_id)`) cycled by `KeyP` so
    /// sessions that drop no props append zero material rows to `LogFile::materials`.
    pub(crate) prop_prefabs:
        Option<[(crate::entities::bodies::PropSpec, u64); crate::entities::bodies::PROP_COUNT]>,
    /// Whether the logic's stop has been printed: a hosted logic whose restarts are spent
    /// reports [`LogicError::Stopped`] on every later tick, printed only the first time.
    pub(crate) stop_printed: bool,
}

impl Net {
    /// The server writing through `writer` with `logic`, the vault registered on it and on the
    /// client, `SupportSettings::default()` and a [`svet_physics::BodyWorld`] dynamics handler
    /// attached (ADR-0127), and the shared client.
    pub(crate) fn new(writer: WorldWriter, logic: Box<dyn Logic>, seed: u64) -> Self {
        let vault = Arc::new(vault());
        let mut prefabs = svet_world::PrefabRegistry::new();
        prefabs
            .register(vault.clone())
            .expect("an empty registry takes the vault");
        let bodies = Arc::new(Mutex::new(svet_physics::BodyWorld::default()));
        let mut server = Server::with_prefabs(writer, prefabs, logic, seed).with_dynamics(
            Box::new(crate::entities::bodies::SharedDynamics(Arc::clone(&bodies))),
        );
        server.set_support(svet_world::SupportSettings::default(), &[]);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::shared(Arc::clone(server.world()), near);
        client
            .register_prefab(vault)
            .expect("an empty registry takes the vault");
        let mut net = Self {
            server,
            client,
            bodies,
            paged_props: svet_physics::PagedProps::new(svet_world::persist::PersistConfig {
                world_key: seed,
                ..svet_world::persist::PersistConfig::default()
            }),
            prop_prefabs: None,
            stop_printed: false,
        };
        if let Some(e) = net.server.init_error().cloned()
            && let Some(line) = net.logic_failure(&e)
        {
            println!("{line}");
        }
        net
    }

    /// Ensures the 6 density-calibrated prop material rows (`600`, `550`, `2600 kg/m^3`) and the
    /// 3 built-in prop prefabs are appended and registered on `server` and `client`. Returns the
    /// registered `(PropSpec, prefab_id)` array; newly appended material rows are uploaded
    /// incrementally by the next `GpuWorld::sync`.
    pub(crate) fn ensure_props(
        &mut self,
    ) -> Result<
        [(crate::entities::bodies::PropSpec, u64); crate::entities::bodies::PROP_COUNT],
        String,
    > {
        if let Some(existing) = self.prop_prefabs {
            return Ok(existing);
        }
        use crate::entities::bodies::{
            find_material_by_name, prop_material_rows, prop_prefabs_from_ids,
        };
        let wanted = prop_material_rows();
        let missing: Vec<svet_world::Material> = {
            let table = self.server.world().materials();
            wanted
                .iter()
                .filter(|m| find_material_by_name(&table, &m.name).is_none())
                .cloned()
                .collect()
        };
        if !missing.is_empty() {
            self.server
                .append_materials(&missing)
                .map_err(|e| format!("drop prop materials: {e}"))?;
        }
        let ids = {
            let table = self.server.world().materials();
            wanted.map(|m| {
                find_material_by_name(&table, &m.name).expect("prop material row exists in table")
            })
        };
        let built = prop_prefabs_from_ids(ids);
        let registered = built.map(|(spec, p)| {
            let id = p.id();
            let _ = self.server.register_prefab(Arc::clone(&p));
            let _ = self.client.register_prefab(p);
            (spec, id)
        });
        self.prop_prefabs = Some(registered);
        Ok(registered)
    }

    /// The line to print for the logic's error `e`: every failure and every restart, and
    /// [`LogicError::Stopped`] the first time only.
    pub(crate) fn logic_failure(&mut self, e: &LogicError) -> Option<String> {
        match e {
            LogicError::Stopped { .. } => (!std::mem::replace(&mut self.stop_printed, true))
                .then(|| format!("logic: {e}; the session continues without it")),
            _ => Some(format!("logic: {e}")),
        }
    }

    /// Registers a runtime-baked `prefab` on both the server and shared client and builds an
    /// [`svet_world::Op::Stamp`] with [`svet_world::StampPolicy::IntoAir`] (wire kind `11`,
    /// Plan 0192 Phase 2, ADR-0069).
    pub(crate) fn register_into_air_stamp(
        &mut self,
        prefab: Arc<svet_world::Prefab>,
        origin: VoxelCoord,
    ) -> Result<svet_world::Op, svet_world::prefab::PrefabCollision> {
        let id = prefab.id();
        self.server.register_prefab(Arc::clone(&prefab))?;
        self.client.register_prefab(prefab)?;
        Ok(svet_world::Op::Stamp {
            prefab: id,
            origin,
            rot: svet_world::Rot::IDENTITY,
            policy: svet_world::StampPolicy::IntoAir,
            region: None,
        })
    }
}

/// Bench carves the client has seen this tick, summed until a bench's [`BENCH_CARVES`] are in.
#[derive(Default)]
pub(crate) struct BenchSum {
    pub(crate) carves: usize,
    pub(crate) refused: usize,
    pub(crate) counts: BTreeMap<MaterialId, u32>,
    pub(crate) touched: BTreeSet<ChunkCoord>,
}

/// The error that ended the session, shared by the app, its run and `main`: the first one
/// set is kept, and `main` prints it after the teardown and exits with status 1.
#[derive(Clone, Default)]
pub(crate) struct Failure(Arc<Mutex<Option<String>>>);

impl Failure {
    /// Records `message` unless a failure is already recorded.
    pub(crate) fn set(&self, message: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(message);
    }

    pub(crate) fn is_some(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The recorded failure, cleared.
    pub(crate) fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// The fixed-point centre of the voxel holding `p`.
pub(crate) fn center_fixed(p: Vec3) -> Fixed3 {
    svet_world::center_of_voxel(voxel_of(p))
}

/// Scroll lines banked into whole steps: smooth or touchpad scrolling delivers a fraction of
/// a line per frame, which rounding per frame would turn into no step at all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollSteps {
    carry: f32,
}

impl ScrollSteps {
    /// Adds a frame's scroll in lines and returns the whole steps banked, rounded toward
    /// zero; the fraction stays for the next frame.
    pub fn add(&mut self, delta: f32) -> i64 {
        self.carry += delta;
        let steps = self.carry.trunc();
        self.carry -= steps;
        steps as i64
    }

    /// The fraction of a step banked.
    pub fn carry(&self) -> f32 {
        self.carry
    }

    /// Drops the banked fraction.
    pub fn clear(&mut self) {
        self.carry = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use crate::cave::{ROCK, vault};

    use crate::logic::DigInput;
    use crate::logic::STAMP_VERB;
    use crate::now;

    use crate::{LogicChoice, ScrollSteps, cave_materials};

    use svet_net::LogicError;

    use crate::app::ms_since;
    use crate::cave::SHELL;
    use svet_world::{
        ChunkCoord, ChunkExtent, CoarseGrid, EditOp, EditResult, FIXED_ONE, Fixed3, MaterialId,
        Mode, OpResult, WalkableMap, World,
    };

    use crate::test_support::{applied, native_net, net_tick};

    /// Every failure and every restart of the logic prints a line; the stop prints once,
    /// naming that the session goes on, and the `Stopped` reports after it print nothing.
    #[test]
    fn each_failure_and_restart_prints_and_the_stop_prints_once() {
        let (writer, _) = World::new(&cave_materials()).into_writer();
        let mut net = Net::new(writer, LogicChoice::Native.load().expect("native"), 0);
        assert_eq!(
            net.logic_failure(&LogicError::Fuel { tick: 3 }).as_deref(),
            Some("logic: logic ran out of fuel at tick 3")
        );
        assert_eq!(
            net.logic_failure(&LogicError::Restarted {
                tick: 4,
                after: 3,
                restarts: 1
            })
            .as_deref(),
            Some(
                "logic: logic restarted from its seed at tick 4 after it failed at tick 3 (restart 1)"
            )
        );
        assert_eq!(
            net.logic_failure(&LogicError::Stopped {
                tick: 12,
                since: 11
            })
            .as_deref(),
            Some(
                "logic: logic not run at tick 12: stopped since it failed at tick 11; the session \
                 continues without it"
            )
        );
        assert_eq!(
            net.logic_failure(&LogicError::Stopped {
                tick: 13,
                since: 11
            }),
            None
        );
    }

    #[test]
    fn an_edit_prints_one_line_with_material_names() {
        let r = EditResult {
            changed_from: vec![(1, 1234), (2, 12)],
            touched: vec![
                ChunkCoord([0, 0, 0]),
                ChunkCoord([1, 0, 0]),
                ChunkCoord([1, 1, 0]),
            ],
            aabb: None,
            skipped: 0,
        };
        assert_eq!(
            edit_line("carved", &r, &cave_materials(), 0.214),
            "carved: rock 1234, ore 12 (3 chunks, 0.21 ms)"
        );
        assert_eq!(
            edit_line("filled", &EditResult::default(), &cave_materials(), 0.0),
            "filled: nothing (0 chunks, 0.00 ms)"
        );
    }

    /// The `K` bookkeeping, scripted: an edit updates the kept grid and walkable map to what
    /// a rebuild from the edited world gives, and records the changed-cell count.
    #[test]
    fn an_edit_keeps_the_coarse_grid_and_walkable_map_current() {
        let (mut writer, _residency) = World::generate(
            ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
            &svet_world::UniformSource(ROCK),
            &cave_materials(),
        )
        .into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let mut c = Coarse::build(&world);
        assert_eq!(c.map.count(), 0, "a solid world has no walkable cell");
        // A 2 m box carved out of the solid: 27 bricks touched, a floor under open cells.
        let r = writer
            .apply(&EditOp::box_(
                Fixed3([-8 * FIXED_ONE, -8 * FIXED_ONE, -8 * FIXED_ONE]),
                Fixed3([16 * FIXED_ONE, 16 * FIXED_ONE, 16 * FIXED_ONE]),
                Mode::Carve,
            ))
            .unwrap();
        let t = now();
        let notes = svet_runtime::edit::note_edit(
            &world,
            &r,
            svet_runtime::edit::EditTargets {
                coarse: Some(&mut c.grid),
                walkable: Some(&mut c.map),
                ..Default::default()
            },
        );
        c.last = Some((notes.coarse_changes.len(), ms_since(t) * 1e3));
        let rebuilt = CoarseGrid::build(&world);
        let expected = WalkableMap::build(&rebuilt, WALKABLE);
        assert_eq!(c.last.map(|(m, _)| m), Some(27));
        assert!(expected.count() > 0);
        assert_eq!(c.map.cells(), expected.cells());
        assert!(c.line().starts_with(&format!(
            "coarse: {} walkable cells, last edit changed 27 cells in ",
            expected.count()
        )));
    }

    /// `P` headless: from inside a carved 16-voxel box in solid rock, the ray along +x enters
    /// rock at x = 8 and the vault lands there, stamped by the logic through the server; aimed
    /// so the vault crosses a finite generated extent's edge its resident part is written and
    /// the out-of-extent chunk is dropped (Plan 0084 Phase 1); aimed out of the world it misses.
    #[test]
    fn p_stamps_the_vault_at_the_aim_point() {
        let table = cave_materials();
        let (mut writer, _) = World::generate(
            ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
            &svet_world::UniformSource(ROCK),
            &table,
        )
        .into_writer();
        let world = Arc::clone(writer.world());
        writer
            .apply(&EditOp::box_(
                Fixed3([-8 * FIXED_ONE; 3]),
                Fixed3([8 * FIXED_ONE; 3]),
                Mode::Carve,
            ))
            .unwrap();
        let mut net = native_net(writer);
        let stamp = |origin| DigInput::Stamp {
            origin,
            dir: [FIXED_ONE, 0, 0],
            prefab: vault().id(),
        };
        let center = Fixed3([FIXED_ONE / 2; 3]);
        let (lines, events) = net_tick(&mut net, &[stamp(center)]);
        assert_eq!(lines, ["op 0 stamped"]);
        let [OpResult::Edit(r)] = &applied(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(r.changed_from, vec![(ROCK, 4096)]);
        assert_eq!(r.touched, vec![ChunkCoord([0, 0, 0])]);
        assert_eq!(
            world.count_in_box([8, 0, 0], [23, 15, 15]).unwrap(),
            vec![(0, 2744), (SHELL, 1352)]
        );
        assert_eq!(
            world.count_in_box([8, 0, 0], [24, 16, 16]).unwrap(),
            vec![(0, 2744), (ROCK, 817), (SHELL, 1352)]
        );
        assert_eq!(
            edit_line(STAMP_VERB, r, &table, 0.5),
            "stamped: rock 4096 (1 chunks, 0.50 ms)"
        );
        assert!(
            matches!(&net.server.ops().entries()[0], svet_world::log::LogEntry::Op { op: svet_world::Op::Stamp { prefab, .. }, .. } if *prefab == vault().id())
        );

        // From inside rock at x = 51 the ray hits that voxel, and a vault there would reach
        // x = 66, past the finite generated extent x <= 63: the resident part is written now
        // and out-of-extent chunk [1, 0, 0] is dropped rather than retained pending (Plan 0084).
        let past = Fixed3([51 * FIXED_ONE + FIXED_ONE / 2, FIXED_ONE / 2, FIXED_ONE / 2]);
        let before = world.count_in_box([-64; 3], [63; 3]).unwrap();
        let (lines, events) = net_tick(&mut net, &[stamp(past)]);
        assert_eq!(lines, ["op 0 stamped"]);
        let [OpResult::Edit(r)] = &applied(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(r.touched, vec![ChunkCoord([0, 0, 0])]);
        assert_eq!(world.store().pending_placements(), 0);
        assert_ne!(world.count_in_box([-64; 3], [63; 3]).unwrap(), before);

        let outside = Fixed3([200 * FIXED_ONE, 0, 0]);
        let (lines, _) = net_tick(&mut net, &[stamp(outside)]);
        assert_eq!(lines, ["stamped: no surface within 10 m"]);
    }

    const PILLAR: ([i32; 3], [i32; 3]) = ([32, 32, 8], [40, 40, 40]);

    /// One chunk of air holding a rock floor, a pillar and a 3 x 3-cell ledge on it.
    fn ledge_world() -> WorldWriter {
        let (mut writer, _residency) = World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &svet_world::UniformSource(svet_world::AIR),
            &cave_materials(),
        )
        .into_writer();
        for (lo, hi) in [
            ([0, 0, 0], [64, 64, 8]),
            PILLAR,
            ([24, 24, 40], [48, 48, 48]),
        ] {
            let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
            writer
                .apply(&EditOp::box_(f(lo), f(hi), Mode::Fill(ROCK)))
                .unwrap();
        }
        writer
    }

    /// [`ledge_world`] with the pillar's top cell cut to a 32-voxel sliver
    /// `[32, 32, 32]..[34, 34, 40]` of `sliver` resting on the pillar below (the pillar stays full
    /// below z = 32), and an 8-voxel rock lump `[18, 36, 42]..[20, 38, 44]` in cell `(2, 4, 5)`,
    /// beside the ledge without touching it.
    fn sliver_ledge_world(sliver: MaterialId) -> WorldWriter {
        let mut writer = ledge_world();
        let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
        for (lo, hi, mode) in [
            ([32, 32, 32], [40, 40, 40], Mode::Carve),
            ([32, 32, 32], [34, 34, 40], Mode::Fill(sliver)),
            ([18, 36, 42], [20, 38, 44], Mode::Fill(ROCK)),
        ] {
            writer.apply(&EditOp::box_(f(lo), f(hi), mode)).unwrap();
        }
        writer
    }

    /// A dig of radius 2 voxels from the centre of [`sliver_ledge_world`]'s lump: the ray
    /// starts in rock, so the capsule is a sphere carving the lump's 8 voxels.
    fn lump_dig() -> DigInput {
        DigInput::Dig {
            origin: Fixed3([19 * FIXED_ONE, 37 * FIXED_ONE, 43 * FIXED_ONE]),
            dir: [FIXED_ONE, 0, 0],
            radius: 2 * FIXED_ONE,
        }
    }

    /// The query beside the ledge reports it (it rests on a cell of 32 voxels, half the
    /// threshold), and `DigLogic` detaches it as a rigid `Debris` body (`Op::Detach`, kind 1)
    /// that falls under `Op::BodyStep` onto the pillar below (ADR-0127).
    #[test]
    fn a_ledge_on_a_sliver_detaches_as_a_rigid_body() {
        let writer = sliver_ledge_world(ROCK);
        let world = Arc::clone(writer.world());
        let mut net = native_net(writer);
        let (lines, events) = net_tick(&mut net, &[lump_dig()]);
        assert_eq!(lines, ["op 0 carved", "region 9 1:4608", "op 1 detached"]);
        let [OpResult::Edit(r), OpResult::Detach(d)] = &applied(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(r.changed_from, [(ROCK, 8)]);
        assert_eq!(d.detached, [(ROCK, 4608)]);
        assert_ne!(d.body_id, 0);
        // The detached voxels were carved from the world and spawned in BodyWorld.
        assert_eq!(
            world.count_in_box([24, 24, 40], [47, 47, 47]).unwrap(),
            [(svet_world::AIR, 4608)]
        );
        let bid = svet_physics::BodyId(d.body_id);
        let start_z = net
            .bodies
            .lock()
            .unwrap()
            .get(bid)
            .expect("detached body exists")
            .pos
            .0[2];
        // The ledge's COM sits right over the asymmetric [32..34] sliver edge, so under gravity
        // it tips off the sliver and drops downward.
        for _ in 0..80 {
            let _ = net_tick(&mut net, &[]);
        }
        let b = net
            .bodies
            .lock()
            .unwrap()
            .get(bid)
            .expect("detached body exists")
            .clone();
        assert!(
            b.pos.0[2] < start_z || b.rot_q30 != crate::logic::QUAT_Q30_IDENTITY,
            "detached body on asymmetric sliver should tip or fall: start_z={start_z} end={:?} rot={:?}",
            b.pos,
            b.rot_q30
        );
        assert_eq!(*net.server.coarse(), CoarseGrid::build(&world));
    }

    /// A 1 m dig whose origin is inside the pillar, at its axis 16 voxels up: the ray starts
    /// in rock, so the capsule is a sphere there, cutting the pillar through from z = 15 to
    /// z = 32 and leaving its top cell on the ledge.
    fn pillar_cut() -> DigInput {
        DigInput::Dig {
            origin: Fixed3([36 * FIXED_ONE, 36 * FIXED_ONE, 24 * FIXED_ONE]),
            dir: [FIXED_ONE, 0, 0],
            radius: 10 * FIXED_ONE,
        }
    }

    /// Cutting the pillar detaches the unsupported ledge + pillar top as a rigid `Debris` body
    /// (`Op::Detach`) which falls under `Op::BodyStep` and settles onto the pillar stump.
    #[test]
    fn cutting_the_pillar_detaches_the_ledge_as_a_rigid_body() {
        let writer = ledge_world();
        let world = Arc::clone(writer.world());
        let table = world.materials().clone();
        let mut net = native_net(writer);
        let (lines, events) = net_tick(&mut net, &[pillar_cut()]);
        assert_eq!(lines, ["op 0 carved", "region 10 1:5024", "op 1 detached"]);
        assert_eq!(
            unsupported_line(&table, &lines[1]).as_deref(),
            Some("unsupported: 10 cells, {rock: 5024}")
        );
        let [OpResult::Edit(_), OpResult::Detach(d)] = &applied(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(d.detached, [(ROCK, 5024)]);
        let bid = svet_physics::BodyId(d.body_id);
        let start_z = net.bodies.lock().unwrap().get(bid).unwrap().pos.0[2];
        let mut fell = false;
        for _ in 0..180 {
            let _ = net_tick(&mut net, &[]);
            let bw = net.bodies.lock().unwrap();
            let b = bw.get(bid).unwrap();
            if b.pos.0[2] < start_z - 4 * FIXED_ONE {
                fell = true;
            }
            if bw.awake_count() == 0 {
                break;
            }
        }
        assert!(fell, "detached ledge fell from {start_z}");
        assert_eq!(*net.server.coarse(), CoarseGrid::build(&world));
    }

    /// `Crumble`: the ledge is removed instead, a quarter of it piled as rubble.
    #[test]
    fn with_r_the_ledge_is_removed_leaving_a_quarter_as_rubble() {
        let writer = ledge_world();
        let world = Arc::clone(writer.world());
        let table = world.materials().clone();
        let mut net = native_net(writer);
        let (lines, _) = net_tick(&mut net, &[DigInput::Crumble]);
        assert_eq!(lines, ["collapse: remove unsupported regions with rubble"]);
        let (lines, events) = net_tick(&mut net, &[pillar_cut()]);
        assert_eq!(lines, ["op 0 carved", "region 10 1:5024", "op 1 removed"]);
        let [_, OpResult::Remove(r)] = &applied(&events)[..] else {
            panic!("{events:?}");
        };
        assert_eq!(r.removed, [(ROCK, 5024)]);
        assert_eq!(r.placed, 5024 / 4);
        assert_eq!(
            removed_line(&table, r),
            "removed: {rock: 5024}, 1256 rubble"
        );
        assert_eq!(
            world
                .count_in_box([0, 0, 0], [63, 63, 63])
                .unwrap()
                .into_iter()
                .find(|&(m, _)| m == crate::RUBBLE),
            Some((crate::RUBBLE, 1256))
        );
        // Nothing falls after a removal.
        let (lines, _) = net_tick(&mut net, &[]);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(*net.server.coarse(), CoarseGrid::build(&world));
        let (lines, _) = net_tick(&mut net, &[DigInput::Crumble]);
        assert_eq!(
            lines,
            ["collapse: detach unsupported regions as rigid bodies"]
        );
    }

    #[test]
    fn scroll_steps_bank_fractions_and_step_toward_zero() {
        let mut s = ScrollSteps::default();
        let quarters: Vec<i64> = [0.25; 4].iter().map(|&d| s.add(d)).collect();
        assert_eq!(quarters, [0, 0, 0, 1]);
        assert_eq!(s.carry(), 0.0);
        assert_eq!([s.add(0.3), s.add(-0.3)], [0, 0]);
        assert_eq!(s.add(2.0), 2);
        let mut s = ScrollSteps::default();
        assert_eq!([s.add(-0.6), s.add(-0.6)], [0, -1]);
        assert!((s.carry() + 0.2).abs() < 1e-6, "carry {}", s.carry());
    }

    /// End-to-end interactive severing on a streamed unbounded cave (`--profile floor --lamp on`
    /// startup: `Net::new` starts at 0 resident chunks, then `Streamer` loads chunks): carving a
    /// narrow cut right through the middle of an `8^3` brick of a rock pillar with `DigInput::Dig`
    /// detaches the severed top as a rigid `Debris` body, clears every floating voxel, preserves
    /// the anchored stump inside the same split brick, and drops the detached body under gravity.
    #[test]
    fn streamed_cave_split_brick_pillar_cut_detaches_rigid_body() {
        let table = cave_materials();
        let source = crate::cave::CaveSource::unbounded(1);
        let spawn = source.spawn();
        let (writer, mut residency) = World::new(&table).into_writer();
        let world = Arc::clone(writer.world());
        let mut net = native_net(writer);
        assert!(
            net.server.coarse().is_empty(),
            "streamed startup begins with 0 chunks in Server::coarse"
        );

        let cfg = svet_world::StreamConfig {
            residency: svet_world::stream::Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 1,
                clip: None,
            },
            workers: 2,
            persist: svet_world::persist::PersistConfig::default(),
        };
        let mut streamer = svet_world::Streamer::new(Arc::new(source), cfg);
        streamer.update(&[spawn]);
        streamer.wait_idle(&mut residency);
        assert!(!world.store().is_empty());

        // Find real solid cave earth below `spawn`, align `base` to brick multiples right above
        // it, carve open cavern air around the pillar, and anchor an 8 x 8 rock pillar to the real
        // cave floor so z = base[2] + 16..24 is a genuine split `8^3` brick.
        let floor_z = (spawn.0[2] - 80..=spawn.0[2])
            .rev()
            .find(|&z| {
                world
                    .material_at(VoxelCoord([spawn.0[0], spawn.0[1], z]))
                    .is_some_and(|m| m != svet_world::AIR)
            })
            .expect("cave has solid floor below spawn");
        let base = [
            spawn.0[0].div_euclid(8) * 8,
            spawn.0[1].div_euclid(8) * 8,
            (floor_z + 1).div_euclid(8) * 8,
        ];
        let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
        net.server.submit(svet_world::Op::Edit(EditOp::box_(
            f([base[0] - 8, base[1] - 8, base[2]]),
            f([base[0] + 16, base[1] + 16, base[2] + 40]),
            Mode::Carve,
        )));
        // Anchor footing solidly into the real cave floor below `base[2]`.
        net.server.submit(svet_world::Op::Edit(EditOp::box_(
            f([base[0] - 8, base[1] - 8, base[2] - 16]),
            f([base[0] + 16, base[1] + 16, base[2]]),
            Mode::Fill(ROCK),
        )));
        net.server.submit(svet_world::Op::Edit(EditOp::box_(
            f([base[0], base[1], base[2]]),
            f([base[0] + 8, base[1] + 8, base[2] + 32]),
            Mode::Fill(ROCK),
        )));
        let _ = net_tick(&mut net, &[]);
        assert!(!net.server.coarse().is_empty());
        assert!(net.bodies.lock().unwrap().bodies().is_empty());

        // Cut a narrow horizontal band right through the middle of cell `z = base[2] + 16..24`
        // (leaving z = base[2] + 16..17 anchored to the floor and z = base[2] + 23..32 severed)
        // by clicking repeatedly from -x with narrow radius 2.5 voxels (0.25 m), just like a
        // player digging through an 80 cm pillar from one side.
        let cut_z = base[2] + 20;
        let r = 2 * FIXED_ONE + FIXED_ONE / 2;
        let first_pass = [
            DigInput::Dig {
                origin: f([base[0] - 4, base[1] + 2, cut_z]),
                dir: [FIXED_ONE, 0, 0],
                radius: r,
            },
            DigInput::Dig {
                origin: f([base[0] - 4, base[1] + 6, cut_z]),
                dir: [FIXED_ONE, 0, 0],
                radius: r,
            },
        ];
        for dig in first_pass {
            let _ = net_tick(&mut net, &[dig]);
        }
        assert!(
            net.bodies.lock().unwrap().bodies().is_empty(),
            "partially cut pillar is still connected and must not detach early"
        );
        // Second and third clicks from the same side finish cutting through the remaining core.
        for _ in 0..3 {
            for dy in [1, 4, 7] {
                let _ = net_tick(
                    &mut net,
                    &[DigInput::Dig {
                        origin: f([base[0] - 4, base[1] + dy, cut_z]),
                        dir: [FIXED_ONE, 0, 0],
                        radius: r,
                    }],
                );
            }
        }

        let detached_count = net.bodies.lock().unwrap().bodies().len();
        assert!(
            detached_count >= 1,
            "severing pillar through split brick on streamed cave must detach a rigid Debris body"
        );
        // Zero floating voxels remain at the severed pillar top (`z = base[2] + 24..32`).
        assert_eq!(
            world
                .count_in_box(
                    [base[0], base[1], base[2] + 24],
                    [base[0] + 7, base[1] + 7, base[2] + 31],
                )
                .unwrap(),
            [(svet_world::AIR, 512)],
            "detached pillar top must be cleared from the world"
        );
        // Anchored rock stump sharing the split brick (`z = base[2] + 16`) must NOT be ripped out.
        assert_eq!(
            world
                .count_in_box(
                    [base[0], base[1], base[2] + 16],
                    [base[0] + 7, base[1] + 7, base[2] + 16],
                )
                .unwrap(),
            [(ROCK, 64)],
            "anchored stump inside split brick must remain intact"
        );

        let bid = net.bodies.lock().unwrap().bodies()[0].id;
        let start_z = net.bodies.lock().unwrap().get(bid).unwrap().pos.0[2];
        for _ in 0..60 {
            let _ = net_tick(&mut net, &[]);
        }
        let end_z = net.bodies.lock().unwrap().get(bid).unwrap().pos.0[2];
        assert!(
            end_z < start_z - FIXED_ONE,
            "detached rock top should fall under gravity: start_z={start_z} end_z={end_z}"
        );
    }

    /// End-to-end interactive severing on the streamed `ruins` world (`--source ruins --shot
    /// facade`, starting `Net::new` with 0 resident chunks and streaming via `Streamer`): carving
    /// through the connection of a real ruined stone masonry corner with `DigInput::Dig` capsules
    /// detaches a tumbling `Debris` rigid body, clears the severed masonry from the world, and
    /// preserves the anchored wall below the cut.
    #[test]
    fn streamed_ruins_facade_sever_detaches_rigid_body() {
        let table = ruins::materials();
        let source = ruins::RuinsSource::standalone(1);
        let shot = source.shot("facade").expect("ruins facade shot");
        let target = VoxelCoord(shot.target);

        let (writer, mut residency) = World::new(&table).into_writer();
        let world = Arc::clone(writer.world());
        let mut net = native_net(writer);
        assert!(net.server.coarse().is_empty());

        let cfg = svet_world::StreamConfig {
            residency: svet_world::stream::Residency {
                r_full: 2,
                r_lod: 2,
                hysteresis: 1,
                clip: None,
            },
            workers: 2,
            persist: svet_world::persist::PersistConfig::default(),
        };
        let mut streamer = svet_world::Streamer::new(Arc::new(ruins::vegetated(source)), cfg);
        streamer.update(&[target]);
        streamer.wait_idle(&mut residency);

        // Locate the tallest structure near the facade shot and find the top of its corner pier.
        let mut sites = source.sites();
        let lake = source.canyon.first_lake().expect("ruins seed 1 has lake");
        let site = sites.site(lake.center[0], lake.center[1]).clone();
        let s = site
            .structures
            .iter()
            .max_by_key(|st| {
                let cx = st.min[0] + st.size[0] / 2;
                let cy = st.min[1] + st.size[1] / 2;
                let d2 =
                    i64::from(cx - lake.center[0]).pow(2) + i64::from(cy - lake.center[1]).pow(2);
                (st.height, -d2)
            })
            .expect("facade structure");

        // Find a solid wall corner column at `s.min` and its top solid voxel `top_z`.
        let (cx, cy) = (s.min[0], s.min[1]);
        let top_z = (s.base..s.base + s.height + 8)
            .rev()
            .find(|&z| {
                world
                    .material_at(VoxelCoord([cx, cy, z]))
                    .is_some_and(|m| m != svet_world::AIR)
            })
            .expect("ruin corner has solid masonry");
        let cut_z = top_z - 12;
        assert!(cut_z > s.base + 8, "tall enough wall to sever cleanly");

        // Use interactive `DigInput::Dig` capsules to sever a corner masonry cap (vertical cuts
        // detaching it from the +x and +y walls + horizontal cut at `cut_z`).
        let f = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
        let r = DIG_RADIUS;
        let mut digs = Vec::new();
        // Vertical seam at x = cx + 12 (separating the corner block from the +x wall run)
        for z in (cut_z..=top_z + 2).step_by(4) {
            digs.push(DigInput::Dig {
                origin: f([cx + 12, cy - 6, z]),
                dir: [0, FIXED_ONE, 0],
                radius: r,
            });
        }
        // Vertical seam at y = cy + 12 (separating the corner block from the +y wall run)
        for z in (cut_z..=top_z + 2).step_by(4) {
            digs.push(DigInput::Dig {
                origin: f([cx - 6, cy + 12, z]),
                dir: [FIXED_ONE, 0, 0],
                radius: r,
            });
        }
        // Horizontal undercut at `cut_z` through the corner's base
        for d in (0..=10).step_by(3) {
            digs.push(DigInput::Dig {
                origin: f([cx - 6, cy + d, cut_z]),
                dir: [FIXED_ONE, 0, 0],
                radius: r,
            });
            digs.push(DigInput::Dig {
                origin: f([cx + d, cy - 6, cut_z]),
                dir: [0, FIXED_ONE, 0],
                radius: r,
            });
        }

        for dig in digs {
            let _ = net_tick(&mut net, &[dig]);
        }

        let detached = net.bodies.lock().unwrap().bodies().len();
        assert!(
            detached >= 1,
            "severing a ruined masonry corner on streamed ruins must detach a rigid Debris body"
        );
        // The severed corner top voxel must now be air in the world.
        assert_eq!(
            world.material_at(VoxelCoord([cx, cy, top_z])),
            Some(svet_world::AIR),
            "severed ruin corner top must be cleared from the world"
        );
        // Anchored ruin base well below the cut must remain solid.
        assert_ne!(
            world.material_at(VoxelCoord([cx, cy, s.base + 2])),
            Some(svet_world::AIR),
            "anchored ruin base below cut must stay intact"
        );

        let bid = net.bodies.lock().unwrap().bodies()[0].id;
        let start_z = net.bodies.lock().unwrap().get(bid).unwrap().pos.0[2];
        for _ in 0..60 {
            let _ = net_tick(&mut net, &[]);
        }
        let end_z = net.bodies.lock().unwrap().get(bid).unwrap().pos.0[2];
        assert!(
            end_z < start_z - FIXED_ONE,
            "detached ruin masonry should fall under gravity: start_z={start_z} end_z={end_z}"
        );
    }
}
