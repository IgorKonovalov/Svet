# NFR section 8: collision and coarse grids, the readings

> The budgets and their table are in `../nfr.md` section 8; this file holds every reading
> taken against them, in the order recorded, each naming its machine, bench and commit. New
> readings go here. A reading that replaces a proposal also updates the table in `nfr.md`. A
> bare `§N` in this text is a section of `nfr.md`. Moved here from `nfr.md` on 2026-12-01.

## Plan 0004's lines: the controller tick, the sweep, the coarse grid and the walkable map

**Readings (dev reference, quiet box, AMD Ryzen 9 5900HS laptop, Linux, commit b94622a (the
merge of `main` into Plan 0004's branch; `svet-sim` identical to cf3bbc6), `cargo bench`,
criterion median (low, high), exclusive perf lock, load average 1.7 to 2.3 at each start):**

- **Controller tick:** `60 ticks of the F6 staircase, all on terrain` 156.01 µs (155.84,
  156.21), **2.60 µs per tick**; `300 ticks of the F6 course` 522.16 µs, 1.74 µs per tick;
  `1000 ticks of the F6 course` 772.89 µs, 0.77 µs per tick (most of those ticks are free fall
  past the fixture's extent). Under the 20 µs line. The worst case, a 64-iteration grazing
  corner sweep inside a tick, is not benched.
- **Controller tick with depenetration (Plan 0016 Phase 1, an overlap test at every tick's
  start):** `60 ticks of the F6 staircase, all on terrain` 108.17, 110.59 and 109.61 µs
  against 108.56, 108.35 and 111.60 µs for the same bench at e23f309 (no overlap test),
  alternated on the same box: AMD Ryzen 9 5900HS laptop, Linux, not quiet (load average 13.4
  falling to 5.2, other processes running), no perf lock. About **1.8 µs per tick**; the two
  arms do not separate. The 156.01 µs above was not reproduced on this day by either arm.
- **Sweep:** `1000 sweeps of the F2 wall case` 26.303 ms (26.295, 26.312), and 26.264 ms on
  a second run: **26.3 µs per sweep**, against the 5 µs proposal. The owner accepted the
  measured figure as the line at 17.5 µs (fe50d6d); the walk-check fix pass (closes-on filter,
  overlap guard, rounded-up step length; ADR-0005 Outcome) raised it to 26.3 µs. **The
  owner accepted 26.3 µs as the line (2026-10-17)**, with a sweep profile scheduled only
  when a scene sweeps more than about 100 bodies a tick.
- **Coarse grid update** after a radius-10 (1 m) carve on the solid world: 100 updates
  1.3544 ms (1.3528, 1.3560), **13.5 µs per update**. **Walkable update** from those changes:
  807.17 µs (805.83, 808.64), **8.1 µs per update**. Both under their lines. Plan 0003's
  `mixed` world was not on the branch; the bench runs on the solid world.
- **Coarse grid update on the server path (Plan 0018 Phase 5):** the server updates its grid
  over each applied op's aabb, in op order on the server thread. `cargo bench -p svet-net
  --bench tick` (100 radius-1 m carves on `solid3_world()` each followed by
  `CoarseGrid::update_aabb`, against the carves alone), AMD Ryzen 9 5900HS, Linux, a9014d0
  plus the phase's bench arm, exclusive perf lock, not quiet (1-minute load 14.46 falling to
  6.50), three alternated rounds: 1.4764, 1.4876 and 1.2249 ms per 100, **12.2 to 14.9 µs per
  update**, under the 50 µs line and beside the 13.5 µs above.
- **Coarse grid RAM:** 6 553 600 B at the level (3200 chunks, `flythrough --level --seed 1`,
  fe50d6d). At 32 × 32 × 32 chunks it is 67 108 864 B by the same 2048 B per chunk
  (arithmetic, not read). Grid build at the level, one thread (`world_budget --chunks 20x20x8
  --seed 1`): 156.3 ms at the close review; grid plus walkable map in the fly-through 231 ms.

## Plan 0079's lines: the surface mover, `solid_gradient` and the locomotion of 64 entities

**Readings for Plan 0079's lines (AMD Ryzen 9 5900HS laptop, Linux, exclusive perf lock, each
loaded: indicative, not quiet; the plan's readings log `docs/plans/logs/0079.md` has the
runs):**

- **Surface mover tick** (`cargo bench -p svet-sim --bench surface`, criterion median (low,
  high), commit 22d62f05 plus the Phase 1 tree, load 18.7 falling to 9.1): one tick attached on
  the F1 floor **431.19 ns** (429.17, 433.62); one tick rounding the cube's edge 870.92 ns
  (837.22, 912.82); one `probe_ahead` on F2 365.36 ns (350.12, 383.26). Under the 20 µs
  proposal.
- **`solid_gradient`** (`cargo bench -p svet-world --bench gradient`, commit 26f63d9b, load 3.64
  falling to 2.96) on `Full` bricks: at `half` 2 333.92 ns (333.25, 334.61); at `half` 6
  **917.90 ns** (915.73, 920.44). Under the 5 µs proposal.
- **Locomotion of 64 entities a tick** (Plan 0079 Phase 4, e1894054, release):
  `reading::the_tick_cost_at_64` (`apps/flythrough/tests/cpu/wander.rs`, 64 bodies in the room
  course, 300 ticks then 600 timed, load 4.87 falling to 2.31): walkers p50 **351.7 µs** (p99
  577.8, max 632.8); spiders p50 **1412.8 µs** (p99 1745.2, max 1849.6). In the fly-through
  (`--headless --render 1920x1080 --frames 2700 --adapter NVIDIA --entities 64 --entities-walk
  on`, the exit row's `tick`, load 2.5 to 5.8): walkers 367 µs (`--level`) and 397 µs
  (showcase); spiders on the showcase 2839 µs (36 drawn, 28 over the part cap), over the 1.5 ms
  guess.
- **The frame CPU those runs cost** (§2's streaming and CPU line, against the built-in walkers
  with no mover at the same count and source, same binary): `--level` x16 1.857 to 1.942 ms
  p50 (+0.09 ms, guess +0.3); `--level` x64 2.156 to 2.577 ms (+0.42 ms); showcase walkers x64
  2.467 to 2.862 ms (+0.40 ms); showcase spiders x64 2.467 to 5.535 ms (**+3.07 ms**, guess
  +1.5 ms). The owner's window (2026-11-18) did not notice the cost at either count.
- **Locomotion of 64 entities a tick (Plan 0148 Phase 4, ROG GA503QS, AMD Ryzen 9 5900HS,
  NVIDIA RTX 3080 Laptop 8 GB, release, exclusive perf lock, loaded + CPU-capped
  `3301/4683 MHz`, before load `7.55 8.48 7.62` cpu `67C`, after load `3.01 6.90 7.14` cpu
  `66C`, `live/p4-entities-64.log`):** after `SurfaceMover` scratch `Boxes` reuse, voxel-cached
  `solid_gradient`, side-wall graze/crease filtering and hoisted `Walkers::step` skip (and
  after `edc2326e`'s `MAX_MOVE_SWEEPS` slide loop, which landed after `e1894054`):
  `reading::the_tick_cost_at_64` (`apps/flythrough/tests/cpu/wander.rs`, room course, 300 warmup +
  600 timed): walkers p50 **322.2 µs** (p99 486.3, max 524.7); spiders p50 **3364.8 µs** (p99
  3826.4, max 4005.8). In the fly-through (`--source showcase --headless --render 1920x1080
  --frames 2700 --adapter NVIDIA --entities 64 --entities-walk on`): spiders `tick` **2761 µs**
  (36 drawn, 28 over the part cap; still over the 1.5 ms guess under the 3.30 GHz cap), frame
  CPU p50 **4.144 ms** (down from 5.535 ms at `e1894054`), wall p50 9.225 ms, march GPU p50
  4.302 ms. An uncapped quiet re-read remains owed.

## Plan 0162 Phase 2: fixed-point support easing on `SurfaceMover`

- **Surface mover tick** (`cargo bench -p svet-sim --bench surface`, criterion median (low,
  high), AMD Ryzen 9 5900HS laptop, Linux, exclusive perf lock, uncapped `4683/4683 MHz`,
  loaded indicative: load `2.54 -> 3.03`, Plan 0162 Phase 2 over `5593c795`): one tick attached
  on the F1 floor **661.79 ns** (659.44, 664.41; **0.662 µs**); one tick rounding the cube's
  edge **1.104 µs** (1.100, 1.109); one `probe_ahead` on F2 **227.85 ns** (227.10, 228.59).
  All well under the 20 µs proposal.

## Plan 0172 Phase 3: fixed-point rigid-body solver (`svet-physics`, ADR-0127)

- **Rigid-body step (`cargo bench -p svet-physics --bench step`):** AMD Ryzen 9 5900HS (ASUS ROG
  Zephyrus G15 GA503QS, Arch/Omarchy Linux), exclusive perf lock (`perf-lock.sh exclusive`),
  commit `3ae7c778` (2026-12-20):
  - `step_64_active_colliding` (4x4x4 = `64` tightly colliding `8^3` bodies on floor): median
    **`1.2445 ms`** (`[1.2422 ms, 1.2472 ms]`, **met** `<= 1.5 ms` proposal, `-17.0 %`).
  - `step_128_sleeping` (`128` sleeping `Prop` bodies on floor, `0` active islands): median
    **`2.46 ns`** (`[2.44 ns, 2.48 ns]`, **met** `< 20 µs` proposal, `-99.99 %`).

## Post-`v0.100.0` uncapped 64-spider locomotion reading (`fdafa4f8`, 2026-12-25)

- **64 showcase spiders (`target/release/flythrough --source showcase --headless --render 1920x1080
  --adapter NVIDIA --entities 64 --entities-walk on --frames 180 --profiler-dump`, release with
  `--features profiler`, ROG Zephyrus G15 GA503QS, AMD Ryzen 9 5900HS **uncapped** at load `2.42`,
  CPU `76 -> 75 C`, NVIDIA RTX 3080 Laptop 8 GB, exclusive perf lock, 2026-12-25):** with Plan
  0172's widened `EntityMirror` drawing all **`64/512` spiders (`896/2048` parts, `0` over,
  `99/32768 KiB` sparse pool, RSS `554.7 MB`)**, HUD `tick` reads **`3.254 ms`** (`3,254 µs`,
  **confirmed miss** against the `1.5 ms` guess; targeted by
  [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)), with
  `[main] walkers: move` p50 **`2.805 ms`** / p99 `3.832 ms`, `[main] entities: feed` p50
  **`0.658 ms`** / p99 `0.838 ms`, `frame CPU` p50 **`4.714 ms`** / p99 `8.047 ms`, `march GPU`
  p50 **`3.417 ms`** / p99 `3.490 ms` (`gpu:hit` `1.227 ms`), and `wall` p50 **`8.678 ms`** / p99
  `11.846 ms`.


## 64-spider locomotion fix and `O(active)` sleeping-prop physics ([Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md), 2026-12-25)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS uncapped `4683 MHz`, RTX 3080 Laptop 8 GB,
exclusive perf lock, `13f92267` / `16a6316c`, 2026-12-25; [`docs/plans/logs/0191.md`](../plans/done/logs/0191.md)):

- **64 showcase spiders (`--source showcase --headless --render 1920x1080 --frames 1200 --adapter
  NVIDIA --entities 64 --entities-walk on`, load `9.29 -> 9.57`):** lock-free `AtomicU64`
  `World::change_generation()`, 3D contiguous `SolidBox` merging and zero-alloc `EntitySet::set_pose` /
  `Clip::sample_into` cut HUD `tick` from `3.254 ms` (`fdafa4f8`) to **`0.873 ms`** (`873 µs`,
  **`-73.2%` / `3.73x` faster**, **met** `<= 1.5 ms` with `42%` headroom), dropping `frame CPU` p50
  `4.144 -> 2.070 ms` and `wall` p50 `8.678 -> 6.525 ms`.
- **`O(active)` `BodyWorld::step` (`cargo bench -p svet-physics --bench step --
  step_2_awake_300_sleeping`):** median dropped from `40.55 µs` (`[40.15, 41.05] µs`) to
  **`9.13 µs`** (`[8.61, 9.51] µs`, **`4.44x` faster**, Criterion `-80.8%`).

## Fixed-point sub-octant buoyancy and hydrostatic sleep ([Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md), [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), 2026-12-26)

`cargo bench -p svet-physics --bench step` on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped `3589–3681 MHz`, CPU `93 C`, exclusive perf lock, 1-min load `14.67 -> 7.80` loaded:
indicative, commit `13880005`; [`docs/plans/logs/0184.md`](../plans/done/logs/0184.md)):

- `step_64_active_buoyant` (`8 x 8 = 64` active colliding tilted `8^3` `600 kg/m^3` wooden crates
  straddling `z = 32` waterplane with sub-octant Archimedes buoyancy, anisotropic Morison drag,
  and peer contact manifolds): median **`1.1164 ms`** (`[1.1132, 1.1196] ms`, **met** `<= 1.75 ms`
  bar with `36.2 %` headroom).
- `step_128_sleeping_floating` (`128` hydrostatically sleeping floating `8^3` wooden crates on
  `z = 32` water, `0` active islands, plunge-gated `WavePacketRing`): median **`2.8767 ns`**
  (`[2.8610, 2.8956] ns`, **met** `< 25 µs` bar).
- Dry reference controls on the same run: `step_64_active_colliding` **`1.3361 ms`** (`[1.3274, 1.3465] ms`),
  `step_128_sleeping` **`2.8805 ns`** (`[2.8645, 2.8995] ns`), `step_2_awake_300_sleeping` **`7.2096 µs`**
  (`[7.0130, 7.4041] µs`).

## Off-grid body carving, impact fracture and body raycast ([Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md), [ADR-0137](../adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md), 2026-12-27)

`cargo bench -p svet-physics --bench step` on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped `3294–4237 MHz`, CPU `96 -> 86 C`, exclusive perf lock, 1-min load `7.62 -> 4.30`
loaded: indicative, commit `4432261d6`; [`docs/plans/logs/0195.md`](../plans/done/logs/0195.md)):

- `step_64_active_colliding` (`64` active colliding `8^3` bodies, non-fracturing): median
  **`1.3443 ms`** (`[1.3430, 1.3458] ms`, **met** `<= 1.50 ms`; **`1.2890 ms`** `[1.2860, 1.2922] ms`
  at lower load `4.49 -> 1.96`, `76 -> 82 C`, `+0 %` non-fracturing regression vs Plan 0184 `1.3361 ms`).
- `step_64_active_buoyant`: median **`1.1227 ms`** (`[1.1215, 1.1242] ms`; **`1.0902 ms`** at load `4.49 -> 1.96`, **met** `<= 1.75 ms`).
- `step_128_sleeping` / `step_128_sleeping_floating` / `step_2_awake_300_sleeping`: **`3.1046 ns`** / **`2.9671 ns`** / **`7.3323 µs`** (`2.7900 ns` / `2.7778 ns` / `6.5751 µs` at load `4.49 -> 1.96`, all **met**).
- `carve_body_16_split` (single `35 deg`-rotated `16^3` `Prop` split into 2 waking `Prop`s):
  median **`146.87 µs`** (`[145.11, 150.59] µs`, **met** `< 150 µs`).
- `fracture_16_impact` (single `16^3` brittle masonry block `8 m` impact fracture into waking
  `Debris` chunks + `RubbleBurst`s on the impact tick): median **`194.58 µs`**
  (`[194.07, 195.07] µs`, **met** `< 250 µs` with `22.2 %` headroom).
- `raycast_body_128_sleeping` (`BodyWorld::raycast` over `128` sleeping `Prop`s): median
  **`2.3534 µs`** (`[2.3506, 2.3565] µs`, **met** `< 15 µs` with `84.3 %` headroom).

## World-crush rigid-body step and sparse 720-axis detachment ([Plan 0197](../plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md), [ADR-0139](../adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md), 2026-12-27)

`cargo bench -p svet-physics --bench step` on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped `4245 -> 3518 MHz`, CPU `92 -> 85 C`, exclusive perf lock, 1-min load `3.06 -> 2.44`
loaded: indicative, commit `1b1690a79`, Plan 0197 Phase 5; final sparse body caps `MAX_BODY_AXIS = 720`,
`MAX_BODY_BRICKS = 3072`, `MAX_BODY_SOLID_VOXELS = 1_572_864`, `SupportSettings::DEFAULT.max_region = 8192`
at `8e7108572`; [`docs/plans/logs/0197.md`](../plans/done/logs/0197.md)):

- `step_64_active_colliding` (`64` active colliding `8^3` bodies, non-crushing): median
  **`1.3330 ms`** (`[1.3296, 1.3370] ms`, **met** `<= 1.50 ms` with `11.1 %` headroom; `0`
  regression vs Plan 0184 `1.3361 ms` and Plan 0195 `1.3443 ms`).
- `step_128_sleeping` (`128` sleeping `Prop`s): median **`11.918 ns`** (`[11.771, 12.059] ns`,
  **met** `< 20 µs`).
- `step_world_crush_16` (heavy `16^3` stone tower block smashing through a `2`-voxel wooden roof
  via `Dynamics::body_step` with ragged impact crater carve, `(J_stop - J_break)` velocity refund,
  `RubbleBurst` emission and `BodyStepResult::edit_result()`): median **`46.850 µs`**
  (`[46.535, 47.177] µs`).

## Constitutive restitution, mid-topple buckling and dead-weight comminution ([Plan 0205](../plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md), [ADR-0144](../adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md), 2026-12-28)

`cargo bench -p svet-physics --bench step -- 'step_64_active_colliding|step_128_sleeping'` on ROG
Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped `4043 -> 4042 MHz`, CPU `90 -> 93 C`, exclusive
perf lock, 1-min load `7.93 -> 7.37` loaded: indicative, Plan 0205 Phase 5 over `cdc2cb1e4`;
[`docs/plans/logs/0205.md`](../plans/done/logs/0205.md)):

- `step_64_active_colliding` (`64` active colliding `8^3` bodies with series-hardness restitution,
  Hertzian compressive-yield clamping and awake slenderness buckle guard): median **`1.4904 ms`**
  (`[1.4853, 1.4989] ms`, **met** `<= 1.50 ms` even under `load 7.93 -> 7.37 / 93 C`).
- `step_128_sleeping` (`128` sleeping `Prop`s): median **`11.751 ns`** (`[11.608, 11.903] ns`,
  **met** `< 10 µs`).
- `step_128_sleeping_floating` (`128` hydrostatically sleeping floating `Prop`s): median
  **`19.677 ns`** (`[11.639, 37.116] ns`, **met** `< 25 µs`).
- **Deterministic replay & DST pins (`crates/svet-physics/tests/replay.rs`, `crates/svet-dst/tests/physics.rs`):**
  `replay.rs` shear/crush cascade pin `0x10f5_a496_5fb5_5b35`, `svet-dst::physics` pin
  `0x9235_a9eb_86ba_eff7`, `svet-script-wasm` `33/33` (`0` native/Wasm desyncs).

## Zero-alloc narrowphase, `sleep_x`-indexed wake and compact fixed-point solver ([Plan 0219](../plans/done/0219-zero-alloc-physics-narrowphase-and-indexed-wake.md), 2026-12-30)

Interleaved ABBA `cargo bench -p svet-physics --bench step` comparing baseline `7134fe107` (`A`)
against Plan 0219 Phase 3 `ab41b09ca` (`B`) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped
`3822 -> 3423 MHz`, CPU `91 -> 86 C`, exclusive perf lock `perf-lock.sh exclusive`, 1-min load
`7.17 -> 3.97`; [`docs/plans/done/logs/0219.md`](../plans/done/logs/0219.md)):

- `step_64_active_colliding` (`4x4x4 = 64` active colliding `8^3` bodies):
  - `A1` (`7134fe107`): median **`1.4892 ms`** (`[1.4848, 1.4941] ms`)
  - `B1` (`ab41b09ca`): median **`1.0885 ms`** (`[1.0866, 1.0904] ms`)
  - `B2` (`ab41b09ca`): median **`1.0943 ms`** (`[1.0920, 1.0967] ms`)
  - `A2` (`7134fe107`): median **`1.4989 ms`** (`[1.4911, 1.5076] ms`)
  - Interleaved mean: **`1.4941 ms -> 1.0914 ms`** (**`-0.4027 ms` / `-26.95 %`**, `-26.77 %` vs
    Plan 0205's `1.4904 ms`, **met** `<= 1.50 ms` with `0.409 ms` / `27.2 %` margin).
- Control & wake benches (same exclusive lock hold, load `22.71 -> 8.21`, CPU `96 -> 89 C`):
  - `step_64_active_buoyant`: median **`1.0077 ms`** (`[1.0047, 1.0107] ms`, **met** `<= 1.75 ms`,
    down from `1.1227 ms`).
  - `step_1_wake_512_sleeping` (`wake_body` + `step` amid `512` sleeping `Prop`s via `sleep_x`
    X-interval queries + incremental woken-pair manifolds): median **`34.842 µs`**
    (`[33.061, 36.411] µs`, **met** `< 50 µs`).
  - `step_2_awake_300_sleeping`: median **`8.2844 µs`** (`[7.7496, 8.7913] µs`, **met** `< 25 µs`).
  - `step_128_sleeping` / `step_128_sleeping_floating`: **`11.090 ns`** / **`11.051 ns`** (**met**).
- **Zero-heap steady-state proof (`crates/svet-physics/tests/zero_alloc.rs`):** `try_with`-safe
  TLS `#[global_allocator]` records **`0` allocations / `0 B`** across `60` consecutive active
  colliding `BodyWorld::step` ticks of a mixed 32-compound + 32-single-box pile after 2 warm-up
  ticks, with `PhysicsScratch` retaining **`256,384 B` (`250.38 KiB < 256 KiB`)** high-water
  capacity and bit-identical replay hashes (`0x7f72_7588_c27f_38e0`, `0x10f5_a496_5fb5_5b35`,
  `13_733_797_925_974_319_432`).
