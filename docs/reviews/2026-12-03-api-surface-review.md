# API surface review, 2026-12-03: every crate's public surface after Plan 0071

> **Written:** 2026-12-03, on main at `03e6e53d` (v0.92.0, Plan 0071 merged), in the
> `arch-api-review` worktree. **How:** read-only, nothing built. Each crate's `lib.rs` re-exports
> and `pub` items were listed by a script over the sources, and each root name was grepped for
> callers outside its crate's `src/` (apps, other crates, the crate's own tests and examples).
> The impl blocks of `World`, `Frame`, `GpuWorld` and the light handles were listed by `awk`.
> The guide's five examples and the README's window example were read against the first
> consumer's requirements (`project-context.md`). **Asked for by the owner** (backlog, "The API
> surface reviewed after Plan 0071"): names, groupings, what is public and should not be, what a
> game needs and cannot reach, errors, constructors, settings, the deprecated names, the scale,
> the determinism boundaries.

**Verdict: the headless crates are close to right, `svet-render`'s root and two boundaries are
not.**

- The consumer path the guide shows works, and it reads deterministic because it is.
  - `svet-world`, `svet-sim`, `svet-entity` and `svet-net` have small, typed, documented
    surfaces.
  - Every error type implements `Display` and `Error`.
  - Every example compiles and runs in CI.
- What is wrong is concentrated in five places:
  - **`svet-render`'s root is flat and wide.** It holds 262 names (the ratchet's pin), with
    about 55 that nothing outside the crate's `src/` calls, the WGSL sources, the bake's record
    flags and the testbed's queue machinery. It sits beside the five types the example uses.
  - **The frame loop goes through a hidden type.** It also has four ways to render.
  - **Anyone holding `&World` can write it**, outside the op log. One reader drains the
    world's dirty set for every reader.
  - **The voxel scale is in four more places than one.**
  - **Names drifted**: settings suffixes, spelling, and collisions across crates.
- None of this changes a mechanism. The first consumer has no code yet, so now is the cheapest
  moment to break.

## The surfaces at a glance

Root names per crate at `03e6e53d` (`pub use` re-exports and `pub` items in `lib.rs`, the
deprecated aliases included), and those nothing outside the crate's `src/` names:

| Crate | Root names | Named by nothing outside `src/` | Shape |
|---|---|---|---|
| `svet-render` | 262 live (ratchet, `tests/surface.rs:31`) | ~55 (listed in R1) | flat root, plus `debug`, `internals` (hidden), `sky`, `test_support` |
| `svet-world` | 144 | 16, many of them layout plumbing | flat root, plus `pub mod` for `decorate`, `grow`, `hash`, `plant`, `prefab`, `regions`, `scatter`, `wire`; most of those are also re-exported at the root |
| `svet-audio` | 64 | 20, mostly tuning constants | flat |
| `svet-assets` | 51 | 14, mostly the rig grammar | flat |
| `svet-sim` | 35 | 8 | flat |
| `svet-entity` | 25 | 0 | flat, small, right |
| `svet-net` | 25 | `ClientWorld`, and the `MSG_*` tags are named only by its tests | flat |
| `svet-app` | 21 | 1 | `input`, `shell` |
| `svet-script-wasm` | 8 | n/a | `guest` behind a feature |
| `svet-dst` | dev-only, `publish = false` | n/a | all `pub mod` |

## Findings, ranked

Each finding gives what, where, and a concrete proposal. "R" is the major tier, "m" minor and
"n" nit. Plan 0125 takes the ones it names. Two findings are owner questions or ADRs (below).

### R1. `svet-render`'s root is the testbed's toolbox, not the consumer's API (major)

- **Where:**
  - The root is `crates/svet-render/src/lib.rs:105-233`.
  - The ratchet pins `ROOT_NAMES = 262` (`crates/svet-render/tests/surface.rs:31`).
- **What is at the root:**
  - **WGSL sources.** `MARCH_WGSL` to `FIELD_WGSL` are at `lib.rs:203-233`. `COLOUR_WGSL`,
    `EXPOSURE_WGSL`, `BLOOM_WGSL` and `LOADING_WGSL` come in through the re-exports. No caller
    outside `src/` reads any of them.
  - **The bake's record flags.** `LANDING_*` and `LANDED_*` (eleven names, `lib.rs:111-112`)
    have no caller outside `src/`.
  - **The queue's machinery.** `BakeQueue`, `QueueView`, `QueueRead`, `QueueFed`, `DigTrace`,
    `DigTraceJob`, `RuleAudit`, `AuditDiffer`, `RuleHashes`, `CycleLine`, `ListingCensus`,
    `InViewWaiting`, `PreRoll*`, `chunk_nearest`, `finality_blockers`, `in_view_census` and
    `reach_crosses` sit at the root beside `Frame`. The testbed's runtime policy uses them (the
    backlog's "An engine runtime layer out of the testbed").
  - **Defaults.** About forty `DEFAULT_*` constants duplicate what the settings structs'
    `Default` already gives.
  - **Thread helpers.** `spawn_named`, `spawn_scoped_named` and `logical_cpus` (`lib.rs:197`)
    are general utilities.
- **Named by nothing outside `src/`** (beyond the WGSL and the flags): `AROUND_REACH`,
  `ATROUS_ITERATIONS`, `BAR_EASE_S`, `BLOOM_PASSES`, `BakeProgress`, `BinStats`,
  `COLOUR_METRES_PER_VOXEL`, `COLOUR_WORDS`, `ColourTable`, `DEFAULT_KEY_STEP`,
  `DEFAULT_LIGHT_FLOOR`, `DEFAULT_SKY_AROUND_TAU`, `FaceOutcome`, `GRADIENT_STRATUM`,
  `GRAIN_CELLS`, `GRAIN_PX`, `LoadStage`, `LoadingLayout`, `MARK_BUFFER_BYTES`, `MAX_EDITS`,
  `MAX_VIEWS`, `Marcher`, `STORAGE_BUFFERS_NEEDED`, `STORE_BINDING_BYTES`, `SettingsChange`,
  `SkyAround`, `TILE_CELLS`, `jitter_at`. The error types in the same grep (`BakeError`,
  `LimitsError`, `PreRollError`) stay: public functions return them.
- **Generic names that collide**:
  - `Window` (`gpu_world/mod.rs:341`, the mirror's window) against `winit`'s `Window`, which
    `svet-app` re-exports to the same game.
  - `Residency` (`bake/queue/message.rs:13`, a closure) against `svet_world::Residency`
    (`stream/mod.rs:81`, the radii).
  - `Store`, `Budget`, `Band`, `Light`, `Drain` and `Refine` mean something only inside the
    bake.
- **Proposal:**
  - **The root keeps the consumer's set.** That is the three objects, their configs and errors,
    `Camera`, `View`, `Presenter`, `RenderSettings` and `Profile`, `LightSettings`, `Light`,
    the light handles, `BakeSettings`, the device helpers, `PassTimer`, the entity mirror's
    types, `debug`, `sky` and the `wgpu` and `glam` re-exports. Plan 0125's Data shapes lists
    it; it comes to about 50 names.
  - **Public modules take the rest, by job:**
    - `settings` holds the field types of `RenderSettings`: `Lighting`, `KeyFar`, `Penumbra`
      and the like.
    - `bake` holds the store, the queue, the budget, the pre-roll, the dig trace and the audits.
    - `hud`, `loading`, `exposure`, `entities` and `threads` each get their own module.
  - **`internals` takes the WGSL sources and the record flags.**
  - **The dead names go `pub(crate)`.**
  - **Renames:** `Window` becomes `MirrorWindow` and `Residency` becomes `ResidentFn`.
  - **The ratchet** pins the new root count and fails on a root name that collides with
    another consumer crate's root.
  - **Rejected:** prefixing names in place (`BakeStore`, `BakeBudget`). It keeps 262 names at
    the root and makes each one longer.

### R2. The frame loop goes through a hidden type, and there are four ways to render (major)

- **Where:**
  - `Params` is `#[doc(hidden)]`, a `Pod` uniform block with 36 public fields
    (`frame/settings.rs:41-44`). The contract example builds one every frame
    (`examples/one_frame.rs:70`).
  - **The four ways:**
    - `Frame::encode` plus `Frame::advance` (`frame/encode.rs:278`, `frame/mod.rs:286`).
      Forget `advance` and the history stops moving, with no error.
    - `Frame::render_once` (`frame/mod.rs:342`). Its doc says "for tests and tools", yet the
      README's window example uses it as its loop (`crates/svet-app/examples/minimal_window.rs:72`).
    - `Frame::render` and `Frame::submit` (`frame/encode.rs:1108`, `1122`): one frame with no
      history. Nothing under `apps/*/src` calls them; tests and examples do.
- **Proposal:**
  - `Params` becomes an opaque `FrameInput`, with its fields `pub(crate)`, built only by
    `Frame::params` and `params_for`.
  - Name two loops in the docs and the guide:
    - `render_once`, the simple one, with its doc corrected;
    - `encode` then `advance`, the explicit one, for a caller that batches its own submits.
  - `render` and `submit` move behind the `test-support` feature, as a trait like
    `FrameSetters`.

### R3. Any holder of `&World` writes it, outside the op log (major; ADR candidate)

- **Where:**
  - `World::apply(&self)` (`crates/svet-world/src/edit.rs:409`) mutates through the per-chunk
    locks of ADR-0002.
  - `Server::new` shares an `Arc<World>` with `Client::shared`, and `Client::world` and
    `shared_world` hand it out (`crates/svet-net/src/client.rs:141`, `159`, `167`). A logic or
    tool holding the client can carve the authoritative world. The edit is never logged and
    never announced. An owned client would report a desync; a shared one cannot see it.
  - `World::store()` (`store.rs:397`) hands out `ChunkStore`. Its `insert`, `remove`,
    `write_lock` and `mark_dirty` (`store.rs:61-81`) work on `&self`, and so do `insert_lod`
    and `insert_clip` (`store.rs:409`, `432`). Outside `svet-world`'s own `src/`, only tests
    and one testbed example call them.
- **Proposal, now (Plan 0125):**
  - The store's writers and the LOD and clip inserts go `pub(crate)`. A new `test-support`
    feature on `svet-world` re-opens them for the render tests that build worlds by hand.
  - The guide gains "who writes the world": the server through ops, the streamer through
    `poll`, nobody else.
- **Proposal, later (an ADR):** whether writing needs a capability.
  - (a) A `WorldWriter` that the server or the game's loop owns, with `&World` read-only.
  - (b) `apply(&mut self)`, with the streamer's inserts behind a separate handle.
  - (c) Today's `&self`, documented.
  - It is an ADR because ADR-0002's locked access is what makes `&self` writes possible, and
    the rejected options are real. Owner question Q6.

### R4. One reader drains the world's dirty set for all (major; with R3's ADR)

- **Where:** `ChunkStore::take_dirty` (`store.rs:86`) empties one set held by the world.
  `GpuWorld::sync` drains it (`crates/svet-render/src/gpu_world/mod.rs:1099`).
- **Why it matters:**
  - A second mirror on the same world misses edits the first one drained: a minimap, a
    split screen, an editor's preview.
  - So does any tool that calls `take_dirty`.
  - Nothing reports the miss. The guide's rule "notifications are return values" holds for
    `CoarseGrid::update`, not here.
- **Proposal:**
  - **Now (Plan 0125):** `take_dirty` and `mark_dirty` become `#[doc(hidden)]`. Their doc names
    the mirror as the one reader. The guide says one `GpuWorld` per `World`.
  - **Later (with R3's ADR):** a per-reader cursor. Each chunk gets an edit generation, and
    `World::changed_since(cursor)` lets each reader keep its own place.

### R5. The voxel scale is not yet in one place (major; the backlog's "Plan 0071's leftovers")

- **Where the scale still lives:**
  - `Sky::metres_per_voxel` (`crates/svet-render/src/sky.rs:123`).
  - `Fsr2Settings::metres_per_voxel` (`fsr2/settings.rs:14`).
  - `COLOUR_METRES_PER_VOXEL` (`colour.rs:106`), a constant.
  - `LightSettings::headlamp()` at 0.1 m (`light.rs:99`). The README's window example uses it
    (`minimal_window.rs:70`) instead of `headlamp_for`.
  - The fly-through's own `METRES_PER_VOXEL` (`apps/flythrough/src/audio.rs:16`).
  - `Mixer::new`, `Mixer::panning` (`crates/svet-audio/src/mixer/mod.rs:261`, `267`) and
    `taps` (`acoustics/reflections.rs:100`) take it as an argument.
- **Proposal (owner question Q4, recommended option):**
  - `GpuWorld::sync` already reads the world. It records `world.voxel_size()`, and the frame
    reads the scale from the mirror it encodes.
  - The `Sky` and `Fsr2Settings` fields and the constant go.
  - `headlamp()` goes; `headlamp_for` stays.
  - The fly-through reads `world.voxel_size()`.
  - The mixer keeps its argument, since the audio callback has no world, and `taps` goes
    `pub(crate)`.
  - At 0.1 m every image is bit-identical, because the value is the same.

### R6. The device and queue are passed to calls on objects that already hold them (major; owner question Q5)

- **Where:**
  - `Frame` keeps a `wgpu::Device` (`frame/mod.rs:71`).
  - `GpuWorld` keeps a device and the last sync's queue (`gpu_world/mod.rs:409-412`).
  - Yet about 111 `device: &wgpu::Device` parameters run through `frame/`, `gpu_world/` and
    `bake/`.
  - The example passes `(device, queue)` to `apply_settings`, `bake_until`, `encode` and
    `read_rgba8`; `set_sky` takes neither.
- **Proposal:** `Frame` and `GpuWorld` take both at construction and hold the clones (`wgpu`'s
  handles are reference-counted), and the parameters go.
  - `encode` keeps its `&mut CommandEncoder`, since the caller batches submits.
  - It refines ADR-0057's shape, so it wants a short ADR. The rejected alternative is
    explicit passing, `wgpu`'s own idiom.
  - It touches every call site, which is why it is a question and not in the draft. If the
    owner picks it, an amendment adds it as Plan 0125's last phase, so the signatures break
    once.

### m1. Settings names: three leftovers and two pairs that blur (minor)

- **Suffix leftovers:**
  - `GrowParams` (`crates/svet-world/src/grow.rs:242`).
  - `SceneOptions` (`crates/svet-assets/src/scene.rs:66`).
  - `BakeKnobs` (`crates/svet-render/src/settings.rs:70`).
  - The accessor `WalkableMap::params()` (`walkable.rs:88`) and `Server::set_support(params,
    ..)` keep the old word.
- **Pairs that blur:**
  - **The two bake types.** `BakeKnobs`, the live queue's knobs inside `RenderSettings`, sits
    beside `BakeSettings` (`bake/pipeline.rs:35`), one bake's call.
  - **Test fields in a consumer struct.** `BakeSettings` carries test-only fields: `reversed`,
    `keep_faces`, `snapshots` and `filter` (`pipeline.rs:54-60`).
  - **The mirror's two configs.** `BuildSettings` (`settings.rs:119`) repeats
    `GpuWorldConfig`'s fields.
- **Proposal:**
  - The suffix renames: `GrowSettings`, `SceneSettings`, `QueueSettings` for `BakeKnobs`, and
    `settings()` for the accessor.
  - The test fields move to a `BakeProbe` group behind `test-support`.
  - `BuildSettings` becomes `GpuWorldConfig`'s builder input
    (`GpuWorldConfig::from(&BuildSettings)`), so the mirror's fields are defined once.

### m2. Spelling: the identifiers are British, and 0071 renamed toward American on a wrong premise (minor; Q3)

- **Where:**
  - Plan 0071 Phase 5 renamed `HudColour` to `HudColor` "to match `TextColor`", saying the
    codebase's identifiers spell `color_in`. The method is `colour_in`
    (`crates/svet-render/src/fsr2/mod.rs:209`).
  - The public identifiers are British almost throughout:
    - `MaterialColour`, `ColourLayers`, `ColourTable`, `set_material_colours`, `kelvin_colour`;
    - `centre_of_voxel`, `seeded_centres`;
    - `normalise`, `Neighbourhood`, and every `*_METRES`.
  - Two are American: `HudColor` (`hud.rs:59`) and `TextColor` (`svet-assets/src/voxtext.rs:63`).
- **Proposal:**
  - British, except where an identifier quotes an external crate's term
    (`surface_color_space` follows `wgpu`).
  - `HudColor` becomes `HudColour` again, and `TextColor` becomes `TextColour`.

### m3. Names that collide across the crates a game composes (minor)

- **The collisions:**
  - `svet_app::Input` (keys, `input.rs:102`) against `svet_audio::Input` (the microphone,
    `input.rs:18`).
  - `svet_app::Axis` (`input.rs:15`) against `svet_assets::Axis` (`rig.rs:116`).
  - R1's `Window` and `Residency`.
- **Proposal:**
  - `svet_audio::Input` becomes `Microphone`, and `Stream` becomes `VoiceStream`.
  - `svet_assets::Axis` moves into a `rig` module.
  - Plan 0125's surface check fails on a root name two consumer crates share, apart from the
    `wgpu` re-exports.

### m4. `svet-world`'s root carries the mirror's and the LOD's plumbing (minor)

- **Where:** `crates/svet-world/src/lib.rs:66-125`. These sit at the root beside `World` and
  `EditOp`:
  - the clip levels: `ClipChunk`, `ClipCoord`, `ClipFill`, `write_mips`, `downsample_clip`,
    `write_uniform`;
  - the mips: `ChunkMips`, `MIP_*`, `cube_levels`, `majority`;
  - the layout: `brick_slot*`, `index_in_brick`, `Brick`, `Chunk`, `ChunkStore`,
    `StoreWriteGuard`;
  - the census types;
  - the file helpers `tmp_path`, `write_durable` and `StdIo`.
- **Two paths for one item.** `decorate`, `plant`, `scatter`, `regions` and `prefab` are
  public modules *and* re-exported at the root (`svet_world::Scatter` is also
  `svet_world::scatter::Scatter`), while `grow`'s items exist only in their module.
- **Proposal:**
  - Public modules `layout`, `lod`, `persist`, `stream` and `log` take the plumbing.
  - The root keeps the consumer's set (Plan 0125's Data shapes lists it).
  - One path per item: the content modules stop being re-exported at the root, apart from the
    types the guide names.

### m5. The fixed-point plumbing every consumer rewrites (minor)

- **Where:**
  - Every example writes `Fixed3(v.map(|c| c * FIXED_ONE))` or `Fixed3([10 * FIXED_ONE, ..])`:
    `crates/svet-world/examples/edit_and_query.rs:35`, `crates/svet-app/examples/minimal_window.rs:34`,
    `crates/svet-sim/examples/walk.rs:34`.
  - `Fixed3` (`crates/svet-world/src/fixed.rs:15`) has no constructor from voxels and no
    conversion to the `f32` voxel positions that `svet-audio` and `svet-render` take.
  - `isqrt` is public twice, in `svet-world` (`grow.rs:53`) and `svet-sim` (`body.rs:70`), and
    private once more in `svet-entity` (`quat.rs:281`).
  - `svet-sim`'s root carries `normalise`, `rotate`, `shortest_arc` and `DIR_ONE` (`arc.rs`).
- **Proposal:**
  - A public `svet_world::fixed` module holds:
    - `Fixed3::voxels([i64; 3])`;
    - `Fixed3::to_voxels_f32()`, documented as outside every deterministic path;
    - one `isqrt`, which `svet-sim` and `svet-entity` call.
  - `svet-sim`'s arc helpers move into an `arc` module.

### m6. The contract example's last line reads through `debug` (minor)

- **Where:** `examples/one_frame.rs:76` calls `debug::read_rgba8`.
- **Why it matters:** the `debug` module's doc says its API "may change with what is measured"
  (`lib.rs:44-46`), yet a game's screenshot is consumer API.
- **Proposal:** `Frame::read_rgba8` (or a root `read_rgba8`), stable; `debug` keeps the rest.

### m7. Three answers to "which limits do I ask for" (minor)

- **The three answers:**
  - `headless_device` sizes the limits for `DEFAULT_BUDGET_BYTES`, 3 GiB (`device.rs:91`).
  - The README's window example asks for a literal `16 << 20` (`minimal_window.rs:51`).
  - `svet_app::App::device_request`'s default asks for `wgpu`'s defaults
    (`crates/svet-app/src/shell.rs:45`). Under them a `Frame` cannot bind its storage buffers.
- **Proposal:**
  - `GpuWorldConfig::limits(&self, adapter)` takes the pool from the config, and the example
    passes the config it builds its mirror with.
  - `App::device_request`'s doc names it.

### m8. `svet-audio`'s root is mostly tuning (minor)

- **Where:** `crates/svet-audio/src/lib.rs:39-66`.
  - About twenty constants (`REVERB_*`, `ROOM_*`, `TAP_*`, `REFLECTION_*`) sit at the root.
  - So do the probe internals `taps`, `reflection_keep`, `reflection_directions` and
    `room_directions`.
- **Proposal:** a `tuning` module for the constants, and `pub(crate)` for the probe internals.
  The root keeps the mixer, the output, the probes, the voice and the listener types.

### m9. `svet-assets` and `svet-net` mix entry points with wire and grammar (minor)

- **`svet-assets`** (`lib.rs:44-55`): the rig grammar's `Line`, `RigBodyLine`, `axis_rotation`,
  `key_rotation` and `decode_*` sit beside `VoxFile`, `VoxScene` and `Rig`.
- **`svet-net`** (`lib.rs:47-49`): the message tags `MSG_*` and `Message` sit at the root,
  though a `Channel` carries bytes. `ClientWorld` is named by nothing outside `src/`.
- **Proposal:** modules `vox`, `rig` and `voxtext` in `svet-assets`, and `wire` in `svet-net`.

### m10. Settings without a default, errors without `#[non_exhaustive]` (minor)

- **No default.** `ControllerSettings`, `SurfaceSettings`, `SupportSettings`,
  `WalkableSettings`, `PlaySettings`, `StreamConfig` and `PreRollConfig` have no `Default` and
  no named constructor. The guide's `walk` spells all nine of the controller's fields. Server
  code keeps `DEFAULT_SUPPORT` (`crates/svet-net/src/server.rs:42`) as a constant that should
  be the type's default.
- **No `#[non_exhaustive]`.** No type in the workspace carries it, so a new error variant
  breaks a consumer's `match`.
- **Proposal:**
  - `Default` on each, at the first consumer's 0.1 m figures where it has units (for the
    controller, the walk example's body). Each doc names the scale it assumes.
  - `#[non_exhaustive]` on the error enums and on `svet_net::Event`. Settings structs stay
    exhaustive: outside the crate, `#[non_exhaustive]` would forbid `..Default::default()`
    literals.

### m11. String errors and CLI parsing in the engine (minor)

- **Where:** `Budget::parse` and its siblings return `Result<_, String>`
  (`crates/svet-render/src/bake/budget.rs:57`, `128`; `bake/summary.rs:41`, `86`). They parse
  the fly-through's flags.
- **Proposal:** `FromStr` with a typed error, or move the parsing to the app.

### Nits

- **n1. The test features have four names:** `test-support`, `test-hooks`, `test-logic`,
  `bench-internals`. Use one, `test-support`, beside the bench features.
- **n2.** `MemChannel` is a unit struct whose only job is `pair()`, which returns `Endpoint`s.
  `svet_net::mem_pair()` or `MemEndpoint` would say what you hold.
- **n3.** `EditError` is also the queries' error (`edit.rs:67-79` documents rays and boxes).
  Leave the name and say so in its doc. A rename to `WorldError` costs the guide's every
  example.
- **n4.** `Host::raycast` and `Host::count_in_box` return no `Result` where `World`'s do
  (`crates/svet-net/src/logic.rs:108`, `116`). Plan 0071 kept that for the WIT. Leave it, and
  document it on the trait.
- **n5.** `svet-dst` reaches `SplitMix64` through `svet_net::test_logic`; its home is
  `svet_world::hash`.
- **n6.** `occlusion`, `reflections` and `Acoustics::update` take `&World` *and* a
  `&MaterialTable`, because a game may probe with an acoustic table of its own (the fly-through
  does). Say so in their docs; the guide passes `world.materials()` without saying why.

## The determinism boundary, as the API shows it

| Crate | Contract | What the types say | Gap |
|---|---|---|---|
| `svet-world` | deterministic: integer edits, no clock, seeded RNG only | fixed-point `Fixed3` and `i64` radii, integer counts; `voxel_size: f32` read by no result | R3: `&World` writes; R4: one dirty drain |
| `svet-sim`, `svet-entity` | deterministic | fixed point throughout, Q14 quaternions | m5: no `Fixed3` to `f32` boundary helper, so each consumer writes its own |
| `svet-net` | deterministic given a pure `Logic` | ops and results typed, bytes opaque | R3: a shared client's world is writable |
| `svet-script-wasm` | deterministic WASI | fuel, memory cap, tick clocks | none found |
| `svet-render`, `svet-audio`, `svet-app` | perceptual, not deterministic | `f32` voxel positions, `glam` | m5 again: the crossing from `Fixed3` is the consumer's |

The crate docs state the contract in their first paragraphs, and the guide repeats it. Two
things read stronger in the API than they are: `&World` looks read-only, and a `World` shared
in an `Arc` looks safe to hand to a client. R3 and R4 are the two places where the types do not
carry the contract.

## What a game needs and cannot reach

The guide's mapping table was read against `project-context.md` item by item. Every P0 item has
a reachable path, and none needs `internals`: Plan 0071's ratchet asserts that `apps/*/src`
names no `internals` item outside its test code.

What is awkward is how you reach things, not whether you can:

- **A screenshot** goes through `debug` (m6).
- **A windowed device** needs `limits_for` and a magic pool size (m7).
- **A body in metres** means converting by hand (m5, m10).
- **Lights in a second view or minimap** depend on the single dirty drain (R4).
- **No compiled example renders entities.** `docs/entities.md` explains the path and the
  fly-through uses it. The guide lists "dynamic entities lit with the world" as mapped, but no
  example holds that mapping to today's API. Plan 0125's guide phase adds the entity mirror to
  the window example, or states the gap.
- **The runtime policy:** streaming radius, the queue's per-frame step and the pre-roll are the
  testbed's. That is the backlog's runtime-layer entry, not this review's.

## The deprecated names of Plan 0071

102 items carry `#[deprecated(since = "0.92.0")]` at `03e6e53d`:

| Crate | Items |
|---|---|
| `svet-render` | 7 root type aliases (`lib.rs:171-191`); `Frame::step` (`frame/mod.rs:328`); 39 light-handle forwarders (`frame/light_store.rs`); 34 frame readings (`frame/readings.rs`); 15 mirror readings (`gpu_world/readings.rs`); `band_units` (`gpu_world/mod.rs:541`) |
| `svet-world` | `SupportParams`, `WalkableParams` (`lib.rs:127`, `130`) |
| `svet-sim` | `ControllerParams`, `SurfaceParams` (`lib.rs:47`, `50`) |
| `svet-audio` | `PlayParams` (`lib.rs:68`) |

Nothing under `apps/` uses them. The backlog says they go at v0.93.0. **Proposal (Q2):**

- Plan 0125's first phase removes them, together with the `old_names` tests, whatever minor
  that lands as. A plan that closes before it does not remove them.
- The rule becomes "kept at least one minor".
- Without them, `frame/readings.rs` and `frame/light_store.rs` lose most of their lines, and the
  ratchet's pins stop needing to skip deprecated items.

## The rule on breaks (asked for by the 0071 close)

Plan 0071 kept aliases for renames and removed the audio's scale arguments without one. It
noted that no consumer had code. **Proposal (Q1):**

- **Until a consumer pins a released version,** a break lands without an alias, and the
  CHANGELOG lists each one with its old path and its new path.
- **Once a consumer pins one,** a rename keeps a deprecated alias for at least one minor where
  the language allows. That means types (`pub type`) and methods (a forwarder). A moved free
  function or constant breaks in place, because `rustc` ignores `#[deprecated]` on a `use`.

Plan 0125 follows the first half. Most of its moves are free functions and constants, so
aliases would cover only part of them anyway.

## Owner questions

Each has a recommended option, listed first.

- **Q1. The rule on breaks.**
  - **(a) Recommended.** No aliases until a consumer pins a release, and the CHANGELOG lists
    each old and new path.
  - (b) A one-minor alias wherever the language allows, always.
  - (c) No break without an alias: moved functions get wrappers.
- **Q2. Plan 0071's deprecated names.**
  - **(a) Recommended.** Plan 0125's Phase 1 removes them.
  - (b) Whichever plan next releases a minor removes them, whatever it is about.
- **Q3. Spelling in identifiers.**
  - **(a) Recommended.** British, external crates' terms kept: `HudColor` becomes `HudColour`
    again, and `TextColor` becomes `TextColour`.
  - (b) American everywhere, about twenty renames.
  - (c) Leave it mixed.
- **Q4. The scale in the renderer.**
  - **(a) Recommended.** The mirror records `world.voxel_size()` at sync and the frame reads it.
    The `Sky` and `Fsr2Settings` fields and `COLOUR_METRES_PER_VOXEL` go.
  - (b) `RenderSettings::for_world(&world)` and `Sky::for_world(&world)` helpers, and the
    fields stay.
- **Q5. Device and queue held by `Frame` and `GpuWorld`.**
  - **(a) Recommended.** Yes, with a short ADR refining ADR-0057, added to Plan 0125 by
    amendment as its last phase so the signatures break once.
  - (b) Yes, as a plan of its own later.
  - (c) No: explicit passing stays.
- **Q6. The world's write capability and change feed (R3, R4).**
  - **(a) Recommended.** An ADR drafted after Plan 0125's interim phase lands, before the
    runtime-layer plan builds on `World`.
  - (b) The interim (hidden writers, the documented one-mirror rule) is enough.
  - (c) Leave it.
- **Q7. The order.**
  - **(a) Recommended.** Plan 0125 runs before the runtime-layer plan, which then lands into the
    grouped modules, and before the pass that amends plans drafted on old names. That pass then
    renames once.
  - (b) After Plan 0124 and the runtime layer, accepting a second rename pass.

## What went where

- **Plan 0125 (draft):** R1, R2, the interim halves of R3 and R4, R5 under Q4 (a), m1 to m11,
  n1, n2, n5, n6, the deprecated names under Q2 (a), the rule under Q1 (a), and the guide's
  entity gap.
- **An amendment to Plan 0125, if Q5 picks (a):** R6, with its ADR.
- **An ADR, if Q6 picks (a):** the world's write capability and change feed (R3, R4).
- **Left as they are:** n3 and n4 (documented instead).
- **The backlog:** "The API surface reviewed after Plan 0071" and the first three bullets of
  "Plan 0071's leftovers" now point at this review and Plan 0125.
