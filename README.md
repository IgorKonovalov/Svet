# Svet

A Rust voxel engine for worlds you dig, ray-marched on the GPU.

[![CI](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml/badge.svg)](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Release](https://img.shields.io/github/v/release/IgorKonovalov/Svet)](https://github.com/IgorKonovalov/Svet/releases)
[![X: @svet_voxel](https://img.shields.io/badge/X-@svet__voxel-black.svg?logo=x)](https://x.com/svet_voxel)

![Wide morning vista over grown voxel woods, conifer spires, valley mist and hills stretching out a kilometre into the far field under a clear blue sky](docs/images/banner.webp)

Svet streams worlds of small voxels that you can dig, fill and build on. Compute shaders
ray-march the voxels directly; only the distant land, out to about a kilometre, is drawn as
coarse meshes. The name is Slavic: *svet* means "light", and also "the world".

The target baseline is a 2019 mid-range desktop GPU (GTX 1660 / RX 5600 class, 6 GB VRAM) at
60 fps in the `Floor` profile (1080p output with FSR 2 at 2x). Because no baseline card is on
hand, performance is bracketed between two adapters on the dev machine (`docs/nfr.md`, loaded
readings): on an **RTX 3080 Laptop** (above baseline) at `Floor` 1080p with the 1 km far field
settled, GPU pass sums read 7.1 ms in the forest, 5.4 ms in the ruins and 2.9 ms in the cave
(12.4 ms wall p50 in the forest while loading); on the **AMD RADV RENOIR** iGPU (below
baseline), the `Portable` 720p profile (FSR 2 at 2x, 30 fps target) settles at 22.8 to 25.2 ms
wall time (19.4 to 21.7 ms GPU).

It is a library, not a framework. A game picks the crates it needs and keeps its own loop and
entities.

**Status:** pre-alpha. Read the [changelog](CHANGELOG.md), the [roadmap](docs/roadmap.md) and the budgets, [met and missed](docs/nfr.md), or follow dev updates on [@svet_voxel](https://x.com/svet_voxel).

## Quickstart

Download the archive for Linux or Windows from the
[releases page](https://github.com/IgorKonovalov/Svet/releases). Unpack it and run
`svet-tester`. Its menu opens each scene in a window.

### Prerequisites

- **Rust `1.97.1`**, pinned in [`rust-toolchain.toml`](rust-toolchain.toml) (`rustup` installs
  it automatically on first build).
- **Linux:** `clang`, `mold`, a Vulkan driver, Wayland/X11 headers, ALSA (`libasound2-dev`),
  and `udev` (`libudev-dev`). Exact package commands are in
  [the development guide](docs/development.md#building).
- **Windows:** Vulkan or DX12 GPU driver and the MSVC build tools `rustup` asks for.
- **macOS is not supported.**

### Run the testbed or editor

```sh
cargo run --release -p flythrough                                                         # a streamed cave; F7 lights the headlamp
cargo run --release -p flythrough -- --source showcase --shot hall                        # a 72 m hall lit by glowing ores and crystals
cargo run --release -p flythrough -- --source outdoor --trees forest --woods biomes  # grown woods and biomes over 1 km hills
cargo run --release -p flythrough -- --source ruins --shot lake                           # eroded canyon basin, lake and overgrown ruins
cargo run --release -p svet-editor -- --source ruins                                      # editor window around the fly-through view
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

## Features

### World and edits

- Bounded worlds, or endless ones streamed around the camera.
- Dig, fill and stamp at runtime; every edit reports what it changed.
- Spheres, boxes, capsules and a tool swept along a ray.
- Integer math: the same edits give identical voxels on Linux and Windows.
- Unsupported rock falls as one piece or crumbles to rubble.

![The headlamp's warm pool of light on stepped cave rock; three successive spheres carve a stepped circular crater into the wall while the light holds steady](docs/images/dig.webp)

<sub>Three successive spheres carved into the cave under the headlamp at fixed exposure, light settling cleanly across the new walls.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source cave --dig-at 40,48,56 --eye 32,32,32,180,-10 --lamp on --exposure 0.30
```

### Rendering

- Ray marching in WGSL compute shaders, with no meshes for the voxels near you.
- Plain cubes by default, smoothed normals as an option.
- Glass and other see-through materials.
- FSR 2 upscaling, ported to WGSL.
- Named quality profiles for 720p and 1080p output.

![The showcase hall in the dark: tall stone pillars studded with glowing amber ore veins, with cyan, violet and emerald crystals lighting the cavern beyond](docs/images/hall.webp)

<sub>The showcase hall with the headlamp off, lit by its glowing ores and crystals alone.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --shot hall
```

### Lighting

- Glowing voxels light the world; a dig re-lights what it opens.
- Light bakes per chunk in the background, off the render thread.
- Up to sixteen point and spot lights (four in the 720p profile), each casting a shadow unless
  its flag turns it off.
- The headlamp's light bounces off the rock around you.
- Exposure adapts like an eye: quick to light, slow to dark.

![Looking up into the cave castle's crossing: ribbed vaults meet under the lantern's dark shaft, rose windows and stained-glass lancets glow on both sides, the apse's gold mosaic and a row of candle flames below](docs/images/castle-candles.webp)

<sub>The cave castle's crossing, lit only by its candles and its stained glass.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --castle-shot crossing --lamp off
```

### Outdoors

- A physically based sky with a time of day the game sets.
- Sun and moon, with shadows across the hills.
- Sky light baked per chunk, like the light of glowing voxels.
- Exposure follows the sky, so a tunnel at noon stays dark.
- Aerial haze and a dawn ground mist, lit by the sun and the sky.
- A far field: the land drawn to about a kilometre in three coarser levels.
- Space-colonisation grown woods and biomes (`--woods biomes`) on rolling hills.
- Vegetation as world voxels: clumps and flower patches planted in the ruins, vines hung
  under the hills' lips as an option (`--vines`).
- A ruins demo world: an eroded canyon basin with a lake and overgrown ruins (`--source ruins`).

![Inside a grown voxel grove at 07:00: broadleaf trees, towering trunks and forest-floor shrubs catching warm golden morning sun above a pale misty valley stretching to the distant hills](docs/images/woods-dawn.webp)

<sub>Grown woods and biomes at 07:00, with golden morning sun, dawn ground mist and the 1 km far field.</sub>

![A grassy basin at morning, a blue lake beyond sandy dunes, a ruined stone tower and broken walls in the middle distance, tall orange canyon walls hung with green on both sides](docs/images/ruins-lake.webp)

<sub>The ruins demo world's lake in its eroded canyon at 09:00.</sub>

![Looking down a wide canyon at morning: a floor of grass and sand between steep orange rock walls hung with green, ruins on the right rim](docs/images/ruins-canyon.webp)

<sub>A canyon of the ruins demo world at 09:00, its rock beds in their own colours.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source outdoor --trees forest --woods biomes --spawn grove --time 07:00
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

![A large dark voxel spider walking in place on the showcase floor, its eight legs stepping each on its own phase, pillars and glowing ores behind it](docs/images/spider-walk.webp)

<sub>The spider's walk clip, played from its text rig in the showcase hall.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --entities 1 --entities-walk on --shot crystals \
  --lamp off --model apps/flythrough/assets/entities/spider/spider.rig --eye 190,384,218,0,-65
```

### Structures

- Any MagicaVoxel `.vox` scene, placed in the world as a structure.
- Each palette colour becomes a material: glass, glow or metal.
- Placed at generation time or at runtime, in any of 24 rotations.
- Material colours and glow update live from a text file.
- The testbed generates a castle: a Gothic church inside a crusader fortress on the hills, or
  inside a smaller fortress with a dungeon in a cave hall.

![The fortress's processional way at noon: two rows of tall cypresses on pale paving lead to the inner gate between round striped towers, the church's west front and a red-cross banner above it](docs/images/castle.webp)

<sub>The generated fortress on the hills at noon, from the outer gate up the cypress way.</sub>

![The fortress at dusk under a violet sky and a rising moon: concentric walls with round towers, the church's twin spires rising behind them, the hills fading into haze](docs/images/castle-skyline.webp)

<sub>The same fortress at 18:30, its spires over the walls.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source outdoor --castle-shot approach --time 12:00
cargo run --release -p flythrough -- --source cave --vox apps/flythrough/assets/structures/chapel/chapel.vox --eye 20,32,34,0,0 --lamp on
```

### Simulation and determinism

- A server owns the world and logs every edit as an operation.
- A session replays from its seed and log to the same hash.
- Clients share the server's world or keep a replica that detects desync.
- Game logic runs natively or as a sandboxed WebAssembly component.
- A character controller that steps, slides, climbs ledges and falls.
- Seeded simulation tests: a failing scenario names its seed and shrinks to a file that replays it.

### Audio

- 3D sound for headphones, mixed with HRTF.
- Walls muffle and block sound according to their material.
- Early reflections from the surfaces around the listener.
- A late reverb sized by the room the listener is in.

Try it, with headphones; the menu's audio entries play a knock, a pulse and a hum:

```sh
cargo run --release -p flythrough -- --castle-shot crossing --lamp off --audio
```

### Tooling

- A testbed to fly, dig, and place lights, creatures and structures.
- One searchable menu; every setting shows its live value.
- `svet-editor`: an egui editor window around the testbed's view, and a line protocol an agent
  drives the same run through (`--inspect`).
- A stats overlay with frame times, allocation counts, and each render pass's time on a GPU with
  timestamp queries.
- Headless runs that write stills, run reports and golden images.
- A tester build for Linux and Windows that benchmarks fixed camera paths.
- Shader hot reload: `--watch-shaders` rebuilds the pipelines when a WGSL file is saved.

![Rows of white and yellow text over the showcase hall: frame times, allocations per frame, the five slowest GPU passes with the rest summed, the glance row of frame, main, bake and GPU milliseconds, and a frame-time strip at the lower left](docs/images/hud.webp)

<sub>The stats overlay over the showcase hall.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source showcase --hud --shot hall
```

### Profiling

- Scopes across every thread (the frame loop, the light bake, streaming and generation) and a
  lane per GPU pass, all compiled out unless a profiler feature is enabled.
- **`--features profiler-tracy`:** streams live to [Tracy](https://github.com/wolfpld/tracy)
  (timeline, frame graph, statistics, saved captures; `scripts/setup-dev.sh` installs the pinned
  version).
- **`--features profiler`:** puffin-backed profiling for agents and the in-window profiler page:
  `--profiler-dump DIR` writes a Chrome trace and ranked text tree of the last 240 frames
  (diffed by `scripts/profile-top.mjs`), and `F3` arms/freezes the overlay on the next slow
  frame over a 2 s frame-time strip. The two profiler features are mutually exclusive.

Try it, with the Tracy viewer open (or swap `profiler-tracy` for `profiler` to use `F3` and `--profiler-dump`):

```sh
cargo run --release -p flythrough --features profiler-tracy -- --source cave --glide 300 --hud
```

The guide is [docs/profiling.md](docs/profiling.md).

Every image in this README is rendered headless from [the shot list](docs/images/shots.json) on a
local GPU and encoded with `ffmpeg` (`node scripts/shoot-images.mjs`; three archived lighting
figures under `docs/images/light/` are frozen in the manifest).

## Workspace crates

| Crate | Purpose |
|-------|---------|
| [`svet-world`](crates/svet-world) | Brick-map voxel storage, materials, integer edits and results, queries, prefabs, collapse, streaming and far-field clip levels, op logs, decoration and tree growth. Headless and deterministic. |
| [`svet-render`](crates/svet-render) | `wgpu` GPU mirror, WGSL compute ray marching, far-field raster, background light bake, sky and mist, denoising, FSR 2, bloom, entities, overlay and profiles. |
| [`svet-app`](crates/svet-app) | Thin optional `winit` shell (window, input, surface, frame loop). |
| [`svet-sim`](crates/svet-sim) | Deterministic cylinder sweeps, character controller and surface crawler (`svet-world` only). |
| [`svet-assets`](crates/svet-assets) | MagicaVoxel `.vox`, `.rig` entities/clips, material table files and `.voxtext`. |
| [`svet-entity`](crates/svet-entity) | Deterministic rigid-part voxel entities, fixed-point poses, clip sampling and entity ray queries. |
| [`svet-audio`](crates/svet-audio) | `cpal` HRTF headphone mixer with voxel occlusion, early reflections and room reverb. |
| [`svet-net`](crates/svet-net) | Server tick, op/input logs, `Logic`/`Host` traits and shared/replicated clients. |
| [`svet-runtime`](crates/svet-runtime) | Reusable frame-loop glue (streaming radius, light queue stepping, start-up stages, fixed-step tick). |
| [`svet-script-wasm`](crates/svet-script-wasm) | Sandboxed `wasmtime` host for deterministic WebAssembly logic components (opt-in). |

The demo apps (`flythrough`, `svet-editor`, `castle`, `ruins`, `terrain`, `svet-tester`) and
deterministic simulation test suite (`svet-dst`) are listed in
[the development guide](docs/development.md#layout).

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
let centre = Fixed3::voxels([32, 32, 24]);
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

No window and no hardware GPU needed: the platform's software adapter (**Lavapipe** via
`mesa-vulkan-drivers` on Linux, **WARP** on Windows) renders a closed rock room lit by a glowing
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

## Wishlist

- [Water and lava with waves, then liquids that flow](docs/roadmap.md)
- [Clouds, weather and a night sky](docs/roadmap.md)
- [Dust, fog and smoke in a coarse volume](docs/roadmap.md)
- [Networking over QUIC, with late join from a seed and the log](docs/roadmap.md#m9-networking)
- [Lua for client-side scripts](docs/roadmap.md)
- [Sand, fire and flowing liquids at chunk scale](docs/adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
- [Hundreds of creatures at once](docs/backlog-archive.md#hundreds-or-thousands-of-entities)
- [Levels and logic written as text, then compiled](docs/adrs/0072-designer-authoring-is-a-layered-text-stack-text-files-a-separate-compiler-an-optional-editor.md)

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
