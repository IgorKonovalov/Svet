# 0115: Vegetation forms: clumps, vines and flowers as world voxels, with a rich form of sub-voxel leaves and strands on their faces

> **Status:** draft (2026-11-28), awaits the owner's approval
> **Fable second pass 2026-12-01 (architect):** the draft of 2026-11-28 (Opus) reviewed against
> main `d2900926`, the `plan-0081` branch's readings log and the review notes of 76e35989
> (handled: `scatter` renamed `sprinkle`; the line against Plan 0116 drawn and Phase 2 cut to
> the attached forms; the rich form's cost re-derived from Plan 0081's brief 3f' bar 5; the
> cross-reference to 0116). Changed besides: the blob is dense by construction (no `fill`:
> hash thinning is the sparkle's cause), the rich form is **held** because Plan 0081 is parked
> and its element path is not on main, the coarse answer (the backlog's "Vegetation and
> overgrowth in the far field") is stated, and the wall times and tests' places follow the
> tree.
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md), the target look
> **Related ADRs:** [ADR-0090](../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (the two forms), [ADR-0063](../adrs/0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md)
> (the detail layer the held rich form would add element kinds to),
> [ADR-0091](../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (the scatter that places the free-standing forms, and their far copies),
> [ADR-0028](../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the far field the coarse answer serves)
> **Source:** the owner, 2026-11-28: the target look's "foliage as dense clumps of small
> voxels, not blades", and after Plan 0081's brief 3d window: "besides grass we should have
> some other forms of vegetation - lians, grass with flowers etc etc" (the backlog's "More
> vegetation forms than grass blades"). Taller grass is **not** this plan's: Plan 0081 was
> parked 2026-11-29 and the backlog's "Tall grass, wind and variety" entry owns it, including
> "tall growth as voxels", which this plan's builders make possible but do not design.
> **Starts after:** Phases 1 and 2 (world side, headless) after Plan 0113 Phase 3 merges (its
> anchors), on the world lane; Phase 3 is headless readings under the GPU lock; Phase 4 is
> flown with Plan 0114's Phase 7; Phase 5 follows it. **Phase 6, the rich form, is held:** it
> builds on the detail layer's element path, which is on the unmerged, parked `plan-0081`
> branch; it starts when that path is on main through Plan 0081's successor (the backlog's
> tall-grass plan), after Plan 0112 (the Rich profile) and, by ADR-0090's order, after Plan
> 0034. Owner question 2 below asks whether it stays here or moves to that successor.

## TL;DR

Vegetation in two forms. **The floor form is world voxels:** `svet-world` gains seeded shape
builders that make prefabs (a blob: a noise-perturbed ellipsoid, solid throughout, so it shows
no pixel-sized holes; a strand: a hanging chain one voxel wide with a seeded drift; a sprinkle:
single voxels over a footprint, for flowers), which Plan 0113's anchors (attached: vines under
lips, tufts on moss) and Plan 0116's scatter (free-standing: clumps, flower patches) put in the
world. They are dug, collided with and heard like any voxel, and cost no frame time beyond the
march. **The rich form adds drawn detail on those voxels' faces** through the detail layer:
two element kinds, `Leaf` (small tilted discs on the faces of a foliage row) and `Hang` (thin
strands below the down faces of a vine row), applied by the Rich profile only; it is held until
the layer's element path is on main. The first thing seen is a CPU test that the blob builder's
output is one solid piece inside its ellipsoid, then vines under the hills' tunnel mouth in
the fly-through.

## Context & problem

- The target look's greenery is dense clumps of small voxels. Our trees are canopies thinned
  by a hash (`trees.rs`, `--leaf-fill`), which sparkle and wobble in motion under jitter (the
  backlog's "Sunlit tree crowns sparkle in motion" and the wobble work, Plans 0095 and 0104);
  the reading names the hash-thinned volume as the structural cause.
- Plan 0081 drew blades, caps and pebbles on faces; it is parked, nothing draws on a vine's
  underside, and nothing makes volume.
- Floor budget (`docs/nfr.md` section 2): the hit line is met by the march alone (0081's 2b
  reading), so a floor form must not add a pass; world voxels add none.
- ADR-0028's far field: a form that exists only in full-detail chunks is invisible at 1 km.

## Decision

The floor form is geometry in the world, built by generic seeded shape builders in
`svet-world` (`prefab::build`; no plant names in the engine: they are blob, strand and
sprinkle, and the consumer gives them materials). **A blob is solid throughout:** the voxel
set is `sum_k (p_k * R / r_k)^2 <= R^2 * (256 + n(p)) / 256` in `i64`, with `n` a `ValueNoise`
sample scaled to `[-roughness, roughness]`, so the surface moves by at most `roughness / 256`
of each radius and the interior has no hole by construction. Fill is not a parameter: the
trees' hash thinning is the fault this plan removes. Who places a form follows the line drawn
with Plan 0116: **attached** growth (a predicate at the attachment voxel, within Plan 0113's
reach) is an anchor; **free-standing** growth (open ground, needs spacing and far copies) is
the scatter. The rich form is render-side, two element kinds in the detail layer's style
table, held. We rejected **the detail layer alone** (foliage as elements on grass faces: no
volume, no silhouette at a distance, and nothing at Floor if the layer's cost keeps it off
there), **entities with a fine grain** for foliage (ADR-0078's grain finer than a world voxel:
an entity per clump would not scale to a canyon of them), **denser world foliage on the rich
profile** (ADR-0090 rule 1), and **a hash-thinned blob with a fill parameter** (the sparkle).

**The coarse answer** (the backlog's gap 1). A strand has none by arithmetic: one voxel wide,
it fills 1 of a level-1 cell's 8 children, under any `MipRule`'s keep (`Half` keeps at 4 of 8),
so it vanishes at every clip level, as a 1.6 m vine should at 100 m. Anchored tufts have none
(Plan 0113's rule). Blobs and sprinkle patches placed by the scatter get far copies from their
own mips, Plan 0116 Phase 5. Nothing here adds a coarse path.

## Implementation phases

### Phase 1: The shape builders (walking skeleton)
- **Owner skill:** dev
- **What:** `prefab::build::blob(seed, radii: [u32; 3], roughness: u8, material) -> Prefab`,
  `prefab::build::strand(seed, length: u32, drift: u8, material) -> Prefab` (drift: at most
  one horizontal step in every `drift` voxels; 0 is a plumb line),
  `prefab::build::sprinkle(seed, extent: [u32; 2], count: u32, material) -> Prefab` (a
  prefab of height 1 with `count` masked voxels at distinct columns). All integer; the noise
  is `ValueNoise`.
- **Files touched:** new `crates/svet-world/src/prefab/build.rs` (`prefab.rs` is at 839 of
  1200 lines), `crates/svet-world/src/lib.rs`, new `crates/svet-world/tests/prefab_build.rs`.
- **Done when:**
  1. `a_blob_is_one_solid_piece` (CPU, under 1 s): for 64 seeds at radii (12, 12, 8) and
     roughness 64 (a quarter of each radius: 3, 3, 2 voxels), the blob is 6-connected; every
     voxel of the ellipsoid with radii (9, 9, 6) is solid; no voxel outside the ellipsoid with
     radii (15, 15, 10) is solid; and the voxel count lies within 0.5x and 1.5x the ellipsoid's
     volume, 4/3 x pi x 12 x 12 x 8 = 4826 voxels.
  2. `a_strand_hangs_connected` (CPU, under 1 s): for 64 seeds, length 30 and drift 3, the
     strand has 30 voxels, is 6-connected, no voxel is higher than the one before it, and the
     lowest voxel is at least 20 below the top (at most 10 horizontal steps).
  3. `a_sprinkle_has_its_count` (CPU, under 1 s): extent (16, 16), count 40, 64 seeds: exactly
     40 masked voxels, at 40 distinct columns, all at `z = 0`.
  4. Builders are pure: equal seeds give equal prefab ids (`Prefab::id`); a fixed vector of
     three ids (one per builder) at seed 1 holds on both CI arms (under 1 s).

### Phase 2: Vines under lips through the overgrowth pass
- **Owner skill:** dev
- **What:** an anchor rule in the fly-through's outdoor source: where `lip` holds on the
  tunnel mouth's overhang and on terrace risers of at least 3 voxels, a strand of length
  `min(16, drop)` hangs (reach 16; longer vines are Plan 0113's followup); the blob and
  sprinkle prefabs are registered as items for Plan 0116's scatter (its Phase 1's item
  tables take any `Arc<Prefab>`), not placed here. Plan 0114 Phase 5 takes the same rule for
  the ruins.
- **Files touched:** `apps/flythrough/src/outdoor.rs` (314 lines) or a new
  `apps/flythrough/src/outdoor/vines.rs`, `apps/flythrough/tests/outdoor.rs`,
  `apps/flythrough/tests/determinism.rs` (`OUTDOOR_HASH` re-pinned once, disclosed).
- **Done when:** `decorate::order_check` over the hills' 4 x 4 x 2 chunks around `MOUTH` is
  `Ok` (CPU, about 2 s); `every_vine_hangs_from_a_lip` (CPU, under 2 s): each strand's top
  voxel is adjacent to a voxel where `lip` holds and no strand voxel is solid in the inner
  source, zero exceptions; a reading of generation time and mirror bytes with and without the
  vines (RTX host).

### Phase 3: The floor form's stillness (exploration)
- **Owner skill:** dev
- **What:** readings, no new mechanism. Blobs at roughness 0, 32 and 64, and a control arm
  built the trees' way (interior thinned by a hash at keep 1 of 2, the known sparkle),
  stamped on the hills and on Plan 0114's ledges if merged, read on Plan 0104's eye-anchored
  rig (`apps/flythrough/tests/gpu_wobble.rs`'s rig as a reading, not a test) and on Plan
  0090's pop counter if merged: pixels changing per frame on a slow pan, against the bare
  terrain and the classic tree crowns.
- **Files touched:** `docs/plans/logs/0115.md`, the reading's `mod reading` in the rig's
  file.
- **Done when:** the readings log holds the table for both adapters (RTX at Floor, RENOIR at
  Portable), names the roughness with the fewest changing pixels, and states the control
  arm's figure beside it (the claim "dense is stiller than thinned" is read, not assumed).

### Phase 4: The owner's window (with Plan 0114's Phase 7)
- **Owner skill:** human
- **What:** the owner flies the ruins (or the hills) at Floor: picks the blob roughness and
  radii, the vine length and drift, the flower patch density.
- **Done when:** the picks are in the readings log.

### Phase 5: The picks as tests, and the cost per profile
- **Owner skill:** dev
- **What:** defaults; a golden `vegetation_floor.png` on lavapipe (SSIM floor 0.98) of a
  named hills pose with vines and the scatter's clumps; the cost per profile table in
  `docs/nfr/02-frame-budget.md`, with Rich reading "the floor form" until Phase 6 lands.
- **Files touched:** `apps/flythrough/tests/gpu_outdoor_golden.rs` (or a new
  `gpu_vegetation.rs` if its file nears its cap), `docs/nfr/02-frame-budget.md`.
- **Done when:** the golden passes (`gpu_outdoor_golden`, about 6 s on lavapipe); the table
  names the form per profile on both adapters with the march's delta against the bare hills.

### Phase 6: The rich form, `Leaf` and `Hang` (held: after the detail layer's element path is on main)
- **Owner skill:** dev
- **What:** two element kinds in the detail layer's style table, a style row each for the
  foliage and vine rows, faded with its band and swayed by its wind; `Profile::RICH_FIELDS`
  (Plan 0112) gains their switch. **Cost, re-derived from Plan 0081's readings log, brief 3f'
  bar 5 (RTX, Floor, 1080p):** the layer on top faces alone read 0.97 to 1.25 ms over off
  outside; listing side faces (the foot run) raised it to +1.44 and +1.60, and at the owner's
  pose from +0.92 to +2.03, so side faces cost 0.5 to 1.1 ms on a scene whose side faces are
  terrace risers. `Leaf` runs on **every** face of every clump in view, so its share is of
  the order of 2 to 3 ms at Rich, not the 1.0 to 2.5 the first draft guessed; against Plan
  0112's Rich forms line of 6.0 ms that is a third to a half, beside Plan 0034's traced
  reflection and Plan 0035's clouds. A guess anchored to those readings until Phase 6 reads
  its own.
- **Files touched:** the detail layer's shader and style table as its successor plan lands
  them, `crates/svet-render/src/settings.rs`, its tests, the successor's `gpu_detail`
  binary.
- **Done when:**
  1. CPU: the style table round-trips both kinds; Plan 0112's
     `the_rich_profile_differs_from_floor_only_in_its_listed_fields` holds with them listed.
  2. A probe test (GPU, about 3 s on lavapipe): a `Hang` element's lowest point at wind 0 is
     its row's length below the face, within one 32nd of a voxel.
  3. Readings: cost at Rich on the RTX on the hills and the ruins; stillness at wind 0 on the
     layer's rig; a golden `vegetation_rich.png` on lavapipe (SSIM floor 0.98) after its own
     window pass, and the cost table's Rich row replaced by the reading.

## Budgets

| profile | form | projection (a guess) | how the close measures it |
|---|---|---|---|
| Portable, Floor | world voxels only | frame: the march's change from more surfaces, under 0.3 ms RTX; RAM and mirror: read | Phase 3 and 5 readings |
| Rich | the floor form until Phase 6; then + `Leaf` and `Hang` | 2 to 3 ms RTX, re-derived above; inside the 6.0 ms Rich forms line (Plan 0112) with 3 to 4 ms left for the other look plans | Phase 6, RTX |
| Section 5, generation | strands through anchors | within Plan 0113's 2x at `H = 8` | Phase 2 reading |

## Risks & open questions

- **Blobs can still shimmer** at the silhouette under FSR 2; Phase 3 measures it before any
  rich form is built, and roughness and radii are the levers.
- **Owner question 1 (the stillness arm):** if Phase 3 reads the dense blob no stiller than the
  thinned control, the sparkle's cause is not the interior and the wobble work (Plan 0104's
  log) is where to look; the plan stops at Phase 3 for an architect amendment then.
- **Owner question 2 (the rich form's home).** Options: (a) **move Phase 6 to Plan 0081's
  successor** (the backlog's tall-grass plan), which owns the element path, its cost and its
  window; this plan closes at Phase 5 as the floor form, with the cost table's Rich row
  saying so (**recommended**: one plan owns the layer, and this plan stays headless on the
  world lane); (b) keep Phase 6 here, held, and leave the plan open across the look track.
- **The far field:** blobs are seen at 1 km only through Plan 0116's far copies; if its Phase 5
  slips behind this plan's close, the hills' clumps vanish at the first clip level until it
  lands (a known gap, named in the log, not a defect of this plan).

## What this plan does NOT do

- No trees: their growth system, roots, logs and the spaced placement of anything
  free-standing are [Plan 0116](0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)'s;
  its grower calls this plan's `blob` at the branch tips.
- No taller grass and no wind: the backlog's "Tall grass, wind and variety" plan (Plan 0081
  parked), and Plan 0036's wind when it lands.
- No vine longer than Plan 0113's reach (its followup).
- No foliage physics or interaction.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0115.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the shape builders | dev | not started | |
| 2: vines under lips through the overgrowth pass | dev | not started | |
| 3: the floor form's stillness | dev | not started | |
| 4: the owner's window | human | not started | |
| 5: the picks as tests, the cost per profile | dev | not started | |
| 6: the rich form, `Leaf` and `Hang` (held) | dev | not started | |

### Notes

### Close triggers

## Followups
