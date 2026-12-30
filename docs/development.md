# Development

How the repository is laid out, how to build and check it, and how the work is run. The
[README](../README.md) is the tour; this page is for working on the engine.

## Layout

| Path | Owns |
|------|------|
| [`crates/svet`](../crates/svet) | Thin umbrella facade crate re-exporting the 10 core `svet-*` crates behind opt-out default features plus opt-in `script-wasm` and `profiler` (ADR-0145). |
| [`crates/svet-world`](../crates/svet-world) | Voxel storage, materials, edit ops and their results, queries, prefabs, collapse, streaming with the far field's clip levels, the op log, integer noise and curves, the decoration pass. Headless and deterministic: no GPU, no wall clock, no unseeded RNG. |
| [`crates/svet-render`](../crates/svet-render) | `wgpu`: the GPU mirror, compute ray marching, the far field's raster, the baked light and its live queue, lights, sky and aerial perspective, optical liquid surfaces, denoise, FSR 2, exposure, bloom, entities, the overlay, render settings and profiles. All WGSL lives here. |
| [`crates/svet-app`](../crates/svet-app) | Thin, optional `winit` shell: window, input, surface, frame loop, a splash before the world loads. `examples/minimal_window.rs` is the README's window. |
| [`crates/svet-sim`](../crates/svet-sim) | Cylinder sweeps, the character controller and the surface mover. Depends on `svet-world` only. |
| [`crates/svet-assets`](../crates/svet-assets) | `.vox` parsing and writing, palette entries as material rows, `.vox` scenes to prefabs and placements, `.rig` files to entity models and clips, voxels drawn as text. |
| [`crates/svet-net`](../crates/svet-net) | The byte channel, the server tick with its op and input logs, the `Logic` and `Host` traits, shared and owned clients. |
| [`crates/svet-script-wasm`](../crates/svet-script-wasm) | The `wasmtime` host for logic components; `guests/` holds the test components. Not in the default build. |
| [`crates/svet-audio`](../crates/svet-audio) | `cpal` output, the HRTF mixer on the device callback, occlusion and early reflections through the material table; the HRIR pack under `assets/`. Depends on `svet-world` only. |
| [`crates/svet-entity`](../crates/svet-entity) | Voxel-model entities: rigid parts as prefabs, fixed-point poses, clips sampled by tick, entity sockets, the entity ray query. Headless and deterministic; depends on `svet-world` only. |
| [`crates/svet-physics`](../crates/svet-physics) | Fixed-point rigid-body solver (ADR-0127): greedy brick-box compound shapes, SAT manifolds, sequential impulses, island sleep, `Prop`/`Debris` lifecycles and proxy occupancy. Headless and deterministic; depends on `svet-world`, `svet-entity` and `svet-sim`. |
| [`crates/svet-runtime`](../crates/svet-runtime) | The frame's engine glue as 11 modules a game calls from its own loop (ADR-0107): `edit`, `entity_pool`, `far`, `inspect`, `light`, `media`, `profiler`, `startup`, `streaming`, `tester` and `tick`. Not deterministic: it reads the GPU mirror. |
| [`crates/svet-dst`](../crates/svet-dst) | Deterministic simulation testing: seeded scenarios with invariants after every step and a shrinker to a `.dst` file. Dev-only, a default member. |
| [`apps/flythrough`](../apps/flythrough) | The engine's own testbed binary; `logic/` is its dig logic, built natively or as a component; `assets/entities/` is the entities library. |
| [`apps/editor`](../apps/editor) | `svet-editor`: one window of egui panels around the fly-through's run, and the line protocol an agent drives the same run through ([Editor](#editor)). |
| [`apps/atoll`](../apps/atoll) | The tropical atoll, coral lagoon and open-ocean demo world (`Plan 0183`): pull-evaluated integer bathymetry, 3D karst sea-stacks and submerged coral arches, leaning coconut palms and corals, its material file, named shots (`shore`, `lagoon`, `reef`, `overlook`) and CPU preview PNGs. The fly-through opens it as `--source beach`. |
| [`apps/castle`](../apps/castle) | The generated castle: its parts as boxes and integer rules, each on a stage, written as a `.vox` scene of one model per tile and stage on the stage's layer; its material file, sites and named shots. The fly-through stamps it under `--castle`, in the cave's hall or on the outdoor hills. |
| [`apps/flora`](../apps/flora) | Deterministic integer flora and geology recipes (`Plans 0199–0200`, ADR-0141): 7 ecological tree `Habit`s, multi-leader broadleaf scaffolds, whorled conifers, analytical far palms, reef corals, 4-tier undergrowth, boulders, giant Vvardenfell fungi and `--source specimens` plinth-studio presets. |
| [`apps/nepal`](../apps/nepal) | 1:1 public-domain NASADEM Upper Khumbu Himalayas world (`Plan 0203`): `3,575..8,779 m` ASL across `5.2 km` vertical relief + `20 km` toroidal far skirt, moraine boulders, krummholz junipers, tarns (`Imja Tsho`, `Dingboche`) and named shots (`tarn`, `amadablam`, `glacier`, `summit`). Opened as `--source nepal`. |
| [`apps/notre-dame`](../apps/notre-dame) | Pull-evaluated `5 cm` Notre-Dame de Paris and Île de la Cité world (`Plans 0177–0179`, ADR-0132): Gothic limestone shell, walkable *"La Forêt"* oak roof trusses, `metallic` lead roof, `96 m` 1859 *flèche*, stained-glass maps and shared `.vox` sculptures. Opened as `--source notre-dame`. |
| [`apps/ruins`](../apps/ruins) | The ruins demo world: a seeded canyon carved by erosion, with lakes, as a `WorldSource`, its material file, named shots, and the preview example (height, slope and a material slice as PNGs, no GPU). The fly-through opens it as `--source ruins`. |
| [`apps/terrain`](../apps/terrain) | Terrain recipes on the engine's noise (ADR-0102): fBm sums with their gradients, warp, an erosion filter, the basin the ruins canyon samples (ADR-0110), `1.5 km` alpine `MountainSource` (`--source mountains`, Plan 0166), and the relief example (a hillshade PNG, no GPU). |
| [`apps/tester`](../apps/tester) | `svet-tester`, the tester build's launcher: a menu that runs the fly-through per scene as a child process via `svet-runtime::tester` and packs a report. |
| [`dist/`](../dist) | What the tester archives ship beside the binaries, plus [`ITCH-PAGE.md`](../dist/ITCH-PAGE.md) showcase copy. |
| [`site/`](../site) | Static Astro 5 website (`https://svetengine.com`, ADR-0147) and DigitalOcean App Platform spec in [`.do/app.yaml`](../.do/app.yaml). |
| [`scripts/`](../scripts) | The repository gates (`check-*.mjs`, `bugs.mjs`), `sync-site.mjs`, the changed-crates test runner, the guest build, the clip recorder, the image shoot and the tester packaging. |
| [`docs/`](.) | [Visual architecture](architecture.md), [the consumer guide](consumer-guide.md), [roadmap](roadmap.md), [budgets](nfr.md), [ADRs](adrs/README.md), [plans](plans/README.md), [backlog](backlog.md), [active bugs](bugs.md), [the fly-through's keys and flags](flythrough.md), [the entities](entities.md), [profiling](profiling.md), [showcase script](showcase-script.md), [architecture reviews](reviews/), [annotated references](references/). |

Further crates (Lua scripting, the network transport) are added one plan at a time; the
roadmap names them.

## Building

The toolchain is pinned in [`rust-toolchain.toml`](../rust-toolchain.toml); `rustup` installs
it on first use. Linux, Windows and macOS (13+ on Apple Silicon and Intel, Metal backend;
[ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md))
are the supported platforms.

On Linux, `.cargo/config.toml` links with `clang` and `mold` (with unpacked split DWARF and
zlib-compressed skeleton debug sections so test binaries stay half the size while keeping
`RUST_BACKTRACE=1` `file:line` frames), `winit` and `wgpu` need the
X11/Wayland headers and a Vulkan driver, `cpal` needs the ALSA headers, and `gilrs` (the
gamepad) needs libudev. On Debian or Ubuntu:

```sh
sudo apt-get install clang mold pkg-config libxkbcommon-dev libwayland-dev mesa-vulkan-drivers libasound2-dev libudev-dev
```

On macOS, Xcode Command Line Tools (`xcode-select --install`) are the only system prerequisite:
`wgpu` targets Metal directly, `winit` uses AppKit, `cpal` uses CoreAudio and `gilrs` uses
IOKit.

Then:

```sh
cargo build
cargo run --release -p flythrough
```

The dev profile keeps line tables only (a backtrace names file and line); for a debugger's
variables, `cargo build --profile debugging` builds with full debug info into `target/debugging/`.

To run the fly-through's logic as a WebAssembly component, add the target once and build the
components first:

```sh
rustup target add wasm32-wasip2
scripts/build-guests.sh
cargo run --release -p flythrough --features wasm -- --level --logic wasm
```

[`scripts/setup-dev.sh`](../scripts/setup-dev.sh) installs the developer tools in one step, each
at an exact version: the pinned Rust toolchain and the WebAssembly target through `rustup`, the
cargo tools the checks and the tester archives use (`cargo install --locked` at a pinned
version, skipped when already there), and Tracy through `scripts/install-tracy.sh`. The script
is the source of the pins. `--dry-run` prints every pin, with each download's URL and sha256,
and installs nothing; `--no-tracy` leaves Tracy out. It installs no system packages: on Linux
the libraries above come from the distribution, macOS needs only Xcode Command Line Tools (and
skips `install-tracy.sh`), and Windows (under Git Bash) needs only the MSVC build tools `rustup`
asks for.

### The fly-through

With no flags it streams an unbounded seeded cave around the camera. Digs, fills and the bench
go through an in-process server, so every edit you see came back as a client event.

```sh
cargo run --release -p flythrough -- --level                  # the bounded level
cargo run --release -p flythrough -- --source showcase        # a 72 m hall lit by four ores
cargo run --release -p flythrough -- --source outdoor         # hills and a cave mouth under a sky
cargo run --release -p flythrough -- --source ruins --shot lake  # the ruins demo's canyon and a lake
cargo run --release -p flythrough -- --source beach --shot shore # the tropical atoll, lagoon and 20 km ocean
cargo run --release -p flythrough -- --source nepal --shot tarn  # 1:1 Khumbu Himalayas & glacial tarn
cargo run --release -p flythrough -- --source notre-dame --shot parvis # 5 cm Notre-Dame de Paris
cargo run --release -p flythrough -- --source specimens       # isolated flora & geology plinth studio
cargo run -p atoll --example preview -- --seed 1 --out live/atoll # its bathymetry, water-tint and slice PNGs
cargo run -p ruins --example preview -- --seed 1 --out live/preview  # its height, slope and slice PNGs
cargo run --release -p terrain --example relief -- --out live/relief  # the hills' hillshade
cargo run --release -p flythrough -- --help                   # every flag
```

[`docs/flythrough.md`](flythrough.md) has the keys, the gamepad, the flags and what the exit
lines (`frames:` and the rest) mean; `flythrough --keys` prints the menu's whole tree. Walking
(`G`), `BodyWorld` rigid-body physics, `Server::coarse` and structural collapse run on all
bounded and streamed worlds; only the local `Run::coarse` HUD/report readout is bounded-only
(`--level`, `--source showcase`, `--room`).

The tester build's launcher, `cargo run --release -p svet-tester`, opens a menu that runs the
fly-through once per scene and packs the reports into a zip
([`dist/README-TESTER.txt`](../dist/README-TESTER.txt)).

### Examples and benches

Each crate's examples are under its `examples/` and its benches under `benches/`: `cargo run
--release -p <package> --example <name>`, `cargo bench -p <package> --bench <name>`. The storage
figures of [`docs/nfr.md`](nfr.md) section 3 come from `cargo run --release -p flythrough
--example world_budget -- --chunks 20,20,8 --census`; the example's usage line names its other
modes (`--stream`, `--source`, `--veins`, `--surface`).

### Profiling

The fly-through's frame profiler has two builds, `--features profiler-tracy` (Tracy, the deep
view) and `--features profiler` (a dump for agents and the window's profiler page); without
either the engine's scopes compile to nothing. [`docs/profiling.md`](profiling.md) is the
guide: the setup, what each build gives, and how to find a slow frame.

### Editor

`apps/editor` (`svet-editor`) is one window around the fly-through's run (ADR-0115): egui
panels drawn with `egui-wgpu` on the engine's device, the run rendered offscreen at the scene
panel's size in the middle. It takes the fly-through's flags and names no entry of its own:
the inspector draws what the run's `tree` gives it and the scene panel what `scene` gives it,
and each click is a protocol line answered by the run in process. What each panel holds and
the view's keys are in [the fly-through's guide](flythrough.md#the-editor-and-its-protocol).

`--inspect [ADDR]` opens the same protocol on a loopback port, on `flythrough` and on
`svet-editor`, so an agent drives the run the owner is looking at:

```sh
cargo run -p svet-editor -- --source ruins            # the editor
cargo run -p flythrough -- --inspect                  # a run with the port, 127.0.0.1:8586
```

The protocol, version 1: one line a message, tab-separated fields (`\t` below), UTF-8; a
reply's first field is its verb, and an error names the 1-based field it is at
(`err\t2\tno entry "lampp"; nearest: lamp, lamp bounce`).

| Line | Answer |
|------|--------|
| `hello\t1` | `ok\tsvet-inspect\t1\tflythrough\tVERSION\tPAGES` (the pages `rows` answers, comma-separated), or `err\t2` naming the version the run speaks |
| `tree` | `entry\tGROUP\tLABEL\tKIND\tWORDS\tKEYS\tRANGE\tNEEDS[\tCHOICES]` per menu entry (`KIND` is `flip`, `number` or `action`; `-` for an empty field; optional pipe-separated `CHOICES` for dropdown cycles), then `end` |
| `scene` | `node\tID\tPARENT\tKIND\tLABEL\tGROUPS` per thing of the run (including live placed `entity-N`, `light-N` and `structure-N` child nodes and the `tree` groups each opens, comma-separated; `-` for none), then `end` |
| `focus\tID` | aim the camera at and select a live `scene` instance node (`entity-N`, `light-N` or `structure-N`): `ok\tfocus\tID` |
| `files[\tDIR]` | `file\tKIND\tPATH` per file under `DIR` (the assets folder without one) the run takes, `KIND` `scene` (`--vox`), `model` (`--model`) or `materials` (`--materials`), then `file\tpath\tNAME` per camera path (`--path`), then `end` |
| `open\tPATH` | the run restarted with the file or camera path under its kind's flag: `ok\topen\tKIND\tPATH`; `err\t2` for a file the run takes no flag for |
| `import\tPATH[\tcopy]` | parse a `.vox` file live without restarting the world, append new palette/`MATL` rows into the `4096`-row material slab, optionally copy to `assets/structures/`, and select its 3D placement ghost: `ok\timport\t...` |
| `pause` / `play` / `step` | the run's tick and time of day held, let go, or let through one tick and held: `ok\tpaused\tTICK` or `ok\tplaying\tTICK` (a bare `step`; `step\tLABEL` is a number's) |
| `get\tLABEL` | `value\tLABEL\tWORDS` |
| `flip\tLABEL` | the menu's `Enter` on a switch or a cycle: `ok\tLABEL\tWORDS` with the new words |
| `step\tLABEL\t+1` / `-1` | an arrow on a number: `ok\tLABEL\tWORDS\tRANGE`, then `held` when the step met the range's end |
| `set\tLABEL\tWORDS` | the entry flipped or stepped until it reads `WORDS` (its words, its value without the label, or its mode); else back where it was and `err\t3` naming the cycle's states or the range |
| `act\tLABEL` | the menu's `Enter` on an action: `ok\tLABEL` (and its words, for an action with a mode) |
| `watch\tglance` / `unwatch\tglance` | `ok\twatch\tglance`, then each frame `glance\tFRAME\tMAIN\tBAKE\tGPU\tFPS` in ms (`-` for a figure the frame did not have) |
| `watch\tnotices` / `unwatch\tnotices` | `ok\twatch\tnotices`, then `notice\tTEXT` each time the window's notice row changes |
| `rows\tPAGE` | the page's rows as the window draws them, `row\tPAGE\tN\tCOLOUR\tTEXT` from `N` 1 (`white`, `yellow`, `red`, `gray`), then `end`: `place`, `perf`, `light` and `memory` (the stats rows split, bytes in MB; `perf` is the profiler's two rows while its page shows), and `notice` (the notice row) |
| `contour[\tSIZE[\tSTEP]]` | top-down elevation grid (`SIZE x SIZE`, default `48`, spaced by `STEP` voxels, default `8`) around the camera: `contour\tSIZE\tSTEP\tX0\tY0\tZMIN\tZMAX`, `contour\trow\tY\tZ,..` (`-` for empty columns), then `end` |
| `dump-profile[\tROOT]` | atomically write the latest profiler spike bundle (`trace.json`, `tree.txt`, `frame.png`, `pose.json`) under `live/profiles/latest/` (or `ROOT/latest/`): `ok\tdump-profile\tDIR` |
| `belt` / `belt\tassign\|select\|pick` | `belt` lists `slot\t1..9\tITEM\|none\tLABEL\tKIND\tTILE\|none\tarmed\|holstered` rows + `end`; `belt\tassign\t1..9\tITEM\|none` sets a slot, `belt\tselect\t1..9\|off` arms or holsters, `belt\tpick` eyedropper-picks at the crosshair |
| `specimen\tlist\|load\|set\|reset\|layout` | drive `--source specimens` / `Tab::Specimens` (ADR-0141): `list` emits `specimen\tID\tCAT\tLABEL` + `end`; `load\tID`, `set\tKEY\tVAL` and `reset` restamp the plinth and emit `ok\tspecimen\t...`, `knob` and `stat` rows; `layout\tsingle\|lifecycle\|gallery` switches studio layout |
| `media\tlist\|add\|move\|set\|remove` | inspect or mutate live `MediaVolume` / `ThermalEmitter` instances (`fog`, `smoke`, `fire`, up to `MAX_MEDIA_VOLUMES = 32`, ADR-0133): `list` emits `media\tID\tKIND\t...` + `end`; `add`, `move`, `set` and `remove` update the live volume list without reloading the world |

An agent drives the same port with `nc`:

```sh
cargo run -p flythrough -- --headless --frames 600 --inspect 127.0.0.1:8586 &
printf 'flip\tlamp\n' | nc -q 1 127.0.0.1 8586       # ok\tlamp\tlamp on
printf 'watch\tglance\n' | nc -q 1 127.0.0.1 8586    # ok, then a glance line a frame
```

## Checks

CI runs the gate on every push on Linux, Windows and macOS ([`ci.yml`](../.github/workflows/ci.yml)
is the list; Windows runs the CPU tests and DX12 pipeline creation on WARP; macOS runs
`ci-macos` CPU tests, Wasm equality, `svet-tester --system-json` and Metal pipeline creation
when the runner exposes a Metal adapter, while Linux's `gpu_shader_portability` translates every
shader offline to MSL 2.4 and checks Metal's 31-buffer-slot cap). Locally:

```sh
scripts/lane.sh new <name> [<base>] [--full-checkout]   # bootstrap worktree, link.sh, guest .wasm, sparse docs on plan-*
scripts/lane.sh phase [gpu_a,gpu_b]              # fmt, narrowed clippy/quick/doctests, optional RTX gpu_*
scripts/lane.sh soak-one <pkg> <binary> <test>   # one ignored soak/reading test under the perf lock
scripts/lane.sh tip                              # sole tests in reach, ci-cheap.mjs --no-cargo and narrowed cargo doc
node scripts/test-changed.mjs --profile quick    # the crates a change touched, no GPU
node scripts/test-changed.mjs --profile gpu --binaries gpu_one_frame   # named GPU binaries, on the RTX
node scripts/test-changed.mjs --profile gpu --binaries gpu_one_frame --adapter lavapipe   # the same, goldens compared
SVET_REQUIRE_SOFTWARE_ADAPTER=1 cargo nextest run --profile gate   # the gate tier, at a plan's tip and close
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check && cargo deny check
```

A GPU test that finds no software Vulkan adapter fails, naming itself, wherever
`SVET_REQUIRE_SOFTWARE_ADAPTER=1` is set: on CI, in `test-changed.mjs`'s gpu, gate, soak and full
tiers, and in the gate command above. Without it the test prints `skipped` and passes, a green
run that tested nothing; `test-changed.mjs --allow-skip` asks for that on a machine without
lavapipe.

The gpu tier of `test-changed.mjs` takes `--adapter rtx|lavapipe`. `rtx`, its default, is the
fast run while a change is in work: it sets `SVET_TEST_ADAPTER=rtx`, the asserting tests open
their device on the hardware adapter of that name (on lavapipe, with a printed line, where
there is none), and every binary and test named `golden` is left out, because the baselines
are lavapipe's. A failure there is read again with `--adapter lavapipe` before it counts.
`lavapipe` is the run that proves: a plan's close, the gate and the soak tiers take no other.
Every test run of the script is `--no-fail-fast`, so one failure does not hide the tests
behind it. The quick tier's heaviest CPU tests run one at a time in the `heavy-cpu` group of
`.config/nextest.toml`.

GPU tests run headless on a software Vulkan adapter (a pinned build of Mesa's lavapipe) on
CI's Linux arm, where the golden baselines are blessed, so every feature has a test that needs
no window. CI also prints readings, not gates: the gate tests' times against the line in
`docs/nfr.md` section 7, each compute pass's pipeline creation time, and the tester's system
report. The doc and tree gates are `scripts/check-*.mjs`; a `v*` tag builds the tester archives
([`release.yml`](../.github/workflows/release.yml)). Two of them hold the API's shape:

```sh
node scripts/bugs.mjs check                      # active bug ledger format, 8-line cap, cited paths and closed-plan orphans
node scripts/bugs.mjs list --area svet-render    # active bugs filtered by crate/app area on demand
node scripts/check-publish-hygiene.mjs           # crates.io/docs.rs manifest hygiene across all workspace crates
node scripts/check-site.mjs                      # website pins, .astro line caps, .do/app.yaml and llms digest drift
node scripts/sync-site.mjs                       # regenerate site/ engine-meta.json, media/, og-card.jpg, llms*.txt
yarn --cwd site dev                              # preview https://svetengine.com locally (runs sync-site.mjs first)
yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build
scripts/publish-crates.sh --dry-run              # verify all 12 .crate tarballs (< 4 MiB) and topological publish
scripts/publish-itch.sh --dry-run --dir <DIR>    # verify 4 unpacked svet-tester archives and itch.io butler channels
node scripts/check-surface.mjs                   # each consumer crate's root names against its pin
node scripts/check-surface.mjs --against <rev>   # the root names added and removed since <rev>
node scripts/check-spelling.mjs                  # identifiers, files, flags and values in American
```

`check-surface.mjs` also fails on a root name two consumer crates share; after a deliberate
change, `--write-pins` rewrites its table. `check-spelling.mjs` reads code, not prose
(comments, rustdoc and `docs/` keep their spelling); `--public` reads only the public names.

The soak tier (`#[ignore = "soak"]` and the `sole:` marks) is in no gate and not in CI's push
run: a hosted 4-vCPU runner could not finish it. [`scripts/soak-night.sh`](../scripts/soak-night.sh)
runs it weekly on the dev box under the perf lock, its log kept under `~/Work/svet-soak-logs`
and its reading in [`docs/nfr/07-startup-and-build.md`](nfr/07-startup-and-build.md#the-weekly-soak-on-the-dev-box);
[`docs/nfr.md`](nfr.md) section 7 has the steps. [`soak.yml`](../.github/workflows/soak.yml)
has no schedule and runs the same tier on CI only when dispatched by hand from the Actions tab.

## Window rehearsals

Before opening an interactive live session, [`scripts/rehearse-window.mjs`](../scripts/rehearse-window.mjs)
renders each run of a session runner (`--runner`) or list file (`--list`) headless, encodes the
stills, verifies mode flags and key hints, and writes an `index.md` sheet:

```sh
node scripts/rehearse-window.mjs --adapter rtx --out live/rehearse --runner live/session1.sh
```

On warm multi-shot runs (the default; pass `--cold` to disable), the rehearsal runs one lightweight
1-frame primer (`--pre-roll near --frames 1`) before the first cell so driver pipeline caches stay
hot across the batch, forwards `--pre-roll near` to each cell that does not pass its own
`--pre-roll` (keeping `flythrough --headless`'s own default `--pre-roll full` untouched for golden
tests), and composes A/B split-screen comparison PNGs (`<run>-vs-<before>.png`, divider set by
`--split`, default `0.5`) directly from the rendered stills without cold-booting per cell.

## The README's images

Every image the README shows is a row of [`docs/images/shots.json`](images/shots.json): the
scene, the camera, the clock and the flags that make it. `node scripts/shoot-images.mjs`
renders every row headless and encodes it. `node scripts/check-images.mjs` holds each file
under its size cap, every image under `docs/images/` to a row or the manifest's `frozen` list,
and every image reference in the markdown to its alt text. After a change to the
look, refreshing the images is that command and a commit. To choose between looks, give a row
`candidates` (2 to 9 flag sets merged over its own): `node scripts/shoot-images.mjs
--candidates` renders each into `target/shots/candidates/` and tiles a row's candidates into
one labelled sheet, with an `index.html` over all of them. A row that shows outdoor land takes
its still after the land has loaded and the light has settled, by frame count: in the row's log
(`target/shots/<id>.log`) the `far field: filled ...` line (where the far field draws) and the
first `bake queue: empty ...` line come before the `still:` line, with a margin, since both are
wall-time events. The options, the check against the committed files and how a row's tolerance
is read are in
[the fly-through's guide](flythrough.md#shooting-the-readmes-images).

`docs/images/shots.json` also carries `kind: "take"` entries for offline 60 fps showcase clips
(ADR-0120). `check-images.mjs`, default `shoot-images.mjs`, `--candidates`, and `--check` skip
them; `node scripts/shoot-images.mjs --takes [--only ID]` renders each via `--take DIR` and
encodes it with `scripts/record-clip.sh --format mp4 --fps 60 --width 1920 --crf 16` into
`~/Work/svet-showcase/<date>/<id>.mp4`. For a cheap preview of any take path before rendering a
full 4K `--profile rich` take, either fly it in a window with `--path ID --path-mode tour` or
render a fast take at `--profile portable --render 640x360`. Live-paced segments are recorded
with `scripts/record-screen.sh` (pass `--audio` to keep the device output as AAC).

## How the project is run

Work is plan-driven. A design question becomes an ADR when there is a rejected alternative worth
remembering ([`docs/adrs/`](adrs/README.md)), then a phased plan in
[`docs/plans/`](plans/README.md), then code. Decisions are recorded once and cited by number; a
closed plan moves to `docs/plans/done/` (and its readings log to `docs/plans/done/logs/`) via
`node scripts/close-plan.mjs NNNN` (which rewrites relative links, drops the active-roster row,
deletes any `taken:plan:NNNN` stanzas from [`docs/bugs.md`](bugs.md), and runs the doc gates). The [changelog](../CHANGELOG.md) entry and the version
bump are written at a release tag, from the plans closed since the last one. The
milestones are in the [roadmap](roadmap.md), the budgets every plan states its numbers against
in [`docs/nfr.md`](nfr.md), parked ideas in the [backlog](backlog.md), and active defects in
[`docs/bugs.md`](bugs.md) (deleted on fix via `scripts/bugs.mjs fix` or `close-plan.mjs`;
`git log -S BUG-NNNN -p docs/bugs.md` is the archive, ADR-0153).

The engine is being built alongside a first consumer game, but **nothing under `crates/` names
that game or any gameplay concept**. A game-specific need arrives as a requirement and is met
with a general mechanism.
