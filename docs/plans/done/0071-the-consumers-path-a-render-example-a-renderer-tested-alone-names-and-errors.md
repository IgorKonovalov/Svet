# 0071: The consumer's path: a render example as the contract, a renderer tested without the testbed, one name per thing, every error an `Error`

> **Status:** done, closed 2026-12-03, v0.92.0. Close review: clean; every phase landed as amended, the gate tier 1818 of 1818 on the merged tree, minor findings to the backlog ("Plan 0071's leftovers"). (Approved by the owner, 2026-11-12: "all draft plans can be approved"; review question 3
> as recommended: after Plans 0045 and 0069, renames with deprecated re-exports for one minor).
> **Amended 2026-12-02** (owner, from `docs/reviews/2026-12-02-codebase-health.md`): re-baselined
> counts, a ratchet Phase 0, a light handle in Phase 3, a new Phase 4 for the `internals` the
> testbed uses; the whole plan runs alone after the open lanes merge. See "Amendment 2026-12-02".
> **Phase 0 runs ahead (owner, 2026-12-02, later the same day):** the ratchet lands on main
> now, from its own small lane; Phases 1 to 7 still run alone after the open lanes merge. A lane
> that merges after it holds the pinned counts or raises one with a reason in its commit.
> **Created:** 2026-11-12 (the overnight architecture review, `docs/reviews/2026-11-12-architecture-review.md`)
> **Milestone:** cross-cutting (the first consumer's hand-off; `docs/roadmap.md`, "The first
> consumer's needs, mapped", every P0 row). No budget figure moves.
> **Related ADRs:** [ADR-0057](../../adrs/0057-the-render-api-is-three-objects-and-a-settings-struct-with-a-compiled-example-as-the-contract.md)
> (proposed): the render API's shape and its contract. Rests on ADR-0001 (a library, not a
> framework) and on Plan 0069's ADR-0055 (`RenderSettings`).
> **Source:** the owner, 2026-11-11, for the review: "clear API"; the review's section 3.
> **Starts after:** Plans 0045 (the curated re-exports) and 0069 (`RenderSettings`) have merged,
> since both change the surface this plan documents; Plan 0044's Phase 8 (the `test-support`
> device helper) too, which Phase 2 here builds on. Before M10's plans, each of which adds
> settings a consumer must find. **2026-12-02:** all three are closed. The plan now runs
> **alone, end to end, once no lane is open** (owner, 2026-12-02; today `plan-0116`, `plan-0121`,
> `plan-0122` and `chore-lamp`), like Plan 0087, because Phase 5 renames across every crate.

## Amendment 2026-12-02

The owner's four picks after the codebase review of 2026-12-02. The plan waited three weeks,
and in that time the surface it was meant to cut doubled. The body below has been rewritten to
match. Counts are at `745df928`, made by `awk` over the `impl` blocks; Phase 0 re-reads them
before it pins anything.

- **The counts.**
  - `Frame` has 186 pub fns, against 98 at the draft:
    - `frame/mod.rs` 83, `baked.rs` 37, `bake_thread.rs` 22, `probe_channel.rs` 9,
      `bloom.rs` 8, and the remaining files 4 to 6 each.
    - By kind: 48 are `set_*`, and the 7 core calls (`new`, `encode`, `advance` and so on)
      sit next to 131 getters, readings and bake calls. Most of the `set_*` duplicate a
      `RenderSettings` field that `apply_settings` (Plan 0069) already takes.
  - `GpuWorld` has 81, against 62: `mod.rs` 62, `lights.rs` 16.
  - 7 `Frame` methods and 1 `GpuWorld` method have no caller anywhere:
    - `digs_pending`, `pending_digs`, `probe_emission_scale`, `emission_scales`,
      `material_colours`, `material_styles`, `build_settings`;
    - `column_tiles_written`.
  - `svet_render::internals` (`#[doc(hidden)]`, about 100 names) is used by the fly-through
    for things any consumer needs:
    - `scene.rs:132-195` sizes the mirror from `BIN_COUNT`, `BINS`, `PAGE_UNITS`, `budget_for`,
      `slots_per_page` and `band_slot_units`.
    - `run/queue.rs:363` builds `QueueView` from `view_half_angle`.
    - `UNIT_BYTES` is read in `run/hud_lines.rs:60` and `run/mod.rs:365`.
    - `entities/pool.rs` implements a trait over `VolumePool`.
- **Pick 1: a ratchet first.** The new Phase 0 pins today's counts in a test, so the surface
  can't grow while the plan waits. A new pub fn on `Frame` or `GpuWorld` then needs a
  deliberate bump to the pinned number, named in its commit.
- **Pick 2: a light handle, plus `debug`.** Phase 3 moves the bake and light-store methods
  (`frame/baked.rs`, `frame/bake_thread.rs`, about 59) behind `Frame::light()` and
  `Frame::light_mut()`, borrowed handles with their own count.
  - ADR-0057's three top-level objects stand: the handle is reached through `Frame`, never
    built alone. So no new ADR is needed. The close accepts ADR-0057 with an `## Outcome`
    that names the handle.
  - The `set_*` that duplicate a `RenderSettings` field go `pub(crate)` behind
    `apply_settings`. Readbacks go to `debug`, and dead methods are deleted.
- **Pick 3: `internals` the app uses become API (new Phase 4).** Moving engine policy out of
  the testbed into the engine is a separate plan with its own ADR, recorded in the backlog
  under "An engine runtime layer". That covers `streaming.rs`, `run/queue.rs`,
  `run/loading.rs` and `entities/pool.rs`, about 3k lines. 0071 only gives the app a public
  path to the numbers it already computes.
- **Pick 4: alone, after the lanes.** The whole plan runs alone. It is not split into an early
  lane and a later rename pass.
- **Old Phases 4, 5 and 6 are now 5, 6 and 7.** Their content is unchanged, except that
  Phase 5's rename list re-greps at its start.

## TL;DR

The engine has every mechanism the first consumer's P0 list asks for, and no written way to call
it: `svet-render`'s crate doc is six lines, the README has no Rust, and the twelve steps from a
`World` to a presented frame exist only in the testbed's `main.rs`. `Frame` has 98 public
methods, 52 used by nothing under `crates/`. This plan writes **one compiled example per
consumer-facing crate** (the render one is the contract of ADR-0057: a world from a closure to
a PNG, headless, under 60 lines, run in CI), gives `svet-render` a **world-only test rig** so
the renderer's tests stop needing the cave, **narrows `Frame`** to what the example, the tests
and the testbed call, makes **names consistent** (one word for the mirror, one suffix for a
settings type, one shape for a ray query, the voxel scale in one place) with deprecated
re-exports for one minor, gives the two error types that lack it a `Display` and an `Error`
impl, and turns on `missing_docs`. The first thing anyone sees: `cargo run -p svet-render
--example one_frame` writes `one_frame.png` of a lit box, from a `main` that fits on a screen.

## Context & problem

Counts are from the review of 2026-11-12 (read-only, `grep` and `wc` at `56008fa`); re-read at
this plan's start, since Plans 0045 and 0069 will have moved them.

- **No path.** `crates/svet-render/src/lib.rs:1-6` has no example; `svet-app` and
  `svet-script-wasm` have none; `README.md` has `sh` blocks only. The seven `examples/` are
  tools. A consumer follows `main.rs:4033-4120` and `:5760-5830`: adapter and device (the
  library offers no helper; `svet_render::limits_for` must be called), `World` and `Streamer`,
  `GpuWorld::with_config(MirrorConfig::new(Window::...))`, `Frame::new`, `Presenter::new`;
  per frame `apply_events`, `set_focus`, `sync`, `invalidate` after edits, `params`, `encode`,
  `advance`, `presenter.encode`, `submit`.
- **The surface.** `Frame`: 98 pub fns (22 `set_*`, 19 bake and store, 14 raw `&wgpu::Texture`
  getters; `bake_until` takes 7 arguments, `encode` 6). 52 are used by nothing under `crates/`;
  10 by nothing at all (`metering`, `set_probe_axis`, `sharpness`, `upscaler`, `set_bake_slice`,
  `digs_pending`, `pending_digs`, `probe_emission_scale`, `emission_scales`, `transmittance`).
  `GpuWorld`: 62 pub fns, 8 with no caller outside the file. `Params` (38 fields) and
  `View::_pad`, `_pad2` are public. `Upscaler` is taken by `set_upscaler` and not re-exported.
  No crate sets `missing_docs`; pub items with no doc line: `svet-world` 63, `svet-render` 55.
- **The renderer is tested through the testbed.** 18 `gpu_*` files, 20 711 lines, in
  `apps/flythrough/tests/`; 8 files, 5115 lines, in `crates/svet-render/tests/`. Plan 0045 leaves
  that ("they need the cave scene builders"); the queue, bake, FSR 2 history and frame-wait
  tests need a world, not a cave.
- **Names.** `GpuWorld` / `MirrorConfig` / `MirrorError` / `sync` / "upload" (57 doc hits) /
  "the mirror" (141). Config suffixes `*Params` (7), `*Settings` (4), `*Config` (5),
  `*Tuning`, and `Lighting`. `Host::raycast(origin: Fixed3, dir: Fixed3, max: i64) -> Option<Hit>`
  against `World::raycast(origin, dir: [i64; 3], max_t) -> Result<Option<Hit>, EditError>`;
  `Host::unsupported(&[CellCoord])` against `find_unsupported(&[CellChange])`; `WalkableMap`'s
  `(ChunkCoord, u16)`. `tick` (server, logic, controller, log) against `Frame::step`,
  `AutoExposure::step`, `Frame::advance`. `HudColour` against `TextColor`. The voxel scale:
  `VOXELS_PER_METRE = 10.0` private in `svet-render/src/light.rs:5`; `metres_per_voxel` an
  argument in `svet-audio` (`Mixer::new`, 23 uses); the roadmap: "voxel size one scalar per world".
- **Errors.** 16 public error types, hand-written; `SpillError` (`persist.rs:62`) and
  `StreamError` (`stream.rs:90`) have no `Display` or `Error`; `AudioError` and `ShellError`
  carry `String`s. `Streamer::update` takes an unused `_world` (`stream.rs:376`).
- **Testbed words in library docs:** "the lower-case name the fly-through prints and parses"
  (`marcher.rs:198, 600`, `fsr2.rs:111`, `exposure.rs:74`); "the fly-through turns it on"
  (`marcher.rs:812`); `Lighting::lamp_bounce` defaults `false` in the library and `true` in the
  app (Plan 0069's amendment note takes the default; this plan takes the doc).

## Decision

Build ADR-0057. Three objects, a settings struct, a compiled example as the contract; the
surface is what the example, the tests and the testbed call; readbacks live behind one module.
Names change with a deprecated re-export kept for one minor (0.x: "any minor may break", the
CHANGELOG's rule), each listed in the CHANGELOG. The voxel scale becomes a field of the world
(`World::voxel_size`, metres, default 0.1) that `svet-render` and `svet-audio` read, as the roadmap
decided; no new ADR, since the decision exists. We rejected a `Renderer` facade (ADR-0057 A), a
C ABI (B) and a guide without a gate (C).

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer[the consumer, or examples/one_frame.rs]
        D[wgpu device + queue] --> M
        W[World from a WorldSource] --> M[GpuWorld::new + sync]
        M --> F[Frame::new + apply_settings + encode]
        F --> P[Presenter or a PNG readback]
    end
    subgraph render[svet-render]
        F -. pub .-> S[RenderSettings, Camera, View]
        F -. pub debug .-> R[readback: textures, timers, stats]
        T[test-support: software_device, world_rig] -. dev-dep .-> F
    end
```

## Implementation phases

Every phase gates on `node scripts/test-changed.mjs --profile quick`, plus `--profile gpu
--binaries <names>` for the binaries it names; the tip gates on `cargo nextest run --profile
gate`. No phase changes a mechanism, a default, a layout or a golden; every golden is
byte-identical at every phase (a rename is a rename).

### Phase 0: the surface ratchet (amendment 2026-12-02)
- **Owner skill:** dev
- **What:** add `crates/svet-render/tests/surface.rs`, a CPU test that runs with no device.
  - It reads `src/frame/*.rs` and `src/gpu_world/*.rs` as text. It counts `pub fn` inside the
    `impl Frame` blocks, the `impl GpuWorld` blocks and the `pub use` names of `src/lib.rs`'s
    root. It asserts each count is **at most** a pinned constant: today's reading, which is
    `Frame` 186, `GpuWorld` 81 and the root's re-exports as read at the start.
  - Each constant carries a one-line comment: "lower it when you cut; raise it only with a
    reason in the commit".
  - A missing `impl` block (a file moved) fails the test with the file it expected. This stops
    the count reading 0 by accident.
  - Phase 3 lowers the constants and adds a count for the light handle.
- **Files touched:** `crates/svet-render/tests/surface.rs` (new).
- **Done when:**
  - The test passes at the start commit with the pinned numbers. It takes under 1 s on CPU
    and is in the gate.
  - Adding one dummy `pub fn` to `impl Frame` makes it fail with the file and the count. The
    lane does this by hand and records it in the readings log; the dummy is not committed.

### Amended 2026-12-03 (orchestrator): the ratchet counts the root's own items too

Phase 1 added `headless_device`, `DevicePreference` and `DeviceError` as items defined in
`src/lib.rs`, which Phase 0's root count (only `pub use` names) does not see. The root's surface
is every public name at the crate root, re-exported or defined. Phase 2's agent extends
`root_reexports_are_pinned` (rename it if it reads better) to count the `pub` items defined at
the root of `src/lib.rs` (fn, struct, enum, trait, type, const, static, mod) beside the `pub use`
names, re-pins it at the reading, and states the count in the commit.

### Phase 1: `one_frame`, the contract (walking skeleton)
- **Owner skill:** dev
- **What:** `crates/svet-render/examples/one_frame.rs`: a 4 x 4 x 4 chunk world from a closure
  (a lit box: rock walls, one emissive material), a software or any device through a
  `svet_render::test_support::software_device`-like helper that is **not** test-only
  (`svet_render::headless_device(preference) -> Result<(Device, Queue), LimitsError>`, the
  one device helper the library offers, built on `limits_for`), `GpuWorld`, `Frame` with
  `RenderSettings::profile(Floor)`, `sync`, `encode`, `advance`, a readback of the composite to
  `one_frame.png`. Consumer code (after `use`) under 60 lines. CI builds and runs it on lavapipe
  (`cargo run -p svet-render --example one_frame`) and a test asserts the PNG is not black. The
  crate doc of `svet-render` quotes the example's body as a doctest (`compile_fail`-free, marked
  `no_run`), and `README.md` gains a "Render a frame" section with the same code.
- **Files touched:** `crates/svet-render/examples/one_frame.rs` (new),
  `crates/svet-render/src/lib.rs`, `crates/svet-render/Cargo.toml` (the example, `png` as a
  dev-dependency, pinned), `crates/svet-render/tests/gpu_one_frame.rs` (new), `README.md`,
  `.github/workflows/ci.yml`.
- **Done when:**
  - `the_example_renders_a_lit_box` (`gpu_one_frame.rs`, lavapipe, about 3 s at 320 x 180): the
    example's function, called with a fixed seed, returns an image whose mean luma is over 8 of
    255 and whose centre pixel is not the clear colour; the image's hash is pinned on lavapipe.
  - `cargo test --doc -p svet-render` runs the crate-doc example (compiles; `no_run`).
  - The example's consumer code is under 60 lines (`wc -l` from the first statement of `main` to
    its close, asserted by a CPU test over the file).

### Phase 2: a renderer tested with a world, not a cave
- **Owner skill:** dev
- **What:** `svet-render`'s `test-support` feature (Plan 0044 Phase 8's device helper) gains a
  `world_rig`: a seeded `FnSource` world of N chunks, a `GpuWorld` synced to full residency, a
  `Frame` at a size, a camera at a named pose, a readback of any target; the bake queue drivable
  by frames. The fly-through's `tests/support/mod.rs` uses it for its device and world (its cave
  builders stay). Every **new** renderer test from this plan on lives in `crates/svet-render/tests`
  unless it needs a scene. Three existing fly-through tests that need only a world move as the
  proof: one queue test (`gpu_queue.rs`'s `the_score_blends_distance_and_the_view`, 10.8 s
  today), one frame-wait test, one FSR 2 history test; each keeps its name, mark and time.
- **Files touched:** `crates/svet-render/src/test_support.rs`, `crates/svet-render/Cargo.toml`,
  `crates/svet-render/tests/gpu_queue.rs` (new), `gpu_frame_waits.rs` (new), `gpu_fsr2.rs`
  (new), `apps/flythrough/tests/{support/mod.rs,gpu_queue.rs,gpu_frame_waits.rs,gpu_fsr2.rs}`.
- **Done when:**
  - The three moved tests pass in their new binaries with the same assertions, byte for byte in
    the assertion bodies (shown by `git diff --color-moved`), and the fly-through's binaries lose
    exactly those three (`cargo nextest list` counts before and after; the gate's total is
    unchanged).
  - `world_rig_is_deterministic` (`svet-render/tests/gpu_frame.rs`, lavapipe, about 2 s): two
    rigs from one seed give equal mirror bytes and equal first-frame hit buffers.
  - `check-test-tiers.mjs` passes (the new files carry `gpu_`).

### Amended 2026-12-03 (orchestrator, the owner's standing rule: the recommended option): Phase 2's frame-wait test stays

The only frame-wait test, `a_shown_hud_and_the_queue_line_wait_on_the_gpu_nowhere`, spawns the
fly-through and reads its stdout, so it cannot move with its assertions byte for byte. Phase 2's
proof is the two tests that moved (the queue score and FSR 2's history) plus
`world_rig_is_deterministic`; the frame-wait test stays in `apps/flythrough/tests`, and the
done-when's "lose exactly those three" reads "those two". Phase 2 is done on that reading.

### Phase 3: `Frame` is what the example, the tests and the testbed call
- **Owner skill:** dev
- **What** (rewritten 2026-12-02). Four cuts, in this order. Each is its own commit, and
  Phase 0's constants drop after each one.
  1. **Delete the dead.** Remove every `Frame` and `GpuWorld` pub fn with no caller in
     `crates/`, `apps/`, the examples or the tests at the phase's start commit. The 7 + 1 named
     in the amendment are the draft list; the phase re-greps for the final one.
  2. **Add the light handle.** The bake and light-store methods move off `Frame` onto
     `LightStore<'_>` and `LightStoreMut<'_>`, reached by `Frame::light()` and
     `Frame::light_mut()`. That covers today's `frame/baked.rs` and `frame/bake_thread.rs`
     (37 + 22) and the `probe_channel.rs` calls that drive the store.
     - The handles borrow `Frame`. They hold no state of their own and add no allocation per
       call.
     - The old paths stay for one minor as `#[deprecated]` forwarding methods. Phase 0 does not
       count deprecated forwarders, so the test counts the live surface.
  3. **Settings through `apply_settings` only.** Each `set_*` whose value is a `RenderSettings`
     field (Plan 0069) goes `pub(crate)`, along with its paired getter. `settings()` and
     `apply_settings()` are the public path. A `set_*` with no `RenderSettings` field stays
     public: per-frame inputs like `set_dt`, `set_entities` and `set_material_colours`.
  4. **`debug` takes the readings.**
     - Raw-texture getters (`hit_positions`, `layers`, `irradiance`, `direct`, `accumulated`,
       `filtered`, `moments` and their kin), timers, store readbacks and `CrackShares` move
       behind `pub mod debug` as free functions over `&Frame`. Each is re-exported at its old
       path as `#[deprecated]` for one minor.
     - `Params`'s fields and `View::_pad*` go `pub(crate)` or `#[doc(hidden)]`.
     - `Upscaler` is re-exported where `UpscalerKind` is.
     - The same treatment applies to `GpuWorld`: its `lights.rs` readings (`emitter_lists`,
       `light_walks`, `force_light_walks`, `lights_ready_near_uncached`) and the
       `#[doc(hidden)]` hooks at `settings.rs:434`, `settings.rs:828`,
       `bake/queue/shadow.rs:412` and `gpu_world/image.rs:616` move to `debug` or behind the
       `test-support` feature.
- **Files touched:** `crates/svet-render/src/{frame/*,gpu_world/*,lib.rs,camera.rs,settings.rs}`,
  `crates/svet-render/src/frame/light_store.rs` (new),
  `crates/svet-render/tests/surface.rs`, `apps/flythrough/src/**` and `apps/tester/src/**`
  (call sites), `CHANGELOG.md`.
- **Done when:**
  - Phase 0's test pins the reached counts, and they are at most these ceilings:
    - `Frame` 60;
    - the two light handles together 45;
    - `GpuWorld` 55.
  - Arithmetic behind those ceilings, all proposals:
    - `Frame`: 186 − 7 dead − 59 to the handle − about 30 `set_*`/getter pairs behind
      `apply_settings` − about 15 readings to `debug` ≈ 75. The last 15 come from the
      `probe_channel.rs`, `bloom.rs` and `exposure_*` getters the phase moves to the handle or
      to `debug`.
    - `GpuWorld`: 81 − 1 dead − about 16 light readings − the hidden hooks ≈ 60. The ceiling
      of 55 asks for 5 more from `mod.rs`'s readings.
  - A ceiling the phase can't reach is a disclosed deviation in the log, with the remaining
    methods listed and why each is public. It is not a silent re-pin.
  - Every golden byte-identical; the fly-through and the tester build with no change but
    `use` paths.
  - The CHANGELOG lists every removed and every moved item.

### Phase 4: the `internals` a consumer needs become API (amendment 2026-12-02)
- **Owner skill:** dev
- **What:** for each `svet_render::internals` item that `apps/` uses, the library gets a public
  call that answers the consumer's question. Then the item leaves `internals` or goes
  `pub(crate)`. At the amendment there are four groups:
  - **The mirror's budget.** `apps/flythrough/src/scene.rs:132-195` (`level_mirror_budget`,
    `level_pool_units`) sizes the mirror from the bin and page layout constants.
    - The replacement is `GpuWorld::budget_for(world: &World, field: bool) -> MirrorBudget`,
      or `GpuWorldConfig::for_world` (Phase 5's name; this phase uses today's name). It
      returns the pool units and bytes the app computes today.
    - The app's functions shrink to a call.
  - **The bake queue's view.** `run/queue.rs:363` builds `QueueView` from
    `internals::view_half_angle`. The replacement is
    `QueueView::from_camera(&Camera, aspect)`.
  - **Byte sizes.** `UNIT_BYTES`, read at `run/hud_lines.rs:60` and `run/mod.rs:365`, becomes
    a `bytes()` or `pool_bytes()` accessor on the type that owns the units.
  - **The entity pool.** `apps/flythrough/src/entities/pool.rs` implements a trait over
    `internals::VolumePool`. The replacement is whatever public view of the pool's used, total
    and largest-free bytes the app reads: `EntityMirror::pool_*`, which exists but is unused
    (`entities/mod.rs:254,259`). The app's trait goes.
  - `BRICK_CELL`, `RAYS_PER_PROBE` and the other constants the app's tests or HUD read stay in
    `internals` if only tests read them. A HUD read moves to a `debug` accessor.
  - Moving the testbed's streaming, loading and queue-step policy into the engine is **not**
    this phase. That is the runtime-layer backlog entry.
- **Files touched:** `crates/svet-render/src/{lib.rs,gpu_world/*,bake/queue/*,entities/mod.rs}`,
  `apps/flythrough/src/{scene.rs,run/queue.rs,run/hud_lines.rs,run/mod.rs,entities/pool.rs}`,
  `crates/svet-render/tests/surface.rs`, `CHANGELOG.md`.
- **Done when:**
  - `git grep 'internals::' apps/*/src` finds no line outside `#[cfg(test)]` code. A CPU test in
    `surface.rs` greps the app's `src/` and asserts this; it is under 1 s.
  - `budget_matches_the_apps_arithmetic` (`svet-render/tests/surface.rs` or a unit test, CPU,
    under 1 s): for the cave, castle and showcase worlds' chunk counts as used in
    `apps/flythrough/tests/`, the new call returns the units the old `level_pool_units` gave at
    the start commit. The values are pinned from a run of the old code, written down in the
    readings log.
  - `the_queue_view_from_a_camera_is_the_apps` (CPU): `QueueView::from_camera` equals the
    app's old construction for three poses.
  - Every golden byte-identical.

### Phase 5: one name per thing
- **Owner skill:** dev
- **What:** a rename table, each with a `#[deprecated]` re-export or type alias for one minor:
  - the mirror: `GpuWorld` stays (it is the world's GPU copy); `MirrorConfig` becomes
    `GpuWorldConfig`, `MirrorError` `GpuWorldError`; docs say "the mirror" for the concept and
    "sync" for the act (never "upload", which is the belt's copy).
  - settings types take `*Settings` (`LightSettings` for the lamp's per-call block,
    `LookSettings`, `LodSettings`, `ControllerSettings`, `SupportSettings`,
    `WalkableSettings`, `PlaySettings`, `SurfaceSettings`); `*Config` stays for things built
    once (`StreamConfig`, `PersistConfig`, `ShellConfig`, `WasmConfig`, `GpuWorldConfig`);
    `Lighting` becomes a group inside `RenderSettings` (Plan 0069 may have done this; then
    nothing).
  - `Host::raycast` takes `dir: [i64; 3]` and returns `Result<Option<Hit>, EditError>` like
    `World::raycast`; `Host::unsupported` takes `&[CellChange]` like `find_unsupported`, or
    both take `&[CellCoord]` (the smaller change; `dev` picks and says why in the log).
  - `Frame::step` becomes `Frame::render_once` (it submits), `AutoExposure::step` stays
    (a simulation step); `tick` stays for the server, the logic and the controller.
  - `HudColour` becomes `HudColor` to match `TextColor` (the codebase's spelling elsewhere is
    American in identifiers: `color_in`).
  - `Streamer::update` loses `_world`.
- **Files touched:** `crates/svet-render/src/*`, `crates/svet-net/src/logic.rs`,
  `crates/svet-world/src/{stream.rs,support.rs,walkable.rs}`, `crates/svet-sim/src/controller.rs`,
  `crates/svet-audio/src/voice.rs`, `apps/flythrough/src/*`, `apps/tester/src/*`,
  `CHANGELOG.md`. The logic component's WIT (`crates/svet-script-wasm/wit/`) is **not**
  touched: the `Host` change is Rust-side; the WIT's raycast keeps its shape and the host
  adapts, asserted by the equality tests.
- **Done when:**
  - `cargo build --workspace --all-targets` with `-D deprecated` on the apps fails on zero
    sites (the apps use the new names); with the default lints the old names compile through
    the deprecated re-exports (a CPU test in each renamed crate uses each old name once under
    `#[allow(deprecated)]`).
  - `crates/svet-script-wasm/tests/equality.rs` and the fly-through's `component` test give
    equal bytes.
  - Every pinned hash and golden is unchanged.

### Phase 6: errors, docs, the scale
- **Owner skill:** dev
- **What:** `SpillError` and `StreamError` implement `Display` and `std::error::Error`;
  `AudioError::{Format, Stream}` and `ShellError::Setup` keep their `String` (they wrap `cpal`
  and `winit` messages) and say so in the doc. `#![warn(missing_docs)]` goes on every crate and
  the lane documents every public item it flags (the review counted 63 in `svet-world`, 55 in
  `svet-render`, 21 in `svet-audio`; one line each); at the tip it becomes `deny` in
  `[workspace.lints]`. The voxel scale: `World` gains `voxel_size: f32` (metres, default 0.1)
  set at `World::new`/`generate` through `MaterialTable`'s sibling `WorldScale` or a builder
  argument (`dev` picks the smaller change); `svet-render`'s `light.rs` constant and
  `svet-audio`'s `metres_per_voxel` arguments read it from the `World` they are given, the
  arguments deprecated for one minor.
- **Files touched:** `crates/svet-world/src/{persist.rs,stream.rs,store.rs,lib.rs}`,
  `crates/svet-render/src/light.rs`, `crates/svet-audio/src/{mixer.rs,acoustics.rs}`, every
  `src/lib.rs`, `Cargo.toml` (`[workspace.lints.rust] missing_docs = "deny"` at the tip).
- **Done when:**
  - `cargo clippy --workspace --all-targets -- -D warnings` exits 0 with `missing_docs` denied.
  - `every_error_type_is_an_error` (`svet-world/tests/errors.rs`, CPU, under 1 s): each public
    error type of `svet-world` is passed to a `fn takes(_: &dyn std::error::Error)`.
  - `the_scale_is_read_not_assumed`: a world at `voxel_size` 0.05 gives the audio
    `occlusion` twice the voxel distance of the same scene at 0.1, and the lamp's reach in
    voxels doubles (CPU for audio, lavapipe about 1 s for the lamp; the light's test reads
    `Params`).
  - Every golden byte-identical at the default scale.

### Phase 7: the consumer guide, and the first consumer compiles
- **Owner skill:** dev
- **What:** `docs/consumer-guide.md`: one page per crate pair a game composes (world + edits,
  render, sim, audio, net + logic), each quoting that crate's example, plus the one-line answers
  the review listed (hardness is the game's; emission at runtime is a replace op or a render
  scale; notifications are return values; indestructible is per material; the coarse cell is
  0.8 m). Examples for `svet-world` (`edit_and_query.rs`), `svet-sim` (`walk.rs`), `svet-audio`
  (`knock.rs`, headless mixer to a WAV), `svet-net` (`solo_server.rs`), each under 60 lines and
  built in CI (`cargo build --workspace --examples` is already in nextest's build; a run step
  for the headless ones). The first consumer's checkout (`~/Work/voxel-roguelite`) is grepped
  for every engine item it uses, and each is in the guide or named in the log as not yet used.
- **Files touched:** `docs/consumer-guide.md` (new), `crates/*/examples/*.rs` (new),
  `crates/*/Cargo.toml`, `README.md`, `.github/workflows/ci.yml`, `CLAUDE.md` (one row for the
  guide; the owner's file, proposed in the log for the close).
- **Done when:**
  - Every example builds and the headless ones run in CI in under 30 s each on lavapipe.
  - `check-doc-links.mjs` passes with the guide's links.
  - A CPU test (`scripts/check-guide-examples.mjs`, or a test in the fly-through) asserts each
    guide code block equals its example file's body, so the guide cannot drift from the code.

## Data shapes

```rust
// illustrative
pub fn headless_device(prefer: DevicePreference) -> Result<(wgpu::Device, wgpu::Queue), LimitsError>;
pub mod debug { pub use crate::frame::{PassTimer, CrackShares, /* texture getters as fns */}; }
impl World { pub fn voxel_size(&self) -> f32 /* metres, 0.1 default */ }
#[deprecated(since = "0.X.0", note = "renamed to GpuWorldConfig")]
pub type MirrorConfig = GpuWorldConfig;
```

## Budgets

No `docs/nfr.md` figure moves, and the close reads none anew. The gate's wall must not grow:
Phase 1 adds about 3 s of lavapipe (`gpu_one_frame`), Phase 2 moves tests without adding; the
tip's gate is read against the start commit's and a rise over 10 s is a finding. The examples'
CI run step is bounded at 30 s each.

## Risks & open questions

- **Renames in 0.x.** The first consumer is one checkout the owner controls; the deprecated
  re-exports make the break a warning for one minor. The owner may prefer no aliases (review
  question 3).
- **Plan 0069's shape.** If `RenderSettings` absorbs `Lighting`, `LookParams` and `LodParams`,
  Phase 5's `*Settings` row shrinks to the crates outside `svet-render`; re-read at the start.
- **Plan 0045's cut.** Phase 3's counts depend on what 0045's curated list left; the test pins
  the numbers Phase 3 reaches, not the review's guesses.
- **The light handle's borrow (2026-12-02).** The handle borrows `Frame`, so a caller can't hold
  `frame.light_mut()` and call `frame.encode()` at the same time. The fly-through's frame loop
  calls bake steps and encodes in sequence today, which fits that. If a call site needs both at
  once, the phase adds a method on `Frame` that takes the handle's arguments, and does not use
  interior mutability.
- **Plans landing before this one keep adding to `Frame` (2026-12-02).** Phase 0's ratchet makes
  each addition a visible bump, and Phase 3 re-reads the counts at its start. The ceilings are
  proposals; a lane that lands 10 methods first moves the arithmetic, not the goal.
- **The scale.** Reading `voxel_size` from the world in `svet-audio` changes the `Mixer::new`
  signature the consumer sees; the deprecated argument form stays one minor. No determinism
  risk: the scale never enters an edit or a hash (edits are in voxel units; the test asserts
  `voxel_hash` unchanged at any scale).
- **`missing_docs` at deny.** About 140 one-line docs; the risk is filler. The reviewer reads a
  sample of 20 at the close.

## What this plan does NOT do

- Change any mechanism, default, layout or look. (`Lighting::lamp_bounce`'s default mismatch is
  Plan 0069's amendment note.)
- Move every render test out of the testbed: three move as the proof, the rig makes the rest
  possible, a followup lists them.
- Remove `own` (its owed plan), or touch the WIT world of `svet-script-wasm`.
- A documentation site (backlog) or rustdoc hosting; the guide is markdown in `docs/`.
- Split files: Plan 0045.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Readings, gate counts, attempts, sweeps and resume notes go to the plan's readings log,
> `docs/plans/logs/0071.md`, and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 0: the surface ratchet | dev | done; pinned `Frame` 186, `GpuWorld` 81, root re-exports 237 at `3e81fe47`; bites in [the readings log](../logs/0071.md) | 45429e7c |
| 1: `one_frame`, the contract | dev | done; `headless_device` defined in `lib.rs` (no ratchet move) with a `DevicePreference` and a `DeviceError` (not `LimitsError`); CPU tests in a new `tests/one_frame.rs`; the line bar counts the code after the `use` block; [readings](../logs/0071.md) | abcf91b3 |
| 2: a renderer tested with a world, not a cave | dev | done but one done-when: two tests moved (queue score, FSR 2 history); the frame-wait test runs the fly-through binary and did not move (open question); `project`, `octa16_normal`, `read_f32_texels` moved into `test_support` and `support/rigs.rs` re-exports them (outside Files touched); ratchet amendment f3a37e37 (`ROOT_NAMES` 260); [readings](../logs/0071.md) | 084a6e53 |
| 3: `Frame` is what the example, the tests and the testbed call | dev | done; four cuts: the dead deleted, the light handle, settings through `apply_settings` only (the setters `pub(crate)`, kept for tests by the `test-support` traits `FrameSetters`/`LightSetters`), 34 `Frame` and 15 `GpuWorld` readings to `debug`. `Frame` 59 (ceiling 60), handles 39 (45), `GpuWorld` 55 (55), root 262. Not done: the handles' timers and store readbacks stay on `LightStore`; no `Upscaler` type exists. Phase 1's device fix `fed20a1f`; [readings](../logs/0071.md) | 0abfd165, 3440d73b, bdea0bc6, cut 4 with this row |
| 4: the `internals` a consumer needs become API | dev | done but two done-whens: `MirrorBudget::for_world` (root 263), `QueueView::from_camera` (takes the output size), `GpuWorld::band_bytes`, `QueueStats::VIEW_*`, `Lighting::MAX_PROBE_RAYS`, `debug::BRICK_CELL`; the budget test runs 4.5 s, not under 1 s (world builds 2.4 s), and the showcase's field row is pinned, not asserted; `ModelPool` stays as the test seam; [readings](../logs/0071.md) | 93bc698c |
| 5: one name per thing | dev | done; 12 renames across `svet-render`, `svet-world`, `svet-sim`, `svet-audio`, each a deprecated root alias (forwarder for `Frame::step` -> `render_once`); `Lighting` already a group; `Host`: `find_unsupported` takes cells, `Host::raycast` takes `[i64; 3]` and keeps `Option`; the ratchet skips deprecated root items (root 262); "upload" kept for a chunk's belt write; [readings](../logs/0071.md) | 33a7438c |
| 6: errors, docs, the scale | dev | done; `World::with_voxel_size` (a builder) and `LightSettings::headlamp_for`; the audio's `metres_per_voxel` arguments removed, not deprecated (a positional argument takes no `#[deprecated]`); the apps and the wit bindings allow `missing_docs`; `the_scale_is_read_not_assumed` is two CPU tests (audio, render; the lamp's reads the shaded `Light`, no lavapipe); `held.rs`'s tests to `held/tests.rs`; examples mounted by `#[path]`; [readings](../logs/0071.md) | 6f12f027 |
| 7: the consumer guide, and the first consumer compiles | dev | done; `docs/consumer-guide.md`, four examples (`edit_and_query`, `walk`, `knock`, `solo_server`), `scripts/check-guide-examples.mjs` and its test, a CI step running the four; "under 60 lines" read as Phase 1's consumer-line count (49 to 56; files 67 to 78); the first consumer has no code, its requirement rows are mapped in the guide; the CLAUDE.md row proposed in the log; `scripts/test-changed.test.mjs`'s stale `gpu_queue` assertion fixed (outside Files touched); [readings](../logs/0071.md) | 0ab6a864 |

### Notes

- Phase 1: `headless_device` returns `DeviceError`, not the data shapes' `LimitsError`, and
  takes a `DevicePreference`; the line bar counts the code after the `use` block (abcf91b3).
- Phase 2: two tests moved onto the world rig (queue score, FSR 2 history); the frame-wait test
  runs the fly-through binary and stays (the orchestrator's amendment); `project`,
  `octa16_normal`, `read_f32_texels` moved into `test_support`, outside Files touched
  (084a6e53).
- Phase 3: the handles' timers and store readbacks stay on `LightStore`, not `debug`; no
  `Upscaler` type exists to re-export; the `set_*` kept for tests sit behind the `test-support`
  traits `FrameSetters`/`LightSetters` (0abfd165, 3440d73b, bdea0bc6, f3562c9b).
- Phase 4: the budget test runs 4.5 s, not under 1 s (its world builds take 2.4 s); the
  showcase's field row is pinned, not asserted; `ModelPool` stays as the test seam (93bc698c).
- Phase 5: `Host::raycast` takes `[i64; 3]` and keeps its `Option`; "upload" kept for a
  chunk's belt write; the ratchet skips deprecated root items (33a7438c).
- Phase 6: the audio's `metres_per_voxel` arguments are removed, not deprecated (a positional
  argument cannot carry `#[deprecated]`); `the_scale_is_read_not_assumed` is two CPU tests, the
  lamp's reading the shaded `Light`, not `Params` on lavapipe; the apps and the wit bindings
  allow `missing_docs`; `held.rs`'s tests moved to `held/tests.rs` for the file cap (6f12f027).
- Phase 7: "each under 60 lines" is read as Phase 1's consumer-line count (49 to 59; the files
  67 to 87 lines); the first consumer has no code, so no engine item is used yet and its
  requirement rows are mapped in the guide; the CLAUDE.md rows for the guide and its script
  are proposed in the readings log, not written; `scripts/test-changed.test.mjs`'s stale
  `gpu_queue` assertion (broken since Phase 2's second `gpu_queue` binary) fixed, outside
  Files touched (0ab6a864).
- Not widened: the fly-through still hard-codes `METRES_PER_VOXEL = 0.1` and calls
  `LightSettings::headlamp()`; `fsr2.metres_per_voxel` does not read the `World`. The examples
  write `one_frame.png` and `knock.wav` into the working directory; `.gitignore` names
  neither.
- Under load the quick tier timed a fly-through test out at 30 s twice (Phase 6
  `run::structure_tests::the_spider_builds_on_every_source_castle`, 5.2 s alone; the tip
  `planted::a_giant_is_one_piece`, 4.4 s alone); neither was chased.
- `scripts/package-tester.test.mjs`'s `a_packed_archive_ships_the_assets_beside_the_binaries`
  fails on main and on this branch alike (`plants/fir.vox` packed, not in its list).
- The gate tier's wall against the start commit's (the Budgets section's 10 s line) is the
  close review's reading: no gate tier ran here.

### Close triggers

- **What shipped:** the surface ratchet; `one_frame` and `headless_device`; a world rig in
  `test_support`; `Frame` narrowed (59 pub fns) with the light handle (`light()`,
  `light_mut()`) and `debug`; the `internals` the fly-through used as API (`MirrorBudget`,
  `QueueView::from_camera` and others); 12 renames with deprecated root aliases; `Display` and
  `Error` on `SpillError` and `StreamError`; `missing_docs` denied workspace-wide;
  `World::voxel_size`/`with_voxel_size` read by the lamp and the audio probes;
  `docs/consumer-guide.md` with five quoted examples and `scripts/check-guide-examples.mjs`.
- **Public API changed:** yes, breaking (0.x): every phase's row and `CHANGELOG.md`.
- **Budget readings:** none; no `docs/nfr.md` figure moves.
- **Gate at the tip:** see the readings log's "Tip check" (tip 0ab6a864 on the merge of main
  04106415; quick 1451 of 1452, one load timeout passing alone; gpu 366 of 366, 1011 s; sole 2
  of 2; clippy, fmt, deny, doctests and the doc and tier scripts 0).
- **Outstanding `human` phases:** none.

## Followups

- The remaining fly-through render tests that need only a world, moved onto Phase 2's rig.
- Dropping the deprecated re-exports one minor after this plan's version.
