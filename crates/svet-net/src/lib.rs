//! The simulation split (ADR-0007, ADR-0010): a server that owns the authoritative world and
//! its op log, a byte channel to clients, the game's logic behind a trait, and clients that
//! either share the server's world or own a copy and check every result against the server's.
//!
//! The server reads no clock: a tick is a counter the caller advances by calling
//! [`Server::tick`]. Clients send opaque input bytes; once per tick the server drains them,
//! hands them to the [`Logic`], applies the ops the logic requests through a [`Host`], logs
//! the inputs and the applied ops, and announces every result. Ops may also be submitted
//! directly on the host side with [`Server::submit`]; they apply before the logic's tick.
//!
//! ```
//! use std::sync::Arc;
//! use svet_net::*;
//! use svet_world::*;
//!
//! let mut table = MaterialTable::new();
//! let rock = table.push(Material::named("rock"));
//! let extent = ChunkExtent::new([-1, -1, -1], [1, 1, 1]);
//! let (writer, _residency) = World::generate(extent, &UniformSource(rock), &table).into_writer();
//! let mut server = Server::new(writer, Box::new(NoLogic), 0);
//! let (near, far) = mem_pair();
//! server.attach(far);
//! let mut client = Client::shared(Arc::clone(server.world()), near);
//! server.submit(EditOp::sphere(center_of_voxel([0, 0, 0]), 2 * FIXED_ONE, Mode::Carve));
//! server.tick();
//! let events = client.poll();
//! assert!(matches!(&events[..], [Event::Applied { seq: 0, result: OpResult::Edit(r), .. }] if r.changed_from == [(rock, 33)]));
//! ```
// A HashMap or HashSet iterates in a per-process random order; an iteration whose order
// reaches a result breaks determinism. Each allowed site sorts or folds order-free.
#![deny(clippy::iter_over_hash_type)]

mod channel;
mod client;
mod logic;
pub mod message;
mod server;
#[cfg(feature = "sim")]
pub mod sim;
#[cfg(feature = "test-support")]
pub mod test_logic;
mod world_host;

pub use channel::{Channel, Endpoint, mem_pair};
pub use client::{Client, ClientWorld, Event};
pub use logic::{ClientInput, Host, Logic, LogicError, NoLogic, TickOutput, cells_in};
pub use server::{ResimError, Server, TickReport, max_changed_cells};
pub use world_host::WorldHost;
