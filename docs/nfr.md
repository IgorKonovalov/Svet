# Non-functional requirements

The budgets the engine is held to. Every "fast", "large" and "stable" claim elsewhere means one
of the figures below. A figure is a **proposal until a measurement replaces it**. Each line
carries its standing (met, missed, a guess, or not read), the latest reading's figure with its
commit, the machine it was read on and the command that reads it. Historical close readings,
superseded baselines and full conditions live in `docs/nfr/0N-*.md`, one file per section; new
readings go there, and only the current standing updates this page (enforced at `<= 5,500` words
by `scripts/check-nfr-words.mjs`). A plan that touches storage or the frame names the lines it
affects and reads them at its close.

Written 2026-10-16. Cut to the standings on 2026-12-01 (commit `9a1613b8` holds the inline
archive) and trimmed again on 2026-12-19 (Plan 0168).

## 1. Hardware

| | Baseline (the floor) | Dev reference | Slow adapter (on hand) | Portable profile (a quality profile, not a gate) |
|---|---|---|---|---|
| GPU | 2019 mid-range desktop: GTX 1660 / RX 5600 class, 6 GB VRAM, Vulkan 1.2, no RT hardware | NVIDIA RTX 3080 Laptop, 8 GB | AMD Cezanne iGPU (Radeon Vega, RADV on Mesa, Vulkan 1.4; "RADV RENOIR"): ~2 TFLOPS, DDR4 shared with CPU, below floor class | Switch-2 class: ~1.7 to 3 TFLOPS, 68 to 102 GB/s, published figures; no device on hand |
| CPU | 4 cores / 8 threads | 16 threads (AMD Ryzen 9 5900HS) | the same | 8 ARM cores class |
| RAM | 16 GB | 30 GB | the same, shared with GPU | 9 GB shared by CPU and GPU |
| OS | Linux (Vulkan), Windows (Vulkan or DX12 through wgpu) | Arch Linux, Wayland | the same | none targeted; held on a PC of that class |

Every figure names the adapter it was read on. **The baseline card is not acquired** (owner,
2026-10-21; `roadmap.md`, "Baseline card"): floor figures are projections bracketed by the dev
box's two adapters (`flythrough --adapter`). Portable (owner, 2026-10-17) is a named quality
profile at 720p and 30–60 fps; RADV RENOIR stands in for it, labelled as its own.

## 2. Frame budget

Target: **60 fps at 1080p output** on the baseline, upscaler allowed. Held per render profile
(`svet_render::Profile`, ADR-0055): **Floor** (1080p, FSR 2 at 2, lighting at render resolution,
ADR-0113) is the 16.6 ms gate split below; **Portable** (720p, FSR 2 at 2) is 33.3 ms;
Performance and High have no gate; **Rich** (Floor plus rich look forms, ADR-0090) is 16.6 ms on
the RTX 3080 Laptop. Read via `flythrough --headless --source outdoor|cave --render 1920x1080
--adapter A --profile P` and tester benches (`--path <scene> --report DIR`); release, exclusive
perf lock, quiet unless marked loaded. Full history:
[`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md).

| Floor line | ms | RTX 3080 Laptop (dev reference) | RADV RENOIR (below floor class; Portable where said) |
|---|---|---|---|
| Streaming, upload, light extraction (CPU and copies) | 1.0 | p50 met 0.038 ms (`d20bf31`); `update + poll + sync` p99 on tester benches (Plan 0151, `e04bee86`, Floor 1080p `--path`): outdoor 19.84 ms (max 31.82, uncapped, load 2.66-3.10), ruins 25.54 ms (max 42.41), cave 19.09 ms (max 29.20, CPU-capped 3.30 GHz: loaded, indicative); `mirror sync` p99 17.15 / 22.13 / 15.17 ms | not read against the line; cave bench 13.9 ms at Portable (`c3f71262`); with far field in flight p50 16.4 ms vs 8.8 off (`e32d9012`) |
| Primary rays (DDA, full detail + LOD) | 3.0 | Plan 0149 (`6ad8000c`, Floor 1080p `--settle-far`, CPU-capped 3.30 GHz: loaded, indicative): `hit` + `far raster` = 0.880 + 2.526 ms forest (**missed** 3.406), 1.554 + 1.564 hills (3.118), 1.216 + 0.970 ruins (met 2.186; Plan 0154 Grand Canyon ruins `canyon` 1.215 + 1.060 = 2.275, `overlook` 1.034 + 1.350 = 2.384, met), cave `hit` 0.517 (met); High forest 1.968 + 1.731. Plan 0159 (`d5c6971b`, grown `sizes` default, `08:00`, Floor 1080p `--settle-far`, RTX P0 1740-1755 MHz, load 4.68-5.19: loaded, indicative): `hit` + `far raster` = **0.595 + 1.587 = 2.182 ms** (**met**; Rich `0.621 + 1.587 = 2.208 ms`) | Plan 0149 (`f42e3c63`, uncapped, loaded: indicative): Portable 720p `hit` + `far raster` 3.30 + 11.09 ms forest, 4.78 + 5.09 ruins; Floor 1080p 6.55 + 11.62 forest, 12.38 + 7.37 ruins (Plan 0159 grown default: post-merge night batch) |
| Lighting (direct, list-light shadows, baked read) | 4.0 | met at rest: Plan 0176 (ABBA `f4ac304d` vs `f2a4086d`, chromatic sky bleed + metric glass, Floor 1080p `--settle-far`, uncapped, loaded: indicative): `gpu:light` **1.103 ms** castle nave (`-0.032`), **1.554** forest (`-0.028`); Plan 0155 (`d5c13391`) ruins **2.833**, castle approach **1.137**; Plan 0156 hills **1.766**, High forest 2.196; 16-36 entities sun-shadow met (Plan 0163: `gpu:light` 3.104 / 3.613 ms) | met on Portable (Plan 0155, `8c358dc1` vs `d5c13391`, uncapped, loaded: indicative): Portable 720p `gpu:light` **2.510 ms** forest (08:00), **3.718** ruins (09:00), **1.543** castle nave (Plan 0176 Portable re-read owed in post-merge night batch); Floor 1080p (below floor class) 13.177 forest, 27.684 ruins, 3.764 castle nave; Plan 0163 Portable showcase 36 spiders: `gpu:light` 0.417 |
| Denoise (temporal + spatial) | 2.0 | met across Floor scenes: Plan 0176 (ABBA `f4ac304d` vs `f2a4086d`, Floor 1080p `--settle-far`, uncapped, loaded: indicative): `temporal` + `atrous` **1.099 ms** castle nave (`+0.018`), **1.070** forest (`+0.049`); Plan 0155 (`d5c13391`) ruins **1.183**, castle approach **1.100**; Plan 0156 hills 0.913, High forest 3.401; cave 0.508 (`6ad8000c`) | Plan 0155 (`8c358dc1` vs `d5c13391`, uncapped, loaded: indicative): Portable `temporal` + `atrous` **3.479 ms** forest, **3.729** ruins, **2.925** castle nave; Floor 7.071 forest, 8.440 ruins, 5.862 castle nave |
| Live bake's slice: 1.0 once nothing in view waits, drain value while it does (Floor 1.5, Portable 6.0) | 1.0 | met: Plan 0176 (`f2a4086d`, Floor/Rich `--settle-far`, loaded: indicative) `gpu:bake` p50 **0.990-0.999 ms** (`-0.008` to `+0.005`); earlier p50 0.76-0.80 ms, p99 1.2-1.3 while in view waits (`cde2e966`) | met p50 0.30-0.32 ms, p99 0.53-0.59 (`cde2e966`) |
| Upscale (FSR 2), tone map, post | 3.0 | met across all Floor scenes: Plan 0155 (ABBA `8c358dc1` vs `d5c13391`, 1080p, uncapped, loaded: indicative): `composite + bloom + fsr2` **1.857 ms** forest (`+0.316`), **1.710** ruins (`+0.176`), **2.255** castle approach (`+0.377`), **1.867** castle nave (`-0.135`); Plan 0037 Night Sky 1 (ABBA vs `c83e1c38`, RTX 1080p, loaded indicative): `12:00` `composite` `+0.007 ms` matched P5, `00:00` `composite` `+0.133 ms` Floor (`post` **1.888 ms**, `march GPU` **8.843 ms**) / `+0.131 ms` Rich (`post` **2.002 ms**, `march GPU` **9.581 ms**), `ruins lake 00:00` `liquid` `+0.111 ms`; Plan 0149 hills 2.210, cave 1.717, High forest 2.743 | Plan 0155 (`8c358dc1` vs `d5c13391`, uncapped, loaded: indicative): Portable 720p (bloom off) **5.071 ms** forest (`+1.626`), **4.227** ruins (`+0.857`), **3.761** castle nave (`+0.416`); Plan 0037 `00:00` Portable queued in night batch; Floor 1080p 14.823 forest, 12.821 ruins, 11.946 castle nave |
| Headroom (entities, volumetrics, game work) | 2.6 | drawn on: Plan 0155 `sky aerial` shadowed 3D shafts **1.417-1.926 ms** Floor (`d5c13391`; approved Plan 0180 / ADR-0133 retires `SkyLuts::shaft` into `0.40-0.75 ms` temporal froxels); Plan 0034 Water 1 (`c168c63d`, RTX 1080p `ruins --shot lake 12:00`, loaded indicative) `gpu:liquid` **0.239 ms** Floor `CoarseTrace` (`0.051 ms` `Sky`), **0.838 ms** submerged looking up `45 deg` (`march GPU` **8.475 ms <= 16.6 ms**), **0.175 ms** `overlook`; Plan 0172 sparse `EntityMirror` (`512` bodies / `2048` parts, cave Floor 1080p ABBA, loaded indicative): `0` entities `gpu:hit` **0.521 ms** (`march GPU` 2.674), `36` spiders (`505/2048` parts, `0` over) `gpu:hit` **4.428 ms** (`march GPU` 6.922, `gpu:light` 0.087), `256` spiders (capped `147/512`, `2045/2048` parts) `gpu:hit` **16.443 ms** (`march GPU` 20.756); 16 walkers +1.8-2.2 ms GPU (`c872cb1`); 64 spiders +3.07 ms CPU (`e1894054`, loaded) | Plan 0155 `sky aerial` Portable **1.860-2.598 ms**, Floor **6.837-10.505 ms** (`d5c13391`); Plan 0034 `ruins --shot lake` & Plan 0172 `0/36/256` entities Portable queued in post-merge night batch; 16 walkers +15-23 ms (`c872cb1`) |
| **The frame, wall p50, while in view waits** | 16.6 / 33.3 | met 8.3 ms forest, 9.9 hills (`cde2e966`); Plan 0155 GPU sum (`d5c13391`, Floor `--settle-far`, uncapped, loaded: indicative): **10.35** forest (`+1.69`), **9.76** ruins (`+2.32`), **8.83** castle approach (`+2.02`), **7.80** castle nave (`+2.10`); Plan 0034 (`c168c63d`, Water 1 `ruins 12:00`, Floor 1080p, loaded indicative): `march GPU` p50 **9.456 ms** `lake` (`hit+far` 2.221, `liquid` 0.239), **8.475 ms** submerged up `45 deg`, **9.008 ms** `overlook`; Plan 0185 (`980dc187`, canyon pines/reeds/scrub, Floor 1080p `--settle-far`, loaded indicative): `march GPU` p50 **9.666 ms** `lake`, **8.609 ms** `canyon`, **9.336 ms** `overlook`; Plan 0156 hills 6.49, High forest 12.14; Plan 0159 (`d5c6971b`, grown `sizes` default, `08:00`, Floor 1080p `--settle-far`, loaded indicative): `march GPU` p50 **6.352 ms** (`gpu:light` 0.596, denoise 0.985, post+fsr2 1.978, `sky aerial` 0.443); cave 2.88 (`6ad8000c`) | Plan 0155 (`d5c13391`, `--settle-far`, uncapped, loaded: indicative): Portable 720p settled **met** **27.01 ms** ruins (GPU 24.94, wait 35.97) and **16.26 ms** castle nave (GPU 14.61, wait 24.93), forest 08:00 39.05 (base 35.15, GPU 36.53); Floor 1080p GPU 72.38 forest, 79.24 ruins, 37.02 castle nave (Plan 0159 grown default & Plan 0034 lake: post-merge night batch) |
| In view landed after first world frame (RTX <= 10 s, RENOIR <= 30 s) | | forest missed 17.9-19.0 s, hills met 6.5 s (`cde2e966`) | met 12.7 s forest, 11.5 hills (`cde2e966`) |
| Residency empty after first world frame (RTX <= 60 s, RENOIR <= 180 s) | | met 23-29 s (`cde2e966`) | met 125 s forest, 93 hills (`cde2e966`) |
| Submits fed >= 0.85 of drain slice while in view waits | | missed 0.58-0.61 (`cde2e966`) | met 1.00 (`cde2e966`) |
| Frames over 33.3 ms / min on tester paths (quiet): <= 5, none > 100 ms outside focus jump | | met at 720p: cave 0, castle 3.8, outdoor 0 (`1829ac16`); not read at 1440p | not read |
| `alloc` p99 <= 3.0 ms (cave bench, sync budget not binding) | | missed: Plan 0151 (`e04bee86`, Floor `--path`, `far_us` split out): `alloc_us` p99 4.49 ms outdoor (`far_us` 6.67, uncapped), 4.66 ruins (`far_us` 8.62), 4.90 cave (CPU-capped: loaded, indicative) | not read |
| `light place` p99 < 2 ms in an evicting glide | | missed 6.34 ms in quiet evicting cave glide (Plan 0117); Plan 0151 (`e04bee86`, non-evicting `--path cave`, CPU-capped): 1.415 ms, `light_fit_steps` p99 134 (-93.4%), seeded evicting test cuts evictions -77.7%; evicting hardware glide owed | not read |
| Bake thread outbox (<= 8 MiB) and books shadow (guess 0.5 MB) | | not read: nothing prints either (`cde2e966`) | not read |
| Frame profiler overhead: off within spread; `profiler` < 0.2 ms CPU p50 at ~300 scopes/frame (guess) | 0.2 | off met; on: level +0.09 ms (227 scopes, met), cave +0.52 ms (4522 scopes, inside spread), loaded, indicative (`ea5b2fb8`); quiet re-read owed (`docs/backlog.md`) | not read |
| Live queue step (`light queue: step`) | 1.0 | met in 4/6 runs at 0.76-1.01 ms (`ed3097f6`, load < 2); level 0.117 ms p50 (`ea5b2fb8`); Plan 0131 cave glide 1.55-1.69 ms/frame (`beeec1dc`, loaded, CPU 88-90 C: indicative); Plan 0168 `BatchPool` (`31146136`, RTX cave 240f) cut `list faces` total `-20.4%` (`833 -> 663 ms`, p99 `-40.6%`) and `queue step B` p50 `7.24 -> 5.90 ms`, p99 `14.46 -> 8.18 ms` | not read |
| Streamed cave main-thread frame mean (`--source cave --glide 300`, bake thread on) | 16.6 | 16.14-16.67 ms quiet (`a094dfa2`); Plan 0131 frame CPU p50 14.6-15.2 ms, wall p50 27.5-28.0 (`beeec1dc`, loaded, GPU clock unsteady: indicative) | not read |
| `svet-editor` vs bare fly-through (ADR-0115; +0.3–1.0 ms CPU, < +0.3 ms GPU; < 2 % GPU idle) | | Plan 0164 ABBA (`4d8a57fd`, `--path ruins --settle-far`, Floor 1080p, loaded/capped: indicative): wall +0.56 ms, egui CPU +0.57 ms, `egui` GPU `PassTimer` **0.039 ms p50** (p99 0.062–0.070 ms), total GPU +0.047 ms; Plan 0169 ABBA (`e3f559e1`, `--path ruins --settle-far`, Floor 1080p, uncapped 4683 MHz, load 11.3–15.6: loaded, indicative): egui CPU scopes **+0.50 ms** (`run_dyn` + `tessellate`; total CPU p50 13.10 -> 15.03 ms, wall 22.47 -> 24.72 ms), `egui` GPU `PassTimer` **0.042 ms p50** (p99 0.052–0.242 ms), march GPU 5.98 -> 5.89 ms (total GPU -0.05 ms), `allocs/frame` p50 9 050 -> 11 327 (+2 277 active, 0 clean `Model::refresh` queries); Plan 0171 ABBA (`74595597`, 2026-12-21, `ruins` Floor 1080p `--path ruins --settle-far`, RTX 3080 Laptop 1740–1755 MHz P0, exclusive lock, load 7.2–10.1: loaded, indicative): in-editor `Profiler` tab closed & disarmed adds `0` poll/UI calls (`+0.0 ms`, `+0 allocs/frame`), tab open & live adds **`+0.291 ms`** mean CPU p50 (`editor: profiler ui` 0.268 ms, `editor: profiler poll` 0.000 ms p50 at 15 Hz, `tessellate` +0.051 ms, `run_dyn/pass` -0.038 ms; `< +0.3 ms` budget met), GPU `-0.068 ms`, `allocs/frame` p50 14 654 -> 14 022; quiet uncapped re-read owed | not read |

Open misses:

- Streaming p99 and `alloc` p99 (RTX): per-brick sync path (`docs/nfr/02-frame-budget.md`,
  backlog's `alloc` and Plan 0111 leftovers).
- Primary rays with far field (RTX): Floor `hit + far raster` reads 2.62–2.76 ms uncapped
  (`c0d67757`, loaded) and 2.19–3.41 ms capped (`6ad8000c`, loaded); quiet re-read and backlog's
  hit-pass and far column-tile entries remain. Far-field profile table:
  [02-frame-budget.md](nfr/02-frame-budget.md#the-frame-per-profile-with-the-far-field-plan-0033).
  Porous far copies' price (Plan 0142, accepted by owner 2026-12-15):
  [02-frame-budget.md](nfr/02-frame-budget.md#porous-far-copies-and-the-removals-plan-0142).
- Primary rays, lighting and upscale on RENOIR outdoors: below floor class; Portable is its
  profile.
- In-view landed (RTX forest) and submits fed: tiered order (ADR-0048) and bake step > 1 frame.
- `light place` in an evicting glide: Plan 0151's binned Best-Fit + sliding-window eviction
  remains unread in an evicting hardware glide.
- Streamed cave main-thread frame (RTX): sync's 6 ms budget (ADR-0089) and GPU throttle.

Floor's `bake.slice` is 1.5 ms while in view waits versus the 1.0 ms line (both accepted at Plan
0069's close). Rich profile's 16.6 ms split on RTX 3080 Laptop (1080p, FSR 2 at 2; ADR-0090,
loaded indicative; details in `docs/nfr/02-frame-budget.md`):

| Rich line | ms | RTX 3080 Laptop |
|---|---|---|
| Floor profile's work, as read on this card | 8.0 | missed on hills/forest (Floor `march GPU` p50 10.0-12.4 ms), met at castle (4.6-6.6) (`d6307cf0`, loaded) |
| Rich forms | 6.0 | met: Plan 0155 (`d5c13391`, 18-step `sky aerial` shafts) **2.754 ms** castle nave (`+2.653`), **2.452 ms** forest (`+2.379`); Plan 0034 (`c168c63d`, `ruins --shot lake`) `FullTrace` `gpu:liquid` **0.343 ms** (`+0.104 ms` over Floor `CoarseTrace`; submerged up `45 deg` **3.599 ms**, frame **12.200 ms**); voxel colour AO ramp +0.24-0.39 ms `composite` (`d16f4dc1`); bloom 5 levels 0.64-1.08 ms (`b3ac4cba`) |
| Headroom (entities, game work) | 2.6 | not read |
| **The Rich frame, GPU** | 16.6 | met: Plan 0176 (`f2a4086d`, uncapped, loaded) **7.803 ms** castle nave (`+0.243`), **10.407 ms** forest (`+0.098`); Plan 0034 (`c168c63d`, Water 1 `ruins 12:00`, loaded) `march GPU` p50 **10.733 ms** `lake`, **12.200 ms** submerged up `45 deg`; Plan 0159 (`d5c6971b`, grown `sizes` default with `SMOOTH_NORMAL`, `08:00`, 1080p `--settle-far`, loaded) `march GPU` **6.778 ms** (`hit` 0.621, `sky aerial` 0.726); Plan 0155 (`d5c13391`) 8.495 / 11.529 |

## 3. Memory

| | Budget | Standing |
|---|---|---|
| World in VRAM (full-detail ~100 m + LOD to ~1 km): live bytes vs reserved budget | 3 GB | met: Plan 0151 (`e04bee86`, RTX Floor 1080p `--settle-far`) settled mirror live **340.65 MB** outdoor sparse forest (-21.3%, clip delta 24.33 MB) and **230.52 MB** ruins (-47.6%, clip delta 13.20 MB); cave 503.0 MB (`5216b71c`). **Far field** (Plan 0033) has its own **0.72 GB reserved** budget (owner raise 2026-12-15): met; Plan 0156 (`696a9ef8`, `Rgba32Uint -> Rg32Uint` `level_store` + retired `near_store`) saves **-97.81 MiB** (`-102.56 MB`) `GpuWorld` VRAM on Floor/High (**-80.96 MiB** Portable), cutting far column tiles `156.1 -> 96.1 MB` (`far levels` live **408 MiB** forest, **207 MiB** hills, **252–260 MiB** ruins with Plan 0185 flora (`980dc187`, cached table **0.756 MiB**); far reserved **~654–656 MB**) |
| World in RAM (resident chunks, edit persistence for paged-out chunks) | 4 GB | met: resident chunks 0.44 GB, process peak 0.97-1.01 GB (`8440aa9`); 1.24-1.33 GB with castle (`1474e59`); hills with keep 454 MiB kept, peak 2.57 GB (`3660be52`, loaded); Plan 0151 flight peak RSS 4 713.7 MB outdoor, 3 837.3 MB ruins (`e04bee86`); Plan 0160 shared `Turned` placements (`afdc300e`/`a5704060`) cut 1 000 rotated `64^3` prefab copies to `< 2 MiB` overhead beyond one `559 176 B` `Arc<Prefab>` (`castle: placed in 0 ms`; outdoor castle `--far-field on` peak RSS 2 292–2 412 MiB, RTX 3080 Laptop, loaded indicative) |
| Everything else in VRAM (frame targets, history, entities, upscaler) | 1.5 GB | met: Plan 0155 (`d5c13391`, `+SkyLuts::shaft` quarter-res `Rgba16Float` capped `480x270`, `+0 B` world/mirror) `frame bytes` **377.77 MB** Portable 720p (`+0.12 MB`), **502.95 MB** Floor 1080p (`+0.26 MB`), High `<= +1.04 MB` (Plan 0156 High 906.9 MB); Plan 0034 Water 1 (`c168c63d`, lazy liquid targets `32 B/px` + `water_tints` `1.00 MiB` + `level_materials` `3.10 MiB` Floor / `2.12 MiB` Portable): **+0 B** on dry worlds, **+7.37 MB** Portable (`385.15 MB`), **+16.59 MB** Floor/Rich (`547.16 MB` incl. 27.62 MB bloom, `36.5 %` of 1.5 GB), **+66.36 MB** High (`974.29 MB`), **+0 B** material slab; Plan 0172 sparse `4^3`-block `EntityMirror` (`512` bodies / `2048` parts, `32 MiB` pool = **33.85 MB** total, `+24.21 MiB` reserved, **`+0 B`** `rgba16uint` `hit_info`, hollow `64^3` frame `14,752 B` = `4.98 %` of dense; cave Floor 1080p `frame targets` **548.76 MB**, `36.6 %` of 1.5 GB); Plan 0037 Night Sky 1: **+0 B** `NightState` with `Night::None`/cave (`+16 B` `SkyUniform::airglow`), **+0.17 MB** (`171,268 B`, `9,096` BSC5 stars + 16 body slots) at night, **+0 B** render targets; baked store 11.0-13.6 MB (`b46cb3eb`; Plan 0176 `f2a4086d`/`d1cb0f6c` `BRICK_WORDS == 11` `+0 B`, `JOB_BYTES 48 -> 32 B`, `+0 B` frame targets); column map 10.7 MB; Plan 0170 (`2013c007`, ADR-0125) pre-allocated `GpuWorld` material slab **256 KiB** (`4096 × 64 B`, `< 0.02 %` of 1.5 GB); Plan 0158 (`210ce380`, lavapipe `1280x720`) deleted `Targets::strata` (`-819,840 B`, `FRAME_PASSES` `27 -> 26`) |

Read via fly-through's `frame targets`, `mirror` and `store` lines, `world_budget --chunks
20,20,8 --census` / `--stream 16,24`, and `VmHWM`. Exceeding VRAM drops far chunks to LOD-only
residency; prefabs use 8³ bricks (ADR-0066). Unbudgeted readings: stream workers' shells map
(~50 MB, `91003891`), worker slot images (capped at 64 MiB, `103e6715`), voxel colour rows (16 KiB
for 256 materials), decoration mirror +13.5% (`f3bd8fe3`), grown item tables (3.1 MB `first`,
90.08 MB / 85.91 MiB `sizes`/`biomes` with Plan 0159's (`d5c6971b`) 80 multi-species items: 70.36 MB near + 19.72 MB far; Plan 0159 `vista`/`forest` far live **308–309 MiB**, `28.3–28.4 M` live / `31.1–31.2 M` pooled of `69.0 M` capacity on `sizes` default, `566 MiB` / `62.13 M` live / `68.11 M` pooled on `biomes`, far reserved `654.8 MB <= 0.72 GB`, mirror live `338.7–389.7 MB`), change-feed index (7.34 MiB, `68336a57`). Full history:
[`docs/nfr/03-memory.md`](nfr/03-memory.md). No open miss.

## 4. Edits

Full readings: [`docs/nfr/04-edits.md`](nfr/04-edits.md).

- **Cost:** 100 radius-1 m sphere carves (4169 voxels each) in <= 2.0 ms CPU on dev reference,
  counts and change feed included: **met** 0.86 ms (`85493243`; `cargo bench -p svet-world --bench
  edits`). Upload (~6.4 MB) fits in §2's streaming line. No baseline reading.
- **Results:** synchronous with the edit, per material, exact.
- **Edit light (ADR-0083, bake thread on):** wait on dig frame <= lockstep bake call: RTX **met**
  (14.5-21.8 ms vs 24.3-23.6 while in view waits), RENOIR met after landing and **not resolved**
  while in view waits (`cde2e966`). Ring 1 applied within lockstep + 2 frames: **met** by 69-83 ms
  at p50 (`0c88a0c3`). Plan 0165 RTX `--dig-at` Floor 1080p re-read (CAPPED 3.30 GHz, loaded):
  **met** (**12.87 / 13.61 ms** `less rest` p50 vs **21.37 / 18.35 ms** lockstep; rings 1+2
  **241 / 138 ms**, `pool_full 0`, `unfaded 0`).
- **Stamp cost:** 16³ prefab into rock < 100 µs (**met** 23.7-24.0 µs); 64³ all-written < 5 ms
  (**met** 3.86 ms; `dbb59413`; `cargo bench -p svet-world --bench stamp`). Castle's 21 runtime
  stamps: 120.1 ms (`7a7a6f19`). Live `.vox` import (`import\t<path>`, Plan 0170, RTX 3080 Laptop
  debug build): parse + append +2 palette rows + ghost select **1.44 ms**, `1.2 m` stamp + GPU
  sync + 4 frames **96.76 ms** (`docs/plans/logs/0170.md`).
- **Collapse cost:** `find_unsupported` after r=10 carve < 1 ms (**met** 337-395 µs); 9-cell slab
  drop < 100 µs (**met** 78-82 µs); removal with rubble < 200 µs (**met** 154-160 µs); 4096-cell
  cube drop < 20 ms (**met** 7.4-8.7 ms; `7e42bbf`; `cargo bench -p svet-world --bench collapse`).
- **Logs & replay:** wire sizes (47 B sphere carve, 34 B stamp, `21 + 12n` B drop) pinned by
  `crates/svet-world/tests/log.rs`; 10 000-carve replay 61 ms (`8dad5ca`).
- **Tick overhead:** 100 inputs through server tick + shared-client poll <= 100 µs over direct
  ops: **met** 63-70 µs (`8dad5ca`; `cargo bench -p svet-net --bench tick`).
- **Component boundary:** host call <= 2 µs over native (**met** 1.56 µs); `Bench` tick < 2x
  native (**met** 1.064x; `2796062`; `cargo bench -p svet-script-wasm --bench boundary`).
- **Parameter range & determinism:** every edit/query checks `WorldLimits` before arithmetic
  (`EditError::OutOfRange`); identical op lists produce bit-identical voxels on Linux and Windows
  (§6).

No open miss.

## 5. Streaming

Full readings: [`docs/nfr/05-streaming.md`](nfr/05-streaming.md).

- Chunk generation and LOD building run on background threads; render thread only swaps pointers
  and uploads (§2 streaming line).
- **10 m/s focus motion:** full-detail chunks resident within 500 ms at p95: **met** (cave p95
  212-213 ms `ef0b55c`; hills 125 ms RTX / 233 ms RENOIR `a68f2659`; `--glide 100` with keep 89 ms
  `3660be52`). Read by `flythrough --autopilot --headless --seed 1`.
- **30 m/s focus motion (proposed, Plan 0135 close, 2026-12-06):** full-detail p95 < 500 ms, LOD
  shell a reading. **Headless met** (p95 94-114 ms, `3660be52`), **windowed shell miss** (18 032
  of 40 700 chunks at 41 s; `docs/backlog.md`). Plan 0161 (`a5a7653c`, RTX 3080 Laptop, Floor 1080p,
  `--glide 300`, 2-pair ABBA vs `c6eb4b41`, exclusive lock, loaded, indicative) cut `mirror sync:
  far columns` total by **-63.8%** on `outdoor` (`439.7 -> 159.0 ms`) and **-57.7%** on `ruins`
  (`781.1 -> 330.2 ms`, p50 `4.18 -> 0.21 ms`, `-94.9%`), cutting `outdoor` full-ball fill in
  flight `-20.0%` (`10.28 -> 8.22 s`) and completing `ruins` fill within 900 frames (`34.8-37.0 s`
  vs unfilled on base). Baseline CPU unread.
- **Generation throughput:** 1.25e8 voxels/s/thread in cave (`8440aa9`; `world_budget`).
- **Far-field rings (Plan 0033):** clip chunks mirrored within one level step at p95 (1.28, 2.56,
  5.12 s): **met on RTX** (0.91, 1.75, 2.77 s, `e32d9012`, loaded); **missed on RENOIR Portable**
  (level 1 p95 4.4-5.0 s, level 2 1.7 s, `91ac0ba9`, loaded). Uniform chunks no longer mesh on
  the render thread (Plan 0139). Clip generation 6.68e7 cells/s/worker RTX, 5.85e7 RENOIR.
- **Edit persistence:** evicted and reloaded chunks reproduce edits (asserted by
  `crates/svet-world/tests/persist.rs` and autopilot `hash match`).
- **Tester flight sync:** Plan 0151 (`e04bee86`, Floor 1080p `--path --frames 1800`) cut
  `update + poll + sync` p99 to 19.84 ms outdoor (-6.4%, max 31.82 ms, uncapped), 25.54 ms ruins
  (-21.3%, capped), 19.09 ms cave (-4.2%, capped) against §2's 16.6 ms line; quiet uncapped
  re-read owed.
- **Decoration pass (ADR-0097):** <= 2x inner source at `H = 8` with direct `halo` (guess, unread
  at `H = 8`). On `RuinsSource` (`margin = 23`), Plan 0150 (`d20568ba`, CPU-capped 3.30 GHz:
  loaded, indicative) cut `decor_cost time --scene canyon` plain to 0.005 ms (270x) and overgrown
  to 1.737 ms (3.4x; Plan 0154: **1.707 ms**; Plan 0185: **1.235 ms**, `plain` `0.005 ms`), and
  4-worker residency to **5.7 s** bare / **67.5 s** overgrown (2.11-2.50x faster). Vines remain a
  loaded miss (4.4-6.5x, `9f847645`, `--vines` off by default).
- **Planted content (`--woods biomes`, Plan 0122) & drape lay (Plan 0116):** near chunk <= 2x
  bare hills: **met, loaded** (1.13-1.44x core, 1.83x border). `drape::Cut` + `lay_in` (`46073dc5`,
  loaded) cut root-drape lay 43.0x (902.1 -> 21.0 ms) on giant broadleaf and 29.6x (1661.8 ->
  56.1 ms) on grove core with 0 chunk diffs.

## 6. Determinism and headless operation

- `svet-world` builds and tests without a GPU, window or display server.
- No wall-clock reads in `svet-world` or server code (`clippy.toml` + `check-determinism.mjs`).
- Everything generated takes an explicit seed; no engine-owned global RNG.
- Render tests run on lavapipe in CI; goldens are blessed there, never substituted with vendor
  readings.
- Pinned vectors are blessed on Linux and confirmed on Windows CI; constants live in their tests:
  world/mips/op log (`apps/flythrough/tests/determinism.rs`), multi-thread prefab generation
  (`crates/svet-world/tests/stamp.rs`), collapse (`crates/svet-world/tests/collapse.rs`),
  native vs Wasm (`crates/svet-script-wasm/tests/equality.rs`), clip sampling
  (`crates/svet-entity/tests/determinism.rs`), controller (`crates/svet-sim/tests/course.rs`),
  rigid-body physics (`crates/svet-physics/tests/replay.rs`, `crates/svet-dst/tests/physics.rs`),
  `trace_materials` (`crates/svet-world/tests/queries.rs`).
- Seeded DST batch (ADR-0073): world seeds 0–7 (256 steps), net seeds 0–3 (64 ticks) and fault
  channels pass in the gate (`crates/svet-dst/tests/`); seeds 8–1007 and net 4–203 run in soak.

## 7. Startup and build

Full readings, gate-wall history and soak logs:
[`docs/nfr/07-startup-and-build.md`](nfr/07-startup-and-build.md).

- **Time to first frame** < 3 s on dev reference (proposal): warm default pre-roll **met** on
  forest (1246 ms RTX, 1417 RENOIR) and hall (1646 ms RTX); **missed** on cave (4479 ms), RENOIR
  hall (3505 ms) and all cold starts (12.4-37.3 s, `e6bba08b`). With near-1 pre-roll (Plan 0124,
  `f5655dd8`, loaded), grown forest starts in 1.8-2.0 s RTX.
- **Far-field startup & jumps (Plans 0139, 0141, 0161):** `streaming the far ground` meets first-frame
  ratios (forest 1.07x RTX / 0.97x RENOIR, ruins 1.96x / 1.91x vs 1.5x / 2.5x bars, `f3668086`,
  loaded) and fill bars (in-view 18.8 / 9.4 s vs 25 / 50 s; ball 11.2 / 4.6 s vs 30 / 60 s).
  Plan 0161 (`a5a7653c`, RTX 3080 Laptop, Floor 1080p, 8 workers, exclusive lock, load `2.14 -> 4.99`,
  uncapped) **met** both 2 km jump bars on RTX: `outdoor` coarsest **0.44 s** / all in-view
  **2.96 s** (balls `L1=3.76, L2=3.77, L3=3.79 s`), `ruins` coarsest **2.82 s** vs `3 s` bar / all
  in-view **18.66 s** vs `25 s` bar (balls `L3=21.19, L2=24.42, L1=30.67 s`, `0` deferred, down
  from Plan 0139's `3.28 / 35.4 s` miss and Plan 0141's `67.7 s` ball). RENOIR **met** (3.34 /
  13.0 s, `f3668086`; post-merge RADV `Portable` batch owed). After two 2 km jumps with free-range merging (Plan
  0141, `73322c4c`, loaded), every ball mirrors cleanly with 0 pending chunks and 0 refused quads
  (**met**).
- **Grown items & `--castle` load (Plans 0150, 0159, 0160, 0185):** Plan 0150 (`d20568ba`, CPU-capped 3.30 GHz: indicative)
  cut `--woods sizes` to **611.5 ms on 4 threads** (5.53x faster, **met** under 3 s) and 2 429 ms
  on 1 thread (`first` takes 72 ms); Plan 0159's (`d5c6971b`) expanded 80-item multi-species library (`build_classes(1, 4, true)`, release, zero GPU lock) builds in **678.1 ms median** (`677.6–680.1 ms`, **met** under `< 1.5 s` plan bar and `< 3.0 s` NFR line); Plan 0185 `ruins::shared_layers` (27 flora items, release, exclusive lock) builds in **146.17 ms** parallel (`285.90 ms` 1-thread; cache hit **0.008 µs**, **met** `< 150 ms`); default `--castle` skips `.vox` round-trip at **1 535 ms**
  (vs 1 758 ms with `--castle-out`); Plan 0160 (`a5704060`, RTX 3080 Laptop, Floor `1280x720`, exclusive lock, load 4.95–5.80: loaded, indicative) keeps `--source outdoor --castle --far-field on` `streaming the far ground` at **422 / 400 ms** vs `453 ms` bare outdoor (`0.93x / 0.88x`), pre-roll first-frame **2.40 / 2.99 s** vs `6.24 s`, and `--settle-far` first-frame **15.78 s** vs `12.22 s` (**met** `1.29x <= 1.5x`). Plan 0037 `StarCatalog::earth()` (`9,096` BSC5 stars) decodes and bins in **1.218 ms** (`StarCatalog::generate()` `9,000` stars **1.605 ms**, **met** `< 3 ms`).
- **Loading screen (ADR-0059):** <= 3% overhead **missed** on streamed worlds (+6.5 to +10%,
  showcase met); loading pass < 0.3 ms GPU **met** (0.079 ms RTX); interval p95 <= 50 ms
  **missed** on streamed worlds (96-104 ms, showcase met 44-46 ms, max 115-134 ms, `559b48a4`);
  accepted by owner at Plan 0075.
- **Incremental build & profiler cost:** one-crate edit < 10 s **met** (2.7-4.0 s, `17fb491`,
  `CARGO_BUILD_JOBS=4`). Default members compile no `wasmtime` or `tokio`. `profiler` build time
  sits inside load noise (`ea5b2fb8`).
- **Test gate:** budgets (dev reference, quiet): quick < 60 s, gpu < 10 min, gate < 19 min, **no
  gate test > 10 s on dev lavapipe or > 60 s on CI Linux** (owner, 2026-11-11). Standing: gate
  **met** 970.8 s quiet (`26069b0b`); 10 s line **missed** (31 tests over at `27cb1c65`). CI walls
  accepted 2026-11-13: Linux 15 m 06 s, Windows 18 m 47 s (`393ed45`). Plan 0147 (`f784d820`,
  CPU-capped 3.30 GHz): warm Lavapipe gate ran 2,121/2,121 tests in 1580.5 s (~1,113 s full-clock
  equivalent, -498 s vs Plan 0136); 1-file `svet-render` incremental `quick` compiled in 10.8–55.6 s
  with zero `gpu_*` or example targets. Plan 0175 (`afeb881a`, exclusive lavapipe): offline Naga
  MSL 2.4 portability adds `0.534 s` (`gpu_shader_portability` `1.207 s` total, **met** `< 1.5 s`);
  `macos-latest` CI wall pending first `main` push.
- **Weekly soak (owner, 2026-12-01):** off CI; `scripts/soak-night.sh` runs Sundays at 03:00 on
  AC power under perf lock (`~/Work/svet-soak-logs`), logged in
  [07-startup-and-build.md](nfr/07-startup-and-build.md#the-weekly-soak-on-the-dev-box). Red soak
  tests go to `docs/backlog.md` the same day.
- **Pipeline creation & shader reload:** `Frame::new` builds **6** startup compute pipelines (down
  from 13; default-off passes lazy via `OnceLock`, `ee08f1fb`), with `PipelineCache` on CPU
  adapters. Cold sum: 1396 ms RTX, 458 ms RADV, 299 ms lavapipe (`ce62f0c`), 2508 ms Windows WARP
  DXC / 76.6 s FXC (`f3ed4a3`). `--watch-shaders` cold reload (`0fb706b1`, loaded): `composite.wgsl`
  ~0.7 s RTX / 0.24-0.45 s RADV; `light.wgsl` ~26 s cold RTX (49 ms cached) / ~2.3 s RADV.

Open misses:

- Time to first frame on cave, RENOIR hall and cold starts.
- Loading screen streamed-world overhead and frame interval (accepted; cold gap in backlog).
- Gate tests over 10 s on lavapipe (quiet full-clock re-read owed).

## 8. Collision and coarse grids

`svet-sim` sweeps/controller and `svet-world` coarse/walkable grids (integer, deterministic via
§6). Dev reference (Ryzen 9 5900HS), criterion medians under exclusive perf lock. Full history:
[`docs/nfr/08-collision-and-coarse-grids.md`](nfr/08-collision-and-coarse-grids.md).

| Figure | Budget | Standing | Measured by |
|---|---|---|---|
| Controller tick, one body | 20 µs | met 2.60 µs (`b94622a`) | `cargo bench -p svet-sim --bench controller` |
| Sweep, one body, one contact | 26.3 µs (accepted by owner 2026-10-17) | met 26.3 µs (`b94622a`) | same bench, `1000 sweeps of the F2 wall case` |
| Surface mover tick, flat face (ADR-0062) | 20 µs (proposal) | met 0.662 µs flat / 1.104 µs cube edge (`b5a45c1f`, Plan 0162 Phase 2, uncapped, loaded) | `cargo bench -p svet-sim --bench surface` |
| `World::solid_gradient` at `half` 6 | 5 µs (proposal) | met 0.92 µs (`26f63d9b`, loaded) | `cargo bench -p svet-world --bench gradient` |
| Locomotion of 64 entities / tick | 1.5 ms / tick (guess) | met 0.322 ms room walkers; missed 2.761 ms showcase spiders (frame CPU 4.144 ms, Plan 0148, loaded + capped 3.30 GHz; uncapped re-read owed) | HUD `tick <us>`, `--entities 64 --entities-walk on --headless` |
| Coarse grid update after r=1 m carve | 50 µs | met 13.5 µs (`b94622a`); 12.2-14.9 on server (`a9014d0`, loaded) | `cargo bench -p svet-world --bench coarse` |
| Walkable update after same carve | 20 µs | met 8.1 µs (`b94622a`) | same bench |
| Coarse grid RAM | 4 B/brick, 2048 B/chunk | met 6 553 600 B at level (`fe50d6d`) | `world_budget --chunks` |
| Rigid-body step, 64 active colliding | 1.5 ms (proposal) | met **1.245 ms** (`3ae7c778`, Plan 0172 Phase 3, exclusive lock) | `cargo bench -p svet-physics --bench step` |
| Rigid-body step, 128 sleeping | 20 µs (proposal) | met **2.46 ns** (`3ae7c778`, Plan 0172 Phase 3, exclusive lock) | `cargo bench -p svet-physics --bench step` |

Open misses: showcase spiders at 64 entities (+3.07 ms frame CPU at `e1894054`, unnoticeable in
owner's window 2026-11-18; tracked in backlog).

## 9. Audio

`svet-audio` (ADR-0006): 48 kHz stereo `f32`, 256-frame blocks (5.33 ms) on device callback. Dev
reference (Ryzen 9 5900HS, release), paired protocol of ADR-0020 for relative bounds. Full
history: [`docs/nfr/09-audio.md`](nfr/09-audio.md).

- **Mixer callback, 32 HRTF voices / 256-frame block:** static <= 0.6 ms, turning <= 1.0 ms
  (proposals): **met even while CPU-capped** (Plan 0150, `d20568ba`, 8-frame dual-ear SIMD
  `convolve_stereo`, paired vs `3ceb7225`, capped 3.30 GHz: loaded, indicative): static
  **0.376 ms** (-47.7%), turning **0.634 ms** (-44.5%; with direct delay 0.623 / 0.886 ms).
  Uncapped quiet-box re-read owed. `cargo bench -p svet-audio --bench mixer`. Silent voices cost
  no more than fresh ones (`14f3841`).
- **`Acoustics::update`, 32 sources, 16-ray fan slice:** <= 1.1 ms: **met** 0.737 ms (`c85bac5`,
  loaded; `cargo bench -p flythrough --bench acoustics`).
- **Audio RAM:** pack 3.19 MB, delay lines 39.4 KB/voice, echo lines 116.2 KB/voice (7.44 MB for
  64 voices), tail networks 3.62 MB (`c85bac5`).
- **Startup:** pack load < 10 ms (proposal): **missed** 13.5-13.6 ms, accepted (runs once).
- **HRTF ceiling (arithmetic):** ~1 G MAC/s at 64 voices (2x while crossfading); partitioned FFT
  is the next step if more voices are needed.
- **Determinism:** only `World::trace_materials` is integer/deterministic (§6).

Open misses: none under current readings (uncapped quiet-box re-read owed for 32-voice mixer).

## 10. Not goals (for now)

- Binary size.
- Mobile, web or console targets as such. Portable (§1) is a PC-class setting that Switch-2-class
  hardware could run; Switch 1 is out of reach (owner, 2026-10-17).
- Worlds wider than 2^24 voxels (~1.7 km at 10 cm) from the camera; beyond that needs
  camera-relative march coordinates (Plan 0052 Followups).
- Frame rates above 60 fps as a gate (handled by Performance profile).
- VR on the baseline (VR-readiness kept open in `roadmap.md`; adds its own profile when
  scheduled).
