# 0142: Band reads surface cells, the window, removals

> **Status:** draft 2026-12-13
> **Created:** 2026-12-13
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md), on the look track; the shading of every scene
> **Related ADRs:** ADR-0114 (proposed; accepted at this plan's close); ADR-0042, 0079, 0082, 0086, 0091, 0095, 0112, 0113
> **Runs:** after [Plan 0137](0137-prefiltered-surface-cells-porous-far-copies-what-leaves.md) closes, which
> follows Plan 0136's merge. On the look track, ahead of Plan 0034.
> **Source:** Plan 0137's Phases 3, 6, 7 and 8, moved by the two-day rule (owner, 2026-12-13). The owner's
> approval is pending; Plan 0137's answers 1 to 3 stand here.
> **Readings** go in `docs/plans/logs/0142.md`; Plan 0137's are in [`logs/0137.md`](logs/0137.md).

## TL;DR

Plan 0137 built the surface cells (per brick, the mean normal of each 20 cm cell with its length kept),
their bake, and porous far copies for crowns, all off in a default run. This plan makes the image use
them. Phase 1: where a voxel is under two pixels the hit takes its normal from the cells, so a jittered
sample lands on the surface's mean in place of another voxel's gradient each frame; that is the band's
shimmer and the crowns' sparkle. Phases 2 and 3: the runner, then the owner's window, where he judges
the cells against the per-voxel path and the two porous arms against the envelope. Phase 4: what he
did not pick leaves, the gradient leaves the hit and light passes, and the bars are read once at the
tip. The first thing seen is Phase 1's error table against the reference, cells beside voxels.

## Context & problem

- **The band** (Plan 0137's Context): from about 30 m to the far seam a voxel is two pixels to half a
  pixel wide, each jittered sample meets another voxel, and its normal is recomputed there
  (`walk.wgsl` `gradient27_normal`, called from `hit.wgsl`, `sky_light.wgsl` and `temporal.wgsl`). The
  backlog's entries: trees that wobble, crowns that sparkle, shimmering streaks on distant sunlit walls.
- **What Plan 0137 read** ([its log](logs/0137.md)). The error against the reference sits in near-window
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

**Sized by the two-day rule** from Plan 0137's pace, about a lane day a render phase while four lanes
share the lock: Phase 1 a day, Phase 2 a quarter, the window, Phase 4 most of a day. So the old Phase 5
(what the stores let go) is not here: it is the backlog's "What the stores let go, each read with it
off", a plan of its own once the picks are known (owner question 1).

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
        L --> R[reference rig: error by footprint class]
    end
```

## Implementation phases

Phases 1 and 2 are exploration (lane rules 2b and 14): no image bar, every arm goes to the window,
readings are logged without a stop. Exact tests of data stay with Phase 1. Image bars and goldens are
Phase 4's, against the picks. Every arm is behind `far-read`, which the window's build enables. `dev`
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
  `run/far.rs` (the reserve), `run/reference.rs`.
- **Done when:**
  1. **Lavapipe, `gpu_surface`, 6 to 9 s alone:** on the stair at a distance where a voxel is under one
     pixel, the hit buffer's normal at every stair pixel decodes to (-0.7071, 0, 0.7071) within 0.04 a
     component (the cells' code), and to the same code at each of 8 jitter phases.
  2. **Exact, lavapipe, `gpu_surface`, 6 to 9 s alone:** where a voxel is over 6 pixels the hit buffer
     is bit-identical under both arms.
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
     beside off.

### Phase 2: The runner rehearsed, one reading in the window's shape
- **Owner skill:** dev
- **What:** `live/session0142.sh`, one run a scene with the arms on keys, rehearsed with
  `scripts/rehearse-window.mjs`; the frame at High and Floor in the window's shape (windowed, HUD on,
  free pacing): the forest once on each far arm with `band cells`, the ruins once.
- **Files touched:** `live/session0142.sh`, `docs/plans/logs/0142.md`.
- **Done when:** the rehearsal sheet has no loud line and the log holds, on the RTX and for each far
  arm, the frame, the `hit` and `far raster` scopes and the far pool's reserved and live bytes: what
  the owner's pool pick costs. The sheet's line for `porous-far` says what the arm shows: level 1
  draws the envelope's domes, lit by level 2's porous cells.

### Phase 3: The owner's window
- **Owner skill:** human
- **What:** The forest and the ruins at Plan 0137's poses, at rest, on a turn and on a walk, at High
  and Floor. Two before arms, both judgment calls: `band voxel` (crisper distant detail against
  shimmer) and the envelope (domes against a porous crown whose thin trunk may break up), beside
  `porous-far` and `porous` with Phase 2's cost of each on the sheet.
- **Files touched:** none.
- **Done when:** the owner has said whether the band's shimmer and the crowns' sparkle are gone and
  whether the far crowns read as trees at each level, and has picked the band's arm, the far arm
  and, with it, the shipped far pool (Plan 0137's answer 2, 8 (a)). His words go in the log; a fault
  he names is a brief by amendment.
- **The ruins** take no far arm: in the ruins the keys are the band's only.
- **`porous-far` is not the envelope at level 1.** Its level 1 crowns are the envelope's domes under
  the porous levels' light. The envelope's light on level 1 with porous copies past it would change
  ADR-0112's read: if he asks for it, a question by amendment, not a fault of this arm.

### Phase 4: The removals, the bars and the tip's readings
- **Owner skill:** dev
- **What:** "What this removes" against Phase 3's picks: the hook and `--far-canopy` leave or become
  the one path, the `far-read` pool of 16 M a level leaves, the shipped pool is the owner's figure,
  and `GpuWorldConfig`'s default takes the store if the cells are picked. One batch at the tip.
- **Files touched:** `crates/svet-render/src/shaders/`, `frame/settings.rs`, `settings.rs`,
  `gpu_world/mod.rs`; `apps/flythrough/` (`trees.rs`, `cli/`, `hud/`, `run/`, the tests that name a
  removed mode); `docs/flythrough.md`, `docs/consumer-guide.md` (the store's reserve).
- **Done when:**
  1. If the cells are picked, `rg -n "gradient27_normal" crates/svet-render/src/shaders` names only the
     gradient's definition and the two bakes; every removal the picks allow is gone and
     `node scripts/check-budgets.mjs` exits 0 with no cap raised.
  2. **Noisy, a ratio in one batch** (RTX, High, Phase 1's poses; Plan 0137's answer 2, 9 (a)): the
     error against the reference of near-window pixels whose voxel is under two pixels is at most 0.75
     times the base binary's. The seam class (the rig's `band`), near over two pixels and far are each
     at most 1.0 plus the spread of three base runs.
  3. **Noisy, a ratio:** far dots a frame at R1's pose at most 1.25 times the reference image's own
     count (Plan 0137's answer 1, question 4); Plan 0136's count is logged beside it.
  4. **Noisy, a ratio** (`--profiler-dump`, interleaved twice, RTX and RADV RENOIR, Floor): `hit`,
     `temporal` and the frame each at most 1.0 plus the spread; `far raster` at most 1.10 on the
     envelope or `porous-far`. If the pick is `porous` at every level its line is the ratio the owner
     saw in Phase 3, written by amendment with his pool figure.
  5. Every moved default golden is re-blessed once on lavapipe and named in the log; a new golden
     `band_crowns.png` in `gpu_outdoor_golden` (the forest at 60 m, SSIM floor 0.98; born
     `#[ignore = "soak"]` if over 10 s alone).
  6. **The tip's batch** (quiet, exclusive lock; forest, hills, ruins, cave; Floor and High; both
     adapters): the frame and the `hit`, `light`, `temporal` and `far raster` scopes beside `nfr.md`
     section 2's lines; the mirror's live bytes, the cells' reserve and the far pool's beside
     section 3's; the process peak with the store's CPU state.
  7. The gate tier passes under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.
  8. **Noisy, a ratio inside one run** (Plan 0033's bar 6, from Plan 0136's answer 3; RTX, High, the
     ruins at 0136's run1, at rest and on its pan, three runs): the far's out-of-range share is at most
     1.25 times the same run's near's. Beside it, at rest on the rig, the far's and the near's error
     against the reference by term view (albedo, normal, key, sky). A miss is one stop for the
     architect with that table: it names the term the far's part sits in.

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

- **VRAM** (`nfr.md` section 3, 3 GB): the cells reserve 134 MB with a far field (under Plan 0137's
  150 MB ceiling) and 201 MB without (its answer 3). Live tiles read 17 to 122 MB outdoors and 185 MB in
  the cave (Plan 0137 Phase 2, RTX, High). The tip reports the reserve and the live bytes.
- **RAM** (section 3, 4 GB, met at a peak of 0.97 to 2.57 GB): the store's CPU state reads 0.10 kB a
  live tile, 68 to 149 MB at the four big scenes. A reading with no line of its own; Phase 1 and the
  tip read the process peak with the store on beside off.
- **Primary rays** (3.0 ms, missed outdoors on the RTX at 3.22 to 3.34 ms): eight texel loads replace
  the gradient's 26 lookups or six mask words. With the far normal off the `hit` scope read 0.78 and
  0.85 of its default (Plan 0137 item 6, loaded: indicative). Phase 1 reads the cells as a ratio.
- **The far raster and the far quad pool:** Plan 0137's readings stand (the envelope 19.95 M quads on
  the forest, `porous-far` 22.14 M, `porous` 45.29 M; the shipped pool 28.5 M). The shipped pool after
  this plan is the owner's pick in Phase 3; `nfr.md` takes it at the close.
- **The surface bake:** at most 1024 tiles a frame, none at rest. A guess: inside the streaming line
  while flying; Phase 1's flight count and the tip's batch read it.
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
- **Porous holes as dots, a thin trunk broken into dashes, a mixed arm's light:** judged in Phase 3;
  the envelope stays if the owner picks it.
- **The seam of two stores** (cells near, columns far): `term_handoff` already mixes across it; Phase
  1's error table has the seam class as its own row.
- **Shared shaders.** Plan 0131's Phase 2 edits `temporal.wgsl`; Plans 0139, 0140 and 0141 work in the
  far field and the key. Each phase starts from a merge of main.
- **Two days.** A phase not landed at the lane's day two moves to a next plan; Phase 3's window is
  placed so that the owner has judged before that can happen.
- **Determinism:** nothing in `svet-world` changes. **Threading:** no new thread.

## What this plan does NOT do

- **What the stores let go** (the temporal mean of a store-lit key, `fsr2.reactive_light`, the jitter
  sequence): the backlog, then a plan after this one's picks.
- **The blocky patches on the near ground:** Plan 0137's item 7c read them as each voxel face's own
  shading under a low sun, not a store read; the backlog's lighting root-fix has them.
- **A change to ADR-0112's column store or its read**, the a-trous filter or the lighting grid.
- **A store that grows by a layer, or cells past the full-detail window.**
- **Cards for far trees:** Plan 0116's Phase 6b. **A mean albedo per cell, specular antialiasing.**
- **Anything `svet-world`'s queries, collision or the logic reads.** No Windows run, no baseline-card
  reading.

## What this removes

Against Phase 3's picks, in Phase 4:

| store | lets go | proved by |
|---|---|---|
| surface cells | `gradient27_normal` in the hit, sky and temporal passes (it stays in the two bakes); `trilinear8_normal`, `NormalMode::Trilinear8` and `Gradient27`, and `look.normal_mode` with them if no default uses them; the baked record's pick by entry face in the band | Phase 1's exact tests, Phase 4's item 1 and bar 2, the `hit` scope's ratio |
| porous far copies | `FarCanopy`, `envelope()`, the supplied copies' path in `trees.rs`, `world_budget --far-canopy` | Plan 0137's Phase 4 readings, the owner's pick |
| the reference | Plan 0136's far-against-near ratio as a reading with no term (bar 8 reads it by term) | Phase 4's bar 8 |

- **Whatever is not picked leaves too:** if the owner keeps `band voxel`, the cells' store, bake and
  read go and ADR-0114 is closed with that outcome; if he keeps the envelope, `MipRule::Porous` leaves
  the fly-through. The band's hook, `--far-canopy`'s arms and the 16 M pool leave either way.
- **Stays, with its question:** `far_normal_weight` and `look.far_normal` (where the crisp voxel gives
  way: the art knob); Plan 0137's reference rig behind `far-read` (the backlog's entry reads on it).
- **Net lines, a guess:** plus 150 to 250 for the read and its tests; minus 300 to 500 for the
  removals. The close reads `scripts/loc.mjs`.

**Knob growth:** none. One hook behind `far-read`, gone in Phase 4. Net at the close, by the picks: up
to minus one render settings row (`look.normal_mode`). The approval raises no cap.

## Owner questions

Recommended option first. Approval of this plan is the owner's; the orchestrator batches it with the
other remainders of 2026-12-13.

1. **What the stores let go (Plan 0137's Phase 5).** (a) It waits in the backlog and becomes its own
   plan after this window, read against the picks; the window comes about a day sooner. (b) It runs
   here before the window, as first approved: every candidate that moves a table is a key in the same
   window, and this plan passes its two days. (c) A third plan drafted now, beside this one: it edits
   `temporal.wgsl` while Phase 1 does.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

> Written by `dev`. Readings go to `docs/plans/logs/0142.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The band reads the cells | dev | not started | |
| 2: The runner rehearsed | dev | not started | |
| 3: The owner's window | human | not started | |
| 4: The removals, the bars, the tip | dev | not started | |

### Notes

### Close triggers

## Followups
