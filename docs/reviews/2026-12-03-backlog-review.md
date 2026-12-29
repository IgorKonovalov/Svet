# Backlog review, 2026-12-03: four plans drafted, an archive made, the live list cut to a third

> **Written:** 2026-12-03, on the owner's ask of 2026-12-02, repeated 2026-12-03: "the backlog is
> too big: convert parts into plans (drafts for the owner), archive the rest." It reviews
> [`docs/backlog.md`](../backlog.md) at main `77d4f7f4` and applies the result on branch
> `arch-backlog-sweep`. The previous reviews are
> [`2026-12-01-backlog-review.md`](2026-12-01-backlog-review.md) and
> [`2026-11-22-backlog-review.md`](2026-11-22-backlog-review.md).
> **Read in full:** the backlog, the plans index and its sequences, the two prior reviews, Plan
> 0125 and its 2026-12-03 amendment, Plans 0115 and 0126, the codebase review's section 2, the
> project context. Verified in the tree where a fact decided an entry's fate (named below). No
> cargo run.
> **Left alone:** "The world's write capability and change feed" (another architect drafts
> ADR-0106 from it in parallel).

**Verdict:** the backlog held 188 entries in 2 461 lines, of which about a quarter were done,
taken or ripe and three in ten had no near use; the live list now holds 95 entries in 976 lines
(10 813 words against 28 445), every one under its ten-line rule, "Next up" holds only the ten
whose condition is met, four plans are drafted for the owner, and nothing was lost: 41 entries
and the long forms of 52 trimmed ones are in the new
[`docs/backlog-archive.md`](../backlog-archive.md).

## Counts by class

| Class | Entries | What happened |
|---|---|---|
| (a) Done, or taken by an open plan or ADR | 23 | 7 done, deleted (the wandering spider, the mirror's notes, slot words on the workers, WARP, `split-debuginfo`, bloom, the dev box's clock check, which `quiet-gate.sh` now does); 16 taken (Plans 0033 to 0036, 0073, 0118, 0120, 0124 to 0126, ADR-0090, ADR-0094, ADR-0098), now one line each under the new "Taken by open plans and ADRs" |
| (b) Stale: overtaken by a later decision | 8 | archived with the decision named: FSR 2's accumulation past the cap (Plan 0081 dropped), the key record's cell blend (off by default), a held fallback (ADR-0082), the sun's term at small faces and `depth`'s flash (the owner accepted the defaults), the dig's landing (the owner: "not needed now"), giants clad in ivy (vines off by default), the settings walk's two inert rows |
| (c) Ripe | 27 | 18 taken by the four new drafts (below); 9 left in "Next up" as candidates for the next drafts |
| (d) Kept parked, with a pick-up condition | 97 | merged into 85 entries (12 merges); long entries trimmed to ten lines, their long forms archived |
| (e) Archived: a real idea with no near use | 33 | moved to `backlog-archive.md` with one line of why |

The rules at the head of the backlog now say: a taken entry is one line under "Taken by open
plans and ADRs"; an idea with no near use, and the long form of a trimmed entry, move to the
archive; nothing is picked up from the archive without moving it back as a new dated entry.

## The archive list

Each with its why in the archive.

- **Look and light:** the sun's term at small faces; the sun's shadow near under the calm
  defaults; a dig's landing; `depth`'s slight flash; the sky record's one step in a cave mouth;
  the key record's cell blend; settle early; a held fallback still moves; FSR 2's accumulation
  past AMD's cap; a cheaper `absorb` canopy shadow; snow and wetness per place; per-face light
  cells; baked light on far-field cells.
- **Performance:** Plan 0099's readings not taken; a due catch-up with no bound; the RENOIR's
  line slice; rebuilding the world live; the frame rate out of focus; skipping the a-trous.
- **World:** `.vox` import extras; extremity bounds from noise layers; edit algebra and layered
  brushes; voxel synthesis; fan-in continuations; hot-reloading a logic component; giants clad
  in ivy.
- **Entities:** jelly entities; per-entity damage; placement extras; a clip timeline.
- **Tooling:** one cap for all lanes; the harness after Plan 0098's windows.
- **Ideas from other engines:** inspector rows from annotations; lit sprites; Archreon's
  introduction; detail carved into geometry; sculptures from meshes; flames of voxels; methods
  worth copying (its wind went to Plan 0127).
- **Later apps:** a second consumer; mobile and tablet targets.

## The plans drafted

| Plan | Title | One line | Proposed slot |
|---|---|---|---|
| [0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) | Tall grass and flowers as voxels | Plan 0081's successor: a spike of one meadow as 10 cm world-voxel blades and as 5 cm cosmetic voxels in a ring near the camera, the owner's pick at a window, then wind with a direction and gust noise, variety per patch and region, and Plan 0115's `Leaf` and `Hang` in the picked form; an ADR at the verdict | the look track, where "the tall-grass plan" stands (after 0115 Phases 3 to 5) |
| [0128](../plans/done/0128-the-gate-tiers-slowest-tests-read-quiet-cut-by-shared-fixtures-or-soak-marked-and-no-gpu-test-passes-by-skipping.md) | The gate tier's slowest tests | GPU tiers fail when lavapipe is missing, a quiet reading of the top tests, the castle, spider, replay and grown-item tests cut by smaller setups or disk-cached fixtures (nextest runs a process a test, so a `OnceLock` shares nothing), the GPU tests over the line shared or soak-marked, the two soak tests' claims fixed | after 0125, beside the write ADR and 0126 |
| [0129](../plans/done/0129-an-engine-runtime-layer-out-of-the-testbed-the-streaming-radius-the-queue-step-the-start-up-stages-and-the-entity-pool.md) with [ADR-0107](../adrs/0107-the-engines-run-time-policy-lives-in-a-svet-runtime-crate-of-parts-the-game-calls-from-its-own-loop.md) | An engine runtime layer out of the testbed | `svet-runtime`: the streaming radius (fixing its walk to the floor on lavapipe), the queue's step and drain, the start-up stages, the entity pool's recovery and a fixed-step tick, as parts a game calls from its own loop; the fly-through the first caller, bit-identical | where the owner placed it: after 0124, before 0033's render half, once ADR-0106 is accepted |
| [0130](../plans/done/0130-the-loose-ends-after-plan-0125-examples-scripts-comments-small-fixes-and-the-tests-they-owe.md) | The loose ends after Plan 0125 | about thirty small items from Next up, the codebase review and eight close reviews, in five independent phases by area; patch version | after 0125 and 0128, a lane between plans |

The runtime-layer plan was not drafted before this review (checked: no plan or ADR named it).
All four are drafted on pre-0125 code and use Plan 0125's post-merge names (American
identifiers and flags, the regrouped `svet-render` root, the scale from the mirror,
`FrameInput`). Plan 0081 is marked abandoned in its status line and the roster (the owner's
drop of 2026-12-03); Plan 0115's Phase 6 note points at Plan 0127.

## Candidates not drafted

In the backlog's "Next up", each with its condition met:

1. **The landing fade in the shader** (perf: 89 % of the bake thread's applied bytes on a
   streamed scene with sky; an ADR between two shapes). The strongest perf lever left.
2. **The bake queue's listing threads** (761 spawned threads in a 60-frame capture): small.
3. **A hue-keeping tone map** for overlapping coloured lights; Plan 0126's beacons will show it.
4. **The atmosphere and the palette** (Archreon): an owner window on the knobs we have first.
5. **Rounded leaf clumps:** a window trial on Plan 0122's trees.
6. **Colour from a picture:** a Rich-form trial on stone and bark.
7. **Giant mushrooms:** a short content plan over Plan 0122's grower.
8. **Prefabs shared across placements:** read first whether the scatter already shares.
9. **Depth of field and motion blur** as a photo and trailer mode.

Elsewhere, ripe when their slot comes: Plan 0090's stamp-scene amendment (before its lane); a
plan for the horizon past 2 km (at Plan 0033's brief 0 verdict); a start-up plan (before the
next tester archive); a test-net plan for the soak-only claims' gate forms that Plans 0098 to
0106 owe; the smoke and valley fog ADR (after Plan 0035's brief 5a).

## Owner questions

**Answered 2026-12-03 (owner):** Q1 (a), Q2 (a), Q3 (a), Q4 (a), Q5 (a) then (b), Q6 (a)
(done the same day), Q7 (a), each the recommendation. Where each landed:

| Q | Answer | Where it lands |
|---|---|---|
| Q1 | (a) All four approved in the proposed slots | The plans' `Status:` lines; the plans index's roster and its "Approved 2026-12-03" sequence |
| Q2 | (a) Both spike arms, arm B as exploration code in `svet-render` removed if arm A wins | Plan 0127, "Owner's answers 2026-12-03" |
| Q3 | (a) If arm A wins, grass taller than a step through a passable class collision skips, its own ADR then | Plan 0127, the same section, its Phase 2 and Risks |
| Q4 | (a) A new `svet-runtime` crate | ADR-0107's owner's answer (still proposed until Plan 0129 lands) |
| Q5 | (a), then (b): the landing fade with its ADR next, then the hue-keeping tone map after Plan 0126's window | The plans index's sequence; the landing fade drafted the same day |
| Q6 | (a) Done 2026-12-03: `plan-0081` tagged `archive/plan-0081` (local, `8e8198f4`) and deleted | Plan 0081's `Status:` and roster row; Plan 0127's pointer to its log |
| Q7 | (a) The archive's rule stays | `docs/backlog.md`'s rules, unchanged |

ADR-0106 (drafted in parallel): the owner accepts the reworked change feed's direction; its
plan is drafted after Plan 0125 merges, and the ADR stays proposed until it lands.

The questions as asked:

1. **The four drafts: approve, and in the slots proposed?**
   (a) Approve all four in the slots of the plans index's "Proposed 2026-12-03". (b) Approve
   0128 and 0130 now, hold 0127 and 0129 for a read. (c) Rework.
   **Recommend (a):** the slots keep your order (0125, the amend pass, the write ADR with 0126,
   0124, the runtime layer, the look track); 0128 and 0130 touch no engine mechanism, and 0127
   opens with a spike, so nothing is committed before your window.
2. **Plan 0127's spike builds arm B (5 cm cosmetic voxels) as exploration code in
   `svet-render`, removed if arm A wins. Acceptable?**
   (a) Yes, both arms built far enough to compare at one window. (b) Arm B only, since you
   leaned to it on 2026-12-03. (c) Arm A only.
   **Recommend (a):** the two arms put the cost in different places (the world's generation,
   bytes and collision against a new render layer), and a 10 cm blade is cheap to build, so a
   side-by-side window decides on evidence.
3. **If arm A (10 cm world blades) wins: may grass stand taller than a step?**
   (a) Yes, with a passable material class that collision and the walkable map skip (an ADR in
   `svet-world`). (b) Blades capped at the controller's step height. (c) Blades collide.
   **Recommend (a) if arm A wins:** tall grass that stops a walker reads as a wall; it is asked
   only after the window.
4. **ADR-0107: the runtime as a new crate, or modules in `svet-render`?**
   (a) A `svet-runtime` crate over `svet-world` and `svet-render`. (b) `svet-render::runtime`.
   **Recommend (a):** the policy drives the streamer and the world's writes, which are not GPU
   work, and a game with its own policy never compiles it.
5. **Which candidate is drafted next?**
   (a) The landing fade in the shader, with its ADR. (b) The hue-keeping tone map, after Plan
   0126's window. (c) The atmosphere window (Archreon). (d) None until the queue moves.
   **Recommend (a), then (b):** (a) is the largest measured waste on the bake thread; (b) is
   what the beacons will make visible.
6. **Plan 0081's branch.**
   (a) Tag it `archive/plan-0081` and delete the branch, as Plan 0049 was. (b) Keep the branch.
   **Recommend (a):** its log stays reachable by the tag, which Plan 0127's Phase 1 reads.
7. **The archive's rule: nothing is picked up from it without moving it back as a new dated
   entry. Keep?**
   (a) Keep. (b) Let a plan cite an archived entry directly.
   **Recommend (a):** the backlog stays the one list an architect reads at every interview.

## Bookkeeping in this branch

- `docs/backlog.md` rewritten from the classification; `docs/backlog-archive.md` created;
  `README.md`'s link to the dynamics entry points at ADR-0094 (the entry is now a pointer).
- Plans 0127 to 0130 and ADR-0107 drafted; both indexes refreshed (plans' next free 0131,
  ADRs' 0108, with ADR-0106 noted as the parallel draft); a "Proposed 2026-12-03" sequence
  section above the owner's order.
- Plan 0081's status and roster row read "abandoned/dropped 12-03"; Plan 0115's Phase 6 note
  names Plan 0127.
- **A merge conflict is expected** with the ADR-0106 branch on `docs/adrs/README.md`'s next free
  number and roster (both add after ADR-0105) and, if it edits the backlog's "Next up", near the
  write-capability entry, which this branch left byte-identical.
