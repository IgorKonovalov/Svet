# Development

How the repository is laid out, how to build and check it, and how the work is run. The
[README](../README.md) is the tour; this page is for working on the engine.

## Layout

| Path | Owns |
|------|------|
| [`crates/svet-world`](../crates/svet-world) | Voxel storage, materials, edit ops and their results, queries, prefabs, collapse, streaming, the op log. Headless and deterministic: no GPU, no wall clock, no unseeded RNG. |
| [`crates/svet-render`](../crates/svet-render) | `wgpu`: the GPU mirror, compute ray marching, the baked light and its live queue, lights, sky, denoise, FSR 2, exposure, entities, the overlay, render settings and profiles. All WGSL lives here. |
| [`crates/svet-app`](../crates/svet-app) | Thin, optional `winit` shell: window, input, surface, frame loop, a splash before the world loads. `examples/minimal_window.rs` is the README's window. |
| [`crates/svet-sim`](../crates/svet-sim) | Cylinder sweeps, the character controller and the surface mover. Depends on `svet-world` only. |
| [`crates/svet-assets`](../crates/svet-assets) | `.vox` parsing and writing, palette entries as material rows, `.vox` scenes to prefabs and placements, `.rig` files to entity models and clips, voxels drawn as text. |
| [`crates/svet-net`](../crates/svet-net) | The byte channel, the server tick with its op and input logs, the `Logic` and `Host` traits, shared and owned clients. |
| [`crates/svet-script-wasm`](../crates/svet-script-wasm) | The `wasmtime` host for logic components; `guests/` holds the test components. Not in the default build. |
| [`crates/svet-audio`](../crates/svet-audio) | `cpal` output, the HRTF mixer on the device callback, occlusion and early reflections through the material table; the HRIR pack under `assets/`. Depends on `svet-world` only. |
| [`crates/svet-entity`](../crates/svet-entity) | Voxel-model entities: rigid parts as prefabs, fixed-point poses, clips sampled by tick, the entity ray query. Headless and deterministic; depends on `svet-world` only. |
| [`crates/svet-runtime`](../crates/svet-runtime) | The frame's engine glue as parts a game calls from its own loop: the streaming radius, the light queue's step and drain, start-up stages, the entity pool's recovery, a fixed-step tick. Not deterministic: it reads the GPU mirror. |
| [`crates/svet-dst`](../crates/svet-dst) | Deterministic simulation testing: seeded scenarios with invariants after every step and a shrinker to a `.dst` file. Dev-only, a default member. |
| [`apps/flythrough`](../apps/flythrough) | The engine's own testbed binary; `logic/` is its dig logic, built natively or as a component; `assets/entities/` is the entities library. |
| [`apps/castle`](../apps/castle) | The generated castle: its parts as boxes and integer rules, each on a stage, written as a `.vox` scene of one model per tile and stage on the stage's layer; its material file, sites and named shots. The fly-through stamps it under `--castle`, in the cave's hall or on the outdoor hills. |
| [`apps/ruins`](../apps/ruins) | The ruins demo world: a seeded canyon carved by erosion, with lakes, as a `WorldSource`, its material file, named shots, and the preview example (height, slope and a material slice as PNGs, no GPU). The fly-through opens it as `--source ruins`. |
| [`apps/terrain`](../apps/terrain) | Terrain recipes on the engine's noise (ADR-0102): fBm sums with their gradients, warp, an erosion filter, the basin the ruins canyon samples (ADR-0110), and the relief example (a hillshade PNG, no GPU). |
| [`apps/tester`](../apps/tester) | `svet-tester`, the tester build's launcher: a menu that runs the fly-through per scene and packs a report. |
| [`dist/`](../dist) | What the tester archives ship beside the binaries. |
| [`scripts/`](../scripts) | The repository gates (`check-*.mjs`), the changed-crates test runner, the guest build, the clip recorder, the image shoot and the tester packaging. |
| [`docs/`](.) | [The consumer guide](consumer-guide.md), [roadmap](roadmap.md), [budgets](nfr.md), [ADRs](adrs/README.md), [plans](plans/README.md), [backlog](backlog.md), [the fly-through's keys and flags](flythrough.md), [the entities](entities.md), [profiling](profiling.md), [architecture reviews](reviews/), [annotated references](references/). |

Further crates (Lua scripting, the network transport) are added one plan at a time; the
roadmap names them.

## Building

The toolchain is pinned in [`rust-toolchain.toml`](../rust-toolchain.toml); `rustup` installs
it on first use. Linux and Windows are the supported platforms.

On Linux, `winit` and `wgpu` need the X11/Wayland headers and a Vulkan driver, `cpal` needs the
ALSA headers, and `gilrs` (the gamepad) needs libudev. On Debian or Ubuntu:

```sh
sudo apt-get install pkg-config libxkbcommon-dev libwayland-dev mesa-vulkan-drivers libasound2-dev libudev-dev
```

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
the libraries above come from the distribution, and Windows (under Git Bash) needs only the
MSVC build tools `rustup` asks for.

### The fly-through

With no flags it streams an unbounded seeded cave around the camera. Digs, fills and the bench
go through an in-process server, so every edit you see came back as a client event.

```sh
cargo run --release -p flythrough -- --level                  # the bounded level: walk, collapse, coarse grid
cargo run --release -p flythrough -- --source showcase        # a 72 m hall lit by four ores
cargo run --release -p flythrough -- --source outdoor         # hills and a cave mouth under a sky
cargo run --release -p flythrough -- --source ruins --shot lake  # the ruins demo's canyon and a lake
cargo run -p ruins --example preview -- --seed 1 --out live/preview  # its height, slope and slice PNGs
cargo run --release -p terrain --example relief -- --out live/relief  # the hills' hillshade
cargo run --release -p flythrough -- --help                   # every flag
```

[`docs/flythrough.md`](flythrough.md) has the keys, the gamepad, the flags and what the exit
lines (`frames:` and the rest) mean; `flythrough --keys` prints the menu's whole tree. Walking,
the coarse grid and collapse run on the bounded worlds (`--level`, `--source showcase`) only.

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

The fly-through's frame profiler (ADR-0077, ADR-0099) has two builds; without either the
engine's scopes compile to nothing. [`docs/profiling.md`](profiling.md) is the guide: Tracy's
setup, what its tracks are, and how to find a slow frame.

- **`--features profiler-tracy`: Tracy, the deep view.** The scopes, both GPU lanes, a
  `frame ms` plot and a message per settings change stream to Tracy's viewer on localhost.
- **`--features profiler`: puffin, for agents and the overlay.** `--profiler-dump DIR` writes
  the last 240 frames as a Chrome trace and a text tree, which `node scripts/profile-top.mjs
  DIR` ranks, and `run.json` gains `scopes_top`; the menu's `profiler page` shows the frame
  graph in the window. The flags are in [the fly-through's guide](flythrough.md).

### Editor

`apps/editor` (`svet-editor`) is one window around the fly-through's run (ADR-0115): egui
panels drawn with `egui-wgpu` on the engine's device, the run rendered offscreen at the scene
panel's size in the middle. It takes the fly-through's flags. It names no entry of its own:
the inspector panel on the right draws what the run's `tree` gives it (a switch as a checkbox,
a cycle as a button showing its words, a number as `-`, a slider within its range and `+`, an
action as a button, an unavailable entry greyed with its reason on hover): every group, one
open at a time, with a search box over all of them on the menu palette's rule. The scene panel
on the left lists the run's things (`scene`); a selected one opens its first group in the
inspector. Each click is a protocol line answered over
the run in process. The dock under the view has the files the run takes (a double click opens
one), the console (every line a panel sent and its reply; a typed line, `Tab` completing the
label from the tree), the notices and the readings pages; the glance row and an axis gizmo
sit over the view; the status bar has the last notice, the `N off profile` badge and the last
line sent. The main menu holds File
(the files to open), the fly-through's actions by group, View (the maximised view) and Help
(the keys); the toolbar the source, the profile, the view mode, the run's hold (play, pause, one
tick) and the wheel's moves as buttons. `F11` gives the view the whole window. `Tab` or a click in the view gives the view
the input (mouse look, the run's keys); `Esc` or `Tab` gives it back to the panels.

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
| `tree` | `entry\tGROUP\tLABEL\tKIND\tWORDS\tKEYS\tRANGE\tNEEDS` per menu entry (`KIND` is `flip`, `number` or `action`; `-` for an empty field), then `end` |
| `scene` | `node\tID\tPARENT\tKIND\tLABEL\tGROUPS` per thing of the run (the groups of `tree` it opens, comma-separated; `-` for none), then `end` |
| `files[\tDIR]` | `file\tKIND\tPATH` per file under `DIR` (the assets folder without one) the run takes, `KIND` `scene` (`--vox`), `model` (`--model`) or `materials` (`--materials`), then `file\tpath\tNAME` per camera path (`--path`), then `end` |
| `open\tPATH` | the run restarted with the file or camera path under its kind's flag: `ok\topen\tKIND\tPATH`; `err\t2` for a file the run takes no flag for |
| `pause` / `play` / `step` | the run's tick and time of day held, let go, or let through one tick and held: `ok\tpaused\tTICK` or `ok\tplaying\tTICK` (a bare `step`; `step\tLABEL` is a number's) |
| `get\tLABEL` | `value\tLABEL\tWORDS` |
| `flip\tLABEL` | the menu's `Enter` on a switch or a cycle: `ok\tLABEL\tWORDS` with the new words |
| `step\tLABEL\t+1` / `-1` | an arrow on a number: `ok\tLABEL\tWORDS\tRANGE`, then `held` when the step met the range's end |
| `set\tLABEL\tWORDS` | the entry flipped or stepped until it reads `WORDS` (its words, its value without the label, or its mode); else back where it was and `err\t3` naming the cycle's states or the range |
| `act\tLABEL` | the menu's `Enter` on an action: `ok\tLABEL` (and its words, for an action with a mode) |
| `watch\tglance` / `unwatch\tglance` | `ok\twatch\tglance`, then each frame `glance\tFRAME\tMAIN\tBAKE\tGPU\tFPS` in ms (`-` for a figure the frame did not have) |
| `watch\tnotices` / `unwatch\tnotices` | `ok\twatch\tnotices`, then `notice\tTEXT` each time the window's notice row changes |
| `rows\tPAGE` | the page's rows as the window draws them, `row\tPAGE\tN\tCOLOUR\tTEXT` from `N` 1 (`white`, `yellow`, `red`, `gray`), then `end`: `place`, `perf`, `light` and `memory` (the stats rows split, bytes in MB; `perf` is the profiler's two rows while its page shows), and `notice` (the notice row) |

An agent drives the same port with `nc`:

```sh
cargo run -p flythrough -- --headless --frames 600 --inspect 127.0.0.1:8586 &
printf 'flip\tlamp\n' | nc -q 1 127.0.0.1 8586       # ok\tlamp\tlamp on
printf 'watch\tglance\n' | nc -q 1 127.0.0.1 8586    # ok, then a glance line a frame
```

## Checks

CI runs the gate on every push on Linux and Windows ([`ci.yml`](../.github/workflows/ci.yml) is
the list; Windows runs the CPU tests and DX12 pipeline creation on WARP). Locally:

```sh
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
node scripts/check-surface.mjs                   # each consumer crate's root names against its pin
node scripts/check-surface.mjs --against <rev>   # the root names added and removed since <rev>
node scripts/check-spelling.mjs                  # identifiers, files, flags and values in American
```

`check-surface.mjs` also fails on a root name two consumer crates share; after a deliberate
change, `--write-pins` rewrites its table. `check-spelling.mjs` reads code, not prose
(comments, rustdoc and `docs/` keep their spelling); `--public` reads only the public names.

The soak tier (`#[ignore = "soak"]` and the `sole:` marks) is in no gate and not in CI's push
run. It runs weekly on the dev box under the perf lock, its log kept under the main checkout's
`live/soak/` and its reading in [`docs/nfr/07-startup-and-build.md`](nfr/07-startup-and-build.md#the-weekly-soak-on-the-dev-box);
[`docs/nfr.md`](nfr.md) section 7 gives the exact commands (owner, 2026-12-01: a hosted 4-vCPU
runner could not finish it). [`soak.yml`](../.github/workflows/soak.yml) has no schedule and
runs the same tier on CI only when dispatched by hand from the Actions tab.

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
wall-time events. The options, the check against the
committed files and how a row's tolerance is read are in
[the fly-through's guide](flythrough.md#shooting-the-readmes-images).

## How the project is run

Work is plan-driven. A design question becomes an ADR when there is a rejected alternative worth
remembering ([`docs/adrs/`](adrs/README.md)), then a phased plan in
[`docs/plans/`](plans/README.md), then code. Decisions are recorded once and cited by number; a
closed plan moves to `docs/plans/done/`. The [changelog](../CHANGELOG.md) entry and the version
bump are written at a release tag, from the plans closed since the last one. The
milestones are in the [roadmap](roadmap.md), the budgets every plan states its numbers against
in [`docs/nfr.md`](nfr.md), and parked ideas in the [backlog](backlog.md).

The engine is being built alongside a first consumer game, but **nothing under `crates/` names
that game or any gameplay concept**. A game-specific need arrives as a requirement and is met
with a general mechanism.
