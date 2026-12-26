//! The server: the authoritative world, its op and input logs, and the tick (ADR-0007).
//!
//! One [`Server::tick`] runs, in order: every directly submitted op in `seq` order, then,
//! when there was at least one, a boundary entry in the op log that takes the next seq (and is
//! announced to the clients, so every seq reaches them); then
//! the inputs drained from every attached endpoint (endpoints in attach order, each in arrival
//! order), appended to the input log; then the logic's tick, whose host applies, logs and
//! announces each op it requests; then the logic's broadcast to every client. Seqs come from
//! one counter shared by submission and the logic's host, so the op log's order is the order
//! the ops were applied in.
//!
//! Every op kind applies the same way: an edit, a stamp (its prefab resolved in the server's
//! [`PrefabRegistry`], ADR-0014), a drop or a removal. After each applied op the server's
//! [`CoarseGrid`] is updated over the result's aabb, on the server thread in op order, so it
//! always describes the authoritative world.
//!
//! A logic that fails a call ([`Logic::take_error`], a hosted logic's trap, fuel or memory
//! cap) leaves its tick without a broadcast and the error in [`TickReport::logic_error`]; the
//! tick's inputs are logged all the same, and ops the logic applied before it failed stay
//! applied and logged. The next tick calls the logic again; a hosted logic that failed
//! restarts from its seed first ([`Logic::take_restart`], reported in
//! [`TickReport::restart`]) or, its restarts spent, answers with [`LogicError::Stopped`]
//! without running.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use svet_world::layout::{Bricks, ChangeCursor, ChunkState};
use svet_world::{
    BRICK_EDGE, CellCoord, ChunkCoord, CoarseGrid, Dynamics, EditError, Fixed3, Hit, InputLog,
    MaterialId, Op, OpLog, OpResult, Prefab, PrefabRegistry, Region, SupportSettings, VoxelCoord,
    World, WorldWriter, log::LogEntry, prefab::PrefabCollision,
};

use crate::channel::Channel;
use crate::logic::{ClientInput, Host, Logic, LogicError};
use crate::message::{Message, encode_applied, encode_refused};
use crate::world_host::WorldView;

/// What one tick did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TickReport {
    /// The tick that ran.
    pub tick: u64,
    /// Ops applied and logged, submitted and the logic's together.
    pub applied: u32,
    /// Ops refused, submitted and the logic's together.
    pub refused: u32,
    /// Inputs consumed.
    pub inputs: u32,
    /// Why the logic's tick failed, when it did; the tick then has no broadcast.
    pub logic_error: Option<LogicError>,
    /// The restart the logic made before this tick's call ([`LogicError::Restarted`]), when
    /// it made one; independent of `logic_error`.
    pub restart: Option<LogicError>,
}

/// Why [`Server::resimulate`] refused its logs, which may come from a file: each is a log
/// no session of this server wrote, or one longer than the caller accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResimError {
    /// An op log entry or an input at `tick`, which is below the tick of the entry before it:
    /// a session logs both in tick order.
    TickOrder {
        /// The entry's tick.
        tick: u64,
    },
    /// The logs' last tick is past `limit`, the last tick the caller accepts; no tick ran.
    TickLimit {
        /// The last logged tick.
        tick: u64,
        /// The caller's bound.
        limit: u64,
    },
    /// The boundary logged at `tick` has a seq below the one the re-run had reached there: the
    /// logic applied or requested more ops than the log holds for the ticks before, so the
    /// log is not this logic's on this seed.
    Differs {
        /// The boundary's tick.
        tick: u64,
        /// The boundary's logged seq.
        seq: u32,
    },
    /// At `tick` the seqs ran out: a boundary logged at `u32::MAX`, or ops requested past it.
    SeqSpace {
        /// The tick that needed a seq past `u32::MAX`.
        tick: u64,
    },
}

impl std::fmt::Display for ResimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TickOrder { tick } => {
                write!(f, "a log entry at tick {tick} follows a later tick")
            }
            Self::TickLimit { tick, limit } => {
                write!(f, "the logs run to tick {tick}, past the limit of {limit}")
            }
            Self::Differs { tick, seq } => write!(
                f,
                "the boundary at tick {tick} has seq {seq}, below the seq the re-run reached"
            ),
            Self::SeqSpace { tick } => write!(f, "the seqs ran out at tick {tick}"),
        }
    }
}

impl std::error::Error for ResimError {}

/// The server: owns the world, the logic and the op and input logs, and runs the tick loop
/// that applies submitted ops and announces them to every attached client.
pub struct Server {
    writer: WorldWriter,
    /// Behind a mutex only so the server is `Sync` for threads calling [`Server::submit`];
    /// every use goes through `&mut self` and `get_mut`, which takes no lock.
    logic: Mutex<Box<dyn Logic>>,
    ops: OpLog,
    inputs: InputLog,
    pending: Mutex<Vec<(u32, Op)>>,
    next_seq: AtomicU32,
    tick: u64,
    clients: Vec<Box<dyn Channel + Send + Sync>>,
    init_error: Option<LogicError>,
    prefabs: PrefabRegistry,
    coarse: CoarseGrid,
    /// Total `Full` brick voxel arrays read by `CoarseGrid::update_with_stats` on applied ops.
    coarse_voxel_arrays_read: u64,
    /// Cursor tracking streamed chunk loads/evictions on `writer.world()` so `coarse` stays
    /// current on streamed worlds via bounded idle batches and full drains before edits.
    coarse_cursor: ChangeCursor,
    /// Set when the change feed reports dropped removals during an incremental idle drain so
    /// stale coarse chunks are swept once draining completes.
    coarse_removals_lost: bool,
    support: Support,
    /// Optional rigid-body dynamics handler (ADR-0127), behind a mutex only for `Sync`.
    dynamics: Mutex<Option<Box<dyn Dynamics>>>,
    /// Set once an op or a boundary was handed a seq the op log cannot take (the counter
    /// wrapped past `u32::MAX`); see [`TickHost::takes`].
    seq_spent: bool,
}

/// The support query's configuration: its parameters and the explicit anchors, ascending.
#[derive(Clone, Debug)]
struct Support {
    params: SupportSettings,
    anchors: Vec<CellCoord>,
}

impl Default for Support {
    fn default() -> Self {
        Self {
            params: SupportSettings::DEFAULT,
            anchors: Vec::new(),
        }
    }
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("tick", &self.tick)
            .field("ops", &self.ops.len())
            .field("inputs", &self.inputs.len())
            .field("clients", &self.clients.len())
            .finish_non_exhaustive()
    }
}

/// The host a logic sees during [`Logic::init`] and [`Logic::tick`].
struct TickHost<'a> {
    writer: &'a mut WorldWriter,
    prefabs: &'a PrefabRegistry,
    coarse: &'a mut CoarseGrid,
    coarse_voxel_arrays_read: &'a mut u64,
    support: &'a Support,
    dynamics: Option<&'a mut (dyn Dynamics + 'static)>,
    ops: &'a mut OpLog,
    clients: &'a [Box<dyn Channel + Send + Sync>],
    next_seq: &'a AtomicU32,
    tick: u64,
    applied: u32,
    refused: u32,
    seq_spent: bool,
}

impl TickHost<'_> {
    /// Whether the op log takes an entry under `seq`: it ascends past the last one. It does
    /// not once the seq counter has wrapped, which is recorded in `seq_spent` so the caller
    /// reports it ([`Server::tick`] panics, [`Server::resimulate`] returns
    /// [`ResimError::SeqSpace`]) instead of the log's own assertion firing mid-tick.
    fn takes(&mut self, seq: u32) -> bool {
        let fits = self.ops.entries().last().is_none_or(|e| seq > e.seq());
        self.seq_spent |= !fits;
        fits
    }

    /// Applies `op` under `seq`, keeps the coarse grid current, logs the op when it applied,
    /// and announces the outcome.
    /// The announcement is encoded from the op and the result in place, and only when a
    /// client is attached; the op then moves into the log.
    fn apply_seq(&mut self, seq: u32, op: Op) -> Result<OpResult, EditError> {
        let dyn_ref = self.dynamics.as_deref_mut();
        let result = op.apply_with_dynamics(self.writer, self.prefabs, dyn_ref);
        match &result {
            Ok(r) => {
                let (_, stats) = self
                    .coarse
                    .update_with_stats(self.writer.world(), &r.edit_result());
                *self.coarse_voxel_arrays_read += stats.voxel_arrays_read;
                self.applied += 1;
            }
            Err(_) => self.refused += 1,
        }
        if !self.clients.is_empty() {
            let bytes = match &result {
                Ok(r) => encode_applied(self.tick, seq, &op, r),
                Err(e) => encode_refused(self.tick, seq, &op, e),
            };
            send_all(self.clients, bytes);
        }
        if result.is_ok() && self.takes(seq) {
            self.ops.record(self.tick, seq, op);
        }
        result
    }
}

impl TickHost<'_> {
    /// The world-backed host the queries read through: the tick's prefabs, its coarse grid
    /// as `apply_seq` keeps it, and the server's support parameters and anchors.
    fn view(&self) -> WorldView<'_> {
        WorldView::new(
            self.writer.world(),
            Some((
                self.coarse,
                &self.support.params,
                &self.support.anchors,
                self.dynamics.is_some(),
            )),
        )
    }
}

impl Host for TickHost<'_> {
    fn apply(&mut self, op: Op) -> Result<OpResult, EditError> {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        self.apply_seq(seq, op)
    }

    fn material_at(&self, v: VoxelCoord) -> Option<MaterialId> {
        self.view().material_at(v)
    }

    fn raycast(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> Option<Hit> {
        self.view().raycast(origin, dir, max)
    }

    fn raycast_with_steps(&self, origin: Fixed3, dir: [i64; 3], max: i64) -> (Option<Hit>, u64) {
        self.view().raycast_with_steps(origin, dir, max)
    }

    fn count_in_box(&self, lo: VoxelCoord, hi: VoxelCoord) -> Vec<(MaterialId, u64)> {
        self.view().count_in_box(lo, hi)
    }

    fn unsupported(&self, changed: &[CellCoord]) -> Vec<Region> {
        self.view().unsupported_with_steps(changed).0
    }

    fn unsupported_with_steps(&self, changed: &[CellCoord]) -> (Vec<Region>, u64) {
        self.view().unsupported_with_steps(changed)
    }
}

/// The most cells one edit within `world`'s limits can change: its voxel bounds span at most
/// `edit_axis_max` voxels per axis, so at most `edit_axis_max / BRICK_EDGE + 1` cells per axis
/// (129³ = 2 146 689 at the defaults).
pub fn max_changed_cells(world: &World) -> u64 {
    let per_axis = u64::from(world.limits().edit_axis_max / BRICK_EDGE.unsigned_abs()) + 1;
    per_axis.saturating_mul(per_axis).saturating_mul(per_axis)
}

fn broadcast(clients: &[Box<dyn Channel + Send + Sync>], msg: &Message) {
    if clients.is_empty() {
        return;
    }
    send_all(clients, msg.encode());
}

/// One encode, shared: every client's queue holds the same allocation.
fn send_all(clients: &[Box<dyn Channel + Send + Sync>], bytes: Vec<u8>) {
    let bytes: Arc<[u8]> = bytes.into();
    for c in clients {
        c.send(Arc::clone(&bytes));
    }
}

/// Per-client input payload budget drained in one [`Server::tick`]: keeps a single flooded
/// client from exhausting Wasm's 64 MiB linear memory or starving other clients.
const MAX_CLIENT_INPUT_BYTES_PER_TICK: usize = 256 * 1024;
/// Total input payload budget drained across all clients in one [`Server::tick`].
const MAX_TICK_INPUT_BYTES: usize = 1024 * 1024;
/// Maximum change-feed entries drained per idle server tick so streamed chunks fold into
/// `Server::coarse` incrementally without a first-dig spike while stationary ticks stay O(1).
const IDLE_COARSE_SYNC_BATCH: usize = 64;

impl Server {
    /// A server writing its world through `writer`, at tick 0 with no prefabs registered.
    /// Calls `logic.init` with a host and `seed`; ops the logic applies there are logged at
    /// tick 0. Readers share the world through [`Server::world`].
    pub fn new(writer: WorldWriter, logic: Box<dyn Logic>, seed: u64) -> Self {
        Self::with_prefabs(writer, PrefabRegistry::new(), logic, seed)
    }

    /// [`Server::new`] with `prefabs` registered before `logic.init` runs, so stamps from
    /// `init` resolve. Builds the coarse grid of the world's resident chunks first.
    pub fn with_prefabs(
        writer: WorldWriter,
        prefabs: PrefabRegistry,
        logic: Box<dyn Logic>,
        seed: u64,
    ) -> Self {
        Self::with_prefabs_and_support(
            writer,
            prefabs,
            logic,
            seed,
            (SupportSettings::default(), &[]),
        )
    }

    fn with_prefabs_and_support(
        mut writer: WorldWriter,
        prefabs: PrefabRegistry,
        mut logic: Box<dyn Logic>,
        seed: u64,
        (params, anchors): (SupportSettings, &[CellCoord]),
    ) -> Self {
        let mut ops = OpLog::new();
        let next_seq = AtomicU32::new(0);
        let mut coarse = CoarseGrid::build(writer.world());
        let mut coarse_cursor = ChangeCursor::new();
        loop {
            let ch = writer.world().changes(&mut coarse_cursor, 4096);
            if !ch.more {
                break;
            }
        }
        let mut anchors = anchors.to_vec();
        anchors.sort_unstable();
        anchors.dedup();
        let support = Support { params, anchors };
        let mut coarse_voxel_arrays_read = 0u64;
        let seq_spent = {
            let mut host = TickHost {
                writer: &mut writer,
                prefabs: &prefabs,
                coarse: &mut coarse,
                coarse_voxel_arrays_read: &mut coarse_voxel_arrays_read,
                support: &support,
                dynamics: None,
                ops: &mut ops,
                clients: &[],
                next_seq: &next_seq,
                tick: 0,
                applied: 0,
                refused: 0,
                seq_spent: false,
            };
            logic.init(&mut host, seed);
            host.seq_spent
        };
        let init_error = logic.take_error();
        Self {
            writer,
            logic: Mutex::new(logic),
            ops,
            inputs: InputLog::new(),
            pending: Mutex::new(Vec::new()),
            next_seq,
            tick: 0,
            clients: Vec::new(),
            init_error,
            prefabs,
            coarse,
            coarse_voxel_arrays_read,
            coarse_cursor,
            coarse_removals_lost: false,
            support,
            dynamics: Mutex::new(None),
            seq_spent,
        }
    }

    /// Attaches a deterministic rigid-body [`Dynamics`] handler (such as `BodyWorld`) so
    /// physics ops (`SpawnBody`, `Detach`, `BodyStep`, `Settle`) apply on this server.
    pub fn with_dynamics(mut self, dynamics: Box<dyn Dynamics>) -> Self {
        *self
            .dynamics
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = Some(dynamics);
        self
    }

    /// Mutable access to the attached [`Dynamics`] handler, if any.
    pub fn dynamics_mut(&mut self) -> Option<&mut (dyn Dynamics + 'static)> {
        self.dynamics
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref_mut()
    }

    /// Detaches and returns the attached [`Dynamics`] handler, if any.
    pub fn take_dynamics(&mut self) -> Option<Box<dyn Dynamics>> {
        self.dynamics
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Sets what the support query ([`Host::unsupported`]) holds as anchored: `params`, and
    /// `anchors` on top of the anchors every query knows. Until called, the query runs with
    /// [`SupportSettings::default`] and no explicit anchors.
    pub fn set_support(&mut self, params: SupportSettings, anchors: &[CellCoord]) {
        let mut anchors = anchors.to_vec();
        anchors.sort_unstable();
        anchors.dedup();
        self.support = Support { params, anchors };
    }

    /// Registers `prefab` under its content id for stamp ops (ADR-0014) and returns the id;
    /// a different prefab under an id already registered is refused.
    pub fn register_prefab(&mut self, prefab: Arc<Prefab>) -> Result<u64, PrefabCollision> {
        self.prefabs.register(prefab)
    }

    /// Appends runtime material rows to the authoritative world's table up to
    /// [`svet_world::MAX_MATERIALS`] (ADR-0125).
    pub fn append_materials(
        &mut self,
        rows: &[svet_world::Material],
    ) -> Result<Vec<MaterialId>, EditError> {
        self.writer.append_materials(rows)
    }

    /// The prefabs stamp ops resolve against.
    pub fn prefabs(&self) -> &PrefabRegistry {
        &self.prefabs
    }

    /// The coarse grid of the authoritative world, current after every applied op.
    pub fn coarse(&self) -> &CoarseGrid {
        &self.coarse
    }

    /// Why the logic's `init` failed, when it did.
    pub fn init_error(&self) -> Option<&LogicError> {
        self.init_error.as_ref()
    }

    /// Queues `op` for the next tick and returns its seq. Callers on several threads get
    /// seqs in the order they take the queue's lock, and the ops apply in that order.
    pub fn submit(&self, op: impl Into<Op>) -> u32 {
        let op = op.into();
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        pending.push((seq, op));
        seq
    }

    /// Attaches a client's endpoint, any [`Channel`], and returns its index, from 0 in attach
    /// order. When seqs were used before (by `init`'s ops, or ops applied or submitted
    /// earlier), the endpoint is first sent a [`Message::Start`] with the lowest seq it has
    /// not missed: the first still queued for the next tick, or the next one handed out.
    pub fn attach(&mut self, endpoint: impl Channel + Send + Sync + 'static) -> u32 {
        let pending = self
            .pending
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let next = *self.next_seq.get_mut();
        let start = pending.first().map_or(next, |(seq, _)| *seq);
        if start != 0 {
            endpoint.send(Message::Start { seq: start }.encode().into());
        }
        self.clients.push(Box::new(endpoint));
        u32::try_from(self.clients.len() - 1).expect("client count fits u32")
    }

    /// Runs one tick (see the module documentation) and advances the tick counter. Panics
    /// when the session has used every seq: an op or a boundary needed one past `u32::MAX`.
    pub fn tick(&mut self) -> TickReport {
        let mut inputs = Vec::new();
        let mut tick_bytes = 0usize;
        for (i, c) in self.clients.iter().enumerate() {
            let client = u32::try_from(i).expect("client count fits u32");
            let mut client_bytes = 0usize;
            while let Some(bytes) = c.try_recv() {
                // A client sends only inputs; anything else is not addressed to the server.
                if let Ok(Message::Input { bytes }) = Message::decode(&bytes) {
                    let cost = bytes.len().max(16);
                    if client_bytes.saturating_add(cost) > MAX_CLIENT_INPUT_BYTES_PER_TICK
                        || tick_bytes.saturating_add(cost) > MAX_TICK_INPUT_BYTES
                    {
                        continue;
                    }
                    client_bytes += cost;
                    tick_bytes += cost;
                    inputs.push(ClientInput { client, bytes });
                }
            }
        }
        let pending = std::mem::take(
            self.pending
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let boundary = (!pending.is_empty()).then(|| self.next_seq.fetch_add(1, Ordering::Relaxed));
        let report = self.step(inputs, pending, boundary);
        assert!(
            !self.seq_spent,
            "the server's seqs are spent: tick {} needed one past u32::MAX",
            report.tick
        );
        report
    }

    /// One tick on `inputs`: the submitted ops `pending` under their seqs, the `boundary`
    /// entry (announced as a [`Message::Boundary`], not counted in the report), the inputs into the input log, the
    /// logic, the broadcast. Draining the channels and the submission queue touches no world
    /// state, so [`Server::tick`] drains before calling this and [`Server::resimulate`]
    /// passes logged inputs and logged submitted ops instead. The caller has already moved
    /// `next_seq` past `boundary`.
    /// Pulls streamed chunk loads and evictions from `writer.world()`'s change feed into
    /// `self.coarse` so support queries see resident streamed chunks accurately. Idle ticks
    /// drain a small bounded batch (`IDLE_COARSE_SYNC_BATCH`) to amortize streaming work; ticks
    /// carrying inputs or submitted ops drain any remaining backlog completely.
    fn sync_coarse_from_feed(&mut self, drain_all: bool) {
        let world = self.writer.world();
        let limit = if drain_all {
            4096
        } else {
            IDLE_COARSE_SYNC_BATCH
        };
        let mut drained = false;
        loop {
            let ch = world.changes(&mut self.coarse_cursor, limit);
            self.coarse_removals_lost |= ch.removals_lost;
            for entry in ch.entries {
                match entry.state {
                    ChunkState::Full => {
                        if !self.coarse.contains(entry.chunk)
                            || matches!(entry.bricks, Bricks::WholeChunk)
                        {
                            self.coarse.chunk_loaded(world, entry.chunk);
                        }
                    }
                    ChunkState::Lod | ChunkState::Gone => {
                        self.coarse.chunk_evicted(entry.chunk);
                    }
                }
            }
            if !ch.more {
                drained = true;
                break;
            }
            if !drain_all {
                break;
            }
        }
        if self.coarse_removals_lost && (drain_all || drained) {
            self.coarse_removals_lost = false;
            let stale: Vec<ChunkCoord> = self
                .coarse
                .chunks()
                .into_iter()
                .filter(|&c| !world.store().contains(c))
                .collect();
            for c in stale {
                self.coarse.chunk_evicted(c);
            }
        }
    }

    fn step(
        &mut self,
        inputs: Vec<ClientInput>,
        pending: Vec<(u32, Op)>,
        boundary: Option<u32>,
    ) -> TickReport {
        self.sync_coarse_from_feed(!inputs.is_empty() || !pending.is_empty());
        let tick = self.tick;
        let logic = self.logic.get_mut().unwrap_or_else(PoisonError::into_inner);
        let dynamics = self
            .dynamics
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref_mut();
        let mut host = TickHost {
            writer: &mut self.writer,
            prefabs: &self.prefabs,
            coarse: &mut self.coarse,
            coarse_voxel_arrays_read: &mut self.coarse_voxel_arrays_read,
            support: &self.support,
            dynamics,
            ops: &mut self.ops,
            clients: &self.clients,
            next_seq: &self.next_seq,
            tick,
            applied: 0,
            refused: 0,
            seq_spent: false,
        };
        for (seq, op) in pending {
            let _ = host.apply_seq(seq, op);
        }
        if let Some(seq) = boundary
            && host.takes(seq)
        {
            host.ops.record_boundary(tick, seq);
            broadcast(host.clients, &Message::Boundary { tick, seq });
        }
        let out = logic.tick(&mut host, tick, &inputs);
        let logic_error = logic.take_error();
        let restart = logic.take_restart();
        let (applied, refused) = (host.applied, host.refused);
        self.seq_spent |= host.seq_spent;
        // Logged after the logic read them, so they move in instead of being copied.
        let input_count = u32::try_from(inputs.len()).expect("input count fits u32");
        for input in inputs {
            self.inputs.push(tick, input.client, input.bytes);
        }
        if logic_error.is_none() && !out.broadcast.is_empty() {
            broadcast(
                &self.clients,
                &Message::Event {
                    tick,
                    bytes: out.broadcast,
                },
            );
        }
        self.tick += 1;
        TickReport {
            tick,
            applied,
            refused,
            inputs: input_count,
            logic_error,
            restart,
        }
    }

    /// Re-runs a session from its seed, its op log and its input log: a server writing through
    /// `writer` (its caller keeps [`WorldWriter::world`] to read the result) with `prefabs`
    /// registered and `logic` initialised from `seed` runs ticks 0 through the later of the
    /// last input's and the last op log entry's tick, each on the inputs logged for it, and
    /// the op log it builds is returned. At a tick with a boundary it first applies that tick's logged op
    /// entries whose seqs lie at or above its own next seq and below the boundary's (the
    /// directly submitted ops that applied; at tick 0 the lower bound skips the ops `init`
    /// re-produced), records them and the boundary under their logged seqs, and continues the
    /// seq count after the boundary. Equal to the live op log when the logic is a pure
    /// function of its seed and inputs.
    ///
    /// The logs may be any that decode. A session's idle ticks are in neither log, so only
    /// the last logged tick says how many ticks to run, and nothing in the logs bounds it:
    /// `max_tick` is the last tick the caller accepts (its own bound on a session's length;
    /// `u64::MAX` for logs it wrote itself), checked before any tick runs. Logs no session
    /// wrote are refused with a [`ResimError`] instead of a panic; the world is then left
    /// part-way through the re-run.
    pub fn resimulate(
        writer: WorldWriter,
        logic: Box<dyn Logic>,
        seed: u64,
        prefabs: &PrefabRegistry,
        ops: &OpLog,
        inputs: &InputLog,
        max_tick: u64,
    ) -> Result<OpLog, ResimError> {
        Self::resimulate_with_dynamics(writer, logic, seed, prefabs, ops, inputs, max_tick, None)
    }

    /// [`Server::resimulate`] with an optional [`Dynamics`] handler attached so sessions with
    /// rigid-body ops (`SpawnBody`, `Detach`, `BodyStep`, `Settle`) re-simulate bit-identically.
    #[allow(
        clippy::too_many_arguments,
        reason = "resimulation entry point takes world, logic, logs, tick cap and optional dynamics"
    )]
    pub fn resimulate_with_dynamics(
        writer: WorldWriter,
        logic: Box<dyn Logic>,
        seed: u64,
        prefabs: &PrefabRegistry,
        ops: &OpLog,
        inputs: &InputLog,
        max_tick: u64,
        dynamics: Option<Box<dyn Dynamics>>,
    ) -> Result<OpLog, ResimError> {
        Self::resimulate_with_support(
            writer,
            logic,
            seed,
            prefabs,
            ops,
            inputs,
            max_tick,
            (SupportSettings::default(), &[]),
            dynamics,
        )
    }

    /// [`Server::resimulate_with_dynamics`] preserving custom [`SupportSettings`] and explicit
    /// anchor cells configured via [`Server::set_support`] on the live session.
    #[allow(
        clippy::too_many_arguments,
        reason = "resimulation entry point adds support settings and anchor cells to session inputs"
    )]
    pub fn resimulate_with_support(
        writer: WorldWriter,
        logic: Box<dyn Logic>,
        seed: u64,
        prefabs: &PrefabRegistry,
        ops: &OpLog,
        inputs: &InputLog,
        max_tick: u64,
        support: (SupportSettings, &[CellCoord]),
        dynamics: Option<Box<dyn Dynamics>>,
    ) -> Result<OpLog, ResimError> {
        let logged = ops.entries();
        let entries = inputs.entries();
        // Each tick below takes the run of entries at its own tick from where the last one
        // stopped, which reads every entry only when ticks never descend. The op log's
        // decoder orders seqs, not ticks.
        let op_descends = logged.windows(2).find(|w| w[1].tick() < w[0].tick());
        let input_descends = entries.windows(2).find(|w| w[1].tick < w[0].tick);
        if let Some(tick) = op_descends
            .map(|w| w[1].tick())
            .or(input_descends.map(|w| w[1].tick))
        {
            return Err(ResimError::TickOrder { tick });
        }
        let last = entries
            .last()
            .map(|e| e.tick)
            .max(logged.last().map(LogEntry::tick));
        // The tick counter moves one past the last tick, so `u64::MAX` itself never runs.
        let limit = max_tick.min(u64::MAX - 1);
        if let Some(tick) = last.filter(|&t| t > limit) {
            return Err(ResimError::TickLimit { tick, limit });
        }
        let mut server =
            Self::with_prefabs_and_support(writer, prefabs.clone(), logic, seed, support);
        if let Some(d) = dynamics {
            server = server.with_dynamics(d);
        }
        let (mut i, mut j) = (0, 0);
        while last.is_some_and(|last| server.tick <= last) {
            let tick = server.tick;
            let mut batch = Vec::new();
            while let Some(e) = entries.get(i).filter(|e| e.tick == tick) {
                batch.push(ClientInput {
                    client: e.client,
                    bytes: e.bytes.clone(),
                });
                i += 1;
            }
            let start = j;
            while logged.get(j).is_some_and(|e| e.tick() == tick) {
                j += 1;
            }
            let this_tick = &logged[start..j];
            let mut boundary = None;
            for e in this_tick {
                if let LogEntry::Boundary { seq, .. } = *e {
                    if boundary.is_some() {
                        return Err(ResimError::Differs { tick, seq });
                    }
                    boundary = Some(seq);
                }
            }
            let mut pending = Vec::new();
            if let Some(b) = boundary {
                let next = *server.next_seq.get_mut();
                if b < next {
                    return Err(ResimError::Differs { tick, seq: b });
                }
                pending.extend(this_tick.iter().filter_map(|e| match e {
                    LogEntry::Op { seq, op, .. } if (next..b).contains(seq) => {
                        Some((*seq, op.clone()))
                    }
                    _ => None,
                }));
                // The seq after the boundary is the logic's first of this tick. A live
                // server never logs a boundary at `u32::MAX` (its tick would have panicked
                // first), so there is none to continue from.
                *server.next_seq.get_mut() =
                    b.checked_add(1).ok_or(ResimError::SeqSpace { tick })?;
            }
            server.step(batch, pending, boundary);
            if server.seq_spent {
                return Err(ResimError::SeqSpace { tick });
            }
        }
        let last_emitted = server.ops.entries().last().map(LogEntry::seq);
        if let Some(extra) = logged
            .iter()
            .find(|e| last_emitted.is_none_or(|last| e.seq() > last))
        {
            return Err(ResimError::Differs {
                tick: extra.tick(),
                seq: extra.seq(),
            });
        }
        Ok(server.ops)
    }

    /// The authoritative world, for readers to share; it is written only through the
    /// server.
    pub fn world(&self) -> &Arc<World> {
        self.writer.world()
    }

    /// Every applied op and every boundary, in seq order.
    pub fn ops(&self) -> &OpLog {
        &self.ops
    }

    /// Every consumed input, in consumption order.
    pub fn inputs(&self) -> &InputLog {
        &self.inputs
    }

    /// The tick the next [`Server::tick`] will run.
    pub fn current_tick(&self) -> u64 {
        self.tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::mem_pair;
    use crate::client::{Client, Event};
    use crate::logic::TickOutput;
    use crate::test_logic::{EchoLogic, seeded_carves, solid3_world};
    use svet_world::{EditOp, Field, Mode, center_of_voxel};

    /// A sphere whose radius is past the world's limits.
    fn out_of_range() -> Op {
        Op::Edit(EditOp::sphere(Fixed3([0; 3]), (1 << 30) + 1, Mode::Carve))
    }

    /// An out-of-range op between two in-range carves is refused on the server and announced
    /// as refused; an owned client stays in step and the op is not logged. Replaying a log
    /// that holds it anyway refuses it again on the world, and re-simulating that log on a
    /// fresh server gives the live log and the live world.
    #[test]
    fn an_out_of_range_op_is_refused_on_the_server_and_an_owned_client() {
        let carves = seeded_carves(0x0019, 2);
        let mut server = Server::new(solid3_world().into_writer().0, Box::new(EchoLogic), 0);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::owned(solid3_world(), near);
        server.submit(carves[0]);
        server.submit(out_of_range());
        server.submit(carves[1]);
        let report = server.tick();
        assert_eq!((report.applied, report.refused), (2, 1), "{report:?}");
        let events = client.poll();
        let refused: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Refused { seq, error, .. } => Some((*seq, *error)),
                _ => None,
            })
            .collect();
        assert_eq!(
            refused,
            [(
                1,
                EditError::OutOfRange {
                    what: Field::Radius
                }
            )]
        );
        assert!(!client.desynced(), "{events:?}");
        assert!(!events.iter().any(|e| matches!(e, Event::Desync { .. })));
        assert_eq!(client.world().voxel_hash(), server.world().voxel_hash());
        let logged: Vec<u32> = server
            .ops()
            .entries()
            .iter()
            .filter(|e| e.op().is_some())
            .map(LogEntry::seq)
            .collect();
        assert_eq!(logged, [0, 2]);

        // A log holding the out-of-range op under its seq, as a submitted op of tick 0.
        let mut log = OpLog::new();
        log.record(0, 0, carves[0]);
        log.record(0, 1, out_of_range());
        log.record(0, 2, carves[1]);
        log.record_boundary(0, 3);
        let replayed = solid3_world()
            .into_writer()
            .0
            .replay(&log, &PrefabRegistry::new());
        assert!(replayed[0].is_ok() && replayed[2].is_ok(), "{replayed:?}");
        assert_eq!(
            replayed[1],
            Err(EditError::OutOfRange {
                what: Field::Radius
            })
        );
        let (writer, _) = solid3_world().into_writer();
        let world = Arc::clone(writer.world());
        let rebuilt = Server::resimulate(
            writer,
            Box::new(EchoLogic),
            0,
            &PrefabRegistry::new(),
            &log,
            &InputLog::new(),
            u64::MAX,
        )
        .unwrap();
        assert_eq!(rebuilt.entries(), server.ops().entries());
        assert_eq!(world.voxel_hash(), server.world().voxel_hash());
    }

    /// Asks the host, at tick 0, for a ray and a box the world refuses, and records the
    /// answers.
    struct AskOutOfRange(Arc<Mutex<Option<Answers>>>);

    /// The ray's and the count's answers.
    type Answers = (Option<Hit>, Vec<(MaterialId, u64)>);

    impl Logic for AskOutOfRange {
        fn init(&mut self, _: &mut dyn Host, _: u64) {}
        fn tick(&mut self, host: &mut dyn Host, _: u64, _: &[ClientInput]) -> TickOutput {
            let o = center_of_voxel([0, 0, 0]);
            let ray = host.raycast(o, [256, 0, 0], (1 << 22) + 1);
            let count = host.count_in_box(VoxelCoord([0; 3]), VoxelCoord([1024, 0, 0]));
            *self.0.lock().unwrap() = Some((ray, count));
            TickOutput::default()
        }
    }

    /// Through the server's `Host` a refused ray reads as no hit and a refused box as an
    /// empty count, though the same in-range ray meets rock at once.
    #[test]
    fn refused_queries_read_as_no_hit_and_an_empty_count() {
        let (writer, _) = solid3_world().into_writer();
        let world = Arc::clone(writer.world());
        let o = center_of_voxel([0, 0, 0]);
        assert!(world.raycast(o, [256, 0, 0], 1 << 22).unwrap().is_some());
        assert!(world.raycast(o, [256, 0, 0], (1 << 22) + 1).is_err());
        let seen = Arc::new(Mutex::new(None));
        let mut server = Server::new(writer, Box::new(AskOutOfRange(seen.clone())), 0);
        server.tick();
        assert_eq!(*seen.lock().unwrap(), Some((None, Vec::new())));
    }

    /// A drop and a removal of 4 097 cells are refused on the server, announced as refused,
    /// and an owned client stays in step.
    #[test]
    fn region_ops_over_the_cell_cap_are_refused_on_the_server_and_an_owned_client() {
        let cells: Vec<CellCoord> = (0..4097)
            .map(|i| CellCoord([i % 16 - 8, (i / 16) % 16 - 8, i / 256 - 8]))
            .collect();
        let mut server = Server::new(solid3_world().into_writer().0, Box::new(EchoLogic), 0);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::owned(solid3_world(), near);
        server.submit(Op::Drop {
            cells: cells.clone(),
            max_drop: 8,
            yield_below: 0,
        });
        server.submit(Op::Remove {
            cells,
            rubble: 3,
            fraction: (1, 4),
            max_depth: 16,
        });
        let report = server.tick();
        assert_eq!((report.applied, report.refused), (0, 2), "{report:?}");
        let events = client.poll();
        let refused: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::Refused { error, .. } => Some(*error),
                _ => None,
            })
            .collect();
        let cap = EditError::OutOfRange {
            what: Field::RegionCells,
        };
        assert_eq!(refused, [cap, cap]);
        assert!(!client.desynced(), "{events:?}");
        assert_eq!(client.world().voxel_hash(), server.world().voxel_hash());
        assert_eq!(server.world().voxel_hash(), solid3_world().voxel_hash());
    }

    /// Asks the host's support query with `n` copies of one floor cell and records the
    /// steps it reports.
    struct AskSupport(u64, Arc<Mutex<Option<SupportAnswer>>>);

    /// The query's regions and steps.
    type SupportAnswer = (Vec<Region>, u64);

    impl Logic for AskSupport {
        fn init(&mut self, _: &mut dyn Host, _: u64) {}
        fn tick(&mut self, host: &mut dyn Host, _: u64, _: &[ClientInput]) -> TickOutput {
            let changed = vec![CellCoord([2, 2, 0]); self.0 as usize];
            *self.1.lock().unwrap() = Some(host.unsupported_with_steps(&changed));
            TickOutput::default()
        }
    }

    /// The server's support query refuses a `changed` list longer than one in-range edit can
    /// change, `(1 024 / 8 + 1)^3 = 2 146 689` cells at the default limits: one cell more
    /// reads as no regions and no steps; at the cap the query runs.
    #[test]
    fn a_changed_list_past_the_cap_reads_as_no_regions() {
        let cap = max_changed_cells(&crate::test_logic::slab_world());
        assert_eq!(cap, 2_146_689);
        for (n, runs) in [(cap + 1, false), (cap, true)] {
            let (writer, _) = crate::test_logic::slab_world().into_writer();
            let seen = Arc::new(Mutex::new(None));
            let mut server = Server::new(writer, Box::new(AskSupport(n, seen.clone())), 0);
            server.tick();
            let (regions, steps) = seen.lock().unwrap().take().unwrap();
            assert!(regions.is_empty());
            // The cell and its six neighbours are 7 candidates; it and its four floor
            // neighbours each start a flood that is anchored at once on the extent's bottom
            // face (1 cell each); the cells below and above are outside the extent and air.
            assert_eq!(steps, if runs { 7 + 5 } else { 0 }, "{n} cells");
        }
    }

    /// One applied op broadcast to four clients costs the allocations of one encode and no
    /// more: every client's queue holds the same bytes, and each decodes to the message.
    #[test]
    fn a_broadcast_encodes_once_and_copies_nothing_per_client() {
        let carves = seeded_carves(0x0052, 1);
        let (writer, _) = solid3_world().into_writer();
        let world = Arc::clone(writer.world());
        let mut server = Server::new(writer, Box::new(EchoLogic), 0);
        let (near, far) = mem_pair();
        server.attach(far);
        let mut client = Client::shared(world, near);
        server.submit(carves[0]);
        server.tick();
        let msg = client
            .poll()
            .into_iter()
            .find_map(|e| match e {
                Event::Applied {
                    tick,
                    seq,
                    op,
                    result,
                } => Some(Message::Applied {
                    tick,
                    seq,
                    op,
                    result,
                }),
                _ => None,
            })
            .expect("the carve applied");

        let pairs: Vec<_> = (0..4).map(|_| mem_pair()).collect();
        let (ours, theirs): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
        let ours: Vec<Box<dyn Channel + Send + Sync>> = ours
            .into_iter()
            .map(|e| Box::new(e) as Box<dyn Channel + Send + Sync>)
            .collect();
        // The first message on a fresh queue allocates the queue's block; send one first so
        // the measured broadcast counts only what the broadcast itself allocates.
        broadcast(&ours, &msg);
        for t in &theirs {
            assert!(t.try_recv().is_some());
        }

        let before = counting::allocations();
        let alone: Arc<[u8]> = msg.encode().into();
        let one_encode = counting::allocations() - before;
        let before = counting::allocations();
        broadcast(&ours, &msg);
        let broadcast_allocs = counting::allocations() - before;
        assert_eq!(
            broadcast_allocs, one_encode,
            "allocations of a 4-client broadcast"
        );

        let got: Vec<Arc<[u8]>> = theirs
            .iter()
            .map(|t| t.try_recv().expect("broadcast"))
            .collect();
        for g in &got {
            assert!(
                Arc::ptr_eq(g, &got[0]),
                "one allocation shared by every client"
            );
            assert_eq!(**g, *alone);
            assert_eq!(Message::decode(g).as_ref(), Ok(&msg));
        }
    }

    /// Diagonal capsule carve on a `3x3x3` 2-material `Brick::Full` world updates only
    /// touched chunks, reading strictly fewer voxel arrays than `update_aabb` (`27` chunks).
    #[test]
    fn diagonal_capsule_carve_reads_only_touched_chunks_in_coarse_update() {
        use svet_world::{ChunkExtent, EditOp, FIXED_ONE, FnSource, Material, MaterialTable, Mode};
        let mut tbl = MaterialTable::new();
        let (rock, dirt) = (
            tbl.push(Material::named("rock")),
            tbl.push(Material::named("dirt")),
        );
        let src = FnSource(
            move |[x, y, z]: [i32; 3]| {
                if (x + y + z) & 1 == 0 { rock } else { dirt }
            },
        );
        let make = || World::generate(ChunkExtent::new([0; 3], [3; 3]), &src, &tbl);
        let cap = EditOp::capsule(
            Fixed3([8 * FIXED_ONE; 3]),
            Fixed3([180 * FIXED_ONE; 3]),
            2 * FIXED_ONE,
            Mode::Carve,
        );
        let mut srv = Server::new(make().into_writer().0, Box::new(EchoLogic), 7);
        srv.submit(Op::Edit(cap));
        assert_eq!(srv.tick().applied, 1);
        let (mut w, _) = make().into_writer();
        let (mut tg, mut ag) = (CoarseGrid::build(w.world()), CoarseGrid::build(w.world()));
        let res = w.apply(&cap).unwrap();
        assert!(res.touched.len() < 27);
        let t = tg.update_with_stats(w.world(), &res).1.voxel_arrays_read;
        let a = ag
            .update_aabb_with_stats(w.world(), res.aabb)
            .1
            .voxel_arrays_read;
        assert!(a > 0);
        assert_eq!(srv.coarse_voxel_arrays_read, t);
        assert!(srv.coarse_voxel_arrays_read < a);
        assert_eq!(*srv.coarse(), CoarseGrid::build(srv.world()));
    }
}

/// Allocations made on each thread, counted for the broadcast's no-copy test.
#[cfg(test)]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<u64> = const { Cell::new(0) };
    }

    /// The system allocator, counting each allocation and reallocation on the calling thread.
    pub struct Counting;

    // SAFETY: every call forwards to `System` unchanged; the count is a side effect that
    // never allocates (a const-initialised thread-local `Cell`).
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            // SAFETY: the caller upholds `alloc`'s contract, which `System` shares.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` came from `System` through `alloc` or `realloc` with `layout`.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            // SAFETY: as `dealloc`, and the caller upholds `realloc`'s size contract.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    /// Allocations and reallocations this thread has made so far.
    pub fn allocations() -> u64 {
        COUNT.with(Cell::get)
    }
}

#[cfg(test)]
#[global_allocator]
static ALLOC: counting::Counting = counting::Counting;
