# Svet

A Rust voxel engine for worlds you dig, ray-marched on the GPU.

[![CI](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml/badge.svg)](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Release](https://img.shields.io/github/v/release/IgorKonovalov/Svet)](https://github.com/IgorKonovalov/Svet/releases)

![The Svet banner: the title "SVET", "a voxel engine in Rust" and "wgpu · ray marching · deterministic edits" over sunlit voxel hills with grass, round tree crowns and a blue sky](docs/images/banner.webp)

Svet streams worlds of small voxels that you can dig, fill and build on. Compute shaders
ray-march the voxels directly; only the distant land, out to about a kilometre, is drawn as
coarse meshes. The name is Slavic: *svet* means "light", and also "the world".

The forest, with the land drawn to that kilometre, renders a median frame in 12.4 ms at
1920 x 1080 on an RTX 3080 Laptop GPU (the dev machine, not the baseline, read under load).

It is a library, not a framework. A game picks the crates it needs and keeps its own loop and
entities.

**Status:** pre-alpha. Read the [changelog](CHANGELOG.md), the [roadmap](docs/roadmap.md) and the budgets, [met and missed](docs/nfr.md).

## Quickstart

Download the archive for Linux or Windows from the
[releases page](https://github.com/IgorKonovalov/Svet/releases). Unpack it and run
`svet-tester`. Its menu opens each scene in a window.

To build from source, install Rust; the repository pins the toolchain. On Linux the build needs
a few system packages, listed in [the development guide](docs/development.md#building).

```sh
cargo run --release -p flythrough                                     # a streamed cave; F7 lights the headlamp
cargo run --release -p flythrough -- --source showcase                # a 72 m hall lit by glowing ores
cargo run --release -p flythrough -- --source outdoor --trees forest  # hills and a forest under the sky
```

| Key | Does |
|-----|------|
| Mouse, `W` `A` `S` `D`, `Space` / `C` | Look and fly; `Shift` goes faster |
| Left / right click | Dig / fill at the crosshair |
| `Tab` | The menu: every setting, searchable |
| `F1` | Every key |
| `F2` | The stats overlay |
| `F7` | The headlamp |
| `G` | Walk or fly, in the bounded worlds |
| `Esc`, twice | Quit |

Every key and flag is in [the fly-through's guide](docs/flythrough.md).

## Use it as a library

A game depends on the crates it needs; [the consumer guide](docs/consumer-guide.md) walks
through each one with a compiled example. They are not on crates.io yet, so depend on the
repository:

```toml
[dependencies]
svet-world = { git = "https://github.com/IgorKonovalov/Svet" }
```

The world on its own, with no GPU: a ground, one carve and what it removed.

```rust
use svet_world::{AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable};
use svet_world::{Mode, World};

let mut table = MaterialTable::new();
let stone = table.push(Material::named("stone"));
let ore = table.push(Material::named("ore"));

// One chunk of ground: stone below z = 32, with a seam of ore at z = 20.
let ground = FnSource(move |v: [i32; 3]| match v[2] {
    20 => ore,
    z if z < 32 => stone,
    _ => AIR,
});
let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &ground, &table);
let (mut writer, _residency) = world.into_writer();

// Carve a ball 8 voxels in radius: the result counts what it removed, per material.
let centre = Fixed3([32i64, 32, 24].map(|c| c * FIXED_ONE));
let dug = writer.apply(&EditOp::sphere(centre, 8 * FIXED_ONE, Mode::Carve)).unwrap();
assert_eq!(dug.changed_from, [(stone, 2012), (ore, 164)]);
```

Queries, stamps and streaming follow in the guide's
[World and edits](docs/consumer-guide.md#world-and-edits).

A window on a small world: `svet-app`'s shell owns the loop, and each frame the renderer
ray-marches the world's GPU mirror and blits the result to the window.

<!-- quoted from crates/svet-app/examples/minimal_window.rs, between its readme markers -->
```rust ignore
fn frame(&mut self, gpu: &Gpu, input: &Input, dt: f32, out: &wgpu::TextureView) -> Flow {
    let (mirror, frame, presenter, lamp) = self.0.as_mut().expect("init ran");
    let quit = input.pressed(KeyCode::Escape);
    frame.set_dt(dt);
    frame.render_once(mirror, &EYE, lamp);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    presenter.encode(&mut enc, frame.target(), out);
    gpu.queue.submit([enc.finish()]);
    if quit { Flow::Exit } else { Flow::Continue }
}
```

The set-up (the mirror, the frame's settings, the sky and the light bake) is in
[the whole example](crates/svet-app/examples/minimal_window.rs):

```sh
cargo run --release -p svet-app --example minimal_window
```

A window opens on a stone floor with an arched wall and a crater under a sunlit sky; Escape closes it.

### Render a frame

No window and no GPU needed: the software adapter renders a closed rock room lit by a glowing
panel in its ceiling and writes it to `one_frame.png` beside the example's binary
(`target/debug/examples/`).

```sh
cargo run -p svet-render --example one_frame
```

The path from a `World` to an image is a device, the world's GPU mirror, a frame and its
settings, the light store's bake, then frames encoded and read back. The guide's
[Render](docs/consumer-guide.md#render) section quotes
[the example](crates/svet-render/examples/one_frame.rs) whole and walks through it.

For a full loop with streaming, creatures, lights and sound, read [the fly-through](apps/flythrough).

## Features

### World and edits

- Bounded worlds, or endless ones streamed around the camera.
- Dig, fill and stamp at runtime; every edit reports what it changed.
- Spheres, boxes, capsules and a tool swept along a ray.
- Integer math: the same edits give identical voxels on Linux and Windows.
- Unsupported rock falls as one piece or crumbles to rubble.

![The headlamp's warm pool of light on the cave's stepped rock; a sphere is dug into the rock and the light holds steady](docs/images/dig.webp)

<sub>A sphere dug into the cave under the headlamp, the light steady through the dig (one second, slowed to a third).</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source cave --dig-at 40 --eye 32,32,32,180,-10 --lamp on
```

### Rendering

- Ray marching in WGSL compute shaders, with no meshes for the voxels near you.
- Plain cubes by default, smoothed normals as an option.
- Glass and other see-through materials.
- FSR 2 upscaling, ported to WGSL.
- Named quality profiles for 720p and 1080p output.

![The showcase hall in the dark: stone pillars, amber ore glowing on them and on the walls, violet crystals on the right](docs/images/hall.webp)

<sub>The showcase hall with the headlamp off, lit by its glowing ores alone.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --shot crystals
```

### Lighting

- Glowing voxels light the world; a dig re-lights what it opens.
- Light bakes per chunk in the background, off the render thread.
- Up to sixteen point and spot lights (four in the 720p profile), each casting a shadow unless
  its flag turns it off.
- The headlamp's light bounces off the rock around you.
- Exposure adapts like an eye: quick to light, slow to dark.

![The headlamp's round pool of warm white light on the cave's stepped rock, amber ore glowing in the dark beyond it](docs/images/lamp-cave.webp)

<sub>The headlamp in the streamed cave, its light falling off into the dark.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source cave --lamp on --eye 32,32,32,180,0
```

### Outdoors

- A physically based sky with a time of day the game sets.
- Sun and moon, with shadows across the hills.
- Sky light baked per chunk, like the light of glowing voxels.
- Exposure follows the sky, so a tunnel at noon stays dark.
- Aerial haze and a dawn ground mist, lit by the sun and the sky.
- A far field: the land drawn to about a kilometre in three coarser levels.
- A forest on rolling hills to fly through in the testbed.
- Vegetation as world voxels: clumps and flower patches planted in the ruins, vines hung
  under the hills' lips as an option (`--vines`).
- A ruins demo world: an eroded canyon basin with a lake and overgrown ruins (`--source ruins`).

![Looking up through a forest of round voxel crowns on dark trunks at a blue afternoon sky](docs/images/canopy.webp)

<sub>The forest canopy at 15:00, seen from under the trees.</sub>

![The sun just under a grassy ridge at dawn, a wide golden glow through the mist over the crest, round tree crowns dim and pink in the haze](docs/images/sunrise.webp)

<sub>Sunrise at 06:20: the sun's glow over the ridge through the ground mist.</sub>

![Inside a grove at dawn: tall dark trunks under round crowns, the far trunks fading into a pale mist, a sunlit valley beyond the trees on the right](docs/images/mist-forest.webp)

<sub>A grove at 06:30, its far trunks fading into the mist.</sub>

![A grassy basin at morning, a blue lake beyond sandy dunes, a ruined stone tower and broken walls in the middle distance, tall orange canyon walls hung with green on both sides](docs/images/ruins-lake.webp)

<sub>The ruins demo world's lake in its eroded canyon at 09:00.</sub>

![A tall ruined stone tower overgrown with moss and vines, standing on grass and sand before a shadowed canyon wall in the afternoon light](docs/images/ruins-facade.webp)

<sub>An overgrown ruin by the lake at 16:00.</sub>

![Looking down a wide canyon at morning: a floor of grass and sand between steep orange rock walls hung with green, ruins on the right rim](docs/images/ruins-canyon.webp)

<sub>A canyon of the ruins demo world at 09:00, its rock beds in their own colours.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source outdoor --trees forest --spawn forest --time 15:00 --eye 0,640,579,270,30
cargo run --release -p flythrough -- --source ruins --shot lake --time 09:00
```

### Entities

- Creatures built from voxel models, with rigid parts on a rig.
- Animation clips of keyframes, written as text beside the model.
- Bodies that walk on floors, walls and ceilings.
- A creature casts the sun's shadow on the world.
- A text format for drawing voxel models.
- A ray query that hits every creature identically on every platform.

The models we ship and how to make one: [the entities guide](docs/entities.md).

![A black voxel spider with purple markings, seen from above, turning and then walking across the open brown floor of the showcase, its legs stepping each on its own phase](docs/images/walkers.webp)

<sub>One spider walking on the open floor of the showcase hall (three seconds, at its own pace).</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --entities 1 --entities-walk on --shot crystals \
  --lamp off --model apps/flythrough/assets/entities/spider/spider.rig --eye 680,300,215,0,-65
```

### Structures

- Any MagicaVoxel `.vox` scene, placed in the world as a structure.
- Each palette colour becomes a material: glass, glow or metal.
- Placed at generation time or at runtime, in any of 24 rotations.
- Material colours and glow update live from a text file.
- The testbed generates a castle: a Gothic church inside a crusader fortress on the hills, or
  inside a smaller fortress with a dungeon in a cave hall.

![A chapel built in MagicaVoxel standing in the cave in the headlamp's warm pool of light: a tall stone tower with a narrow window between two lower wings, ore glowing on the rock to the left](docs/images/chapel.webp)

<sub>A chapel from a `.vox` file, placed in the streamed cave, the headlamp on.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source cave --vox apps/flythrough/assets/structures/chapel/chapel.vox --eye 20,32,34,0,0 --lamp on
```

![The fortress's processional way at noon: two rows of tall cypresses on pale paving lead to the inner gate between round striped towers, the church's west front and a red-cross banner above it](docs/images/castle.webp)

<sub>The generated fortress on the hills at noon, from the outer gate up the cypress way.</sub>

![The fortress at dusk under a violet sky and a rising moon: concentric walls with round towers, the church's twin spires rising behind them, the hills fading into haze](docs/images/castle-skyline.webp)

<sub>The same fortress at 18:30, its spires over the walls.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source outdoor --castle-shot approach --time 12:00
```

### Simulation and determinism

- A server owns the world and logs every edit as an operation.
- A session replays from its seed and log to the same hash.
- Clients share the server's world or keep a replica that detects desync.
- Game logic runs natively or as a sandboxed WebAssembly component.
- A character controller that steps, slides, climbs ledges and falls.
- Seeded simulation tests: a failing scenario names its seed and shrinks to a file that replays it.

![A large dark voxel spider walking in place on the showcase floor, its eight legs stepping each on its own phase, pillars and glowing ores behind it](docs/images/spider-walk.webp)

<sub>The spider's walk clip, played from its text rig in the showcase hall.</sub>

### Audio

- 3D sound for headphones, mixed with HRTF.
- Walls muffle and block sound according to their material.
- Early reflections from the surfaces around the listener.
- A late reverb sized by the room the listener is in.

![Looking up into the cave castle's crossing: ribbed vaults meet under the lantern's dark shaft, rose windows and stained-glass lancets glow on both sides, the apse's gold mosaic and a row of candle flames below](docs/images/castle-candles.webp)

<sub>The cave castle's crossing, lit only by its candles and its stained glass.</sub>

Try it, with headphones; the menu's audio entries play a knock, a pulse and a hum:

```sh
cargo run --release -p flythrough -- --castle-shot crossing --lamp off --audio
```

### Tooling

- A testbed to fly, dig, and place lights, creatures and structures.
- One searchable menu; every setting shows its live value.
- An editor window around the testbed's view, and a line protocol an agent drives the same
  run through.
- A stats overlay with frame times, and each render pass's time on a GPU with timestamp
  queries.
- Headless runs that write stills, run reports and golden images.
- A tester build for Linux and Windows that benchmarks fixed camera paths.
- Shader hot reload: `--watch-shaders` rebuilds the pipelines when a WGSL file is saved.

![Rows of red, white and yellow text over the dark showcase hall: frame times, the five slowest GPU passes with the rest summed, the glance row of frame, main, bake and GPU milliseconds, a frame-time strip at the lower left](docs/images/hud.webp)

<sub>The stats overlay over the showcase hall.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --hud --shot crystals
```

### Profiling

- Scopes across every thread (the frame loop, the light bake, streaming and generation) and a
  lane per GPU pass, all compiled out unless a profiler feature is on.
- [Tracy](https://github.com/wolfpld/tracy) as the deep view: a live timeline while you play,
  the frame graph, statistics, saved captures. `scripts/setup-dev.sh` installs the pinned
  version.
- A dump for agents: a Chrome trace and a ranked text tree of the last 240 frames, and two
  dumps diffed by `scripts/profile-top.mjs`.
- In the window, a stat row over a 2 s frame-time strip; `F3` freezes on the next slow frame.

Try it, with the Tracy viewer open:

```sh
cargo run --release -p flythrough --features profiler-tracy -- --source cave --glide 300 --hud
```

The guide is [docs/profiling.md](docs/profiling.md).

## Gallery

![Looking straight up out of a dug shaft at a blue sky, the shaft's stepped walls dark on both sides, grass at their rims](docs/images/skylight.webp)

<sub>A dig through a tunnel's roof, opened to the sky.</sub>

![The walker, a blocky figure with two glowing eyes, striding in place between the hall's pillars](docs/images/walker-walk.webp)

<sub>The walker's walk clip, close up.</sub>

Every image here is the engine's own output, rendered from [the shot list](docs/images/shots.json)
by one command:

```sh
node scripts/shoot-images.mjs
```

## Wishlist

- [Water and lava with waves, then liquids that flow](docs/roadmap.md)
- [Clouds, weather and a night sky](docs/roadmap.md)
- [Dust, fog and smoke in a coarse volume](docs/roadmap.md)
- [Networking over QUIC, with late join from a seed and the log](docs/roadmap.md#m9-networking)
- [Lua for client-side scripts](docs/roadmap.md)
- [Sand, fire and flowing liquids at chunk scale](docs/adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
- [Hundreds of creatures at once](docs/backlog/entities.md#hundreds-or-thousands-of-entities)
- [Levels and logic written as text, then compiled](docs/references/designer-authoring.md)

## Development

The layout, building, the checks and how the project is run are in [the development guide](docs/development.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
