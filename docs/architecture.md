# Architecture

Svet is a **library workspace, not a framework** ([ADR-0001](adrs/0001-rust-library-workspace-wgpu-compute-ray-marching.md)): a game depends on the crates it needs, owns its loop and entity model, and calls in. The architecture enforces a hard boundary between a **headless, deterministic integer core** (`svet-world`, `svet-sim`, `svet-entity`, `svet-net`, `svet-assets`, `svet-script-wasm`) and **perceptual, non-deterministic layers** (`svet-render`, `svet-runtime`, `svet-audio`, `svet-app`).

This page is the living visual reference for the engine, organized from high-level crate boundaries down to individual GPU passes and runtime message flows.

## Map of Diagrams

| Layer / View | Type | Covers |
|---|---|---|
| [Zoom 0 — Workspace & Crate Dependency Graph](#zoom-0--workspace--crate-dependency-graph) | `flowchart` | Crate DAG, determinism boundary, apps and world generators |
| [Zoom 1 — Runtime Threads, Processes & Deployment](#zoom-1--runtime-threads-processes--deployment) | `flowchart` | OS threads, lock boundaries, IPC, sandboxed Wasm, tester launcher |
| [Zoom 2 — Voxel Storage, Streaming & GPU Mirror](#zoom-2--voxel-storage-streaming--gpu-mirror) | `flowchart` + `stateDiagram-v2` | Brick map, `ChangeCursor` feed, VRAM mirror pools, chunk residency and edit overlay |
| [Zoom 3 — GPU Frame Pipeline](#zoom-3--gpu-frame-pipeline) | `flowchart` | Complete `svet-render` pass graph from sky LUTs and far raster through 3D sun, liquids, FSR 2 and present |
| [Flow A — Deterministic Edit & Replication Lifecycle](#flow-a--deterministic-edit--replication-lifecycle) | `sequenceDiagram` | One dig/edit from client input through server, logic, `WorldWriter`, `OpLog` and reader fan-out |
| [Flow B — Live Background GI Bake Loop](#flow-b--live-background-gi-bake-loop) | `sequenceDiagram` | Non-blocking `BakeThread`, GPU `bake.wgsl` submits, `LightStore` writes and landing fades |
| [Flow C — Entities, Simulation, Assets, Audio & DST](#flow-c--entities-simulation-assets-audio--dst) | `flowchart` | Satellite subsystems hanging off the shared world and the deterministic simulation harness |
| [Flow D — Editor, Agent CLI & Verification Loop](#flow-d--editor-agent-cli--verification-loop) | `flowchart` | Shared human/agent control surface: `svet-editor`, `--inspect`, `svet-tester`, headless goldens and profilers |

---

## Zoom 0 — Workspace & Crate Dependency Graph

```mermaid
flowchart TB
    subgraph CORE["Deterministic Core — no GPU, no wall clock, no unseeded RNG"]
        direction TB
        WORLD["svet-world\nBrick map · integer edits · streaming\nfar clipmap · prefabs · op log"]
        SIM["svet-sim\nCylinder sweep · character\ncontroller · surface crawler"]
        ENTITY["svet-entity\nRigid voxel parts · fixed-point\nposes · clips · sockets"]
        ASSETS["svet-assets\n.vox · .rig · .voxtext\nmaterial tables"]
        NET["svet-net\nServer tick · OpLog · InputLog\nChannel · shared/owned clients"]
        WASM["svet-script-wasm\nwasmtime host · WASI clocks\nfuel & memory caps"]
        DST["svet-dst (dev)\nSeeded fault scenarios\ninvariants · ddmin shrinker"]

        SIM --> WORLD
        ENTITY --> WORLD
        ASSETS --> WORLD
        ASSETS --> ENTITY
        NET --> WORLD
        WASM --> NET
        WASM --> WORLD
        DST --> WORLD
        DST --> NET
        DST --> SIM
    end

    subgraph PERCEPTUAL["GPU, Audio, Runtime & Shell — perceptual / hardware-facing"]
        direction TB
        RENDER["svet-render (wgpu + WGSL)\nGPU mirror · compute march · far raster\n3D sun · baked GI · liquids · FSR 2"]
        RUNTIME["svet-runtime\nStreaming radius · light queue step\nstartup stages · inspect server · tick"]
        AUDIO["svet-audio (cpal)\nHRTF mixer · occlusion probes\nearly reflections · FDN reverb"]
        APP["svet-app (optional)\nwinit window · input · surface"]

        RENDER --> WORLD
        RENDER --> ENTITY
        RUNTIME --> WORLD
        RUNTIME --> RENDER
        RUNTIME --> ENTITY
        APP --> RENDER
        APP --> WORLD
        AUDIO --> WORLD
    end

    subgraph APPS["Apps & Scene Generators"]
        direction TB
        TERRAIN["apps/terrain\nfBm · warp · basin erosion"]
        RUINS["apps/ruins\nEroded canyon & lake source"]
        CASTLE["apps/castle\nInteger Gothic fortress"]
        FLY["apps/flythrough\nEngine testbed & logic"]
        EDITOR["apps/editor (svet-editor)\negui panels around live view"]
        TESTER["apps/tester (svet-tester)\nMulti-scene bench launcher"]

        TERRAIN --> WORLD
        RUINS --> TERRAIN
        RUINS --> ASSETS
        CASTLE --> ASSETS
        CASTLE --> SIM
        FLY --> RUNTIME
        FLY --> APP
        FLY --> AUDIO
        FLY --> NET
        FLY --> RUINS
        FLY --> CASTLE
        FLY -.->|"feature: wasm"| WASM
        EDITOR --> FLY
        EDITOR --> RUNTIME
        TESTER --> FLY
    end
```

- **Strict determinism boundary:** Everything inside the deterministic core links no graphics API, reads no wall clock, uses integer or fixed-point (`1/256` voxel) coordinates, and rejects `HashMap`/`HashSet` iteration order in results (`#![deny(clippy::iter_over_hash_type)]`). The same edit sequence yields bit-identical voxels and `EditResult`s across Linux, Windows and macOS ([ADR-0001](adrs/0001-rust-library-workspace-wgpu-compute-ray-marching.md), [ADR-0130](adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)).
- **No gameplay concepts in `crates/`:** Materials carry opaque consumer-defined `payload` and `hardness` fields; world rules and scene generators live in `apps/` or the consumer's repository ([docs/consumer-guide.md](consumer-guide.md)).
- **Composable runtime glue:** `svet-runtime` packages the per-frame policies (`RadiusRule`, light queue step, startup stages, entity pool recovery, inspect server) as callable parts rather than an owned game loop ([ADR-0107](adrs/0107-the-engines-run-time-policy-lives-in-a-svet-runtime-crate-of-parts-the-game-calls-from-its-own-loop.md)).

---

## Zoom 1 — Runtime Threads, Processes & Deployment

```mermaid
flowchart LR
    subgraph PROC["Engine Process (flythrough, svet-editor, or consumer game)"]
        direction TB

        subgraph MAIN["Main / Render Thread"]
            LOOP["Frame Loop (winit or headless)\nInput · fixed tick · Server::tick"]
            WRITER["WorldWriter & Residency\nExclusive world mutation"]
            SYNC["GpuWorld::sync & Frame::encode\nwgpu queue submits · egui / HUD"]
            LOOP --> WRITER
            WRITER --> SYNC
        end

        subgraph WORKERS["Streamer Worker Pool (svet-world)"]
            GEN["Chunk & Clip Generation\nWorldSource · mips · overlay\nClipMeshPrep · disk spill"]
        end

        subgraph BAKE["Bake Thread (svet-render)"]
            BQUEUE["BakeQueue\nFace listing · priority order\nround accumulation"]
        end

        subgraph AUD["Real-Time Audio Thread (cpal)"]
            MIXER["HRTF Mixer + FDN Reverb\n256-frame blocks · zero alloc"]
        end

        subgraph SANDBOX["Optional Wasm Sandbox"]
            WGUEST["wasmtime Component\nwasm32-wasip2 Logic\ntick clocks · seeded RNG · fuel"]
        end

        MAIN <-->|"Job queue / mpsc Done"| GEN
        SYNC -->|"1-slot coalescing inbox"| BQUEUE
        BQUEUE -->|"Byte-bounded outbox\nwrite lists & bake submits"| SYNC
        LOOP -->|"Lock-free Command ring"| MIXER
        MIXER -->|"Recycler (dropped state)"| LOOP
        LOOP <-->|"Wire-encoded Op / OpResult"| WGUEST
        SYNC -->|"wgpu commands"| GPU["GPU Driver\nVulkan · DX12 · Metal\nLavapipe / WARP (headless)"]
    end

    subgraph EXT["External Processes & Tools"]
        AGENT["Agent CLI / nc\nLine protocol"]
        TESTAPP["svet-tester\nSpawns per-scene runs\nzips system.json + reports"]
        TRACY["Tracy Profiler\n(--features profiler-tracy)"]
    end

    AGENT <-->|"--inspect 127.0.0.1:8586\nUTF-8 tab-separated TCP"| LOOP
    TESTAPP -->|"Child process + run.json"| LOOP
    LOOP -.->|"Localhost trace stream"| TRACY
```

- **Non-blocking render thread:** Heavy generation runs on `Streamer`'s worker pool; GI baking runs on a dedicated `BakeThread` behind a one-slot coalescing inbox and byte-bounded outbox so locks are held only for swaps, never across a bake step ([ADR-0083](adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md)).
- **Real-time audio safety:** `cpal`'s device callback owns `Mixer`, drains commands at the top of each 256-frame block, and never allocates or frees; dropped buffers return to the game thread via `Recycler` ([ADR-0006](adrs/0006-hrtf-source-and-audio-thread-model.md)).
- **Single-process editor, shared IPC:** `svet-editor` runs `egui-wgpu` on the engine's own `wgpu::Device` and talks to the run in-process using the same line protocol that `--inspect` exposes over loopback TCP ([ADR-0115](adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md)).

---

## Zoom 2 — Voxel Storage, Streaming & GPU Mirror

### 2a. Spatial Data Hierarchy & VRAM Mirror

```mermaid
flowchart LR
    subgraph CPU["CPU World (svet-world) — shared Arc behind single writers"]
        direction TB
        WWR["WorldWriter & Residency\nExclusive mutators"]
        STORE["ChunkStore\n64^3 Chunks (per-chunk RwLock)\n8^3 Bricks: Uniform or packed Full"]
        DERIVED["Derived CPU Views\nCoarseGrid (8^3 cells) · WalkableMap\nChunkMips (3 LOD levels)"]
        CLIPS["Far-Field ClipChunks\n3 clip levels out to 1 km\npatched by Edit Overlay"]
        FEED["ChangeIndex + Edit Brick Ring\nMonotonic generation per chunk"]

        WWR --> STORE
        WWR --> CLIPS
        WWR --> FEED
        STORE --> DERIVED
    end

    subgraph GPUWORLD["GPU Mirror (svet-render::GpuWorld) — VRAM reserved once at creation"]
        direction TB
        CURSOR["ChangeCursor + Pending Queue\nOrdered by d^2 · 6 ms sync budget"]
        BELT["Staging Belt\nAsync copy commands"]
        TABLE["ChunkTable (Toroidal)\nNear window + 3 Clip windows\nEMPTY · LOD · CLIP_UNIFORM bits"]
        POOL["Sharded Brick Pool (MAX_SHARDS)\n4096-unit pages · size-classed bins\npacked mask + palette + bit planes"]
        EMIT["LightSample Buffer\nExposed emissive voxel faces"]
        MESH["Far MeshPool + Index Buffer\nBest-fit quad bins (6 facing runs)"]
        COLS["ColumnMap + LevelColumns\nSky horizon & aerial open-weight"]

        CURSOR --> BELT
        BELT --> TABLE
        BELT --> POOL
        BELT --> EMIT
        BELT --> MESH
        BELT --> COLS
    end

    FEED -.->|"Pull max entries / sync"| CURSOR
    STORE -.->|"Read packed bricks"| BELT
    CLIPS -.->|"StreamEvents + ClipMeshPrep"| BELT
    DERIVED -.->|"LOD mips"| BELT
```

- **Brick representation:** Each `8^3` brick is either `Uniform` (one `u16` material ID) or packed `Full` (64-byte opaque bitmask, up to 16-entry palette, 0/1/2/4 bit planes or `Wide` `u16` class, plus an optional translucent mask). The GPU pool stores the exact same packed layout without widening ([ADR-0002](adrs/0002-brick-map-layout-and-per-chunk-locked-access.md), [ADR-0012](adrs/0012-mask-first-brick-with-per-brick-palette-planes.md)).
- **Single-writer, multi-cursor sync:** `World::into_writer` hands out one `WorldWriter` (voxels) and one `Residency` (chunk presence). Every reader (primary `GpuWorld`, secondary view, tests) tracks its own `ChangeCursor` over the bounded change index and edit brick-mask ring ([ADR-0106](adrs/0106-the-world-is-written-through-a-writer-it-was-moved-into-and-each-reader-follows-its-changes-by-its-own-cursor.md)).
- **Fixed VRAM ceiling:** `GpuWorld` allocates its sharded brick pool, chunk records, light-sample table and far quad pool once at startup under `GpuWorldConfig::budget_bytes`; no pool buffer ever reallocates mid-flight ([ADR-0004](adrs/0004-palette-narrowed-sharded-brick-pool.md), [ADR-0013](adrs/0013-mirror-reserves-its-vram-budget-up-front.md), [ADR-0022](adrs/0022-mirror-uploads-through-a-staging-belt-and-copy-commands.md), [docs/nfr.md](nfr.md)).

### 2b. Chunk Residency & Edit Overlay Lifecycle

```mermaid
stateDiagram-v2
    [*] --> NonResident
    NonResident --> CleanFull: d^2 within r_full (WorldSource)
    NonResident --> LodOnly: d^2 within r_lod (build mips + Keep)

    CleanFull --> EditedFull: WorldWriter::apply / stamp
    EditedFull --> EditedFull: Subsequent edits + EditOverlay patches ClipChunks

    CleanFull --> LodOnly: d^2 past r_full + hysteresis (worker builds mips)
    EditedFull --> LodOnly: d^2 past r_full + hysteresis (keep dirty flag)
    LodOnly --> CleanFull: d^2 within r_full (promote from Keep or load)

    CleanFull --> NonResident: Evict unedited chunk
    LodOnly --> NonResident: Evict unedited chunk (drop Keep)
    EditedFull --> Persisted: Evict edited chunk (RAM or disk spill)
    LodOnly --> Persisted: Evict edited chunk
    Persisted --> EditedFull: Re-enter r_full (restore, never regenerate)
```

- **Hysteresis prevents thrashing:** Chunks enter full detail inside `r_full`, demote to LOD-only past `r_full + hysteresis`, and evict past `r_lod + hysteresis`. A bounded RAM `Keep` retains generated LOD chunks for instant promotion ([ADR-0003](adrs/0003-sphere-residency-with-lod-ring-and-edit-persistence.md), [ADR-0111](adrs/0111-an-lod-load-keeps-its-chunk-for-promotion.md)).
- **Edits never vanish:** Evicted edited chunks move to `Persisted` (RAM or spill files) and are restored rather than regenerated. Simultaneously, `Streamer::note_edits` builds updated mips in the edit overlay and patches every overlapping far-field `ClipChunk` ([ADR-0028](adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)).

---

## Zoom 3 — GPU Frame Pipeline

```mermaid
flowchart LR
    subgraph S1["1. Sky LUTs & Far Prepass"]
        direction TB
        SKYLUT["Sky LUTs\ntransmittance · multiscatter\nview · irradiance"]
        FARSUN["far_sun (dirty tiles)\nSun-invariant prefiltered\nfar normals + L3 mips"]
        FARRAST["far raster\nClip-level MeshPool quads\ndepth · plane · record"]
    end

    subgraph S2["2. Visibility & Aerial"]
        direction TB
        HIT["hit (compute)\nNear brick march + entities\nadopt far raster · liquid_rec"]
        AERIAL["sky aerial\nAerial perspective LUT"]
        HIT --> AERIAL
    end

    subgraph S3["3. Direct, Baked & Indirect Light"]
        direction TB
        GRAD["gradient\nStrata lambda"]
        SUNHALF["sun_half (Portable only)\nHalf-res 3D sun visibility"]
        LIGHT["light (shade.wgsl)\nUnified 3D sun walk L0..L3\nglass Beer-Lambert · direct\nLightStore baked GI read"]
        TEMP["temporal + atrous\nHistory · sky rays · fades\noptional variance & spatial filter"]
        PROBES["probes & gather\nScrolling irradiance volume\nfor dynamic lamp bounce"]

        SUNHALF -.-> LIGHT
        LIGHT --> TEMP
        TEMP --> PROBES
    end

    subgraph S4["4. Liquids & Composite"]
        direction TB
        LIQUID["liquid (lazy)\nGerstner waves · reflections\nrefractions · underwater optics"]
        COMP["composite\nCombine direct, indirect, sky\naerial haze, glass, liquids & marks"]
        LIQUID --> COMP
    end

    subgraph S5["5. Upscale, Post & Present"]
        direction TB
        FSR["FSR 2 (compute)\ninput · SPD · reconstruct\ndepth clip · lock · accumulate"]
        BLOOM["bloom (dual-filter)\nthreshold · down · up"]
        TONE["fsr2 rcas · fsr2 tone\nSharpen & tone map"]
        EXP["exposure\nAuto-exposure state"]
        OUT["present + HUD / egui\nSwapchain or headless PNG"]

        FSR --> BLOOM
        BLOOM --> TONE
        TONE --> EXP
        EXP --> OUT
    end

    SKYLUT --> AERIAL
    SKYLUT --> LIGHT
    FARSUN --> LIGHT
    FARRAST --> HIT
    HIT --> GRAD
    HIT --> SUNHALF
    HIT --> LIGHT
    HIT --> LIQUID
    AERIAL --> COMP
    GRAD --> TEMP
    PROBES --> COMP
    COMP --> FSR
```

- **Unified 3D direct sun across near and far:** `light` (`shade.wgsl`) walks the already-resident 3D brick and clip-level hierarchy (`L0` near bricks → `L1..L3` clip chunks) with translucent glass absorption (`STYLE_ABSORB`), paired with sun-invariant prefiltered far normals from `far_sun` and an automatic half-res `sun_half` prepass on `Profile::Portable` ([ADR-0121](adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md), [ADR-0122](adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)).
- **Zero-cost lazy liquids & pass coalescing:** Dry worlds allocate zero full-resolution liquid buffers (`liquid` is skipped); wet worlds activate `liquid_rec` + Gerstner wave reflection/refraction/underwater shading ([ADR-0029](adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)). Untimed frames coalesce consecutive compute dispatches into one `wgpu::ComputePass`, splitting only for texture copies (`crates/svet-render/src/frame/encode.rs`).
- **One upscaler, named profiles:** Lighting runs at internal render resolution, FSR 2 is the sole upscaler with dual-filter bloom between accumulate and RCAS/tone, and all quality knobs live in one `RenderSettings` struct with named profiles (`Floor`, `Portable`, `Performance`, `High`, `Rich`) ([ADR-0055](adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md), [ADR-0086](adrs/0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md), [ADR-0096](adrs/0096-bloom-is-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md), [ADR-0113](adrs/0113-lighting-runs-at-the-render-resolution-fsr-2-is-the-one-upscaler-and-prefiltered-light-passes-around-the-spatial-filter.md)).

---

## Flow A — Deterministic Edit & Replication Lifecycle

```mermaid
sequenceDiagram
    participant C as Client (svet-net)
    participant S as Server (svet-net)
    participant L as Logic (Native or Wasm)
    participant W as WorldWriter (svet-world)
    participant R as Readers (Sim / Streamer / GpuWorld / Bake)

    C->>S: Opaque input bytes via Channel
    S->>S: Record in InputLog at tick N
    S->>L: Logic::tick(inputs, Host)
    L->>W: Host::apply(Op: EditOp / Stamp / Collapse)
    W->>W: Integer voxel edit in ascending chunk order
    W->>W: Advance ChangeIndex + edit brick ring
    W-->>L: EditResult (per-material counts + touched box)
    S->>S: Append Op + result to OpLog
    S-->>C: Broadcast Event::Applied(seq, Op, OpResult)

    Note over C: Owned client replays Op and asserts identical OpResult

    par Collision & Nav
        W-->>R: CoarseGrid & WalkableMap update from EditResult
    and Far-Field Overlay
        W-->>R: Streamer::note_edits patches far ClipChunks
    and GPU Mirror
        W-->>R: GpuWorld::sync pulls changed bricks via ChangeCursor
    and Live GI Bake
        W-->>R: BakeThread queues dig chunks; Frame holds dig fade box
    end
```

- **Operations, not diffs:** Every edit enters as a compact `Op` (`EditOp`, `Stamp`, `Drop`, `Remove`, `Pile`, or hydrostatic dig-flood) and returns a deterministic `EditResult` naming exact per-material voxel counts and the touched bounding box ([ADR-0007](adrs/0007-server-op-log-byte-channel-shared-and-owned-clients.md), [ADR-0008](adrs/0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md)).
- **Native / Wasm parity:** A logic crate implements `svet_net::Logic` once and compiles either natively or as a `wasm32-wasip2` component (`svet-script-wasm`); compound ops cross the WIT boundary via `svet_world::wire` bytes under strict fuel and memory caps ([ADR-0010](adrs/0010-game-logic-as-a-component-behind-a-logic-trait.md)).

---

## Flow B — Live Background GI Bake Loop

```mermaid
sequenceDiagram
    participant F as Render Thread (Frame)
    participant B as BakeThread (BakeQueue)
    participant G as GPU (bake.wgsl)
    participant L as LightStore (GPU Pool)

    F->>B: Send view, chunk changes & completed readbacks (1-slot coalescing inbox)
    B->>B: list_chunk_faces on read-only Arc world chunks
    B->>B: Order jobs: digs first, then view-weighted priority
    B->>B: Pack sample rounds + per-job candidate light tables
    B-->>F: Hand batch requests & finished write lists into bounded outbox
    F->>F: Drain outbox up to per-frame apply cap (never blocks)
    F->>G: Submit bake.wgsl workgroups (async ring up to IN_FLIGHT)
    G-->>F: Async readback completes frames later
    F->>L: Upload brick irradiance, 6-face sky tint & chunk summaries
    Note over F,L: temporal.wgsl cross-fades TABLE_FADING blocks & held dig boxes
```

- **Deterministic face convergence:** Each surface brick stores per-direction emissive irradiance and 6-face chromatic sky visibility/tint. Sample sequences depend only on face key and sample index, so records are independent of batching or arrival order ([ADR-0046](adrs/0046-static-emissive-light-is-baked-per-chunk-when-a-chunk-loads-or-changes.md), [ADR-0070](adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md), [ADR-0131](adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md)).
- **Smooth arrival & dig transitions:** Unbaked faces fall back to chunk summaries, graded sky horizon, or short-history sky rays; once a baked block lands, `temporal.wgsl` fades it in cleanly without stalling the frame ([ADR-0083](adrs/0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md)).

---

## Flow C — Entities, Simulation, Assets, Audio & DST

```mermaid
flowchart LR
    WORLD["Arc World\n(svet-world)"]

    subgraph ASSETS_G["Authoring & Import (svet-assets)"]
        FILES[".vox · .rig · .voxtext\nMaterialFile"]
        IMPORT["VoxScene · PaletteRows\nRig::build · runtime slab append"]
        FILES --> IMPORT
    end

    subgraph ENT_G["Voxel Entities (svet-entity -> svet-render)"]
        MODEL["Model (up to 32 rigid Parts)\nFixed3 + Q14 Quat poses\nClips · Blends · Sockets"]
        ERAY["CPU EntitySet::raycast\nGPU VolumePool + per-part culling"]
        MODEL --> ERAY
    end

    subgraph SIM_G["Deterministic Movement (svet-sim)"]
        SWEEP["Integer Cylinder & Sphere Sweeps\nConservative advancement"]
        CTRL["CharacterController (step/slide/climb)\nSurfaceMover (crawl on any face)"]
        SWEEP --> CTRL
    end

    subgraph AUD_G["Spatial Audio (svet-audio)"]
        PROBE["Acoustics Probes\nMaterial occlusion · early taps\nroom ray fan"]
        MIX["cpal Callback: SADIE II HRTF Mixer\nShared FDN Reverb + Recycler"]
        PROBE -->|"Lock-free Commands"| MIX
    end

    subgraph DST_G["Deterministic Sim Testing (svet-dst)"]
        SCEN["Seeded Scenarios\nWorld edits · net faults · walker · spill"]
        SHRINK["Step Invariants + ddmin Shrinker\nReproducible .dst files"]
        SCEN --> SHRINK
    end

    IMPORT -->|"Prefabs & MaterialTable"| WORLD
    IMPORT -->|"Models & Clips"| MODEL
    WORLD --> SWEEP
    WORLD --> PROBE
    WORLD -.->|"World ray limit first"| ERAY
    WORLD --> SCEN
    SIM_G --> SCEN
```

- **Entities stay decoupled from world voxels:** Rigid parts are posed in fixed point (`Fixed3` + Q14 quaternions) with child sockets and per-part leaf culling; the consumer queries world then entities on CPU, while `svet-render` traces `VolumePool` in `hit` and entity sun shadows in `light` ([ADR-0050](adrs/0050-entities-are-posed-voxel-volumes-in-their-own-pool-traced-after-the-world-march.md), [ADR-0123](adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md), [docs/entities.md](entities.md)).
- **Live asset import without world reload:** Runtime `.vox` import appends new material rows into a fixed-capacity material slab ([ADR-0125](adrs/0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)).
- **Acoustics read the material table directly:** Occlusion, early reflections and room-size estimation for the shared FDN reverb trace against `svet-world` using material acoustic properties, converting voxels to metres via `World::voxel_size()` ([ADR-0006](adrs/0006-hrtf-source-and-audio-thread-model.md), [ADR-0015](adrs/0015-late-reverb-as-a-shared-fdn-from-a-listener-ray-fan.md)).
- **Simulation testing catches cross-crate bugs:** `svet-dst` drives world edits, streaming spill, character sweeps and fault-injected channels under one seed, checking invariants after every step and shrinking failures to minimal `.dst` reproducers.

---

## Flow D — Editor, Agent CLI & Verification Loop

```mermaid
flowchart LR
    RUN["flythrough Run Engine\nRender · Stream · Server · Profiler"]

    subgraph HUMAN["Human Workflows"]
        ED["svet-editor (apps/editor)\negui hierarchy · searchable inspector\nRMB-fly viewport · profiler tab"]
        TRACY["Tracy Live Viewer\n(--features profiler-tracy)"]
        TESTER["svet-tester Launcher\nInteractive scenes or bench zip"]
    end

    subgraph AGENT["Headless & Automated Agent Workflows"]
        PROTO["--inspect 127.0.0.1:8586\ntree · scene · set · rows · watch"]
        HEADLESS["--headless --settled-start\nLavapipe / WARP · JSON run.json"]
        SHOTS["scripts/shoot-images.mjs\nReproducible docs/images/shots.json"]
        PROF["--profiler-dump DIR\nChrome trace + scripts/profile-top.mjs"]
    end

    ED <-->|"In-process inspect session"| RUN
    PROTO <-->|"Loopback TCP line protocol"| RUN
    RUN -->|"GPU PassTimer + PuffinCollector"| ED
    RUN -.->|"Tracy client stream"| TRACY
    TESTER -->|"Spawns child runs"| RUN
    RUN --> HEADLESS
    HEADLESS --> SHOTS
    RUN --> PROF
```

- **One control plane for humans and agents:** `svet-editor` builds its panels dynamically from `tree` and `scene` replies over the same tab-separated protocol an agent drives over `--inspect`, with zero duplicated settings definitions ([ADR-0115](adrs/0115-the-editor-is-one-window-egui-panels-around-the-run-in-one-process.md), [ADR-0124](adrs/0124-editor-viewport-interaction-is-rmb-fly-with-uv-cropped-resize-and-embedded-hud-suppression.md), [docs/flythrough.md](flythrough.md)).
- **Built-in profiling & reproducible stills:** `--features profiler` feeds both `svet-editor`'s in-process profiler tab and headless `--profiler-dump` trees diffed by `scripts/profile-top.mjs`; `--features profiler-tracy` streams full frame captures to Tracy ([ADR-0126](adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md), [docs/profiling.md](profiling.md)).

---

## Further Reading

- [Consumer Guide](consumer-guide.md) — compiled, CI-verified examples for each crate.
- [Development Guide](development.md) — workspace layout, build prerequisites, CLI flags and CI gates.
- [Budgets & NFRs](nfr.md) — frame-time targets, VRAM caps, edit-cost budgets and hardware readings.
- [Architecture Decision Records](adrs/README.md) — every accepted tradeoff and rejected alternative.
- [Roadmap](roadmap.md) — milestone status and planned crates.
