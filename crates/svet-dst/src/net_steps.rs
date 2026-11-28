//! The net runner: a [`Server`] running [`DstLogic`] on a copy of the generated world, two
//! owned clients and one shared client, each over a [`MemChannel`] pair relayed by the
//! harness, and a walker on the server's world (`sim_steps`).
//!
//! Clients attach in order: 0 and 1 owned (each on its own copy of the generated world, with
//! the scenario's prefabs registered), 2 shared. Each client's messages pass through the
//! harness in both directions (`Link`), which is where the planted desync rewrites one
//! applied op for client 0. After every tick each client polls, then the `Clients` invariant
//! is checked; at the end of the run, `Resim` and the walker's replay.

use std::sync::Arc;

use svet_net::test_logic::{SeededLogic, op_bytes};
use svet_net::{
    Channel, Client, ClientInput, Endpoint, Event, Host, Logic, MemChannel, Message, Server,
    TickOutput, TickReport, cells_in,
};
use svet_world::wire::{Reader, decode_op};
use svet_world::{EditOp, InputLog, LogFile, Mode, Op, OpLog, World};

use crate::report::{Invariant, Plant, Summary};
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

/// The harness's two ends of one client's relay: `up` talks to the server's endpoint, `down`
/// to the client's.
struct Link {
    up: Endpoint,
    down: Endpoint,
}

impl Link {
    /// Everything the client sent, to the server.
    fn pump_up(&self) {
        while let Some(b) = self.down.try_recv() {
            self.up.send(b);
        }
    }

    /// Everything the server sent, to the client; an applied `corrupt` op goes with its mode
    /// turned wrong. Returns whether it did.
    fn pump_down(&self, corrupt: Option<&Op>) -> bool {
        let mut done = false;
        while let Some(b) = self.up.try_recv() {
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
pub struct NetRunner {
    spec: WorldSpec,
    logic_seed: u64,
    server: Server,
    clients: Vec<Client>,
    links: Vec<Link>,
    ids: Vec<u64>,
    walker: Walker,
    plant: Option<Arm>,
    /// The planted input's step and op, until the next tick corrupts it or finds it refused.
    candidate: Option<(usize, Op)>,
    /// The step the plant fired at: the input whose applied op was corrupted.
    pub fired: Option<usize>,
    pub step: usize,
}

impl NetRunner {
    /// A server on a copy of `start`'s world with its logic seeded by `logic_seed`, and the
    /// three clients attached.
    pub fn new(start: &Start, logic_seed: u64, plant: Option<Arm>) -> Self {
        let (prefabs, ids) = start.registry();
        let world = Arc::new(start.world());
        let mut server = Server::with_prefabs(
            Arc::clone(&world),
            prefabs.clone(),
            Box::new(DstLogic::default()),
            logic_seed,
        );
        let mut clients = Vec::new();
        let mut links = Vec::new();
        for i in 0..crate::scenario::CLIENTS {
            let (server_end, up) = MemChannel::pair();
            let (down, client_end) = MemChannel::pair();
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
            links.push(Link { up, down });
        }
        Self {
            spec: start.spec,
            logic_seed,
            server,
            clients,
            links,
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
            Step::Edit { .. } | Step::Stamp { .. } | Step::Collapse(_) => {
                panic!("a world step ({step}) in a net scenario")
            }
        }
    }

    /// One server tick: the clients' inputs relayed up, the tick, its messages relayed down
    /// (the planted corruption on client 0's link), every client polled, then the checks.
    fn tick(&mut self) -> Result<String, (Invariant, String)> {
        for l in &self.links {
            l.pump_up();
        }
        let report = self.server.tick();
        let candidate = self.candidate.take();
        for (i, l) in self.links.iter().enumerate() {
            let corrupt = candidate.as_ref().filter(|_| i == 0).map(|(_, op)| op);
            if l.pump_down(corrupt) {
                self.fired = candidate.as_ref().map(|(s, _)| *s);
                self.plant = None;
            }
        }
        let events: Vec<Vec<Event>> = self.clients.iter_mut().map(Client::poll).collect();
        self.check_clients(&report, &events)?;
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
            if let Some(Event::Desync { seq, ours, theirs }) =
                ev.iter().find(|e| matches!(e, Event::Desync { .. }))
            {
                let ours = ours
                    .as_ref()
                    .map_or("refused".into(), |r| counts(&r.edit_result().changed_from));
                return fail(format!(
                    "client {i} desynced at seq {seq}: ours {ours}, the server's {}",
                    counts(&theirs.edit_result().changed_from)
                ));
            }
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

    /// The end-of-run checks: `Resim`, then the walker's replay (which fails at its move's
    /// step).
    /// `n` is the run's step count, where `Resim` fails.
    pub fn finish(&self, start: &Start, n: usize) -> Result<(), (usize, (Invariant, String))> {
        self.check_resim(start).map_err(|e| (n, e))?;
        self.walker
            .check_replay(start, self.server.ops(), self.server.prefabs())
    }

    fn check_resim(&self, start: &Start) -> Result<(), (Invariant, String)> {
        let fail = |d: String| Err((Invariant::Resim, d));
        let ops = self.server.ops();
        let file = LogFile {
            seed: self.spec.noise_seed,
            source_version: SOURCE_VERSION,
            extent: self.spec.extent(),
            ops: ops.clone(),
            inputs: self.server.inputs().clone(),
            prefabs: self.server.prefabs().subset(ops.prefab_ids()),
        };
        let back = match LogFile::decode(&file.encode()) {
            Ok(b) if b == file => b,
            Ok(_) => return fail("the log file decodes to a different file".into()),
            Err(e) => return fail(format!("the log file does not decode: {e}")),
        };
        let again = Server::resimulate(
            Arc::new(start.world()),
            Box::new(DstLogic::default()),
            self.logic_seed,
            &back.prefabs,
            &back.ops,
            &back.inputs,
        );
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
        let fresh = start.world();
        let _ = fresh.replay(&back.ops, &back.prefabs);
        let (h, live) = (fresh.voxel_hash(), self.server.world().voxel_hash());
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
        Summary {
            steps,
            ops: ops.len(),
            voxel_hash: self.server.world().voxel_hash(),
            log_bytes,
        }
    }

    /// The walker's moves so far.
    pub fn moves(&self) -> usize {
        self.walker.moves()
    }
}

/// Counts per material as a step line prints them.
fn counts(c: &[(svet_world::MaterialId, u32)]) -> String {
    let parts: Vec<String> = c.iter().map(|(m, n)| format!("{m}: {n}")).collect();
    format!("{{{}}}", parts.join(", "))
}
