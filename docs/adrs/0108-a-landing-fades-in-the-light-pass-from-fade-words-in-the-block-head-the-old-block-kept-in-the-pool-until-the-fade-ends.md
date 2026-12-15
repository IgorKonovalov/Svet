# ADR-0108: A landing fades in the light pass from fade words in the block's head, the old block kept in the pool until the fade ends

> **Status:** accepted (2026-12-15, at Plan 0131's close; see Outcome)
> **Date:** 2026-12-03
> **Related plan(s):** [Plan 0131](../plans/done/0131-the-landing-fade-in-the-light-pass-a-landing-is-one-write-and-the-fades-stage-goes.md).
> Refines [ADR-0083](0083-the-live-bake-queue-runs-on-a-bake-thread-the-render-thread-applies-its-write-lists-and-issues-its-submits.md)
> (the fade's clock) and keeps the fades of
> [ADR-0053](0053-a-light-summary-per-block-and-a-two-level-parent-table-light-a-brick-with-no-value.md)
> (a first block from the missing-light chain),
> [ADR-0079](0079-the-key-lights-visibility-is-read-with-no-screen-history-the-record-or-the-column-maps-horizon-at-the-far-a-deterministic-penumbra-near.md)
> (a key re-bake is one fade) and
> [ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)
> rule 3. Source: `docs/backlog.md`, "The landing fade rewrites every fading block each step
> for 16 frames" (2026-11-28; the reading at Plan 0111 Phase 6e', `docs/plans/logs/0111.md`).

Names are Plan 0125's post-merge ones (`svet_render::bake::*`, `internals::FADE`,
`Store::summarize`); the tree this was drafted on (main `53edb9a0`) still has the old ones.

## Context

A baked block that replaces one of the same layout (a coarse block refined, a key re-bake, a
dig's job, ring 3), and a first block that lands where the missing-light chain answered, fade
from what the pool showed to the new values over `FADE` = 16 frames (`DIG_FADE` = 4 for a dig's
job). Today the bake half does the fade: `BakeQueue::advance_fades` mixes every fading block on
the CPU each step and calls `Store::show`, which writes the whole block, its summary and the
parent records above it into the write lists again. A landing is written 18 times: the target
into the store's copy and the old values in the landing unit, then 16 shows. On the quiet
headless outdoor (RTX 3080 Laptop, `5301e227`) the shows were 3.21 of the 3.61 GB the run
applied (89 %), 0.69 to 0.72 MB a step on average, and after a window move's slab lands they
leave 15.5 to 18.3 MB waiting behind the 2 MiB apply cap, so the slab's light lands 7 to 9
frames late. `light queue: fades` is among the bake thread's largest scopes (Plan 0117's
readings, `docs/plans/logs/0117.md`).

The render half can stamp a word of a block at apply (`Lists::apply`): a landing word just
past the summary held the frame the chunk's first block was applied in plus one, and
`pair.wgsl`'s `source_faded` faded by it until Plan 0133 removed that reader. So the frame a
block reaches the GPU can be known to the shader, exactly, without the bake half's clock. That
landing word had no reader left and leaves the head with this decision; the fade's stamp takes
its place.

The owner's standing rules bind the answer: stable image first (no flicker, no pop), and no
waiting for light (ADR-0076 rule 6). A fade that moves into the shader must show the same image
as today's to within the rounding today's CPU repack adds, and must never step.

## Decision

**The light pass runs the landing fade. A landing writes its block once, at the place its job
was given, with fade words in the block's head; the old block stays where it is in the pool
until the fade has ended, and the bake half frees its place then. The `fades` stage goes.**

- **The head's fade words.** Just past the summary the block head holds `FADE_AT` (the
  shader's frame, `Params.frame`, of the frame the block's list was applied in, plus one,
  stamped by the render half at apply; 0 for no fade), `FADE_SHAPE` (the fade's frames, 16 or 4, and whether the sky
  visibilities ride it), `FADE_FROM` (the first word of the block it fades from; 0 when it
  fades from the chain record) and `FADE_CHAIN` (11 words: the missing-light chain's record a
  first block fades from, ADR-0053's `fallback_block` input). Fourteen words, 56 bytes a block.
- **The table word's flag.** The chunk table word of a block whose fade runs carries
  `TABLE_FADING` (bit 30, beside `TABLE_COARSE`; the block's first word is the other bits,
  `TABLE_FIRST`, so a pool is under 2^30 words). It is written with the block's put and
  cleared at the fade's end, when the bake half also writes the stamp and the shape 0. A tap
  reads a block's fade words only under the flag: the table word is one every tap reads, a
  block's head is not.
- **The read.** Every value read of a record (direction values, key and sky visibility bytes,
  the summary's) goes through one helper. Where the table word holds `TABLE_FADING`, the block's `FADE_AT` is set and `d = frame -
  (FADE_AT - 1)` is below `frames - 1`, it returns `mix(from, to, (d + 1) / frames)`, with
  `from` the same word in the from block (same layout, so the same offset) or the chain
  record's direction, and the same flag tests `fade_mix` applies today (key bytes where both
  hold `KEY_BAKED`; sky bytes under the vis bit where both are baked and neither is
  `SKY_STALE`). Flags and masks are read from the new block alone. Outside the window the read
  is today's, bit for bit. The mix is in linear f32, not repacked, so mid-fade values differ
  from today's by at most one `rgb9e5` step or one byte step; end values are identical.
- **The schedule** is today's in lockstep (the landing frame shows `1 / frames`, the target from
  frame `frames - 1` on), and on the bake thread it is anchored at the apply frame, not at the
  step that placed the block: a late list no longer takes one larger move.
- **A landing on a running fade** starts from what is shown: its `FADE_FROM` names the running
  block, and the shader evaluates that block's own fade at the new block's `FADE_AT`, so the
  chain is at most two links, the oldest link's place kept to the second link's last frame. A
  refinement or key landing that would make a third link waits on the bake half until the
  running second link's last frame, then lands as a one-link refade (at most 16 frames;
  counted). A dig's job
  never waits: in that case the bake half writes the shown mix once (today's `fade_mix`) as the
  from block and starts from it.
- **Freeing, in the shader's clock.** The render half reports the stamped `FADE_AT` back
  (`FrameMessage::landed`), and every message carries its frame's shader frame. The bake half
  ends a fade once that frame reaches `FADE_AT - 1 + frames` (the shader's own `d`, in wrapping
  `u32`): it frees the from place, writes the block's stamp and shape 0 and the table word
  without `TABLE_FADING`; the frame that list is applied in showed the block itself already.
  It frees every place of a chunk that leaves the mirror. The message's own count is another counter and times no fade. A shader frame set
  behind the one before it (a rig restarting the frame counter) ends every running fade: the
  shader's wrapped `d` already shows the target, and the bake half clears each `FADE_AT` and
  frees the from places in the same step, the clear ahead of any reuse. Queue writes
  are ordered with the frames already submitted, so a freed place reused by a later list is
  never read by a frame that still fades from it.
- **A standing frame.** A step of the bake half whose shader frame is the last step's (the
  start-up's pre-roll, a settle, a rig stepping the queue alone: no frame was shown between
  them) puts its landings with no fade, as plain blocks with no fade words and no kept place,
  and holds no third link. No frame showed what such a block replaces, and no step reaches a
  fade's last frame while the frame stands. A fade already running keeps its stamp and goes
  on when the frame moves. A run that shows a frame a step never meets the rule.
- **Summaries and parents** are written once, at the target. A refade's summary reads fade
  like any record (the old block holds its own summary). The parent records step at a first
  landing; whether they also fade, on the CPU and alone, was left to Plan 0131's reading and
  window (see Outcome: they step).

## Consequences

### Positive
- A landing is one block write, so the bake half's applied bytes on the quiet outdoor fall from
  3.61 GB toward about 0.2 GB (arithmetic: 3.61 less the 3.21 of shows and the landing unit's
  second block write, about 0.20; a reading at the plan's close).
- The `fades` stage and its per-step summaries and parents go, and a slab's lists stop queueing
  behind 16 frames of rewrites: the slab lands within the apply cap's frames.
- The fade is exact per frame on the bake thread, anchored to the frame the GPU first reads the
  block.

### Negative
- **Pool bytes.** 56 bytes more a block (at most 2.7 % of a block, whose head alone is 2 096
  bytes), and every refaded landing holds its old place 16 frames longer than today. Read at
  Plan 0131's Phase 1 on the quiet outdoor (RTX 3080 Laptop, `223433eb`): 4.89 to 5.47 MB at
  peak, 147 to 169 KB a step on average. The guess here was 0.7 to 1.0 MB, from the mean step's
  shows; the peak is a slab's burst. It is 2.1 % of the default 256 MiB pool, which is
  allocated whole, so VRAM does not move; a full pool refuses new jobs sooner, and a pool sized
  near its use feels it.
- **A divergent read in the light pass.** A pixel on a fading block reads a second record (a
  third under a two-link chain) and one head word on every store read. The cost is in the
  `light` and `temporal` passes, worst while a slab lands, and heavier on RADV RENOIR.
- **A first landing's parents step** unless the reading says they must fade: faces with no
  record whose chain passes through the new block's parents see that step. Today they fade with
  the shown block.
- **Two fade clocks become one,** but the CPU keeps a small book per running fade (its from
  place, its frames, its link depth) for freeing, the dig's ring-2 wait and the encode's dig
  hold; that book is not the image.
- Tests that read the pool's shown words frame by frame read the fade words and a CPU reference
  of the shader's mix instead.

## Alternatives considered

### Alternative A: keep the CPU rewrite, cheaper
Show a fading block every fourth frame, or only its changed cells. Rejected: a fourth of the
writes is still four rewrites a landing with the per-step summaries, and a fade in four steps
moves a pixel by a quarter of its change in one frame, which breaks rule 3's bounded step;
changed-cells-only keeps the stage, the summaries and the parents every frame.

### Alternative B: a double-width block
Every block is allocated with a from half beside its records. Rejected: it doubles the pool's
record bytes for good to hold a state that lasts 16 frames a landing.

### Alternative C: a fade buffer
The old records are copied at landing into a separate ring the light pass binds. Rejected: a
second binding and a copy that the old block, already in the pool, makes unneeded, and a ring
whose size caps the landings in flight, so a burst overflows and needs a fallback.

### Alternative D: no fade
A landing switches at once. Rejected: ADR-0076 rule 3 and the owner's stable image first; a
coarse block refined in view would pop.

### Alternative E: the first landing's from read live from the chain
The shader reads the missing-light chain itself instead of a copy in the head. Rejected: the
block's own summary joins the chain at landing, so the value it fades from would move under the
fade.

### Alternative F: fades started with the frame standing, ended by the message's count
A landing in a step with no frame shown starts its fade as any other, and while the frame
stands the bake half ends fades and releases held landings after `frames` steps by its own
count. Rejected: it is the second clock this decision removes, every such landing writes its
fade words and then a clear and keeps a place for 16 steps to show nothing, and a clear that
loses the race with the first shown frame fades a pre-rolled block in at the reveal. Moving
the shader frame in the pre-roll instead would move the frame-stamped passes' phase (jitter,
noise) and with it every golden captured after a pre-roll.

## Outcome

Accepted 2026-12-15 at Plan 0131's close. The readings are in `docs/plans/logs/0131.md`; what
the implementation changed or settled:

- **The parents step.** The owner's window (2026-12-15) saw no difference between the CPU fade,
  the shader's and the shader's with the parent records rewritten on the CPU ("every mode is
  practically the same"); the cheaper arm was picked and the other two removed.
- **The table word's flag** was not in the proposal. The head read on every tap cost
  `gpu:temporal` +0.23 ms at a still camera (RTX 3080 Laptop, Floor, 2560x1440, against main
  `51dc2fff`, a loaded machine); clearing the stamp at the fade's end moved nothing, and
  gating the head read by `TABLE_FADING` brought it to +0.15 ms. The fade's code behind the
  flag is what is left; the owner accepted it ("Accept +0.15 ms, ship"). The Negative "one
  head word on every store read" is therefore one bit of a word the tap already reads, and
  the cost is at rest too, not only while a slab lands.
- **The landing word left the head** (no pass read it), so the fade words start just past the
  summary and a block's head is 13 words longer than before this decision, not 14.
- **The bytes** on the quiet outdoor fell from 3.17 to 0.26 GB applied a run, nothing waiting
  after an apply (46 to 57 MB before); the from places peaked at 5.4 to 5.6 MB and the pool's
  high-water mark rose by about 5 MB; `pool_full` 0.
- **Not read:** RADV RENOIR (a night cell after the merge).
