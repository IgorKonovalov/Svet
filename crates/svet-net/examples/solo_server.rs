//! A solo session through the server and client split, in one process: the game's logic runs on
//! the server, a client sends it input bytes over an in-memory channel, the server applies the
//! ops the logic asks for, and the client hears every result. The op log replays the session on
//! a fresh world.
//!
//!     cargo run -p svet-net --example solo_server
//!
//! `docs/consumer-guide.md` quotes this file from its first `use` line, and
//! `scripts/check-guide-examples.mjs` holds the quote equal to it.

use svet_net::{Client, ClientInput, Event, Host, Logic, Server, TickOutput, mem_pair};
use svet_world::{ChunkExtent, EditOp, FIXED_ONE, Material, MaterialTable, Mode, Op, OpResult};
use svet_world::{PrefabRegistry, UniformSource, World, center_of_voxel};

/// The game's server logic: each input is a voxel as three bytes, dug out as a ball. A pure
/// function of its seed and its inputs, so a replay gives the same world.
struct Dig;

impl Logic for Dig {
    fn init(&mut self, _host: &mut dyn Host, _seed: u64) {}

    fn tick(&mut self, host: &mut dyn Host, _tick: u64, inputs: &[ClientInput]) -> TickOutput {
        let mut removed = 0u32;
        for input in inputs {
            let at = center_of_voxel([0, 1, 2].map(|k| i32::from(input.bytes[k])));
            let ball = EditOp::sphere(at, 3 * FIXED_ONE, Mode::Carve);
            if let Ok(OpResult::Edit(r)) = host.apply(Op::Edit(ball)) {
                removed += r.changed_from.iter().map(|&(_, n)| n).sum::<u32>();
            }
        }
        // The broadcast is the game's own bytes; the engine only carries them.
        TickOutput {
            broadcast: removed.to_le_bytes().to_vec(),
        }
    }
}

fn main() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let extent = ChunkExtent::new([0; 3], [1; 3]);
    let new_world = || World::generate(extent, &UniformSource(rock), &table);
    let mut server = Server::new(new_world().into_writer().0, Box::new(Dig), 7);
    let (near, far) = mem_pair();
    server.attach(far);
    // In solo the client shares the server's world; a remote one would own a copy.
    let mut client = Client::shared(server.world().clone(), near);

    for at in [[10, 10, 10], [12, 10, 10], [40, 40, 40]] {
        client.send_input(at.to_vec());
        server.tick();
        for event in client.poll() {
            match event {
                Event::Applied {
                    seq,
                    result: OpResult::Edit(r),
                    ..
                } => {
                    println!("op {seq}: removed {:?}", r.changed_from);
                }
                Event::Logic { tick, bytes } => println!("tick {tick}: the logic said {bytes:?}"),
                other => println!("{other:?}"),
            }
        }
    }

    // The op log is the session: replayed on a fresh world it gives the same voxels.
    let (mut replayed, _) = new_world().into_writer();
    let results = replayed.replay(server.ops(), &PrefabRegistry::new());
    assert!(results.iter().all(Result::is_ok));
    assert_eq!(replayed.world().voxel_hash(), server.world().voxel_hash());
    assert_eq!(server.ops().len(), 3);
}
