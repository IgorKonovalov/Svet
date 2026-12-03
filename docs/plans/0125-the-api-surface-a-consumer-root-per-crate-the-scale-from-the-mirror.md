# 0125: The API surface after Plan 0071: a consumer's root per crate, one frame loop, the scale read from the mirror, the world's writers out of reach

> **Status:** draft
> **Created:** 2026-12-03, from `docs/reviews/2026-12-03-api-surface-review.md` (the owner's ask:
> the API surface reviewed after Plan 0071).
> **Milestone:** cross-cutting (the first consumer's hand-off; `docs/roadmap.md`, "The first
> consumer's needs, mapped"). No budget figure moves.
> **Related ADRs:**
> [ADR-0057](../adrs/0057-the-render-api-is-three-objects-and-a-settings-struct-with-a-compiled-example-as-the-contract.md)
> (the render API's shape, which this plan keeps), and ADR-0002 (per-chunk locked access, which
> R3 and R4 of the review question). No new ADR in this draft. Owner questions Q5 and Q6 of the
> review may each add one: the held device by amendment to this plan, the world's write
> capability as its own.
> **Answers assumed** (the review's recommended options; the owner confirms them at "go"):
> - Q1 (a): no aliases until a consumer pins a release.
> - Q2 (a): Phase 1 removes 0.92's deprecated names.
> - Q3 (a): British identifiers.
> - Q4 (a): the mirror carries the scale.
> - Q7 (a): this plan runs before the runtime-layer plan.
> **Runs alone** once no lane edits `crates/` (like Plans 0071 and 0087), because Phases 2, 5
> and 6 move names across every crate.

## TL;DR

The headless crates' surfaces are close to right; `svet-render`'s root, the frame loop, the
world's writers and the voxel scale are not. This plan:

- **Moves each crate's root to the names a game uses** and puts the rest in public modules by
  job. `svet-render` goes from 262 root names to at most 60.
- **Hides the frame loop's uniform block** behind an opaque `FrameInput` and names two loops.
- **Has the renderer read the voxel scale from the mirror.** The `Sky` and `Fsr2Settings` fields
  and the colour constant go.
- **Puts the world's chunk-store writers behind a `test-support` feature.**
- **Fixes the names:** settings suffixes, British spelling, and no root name shared by two
  consumer crates.
- **Removes Plan 0071's 102 deprecated items.**
- **Lists every break in the CHANGELOG** with its old and new path, from a new surface script's
  diff.

No mechanism changes, and every pinned hash and golden stays bit-identical. The first thing
anyone sees is `node scripts/check-surface.mjs --list svet-render`: about fifty names where 262
were.

## Context & problem

`docs/reviews/2026-12-03-api-surface-review.md` holds the findings with file and line. This plan
takes these:

- **R1:** `svet-render`'s flat root.
- **R2:** the hidden `Params` and the four ways to render.
- **R3 and R4, their interim halves:** `&World` writes, and the single dirty drain.
- **R5:** the scale.
- **m1 to m11:** names, modules, defaults, `#[non_exhaustive]`, string errors.
- **Nits:** n1, n2, n5, n6.

The first consumer (`project-context.md`) has written its requirements and no code, so a break
now costs a CHANGELOG line, not a migration. Its P0 list is reachable today. This plan changes
how easily you reach each item, not whether you can.

## Decision

Each crate's root re-exports the types and functions a game names. The rest go into public
modules named by job (`settings`, `bake`, `hud`, `layout`, `lod`, `persist`, `fixed`, `tuning`,
`rig`, `wire`). A crate's internals that nothing outside it calls go `pub(crate)`.

A new script, `scripts/check-surface.mjs`, does three things:

- pins each crate's root count;
- fails on a root name that two consumer crates share;
- prints the surface, or its diff against a revision, for the CHANGELOG.

**Rejected options:**

- **Prefixing names in place** (`BakeStore`, `BakeBudget`): it leaves 262 names at the root,
  each one longer.
- **A facade `Renderer` over the three objects:** ADR-0057 rejected it, and this plan keeps
  that.
- **Keeping deprecated aliases for every move:** `rustc` ignores `#[deprecated]` on a `use`, so
  the moved functions and constants could not carry one, and no consumer has code (Q1).

## Architecture diagram

```mermaid
flowchart LR
    subgraph game[the consumer]
        G[game code]
    end
    subgraph render[svet-render]
        RR[root: Frame, GpuWorld, Presenter, Camera, RenderSettings, LightSettings, device]
        RS[settings::*]
        RB[bake::*]
        RD[debug::*]
        RI[internals: WGSL, record flags, hidden]
    end
    subgraph world[svet-world]
        WR[root: World, EditOp, Op, Material, Fixed3, queries, Streamer]
        WF[fixed, layout, lod, persist, log, stream]
        WT[store writers: feature test-support]
    end
    G --> RR
    G -. field types .-> RS
    G -. tools .-> RD
    G --> WR
    G -. rarely .-> WF
    RR --> RB
    RR --> RI
    RB --> WF
```

## Implementation phases

Each phase ships as its own commit, and a phase that renames updates `apps/` in the same commit.
After each phase, the existing checks hold:

- every pinned hash, golden and cross-platform vector is unchanged;
- `scripts/check-guide-examples.mjs` exits 0;
- `crates/svet-script-wasm/tests/equality.rs` gives equal bytes.

So a done-when below names only what is new. GPU tests run per phase by binary
(`node scripts/test-changed.mjs --profile gpu --binaries <names>`); the whole gpu tier runs at
the tip.

### Phase 1: the surface script, and Plan 0071's deprecated names gone
- **Owner skill:** dev
- **What:** `scripts/check-surface.mjs` reads each consumer crate's `src/lib.rs`: its `pub use`
  re-exports, the `pub` items it defines and its `pub mod` names, with `cfg(feature)` and
  `doc(hidden)` items left out. It has three modes:
  - **Plain:** checks each crate's count against a pin table in the script, and fails on a root
    name that two of `svet-world`, `svet-render`, `svet-sim`, `svet-entity`, `svet-assets`,
    `svet-audio`, `svet-net` and `svet-app` share. The `wgpu`, `winit` and `glam` re-exports
    are exempt. Today's collisions (`Input`, `Axis`, `Residency`) go in an allow-list that
    Phases 2 and 6 empty.
  - **`--list <crate>`:** prints the surface.
  - **`--against <rev>`:** prints the names added and removed per crate since `<rev>`, read
    with `git show`.

  It runs in CI beside the other doc gates, with seeded fixtures under `scripts/fixtures/`. The
  102 `#[deprecated(since = "0.92.0")]` items go, together with the `old_names` tests. In
  `crates/svet-render/tests/surface.rs`, `ROOT_NAMES` and the deprecated-skip go: the script
  owns root counts, and the test keeps the method counts.
- **Files touched:** `scripts/check-surface.mjs` (new), `scripts/fixtures/surface/` (new),
  `.github/workflows/ci.yml`, `crates/svet-render/src/{lib.rs,frame/mod.rs,frame/readings.rs,frame/light_store.rs,gpu_world/readings.rs,gpu_world/mod.rs}`,
  `crates/svet-render/tests/surface.rs`, `crates/svet-{world,sim,audio}/src/lib.rs`,
  `CHANGELOG.md`.
- **Done when:**
  - `node scripts/check-surface.mjs` exits 0 at the pins, in under 1 s.
  - **The fixtures bite.** Against a fixture `lib.rs` with one name more, it exits 1 and names
    the crate and the name. Against a fixture where two crates export `Foo`, it exits 1 and
    names both crates.
  - `git grep -n 'deprecated(since = "0.92.0"'` under `crates/` finds nothing.
  - `cargo build --workspace --all-targets` is clean.
  - `node scripts/check-surface.mjs --against 03e6e53d` lists the twelve deprecated root type
    aliases among the 102 as removed (`svet-render` 7, `svet-world` 2, `svet-sim` 2,
    `svet-audio` 1).

### Phase 2: `svet-render`'s root is the consumer's
- **Owner skill:** dev
- **What:** the root keeps the set in Data shapes. Everything else moves:
  - **`settings`** takes `RenderSettings`'s field types (`Lighting`, `KeyFar`, `Penumbra`,
    `LookSettings`, and the rest). `RenderSettings` and `Profile` stay at the root as well.
  - **`bake`** takes the store, the live queue, the budget, the pre-roll, the dig trace, the
    audits and their constants.
  - **`hud`, `loading`, `exposure`, `entities` and `threads`** each get their own module.
  - **`internals`** takes every `*_WGSL` and the `LANDING_*` and `LANDED_*` flags.
  - **Dead names.** The review's R1 list goes `pub(crate)`, unless a test outside `src/` names
    it; then it goes to `internals`.
  - **The `DEFAULT_*` constants** a settings struct's `Default` already gives become associated
    constants or `pub(crate)`.
  - **Renames:** `Window` becomes `MirrorWindow`, and `bake`'s `Residency` becomes
    `ResidentFn`.
- **Files touched:** `crates/svet-render/src/lib.rs`, the module files whose items move (their
  `pub` becomes `pub(crate)` where they leave the API), `crates/svet-render/examples/*`,
  `crates/svet-render/tests/*`, `crates/svet-app/examples/minimal_window.rs`, `apps/*/src`,
  `apps/*/tests`, `apps/*/examples`, `scripts/check-surface.mjs` (pins), `CHANGELOG.md`.
- **Done when:**
  - `check-surface.mjs` pins `svet-render`'s root at 60 or fewer.
  - `Residency` leaves its allow-list.
  - `one_frame.rs` and `minimal_window.rs` import only root names, `sky::` and `settings::`.
  - `git grep -n '_WGSL\b'` in `apps/` and in `crates/` outside `svet-render/src` names only
    `internals::` paths.
  - `cargo clippy --workspace --all-targets -- -D warnings` is clean, with `unreachable_pub`
    still denied.
  - `gpu_one_frame`'s pinned hash is unchanged (about 8 s on lavapipe, as today).

### Phase 3: one frame loop, an opaque frame input, a stable readback, one answer for limits
- **Owner skill:** dev
- **What:**
  - **`FrameInput`.** `Params` becomes `FrameInput`, with its fields `pub(crate)` and no longer
    `doc(hidden)` as a type. `Frame::params` and `params_for` build it, and `encode` takes it.
  - **`render` and `submit`** move to a `test-support` trait (`FrameOnce`, beside
    `FrameSetters`).
  - **`render_once`'s doc** names it the simple loop, and `encode`'s doc names
    `encode` then `advance` the explicit one.
  - **`Frame::read_rgba8`** reads the target. `debug::read_rgba8` stays for any texture.
  - **`GpuWorldConfig::limits(&self, adapter)`** sizes the limits for the config's pool.
    `headless_device` uses `GpuWorldConfig::default()`. `minimal_window.rs` asks with the
    config it builds its mirror from, and `svet_app::App::device_request`'s doc names it.
- **Files touched:** `crates/svet-render/src/{frame/settings.rs,frame/encode.rs,frame/mod.rs,device.rs,gpu_world/mod.rs,lib.rs,test_support.rs}`,
  `crates/svet-render/examples/one_frame.rs`, `crates/svet-app/examples/minimal_window.rs`,
  `crates/svet-app/src/shell.rs`, `README.md` (the quoted span), `docs/consumer-guide.md`
  (the quoted example), `apps/*`, the render tests that call `render`/`submit` (they import the
  trait).
- **Done when:**
  - A `compile_fail` doctest on `FrameInput` shows that reading `frame.params(..).view_count`
    does not compile.
  - `one_frame.rs` ends with `frame.read_rgba8(..)` and names no `debug` item. Its hash is
    unchanged.
  - A CPU test in `crates/svet-render/tests/one_frame.rs`, under 1 s, holds two claims for a
    fixture adapter offer: `GpuWorldConfig::default().limits` equals what `headless_device`
    asks for, and a config of a 16 MiB pool asks for the pool's binding size, capped at the
    offer.
  - `gpu_minimal_window` passes.

### Phase 4: the scale read from the mirror
- **Owner skill:** dev
- **What:**
  - **The mirror records the scale.** `GpuWorld::sync` records `world.voxel_size()`, and
    `GpuWorld::voxel_size()` reads it.
  - **The frame reads it from the mirror it encodes:** FSR 2's view-to-metres factor, the sky's
    metres per voxel, and the colour drift's cell in voxels.
  - **What goes:** `Sky::metres_per_voxel`, `Fsr2Settings::metres_per_voxel`,
    `COLOUR_METRES_PER_VOXEL` and `LightSettings::headlamp()`.
  - **The examples and the fly-through.** They call `LightSettings::headlamp_for(&world)`. The
    fly-through's `METRES_PER_VOXEL` goes for `world.voxel_size()`.
  - **Audio.** `svet_audio::taps` goes `pub(crate)`. `Mixer::new` and `Mixer::panning` keep the
    argument, because the callback has no world, and their docs say to pass
    `world.voxel_size()`.
- **Files touched:** `crates/svet-render/src/{gpu_world/mod.rs,sky.rs,fsr2/settings.rs,colour.rs,light.rs,frame/encode.rs,frame/sky.rs,settings.rs}`,
  `crates/svet-render/tests/gpu_frame.rs`, `crates/svet-app/examples/minimal_window.rs`,
  `crates/svet-audio/src/{lib.rs,acoustics/reflections.rs}`, `apps/flythrough/src/*`,
  `docs/consumer-guide.md` ("The scale"), `CHANGELOG.md`.
- **Done when:**
  - In `gpu_frame` (a new test, under 3 s on lavapipe): a one-chunk world built
    `with_voxel_size(0.05)` and synced reads `0.05` from `GpuWorld::voxel_size()`. A frame
    encoded over it reads `0.05` as its FSR 2 metres factor and as its sky's metres per voxel,
    through a `debug` reading.
  - **At 0.1 m nothing moves:** every golden and `gpu_one_frame`'s hash are bit-identical,
    because the value read is the same.
  - **The constants are gone:** `git grep -n 'metres_per_voxel\|METRES_PER_VOXEL'` under
    `crates/svet-render/src` and `apps/` finds no field, constant or literal 0.1 scale, only
    reads of the mirror or the world.
  - "The scale" in the guide names one number and the mixer's argument, and nothing else.

### Phase 5: the deterministic crates' roots
- **Owner skill:** dev
- **What:**
  - **`svet-world`'s modules:**
    - `layout`: `Brick`, `Chunk`, `ChunkStore`, the slot functions;
    - `lod`: mips and clip levels;
    - `persist`: the spill and the file helpers;
    - `log`: the log file's constants and wire header;
    - `stream`: the streamer's detail types;
    - `fixed`, which is new.
  - **The root** keeps the set in Data shapes.
  - **One path per item.** `decorate`, `plant`, `scatter`, `regions` and `prefab` stop being
    re-exported at the root, apart from the guide's names (`Prefab`, `PrefabRegistry`, `Rot`).
  - **`fixed`** holds `Fixed3::voxels([i64; 3])`, `Fixed3::to_voxels_f32()` (documented as
    outside every deterministic path) and the one `isqrt`. `svet-sim` and `svet-entity` call
    it, and their copies go.
  - **`svet-sim`'s arc helpers** move to `svet_sim::arc`.
  - **Defaults.** `Default` comes on `ControllerSettings` (the walk example's body at 0.1 m),
    `SurfaceSettings`, `SupportSettings` (today's `DEFAULT_SUPPORT`, which goes) and
    `WalkableSettings`.
  - **Renames.** `GrowParams` becomes `GrowSettings`, and `WalkableMap::params` becomes
    `settings`. `svet-dst` takes `SplitMix64` from `svet_world::hash`.
- **Files touched:** `crates/svet-world/src/{lib.rs,fixed.rs,grow.rs,walkable.rs,support.rs}` and
  the modules whose items move, `crates/svet-sim/src/{lib.rs,body.rs,arc.rs,controller.rs,surface.rs}`,
  `crates/svet-entity/src/quat.rs`, `crates/svet-net/src/server.rs`, `crates/svet-dst/src/lib.rs`,
  the examples of `svet-world`, `svet-sim`, `svet-net` and `svet-app`, `apps/*`, `CHANGELOG.md`.
- **Done when:**
  - **The deterministic results are unchanged.** `svet-world`'s cross-platform vectors, the
    DST seeds and the replay hashes are bit-identical.
  - **One `isqrt`.** `git grep -n 'fn isqrt('` under `crates/` finds one definition.
  - **The examples use the helper.** `edit_and_query.rs`, `walk.rs` and `minimal_window.rs`
    write `Fixed3::voxels`, and no `* FIXED_ONE)` closure is left.
  - **The default is the example's body.** A CPU test (under 1 s) asserts that
    `ControllerSettings::default()` equals the walk example's literal, and `walk` keeps its
    final foot `[47, 10, 3]` voxels.
  - `check-surface.mjs` pins the new roots.

### Phase 6: the other crates' roots and the names
- **Owner skill:** dev
- **What:**
  - **`svet-audio`:**
    - `Input` becomes `Microphone`, and `Stream` becomes `VoiceStream`;
    - a `tuning` module takes the constants;
    - the probe internals (`reflection_keep`, `reflection_directions`, `room_directions`) go
      `pub(crate)`;
    - the docs of `occlusion`, `reflections` and `Acoustics::update` say why they take a table.
  - **`svet-assets`:** modules `vox`, `rig` and `voxtext`, the root keeping the entry points;
    `TextColor` becomes `TextColour`.
  - **`svet-net`:** a `wire` module takes `Message` and `MSG_*`; `svet_net::mem_pair()`
    replaces `MemChannel::pair`.
  - **`svet-render`:**
    - `HudColor` becomes `HudColour`;
    - `BakeKnobs` becomes `QueueSettings`;
    - `BakeSettings`' test fields move to a `BakeProbe` group behind `test-support`;
    - `GpuWorldConfig` is built from `BuildSettings` through one `From`, so the mirror's fields
      are defined once;
    - `Budget` and its siblings parse through `FromStr` with a typed error.
  - **`#[non_exhaustive]`** goes on every public error enum and on `svet_net::Event`.
  - **The test features** become `test-support` everywhere. The bench features keep their
    names.
  - **A spelling gate.** `check-surface.mjs` fails on a root or module name spelled `Color`,
    `Center`, `Normaliz` or `Meter` (as length), apart from an allow-list of external terms
    (`surface_color_space`).
- **Files touched:** `crates/svet-audio/src/*`, `crates/svet-assets/src/*`,
  `crates/svet-net/src/*`, `crates/svet-render/src/{hud.rs,settings.rs,bake/pipeline.rs,bake/budget.rs,bake/summary.rs,gpu_world/mod.rs}`,
  the `Cargo.toml` of each crate with a test feature, the tests and apps that name them,
  `scripts/check-surface.mjs`, `CHANGELOG.md`.
- **Done when:**
  - `check-surface.mjs`'s collision allow-list is empty and it exits 0.
  - **The spelling gate bites.** A fixture with `pub struct FooColor` exits 1 and names it.
  - **The other gates hold.** `node --test` on the script's fixtures passes. The `knock`,
    `voxtext` and `solo_server` examples run as before (the `knock` peaks and the
    `solo_server` op log unchanged). `cargo deny check` is clean.

### Phase 7: the world's writers out of reach (the interim of review R3 and R4)
- **Owner skill:** dev
- **What:**
  - **The store's writers.** `ChunkStore::{insert, remove, write_lock}`, `StoreWriteGuard` and
    `World::{insert_lod, remove_lod, insert_clip, remove_clip}` go `pub(crate)`. A new
    `svet-world` feature, `test-support`, re-exports them as public. The render and fly-through
    tests and examples that build worlds by hand enable it as a dev-dependency feature.
  - **The dirty set.** `mark_dirty` and `take_dirty` stay public for `GpuWorld::sync` but
    become `#[doc(hidden)]`. Their doc names the mirror as the set's one reader.
  - **The guide** gains "Who writes the world": the server through ops, the streamer through
    `poll`, nobody else. It adds one `GpuWorld` per `World`, and a shared client's world is
    the server's, to read.
- **Files touched:** `crates/svet-world/{Cargo.toml,src/store.rs,src/lib.rs}`,
  `crates/svet-render/Cargo.toml`, `apps/flythrough/Cargo.toml`, the tests and examples that
  call the writers, `docs/consumer-guide.md`, `CHANGELOG.md`.
- **Done when:**
  - A `compile_fail` doctest in `svet-world` shows that `world.store().insert(c, chunk)` does
    not compile without `test-support`.
  - `cargo build -p svet-world` with no features and
    `cargo build --workspace --all-targets` are both clean.
  - The streamer's tests pass unchanged.

### Phase 8: the guide, the CHANGELOG, and the plans on old names
- **Owner skill:** dev
- **What:**
  - **The guide.** `docs/consumer-guide.md`'s prose and table name the new paths. "The first
    consumer's needs, mapped" states that no compiled example renders entities, with a pointer
    to `docs/entities.md`.
  - **The CHANGELOG.** Its entry gets a table of every root name that moved or went, with its
    new path, generated by `check-surface.mjs --against 03e6e53d` and checked by hand for the
    renames. It also states the rule on breaks (Q1).
  - **The plans on old names.** The plan's readings log lists every open plan under
    `docs/plans/` that names a moved path (a grep over the table's old names). This is for the
    architect's amend pass; `dev` does not edit those plans.
- **Files touched:** `docs/consumer-guide.md`, `README.md`, `CHANGELOG.md`,
  `docs/plans/logs/0125.md`, `docs/development.md` (the new script among the gates).
- **Done when:**
  - `scripts/check-guide-examples.mjs`, `check-doc-links.mjs` and `check-surface.mjs` exit 0.
  - Every name `--against 03e6e53d` reports as removed appears in the CHANGELOG table.
  - The readings log's list of plans on old names exists, even if it is empty.

## Data shapes

The roots this plan aims at. They are illustrative: `dev` may keep a name the apps cannot do
without, and says so in the log.

```text
svet-render (<= 60): Frame, FrameInput, GpuWorld, GpuWorldConfig, GpuWorldError, MirrorWindow,
  MirrorBudget, SyncStats, Presenter, Camera, View, RenderSettings, Profile, LightSettings,
  Light, MAX_LIGHTS, LightStore, LightStoreMut, BakeSettings, BakeError, headless_device,
  DevicePreference, DeviceError, limits_for, LimitsError, PassTimer, FRAME_PASSES, ThreadPlan,
  EntityMirror, ModelHandle, DisplayPose, EntityLight, EntityUploadError, Mark, HudOverlay;
  modules settings, bake, hud, loading, exposure, entities, threads, sky, debug, internals
  (hidden), test_support (feature); wgpu, glam.

svet-world: World, WorldLimits, MaterialTable, Material, MaterialFlags, MaterialId, AIR,
  EditOp, Mode, Shape, EditResult, EditError, Fixed3, FIXED_ONE, centre_of_voxel, VoxelCoord,
  ChunkCoord, ChunkExtent, CHUNK_EDGE, BRICK_EDGE, WorldSource, FnSource, UniformSource,
  StampedSource, Hit, Face, Run, CoarseGrid, CoarseCell, CellCoord, CellChange, WalkableMap,
  WalkableSettings, find_unsupported, SupportSettings, Region, Anchors, DropResult,
  RemoveResult, PileResult, Op, OpResult, OpLog, InputLog, LogFile, Prefab, PrefabRegistry,
  Rot, Streamer, StreamConfig, StreamEvents, StreamError; modules fixed, hash, wire, layout,
  lod, persist, log, stream, decorate, plant, scatter, regions, prefab, grow.
```

```rust
// illustrative
pub struct FrameInput { pub(crate) uniform: Params /* the Pod block, crate-private */ }
impl Fixed3 { pub const fn voxels(v: [i64; 3]) -> Self; pub fn to_voxels_f32(self) -> [f32; 3]; }
impl GpuWorldConfig { pub fn limits(&self, adapter: &wgpu::Adapter) -> Result<wgpu::Limits, LimitsError>; }
impl GpuWorld { pub fn voxel_size(&self) -> f32; }
```

## Budgets

- **No `docs/nfr.md` figure moves.** No mechanism, layout or default changes.
- **The close checks four things:**
  - every pinned hash and golden is bit-identical on the merged tree, at the gate tier and in
    `gpu_one_frame`;
  - the gate tier's wall time is within `docs/nfr.md` section 7's budget;
  - `check-surface.mjs`'s pins have only gone down from Phase 2 on;
  - the new tests run in their stated times on lavapipe.
- **Compile time** is not a budget here. A reading of `cargo build --workspace` before and after
  goes to the readings log, as a reading only.

## Risks & open questions

- **Churn against other lanes.** Phases 2, 5 and 6 touch imports in most files of `apps/`. The
  plan runs alone, like Plans 0071 and 0087. An approved plan drafted on old paths is amended
  once, from Phase 8's list.
- **Moving the `DEFAULT_*` constants** can hide a default the testbed's flags print. The
  fly-through's `--help` text and its flag defaults are read through the settings' `Default`
  after Phase 2, and `docs/flythrough.md` is checked against `--help`.
- **A dead name that a soak test uses.** The grep counts every `.rs` under `crates/` and `apps/`,
  the soak tests included, so a name a soak test uses goes to `internals`, not `pub(crate)`.
- **The scale through the mirror (Phase 4).** The colour drift's cell is today fixed at
  `apply_settings`. Reading it at encode adds one comparison a frame and no upload unless it
  changes. If the value lives in a uniform written once, `dev` writes it when the mirror's scale
  changes, and logs where.
- **Determinism.** Phase 5 moves fixed-point code (`isqrt`, the arc helpers) between crates. The
  cross-platform vectors on both CI arms are the check. A moved function must keep its body
  byte for byte.
- **Open (review Q5):** the held device. If the owner picks it, an amendment adds a Phase 9 and
  an ADR before "go".
- **Open (review Q6):** the world's write capability (the review's R3 and R4). It is an ADR
  after this plan, not a phase here.

## What this plan does NOT do

- **The held device and queue (review R6, Q5).** It comes only by amendment.
- **A write capability or a per-reader change cursor for `World` (review R3 and R4's later
  halves).** An ADR, if Q6 picks it.
- **Move the testbed's runtime policy into the engine.** That is the backlog's "An engine runtime
  layer out of the testbed", which runs after this plan (Q7).
- **Change any mechanism, default, shader or WIT.** `EditError`'s name and `Host`'s query
  shapes stay (review n3 and n4, documented only).
- **A compiled entity example.** The guide states the gap, and a backlog entry carries it if the
  owner wants one.
- **Publish to crates.io** or host the docs.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, `docs/plans/logs/0125.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the surface script, 0.92's names gone | dev | not started | |
| 2: `svet-render`'s root is the consumer's | dev | not started | |
| 3: one frame loop, `FrameInput`, readback, limits | dev | not started | |
| 4: the scale read from the mirror | dev | not started | |
| 5: the deterministic crates' roots | dev | not started | |
| 6: the other crates' roots and the names | dev | not started | |
| 7: the world's writers out of reach | dev | not started | |
| 8: the guide, the CHANGELOG, the plans on old names | dev | not started | |

### Notes

_(Deviations from the plan, with the commit, stated without justification. Done-whens not
satisfiable as stated, and what was done instead. Followups noticed and not acted on. One line
each. Empty is fine.)_

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature / fix-only / docs-chore-only
- **Public API changed:** types, traits, functions, shader interfaces, config (list them, or none)
- **Budget readings:** each `nfr.md` figure touched, with its measured value, machine and commit
- **Gate at the tip:** the commands run (build, nextest, doctests, clippy, fmt, deny), exit codes, test counts
- **Outstanding `human` phases:** which, or none

## Followups

- The ADR on the world's write capability and change feed, if review Q6 picks (a).
- The architect's amend pass over the plans Phase 8 lists.
