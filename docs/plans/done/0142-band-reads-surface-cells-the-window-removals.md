# 0142: Band reads surface cells, the window, removals

> **Status:** done (2026-12-15): porous far crowns at every level and `band voxel` shipped; the surface cells, the envelope and FSR 2's light mask are gone; the far pool's +25 % rule is an open owner question
> **Created:** 2026-12-13
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), on the look track; the shading of every scene
> **Related ADRs:** ADR-0114 (accepted in part at this plan's close, Outcome); ADR-0044 (a dated note: FSR 2's mask lost its light term); ADR-0042, 0079, 0082, 0086, 0091, 0095, 0112, 0113
> **Runs:** after [Plan 0137](0137-prefiltered-surface-cells-porous-far-copies-what-leaves.md) closes, which
> follows Plan 0136's merge. On the look track, ahead of Plan 0034.
> **Source:** Plan 0137's Phases 3, 5, 6, 7 and 8, moved by the two-day rule (owner, 2026-12-13). Plan
> 0137's answers 1 to 3 stand here.
> **Readings** go in `docs/plans/logs/0142.md`; Plan 0137's are in [`logs/0137.md`](../logs/0137.md).

## TL;DR

Plan 0137 built the surface cells (per brick, the mean normal of each 20 cm cell with its length kept),
their bake, and porous far copies for crowns, all off in a default run. This plan makes the image use
them. Phase 1: where a voxel is under two pixels the hit takes its normal from the cells, so a jittered
sample lands on the surface's mean in place of another voxel's gradient each frame; that is the band's
shimmer and the crowns' sparkle. Phase 2 switches off what the stores may have made redundant (the
temporal mean of a stored key, FSR 2's light mask, the long jitter sequence) and reads each against
the reference. Phases 3 and 4: the runner, then the owner's window, where he judges the cells against
the per-voxel path and the two porous arms against the envelope. Phase 5: what he did not pick
leaves, the gradient leaves the hit and light passes, and the bars are read once at the tip. The
first thing seen is Phase 1's error table against the reference, cells beside voxels.

## Context & problem

- **The band** (Plan 0137's Context): from about 30 m to the far seam a voxel is two pixels to half a
  pixel wide, each jittered sample meets another voxel, and its normal is recomputed there
  (`walk.wgsl` `gradient27_normal`, called from `hit.wgsl`, `sky_light.wgsl` and `temporal.wgsl`). The
  backlog's entries: trees that wobble, crowns that sparkle, shimmering streaks on distant sunlit walls.
- **What Plan 0137 read** ([its log](../logs/0137.md)). The error against the reference sits in near-window
  pixels whose voxel is under two pixels, 13.1 % of the normals row on the forest's vista and 0.46 %
  on the bare slope (item 7b). At `canopy` the image before FSR 2 cycles with its 8 jitter phases, the
  error in leaves of 2 to 8 px a voxel (item 7d). At the seam the far field already gives the normal.
- **What is in the tree** (Plan 0137's Phases 2 and 4): `gpu_world::SurfaceCells` and
  `surface_bake.wgsl`, read by nothing; `MipRule::Porous` and `--far-canopy porous|porous-far` behind
  `far-read`; the reference rig (`run/reference.rs`).
- **Budgets:** `docs/nfr.md` section 2 (primary rays, lighting, denoise, the frame per profile),
  section 3 (world in VRAM, world in RAM), section 7 (the soak line).
- **Requirements:** a stable image first (owner, 2026-11-03); nature first (2026-12-06).

## Decision

ADR-0114, unchanged: a pixel is a detector over its footprint and shades from what the store holds at
that footprint. Its rejected alternatives (the column store read inward, a wider gradient at the hit,
more history, a coverage blend, cards in the band) are the ADR's.

**Past the two-day rule, on the owner's answer 1.** From Plan 0137's pace, about a lane day a render
phase while four lanes share the lock: Phase 1 a day, Phase 2 a day, Phase 3 a quarter, the window,
Phase 5 most of a day. That is about three lane days, a guess. Phase 2 is Plan 0137's old Phase 5, as
first approved: its candidates are read before the window so that one that moves a table is a key
there.

## Architecture diagram

```mermaid
flowchart LR
    subgraph render[svet-render]
        SC[(surface cells, Plan 0137)] -->|voxel under 2 px: 8 cells, trilinear| H[hit pass: one normal in the record]
        V[face normal] -->|voxel over 2 px, or no tile| H
        CS[(column store, ADR-0112)] -->|far hit| H
        H --> L[light and temporal passes: read the record's normal]
    end
    subgraph app[flythrough, feature far-read]
        K[keys: band cells or voxel, far arm] --> H
        C[Phase 2 hooks: one a candidate] --> L
        L --> R[reference rig: error by footprint class]
    end
```

## Implementation phases

Phases 1 to 3 are exploration (lane rules 2b and 14): no image bar, every arm goes to the window
(but a Phase 2 candidate inside the spread, Plan 0137's answer 1, 5 (a)), readings are logged without
a stop. Exact tests of data stay with Phase 1. Image bars and goldens are Phase 5's, against the
picks. Every arm is behind `far-read`, which the window's build enables. `dev`
merges main at each phase start and re-reads the paths; the tree wins.

### Phase 1: The band reads the cells
- **Owner skill:** dev
- **What:** `surface.wgsl`'s read: the eight cells around a hit, trilinear, the length kept. In
  `hit.wgsl` the shading normal mixes from the face normal to the cell normal by `far_normal_weight`;
  the light passes take the normal from the hit record. A hook holds the per-voxel path as the before
  arm; the HUD shows `band cells` or `band voxel`.
- **The store on:** in the `far-read` build the fly-through reserves four layers (1 048 576 tiles,
  134 MB) where its source has a far field and six (1 572 864, 201 MB) where it has none; no flag.
  `GpuWorldConfig::default()` stays 0. The chunk-at-a-time seam stays (Plan 0137's log, "The split
  and Phase 2's questions").
- **Files touched:** `crates/svet-render/src/shaders/surface.wgsl` (new), `hit.wgsl`, `walk.wgsl`,
  `sky_light.wgsl`, `temporal.wgsl` (net lines down: it sits under the file cap), `frame/compose.rs`,
  `frame/settings/hooks.rs`, `tests/gpu_surface.rs`; `apps/flythrough/src/hud/modes.rs`, `run/keys.rs`,
  `run/far.rs` (the reserve), `run/reference.rs`, `cli/settings.rs` (two `--light-hooks` values).
- **Done when:**
  1. **Lavapipe, `gpu_surface`, 6 to 9 s alone:** on the stair at a distance where a voxel is under one
     pixel, the hit buffer's normal at every stair pixel decodes to (-0.7071, 0, 0.7071) within 0.04 a
     component (the cells' code), and to the same code at each of 8 jitter phases.
  2. **Exact, lavapipe, `gpu_surface`, 6 to 9 s alone:** where a voxel is at or over `look.far_normal`'s
     upper end (8 pixels under the default [4, 8]), where `far_normal_weight` is 0, the hit buffer is
     bit-identical under both arms, over a compared set that is not empty. Between the two ends the
     arms mix toward different normals by design.
  3. **Lavapipe, `gpu_surface`, 6 to 9 s alone:** a brick with no tile, or whose tile is not yet
     written, reads the face normal.
  4. **Exact, CPU, under 1 s:** the HUD line names the arm and changes with its key (`toggles.rs`);
     the reserve is 1 048 576 tiles for a source with a far field and 1 572 864 for one without, and
     0 in a build without `far-read` (`run/far.rs`).
  5. The log holds, both arms in one batch on one binary (RTX, High, Plan 0137's poses: the ruins'
     run1 and R1, the vista, `canopy`, the slope): the error table by item 7b's footprint classes and
     the dots; the `hit`, `light` and `temporal` scopes as ratios to the before arm, interleaved; the
     drawn pixels a frame whose cells were unwritten on a 30 m/s flight over the forest; bricks left
     without a tile at the forest, hills, ruins and cave; the process peak (`VmHWM`) with the store on
     beside off. **The arms in a headless run** take no new flag: two values of the existing
     `--light-hooks`, parsed in the `far-read` build only. `bandvoxel` seeds `LightHooks::band_voxel`
     (the menu's `band` entry flips the same hook); `nostore` reserves no tiles (`run/far.rs`
     `surface_config`), so nothing bakes and the band reads per voxel: the off side of the peak.
     The flag cap is full and the render settings rows and `Lighting` fields are at their caps.

### Phase 2: What the stores let go, each read with it off
- **Owner skill:** dev
- **What:** One hook a candidate behind `far-read`, its mode on the HUD, then one batch on Plan
  0137's reference rig with `band cells` on and, on the forest, each far arm: (a) a store-lit key (far,
  and near where the column store answers) passes around the temporal mean (Plan 0033's rule D); (b)
  `fsr2.reactive_light` at 0; (c) `fsr2.jitter_phases` at 8 and 32.
- **Read in Plan 0137's Phase 1:** at the seam the key is the store's for 63 to 96 % of pixels and
  never a ray or a record, so (a) covers the seam's key. Item 7d read `canopy`'s drift as the jitter
  cycle, which the reference averages: the pose is in the batch.
- **Files touched:** `crates/svet-render/src/shaders/temporal.wgsl`, `sun_term.wgsl`,
  `key_horizon.wgsl`, `frame/settings/hooks.rs`; `apps/flythrough/src/run/reference.rs`,
  `hud/modes.rs`, `run/keys.rs`; the log.
- **Done when:** the log holds, for each candidate off beside the control, three control runs giving
  the spread: the error table at rest; the out-of-range share on run1's pan and run2r's walk; dots;
  the mean change at outline pixels over the second after the 60-degree turn of Plan 0104's clip `S`;
  the changed scope's ratio. `a_far_rest_is_still_under_the_jitter_small` and
  `fsr2_leaves_no_trail_behind_a_light_in_flight` are run under (a) and (b) and their results logged.
  One line a candidate: inside the spread on every table, or the table it moves.

### Phase 3: The runner rehearsed, one reading in the window's shape
- **Owner skill:** dev
- **What:** `live/session0142.sh`, one run a scene with the arms on keys, rehearsed with
  `scripts/rehearse-window.mjs`; the frame at High and Floor in the window's shape (windowed, HUD on,
  free pacing): the forest once on each far arm with `band cells`, the ruins once. A Phase 2
  candidate that moved a table is a key.
- **Files touched:** `live/session0142.sh`, `docs/plans/logs/0142.md`.
- **Done when:** the rehearsal sheet has no loud line and the log holds, on the RTX and for each far
  arm, the frame, the `hit` and `far raster` scopes and the far pool's reserved and live bytes: what
  the owner's pool pick costs. The sheet's line for `porous-far` says what the arm shows: level 1
  draws the envelope's domes, lit by level 2's porous cells.

### Phase 4: The owner's window
- **Owner skill:** human
- **What:** The forest and the ruins at Plan 0137's poses, at rest, on a turn and on a walk, at High
  and Floor. Two before arms, both judgment calls: `band voxel` (crisper distant detail against
  shimmer) and the envelope (domes against a porous crown whose thin trunk may break up), beside
  `porous-far` and `porous` with Phase 3's cost of each on the sheet. A Phase 2 candidate that moved
  a table is a key; one inside the spread is already off.
- **Files touched:** none.
- **Done when:** the owner has said whether the band's shimmer and the crowns' sparkle are gone and
  whether the far crowns read as trees at each level, and has picked the band's arm, the far arm,
  each Phase 2 candidate on a key and, with the far arm, the shipped far pool (Plan 0137's answer
  2, 8 (a)). His words go in the log; a fault he names is a brief by amendment.
- **The ruins** take no far arm: in the ruins the keys are the band's only.
- **`porous-far` is not the envelope at level 1.** Its level 1 crowns are the envelope's domes under
  the porous levels' light. The envelope's light on level 1 with porous copies past it would change
  ADR-0112's read: if he asks for it, a question by amendment, not a fault of this arm.

### Phase 5: The removals, the bars and the tip's readings
- **Owner skill:** dev
- **What:** "What this removes" against Phase 4's picks (porous everywhere, `band voxel`, key mean
  on, 8 jitter phases): the cells and the hooks (2d7b8819, adcac728), `--far-canopy`, the envelope
  and the 16 M `far-read` pool leave; the shipped pool is porous's peak plus 25 % (Budgets). Phase 2's and Phase 1's readings become
  tests where exact and a `mod reading` where noisy. One batch at the tip.
- **Files touched:** `crates/svet-render/src/shaders/`, `frame/settings.rs`, `settings.rs`,
  `gpu_world/mod.rs`; `apps/flythrough/` (`trees.rs`, `cli/`, `hud/`, `run/`, the tests that name a
  removed mode, `tests/far_field_source.rs`); `docs/flythrough.md`, `docs/consumer-guide.md`.
- **Done when:**
  1. n/a under `band voxel` (the gradient stays in the hit and light passes). Every removal the
     picks allow is gone and `node scripts/check-budgets.mjs` exits 0 with no cap raised.
  2. **Noisy, a ratio in one batch** (RTX, High, Phase 1's poses; Plan 0137's answer 2, 9 (a)): every
     class of the error against the reference (near under two pixels, the seam class `band`, near
     over two pixels, far) is at most 1.0 plus the spread of three base runs. Near under two pixels
     should read about 1.0: the 0.75 bar was the cells', n/a under `band voxel`. **Answer 2:** where
     the far copies show (the vista, the slope's far) tip over main is porous's price, accepted on
     the owner's eye and written into `nfr.md` at the close (vista: near 2-8 px 1.063, near < 2 px
     1.151, band 2.321, far 1.238; slope far 1.038); the poses without them (canopy, r1, run1)
     hold the bar and read 1.00.
  3. **Noisy, a ratio:** far dots a frame at R1's pose at most 1.25 times the reference image's own
     count (Plan 0137's answer 1, question 4); Plan 0136's count is logged beside it.
  4. **Noisy, a ratio** (`--profiler-dump`, interleaved twice, RTX and RADV RENOIR, Floor): `hit`,
     `temporal` and the frame each at most 1.0 plus the spread. `far raster` under `porous` against
     the base binary's envelope, in Phase 3's window shape: at most the ratio the owner saw plus the
     spread, 2.24 at High (5.29 against 2.36 ms) and 2.15 at Floor (3.84 against 1.79), RTX.
     **Answer 4:** the bar is the paired tip-against-main reading, 2.27 at High (5.47 against
     2.41 ms) and 2.28 at Floor (4.50 against 1.98), RTX, the window's shape: met.
  5. Every moved default golden is re-blessed once on lavapipe and named in the log. No new golden:
     `band_crowns.png` named the cells' crowns.
  6. **The tip's batch** (quiet, exclusive lock; forest, hills, ruins, cave; Floor and High; both
     adapters): the frame and the `hit`, `light`, `temporal`, `far raster` and FSR 2 scopes beside
     `nfr.md` section 2's lines; the mirror's live bytes and the far pool's reserved and live
     quads beside section 3's; the process peak.
  7. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.
  8. **Noisy, a ratio inside one run** (Plan 0033's bar 6, from Plan 0136's answer 3; RTX, High, the
     ruins at 0136's run1, at rest and on its pan, three runs): the far's out-of-range share is at most
     1.25 times the same run's near's. Beside it, at rest on the rig, the far's and the near's error
     against the reference by term view (albedo, normal, key, sky). A miss is one stop for the
     architect with that table: it names the term the far's part sits in. **Answer 3:** the ratio
     (3.46 at rest, 1.93 on the pan, the tip equal to main) is a logged reading; the bar is each
     class's out-of-range share at most main's, met. The terms (sky, then albedo) are the
     backlog's "The far's shimmer under the jitter".
  9. **Exact, CPU, quick tier** (taken on the recommendation, orchestrator, 2026-12-14):
     `far_field_source.rs`'s two downsample claims (`classic_far_copies_match_the_downsample`,
     `far_copies_match_the_downsample`) read the copies' own frame: the coarse path's plant cells
     equal each placed plant's `FarCopy` built under the porous rule. A porous hole is hashed in the
     prefab's frame for a copy and in the world's for a downsample, so the two disagree by design;
     the porous rule's share is the `svet-world` mip vectors' claim.
  10. **The owner's glance** (asked 2026-12-14; Phase 4 showed only the classic form): the grown
     woods with `--woods sizes` and `--woods biomes` under porous at the shipped pool, one short
     run each; his words go in the log, and a fault he names is a brief by amendment.

## Data shapes

Plan 0137's, as built (its log, "What was built"): an `rgba16uint` array texture, four cells a texel,
a 4 x 4 texel tile a surface brick, 2 B a cell; the tile's number plus one in word 10 of the brick's
slot header. The hit pass reads it with `textureLoad` as a sampled texture: Plan 0137's item 4 found
ten sampled textures free there and no storage binding.

```wgsl
// illustrative: one cell, a u16
// bits 0..6, 6..12: the mean normal's octahedral code, two signed values in -31..=31 over 31
// bits 12..16: round(15 * the mean's length), at least 1 with a surface voxel; 0 is no tap
```

A cell with length 0 is no tap: the trilinear weights renormalise over the taps that exist, and a hit
with none reads the face normal.

## Budgets

- **VRAM** (`nfr.md` section 3, 3 GB): the cells leave under `band voxel`, so their reserve does
  not ship. The far pool's reserve rises from 228 to 456 MB, more if sizes or biomes read higher
  (below). Against the 3 GB line, arithmetic: plus 228 MB on a world of 0.30 to 0.47 GB live, met. Against the far field's own
  0.5 GB bar (Plan 0033) the pool's reserve alone is 0.91 of it and porous's peak holds 363 MB of
  live quads, so the far field's live peak with its other bytes may pass 0.5 GB: the tip reads it,
  and a pass goes to the owner at the close as a raise of that bar. **Answer 5:** the far field's
  budget is 0.65 GB reserved, live bytes at most that (the tip: 617 MB reserved, 488.5 MB live
  at the forest); the close writes it into `nfr.md` and Plan 0033's line.
- **RAM** (section 3, 4 GB, met at a peak of 0.97 to 2.57 GB): the store's CPU state reads 0.10 kB a
  live tile, 68 to 149 MB at the four big scenes. A reading with no line of its own; Phase 1 and the
  tip read the process peak with the store on beside off.
- **Primary rays** (3.0 ms, missed outdoors on the RTX at 3.22 to 3.34 ms): eight texel loads replace
  the gradient's 26 lookups or six mask words. With the far normal off the `hit` scope read 0.78 and
  0.85 of its default (Plan 0137 item 6, loaded: indicative). Phase 1 reads the cells as a ratio.
- **Denoise and upscale** (2.0 and 3.0 ms): Phase 2's candidates only remove work; read as ratios.
- **The far raster and the far quad pool:** the shipped pool is porous's peak high-water over the
  census set plus 25 % (owner, Phase 4). The set: the forest's spawn and vista (classic), the grown
  form with `--woods first`, `sizes` and `biomes`, the hills, the ruins. From the census without
  sizes and biomes the peak is 45.39 M quads at the forest's spawn (RTX, High, `83d9f029`; the log's
  "The pool's readings"); times 1.25 is 56.74 M, so 19.0 M a level, 57.0 M, 456 MB at 8 B a quad (was
  9.5 M, 28.5 M, 228 MB). If sizes or biomes read higher, the lane's log raises the figure by the
  same rule, with no amendment. `far raster` under porous read 2.24 and 2.15 times the envelope's
  (Phase 3). `nfr.md` takes both at the close.
- **Lavapipe:** each named GPU test under the 10 s line of section 7, which is the gate tier's quiet
  run; a phase reads its tests alone under the shared lock. One over the line takes the soak mark.
- **The close** writes the tip's batch into `docs/nfr.md` sections 2 and 3 and their readings files.

## Risks & open questions

- **Where the cells act.** Bar 2 is won or lost on crowns: the normals row under two pixels is 13.1 %
  on the vista and 0.46 % on the bare slope.
- **The far against the near may be out of reach** (bar 8). The cells act on the near and the porous
  copies raise the far's error at the vista, so the ratio can rise as in Plan 0136. If the far's part
  sits in a term no store here holds, the miss is an owner question with the term's table.
- **A 12-bit normal.** The code's step is about 0.03 a component; a band on a smooth slope would show
  in Phase 1's error table and in the window.
- **A pop where cells land late, and tile churn.** A fresh brick shades by its face normal until its
  cells are written, and a step of the eye moves a ring of chunks across the seam. Phase 1 counts the
  unwritten pixels in flight; the pre-roll drains the bake as Plan 0033's does.
- **A store at its reserve.** The forest's high water is 93 % of four layers and the cave's 96 % of
  six, at High. A brick without a tile reads the face normal; Phase 1 logs the count.
- **Softer distant rock.** The owner may prefer the voxel arm on walls and the cells on crowns. Then
  the handover is a judgment on `look.far_normal`'s two numbers, not a second mechanism.
- **Porous holes as dots, a thin trunk broken into dashes, a mixed arm's light:** judged in Phase 4;
  the envelope stays if the owner picks it.
- **The seam of two stores** (cells near, columns far): `term_handoff` already mixes across it; Phase
  1's error table has the seam class as its own row.
- **Shared shaders.** Plan 0131's Phase 2 edits `temporal.wgsl`; Plans 0139, 0140 and 0141 work in the
  far field and the key. Each phase starts from a merge of main.
- **Past two days.** The owner accepted it (answer 1). Phase 2 adds about a lane day ahead of the
  window and edits `temporal.wgsl` after Phase 1 has, in the same lane.
- **Candidates read ahead of the picks.** Phase 2 reads on `band cells`. If the owner keeps `band
  voxel`, a candidate that left inside the spread is read once more on that arm in Phase 5's batch
  before its removal stands.
- **Determinism:** nothing in `svet-world` changes. **Threading:** no new thread.

## What this plan does NOT do

- **The blocky patches on the near ground,** the old Phase 5's item (d): Plan 0137's item 7c read
  them as each voxel face's own shading under a low sun, not a store read; the backlog's lighting
  root-fix has them (Plan 0137's answer 1, 6 (a)).
- **A change to ADR-0112's column store or its read**, the a-trous filter or the lighting grid.
- **A store that grows by a layer, or cells past the full-detail window.**
- **Cards for far trees:** Plan 0116's Phase 6b. **A mean albedo per cell, specular antialiasing.**
- **Anything `svet-world`'s queries, collision or the logic reads.** No Windows run, no baseline-card
  reading.

## What this removes

Against Phase 4's picks, in Phase 5. A candidate inside the control's spread on every Phase 2 table
leaves without a window arm (Plan 0137's answer 1, 5 (a)); one that moves a table is the owner's pick
in Phase 4.

| store | lets go | proved by |
|---|---|---|
| surface cells | `gradient27_normal` in the hit, sky and temporal passes (it stays in the two bakes); `trilinear8_normal`, `NormalMode::Trilinear8` and `Gradient27`, and `look.normal_mode` with them if no default uses them; the baked record's pick by entry face in the band | Phase 1's exact tests, Phase 5's item 1 and bar 2, the `hit` scope's ratio |
| the column store (ADR-0112) and the cells | the temporal mean of a store-lit key (rule D), which is the far key at full resolution | `a_far_rest_is_still_under_the_jitter_small` under the hook, Phase 2's motion table |
| prefiltered inputs to FSR 2 | `fsr2.reactive_light` and its mask's light term; a shorter jitter sequence | Phase 2's settle and trail readings |
| porous far copies | `FarCanopy`, `envelope()`, the supplied copies' path in `trees.rs`, `world_budget --far-canopy` | Plan 0137's Phase 4 readings, the owner's pick |
| the reference | Plan 0136's far-against-near ratio as a reading with no term (bar 8 reads it by term) | Phase 5's bar 8 |

- **Whatever is not picked leaves too:** if the owner keeps `band voxel`, the cells' store, bake and
  read go and ADR-0114 is closed with that outcome; if he keeps the envelope, `MipRule::Porous` leaves
  the fly-through. The band's hook, Phase 2's hooks, `--far-canopy`'s arms and the 16 M pool leave
  either way.
- **Stays, with its question:** `far_normal_weight` and `look.far_normal` (where the crisp voxel gives
  way: the art knob); FSR 2's history itself (edges); Plan 0137's reference rig behind `far-read` (the
  backlog's "The far's shimmer under the jitter" reads on it).
- **Net lines, a guess:** plus 150 to 250 for the read and its tests; minus 300 to 500 for the
  removals. The close reads `scripts/loc.mjs`.

**Knob growth:** none. The arms are hooks behind `far-read`, gone in Phase 5. Net at the close, by the
picks: up to minus two render settings rows (`look.normal_mode`, `fsr2.reactive_light`). The approval
raises no cap.

## Owner answers

1. **2026-12-13 (owner, relayed by the orchestrator).** The plan is approved, in the batch of
   2026-12-13. 1 (b): what the stores let go runs here before the window, as first approved, and he
   accepts that the plan then runs past the lane's two days. No cap is raised (knob growth: none).
2. **2026-12-15 (owner, relayed by the orchestrator), done-when 2:** (a), accept porous's price at
   the vista and the slope with his eye as judge; the numbers go into `nfr.md`.
3. **2026-12-15, done-when 8:** (a), the ratio is logged, the bar "each class at most main's"
   (met), the far's sky and albedo terms go to the backlog's far-shimmer entry.
4. **2026-12-15, done-when 4:** (a), 2.27 at High and 2.28 at Floor are the bar.
5. **2026-12-15, the far field's VRAM:** (a), 0.65 GB reserved, live at most that.

## Owner questions (1: answer 1; the misses: answers 2 to 5)

Recommended option first.

1. **What the stores let go (Plan 0137's Phase 5).** (a) It waits in the backlog and becomes its own
   plan after this window, read against the picks; the window comes about a day sooner. (b) It runs
   here before the window, as first approved: every candidate that moves a table is a key in the same
   window, and this plan passes its two days. (c) A third plan drafted now, beside this one: it edits
   `temporal.wgsl` while Phase 1 does.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-15 | architect, on the owner's answers 2 to 5 | 5 | The misses read (answers 2 to 5): done-when 2's vista and slope misses are porous's price, accepted on the owner's eye; done-when 4's `far raster` bar is the paired 2.27 (High) and 2.28 (Floor); done-when 8's ratio is a reading and its bar "each class at most main's"; the far field's budget is 0.65 GB reserved. The far-shimmer backlog entry takes the term table. |
| 2026-12-14 | architect, on the owner's picks; done-when 9 taken on the recommendation, orchestrator, 2026-12-14 | 5 | Porous at every level, `band voxel`, key mean on, 8 jitter phases: the pool is porous's census peak plus 25 % (19.0 M a level, 456 MB, before sizes and biomes), done-when 4's `far raster` line is the seen ratio plus the spread, done-whens 1, 2's 0.75 bar and 5's new golden are n/a, done-when 9's downsample claims read the copies' own frame, and done-when 10 is the owner's glance at the grown woods. |
| 2026-12-14 | architect, taken on the recommendation, orchestrator, 2026-12-14 | 1 | Done-when 2's threshold is `look.far_normal`'s upper end (8 px by default), where `far_normal_weight` is 0: "over 6 pixels" crossed the mixed range, where the arms differ by design. The bar is unchanged: bit-identical wherever the cells do not act. |
| 2026-12-14 | architect, taken on the recommendation, orchestrator, 2026-12-14 | 1 | Done-when 5's arms are two `--light-hooks` values in the `far-read` build, `bandvoxel` and `nostore`; no flag, row or field is added (the flag cap is full; rows and `Lighting` fields at their caps). Rejected: a `--far-read` word (a reading, not a state, and on every kind), a `--far-canopy` value (the trees' far copies, gone at the close), a settings row (over its cap). |
| 2026-12-13 | architect, on the owner's answer 1 | 2 to 5 | Question 1 (b): Plan 0137's old Phase 5 (what the stores let go) is Phase 2, back from the backlog, without its item (d); the runner, the window and the removals are Phases 3, 4 and 5. The removals table takes back the stored key's temporal mean and FSR 2's light mask and jitter sequence. The plan is approved and runs past the lane's two days. |

## Implementation log

> Written by `dev`. Readings go to `docs/plans/logs/0142.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The band reads the cells | dev | done: `surface.wgsl`'s eight-cell read in the hit pass, the light passes' normal from the record, the `band` entry and `--light-hooks bandvoxel,nostore`, the reserve (4 or 6 layers, far-read only); lavapipe done-whens 1 to 3 pass (the two 16-chunk rigs 9.5 and 11.0 s alone against 6 to 9 s: a reading); done-when 5's tables, scopes (temporal 0.48 of the voxel arm's), flight, census and peak in the log | eb0e74bf, 0c82ec96, 9fa839e7 (wip), 8c3194a8 |
| 2: What the stores let go | dev | done: the hook `key_pass` and `--light-hooks keypass,noreactive` (far-read), clip S's arms; seven arms a table at rest (vista x3 far arms, canopy), on run1's pan and run2r's walk, clip S's turn, scopes, the two named tests: (a) moves tables (keep the mean), (b) inside the spread (its trail owed: the test asserts the mask), (c) moves both ways (8 phases favoured); window keys for (a) and (c) | f9a8b5ef (wip), 83d9f029 |
| 3: The runner rehearsed | dev | done: `live/session0142a.sh` (forest x3 far arms, the ruins; band, key mean and jitter on the menu), rehearsal sheet with no loud line; the window's shape on the RTX at High and Floor: frame, `hit`, `far raster`, far quads (porous 3.5 times the envelope's level 1, its raster 2.2 times; bytes not printed) | 26be4473 |
| 4: The owner's window | human | done: session 0142a; picks: porous at every level, the pool at porous's peak plus 25 %, `band voxel`, key mean kept, 8 jitter phases; the ruins' loading shade (img22) named to Plan 0141; his words in the log | the row's commit |
| 5: The removals, the bars, the tip | dev | done: the cells, hooks, `--far-canopy`, the envelope and the mask's light term gone; 8 jitter phases; porous at every level, the pool 57.0 M; done-whens 3, 5 (`fsr2.png`), 9, 10 met; 2, 4 and 8 under answers 2 to 4; the far 618.3 MB reserved, 559.6 MB live at its peak (grown woods biomes) under answer 5's 0.65 GB; the settings-rows candidates arrangement at one jitter phase (bar 20 kept); readings in the log | 2d7b8819, adcac728, c6d9404b, 37175e25, 41d3ad55, ae3fed2a, b7e520e3, 11f8a9a0, the row's commit |

### Notes

- `2d7b8819` does not build alone: two fly-through files missed its staging; `adcac728` adds
  them.
- Done-when 2's base is main (`f575bdfc`), not the Phase 3 binary.
- `giant_far_copies_match_the_downsample` (soak-marked) runs under `--profile gpu
  --ignore-default-filter --run-ignored all -E`; the lane hook denies `--profile soak`.
- The ruins' vegetation and the extra items stay under the half rule; porous is the trees'
  far copies only (`trees::CANOPY_RULE`).
- `every_settings_row_changes_the_image_or_is_listed_inert`: `lighting.candidates`'s
  `LIVE_UNDER` arrangement takes one jitter phase (8 phases 19 pixels, one 27; bar 20), taken on
  the recommendation, orchestrator, 2026-12-14 (`b7e520e3`).
- `docs/nfr/07-startup-and-build.md`'s slow-test table drops `fsr2_marks_a_dropped_list_light`,
  removed with the mask's light term (`41d3ad55`); a file outside the phase's list.
- The tip batch's census read ended the tip's runs at frame 31 (the read no longer waits for
  the surface cells), so its window and tip sections were read again with the census at frame
  3000; two cells were voided by the owner's GPU holds and rerun (the log).
- Done-when 8's "each class at most main's" (answer 3): main's motion read was not taken; the tip
  equals main at run1 on the reference rig.
- The mirror column (close trigger): `mirror_bytes` leaves out the far pool, its columns and
  tables; the world's live total is the two summed (the log).
- Done-when 7 (the gate tier) is the close review's.

### Close triggers

- **The mirror column** (architect, 2026-12-15): the tip's forest mirror reads 487.8 MB and the
  far's live 488.5 MB; the cave's 503.0 MB (no far field) says the mirror column leaves out the
  far pool. Confirm before the close writes the world's total into `nfr.md` section 3.

### Close notes (the close review, 2026-12-15, a fresh session)

Clean: no blocker, no major. Settled at the close (the orchestrator's rulings, 2026-12-15):

- **The far pool ships at 57.0 M quads as measured**, every reading taken at it, nothing
  refused, the far field at 618.3 MB reserved and 559.6 MB live under answer 5's 0.65 GB. The
  grown woods under `biomes` read a pool top of 55.22 M (96.9 %); the Budgets' rule would raise
  the pool to about 69 M and the far field to about 0.71 GB reserved, over answer 5. **Open owner
  question:** (a) raise the pool to about 69 M and the far budget to about 0.72 GB reserved, or
  (b) keep 57 M and the rule becomes "the census peak fits". A one-constant chore applies the
  pick (`docs/backlog.md`, "Plan 0142's leftovers"). **Answered (the owner, 2026-12-15): (a),
  the pool 69.0 M (23.0 M a level), the far budget 0.72 GB reserved.**
- **Done-when 8's caveat is logged, not a finding.** Answer 3's bar holds at rest against main
  on the rig; main's pan was not read, and the tip's pan shares sit inside the Phase 3 binary's
  per-voxel controls. A reading of main's pan is in the backlog.
- **The mirror column** (the close trigger) is confirmed: `mirror_bytes` leaves out the far
  field, so `docs/nfr.md` section 3 states the world's live total as the sum (976.3 MB at the
  forest, 1047.1 MB under `biomes`) and the far field's budget as 0.65 GB reserved.

Read at the close: net functional lines -1 624 (Rust code -1 457, WGSL -167; Rust tests -858,
comments -344; `scripts/loc.mjs`, main `9dff617c` against the tip). `--far-canopy` and
`fsr2.reactive_light` are gone: `scripts/budgets.json` falls to the counts, flags 207 and
settings rows 91. No reference to `surface_bake`, the envelope, `FarCanopy`, the band's hooks or
the `--light-hooks` arms is left in code or in `docs/flythrough.md` and `docs/consumer-guide.md`.
The gate on the lane's tip with main merged (lavapipe required, shared perf lock, `12 16G`,
load 1.3 to 2.8): 2076 run, 2076 passed, 313 skipped, 1344.4 s; clippy (CI's features), fmt,
`cargo deny`, the doctests, svet-render's docs and `ci-cheap.mjs` clean. The area soak (the
speed review's answer 2): 49 run, 40 passed; the 9 failures fail on main too
(`docs/backlog.md`, "Soak tests red on main"). ADR-0114 is accepted in part with an Outcome;
ADR-0044 takes a dated note for the mask's light term, a removal the plan's table named but its
Related ADRs did not. The minors: the far copies' placement claim that done-when 9's rewrite
dropped and the done-when 8 pan go to the backlog; the vista's `hit`, `temporal` and frame
ratios over their bars at Floor (RTX 1.027, 1.032, 1.277; RADV `temporal` 1.075, frame 1.136),
which no answer named, are porous's price beside answers 2 and 4 (run1, without porous copies,
reads level) and stand in `docs/nfr.md` section 2.

## Followups

- `docs/backlog.md`, "Plan 0142's leftovers (close review, 2026-12-15)" (the pool question, the
  placement claim, done-when 8's pan) and "Soak tests red on main".
- The owner's pick on the pool's rule, then a one-constant chore (`run/far.rs` `CLIP_QUADS`).
- The README's images: see the backlog's "The README's images".
