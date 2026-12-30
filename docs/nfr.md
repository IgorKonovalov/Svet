# Non-functional requirements

The budgets the engine is held to. Every "fast", "large" and "stable" claim maps to a figure
below; a figure is a **proposal until measured**. Each line carries its standing (met, missed,
guess, or not read), latest reading, commit, hardware and command. Full histories and conditions
live in `docs/nfr/0N-*.md`; this page holds current standings only (`<= 5,500` words, enforced by
`scripts/check-nfr-words.mjs`).

Written 2026-10-16; cut to standings 2026-12-01 (`9a1613b8`), trimmed 2026-12-19 (Plan 0168) and
2026-12-30 (`v0.104.0`), and updated 2026-12-25 for
[ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md).

## 1. Hardware

| | Baseline (the floor) | Dev reference | Portable preset & untimed targets (ADR-0130, ADR-0136) |
|---|---|---|---|
| GPU | 2019 mid-range desktop discrete GPU: GTX 1660 / RX 5600 class, 6 GB VRAM, Vulkan 1.2, no RT hardware | NVIDIA RTX 3080 Laptop, 8 GB | `Profile::Portable`: low-VRAM preset (`<= 1.26 GiB`, `1280x720`, FSR 2 scale 2). iGPUs (incl. RADV RENOIR) and Apple Metal carry no frame-time gate |
| CPU | 4 cores / 8 threads | 16 threads (AMD Ryzen 9 5900HS) | 4–8 cores (Apple Silicon / Intel macOS) |
| RAM | 16 GB | 30 GB | 8–16 GB (shared on iGPU / Apple Silicon) |
| OS | Linux (Vulkan), Windows (Vulkan/DX12 via `wgpu`) | Arch Linux, Wayland | macOS 13+ (`aarch64` & `x86_64` Metal; build, CI & unsigned `svet-tester`, ADR-0130) |

Every figure names its adapter. **The baseline card is not acquired** (owner, 2026-10-21): floor
figures read on the RTX 3080 Laptop dev reference against §2's discrete lines. Under
[ADR-0136](adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md),
frame-time gates cover discrete GPUs (`Floor`/`Rich`) only; iGPUs (`RADV RENOIR`, untimed
Vulkan/Wave64 checks) and macOS Metal carry no gate (historical RADV readings in
[`02-frame-budget.md`](nfr/02-frame-budget.md) and [`07-startup-and-build.md`](nfr/07-startup-and-build.md)).

## 2. Frame budget

Target: **60 fps at 1080p output** on the discrete baseline, upscaler allowed. Held per render
profile (`svet_render::Profile`, ADR-0055, ADR-0136): **Floor** (1080p, FSR 2 at 2 from `960x540`,
lighting at render resolution, ADR-0113) is the **16.6 ms** gate split below; **Rich** (Floor plus
rich look forms, ADR-0090) is **16.6 ms** on the RTX 3080 Laptop; **Portable** (720p, FSR 2 at 2,
`<= 1.26 GiB` VRAM), **Performance** and **High** carry no frame-time gate. Read via `flythrough
--headless --source outdoor|ruins|cave --render 1920x1080 --adapter NVIDIA --profile P` and tester
benches (`--path <scene> --report DIR`); release, exclusive perf lock, quiet unless marked loaded.
Full history: [`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md).

| Floor line | ms | RTX 3080 Laptop (dev reference) |
|---|---|---|
| Streaming, upload, light extraction (CPU and copies) | 1.0 | p50 **met** 0.018 ms interactive `beach` (`51d7f471a`, Plan 0204, `18,186` frames), 0.02 ms `--path outdoor`, 1.24 ms `--path ruins`; `update + poll + sync` p99 on `--path` (`51d7f471a`, Floor 1080p, exclusive): **missed** 18.69 ms outdoor (`sync_us` p99 14.68 ms, `far_us` p99 6.12 ms, max 52.76 ms), 27.04 ms ruins (`sync_us` p99 17.87 ms, `far_us` p99 6.31 ms, max 72.12 ms; `0` frames `> 100 ms` on `beach` & tester paths) |
| Primary rays (DDA, full detail + far raster) | 3.0 | **met** across Floor (`b6e97c2f2` 5-level clipmap, loaded: indicative): `far raster + hit` **2.114 ms** (`1.112+1.002`) outdoor `08:00`, **2.205–2.210** ruins `lake`, **1.359–1.368** `5 cm` `notre-dame`, **1.767** castle `nave` (`fdafa4f8`), **0.894** `specimens` (`bc7c5a8d3`), **0.521** cave (`87611731`); sub-voxel grass (`b8095820f`, Plan 0127, `R=32 m`): `hit` **1.776** meadow / **1.634** (`far+hit` **2.700 ms** met) `ruins`, `svfill` **0.000**; sub-voxel vines (`53ddb56a8`, Plan 0174, `Vines` default, `wind 3`): `hit` **1.962–2.049** (`+0.059` vs `off`, `gpu` **12.29–12.71 ms**) `grove`, **1.970–2.006** (`far+hit` **2.37–2.41 ms** met, `+0.026`) `ruins facade`, `svfill` **0.000**; `mountains lake` `4.832` |
| Lighting (3D sun walk, list-light shadows, baked read) | 4.0 | **met** (`fdafa4f8`, loaded: indicative): `gpu:light` **1.752 ms** outdoor `08:00`, **2.451 / 2.458 ms** ruins `lake 12:00 / 00:00`, **1.247 ms** castle `nave 12:00`; GGX + reflections (`497c8bc6`, Plan 0173): castle `crossing` **2.367**, `nave` **2.030**, `approach` **3.250**, `hall` **0.697 ms**; 16 / 36 entity sun shadows **met** 3.104 / 3.613 ms (`Plan 0163`) |
| Denoise (temporal + spatial) | 2.0 | **met** (`fdafa4f8`, loaded: indicative): `temporal + atrous` **0.907 ms** (`0.635 + 0.272`) outdoor `08:00`, **1.214 / 1.216 ms** ruins `lake 12:00 / 00:00`, **0.869 ms** castle `nave 12:00`, **0.508 ms** cave (`6ad8000c`); Plan 0110 (`STORE_FADING = false` + `f32` cuts, RTX 3080 ABBA): `ruins lake 12:00` `temporal` **0.948 -> 0.792 ms** (`-16.5%`) Floor / **0.953 -> 0.795 ms** (`-16.6%`) Rich |
| Live bake's slice: 1.0 settled, 1.5 while in view waits | 1.0 | **met**: settled `gpu:bake` p50 **0.990–0.999 ms** (`f2a4086d`); in-view waits p50 0.76–0.80, p99 1.2–1.3 (`cde2e966`) |
| Upscale (FSR 2), tone map, post | 3.0 | **met** across Floor (`df56f8821`, Plan 0167): `crystals` **1.682 ms**, `ruins lake 17:30` **1.721–1.727 ms** Floor (**1.742–1.745** Rich), outdoor `08:00` **2.363 ms** (`fdafa4f8`), LRO moon `comp` **0.315–0.320 ms** (`b764a93a2`, Plan 0209), castle `nave` **1.893** / `hall` **1.569 ms** (`497c8bc6`); Plan 0110 (`ADR-0088`, RTX 3080 ABBA `ruins lake 12:00`): `composite` **0.285 -> 0.168 ms** (`-41.1%`), `f16` `bloom` **0.428 -> 0.315 ms** (`-26.3%`) Floor / **0.444 -> 0.322 ms** (`-27.6%`) Rich |
| Headroom (entities, volumetrics, liquids, game work) | 2.6 | drawn on (Floor / Rich 1080p, **met**): froxels **0.376–1.448 / 0.517–2.511 ms** (`c2b49862`, Plan 0180; `14` fire plumes **+0.428 / +0.709 ms**, `4fcf740d3`, Plan 0181; Plan 0110 `froxel depth` **0.185 -> 0.130 ms** `-29.7%` Floor / **0.183 -> 0.132 ms** `-27.7%` Rich); clouds **0.339 / 0.371–0.372 ms** (`49ae2a1d8`, Plan 0187); weather **0.093–0.119 ms** settled (`0.378` streaming, `fd8dbfd65`, Plan 0036) + `StormFront`/bolt **+0.16–0.17 ms** (`0.006 ms` bolt peak, Plan 0182); `FarSkirt` **0.046–0.047 ms** `mountains`/`ruins` (`1b27df8c9`, Plan 0202) & **0.422–0.738 ms** `nepal` (`f7849e913`, Plan 0203); `water wave` **0.033–0.039 ms** (`13880005`); `liquid` **0.298–0.304 / 0.412–0.419 ms** `ruins lake`, **2.454–2.522 / 2.830–2.909 ms** `beach shore`, **1.14 / 2.16 ms** submerged `reef` (`05148cffb`, Plan 0207); `64K` sleeping / `4K` burst rubble **0.434–0.661 ms** (`0.000` idle, Plan 0196); `EntityMirror` `36` spiders `hit` **3.169 ms** (`3b7505b9`), `64` slimes **3.406 / 3.725 ms** (`ef90746a`), `64` spiders **4.254 ms** (`ec88822b`, CPU `tick` **0.873 ms** `13f92267`) |
| **The frame: GPU p50 / wall p50** | 16.6 | **met** across Floor (settled, loaded: indicative; `b6e97c2f2` 5-level): `gpu` **2.67–2.69 ms** cave (`b8095820f`), **3.55** `crystals` (`df56f8821`), **6.75** `specimens` (`bc7c5a8d3`), **7.25** castle `nave` (`fdafa4f8`), **9.71–9.75** `notre-dame parvis` (**10.73–12.39** stained glass `22:00`, `b0e85f8c5`), **10.44** outdoor `08:00` (**10.20** `FungalGrove`, **12.07** `biomes`, `43e718cdb`), **11.06–11.09** ruins `lake` (**12.66** with grass, **13.15–13.27** `meadow`, `b8095820f`; Plan 0110 ABBA `ruins lake 12:00` **12.16 ms** `-0.52 ms` vs `ab4f12741`, `outdoor` 1440p **15.78 ms** `-0.70 ms`), **7.54–11.17** `nepal` (`summit`..`tarn`, `f7849e913`), **14.62–14.97** `beach shore` (`05148cffb`), **16.42** `mountains lake` |
| In view landed after first world frame (<= 10 s) | | forest **missed** 17.9-19.0 s, hills **met** 6.5 s (`cde2e966`) |
| Residency empty after first world frame (<= 60 s) | | **met** 23-29 s (`cde2e966`) |
| Submits fed >= 0.85 of drain slice while in view waits | | **missed** 0.58-0.61 (`cde2e966`) |
| Frames over 33.3 ms / min on tester paths (quiet): <= 5, none > 100 ms | | **met** at 720p: cave 0, castle 3.8, outdoor 0 (`1829ac16`); unread at 1080p/1440p with far field |
| `alloc` p99 <= 3.0 ms (tester `--path`, sync budget not binding) | | **missed** (`51d7f471a`, Plan 0204, `sync_budget_time = 6 ms` binding): `alloc_us` p99 reads `4.62 ms` outdoor / `4.71 ms` ruins (`3.23–3.72 ms` `notre-dame`, p50 `0.02 ms` via 32-shard `ImagePool` & `u64` `PoolAlloc`) |
| `light place` p99 < 2 ms in an evicting glide | | **missed** 6.34 ms in quiet evicting cave glide (Plan 0117); **met** on `--path crystals` (`df56f8821`, `2.54M` demand) **0.545 / 1.001 ms** p50/p99 and `--path cave` (`e04bee86`) 1.415 ms |
| Bake thread outbox (<= 8 MiB) and books shadow (guess 0.5 MB) | | not read: nothing prints either (`cde2e966`) |
| Frame profiler overhead: off within spread; `profiler` < 0.2 ms CPU p50 at ~300 scopes/frame | 0.2 | off **met**; on: level **+0.09 ms** (227 scopes, **met**), cave +0.52 ms (4522 scopes, inside spread, `ea5b2fb8`, `ScopeInterner` `4098b3d5`) |
| Live queue step (`light queue: step`) | 1.0 | **met** in 4/6 quiet runs at 0.76-1.01 ms (`ed3097f6`), level 0.117 ms (`ea5b2fb8`); cave glide 1.55-1.69 ms (`beeec1dc`, loaded); `ruins` flight p50 2.87 ms (`a50497fc`) |
| Streamed cave main-thread frame mean (`--source cave --glide 300`, bake thread on) | 16.6 | **met** 16.14-16.67 ms quiet (`a094dfa2`); frame CPU p50 14.6-15.2 ms (`beeec1dc`, loaded) |
| `svet-editor` vs bare fly-through (ADR-0115; +0.3–1.0 ms CPU, < +0.3 ms GPU) | | **met** (Floor 1080p `ruins`, loaded: indicative): `egui` CPU **+0.50 ms** (`frame CPU` `+0.061..+0.239 ms` with belt `0c6a9385`), `egui` GPU **0.040–0.042 ms** p50 (`e3f559e1`, `bc7c5a8d3` `Tab::Specimens`); `Profiler` / Timing HUD closed **+0.0 ms**, open **+0.291 / +0.136 ms** CPU (`74595597`, `220b082e`), replay tap `gpu:thumb` **0.004–0.006 ms** (`c2e4c7ea`); `flythrough` `gpu:hud` **0.0512 ms** (`0c6a9385`) |

Open misses:

- Streaming `update + poll + sync` p99 and `alloc` p99 on flight paths (`a50497fc` cut `far_us` p99 `-38.1%`, `far scroll` `-68.6..-77.4%` and `copy_us` p50 `16 -> 4 µs`; `alloc_us` p99 remains bounded by `sync_budget_time = 6 ms`).
- In-view landed (forest) and submits fed (`cde2e966`), plus evicting-glide `light place` re-read.

Floor's `bake.slice` is `1.5 ms` while in view waits versus the `1.0 ms` settled line (accepted at
Plan 0069). **Rich profile's 16.6 ms split** on RTX 3080 Laptop (1080p, FSR 2 at 2; ADR-0090,
`fdafa4f8` uncapped, loaded: indicative; history in [`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md)):

| Rich line | ms | RTX 3080 Laptop |
|---|---|---|
| Floor profile's work, as read on this card | 8.0 | **met** on castle `nave` **7.250 ms** (`fdafa4f8`) and submerged lake 8.475 (`c168c63d`); **over** on outdoor `08:00` **8.987 ms** and ruins `lake` **11.072–11.238 ms** (`fdafa4f8`, absorbed by Rich headroom below 16.6 ms) |
| Rich forms (`SMOOTH_NORMAL`, `192x108x64` froxels, `FullTrace` liquid, glossy march, AO ramp, 5-level bloom, sub-brick shadow dapple) | 6.0 | **met** (`fdafa4f8` Rich minus Floor): `+0.821 ms` castle `nave`, `+1.415 ms` outdoor `08:00`, `+1.408–1.561 ms` ruins `lake`; Plan 0173 glossy march (`497c8bc6`): `+1.396 ms` `castle crossing` (`7.824 ms` GPU), `+0.930 ms` `nave` (`7.777 ms`); Plan 0180 `Rich` froxels (`c2b49862`): **0.517 ms** cave / **1.251 ms** castle `nave` (`<= 1.65`), **2.332 ms** ruins / **2.511 ms** forest (`<= 2.60`, total GPU `4.859–12.508 ms <= 16.6`); Plan 0174 `RichVines` `4^3` macro-mask dapple (`53ddb56a8`, `+0.023–0.024 ms` `gpu:light`): Rich minus Floor `+1.517 ms` `grove` (`13.69–14.34 ms`), `+2.449 ms` `ruins facade` (`15.93–16.36 ms`, met `<= 16.6`) |
| Headroom (entities, game work) | 2.6 | `3.95–8.53 ms` remaining below 16.6 ms across all settled scenes (`fdafa4f8`) |
| **The Rich frame, GPU p50** | 16.6 | **met** across settled scenes (`b6e97c2f2` 5-level): **4.86 ms** `cave` (`c2b49862`), **8.07** castle `nave` (`fdafa4f8`), **11.60–11.62** `notre-dame parvis` (**13.98–15.99** stained glass `22:00`, `b0e85f8c5`), **12.45–12.46** outdoor `08:00` (**11.68** `FungalGrove`, **13.72** `biomes`, `43e718cdb`), **12.85** ruins `lake` (**14.89** with grass, **15.51–15.55** `meadow`, `b8095820f`; Plan 0110 ABBA `ruins lake 12:00` **14.14 ms** `-0.41 ms` vs `ab4f12741`), **8.84–12.90** `nepal` (`summit`..`tarn`, `f7849e913`), **14.98 / 15.86** `beach shore / overlook` (`43e718cdb` / `2a3e1a02`); `mountains lake` **20.41–20.47** (pre-existing over `16.6`) |

## 3. Memory

| | Budget | Standing |
|---|---|---|
| World in VRAM (near ~100 m + LOD; plus **0.72 GB** far-field clipmap) | 3 GB + 0.72 GB | **met**: settled `mirror` live **185.6 MB** `beach`, **205.1–245.8 MB** `nepal` (`f7849e913`), **254.9 MB** ruins `lake`, **349.4 MB** outdoor `sizes` / **375.4 MB** `biomes` / **388.9 MB** `FungalGrove` (`43e718cdb`), **351.6 MB** castle `nave` (`fdafa4f8`), **538.1–569.5 MB** `5 cm` `notre-dame` (`r_full = 32`, `0.04–0.29%` `Wide` stained glass, `b0e85f8c5`, Plan 0179), **503.0 MB** cave (`5216b71c`). 5-level far clipmap (`b6e97c2f2`, ADR-0142, `r_clip = 17` L1..L4 / `22` L5, `60.0 M` quad pool, covered + past-`far_limit` `MeshPool` eviction): reserved **`647.0–647.2 MB <= 0.72 GB`** (`-7.7 MB` vs 3-level `654.6–655.0 MB`), `refused [0, 0, 0]`, `deferred_syncs = 0`; settled live quads **`15.53 M`** `outdoor` (`-14.1%`), **`19.81 M`** `ruins` (`-8.8%`), **`1.78 M`** `notre-dame` (`-9.6%`), **`10.43–27.39 M`** `nepal`, **`53.63 M`** `mountains` |
| World in RAM (resident chunks, edit persistence, shared prefabs) | 4 GB | **met** on CPU & 10 cm Floor scenes: resident chunks 0.44 GB, process peak 0.97–1.01 GB (`8440aa9`); hills with 454 MiB `Keep` peak 2.57 GB (`3660be52`); shared `Turned` castle `--far-field on` peak RSS **2.18 GiB** (`71212e75`, Plan 0194); 4-world `apps/flora` tables **`21.89 MB`** (`43e718cdb`, `<= 40 MB`); settled Floor `VmHWM` **2.68–3.92 GB** `nepal` (`f7849e913`), **3.37 GB** `beach`, **3.60 GB** `mountains`, **3.86 GB** `ruins`, `--path ruins` **3.23 GB** (`51d7f471a`, Plan 0204), **3.29–3.45 GB** `5 cm` `notre-dame` (`r_full = 32`, `Floor` & `Rich` `--settle-far`, `b0e85f8c5`, Plan 0179; `1.388 GB` CPU `World` + active-ring `BakeQueue` `r_bake = 20`); RTX `notre-dame --settled-start` `VmHWM` `10.74 GB` (`~5.01 GB` NVIDIA host buffers + `126,389` `ClipChunk`s) |
| Everything else in VRAM (targets, history, entities, upscaler, LUTs) | 1.5 GB | **met** (1080p `frame targets`, RTX 3080 Laptop, lazy pools `+0 B` when inactive): dry `cave` **551.9 MB** (**571.2 / 589.0 MB** Floor/Rich with froxels `+13.57 / +30.54 MiB`, `c2b49862`); `outdoor`/`castle` **573.1 / 590.9 MB**; wet `ruins`/`mountains` with waves (`+6.00 MiB`, `13880005`), clouds (`+17.83 MiB`, `49ae2a1d8`) & `FarSkirt` (`3.125 MiB` rings + `+3.955 MiB` target, `1b27df8c9`) **618.8 / 636.6 MB**; active storm/snow `FallMap` (`+16.50 MiB`, `fd8dbfd65`) **632.0 / 649.8 MB** (**637.1 MB** Floor with `+70.3 KiB` 3D bolt, Plan 0182). Includes `EntityMirror` **33.85 MB** (`87611731`), sub-voxel grass & vines **+25.84 MiB <= 26** (`b8095820f`, Plan 0174 `+0 B`, `overflow = 0` in `forest`/`grove`/`ruins`), liquid **+16.59 MB** (`c168c63d`; Water 1.5 `+0 B`), Tier 3 rubble **+7.96 MiB** (Plan 0196), stars + LRO `MoonMap` **+0.33 MiB** (`b764a93a2`), baked store **11.0–13.6 MB** (`f2a4086d`), column map **10.7 MB**, `4096`-row slab **256 KiB** (`2013c007`) |

`Profile::Portable` reserves `~1.26 GiB` total VRAM (`0.50 GiB` near mirror + `~385 MiB` targets +
`~374 MiB` 2-level far field, ADR-0136). Read via fly-through's `frame targets`, `mirror` and
`store` lines, `world_budget --chunks 20,20,8 --census` / `--stream 16,24`, and `VmHWM`.
Unbudgeted RAM: stream shells (~50 MB, `91003891`), worker `ImagePool` (64 MiB cap, `103e6715`),
4-world `apps/flora` tables (**`21.89 MB`**, `43e718cdb`), baked 14-part spider `Prefab` (**`9,096 B`** RAM / `60,062 B` wire, `be2e9ad3`), `ChangeFeed` index (7.34 MiB, `68336a57`), lazy `Profiler` `256x144` thumbnail ring (`0 B` idle, **`96.2–96.3 MiB <= 110 MiB`**, `c2e4c7ea`). Full history: [`docs/nfr/03-memory.md`](nfr/03-memory.md). No open miss.

## 4. Edits

Full readings: [`docs/nfr/04-edits.md`](nfr/04-edits.md).

- **Cost:** 100 radius-1 m sphere carves (4169 voxels each) in <= 2.0 ms CPU on dev reference,
  counts and change feed included: **met** smooth **0.869 ms** (`859.62 µs` at `85493243`;
  `868.89 µs` + ragged `with_ragged` **2.000 ms** `[1.994, 2.007] ms` at `load 7.01 / 79 C`,
  `71212e75`, Plan 0194; `cargo bench -p svet-world --bench edits`). Upload (~6.4 MB) fits in §2's streaming line.
- **Results:** synchronous with the edit, per material, exact.
- **Edit light (ADR-0083, bake thread on):** wait on dig frame <= lockstep bake call: **met**
  (**12.87 / 13.61 ms** `less rest` p50 vs **21.37 / 18.35 ms** lockstep, rings 1+2 **241 /
  138 ms**, `pool_full 0`, `unfaded 0`, Plan 0165 `c86e9a1a`, 3.30 GHz-capped; quiet **14.5–21.8**
  vs **23.6–24.3 ms** at `cde2e966`). Ring 1 applied within lockstep + 2 frames: **met** by
  69–83 ms at p50 (`0c88a0c3`).
- **Stamp cost:** 16³ prefab into rock < 100 µs (**met** 23.7–24.0 µs); 64³ all-written < 5 ms
  (**met** 3.86 ms quiet, `dbb59413`; `cargo bench -p svet-world --bench stamp`); `IntoAir`
  `prefab64_mixed_into_air` within +15% of `prefab64_mixed` (**met** **4.93 ms** vs **5.74 ms**,
  `-14.1%`, Ryzen 9 5900HS, `99323bbc`, loaded: indicative); posed 14-part `dead` spider
  `bake_pose` + `IntoAir` `stamp` < 5 ms (**met** **`2.110 ms`** combined p50: `bake_pose`
  **`1.988 ms`** + `stamp` **`0.120 ms`**, Ryzen 9 5900HS, `be2e9ad3`, loaded: indicative, Plan
  0192). Castle's 21 runtime stamps: 120.1 ms (`7a7a6f19`); live `.vox` `import` parse + slab
  append `1.44 ms` (`2013c007`, debug build).
- **Collapse cost:** `find_unsupported` after r=10 carve < 1 ms (**met** 337–395 µs; **399.38 µs**
  on Ryzen 9 5900HS, Plan 0205 over `cdc2cb1e4`, exclusive perf lock, loaded: indicative;
  `SupportSettings::DEFAULT.max_region = 8192`); `compute_load_graph` / `find_overstressed`
  (ADR-0144, Plan 0205) < 1 ms (**met** **323.13 µs** standalone `compute_load_graph`, **569.46 µs**
  `find_overstressed`; combined `find_unsupported + find_overstressed` **968.84 µs** < 1.50 ms);
  9-cell slab drop < 100 µs (**met** 78–82 µs); removal with rubble < 200 µs (**met** 154–160 µs);
  4096-cell cube drop < 20 ms (**met** 7.4–8.7 ms, `7e42bbf`; `cargo bench -p svet-world --bench collapse`).
- **Logs & replay:** wire sizes (47 B smooth / 51 B kind-12 ragged sphere carve, 42 B kind-13
  sphere `Op::CarveBody` `<= 56 B`, 34 B kind-2 stamp, 35 B / 59 B kind-11 policy/region stamp,
  `21 + 12n` B drop) pinned by `crates/svet-world/tests/cpu/log.rs` (`60,062 B` `Prefab` table
  entry per baked 14-part `dead` spider, `be2e9ad3`, Plan 0192); 10 000-carve replay 61 ms
  (`8dad5ca`).
- **Off-grid body carve & raycast (ADR-0137, Plan 0195):** single rotated `16^3` `Op::CarveBody`
  split `< 150 µs` (**met** **146.87 µs** on Ryzen 9 5900HS, `4432261d6`, exclusive perf lock,
  loaded: indicative); `BodyWorld::raycast` over `128` sleeping `Prop`s `< 15 µs` (**met**
  **2.35 µs**; `cargo bench -p svet-physics --bench step`).
- **Tick overhead:** 100 inputs through server tick + shared-client poll <= 100 µs over direct
  ops: **met** 63–70 µs (`8dad5ca`; `cargo bench -p svet-net --bench tick`).
- **Component boundary:** host call <= 2 µs over native (**met** 1.56 µs); `Bench` tick < 2x
  native (**met** 1.064x, `2796062`; `cargo bench -p svet-script-wasm --bench boundary`).
- **Parameter range & determinism:** every edit/query checks `WorldLimits` before arithmetic
  (`EditError::OutOfRange`); identical op lists produce bit-identical voxels across platforms (§6).

No open miss.

## 5. Streaming

Full readings: [`docs/nfr/05-streaming.md`](nfr/05-streaming.md).

- Chunk generation and LOD building run on background threads; render thread only swaps pointers
  and uploads (§2 streaming line).
- **10 m/s focus motion:** full-detail chunks resident within 500 ms at p95: **met** (cave
  212–213 ms `ef0b55c`, hills 125 ms `a68f2659`, `--glide 100` with `Keep` 89 ms `3660be52`;
  `flythrough --autopilot --headless --seed 1`).
- **30 m/s & 96 m/s (`32x`) focus motion (Plans 0135, 0161, 0204 / ADR-0143):** 30 m/s full-detail p95 < 500 ms **met** headlessly (94–114 ms, `3660be52`; `--glide 300` Floor 1080p fills `outdoor` in `8.22 s` and `ruins` in `34.8–37.0 s` with `0` sky holes, `a5a7653c`). At `96 m/s` (`51d7f471a`, RTX 3080 Laptop + Ryzen 9 5900HS, exclusive), 8-chunk incremental steps, 32-shard `64 MiB` `ImagePool`, `O(1)` ring-bucketed `select`, `u64` `PoolAlloc` bitsets, budgeted `FarState::scroll` and `64`-slot `JobLoop` hold `far` p99 **`11.1–15.1 ms`**, `slotless_stops = 0` (`notre-dame`/`ruins`/`path-outdoor`; `1–4` `mountains`/`beach`), and interactive `beach` `ups` p50 **`0.018 ms`** (`0` black `3.2 m` squares).
- **Generation throughput:** 1.25e8 voxels/s/thread in cave (`8440aa9`; `world_budget`); clip
  generation 6.68e7 cells/s/worker (`e32d9012`), uniform clips skipping meshing (Plan 0139).
- **Far-field rings (ADR-0142, ADR-0150, Plans 0201, 0203, 0212):** 5-level clipmap (`r_clip = 17` L1..L4, `22` L5 -> `4.096 / 2.048 km`, `126,389` chunks) settles `L5` `far ground` in **`0.52–1.05 s`** `outdoor`, **`0.69–0.79 s`** `notre-dame`, **`1.12–1.39 s`** `mountains` (`b6e97c2f2`), **`0.64–1.39 s`** `nepal` (`f7849e913`), and **`0.32–1.24 s`** `ruins` (**met** `<= 3 s`, `fde21ba1c`; frustum-first priority streams `+6,676` `Tier::Full` chunks over Frames `1..=180`, `0` rekeys).
- **Edit persistence:** evicted and reloaded chunks reproduce edits
  (`crates/svet-world/tests/cpu/persist.rs` and autopilot `hash match`).
- **Decoration & world sources (ADR-0097, Plans 0166, 0179, 0183, 0185, 0200, 0203):** `RuinsSource` `decor_cost` reads **0.005 ms** plain / **1.235 ms** overgrown (`980dc187`); `--woods biomes` near chunks **met** `<= 2x` bare hills (**`1.12–1.64x`** incl. `FungalGrove` `1.64x`, `43e718cdb`); `MountainSource` (`c8d2fc89`), `AtollSource` (`~90–93%` pelagic uniform early-outs, `ups` p50 **0.011–0.016 ms**, `2a3e1a02`) and `NepalSource` (`> 90%` uniform early-outs, `ups` p50 **0.017–0.022 ms**, `f7849e913`) settle all clip rings with `0` refused/deferred; `--path notre-dame` (`5 cm`, `r_full = 32`, `b0e85f8c5`) holds `gpu_ms` p50/p99 **`11.58 / 14.56 ms <= 16.6 ms`** (`pool_full = 0`).

## 6. Determinism and headless operation

- `svet-world`, `svet-sim`, `svet-entity` and `svet-physics` build and test without a GPU, window
  or display server.
- No wall-clock reads in `svet-world` or server code (`clippy.toml` + `check-determinism.mjs`).
- Everything generated takes an explicit seed; no engine-owned global RNG.
- Render tests run on lavapipe in CI; goldens are blessed there, never substituted with vendor
  readings.
- Pinned vectors are blessed on Linux and confirmed on Windows and macOS CI (`ADR-0130`):
  world/mips/op log (`apps/flythrough/tests/cpu/determinism.rs`), multi-thread prefab generation
  (`crates/svet-world/tests/cpu/stamp.rs`), collapse (`crates/svet-world/tests/cpu/collapse.rs`),
  native vs Wasm (`crates/svet-script-wasm/tests/cpu/equality.rs`), clip sampling and posed entity
  bake (`crates/svet-entity/tests/cpu/determinism.rs`), controller (`crates/svet-sim/tests/cpu/course.rs`),
  rigid-body physics (`crates/svet-physics/tests/replay.rs`, `crates/svet-dst/tests/physics.rs`),
  `5 cm` cathedral near/clip multi-thread generation (`apps/notre-dame/tests/cpu/determinism.rs`),
  `trace_materials` (`crates/svet-world/tests/cpu/queries.rs`).
- Seeded DST batch (ADR-0073): world seeds 0–7 (256 steps), net seeds 0–3 (64 ticks) and fault
  channels pass in the gate (`crates/svet-dst/tests/cpu/`); seeds 8–1007 and net 4–203 run in soak.

## 7. Startup and build

Full readings, gate-wall history and soak logs:
[`docs/nfr/07-startup-and-build.md`](nfr/07-startup-and-build.md).

- **Time to first frame** < 3 s on dev reference (proposal): warm default pre-roll **met** on
  forest (1246 ms), `5 cm` `notre-dame` `r_full = 32` (**1.80–2.11 s**, `b0e85f8c5`, Plan 0179; `1.39 s` bare Slice 1 `f8e04275`) and hall (1646 ms), `near` pre-roll grown forest **1.8–2.0 s** (`f5655dd8`);
  **missed** on cave (4479 ms) and cold driver-cache starts (12.4–37.3 s, `e6bba08b`).
- **Far-field startup & 2 km jumps (Plans 0139, 0141, 0161):** first-frame ratios **met** (forest
  `1.07x <= 1.5x`, ruins `1.96x <= 2.5x`, `f3668086`). After a 2 km jump (`a5a7653c`, RTX 3080
  Laptop Floor 1080p, 8 workers, uncapped), both bars are **met**: `outdoor` coarsest **0.44 s** /
  all in-view **2.96 s**, `ruins` coarsest **2.82 s <= 3 s** / all in-view **18.66 s <= 25 s** (`0`
  deferred, `0` refused quads across double jumps).
- **Content tables & `--castle` startup (Plans 0150, 0159, 0160, 0185, 0188, 0194, 0199, 0200, 0037):** 108-item `apps/flora` `outdoor` builds in **1 400.2 ms** median on 4 threads (`43e718cdb`, Plan 0200, **met** `<= 1.5 s`, `1 398.5–1 410.2 ms`; `mountains` `491.6 ms`, `ruins` `279.3 ms`, `atoll` `222.5 ms`; vs `1 062.0 ms` 82-item Plan 0199 `bc7c5a8d3`; single-specimen `Tab::Specimens` regrow **12.4–17.5 ms** `<= 30 ms`, `ce8ddd90f`); default `--castle`
  generates/maps in **1 535 ms** (`d20568ba`; `626 + 1 550 ms` loaded at `13.50 / 3.27 GHz` with rubble-core layering, `71212e75`, Plan 0194) and places in **0 ms** via shared `Turned` prefabs,
  keeping `--castle --far-field on` `--settle-far` at **1.29x <= 1.5x** bare hills (`a5704060`);
  `StarCatalog::earth()` (`9,096` stars) bins in **1.218 ms** (`Plan 0037`, **met** `< 3 ms`).
- **Loading screen (ADR-0059):** pass < 0.3 ms GPU **met** (0.079 ms); streamed-world overhead
  (+6.5 to +10% vs <= 3%) and interval p95 (96–104 ms vs <= 50 ms, showcase met 44–46 ms,
  `559b48a4`) accepted at Plan 0075.
- **Incremental build & test gate:** one-crate edit < 10 s **met** (2.7–4.0 s, `17fb491`). Linux debug test binary shrink & lean lane footprint (`Plan 0213` over `d5a8bb041`, Ryzen 9 5900HS, `-C split-debuginfo=unpacked` + `-Wl,--compress-debug-sections=zlib` + worktree `CARGO_INCREMENTAL=0`, `0` non-cacheable `sccache` units) **met**: `svet_world` **`20.11 -> 6.92 MB` (`-65.6 %`)**, `svet_render` **`59.03 -> 32.05 MB` (`-45.7 %`)**, `flythrough::cpu` **`108.19 -> 55.54 MB` (`-48.7 %`, `>= 40 %`)**; fresh `lane.sh new` + `phase` + `tip` single-track `target/` **`3.51 GiB` (`3.77 GB`, `~3–7 GB`, `0` `wasmtime` jobs)**; sparse `plan-*` checkout **`-491` files / `-23.88 MB`** (`docs/` `26.40 -> 3.24 MB`, **`-87.7 %`**). Gate
  budgets (dev reference, quiet): `quick < 60 s`, `gpu < 10 min`, `gate < 19 min`, **no gate test
  > 10 s on dev lavapipe or > 60 s on CI Linux**. Warm lavapipe `gate` **missed** at **1,841.7 s**
  (`30 m 42 s > 19 min`, `2,929/2,929` passed, `f82d82968`, uncapped, quiet `load 0.14 -> 2.68`, `108`
  pre-existing tests `> 10 s` after `+635` tests landed since `989079bb` **met** `1,109.8 s` at `2,294/2,294`). `ci-cheap.mjs --no-cargo`'s 23 parallel Node gates run in
  **2.2 s** (`Plan 0213`, **met** `< 2.5 s`). Offline Naga MSL 2.4 check runs in **1.207 s**
  (`afeb881a`, **met** `< 1.5 s`). CI walls: Linux 15 m 06 s, Windows 18 m 47 s (`393ed45`);
  `macos-latest` pending first live CI reading.
- **Weekly soak:** `scripts/soak-night.sh` runs Sundays 03:00 under perf lock
  (`~/Work/svet-soak-logs`); all 3 failures from `2026-12-20` (`02ce173b`, `171/174`) re-verified
  **3/3 PASS** on `fdafa4f8` (`2026-12-25`, `0` red soak tests).
- **Pipelines, `ShaderCache` & Frame-0 warm-up (ADR-0150, Plan 0212 over `fde21ba1c`, Plan 0110, RTX 3080 Laptop):** parallel `Frame::prepare_startup` warms all active Frame-0 passes plus `P_LIGHT_RICH*`, probe passes and `P_TEMPORAL_FADING` (`9` on `cave`, `32` on `ruins`; `0` lazy compiles on Frame 0 or live `Floor -> High -> Rich` switches, `0` unused scene passes on `cave`) on the worker thread with atomic `SVETPC01` `ShaderCache` (`+0 B` VRAM: `636.6 MB` targets, `3,489 MB` mirror) and `enable f16;` scoped strictly to `bloom.wgsl` (`ADR-0088`): warm `building the pipelines` reads **`100.4–105.9 ms`** (`cave` Rich/Floor) / **`192.9 ms`** (`ruins` Floor, `<= 400 ms` **met**; vs `29.2–42.0 s` empty-cache cold, `0.0046x <= 0.10x`); `100% done -> Frame 0` **`32 ms`** (`--loading-screen on`, `p50 30.2 ms` / `p95 27.4 ms` over `1,754` frames) and **`191–222 ms <= 250 ms`** headless (**met**). `--watch-shaders`: `composite` ~0.7 s, `light` 49 ms cached (`0fb706b1`).

Open misses: cave and cold-cache time to first frame; lavapipe `gate` wall (`1,841.7 s` across `2,929` tests) and `108` tests `> 10 s` soak-mark pass.

## 8. Collision and coarse grids

`svet-sim` sweeps/controller, `svet-physics` rigid-body solver and `svet-world` coarse/walkable
grids (integer, deterministic via §6). Dev reference (Ryzen 9 5900HS), exclusive perf lock. Full
history: [`docs/nfr/08-collision-and-coarse-grids.md`](nfr/08-collision-and-coarse-grids.md).

| Figure | Budget | Standing | Measured by |
|---|---|---|---|
| Controller tick, one body | 20 µs | **met** 2.60 µs (`b94622a`) | `cargo bench -p svet-sim --bench controller` |
| Sweep, one body, one contact | 26.3 µs (accepted 2026-10-17) | **met** 26.3 µs (`b94622a`) | same bench, `1000 sweeps of the F2 wall case` |
| Surface mover tick, flat / cube edge (ADR-0062) | 20 µs (proposal) | **met** 0.662 µs flat / 1.104 µs edge (`b5a45c1f`, uncapped) | `cargo bench -p svet-sim --bench surface` |
| `World::solid_gradient` at `half` 6 | 5 µs (proposal) | **met** 0.92 µs (`26f63d9b`, loaded) | `cargo bench -p svet-world --bench gradient` |
| Locomotion of 64 entities / tick | 1.5 ms / tick (guess) | **met** 0.322 ms room walkers; **met** **0.873 ms** showcase spiders (`13f92267`, uncapped, all `64/512` drawn, `896/2048` parts, `3.73x` faster vs `3.254 ms` at `fdafa4f8`) | HUD `tick <us>`, `--entities 64 --entities-walk on --headless` |
| Coarse grid update after r=1 m carve | 50 µs | **met** 13.5 µs (`b94622a`); 12.2–14.9 on server (`a9014d0`) | `cargo bench -p svet-world --bench coarse` |
| Walkable update after same carve | 20 µs | **met** 8.1 µs (`b94622a`) | same bench |
| Coarse grid RAM | 4 B/brick, 2048 B/chunk | **met** 6 553 600 B at level (`fe50d6d`) | `world_budget --chunks` |
| Rigid-body step, 64 active colliding | 1.5 ms (proposal) | **met** **1.245 ms** (`3ae7c778`, Plan 0172; `1.333 ms` `1b1690a79`, Plan 0197; **`1.490 ms`** Plan 0205 over `cdc2cb1e4`, Ryzen 9 5900HS, loaded: indicative) | `cargo bench -p svet-physics --bench step` |
| Rigid-body step, 64 active buoyant colliding | 1.75 ms (proposal) | **met** **1.123 ms** (`4432261d6`, Plan 0195, loaded; `1.090 ms` at load 4.49->1.96; `1.116 ms` at `13880005`, Plan 0184) | `cargo bench -p svet-physics --bench step` |
| Rigid-body step, 128 sleeping / 128 floating / 2 awake + 300 sleeping | 10 µs / 25 µs (proposal) | **met** **11.75 ns** (128 dry, Plan 0205 over `cdc2cb1e4`; `2.46 ns` `3ae7c778`); **19.68 ns** (128 floating, Plan 0205; `2.88 ns` `13880005`); **7.21 µs** (2 awake + 300 sleeping, `13880005`; `7.33 µs` `4432261d6`) | `cargo bench -p svet-physics --bench step` |
| Rigid-body carve split (`16^3`) / impact fracture (`16^3`) / raycast (`128` sleeping) / world crush (`16^3`) | `< 150 µs` / `< 250 µs` / `< 15 µs` (ADR-0137) / ADR-0139 | **met** **146.87 µs** (`carve_body_16_split`), **194.58 µs** (`fracture_16_impact`), **2.35 µs** (`raycast_body_128_sleeping`, `4432261d6`, Plan 0195), **46.85 µs** (`step_world_crush_16`, `1b1690a79`, Plan 0197, Ryzen 9 5900HS, loaded: indicative) | `cargo bench -p svet-physics --bench step` |

Open misses: none.

## 9. Audio

`svet-audio` (ADR-0006): 48 kHz stereo `f32`, 256-frame blocks (5.33 ms) on device callback. Dev
reference (Ryzen 9 5900HS, release), paired protocol of ADR-0020 for relative bounds. Full
history: [`docs/nfr/09-audio.md`](nfr/09-audio.md).

- **Mixer callback, 32 HRTF voices / 256-frame block:** static <= 0.6 ms, turning <= 1.0 ms
  (proposals): **met** (`fdafa4f8`, 2026-12-25, Ryzen 9 5900HS **uncapped**, exclusive perf lock):
  static **0.259 ms** (`[258.1, 264.7] µs`, 2.3x under budget), turning **0.429 ms**
  (`[427.0, 438.5] µs`, 2.3x under budget; with direct delay **0.457 / 0.619 ms**). `cargo bench
  -p svet-audio --bench mixer`. Silent voices cost no more than fresh ones (`14f3841`).
- **`Acoustics::update`, 32 sources, 16-ray fan slice:** <= 1.1 ms: **met** 0.737 ms (`c85bac5`,
  loaded; `cargo bench -p flythrough --bench acoustics`).
- **Procedural `WeatherSynth` (ADR-0134, Plan 0182):** <= 0.05 ms / 256-frame block: **met**
  (2026-12-28, Ryzen 9 5900HS uncapped, exclusive perf lock): idle **0.00075 ms**, full storm +
  drips + 2 overlapping thunders **0.0157 ms** (`[15.68, 15.77] µs`, 3.2x under budget); stacked on
  32 turning HRTF voices **0.468 ms** (`[465.5, 470.8] µs`, **met** `<= 1.0 ms`).
- **Audio RAM:** pack 3.19 MB, pre-delay line 39.4 KB, echo lines 116.2 KB/voice (7.44 MB for 64
  voices), two tail networks 5.43 MB (`fdafa4f8`), pre-allocated `WeatherSynth` **1.20 MiB**
  (`1,254,448 B`, `0 B` WAVs, `0` callback allocs, Plan 0182).
- **Startup:** pack load < 10 ms (proposal): **missed** 13.5–13.6 ms, accepted (runs once).
- **HRTF ceiling (arithmetic):** ~1 G MAC/s at 64 voices (2x while crossfading); partitioned FFT
  is the next step if more voices are needed.
- **Determinism:** only `World::trace_materials` is integer/deterministic (§6).

Open misses: none.

## 10. Not goals (for now)

- Binary size.
- Mobile, web or console targets, or an integrated-GPU frame-time gate (ADR-0136).
  `Profile::Portable` (§1) is a low-VRAM (`1.26 GiB`, 720p) PC data preset; Switch 1 is out of
  reach (owner, 2026-10-17).
- Worlds wider than 2^24 voxels (~1,678 km at 10 cm) from the camera; beyond that needs
  camera-relative march coordinates (Plan 0052 Followups).
- Frame rates above 60 fps as a gate (handled by Performance profile).
- VR on the baseline (VR-readiness kept open in `roadmap.md`; adds its own profile when
  scheduled).
