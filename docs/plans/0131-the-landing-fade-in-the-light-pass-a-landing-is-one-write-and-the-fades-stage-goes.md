# 0131: The landing fade in the light pass: a landing is one write, and the `fades` stage goes

> **Status:** in-progress (approved by the owner 2026-12-03, started 2026-12-15)
> **Owner answers:** Q1 after 0124 merges, beside 0129; Q2 parent records step unless the
> Phase 3 traces attribute breaks to them; Q3 the CPU fade removed after the window. Drafted
> 2026-12-03 as the owner's next draft after the backlog review, Q5 (a).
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
the shader mixes the two by the frame the block was applied in, and the `fades` stage goes.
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
render half stamps `FADE_AT` at apply and reports it back; the bake half keeps the old place
until the fade's last frame and frees it then; a landing on a running fade chains at most two
links. We rejected keeping the CPU rewrite at a lower cadence (it steps the image and keeps the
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
  layout: refinement, key re-bake, dig job, ring 3), behind a setting `bake_fade` on
  `QueueSettings`: `cpu` (today, the default this phase) or `shader`. Under `shader`,
  `refade` places the new block at its job's place with `FADE_FROM` naming the old block's,
  points the table at it, writes nothing more for the fade, and the retire step frees the old
  place once a message's frame reaches `FADE_AT - 1 + frames`. Every value read of a record in
  `temporal.wgsl` (and `hit.wgsl`'s glass read) goes through the helper; flags and masks stay
  direct reads of the new block. A first landing still fades on the CPU this phase.
- **Files touched:** `crates/svet-render/src/bake/{record.rs,store.rs,writes.rs,summary.rs,link.rs}`,
  `crates/svet-render/src/bake/queue/{mod.rs,step.rs,digs.rs,fade_clock.rs,message.rs}`,
  `crates/svet-render/src/shaders/{hitrec.wgsl,temporal.wgsl,hit.wgsl}` (or `store_read.wgsl`),
  the queue settings and their flag (`--bake-fade cpu|shader`) with the HUD's mode row,
  `docs/flythrough.md`.
- **Done when:**
  - `a_refade_is_one_block_write` (CPU, recording render half, under 1 s): under `shader`, a
    coarse block's refinement adds, over the 16 frames from its landing, exactly one write of
    the block's length at its job's place, one table word and its summary and parent writes;
    under `cpu` the same rig counts 18 block writes (the landing unit's two and 16 shows; `dev`
    confirms the count against the code and states it). The old place is in the free list from the
    first message whose frame is `FADE_AT - 1 + 16`, and not before.
  - `a_chunk_leaving_mid_fade_frees_both_places` (CPU, same rig, under 1 s).
  - `the_shader_mix_matches_fade_mix` (CPU, under 1 s): the Rust reference of the helper's
    mix, at `k / 16` for `k` 1 to 16 over three fixed block pairs, equals `fade_mix`'s words
    within one `rgb9e5` step a channel and one byte step a visibility, and equals the target
    exactly at `k = 16`.
  - `gpu_queue_reach`: `a_refinement_fades_in_the_light_pass` (lavapipe, a guess of 4 to 8 s;
    soak-marked if over 10 s): the border box's coarse block refined in view under `shader`;
    over the 16 frames after the landing every pixel of the landing's region classes as `Fade`
    under `support/rules.rs`'s `trace_classes`, none as `Flash`, `Dip`, `Overshoot` or `Slow`,
    and each pixel's one-frame change is at most `|new - old| / 16 + 2 / 255`.
  - The HUD's mode row shows `fade: cpu` or `fade: shader`, and the key toggles it live.

### Phase 3: first landings, chained landings and the parents (exploration for the parents)
- **Owner skill:** dev
- **What:** under `shader`, a first block over the missing-light chain carries the chain's
  record in `FADE_CHAIN` and fades from it in the helper (ADR-0053's `fallback_block` rule,
  sky visibilities under the vis bit); a landing on a running fade sets `FADE_FROM` to the
  running block and the helper evaluates that block's fade at the new `FADE_AT` (two links at
  most); a refinement or key landing that would make a third link waits on the bake half until
  the oldest link's last frame, and a dig's job in that case writes the shown mix once
  (`fade_mix`) as its from block. The `dig_fading` wait and the encode's dig hold read the
  bake half's book of running fades. **The parents, two arms** (`bake_fade_parents`):
  `step` (written once at the target) and `fade` (the parent records alone rewritten each frame
  of a first landing's fade on the CPU, at most two records of 44 bytes a landing a frame).
- **Files touched:** as Phase 2, plus `crates/svet-render/src/bake/held.rs` and
  `crates/svet-render/src/frame/encode.rs` (the dig hold's frames), `apps/flythrough/src/cli/*`.
- **Done when:**
  - `a_first_landing_is_one_block_write` (CPU, recording half, under 1 s): a first block over
    the chain adds one block write carrying a `FADE_CHAIN` equal to `store.light.chain`'s
    record before the block's summary joined it.
  - `a_landing_on_a_running_fade_starts_from_what_is_shown` (CPU, the Rust reference, under
    1 s): a refinement 5 frames into a first landing's fade starts from the first fade's value
    at that frame, within one `rgb9e5` step, and moves monotonically to its target over 16
    frames; a third landing 2 frames later is held until the first link's last frame and is
    counted.
  - `gpu_queue_reach`: `a_first_block_fades_from_its_fallback` keeps its claim under `shader`,
    rewritten to read the fade words and the reference mix instead of the pool's shown words
    (lavapipe, its time today).
  - **Readings (exploration):** on the quiet outdoor and the cave glide, RTX, both parent arms:
    `trace_classes` over the pixels of faces with no record within one chunk of a first
    landing (the `support/defects.rs` region tools), the count of non-`Fade` traces per arm.

### Phase 4: the after readings, keep or revert
- **Owner skill:** dev
- **What:** Phase 1's runs again under `shader` against `cpu`, alternated, quiet-gated, on the
  same binary (the setting is the arm), with the parents' arm Phase 3's reading favours.
- **Files touched:** `docs/plans/logs/0131.md`.
- **Done when:** the log holds every Phase 1 figure for both arms and each bar of Budgets is
  marked met or missed with its numbers. A `profile-top.mjs --against` diff of one round of each
  arm names the scopes that moved. On a miss the log says which bar and the lane stops for the
  architect; nothing is tuned past the bars in this phase.

### Phase 5: the owner's window
- **Owner skill:** human
- **What:** the owner flies the hills fast through window moves and digs in the cave, toggling
  `fade: cpu` and `fade: shader` live, and looks for pops, a stepped fade, a band at a slab's
  edge and the slab's lateness; then picks the parents' arm if Phase 3's reading left it open.
- **Done when:** the verdict and the picks are in the readings log, quoted; `== owner note`
  lines in the run's log are read before the verdict is written.

### Phase 6: the default, the CPU fade's removal, tests and docs
- **Owner skill:** dev
- **What:** `shader` becomes the only path (owner question 3): `advance_fades`, the `fades`
  stage and scope, `QueueStats::fade_bytes` and `fade_bytes_max`, and the exit line's fade
  bytes go; `fade_mix` stays as the dig's third-link write and the tests' reference. Tests
  that read shown pool words read the fade words and the reference. Goldens are re-run.
- **Files touched:** the Phase 2 and 3 files, `crates/svet-render/src/bake/stages.rs`,
  `crates/svet-render/src/bake/queue/{reads.rs,tests.rs,fade_clock.rs}`,
  `apps/flythrough/src/run/queue.rs`, `apps/flythrough/tests/{gpu_queue_reach.rs,gpu_bake_tiers.rs}`,
  `docs/nfr.md` and `docs/nfr/02-frame-budget.md`, `docs/flythrough.md`, `CHANGELOG.md`.
- **Done when:**
  - `gpu_sun`'s `a_key_rebakes_landing_at_the_far_is_one_fade` and
    `a_records_landing_at_the_far_is_one_fade`, and `gpu_bake_tiers`'s
    `a_far_record_is_promoted_as_one_fade_when_the_camera_comes_near`, pass with their
    assertions unchanged (they are the image's rule 3 bars).
  - **Goldens.** Every golden captured after its scene's landings have ended is bit-identical.
    A golden captured within a fade's frames may move by at most one `rgb9e5` step a channel
    (the f32 mix against the repacked one); the log lists each that moved with its frame
    relative to its last landing. A golden that moves more is a fault, not a re-bless.
  - **Stillness (rule 1).** A still camera on the border box after its landings have ended
    renders 32 consecutive bit-identical frames under `shader`, in `gpu_queue_reach` (lavapipe,
    a guess of 3 to 6 s): a fade word outside its window changes nothing. `gpu_outdoor`'s
    soak bar `a_still_camera_keeps_its_history` is run once at the tip and passes unchanged.
  - `rg -n "advance_fades|fade_bytes" crates apps` finds nothing; `stages.rs` names no
    `fades` stage.
  - The gate tier at the tip.

## Data shapes

The head after `LANDED_AT` (word 523 at an 8-voxel cell), illustrative:

```text
524 FADE_AT     apply frame + 1 (stamped by the render half), 0 none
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
    let d = params.frame - (at - 1u);
    if (at == 0u || d + 1u >= frames) { return to; }
    let from_block = store[block + STORE_FADE_FROM];
    let from = select(chain_value(block, w), rgb9e5_decode(store[rec - block + from_block + w]),
                      from_block != 0u);
    return mix(from, to, f32(d + 1u) / f32(frames));
}
```

## Budgets

All against `docs/nfr.md` section 2 and the readings of Plan 0111 and Plan 0117; release, the
exclusive perf lock, quiet-gated. Base and tip are the same binary under `--bake-fade cpu` and
`shader`, alternated.

| Figure | Base (reading) | Bar at the close | How |
|---|---|---|---|
| Bytes applied, quiet outdoor (RTX) | 3.61 GB, fade shows 3.21 | at most 0.5 GB (arithmetic about 0.20: 3.61 less 3.21 less the landing unit's second write) | the exit line's `bake lists:` |
| Most bytes waiting after an apply (RTX) | 15.5 to 18.3 MB | at most 4 MiB, two frames of the 2 MiB cap (the slab lands within 2 frames) | the same line |
| `light queue: fades` | 0.99 to 1.83 ms a frame | gone | `--profiler-dump` |
| `bake thread: step` p50 and `light queue: summaries` p50 | Phase 1 | each lower than the base, by at least the base's `fades` p50 for the step | `profile-top.mjs --against` |
| `light queue: apply lists` p99 (render thread) | 2.7 to 2.9 ms (Plan 0111) | at most half the base's (a guess from the bytes) | the same |
| `light` + `temporal` GPU, a still camera after settle | Phase 1 | within the base's run-to-run spread, RTX and RENOIR | the same, the still-camera pose |
| `light` + `temporal` GPU p50 over the outdoor's first 30 s (landings in view) | Phase 1 | at most +0.10 ms RTX at Floor, +0.40 ms RENOIR at Portable (guesses) | the same |
| Frames over 33.3 ms, quiet outdoor | 0 to 2 (Plan 0111's tip) | not above the base | `run.json` |
| The light store's bytes (`docs/nfr.md` section 3, 11.0 to 13.6 MB) | Phase 1, with the from bytes' peak | +56 bytes a block, plus the from peak Phase 1 read; the 1.5 GB line keeps its margin | the `store` line |

## Risks & open questions

- **The pool fills sooner.** From places live 16 frames longer; on a full pool new jobs are
  refused earlier. Phase 1 reads the peak; a refusal count above the base's is a finding.
- **The third link's deferral delays light** by at most 16 frames, which rule 6 frowns on.
  Phase 1 counts it; above 1 % of landings, the architect revisits (a three-link read, or the
  dig's one-write freeze for every kind).
- **The parents' step** at a first landing (ADR-0108's Negative): decided by Phase 3's reading
  and the window.
- **Edits.** A dig's job (`DIG_FADE`, the dig hold's 17 frames in `frame/encode.rs`, ring 2's
  wait in `dig_fading`) ran on the CPU clock; on the apply-anchored clock the hold must cover
  the apply's lag. Phase 3's tests and the cave dig in the window check it.
- **RENOIR.** The divergent second read is heaviest on the slow adapter during a slab; the bar
  is a guess and the reading may move it to the architect.
- **No determinism risk:** `svet-render` only; `svet-world` is untouched.

## What this plan does NOT do

- The no-record sky answer and the near wait (Plan 0124, which lands first).
- The bake queue's listing threads (the backlog's "The bake queue's listing spawns a short-lived
  thread per batch").
- Any change to `FADE` or `DIG_FADE`, or to which landings fade.
- A fade in screen-space history (ADR-0082 keeps none by default).
- Windows runs (the owner's periodic Windows checks cover them).

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions.
> Readings, attempts and resume notes go to `docs/plans/logs/0131.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the base's readings and the counts | dev | done but the RADV RENOIR rounds (queued) and the quiet milliseconds; the readings in [the log](logs/0131.md) | committed with this row |
| 2: a refade is one write | dev | stopped before its start: the knob caps (the log's Phase 2 section) | |
| 3: first landings, chains, the parents | dev | not started | |
| 4: the after readings | dev | not started | |
| 5: the owner's window | human | not started | |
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
- **Phase 2 is stopped, not started** (2026-12-15): see the readings log's Phase 2 section.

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
