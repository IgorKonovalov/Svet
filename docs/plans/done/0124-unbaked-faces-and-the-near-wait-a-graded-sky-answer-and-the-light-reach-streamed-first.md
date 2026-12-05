# 0124: Unbaked faces and the near wait: a graded sky answer for a face with no record, and the light reach streamed first

> **Status:** done, closed 2026-12-05: `parents held` under a cover cap, near 1 and the reach
> streamed first are the defaults; gate green after one fix pass. Open, the code
> runs on (A): owner questions 2 and 3.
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
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md) (the giants' start-up and
> flight); the light rules are M2's
> **Related ADRs:** [ADR-0103](../../adrs/0103-a-face-with-no-record-reads-its-sky-through-the-missing-light-chain-then-a-graded-column-horizon-held-and-faded.md)
> (proposed with this plan: the no-record sky answer),
> [ADR-0104](../../adrs/0104-the-streamer-loads-a-priority-footprint-first-within-the-full-tier.md)
> (proposed with this plan: the streamer's footprint first),
> [ADR-0076](../../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)
> (rules 3 and 6),
> [ADR-0070](../../adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md)
> (superseded in part by ADR-0103),
> [ADR-0003](../../adrs/0003-sphere-residency-with-lod-ring-and-edit-persistence.md) (its
> order superseded in part by ADR-0104), ADR-0046 (the reach rule), ADR-0053 (the chain),
> ADR-0059 (the pre-roll), ADR-0079 and ADR-0082 (the key's horizon), ADR-0083 (the bake thread)
> **Source:** [the loading review](../../reviews/2026-12-02-loading-and-black-trunks.md) (Plan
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

## Owner questions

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
   **Answered 2026-12-05 (owner, at the merge): (A).** `COVER_CAP` stays 0.15.

3. **The outdoor poses of Phase 6b's done-when 5** (asked at the close review 2026-12-05,
   open; the code runs on (A)). In 1 800 frames at G2 and FF the columns never turned final in
   either binary, so no catch-up ran and none was cleared; the dev read the stills and `near 0
   waiting` instead.
   **(A, recommended)** Accept the stand-in: the stills show no harm, and the outdoor drop of
   unchanged catch-ups stays unread (backlog).
   (B) Re-read G2 and FF to the frame their columns turn final, before the merge.
   **Answered 2026-12-05 (owner, at the merge): (A).** The stand-in stands.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log. The dated sections written before this rule are in the readings log, "The plan's dated amendments".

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
| 7 (as amended 2026-12-05): the cover cap, bars 1 and 3, the sky-ray rows | dev | done; slab 0.1499 and room 0.1499 over 0 at level 2, the bite fails at 1.0 and 0.5020; gpu tier 371 of 372 then `gpu_queue`'s near pin restated; no golden moved; deviations in Notes | 0637168c |
| close-review fix pass (2026-12-05): findings 1 to 3 | dev | done; the no-record rig, `ReachWatch`, the arms `chain`, `horizon` and `floor`, `--reach-first` deleted (flythrough -1 256 net, svet-render -54 net of which WGSL -34); readings and deviations in the log, "Close-review fix pass" | 1ba5653a, 41cac10d, ee766841, e7c7d07c, 8eed747a |

### Notes

Readings: [`logs/0124.md`](../logs/0124.md).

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

The close review and its fix pass are in the readings log ("Close review", "Close-review fix
pass"). The backlog takes "Plan 0124's leftovers": the outdoor catch-up drop unread, the two
items routed here on 2026-12-03 (the LOD-only `WorldSource` hook, the vines' default bar), the
budget raises the owner holds, and the README's stale images. Plan 0133 Phase 6 takes `binary`,
`seeded` and the `sky_rays`/`sky_history` rows with the sky ray; Plan 0131 takes the landing.
