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

Depend on the [`svet`](https://docs.rs/svet) umbrella facade (`cargo add svet`, with opt-out
default features `world`, `sim`, `entity`, `physics`, `assets`, `audio`, `net`, `render`,
`app`, `runtime` plus opt-in `script-wasm` and `profiler`), or add individual `svet-*` crates
from `crates.io` as the [README](../README.md#use-it-as-a-library) shows. Headless games or
servers can take `svet = { version = "0.104", default-features = false, features = ["world",
"sim", "physics", "net"] }`. For a visual map of how the crates, threads, GPU passes and
runtime flows fit together, see [the architecture guide](architecture.md). The API is 0.x: any
minor may break it, and the [CHANGELOG](../CHANGELOG.md) lists every break with the call that
takes its place.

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
- **Metric movement and probe helpers:** `svet_sim::ControllerSettings::for_voxel_size`,
  `svet_sim::SurfaceSettings::for_voxel_size` and
  `svet_render::ProbeVolume::{default_spacing_for, default_lamp_reach_for}` scale the default
  `0.1 m` character dimensions, crawl reaches and probe distances to any world's
  `voxel_size()` (such as `0.05 m` architectural worlds, ADR-0131).

## World and edits

A world is built from a `WorldSource` (a closure in `FnSource`, a constant in
`UniformSource`, prefabs stamped over a source in `StampedSource`) over a bounded
`ChunkExtent`, or streamed around a focus by a `Streamer`. Every edit is an `EditOp` (a shape,
a mode, the parameters) applied through the world's `WorldWriter`, and returns an `EditResult`:
the voxels changed per old material, the chunks touched and the box. The same op on the same
world gives the same voxels and the same result on every machine.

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

- **Hardness drives contact physics, and the game reads it too.** `Material::hardness` (`u16`,
  `LOG_FORMAT = 7`, default `200`) scales `svet-physics` contact restitution and impact crushing /
  gouging alongside `compressive_strength` and `tensile_strength` (ADR-0144), while dig time and
  which tool works stay the game's rules over the row.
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
- **Collapse and rigid bodies are queries and logged ops.** `find_unsupported` (and
  `find_unsupported_or_disconnected_with_stats`) names the regions an edit left unanchored;
  `Op::Drop`, `Op::Remove` and `Op::Pile` move or clear them on the voxel grid, while
  `svet-physics` (`BodyWorld`, `Server::with_dynamics`, ADR-0127) detaches unsupported pieces
  into deterministic fixed-point compound rigid bodies (`Op::Detach`), settles sleeping
  `BodyKind::Debris` back into world bricks via a 128-body LRU (`Op::Settle`), and keeps
  off-grid `BodyKind::Prop` bodies live with proxy occupancy (`CoarseGrid::set_proxy_cells`,
  `svet_sim::sweep_with_occupancy`, `svet_audio::occlusion_with`).
- **Liquids flood deterministically on carve.** Rows carrying `MaterialFlags::LIQUID` (paired
  with `TRANSLUCENT`, ADR-0029) are displaced by solid `Mode::Fill` edits, flood adjacent
  `Mode::Carve` cavities up to their surface (`MAX_HYDROSTATIC_FLOOD`), and grade depth tints
  through `WorldSource::water_tint` / `World::set_water_tint`.
- **Seeds are explicit.** The engine owns no unseeded randomness. `svet_world::hash` has the
  integer hashes and `SplitMix64` the engine's own generation uses.

### Who writes the world

`World::into_writer` moves a world behind an `Arc` and returns its two writers, one of each,
neither `Clone`; everything else holds the `Arc<World>` and reads:

- **`WorldWriter`: the voxels and runtime materials.** `apply`, `stamp`,
  `append_materials` (appending runtime `.vox` rows up to `MAX_MATERIALS = 4096`, ADR-0125),
  the collapse ops (`drop_region`, `remove_region`, `pile_rubble`) and `replay` /
  `replay_file` / `replay_with_dynamics` take `&mut self`; `Op::apply` takes the writer. A
  game hands it to its `Server` (`Server::new` or `Server::with_dynamics` takes it), which
  applies every `Op` at its tick and logs it, so the op log replays it. `Client::owned` makes
  its own.
- **`Residency`: which chunks are resident.** `Streamer::poll` inserts the chunks its workers
  built and demotes and evicts the far ones through it; `wait_idle` blocks until its queue
  drains (tests, startup).

A streamer with clip levels fills the far field in view first when the game tells it where it
looks: `Streamer::set_view(Some(StreamView::new(forward, cos_half)))` each frame, a cone in Q14
that holds the frame's corners plus a margin over 8 degrees, the turn at which the order is
keyed again. The coarsest level's clip chunks in the cone then go ahead of the full chunks
outside the priority footprint, and `StreamEvents::view` hands the mirror the view its uploads
follow. **With no view every clip chunk counts as in view**, so the full tier waits for the
coarsest level's whole ball; a game that streams clip levels sets one. Under a sun or a moon,
pass the view through `svet_runtime::streaming::key_light_sweep(view, toward_light, top_span,
far_limit)` first (`StreamView::with_sweep`, ADR-0119): the coarsest level's chunks that can
shadow what the cone holds, out to the world's top span over the light's tangent, then fill
before the finer levels, so far shadows stand from the coarsest fill on. A start that wants
ground from its first frame waits for `svet_runtime::startup::far_ground` (the coarsest
level's chunks in the cone, with no margin while the camera cannot turn) to be generated and
mirrored: `Stage::Far`.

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
on the GPU, filled by `sync` (or `sync_and_submit`); `Frame` renders it, configured by
`RenderSettings` through `apply_settings`, its baked light reached through `Frame::light_mut()`;
`Presenter` copies a frame to a window's surface. `headless_device` opens a device without a
window, and `GpuWorldConfig::device_request` pairs mirror limits with `SHADER_F16` for windowed
shells and custom `wgpu` loops. Each object takes the device and queue once, at construction,
and keeps them (ADR-0105): no method takes either again, and `encode` takes only the caller's
`CommandEncoder`, which the caller submits.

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
    mirror.sync_and_submit(&world)?;
    let mut frame = Frame::new(device, queue, SIZE[0], SIZE[1]);
    frame.apply_settings(&RenderSettings::enclosed(Profile::Floor));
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

- **A window.** `svet-app`'s shell owns the `winit` loop and the surface (`App::device_request`
  forwards `GpuWorldConfig::device_request`, `App::resized` calls `Frame::resize_output` to
  preserve `RenderSettings::scale` under FSR 2, and `Pacing::cap(hz)` caps the frame rate); the
  README's [window example](../README.md#use-it-as-a-library) (`minimal_window`) is the same path
  with a `Presenter`.
- **An interface around the view.** Two `App` hooks are the seam a game's editor or menu
  draws on: `App::window_event` sees each window event first and returns `true` to keep a key,
  button or wheel event out of `Input` (the interface took it), and `App::cursor` answers
  `Cursor::Grabbed` or `Cursor::Free` before every frame, the shell grabbing or freeing the
  pointer on a change. `svet-editor` (`apps/editor`) draws its egui panels this way.
- **Emission at runtime.** A visual change is a render-side scale,
  `Frame::set_emission_scale(material, scale)`, which leaves the world untouched; an
  authoritative change is a `Mode::Replace` op from one material to a brighter one.
- **After an edit.** `GpuWorld::sync` (or `sync_and_submit`) uploads the chunks the edit dirtied,
  and `Frame::invalidate_edit(&result)` (or `Frame::invalidate`, which accepts `[i32; 3]` or
  `VoxelCoord` just like `GpuWorld::set_focus`; `VoxelCoord` and `ChunkCoord` also convert back
  into `[i32; 3]`) drops the frame's history over `result.aabb` and hands the box to the light
  store, which re-bakes around it (`frame.light_mut().rebake_digs`, or the bake queue's own
  slices when it runs).
- **A far field.** A streamer whose `Residency::clip` names clip levels feeds a mirror that
  reserves them (`GpuWorldConfig::{clip_window, clip_records, clip_quads}`);
  `GpuWorld::set_far` places the levels and `Frame::set_far_field` draws them, under
  `BuildSettings::far_draw`. The streamer's side, the view it fills first, is under
  [Who writes the world](#who-writes-the-world).
- **Air, participating media and micro-rubble.** `RenderSettings::aerial` is on in every outdoor
  profile and off on a bare `Frame` or `RenderSettings::enclosed(profile)` /
  `RenderSettings::without_sky` (which disable `aerial`, `grass`, `foliage_detail` and
  `build.far_draw` for sky-less scenes); `Sky::haze` and `Sky::mist` are its atmospheric media,
  `Frame::set_media(&[MediaVolume])` (`VolumetricQuality`, ADR-0133) injects bounded 3D temporal
  froxel dust, fog and smoke volumes (`svet_runtime::media::ThermalEmitter` couples fire/smoke
  plumes with flickering lights), and `Frame::push_rubble(&[GpuRubbleSpawn])` (ADR-0138) feeds the
  `64K`-slot cosmetic GPU micro-rubble ring (`+0 B` when idle, reset automatically across
  `GpuWorld` swaps or explicitly via `Frame::clear_rubble`).
- **Optical liquids.** `Material::liquid` configures `LiquidOptics` on `LIQUID | TRANSLUCENT`
  rows, `Frame::set_liquid` (`LiquidParams::wind_waves`) drives metric Gerstner wave normals,
  refraction and underwater Beer-Lambert / Snell's-window optics, and
  `RenderSettings::water_reflection` selects dielectric Fresnel reflection (`Sky`,
  `CoarseTrace`, `FullTrace`, ADR-0029); dry worlds allocate `+0 B` of liquid targets.
- **Night sky.** `Frame::set_night`, `set_star_catalog` (`StarCatalog::earth`, `generate`,
  `from_stars`), `set_sky_bodies` and `set_night_tint` add flux-conserving stars, procedural
  Milky Way, phased moon with maria, sky bodies, airglow into `E_sky` and a luminance-preserving
  Purkinje tint (ADR-0032); all default to `None` and reserve `+0 B` when off.
- **Readbacks.** `Frame::read_rgba8` reads the frame's image; the others (any texture, pass
  timers, statistics) live in `svet_render::debug`.
- **Render settings and consumer serialization (ADR-0055, ADR-0058).** `svet-render` exposes
  `RenderSettings`, its five named presets (`Profile::ALL`: `Floor`, `Portable`, `Performance`,
  `High`, `Rich`), and `RenderSettings::FIELDS` (each leaf name and `ApplyClass`: `Live`,
  `Settle`, `Rebuild`), while keeping `serde` and file formats out of the engine crate. A game or
  app serializes the struct itself — `apps/flythrough/src/settings_file/` shows the reference
  pattern, pinning `serde` and `toml` in the app only and layering `profile < file < flags <
  window` over a 1:1 field table against `RenderSettings::FIELDS` with line-numbered warnings on
  unknown, mistyped or out-of-range keys and atomic `.tmp`-rename delta saves.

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
`Output::open` moves it onto the `cpal` callback and exposes `Output::clock()` for
`Acoustics::new(output.clock())`. `Acoustics` probes the world for each voice's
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
    let mats = world.materials();
    let behind = occlusion(&world, &mats, ear, far);
    assert_eq!(behind.thickness_m, 0.5);
    assert!(behind.gain < 1.0 && behind.cutoff_hz < 4000.0);
    assert_eq!(occlusion(&world, &mats, ear, near).gain, 1.0);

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
        acoustics.update(&world, &mats, &listener, &[(id, at)], &mut send);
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
reads it over a `Channel` (the pair `mem_pair()` returns, in one process). The game's rules
live in a `Logic`: each tick it gets the clients' input bytes and asks the `Host` for ops. A
logic that is a pure function of its seed and inputs replays: the op log and the input log
rebuild the session.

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

- **`edit`:** `note_edit` keeps a `CoarseGrid`, a `WalkableMap`, a `Streamer`'s far-field clip
  overlay and a `Frame`'s temporal history and light-store dig inbox current with an applied
  `EditResult` through borrowed `EditTargets`.
- **`streaming`:** `step_world` runs one frame's update, poll, event apply, focus, mirror sync,
  deferral tracking and pressure-radius adjustment over borrowed `WorldStep` parts; `RadiusRule`
  lowers the streamed full radius while the mirror's pool stays full (`PressureTerms::of` reads
  the mirror) and raises it back when the pressure falls (`pressure_radii` keeps the LOD ring
  empty under a far field).
- **`light`:** `queue_view` builds the view the live light queue steps under each frame
  (`LightStoreMut::bake_queue_step`), and `QueueStep` holds the interval between steps and the
  drain, which bakes the view at a larger slice while the game holds the camera.
- **`startup`:** `Stages` orders and weighs start-up for a loading bar (the near residency
  `near_chunks` lists, the light pre-roll's near chunks and coarse pass); `Build` runs the
  pipelines' build on a worker.
- **`entity_pool`:** `sync_models` uploads a game's voxel models through `ModelSet` and frees,
  retries and resets a full or fragmented pool.
- **`far`:** `far_levels`, `clip_residency`, `switch_t`, `stream_view` / `swept_view`,
  `far_mirror_config` and `FarStep` size and step the 5-level `4.1 km` far-field clipmap across
  render profiles.
- **`media`:** `ThermalEmitter` maps seeded volumetric fog, smoke and thermal fire plumes into
  distance-prioritized `svet_render::MediaVolume` and synchronized flickering `Light` slices.
- **`inspect`:** game-agnostic tab-separated `svet-inspect` line protocol (`Session` for
  in-process editors, loopback TCP `Server` for agents) over any `Host` and `Roles`.
- **`profiler`:** frame timing snapshots, GPU pass samples, allocation counters (`Allocs`),
  2-tier replay thumbnail rings and spike-bundle retention helpers.
- **`tester`:** shared `Scene` / path descriptors and minimal `std`-only JSON helpers shared by
  `svet-tester` and `flythrough` without coupling the launcher to the testbed binary.
- **`tick`:** `FixedStep` turns frame time into whole ticks at a set rate, capped a frame, so
  the game's simulation keeps its rate whatever the frame rate.

The example, `crates/svet-runtime/examples/streamed.rs`, streams a world around a still camera
headless and stops when the camera's chunk is resident and lit. Its frame, in order: the fixed
step's ticks; `streaming::step_world` (update, poll, `GpuWorld::apply_events`, `take_prepared`,
`set_focus`, `GpuWorld::sync` and `RadiusRule::step`), submitted, and a device poll (a window's
present does it); `QueueStep::begin`, `queue_view`, `bake_queue_step` and `QueueStep::end`. A
game's frame adds its own encode and present after the queue's step. The file is not quoted
here: it is past the guide's cap for a quote, and `tests/gpu_runtime_example.rs` runs it on the
software adapter.

What the game asks:

- **A window's frame time.** Feed `FixedStep::advance` the frame's elapsed microseconds; the
  example feeds a headless frame one period, so it ticks once a frame.
- **A loading screen.** `Stages::new(true, ..)` with `Stages::set` and `Stages::enter` as the
  near chunks arrive and the pre-roll (`svet_render::bake::PreRoll`) steps;
  `Stages::progress` is the bar.
- **A drain at start.** `QueueStep::begin(now_ms, Some(seconds))` starts one; set the queue's
  slice (`RenderSettings::bake`'s `slice.waiting_ms`) to `light::PRE_ROLL_DRAIN_MS` while it
  runs and back when `QueueStep::end` reports its end.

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
| Collapse | `find_unsupported`, `find_overstressed`, `Op::Drop`, `Op::Remove`, `Op::Pile`, `Op::Detach` |
| Rigid-body physics & debris | `svet-physics`: `BodyWorld`, `RigidBody`, `BodyKind::{Prop, Debris}`, `Op::{SpawnBody, Detach, BodyStep, Settle, CarveBody}`, `Dynamics`, `svet_sim::Occupancy`; `svet-render`: `64K`-slot GPU micro-rubble (`Frame::push_rubble`, `GpuRubbleSpawn`, ADR-0138) |
| Dust, fog, fire & smoke volumetrics | `svet-render`: 3D temporal froxels (`Frame::set_media`, `MediaVolume`, `VolumetricQuality`, ADR-0133), `Sky::{haze, mist}`; `svet_runtime::media::ThermalEmitter` |
| Background generation of the next level | `Streamer` |
| Dynamic entities lit with the world | `svet-entity` (up to `MAX_PARTS` = 32 parts, per-part AABB culling, `Socket` / `EntitySet::set_socket` attachments up to depth 4), `svet-render`'s sparse `4^3`-block `EntityMirror` (`512` bodies / `2048` parts, `32 MiB` pool, [entities](entities.md)); no compiled example renders an entity yet, so `docs/entities.md` is the walk-through |
| `.vox` import | `svet-assets`: `VoxScene`, `VoxMap`, `MaterialFile` |

Not in the engine yet: the QUIC listen server, prediction, replication, late join and positional
voice (M9), as `docs/roadmap.md` schedules them.
