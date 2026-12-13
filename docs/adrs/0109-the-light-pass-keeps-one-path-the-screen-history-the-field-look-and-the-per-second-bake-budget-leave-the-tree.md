# ADR-0109: The light pass keeps one path: the screen history, the field look and the per-second bake budget leave the tree

> **Status:** accepted (2026-12-13, at Plan 0133's close), with the Outcome below. It supersedes one clause each
> of [ADR-0082](0082-the-light-pass-keeps-no-screen-history-by-default-and-reads-smooth-sources-to-the-mid-range.md)
> ("The history stays a render setting (`light history on`), off by default", and its
> Outcome's list of arms that stay settings),
> [ADR-0041](0041-the-surface-is-the-trilinear-zero-set-of-the-27-count-field.md) (the field
> as an opt-in look),
> [ADR-0080](0080-the-live-queue-bakes-what-the-image-reads-a-record-by-rule-a-tier-by-size-on-screen-and-a-drain-slice.md)
> (rule 3's "at least the budget's slice") and
> [ADR-0084](0084-the-key-lights-visibility-on-a-world-face-is-fixed-per-face-the-columns-horizon-where-lit-a-cover-source-where-shadowed.md)
> ("The key bake stays on under `key far column` though no default pixel reads it"), and
> [ADR-0052](0052-the-live-queues-bake-budget-is-time-per-second-not-a-slice-per-frame.md)
> whole.
> **Date:** 2026-12-04
> **Related plan(s):** [Plan 0133](../plans/done/0133-the-removals-the-light-history-the-field-look-the-unread-gpu-work-and-the-bake-slice-as-three-numbers.md);
> [the engine overcomplication review](../reviews/2026-12-04-overcomplication-engine.md)

## Context

Since ADR-0082 the light pass takes no screen history by default, and the owner rejected the
history as an alternative at Plan 0098's third window. Since 2026-11-01 honest cubes are the
default surface and the field look is opt-in. Since ADR-0080 every profile sets a drain at or
over its bake budget, so the budget of ADR-0052 decides nothing. In each case the replaced
mechanism stayed as a setting, under the owner's rule of 2026-11-12 that an unpicked arm
costing nothing when off stays.

The review of 2026-12-04 read what that cost. The history and its arms are about 600 of the
light pass's 2084 shader lines and 16 settings; the field look is a second surface with a
second mirror layout that none of the calm-light plans moved; three pieces of GPU work run
under the defaults for readers that are switched off; the fly-through keeps a table and a test
to say which settings do nothing. The premise "costs nothing when off" no longer holds.

The owner picked removal on 2026-12-04 (the review's Q1 (b), Q2 (a), Q4 (a), Q7 (b)). Each
pick gives up something that could reasonably be kept, which is why this is an ADR.

## Decision

**The light pass has one path, the surface is cubes, and the bake's slice is three numbers.**
The light pass's screen history and every setting, shader function, target and test that acts
only through it are deleted; the test of "only through it" is mechanical (Plan 0133's
Decision). **One exception (the owner, 2026-12-12, Plan 0133's question 5): the far field at
rest keeps the history**, which every profile reads there since Plan 0033, behind
`Lighting::light_history_far` as its one switch; what the far rest reaches stays, and no
default pixel moves. The field look is deleted; the shading normals on the cube hit stay. The bake's
slice is milliseconds while in-view work waits, milliseconds once it has landed, and extra
milliseconds while a dig waits; the per-frame and per-second budget, and the drain's optional
form, are deleted, and the ring-1 stretch is a constant. The bake draws key rays and re-keys
under a moving sun only while a setting reads the key words; the light pass casts no sky ray
whose sample is dropped. A record baked without key rays holds zero key words, so the absence
of `KEY_BAKED` with a marked first key word still means a dig's held record and nothing else.
What left is kept under the tags `archive/light-history` and `archive/field-look`.

## Consequences

### Positive
- One light path to change, test and keep under the file-size cap; later light plans (0131
  among them) write into it once.
- The bake's budget goes to words the image reads: no key rays (a quarter more rays at the far
  tier) and no whole-store re-key every 3 degrees of sun under the defaults.
- The settings a window can flip are the ones that do something; the inert table shrinks to
  what is inert for another reason.

### Negative
- **No flip back to the history in a window.** The owner used that comparison to diagnose the
  wobble on 2026-11-21. After this it is a checkout of the tag.
- **No cheap average for a noisy per-frame sample.** An entity's sun shadow is one raw key
  sample a frame under FSR 2; if that shows grain, the answer has to be a steady source, not
  the history.
- **The smooth look goes**, the owner's first preference. Bringing it back means the tag plus
  the calm-light work the cubes got since.
- **The per-second budget goes.** It was meant to hold bake throughput level when the frame
  rate drops; a slow adapter may ask for it again.
- Store hashes change (zero key words), and the removed public names break a consumer that
  set them.

## Alternatives considered

### Alternative A: remove the arms, keep `light history on` as the one comparison lever
The review's Q2 (b). It keeps the reprojection, which is most of the shader code and the
reason both paths must compile and pass on every change. It lost because the owner has
rejected the history's picture, and a lever kept for comparison is the pattern being removed.

### Alternative B: keep the field look, frozen or brought level
The review's Q7 (c) and (a). Frozen, every light plan pays for a path it does not fix. Brought
level, it is a plan the size of the calm-light work for a look no profile ships. It lost on
cost; the tag keeps the option.

### Alternative C: a bit of its own for the dig's held mark
It would free the held test from `KEY_BAKED`'s absence. It lost because it changes the
record's layout while Plan 0131 is adding words to the block head, and a rule (zero key words
when unkeyed) with a test holds the same line.

### Alternative D: keep the budget enum under the three numbers
The per-second arm as a fourth, optional term. It lost because it has bound in no profile
since ADR-0080, lost its own window (ADR-0052's Outcome), and is about ten lines to bring
back.

## Outcome

**2026-12-13, Plan 0133's close.** The Decision stands as amended on 2026-12-12, and the
image under the defaults did not move: every default golden is hash-identical to the set read
before the first removal, and the store's hashes moved in the key words alone.

- **Gone as decided:** the field look, the light history off the far rest with `source_fade`,
  `dig_hold`, `dig_estimate` and `sky_down_skip`, the budget enum, the drain and the ring-1
  stretch as settings, and the auto exposure's limits (ADR-0033's amendment). Under the
  defaults a bake draws no key ray and the queue opens no key-only job.
- **Kept, beyond the far rest's exception:** `KeyFar::Ray` with `key_history`, `key_cap` and
  `penumbra`, live under it alone: it is the one setting under which an entity casts a sun
  shadow on the ground (the owner, 2026-12-12, Plan 0133's question 6). Plan 0140 takes that
  question and decides the arm at its close.
- **What the far rest's exception kept is most of the history's code:** the history block of
  `temporal.wgsl`, the pair's functions, every previous-frame target (no VRAM freed) and
  `lighting.history` with the gradient pass, which changes pixels at the far rest under a
  turning lamp and none in a still frame. The first negative consequence holds near the eye
  only: the far rest's switch still flips in a window.
- **Fewer rows left than the plan estimated.** Its rule (a row leaves when no arrangement of
  the rest changes a pixel) found twelve of the expected rows live; each stays with the
  question it answers in its doc line. Plan 0133's readings log holds the walk's table and the
  counts.
- **Left in the tree, outside the plan's list:** the field look's readers that no longer read
  anything (`MaterialFlags::CRISP` and `--crisp`, the cracks view, the seam and thin rigs,
  `--band-census`, the start-up's field stage, `SyncStats::pack_us`). A chore's, in
  `docs/backlog.md`.
- **Timing, as ratios under one CPU cap state (RTX 3080 Laptop, loaded, indicative):** the
  light pass's GPU scope 0.948 to 0.998 of the base beside the control's own 0.955 and 0.960;
  the forest under the day cycle lands its in-view chunks where the base did not in 3000
  frames. `docs/nfr/02-frame-budget.md` has the table.
