<div align="center">

# Svet

**A native Rust voxel engine for worlds you dig, ray-marched on the GPU.**

[![CI](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml/badge.svg)](https://github.com/IgorKonovalov/Svet/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/svet.svg?color=blue)](https://crates.io/crates/svet)
[![Release](https://img.shields.io/github/v/release/IgorKonovalov/Svet?color=blue)](https://github.com/IgorKonovalov/Svet/releases)
[![itch.io](https://img.shields.io/badge/itch.io-svetengine-6f42c1.svg?logo=itchdotio&logoColor=white)](https://svetengine.itch.io/svet)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![X: @svet_voxel](https://img.shields.io/badge/X-@svet__voxel-black.svg?logo=x)](https://x.com/svet_voxel)

[Website](https://svetengine.com) · [Download](#try-it-now) · [itch.io](https://svetengine.itch.io/svet) · [Gallery](#gallery) · [Architecture](#architecture) · [Library](#use-it-as-a-library) · [Headless & Agents](#headless-editor--agent-cli) · [Docs](docs/development.md) · [@svet_voxel](https://x.com/svet_voxel)

<img src="docs/images/banner.webp" alt="Morning panorama over grown voxel woods, conifer spires, valley mist and 4.1 km hills" width="100%">

</div>

**5–10 cm voxels · 5.2 km Himalayan & 1.5 km alpine relief · 4.1 km 5-level clipmap & 20 km far skirt · Deterministic integer edits · Native Rust + WGSL compute (`wgpu`)**

Svet streams worlds of small voxels (5 cm and 10 cm) you dig, fill and stamp at runtime. Near voxels ray-march directly in compute shaders with background-baked GI, metallic/GGX specular, daylight-transmitting stained glass and 3D temporal froxel volumetrics; distant terrain draws as a five-level 4.1 km clipmap (2.05 km at 5 cm) backed by a 4–20 km toroidal heightfield skirt across up to 5.2 km of Himalayan relief. It is a **library workspace, not a framework** — games pick crates and own their loop. (*Svet* is Slavic for "light" and "the world".)

**Pre-alpha** · [Changelog](CHANGELOG.md) · [Roadmap](docs/roadmap.md) · [Budgets & NFRs](docs/nfr.md)

---

## Try It Now

### Pre-built tester build (no Rust toolchain needed)

Download the Linux, Windows or macOS build from **[itch.io](https://svetengine.itch.io/svet)** (or grab the standalone archives from **[GitHub Releases](https://github.com/IgorKonovalov/Svet/releases)**), unpack it, and run `svet-tester` to open every scene interactively or run the camera-path benchmark suite.

### Build from source

Supports **Linux** (`clang`, `mold`, Vulkan, Wayland/X11, ALSA, `libudev`; packages in [docs/development.md](docs/development.md#building)), **Windows** (Vulkan/DX12 + MSVC) and **macOS 13+** (Metal on Apple Silicon and Intel). Rust `1.97.1` is pinned in [`rust-toolchain.toml`](rust-toolchain.toml).

```sh
# 1:1 Nepal Himalayas · 1.5 km alpine mountains · 5 cm Notre-Dame · tropical atoll · 4.1 km woods · egui editor
cargo run --release -p flythrough -- --source nepal --shot tarn --time 09:00
cargo run --release -p flythrough -- --source mountains --shot lake --time 09:30
cargo run --release -p flythrough -- --source beach --shot overlook
cargo run --release -p flythrough -- --source notre-dame --shot parvis --time 16:45
cargo run --release -p flythrough -- --source ruins --shot lake --time 09:00
cargo run --release -p flythrough -- --source outdoor --trees forest --woods biomes
cargo run --release -p flythrough -- --source outdoor --castle-shot approach --time 12:00
cargo run --release -p svet-editor -- --source specimens
```

Keys: `WASD` + mouse fly (`Shift` 4x faster, `Shift+Ctrl` 32x turbo) · Left/Right click dig/fill · `Tab` searchable settings · `F2` stats HUD · `F7` headlamp · `G` walk/fly · `F1` help ([docs/flythrough.md](docs/flythrough.md)).

---

## Gallery

### Outdoors, Himalayas, Tropical Atoll & Alpine Relief

<table>
<tr>
<td colspan="2"><img src="docs/images/nepal-tarn.webp" alt="1:1 Khumbu Himalayas Dingboche turquoise glacial tarn with moraine boulders, krummholz junipers and snow-draped Ama Dablam rising behind" width="100%"><br><sub><b>1:1 Khumbu Himalayas &amp; Ama Dablam</b> — public-domain NASADEM relief spanning 5.2 km with 20 km toroidal far skirt, moraine boulders, krummholz junipers and turquoise tarn water (<code>--source nepal --shot tarn</code>).</sub></td>
</tr>
<tr>
<td colspan="2"><img src="docs/images/mountains-lake.webp" alt="U-shaped alpine glacial valley at 09:30 with 1.5 km granite spires, couloir snow pockets, whorled subalpine conifer timberline and turquoise-to-sapphire lake reflections" width="100%"><br><sub><b>1.5 km alpine mountains &amp; glacial lake</b> — deterministic integer ridged peaks, couloir snow pockets, whorled subalpine conifer timberline and deep <code>LIQUID</code> lake reflections (<code>--source mountains --shot lake --time 09:30</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/atoll-lagoon.webp" alt="Tropical turquoise coral lagoon with palm-crowned motus, Seychelles granite karst outcrops, cumulus clouds and 20 km open ocean horizon" width="100%"><br><sub><b>Tropical coral lagoon &amp; karst</b> — shallow turquoise carbonate reef, Seychelles granite sea-stacks, coconut palms and 20 km ocean skirt (<code>--source beach --shot overlook</code>).</sub></td>
<td width="50%"><img src="docs/images/fungal-grove.webp" alt="Giant voxel mushrooms backlit by golden 3D froxel sun shafts and morning mist in a rare fungal grove biome" width="100%"><br><sub><b>Giant fungal grove &amp; god-rays</b> — rare procedural mushroom biome backlit by 3D temporal froxel volumetric shafts (<code>--source outdoor --trees forest --woods biomes</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/ruins-lake.webp" alt="Canyon basin lake at 09:00 with rippled turquoise-rim water, lakeside pines and reeds, ruined tower and steep stratified red cliffs" width="100%"><br><sub><b>Canyon basin lake &amp; ruins</b> — stratified red rock beds, rippled Fresnel/Snell <code>LIQUID</code> water, canyon pines and ruined tower (<code>--source ruins --shot lake</code>).</sub></td>
<td width="50%"><img src="docs/images/hills-sunset.webp" alt="Low-sun 17:30 light over rolling hills, golden mist and 4.1 km forest horizon" width="100%"><br><sub><b>Low-sun 4.1 km far field</b> — golden-hour ridge shadows across five clipmap levels (<code>--source outdoor --woods biomes --spawn vista --time 17:30</code>).</sub></td>
</tr>
<tr>
<td colspan="2"><img src="docs/images/woods-dawn.webp" alt="Grown voxel grove at 07:00 in golden morning sun with ground mist" width="100%"><br><sub><b>Grown woods &amp; biomes</b> — whorled conifers, space-colonisation broadleaves and 3D froxel dawn mist (<code>--source outdoor --woods biomes --spawn grove --time 07:00</code>).</sub></td>
</tr>
</table>

### Cathedrals, Stained Glass, Night Sky & Castles

<table>
<tr>
<td width="50%"><img src="docs/images/notre-dame.webp" alt="Notre-Dame de Paris 5 cm voxel West Front showing the 12.9 m stained-glass West Rose bar tracery, twin glazed lancets, Grande Galerie colonnade and unequal 69 m bell-louvered West Towers" width="100%"><br><sub><b>5 cm Notre-Dame West Front</b> — pull-evaluated Gothic limestone facade, 12.9 m West Rose bar tracery, Chimera Gallery and 69 m West Towers (<code>--source notre-dame --time 16:45</code>).</sub></td>
<td width="50%"><img src="docs/images/notre-dame-nave.webp" alt="Inside 5 cm Notre-Dame de Paris nave with symmetrical clerestory sun shafts slanting through 3D froxel mist toward the backlit West Rose" width="100%"><br><sub><b>5 cm cathedral nave &amp; clerestory shafts</b> — sunlit volumetric shafts streaming from clerestory lancets toward the West Rose (<code>--source notre-dame --shot nave</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/nepal-night.webp" alt="Moonlit Khumbu Himalayan snow ridges beneath a glowing full moon, starry sky and swirling high night cirrus" width="100%"><br><sub><b>Moonlit Himalayas &amp; night cirrus</b> — snow-draped Khumbu massif lit by phased moonlight and swirling night clouds (<code>--source nepal --time 00:00</code>).</sub></td>
<td width="50%"><img src="docs/images/ruins-night.webp" alt="Midnight canyon lake reflecting 9,096 BSC5 J2000 stars and the Great Rift Milky Way between canyon cliffs and pine silhouettes" width="100%"><br><sub><b>Night sky &amp; Milky Way reflections</b> — 9,096 BSC5 J2000 stars, Great Rift Milky Way, phased moon &amp; Purkinje tint reflected across rippled water (<code>--source ruins --time 00:00 --moon-phase 180</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/castle-portal.webp" alt="Castle church nave at 17:56 with golden sunset shaft through west portal below rose window" width="100%"><br><sub><b>Sunset portal shaft &amp; rose window</b> — daylight-transmitting stained glass and shafts (<code>--source outdoor --castle-shot nave --time 17:56</code>).</sub></td>
<td width="50%"><img src="docs/images/castle-apse.webp" alt="Cave castle nave looking east at candlelit apse chandelier and gold mosaic dome" width="100%"><br><sub><b>Cave cathedral chandelier</b> — baked emissive GI with headlamp off (<code>--castle-shot apse --lamp off</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/castle.webp" alt="Crusader fortress cypress way at noon leading to striped towers and Gothic church" width="100%"><br><sub><b>Crusader fortress at noon</b> — integer-generated fortress stamped on hills (<code>--source outdoor --castle-shot approach</code>).</sub></td>
<td width="50%"><img src="docs/images/castle-skyline.webp" alt="Crusader fortress and twin church spires at 18:30 dusk under violet sky and moon" width="100%"><br><sub><b>Dusk skyline &amp; twilight mist</b> — concentric walls, spires and sky-reflecting glass (<code>--source outdoor --castle-shot skyline --time 18:30</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/castle-candles.webp" alt="Cave castle crossing under the candle ring, ribbed vaults and apse mosaic" width="100%"><br><sub><b>Vaulted crossing &amp; candle ring</b> — shadowed candle light under Gothic ribs (<code>--castle-shot crossing --lamp off</code>).</sub></td>
<td width="50%"><img src="docs/images/hall.webp" alt="Showcase cavern hall lit by amber ore pillars and cyan, violet and emerald crystals" width="100%"><br><sub><b>Emissive ores &amp; crystals</b> — voxel-emissive GI in a 72 m cavern (<code>--source showcase --shot hall</code>).</sub></td>
</tr>
</table>

### Runtime Edits, Structural Collapse & Smooth Entities

<table>
<tr>
<td colspan="2"><img src="docs/images/castle-collapse.webp" alt="Breached crusader fortress Gothic church spire detaching and buckling mid-air as a rigid body over the rose window facade" width="100%"><br><sub><b>Structural collapse &amp; rigid-body physics</b> — unsupported masonry detaches into a fixed-point compound rigid body tumbling under <code>svet-physics</code> (<code>--source outdoor --castle-shot skyline</code>).</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/dig.webp" alt="Three spheres carved into a stepped cave wall under the headlamp" width="100%"><br><sub><b>Deterministic digging</b> — sphere carves reporting exact per-material voxel counts and live re-lighting (<code>--dig-at 40,48,56</code>).</sub></td>
<td width="50%"><img src="docs/images/spider-walk.webp" alt="Voxel spiders crawling smoothly over sunlit grassy rolling hills with cast sun shadows" width="100%"><br><sub><b>Surface-crawling entities</b> — fixed-point surface mover gliding smoothly across terraced hills (<a href="docs/entities.md">docs/entities.md</a>).</sub></td>
</tr>
</table>

---

## Architecture

```mermaid
flowchart TB
    subgraph CORE["Deterministic Core — no GPU · no wall clock · fixed-point"]
        WORLD["svet-world\nBrick map · integer edits\nstreaming · 5-level 4.1 km clipmap"]
        SIM["svet-sim · svet-physics · svet-entity · svet-assets\nCollision · rigid-body solver · voxel rigs\n.vox · .rig · .voxtext"]
        NET["svet-net · svet-script-wasm\nServer tick · OpLog · Channel\nnative or WASI logic"]
    end

    subgraph ENGINE["GPU, Audio & Runtime"]
        RENDER["svet-render (wgpu + WGSL)\nGPU mirror · compute march · far raster + 20 km skirt\n3D sun L0..L5 · baked GI · froxels · GGX · FSR 2"]
        RUNTIME["svet-runtime · svet-app\nStreaming & bake policy · inspect\noptional winit shell"]
        AUDIO["svet-audio (cpal)\nHRTF mixer · occlusion\nearly reflections · FDN reverb"]
    end

    subgraph APPS["Apps, Worlds & Tooling"]
        SCENES["nepal · atoll · notre-dame · flora\nruins · castle · terrain\nDemo worlds & generators"]
        FLY["flythrough · svet-editor\nTestbed · egui panels · --inspect CLI"]
        TEST["svet-tester · svet-dst\nBench launcher · deterministic sim tests"]
    end

    WORLD -->|"ChangeCursor + World"| RENDER
    SIM -->|"Poses & volumes"| RENDER
    NET -->|"Tick & OpLog"| RUNTIME
    WORLD -->|"Ray probes"| AUDIO
    WORLD -->|"WorldSource API"| SCENES
    RENDER --> FLY
    RUNTIME --> FLY
    AUDIO --> FLY
    SCENES --> FLY
    RUNTIME --> TEST
    TEST -.->|"Spawns bench runs"| FLY
    NET -.->|"Fault scenarios"| TEST
```

**Full visual architecture guide:** [docs/architecture.md](docs/architecture.md) walks through every subsystem across layers of zoom — [crate dependency DAG](docs/architecture.md#zoom-0--workspace--crate-dependency-graph), [threads & deployment](docs/architecture.md#zoom-1--runtime-threads-processes--deployment), [storage, streaming & VRAM mirror](docs/architecture.md#zoom-2--voxel-storage-streaming--gpu-mirror), [GPU frame pipeline](docs/architecture.md#zoom-3--gpu-frame-pipeline), [edit & replication lifecycle](docs/architecture.md#flow-a--deterministic-edit--replication-lifecycle), [live background GI bake](docs/architecture.md#flow-b--live-background-gi-bake-loop), [entities/sim/audio/DST](docs/architecture.md#flow-c--entities-simulation-assets-audio--dst), and [editor & agent CLI](docs/architecture.md#flow-d--editor-agent-cli--verification-loop).

**Target baseline:** 60 fps (`<= 16.6 ms`) at 1080p (`Floor`, FSR 2 at 2x) on discrete 6 GB GPUs (GTX 1660 / RX 5600 class; `Portable` provides a `<= 1.26 GiB` 720p low-VRAM preset without an iGPU or Metal frame-time gate). Dev-box brackets ([docs/nfr.md](docs/nfr.md)): **RTX 3080 Laptop** 1080p settled GPU p50 spans `2.67–16.42 ms` on `Floor` (`<= 16.6 ms` across every scene) and `4.86–15.99 ms` on `Rich` across cave, `5 cm` Notre-Dame, castle, woods, ruins, tropical atoll and `5.2 km` Nepal (`20.41–20.47 ms` `Rich` on 5-level `1.5 km` `mountains lake`).

---

## Headless, Editor & Agent CLI

Built first-class for humans and automated agents:

- **Headless & JSON runs:** `--headless --settled-start --settle-far --still-at F` writes stills and JSON run reports on hardware Vulkan/DX12 or software **Lavapipe** / **WARP** with no window. Every image above is reproducible from [`docs/images/shots.json`](docs/images/shots.json) via `node scripts/shoot-images.mjs --check`.
- **Editor & inspect protocol:** `svet-editor` wraps the live view in egui panels driven by the same `--inspect 127.0.0.1:8586` tab-separated protocol an agent drives with `nc` (`tree`, `scene`, `set`, `watch glance`, `rows perf`; [docs/development.md#editor](docs/development.md#editor)).
- **Profiling:** `--features profiler` writes Chrome traces and ranked trees (`--profiler-dump DIR`, diffed by `scripts/profile-top.mjs`); `--features profiler-tracy` streams to Tracy ([docs/profiling.md](docs/profiling.md)).

<img src="docs/images/hud.webp" alt="Stats overlay over showcase hall showing frame times, top five GPU passes and glance row" width="100%">

<sub>Stats HUD (`F2`): frame percentiles, GPU pass timestamps and memory counters.</sub>

---

## Use it as a library

Add the [`svet`](https://crates.io/crates/svet) umbrella crate (`cargo add svet`, [API docs on docs.rs](https://docs.rs/svet)) or depend on individual `svet-*` crates ([docs/consumer-guide.md](docs/consumer-guide.md)):

```toml
[dependencies]
# Umbrella facade re-exporting world, sim, entity, physics, assets, audio, net, render, app, runtime
svet = "0.104"

# Or pick a single headless crate (or opt out with `default-features = false` on `svet`):
# svet-world = "0.104"
# svet = { version = "0.104", default-features = false, features = ["world", "sim", "physics", "net"] }
```

Headless deterministic carve returning exact per-material counts:

```rust
use svet_world::{AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialTable};
use svet_world::{Mode, World};

let mut table = MaterialTable::new();
let stone = table.push(Material::named("stone"));
let ore = table.push(Material::named("ore"));

let ground = FnSource(move |v: [i32; 3]| match v[2] {
    20 => ore,
    z if z < 32 => stone,
    _ => AIR,
});
let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &ground, &table);
let (mut writer, _residency) = world.into_writer();

let dug = writer
    .apply(&EditOp::sphere(Fixed3::voxels([32, 32, 24]), 8 * FIXED_ONE, Mode::Carve))
    .unwrap();
assert_eq!(dug.changed_from, [(stone, 2012), (ore, 164)]);
```

Windowed rendering with `svet-app` ([`crates/svet-app/examples/minimal_window.rs`](crates/svet-app/examples/minimal_window.rs)):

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

Render one headless frame on Lavapipe or WARP: `cargo run -p svet-render --example one_frame`.

---

## Contributing

Svet is **open-source, not open-contribution**: external pull requests are not accepted and are closed automatically ([CONTRIBUTING.md](CONTRIBUTING.md)). Bug reports, deterministic repro commands, and `svet-tester` hardware reports are very welcome via [GitHub Issues](https://github.com/IgorKonovalov/Svet/issues/new/choose).

## AI Disclosure

Svet is architected, directed and visually verified by its human author, with AI coding agents assisting on plan-driven code, shaders, tests and docs under strict determinism, budget and visual-review gates.

## License

Dual-licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
