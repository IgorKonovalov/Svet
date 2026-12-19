# Non-functional requirements

The budgets the engine is held to. Every "fast", "large" and "stable" claim elsewhere means one
of the figures below. A figure is a **proposal until a measurement replaces it**. Each line
carries its standing (met, missed, a guess, or not read), the latest reading's figure with its
commit, the machine it was read on and the command that reads it. The readings behind every
standing, in order and with their conditions, are in `docs/nfr/0N-*.md`, one file per section;
new readings go there, and a reading that replaces a proposal updates the line here. A plan
that touches storage or the frame names the lines it affects and reads them at its close.

Written 2026-10-16. Cut to the standings on 2026-12-01 (the 2026-12-01 docs audit); the long
form, with every reading inline, is at commit `9a1613b8`.

## 1. Hardware

| | Baseline (the floor) | Dev reference | Slow adapter (on hand) | Portable profile (a quality profile, not a gate) |
|---|---|---|---|---|
| GPU | 2019 mid-range desktop: GTX 1660 / RX 5600 class, 6 GB VRAM, Vulkan 1.2, no RT hardware | NVIDIA RTX 3080 Laptop, 8 GB | the dev box's AMD Cezanne iGPU (Radeon Vega, RADV on Mesa, Vulkan 1.4; "RADV RENOIR" in the readings): about 2 TFLOPS, DDR4 shared with the CPU, below the floor's class | Switch-2 class: about 1.7 to 3 TFLOPS, 68 to 102 GB/s, published figures; no device on hand |
| CPU | 4 cores / 8 threads | 16 threads (AMD Ryzen 9 5900HS) | the same | 8 ARM cores class |
| RAM | 16 GB | 30 GB | the same, shared with the GPU | 9 GB shared by CPU and GPU |
| OS | Linux (Vulkan), Windows (Vulkan or DX12 through wgpu) | Arch Linux, Wayland | the same | none targeted; the profile is held on a PC of that class |

A figure is labelled by the adapter it was read on. **The baseline card is not acquired**
(owner, 2026-10-21; `roadmap.md`, "Baseline card"): the floor's figures are projections,
bracketed by the dev box's two adapters, one above the floor's class and one below it; every
render plan's close reads both (`flythrough --adapter`). The portable profile (owner,
2026-10-17; `roadmap.md`, "Floor, profiles and scene scale") is a named setting of the quality
knobs at 720p output and 30 to 60 fps; no machine of that class is on hand, so the slow
adapter's readings stand in for it, labelled as its own.

## 2. Frame budget

Target: **60 fps at 1080p output** on the baseline, the upscaler allowed. The budget is held per
render profile (`svet_render::Profile`, ADR-0055): **Floor** (1080p, FSR 2 at 2, the lighting at the render
resolution, ADR-0113) is the gate, 16.6 ms split below; **Portable** (720p, FSR 2 at 2) is one
line, 33.3 ms; Performance and
High have no gate; **Rich** (Floor with the look features' rich forms, ADR-0090; 1080p, FSR 2 at
2) is 16.6 ms on the RTX 3080 Laptop, split in the Rich table below. Read by the
fly-through's exit `frames:` line (`flythrough --headless --source outdoor|cave --render
1920x1080 --adapter A --profile P`) and the tester's benches
(`--path <scene> --report DIR`); release, exclusive perf lock, quiet unless marked loaded.

| Floor line | ms | RTX 3080 Laptop (dev reference) | RADV RENOIR (below the floor's class; Portable where said) |
|---|---|---|---|
| Streaming, upload, light extraction (CPU and copies) | 1.0 | p50 met 0.038 ms, p99 missed 22.5-32.9 ms (d20bf31); `update + poll + sync` p99 at most 16.6 ms on the tester's cave bench: met 12.0 ms (0ba10948); unmoved by Plan 0129, within the spread (fbb33f12, loaded); with the far field in flight p50 16.4 ms against 5.1 off (Plan 0033, e32d9012), 19.2-21.4 against 7.3-11.1 at the close (91ac0ba9, loaded), `far mesh beside` the largest part; after Plan 0151 (ABBA `a8109e53` vs `e04bee86`, Floor 1920 x 1080 `--path --path-mode bench --frames 1800`, ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, exclusive lock): `update + poll + sync` p50/p99/max 0.053/19.84/31.82 ms outdoor (vs 0.055/21.19/45.31, p99 -6.4%, max -29.8%, load 2.66-3.10 uncapped), 0.064/25.54/42.41 ms ruins (vs 0.066/32.47/59.22, p99 -21.3%, max -28.4%, CPU capped 3301/4683 MHz: loaded, indicative), 0.055/19.09/29.20 ms cave (vs 0.055/19.94/29.15, p99 -4.2%, CPU capped: loaded, indicative); `mirror sync` p99 17.15 ms outdoor (-3.4%), 22.13 ms ruins (-12.8%), 15.17 ms cave (-6.2%); `frame` self-time 240f total -7.7% outdoor (`0.088 -> 0.084 ms` p50), -10.7% cave (`0.110 -> 0.097 ms` p50), ruins `0.111 -> 0.101 ms` p50 | not read against the line; the cave bench 13.9 ms at Portable (c3f71262); with the far field in flight p50 16.4 ms against 8.8 off (e32d9012) |
| Primary rays (DDA, full detail + LOD) | 3.0 | met, inside a 6.7 ms forest frame (f8cbcb2d); with the far field (Plan 0033, the far raster in the hit pass) **missed** at the horizon view, 3.22-3.34 ms, 1.16-1.37x its control (e32d9012, loaded); with porous far copies (Plan 0142) **missed**, `hit` 0.85 ms and `far raster` 3.59 at the forest, 1.44 and 1.79 hills, 1.73 and 1.91 ruins, the cave's `hit` 0.67 (5216b71c, loaded), `far raster` 2.27-2.28x the envelope's in the window's shape; with facing direction runs (`WHOLE_UNDER` 4096) and four indexed vertices a quad over a shared `0 1 2 0 2 3` index buffer (Plan 0144) met, Floor 1920 x 1080 `hit` 0.80 ms and `far raster` 1.96 at the forest (sum 2.76, GPU sum 6.71; 3 834 389, 805 154 and 856 262 quads drawn at levels 1 to 3), 1.45 and 1.18 hills (sum 2.62, GPU sum 6.77; 1 578 057, 820 355 and 865 202 quads), 1.66 and 1.05 ruins (sum 2.72, GPU sum 7.31; 1 149 871, 1 080 789 and 1 230 918 quads), and High forest 2.28 and 2.01 (GPU sum 13.56, same quads drawn) (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, c0d67757, loaded: indicative); with lazy `window_term_normal` and C2 cross-brick `gradient27_normal` (Plan 0143) Floor 1920 x 1080 `--settle-far`: `gpu:hit` 0.833 ms and `far raster` 2.472 forest (sum 3.305, GPU sum 7.116), 1.449 and 1.521 hills (sum 2.970, GPU sum 7.285), 1.211 and 1.039 ruins (sum 2.250, GPU sum 6.226), cave `hit` 0.492 (GPU sum 3.093), High forest 2.035 and 1.982 (GPU sum 11.434) (ROG GA503QS, Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB, e20cd213, loaded: indicative); with sign-major far runs, Early-Z interior pipeline and division-free shard addressing (Plan 0149, ABBA vs `1887e55e`, Floor 1920 x 1080 `--settle-far`): `gpu:hit` 0.880 and `far raster` 2.526 forest (GPU sum 7.124, -0.505), 1.554 and 1.564 hills (GPU sum 7.101, -0.380), 1.216 and 0.970 ruins (`far raster` -0.062, GPU sum 5.430, -0.789), cave `hit` 0.517 (GPU sum 2.882, -0.305), High forest 1.968 (-0.057) and 1.731 (-0.253, GPU sum 10.349, -1.502) (ROG GA503QS, Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB, 6ad8000c, loaded: indicative) | missed 10.7-21.9 ms outdoors (f8cbcb2d); the far field's horizon view 16.2 ms, 1.31x its control (e32d9012); with porous far copies `hit` 8.5-17.9 ms and `far raster` 11.8-23.0 outdoors, the cave's `hit` 5.5 (5216b71c); Plan 0144 (`c0d67757`, uncapped, loaded: indicative) Portable 720p `hit` 4.62 + `far raster` 11.09 ms forest (sum 15.71, GPU sum 29.48), 6.96 + 5.13 ruins (sum 12.09, GPU sum 29.05), Floor 1080p 8.45 + 11.64 forest (GPU sum 53.37) and 17.71 + 7.43 ruins (GPU sum 65.22); Plan 0143 (`e20cd213`, uncapped, loaded: indicative) Portable `hit` 3.61 + `far raster` 11.10 forest (GPU sum 25.54), 5.14 + 5.13 ruins (GPU sum 23.67), Floor 7.16 + 11.64 forest (GPU sum 46.09) and 13.23 + 7.43 ruins (GPU sum 52.65); Plan 0149 (`1887e55e -> f42e3c63`, uncapped, loaded: indicative) Portable `hit` 3.30 (-0.32) + `far raster` 11.09 forest (GPU sum 21.68, -3.87), 4.78 (-0.37) + 5.09 ruins (GPU sum 19.41, -4.26), Floor 6.55 (-0.61) + 11.62 forest (GPU sum 36.98, -9.06) and 12.38 (-0.86) + 7.37 ruins (GPU sum 42.31, -10.32) (ROG GA503QS, Ryzen 9 5900HS, RADV RENOIR Mesa 26.2.5) |
| Lighting (direct, the list lights' shadow rays, the baked read) | 4.0 | met 3.0-3.4 ms, the forest at 15:00 (b46cb3eb, loaded); the far field's horizon view 0.99-1.04 ms (e32d9012, loaded); at the render resolution (Plan 0136) met 0.18-1.79 ms outdoors at rest, the cave under the lamp 0.51 (67ed9da6, loaded); with the entities' sun shadow (Plan 0140, the half lighting tier before Plan 0136) met 3.04-3.53 ms at the part cap, 36 spiders drawn, 1.10-1.13x the row off (c965f299, loaded, the CPU capped: indicative); with stable load light (Plan 0145, ADR-0118, ADR-0119) met at rest (`--settle-far`, Floor 1920 x 1080): `gpu:light` 0.724 ms forest (sizes vista, GPU sum 7.014), 0.292 hills (GPU sum 6.816), 0.450 ruins (GPU sum 7.060), and High forest 2.232 (GPU sum 16.897); warm `--pre-roll near` at frame 120: 0.934 forest, 0.277 hills, 0.985 ruins, High forest 2.770 (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, Plan 0145 Phase 6 tip on fe64538d, loaded, CPU capped: indicative); with unclamped tall-wall `sun_term` and `level_columns` far sky horizon (Plan 0153, ABBA `3544bd38` vs `a55c9d9b`, Floor 1920 x 1080 `--settle-far`): met `gpu:light` 0.102 ms (+0.004) forest, 0.099 (-0.089) hills, 0.085 (-0.178) ruins, High forest 0.290 (+0.000) (ROG GA503QS, Ryzen 9 5900HS uncapped, RTX 3080 Laptop 8 GB, a55c9d9b, loaded: indicative) | missed 17.4 ms forest, 5.1 under the disc penumbra (91003891); hills met 1.6-2.1 ms (2026-11-23, the readings file); the far field's horizon view at Portable 4.8 ms (e32d9012); at the render resolution at rest 0.7-0.8 ms forest and hills, the cave 2.6, the ruins missed 6.7 (67ed9da6); the entities' sun shadow at Portable 1.20-1.25x the row off, a ratio only (c965f299); Plan 0145 at rest (Phase 6 on `fe64538d`, Portable 720p `--settle-far`, uncapped, loaded: indicative) met 2.25 ms forest (`sizes` vista, GPU sum 25.06) and 1.73 ms ruins (GPU sum 29.19); at Plan 0149 tip (`f42e3c63`) Portable 0.30 ms classic forest, 1.66 ms ruins (-0.09), Floor 0.66 ms forest, 1.83 ms ruins (-0.07); Plan 0153 8-cell RENOIR night batch (`3544bd38` vs `a55c9d9b`) queued in `.git/svet-night-queue` |
| Denoise (temporal + spatial) | 2.0 | **missed** outdoors 3.31-3.43 ms at rest, 3.0-3.2 of it the temporal pass over 960 x 540; the cave under the lamp 2.02 ms, the a-trous 1.80 (Plan 0136, 67ed9da6, loaded); the temporal pass alone 1.93-2.69 ms outdoors, 0.21 the cave (Plan 0142's tip, 5216b71c, loaded); with the landing fade in the light pass (Plan 0131, ADR-0108) the temporal pass +0.147 ms at a still camera and +0.221 at the outdoor run's end against main 51dc2fff, 2560 x 1440 (6790bed1, loaded), accepted by the owner 2026-12-15; with stable load light (Plan 0145, ADR-0118) met at rest (`--settle-far`, Floor 1920 x 1080): `gpu:temporal` 1.083 ms + `gpu:atrous` 0.281 (sum 1.364) forest (sizes vista), 1.241 + 0.285 (1.526) hills, 1.595 + 0.294 (1.889) ruins, and High forest 3.302 + 1.054 (4.356); warm `--pre-roll near` at frame 120: `gpu:temporal` 1.630 (+ a-trous 0.488) forest, 1.069 (+ 0.375) hills, 2.305 (+ 0.471) ruins, High forest 4.559 (+ 1.361); High forest at-rest ABBA against base 9fce6d34 `held`: `gpu:atrous` 1.053 vs 1.052 (+0.001 ms in both pairs, repeated at Phase 8 80613967) (ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, Plan 0145 Phase 6 tip on fe64538d, loaded, CPU capped: indicative); with C2 cross-brick `gradient27_normal` and `WALK_WGSL`/`ENTITY_WGSL` dropped from `temporal` (Plan 0143) met across all Floor scenes (`--settle-far`, 1920 x 1080): `gpu:temporal` 0.962 + `gpu:atrous` 0.275 (sum 1.237, GPU sum 7.116) forest, 1.027 + 0.277 (1.304, GPU sum 7.285) hills, 1.078 + 0.271 (1.349, GPU sum 6.226) ruins, 0.209 + 0.273 (0.482, GPU sum 3.093) cave, and High forest 2.566 + 1.040 (3.606, GPU sum 11.434) (ROG GA503QS, Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB, e20cd213, loaded: indicative); with Plan 0149 lossless `temporal`/`store_read` and `atrous` cuts (ABBA vs `1887e55e`, 1920 x 1080): `gpu:temporal` 0.946 + `gpu:atrous` 0.279 (1.225) forest, 0.959 + 0.279 (1.238) hills, 0.933 (-0.143) + 0.296 (1.229) ruins, 0.231 + 0.277 (0.508) cave, High forest 2.327 (-0.234) + 1.044 (3.371) (ROG GA503QS, Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB, 6ad8000c, loaded: indicative); with Plan 0153 `far_sky_horizon` and F4 parity (ABBA `3544bd38` vs `a55c9d9b`, 1920 x 1080 `--settle-far`): met across all Floor scenes, `gpu:temporal` 0.877 (+0.086) + `gpu:atrous` 0.276 (sum 1.153, `light+temp` +0.090) forest, 0.755 (+0.061) + 0.277 (1.032, `light+temp` -0.028) hills, 1.123 (+0.169) + 0.273 (1.397, `light+temp` -0.009) ruins, High forest 2.592 (+0.286) + 1.044 (3.636) (ROG GA503QS, Ryzen 9 5900HS uncapped, RTX 3080 Laptop 8 GB, a55c9d9b, loaded: indicative) | missed 24.8-31.0 ms outdoors, the cave 9.5 (67ed9da6); the temporal pass 21.8-32.4 ms outdoors (5216b71c); Plan 0145 at rest (Phase 6 on `fe64538d`, Portable 720p, uncapped, loaded: indicative) `temporal` 4.86 + `atrous` 1.28 ms (6.14) forest (`sizes` vista) and 9.69 + 1.33 (11.01) ruins; Plan 0143 (`e20cd213`, uncapped, loaded: indicative) Portable `temporal` 4.39 + `atrous` 1.33 (5.72; `--sky-normal face` 2.31 + 1.33 = 3.64) forest, 5.98 + 1.33 (7.31; `face` 3.51 + 1.33 = 4.84) ruins, Floor 8.81 + 3.06 (11.86; `face` 4.47 + 3.04 = 7.51) forest and 13.45 + 3.05 (16.50; `face` 8.12 + 3.04 = 11.16) ruins; Plan 0149 (`1887e55e -> f42e3c63`, default `smoothed` kept, uncapped, loaded: indicative) Portable `temporal` 2.28 (-2.11, -48.1%) + `atrous` 0.84 (-0.49) (sum 3.12) forest, 3.27 (-2.71, -45.3%) + 0.84 (-0.49) (sum 4.11) ruins, Floor 4.49 (-4.32, -49.0%) + 1.93 (-1.12) (sum 6.41) forest and 7.30 (-6.14, -45.7%) + 1.92 (-1.11) (sum 9.22) ruins; Plan 0153 8-cell RENOIR night batch queued in `.git/svet-night-queue` |
| The live bake's slice: 1.0 once nothing in view waits, the profile's drain value while it does (Floor 1.5, Portable 6.0) | 1.0 | met p50 0.76-0.80 ms, p99 1.2-1.3 while in view waits (cde2e966) | met p50 0.30-0.32, p99 0.53-0.59 (cde2e966) |
| Upscale (FSR 2), tone map, post | 3.0 | met 1.32-1.34 ms FSR 2 at 1080p (9390b033, loaded); with the bloom's floor form (3 levels) 1.96-2.70 ms, one hills run at 5 levels 3.06 (b3ac4cba, loaded); FSR 2 from 960 x 540 1.12-1.68 ms (67ed9da6, loaded), 1.08-1.17 ms with 8 jitter phases at every scale (Plan 0142, 5216b71c, loaded); with per-view `open_cam`, `Rgba16Float` `r.color`, tiled `bloom` and `spd_tail` removed (Plan 0149, ABBA vs `1887e55e`, 1920 x 1080): `composite + bloom + fsr2` met across all scenes: Floor forest 2.082 (-0.613: `composite` 0.204, `bloom` 0.538, `fsr2` 1.340), ruins 1.556 (-0.430: 0.141 + 0.425 + 0.990), hills 2.210 (-0.373: 0.203 + 0.574 + 1.433), cave 1.717 (-0.371: 0.110 + 0.464 + 1.143), High forest 2.743 (-0.971: `composite` 0.533, `bloom` 0.420, `fsr2` 1.790) (ROG GA503QS, Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB, 6ad8000c, loaded: indicative) | missed 9.4-9.5 ms (9390b033, loaded); from 960 x 540 7.3-7.9 ms (67ed9da6), 7.2-7.3 (5216b71c); Plan 0149 (`1887e55e -> f42e3c63`, uncapped, loaded: indicative) `composite + bloom + fsr2` Portable 720p (bloom off) 3.47 ms (-0.94: `composite` 0.51, `fsr2` 2.96) forest and 3.37 ms (-0.57: 0.41 + 2.96) ruins, Floor 1080p 11.31 ms (-3.00: `composite` 1.14, `bloom` 3.36, `fsr2` 6.81) forest and 11.09 ms (-2.08: 0.92 + 3.36 + 6.81) ruins |
| Headroom (entities, volumetrics, game work) | 2.6 | drawn on: 16 walkers with eye lights +1.8-2.2 ms GPU (c872cb1); 64 spiders +3.07 ms frame CPU (e1894054, loaded; the guess was +1.5) | 16 walkers +15-23 ms (c872cb1) |
| **The frame, wall p50, while in view waits** | 16.6 / 33.3 | met 8.3 ms forest, 9.9 hills (cde2e966); not read since Plan 0136 moved Floor to ratio 2: the GPU frame at rest reads 11.8 ms forest and hills, 13.9 ruins, 6.1 the cave (67ed9da6, loaded), and 0.88-0.95 of Floor as it shipped in an interleaved pair; with porous far copies (Plan 0142) the wall p50 reads 12.35 ms forest, 10.88 hills, 18.50 ruins, 13.44 the cave (5216b71c, loaded) | met at Portable 24.0 forest, 28.4 hills (cde2e966); at Floor 19.8-34.8 ms, no gate (9390b033); the GPU frame at rest 62.0-85.9 ms outdoors, the cave 32.7 (67ed9da6); at Plan 0149 tip (`f42e3c63`, `--settle-far`, uncapped, loaded: indicative) Portable 720p while tier-2 in view waits **missed** 36.65 ms forest (349 f; settled after: **met** 25.17 ms, GPU sum 21.68) and **met** 31.57 ms ruins (104 f; settled after: **met** 22.79 ms, GPU sum 19.41), Floor 1080p GPU sum 36.98 ms forest (wall 42.56) and 42.31 ms ruins (wall 47.78), down from 46.04 and 52.63 at `1887e55e` |
| In view landed after the first world frame: RTX at most 10 s, RENOIR 30 s | | forest missed 17.9-19.0 s, hills met 6.5 s (cde2e966) | met 12.7 s forest, 11.5 hills (cde2e966) |
| The residency empty after the first world frame: RTX at most 60 s, RENOIR 180 s | | met 23-29 s (cde2e966) | met 125 s forest, 93 hills (cde2e966) |
| The submits fed at least 0.85 of the drain slice while in view waits | | missed 0.58-0.61 (cde2e966) | met 1.00 (cde2e966) |
| Frames over 33.3 ms a minute on the tester's paths in a quiet window: at most 5, none over 100 ms outside a focus jump | | met at 720p: cave 0, castle 3.8, outdoor 0 (1829ac16); not read at 1440p | not read |
| `alloc` p99 at most 3.0 ms (the tester's cave bench), read where ADR-0089's sync budget does not bind (`time deferred chunks` p50 0); while it binds, the in-budget cost a chunk is the figure | | missed 4.88 ms (fa3fe4a8); the cave glide 5.37 ms with the budget binding, in-budget cost a chunk 55-56 us, 41.7-42.7 after Plan 0117's cut (a094dfa2, quiet); after Plan 0151 (`PoolAlloc` per-page bitsets + `far_us` stage split, ABBA `a8109e53` vs `e04bee86`, Floor 1920 x 1080 `--path`): `alloc_us` p99 4.49 ms outdoor (vs 11.14 ms, -59.7%, `far_us` p99 6.67 ms split out; uncapped), 4.66 ms ruins (vs 18.78 ms, -75.2%, `far_us` p99 8.62 ms split out; CPU capped: loaded, indicative), 4.90 ms cave (vs 4.91 ms; CPU capped: loaded, indicative) | not read |
| `light place` p99 under 2 ms in a glide that evicts | | missed 6.2 ms in the window's evicting glide (1844a99b, loaded); 6.34 ms in the quiet evicting cave glide (Plan 0117 Phase 1); 3.56-4.35 ms where nothing evicts (ed3097f6, load under 2, the CPU not temperature-gated); Plan 0117's victim rule unread in a run that evicts; after Plan 0151 (quarter-step binned Best-Fit + 1D sliding-window eviction + cached `ChunkLights`, `e04bee86`, ROG GA503QS, CPU capped: loaded, indicative): `--path cave` (non-evicting) `light_place_us` p99 1.415 ms (vs 1.431 ms), `light_fit_steps` p99 134 vs 2 019 (-93.4%), `light_free_ranges` p50/p99 565/710 vs 2 089/2 503 (-73.0%/-71.6%); seeded evicting flight unit test cuts `evicted` -77.7%, `written` -75.1%, `replaced` -95.6%; an evicting cave glide on hardware remains owed | not read |
| The bake thread's outbox (at most 8 MiB) and its books' shadow (a guess, 0.5 MB) | | not read: nothing prints either (cde2e966) | not read |
| The frame profiler's overhead: the fly-through without a profiler feature within the base's run-to-run spread; with `profiler` (puffin collecting every frame) under 0.2 ms of frame CPU p50 at about 300 scopes a frame (a guess until read) | 0.2 | off met: level p50 0.51-0.71 ms against the base's 0.67-6.05, cave 15.5-16.8 against 15.3-19.5; on: level +0.09 ms, cave +0.52 against off (medians of three; the cave's scopes 4522 a frame, inside off's 1.3 ms spread), loaded, indicative (ea5b2fb8). Close ruling: met at the level's 227 scopes; the cave's 4522 lie outside the line's premise, so the line holds per about 300 scopes and the cave's cost is a figure; a quiet re-read is owed (`docs/backlog.md`) | not read |
| The live queue's step (`light queue: step`, the budget scope's line) | 1.0 | the cave glide with the bake thread on, a frame: 2.84-2.90 ms (Plan 0117 Phase 1, quiet), 0.76-1.01 at its close, met in 4 of 6 runs (ed3097f6, load under 2, the CPU not temperature-gated); the level 0.117 ms inclusive p50 (ea5b2fb8, loaded); the cave glide at Plan 0131's close 1.55-1.69 ms a frame (the scope's total over the dump's 240 frames) against main 51dc2fff's 1.35-1.41 in the same batch (beeec1dc, loaded, CPU 88-90 C: indicative) | not read |
| The streamed cave's main-thread frame mean, `--source cave --glide 300`, the bake thread on (read against 16.6 / 33.3) | 16.6 | missed 17.42-17.68 ms (Plan 0117 Phase 1, quiet), 16.14-16.67 after its Phase 3 (a094dfa2, quiet); held by `mirror sync`'s 6 ms budget. After 2026-12-02's reboot the glide reads 24.3-26.7 ms for Phase 1's binary and the tip alike, set by the GPU (ed3097f6, thermal-gated). At Plan 0131's close frame CPU p50 14.6-15.2 ms against main 51dc2fff's 14.2-14.4 in the same batch, wall p50 27.5-28.0 against 26.9-27.0, the bake lists' bytes applied 83-89 MB against 223-234 (beeec1dc, loaded, the GPU clock unsteady: indicative) | not read |
| `svet-editor`'s frame against the bare fly-through's, the view maximised, same source, path, profile and render size (ADR-0115; a guess of +0.3 to 1.0 ms CPU, under +0.3 ms GPU), as main-thread and GPU frame p50 ratios | | not read at a usable load: two interleaved pairs, the ruins path's first 2000 frames at 1920 x 1080, Floor, exclusive perf lock, load 15-27, CPU 79-95 C (9e9a4d23, loaded): CPU 1.14 and 1.00, GPU 1.15 and 1.15; the bare runs alone read 28.5 and 17.3 ms CPU, so the pairs sit inside the control's spread. The panels shown at 1920 x 1080: CPU 1.18 and 0.87, GPU 1.18 and 1.18. The third pair, read whole after the close (load 5-8, CPU 72-90 C, the CPU under the stale 3.30 GHz cap): CPU 0.94, GPU 1.00; panels CPU 0.96, GPU 1.02. egui's own CPU scopes read +0.45 ms (`pass`) and +0.13 ms (`tessellate`) p50 with the panels. The GPU p50 sums the run's own pass timers; egui's pass has no timer, so its GPU cost is unattributed. Close ruling (Plan 0138, 2026-12-12): no miss, since a third control run can only widen the spread; a quiet, uncapped re-read with a timer on egui's pass is owed (`docs/backlog.md`) | not read |

Open misses:

- Streaming p99 and `alloc` p99 (RTX): the sync's per-brick path; `docs/nfr/02-frame-budget.md`,
  "The sync's stages" and "The mirror's slot image"; the backlog's `alloc` entry and "Plan 0111's
  leftovers".
- Primary rays with the far field (RTX): with facing direction runs and four indexed vertices a
  quad (Plan 0144, c0d67757, loaded: indicative), Floor `hit` plus `far raster` reads 2.62 to
  2.76 ms across hills, ruins and forest (`far raster` 1.05 to 1.96 ms, High forest 2.01 ms); a
  quiet re-read and the backlog's "The hit pass with no far field reads over its 3.0 ms line"
  (Plan 0033's close) remain. The streaming line with the far field on: since Plan 0139 no chunk is meshed on
  the render thread and `update + poll + sync` p50 in flight while filling is 1.25 to 1.35 ms
  against main's 2.28 to 6.83 (RTX at Floor, f3668086); the cost left is the column tiles, the
  backlog's "The far field's column tiles are its sync's largest cost while filling". The frame per profile
  with the far field: [the readings file](nfr/02-frame-budget.md#the-frame-per-profile-with-the-far-field-plan-0033).
- Porous far copies' price (Plan 0142, accepted on the owner's eye, his answers 2 and 4 of
  2026-12-15): `far raster` 2.27 (High) and 2.28 (Floor) times the envelope's on the RTX in the
  window's shape; the error against the 64-frame reference at the forest's vista, tip over main,
  near 2-8 px 1.063, near under 2 px 1.151, band 2.321, far 1.238, and the slope's far 1.038,
  where the poses without far copies read 1.00; at the vista `hit` 1.03, `temporal` 1.03 and the
  GPU frame 1.28 times main's at Floor (RTX; the RENOIR 1.00, 1.08 and 1.14), all loaded.
  [The readings file](nfr/02-frame-budget.md#porous-far-copies-and-the-removals-plan-0142).
- Primary rays and lighting (RENOIR, outdoors): below the floor's class; Portable is its profile,
  the forest's light pass has no lever left in the shipped settings (Plan 0096's "What this plan
  does NOT do"); the perf plan's.
- Denoise outdoors (RTX): the temporal pass at the render resolution, 3.0 to 3.2 ms over 960 x 540
  against the 2.0 ms line; disclosed and not tuned by Plan 0136. The pass or the line moves at the
  owner's word; the backlog's "Plan 0136's leftovers". The wall line at ratio 2 is owed a reading.
- Upscale (RENOIR): FSR 2's cost at 1080p output; Portable is its profile.
- In view landed (RTX forest) and the submits fed: the tiered order (ADR-0048, kept by Plan 0099's
  ruling) and a bake step longer than a frame; the backlog's "The bake thread's feed on the RTX".
- `light place` in an evicting glide: Plan 0117 attributed it to fragmentation's churn (64 to 68 %
  of the chunks written were re-placements) and shipped a victim rule no run has read yet; the
  backlog's "Plan 0096's leftovers".
- The streamed cave's main-thread frame (RTX): the sync's 6 ms budget (ADR-0089) and, since the
  2026-12-02 reboot, the GPU; the backlog's "A long pre-roll fills the workers' image cap".

The Floor profile's bake slice is 1.5 ms while a chunk in view waits (`bake.slice`), where the
line is 1.0 ms; the owner took both as
proposed (Plan 0069's close) and they differ until a plan moves one. Every reading, the drain
sweep behind the profiles' values, the superseded tables and the lab modes since removed are in
[`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md).

The Rich profile's split of its 16.6 ms on the RTX 3080 Laptop, 1080p output, FSR 2 at 2
(proposals, ADR-0090; each look plan names its share of the rich forms' line in its cost per
profile table). Every reading is loaded (indicative); the rows are in
[`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md), "The Rich profile and the voxels' colour
per profile".

| Rich line | ms | RTX 3080 Laptop |
|---|---|---|
| The Floor profile's work, as read on this card | 8.0 | missed on the hills and in the forest (Floor `march GPU` p50 10.0-12.4 ms), met at the castle (4.6-6.6) (d6307cf0, loaded) |
| Rich forms | 6.0 | the voxels' colour's AO ramp +0.24-0.39 ms of `composite` (d16f4dc1, loaded); the bloom's rich form (5 levels) 0.64-1.08 ms (b3ac4cba, loaded) |
| Headroom (entities, game work) | 2.6 | not read |
| **The Rich frame, GPU** | 16.6 | met 4.8-10.4 ms on the hills and in the showcase hall (d16f4dc1, loaded) |

## 3. Memory

| | Budget | Standing |
|---|---|---|
| World in VRAM at the full-detail radius (about 100 m) plus LOD to about 1 km: live bytes against the reserved budget | 3 GB | met: 0.30 GB live on the hills, 0.47 GB in the cave at full residency, `r_full` 16 (a68f2659, 356b32a1); the far field (Plan 0033) has its own budget, **0.72 GB reserved, live at most that** (the owner's raise, 2026-12-15, with the pool at the census peak plus a quarter; was 0.65 GB reserved, Plan 0142's answer 5, and before it a 0.5 GB live bar): met, 714.3 MB reserved (the quad pool's 23.0 million quads a level, 69.0 million at three levels, 552.0 MB at 8 B a quad and 557.0 MB as `mesh_bytes`, the column tiles 156.1 MB, the level tables 1.2 MB; the capacity read on the RTX at High, the forest's vista), and with Plan 0144's shared `u32` quad index buffer (24 B a quad of the largest uploaded mesh, inside `mesh_bytes`; 64-cell bound 18.9 MB; ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, c0d67757) `mesh_bytes` reads 558.6 MB at the forest (Floor and High, index buffer 1 574 352 B for 65 598 quads, far reserved 715.9 MB, live pool 41.40 M quads, far live 490.1 MB, mirror live 487.8 MB, world live total 977.9 MB), 557.5 MB at the hills (index buffer 536 376 B for 22 349 quads, far reserved 714.8 MB, live pool 15.00 M quads) and 557.3 MB at the ruins (index buffer 326 088 B for 13 587 quads, far reserved 714.6 MB, live pool 25.90 M quads), live 488.5 MB at the forest and 559.6 MB at its peak, the grown woods `biomes` from the vista, whose pool top reads 55.22 million quads, the peak the pool's 69.0 million is a quarter over (the live bytes read with the pool at 57.0 million: RTX High, Plan 0142's tip, 5216b71c); the world's live total is the mirror's live bytes (which leave out the far field) plus the far's: 976.3 MB at the forest, 1047.1 MB under `biomes`, the cave 503.0 MB with no far field (5216b71c); with Plan 0151's 1-unit (`64 B`) clip masks and 0-unit solid clip sentinels (ROG GA503QS, RTX 3080 Laptop 8 GB, Floor 1920 x 1080 `--settle-far`, `a8109e53` vs `e04bee86`), settled mirror live bytes drop from 432.68 to **340.65 MB** on outdoor sparse forest (**-92.03 MB, -21.3%**; clip-record mirror delta 107.04 -> **24.33 MB, -77.3%**) and from 440.21 to **230.52 MB** on ruins (**-209.69 MB, -47.6%**; clip-record mirror delta 218.67 -> **13.20 MB, -94.0%**), with `outdoor` flight peak RSS 5 230.7 -> **4 713.7 MB** (-517.1 MB) and `ruins` 4 770.1 -> **3 837.3 MB** (-932.8 MB) |
| World in RAM (resident chunks, edit persistence for paged-out chunks) | 4 GB | met: resident chunks 0.44 GB, process peak 0.97-1.01 GB (8440aa9); 1.24-1.33 GB with the castle (1474e59); the outdoor hills with the keep (ADR-0111) 454 MiB kept, peak 2.57 GB against 1.70 without (3660be52, loaded); the far field on, resident peak 329.9 MB against 297.6 off (RTX), 125.3 against 124.3 (RENOIR) (e32d9012, loaded) |
| Everything else in VRAM (frame targets, history, entities, upscaler) | 1.5 GB | met: 531 MB of frame targets at 1920 x 1080 (a68f2659); with the lighting at the render resolution 533.9 MB at Floor (from 960 x 540) and 921.4 MB at High (Plan 0136, 67ed9da6); with `r.color` narrowed to `Rgba16Float` and `luma_mip5`/`auto_exposure` removed (Plan 0149, 6ad8000c): 377.4 MB at Portable 720p (-1.84 MB from 379.3), 502.2 MB at Floor (-4.15 MB from 506.3) and 877.2 MB at High (-16.59 MB from 893.8); the baked store 11.0-13.6 MB (b46cb3eb); the column map 10.7 MB (arithmetic) |

Read by the fly-through's `frame targets`, `mirror` and `store` lines, `world_budget --chunks
20,20,8 --census` and `--stream 16,24` (`cargo run --release -p flythrough --example
world_budget`), `VmHWM` for the process. When the VRAM line is exceeded far chunks drop to
LOD-only residency rather than the frame dropping; the world figure rests on the uniform-brick
assumption (`roadmap.md`), and a prefab is stored as 8³ bricks (ADR-0066). Readings with no line
of their own: the stream workers' shells map (about 50 MB at the Floor residency, 91003891), the
mirror's slot images under `--mirror-pack workers` (capped at 64 MiB, 103e6715), the voxels'
colour rows (64 B a row up to the highest id set, 16 KiB for 256 materials; arithmetic, Plan
0112), the decoration pass's
mirror +13.5 % on the hills at the default residency (290.5 to 329.7 MiB, f3bd8fe3), the grown item
tables 3.1 MB under `--woods first` and 53.9 MB under `sizes` and `biomes` (73677f10), the change
feed's index 7.34 MiB at `--stream 16,24` (68336a57). Every reading is
in [`docs/nfr/03-memory.md`](nfr/03-memory.md). No open miss.

## 4. Edits

Every reading, with its machine, bench and commit, is in [`docs/nfr/04-edits.md`](nfr/04-edits.md).

- **Cost:** 100 sphere carves of radius 1 m (4169 voxels each at 10 cm) in one frame at most
  2.0 ms of CPU on the dev reference, result counting and the change feed included: **met**
  0.86 ms (85493243, the feed in place of the dirty set), 0.99-1.00 ms before (8dad5ca; `cargo bench -p svet-world --bench edits`, the fly-through's `--bench
  1`). Their upload (up to about 6400 bricks, 6.4 MB) fits in §2's streaming line. No baseline
  reading.
- **Results** are returned synchronously with the edit, per material, exact.
- **An edit's light** (ADR-0083, the bake thread on): the edit's wait on a dig's frame at most
  lockstep's bake call on the same dig frames: RTX **met** (14.5-21.8 ms against 24.3-23.6 while
  in view waits), RENOIR met after the landing and **not resolved** while in view waits
  (cde2e966). Ring 1 applied within lockstep's ms plus two of its frames: **met** by 69-83 ms at
  the p50 (0c88a0c3). The held estimate at depth (0.25-0.74 ms a dig) and a dig's longest frame
  (about 44 ms while the queue is deep) are readings with no line.
- **Stamp cost:** a 16³ prefab stamp into rock under 100 µs: **met** 23.7-24.0 µs; a 64³
  all-written prefab under 5 ms: **met** 3.86 ms (dbb59413; `cargo bench -p svet-world --bench
  stamp`). Runtime placement of the castle's 21 stamps 120.1 ms, a reading (7a7a6f19).
- **Collapse cost** (the proposals stand as budgets): `find_unsupported` after a radius-10
  carve under 1 ms: **met** 337-395 µs; a 9-cell slab drop under 100 µs: **met** 78-82 µs; its
  removal with rubble under 200 µs: **met** 154-160 µs; a 4096-cell cube drop under 20 ms:
  **met** 7.4-8.7 ms; the yielding drop and the rubble pile under the same lines: **met**
  (7e42bbf; `cargo bench -p svet-world --bench collapse`).
- **Logs:** an entry's size is the wire format's (47 B a sphere carve, 34 a stamp, `21 + 12n` a
  drop of `n` cells), pinned by `crates/svet-world/tests/log.rs`.
- **Replay throughput:** no budget; 61 ms for a log of 10 000 carves (8dad5ca).
- **Tick overhead:** 100 inputs through one server tick and one shared-client poll at most
  100 µs over applying the ops directly: **met** 63-70 µs (8dad5ca; `cargo bench -p svet-net
  --bench tick`).
- **Component boundary:** a host call from a logic component at most 2 µs over native: **met**
  1.56 µs; the fly-through's `Bench` tick through the component under 2x native: **met** 1.064x
  (2796062; `cargo bench -p svet-script-wasm --bench boundary`). The fuel charges are
  `WorkRates`' docs; the asserted cases are the crate's tests.
- **Parameter range:** every edit, ray, box query and region op is checked against the world's
  `WorldLimits` before any arithmetic and refused with `EditError::OutOfRange` outside it,
  changing nothing; the defaults are the type's docs.
- **Determinism:** the same op list on the same seed gives bit-identical voxels and results on
  Linux and Windows; CI asserts a fixed vector's hash on both arms (§6).

No open miss.

## 5. Streaming

- Chunk generation and LOD building run on background threads; the render thread only swaps
  pointers and issues uploads. Its share is §2's streaming line.
- Moving the focus at 10 m/s keeps the full-detail radius resident: a chunk entering the radius
  is resident within 500 ms at the p95 (the max is a reading). **Met**: p95 212-213 ms, max
  303-321 in the cave (ef0b55c); p95 125 ms RTX and 233 RENOIR on the hills (a68f2659); p95
  89 ms, max 130, at `--glide 100` over the hills with the keep (3660be52, RTX box, hot). Read by
  `flythrough --autopilot --headless --seed 1`'s exit lines.
- **Proposed (Plan 0135's close, taken on the recommendation, orchestrator, 2026-12-06):** at
  30 m/s the full-detail radius holds the same way (p95 under 500 ms) and the LOD shell is a
  reading until Plan 0033's far field draws the distance. **Headless met, windowed miss on the
  shell**: `--glide 300` p95 94-114 ms with the full ball and the shell held by 30 s
  (3660be52, RTX box, hot); the owner's window left the shell at 18 032 of 40 700 chunks at
  41 s (`docs/backlog.md`, "Fast flight outruns generation at 30 m/s"). The baseline CPU is
  unread.
- Generation throughput: a reading, 1.25e8 voxels per second per thread in the cave (8440aa9;
  `world_budget --chunks 20,20,8`).
- **The far field's rings** (Plan 0033): a clip chunk mirrored within one level step of being
  wanted (1.28, 2.56 and 5.12 s at the p95 by level). **Met on the RTX**, p95 0.91, 1.75 and
  2.77 s (e32d9012, loaded). **Missed on the RENOIR at Portable** (below the floor's class):
  level 1 p95 4.4 to 5.0 s, level 2 1.7 s at the close (91ac0ba9 code, loaded; 23.4 and 26.0 s
  before its fix pass). The pending clip chunks in view, inside their level's drawn range: p50
  0, bursts to 204 and 3186 in 4 to 8 % of the flight's frames. Each such chunk shows the
  coarser level where that one is mirrored; the frames with sky instead are unread. The uniform
  chunks' meshing on the render thread is gone since Plan 0139 (free table entries, six fixed
  quads). Clip generation 6.68e7 cells/s per worker (RTX run), 5.85e7
  (RENOIR run) (e32d9012).
- An edited chunk that is evicted and reloaded reproduces the edit: **asserted** by
  `crates/svet-world/tests/persist.rs` and the autopilot's `return: ... hash match`.
- The tester's outdoor bench: `update + poll + sync` p99 23.1 ms RTX, 17.5 RENOIR against §2's
  16.6 ms line (fa8394ea, loaded, before the outdoor light's rework): **a loaded miss**, a quiet
  re-read on the current tree owed. After Plan 0151 (ABBA `a8109e53` vs `e04bee86`, ROG GA503QS,
  RTX 3080 Laptop 8 GB, Floor 1920 x 1080, `--path <scene> --path-mode bench --frames 1800`,
  `--settle-far` outdoors, exclusive lock): `outdoor` `update + poll + sync` p99 21.19 -> **19.84 ms**
  (-6.4%, max 45.31 -> **31.82 ms**, -29.8%; load 2.66-3.10 uncapped), `ruins` p99 32.47 ->
  **25.54 ms** (-21.3%, max 59.22 -> **42.41 ms**, -28.4%; CPU capped 3301/4683 MHz: loaded,
  indicative), `cave` p99 19.94 -> **19.09 ms** (-4.2%; CPU capped: loaded, indicative).
- The decoration pass (ADR-0097): a decorated chunk within **2x** the inner source's
  generation at `H = 8`, for a source with a direct `halo`: **a guess, not read under its
  condition**. The one source with a direct `halo`, `RuinsSource` (Plan 0114), reads only at its
  rules' margin of 23: 4.4x a chunk after Plan 0121, and 13.1x to 18.8x to idle at the default
  residency (Plan 0114, 2026-12-08, loaded). Plan 0150 (`d20568ba`, Ryzen 9 5900HS, release,
  exclusive lock, CPU-capped `3301 / 4683 MHz`, loaded: indicative) cut `decor_cost time --scene
  canyon` plain from 1.35 to 0.005 ms (270x via `canyon.band` early-out) and overgrown from
  5.92-5.95 to 1.737 ms (3.4x), and `decor_cost residency --scene canyon --workers 4` (57 777
  chunks) from 9.0-10.9 to **5.7 s** bare (10 136 chunks/s) and 142.4-168.9 to **67.5 s**
  overgrown (856 chunks/s, 2.11x-2.50x faster; uncapped quiet re-read owed). Through the default halo (27 generations) the hills read 11.78 against 174.43 ms a
  chunk and residency to idle 85.5 against 2240 s (f3bd8fe3, loaded; Plan 0113 Phase 5).
  The vines, anchors sought from their sites: **a loaded miss**, 4.4x the plain chunk at the
  tunnel's mouth and 6.5x on the surface, the hills' halo the most of it (Plan 0115 Phase 4b,
  9f847645; drift 2 adds 4 to 9 %); `--vines` stays off by default until its wall-time bar.
- Planted content under `--woods biomes` (Plan 0122) and drape lay pruning (Plan 0116 Phase 3b):
  a near chunk within 2x the bare hills' generation: **met, loaded**: 1.13x to 1.44x in a
  region's core, 1.83x on a border (Plan 0122 Phase 8, loaded). With `drape::Cut` and
  `drape::lay_in` (Plan 0116 Phase 3b, `46073dc5`, Ryzen 9 5900HS, loaded, interleaved median
  of 3), root-drape lay time falls 43.0x on the giant broadleaf column (902.1 to 21.0 ms) and
  29.6x on the grove core 8x8 column (1661.8 to 56.1 ms) with 0 chunks differing.

Every reading is in [`docs/nfr/05-streaming.md`](nfr/05-streaming.md).

## 6. Determinism and headless operation

- `svet-world` builds and tests without a GPU, a window or a display server.
- No wall-clock reads in `svet-world` or in server-side code; `clippy.toml` enforces it.
- Everything the engine generates takes an explicit seed. There is no engine-owned global RNG.
- Render tests run on the software adapter (lavapipe) in CI; golden baselines are blessed there
  and real-vendor readings are recorded separately, never substituted.
- The pinned vectors are blessed on Linux and confirmed by the Windows CI arm; a mismatch is a
  defect in an integer path, fixed forward. The constants live in the tests that pin them (they
  were listed here until `9a1613b8`): the world vector, its mips and its op log
  (`apps/flythrough/tests/determinism.rs`), generation with prefab placements at any thread
  count (`crates/svet-world/tests/stamp.rs`), the collapse course
  (`crates/svet-world/tests/collapse.rs`), native against component
  (`crates/svet-script-wasm/tests/equality.rs` and the fly-through's `--logic` replays), clip
  sampling (`crates/svet-entity/tests/determinism.rs`), the controller course
  (`crates/svet-sim/tests/course.rs`), `trace_materials` (`crates/svet-world/tests/queries.rs`).
- The seeded simulation batch (ADR-0073): world seeds 0 to 7 of 256 steps, net seeds 0 to 3 of
  64 ticks and the same over the fault channel in two modes pass their invariants and pin one
  hash each in the gate (`crates/svet-dst/tests/batch.rs`, `net.rs`, `faults.rs`; `svet-net`'s
  `tests/sim.rs`); seeds 8 to 1007 and net seeds 4 to 203 run in the soak tier.

## 7. Startup and build

- **Time to first frame** in `apps/flythrough` under 3 s on the dev reference (a proposal). Warm,
  the window's default pre-roll: **met** on the forest, 1246 ms RTX and 1417 RENOIR, and the hall,
  1646 ms RTX; **missed** by the cave, 4479 and 4461 ms, the hall on the RENOIR, 3505 ms, and
  every cold start, 12.4 to 37.3 s (e6bba08b; `flythrough --headless --frames 8`, the `first
  frame after` line). The table, the in-view wait after the first frame and the cold starts:
  [the readings file](nfr/07-startup-and-build.md#time-to-the-first-frame-and-the-in-view-wait-after-it-by-the-pre-rolls-default-plan-0108-phase-4-2026-11-27).
  Since Plan 0124 Phase 7 (near 1, the reach streamed first): the grown forest's fast starts
  1.8 to 2.0 s to the first frame on the RTX, loaded (f5655dd8; [the readings file](nfr/07-startup-and-build.md#the-near-set-at-chebyshev-1-and-the-reach-streamed-first-plan-0124-the-defaults-since-its-phase-7)).
  The far field's start (Plan 0139, ADR-0116): a stage, `streaming the far ground`, waits for the
  coarsest level's clip chunks in view, so the first frame has ground wherever the full tier has
  not landed. The first frame with it on at most 1.5 of main's, the ruins 2.5 of main's (the
  owner's answer 10). Medians of three, on / main with its far field on: forest 1.07 RTX Floor
  and 0.97 RENOIR Portable, ruins 1.96 and 1.91: **met** (f3668086 code, loaded, the cap on in
  part; against the tip's far field off, a reading: 1.10 and 1.12, 2.66 and 2.25). It fills behind the
  first frame in view first: every level in view 18.8 s after it on the RTX and 9.4 s on the
  RENOIR (line 25 s and 50 s, **met**), every level's ball 11.2 s and 4.6 s on the forest (line
  30 s and 60 s, **met**), the ruins' ball at 0.50 and 0.57 of main's from the process's start
  (line 0.6, **met**). After a jump of 2 km on the RTX the coarsest level in view reads 3.28 s
  (line 3 s) and every level in view 35.4 s (line 25 s): **missed**, the bars kept (the owner's
  answers 11 and 12); on the RENOIR 3.34 s and 13.0 s (line 6 s and 50 s): **met**
  ([the readings file](nfr/07-startup-and-build.md#the-far-fields-start-and-fill-plan-0139)).
  After two jumps of 2 km (Plan 0141, the quad pool's free ranges merging), every level's
  ball is mirrored on the RTX at Floor in 67.7 s and 64.1 s, and on the RENOIR at Portable in
  38.7 s and 36.1 s. No clip chunk is pending and the pool refuses none. In the same batch,
  Plan 0139's tip leaves the jump away unfilled after 300 s on both adapters, and the jump
  back unfilled on the RTX: **met**
  (73322c4c, loaded; [the readings file](nfr/07-startup-and-build.md#the-far-field-after-jumps-plan-0141)).
- **The grown items' build and `--castle` startup** (Plan 0122, Plan 0150): Plan 0150
  (`d20568ba`, Ryzen 9 5900HS, release, exclusive lock, CPU-capped `3301 / 4683 MHz`: indicative)
  cut `--woods sizes` (`planted::reading::sizes_load`, median of 3) from 3.38 s to **611.5 ms on
  4 threads** (5.53x faster, now **met** well under the 3 s first-frame line) and from 12.81 s to
  **2 429.4 ms on 1 thread** (5.27x faster); the default `first` builds in 72 ms. Default
  `--castle` startup (Hall fortress, 66 models / 47.98 M voxels, `--castle-out` unset) skips the
  unused `.vox` encode/parse round-trip (264 ms and 192 MB eliminated), totaling **1 535 ms** vs
  1 758 ms with `--castle-out` (uncapped quiet re-read owed;
  [the readings file](nfr/07-startup-and-build.md#the-grown-items-build-at-load-plan-0122)).
- **The loading screen** (ADR-0059): loading wall time with the screen on within 3 % of off:
  **missed on the streamed worlds**, +8 to +10 % RTX and +6.5 to +8.3 % RENOIR, the showcase met
  (559b48a4); the loading pass under 0.3 ms of GPU at 1920 x 1080: **met** 0.079 ms RTX
  (559b48a4); loading-frame interval p95 at most 50 ms and max 200 ms: **missed** p95 96-104 ms
  on the streamed worlds, met 44-46 on the showcase, max 115-134 (559b48a4); the first loading
  frame within 300 ms of `device ready`: 153-477 ms (559b48a4). Accepted by the owner at Plan
  0075's windows.
- **The profiler features' build cost** (read once, Plan 0091): `cargo build --release -p
  flythrough` after touching every workspace source, deps warm, `CARGO_BUILD_JOBS=4`: 79.8 and
  122.5 s without a feature, 53.1 and 129.8 s with `profiler` (loaded, 8.5 to 14.8); the
  difference is inside the load's noise, so no added time is read (ea5b2fb8). Without a
  feature the crate list is the base's (135 crates); `profiler` adds `puffin` and its
  dependencies, `profiler-tracy` Tracy's C++ client
  ([the readings file](nfr/02-frame-budget.md#the-frame-profilers-overhead-plan-0091)).
- **Incremental build** of a one-crate change under 10 s on the dev reference: **met** 2.7-4.0 s
  (17fb491; `cargo build` after a `pub const` appended to `crates/svet-world/src/lib.rs`,
  `CARGO_BUILD_JOBS=4`). The default members compile no `wasmtime` or `tokio`.
- **The test gate.** A dev phase runs `node scripts/test-changed.mjs --profile quick` (the
  changed crates' CPU tests, no lock) and `--profile gpu` under the lock when the change reaches
  the renderer; a plan's tip and its close review run `--profile gate` (quick plus gpu); CI's
  push run is its `ci` twin. The tiers select by marks (`.config/nextest.toml`): a GPU test file
  is `tests/gpu_*.rs`, a long series is `#[ignore = "soak"]`, a test over the line that is the
  gate's only test of its mechanism is `#[ignore = "sole: <mechanism>"]` (`test-changed.mjs`
  runs it whenever its crate or a dependency changed; `--list-sole` names every one), a hand-run
  measurement is `#[ignore]`d inside a `mod reading`. Budgets on the dev reference, quiet: quick
  under 60 s; gpu under 10 min; gate under 19 min (12 min until 2026-11-18); **no gate test over
  10 s on the dev reference's lavapipe or 60 s on CI's Linux arm** (a lavapipe test over it takes
  the soak mark; a CPU test over it stays, since the cross-platform vectors need the Windows arm;
  owner, 2026-11-11). Standing: gate **met** 970.8 s quiet (26069b0b), the latest run 1447.9 s
  loaded (83066e10), not a reading; quick 45.4 s and gpu 201.5 s (5877b8a, loaded); the 10 s
  line **missed**, 31 tests over it in the last quiet full-clock gate (27cb1c65), none a plan's.
  `node scripts/test-times.mjs <log>` names them from a run logged with `--status-level pass`.
  CI's walls, **accepted by the owner 2026-11-13**: Linux 15 min 6 s, Windows 18 min 47 s warm
  (393ed45).
  Plan 0147 (2026-12-18, `2e752aa5` / close `f784d820`, Ryzen 9 5900HS, CAPPED 3.30/4.68 GHz):
  incremental `quick` on a 1-file `svet-render` touch compiled in **55.55 s** standalone (**10.84 s**
  after clippy) with zero `gpu_*` or example targets and ran 987 CPU tests in **97.54 s** (**153.92 s**
  wall, loaded 18.12 -> 14.42); 1-binary RTX `scripts/lane.sh phase gpu_no_record` compiled `gpu_no_record`
  in **3.59 s** and ran 5/5 tests in **73.61 s** (**239.32 s** end-to-end phase wall, loaded 11.55 -> 11.43);
  authoritative warm Lavapipe `--workspace --profile gate` ran **2,121/2,121** tests (329 skipped) in
  **1580.492 s** (26.3 min nextest wall, `1656.3 s` with `74 s` build, exclusive lock, load 3.11 -> 2.14,
  CPU-capped 3.30 GHz; ~1,113 s full-clock equivalent vs Plan 0136's `2078.2 s` at the same cap)
  ([the readings file](nfr/07-startup-and-build.md#gate-and-test-build-speed-plan-0147)).
- **The weekly soak** (owner, 2026-12-01: off CI, since a hosted 4-vCPU runner could not finish
  it): `scripts/soak-night.sh` runs the soak tier of main's tip on the dev reference, in a
  worktree of its own, under the perf lock and a memory cap (its header has the steps and the
  knobs). A systemd user timer starts it on Sundays at 03:00 on AC power; it runs by hand the
  same way.

  The log, the `test-times.mjs` ranking and a one-line `summary.txt` go to
  `~/Work/svet-soak-logs`, one log a run; each run's
  reading (date, commit, tests run, passed and failed by name, the wall, the load at the lock
  and at the end, the tests `test-times.mjs` names) goes to
  [the readings file](nfr/07-startup-and-build.md#the-weekly-soak-on-the-dev-box) under its date.
  A red soak test goes to `docs/backlog.md` the same day. `--profile full --run-ignored all` runs
  only when the owner asks; the soak tier has no budget. `soak.yml` has no schedule and runs the
  tier on CI only when dispatched by hand.
- **Pipeline creation**, one compute pipeline per pass: no budget, part of time to first frame.
  `Frame::new` / `Frame::with_threads` build **6** startup compute pipelines (down from 13; default-off
  passes, `FarField` and `FarSun` init lazily via `OnceLock`; Plan 0147, `ee08f1fb`), with
  `wgpu::PipelineCache` enabled on `DeviceType::Cpu` (llvmpipe Mesa 26.2.5 reads warm cache bytes across
  fresh devices). Cold sum 1396 ms on the RTX, 458 ms on the RADV iGPU, 299 ms on lavapipe (ce62f0c);
  2508 ms on Windows WARP under DXC, 76.6 s under FXC (f3ed4a3). `cargo run -p svet-render --release
  --example pipeline_times`.
- **Shader reload** (`flythrough --watch-shaders`, Plan 0092): no budget, a stall of the frame by
  design. `Reloaded::ms` for a source new to the driver's cache, three each, on 0fb706b1, loaded
  (1-minute load 9.5 to 19): `composite.wgsl` (3 pipelines) 759, 703, 711 ms on the RTX and 446,
  339, 241 ms on the RADV iGPU; `light.wgsl` (5 pipelines) 26 021, 26 573, 26 682 ms on the RTX
  and 2398, 2329, 2297 ms on the RADV iGPU. A reload is a cache miss for the driver and for any
  future `wgpu::PipelineCache` (the backlog's two entries); the RTX's light figure is NVIDIA's
  cold compile (49 ms once its disk cache holds the source).

Open misses:

- Time to first frame on the cave, the RENOIR's hall and every cold start: the pre-roll's near
  stage and the pipelines; the readings file, "Time to the first frame".
- The loading screen's streamed-world cost and interval: a bake step of 70 to 140 ms against the
  25 ms slice; accepted; the cold gap is the backlog's.
- The gate's tests over 10 s: the backlog's "The gate tier's tests over the 10 s line, and its
  wall time"; a quiet re-read of the gate since 83066e10 is owed.

Every reading, the gate's wall at each close as a table, the tiers' first readings and the
soak's log are in [`docs/nfr/07-startup-and-build.md`](nfr/07-startup-and-build.md).

## 8. Collision and coarse grids

Added at Plan 0004's close (2026-10-17). `svet-sim` sweeps and the character controller,
`svet-world`'s coarse grid and walkable map. All of it is integer and joins §6 through the
controller course hash (`crates/svet-sim/tests/course.rs`). Every reading is dev reference
(Ryzen 9 5900HS), criterion medians under the exclusive perf lock.

| Figure | Budget | Standing | Measured by |
|---|---|---|---|
| Controller tick, one body | 20 µs | met 2.60 µs (b94622a) | `cargo bench -p svet-sim --bench controller` |
| Sweep, one body, one contact | 26.3 µs (the measured figure, accepted as the line by the owner 2026-10-17 over a 5 µs proposal; a sweep profile only when a scene sweeps over about 100 bodies a tick) | met 26.3 µs (b94622a) | same bench, `1000 sweeps of the F2 wall case` |
| Surface mover tick, one body on a flat face (ADR-0062) | 20 µs (proposal) | met 0.43 µs (22d62f05, loaded) | `cargo bench -p svet-sim --bench surface` |
| `World::solid_gradient` at `half` 6 | 5 µs (proposal) | met 0.92 µs (26f63d9b, loaded) | `cargo bench -p svet-world --bench gradient` |
| Locomotion of 64 entities a tick in the fly-through (movers, probes, poses) | 1.5 ms a tick (a guess) | met 0.35 ms walkers, 1.41 ms spiders in the room; missed 2.84 ms spiders on the showcase (e1894054, loaded); Plan 0148 Phase 4 (after `edc2326e`'s slide loop, loaded + CPU-capped 3.30/4.68 GHz): room walkers 0.322 ms, spiders 3.365 ms; showcase spiders `tick` 2.761 ms, frame CPU p50 4.144 ms (vs 5.535 ms at e1894054); uncapped quiet re-read owed | the HUD's `tick <us>`, `--entities 64 --entities-walk on --headless` |
| Coarse grid update after a radius-1 m carve | 50 µs | met 13.5 µs (b94622a); 12.2-14.9 on the server path (a9014d0, loaded) | `cargo bench -p svet-world --bench coarse`, `-p svet-net --bench tick` |
| Walkable update after that change | 20 µs | met 8.1 µs (b94622a) | same bench |
| Coarse grid RAM | 4 B per brick, 2048 B per chunk | met 6 553 600 B at the level (fe50d6d) | `world_budget --chunks` |

Open misses:

- The spiders' locomotion on the showcase (36 drawn, 28 over the part cap): +3.07 ms of frame CPU
  at 64 (§2's headroom line); the owner did not notice it at the window (2026-11-18); the
  backlog's entities entries.

Every reading is in [`docs/nfr/08-collision-and-coarse-grids.md`](nfr/08-collision-and-coarse-grids.md).

## 9. Audio

`svet-audio` (ADR-0006): 48 kHz stereo `f32`, 256-frame blocks (5.33 ms), mixed on the device
callback. The baseline CPU is not on hand, so every reading is dev reference (Ryzen 9 5900HS,
release) under the quiet-box protocol unless marked loaded. A plan's *relative* mixer bound is
read by the paired protocol of ADR-0020 (both builds aligned, alternated in one lock hold).

- **Mixer callback, 32 HRTF voices, one 256-frame block:** static at most 0.6 ms, turning at
  most 1.0 ms (the proposals since Plan 0020): **met even while CPU-capped** (Plan 0150 Phase 4,
  `d20568ba`, 8-frame dual-ear SIMD `convolve_stereo` and two-slice echo rings, paired against
  pre-Phase-4 `3ceb7225` in one exclusive lock hold, Ryzen 9 5900HS, release, CPU-capped at
  `3301 / 4683 MHz`, loaded: indicative): static **0.376 ms** (`375.99 us` vs `714.60 us`, -47.7%
  / 1.90x), turning **0.634 ms** (`633.88 us` vs `1 137.8 us`, -44.5% / 1.79x; with direct delay
  `0.623` / `0.886 ms`); previously missed at `0.690` / `1.144 ms` (`c85bac5`) and `0.702` /
  `1.119 ms` (Plan 0148). An uncapped quiet-box re-read is owed once the 3.30 GHz CPU cap is
  lifted. `cargo bench -p svet-audio --bench mixer`.
  Silent voices cost no more than fresh ones since Plan 0052 (1.17 ms at 64 voices, 14f3841).
- **`Acoustics::update`, 32 sources with a 16-ray fan slice:** at most 1.1 ms: **met** 0.737 ms
  (c85bac5, loaded). `cargo bench -p flythrough --bench acoustics`.
- **Audio RAM:** the pack plus the delay lines plus scratch (a proposal with no number). Read:
  the pack 3 194 204 B, 39 424 B of delay line a voice, 116 224 B of echo lines a voice
  (7 438 336 B for the 64-voice pool), the tail networks 3 616 768 B (c85bac5).
- **Startup:** the pack loads under 10 ms (a proposal): **missed** 13.5-13.6 ms in the release
  fly-through, accepted as the reading (it runs once).
- **The HRTF ceiling** (arithmetic): the direct-form convolution is about 1 G multiply-adds a
  second at 64 voices, twice that while every voice crossfades; a partitioned FFT convolution is
  the step when a consumer needs more voices.
- **Determinism:** `World::trace_materials` is integer and its 500-ray hash is pinned on both arms
  (§6); nothing else in `svet-audio` is deterministic by contract.

Open misses:

- None under the current readings (Plan 0150 brought both static and turning 32-voice HRTF blocks
  under the 0.6 / 1.0 ms proposals even while CPU-capped at 3.30 GHz; an uncapped quiet-box
  re-read is owed once the cap is lifted).

Every reading, the paired protocol and the room estimates are in
[`docs/nfr/09-audio.md`](nfr/09-audio.md).

## 10. Not goals (for now)

- Binary size.
- Mobile, web or console targets as such. The portable profile of §1 is a PC-class setting
  that a Switch-2-class device could run; a console port, its SDK and its certification are
  not planned, and Switch 1 is out of reach for a ray marcher of this shape (owner,
  2026-10-17).
- Worlds wider than 2^24 voxels (about 1.7 km at 10 cm) from the camera. The march does its
  world math in `f32`, exact to 2^24 voxels; a following window past that needs
  camera-relative march coordinates, a future plan's work (Plan 0052's Followups).
- Frame rates above 60 fps as a gate; they are welcome, not required. A fast machine
  reaches 120 fps through a performance profile, not through a budget row here.
- VR on the baseline. The VR-readiness decision in `roadmap.md` keeps the renderer's doors
  open; a VR plan adds its own profile here (two views, 90 Hz, a named card) when scheduled.
