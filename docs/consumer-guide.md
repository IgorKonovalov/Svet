# The consumer guide

How a game uses the engine. The engine is a library workspace, not a framework (ADR-0001): a
game depends on the crates it needs, owns its loop and its entity model, and calls in. Each
section below is one crate, or a pair a game composes, with its example quoted whole from its
first `use` line. The examples are built by every test run and run in CI, and
`scripts/check-guide-examples.mjs` holds each quote equal to its file, so what is quoted here
compiles against today's API.

| Section | Crates | Example | Run it |
|---|---|---|---|
| [World and edits](#world-and-edits) | `svet-world` | `edit_and_query` | `cargo run -p svet-world --example edit_and_query` |
| [Render](#render) | `svet-render`, `svet-app` | `one_frame` | `cargo run -p svet-render --example one_frame` |
| [Movement](#movement) | `svet-sim` | `walk` | `cargo run -p svet-sim --example walk` |
| [Audio](#audio) | `svet-audio` | `knock` | `cargo run -p svet-audio --example knock` |
| [Server, client and logic](#server-client-and-logic) | `svet-net`, `svet-script-wasm` | `solo_server` | `cargo run -p svet-net --example solo_server` |
| [The runtime's parts](#the-runtimes-parts) | `svet-runtime` | `streamed` | `cargo run -p svet-runtime --example streamed` |

The crates are not on crates.io yet; depend on the repository, as the
[README](../README.md#use-it-as-a-library) shows. The API is 0.x: any minor may break it, and
the [CHANGELOG](../CHANGELOG.md) lists every break and the deprecated name kept for one minor.

## The scale

Everything in `svet-world` and `svet-sim` is in voxels: coordinates are integers, and positions
and distances are fixed point, `FIXED_ONE` (256) units a voxel. Metres appear only where the
engine meets the senses, and the conversion is one number the world carries:

- **The one number:** `World::voxel_size()`, the voxel's edge in metres,
  `World::DEFAULT_VOXEL_SIZE` (0.1) unless `World::with_voxel_size(meters)` sets another on the
  built world, right after `World::generate` or `World::new`. No edit, query, hash, log or
  spill reads it, so it never changes a result. Everything else reads it from the world:
  `GpuWorld::sync` records it and a frame reads it from the mirror it draws, and the
  headlamp, `LightSettings::headlamp_for(&world)`, and the audio probes read the world they
  are given.
- **The mixer's argument:** `Mixer::new` and `Mixer::panning` run on the audio device and hold
  no world, so they take `meters_per_voxel`: pass `world.voxel_size()`.

## World and edits

A world is built from a `WorldSource` (a closure in `FnSource`, a constant in
`UniformSource`, prefabs stamped over a source in `StampedSource`) over a bounded
`ChunkExtent`, or streamed around a focus by a `Streamer`. Every edit is an `EditOp` (a shape,
a mode, the parameters) applied through the world's `WorldWriter`, and returns an `EditResult`:
the voxels changed per old material, the chunks touched and the box. The same op on the same world gives
the same voxels and the same result on every machine.

<!-- quoted from crates/svet-world/examples/edit_and_query.rs, from its first use line -->
```rust
use svet_world::{AIR, ChunkExtent, CoarseGrid, EditOp, FIXED_ONE, Fixed3, FnSource, Material};
use svet_world::{MaterialFlags, MaterialTable, Mode, World};

fn main() {
    // Each row carries what the game reads: `payload` is opaque to the engine (a loot table's
    // id, say), and `INDESTRUCTIBLE` makes a carve skip the material.
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let mut ore = Material::named("ore");
    ore.payload = 42;
    let ore = table.push(ore);
    let mut shell = Material::named("shell");
    shell.flags = MaterialFlags::INDESTRUCTIBLE;
    let shell = table.push(shell);

    // One chunk, 64 voxels a side (6.4 m at the default 0.1 m a voxel): the shell below
    // z = 8, rock up to z = 32 with an ore seam at z = 20, air above.
    let source = FnSource(move |[_, _, z]: [i32; 3]| match z {
        z if z < 8 => shell,
        20 => ore,
        z if z < 32 => rock,
        _ => AIR,
    });
    let (mut writer, _residency) =
        World::generate(ChunkExtent::new([0; 3], [1; 3]), &source, &table).into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut grid = CoarseGrid::build(&world);

    // A ball 16 voxels in radius reaches the shell, which stays: the result counts each
    // material removed and names the box it touched.
    let dug = writer.apply(&EditOp::sphere(
        Fixed3::voxels([32, 32, 24]),
        16 * FIXED_ONE,
        Mode::Carve,
    ));
    let dug = dug.expect("inside the world");
    assert_eq!(dug.changed_from, [(rock, 13784), (ore, 772)]);
    assert_eq!(world.materials().get(ore).map(|m| m.payload), Some(42));

    // The coarse grid (one cell per 8-voxel brick, 0.8 m) answers with the cells that changed.
    let cells = grid.update(&world, &dug);
    assert_eq!(cells.len(), 48);

    // A fill and a replace are ops too, with results of the same shape.
    let wall = EditOp::box_(
        Fixed3::voxels([20, 20, 24]),
        Fixed3::voxels([44, 22, 32]),
        Mode::Fill(rock),
    );
    assert_eq!(writer.apply(&wall).unwrap().changed_from, [(AIR, 340)]);
    let glint = EditOp::box_(
        Fixed3::voxels([0; 3]),
        Fixed3::voxels([64; 3]),
        Mode::Replace {
            from: ore,
            to: rock,
        },
    );
    assert_eq!(writer.apply(&glint).unwrap().changed_from, [(ore, 3324)]);

    // The queries: a box count by material, a point, and a ray down into the crater.
    let counts = world.count_in_box([16, 16, 8], [47, 47, 39]).unwrap();
    assert_eq!(counts, [(AIR, 22408), (rock, 10360)]);
    assert_eq!(world.material_at([32, 32, 4]), Some(shell));
    let hit = world.raycast(
        Fixed3::voxels([32, 32, 60]),
        [0, 0, -FIXED_ONE],
        64 * FIXED_ONE,
    );
    assert_eq!(hit.unwrap().map(|h| h.voxel.0), Some([32, 32, 7]));
    println!(
        "dug {:?}, {} cells changed, {counts:?} in the box",
        dug.changed_from,
        cells.len()
    );
}
```

What the game asks, in one line each:

- **Hardness is the game's.** `Material::hardness` is stored and read by nothing in the engine:
  dig time and which tool works are the game's rules over the row.
- **Indestructible is per material.** `MaterialFlags::INDESTRUCTIBLE` on a row makes a carve
  skip it; a vault's shell is its voxels of such a material. A prefab's write mask says only
  which voxels a stamp writes.
- **The payload is the game's.** `Material::payload` is a `u64` the engine stores and never
  reads: a loot table, a sound bank, anything the game indexes.
- **Notifications are return values.** `CoarseGrid::update` returns the `CellChange`s an edit
  made, `WalkableMap::update` the walkable cells that changed, `Client::poll` the server's
  events. Nothing subscribes; the game reads what the call returned.
- **The coarse cell is 0.8 m.** One `CoarseCell` per 8-voxel brick (`solid` count and
  `dominant` material), 8 voxels of 0.1 m. The game's noise model and navigation read it.
- **Collapse is a query and an op.** `find_unsupported` names the regions an edit left
  unanchored; `Op::Drop`, `Op::Remove` and `Op::Pile` decide what becomes of them. No physics
  writes to the world.
- **Seeds are explicit.** The engine owns no unseeded randomness. `svet_world::hash` has the
  integer hashes and `SplitMix64` the engine's own generation uses.

### Who writes the world

`World::into_writer` moves a world behind an `Arc` and returns its two writers, one of each,
neither `Clone`; everything else holds the `Arc<World>` and reads:

- **`WorldWriter`: the voxels.** `apply`, `stamp`, the collapse ops (`drop_region`,
  `remove_region`, `pile_rubble`) and `replay` take `&mut self`; `Op::apply` takes the writer. A
  game hands it to its `Server` (`Server::new` takes it), which applies every `Op` at its tick
  and logs it, so the op log replays it. `Client::owned` makes its own.
- **`Residency`: which chunks are resident.** `Streamer::poll` inserts the chunks its workers
  built and demotes and evicts the far ones through it; `wait_idle` blocks until its queue
  drains (tests, startup).

An `Arc<World>`, `Server::world()` or a shared client's world cannot edit: the edit entry points
are the writer's alone. The chunk store's writers (`ChunkStore::insert`, `remove` and
`write_lock`, and `World::insert_lod`, `remove_lod`, `insert_clip` and `remove_clip`) are the
crate's own; a test or a tool that builds a world by hand turns on `svet-world`'s
`test-support` feature, as a dev-dependency.

- **Every reader follows the changes by its own cursor.** `World::changes` pulls at most `max`
  entries past a `ChangeCursor` (a chunk's newest state, `Full`, `Lod` or `Gone`, and the bricks
  an edit changed); any number of mirrors and tools read one world, each at its own pace.
  `World::with_feed_caps` sets the feed's two bounds (the `Gone` entries kept and the edit
  ring) before the world takes a writer.
- **A shared client's world is the server's, to read.** `Client::shared` holds the server's
  `Arc<World>`; a game reads it for queries and rendering, and changes it only by sending
  input the logic turns into ops.

## Render

The renderer is three objects and a settings struct (ADR-0057): `GpuWorld` is the world's copy
on the GPU, filled by `sync`; `Frame` renders it, configured by `RenderSettings` through
`apply_settings`, its baked light reached through `Frame::light_mut()`; `Presenter` copies a
frame to a window's surface. `headless_device` opens a device without a window. Each object
takes the device and queue once, at construction, and keeps them (ADR-0105): no method takes
either again, and `encode` takes only the caller's `CommandEncoder`, which the caller submits.


<!-- quoted from crates/svet-render/examples/one_frame.rs, from its first use line -->
```rust ignore
use svet_render::{BakeSettings, Camera, DevicePreference, Frame, GpuWorld, LightSettings, wgpu};
use svet_render::{Profile, RenderSettings, glam::Vec3};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

type Error = Box<dyn std::error::Error>;

/// The image's size in pixels.
pub const SIZE: [u32; 2] = [320, 180];

/// 4 x 4 x 4 chunks of rock holding a room 64 voxels on a side, its walls speckled with a
/// darker rock by `seed`, and a glowing panel 32 voxels on a side set into its ceiling.
pub fn world(seed: u64) -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let (mut dark, mut glow) = (Material::named("dark rock"), Material::named("glow"));
    (dark.albedo, glow.emission) = ([0.25; 3], [8.0, 6.0, 4.0]);
    let (dark, glow) = (table.push(dark), table.push(glow));
    let room = |c: i32| (96..160).contains(&c);
    let panel = |c: i32| (112..144).contains(&c);
    let source = FnSource(move |v: [i32; 3]| match v {
        [x, y, z] if panel(x) && panel(y) && (156..160).contains(&z) => glow,
        [x, y, z] if room(x) && room(y) && room(z) => AIR,
        _ if v.iter().all(|&c| (92..164).contains(&c)) && speckle(seed, v) => dark,
        _ => rock,
    });
    World::generate(ChunkExtent::new([0; 3], [4; 3]), &source, &table)
}

/// One voxel in four, picked by a hash of `seed` and the voxel.
fn speckle(seed: u64, [x, y, z]: [i32; 3]) -> bool {
    let h = seed ^ (x as u64) << 42 ^ (y as u64) << 21 ^ z as u64;
    h.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 62 == 0
}

/// The room seen from beside a corner, under its panel, as RGBA8 bytes of [`SIZE`]; `seed`
/// speckles the walls. `Err` when the mirror or the light store cannot hold the world.
pub fn render(device: &wgpu::Device, queue: &wgpu::Queue, seed: u64) -> Result<Vec<u8>, Error> {
    let world = world(seed);
    let mut mirror = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&Default::default());
    mirror.sync(&world, &mut enc)?;
    queue.submit([enc.finish()]);
    let mut frame = Frame::new(device, queue, SIZE[0], SIZE[1]);
    frame.apply_settings(&RenderSettings::profile(Profile::Floor));
    let (all, bake) = (world.extent(), BakeSettings::default());
    let mut light = frame.light_mut();
    light.bake_until(&mut mirror, &world, all, &bake, &mut |_| {})?;
    let eye = Camera {
        position: Vec3::new(100.0, 100.0, 140.0),
        yaw: 0.78,
        pitch: -0.45,
        vfov: 1.2,
    };
    let mut lamp_off = LightSettings::at_eye();
    lamp_off.intensity = 0.0;
    // Eight frames: the temporal passes and the exposure start from nothing.
    for _ in 0..8 {
        let params = frame.params(&mirror, &eye, &lamp_off);
        let mut enc = device.create_command_encoder(&Default::default());
        frame.encode(&mut enc, &mirror, &params, None);
        queue.submit([enc.finish()]);
        frame.advance();
    }
    Ok(frame.read_rgba8())
}

fn main() -> Result<(), Error> {
    let (device, queue) = svet_render::headless_device(DevicePreference::Software)?;
    let rgba = render(&device, &queue, 7)?;
    let file = std::fs::File::create(std::env::current_exe()?.with_file_name("one_frame.png"))?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), SIZE[0], SIZE[1]);
    png.set_color(png::ColorType::Rgba);
    png.write_header()?.write_image_data(&rgba)?;
    Ok(())
}
```

What the game asks:

- **A window.** `svet-app`'s shell owns the `winit` loop and the surface; the README's
  [window example](../README.md#use-it-as-a-library) (`minimal_window`) is the same path with a
  `Presenter`.
- **Emission at runtime.** A visual change is a render-side scale,
  `Frame::set_emission_scale(material, scale)`, which leaves the world untouched; an
  authoritative change is a `Mode::Replace` op from one material to a brighter one.
- **After an edit.** `GpuWorld::sync` uploads the chunks the edit dirtied, and
  `Frame::invalidate` with the result's `aabb` drops the frame's history there and hands the
  box to the light store, which re-bakes around it (`frame.light_mut().rebake_digs`, or the
  bake queue's own slices when it runs).
- **Readbacks.** `Frame::read_rgba8` reads the frame's image; the others (any texture, pass
  timers, statistics) live in `svet_render::debug`.

## Movement

`svet-sim` moves bodies through the world in fixed point, deterministic like the world: `sweep`
and `sweep_sphere` for shape casts, the `CharacterController` (step, slide, climb, fall, jump)
for a standing body, and the `SurfaceMover` for a sphere that crawls on any face.

<!-- quoted from crates/svet-sim/examples/walk.rs, from its first use line -->
```rust
use svet_sim::{CharacterController, CharacterState, ControllerSettings, MoveInput};
use svet_world::{AIR, ChunkExtent, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable, World};

fn main() {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    // A floor below z = 0, a step 3 voxels high from x = 30, a wall from x = 50.
    let source = FnSource(move |[x, _, z]: [i32; 3]| match (x, z) {
        (_, ..0) | (30.., ..3) | (50.., _) => rock,
        _ => AIR,
    });
    let world = World::generate(ChunkExtent::new([-1; 3], [2; 3]), &source, &table);

    // A body 1.8 m tall and 0.6 m wide at 0.1 m a voxel (`ControllerSettings::default()`);
    // speeds are per tick.
    let controller = CharacterController::new(ControllerSettings {
        radius: 3 * FIXED_ONE,
        height: 18 * FIXED_ONE,
        step_height: 4 * FIXED_ONE,
        climb_height: 12 * FIXED_ONE,
        climb_speed: 64,
        gravity: -8,
        max_fall: 4 * FIXED_ONE,
        jump_speed: 160,
        ground_probe: 2,
    });
    let mut state = CharacterState::new(Fixed3::voxels([10, 10, 0]));

    // Walk +x half a voxel a tick: the step lifts the body, the wall blocks it.
    let walk = MoveInput {
        wish: [FIXED_ONE / 2, 0],
        ..MoveInput::default()
    };
    let (mut stepped, mut blocked) = (0, 0);
    for _ in 0..120 {
        let r = controller.tick(&world, &mut state, &walk);
        (stepped, blocked) = (stepped + r.stepped as u32, blocked + r.blocked as u32);
    }
    assert_eq!(state.foot, Fixed3::voxels([47, 10, 3]));
    assert!(state.grounded && stepped == 1 && blocked > 0);

    // A jump: off the ground, then back down on the same step.
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };
    controller.tick(&world, &mut state, &jump);
    let mut airborne = 1;
    while !controller
        .tick(&world, &mut state, &MoveInput::default())
        .grounded
    {
        airborne += 1;
    }
    assert_eq!(state.foot, Fixed3::voxels([47, 10, 3]));
    println!("stepped {stepped}, blocked {blocked} ticks, {airborne} ticks in the air");
}
```

- **Fall damage is the game's.** `MoveResult::landed` reports the landing speed; the damage
  rule over it is the game's.
- **A tick is the caller's.** Nothing reads a clock; `tick` advances one step of the speeds the
  settings give.

## Audio

`svet-audio` is the perceptual layer, not deterministic by contract. The `Mixer` renders
positional voices through HRTF into a buffer the caller owns, so it runs without a device;
`Output` moves it onto the `cpal` callback. `Acoustics` probes the world for each voice's
occlusion and early reflections and sends the mixer the result, through the material table's
`acoustic` triple (absorption per metre, transmission, resonance).

<!-- quoted from crates/svet-audio/examples/knock.rs, from its first use line -->
```rust
use svet_audio::occlusion;
use svet_audio::{Acoustics, Command, Hrtf, Listener, Mixer, PlaySettings, RATE, Sound, VoiceId};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

fn main() -> std::io::Result<()> {
    // A wall 5 voxels thick (0.5 m at the default scale) across an air volume; its row's
    // acoustics are absorption per metre, transmission and resonance.
    let mut table = MaterialTable::new();
    let mut rock = Material::named("rock");
    rock.acoustic = [0.3, 0.5, 0.0];
    let rock = table.push(rock);
    let source =
        FnSource(move |[x, _, _]: [i32; 3]| if (60..65).contains(&x) { rock } else { AIR });
    let world = World::generate(ChunkExtent::new([0; 3], [2; 3]), &source, &table);
    let (ear, near, far) = ([30.5, 64.5, 64.5], [50.5, 40.5, 64.5], [90.5, 64.5, 64.5]);

    // The probes read the world's voxel size; the mixer is told it once.
    let behind = occlusion(&world, world.materials(), ear, far);
    assert_eq!(behind.thickness_m, 0.5);
    assert!(behind.gain < 1.0 && behind.cutoff_hz < 4000.0);
    assert_eq!(occlusion(&world, world.materials(), ear, near).gain, 1.0);

    let mut mixer = Mixer::new(Hrtf::sadie2_d2(), world.voxel_size());
    let listener = Listener {
        position: ear,
        ..Listener::default()
    };
    mixer.apply(Command::SetListener(listener));
    let mut acoustics = Acoustics::new(mixer.clock());
    let at = |n: usize| n as f32 / RATE as f32;
    let tone = |n| (at(n) * 180.0 * std::f32::consts::TAU).sin() * (-at(n) * 40.0).exp();
    let knock: Vec<f32> = (0..4800).map(tone).collect();
    // Half a second each, the near knock, then the far one: `Acoustics::update` probes each
    // voice and sends the mixer its occlusion and reflection taps.
    let half = RATE as usize;
    let mut out = vec![0.0; 2 * half];
    for (k, (id, at)) in [(VoiceId(1), near), (VoiceId(2), far)]
        .into_iter()
        .enumerate()
    {
        mixer.apply(Command::Play(
            id,
            Sound::new(knock.clone()),
            PlaySettings::at(at),
        ));
        let mut send = |c| mixer.apply(c);
        acoustics.update(&world, world.materials(), &listener, &[(id, at)], &mut send);
        mixer.render(&mut out[k * half..(k + 1) * half], half / 2);
    }
    let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let (near_peak, far_peak) = (peak(&out[..half]), peak(&out[half..]));
    assert!(far_peak < near_peak);
    let path = std::env::current_exe()?.with_file_name("knock.wav");
    std::fs::write(&path, wav(&out))?;
    println!("behind the wall: {behind:?}; peaks {near_peak} near, {far_peak} far");
    println!("{}", path.display());
    Ok(())
}

/// Interleaved stereo at [`RATE`] as 16-bit PCM behind a 44-byte RIFF header.
fn wav(stereo: &[f32]) -> Vec<u8> {
    let pcm = stereo.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16);
    let len = 2 * stereo.len() as u32;
    let mut b = [b"RIFF".as_slice(), &(36 + len).to_le_bytes(), b"WAVEfmt "].concat();
    b.extend([16, 0, 0, 0, 1, 0, 2, 0]);
    b.extend([RATE, 4 * RATE].map(u32::to_le_bytes).concat());
    b.extend([4, 0, 16, 0]);
    b.extend([b"data".as_slice(), &len.to_le_bytes()].concat());
    b.extend(pcm.flat_map(i16::to_le_bytes));
    b
}
```

- **The game's noise model is not this.** What monsters hear is the game's, propagated over the
  `CoarseGrid`; it must not read render or audio rays.
- **Sounds are the game's to decode.** A `Sound` is mono PCM at `RATE`; the engine reads no
  audio file.

## Server, client and logic

Even solo, the game runs a `Server` that owns the world and its op log, and a `Client` that
reads it over a `Channel` (the pair `mem_pair()` returns, in one process). The game's rules live in a `Logic`:
each tick it gets the clients' input bytes and asks the `Host` for ops. A logic that is a pure
function of its seed and inputs replays: the op log and the input log rebuild the session.

<!-- quoted from crates/svet-net/examples/solo_server.rs, from its first use line -->
```rust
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
```

- **A logic as WebAssembly.** `svet-script-wasm`'s `WasmLogic` hosts a logic component built for
  `wasm32-wasip2` behind the same `Logic` trait, with fuel and a memory cap per tick
  (`scripts/build-guests.sh` builds the test components).
- **A remote client** owns a copy of the world (`Client::owned`) and checks each result against
  the server's; `Event::Desync` reports a mismatch.

## The runtime's parts

`svet-runtime` holds the policy a frame loop runs around the world and the renderer, as parts
the game calls from its own loop (ADR-0107); none owns the loop, a window or an input, and a
game with its own rule for one part keeps the others:

- **`streaming`:** `RadiusRule` lowers the streamed full radius while the mirror's pool stays
  full (`PressureTerms::of` reads the mirror) and raises it back when the pressure falls;
  the game hands each change to `Streamer::set_radii`.
- **`light`:** `queue_view` builds the view the live light queue steps under each frame
  (`LightStoreMut::bake_queue_step`), and `QueueStep` holds the interval between steps and the
  drain, which bakes the view at a larger slice while the game holds the camera.
- **`startup`:** `Stages` orders and weighs start-up for a loading bar (the near residency
  `near_chunks` lists, the light pre-roll's near chunks and coarse pass); `Build` runs the
  pipelines' build on a worker.
- **`entity_pool`:** `sync_models` uploads a game's voxel models through `ModelSet` and frees,
  retries and resets a full or fragmented pool.
- **`tick`:** `FixedStep` turns frame time into whole ticks at a set rate, capped a frame, so
  the game's simulation keeps its rate whatever the frame rate.

The example streams a world around a still camera headless and stops when the camera's chunk
is resident and lit; a game's frame adds its own encode and present after the queue's step.

<!-- quoted from crates/svet-runtime/examples/streamed.rs, from its first use line -->
```rust ignore
use std::sync::Arc;
use svet_render::bake::{Budget, ChunkWork, QueueView, queue_settings};
use svet_render::{Camera, DevicePreference, Frame, GpuWorld, GpuWorldConfig, MirrorWindow};
use svet_render::{glam::Vec3, wgpu};
use svet_runtime::light::{QueueStep, StreamedView, queue_view};
use svet_runtime::streaming::{PressureTerms, RadiusRule};
use svet_runtime::tick::FixedStep;
use svet_world::stream::Residency;
use svet_world::{AIR, FnSource, Material, MaterialTable, StreamConfig, Streamer, World};

type Error = Box<dyn std::error::Error>;

/// Steps rock terraces (a voxel higher each 16 voxels in x and y) streamed around a camera
/// above them, each frame 1/60 s of game time, until the camera's chunk is resident full and
/// holds a block of baked light; gives that frame's count, `None` if `max_frames` ran first.
pub fn run(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    max_frames: u32,
) -> Result<Option<u32>, Error> {
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let ground = FnSource(move |[x, y, z]: [i32; 3]| if z < (x + y) >> 4 { rock } else { AIR });
    let (writer, mut residency) = World::new(&table).into_writer();
    let world = Arc::clone(writer.world());
    let radii = Residency {
        r_full: 3,
        r_lod: 4,
        hysteresis: 1,
        clip: None,
    };
    let cfg = StreamConfig {
        residency: radii,
        workers: 2,
        persist: Default::default(),
    };
    let mut streamer = Streamer::new(Arc::new(ground), cfg);
    streamer.set_prep(Some(Arc::new(ChunkWork::new(&table))));
    // The mirror's window holds the LOD radius and its hysteresis: 2 x (4 + 1) + 1 chunks.
    let window = MirrorWindow::Follow { side: 11 };
    let cfg = GpuWorldConfig {
        budget_bytes: 256 << 20,
        // A chunk bakes once every chunk within the light radius is resident full: 1 here,
        // inside the full radius of 3.
        light_radius: 1,
        ..GpuWorldConfig::new(window)
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let mut frame = Frame::new(device, queue, 320, 180);
    let (bake, slice) = (queue_settings(), Budget::DEFAULT_BAKE_SLICE_MS);
    frame.light_mut().start_bake_queue(&gpu, bake, slice);
    let position = Vec3::new(32.0, 32.0, 24.0);
    let camera = Camera {
        position,
        yaw: 0.8,
        pitch: -0.4,
        vfov: 1.2,
    };
    let here = svet_world::VoxelCoord(position.to_array().map(|v| v as i32));
    let (mut rule, mut step) = (RadiusRule::new(radii), QueueStep::default());
    let mut fixed = FixedStep::new(60, 4);
    for f in 0..max_frames {
        // The game's simulation ticks here, at 60 Hz whatever the frame rate; a headless frame
        // is one period, so one tick.
        for _tick in 0..fixed.advance(fixed.period_us()) {}
        let now_ms = f64::from(f) * 1e3 / 60.0;
        streamer.update(&[here]);
        let ev = streamer.poll(&mut residency);
        gpu.apply_events(&ev);
        frame.light_mut().take_prepared(&ev.prepared, &world);
        gpu.set_focus(here);
        let mut enc = device.create_command_encoder(&Default::default());
        gpu.sync(&world, &mut enc)?;
        queue.submit([enc.finish()]);
        // A window's present polls the device; headless, the loop does, so the queue's reads land.
        device.poll(wgpu::PollType::Poll)?;
        if let Some(r_full) = rule.step(PressureTerms::of(&gpu)) {
            streamer.set_radii(r_full, radii.r_lod);
        }
        let interval_s = step.begin(now_ms, None).interval_ms.unwrap_or(0.0) / 1e3;
        let streamed = StreamedView {
            streamer: &streamer,
            r_full: rule.r_full(),
            light_radius: gpu.light_radius(),
        };
        let view = queue_view(&camera, frame.output_size(), Some(streamed));
        let view = QueueView { interval_s, ..view };
        let stats = frame.light_mut().bake_queue_step(&mut gpu, &world, &view);
        step.end(stats.transpose()?.as_ref(), now_ms);
        let lit = matches!(frame.light().store_holds(here.chunk()), Some((true, _)));
        if lit && streamer.full_chunks().contains(&here.chunk()) {
            return Ok(Some(f + 1));
        }
    }
    Ok(None)
}

fn main() -> Result<(), Error> {
    let (device, queue) = svet_render::headless_device(DevicePreference::Software)?;
    println!(
        "resident and lit at frame {:?}",
        run(&device, &queue, 3000)?
    );
    Ok(())
}
```

What the game asks:

- **A window's frame time.** Feed `FixedStep::advance` the frame's elapsed microseconds; the
  example feeds a headless frame one period, so it ticks once a frame.
- **A loading screen.** `Stages::new(true, ..)` with `Stages::set` and `Stages::enter` as the
  near chunks arrive and the pre-roll (`svet_render::bake::PreRoll`) steps;
  `Stages::progress` is the bar.
- **A drain at start.** `QueueStep::begin(now_ms, Some(seconds))` starts one; set the queue's
  budget to `light::PRE_ROLL_DRAIN_MS` while it runs and back when `QueueStep::end` reports
  its end.

## The first consumer's needs, mapped

The first consumer (a first-person sound-horror delve) has written its needs and no code yet;
its requirements list, summarised in `docs/roadmap.md` under "The first consumer's needs,
mapped", maps to these items:

| Need | Where |
|---|---|
| Bounded levels, 10 cm voxels, 16-bit materials | `World::generate`, `ChunkExtent`, `MaterialId`, `World::voxel_size` |
| Carve shapes and their per-material results | `EditOp::{sphere, box_, capsule, tool_along_ray}`, `EditResult::changed_from` |
| Indestructible shell | `MaterialFlags::INDESTRUCTIBLE` |
| Material table: visuals, hardness, acoustics, payload | `Material`, `MaterialTable` |
| Dark scenes, emissive voxels, emission at runtime | `Material::emission`, `Frame::set_emission_scale`, `Mode::Replace` |
| Raycast, sweeps, point and region queries | `World::raycast`, `svet_sim::sweep`, `World::material_at`, `World::count_in_box` |
| Character controller | `svet_sim::CharacterController` |
| Coarse grid updated after edits | `CoarseGrid::build`, `CoarseGrid::update` |
| HRTF playback, occlusion, reflections, reverb | `Mixer`, `Output`, `occlusion`, `Acoustics` |
| Seeded, pure generation | `WorldSource`, `svet_world::hash` |
| Server/client split in process, ops as compact deterministic records | `Server`, `Client`, `mem_pair`, `Logic`, `Op`, `OpLog`, `WorldWriter::replay` |
| Prefabs stamped with rotation | `Prefab`, `Rot`, `WorldWriter::stamp`, `StampedSource` |
| Additive edits | `Mode::Fill` |
| Region change notifications, walkable space | `CellChange`, `WalkableMap` |
| Collapse | `find_unsupported`, `Op::Drop`, `Op::Remove`, `Op::Pile` |
| Background generation of the next level | `Streamer` |
| Dynamic entities lit with the world | `svet-entity`, `svet-render`'s `EntityMirror` ([entities](entities.md)); no compiled example renders an entity yet, so `docs/entities.md` is the walk-through |
| `.vox` import | `svet-assets`: `VoxScene`, `VoxMap`, `MaterialFile` |

Not in the engine yet: volumetrics (dust, fog) and debris (M8), and the listen server,
prediction, replication, late join and positional voice (M9), as `docs/roadmap.md` schedules
them.
