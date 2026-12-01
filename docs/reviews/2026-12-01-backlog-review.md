# Backlog review, 2026-12-01: what is ripe, what is stale, and the clean-up applied

> **Written:** 2026-12-01, after the review chore merged (`98929a8c`), as the owner asked. It
> reviews [`docs/backlog.md`](../backlog.md) at `3085d362` and **applies the mechanical part**
> in the same commit: stale entries deleted, duplicates merged, bodies tightened, the file
> re-sectioned by kind. The previous review is
> [`2026-11-22-backlog-review.md`](2026-11-22-backlog-review.md); its owner answers of 2026-11-22
> are honoured here (`own` removed, the pipeline cache planned and parked, two lavapipe threads,
> the raster pass left open, the walk-speed spike dropped).
> **Read in full:** the backlog, the plans README, the roadmap's milestone headings. Verified by
> grep where a fact decided an entry's fate (named below). No cargo run.
> **Size:** 2165 lines and 42 035 words before; 1737 lines and 19 839 words after (the old file
> held paragraphs as single lines, so words are the truer measure). 195 entries before, 141 after.

**Verdict:** the backlog is sound as a record and bad as a tool: a third of its entries were done,
taken by a closed plan or made moot, "Next up" was a history of the last three weeks, and the
owner's current goals (the ruins look, performance, the profiler and inspector) had their ripe
items scattered under four headings; the file is now sectioned by kind with "Next up" holding only
what is ripe, and six owner decisions would unblock the rest.

## By group (after the pass)

| Section | Entries | What it holds |
|---|---|---|
| Next up | 11 | the spider's fix, the README's image follow-ups, Plan 0090's amendment, two soak readings, six small chores |
| Look and light | 33 | the castle, tall grass, the far trees and crowns, the dig's look, the sun's term, the Crystal Islands levers (four now pointers to Plan 0112), canopy shadow, light shafts, light grid |
| Performance and the frame | 23 | the landing fade, the bake thread's feed, start-up, the beam prepass, the shader toolchain spike, mirror pressure, small residencies |
| World, streaming and structures | 14 | chunk-scale dynamics, terrain rules, prefabs shared, foundations, `.vox` import, edit algebra, saves, fan-in, hot-reload |
| Entities | 8 | the spider's tick, pathfinding, hundreds of entities, jelly, damage, placement extras |
| Tooling, tests and process | 23 | the gate's wall time (one entry from four), WARP, lavapipe, repeatability on the RTX, Windows brightness, debug lines, per-job tracking, docs |
| Close-review leftovers, by plan | 17 | Plans 0111, 0109, 0108, 0107, 0105, 0100, 0101, 0099, 0098, 0097, 0096, 0094, 0083, 0044, 0106, 0102, 0089 |
| Ideas from another voxel engine | 5 | the hybrid far field, inspector rows, bloom, photo mode, cards (its world and tooling ideas moved to their kinds) |
| Later apps | 7 | the menu's future, designer authoring, the editor, placing, web, a second consumer, mobile |

Net or CI chores: none of their own; the CI items sit in Tooling (WARP, lavapipe's pinned build,
the two tests that skip silently). M9 has one pointer, in Plan 0089's followups (the byte-level
channel seam).

## Ripe, ranked by value to the owner's goals

The look (overgrown ruins in canyons), performance, usability (profiler, inspector, HUD).

1. **The far field's direction, before Plan 0033's render half** (look and perf). The owner agreed
   the hybrid (far mips rasterized as meshes, the march starting at the near band) on 2026-11-20
   and left the raster pass open until Plan 0033's re-read; Plan 0033 as approved marches the
   clipmap, says "no raster stand-in in this plan" and sits next after Plan 0112 on the look
   track. Three entries hang on it: "A hybrid far field", "A beam prepass" (its rasterized-boxes
   arm), "Distant trees that do not wobble". **Route:** an architect amendment to Plan 0033 with a
   spike brief (both arms on both adapters, the forest and the hall) and ADR-0028 revised either
   way; the "black band" and "mip by majority" entries join its render half. Owner question 1.
2. **The wandering spider, then the README's `walkers` loop** (product feel; the owner asked
   2026-11-27). **Route:** a dev chore (a distance-per-second test, the fix, the re-shoot).
3. **The README's image follow-ups** (product feel): the `dig` loop now that Plan 0105 is in main,
   `--pre-roll-stepped` on the entries, the `unjudged` entries read again. **Route:** one chore;
   it also tests the repeatability entry's fix for free.
4. **Bloom** (look; the owner asked 2026-11-29 after iolite). **Route:** a small plan of its own
   right after Plan 0112, paired with the castle's stained glass. Owner question 3.
5. **The castle rebuild** (look; the owner's brief of 2026-11-29). **Route:** a new plan once
   Plan 0114's Phases 1 and 2 give it a place under the sun. Owner question 2.
6. **Plan 0090's stamp scene** (stability). **Route:** the owed architect amendment before its
   lane (after 0092).
7. **The landing fade as a shader fade** (perf: 89 % of the bake thread's applied bytes on a
   streamed scene with sky). Plan 0117 reads the stage and leaves the lever here. **Route:** a
   small plan with its ADR after Plan 0117's reading.
8. **Per-job tracking and world-space debug lines** (usability; both left to the backlog by Plan
   0091). **Route:** one small M7 plan after Plan 0091 merges, beside Plan 0118.
9. **Prefabs shared across placements** (two copy paths, merged). **Route:** an amendment to Plan
   0116 (its scatter is the next dense placement) or a `svet-world` chore before it.
10. **Light shafts** (look, the owner's wish inside the keep). **Route:** an arm of Plan 0035's
    cloud phases.
11. **The mirror pressure's record term on lavapipe** (every long headless lavapipe run of the
    outdoor loses its outer chunks). **Route:** a chore with a `RadiusRule` test, before the next
    lavapipe streamed reading.
12. **Six small chores under Next up** (the tests that skip without lavapipe, the comment and
    manifest drift, the rustdoc warnings, the script's `target/`, the hero default, `--adapter`'s
    silent fallback, `restart for:`). **Route:** one chore lane between phases.
13. **The two soak readings** (the staircase arm, the exposure pose). **Route:** the architect, at
    the next review that touches `gpu_sun` or `gpu_exposure`.

## Stale: deleted (34 entries)

Each was done, taken by a plan that has since closed, or made moot by a later decision. The list
is in "Removed 2026-12-01" at the end, one line each with the why.

## Duplicates: merged (12 groups)

| Survives | Absorbed |
|---|---|
| The gate tier's tests over the 10 s line, and its wall time | Five lavapipe gate tests over the 10 s line; The gate tier is over its wall-time budget; The lavapipe group at two threads (its three-thread question kept); the pipeline cache's lavapipe compile-cost bullet |
| The shader toolchain spike: another compiler, pipeline constants, narrower targets | Narrower frame targets and fewer stores; Uniform branches as pipeline constants |
| Small residencies: a headless run at `--residency 3,4` hangs, and the pre-roll never settles | The pre-roll never settles at small residencies |
| Prefabs shared across placements, not copied | `StampedSource` shares its prefabs; Plan 0083's leftovers' `World::stamp` `Arc` item |
| A second `Frame` on one rig does not drain its bake queue, and the dig rig's queue never drains | Plan 0098's leftovers' "the dig rig's queue never drains" |
| The mirror pressure's record term misleads | The mirror's record pressure walks the streamed radius to its floor on lavapipe; The HUD paints a bounded level's full record reservation as mirror pressure |
| Renders on the RTX that differ run to run | The clip example's frames differ run to run; A settled start's still differs in one patch; A settled start ends in more than one light state |
| The cold first start | A pipeline cache owned by the engine (Plan 0103, parked; its two leftover bullets) |
| The loading frames stutter on the streamed worlds | The first near-lighting step stalls on a cold driver cache; Plan 0108's "window's `full` start 2.5 s later" |
| The window's frame rate out of focus | The dev box presents across two GPUs (a fact for windowed readings) |
| Edit algebra, layered brushes, and edits you can still change | three entries of the other engine's, which chained on one another |
| Plan 0106's leftovers | The frame path's GPU waits in the gate (its gate-variant ask) |

Cross-linked, not merged: "Distant trees" and "Sunlit tree crowns" (a plan that takes one takes
both); "A beam prepass" and "A hybrid far field" (one raster decision); "How dug interiors should
look" and "The exposure is too bright at the beginning of a dug tunnel" (the same scenes).

## Long-parked (over two weeks, no trigger of its own)

| Entry | Parked | Recommend |
|---|---|---|
| Per-source indirect light | 10-22 | keep: the first consumer's torches; cheap to hold |
| Shader toolchain spike (merged) | 10-31 | keep: run when no lane holds the GPU |
| Chunk-scale world dynamics | 11-03 | owner question 5 |
| A held fallback still moves on screen | 11-05 | keep as a one-spike read under today's defaults |
| Per-face light cells | 11-08 | keep: the option costs nothing |
| `svet-render::exposure` hangs on WARP | 11-09 | owner question 6: close it |
| A dug chunk's settled light differs from a one-shot bake | 11-10 | keep: correctness, one headless test |
| A documentation site | 11-11 | keep: the owner's |
| Automatic extremity bounds | 11-12 | keep short; fires only with the node graph |
| A consumer's settings file in the render example | 11-12 | keep: after Plan 0073 |
| Comment, manifest and index drift | 11-12 | ripe chore (Next up) |
| `split-debuginfo` on Linux only | 11-13 | owner question 6 |
| The bake and strip examples drift | 11-13 | keep: one call each |
| A `Uniform` emitter brick gives no light samples | 11-13 | keep: a look check |
| Windows draws the image 2 to 3x darker | 11-15 | keep: one screenshot pair at the next Windows check |
| Rebuild the world live behind the loading screen | 11-15 | keep |
| Mouse pointing and text events | 11-16 | merged by pointer into "The in-window menu's future" |
| A radial or hold menu for the pad | 11-16 | **cut** (owner question 6) |
| A CPU-drawn first frame before the device | 11-16 | keep: tester-triggered |
| The menu with a gamepad, in a window | 11-17 | keep: one window with a pad |
| A bugs journal | 11-19 | **cut** (owner question 6) |
| Settle early | 11-19 | keep: the principle, with its places |

The entity ideas (jelly, damage, pathfinding, hundreds, the timeline) and the later apps are
consumer-triggered by design and stay.

## Owner questions (6)

1. **The far field: which way, before Plan 0033's render half starts?**
   (a) Re-read Plan 0033 against the hybrid now: a spike brief (far mips rasterized against
   marched, both adapters, forest and hall), ADR-0028 revised either way, the render half waits
   for the verdict. (b) March the clipmap as approved; the hybrid returns only if a reading names
   the far march as the frame's largest stage. (c) Drop the hybrid.
   **Recommend (a):** you agreed the hybrid on 2026-11-20, the canyons of the target look are long
   views, and the beam-prepass and distant-trees entries wait on the same decision; deciding it
   once saves two more re-reads.
2. **The castle rebuild (the Gothic church, the crusader fortress): when and where?**
   (a) A plan now, in the cave hall as today (no daylight, so the stained glass is self-lit only).
   (b) After Plan 0114's Phases 1 and 2, placed outdoors on the ruins world under the sun, with
   coloured transmission as its engine piece. (c) Stays parked.
   **Recommend (b):** the brief is "lit from above"; only outdoors pays for it, and 0114's world
   lane is first on the sequence anyway.
3. **Bloom's route.** (a) An amendment to Plan 0112 as a fourth layer. (b) Its own small plan right
   after 0112, paired with the castle's glass. (c) Later, with the photo mode.
   **Recommend (b):** 0112 already carries three layers and a profile; bloom is a post pass judged
   in a window of its own.
4. **The tall grass successor plan (Plan 0081 parked, 0115's Phase 6 moved to it): when?**
   (a) Now, beside the look track. (b) After Plan 0115's Phases 1 to 5 have shown what growth as
   voxels gives, so the plan knows whether tall drawn blades are still needed. (c) Stays parked.
   **Recommend (b).**
5. **Chunk-scale world dynamics (sand, liquids, fire): its trigger was "the lighting base
   settled", which is met.** (a) Draft the ADR now (headless, `svet-world`, no GPU lock; it can run
   beside the look track) and the plan after M10. (b) Both after M10. (c) Cut.
   **Recommend (a):** the ADR costs a session and settles the liquids question Plan 0034 also
   touches; the plan waits for the ruins world to have a scene to simulate in.
6. **Four chores that wait on your word, one answer each:**
   - `test-changed.mjs` adds every `gpu_*` binary whose test file names a changed module (Plan
     0096's leftovers; five tests stayed red unseen). **Recommend go.**
   - `split-debuginfo` on Linux only (`.cargo/config.toml`; a third off the `svet-world` rebuild,
     4.6 GB off `target/`). **Recommend go.**
   - WARP: one more push with a GPU smoke set, or close it and delete the `diag:` lines.
     **Recommend close:** Windows checks are periodic and no GPU tests on WARP is ruled.
   - Cut the bugs journal and the radial pad menu. **Recommend cut both.**
   (Three lavapipe threads in the gate: not asked; the gate is under its line at two.)

## Drift seen outside the backlog

- The plans README (Plan 0087's paragraph) points at a backlog entry "The rename's two owed
  steps" that never existed. Both steps are done: the remote is `IgorKonovalov/Svet` and releases
  v0.83.0 to v0.85.0 ran from their tags. The orchestrator can drop the phrase.
- Two facts left the backlog and belong in `docs/nfr/` (being rewritten in a parallel lane, so
  not edited here): tester bench readings of the cave and castle paths from before `4ea561f`
  (2026-11-13) ran with the lamp on and are not comparable with later ones; hot-loop timings from
  2026-11-05 until the reboot that restored the `tsc` clocksource were read under `hpet` (about
  1.7 us a read) and are inflated.

## Removed 2026-12-01

One line each: the heading, and why.

- **Authoring previews: a source's density as slices and a volume:** taken by Plan 0114 Phase 1; the volume view is one line in "A node graph for terrain rules".
- **The v0.79.1 tester archive on the owner's box:** every item taken by chores and Plan 0111 (closed).
- **The pre-roll's end on a streamed world rides a 30-step recheck:** Plan 0109, closed.
- **Done: the cave mouth's seal half reads a pose the test never bakes:** done 2026-11-27.
- **A dig flashes with light, bothering past 2 to 3 m deep:** Plan 0105, closed.
- **The plan after 0098: a sun fixed in the world:** Plan 0100, closed.
- **The bake step off the main thread:** Plan 0099, closed.
- **The light placement's eviction scan in a windowed glide:** Plan 0096, closed; the remainder is in its leftovers.
- **The CPU settle outdoors:** Plans 0096 and 0099, closed.
- **The sync's `alloc` stage:** Plan 0107, closed; the line still missed is in Plan 0111's leftovers and Plan 0117.
- **The streamed benches on Windows:** done 2026-11-16.
- **Done: test tiers by marks, not by copied lists:** done 2026-11-10.
- **The live queue's order and cancellation, after Plan 0059:** Plan 0060, closed.
- **The weekly soak's underground eye: the surface reference reads 157.49:** done 2026-11-25.
- **A soak dig test red since Plan 0098's defaults:** fixed (the assertion now reads `n.history & 0b11 == 0b10` against the frame before; verified in `gpu_outdoor/flicker.rs`).
- **Remove `own`, the engine's own upscaler:** Plan 0102, closed.
- **The bake queue's backlog at a still camera:** Plans 0096 and 0099, closed.
- **The dug hole's light: the first frames and the lit floor:** Plan 0098 took the first frames; the floor is "How dug interiors should look".
- **The key term's grain at rest on a penumbra:** superseded by ADR-0082.
- **Thin step lines along voxel slopes** and **Narrow the far normal's band:** Plan 0098, closed.
- **The queue step's remaining `filter` cost**, **The RTX's submits draw less than their slice**, **Far light on a slow adapter**, **The lamp channel's faults**, **The hall's headless render went dark**, **Done: the showcase's palette:** done or taken by closed plans (0096, 0099, 0067, 0058, chores).
- **More vegetation forms than grass blades:** taken by Plan 0115 and the parked Plan 0081; "Tall grass, wind and variety" holds what is left.
- **The first-block fallback fade's CPU under `chain`:** moot; with the bake thread on it no longer shows on the render thread (its own last line).
- **The slow adapter's walk-speed spike:** the owner dropped it (2026-11-22).
- **Costs that multiply across the approved plans:** moot; ADR-0090 makes every look plan state its cost per profile.
- **The tester cave's coarse light is slow to settle:** superseded by Plans 0096, 0099 and 0111's queue work (the owner at 0111's window: "gone mostly"); he names it again if it is still there.
- **The sync's `light_note` stage:** Plan 0074, closed.
- **Plan 0072's CI readings: accepted, one reading left open:** "no longer owed" by its own text.
- **The RTX laptop's TSC is marked unstable:** moot; the clocksource reads `tsc` today (verified). The caveat on old readings is under "Drift" above.
- **Plan 0068's leftovers from the owner's runs:** "no work unless it fails"; three tester archives since.
- **The tester mode's key filter is structural:** Plan 0080, closed.
- **Done: the tester's benchmarks with the lamp off:** done 2026-11-13; its caveat is under "Drift" above.
- **Allocation counting per frame in the apps** stays as a one-liner (Plan 0091 is open); **The target look**, **Vegetation and overgrowth in the far field** and the three Crystal Islands levers stay as one-liners to Plans 0112 to 0116 until those close.
