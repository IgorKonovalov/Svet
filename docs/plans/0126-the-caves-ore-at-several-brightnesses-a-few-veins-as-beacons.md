# 0126: The cave's ore at several brightnesses, a few veins as beacons

> **Status:** draft
> **Created:** 2026-12-03, from the backlog's "The cave's ore at several brightnesses, a few veins
> as beacons" (owner, 2026-12-03).
> **Milestone:** none; a look slice of the fly-through's cave (`apps/` only). No engine budget
> line moves; the frame and lighting lines are read to show that.
> **Related ADRs:** none new (the decision is recorded here: see Decision).
> [ADR-0044](../adrs/0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md)
> (the light list, the beacon-light arm),
> [ADR-0045](../adrs/0045-the-per-face-table-stores-irradiance-at-unit-emission-and-the-read-applies-the-scale-now.md)
> (the emission scale per row), ADR-0046 (the baked store and its light reach), ADR-0025 (the
> near-emitter candidates by power), ADR-0065 (the material file),
> [ADR-0096](../adrs/0096-bloom-is-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)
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
tests. The first thing anyone sees: `flythrough --source level --ore-kinds three --pose beacon`
shows a dim vein, an ordinary one and a beacon in one view, and the banner reads `ore three`.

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

**Three ore rows and a kind per vein, in `apps/flythrough` only, behind a start flag
`--ore-kinds one|three` whose `one` is byte-identical to today.** In detail:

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

### Phase 1: the kinds in the generator, behind a flag (walking skeleton)
- **Owner skill:** dev
- **What:**
  - `OreKinds { ids: [MaterialId; 3], shares: [u16; 2] }` (dim, ore, beacon ids; the dim and
    beacon shares out of 65536) on `CaveSource`, built by `CaveSource::with_ore_kinds`.
    `CaveSource::new` and `unbounded` keep `OreKinds::ONE` (all three ids `ORE`), so every
    caller that does not opt in, the tests and the outdoor source's cave among them, is
    unchanged.
  - The rule of Decision 2 in `CaveSource::brick` (the cell's corners are already computed once
    per brick) and in `CaveSource::material`, which must agree voxel for voxel.
  - `--ore-kinds one|three` (start flag, default `one`), the two rows in `materials.txt` at
    provisional values (dim `0.56 0.315 0.1225`, 0.35 of the ore; beacon `8.0 4.5 1.75`, 5
    times), shares dim 40 % (26214) and beacon 5 % (3277); the cave's `color_preset` ids gain
    the two rows; `--emissive-ore off` and the pulse cover them. The banner reads `ore one` or
    `ore three`; `run.json` records the kinds and shares.
  - A save made under `three` writes `CaveSource::VERSION` 2 and replays with the kinds and the
    table rebuilt from it; a version-1 save replays as today.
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
  - `flythrough --source level --ore-kinds three` shows three brightnesses and the banner's
    `ore three`; `--ore-kinds one` shows today's cave.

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

### Phase 3: the owner's window: ratios, rarity, beacon lights
- **Owner skill:** human
- **What:** the owner flies the arms below on Linux and picks. The orchestrator writes and
  rehearses the runner from Phase 2's poses; every run shows its stdout and the banner shows
  `ore …` and `beacon lights N`. The material file reloads live, so the owner can also edit the
  rows' emission between runs (a reload re-bakes the chunks holding a changed row).
  - **Runs, per arm:** the level from `BEACON_FAR_POSE` gliding to `BEACON_POSE` with the lamp
    on, then off; the streamed cave (`--source cave`) from its spawn for a free minute.
  - **Arms:**
    - **A, the before:** `--ore-kinds one`.
    - **B:** `three`, dim 0.35, beacon 5 times, beacons 5 % of veins.
    - **C:** `three`, dim 0.25, beacon 8 times, beacons 2.5 % of veins.
    - **D:** C with `--beacon-lights 1`.
    - **E:** C with `--beacon-lights 2` (only if Phase 2's RENOIR reading kept the lighting
      line; else the runner drops it and says why).
- **Done when:** the owner's picks are recorded in an amendment: the kinds default (`one` or
  `three`), the dim and beacon ratios, the beacon share, `--beacon-lights` 0, 1 or 2, and any
  note grepped from the live log (`== owner note`).

### Phase 4: the picks as defaults, their goldens and bars
- **Owner skill:** dev
- **What:** the fly-through's defaults and `materials.txt` take the picks; `ORE_EMISSION` gains
  `ORE_DIM_EMISSION` and `ORE_BEACON_EMISSION` matching the file; `docs/flythrough.md` follows
  `--help`. The test fixtures keep `OreKinds::ONE` unless the test is about the kinds, so no
  existing golden moves.
- **Files touched:** `apps/flythrough/src/{scene.rs,cli/*.rs,setup.rs}`,
  `apps/flythrough/assets/materials.txt`, `apps/flythrough/tests/gpu_ore_golden.rs` (new),
  `apps/flythrough/tests/golden/ore_beacon.png` (new), `apps/flythrough/tests/support/*`,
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
  - **The goldens that stay.** Every existing golden and `gpu_one_frame`'s hash are
    bit-identical (the fixtures build with `OreKinds::ONE`).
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

A save's header: `CaveSource::VERSION` 1 is one kind, 2 is three kinds at the shares and row
order this plan writes; the replay rebuilds the source and the table from it.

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
  and bars are tuned to it (Plan 0119 Phase 4b). Owner question 4 asks.
- **The outdoor hills' cave and the ruins** keep one kind (`CaveSource::unbounded` without the
  kinds call).
- **No engine change:** no per-material light reach, no bake clamp change, no light-list size
  change.
- **No README re-shoot.** If the default cave changes, the close lists the stale shots in the
  backlog's "The README's images".

## Owner questions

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
| 1: the kinds in the generator, behind a flag | dev | not started | |
| 2: the beacon through the light, the bloom, the eye and the light list | dev | not started | |
| 3: the owner's window | human | not started | |
| 4: the picks as defaults, their goldens and bars | dev | not started | |

### Notes

### Close triggers

## Followups
