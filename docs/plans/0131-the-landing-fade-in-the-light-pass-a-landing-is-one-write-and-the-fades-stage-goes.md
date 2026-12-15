# 0131: The landing fade in the light pass: a landing is one write, and the `fades` stage goes

> **Status:** in-progress (approved by the owner 2026-12-03, started 2026-12-15)
> **Owner answers:** Q1 after 0124 merges, beside 0129; Q2 parent records step unless the
> Phase 3 traces attribute breaks to them; Q3 the CPU fade removed after the window. Drafted
> 2026-12-03 as the owner's next draft after the backlog review, Q5 (a). **2026-12-15:** one
> flag and one settings row carry both arms, each cap one higher until Phase 6 (Amendments).
> **Created:** 2026-12-03, from the backlog's "The landing fade rewrites every fading block each
> step for 16 frames" (2026-11-28; its long form in `docs/backlog-archive.md`), read at Plan
> 0111 Phase 6e' (`docs/plans/logs/0111.md`) and Plan 0117 (`docs/plans/logs/0117.md`).
> **Milestone:** cross-cutting: the bake thread's cost on streamed scenes (`docs/nfr.md`
> section 2, the streaming and frame lines), ahead of the M10 look plans that stream more.
> **Related ADRs:** [ADR-0108](../adrs/0108-a-landing-fades-in-the-light-pass-from-fade-words-in-the-block-head-the-old-block-kept-in-the-pool-until-the-fade-ends.md)
> (proposed with this plan), ADR-0083 (the bake thread and its write lists), ADR-0053 (a first
> block fades from the missing-light chain), ADR-0079 (a key re-bake is one fade), ADR-0076
> (rules 1, 3 and 6), ADR-0082 (no screen history in the light pass), ADR-0103 (Plan 0124's
> no-record sky answer, which lands first).
> **Runs:** after Plan 0124 merges (both edit `temporal.wgsl`'s store reads, `pair.wgsl`'s
> landing code and `bake/queue/step.rs`'s first-landing branch), proposed beside Plan 0129
> (owner question 1). **Drafted on pre-0125 code** (main `53edb9a0`); every name below is Plan
> 0125's post-merge form: `svet_render::bake::*`, `internals::{FADE, DIG_FADE, LANDED_AT}`,
> `Store::summarize`, `QueueSettings`, the settings' field types under `svet_render::settings`,
> render objects that hold their device and queue.

## TL;DR

Today a landing that fades is written 18 times: the bake thread mixes every fading block on the
CPU each step and writes the whole block, its summary and its parents again for 16 frames. On
the quiet outdoor that is 89 % of the bytes the bake thread applies, and a window move's slab
waits 7 to 9 frames behind it. This plan moves the fade into the light pass: the block is
written once with fade words in its head, the old block stays in the pool until the fade ends,
the shader mixes the two by the frame the block was applied in (the shader's own frame
counter), and the `fades` stage goes.
The first thing seen is a CPU test on the recording render half: a refinement's landing is one
block write, where today it is 18, and a GPU test showing the light pass's pixels move through
the same 16-frame fade.

## Context & problem

`BakeQueue::advance_fades` (`bake/queue/digs.rs`) walks every fading chunk each step, mixes its
records with `fade_mix` (`bake/summary.rs`) and calls `Store::show` (`bake/store.rs`), which
summarizes the shown words, writes the block into the step's lists and rewrites the parent
records above it. `BakeQueue::refade` and the first-landing branch of `Placement::place`
(`bake/queue/step.rs`) write the target and then the from values in one unit. The readings:

- **Bytes.** Quiet headless outdoor, RTX 3080 Laptop, `5301e227`: fade shows 3.21 of 3.61 GB
  applied (89 %), 0.69 to 0.72 MB a step on average, 3.6 to 3.8 MB in the largest step.
- **The slab's wait.** After a window move's slab lands, the shows leave 15.5 to 18.3 MB
  waiting behind the 2 MiB apply cap: 7.4 to 8.7 frames of the cap, so the slab's light lands 7
  to 9 frames late.
- **CPU.** `light queue: fades` reads 0.99 to 1.83 ms a frame on the cave glide and the
  outdoor (Plan 0117's tables), and every show also runs `light queue: summaries`.

The light pass already knows the frame a block reached the GPU: the render half stamps
`LANDED_AT` at apply (`Lists::apply`, `bake/writes.rs`) and `pair.wgsl`'s `source_faded` reads
it. ADR-0108 records the decision and the shapes rejected. This serves the first consumer's
streamed delve (`project-context.md`, streaming and lighting) and the owner's two standing
rules: a stable image first, and no waiting for light.

## Decision

ADR-0108: the block head gains fade words (`FADE_AT`, `FADE_SHAPE`, `FADE_FROM`, and an 11-word
`FADE_CHAIN` record for a first landing); one read helper in the light pass mixes a record with
its from record (or the chain record) by `(d + 1) / frames` while the block's fade runs; the
render half stamps `FADE_AT` at apply, in the shader's frame clock, and reports it back; the
bake half keeps the old place until the fade's last frame by that clock and frees it then; a landing on a running fade chains at most two
links; a step whose shader frame is the last step's (no frame shown between them) puts its
landings with no fade and holds none. We rejected keeping the CPU rewrite at a lower cadence (it steps the image and keeps the
stage), a double-width block (it doubles the record bytes for good), a separate fade buffer (a
binding, a copy and a cap the kept place makes unneeded), and no fade (rule 3).

## Architecture diagram

```mermaid
flowchart LR
    subgraph bake["bake thread (svet-render bake)"]
        P[place: new block at its job's place,<br/>fade words in the head] --> L[write list: one block write,<br/>table word, summary, parents]
        R[retire: free a from place<br/>once its fade has ended]
    end
    subgraph render["render thread"]
        A[Lists::apply stamps<br/>LANDED_AT and FADE_AT] --> G[(light store pool:<br/>new block + old block)]
        A -->|landed words back| R
    end
    subgraph gpu["light and temporal passes"]
        G --> S[store read helper:<br/>mix from and to by d + 1 / frames]
    end
    L --> A
```

## Implementation phases

### Phase 1: the base's readings and the counts the design rests on
- **Owner skill:** dev
- **What:** no behaviour change. Counters on the base: landings by kind (the existing
  `LANDED_*` counts), landings on a running fade by link depth (1, 2, 3 or more) and by kind
  (dig or not), and the from bytes ADR-0108 would hold (the old place's words, held from the
  landing to its fade's last frame, summed and peaked over the run). Then the readings, base
  only, with `--profiler-dump`, alternated rounds gated by `quiet-gate.sh`:
  - the quiet headless outdoor of Plan 0111 Phase 6e' (its command in `docs/plans/logs/0111.md`)
    on the RTX 3080 Laptop, two rounds;
  - the same at Portable on RADV RENOIR (`--adapter`), two rounds;
  - the cave glide (`--source cave --glide 300`, `docs/nfr.md` section 2) on the RTX, two rounds.
  If `crates/svet-render/src/shaders/temporal.wgsl` stands within 60 lines of the 1 200-line cap
  after Plan 0124, this phase also moves its store reads to a new `store_read.wgsl`, bytes of
  the compiled passes unchanged.
- **Files touched:** `crates/svet-render/src/bake/queue/{stats.rs,step.rs,digs.rs}`,
  `apps/flythrough/src/run/queue.rs` (the exit line's counts), `docs/plans/logs/0131.md` (new);
  possibly `crates/svet-render/src/shaders/{temporal.wgsl,store_read.wgsl}` and the pass
  composer that includes them.
- **Done when:**
  - The readings log holds, per run: bytes applied and their mean a frame; fade show bytes
    (sum, mean a step, most); most bytes waiting after an apply; `over_33ms` and `over_100ms`;
    the scopes `light queue: fades`, `light queue: summaries`, `light queue: apply lists` and
    `bake thread: step` (p50, p99, max), and the GPU passes `light` and `temporal` (p50); the
    landing counts by kind and link depth; the from bytes' peak and mean. Every run names its
    commit, load and gate result.
  - The counters' unit test, `landings_on_a_running_fade_are_counted_by_depth` (CPU, on the
    split tests' recording render half, under 1 s): a coarse block, its refinement 3 frames
    later and a key re-bake 2 frames after that count one landing at depth 1 and one at depth
    2.
  - If a third link is more than 1 % of the landings on the outdoor, the log says so and the
    architect is told before Phase 3 (the deferral rule's cost is then not small).

### Phase 2: a refade is one write (walking skeleton)
- **Owner skill:** dev
- **What:** the fade words in the block head, the render half's `FADE_AT` stamp and its report,
  and the light pass's read helper, for the refade case only (a block replacing one of the same
  layout: refinement, key re-bake, dig job, ring 3), behind one queue setting, the row
  `bake.fade` (not a `Lighting` field: that count is at its cap): `cpu` (today, the default
  this phase) or `shader`. Under `shader`, `refade` places the new block at its job's place
  with `FADE_FROM` naming the old block's, points the table at it and writes nothing more for
  the fade. A first landing still fades on the CPU this phase.
  - **One clock, the shader's.** `StepSettings` carries the frame's shader frame
    (`FrameState::frame`, what `Params.frame` holds for the frame being encoded) as
    `shader_frame`. Both apply paths (lockstep's `apply_lists`, the thread's `render_frame`)
    stamp `FADE_AT` as that frame plus one; `landed_word` stays `None` and `LANDED_AT` is not
    touched. The bake half frees a from place at the first step whose message's shader frame
    `f` has `f.wrapping_sub(FADE_AT - 1) >= frames`, the shader's own `d`. The message's frame
    (`baked.messages`) orders lists and mail as today and times no fade.
  - **A reset of the shader frame** (`Frame::set_frame_index`, `restart_as_new`: tests and
    golden rigs). The shader's test is `d >= frames - 1` in wrapping `u32`, so a frame set
    behind a stamp shows the target (`d` wraps large), as a frame set ahead does. A message
    whose shader frame is behind the one before it (`f.wrapping_sub(last) >= 1 << 31`) ends
    every running fade in that step: one word write of 0 at each fading block's `FADE_AT`, and
    its from place freed in the same step, so the clear is ahead of any reuse of the place in
    list order and the counter climbing back through a stamp's window fades nothing twice. A
    block placed and not yet applied is stamped in the new clock.
  - **The reads.** Every value read of a record goes through the helper: `store_read.wgsl`
    (`store_cell_record`'s readers, `store_summary`, `store_summary_sky`), `pair.wgsl`
    (`record_sky` over summaries and parent records, which takes the record's block from its
    callers, and `store_dig_held`'s held visibility byte), `hitrec.wgsl` (`store_tap`) and
    `hit.wgsl` (`glass_store_value`). Flags and masks stay direct reads of the new block
    (`shade.wgsl`'s `light_store` is unchanged).
  - **The pool's occupancy.** The exit line prints the pool's high-water mark (the most words
    in use) and `pool_full` beside the from bytes.
- **Files touched:** `crates/svet-render/src/bake/{record.rs,store.rs,writes.rs,summary.rs,link.rs}`,
  `crates/svet-render/src/bake/queue/{mod.rs,step.rs,digs.rs,fade_clock.rs,message.rs,stats.rs}`
  and `split_tests/`, `crates/svet-render/src/frame/{baked.rs,bake_thread.rs}` (the message's
  shader frame), `crates/svet-render/src/shaders/{hitrec.wgsl,store_read.wgsl,pair.wgsl,hit.wgsl}`
  (`temporal.wgsl` only where a read stayed in it), `crates/svet-render/src/settings.rs` (the
  row), `apps/flythrough/src/cli/*` (the flag `--bake-fade cpu|shader`), the HUD's mode row,
  `apps/flythrough/src/run/queue.rs`, `docs/flythrough.md`. `scripts/budgets.json` is not
  touched: its caps rose with the amendment.
- **Done when:**
  - `a_refade_is_one_block_write` (CPU, recording render half, under 1 s): under `shader`, a
    coarse block's refinement adds, over the 16 frames from its landing, exactly one write of
    the block's length at its job's place, one table word and its summary and parent writes;
    under `cpu` the same rig counts 18 block writes (the landing unit's two and 16 shows; `dev`
    confirms the count against the code and states it). The rig runs the shader frame 1 000
    ahead of the message count: the old place is in the free list from the first message whose
    shader frame is `FADE_AT - 1 + 16`, and not before (a free by the message's frame fails).
  - `a_shader_frame_reset_ends_the_running_fades` (CPU, same rig, under 1 s): a refade stamped
    at shader frame 100, then a message at shader frame 3: that step's list holds one word
    write of 0 at the block's `FADE_AT` and nothing else for the fade, the from place is in the
    free list, and no later step frees it again.
  - `a_chunk_leaving_mid_fade_frees_both_places` (CPU, same rig, under 1 s).
  - `the_shader_mix_matches_fade_mix` (CPU, under 1 s): the Rust reference of the helper's
    mix, at `k / 16` for `k` 1 to 16 over three fixed block pairs, equals `fade_mix`'s words
    within one `rgb9e5` step a channel and one byte step a visibility, and equals the target
    exactly at `k = 16`; at a shader frame behind the stamp (`d` wrapped) it is the target.
  - `gpu_queue_reach`: `a_refinement_fades_in_the_light_pass` (lavapipe, read at 9.6 to
    15.4 s; `sole:`-marked, the gate's only image test of the mechanism): the border box's
    coarse block refined in view under `shader`, shown under the identity tone map at an
    exposure that clamps no pixel; over the 16 frames after the landing every pixel of the
    landing's region classes as `Fade` under `support/rules.rs`'s `trace_classes`, none as
    `Flash`, `Dip`, `Overshoot` or `Slow`, and each channel moves one way. Exact: lockstep on
    lavapipe is deterministic.
  - **The one-frame bar, on the decoded light** (the mix is linear in the light, not in the
    display byte). With `L(b) = (b / 255)^2.2` and `h(b) = L(b + 0.5) - L(b)` (the light half
    a level of byte `b` hides; `L` is convex, so the upper half is the larger), in `f64`, for
    every channel of every changed pixel and every pair of consecutive frames `b0`, `b1` from
    the frame before the landing (`old`) to the fade's last (`new`):
    `|L(b1) - L(b0)| <= |L(new) - L(old)| / 16 + h(b0) + h(b1) + (h(old) + h(new)) / 16 + 1e-5`.
    The `h` terms are the 8-bit rounding of the four bytes read and nothing else; `1e-5` is
    the `f32` mix and `pow`, a guess. No allowance in display levels. The assertion is written
    in Phase 3; a miss means a pixel's light is not linear in the fade's weight and stops the
    lane for the architect.
  - **The pool (a property and a reading).** The quiet outdoor on the RTX, one run an arm, any
    load (the figures are the queue's own counts; no profiler figure is read from these runs):
    `pool_full` under `shader` is not above the `cpu` arm's (0 expected: Phase 1's from peak is
    2.1 % of the 256 MiB pool). The log holds, per arm, the from bytes' peak and mean and the
    pool's high-water mark. A `pool_full` above the control's stops the phase for the architect.
  - The HUD's mode row shows `fade: cpu` or `fade: shader`, and the menu's `fade` entry
    toggles it live (no key: the digits are the belt's, and ADR-0061's key table is the
    owner's).
    `node scripts/check-budgets.mjs` reads the flags and the rows each at its cap.

### Phase 3: first landings, chained landings and the parents (exploration for the parents)
- **Owner skill:** dev
- **What:** under `shader`, a first block over the missing-light chain carries the chain's
  record in `FADE_CHAIN` and fades from it in the helper (ADR-0053's `fallback_block` rule,
  sky visibilities under the vis bit); a landing on a running fade sets `FADE_FROM` to the
  running block and the helper evaluates that block's fade at the new `FADE_AT` (two links at
  most; the oldest link's place is kept to the second link's last frame); a refinement or key
  landing that would make a third link waits on the bake half until the running second
  link's last frame, when the chunk's fade has ended and its kept places are freed, then
  lands as a one-link refade; a dig's job in that case writes the shown mix once
  (`fade_mix`) as its from block. The `dig_fading` wait and the encode's dig hold read the
  bake half's book of running fades, in the shader's clock (Phase 2). **The parents are a third
  value of the same setting, no second flag or row:** `--bake-fade cpu|shader|shader-parents`,
  the row `bake.fade`. `shader` writes a first landing's parent records once, at the target
  (they step); `shader-parents` is `shader` with the parent records alone rewritten each frame
  of a first landing's fade on the CPU, at most two records of 44 bytes a landing a frame.
  - **The standing frame.** A step whose shader frame equals the last step's
    (`ShaderFades::stalled`: the pre-roll, a settle, a rig stepping the queue alone) puts its
    landings with no fade (no fade words, no stamp, no kept place) and holds no third link:
    no frame showed what the block replaces, and no step would reach a fade's last frame. A
    fade already running keeps its stamp and goes on when the frame moves. The window steps
    the queue once a frame, so no landing in a shown frame loses its fade. The queue's first
    step is not standing.
- **Files touched:** as Phase 2, plus `crates/svet-render/src/bake/held.rs` and
  `crates/svet-render/src/frame/encode.rs` (the dig hold's frames).
- **Done when:**
  - `a_first_landing_is_one_block_write` (CPU, recording half, under 1 s): a first block over
    the chain adds one block write carrying a `FADE_CHAIN` equal to `store.light.chain`'s
    record before the block's summary joined it.
  - `a_landing_on_a_running_fade_starts_from_what_is_shown` (CPU, the Rust reference, under
    1 s): a refinement 5 frames into a first landing's fade starts from the first fade's value
    at that frame, within one `rgb9e5` step, and moves monotonically to its target over 16
    frames; a third landing 2 frames later is held until the refinement's last frame (its
    `FADE_AT` + 15), lands then as a one-link refade, and is counted.
  - `the_parents_arm_rewrites_the_parent_records_alone` (CPU, recording half, under 1 s):
    under `shader-parents` a first landing adds, over its 16 frames, the one block write and
    at most two 44-byte parent record writes a frame, no block or summary write; under
    `shader` it adds none after the landing's.
  - `a_landing_with_the_frame_standing_is_put_with_no_fade` (CPU, recording half, under 1 s):
    with the shader frame held over the steps, a first block and its refinement land with
    their fade words 0, nothing kept, nothing in the book and nothing held.
  - `gpu_queue_reach`: `a_refinement_fades_in_the_light_pass` asserts Phase 2's one-frame
    bar on the decoded light, in that form and tolerance, in place of its printed display
    reading, and passes.
  - `gpu_queue_reach`: `a_first_block_fades_from_its_fallback` keeps its claim under `shader`,
    rewritten to read the fade words and the reference mix instead of the pool's shown words
    (lavapipe, its time today).
  - The HUD's mode row shows `fade: cpu`, `fade: shader` or `fade: shader + parents`, and the
    menu's `fade` entry steps through the three live; the flags and rows still read each at its cap.
  - **Readings (exploration, no bar):** on the quiet outdoor and the cave glide, RTX only, any
    load, `shader` and `shader-parents`: `trace_classes` over the pixels of faces with no
    record within one chunk of a first landing (the `support/defects.rs` region tools), the
    count of non-`Fade` traces per arm, and the held third-link landings. Both arms go to the
    window.

### Phase 4: the after readings, keep or revert
- **Owner skill:** dev
- **What:** first Phase 3's leftover, the two tunnel trace cells (`shader-parents`, `cpu`;
  `live/p3-readings.sh traces`, the command in the log's resume notes), into Phase 3's trace
  table. Then two exact CPU tests of paths no test or run has driven (a dig's job on two
  links, `Store::flatten`; a fade that meets a standing frame), a fault they find fixed in
  this phase. Then Phase 1's RTX runs again (the quiet outdoor, the cave glide), `cpu` against
  `shader` on one binary (the setting is the arm; `shader-parents` too where Phase 3's table
  shows the arms differ), in two parts. **Counts**, any load: one run an arm. **Timed**,
  through the orchestrator's quiet wait under the exclusive lock: interleaved pairs (cpu,
  shader, shader, cpu) with `--profiler-dump`, each timed figure a ratio or a difference
  against the `cpu` arm of the same batch. Phase 1's milliseconds were read on a loaded
  machine (load 7.8 to 19.9) and are indicative: no bar reads them. No RADV RENOIR cell here
  (Budgets, the night batch).
- **Files touched:** `docs/plans/logs/0131.md`,
  `crates/svet-render/src/bake/queue/split_tests/shader_links.rs`; the Phase 3 files only for
  a fault the two tests find.
- **Done when:**
  - Phase 3's trace table holds all six cells, and the log says whether the tunnel's arms
    differ (exploration, no bar).
  - `a_digs_job_on_two_links_fades_from_the_shown_mix` (CPU, recording half, `shader`, under
    1 s; exact, `dev` confirms the frame offsets against the code and states them): a first
    block, its refinement 5 frames into that fade, then a dig's job landing 2 frames later on
    the same chunk. The dig's step counts `fade_flattened` 1 and `fade_held` 0 and holds, in
    one unit, two block writes and no third: at the refinement's place a block whose 14 fade
    words are 0 and whose value words are the Rust reference of what the light pass showed
    there in that frame (the two links, `shader_mix_over`), within one `rgb9e5` step a channel
    and one byte a visibility; at the job's place the dig's block, `FADE_FROM` the
    refinement's first word, the shape's frames `DIG_FADE`, one link in the book. The coarse
    block's place is free from that step; the refinement's is kept until the first step whose
    shader frame is the dig's `FADE_AT - 1 + DIG_FADE`, free from it, and no later step frees
    either again. The Rust reference of the dig's fade at its first frame is within one
    `rgb9e5` step of that mix moved a quarter to the dig's block.
  - `a_fade_running_into_a_standing_frame_keeps_its_clock` (CPU, same rig, under 1 s; exact):
    a refade stamped at shader frame `s`, three steps on, then five steps with the frame
    standing: the block's fade words, its kept place and the book's entry are unchanged over
    them and no list writes the block; with the frame moving again the from place is free
    from the first step at `FADE_AT - 1 + 16`, not before. In a second run a key re-bake
    lands on that chunk during the standing steps: it is put with no fade, the book holds
    nothing for the chunk, and the old block's place and the kept place are each free, once.
  - The log holds every Phase 1 figure for both arms and each row of Budgets marked met,
    missed or read, with its numbers and the runs' load. A `profile-top.mjs --against` diff
    of one round of each arm names the scopes that moved. On a missed bar the log says which
    and the lane stops for the architect; nothing is tuned past the bars in this phase.

### Phase 5: the owner's window
- **Owner skill:** human
- **What:** the owner flies the hills fast through window moves and digs in the cave, stepping
  `fade: cpu`, `fade: shader` and `fade: shader + parents` live, and looks for pops, a stepped
  fade, a band at a slab's edge and the slab's lateness; then picks `shader` or
  `shader-parents`. `cpu` is in the window because the two paths must look the same: a
  difference seen is the finding.
- **Done when:** the verdict and the picks are in the readings log, quoted; `== owner note`
  lines in the run's log are read before the verdict is written.

### Phase 6: the default, the CPU fade's removal, tests and docs
- **Owner skill:** dev
- **What:** the owner's pick of `shader` or `shader-parents` becomes the only path (owner
  question 3): the flag `--bake-fade`, the row `bake.fade`, its HUD row and menu entry, the unpicked
  parents' code, `advance_fades`, the `fades` stage and scope, `QueueStats::fade_bytes` and
  `fade_bytes_max`, and the exit line's fade bytes go; `fade_mix` stays as the dig's
  third-link write and the tests' reference (and the parents' rewrite, if picked). The same
  commit lowers `scripts/budgets.json`'s flags and rows caps to 207 and 91. Tests
  that read shown pool words read the fade words and the reference, and a test of a fade
  moves the frame at each queue step (the standing frame, Phase 3). The standing-frame rule
  stays and loses its `cpu` exception with the setting. Goldens are re-run.
- **Files touched:** the Phase 2 and 3 files, `crates/svet-render/src/bake/stages.rs`,
  `crates/svet-render/src/bake/queue/{reads.rs,tests.rs,fade_clock.rs}`,
  `apps/flythrough/src/run/queue.rs`, `apps/flythrough/tests/{gpu_queue_reach.rs,gpu_bake_tiers.rs}`,
  `crates/svet-render/src/settings.rs`, `apps/flythrough/src/cli/*`, `scripts/budgets.json`,
  `docs/nfr.md` and `docs/nfr/02-frame-budget.md`, `docs/flythrough.md`, `CHANGELOG.md`.
- **Done when:**
  - `gpu_sun`'s `a_key_rebakes_landing_at_the_far_is_one_fade` and
    `a_records_landing_at_the_far_is_one_fade`, and `gpu_bake_tiers`'s
    `a_far_record_is_promoted_as_one_fade_when_the_camera_comes_near`, pass with their
    assertions unchanged (they are the image's rule 3 bars).
  - **Goldens.** Every golden captured after its scene's landings have ended is bit-identical.
    A golden captured within a fade's frames may move by at most one `rgb9e5` step a channel
    (the f32 mix against the repacked one); the log lists each that moved with its frame
    relative to its last landing. A golden that moves more is a fault, not a re-bless: one
    whose rig shows frames, steps the queue with the frame standing and captures while a fade
    from before still runs (the `cpu` arm ended it in those steps) is listed apart and stops
    the lane for the architect.
  - `a_refinement_fades_in_the_light_pass` keeps Phase 2's one-frame bar on the decoded light
    asserted, under the only path.
  - **Stillness (rule 1).** A still camera on the border box after its landings have ended
    renders 32 consecutive bit-identical frames under `shader`, in `gpu_queue_reach` (lavapipe,
    a guess of 3 to 6 s): a fade word outside its window changes nothing. `gpu_outdoor`'s
    soak bar `a_still_camera_keeps_its_history` is run once at the tip and passes unchanged.
  - `rg -n "advance_fades|fade_bytes|bake-fade|bake\.fade" crates apps` finds nothing;
    `stages.rs` names no `fades` stage; `node scripts/check-budgets.mjs` reads the fly-through's
    flags 207 of 207 and the render settings rows 91 of 91.
  - The gate tier at the tip, and the tip's quiet batch: the RTX runs of Phase 1 once more for
    the absolute milliseconds against `docs/nfr.md` (lane rule 7). **The night batch at the
    close** (queued, never while the owner is at the desk): the outdoor at Portable on RADV
    RENOIR, the tip only, ended on state, with one still; a reading for `docs/nfr.md` section
    2's RADV column, no ratio pair and no bar. Phase 1's two queued base rounds are not run.

## Data shapes

The head after `LANDED_AT` (word 523 at an 8-voxel cell), illustrative:

```text
524 FADE_AT     the applying frame's shader frame + 1 (stamped by the render half), 0 none
525 FADE_SHAPE  frames (bits 0..4: 16 or 4) | vis rides (bit 5)
526 FADE_FROM   first word of the block faded from; 0 = from FADE_CHAIN
527 FADE_CHAIN  11 words: the chain record a first block fades from
538             BLOCK_HEAD_WORDS (was 524)
```

```wgsl
// illustrative: one value word of a record through the fade
fn store_value(block: u32, rec: u32, w: u32) -> vec3<f32> {
    let to = rgb9e5_decode(store[rec + w]);
    let at = store[block + STORE_FADE_AT];
    let frames = store[block + STORE_FADE_SHAPE] & 31u;
    let d = params.frame - (at - 1u);                  // wraps large on a frame behind the stamp
    if (at == 0u || d >= frames - 1u) { return to; }
    let from_block = store[block + STORE_FADE_FROM];
    let from = select(chain_value(block, w), rgb9e5_decode(store[rec - block + from_block + w]),
                      from_block != 0u);
    return mix(from, to, f32(d + 1u) / f32(frames));
}
```

## Budgets

All against `docs/nfr.md` section 2 and the readings of Plan 0111 and Plan 0117; release. Base
and tip are the same binary under `--bake-fade cpu` and `shader`. A **count** is the queue's
own and is read at any load; a **timed** figure is read in Phase 4's interleaved pairs on a
quiet machine under the exclusive lock, against the `cpu` arm of the same batch, and no timed
bar is tighter than the larger of 0.1 ms and 5 % of its scope (under that it is a reading; the
tip's absolute figures judge). RTX 3080 Laptop only; RADV RENOIR is one night batch at the
close, a reading. Phase 1's column: bytes and counts hold, milliseconds were loaded.

| Figure | Base (reading) | Bar at the close | How |
|---|---|---|---|
| Bytes applied, quiet outdoor | 3.61 GB, fade shows 3.21 (Plan 0111); Phase 1: 3.06 to 3.25, shows 2.63 to 2.81 | at most 0.5 GB (the rest less the landing unit's second write) | count: the exit line's `bake lists:` |
| Most bytes waiting after an apply | 15.5 to 18.3 MB quiet (Plan 0111); 44.0 to 47.0 MB loaded (Phase 1) | at most 4 MiB, two frames of the 2 MiB cap (the slab lands within 2 frames) | the same line, in the timed runs (it follows the frame time) |
| `light queue: fades` | 0.99 to 1.83 ms a frame (Plan 0117) | under `shader`, `advance_fades` moves nothing (fade show bytes 0, no `summaries` beneath it); the scope wraps the whole closing stage and is renamed or split when the stage goes at Phase 6 | `--profiler-dump` |
| `bake thread: step` and `light queue: summaries` | Phase 1's p50s are 0.000 to 0.020 ms: the time is in a few long calls | a reading: each scope's total over the dump's frames, both arms | `profile-top.mjs --against` |
| `light queue: apply lists` p99 (render thread) | 2.7 to 2.9 ms (Plan 0111); 5.5 to 11.4 loaded (Phase 1) | at most half the `cpu` arm's (a guess from the bytes) | timed |
| `light` + `temporal` GPU, a still camera after settle | the `cpu` arm | within the larger of the `cpu` rounds' spread, 0.1 ms and 5 % | timed, the still-camera pose |
| `light` + `temporal` GPU p50 over the outdoor's first 30 s (landings in view) | the `cpu` arm (Phase 1, whole run: 0.14 and 2.9 ms) | at most the larger of +0.10 ms and +5 % at Floor (a guess) | timed |
| Frames over 33.3 ms, quiet outdoor | 0 to 2 (Plan 0111's tip); 344 to 623 loaded (Phase 1) | not above the `cpu` arm's | timed: `run.json` |
| The pool's occupancy (the baked store, 11.0 to 13.6 MB in use, `docs/nfr.md` section 3) | from bytes at peak 4.89 to 5.47 MB, mean 147 to 169 KB a step (Phase 1; the ADR's guess was 0.7 to 1.0) | `pool_full` not above the `cpu` arm's; the high-water mark and the from peak are readings | count: the exit line (Phase 2, again at Phase 4) |
| VRAM (the 1.5 GB line) | the pool is allocated whole, 256 MiB by default | unchanged: the plan allocates nothing; +56 bytes a block and the from places are occupancy inside the pool | arithmetic |
| `light` + `temporal` GPU on RADV RENOIR at Portable | `docs/nfr.md` section 2's RADV column | a reading, the tip only | the night batch at the close |

## Risks & open questions

- **The pool fills sooner.** From places live 16 frames longer; on a full pool new jobs are
  refused earlier. Phase 1 read the peak at 4.89 to 5.47 MB on the quiet outdoor, five to
  seven times the ADR's guess: the peak is a slab's burst (the largest step's shows were 4.8
  to 5.3 MB), not the mean step. That is 2.1 % of the default 256 MiB pool, and 40 to 50 % of
  the 11.0 to 13.6 MB `docs/nfr.md` records for the store in use (another run), so the risk is
  low at the default and real for a consumer who sizes the pool near its use: Phase 2 reads `pool_full` and the high-water mark
  in both arms, and a refusal count above the control's stops the phase. Not read: a scene
  denser than the outdoor, and a pool under 64 MiB.
- **The third link's deferral delays light** by at most 16 frames, which rule 6 frowns on.
  **Met:** Phase 1 read 7 of 8 464 refaded landings (0.08 %) on one outdoor run and none on
  the other, under the 1 % line; the deferral stands as designed.
- **A reset of the shader frame** ends the running fades at once (Phase 2): a step in the
  image, in rigs that restart the frame counter and nowhere in a window run.
- **The parents' step** at a first landing (ADR-0108's Negative): decided by Phase 3's reading
  and the window.
- **The standing frame** (Phase 3) is the one place the shader arms drop a fade. It holds
  only while no frame is shown; a consumer that steps the queue twice in one shown frame
  would get the second step's landings unfaded. The fly-through does not; nothing gates it.
- **Edits.** A dig's job (`DIG_FADE`, the dig hold's 17 frames in `frame/encode.rs`, ring 2's
  wait in `dig_fading`) ran on the CPU clock; on the apply-anchored clock the hold must cover
  the apply's lag. Phase 3's tests and the cave dig in the window check it.
- **RENOIR.** The divergent second read is heaviest on the slow adapter during a slab. It is
  read once, in the close's night batch, with no base cell beside it.
- **No determinism risk:** `svet-render` only; `svet-world` is untouched.

## What this plan does NOT do

- The no-record sky answer and the near wait (Plan 0124, which lands first).
- The bake queue's listing threads (the backlog's "The bake queue's listing spawns a short-lived
  thread per batch").
- Any change to `FADE` or `DIG_FADE`, or to which landings fade.
- A fade in screen-space history (ADR-0082 keeps none by default).
- Windows runs (the owner's periodic Windows checks cover them).

## What this removes

`BakeQueue::advance_fades`, the `fades` stage and its scope, the per-step shows' summaries and
parent rewrites, `QueueStats::fade_bytes` and `fade_bytes_max`, the exit line's fade bytes, and
at Phase 6 the plan's own flag, settings row, HUD row and unpicked parents' arm. `fade_mix`
stays (the dig's third-link write, the tests' reference).

**Knob growth:** one fly-through flag (`--bake-fade cpu|shader|shader-parents`) and one render
settings row (`bake.fade`) from Phase 2 to Phase 6, which removes both; no `Lighting` or
`AutoExposure` field. Net at the close: none. The caps rise by one each with the amendment of
2026-12-15 (flags 208, rows 92) and return to 207 and 91 in Phase 6's commit.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the
readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-15 | architect, on the owner's answer of 2026-12-15 | 2, 3, 6 | The knob caps were full: one flag `--bake-fade` (`cpu`, `shader`, `shader-parents`) and one row `bake.fade` carry Phase 2's arm and Phase 3's parents' arm (no `bake_fade_parents`); each cap one higher until Phase 6 returns the counts to 207 and 91. The knob-growth line is added. |
| 2026-12-15 | architect, taken on the recommendation, orchestrator, 2026-12-15 | 2 | `FADE_AT` is stamped and the from place freed in the shader's frame clock, carried in `StepSettings`; a backward reset of that frame ends the running fades (a new exact test). The file list names `pair.wgsl` and `store_read.wgsl`. The pool's occupancy is read in both arms, `pool_full` not above the control's. |
| 2026-12-15 | architect, on the owner's answers to the reviews of 2026-12-14 and 2026-12-15; taken on the recommendation, orchestrator, 2026-12-15 | 3, 4, 6, Budgets | Timed bars are ratios against the same batch's `cpu` arm, none tighter than 0.1 ms or 5 %; the step and summaries p50 bar is a reading (the p50s read 0); Phase 1's loaded milliseconds are indicative; no RADV RENOIR cell before the close's night batch, which is a reading. The third-link line is met (0.08 %). |
| 2026-12-15 | architect, taken on the recommendation, orchestrator, 2026-12-15 | 2, 3, 6 | The GPU test's one-frame bar is stated on the decoded light `(b / 255)^2.2` with the 8-bit rounding as its only tolerance, not in display bytes; Phase 3 writes the assertion and Phase 6 keeps it. Accepted as built, no scope change: the `fade` toggle is the menu's entry (no key), the GPU test is `sole:`-marked, the reset clears ended fades' stamps too. |
| 2026-12-15 | orchestrator, taken on the recommendation, 2026-12-15 | 3 | A held third link is released at the running second link's last frame, not the first link's: with the from value frozen at the second landing, the second link reads the first until its own fade ends, so a release at the first link's last frame would need a third read level or step the image. The oldest link's place is kept to the second link's last frame. The hold stays at most 16 frames and counted; the shader stays at two links. |
| 2026-12-15 | architect, taken on the recommendation, orchestrator, 2026-12-15 | 3, 4, 6 | The standing frame is accepted as built and stated (Phase 3, ADR-0108): a step with no frame shown since the last puts its landings with no fade and holds no third link; rejected, ending such fades by the message's count (a second clock). Phase 4 first runs Phase 3's two owed tunnel trace cells and adds two exact CPU tests: a dig's job on two links (`Store::flatten`), a fade meeting a standing frame. Phase 6 keeps the rule and names the golden case it can move. |
| 2026-12-15 | orchestrator, taken on the recommendation, 2026-12-15 | Budgets, 6 | The `light queue: fades` row reads what the mechanism owes: the CPU fade inside the scope moves nothing under `shader`. The scope wraps the step's whole closing stage, so a call count was the wrong reading; Phase 6 renames or splits it with the stage. The consistent `gpu:temporal` rise on the outdoor (+0.09 to +0.51 ms a pair, Phase 4) is read on the close's quiet batch before the merge. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions.
> Readings, attempts and resume notes go to `docs/plans/logs/0131.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the base's readings and the counts | dev | done but the RADV RENOIR rounds (not run, by the amendment) and the quiet milliseconds; the readings in [the log](logs/0131.md) | `223433eb` |
| 2: a refade is one write | dev | done; the one-frame clause of the GPU test's done-when, not met in display bytes at this commit, is asserted on the decoded light (the amendment's form) by Phase 3's commit and passes (the log's Phase 3 section) | `dae6afc4` |
| 3: first landings, chains, the parents | dev | done; the third link's done-when is met under the amendment (the hold to the second link's last frame); one mechanism the plan does not name, the standing frame (the Notes); the readings in [the log](logs/0131.md), the two tunnel trace cells of six filled by Phase 4 | `6ea562f4` |
| 4: the after readings | dev | done but one bar: `light queue: fades` is called under `shader` (the Notes; for the architect). The two trace cells, the two exact tests (the dig's job lands 3 frames after the refinement, not 2) and every Budgets row in [the log](logs/0131.md); the timed rows read on a loaded machine | `2e627057` |
| 5: the owner's window | human | done 2026-12-15: hills "it was good all the way"; cave "nope, every mode is practically the same"; the second look "i was not sure about first scene, but all is the same on it". The pick is `shader`: the owner asked "what is cheaper" and confirmed it (`shader-parents` adds the per-frame parent record rewrites on the CPU). The notes and the runs' counts in [the log](logs/0131.md) | committed with this row |
| 6: the default, removal, tests, docs | dev | not started | |

### Notes

- **Name drift, read 2026-12-15 against main `f014ec40`** (the mechanism of each stands):
  - `pair.wgsl`'s `source_faded` is gone (Plan 0133) and no pass reads `LANDED_AT`: the frame
    gives the queue no landing word (`StepSettings::landed_word: None`, `frame/baked.rs`). The
    stamp at apply the plan builds `FADE_AT` on is still in the tree (`Landing`, `apply_list`
    and `Lists::report` in `bake/writes.rs`, `FrameMessage::landed`, `Store::landed`).
  - The store's value reads are in three files besides `hit.wgsl`: `store_read.wgsl` (Phase 1's
    move out of `temporal.wgsl`), `pair.wgsl` (`record_sky` over summaries and parent records,
    `store_dig_held`) and `hitrec.wgsl` (`store_tap`, the taps' cells only). `shade.wgsl` reads
    the store's flags and masks alone (`light_store`). Phase 2's file list names `temporal.wgsl`,
    `hitrec.wgsl` and `hit.wgsl`.
  - `advance_fades` is in `bake/queue/digs.rs`, `refade` and the first-landing branch in
    `Placement::place` (`bake/queue/step.rs`), `Store::show` in `bake/store.rs`, `fade_mix` and
    `fallback_block` in `bake/summary.rs`, the `fades` stage in `bake/stages.rs`, as the plan
    names them. The split tests are `bake/queue/split_tests.rs` and `split_tests/`.
  - The queue's settings reach it through `RenderSettings::FIELDS` rows (`settings.rs`) and
    `Frame::apply`, not a field set on `BakeQueue` by the caller.
- **Phase 1 deviations.** `bake/queue/fade_clock.rs` (the `FadeLinks` book), `bake/queue/mod.rs`
  (its field), `bake/queue/split_tests/links.rs` (the test, new), `split_tests/keys.rs` (`sun`
  made `pub(super)`), `apps/flythrough/src/run/mod.rs` (the exit line's print), `lib.rs`,
  `frame/mod.rs`, `frame/compose.rs`, `frame/pipelines.rs` and `bake/summary.rs` (the new
  module's name) are outside the phase's list, in crates it names.
- **Phase 1, `store_read.wgsl`.** `temporal.wgsl` stood at 1 195 lines, so its store reads
  moved (788 and 414 lines after). The compiled passes are not byte-identical: naga's IR of the
  `temporal` and `temporal counting` sources differs (a hash of the module's debug form, before
  `ef6ae7f5b36abe83`, after `524c244910e6fadb` with the module before `temporal.wgsl`,
  `86127f6b947cb793` with it after), the other 39 sources' are equal. The text moved is
  unchanged; the bindings stay at the top of `temporal.wgsl`, so no order of two files gives
  the old declaration order. The readings log has the golden runs.
- **Phase 1, the depth's meaning.** `QueueStats::fade_links` counts a refaded landing by the
  fades still running beneath it on its chunk: one (a first block's fade, or one refade), two,
  three or more. ADR-0108's "third link" (Phase 3's held landing) is the count at two or more.
- **Phase 2, the done-when not met as stated.** `a_refinement_fades_in_the_light_pass` asserts
  the classes (every changed pixel `Fade`), the stills before the landing and from the fade's
  last frame, the pool written once and each channel moving one way; it does not assert the
  one-frame bar `|new - old| / 16 + 2 / 255`. The display byte is `pow(c, 1 / 2.2)` of the
  light, so a mix linear in the light moves a falling byte more in its last frames: the
  largest one-frame move is 2.25 levels over its share under the identity tone map at manual
  exposure 3 (9 for a share of 6.75, a channel falling 251 to 143), and at least 3.81 under
  the default ACES at exposure 8 (7 for a share of 3.19). The test prints the reading.
- **Phase 2, the GPU test's rig.** The border box seen from its own eye changes 1 pixel of
  576 at the refinement, so the camera stands at `[58.5, 30.5, 48.5]` (18 pixels change, each
  by 8 levels or more); the steps draw a 24th of the job (`BakeQueue::samples`) so the
  refinement lands after the first block's CPU fade and 8 still frames. One arm (`shader`).
  It ran 14.1, 15.4 and 9.6 s on lavapipe at loads of 6 to 14 and carries a `sole:` mark, not the
  plan's soak mark: it is the gate's only image test of the mechanism.
- **Phase 2, the toggle has no key.** The `fade` entry is the menu's only (`Press::Menu`): a
  digit key fails `menu::the_shortcuts_are_the_table` (the digits are the belt's) and
  ADR-0061's key table is the owner's. The done-when says "the key toggles it live";
  `run::tests::the_mode_row_names_the_fade` covers the row and the entry.
- **Phase 2 deviations, the mechanism.**
  - The apply's `LANDED_AT` stamp is gone (`Store::mark_landing`, `Placement::marks_landing`):
    `Landing` carries the `FADE_AT` stamp instead (`Stamp::{Start, Keep, End}`), and a stamp's
    report is the chunk, the block's first word and the word (`writes::Stamped`). The bake
    half still writes `LANDED_AT` from `landed_word` with the block.
  - All 14 fade words are in the head now (`FADE_AT`, `FADE_SHAPE`, `FADE_FROM`, `FADE_CHAIN`
    with its 11 record words; `BLOCK_HEAD_WORDS` 524 to 538), so the layout changes once;
    `FADE_CHAIN` is written 0 and read by nothing until Phase 3.
  - `Store::kept` owns a from place; a new block on the chunk, the chunk's removal, a
    rewindow, a reset and the fade's end free it. `QueueStats::bytes` of the store counts it.
  - A landing on a running shader fade is one link from the running block's own words (the
    older from place freed at once): a step in the image, 46 of 6 161 refaded landings on the
    outdoor. A landing on a running CPU fade (a first block's) fades from the pool's shown
    words. A switch of `bake.fade` lets a running fade end where it started.
  - The reset clears `FADE_AT` of every block whose copy holds a stamp, ended fades' too (a
    counter climbing back through an old stamp would read a freed place). An ended fade's
    `FADE_AT`, `FADE_SHAPE` and `FADE_FROM` stay in the head; the counter's wrap after 2^32
    frames is not handled.
  - `block_hash` skips the head from `LANDED_AT` on (the stamps are the render half's).
  - `fade_weight` and `shader_mix` (the helper's Rust reference, `bake/record.rs`) are
    `#[cfg(test)]`.
  - `QueueStats::pool_high` and the exit line's `pool most N bytes in use, pool_full N`.
- **Phase 2, files outside the list** (crates the plan names): `bake/{mod.rs,issue.rs}`,
  `bake/queue/{books.rs,reads.rs,blocked_tests.rs}`, `frame/apply.rs`, `test_support.rs`,
  `apps/flythrough/src/{toggles.rs,hud/modes.rs}`,
  `apps/flythrough/src/run/{keys.rs,tests.rs,hud_live_tests.rs,loading/pre_roll.rs}`,
  `apps/flythrough/tests/{gpu_queue_reach.rs,gpu_settings_rows.rs}`.
- **Phase 2, noticed.** `render_once` rigs advance the frame index before the encode, so a
  stamp's first frame shows 2/16 there (the window and `frame_shot` show 1/16): Phase 6's
  goldens. A chunk's `ShaderFades` entry leaves the book one step after the chunk leaves the
  mirror (its places are freed in the step it leaves). The dig hold in `frame/encode.rs`
  still reads the CPU fade's clock.
- **Phase 3, a mechanism the plan does not name: the standing frame.** Under the shader arms
  a step whose shader frame equals the last step's puts its landings with no fade and holds
  no third link (`ShaderFades::stalled`; `a_landing_with_the_frame_standing_is_put_with_no_fade`).
  The fly-through's pre-roll and the rigs that step the queue without a frame advance the
  message count and not the shader frame: with fades started there no fade ends (the kept
  places and the third links wait for a frame that never comes), and every block of the
  pre-roll would start its fade at the reveal, which `cpu` does not show. For the architect.
- **Phase 3, the third link.** Met under the amendment: a refinement's or key re-bake's job
  whose chunk holds two links is not closed (`JobLoop::hold`, its read-back kept open) until
  the step at the second link's `FADE_AT + 15`, then lands as a one-link refade from the
  second link's block; `QueueStats::fade_held` counts the jobs held. A dig's job on two links
  writes what they show once as a block with no fade at the current place (`Store::flatten`,
  `shown_now`) and fades from it; `QueueStats::fade_flattened` counts them. No unit test
  drives the dig's arm; the exit line prints both counts.
- **Phase 3 deviations, the mechanism.**
  - The parents' arm does not summarize a mixed block each frame: it mixes the two ends'
    summary records (`mix_record`, the cell body of `fade_mix`) by `fade_weight` at the
    step's shader frame and writes the chunk's parent records from that (`Store::set_parents`);
    before the stamp's report it writes the first sixteenth.
  - `Store::kept` holds a list of places a chunk (two for two links), each with its words:
    `Store::landed` patches a kept copy's `FADE_AT` as it does the block's, and `shown_now`
    reads the copies.
  - The older link's place is freed by the Phase 2 rule on the newest link's clock (the first
    step whose shader frame is its `FADE_AT - 1 + frames` or later), which is the second
    link's last frame plus one.
  - The book drops an entry whose store copy holds no fade shape (a block put with no fade
    over it).
  - The dig hold in `frame/encode.rs` reads `QueueStats::digs_unapplied` (a dig's fade in the
    book whose stamp has not come back) beside the open digs; `bake/held.rs` is not touched.
  - `fade_weight`, the four fade word offsets and `link_weight` are public in `bake/record.rs`
    (the GPU tests read them through the internals export of `lib.rs`).
- **Phase 3, the tests' rigs.** `a_refinement_fades_in_the_light_pass` advances the frame at
  each queue step before the coarse block (a standing frame would put it with no fade);
  `a_first_block_fades_from_its_fallback` runs `cpu` and `shader`, each over the chain and
  over black, and advances the frame a step. `a_shader_frame_reset_ends_the_running_fades`
  takes the `FADE_AT` clears of other blocks whose fades had ended (one for its chunk, three
  at most in the list). The split tests' fake read-backs carry light (`Half.glow`); they
  were all zero.
- **Phase 3, files outside the list** (crates the plan names): `bake/job_loop.rs` (the hold),
  `bake/queue/stats.rs`, `lib.rs`, `bake/queue/split_tests.rs`,
  `bake/queue/split_tests/shader_links.rs` (new), `apps/flythrough/src/{toggles.rs,hud/modes.rs}`,
  `apps/flythrough/src/run/{queue.rs,tests.rs}`, `apps/flythrough/src/cli/mod.rs`,
  `apps/flythrough/tests/gpu_outdoor.rs` and `gpu_outdoor/first_fade.rs` (new, the reading),
  `docs/flythrough.md`. `pair.wgsl` and `temporal.wgsl` are not touched.
- **Phase 3, noticed.** The parents and the summaries still read the new block alone in the
  shader; under `shader` a first landing's parents step at the landing. The exit line adds
  `third links held N, flattened N`.
- **Phase 4** (the log's "Phase 4, the notes"): `light queue: fades` is called under `shader`,
  a bar missed as written; the dig lands 3 frames on, not 2; no quiet wait; no gpu tier.

### Close triggers

## Followups

## Owner questions

1. **The slot.** (a) After Plan 0124 merges, beside Plan 0129 (0129 moves
   `apps/flythrough/src/run/queue.rs`, where the fade bytes print; whichever merges second
   carries that line). (b) After 0129, serial. (c) Before 0124.
   **Recommend (a):** it is `svet-render`'s bake and shaders, which 0129 does not touch, and it
   must follow 0124, which rewrites the same store reads and landing branch; (c) would make
   0124 re-plan on new head words.
2. **A first landing's parent records.** (a) Decided by Phase 3's reading: `step` unless the
   traces near no-record faces attribute breaks to it, then `fade` (the parents alone on the
   CPU, about 88 bytes a landing a frame). (b) Always `fade`. (c) Always `step`.
   **Recommend (a):** the owner's "decide by measurement"; the `fade` arm costs little if needed.
3. **The CPU fade after the window.** (a) Removed with the `fades` stage, `fade_mix` kept as the
   reference and the dig's freeze. (b) Kept as `--bake-fade cpu` for comparison.
   **Recommend (a):** it is not a look arm but a second path to the same image, and it keeps
   the stage's code on the bake thread; the owner's "cheap modes stay settings" is about looks.
