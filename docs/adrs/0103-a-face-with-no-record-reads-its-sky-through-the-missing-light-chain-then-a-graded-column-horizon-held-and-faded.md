# ADR-0103: A face with no record reads its sky through the missing-light chain, then a graded column horizon, held with no ray and faded at the landing

> **Status:** accepted 2026-12-05 (Plan 0124's close), with an Outcome: the chain is the
> parents alone, held, under a cover cap whose value is the owner's open question 2.
> **Date:** 2026-12-02
> **Related plan(s):** [Plan 0124](../plans/done/0124-unbaked-faces-and-the-near-wait-a-graded-sky-answer-and-the-light-reach-streamed-first.md)
> (builds and measures it)
> **Supersedes in part:** [ADR-0070](0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md)'s
> "The no-record prior, as built" (Outcome of 2026-11-20, Plan 0094): its clause "a face
> neighbour's summary no longer answers the sky" and the binary column seed as the default
> answer, once this ADR is accepted. ADR-0070's baked visibility, its column rule for the sky
> rays and its dig path stay.
> **Builds on:** [ADR-0053](0053-a-light-summary-per-block-and-a-two-level-parent-table-light-a-brick-with-no-value.md)
> (the chain: own summary, the face neighbours' mean, level 1, level 2),
> [ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)
> (rule 3, one fade a transition; rule 6, a coarse stable answer and never a binary prior),
> [ADR-0079](0079-the-key-lights-visibility-is-read-with-no-screen-history-the-record-or-the-column-maps-horizon-at-the-far-a-deterministic-penumbra-near.md)
> (the column map's horizon walk, here turned to the sky)

## Context

The owner's window of Plan 0122 (2026-12-02) showed a giant broadleaf's trunk black from eye
level to its crown while the light baked. [The loading review](../reviews/2026-12-02-loading-and-black-trunks.md)
read it headless: the dark faces have **no record** (137 of 162 dumped chunk rows `blocked`,
12 254 of 12 535 pixels), not a wrong one. Their sky term is the no-record answer of
ADR-0070's Outcome: the chunk's own summary, else a sky ray seeded by `column_estimate`
(`pair.wgsl`), which is `1` above the column's top of solid and `0` under it, at a weight of
2 samples. A giant's crown (radius 110 to 150 voxels) is the top of every column over its
trunk, so every unbaked trunk face starts at 0, and in a flight the short reprojected history
keeps the seed. ADR-0076 rule 6 already says a binary prior "is not a coarse answer".

The key light is not part of this decision. Under the defaults (`KeyFar::Column`, ADR-0082)
every far face reads the column map's horizon toward the sun, record or not, so the key term
does not change when a record lands.

Plan 0094 took the face neighbours' summaries **out** of the sky channel on 2026-11-20: "a
prior that is wrong by the hill's whole visibility is not a transition to smooth, it is a
wrong value" (the castle's shadowed part flickered at every landing, a dig's far wall flashed).
Two things changed since. Every no-ray value change now rides one fade (`source_faded`,
ADR-0076 rule 3), and a dig's chunks take ADR-0082's dig estimate, not the chain. What did not
change is the risk: a neighbour or parent summary can be lit where the face is enclosed. So
the neighbour step is a measured arm, not an assumption.

The column map knows only each column's top of solid. Under a crown it cannot see the sky
between the crown's underside and the ground. A horizon walk from a trunk face reads the crown
as a wall from the ground to its top. Worked for a face 50 voxels up a trunk under a crown top
350 voxels above it at a 130-voxel radius: the horizon's elevation is atan(300 / 130), about
66.6 degrees, and the open share over that azimuth, 1 - sin(66.6), is about 0.08. That is
graded and not black, but likely under the baked record (a guess; Plan 0124 Phase 3 reads it).
The chain's parents (level 2 is 4 x 4 x 4 chunks, 25.6 m) hold the canopy's baked faces and are
the expected answer for a trunk whose neighbours have baked. The horizon is the last step, for
the faces at the flight's front where nothing near has baked.

## Decision

**A cube face whose own cell holds no sky record, in a chunk with no dig pending, shows a
held sky visibility with no ray: the first of its own chunk's summary, the mean of its face
neighbours' summaries, the level-1 parent's, the level-2 parent's, each for the face's
direction and only where baked under a sky and not stale; where the chain holds none, a
graded column horizon. The graded horizon is the mean, over N azimuths of the face's
hemisphere, of the open share above that azimuth's column-map horizon, walked from the face
lifted along its normal as `column_key_visibility` walks toward the sun, without that walk's
"under its own column is shadowed" test. The landing of the record, and any change of the
chain's answer, rides one `FADE_F` fade (ADR-0076 rule 3).** A chunk whose summary is stale
(a dig queued) keeps today's path. The neighbour step stays only if Phase 3 reads it no worse
than the binary seed where the face is enclosed (the castle's shadowed part, a dug far wall);
otherwise the chain skips it (own, level 1, level 2). N (8 is the guess) and the open share's
form are pinned by the same reading.

## Consequences

### Positive
- An unbaked face reads a graded value, so the near set before the first frame can shrink
  (Plan 0124, ADR-0104's footprint) without showing a binary prior in front of the camera.
- No new store. Summaries and parents already carry six sky visibilities (`RecordMean::vis`).
- Held with no ray is cheaper than today's seeded ray where the chain answers (Plan 0094's arm A
  read 0.28 ms RTX and 1.17 ms RENOIR during a castle's bake).

### Negative
- A held chain value is wrong by whatever the coarse level averages away. Indoors a parent's
  mean can carry outdoor faces' sky. The fade turns that error into a slow drift at the landing,
  not a step. That is ADR-0076 rule 6's price, and Phase 3 counts it.
- The horizon walk costs N walks of 12 steps a pixel where the chain is empty. Under a crown it
  stays dark (above: about 0.08), because the column map cannot see under an overhang.
- It re-opens a path Plan 0094 closed. If the reading fails at the enclosed poses, the
  neighbour step goes and the parents' step carries the same risk at a coarser scale.

## Alternatives considered

### Alternative A: the chain, then a fixed floor (the review's option B)

A constant (for example 0.3 of the open sky) where the chain is empty. It is cheap and never
black, but it is the same value in a cave and on a hilltop. It is wrong by a factor in both,
which rule 6 names as no coarse answer. Kept as a reading arm only if the horizon's cost misses
its line.

### Alternative B: today's binary seed with more sky rays on young pixels (option C)

For example, 4 rays a pixel until the record lands. This costs light-pass time on exactly the
frames that are already loaded. A far, thin trunk under a short history still reads noisy. It
answers "faster", not "stable", and its first frames are its own first samples, which rule 6
forbids.

### Alternative C: bake tall columns first

An order term for chunks on a tall column. It moves which face is black and does not remove
black. The queue lands 19 to 39 chunks a second in a flight (the review's run 2, loaded).

### Alternative D: a column top that ignores leaves

Under the crown, the column would read as open. That breaks ADR-0070's column rule for the sky
rays wherever a canopy's shadow is right today.

### Alternative E: keep Plan 0094's rule (own summary, else the seeded ray)

This is the status quo, which the window refused.

## Amendment 2026-12-04, after Plan 0124's window: the catch-up's order and its skip

Written while this ADR is `proposed`. It changes one clause of ADR-0070's amendment of
2026-11-18 ("re-baked once, behind the first bakes"), which this ADR already supersedes in
part.

**Decision.** A provisional block is re-baked only if a column top over its reach footprint
moved between its bake and its columns turning final; otherwise its mark clears with no job.
A catch-up that is due, in the near shell or the view cone, opens ahead of the first bakes.
The column wait stays off by default. The end state is unchanged (ADR-0046's identity).

**Why.** The window's run 9 showed a closed hall glowing for up to 90 s: records baked under
a roof not yet mirrored, corrected at the queue's tail. A wrong record in view is worse than
a face with no record, which now shows this ADR's held answer.

**Rejected:** a not-final column read as blocked (the mirror cannot tell an unloaded roof
from unloaded air, so the outdoor start's near set would bake dark); the column wait on by
default (the first frame doubles; the owner picked against it on 2026-11-18); the order
alone (outdoors it re-bakes unchanged records ahead of first bakes in view). Not decided
here: removing the provisional sky before its tops arrive (the backlog, "A provisional sky
glows in a closed hall").

## Amendment 2026-12-05, after Plan 0124 Phase 7's closed box: the cover cap

A parent's record is one mean by direction over its cell, so it holds a roof's upper face and
the floor under it alike, and no step of the chain stays inside an enclosure. **A face under
its own column's top takes at most `COVER_CAP` (0.15, a guess) from the chain's summaries.**
Rejected: no parent read for a covered face (the horizon's 0 there: the black under crowns
the chain was taken for); the parents uncapped (a closed room on the surface at 0.5 to 1.0
until its bake). Not taken now: two means per direction, covered and open (a record-format
change, in the backlog). The owner's pick between the cap and 0 is Plan 0124's question 2.

## Outcome

Plan 0124's close, 2026-12-05 (readings in `docs/plans/logs/0124.md`). What shipped against the
Decision:

- **The chain is the parents alone.** The default arm is `parents` (level 1, level 2, then the
  graded horizon) with `held`: no ray, the landing faded. The neighbours' mean (`chain`), the
  horizon alone and the fixed floor (Alternative A) were read in Phase 3 and deleted at the
  close; `binary` and `seeded` stay until Plan 0133 removes the sky ray.
- **A covered face reads at most `COVER_CAP` (0.15) from a parent** (the amendment of
  2026-12-05). Whether the cap stays, goes to 0, or gives way to two means a direction is the
  owner's open question 2 of Plan 0124; the code runs on the cap.
- **The Context's mechanism was read wrong, the decision not.** With the light history off
  (ADR-0082) no pixel shows a ray's value: the binary seed was all that showed, not "the short
  reprojected history". The sky's chain before this ADR was the own summary alone (Plan 0094),
  so an unbaked chunk had no value and cast the ray it then discarded.
- **The horizon's form** is the bake's cosine-weighted estimator over 8 azimuths, so the
  worked trunk case reads 0.015, not 0.0825 (`horizon.rs`'s test). The light pass plus
  temporal at G2 read 1.37 to 1.40 ms against `binary seeded`'s 1.52 to 1.62 (RTX 3080 Laptop,
  1080p, half tier): cheaper, the 0.5 ms bar met.
- **The landing** is read, not barred: its residue is Plan 0131's (`FADE_CHAIN`).
