//! The net runner: a [`Server`] running [`DstLogic`] on a copy of the generated world, two
//! owned clients and one shared client, each over a [`SimNet`] pair to the harness and a
//! [`mem_pair`] from it, and a walker on the server's world (`sim_steps`).
//!
//! Clients attach in order: 0 and 1 owned (each on its own copy of the generated world, with
//! the scenario's prefabs registered), 2 shared. Each client's messages pass through the
//! harness in both directions (`Link`), which is where the planted desync rewrites one
//! applied op for client 0 and where the tap records what each client is handed. The net
//! advances to the server's tick before each tick. After every tick each client polls, then
//! the `Clients` invariant is checked: without faults, every tick's messages exactly; after a
//! [`Step::Fault`], as `fault_steps` states, with 16 ticks of drain at the end. At the end of
//! the run, `Resim` and the walker's replay.

use std::sync::Arc;

use svet_net::sim::{Faults, SimEndpoint, SimNet};
use svet_net::test_logic::{SeededLogic, op_bytes};
use svet_net::{
    Channel, Client, ClientInput, Endpoint, Event, Host, Logic, Server, TickOutput, TickReport,
    cells_in, mem_pair, message::Message,
};
use svet_world::wire::{Reader, decode_op};
use svet_world::{EditOp, InputLog, LogFile, Mode, Op, OpLog, World};

use crate::fault_steps::{DRAIN, NET_SALT, Tap, replayed_below};
use crate::report::{Invariant, NetReading, Plant, Summary};
use crate::scenario::{Act, SOURCE_VERSION, Step, WorldSpec};
use crate::sim_steps::Walker;
use crate::world_steps::{Arm, Start};

/// The rubble a removal after a logic's carve leaves.
const RUBBLE: svet_world::MaterialId = 2;

/// The harness's logic. An empty input is [`SeededLogic`]'s: one 1 m carve at a centre from
/// its seeded state, broadcasting the state's 8 bytes. Any other input is one op in the wire
/// encoding, applied through the host, broadcasting one outcome byte (1 applied, 2 refused,
/// 3 undecodable); after an applied carve it asks the host's support query over the carve's
/// cells and removes each region it reports, a quarter of it left as rubble.
#[derive(Default)]
pub struct DstLogic {
    seeded: SeededLogic,
}

impl Logic for DstLogic {
    fn init(&mut self, host: &mut dyn Host, seed: u64) {
        self.seeded.init(host, seed);
    }

    fn tick(&mut self, host: &mut dyn Host, tick: u64, inputs: &[ClientInput]) -> TickOutput {
        let mut broadcast = Vec::new();
        for input in inputs {
            if input.bytes.is_empty() {
                let out = self.seeded.tick(host, tick, std::slice::from_ref(input));
                broadcast.extend(out.broadcast);
                continue;
            }
            let mut r = Reader::new(&input.bytes);
            let op = match decode_op(&mut r) {
                Ok(op) if r.is_empty() => op,
                _ => {
                    broadcast.push(3);
                    continue;
                }
            };
            let carve = matches!(
                op,
                Op::Edit(EditOp {
                    mode: Mode::Carve,
                    ..
                })
            );
            match host.apply(op) {
                Ok(res) => {
                    broadcast.push(1);
                    if carve {
                        for region in host.unsupported(&cells_in(res.aabb())) {
                            let _ = host.apply(Op::Remove {
                                cells: region.cells,
                                rubble: RUBBLE,
                                fraction: (1, 4),
                                max_depth: 16,
                            });
                        }
                    }
                }
                Err(_) => broadcast.push(2),
            }
        }
        TickOutput { broadcast }
    }
}

/// `act`'s op, a tool resolved against `world`, a stamp's prefab by its index into `ids`.
pub fn act_op(act: Act, world: &World, ids: &[u64]) -> Op {
    match act {
        Act::Edit { .. } => Op::Edit(act.step().edit_op(world).expect("an edit")),
        Act::Stamp { prefab, rot, at } => Op::Stamp {
            prefab: ids[usize::from(prefab)],
            origin: svet_world::VoxelCoord(at),
            rot,
            policy: svet_world::StampPolicy::Overwrite,
            region: None,
        },
    }
}

/// The edit with its mode turned wrong: a carve fills material 1, a fill or a replace carves.
fn wrong_mode(op: &Op) -> Option<Op> {
    let Op::Edit(e) = op else {
        return None;
    };
    let mode = match e.mode {
        Mode::Carve => Mode::Fill(1),
        Mode::Fill(_) | Mode::Replace { .. } => Mode::Carve,
    };
    Some(Op::Edit(EditOp { mode, ..*e }))
}

/// The harness's two ends of one client's relay: `up` talks to the server's endpoint over the
/// net, `down` to the client's; `tap` records the seqs handed down.
struct Link {
    up: SimEndpoint,
    down: Endpoint,
    tap: Tap,
}

impl Link {
    /// Everything the client sent, to the server.
    fn pump_up(&self) {
        while let Some(b) = self.down.try_recv() {
            self.up.send(b);
        }
    }

    /// Everything the server sent that the net delivers now, to the client, recorded by the
    /// tap at `step`; an applied `corrupt` op goes with its mode turned wrong. Returns whether
    /// it did.
    fn pump_down(&mut self, corrupt: Option<&Op>, step: usize) -> bool {
        let mut done = false;
        while let Some(b) = self.up.try_recv() {
            self.tap.hand(&b, step);
            if let (Some(want), false) = (corrupt, done)
                && let Ok(Message::Applied {
                    tick,
                    seq,
                    op,
                    result,
                }) = Message::decode(&b)
                && op == *want
                && let Some(op) = wrong_mode(&op)
            {
                done = true;
                let m = Message::Applied {
                    tick,
                    seq,
                    op,
                    result,
                };
                self.down.send(m.encode().into());
                continue;
            }
            self.down.send(b);
        }
        done
    }
}

/// The server, its clients and their links, the walker, and the planted desync's state.
pub struct NetRunner<'a> {
    start: &'a Start,
    spec: WorldSpec,
    logic_seed: u64,
    server: Server,
    clients: Vec<Client>,
    links: Vec<Link>,
    net: SimNet,
    /// The faults of the last [`Step::Fault`], once one ran.
    faults: Option<Faults>,
    /// Every event each client polled since the first fault step.
    seen: Vec<Vec<Event>>,
    /// Whether each client raised `Lost`, and the seq it expected.
    raised: Vec<Option<u32>>,
    /// The shared client's next seq at the first fault step: the seqs before it were checked
    /// tick by tick, the ones from it on are in `seen`.
    seen_from: u32,
    ids: Vec<u64>,
    walker: Walker,
    plant: Option<Arm>,
    /// The planted input's step and op, until the next tick corrupts it or finds it refused.
    candidate: Option<(usize, Op)>,
    /// The step the plant fired at: the input whose applied op was corrupted.
    pub fired: Option<usize>,
    /// The step being run, from 1; 0 before the first.
    pub step: usize,
}

impl<'a> NetRunner<'a> {
    /// A server on a copy of `start`'s world with its logic seeded by `logic_seed`, the net's
    /// draws seeded from it too, and the three clients attached.
    pub fn new(start: &'a Start, logic_seed: u64, plant: Option<Arm>) -> Self {
        let (prefabs, ids) = start.registry();
        let (writer, _) = start.world().into_writer();
        let world = Arc::clone(writer.world());
        let mut server = Server::with_prefabs(
            writer,
            prefabs.clone(),
            Box::new(DstLogic::default()),
            logic_seed,
        );
        let mut clients = Vec::new();
        let mut links = Vec::new();
        let net = SimNet::new(logic_seed ^ NET_SALT);
        for i in 0..crate::scenario::CLIENTS {
            let (server_end, up) = net.pair();
            let (down, client_end) = mem_pair();
            server.attach(server_end);
            let client = if i < 2 {
                let mut c = Client::owned(start.world(), client_end);
                for p in start.prefabs() {
                    c.register_prefab(p)
                        .expect("the scenario's prefabs are distinct");
                }
                c
            } else {
                Client::shared(Arc::clone(&world), client_end)
            };
            clients.push(client);
            links.push(Link {
                up,
                down,
                tap: Tap::default(),
            });
        }
        let n = usize::from(crate::scenario::CLIENTS);
        Self {
            start,
            spec: start.spec,
            logic_seed,
            server,
            clients,
            links,
            net,
            faults: None,
            seen: vec![Vec::new(); n],
            raised: vec![None; n],
            seen_from: 0,
            ids: ids.to_vec(),
            walker: Walker::default(),
            plant,
            candidate: None,
            fired: None,
            step: 0,
        }
    }

    /// Whether the desync plant is armed at this step.
    fn armed(&self) -> bool {
        match self.plant {
            Some(Arm::From(Plant::Desync, from)) => self.step >= from,
            Some(Arm::At(Plant::Desync, at)) => self.step == at,
            _ => false,
        }
    }

    /// Runs step `self.step` and returns its line's summary.
    pub fn run(&mut self, step: &Step) -> Result<String, (Invariant, String)> {
        let world = Arc::clone(self.server.world());
        match *step {
            Step::Input { client, act } => {
                let op = act.map(|a| act_op(a, &world, &self.ids));
                let bytes = op.clone().map(op_bytes).unwrap_or_default();
                self.clients[usize::from(client)].send_input(bytes);
                if self.candidate.is_none()
                    && let Some(op) = op.filter(|o| wrong_mode(o).is_some())
                    && self.armed()
                {
                    self.candidate = Some((self.step, op));
                }
                Ok("sent".into())
            }
            Step::Submit(act) => {
                let seq = self.server.submit(act_op(act, &world, &self.ids));
                Ok(format!("seq {seq}"))
            }
            Step::Move(input) => {
                // Entries, not `len()` (ops only): the replay slices the entries.
                let ops = self.server.ops().entries().len();
                self.walker.step(&world, &input, self.step, ops)
            }
            Step::Tick => self.tick(),
            Step::Fault(f) => {
                if self.faults.is_none() {
                    self.seen_from = self.clients[2].next_seq();
                }
                self.net.set_all_faults(f);
                self.faults = Some(f);
                Ok("set".into())
            }
            Step::Edit { .. } | Step::Stamp { .. } | Step::Collapse(_) => {
                panic!("a world step ({step}) in a net scenario")
            }
        }
    }

    /// One server tick: the clients' inputs relayed up, the tick, its messages relayed down
    /// (the planted corruption on client 0's link), every client polled, then the checks.
    fn tick(&mut self) -> Result<String, (Invariant, String)> {
        self.net.advance(self.server.current_tick());
        for l in &self.links {
            l.pump_up();
        }
        let report = self.server.tick();
        let candidate = self.candidate.take();
        for (i, l) in self.links.iter_mut().enumerate() {
            let corrupt = candidate.as_ref().filter(|_| i == 0).map(|(_, op)| op);
            if l.pump_down(corrupt, self.step) {
                self.fired = candidate.as_ref().map(|(s, _)| *s);
                self.plant = None;
            }
        }
        let events: Vec<Vec<Event>> = self.clients.iter_mut().map(Client::poll).collect();
        if self.faults.is_some() {
            self.check_faulty(events)?;
        } else {
            self.check_clients(&report, &events)?;
        }
        Ok(format!(
            "applied {} refused {} inputs {}",
            report.applied, report.refused, report.inputs
        ))
    }

    /// The `Clients` invariant after a tick.
    fn check_clients(
        &self,
        report: &TickReport,
        events: &[Vec<Event>],
    ) -> Result<(), (Invariant, String)> {
        let fail = |d: String| Err((Invariant::Clients, d));
        let server_hash = self.server.world().voxel_hash();
        for (i, (c, ev)) in self.clients.iter().zip(events).enumerate().take(2) {
            desync(i, ev)?;
            let h = c.world().voxel_hash();
            if h != server_hash {
                return fail(format!(
                    "client {i} voxel hash {h:#018x}, the server's {server_hash:#018x}"
                ));
            }
        }
        let shared = &events[2];
        let tick = report.tick;
        let mut applied = Vec::new();
        let mut refused = 0;
        for e in shared {
            match e {
                Event::Applied {
                    tick: t, seq, op, ..
                } if *t == tick => applied.push((*seq, op)),
                Event::Refused { tick: t, .. } if *t == tick => refused += 1,
                Event::Logic { tick: t, .. } if *t == tick => {}
                e => return fail(format!("the shared client got {e:?} in tick {tick}")),
            }
        }
        let logged: Vec<(u32, &Op)> = self
            .server
            .ops()
            .entries()
            .iter()
            .filter(|e| e.tick() == tick)
            .filter_map(|e| e.op().map(|op| (e.seq(), op)))
            .collect();
        if applied.len() != report.applied as usize || refused != report.refused {
            return fail(format!(
                "the shared client saw {} applied and {refused} refused, the report {} and {}",
                applied.len(),
                report.applied,
                report.refused
            ));
        }
        if applied != logged {
            let seqs = |v: &[(u32, &Op)]| v.iter().map(|p| p.0).collect::<Vec<_>>();
            return fail(format!(
                "the shared client's applied seqs {:?}, the op log's {:?}",
                seqs(&applied),
                seqs(&logged)
            ));
        }
        for (i, ev) in events.iter().enumerate().take(2) {
            if ev != shared {
                return fail(format!(
                    "client {i} saw {} events, the shared client {}",
                    ev.len(),
                    shared.len()
                ));
            }
        }
        Ok(())
    }

    /// The `Clients` invariant after a poll under faults: no desync; no `Lost` on a lossless
    /// link; each client's first `Lost` exactly where and as its tap's first gap shows, and an
    /// owned client's world then the server's log replayed below the seq it expected.
    fn check_faulty(&mut self, events: Vec<Vec<Event>>) -> Result<(), (Invariant, String)> {
        let fail = |d: String| Err((Invariant::Clients, d));
        let lossless = self.faults.is_some_and(|f| f.lossless());
        for (i, ev) in events.into_iter().enumerate() {
            let owned = i < 2;
            if owned {
                desync(i, &ev)?;
            }
            let lost = ev.iter().find_map(|e| match *e {
                Event::Lost { expected, got } => Some((expected, got)),
                _ => None,
            });
            if lossless && let Some((e, g)) = lost {
                return fail(format!(
                    "client {i} lost seq {e} (got {g}) on a lossless link"
                ));
            }
            let gap = self.links[i].tap.gap.filter(|g| g.step == self.step);
            if self.raised[i].is_none() {
                match (lost, gap) {
                    (None, None) => {}
                    (Some((e, g)), Some(gap)) if (e, g) == (gap.expected, gap.got) => {
                        self.raised[i] = Some(e);
                        if owned {
                            self.check_below(i, e)?;
                        }
                    }
                    (l, g) => {
                        return fail(format!(
                            "client {i} raised Lost {l:?}, its link's first gap {:?}",
                            g.map(|g| (g.expected, g.got))
                        ));
                    }
                }
            }
            self.seen[i].extend(ev);
        }
        Ok(())
    }

    /// Owned client `i`'s world equals the server's op log replayed below seq `below`.
    fn check_below(&self, i: usize, below: u32) -> Result<(), (Invariant, String)> {
        let w = replayed_below(
            self.start.world(),
            self.server.ops(),
            self.server.prefabs(),
            below,
        );
        let (h, want) = (self.clients[i].world().voxel_hash(), w.voxel_hash());
        if h != want {
            return Err((
                Invariant::Clients,
                format!(
                    "client {i} voxel hash {h:#018x}, the server's log below seq {below} {want:#018x}"
                ),
            ));
        }
        Ok(())
    }

    /// After the drain: the server's input log holds exactly what its links delivered; each
    /// owned client holds the log below the seq it lost, or below its next seq; on a lossless
    /// link both owned clients equal the server, every client polled the same events, and the
    /// shared client's applied ops are the op log's.
    fn check_end(&self) -> Result<(), (Invariant, String)> {
        let fail = |d: String| Err((Invariant::Clients, d));
        let arrived: u64 = self
            .links
            .iter()
            .map(|l| self.net.stats(l.up.outgoing()).received)
            .sum::<u64>();
        let logged = self.server.inputs().len() as u64;
        if logged != arrived {
            return fail(format!(
                "the input log holds {logged} inputs, the links delivered {arrived}"
            ));
        }
        for i in 0..2 {
            let below = self.raised[i].unwrap_or(self.clients[i].next_seq());
            self.check_below(i, below)?;
        }
        if !self.faults.is_some_and(|f| f.lossless()) {
            return Ok(());
        }
        let server_hash = self.server.world().voxel_hash();
        for (i, c) in self.clients.iter().enumerate().take(2) {
            let h = c.world().voxel_hash();
            if h != server_hash {
                return fail(format!(
                    "client {i} voxel hash {h:#018x} after the drain, the server's {server_hash:#018x}"
                ));
            }
        }
        let applied: Vec<(u32, &Op)> = self.seen[2]
            .iter()
            .filter_map(|e| match e {
                Event::Applied { seq, op, .. } => Some((*seq, op)),
                _ => None,
            })
            .collect();
        let entries = self.server.ops().entries();
        let first = self.seen_from;
        let logged: Vec<(u32, &Op)> = entries
            .iter()
            .filter(|e| e.seq() >= first)
            .filter_map(|e| e.op().map(|op| (e.seq(), op)))
            .collect();
        if applied != logged {
            return fail(format!(
                "the shared client applied {} ops after the drain, the op log holds {}",
                applied.len(),
                logged.len()
            ));
        }
        for i in 0..2 {
            if self.seen[i] != self.seen[2] {
                return fail(format!(
                    "client {i} saw {} events, the shared client {}",
                    self.seen[i].len(),
                    self.seen[2].len()
                ));
            }
        }
        Ok(())
    }

    /// The end-of-run checks: under faults the drain (16 ticks of `advance` and `poll`) and
    /// its checks, then `Resim`, then the walker's replay (which fails at its move's step).
    /// `n` is the run's step count, where the drain's checks and `Resim` fail.
    pub fn finish(&mut self, start: &Start, n: usize) -> Result<(), (usize, (Invariant, String))> {
        if self.faults.is_some() {
            let last = self.server.current_tick().saturating_sub(1);
            for k in 1..=DRAIN {
                self.net.advance(last + k);
                for l in &mut self.links {
                    l.pump_down(None, n);
                }
                let events: Vec<Vec<Event>> = self.clients.iter_mut().map(Client::poll).collect();
                self.check_faulty(events).map_err(|e| (n, e))?;
            }
            self.check_end().map_err(|e| (n, e))?;
        }
        self.check_resim(start).map_err(|e| (n, e))?;
        self.walker
            .check_replay(start, self.server.ops(), self.server.prefabs())
    }

    /// The session so far as a save: the server's op and input logs and the prefabs its
    /// stamps name.
    pub fn log_file(&self) -> LogFile {
        let ops = self.server.ops();
        LogFile {
            seed: self.spec.noise_seed,
            source_version: SOURCE_VERSION,
            extent: self.spec.extent(),
            ops: ops.clone(),
            inputs: self.server.inputs().clone(),
            prefabs: self.server.prefabs().subset(ops.prefab_ids()),
            materials: self.server.world().appended_materials(),
        }
    }

    /// The tick the server runs next: no entry of [`Self::log_file`] is at or past it.
    pub fn current_tick(&self) -> u64 {
        self.server.current_tick()
    }

    fn check_resim(&self, start: &Start) -> Result<(), (Invariant, String)> {
        let fail = |d: String| Err((Invariant::Resim, d));
        let ops = self.server.ops();
        let file = self.log_file();
        let back = match LogFile::decode(&file.encode()) {
            Ok(b) if b == file => b,
            Ok(_) => return fail("the log file decodes to a different file".into()),
            Err(e) => return fail(format!("the log file does not decode: {e}")),
        };
        let again = Server::resimulate(
            start.world().into_writer().0,
            Box::new(DstLogic::default()),
            self.logic_seed,
            &back.prefabs,
            &back.ops,
            &back.inputs,
            self.server.current_tick(),
        );
        let again = match again {
            Ok(again) => again,
            Err(e) => return fail(format!("the logs do not re-simulate: {e}")),
        };
        if again.encode() != ops.encode() {
            let (a, b) = (again.entries(), ops.entries());
            let i = (0..a.len().max(b.len()))
                .find(|&i| a.get(i) != b.get(i))
                .unwrap_or(0);
            return fail(format!(
                "re-simulation gives {} entries, live {}; first difference at entry {i}: {:?}, live {:?}",
                a.len(),
                b.len(),
                a.get(i).map(|e| (e.tick(), e.seq())),
                b.get(i).map(|e| (e.tick(), e.seq()))
            ));
        }
        let (mut fresh, _) = start.world().into_writer();
        let _ = fresh.replay(&back.ops, &back.prefabs);
        let (h, live) = (fresh.world().voxel_hash(), self.server.world().voxel_hash());
        if h != live {
            return fail(format!("replayed hash {h:#018x}, live {live:#018x}"));
        }
        Ok(())
    }

    /// The run's summary: the server's hash, its op log, input log and the walker's states.
    pub fn summary(&self, steps: usize) -> Summary {
        let ops: &OpLog = self.server.ops();
        let mut log_bytes = ops.encode();
        let inputs: &InputLog = self.server.inputs();
        log_bytes.extend(inputs.encode());
        self.walker.write_states(&mut log_bytes);
        let (mut dropped, mut sent) = (0, 0);
        for l in &self.links {
            for id in [l.up.outgoing(), l.up.incoming()] {
                let s = self.net.stats(id);
                dropped += s.dropped;
                sent += s.sent;
            }
        }
        Summary {
            steps,
            ops: ops.len(),
            voxel_hash: self.server.world().voxel_hash(),
            log_bytes,
            net: NetReading {
                lost: self.raised.iter().filter(|r| r.is_some()).count() as u32,
                duplicates: self.clients.iter().map(Client::duplicates).sum(),
                dropped,
                sent,
            },
        }
    }

    /// The walker's moves so far.
    pub fn moves(&self) -> usize {
        self.walker.moves()
    }
}

/// Fails `Clients` when owned client `i`'s events hold a desync.
fn desync(i: usize, ev: &[Event]) -> Result<(), (Invariant, String)> {
    if let Some(Event::Desync { seq, ours, theirs }) =
        ev.iter().find(|e| matches!(e, Event::Desync { .. }))
    {
        let ours = ours
            .as_ref()
            .map_or("refused".into(), |r| counts(&r.edit_result().changed_from));
        return Err((
            Invariant::Clients,
            format!(
                "client {i} desynced at seq {seq}: ours {ours}, the server's {}",
                counts(&theirs.edit_result().changed_from)
            ),
        ));
    }
    Ok(())
}

/// Counts per material as a step line prints them.
fn counts(c: &[(svet_world::MaterialId, u32)]) -> String {
    let parts: Vec<String> = c.iter().map(|(m, n)| format!("{m}: {n}")).collect();
    format!("{{{}}}", parts.join(", "))
}
