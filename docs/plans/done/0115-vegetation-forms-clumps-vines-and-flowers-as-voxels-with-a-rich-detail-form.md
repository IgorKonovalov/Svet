# 0115: Vegetation forms: clumps, vines and flowers as world voxels, with a rich form of sub-voxel leaves and strands on their faces

> **Status:** done 2026-12-08: the floor form ships as world voxels and every done-when holds;
> the vines stay off by default over their generation cost (leftovers in `docs/backlog.md`)
> **Fable second pass 2026-12-01 (architect):** the draft of 2026-11-28 (Opus) reviewed against
> main `d2900926`, the `plan-0081` branch's readings log and the review notes of 76e35989
> (handled: `scatter` renamed `sprinkle`; the line against Plan 0116 drawn and Phase 2 cut to
> the attached forms; the rich form's cost re-derived from Plan 0081's brief 3f' bar 5; the
> cross-reference to 0116). Changed besides: the blob is dense by construction (no `fill`:
> hash thinning is the sparkle's cause), the rich form was held because Plan 0081 is parked (moved out, owner 2026-12-01)
> and its element path is not on main, the coarse answer (the backlog's "Vegetation and
> overgrowth in the far field") is stated, and the wall times and tests' places follow the
> tree.
> **Created:** 2026-11-28
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look
> **Related ADRs:** [ADR-0090](../../adrs/0090-every-look-feature-has-a-floor-form-and-a-rich-form-and-a-rich-profile-holds-its-own-budget-on-a-named-card.md)
> (the two forms), [ADR-0063](../../adrs/0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md)
> (the detail layer the moved rich form adds element kinds to),
> [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)
> (the scatter that places the free-standing forms, and their far copies),
> [ADR-0028](../../adrs/0028-far-field-as-a-clipmap-of-source-generated-coarse-chunks.md)
> (the far field the coarse answer serves)
> **Source:** the owner, 2026-11-28: the target look's "foliage as dense clumps of small
> voxels, not blades", and after Plan 0081's brief 3d window: "besides grass we should have
> some other forms of vegetation - lians, grass with flowers etc etc" (the backlog's "More
> vegetation forms than grass blades"). Taller grass is **not** this plan's: Plan 0081 was
> parked 2026-11-29 and the backlog's "Tall grass, wind and variety" entry owns it, including
> "tall growth as voxels", which this plan's builders make possible but do not design.
> **Starts after:** Phases 1 and 2 (world side, headless) after Plan 0113 Phase 3 merges (its
> anchors), on the world lane; Phase 3 is headless readings under the GPU lock; Phase 4 is
> flown with Plan 0114's Phase 7; Phase 5 follows it. **Phase 6, the rich form, moved to Plan
> 0081's successor (owner, 2026-12-01):** it builds on the detail layer's element path, which is on the unmerged, parked `plan-0081`
> branch; it starts when that path is on main through Plan 0081's successor (the backlog's
> tall-grass plan), after Plan 0112 (the Rich profile) and, by ADR-0090's order, after Plan
> 0034.

## TL;DR

Vegetation in two forms. **The floor form is world voxels:** `svet-world` gains seeded shape
builders that make prefabs (a blob: a noise-perturbed ellipsoid, solid throughout, so it shows
no pixel-sized holes; a strand: a hanging chain one voxel wide with a seeded drift; a sprinkle:
single voxels over a footprint, for flowers), which Plan 0113's anchors (attached: vines under
lips, tufts on moss) and Plan 0116's scatter (free-standing: clumps, flower patches) put in the
world. They are dug, collided with and heard like any voxel, and cost no frame time beyond the
march. **The rich form adds drawn detail on those voxels' faces** through the detail layer:
two element kinds, `Leaf` (small tilted discs on the faces of a foliage row) and `Hang` (thin
strands below the down faces of a vine row), applied by the Rich profile only; it moves to Plan 0081's successor,
which puts the layer's element path on main. The first thing seen is a CPU test that the blob builder's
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
table, moved to Plan 0081's successor. We rejected **the detail layer alone** (foliage as elements on grass faces: no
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

### Phase 4b: The anchors sought from their sites
- **Owner skill:** dev
- **What:** `Decoration` gains a declared site, none by default: the offsets from an anchor to
  the voxels that can witness it, a small read box and a `site` test. The pass tests sites
  tile by tile on that box and calls `anchors` only where a holding site names an anchor.
  `Vines` declares the hanging point.
- **The contract:** `anchors(v)` is `Some` only if `site` holds at `v + o` for some declared
  offset `o`; a site's read box at `v + o` lies inside `READS` at `v` (checked at compile time,
  so the inner box does not grow); `skips` covers the site test too. For each holding site the
  pass calls `anchors` once at every `site - o` inside the anchor region, each anchor once.
  `anchors` stays the one answer, so the output is the every-voxel search's, which stays for
  a rule without a site and behind `without_sites()` as the oracle. `Vines`: offsets
  `Vines::top(h)` for every length; the site reads `[-1, -1, -2]..[1, 1, 1]` and holds where
  `T` and the two voxels under it are air, the hash at `T` passes `VINE_ODDS` and a side of
  `T` is a top lip of grass or soil. Removes nothing; adds no flag or setting.
- **Files touched:** `crates/svet-world/src/decorate/mod.rs` (1081 of 1200 lines: the site
  search in a new `decorate/sites.rs`), `crates/svet-world/tests/decorate.rs`,
  `apps/flythrough/src/outdoor/vines.rs`, `apps/flythrough/tests/outdoor.rs`,
  `apps/flythrough/examples/decor_cost.rs` (a `sites` arm beside the every-voxel one),
  `docs/consumer-guide.md` where it quotes the trait.
- **Done when:**
  1. `sites_find_every_anchor` (`svet-world`, CPU, under 1 s): a test rule that hangs a prefab
     under a marker, over a seeded field, gives byte-equal chunks and an equal `anchors` count
     with its site and under `without_sites()`.
  2. `the_sites_change_no_vine` (`flythrough`, CPU, about 3 s): over the 4 x 4 x 2 chunks
     around `MOUTH` every chunk hashes the same with the sites and without them, and the
     vines' anchors are equal in number. `OUTDOOR_HASH` and the decoration vectors are not
     re-pinned; `the_vines_are_the_same_in_any_chunk_order` stays `Ok`.
  3. Counts (exact, a property): on `decor_cost`'s surface scene `anchor_calls` is at most
     14 times the holding sites and under 1 % of the every-voxel search's 12 308 460; the
     site tiles searched, site tests and calls of both scenes are in the log.
  4. Time (noisy, a ratio): `decor_cost time`, the two arms interleaved chunk by chunk,
     "anchors and stamp" with sites at most 0.33x the every-voxel arm on the surface scene
     and 0.5x on the mouth (a guess: 0.1 to 0.2x, 17 ms to 2 to 3 ms; the every-voxel arm's
     two runs differ by 2 %). The whole vined chunk is logged beside it, no bar (a guess:
     about 22 ms surface, 29 ms mouth; the hills' halo is what is left).
- **Order:** independent of Phase 4 (the voxels are the same); it runs beside the window or
  after it, and before Phase 5's cost table. The default flip keeps its own bar (the
  2026-12-03 amendment).

### Phase 5: The picks as tests, and the cost per profile
- **Owner skill:** dev
- **What:** defaults; a golden `vegetation_floor.png` on lavapipe (SSIM floor 0.98) of a
  named hills pose with vines and the scatter's clumps; the cost per profile table in
  `docs/nfr/02-frame-budget.md`, with Rich reading "the floor form" until Plan 0081's successor adds it.
- **Files touched:** `apps/flythrough/tests/gpu_outdoor_golden.rs` (or a new
  `gpu_vegetation.rs` if its file nears its cap), `docs/nfr/02-frame-budget.md`.
- **Done when:** the golden passes (`gpu_outdoor_golden`, about 6 s on lavapipe); the table
  names the form per profile on both adapters with the march's delta against the bare hills.

### Phase 6: moved to Plan 0081's successor (owner, 2026-12-01)

The rich form (`Leaf` and `Hang` on the foliage and vine rows' faces, about 2 to 3 ms at Rich
on the RTX, re-derived from Plan 0081's brief 3f' bar 5) belongs to the plan that puts the
detail layer's element path on main: the backlog's "Tall grass, wind and variety" entry, which
held this phase's text; drafted 2026-12-03 as Plan 0127 (Phase 5 there, in the form its spike picks). This plan closes at Phase 5 as the floor form.

### Amended 2026-12-01 (owner): the decoration pass's cost is fixed in the engine before Phase 3

Phase 2 reads a vined chunk at 10.7 to 11.2x the bare chunk (231 to 235 ms against 21 ms,
loaded): vines reach 16 and anchor 16, a 32-voxel margin, a hills halo of about 8x the chunk's
voxels, and the halo alone is 7x. `order_check` around `MOUTH` reads 17.9 to 21.5 s against
about 2 s (soak-marked), `every_vine_hangs_from_a_lip` 3.2 s against under 2 s, and the vined
residency run did not reach idle in 20 minutes against 82.1 s bare
([readings log](../logs/0115.md), Phase 2). The owner picked the engine fix over shorter vines or
accepting the reading: a plan on the decoration pass's own cost (`docs/backlog.md`, "The
decoration pass's own cost") lands first. This plan resumes at Phase 3 after it merges, and
its first step re-reads Phase 2's two time bars, the generation ratio and the vined residency
to idle on that engine; `order_check` leaves the soak mark when it reads under 10 s.

## Budgets

| profile | form | projection (a guess) | how the close measures it |
|---|---|---|---|
| Portable, Floor | world voxels only | frame: the march's change from more surfaces, under 0.3 ms RTX; RAM and mirror: read | Phase 3 and 5 readings |
| Rich | the floor form; `Leaf` and `Hang` move to Plan 0081's successor (2 to 3 ms RTX, re-derived from 0081's readings) | as Floor here | Phase 5 reading |
| Section 5, generation | strands through anchors | within Plan 0113's 2x at `H = 8` | Phase 2 reading |

## Risks & open questions

- **Blobs can still shimmer** at the silhouette under FSR 2; Phase 3 measures it before any
  rich form is built, and roughness and radii are the levers.
- **Owner question 1 (the stillness arm):** if Phase 3 reads the dense blob no stiller than the
  thinned control, the sparkle's cause is not the interior and the wobble work (Plan 0104's
  log) is where to look; the plan stops at Phase 3 for an architect amendment then.
- **Owner question 2 (the rich form's home), answered 2026-12-01:** (a), Phase 6 moves to Plan
  0081's successor; this plan closes at Phase 5.
- **The far field:** blobs are seen at 1 km only through Plan 0116's far copies; if its Phase 5
  slips behind this plan's close, the hills' clumps vanish at the first clip level until it
  lands (a known gap, named in the log, not a defect of this plan).

## What this plan does NOT do

- No trees: their growth system, roots, logs and the spaced placement of anything
  free-standing are [Plan 0116](../0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)'s;
  its grower calls this plan's `blob` at the branch tips.
- No taller grass and no wind: the backlog's "Tall grass, wind and variety" plan (Plan 0081
  parked), and Plan 0036's wind when it lands.
- No vine longer than Plan 0113's reach (its followup).
- No foliage physics or interaction.

## Amendments

| date | who | phase | what |
|---|---|---|---|
| 2026-12-08 | architect, taken on the recommendation, orchestrator | 4b (new) | The vines' anchor search (17 ms of a 37 ms vined surface chunk, 12.3 M calls for 0 anchors) is sought from declared sites; same voxels, no bar loosened, no scope change. Reasoning in the [readings log](../logs/0115.md). |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to [`docs/plans/logs/0115.md`](../logs/0115.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the shape builders | dev | done; deviation: `prefab.rs` gains `pub mod build;` and `lib.rs` makes `prefab` public, for the `prefab::build` path | 02a9024d |
| 2: vines under lips through the overgrowth pass | dev | done; deviations: `setup.rs` streams the hills and the forest through `vined`; vines use the `LEAF` row; lips of grass or soil only, the top lip of a face; `items()` holds the blob and sprinkle (no 0116 table yet); `order_check` test 18 to 22 s (plan about 2 s), marked soak; the lip test 3.2 s (bar under 2 s); the vined residency reading stopped at 20 min | 09f63bf1 |
| 3: the floor form's stillness | dev | done (exploration readings); deviation: the reading is a new file `gpu_wobble/vegetation.rs` beside `planted.rs`, registered in `gpu_wobble.rs`, not a block in the rig's file; Plan 0114's ledges and Plan 0090's pop counter not merged, not read; the Portable arm sets no light cap (no test setter, no lamps in the scene) | committed with this row |
| 4: the owner's window | human | done (2026-12-08): vines drift 3 to 2 ("more drift"; the relayed 5 was a relay error, orchestrator), length as is; clumps and patches as is; blob roughness 0, radii as is; the runner's step-3 viewer did not open (readings log) | ff983896, picks 7ce695d8 and d460f960 |
| 5: the picks as tests, the cost per profile | dev | done; readings loaded (indicative): `vegetation_floor_golden` 7.3 to 10.9 s on lavapipe at load 14 to 34 (plan about 6 s, under the 10 s line alone); Rich read on the woods-and-vines arm only; Portable on the RENOIR only, Floor and Rich on the RTX only | e4c3d4f3 (wip cfa71c24) |
| 4b: the anchors sought from their sites | dev | done; deviations: `PassCount`'s `anchor_tiles_*` count the site region's tiles under a site; `docs/consumer-guide.md` does not quote the trait, not touched | 9f847645 |

### Notes

- Phase 3 lane question 1 (2026-12-08, taken (a) on the recommendation by the orchestrator): the fly-through has no key for the clump's roughness or radii; Phase 4 judges the roughness from the Phase 3 reading's stills and figures, and the size, the vines and the patches in the fly-through. No new key.
- Phase 3 lane question 2 (2026-12-08): the vines' anchor search is now the dominant cost of a vined chunk after Plan 0135 (readings log, Phase 3); routed to an architect reading, not acted on in this lane.

- Phase 5 owner question 1 (2026-12-08, taken (a) on the recommendation): `cargo deny check` fails on newly published serde_json advisories (RUSTSEC-2026-0649, -0650, -0659; main fails the same); the update to 1.0.157 or later lands on main through a separate chore, not in this lane.
- Phase 5 owner question 2 (2026-12-08, taken (a) on the recommendation): `vegetation_floor_golden` stays in the gate tier; it read 7.3 and 8.9 s alone and 10.9 s at load 34 against the plan's about 6 s and the 10 s soak line, and the close review's gate run decides.
- Phase 5 deviations: Rich read on the woods-and-vines arm only; Portable on the RENOIR only, Floor and Rich on the RTX only; every cost reading loaded (indicative). The RTX deltas lie inside the bare arm's spread, so the Budgets row's "under 0.3 ms RTX" is neither shown met nor missed.
- The tip check ran no full gpu tier (the dev skill's Step 4 dropped it on 2026-12-08); four of its five parts passed before the change (readings log, "The tip check").

### Close triggers

- **What shipped:** the shape builders `prefab::build` (blob, sprinkle) in svet-world (Phase 1); vines under lips through the overgrowth pass, a fly-through setting `--vines`, off by default (Phase 2 and the 2026-12-03 amendment); the floor form's stillness reading `gpu_wobble/vegetation.rs` (Phase 3); a rule's anchors sought from its declared sites (`Decoration::site`, Phase 4b); the owner's picks as defaults, vine drift 2 and clump roughness 0 (Phase 4); `vegetation_floor_golden` and the cost per profile in `docs/nfr/02-frame-budget.md` (Phase 5).
- **Public API changed:** svet-world: `prefab` public with `prefab::build` (Phase 1); `Decoration::site` (a default method), `Reads::holds_sites`, `without_sites`, `PassCount::sites` and `site_tests` (Phase 4b). Since main's merge base e219cbe1: 12 code files, +870 / -62 lines (`git diff --stat main...HEAD -- crates apps`).
- **Budget readings:** the hit pass's delta against the bare hills, `gpu:hit` p50, loaded: RADV RENOIR Portable 1280x720 vines +0.105 / +0.106 ms, woods +0.306 / +0.321, both +0.410 / +0.452 (march GPU +0.42 / +0.73); RTX 3080 Laptop Floor 1920x1080 vines +0.437 / -0.117, woods -0.007 / -0.057, both -0.102 / -0.057; Rich both -0.119 / +0.182. `vegetation_floor_golden` on lavapipe 7.3, 8.9 and 10.9 s (load 14 to 34). Generation and wall-time readings of Phases 2, 3 and 4b are in the readings log.
- **Gate at the tip (`e4c3d4f3`):** `cargo build` 0; `cargo nextest run --workspace --profile quick` 1575 passed, 54 skipped; workspace clippy with `flythrough/wasm,flythrough/profiler` 0; `cargo fmt --all --check` 0; `cargo test --workspace --doc` all ok; `node scripts/ci-cheap.mjs` 20/20; `cargo deny check` advisories failed (serde_json, as on main; Notes); `lane-check.sh 4 6G gpu_outdoor_golden` 5 passed, 5 skipped, exit 0. The gate tier and sole run are the close review's.
- **Outstanding `human` phases:** none.

## Followups

## Amended 2026-12-03 (orchestrator, from an architect reading; the owner can reopen): the vines off by default until a wall-time bar

Plan 0122's close review found the default outdoor start about 190x slower after a source
switch (`gpu_loading::a_source_switch_shows_the_loading_frames_before_the_new_world`: 5 loading
frames on main, about 940 at 09f63bf1, this plan's Phase 2 commit that streams the hills and the
forest through `vined(...)`). Plan 0121 Phases 1 to 5 bring it to about 135; the wait is the
light reach's ball of about 1 000 full chunks times the vined chunk's cost (10.6x a bare chunk
on the surface, the anchor search dominating), and every LOD-only chunk runs the vined pass too.
The readings are in `docs/plans/logs/0122.md` ("Close review fix pass") and `docs/plans/logs/0121.md`.

- **The vines become a setting, off by default:** `--vines on|off` on the fly-through, shown in
  the streaming banner, landed on `plan-0121` before its merge (the vectors and tests that build
  `vined()` directly are unchanged). With them off the switch count reads 5 at every point.
- **The default flips back on** only against a wall-time bar on the switched pre-roll (the
  `pre-roll: ... ms of steps` line, not the step count), read once the cheaper paths exist: LOD-only
  chunks answered undecorated (a `WorldSource` LOD hook, ADR owed) and the reach streamed first
  (Plan 0124, ADR-0104). Both are routed to Plan 0124. The anchor search's own cost stays with
  this plan's vine work.
