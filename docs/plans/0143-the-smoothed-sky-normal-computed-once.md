# 0143: The smoothed sky normal, computed once

> **Status:** approved (owner, 2026-12-15)
> **Owner answers:** approved 2026-12-15 with the recommended answers: the spike's hooks ride `--light-hooks`; a phase under the allowance is reverted; 0143 stops if the direction reads cost more than the gradient; the carrier rule as written; the close review may start before the RENOIR night batch.
> **Created:** 2026-12-15
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** ADR-0070, ADR-0082; none new unless the spike picks the store (then one)
> **Runs:** after the sky-fold chore (branch `chore-sky-fold`) and Plan 0131 are on main; beside Plan 0144.
> **Source:** [`the performance review of 2026-12-15`](../reviews/2026-12-15-performance.md),
> candidate 2, owner answer 1 (a).
> **Readings** go in `docs/plans/logs/0143.md`.

## TL;DR

Outdoors the temporal pass is the largest GPU scope, and most of it is one read: the smoothed
sky normal's baked term. `--sky-normal face` takes `gpu:temporal` from 1.76 to 0.54 ms in the
forest and from 2.94 to 0.81 ms in the ruins at Floor on the RTX. The look stays; the way the
normal is found changes. Today `sky_baked_term` calls `gradient27_normal` for every pixel
every frame: 26 occupancy descents wherever the hit voxel is not at local 1 to 6 of a full
brick (37 of 64 positions), then up to two more directions' store reads. Phase 1 is a spike
that splits that cost with reading hooks and existing flags and picks the carrier by a stated
rule: the hit pass carries the gradient, or the gradient's stencil reads brick masks across
brick borders and nothing is carried. Either gives the same normal bit for bit, so the image
does not change and no golden is re-blessed. The first thing seen is the spike's table.

## Context & problem

- **The reading** (the review, section 2; RTX, Floor, 1920 x 1080, loaded): the smoothed sky
  term is 1.25 ms of the forest's temporal pass and 2.1 ms of the ruins', 4.3 ms at High. On
  the RENOIR the temporal pass is 21.8 to 32.4 ms at Floor (`docs/nfr.md` section 2).
- **The code.** `sky_baked_term` (`temporal.wgsl` on main; `store_read.wgsl` on Plan 0131's
  branch) calls `gradient27_normal` (`walk.wgsl`). Its mask path holds for a voxel at local 1
  to 6 on every axis of a full-detail Full brick; every other voxel takes 26 `occupancy`
  lookups. Then each direction the normal leans toward, other than the face's own, reads
  `store_sky_visibility`: five cells.
- **What precedes this plan.** The sky-fold chore folds the pair seed's call (`temporal.wgsl`
  line 796) into the no-history return, so most pixels call the term once (line 1042). Plan
  0131 moves the store's reads into `store_read.wgsl`. Both land first; this plan's base is
  main with both.
- **What the review's option does not say.** With the term called once a pixel, a normal the
  hit pass carries moves the 27 probes into the hit pass; it removes them only where the hit
  pass has them cheaper or already has them (the far normal's band, ADR-0082). The frame
  gains `temporal`'s fall less `hit`'s rise. The spike reads both sides before any carrier
  is built.
- **Budget:** `docs/nfr.md` section 2, Denoise (temporal + spatial), 2.0 ms at Floor, missed
  outdoors at 3.3 to 3.4 ms. Consumer requirement: the frame budget of `project-context.md`.

## Decision

Spike, then one carrier, chosen by the rule in Phase 1 from two that keep the normal exact:

- **C1, the hit pass carries it.** The gradient's three sums are integers in -9 to 9, so 13
  bits hold it exactly. The hit pass writes them; every reader of `sky_baked_term` decodes
  them and probes nothing.
- **C2, no carrier: the stencil reads masks across borders.** A border voxel's 27 neighbours
  lie in at most eight bricks; their mask words replace the 26 lookups. The bake, the hit
  pass's far normal and `sky_light.wgsl` gain with it.

We rejected **the store's record carrying the normal** as the default: a record is a cell of 4
or 8 voxels, the normal is per voxel, so either the look changes on every stair or the record
grows, which is a store format change, a memory line and an ADR. It is taken only if C1 and
C2 both miss, by an amendment with that ADR. We rejected **the light history carrying it**
(reprojected from the last frame): it is stale after an edit and absent at a disocclusion,
and a wrong normal for one frame is a flicker.

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-render
        H[hit pass: walk, hit record] -->|C1: 13 bits of gradient| T[temporal: sky_baked_term]
        M[mirror: brick mask words] -->|C2: masks of up to 8 bricks| G[gradient27_normal]
        G --> T
        G --> B[bake, far normal, sky_light]
        S[store: sky visibilities] --> T
    end
```

## Implementation phases

Each phase is one dev brief and one commit. Timing is read as interleaved base and change
pairs (ABBA) on the RTX in one batch under the exclusive lock, each run with
`--profiler-dump`, judged on the named scope's self p50. **The allowance** of a timing bar is
the larger of 0.1 ms and 5 % of the base's scope. Image numbers are readings. Nothing runs on
the RENOIR before Phase 4's night batch.

### Phase 1: The spike: where the sky term's time goes
- **Owner skill:** dev
- **What:** Two reading hooks on `--light-hooks` (names of an existing flag): `skygradoff`
  (the term takes the shading normal, the direction loop kept) and `skydirsoff` (the gradient
  kept, every direction reads the face's own visibility). One RTX batch reads the table below
  and the code facts. Exploration: no bars.
- **Files touched:** `crates/svet-render/src/frame/settings/hooks.rs`,
  `crates/svet-render/src/shaders/store_read.wgsl` (or `temporal.wgsl`, where the term is),
  `apps/flythrough/src/` (the hook names), `docs/flythrough.md`, `docs/plans/logs/0143.md`.
- **Done when:** the log holds, for the forest and the ruins at Floor (`--settle-far`, one
  base beside each arm), `gpu:temporal` and `gpu:hit` under: the base; `--sky-normal face`;
  `skygradoff` (G = base less it); `skydirsoff` (D = base less it); `--look gradient27` (H =
  `gpu:hit`'s rise: what the hit pass pays to compute the gradient at every pixel). And the
  code facts: the share of the forest's and the ruins' hit voxels on the mask path (a count,
  by a test or the hook's counter); every caller of `sky_baked_term` and `gradient27_normal`
  by pass; the free bits of the hit record and the device's storage-texture limit a fifth
  hit target would need. Each hook shows in the lighting row as the others do. The log names
  the pick by this rule, with the allowance A of `gpu:temporal`:
  - G under A and D under A: stop; the cost is elsewhere, the architect re-reads.
  - D over G: stop for the architect; the direction reads are the cost, not the normal.
  - G less H at or over A, and over half of G: **C1**.
  - otherwise: **C2**.

### Phase 2: The picked carrier
- **Owner skill:** dev
- **What:** Build the pick. C1: the hit pass writes the gradient's integer sums for a near
  world hit, `unpack_hit` decodes them, `sky_baked_term` reads them. C2: `gradient27_normal`
  reads the neighbour bricks' mask words for a border voxel of a full-detail brick, falling
  to the lookups only where a neighbour brick is not full detail.
- **Files touched:** C1: `shaders/hit.wgsl`, `shaders/hitrec.wgsl`, `shaders/store_read.wgsl`,
  `frame/` (the target or the record's words), `test_support.rs`. C2: `shaders/walk.wgsl`.
  Both: `crates/svet-render/tests/gpu_walk.rs`.
- **Done when:**
  - Exact: `gpu_walk`'s `the_mask_path_equals_the_lookup_path` holds for all 512 local
    coordinates with the new path taken at the border ones (C2), or a twin of it reads the
    carried normal equal bit for bit to `gradient27_normal`'s at every hit (C1); it also
    covers a voxel beside a uniform brick, a LOD chunk and the window's edge. About 5 s on
    lavapipe, a guess.
  - Exact: no golden file changes. `gpu_walk`, `gpu_frame`, `gpu_outdoor_golden`, `gpu_look`
    and `gpu_far_field` pass; the soak-marked goldens of those binaries run by name.
  - Noisy, the stop: forest and ruins at Floor, two ABBA pairs each. `gpu:temporal` plus
    `gpu:hit` falls by more than the allowance (of `gpu:temporal`) in every pair. If it does
    not, the phase's code is reverted and the reading stays in the log.
  - Readings: the frame's GPU sum, `light`, `composite`; the cave (no sky term) as the
    control that nothing else moved.

### Phase 3: Removals and the docs
- **Owner skill:** dev
- **What:** The two spike hooks leave with their flag names and doc rows. The shader headers
  and `docs/consumer-guide.md` (if it names the term) say what the code does now. Under C2
  the 26-lookup loop stays only as the fallback and its comment says where it runs.
- **Files touched:** the Phase 1 files, `crates/svet-render/src/shaders/walk.wgsl`,
  `docs/flythrough.md`.
- **Done when:** `--light-hooks skygradoff` is refused; `node scripts/check-budgets.mjs`
  reads the counts of this plan's base; the Phase 2 tests pass; `node scripts/loc.mjs`'s net
  against the base is in the log.

### Phase 4: The tip's readings
- **Owner skill:** dev
- **What:** One RTX batch against `docs/nfr.md` section 2's Denoise line, and one RENOIR
  batch at night, a reading. The night batch also takes the review's owed pair, `--sky-normal
  face` against the base, which the owner's Portable question waits on.
- **Files touched:** `docs/nfr.md`, `docs/plans/logs/0143.md`.
- **Done when:** RTX: Floor forest, hills, ruins and cave, and High forest, `gpu:temporal`,
  `gpu:hit`, `a-trous` and the GPU sum, each ended on state (`--settle-far`), written beside
  the Denoise line with machine and commit. RENOIR, one batch at night, Portable and Floor,
  forest and ruins, each cell ended on state, one still: the same scopes for the tip and for
  `--sky-normal face`. No bar on the RENOIR; no cell at High or Rich there.

## Data shapes

```wgsl
// illustrative, C1: the gradient's sums, each -9..9, biased by 9, in 13 bits (19^3 = 6859)
fn gradient_code(g: vec3<i32>) -> u32 { let b = vec3<u32>(g + 9); return b.x + 19u * (b.y + 19u * b.z); }
```

C1's place for the code is the spike's finding: the hit pass binds four storage textures,
`wgpu::Limits::default()`'s count, and a near world hit's flags word has eight free bits.
C2 adds no data.

## Budgets

- `docs/nfr.md` section 2, Denoise at Floor (2.0 ms; today 3.3 to 3.4 outdoors on the RTX).
  Expected: `gpu:temporal` falls by up to 1.2 ms in the forest and 2.1 ms in the ruins less
  the fold's share and less what the direction reads keep, a guess until Phase 1. Measured by
  Phase 4's batch.
- Section 3, memory: C2 none. C1 with a fifth target: 2 bytes a render pixel, 1.0 MiB at
  Floor's 960 x 540 and 4.0 MiB at 1080p, to be read.
- Primary rays: `gpu:hit` may rise under C1; the stop bar is on the sum.

## Risks & open questions

- **The spike stops the plan.** If the direction reads lead, or the fold already took the
  gain, Phases 2 to 4 do not run as written; the architect re-reads on the table.
- **C1 and the record.** Every reader of `unpack_hit` sees the change; a fifth storage
  texture needs the limit raised and checked against the adapter (`device.rs`), with the
  error path the other limits have. Entity hits and far records carry no gradient and keep
  the face normal, as `rec.axis >= 0` selects today.
- **C2 and LOD.** A neighbour brick that is uniform, absent or a LOD record has no mask
  words; it answers whole or falls to the lookups. The exact test covers each.
- **Determinism:** none touched (`svet-render` only). **Threading:** none.
- **Merge order.** `temporal.wgsl` is 1195 lines against a 1200 cap on main; this plan starts
  only once Plan 0131's split is on main.

## What this plan does NOT do

- Change the look: `sky normal smoothed` stays every profile's default; whether Portable
  takes `face` is the owner's question 3, answered on Phase 4's night reading.
- Cut the direction reads' cost; if they lead, that is the next plan in this area.
- Bloom's sampled reads (the chore after this plan), the hit pass (Plan 0110), FSR 2.

## What this removes

- The two spike hooks, in Phase 3.
- Under C1: the `gradient27_normal` calls in `sky_baked_term`'s callers (three in the
  temporal pass, one in `pair.wgsl`). Under C2: the 26 lookups for a border voxel of a full
  brick; the lookup loop stays as the fallback for bricks without masks.
- Expected net: +60 to +150 lines (WGSL and tests), a guess; the close reads `loc.mjs`.

**Knob growth:** none. The spike's two `--light-hooks` names are values of an existing flag
and fields of `LightHooks`, which no budget counts; they leave in Phase 3.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state | commit |
|---|---|---|---|
| 1: The spike | dev | not started | |
| 2: The picked carrier | dev | not started | |
| 3: Removals and the docs | dev | not started | |
| 4: The tip's readings | dev | not started | |

### Notes

### Close triggers

## Followups

- The carrier the rule did not pick, if the tip's table still shows the gradient in `hit` or
  `temporal`.
