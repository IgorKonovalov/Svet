# NFR section 5: streaming, the readings

> The budgets are in `../nfr.md` section 5; this file holds every reading taken against them,
> in the order recorded, each naming its machine, scene and commit. New readings go here. A
> reading that replaces a proposal also updates the budget line in `nfr.md`. A bare `§N` in
> this text is a section of `nfr.md`. The streaming CPU line itself (1.0 ms a frame) is §2's;
> its readings are in `02-frame-budget.md`. Moved here from `nfr.md` on 2026-12-01.

## Generation throughput and residency latency in the cave (Plans 0001 to 0023)

- **Reading (dev reference, AMD Ryzen 9 5900HS, 16 threads, 2026-10-16, Plan 0001 Phase 4
  commit):** the `flythrough` cave generates at 1.03e8 voxels per second per thread at
  20 × 20 × 8 chunks (0.509 s) and 1.12e8 at 32 × 32 × 32 (4.785 s), bounded and synchronous,
  from `world_budget`.
- **Residency latency (dev reference, Plan 0002 Phase 8, 05334d7, and the close review at
  ffc73e8, headless autopilot as below):** wanted-to-mirrored p95 431 to 481 ms over four
  runs, under the 500 ms proposal; max 1678 to 3669 ms, over it. The proposal stands as a p95
  figure; the tail is the streaming-CPU plan's.
- An edited chunk that is evicted and later reloaded reproduces the edit.
  **Asserted** headlessly by `crates/svet-world/tests/persist.rs` (RAM, spill file, racing
  eviction) and under motion by `flythrough --autopilot` (`return: 2 chunks, hash match`
  after flying 300 m out and back), Plan 0002 Phase 8.
- **Reading under motion (dev reference, Plan 0002 Phase 8, headless `flythrough
  --autopilot`, unbounded cave seed 1, r_full 16, r_lod 24, 15 workers, RTX 3080 Laptop GPU,
  Ryzen 9 5900HS):** at 10 m/s, 0 frames out of 2775 and 2772 had a chunk wanted full within
  14 chunks of the camera's not yet resident and mirrored. Wanted-to-mirrored latency of the
  73 000 chunks loaded full: p95 462 and 455 ms, max 1779 and 2359 ms. Generation under
  streaming: 6.95e7 voxels/s/worker over the flight (both tiers, 15 workers beside the render
  thread), against 1.23e8 to 1.34e8 headless in `world_budget --stream`.
- **With the packed brick (dev reference, Plan 0021 Phase 8, 8440aa9 with Phase 8's two
  printouts, Ryzen 9 5900HS, RTX 3080 Laptop GPU, exclusive perf lock, not quiet, alternated
  with main at 5ca4151):** generation encodes each `Full` brick. `world_budget --chunks
  20,20,8` reads 1.254e8 voxels/s/thread (load 10.1) and `--stream 16,24` 1.344e8
  voxels/s/worker (load 10.1), beside Plan 0001's 1.03e8 and 1.12e8. The autopilot at load
  8.4 to 13.2: residency latency wanted-to-mirrored p95 611 ms, max 2449 ms over 72 614 chunks
  against main's 1031 ms and 6523 ms in the same window, both over the 500 ms proposal at this
  load (Plan 0015's quiet reading was 493 ms; the quiet-box re-read is below); streaming CPU per frame p50 5.352 ms, p99
  64.449 ms against 7.575 and 80.785 ms; march GPU p50 1.745 ms against 1.576 ms (Plan 0015's
  spawn march 1.95 ms). A second Phase 8 run (load 10.2 to 14.2) read p95 658 ms, max 2456 ms;
  CPU p50 5.227, p99 63.362 ms; march p50 1.636 ms. The per-chunk mip build, which decodes
  each `Full` brick, reads 0.202 ms per chunk on one thread over the level's 3200 chunks (no
  proposal).
- **Quiet-box re-read under motion (dev reference, 2796062, Ryzen 9 5900HS, RTX 3080 Laptop
  GPU, exclusive perf lock, `flythrough --autopilot --headless --seed 1`, each run started at
  a 1-minute load of 1.7 to 1.9, alternated with `--look plain`):** with `--look plain` (face
  mode, `r_full` 16 throughout) the residency latency p95 reads **381 and 381 ms**, max 574
  and 518 ms over 73 193 and 73 124 chunks, under the 500 ms proposal; streaming CPU per frame
  p50 4.993 and 4.966 ms, p99 32.840 and 32.640 ms. With the default contour look, p95 reads
  904 and 270 ms, max 6014 and 2017 ms over 45 537 and 46 470 chunks; streaming CPU p50 4.740
  and 4.505 ms, p99 65.300 and 35.261 ms. The contour run at 904 ms had 196 syncs with a
  deferral (1531 chunks waiting for space at one tick) against 3 in the other, so the default
  look's latency follows mirror pressure (r_full 16 to 12, ending 13; peak live 0.8894 of the
  budget in both), the footprint ADR-0012's mirror-slot plan owns. The streaming line (1.0 ms)
  stays a recorded miss.
- **After Plan 0023 (same machine and protocol, quiet re-read, 2026-10-21):** plain p95 403
  and 385 ms over the flight, under the 500 ms proposal (the plan's 381 ms bar, set at one
  pre-plan reading, missed by 22 and 4 ms; the pre-plan binary read 383 ms in the same
  session). The default reads 188 and 191 ms. In the owner's windowed default flight the mirror
  sat at its 3 GiB budget with `r_full` 13 and deferral streaks of up to 2015 syncs, which
  ADR-0012's mirror-slot plan owns.
- **Noted 2026-11-04:** the deferrals above are history. Plan 0028 (v0.29.0) closed the
  mirror-slot plan: the default reaches full residency at `r_full` 16 with 0.87 GB live, and the
  pressure rule no longer fires. The "default contour look" of these rows no longer exists
  (Plan 0054, v0.39.0: honest cubes, no attribute pass). No residency p95 has been re-read since
  Plan 0023; that re-read is owed to a plan that touches streaming.

## Re-reads under the loaded light and after the sync cuts (Plans 0059 and 0070)

- **Re-read under the loaded light (Plan 0059 Phase 12, 393aa68 plus the pre-roll's tick fix, same
  protocol at 2530 x 1378, 2026-11-09, loaded by the flight's own workers to 5 to 15):** RTX 3080
  Laptop GPU, the default live queue: p95 365 ms (FSR 2 at 1.5) and 379 ms (native), max 445 and
  488 ms over 73 381 chunks; the table: p95 302 and 296 ms, max 371 and 350 ms. RADV RENOIR at
  1280 x 720: queue p95 319 ms, max 404; table p95 321, max 394. Streaming CPU per frame p50 3.2 to
  19.8 ms (the RTX queue runs at load 12 to 15 read 10.0 and 19.8).
- **After Plan 0070 (ef0b55c against bdca60a, 2026-11-13, `hpet` clocksource, `--seed 1` at 1280
  x 720, RTX, three alternated rounds loaded by the flights' workers to 6.8 to 8.9):** residency
  p95 212 to 213 ms, max 303 to 321, against 311 to 333 and 376 to 413 at the base.

## The outdoor worlds (Plans 0032 and 0088)

- **The outdoor hills (Plan 0032 Phase 7, a68f2659 plus Phase 7's tree, `flythrough --source
  outdoor --autopilot --headless --seed 1 --render 1280x720`, one run per adapter, exclusive
  perf lock, loaded by the flight's workers):** the flight 30 m over the `outside` spawn, the
  dig 1 m at the hill along +x (`return: 4 chunks, hash match` on both). RTX 3080 Laptop GPU
  (driver 615.78.08, start load 2.7): streaming CPU per frame p50 1.857 ms, p99 18.915 ms over
  2640 frames; residency p95 125 ms, max 248 over 77 115 chunks; 4 unready-near frames. RADV
  RENOIR (Mesa 26.2.5, `--adapter AMD`, start load 5.9): p50 13.029 ms, p99 23.535 ms over 787
  frames; residency p95 233 ms, max 672; 2 unready-near frames.
- **The outdoor tester benchmark (Plan 0088 Phase 2, 2026-11-17, release at fa8394ea, before
  Plan 0086; the tester's outdoor bench flags at 1280 x 720 in the Floor profile, headless, one
  run per adapter, exclusive perf lock, loaded: start load 19.5 and 25.6 with two other lanes
  building):** `update + poll + sync` p99 23.1 ms on the RTX 3080 Laptop and 17.5 ms on RADV
  RENOIR, against the 16.6 ms line; `run.json`'s `streaming` `sync_us` p99 19.2 and 16.0 ms,
  `light_us` p99 1.23 and 1.27 ms, `alloc_us` p99 9.0 and 7.7 ms (the cave's tester readings:
  18.0 to 23.7 ms). Sparse against forest, a 40 s glide north from the `forest` spawn at 30
  voxels a second on the RTX (`--spawn forest --glide 30 --frames 2400`, no path; start load
  13.3 and 25.6): `update + poll + sync` p99 18.3 and 15.7 ms, sync p99 15.5 and 14.5 ms, the
  sync's light p99 1.07 and 1.01 ms. Every figure: [Plan 0088's readings
  log](../plans/done/logs/0088.md), Phase 2.

## The decoration pass (Plan 0113)

- **The decoration pass on the hills (Plan 0113 Phase 5, 2026-12-01, f3bd8fe3 plus Phase 5's
  tree, dev profile at opt-level 2, Ryzen 9 5900HS, one thread, exclusive perf lock, start load
  21.1: loaded, indicative):** `OutdoorSource` seed 1 under one rule at reach 8 (`H = 8`) through
  the trait's default halo (27 chunk generations), 64 chunks around the `outside` spawn, median
  of three: 11.78 ms a chunk undecorated, 174.43 ms decorated (57.9 % of bricks skipped);
  level-1 clip chunks, 8 around it: 1.24 ms undecorated, 30.18 ms decorated. Streaming the
  fly-through's default residency on 4 workers: 85.5 s undecorated, 2240.4 s decorated. A
  source with a direct `halo` and `coarse_halo` avoids the 27 generations; the hills have
  neither. Every figure: [Plan 0113's readings log](../plans/done/logs/0113.md), Phase 5.
- **The shaped halo and the presence pre-test (Plan 0121 Phases 2 to 4, 2026-12-02, 29919a0b
  plus Phase 4's tree, dev profile at opt-level 2, Ryzen 9 5900HS, exclusive perf lock, loaded:
  1-minute load 5.6 to 24.4, indicative; quiet runs owed):** a decorated chunk, one thread,
  each chunk's median of three, the median over the set: the vined hills around the tunnel's
  mouth (32 chunks) 78.7 to 79.8 ms against 20.4 to 21.5 ms bare (3.7x to 3.9x), the vined
  surface around the forest (64 chunks) 30.8 to 31.1 ms against 2.9 ms bare (10.7x), the
  overgrown canyon (64 chunks) 5.92 to 5.95 ms against 1.35 ms plain (4.4x). Before the plan
  (Phase 1, quiet): 214.5, 119.1 and 13.9 ms. Streaming the hills' default residency on 4
  workers (r_full 16, r_lod 24, h 1, the `outside` spawn): 83.8 s bare, 361.5 s vined (4.3x;
  over 20 minutes before), 17 077 full and 40 700 LOD-only chunks either way, `Full` bricks
  770 391 bare and 770 554 vined in the full chunks, 551 378 in the mips. The canyon's
  residency to idle: see Plan 0114's reading below. Every figure: [Plan 0121's
  readings log](../plans/done/logs/0121.md), Phases 2 to 4.
- **The hills' carve test per brick (Plan 0121 Phase 5, 2026-12-03, 0e80fa3c, the same rig,
  quiet under `quiet-gate.sh`, the cores capped at 3.30 of 4.68 GHz):** the vined mouth chunk
  56.3 ms (halo 34.6 ms) against its bar of 75 ms x 1.370 (the surface set's `plain` against
  Phase 1's) = 102.8 ms; the bare mouth chunk 27.2 to 11.2 ms; the bricks of the mouth's inner
  boxes built voxel by voxel 42 905 to 16 083 (deterministic). Output bit-identical. The vined
  residency was not re-read after it. Plan 0121's readings log, Phase 5.
- **The overgrown canyon's residency to idle (Plan 0114, 2026-12-08, main e219cbe1's world
  before the vegetation, `decor_cost residency --scene canyon [--overgrown]`, dev profile at
  opt-level 2, Ryzen 9 5900HS, 4 workers, the default residency around the `canyon` shot,
  exclusive perf lock, interleaved, loaded: 1-minute load 15 to 33, indicative):** bare 9.0 and
  10.9 s, overgrown 168.9 and 142.4 s (18.8x and 13.1x); 57 777 chunks generated either way;
  payload 202.3 + 114.2 MB bare, 209.5 + 117.6 MB overgrown (full + mips). On the terraced
  canyon at Phase 4 (2026-12-01): 21.7 against 306.6 s, and 18.5x per chunk. Plan 0114's
  readings log, Phase 4.
- **The vines' anchors sought from their sites (Plan 0115 Phase 4b, 2026-12-08, 9f847645,
  `decor_cost time --runs 2`, dev profile, one thread, Ryzen 9 5900HS, exclusive perf lock,
  1-minute load 36 to 59: loaded, indicative):** "anchors and stamp" from the sites 0.216x the
  every-voxel search at the mouth and 0.178x on the surface (2.05 against 9.5 ms, 3.0 against
  16.9 ms a chunk); the whole vined chunk 27.1 to 27.3 ms at the mouth (4.4x plain) and 21.8 to
  22.1 ms on the surface (6.5x), against the 2x line of `docs/nfr.md` section 5. The owner's
  drift 2 (Phase 4) adds 4 to 9 % to the whole chunk in an interleaved pair. Exact counts:
  surface anchor calls 12 308 460 to 0, mouth 3 110 076 to 4 635 (322 anchors either way).
  [Plan 0115's readings log](../plans/done/logs/0115.md), Phases 4b and 4.

## Planted content and the region kinds (Plan 0122)

- **Chunk generation under `--woods biomes` (Plan 0122 Phase 8, 2026-12-02, the planted test
  binary at Phase 8's tree, dev profile at opt-level 2, Ryzen 9 5900HS, one thread, exclusive
  perf lock, start load 11.8: loaded, indicative):** `ForestSource` seed 1 at forest density,
  the region looked up once per 8 x 8 column block in a region's core. Median of 64 surface
  chunks, bare hills against biomes: grove core 5.336 against 7.670 ms (1.44x), conifer
  stand core 5.613 against 6.629 (1.18x), glade core 4.067 against 4.601 (1.13x), a
  grove-glade border 3.815 against 6.991 (1.83x); the plan's guess was at most 2x. With the
  lookup per column (the same run, before the cut): 1.81x, 1.51x, 1.68x and 1.89x. Per clip
  chunk at level 1 the grove reads 27.34 ms against 2.41 bare (the level-1 drapes), the glade
  2.62 against 1.95. Every figure: [Plan 0122's readings log](../plans/done/logs/0122.md), Phase 8;
  the `sizes` and `first` arms in its Phases 3 and 4.
- **Drape lay pruning (Plan 0116 Phase 3b, 2026-12-08, 46073dc5, `parts::reading::roots_lay`,
  dev profile at opt-level 2, Ryzen 9 5900HS, one thread, exclusive perf lock, interleaved
  median of 3, load 34 to 58: loaded, indicative):** `drape::Cut` z-band skip and per-subtree
  xy pruning in `drape::lay_in` cut whole-drape lay time over 768 chunks from 902.1 to 21.0 ms
  (43.0x) on the giant broadleaf v0 column and from 1661.8 to 56.1 ms (29.6x) on the grove core
  8x8 column, with 0 chunks differing (`docs/plans/logs/0116.md`, Phase 3b).

## Fast flight over the hills: the generation's cost and the keep (Plan 0135)

- **Generation (Plan 0135 Phases 2 and 4, 2026-12-06, RTX 3080 Laptop box, release with
  `--features profiler`, `--source outdoor --profile high --glide 300`, 8 workers, exclusive
  perf lock, every run ending hot at Tctl 91 to 95 C):** `source: hills chunk` 0.837 to 0.842
  ms a call on the tip (3660be52) against 2.566 to 2.942 on the rock-band fix (3cff4f59), tip
  over base 0.284 to 0.328; generations a second in the dump's window 4 688 to 4 756 against
  2 350 to 2 755. The cut takes the cave's built brick for a mixed deep brick instead of
  reading it again voxel by voxel; output bit-identical to the fix.
- **Residency at 30 m/s, headless:** the tip holds the full ball (18 400 to 19 167 of 17 077)
  and the LOD shell (41 127 to 42 078 of 40 700) at 30 and 60 s, `queued` 0 to 1 517 at 60 s;
  the base held the full ball and 7 236 to 8 273 LOD chunks with 32 398 to 33 102 queued.
  Residency latency p95 94 to 114 ms on the tip against 250 to 308 on the base. At `--glide
  100` (10 m/s): p95 89 ms, max 130 against 251 and 322.
- **The frame beside it (read, no bar):** frames over 33.3 ms from 10 s on 579 to 598 on the
  tip against 325 to 396 on the base, as the shell now loads: `mirror sync` 3.96 to 7.28 ms a
  frame, the mirror writing about twice the records. The mirror's `pending` max 3 117 to 13 258
  against 313 to 517 (`docs/backlog.md`, "The streamed mirror uploads a fraction").
- **The owner's window (2026-12-06, 3660be52, `--profile high`):** about 12 m/s by keys holds;
  at 30 m/s (`--glide 300`) the frame is smooth but the shell falls behind (41 s: `queued`
  23 458, LOD 18 032 of 40 700; in view landed 16.8 s after the first world frame). The
  headless pairs drain; the window does not.
- **The keep's RAM (Plan 0135 Phase 3, loaded):** at full outdoor residency the keep holds the
  whole ring, 40 700 chunks at 454 MiB (11.4 KiB a chunk by the persistence accounting; the
  plan guessed 26 KB) under its 512 MiB default cap; process peak 2.57 GB against 1.70 GB
  without the keep (862 MB more against the 476 MB the keep accounts). In the 30 m/s glide
  378 to 385 MiB at 60 s, about 1 960 promotions a second taken from it.

Every figure: [Plan 0135's readings log](../plans/done/logs/0135.md), Phases 2 to 5.

## Ruins band early-outs, halo/site caches and `SITE_OFFSETS` (Plan 0150)

- **Overgrown canyon chunk and residency generation (Plan 0150 Phase 4, 2026-12-18, `d20568ba`,
  Ryzen 9 5900HS, release, exclusive perf lock, loaded and CPU-capped at `3301 / 4683 MHz`:
  indicative; uncapped quiet re-read owed):**
  - `decor_cost time --scene canyon` (64 chunks `[43,19,3]..[47,23,7]`): plain **0.005 ms** vs
    1.35 ms NFR §5 baseline (**270x** via level-0 `canyon.band` early-out), halo **0.023 ms**,
    whole overgrown **1.737 ms** vs 5.92–5.95 ms (**3.4x**).
  - `decor_cost residency --scene canyon --workers 4` (57,777 chunks: 17,077 full + 40,700 LOD):
    bare **5.7 s** (**10,136 chunks/s**, 1.58x–1.91x faster vs Plan 0114's 9.0–10.9 s);
    `--overgrown` **67.5 s** (**856 chunks/s**, 2.11x–2.50x faster vs Plan 0114's 142.4–168.9 s).
  - Full figures and bit-identical proof hashes: [Plan 0150's readings log](../plans/done/logs/0150.md).

## Mirror sync, delta bake residency and `PoolAlloc` bitsets in flight (Plan 0151)

- **Flight streaming and mirror sync ABBA (`a8109e53` vs `e04bee86`, 2026-12-18, ROG Zephyrus G15
  GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, Floor 1920 x 1080, `--path <scene> --path-mode
  bench --frames 1800 --report --profiler-dump`, `--settle-far` on `outdoor`/`ruins`, exclusive
  perf lock, `live/p5-abba/`):**
  - `outdoor` (load `2.66-3.10`, uncapped): `update + poll + sync` p99 `21.19 -> 19.84 ms`
    (`-6.4%`, max `45.31 -> 31.82 ms`, `-29.8%`); `sync_us` p99 `17,751 -> 17,145 us` (`-3.4%`);
    `alloc_us` p99 `11,138 -> 4,492 us` (`-59.7%`, with `far_us` p99 `6,668 us` split out);
    `belt_copies` p99 `948 -> 835` (`-11.9%`); `over_33ms` `129 -> 114.5` (`-11.2%`).
  - `ruins` (load `6.30-7.93`, CPU capped `3301/4683 MHz`: loaded, indicative):
    `update + poll + sync` p99 `32.47 -> 25.54 ms` (`-21.3%`, max `59.22 -> 42.41 ms`, `-28.4%`);
    `sync_us` p99 `25,376 -> 22,134 us` (`-12.8%`); `alloc_us` p99 `18,784 -> 4,659 us`
    (`-75.2%`, with `far_us` p99 `8,620 us` split out); `belt_copies` p99 `827 -> 678` (`-18.0%`);
    `over_33ms` `403 -> 349` (`-13.4%`).
  - `cave` (load `3.19-5.45`, CPU capped `3301/4683 MHz`: loaded, indicative):
    `update + poll + sync` p99 `19.94 -> 19.09 ms` (`-4.2%`); `sync_us` p99 `16,175 -> 15,167 us`
    (`-6.2%`); `belt_copies` p99 `1,566 -> 1,422` (`-9.2%`).
  - Full tables and `tree.txt` breakdowns: [Plan 0151's readings log](../plans/done/logs/0151.md).

## Grand Canyon strata, sheer-cliff `rock_floor` and arid scrub generation (Plan 0154)

- **CPU generation throughput (2026-12-20, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS, release):**
  - `decor_cost time --scene canyon` (64 chunks): `plain` median **0.007 ms**, `halo` median
    **0.022 ms**, `whole` overgrown median **1.707 ms** (vs Plan 0150 `1.737 ms`, `-1.7%`).
  - Phase 2 `ruins::reading::generation` (`1078` chunks, pre-Phase 4b): `canyon 144.3 ns/col`
    (`+1.2%` vs `3544bd38`), `overgrown=true 6.627 ms/chunk` (`+2.3%` vs `3544bd38`); Phase 4b
    sparse arid scrub lowered settled far-field live quads by `-13.0%` (`overlook` `23.29M ->
    20.26M`) and `-13.6%` (`canyon` `24.64M -> 21.28M`).
  - Full readings: [Plan 0154's readings log](../plans/done/logs/0154.md).

## View-ordered streaming and coalesced far columns (Plan 0161)

- **Fast `30 m/s` flight ABBA (`c6eb4b41` vs `a5a7653c`, Plan 0161 Phase 3, 2026-12-21, ROG Zephyrus G15
  GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, Floor 1920 x 1080, `--glide 300 --frames 900
  --profiler-dump`, 2-pair interleaved ABBA under exclusive perf lock, uncapped, load `3.60-9.05`
  loaded / indicative, `live/p3-abba/`):**
  - `outdoor`: `mirror sync: far columns` total over last 240 frames `437.86 / 441.62 ms` (mean
    `439.74 ms`) -> **`152.79 / 165.25 ms`** (mean **`159.02 ms`**, **`-63.8%`**, `>= 40%` target
    met); `far field: filled` during flight `10.62 / 9.95 s` -> **`8.26 / 8.19 s`** (`-20.0%`;
    `L3=3.96/4.00 s, L2=5.86/5.86 s, L1=8.26/8.19 s`); `update + poll + sync` p50 `13.73 / 13.98 ms`
    -> `11.76 / 12.03 ms` (`-14.2%`); `frame CPU` p99 `64.78 / 68.13 ms` -> `59.20 / 58.54 ms`.
  - `ruins`: `mirror sync: far columns` total over last 240 frames `778.43 / 783.69 ms` (mean
    `781.06 ms`, p50 `4.20 / 4.15 ms`) -> **`330.91 / 329.58 ms`** (mean **`330.24 ms`**,
    **`-57.7%`**, p50 `0.426 / 0.002 ms`, **`-94.9%`**, `>= 40%` target met); base did not finish
    `far field: filled` in 900 frames while tip completed in `34.77 / 37.03 s` (`L3=5.20/5.68 s,
    L2=32.34/7.88 s, L1=32.88/34.90 s`), delivering `6.5-9.9x` more surface chunk landings
    (`refaded 102/110 -> 1008/686`) under Phase 1 view + surface-sibling `Tier::Full` ordering.
  - Full tables and `profile-top.mjs` diffs: [Plan 0161's readings log](../plans/done/logs/0161.md).

## Canyon pinyon pines, junipers, reeds and scrub generation (Plan 0185)

- **CPU generation & flora table build (2026-12-22, `980dc187`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS,
  release, exclusive perf lock, load `2.38-2.88`, uncapped `2862-3848 MHz`: loaded, indicative):**
  - `decor_cost time --scene canyon` (64 chunks `[43,19,3]..[47,23,7]`, 1 thread): `plain` median
    **0.005 ms** (`mean 0.005 ms`), `halo` median **0.016 ms**, `whole` overgrown median
    **1.235 ms** (`mean 1.242 ms`, vs Plan 0154 `1.707 ms`).
  - `ruins::shared_layers` (27 flora items across 5 layers: 4 pinyons, 4 junipers, 4 reed clumps,
    4 willow shrubs, 3 agaves, 3 sagebrush, 3 clumps, 2 flower patches): 1-thread baseline
    `285.90 ms` median (`281.03–291.26 ms`), cut to **146.17 ms** median (`140.86–147.68 ms`,
    `< 150 ms` met) via bit-identical scoped parallel build across up to 8 workers; warm cache hit
    **0.008 µs** (`< 1 ms` met); cached table RAM **792,968 B (`0.756 MiB`)** (`606,660 B` near +
    `186,308 B` far, `< 15 MiB` met).
  - Full readings: [Plan 0185's readings log](../plans/done/logs/0185.md).

## Kilometre-relief alpine mountains & `MountainForest` streaming (Plan 0166)

- **`--source mountains --shot lake --settle-far` (2026-12-25, ROG Zephyrus G15 GA503QS, Ryzen 9
  5900HS, RTX 3080 Laptop 8 GB, release, exclusive perf lock, load `5.00–7.05` loaded / indicative,
  `c8d2fc89`; [`docs/plans/logs/0166.md`](../plans/done/logs/0166.md)):**
  - `MountainSource` implements `WorldSource::direct_column = true` (voxel-identical to `fill` via
    `ROCK_SKIN_DEPTH = 12`) and exact analytical `footprint_z_bounds` early-outs (`< 0.01 ms` on
    air/deep-rock chunks); `MountainForest` derives `max_reach`, `max_up`, and `max_down` from its
    planted Plan 0188 whorled conifers.
  - Settled startup streaming: `17,077` near chunks mirrored in `p95 = 6,995–7,001 ms` (`max =
    7,203–7,212 ms`), worker mirror images `6.0–6.1 µs` mean (`masks 10.8 µs`, `verdict 10.4–11.2 µs`),
    `[44473, 44473, 44473]` far clip chunks settled with `0` refused/deferred and `0` blocking reads;
    steady-state `update + poll + sync` p50 **`0.014 ms`** (`p99 0.025–0.028 ms`).

## Tropical atoll, coral lagoon and open ocean ([Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md), 2026-12-26)

- **`--source beach --shot shore|overlook --time 12:00 --settle-far` (2026-12-26, ROG Zephyrus G15
  GA503QS, Ryzen 9 5900HS uncapped, RTX 3080 Laptop 8 GB, 8 workers, release, exclusive perf lock,
  load `6.23–13.38` loaded: indicative, `2a3e1a02` + Mode-4 cleanup;
  [`docs/plans/logs/0183.md`](../plans/done/logs/0183.md)):**
  - `AtollSource` evaluates integer bathymetry, 3D karst headlands/arch/peaks and planted
    `(Arc<Prefab>, Rot)` palms/corals in `O(1)` without region-tile erosion, returning
    `ClipFill::Uniform` across `~90–93 %` of pelagic ocean clip chunks (`[19593..20578,
    19783..21178, 19965..21417]` solid/air of `44,473` per level).
  - Warm `1 km` `far ground` (`level 3` in view) fills in **`462–479 ms`** (`0.46–0.48 s`, `10,731`
    L3 chunks; `streaming the far ground` stage `495.8–511.0 ms` warm, `1,412.6 ms` first cell) on
    `shore` and **`1,348–1,366 ms`** (`1.35–1.37 s`, `10,388` L3 chunks) on `overlook` (**met
    `<= 10 s`** by `7–20x`), settling all `[44473, 44473, 44473]` far clip chunks (`L1=0 ms, L2=0 ms,
    L3=0 ms` post-pre-roll) with `0` refused/deferred and `0` blocking reads.
  - Warm `streaming the near chunks`: **`161.6–231.4 ms`** (`shore`) / **`517.7–526.8 ms`**
    (`overlook`), `17,077` full chunks resident; steady-state `update + poll + sync` p50
    **`0.011–0.016 ms`** (`p99 0.020–0.101 ms`).

## Undergrowth, boulders, driftwood and `FungalGrove` near-chunk generation ([Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md), 2026-12-27)

- **`--woods biomes` near-chunk generation vs bare hills (`planted_fungal::reading::biomes_near_chunk_gen_vs_bare_hills`, commit `43e718cdb`, Ryzen 9 5900HS, `--release`, `perf-lock.sh exclusive`, load `5.59 -> 4.55`, `3519–3720 MHz`, `87–88 C`, loaded: indicative, `live/p5-cpu-readings.log`; [`docs/plans/logs/0200.md`](../plans/done/logs/0200.md)):**
  Interleaved ABBA median of 64 surface chunks (`z = (hills.height - 16) / 64`) per biome core/border on `seed = 1`, bare `OutdoorSource` vs `ForestSource` (`Woods::Biomes`, `TreeDensity::Forest`):
  - `grove_core`: `1.962 ms` bare -> `3.078 ms` biomes (**`1.57x`**, met `<= 2.0x`)
  - `conifer_core`: `2.167 ms` bare -> `2.873 ms` biomes (**`1.33x`**, met `<= 2.0x`)
  - `glade_core`: `2.120 ms` bare -> `2.378 ms` biomes (**`1.12x`**, met `<= 2.0x`)
  - `fungal_core` (`FungalGrove`): `2.119 ms` bare -> `3.474 ms` biomes (**`1.64x`**, met `<= 2.0x`)
  - `grove_glade_edge`: `1.952 ms` bare -> `2.927 ms` biomes (**`1.50x`**, met `<= 2.0x`)

## `96 m/s` turbo-flight, moving-sun and `32`-shard `ImagePool` streaming ([Plan 0204](../plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md), [ADR-0143](../adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md), 2026-12-27)

- **Headless RTX 3080 Laptop 1080p 2-pair ABBA (`51d7f471a` vs `main` `5c7ca68ef`, Ryzen 9 5900HS, `--release --features profiler`, `perf-lock.sh exclusive`, load `2.21–11.23`, loaded: indicative; `live/p4-rtx/`, [`docs/plans/logs/0204.md`](../plans/done/logs/0204.md)):**
  - **Worker `SlotImage` cap refusals (`32`-shard evicting `64 MiB` `ImagePool`):** `mountains` `--glide 960` **`12,333 -> 5,051–5,076`** (`-59%`), `beach` `--glide 960` **`12,044–12,052 -> 4,728`** (`-61%`), `ruins` `--glide 960` **`13,391 -> 8,381–8,387`** (`-37%`), `path-ruins` **`12,503 -> 4,963`** (`-60%`); all remaining refusals are outer-rim `d2 > 16` fast-skips while near chunks (`d2 <= 16`) evict farthest entries.
  - **`far` p99 (`FarState::scroll` + `FarOrder` + `ViewEpoch` hysteresis):** `mountains` **`26.95–39.08 -> 12.64–12.80 ms`** (`-61%`), `beach` **`20.41–22.57 -> 11.09–13.96 ms`** (`-42%`), `ruins` **`21.78–64.72 -> 14.02–15.12 ms`** (`-66%`), `notre-dame` **`18.25–47.50 -> 12.62–14.56 ms`** (`-59%` at `2x` glide speed), `path-outdoor` **`13.38 -> 8.48 ms`**, `path-ruins` **`14.35 -> 7.78 ms`**.
  - **Residency latency p95 (`after the first frame`):** `path-outdoor` **`178 ms`** (base `166 ms`), `path-ruins` **`314 ms`** (base `347 ms`, **met** `< 500 ms`); `96 m/s` glides: `ruins` **`375–550 ms`** (base `557–595 ms`), `mountains` `815–845 ms` (base `733–870 ms`), `beach` `1,470–1,477 ms` Floor (base `1,703–1,768 ms`), `notre-dame` (`--glide 1920`, `r_full = 32`) `8,863–9,674 ms`.
  - **Multi-chunk incremental steps (`MAX_INCREMENTAL_STEP = 8`):** cut `stream: request chunks` p50 on `notre-dame --glide 1920` from **`35.25 ms` -> `3.04 ms`** (`-91%`), and 32-shard `ImagePool` cut `mirror sync: take image` p50 from **`6.60 ms` -> `0.000 ms`** (`alloc` p50 `7.24 -> 0.02 ms`).
  - **Interactive owner window (`live/session1.log`, `51d7f471a`):** `notre-dame`, `mountains` (32x cloud climb + sunset scrub) and `beach` (`18,186` frames: `update + poll + sync` p50 **`0.018 ms`**, `frame CPU` p50 **`2.259 ms`**, `0` black `3.2 m` squares) all passed Phase 5.

## Notre-Dame `5 cm` `--path notre-dame` flight streaming ([Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-28)

- **`--source notre-dame --path notre-dame --path-mode bench` (`59.0 s`, `3,420` measured frames +
  `120` warmup, `r_full = 32, r_lod = 34`, `Floor` `1920x1080`, ROG Zephyrus G15 GA503QS, RTX 3080
  Laptop P0 `1740 MHz`, `perf-lock.sh exclusive`, load `2.46 -> 3.55`, loaded: indicative;
  `live/p3-nfr/path-floor/{run.log,run.json}`, [`docs/plans/logs/0179.md`](../plans/done/logs/0179.md)):**
  - `gpu_ms` p50 / p95 / p99 / max: **`11.581` / `13.972` / `14.560` / `16.777 ms`** (`<= 16.6 ms` p99).
  - `streaming.sync_us` p50 / p95 / p99 / max: **`7.727` / `17.918` / `24.581` / `123.769 ms`**
    (`select` `0.720 / 14.009`, `copy` `1.653 / 13.700`, `alloc` `3.484 / 4.997`, `far` `0.002 /
    8.356 ms`), `pool_full = 0`; post-Plan-0204 settled `--settle-far` residency (`b0e85f8c5`) mirrors
    all `137,065` near chunks in `p95 6.29–6.42 s` (`max 6.49–6.61 s`) with `0` blocking reads and
    steady-state `update + poll + sync` p50 `0.013–0.015 ms`.

## Five-level split inner/outer clip rings and `PlantedSource` level pruning ([Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), `b6e97c2f2`, 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, `--release`,
`perf-lock.sh exclusive`, `live/p4-abba/`; [`docs/plans/logs/0201.md`](../plans/done/logs/0201.md)):

- **Split 5-level clip ball (`r_clip = 17` on `L1..L4`, `r_clip = 22` on `L5`):** total settled
  clip-chunk residency is **`126,389`** (`4 * 20,479 + 44,473`, `-5.3%` below 3-level `133,419`)
  while extending the horizon `4x` to `40,960` voxels (`4.096 km` at `10 cm`, `2.048 km` at `5 cm`).
  Earlier 3-level baseline (`e32d9012`, Plan 0033 / Plan 0139): clip generation throughput
  **`6.68e7` cells/s/worker**, clip residency p95 within one level step (**`0.91 / 1.75 / 2.77 s`**),
  and uniform clip chunks skipping meshing; `drape::Cut` + `lay_in` cut giant root-drape lay `43.0x`
  (`21.0 ms`, `46073dc5`, Plan 0116).
- **`PlantedSource::plants_near_level` & `retain_porous_crown` height guard (`svet-world`):**
  skipping scatter layers whose items write nothing at clip `level` (bit-identical via `Scatter::judge`'s
  lazy cross-layer memo) and gating `L4..L5` porous crown rescue to canopies spanning `>= 3` cells
  in height (`>= 4.8 m` at L4, `>= 9.6 m` at L5) keeps `L5` `far ground` settle times under `<= 3 s`
  on **`outdoor`** (`0.52–1.05 s`), **`notre-dame`** (`0.69–0.79 s`), and **`mountains`**
  (`1.12–1.39 s`). On **`ruins`**, `L5` `far ground` reads `47.0–47.2 s` (`11,137` L5 chunks,
  down from `106.5 s` pre-fix) because `apps/ruins/src/lib.rs`'s 16-entry `SITE_CACHE_LIMIT`
  (`4 x 4` regions = `1 km^2`) thrashes across `1,024` regions over the `8.2 km` L5 footprint
  (outside Plan 0201's touched crates; `cb45e751d` on `main` subsequently sharded `SITE_CACHE` to
  `8,192` regions).

## Nepal Himalayas `5.2 km` Khumbu DEM streaming and uniform early-out ([Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md), `f7849e913`, 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, `--release --features
profiler`, `perf-lock.sh exclusive`, `live/p4-rtx-abba/`; [`docs/plans/logs/0203.md`](../plans/done/logs/0203.md)):

- **Analytical `footprint_z_bounds` early-out & `z`-band scatter cull (`apps/nepal/tests/cpu.rs`):**
  early-outs **`> 90 %`** of air and deep-crust chunks across the `49,000`-voxel vertical column as
  `Brick::Uniform` / `ClipFill::Uniform` with `0` amplified column evaluations, and skips
  `PlantedSource` scatter entirely on chunks above `PLANT_MAX_Z = 8,500` (`~4,850 m` ASL).
- **`L5` `far ground` settle (`--source nepal --settle-far`, 8 workers, 12 cells):** **`637–688 ms`**
  (`tarn`), **`640–821 ms`** (`amadablam`), **`808–809 ms`** (`glacier`), **`1,299–1,394 ms`**
  (`summit`) — all **met `<= 3.0 s`**, settling all `[20479, 20479, 20479, 20479, 44473]` clip
  chunks with `0` refused quads, `0` deferred syncs, `0` blocking reads, and steady-state
  `update + poll + sync` p50 **`0.017–0.022 ms`**.

## `ruins` `L4..L5` coarse bounds and frustum-first clip priority ([Plan 0212](../plans/done/0212-pipeline-cache-frame-0-warm-up-and-clip-priority.md), [ADR-0150](../adrs/0150-device-pipeline-cache-frame-zero-warmup-and-frustum-first-clip-priority.md), over `fde21ba1c`, 2026-12-29)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan NVIDIA `615.78.08`, `--release`, `perf-lock.sh exclusive`, load `5.59 -> 7.19`,
`live/p4-{cold,warm,screen,arrival}.{out,err}`, [`docs/plans/logs/0212.md`](../plans/done/logs/0212.md)):

- **`ruins` 5-level `L5` `far ground` settle (`<= 3.0 s` met, down from `39.1–47.2 s`):**
  widening `apps/ruins::Bounded` from `3` to `5` levels, setting `Decoration::MAX_COARSE_LEVEL = 3`
  on `Moss`/`Stain` (`0` `L4..L5` `Halo` allocations), skipping `FarCopy::build` at `level >= 4`
  when `max_dim < (2 << level)` (`0` `RuinsSurface::sample` calls across all `6` `ruins` scatter
  layers at `L5`), and filtering `svet_runtime::startup::far_ground` by `frustum_holds_clip` cut
  `--source ruins --profile rich` `L5` `far ground` to:
  - Warm headless (`--path ruins`, `7,234 / 7,234` exact-frustum L5 chunks): **`529 ms`** over `8`
    syncs (`streaming the far ground` stage **`698.6 ms`**).
  - Warm `--loading-screen on` (`8,018 / 8,018` exact-frustum L5 chunks): **`324 ms`** over `8`
    syncs (`streaming the far ground` stage **`396.6 ms`**).
  - Warm headless 180-frame (`8,018 / 8,018` exact-frustum L5 chunks): **`636 ms`** over `10`
    syncs (`streaming the far ground` stage **`799.9 ms`**).
  - Cold headless (`--path ruins`, `7,234 / 7,234` exact-frustum L5 chunks): **`1,244 ms`** over
    `53` syncs (`streaming the far ground` stage **`1,426.3 ms`**).
- **Frustum-first clip priority & steady `VIEW_MARGIN_DEG` startup view (`--headless --source ruins --profile rich --frames 180 --adapter NVIDIA`):**
  demoting `margin == true` turn-margin clip jobs to worker class `4` behind `Tier::Full` (class
  `2`) and `PLACE_CASTER` + exact-frustum `L1..L4` (class `3`), while holding one steady `10 deg`
  margin frustum view from `residency_step` through Frame 0 (`0` `view_epoch` bumps), streamed
  **`+6,676`** new `Tier::Full` foreground chunks across Frames `1..=180` (`8,364` total
  `Tier::Full` chunks, well past the `2,033`-chunk pre-roll footprint; `pulled changes` p50/p99
  `21 / 165` per frame; `6,828` worker images used, `0` refused; `bake queue depth` `634` at frame
  `0` -> `1,160` at frame `60` -> `1,628` at frame `120`; `update + poll + sync` p50 `0.683 ms`,
  `march GPU` p50 `15.060 ms`, `0` blocking reads).

## Batched post-lock `ChangeFeed` ring, `DEFAULT_PULL_MAX = 16,384` and worker-freed evictions ([Plan 0216](../plans/done/0216-read-only-chunk-handle-and-streaming-clip-retention.md), [ADR-0152](../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md), `9390e43fc`, 2026-12-30)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS capped `12 jobs 16G`, NVIDIA GeForce RTX
3080 Laptop GPU 8 GB, `--release --features profiler`, commit `9390e43fc` over `c056b56e4`, `perf-lock.sh exclusive`, load `3.64–5.37`
loaded: indicative; `live/p4-rtx-v3/`, [`docs/plans/logs/0216.md`](../plans/done/logs/0216.md)):

- **`96 m/s` `r_full = 32` `notre-dame --glide 1920` (2-pair ABBA over `c056b56e4`, `600` frames):**
  post-`chunks.write()` batched `ChangeFeed::apply_batch` (`1` mutex lock vs `3,200`), `ChunkBuildHasher`
  + zero-`HashSet` sorted-merge `ResidencyPlan::sweep_all`, worker-thread sole-owner `Chunk` trash
  reaping, partial-only `WindowQueue::bricks`, and `FeedCaps::DEFAULT.gone = 8,192` /
  `EVICT_MAX_PER_POLL = 8,192` / `DEFAULT_PULL_MAX = 16,384` cut combined `stream: take arrivals` +
  `mirror sync: pull` p50 by **`-54.65%`** (`27.355 ms` [`15.615 + 11.740`] -> **`12.407 ms`**
  [`11.622 + 0.785`]), cut `mirror sync: pull` p50 by **`-93.3%`** (`11.740 -> 0.785 ms`, `0`
  `142,500`-chunk `HeldCheck` sorts, `unread_changes` `0/0`), cut `stream: request chunks` p50 by
  **`-25.4%`** (`2.954 -> 2.205 ms`), raised post-frame-0 mirrored chunk throughput **`19.6x`**
  (`2,366 -> 47,816` chunks), and cut flight `VmHWM` by **`-0.98 GB`** (`7.70 -> 6.73 GB`).
- **Tester paths (`Floor` `1920x1080`, `exclusive`):** `--path outdoor` `update + poll + sync` p50
  **`0.020 ms`**, `--path ruins` **`0.410 ms`**, settled `beach` **`0.018 ms`** (`<= 1.0 ms` met,
  `unread_changes` `0/0`, `refused [0, 0, 0]`).
