# 0126: The cave's ore at several brightnesses, a few veins as beacons

> **Status:** done, closed 2026-12-03 (v0.94.0): the three ore kinds ship as the cave's default at the
> window's picks, the climb holds its 15 % bar, and the gate is green after one review fix pass
> (approved 2026-12-03, the owner's answers to Q1 to Q4; see Amended 2026-12-03 (owner)).
> **Created:** 2026-12-03, from the backlog's "The cave's ore at several brightnesses, a few veins
> as beacons" (owner, 2026-12-03).
> **Milestone:** none; a look slice of the fly-through's cave (`apps/` only). No engine budget
> line moves; the frame and lighting lines are read to show that.
> **Related ADRs:** none new (the decision is recorded here: see Decision).
> [ADR-0044](../../adrs/0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md)
> (the light list, the beacon-light arm),
> [ADR-0045](../../adrs/0045-the-per-face-table-stores-irradiance-at-unit-emission-and-the-read-applies-the-scale-now.md)
> (the emission scale per row), ADR-0046 (the baked store and its light reach), ADR-0025 (the
> near-emitter candidates by power), ADR-0065 (the material file),
> [ADR-0096](../../adrs/0096-bloom-is-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)
> (bloom).
> **Runs after Plan 0125 merges.** This plan is drafted on pre-0125 code (main `12039a4f`,
> v0.92.0). Where it names an identifier, flag or path, it uses the post-0125 form: American
> identifiers and flags (`color_preset`, `svet_render::MaterialColor`, `--color-*`), the
> renderer's regrouped root (`svet_render::settings::Lighting`, `bake::`, `debug::`), the scale
> read from the mirror (`world.voxel_size()`, `LightSettings::headlamp_for(&world)`), the frame's
> own `frame.read_rgba8`, and the held device of 0125 Phase 11. A name 0125 left elsewhere is
> `dev`'s to follow, noted in the log.

## TL;DR

Every ore voxel in the cave glows at one radiance, so the cave reads as one even speckle. This
plan gives the ore three kinds (**dim**, **ore** as today, and a rare **beacon** at several times
the radiance), each a material row in the material file, and picks a vein's kind once per vein
from a seeded integer hash at the vein's peak in the ore noise, so a vein reads as one piece. A
reading comes first: how far a beacon lights through the baked store and its light radius, how
its bloom reads at distance, what it does to the eye's exposure, and what a beacon costs as an
extra slot in the light list (ADR-0044), which is an arm, not an assumption. The owner picks the
ratios, the rarity and the light-list arm at a window; the last phase writes the picks and their
tests. **`three` is the fly-through's cave default from Phase 1** (owner, Q1); `--ore-kinds one`
stays as the before and as a setting. The first thing anyone sees: `flythrough --source level
--pose beacon` shows a dim vein, an ordinary one and a beacon in one view, and the banner reads
`ore three`.

## Context & problem

- **Today.** One row, `cave::ORE` (id 2), placed by one threshold (`ORE_ABOVE = 28000`) on an
  integer value noise at cell 16 (`CaveSource::ore_noise`, `apps/flythrough/src/cave.rs`). Its
  emission is `1.6 0.9 0.35`, read from `apps/flythrough/assets/materials.txt` (ADR-0065; the
  constant `ORE_EMISSION` in `scene.rs` is the built-in table's copy and the tests' table).
  `--emissive-ore off` clears row 2's emission (`materials::Selection::compose`); the `M` pulse
  scales row 2 through `Frame::set_emission_scales`.
- **The owner (2026-12-03):** every piece glows the same; he wants variety, and some veins bright
  enough to read as a lighthouse across the cave.
- **What limits a lighthouse.** A voxel's emitted light reaches surfaces through the baked store
  only within the light radius: `DEFAULT_LIGHT_RADIUS = 4` chunks, so a face 25.6 m from the
  emitter's chunk always, and at most about 34 m along a diagonal (`reach_extent(4)` = 5.39
  chunks of 6.4 m). Brighter does not reach farther in the bake; it reaches the eye farther (the
  vein's own pixels and their bloom, Plan 0119). Past 25.6 m, only a list light (ADR-0044) or an
  engine change to the reach can light a wall. Whether that matters to the owner is the window's
  question; what it costs is Phase 2's reading.
- **The ids.** The cave's table is rock 1, ore 2, shell 3, rubble 4. The castle (`--castle`),
  the showcase and the outdoor hills each append from id 5 on (`castle::MATERIAL_BASE`,
  `showcase::CRYSTAL`, `outdoor::GRASS`), so new ore rows cannot sit at 5 and 6 without moving
  every later id. They go at the end of the cave scene's composed table.
- **Requirements served.** `project-context.md`, Rendering ("glowing crystal" among the P0
  lights) and the consumer's dark, light-led navigation. The engine needs nothing: emission is a
  row's field, and the kinds are the testbed's generator.

## Decision

**Three ore rows and a kind per vein, in `apps/flythrough` only, chosen by a start flag
`--ore-kinds one|three` whose default is `three` (owner, Q1) and whose `one` is byte-identical to
today.** The generator's constructors (`CaveSource::new`, `unbounded`) keep `OreKinds::ONE`: the
kinds' ids are positions in the composed table, which only the fly-through's setup knows, and the
outdoor hills, the test fixtures and the examples build through those constructors. In detail:

1. **Rows.** The material file gains `ore dim` and `ore beacon` (albedo as the ore's), appended
   after the cave scene's last row (after the castle's rows under `--castle`) only when the kinds
   are `three`, so `one` composes today's table exactly. `--emissive-ore off` clears all three;
   the pulse scales all three.
2. **A vein's kind.** For an ore voxel, the dominant corner of its ore-noise cell (the corner
   with the largest weighted term, its integer trilinear weight times its lattice value, in
   `ValueNoise::interpolate`'s own integer weights; ties to the lowest corner index) names the
   vein's peak: value noise takes its extremes at lattice points, so a vein is a blob around one
   high lattice value. The kind is `SplitMix64(seed ^ KIND_SALT ^ pack(peak lattice coord))`'s
   low 16 bits against integer shares out of 65536: beacon below `beacon`, dim below `beacon +
   dim`, else ore. Integer, seeded, order-free: a chunk generates the same bytes on any thread
   and platform. The kinds relabel ore voxels only; which voxels are ore does not change.
3. **The light-list arm is a setting** (`--beacon-lights 0|1|2`, default 0): the nearest beacon
   peaks (the lattice point whose voxel is beacon ore in the world) take list slots after the
   headlamp's and before the dropped test lights (`lights.rs`, the list's 16 slots), as point
   lights, with a floor so their reach ends. Phase 2 reads it; the owner
   picks; it stays a setting either way (cheap modes stay settings).

**Rejected:**

- **A smooth low-frequency kind field** (a second value noise at cell 64, thresholded): its level
  surfaces cut veins where they pass, and it costs a noise sample per ore voxel. Kept only as
  the fallback Phase 1 reads if the peak rule splits too many veins.
- **A kind per coarse cell** (a hash of the voxel's 64-cell): splits every vein that crosses a
  64-voxel plane. The same fallback reading covers it.
- **A per-material light reach in the engine** (a beacon baked out to a larger radius): it
  changes ADR-0046's reach rule and the bake's cost grows with the reach cubed, for one testbed
  look. If the window wants walls lit past 25.6 m and the list-light arm fails its budget, it
  goes to the backlog as an engine question, not into this plan.
- **Per-voxel emission** (a brightness stored with the voxel): the world stores a material id
  per voxel and the row is the mechanism (ADR-0045's scale is per row); three rows cost nothing.

No ADR: the only open trade-off, a beacon as emission only or also as a list light, is decided
by the window between two settings that both stay, and both use accepted mechanisms.

## Architecture diagram

```mermaid
flowchart LR
    subgraph app[apps/flythrough]
        F[materials.txt: ore dim, ore, ore beacon] --> S[Selection: cave rows + kinds rows]
        K[--ore-kinds] --> C[CaveSource + OreKinds]
        N[ore noise, cell 16] --> C
        H[peak hash, seed] --> C
        C --> B[beacon peaks near the camera]
        B -->|--beacon-lights N| L[list lights after the headlamp]
    end
    subgraph world[svet-world]
        W[World chunks]
    end
    subgraph render[svet-render]
        BK[baked store, light radius 4]
        LL[light list, MAX_LIGHTS 16]
        BL[bloom]
    end
    C --> W
    S --> BK
    W --> BK
    L --> LL
    BK --> BL
```

## Implementation phases

Phases 1 and 2 are **exploration** (a look-driven plan, lane rules 2b): they name readings, not
image tests; the CPU tests of data, determinism and the default's bytes stay with their phase.
Phase 4 writes the goldens and image bars against the owner's picks. GPU tests run per phase by
binary (`node scripts/test-changed.mjs --profile gpu --binaries <names>`).

### Phase 1: the kinds in the generator, `three` the cave's default (walking skeleton)
- **Owner skill:** dev
- **What:**
  - `OreKinds { ids: [MaterialId; 3], shares: [u16; 2] }` (dim, ore, beacon ids; the dim and
    beacon shares out of 65536) on `CaveSource`, built by `CaveSource::with_ore_kinds`.
    `CaveSource::new` and `unbounded` keep `OreKinds::ONE` (all three ids `ORE`), so every
    caller that does not opt in, the test fixtures, the examples, the benches and the outdoor
    source's cave among them, is unchanged. The fly-through's setup opts in: `level_world`,
    `streamed_world` (the castle and `--vox` scenes ride on it) and the replay path build their
    `CaveSource` with `with_ore_kinds`, the ids read from the composed table (`OreKinds::THREE`
    is a constructor over the table, not a constant).
  - The rule of Decision 2 in `CaveSource::brick` (the cell's corners are already computed once
    per brick) and in `CaveSource::material`, which must agree voxel for voxel.
  - `--ore-kinds one|three` (start flag, **default `three`**, owner Q1), the two rows in `materials.txt` at
    provisional values (dim `0.56 0.315 0.1225`, 0.35 of the ore; beacon `8.0 4.5 1.75`, 5
    times), shares dim 40 % (26214) and beacon 5 % (3277); the cave's `color_preset` ids gain
    the two rows; `--emissive-ore off` and the pulse cover them. The rows go after the scene's
    composed rows (after the castle's under `--castle`) and before the rows a start appends at
    runtime (a `--vox` palette, the rigs' rows), so `tests/materials.rs`'s "walker is last"
    holds. The banner reads `ore one` or `ore three`; `run.json` records the kinds and shares.
  - **The save's version.** The single `CaveSource::VERSION` becomes the source's own
    `version()`: 1 for `OreKinds::ONE`, 2 for three kinds at this plan's shares and row order.
    `--save` writes the version of the session's kinds, so a default session now writes 2. The
    replay (`replay::replay_file` and setup's `--replay` path) accepts 1 and 2: a version-1 save
    rebuilds the source with `ONE` and the table without the two rows, whatever `--ore-kinds`
    says; a version-2 save rebuilds both with the kinds; any other version is refused as today.
    Version 2 names the shares and emissions that main ships at the close: the lane merges once,
    so no main build ever writes a version 2 at Phase 1's provisional values, and Phase 4
    re-pins version 2's vector to the picks rather than taking a version 3.
  - An example `examples/ore_kinds.rs` prints the readings below.
- **Files touched:** `apps/flythrough/src/{cave.rs,scene.rs,materials.rs,setup.rs,replay.rs,run/edit.rs,run/frame.rs,cli/flags.rs,cli/light.rs,toggles.rs}`, `apps/flythrough/src/hud/`,
  `apps/flythrough/assets/materials.txt`, `apps/flythrough/examples/ore_kinds.rs` (new),
  `docs/flythrough.md`, `docs/plans/logs/0126.md` (new).
- **Done when:**
  - **`one` is today.** A CPU test generates seed 7 over `[0, 2)^3` chunks with `OreKinds::ONE`
    and with no kinds call, and the chunk bytes are equal; `corner_early_out_matches_per_voxel_evaluation`
    passes with kinds `three` (brick and voxel paths agree). Under 2 s.
  - **The kinds only relabel.** Over the same extent with `three`, mapping the dim and beacon ids
    back to `ORE` gives the `one` world's bytes exactly. Under 2 s.
  - **Seeded and pinned.** The per-kind voxel counts of seed 7 over `[0, 2)^3` under `three` are
    pinned as a vector (read at the first run, recorded in the log), the same on the Linux and
    Windows CI arms; seed 8 gives other counts.
  - **Readings (the example, release, logged):** on seed 7 `[0, 6)^3` (the goldens' scene) and on
    the default level: veins (26-connected ore components) per kind; the share of ore voxels in a
    vein holding two kinds, under the peak rule and under the two rejected fallbacks; the mean
    and 90th-percentile distance from an air voxel to the nearest beacon voxel at beacon shares
    2.5 % and 5 %. **Bar:** at most 5 % of ore voxels in a mixed vein under the peak rule (a
    guess at what reads as one piece; if missed, the log shows the fallbacks' figures and the
    lane stops for the architect).
  - **The pins that move here** (the default runs through them), each updated in this phase
    with the reason in the log: the cave's `color_preset` row list in `tests/toggles.rs`
    (`[ROCK, ORE, SHELL]` gains the two kinds' ids when the default composes them); the
    running-table length under `--castle` in `tests/materials.rs` (two rows more); the CLI's
    default-parse tests under `src/cli/tests/` (`ore_kinds` defaults to three);
    `a_save_of_another_cave_version_is_refused` (its "another version" becomes 3, the
    refusal naming 1 and 2 as known). **The pins that stay**, because their worlds build
    through `CaveSource::new` or `unbounded` with `ONE`: `OP_LOG_HASH`, `SESSION_HASH`,
    `CASTLE_VOX_HASH`, `CASTLE_VOXEL_HASH`, `SHOWCASE_HASH`, `OUTDOOR_HASH`, `FOREST_HASH`, every
    GPU golden, and `svet-render`'s `one_frame` hash (no cave). A pin that moves without being
    on this list stops the lane for the architect.
  - **A version-2 save replays.** A CPU test saves a short dig session on the level under the
    default (`three`), replays it, and the voxel hash matches the live one; the same session
    under `--ore-kinds one` writes version 1 and replays to the hash it had before this plan.
    The three-kind session hash is pinned (read at the first run, recorded in the log). Under
    2 s.
  - `flythrough --source level` shows three brightnesses and the banner's `ore three`;
    `--ore-kinds one` shows today's cave.

> **Amended 2026-12-03 (owner): the uphill climb replaces the peak rule, the bar is 15 %.**
> Phase 1's readings (`logs/0126.md`) put the peak rule at 56.64 % / 61.50 % of ore in mixed
> veins against the 5 % bar; the cell's highest corner read 44-47 %, the smooth field 12-24 %,
> and a climb from that corner to the lattice's local maximum of the ore noise 8.29 % / 12.88 %.
> The owner picked the climb. Decision 2's kind is now the hash of the **local maximum the
> climb reaches** (steepest ascent over the 26 lattice neighbours from the cell's highest
> corner, ties broken by the packed lattice coordinate so the climb is deterministic), with a
> per-brick cache of the climbed corners so a brick reads past its cell's 8 corners once.
> Integer or fixed-point lattice values only, as the generator's other paths. The **bar is at
> most 15 %** of ore voxels in a mixed vein on both scenes (the residual splits are veins that
> span two local maxima; the owner judges them at Phase 3's window). The beacon-light arm's
> "beacon peak" (Phase 2, Decision 3) is the climbed local maximum. Everything else in this
> phase stands; its re-pins (`the_kind_counts_are_seeded_and_pinned`,
> `THREE_KIND_SESSION_HASH`) and the readings are taken again under the climb, and the
> example's peak-rule and fallback rows stay as the before.

### Phase 2: the beacon through the light, the bloom, the eye and the light list (readings)
- **Owner skill:** dev
- **What:**
  - **A pose.** `BEACON_POSE` (with the level, `--pose beacon`): out from the beacon vein
    nearest the level's spawn along its normal at about 10 m, as `VEIN_POSE` was found, plus
    `BEACON_FAR_POSE` on the same line at about 40 m, past the light radius.
  - **The beacon-light arm.** `--beacon-lights 0|1|2` as in Decision 3: beacon peaks within 64 m
    of the camera, scanned on the lattice (cell 16) when the camera crosses a chunk and kept
    while the peak's voxel is still beacon ore, nearest first, into list slots after the
    headlamp's; the light's intensity set so its term at 1 m equals the vein's baked term at 1 m
    (a reading, then a constant), with `Lighting::light_floor` ending it. The banner reads
    `beacon lights N`.
- **Files touched:** `apps/flythrough/src/{scene.rs,cave.rs,setup.rs,lights.rs,run/frame.rs,cli/flags.rs,toggles.rs}`,
  `apps/flythrough/src/hud/`, `apps/flythrough/src/beacons.rs` (new), `apps/flythrough/examples/ore_kinds.rs`,
  `docs/flythrough.md`, `docs/plans/logs/0126.md`.
- **Done when** (readings in the log, each run quiet-gated, with machine and commit):
  1. **The baked reach.** Along the line from the beacon at `BEACON_POSE` to `BEACON_FAR_POSE`,
     the baked irradiance on the floor faces every 2 m (a `debug` store reading), at beacon 5
     and 8 times, beside the same line under `one`: where the beacon's added light falls under
     10 % of the lamp-off floor, and that it ends at the light radius. The bake's clamped and
     unclamped means at the beacon's own chunk (whether the bake's clamp caps the beacon).
  2. **The bloom.** At both poses, lamp off and on, the halo's radius in output pixels (the
     distance at which the bloom's addition falls under 2/255, as `gpu_bloom_golden`'s
     `distance_to` reads it) at 5 and 8 times.
  3. **The eye.** The approach from `BEACON_FAR_POSE` to `BEACON_POSE` and a turn of 180 degrees
     at `BEACON_POSE`, lamp on and off: the eye's highest and lowest exposure. **Bar:** at most
     2.0 EV of swing, Plan 0119's line for the vein.
  4. **Still.** At `BEACON_POSE` after the bake settles, the stillness rig's flicker metric
     (`gpu_settle`'s) reads zero over 120 frames at 8 times; the near-beacon wall's grain (the
     per-pixel standard deviation over those frames) beside the ordinary vein's at `VEIN_POSE`.
  5. **The light samples.** The chunks over `DEFAULT_LIGHT_CHUNK_CAP` (8192) in the `[0, 6)^3`
     scene under `one` and `three` (the thinning keeps every k-th by index, so a beacon in a
     thinned chunk keeps its share); the near-emitter candidates (ADR-0025, by power) at a
     faceless hit near a dim vein when a beacon chunk is in range.
  6. **The cost.** `--profiler-dump` on the cave's tester bench path (`--path cave --path-mode
     bench`) at the Floor profile, `one`, `three`, `three --beacon-lights 1` and `2`, on the RTX
     3080 Laptop and RADV RENOIR: the `light` pass scope, `light queue: step` and the frame's wall
     p50, `profile-top.mjs --against` each arm against `one`. Expected: `three` within the
     run-to-run spread (the same emitters, the same samples); a beacon slot about 0.1 ms on the
     RTX and 0.7 to 0.8 ms on RENOIR (ADR-0044's figures, a guess in this scene until read).
  7. **The double count.** With `--beacon-lights 1`, the irradiance line of reading 1 again: the
     list light adds on top of the baked light inside the reach; the log states the ratio at
     2, 10 and 25 m.
  - The `gpu_bloom_golden` vein test's ore mask (`r[2] == ORE`) covers all three kinds.

> **Amended 2026-12-03 (owner): two flags so the window can tell the arms apart.** Phase 2's
> readings (`logs/0126.md`) calibrated a beacon light to the vein's baked term at 1 m
> (`INTENSITY = 18`), which reaches 1.3 m at the default light floor, so arms D and E would look
> like C. Before the window: `--beacon-light-intensity F` (default 18, the calibrated value;
> the window compares 18 against about 600, which reaches about 7.7 m) and `--beacon-share
> P` (percent of veins drawing the beacon kind, default 5; arm C runs 2.5, i.e. shares
> `[26214, 1638]`), each named in the mode banner. A CPU test per flag (parse, banner, and for
> the share the pinned kind counts under 2.5). **Owed from Phase 2:** reading 6 retaken quiet on
> both adapters, all arms (`live/bench.sh`), and the lavapipe gpu run Phase 2 stopped. **Owed
> to Phase 4 if the window keeps beacon lights above 0:** the beacon scan's 16-29 ms spikes on
> a chunk crossing (Phase 2, reading 6) leave the frame: the scan runs off the frame thread or
> spreads over frames, with a bar of under 1 ms per frame at p99 on the RTX.

### Phase 3: the owner's window: ratios, rarity, beacon lights
- **Owner skill:** human
- **What:** the owner flies the arms below on Linux and picks. The orchestrator writes and
  rehearses the runner from Phase 2's poses; every run shows its stdout and the banner shows
  `ore …` and `beacon lights N`. The material file reloads live, so the owner can also edit the
  rows' emission between runs (a reload re-bakes the chunks holding a changed row).
  - **Runs, per arm:** the level from `BEACON_FAR_POSE` gliding to `BEACON_POSE` with the lamp
    on, then off; the streamed cave (`--source cave`) from its spawn for a free minute.
  - **Arms:**
    - **A, the before:** `--ore-kinds one` (today's cave; no longer the default since Phase 1).
    - **B, the default as Phase 1 left it:** `three`, dim 0.35, beacon 5 times, beacons 5 % of
      veins.
    - **C:** `three`, dim 0.25, beacon 8 times, beacons 2.5 % of veins.
    - **D:** C with `--beacon-lights 1`.
    - **E:** C with `--beacon-lights 2` (only if Phase 2's RENOIR reading kept the lighting
      line; else the runner drops it and says why).
- **Done when:** the owner's picks are recorded in an amendment: the dim and beacon ratios, the
  beacon share, `--beacon-lights` 0, 1 or 2, and any note grepped from the live log (`== owner
  note`). The kinds default is not a pick (`three`, Q1); if the owner reverses it at the window,
  the amendment says so and Phase 4's moving goldens below stay at `ONE`.

> **Amended 2026-12-03 (owner): the window's picks** (`live/session-ore.log`, 21:15-21:25, runs
> 1-13; notes grepped from `== owner note`). "Beacons were nice ... the right direction"; A and B
> "both rather good"; "beacons can be even more bright"; the share "5 % is maybe better"; the
> arms read alike from 30 m ("difficult to judge, image is too similar"). Confirmed after the
> window: **beacon lights 0** (glow and bloom are the lighthouse; the beacon scan's spike fix is
> not owed, and `--beacon-lights` stays as a setting, off); **beacon share 5 %** (the shipped
> `[26214, 3277]`); **dim 0.25 times** ore's emission (`0.4 0.225 0.0875`); **beacon 12 times**
> (`19.2 10.8 4.2`, brighter than arm C's 8). The kinds default stays `three`. Phase 4 writes
> these into `materials.txt` and re-reads Phase 2's reading 3 (the eye's swing, bar 2.0 EV) at
> 12 times before the goldens; a swing over the bar stops for the architect.

### Phase 4: the picks as defaults, their goldens and bars
- **Owner skill:** dev
- **What:** the fly-through's defaults and `materials.txt` take the picks; `ORE_EMISSION` gains
  `ORE_DIM_EMISSION` and `ORE_BEACON_EMISSION` matching the file; `docs/flythrough.md` follows
  `--help`. The test fixtures keep `OreKinds::ONE` unless the test is about the cave's ore,
  which shows the default cave: those move to the picked kinds here, once, at the picked values
  (not at Phase 1's provisional ones, so each is blessed once). The goldens that move:
  `dark_cave.png` and `dark_cave_half.png` (`gpu_golden`, the carved seed-7 scene lit by its ore
  alone; the half is held near the full) and `bloom_vein.png` (`gpu_bloom_golden`, the level's
  vein at `VEIN_POSE`; `stillness::VeinLevel` gains a kinds argument so only this test's level
  takes `three` and the settle and stillness rigs keep `ONE`). Each is re-blessed on lavapipe
  (`SVET_BLESS`, the goldens' usual path) and looked at before the commit: the dev opens the old
  and new PNG side by side, writes in the log what moved (which pixels took the dim or beacon
  kind) and the bars' readings beside the old ones; the assertions in those tests about the ore
  (light samples, bright pixels, the ore mask) are re-read against the kinds, not loosened. The
  other cave goldens (`primary`, `headlamp`, `lod`, `cutaway_level`, `fsr2`, `translucent`,
  `chapel`, `castle_gate`, the look and split goldens) stay at `ONE`: their subject is the carve,
  the lamp, the walk or the structure, not the ore's brightness.
- **Files touched:** `apps/flythrough/src/{scene.rs,cli/*.rs,setup.rs}`,
  `apps/flythrough/assets/materials.txt`, `apps/flythrough/tests/gpu_ore_golden.rs` (new),
  `apps/flythrough/tests/golden/ore_beacon.png` (new), `apps/flythrough/tests/support/*`,
  `apps/flythrough/tests/{gpu_golden.rs,gpu_bloom_golden.rs}`,
  `apps/flythrough/tests/golden/{dark_cave.png,dark_cave_half.png,bloom_vein.png}`,
  `docs/flythrough.md`.
- **Done when:**
  - **The golden.** `gpu_ore_golden`: `ore_beacon.png`, the level at `BEACON_POSE` under the
    picks, lamp off, at 320 x 180, blessed on lavapipe, held to the goldens' usual floor; under
    10 s on lavapipe or born `#[ignore = "soak"]`.
  - **The ratio on screen.** In the same still, from the hit records: the beacon's own pixels'
    mean luma over the ordinary ore's, and the ordinary's over the dim's, each above 1 (a
    property: tone mapping and bloom compress the radiance ratio, so the bar is the order, and
    the log reads the figures).
  - **The eye's bar.** The Phase 2 approach as a test: at most 2.0 EV of swing (soak if over
    10 s on lavapipe).
  - **The goldens that move** (above): `dark_cave`, `dark_cave_half` and `bloom_vein` re-blessed
    under the picks, looked at, with their bars passing against the kinds.
  - **The goldens that stay.** Every other golden and `svet-render`'s `one_frame` hash are
    bit-identical (their fixtures build with `OreKinds::ONE`); the Phase 1 list of staying
    hashes still holds, plus version 2's session hash re-pinned to the picks.
  - If `--beacon-lights` was picked above 0: a CPU test that the scan returns the same peaks in
    the same order for the same camera chunk, and that a dug peak leaves the list.

## Data shapes

```rust
// illustrative
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OreKinds {
    /// Dim, ore, beacon; all `cave::ORE` in `OreKinds::ONE`.
    pub ids: [MaterialId; 3],
    /// The dim and beacon shares of veins, out of 65536; the ore takes the rest.
    pub shares: [u16; 2],
}
```

A save's header: the source's `version()`, 1 for one kind, 2 for three kinds at the shares and
row order this plan closes with; the replay rebuilds the source and the table from it, whatever
the session's `--ore-kinds` says. A default session writes 2 from Phase 1 on.

## Budgets

- **Frame, Floor line (`docs/nfr.md` section 2):** `three` alone is expected to move nothing (the
  ore voxel set, the emitters and the light samples are unchanged; only rows and radiance
  differ). Phase 2 reading 6 confirms it on both adapters against `one`.
- **Lighting (4.0 ms) with beacon lights:** about 0.1 ms per slot on the RTX 3080 Laptop and
  0.7 to 0.8 ms on RADV RENOIR (ADR-0044's figures, not yet read in the cave). A slot whose cost
  breaks the line on RENOIR is not offered as a default (arm E's condition).
- **The live bake's slice and step:** unchanged by expectation (no extra jobs); read in reading 6.
- **Memory:** two table rows; the beacon scan's list (a few hundred lattice points at most) is
  noise.

## Risks & open questions

- **Grain near a beacon.** A baked record's noise scales with the radiance it gathers, so walls
  near a beacon may show grain while baking (the owner's first rule: no flicker). Reading 4
  measures it; if it shows, the beacon's ratio comes down before any mechanism is written.
- **The bake's clamp.** If the bake clamps a beacon's samples, the beacon is brighter on its own
  pixels than on its walls. Reading 1 names it; raising a clamp is an engine question, routed to
  the architect.
- **The eye.** A beacon in view is a highlight the meter pulls against (at most 1.5 EV in the
  cave). Reading 3's bar holds the swing; a miss lowers the ratio or the share before the window.
- **The double count.** A beacon light adds to the baked light within the reach (reading 7). The
  window judges whether it reads as too bright near the vein; no inner window is built here.
- **Vein splits.** The peak rule can split a vein that spans two high lattice points; Phase 1's
  bar reads it.
- **Determinism.** The kinds are app-side, integer and seeded; the CPU vector runs on both CI
  arms. The beacon scan reads the world, never a clock.

## What this plan does NOT do

- **The showcase's amber ore stays as it is.** `showcase ore` (`AMBER_EMISSION`, three times the
  ore) is placed by the showcase's builder, not the cave's noise, and the hall's bloom goldens
  and bars are tuned to it (Plan 0119 Phase 4b). Owner, Q4 (a): it stays.
- **The outdoor hills' cave and the ruins** keep one kind (`CaveSource::unbounded` without the
  kinds call).
- **No engine change:** no per-material light reach, no bake clamp change, no light-list size
  change.
- **The README's images are re-shot at this plan's close, not parked.** The default cave changes
  in Phase 1 (owner, Q1), so every `docs/images/shots.json` entry on the cave source goes stale:
  `lamp-cave` and `dig` (`--source cave`), `chapel` (`--source cave --vox`) and `castle`
  (`--castle-shot`, on the streamed cave). `hall`, `walkers` and `hud` (the showcase, Q4) and
  `canopy` and `skylight` (the outdoor hills, one kind) stay, and the close's
  `shoot-images.mjs --check` shows it. The close review runs the re-shoot of the four entries
  (`node scripts/shoot-images.mjs`, the release binaries, the entries' recorded flags unchanged),
  re-reads each entry's tolerance as its note's procedure says, and the owner looks at the four
  before the close commit. This is a recorded exception to the close ceremony's "don't re-shoot
  in the close" (owner, 2026-12-03); nothing goes to the backlog's "The README's images" for it.

## Owner questions (answered 2026-12-03)

The owner's answers: Q1 **(b)**, Q2 (a), Q3 (a), Q4 (a). See Amended 2026-12-03 (owner).


1. **The kinds' default.** (a) **Recommended:** settle by the window; if the owner picks `three`,
   it is the fly-through's default. (b) `three` by default from Phase 1.
2. **The rule for a vein's kind.** (a) **Recommended:** the peak corner's hash, with the 5 % mixed
   vein bar. (b) A smooth kind field at cell 64, which also gives regions of mostly dim or mostly
   bright ore but cuts veins.
3. **Beacon lights.** (a) **Recommended:** built as a setting and read; the window decides the
   default (0 if emission plus bloom reads as a lighthouse). (b) Emission only; no list lights
   built.
4. **The showcase's amber.** (a) **Recommended:** stays; its hall is tuned to it. (b) The
   showcase's veins take the three kinds too, re-blessing its hall goldens.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0126.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the kinds in the generator, `three` the cave's default | dev | done under the climb (amended 2026-12-03): mixed-vein ore 8.29 % / 12.87 % against 15 %; deviations in the [readings](../logs/0126.md) | wip d26a90af; d7e77abe |
| 2: the beacon through the light, the bloom, the eye and the light list | dev | arm and poses done (exploration); readings 1 to 5 and 7 taken loaded on the RTX, reading 6 loaded, retaken quiet after the window at the picks (the readings log); far pose at 30 m, not 40; the amendment's `--beacon-light-intensity` and `--beacon-share` flags added; deviations in the [readings](../logs/0126.md) | 8cae3641; f29e5451 |
| 3: the owner's window | human | done: the window 21:15-21:25 (`live/session-ore.log`, runs 1-13); the picks in the amendment "the window's picks" (beacon lights 0, share 5 %, dim 0.25x, beacon 12x) | f78e2a5e |
| 4: the picks as defaults, their goldens and bars | dev | done: the picks in `materials.txt` and `scene.rs`; reading 3 at 12x 1.50 EV (RTX), the eye test 1.64 EV (lavapipe); `ore_beacon.png` new, `dark_cave`, `dark_cave_half`, `bloom_vein` re-blessed; deviations in the [readings](../logs/0126.md) | 2dd60192 |

### Notes

- Deviation: `crates/svet-assets/tests/materials.rs`'s `a_table_file_round_trips` row list
  gains `ore dim` and `ore beacon` (close commit). A pin Phase 1 moved that was not on its list
  of moving pins; no phase gate ran it, because `test-changed.mjs` maps
  `apps/flythrough/assets/` to flythrough and its dependents only (routed to Plan 0130 by the
  orchestrator, 2026-12-03). Taken as option (a) on the orchestrator's call.
- Reading 6 on RADV RENOIR: `three` reads 1.2 to 1.9 ms over `one` in wall p50 in two quiet
  pairs, with light samples p50 +9 to 10 % and the mirror sync's light placement +170 to
  300 us; the plan expected the same samples (readings log, Phase 2's quiet retake).
- `beacons::INTENSITY` stays 18, calibrated to the vein's baked term at 5 times, not at the
  picked 12; `--beacon-lights` is 0 by default.
- Phase 4's other deviations: the readings log's Phase 4 section.
- Review fix pass (2026-12-03, the fix commit after `cf06bffd`): major 1, `gpu_beacon.rs`'s
  `line_metres` renamed `line_meters` (`check-spelling.mjs` exit 0, `--self-test` 0); minor 2,
  `beacons::INTENSITY`'s comment names the 5-times calibration; minor 3, a version-3 save's
  refusal names `--beacon-share`, version 4 keeps the generic text (`tests/replay.rs`); nit,
  the pulse's rows cached on `Run` at its build (`run::pulse_ids`), not looked up per frame.
  Gates: `test-changed.mjs --profile quick` 541 run, 541 passed, 38 skipped; `--clippy` 0;
  fmt 0; `check-comment-hygiene.mjs` 0.

### Close triggers

- Close review (2026-12-03, a fresh architect session) on `cf06bffd` (main merged in) and the
  fix pass `04ac6c4f`: gate tier with `SVET_REQUIRE_SOFTWARE_ADAPTER=1` under the perf lock,
  1830 run, 1830 passed (3 slow, none this plan's), 301 skipped, 1083.0 s (load 5 to 10, the
  lock shared with Plan 0128's lane); `gpu_beacon` built after the fix pass and run under the
  lock on lavapipe: 0 run, 5 skipped (every test a `reading`); clippy, fmt, deny, doctests and
  every `scripts/check-*.mjs` exit 0 after the fix (check-spelling failed before it). The
  README's images, `--check` before the re-shoot: `lamp-cave` 0.092 against 0.005, `chapel`
  0.110 and `dig` 0.764 (both unjudged), `castle` 0.0028 against 0.003, `hall` and `canopy`
  within theirs. Re-shot in the close (the plan's recorded exception, the entries' flags
  unchanged, release binaries of `04ac6c4f`): `lamp-cave`, `chapel`, `dig`; `--check` after
  it 0.000000, 0.000000 and 0.003817 (dig's worst frame 0.0175); the tolerances were not
  re-read (one pair each, not the notes' render sets). `castle` stays.

- Tip `cargo build` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0;
  `cargo fmt --all --check` exit 0; `cargo deny check` exit 0.
- `cargo nextest run --workspace --profile quick --no-fail-fast` on `2dd60192`: 1463 run,
  1461 passed, 1 failed (`svet-assets::materials a_table_file_round_trips`, fixed in the close
  commit: `cargo nextest run -p svet-assets --profile quick` 45 run, 45 passed), 1 timed out
  (`flythrough::planted a_giant_is_one_piece` at 30.0 s under the workspace run; 7.6 s alone in
  Phase 2), 51 skipped, 57.4 s.
- `node scripts/test-changed.mjs --profile gpu --since main` (flythrough, svet-tester;
  lavapipe; exclusive perf lock): 202 run, 202 passed, 210 skipped, 667.4 s; its sole test
  `every_settings_row_changes_the_image_or_is_listed_inert` 1 passed, 16.7 s.
- `cargo test --doc --workspace` exit 0 (15 doctest binaries, 0 failed).
- check-file-size, check-comment-hygiene, check-test-clocks, check-test-tiers,
  check-doc-links, check-determinism, check-index-rows, check-plan-size,
  check-guide-examples, check-images: exit 0.
- Budget readings (the readings log): reading 6 quiet, RTX 3080 Laptop and RADV RENOIR,
  1920x1080, Floor profile, the cave bench path, tree `f78e2a5e` plus the picks: RTX wall p50
  `one` 18.500, `three` 18.566 ms, `gpu:light` 0.096 both; RENOIR wall p50 `one` 49.103 and
  48.975, `three` 51.012 and 50.219 ms, `gpu:light` 0.278 / 0.278 / 0.275 / 0.280. Reading 3
  at 12 times (RTX): swing 0.00 EV lamp off, 1.50 lamp on; the lavapipe test 1.23 and 1.64 EV.

## Followups

- **RENOIR's `three` cost** (reading 6's quiet retake): wall p50 +1.2 to 1.9 ms and cpu p50 +1 to
  2 ms over `one`, light samples written +9 to 10 %, no dump scope moved; the plan's premise of
  the same samples does not hold there. No line breaks (RENOIR at Floor has no gate). The
  backlog's "Plan 0126's leftovers".
- **The on-screen order's margins** (`ore_beacon_golden_orders_the_kinds`, soak): beacon/ore
  1.157, ore/dim 1.057, and the order failed at a bake radius of 1. The backlog's "Plan 0126's
  leftovers".

## Amended 2026-12-03 (owner)

The owner answered the four questions and approved the plan on 2026-12-03. It runs after Plan
0125 merges (0125 alone first), beside the world-write ADR, before Plan 0124 (the plans
README's sequence "From 2026-12-03", step 4).

| Q | Answer | Where it lands |
|---|---|---|
| Q1 | **(b)** `three` is the cave's default from Phase 1, over the recommended "the window decides". `--ore-kinds one` stays as the window's before (arm A) and as a setting (cheap modes stay settings). | Decision, Phase 1 (default, the constructors keep `ONE`, the save's version, the pins that move), Phase 3 (arms, done-when), Phase 4 (three goldens move), the close (four README images re-shot) |
| Q2 | (a) A vein's kind from its peak point's hash, with the 5 % mixed-vein bar. | Decision 2, Phase 1 readings (unchanged) |
| Q3 | (a) Beacon lights built as `--beacon-lights 0\|1\|2`, measured in Phase 2; the window decides any default. | Decision 3, Phase 2, Phase 3 arms D and E (unchanged) |
| Q4 | (a) The showcase's amber stays as it is. | What this plan does NOT do |

What Q1 moves, honestly:

- **Phase 1.** The default lives in the fly-through's setup, not in `CaveSource::new` or
  `unbounded`, which keep `ONE` (the kinds' ids are table positions only setup knows; the outdoor
  hills, fixtures, examples and benches build through them). So in Phase 1 no GPU golden and none
  of the world hashes (`OP_LOG_HASH`, `SESSION_HASH`, the castle, showcase, outdoor and forest
  hashes) move; what moves is what reads the default: the cave's `color_preset` rows, the
  `--castle` running-table length, the CLI's default parse and the refused-version test. A
  default `--save` writes version 2, and the replay reads 1 and 2.
- **Phase 4.** The cave goldens about the ore (`dark_cave`, `dark_cave_half`, `bloom_vein`) move
  to the picked kinds once, at the picked values, re-blessed on lavapipe and looked at; the rest
  stay at `ONE`.
- **The close.** The README's `lamp-cave`, `dig`, `chapel` and `castle` are re-shot in the close
  and shown to the owner, not parked in the backlog.
