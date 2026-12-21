//! Clients: the receiving end of the server's announcements (ADR-0007).
//!
//! A shared client holds the server's own `Arc<World>` and reads results from the messages:
//! solo play, with no second world. An owned client holds its own world, applies every
//! applied op to it, and compares its result with the server's. On the first difference it
//! reports [`Event::Desync`] and stops applying: its world differs from the server's, and
//! every later result would differ for the same reason. An owned client resolves stamps in
//! its own [`PrefabRegistry`], which the application fills with the same prefabs as the
//! server's; a stamp of an id it lacks is refused on its side, which is a desync (ADR-0014).
//!
//! Every seq reaches a client once over a reliable channel (an `Applied`, a `Refused` or a
//! tick's `Boundary`), from 0 or from the seq of the server's `Start`. A client tracks the next
//! seq it expects. A seq below it is a duplicate (or a late copy), dropped and counted
//! ([`Client::duplicates`]); a seq above it means messages went missing: the client reports
//! [`Event::Lost`], and an owned client applies nothing after it ([`Client::desynced`]), since
//! its world lacks the missing ops. A shared client reports the gap the same way and keeps
//! reading: its world is the server's. A logic broadcast for a tick at or before the last one
//! seen is a duplicate as well. Ordering and retransmission are the transport's.

use std::sync::Arc;

use svet_world::{
    Dynamics, EditError, Op, OpResult, Prefab, PrefabRegistry, World, WorldWriter,
    prefab::PrefabCollision,
};

use crate::channel::Channel;
use crate::message::Message;

/// The world a client reads.
#[derive(Debug)]
pub enum ClientWorld {
    /// The server's world itself.
    Shared(Arc<World>),
    /// A copy the client keeps in step by applying every announced op through its own writer.
    Owned(WorldWriter),
}

/// What a client learns from one message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The server applied this op; `result` is the server's.
    Applied {
        /// The server tick the op was applied in.
        tick: u64,
        /// The op's sequence number.
        seq: u32,
        /// The op as the server applied it.
        op: Op,
        /// What the op changed, as the server reported it.
        result: OpResult,
    },
    /// The server refused this op; nothing changed.
    Refused {
        /// The server tick the op was refused in.
        tick: u64,
        /// The op's sequence number.
        seq: u32,
        /// The refused op.
        op: Op,
        /// Why the server refused it.
        error: EditError,
    },
    /// The logic's broadcast for a tick.
    Logic {
        /// The tick the broadcast belongs to.
        tick: u64,
        /// The broadcast, opaque to the engine.
        bytes: Vec<u8>,
    },
    /// An owned client's result for op `seq` differs from the server's. `ours` is `None`
    /// when the client's world refused the op. The client applies nothing after this.
    Desync {
        /// The op's sequence number.
        seq: u32,
        /// The client's own result, `None` when its world refused the op.
        ours: Option<OpResult>,
        /// The server's result.
        theirs: OpResult,
    },
    /// The client expected seq `expected` and got the later `got`: the messages between went
    /// missing. An owned client applies nothing after this.
    Lost {
        /// The seq the client expected next.
        expected: u32,
        /// The later seq that arrived.
        got: u32,
    },
}

/// A client: reads the server's messages from its channel endpoint into its world and
/// reports each as [`Event`]s.
pub struct Client {
    world: ClientWorld,
    endpoint: Box<dyn Channel + Send + Sync>,
    desynced: bool,
    prefabs: PrefabRegistry,
    dynamics: Option<Box<dyn Dynamics>>,
    /// The seq the next announcement should carry.
    next_seq: u32,
    /// Set once the seq `u32::MAX` was taken: no seq follows it.
    seqs_ended: bool,
    /// Whether any announcement or `Start` arrived yet; a `Start` after one is stale.
    started: bool,
    duplicates: u64,
    /// The tick of the last logic broadcast reported.
    last_logic: Option<u64>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("world", &self.world)
            .field("desynced", &self.desynced)
            .field("next_seq", &self.next_seq)
            .field("duplicates", &self.duplicates)
            .finish_non_exhaustive()
    }
}

/// What the seq rule makes of one announcement.
enum Slot {
    /// The expected seq.
    Next,
    /// Below the expected seq.
    Duplicate,
    /// Above it: `expected` went missing.
    Gap { expected: u32 },
}

impl Client {
    fn new(world: ClientWorld, endpoint: impl Channel + Send + Sync + 'static) -> Self {
        Self {
            world,
            endpoint: Box::new(endpoint),
            desynced: false,
            prefabs: PrefabRegistry::new(),
            dynamics: None,
            next_seq: 0,
            seqs_ended: false,
            started: false,
            duplicates: 0,
            last_logic: None,
        }
    }

    /// A client that reads the server's world, `world`, which must be the server's own, over
    /// `endpoint`, any [`Channel`].
    pub fn shared(world: Arc<World>, endpoint: impl Channel + Send + Sync + 'static) -> Self {
        Self::new(ClientWorld::Shared(world), endpoint)
    }

    /// A client that keeps its own `world` in step with the server's: it must start equal to
    /// the server's world, and every applied op is applied to it and its result compared.
    /// The client makes the world's own writer and applies the ops through it; nothing streams
    /// its residency (the handle is dropped).
    pub fn owned(world: World, endpoint: impl Channel + Send + Sync + 'static) -> Self {
        let (writer, _) = world.into_writer();
        Self::new(ClientWorld::Owned(writer), endpoint)
    }

    /// Attaches a deterministic rigid-body [`Dynamics`] handler for an owned client so it
    /// replays and verifies physics ops in lockstep with the server. Ignored by a shared client.
    pub fn with_dynamics(mut self, dynamics: Box<dyn Dynamics>) -> Self {
        self.dynamics = Some(dynamics);
        self
    }

    /// Mutable access to the attached [`Dynamics`] handler, if any.
    pub fn dynamics_mut(&mut self) -> Option<&mut (dyn Dynamics + 'static)> {
        self.dynamics.as_deref_mut()
    }

    /// Detaches and returns the attached [`Dynamics`] handler, if any.
    pub fn take_dynamics(&mut self) -> Option<Box<dyn Dynamics>> {
        self.dynamics.take()
    }

    /// Registers `prefab` for the stamps an owned client applies, and returns its id; a
    /// different prefab under an id already registered is refused. A shared client applies
    /// nothing and keeps the registry unused.
    pub fn register_prefab(&mut self, prefab: Arc<Prefab>) -> Result<u64, PrefabCollision> {
        self.prefabs.register(prefab)
    }

    /// The world this client reads.
    pub fn world(&self) -> &World {
        match &self.world {
            ClientWorld::Shared(w) => w,
            ClientWorld::Owned(w) => w.world(),
        }
    }

    /// An owned client's writer, so a test can make its world diverge from the server's; a
    /// shared client has none. Feature `test-support`.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn owned_writer(&mut self) -> Option<&mut svet_world::WorldWriter> {
        match &mut self.world {
            ClientWorld::Shared(_) => None,
            ClientWorld::Owned(w) => Some(w),
        }
    }

    /// The server's world, when this client shares it.
    pub fn shared_world(&self) -> Option<&Arc<World>> {
        match &self.world {
            ClientWorld::Shared(w) => Some(w),
            ClientWorld::Owned(_) => None,
        }
    }

    /// Sends one input to the server's logic. Panics when `bytes` exceeds `u16::MAX` bytes.
    pub fn send_input(&self, bytes: Vec<u8>) {
        self.endpoint.send(Message::Input { bytes }.encode().into());
    }

    /// True once an owned client has seen a result differ from the server's, or a seq go
    /// missing ([`Event::Lost`]).
    pub fn desynced(&self) -> bool {
        self.desynced
    }

    /// The seq the next announcement should carry: one past the last seq taken in order (or
    /// past a gap's later seq); `u32::MAX` once that seq itself was taken, the last there is.
    pub fn next_seq(&self) -> u32 {
        self.next_seq
    }

    /// Announcements and logic broadcasts dropped as duplicates (or late copies) so far.
    pub fn duplicates(&self) -> u64 {
        self.duplicates
    }

    /// The seq rule for an announcement of `seq`; moves the expected seq past it unless it is
    /// a duplicate.
    ///
    /// Seqs do not wrap: the server's counter is a `u32` its op log requires to ascend, so
    /// `u32::MAX` is the last seq a session can announce. Taking it ends the sequence
    /// (`seqs_ended`), the expected seq stays at `u32::MAX`, and every later announcement is
    /// a duplicate, whatever seq its bytes carry.
    fn slot(&mut self, seq: u32) -> Slot {
        self.started = true;
        let expected = self.next_seq;
        if self.seqs_ended || seq < expected {
            self.duplicates += 1;
            return Slot::Duplicate;
        }
        match seq.checked_add(1) {
            Some(next) => self.next_seq = next,
            None => {
                self.next_seq = seq;
                self.seqs_ended = true;
            }
        }
        if seq == expected {
            Slot::Next
        } else {
            Slot::Gap { expected }
        }
    }

    /// Every pending message, decoded, in arrival order. Bytes that do not decode as a
    /// server message are dropped, and so are duplicates (see the module documentation). A
    /// missing seq is reported as [`Event::Lost`] before the message that reveals it. An
    /// owned client applies each applied op to its world first and reports [`Event::Desync`]
    /// instead of [`Event::Applied`] when its result differs; once desynced (or after a
    /// `Lost`), applied ops pass through as [`Event::Applied`] with the server's result and
    /// are not applied.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(bytes) = self.endpoint.try_recv() {
            let Ok(msg) = Message::decode(&bytes) else {
                continue;
            };
            let seq = match &msg {
                Message::Applied { seq, .. }
                | Message::Refused { seq, .. }
                | Message::Boundary { seq, .. } => Some(*seq),
                Message::Event { tick, .. } => {
                    if self.last_logic.is_some_and(|t| *tick <= t) {
                        self.duplicates += 1;
                        continue;
                    }
                    self.last_logic = Some(*tick);
                    None
                }
                Message::Start { seq } => {
                    if !self.started {
                        self.started = true;
                        self.next_seq = *seq;
                    }
                    continue;
                }
                Message::Input { .. } => continue,
            };
            if let Some(seq) = seq {
                match self.slot(seq) {
                    Slot::Next => {}
                    Slot::Duplicate => continue,
                    Slot::Gap { expected } => {
                        if matches!(self.world, ClientWorld::Owned(_)) {
                            self.desynced = true;
                        }
                        events.push(Event::Lost { expected, got: seq });
                    }
                }
            }
            let event = match msg {
                Message::Applied {
                    tick,
                    seq,
                    op,
                    result,
                } => match self.check(&op, &result) {
                    Some(ours) => {
                        self.desynced = true;
                        Event::Desync {
                            seq,
                            ours,
                            theirs: result,
                        }
                    }
                    None => Event::Applied {
                        tick,
                        seq,
                        op,
                        result,
                    },
                },
                Message::Refused {
                    tick,
                    seq,
                    op,
                    error,
                } => Event::Refused {
                    tick,
                    seq,
                    op,
                    error,
                },
                Message::Event { tick, bytes } => Event::Logic { tick, bytes },
                Message::Boundary { .. } | Message::Start { .. } | Message::Input { .. } => {
                    continue;
                }
            };
            events.push(event);
        }
        events
    }

    /// For an owned, in-step client: applies `op` to its world and returns `Some` of its own
    /// result when that differs from `theirs`, or `Some(None)` when its world refuses the op.
    /// `None` otherwise, and always for a shared or desynced client.
    fn check(&mut self, op: &Op, theirs: &OpResult) -> Option<Option<OpResult>> {
        let ClientWorld::Owned(writer) = &mut self.world else {
            return None;
        };
        if self.desynced {
            return None;
        }
        match op.apply_with_dynamics(writer, &self.prefabs, self.dynamics.as_deref_mut()) {
            Ok(ours) => (ours != *theirs).then_some(Some(ours)),
            // The server applied what this world refuses: the worlds differ in residency, or
            // this client lacks the stamp's prefab.
            Err(_) => Some(None),
        }
    }
}
