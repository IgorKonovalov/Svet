# 0124: Unbaked faces and the near wait: a graded sky answer for a face with no record, and the light reach streamed first

> **Status:** in-progress (2026-12-04); every dev phase landed 2026-12-05, to the close review
> **Owner answers (2026-12-02):** the loading review's four questions, all recommended:
> 1. An unbaked face reads the chain (own chunk, neighbours, level 1, level 2), then a graded
>    column horizon instead of the binary seed, with a fade at the landing; measured before
>    it is pinned (Phases 2, 3 and 6; ADR-0103).
> 2. Both levers for the near wait: the streamer loads the light-reach footprint first
>    (2 897 to 2 033 chunks), and once (1) exists the near set shrinks to Chebyshev 1. The
>    loading screen names the reach chunks still owed (Phases 4 and 5; ADR-0104).
> 3. Plant parts are cut only if Phase 1's per-part spike names them. No cuts now.
> 4. Draft now. The lane starts after Plan 0122 merges.
> **Owner rules that bind it:** no waiting for light (a stable approximation while baking,
> never black); stable image first; decide by measurement on screen; **the lamp is off by
> default from now on**, so every reading and the window run with `--lamp off`.
> **Guesses (each one the owner can overturn at the go):** the horizon's N = 8 azimuths;
> the candidate rule in Phase 3 (its two margins); `full_first` (the flight's near shell)
> stays at 2 while only the pre-roll's near set goes to 1 (question 1 below).
> **Created:** 2026-12-02
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md) (the giants' start-up and
> flight); the light rules are M2's
> **Related ADRs:** [ADR-0103](../adrs/0103-a-face-with-no-record-reads-its-sky-through-the-missing-light-chain-then-a-graded-column-horizon-held-and-faded.md)
> (proposed with this plan: the no-record sky answer),
> [ADR-0104](../adrs/0104-the-streamer-loads-a-priority-footprint-first-within-the-full-tier.md)
> (proposed with this plan: the streamer's footprint first),
> [ADR-0076](../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)
> (rules 3 and 6),
> [ADR-0070](../adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md)
> (superseded in part by ADR-0103),
> [ADR-0003](../adrs/0003-sphere-residency-with-lod-ring-and-edit-persistence.md) (its
> order superseded in part by ADR-0104), ADR-0046 (the reach rule), ADR-0053 (the chain),
> ADR-0059 (the pre-roll), ADR-0079 and ADR-0082 (the key's horizon), ADR-0083 (the bake thread)
> **Source:** [the loading review](../reviews/2026-12-02-loading-and-black-trunks.md) (Plan
> 0122's window, 2026-12-02). Takes the backlog's "The near shell's cost in a flight, and the
> streaming edge".

## TL;DR

A face whose chunk holds no light record shows a binary sky today: 1 above its column's top
of solid, 0 under it. Every trunk under a giant's crown therefore reads black until its chunk
bakes. A chunk near the camera bakes only after the streamer has loaded every chunk in its
light reach, and the streamer loads nearest first. So the start's "lighting the near chunks"
waits for a ball of 2 897 chunks, not for the bake. This plan first measures what a giant
costs, part by part. It then gives an unbaked face a held, graded sky value: the
missing-light chain's summaries, then a column horizon graded over azimuths, faded to the
record when it lands. The streamer loads the near set's light footprint ahead of the rest
of its ball, and the loading screen says how many reach chunks it still owes. With a stable
answer in place, the pre-roll's near set shrinks from Chebyshev 2 to 1, so the start waits
for 1 191 chunks. The first thing the owner sees is the giant's trunk at run 2's pose, lamp
off, mid-grey under its crown while the queue drains, never black.

## Context & problem

The review's readings, condensed (the review carries the evidence):

- **The black trunk is the no-record answer.** At run 3's pose, 12 254 of 12 535 dumped dark
  pixels were in chunks with no record, `blocked`, 3.7 to 8.8 chunks out. Their sky term is
  `store_sky_fallback` (`temporal.wgsl`): own summary only. Then a ray is seeded by
  `column_estimate` (`pair.wgsl`), which is `select(0.0, 1.0, above_column(...))` at weight
  `SEED_COLUMN` = 2. A crown of radius 110 to 150 voxels is the top of every column over its
  trunk.
- **The key light is not this defect.** The review's point 3 cites `LIGHTING_KEY_BAKED` (the
  store's key value where fresh). The default is `KeyFar::Column` (ADR-0082,
  `frame/settings/sky_light.rs`): the horizon at every far face, record or not. So the sun term
  on a trunk does not change at a landing, and this plan leaves it alone (drift in the review,
  noted here).
- **The near stage waits for the streamer.** 2 033 chunks are within reach of the 125 near
  chunks. The farthest is at d2 77 (8.77 chunks). The streamer's `Key` (`stream/residency.rs`)
  is (tier, d2, coord), so the footprint is whole after job 2 802 at the earliest and job 2 897
  at the latest. Runs 3 to 7 took 12 000 to 24 000 pre-roll steps (22 to 51 s, loaded). Runs 1
  and 2, whose streamer had a 40 s head start behind cold pipelines, took 120 to 134 steps. In
  run 6, 11 817 of 12 057 steps sent nothing.
- **Roots are not the lever.** A giant's bake cost is its leaves. Its roots lie in the
  ground's own surface layer. No far copy is streamed in this build. No reading splits a
  giant's bricks or generation time by part, which is Phase 1's job.

Consumer requirement: start-up and traversal with no waiting for light
(`project-context.md`, the light and streaming rows). Figures touched: time to first frame
(`docs/nfr.md` section 7), the lighting line (section 2), and in view landed after the first
world frame.

## Decision

Build ADR-0103's no-record sky answer as a render setting with four arms, measure it against
the drained record at six poses, and show the candidate in the window. Build ADR-0104's
footprint-first order in `svet-world` and set it from the fly-through. After the candidate,
read the near set at Chebyshev 1. Defaults change only at Phase 7, after the window.

Rejected (each with its reason in the ADRs and the review): the chain then a fixed floor
(wrong by a factor in a cave and on a hill alike; kept only as a fallback arm if the horizon's
cost misses); more sky rays on young pixels (faster, not stable); tall columns baked first
(moves the black); a column top that ignores leaves (breaks the canopy's shadow); `--reach
partial` at start (wrong by a factor at the landing); a 3-chunk light reach (changes the
settled image); a larger pre-roll bake slice (the bake was idle in 98 % of the steps); cutting
roots now (the owner's answer 3).

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-world
        K[Streamer Key: tier, outside footprint, d2, coord] --> W[stream workers]
    end
    subgraph svet-render
        PR[pre-roll near set N] --> FP[footprint N, light radius 4]
        Q[live queue: reach rule] --> S[store: records, summaries, parents]
        S --> F[store_sky_fallback: own, neighbours, L1, L2]
        CM[column map] --> H[graded horizon, N azimuths]
        F --> V[held sky value, faded at landing]
        H --> V
    end
    subgraph apps/flythrough
        L[loading screen: near settled, reach owed]
    end
    FP --> K
    W --> Q
    PR --> L
```

## Implementation phases

Every phase runs `node scripts/test-changed.mjs --profile quick` and, where it names GPU
binaries, `--profile gpu --binaries <names>` under the perf lock. The whole gate tier runs at
the tip. Readings go to `docs/plans/logs/0124.md`. Timed readings run through the
orchestrator's `quiet-gate.sh` on the RTX 3080 Laptop. Any timed reading that is not quiet
says "loaded" with the 1-minute load. Every fly-through reading carries `--lamp off --time
12:00`.

**The poses** (shared by Phases 2, 3, 5 and 6; recorded once in the readings log with the
exact flags):

- **G2:** the giant of run 2, `--woods sizes --spawn forest`, the camera at x 568.6 y 684.0
  z 744.0 voxels (chunk 8 10 11). Yaw and pitch are read off `2.png` so the trunk is in view.
- **G3:** run 3's `--eye 0,560,600,90,28`, `--woods sizes --trees forest --tree-form grown`.
- **FF:** the forest floor under canopy at the forest spawn, pitch -20.
- **CS:** the castle's shadowed part (Plan 0094's flicker scene).
- **DW:** a dug far wall in the streamed cave (Plan 0094's flash).
- **TN:** the outdoor tunnel's mouth, looking in.

G2, G3 and FF are where the answer must lift. CS, DW and TN are the enclosed poses where a
chain answer can be too bright.

### Phase 1: The per-part spike and the workers' pace
- **Owner skill:** dev
- **What:** One CPU reading splits a giant's bricks and generation time by plant part. One
  profiler diff reads the stream workers at the grove against the bare hills. No mechanism
  changes.
- **Files touched:** `apps/flythrough/tests/planted.rs` (a reading `giant_parts` beside
  `giant_costs`, `#[ignore = "reading"]`); puffin scopes in the fly-through's world source and
  its planting (`apps/flythrough/src/trees/`, the source's `generate`: terrain, regions,
  stamping, drape, footing), with no scope in `svet-world`; the readings log.
- **Done when:**
  - `giant_parts` prints one row per part (leaves, trunk and scaffold, thin branches under 3
    voxels, roots, footing) for the giant broadleaf, the giant conifer, and the 8 x 8 surface
    chunks at the grove's core (`core_of`). Each row has: mixed bricks, surface bricks (the
    bricks the stream workers' face listing marks as having a face to light, the same
    predicate the bake lists), and the generation ms over the 64 chunks with the part left out,
    as the median of 3 passes on one thread. The whole's row is printed beside it, and the
    parts' overlap is the parts' sum minus the whole. Expected wall: 20 to 60 s by hand
    (a reading, never a gate).
  - The two profiler dumps (`--profiler-dump`, headless, `--pre-roll near`, 600 frames from
    a still camera) are at the grove core (`--woods biomes --spawn grove`) and on the bare
    hills (`--trees none`), both quiet. `node scripts/profile-top.mjs --against` diffs the
    workers' and the source's scopes. The streamer's `StreamStats` gives full and LOD loads
    completed per second over the same window, apart. The quiet pace in chunks a second is
    the figure Phase 4's wait estimates use.
  - **The verdict line:** a part is **named** when it alone is at least 25 % of a giant's
    generation ms or of its surface bricks (the guess at a share worth a cut). A named part
    goes to the architect for a Plan 0122 or Plan 0116 amendment. This plan cuts nothing. A
    part is not named when no row reaches 25 %, and the log says so.

### Phase 2: The no-record reading and today's baseline
- **Owner skill:** dev
- **Exploration** (look-driven, before the window: readings, not image tests).
- **What:** A headless reading writes, for every lighting pixel whose face holds no sky record
  at frame F, the sky visibility the frame showed and its source. It then reads the same
  pixels' record once the queue has drained, with the camera still. It is taken on today's
  binary answer at the six poses.
- **Files touched:** `crates/svet-render/src/shaders/temporal.wgsl` (the source word already
  counted under `COUNT_STORE`; the shown visibility written to the dump buffer
  `--dump-black` uses), `crates/svet-render/src/frame/` (the read-back),
  `apps/flythrough/src/cli/outdoor.rs` and `src/run/` (`--read-no-record F`, after
  `--dump-black`), `docs/flythrough.md`, the readings log.
- **Done when:**
  - At each pose, `--read-no-record 60` with `--pre-roll near` writes one row per no-record
    pixel: shown `e`, source (own, neighbours, L1, L2, horizon, column, ray), and record `r`
    read after the stepped drain (`--pre-roll-stepped`, the camera still, at most 30 000
    frames; a pose that does not drain says so and reads the pixels that landed).
  - From the rows it prints four figures. **Black where lit:** the share with `e < 0.05` and
    `r >= 0.15`. **Bright where dark:** the share with `e > r + 0.25`. The mean of `|e - r|`.
    The p95 of `|e - r|`. Each figure comes with the no-record pixel count and the queue's
    depth at F (ADR-0076 rule 6: the undrained image is the judged one).
  - A CPU unit test of the four figures over a fixed list of 8 `(e, r)` pairs gives the shares
    by hand. Example: `(0, 0.5)` is black where lit, and `(0.6, 0.2)` is bright where dark.
    It runs under 1 s.
  - Expected: G2 and G3 read black where lit well over half their no-record pixels on today's
    binary seed (a guess from the review's stills). If they do not, the defect is not what the
    review read: stop and go to the architect.

### Phase 3: The sky chain and the graded horizon as arms
- **Owner skill:** dev
- **Exploration.**
- **What:** A render setting `lighting.no_record_sky` with arms `binary` (today), `chain`
  (own, neighbours' mean, L1, L2, then the horizon), `parents` (own, L1, L2, then the horizon)
  and `horizon` (own, then the horizon). A second setting `lighting.no_record_hold` is `held`
  (no ray: the value shown, the landing faded over `FADE_F`) or `seeded` (today's ray, seeded
  from the arm's value at `SEED_COLUMN`). The arms are read on Phase 2's rig, and a candidate
  is picked for the window.
- **Files touched:** `crates/svet-render/src/shaders/temporal.wgsl` (`store_sky_fallback`
  reads `store_parent`'s sky words and the neighbours' summaries; a stale own summary keeps
  today's path), `crates/svet-render/src/shaders/pair.wgsl` (the graded horizon beside
  `column_estimate`), `crates/svet-render/src/shaders/key_horizon.wgsl` (the walk shared, not
  copied), `crates/svet-render/src/frame/settings.rs` and `settings/sky_light.rs`,
  `crates/svet-render/src/settings.rs` (the rows and the profiles), `crates/svet-render/src/bake/summary.rs`
  (a CPU test that a parent record's sky words are the mean of its children's), the
  fly-through's flags, the HUD's mode row (`apps/flythrough/src/hud/modes.rs`), `docs/flythrough.md`.
- **Done when:**
  - CPU: `bake::summary` holds a test that a level-1 parent over 8 summaries holding sky
    visibilities 0, 0, 0, 0, 255, 255, 255, 255 for a direction reads 128 for it. That is
    255 x 4 / 8 = 127.5, rounded half up as the summary rounds; the dev confirms the rounding
    and states it. A child baked with no sky adds nothing. Under 1 s.
  - CPU: the graded horizon's form, written as a pure function in `svet-render`'s Rust
    mirror of the walk (the same constants), on a hand column map. A face on open flat ground
    facing up reads 1.0. A face at the foot of an infinite wall facing it reads 0.0 on that
    azimuth's half. The worked case of ADR-0103 (a face 50 voxels up, a crown top 350 voxels
    above it at 130 voxels on every azimuth) reads `1 - sin(atan(300 / 130))` = 0.0825
    within 0.01. Under 1 s.
  - The window's arms show in the HUD's mode row (`sky n/r: chain held`) and change live on a
    key.
  - **Readings:** Phase 2's four figures for every arm x hold pair at the six poses (8 pairs
    x 6 poses = 48 runs; about 60 to 90 s each headless on the RTX, so about 1 hour, run in
    batches under the lock, each batch under 20 minutes). The light pass's GPU scope from
    `--profiler-dump` at G2 at frame 60 for `binary seeded` against the candidate, quiet.
  - **The candidate rule:** among the arms whose bright-where-dark at CS, DW and TN is at most
    today's (`binary seeded`) plus 0.01, and whose mean `|e - r|` is at most today's at every
    pose, the one with the lowest black-where-lit summed over G2, G3 and FF. The cheaper hold
    breaks a tie within 0.01. If no arm passes, the window shows the best two by black where
    lit with their figures, and the architect is told.
  - **The landing:** at G2 with the candidate, among pixels whose record lands while the
    camera is still, the largest one-frame change of the shown sky visibility is at most
    `|e - r| / 16 + 2 / 255` (one `FADE_F` = 16-frame fade, plus two display steps of rounding).
  - **The cost:** the candidate's light pass at G2 at frame 60 is at most 0.5 ms over
    `binary seeded` on the RTX at 1080p output, half tier (a guess at what N = 8 walks of 12
    steps on the no-record pixels cost). On a miss, the arm `chain` with a fixed floor of 0.3
    (ADR-0103 Alternative A) is read beside it, and the window shows both.

### Phase 4: The light reach streamed first, and the loading screen names it
- **Owner skill:** dev
- **What:** ADR-0104's footprint in `svet-world`'s queue key. The fly-through sets it from the
  near radius and the light radius. The pre-roll's state carries the reach chunks still owed,
  and the loading line shows them.
- **Files touched:** `crates/svet-world/src/stream/residency.rs` (`Key`, the shift and the
  rebuild), `crates/svet-world/src/stream/mod.rs` (`Streamer::set_priority`),
  `crates/svet-world/tests/stream.rs`, `crates/svet-render/src/bake/summary.rs` (the
  footprint from `in_reach` as `{ half, reach }`, and its owed count), `crates/svet-render/src/bake/pre_roll.rs`
  (`PreRollState::Near` gains `reach_owed`), `apps/flythrough/src/setup.rs`,
  `apps/flythrough/src/run/loading.rs`, `docs/flythrough.md`.
- **Done when:**
  - CPU (`svet-world` `tests/stream.rs`): a fresh queue at `r_full` 16 with the footprint
    `{ half: 2, reach: 4 }` around the origin lists the 2 033 footprint chunks as its first
    2 033 full jobs, and its 2 034th is outside. With no footprint, the last footprint job
    sits between position 2 802 and 2 897 (2 801 chunks at d2 under 77; 96 at d2 = 77, 48 of
    them in the footprint). With `{ half: 1, reach: 4 }`: 1 191 first. With none, the last at
    1 420 to 1 503 (1 419 under d2 50; 84 at 50, 48 in the footprint). Under 1 s.
  - CPU: after a focus step of +1 in x, the queue's full jobs inside the new footprint all sort
    before every job outside it. No footprint chunk that is already resident is queued again.
    Under 1 s.
  - CPU: with no footprint set, the queue's order equals today's job for job over the same
    ball (ADR-0003 byte for byte). Under 1 s.
  - CPU (`svet-render`): the footprint's owed count with nothing resident is 2 033. With the
    ball of d2 up to 76 resident (2 801 chunks) it is 48. With all of d2 up to 77 resident it
    is 0. Under 1 s.
  - CPU (`apps/flythrough` `run/loading.rs` tests): the near stage's line reads `lighting the
    near chunks: 22 / 125, streaming 840 of 2 033 reach chunks` for `reach_owed` 840, and
    drops the streaming clause at 0. Under 1 s.
  - **Readings:** headless at G2 and at the forest spawn, `--pre-roll near`, quiet, three runs
    each, with and without the footprint. The streamer's completed full loads when the
    footprint is first whole: at most 2 033 + 8 = 2 041 with it (8 workers finish out of
    order), at least 2 802 without. Also read: the near stage's ms, the steps that sent
    nothing, and the first-frame time. The expected ratio of the near stage's ms is about
    2 033 / 2 897 = 0.70 where the stage is paced by the streamer. It is a reading, not a bar,
    since the bake's own time does not shrink.

### Phase 5: The near set at Chebyshev 1, and the flight
- **Owner skill:** dev
- **Exploration.**
- **What:** The pre-roll at `--near 1` (the flag exists) with the footprint `{ 1, 4 }` and
  Phase 3's candidate, read at start and in a flight. No default changes.
- **Files touched:** the readings log; `apps/flythrough/src/setup.rs` only if the footprint
  does not already follow `--near`.
- **Done when:**
  - At G2 and the forest spawn (quiet, three runs each), `--near 1` against `--near 2`, both
    with the footprint and the candidate: completed full loads when the footprint is first
    whole is at most 1 191 + 8 = 1 199 against at most 2 041. Also read: the near stage's ms,
    the first-frame time, and Phase 2's four figures at frame 1 over the ring between
    Chebyshev 1 and 2. The ring is no longer pre-baked, so it shows the candidate.
  - In the flight (`--glide 300` over the giants from G2's spawn, 60 s, quiet), read with the
    candidate against `binary seeded`: in-view chunks waiting, the share of them whose reach
    is not ready (the backlog entry's 0.70 on the cave), the queue line's chunks baked per
    second, `still black`, and Phase 2's black-where-lit at 10, 30 and 50 s. This also
    re-reads the backlog's "The live queue's slice in a flight".

### Phase 6: The owner's window
- **Owner skill:** human
- **What:** One windowed session on Linux, lamp off, judged on screen. The orchestrator
  rehearses it headless first (`scripts/rehearse-window.mjs`). The owner's notes go to the
  live log (`== owner note`).
- **Runs:** (a) G2 with `--woods sizes --spawn forest`, flown to chunk 8 10 11 by the owner,
  the camera never held. The sky arm switched live: `binary seeded`, the candidate, and Phase
  3's runner-up. (b) The loading screen from a cold start on the forest spawn and the grove,
  `--near 2` against `--near 1`, both with the footprint, so the owner sees the reach count
  fall. (c) A flight over the giants with the candidate. (d) The castle's shadowed part and a
  dug wall in the cave with the candidate, for brightness where it should be dark.
- **Done when:** the owner has picked the sky arm and hold, the near radius, and the
  footprint on or off, or has named what is wrong. A refusal goes to the architect before
  Phase 7.
- **Closed 2026-12-04.** The picks, which Phase 7 sets as defaults: sky arm `parents`, hold
  `held`, near 1, the footprint on, `full_first` 1 (it overturns question 1's (A) and
  ADR-0046's "keep 2"), `--coarse` at its default. Two runs were named wrong, and neither is
  the candidate's (readings log, "Runs 9 and 10 read headless" and "The amendment after the
  window"):
  - **Run 9** (the castle nave, too bright) is provisional sky bakes, the cost ADR-0070's
    amendment of 2026-11-18 accepted. Phase 6b shortens it. What is left of it is the
    backlog's "A provisional sky glows in a closed hall".
  - **Run 10** (the streamed cave, too dark) was the sky-anchored exposure ceiling, -2.75 EV
    against the cave's +2. The owner has since chosen exposure strength 0.5, the sky anchor
    and the highlight off, and one +4 EV ceiling (ADR-0033's amendment on main), which
    removes that cause. No change here.

### Phase 6b: Catch-ups that change nothing go, the rest bake first in view
- **Owner skill:** dev
- **What:** A provisional block remembers the column tops over its reach footprint. When its
  columns turn final and no top moved, its mark clears with no job. A catch-up that is due,
  in the near shell or the view cone, opens ahead of the first bakes. The column wait stays
  off.
- **Why this shape** (the readings log has the long form): a column not final is unknown,
  not blocked. Blocked would bake the outdoor start's near set dark until its catch-up. The
  wait doubles the first frame. Order alone would put a catch-up job for every provisional
  chunk in view ahead of the first bakes outdoors, where almost none changes a record.
- **First step, a code read:** confirm a bake reads the not-final state only through the
  column map's tops over the reach footprint (`above_column`, `walk.wgsl`; `buried`,
  `bake/queue/rule.rs`). The stamp is taken from the tops the job's dispatch reads: at the
  opening no chunk of those columns waits to upload, and a top that moves while the job is
  open makes the stamps differ. If another input is found, stop: nothing lands, to the
  architect.
- **Files touched:** `crates/svet-render/src/bake/queue/mod.rs` (`catch_up`, the stamp),
  `open.rs` (the order), `stats.rs` (a counter of marks cleared with no job), the mirror's
  column books for a change count per chunk column, `bake/queue/split_tests/start.rs`,
  `apps/flythrough/tests/gpu_queue_reach.rs`, `docs/flythrough.md` (`--column-wait`'s row),
  the readings log.
- **Done when:**
  - Exact, CPU (`split_tests/start.rs`, on `provisional_c`'s rig): `C`'s columns turn final
    with no top over its footprint moved since its bake: the mark clears, the cleared counter
    reads 1, `provisional_requeued` 0, no job opens, and `C`'s block is the same words. With
    one top raised in the footprint first: `provisional_requeued` 1 and the cleared counter 0.
  - Exact, CPU (same file): a due catch-up in the view cone and a first bake in the cone,
    one chunk nearer the eye, both ready: the catch-up's job opens first. A due catch-up
    outside the cone and the near shell opens behind that first bake, as today.
  - `gpu_queue_reach` (lavapipe, `support::queue` at test counts, 3 to 6 s; the stream held
    as `gpu_shutdown`'s `Gated` source holds it): a floor under open air with a roof slab's
    chunk above its reach, held back. Before the release the floor's stored sky visibility is
    over 0.5 and its chunk is provisional, so the leak is in the test. After the release the
    floor's stored sky is 0 no later than the first roof block in the cone lands, and the
    catch-up counter rose with the cleared counter at 0. This guards the wrong record's
    replacement, not the order: nothing ready competes in the rig, so it passes with the lead
    off (amended 2026-12-05; Phase 7 renames it and adds its bite). The order's guard is the
    CPU test above; end to end it has run 9's reading only. The twin with air where the roof
    was: the released chunk clears the mark with no job, and the block is bit-identical to
    the one before.
  - The identity holds: `gpu_queue_reach`'s and `gpu_queue`'s bit-identical tests pass
    unchanged (the end state equals a one-shot bake, wait on or off).
  - Run 9's pose, noisy, a ratio (flags `C` with `parents held`, headless, RTX, the base
    binary and this one in one batch, three runs each, glowing starts only: provisional
    chunks over 0 and the mean grey at frame 60 over .05; other starts listed apart; stills
    at 60, 300, 600, 900, 1 200, 1 800, 2 700, 4 500 and the last): the first still under .01
    comes at most half as many frames in as the base's. Read beside it: the frame the
    columns turn final, the catch-up jobs, the marks cleared.
  - The outdoor poses, noisy, against the base in the same batch (G2 and FF, three runs
    each): the stills at frame 60 and drained differ from the base's by no more than two
    base runs differ from each other, and `in view landed after the first world frame` is no
    later than the base's slowest run. Read beside it: catch-up jobs, which should fall.
    **Not read as specified (2026-12-05):** in 1 800 frames the columns never turn final and
    the far band keeps 2 to 3 thousand chunks waiting, so `in view landed` never prints and
    no catch-up or cleared mark is counted in either binary. The dev's stand-in: the stills'
    line as written, and `near 0 waiting` minus the first frame. The close review says
    whether the stand-in is accepted or the poses are re-read to the columns' final frame.
  - If run 9's ratio misses while the CPU and GPU tests hold, the phase lands with its
    reading and Phase 7 goes on. The residue is the backlog entry's, not a stop.


### Phase 7: The picks as defaults, tests and docs
- **Owner skill:** dev
- **What:** Phase 6's picks become defaults. The bars Phase 3 read become tests. The
  unpicked arms stay as settings until the next plan in their area closes (owner,
  2026-12-04), and the close lists them.
- **The defaults:** `NoRecordSky::Parents` with `NoRecordHold::Held`; `DEFAULT_NEAR` 1, which
  is also `full_first`'s default (`settings.rs` reads the same constant), so the flight's
  shell moves with it; the footprint `{ 1, 4 }` on; `--coarse` and the column wait untouched.
- **The cover cap (amended 2026-12-05; no new arm, no new setting).** A parent's record is one
  mean by direction over its cell: a roof's upper face (1.0) and the floor under it (0) are the
  same population, so no parent level stays inside an enclosure. In `no_record_value`
  (`pair.wgsl`), a value taken from summaries (the neighbours' mean, the level-1 parent, the
  level-2 parent) is `min(value, COVER_CAP)` where the face is covered:
  `under_own_column(p + nf * SEED_LIFT)`, the test `horizon_sky` makes. `COVER_CAP` is 0.15, a
  guess (the mean record of G2's covered landed rows at Phase 2); owner question 2 holds it.
  The source word stays the step's. `binary`, the horizon and `floor`'s constant are untouched.
  `svet_render::debug` exports `COVER_CAP`, and `layout_tests` checks it against the shader as
  it checks `SOURCE_SCALE`.
- **Files touched:** `crates/svet-render/src/settings.rs` (the profiles' defaults),
  `crates/svet-render/src/shaders/pair.wgsl` and `svet_render::debug` (the cover cap),
  `apps/flythrough/src/inert.rs` and `apps/flythrough/tests/gpu_settings_rows.rs` (the sky-ray
  rows under `held`), `crates/svet-render/src/bake/queue/mod.rs` (`DEFAULT_NEAR` 1),
  `apps/flythrough/src/setup.rs` (the footprint on by default), a new
  `apps/flythrough/tests/gpu_no_record.rs` with `support::queue` rigs,
  `apps/flythrough/tests/gpu_loading.rs` and `gpu_queue_reach.rs` where a default moved a pin,
  goldens that move (listed in the readings log), `docs/flythrough.md`, `docs/nfr.md` and
  `docs/nfr/07-startup-and-build.md`.
- **Done when:**
  - `gpu_no_record` (lavapipe; a hand-built rig of a slab 12 voxels above a floor, open on
    its four sides, at test counts):
    - The floor under the slab, before its chunk bakes, shows a sky visibility of at least
      0.05 under the picked arm. Exact: `COVER_CAP` within 2 / 255 at every read pixel, word
      level 2 (the parent holds 1.0 and the floor is covered). Today's binary reads 0, which
      the same test asserts under `binary`.
    - After the bake lands, no frame's change of the floor's shown visibility exceeds
      `|e - r| / 16 + 2 / 255`.
    - A closed box's inner floor (the room over chunks 1 to 5), unbaked, reads at most its
      record + `COVER_CAP` + 2 / 255 under the pick at every read pixel, its word level 2 (the
      cap holds it, not an absent parent). The bite, stated in the readings log: with the
      cap's `min` taken out the test fails at 0.50. `reading::a_one_chunk_box` is deleted (the
      slab test reads the same parent of 1.0).
    - Each test is 3 to 6 s on lavapipe, under the 10 s line.
  - **The sky-ray rows under `held`** (`gpu_settings_rows`, about 20 s with its binary).
    `lighting.sky_rays` and `lighting.sky_history` stay rows and stay in
    `flythrough::inert::INERT_WHEN`. Their `holds` becomes: no light history, or
    `no_record_hold` held, on cube faces (under `held` a sky ray is cast only at a stale
    record, a dig's, which no setting names). The reason reads `no sky ray shown`. Their
    `live_under` arrangements also set `no_record_hold` to `seeded`. `lighting.key_far_mix`
    is unchanged. Exact: `every_settings_row_changes_the_image_or_is_listed_inert` passes,
    both rows at `MIN_PIXELS` or more under their `live_under`. The readings log names the
    two rows beside `seeded` for the close: when that arm expires they have no `live_under`.
  - The footprint's CPU tests from Phase 4 hold under the picked defaults. With near 1
    the default, `gpu_loading`'s stage list and its near count (27) are updated, with the
    count stated in the test.
  - **Wrong baked records have their own guard, and it is Phase 6b's.** The candidate rule's
    CS margin and `gpu_no_record`'s closed box read only pixels with no record, so neither
    sees a record baked under a false sky. Phase 6b's gated `gpu_queue_reach` test is that
    guard in the gate tier. It must pass under this phase's defaults (near 1, the footprint
    on); if a default moves one of its pins, the pin is restated in the test, not dropped.
    Its name and doc comment stop claiming the order: it becomes
    `a_roof_that_arrives_over_a_provisional_floor_replaces_its_sky_record`, and asserts
    `provisional_requeued` rose and the cleared counter stayed 0 across the release. Its
    bite, stated in the readings log: with the stamps forced equal (the skip clears every
    mark) it fails, the floor's sky still over 0.5. No rig with surfaces in the cone is built.
  - **The source word has one decoder.** Phase 3 moved the word to the moments' w over 32
    (`pair.wgsl`, `source_fraction`); two test decoders still multiply by 16:
    `gpu_sun.rs`'s `source_of` and `apps/flythrough/tests/support/defects.rs`'s. Under them
    `own summary` (3) reads 2 and `no value` (5) reads 3, which is the whole of
    `gpu_sun::a_face_with_no_record_reads_its_own_summary_or_the_column`'s failure (stale
    test, no shader change). `svet_render::debug` exports the decoder and the word constants,
    its divisor checked against the shader in `layout_tests.rs`; `run/no_record.rs`, `gpu_sun.rs`
    and `support/defects.rs` call it and their copies go; `SOURCE_NAMES` names all twelve
    words. Exact: that `gpu_sun` test passes with its claim and bars unchanged (every read
    pixel `own summary`, the mean within 10 % of the summary). If its second bar then fails,
    stop: to the architect. Run every `gpu_*` binary that calls `support::defects::source_of`
    and list in the readings log each test whose result or printed table moved.
    The soak test `the_underground_eye_streamed` stays as it is, and its causal form stays
    the backlog's.
  - Goldens that move are re-blessed on lavapipe, each named with the reason in the readings
    log.
  - The gate tier runs at the tip. Every `nfr.md` reading Phase 4 or 5 took on the picked
    defaults is written there with machine and commit.

## Data shapes

```rust
// illustrative: svet-world
pub struct Footprint { pub half: i32, pub reach: i32 } // box of half side half+1, dilated by reach
impl Streamer { pub fn set_priority(&mut self, f: Option<Footprint>) { /* re-keys the queue */ } }
struct Key { tier: Tier, outside: bool, d2: i64, coord: ChunkCoord }

// illustrative: svet-render
pub enum NoRecordSky { Binary, Chain, Parents, Horizon }
pub enum NoRecordHold { Held, Seeded }
PreRollState::Near { settled: usize, of: usize, reach_owed: usize }
```

The graded horizon, illustrative WGSL shape: for k in 0..N azimuths of the face's hemisphere,
walk the column map from `p + n * SEED_LIFT` as `column_key_visibility` does (12 steps from 4
to 512 voxels, then refinement), keep the largest elevation `e_k`, and return the mean of
`1 - sin(max(e_k, 0))` (Phase 3 pins the form and N).

## Budgets

- **Time to first frame** (`docs/nfr.md` section 7, under 3 s, a proposal; forest met at
  1 246 ms RTX). The near stage is paced by the streamer here. Ball to wait for, in chunks:
  2 897 today, 2 033 with the footprint, 1 191 with the footprint at near 1. At the window's
  loaded 100 to 140 chunks a second that is 21 to 29 s, 15 to 20 s and 8.5 to 12 s
  (arithmetic on a loaded pace; the quiet pace is Phase 1's reading). The close reads the
  forest spawn and G2, quiet, `pre-roll:` and `first frame after` lines, against the line.
- **Lighting** (section 2, 4.0 ms RTX): the candidate's light pass at most 0.5 ms over today's
  at G2, frame 60 (Phase 3). Held where the chain answers removes the seeded ray's cost (0.28
  ms RTX, 1.17 RENOIR in Plan 0094's castle reading). The RENOIR's reading is owed at the
  close where the candidate is the horizon.
- **In view landed after the first world frame** (RTX at most 10 s; forest missed 17.9 to
  19.0 s): with near 1, fewer chunks are pre-baked. Read before and after at the forest. A
  rise is disclosed, not a failure, if Phase 2's black where lit stays at the pick's value
  meanwhile (ADR-0076 rule 6 judges the undrained image).
- **Streaming, upload, light extraction** (section 2, 1.0 ms): the re-key on a focus step,
  read as `update` p99 in the glide, against today's.
- **Memory:** no new store and no new buffer beyond the dump's reading buffer (off by
  default). `Footprint` is two `i32`.

## Risks & open questions

- **Under a crown the horizon stays dark.** The column map has no crown underside, so the
  worked case reads 0.08. The trunk's lift comes from the chain's parents where the canopy
  has baked. At the flight's very front, nothing near has baked and a trunk may stay at about
  0.08. Phase 3 reads it, and the window judges it.
- **The chain is too bright indoors.** That is why Plan 0094 removed the neighbours. The
  candidate rule's CS, DW and TN margins guard it, and the `parents` arm is the fallback.
  A dig's chunks keep ADR-0082's path.
- **Determinism:** the streamer's key is integer and pure. `svet-dst`'s streamed scenarios set
  no footprint, so their orders do not move. `check-determinism.mjs` runs on `svet-world` at
  Phase 4.
- **Threading:** the re-key runs under the queue's lock on the caller's thread, as the shift
  does. No new thread.
- **The reach owed** is computed on the bake thread's books (ADR-0083) and sent with the
  pre-roll's state. It is not read from the mirror on the render thread.
- **A covered face shows up to the cover cap in a closed room** until its bake lands (Phase
  7, owner question 2). The cap bounds the leak; it does not remove it. Before the roof's
  tops are mirrored the face is not covered and reads the parent whole, which is the
  provisional state below.
- **A provisional sky still shows until its columns are final** (Phase 6b). The glow of run 9
  lasts until the streamer has mirrored the hall's roof and the catch-ups in view land. By
  arithmetic on the loaded readings (the first frame with the wait on against off) that is
  about 8 s after the first frame, a guess until Phase 6b reads it. Removing it needs tops the mirror has not seen, which is the backlog's.
- **The 48-run reading's time** (Phase 3) is about an hour in batches. If the first batch
  projects past 20 minutes a batch, the poses shrink to G2, FF, CS and DW first (the owner's
  rule on hours-long runs).

## What this plan does NOT do

- **A LOD chunk from the coarse path** (the backlog's "A LOD chunk is a full generation,
  mipped"). That stays in the backlog with Plan 0033's render half.
- **Cut any plant part.** Phase 1 names a part or not, and a cut is a Plan 0122 or Plan 0116
  amendment.
- **Change the key light's far estimate.** Under the default `KeyFar::Column` no record is read
  (ADR-0082).
- **Change the live queue's slice or order in flight.** That backlog entry is re-read by Phase
  5 and stays parked unless the window still finds the drain slow.
- **The flight's near shell** (`full_first`, Chebyshev 2, owner "keep 2" in ADR-0046's
  Outcome) stays unless the owner answers question 1 otherwise.
- **The workers' image cap** (the backlog's "A long pre-roll fills the workers' image cap").
- **Remove the provisional sky.** Phase 6b shortens it. Tops seeded ahead of the mirror, or
  a re-bake as each top arrives, is the backlog's "A provisional sky glows in a closed hall".
- **Change the exposure.** Run 10's cause is ADR-0033's amendment's, on main.
- **Windows.** No Windows run is planned (owner, 2026-11-15).

## Owner questions (answered at the go)

1. **The flight's near shell.** The owner's answer 2 shrinks the pre-roll's near set.
   **(A, recommended)** Leave `full_first` at 2 in flight; the window can try `--full-first 1`
   as a side run. (B) Shrink both to 1 together.
   **Answered 2026-12-02 (owner, at the go): (A).** `full_first` stays 2 in flight; the
   window tries `--full-first 1` as a side run.

2. **What a covered face with no record shows until its bake lands** (asked 2026-12-05,
   open; the dev proceeds on (A), and (B) is the same code with the constant at 0). A parent's
   mean cannot tell a floor from the roof over it, so a closed room on the surface read 0.50
   to 1.0 against a record of 0 until its bake landed.
   **(A, recommended)** Cap a covered face's value at 0.15: a closed room shows a dim sky
   (at most 0.15) for that time, and ground under crowns keeps its lift.
   (B) A covered face reads 0: no glow in a room, and trunks and ground under crowns are black
   until their bake, as before this plan.
   (C) Bake two means per direction, covered and open, so a room reads its own kind: the right
   answer, a record-format change and its own plan (the backlog's "A parent's sky mean mixes
   covered and open faces").

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log. The dated sections at the end of this plan are from before this rule.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-04 | architect | 6 | Closed with the owner's picks; run 9 named as provisional sky bakes, run 10 as the exposure ceiling the owner has since removed. |
| 2026-12-04 | architect | 6b (new) | A catch-up whose column tops did not move is dropped, and a due one in view bakes ahead of the first bakes; the column wait stays off. |
| 2026-12-05 | architect | 6b | Done-when 3 restated to what the roof test guards (the record's replacement); the order stays the CPU test's. The outdoor poses' unread lines are named for the close. |
| 2026-12-05 | architect | 7 | The cover cap: a covered no-record face reads at most `COVER_CAP` (0.15) from summaries; bars 1 and 3 restated on it; the sky-ray rows inert under `held`, live under `seeded`; owner question 2. |
| 2026-12-05 | architect | 7 | Takes the roof test's rename and bite, and the stale source-word decoders behind the inherited `gpu_sun` failure (Phase 3's change to w over 32). |
| 2026-12-04 | architect | 7 | Names the picked defaults (`full_first` follows `DEFAULT_NEAR`), the arms' expiry rule of 2026-12-04, and Phase 6b's gated test as the guard for wrong baked records. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to the readings log, `docs/plans/logs/0124.md` (created by the
> first phase).

| phase | owner | state | commit |
|---|---|---|---|
| 1: the per-part spike and the workers' pace | dev | done; verdict: parts named (roots by ms; leaves, trunk and scaffold, thin branches by surface bricks), to the architect; deviations in Notes | 613b8cc3 |
| 2: the no-record reading and today's baseline | dev | done; stop rule fired (black where lit 0.2382 at G2, 0.3750 at G3, of the landed rows), to the architect; deviations in Notes | 280d2451 |
| 3: the sky chain and the graded horizon as arms | dev | done (exploration, under the amendment of 2026-12-04); candidate by the rule: `parents held`; floor stop not fired; the landing bar and the held-change line read over, to the architect; deviations in Notes | 52a14043 |
| 4: the light reach streamed first, the loading screen | dev | done but one reading over its bar: with the footprint the G2 runs read it whole at full load 2 048 to 2 052 (bar 2 041; FS 2 034 to 2 040), to the architect; deviations in Notes | 5c90fa4c |
| 5: the near set at Chebyshev 1, and the flight | dev | done (exploration); K(near 1) on fast starts 1 203 (G2), 1 205 and 1 196 (FS) against 1 255, take max 1 191 in all six; every timed run loaded; deviations in Notes | 29bdc56a |
| 6: the owner's window | human | done 2026-12-04; picks: `parents held`, near 1, footprint on, full-first 1, `--coarse` default; runs 9 (castle nave too bright) and 10 (streamed cave too dark) named wrong, to the architect | f8a56915 |
| 6b: catch-ups that change nothing go, the rest first in view | dev | done; run 9: first still under .01 at frame 300 in 3 of 3 against the base's 8 999, 8 999 and none; roof test does not bite on the order; one inherited `gpu_sun` failure; deviations in Notes | a0c59178 |
| 7: the picks as defaults, tests and docs | dev | stopped at bar 3 (the closed box read its level-2 parent, 0.50 over 0); decoder `f813a1a8`, roof test `8d231cc1` | 8ad9f2c9 (wip) |
| 7 (as amended 2026-12-05): the cover cap, bars 1 and 3, the sky-ray rows | dev | done; slab 0.1499 and room 0.1499 over 0 at level 2, the bite fails at 1.0 and 0.5020; gpu tier 371 of 372 then `gpu_queue`'s near pin restated; no golden moved; deviations in Notes | committed with this row |

### Notes

Readings: [`logs/0124.md`](logs/0124.md).

- Phase 1, names and drift: the face listing is `svet_render::internals::{face_classes,
  list_world_chunk}`; the reading writes its worlds through `svet-world`'s `test-support`
  (`ChunkStore::insert`). Stamping, drape and footing run inside `svet-world`'s
  `PlantedSource::plant_chunk`, so with no scope in `svet-world` the dump reads them as one: the
  `source: planted chunk` scope's self time around the hills' `source: hills chunk` (terrain and
  region ground). `StreamStats` counts no completed loads by tier; the paces are the dumps' scope
  calls (a full load is a `stream: prepare chunk` call).
- Phase 1 deviations: the reading lives in `apps/flythrough/tests/planted/parts.rs`, a module of
  the `planted` binary (`parts::reading::giant_parts`; `planted.rs` stood at 1 927 lines of the
  2 000 cap), with `reading::core_of` made `pub(crate)`. The scopes needed rows in
  `apps/flythrough/src/profiler/names.rs` (its table test), and the prep scope a wrapper in
  `apps/flythrough/src/setup.rs` (`ScopedPrep`). The ms are read over a 768-chunk column (the
  crowns reach 6 chunks over the surface) beside the 64 surface chunks; the giants are variant 0
  of each row, alone at the grove core; the grove block leaves the part out of the giants only.
  The reading took 177 to 228 s, not 20 to 60 s. Its first run is void (its whole read 220 ms
  high; no control); a control row and a second read of the whole were added. The near dumps
  hold no full load (the full ball lands before the first drawn frame) and the bare hills' none
  at all (its pre-roll ran 18 s), so four `--pre-roll off` dumps (240 and 600 frames) read the
  paces, all with `--profiler-dump-all`.

- Phase 2 deviations: no shader or `svet-render` change. The shown `e` is read from the
  visibility pair's r (`debug::visibility_pair`), the source from the moments' word
  (`debug::moments`), both on the copy frame 60 wrote, read after frame 61's submit; the code is
  `apps/flythrough/src/run/no_record.rs`, with `Run::resident_now` made `pub(crate)`
  (`run/settle.rs`), the `Run` field set in `app.rs` and `test_support.rs`, the headless check
  called from `cli/parse.rs`, the rows' path on `Args` (`cli/mod.rs`) as
  `--read-no-record-rows PATH` (a second flag), and a parse test in `cli/tests/outdoor.rs`.
  The sources today are own summary, column, no value (ray) and a prior under a ray; no
  neighbours, L1, L2 or horizon source exists yet. `r` counts where the word turned a fresh
  record and the hit moved at most 1.5 voxels; a line also reads every row at a record
  whatever its move. The drain's end is no job and no full chunk without a block (coarse
  chunks left out) for 30 frames with residency full, not `--pre-roll-stepped`'s (which steps
  the pre-roll alone; the runs pass it). All readings on the RTX, not lavapipe. G2's yaw and
  pitch (270, -15) were picked from four probe stills; DW's dig landed before frame 60 at
  `--dig-at 30` and was re-read at `--dig-at 58` (0 rows both times). The CPU unit test lives
  in the module (`run::no_record::tests::figures_by_hand`).

- Phase 3 deviations: files beyond the list: `crates/svet-render/src/horizon.rs` (the Rust
  mirror of the walk and the graded form, compiled for the tests alone), `src/layout_tests.rs`
  (its constants checked against the shaders), `src/frame/compose.rs` (the prelude's rows),
  `src/settings/fields.rs` (the re-exports), `apps/flythrough/src/hud/modes/sky_words.rs` (new:
  `hud/modes.rs` stood at its 1 200-line cap, `write_key_far` moved there beside the new
  words), `apps/flythrough/src/run/no_record.rs`, `run/frame.rs`, `run/hud_live_tests.rs`,
  `cli/mod.rs`, `cli/tests/outdoor.rs` (the rig's arms and steps, the flags' wiring and
  tests). `frame/settings.rs` at its cap: the `LIGHTING2_*` bits and `flags2` moved to
  `frame/settings/sky_light.rs`; the arm takes `Params::lighting2` bits 7 to 9, the hold bit 10.
  No key: the debug page's `no record sky` (cycles the arm) and `no record hold`; their row
  text is `sky n/r chain held` (no colon); the menu's palette types no `/`, so the names spell
  it out. The default hold is `seeded` (`binary seeded` is today's picture); `binary held` is
  the column held. Under the `parent` missing-light mode no arm holds (the mode's exclusion
  kept). The source word rides the moments' w over 32, not 16 (words 7 to 11 added). The
  reset pair's seed weight picks SEED_COLUMN by "no record" instead of "no estimate" (the same
  pixels before the arms). At a record pixel with no history inside a landing's source fade the
  pair's r now holds the faded visibility (the shown value the reading reads); with light
  history on that r is the next frame's history. The rig: `--read-no-record-arms` (the five
  arms drawn on frame F's one state before its own encode), `--read-no-record-steps` (every
  drain frame read; `.steps.tsv` beside the rows), the drained read at F's jitter phase. OH and
  FF at F 60 read 0 and 3 rows; F 5 reads (FF5, OH5) are added beside them. The landing line
  and the held-change line read over their bars (readings log); not split. The CPU
  horizon test of the wall reads the facing half's terms under 1e-3 and the whole at the two
  sectors along the wall, 0.0381.

- Phase 4 deviations: files beyond the list: `crates/svet-render/src/bake/footprint.rs` (new:
  `reach_footprint` and `reach_owed` with their tests; `summary.rs` stood at 1 148 of the 1 200
  cap), `bake/mod.rs`, `bake/queue/split_tests/start.rs` (the `Near` state's new fields),
  `apps/flythrough/src/cli/mod.rs`, `cli/parse.rs`, `cli/loading.rs` (the flag
  `--reach-first on|off`, off by default until Phase 7; `cli/flags.rs` stood at its cap),
  `cli/tests/outdoor.rs`, `run/loading/pre_roll.rs`, `src/streaming.rs` (`ReachWatch`: the
  ordinal of the full load that made the footprint whole, over every loading stage; the
  pre-roll's own line fired only at its first step, after the ball had landed). The footprint
  and its order test support live in `svet-world`'s `stream::residency` (`Footprint`,
  `QueuePlan` under the `stream-oracle` test feature, `Streamer::priority`). `PreRollState::Near`
  carries `reach_of` beside `reach_owed`; `PreRoll::steps` added. The owed count reads
  `QueueView::resident` (the streamer's full set) on the caller's thread. The readings are
  loaded, not quiet (every bounded quiet wait timed out), and rep 1 ran on a cold pipeline
  cache.

- The still-hit re-read (the amendment after Phase 3, run under the one after Phase 4): a plain
  release at `bf3853e5`, one loaded batch. The landing bar misses in all three still-hit runs
  (0.2480, 0.2597, 0.3262 against 0.01); the validity line holds in S1 and S2, and S3's guard
  trips (95 % of the control excluded). Every first landing counts as `fallback`. Stopped there:
  the take-order counter, the 12-run re-read and the split run were not taken (readings log).

- Phase 5 deviations: a file beyond the list, `apps/flythrough/src/run/frame.rs` (under
  `--read-no-record F` the glide stops after frame F's move, so the flight's reads at 10, 30 and
  50 s drain under a still camera), with its line in `docs/flythrough.md`. The flight flies G2's
  eye at pitch 0 (the glide follows the camera's forward). Every run passes `--full-first 2`.
  The quiet gate timed out before every timed run (four lanes; 180 s, then 60 s): all readings
  loaded. Phase 2's figures over the ring: the ring holds rows only at G2 with `--near 1`; at FS none in
  either arm. The owner's `--coarse 0` count pair was added at G2 (readings log). The Status
  line was shortened and the owner-answers label rewritten for `check-plan-size` (orchestrator).
- Before Phase 6 (orchestrator, the rehearsal's loud lines): the banner and mode rows name the
  window's flags in their own words: `no record sky ARM, no record hold HOLD` (off the default;
  the debug page's rows always), `full first N`, the grown source as `trees NAME, tree form
  grown[, woods sizes|biomes]`. With the window's flags the start banner wraps to 12 rows
  (11 before) against `BANNER_ROWS` 9, which only the switch test asserts at its own flags.

- After Phase 6 (the orchestrator's ask): runs 9 and 10 read headless per sky arm, the column
  wait and `--sky off` (readings log, "Runs 9 and 10 read headless"). No code changed.
- Phase 6b deviations: the stamp is a hash of the footprint's column versions (each a hash of the
  column's flushed texels), not a summed change count; files beyond the list: `gpu_world/mod.rs`,
  `bake/queue/shadow.rs`, `run/queue.rs`, `run/loading/pre_roll.rs` (the `cleared` count), and
  `crates/svet-render/tests/gpu_sun.rs`. `a_provisional_bake_is_caught_up` counts the floor's
  re-bake by its stored block changing, not by its due track (a due catch-up in view opens and
  lands inside one step); claim and bar unchanged, 1 on tip and base form. The roof test of
  done-when 3 passes on the base form too (no ready first bake competes in its rig): it guards the
  floor's record, not the order. `gpu_sun`'s `a_face_with_no_record_reads_its_own_summary_or_the_column`
  fails on tip and base form (inherited). `check-budgets.mjs` is not on this branch. The castle
  reading ran plain binaries with a private shader cache and no `--profiler-dump`; the outdoor
  poses never reach `in view 0 waiting` in 1 800 frames, so that line is not read. Every reading
  loaded.
- Phase 7 deviations (stopped at bar 3): the footprint's default is set in `cli/parse.rs`, not
  `setup.rs`; a fourth stale source-word decoder (`run/queue.rs`'s drain share) also calls the
  shared one; `pair.wgsl` names its divisor `SOURCE_SCALE` for the layout test; `gpu_sun`'s
  no-record test pins `binary seeded`; `gpu_loading` holds no near count to restate (no pin
  moved); `gpu_no_record`'s release re-inserts the held chunk so the mirror notes it.
  `docs/flythrough.md`'s rows and the nfr readings are written; no golden outside the decoder
  binaries was run or re-blessed, and the gate tier was not run.
- Phase 7 deviations (after the amendment): `COVER_CAP` is declared in `frame/readings.rs`
  (re-exported through `svet_render::debug`); `gpu_queue.rs`, not in the phase's files, sets
  `near: 2` in `the_queue_runs_near_first_and_within_its_samples` (under `DEFAULT_NEAR` 1 it
  opened `[2, 3, 1, 4, 5, 0]`); `gpu_no_record`'s bars 2 and 3 read 6.1 and 6.6 s loaded, over
  the plan's 6 s and under the 10 s line; `cargo deny check` fails on `wasmtime` 49.0.7's
  advisories (main's lockfile too). The gate tier was not run (the close's).

### Close triggers

## Followups

## Amended 2026-12-03 (orchestrator, routed from Plan 0115's amendment of the same day)

Two items join this plan's near-wait work, to be placed as phases by the architect before the lane
starts: (1) **LOD-only chunks answered undecorated**: a `WorldSource` hook for an LOD-only load
whose default is `chunk`, answered by `Vined` (and any decorating source) from its inner source,
so the about 40 700 LOD chunks of a residency skip the vines' pass they then mip away (an ADR:
the rejected alternative is decorated mips; the cost is vines appearing at promotion to full).
(2) **The vines' default flip** (`--vines`, off since 2026-12-03) as a verdict of this plan's
window, against a wall-time bar on the switched pre-roll, read with the reach streamed first.
Also read the start's fast/slow race (backlog, "A race in the start") before pinning the order.

## Amended 2026-12-04 (architect, pending the owner's confirmation in the morning)

**Choice (a): Phase 2's expectation and Phase 3's bars are restated on what the readings show,
and the lane may run Phase 3 tonight.** ADR-0103's decision stands (the chain, then a graded
column horizon, held with no ray, the landing faded). What the stop rule caught is a mis-set
bar and two mechanism facts the review and the ADR's context read wrong, not a different
defect. This reading is of the code at `280d2451` and of the rows under `live/p2/`.

**What the code shows.**

- **No pixel shows a ray's value.** `Lighting::light_history` is off by default (ADR-0082), so
  `Params::history` bit 0 is clear, no lighting pixel takes history, and `pair_step`
  (`pair.wgsl`) returns its reset branch every frame: the pair is `column_estimate`'s 0 or 1,
  and the frame's sky-ray sample is discarded. The light pass still casts that ray. This is why
  every `e` is exactly 0 or 1. The review's "the live sky rays then pull it toward the truth"
  and ADR-0103's "the short reprojected history keeps the seed" have the mechanism wrong; the
  seed is all that shows, at a still camera too. The ADR's Context is corrected in its Outcome
  at acceptance; the decision is untouched.
- **"ray (no value)" is the right word, read literally.** `store_sky_fallback`
  (`temporal.wgsl`) is the chunk's own summary only: Plan 0094 took the neighbours out of the
  sky, the parents were never in it, and `LightHooks::column_prior` is off. A face in an
  unbaked chunk has no summary, so its source is `SOURCE_NO_VALUE` and the ray is cast. The
  full chain (`store_fallback`: own, neighbours, L1, L2) exists and is read for the stored part
  (the emissive and lamp light), not for the sky. The reading does not misattribute; the word
  names the ray that is cast, not the value that is shown, which is the column's.
- **No landing fades today.** `no_ray_fade` fades only where the pair's history is taken, and
  with no light history it never is. The only fade that works without pixel history is
  `source_faded` (`Lighting::source_fade`, `Params::history` bit 4, off by default): it mixes
  from `column_estimate` to the record over `FADE_F` frames from the block's
  `STORE_LANDED_AT`. A held chain value changing (a neighbour's summary or a parent landing)
  is a step today.
- **The record's estimator is cosine-weighted about the face's normal, below the horizon
  blocked** (`bake.wgsl`: `cosine_direction(nf, ..)`, `open = d.z > 0.0 && sky_ray_open(..)`).
  A vertical face on open flat ground records 0.5, not 1. `above_column` ignores the face's
  orientation, so it shows 1 there.

**The three questions, answered.**

1. **Yes, the defect is ADR-0103's: a binary answer where a graded one is needed.** It is
   symmetric, and the binary carries almost no information: over the landed rows the faces
   shown 1 have a mean record of 0.217 (G2), 0.197 (G3), 0.257 (TN), and those shown 0 of
   0.148, 0.164, 0.170. Of G2's faces shown 1, 193 of 3 430 have a record over 0.5. Of its
   faces shown 0, 77.6 % have a record of at least 0.05 (78.4 % at G3, 86.7 % at TN). Black
   where the drained frame is visibly grey, and white where it is dim, in about the shares the
   column test splits the rows (63 % and 37 % at G2).
2. **Every row reads "ray (no value)" because the sky's chain is the own summary alone and an
   unbaked chunk has none;** the chain's further steps are not consulted for the sky, by Plan
   0094's rule. The shown value is the column's seed because no pixel keeps history (above).
3. **The reading is sound in kind; three things in it are mis-set for Phase 3.**
   - **The 0.15 cut.** Black where lit (`e < 0.05`, `r >= 0.15`) is bounded by the share
     shown 0 (0.63 at G2), so "well over half" could not be reached, and these scenes' records
     sit under it (mean `r` 0.17; by tenths most rows under 0.2). The trunk's drained grey is
     0.05 to 0.15 at 2 368 of G2's 5 923 rows shown 0. The bar was the guess that failed, not
     the review's reading of the black.
   - **The landed criterion.** At G2, 14 679 rows read a fresh record at the drained read, but
     only 9 353 count as landed: 5 326 rows' hits moved over 1.5 voxels under a still camera.
     The likely causes are the lighting grid's jitter phase at silhouettes and grazing faces
     (leaves, trunk edges) and LOD-to-full promotions between the reads (a guess; not split).
     G2b's every-record line (black where lit 0.197 against 0.151 landed) says the bias is of
     the same order as the figures. The drain rule (30 idle frames, residency full, coarse left
     out) is sound.
   - **The state at F depends on the load.** G2 read 14 942 no-record pixels and G2b 5 048
     with the same flags: the stream workers' progress by frame 60 differs. Arms read in
     separate runs are compared on different pixel sets.

**One consequence for the horizon's form (inside the ADR, which leaves the form to Phase 3).**
The graded horizon must estimate what the record estimates: the cosine-weighted share about
the face's normal of directions above both the horizontal and that azimuth's column-map
horizon. For an up-facing face under a horizon at elevation `t` on every azimuth that is
`cos^2(t)`; for a vertical face it is `1/2 - t/pi - sin(2t)/(2 pi)`. ADR-0103's worked trunk
case (`t` = atan(300 / 130) = 66.6 degrees, the face vertical) reads **0.014**, not the
ADR's 0.0825 (which is `1 - sin t`, an unweighted share for an up face). So under a giant's
crown the horizon alone is black by the 0.05 cut. The trunk's grey must come from the chain's
parents. This is the ADR's own stated risk ("under a crown it stays dark"), sharper; the
window judges it, and the floor arm below says what a constant would have done.

**Phase 2, restated (done; no re-run).** Read: today's binary seed is shown at every no-record
pixel at every frame (no light history), exactly 0 or 1. Its error is symmetric, with mean
`|e - r|` 0.35 to 0.47 and p95 0.91 to 0.94 at G2, G2b, G3 and TN. The column test barely
separates bright records from dim ones. These rows are context. Phase 3 re-reads the baseline
as its `binary` arm on the corrected rig.

**Phase 3, restated.** Phase 3's text holds except where this list changes it.

- **The rig reads every arm on the same state.** With no light history each frame's lighting
  is its own, and headless the live queue runs in lockstep. So, at frame F, the reading renders
  the lighting under each arm in turn with the queue and the stream not stepped between them.
  It keeps one row set and one `e` column per arm, and reads `r` once after the drain. If that
  cannot be wired in the frame loop at a reasonable cost, each arm runs three times per pose
  and the log gives the spread. The drained read is taken at a frame with F's jitter phase
  (frame count congruent to F modulo the phase count), so the 1.5-voxel test checks, rather
  than filters. The log still prints the every-record line beside it.
- **A fifth figure, dark where lit:** the share with `r >= 0.05` and `e < r / 2`. The four
  figures stay as written. Today's values from the Phase 2 rows: G2 0.491, G2b 0.463, G3
  0.497, TN 0.416, CS 0.
- **The form is the bake's estimator** (above). The CPU test's cases become: a face on open
  flat ground facing up reads 1.0; a vertical face there reads 0.5; a face at the foot of an
  infinite wall facing it reads 0.0 on that azimuth's half; an up face under a uniform horizon
  at 45 degrees reads 0.5 (`cos^2`); ADR-0103's trunk case, vertical, reads 0.014 within 0.01.
  N stays 8 (the guess).
- **The arms:** `binary`, `chain`, `parents`, `horizon`, and **`floor`** (the chain, then a
  fixed 0.3: ADR-0103 Alternative A) as a reference arm read always, not only on a cost miss.
  It tells whether the horizon carries information a constant does not.
- **The hold:** `held` only in the matrix. Under the defaults `seeded` is the same image as
  `held` plus the ray's cost, since no history keeps the ray's sample. The `seeded` setting
  stays. It is read once, at G2 with `--light-history on`, as a side line.
- **The landing fade works without pixel history.** The held arm's landing rides the
  store-side fade from the block's `STORE_LANDED_AT` (`source_faded`'s mechanism), its
  `before` the arm's value at the hit instead of `column_estimate`. It is read with that fade
  on. Plan 0131 later moves the landing fade into the light pass; this phase does not
  pre-empt it. A change of a held chain value while the face stays unbaked (a neighbour's
  summary or a parent landing) is read, not barred: the largest one-frame change among rows
  that stay no-record over the drain, and how many rows step by more than 0.1. Over 0.1 at
  more than 1 % of rows goes to the architect with the window's notes.
- **The poses:** G2, G3 as before. **FF at `--pre-roll off`** (at `near` it read no rows: the
  pre-roll baked everything in view). TN as before. **CS at both `near` and `off`** (55 landed
  rows at `near` is too few to guard). **DW is dropped:** a dig's chunks keep ADR-0082's path,
  which none of the arms changes, and both reads gave no rows. **OH**, new: the bare hills
  (`--trees none`, the forest spawn's eye, pitch -20, `--pre-roll off`), an open pose where a
  constant is too dark.
- **The candidate rule:** among `chain`, `parents` and `horizon`, those whose bright where
  dark at CS (both reads) and TN is at most `binary`'s plus 0.01, and whose dark where lit at
  OH is at most `binary`'s plus 0.01. The candidate is the one with the lowest mean `|e - r|`
  summed over G2, G3 and FF. Within 0.01 of that sum, the lower dark where lit over the same
  poses wins. It must also read mean `|e - r|` under `binary`'s at G2, G3 and FF. If no arm
  passes, the window shows the best two with their figures and the architect is told.
  **If `floor` passes the same guards and beats the candidate's sum by more than 0.02, the
  lane stops and goes to the architect** (the ADR's rejected alternative winning reopens the
  decision for the owner).
- **The cost line** is unchanged. It is read against `binary` as built today, which casts the
  ray.
- **The runs:** 7 pose reads with every arm in each, about 1 to 4 minutes each (G3's drain is
  the longest, 3 min 41 s at Phase 2), under 20 minutes a batch. Plus the G2 side line and the
  cost dumps.

**Phase 5's and the close's uses of "Phase 2's black where lit"** read dark where lit beside it.

**Phase 1's named parts** (roots by ms; leaves, trunk and scaffold, thin branches by surface
bricks) are not answered here. They go to the Plan 0122 or Plan 0116 amendment the phase
names. Nothing in Phases 3 to 7 waits on them.

**For the owner in the morning:** confirm (a) as written. **The recommended option is to
confirm.** The alternative (b) is to stop and reopen ADR-0103 for the fixed floor now, on the
rows' evidence that the binary is near noise in the forest. Phase 3's `floor` arm measures
exactly that, with the enclosed and open guards, so the reopening waits on its reading.

## Amended 2026-12-04 (architect), after Phase 3's landing and held-change lines

**Decision: the two lines read mostly FSR 2's jitter, not the landing. Their bars are
restated on still hits and re-read once before Phase 5. ADR-0103's decision and Phase 3's
candidate (`parents held`) stand.** What is left after the jitter is two parent-record effects
that Plan 0131 already owns. This amendment rides on the earlier one (option (a)), which the
owner has not yet confirmed. If the owner picks (b), this one is moot. This is a reading of
the code at `52a14043` and of the rows under `live/p3/`. No GPU run was taken for it.

**What the lines measure.** `Steps::push` (`run/no_record.rs`) compares a lighting pixel's
shown value on consecutive frames. Each frame sits at a different FSR 2 jitter phase (18 here).
The hit may move up to 1.5 voxels, and the rows lie 416 to 1 243 voxels out (median 576), where
a lighting pixel spans a few voxels. With no light history, each frame shows the record or the
held value at wherever that phase's hit lands, which is a different cell, face or chunk from
the frame before. FSR 2 accumulates those jittered samples, so the screen does not show them
as steps. The rows say so (`G2land2`/`G2land3.steps.tsv`):

- The frame of a row's largest change is spread across the 18-frame window (91 to 285 rows a
  frame, of 3 396). One landing step would sit at +0.
- Over the rows over the bar, the largest change divided by `|before - r|` has a median of 1.2
  and a p90 of 7.4 to 7.9. Half of them move by more than the whole landing difference, which a
  fade cannot do.
- 1 009 of the 1 333 rows (`G2land3`) whose `before` is within 0.02 of `r` still move by more
  than 2/255.
- Among adjacent lighting pixels whose hits lie within 1.5 voxels (115 pairs, indicative), the
  drained baked records differ by more than 0.1 at 25 %. The held values differ at 16 % with no
  source change. That is the same order as the unbaked line's 32 %: a baked pixel under the
  same test would read over it too.

**What is left, read from the code (not yet split by a reading).**

1. **The landing's `before` moves at +0.** `no_record_before` (`pair.wgsl`) is re-read every
   frame of the fade. From the landing frame on, the chunk's own summary is in its level-1 and
   level-2 parents. So under `parents` the value the fade starts from jumps, or switches from
   the horizon to level 1 where the chunk is its parent's first baked child. The jump carries a
   weight of 15/16. Rows over the bar peaking at +0: 399, against about 179 if spread evenly.
   ADR-0053's rule (the from is read before the block's summary joins the chain) is what Plan
   0131 Phase 3's `FADE_CHAIN` stores.
2. **A held parents value steps while unbaked** when a child of its parent lands: a new mean,
   or the horizon switching to level 1. Today this is unfaded by design. Plan 0131's owner
   question 2 decides the parents' `step` or `fade` by measurement near no-record faces.
3. **A later block of another layout lands unfaded** (`LANDED_UNFADED`, the landing word
   kept), and `source_fade_weight` is per chunk. The logs do not count either.

**Phase 3's bars, re-read on still hits.** This is dev work and exploration. It goes before
Phase 5, and Phase 4's CPU work may go first. The GPU runs wait for the perf lock and a quiet
machine (Plan 0128's quiet gate has priority).

- **Files touched:** `apps/flythrough/src/run/no_record.rs` (its tests beside it), and the
  readings log.
- **The rig:**
  - The steps read counts the row-frames whose hit moved more than 0.01 voxel and does not read
    them.
  - A **control set**: the lit pixels holding a fresh record at F, every 4th one, at most
    20 000. They are read by the same steps: largest one-frame change, and counts over 2/255
    and over 0.1.
  - While unbaked, a change is counted apart where the source word switched at that frame and
    where it did not.
  - At the landing, rows over the bar are counted at +0 apart from +1..+18.
  - The drain prints the queue's `landings` counters (refaded, fallback, unfaded, bare).
- **The runs:** G2 as `G2land3` (`--no-record-sky parents --no-record-hold held --source-fade
  on --read-no-record-steps`) plus `--jitter-phases 1` (one constant offset, so a still camera
  holds every hit), three times. Then once at the default phases with the control set, which
  reads the jitter's baseline on baked pixels directly. That is about 2 minutes a run, one
  batch.
- **Bars (still hits):**
  - **Validity:** the control set has at most 1 % of its rows over 2/255, apart from rows in
    chunks a refade landed in. Over that, the rig is not reading what it claims: stop.
  - **The landing:** over the landed rows, those whose largest change at +1..+18 exceeds
    `|before - r| / 16 + 2 / 255` are at most 1 %. Rows over it at +0 are read, not barred
    (residue 1). Their count and largest excess go to Plan 0131's Phase 3 reading.
  - **While unbaked:** not a bar of this plan (residue 2). The split by word switch goes to
    Plan 0131's Phase 3 reading as its traces near no-record faces, and into the window's
    notes.
- **Stop rule:** if the validity line or the landing bar misses in any of the three still-hit
  runs, the lane stops and goes to the architect with the split (the per-offset counts, the
  `landings` counters, ten example rows). No variant is tried. If both hold, `parents held`
  goes to Phase 5 and the window as Phase 3 picked it.
- **Phase 7's landing test** (`gpu_no_record`, the slab's floor) reads with the jitter phases
  at 1. On jittered frames its bar would read the floor's cells, not the fade.

**Owed to Plan 0131 (its architect, at its start; not this lane):** under a held no-record arm,
`FADE_CHAIN` must carry the arm's store part (`parents`: level 1, then level 2) as read before
the block's summary joined, with the horizon per hit where neither holds the direction. Today's
`store.light.chain` is the mode's chain (own, neighbours, level 1, level 2), not the arm's.

## Amended 2026-12-04 (architect), after Phase 4's footprint reading

**Decision: the footprint's order is right, and the "+8" bar was mis-derived. The proposal is
to move the bar onto the order the workers take jobs, and to judge the completion count as a
ratio against the run without the footprint (owner to pick, question 2 below). The near stage's
0.70 ratio is read only on runs where the streamer still paces the pre-roll. The slow pre-rolls
are the backlog's "race in the start", not this phase's defect.** This reads the code at
`a1c84e2a` and `live/p4/`. No GPU run was taken for it.

**The cause, confirmed from the code and the rows.**

- A worker takes one load at a time, under the queue's lock, in key order (`stream/workers.rs`:
  `q.jobs.pop()`). The results channel keeps the send order, `absorb_done` pushes `ev.loaded`
  in that order, and `ReachWatch` counts in it. So K is the ordinal of the load in completion
  order. On a still start nothing re-keys a job that is already taken.
- The "+8" holds only if every job takes the same time. While the last footprint load runs,
  the other 7 workers each finish about `t_last / t_mean` loads. With a mean of 2.7 ms and
  single calls of 14 to 31 ms, that is up to about 36 to 80 loads, not 8.
- The overshoot belongs to the pose, not to the footprint. With the footprint it was G2 18, 19
  and 15 and FS 7, 2 and 1. Without it, past the pure order's last footprint job (2 889), it was
  G2 7, 8 and 11 and FS 2, 1 and 1. G2's tail chunks (crowns) are the slow ones in both arms.
- K_on / K_off by rep: G2 .708, .708 and .706; FS .706, .704 and .704. The arithmetic gives
  2 033 / 2 889 = .704.
- In 10 of the 12 runs the player saw no K at all. The first poll of the residency stage took
  the whole flood in one batch: K's time is within 85 to 154 ms of `near residency`, and the
  pre-roll's first step found 17 077 (FS on 3: 12 621) chunks resident.

**Phase 4's bar, restated (owner to pick; recommended (a)).**

- **(a)** Two parts:
  - **The take order, the bar.** `svet-world` numbers each full job as a worker takes it (an
    ordinal on the full load in `StreamEvents`, beside `loaded`). In every run at both poses,
    the footprint's last job is taken at ordinal at most 2 033, and no outside load is taken
    before a footprint load.
  - **The completion count.** It is a bar as a ratio: K_on / K_off is at most 0.75 at each
    pose, as the median of three. The run also prints, for the footprint's last-completing
    load, its take ordinal and the take ordinals of the outside loads that completed before it
    (expected: all over 2 033). This confirms the cause in the run itself.
- **(b)** Widen the margin to 2 033 + 64. This is a number taken from this machine's chunk
  times, and it moves with the planting.
- **(c)** The CPU tests are the bar, and K is a reading.

Phase 5's "at most 1 191 + 8 = 1 199 against at most 2 041" is restated the same way: taken at
most 1 191, and K(near 1) / K(near 2) at most 0.65 (the arithmetic gives 1 191 / 2 033 = .586).
The re-read takes the batch's 12 runs again with the counter. Under (a) the re-read's bar
replaces the old one. The counter is a reading tool whatever the owner picks, so the lane builds
it now.

**The slow pre-rolls (the dev's second note).** These are the start's fast and slow modes
(backlog, "A long pre-roll fills the workers' image cap, and a race in the start"; Plan 0122's
log, "Why the profiler build's steps are long"). In the slow mode the pre-roll's unbudgeted
mirror sync and the queue's scoring work through the whole flood each step. Here the trigger is
device creation and pipeline build under load (1.1 to 26.8 s, with a cold pipeline cache in rep
1), which lets the streamer finish the ball first. The two fast runs had the device ready in
1.43 and 1.11 s, with the frame's pipelines in 79 and 76 ms.

The slow runs, against the fast ones:

| | slow runs | fast runs |
|---|---|---|
| Candidates scored a step | 41 to 63 thousand | 8.6 and 9.8 thousand |
| Mirror changes a step | 57 to 103 thousand | 9 and 19 thousand |

Both counts come from the first frame after the pre-roll, an indication only. No dump covers the
loading. The slow mode is not this phase's defect, since both arms show it alike. It is a
start-up defect a player meets: a first start on a cold pipeline cache, or a slow machine, gets
the slow mode, at 8 to 15 times the fast mode's near wait. That is more than Phases 4 and 5 can
save.

- **The 0.70 ratio** stays a reading. It is read only on fast-mode runs: runs whose pre-roll's
  first step finds fewer than 2 897 chunks resident full. Slow-mode runs are listed apart and
  not counted. If three tries per arm and pose find no fast run, the log says the ratio is not
  readable and the lane moves on.
- **One split run** (owner question 3 below decides where the fix lives): one profiler build
  run at G2 with the footprint, `--profiler-dump-all`, that loses the race. Retry up to three
  times, judged by the resident count at the first step. `profile-top.mjs` ranks the loading's
  scopes against Plan 0122's slow dump (sync, `write bricks`, `pack slot`, `note columns`, open
  jobs, score candidates). The reading goes to the readings log and the backlog entry. This
  plan builds no fix.

**The still-hit batch (`live/p4/still.sh`) can run now**, before the owner's pick and before
Phase 5. It reads Phase 3's rig with the footprint off (the default), so this bar does not touch
it. It reads image values, so a loaded machine is disclosed, not waited out. Two conditions:

- **Rebuild first.** `live/p4/flythrough-p4` was built at 04:54, before `a1c84e2a` was committed
  at 06:01, as a profiler build. Rebuild a plain release at `a1c84e2a` and point the script at
  it. The profiler build loses the start's race more often, which moves the state at F.
- **The proxy for "chunks a refade landed in"** (the chunks whose control value moved by more
  than 2/255 between F and the drained read) is accepted with a guard. The proxy cannot tell a
  refade from a noisy rig inside a chunk. So the validity line prints with and without the
  exclusion, with the chunks and the control rows excluded. If the excluded rows are over 10 %
  of the control set, the validity line is not judged, and the lane stops and goes to the
  architect with the split, as the stop rule of the amendment after Phase 3 says.

**What the lane can run next, in order:** the rebuild and the still-hit batch (about 8 minutes,
one batch under the perf lock). Then the take-order counter (CPU tests: a fresh queue's
footprint loads carry ordinals 1 to 2 033, under 1 s). Then the 12-run re-read with the
counter, with the fast-mode rule above. Then the one split run, then Phase 5. None of these
waits on the owner's picks.

**For the owner:**

2. **Phase 4's footprint bar.** **(a), recommended:** the take order as the exact bar, and the
   completion count as a ratio of at most 0.75 against no footprint. (b) 2 033 + 64. (c) The
   CPU tests only.
3. **The slow-mode start's fix.** **(A), recommended:** this plan takes the one split run
   only. The fix goes to a start-up plan drafted after this plan's window, which takes the
   backlog entry and likely extends ADR-0104's idea to the pre-roll's sync and scoring (the
   footprint's chunks first, the rest under a budget). (B) Add a mechanism phase to this plan
   now, with an ADR beside ADR-0104. This delays the window and commits to a mechanism before
   the split run names a scope.

## Amended 2026-12-04 (architect), after the still-hit re-read

**Decision: the landing residue is not jitter, and r is not moving. The fade's start point
moves.** `no_record_before` is re-read every frame of the landing's fade, and under `parents` it
reads parent records that change at the landing itself and again when a sibling lands. The bar
is right in kind. Holding the start point needs a per-block word written at the landing, and
Plan 0131's `FADE_CHAIN` is that word. **Proposed: the landing bar moves to Plan 0131 Phase 3,
and this plan reads the landing without barring it (owner to pick, question 4 below).**
ADR-0103's decision stands. This reads the code at `a1c84e2a` and the rows of `52e013e3` under
`live/p4/`. No GPU run was taken for it.

**The cause, from the code.**

- **"Fallback" does not bypass the fade.** `LANDED_FALLBACK` counts the queue's kind of landing:
  a first block over the missing-light chain (`Placement::place`, `bake/queue/step.rs`).
  `LANDED_REFADED` counts a block landing over its own chunk's block of the same layout (a
  refinement). So "every first landing took fallback, none a refade" is the expected count.
  - The shader's fade (`source_faded`, `source_fade_weight`) keys on `STORE_LANDED_AT` alone.
    It runs on every first landing whatever the queue counted.
  - With `--landing-fade` off (the default, and this batch), `fallback_block` leaves the sky
    visibilities out of the CPU fade. The store holds the record's sky visibility from the
    landing frame on, so the shader's fade is the only one the sky term gets.
  - The batch's sun at 12:00 sets `LIGHTING_DIRECT`. So these pixels take the pair path
    (`temporal.wgsl`: `pair.x = mix(no_record_before(..), pair.x, w)`), and the rig's `pair.x`
    is the faded value.
- **The start point is read live.** `no_record_before` returns `no_record_value` at the hit
  each frame. Under `parents` that is the level-1 record, else level 2, else the horizon.
  - `Store::put` calls `summarize` in the landing's own unit, and that rewrites the level-1 and
    level-2 records above the chunk. So from the landing frame on, the start point includes
    the landed chunk's own summary. This is what ADR-0053's rule (the start is read before the
    summary joins) forbids.
  - Where the chunk is its parent's first baked child, the source switches from the horizon to
    level 1 at that frame.
  - A sibling under the same parent landing k frames later moves the start point again, by
    `(15 - k) / 16` of the parent's change. It moves for every pixel of the chunk at once.
- **r is final at the landing.** If the record were still converging, the change would go on
  past the fade. It does not.

**The evidence, from the rows** (`S1.steps.tsv`, `S2.steps.tsv`, `S3.steps.tsv`).

| | S1 | S2 | S3 |
|---|---|---|---|
| Landed rows | 6 134 | 5 888 | 14 848 |
| No change over 2/255 at +16..+18 (r reached on time) | 0.996 | 0.995 | 0.998 |
| Not monotone: the steps' sum is over `\|r - before\|` + 0.01 | 0.408 | 0.416 | 0.486 |
| The start point implied at +14 is over 0.02 from the value shown before | 0.419 | 0.430 | 0.435 |

- **px 203 (S1)**, before 0.0314, r 0.1323:
  - Its steps are flat at +1..+3 (0.0041) and at +8..+15 (0.0024). A linear fade from a fixed
    start would step `(r - before) / 16` = 0.0063 every frame.
  - The two flats imply start points of about 0.067 and 0.094. So the start jumped from 0.031
    to 0.067 at +0 (the +0 change of 0.039 is 15/16 of that jump plus the fade's first step).
    It then moved to 0.094 at +7: the shared step of 0.0156, which is (1 - 8/16) of the move.
  - The row reads `horizon` at F: the held value had already moved with the parents before
    the landing.
- **px 7551 (S3)**, before 0.3843, r 0.3865: the start point falls to about 0.34 at +0 and to
  about 0.31 at +2, then the pixel fades back up to r. The pixel dips by 0.04 at a landing
  whose total change is 0.002.
- **The shared step's offset moves by run** (+7 in S1, +6 in S3 at the same pixels). It
  follows the sibling's landing frame, which a jitter, or a record converging, would not do.

**S3's control.** S3's 937 refades are refinements. With the landing fade off, the sky
visibilities of a refinement change in its landing frame with no fade. `landed_word` keeps the
chunk's `STORE_LANDED_AT`, so the shader's fade does not restart. This is the likely cause of
the 2 413 control rows over 2/255 in S3's 45 excluded chunks (an inference: no per-chunk
landing list is exposed). It is the same residue in Plan 0131's other branch.

**A note for Phase 7 (from the code, not run).** Where no direct light is on (no sun, lamp
off, empty list), the light pass takes the early return (`temporal.wgsl`, the
`LIGHTING_DIRECT`-clear branch). There `sky_term` is faded but the pair written is the unfaded
`seed`. A rig that reads `pair.x` there sees a one-frame step that the image does not show.
`gpu_no_record`'s slab rig keeps a sun on, or reads the image term.

**Phase 3's landing bar, restated (under question 4 (a)).**

- **In this plan, the landing is read, not barred.**
  - The landing line prints the share over the bar, as the still-hit batch printed it.
  - It also prints the start point's move: the share of landed rows whose implied start at +14
    is over 0.02 from the value shown before.
  - Phase 7's `gpu_no_record` landing test asserts what this plan owns. Under the picked arm,
    the floor reaches its record by +16: every change at +16..+18 is at most 2/255, and the
    value at +15 is within 2/255 of r.
  - The test also asserts that the floor's changes from +0 to +15 sum to at most
    `|before - r|` plus the start point's measured move, read and stated in the test. It runs
    with the jitter phases at 1, as the amendment after Phase 3 says.
- **The landing bar moves to Plan 0131 Phase 3** (owed below), where the start point becomes
  fixed.

**Owed to Plan 0131 (an amendment at its start, by its architect; not this lane).** This adds
to the note owed under the amendment after Phase 3.

1. **The sky's start point is fixed at the first landing.** `FADE_CHAIN`'s sky part holds the
   held arm's per-face value. Under `parents` that is the level-1 record, else level 2, read
   from the parent table before `summarize` adds the block. It also holds a flag for "none",
   where the arm fell to the horizon.
   - The light pass's `source_faded` (the pair's mix included) reads that value in place of
     the live `no_record_before`.
   - Where the flag says none, it reads the horizon at the hit live. The horizon comes from the
     column map, and no landing moves it.
   - Under `binary` the start stays `column_estimate`, which no landing moves either.
2. **The bar 0131 takes:** still hits (`--jitter-phases 1`), G2 with `G2land3`'s flags, three
   runs.
   - Over the landed rows, those whose largest change at **+0**..+18 exceeds
     `|before - r| / 16 + 2 / 255` are at most 1 %. With a fixed start, +0 is held too.
   - Rows in chunks a refinement landed in during their fade are counted apart and read.
   - The stop rule is as this plan's: on a miss, the split goes to the architect.
3. **A refinement's sky visibilities.** With the landing fade off, they step at pixels with no
   history (S3). 0131's Phase 2 says whether its refade carries the sky visibilities (the vis
   bit) by default, and reads the count of such steps.
4. **Its owner question 2 (the parents' `step` or `fade`) is unchanged.** Item 1 fixes the
   landing chunk's own start point. Question 2 governs a held value that steps while its face
   stays unbaked, when a sibling lands. This batch read it: rows over 0.1 with no word switch
   948 of 8 252 (S1) and 1 553 of 15 402 (S3); at a word switch 2 881 (0.349) and 6 122
   (0.398). These go to 0131's Phase 3 traces as a reading.

**J18** is not read as a jitter baseline. The cause is named on still hits, so none is owed.

**What the lane can run next, in order.** None of it waits on question 4 under (a).

1. The take-order counter from `live/p4/take-order-draft.diff`, with its CPU test
   (`svet-world`; it reads counts, not image values).
2. The 12-run Phase 4 re-read with the counter, under the fast-mode rule of the amendment after
   Phase 4. These are ordinals and counts, so a loaded machine is disclosed, not waited out.
3. The one split run (a profiler reading). It waits for the quiet gate.
4. Phase 5.

Under (b), the fix step below comes before Phase 5.

**For the owner:**

4. **The landing's start point.** **(a), recommended:** route it to Plan 0131, which is approved
   to follow this plan and owns the head words that fix it (`FADE_CHAIN`). This plan reads the
   landing, Phase 7 tests what it owns (above), and Phase 6's window sees the residue as it is.
   The largest excess is 0.09 to 0.10 of visibility in one frame, beside today's binary at a
   mean `|e - r|` of 0.35 to 0.47. Where the owner sees a pop at a landing, it is noted as
   0131's.
   **(b)** A fix step in this plan before Phase 5. At a first landing the queue writes the arm's
   six sky bytes (two head words, with a none flag) read before `summarize`, and
   `no_record_before` reads them. The bar is 0131's above, three still-hit runs, and the stop
   rule is as before. It costs about one phase. 0131 then folds the two words into
   `FADE_CHAIN` and re-plans its head layout (its question 1 (c) said this was why 0131 follows
   0124).
   **(c)** Restate the bar on +1..+18 alone, measured from the start point the frame shows. It is
   rejected here: it would pass a pixel that dips 0.04 at a landing worth 0.002.
   A fourth shape, delaying the parents' update until the chunk's fade ends, is not offered. It
   keeps the sibling's step mid-fade and holds every other face's value stale for 16 frames.

## Amended 2026-12-04 (owner)

The owner's picks on questions 1 to 4:

1. **The amendment of 2026-12-04 pending confirmation (option (a)) is confirmed.** ADR-0103
   stands with its restated bars; `parents held` is the arm Phases 5 to 7 carry.
2. **Phase 4's footprint bar is (b): K_on at most 2 033 + 64 = 2 097, judged on fast-start runs
   only.** A fast start is the fast-mode rule above: the pre-roll's first step finds fewer than
   2 897 chunks resident full. Slow-start runs are listed apart as readings for the start-up
   plan (question 3), not counted. The take-order counter stays as a reading. On the 12-run
   re-read (67f68a2a) every fast run is within 2 097 (G2 2 050 to 2 052, FS 2 034 and 2 040);
   FS rep 1 (2 127) was a slow start and is listed apart. **Phase 4's bar is met.**
   Phase 5's bar is restated the same way: K(near 1) at most 1 191 + 64 = 1 255, judged on
   fast starts only, slow starts listed apart.
3. **(A):** this plan takes the one split run only; the slow-mode start's fix goes to a
   start-up plan drafted after this plan's window.
4. **(a):** the landing residue routes to Plan 0131 as the amendment after the still-hit
   re-read says (`FADE_CHAIN` holds the held arm's value read before `summarize`; the bar at
   +0..+18 moves there). This plan reads the landing and does not bar it.

The near stage's 0.70 ratio read 0.99 on the plain build's fast starts (the near stage did not
wait on the streamer in either arm). It stays a reading; the lane records it and goes on to
Phase 5.
