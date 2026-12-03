# 0125: The API surface after Plan 0071: a consumer's root per crate, one frame loop, the scale read from the mirror, the world's writers out of reach

> **Status:** done, closed 2026-12-03, v0.93.0. Close review: clean; every phase landed as amended, the gate tier 1819 of 1819 on the merged tree, ADR-0105 accepted with an Outcome, minor findings to the backlog ("Plan 0125's leftovers"). (Approved by the owner, 2026-12-03); **amended 2026-12-03 (owner): the answers to the
> review's Q1 to Q7 are in "Amended 2026-12-03 (owner)" at the end of this file; the phases
> below are already rewritten to them (American spelling in Phases 7 and 8, the held device in
> Phase 11).**
> **Created:** 2026-12-03, from `docs/reviews/2026-12-03-api-surface-review.md` (the owner's ask:
> the API surface reviewed after Plan 0071).
> **Milestone:** cross-cutting (the first consumer's hand-off; `docs/roadmap.md`, "The first
> consumer's needs, mapped"). No budget figure moves.
> **Related ADRs:**
> [ADR-0057](../../adrs/0057-the-render-api-is-three-objects-and-a-settings-struct-with-a-compiled-example-as-the-contract.md)
> (the render API's shape, which this plan keeps),
> [ADR-0105](../../adrs/0105-the-render-objects-hold-the-device-and-queue-they-were-built-with.md)
> (proposed; the render objects hold their device and queue, refining ADR-0057; Phase 11), and
> ADR-0002 (per-chunk locked access, which R3 and R4 of the review question; the ADR on the
> world's write capability is owed after this plan, Q6).
> **Owner answers (2026-12-03):** Q1 (a), Q2 (a), **Q3 (b) American**, Q4 (a), Q5 (a), Q6 (a),
> Q7 (a). The section at the end records each.
> **Runs alone** once no lane edits `crates/` (like Plans 0071 and 0087), because Phases 2 and
> 5 to 8 move or rename names across every crate. The lamp chore (branch `chore-lamp-readme`:
> the headlamp at 3500 K by default and the README's images re-shot) merges into main first, so
> this plan starts from a tree with no lane open.

## TL;DR

The headless crates' surfaces are close to right; `svet-render`'s root, the frame loop, the
world's writers, the voxel scale, the spelling and the passed device are not. This plan:

- **Moves each crate's root to the names a game uses** and puts the rest in public modules by
  job. `svet-render` goes from 262 root names to at most 60.
- **Hides the frame loop's uniform block** behind an opaque `FrameInput` and names two loops.
- **Has the renderer read the voxel scale from the mirror.** The `Sky` and `Fsr2Settings` fields
  and the colour constant go.
- **Puts the world's chunk-store writers behind a `test-support` feature.**
- **Fixes the names:** settings suffixes, and no root name shared by two consumer crates.
- **Spells every identifier American** (owner, Q3): `color`, `center`, `normalize`, `gray`,
  `neighbor`, `meters`. About 40 public names in Phase 7, then every private identifier, WGSL
  name, file name, flag and flag value in Phase 8, with a gate. Prose keeps its spelling.
- **Removes Plan 0071's 102 deprecated items.**
- **Lists every break in the CHANGELOG** with its old and new path, from a new surface script's
  diff.
- **Has the render objects hold their device and queue** (ADR-0105, last phase), so the
  signatures break once.

No mechanism changes, and every pinned hash and golden stays bit-identical (a renamed golden
file keeps its bytes). The first thing
anyone sees is `node scripts/check-surface.mjs --list svet-render`: about fifty names where 262
were.

## Context & problem

`docs/reviews/2026-12-03-api-surface-review.md` holds the findings with file and line. This plan
takes these:

- **R1:** `svet-render`'s flat root.
- **R2:** the hidden `Params` and the four ways to render.
- **R3 and R4, their interim halves:** `&World` writes, and the single dirty drain.
- **R5:** the scale.
- **R6:** the passed device and queue (Q5 (a), ADR-0105).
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
- **British identifiers** (the review's recommended Q3): the owner picked American, because a
  consumer is likelier to come from the USA than from Britain, and because the Rust ecosystem
  the engine sits in (`std`, `wgpu`, `winit`, `glam`) spells `Color` and `normalize`.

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
  102 `#[deprecated(since = "0.92.0")]` items go, together with the `old_names` tests. Among
  them is `HudColour`, the British alias of `HudColor`; the American name stays (Q3). In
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
  - **`svet-assets`:** modules `vox`, `rig` and `voxtext`, the root keeping the entry points.
    `TextColor` keeps its name (American, Q3).
  - **`svet-net`:** a `wire` module takes `Message` and `MSG_*`; `svet_net::mem_pair()`
    replaces `MemChannel::pair`.
  - **`svet-render`:**
    - `HudColor` keeps its name (American, Q3);
    - `BakeKnobs` becomes `QueueSettings`;
    - `BakeSettings`' test fields move to a `BakeProbe` group behind `test-support`;
    - `GpuWorldConfig` is built from `BuildSettings` through one `From`, so the mirror's fields
      are defined once;
    - `Budget` and its siblings parse through `FromStr` with a typed error.
  - **`#[non_exhaustive]`** goes on every public error enum and on `svet_net::Event`.
  - **The test features** become `test-support` everywhere. The bench features keep their
    names.
- **Files touched:** `crates/svet-audio/src/*`, `crates/svet-assets/src/*`,
  `crates/svet-net/src/*`, `crates/svet-render/src/{hud.rs,settings.rs,bake/pipeline.rs,bake/budget.rs,bake/summary.rs,gpu_world/mod.rs}`,
  the `Cargo.toml` of each crate with a test feature, the tests and apps that name them,
  `scripts/check-surface.mjs`, `CHANGELOG.md`.
- **Done when:**
  - `check-surface.mjs`'s collision allow-list is empty and it exits 0.
  - **The other gates hold.** `node --test` on the script's fixtures passes. The `knock`,
    `voxtext` and `solo_server` examples run as before (the `knock` peaks and the
    `solo_server` op log unchanged). `cargo deny check` is clean.

### Phase 7: American spelling, the public identifiers (owner, Q3)
- **Owner skill:** dev
- **What:** every public identifier of a consumer crate spelled British becomes American: items,
  fields, enum variants, associated constants and modules, wherever Phases 2 to 6 left them.
  The survey on `ff2aafff` (a grep, not a compiler count; `dev` confirms it in the log) finds
  about 40 such names:
  - **`svet-world`:** `centre_of_voxel`, `Neighbourhood`, `rasterise`, `rasterise_dense`,
    `rasterise_tips`, `materialise`, the `centre` fields.
  - **`svet-sim`:** `normalise`, a `centre` field. **`svet-entity`:** `normalised`.
  - **`svet-net`:** `METRE`, `seeded_centres`. **`svet-assets`:** `honour_hidden`.
  - **`svet-audio`:** the four `*_METRES` tuning constants.
  - **`svet-render`:** `MaterialColour`, `ColourLayers`, `ColourTable`, `set_material_colours`,
    `kelvin_colour`, `colour_in`, `colour` (the function and `RenderSettings::colour`, whose
    settings paths `colour.*` follow), `colour_cell`, `colour_probe_source`, `COLOUR_WORDS`,
    `MARK_COLOURS`, `mark_colours`, `cube_centre`, `camera_at_centre`, `Metering::CentreWeighted`,
    `HudColor::Grey`, the bake summary's `Neighbour`, and `internals::COLOUR_WGSL`.

  The words map one way: `colour` to `color`, `centre` to `center`, `metre` to `meter`, `grey`
  to `gray`, `neighbour` to `neighbor`, `behaviour` to `behavior`, `honour` to `honor`, `-ise`
  and `-isation` to `-ize` and `-ization` (`normalize`, `rasterize`, `materialize`,
  `initialize`, `summarize`), `centred` to `centered`, `storey` to `story`. External crates'
  terms are kept as they are. A new script, `scripts/check-spelling.mjs`, holds the word list
  and an allow-list file, `scripts/spelling-allow.txt`, one row per kept term with its reason.
  This phase runs it with `--public`: the `pub` items, `pub` fields and the variants of `pub`
  enums under `crates/*/src`. The references in `crates/`, `apps/`, tests and examples change in
  the same commit (about 950 sites in about 190 files by the same grep).
- **Files touched:** `scripts/check-spelling.mjs` (new), `scripts/spelling-allow.txt` (new),
  `scripts/fixtures/spelling/` (new), `crates/*/src`, `crates/*/tests`, `crates/*/examples`,
  `apps/*`, `scripts/check-surface.mjs` (names in its pins), `CHANGELOG.md`.
- **Done when:**
  - `node scripts/check-spelling.mjs --public` exits 0, in under 2 s.
  - **The fixtures bite.** A fixture with `pub struct FooColour`, one with a `pub centre:` field
    and one with a `Grey` variant of a `pub enum` each exit 1 and name the file and line. A
    fixture whose British term is in the allow-list exits 0.
  - `check-surface.mjs --list` for every consumer crate prints no name the word list matches.
  - Every pinned hash, golden and cross-platform vector is unchanged (no name is hashed).

### Phase 8: American spelling, everything a machine matches
- **Owner skill:** dev
- **What:** the rest of the identifiers follow, with the rule in "Amended 2026-12-03 (owner)":
  - **Private identifiers** in `.rs` under `crates/` and `apps/`: locals, private and
    `pub(crate)` items, fields, test names.
  - **WGSL identifiers** under `crates/svet-render/src/shaders/` (`FLAG_COLOUR_*`,
    `MISSING_NEIGHBOUR` and the rest).
  - **File names:** `colour.rs` (three), `colour.wgsl`, `gpu_colour.rs`, `gpu_colour_golden.rs`
    and the two `colour_*_hall.png` goldens, renamed with `git mv`, their bytes unchanged.
  - **What a person types or a program matches:** the nine `--colour-*` flags, the `centre`
    value of the metering flag, the `colour` toggle, the `colour.*` settings paths the
    fly-through prints and parses, and every key the testbed writes into `run.json` or
    `system.json` that a renamed field names. `docs/flythrough.md` follows `--help` in the same
    commit.
  - **The gate goes wide.** `check-spelling.mjs` with no flag scans every identifier token in
    `.rs` and `.wgsl` under `crates/` and `apps/`, outside comments, plus string literals that
    are a whole flag (`--x-y`), a dotted settings path or a single snake_case word. Prose
    strings ("colour red" in a HUD row, an error sentence) and comments are not scanned. CI
    runs it beside the other doc gates.

  The same grep finds about 200 distinct British tokens and about 2,400 occurrences in `.rs` and
  `.wgsl`, in about 430 files, the public ones of Phase 7 included. Most are a handful of words
  (`centre`, `colour`, `colours`, `neighbour`, `grey`, `metres`), so the rename is mechanical,
  one word at a time, each followed by `cargo build --workspace --all-targets`.
- **Files touched:** `crates/**/*.rs`, `crates/svet-render/src/shaders/*.wgsl`, `apps/**`,
  `docs/flythrough.md`, `scripts/check-spelling.mjs`, `scripts/spelling-allow.txt`,
  `.github/workflows/ci.yml`, `CHANGELOG.md` (the flags and values).
- **Done when:**
  - `node scripts/check-spelling.mjs` exits 0 on the tree, in under 5 s, and its fixtures bite:
    a private `let colour_sum`, a WGSL `const GREY_LEVEL` and a literal `"--colour-x"` each
    exit 1 with file and line; a comment and a sentence string holding `colour` exit 0.
  - **Nothing moves on screen.** Every golden (the renamed ones compared under their new names)
    and `gpu_one_frame`'s hash are bit-identical; the cross-platform vectors, DST seeds and
    replay hashes too.
  - `flythrough --help` names no flag or value the word list matches, and
    `docs/flythrough.md` matches it.
  - `git ls-files crates apps | grep -i -E 'colour|centre'` finds nothing.

### Phase 9: the world's writers out of reach (the interim of review R3 and R4)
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

### Phase 10: the guide, the CHANGELOG, and the plans on old names
- **Owner skill:** dev
- **What:**
  - **The guide.** `docs/consumer-guide.md`'s prose and table name the new paths. "The first
    consumer's needs, mapped" states that no compiled example renders entities, with a pointer
    to `docs/entities.md`.
  - **The CHANGELOG.** Its entry gets a table of every root name that moved or went, with its
    new path, generated by `check-surface.mjs --against 03e6e53d` and checked by hand for the
    renames, Phase 7's spellings among them, and a second table of the renamed flags and
    values. It also states the rule on breaks (Q1) and the spelling rule (Q3).
  - **Names quoted in the docs.** A backticked identifier or flag in `docs/` (outside accepted
    ADRs, closed plans and reviews, which keep the names of their day), `README.md` and the
    crates' `README`s follows the code. The prose around it keeps its spelling.
  - **The plans on old names.** The plan's readings log lists every open plan under
    `docs/plans/` that names a moved path (a grep over the table's old names). This is for the
    architect's amend pass; `dev` does not edit those plans.
- **Files touched:** `docs/consumer-guide.md`, `README.md`, `CHANGELOG.md`,
  `docs/plans/logs/0125.md`, `docs/development.md` (the two new scripts among the gates),
  `docs/entities.md`, `docs/profiling.md` and the other living docs that quote a renamed name.
- **Done when:**
  - `scripts/check-guide-examples.mjs`, `check-doc-links.mjs` and `check-surface.mjs` exit 0.
  - Every name `--against 03e6e53d` reports as removed appears in the CHANGELOG table.
  - The readings log's list of plans on old names exists, even if it is empty.
  - A grep for each old name of the CHANGELOG's tables, inside backticks, over
    `docs/consumer-guide.md`, `docs/flythrough.md`, `docs/entities.md` and `README.md` finds
    nothing.

### Phase 11: the render objects hold their device and queue (ADR-0105)
- **Owner skill:** dev
- **What:** last, so the signatures break once (Q5).
  - `GpuWorld::new(device, queue, extent)`, `Frame::new(device, queue, width, height)` and
    `Presenter::new(device, format)` keep clones. `HudOverlay`, the loading screen,
    `EntityMirror` and the light store's handles follow the same rule.
  - Every method of those types drops its `device` and `queue` parameters (about 111 `device`
    parameters through `frame/`, `gpu_world/` and `bake/` by grep). `encode` keeps its
    `&mut wgpu::CommandEncoder`. `GpuWorld`'s `Option<wgpu::Queue>` goes.
  - Free functions that hold nothing (`headless_device`, `debug::read_rgba8`, `limits_for`)
    keep their arguments.
  - The example, the window example, the README's quoted span, the guide's example and
    `svet_app`'s shell follow, and the CHANGELOG gets a table of the changed signatures. The
    readings log's list of plans on old names gains any plan that quotes a changed signature.
- **Files touched:** `crates/svet-render/src/**`, `crates/svet-render/{tests,examples}/*`,
  `crates/svet-app/{src/shell.rs,examples/minimal_window.rs}`, `apps/*`, `README.md`,
  `docs/consumer-guide.md`, `CHANGELOG.md`, `docs/plans/logs/0125.md`.
- **Done when:**
  - **No method takes the pair.** A test in `crates/svet-render/tests/surface.rs` (beside its
    method counts, under 1 s) reads the `pub fn` signatures of the types above from source and
    finds no `wgpu::Device` or `wgpu::Queue` parameter; seeded with one such method, it fails
    and names it.
  - `one_frame.rs` names `device` and `queue` only where it builds the three objects; its hash
    is unchanged, and `gpu_minimal_window` passes.
  - `scripts/check-guide-examples.mjs` exits 0, and the whole gpu tier runs at this tip.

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
  EditOp, Mode, Shape, EditResult, EditError, Fixed3, FIXED_ONE, center_of_voxel, VoxelCoord,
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
- **The close checks five things:**
  - every pinned hash and golden is bit-identical on the merged tree, at the gate tier and in
    `gpu_one_frame`;
  - the gate tier's wall time is within `docs/nfr.md` section 7's budget;
  - `check-surface.mjs`'s pins have only gone down from Phase 2 on;
  - the new tests run in their stated times on lavapipe;
  - `check-spelling.mjs` exits 0 on the merged tree.
- **Compile time** is not a budget here. A reading of `cargo build --workspace` before and after
  goes to the readings log, as a reading only.

## Risks & open questions

- **Churn against other lanes.** Phases 2 and 5 to 8 touch most files of `apps/`, and Phase 8
  about 430 files in all. The plan runs alone, like Plans 0071 and 0087. An approved plan
  drafted on old paths is amended once, from Phase 10's list.
- **A rename that reaches data (Phase 8).** A renamed report key breaks a reader of an old
  `run.json`; `dev` greps the tester and the scripts for readers of each key and renames them
  in the same commit. A WGSL rename changes the shader text, so the pipeline cache (Plan 0103)
  misses once; no test should pin shader text, and one that does is re-pinned and logged.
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
- **The held device (Phase 11)** touches every render call site, the examples and the guide
  again after Phase 10. Phase 11 updates its own CHANGELOG table and the guide's example; the
  guide-examples gate is the check.
- **Owed after this plan (Q6):** the world's write capability (the review's R3 and R4) is an ADR
  after this plan and before the runtime-layer plan, not a phase here.

## What this plan does NOT do

- **A write capability or a per-reader change cursor for `World` (review R3 and R4's later
  halves).** An ADR owed after this plan (Q6 (a)).
- **Respell prose.** Comments, rustdoc prose, HUD and log sentences and `docs/` keep their
  spelling (the rule in "Amended 2026-12-03 (owner)").
- **Move the testbed's runtime policy into the engine.** That is the backlog's "An engine runtime
  layer out of the testbed", which runs after this plan (Q7).
- **Change any mechanism, default, shader's behaviour or WIT.** `EditError`'s name and `Host`'s query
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
| 1: the surface script, 0.92's names gone | dev | done | `4d5bda35` |
| 2: `svet-render`'s root is the consumer's | dev | done | `eeb4970b` |
| 3: one frame loop, `FrameInput`, readback, limits | dev | done | `3329a3c9` |
| 4: the scale read from the mirror | dev | done | `3dfd00a9` |
| 5: the deterministic crates' roots | dev | done | `9a8e4fa1` |
| 6: the other crates' roots and the names | dev | done, one bar unmet | `a36517f6` |
| 7: American spelling, the public identifiers | dev | done | `ad9856ee` |
| 8: American spelling, everything a machine matches | dev | done | `7f6943ff` |
| 9: the world's writers out of reach | dev | done | `822a10c5` |
| 10: the guide, the CHANGELOG, the plans on old names | dev | done | `43712c81` |
| 11: the render objects hold their device and queue | dev | done | `017713bb` |

Readings and gate counts: [logs/0125.md](../logs/0125.md).

### Notes

_(Deviations from the plan, with the commit, stated without justification. Done-whens not
satisfiable as stated, and what was done instead. Followups noticed and not acted on. One line
each. Empty is fine.)_

- Phase 1 (`4d5bda35`): the script's pin table holds each crate's names, not a count (the
  count is their number), so a finding names the name; `--write-pins` regenerates it. A fixture
  tree carries its own `surface-pins.json`.
- Phase 1 (`4d5bda35`): the reader leaves out every `#[cfg(...)]` item, not only
  `cfg(feature)` (the `cfg(doctest)` `ReadmeDoctests` among them).
- Phase 1 (`4d5bda35`): outside `Files touched`: rustdoc links to the removed methods in
  `svet-render/src/{exposure.rs,frame/lights.rs,frame/settings.rs,gpu_world/lights.rs}`, and a
  `surface/` section in `scripts/fixtures/README.md`.
- Phase 1: the gpu binaries `test-changed.mjs` picked beyond `gpu_one_frame` (52) were not run;
  `gpu_one_frame` and `gpu_minimal_window` were.
- Phase 1, noticed: stale `Frame::` reading comments in five test files and `common.wgsl`.
- Phase 2 (`eeb4970b`): the root keeps 50 names, not Data shapes' list: also `ImageHook`,
  `ImageHookStats` and `Packing` (the fly-through's packed stream setup), `Params` (until
  Phase 3) and `limits_within` (the tester's floor check; the apps' internals gate refused it
  in `internals`).
- Phase 2 (`eeb4970b`): `bake`, `settings`, `hud`, `loading`, `exposure`, `entities` and
  `threads` are the existing private modules made `pub`, so a root name defined in one of them
  has a second path there (`settings::RenderSettings`, `hud::HudOverlay`, `bake::BakeSettings`,
  `entities::EntityMirror`, `threads::ThreadPlan` and the like).
- Phase 2 (`eeb4970b`): the defaults a settings struct's `Default` gives became associated
  constants under their old names; `DEFAULT_APPLY_CAP` stayed a `bake::` constant, and
  `ImageHook::DEFAULT_IMAGE_CAP_BYTES` and `Budget::DEFAULT_BAKE_SLICE_MS` are associated
  constants of non-settings types.
- Phase 2 (`eeb4970b`): `MarchTimer`, `Fsr2Stage`, `BinStats`, `ProbeVolume` and
  `BELT_CHUNK_BYTES` went to `debug`; `Fsr2`, `Bloom`, `SyncClock`, `SyncPoint`,
  `ShardLayout` and the `COLUMN_*` constants to `internals`; `BakeProgress`, `FaceOutcome`,
  `LoadStage`, `LoadingLayout` and `SettingsChange` (R1's dead list) stay public in their
  modules, a public signature returning each.
- Phase 2 (`eeb4970b`): outside `Files touched`: `apps/tester/src/system.rs`, the new
  `settings/fields.rs` (the 1200-line cap). Phase 1's stale comments fixed but `common.wgsl`'s.
- Phase 3 (`3329a3c9`): `limits_for` and `limits_within` leave the root (Data shapes kept
  `limits_for`); `GpuWorldConfig::limits_within(&self, offered)` is added beside `limits`
  for the tester's offer check, `internals::headless_limits` for the CPU test, and
  `debug::input_views` for the tests that read a frame's jitter. `GpuWorldConfig` gained
  `Default` (a one-chunk following window); `BuildSettings::default` reads it.
- Phase 3 (`3329a3c9`): the CPU test's 16 MiB claim reads 256 MiB under a 1 GiB offer (the
  light store's pool is the binding floor) and 128 MiB under a 128 MiB offer.
- Phase 3 (`3329a3c9`): `minimal_window.rs` builds its mirror with `GpuWorld::with_config`
  of a fixed-window `GpuWorldConfig` (default budget) and asks for that config's limits, where
  it asked for a 16 MiB pool's.
- Phase 3 (`3329a3c9`): `FrameInput` lives in `frame/encode.rs` and the config's limit
  methods in `device.rs` (the 1200-line cap on `frame/settings.rs` and `gpu_world/mod.rs`).
- Phase 3: outside `Files touched`: `CHANGELOG.md`, `svet-render`'s `src/{colour.rs,frame/baked.rs,settings.rs}`,
  `tests/surface.rs` (`FRAME_PUB_FNS` 59 to 58), `examples/pipeline_times.rs`, `check-surface.mjs`, the tester.
- Phase 3: the quick-profile timeout override for the two fly-through structure tests (asked
  by the orchestrator) was not made: the agent's permission check refused the edit.
- Phase 4 (`3dfd00a9`), unmet as stated: the new `gpu_frame` test reads 5.8 s alone on
  lavapipe, not under 3 s; its binary's frame tests read 5.2 to 5.7 s alone.
- Phase 4: added `World::DEFAULT_VOXEL_SIZE` (svet-world); the mirror's scale before a sync,
  `LightSettings::default` (kept, the lamp at that size) and the fly-through's mixer and
  `--room` read it. 45 test and example files call `LightSettings::default()` for `headlamp()`.
- Phase 4: the drift's octave cell is `Params.grain[3]` (WGSL `drift_octave_cell`, the pad
  word), not the prelude's `DRIFT_OCTAVE_CELL`; `SkyUniform.metres_per_voxel` is `voxel_size`;
  added `debug::encoded_voxel_size` and `COPY_SRC` on the FSR 2 and sky uniforms.
- Phase 4: `svet_audio::taps` is root-exported under `test-hooks` (a test calls it), not
  `pub(crate)`. Loosened bar: `readme_example`'s `MAX_FENCE_LINES` 30 to 31 (the stored lamp).
- Phase 4: outside `Files touched`: see the readings log's list.
- Phase 5 (`9a8e4fa1`): the root keeps 71 names: Data shapes' set (`centre_of_voxel` as
  spelled) plus `Field`, `QueryStats`, `WorldStats`, `WalkableStats`,
  `find_unsupported_with_stats`; `layout` and `lod` are facade modules in `lib.rs`.
- Phase 5: `SupportSettings::DEFAULT` (a const, for `YIELD_BELOW`) beside `Default`;
  `Fixed3::to_voxels_f32` is in `material.rs` (the float-exempt file).
- Phase 6 (`a36517f6`), unmet as stated: `check-surface.mjs`'s allow-list holds `wire`;
  `svet_net::wire` (the phase's module) and `svet_world::wire` share the root name.
- Phase 6: `reflection_keep`, `reflection_directions` and `room_directions` are re-exported
  under `test-support` (the tests call them), as `taps` is; `RATE` and `BLOCK` stay at the
  root, the other 27 constants are in `tuning`; `MAX_SCALE` and `DEFAULT_PALETTE` are in `vox`.
- Phase 6: `svet-world`'s `stream-oracle` keeps its name (a test feature that switches a
  check on); the bench features too. `ParseSettingError` is `bake::`'s; `Drain`'s `FromStr`
  reads no `off` (the fly-through maps it). The four flags' errors now name the flag.
- Phase 6: `BuildSettings::mirror_config` is gone for the `From`; `BuildSettings::default`
  still reads `GpuWorldConfig::default`, and a CPU test pins the round trip.
- Phases 5 and 6: outside `Files touched`: the readings log's lists.
- Phase 7 (`ad9856ee`): 39 public names renamed (the readings log's table), with private
  items of the same name (svet-entity's `fn normalise`, `Frame`'s `set_colour` and
  `mark_colours`); the settings paths `colour.*`, `mark_colours` and the setter names in
  `RenderSettings::SETTERS` and `NOT_SETTINGS` follow their fields.
- Phase 7: the scan reads a bare `pub` as public in every crate (only `svet-render` denies
  `unreachable_pub`), so `PROBE_MOVE_METRES` (unexported) was renamed too. CI does not run
  `check-spelling.mjs` (`ci.yml` is Phase 8's).
- Phase 8 (`7f6943ff`): the toggle `voxel colour` is `voxel color` too, beside the named
  `colour` toggle; HUD and banner sentences that echo either (`colour warm`, `colour: off`)
  keep their spelling, as prose.
- Phase 8: the missing-light test's refused value `neighbor` (the American value was not yet
  taken) became `nearest`; no test refuses the old `neighbour` (a whole-word literal the gate
  would name).
- Phases 7 and 8: outside `Files touched`: `docs/consumer-guide.md`, `docs/flythrough.md` (one
  `kelvin_color`), `scripts/fixtures/README.md`, `scripts/fixtures/spelling/wide-*`.
- Phase 8, noticed: docs outside `docs/flythrough.md` and the CHANGELOG's released entries
  still name `--colour-*`, `gpu_colour*` and the old golden names (`docs/nfr/02-frame-budget.md`,
  closed plans and logs); Phase 10's list.
- Phase 9 (`822a10c5`): the `compile_fail` doctest is that only without `test-support`
  (`cargo test --doc -p svet-world`); a workspace doctest run (CI's) unifies the feature on
  and compiles it plainly. So `svet-world`'s own tests leave the feature off and its four
  writer-calling integration tests moved to `src/store/tests.rs`, bodies unchanged. Outside
  `Files touched`: `tests/{census,clip,stream}.rs`, `scripts/test-clocks-allow.txt`.
- Phase 10 (`43712c81`): the CHANGELOG's Unreleased is one Plan 0125 entry: the per-phase
  move lists became its three tables (Phase 2's `limits_within` row reads
  `GpuWorldConfig::limits_within`). `docs/backlog.md` (2 old names) left to the amend pass.
- Phase 11 (`017713bb`): `one_frame.rs` names `device` and `queue` at its two constructors and
  where it makes an encoder and submits (the caller's, ADR-0105). `Frame::join_bake` (private)
  keeps its `Option<&wgpu::Queue>`. Outside `Files touched`: `.github/workflows/ci.yml`
  (`cargo test --doc -p svet-world`, Phase 9's gap, the orchestrator's pick).

### Close triggers

- **What shipped:** feature (the API surface; breaking in 0.x). **Public API changed:** the
  root of every consumer crate, the renames and the held device; the CHANGELOG's four tables.
- **Budget readings:** none moved; no `nfr.md` figure touched.
- **Gate at the tip (Phase 11, RTX 3080 Laptop box, lavapipe):** build 0; quick 817 passed;
  clippy `--workspace --all-targets` (flythrough `wasm,profiler`) 0; fmt 0; deny ok; doctests
  16 passed, `-p svet-world` 5; gpu smoke 74 passed in 9 binaries; scripts 0 (readings log).
  Not run: the whole gpu tier, the gate tier, `--sole` (the close review's).
- **Outstanding `human` phases:** none.

## Close review (architect, 2026-12-03, a fresh session)

Clean: no blocker, no major. Read: the plan with its amendments, the readings log, ADR-0105,
`git diff 43712c81..017713bb` (Phase 11) whole, and each phase's done-when against the tree.

- **Phase 11's mechanical edits hold.** A normalising pass over every changed hunk of the
  Phase 11 diff (the pair's tokens dropped, whitespace folded) leaves 106 hunks that differ;
  each read by hand is a dropped parameter, a held handle bound at a body's top, a helper's
  lost `gpu` or `rig`, or a queue added after a device. Every `with_sizes`, `set_sizes`,
  `set_entity_displays`, `record_passes`, `set_text` and `gpu_mirror_image` budget call keeps
  its arguments in order; no reordered or mis-dropped argument is left. `Gfx` lost only its
  unread `device` and `queue`.
- **The tests defend their done-whens.** `surface.rs`'s pair scan reads the eight holders'
  inherent impls and its seeded test names a multi-line and a one-line method; the
  `FrameInput` `compile_fail` doctest fails on the private field (`Frame::params` returns
  `FrameInput`, whose one field is `pub(crate)`); the `ChunkStore` one is `compile_fail` without `test-support` and a
  plain doctest with it; `a_frame_reads_the_voxel_size_from_the_mirror_it_encodes` reads 0.05
  back from the GPU for FSR 2 and the sky; the limits test pins the default against
  `headless_limits` over three offers and a 16 MiB, 512 MiB and 8-buffer config;
  `the_default_body_is_the_walk_examples` reads the example's literal from source.
- **The gate tier, once, on the merged tree** (`972e1664`, main `e852596f` merged; dev
  reference on lavapipe, exclusive perf lock, 16G cap, guests and the gate's binaries built
  before the lock, `--status-level pass`, one lane): 1819 passed of 1819, 294 skipped, no
  timeout, nextest 1063.9 s (1249 s with the build); load1 1.10 before the build and 2.75 at
  the end, under the 19 min line. 59 tests over 10 s, none the plan's (its new GPU test 5.7 s,
  `gpu_one_frame` 6.5 s, `gpu_minimal_window` 6.5 s; the CPU tests under 0.03 s): Plan 0128's.
  Every golden and pinned hash held. Clippy (plain and with `flythrough/wasm,profiler`), fmt,
  deny, `cargo test --workspace --doc` (16 passed, 3 ignored), `cargo test --doc -p
  svet-world` (5 passed, both `compile_fail` ok), `cargo build -p svet-world` with no
  features, `node --test scripts/*.test.mjs` and every `scripts/check-*.mjs` with its
  `--self-test` exit 0; `check-surface.mjs` 0.04 s, `check-spelling.mjs` 2.3 s,
  `--public` 0.3 s.
- **The surface:** pins only fell from Phase 2 on (`svet-render` 260, 50, 48; `svet-world`
  149, 71); `SHARED_ALLOWED` empty since `svet_net::message`; all 395 names
  `--against 03e6e53d` reports removed are in the CHANGELOG's table; `flythrough --help`
  names no British flag or value.
- **Accepted as built** (the backlog's "Plan 0125's leftovers"): `one_frame.rs` names the
  pair at its encoders and submits as well as its constructors, which ADR-0105 itself asks
  for (the caller owns the encoder and the submit), so Phase 11's done-when was worded too
  narrowly, not missed; `PassTimer`, a root object built with the pair, still takes a device
  in its five reads (`frame/timer.rs`), outside the ADR's and the phase's named types;
  `debug::encoded_voxel_size` and `test_support::sync_now` take the pair beside a holder;
  the Budgets' compile-time reading before and after is not in the readings log.

## Followups

- The ADR on the world's write capability and a per-reader change feed (Q6 (a)): after this
  plan, before the runtime-layer plan (the backlog's "The world's write capability and change
  feed").
- The architect's amend pass over the plans Phase 10 lists, before Plan 0124 (Q7).
- ADR-0105 accepted at this plan's close.

## Amended 2026-12-03 (owner)

The owner answered the review's seven questions on 2026-12-03 and approved the plan. The phases
above are rewritten to the answers; this section records them and what changed.

| Q | Answer | Where it lands |
|---|---|---|
| Q1 | (a) No compatibility aliases until a consumer pins a release; the CHANGELOG lists every old and new path. | Phase 10's tables |
| Q2 | (a) This plan removes Plan 0071's 102 deprecated names. | Phase 1 |
| Q3 | **(b) American spelling in our identifiers**, external crates' terms kept. Not the review's recommended British option. | Phases 7 and 8 (new) |
| Q4 | (a) The mirror records `world.voxel_size()` at sync and the frame reads it; the `Sky` and `Fsr2Settings` fields and `COLOUR_METRES_PER_VOXEL` go. | Phase 4, as drafted |
| Q5 | (a) `Frame` and `GpuWorld` hold the device and queue from construction, under a short ADR refining ADR-0057, as the last phase. | ADR-0105 (proposed), Phase 11 (new) |
| Q6 | (a) An ADR on the world's write capability and a per-reader change feed, after this plan and before the runtime-layer plan. Not written now. | Followups; the backlog's entry |
| Q7 | (a) This plan runs alone, before the runtime-layer plan, the pass that amends plans drafted on old names, and Plan 0124. | `docs/plans/README.md`'s sequence |

**Q3, the owner's reason:** a consumer is likelier to come from the USA than from Britain. It
also matches the Rust ecosystem the engine sits in (`std`, `wgpu`, `winit` and `glam` spell
`Color` and `normalize`), so a consumer meets one spelling across their dependencies.

**Q3, the size.** The review guessed "about twenty renames"; it counted the root. The survey on
`ff2aafff` (grep, not a compiler count) finds about 40 public names across seven crates, with
about 950 reference sites in about 190 files, and about 2,400 British identifier occurrences in
`.rs` and `.wgsl` overall (about 200 distinct tokens, about 430 files), plus eight file names,
nine `--colour-*` flags, one flag value and one toggle name. That is why the rename is two
phases: Phase 7 the public surface (the API break the CHANGELOG lists), Phase 8 the rest and
the wide gate. Both are mechanical, and no hash or golden moves.

**Q3, the rule (the owner's choice for identifiers; the architect's recommendation for the
rest, open to the owner's veto):**

- **American: everything a program matches or a person types.** Every identifier, public or
  private, in Rust and WGSL; file names; CLI flags and their values; toggle names; settings
  paths; keys the testbed writes into its reports. The owner chose this for public identifiers;
  the architect extends it to the private ones and the flags because a private name becomes
  public by one `pub`, a settings path is a field's name, and a flag mirrors its setting
  (`--color-grain` beside `colour.grain_px` would be a bug waiting). One rule is also one gate
  that needs no idea of visibility.
- **As written: everything a person only reads.** Comments, rustdoc prose, HUD sentences, log
  and error sentences, `docs/` prose, the CHANGELOG's prose. They stay British (the house
  style), and a backticked name inside them follows the code. Why: prose is not an interface,
  so a mixed spelling there breaks nothing; renaming about 3,300 words of `docs/` and about
  1,500 comment lines buys no reader anything; and accepted ADRs, closed plans and reviews are
  append-only, so the docs could never be made uniform anyway. If the owner wants prose
  American too, it is a later chore of its own, not this plan.

**Q5.** ADR-0105 (proposed) covers `Presenter`, `HudOverlay`, the loading screen, `EntityMirror`
and the light store's handles as well as the two objects the question named, so the rule is
one sentence for the whole crate; the owner can narrow it at the ADR. It is accepted at this
plan's close.

**Order.** The lamp chore (branch `chore-lamp-readme`: the headlamp at 3500 K by default and the
README's images re-shot) merges into main before this plan starts. Then this plan alone, then
the architect's amend pass over Phase 10's list, then the write-capability ADR (Q6), then
Plan 0124 and the runtime-layer plan.

## Amended 2026-12-03 (orchestrator, Phase 4's two bars; recommended options taken)

- **Phase 4's frame test time:** `gpu_frame`'s `a_frame_reads_the_voxel_size_from_the_mirror_it_encodes`
  reads 5.8 s alone on lavapipe, not the 3 s the phase asked for. The binary's other frame tests
  read 5.2 to 5.7 s alone: the cost is building a frame and its pipelines, which the done-when
  requires. The bar moves to that floor: no slower than the binary's other full-frame tests.
- **The README window example's fence:** `crates/svet-app/tests/readme_example.rs`'s
  `MAX_FENCE_LINES` goes from 30 to 31, the one line `headlamp_for(world)` costs at init. Using
  `LightSettings::default()` instead would keep 30 lines but drop the scale read the phase is for.

## Amended 2026-12-03 (orchestrator, Phase 6's root collision; recommended option taken)

Phase 6 gave `svet-net` a `wire` module, but `svet-world` already has `wire` at its root (the op
and result encoding), so the collision allow-list kept one name. **Phase 7 renames
`svet_net::wire` to `svet_net::message`** (the file's old name, about six call sites) and empties
the allow-list; its done-when gains: `check-surface.mjs` exits 0 with `SHARED_ALLOWED` empty.
Rejected: exempting module names from the rule (two glob imports would still make `wire::`
ambiguous), and renaming `svet_world::wire` (older and wider, a bigger break).
