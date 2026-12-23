# Roadmap

The high-level plan: what the engine is, the decisions that shape it, and the milestone sequence.
Each milestone becomes one or more numbered plans in `docs/plans/` when it is drafted. Numbers in
this document are **starting proposals** to be checked against measurements, not specs; the
budgets they feed are in [`nfr.md`](nfr.md).

In a hurry: [What we are building](#what-we-are-building) is the engine in a screen, and each
heading under [Milestones](#milestones) carries its status. What the engine does today is the
[README](../README.md)'s feature list; how a game calls it is
[the consumer guide](consumer-guide.md).

Written 2026-10-16 from the founding interview. Revise this file when a milestone closes or a
decision changes; a changed decision also gets an ADR. The external techniques and numbers the
storage, LOD and lighting proposals below lean on are collected, with links, in
[`references/voxel-optimizations.md`](references/voxel-optimizations.md).

## What we are building

A game-agnostic voxel engine, as a Rust library workspace (ADR-0001):

- A **streaming world** of small voxels stored as a chunked brick map with LOD mips, paged
  around focus points, generated on background threads by a source the game provides.
- A **compute ray marcher** on `wgpu` that lights the world from few sources, including emissive
  voxels, and denoises and upscales to the baseline GPU's budget.
- **Deterministic edit operations** that return what they changed, so a game can hang gameplay
  on destruction and replicate edits as compact ops.
- **Spatial queries** (raycast, sweeps, region counts, coarse grids) that serve collision,
  acoustics and navigation from the same data.
- **A logic boundary** so a game's server logic is a component behind one trait, developed
  natively and shipped as WebAssembly (ADR-0010); a Lua host for client-side scripts is
  deferred until a consumer asks.

What the engine is not: a framework. No ECS, no scene editor, no asset pipeline beyond voxel
model import. A game owns its loop and composes the crates it needs.

**Two workflows, both first class (owner, 2026-11-17).** The engine aims to be best in class and
to be worked with by a person alone or by an agent alone, neither a port of the other: "I want
this engine be best in class, and with possibility to work with it for both pure human workflow,
and agentic workflow as well". For a person: readable text formats, a window that shows every
mode it is in, clear errors. For an agent: text it writes reliably, a headless build, run and
check loop with machine-readable output (run reports, diagnostics with file and line, rendered
stills, deterministic replay). A plan's review checks both. The authoring direction that follows
from it (level and logic text compiled to a logic component, a visual editor optional on top) is
ADR-0072, proposed and unscheduled.

## Decisions from the founding interview

Settled on 2026-10-16. The first three are recorded in ADR-0001; the rest get their ADR with the
plan that implements them (see [`adrs/README.md`](adrs/README.md)).

| Topic | Decision | Rejected |
|---|---|---|
| GPU path | `wgpu` + WGSL, DDA ray marching in compute, own denoiser and upscaler. Amended 2026-11-03 (Plan 0055, ADR-0034's Outcome): the FSR 2.2.1 port in WGSL is the default upscaler at 1.5, ours is opt-in | native Vulkan + hardware RT; `wgpu` with a native escape hatch |
| Engine shape | library workspace, no framework, optional thin `winit` shell | Bevy plugins; a full framework with its own ECS and loop |
| World model | streaming unbounded from day one; full detail hundreds of meters at 10 cm, LOD to about 1 km; voxel size one scalar per world | bounded volumes only; kilometers at full detail; multi-resolution voxels |
| Platforms | Linux + Windows, 2019 mid-range desktop GPU baseline, 6 GB VRAM. Amended 2026-12-20 ([ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md), [Plan 0175](plans/done/0175-macos-metal-build-ci-and-tester-archive.md)): macOS on Metal (`aarch64` and `x86_64`) joins as a compilation, CI and unsigned `svet-tester` target without a frame-time gate | + macOS as a frame-time gate; RTX/RDNA2-only |
| First milestone | a fly-through with digging, built on a headless world crate that is tested without a window | headless-only first; sound graybox first |
| API surface | Rust crates by git dependency, plus scripting: **WASM (wasmtime) for deterministic server logic, Lua (mlua) for client-side scripts** | Rust only; a C ABI; a single runtime for both |
| Logic as a component (added 2026-10-16, ADR-0010) | the game's whole server logic implements one `Logic` trait (inputs in, edits and queries through a `Host` handle, opaque bytes out); the same crate links natively for development and ships as a WebAssembly component; the logic produces a level layout and the engine's parallel generator turns it into voxels; Lua is deferred | an engine-owned loop with script hooks; native-only logic; Lua for server logic; generation inside the component |
| Entities | voxel models (MagicaVoxel-style volumes) on rigs of rigid parts, traced in the same pipeline as the world | skinned triangle meshes with a hybrid rasterize + RT path; deciding later |
| Repo | public GitHub, MIT OR Apache-2.0 | private; local only |
| Harness | Ritmolux-style: ADRs, phased plans, architect/dev skills, deny hooks, CI gates | CLAUDE.md + ADRs only |
| Surface look (added 2026-10-16; decided 2026-11-01) | honest cubes (`face`) are the default and meet M2's goal, and the field surface, an opt-in look until 2026-12-13, left the tree with Plan 0133 (ADR-0109; the tag `archive/field-look` keeps it; ADR-0041, Plan 0054's close). The requirement as first set, kept as history: smooth and natural rock, not visible cubes, with the Sibenik cathedral figure of Laine & Karras 2010 (ESVO, Figure 1) as the quality reference: not photorealism, but that level of believable surface and soft light; the mechanism (per-voxel normal smoothing, per-voxel contour planes in the GPU mirror, procedural per-material surface detail, or another) is chosen by measurement after M1, balancing image, frame cost and simplicity | photorealism; the smooth surface as the default, on frame cost (owner, Plan 0054 answers 13 and 14). As first set: a blocky aesthetic; committing to ESVO-style contours before anything is on screen |
| VR readiness (added 2026-10-16) | PC VR is a possible later target, so the renderer keeps three doors open from M2 on: a view is an asymmetric frustum (origin, basis, four tangent half-angles) and the frame renders N views, not one camera with a symmetric field of view; lighting is view-independent or shareable across views where the cost is equal; presentation is decoupled from the window surface. Actual VR support (OpenXR, 90 Hz, two eyes) is an unscheduled milestone with its own hardware floor, never a promise on the baseline GPU. See "Unscheduled: PC VR" below | building OpenXR support now; standalone headsets (mobile GPU, Android); treating VR as a mode of the baseline budget |
| Physics (added 2026-10-16; revised 2026-12-19, [ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md)) | **full-stack three-tier engine physics.** Tier 1 (`svet-world`): active-brick cellular dynamics ([ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)) plus structural load/shear overhang failure and voxel-fine `Detach`. Tier 2 (`svet-physics`, deterministic `i64`/`i128` fixed point): compound brick-box rigid bodies, persistent 4-point SAT contact manifolds, warm-started Sequential Impulses, joints/ragdolls, two-way `svet-sim` character pushing and platform riding, swept CCD projectiles and Archimedes fluid buoyancy, with two body lifecycles (`Prop` sleeps off-grid permanently and stays carvable; `Debris` bakes back into world bricks via a 128-body sleeping LRU ring) and a widened `512`-body / `2048`-part sparse `4^3`-block `EntityMirror` (`32 MiB`). Tier 3 (`svet-render`): client-only `f32` WGSL compute micro-rubble and effects collided against `mirror.wgsl`. Supersedes the 2026-10-16 connectivity-only vertical drop ([ADR-0008](adrs/0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md)) and draft [ADR-0098](adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md) ([Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) closed 2026-12-21, Slice 1 shipped) | leaving physics to the game layer or an external float engine (`rapier`, `avian`); collapse-only shell raycasts with mandatory grid settling; scripted-only collapse |
| Floor, profiles and scene scale (added 2026-10-17) | the GTX 1660-class floor of `nfr.md` §1 stays the 60 fps gate at 1080p with an upscaler; a named **portable profile** (Switch-2-class: about 1.7 to 3 TFLOPS, 68 to 102 GB/s, 9 GB shared) is a target of the quality settings (internal resolution, full-detail radius, translucent layers, lighting tier), at 720p and 30 to 60 fps; 120 fps is welcome where a fast machine reaches it through a performance profile, not a gate. Lighting has two tiers: direct light by one shadow ray per light at half resolution with blur and temporal reprojection on the floor, ReSTIR direct lighting where the budget allows, and, under ADR-0046 (accepted 2026-11-09, Plan 0059), emissive direct light from a per-chunk brick-level store baked at load and at edit, with no screen history; under ADR-0043, emissive indirect off and the probes a lamp-bounce channel (amended at Plans 0057's and 0059's closes; the rest of this row is the floor's plan). Glass, water and lava are translucent voxels in the brick map; mist, smoke and fire are a separate coarse volume. Open-sky and kilometre-scale scenes are in scope, so the far-field clipmap is a scheduled plan, not a maybe. The brick representation that serves all of this is ADR-0012 | Switch 1 (about 0.4 TFLOPS, 25.6 GB/s shared, no public graphics API for `wgpu`); raising the floor to the dev laptop; 120 fps as a budget; media as voxels in the brick map |
| Baseline card (added 2026-10-21) | the GTX 1660-class card is **not acquired**. The floor stays the gate on paper, read as a projection from two readings taken on the dev box: the NVIDIA card (the dev reference) and the AMD Cezanne iGPU on RADV, named in `nfr.md` §1 as the **slow adapter** (about the portable profile's class, below the floor's). From Plan 0028 on, every render plan's close takes its GPU readings on both adapters and labels each by its adapter | buying or borrowing a GTX 1660 before M2 closes; projections from the NVIDIA card alone |
| Outdoors (added 2026-10-22) | outdoors is a general engine capability (M10): a Hillaire atmosphere with a time of day the game sets, the sun's shadow as one per-pixel ray, a far-field clipmap to about 1 km, liquid surfaces on translucent voxels with flow later, volumetric clouds, and weather as cosmetic client state; terrain stays the game's source | a testbed-only showcase; near radius plus fog as the horizon; precomputed or analytic skies; shadow maps or heightmaps for the sun; a 2.5D cloud layer; weather written as voxels |
| The image first (added 2026-11-03) | a stable image with no flicker or aliasing artifacts comes first, performance considered. The owner: "the main thing that I care about for now is a stable image without any flicker or aliasing artiacts. we move towards this image by any means possible, considering performance of course" | any other work ahead of it: "all other things doesnt really matter as of now" |

## The first consumer's needs, mapped

From `~/Work/voxel-roguelite/docs/engine-requirements.md` (P0 = first playable slice, P1 =
before content production, P2 = later). The consumer's first playable slice needs M1 through M5.

| Requirement area | Priority | Milestone |
|---|---|---|
| Bounded level volumes, 10 cm voxels, sparse storage, 16-bit material id | P0 | M1 |
| Carve ops (sphere, box, capsule, tool-along-ray) returning per-material counts; indestructible flag | P0 | M1 |
| First-person camera, stable close-range image | P0 | M1 |
| Dark scenes with few lights, emissive voxels as runtime-changeable lights, denoising under destruction | P0 | M2 |
| Material table: visuals, hardness, acoustic triple, opaque payload | P0 | M1 (table), M4 (acoustics used) |
| Raycast, sweeps, point and region material queries | P0 | M1 (raycast, point and region queries), M3 (sweeps) |
| Character controller against voxels | P0 | M3 |
| Coarse 1 m occupancy grid, incrementally updated | P0 | M3 |
| 3D positional audio with HRTF; occlusion and transmission through voxels | P0 | M4 |
| Generation as a pure function of (seed, index, version); explicit seeds everywhere | P0 | M1 |
| Server/client split in-process; edits as deterministic compact ops; offline | P0 | M1 (ops), M5 (split) |
| Stacked levels generated in the background; prefab stamping with masks | P1 | M1 (streaming covers background generation), M7 (stamping) |
| Additive edits; debris particles; region change notifications; walkable-space extraction | P1 | M1 (additive), M8 (debris), M3 (notifications, walkable) |
| Early reflections and reverb; material-driven synthesis hooks | P1 | M4 |
| Dynamic entities lit consistently | P1 | M6 |
| Listen server, prediction, replication, late join, positional voice | P1 | M9 |
| `.vox` import, debug views | P1 | M6 (import), M7 (views) |
| Volumetrics (dust, fog) | P1 | M8, a deliberate deferral: it needs M2's marcher and denoiser first |
| Collapse (emergent, per the physics decision above), loot highlighting, dedicated servers | P2 | M8 (support query, collapse ops, cosmetic debris), M6 (emissive entities; the highlight itself is game-side), M9+ |
| Fall damage | P0 (implied by the controller) | M3: the controller reports the landing speed; the damage rule is the game's |

## Storage shape (starting proposal, fixed by Plan 0001's ADR)

- **Voxel:** one `u16` material id and nothing else. Material 0 is air. Every per-voxel
  property is a property of its material row: the indestructible flag, emission, hardness. A
  voxel that must differ from its neighbours of the same substance (the prefab's indestructible
  shell, the crystal that lights up when sound reaches it) is a second material row (`limestone
  shell`, `crystal lit`), and changing it at runtime is a replace-material edit op, not a
  per-voxel override. The consumer's shell mask and runtime emission both resolve this way.
- **Brick:** 8 × 8 × 8 voxels, 1 KiB. A brick whose voxels are all one material is stored as that
  one value, not as 1 KiB. Caves are mostly uniform rock or air, so most bricks are uniform. The
  GPU mirror keeps a 64-bit occupancy mask per brick (one bit per 2 × 2 × 2 block) so the marcher
  skips empty space without reading voxels; the `u16` width is the CPU truth, and the mirror may
  narrow to a per-chunk palette index where Plan 0001's measurement says bandwidth needs it.
- **Chunk:** 64 × 64 × 64 voxels = 8 × 8 × 8 bricks, 6.4 m at 10 cm. The chunk is the unit of
  generation, paging, upload, dirty tracking and edit persistence. It carries LOD mips (32³, 16³,
  8³) for rays beyond the full-detail distance inside the resident set. Mips are as sparse as
  bricks: a uniform chunk stores none, and a mip cell is an occupancy bit plus a one-byte
  palette or majority index, never a `u16`. At full width the three mips are about 73 KiB per
  chunk, which across the full-detail cube is about 2.3 GiB on their own, more than the bricks;
  at one byte they are under 300 MB, and sparsity cuts that further.
- **Far field.** "LOD to about 1 km" is not reachable by paging chunks at LOD: a 1 km radius is
  about 30 million chunks, and generating them at full detail to downsample is a thousand times
  the full-detail work. The far field is a clipmap: rings of coarser cells with their own paging
  unit and a `WorldSource` method that produces a cell at a coarser level directly. Nothing in
  the first consumer needs it. M1 ships an LOD-only ring of mips around the full-detail sphere
  (ADR-0003), out to `r_lod` chunks (about 154 m at the default 24); the clipmap is its own
  later plan, and until then the far field beyond the ring is simply not drawn.
- **Scale check:** a 100 m full-detail radius is about 32 chunks across, roughly 33 k chunks. If
  every brick were non-uniform that would be 17 GB, so the budget relies on uniformity: the
  working assumption is under 10 % non-uniform bricks, about 1.7 GB, and the VRAM budget in
  `nfr.md` is 3 GB with eviction to LOD when exceeded. Plan 0001 measures this on a real cave.
  The first consumer's bounded level is about 3200 chunks, a tenth of that.
- **Edits** address voxels in integer coordinates; shape parameters are fixed-point (1/256
  voxel). A sphere test is `dx² + dy² + dz² <= r²` in 64-bit integers on voxel centres, so a
  radius-10 sphere in solid material covers exactly 4169 voxels (the lattice count; the
  continuous volume is about 4189). Results are per-material counts plus the touched chunk set.
  Ops are sphere, box, capsule, tool-along-ray (a capsule from the ray origin to its hit),
  additive, subtractive and replace-material. An op whose shape touches a non-resident chunk
  fails with that chunk's coordinate rather than generating it synchronously; the caller (the
  server's focus points) keeps the chunks it edits resident.
- **Coarse grids** (for the consumer's noise model and navigation) have one cell per brick
  (0.8 m), so a cell never straddles a chunk and a uniform brick's single value is its occupancy
  for free. They are derived per chunk and updated incrementally from the touched set. The
  consumer asked for "about 1 m"; 0.8 m is within that.
- **World access model.** By M4 the generator pool writes chunks, the render thread uploads
  them, the audio thread probes them and the game queries them. The chunk store is a concurrent
  structure with per-chunk interior locking or snapshot swapping, decided in Plan 0001's ADR
  alongside the layout, because it shapes every later crate.
- **Generation determinism.** `WorldSource` is the game's, but anything the engine ships (the
  fly-through's cave, the CI vector) uses integer hashing and integer noise, or a pure-Rust
  `libm`. Platform transcendentals (`sin`, `exp`, `powf`) differ in the last bit between glibc
  and MSVC and would break the cross-arm hash by luck rather than by design.

## Milestones

Each milestone names its headless proof (runs in CI without a window), its visible proof (what
you see in `apps/flythrough`), and the budgets it touches. Order is a recommendation; M3 and M4
are independent of M2, and M5 can move ahead of M4 if the consumer's server/client work needs it.

### M0: Bootstrap (done 2026-10-16)

Workspace skeleton, harness, ADR-0001, this roadmap, `nfr.md`. No engine code.

### M1: Fly-through with digging (Plans 0001 and 0002; done 2026-10-16, with recorded misses)

Plan 0001 closed 2026-10-16 (v0.2.0): the bounded half, with the determinism vector green on
both CI arms. Plan 0002 closed 2026-10-16 (v0.3.0): streaming residency, the LOD-only ring,
edit persistence and the narrowed, sharded mirror, all tested headless. M1 is done with
**recorded misses on two `nfr.md` §2 lines** (owner's ruling at the Plan 0002 close): the
streaming line (render-thread CPU p50 about 7 ms, p99 52 to 61 ms against 1.0 ms) and primary
rays in the streamed world (6.69 ms at 1080p against 3.0 ms), both on the dev reference. The
budgets stand. The §4 edit-cost miss carries forward from Plan 0001 to Plan 0003 (closed 2026-10-17,
v0.4.1), which cut the `worst` bench from 4.6 to 3.56 ms on a quiet dev box with no result or
hash moved; the owner kept the 2 ms figure. Plan 0014 (closed 2026-10-17, v0.7.0) is the second pass: a brick-array pool, a sphere span walk and an analytic capsule row cut `worst` to 3.19-3.26 ms (3.03-3.05 ms with a warm pool) and `tool` from 8.05 to 6.78-6.80 ms. The §4 miss carries forward: the row write bounds the cost inside ADR-0002's representation, and the owner chose a representation: ADR-0012 (accepted 2026-10-17), whose CPU-format step is Plan 0021. Plan 0021 closed 2026-10-20 (v0.18.0): the planar edit kernel reads the warm worst case at 1.34 to 1.52 ms on the dev box (not quiet; 3.03 ms before) and the fly-through `B` line at 1.52 ms. The owner held the 2 ms figure on the dev box (2026-10-20), so the line is met there; there is no baseline-GPU reading. A quiet-box re-read the same day (2796062) did not reproduce those figures: `worst_warm` 1.79 ms, and the `B` line 2.06 to 2.09 ms, with an unchanged `svet-world`. The owner raised the line to 2.2 ms on the dev box and planned one more optimization pass: [Plan 0031](plans/done/0031-edit-cost-third-pass.md) (closed 2026-10-21, v0.25.0) builds each brick's shape words straight from row spans solved once per op, and on a quiet dev box reads `worst_warm` 0.77 ms and the `B` line 0.99 to 1.00 ms (8dad5ca), so the owner returned the line to 2.0 ms on the dev box, met there; there is no baseline-GPU reading.

**Before M2's lighting (both closed 2026-10-21):** a streaming-CPU plan (incremental queue, residency sweep and
window shift; narrowing and staging on workers), drafted 2026-10-20 as
[Plan 0023](plans/done/0023-render-thread-cpu-attribute-hitch-and-streaming-line.md) together with
Plan 0013's attribute-hitch followup. The march-pass diagnosis this
paragraph also asked for landed in Plan 0015 (the steps view, its headless histogram and the
autopilot readings), which brought the streamed primary-ray line under 3.0 ms on the dev box.
Plan 0002's Followups list the rest.

**Goal:** a window showing a ray-marched, streaming voxel cave lit by a headlamp. You fly, carve
spheres, and the per-material voxel counts print to the console.

M1 is two plans. Plan 0001 is the bounded walking skeleton: brick map, edits, queries, renderer,
a finite source. Plan 0002 adds streaming, eviction and LOD mips on top. The storage ADR is
written with Plan 0001 and already carries chunk addressing for paging, so Plan 0002 changes no
layout.

- `svet-world` (Plan 0001): brick map and chunk store with the access model above; material
  table (id, name, albedo, roughness, emission, hardness, flags, opaque payload); `WorldSource`
  trait, `(seed, chunk coord) -> chunk`; the edit ops listed under "Storage shape" in integer
  math returning results; CPU raycast (DDA), point query and region material counts; dirty
  tracking for upload.
- `svet-world` (Plan 0002, ADR-0003): sphere residency around one or more focus points on a
  background thread pool, in two tiers: full detail inside `r_full`, and an LOD-only ring out
  to `r_lod` that keeps only mips (32³, 16³, 8³), not bricks. Edited chunks are persisted on
  eviction, in RAM with disk spill. Plan 0001's `Full` fraction reading (about 21 %, not 10 %)
  is why the ring replaces bricks instead of adding mips to every resident chunk.
- `svet-render`: incremental per-brick upload; primary-ray DDA in compute over the brick
  occupancy masks; one spot light with a shadow ray; blit to the swapchain. Plan 0002
  (ADR-0004): a wrapped window following the camera, budgeted batched uploads, an 8-bit
  per-chunk palette, a pool sharded over up to four bindings, and a mip walk for LOD-only
  chunks.
- `svet-app`: window, keyboard and mouse, frame loop, surface resize.
- `apps/flythrough`: an integer-noise cave `WorldSource`; prints edit results.
- **Headless proof:** a fixed op list on a fixed seed hashes to the same voxels and the same
  per-material counts on the Linux and Windows CI arms; a radius-10 carve in solid material
  returns the lattice count; raycast hits known voxels; an op on a non-resident chunk fails
  with that coordinate; streaming evicts and reloads a chunk with its edits intact
  (Plan 0002).
- **Visible proof:** a golden image on lavapipe of a fixed view after a fixed carve.
- **Budgets:** world VRAM and RAM at the full-detail radius, bricks and mips separately; edit
  cost (100 r = 1 m carves per frame) and their upload; generation throughput per core;
  primary-ray frame time at 1080p on the dev box and on the baseline when available.
- **ADRs expected:** storage layout and world access model (one ADR, Plan 0001).

### M2: Lighting that holds in the dark (in progress)

Plan 0067, the frame's CPU, closed 2026-11-12 (v0.49.0; Outcomes on ADR-0052, ADR-0053, ADR-0048 and
ADR-0046): the live queue's step is split into stages and read per regime (A starved, B keeping up). At
rest it drains instead of withdrawing the same job every step, 0.075 ms p50 against 3.26 on the RTX. A
brick with no baked value reads its chunk's summary, then its neighbours', then a two-level parent table
(`chain`, the owner's pick), and a first block fades in from it. The owner kept the bake at `frame:1.5`,
the near shell's full jobs at 2 and the reach rule; the other modes stay render settings for Plan 0069's
profiles. Under `chain` a regime-B step pays about 1.7 ms of first-block fades (backlog); the sync's
p99 in flight is Plan 0070's. Plan 0070, closed 2026-11-13 (v0.52.0), cut the sync in place on the render thread (a
dense emitter rescan set, light walks on change), to p50 15 to 19 us and `update + poll + sync` p99
22.8 to 28.2 ms in the tester's benches, still over 16.6 ms, with `light_note` the largest stage left
and the worker packing of ADR-0056 deferred (backlog). [Plan 0074](plans/done/0074-the-syncs-light-stages-placement-spikes-attributed-and-exposed-emitters-by-masks.md)
closed 2026-11-14 (v0.53.0): it found exposed emitters by masks (`light_note` p99 2.5 ms against 8.3,
`update + poll + sync` p99 18.0 to 23.7 ms in the cave), left `alloc` the largest stage of the benches, and its
window put the glide's stagger in the light placement's eviction scan, unindexed; the backlog's head takes the
eviction scan first, then `alloc`.

[Plan 0058](plans/done/0058-dynamic-lights-a-list-of-analytic-lights-dropped-carried-and-bounced.md),
dynamic lights, closed 2026-11-15 (v0.54.0; ADR-0044 accepted with an Outcome): the consumer hands the
frame up to sixteen point or spot lights (the headlamp is slot 0 while it is on, with no reach), each
shaded exactly with one shadow ray inside its reach. The direct part is rgb in a target of its own, and
a light's `BOUNCE` flag feeds the lamp channel. The fly-through drops, carries, fires, recolours and
flags lights (`1` to `6`). The owner's windows saw no trail or shimmer under FSR 2. The light pass
reads about 0.17 ms per light in reach on the RTX and 1.5 ms on the RADV RENOIR (24.8 ms at sixteen at
the spawn), so Plan 0069's Portable profile caps the count. This meets the consumer's "flares"; a
glowing projectile's body is M6's.

Plan 0061, antialiasing, closed 2026-11-11 (v0.48.0; ADR-0049 accepted with an Outcome, Outcomes on
ADR-0042 and ADR-0034): the owner's "a lot of aliasing" at the hall was ADR-0042's far bands back, mixed
by the half-resolution light's filters. Where the far normal leans a face's normal, the baked store is now
read as the mix of the cell's direction values, and the filters weigh taps by the face normal; both are
the fly-through's defaults, at far normal `[2, 6]` and FSR 2 at 1.5. The owner's window: "no aliazing",
"maybe even a bit too soft". FSR 2 at scale 1 is a quality setting for Plan 0069's profiles; the emitter
cap is gone. The Radeon's a-trous with the face weights is over the denoise line (Plans 0067, 0069).

Plan 0056, the aliasing spike, closed 2026-11-04 (v0.42.0, no ADR): it read the final image
under an eye lamp that cannot move. FSR 2's frame-to-frame jumps at 1.5 sit on silhouettes and
emitters, are locked to its jitter and survive the frozen light, so they are the upscaler's,
not the light's; native holds bit-identical. The floor's rings are its 1-voxel terraces, and the
small yellow dots on fast turns are light on creases, mostly new each frame (handed to Plan
0057). Candidates stay opt-in knobs. The owner's window kept FSR 2 at 1.5, picked far normal
`[1, 2]` by eye (about 7 times `[2, 6]`'s still jumps headless, recorded beside it), called the
emitter cap a fault, and routed the remaining complaint, slow light settle, to Plan 0057 as a
camera-radius preload. Owed: a plan whose first phase makes `[1, 2]` the default with
ADR-0042's Outcome and whose next item is the edge dots left at `[1, 2]`, drafted with the antialiasing plan at Plan 0059's Phase 3 verdict; the reference runs at `[1, 2]` by flag.

Plans 0053 and 0054, the surface-look decision, closed 2026-11-03 (v0.39.0, ADR-0041 accepted
with an Outcome, ADR-0040 rejected): the majority fit and the normal field failed the owner's
eye, the field surface was built to its 5 ms bar and then judged not worth about 3x the cubes'
GPU frame in the window, and honest cubes (`face`) are the default, with the planes, snap and
the attribute pass removed. Hit plus light at the level's spawn reads 1.397 ms on the RTX 3080
Laptop and 10.796 ms on the Radeon RENOIR, both under the planes' figures. The field stayed an
opt-in look, `--look field`, with `MaterialFlags::CRISP`, until Plan 0133 removed it
(2026-12-13, ADR-0109; the tag `archive/field-look`).

Plan 0050, a watertight contour surface, closed 2026-10-31 (v0.38.0, ADR-0038 and ADR-0039
accepted with Outcomes): a cracks view classifies how each primary ray reached its hit, the
plane code holds a zero normal component exactly, and the walk closes a crack at the passed
voxel's exit (snap) at +1.3 % (RTX) and +0.4 % (Radeon) on the hit pass. The owner's check
found the wedges and triangles gone; the voxel-sized flat-faced boxes that remain go to Plan
0053, with Plan 0054's field surface as its alternative.
Amended 2026-11-01 (owner, Plan 0054 owner answer 13): honest cubes are the default surface
look, and the contour planes are removed; Plan 0054's field surface stays as an opt-in look,
off by default, at about 3x the cubes' GPU frame in the owner's window. Whether liquids take
it is Plan 0034's question.
Amended 2026-11-01 (owner, Plan 0054 owner answer 14): cubes meet M2's surface-look goal;
the field is a quality option revisited per material class, liquids first.

Plan 0051, the steady-light spike, closed 2026-11-04 (v0.41.0, no ADR at close): three experiments
built behind `Lighting` settings, all off by default, and read headless and on both adapters. A
(probes and emissive pixels as running means that freeze, inside probes skipped, converged pixels
skip the draw), C (the headlamp out of the probe rays) and B (the emissive direct irradiance per
cube face in a hashed world-space table, with an edit-box reset). At the showcase's hall, native,
B with indirect off drifts 0.004 against today's 2.19 (4096 against 8192 frames); under FSR 2 it
reads 0.525, and no arm holds still within the owner's five seconds. In the owner's window the
small yellow dots on fast motion stayed in every arm. The owner's verdict: B with indirect off,
the nearest read, the probes shrunk to a lamp-bounce channel whose logic is redone, exposure
unchanged. The ADR and the plan the verdict names follow; Plan 0056 hunts the dots first.
ADR-0043 (proposed, 2026-11-04) records the verdict: the per-face table is the only emissive
store, faces are sampled and guarded in world space, and the probe volume becomes a lamp-bounce
channel that keeps its scaffolding for a later per-source indirect light. Plan 0057
built it, closed 2026-11-05 (v0.43.0, ADR-0043 accepted with an Outcome), the first phase a reading of the verdict's open questions (the fast turn, the
dug hole); Plan 0048 is moot under it and was dropped (owner, 2026-11-04). After Plan 0057's window
of 2026-11-05 ("it feels like this is wrong way") the owner asked for light that is already there:
ADR-0046 and Plan 0059 bake static emissive light per chunk. After Plan 0057's second window the owner
set the order (2026-11-05): a reference with no budget first, emissive light only, judged in the window,
then cuts one at a time by eye (antialiasing moved after them, 2026-11-06). Plan 0059 closed 2026-11-09
(v0.44.0; ADR-0046 and ADR-0047 accepted with Outcomes, ADR-0043's table superseded): the owner picked the
bake, a brick-level store at 8 voxels and 4096 samples a direction filled by a live queue and re-baked by
digs, and the table is deleted. The order from here (owner, 2026-11-10, at the review of every active
plan): Plan 0060 (the queue's view order and withdrawal, ADR-0048), Plan 0061 (antialiasing, ADR-0049),
Plan 0058 (dynamic lights, redrafted over the store; ADR-0045 withdrawn), then the code-health Plans 0044
and 0045, then M10. `docs/plans/README.md` carries the sequence. Plan 0060 closed 2026-11-11 (v0.45.0, ADR-0048
accepted with an Outcome): the queue sorts by a view score with the class kept as the leading key and withdraws
the jobs a flight has passed; at the window the order made no visible difference, because the slice's
throughput, not the order, limits the far light (Plan 0067 takes it). Amended 2026-11-11 (owner): Plan
0045 moves ahead of Plan 0058 and the rest of Plan 0044, once Plans 0061, 0067 and 0068 have merged. Plan
0045 closed 2026-11-13 (v0.50.0): the mega files are directories of owned parts, `svet-render`'s
surface is a curated root with `debug` and `internals`, and two gates cap file and function size;
no behaviour changed. Plan 0044 closed 2026-11-16 (v0.55.0): the audio callback frees nothing, the frame keeps its
bind groups by what they bind, the march reads a material only at its hit, the render tests share one
device rule and a naga layout test pins the uniform structs; images, hashes and samples unchanged.

Plan 0055, the clarity pass, closed 2026-11-03 (v0.40.0, ADR-0042 accepted; Outcomes on ADR-0011,
ADR-0024, ADR-0034 and ADR-0041): procedural detail is removed, so ADR-0011 has nothing left in the
tree. FSR 2 at scale 1.5 is the fly-through's default, and our upscaler is opt-in. A far shading
normal blends the face normal to the 27-count gradient by the voxel's size on screen, on by default
at `[2, 6]`, the owner's provisional pick, reopened in Plan 0056 (its window picked `[1, 2]`). FSR 2 stands on the owner's
word ("fsr2 stays", "fsr2 stays counts"); the scripted slow pan did not run. Upscale reads 2.93 to
2.96 ms on the RTX 3080 Laptop against section 2's 1.5 ms line, and the showcase frame on the RADV
RENOIR reads 55 ms. Plan 0051 reads its light bars on this look.

Plan 0047, still emissive light, closed 2026-10-29 (v0.36.0, ADR-0036 accepted with an
Outcome): the emissive part of the temporal pass accumulates in `f32` over a 256-frame
history (`DEFAULT_EMISSIVE_HISTORY`, was 32), an emissive-only gradient guard shortens it
where a reveal changes the light, and the probe slices are spread by a hash of the slot. A
headless patch bar (`flythrough::emissive_stillness`) reads 1.50 patches a step at the patch
pose with the lamp off, from 74 to 78, and 0.05 at `VEIN_POSE`. The owner's check found still
walls much better. Indirect light that settles over seconds after a move or a lamp toggle, and
light dots on a fast turn or a dig, went to Plan 0049, dropped 2026-11-03 for Plan 0051. The firefly clamp's bias on the probe
rays goes to Plan 0048.

Plan 0038, the showcase cavern, closed 2026-10-28 (v0.35.0, testbed only, no ADR): the
fly-through gains `--source cave|level|showcase` and `--shot`, and the showcase is a bounded,
seeded, integer-only 72 x 58 x 24 m hall with pillars, cones, ledges, a chasm and a bridge,
lit with the lamp off by four emissive ores. By the owner's Phase 6 call no ore lies on the
roof, about half the floor is dark and the crystal clusters are the main light. `hero`
defaults to the showcase's `hall` shot at 1920x1080 with indirect light at spacing 32 and our
upscaler at 1.5, and the README's hero still was re-shot from it (the README's images are now
the rows of `docs/images/shots.json`). It shows M2's lighting and
changes no engine crate.

Plan 0040, eye adaptation, closed 2026-10-28 (v0.34.0, ADR-0033 accepted with an Outcome):
the exposure is automatic by default, metered in the composite and stepped on the GPU by an
asymmetric two-stage model (0.15 s toward bright; 2 s, then 10 s below a cone floor, toward
dark; at most 16), and every HDR target stores pre-exposed values. `Lighting::exposure` is
`Exposure` (`Manual` or `Auto`); the fly-through has `--exposure`, `--adaptation`, `--adapt`,
`--metering` and `Q`. This closes the "exposure" part of M2's exposure, tone mapping and
upscaler bullet. The light patches seen while adapting belong to the emissive estimator
(Plan 0047).

Plan 0041, the FSR 2 port, closed 2026-10-27 (v0.33.0, ADR-0034 accepted with an Outcome):
FSR 2.2.1's six upscaling passes in WGSL, FP32 with no wave operations, fed by an input pass
from the hit buffer and finished by a tone pass, beside our upscaler (`--upscaler
off|own|fsr2`, `F10`). It holds its still, ghost, history, lock and lamp bars, but it misses
the slow-pan bars against ours (its motion weight and history fetch, no port defect found)
and the 1.2 ms bar on the dev box (1.89 to 1.91 ms at scale 1.5). The owner's windowed
comparison found "not much difference" and made our own upscaler at scale 1.5, jittered, the
fly-through's default; FSR 2 stays opt-in. §2's "with the upscaler allowed" now rests on the
default path.

Plan 0039, the contour look at arm's length, closed 2026-10-27 (v0.32.0, an Outcome on
ADR-0011): a headless sharpness harness found the half lighting tier the main source of the
softness, and the fly-through's default became `contour-sharp`, a weighted plane fit with the
detail's lamp term applied after lighting, by the owner's call, re-confirmed with probe GI.
`contour-grain` stays opt-in. The owner saw sharp voxel corners on some smooth walls in the
default look; that and a per-material smooth flag are the next look work, in the plan's
followups with grain that fades at grazing incidence.

Plan 0029, the indirect-light plan, closed 2026-10-22 (v0.31.0, ADR-0023 accepted with an
Outcome): a 32^3 probe volume at 1.6 m scrolls with the camera, one probe in 8 traces 64 rays a
frame, and a visibility-weighted gather adds the bounce to the composite. A light change opens
a 16-frame window that refreshes one probe in 4 at hysteresis 0 and resets the direct light's
lamp history; probe rays read their own emission scale, so a pulsing emitter feeds them its
mean. On the dev box update plus gather reads 1.57 ms (2.70 ms inside a window) under the
1.7 ms bar, and the lighting line at half 4.4 ms under 6.0. The owner kept the bounce and the
spacing; the lamp-off fade reads "almost instant". The owner's followup, a per-light and
per-emissive-material switch for feeding the probes, is in M2's list below.

Plan 0028 closed 2026-10-22 (v0.29.0, ADR-0012's last step, with Outcomes on ADR-0012,
ADR-0013 and ADR-0011): a `Full` brick's mirror slot is its packed CPU bytes in 64-byte units
allocated in bins over ADR-0013's pages, the chunk palette and the masks buffer are gone, and
the contour attribute is stored for a brick's chunk-local surface voxels only. The level's
mirror fell from 232 to 63 MB plain and from 680 to 158 MB contour with every golden byte for
byte; the default at 16/24 reaches full residency at `r_full` 16 with 0.87 GB live and pressure
0.65, so the pressure rule no longer fires. The attribute pass, rebuilt at four bricks a
workgroup, reads p99 0.71 to 0.75 ms with a 25 ms backlog age; plain `sync` p50 fell to 0.17 ms
under the streaming line. The default look's `sync` reads 3.1 ms p50 (the surface masks on the
render thread), its followup (moot since Plan 0054: the default has no attribute pass); light
extraction's p99 miss stays open without a plan. The
fly-through gains `--adapter`, and the first slow-adapter (RADV iGPU) readings are in `nfr.md`.
The owner's windowed flights at full detail "feel fine".

Plan 0030, the upscaler plan, closed 2026-10-22 (v0.28.0, ADR-0024 accepted with an Outcome):
an internal resolution, a per-frame Halton ray jitter, lighting passes that ignore it, an
upscale pass at the output size (hit-position reprojection, a 3 x 3 Gaussian, a Catmull-Rom
history fetch, a light-change clip) and RCAS. It meets its headless bars and the upscale line
on the dev box (0.76 ms at scale 1.5), and halves the frame's GPU time on both adapters at 720p
for 1080p, but the owner's eye kept Plan 0024's frame (scale 1, jitter off) as the default: the
upscaler ships as an opt-in performance setting, and an FSR 2 port (ADR-0024 Alternative A) is
Plan 0041 with ADR-0034 (proposed). §2's "with the upscaler allowed" therefore rests on an
opt-in path until that plan reads.

Plan 0102 closed 2026-11-25 (v0.74.0, ADR-0086 accepted with an Outcome, superseding ADR-0024):
that upscaler is removed. FSR 2 is the engine's only upscaler, and a frame without it renders
at its output size.

Plan 0024, the lighting plan, closed 2026-10-22 (v0.27.0, ADR-0018 and ADR-0025 accepted with
Outcomes): a hit pass, a light pass with one emissive sample resampled from a near-emitter
table and one shadow ray, a temporal pass whose history dies in edit boxes (the emissive part
on a 32-frame history, the lamp's short), four a-trous iterations and a composite. The owner's
defaults are half-resolution lighting, the coarse shadow walk, reservoir reuse and edit-box
history; the other modes stay. On the dev box the defaults read under the lighting and denoise
lines; full resolution misses both, and light extraction stays a recorded miss for Plan 0028.
Plan 0023 closed 2026-10-21 (v0.23.0, ADR-0017 accepted with an Outcome): the attribute
work list's shell looks up neighbour chunks instead of visiting a 488-brick volume, the pass is
capped with a carry-over queue whose waiting bricks read "no plane", and the stream queue,
the residency sweep and the window shift are incremental. The contour look's render-thread
hitch fell from p99 138 to 180 ms to 5.5 to 6.0 ms against a 4 ms line (a recorded miss), and
the default now flies more frames than plain. The streaming line stays a recorded miss at p50
about 5 ms in plain flight; its largest share is the `write_buffer` copies, so narrowing on the
workers was skipped and the copies need their own ADR (ADR-0017's Outcome). The owner accepted the close with its four
misses as followups (2026-10-21) and ordered the copies' own ADR and plan after Plan 0024, apart
from ADR-0012's mirror-slot plan. In the owner's
windowed flight the frame rate fell to about 40 fps on sustained fast passes with the mirror
at its budget; the mirror-slot plan owns that footprint.
Plan 0027 closed 2026-10-21 (v0.26.0, ADR-0022 accepted with an Outcome): the mirror's
uploads go through a staging belt and copy commands in the frame's encoder, `write_buffer`
is gone from `sync`, and on a quiet dev box plain `sync` p50 reads 1.40 to 1.66 ms (3.28 to
3.69 ms before) with every mirror byte unchanged. The 1.0 ms line stays a recorded miss, now
led by narrowing; the belt's own 25.4 % share is a second miss the owner accepted. The
fly-through prints a `frames:` summary at exit; the owner's windowed flight read about 30 fps
with the overlay's timer serializing CPU and GPU, which Plan 0028's windowed flight reads
again with the overlay hidden.

Plan 0015 closed 2026-10-19 (v0.14.0): the marcher walks a hierarchy of occupancy bits
(chunk bits with an empty bit in the table, 512-bit brick masks on aligned lines, a walk that
holds its state and reads one line per level) and composites the translucent material class
in a bounded second walk, on today's pool, as the first step of ADR-0012. The streamed
spawn's march fell from 6.8 to 1.95 ms on the dev box against the 3.0 ms line, the level's
from 1.8 to 1.45 ms, with no baseline reading; a cell exit follows plane order, so the image
does not depend on the skips (ADR-0012's Outcome). Every lighting pass casts rays through
that walk, so its cost per ray is settled first. The traversal efficiency review of 2026-10-17 (the ESVO,
VoxelRT and wavefront sources in `references/voxel-optimizations.md`) found nothing in the
literature that beats a bit hierarchy for an editable near field, and left two design inputs
for the lighting plan, listed with its bullets below.

Plan 0017 closed 2026-10-20 (v0.17.0): the mirror reserves its VRAM budget once (ADR-0013):
no grow copies, empty pages shared by both kinds, records for the residency's ball, and a
pressure rule that lowers `r_full` when the pool or records near full. A sync writes the
nearest chunks that fit whole and defers the rest. `nfr.md` §3 reads live bytes against the
reserved budget; contour at 16/24 settles at r_full 12 to 13 under 3 GB. Page fragmentation with attribute pages is its open followup.

Plan 0021 closed 2026-10-20 (v0.18.0): a `Full` brick is a packed occupancy mask, an ascending
palette and bit planes in five fixed classes (ADR-0012's CPU-format step), edits are word
operations with popcount tallies, and the hot readers read masks natively. On the dev box,
resident chunks at the streamed defaults fell from 3.24 to 0.44 GB, and peak RSS from 3.87 to
about 1.0 GB. The mirror bytes did not move, and neither did any pinned hash. The
size-classed mirror slot plan is next in ADR-0012's sequence. The residency p95 read 611 ms
against the 500 ms proposal under load; the quiet-box re-read (2796062, `nfr.md` §5) reads
381 ms in face mode, under the proposal, and 270 to 904 ms with the default contour look,
which Plan 0023's attribute work owns.

Plan 0013 closed 2026-10-20 (v0.19.0): contour with detail (rock `[4.0, 0.1]`) is the
fly-through's default and `--look plain` keeps face mode. A plane hit's shadow ray leaves along
the plane normal (specks 52 against face mode's 169). The footprint is not reduced: the pressure
rule holds the default at r_full 12 to 13 under 3 GB, and surface-only attribute storage is
ADR-0012's mirror-slot plan (ADR-0011 Outcome). The default's march at the settled streamed
spawn is 2.28 ms against face's 2.13. Its attribute pass under motion misses the plan's
proposals: GPU p99 4.3 ms, and render-thread p99 139 to 167 ms, a visible hitch. These are
diagnostic readings. The hitch is open and is owed before the lighting plan, with the
streaming-CPU plan. A quiet-box re-read (2796062, 2026-10-20) confirmed it: render-thread p99
138 to 180 ms, and the default flies 35 to 47 % fewer frames than plain. The owner confirmed it
owed before the lighting plan the same day.

Plan 0005 closed 2026-10-16 (v0.4.0): the surface-look spike measured four normal modes and
procedural detail, and the owner chose per-voxel contour planes with weaker rock detail
(ADR-0011); Plan 0013 made it the default.

The lighting plan is [Plan 0024](plans/done/0024-direct-light-hit-buffer-emissive-samples-and-svgf-denoiser.md)
(drafted 2026-10-20, with ADR-0018): direct light and the denoiser only. A hit pass writes a
per-pixel record, a light pass takes one sample per pixel (the headlamp, or an emissive voxel
resampled from samples the mirror extracts at upload) with one shadow ray, a temporal pass
reprojects by hit position and kills history inside the frame's edit boxes, and four a-trous
iterations filter the rest; the frame renders a view list. Four mechanisms stay switchable
until the owner has seen them: the coarse or full shadow walk, reservoir reuse or a flat
list, edit-box or gradient history, half or full lighting resolution. It starts after Plan
0023 closes and before ADR-0012's mirror-slot plan; the streaming line's upload-copy ADR and
plan follow it (owner, 2026-10-21). The plans around it were drafted on 2026-10-21:
[Plan 0027](plans/done/0027-mirror-uploads-through-a-staging-belt.md) (ADR-0022, the streaming
line's copies through a staging belt; closed 2026-10-21),
[Plan 0028](plans/done/0028-size-classed-mirror-slots-and-surface-only-attributes.md) (ADR-0012's
mirror-slot step, after Plans 0024 and 0027),
[Plan 0029](plans/done/0029-indirect-light-probe-volume.md) (ADR-0023: indirect light from a probe
volume that scrolls with the camera, the owner's choice over a per-pixel bounce) and
[Plan 0030](plans/done/0030-temporal-upscaler.md) (ADR-0024: a temporal upscaler of our own over
an FSR 2 port). The edit-cost pass M1's paragraph names, Plan 0031, closed 2026-10-21.

**Goal:** the consumer's P0 rendering bar. Few lights, emissive voxels, destruction, no ghosting.
The quality reference is the Sibenik cathedral in Laine & Karras 2010, Figure 1. That image is
5 mm voxels with a unique colour and precomputed ambient occlusion per voxel, 2.7 GB on the GPU:
twenty times our resolution and shading data we do not store. At 10 cm and one material id per
voxel the same impression has to come from three cheaper places, each measured in its own
spike: the silhouette (contours or normal smoothing), the surface texture (procedural
per-material detail evaluated in the shader from world position, the way Teardown's materials
work), and the light (real-time GI standing in for the baked occlusion).

- The march split from the shading: a lean hit pass that writes a compact hit buffer
  (position, normal, material, plane) and separate passes for lighting, so the march kernel
  carries no shading registers and secondary rays run as coherent dispatches instead of
  branches inside the primary kernel (Laine, Karras, Aila 2013). The denoiser needs the hit
  buffer anyway, so this is ordering, not extra work; the plan reads the march kernel's
  register count and occupancy before and after on the dev box.
- A coarse walk for secondary rays: shadow and ambient-occlusion rays stop at the 2³ level
  of Plan 0015's masks, treating any block with a set bit as solid (Teardown's 1-bit shadow
  volume), so they never read a voxel or the pool. A named mode of the walk, measured
  against the full-resolution walk on the same rays.
- Light extraction from bricks: emissive voxels become light samples, and a vein of thousands
  of them is sampled by reservoir resampling (ReSTIR-style) rather than a flat light list.
  Emission changes at runtime through the material table or a replace-material op.
- One-sample path tracing with next-event estimation; temporal accumulation; a spatiotemporal
  denoiser (SVGF-family) whose history is invalidated in regions touched by edits, measured
  against A-SVGF's gradient test before the cheaper invalidation is kept.
- A named fallback before the plan starts, in case 1 spp path tracing misses the baseline
  budget: voxel cone tracing over the mips we already own, or irradiance probes per chunk.
- The smooth-surface spike: normal smoothing against per-voxel contour planes (ESVO's
  contours without the octree, fitted from the generator's distance field, the carve's
  analytic shape, or the 3 × 3 × 3 neighbourhood), compared on screen and by frame cost and
  VRAM on surface voxels. Plan 0001's storage ADR leaves room for an optional per-voxel
  attribute in the GPU mirror of non-uniform bricks so this spike changes no layout.
- Exposure, tone mapping, and an upscaler. FSR 2 is MIT and cheap at 1080p but has no WGSL
  port; the port is plan-sized work, and a TAA upscaler of our own is the fallback.
- The view generalisation from the VR-readiness decision: the marcher takes a list of views,
  each an origin, a basis and four tangent half-angles (left, right, up, down), and every stage
  that keeps history (accumulation, denoiser, upscaler) keeps it per view. On a flat screen the
  list has one symmetric entry and nothing costs more. This lands in the lighting plan because
  that plan rewrites the marcher's parameter block and creates the history buffers; doing it
  later would touch every stage twice.
- A per-source switch on feeding the probes (the owner, Plan 0029 Phase 11, 2026-10-22):
  "leave indirect light only for certain sources, like fire on stick or fire in dungeon - and
  for simple lights it should be off". A flag per light sample (the headlamp, later lights) and
  per emissive material on whether it feeds the probe rays, on Plan 0029's per-material probe
  emission row; not yet planned.
- Static emissive light that holds still (the owner, after Plan 0040's second session,
  2026-10-27): with the lamp off near a vein, wall patches step on one by one and flicker.
  Plan 0047 closed it for a still camera (v0.36.0); the motion faults go to Plan 0051.
- The probe rays' direct light without the firefly clamp's bias (Plan 0047's step C,
  2026-10-28): the clamp cuts the probe rays' direct light about 8.5 % low in the furnace.
  Plan 0048 (approved 2026-10-28, ADR-0037 proposed) measures probe-only schemes against pi,
  keeps the winner and today's clamp, and returns the furnace test to pi. The order is Plan
  0051, Plan 0056 (the aliasing spike) from the verdict, the verdict plan, Plans 0044 and 0045, Plan 0048 if it stands, then M10 (amended
  2026-11-03, owner): 0048 holds whatever settle, dot and shimmer tests the verdict plan asserts.
  The verdict plan is Plan 0057 (ADR-0043, 2026-11-04); under it 0048 is moot and was dropped (owner,
  2026-11-04).
- Indirect light that settles fast, light that holds still in flight, and young pixels
  without dots (the owner at Plan 0047's windowed check, 2026-10-28 and 2026-10-29): seconds
  of settling after a fly-in, a lamp toggle or a dig, bright dots after a fast turn or a dig,
  and shimmer during ordinary flight. Plan 0049 measured them on a spike and found the light
  never settles at a still camera; the owner dropped it on 2026-11-03, its readings kept in the
  plan under `done/`. The rule of 2026-10-29 stands: every other plan stays parked until the
  owner accepts the light. **Plan 0051** closed 2026-11-04 (v0.41.0): the owner's window picked
  the world-space emissive table keyed by cube face with no indirect gather, and the probes
  shrink to a lamp-bounce channel. **ADR-0043** and **Plan 0057** (closed 2026-11-05, v0.43.0)
  built it: the table as the only emissive store, faces sampled and guarded in world space, the
  lamp channel; Plan 0056 reads the dots that no arm removed beside it and hands over their class.
  [Plan 0126](plans/done/0126-the-caves-ore-at-several-brightnesses-a-few-veins-as-beacons.md)
  (closed 2026-12-03, v0.94.0; `apps/` only, no milestone of its own) gave the testbed cave's
  ore three brightnesses per vein, a rare beacon among them, lit by the same store and bloom.
  [Plan 0165](plans/done/0165-fresh-hole-dig-landing-and-bake-parity.md) (**closed 2026-12-20**;
  no new ADR, `+0` knobs) eliminated `fresh_hole` scene B dig 5's `D+3` white-ring flash via
  whole-dig ring-1 splitting, `held_whole` summary clearing, vertical-face azimuth shift and
  cross-border `up` borrowing, closed chunk `[2, 0, 0]` dirty-neighbour bake parity by marking
  in-flight ring-3 neighbours stale, and added per-frame device polling across shared GPU test
  steppers with causal `the_underground_eye_streamed` sky-gating coverage, turning the weekly
  soak 100% green.
- **Headless proof:** irradiance in a closed test box matches an analytic value within a stated
  tolerance; a carve invalidates exactly the touched history region.
- **Visible proof:** golden images of a dark cave with one emissive vein, before and after a
  carve, with a stated SSIM floor against the reference.
- **Budgets:** the full frame at 1080p output on the dev box's two adapters (`nfr.md` §1); the
  floor is a projection from them.
- **ADRs expected:** denoiser family; upscaler choice. Surface representation: ADR-0011; its
  streamed footprint: ADR-0012 (final, surface-only); until then the pressure rule's radius.

### M3: Collision, character controller, coarse grids (Plan 0004; done 2026-10-17)

Plan 0004 closed 2026-10-17 (v0.5.0): `svet-sim` sweeps a vertical cylinder (ADR-0005, not a
capsule) and drives a controller with step, slide, fall, jump and ledge climb, pinned by a
course hash; `svet-world` keeps the coarse grid and walkable map from edit results; the
fly-through walks on the bounded level and the owner drove it by hand. Open: the sweep cost
(`nfr.md` section 8, awaiting the owner's call) and wiring the grid to the streamer; Plan
0004's Followups list them. Plan 0016 (closed 2026-10-18, v0.13.0) added depenetration to the
controller (ADR-0005's Outcome addendum). Plan 0009 (collapse) is unblocked.


- `svet-sim`: capsule sweeps against bricks (the raycast stays in `svet-world`, which owns all
  primitive queries); a character controller with steps, slopes and climbing out of holes;
  shape queries for tool reach.
- `svet-world`: a one-cell-per-brick (0.8 m) occupancy and dominant-material grid, updated
  incrementally from touched chunks; region change notifications; walkable-space extraction.
- **Headless proof:** a capsule walking a known course ends where the fixture says; a carve
  under its feet changes the coarse grid cell and emits one notification.
- **Visible proof:** walking instead of flying in the fly-through.

### M4: Spatial audio (Plans 0006, v0.12.0, and 0020, v0.24.0, done)

- `svet-audio`: output through `cpal`, a mixer, HRTF spatialization, occlusion and transmission
  by ray probes through the material table's acoustic triple, early reflections from ray probes,
  hooks for material-driven synthesis. Separate from any gameplay noise model, which a game
  builds on M3's coarse grid.
- **Headless proof:** a source behind 5 m of a material with known transmission arrives at the
  listener attenuated by the table's value; an open corridor yields a reflection at the expected
  delay.
- **Visible proof:** a knock in the fly-through sounds different behind thin and thick walls.
- **ADRs expected:** HRTF source and audio thread model (ADR-0006); the late tail's synthesis
  and its parameter source (ADR-0015).
- **Second slice (Plan 0020):** a late tail whose decay time and level follow the room the
  listener sees (a ray fan, Eyring), early echoes heard from their wall's direction, taps that
  glide instead of swapping (the moving-listener clicks), and a streamed voice so a microphone
  can be heard echoing in the cave. Headless proof: three closed cubes of 4, 12 and 36 m give
  Schroeder-measured decay times within 20 percent of 0.75, 2.26 and 6.77 s and in that order.
  Heard proof: the owner's `--room` checks and the cave walk. Closed 2026-10-21 (v0.24.0): the
  physical levels lost to the ear, so echo and tail levels follow listening-fitted curves of the
  room's mean free path and a room change hands the tail to a second network (ADR-0021).

### M5: Simulation split and the logic component (done: Plans 0007, v0.10.0, and 0011, v0.11.0)

Plan 0007 closed 2026-10-17 (v0.10.0): `svet-net` (byte channel, server tick, shared and
owned clients with desync detection), `svet-world`'s op and input logs, log file and wire, and
the fly-through's digs, fills and bench through a server, saved and replayed under `--level`
(ADR-0007, accepted). Plan 0018 (closed 2026-10-20, v0.15.0) completed the split for
every op: stamp, drop and remove are op kinds 2 to 4 through `submit`, the log, `Host::apply`
and the owned client's check. A stamp names its prefab by content id and a save carries the
prefabs it names (ADR-0014, `LOG_FORMAT` 2). The server keeps a coarse grid and answers
`Host::unsupported`, and the fly-through's `P` and collapse run in `DigLogic`, saved and
replayed. Plan 0016 (closed 2026-10-18, v0.13.0) replaced fail-stop with a capped
restart from the seed (ADR-0010's Outcome addendum).
Plan 0019 (closed 2026-10-20, v0.16.0) bounded and metered host-call work: `svet-world`
refuses out-of-range shapes, rays, box queries and region lists per world (`WorldLimits`,
`EditError::OutOfRange`), and the host charges each import's work to the tick's fuel at
`WorkRates`, list arguments by their bytes before any host work (ADR-0010's second Outcome
addendum).

Plan 0011 closed 2026-10-17 (v0.11.0): `svet-script-wasm` hosts a logic component under
deterministic WASI (clocks fixed to the tick, always-ready timers, seeded entropy), fuel per
call and a total memory cap, and stops a logic after its first failed call (ADR-0010,
accepted). The fly-through's dig logic (`flythrough-logic`) runs natively or, with
`--features wasm` and `--logic wasm`, as a component, to the same hash. Followups from the
close: bounded or metered host-call work, with `svet-world` range checks on shapes (done in
Plan 0019); a component
hash and the `WasmConfig` in the log header; batched query imports; a per-call measurement of
a cheap query.


- An authoritative world plus op and input logs on the server side; clients send inputs, a
  `Logic` behind a trait decides the edits through a `Host` handle; a client mirror fed by
  ops over an in-memory channel, sharing the world in solo; replay from seed plus ops, or
  re-simulation from seed plus inputs (ADR-0007, ADR-0010).
- `svet-script-wasm`: a `wasmtime` host implementing `Logic` for a component built from the
  same crate as the native logic, with deterministic configuration (canonical NaNs, clocks
  and entropy from the tick, fuel per tick, a memory cap).
- Deferred: a Lua host for client-side scripts, until a consumer asks. Follow-ups named by
  the plans: the level-layout format the logic produces and the generator consumes; entity
  snapshots across the boundary (with M6); the server owning streaming focus points.
- **Headless proof:** a replayed log reproduces the world hash; the native and component
  builds of one logic produce byte-equal op logs on both CI arms.
- **ADRs:** ADR-0007 (log, channel, client modes) and ADR-0010 (logic as a component), both
  accepted at their plans' closes.

### M6: Entities as voxel models (in progress)

- `svet-assets`: `.vox` import with material mapping. Done in Plan 0008 (v0.6.0).
- `svet-render`: instanced voxel volumes with transforms traced in the same pipeline (a small
  top-level structure of AABBs walked in compute), rigid-part rigs, consistent lighting and
  shadows, emissive entities. Plan 0024's temporal pass reprojects by hit position, so a
  moving entity ghosts until this milestone's entities write motion vectors into it.
- **Visible proof:** a golden image of an animated model casting a shadow on the world.
- Squash and stretch: a scale per axis per part in the pose and the clips, so a slime reads
  soft without a soft body (Plan 0082, approved 2026-11-16; ADR-0064). See-through
  jelly and true soft bodies stay out (`docs/backlog.md`).
- Modes of one entity: variants declared in the `.rig` (a part hidden, a volume swapped, a
  material remapped) picked per instance and honoured by the query; a one-shot clip that
  holds; a posed entity baked onto the world grid and stamped through the op log, so a corpse
  is part of the map (Plan 0085, approved 2026-11-16; ADR-0068, ADR-0069).
  Per-entity voxel damage stays out (`docs/backlog.md`).
- Smooth spider crawl support surface:
  [Plan 0162](plans/done/0162-smooth-spider-crawl-support-surface.md) (**closed 2026-12-20**; no new
  ADR, `+0` knobs): deterministic Q14 fixed-point support easing in `svet_sim::SurfaceMover`
  across 1–2 voxel terrain risers with zero floats and zero solid-voxel penetration, eliminating
  dwell/reversal stalls on 1-in-3 staircases and outdoor hills while cutting peak single-tick
  normal snaps by `96.8 %` and vertical jerk by `65–94 %` (`0.662 us` flat / `1.104 us` cube
  edge, `<= 20 us` NFR §8), verified monotonic across `50/60/120 Hz` `DisplayPose::between` and
  approved by eye on outdoor hills.
- Rigs over 16 parts and entity sockets:
  [Plan 0163](plans/done/0163-rigs-over-16-parts-and-entity-sockets.md) (**closed 2026-12-20**;
  ADR-0123 accepted, Outcome): `MAX_PARTS` raised from `16` to `32` via conservative per-part
  world-AABB slab culling in `EntitySet::raycast` and `entity.wgsl` (quantized into existing
  instance words `29..32`, `+0 B` VRAM), and acyclic fixed-point entity-to-part sockets
  (`Socket { parent, part, local }`, depth `<= 4`) in `EntitySet` with GPU hits, outlines and
  sun shadows following animated parent limbs automatically.
- **ADRs:** ADR-0050 (entity representation; accepted at Plan 0062's close, with an Outcome), ADR-0051 (rigs and clips; accepted at Plan 0063's close, with an Outcome), ADR-0062 (surface locomotion as a kinematic sphere in `svet-sim`; accepted at Plan 0079's close, with an Outcome); ADR-0123 (per-part leaf culling, `MAX_PARTS = 32` and entity sockets; accepted at Plan 0163's close, with an Outcome); ADR-0064 (a part's scale and its children) with Plan 0082; ADR-0068 (variants as recipes) and ADR-0069 (the bake and the stamp) with Plan 0085.

### M7: Tooling (in progress)

- Prefab stamping with rotation and masks; debug views (material ids, acoustic properties,
  coarse grids, flags); an in-app profiler overlay with GPU timestamps; a benchmark lane
  (`criterion` for CPU, timestamp queries for GPU) with readings committed per named machine.
- The profiler across passes and threads: Plan 0091 (**closed 2026-12-01, v0.86.0**; ADR-0077 accepted, ADR-0099 accepted):
  `profiling` facade scopes in `svet-render` and the apps, none in `svet-world`,
  collected by puffin only under the fly-through's `profiler` feature; a dump as a Chrome trace,
  a text tree and `run.json`'s `scopes_top` with a ranking script for agents; the GPU passes as
  a lane; budget scopes that count overruns against `docs/nfr.md`'s lines; allocation counting;
  the HUD's frame ticker with a frozen frame. **Order (owner, 2026-11-19): after Plans 0087 and
  0089 (both closed), before Plan 0090**; `docs/plans/README.md` carries the sequence. As
  built (2026-12-01, the owner's windows): Tracy is the deep view behind `profiler-tracy`
  (ADR-0099, superseding ADR-0092), the overlay is one row over a 2 s strip with `F3` freezing on the next slow
  frame, and the puffin dump stays for agents; the guide is `docs/profiling.md`, the
  overhead readings are in `docs/nfr/02-frame-budget.md` ("The frame profiler's overhead").
- WGSL hot reload in the fly-through:
  [Plan 0092](plans/done/0092-wgsl-hot-reload-in-the-fly-through-an-mtime-poll-pipelines-rebuilt-and-the-old-ones-kept-on-an-error.md)
  (**closed 2026-12-08**, no ADR): `flythrough --watch-shaders [DIR]` polls the WGSL modules,
  `Frame::reload_shaders` rebuilds the frame passes that join a changed one inside error
  scopes, and a compile error keeps the old pipelines and shows in red on the window. The bake,
  FSR 2, sky, field and exposure pipelines are not reloaded (the plan's followup).
- The runtime stamp is op kind 2 through `Server`, logged and replayed like an edit (Plan
  0018, v0.15.0).
- Stamping at authored-building scale: a generated castle and dungeon, a 27-tile `.vox`
  scene through the importer and `StampedSource`, with its RAM and generation costs read (Plan
  0042, v0.30.0: 343 566 464 B of prefabs, about 92 % air; sparse prefab storage stays a
  followup).
- The castle rebuilt under the sun:
  [Plan 0120](plans/done/0120-the-castle-rebuilt-under-the-sun-a-gothic-church-lit-from-above-and-a-crusader-fortress.md)
  (**closed 2026-12-09**, no ADR): the generator is the library crate `apps/castle` (parts as
  boxes and integer rules on stage layers, its own material file); a Gothic church in the cave's
  hall and, on the hills under `--source outdoor --castle`, inside a crusader fortress stamped
  over a banked clear; the tester's `castle-sun` scene (far-field coarse path, shared `Turned`
  prefabs and church-interior tour shipped in Plan 0160 under M10). Its light findings are engine work in
  the backlog ("Root light fixes after the castle's window").
- Anything from a `.vox`
  ([Plan 0083](plans/done/0083-anything-from-a-vox-palette-materials-a-material-file-and-large-scenes-stamped-into-the-world.md),
  closed 2026-11-19, v0.66.0; ADR-0065 and ADR-0066 accepted): every palette entry a material
  row and the material table a text file; prefabs stored as bricks and a stamp past the
  residency sphere kept as a placement the world finishes as chunks arrive; layers, hidden
  nodes, mirrors and an integer scale from the scene graph; a Structures page in the
  fly-through. Open: staged structures as logged stamps with a write policy and a region,
  revealed over ticks and demolished (Plan 0084, approved; ADR-0067, proposed).
- Test tiers for the gate every lane runs: `quick` (CPU only, no perf lock) after every dev
  phase, `gpu` under the lock for render phases, `gate` (everything but the soak list) at a
  plan's tip, its close and in CI, `soak` weekly and on request, `full` only when the owner
  asks (re-cut 2026-11-03), kept true by `scripts/check-test-tiers.mjs` (Plan 0043, v0.29.1). The soak
  line is 10 s on lavapipe, and a phase runs only the `gpu_*` binaries it names
  (`test-changed.mjs --binaries`; Plan 0066, 2026-11-11). No GPU test passes by skipping:
  `test-changed.mjs` sets `SVET_REQUIRE_SOFTWARE_ADAPTER=1` for every tier that opens a device,
  and the tests that spawn the fly-through ask for lavapipe before the spawn; the CPU tests that
  timed out under load share a fixture cached under `target/test-fixtures/`, keyed by its
  sources and parameters
  ([Plan 0128](plans/done/0128-the-gate-tiers-slowest-tests-read-quiet-cut-by-shared-fixtures-or-soak-marked-and-no-gpu-test-passes-by-skipping.md),
  closed 2026-12-04, v0.95.0).
- Gate and test-build speed
  ([Plan 0147](plans/done/0147-gate-and-test-build-speed.md), closed 2026-12-18, no ADR):
  `wgpu::PipelineCache` enabled on `DeviceType::Cpu` and keyed per `wgpu::Device`, startup
  compute pipelines cut from 13 to 6 via lazy `OnceLock` init on default-off passes/`FarField`/`FarSun`,
  all 5 RTX test failures fixed, `apps/flythrough/tests/support/` compiled once as
  `flythrough::test_support`, Linux `clang` + `mold` in `.cargo/config.toml` matching
  `lane-run.sh`, `apps/editor` moved out of `default-members`, `heavy-cpu` moved to
  `[profile.default]`, Cargo target filtering / conditional `wasm` clippy / strict `--binaries` /
  tip-only `sole` in `scripts/test-changed.mjs`, `scripts/lane.sh` + `scripts/close-plan.mjs`,
  and hardened tier/budget/determinism/surface gates.
- Headless, Wasm, audio, sim and shell safety fixes
  ([Plan 0148](plans/done/0148-headless-wasm-audio-sim-and-shell-fixes.md), closed 2026-12-18, no ADR):
  pending stamps peek into `Tier::LodOnly` mips and patch far-field clip overlays on `Full`
  promotion, `solid_gradient` and collapse ops enforce unclamped `i64`/`CellCoord` bounds and
  local lattice `assert!`s, Wasm `host::apply` pre-charges op fuel before mutation, `Server::tick`
  caps per-client/per-tick input bytes and `resimulate` rejects duplicate boundaries and trailing
  unemitted ops, `VoxScene::load` builds sparse prefabs with `i64` bounds and `Rig`/`MaterialFile`
  caps, `svet-audio` guards `Hrtf::nearest`/FDN against non-finite floats and replaces turning
  `cos()` with `CROSSFADE_256`, `svet-sim`/`svet-entity` bound sweeps/raycasts, clear parapet lips,
  filter wall grazes and creases and reuse `SurfaceMover` `Boxes` and `SmoothCache`, and
  `svet-app`/`svet-editor`/`flythrough` fix focus, minimized reconfigures, release delivery,
  phase-locked `Pacing::Cap`, empty `files` clearing, scientific notation and `setup.rs` `Result`
  returns.
- World generation and audio SIMD throughput
  ([Plan 0150](plans/done/0150-world-generation-and-audio-simd-throughput.md), closed 2026-12-18, no ADR):
  `Ruins` gains level-0 `canyon.band` early-outs on `Bounded::chunk`/`halo` and `RuinsSource::halo`,
  thread-local `Halo` pooling (`decorate/halo.rs`), a 16-entry per-worker `SiteCache`, Z-culled
  drape laying in `PlantedSource`, and `SITE_OFFSETS` on `Moss`/`Stain` (cutting overgrown canyon
  residency 2.1x-2.5x bit-identically); `StampedSource` indexes placements in a flat AABB BVH so
  disjoint `halo`, `column`, `coarse_chunk` and `coarse_halo` delegate straight to `base`;
  `--woods sizes` pre-builds species crown clusters in parallel and tiles `levels_tiled` over
  non-cubic bounds stopping at depth `n` (5.53x faster, `611.5 ms` on 4 threads); `ChunkMips`
  short-circuits uniform chunks and packs on the stack with zero `Box` allocations; `apps/castle`
  flattens `tile_voxels` into CSR and skips unused `.vox` encode/parse on default `--castle`
  startup; and `svet-audio` tiles 8-frame dual-ear SIMD HRTF convolution with two-slice echo rings
  (`375.99 us` static / `633.88 us` turning for 32 voices, both under §9's 0.6 / 1.0 ms proposals
  even while CPU-capped at 3.30 GHz; uncapped re-read owed).
- The interface is one editor window: `svet-editor`, egui panels around the fly-through's run
  in one process, the line protocol as the agents' way in
  ([Plan 0138](plans/done/0138-one-editor-window-around-the-fly-through.md), closed
  2026-12-12, ADR-0115). It replaces Plan 0118's separate inspector (abandoned after the
  owner's window 0118a) and cuts Plan 0073 to its settings file. The bare fly-through keeps
  its `Tab` menu and `F2` pages for testers and runs without the editor.
- Editor idle throttle, `egui` GPU timing, warm rehearsals and worldgen overlays
  ([Plan 0164](plans/done/0164-editor-idle-throttle-and-worldgen-overlays.md), closed 2026-12-20, no
  ADR): `svet-app::shell::plan_redraw` and `InspectApp::is_settled` throttle a settled
  `svet-editor` to a `1 Hz` `ControlFlow::WaitUntil` heartbeat (allowing settled coarse tiers in
  `Run::is_settled` while waking immediately on input or inspect), `egui-wgpu`'s pass is timed
  with `PassTimer` (`0.039 ms` p50 GPU on RTX Floor 1080p `ruins`, loaded/capped indicative),
  `scripts/rehearse-window.mjs` primes driver pipelines once with `--pre-roll near` and composes
  A/B split sheets without re-booting, and `svet-editor` adds a `svet-inspect` `contour` top-down
  elevation map and draggable A/B vertical split while staying `flythrough`-free under
  `--no-default-features`. Phase 4's three UX findings (splitter focus hijack, embedded engine
  `Tab` menu, duplicate HUDs) carry forward to Plan 0169.
- Editor smoothness, viewport focus, embedded HUD suppression and inspector widgets
  ([Plan 0169](plans/done/0169-editor-smoothness-rmb-focus-hud-and-inspector.md), closed 2026-12-20,
  ADR-0124 accepted with Outcome): `svet-editor` defaults active frames to `Pacing::Compositor`
  (with a `~30 Hz` unfocused `!settled` Wayland fallback and `1 Hz` settled idle sleep), starts
  with `Cursor::Free` and immediate event-time cursor grab/release, UV-crops the held offscreen
  scene target during splitter drags until mouse-up, suppresses `Flythrough`'s bitmap HUD via
  `InspectApp::set_embedded(true)` in favour of `egui` pills and pure `F11` maximized lock, gates
  `Model::refresh` on host `state_generation()`, and upgrades the Inspector and Scene Hierarchy to
  `egui::Slider`/`DragValue`, `ComboBox` choices, entity/structure pickers and live instance focus
  nodes (`+0.50 ms` egui CPU scopes and `0.042 ms` p50 `egui` GPU `PassTimer` on RTX Floor 1080p
  `ruins`, loaded indicative). Five placement UX tweaks hand forward to Plan 0170.
- Live `.vox` import, runtime material expansion and 3D ghost placement
  ([Plan 0170](plans/done/0170-live-vox-import-and-3d-ghost-placement.md), closed 2026-12-20, ADR-0125
  accepted with Outcome): `WorldWriter::append_materials` appends runtime palette rows up to
  `MAX_MATERIALS = 4096` (`LogFile` format `4`, `256 KiB` pre-allocated `GpuWorld` material slab,
  zero buffer reallocation or bind-group rebuilds); `import\t<path>[\tcopy]`, `File -> Import
  .vox...` (`egui` browser + `.vox` metadata preview), OS drag-and-drop and Project-tab `.vox`
  clicks import live without reloading the world (`1.44 ms` import on RTX 3080 debug build); shared
  semi-transparent 3D ghosts, screen-consistent hairline wireframe bounding boxes (12-edge `<= 64`
  and 8-corner `> 64`), red carve silhouettes, and live 3D wall light previews (Analytic point
  light + stamped Emissive voxel lamp) run identically in `svet-editor` and bare `flythrough`,
  with the 5 folded Plan `0169` placement UX tweaks shipped behind `Roles::placement`.
- In-editor performance `Profiler` tab and `profiler-tracy` parity
  ([Plan 0171](plans/done/0171-in-editor-performance-profiler-tab-and-tracy-support.md), closed
  2026-12-21, ADR-0126 accepted with Outcome): `svet_runtime::profiler` exports typed
  `ProfilerFrame`/`ProfilerSnapshot`/`GpuPassSample`/`ProfilerControl` shapes in every build,
  fed by `InspectApp::profiler_snapshot` with zero ASCII serialization (`0` polls when closed or
  open-and-idle); `svet-editor` adds `profiler-tracy` feature parity (mutually exclusive with
  `profiler`) and a `Profiler` dock tab (reached from the dock or top-right FPS/GPU pill) with
  `Record`/`Stop` and `Arm > 16.7 ms` capture (bypassing `1 Hz` idle throttle and skipping wake
  transitions), `3,600`-frame session accumulation (`480` full-scope frames) with horizontal
  scrubber and `<<`/`>>` jumps, automatic wall/alloc abnormal-frame flagging (`Prev`/`Next
  Spike`), a draggable splitter between the pan/zoom `Main`/`svet bake`/`gpu`/`gpu bake`
  mini-timeline + per-pass GPU bars (including `gpu:egui`) and collapsible/sortable scope table
  (`file:line`, `% Parent`, `[cp]` copy), and one-click `trace.json` + `tree.txt` export (`+0`
  knobs; `+0.291 ms` open CPU p50 on RTX 3080 Laptop ABBA, loaded indicative).
- Root `README.md` showcase redesign and post-polish `shots.json` gallery refresh
  ([Plan 0157](plans/done/0157-readme-redesign-and-post-polish-still-refresh.md), closed
  2026-12-21, no ADR): re-shot and calibrated all 15 `docs/images/*.webp` stills and loops on
  RTX 3080 Laptop past far-field and light-queue settle (including `hills-sunset`, `castle-apse`,
  `castle-portal`, outdoor `spider-walk`, `walker-walk`, and post-`0159`/`0176` refresh; `15/15`
  `shoot-images.mjs --check` ok, `0` unjudged, `castle-candles` tolerance `0`, `hall` `0.001`),
  and rewrote root `README.md` on the Bonsai/Voxelize showcase layout ahead of `v0.99.0` (`+0`
  knobs; `1,512,300 B` total WebP assets, `1,391,990 B` embedded in `README.md`).
- Video showcase offline path takes (`--take DIR`) and narration script
  ([Plan 0146](plans/done/0146-a-video-showcase-offline-path-takes.md), closed 2026-12-22,
  [ADR-0120](adrs/0120-a-video-take-is-a-headless-path-run-with-every-frame-settled.md) accepted):
  `flythrough` adds `--take DIR` (`+1` flag, `170/175`; exact `n / 60` s path sampling over
  `0..=round(d * 60)`, per-frame streaming/far-field/light-queue settle with fade retirement and
  `border_blocked_quiet`, frame-0 `AutoExposure` seeding on settled headless starts, and
  `run.json` schema-3 `take` residency hashes; `121/121` identical residency and `0.000000`
  cell share across repeated RTX runs), splits showcase `TAKES` (`9` paths) into
  `path/{mod,takes}.rs` guarded by `every_take_flies_in_air` and
  `entities_hills_spider_walks_unclipped`, adds `kind: "take"` entries to `docs/images/shots.json`
  (`scripts/shoot-images.mjs --takes`), `--audio` AAC capture to `scripts/record-screen.sh`, and
  `--walk` / `--source ruins|castle` to `examples/clip.rs`; drafted and cited the 312 s
  [`docs/showcase-script.md`](showcase-script.md) and rendered all 9 `3840x2160` `Rich` takes,
  the `walker.rig` castle-avenue walk clip (dual 1080p60 + 4K60 MP4s), and headless `seg3/4/5`
  clips into `~/Work/svet-showcase/2026-12-22/` (`+0` lines in `crates/`).
- Settings split and expired-arm removal
  ([Plan 0158](plans/done/0158-settings-split-and-expired-arm-removal.md), closed 2026-12-23, no
  ADR): retired `EntityLight::Own` (root exports `72 -> 71`), `HistoryKill::Gradient`
  (`gradient.wgsl`, `P_GRADIENT`, `FRAME_PASSES` `27 -> 26`, `Targets::strata` `-819,840 B` at
  `1280x720`), `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Face`, `LightWeights::Normal`,
  `YoungFilter::Edges`, seven off-default `lighting.*` debug rows (`light_history_far`,
  `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait`), four
  non-consumer `RenderSettings::FIELDS` rows (`build.entity_pool_bytes`, `lod.forced_level`,
  `probe_axis`, `metering`; moved to `svet_render::debug` / `NOT_SETTINGS`), eight CLI flags,
  and `flythrough::default_lighting()`, unifying `Lighting::default()` with `Profile::Floor`
  while keeping `Frame::new`'s neutral start and `EntitySunShadow::Off`, `WaterReflection::Off`
  and `Profile::Performance` intact (`-8` flags, `-18` settings rows, `-14` `Lighting` fields,
  `-1,683` net lines; unblocks Plan `0073`).

### M8: Volumetrics, full-stack physics and debris (initial collapse & physics Slice 1 shipped; slices 2–6 and volumetrics open)

- Dust, fog, mist and smoke as a separate coarse volume (a froxel grid or a per-brick density
  grid, marched at half resolution with a fixed step count and composited over the opaque
  hit; owner's call, 2026-10-17), never as voxels in the brick map; short-lived particle
  debris from edits. Translucent solids (glass, water, lava) are voxels of a translucent
  material class instead, composited by Plan 0015's bounded walk.
- **Support query** in `svet-world`: after an edit, the set of coarse-grid cells (0.8 m, from
  M3) that are solid but no longer connected to the anchor (the indestructible shell, the
  world boundary, or an explicit anchor set the game supplies). A capped flood (ADR-0008)
  from the edit's changed cells over load-bearing cells, integer, deterministic and holding
  nothing between calls, so a server tick can run it after every carve. Returns regions as
  cell sets with their voxel counts per material, the same shape as an edit result. Shipped
  in Plan 0009.
- **Collapse ops**: translate a region's voxels straight down in place, as one rigid piece,
  by the integer air gap under its columns (at most a per-call maximum, so a per-tick call is
  an animated fall). Translation only, no rotation, so the move is lossless and the outcome is
  bit-identical on both CI arms. A second op removes an unsupported region outright and fills
  the cells below with a rubble material. The game picks one per region from the support
  query's answer. Both are ordinary ops: they return per-material counts and the touched
  region, and replicate through M5's log as op kinds 3 and 4. Shipped in Plan 0009 as
  `World::drop_region` and `World::remove_region`, and logged since Plan 0018 (v0.15.0), where
  the logic asks `Host::unsupported` and issues the drops or removals. Since Plan 0022
  (v0.22.0, ADR-0016) a drop takes a yield threshold (`World::drop_region_through`, op kind 5):
  it passes through and crushes the non-indestructible voxels of cells under the query's
  `solid_min`, so a region the query detaches falls instead of wedging on a sliver, and
  `World::pile_rubble` (op kind 6) puts the crushed volume back as rubble on the landed piece.
- **Full-stack engine physics (revised 2026-12-19, [ADR-0127](adrs/0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) accepted 2026-12-21, superseding draft [ADR-0098](adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md)):** staged across six slices; Slice 1 shipped in [Plan 0172](plans/done/0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md) (closed 2026-12-21: `svet-physics` fixed-point compound brick-box solver, persistent 4-point SAT manifolds, warm-started Sequential Impulses, island sleeping, `Prop` off-grid sleeping vs `Debris` 128-body LRU grid settle, voxel-level split-brick `Op::Detach`, and `512`-body / `2048`-part sparse `EntityMirror`; `1.245 ms` for 64 active colliding bodies, `2.46 ns` for 128 sleeping), followed by slices 2–6 in [`backlog/world-and-streaming.md`](backlog/world-and-streaming.md) (local-space `Prop` carving, seeded impact fracture and WGSL compute micro-rubble; material tensile/shear structural overhang stress and voxel-fine `Detach`; two-way `svet-sim` character pushing/riding/carrying and swept CCD projectiles; hinges, sliders, ropes and `svet-entity` ragdolls; and [ADR-0094](adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) cellular powders/liquids/reactions coupled with rigid-body buoyancy). Replaces the old client-side `rapier` cosmetic-body sketch and connectivity-only collapse as the engine's physics model while keeping `Op::Drop` on the wire for existing saves.
- **Headless proof:** carving the single pillar under a 3 × 3 cell slab returns that slab as
  one unsupported region with its exact material counts; the drop op lands it on the floor
  with every voxel in place and the same hash on both CI arms (Plan 0009), and under Plan 0172
  compound rigid bodies tumble down voxel slopes, stack without toppling, sleep at `0` active
  islands and replay bit-identically across `svet_net::mem_pair()` and `LogFile`.
- **ADRs expected:** ADR-0008 (accepted at Plan 0009's close); ADR-0094 (proposed, cellular
  voxel dynamics); ADR-0127 (accepted 2026-12-21 at Plan 0172's close, full-stack three-tier engine
  physics, superseding draft ADR-0098).

### M9: Networking

- `svet-net`: a QUIC listen server (`quinn`), prediction and reconciliation for local edits,
  entity replication with interest management, late join by seed plus compressed op log,
  positional voice as an audio source through M4's occlusion.
- **ADRs expected:** transport; voice codec.

### M10: Outdoors (in progress)

The open-sky half of the "Floor, profiles and scene scale" decision, as general engine
mechanisms: the first consumer is underground, so nothing here is on its P0 list, and terrain
stays the game's `WorldSource` (the fly-through gets an outdoor source with a cave mouth to
show it). Owner's interview, 2026-10-22: outdoors is a general capability, the view reaches
about 1 km, liquids render first and flow later, and the sky and weather are fully dynamic but
set by the game, never by a wall clock in the engine.

**Order:** `docs/plans/README.md`'s Sequence holds it. The plans this milestone waited on are
closed: the render profiles
([Plan 0069](plans/done/0069-render-settings-one-surface-an-apply-class-per-field-and-named-quality-profiles.md),
2026-11-17, v0.60.0, ADR-0055: one settings surface, an apply class per field and the named
profiles that hold M10 against the budget), the menu (Plan 0080, 2026-11-17, v0.62.0,
ADR-0061), the `own` upscaler's removal (Plan 0102, 2026-11-25, v0.74.0, ADR-0086), the
consumer's path (Plan 0071, 2026-12-03, v0.92.0: `docs/consumer-guide.md`), the API surface
(Plan 0125, 2026-12-03, v0.93.0, ADR-0105: a consumer root per crate, American identifiers,
the render objects holding their device), the world's writer and a change cursor per reader
(Plan 0132, 2026-12-05, ADR-0106) and `svet-runtime` (Plan 0129, 2026-12-05, ADR-0107: the
run-time policy as parts a game calls from its own loop). Plan 0073 (the settings file) is
open and does not hold M10. The milestone's plans of 2026-10-22 were rewritten on 2026-11-10
against the baked store: no probe or store term takes sun or sky light.

- **Sun and sky** ([Plan 0032](plans/done/0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md),
  closed 2026-11-17, v0.61.0; ADR-0026 and ADR-0027 accepted with Outcomes): Hillaire's atmosphere LUTs built on the GPU,
  a time of day the game sets, the sun or moon as one dedicated directional sample with a
  per-pixel shadow ray in the light pass, sky light from a sky ray; both land in Plan 0058's
  direct target, with no probe or store term and no sunlight bounce (redesigned 2026-11-10).
  Auto exposure. After Plan 0058 and the render-profile plan. Its testbed trees are prefabs
  stamped at generation time (amended 2026-11-16, owner). Its Phase 9 window (2026-11-17)
  picked the defaults and reversed "an absent chunk is solid": unknown is lit (ADR-0027's
  Outcome).
- **Still outdoor light** ([Plan 0086](plans/done/0086-still-outdoor-light-baked-sky-visibility-a-long-history-solid-canopy-shadows-and-stair-history.md),
  closed 2026-11-19, v0.67.0; ADR-0070 accepted with an Outcome): a sky visibility baked per
  brick direction into the per-chunk store and coloured by the sky at read, a sky ray that has
  reached the sky only above its column's top (the column map), the sky ray only where the
  bake is stale on a running mean with a firefly clamp and a seed from the record, the key
  light's visibility on the same pair at its own cap, a canopy that shadows as its brick (the
  default `voxel`; `brick` and `absorb` settings), history kept across a stair in the far-normal
  regime, the exposure anchored to the sky, a chunk an edit fills from air baked as a dig, and
  a penumbra spike kept as a setting. Four owner windows picked the defaults. What it left
  (the canopy's grain at rest, the dig's hole band, the tunnel's far end, the cave's seal
  clause, the light pass's compile cost, three Phase 5 readings that regressed) is Plan 0094's.
- **The light's transitions** ([Plan 0094](plans/done/0094-light-transitions-the-key-means-age-the-no-ray-prior-and-its-fades-the-hole-band-and-the-castle-fill-in.md),
  closed 2026-11-20, v0.68.0; ADR-0070 gains an Outcome, ADR-0076's rules 3 and 5 built and
  rule 6 added while it stays proposed with Plan 0090): the key mean keeps its age at a still camera, a
  face with no record reads its own chunk's summary or casts the ray seeded from the column,
  one 16-frame fade for every no-ray value change, the exposure moves at 3.75 EV/s, its
  ceiling follows the sky in view and the sky anchor never lifts it over `max` (the night at
  +2 EV), the default-off light arms out of the default pipeline; the tunnel's rim band and
  the cave's seal clause back as tests. Three owner windows (94a to 94c). The hole's floor, the
  dig's first frames and the motion wobble stay open (the backlog, Plan 0095).
- **A calm key light in motion** ([Plan 0095](plans/done/0095-a-calm-key-light-in-motion-the-column-maps-horizon-at-the-far-the-baked-record-where-it-lands-a-deterministic-penumbra-near-no-pre-roll.md),
  closed 2026-11-21, v0.69.0; ADR-0079 accepted with an Outcome): the key light's estimate
  carries no screen history: the far reads the record baked per brick direction where fresh,
  else the column map's horizon toward the sun, with one landing fade; the near reads the
  closest-approach penumbra of one centre ray (the fly-through's default on every adapter);
  key-only re-bakes follow a turning sun. Two owner windows (W1, W2: "overall we are much
  better than before"). Left open: the far normal's band still casts the ray at most far pixels
  (the backlog), the RENOIR's light pass at 34 ms in the forest (Plan 0096 Phase 6), the
  landings' wait (Plan 0096), the exposure in deep shade (Plan 0097).
- **The exposure's anchor by the sky around the camera** ([Plan 0097](plans/done/0097-the-exposures-anchor-by-the-sky-around-the-camera-the-floor-record-under-the-eye-a-time-constant-and-the-canopys-shade.md),
  closed 2026-11-23, v0.70.0; ADR-0081 accepted with an Outcome): the ceiling's anchor holds
  by the larger of the sky in view and the sky over the camera's floor (the baked record under
  the eye, smoothed over 1 s), so a canopy closing over the last sky pixel no longer opens the
  eye; where it releases, it opens at most a lift of 4 EV over the daylight anchor, so a
  tunnel by day stays dark and opens to `max` at night; highlight protection caps the eye
  under the brightest percent of the view. Three owner windows (97: "deep shade was better",
  97b, 97c: "1a looks great"). Left open: whether highlight protection wants its own ADR (the
  owner), the time constant's 1 s unjudged by eye, the near jumps after a stop (Plan 0098).
- **The bake queue's drain as a budget** ([Plan 0096](plans/done/0096-the-bake-queues-drain-tiers-a-drain-slice-the-step-and-the-slow-adapters-light-pass.md),
  closed 2026-11-23, v0.71.0; ADR-0080 accepted with an Outcome): a chunk with no face or
  buried with no emitter in reach gets its record without a GPU job, every other chunk bakes at
  a sample tier set by its size on screen (the far tiers from the chunks resident), and the
  slice holds a drain value while in-view work waits; the queue's step no longer grows with
  its depth and the eviction scan's stagger is gone (the owner: "no stagger"). The outdoor
  queue now lands, which it never did. **Its lines are mostly missed and disclosed:** the RTX
  lands the forest's view in 36.5 s against 10 at about 30 fps, bound by the step's CPU per
  job on the render thread (Plan 0099); the RENOIR at Portable lands in 27.1 s against 30 and
  draws 23.7 fps in a window (its march at 853 x 480, FSR 2 to 1280 x 720, stretched; the
  owner: softer, "acceptable"). Two owner windows (W96, W2: the far tiers' "shadows are
  fine"). Left open: the dig under Portable (bright spots, "grainy", not attributed), the
  record by rule at every opening and the bake's key ray at its cap (a small plan ahead of
  Plan 0099), `alloc` and the glide's `light place` (the slot words on the workers), the
  RENOIR's hit pass (the beam prepass).
- **A calm light by default** ([Plan 0098](plans/done/0098-a-calm-light-by-default-no-screen-history-smooth-sources-to-the-mid-range-and-the-fsr-2-turn.md),
  closed 2026-11-24, v0.72.0; ADR-0082 accepted with an Outcome): the light passes keep no
  screen history on any profile; the sun's shadow on a world face is the column map's horizon
  at every distance and the far normal's band is `4..8` pixels a voxel, so the image right
  after a move is the image at rest (the owner: "wobble on slopes is gone", "no grain"; light
  history on rejected at W3). The unshown key ray is not cast (the RENOIR's light pass at
  1080p 1.6 to 2.1 ms, under its line). A dig's near ring jumps the queue and lands in 1 or 2
  frames on both adapters, the hole holding a record in the store until then (window 98e: "so
  much better, not ideal but acceptable"). Five owner windows. Left open: no sun under cover,
  the noon terraces' step shadows and the coarse tier's wobble (Plan 0100, closed 2026-11-25
  with the first two still open, see the next entry); the
  distant trees under FSR 2 (the backlog, Plan 0033's re-read); the slight colour change at a
  dig's landing and the staged-records delay (the backlog); the bake step on the main thread
  (Plan 0099, closed 2026-11-26).
- **A sun fixed in the world** ([Plan 0100](plans/done/0100-a-sun-fixed-in-the-world-the-key-shadow-a-face-at-a-time-the-coarse-tier-held-still-and-sun-under-cover.md),
  closed 2026-11-25, v0.75.0; ADR-0084 accepted with an Outcome, superseding two clauses of
  ADR-0079). **The wobble it was written to remove is still there**, on sunlit faces, and no
  reading of the plan shows it; the plan closed on what the owner's window left standing. No
  default changed on any profile. The one change every build takes: a baked key ray that
  ends under its column's top is not lit (a closed cave no longer bakes sunlit). Kept as
  settings, off: `key cover ray|record` (sun under cover, a source that only adds light),
  `key at face|face-smooth`, `key horizon walk` (every cell of the column map); of these only
  `key cover ray` stands since Plan 0104's close (the next entry). Under `key
  far column` no key ray is cast at a cube face for the penumbra. Closed with no change:
  the near trunks under coarse light (no fault read or seen). Left open, to the follow-on
  plan (the backlog's "The sun's term at small faces"): the wobble, the tunnel slot's
  shimmer, the near shadow's hole, sun under cover as a default; it starts from clips the
  owner judges, then a measure that ranks what he ranked (Plan 0104, the next entry).
- **The wobble anchored to the owner's eye** ([Plan 0104](plans/done/0104-the-wobble-anchored-to-the-owners-eye-clips-he-ranks-a-measure-that-ranks-them-then-the-remedy.md),
  closed 2026-11-26, v0.77.0; no ADR, an addition to ADR-0084's Outcome). **Closed with no
  remedy, by the owner's call:** his move was rendered to five lossless clips at his window's
  size, he watched them and ranked two pairs blind, and found the defaults "almost good".
  No default, golden or image bar moved. Removed, as ADR-0084 rules for a setting the
  follow-on plan does not pick: `key cover record`, `key at`, `key horizon` (its walk shader
  and the column map's coarse rows with it); **`key cover ray` stays a setting, off on every
  profile**, as the one control for sun under cover. The wobble rigs read a baked store (one
  shared settle with a census), and the forest soak test asserts on one such store. Left
  open, in the backlog with his clips as anchors: sunlit tree crowns sparkle in motion (cause
  not shown; not shown to be the sun's shadow); the picture settles for about a second after
  a turn (read as FSR 2's history: outlines change 22.05 levels with it, 0.007 without); the
  near shadow's hole and sun under cover as a default, not taken up. No measure of the wobble
  exists: the one reading that followed his eye is provisional, on one pair.
- **The bake step off the render thread** ([Plan 0099](plans/done/0099-the-bake-step-off-the-main-thread-a-bake-thread-write-lists-and-the-in-view-drain.md),
  closed 2026-11-26, v0.76.0; ADR-0083 accepted with an Outcome, extending ADR-0017): the live
  bake queue's books and per-job CPU work run on one bake thread; the render thread applies
  its write lists in the order made (a block's words and its table word always in one list)
  and issues its submits, one a frame; an edit's frame waits for its step's lists, so a dug
  hole holds its record in the frame of the dig; the same code runs in lockstep as a setting
  (`bake_thread`, on in a window, off under `--headless` and in every profile, so tests and
  goldens are unchanged). The owner at its window: "with thread it got so much better, this
  is the way!". On the RTX 3080 Laptop at Floor the frame while the forest's view bakes is
  8.3 ms against 21.9, the render thread's bake share 0.76 to 0.80 ms p50; the RENOIR at
  Portable 24 ms against 33.7. **Missed and disclosed:** one thread feeds 0.58 to 0.61 of the
  RTX's drain slice against 0.85, and the RTX forest's view is final at 17.9 and 19.0 s
  against 10 (every chunk in view has some light at about 8 s; the hills meet at 6.5 s).
  Left open: the feed's levers and the readings not taken (the backlog), and a flash when
  digging deeper than 2 to 3 m, the same with the thread off (Plan 0105).
- **The dig's flash at depth** ([Plan 0105](plans/done/0105-the-digs-flash-at-depth-a-held-estimate-that-follows-the-holes-own-light.md),
  closed 2026-11-27, v0.80.0; ADR-0082's Outcome added to): the record a dig holds until its
  re-bake lands had a floor above black, which under an eye in the hole read +78 to +100
  display levels over a landed 0. The held estimate was a render setting,
  `Lighting::dig_estimate`, until Plan 0133 removed its `surface` arm and the row
  (2026-12-13); `depth`, the one estimate now, holds no floor, counts a ray open only where
  it reaches its base's height, holds a dig into a chunk with no light block on a record, and
  moves the dig's faces alone. The owner at his window: `surface` flashes, `depth` does not,
  the dark start "is not visible at all". **Disclosed:** a 1 m dig starts 4.5 levels under its
  settled look (accepted by eye); a dig into unbaked ground darkens 0.46 % of the ground beside
  it for two frames (seen by no one on purpose); blind, the owner read the binary of the day
  before as flashing slightly less and accepted the closing one, cause not found; the forest
  at depth is asserted by name on the RTX 3080 Laptop alone. All four are in the backlog.
- **The start on a streamed world** ([Plan 0109](plans/done/0109-a-blocked-chunk-is-checked-again-when-its-blocker-clears-the-start-on-a-streamed-world.md),
  closed 2026-11-27, v0.81.0; no ADR): the live queue skipped a chunk it found not ready for 30
  steps whatever happened to what blocked it, so every streamed start waited 25 steps or more
  for nothing. A blocked mark now names its blocker and drops when the mirror's notes name it
  changed; the switched start's pre-roll reads 5 to 10 steps against 32 to 97 (lavapipe), and
  the pre-roll waits for a near chunk's block, not for the catch-up it is owed. The owner at
  his window kept today's start: no bound, and final light before the first frame "not
  needed". **Left open** (the backlog): a due catch-up waits behind every ready first bake;
  the mirror's notes cost the render thread a whole read at a window move; the step's cost on
  a streamed start is attributed only in part.
- **The start-up readings** ([Plan 0108](plans/done/0108-the-start-up-readings-a-shorter-pre-roll-and-the-cold-pipelines-split.md),
  closed 2026-11-27, v0.82.0; no ADR): `--pre-roll full|near|off` ends the light pre-roll at
  the near chunks and leaves the coarse pass to the live queue behind the first frame. The
  owner at his window picked `near` where the world is streamed and `full` in a bounded scene
  ("better to avoid patches and wait longer"); headless runs keep `full`, so no golden moved.
  The forest's first frame comes at 1.2 to 1.9 s where it came at 6.3 to 9.0. The start-up
  pipelines build on scoped threads (`Frame::with_build_threads`): both drivers compile in
  parallel, and a cold start reads 37 s against 59 on the RTX and 12 s against 17 on the
  RENOIR at 4 threads. The 3 s to the first frame stays a proposal: the cave, the RENOIR's
  hall and every cold start miss it. **Left open** (the backlog): a census of the pipelines a
  default start needs, the default-off arms built behind the first frame, the window's start
  2.5 s behind the headless one.
- **The mirror's slot image packed on the stream workers** ([Plan 0107](plans/done/0107-the-mirrors-slot-image-packed-on-the-stream-workers.md),
  closed 2026-11-27, v0.83.0; ADR-0056's Outcome added to): the stream workers' hook makes
  each full chunk's slot words, sizes and emitter lists, and the mirror copies them for a new
  full record of a never-edited chunk; the mirror's bytes are equal whichever thread packed,
  by test. **It stayed a setting, off** at this close (`--mirror-pack workers`, `U`; since
  Plan 0111, 2026-11-28, `workers` is the default, ADR-0089): it cut the sync's p99
  by 10 to 15 % on the RTX host against the plan's 20 % bar, because a quarter to a half of
  the tail's packed bricks belong to records an image can stand for, and `alloc` still leads
  the tail (7.0 to 7.7 ms p99 against the 3.0 ms line, both arms). The thread counts come
  from one place (`ThreadPlan`), printed at the start. **Left open:** `alloc` and `light
  place` go to Plan 0111, which reads before it picks; the three conditions of a flip to
  `workers` are the backlog's "Plan 0107's leftovers".
- **The stagger in flight on streamed scenes** ([Plan 0111](plans/done/0111-the-stagger-in-flight-on-streamed-scenes-read-quiet-after-plan-0107-then-cut.md),
  closed 2026-11-28, v0.84.0; ADR-0089 accepted, ADR-0056's Outcome added to): a `slow frame:`
  block names the stage of every frame over 33.3 ms, and the remedies it attributed are cut in
  turn. The bake's notes across a window move are a delta (the shadow and the light notes);
  the mirror's sync takes a 6 ms budget a frame on the workers' slot image, both now the
  defaults, so an arriving slab lands over frames, not in one; an over-cap write list applies
  alone, in order, at a 2 MiB cap (`--apply-mib`); the sweep's evictions are spread at 256 a
  poll (`EVICT_PER_POLL`). The tester's four benchmarks in the owner's window read 0 to 2
  frames over 33 ms and none over 100 ms, the owner: "gone mostly". A hitch line now stands in
  `docs/nfr.md` section 2. **Left open** (the backlog's "Plan 0111's leftovers"): the queue
  lock under load (6g), the column map's strip flush (6h's cut), `alloc` over its line.
- **The landing fade in the light pass** ([Plan 0131](plans/done/0131-the-landing-fade-in-the-light-pass-a-landing-is-one-write-and-the-fades-stage-goes.md),
  closed 2026-12-15; ADR-0108 accepted): a baked block is written once with fade words in its head,
  and the light pass mixes it with the block it replaced, kept in the pool until the fade
  ends; the queue's `fades` stage is gone. On the quiet outdoor the bytes the bake thread
  applies fall from 3.2 to 0.26 GB a run and nothing waits behind the apply cap; the temporal
  pass costs about 0.15 ms more at rest (RTX 3080 Laptop, loaded), accepted by the owner.
- **A surface detail layer** ([Plan 0081](plans/done/0081-a-surface-detail-layer-blades-caps-and-pebbles-marched-above-styled-faces-swayed-by-wind.md),
  **dropped 2026-12-03**: the drawn blades looked bad to the owner; ADR-0063 stays proposed):
  grass, moss, strands, fungus caps, flowers, pebbles and snow tufts as a procedural shell
  marched in the hit pass, cosmetic and client-only. Vegetation is world voxels instead (Plan
  0115, and Plan 0127's spike of tall grass and flowers).
- **The target look** (drafted 2026-11-28 on Opus, the Fable second pass and the owner's
  go 2026-12-01; [ADR-0090](adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
  accepted 2026-12-01): the owner's reference is overgrown voxel ruins in canyons
  (`docs/references/local/wbk-voxel-2026/`). The floor's budget stays; each look feature gets a
  floor form and a rich form, and a fifth profile, Rich, has its own 16.6 ms on the RTX 3080
  Laptop. Cheap features first: [Plan 0112](plans/done/0112-the-rich-profile-and-the-voxels-colour-in-layers.md)
  (the Rich profile, the voxels' colour in layers; **closed 2026-12-01, v0.87.0**, ADR-0090
  accepted: speckle and drift at every profile, the AO ramp at Rich, the grain an off setting), Plan 0035's aerial perspective moved ahead
  of its clouds, [Plan 0113](plans/done/0113-overgrowth-by-shape-a-seeded-decoration-pass-over-generated-chunks.md) (closed 2026-12-01, v0.86.0)
  (overgrowth by shape, a generation pass whose rules the consumer supplies) and
  [Plan 0114](plans/done/0114-the-ruins-demo-world-canyons-a-lake-and-overgrown-ruins-in-apps.md)
  (the ruins demo world in `apps/`, the scene the look is judged in; owner, 2026-11-28;
  **closed 2026-12-08**: `--source ruins` streams it planted and overgrown); costly
  ones last, each with both forms: Plan 0034's traced reflection on Rich and
  [Plan 0115](plans/done/0115-vegetation-forms-clumps-vines-and-flowers-as-voxels-with-a-rich-detail-form.md)
  (clumps, vines, flowers as world voxels; **closed 2026-12-08**: the shape builders, vines under
  lips sought from their sites, `--vines` off by default until its wall-time bar; the rich form
  moved to Plan 0127; Phases 1 and 2 on main with
  [Plan 0121](plans/done/0121-the-decoration-passs-own-cost-a-halo-shaped-by-the-rules-reads-and-a-presence-pre-test.md),
  closed 2026-12-03, v0.90.0, the decoration pass's halo shaped by its rules' reads, ADR-0100), then
  [Plan 0116](plans/done/0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)
  (planted content: a spaced scatter of any prefab, grown trees with roots and fallen logs,
  their far copies; **closed 2026-12-17**, ADR-0091 accepted with an Outcome: Phases 1 to 6
  and 3b's `drape::Cut` / `lay_in` pruning, 43.0x giant and 29.6x grove root-lay cut
  bit-identically; Phase 6b retired untried after window 0142b approved porous far copies;
  Phase 8 moved to the follow-up "One forest" plan), then
  [Plan 0122](plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
  (tree models from shrubs to 35-60 m giants and a first region map, ADR-0101; **closed
  2026-12-03, v0.91.0**, `--woods sizes` and `biomes` as settings beside the default `first`),
  then
  [Plan 0124](plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
  (**closed 2026-12-05**: a face with no record holds its parents' sky under a cover cap, then a
  graded column horizon, ADR-0103; the streamer loads the near set's light footprint first,
  ADR-0104; the pre-roll's near set at Chebyshev 1), then
  [Plan 0134](plans/done/0134-the-far-key-horizons-lift-on-stepped-walls.md)
  (**closed 2026-12-06**: the far key horizon's own-cell rule only where the lift faces up, so
  walls stepping in plan lose their black lines; the owner's word on the reported wall pending,
  the distant shimmer to Plan 0033's brief 11b), then
  [Plan 0135](plans/done/0135-generation-that-keeps-up-with-fast-flight.md)
  (**closed 2026-12-06, a partial win**: the hills' generation 3x cheaper and an LOD load's
  chunk kept for its promotion, ADR-0111; 12 m/s holds, the 30 m/s shell waits on the far
  field, `docs/backlog.md`), then
  [Plan 0123](plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)
  (terrain primitives; **closed 2026-12-15 at Part A**, ADR-0102 and ADR-0110 accepted:
  `GradientNoise` and `Curve` in `svet-world`, the ruins canyon carved by a basin eroded once
  from the seed; the mountains, 1.5 km of relief, are a new plan at their turn).
  `docs/plans/README.md` holds the order.
- **The far field** ([Plan 0033](plans/done/0033-far-field-clipmap-to-a-kilometre.md), closed
  2026-12-11; ADR-0028, ADR-0095 and ADR-0112 accepted with Outcomes): three coarse clip levels
  of 20, 40 and 80 cm cells to about 1 km (two to 512 m at Portable), generated by the source
  directly, edits folded in from full detail. They are rasterised as meshes into a depth
  prepass that bounds the near march (the owner's pick, 2026-12-06; the march deleted), drawn
  in every profile, and filling coarsest first behind the first frame. A far hit reads no baked
  light; the key light over the levels is a stored, prefiltered sun term. The misses it leaves
  (the hit pass on the RTX, the RENOIR's ring latency, the streaming line with the far meshing
  on the render thread) are in `docs/nfr.md` and the backlog. Since
  [Plan 0139](plans/done/0139-far-field-fills-fast-with-a-stable-stand-in.md) (closed
  2026-12-13, ADR-0116 accepted) a start waits for the coarsest level in view, so it is the
  ground from the first frame; the levels fill in view first, no face is drawn beside a clip
  chunk that has not arrived and no uniform chunk is meshed on the render thread. After a 2 km
  jump on the RTX the coarsest level in view and every level in view miss their lines (the
  owner kept the bars). Since
  [Plan 0141](plans/done/0141-far-field-after-jumps-pool-and-sun-cells.md) (closed 2026-12-14)
  the quad pool's free ranges merge, so every level fills after two 2 km jumps on both
  adapters; a far hit with no computed sun cell reads its horizon, and a pixel whose ray
  crosses an absent coarsest chunk reads as haze at the far limit.
- **The removals** ([Plan 0133](plans/done/0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md),
  closed 2026-12-13; ADR-0109 accepted with an Outcome, ADR-0052 superseded): the field look,
  the light history off the far rest, the per-second bake budget and the auto exposure's
  limits left the tree, and under the defaults the bake draws no key ray and re-keys nothing.
  No default pixel moved. The far rest keeps the history behind `light_history_far`, and
  `KeyFar::Ray` left with Plan 0140 (closed 2026-12-13, ADR-0117 accepted): an entity casts
  the sun's shadow on a world face under the defaults, by an entity-only walk in the light
  pass. The
  rows that stayed each name their question; the settings split (the backlog) is next over
  them.
- **The lighting at the render resolution** ([Plan 0136](plans/done/0136-full-resolution-lighting-and-the-filter-cut.md),
  closed 2026-12-13; ADR-0113 accepted with an Outcome): the half lighting tier, its upsample
  and `--lighting` left the tree, every profile shades at its render resolution, and Floor,
  Portable and Rich moved to FSR 2 at 2 to pay for it (the owner's pick in the window). A
  pixel that cast no ray this frame passes around the a-trous filter, near and far. The
  flicker at rest fell to 0.28 (near), 0.40 (band) and 0.53 (far) of the half tier's in the
  ruins, and the owner saw no shimmer and no dots at High. Floor's denoise line is missed
  outdoors on the RTX (3.3 to 3.4 ms of 2.0, the temporal pass), disclosed and not tuned. Plan
  0142 met the far's dots bar; its ratio against the near is a reading (the owner's answer).
- **Prefiltered stores: porous far crowns, no surface cells** ([Plan 0137](plans/done/0137-prefiltered-surface-cells-porous-far-copies-what-leaves.md),
  closed 2026-12-14, built them; [Plan 0142](plans/done/0142-band-reads-surface-cells-the-window-removals.md),
  closed 2026-12-15, read them in the window; ADR-0114 accepted in part with an Outcome): the
  trees' far copies are porous at every level and read as trees to the owner (the envelope
  left), the far quad pool is 23.0 million quads a level and the far field's budget 0.72 GB
  reserved (the owner's raise, 2026-12-15). The surface cells, their bake and the band's read left: the owner saw no shimmer
  under either arm and kept the per-voxel normal. FSR 2's reactive mask lost its light term
  and its jitter takes 8 phases at every scale; the stored key keeps its temporal mean. Porous
  costs 2.3 times the envelope's `far raster` and raises the vista's error against the
  reference, both accepted on the owner's eye.
- **Far raster: facing draws and indexed quads** ([Plan 0144](plans/done/0144-far-raster-facing-draws-and-indexed-quads.md),
  closed 2026-12-17; ADR-0095): `DrawChunk` records the six face directions' quad ends and planes,
  joining the directions that can face the eye into runs (chunks under `WHOLE_UNDER` 4096 draw
  whole in one draw), and the pass draws four indexed vertices a quad over one shared `u32` index
  buffer grown in sync (never in the frame). Targets hash equal and no golden moves; RTX 3080
  Laptop Floor `gpu:far raster` reads 1.96 ms forest, 1.18 hills and 1.05 ruins (`hit` plus
  `far raster` 2.62 to 2.76 ms, loaded: indicative; four RENOIR night cells queued), and far
  reserved VRAM reads 714.6 to 715.9 MB inside the 0.72 GB budget. Its closing chore deleted the
  seven closed-plan `far-read` rig files (including `reference.rs`), leaving `far_shadow.rs` (for
  Plan 0145) and `far_read.rs`'s `steps`, `meshes`, `still` and `census` arms.
- **Stable light while the world loads** ([Plan 0145](plans/done/0145-stable-light-while-the-world-loads.md),
  closed 2026-12-18; ADR-0118 and ADR-0119 accepted with Outcomes): covered faces with no sky
  record trace and accumulate sky rays at every distance under `light_history_far` (open faces
  stay held, and `--no-record-hold` / `NoRecordHold` leave), coarsest-level casters toward the
  key light fill before finer levels (`StreamView::with_sweep`, `key_light_sweep`) while the
  horizon walk falls through marked absent level tiles, stand-in far records read at their own
  cell footprint with `store_geometry` falling back to the inner column on stepped risers, and
  changed near/level sun-term tiles reset and clear while `flush_far` drains `urgent_columns`
  for newly drawn clip chunks in the same sync. At rest zero pixels regress (`gpu:atrous` ABBA
  `+0.001 ms` on RTX 3080 Laptop, High; Floor rest `gpu:light` 0.29 to 0.72 ms, denoise 1.36 to
  1.89 ms; RENOIR Portable 720p `gpu:light` 2.25 ms forest `sizes` vista and 1.73 ms ruins, `[gpu]`
  sum 25.06 and 29.19 ms).
- **The smoothed sky normal, computed once** ([Plan 0143](plans/done/0143-the-smoothed-sky-normal-computed-once.md),
  closed 2026-12-18; no ADR): `hit.wgsl`'s `window_term_normal` evaluates `term_handoff` and the
  near-map store normal lazily before calling `surface_normal` (fixing the `0 < w < 1`
  `mix(nf, s, w)` blend), `gradient27_normal` lives stateless in `mirror.wgsl` and assembles its
  27-bit neighbourhood mask across `1..=8` full/uniform bricks with 6 `countOneBits` ops (falling
  back to `mirror_solid_at` only beside LOD chunks, bit-identical across all 512 coordinates and
  every neighbour kind), and `P_TEMPORAL`/`P_TEMPORAL_COUNTING` drop both `WALK_WGSL` (`var<private>
  walk: Walk`) and `ENTITY_WGSL`. Zero goldens move and zero knobs are added; RTX 3080 Laptop
  Floor `gpu:temporal + gpu:hit` ABBA drops 0.391 to 0.616 ms forest, 0.713 to 0.753 ms ruins and
  0.154 to 0.160 ms cave, bringing Floor Denoise (`--settle-far`) to 1.237 ms forest, 1.304 hills,
  1.349 ruins and 0.482 cave (High forest 3.606 ms, loaded: indicative; RADV RENOIR `gpu:temporal +
  gpu:hit` down `-3.92` to `-12.53 ms` across Portable and Floor forest and ruins, Portable keeping
  default `SkyNormal::Smoothed`).
- **Lossless shader, post and far-raster cuts** ([Plan 0149](plans/done/0149-lossless-shader-post-and-far-raster-cuts.md),
  closed 2026-12-18; no ADR): far-raster runs reorder sign-major (`3 * dir + axis`, `1.75` octant
  runs/chunk), interior clip chunks render front-to-back with `RING_CLIP = false` (Early-Z on),
  `FarField::encode` caches views and bind groups (`(0, 0)` steady-frame allocations), `temporal`
  early-outs sky pixels, mirrors `StoreHead` in `Params` via `PoolHead` and shares 2x2 `store_read`
  directory taps, `composite` precomputes `open_cam` per view in workgroup memory and gates
  `mark_at` behind `FLAG_ANY_MARKS`, `r.color` narrows to `Rgba16Float`, `mirror.wgsl`/`walk.wgsl`
  use division-free `shard_magic` once per brick, `atrous` tiles active stride-1 workgroups and
  early-outs `variance`, `bloom` tiles `20x20` (`bloom_threshold`/`bloom_down`) and `8x8`
  (`bloom_up`/`bloom_add`), FSR 2 drops its dead `spd_tail` pass and `luma_mip5`/`auto_exposure`
  textures while hoisting `lanczos2` `wx` and `rcas` `exposure_in`, and Phase 5 closes the exposure
  (`>= 1e-6`), FSR 2 `NaN`, `Store` (`< 2^30` words), `MeshPool` (`i32::MAX / 4`), `[0, 0]` size
  and `GpuWorld::id` swap hazards. RTX 3080 Laptop ABBA (`1887e55e` vs `6ad8000c`, 1920x1080) cuts
  `[gpu]` sum by `-0.305` to `-1.502 ms` (`-5.1%` to `-12.7%`) across all five scenes and drops
  frame-target VRAM `-1.84 MB` Portable / `-4.15 MB` Floor / `-16.59 MB` High (`+0` knobs; RADV
  RENOIR `[gpu]` sum `-3.87` to `-10.32 ms`, `-15.2%` to `-19.7%` across Portable 720p and Floor
  1080p forest and ruins).
- **Mirror sync, light ranges and frame CPU** ([Plan 0151](plans/done/0151-mirror-sync-light-ranges-and-frame-cpu.md),
  closed 2026-12-18; no ADR; Audit Unit E): `Streamer::commit_residency` moves `Residency` and LOD
  map updates outside `world.store.write_lock()` and feeds incremental `(loaded_full, left_full)`
  deltas to `BakeQueue::resident_full` (`Arc::strong_count == 1`, zero 17k-entry `HashSet` CoW
  clones); `PoolAlloc` replaces free-list `Vec` scans with per-page `[u64; 64]` free-slot bitsets
  and `BTreeSet<u32>` non-full pages (`O(1)` `spare_in_page`/`alloc`/`free_slot`/`release_page`);
  `BINS` prepends `1` (`64 B`) so `upload_clip_record` stores 1-unit opaque masks and 0-unit solid
  sentinels (`-75.3%` unit / `-77.3%` outdoor / `-94.0%` ruins clip-record mirror VRAM, `-92.0` to
  `-209.7 MB` settled mirror live VRAM, `-517` to `-933 MB` peak RSS) while splitting `SyncStats::far_us`,
  dropping `m.quads.clone()`, probing only entering clip slabs (`World::clips_in_window`), keeping
  `dirty_columns` in a persistent `BTreeSet`, stack-allocating `tile_mips` (`[i32; 341]`), and
  exposing `O(1)` `GpuWorld::far_pending()`; `gpu_world/lights/ranges.rs` replaces unbinned
  First-Fit + 3D farthest-first eviction (and deletes `gpu_world/fit.rs`) with quarter-step binned
  Best-Fit, 1D-contiguous `d > d2` sliding-window eviction (`-77.7%` seeded flight eviction churn,
  `-93.4%` cave `light_fit_steps` p99), and cached `ChunkLights`; untimed `Frame::encode` coalesces
  compute dispatches into `1–2` `ComputePass`es, `PassTimer` resolves only written timestamp runs
  at 256 B alignment, `PassTimer::poll_readbacks` coalesces post-submit readbacks to one
  `device.poll`, and no-op `write_far_sun`, `counters` clears and unchanged `HudOverlay` uploads
  are skipped (`+0` knobs). RTX 3080 Laptop ABBA (`a8109e53` vs `e04bee86`, Floor 1920x1080) cuts
  `update + poll + sync` p99 `-6.4%` outdoor / `-21.3%` ruins / `-4.2%` cave (max `-29.8%` / `-28.4%`)
  and `frame` self-time `-7.7%` outdoor / `-10.7%` cave.
- **Runtime boundary, editor decoupling and shader overrides**
  ([Plan 0152](plans/done/0152-runtime-boundary-editor-decoupling-and-shader-overrides.md), **closed
  2026-12-19**, Audit Unit G — completes all seven units A–G of the
  [2026-12-17 deep audit](reviews/2026-12-17-deep-audit.md)): promoted `GpuWorld::{far_stats,
  far_pending, clip_mirrored, far_unmirrored_in_view}` (`+0` root names on `svet-render`), added
  composable borrow-based `svet_runtime::edit::note_edit`, `streaming::step_world`, `far::*`,
  `startup::{Settle, Watch, FarRead}`, game-agnostic `inspect` protocol and feature-gated
  `profiler` collector (ADR-0107), decoupled `svet_editor::app::Editor<A: InspectApp>` from
  `flythrough` (`--no-default-features` drops `flythrough` completely, ADR-0115), replaced all
  WGSL `.replace()`/`.replacen()` and `ARMS_BEGIN`/`ARMS_END` stripping with `override` constants
  (`HDR_TARGET`, `WALK_ARMS`) and static adapter modules while extending `Frame::reload_shaders` to
  `fsr2`, `far_raster`, `far_sun`, `sky` and `exposure`, and split `gpu_world/far/`, `frame/` and
  `apps/flythrough/src/run/` so every file sits below `1,050` lines (`+0` knobs, zero golden
  diffs).
- **Canyon shadows, far-cliff sky and profile parity**
  ([Plan 0153](plans/done/0153-canyon-shadows-far-sky-and-profile-parity.md), **closed
  2026-12-19**; no ADR): skips `sun_term.wgsl::store_frac`'s lower wall clamp on saturated
  (`STORE_AREA_MAX`) tall walls so 10-bit shadow lines reach deep canyon bases, replaces far
  out-of-window `column_map` clamping with deterministic `level_columns` horizon and concavity sky
  occlusion (`far_sky_horizon`, folded into `accum` with geometric-normal vertical-cliff guard),
  fades `Rich`'s `color.ao_ramp` smoothly to base albedo across `switch_t[0]`, stabilizes still-camera
  temporal and FSR 2 Halton-jitter accumulation across all five `F4` profiles while preserving
  native 1:1 edge sharpness (`ES 1.309 <= 1.328`), pins live `clip.levels` during `F4` cycling
  (ADR-0055 `Rebuild`), and resets `SunTerms` layers `1..=3` inside `GpuWorld::set_far` (`+0`
  knobs; RTX 3080 Floor `light+temp` `-0.028` to `+0.090 ms <= +0.15 ms`, Denoise `1.032–1.397 ms <= 2.0 ms`;
  8-cell RADV RENOIR night batch queued; near-field overhanging-crown trunk shadow moves to Plan 0156).
- **Dead rigs, walker and doc-gate cleanup**
  ([Plan 0168](plans/done/0168-dead-rigs-walker-and-doc-gate-cleanup.md), **closed 2026-12-19**; no
  ADR): removed `MaterialFlags::CRISP`, `ViewMode::Cracks`, `--thin-rig`, `--seam-rig`,
  `--band-census`, `Stage::Field`, `SyncStats::pack_us` and duplicate `SyncNow` traits; deleted the
  built-in procedural walker (`apps/flythrough/src/entities/walker.rs`, `Pick::Builtin`,
  `Source::Builtin`, `walk_pose`, `with_walker`), migrating tests onto `assets/entities/walker/walker.rig`
  with clean missing-library diagnostics; replaced per-batch `bake list <n>` thread spawns with
  `BatchPool` (`list faces` `-20.4%` total / `-40.6%` p99, `queue step B` p50 `7.242 -> 5.898 ms`,
  p99 `14.463 -> 8.181 ms` on RTX cave); pruned 150 uncited reading tests and 11 unused rig flags
  (`-15` flags total, `scripts/budgets.json` cap lowered `191 -> 176`); hardened
  `check-determinism.mjs` (`apps/castle/src/` glob, `mul_add` and float `min`/`max` bans) and
  `test-changed.mjs` (`apps/flythrough/logic/` `wasm32-wasip2` component check); trimmed
  `docs/flythrough.md` (`17,699 -> 3,373` words) and `docs/nfr.md` (`9,172 -> 4,083` words) with
  automated `scripts/check-nfr-words.mjs` (`<= 5,500` words) in CI (`-1,435` Rust code, `-16,273`
  Rust test, `-17` WGSL).
- **Grand Canyon strata, relief and haze depth**
  ([Plan 0154](plans/done/0154-grand-canyon-strata-relief-and-haze-depth.md), **closed
  2026-12-20**; no ADR): reshaped `--source ruins` purely in `apps/terrain` and `apps/ruins`
  (`+0` `crates/*` changes, pure integer deterministic math) with alternating massive/ledge hard
  cliff-formers and soft shale slope-formers (`ERODIBILITY`, `TALUS`, `CLIFF = 5`), ~2 deg
  integer stratigraphic dip, thin-bed sub-lamination with stack/halo LUTs, soft-slope talus
  scree, sheer-cliff `Canyon::rock_floor` continuity, sparse arid olive-sage desert scrub
  (`~85–95%` exposed rock), cohesive warm sandy canyon-floor wash and iron-oxide red/terracotta/
  cream-buff rock palette; calibrated global `HAZE_PEAK = 50.0` (keeping `--aerial N` and
  `Media::haze_peak` configurable for Weather's humidity driver), guarded `outdoor_styles` off
  `--source ruins` (`run/tables.rs`), re-blessed `media_dawn.png` and `ruins_lake.png` on
  lavapipe and refreshed the six affected outdoor/ruins `docs/images/*.webp` (`+0` knobs;
  `decor_cost time --scene canyon` `1.707 ms`, `-1.7%` vs Plan 0150; RTX 3080 Laptop Floor
  `1920x1080` ruins `march GPU` p50 `5.331 ms` `canyon` / `5.117 ms` `overlook`, far live quads
  `-13.0%` to `-13.6%`, loaded: indicative).
- **Unified 3D sun walk and static normals**
  ([Plan 0156](plans/done/0156-unified-3d-sun-walk-and-static-normals.md), **closed 2026-12-20**;
  ADR-0122 accepted with Outcome, superseding ADR-0079, ADR-0084 and ADR-0112): replaced the 2D
  heightfield `KeyFar::Column` horizon walk and sun-coupled `SunTerms` tile cache with one
  stateless 1-ray center-of-disc 3D hierarchical sun walk (`level 0 -> 1 -> 2 -> 3`, `32`-voxel
  coarse-brick escalation, honouring `walk.saw_translucent` and `STYLE_ABSORB` foliage, plus
  `Portable`-only half-res depth/normal bilateral `sun_half.wgsl` at `+0` knobs), decoupled
  footprint-filtered far normals into static `Rg32Uint` `level_store` (`0` dispatches across 60°
  sun turns), and retired `near_store`, `Marcher`'s `FAR_WALK` arm, `bake::bake_key_of`,
  `Penumbra`, `KeyFar`, `KeyFarMix`, `KeyCover`, `Lighting::key_step` and 4 CLI flags (`-4` flags,
  `-5` settings rows, `-5` `Lighting` fields, `-97.81 MiB` `GpuWorld` VRAM Floor/High / `-80.96 MiB`
  Portable, `-1,158` `loc.mjs` functional LOC). Owner window confirmed dappled sun on giant trunks
  with zero `switch_t[0]` flips, ruins lake azimuth band and cliff shadow arcs gone; RTX 3080
  Laptop Floor `gpu:light` `0.843 / 1.766 / 2.208 ms` (`<= 4.0 ms`), Denoise `0.913–1.171 ms`
  (`<= 2.0 ms`), RADV RENOIR Portable settled wall p50 `26.32 ms` forest / `23.61 ms` ruins
  (`<= 33.3 ms`, loaded: indicative).
- **Castle daylight glass, haze shafts and interior light**
  ([Plan 0155](plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md), **closed
  2026-12-21**; ADR-0121 accepted with Outcome): switched `apps/castle`'s six `castle glass*` rows
  from self-emitting opaque emitters to `MaterialFlags::TRANSLUCENT` panes with opacity-weighted
  RGB `glass_tint`, baked-sky Fresnel reflection, rough-glass candle scatter, sunlit backlit
  forward scatter, antique per-voxel variation, and `walk.saw_translucent`-gated RGB sunlight
  transmission with deterministic 4-tap frosted-glass cross softening (`0` cost off glass); added
  quarter-res 3D-shadowed volumetric near shafts (`SkyLuts::shaft`, `2x2` dither + `3x3`
  bilateral upsample, sunset wall-mist shadow gating and doorway/oculus/forest-canopy outdoor-air
  mist continuity; retired next by approved Plan 0180 / ADR-0133); eliminated `castle_sun_nave_golden`
  unbaked sky-ray fireflies (`pair.wgsl::pair_step` + `atrous.wgsl` Bernoulli variance floor) and
  8-voxel dark-interior sky-store blobs (perceptual `sqrt(v)` sky-byte codec at `+0 B` VRAM,
  continuous `f32` `sky_open`, R2 hemisphere stratification and 2-pass `sqrt`-space
  `smooth_block_sky`); re-blessed 12 lavapipe goldens and refreshed all shifted README stills
  (`shoot-images --check` `11/11`, `+0` knobs; RTX 3080 Laptop Floor Lighting `1.025–2.833 ms`,
  Denoise `0.988–1.183 ms`, Post `1.710–2.255 ms`, GPU sum `7.80–10.35 ms`; Rich `sky aerial`
  `2.452–2.754 ms`, GPU sum `8.495–11.529 ms`; RADV RENOIR Portable ruins `27.01 ms`, castle
  `16.26 ms`; VRAM `+0.12..0.26 MB`, `+0 B` world/mirror).
- **View-ordered streaming and atomic parent-hold**
  ([Plan 0161](plans/done/0161-view-ordered-streaming-and-atomic-parent-hold.md), **closed
  2026-12-21**; `+0` knobs): added exact four-plane Q14 frustum priority (`StreamView::with_frustum`)
  ahead of turn-margin chunks on coarsest clip jumps and view-cone plus 26-neighbor surface-sibling
  promotion for `Tier::Full` streaming in `svet-world`; added disjoint per-`64^3`-chunk atomic
  level-1/coarser parent-hold inside `switch_t[0]` across `far_raster.wgsl`, `walk.wgsl`,
  `hit.wgsl` and `far_field.rs` eliminating moving sky holes and internal cross-section walls in
  fast `30 m/s` flight; coalesced `level_columns` GPU tile uploads via `LevelColumnCache` and
  zero-alloc `ClipSheet::Uniform` / stack `tile_mips`, plus per-level `FarFillTimes` (`L1`/`L2`/`L3`)
  reporting in `svet-runtime` and `flythrough` (RTX 3080 Laptop Floor ABBA `--glide 300` cut
  `mirror sync: far columns` `-63.8%` `outdoor` and `-57.7%` total / `-94.9%` p50 `ruins`; 2 km
  jump met both Plan 0139 bars at `0.44 / 2.96 s` `outdoor` and `2.82 / 18.66 s` `ruins` with `0`
  deferred syncs; Phase 4 live window confirmed zero sky holes or exposed cross-sections; post-merge
  RADV RENOIR `Portable` batch owed).
- **One forest: pines, tree species and foliage normals**
  ([Plan 0159](plans/done/0159-one-forest-grown-trees-and-foliage-normals.md), **closed 2026-12-21**;
  `-1` flag `167/174`): expanded `apps/flythrough`'s integer-grown forest with seven new species
  rows (Scots/umbrella pine, lodgepole slim pine, twisted scrub pine, silver birch, cascading
  weeping willow, buttressed spreading oak, and silvery blue spruce plus `Form::Conical` Norway
  spruce tuning and 21 leaf material rows, zero `svet-world` changes), attached 4 seeded
  per-crown shade remaps per species, added the `SMOOTH_NORMAL` material style bit in `svet-render`
  (applied automatically on `Profile::Rich` only to `ALL_LEAF_ROWS` via `has_shadow_styles()` at
  zero shadow-walk cost), made `Woods::Sizes` grown trees the default while keeping `biomes`/`first`,
  and deleted `TreeForm::Classic`, `build_tree`, `--tree-form` and `--leaf-normal` (RTX 3080 Laptop
  Floor `hit + far raster` `2.182 ms <= 3.0 ms`, `march GPU` `6.352 ms` Floor / `6.778 ms` Rich,
  4-thread `build_classes` `678.1 ms` median, prefab RAM `90.08 MB`, `vista` far quads `28.29 M` /
  `31.06 M` pooled `sizes` and `62.13 M` / `68.11 M` pooled `biomes <= 69.0 M`, far reserved
  `654.8 MB <= 0.72 GB`; post-merge RADV RENOIR batch owed; README outdoor stills refreshed in
  Plan 0157).
- **Five-centimetre world readiness and chromatic sky bleed**
  ([Plan 0176](plans/done/0176-five-centimetre-world-readiness-and-chromatic-sky-bleed.md), **closed
  2026-12-21**; ADR-0131 accepted with Outcome, `+0` knobs): added metric `voxel_size` scaling
  across `svet-sim` (`ControllerSettings::for_voxel_size`, `SurfaceSettings::for_voxel_size` in
  float-exempt `scale.rs`), `svet-render` (`SKY_RAY_M = 51.2`, `SUN_3D_ESCALATE_M = 3.2`,
  `ProbeVolume::default_{spacing,lamp_reach}_for`), `svet-runtime` (monotonic `far::switch_t`) and
  `apps/flythrough` (flight, walk, `EYE`, `TestLights`, `dig_radius` HUD, `Media::on_at`, `--room`
  and `Audio::open`); normalized `TRANSLUCENT` `glass_tint` optical density and `translucent_layers`
  to physical decimetres via `Params::voxel_size` (`<= 1/255` parity between `5 cm` and `10 cm`);
  retired dead `ADR-0079` key-bake machinery (`bake/queue/keys.rs`, `KEY_WORD`, `FACE_KEY_ONLY`,
  `KEY_BAKE_RAYS`), moved `DIG_HELD` into `r[VIS_WORD + 1]` bits `20..25`, and packed 6-face
  `R3G4B3` chromatic sky tints into `TINT_WORD` (`r[9..11]`, `BRICK_WORDS == 11` unchanged, `+0 B`
  VRAM, `JOB_BYTES 48 -> 32 B`) with coplanar intensity-gated 3-channel RGB sky smoothing
  (`bake/smooth.rs`) so sunless stained glass casts smooth diffuse colour bleed while unglazed
  surfaces stay bit-identical (`castle_sun_nave.png` re-blessed on lavapipe; RTX 3080 Laptop ABBA
  Floor `gpu:light` `1.103` castle nave / `1.554 ms` forest, Denoise `1.099` / `1.070 ms`,
  `gpu:bake` p50 `0.990–0.999 ms`, Rich GPU sum `7.803` / `10.407 ms`, loaded: indicative;
  post-merge RADV RENOIR `Portable` batch owed).
- **Stamped castle far field and shared prefabs**
  ([Plan 0160](plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md), **closed
  2026-12-21**, no ADR, `+0` knobs): eliminated per-placement rotated `Prefab` cloning in
  `StampedSource` and `World::stamp` / `Op::Stamp` by storing `prefab::Turned` (`(Arc<Prefab>,
  Rot)`) over `Arc`-backed brick slices (`1,000` rotated `64^3` placements `< 2 MiB` overhead
  beyond `559,176 B` shared `Arc<Prefab>`, `castle: placed in 0 ms`); implemented intersecting
  `StampedSource` and `ClearedSource` `coarse_chunk` / `coarse_halo` using lazy `OnceLock`-cached
  structural mip levels (`1..=3`) with any-solid surface coverage (`0` `base.chunk` calls over
  the 66-placement fortress, watertight 1–2 voxel roofs and battlements); raised
  `Site::clear_box` (`CLEAR_CEILING_EXTRA = 300`) and added `ForestSource::woods_excluding` so
  rim trees leave zero floating canopy over `--source outdoor --castle`; re-enabled `--far-field`
  under `--castle` and `--vox` over coarse-capable bases (`--settle-far` first-frame `1.29x <=
  1.5x` bare hills on RTX 3080 Laptop, loaded indicative); restored `castle-sun` to
  `Scene::TESTER` (`7` scenes, church-interior route to altar and west rose stained glass,
  golden-hour `--time 16:45` on `CastleSun` and `Ruins`); and refreshed `castle-skyline.webp`
  (`seed 1`, `--settle-far`).
- **Liquid surfaces** ([Plan 0034](plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md),
  **closed 2026-12-21**; [ADR-0029](adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)
  accepted with Outcome): `MaterialFlags::LIQUID` (`Self(4)`, paired with `TRANSLUCENT`) packs six
  metric `LiquidOptics` floats into the existing `16`-float GPU material row (`+0 B` slab growth)
  and reclaims `composite.wgsl` bindings `5`/`6` (`SAMPLED_TEXTURES_NEEDED == 20` unchanged).
  Adds footprint-faded 8-wave metric Gerstner normals (`LiquidParams`), `WorldSource::water_tint`
  4-corner chunk tints (grading `apps/ruins` shallow turquoise rims to deep teal across the
  far-field clipmap), exact dielectric Fresnel reflections (`Sky` Portable, `CoarseTrace` Floor,
  `FullTrace` Rich; `--water-reflection sky|trace|off`, `+1` flag/row), Snell refraction, metric
  Beer-Lambert depth and shadow-ray absorption, submerged Snell's window and deterministic TIR,
  far-field `+z` lake meshing with downward clip-level bed probing, liquid-transparent
  `World::raycast`, solid `Mode::Fill` water displacement and deterministic bounded hydrostatic
  `Mode::Carve` flooding (`MAX_HYDROSTATIC_FLOOD = 32_768`). Lazy targets keep dry worlds at
  `+0 B`; RTX 3080 Laptop 1080p `ruins --shot lake 12:00` reads `gpu:liquid` `0.239 ms` Floor
  `CoarseTrace` (`march GPU` p50 `9.456 ms`), `0.343 ms` Rich `FullTrace` (`10.733 ms`), and
  `8.475 ms` Floor / `12.200 ms` Rich submerged looking up `45 deg` (RADV RENOIR `Portable` 720p
  queued in post-merge night batch; Water 2 flow, waterfalls, ripples and cellular fluids parked
  in `docs/backlog/look-and-light.md`).
- **Aerial perspective** ([Plan 0035](plans/done/0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md),
  **closed 2026-12-15 on its haze half**): an aerial-perspective volume over the near and far
  field in the composite, with a distance haze and a ground mist as lit media. It shares M8's
  composite rule, not its volume.
- **Clouds** (new plans, drafted at their turn; ADR-0030, proposed, redrafted with the
  first): a volumetric cloud layer and its shadow on the key light. Plan 0035 built none of
  it; its cloud phases are the drafts' notes.
- **The night sky** ([Plan 0037](plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md),
  **Part 1 closed 2026-12-21**; [ADR-0032](adrs/0032-night-sky-drawn-analytically-on-miss-pixels-with-a-marched-aurora-shell.md)
  accepted with Outcome): cube-binned `erf` flux-conserving twinkling star catalogue
  (`StarCatalog::earth()` shipping `9,096` real J2000 Yale BSC5 `V/50` stars alongside
  `StarCatalog::generate` and `from_stars`, `DEFAULT_STAR_PSF_PX = 0.52` at `5.8%` FSR 2 spread),
  zero-VRAM 4-octave fractal Milky Way with Beer-Lambert Great Rift dust lanes, Lommel-Seeliger
  phased moon disc with procedural lunar maria and earthshine, Allen's phase law with `ADR-0122`
  3D moonlight shadows (`0` extra passes), `MAX_SKY_BODIES = 16` planets/comets/meteors, airglow
  in `sky_view`/`E_sky`, wave-spread night water reflections in `liquid.wgsl` (`ADR-0029`) and
  luminance-preserving Purkinje `NightTint` after `meter_of` (`+171 KiB` VRAM active, `+0 B`
  `NightState` when off, `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20`
  unchanged, `+1` CLI flag `--moon-phase`, `+0` settings rows; RTX 3080 Laptop Floor `12:00`
  `composite` `+0.007 ms` matched P5, `00:00` `+0.133 ms` Floor / `+0.131 ms` Rich, `march GPU`
  `8.843–10.056 ms <= 16.6 ms`; RADV RENOIR `Portable` `00:00` queued in post-merge night batch).
  Night Sky Part 2 (the `90–320 km` 3D marched aurora curtain shell and hemisphere `night_light`
  map) stays deferred after Clouds 1 (`docs/backlog/look-and-light.md`).
- **Canyon pinyon pines, junipers, reeds and scrub** ([Plan 0185](plans/done/0185-canyon-pinyon-pines-junipers-reeds-and-scrub.md),
  **closed 2026-12-22**; `+0` `crates/*` changes, `+0` knobs): upgraded `apps/ruins` (`--source ruins`)
  with three appended material rows (`bark`, `pine`, `reed`; `16` rows total, ids `1..=13`
  unchanged) and three deterministic `PlantedSource` layers (`TREES`, `RIPARIAN`, `SCRUB`)
  beneath `CLUMPS` and `FLOWERS` — sparse `3.0–6.5 m` integer-grown Colorado pinyon pines and
  twisted canyon junipers (`svet_world::grow`, `MipRule::Half` far copies, cross-region
  `Structure::flat_rect + 48 + reach` ruin halo, shot/corridor air clearance), discontinuous
  `ValueNoise`-modulated lakeside multi-stalk reed rushes (`1.2–2.2 m`) and bushy willow/tamarisk
  shrubs (`1.6–2.8 m`, `>= 35%` open turquoise sandy beach), and dry-margin agave/yucca rosettes
  and desert sagebrush (`0.7–1.6 m`) — with a bounded `(seed, rows)` `shared_layers` cache built
  across up to 8 scoped workers (`146.17 ms` cold parallel, `0.008 µs` hit, `0.756 MiB` table
  RAM), `decor_cost` whole `1.235 ms`, RTX 3080 Laptop Floor 1080p `--settle-far` `march GPU`
  p50 `8.609–9.666 ms` (`<= 16.6 ms`), `far levels` live `252–260 MiB` (`<= 0.72 GB`), and
  lavapipe `ruins_lake.png` re-blessed (`ruins-lake` and `ruins-canyon` README stills flagged
  stale in `docs/backlog.md`; dedicated pine/conifer grammar parked in
  `docs/backlog/world-and-streaming.md`).
- **Weather** (Plan 0036; ADR-0031; redrafted at its turn, split): rain, snow, wind, wet
  surfaces, snow cover and lightning as cosmetic client state the game steps, never written as
  voxels. Puddles reuse the water's reflection; the flash stays out of the exposure meter and
  the light list. After the night sky (owner, 2026-11-17).
- **The order of these** is `docs/plans/README.md`'s Sequence (2026-12-15): the plans of
  2026-10-22 are redrafted as short plans, each one plan ahead of its turn.
- **Flowing liquids** (ADR-0094, drafted 2026-12-01): a `Liquid` row of the cellular step, one
  logged op a tick in `svet-world`; its plan follows M10.
- **Headless proof:** each plan's goldens on lavapipe (noon, sunset, night, cave mouth, far
  field, lake, under water, lava, overcast, cloud shadow, rain at a cave mouth, snow cover,
  lightning) and analytic bars (zenith transmittance, sun-lit floor irradiance, Fresnel and
  refraction offsets, shadow-line positions).
- **Budgets:** frame time on both adapters (`nfr.md` §1, §2), the mirror's VRAM line for the
  clip levels (§3), and streaming throughput for coarse generation (§5).

### Unscheduled: PC VR

Not a numbered milestone and not on the first consumer's list. Recorded so that the doors the
VR-readiness decision keeps open stay open, and so the cost is on paper before anyone asks.

- **What favours the engine.** Compute ray marching has no per-view vertex work: a second eye
  is a second ray origin and basis, and the head pose is a uniform written just before the
  dispatch, so late latching is free. The marcher picks its own rays, so foveation is a
  dispatch pattern over tiles rather than a vendor extension. HRTF audio (M4) is already
  head-relative. Voxel-model entities (M6) trace in the same pass, so there is no second
  pipeline to make stereo.
- **What it would take.** A `svet-xr` shell next to `svet-app` that owns the OpenXR session and
  swapchains (`openxr` crate, Vulkan handles exchanged through `wgpu-hal`), hands the renderer
  two views per frame and submits the textures with depth for the runtime's reprojection; a
  VR profile in `nfr.md` (two eyes, 90 Hz, a named high-end card) that is its own floor; and a
  lighting path that both eyes share, which is the M2 fallback (per-chunk irradiance probes or
  cone tracing over the mips), since 1 spp path tracing with a temporal denoiser is what head
  motion punishes most.
- **The hard number.** Pixel rate. A Valve Index at 90 Hz is about 3.3× the pixels per second
  of 1080p at 60 Hz; a Quest 3 over Link about 6.6×. Ray-march cost is linear in pixels, so
  VR on the baseline GPU of `nfr.md` §1 is not a goal and never will be; a VR plan names its
  own card.
- **Prerequisites before a plan is drafted:** M2 closed with the view list in place, M6 for
  hands and tools as entities, and a headset on the dev box.

## Risks

- **Denoising sparse light (M2)** is the quality risk. Mitigation: a measurable bar (golden
  SSIM, analytic irradiance) from the start, and the slow adapter's readings at every render
  plan's close (`nfr.md` §1); the baseline card is not acquired (decisions table, 2026-10-21),
  so the floor stays a projection.
- **Streaming complexity before the first pixel (M1).** Mitigation: the fly-through's source is
  trivial noise; paging is tested headless with a tiny radius.
- **VRAM at the full-detail radius** rests on a uniformity assumption, and the mips can cost
  more than the bricks if stored at full width. Mitigation: Plan 0001 measures bricks and mips
  separately, mips are sparse and one byte per cell, and the LOD eviction path exists from
  Plan 0002.
- **Generation throughput.** Keeping a 100 m full-detail radius resident at 10 m/s means about
  1200 chunks, roughly 300 M voxels, per second on the baseline's four cores. Mitigation: the
  radius is a parameter with a conservative default, Plan 0002 measures voxels per second per
  core, and the first consumer's bounded level needs no streaming at all.
- **`wgpu` feature gaps.** Mitigation: the renderer's needs list (subgroups, 64-bit atomics,
  bindless) is checked against the baseline adapter in M1, and any vendor path is an ADR.
- **Determinism across platforms** rests on integer edit math, integer generation in anything
  the engine ships, and scripting hosts configured for it. Mitigation: CI asserts hashes on
  both arms from M1 on, and `clippy.toml` can deny the platform transcendentals in `svet-world`.
- **The upscaler port (M2).** No WGSL port of FSR 2 exists. Mitigation: the M2 plan sizes the
  port as its own phase and names the TAA fallback. Plan 0030 shipped our own upscaler opt-in
  (2026-10-22); Plan 0041 (ADR-0034) ported FSR 2.2.1 and closed 2026-10-27 with FSR 2
  opt-in and our upscaler at scale 1.5 the default; Plan 0055 (2026-11-03) made FSR 2 at 1.5
  the default and ours opt-in: the risk is retired.

## What the engine will not do

- Own gameplay: loot, monsters, items, levels, AI, a gameplay noise model. The consumer builds
  those on the engine's queries and results.
- Be a framework: no ECS, no scene editor, no general asset pipeline.
- Run a rigid-body engine in the authoritative world. Collapse is voxel dynamics (M8): a
  support query and deterministic ops. A rigid-body library may animate debris client-side,
  as a cosmetic layer that nothing deterministic reads.
- Promise VR on the baseline GPU. VR readiness is a set of doors kept open (see the decisions
  table and "Unscheduled: PC VR"); VR itself names its own hardware floor.
- Hardware ray tracing or vendor upscalers, unless a later ADR adds a vendor path.
- macOS frame-time or golden-image gating ([ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md): macOS on Metal is a shipped build, CI CPU-gate and unsigned tester target without a millisecond gate).
