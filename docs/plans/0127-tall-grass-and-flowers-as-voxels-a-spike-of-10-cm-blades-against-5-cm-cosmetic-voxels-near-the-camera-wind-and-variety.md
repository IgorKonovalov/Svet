# 0127: Tall grass and flowers as voxels: a spike of 10 cm blades against 5 cm cosmetic voxels near the camera, then wind with a direction and noise, variety, and the rich leaf and strand forms

> **Status:** approved (owner, 2026-12-03)
> **Approval:** backlog review Q1 (a): on the look track where the tall-grass plan stood; Q2
> and Q3 answered, see "Owner's answers 2026-12-03" below. Drafted 2026-12-03 by the backlog
> review. Phases 3 to 7 are provisional: the architect rewrites them, and writes the ADR the
> pick needs, after the Phase 2 window.
> **Created:** 2026-12-03, from the backlog's "Tall grass, wind and variety" and "Finer than 10
> cm where it shows" (owner, 2026-11-29, 2026-12-01 and 2026-12-03), and Plan 0115's Phase 6
> (the rich forms `Leaf` and `Hang`, moved here by the owner on 2026-12-01).
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md).
> **Related ADRs:** [ADR-0090](../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (floor and rich forms, the Rich profile's budget),
> [ADR-0097](../adrs/0097-decoration-is-a-seeded-pull-pass-in-a-source-wrapper-over-a-haloed-neighbourhood-with-rules-the-consumer-supplies.md)
> and ADR-0100 (the decoration pass and its halo), ADR-0101 (regions and the planted mix),
> ADR-0076 (the light rules: rest, fades), ADR-0063 (the detail layer of Plan 0081, whose
> drawn blades are dropped). An ADR is owed at the Phase 2 verdict (see Decision).
> **Replaces:** [Plan 0081](done/0081-a-surface-detail-layer-blades-caps-and-pebbles-marched-above-styled-faces-swayed-by-wind.md),
> dropped by the owner on 2026-12-03 (its drawn blades looked bad and were cut at every edge).
> Its readings stay in `docs/plans/logs/0081.md` at the local tag `archive/plan-0081`
> (`8e8198f4`; the branch was deleted 2026-12-03, backlog review Q6 (a)); Phase 1 reads them
> first.
> **Runs:** on the look track where the 2026-12-01 sequence names "the tall-grass plan": after
> Plan 0115's Phases 3 to 5, which show what growth as voxels gives. Drafted on pre-0125 code
> (main `77d4f7f4`); every identifier, flag and path below is in Plan 0125's post-merge form:
> American identifiers and flags (`color`, `--color-*`), the renderer's regrouped root
> (`svet_render::settings::*` for the settings' field types), the scale read from the mirror
> (`world.voxel_size()`), and `FrameInput` for the frame's uniform block.

## TL;DR

Grass and flowers become voxels, never drawn shapes cut at a face. The plan opens with a spike
that renders one meadow two ways: **arm A**, blades of 10 cm world voxels (columns one voxel
wide, 2 to 6 tall, in two or three hues a patch) placed by a decoration rule; **arm B**, blades
of 5 cm **cosmetic** voxels that exist only in a ring around the camera, generated on the
render side from a seeded rule over the grass row's top faces, with no collision, edit,
acoustic or navigation role. The owner picks between them at a window, with the readings beside
him. Then a wind field with a direction, a strength and gust noise sways the picked blades;
variety comes from hue per patch, density noise, bare patches and a mix of kinds (short, tall,
flowers of one or two voxels in five colours) per region kind; and Plan 0115's rich forms
`Leaf` and `Hang` land in the picked form. The first thing seen: `flythrough --source outdoor
--spawn meadow --grass blades` and `--grass fine` at the same pose.

## Context & problem

- The owner parked Plan 0081 on 2026-11-29 and dropped it on 2026-12-03. Its blades were
  drawn above a face and found only within the cells near a ray's hit, so they were cut at
  every edge (flat tops at the next step, crests against the sky, a dug hole's side), and the
  cut moved with the view. His notes at its windows still hold: stronger wind (8,3 over 3,1)
  with a direction and noise, "too uniform", the far grass wobbles, clumps and patches
  "flicker a bit".
- Two witnesses show grass as voxels never cut: iolite's "in action" video (thick blades of
  real voxels) and the micro voxel landscapes video (one-voxel columns in two or three hues a
  patch; `docs/reviews/2026-12-02-micro-voxel-landscapes-look.md`, trait 7). Archreon's blades
  are one 5 cm voxel wide and its flowers one or two voxels; at our 10 cm a one-voxel blade is
  twice as wide and a flower is one cube (the backlog's "Finer than 10 cm where it shows").
- The owner's direction of 2026-12-03 for the finer option: the fine voxels may be cosmetic
  (no collision, edits, acoustics or navigation, so a slim record and no world queries) and
  exist only within a view distance of the camera (a ring, not the world).
- World voxels collide: `MaterialFlags` has `INDESTRUCTIBLE`, `TRANSLUCENT` and `CRISP` and no
  class that collision skips (`crates/svet-world/src/material.rs`), so arm A's 60 cm blades
  would stop the character controller (`svet-sim`) and the walkers. Arm A either accepts that,
  keeps its blades to a step height, or needs a passable class: an engine decision.
- Cost lines: the Floor hit line (the march alone meets it); the Rich forms line, 6.0 ms on the
  RTX 3080 Laptop (`docs/nfr.md` section 2), of which the colour layers' AO ramp and the bloom
  hold about 1 to 1.5 ms; generation per chunk (Plan 0121's decoration readings: a vined chunk
  read 10.6x a bare one, which is why the vines are off by default).

## Decision

Grass is voxels, and the spike decides which voxels. The plan does not commit to a storage
mechanism before the window, because the two arms differ in where the cost lands: arm A in the
world (generation, mirror bytes, collision), arm B in a new render-side layer (its own buffer,
march and fade). Both arms are built only as far as a fair comparison needs, behind a
`--grass off|blades|fine` setting; the losing arm is removed in Phase 3. **At the verdict the
architect writes the ADR the pick needs:** for arm B, the cosmetic fine layer (its storage, how
the march enters it, the ring's fade, and that no deterministic reader sees it); for arm A, a
passable material class if the owner wants blades taller than a step. We rejected **Plan
0081's drawn blades** (the owner's verdict), **entity parts at a finer grain** for grass
(`MAX_ENTITIES` caps them a frame; a meadow is millions of blades), and **a finer world grid
everywhere** (8x the voxels for every query, edit and byte of the mirror, for a cosmetic need).

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer[apps/flythrough]
      rule[grass rule per region kind] --> src[outdoor source]
    end
    subgraph world[svet-world]
      src --> deco[decoration pass] --> store[chunk store]
    end
    subgraph render[svet-render]
      store --> mirror[GPU mirror] --> march[hit pass]
      mirror -. arm B .-> fine[fine ring: 5 cm cosmetic voxels near the camera]
      fine --> march
      wind[wind field: direction, strength, gusts] --> march
      march --> light[light, composite, FSR 2]
    end
```

## Owner's answers 2026-12-03

From `docs/reviews/2026-12-03-backlog-review.md`'s questions; the plan is approved in its slot
(Q1 (a)).

- **Q2 (a): both spike arms are built** far enough to compare at one window. Arm B (5 cm
  cosmetic voxels) is exploration code in `svet-render`, removed at Phase 3 if arm A (10 cm
  blades) wins.
- **Q3 (a): if arm A wins, grass may stand taller than a step.** It gets a passable material
  class that collision and the walkable map skip, recorded in an ADR of its own (in
  `svet-world`) written at that point, before Phase 3. Phase 1 builds arm A's columns at 2 to
  6 voxels as drafted, so the window sees the tall form.
- **2026-12-13: entities bend the grass** (the owner, from Dylearn's stylized grass demo, MIT,
  github.com/DylearnDev/Dylearn-3D-Pixel-Art-Grass-Demo). Phase 4 gains it; the architect
  sizes it when Phases 3 to 7 are rewritten.

## Implementation phases

### Phase 1: the meadow two ways (exploration, the spike)
- **Owner skill:** dev
- **What:** read `docs/plans/logs/0081.md` at `archive/plan-0081` first (its wind, density and stillness
  readings). Then build both arms at one meadow, static (no wind yet):
  - **A meadow pose.** `--spawn meadow`: open ground on the hills with the grass row's top
    faces in view from 1 m to 40 m, at 15:00, lamp off.
  - **Arm A, `--grass blades`.** A decoration rule in the fly-through's outdoor source: above a
    grass-row top voxel with air above, a column of 2 to 6 grass voxels by a seeded integer
    hash of the column, in one of three hue rows chosen per 1.6 m patch. The predicate reads
    the column and its top neighbour only (no search, unlike the vines' anchor).
  - **Arm B, `--grass fine`.** A render-side prototype in `svet-render`: for each mirrored brick
    whose top faces hold the grass row within a ring of radius `R` around the camera (16 m to
    start), a fine occupancy grid of 16 x 16 x 16 cells (5 cm at our scale, `voxel_size() / 2`)
    filled by a compute pass from a seeded hash of world position (blades 4 to 12 fine cells
    tall, three hues); the hit pass, on a hit at a grass top face or on entering such a brick's
    air above it, walks the fine grid before it continues. Beyond `R` the fine blades fade out
    by distance over 2 m (rule 3: a fade, never a step).
- **Files touched:** new `apps/flythrough/src/outdoor/grass.rs`, `apps/flythrough/src/outdoor.rs`,
  `apps/flythrough/src/cli/*` (`--grass`, `--spawn meadow`), new
  `crates/svet-render/src/fine/` and `crates/svet-render/src/shaders/fine.wgsl` (arm B,
  exploration), `crates/svet-render/src/settings.rs` (a `grass` field, inert until set),
  `docs/plans/logs/0127.md`.
- **Done when:**
  1. `the_grass_rule_is_the_same_in_any_chunk_order` (CPU, under 3 s): `decorate::order_check`
     over the meadow's 4 x 4 x 2 chunks is `Ok`, and a fixed hash of those chunks holds on both
     CI arms.
  2. `a_fine_blade_grid_is_a_function_of_its_brick` (CPU, under 1 s): the CPU reference of arm
     B's fill for three fixed bricks gives a pinned hash, and the same brick at two camera
     positions inside the ring gives the same grid.
  3. The readings log holds, per arm, on the RTX at Floor and Rich (1080p) and the RENOIR at
     Portable (720p): the hit pass's scope and the frame from the `--profiler-dump` tree, three
     quiet rounds gated by `quiet-gate.sh`; arm A's generation time a chunk and the mirror's
     bytes against `--grass off`; arm B's ring bytes (the arithmetic first: a 16 m ring covers
     about 804 m^2, about 1 257 brick columns of 0.64 m^2, so about 2 500 fine bricks at one
     or two a column; at one bit a cell, 512 B a brick, about 1.3 MB; at one byte a cell for
     the hue, about 10 MB) read against the guess; the share of pixels that change at rest
     over 120 frames under FSR 2 (rule 1) at 2 m, 10 m and 30 m; stills at the same three
     distances from both arms and `off`, side by side.
- **Not here:** wind, variety beyond three hues, flowers, `Leaf`, `Hang`, image tests.

### Phase 2: the owner's window: blades or fine
- **Owner skill:** human
- **What:** the owner flies the meadow under both arms (`--grass blades` and `--grass fine`,
  toggled live with the banner showing the arm), with the Phase 1 sheet beside him. He picks
  the arm; for arm B, the ring's radius. For arm A the height is answered ahead ("Owner's
  answers 2026-12-03", Q3): taller than a step, through a passable class. He also says whether flowers and `Leaf`/`Hang` follow
  the same pick.
- **Done when:** the picks are in the readings log, quoted. The architect then rewrites Phases 3
  to 7 to the pick and writes the ADR the pick needs, before Phase 3 starts.

### Phase 3: the picked arm made whole, the other removed (provisional)
- **Owner skill:** dev
- **What:** the losing arm's code goes. Arm A: the rule moves under the region kinds (ADR-0101's
  mix) with the hue rows in the material file. Arm B: the fine layer's storage as the ADR
  records it, its upload only for bricks entering the ring, its march entered from the hit
  pass, its distance fade, and its absence from every `svet-world` query by construction (no
  type in `svet-world` names it).
- **Done when (provisional):** arm B: a GPU probe test (`gpu_fine`, under 5 s on lavapipe) that
  a blade's top fine cell at wind 0 is where the CPU reference puts it, and that the ring's
  bytes stay under the ADR's bound as the camera crosses 64 m; arm A: the generation time a
  chunk with grass within the bound the ADR sets.

### Phase 4: wind with a direction and noise (exploration, provisional)
- **Owner skill:** dev
- **What:** `settings::Wind { direction_deg, strength, gust_scale_m, gust_speed }`, a stateless
  function of world position and the frame's time (seeded value noise for gusts; the same
  function Plan 0036's weather drives later). A blade bends by a shear that grows with height
  above its root (zero at the root, so it never leaves its column's footprint by more than its
  height times the bend); the hit pass reads the bent position. At strength 0 nothing moves
  (rule 1). Readings: the share of pixels changing a frame at strengths 0, 3 and 8, near and at
  30 m (the far wobble Plan 0081 saw), and the hit pass's added cost. **Entities bend the
  grass** (owner, 2026-12-13): each drawn entity writes a push (away from its footprint,
  falling with distance) into a small field that follows the camera; the field fades back over
  a second or so, and a blade's shear adds the field's push to the wind's. No world edit, no
  gameplay: any entity pushes. Readings add the field's cost and a walker's trail in a meadow.
- **Done when:** a CPU test that the wind function at strength 0 is zero everywhere and is the
  same for the same (position, time) on both CI arms; a test that a blade beside a placed
  entity leans away from it and returns upright once the entity leaves and the fade ends; the
  readings table in the log.

### Phase 5: variety, flowers and the rich forms (exploration, provisional)
- **Owner skill:** dev
- **What:** hue per patch (two or three hues a patch, patches by seeded noise), density by
  noise with bare patches, a mix of kinds per region kind (short, tall, flowers of one or two
  voxels in five colours); then `Leaf` (small leaves on the foliage rows' faces) and `Hang`
  (strands under the vine rows' down faces) from Plan 0115's Phase 6, in the picked form. Their
  cost at Rich is read against Plan 0115's estimate (about 2 to 3 ms on the RTX for drawn
  forms; voxel forms are read, not assumed).
- **Done when:** `the_rich_profile_differs_from_floor_only_in_its_listed_fields` (Plan 0112)
  holds with the new switches; the readings table holds the cost at Rich on the hills and the
  ruins.

### Phase 6: the owner's window: wind, variety, flowers, leaves and strands
- **Owner skill:** human
- **What:** the owner flies the hills and the ruins at Floor and Rich and picks the wind's
  default strength and gusts, the density and patch size, the flower share, and whether `Leaf`
  and `Hang` stay on at Rich.
- **Done when:** the picks are in the readings log.

### Phase 7: the picks as tests and the cost per profile
- **Owner skill:** dev
- **What:** the defaults; goldens `meadow.png` (wind 0) and `vegetation_rich.png` on lavapipe
  (SSIM 0.98); a stillness test at wind 0 (no pixel moves over 16 frames with FSR 2 off);
  the cost per profile in `docs/nfr/02-frame-budget.md`; `docs/flythrough.md` for the flags.
- **Done when:** both goldens pass (`gpu_outdoor_golden`, about 6 s each on lavapipe); the
  stillness test passes (`gpu_grass`, under 8 s); the cost table names the form per profile on
  both adapters.

## Data shapes

```rust
// illustrative, post-0125 names
pub enum Grass { Off, Blades, Fine }          // settings::Grass, Phase 1; one arm left at Phase 3
pub struct Wind {                              // settings::Wind, Phase 4
    pub direction_deg: f32,                    // where the wind blows toward, from +x
    pub strength: f32,                         // 0 = still (rule 1)
    pub gust_scale_m: f32,                     // the noise's cell
    pub gust_speed: f32,                       // the noise's drift, m/s
}
```

## Budgets

- **Floor hit line and frame** (`docs/nfr.md` section 2): read per arm in Phase 1 and for the
  pick in Phase 7, on the RTX at 1080p and the RENOIR at 720p, from the profiler dump's hit pass
  scope.
- **Rich forms, 6.0 ms:** the fine layer or the blades' extra march, wind and the rich forms at
  Rich, against what the colour layers and the bloom already hold.
- **Memory** (section 3): arm A's mirror bytes over the hills' residency; arm B's ring, against
  the arithmetic in Phase 1.
- **Generation** (section 5): arm A's time a chunk against Plan 0121's readings.

## Risks & open questions

- **Collision (arm A):** world blades collide. A passable class touches `svet-world`'s queries,
  `svet-sim`, the walkable map and audio: its own ADR if arm A wins (owner, Q3).
- **Stillness:** one-voxel blades are sub-pixel at 30 m; under FSR 2's jitter they can sparkle
  as the tree crowns do (the backlog's "Sunlit tree crowns sparkle"). Phase 1 reads it at three
  distances before anything is picked.
- **The ring's edge (arm B):** a fade by distance is rule 3; a visible band at `R` is the likely
  complaint. The Phase 1 stills show it.
- **Determinism:** arm A is world data (integer hash, order check, CI vectors). Arm B is
  render-only and seeded, so it is the same frame to frame but no server reads it.
- **Far field:** one-voxel blades vanish from the mips by the half rule, as a strand does (Plan
  0115); the meadow far away is its top row's colour. Plan 0033's render half owns the far look.

## What this plan does NOT do

- Trees, crowns and their far form (Plans 0116, 0122; the backlog's distant-trees entries).
- Grass that is cut, trampled or burned (the dynamics of ADR-0094).
- Wind for trees or water (Plan 0036's weather drives this plan's field later).
- Plan 0081's caps and pebbles; nothing of its drawn layer comes back.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0127.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the meadow two ways | dev | not started | |
| 2: the owner's window: blades or fine | human | not started | |
| 3: the picked arm made whole | dev | not started | |
| 4: wind | dev | not started | |
| 5: variety, flowers, rich forms | dev | not started | |
| 6: the owner's window | human | not started | |
| 7: the picks as tests | dev | not started | |

### Notes

### Close triggers

## Followups

- Folded for the spike amendment (2026-12-19): cut the plan at its spike (build and judge arm A 10 cm blades before
  building arm B 5 cm fine grid, owner answer 6a), and check near grass-slope contour dot rings and low-sun slope moire
  at the `--spawn meadow` baseline pose.
- The ADR at the Phase 2 verdict (the fine layer, or a passable class).
- Fire as fine cosmetic voxels (the backlog's "Flames made of real voxels") if arm B wins.
