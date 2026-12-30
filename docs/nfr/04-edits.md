# NFR section 4: edits, the readings

> The budgets are in `../nfr.md` section 4, one bullet per figure; this file holds every
> reading taken against them, under the bullet's name, in the order recorded, each naming
> its machine, bench and commit. New readings go here. A reading that replaces a proposal
> also updates the bullet in `nfr.md`. A bare `§N` in this text is a section of `nfr.md`.

## Cost

**Readings (dev reference, AMD Ryzen 9 5900HS, Plan 0001):** `cargo bench -p svet-world
--bench edits` (100 radius-10 carves on a fresh solid world, every carve expanding uniform
bricks, the worst case): 4.92 ms (CI 4.87 to 4.98 ms), Phase 4 commit. In the fly-through
(`B` key, carves into an already dug cave, 1d61aba): 3.07 to 4.63 ms over about 20 runs.
Both miss the 2 ms budget; the budget stands (owner's call at the Plan 0001 close) and the
edit cost gets its own plan after Plan 0002.

**Reading (dev reference, AMD Ryzen 9 5900HS, Plan 0003, 96afb82):** the same `worst` case
reads 3.656 ms (CI 3.641 to 3.672 ms) with the dev box under outside load (load average
about 10), against 4.548 to 4.641 ms for the Plan 0001 edit path run alternately in the same
window; the fly-through `B` line (`--level --seed 1`) reads 3.33 to 3.41 ms against 4.42 to
4.46 ms. **Quiet-box reading at the Plan 0003 close** (a958ec1, same `svet-world` tree,
exclusive perf lock, 1-minute load under 3.5 and falling, nothing else running): `worst`
3.556 to 3.566 ms (CI 3.552 to 3.572 ms over two runs), `mixed` 2.586 to 2.596 ms, `tool`
8.119 to 8.120 ms; the fly-through `B` line 3.30 to 3.34 ms. It misses the 2 ms budget; the
budget stands (owner's call at the Plan 0003 close) and Plan 0014 is the second pass.

**Quiet-box reading at the Plan 0014 tip (dev reference, AMD Ryzen 9 5900HS, 5850218,
exclusive perf lock, 1-minute load 1.93 before and 1.50 after, paired and alternated with
the Plan 0003 tip 2129bfb):** `worst_warm` (the `worst` case after
`World::reserve_brick_arrays`) 3.034 to 3.054 ms (CI 3.031 to 3.057 ms over two runs);
`worst` 3.189 to 3.264 ms (CI 3.187 to 3.269 ms), against 3.549 ms for the Plan 0003 tip
in the same window; `mixed` 2.326 to 2.355 ms; `tool` 6.777 to 6.798 ms, `tool_warm` 6.660
to 6.688 ms. The fly-through `B` line (`--level --seed 1 --headless --bench 1`) reads 2.98
to 3.04 ms against 3.31 to 3.32 ms, three runs each. The warm figure assumes the reserve
runs off the edit path: the caller tops the pool up between frames (the fly-through does,
after each frame's edits), so a frame's expansions take pooled arrays instead of
allocating. Both readings miss the 2 ms budget; the 2 ms figure is unchanged, and the
remaining cost is the row write bounded by the brick representation (Plan 0014's close). The decision awaits the owner (a representation ADR versus a measured cap).

**Reading at the Plan 0021 tip (dev reference, AMD Ryzen 9 5900HS, ADR-0012's planar edit
kernel, exclusive perf lock, not quiet):** `worst_warm` 1.339 ms against 2.811 ms for the
Plan 0021 Phase 1 tip 992fdaa alternated in the same window (load 17.6; 1.485 against
2.864 ms at load 24.1); `worst` 1.356 against 3.527 ms. At the Phase 8 tree (8440aa9, load
10.4) `worst_warm` 1.516 ms and `worst` 1.538 ms; with the pool gone both cases build the
same world. The fly-through `B` line (`--level --seed 1 --headless --bench 1 --frames 1`)
reads 1.52 ms against Plan 0014's 2.98 to 3.04 ms. **Under the 2 ms line on the dev box**; no
baseline-GPU reading. The owner held the 2 ms figure on the dev box (2026-10-20), so the
line is **met on the dev box**. The allocation share the retired pool covered: 2495
expansions of 11.2 ns, 27.9 us, 1.8 % of the 1.516 ms `worst_warm`, under the 5 % that would
have called for per-class pools.

**Quiet-box re-read (dev reference, AMD Ryzen 9 5900HS, on AC with the performance profile
and governor, 2796062, exclusive perf lock, 1-minute load 1.81 at the start):** `worst`
1.793 ms, `worst_warm` 1.794 ms, `mixed` 1.417 ms, `tool` 5.823 ms, `tool_warm` 5.821 ms.
Paired with 8440aa9 (the Plan 0021 Phase 8 tree; `svet-world` is unchanged since),
alternated twice at load 1.76 to 2.27: `worst_warm` 1.785 and 1.789 ms on main against
1.783 and 1.783 ms, so the gap to the 1.34 to 1.52 ms above is machine state, not code, and
is unexplained. The fly-through `B` line reads **2.06, 2.07 and 2.09 ms**, over 2 ms and
under **2.2 ms, the line the owner set on 2026-10-20**. One more optimization pass is
planned; no baseline-GPU reading.

**Quiet-box reading at the Plan 0031 tip (dev reference, AMD Ryzen 9 5900HS, on AC with the
performance profile and governor, 8dad5ca, exclusive perf lock, 1-minute load 0.48 to 1.98
and no other process above 7 % CPU before every run, three runs alternated with 2796062's
tree, criterion medians):** `worst` 0.766, 0.774 and 0.774 ms against 1.318, 1.316 and
1.337 ms; `worst_warm` 0.765, 0.775 and 0.776 ms against 1.316, 1.319 and 1.338 ms;
`mixed` 0.622, 0.628 and 0.630 ms against 1.044, 1.047 and 1.055 ms; `tool` 3.585, 3.578
and 3.590 ms against 4.282, 4.194 and 4.217 ms; `tool_warm` 3.585, 3.586 and 3.590 ms
against 4.284, 4.195 and 4.219 ms. The fly-through `B` line (`--level --seed 1 --headless
--bench 1 --frames 1`) reads **1.00, 0.99 and 0.99 ms** against 1.49, 1.49 and 1.54 ms for
2796062 in the same window, the same carve counts on both. 2796062 read 1.79 ms `worst`
and a 2.06 to 2.09 ms `B` line at the re-read above; the gap to its 1.32 and 1.49 to 1.54
ms here is machine state, not code. The planar kernel is unchanged; the op path builds each
brick's shape words straight from row spans solved once per op (Plan 0031). On this reading
the owner returned the line to **2.0 ms on the dev box** (2026-10-21): the `B` line meets it
with about 1 ms to spare. No baseline-GPU reading.

**Span arena (Plan 0052 Phase 5, c130daf; bar amended by the owner 2026-10-30: `tool` and
`tool_warm` within 2 % of the base, `tool_long` not above it).** `OpRows` keeps row spans in
one arena of slabs, one per brick row it reaches, instead of a table over the op's whole
bounds: a diagonal capsule of 999 voxels at radius 2 writes 13 828 span entries against the
338 724 rows of its bounds (the arena is reserved for the bounds, about 5.4 MB of address
space, and only the reached rows are written). **Readings** (dev reference, AMD Ryzen 9
5900HS, `cargo bench -p svet-world --bench edits -- "^tool"`, exclusive perf lock, criterion
medians; base binary built from `a392e47`'s `edit.rs` with the current bench file): quiet run,
tip then base, 1-minute load 1.47 to 1.97: tip `tool` 4.8885 ms, `tool_warm` 4.8714 ms,
`tool_long` 5.8762 ms; base 4.8221, 4.8096 and 5.8850 ms. `tool` +1.4 %, `tool_warm` +1.3 %
(their intervals do not overlap), `tool_long` -0.1 %: within the amended bar. The base's
bounds-wide table is the waste removed; a short capsule pays the arena's indexing for it.
`tool_long` is new in this plan (eight radius-2 capsules along the space diagonals, about 430
voxels long).

## Stamp cost

**Readings (dev reference, AMD Ryzen 9 5900HS, `cargo bench -p
svet-world --bench stamp`, exclusive perf lock, box under outside load of about 2 to 5,
commits 83ab811 and 39d3700):** `vault16` 22.6 to 22.8 µs; `prefab64_mixed` 2.02 to 2.07 ms;
`prefab64_uniform` 1.455 ms. Both under their proposals; the proposals stand as budgets.

**Prefabs as bricks (Plan 0083 Phase 3, ADR-0066; dev reference, Ryzen 9 5900HS, exclusive perf
lock, quiet box, 1-minute load 0.99 to 1.86, tip dbb59413 alternated with the dense-form base
26a76ef7, two rounds):** `prefab64_mixed` 3.855 to 3.859 ms against the base's 3.802 to
3.805 ms (+1.4 %); `vault16` 23.7 to 24.0 µs against 22.8 to 23.2 µs; `prefab64_uniform` 7.8 to
7.9 µs against 1.03 ms (a uniform prefab brick into a uniform world brick is one word);
`prefab256_castle_tile` (a 256³ castle-shaped tile, about 12 % of its voxels written, on a
4³-chunk world) 18.95 to 18.99 ms. On the same box today the base reads `prefab64_mixed` at
3.80 ms, against the 2.07 ms above. **Owner, 2026-11-17:** Plan 0083's `prefab64_mixed` bar is
within 10 % of the pre-change base on the same box under the same lock, base and tip
alternated, not of the 2.07 ms reading; the 3.80 ms base and the +1.4 % tip are that bar's
reading. The 5 ms proposal above stands as the budget.

**Stamps past residency (Plan 0083 Phase 5, ADR-0066).** A stamp writes the resident chunks its
box meets and keeps one pending placement for the chunks it writes into that are not resident;
the streamer writes the placement into each such chunk as it inserts it, generated or restored
from persistence, and drops it once every chunk is written. The call's cost is the resident
part; a placement costs its rotated prefab's bytes until it is dropped, and a box test per
pending placement on every streamed insert while any is pending. **Reading (Plan 0083 Phase 5,
`reading::castle_stamped_at_runtime`, release, tree 764f0d18, Ryzen 9 5900HS, CPU only,
exclusive perf lock, 1-minute load 2.15):** the castle's 21 stamps into the hall streamed
around the spawn take 120.1 ms at `r_full` 16 (17 077 resident chunks, 355 written now,
13 154 879 voxels changed, 0 placements pending) and 46.0 ms at `r_full` 6 (925 resident, 107
written now, 4 540 522 voxels changed, 21 pending); the guess was under 500 ms. The live
queue's time to settle the castle's light after a runtime placement is not read: two headless
runs of the cave (Plan 0083 Phase 8, RTX 3080 Laptop, 1500 frames, with and without the
castle written as a `.vox` and placed by `--vox-op` on the first tick) both hold the queue at
1 to 2 jobs with 2964 reach-bound chunks waiting to the end, so neither reaches an empty
queue to time (`docs/plans/logs/0083.md`, Phase 8).

**Live `.vox` import and runtime material append (Plan 0170, ADR-0125; `2013c007`, ROG Zephyrus G15
GA503QS, RTX 3080 Laptop 8 GB, debug build, 2026-12-20; [`docs/plans/logs/0170.md`](../plans/done/logs/0170.md)):**
`import\t<path>` parses the `.vox`, appends `+2` new palette/MATL rows into the pre-allocated
`4096`-row material slab and selects the 3D ghost in **`1.44 ms`**; stamping a `1.2 m` imported
model plus `GpuWorld::sync` and 4 frames completes in **`96.76 ms`** (debug build).

**Stamp write policy (`StampPolicy::IntoAir`, Plan 0084, ADR-0067; dev reference, AMD Ryzen 9
5900HS, `99323bbc`, `cargo bench -p svet-world --bench stamp -- prefab64_mixed`, exclusive perf
lock, 1-minute load `13.45 -> 12.15`, loaded: indicative, 2026-12-25;
[`docs/plans/logs/0084.md`](../plans/done/logs/0084.md)):** `prefab64_mixed_into_air` median
**`4.9335 ms`** (`[4.9110, 4.9599] ms`) against same-hold `prefab64_mixed` median **`5.7432 ms`**
(`[5.4618, 6.0610] ms`) — **`-14.1%`**, meeting Plan 0084's `<= +15%` target (`IntoAir` skips
non-air brick rows and masked overwrites).

**Posed entity bake and `IntoAir` world stamp (`svet_entity::bake_pose` + `StampPolicy::IntoAir`,
[Plan 0192](../plans/done/0192-posed-entity-baked-and-stamped-into-world.md),
[ADR-0069](../adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md);
dev reference, AMD Ryzen 9 5900HS, `be2e9ad3` / reading at `48998bba`, `cargo nextest run
--release -p flythrough --test cpu --run-ignored only -E
'test(replay::reading::spider_bake_and_stamp_release)'`, 25 runs after 3 warmup on `2x2x1`
floor+outcrop world, exclusive perf lock, 1-minute load `5.02 -> 20.23`, loaded: indicative,
2026-12-26; [`docs/plans/logs/0192.md`](../plans/done/logs/0192.md)):** 14-part posed `dead` spider
(`death` end tick `36`, `Coverage::Half`, `[53, 47, 34]`, `3,798` solid voxels; `2,927` written
into air, `871` rock cells skipped): `bake_pose` **`p50 = 1.988 ms`** (`p95 = 2.053 ms`),
`WorldWriter::stamp_with(..., StampPolicy::IntoAir, None)` **`p50 = 0.120 ms`** (`p95 = 0.127 ms`),
combined **`p50 = 2.110 ms`** (`p95 = 2.244 ms`), meeting the `< 5.0 ms` target (`9,096 B` RAM
`Prefab::bytes()`, `60,062 B` `LogFile` `Prefab::encoded_len()`).

## Replay throughput

**Reading (dev reference, AMD Ryzen 9 5900HS, Plan
0007 Phase 6, exclusive perf lock, 1-minute load 1.45):** `cargo bench -p svet-world --bench
replay`, decode plus replay of a 470 060-byte log file of 10 000 radius-1 m carves on a
solid 4³-chunk world: 279.07 ms (CI 278.48 to 279.70 ms), about 35 800 ops per second.

**Quiet-box reading at the Plan 0031 tip (8dad5ca, same machine and protocol as §4's Plan
0031 reading, three runs alternated with 2796062):** 61.29, 61.29 and 61.20 ms (about
163 000 ops per second) against 103.16, 102.64 and 103.19 ms.

## Tick overhead

**Reading (dev reference, AMD Ryzen 9 5900HS, Plan 0007 Phase 6, exclusive perf lock,
1-minute load 1.66):** `cargo bench -p svet-net --bench tick`: 3.4706 ms (CI 3.4663 to
3.4756 ms) through `EchoLogic` against 3.3859 ms (CI 3.3782 to 3.3990 ms) direct, an
overhead of 84.7 µs per 100 inputs.

**Reading with the server's coarse grid (dev reference, AMD Ryzen 9 5900HS, Linux, Plan
0018 Phase 5, a9014d0 plus the phase's bench arm, exclusive perf lock but not quiet: other
worktrees building and testing, 1-minute load 14.46 falling to 6.50):** the server now
updates its coarse grid after every applied op, which is edit work, so the overhead is read
against the direct carves each followed by the same grid update. Three rounds, arms
alternated, criterion medians: through `EchoLogic` 4.3895, 3.9923 and 3.8381 ms; direct
carves with grid updates 4.3400, 3.9843 and 4.0753 ms; direct carves alone 2.8636, 2.4967
and 2.8504 ms. Overhead per 100 inputs: 49.5 µs, 8.0 µs and -237.2 µs (the last round's
noise exceeds the difference). Under the 100 µs line in every round; the readings are noisy
and want a quiet-box re-read.

**Close-review re-read (Plan 0018, c1ea275, same machine, exclusive perf lock, still not
quiet: 1-minute load 20.82 at the start and 13.60 at the end):** one round, through
`EchoLogic` 3.7783 ms (CI 3.7630 to 3.7943 ms), direct carves with grid updates 3.7716 ms (CI
3.7528 to 3.7914 ms), direct carves alone 2.4188 ms. The overhead is 6.7 µs per 100 inputs,
inside the overlapping intervals and consistent with the line.

**Quiet-box reading (2796062, same machine, exclusive perf lock, 1-minute load 1.36 at the
start and 1.29 at the end):** through `EchoLogic` 2.0012 ms (CI 1.9990 to 2.0037 ms), direct
carves with grid updates 1.9072 ms (CI 1.9055 to 1.9089 ms), direct carves alone 1.7929 ms.
The overhead is **94.0 µs per 100 inputs**, under the 100 µs line with 6 µs to spare; the
loaded readings above understated it.

**Quiet-box reading at the Plan 0031 tip (8dad5ca, same machine and protocol as §4's Plan
0031 reading, three runs alternated with 2796062):** through `EchoLogic` 0.9284, 0.9280 and
0.9264 ms; direct carves with grid updates 0.8581, 0.8647 and 0.8573 ms; direct carves alone
0.7809, 0.7801 and 0.7843 ms. The overhead is **70.3, 63.3 and 69.1 µs per 100 inputs**
against 64.7, 63.5 and 70.4 µs for 2796062 in the same window (1.4913 / 1.4266 / 1.3377,
1.4821 / 1.4186 / 1.3326 and 1.4871 / 1.4167 / 1.3384 ms); the grid updates 77.2, 84.6 and
73.0 µs against 88.9, 86.0 and 78.3 µs.

## Component boundary

**Readings (dev reference, AMD Ryzen 9 5900HS, Linux, `wasmtime` 49.0.3, Plan 0011 Phase 4
at 07a3be1 (70b40ec plus the bench), exclusive perf lock, 1-minute load 1.87 before and 1.66
after two runs):** `cargo bench -p svet-script-wasm --bench boundary`, each tick on a fresh
`solid3_world()` through a host straight on the world: 100 carves through the echo
component 3.1181 and 3.1225 ms against native `EchoLogic` 2.9765 and 2.9858 ms, so 1.42 and
1.37 µs per host call, the tick's entry and the inputs' lowering included (an empty
component tick reads 1.12 and 1.25 µs). The per-call figure misses the 1 µs proposal. The
`Bench` tick through the `flythrough-logic` component 3.1984 and 3.2065 ms against native
`DigLogic` 3.1033 and 3.1025 ms: 1.031× and 1.034×, under the 2× proposal. Re-run after the
close review's fix pass (host imports under `catch_unwind`): 1.38 µs per call, empty tick
1.125 µs, `Bench` 1.033×.

**Restart after a failure (Plan 0016 Phase 2):** a failed call is followed on the next tick
by a fresh instance and `init`, at most `WasmConfig::max_restarts` times (default 8) per
session, then the logic stops. One restart of the `flythrough-logic` component
(`WasmLogic::try_init`: store, instantiation from the pre-linked component, `init`) read
a median of 26.9 and 29.3 µs over 50 restarts each (min 24.5, max 109.0 µs): a one-off
release-build timing loop, not a committed bench, AMD Ryzen 9 5900HS, Linux, not quiet
(load average 7.4 to 9.4), at 1d1b3aa plus Phase 2's working tree.

**Re-read with host-call charging (Plan 0019 Phase 2, AMD Ryzen 9 5900HS, Linux, `wasmtime`
49.0.3, exclusive perf lock, not quiet), paired with its parent:** parent c04bfd1 (1-minute
load 3.94 to 4.66): 100 carves through the echo component 2.4928 ms against native
`EchoLogic` 2.3589 ms, 1.339 µs per host call, empty component tick 1.092 µs, `Bench`
1.028×. With charging, 3445f30 (load 7.15 to 4.58): 2.4593 ms against 2.3306 ms, 1.287 µs
per host call, empty tick 0.974 µs, `Bench` 2.5510 against 2.4014 ms, 1.062×. The 2 µs
line holds; the charge's fuel read and write is inside the run-to-run noise.

**Re-read with the per-byte charge (Plan 0019 close review, AMD Ryzen 9 5900HS, Linux,
exclusive perf lock, not quiet, paired):** parent 40d2b91 (1-minute load 8.17 to 8.26):
2.5902 ms against native 2.5167 ms, 0.74 µs per host call, empty tick 1.269 µs, `Bench`
2.9585 against 2.5515 ms, 1.160×. With `per_byte`, adfca8b (load 8.26 to 6.79): 2.7319 ms
against 2.7332 ms, under 0.1 µs per host call (the native arm read slower than the
component), empty tick 1.463 µs, `Bench` 2.6337 against 2.5813 ms, 1.020×. The load moved
the native arm by 0.22 ms between runs, more than the whole host-call cost, so this pair
resolves no difference the per-byte charge makes; the 2 µs line and the 2× `Bench` line hold
in both.

**Quiet-box reading (2796062, same machine, exclusive perf lock, 1-minute load 1.29 at the
start and 1.41 at the end, one run, not paired with a parent):** 100 carves through the echo
component 1.8005 ms against native `EchoLogic` 1.6445 ms, **1.56 µs per host call**; empty
component tick 1.007 µs; `Bench` 1.8380 against 1.7269 ms, **1.064×**. Both lines hold.

### The budgets' terms, the fuel charges and the asserted cases (Plans 0011 and 0019)

The bullet as `nfr.md` section 4 carried it until 2026-12-01; the charging rates are
`WorkRates`' docs and the asserted cases are `crates/svet-script-wasm`'s tests.

**Component boundary (budgets since the Plan 0011 close):** a host call from a logic
component (the `apply` import of a radius-1 m carve: the op's wire bytes out, the tagged
answer back) costs at most 2 µs more than a native `Host::apply`; the fly-through's `Bench`
tick (100 carves) through the component costs under 2× native `DigLogic`. The per-call
proposal was 1 µs, and the readings below missed it at 1.37 to 1.42 µs; the 2 µs budget was
adopted at the close (an orchestrator call, overturnable by the owner). The empty component
tick (1.1 to 1.25 µs) is a reading, not a budget. Host-call work is charged to fuel at the
configured rates (Plan 0019): before any host work, `apply` and `unsupported` are charged
`WorkRates::per_byte` (default 1) for each byte of their list argument (the op bytes; 12 per
changed cell); after each import returns, the tick's fuel loses `per_call` (100), plus
`per_voxel` (10) for each voxel an `apply`'s op bounds hold and 64 per chunk it touched,
`per_step` (10) for each step of a `raycast`'s walk and for each cell the `unsupported`
query looked at, and `per_voxel` for each voxel a `count_in_box` counted. A refused or
undecodable call is charged its bytes and `per_call` only, and a charge past the fuel left
is the same `Fuel` failure as an instruction overrun. The server's support query reads a
`changed` list longer than one in-range edit can change (`(edit_axis_max / 8 + 1)^3`,
2 146 689 cells at the defaults) as no regions. **Asserted:** a `count_in_box` over
`1 024^3` resident voxels (`10 x 2^30` fuel) fails the tick on fuel at the default `10^10`;
100 rays of `max_t = 2^22` through an empty world are charged exactly `100 x (100 + 10 s)`;
an undecodable 4 096-byte `apply` costs `100 + 4 096`; `unsupported` over `K` cells costs
`100 + 12 K + 10 s`. A cheap query's per-call cost is not read yet.
Readings in `docs/nfr/04-edits.md`.

## An edit's light

The lines are in `../nfr.md` section 4 ("An edit's light"), set by Plan 0099 and pinned at its
Phase 6d with the bake thread on; the readings below the first two paragraphs are their base,
the last two the pins.

**Ring 1's landing (Plan 0098 Phases 16 and 17 and its fix pass, 2026-11-24; ADR-0082's
Outcome).** Frames from a dig's frame to the step that places its ring-1 job (the bricks the
dig's box dilated by one voxel touches), `dig_line::reading::dig_timeline` on a release
`gpu_outdoor` test binary at `b7df48b0`, exclusive perf lock, the owner's pose of window 98d
(the forest at `--sun 10,180`, looking down) on the RTX 3080 Laptop and the forest at 15:00 on
the RADV RENOIR at Portable; sequence A is three digs down one ray, B six digs eight frames
apart: **1 or 2 frames for every dig on both adapters** (RTX A 1, 2, 1 and B 1 six times; RENOIR
the same), on a drained queue and on one with over 100 chunks in view waiting (the RENOIR's rig
never drains, so its runs are waiting queues). Before Phase 16 the first dig landed in 3 frames
on the RTX and a second or third dig in 66 (the RENOIR 8 and 56). Lavapipe at `39354892`: 1 to
4 frames; the soak image test's bar is 8. Every ring chunk (ring 2 too) lands 6 to 11 frames
after the dig on the RTX and 7 to 23 on the RENOIR: the chunk's second job waits for ring 1's
4-frame fade. No sample of a withdrawn job was thrown away in any run.

**The bake step's main-thread time on a dig's frame (the same runs; a reading, ruled at Plan
0098's close).** The step's wall on the dig's own frame, ms per dig, each run started at a
1-minute load under 2, mains power. RTX 3080 Laptop, sequence A, four runs a tree alternated:
Phase 17's tree (`39354892`) 11.7 30.2 34.4; 12.3 29.2 32.7; 16.5 22.2 25.2; 10.3 15.4 26.1 (mean
23.8); the fix tree (`b7df48b0`) 11.6 40.2 37.1; 14.1 40.6 44.0; 9.5 14.5 19.6; 10.7 32.6 37.0
(mean 25.9). Sequence B, two runs a tree: mean 13.3 against 14.5. RADV RENOIR at Portable, one
run a tree: A 5.1 7.4 6.7 against 5.8 6.0 9.4, B 5.0 5.8 4.8 5.7 4.5 9.2 against 5.7 7.3 4.5 3.2
6.4 5.6. Plan 0098's bar for the fix tree was Phase 17's tree plus 0.5 ms; the RTX's means read
+2.1 (A) and +1.1 (B) with a spread between runs of one tree of up to 30 ms, so the difference is
not resolved. **Ruled a reading at the close (2026-11-24): the bar is retired.** The stage laps
put the large frames in the listing, the collect and the submit, which the fix pass did not
change; the stage it did change (`digs`) reads under 0.5 ms on both trees but once (0.64), and
the held estimate's stage (`boxes`) 2.2 to 2.4 ms on both. A dig's frame on the RTX is over the
16.6 ms frame by the step alone: a disclosed miss, Plan 0099's (the step off the main thread),
which reads this figure again in its Phase 1 with at least eight alternated runs a tree.

**The bake thread's dig (Plan 0099, ADR-0083; Phases 3f and 6d, 2026-11-26).** The bake thread
on, 16 table rows, depth 3; each run its own hold of the exclusive perf lock, waiting in it for a
1-minute load under 1.5; every row in `docs/plans/logs/0099.md` ("Phase 3f", "Phase 6d").

- *The edit's wait*, the fly-through headless `--dig-at` (six digs while chunks in view wait for
  their tier, six after), the forest at 15:00, release `flythrough` at `cde2e966`, two runs a
  side: the `frames: bake thread dig wait:` line's `less rest` p50 (per dig frame, its wait less
  the rest of the step in progress at its send) against lockstep's `frames: bake dig call:` p50.
  RTX 3080 Laptop, Floor 1080p: in view waits 14.513 and 21.763 ms against 24.290 and 23.601;
  after 5.825 and 6.326 against 7.696 and 12.717. RADV RENOIR, Portable 720p: in view waits
  10.550 and 12.555 against 10.931 and 9.345; after 4.479 and 4.157 against 5.633 and 5.281. The
  rest part's p50 on the RENOIR is 0 in every state (no step in progress at the send). The
  ruling after Plan 0099 Phase 3f (1) reads a pooled p50 over the runs; the line prints each
  run's, which bracket the pooled one, so the RENOIR's in-view state is not resolved between
  equal and missed. Loads at the lock 0.29 to 1.47; two runs ended loaded (RTX on 1 at 2.01,
  RENOIR on 1 at 3.77).
- *Ring 1*, the dig rig (`dig_line::reading::dig_timeline`, release `gpu_outdoor` at
  `0c88a0c3`), thread on, two runs a rig, in ms from the edit's frame against lockstep's ms plus
  two of its frames on the same dig: no dig over it; at the p50 under it by 69.1 ms (RTX waiting
  A), 82.9 (RTX waiting B) and 71.9 (RENOIR drained B). The held block told at D+0 in 30 of 30
  digs. RTX waiting B digs 5 and 6 land at 133 to 144 ms in three of four readings, against 78 to
  118 where the dig's jobs open in its step: every row held with rounds in flight, so ring 1
  waits a round trip for a row (the ruling after Phase 3f (2)). RENOIR drained B: D+2 in every
  dig (lockstep D+1), 134 to 146 ms.
- *A dig's frame and the light at the dig* (a reading), the `dig settled:` rows of the same
  fly-through runs, pooled medians of twelve digs a state: RTX in view waits the longest frame
  from the dig 42.0 ms on (24.2 to 59.0) against 45.8 off (40.2 to 70.8), rings 1 and 2 landed
  163 against 243 ms; after 18.1 (10.6 to 21.8) against 28.3 (19.1 to 47.9), 91.5 against 125.5
  ms. RENOIR in view waits 48.8 against 44.4 ms, 260 against 250.5; after 27.2 against 33.6,
  179 against 158.5. Phase 3f's runs at `1b744e32` (the figures told the owner at the window)
  read 43.9 against 45.0, 19.5 against 31.8, about 170 against 230 and 95 against 127 on the
  RTX; RENOIR 47.6 against 42.5, 27.7 against 34.4. The frames around a dig while in view waits:
  wall p50 8.3 to 8.5 ms on, 20.5 to 22.0 off (RTX).

**The held estimate at depth (Plan 0105, ADR-0082's `depth`; Phases 4c to 7d, 2026-11-26 and
27).** RTX 3080 Laptop (Vulkan, NVIDIA 615.78.08), the forest of seed 1 at 15:00, floor profile,
radius 5, `dig_depth::reading::dig_depth` and Phase 7c2's two asserting readings on optimised
`gpu_outdoor` test builds; every hold its own exclusive perf lock; every figure **loaded**
(1-minute load over 2), so indicative. Every row in `docs/plans/logs/0105.md`.

- *The D+0 step* (the bake step on the dig's frame, `stages.total_ms`, lockstep), Phase 5's
  after build (`live/bin/p5b`, the tree of `d7cf21c4` plus Phase 5), load1 2.96 to 3.72 at the run's
  start: `down` 2.33 to 2.86 ms over 1 to 7 m against 2.25 to 3.12 before the phase; `wide` 5 m
  (the whole dig, its held block placed at the edit) 4.29 ms on the re-read against 3.37 before
  (a first read of 25.01 ms at load1 7.74 at the lock did not repeat). Phase 7c2 at `1e56404b`,
  load1 33 to 68: `down` 6.75 / 20.21 / 12.14 / 15.80 / 30.25 ms at 1 / 2 / 3 / 5 / 7 m.
- *The held estimate's time* (`held_ns`, D-1 to D+60): 0.25 to 0.74 ms at every site and depth
  of Phase 5's after build and its re-read (the 7.76 ms of the loaded first `wide` read did not
  repeat), under the stop lines Phase 4c proposed (2 ms median, 5 ms any one dig); Phase 7c2, load1
  33 to 68: 0.51 to 0.94 ms.
- *The 1 m miss, accepted.* B2's under clause (the held 1 m shaft no darker than 4 levels under
  the settled frame at D+0) reads -4.53 (Phase 4c), -4.55 (Phase 5) and -4.563 / -4.558 (Phase
  7c2's two holds) at `down` lockstep, a miss by 0.53 to 0.56 level; the bake thread -4.55 to
  -4.56; `wide` 1 m -2.19 passes. The owner took it to his window (Phase 6, session 6): the dark
  start "is not visible at all", `depth` the default. Phase 7c2 asserts it as a ratchet,
  `DOWN_1M_UNDER` 5.0 levels, by name on the RTX alone.
- *The dig frame's wait, before and after the plan's fixes* (no new run; the bursts' bake-thread
  runs, four dig frames each, and the owner's session 9): the `frames: bake dig call:` p50 / p99
  and the `bake thread dig wait:` line's `step_rest` p50, per run. The *before* is the old
  binary's, session 6's (`live/bin/p6/flythrough`, `7b1725c2`); the *after* `live/bin/p7b3/flythrough`
  (`e1060437`, the source of this tip). Phase 7b3c's burst, both binaries alternated in one hold
  (load1 3.0 to 10.7, loaded): before 29.9 / 38.6, 39.7 / 55.3, 43.4 / 44.4, 28.6 / 38.5 ms
  (`step_rest` 3.6, 6.9, 5.8, 4.8); after 35.7 / 36.6, 38.6 / 50.4, 33.8 / 53.9, 34.8 / 59.3 ms
  (`step_rest` 5.1, 5.4, 14.6, 19.4). Phase 7b2's burst against 7b's binary (`526bee74`, before
  F4; load1 0.74 to 8.1): before 20.7 / 24.2, 24.3 / 34.3, 25.4 / 30.4, 25.3 / 41.0 ms (`step_rest`
  2.8, 3.8, 3.2, 4.3); 7b's 25.9 / 41.6, 30.3 / 50.9, 29.9 / 37.6, 39.1 / 48.0 ms (`step_rest` 5.0,
  15.0, 10.1, 5.6). Session 9 (windowed, the owner's flights, not the same digs; load1 0.18 and
  1.88 at the launches): before, in view waits 10 dig frames 9.5 / 21.5 ms (`step_rest` 3.0),
  after 67 frames 9.1 / 16.6 (3.3); after, in view waits 29 frames 15.6 / 47.4 (6.0), after 69
  frames 18.8 / 45.1 (7.4). On every source the present binary's dig frame waits longer, by about
  0 to 10 ms at the p50 on the bursts and about 6 to 10 ms in session 9; on holds of four dig
  frames, loaded, the difference is not resolved from the spread, and it is not bounded (a
  reading; the backlog entry on `depth`'s slight extra flash carries it).
- *The temporal pass* (`dig_line::reading::dig_timeline`, sequence B, waiting, three rounds
  back to back, load1 1.65 to 1.93, quiet): +0.007 ms mean over the dig frames from `6dfc0b1a`
  to `e1060437` (F4 and its mark), +0.002 to +0.004 ms before the first dig.
- *`surface` at `wide`, loaded* (Phase 7d, `1e56404b`, one hold at load1 44 to 49): the held
  estimate 0.94 to 1.15 ms at 1 to 5 m and 4.10 ms at 7 m, the D+0 step 5.8 to 11.5 ms, over
  the quiet reads above; `surface` is a setting, not the default, and the figures are not read
  again quiet (the backlog, "Plan 0105's leftovers").
- *Not read: the edit's wait against its line.* The line of `../nfr.md` section 4 (the wait
  at most lockstep's bake call on the same dig frames, Plan 0099 Phase 6d) was not read again
  on this tree; the dig frame's wait above is one binary against another, loaded. Owed on a
  quiet machine (the same backlog entry).

**Whole-dig ring-1 split and neighbour-parity `--dig-at` re-read (Plan 0165, `c86e9a1a`, 2026-12-20;
[`docs/plans/logs/0165.md`](../plans/done/logs/0165.md)).** ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS
CPU-capped `3301/4683 MHz`, RTX 3080 Laptop 8 GB driver `615.78.08`, Floor 1080p, forest `15:00`,
12 digs via `--dig-at`, exclusive perf lock, load `2.23 -> 3.57`, loaded: indicative): bake-thread
`on` `less rest` p50 **`12.874 ms`** (while in view waits) and **`13.606 ms`** (after) vs lockstep
`call` **`21.374 / 18.349 ms`** (**met**); rings 1+2 settle **`241 / 138 ms`** (`on`) vs
`226.5 / 179.5 ms` (`off`), steady wall `7.57 ms` (`on`), round trip p50/p99/max `1/1/1` frames,
`pool_full 0`, `unfaded 0`.

## Collapse cost

The proposals (Plan 0009, then Plan 0022 and ADR-0016) stand as the budgets; every reading below
is under its proposal. Moved here from `nfr.md` on 2026-12-01.

**Collapse cost (proposals, Plan 0009):** `find_unsupported` after a radius-10 carve at the
centre of a solid 4³-chunk world (every flood runs to the cap) under 1 ms; `drop_region` of
the 9-cell test slab under 100 µs; `remove_region` of that slab with rubble 1/4 under
200 µs; `drop_region` of a 4096-cell cube (2 097 152 voxels) under 20 ms (a guess at the
proposal). **Readings (dev reference, AMD Ryzen 9 5900HS, Linux, `cargo bench -p svet-world
--bench collapse`, criterion medians, exclusive perf lock; at b0d5565 with 1-minute load
4.57 falling to 2.18, and at 09556ed after the brick-array pool merge with load 11.75 falling
to 4.18):** `find_unsupported` 327 to 396 µs; slab drop by 32 72 µs and by 10 (not a
multiple of the brick edge) 49 to 50 µs; `remove_region` 119 to 127 µs; cube drop by 64
6.8 to 6.9 ms and by 60 8.1 to 8.6 ms; cube drop by 8 5.15 ms (no proposal). In the
fly-through, the query after a 0.5 m dig on the seed-1 level reads 492 to 619 µs over six
digs (release build, 25b483d; no proposal). Every reading is under its proposal; the
proposals stand as budgets.
**Yielding drop and rubble pile (proposals, Plan 0022, ADR-0016):** `drop_region_through` of
the 9-cell slab through a 32-voxel sliver under the slab's 100 µs; of the 4096-cell cube at
yield 64 under the cube's 20 ms; `pile_rubble` of 32 on the 9-cell slab under the removal's
200 µs (a pile is the removal's second half). **Readings (dev reference, AMD Ryzen 9 5900HS,
Linux, same bench, criterion medians, exclusive perf lock, at 7e42bbf, 1-minute load 2.2 to
6.8, three runs):** slab through the sliver 91.5 to 94.7 µs; yielding cube 7.4 to 10.6 ms;
pile 35.4 to 37.9 µs. In the same lock hold, paired with the pre-plan build (ec99160, load 4.5
to 9.1), the plan build reads within noise of or under it on every older arm:
`find_unsupported` 337 to 395 µs against 393; slab by 32 78 to 82 µs against 84 to 89; by 10
57 µs against 62 to 68; `remove_region` 154 to 160 µs against 153 to 161; cube by 64 7.4 to
8.7 ms against 10.2 to 11.0. Every reading is under its proposal; the proposals stand as
budgets.

## Log entry sizes

An entry's size is the wire format's (ADR-0014), asserted in `crates/svet-world/tests/cpu/log.rs`;
the figures as recorded at Plans 0007, 0018 and 0022, moved here from `nfr.md` on 2026-12-01.

**Logs (Plan 0007, Plan 0018):** an op log entry is 47 bytes for a sphere carve (65 for a box
fill, 75 for a capsule replace), 34 for a stamp (whatever the prefab's size: it names the
prefab by content id, ADR-0014), `21 + 12n` for a drop of `n` cells and `31 + 12n` for a
removal (49 173 bytes for a 4 096-cell drop), `23 + 12n` for a drop through sub-threshold
cells (kind 5, Plan 0022: 131 bytes for 9 cells, 49 175 for 4 096) and `27 + 12n` for a
rubble pile (kind 6: 135 bytes for 9 cells); a boundary entry 13, an input entry 14 bytes
plus its payload. A log file adds a header of 60 fixed bytes, a 4-byte prefab count, and
per prefab its stamps name an 8-byte id and its content (`12 + 2n` bytes for `n` voxels plus
8 per 64 voxels of mask: 8 716 for the 16³ vault), once per prefab however often it is
stamped. A falling region re-sends its cells every tick it drops (129 bytes a tick for a
9-cell slab, 131 as kind 5), and a fall that crushed anything adds one kind-6 pile entry at
its end. All asserted in `crates/svet-world/tests/cpu/log.rs`.

**Stamp policy and region (Plan 0084, ADR-0067):** wire kind `2` (`OP_STAMP`, whole prefab with
`StampPolicy::Overwrite` and `region: None`) remains `34 B`; wire kind `11` (`OP_STAMP_POLICY`)
is `35 B` without a `region` and `59 B` with a `region` (`WireError::NonCanonical` if
`Overwrite + None`), asserted in `crates/svet-world/tests/cpu/log.rs`.

## Parameter range

`WorldLimits` (Plan 0019) as recorded in `nfr.md` until 2026-12-01; the type's docs are the
source for the defaults.

**Parameter range (Plan 0019):** every edit, ray, box query and region op is checked
against the world's `WorldLimits` before any arithmetic and refused with
`EditError::OutOfRange` outside it, changing nothing. Defaults: coordinates and radii within
`±2^30` fixed units (±4 M voxels); a capsule's `b - a` within `2^30` per axis (the bound
that keeps its `i128` products exact); an edit's voxel bounds at most 1 024 per axis (at
most 4 913 chunk coordinates walked); a ray's reach `|dir[k]| x max_t / 256` at most `2^22`
fixed units per axis (at most 258 cell steps along an axis through empty chunks, 772 on a
diagonal); a box query at most 1 024 voxels per axis and `2^30` voxels; a drop or removal
at most 4 096 cells. A world built `with_limits` takes its own; a server and an owned client
hold the same limits or refuse different ops.

## The edit bench with the change feed (Plan 0132)

`cargo bench -p svet-world --bench edits` (criterion, the dev reference, the perf lock held;
base `26e2e2c9` loaded, tip `85493243` quiet), mean base / tip: `worst` (section 4's 100
carves of 1 m) 846.15 / 859.62 us (+1.6 %), `worst_warm` 846.06 / 862.68 us, `mixed` 694.28 /
710.21 us, `tool` 3.5768 / 3.6044 ms, `tool_long` 4.2569 / 4.2668 ms, `expand/*` within 2 %.
An index move and a ring append per changed chunk replace the dirty-set insert; under the
2.0 ms line, no rise over 10 %.

## Ragged boundary carving ([Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md), 2026-12-26)

`cargo bench -p svet-world --bench edits -- "^(worst|worst_ragged|mixed)$"` (dev reference,
AMD Ryzen 9 5900HS, exclusive perf lock, commit `71212e75` branchless `2x2x2`
row-bitmask `mask_sphere`, 1-minute load `10.13 -> 7.01`, CPU `89 -> 79 C`, `3152 -> 3974 MHz`,
loaded: indicative; [`docs/plans/logs/0194.md`](../plans/done/logs/0194.md)):

- **`worst` (smooth `ragged_seed == 0`, 100 `r = 1 m` sphere carves):** **`868.89 µs`**
  (`[866.14, 871.91] µs`), unchanged from `859.62 µs` at `85493243` (**met** `<= 2.0 ms`).
- **`worst_ragged` (`with_ragged(1..=100)`, 100 `r = 1 m` sphere carves with staggered `1..=2`-voxel teeth):**
  **`2.0003 ms`** (`[1.9941, 2.0068] ms`, down `-66.7%` from `5.9994 ms` scalar loop before
  row-bitmask + branchless LUT optimization; within `0.3 µs` / `0.015%` of `2.0 ms` under
  `load 7.01 / 79 C / 3.97 GHz` vs `4.68 GHz` peak).
- **`mixed` (smooth, 100 `r = 1 m` sphere carves on cubes):** **`712.24 µs`** (`[710.24, 714.29] µs`,
  unchanged from `710.21 µs` at `85493243`).
- **Wire size (`crates/svet-world/tests/cpu/log.rs`):** wire kind `12` (`OP_EDIT_RAGGED`) is
  **`51 B`** for a ragged sphere carve (`+4 B` `u32` seed; rejects `seed == 0` with
  `WireError::NonCanonical`), while `ragged_seed == 0` stays byte-identical at **`47 B`**.

## Off-grid body carving and body raycast ([Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md), [ADR-0137](../adrs/0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md), 2026-12-27)

`cargo bench -p svet-physics --bench step` on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped `3294–4237 MHz`, CPU `96 -> 86 C`, exclusive perf lock, 1-minute load `7.62 -> 4.30`
loaded: indicative, commit `4432261d6`; [`docs/plans/logs/0195.md`](../plans/done/logs/0195.md)):

- **`Op::CarveBody` wire size (`crates/svet-world/tests/cpu/log.rs`):** wire kind `13`
  (`OP_CARVE_BODY`) encodes a sphere body carve in **`42 B`** (**met** `<= 56 B`).
- **`carve_body_16_split` (single `35 deg`-rotated `16^3` wooden `Prop` split cleanly into 2
  waking `Prop` halves via inverse-pose scan, 1-voxel-apron dense BFS, single-pass `BodyShape`
  and `Prefab::id()`):** median **`146.87 µs`** (`[145.11, 150.59] µs`, **met** `< 150 µs`;
  down `-47.6 %` from `280.20 µs` before Phase 5 hot-path tuning).
- **`raycast_body_128_sleeping` (`BodyWorld::raycast` AABB broadphase + exact rational local
  DDA across `128` sleeping `Prop`s):** median **`2.3534 µs`** (`[2.3506, 2.3565] µs`, **met**
  `< 15 µs` with `84.3 %` headroom).

## Cantilever shear and voxel-hinge structural query ([Plan 0197](../plans/done/0197-structural-cantilever-shear-and-cascading-world-crush.md), [ADR-0139](../adrs/0139-edit-triggered-corbel-cone-cantilever-shear-and-momentum-conserving-world-crush.md), 2026-12-27)

`cargo bench -p svet-world --bench collapse` on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped `4245 -> 3518 MHz`, CPU `92 -> 85 C`, exclusive perf lock, 1-minute load `3.06 -> 2.44`
loaded: indicative, commit `1b1690a79`, Plan 0197 Phase 5; final `SupportSettings::DEFAULT.max_region = 8192`
at `8e7108572`; [`docs/plans/logs/0197.md`](../plans/done/logs/0197.md)):

- **`find_unsupported` (`r = 1 m` sphere carve, solid `4^3` chunks, `32` changed cells):** median
  **`381.61 µs`** (`[381.23, 382.04] µs`, **met** `< 1.0 ms`).
- **`find_overstressed` (same carve, edit-seeded `45 deg` corbel cone + partial-brick hinge scan):**
  median **`477.23 µs`** (`[476.09, 478.63] µs`, **met** `< 1.0 ms` with `52.3 %` headroom).
- **Combined `find_unsupported + find_overstressed`:** **`858.84 µs`** (`0.859 ms`, **met**
  `< 1.50 ms` with `42.7 %` headroom).

## Constitutive load-path DAG and breach-lip detachment ([Plan 0205](../plans/done/0205-constitutive-load-paths-and-dead-weight-masonry-crushing.md), [ADR-0144](../adrs/0144-constitutive-material-mechanics-directed-load-paths-and-dead-weight-crushing.md), 2026-12-28)

`cargo bench -p svet-world --bench collapse -- 'find_unsupported|find_overstressed|compute_load_graph'`
on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped `4043 -> 4042 MHz`, CPU `90 -> 93 C`,
exclusive perf lock, 1-minute load `7.93 -> 7.37` loaded: indicative, Plan 0205 Phase 5 over
`cdc2cb1e4`; [`docs/plans/logs/0205.md`](../plans/done/logs/0205.md)):

- **`find_unsupported` (`r = 1 m` sphere carve, solid `4^3` chunks, `32` changed cells):** median
  **`399.38 µs`** (`[395.19, 403.94] µs`, **met** `< 1.0 ms`).
- **`compute_load_graph` (same carve, edit-seeded bounded local DAG + opposing arch thrust +
  top-down conserved tributary weight routing):** median **`323.13 µs`** (`[321.91, 324.52] µs`).
- **`find_overstressed` (same carve, full constitutive load-graph + pier/arch/hinge + hanging
  breach-lip checks):** median **`569.46 µs`** (`[568.87, 570.19] µs`, **met** `< 1.0 ms`; even
  the non-overlapping sum `compute_load_graph + find_overstressed = 892.59 µs < 1.0 ms`).
- **Combined `find_unsupported + find_overstressed`:** **`968.84 µs`** (`0.969 ms`, **met**
  `< 1.50 ms` with `35.4 %` headroom).
- **`LOG_FORMAT = 7` material append payload (`crates/svet-world/tests/cpu/log.rs`):** `78 B`
  fixed tail per appended material row (`+2 B` vs V6 `76 B`, replacing unused float `hardness`
  with `hardness: u16`, `compressive_strength: u16`, `tensile_strength: u16`; backward decode
  verified for formats `1..=6`).
